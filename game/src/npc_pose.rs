//! The clip an NPC's own FSMs last played on him outside his talk clip: Elderbug's `Turn Range` and `Call Range`,
//! Iselda's `Look Region`, the end clip as a talk closes, the keepers' `Shop Anim`, and the rooms' scripted NPCs.
//!
//! host/npc_sources.py cooks each NPC's clips (`NPC_SLOTS`, `TURN_SLOTS`, then the `EXTRA` roles it binds) and
//! data/npc_poses.rs tells which slot each role took. tk2d plays whatever the last `Tk2dPlayAnimation` asked for, so a
//! pose stands until the next one. An end clip that settles into `Idle` is cooked as its opening frames only, and the
//! draw goes back to `Idle` where they end (`standing`).
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../data/npc_poses.rs"));

/// Roles, in host/npc_sources.py `ROLES` order.
pub const TALK_LEFT_END: usize = 0;
pub const TALK_RIGHT_END: usize = 1;
pub const SHOP_START: usize = 2;
pub const SHOP_END: usize = 3;
pub const REACH: usize = 4;
pub const REACH_END: usize = 5;
pub const ENTER: usize = 6;
pub const LEAVE: usize = 7;
pub const CAST_START: usize = 8;
pub const CAST: usize = 9;
pub const CAST_END: usize = 10;
pub const FORM: usize = 11;
const _: () = assert!(FORM + 1 == ROLES);

/// One NPC's bound roles: the slot after `clip_base` (low seven bits), bit 7 set when the clip settles into `Idle`
/// as it ends, `NONE` for a role he has no clip for.
pub struct Poses {
    pub scene: u8,
    pub source: u32,
    /// Where he stands (Q16), which tells the Knight's side as his talk ends.
    pub x: i32,
    pub slots: [u8; ROLES],
}
const NONE: u8 = u8::MAX;
const SETTLES: u8 = 0x80;
/// NPCs of one scene that can hold a pose at once (Town: Elderbug and Zote).
const LIVE: usize = 2;

#[derive(Clone, Copy)]
pub struct Pose {
    source: u32,
    /// The clip slot after the NPC's `clip_base`.
    slot: u8,
    /// Started at the clip's loop section (`Tk2dPlayFrame`).
    held: bool,
    settles: bool,
    /// Scene ticks since it started; a pause stops it, as timeScale 0 does.
    age: u32,
}
struct State {
    scene: usize,
    live: [Option<Pose>; LIVE],
    /// The NPC speaking last tick.
    speaking: Option<u32>,
    talk_age: u32,
}
static mut STATE: State = State { scene: usize::MAX, live: [None; LIVE], speaking: None, talk_age: 0 };
/// The slot last played in the low byte, and how many have been played in the bits above (walk-elderbug-turn).
#[no_mangle]
pub static mut HK_NPC_TURN: u32 = 0;

fn state() -> &'static mut State {
    unsafe { &mut *(&raw mut STATE) }
}
/// A scene has loaded: every NPC stands on his default clip.
pub fn enter_scene(scene: usize) {
    *state() = State { scene, live: [None; LIVE], speaking: None, talk_age: 0 };
}
/// Cornifer and Salubra have their own conversations outside Convo.
/// Their 12 fps Talk clips have four opening frames before the loop.
pub fn talk_age() -> u32 {
    state().talk_age
}
/// Play clip slot `slot` on NPC `source` from its start, or from its loop section when `held`.
pub fn play(source: u32, slot: u8, held: bool) {
    start(Pose { source, slot: slot & !SETTLES, held, settles: slot & SETTLES != 0, age: 0 });
}
fn start(pose: Pose) {
    let live = &mut state().live;
    let at = live.iter().position(|p| p.is_some_and(|p| p.source == pose.source));
    let at = at.or_else(|| live.iter().position(Option::is_none)).unwrap_or(0);
    live[at] = Some(pose);
    unsafe { HK_NPC_TURN = ((HK_NPC_TURN >> 8) + 1) << 8 | u32::from(pose.slot) };
}
/// The NPC of this scene bound to `role`, with the slot it took.
#[inline(never)]
#[cfg_attr(target_arch = "mips", optimize(size))]
fn bound(role: usize, source: Option<u32>) -> Option<(u32, u8)> {
    let scene = state().scene;
    for p in &POSES {
        if p.scene as usize == scene && source.is_none_or(|s| s == p.source) && p.slots[role] != NONE {
            return Some((p.source, p.slots[role]));
        }
    }
    None
}
/// The slot `role` took on NPC `source`.
pub fn slot(source: u32, role: usize) -> Option<usize> {
    bound(role, Some(source)).map(|(_, slot)| usize::from(slot & !SETTLES))
}
/// Play `role` on NPC `source`; false when he has no clip for it.
#[cfg_attr(target_arch = "mips", optimize(size))]
pub fn play_role(source: u32, role: usize) -> bool {
    let found = bound(role, Some(source));
    if let Some((source, slot)) = found {
        play(source, slot, false);
    }
    found.is_some()
}
/// Play `role` on the scene's one NPC that has it (the keeper behind the counter).
#[cfg_attr(target_arch = "mips", optimize(size))]
pub fn play_in_scene(role: usize) {
    if let Some((source, slot)) = bound(role, None) {
        play(source, slot, false);
    }
}
/// One simulation tick: the poses age, and the NPC whose talk just ended plays the end clip for the Knight's side
/// (`Anim End`, `Check Direction 2`).
#[inline(never)]
#[cfg_attr(target_arch = "mips", optimize(size))]
pub fn tick(speaking: Option<u32>, hero_x: i32) {
    let s = state();
    for pose in s.live.iter_mut().flatten() {
        pose.age = pose.age.saturating_add(1);
    }
    let ended = s.speaking.filter(|_| speaking.is_none());
    s.talk_age = if speaking == s.speaking { s.talk_age.wrapping_add(1) } else { 0 };
    s.speaking = speaking;
    if let Some(source) = ended {
        let x = POSES.iter().find(|p| p.scene as usize == s.scene && p.source == source).map_or(0, |p| p.x);
        play_role(source, if hero_x >= x { TALK_RIGHT_END } else { TALK_LEFT_END });
    }
}
/// The slot and age NPC `source` stands on: his last pose, or `Idle` on the frame clock. `clip` reads a clip of his
/// (its start frame, count, Q16 rate, and wrap word); None when the view was cooked without that slot.
#[cfg_attr(target_arch = "mips", optimize(size))]
pub fn standing(source: u32, clock: u32, clip: impl Fn(usize) -> Option<[u32; 4]>) -> (usize, u32) {
    let Some(pose) = state().live.iter().flatten().find(|p| p.source == source) else {
        return (0, clock);
    };
    let Some(c) = clip(pose.slot as usize) else {
        return (0, clock);
    };
    let ticks = |frames: u32| (frames * 60 * 65536).div_ceil(c[2].max(1));
    if pose.settles {
        let opening = ticks(c[1]);
        return if pose.age >= opening { (0, pose.age - opening) } else { (pose.slot as usize, pose.age) };
    }
    (pose.slot as usize, pose.age + if pose.held { ticks(c[3] >> 16) } else { 0 })
}
