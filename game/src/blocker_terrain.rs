//! The Blockers' `Terrain Block` children, lifted when their Blocker dies.
//!
//! The world cook bakes each block as ordinary terrain; in the source the
//! Blocker GameObject is destroyed on death with the block under it, and its
//! `PersistentBoolItem` keeps it destroyed across reloads and the card. So the
//! state lives in `persist` (kind `Enemy`, local id the Blocker's index here)
//! and `apply` drops a dead Blocker's block edges from the view's terrain, the
//! way `battle_gates::apply` drops an open gate's. `host/blocker_terrain.py`
//! is the cooked join.
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../data/blocker_terrain.rs"
));
use crate::persist::{self, Kind};

const _: () = assert!(BLOCKERS <= 8, "the dead set is one u8");

/// Blockers the store holds as dead, one bit each; the evidence a replay reads.
#[no_mangle]
pub static mut HK_BLOCKERS_DEAD: u32 = 0;

/// Rebuild after a kill or a store replacement. A loaded bench need not
/// share any terrain with a defeated Elder, so applying view edges is too late.
#[inline(never)]
pub fn publish_deaths() {
    let mut mask = 0;
    for i in 0..BLOCKERS {
        if dead_index(i) {
            mask |= 1 << i;
        }
    }
    unsafe { HK_BLOCKERS_DEAD = mask }
}

fn index(scene: usize, source_id: u32) -> Option<usize> {
    SOURCES
        .iter()
        .position(|&(s, id)| s as usize == scene && id == source_id)
}
fn dead_index(i: usize) -> bool {
    persist::get(Kind::Enemy, SOURCES[i].0 as usize, i).is_some()
}
/// Whether this placement is a Blocker the store already holds as dead, so
/// seating it would bring back what the source destroyed.
pub fn dead(scene: usize, source_id: u32) -> bool {
    index(scene, source_id).is_some_and(dead_index)
}
/// PlayerData `shaman` after an Elder Baldur's death: its `EnemyDeathEffects` spawns `Corpse Blocker`, whose
/// `corpse` FSM starts in `Shaman Update`: 3 (the Trapped Shaman heard) becomes 4, 2 (the spell taken, he not yet
/// heard) becomes 5, anything else stays (host/shaman.py pins those states). Every Blocker shares that corpse, so
/// any Baldur's death does it, the Ancestral Mound's or another's. The `UPDATE SHAMAN` it broadcasts is the Mound's
/// `Check Active`, which game/src/shaman.rs reads from the field every tick.
pub fn shaman_update(shaman: i32) -> i32 {
    match shaman {
        3 => 4,
        2 => 5,
        other => other,
    }
}
/// Route telemetry: Baldur deaths that moved `shaman` (`shaman_update`).
#[no_mangle]
pub static mut HK_SHAMAN_UPDATES: u32 = 0;
/// A kill: record it, the source's `PersistentBoolItem` going true.
pub fn killed(scene: usize, source_id: u32) {
    {
        let pd = crate::player_data::store();
        let before = pd.get(crate::player_data::SHAMAN);
        let after = shaman_update(before);
        if after != before {
            pd.set(crate::player_data::SHAMAN, after);
            persist::publish();
            unsafe {
                HK_SHAMAN_UPDATES += 1;
            }
        }
    }
    if let Some(i) = index(scene, source_id) {
        persist::set(Kind::Enemy, scene, i, 1);
        publish_deaths();
        crate::world::scripted_terrain_changed();
    }
}
/// Drop every dead Blocker's block edges from this view's terrain, after the
/// Lifeblood refresh and beside the gates' exclusions.
pub fn apply(state: &mut crate::world::State, region: usize) {
    let slot = region as u16;
    let first = REGIONS.partition_point(|&(row, _, _)| row < slot);
    for &(row, blocker, edges) in &REGIONS[first..] {
        if row != slot {
            break;
        }
        if dead_index(blocker as usize) {
            state.append_script_edges(edges);
        }
    }
}
