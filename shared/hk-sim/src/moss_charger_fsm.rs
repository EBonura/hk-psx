//! The Moss Charger on the HKFSM03 kernel: each placement's original `Mossy Control` tree (host/critter_families.json row
//! `moss_charger`) as an alternative to the hand-written controller (moss_charger.rs) that a dev build selects by the row's
//! cooked switch.
//!
//! The caller is the controller's: it owns the body (moved by the velocity the tree leaves, with the gravity scale it set),
//! the `Attack Range` box, hits, corpse and Geo. The adapter answers in the controller's vocabulary (`moss_charger::Step`, the
//! velocity, facing, clip, gravity, renderer, invincibility and frame box), so the two are interchangeable there.
//!
//! What the tree is given: its and the hero's positions, whether the hero overlaps `Attack Range` (CheckAlertRange) and the
//! box's size (BoundsBoxCollider, `X Min`/`X Max`), the body's velocity after the caller's move, a floor contact for
//! `In Air`'s CheckCollisionSide, the room's terrain for its RayCast2d (`Charge`, `Run L`/`Run R`) and `Dig Check`'s
//! RayCast2dV2, and the attack's cardinal with `BLOCKED HIT` (`Burst`'s GetAttackDirection). `Disappear` and `Escape` raise
//! their trigger frame (`moss_charger::DISAPPEAR_TRIGGER_TICKS`, `ESCAPE_TRIGGER_TICKS`) for Tk2dPlayAnimationWithEvents.
//!
//! What it gives back: SetPosition as a teleport, the velocity, the facing (the x scale's sign: the art faces right), the
//! clip by its slot in the row, SetGravity2dScale, SetMeshRenderer, SetInvincible, and the sounds (`Emerge`'s and `Burst`'s
//! one-shots, `Submerge`'s stop and one-shot, `On Ground?`'s stop, `Dig`'s AudioPlayRandom, and the AudioSource loop
//! SetAudioClip and AudioPlay start in `Charge` and `Direction`). The frame box is tk2d's for the clip and frame showing
//! (`moss_charger::clip_box`) while the renderer is on.
//!
//! What this tier does not carry: the grass particles, `Line Loop`'s sparks (CreateObject), `Fly *`'s pooled grass
//! (SpawnObjectFromGlobalPool), the camera shakes, `Dig Start`'s SetFsmBool on the HealthManager's FSM and its CANCEL
//! RECOIL, and the `Soft Terrain` layer the run rays also probe (terrain only on this tier).
use crate::critter_family::{fixed_steps, CritterFamily};
use crate::fsm3::{
    Block, Env, Tree, HEALTH_INVINCIBLE, HEALTH_INVINCIBLE_ON, PH_COLLISION_ENTER, PH_COLLISION_STAY, PH_FIXED, PH_UPDATE,
    SOUND_CLIP, SOUND_ONE_SHOT, SOUND_RANDOM, SW_AUDIO_STOP, SW_MESH, SW_MESH_ON, UNWRITTEN,
};
use crate::moss_charger::{clip_box, Clip, Sound, Step, DISAPPEAR_TRIGGER_TICKS, ESCAPE_TRIGGER_TICKS};
use hk_format::fsm3::Bank;

include!("../../../data/moss_charger_fsm3.rs");

const MOSS_CHARGER: u8 = 0;
/// `clips` of the row, in `Clip`'s order.
const CLIPS: [Clip; 7] = [Clip::Appear, Clip::Charge, Clip::Disappear, Clip::Stun, Clip::GetUp, Clip::TurnRun, Clip::Escape];
/// `events` of the row: TAKE DAMAGE, BLOCKED HIT.
const E_BLOCKED_HIT: usize = 1;
/// The tree's one FSM.
const MOSSY_CONTROL: u8 = 0;
/// CheckCollisionSide's down bit.
const CONTACT_DOWN: u8 = 4;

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
    FAMILIES[MOSS_CHARGER as usize].interpreter
}

/// Whether the placement (`scene`, `source`) has a tree in the `moss_charger` table, and whether its tree drives it.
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
    /// The hero's body overlaps the `Attack Range` box.
    pub in_range: bool,
    /// The body stands on a floor after the last move.
    pub floor: bool,
    /// The room's terrain edges (Q16.16 segments) the rays cast against.
    pub terrain: &'a [[i32; 4]],
}

/// One Moss Charger's tree.
#[derive(Clone, Copy)]
pub struct MossChargerFsm {
    mem: [u32; RUNTIME_MOSS_CHARGER.div_ceil(4)],
    /// `Attack Range`'s world size (BoundsBoxCollider).
    bounds: [i32; 2],
    vel: [i32; 2],
    scale_x: i32,
    scale_y: i32,
    anim_left: u16,
    /// Ticks since the clip showing started (its frame), and the clip.
    clip_ticks: u16,
    clip: Clip,
    /// SetGravity2dScale's last value (Q16).
    gravity: i32,
    shown: bool,
    invincible: bool,
    /// The AudioSource loop: off, `Charge`'s, or the run's (`Direction`).
    looping: Option<Clip>,
    floor: bool,
    fixed: u8,
    graph: u8,
    dead: bool,
}

impl MossChargerFsm {
    /// The placement's own tree, not started: the first tick enters `Init Pause`. `range` is the `Attack Range` box's world
    /// size; `scale_y` is the sprite's (`ActorController::MossCharger::scale_y`).
    #[inline(never)]
    pub fn new(scene: usize, source: u32, range: [i32; 2], scale_y: i32, seed: u32) -> Option<Self> {
        let graph = GRAPHS.iter().position(|(f, s, id, _, _)| *f == MOSS_CHARGER && *s as usize == scene && *id == source)? as u8;
        let mut me = Self {
            mem: [0; RUNTIME_MOSS_CHARGER.div_ceil(4)],
            bounds: range,
            vel: [0; 2],
            scale_x: crate::ONE,
            scale_y,
            anim_left: 0xffff,
            clip_ticks: 0,
            clip: Clip::Appear,
            gravity: 0,
            shown: false,
            // HealthManager.invincible is set on the prefab.
            invincible: true,
            looping: None,
            floor: false,
            fixed: 0,
            graph,
            dead: false,
        };
        let mut env = Env::new();
        // SAFETY: `mem` is the bank's runtime size, 4-aligned.
        unsafe { Tree::init(bank(graph), me.mem.as_mut_ptr().cast(), &mut env, seed) };
        Some(me)
    }
    fn family(&self) -> &'static CritterFamily {
        &FAMILIES[MOSS_CHARGER as usize]
    }
    fn block(&mut self) -> Block<'static> {
        // SAFETY: laid out for this bank by `new`.
        unsafe { Block::new(bank(self.graph), self.mem.as_mut_ptr().cast()) }
    }
    #[inline(always)]
    pub fn dead(&self) -> bool {
        self.dead
    }
    #[inline(never)]
    pub fn die(&mut self) {
        self.dead = true;
        self.vel = [0; 2];
        self.shown = false;
        self.looping = None;
        let block = self.block();
        for f in 0..bank(self.graph).fsm_count() {
            block.kill(f);
        }
    }
    #[inline(always)]
    pub fn clip(&self) -> Clip {
        self.clip
    }
    /// Ticks since the clip showing started (Tk2dPlayFrame starts it part-way).
    #[inline(always)]
    pub fn clip_ticks(&self) -> u16 {
        self.clip_ticks
    }
    /// +1 facing right (scale +1, the art's side).
    #[inline(always)]
    pub fn dir(&self) -> i32 {
        if self.scale_x < 0 {
            -1
        } else {
            1
        }
    }
    #[inline(always)]
    pub fn velocity(&self) -> [i32; 2] {
        self.vel
    }
    /// SetGravity2dScale's last value, Q16.
    #[inline(always)]
    pub fn gravity_scale(&self) -> i32 {
        self.gravity
    }
    #[inline(always)]
    pub fn visible(&self) -> bool {
        self.shown && !self.dead
    }
    #[inline(always)]
    pub fn invincible(&self) -> bool {
        self.invincible
    }
    /// The AudioSource's loop: `Clip::Charge` while charging, `Clip::TurnRun` while running, else None.
    #[inline(always)]
    pub fn looping(&self) -> Option<Clip> {
        self.looping
    }
    /// The box tk2d builds for the frame showing, relative to the body, or none while hidden.
    #[inline(never)]
    pub fn collider(&self) -> Option<[i32; 4]> {
        if !self.visible() {
            return None;
        }
        clip_box(self.clip, self.clip_ticks, self.dir(), self.scale_y)
    }
    /// Where the body ended up after the caller moved it, and its velocity (zero along a blocked axis).
    #[inline(always)]
    pub fn moved_to(&mut self, velocity: [i32; 2], floor: bool) {
        self.vel = velocity;
        self.floor = floor;
    }

    fn env(&self, senses: &Senses<'_>) -> Env {
        let family = self.family();
        let mut env = Env::new();
        env.set_points(points(self.graph));
        env.pos = [senses.position[0], senses.position[1], 0];
        env.hero = [senses.hero[0], senses.hero[1], 0];
        env.vel = self.vel;
        env.scale_x = self.scale_x;
        env.anim_left = self.anim_left;
        env.clips = family.env_clips;
        env.terrain = senses.terrain.as_ptr();
        env.terrain_count = senses.terrain.len().min(u16::MAX as usize) as u16;
        env.in_alert_range = senses.in_range;
        env.bounds = self.bounds;
        env
    }

    /// `BLOCKED HIT` (a nail hit while invincible and bodied), `cardinal` the attack's direction (0 right, 1 up, 2 left,
    /// 3 down): `Line Loop` runs to `Burst`, which flings it by the cardinal.
    #[inline(never)]
    pub fn blocked_hit(&mut self, cardinal: u8, senses: Senses<'_>) -> Step {
        let ev = self.family().events[E_BLOCKED_HIT];
        if self.dead || ev == 0xff || !self.invincible || self.collider().is_none() {
            return Step::default();
        }
        let mut env = self.env(&senses);
        env.attack_direction = (cardinal & 3) as i32;
        {
            // SAFETY: laid out for this bank by `new`.
            let mut tree = unsafe { Tree::attach(bank(self.graph), self.mem.as_mut_ptr().cast(), &mut env) };
            tree.event(MOSSY_CONTROL, ev);
        }
        let mut step = self.answer(&env, &senses);
        if step.sound == Some(Sound::Emerge) {
            step.sound = Some(Sound::Burst);
        }
        step
    }

    /// One 60 Hz tick.
    #[inline(never)]
    pub fn tick(&mut self, senses: Senses<'_>) -> Step {
        if self.dead {
            return Step::default();
        }
        if self.anim_left != 0 && self.anim_left != 0xffff {
            self.anim_left -= 1;
        }
        self.clip_ticks = self.clip_ticks.saturating_add(1);
        let mut env = self.env(&senses);
        let trigger = match self.clip {
            Clip::Disappear => DISAPPEAR_TRIGGER_TICKS,
            Clip::Escape => ESCAPE_TRIGGER_TICKS,
            _ => 0,
        };
        env.trigger_frame = trigger != 0 && self.clip_ticks == trigger;
        let landed = senses.floor && !self.floor;
        self.floor = senses.floor;
        {
            // SAFETY: laid out for this bank by `new`.
            let mut tree = unsafe { Tree::attach(bank(self.graph), self.mem.as_mut_ptr().cast(), &mut env) };
            // The last move's floor reaches OnCollisionEnter2D/Stay2D first, then the frame's fixed steps and its update.
            if senses.floor {
                tree.env.contacts = CONTACT_DOWN;
                if landed {
                    tree.step(PH_COLLISION_ENTER);
                }
                tree.step(PH_COLLISION_STAY);
                tree.env.contacts = 0;
            }
            for _ in 0..fixed_steps(&mut self.fixed) {
                tree.step(PH_FIXED);
            }
            tree.step(PH_UPDATE);
        }
        self.answer(&env, &senses)
    }

    /// The step's writes in the controller's vocabulary.
    fn answer(&mut self, env: &Env, senses: &Senses<'_>) -> Step {
        let mut step = Step::default();
        let family = self.family();
        self.vel = env.vel;
        self.scale_x = env.scale_x;
        self.anim_left = env.anim_left;
        if env.gravity != UNWRITTEN {
            self.gravity = env.gravity;
        }
        if env.health & HEALTH_INVINCIBLE != 0 {
            self.invincible = env.health & HEALTH_INVINCIBLE_ON != 0;
        }
        if env.switches & SW_MESH != 0 {
            self.shown = env.switches & SW_MESH_ON != 0;
        }
        if let Some(&(id, at)) = env.plays[..env.play_count as usize].last() {
            if let Some(slot) = family.clips.iter().position(|c| *c == id).filter(|s| *s < CLIPS.len()) {
                self.clip = CLIPS[slot];
                self.clip_ticks = at;
                step.play = Some(self.clip);
            }
        }
        // `Submerge` stops the loop and plays its one-shot; `On Ground?` only stops it; `Emerge` (and `Burst`, which
        // `blocked_hit` names) plays a one-shot; SetAudioClip then AudioPlay starts the loop of `Charge` or `Direction`.
        let stop = env.switches & SW_AUDIO_STOP != 0;
        let one_shot = env.sound & SOUND_ONE_SHOT != 0 && env.sound & SOUND_CLIP == 0;
        if stop {
            self.looping = None;
            step.sound = Some(if one_shot { Sound::Submerge } else { Sound::LoopOff });
        } else if env.sound & SOUND_CLIP != 0 {
            self.looping = Some(if self.clip == Clip::Charge { Clip::Charge } else { Clip::TurnRun });
            step.sound = Some(Sound::LoopOn);
        } else if one_shot {
            step.sound = Some(Sound::Emerge);
        } else if env.sound & SOUND_RANDOM != 0 {
            step.sound = Some(Sound::Dig);
        }
        let moved = [env.pos[0], env.pos[1]];
        if moved != senses.position {
            step.teleport = Some(moved);
        }
        step
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use crate::ONE;

    /// The 28-wide box at scale 1.175, as moss_charger.rs's tests.
    const RANGE: [i32; 2] = [2_157_773, 4 * ONE];
    const START: [i32; 2] = [100 * ONE, 10 * ONE];
    /// A floor at the tuft's feet from x 60 to 140 (the charge ray reads ground 6.5 ahead, 3 down).
    const FLOOR: [[i32; 4]; 1] = [[60 * ONE, 9 * ONE, 140 * ONE, 9 * ONE]];

    fn fsm() -> MossChargerFsm {
        let (_, scene, id, _, _) = GRAPHS[0];
        MossChargerFsm::new(scene as usize, id, RANGE, ONE, 7).expect("tree")
    }
    struct World {
        pos: [i32; 2],
        floor_y: i32,
    }
    impl World {
        fn senses<'a>(&self, hero: [i32; 2], in_range: bool, floor: bool, terrain: &'a [[i32; 4]]) -> Senses<'a> {
            Senses { position: self.pos, hero, in_range, floor, terrain }
        }
        /// Teleport, then move by the velocity with the tree's gravity, landing on the floor.
        fn step(&mut self, f: &mut MossChargerFsm, s: &Step) -> bool {
            if let Some(p) = s.teleport {
                self.pos = p;
            }
            let mut v = f.velocity();
            v[1] -= f.gravity_scale() * 60 / 60;
            self.pos[0] += v[0] / 60;
            self.pos[1] += v[1] / 60;
            let floor = f.gravity_scale() != 0 && self.pos[1] <= self.floor_y;
            if floor {
                self.pos[1] = self.floor_y;
                v[1] = 0;
            }
            f.moved_to(v, floor);
            floor
        }
    }

    #[test]
    fn hidden_until_the_hero_is_in_range_then_it_comes_up_beside_him_and_charges() {
        let mut f = fsm();
        let mut w = World { pos: START, floor_y: 10 * ONE };
        let hero = [START[0] - 3 * ONE, START[1]];
        let mut floor = false;
        let (mut appear, mut charge) = (None, None);
        for t in 0..200u32 {
            let s = f.tick(w.senses(hero, t >= 60, floor, &FLOOR));
            if t < 60 {
                assert!(!f.visible() && f.collider().is_none() && f.invincible(), "tick {t}");
            }
            if s.play == Some(Clip::Appear) && appear.is_none() {
                appear = Some(t);
                let at = s.teleport.expect("Emerge's SetPosition");
                assert_eq!(at[1], START[1]);
                assert_eq!((at[0] - hero[0]).abs(), 14 * ONE, "fourteen units to a side of the hero");
                assert_eq!(s.sound, Some(Sound::Emerge));
                assert!(f.visible());
                assert_eq!(f.velocity()[0], f.dir() * 15 * ONE / 4, "Emerge Speed");
            }
            if s.play == Some(Clip::Charge) && charge.is_none() {
                charge = Some(t);
                assert_eq!(f.velocity()[0], f.dir() * 15 * ONE);
                assert_eq!(s.sound, Some(Sound::LoopOn));
                assert_eq!(f.looping(), Some(Clip::Charge));
            }
            floor = w.step(&mut f, &s);
        }
        let (a, c) = (appear.expect("emerge"), charge.expect("charge"));
        assert!((90..=121).contains(&a), "Emerge Pause 0.5 to 1 s after the hero came in ({a})");
        assert_eq!(c - a, 30, "Appear to completion");
    }

    #[test]
    fn a_charge_off_the_end_of_the_ground_sinks_it_back_into_its_tuft() {
        let mut f = fsm();
        let mut w = World { pos: START, floor_y: 10 * ONE };
        let hero = [START[0] - 3 * ONE, START[1]];
        let (mut submerge, mut hidden_again) = (None, None);
        let mut floor = false;
        for t in 0..600u32 {
            let s = f.tick(w.senses(hero, t >= 60 && t < 200, floor, &FLOOR));
            if s.sound == Some(Sound::Submerge) && submerge.is_none() {
                submerge = Some(t);
                assert_eq!(f.clip(), Clip::Disappear);
            }
            if submerge.is_some() && hidden_again.is_none() && !f.visible() {
                hidden_again = Some(t);
                assert_eq!(s.teleport, Some(START), "Submerge CD puts it back at the tuft");
            }
            floor = w.step(&mut f, &s);
        }
        let (s, h) = (submerge.expect("submerge"), hidden_again.expect("hidden"));
        assert_eq!(h - s, 60, "Disappear to completion");
        assert!(f.invincible());
    }

    #[test]
    fn a_blocked_hit_flings_it_out_and_it_lands_gets_up_runs_and_digs_back_in() {
        let mut f = fsm();
        let mut w = World { pos: START, floor_y: 10 * ONE };
        let hero = [START[0] - 3 * ONE, START[1]];
        let mut floor = false;
        let mut t = 0;
        while f.clip() != Clip::Charge || !f.visible() {
            let s = f.tick(w.senses(hero, true, floor, &FLOOR));
            floor = w.step(&mut f, &s);
            t += 1;
            assert!(t < 300, "it charges");
        }
        let s = f.blocked_hit(1, w.senses(hero, true, floor, &FLOOR));
        assert_eq!(s.play, Some(Clip::Stun));
        assert_eq!(s.sound, Some(Sound::Burst));
        let v = f.velocity();
        assert!(v[0].abs() <= 1 && v[1] == 20 * ONE, "FlyUp: 90 degrees at 20 ({v:?})");
        assert_eq!(f.gravity_scale(), 3 * ONE / 2);
        let (mut got_up, mut run, mut escape, mut hidden) = (false, false, false, false);
        let mut vulnerable = false;
        for _ in 0..600 {
            let s = f.tick(w.senses(hero, true, floor, &FLOOR));
            vulnerable |= !f.invincible();
            got_up |= s.play == Some(Clip::GetUp);
            if s.play == Some(Clip::TurnRun) {
                run = true;
                assert_eq!(f.dir(), 1, "it runs away from the hero on its left");
            }
            escape |= s.play == Some(Clip::Escape);
            if escape && !f.visible() {
                hidden = true;
                break;
            }
            floor = w.step(&mut f, &s);
        }
        assert!(vulnerable && got_up && run && escape && hidden);
        assert!(f.invincible(), "Submerge CD");
    }

    #[test]
    fn killed_it_stops() {
        let mut f = fsm();
        f.die();
        let w = World { pos: START, floor_y: 10 * ONE };
        assert_eq!(f.tick(w.senses([0, 0], true, false, &FLOOR)), Step::default());
        assert!(f.collider().is_none());
    }
}
