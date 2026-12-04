//! What the critter-family cooker (host/hk-fsm `critter.rs`, host/critter_families.json) knows of one family whose placements
//! run their original trees beside a hand-written controller in a dev build: `pigeon_fsm` and `hatcher_fsm` read it.

pub struct CritterFamily {
    pub name: &'static str,
    /// The tree drives the family's placements in a dev build.
    pub interpreter: bool,
    /// The events the adapter hands the tree, in the row's order (255: the tree has none of that name).
    pub events: [u8; 4],
    /// The cooked string ids of the clips that stand for the controller's, in the adapter's order (u32::MAX: unnamed).
    pub clips: [u32; 4],
    /// `(string id, length in 60 Hz ticks)` of the once-clips the animation actions wait for (`Env::clips`).
    pub env_clips: [(u32, u16); 4],
    /// State ids of the first FSM that the adapter reads, in the row's order (255: none).
    pub states: [u8; 8],
    /// The FSM whose trigger volume is the hero's (255: none).
    pub trigger_fsm: u8,
}
