//! DMA-owned flat textured quads with optional scoped drawing areas.
//! E3/E4 bracket the original quad, preserving its UV interpolation and order.
use psx_hw::gpu::gp0;
#[derive(Clone, Copy)]
#[repr(C)]
pub struct Packet {
    pub tag: u32,
    pub words: [u32; 13],
}
impl Packet {
    pub const ZERO: Self = Self {
        tag: 0,
        words: [0; 13],
    };
    pub fn plain(quad: [u32; 9]) -> Self {
        let mut p = Self::ZERO;
        p.write_plain(quad);
        p
    }
    pub fn write_plain(&mut self, quad: [u32; 9]) {
        self.tag = 9 << 24;
        self.words[..9].copy_from_slice(&quad);
    }
    /// Same polygon coverage as FT4, with no texture fetch for proven solid fill.
    pub fn write_black(&mut self, vertices: [u32; 4]) {
        self.tag = 5 << 24;
        self.words[0] = psx_hw::gpu::packet::FLAT_QUAD;
        self.words[1..5].copy_from_slice(&vertices);
    }
    /// A flat untextured quad of one colour (`write_black` with a colour).
    pub fn write_flat(&mut self, color: u32, vertices: [u32; 4]) {
        self.tag = 5 << 24;
        self.words[0] = psx_hw::gpu::packet::FLAT_QUAD | color;
        self.words[1..5].copy_from_slice(&vertices);
    }
    /// One pass of an alpha-ramp band (render.rs `ramp_band`): GP0(E1) with the
    /// pass's blend equation, then a semi-transparent gouraud quad whose
    /// vertices 0 and 1 take `colors[0]` and 2 and 3 `colors[1]`, then, after
    /// the band's last pass, `restore`.
    pub fn write_ramp(&mut self, mode: u32, colors: [u32; 2], vertices: [u32; 4], restore: Option<u32>) {
        self.words[0] = mode;
        self.words[1] = gp0::polygon_opcode(true, true, false, true, false) | colors[0];
        self.words[2] = vertices[0];
        self.words[3] = colors[0];
        self.words[4] = vertices[1];
        self.words[5] = colors[1];
        self.words[6] = vertices[2];
        self.words[7] = colors[1];
        self.words[8] = vertices[3];
        let n = match restore {
            Some(word) => {
                self.words[9] = word;
                10
            }
            None => 9,
        };
        self.tag = n << 24;
    }
    pub fn scissored(quad: [u32; 9], rect: [i16; 4], framebuffer_y: u16) -> Self {
        let mut p = Self::ZERO;
        p.write_scissored(quad, rect, framebuffer_y);
        p
    }
    pub fn write_scissored(&mut self, quad: [u32; 9], rect: [i16; 4], framebuffer_y: u16) {
        let [left, top, right, bottom] = rect;
        assert!(
            left >= 0 && top >= 0 && left < right && top < bottom && right <= 320 && bottom <= 240
        );
        assert!(framebuffer_y == 0 || framebuffer_y == 240);
        self.tag = 13 << 24;
        self.words[0] =
            gp0::draw_area_top_left_in_range(left as u32, top as u32 + framebuffer_y as u32);
        // Drawing-area lower/right limits are inclusive; helper rectangles are not.
        self.words[1] = gp0::draw_area_bottom_right_in_range(
            (right - 1) as u32,
            bottom as u32 - 1 + framebuffer_y as u32,
        );
        self.words[2..11].copy_from_slice(&quad);
        self.words[11] = gp0::draw_area_top_left_in_range(0, framebuffer_y as u32);
        self.words[12] = gp0::draw_area_bottom_right_in_range(319, framebuffer_y as u32 + 239);
    }
    /// Write the first rect at the high end of the used slice, in DMA arena order. Make the
    /// frame's checks made once: the scenery partitions (occlusion holes, tile runs, alpha scissors)
    /// write many pieces of one quad, and per-piece checks and reloads were a measurable share of
    /// `scenery_range` (Fungus1_31, 12-05). Each rect is still checked in a debug build; the
    /// partitions only ever subtract from a rect already clipped to the screen.
    #[inline(always)]
    pub fn write_scissored_reversed(out: &mut [Packet], quad: [u32; 9], rects: &[[i16; 4]], framebuffer_y: u16) {
        assert!(framebuffer_y == 0 || framebuffer_y == 240);
        let out = &mut out[..rects.len()];
        let y = framebuffer_y as u32;
        let tail = [
            gp0::draw_area_top_left_in_range(0, y),
            gp0::draw_area_bottom_right_in_range(319, y + 239),
        ];
        for (p, &[left, top, right, bottom]) in out.iter_mut().rev().zip(rects) {
            debug_assert!(
                left >= 0 && top >= 0 && left < right && top < bottom && right <= 320 && bottom <= 240
            );
            p.tag = 13 << 24;
            p.words[0] = gp0::draw_area_top_left_in_range(left as u32, top as u32 + y);
            p.words[1] = gp0::draw_area_bottom_right_in_range((right - 1) as u32, bottom as u32 - 1 + y);
            p.words[2..11].copy_from_slice(&quad);
            p.words[11..13].copy_from_slice(&tail);
        }
    }
    pub fn word_count(&self) -> u8 {
        (self.tag >> 24) as u8
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dma_order_matches_forward_writes_then_reverse() {
        let quad = [0x2e80_8080, 1, 2, 3, 4, 5, 6, 7, 8];
        let rects: [[i16; 4]; 32] = core::array::from_fn(|i| {
            let i = i as i16;
            [i, i, 320 - i, 240 - i]
        });
        for y in [0, 240] {
            for n in 0..=rects.len() {
                let mut all = [Packet::ZERO; 33];
                Packet::write_scissored_reversed(&mut all, quad, &rects[..n], y);
                for (p, r) in all.iter().zip(rects[..n].iter().rev()) {
                    let one = Packet::scissored(quad, *r, y);
                    assert_eq!((p.tag, p.words), (one.tag, one.words));
                }
                assert!(all[n..].iter().all(|p| p.tag == 0 && p.words == [0; 13]));
            }
        }
    }
    #[test]
    fn original_quad_words_survive_both_scissor_origins() {
        let quad = [0x2e80_8080, 1, 2, 3, 4, 5, 6, 7, 8];
        for y in [0, 240] {
            let p = Packet::scissored(quad, [3, 7, 103, 207], y);
            assert_eq!(p.word_count(), 13);
            assert_eq!(&p.words[2..11], &quad);
            assert_eq!(p.words[0], 0xe300_0000 | 3 | ((y as u32 + 7) << 10));
            assert_eq!(p.words[1], 0xe400_0000 | 102 | ((y as u32 + 206) << 10));
            assert_eq!(p.words[11], 0xe300_0000 | ((y as u32) << 10));
            assert_eq!(p.words[12], 0xe400_0000 | 319 | ((y as u32 + 239) << 10));
        }
    }
    #[test]
    fn a_ramp_pass_is_its_mode_a_gouraud_quad_and_the_restore() {
        let mut p = Packet::ZERO;
        p.write_ramp(0xe100_0240, [0x10_2030, 0x40_5060], [1, 2, 3, 4], None);
        assert_eq!(p.word_count(), 9);
        assert_eq!(p.words[..9], [0xe100_0240, 0x3a10_2030, 1, 0x10_2030, 2, 0x40_5060, 3, 0x40_5060, 4]);
        p.write_ramp(0xe100_0220, [0, 0], [1, 2, 3, 4], Some(0xe100_0400));
        assert_eq!(p.word_count(), 10);
        assert_eq!(p.words[9], 0xe100_0400);
    }
    #[test]
    fn plain_length_excludes_unused_scissor_storage() {
        let quad = [0x2e80_8080, 1, 2, 3, 4, 5, 6, 7, 8];
        let p = Packet::plain(quad);
        assert_eq!(p.word_count(), 9);
        assert_eq!(&p.words[..9], &quad);
        assert_eq!(core::mem::size_of::<Packet>(), 56);
        assert_eq!(core::mem::offset_of!(Packet, words), 4);
    }
}
