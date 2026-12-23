//! Map validated texel covers to scissors without changing the original quad's
//! vertices or UV interpolation. All screen rectangles are half-open.

/// Handle to a validated cover in the active scene. A null slot is also the
/// legacy/streamed texture sentinel, whose first byte prevents admission.
#[repr(transparent)]
#[derive(Clone, Copy)]
pub struct Cover(*const [u8; 20]);

impl Cover {
    pub const NONE: Self = Self(core::ptr::null());

    pub fn bind(bytes: Option<&[u8]>) -> Self {
        match bytes {
            Some(bytes) => {
                let record: &[u8; 20] = bytes.try_into().expect("alpha cover size");
                Self(record)
            }
            None => Self::NONE,
        }
    }

    /// # Safety
    /// The scene passed to `bind` must remain immutable and resident for the borrow.
    #[inline(always)]
    pub unsafe fn get(&self) -> &[u8; 20] {
        unsafe { self.0.as_ref() }.unwrap_or(&[255; 20])
    }
}

/// Caller-owned mapping result. Only the counted rectangle prefix is readable;
/// unsuccessful mappings expose no rectangles, even when reusing old storage.
#[repr(C)]
pub struct MappedScissors {
    count: usize,
    saved_pixels: u32,
    rects: [core::mem::MaybeUninit<[i16; 4]>; 4],
}
impl MappedScissors {
    /// Initialize scalar validity fields in place. The MaybeUninit rectangle
    /// fields accept arbitrary backing bytes and need no clearing or copying.
    pub fn initialize(storage: &mut core::mem::MaybeUninit<Self>) -> &mut Self {
        unsafe {
            let p = storage.as_mut_ptr();
            (&raw mut (*p).count).write(0);
            (&raw mut (*p).saved_pixels).write(0);
            &mut *p
        }
    }
    pub fn len(&self) -> usize {
        self.count
    }
    pub fn saved_pixels(&self) -> u32 {
        self.saved_pixels
    }
    pub fn as_slice(&self) -> &[[i16; 4]] {
        unsafe { core::slice::from_raw_parts(self.rects.as_ptr().cast(), self.count) }
    }
}

/// One axis of the GPU's texel walk: the screen steps from an edge of the quad
/// to the first pixel past a texel boundary. Seeds are half a texel in, and the
/// step truncates toward zero, as the DDA does.
#[derive(Clone, Copy)]
struct Axis {
    texels: i32,
    span: i32,
    step: u32,
    reverse: bool,
}
impl Axis {
    #[inline(always)]
    fn new(delta: i32, texels: u16) -> Self {
        let texels = i32::from(texels);
        let span = delta.abs();
        // Zero only for a single texel, where any step gives the whole span.
        let step = ((texels - 1) as u32 * 4096 / span as u32).max(1);
        Self { texels, span, step, reverse: delta < 0 }
    }
    /// Pixels before the texel boundary `edge` is crossed, from the side the walk starts on.
    #[inline(always)]
    fn pixels(&self, edge: i32) -> i32 {
        let crossed = if self.reverse { self.texels - edge } else { edge };
        if crossed == 0 {
            return 0;
        }
        if crossed == self.texels {
            return self.span;
        }
        // One Q12 unit less than the half-texel seed is short of the edge; walking
        // back starts exactly on it, so that side needs one unit more.
        let distance = (crossed * 4096 - 2049 + i32::from(self.reverse)) as u32;
        ((distance / self.step) as i32 + 1).min(self.span)
    }
    /// The half-open pixels that sample a texel in `low..high`.
    #[inline(always)]
    fn interval(&self, low: i32, high: i32) -> (i32, i32) {
        if self.reverse {
            (self.pixels(high), self.pixels(low))
        } else {
            (self.pixels(low), self.pixels(high))
        }
    }
}

/// Clip an axis-aligned quad to the texels its cover keeps. True when that saves
/// enough pixels to be worth the packets; `out` is then the exact rectangles.
/// Worked out for each draw: a moving view changes the rounded span of nearly
/// every draw, so results kept between frames were hardly ever used again.
#[inline(never)]
pub fn map<'a>(
    verts: [(i16, i16); 4],
    width: u16,
    height: u16,
    cover: impl FnOnce() -> &'a [u8],
    out: &mut MappedScissors,
) -> bool {
    out.count = 0;
    out.saved_pixels = 0;
    let [(x0, y0), (x1, y1), (x2, y2), (x3, y3)] = verts;
    if y0 != y1 || x0 != x2 || x1 != x3 || y2 != y3 {
        return false;
    }
    let dx = i32::from(x1) - i32::from(x0);
    let dy = i32::from(y2) - i32::from(y0);
    if dx == 0 || dx.abs() > 1023 || dy == 0 || dy.abs() > 511 {
        return false;
    }
    let (left, top) = (i32::from(x0.min(x1)), i32::from(y0.min(y2)));
    let (right, bottom) = (left + dx.abs(), top + dy.abs());
    if right <= 0 || left >= 320 || bottom <= 0 || top >= 240 {
        return false;
    }
    let full_area = ((right.min(320) - left.max(0)) * (bottom.min(240) - top.max(0))) as u32;
    if full_area <= 128 || width == 0 || width > 256 || height == 0 || height > 256 {
        return false;
    }
    let cover = cover();
    if cover.len() != 20 || cover[0] > 4 || cover[1] | cover[2] | cover[3] != 0 {
        return false;
    }
    let (across, down) = (Axis::new(dx, width), Axis::new(dy, height));
    let mut count = 0;
    let mut saved_pixels = full_area;
    for rect in cover[4..].chunks_exact(4).take(usize::from(cover[0])) {
        let (l, t) = (i32::from(rect[0]), i32::from(rect[1]));
        let (r, b) = (l + i32::from(rect[2]) + 1, t + i32::from(rect[3]) + 1);
        if r > across.texels || b > down.texels {
            return false;
        }
        let (l, r) = across.interval(l, r);
        let (l, r) = ((left + l).max(0), (left + r).min(320));
        let (t, b) = down.interval(t, b);
        let (t, b) = ((top + t).max(0), (top + b).min(240));
        if l < r && t < b {
            let Some(remaining) = saved_pixels.checked_sub(((r - l) * (b - t)) as u32) else {
                return false;
            };
            saved_pixels = remaining;
            out.rects[count].write([l as i16, t as i16, r as i16, b as i16]);
            count += 1;
        }
    }
    if saved_pixels <= 128 * count.max(2) as u32 - 128 {
        return false;
    }
    out.count = count;
    out.saved_pixels = saved_pixels;
    true
}

#[cfg(test)]
#[path = "../../tests/alpha_scissor_runtime.rs"]
mod tests;
