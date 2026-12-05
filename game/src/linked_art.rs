//! Art linked into the executable as packbits code (game/build.rs `code_linked_art`, the format of
//! unpack.rs), decoded straight into VRAM when a screen needs it.

// The dialogue ornaments and journal portraits, coded per tile by game/build.rs `code_linked_art`:
// `DIALOGUE_CODED`/`DIALOGUE_CODED_AT`, `PORTRAIT_CODED`/`PORTRAIT_CODED_AT`, `MAP_2_CODED`/`MAP_2_CODED_AT`.
include!(concat!(env!("OUT_DIR"), "/linked_art.rs"));

/// Tile `index` of a coded set: its bytes in `coded`, between `at[index]` and `at[index + 1]`.
pub fn coded_tile(coded: &'static [u8], at: &[u16], index: usize) -> Option<&'static [u8]> {
    coded.get(usize::from(*at.get(index)?)..usize::from(*at.get(index + 1)?))
}

/// Decode a coded tile of `len` texel bytes into `rect` of VRAM, straight into the GPU's data port, so no
/// staging buffer is needed. The caller has drained the GPU's DMA channel. Returns the decoded byte count.
#[inline(never)]
pub fn upload(rect: psx_vram::VramRect, src: &[u8], len: usize) -> u32 {
    psx_io::gpu::wait_command_ready();
    psx_io::gpu::write_command(psx_hw::gpu::gp0::COPY_CPU_TO_VRAM);
    psx_io::gpu::write_command(psx_hw::gpu::pack_xy(rect.x, rect.y));
    psx_io::gpu::write_command(psx_hw::gpu::pack_xy(rect.w, rect.h));
    crate::unpack::decode_words(src, len, psx_io::gpu::write_command);
    len as u32
}
