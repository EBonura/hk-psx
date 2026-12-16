//! Four-bit texels under an adaptive binary range code, for art drawn one tile at a time and rarely (the
//! journal portraits): each texel is four bits, most significant first, and a bit's chance is the mean of two
//! learnt ones, one under the texel to the left and one under the texel above. A tile is coded on its own.
//!
//! The encoder is in game/build.rs, which runs this decoder over every tile it codes.

/// Texels of the widest tile.
pub const MAX_WIDTH: usize = 128;
/// How far a chance moves toward the bit just seen, in 256ths, by how many it has seen (the last for good).
const RATE: [u16; 16] = [160, 98, 71, 56, 46, 39, 34, 30, 27, 24, 22, 20, 18, 16, 13, 10];

/// The chances that a bit is clear: 12 bits over the 4-bit count of bits seen.
pub struct Model([[[u16; 16]; 16]; 2]);

impl Model {
    pub const fn new() -> Self {
        Self([[[2048 << 4; 16]; 16]; 2])
    }

    /// The chance out of 4096 that the bit at `node` is clear, beside `left` and under `up`.
    #[inline(always)]
    pub fn chance(&self, left: usize, up: usize, node: usize) -> u32 {
        (u32::from(self.0[0][left & 15][node & 15] >> 4) + u32::from(self.0[1][up & 15][node & 15] >> 4)) >> 1
    }

    /// Learn the bit that came.
    #[inline(always)]
    pub fn learn(&mut self, left: usize, up: usize, node: usize, bit: bool) {
        let [beside, under] = &mut self.0;
        for cell in [&mut beside[left & 15][node & 15], &mut under[up & 15][node & 15]] {
            let (chance, seen) = (u32::from(*cell >> 4), usize::from(*cell & 15));
            let rate = u32::from(RATE[seen]);
            let moved = if bit {
                chance - ((chance * rate) >> 8)
            } else {
                chance + (((4096 - chance) * rate) >> 8)
            };
            *cell = (moved.clamp(32, 4064) << 4) as u16 | (seen + 1).min(15) as u16;
        }
    }
}

/// Decode a tile `width` texels (a multiple of four) by `height`, as the little-endian words of its rows handed
/// to `sink` in order; an odd last halfword is padded with zeros. Bytes past the end of `src` read as zero.
#[cfg_attr(target_arch = "mips", optimize(size))]
pub fn decode_words(src: &[u8], width: usize, height: usize, mut sink: impl FnMut(u32)) {
    let mut model = Model::new();
    let mut above = [0u8; MAX_WIDTH];
    let mut at = 0;
    let mut next = || {
        let byte = src.get(at).copied().unwrap_or(0);
        at += 1;
        u32::from(byte)
    };
    let (mut range, mut code) = (u32::MAX, 0u32);
    for _ in 0..4 {
        code = code << 8 | next();
    }
    let (mut word, mut fill) = (0u32, 0u32);
    for _ in 0..height {
        let mut left = 0;
        for cell in above.iter_mut().take(width) {
            let up = usize::from(*cell);
            let mut node = 1;
            while node < 16 {
                let bound = (range >> 12) * model.chance(left, up, node);
                let bit = code >= bound;
                if bit {
                    code -= bound;
                    range -= bound;
                } else {
                    range = bound;
                }
                while range < 1 << 24 {
                    range <<= 8;
                    code = code << 8 | next();
                }
                model.learn(left, up, node, bit);
                node = node << 1 | usize::from(bit);
            }
            left = node & 15;
            *cell = left as u8;
            word |= (left as u32) << fill;
            fill += 4;
            if fill == 32 {
                sink(word);
                (word, fill) = (0, 0);
            }
        }
    }
    if fill != 0 {
        sink(word);
    }
}
