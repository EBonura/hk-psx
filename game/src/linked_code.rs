//! Which decoder reads a table of linked art. game/build.rs `code_linked_art` writes `NAME_CODE` beside each
//! `NAME_CODED`, and a linked tile reaches VRAM only through `linked_art::upload_coded`, which takes that constant,
//! so a caller cannot pick a decoder of its own (the shop's row coded tiles once went through packbits and trapped
//! on the 2 MiB disc). shared/hk-sim/tests/linked_art_codes.rs decodes every table through `decode`.

/// Poll between complete GP0 uploads. One 81-row quick-map transaction
/// previously ran through two VBlanks while loading the Crossroads.
pub const MAP_STRIP_ROWS: u16 = 16;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Code {
    /// row_code.rs: packbits plus copies of the row above.
    Rows,
    /// nibble_code.rs: the adaptive range code of the journal portraits.
    Nibbles,
}

/// The first `len` bytes of a tile `w` halfwords wide and `h` rows high, coded in `code`, as little-endian words
/// handed to `sink` in order.
#[inline(always)]
pub fn decode(code: Code, src: &[u8], w: usize, h: usize, len: usize, sink: impl FnMut(u32)) {
    match code {
        Code::Rows => crate::row_code::decode_words(src, w * 2, len, sink),
        Code::Nibbles => crate::nibble_code::decode_words(src, w * 4, h, sink),
    }
}
