//! The Fat Fly (Obble) on the HKFSM03 kernel: each placement's original trees (host/critter_families.json row `fat_fly`:
//! `fat fly bounce` and `Fatty Fly Attack`, both on the root) as an alternative to the hand-written controller (fat_fly.rs)
//! that a dev build selects by the row's cooked switch.
//!
//! The caller is the controller's: it owns the gravity-free body, the shot pool, the hits and the corpse, and it reports
//! after its solver step the velocity the body is left with (`moved`, Box2D zeroes a blocked axis) and the side a contact
//! stopped it on (`bonk`). The adapter answers in the controller's vocabulary (`fat_fly::Step`, `Clip`, `Side`), so the two
//! are interchangeable there.
//!
//! What the trees are given: their and the hero's positions (`Initialise`'s GetDistance, `Aim`'s GetAngleToTarget2D), the
//! body's velocity (`Stopped`'s GetVelocityAsAngle; `Fly 2`'s SetVelocityAsAngle and the Decelerates write it), and the
//! contact of the last move, which reaches `Fly 2`'s Collision2dEvent in the OnCollisionStay2D pass before the tick's fixed
//! steps; GetCollision2dInfo reads its normal. `TAKE DAMAGE` (a global transition of `Fatty Fly Attack`) is handed over at
//! once. `Attack`'s trigger frame is `fat_fly::ATTACK_TRIGGER_TICKS` after the clip starts.
//!
//! What this tier does not carry: the four FlingObjectsFromGlobalPool of `Attack` come back as the controller's volley
//! (`fat_fly::VOLLEY`, the same angles at `Shot Speed` 12), and the one-shot is the caller's.
use crate::critter_family::{fixed_steps, CritterFamily};
use crate::fat_fly::{Clip, Side, Step, ATTACK_TRIGGER_TICKS};
use crate::fsm3::{Block, Env, Tree, PH_COLLISION_STAY, PH_FIXED, PH_UPDATE};
use crate::ONE;
use hk_format::fsm3::Bank;

include!("../../../data/fat_fly_fsm3.rs");

const FAT_FLY: u8 = 0;
/// `states` of the row: Initialise, Stopped; `events`: TAKE DAMAGE.
const S_INITIALISE: usize = 0;
const E_TAKE_DAMAGE: usize = 0;
/// The FSM `Fatty Fly Attack` is in the row.
const ATTACK_FSM: u8 = 1;

fn bank(graph: u8) -> Bank<'static> {
    let (_, _, _, start, len) = GRAPHS[graph as usize];
    // SAFETY: the cooker parses every bank it emits and the module transport verifies its hash.
    unsafe { Bank::from_verified(&BANK[start as usize..start as usize + len as usize]) }
}

/// Whether the placement (`scene`, `source`) has a tree in the `fat_fly` table, and whether its tree drives it.
#[inline(never)]
pub fn family_of(scene: usize, source: u32) -> Option<bool> {
    let row = GRAPHS.iter().find(|(_, s, id, _, _)| *s as usize == scene && *id == source)?;
    Some(FAMILIES[row.0 as usize].interpreter)
}

/// One Fat Fly's trees.
#[derive(Clone, Copy)]
pub struct FatFlyFsm {
    mem: [u32; RUNTIME_FAT_FLY.div_ceil(4)],
    velocity: [i32; 2],
    /// The transform's x scale (Q16): `Face Left` sets 1, `Face Right` -1.
    scale_x: i32,
    /// The contact sides of the last move (up, right, down, left), for the next tick's collision pass.
    contacts: u8,
    dead: bool,
    fixed: u8,
    graph: u8,
    clip: Clip,
    /// Ticks left in the clip playing (0xffff: it loops), as `Env::anim_left`.
    anim_left: u16,
    /// Ticks since `Attack` started (0xffff: it is not playing).
    attack: u16,
}

impl FatFlyFsm {
    /// The placement's own trees, not started. `facing_right`: the authored x scale is -1, as for the controller.
    #[inline(never)]
    pub fn new(scene: usize, source: u32, facing_right: bool, seed: u32) -> Option<Self> {
        let graph = GRAPHS.iter().position(|(f, s, id, _, _)| *f == FAT_FLY && *s as usize == scene && *id == source)? as u8;
        let mut me = Self {
            mem: [0; RUNTIME_FAT_FLY.div_ceil(4)],
            velocity: [0; 2],
            scale_x: if facing_right { -ONE } else { ONE },
            contacts: 0,
            dead: false,
            fixed: 0,
            graph,
            clip: Clip::Fly,
            anim_left: 0xffff,
            attack: 0xffff,
        };
        let mut env = Env::new();
        // SAFETY: `mem` is the bank's runtime size, 4-aligned.
        unsafe { Tree::init(bank(graph), me.mem.as_mut_ptr().cast(), &mut env, seed) };
        Some(me)
    }
    fn family(&self) -> &'static CritterFamily {
        &FAMILIES[FAT_FLY as usize]
    }
    fn block(&mut self) -> Block<'static> {
        // SAFETY: laid out for this bank by `new`.
        unsafe { Block::new(bank(self.graph), self.mem.as_mut_ptr().cast()) }
    }
    /// Still in `Initialise`, watching the hero's distance.
    #[inline(never)]
    pub fn waiting(&mut self) -> bool {
        !self.dead && self.block().state(0) == self.family().states[S_INITIALISE]
    }
    #[inline(always)]
    pub fn velocity(&self) -> [i32; 2] {
        self.velocity
    }
    /// The controller's draw convention: +1 when the art is turned to face right (x scale -1).
    #[inline(always)]
    pub fn facing(&self) -> i32 {
        if self.scale_x < 0 {
            1
        } else {
            -1
        }
    }
    #[inline(always)]
    pub fn clip(&self) -> Clip {
        self.clip
    }
    #[inline(always)]
    pub fn dead(&self) -> bool {
        self.dead
    }
    /// The Fat Fly is killed: its trees stop for good.
    #[inline(never)]
    pub fn die(&mut self) {
        self.dead = true;
        self.velocity = [0; 2];
        let block = self.block();
        for f in 0..bank(self.graph).fsm_count() {
            block.kill(f);
        }
    }
    fn env(&self, position: [i32; 2], hero: [i32; 2]) -> Env {
        let mut env = Env::new();
        env.pos = [position[0], position[1], 0];
        env.hero = [hero[0], hero[1], 0];
        env.vel = self.velocity;
        env.scale_x = self.scale_x;
        env.anim_left = self.anim_left;
        env.clips = self.family().env_clips;
        env.contacts = self.contacts;
        env
    }
    /// `TAKE DAMAGE`: `Fatty Fly Attack` winds up from wherever it is, even asleep.
    #[inline(never)]
    pub fn took_damage(&mut self, position: [i32; 2], hero: [i32; 2]) {
        let ev = self.family().events[E_TAKE_DAMAGE];
        if self.dead || ev == 0xff {
            return;
        }
        let mut env = self.env(position, hero);
        {
            // SAFETY: laid out for this bank by `new`.
            let mut tree = unsafe { Tree::attach(bank(self.graph), self.mem.as_mut_ptr().cast(), &mut env) };
            tree.event(ATTACK_FSM, ev);
        }
        self.velocity = env.vel;
    }
    /// The body's velocity after the caller's solver step (a blocked axis is zero).
    #[inline(always)]
    pub fn moved(&mut self, velocity: [i32; 2]) {
        self.velocity = velocity;
    }
    /// A contact stopped the body on `side` in the last move.
    #[inline(always)]
    pub fn bonk(&mut self, side: Side) {
        self.contacts |= 1 << side as u8;
    }

    /// One 60 Hz tick.
    #[inline(never)]
    pub fn tick(&mut self, position: [i32; 2], hero: [i32; 2]) -> Step {
        let mut step = Step::default();
        if self.dead {
            return step;
        }
        if self.anim_left != 0 && self.anim_left != 0xffff {
            self.anim_left -= 1;
        }
        if self.attack != 0xffff {
            self.attack += 1;
        }
        let mut env = self.env(position, hero);
        env.trigger_frame = self.attack == ATTACK_TRIGGER_TICKS;
        {
            // SAFETY: laid out for this bank by `new`.
            let mut tree = unsafe { Tree::attach(bank(self.graph), self.mem.as_mut_ptr().cast(), &mut env) };
            // The last move's contact reaches OnCollisionStay2D first, then the frame's fixed steps and its update.
            if self.contacts != 0 {
                tree.step(PH_COLLISION_STAY);
            }
            for _ in 0..fixed_steps(&mut self.fixed) {
                tree.step(PH_FIXED);
            }
            tree.step(PH_UPDATE);
        }
        self.contacts = 0;
        self.anim_left = env.anim_left;
        self.velocity = env.vel;
        self.scale_x = env.scale_x;
        let clips = &self.family().clips;
        if let Some(&(id, _)) = env.plays[..env.play_count as usize].last() {
            if let Some(slot) = clips.iter().position(|c| *c == id) {
                self.clip = if slot == 1 { Clip::Attack } else { Clip::Fly };
                self.attack = if self.clip == Clip::Attack { 0 } else { 0xffff };
                step.play = Some(self.clip);
            }
        }
        step.volley = env.fling.count != 0;
        step
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::{vec, vec::Vec};

    fn fat_fly() -> FatFlyFsm {
        let (_, scene, id, _, _) = GRAPHS[0];
        FatFlyFsm::new(scene as usize, id, false, 7).expect("graph")
    }
    /// Ticks with the body carried by its velocity inside a box [0, 20] on both axes, reporting the walls it meets.
    fn fly(f: &mut FatFlyFsm, pos: &mut [i32; 2], hero: [i32; 2], ticks: u32) -> Vec<(u32, Step)> {
        let mut seen = vec![];
        for t in 0..ticks {
            let s = f.tick(*pos, hero);
            if s != Step::default() {
                seen.push((t, s));
            }
            let mut v = f.velocity();
            let next = [pos[0] + v[0] / 60, pos[1] + v[1] / 60];
            for axis in 0..2 {
                if !(0..=20 * ONE).contains(&next[axis]) {
                    let side = match (axis, v[axis] > 0) {
                        (0, true) => Side::Right,
                        (0, false) => Side::Left,
                        (_, true) => Side::Up,
                        (_, false) => Side::Down,
                    };
                    f.bonk(side);
                    v[axis] = 0;
                } else {
                    pos[axis] = next[axis];
                }
            }
            f.moved(v);
        }
        seen
    }

    #[test]
    fn it_sleeps_until_the_hero_is_within_twenty_five_units() {
        let mut f = fat_fly();
        let mut pos = [10 * ONE, 10 * ONE];
        assert!(fly(&mut f, &mut pos, [60 * ONE, 10 * ONE], 300).is_empty());
        assert!(f.waiting());
        assert_eq!(f.velocity(), [0, 0]);
        fly(&mut f, &mut pos, [30 * ONE, 10 * ONE], 3);
        assert!(!f.waiting());
        // It aims at the hero, to its right, at 4 units a second.
        let v = f.velocity();
        assert!(v[0] > 3 * ONE && v[1].abs() < ONE / 4, "{v:?}");
        assert_eq!(f.facing(), 1);
    }

    #[test]
    fn it_bounces_off_walls_and_throws_a_volley_every_few_seconds() {
        let mut f = fat_fly();
        let mut pos = [10 * ONE, 10 * ONE];
        let seen = fly(&mut f, &mut pos, [15 * ONE, 12 * ONE], 1800);
        assert!((0..=20 * ONE).contains(&pos[0]) && (0..=20 * ONE).contains(&pos[1]));
        let volleys: Vec<u32> = seen.iter().filter(|(_, s)| s.volley).map(|(t, _)| *t).collect();
        // WaitRandom(2, 3) + 0.35 + the trigger frame + the rest of Attack + CD 0.5: about 3.3 to 4.3 s a volley.
        assert!((6..=10).contains(&volleys.len()), "{volleys:?}");
        for (t, _) in seen.iter().filter(|(_, s)| s.volley) {
            let start = seen.iter().rev().find(|(u, s)| u <= t && s.play == Some(Clip::Attack)).expect("Attack");
            assert_eq!(t - start.0, u32::from(ATTACK_TRIGGER_TICKS));
        }
        f.die();
        assert_eq!(f.tick(pos, [15 * ONE, 12 * ONE]), Step::default());
    }

    #[test]
    fn taking_damage_winds_it_up_at_once() {
        let mut f = fat_fly();
        let mut pos = [10 * ONE, 10 * ONE];
        let hero = [15 * ONE, 10 * ONE];
        fly(&mut f, &mut pos, hero, 10);
        f.took_damage(pos, hero);
        let seen = fly(&mut f, &mut pos, hero, 60);
        // Attack Antic 0.35 s, then Attack Antic 2 plays Attack.
        let first = seen.iter().find(|(_, s)| s.play == Some(Clip::Attack)).expect("Attack");
        assert!((19..=23).contains(&first.0), "{}", first.0);
    }
}
