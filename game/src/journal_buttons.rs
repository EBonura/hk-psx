// resources.assets:23716, Enemy List / Item List Control. RS Up and
// RS Down add -6 or +6 before clamping. A digital pad uses L2 and R2.
pub const PAGE_UP: u16 = 1 << 8;
pub const PAGE_DOWN: u16 = 1 << 9;
pub fn stick_page(y: i16, threshold: i16) -> u16 {
    if y < -threshold { PAGE_UP } else if y > threshold { PAGE_DOWN } else { 0 }
}
