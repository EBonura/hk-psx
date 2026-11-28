//! hurt_fx.rs left out of the build (the `last-mask-fx` feature off): every entry point does nothing.
pub fn tick(_health: u16, _dead: bool, _at: [i32; 2]) {}
pub fn tick_unscaled() {}
pub fn death(_at: [i32; 2], _floor: i32, _facing: i32) {}
pub fn clear() {}
pub fn request(_needed: &mut [u16], _needed_len: &mut usize) -> bool {
    false
}
pub fn draw(_camera: (i32, i32), _parts: bool) -> u32 {
    0
}
