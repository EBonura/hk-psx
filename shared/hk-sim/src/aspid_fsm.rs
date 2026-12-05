//! The Aspid Hunter (Spitter) on the HKFSM03 kernel: each placement's original trees (host/critter_families.json row `aspid`:
//! the `spitter` FSM with the `FSM` of its `Unalert Range` child) as an alternative to the hand-written controller (aspid.rs)
//! that a dev build selects by the row's cooked switch.
//!
//! The caller is the controller's: it owns the gravity-free body, the FSMActivator stagger (a disabled Aspid is not ticked),
//! the shot pool, the hits and the corpse. The adapter answers in the controller's vocabulary (`aspid::Actions`), so the two
//! are interchangeable there.
//!
//! What the tree is given: its and the hero's positions, whether its LineOfSightDetector sees the hero (`CheckCanSeeHero`),
//! whether the hero's body is in the `Alert Range New` circle (`CheckAlertRangeByName`), and whether it is in the
//! `Unalert Range` circle, the child's trigger volume, whose enter, stay and exit this adapter derives (the child's RayCast2d
//! casts against the room's edges and writes the Spitter's `Unalert Range` bool). `startAlert` is the placement's own
//! variable, cooked into its bank. `Fire`'s SpawnObjectFromGlobalPool and FireAtTarget come back as a spawn request
//! (`Env::spawn`), which this adapter answers with the controller's `Fire`. `Fire Long`'s trigger frame (frame 9 of 12)
//! is `aspid::FIRE_TRIGGER_TICKS` after the clip starts.
//!
//! `Fire`'s AudioPlay of `spitter_spit` on the Spitter's own source comes back as `Action::Sound` at that source's pitch,
//! which `Idle` (0.8) and `Alert` (1.2) set with SetAudioPitch; the adapter keeps it across ticks.
//!
//! What this tier does not carry: the pitch on the source's own fly loop, `Fire Dribble`'s spatter (cosmetic, as for the
//! controller), a FireAtTarget spread (the Spitter's is zero).
use crate::aspid::{Action, Actions, Clip, Phase, FIRE_TRIGGER_TICKS};
use crate::critter_family::{fixed_steps, pitch_q12, CritterFamily};
use crate::fsm3::{Block, Env, Tree, DIRTY_FACING, DIRTY_VEL, PH_FIXED, PH_UPDATE, SOUND_ONE_SHOT};
use hk_format::fsm3::{Bank, ENT_HERO};

include!("../../../data/aspid_fsm3.rs");

const ASPID: u8 = 0;
/// `states` of the `aspid` row: Alert, Distance Fly, Raycast, Raycast Check, Fly Back, Fire Anticipate, Fire, Fire Dribble.
const S_ALERT: usize = 0;
const S_DISTANCE_FLY: usize = 1;
const S_RAYCAST: usize = 2;
const S_RAYCAST_CHECK: usize = 3;
const S_FLY_BACK: usize = 4;
const S_FIRE_ANTICIPATE: usize = 5;
const S_FIRE: usize = 6;
const S_FIRE_DRIBBLE: usize = 7;
/// `clips` of the row, in `aspid::Clip`'s order.
const CLIPS: [Clip; 3] = [Clip::Fly, Clip::TurnToFly, Clip::FireLong];

/// The children placement `graph`'s tree names (`Env::points`): where its child FSMs stand.
fn points(graph: u8) -> &'static [(u8, [i32; 2])] {
    POINT_SETS[GRAPH_POINTS[graph as usize] as usize]
}

fn bank(graph: u8) -> Bank<'static> {
    let (_, _, _, start, len) = GRAPHS[graph as usize];
    // SAFETY: the cooker parses every bank it emits and the module transport verifies its hash.
    unsafe { Bank::from_verified(&BANK[start as usize..start as usize + len as usize]) }
}

/// Whether the placement (`scene`, `source`) has a tree in the `aspid` table, and whether its tree drives it.
#[inline(never)]
pub fn family_of(scene: usize, source: u32) -> Option<bool> {
    let row = GRAPHS.iter().find(|(_, s, id, _, _)| *s as usize == scene && *id == source)?;
    Some(FAMILIES[row.0 as usize].interpreter)
}

/// What the caller samples each tick.
#[derive(Clone, Copy, Debug)]
pub struct Senses<'a> {
    pub position: [i32; 2],
    pub hero: [i32; 2],
    /// The LineOfSightDetector: the terrain ray from the Spitter to the hero is clear.
    pub can_see_hero: bool,
    /// The hero's body overlaps the `Alert Range New` circle (7.804 units).
    pub in_alert_range: bool,
    /// The hero's body overlaps the `Unalert Range` circle (12.1 units).
    pub in_unalert_range: bool,
    /// The room's terrain edges (the RayCast2d of `Raycast` and of the child).
    pub terrain: &'a [[i32; 4]],
}

/// One Spitter's trees.
#[derive(Clone, Copy)]
pub struct AspidFsm {
    mem: [u32; RUNTIME_ASPID.div_ceil(4)],
    velocity: [i32; 2],
    facing: i8,
    in_unalert: bool,
    dead: bool,
    fixed: u8,
    graph: u8,
    /// Ticks left in the clip playing (0xffff: it loops), as `Env::anim_left`.
    anim_left: u16,
    /// Ticks since `Fire Long` started (0xffff: it is not playing).
    fire_long: u16,
    /// The pitch of the Spitter's own AudioSource (Q16.16) as SetAudioPitch left it.
    pitch: i32,
}

impl AspidFsm {
    /// The placement's own trees, not started: the first tick enters `Idle`.
    #[inline(never)]
    pub fn new(scene: usize, source: u32, seed: u32) -> Option<Self> {
        let graph = GRAPHS.iter().position(|(f, s, id, _, _)| *f == ASPID && *s as usize == scene && *id == source)? as u8;
        let mut me = Self {
            mem: [0; RUNTIME_ASPID.div_ceil(4)],
            velocity: [0; 2],
            facing: -1,
            in_unalert: false,
            dead: false,
            fixed: 0,
            graph,
            anim_left: 0xffff,
            fire_long: 0xffff,
            pitch: crate::ONE,
        };
        let mut env = Env::new();
        env.set_points(points(graph));
        // SAFETY: `mem` is the bank's runtime size, 4-aligned.
        unsafe { Tree::init(bank(graph), me.mem.as_mut_ptr().cast(), &mut env, seed) };
        Some(me)
    }
    fn family(&self) -> &'static CritterFamily {
        &FAMILIES[ASPID as usize]
    }
    fn block(&mut self) -> Block<'static> {
        // SAFETY: laid out for this bank by `new`.
        unsafe { Block::new(bank(self.graph), self.mem.as_mut_ptr().cast()) }
    }
    /// The controller's phase for the state the `spitter` FSM is in.
    #[inline(never)]
    pub fn phase(&mut self) -> Phase {
        if self.dead {
            return Phase::Dead;
        }
        let s = self.block().state(0);
        let st = &self.family().states;
        let is = |k: usize| s == st[k];
        if is(S_DISTANCE_FLY) || is(S_ALERT) {
            Phase::DistanceFly
        } else if is(S_RAYCAST) || is(S_RAYCAST_CHECK) {
            Phase::Raycast
        } else if is(S_FLY_BACK) {
            Phase::FlyBack
        } else if is(S_FIRE_ANTICIPATE) {
            Phase::FireAnticipate
        } else if is(S_FIRE) || is(S_FIRE_DRIBBLE) {
            Phase::FireDribble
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
    /// The Spitter is killed: its trees stop for good.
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
        if self.fire_long != 0xffff {
            self.fire_long += 1;
        }
        let mut env = Env::new();
        env.set_points(points(self.graph));
        env.pos = [senses.position[0], senses.position[1], 0];
        env.hero = [senses.hero[0], senses.hero[1], 0];
        env.vel = self.velocity;
        env.facing = self.facing;
        env.anim_left = self.anim_left;
        env.pitch = self.pitch;
        env.clips = family.env_clips;
        env.can_see_hero = senses.can_see_hero;
        env.in_alert_range = senses.in_alert_range;
        env.trigger_frame = self.fire_long == FIRE_TRIGGER_TICKS;
        env.terrain = senses.terrain.as_ptr();
        env.terrain_count = senses.terrain.len().min(u16::MAX as usize) as u16;
        let (was, now) = (self.in_unalert, senses.in_unalert_range);
        env.trigger = u8::from(now && !was) | u8::from(now) << 1 | u8::from(was && !now) << 2;
        env.trigger_fsms = 1 << family.trigger_fsm;
        self.in_unalert = now;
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
        self.pitch = env.pitch;
        // The clip the tick ends on (a later play replaces an earlier one on the same animator).
        let last = env.plays[..env.play_count as usize].iter().rev().find_map(|&(id, from)| {
            let slot = family.clips.iter().position(|c| *c == id)?;
            Some((CLIPS[slot.min(2)], u32::from(from)))
        });
        if env.dirty & DIRTY_VEL != 0 {
            self.velocity = env.vel;
            out.push(Action::Velocity(self.velocity));
        }
        if let Some((clip, from)) = last {
            self.fire_long = if clip == Clip::FireLong { 0 } else { 0xffff };
            out.push(Action::Play(clip, from));
        }
        if env.dirty & DIRTY_FACING != 0 && env.facing != self.facing {
            self.facing = env.facing;
            out.push(Action::Facing(self.facing as i32));
        }
        let s = env.spawn;
        if s.count != 0 && s.target == ENT_HERO {
            // FireAtTarget: from the Spitter toward the hero (plus the offset) at the action's speed, as the controller's.
            let dx = senses.hero[0] + s.offset[0] - senses.position[0];
            let dy = senses.hero[1] + s.offset[1] - senses.position[1];
            let length = crate::fixed::hypot(dx, dy).max(1);
            out.push(Action::Fire([
                psx_math::int32::mul_div_i32(dx, s.speed, length as i32),
                psx_math::int32::mul_div_i32(dy, s.speed, length as i32),
            ]));
        }
        if env.sound & SOUND_ONE_SHOT != 0 {
            if let Some(clip) = family.sound(env.one_shot) {
                let p = pitch_q12(self.pitch);
                out.push(Action::Sound(clip, [p, p]));
            }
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

    fn aspid(alert: bool) -> AspidFsm {
        // The row's placements cook to two banks, which differ in `startAlert`; pick one of each kind by its first tick.
        for &(_, scene, id, _, _) in GRAPHS {
            let mut a = AspidFsm::new(scene as usize, id, 7).expect("graph");
            a.tick(senses([0; 2], [50 * ONE, 0], false, false, false));
            if (a.phase() == Phase::DistanceFly) == alert {
                return AspidFsm::new(scene as usize, id, 7).unwrap();
            }
        }
        panic!("no placement with startAlert {alert}");
    }
    fn senses(position: [i32; 2], hero: [i32; 2], see: bool, alert: bool, unalert: bool) -> Senses<'static> {
        Senses { position, hero, can_see_hero: see, in_alert_range: alert, in_unalert_range: unalert, terrain: &[] }
    }
    /// Ticks with the body carried by its own velocity and the hero `hero` away, in sight and in both circles while `near`.
    fn fly(a: &mut AspidFsm, pos: &mut [i32; 2], hero: [i32; 2], ticks: u32, near: bool) -> Vec<(u32, Action)> {
        let mut seen = vec![];
        for t in 0..ticks {
            for x in a.tick(senses(*pos, hero, near, near, near)).iter() {
                seen.push((t, x));
            }
            let v = a.velocity();
            *pos = [pos[0] + v[0] / 60, pos[1] + v[1] / 60];
        }
        seen
    }

    #[test]
    fn the_spitter_buzzes_until_it_sees_the_hero_in_its_circle() {
        let mut a = aspid(false);
        let mut pos = [30 * ONE, 30 * ONE];
        let hero = [36 * ONE, 30 * ONE];
        let first = a.tick(senses(pos, hero, false, false, false));
        assert!(first.iter().any(|x| x == Action::Play(Clip::Fly, 10)), "Idle plays Fly from frame 2");
        // In the circle but out of sight, or in sight but out of the circle: still idle.
        for _ in 0..120 {
            a.tick(senses(pos, hero, false, true, true));
            a.tick(senses(pos, hero, true, false, false));
        }
        assert_eq!(a.phase(), Phase::Idle);
        assert!(fly(&mut a, &mut pos, hero, 2, true).iter().all(|(_, x)| !matches!(x, Action::Fire(_))));
        assert_eq!(a.phase(), Phase::DistanceFly);
    }

    #[test]
    fn an_alert_spitter_fires_at_the_hero_at_fifteen_a_cycle() {
        let mut a = aspid(true);
        let mut pos = [30 * ONE, 30 * ONE];
        let hero = [36 * ONE, 26 * ONE];
        let seen = fly(&mut a, &mut pos, hero, 1200, true);
        let shots: Vec<_> = seen.iter().filter_map(|(t, x)| if let Action::Fire(v) = x { Some((*t, *v)) } else { None }).collect();
        assert!((3..=9).contains(&shots.len()), "{}", shots.len());
        for (_, v) in &shots {
            let speed = crate::fixed::hypot(v[0], v[1]) as i32;
            assert!((speed - 15 * ONE).abs() < ONE / 8, "{v:?}");
        }
        // Each shot comes 45 ticks after its Fire Long started.
        for (t, _) in &shots {
            let started = seen.iter().rev().find(|(u, x)| u <= t && *x == Action::Play(Clip::FireLong, 0)).expect("Fire Long");
            assert_eq!(t - started.0, u32::from(FIRE_TRIGGER_TICKS), "{t}");
        }
        // Each shot comes with `Fire`'s AudioPlay of spitter_spit, at the pitch `Alert` set on the source (1.2).
        let sounds: Vec<_> = seen.iter().filter_map(|(t, x)| if let Action::Sound(c, p) = x { Some((*t, *c, *p)) } else { None }).collect();
        assert_eq!(sounds.len(), shots.len());
        for ((t, clip, pitch), (u, _)) in sounds.iter().zip(&shots) {
            assert_eq!((*t, *clip, *pitch), (*u, "spitter_spit", [4915, 4915]));
        }
        a.die();
        assert_eq!(a.phase(), Phase::Dead);
        assert!(a.tick(senses(pos, hero, true, true, true)).iter().next().is_none());
    }

    #[test]
    fn out_of_its_unalert_range_for_eight_seconds_it_goes_back_to_idle() {
        let mut a = aspid(true);
        let mut pos = [30 * ONE, 30 * ONE];
        let hero = [80 * ONE, 30 * ONE];
        fly(&mut a, &mut pos, hero, 2, false);
        assert_ne!(a.phase(), Phase::Idle);
        fly(&mut a, &mut pos, hero, 600, false);
        assert_eq!(a.phase(), Phase::Idle);
    }
}
