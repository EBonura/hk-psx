//! Source-order events for the frame's certified opaque tile owners.
//! Each (source draw, occupied row) gets one node. Reaching the source clears
//! every cell it owns in that row, leaving only strictly later draw owners.

// A retail list is keyed by the low seven draw bits. Store the remaining
// three bits and the layer in the free nibble above the 20 column bits.
// The full draw number and layer must match to retire any cell.
const FRONT_BIT: u32 = 1 << 20;
const OWNER_MASK: u32 = 15 << 20;
const ROW_SHIFT: u32 = 24;
pub struct Events<const DRAWS: usize, const HEADS: usize = DRAWS> {
    heads: [u16; HEADS],
    next: [u16; 300],
    masks: [u32; 300],
}
impl<const DRAWS: usize, const HEADS: usize> Events<DRAWS, HEADS> {
    pub const fn new() -> Self {
        assert!(DRAWS <= 1024 && (HEADS == 128 || HEADS == DRAWS));
        Self {
            heads: [0; HEADS],
            next: [0; 300],
            masks: [0; 300],
        }
    }
    #[inline]
    fn bucket(draw: usize) -> usize {
        if HEADS == 128 { draw & 127 } else { draw }
    }
    #[inline]
    fn owner(draw: usize, front: bool) -> u32 {
        ((draw as u32 >> 7) << 21) | (u32::from(front) * FRONT_BIT)
    }
    #[inline(never)]
    pub fn build(&mut self, owners: &[u16; 300], rows: &mut [u32; 15]) {
        self.heads.fill(0);
        let mut used = 0usize;
        for (row, cells) in owners.chunks_exact(20).enumerate() {
            let mut occupied = 0;
            let mut bit = 1;
            for &rank in cells {
                if rank != 0 {
                    occupied |= bit;
                    debug_assert!(rank <= 2048);
                    let owner = rank - 1;
                    let draw = (owner & 1023) as usize;
                    debug_assert!(draw < DRAWS);
                    let key = ((row as u32) << ROW_SHIFT) | Self::owner(draw, owner >= 1024);
                    let bucket = Self::bucket(draw);
                    let head = self.heads[bucket];
                    // Newest row first. Search only this row, checking
                    // both high draw bits and layer before merging cells.
                    let mut entry = head;
                    while entry != 0 {
                        let i = entry as usize - 1;
                        let word = self.masks[i];
                        if word & !0xfffff == key {
                            self.masks[i] |= bit;
                            break;
                        }
                        if word >> ROW_SHIFT != row as u32 {
                            entry = 0;
                            break;
                        }
                        entry = self.next[i];
                    }
                    if entry == 0 {
                        // Each new node owns a distinct cell, at most 300.
                        self.masks[used] = key | bit;
                        self.next[used] = head;
                        self.heads[bucket] = used as u16 + 1;
                        used += 1;
                    }
                }
                bit <<= 1;
            }
            rows[row] = occupied;
        }
    }
    #[inline]
    pub fn reach(&self, draw: usize, front: bool, rows: &mut [u32; 15]) {
        let mut entry = self.heads[Self::bucket(draw)];
        let owner = Self::owner(draw, front);
        while entry != 0 {
            let index = entry as usize - 1;
            let word = self.masks[index];
            if word & OWNER_MASK == owner {
                rows[(word >> ROW_SHIFT) as usize] &= !(word & 0xfffff);
            }
            entry = self.next[index];
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use psx_fx::NrLcg;
    #[test]
    fn compact_heads_retire_all_300_cells_even_with_shared_buckets_and_layers() {
        let mut small = Events::<1024, 128>::new();
        for seed in [0, 2, 7, 15, 127] {
            let owners = core::array::from_fn(|i| {
                let rank = ((i + seed) % 16) * 128 + (i % 20 / 16 + seed) % 128;
                rank as u16 + 1
            });
            let mut rows = [0; 15];
            small.build(&owners, &mut rows);
            for owner in 0..2048 {
                small.reach(owner & 1023, owner >= 1024, &mut rows);
                for (y, &row) in rows.iter().enumerate() {
                    for x in 0..20 {
                        assert_eq!(row & (1 << x) != 0, owners[y * 20 + x] as usize > owner + 1);
                    }
                }
            }
        }
    }
    #[test]
    fn events_match_strict_owner_order_through_both_source_passes() {
        let mut seed = 0x318f09abu32;
        let mut events = Events::<480>::new();
        for round in 0..200 {
            let front: [bool; 480] = core::array::from_fn(|i| (i * 7 + round) % 5 == 0);
            let owners = core::array::from_fn(|_| {
                seed = NrLcg::step(seed);
                if seed & 3 == 0 {
                    0
                } else {
                    let d = (seed as usize >> 8) % 480;
                    d as u16 + 1 + if front[d] { 1024 } else { 0 }
                }
            });
            let mut rows = [u32::MAX; 15];
            events.build(&owners, &mut rows);
            for pass in [false, true] {
                for d in 0..480 {
                    if front[d] != pass {
                        continue;
                    }
                    events.reach(d, pass, &mut rows);
                    let rank = d as u16 + 1 + if pass { 1024 } else { 0 };
                    for y in 0..15 {
                        let expected = (0..20).fold(0, |bits, x| {
                            bits | if owners[y * 20 + x] > rank { 1 << x } else { 0 }
                        });
                        assert_eq!(rows[y], expected, "round{round} pass{pass} draw{d} row{y}");
                    }
                }
            }
            assert_eq!(rows, [0; 15]);
        }
    }
    #[test]
    fn empty_rebuild_discards_previous_heads_and_uninitialized_links_are_never_read() {
        let mut events = Events::<480>::new();
        let mut rows = [0; 15];
        events.build(&[480; 300], &mut rows);
        events.reach(479, false, &mut rows);
        assert_eq!(rows, [0; 15]);
        events.build(&[0; 300], &mut rows);
        for d in 0..480 {
            events.reach(d, false, &mut rows);
            events.reach(d, true, &mut rows);
        }
        assert_eq!(rows, [0; 15]);
    }

    #[test]
    fn row_nodes_coalesce_separated_cells_and_preserve_other_row_bits() {
        let mut events = Events::<480>::new();
        let owners = core::array::from_fn(|tile| match tile % 20 {
            0 | 4 | 19 => 480,
            1 | 3 | 18 => 1025,
            _ => 0,
        });
        let mut rows = [u32::MAX; 15];
        events.build(&owners, &mut rows);
        // Two sources across fifteen rows require thirty nodes, even though
        // each owns several non-adjacent cells in every row.
        for draw in [0, 479] {
            let mut entry = events.heads[draw];
            let mut seen = 0u16;
            let mut count = 0;
            while entry != 0 {
                let i = entry as usize - 1;
                let row = events.masks[i] >> ROW_SHIFT;
                assert_eq!(seen & (1 << row), 0);
                seen |= 1 << row;
                count += 1;
                entry = events.next[i];
            }
            assert_eq!(count, 15);
            assert_eq!(seen, 0x7fff);
        }
        for row in &mut rows {
            *row |= 0xfff00000;
        }
        events.reach(479, false, &mut rows);
        assert_eq!(rows, [0xfff00000 | (1 << 1) | (1 << 3) | (1 << 18); 15]);
        events.reach(479, false, &mut rows);
        events.reach(0, true, &mut rows);
        assert_eq!(rows, [0xfff00000; 15]);
        assert_eq!(core::mem::size_of::<Events<480>>(), 2760);
    }
    #[test]
    fn maximum_nodes_and_rebuilds_match_independent_owner_scan() {
        let mut events = Events::<480>::new();
        let mut rows = [0; 15];
        // Every cell has a distinct source: this exercises all 300 nodes.
        // Repeat with dense sharing and no owners to expose stale links.
        for mode in 0..4 {
            let owners = core::array::from_fn(|tile| match mode {
                0 => tile as u16 + 1,
                1 => {
                    if tile % 3 == 0 {
                        0
                    } else {
                        480
                    }
                }
                2 => {
                    if tile % 2 == 0 {
                        1025
                    } else {
                        1504
                    }
                }
                _ => 0,
            });
            events.build(&owners, &mut rows);
            let mut remaining = owners;
            // Correctness also holds when sources are reached repeatedly or
            // out of order; this independently checks each source's ownership.
            for draw in (0..480).rev() {
                events.reach(draw, false, &mut rows);
                events.reach(draw, true, &mut rows);
                for owner in &mut remaining {
                    if *owner == draw as u16 + 1 || *owner == draw as u16 + 1025 {
                        *owner = 0;
                    }
                }
                for y in 0..15 {
                    assert_eq!(
                        rows[y],
                        (0..20).fold(0, |bits, x| bits
                            | if remaining[y * 20 + x] != 0 {
                                1 << x
                            } else {
                                0
                            })
                    );
                }
            }
            assert_eq!(rows, [0; 15]);
        }
    }

    #[test]
    fn last_draw_interleaves_both_layers_in_every_row() {
        let mut events = Events::<1024>::new();
        let mut rows = [0; 15];
        let owners = core::array::from_fn(|i| if i % 2 == 0 { 1024 } else { 2048 });
        events.build(&owners, &mut rows);
        assert_eq!(events.heads[1023], 30);
        events.reach(1023, true, &mut rows);
        assert_eq!(rows, [0x55555; 15]);
        events.reach(1023, false, &mut rows);
        assert_eq!(rows, [0; 15]);
    }

    #[test]
    fn layer_passes_keep_front_owners_until_back_geometry_is_drawn() {
        let mut events = Events::<480>::new();
        let mut owners = [0u16; 300];
        // Back draw 0 owns the left tile; front draw 0 owns the right tile.
        // The front source is deliberately visited at the same authored index:
        // layer order, rather than source index, controls retirement.
        owners[0] = 1;
        owners[1] = 1025;
        let mut rows = [0u32; 15];
        events.build(&owners, &mut rows);
        // Back pass: retire only back owners. The front tile remains a later
        // owner and therefore still hides any back primitive beneath it.
        events.reach(0, false, &mut rows);
        assert_eq!(rows[0], 1 << 1);
        // Front pass: now retire the front owner and finish the frame.
        events.reach(0, true, &mut rows);
        assert_eq!(rows[0], 0);
    }
}
