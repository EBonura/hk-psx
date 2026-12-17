//! Source-derived Vengefly King (`Giant Buzzer`, Fungus1_20_v02): the Zote rescue.
//!
//! The King hangs asleep with Zote in its jaws until something hits it (`Hanging` waits for
//! TAKE DAMAGE alone, so the fight is optional). `Big Buzzer` then unfurls (Zote drops), flies to
//! `Marker R1`, roars, and loops: hover at 13 units from the hero and 5 above him, and every 3 to
//! 4 s either swoop down to y 14.3 across the room (75%) or roar and summon two Vengeflies (25%),
//! with at most four swoops and three summons in a row and ten summons a fight. Out of
//! `Buzzer Range` it lurks at `Marker R2` until the hero is back.
//!
//! The caller owns the body against terrain (a gravity-free dynamic body), the hero, the
//! HealthManager (55 hp), the summoned flies, the corpse and Zote, every draw, sound and shake.
//! `tick` is one nominal 60 Hz frame: ChaseObject and DistanceFly push the velocity once per 50 Hz
//! FixedUpdate from an accumulator, as the Vengefly's FSM does, so their per-step constants stay
//! as authored. Random.Range is a deterministic per-actor sequence.
use crate::ONE;

pub const HEALTH: i16 = 55;
/// `Idle`'s DistanceFly: 13 units from the hero and 5 above him, at most 6 u/s.
pub const DISTANCE: i32 = 13 * ONE;
pub const HEIGHT: i32 = 5 * ONE;
pub const SPEED: i32 = 6 * ONE;
/// `Intro Fly`'s ChaseObject acceleration, and `Accel`'s RandomFloat range, per FixedUpdate.
pub const INTRO_ACCEL: i32 = 19661; // 0.3
pub const ACCEL: [i32; 2] = [9830, 14418]; // 0.15, 0.22
pub const INTRO_FLY_TICKS: u16 = 120; // Wait 2
pub const ROAR_ANTIC_TICKS: u16 = 20; // Wait 0.332
/// `Roar` is 15 frames at 12 fps once (75 ticks); the states that watch it end with it.
pub const ROAR_TICKS: u16 = 75;
/// `Startle` is 6 at 12 once.
pub const STARTLE_TICKS: u16 = 30;
pub const IDLE_TICKS: [u16; 2] = [180, 240]; // WaitRandom 3..4
/// `Choose Attack`: RandomFloat 0..100, below 75 swoops.
pub const SWOOP_PERCENT: i32 = 75;
pub const SWOOP_ANTIC_TICKS: u16 = 24; // 4 at 10 once
pub const SWOOP_SPEED: i32 = 20 * ONE;
pub const SWOOP_TICKS: u16 = 48; // iTweenMoveBy 0.8 s and Wait 0.8
/// `Swoop Height`: the world y the swoop dives to.
pub const SWOOP_HEIGHT: i32 = 937165; // 14.3
pub const RISE: i32 = 229376; // 3.5
pub const RISE_TICKS: u16 = 24; // 0.4 s
pub const SWOOPS_IN_A_ROW: u8 = 3;
pub const SUMMONS_IN_A_ROW: u8 = 2;
pub const SUMMONS: u8 = 10;
/// `Roar Left`/`Roar Right`'s Wait 0.5 before `Summon`.
pub const ROAR_SUMMON_TICKS: u16 = 30;
/// `Buzzer Summon`'s spawn points (created at y 25, they tween 8 down over 1 s and release the
/// fly there): the first faces right (SetScale -1), the second keeps the prefab's own -1.
pub const SUMMON_AT: [[i32; 2]; 2] = [[55 * ONE, 25 * ONE], [38 * ONE, 25 * ONE]];
pub const DESCEND: i32 = 8 * ONE;
pub const DESCEND_TICKS: u16 = 60;
/// `Buzzer Summon`'s `Start`: Random.Range(0, 1) > 0.75 deactivates it without a spawn.
pub const SPAWN_PERCENT: u32 = 75;
/// Where `Unfurl` creates `Zote Buzzer Encounter`, from the King.
pub const ZOTE_OFFSET: [i32; 2] = [-17695, -55706]; // (-0.27, -0.85)
/// The corpse: `Init`'s Wait 1, `Steam`'s 3 s, `Ready`'s 1 s, then `Blow` takes it away.
pub const CORPSE_TICKS: [u16; 3] = [60, 180, 60];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Clip {
    Idle,
    Fly,
    Startle,
    Roar,
    TurnFly,
    SwoopAntic,
    Swoop,
    Death,
    /// Zote's `Land` (his own library), drawn from the same bank.
    ZoteLand,
    ZoteStand,
    ZoteIdle,
    ZoteTalkL,
    ZoteTalkR,
    ZoteLookLeft,
    ZoteLookRight,
}
pub const CLIPS: usize = 15;

/// sharedassets148.assets:190 Save waits eight seconds, then sharedassets7.assets:659 Stand (7 frames at 12 Hz)
/// must complete before Idle creates Zote Buzzer Convo.
pub const ZOTE_STAND: u16 = 8 * 60;
pub const ZOTE_CONVO: u16 = ZOTE_STAND + 7 * 5;

pub fn rescued_pose(age: u16) -> (Clip, u32) {
    if age < ZOTE_STAND {
        (Clip::ZoteLand, 30) // hold Land's last frame
    } else if age < ZOTE_CONVO {
        (Clip::ZoteStand, (age - ZOTE_STAND) as u32)
    } else {
        (Clip::ZoteIdle, (age - ZOTE_CONVO) as u32)
    }
}

/// Zote Buzzer Convo is relative to the actual landing position.
#[derive(Clone, Copy)]
pub struct RescuedZote {
    pub at: [i32; 2],
    pub pose: (Clip, u32),
    pause: u8,
}
impl RescuedZote {
    pub fn new(at: [i32; 2]) -> Self {
        // npc_control: Start Pause (next frame), then Init waits one second.
        Self { at, pose: (Clip::ZoteIdle, 0), pause: 61 }
    }

    pub fn touches(&self, body: [i32; 4], trigger: [i32; 4]) -> bool {
        self.pause == 0 && self.overlaps(body, trigger)
    }

    fn overlaps(&self, body: [i32; 4], trigger: [i32; 4]) -> bool {
        let [x, y] = self.at;
        let [l, b, r, t] = trigger;
        x + l <= body[2] && x + r >= body[0] && y + b <= body[3] && y + t >= body[1]
    }
    pub fn animate(&mut self, body: [i32; 4], controlled: bool, opened: bool, closed: bool) {
        // sharedassets148.assets:200, Detect Hero on Look Range. Take Control
        // deactivates Ranges while approaching and speaking, not during Pause.
        const LOOK: [i32; 4] = [-266863, -104071, 266863, 364969];
        self.pause = self.pause.saturating_sub(1);
        self.pose.1 = self.pose.1.wrapping_add(1);
        // Conversation Control: RIGHT plays Talk L on entry, Look Right on exit.
        let right = body[0] + (body[2] - body[0]) / 2 >= self.at[0];
        let look = if right { Clip::ZoteLookRight } else { Clip::ZoteLookLeft };
        if opened {
            self.pose = (if right { Clip::ZoteTalkL } else { Clip::ZoteTalkR }, 0);
        } else if closed {
            self.pause = 30; // Regain Control -> Pause, 0.5 s before listening again.
            self.pose = (look, 0);
        } else if !controlled {
            let clip = if self.overlaps(body, LOOK) { look } else { Clip::ZoteIdle };
            if self.pose.0 != clip {
                self.pose = (clip, 0);
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Hanging,
    Unfurl,
    IntroFly,
    IntroRoarAntic,
    IntroRoar,
    Idle,
    Lurk,
    SwoopAntic,
    Swoop,
    SwoopRise,
    SummonAntic,
    SummonRoar,
    Summon,
    /// The corpse: steaming where the body died.
    Corpse,
    /// `Encounter Control`: the rescue is done, the King is never seated.
    Gone,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shake {
    Average,
    Big,
}
/// The clips its FSMs play (`AudioPlayerOneShotSingle`), and the buzz loop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sound {
    /// `big_buzzer_scream`: `Intro Roar` at pitch 1, `Check Dir` at 1 to 0.85.
    Scream,
    /// `big_buzzer_swoop` (`Swoop Direction`, pitch 1 to 0.9, volume 1.1).
    Swoop,
    /// The corpse's `boss_final_hit` (`Init`, and again in `Steam`).
    FinalHit,
    /// The corpse's `boss_gushing` (`Steam`).
    Gushing,
    /// Zote's `Land`: `zote_land` and `Zote_battle_wound_02`.
    ZoteLand,
    ZoteWound,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Play(Clip),
    /// `Roar Lock` on the hero (`ROAR ENTER`), and `ROAR EXIT` from `Roar End`.
    RoarLock(bool),
    Shake(Shake),
    /// `Unfurl`'s CreateObject of `Zote Buzzer Encounter` at the King plus `ZOTE_OFFSET`.
    Zote,
    /// `Summon`: a `Buzzer Summon` at `SUMMON_AT[n]` that will release a fly (one that rolled
    /// its 25% deactivation is not reported).
    Summon(u8),
    /// The corpse is gone (`Blow`), with `MUSIC STING DELAY`.
    Blown,
    /// A clip at a pitch, Q12 (4096 is 1).
    Sound(Sound, u16),
    /// The corpse's `Init`: `MUSIC SILENT`.
    MusicSilent,
    /// `Steam`'s `RumblingMed` on, `Ready`'s `StopRumble`.
    Rumble(bool),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Actions {
    values: [Option<Action>; 6],
    count: u8,
}
impl Actions {
    const fn new() -> Self {
        Self { values: [None; 6], count: 0 }
    }
    fn push(&mut self, action: Action) {
        if (self.count as usize) < self.values.len() {
            self.values[self.count as usize] = Some(action);
            self.count += 1;
        }
    }
    pub fn iter(&self) -> impl Iterator<Item = Action> + '_ {
        self.values[..self.count as usize].iter().map(|a| a.unwrap())
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Senses {
    pub position: [i32; 2],
    pub hero: [i32; 2],
    /// `Buzzer Range`'s `In Alert Range`: the hero inside its box.
    pub in_range: bool,
    /// `Marker R1` and `Marker R2`, world units.
    pub markers: [[i32; 2]; 2],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VengeflyKing {
    phase: Phase,
    clip: Clip,
    timer: u16,
    wait: u16,
    velocity: [i32; 2],
    accel: i32,
    /// The swoop and rise tween: start y and the y it moves by.
    tween: [i32; 2],
    facing: i8,
    swoops: u8,
    summons_row: u8,
    summons: u8,
    fixed: u8,
    rng: u32,
}
const _: () = assert!(core::mem::size_of::<VengeflyKing>() <= 48);

impl VengeflyKing {
    pub fn new(seed: u32) -> Self {
        Self {
            phase: Phase::Hanging,
            clip: Clip::Idle,
            timer: 0,
            wait: 0,
            velocity: [0; 2],
            accel: ACCEL[0],
            tween: [0; 2],
            // The sprite faces left at scale x 1.
            facing: -1,
            swoops: 0,
            summons_row: 0,
            summons: SUMMONS,
            fixed: 0,
            rng: seed | 1,
        }
    }
    pub fn gone() -> Self {
        Self { phase: Phase::Gone, ..Self::new(1) }
    }
    pub fn phase(&self) -> Phase {
        self.phase
    }
    pub fn clip(&self) -> Clip {
        self.clip
    }
    /// The clip's age in ticks.
    pub fn timer(&self) -> u16 {
        self.timer
    }
    pub fn velocity(&self) -> [i32; 2] {
        self.velocity
    }
    /// +1 right (source scale x -1), -1 left.
    pub fn facing(&self) -> i32 {
        self.facing as i32
    }
    pub fn hanging(&self) -> bool {
        self.phase == Phase::Hanging
    }
    pub fn dead(&self) -> bool {
        matches!(self.phase, Phase::Corpse | Phase::Gone)
    }
    /// The owner's AudioSource playing `big_buzzer_flying_loop`: `AudioPlay` in `Intro Fly`, `Idle` and
    /// `Lurk`; every antic's `AudioStop` silences it until the next `Idle`.
    pub fn buzzing(&self) -> bool {
        matches!(self.phase, Phase::IntroFly | Phase::Idle | Phase::Lurk)
    }
    /// `ObjectJitter` 0.2 on the corpse through `Steam` and `Ready`.
    pub fn jittering(&self) -> bool {
        self.phase == Phase::Corpse && self.timer > CORPSE_TICKS[0] && self.timer <= CORPSE_TICKS[0] + CORPSE_TICKS[1] + CORPSE_TICKS[2]
    }
    /// A pitch drawn from [`low`, 4096] (Q12), AudioPlayerOneShotSingle's Random.Range(pitchMin, pitchMax).
    fn pitch(&mut self, low: u16) -> u16 {
        low + (self.random() % (4096 - low as u32 + 1)) as u16
    }
    fn random(&mut self) -> u32 {
        self.rng = psx_fx::NrLcg::step(self.rng);
        self.rng >> 8
    }
    fn range(&mut self, [lo, hi]: [u16; 2]) -> u16 {
        lo + (self.random() % (hi - lo + 1) as u32) as u16
    }
    fn enter(&mut self, phase: Phase) {
        self.phase = phase;
        self.timer = 0;
    }
    fn play(&mut self, clip: Clip, out: &mut Actions) {
        self.clip = clip;
        self.timer = 0;
        out.push(Action::Play(clip));
    }
    /// Idle: `Fly`, a fresh `Accel` and WaitRandom 3..4 s.
    fn idle(&mut self, out: &mut Actions) {
        self.enter(Phase::Idle);
        self.play(Clip::Fly, out);
        self.accel = crate::fixed::range24(self.random(), ACCEL[0], ACCEL[1]);
        self.wait = self.range(IDLE_TICKS);
    }
    /// FaceObject / FaceDirection with `playNewAnimation` `Turn Fly` (resetFrame false).
    fn face(&mut self, right: bool, out: &mut Actions) {
        let facing = if right { 1 } else { -1 };
        if facing != self.facing {
            self.facing = facing;
            if self.clip != Clip::TurnFly {
                self.play(Clip::TurnFly, out);
            }
        }
    }
    /// HealthManager TAKE DAMAGE: only `Hanging` listens.
    pub fn took_damage(&mut self) -> Actions {
        let mut out = Actions::new();
        if self.phase == Phase::Hanging {
            self.enter(Phase::Unfurl);
            self.play(Clip::Startle, &mut out);
            out.push(Action::Shake(Shake::Average));
            out.push(Action::Zote);
            // `Zote Buzzer Control`'s `Fall` hands straight to `Land`, whose two one-shots play then.
            out.push(Action::Sound(Sound::ZoteLand, 4096));
            out.push(Action::Sound(Sound::ZoteWound, 4096));
        }
        out
    }
    /// The death: the corpse replaces the body where it hangs (`Corpse Giant Buzzer` has no
    /// Rigidbody2D) and a roar lock still held ends.
    pub fn die(&mut self) -> Actions {
        let mut out = Actions::new();
        if matches!(self.phase, Phase::IntroRoar) {
            out.push(Action::RoarLock(false));
        }
        self.velocity = [0; 2];
        self.enter(Phase::Corpse);
        self.play(Clip::Death, &mut out);
        // `Corpse Giant Buzzer`'s `Init`: MUSIC SILENT and `boss_final_hit`.
        out.push(Action::MusicSilent);
        out.push(Action::Sound(Sound::FinalHit, 4096));
        out
    }
    /// One nominal 60 Hz frame.
    pub fn tick(&mut self, s: Senses) -> Actions {
        let mut out = Actions::new();
        self.timer = self.timer.saturating_add(1);
        self.fixed += 50;
        let fixed = self.fixed >= 60;
        if fixed {
            self.fixed -= 60;
        }
        let chase = |v: &mut [i32; 2], to: [i32; 2], accel: i32| {
            for axis in 0..2 {
                let step = if to[axis] > s.position[axis] { accel } else { -accel };
                v[axis] = (v[axis] + step).clamp(-SPEED, SPEED);
            }
        };
        match self.phase {
            Phase::Hanging | Phase::Gone => {}
            Phase::Unfurl => {
                if self.timer >= STARTLE_TICKS {
                    self.enter(Phase::IntroFly);
                    self.play(Clip::Fly, &mut out);
                }
            }
            Phase::IntroFly => {
                if fixed || self.timer == 1 {
                    chase(&mut self.velocity, s.markers[0], INTRO_ACCEL);
                }
                if self.timer >= INTRO_FLY_TICKS {
                    self.velocity = [0; 2];
                    self.enter(Phase::IntroRoarAntic);
                    self.play(Clip::Roar, &mut out);
                }
            }
            Phase::IntroRoarAntic => {
                if self.timer >= ROAR_ANTIC_TICKS {
                    self.phase = Phase::IntroRoar;
                    out.push(Action::RoarLock(true));
                    out.push(Action::Shake(Shake::Big));
                    out.push(Action::Sound(Sound::Scream, 4096));
                }
            }
            Phase::IntroRoar => {
                if self.timer >= ROAR_TICKS {
                    out.push(Action::RoarLock(false));
                    self.idle(&mut out);
                }
            }
            Phase::Idle => {
                if fixed || self.timer == 1 {
                    crate::buzz::distance_fly_height(
                        s.position, s.hero, DISTANCE, HEIGHT, SPEED, self.accel, &mut self.velocity,
                    );
                }
                self.face(s.hero[0] > s.position[0], &mut out);
                if !s.in_range {
                    self.enter(Phase::Lurk);
                    self.accel = crate::fixed::range24(self.random(), ACCEL[0], ACCEL[1]);
                } else {
                    self.wait = self.wait.saturating_sub(1);
                    if self.wait == 0 {
                        self.choose(s, &mut out);
                    }
                }
            }
            Phase::Lurk => {
                if fixed || self.timer == 1 {
                    chase(&mut self.velocity, s.markers[1], self.accel);
                }
                if self.velocity[0] != 0 {
                    self.face(self.velocity[0] > 0, &mut out);
                }
                if s.in_range {
                    self.idle(&mut out);
                }
            }
            Phase::SwoopAntic => {
                if self.timer >= SWOOP_ANTIC_TICKS {
                    // `Swoop Direction`: Swoop Target = Swoop Height - Self Y; L or R by `Face Right`.
                    self.enter(Phase::Swoop);
                    self.play(Clip::Swoop, &mut out);
                    let pitch = self.pitch(3686);
                    out.push(Action::Sound(Sound::Swoop, pitch));
                    self.tween = [s.position[1], SWOOP_HEIGHT - s.position[1]];
                    self.velocity = [self.facing as i32 * SWOOP_SPEED, 0];
                }
            }
            Phase::Swoop => {
                // iTweenMoveBy easeOutCubic over 0.8 s; the x velocity is the body's own.
                let goal = self.tween[0] + scale(self.tween[1], ease_out_cubic(self.timer, SWOOP_TICKS));
                self.velocity[1] = (goal - s.position[1]) * 60;
                if self.timer >= SWOOP_TICKS {
                    self.enter(Phase::SwoopRise);
                    self.tween = [goal, RISE];
                }
            }
            Phase::SwoopRise => {
                // easeInOutQuad over 0.4 s; nothing clears the swoop's x velocity until Idle.
                let goal = self.tween[0] + scale(self.tween[1], ease_in_out_quad(self.timer, RISE_TICKS));
                self.velocity[1] = (goal - s.position[1]) * 60;
                if self.timer >= RISE_TICKS {
                    self.velocity[1] = 0;
                    self.idle(&mut out);
                }
            }
            Phase::SummonAntic => {
                if self.timer >= ROAR_ANTIC_TICKS {
                    // `Check Dir` (the scream at 1 to 0.85), then `Roar Left`/`Roar Right`: BigShake and Wait 0.5.
                    self.phase = Phase::SummonRoar;
                    let pitch = self.pitch(3482);
                    out.push(Action::Sound(Sound::Scream, pitch));
                    out.push(Action::Shake(Shake::Big));
                }
            }
            Phase::SummonRoar => {
                if self.timer >= ROAR_ANTIC_TICKS + ROAR_SUMMON_TICKS {
                    self.phase = Phase::Summon;
                    for n in 0..2 {
                        if self.random() % 100 < SPAWN_PERCENT {
                            out.push(Action::Summon(n));
                        }
                    }
                }
            }
            Phase::Summon => {
                if self.timer >= ROAR_TICKS {
                    self.idle(&mut out);
                }
            }
            Phase::Corpse => {
                if self.timer == CORPSE_TICKS[0] {
                    // `Steam`: the Death clip, `boss_final_hit` and `boss_gushing`, BigShake and RumblingMed.
                    out.push(Action::Sound(Sound::FinalHit, 4096));
                    out.push(Action::Sound(Sound::Gushing, 4096));
                    out.push(Action::Shake(Shake::Big));
                    out.push(Action::Rumble(true));
                } else if self.timer == CORPSE_TICKS[0] + CORPSE_TICKS[1] {
                    // `Ready`: StopRumble.
                    out.push(Action::Rumble(false));
                } else if self.timer == CORPSE_TICKS[0] + CORPSE_TICKS[1] + CORPSE_TICKS[2] {
                    self.phase = Phase::Gone;
                    out.push(Action::Blown);
                }
            }
        }
        out
    }
    /// `Choose Attack`, then the two antic states' CANCELs in their action order, folded in one frame
    /// the way PlayMaker runs a CANCEL on entry. `Swoop Antic` tests `Swoops in A Row` before it counts;
    /// `Summon Antic` tests `Summons In A Row`, counts it and clears the swoops before it tests `Summons`,
    /// so once the ten summons are spent every summon pick turns into a swoop with the row cleared.
    fn choose(&mut self, s: Senses, out: &mut Actions) {
        let chooser = crate::fixed::range24(self.random(), 0, 100 * ONE);
        let mut swoop = chooser < SWOOP_PERCENT * ONE;
        loop {
            if swoop {
                if self.swoops > SWOOPS_IN_A_ROW {
                    swoop = false;
                    continue;
                }
                self.swoops += 1;
                self.summons_row = 0;
                break;
            }
            if self.summons_row > SUMMONS_IN_A_ROW {
                swoop = true;
                continue;
            }
            self.summons_row += 1;
            self.swoops = 0;
            if self.summons == 0 {
                swoop = true;
                continue;
            }
            self.summons -= 1;
            break;
        }
        self.velocity = [0; 2];
        if swoop {
            // `CheckTargetDirection`: Face Right is the hero to the right.
            self.facing = if s.hero[0] > s.position[0] { 1 } else { -1 };
            self.enter(Phase::SwoopAntic);
            self.play(Clip::SwoopAntic, out);
        } else {
            self.enter(Phase::SummonAntic);
            self.play(Clip::Roar, out);
        }
    }
}
fn scale(value: i32, factor: i32) -> i32 {
    psx_math::int32::mul_shr_i32(value, factor, 16)
}
/// iTween easeOutCubic at tick `t` of `n`, Q16 0..1.
fn ease_out_cubic(t: u16, n: u16) -> i32 {
    let u = ONE - (t.min(n) as i32 * ONE) / n as i32;
    ONE - scale(scale(u, u), u)
}
/// iTween easeInOutQuad at tick `t` of `n`, Q16 0..1.
fn ease_in_out_quad(t: u16, n: u16) -> i32 {
    let x = (t.min(n) as i32 * ONE) / n as i32;
    if x < ONE / 2 {
        2 * scale(x, x)
    } else {
        let u = 2 * ONE - 2 * x;
        ONE - scale(u, u) / 2
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const MARKERS: [[i32; 2]; 2] = [[3734241, 1228144], [3153920, 1014497]];
    fn senses(position: [i32; 2], hero: [i32; 2], in_range: bool) -> Senses {
        Senses { position, hero, in_range, markers: MARKERS }
    }
    const LISTEN: [i32; 4] = [-125700, -87022, 125700, -71241];
    const LAND: [i32; 2] = [48 * ONE, 14 * ONE];
    fn knight(dx: i32) -> [i32; 4] {
        let [x, y] = LAND;
        [x + dx - ONE / 4, y - 2 * ONE, x + dx + ONE / 4, y]
    }

    #[test]
    fn rescued_zote_looks_beyond_listen_range_and_returns_to_idle() {
        let mut z = RescuedZote::new(LAND);
        let left = knight(-266863 - ONE / 4);
        let right = knight(3 * ONE);
        assert!(!z.touches(left, LISTEN));
        for (hero, expected) in [
            (left, (Clip::ZoteLookLeft, 0)),
            (left, (Clip::ZoteLookLeft, 1)),
            (right, (Clip::ZoteLookRight, 0)),
            (knight(266864 + ONE / 4), (Clip::ZoteIdle, 0)),
            (left, (Clip::ZoteLookLeft, 0)),
        ] {
            z.animate(hero, false, false, false);
            assert_eq!(z.pose, expected);
        }
        z.animate(right, true, false, false); // Take Control disables Ranges during approach.
        assert_eq!(z.pose, (Clip::ZoteLookLeft, 1));
        z.animate(right, true, true, false);
        z.animate(left, true, false, false);
        assert_eq!(z.pose, (Clip::ZoteTalkL, 1));
        z.animate(left, false, false, true);
        assert_eq!(z.pose, (Clip::ZoteLookLeft, 0));
        z.animate(right, false, false, false);
        assert_eq!(z.pose, (Clip::ZoteLookRight, 0));
    }

    #[test]
    fn rescued_zote_listen_pauses_on_spawn_and_after_conversation() {
        let mut z = RescuedZote::new(LAND);
        let body = knight(-ONE);
        for ticks in [61, 30] {
            for _ in 0..ticks {
                assert!(!z.touches(body, LISTEN));
                z.animate(body, false, false, false);
            }
            assert!(z.touches(body, LISTEN));
            assert!(!z.touches(knight(3 * ONE), LISTEN));
            z.animate(body, true, true, false);
            assert_eq!(z.pose, (Clip::ZoteTalkR, 0));
            z.animate(body, false, false, true);
        }
    }

    #[test]
    fn rescue_waits_for_stand_completion_before_the_conversation() {
        assert_eq!(rescued_pose(479), (Clip::ZoteLand, 30));
        assert_eq!(rescued_pose(480), (Clip::ZoteStand, 0));
        assert_eq!(rescued_pose(514), (Clip::ZoteStand, 34));
        assert_eq!(rescued_pose(515), (Clip::ZoteIdle, 0));
    }
    #[test]
    fn it_hangs_until_hit_then_unfurls_drops_zote_and_roars_with_the_hero_locked() {
        let mut k = VengeflyKing::new(7);
        let at = [48 * ONE, 20 * ONE];
        for _ in 0..600 {
            assert!(k.tick(senses(at, [40 * ONE, 3 * ONE], true)).iter().next().is_none());
        }
        assert!(k.hanging());
        let hit = k.took_damage();
        assert!(hit.iter().any(|a| a == Action::Zote) && hit.iter().any(|a| a == Action::Play(Clip::Startle)));
        // A second hit while unfurling is not a second unfurl.
        assert!(k.took_damage().iter().next().is_none());
        let mut locked = None;
        let mut released = None;
        for t in 0..400u32 {
            for a in k.tick(senses(at, [40 * ONE, 3 * ONE], true)).iter() {
                match a {
                    Action::RoarLock(true) => locked = Some(t),
                    Action::RoarLock(false) => released = Some(t),
                    _ => {}
                }
            }
        }
        let (locked, released) = (locked.unwrap(), released.unwrap());
        // Startle 30, Intro Fly 120, the antic 20: the lock; the roar's last 55 ticks: the release.
        assert_eq!(locked, 30 + 120 + 20 - 1);
        assert_eq!(released - locked, 55);
        assert_eq!(k.phase(), Phase::Idle);
    }
    #[test]
    fn swoops_and_summons_keep_their_caps_and_ten_summons_a_fight() {
        let mut k = VengeflyKing::new(3);
        k.took_damage();
        let mut summons = 0;
        let mut row = (0u8, 0u8, None);
        for _ in 0..60 * 600 {
            let at = [48 * ONE, 20 * ONE];
            let before = k.phase();
            for a in k.tick(senses(at, [40 * ONE, 3 * ONE], true)).iter() {
                if let Action::Summon(_) = a {
                    summons += 1;
                }
            }
            if before == Phase::Idle && k.phase() != Phase::Idle {
                let swoop = k.phase() == Phase::SwoopAntic;
                row = match row {
                    (s, _, Some(true)) if swoop => (s + 1, 0, Some(true)),
                    (_, m, Some(false)) if !swoop => (0, m + 1, Some(false)),
                    _ if swoop => (1, 0, Some(true)),
                    _ => (0, 1, Some(false)),
                };
                assert!(row.1 <= 3 && (row.0 <= 4 || k.summons == 0), "{row:?}");
            }
        }
        assert!(summons <= 2 * SUMMONS as u32);
        assert_eq!(k.summons, 0);
    }
    #[test]
    fn the_swoop_dives_to_the_swoop_height_and_rises_three_and_a_half() {
        assert_eq!(ease_out_cubic(0, 48), 0);
        assert_eq!(ease_out_cubic(48, 48), ONE);
        assert_eq!(ease_in_out_quad(24, 24), ONE);
        assert_eq!(ease_in_out_quad(12, 24), ONE / 2);
    }
    #[test]
    fn the_corpse_blows_after_five_seconds() {
        let mut k = VengeflyKing::new(1);
        k.took_damage();
        k.die();
        let mut blown = 0;
        for t in 1..=400u32 {
            if k.tick(Senses::default()).iter().any(|a| a == Action::Blown) {
                blown = t;
            }
        }
        assert_eq!(blown, 300);
        assert_eq!(k.phase(), Phase::Gone);
    }
}
