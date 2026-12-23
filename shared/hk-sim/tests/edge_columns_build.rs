//! `EdgeColumns::build` against the three-pass build it replaced (kept here as the reference), on every cooked
//! room's edges in data/regions (skipped on a checkout that has not cooked), with the exclusions the world applies
//! (zeroed edges), in both orientations (the coins' row index swaps x and y), and on synthetic soups with edges past
//! the world limit. The index must be the same value, field for field.
use hk_sim::runner_senses::{EdgeColumns, EdgeMask, WORLD_LIMIT};
use hk_sim::{empty_edge, ONE};
use psx_math::Wide;
use std::path::PathBuf;

fn terrain_ok(e: &[i32; 4]) -> bool {
    e.iter().all(|v| (-WORLD_LIMIT..=WORLD_LIMIT).contains(v))
}
fn reference(edges: &[[i32; 4]]) -> (i32, u32, [EdgeMask; EdgeColumns::COLUMNS]) {
    const COLUMNS: usize = EdgeColumns::COLUMNS;
    let edges = &edges[..edges.len().min(128)];
    let live = |e: &[i32; 4]| !empty_edge(e) && terrain_ok(e);
    let left = edges.iter().filter(|e| live(e)).map(|e| e[0].min(e[2])).min().unwrap_or(0);
    let right = edges.iter().filter(|e| live(e)).map(|e| e[0].max(e[2])).max().unwrap_or(0);
    let mut shift = 0;
    while shift < 31 && Wide::of(right).sub_w(Wide::of(left)).sar(shift) >= Wide::of(COLUMNS as i32) {
        shift += 1;
    }
    let column = |x: i32| {
        Wide::of(x).sub_w(Wide::of(left)).sar(shift).clamp(Wide::ZERO, Wide::of(COLUMNS as i32 - 1)).low() as usize
    };
    let mut columns = [[0u32; 4]; COLUMNS];
    for (i, e) in edges.iter().enumerate() {
        if empty_edge(e) {
            continue;
        }
        let (first, last) = if terrain_ok(e) { (column(e[0].min(e[2])), column(e[0].max(e[2]))) } else { (0, COLUMNS - 1) };
        for c in &mut columns[first..=last] {
            c[i / 32] |= 1 << (i % 32);
        }
    }
    (left, shift, columns)
}
fn same(edges: &[[i32; 4]]) {
    assert_eq!(EdgeColumns::build(edges).parts(), reference(edges), "edges {edges:?}");
    let swapped: Vec<[i32; 4]> = edges.iter().map(|e| [e[1], e[0], e[3], e[2]]).collect();
    assert_eq!(EdgeColumns::build(&swapped).parts(), reference(&swapped), "swapped {swapped:?}");
}
fn rooms() -> Vec<Vec<[i32; 4]>> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data/regions");
    let Ok(list) = std::fs::read_dir(&dir) else { return Vec::new() };
    let mut rooms = Vec::new();
    for entry in list {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|x| x != "hk") {
            continue;
        }
        let bytes = std::fs::read(&path).unwrap();
        let Ok(room) = hk_format::Room::parse(&bytes) else { continue };
        rooms.push((0..room.counts[5]).map(|i| room.edge(i)).collect());
    }
    rooms
}
#[test]
fn build_matches_the_reference_on_every_cooked_room_and_its_exclusions() {
    let rooms = rooms();
    let mut seed = 0x2545_f491u32;
    let mut next = |n: u32| {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed % n
    };
    let mut checked = 0;
    for edges in &rooms {
        same(edges);
        // Exclusions zero an edge in place (fill_edges): a few at random, every edge alone, and all of them.
        for _ in 0..8 {
            let mut cut = edges.clone();
            for _ in 0..1 + next(6) {
                if !cut.is_empty() {
                    let i = next(cut.len() as u32) as usize;
                    cut[i] = [0; 4];
                }
            }
            same(&cut);
        }
        for i in 0..edges.len().min(130) {
            let mut cut = edges.clone();
            cut[i] = [0; 4];
            same(&cut);
        }
        same(&vec![[0; 4]; edges.len()]);
        checked += 1;
    }
    eprintln!("{checked} cooked rooms");
    if std::fs::read_dir(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data/regions")).is_ok() {
        assert!(checked > 1000, "only {checked} rooms parsed");
    }
}
#[test]
fn build_matches_the_reference_on_soups_with_rejected_and_point_edges() {
    let mut seed = 0x9e37_79b9u32;
    let mut next = |n: i32| {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        (seed % n as u32) as i32
    };
    for round in 0..4000 {
        let span = [1, 8, 40, 200, 1000][round % 5];
        let count = next(160) as usize;
        let edges: Vec<[i32; 4]> = (0..count)
            .map(|_| {
                let x = (next(2 * span) - span) * ONE / 2 + next(ONE);
                let y = (next(span) - span / 2) * ONE / 2;
                match next(12) {
                    0 => [0; 4],
                    1 => [x, y, WORLD_LIMIT + 1 + next(ONE), y],
                    2 => [-WORLD_LIMIT, y, WORLD_LIMIT, y],
                    3 => [x, y, x, y],
                    4 => [x, y, x + next(6 * ONE), y + next(6 * ONE) - 3 * ONE],
                    5..=7 => [x, y, x, y + next(8 * ONE) - 4 * ONE],
                    _ => [x, y, x + next(12 * ONE) - 6 * ONE, y],
                }
            })
            .map(|e| if e != [0; 4] && e.iter().take(4).any(|v| *v > WORLD_LIMIT) { e } else { e.map(|v| v.clamp(-WORLD_LIMIT, WORLD_LIMIT)) })
            .collect();
        same(&edges);
    }
}

/// The actor terrain copies (`enemies::ActorEdges`) under `edge_block` and under the round-robin it replaced, side by
/// side on the same requests: every request must get a copy equal to a fresh fill of its key (so equal between the
/// two), whatever the order. The requests are the enemy pass's: per tick the advancing actors' views in slot order,
/// keyed (target view, active view, edge epoch). They include Crossroads_07's five views a tick, a view change
/// (another active view), epoch moves (a break, an exclusion) and actors coming into and leaving range.
#[test]
fn edge_block_copies_equal_fresh_fills_and_refill_less_than_round_robin() {
    assert_cache::<2>();
    assert_cache::<4>();
}

fn assert_cache<const SLOTS: usize>() {
    use hk_sim::runner_senses::edge_block;
    type Key = (usize, usize, u32);
    // The copy a key gets: any value that differs per key and per epoch stands for the edges.
    let fill = |k: Key| -> u64 { (k.0 as u64) << 40 ^ (k.1 as u64) << 20 ^ k.2 as u64 ^ 0x5555 };
    struct Cache<const SLOTS: usize> {
        keys: [Key; SLOTS],
        copies: [u64; SLOTS],
        used: [u8; SLOTS],
        last: u8,
        next: usize,
        fills: usize,
    }
    let new = || Cache { keys: [(usize::MAX, 0, 0); SLOTS], copies: [0; SLOTS], used: [0; SLOTS], last: 0, next: 0, fills: 0 };
    let (mut slots, mut robin) = (new(), new());
    let mut seed = 0x1234_5677u32;
    let mut next = |n: u32| {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed % n
    };
    let (mut active, mut epoch) = (1usize, 0u32);
    let mut views: Vec<usize> = vec![1, 2, 3, 4, 5];
    let mut steady = (0, 0, 0);
    let mut before = (0usize, 0u32);
    for tick in 0..20_000u32 {
        match tick % 500 {
            100 => epoch += 1,
            200 => active = 1 + next(6) as usize,
            300 => {
                views = (0..1 + next(7)).map(|_| 1 + next(9) as usize).collect();
            }
            _ => {}
        }
        if next(40) == 0 {
            epoch += 1;
        }
        // Actors in slot order: two or three to a view, repeated each tick.
        let order: Vec<usize> = views.iter().flat_map(|&v| std::iter::repeat_n(v, 2)).collect();
        let fills = (slots.fills, robin.fills);
        for &target in &order {
            let key = (target, active, epoch);
            let none = (usize::MAX, 0, 0);
            let (slot, hit) = edge_block(&mut slots.keys, &mut slots.used, &mut slots.last, key, none, tick as u8, false);
            if !hit {
                slots.copies[slot] = fill(key);
                slots.fills += 1;
            }
            let got = slots.copies[slot];
            let r = match robin.keys.iter().position(|k| *k == key) {
                Some(r) => r,
                None => {
                    let r = robin.next;
                    robin.next = (r + 1) % SLOTS;
                    robin.keys[r] = key;
                    robin.copies[r] = fill(key);
                    robin.fills += 1;
                    r
                }
            };
            assert_eq!(got, fill(key), "tick {tick}");
            assert_eq!(got, robin.copies[r], "tick {tick}");
        }
        // Ticks with the same five views, active view and epoch as the tick before.
        let unchanged = before == (active, epoch);
        before = (active, epoch);
        if views == [1, 2, 3, 4, 5] && unchanged && tick % 500 > 10 {
            steady.0 += slots.fills - fills.0;
            steady.1 += robin.fills - fills.1;
            steady.2 += 1;
        }
    }
    eprintln!("fills {} against round-robin {}; five views a tick: {} against {} over {} ticks", slots.fills, robin.fills, steady.0, steady.1, steady.2);
    assert!(slots.fills < robin.fills);
    // Pin all but one slot when the five-view working set overflows.
    assert_eq!(steady.1, 5 * steady.2);
    assert_eq!(steady.0, (6 - SLOTS) * steady.2);
}

/// Views of both sizes over four blocks: a copy must never be served once any of its blocks went to another view.
#[test]
fn wide_and_narrow_views_never_share_a_block() {
    use hk_sim::runner_senses::edge_block;
    let mut seed = 0x9876_1234u32;
    let mut next = |n: u32| {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed % n
    };
    let (mut keys, mut used, mut last) = ([usize::MAX; 4], [0u8; 4], 0u8);
    let mut blocks = [usize::MAX; 4];
    let (mut hits, mut asked) = (0, 0);
    for tick in 0..50_000u32 {
        let base = (tick / 400) as usize % 5;
        for v in 0..1 + next(5) as usize {
            let key = base + v;
            let wide = key % 3 == 0;
            let (slot, hit) = edge_block(&mut keys, &mut used, &mut last, key, usize::MAX, tick as u8, wide);
            let own = slot..slot + 1 + usize::from(wide);
            assert!(!wide || slot % 2 == 0);
            if hit {
                assert!(blocks[own.clone()].iter().all(|b| *b == key), "tick {tick} view {key}: {blocks:?}");
            }
            blocks[own].fill(key);
            hits += u32::from(hit);
            asked += 1;
        }
    }
    assert!(hits * 2 > asked, "{hits} of {asked}");
}

/// A body stepped with each sweep's near edges moves as one that reads every edge.
#[test]
fn a_step_over_near_edges_is_the_step_over_all() {
    use hk_sim::{Params, Player};
    let mut seed = 0x3141_5926u32;
    let mut next = |n: i32| {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        (seed % n as u32) as i32
    };
    let mut landed = 0;
    for _ in 0..20_000 {
        let edges: Vec<[i32; 4]> = (0..next(150))
            .map(|_| {
                // Quarter units, so bodies meet edges end to end as authored rooms do.
                let mut at = |n: i32| (next(n) - n / 2) * ONE / 4;
                let (x, y, w, h) = (at(120), at(80), at(48), at(24));
                match next(6) {
                    0 => [0; 4],
                    1 | 2 => [x, y, x, y + h],
                    3 | 4 => [x, y, x + w, y],
                    _ => [x, y, x + w, y + h],
                }
            })
            .collect();
        let columns = EdgeColumns::build(&edges);
        let p = Params {
            speed: next(24) * ONE,
            jump: 16 * ONE,
            gravity: next(60) * ONE,
            fall: 20 * ONE,
            hold_ticks: 9,
            half_width: 1 + next(2 * ONE),
            bottom: -next(2 * ONE),
            top: next(2 * ONE),
            ..Params::ZERO
        };
        let mut all = Player::spawn((next(48) - 24) * ONE / 4, (next(48) - 24) * ONE / 4);
        all.has_walljump = next(2) == 0;
        let mut few = Player::spawn(all.x, all.y);
        few.has_walljump = all.has_walljump;
        for _ in 0..30 {
            let (dir, jump) = (next(3) - 1, next(3) != 0);
            all.step(p, dir, jump, edges.len(), |i| edges[i]);
            few.step_near(p, dir, jump, edges.len(), |i| edges[i], Some(&columns));
            let state = |b: &Player| (b.x, b.y, b.vy, b.grounded, b.jumping, b.head_bump, b.touching_wall, b.animation);
            assert_eq!(state(&few), state(&all));
            landed += i32::from(all.grounded);
        }
    }
    assert!(landed > 5_000, "{landed}");
}
