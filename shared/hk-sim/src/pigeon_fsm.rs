//! The Pigeon on the HKFSM03 kernel: each placement's four original trees (`Pigeon`, the `Hero Range` and `Enemy Range`
//! line-of-sight children, the `Waker`; host/critter_families.json row `pigeon`) as an alternative to the hand-written
//! controller (pigeon.rs) that a dev build selects by the row's cooked switch (`CritterFamily::interpreter`).
//!
//! The caller is the controller's: it owns the body (a trigger that moves by its velocity alone), the clip clock and the
//! coordinate edge, and it reads the controller's commands back (`pigeon::Actions`: a clip from a tick, the take-off rise),
//! the velocity and the mirror. What it gives the tree: the actor's and the hero's positions, whether the hero's body is in
//! the `Hero Range` circle (the child's trigger volume, whose enter, stay and exit this adapter derives), the room's terrain
//! edges (the child's RayCast2d), and the hero's spell (`HERO CAST SPELL`, which sends a perched bird to `Check`).
//!
//! The tree's own order: `Set Size` scales the bird, `Set Anim` picks an idle loop, `Set Frame` seeks into it and mirrors it
//! half the time; `Idle` waits for the `Hero Range` (or `Enemy Range`) bool its child writes; `Fly` lifts it half a unit,
//! plays `Fly` and turns away from the hero; `Right` / `Left` push it with AddForce2d every fixed step (50 a second, so
//! five 60 Hz ticks hold four fixed steps) for five seconds, then `Destroy`.
//!
//! The child FSMs run as their own objects (`Env::points`): the line-of-sight child casts from where it stands, (0, 0.6) above
//! the bird's origin (cast from the origin, a bird standing on a floor edge saw the floor between it and every hero, and
//! never flew).
//!
//! What this tier does not carry: ActivateAllChildren does not switch the children off; the
//! `Enemy Range` volume has no hero contact and nothing in the port is an enemy it would see; the Waker's circle collider
//! (the flock cascade) is a request nothing reads (nor in the source: host/pigeon.py `CHILDREN`); the draw takes FaceAngle's rotation from the velocity; `Set Size`'s scale changes the mirror's
//! magnitude only (the art is cooked at its authored size).
use crate::fsm3::{Block, Env, Tree, DIRTY_DESTROY, DIRTY_SPRITE_SCALE, PH_FIXED, PH_UPDATE};
use crate::pigeon::{Action, Actions, Clip, Phase};
use hk_format::fsm3::Bank;

use crate::critter_family::CritterFamily;
include!("../../../data/critter_fsm3.rs");

/// The children placement `graph`'s tree names (`Env::points`): where its child FSMs stand.
fn points(graph: u8) -> &'static [(u8, [i32; 2])] {
    POINT_SETS[GRAPH_POINTS[graph as usize] as usize]
}

fn bank(graph: u8) -> Bank<'static> {
    let (_, _, _, start, len) = GRAPHS[graph as usize];
    // SAFETY: the cooker parses every bank it emits and the module transport verifies its hash.
    unsafe { Bank::from_verified(&BANK[start as usize..start as usize + len as usize]) }
}

/// The family of the placement (`scene`, `source`), if a critter family's, and whether its tree drives it.
#[inline(never)]
pub fn family_of(scene: usize, source: u32) -> Option<(u8, bool)> {
    let row = GRAPHS.iter().find(|(_, s, id, _, _)| *s as usize == scene && *id == source)?;
    Some((row.0, FAMILIES[row.0 as usize].interpreter))
}

/// What the caller samples each tick.
#[derive(Clone, Copy, Debug)]
pub struct Senses<'a> {
    pub pos: [i32; 2],
    pub hero: [i32; 2],
    /// The hero's body overlaps the `Hero Range` circle.
    pub hero_in_range: bool,
    /// The hero cast a spell since the last tick.
    pub spell_cast: bool,
    /// The room's terrain edges.
    pub terrain: &'a [[i32; 4]],
}

/// One placement's trees.
#[derive(Clone, Copy)]
pub struct PigeonFsm {
    mem: [u32; RUNTIME_BYTES.div_ceil(4)],
    /// The transform's x scale and the tk2d sprite's (Q16.16): the mirror is the sign of their product.
    scale_x: i32,
    sprite_x: i32,
    velocity: [i32; 2],
    clip: Clip,
    /// Fixed steps owed: 50 a second against 60 ticks.
    fixed: u8,
    graph: u8,
    family: u8,
    in_range: bool,
    phase: Phase,
}

impl PigeonFsm {
    /// The placement's own trees, the bird standing in its authored mirror (`facing`, -1 for the art as authored).
    #[inline(never)]
    pub fn new(scene: usize, source: u32, facing: i8, seed: u32) -> Option<Self> {
        let graph = GRAPHS.iter().position(|(_, s, id, _, _)| *s as usize == scene && *id == source)? as u8;
        let mut me = Self {
            mem: [0; RUNTIME_BYTES.div_ceil(4)],
            scale_x: -(facing as i32) * crate::ONE,
            sprite_x: crate::ONE,
            velocity: [0; 2],
            clip: Clip::Idle1,
            fixed: 0,
            graph,
            family: GRAPHS[graph as usize].0,
            in_range: false,
            phase: Phase::Spawn,
        };
        let mut env = Env::new();
        env.set_points(points(graph));
        // SAFETY: `mem` is the bank's runtime size, 4-aligned.
        unsafe { Tree::init(bank(graph), me.mem.as_mut_ptr().cast(), &mut env, seed) };
        Some(me)
    }
    fn family(&self) -> &'static CritterFamily {
        &FAMILIES[self.family as usize]
    }
    #[inline(always)]
    pub fn phase(&self) -> Phase {
        self.phase
    }
    #[inline(always)]
    pub fn clip(&self) -> Clip {
        self.clip
    }
    #[inline(always)]
    pub fn velocity(&self) -> [i32; 2] {
        self.velocity
    }
    /// -1 for the art as authored (a positive mirror), +1 flipped, as the controller's.
    #[inline(always)]
    pub fn facing(&self) -> i32 {
        if (self.scale_x > 0) == (self.sprite_x > 0) {
            -1
        } else {
            1
        }
    }
    /// The object is killed: its trees stop for good.
    #[inline(never)]
    pub fn die(&mut self) {
        self.phase = Phase::Dead;
        self.velocity = [0; 2];
        self.kill();
    }
    /// The bird left the board (the caller's coordinate edge).
    #[inline(never)]
    pub fn leave(&mut self) {
        if self.phase != Phase::Dead {
            self.phase = Phase::Gone;
        }
        self.velocity = [0; 2];
        self.kill();
    }
    fn kill(&mut self) {
        // SAFETY: laid out for this bank by `new`.
        let block = unsafe { Block::new(bank(self.graph), self.mem.as_mut_ptr().cast()) };
        for f in 0..bank(self.graph).fsm_count() {
            block.kill(f);
        }
    }

    fn clip_of(&self, id: u32) -> Option<Clip> {
        let slot = self.family().clips.iter().position(|c| *c == id)?;
        Some([Clip::Idle1, Clip::Idle2, Clip::Idle3, Clip::Fly][slot])
    }

    /// One 60 Hz tick.
    #[inline(never)]
    pub fn tick(&mut self, senses: Senses<'_>) -> Actions {
        let mut out = Actions::new();
        if matches!(self.phase, Phase::Gone | Phase::Dead) {
            return out;
        }
        let family = self.family();
        let mut env = Env::new();
        env.set_points(points(self.graph));
        env.pos = [senses.pos[0], senses.pos[1], 0];
        env.hero = [senses.hero[0], senses.hero[1], 0];
        env.scale_x = self.scale_x;
        env.vel = self.velocity;
        env.sprite_scale = [self.sprite_x, crate::ONE];
        env.terrain = senses.terrain.as_ptr();
        env.terrain_count = senses.terrain.len().min(u16::MAX as usize) as u16;
        // The `Hero Range` child's trigger: entered, inside, left.
        let (was, now) = (self.in_range, senses.hero_in_range);
        env.trigger = u8::from(now && !was) | u8::from(now) << 1 | u8::from(was && !now) << 2;
        env.trigger_fsms = 1 << family.trigger_fsm;
        self.in_range = now;
        let start_y = env.pos[1];
        {
            // SAFETY: laid out for this bank by `new`.
            let mut tree = unsafe { Tree::attach(bank(self.graph), self.mem.as_mut_ptr().cast(), &mut env) };
            tree.step(PH_UPDATE);
            if senses.spell_cast && family.events[0] != 0xff {
                tree.event(0, family.events[0]);
            }
            // The fixed steps this tick holds: four in every five ticks.
            self.fixed += 5;
            while self.fixed >= 6 {
                self.fixed -= 6;
                tree.step(PH_FIXED);
            }
        }
        // The clip the tick ends on (a later play replaces an earlier one on the same animator).
        let last = env.plays[..env.play_count as usize].iter().rev().find_map(|&(id, from)| Some((self.clip_of(id)?, from)));
        if let Some((clip, from)) = last {
            self.clip = clip;
            out.push(Action::Play(clip, u32::from(from)));
        }
        // `Fly`'s Translate lifts the body on the take-off frame.
        if env.pos[1] != start_y {
            out.push(Action::Rise(env.pos[1] - start_y));
        }
        self.scale_x = env.scale_x;
        if env.dirty & DIRTY_SPRITE_SCALE != 0 {
            self.sprite_x = env.sprite_scale[0];
        }
        self.velocity = env.vel;
        if env.dirty & DIRTY_DESTROY != 0 {
            self.leave();
        } else {
            self.phase = if self.clip == Clip::Fly { Phase::Flying } else { Phase::Idle };
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ONE;

    fn bird() -> PigeonFsm {
        let (_, scene, id, _, _) = GRAPHS[0];
        PigeonFsm::new(scene as usize, id, -1, 7).expect("graph")
    }
    fn quiet() -> Senses<'static> {
        Senses { pos: [0, 0], hero: [20 * ONE, 0], hero_in_range: false, spell_cast: false, terrain: &[] }
    }

    #[test]
    fn a_perched_bird_picks_an_idle_loop_and_a_frame_and_sits() {
        let mut b = bird();
        let a = b.tick(quiet());
        let play = a.iter().find_map(|x| if let Action::Play(c, t) = x { Some((c, t)) } else { None });
        let (clip, tick) = play.expect("an idle loop");
        assert!(matches!(clip, Clip::Idle1 | Clip::Idle2 | Clip::Idle3));
        // Set Frame's RandomInt(0, 41) inclusive, five ticks a frame.
        assert!(tick % 5 == 0 && tick <= 41 * 5, "{tick}");
        for _ in 0..120 {
            assert!(b.tick(quiet()).iter().next().is_none());
        }
        assert_eq!(b.velocity(), [0, 0]);
        assert_eq!(b.phase(), Phase::Idle);
    }

    #[test]
    fn the_hero_in_range_with_a_clear_line_sends_it_away_from_the_hero() {
        let mut b = bird();
        b.tick(quiet());
        // The hero on the right, inside the circle, no terrain between: the child raycasts, writes Hero Range, and the next
        // update of Idle flies.
        let near = Senses { hero: [3 * ONE, ONE], hero_in_range: true, ..quiet() };
        let mut flew = false;
        let mut rose = 0;
        for _ in 0..4 {
            for a in b.tick(near).iter() {
                match a {
                    Action::Play(Clip::Fly, 0) => flew = true,
                    Action::Rise(dy) => rose += dy,
                    _ => {}
                }
            }
        }
        assert!(flew, "Fly played");
        assert_eq!(rose, ONE / 2, "Translate's half unit");
        assert_eq!(b.phase(), Phase::Flying);
        // CheckTargetDirection: the hero right sends `2`, the Left state: it accelerates left and up.
        for _ in 0..30 {
            b.tick(near);
        }
        let v = b.velocity();
        assert!(v[0] < 0 && v[1] > 0, "{v:?}");
        // Left's Tk2dSpriteSetScale(-1) on Right/Left's SetScale(1): the art flipped, facing +1.
        assert_eq!(b.facing(), 1);
    }

    #[test]
    fn a_bird_standing_on_the_floor_sees_over_it() {
        // The `Hero Range` child casts from where it stands, 0.6 above the bird's origin: a bird whose origin is on the floor
        // edge still sees a hero standing on the same floor (cast from the origin, the floor would hide every hero).
        let mut b = bird();
        b.tick(quiet());
        static FLOOR: [[i32; 4]; 1] = [[-10 * ONE, 0, 10 * ONE, 0]];
        let floor: &'static [[i32; 4]] = &FLOOR;
        let near = Senses { hero: [3 * ONE, ONE / 2], hero_in_range: true, terrain: floor, ..quiet() };
        let mut flew = false;
        for _ in 0..4 {
            b.tick(near);
            flew |= b.phase() == Phase::Flying;
        }
        assert!(flew);
    }

    #[test]
    fn terrain_between_keeps_it_perched() {
        let mut b = bird();
        b.tick(quiet());
        static WALL: [[i32; 4]; 1] = [[ONE, -10 * ONE, ONE, 10 * ONE]];
        let wall: &'static [[i32; 4]] = &WALL;
        let blocked = Senses { hero: [3 * ONE, 0], hero_in_range: true, terrain: wall, ..quiet() };
        for _ in 0..60 {
            assert!(b.tick(blocked).iter().all(|a| !matches!(a, Action::Play(Clip::Fly, _))));
        }
        assert_eq!(b.phase(), Phase::Idle);
    }

    #[test]
    fn it_is_destroyed_five_seconds_after_take_off() {
        let mut b = bird();
        b.tick(quiet());
        let near = Senses { hero: [-3 * ONE, 0], hero_in_range: true, ..quiet() };
        let mut ticks = 0;
        while b.phase() != Phase::Gone {
            b.tick(near);
            ticks += 1;
            assert!(ticks < 400);
        }
        // Wait(5): 300 ticks after Right/Left was entered, plus the frames to see the hero and take off.
        assert!((300..=305).contains(&ticks), "{ticks}");
        assert!(b.tick(near).iter().next().is_none());
    }
}
