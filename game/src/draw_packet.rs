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
    /// Each linked DMA payload fits the 16-word FIFO, including two draw modes.
    pub const SPARKS_PER_NODE: usize = (16 - 2) / 3;
    /// Sprite UVs use page (320, 0), including the two spark cells at
    /// (372, 24). The batch owns its additive mode and restores opaque mode.
    #[inline(always)]
    pub fn write_sparks(out: &mut [u32], records: &[[u32; 3]]) {
        debug_assert!((1..=Self::SPARKS_PER_NODE).contains(&records.len()));
        debug_assert_eq!(out.len(), 3 + records.len() * 3);
        out[0] = (out.len() as u32 - 1) << 24;
        out[1] = gp0::draw_mode(5, 0, 1, 0, false, true);
        for (dst, src) in out[2..].chunks_exact_mut(3).zip(records) {
            dst.copy_from_slice(src);
        }
        out[out.len() - 1] = gp0::draw_mode(0, 0, 0, 0, false, true);
    }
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
    /// One link, two area commands and nine quad words per piece. Only the
    /// final draw restores the full area. Empty partitions emit nothing.
    #[inline(always)]
    pub const fn scissored_words(n: usize) -> usize {
        if n == 0 { 0 } else { 12 * n + 2 }
    }

    /// The ordering table prepends packets in ascending address order. Store
    /// the last piece at the low end, followed by the others in reverse.
    /// No kick or unrelated draw can occur between these pieces.
    #[inline(always)]
    pub fn write_scissored_reversed(out: &mut [u32], quad: [u32; 9], rects: &[[i16; 4]], framebuffer_y: u16) {
        assert!(framebuffer_y == 0 || framebuffer_y == 240);
        if rects.is_empty() {
            return;
        }
        let y = framebuffer_y as u32;
        let (last, rest) = out[..Self::scissored_words(rects.len())].split_at_mut(14);
        for (p, &[left, top, right, bottom]) in core::iter::once(&mut last[..12])
            .chain(rest.chunks_exact_mut(12)).zip(rects.iter().rev())
        {
            debug_assert!(
                left >= 0 && top >= 0 && left < right && top < bottom && right <= 320 && bottom <= 240
            );
            p[0] = 11 << 24;
            p[1] = gp0::draw_area_top_left_in_range(left as u32, top as u32 + y);
            p[2] = gp0::draw_area_bottom_right_in_range((right - 1) as u32, bottom as u32 - 1 + y);
            p[3..12].copy_from_slice(&quad);
        }
        last[0] = 13 << 24;
        last[12] = gp0::draw_area_top_left_in_range(0, y);
        last[13] = gp0::draw_area_bottom_right_in_range(319, y + 239);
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
                let mut all = [u32::MAX; 14 * 33];
                let count = Packet::scissored_words(n);
                Packet::write_scissored_reversed(&mut all, quad, &rects[..n], y);
                let mut at = 0;
                for (i, r) in rects[..n].iter().rev().enumerate() {
                    let one = Packet::scissored(quad, *r, y);
                    let len = (all[at] >> 24) as usize;
                    assert_eq!(len, if i == 0 { 13 } else { 11 });
                    assert_eq!(all[at] & 0xffffff, 0);
                    assert_eq!(&all[at + 1..at + 1 + len], &one.words[..len]);
                    at += 1 + len;
                }
                assert_eq!(at, count);
                assert_eq!(count, 14 * n - 2 * n.saturating_sub(1));
                assert!(all[count..].iter().all(|&word| word == u32::MAX));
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
    fn spark_batches_restore_mode_even_for_a_partial_tail() {
        let src: [[u32; 3]; 12] = core::array::from_fn(|i| [0x7680_8080, i as u32, 0xabcdef]);
        for count in 1..=Packet::SPARKS_PER_NODE {
            let mut words = [u32::MAX; 41];
            let end = 3 + count * 3;
            assert!(end - 1 <= 16);
            Packet::write_sparks(&mut words[1..=end], &src[..count]);
            assert_eq!(words[1], ((end - 1) as u32) << 24);
            assert_eq!(words[2], 0xe100_0425);
            assert_eq!(&words[3..end], src[..count].as_flattened());
            assert_eq!(words[end], 0xe100_0400);
            assert_eq!((words[0], words[end + 1]), (u32::MAX, u32::MAX));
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
