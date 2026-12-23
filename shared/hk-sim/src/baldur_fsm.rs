//! The Baldur (Roller) on the HKFSM03 kernel: each placement's original `Roller` tree (host/critter_families.json row
//! `baldur`) as an alternative to the hand-written controller (baldur.rs) that a dev build selects by the row's cooked
//! switch.
//!
//! The caller is the controller's: it owns the gravity body (scale 0.8), the `Alert Range New` box and the sight line, the
//! wall and ground it reports after its solver step, Recoil displacement, hits, corpse and Geo. The adapter answers in the
//! controller's vocabulary (`baldur::Actions`: the horizontal or full velocity the tree set, the clip it played, the facing
//! it left), so the two are interchangeable there.
//!
//! What the tree is given: its and the hero's positions, `CheckAlertRangeByName`'s and `CheckCanSeeHero`'s answers, the
//! body's velocity (GetVelocity2d; zero along an axis terrain blocked), and the last move's contacts for CheckCollisionSide
//! (`Roll R`/`Roll L`'s WALL on the side it rolls into, `In Air`'s GROUND), handed to OnCollisionStay2D before the frame's
//! fixed steps and update. `Start` and `Stop` wait for their clips (Tk2dWatchAnimationEvents).
//!
//! What it gives back, read off the step: the velocity (an x-only SetVelocity2d as `VelocityX`, any other write as the full
//! `Velocity`), the clip by its slot in the row, the facing (the x scale's sign after SetScale, the art faces left; else
//! FaceObject's), and whether it rolls (`Roll R`/`Roll L`, the `roller_rolling` loop).
//!
//! The Recoil component's RECOIL HORIZONTAL is handed in by `horizontal_recoil`. What this tier does not carry: the particles, the landing's dust (SpawnObjectFromGlobalPool) and `Land`'s AudioPlayRandom, the probes
//! on the Enemies and Soft Terrain layers (no colliders on this tier).
use crate::baldur::{Action, Actions, Clip};
use crate::critter_family::{fixed_steps, CritterFamily};
use crate::fsm3::{Block, Env, Tree, DIRTY_FACING, DIRTY_SCALE, DIRTY_VEL, DIRTY_VEL_X, DIRTY_VEL_Y, PH_COLLISION_STAY, PH_FIXED, PH_UPDATE};
use hk_format::fsm3::Bank;

include!("../../../data/baldur_fsm3.rs");

const BALDUR: u8 = 0;
/// `clips` of the row, in `Clip`'s order: Idle, Start, Roll, Stop.
const CLIPS: [Clip; 4] = [Clip::Idle, Clip::Start, Clip::Roll, Clip::Stop];
/// `states` of the row: Roll R, Roll L.
const S_ROLL_R: usize = 0;
const S_ROLL_L: usize = 1;
/// `events` of the row: RECOIL HORIZONTAL.
const E_RECOIL_HORIZONTAL: usize = 0;
/// The Roller FSM, the tree's only one.
const BALDUR_FSM: u8 = 0;

/// Contact bits of `Env::contacts` (CheckCollisionSide's up, right, down, left).
pub const CONTACT_RIGHT: u8 = 2;
pub const CONTACT_DOWN: u8 = 4;
pub const CONTACT_LEFT: u8 = 8;

fn bank(graph: u8) -> Bank<'static> {
    let (_, _, _, start, len) = GRAPHS[graph as usize];
    // SAFETY: the cooker parses every bank it emits and the module transport verifies its hash.
    unsafe { Bank::from_verified(&BANK[start as usize..start as usize + len as usize]) }
}

/// Whether the row's switch is on: a constant of the cooked table, so a build with it off drops the adapter and its bank
/// from the family's module when the caller checks it first.
#[inline(always)]
pub fn switched_on() -> bool {
    FAMILIES[BALDUR as usize].interpreter
}

/// Whether the placement (`scene`, `source`) has a tree in the `baldur` table, and whether its tree drives it.
#[inline(never)]
pub fn family_of(scene: usize, source: u32) -> Option<bool> {
    let row = GRAPHS.iter().find(|(_, s, id, _, _)| *s as usize == scene && *id == source)?;
    Some(FAMILIES[row.0 as usize].interpreter)
}

/// What the caller samples each tick.
#[derive(Clone, Copy, Debug)]
pub struct Senses {
    pub position: [i32; 2],
    pub hero: [i32; 2],
    /// The hero's body overlaps `Alert Range New`.
    pub in_alert_range: bool,
    /// The LineOfSightDetector's answer.
    pub can_see_hero: bool,
    /// The body's velocity now (a blocked axis is zero).
    pub velocity: [i32; 2],
    /// The last move's terrain contacts (`CONTACT_*`).
    pub contacts: u8,
}

/// One Baldur's tree.
#[derive(Clone, Copy)]
pub struct BaldurFsm {
    mem: [u32; RUNTIME_BALDUR.div_ceil(4)],
    /// The transform's x scale (Q16.16): +1 faces left, as the art does.
    scale_x: i32,
    facing: i8,
    /// Ticks left in the once-clip playing (0xffff: it loops), as `Env::anim_left`.
    anim_left: u16,
    fixed: u8,
    graph: u8,
    dead: bool,
    rolling: bool,
}

impl BaldurFsm {
    /// The placement's own tree, not started: the first tick enters `Initiate`. `facing` is -1 for the authored scale 1.
    #[inline(never)]
    pub fn new(scene: usize, source: u32, facing: i8, seed: u32) -> Option<Self> {
        let graph = GRAPHS.iter().position(|(f, s, id, _, _)| *f == BALDUR && *s as usize == scene && *id == source)? as u8;
        let mut me = Self {
            mem: [0; RUNTIME_BALDUR.div_ceil(4)],
            scale_x: -(facing as i32) * crate::ONE,
            facing,
            anim_left: 0xffff,
            fixed: 0,
            graph,
            dead: false,
            rolling: false,
        };
        let mut env = Env::new();
        // SAFETY: `mem` is the bank's runtime size, 4-aligned.
        unsafe { Tree::init(bank(graph), me.mem.as_mut_ptr().cast(), &mut env, seed) };
        Some(me)
    }
    fn family(&self) -> &'static CritterFamily {
        &FAMILIES[BALDUR as usize]
    }
    fn block(&mut self) -> Block<'static> {
        // SAFETY: laid out for this bank by `new`.
        unsafe { Block::new(bank(self.graph), self.mem.as_mut_ptr().cast()) }
    }
    /// +1 right, -1 left, as `Baldur::facing`.
    #[inline(always)]
    pub fn facing(&self) -> i32 {
        self.facing as i32
    }
    /// `Roll R` or `Roll L`: the `roller_rolling` loop plays.
    #[inline(always)]
    pub fn rolling(&self) -> bool {
        self.rolling && !self.dead
    }
    /// The Baldur is killed: its tree stops for good.
    #[inline(never)]
    pub fn die(&mut self) {
        self.dead = true;
        self.rolling = false;
        let block = self.block();
        for f in 0..bank(self.graph).fsm_count() {
            block.kill(f);
        }
    }

    fn env(&self, senses: &Senses) -> Env {
        let mut env = Env::new();
        env.pos = [senses.position[0], senses.position[1], 0];
        env.hero = [senses.hero[0], senses.hero[1], 0];
        env.in_alert_range = senses.in_alert_range;
        env.can_see_hero = senses.can_see_hero;
        env.vel = senses.velocity;
        env.facing = self.facing;
        env.scale_x = self.scale_x;
        env.anim_left = self.anim_left;
        env.clips = self.family().env_clips;
        env
    }

    /// One 60 Hz tick.
    #[inline(never)]
    pub fn tick(&mut self, senses: Senses) -> Actions {
        if self.dead {
            return Actions::new();
        }
        if self.anim_left != 0 && self.anim_left != 0xffff {
            self.anim_left -= 1;
        }
        let mut env = self.env(&senses);
        let state = {
            // SAFETY: laid out for this bank by `new`.
            let mut tree = unsafe { Tree::attach(bank(self.graph), self.mem.as_mut_ptr().cast(), &mut env) };
            // The last move's contact reaches OnCollisionStay2D first, then the frame's fixed steps and its update.
            if senses.contacts != 0 {
                tree.env.contacts = senses.contacts;
                tree.step(PH_COLLISION_STAY);
                tree.env.contacts = 0;
            }
            for _ in 0..fixed_steps(&mut self.fixed) {
                tree.step(PH_FIXED);
            }
            tree.step(PH_UPDATE);
            tree.state(0)
        };
        self.answer(&env, state)
    }

    /// The Recoil component's `RECOIL HORIZONTAL` (a hit that recoils it sideways): `Recoil Decel R`/`L` zero the roll
    /// speed and go back to rolling. Other states do not take it.
    #[inline(never)]
    pub fn horizontal_recoil(&mut self, senses: Senses) -> Actions {
        let ev = self.family().events[E_RECOIL_HORIZONTAL];
        if self.dead || ev == 0xff {
            return Actions::new();
        }
        let mut env = self.env(&senses);
        let state = {
            // SAFETY: laid out for this bank by `new`.
            let mut tree = unsafe { Tree::attach(bank(self.graph), self.mem.as_mut_ptr().cast(), &mut env) };
            tree.event(BALDUR_FSM, ev);
            tree.state(0)
        };
        self.answer(&env, state)
    }

    /// The step's writes in the controller's vocabulary.
    fn answer(&mut self, env: &Env, state: u8) -> Actions {
        let mut out = Actions::new();
        let family = self.family();
        self.anim_left = env.anim_left;
        self.scale_x = env.scale_x;
        let states = &family.states;
        self.rolling = state == states[S_ROLL_R] || state == states[S_ROLL_L];
        if env.dirty & DIRTY_VEL != 0 {
            out.push(if env.dirty & (DIRTY_VEL_X | DIRTY_VEL_Y) == DIRTY_VEL_X {
                Action::VelocityX(env.vel[0])
            } else {
                Action::Velocity(env.vel)
            });
        }
        if let Some(&(id, _)) = env.plays[..env.play_count as usize].last() {
            if let Some(slot) = family.clips.iter().position(|c| *c == id).filter(|s| *s < CLIPS.len()) {
                out.push(Action::Play(CLIPS[slot]));
            }
        }
        let facing = if env.dirty & DIRTY_SCALE != 0 {
            if env.scale_x < 0 { 1 } else { -1 }
        } else if env.dirty & DIRTY_FACING != 0 && env.facing != 0 {
            env.facing
        } else {
            self.facing
        };
        if facing != self.facing {
            self.facing = facing;
            out.push(Action::Facing(facing as i32));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use crate::ONE;

    fn fsm() -> BaldurFsm {
        let (_, scene, id, _, _) = GRAPHS[0];
        BaldurFsm::new(scene as usize, id, -1, 7).expect("tree")
    }
    /// The caller's body in one line: x moves by the held velocity, the floor is y 0, a wall stands at `wall_x` (or none).
    struct Body {
        x: i32,
        y: i32,
        vx: i32,
        vy: i32,
        contacts: u8,
    }
    impl Body {
        fn apply(&mut self, out: &Actions) -> std::vec::Vec<Action> {
            let mut seen = std::vec::Vec::new();
            for a in out.iter() {
                match a {
                    Action::VelocityX(v) => self.vx = v,
                    Action::Velocity(v) => {
                        self.vx = v[0];
                        self.vy = v[1];
                    }
                    _ => {}
                }
                seen.push(a);
            }
            seen
        }
        fn step(&mut self, wall_x: Option<i32>) {
            self.contacts = 0;
            self.vy -= 48 * ONE / 60;
            self.x += self.vx / 60;
            self.y += self.vy / 60;
            if self.y <= 0 {
                self.y = 0;
                self.vy = 0;
                self.contacts |= CONTACT_DOWN;
            }
            if let Some(w) = wall_x {
                if self.vx > 0 && self.x >= w {
                    self.x = w;
                    self.contacts |= CONTACT_RIGHT;
                }
            }
        }
        fn senses(&self, hero: [i32; 2], see: bool) -> Senses {
            let blocked = self.contacts & (CONTACT_RIGHT | CONTACT_LEFT) != 0;
            Senses {
                position: [self.x, self.y],
                hero,
                in_alert_range: see,
                can_see_hero: see,
                velocity: [if blocked { 0 } else { self.vx }, self.vy],
                contacts: self.contacts,
            }
        }
    }

    #[test]
    fn idle_faces_the_hero_and_waits_until_it_sees_him() {
        let mut f = fsm();
        let mut b = Body { x: 0, y: 0, vx: 0, vy: 0, contacts: CONTACT_DOWN };
        for t in 0..120 {
            let out = f.tick(b.senses([5 * ONE, 0], false));
            let seen = b.apply(&out);
            b.step(None);
            assert!(!seen.contains(&Action::Play(Clip::Start)), "tick {t}");
        }
        assert_eq!(f.facing(), 1, "FaceObject: the hero is on its right");
        assert_eq!(b.vx, 0);
    }

    #[test]
    fn seen_it_curls_rolls_at_the_hero_up_to_eleven_then_stops_and_rests() {
        let mut f = fsm();
        let mut b = Body { x: 0, y: 0, vx: 0, vy: 0, contacts: CONTACT_DOWN };
        let (mut start, mut roll, mut stop, mut top) = (None, None, None, 0);
        for t in 0..600 {
            let out = f.tick(b.senses([30 * ONE, 0], t < 10));
            for a in b.apply(&out) {
                if a == Action::Play(Clip::Start) && start.is_none() {
                    start = Some(t);
                }
                if a == Action::Play(Clip::Roll) && roll.is_none() {
                    roll = Some(t);
                    assert!(f.rolling());
                }
                if a == Action::Play(Clip::Stop) && stop.is_none() {
                    stop = Some(t);
                }
            }
            top = top.max(b.vx);
            b.step(None);
        }
        let (s, r, e) = (start.expect("start"), roll.expect("roll"), stop.expect("stop"));
        assert_eq!(s, 0);
        assert_eq!(r - s, 24, "the Start clip, four frames at 10 fps");
        assert!((120..=181).contains(&(e - r)), "a 2 to 3 s roll ({})", e - r);
        assert_eq!(top, 11 * ONE, "clamped at Max Speed");
        assert_eq!(f.facing(), 1);
        assert!(!f.rolling());
    }

    #[test]
    fn a_wall_bounces_it_back_up_and_it_rolls_the_other_way_once_landed() {
        let mut f = fsm();
        let mut b = Body { x: 0, y: 0, vx: 0, vy: 0, contacts: CONTACT_DOWN };
        let (mut bounce, mut left) = (None, false);
        for t in 0..300 {
            let out = f.tick(b.senses([30 * ONE, 0], t < 10));
            for a in b.apply(&out) {
                if let Action::Velocity(v) = a {
                    if v[1] > 0 && bounce.is_none() {
                        bounce = Some(v);
                    }
                }
            }
            if bounce.is_some() && f.rolling() && f.facing() == -1 && b.vx < 0 {
                left = true;
            }
            b.step(Some(3 * ONE));
        }
        let v = bounce.expect("Collide Right launches it");
        assert!(v[0] < 0 && v[1] > 10 * ONE, "115 degrees at 12 ({v:?})");
        assert!(left, "Land -> Left or right?: it rolls left");
    }

    #[test]
    fn a_sideways_recoil_drops_the_roll_speed_and_it_keeps_rolling() {
        let mut f = fsm();
        let mut b = Body { x: 0, y: 0, vx: 0, vy: 0, contacts: CONTACT_DOWN };
        for t in 0..60 {
            let out = f.tick(b.senses([30 * ONE, 0], t < 10));
            b.apply(&out);
            b.step(None);
        }
        assert!(f.rolling() && b.vx > 0);
        let out = f.horizontal_recoil(b.senses([30 * ONE, 0], true));
        b.apply(&out);
        // Recoil Decel R zeroes it, and FINISHED -> Roll R adds the first frame's Acceleration back in the same step.
        assert!(b.vx > 0 && b.vx < ONE, "it speeds up again from zero ({})", b.vx);
        assert!(f.rolling(), "FINISHED -> Roll R");
    }

    #[test]
    fn killed_it_stops() {
        let mut f = fsm();
        f.die();
        assert_eq!(f.tick(Senses { position: [0; 2], hero: [ONE, 0], in_alert_range: true, can_see_hero: true, velocity: [0; 2], contacts: 0 }).iter().count(), 0);
        assert!(!f.rolling());
    }
}
