/// Rows of a `(slot, value)` table for one catalogue slot: the run of rows with that slot, which the
/// table (sorted by slot) holds together. Included by battle_gates.rs and by host/hk-build's
/// battle_gate_rows.rs test.
fn slot_rows(table: &'static [(u16, u16)], slot: usize) -> &'static [(u16, u16)] {
    let slot = slot as u16;
    let rest = &table[table.partition_point(|&(row, _)| row < slot)..];
    &rest[..rest.partition_point(|&(row, _)| row == slot)]
}
