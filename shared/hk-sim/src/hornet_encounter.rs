//! Source-derived Greenpath sightings of Hornet: the `Hornet Encounter` FSM on
//! `Hornet Encounter GP1` (Fungus1_02, object 645), `GP2` (Fungus1_10, 1108)
//! and `GP3` (Fungus1_30, 860).
//!
//! Each object is a tk2dSprite with a Rigidbody2D, an AudioSource and the one
//! FSM, playing her NPC library (sharedassets19.assets:91, not the fight's).
//! None carries a HealthManager or a DamageHero, so she can neither hurt the
//! Knight nor be hit: the caller gives her no nail, spell or contact pass. Her
//! senses are child triggers on `Hero Detector` (layer 13, which collides only
//! with the Player layer), each running the same `FSM` (Init, Detect, Enter,
//! Exit) that writes the parent's `Turn Range` or `Evade Range` bool on enter
//! and clears it on exit. A bool that follows enter and exit is the overlap
//! itself, so the caller passes the overlap.
//!
//! GP1 alone also has a global transition: `HERO CAST SPELL`, which the
//! Knight's `Spell Control` broadcasts to every FSM (`Fireball Recoil`, the
//! Dive's `Quake1 Land`/`Q2 Land`, each `Scream Burst`), sends it to
//! `Evade Antic` from whatever state it is in. So a spell makes her evade even
//! before she has turned, and that path never counts the sighting.
//!
//! The counter is PlayerData `hornetGreenpath`. `Init` reads it, `IntCompare`s
//! it with the sighting's gate and destroys the object when it is greater, so
//! each sighting plays once per save and a later one retires an earlier one.
//!
//! The triggers are children of the object, so `SetScale` on the object
//! mirrors them with her: GP1's `Turn` flips her to face the Knight, and the
//! `Evade Range` box that stood behind her now stands in front of her, which is
//! what the `Turned` state watches. The boxes below are in the object's own
//! frame at scale +1 (x right), and the caller multiplies x by `scale()`.
//!
//! GP1 and GP2 have `gravityScale = 0` and no collider of their own, so they
//! move by velocity alone, through terrain. GP3 has `gravityScale = 1` and a
//! solid box on `Particle` (layer 18), which collides with Terrain and not with
//! the Knight: the caller solves it against terrain with the Physics2DSettings
//! gravity of 60 and reports when it lands.
//!
//! One tick is 1/60 s and velocities are Q16 units per second. The library runs
//! at 12 fps, so a frame is five ticks and `Tk2dPlayAnimationWithEvents`'s
//! completion is the clip's frame count times five. A `Wait(t)` started on the
//! entry tick finishes `t * 60` ticks later.
use crate::ONE;

/// Ticks per source frame at the library's 12 fps.
pub const TICKS_PER_FRAME: u16 = 5;
/// `Turn`, `Evade Antic` and `Soft Land` are three frames, played once.
pub const THREE_FRAMES: u16 = 3 * TICKS_PER_FRAME;
/// GP1 `Turned`'s `Wait(5)` before `LEAVE`, and the `Wait(5)` of every `Leave`.
pub const WAIT_5S: u16 = 300;
/// GP1 `Evade`'s `Wait(3)`.
pub const WAIT_3S: u16 = 180;
/// GP3 `Jump Out`'s `Wait(2)`.
pub const WAIT_2S: u16 = 120;
/// GP1 `Evade`'s `SetVelocity2d` x. Every `SetVelocity2d` here but GP3's
/// jump leaves one axis `None`, which keeps that axis's velocity as it is.
pub const EVADE_VX: i32 = -25 * ONE;
/// GP1 `Leave`'s `SetVelocity2d` x.
pub const GP1_LEAVE_VX: i32 = -9 * ONE;
/// GP2 `Leave`'s `SetVelocity2d` x.
pub const GP2_LEAVE_VX: i32 = -10 * ONE;
/// GP3 `Leave`'s `SetVelocity2d`.
pub const GP3_JUMP: [i32; 2] = [7 * ONE, 28 * ONE];
/// GP3 `Jump Out`'s `SetVelocity2d` y, `everyFrame`.
pub const GP3_JUMP_OUT_VY: i32 = 28 * ONE;
/// GP3's `gravityScale` (1) times Physics2DSettings gravity (60), Q16 units/s^2.
pub const GP3_GRAVITY: i32 = 60 * ONE;
/// Where a sighting that has run off is taken off the board rather than allowed
/// to leave the guest's validated coordinate range (as `crate::pigeon`).
pub const WORLD_EDGE: i32 = 480 * ONE;

/// GP1's `Turn Range` child (object 647), object frame at scale +1, Q16
/// [x0, y0, x1, y1]: world x 5.90 to 18.38 and y 52.08 to 70.36 as authored.
pub const GP1_TURN_RANGE: [i32; 4] = [-32768, -616871, 784093, 581372];
/// GP1's `Evade Range` child (object 646). Its own transform is mirrored, so at
/// the authored scale it stands behind her (world x 0.39 to 6.92), and after
/// `Turn` it stands in front of her.
pub const GP1_EVADE_RANGE: [i32; 4] = [-395400, -616871, 32768, 581372];
/// GP2's `Evade Range` child (object 1107); world x 16.62 to 28.43 and y 10.95
/// to 22.33 at the authored scale -1.
pub const GP2_EVADE_RANGE: [i32; 4] = [-740954, -164608, 32768, 581372];
/// GP3's `Evade Range` child (object 859); world x 85.15 to 97.83 and y 19.23
/// to 32.56 at the authored scale -1.
pub const GP3_EVADE_RANGE: [i32; 4] = [-598954, -292242, 232210, 581370];
/// GP3's own solid BoxCollider2D, object frame at scale +1.
pub const GP3_BODY: [i32; 4] = [-33656, -101376, 36899, 25950];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Sighting {
    /// Fungus1_02: turns to face the Knight, then evades or runs.
    Gp1 = 0,
    /// Fungus1_10: runs off when the Knight comes close.
    Gp2 = 1,
    /// Fungus1_30: jumps up and away.
    Gp3 = 2,
}
impl Sighting {
    pub const fn from_u8(value: u8) -> Option<Self> {
        match value {
            0 => Some(Self::Gp1),
            1 => Some(Self::Gp2),
            2 => Some(Self::Gp3),
            _ => None,
        }
    }
    /// `Init`'s `IntCompare` `integer2`: the object is destroyed when the
    /// counter is greater than this.
    pub const fn gate(self) -> i32 {
        self as i32
    }
    /// The authored `localScale.x` sign.
    pub const fn initial_scale(self) -> i8 {
        match self {
            Self::Gp1 => 1,
            Self::Gp2 | Self::Gp3 => -1,
        }
    }
    /// The `Evade Range` box, object frame at scale +1.
    pub const fn evade_range(self) -> [i32; 4] {
        match self {
            Self::Gp1 => GP1_EVADE_RANGE,
            Self::Gp2 => GP2_EVADE_RANGE,
            Self::Gp3 => GP3_EVADE_RANGE,
        }
    }
    /// The clips this sighting plays, in cooked slot order: the first is the
    /// spec's `walk_clip`, the second its `turn_clip`, the rest ride in
    /// `ActorController::HornetEncounter::clips`.
    pub const fn clips(self) -> &'static [Clip] {
        match self {
            Self::Gp1 => &[Clip::Idle, Clip::Turn, Clip::EvadeAntic, Clip::Evade, Clip::Run],
            Self::Gp2 => &[Clip::Idle, Clip::Run],
            Self::Gp3 => &[Clip::Idle, Clip::JumpFull, Clip::SoftLand, Clip::Jump],
        }
    }
    /// Where `clip` sits in `clips()`.
    pub fn slot(self, clip: Clip) -> Option<usize> {
        self.clips().iter().position(|c| *c == clip)
    }
    /// Whether the caller solves the body against terrain under gravity.
    pub const fn has_body(self) -> bool {
        matches!(self, Self::Gp3)
    }
}
/// Extra clip slots `ActorController::HornetEncounter` carries beyond the
/// shared walk and turn slots (GP1's five clips less those two).
pub const EXTRA_CLIPS: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Clip {
    Idle,
    Turn,
    EvadeAntic,
    Evade,
    Run,
    JumpFull,
    SoftLand,
    Jump,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Phase {
    /// `Init`, run on the first tick.
    Init = 0,
    /// `Idle`, watching its range bool every frame.
    Idle = 1,
    /// GP1 `Turn`: the `Turn` clip to completion.
    Turn = 2,
    /// GP1 `Turned`: `Idle` for five seconds unless the Knight closes in.
    Turned = 3,
    /// GP1 `Evade Antic`.
    EvadeAntic = 4,
    /// GP1 `Evade`: away at 25 units a second for three seconds.
    Evade = 5,
    /// GP1 `TurnToLeave`.
    TurnToLeave = 6,
    /// GP1 and GP2 `Leave`: running for five seconds; GP3 `Leave`, its one frame.
    Leave = 7,
    /// GP3 `In Air`, until the body lands.
    InAir = 8,
    /// GP3 `Land`: `Soft Land` to completion.
    Land = 9,
    /// GP3 `Jump Out`: straight up for two seconds.
    JumpOut = 10,
    /// `Destroy` (or `Init`'s gate): nothing draws and nothing ticks.
    Gone = 11,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sound {
    /// GP1 `Evade`'s `Hornet_Fight_Yell_03` (sharedassets105.assets:12).
    Yell,
    /// GP3 `Leave` and `Jump Out`'s `hornet_jump` (resources.assets:1268).
    Jump,
    /// GP3 `Land`'s `hornet_ground_land` (sharedassets28.assets:9).
    Land,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Play a clip from its first frame.
    Play(Clip),
    /// `SetPlayerDataInt` `hornetGreenpath`.
    SetCounter(i32),
    /// `AudioPlaySimple` on the object's own source.
    Sound(Sound),
    /// GP1 `Remove Cam`: `DestroyObject` on the scene's `CameraLockArea H`.
    RemoveCameraLock,
    /// GP1 `Evade`'s `PlayParticleEmitter` on its `Grass` child.
    Grass,
}
/// Ordered commands of one tick. The longest is GP1's `Evade`: the clip, the
/// particles and the yell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Actions {
    commands: [Option<Action>; 4],
    len: u8,
}
impl Actions {
    const fn new() -> Self {
        Self { commands: [None; 4], len: 0 }
    }
    fn push(&mut self, action: Action) {
        self.commands[self.len as usize] = Some(action);
        self.len += 1;
    }
    pub fn iter(&self) -> impl Iterator<Item = Action> + '_ {
        self.commands[..self.len as usize].iter().map(|a| a.unwrap())
    }
    pub fn len(&self) -> usize {
        self.len as usize
    }
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
    pub fn contains(&self, action: Action) -> bool {
        self.iter().any(|a| a == action)
    }
}

/// Sampled once per tick, before `tick`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Senses {
    /// PlayerData `hornetGreenpath`; read only by `Init`.
    pub counter: i32,
    /// The Knight overlaps the `Turn Range` box at the current scale (GP1).
    pub turn_range: bool,
    /// The Knight overlaps the `Evade Range` box at the current scale.
    pub evade_range: bool,
    /// `HERO CAST SPELL` arrived since the last tick (GP1's global transition).
    pub spell_cast: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Encounter {
    sighting: Sighting,
    phase: Phase,
    clip: Clip,
    /// `localScale.x` sign: +1 is her art as authored, which faces left.
    scale: i8,
    /// Ticks left of the current state's `Wait` or clip completion.
    timer: u16,
    velocity: [i32; 2],
}
impl Encounter {
    /// `playAutomatically` shows the library's default clip, `Idle`, until the
    /// FSM's `Init` runs on the first tick.
    #[inline]
    pub const fn new(sighting: Sighting) -> Self {
        Self {
            sighting,
            phase: Phase::Init,
            clip: Clip::Idle,
            scale: sighting.initial_scale(),
            timer: 0,
            velocity: [0; 2],
        }
    }
    #[inline]
    pub fn sighting(self) -> Sighting {
        self.sighting
    }
    #[inline]
    pub fn phase(self) -> Phase {
        self.phase
    }
    #[inline]
    pub fn clip(self) -> Clip {
        self.clip
    }
    /// `localScale.x` sign, which mirrors the trigger boxes and the body box.
    #[inline]
    pub fn scale(self) -> i32 {
        self.scale as i32
    }
    /// The sprite mirror in the port's draw convention: the art as authored is
    /// -1 (as `crate::pigeon`).
    #[inline]
    pub fn facing(self) -> i32 {
        -(self.scale as i32)
    }
    #[inline]
    pub fn velocity(self) -> [i32; 2] {
        self.velocity
    }
    #[inline]
    pub fn gone(self) -> bool {
        self.phase == Phase::Gone
    }
    /// A box in the object frame, mirrored by the current scale and placed at
    /// `origin`, as world [x0, y0, x1, y1].
    pub fn place(self, local: [i32; 4], origin: [i32; 2]) -> [i32; 4] {
        let (x0, x1) = if self.scale < 0 { (-local[2], -local[0]) } else { (local[0], local[2]) };
        [origin[0] + x0, origin[1] + local[1], origin[0] + x1, origin[1] + local[3]]
    }
    /// The `Turn Range` box (GP1 only) in world space.
    pub fn turn_range(self, origin: [i32; 2]) -> Option<[i32; 4]> {
        (self.sighting == Sighting::Gp1).then(|| self.place(GP1_TURN_RANGE, origin))
    }
    pub fn evade_range(self, origin: [i32; 2]) -> [i32; 4] {
        self.place(self.sighting.evade_range(), origin)
    }
    /// The body taken off the board: the caller's coordinate edge.
    pub fn leave(&mut self) {
        self.phase = Phase::Gone;
        self.velocity = [0; 2];
    }
    /// GP3's body after the caller's terrain step: the velocity it moves on
    /// with (gravity applied, a blocked axis zeroed), and whether the step
    /// ended on a floor, which is `CheckCollisionSide`'s bottom hit.
    pub fn moved(&mut self, velocity: [i32; 2], landed: bool) -> Actions {
        let mut out = Actions::new();
        self.velocity = velocity;
        if self.phase == Phase::InAir && landed {
            // `Land`: the sound, `Soft Land` with its completion, and x
            // stopped (its y is `None`; the floor has already zeroed it).
            self.velocity[0] = 0;
            self.enter(Phase::Land, Clip::SoftLand, THREE_FRAMES, &mut out);
            out.push(Action::Sound(Sound::Land));
        }
        out
    }
    fn enter(&mut self, phase: Phase, clip: Clip, timer: u16, out: &mut Actions) {
        self.phase = phase;
        self.clip = clip;
        self.timer = timer;
        out.push(Action::Play(clip));
    }
    /// One 60 Hz tick of the FSM. The caller moves the body afterwards.
    pub fn tick(&mut self, senses: Senses) -> Actions {
        let mut out = Actions::new();
        // The state's timer runs on the ticks after its entry tick.
        let expired = if self.timer > 0 {
            self.timer -= 1;
            self.timer == 0
        } else {
            false
        };
        // GP1's global `HERO CAST SPELL` -> `Evade Antic`, from any state the
        // object is alive in. `Init` leaves on its own frame, so it never
        // holds the event.
        if senses.spell_cast
            && self.sighting == Sighting::Gp1
            && !matches!(self.phase, Phase::Gone | Phase::Init)
        {
            self.evade_antic(&mut out);
            return out;
        }
        match self.phase {
            Phase::Gone => {}
            Phase::Init => {
                if senses.counter > self.sighting.gate() {
                    // GP1 goes through `Remove Cam` on its way to `Destroy`.
                    if self.sighting == Sighting::Gp1 {
                        out.push(Action::RemoveCameraLock);
                    }
                    self.leave();
                } else {
                    // `Idle`'s `BoolTest` is `everyFrame`, so it also runs on
                    // the tick `Init` finishes into it.
                    self.phase = Phase::Idle;
                    self.idle(senses, &mut out);
                }
            }
            Phase::Idle => self.idle(senses, &mut out),
            Phase::Turn if expired => {
                // `Turned`: the `BoolTest` first, so an `EVADE` on the entry
                // tick leaves before `Idle` and `Wait` are reached.
                if senses.evade_range {
                    self.evade_antic(&mut out);
                } else {
                    self.enter(Phase::Turned, Clip::Idle, WAIT_5S, &mut out);
                }
            }
            Phase::Turned => {
                if senses.evade_range {
                    self.evade_antic(&mut out);
                } else if expired {
                    // `TurnToLeave`: face away (+1) and turn.
                    self.scale = 1;
                    self.enter(Phase::TurnToLeave, Clip::Turn, THREE_FRAMES, &mut out);
                }
            }
            Phase::EvadeAntic if expired => {
                self.velocity[0] = EVADE_VX;
                self.enter(Phase::Evade, Clip::Evade, WAIT_3S, &mut out);
                out.push(Action::Grass);
                out.push(Action::Sound(Sound::Yell));
            }
            Phase::TurnToLeave if expired => {
                self.velocity[0] = GP1_LEAVE_VX;
                self.enter(Phase::Leave, Clip::Run, WAIT_5S, &mut out);
            }
            Phase::Leave if self.sighting == Sighting::Gp3 => {
                // `NextFrameEvent`: `In Air` from the tick after the jump.
                self.phase = Phase::InAir;
            }
            Phase::Evade | Phase::Leave | Phase::JumpOut if expired => self.leave(),
            Phase::JumpOut => {
                // `SetVelocity2d` with `everyFrame` (x `None`): gravity never wins.
                self.velocity[1] = GP3_JUMP_OUT_VY;
            }
            Phase::Land if expired => {
                self.velocity[1] = GP3_JUMP_OUT_VY;
                self.enter(Phase::JumpOut, Clip::Jump, WAIT_2S, &mut out);
                out.push(Action::Sound(Sound::Jump));
            }
            Phase::Turn
            | Phase::EvadeAntic
            | Phase::TurnToLeave
            | Phase::Evade
            | Phase::Leave
            | Phase::InAir
            | Phase::Land => {}
        }
        out
    }
    fn idle(&mut self, senses: Senses, out: &mut Actions) {
        match self.sighting {
            Sighting::Gp1 => {
                if senses.turn_range {
                    // `Turn`: face the Knight, turn, and count the sighting.
                    self.scale = -1;
                    self.enter(Phase::Turn, Clip::Turn, THREE_FRAMES, out);
                    out.push(Action::SetCounter(1));
                }
            }
            Sighting::Gp2 => {
                if senses.evade_range {
                    // `Leave`: run, wait, count, and face the way she runs.
                    self.velocity[0] = GP2_LEAVE_VX;
                    self.enter(Phase::Leave, Clip::Run, WAIT_5S, out);
                    out.push(Action::SetCounter(2));
                    self.scale = 1;
                }
            }
            Sighting::Gp3 => {
                if senses.evade_range {
                    // `Leave`: count first, then the jump and its sound.
                    out.push(Action::SetCounter(3));
                    self.velocity = GP3_JUMP;
                    self.enter(Phase::Leave, Clip::JumpFull, 0, out);
                    out.push(Action::Sound(Sound::Jump));
                }
            }
        }
    }
    fn evade_antic(&mut self, out: &mut Actions) {
        // `Evade Antic` sets scale -1 after its clip starts; GP1 is already at
        // -1 here, since only `Turn` reaches it.
        self.scale = -1;
        self.enter(Phase::EvadeAntic, Clip::EvadeAntic, THREE_FRAMES, out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const QUIET: Senses = Senses { counter: 0, turn_range: false, evade_range: false, spell_cast: false };

    fn run(e: &mut Encounter, senses: Senses, ticks: usize) -> usize {
        (0..ticks).map(|_| e.tick(senses).len()).sum()
    }

    /// Ticks until the phase changes, at most `limit`.
    fn until_change(e: &mut Encounter, senses: Senses, limit: usize) -> usize {
        let start = e.phase();
        for n in 1..=limit {
            e.tick(senses);
            if e.phase() != start {
                return n;
            }
        }
        panic!("{start:?} never left within {limit} ticks");
    }

    #[test]
    fn each_gate_destroys_its_sighting_once_the_counter_passes_it() {
        for (sighting, gate) in [(Sighting::Gp1, 0), (Sighting::Gp2, 1), (Sighting::Gp3, 2)] {
            for counter in 0..=4 {
                let mut e = Encounter::new(sighting);
                let actions = e.tick(Senses { counter, ..QUIET });
                assert_eq!(e.gone(), counter > gate, "{sighting:?} at {counter}");
                // Only GP1 has `Remove Cam` on its destroy path.
                assert_eq!(
                    actions.contains(Action::RemoveCameraLock),
                    counter > gate && sighting == Sighting::Gp1
                );
            }
        }
    }

    #[test]
    fn idle_is_still_and_silent_until_the_knight_arrives() {
        for sighting in [Sighting::Gp1, Sighting::Gp2, Sighting::Gp3] {
            let mut e = Encounter::new(sighting);
            assert_eq!(run(&mut e, QUIET, 600), 0);
            assert_eq!(e.phase(), Phase::Idle);
            assert_eq!(e.clip(), Clip::Idle);
            assert_eq!(e.velocity(), [0; 2]);
            assert_eq!(e.scale(), sighting.initial_scale() as i32);
        }
        // GP1 does not watch `Evade Range` from `Idle`.
        let mut e = Encounter::new(Sighting::Gp1);
        assert_eq!(run(&mut e, Senses { evade_range: true, ..QUIET }, 60), 0);
        assert_eq!(e.phase(), Phase::Idle);
    }

    #[test]
    fn gp1_turns_counts_one_and_runs_off_after_five_seconds() {
        let mut e = Encounter::new(Sighting::Gp1);
        e.tick(QUIET);
        let near = Senses { turn_range: true, ..QUIET };
        let actions = e.tick(near);
        assert!(actions.contains(Action::Play(Clip::Turn)));
        assert!(actions.contains(Action::SetCounter(1)));
        assert_eq!(e.scale(), -1, "she turns to face the Knight");
        assert_eq!(e.facing(), 1);
        assert_eq!(until_change(&mut e, QUIET, 30), THREE_FRAMES as usize);
        assert_eq!(e.phase(), Phase::Turned);
        assert_eq!(e.clip(), Clip::Idle);
        assert_eq!(until_change(&mut e, QUIET, 400), WAIT_5S as usize);
        assert_eq!(e.phase(), Phase::TurnToLeave);
        assert_eq!((e.clip(), e.scale()), (Clip::Turn, 1));
        assert_eq!(until_change(&mut e, QUIET, 30), THREE_FRAMES as usize);
        assert_eq!((e.phase(), e.clip()), (Phase::Leave, Clip::Run));
        assert_eq!(e.velocity(), [GP1_LEAVE_VX, 0]);
        assert_eq!(until_change(&mut e, QUIET, 400), WAIT_5S as usize);
        assert!(e.gone());
        assert_eq!(run(&mut e, near, 60), 0);
    }

    #[test]
    fn gp1_evades_when_the_knight_closes_in_after_the_turn() {
        let mut e = Encounter::new(Sighting::Gp1);
        e.tick(Senses { turn_range: true, ..QUIET });
        // Closing in during the turn does nothing until `Turned` is entered,
        // and then its first `BoolTest` takes it.
        let close = Senses { turn_range: true, evade_range: true, ..QUIET };
        assert_eq!(until_change(&mut e, close, 30), THREE_FRAMES as usize);
        assert_eq!((e.phase(), e.clip()), (Phase::EvadeAntic, Clip::EvadeAntic));
        assert_eq!(e.scale(), -1);
        let mut evade = Actions::new();
        for _ in 0..THREE_FRAMES {
            evade = e.tick(close);
        }
        assert_eq!(e.phase(), Phase::Evade);
        assert!(evade.contains(Action::Play(Clip::Evade)));
        assert!(evade.contains(Action::Sound(Sound::Yell)));
        assert!(evade.contains(Action::Grass));
        // Backwards, still facing the Knight.
        assert_eq!(e.velocity(), [EVADE_VX, 0]);
        assert_eq!(e.facing(), 1);
        assert_eq!(until_change(&mut e, close, 400), WAIT_3S as usize);
        assert!(e.gone());
    }

    #[test]
    fn gp1_turned_evades_at_any_point_of_its_wait() {
        let mut e = Encounter::new(Sighting::Gp1);
        e.tick(Senses { turn_range: true, ..QUIET });
        run(&mut e, QUIET, THREE_FRAMES as usize + 200);
        assert_eq!(e.phase(), Phase::Turned);
        e.tick(Senses { evade_range: true, ..QUIET });
        assert_eq!(e.phase(), Phase::EvadeAntic);
    }

    #[test]
    fn a_spell_sends_gp1_to_evade_from_any_live_state_without_counting() {
        let spell = Senses { spell_cast: true, ..QUIET };
        // From `Idle`, before she has turned.
        let mut e = Encounter::new(Sighting::Gp1);
        e.tick(QUIET);
        let actions = e.tick(spell);
        assert!(actions.iter().eq([Action::Play(Clip::EvadeAntic)].into_iter()));
        assert_eq!((e.phase(), e.scale()), (Phase::EvadeAntic, -1));
        // A second cast restarts the antic.
        run(&mut e, QUIET, 10);
        e.tick(spell);
        assert_eq!(until_change(&mut e, QUIET, 30), THREE_FRAMES as usize);
        assert_eq!(e.phase(), Phase::Evade);
        // From `Leave`, after she has turned and given up waiting.
        let mut e = Encounter::new(Sighting::Gp1);
        e.tick(Senses { turn_range: true, ..QUIET });
        run(&mut e, QUIET, (THREE_FRAMES * 2 + WAIT_5S + 1) as usize);
        assert_eq!(e.phase(), Phase::Leave);
        e.tick(spell);
        assert_eq!(e.phase(), Phase::EvadeAntic);
        // Nothing for GP2 and GP3, and nothing once she is gone or before `Init`.
        for sighting in [Sighting::Gp2, Sighting::Gp3] {
            let mut e = Encounter::new(sighting);
            e.tick(spell);
            assert_eq!(e.phase(), Phase::Idle);
            assert!(e.tick(spell).is_empty());
        }
        let mut e = Encounter::new(Sighting::Gp1);
        e.tick(Senses { counter: 1, ..spell });
        assert!(e.gone());
        assert!(e.tick(spell).is_empty());
    }

    #[test]
    fn gp2_runs_left_counts_two_and_faces_the_way_she_runs() {
        let mut e = Encounter::new(Sighting::Gp2);
        e.tick(QUIET);
        assert_eq!(e.facing(), 1, "authored at scale -1, facing right");
        let actions = e.tick(Senses { evade_range: true, ..QUIET });
        assert!(actions.contains(Action::Play(Clip::Run)));
        assert!(actions.contains(Action::SetCounter(2)));
        assert_eq!((e.phase(), e.scale(), e.velocity()), (Phase::Leave, 1, [GP2_LEAVE_VX, 0]));
        assert_eq!(until_change(&mut e, QUIET, 400), WAIT_5S as usize);
        assert!(e.gone());
    }

    #[test]
    fn gp3_jumps_lands_and_leaves_straight_up() {
        let mut e = Encounter::new(Sighting::Gp3);
        e.tick(QUIET);
        let actions = e.tick(Senses { evade_range: true, ..QUIET });
        let order: [Action; 3] = [
            Action::SetCounter(3),
            Action::Play(Clip::JumpFull),
            Action::Sound(Sound::Jump),
        ];
        assert!(actions.iter().eq(order.iter().copied()));
        assert_eq!(e.velocity(), GP3_JUMP);
        assert_eq!(e.facing(), 1, "she keeps facing right");
        // A landing reported on the jump's own tick is not `In Air`'s.
        assert!(e.moved(GP3_JUMP, true).is_empty());
        e.tick(QUIET);
        assert_eq!(e.phase(), Phase::InAir);
        // Airborne for a while: nothing but the body moves.
        for _ in 0..20 {
            assert!(e.tick(QUIET).is_empty());
            let v = e.velocity();
            assert!(e.moved([v[0], v[1] - GP3_GRAVITY / 60], false).is_empty());
        }
        let landed = e.moved([GP3_JUMP[0], 0], true);
        assert!(landed.contains(Action::Play(Clip::SoftLand)));
        assert!(landed.contains(Action::Sound(Sound::Land)));
        assert_eq!((e.phase(), e.velocity()), (Phase::Land, [0; 2]));
        let mut out = Actions::new();
        for _ in 0..THREE_FRAMES {
            out = e.tick(QUIET);
            e.moved([0, 0], true);
        }
        assert_eq!(e.phase(), Phase::JumpOut);
        assert!(out.contains(Action::Play(Clip::Jump)));
        assert!(out.contains(Action::Sound(Sound::Jump)));
        // Every frame the velocity is set again, so gravity never slows her.
        for _ in 0..30 {
            e.tick(QUIET);
            assert_eq!(e.velocity(), [0, GP3_JUMP_OUT_VY]);
            e.moved([0, GP3_JUMP_OUT_VY - GP3_GRAVITY / 60], false);
        }
        run(&mut e, QUIET, WAIT_2S as usize);
        assert!(e.gone());
    }

    #[test]
    fn the_boxes_mirror_with_her_scale() {
        let mut e = Encounter::new(Sighting::Gp1);
        let at = [10 * ONE, 0];
        // Authored: `Evade Range` behind her (left), `Turn Range` in front.
        let evade = e.evade_range(at);
        assert!(evade[2] <= at[0] + ONE && evade[0] < at[0] - 5 * ONE);
        let turn = e.turn_range(at).unwrap();
        assert!(turn[2] > at[0] + 11 * ONE);
        // After `Turn` (scale -1) the evade box stands in front of her.
        e.tick(Senses { turn_range: true, ..QUIET });
        let evade = e.evade_range(at);
        assert!(evade[0] >= at[0] - ONE && evade[2] > at[0] + 5 * ONE);
        assert_eq!(Encounter::new(Sighting::Gp2).turn_range(at), None);
        // GP2's authored box is to her right, where the Knight comes from.
        let gp2 = Encounter::new(Sighting::Gp2).evade_range(at);
        assert!(gp2[0] < at[0] && gp2[2] > at[0] + 11 * ONE);
    }

    #[test]
    fn clip_slots_are_distinct_and_fit_the_controller() {
        for sighting in [Sighting::Gp1, Sighting::Gp2, Sighting::Gp3] {
            let clips = sighting.clips();
            assert_eq!(clips[0], Clip::Idle, "the default clip is the walk slot");
            assert!(clips.len() <= 2 + EXTRA_CLIPS);
            for (i, clip) in clips.iter().enumerate() {
                assert_eq!(sighting.slot(*clip), Some(i));
            }
        }
    }
}
