//! Art linked into the executable, coded per tile by game/build.rs `code_linked_art`, decoded straight into
//! VRAM when a screen needs it.

// In row_code.rs's code: the dialogue ornaments, the quick map's second page and the Knight's linked ability
// frames, `DIALOGUE_CODED`/`DIALOGUE_CODED_AT`, `MAP_2_CODED`/`MAP_2_CODED_AT`, `ABILITY_CODED`/`ABILITY_CODED_AT`
// (and `ABILITY_PALETTES`). In nibble_code.rs's code: the journal portraits, `PORTRAIT_CODED`/`PORTRAIT_CODED_AT`.
include!(concat!(env!("OUT_DIR"), "/linked_art.rs"));

/// Tile `index` of a coded set: its bytes in `coded`, between `at[index]` and `at[index + 1]`.
pub fn coded_tile(coded: &'static [u8], at: &[u16], index: usize) -> Option<&'static [u8]> {
    coded.get(usize::from(*at.get(index)?)..usize::from(*at.get(index + 1)?))
}

/// Decode a packbits coded tile (unpack.rs) of `len` texel bytes into `rect` of VRAM, straight into the GPU's
/// data port, so no staging buffer is needed. The caller has drained the GPU's DMA channel. Returns the decoded
/// byte count.
#[inline(never)]
pub fn upload(rect: psx_vram::VramRect, src: &[u8], len: usize) -> u32 {
    begin(&rect);
    crate::unpack::decode_words(src, len, psx_io::gpu::write_command);
    len as u32
}

/// `upload` for a tile in `row_code.rs`'s code, its rows as wide as `rect`.
#[inline(never)]
pub fn upload_rows(rect: psx_vram::VramRect, src: &[u8], len: usize) -> u32 {
    begin(&rect);
    crate::row_code::decode_words(src, usize::from(rect.w) * 2, len, psx_io::gpu::write_command);
    len as u32
}

/// `upload` for a tile in `nibble_code.rs`'s code, `rect` its size.
#[inline(never)]
pub fn upload_nibbles(rect: psx_vram::VramRect, src: &[u8]) -> u32 {
    begin(&rect);
    let (width, height) = (usize::from(rect.w) * 4, usize::from(rect.h));
    crate::nibble_code::decode_words(src, width, height, psx_io::gpu::write_command);
    (width * height / 2) as u32
}

fn begin(rect: &psx_vram::VramRect) {
    psx_io::gpu::wait_command_ready();
    psx_io::gpu::write_command(psx_hw::gpu::gp0::COPY_CPU_TO_VRAM);
    psx_io::gpu::write_command(psx_hw::gpu::pack_xy(rect.x, rect.y));
    psx_io::gpu::write_command(psx_hw::gpu::pack_xy(rect.w, rect.h));
}
