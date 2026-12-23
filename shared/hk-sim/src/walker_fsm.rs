//! The Walker families (host/walker_families.json: the Zombie Runner, Barger and Hornhead's `Zombie Swipe`, the Zombie Leaper's
//! `Zombie Leap`) on the HKFSM03 kernel: each placement's original tree with the shared Walker (walker.rs), as an alternative
//! to the hand-written controller (runner.rs) that a dev build selects by the family's cooked switch (`WalkerFamily::interpreter`).
//!
//! The caller is the Runner's: it owns the body, the terrain queries, health, recoil and the corpse, and it reads the
//! same `runner::Actions` back (clip plays, velocity writes, the walk loop's play and stop, the chase sound, the charge
//! dust). What it gives more is the Walker's two Sweep probes for the facing it does not have (`Probes`): an action can
//! turn the Walker between the queries and its next check.
//!
//! Order within a tick, as the controller's: the Walker's `Update`, then the tree's (`Start` first on the first tick). A
//! clip finishes when the caller says so (`Senses::completed` names the clip last played), which is what the Walker's
//! turn and the tree's `Tk2dWatchAnimationEvents` wait for; the clip in the Anticipate slot comes to its trigger frame
//! `trigger_ticks` after it starts (the Leaper's launch cue). Bottom contact (`Senses::grounded`) is the tree's
//! CheckCollisionSide input; its collision phases are stepped only in the family's `collide_state`, where the listeners
//! are. `TURN LEFT` / `TURN RIGHT` (the Walker's own event to its GameObject) is handed to the tree after its pass when the
//! tree has the event; neither tree has. An event the family's tree does not have (the Leaper takes neither TOOK DAMAGE
//! nor RECOIL HORIZONTAL) does nothing.
//!
//! Not presented yet: the chase sound's own pitch and clip pick (the caller draws them, as for the controller).
use crate::fsm3::{
    Block, Env, Kid, Tree, KID_ON, DIRTY_VEL_X, DIRTY_VEL_Y, FX_PARTICLES_PLAY, FX_PARTICLES_STOP, PH_COLLISION_ENTER,
    PH_COLLISION_STAY, PH_UPDATE, SOUND_LOOP, SOUND_LOOP_ON, SOUND_RANDOM,
};
use crate::runner::{Action, Actions, Animation, Clip, Senses};
use crate::walker::{
    Walker, WalkerParams, CLIP_IDLE, CLIP_TURN, CLIP_WALK, WS_CAMERA_NEAR, WS_FLOOR_LEFT, WS_FLOOR_RIGHT,
    WS_WALL_LEFT, WS_WALL_RIGHT,
};
use hk_format::fsm3::Bank;

/// What the cooker (host/hk-fsm `cook_walker_families`) knows of one family.
pub struct WalkerFamily {
    pub name: &'static str,
    /// The tree drives the family's placements in a dev build.
    pub interpreter: bool,
    /// Tree events (255: the tree has none).
    pub ev_took_damage: u8,
    pub ev_recoil_horizontal: u8,
    pub ev_turn_left: u8,
    pub ev_turn_right: u8,
    /// The cooked string ids of the clips in the Runner's Idle, Anticipate, Lunge and Cooldown slots (u32::MAX: unused).
    pub clips: [u32; 4],
    /// The state whose CheckCollisionSide actions listen (255: none).
    pub collide_state: u8,
    /// HealthManager's ZERO HP (255: the tree has none), which the tree takes as the object dies.
    pub ev_zero_hp: u8,
    /// The child whose hit box is the attack (the Shaker's `Gas Hit Box`; 255: none), and the states that wind it up or hold
    /// it out (255: none).
    pub gas: u8,
    pub threat: [u8; 2],
}

/// The children of an actor a Walker family's tree may name (`Env::kids`); the cook's sets are checked against it.
pub const KIDS: usize = 6;
include!("../../../data/walker_fsm3.rs");

/// The Walker's Sweep probes for each facing, left then right.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Probes {
    pub wall: [bool; 2],
    pub floor_ahead: [bool; 2],
}

/// The children placement `graph`'s tree names (`Env::points`), and which are active as authored.
fn points(graph: u8) -> (&'static [(u8, [i32; 2])], u32) {
    let set = GRAPH_POINTS[graph as usize] as usize;
    (POINT_SETS[set], POINTS_ON[set])
}

fn bank(graph: u8) -> Bank<'static> {
    let (_, _, _, start, len) = GRAPHS[graph as usize];
    // SAFETY: the cooker parses every bank it emits and the module transport verifies its hash.
    unsafe { Bank::from_verified(&BANK[start as usize..start as usize + len as usize]) }
}

/// The family of the placement (`scene`, `source`), if it is one of a Walker family's, and whether its tree drives it.
#[inline(never)]
pub fn family_of(scene: usize, source: u32) -> Option<(u8, bool)> {
    let row = GRAPHS.iter().find(|(_, s, id, _, _)| *s as usize == scene && *id == source)?;
    Some((row.0, FAMILIES[row.0 as usize].interpreter))
}

/// The Walker of a Walker family's placement from the controller's parameters (`runner::Params`, cooked by host/runner.py): its
/// speeds and the two wait ranges (as the controller rounds them to ticks); every other field is the one host/runner.py
/// requires of each placement (rightScale -1, turnPause 1 s, turnAfterIdlePercentage 0, pauses on, no wait for the hero's x,
/// no ambush, turns and holes not ignored, the detector, the alert range and the audio source set). `start_inactive`: the
/// one Walker the cook pins as startInactive (Crossroads Temple).
pub fn runner_walker(p: &crate::runner::Params, start_inactive: bool) -> WalkerParams {
    use crate::walker::{HAS_ALERT_RANGE, HAS_AUDIO, HAS_LINE_OF_SIGHT, PAUSES, START_INACTIVE};
    let one = crate::ONE;
    let [wh, wl] = p.walking_wait;
    let [ph, pl] = p.paused_wait;
    WalkerParams {
        walk_speed: [-p.walk_speed, p.walk_speed],
        pause_time: [i32::from(pl) * one, i32::from(ph) * one],
        pause_wait: [i32::from(wl) * one, i32::from(wh) * one],
        turn_pause: 60 * one,
        wait_hero_x: 0,
        right_scale: -one,
        turn_after_idle_percentage: 0,
        flags: PAUSES | HAS_LINE_OF_SIGHT | HAS_ALERT_RANGE | HAS_AUDIO | if start_inactive { START_INACTIVE } else { 0 },
        // Clip completion is the caller's (`Senses::completed`), so every clip reads as playing until it says otherwise.
        clip_ticks: [0xffff; 3],
    }
}

/// The ticks from the start of the Anticipate slot's clip to its trigger frame (0: no trigger), from the controller's
/// parameters: the Leaper's `trigger_ticks`.
pub fn trigger_ticks(p: &crate::runner::Params) -> u16 {
    match p.attack {
        crate::runner::Attack::Leap { trigger_ticks, .. } => trigger_ticks,
        _ => 0,
    }
}

/// One placement's tree and Walker.
#[derive(Clone, Copy)]
pub struct WalkerFsm {
    mem: [u32; RUNTIME_BYTES.div_ceil(4)],
    walker: Walker,
    /// The transform's x scale (Q16.16): the facing is its sign times `rightScale`'s.
    scale_x: i32,
    animation: Option<Animation>,
    serial: u32,
    /// Ticks since the clip last played started, and when its trigger frame comes (0: none).
    since_play: u16,
    trigger_ticks: u16,
    graph: u8,
    family: u8,
    started: bool,
    dead: bool,
    grounded: bool,
    /// The children the tree names, as its actions left them (`Env::kids`).
    kids: [Kid; KIDS],
    /// The attack's hit box child (`WalkerFamily::gas`) as an index into `kids` (255: none), the ticks it has been on, and
    /// whether the tree is in a state that winds it up or holds it out (or it is on).
    gas: u8,
    gas_age: u16,
    threat: bool,
}

/// What a pass does to the tree.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Run {
    Tick,
    Event(u8),
}

impl WalkerFsm {
    /// The placement's own tree (`scene`, `source`: the placement's cooked identity), facing `facing` as authored.
    #[inline(never)]
    pub fn new(scene: usize, source: u32, params: WalkerParams, facing: i8, trigger_ticks: u16, seed: u32) -> Option<Self> {
        let graph = GRAPHS.iter().position(|(_, s, id, _, _)| *s as usize == scene && *id == source)? as u8;
        let (set, on) = points(graph);
        let gas_handle = FAMILIES[GRAPHS[graph as usize].0 as usize].gas;
        let gas = set.iter().position(|p| p.0 == gas_handle).map_or(0xff, |i| i as u8);
        let mut me = Self {
            mem: [0; RUNTIME_BYTES.div_ceil(4)],
            walker: Walker::new(params, seed ^ 0x5741_4c4b),
            scale_x: facing as i32 * params.right_scale,
            animation: None,
            serial: 0,
            since_play: 0,
            trigger_ticks,
            graph,
            family: GRAPHS[graph as usize].0,
            started: false,
            dead: false,
            grounded: true,
            kids: core::array::from_fn(|i| Kid::new(on & (1 << i) != 0)),
            gas,
            gas_age: 0,
            threat: false,
        };
        let mut env = Env::new();
        me.give_kids(&mut env);
        // SAFETY: `mem` is the bank's runtime size, 4-aligned.
        unsafe { Tree::init(bank(graph), me.mem.as_mut_ptr().cast(), &mut env, seed) };
        Some(me)
    }

    fn family(&self) -> &'static WalkerFamily {
        &FAMILIES[self.family as usize]
    }

    /// +1 right, -1 left: the transform's scale against `rightScale`, which is how the sprite is drawn. Inlined: resident
    /// callers read it without entering the module.
    #[inline(always)]
    pub fn facing(&self) -> i32 {
        if (self.scale_x > 0) == (self.walker.params.right_scale > 0) {
            1
        } else {
            -1
        }
    }
    #[inline(always)]
    pub fn animation(&self) -> Option<Animation> {
        self.animation
    }
    #[inline(always)]
    pub fn walker(&self) -> &Walker {
        &self.walker
    }
    /// The attack's hit box while it is on: the ticks it has been on (0 on its first) and its scale (Q16.16). Inlined:
    /// resident callers read it without entering the module.
    #[inline(always)]
    pub fn gas(&self) -> Option<(u16, i32)> {
        let k = self.kids.get(self.gas as usize)?;
        (k.flags & KID_ON != 0).then_some((self.gas_age, k.scale[0]))
    }
    /// The tree winds its attack up or holds it out (`WalkerFamily::threat`, or the hit box is on).
    #[inline(always)]
    pub fn gas_threat(&self) -> bool {
        self.threat
    }
    /// The tree's children for a pass: where they stand and what became of them (none past `KIDS`: the cook keeps every
    /// set within it).
    fn give_kids(&mut self, env: &mut Env) {
        let (set, _) = points(self.graph);
        env.set_points(set);
        if set.len() <= KIDS {
            env.kids = self.kids.as_mut_ptr();
        }
    }
    /// The state the tree is in.
    pub fn state(&mut self) -> u8 {
        // SAFETY: laid out for this bank by `new`.
        unsafe { Block::new(bank(self.graph), self.mem.as_mut_ptr().cast()) }.state(0)
    }

    /// One 60 Hz tick: the Walker's Update, then the tree's.
    #[inline(never)]
    pub fn step(&mut self, senses: Senses, probes: Probes) -> Actions {
        self.run(senses, probes, Run::Tick)
    }
    /// HealthManager's TOOK DAMAGE for an accepted hit that did not kill.
    #[inline(never)]
    pub fn took_damage(&mut self, senses: Senses, probes: Probes) -> Actions {
        self.run(senses, probes, Run::Event(self.family().ev_took_damage))
    }
    /// Recoil's global RECOIL HORIZONTAL, after TOOK DAMAGE.
    #[inline(never)]
    pub fn horizontal_recoil(&mut self, senses: Senses, probes: Probes) -> Actions {
        self.run(senses, probes, Run::Event(self.family().ev_recoil_horizontal))
    }
    /// The object is destroyed: the tree takes ZERO HP (its `Death`: the Shaker destroys its gas hit box), then the tree and
    /// the Walker stop for good.
    #[inline(never)]
    pub fn die(&mut self) {
        if self.dead {
            return;
        }
        let ev = self.family().ev_zero_hp;
        if ev != 0xff {
            let mut env = Env::new();
            env.scale_x = self.scale_x;
            self.give_kids(&mut env);
            env.walker = &mut self.walker;
            // SAFETY: laid out for this bank by `new`.
            let mut tree = unsafe { Tree::attach(bank(self.graph), self.mem.as_mut_ptr().cast(), &mut env) };
            tree.event(0, ev);
        }
        self.threat = false;
        self.dead = true;
        // SAFETY: as in `state`.
        unsafe { Block::new(bank(self.graph), self.mem.as_mut_ptr().cast()) }.kill(0);
    }

    #[inline(never)]
    fn run(&mut self, senses: Senses, probes: Probes, what: Run) -> Actions {
        if self.dead || what == Run::Event(0xff) {
            return Actions::new();
        }
        let family = self.family();
        let mut env = Env::new();
        env.pos = [senses.actor_x, 0, 0];
        env.hero = [senses.hero_x, 0, 0];
        env.can_see_hero = senses.can_see_hero;
        env.in_alert_range = senses.in_alert_range;
        env.scale_x = self.scale_x;
        env.anim_left = if self.animation.is_some() && senses.completed == self.animation { 0 } else { 0xffff };
        // Up, right, down, left: the body's bottom contact.
        env.contacts = if senses.grounded { 4 } else { 0 };
        if what == Run::Tick {
            self.since_play = self.since_play.saturating_add(1);
            env.trigger_frame = self.trigger_ticks != 0
                && self.since_play == self.trigger_ticks
                && self.animation.is_some_and(|a| a.clip == Clip::Anticipate);
        }
        let bit = |on: bool, b: u8| if on { b } else { 0 };
        env.walker_senses = bit(probes.wall[0], WS_WALL_LEFT)
            | bit(probes.wall[1], WS_WALL_RIGHT)
            | bit(probes.floor_ahead[0], WS_FLOOR_LEFT)
            | bit(probes.floor_ahead[1], WS_FLOOR_RIGHT)
            | bit(senses.camera_in_start_range, WS_CAMERA_NEAR);
        let was_on = self.kids.get(self.gas as usize).is_some_and(|k| k.flags & KID_ON != 0);
        self.give_kids(&mut env);
        env.walker = &mut self.walker;
        if what == Run::Tick {
            if !self.started {
                self.started = true;
                self.walker.start(&mut env);
            }
            self.walker.update(&mut env);
        }
        {
            // SAFETY: laid out for this bank by `new`.
            let mut tree = unsafe { Tree::attach(bank(self.graph), self.mem.as_mut_ptr().cast(), &mut env) };
            match what {
                Run::Tick => {
                    tree.step(PH_UPDATE);
                    // The collision callbacks, where the tree listens for them: the contact's first tick, then every tick of it.
                    if senses.grounded && tree.state(0) == family.collide_state {
                        if !self.grounded {
                            tree.step(PH_COLLISION_ENTER);
                        }
                        tree.step(PH_COLLISION_STAY);
                    }
                }
                Run::Event(e) => tree.event(0, e),
            }
            // SAFETY: `env.walker` is this Walker; nothing else holds it during the call.
            let turn = unsafe { (*tree.env.walker).take_turn_event() };
            let ev = match turn {
                1 => family.ev_turn_right,
                -1 => family.ev_turn_left,
                _ => 0xff,
            };
            if ev != 0xff {
                tree.event(0, ev);
            }
        }
        if what == Run::Tick {
            self.grounded = senses.grounded;
        }
        env.walker = core::ptr::null_mut();
        let on = self.kids.get(self.gas as usize).is_some_and(|k| k.flags & KID_ON != 0);
        if what == Run::Tick {
            self.gas_age = if on && was_on { self.gas_age.saturating_add(1) } else { 0 };
        }
        let state = self.state();
        self.threat = on || (self.family().threat.contains(&state) && state != 0xff);
        self.harvest(&env)
    }

    fn clip_of(&self, id: u32) -> Option<Clip> {
        match id {
            CLIP_IDLE => return Some(Clip::Idle),
            CLIP_WALK => return Some(Clip::Walk),
            CLIP_TURN => return Some(Clip::Turn),
            _ => {}
        }
        let slot = self.family().clips.iter().position(|c| *c == id)?;
        Some([Clip::Idle, Clip::Anticipate, Clip::Lunge, Clip::Cooldown][slot])
    }

    /// What the Walker and the tree did, as the controller's commands.
    fn harvest(&mut self, env: &Env) -> Actions {
        let mut out = Actions::new();
        for &(id, _) in &env.plays[..env.play_count as usize] {
            if let Some(clip) = self.clip_of(id) {
                self.serial = self.serial.wrapping_add(1);
                let token = Animation { clip, serial: self.serial };
                self.animation = Some(token);
                self.since_play = 0;
                out.push(Action::Play(token));
            }
        }
        if env.dirty & (DIRTY_VEL_X | DIRTY_VEL_Y) != 0 {
            out.push(Action::Velocity {
                x: (env.dirty & DIRTY_VEL_X != 0).then_some(env.vel[0]),
                y: (env.dirty & DIRTY_VEL_Y != 0).then_some(env.vel[1]),
            });
        }
        if env.sound & SOUND_LOOP != 0 {
            out.push(if env.sound & SOUND_LOOP_ON != 0 { Action::AudioPlay } else { Action::AudioStop });
        }
        if env.sound & SOUND_RANDOM != 0 {
            out.push(Action::ChaseSound);
        }
        // The emitters a tree plays are the charge dust, except a gas attack's (its cloud is the hit box's own puff).
        let dust = self.gas == 0xff;
        if dust && env.fx & FX_PARTICLES_PLAY != 0 {
            out.push(Action::DustStart);
        }
        if dust && env.fx & FX_PARTICLES_STOP != 0 {
            out.push(Action::DustStop);
        }
        self.scale_x = env.scale_x;
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runner::{Params, Runner, Swipe};
    use crate::walker::{TURNING, WALKING};
    use crate::ONE;

    fn tree() -> WalkerFsm {
        let (_, scene, id, _, _) = *GRAPHS.iter().find(|g| FAMILIES[g.0 as usize].name == "zombie_swipe").expect("swipe");
        WalkerFsm::new(scene as usize, id, runner_walker(&Params::RUNNER, false), -1, 0, 1).expect("graph")
    }
    const OPEN: Probes = Probes { wall: [false; 2], floor_ahead: [true; 2] };
    fn near() -> Senses {
        Senses { camera_in_start_range: true, ..Senses::default() }
    }
    fn plays(a: &Actions) -> impl Iterator<Item = Clip> + '_ {
        a.iter().filter_map(|x| if let Action::Play(t) = x { Some(t.clip) } else { None })
    }

    fn shaker() -> WalkerFsm {
        let (_, scene, id, _, _) = *GRAPHS.iter().find(|g| FAMILIES[g.0 as usize].name == "shaker").expect("shaker");
        WalkerFsm::new(scene as usize, id, runner_walker(&Params::RUNNER, false), -1, 0, 1).expect("graph")
    }

    #[test]
    fn the_shaker_grows_its_own_gas_hit_box_and_puts_it_away() {
        // FindChild gives the tree its `Gas Hit Box`; Attack switches it on at 0.2 and iTweenScaleTo eases it to 1 over 0.4 s
        // (easeOutCirc); CD switches it off; ZERO HP's Death destroys it.
        let mut t = shaker();
        let sees = Senses { can_see_hero: true, in_alert_range: true, hero_x: 3 * ONE, ..near() };
        let mut ticks = 0;
        while t.gas().is_none() {
            t.step(sees, OPEN);
            ticks += 1;
            assert!(ticks < 200, "the gas never came");
            if t.gas().is_none() && ticks > 2 {
                assert!(t.gas_threat() || t.state() == 8 || t.state() == 1, "state {}", t.state());
            }
        }
        // `Attack Delay` (up to 0.75 s) then `Attack Antic`'s 0.75 s.
        assert!((45..=92).contains(&ticks), "{ticks}");
        let (age, first) = t.gas().expect("on");
        assert_eq!(age, 0);
        assert!((ONE / 5..ONE / 5 + ONE / 8).contains(&first), "{first}");
        let mut last = first;
        for _ in 0..30 {
            t.step(sees, OPEN);
            let (_, s) = t.gas().expect("still on in Attack");
            assert!(s >= last);
            last = s;
        }
        assert_eq!(last, ONE, "eased all the way to 1");
        assert!(t.gas_threat());
        // Attack's 0.8 s wait ends in CD, which puts it away.
        let mut off = 0;
        while t.gas().is_some() {
            t.step(sees, OPEN);
            off += 1;
            assert!(off < 30);
        }
        // Death destroys it: nothing brings it back.
        t.die();
        assert!(t.gas().is_none());
        assert_eq!(t.kids[t.gas as usize].flags, crate::fsm3::KID_GONE);
    }

    #[test]
    fn every_walker_point_set_fits_the_adapter() {
        assert!(POINT_SETS.iter().all(|s| s.len() <= KIDS));
    }

    #[test]
    fn the_first_tick_walks_off_the_way_it_faces_as_the_controller_does() {
        let mut t = tree();
        let a = t.step(near(), OPEN);
        let mut r = Runner::new();
        let b = r.step(near(), |_, [_, lo]| lo);
        assert!(plays(&a).eq(plays(&b)));
        assert_eq!(t.walker().state(), WALKING);
        assert_eq!(t.facing(), -1);
        assert!(a.iter().any(|x| x == Action::Velocity { x: Some(-(ONE + ONE / 2)), y: None }));
        assert!(a.iter().any(|x| x == Action::AudioPlay));
    }

    #[test]
    fn a_seen_hero_in_range_starts_the_swipe_facing_the_hero() {
        let mut t = tree();
        t.step(near(), OPEN);
        let seen = Senses { hero_x: 3 * ONE, actor_x: 0, can_see_hero: true, in_alert_range: true, ..near() };
        let a = t.step(seen, OPEN);
        // Walker first: the hero behind it turns the Walker; the tree then stops it (Left or Right?), faces right (Face
        // Right: scale -1, SetWalkerFacing right), and plays Anticipate with a chase sound and x, y zeroed.
        assert_eq!(plays(&a).last(), Some(Clip::Anticipate));
        assert!(a.iter().any(|x| x == Action::ChaseSound));
        assert!(a.iter().any(|x| x == Action::Velocity { x: Some(0), y: Some(0) }));
        assert_eq!(t.facing(), 1);
        assert_eq!(t.walker().facing(), 1);
        // The controller reaches the same clip and facing on the same tick.
        let mut r = Runner::new();
        r.step(near(), |_, [_, lo]| lo);
        let b = r.step(seen, |_, [_, lo]| lo);
        assert_eq!(plays(&b).last(), Some(Clip::Anticipate));
        assert_eq!(r.facing(), 1);
        assert_eq!(r.swipe(), Swipe::Anticipate);
    }

    #[test]
    fn the_swipe_runs_lunge_cooldown_idle_and_restarts_the_walker() {
        let mut t = tree();
        t.step(near(), OPEN);
        let seen = Senses { hero_x: -3 * ONE, actor_x: 0, can_see_hero: true, in_alert_range: true, ..near() };
        t.step(seen, OPEN);
        assert_eq!(t.facing(), -1);
        // Anticipate done: Lunge at Lunge Speed, left (Face Left negates it).
        let done = |t: &WalkerFsm| Senses { completed: t.animation(), ..near() };
        let a = t.step(done(&t), OPEN);
        assert_eq!(plays(&a).last(), Some(Clip::Lunge));
        assert!(a.iter().any(|x| x == Action::DustStart));
        assert!(a.iter().any(|x| x == Action::Velocity { x: Some(-6 * ONE), y: None }));
        // Lunge keeps its speed every frame until the clip ends.
        let a = t.step(near(), OPEN);
        assert!(a.iter().any(|x| x == Action::Velocity { x: Some(-6 * ONE), y: None }));
        let a = t.step(done(&t), OPEN);
        assert_eq!(plays(&a).last(), Some(Clip::Cooldown));
        assert!(a.iter().any(|x| x == Action::DustStop));
        let a = t.step(done(&t), OPEN);
        assert_eq!(plays(&a).last(), Some(Clip::Idle));
        // Idle Time 0.25 s: 15 ticks, then Reset's StartWalker walks again (Coward false: straight back to Ready).
        let mut walked = None;
        for n in 1..=20 {
            let a = t.step(near(), OPEN);
            if plays(&a).any(|c| c == Clip::Walk) {
                walked = Some(n);
                break;
            }
        }
        assert_eq!(walked, Some(15));
        assert_eq!(t.walker().state(), WALKING);
    }

    #[test]
    fn took_damage_in_ready_attacks_without_sight() {
        let mut t = tree();
        t.step(near(), OPEN);
        let a = t.took_damage(Senses { hero_x: 2 * ONE, ..near() }, OPEN);
        assert_eq!(plays(&a).last(), Some(Clip::Anticipate));
        assert_eq!(t.facing(), 1);
        // A second hit while anticipating changes nothing (Anticipate has no TOOK DAMAGE).
        let b = t.took_damage(Senses { hero_x: -2 * ONE, ..near() }, OPEN);
        assert_eq!(plays(&b).count(), 0);
    }

    #[test]
    fn horizontal_recoil_resets_to_walking_from_the_swipe() {
        let mut t = tree();
        t.step(near(), OPEN);
        t.took_damage(Senses { hero_x: -2 * ONE, ..near() }, OPEN);
        let a = t.horizontal_recoil(near(), OPEN);
        assert_eq!(t.walker().state(), WALKING);
        assert!(plays(&a).any(|c| c == Clip::Walk));
        assert!(a.iter().any(|x| x == Action::AudioPlay));
    }

    #[test]
    fn a_wall_turns_the_walker_and_the_turn_clip_ends_it() {
        let mut t = tree();
        t.step(near(), OPEN);
        let wall = Probes { wall: [true, false], ..OPEN };
        let a = t.step(near(), wall);
        assert_eq!(plays(&a).last(), Some(Clip::Turn));
        assert_eq!(t.walker().state(), TURNING);
        let a = t.step(Senses { completed: t.animation(), ..near() }, OPEN);
        assert_eq!(plays(&a).last(), Some(Clip::Walk));
        assert_eq!(t.facing(), 1);
        assert!(a.iter().any(|x| x == Action::Velocity { x: Some(ONE + ONE / 2), y: None }));
    }

    #[test]
    fn a_dead_tree_does_nothing() {
        let mut t = tree();
        t.step(near(), OPEN);
        t.die();
        assert_eq!(t.step(near(), OPEN).iter().count(), 0);
        assert_eq!(t.took_damage(near(), OPEN).iter().count(), 0);
    }

    fn leaper() -> WalkerFsm {
        let (_, scene, id, _, _) = *GRAPHS.iter().find(|g| FAMILIES[g.0 as usize].name == "zombie_leap").expect("leap");
        let p = Params::LEAPER;
        WalkerFsm::new(scene as usize, id, runner_walker(&p, false), -1, trigger_ticks(&p), 1).expect("graph")
    }

    #[test]
    fn the_leaper_anticipates_launches_on_its_trigger_frame_lands_and_walks_again() {
        let mut t = leaper();
        t.step(near(), OPEN);
        assert_eq!(t.walker().state(), WALKING);
        let seen = Senses { hero_x: 3 * ONE, actor_x: 0, can_see_hero: true, in_alert_range: true, ..near() };
        let a = t.step(seen, OPEN);
        // Left or Right?: Jump X Speed = (3 - 0) * 1.25; Face Right; Anticipate plays Attack (the Anticipate slot).
        assert_eq!(plays(&a).last(), Some(Clip::Anticipate));
        assert_eq!(t.facing(), 1);
        assert!(a.iter().any(|x| x == Action::Velocity { x: Some(0), y: Some(0) }));
        // The trigger frame 15 ticks after Attack starts: Launch sets (3.75, 20).
        let mut launched = None;
        for n in 1..=20 {
            let a = t.step(near(), OPEN);
            if a.iter().any(|x| x == Action::Velocity { x: Some(3 * ONE + 3 * ONE / 4), y: Some(20 * ONE) }) {
                launched = Some(n);
                break;
            }
        }
        assert_eq!(launched, Some(15));
        // In the air no landing; back on the ground, LAND: Cooldown plays Land with the dust and x zeroed.
        let air = Senses { grounded: false, ..near() };
        for _ in 0..5 {
            let a = t.step(air, OPEN);
            assert!(plays(&a).next().is_none());
        }
        let a = t.step(near(), OPEN);
        assert_eq!(plays(&a).last(), Some(Clip::Cooldown));
        assert!(a.iter().any(|x| x == Action::DustStart));
        assert!(a.iter().any(|x| x == Action::Velocity { x: Some(0), y: None }));
        // Land done: Idle for Idle Time 0.5 s, then Reset plays Idle and StartWalker walks.
        let a = t.step(Senses { completed: t.animation(), ..near() }, OPEN);
        assert_eq!(plays(&a).last(), Some(Clip::Idle));
        let mut walked = None;
        for n in 1..=40 {
            let a = t.step(near(), OPEN);
            if plays(&a).any(|c| c == Clip::Walk) {
                walked = Some(n);
                break;
            }
        }
        assert_eq!(walked, Some(30));
        assert_eq!(t.walker().state(), WALKING);
    }

    #[test]
    fn the_leaper_ignores_damage_and_recoil_events_it_does_not_have() {
        let mut t = leaper();
        t.step(near(), OPEN);
        assert_eq!(t.took_damage(Senses { hero_x: 2 * ONE, ..near() }, OPEN).iter().count(), 0);
        assert_eq!(t.horizontal_recoil(near(), OPEN).iter().count(), 0);
        assert_eq!(t.walker().state(), WALKING);
    }
}

