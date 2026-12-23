//! The Moss Walker (Mosscreep) on the HKFSM03 kernel: each placement's original `Moss Walker` tree with the `FSM` of its
//! `Wake Range` child (host/critter_families.json row `moss_walker`), as an alternative to the hand-written controller
//! (moss_walker.rs) that a dev build selects by the row's cooked switch.
//!
//! The caller is the controller's: it owns the body against terrain (gravity on or off as the tree set it), the hits, the
//! corpse and every draw. The adapter answers in the controller's vocabulary (`moss_walker::Step`, `Clip`, `Sound`), with
//! the velocity, the facing and whether it is buried, so the two are interchangeable there.
//!
//! What the tree is given: its and the hero's positions, its transform (the placement's z angle and the signs of its x and
//! y scales, which `Check Type` and `Check Dir` read and FlipScale flips), the hero's body against the `Wake Range` circle
//! (the child's trigger volume, whose enter, stay and exit this adapter derives), the room's terrain edges (the three child
//! rays `Walking` and `Turn Check` cast in `Space.Self`, and the child's line to the hero), and the body's velocity, which
//! it keeps (SetVelocity2d) until terrain stops it (`blocked`).
//!
//! What it gives back, read off the step: the velocity, the facing (the x scale's sign: the art faces left at +1), the clip
//! by its slot in the row, the gravity scale, the recoil freeze, `SetInvincible` (buried: no hit effect, no contact damage,
//! a NonBouncer), the emerge sounds (`Shake`'s AudioPlayerOneShot), the footstep loop (`Walk Start`'s AudioPlay until
//! `Hide`'s AudioStop), and `Walking`'s ConstrainMovement (a step of more than a quarter unit since its last update is cut
//! back), as a position.
//!
//! What this tier does not carry: the grass particles (`Shake Grass`, `Hide Grass`, `Flip Particles?`'s SetRotation of
//! them), the NonBouncer's SendMessage (buried stands for it), SetIsKinematic2d (the caller's body has no kinematic state;
//! the buried walker's gravity is the tree's scale as for the controller).
use crate::critter_family::{fixed_steps, CritterFamily};
use crate::fsm3::{
    Block, Env, Tree, HEALTH_INVINCIBLE, HEALTH_INVINCIBLE_ON, PH_FIXED, PH_UPDATE, RECOIL_FREEZE, RECOIL_FREEZE_ON,
    SOUND_ONE_SHOT, SOUND_PLAY, SOUND_STARTLE, SW_AUDIO_STOP, UNWRITTEN,
};
use crate::moss_walker::{Clip, Sound, Step};
use hk_format::fsm3::Bank;

include!("../../../data/moss_walker_fsm3.rs");

const MOSS_WALKER: u8 = 0;
/// `clips` of the row: Walk, Turn, Shake, Appear, Bury.
const CLIPS: [Clip; 5] = [Clip::Walk, Clip::Turn, Clip::Shake, Clip::Appear, Clip::Bury];
/// `states` of the row: Rest, Walking, Turn Check, Cancel Frame, Walk Start, Turn.
#[cfg(test)]
const S_REST: usize = 0;

/// The children placement `graph`'s tree names (`Env::points`): where its child FSMs and rays stand.
fn points(graph: u8) -> &'static [(u8, [i32; 2])] {
    POINT_SETS[GRAPH_POINTS[graph as usize] as usize]
}

fn bank(graph: u8) -> Bank<'static> {
    let (_, _, _, start, len) = GRAPHS[graph as usize];
    // SAFETY: the cooker parses every bank it emits and the module transport verifies its hash.
    unsafe { Bank::from_verified(&BANK[start as usize..start as usize + len as usize]) }
}

/// Whether the row's switch is on: a constant of the cooked table, so a build with it off drops the adapter and its bank
/// from the family's module when the caller checks it first.
#[inline(always)]
pub fn switched_on() -> bool {
    FAMILIES[MOSS_WALKER as usize].interpreter
}

/// Whether the placement (`scene`, `source`) has a tree in the `moss_walker` table, and whether its tree drives it.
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
    /// The hero's body overlaps the `Wake Range` circle (`moss_walker::WAKE_RADIUS` about the walker).
    pub hero_in_range: bool,
    /// The room's terrain edges (the rays).
    pub terrain: &'a [[i32; 4]],
}

/// One Moss Walker's trees.
#[derive(Clone, Copy)]
pub struct MossWalkerFsm {
    mem: [u32; RUNTIME_MOSS_WALKER.div_ceil(4)],
    vel: [i32; 2],
    /// The transform's x scale (Q16.16): +1 faces left, as the art does.
    scale_x: i32,
    /// The z angle, Q16.16 degrees in [0, 360).
    rotation: i32,
    /// Ticks left in the once-clip playing (0xffff: it loops), as `Env::anim_left`.
    anim_left: u16,
    clip: Clip,
    fixed: u8,
    graph: u8,
    flip_y: bool,
    in_range: bool,
    dead: bool,
    /// `SetInvincible`: buried, as authored until `Activate`.
    invincible: bool,
    /// `SetGravity2dScale` is not zero.
    gravity: bool,
    /// `SetRecoilFreeze`.
    recoil_freeze: bool,
    /// The AudioSource's footstep loop plays.
    footsteps: bool,
}

impl MossWalkerFsm {
    /// The placement's own trees, not started: the first tick enters `Init`. `facing` is +1 for a placement whose x scale
    /// is -1; `rotation` is its z angle (Q16.16 degrees); `flip_y` says its y scale is -1.
    #[inline(never)]
    pub fn new(scene: usize, source: u32, facing: i8, rotation: i32, flip_y: bool, seed: u32) -> Option<Self> {
        let graph = GRAPHS.iter().position(|(f, s, id, _, _)| *f == MOSS_WALKER && *s as usize == scene && *id == source)? as u8;
        let mut me = Self {
            mem: [0; RUNTIME_MOSS_WALKER.div_ceil(4)],
            vel: [0; 2],
            scale_x: -(facing as i32) * crate::ONE,
            rotation: rotation.rem_euclid(360 << 16),
            anim_left: 0xffff,
            clip: Clip::Rest,
            fixed: 0,
            graph,
            flip_y,
            in_range: false,
            dead: false,
            invincible: true,
            gravity: !flip_y && rotation == 0,
            recoil_freeze: false,
            footsteps: false,
        };
        let mut env = Env::new();
        env.set_points(points(graph));
        // SAFETY: `mem` is the bank's runtime size, 4-aligned.
        unsafe { Tree::init(bank(graph), me.mem.as_mut_ptr().cast(), &mut env, seed) };
        Some(me)
    }
    fn family(&self) -> &'static CritterFamily {
        &FAMILIES[MOSS_WALKER as usize]
    }
    #[cfg(test)]
    fn block(&mut self) -> Block<'static> {
        // SAFETY: laid out for this bank by `new`.
        unsafe { Block::new(bank(self.graph), self.mem.as_mut_ptr().cast()) }
    }
    /// The body's velocity the tree last set, less what terrain took (`blocked`).
    #[inline(always)]
    pub fn velocity(&self) -> [i32; 2] {
        self.vel
    }
    /// +1 right (x scale -1), -1 left, as `MossWalker::facing`.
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
    /// Buried: `SetInvincible` on (no hit effect, no contact damage, a NonBouncer), as `MossWalker::hidden`.
    #[inline(always)]
    pub fn hidden(&self) -> bool {
        self.invincible && !self.dead
    }
    /// `SetGravity2dScale` 1, as `MossWalker::gravity`.
    #[inline(always)]
    pub fn gravity(&self) -> bool {
        self.gravity
    }
    /// `Recoil` not frozen, as `MossWalker::recoils`.
    #[inline(always)]
    pub fn recoils(&self) -> bool {
        !self.recoil_freeze
    }
    /// The footstep loop plays (`Walk Start` to `Hide`).
    #[inline(always)]
    pub fn footsteps(&self) -> bool {
        self.footsteps && !self.dead
    }
    #[inline(always)]
    pub fn dead(&self) -> bool {
        self.dead
    }
    /// A blocking contact (Box2D, no friction) or `Recoil::Freeze` zeroed the body's velocity on these axes; it stays so
    /// until a state sets it again, as `MossWalker::stopped`.
    #[inline(never)]
    pub fn blocked(&mut self, x: bool, y: bool) {
        if x {
            self.vel[0] = 0;
        }
        if y {
            self.vel[1] = 0;
        }
    }
    /// The Moss Walker is killed: its trees stop for good.
    #[inline(never)]
    pub fn die(&mut self) {
        self.dead = true;
        self.vel = [0; 2];
        self.footsteps = false;
        // SAFETY: laid out for this bank by `new`.
        let block = unsafe { Block::new(bank(self.graph), self.mem.as_mut_ptr().cast()) };
        for f in 0..bank(self.graph).fsm_count() {
            block.kill(f);
        }
    }

    /// One 60 Hz tick: the step, and where ConstrainMovement left the walker when it moved it.
    #[inline(never)]
    pub fn tick(&mut self, senses: Senses<'_>) -> (Step, Option<[i32; 2]>) {
        let mut step = Step::default();
        if self.dead {
            return (step, None);
        }
        if self.anim_left != 0 && self.anim_left != 0xffff {
            self.anim_left -= 1;
        }
        let family = self.family();
        let mut env = Env::new();
        env.set_points(points(self.graph));
        env.pos = [senses.position[0], senses.position[1], 0];
        env.hero = [senses.hero[0], senses.hero[1], 0];
        env.vel = self.vel;
        env.scale_x = self.scale_x;
        env.scale_y = if self.flip_y { -crate::ONE } else { crate::ONE };
        env.rotation = self.rotation;
        env.anim_left = self.anim_left;
        env.clips = family.env_clips;
        env.terrain = senses.terrain.as_ptr();
        env.terrain_count = senses.terrain.len().min(u16::MAX as usize) as u16;
        // The `Wake Range` child's trigger: entered, inside, left.
        let (was, now) = (self.in_range, senses.hero_in_range);
        env.trigger = u8::from(now && !was) | u8::from(now) << 1 | u8::from(was && !now) << 2;
        env.trigger_fsms = 1 << family.trigger_fsm;
        self.in_range = now;
        {
            // SAFETY: laid out for this bank by `new`.
            let mut tree = unsafe { Tree::attach(bank(self.graph), self.mem.as_mut_ptr().cast(), &mut env) };
            // Unity runs the fixed steps of a frame before its updates.
            for _ in 0..fixed_steps(&mut self.fixed) {
                tree.step(PH_FIXED);
            }
            tree.step(PH_UPDATE);
        }
        self.vel = env.vel;
        self.scale_x = env.scale_x;
        self.anim_left = env.anim_left;
        if env.gravity != UNWRITTEN {
            self.gravity = env.gravity != 0;
        }
        if env.recoil & RECOIL_FREEZE != 0 {
            self.recoil_freeze = env.recoil & RECOIL_FREEZE_ON != 0;
        }
        if env.health & HEALTH_INVINCIBLE != 0 {
            self.invincible = env.health & HEALTH_INVINCIBLE_ON != 0;
        }
        // `Walk Start`'s AudioPlay, the tree's only one: its clip is a null reference (the source's own loop), which the cook
        // keeps as a one-shot of an unnamed clip.
        if env.sound & (SOUND_PLAY | SOUND_ONE_SHOT) != 0 {
            self.footsteps = true;
            step.sound = Some(Sound::LoopOn);
        }
        if env.switches & SW_AUDIO_STOP != 0 {
            self.footsteps = false;
            step.sound = Some(Sound::LoopOff);
        }
        // `Shake`'s emerge and look.
        if env.sound & SOUND_STARTLE != 0 {
            step.sound = Some(Sound::Emerge);
        }
        let clips = &family.clips;
        if let Some(&(id, _)) = env.plays[..env.play_count as usize].last() {
            if let Some(slot) = clips.iter().position(|c| *c == id).filter(|s| *s < CLIPS.len()) {
                self.clip = CLIPS[slot];
                step.play = Some(self.clip);
            }
        }
        let moved = [env.pos[0], env.pos[1]];
        (step, (moved != senses.position).then_some(moved))
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use crate::ONE;

    /// The first placement with the row's plain tree (not a roamer): Fungus1_01 `Moss Walker`.
    fn fsm(facing: i8, rotation: i32, flip_y: bool) -> MossWalkerFsm {
        MossWalkerFsm::new(46, 7917, facing, rotation, flip_y, 7).expect("tree")
    }
    /// A floor from x -20 to 20 at y -1 (under the walker's feet: `Edge Range` casts from y -0.65 and `Ground Range`
    /// from -0.31, a unit down each), ending in ledges.
    const FLOOR: [[i32; 4]; 1] = [[-20 * ONE, -ONE, 20 * ONE, -ONE]];
    fn senses<'a>(position: [i32; 2], hero: [i32; 2], in_range: bool, terrain: &'a [[i32; 4]]) -> Senses<'a> {
        Senses { position, hero, hero_in_range: in_range, terrain }
    }
    /// Moves the walker along its velocity (no gravity: it stays on its line), as the caller's body does. The hero is in the
    /// `Wake Range` circle while within 30 units on each axis (a wide circle, so a walk stays awake).
    fn run(f: &mut MossWalkerFsm, pos: &mut [i32; 2], hero: [i32; 2], terrain: &[[i32; 4]], ticks: u32, mut each: impl FnMut(u32, &MossWalkerFsm, Step)) {
        for t in 0..ticks {
            let near = (hero[0] - pos[0]).abs() < 30 * ONE && (hero[1] - pos[1]).abs() < 30 * ONE;
            let (s, at) = f.tick(senses(*pos, hero, near, terrain));
            if let Some(at) = at {
                *pos = at;
            }
            let v = f.velocity();
            pos[0] += v[0] / 60;
            pos[1] += v[1] / 60;
            each(t, f, s);
        }
    }

    #[test]
    fn buried_until_the_hero_comes_in_sight() {
        let mut f = fsm(-1, 0, false);
        let mut pos = [0, 0];
        run(&mut f, &mut pos, [40 * ONE, 0], &FLOOR, 300, |_, f, s| {
            assert!(f.hidden());
            assert_eq!(f.velocity(), [0, 0]);
            assert_eq!(s.sound, None);
        });
        assert_eq!(f.block().state(0), f.family().states[S_REST]);
        assert!(f.gravity() && f.recoils(), "Check Type: FLOOR");
    }

    /// The `Wake Range` child's line to the hero is cut by terrain: the hero in the circle does not wake it.
    #[test]
    fn terrain_between_keeps_it_buried() {
        let mut f = fsm(-1, 0, false);
        let mut pos = [0, 0];
        let wall = [FLOOR[0], [-2 * ONE, -ONE, -2 * ONE, 4 * ONE]];
        run(&mut f, &mut pos, [-4 * ONE, 0], &wall, 300, |_, f, _| assert!(f.hidden()));
        // In the clear it wakes.
        let mut woke = false;
        run(&mut f, &mut pos, [-4 * ONE, 0], &FLOOR, 300, |_, _, s| woke |= s.sound == Some(Sound::Emerge));
        assert!(woke);
    }

    #[test]
    fn seen_it_shakes_appears_and_walks_left_then_turns_at_the_ledge() {
        let mut f = fsm(-1, 0, false);
        let mut pos = [0, 0];
        let hero = [-4 * ONE, 0];
        let (mut emerge, mut appear, mut walk, mut turn) = (None, None, None, None);
        run(&mut f, &mut pos, hero, &FLOOR, 1800, |t, f, s| {
            if s.sound == Some(Sound::Emerge) && emerge.is_none() {
                emerge = Some(t);
            }
            if s.play == Some(Clip::Appear) && appear.is_none() {
                appear = Some(t);
                assert!(f.hidden(), "buried until Activate");
            }
            if s.play == Some(Clip::Walk) && walk.is_none() {
                walk = Some(t);
                assert!(!f.hidden() && f.footsteps(), "{} {}", f.hidden(), f.footsteps());
                assert_eq!(f.velocity(), [-3 * ONE, 0], "authored scale 1 faces left and walks left");
            }
            if s.play == Some(Clip::Turn) && turn.is_none() {
                turn = Some(t);
            }
        });
        let (e, a, w) = (emerge.expect("emerge"), appear.expect("appear"), walk.expect("walk"));
        assert!(e <= 61, "Wake Pause 0..1 s ({e})");
        assert_eq!(a - e, 72, "Shake 1.2 s");
        assert_eq!(w - a, 30, "Appear's five frames at 10 fps");
        let t = turn.expect("it turns at the ledge");
        assert!(t > w + 60, "{w} {t}");
        assert!(pos[0] > -21 * ONE, "it turned before the end of the floor ({pos:?})");
    }

    #[test]
    fn a_turn_flips_the_rays_and_it_walks_back_right() {
        let mut f = fsm(-1, 0, false);
        let mut pos = [16 * ONE, 0];
        let hero = [12 * ONE, 0];
        let mut turns = 0;
        let mut facings = std::vec::Vec::new();
        run(&mut f, &mut pos, hero, &FLOOR, 2400, |_, f, s| {
            if s.play == Some(Clip::Turn) {
                turns += 1;
            }
            if s.play == Some(Clip::Walk) {
                facings.push(f.facing());
            }
        });
        assert!(turns >= 1, "it turned");
        assert!(facings.contains(&1) && facings.contains(&-1), "{facings:?}");
        // Walking right again after the turn at the left ledge, or back left after the right one: either way it stays on
        // the floor.
        assert!(pos[0].abs() < 21 * ONE, "{pos:?}");
    }

    /// Fungus1_31 `Moss Walker (1)`: rotation 90, y scale -1. `Check Type` reads WALL before the scale: no gravity, recoil
    /// frozen, and the walk is along world y.
    #[test]
    fn a_wall_walker_walks_along_y_without_gravity() {
        let mut f = MossWalkerFsm::new(63, 9604, -1, 90 << 16, true, 3).expect("tree");
        let mut pos = [0, 0];
        let mut walking = None;
        run(&mut f, &mut pos, [2 * ONE, 0], &[], 400, |_, f, s| {
            if s.play == Some(Clip::Walk) && walking.is_none() {
                walking = Some(f.velocity());
            }
        });
        assert!(!f.gravity() && !f.recoils());
        assert_eq!(walking, Some([0, -3 * ONE]), "LEFT DOWN");
    }

    #[test]
    fn killed_it_stops() {
        let mut f = fsm(-1, 0, false);
        f.die();
        let (s, at) = f.tick(senses([0, 0], [ONE, 0], true, &FLOOR));
        assert_eq!((s, at), (Step::default(), None));
        assert!(!f.hidden() && !f.footsteps());
    }
}
