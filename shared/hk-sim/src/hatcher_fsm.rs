//! The Hatcher and the Hatcher Baby on the HKFSM03 kernel: each placement's original trees (host/critter_families.json rows
//! `hatcher`: the `Hatcher` FSM with the `alert_range` FSM of its `Alert Range New` child; `hatcher_baby`: the `Control` FSM)
//! as an alternative to the hand-written controllers (hatcher.rs) that a dev build selects by the rows' cooked switches.
//!
//! The callers are the controllers': they own the gravity-free bodies, the clip clocks, the hits, and the cage, a cook-time
//! reservation of parked babies (game/src/enemies.rs `release_baby`, `park_baby`). The adapters answer in the controllers'
//! vocabulary (`hatcher::Actions`, `hatcher::BabyActions`), so the two are interchangeable there.
//!
//! What the Hatcher's tree is given: its and the hero's positions, whether the hero's body is in the `Alert Range New` circle
//! (the child's trigger volume, whose enter, stay and exit this adapter derives; the child's RayCast2d casts against the room's
//! edges and writes the Hatcher's `Alert Range` bool), and how many babies the cage still holds (`Env::cage`, which
//! `FindGameObject` by the tag "Extra Tag", `GetChildCount` and `GetRandomChild` read). `Fire`'s SetPosition, SendEventByName
//! SPAWN and SetVelocity2d on the child it drew come back as an order (`Env::order`), which this adapter answers with the
//! controller's `Release`.
//!
//! The baby's tree: `Init` and `Inert` run when it is seated; a release hands it SPAWN at its next tick, then the Hatcher's
//! velocity (SetVelocity2d writes y only), so `Chase`'s ChaseObject starts from rest as in the original, where SPAWN reaches
//! the child before the Hatcher's SetVelocity2d; `CENTIPEDE DEATH` (EnemyDeathEffects.RecieveDeathEvent of a HealthManager
//! whose `deathReset` the tree set) runs `Death`, which heals it and goes back to `Inert`.
//!
//! What this tier does not carry: which child the Hatcher drew (the caller's reservation picks the parked baby, as for the
//! controller; the tree draws among the cage's children in their authored order, where the original's order is the cage
//! transform's, which a returning child joins at the end); a `Fire` that finds the cage empty after another Hatcher took the
//! last baby re-sends the child it drew last time in the original, and here asks for a release the caller cannot answer;
//! SPAWN reaches the baby a tick after the Hatcher's `Fire` (its entry ChaseObject step reads the hero then); the flings of
//! `Fire` and `Death`, the pitch `Distance Fly` sets on the Hatcher's own (looping) source, `flyer_receive_direction_msg`
//! (not part of either tree, as for the controller).
//!
//! `Fire`'s AudioPlayerOneShot comes back as `Action::Sound`: the clip's name (`CritterFamily::sounds`) and the player's
//! pitch range (0.85 to 1.15), which the caller draws in.
use crate::critter_family::{fixed_steps, pitch_q12, CritterFamily};
use crate::fsm3::{Block, Env, Tree, DIRTY_FACING, DIRTY_VEL, ORDER_POS_X, ORDER_POS_Y, ORDER_VEL_X, ORDER_VEL_Y, PH_ENTER, PH_FIXED, PH_UPDATE, SOUND_STARTLE};
use crate::hatcher::{Action, Actions, BabyAction, BabyActions, BabyPhase, Clip, Phase};
use hk_format::fsm3::{Bank, NONE8};

include!("../../../data/hatcher_fsm3.rs");

/// The rows' order in host/critter_families.json's `hatcher` table.
const HATCHER: u8 = 0;
const BABY: u8 = 1;
/// `states` of the `hatcher` row: Initiate, Idle, Distance Fly, Hatched Max Check, Fire Anticipate, Fire.
const S_FIRE_ANTICIPATE: usize = 4;
const S_FIRE: usize = 5;
const S_DISTANCE_FLY: usize = 2;
const S_HATCHED_MAX_CHECK: usize = 3;
/// `states` of the `hatcher_baby` row: Init, Inert, Chase, Death; `events`: SPAWN, CENTIPEDE DEATH.
const S_CHASE: usize = 2;
const E_SPAWN: usize = 0;
const E_CENTIPEDE_DEATH: usize = 1;

/// The children placement `graph`'s tree names (`Env::points`): where its child FSMs stand.
fn points(graph: u8) -> &'static [(u8, [i32; 2])] {
    POINT_SETS[GRAPH_POINTS[graph as usize] as usize]
}

fn bank(graph: u8) -> Bank<'static> {
    let (_, _, _, start, len) = GRAPHS[graph as usize];
    // SAFETY: the cooker parses every bank it emits and the module transport verifies its hash.
    unsafe { Bank::from_verified(&BANK[start as usize..start as usize + len as usize]) }
}

/// The family of the placement (`scene`, `source`) in the `hatcher` table (0 the Hatcher, 1 its baby), if it has one, and
/// whether its tree drives it.
#[inline(never)]
pub fn family_of(scene: usize, source: u32) -> Option<(u8, bool)> {
    let row = GRAPHS.iter().find(|(_, s, id, _, _)| *s as usize == scene && *id == source)?;
    Some((row.0, FAMILIES[row.0 as usize].interpreter))
}

fn graph_of(family: u8, scene: usize, source: u32) -> Option<u8> {
    GRAPHS.iter().position(|(f, s, id, _, _)| *f == family && *s as usize == scene && *id == source).map(|g| g as u8)
}

/// What the Hatcher's caller samples each tick.
#[derive(Clone, Copy, Debug)]
pub struct Senses<'a> {
    pub position: [i32; 2],
    pub hero: [i32; 2],
    /// The hero's body overlaps the `Alert Range New` circle (`hatcher::ALERT_RADIUS` about the Hatcher).
    pub hero_in_range: bool,
    /// `GetChildCount(Cage)`: babies still parked in the scene's cage (the caller's count, less this frame's releases).
    pub cage_children: u16,
    /// The room's terrain edges (the child's RayCast2d).
    pub terrain: &'a [[i32; 4]],
}

/// One Hatcher's trees.
#[derive(Clone, Copy)]
pub struct HatcherFsm {
    mem: [u32; RUNTIME_HATCHER.div_ceil(4)],
    velocity: [i32; 2],
    facing: i8,
    in_range: bool,
    dead: bool,
    /// Fixed steps owed (50 a second against 60 ticks).
    fixed: u8,
    graph: u8,
    /// Ticks left in the clip playing (0xffff: it loops), as `Env::anim_left`.
    anim_left: u16,
}

impl HatcherFsm {
    /// The placement's own trees, not started: the first tick enters `Initiate`.
    #[inline(never)]
    pub fn new(scene: usize, source: u32, seed: u32) -> Option<Self> {
        let graph = graph_of(HATCHER, scene, source)?;
        let mut me = Self {
            mem: [0; RUNTIME_HATCHER.div_ceil(4)],
            velocity: [0; 2],
            facing: -1,
            in_range: false,
            dead: false,
            fixed: 0,
            graph,
            anim_left: 0xffff,
        };
        let mut env = Env::new();
        env.set_points(points(graph));
        // SAFETY: `mem` is the bank's runtime size, 4-aligned.
        unsafe { Tree::init(bank(graph), me.mem.as_mut_ptr().cast(), &mut env, seed) };
        Some(me)
    }
    fn family(&self) -> &'static CritterFamily {
        &FAMILIES[HATCHER as usize]
    }
    fn block(&mut self) -> Block<'static> {
        // SAFETY: laid out for this bank by `new`.
        unsafe { Block::new(bank(self.graph), self.mem.as_mut_ptr().cast()) }
    }
    /// The controller's phase for the state the `Hatcher` FSM is in.
    #[inline(never)]
    pub fn phase(&mut self) -> Phase {
        if self.dead {
            return Phase::Dead;
        }
        let s = self.block().state(0);
        let st = &self.family().states;
        if s == st[S_FIRE_ANTICIPATE] {
            Phase::Anticipate
        } else if s == st[S_FIRE] {
            Phase::Fire
        } else if s == st[S_DISTANCE_FLY] || s == st[S_HATCHED_MAX_CHECK] {
            Phase::DistanceFly
        } else {
            Phase::Idle
        }
    }
    #[inline(always)]
    pub fn velocity(&self) -> [i32; 2] {
        self.velocity
    }
    /// +1 right, -1 left, as the controller's.
    #[inline(always)]
    pub fn facing(&self) -> i32 {
        self.facing as i32
    }
    /// The Hatcher is killed: its trees stop for good.
    #[inline(never)]
    pub fn die(&mut self) {
        self.dead = true;
        self.velocity = [0; 2];
        let block = self.block();
        for f in 0..bank(self.graph).fsm_count() {
            block.kill(f);
        }
    }

    /// One 60 Hz tick.
    #[inline(never)]
    pub fn tick(&mut self, senses: Senses<'_>) -> Actions {
        let mut out = Actions::new();
        if self.dead {
            return out;
        }
        let family = self.family();
        if self.anim_left != 0 && self.anim_left != 0xffff {
            self.anim_left -= 1;
        }
        let mut env = Env::new();
        env.set_points(points(self.graph));
        env.pos = [senses.position[0], senses.position[1], 0];
        env.hero = [senses.hero[0], senses.hero[1], 0];
        env.vel = self.velocity;
        env.facing = self.facing;
        env.anim_left = self.anim_left;
        env.clips = family.env_clips;
        env.terrain = senses.terrain.as_ptr();
        env.terrain_count = senses.terrain.len().min(u16::MAX as usize) as u16;
        let (was, now) = (self.in_range, senses.hero_in_range);
        env.trigger = u8::from(now && !was) | u8::from(now) << 1 | u8::from(was && !now) << 2;
        env.trigger_fsms = 1 << family.trigger_fsm;
        self.in_range = now;
        let n = u32::from(senses.cage_children.min(u16::from(hk_format::fsm3::CAGE_CHILDREN)));
        env.cage = if n >= 32 { u32::MAX } else { (1u32 << n) - 1 };
        {
            // SAFETY: laid out for this bank by `new`.
            let mut tree = unsafe { Tree::attach(bank(self.graph), self.mem.as_mut_ptr().cast(), &mut env) };
            // Unity runs the fixed steps of a frame before its updates.
            for _ in 0..fixed_steps(&mut self.fixed) {
                tree.step(PH_FIXED);
            }
            tree.step(PH_UPDATE);
        }
        self.anim_left = env.anim_left;
        // The clip the tick ends on (a later play replaces an earlier one on the same animator).
        let last = env.plays[..env.play_count as usize].iter().rev().find_map(|&(id, from)| {
            let slot = family.clips.iter().position(|c| *c == id)?;
            Some(([Clip::Fly, Clip::Fire][slot.min(1)], u32::from(from)))
        });
        if env.dirty & DIRTY_VEL != 0 {
            self.velocity = env.vel;
            out.push(Action::Velocity(self.velocity));
        }
        if let Some((clip, from)) = last {
            out.push(Action::Play(clip, from));
        }
        if env.dirty & DIRTY_FACING != 0 && env.facing != self.facing {
            self.facing = env.facing;
            out.push(Action::Facing(self.facing as i32));
        }
        let o = env.order;
        if o.handle != NONE8 && o.event != NONE8 {
            // SetPosition, SPAWN, SetVelocity2d on the cage child the tree drew: a component the tree did not write is the
            // Hatcher's own position, or no speed.
            let position = [
                if o.set & ORDER_POS_X != 0 { o.pos[0] } else { senses.position[0] },
                if o.set & ORDER_POS_Y != 0 { o.pos[1] } else { senses.position[1] },
            ];
            let velocity = [
                if o.set & ORDER_VEL_X != 0 { o.vel[0] } else { 0 },
                if o.set & ORDER_VEL_Y != 0 { o.vel[1] } else { 0 },
            ];
            out.push(Action::Release { position, velocity });
        }
        if env.sound & SOUND_STARTLE != 0 {
            if let Some(clip) = family.sound(env.player_clip) {
                out.push(Action::Sound(clip, [pitch_q12(env.player_pitch[0]), pitch_q12(env.player_pitch[1])]));
            }
        }
        out
    }
}

/// One Hatcher Baby's tree.
#[derive(Clone, Copy)]
pub struct BabyFsm {
    mem: [u32; RUNTIME_HATCHER_BABY.div_ceil(4)],
    velocity: [i32; 2],
    /// The velocity a release wrote (y; x stays the tree's), delivered with SPAWN at the next tick.
    release: Option<i32>,
    facing: i8,
    fixed: u8,
    graph: u8,
}

impl BabyFsm {
    /// The placement's own tree, run through `Init` into `Inert`, where it waits in the cage.
    #[inline(never)]
    pub fn new(scene: usize, source: u32, seed: u32) -> Option<Self> {
        let graph = graph_of(BABY, scene, source)?;
        let mut me = Self { mem: [0; RUNTIME_HATCHER_BABY.div_ceil(4)], velocity: [0; 2], release: None, facing: -1, fixed: 0, graph };
        let mut env = Env::new();
        env.set_points(points(graph));
        // SAFETY: `mem` is the bank's runtime size, 4-aligned.
        let mut tree = unsafe { Tree::init(bank(graph), me.mem.as_mut_ptr().cast(), &mut env, seed) };
        // `Init`'s actions all finish on entry; its FINISHED is taken in the pass after.
        tree.step(PH_ENTER);
        tree.step(PH_UPDATE);
        Some(me)
    }
    fn family(&self) -> &'static CritterFamily {
        &FAMILIES[BABY as usize]
    }
    fn block(&mut self) -> Block<'static> {
        // SAFETY: laid out for this bank by `new`.
        unsafe { Block::new(bank(self.graph), self.mem.as_mut_ptr().cast()) }
    }
    /// `Chase` once released (a release waiting for its tick counts), `Inert` in the cage.
    #[inline(never)]
    pub fn phase(&mut self) -> BabyPhase {
        if self.release.is_some() || self.block().state(0) == self.family().states[S_CHASE] {
            BabyPhase::Chase
        } else {
            BabyPhase::Inert
        }
    }
    #[inline(always)]
    pub fn velocity(&self) -> [i32; 2] {
        self.velocity
    }
    #[inline(always)]
    pub fn facing(&self) -> i32 {
        self.facing as i32
    }
    /// The Hatcher's `Fire` drew this baby: SPAWN and the velocity it wrote reach the tree at its next tick.
    #[inline(never)]
    pub fn release(&mut self, velocity: [i32; 2]) {
        self.release = Some(velocity[1]);
    }
    /// `CENTIPEDE DEATH`: `Death` heals it, puts it back in the cage and goes to `Inert` (the caller moves the body).
    #[inline(never)]
    pub fn park(&mut self) {
        self.release = None;
        let ev = self.family().events[E_CENTIPEDE_DEATH];
        let mut env = Env::new();
        env.set_points(points(self.graph));
        env.vel = self.velocity;
        env.facing = self.facing;
        {
            // SAFETY: laid out for this bank by `new`.
            let mut tree = unsafe { Tree::attach(bank(self.graph), self.mem.as_mut_ptr().cast(), &mut env) };
            if ev != 0xff {
                tree.event(0, ev);
            }
            // `Death`'s actions all finish on entry; its FINISHED to `Inert` is taken in the pass after.
            tree.step(PH_UPDATE);
        }
        // `Inert`'s SetVelocity2d(0, 0).
        self.velocity = env.vel;
    }

    /// One 60 Hz tick of a released baby (a parked one is not ticked).
    #[inline(never)]
    pub fn tick(&mut self, position: [i32; 2], hero: [i32; 2]) -> BabyActions {
        let mut out = BabyActions::new();
        let family = self.family();
        let mut env = Env::new();
        env.set_points(points(self.graph));
        env.pos = [position[0], position[1], 0];
        env.hero = [hero[0], hero[1], 0];
        env.vel = self.velocity;
        env.facing = self.facing;
        let was = env.vel;
        {
            // SAFETY: laid out for this bank by `new`.
            let mut tree = unsafe { Tree::attach(bank(self.graph), self.mem.as_mut_ptr().cast(), &mut env) };
            if let Some(vy) = self.release.take() {
                let ev = family.events[E_SPAWN];
                if ev != 0xff {
                    tree.event(0, ev);
                }
                tree.env.vel[1] = vy;
            }
            for _ in 0..fixed_steps(&mut self.fixed) {
                tree.step(PH_FIXED);
            }
            tree.step(PH_UPDATE);
        }
        if env.vel != was {
            self.velocity = env.vel;
            out.push(BabyAction::Velocity(self.velocity));
        }
        if env.facing != self.facing {
            self.facing = env.facing;
            out.push(BabyAction::Facing(self.facing as i32));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use crate::ONE;
    use std::{vec, vec::Vec};

    const HERO: [i32; 2] = [40 * ONE, 30 * ONE];
    fn hatcher() -> HatcherFsm {
        let (_, scene, id, _, _) = GRAPHS.iter().find(|g| g.0 == HATCHER).copied().expect("a Hatcher");
        HatcherFsm::new(scene as usize, id, 7).expect("graph")
    }
    fn baby() -> BabyFsm {
        let (_, scene, id, _, _) = GRAPHS.iter().find(|g| g.0 == BABY).copied().expect("a baby");
        BabyFsm::new(scene as usize, id, 11).expect("graph")
    }
    fn baby_state(b: &mut BabyFsm) -> u8 {
        b.block().state(0)
    }
    fn senses(position: [i32; 2], in_range: bool, cage: u16) -> Senses<'static> {
        Senses { position, hero: HERO, hero_in_range: in_range, cage_children: cage, terrain: &[] }
    }
    /// Ticks the Hatcher with its body carried by its own velocity, collecting the releases.
    fn fly(h: &mut HatcherFsm, pos: &mut [i32; 2], ticks: u32, in_range: bool, cage: u16) -> Vec<(u32, [i32; 2], [i32; 2])> {
        let mut releases = vec![];
        for t in 0..ticks {
            for a in h.tick(senses(*pos, in_range, cage)).iter() {
                if let Action::Release { position, velocity } = a {
                    releases.push((t, position, velocity));
                }
            }
            let v = h.velocity();
            *pos = [pos[0] + v[0] / 60, pos[1] + v[1] / 60];
        }
        releases
    }

    #[test]
    fn the_hatcher_roams_until_the_hero_is_in_its_circle_with_a_clear_line() {
        let mut h = hatcher();
        let mut pos = [30 * ONE, 30 * ONE];
        let first = h.tick(senses(pos, false, 3));
        assert!(first.iter().any(|a| a == Action::Play(Clip::Fly, 10)), "Idle plays Fly from frame 2");
        assert!(fly(&mut h, &mut pos, 300, false, 3).is_empty());
        assert_eq!(h.phase(), Phase::Idle);
        // IdleBuzz keeps it within about a unit of where it woke.
        assert!((pos[0] - 30 * ONE).abs() < 2 * ONE && (pos[1] - 30 * ONE).abs() < 2 * ONE, "{pos:?}");
        // The child's raycast meets nothing, writes Alert Range, and Idle's BoolTest sends ALERT.
        fly(&mut h, &mut pos, 3, true, 3);
        assert_eq!(h.phase(), Phase::DistanceFly);
    }

    #[test]
    fn a_full_cage_releases_one_baby_a_cycle_below_the_hatcher() {
        let mut h = hatcher();
        let mut pos = [30 * ONE, 30 * ONE];
        let releases = fly(&mut h, &mut pos, 1200, true, 5);
        // WaitRandom(2, 3) + 0.335 s + the rest of Fire: at least 140 ticks a cycle.
        assert!((4..=9).contains(&releases.len()), "{}", releases.len());
        for w in releases.windows(2) {
            assert!(w[1].0 - w[0].0 >= 140, "{:?}", w);
        }
        for (_, position, velocity) in &releases {
            assert_eq!(*velocity, [0, -5 * ONE]);
            // Spawn Y is the Hatcher's y less one unit (its position as Fire was entered).
            assert!(position[1] < pos[1] + 20 * ONE);
        }
    }

    #[test]
    fn each_release_plays_the_give_birth_one_shot_at_a_drawn_pitch() {
        let mut h = hatcher();
        let mut pos = [30 * ONE, 30 * ONE];
        let (mut releases, mut sounds) = (0, 0);
        for _ in 0..1200 {
            let acts = h.tick(senses(pos, true, 5));
            let released = acts.iter().any(|a| matches!(a, Action::Release { .. }));
            for a in acts.iter() {
                if let Action::Sound(clip, pitch) = a {
                    // `Fire`'s AudioPlayerOneShot: hatcher_give_birth, pitchMin 0.85, pitchMax 1.15.
                    assert_eq!((clip, pitch), ("hatcher_give_birth", [3481, 4710]));
                    assert!(released, "the one-shot comes with the release, in Fire's entry");
                    sounds += 1;
                }
            }
            releases += u32::from(released);
            let v = h.velocity();
            pos = [pos[0] + v[0] / 60, pos[1] + v[1] / 60];
        }
        assert!(releases > 0);
        assert_eq!(sounds, releases);
    }

    #[test]
    fn an_empty_cage_keeps_flying_and_never_releases() {
        let mut h = hatcher();
        let mut pos = [30 * ONE, 30 * ONE];
        assert!(fly(&mut h, &mut pos, 1200, true, 0).is_empty());
        assert_ne!(h.phase(), Phase::Anticipate);
    }

    #[test]
    fn the_hatcher_anticipates_with_its_fire_clip_at_rest() {
        let mut h = hatcher();
        let mut pos = [30 * ONE, 30 * ONE];
        let mut saw = false;
        for _ in 0..400 {
            let acts = h.tick(senses(pos, true, 2));
            if acts.iter().any(|a| a == Action::Play(Clip::Fire, 0)) {
                assert_eq!(h.velocity(), [0, 0]);
                assert_eq!(h.phase(), Phase::Anticipate);
                saw = true;
                break;
            }
            let v = h.velocity();
            pos = [pos[0] + v[0] / 60, pos[1] + v[1] / 60];
        }
        assert!(saw);
        h.die();
        assert_eq!(h.phase(), Phase::Dead);
        assert!(h.tick(senses(pos, true, 2)).iter().next().is_none());
    }

    #[test]
    fn a_parked_baby_waits_and_a_released_one_chases_then_dies_back_to_the_cage() {
        let mut b = baby();
        let inert = FAMILIES[BABY as usize].states[1];
        assert_eq!(baby_state(&mut b), inert, "Init runs into Inert when the baby is seated");
        assert_eq!(b.phase(), BabyPhase::Inert);
        assert_eq!(b.velocity(), [0, 0]);
        b.release([0, -5 * ONE]);
        assert_eq!(b.phase(), BabyPhase::Chase, "a release waiting for its tick counts as out");
        let mut pos = [20 * ONE, 40 * ONE];
        b.tick(pos, HERO);
        assert_eq!(b.phase(), BabyPhase::Chase);
        // SPAWN's ChaseObject step came before the Hatcher's y velocity, so y is -5 at most a step's acceleration off.
        assert!((b.velocity()[1] + 5 * ONE).abs() <= 6554, "{:?}", b.velocity());
        for _ in 0..600 {
            b.tick(pos, HERO);
            let v = b.velocity();
            assert!(v[0].abs() <= 5 * ONE && v[1].abs() <= 5 * ONE);
            pos = [pos[0] + v[0] / 60, pos[1] + v[1] / 60];
        }
        // It homes in on the hero, give or take the 1.5 spread.
        assert!((pos[0] - HERO[0]).abs() < 4 * ONE && (pos[1] - HERO[1]).abs() < 4 * ONE, "{pos:?}");
        b.park();
        assert_eq!(baby_state(&mut b), inert, "Death heals it and goes back to Inert at once");
        assert_eq!(b.phase(), BabyPhase::Inert);
        assert_eq!(b.velocity(), [0, 0]);
        b.release([0, -5 * ONE]);
        b.tick(pos, HERO);
        assert_eq!(b.phase(), BabyPhase::Chase);
    }
}
