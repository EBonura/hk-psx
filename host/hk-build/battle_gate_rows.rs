//! The guest's `slot_rows` (game/src/slot_rows.rs) on the cooked False Knight floor tables: the same rows
//! as the iterator form it replaced (a take-while from the first row of the slot), for every slot.
#![cfg(test)]
#![allow(dead_code)]
include!("../../data/false_knight_floor.rs");
include!("../../game/src/slot_rows.rs");

fn iterator_rows(table: &'static [(u16, u16)], slot: usize) -> Vec<u16> {
    let slot = slot as u16;
    let first = table.partition_point(|&(row, _)| row < slot);
    table[first..].iter().take_while(move |&&(row, _)| row == slot).map(|&(_, v)| v).collect()
}

#[test]
fn slot_rows_match_the_iterator_form_on_the_cooked_tables() {
    let mut rows = 0;
    for table in [&FK_FLOOR_NORMAL_DRAWS[..], &FK_ARMOUR_DRAWS[..], &FK_BREAK_FLOOR_EDGES[..]] {
        let last = table.iter().map(|r| r.0 as usize).max().expect("cooked rows");
        for slot in 0..last + 3 {
            let new: Vec<u16> = slot_rows(table, slot).iter().map(|r| r.1).collect();
            assert_eq!(new, iterator_rows(table, slot), "slot {slot}");
            rows += new.len();
        }
    }
    assert_eq!(rows, FK_FLOOR_NORMAL_DRAWS.len() + FK_ARMOUR_DRAWS.len() + FK_BREAK_FLOOR_EDGES.len());
}
