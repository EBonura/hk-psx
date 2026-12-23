//! Shared screen-clipped bounds for whole-draw and partial occlusion.

/// Trim the opposite pass's leading or trailing draws once per bound view.
/// The intervals can overlap. Keep the per-draw front test for mixed views.
#[derive(Clone, Copy)]
pub struct PassBounds {
    first_front: u16,
    back_end: u16,
    plane: u16,
}

impl PassBounds {
    pub const fn new(count: usize) -> Self {
        Self { first_front: count as u16, back_end: 0, plane: 0 }
    }

    /// Called in source order. The render pool caps draw indices at 1023.
    pub fn bind(&mut self, index: usize, front: bool) {
        if front {
            self.first_front = self.first_front.min(index as u16);
        } else {
            self.back_end = (index + 1) as u16;
        }
    }

    /// A suffix of back draws at z=0 can cover the spike at z=0.01.
    /// Stop at the last deeper source in mixed-order views. Draws in
    /// front of the Knight remain in the final pass.
    pub fn bind_depth(&mut self, index: usize, on_plane: bool) {
        if !on_plane {
            self.plane = (index + 1) as u16;
        }
    }

    pub fn finish_depth(&mut self, has_spikes: bool) {
        if !has_spikes {
            self.plane = self.back_end;
        }
    }

    pub fn terrain(self) -> core::ops::Range<usize> {
        self.plane as usize..self.back_end as usize
    }

    pub fn range(self, front: bool, start: usize, count: usize) -> core::ops::Range<usize> {
        if front {
            start.max(self.first_front as usize)..count
        } else {
            start..self.back_end as usize
        }
    }
}

/// Call after rejecting quads wholly x<0/x>320/y<0/y>240. That strict cull
/// retains viewport-edge and zero-area quads, and proves these clipped values
/// fit i16 even when the original coordinates require geometry repair. Keep
/// them in native i32 registers until a packet needs packed coordinates.
#[inline]
pub fn clipped(xy: &[(i32, i32); 4]) -> [i32; 4] {
    let l = xy.iter().map(|p| p.0).min().unwrap().max(0);
    let r = xy.iter().map(|p| p.0).max().unwrap().min(320);
    let t = xy.iter().map(|p| p.1).min().unwrap().max(0);
    let b = xy.iter().map(|p| p.1).max().unwrap().min(240);
    [l, t, r, b]
}

/// Both X extrema cannot select corner 3. Equal Xs always pick
/// corner 0 because local_indices uses strict comparisons.
pub const AXIS: u8 = 0xff;

#[inline]
pub fn projection_key(xy: &[i32; 8]) -> u8 {
    if xy[1] == xy[3] && xy[0] == xy[4] && xy[2] == xy[6] && xy[5] == xy[7] {
        AXIS
    } else {
        local_indices(xy)
    }
}

/// Four two-bit corner IDs in min-X, min-Y, max-X, max-Y order.
#[inline]
pub fn local_indices(xy: &[i32; 8]) -> u8 {
    let (mut lx, mut ty, mut rx, mut by) = (0usize, 0usize, 0usize, 0usize);
    for corner in 1..4 {
        if xy[corner * 2] < xy[lx * 2] {
            lx = corner;
        }
        if xy[corner * 2 + 1] < xy[ty * 2 + 1] {
            ty = corner;
        }
        if xy[corner * 2] > xy[rx * 2] {
            rx = corner;
        }
        if xy[corner * 2 + 1] > xy[by * 2 + 1] {
            by = corner;
        }
    }
    (lx | (ty << 2) | (rx << 4) | (by << 6)) as u8
}
#[inline]
pub fn selected(xy: &[i32; 8], indices: u8) -> [i32; 4] {
    [
        xy[(indices & 3) as usize * 2],
        xy[((indices >> 2) & 3) as usize * 2 + 1],
        xy[((indices >> 4) & 3) as usize * 2],
        xy[(indices >> 6) as usize * 2 + 1],
    ]
}
/// The cooker proves every XY minus its camera offset fits i32. Selecting
/// extrema before monotone translation/shift preserves the original strict
/// viewport cull, including edge-touching and degenerate quads.
#[inline]
pub fn project_clipped(xy: &[i32; 8], indices: u8, cx: i32, cy: i32) -> Option<[i32; 4]> {
    let bounds = selected(xy, indices);
    let l = 160 + ((bounds[0] - cx) >> 8);
    let r = 160 + ((bounds[2] - cx) >> 8);
    let t = 120 - ((bounds[3] - cy) >> 8);
    let b = 120 - ((bounds[1] - cy) >> 8);
    clip([l, t, r, b])
}

#[inline]
fn clip([l, t, r, b]: [i32; 4]) -> Option<[i32; 4]> {
    if r < 0 || l > 320 || b < 0 || t > 240 {
        None
    } else {
        Some([l.max(0), t.max(0), r.min(320), b.min(240)])
    }
}
/// Two opposite corners determine both the unclipped vertices and
/// the screen bounds. Keep source order for reversed UV directions.
#[inline]
fn diagonal(xy: &[i32; 8], cx: i32, cy: i32) -> [i32; 4] {
    [160 + ((xy[0] - cx) >> 8), 120 - ((xy[1] - cy) >> 8),
     160 + ((xy[6] - cx) >> 8), 120 - ((xy[7] - cy) >> 8)]
}

#[inline]
fn ordered([x, y, u, v]: [i32; 4]) -> [i32; 4] {
    [x.min(u), y.min(v), x.max(u), y.max(v)]
}

/// Invoke the occlusion tests exactly once for each on-screen quad.
/// Rotated draws still defer full projection until after those tests.
#[inline(always)]
pub fn visible(
    xy: &[i32; 8], key: u8, cx: i32, cy: i32, hidden: impl FnOnce(&[i32; 4]) -> bool,
) -> Option<([i32; 4], [(i32, i32); 4])> {
    let mut corners = [0; 4];
    let bbox = if key == AXIS {
        corners = diagonal(xy, cx, cy);
        clip(ordered(corners))?
    } else {
        project_clipped(xy, key, cx, cy)?
    };
    if hidden(&bbox) { return None; }
    let vertices = if key == AXIS {
        let [x, y, u, v] = corners;
        [(x, y), (u, y), (x, v), (u, v)]
    } else {
        core::array::from_fn(|k| (
            160 + ((xy[2 * k] - cx) >> 8), 120 - ((xy[2 * k + 1] - cy) >> 8),
        ))
    };
    Some((bbox, vertices))
}

/// The same projected bounds without the viewport cull or clamp.
#[inline]
pub fn project_unclipped(xy: &[i32; 8], indices: u8, cx: i32, cy: i32) -> [i32; 4] {
    if indices == AXIS { return ordered(diagonal(xy, cx, cy)); }
    let bounds = selected(xy, indices);
    [
        160 + ((bounds[0] - cx) >> 8),
        120 - ((bounds[3] - cy) >> 8),
        160 + ((bounds[2] - cx) >> 8),
        120 - ((bounds[1] - cy) >> 8),
    ]
}
