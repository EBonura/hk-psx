// Whole sectors reserved in the scene suffix. The guest checks this
// against the concrete pool layout and the warm replay uses the same size.
pub const EXTRA_BYTES: usize = 45 * 2048;
