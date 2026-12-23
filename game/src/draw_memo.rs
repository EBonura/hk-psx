//! One byte per warm draw on a retail machine. Keep the costly texture and
//! occlusion classifications. FRONT is already in the resident record, so
//! use its bit for the common axis projection. Recover the corner ordering
//! of rotated draws only on a region bind, never in the draw loop.
use super::{FRONT, scenery_bounds};

#[inline(always)]
pub fn pack(info: u16) -> u8 {
    ((info >> 8) as u8 & !FRONT) | u8::from(info as u8 == scenery_bounds::AXIS)
}

#[inline(always)]
pub fn unpack(flags: u8, front: u16, xy: &[i32; 8]) -> u16 {
    let key = if flags & FRONT != 0 {
        scenery_bounds::AXIS
    } else {
        scenery_bounds::local_indices(xy)
    };
    let full = (flags & !FRONT) | u8::from(front != 0) * FRONT;
    (u16::from(full) << 8) | u16::from(key)
}
