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
