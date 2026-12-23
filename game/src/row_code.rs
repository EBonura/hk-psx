//! Run-length coded texels that can also repeat the row above: unpack.rs's literals and runs, plus a
//! token that copies bytes from one row back. Sprites and map art repeat much of each row in the next,
//! which a run of one byte cannot say. A tile is coded on its own; `stride` is its row in bytes.
//!
//! A token below 0x80 is a literal of token + 1 bytes; 0x80 to 0xbf a run of (token & 0x3f) + 2 copies
//! of the next byte; from 0xc0 (token & 0x3f) + 1 bytes, each the one `stride` bytes before it.
//!
//! The encoder is in game/build.rs, which runs this decoder over every tile it codes.

/// The longest row a tile may have, in bytes (the quick map's page: 256 texels).
pub const MAX_STRIDE: usize = 128;

/// The first `len` bytes of a tile with rows of `stride` bytes, as little-endian words handed to `sink` in
/// order; `len` is a multiple of four or the last word is padded with zeros.
#[cfg_attr(target_arch = "mips", optimize(size))]
pub fn decode_words(src: &[u8], stride: usize, len: usize, mut sink: impl FnMut(u32)) {
    let mut ring = [0u8; MAX_STRIDE];
    let (mut at, mut pos) = (0usize, 0usize);
    let (mut word, mut fill) = (0u32, 0u32);
    while pos < len {
        let token = usize::from(src[at]);
        at += 1;
        let (count, kind) = if token < 0x80 {
            (token + 1, 0)
        } else if token < 0xc0 {
            ((token & 0x3f) + 2, 1)
        } else {
            ((token & 0x3f) + 1, 2)
        };
        let value = if kind == 1 {
            at += 1;
            src[at - 1]
        } else {
            0
        };
        for _ in 0..count.min(len - pos) {
            let byte = match kind {
                0 => {
                    at += 1;
                    src[at - 1]
                }
                1 => value,
                _ => ring[pos.wrapping_sub(stride) & (MAX_STRIDE - 1)],
            };
            ring[pos & (MAX_STRIDE - 1)] = byte;
            word |= u32::from(byte) << (fill * 8);
            fill += 1;
            pos += 1;
            if fill == 4 {
                sink(word);
                (word, fill) = (0, 0);
            }
        }
    }
    if fill != 0 {
        sink(word);
    }
}
