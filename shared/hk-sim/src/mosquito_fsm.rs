//! The Mosquito (Squit) on the HKFSM03 kernel: each placement's original `Mozzie` tree (host/critter_families.json row
//! `mosquito`) as an alternative to the hand-written controller (mosquito.rs) that a dev build selects by the row's cooked
//! switch.
//!
//! The caller is the controller's: it owns the gravity-free body against terrain, the alert circle and its ray, hits,
//! Recoil displacement, the corpse and every draw. The adapter answers in the controller's vocabulary (`mosquito::Senses`,
//! `Step`, `Clip`, `Sound`, the velocity, the facing, the rotation, `TileDetector` and the recoil speed), so the two are
//! interchangeable there.
//!
//! What the tree is given: its and the hero's positions, the detector's two answers (`CheckCanSeeHero`, `CheckAlertRange`),
//! the alert radius (`FindAlertRange`), the body's velocity, which it keeps (IdleBuzz, DistanceFly, the lunge's
//! SetVelocityAsAngle, the decelerations), and a lunge's terrain contact as the collision-enter callback (`Lunging`'s
//! Collision2dEvent HIT WALL).
//!
//! What it gives back, read off the step: the facing from FaceObject and FaceDirection, or from `Lunge L`/`R`'s SetScale
//! (x -1 faces right); the z angle FaceAngle and SetRotation leave; the clip by its slot in the row; the sounds by where
//! they are asked (`Startle`'s AudioPlayerOneShot is the call; an AudioPlaySimple is the wind-up's prepare in `Startle` and
//! `Attack Antic`, else `Check Dir`'s charge; `Pull Out`'s one-shot is the wall hit); the fly loop off from `Attack Antic`'s
//! AudioStop until `Recover`'s AudioPlay; `TileDetector` gone from the first `Attack Antic`; SetRecoilSpeed's speed.
//!
//! What this tier does not carry: the `FSM` tree's GO UP/DOWN/LEFT/RIGHT pushes (it is not in the row), `Lunging`'s
//! HIT RIGHT/LEFT/UP/DOWN (nothing in the light tier sends them), and the effects `Lunging` and `Pull Out` make.
use crate::critter_family::{fixed_steps, CritterFamily};
use crate::fsm3::{
    Block, Env, Tree, DIRTY_SCALE, PH_COLLISION_ENTER, PH_FIXED, PH_UPDATE, RECOIL_SPEED, SOUND_ONE_SHOT, SOUND_SIMPLE,
    SOUND_STARTLE, SW_AUDIO_STOP,
};
use crate::mosquito::{Clip, Senses, Sound, Step, ALERT_RADIUS};
use hk_format::fsm3::Bank;

include!("../../../data/mosquito_fsm3.rs");

const MOSQUITO: u8 = 0;
/// `states` of the row: Idle, Startle, Attack Antic, Pull Out, Recover.
const S_STARTLE: usize = 1;
const S_ANTIC: usize = 2;
const S_PULL_OUT: usize = 3;
const S_RECOVER: usize = 4;
/// `clips` of the row, in `Clip`'s order.
const CLIPS: [Clip; 6] = [Clip::Idle, Clip::TurnToIdle, Clip::Startle, Clip::AttackAntic, Clip::Attack, Clip::DeathAir];

fn bank(graph: u8) -> Bank<'static> {
    let (_, _, _, start, len) = GRAPHS[graph as usize];
    // SAFETY: the cooker parses every bank it emits and the module transport verifies its hash.
    unsafe { Bank::from_verified(&BANK[start as usize..start as usize + len as usize]) }
}

/// Whether the row's switch is on: a constant of the cooked table, so a build with it off (the default) drops the adapter
/// and its bank from the family's module when the caller checks it first.
#[inline(always)]
pub fn switched_on() -> bool {
    FAMILIES[MOSQUITO as usize].interpreter
}

/// Whether the placement (`scene`, `source`) has a tree in the `mosquito` table, and whether its tree drives it.
#[inline(never)]
pub fn family_of(scene: usize, source: u32) -> Option<bool> {
    let row = GRAPHS.iter().find(|(_, s, id, _, _)| *s as usize == scene && *id == source)?;
    Some(FAMILIES[row.0 as usize].interpreter)
}

/// One Mosquito's tree.
#[derive(Clone, Copy)]
pub struct MosquitoFsm {
    mem: [u32; RUNTIME_MOSQUITO.div_ceil(4)],
    vel: [i32; 2],
    /// +1 facing right (x scale -1), -1 left: the art faces left.
    facing: i8,
    /// The z angle, Q16.16 degrees (FaceAngle, SetRotation).
    rotation: i32,
    /// Ticks left in the once-clip playing (0xffff: it loops), as `Env::anim_left`.
    anim_left: u16,
    clip: Clip,
    fixed: u8,
    graph: u8,
    dead: bool,
    tile_detector: bool,
    recoil_off: bool,
    /// The AudioSource's `mosquito_fly_loop` plays.
    fly_loop: bool,
}

impl MosquitoFsm {
    /// The placement's own tree, not started.
    #[inline(never)]
    pub fn new(scene: usize, source: u32, seed: u32) -> Option<Self> {
        let graph = GRAPHS.iter().position(|(f, s, id, _, _)| *f == MOSQUITO && *s as usize == scene && *id == source)? as u8;
        let mut me = Self {
            mem: [0; RUNTIME_MOSQUITO.div_ceil(4)],
            vel: [0; 2],
            facing: -1,
            rotation: 0,
            anim_left: 0xffff,
            clip: Clip::Idle,
            fixed: 0,
            graph,
            dead: false,
            tile_detector: true,
            recoil_off: false,
            fly_loop: true,
        };
        let mut env = Env::new();
        // SAFETY: `mem` is the bank's runtime size, 4-aligned.
        unsafe { Tree::init(bank(graph), me.mem.as_mut_ptr().cast(), &mut env, seed) };
        Some(me)
    }
    fn family(&self) -> &'static CritterFamily {
        &FAMILIES[MOSQUITO as usize]
    }
    #[cfg(test)]
    fn block(&mut self) -> Block<'static> {
        // SAFETY: laid out for this bank by `new`.
        unsafe { Block::new(bank(self.graph), self.mem.as_mut_ptr().cast()) }
    }
    #[inline(always)]
    pub fn velocity(&self) -> [i32; 2] {
        self.vel
    }
    /// +1 right, -1 left, as `Mosquito::facing`.
    #[inline(always)]
    pub fn facing(&self) -> i32 {
        self.facing as i32
    }
    #[inline(always)]
    pub fn clip(&self) -> Clip {
        self.clip
    }
    #[inline(always)]
    pub fn dead(&self) -> bool {
        self.dead
    }
    /// The sprite's rotation as a unit vector (Q16, (ONE, 0) upright), as `Mosquito::rotation`.
    #[inline(never)]
    pub fn rotation(&self) -> [i32; 2] {
        let q12 = (self.rotation.rem_euclid(360 << 16) / 5760) as u16;
        [psx_math::sincos::cos_q12(q12) << 4, psx_math::sincos::sin_q12(q12) << 4]
    }
    #[inline(always)]
    pub fn tile_detector(&self) -> bool {
        self.tile_detector
    }
    /// 0 from `Check Dir` until `Pull Out` sets it back (`Mosquito::recoil_speed`'s two values).
    #[inline(always)]
    pub fn recoil_speed(&self) -> i32 {
        if self.recoil_off {
            0
        } else {
            crate::mosquito::RECOIL_SPEED
        }
    }
    #[inline(always)]
    pub fn fly_loop(&self) -> bool {
        self.fly_loop && !self.dead
    }
    /// The Mosquito is killed: its tree stops for good.
    #[inline(never)]
    pub fn die(&mut self) {
        self.dead = true;
        self.vel = [0; 2];
        // SAFETY: laid out for this bank by `new`.
        let block = unsafe { Block::new(bank(self.graph), self.mem.as_mut_ptr().cast()) };
        for f in 0..bank(self.graph).fsm_count() {
            block.kill(f);
        }
    }

    /// One 60 Hz tick. `in_range` is `CheckAlertRange`'s answer (the hero inside the alert circle); `senses.can_see_hero`
    /// adds the ray.
    #[inline(never)]
    pub fn tick(&mut self, senses: Senses, in_range: bool) -> Step {
        let mut step = Step::default();
        if self.dead {
            return step;
        }
        if self.anim_left != 0 && self.anim_left != 0xffff {
            self.anim_left -= 1;
        }
        let mut env = Env::new();
        env.pos = [senses.position[0], senses.position[1], 0];
        env.hero = [senses.hero[0], senses.hero[1], 0];
        env.can_see_hero = senses.can_see_hero;
        env.in_alert_range = in_range;
        env.alert_range = ALERT_RADIUS;
        env.vel = self.vel;
        env.facing = self.facing;
        env.scale_x = -(self.facing as i32) * crate::ONE;
        env.rotation = self.rotation;
        env.anim_left = self.anim_left;
        env.clips = self.family().env_clips;
        let state = {
            // SAFETY: laid out for this bank by `new`.
            let mut tree = unsafe { Tree::attach(bank(self.graph), self.mem.as_mut_ptr().cast(), &mut env) };
            // OnCollisionEnter2D comes before the frame's updates.
            if senses.hit_terrain {
                tree.env.contacts = 1;
                tree.step(PH_COLLISION_ENTER);
                tree.env.contacts = 0;
            }
            for _ in 0..fixed_steps(&mut self.fixed) {
                tree.step(PH_FIXED);
            }
            tree.step(PH_UPDATE);
            tree.state(0)
        };
        let states = &self.family().states;
        self.vel = env.vel;
        self.rotation = env.rotation;
        self.anim_left = env.anim_left;
        self.facing = if env.dirty & DIRTY_SCALE != 0 {
            if env.scale_x < 0 { 1 } else { -1 }
        } else if env.facing != 0 {
            env.facing
        } else {
            self.facing
        };
        if env.recoil & RECOIL_SPEED != 0 {
            self.recoil_off = env.recoil_speed == 0;
        }
        if state == states[S_ANTIC] {
            self.tile_detector = false;
        }
        if env.sound & SOUND_STARTLE != 0 {
            step.sounds[0] = Some(Sound::Call);
        }
        let mut more = |s: Sound| {
            if let Some(slot) = step.sounds.iter_mut().find(|x| x.is_none()) {
                *slot = Some(s);
            }
        };
        if env.sound & SOUND_SIMPLE != 0 {
            more(if state == states[S_STARTLE] || state == states[S_ANTIC] { Sound::Prepare } else { Sound::Charge });
        }
        if env.switches & SW_AUDIO_STOP != 0 {
            self.fly_loop = false;
        }
        if env.sound & SOUND_ONE_SHOT != 0 {
            if state == states[S_RECOVER] {
                self.fly_loop = true;
            } else if state == states[S_PULL_OUT] {
                more(Sound::WallHit);
            }
        }
        let clips = &self.family().clips;
        if let Some(&(id, _)) = env.plays[..env.play_count as usize].last() {
            if let Some(slot) = clips.iter().position(|c| *c == id).filter(|s| *s < CLIPS.len()) {
                self.clip = CLIPS[slot];
                step.play = Some(self.clip);
            }
        }
        step
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use crate::ONE;

    fn fsm() -> MosquitoFsm {
        let (_, scene, id, _, _) = GRAPHS[0];
        MosquitoFsm::new(scene as usize, id, 7).expect("tree")
    }
    fn senses(position: [i32; 2], hero: [i32; 2], see: bool, hit: bool) -> Senses {
        Senses { position, hero, can_see_hero: see, hit_terrain: hit }
    }
    /// Moves the body by the tree's velocity, as the caller does.
    fn run(f: &mut MosquitoFsm, pos: &mut [i32; 2], hero: [i32; 2], see: bool, ticks: u32, mut each: impl FnMut(u32, &MosquitoFsm, Step)) {
        for t in 0..ticks {
            let s = f.tick(senses(*pos, hero, see, false), see);
            let v = f.velocity();
            pos[0] += v[0] / 60;
            pos[1] += v[1] / 60;
            each(t, f, s);
        }
    }

    #[test]
    fn it_buzzes_about_where_it_started_while_it_sees_no_one() {
        let mut f = fsm();
        let start = [0, 0];
        let mut pos = start;
        let mut moved = false;
        run(&mut f, &mut pos, [100 * ONE, 0], false, 600, |_, f, s| {
            moved |= f.velocity() != [0, 0];
            assert!(s.sounds[0].is_none());
        });
        assert!(moved, "IdleBuzz moves it");
        assert!(pos[0].abs() < 4 * ONE && pos[1].abs() < 4 * ONE, "it roams near its start ({pos:?})");
        assert!(f.tile_detector() && f.fly_loop());
        assert_eq!(f.block().state(0), f.family().states[0]);
    }

    #[test]
    fn seeing_the_hero_startles_it_then_it_winds_up_and_lunges() {
        let mut f = fsm();
        let mut pos = [0, 0];
        let hero = [6 * ONE, 0];
        let (mut startle, mut call, mut prepare, mut charge, mut antic, mut attack) = (None, false, 0, false, None, None);
        run(&mut f, &mut pos, hero, true, 400, |t, f, s| {
            if s.play == Some(Clip::Startle) && startle.is_none() {
                startle = Some(t);
            }
            for snd in s.sounds.iter().flatten() {
                call |= *snd == Sound::Call;
                prepare += (*snd == Sound::Prepare) as u32;
                charge |= *snd == Sound::Charge;
            }
            if s.play == Some(Clip::AttackAntic) && antic.is_none() {
                antic = Some(t);
                assert!(!f.tile_detector() && !f.fly_loop(), "Attack Antic drops TileDetector and stops the loop");
            }
            if s.play == Some(Clip::Attack) && attack.is_none() {
                attack = Some(t);
                assert_eq!(f.recoil_speed(), 0, "Check Dir zeroes the recoil");
                assert_eq!(f.facing(), 1, "the hero is on its right: Lunge R");
                let v = f.velocity();
                assert!(v[0] > 15 * ONE, "18 units/s at the hero ({v:?})");
            }
        });
        assert_eq!(startle, Some(0), "Idle's ALERT on the first tick");
        assert!(call && prepare >= 2 && charge, "{call} {prepare} {charge}");
        let (a, b) = (antic.expect("antic"), attack.expect("attack"));
        assert!(b > a + 30, "the 0.6 s wind-up comes first ({a} {b})");
    }

    #[test]
    fn a_lunge_into_terrain_pulls_out_and_recovers() {
        let mut f = fsm();
        let mut pos = [0, 0];
        let hero = [6 * ONE, 0];
        let mut lunging = false;
        for _ in 0..400 {
            let s = f.tick(senses(pos, hero, true, false), true);
            if s.play == Some(Clip::Attack) {
                lunging = true;
                break;
            }
        }
        assert!(lunging);
        f.tick(senses(pos, hero, true, false), true);
        let v = f.velocity();
        let s = f.tick(senses(pos, hero, true, true), true);
        assert!(s.sounds.contains(&Some(Sound::WallHit)), "{s:?}");
        assert_eq!(s.play, Some(Clip::DeathAir));
        assert_eq!(f.recoil_speed(), crate::mosquito::RECOIL_SPEED);
        let w = f.velocity();
        assert!(w[0] < 0 && w[0].abs() < v[0].abs(), "it rebounds at -0.3 ({v:?} -> {w:?})");
        // Recover (0.5 s) plays Idle and the fly loop again, upright; then the chase goes on.
        let mut back = None;
        for _ in 0..120 {
            let s = f.tick(senses(pos, hero, true, false), true);
            if s.play == Some(Clip::Idle) && back.is_none() {
                back = Some((f.fly_loop(), f.rotation(), f.block().state(0)));
            }
        }
        let recover = f.family().states[S_RECOVER];
        assert_eq!(back, Some((true, [ONE, 0], recover)));
    }

    #[test]
    fn killed_it_stops() {
        let mut f = fsm();
        f.die();
        let s = f.tick(senses([0, 0], [ONE, 0], true, false), true);
        assert_eq!(s, Step::default());
        assert_eq!(f.velocity(), [0, 0]);
    }
}
