/// A 64-byte resident table covers the admitted scenes (seven distinct
/// pairs at the high-water mark). Disc packaging and the guest both refuse
/// overflow. Keeping all 32 angle bits also preserves ambient tick periods.
pub const CAPACITY: usize = 8;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Launch {
    pub source_hi: u32,
    pub angle_offset: i32,
}
impl Launch {
    pub const fn new(source: u32, angle_offset: i32) -> Self {
        Self { source_hi: source & 0xffff_0000, angle_offset }
    }
}
