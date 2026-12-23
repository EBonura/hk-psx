//! Source-derived Greenpath Moss Knight (`Moss Knight Control`).
//!
//! Every placement in the admitted scenes runs the same FSM; the only
//! serialized difference is `Dormant` (docs/MOSS_KNIGHT.md, host/moss_knight.py
//! pins both digests). The family is the Zombie Shield's (the four Shield
//! states, the Walker underneath, `IsBlockingByDirection`) with an evade, a
//! spit, a dormant start and a second slash on top.
//!
//! The controller owns its clip clock: `clip()` and `clip_tick()` are what the
//! caller draws, and every completion and trigger frame is decided here from
//! the source clip lengths (frames, fps) the recognizer proves. One `tick` is
//! 1/60 s; motion is Q16 units per second. The caller owns the gravity body,
//! terrain probes, health, recoil, the corpse and the pooled `Grass Ball`.
//!
//! Source quirks reproduced rather than repaired:
//! - `Reset` writes `invincibleFromDirection` 0 and leaves `invincible` alone,
//!   so a knight that unshields walks away blocking every nail from every side
//!   until its next lunge, evade or spit clears it.
//! - Both evade states cast their 4-unit wall ray to the left (the ray is
//!   turned by `TransformDirection`, which ignores scale, and runs before
//!   `SetScale`), whichever way the knight then dodges.
//! - The watchers' AnimationCompleted delegate is never cleared, so a Once clip
//!   that ends in a later state still sends what the last watcher asked for. A
//!   knight that has woken, struck, spat or dodged since it last unshielded
//!   therefore answers a blocked hit when the bump clip ends (10 ticks), not
//!   after `Block`'s 0.4 s Wait.
//! - `Evade Cancel` sends `After Evade`, and its SLASH transition goes to
//!   `Evade Antic`: a dodge into a wall on the slash path still dodges.
use crate::ONE;

/// `Walker::walkSpeedR` (3.5; `walkSpeedL` is its negative).
pub const WALK_SPEED: i32 = 229_376;
/// `Walker::turnPause` 1 s.
pub const TURN_COOLDOWN: u16 = 60;
/// `Shield Start`'s `Attack Pause` = RandomFloat(0.75, 1.1) s, as [lo, hi] ticks.
pub const ATTACK_PAUSE: [u16; 2] = [45, 66];
/// `Block Low`/`Block High`: Wait 0.4 s.
pub const BUMP_TICKS: u16 = 24;
/// `Shake`: Wait 1 s.
pub const SHAKE_TICKS: u16 = 60;
/// FSM `Y Adjust`: the hero is high above this much over the knight's origin.
pub const Y_ADJUST: i32 = 163_840; // 2.5
/// `Lunge1 Speed` from a Shield state, and from an evade.
pub const LUNGE: i32 = 11 * ONE;
pub const LUNGE_EVADE: i32 = 13 * ONE;
/// `Evade Speed`, away from the hero.
pub const EVADE_SPEED: i32 = 28 * ONE;
/// The evade states' RayCast2dV2 length from `Centre Point`.
pub const EVADE_RAY: i32 = 4 * ONE;
/// `Shoot`: the Grass Ball leaves with (`Spit X`, 20).
pub const SPIT_VY: i32 = 20 * ONE;
/// `Spit X` = clamp(1.1 * (hero x - x) + U(-1, 1), -15, 15).
pub const SPIT_MAX: i32 = 15 * ONE;
/// `Shot Point`, local to the knight facing left (it mirrors with him).
pub const SHOT_POINT: [i32; 2] = [-135_660, 76_677]; // (-2.07, 1.17)
/// `Rigidbody2D::gravityScale` 1 times the installed Physics2D gravity, for
/// the Grass Ball too (`Shoot` sets its scale to 1).
pub const GRAVITY: i32 = 60 * ONE;
/// HealthManager `hp`.
pub const HEALTH: i16 = 50;
/// `SendRandomEventV2` in `Attack Choice`: SLASH 0.75 (max 3 in a row),
/// JUMP BACK 0.25 (max 2 in a row), and in `Slash 2?`: FINISHED 1, RESET
/// SELF 1, max 2 each.
pub const CHOICE_MAX: [u8; 2] = [3, 2];
pub const SLASH2_MAX: [u8; 2] = [2, 2];
/// `Repeat Check`: RESET SELF 0.6 / REPEAT 0.4.
pub const REPEAT_PERCENT: u32 = 40;

/// The body clips, in the art bank's clip order (host/moss_knight.py `CLIPS`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Clip {
    Walk,
    Turn,
    Idle,
    Dormant1,
    Dormant2,
    Shake,
    Wake,
    ShieldFront,
    ShieldTop,
    ShieldFrontBump,
    ShieldTopBump,
    UnshieldFront,
    UnshieldTop,
    Slash,
    SlashQuick,
    Slash2,
    SlashEnd,
    Evade,
    Shoot,
    ShootEnd,
    LakeIdle,
}
/// The child effect sprites (`Slash Effect` at the origin, `Slash2 Effect`
/// at (-1.14, -0.59) at x scale 0.765), in the bank after the body clips.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    Slash,
    SlashQuick,
    Slash2,
}
/// Body clips, then effects: the bank's clip count.
pub const CLIPS: usize = 24;
/// (frames, fps) per bank clip, in order; `host/moss_knight.py` asserts these.
pub const CLIP_TABLE: [(u8, u8); CLIPS] = [
    (8, 12), (2, 12), (5, 12), (1, 30), (1, 30), (2, 12), (5, 12), (11, 24), (5, 12), (2, 12),
    (2, 12), (2, 12), (2, 12), (21, 18), (10, 15), (29, 24), (5, 12), (7, 15), (10, 12), (2, 12),
    (6, 12), (18, 18), (10, 15), (14, 24),
];
impl Effect {
    pub const fn bank_clip(self) -> usize {
        21 + self as usize
    }
}

/// `invincibleFromDirection` and its cardinal table (HealthManager
/// `IsBlockingByDirection`, read from the IL): bit c set = cardinal c blocked.
/// 0 right-travelling, 1 up, 2 left-travelling, 3 down.
const fn blocked_cardinals(direction: u8) -> u8 {
    let mut bits = 0;
    if matches!(direction, 1 | 5 | 8 | 10) {
        bits |= 1;
    }
    if matches!(direction, 2 | 5 | 6 | 7 | 8 | 9) {
        bits |= 2;
    }
    if matches!(direction, 3 | 6 | 9 | 11) {
        bits |= 4;
    }
    if matches!(direction, 4 | 7 | 8 | 9 | 10 | 11) {
        bits |= 8;
    }
    bits
}
const DIR_TOP: u8 = 4;
const DIR_LEFT_LOW: u8 = 5;
const DIR_RIGHT_LOW: u8 = 6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// `Sleep`: dormant, invincible, harmless, collider off, kinematic.
    Sleep,
    Shake,
    Waking,
    /// Lake holds its first position until sight, damage or recoil.
    Lake,
    /// State 1 waits a frame before Action Track enters Shield Start.
    LakeAlert,
    /// The Walker, before the camera reaches its start range.
    Waiting,
    Walking,
    Turning,
    /// One of the four Shield states: (high, right).
    Shield { high: bool, right: bool },
    Block { high: bool },
    Unshield { high: bool },
    /// Attack 1 Antic .. Attack 1 End, by step 0..4.
    Attack1 { step: u8 },
    /// Attack 2 Antic .. Attack 2 End, by step 0..2.
    Attack2 { step: u8 },
    SlashEnd,
    /// Evade Antic (0), Evade (1), Evade End (2).
    Evade { step: u8 },
    /// Shoot Antic (0), Shoot (1), Shot End (2).
    Shoot { step: u8 },
    Dead,
}
/// `After Evade`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum After {
    Slash,
    Spit,
}
/// Sampled once per tick.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Senses {
    pub camera_in_start_range: bool,
    pub position: [i32; 2],
    pub hero: [i32; 2],
    pub in_attack_range: bool,
    pub in_evade_range: bool,
    pub in_spit_range: bool,
    /// `Alert Range New`, the Walker's `alertRange`.
    pub in_alert_range: bool,
    /// `LineOfSightDetector.CanSeeHero`: in any of its four ranges, clear sight.
    pub can_see_hero: bool,
    pub wall: bool,
    pub floor_ahead: bool,
    /// The evade ray: terrain within `EVADE_RAY` to the left of `Centre Point`.
    pub wall_left: bool,
    /// `WAKE` this tick (Wake Range entered, or a Wake Box strike within 8).
    pub wake: bool,
}
/// One `Grass Ball` the knight fired this tick: spawn offset (already mirrored)
/// and velocity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spit {
    pub offset: [i32; 2],
    pub velocity: [i32; 2],
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MossKnight {
    phase: Phase,
    facing: i8,
    turning_facing: i8,
    invincible: bool,
    direction: u8,
    clip: Clip,
    effect: Option<Effect>,
    /// `SlashQuick` rather than `Slash` for the next Attack 1.
    quick: bool,
    after: After,
    /// `SendRandomEventV2` tracking ints: Attack Choice (SLASH, JUMP BACK) and
    /// Slash 2? (FINISHED, RESET SELF).
    choice: [u8; 2],
    slash2: [u8; 2],
    shot_repeats: i8,
    hitbox: u8,
    pending_spit: bool,
    shake: bool,
    /// The last watcher left `FINISHED` on the animator (`Unshield` leaves `RESET SELF`).
    finishes: bool,
    turn_cooldown: u16,
    wait: u16,
    clip_tick: u16,
    effect_tick: u16,
    lunge: i32,
    evade_speed: i32,
    spit_x: i32,
    vx: i32,
    rng: u32,
}
impl MossKnight {
    /// `facing` is the placement's transform mirror (`rightScale` -1: an
    /// unmirrored placement faces left, -1). `dormant` is the FSM bool.
    pub fn new(seed: u32, facing: i8, dormant: bool) -> Self {
        let mut k = Self {
            phase: Phase::Waiting,
            facing,
            turning_facing: facing,
            invincible: false,
            direction: 0,
            clip: Clip::Idle,
            effect: None,
            quick: false,
            after: After::Slash,
            choice: [0; 2],
            slash2: [0; 2],
            shot_repeats: 0,
            hitbox: 0,
            pending_spit: false,
            shake: false,
            finishes: false,
            turn_cooldown: 0,
            wait: 0,
            clip_tick: 0,
            effect_tick: 0,
            lunge: 0,
            evade_speed: 0,
            spit_x: 0,
            vx: 0,
            rng: seed | 1,
        };
        if dormant {
            // `Sleep`: SetInvincible(true, 0), PreventInvincibleEffect, damage 0,
            // collider off, kinematic, `Dormant 1` or `Dormant 2` at even odds.
            k.phase = Phase::Sleep;
            k.invincible = true;
            k.direction = 0;
            let second = k.random() & 1 != 0;
            k.play(if second { Clip::Dormant2 } else { Clip::Dormant1 });
        }
        k
    }
    pub fn watch_lake(&mut self) {
        self.phase = Phase::Lake;
        self.facing = -1;
        self.vx = 0;
        self.play(Clip::LakeIdle);
    }
    pub fn phase(&self) -> Phase {
        self.phase
    }
    pub fn facing(&self) -> i32 {
        self.facing as i32
    }
    pub fn velocity_x(&self) -> i32 {
        self.vx
    }
    pub fn clip(&self) -> Clip {
        self.clip
    }
    pub fn clip_tick(&self) -> u32 {
        self.clip_tick as u32
    }
    /// The effect child's clip and its clock, while one plays.
    pub fn effect(&self) -> Option<(Effect, u32)> {
        let effect = self.effect?;
        let (frames, fps) = CLIP_TABLE[effect.bank_clip()];
        (self.effect_tick as u32 * fps as u32 <= frames as u32 * 60).then_some((effect, self.effect_tick as u32))
    }
    /// `Slash Hitbox` (1) or `Slash2 Hitbox` (2) while one is switched on.
    pub fn hitbox(&self) -> u8 {
        self.hitbox
    }
    /// Asleep: no collider, no contact damage, the Wake Box takes the nail.
    pub fn asleep(&self) -> bool {
        self.phase == Phase::Sleep
    }
    /// From `Sleep` until `Wake` switches the collider and damage back on.
    pub fn dormant(&self) -> bool {
        matches!(self.phase, Phase::Sleep | Phase::Shake)
    }
    pub fn invincible(&self) -> bool {
        self.invincible
    }
    /// `IsBlockingByDirection(cardinal, attackType)`. A spell is never blocked
    /// once `Wake` has tagged him `Spell Vulnerable`.
    pub fn blocks(&self, cardinal: u8, spell: bool) -> bool {
        if spell && !self.dormant() {
            return false;
        }
        if !self.invincible {
            return false;
        }
        self.direction == 0 || blocked_cardinals(self.direction) & (1 << (cardinal & 3)) != 0
    }
    /// The `Grass Ball` this tick fired, once.
    pub fn take_spit(&mut self) -> Option<Spit> {
        if !core::mem::take(&mut self.pending_spit) {
            return None;
        }
        Some(Spit {
            offset: [-self.facing as i32 * SHOT_POINT[0], SHOT_POINT[1]],
            velocity: [self.spit_x, SPIT_VY],
        })
    }
    /// `Wake`'s camera `EnemyKillShake`, once.
    pub fn take_shake(&mut self) -> bool {
        core::mem::take(&mut self.shake)
    }
    fn random(&mut self) -> u32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 17;
        self.rng ^= self.rng << 5;
        self.rng
    }
    /// U(lo, hi) inclusive.
    fn uniform(&mut self, lo: i32, hi: i32) -> i32 {
        lo + (self.random() % (hi - lo + 1) as u32) as i32
    }
    fn play(&mut self, clip: Clip) {
        self.clip = clip;
        self.clip_tick = 0;
        if matches!(clip, Clip::UnshieldFront | Clip::UnshieldTop) {
            self.finishes = false;
        } else if matches!(
            clip,
            Clip::Wake | Clip::Slash | Clip::SlashQuick | Clip::Slash2 | Clip::SlashEnd | Clip::Evade | Clip::Shoot | Clip::ShootEnd
        ) {
            self.finishes = true;
        }
    }
    fn play_effect(&mut self, effect: Effect) {
        self.effect = Some(effect);
        self.effect_tick = 0;
    }
    /// The current clip has played to its end (Once clips; loops never do).
    fn complete(&self) -> bool {
        let (frames, fps) = CLIP_TABLE[self.clip as usize];
        self.clip_tick as u32 * fps as u32 >= frames as u32 * 60
    }
    /// tk2d has shown frame `frame` of the current clip (its trigger fired).
    fn reached(&self, frame: u8) -> bool {
        let (_, fps) = CLIP_TABLE[self.clip as usize];
        self.clip_tick as u32 * fps as u32 >= frame as u32 * 60
    }
    pub fn die(&mut self) {
        self.phase = Phase::Dead;
        self.invincible = false;
        self.hitbox = 0;
        self.effect = None;
        self.vx = 0;
    }
    /// `HealthManager.Invincible`'s BLOCKED HIT: only the Shield states move.
    pub fn blocked_hit(&mut self) {
        if let Phase::Shield { high, .. } = self.phase {
            self.phase = Phase::Block { high };
            self.wait = BUMP_TICKS;
            self.play(if high { Clip::ShieldTopBump } else { Clip::ShieldFrontBump });
        }
    }
    /// `BATTLE START` (or `WAKE`): `Sleep` -> `Shake`.
    pub fn wake(&mut self) {
        if self.phase == Phase::Sleep {
            self.phase = Phase::Shake;
            self.wait = SHAKE_TICKS;
            self.play(Clip::Shake);
        }
    }
    fn begin_walking(&mut self) {
        self.phase = Phase::Walking;
        self.play(Clip::Walk);
        self.vx = self.facing as i32 * WALK_SPEED;
    }
    /// `Reset`: SetInvincible(dir 0), StartWalker (and its ClearTurnCooldown),
    /// FINISHED -> `Detect` on the same frame.
    fn reset(&mut self, senses: Senses) {
        self.direction = 0;
        self.hitbox = 0;
        self.begin_walking();
        self.turn_cooldown = 0;
        self.detect(senses);
    }
    /// `Detect`, every frame beside the Walker, in its action order.
    fn detect(&mut self, senses: Senses) {
        if senses.in_spit_range {
            self.set_repeater(senses);
        } else if senses.in_evade_range {
            self.evade_hero(senses);
        } else if senses.can_see_hero && senses.in_attack_range {
            self.shield_start(senses);
        }
    }
    fn shield_start(&mut self, senses: Senses) {
        self.wait = self.uniform(ATTACK_PAUSE[0] as i32, ATTACK_PAUSE[1] as i32) as u16;
        self.vx = 0;
        self.invincible = true;
        let (high, right) = Self::aim(senses);
        self.raise(high, right);
    }
    fn aim(senses: Senses) -> (bool, bool) {
        (senses.hero[1] > senses.position[1] + Y_ADJUST, senses.hero[0] > senses.position[0])
    }
    fn raise(&mut self, high: bool, right: bool) {
        self.phase = Phase::Shield { high, right };
        self.direction = if high {
            DIR_TOP
        } else if right {
            DIR_RIGHT_LOW
        } else {
            DIR_LEFT_LOW
        };
        self.facing = if right { 1 } else { -1 };
        self.turning_facing = self.facing;
        self.lunge = self.facing as i32 * LUNGE;
        self.play(if high { Clip::ShieldTop } else { Clip::ShieldFront });
    }
    /// `Low Block Direction` of the side the knight faces.
    fn low_block(&self) -> u8 {
        if self.facing > 0 {
            DIR_RIGHT_LOW
        } else {
            DIR_LEFT_LOW
        }
    }
    /// `Attack Choice`: vx 0, `Slash Animation` = Slash, then SLASH or JUMP BACK.
    fn attack_choice(&mut self, senses: Senses) {
        self.vx = 0;
        self.quick = false;
        let pick = Self::pick(&mut self.rng, &mut self.choice, CHOICE_MAX, 75);
        if pick == 0 {
            self.attack1();
        } else {
            // `After Evade Choice`: SPIT or (CANCEL, then) SLASH at even odds.
            self.after = if self.random() & 1 == 0 { After::Spit } else { After::Slash };
            self.evade_check(senses);
        }
    }
    /// SendRandomEventV2 over two events: `percent` for the first. A pick whose
    /// tracking int has reached its max is drawn again.
    fn pick(rng: &mut u32, tracking: &mut [u8; 2], max: [u8; 2], percent: u32) -> usize {
        loop {
            *rng ^= *rng << 13;
            *rng ^= *rng >> 17;
            *rng ^= *rng << 5;
            let pick = if *rng % 100 < percent { 0 } else { 1 };
            if tracking[pick] >= max[pick] {
                continue;
            }
            let count = tracking[pick] + 1;
            *tracking = [0; 2];
            tracking[pick] = count;
            return pick;
        }
    }
    fn attack1(&mut self) {
        self.phase = Phase::Attack1 { step: 0 };
        self.direction = self.low_block();
        if self.quick {
            self.play(Clip::SlashQuick);
            self.play_effect(Effect::SlashQuick);
        } else {
            self.play(Clip::Slash);
            self.play_effect(Effect::Slash);
        }
    }
    /// Trigger frames of `Slash` and `Slash Quick`.
    fn slash_triggers(&self) -> [u8; 4] {
        if self.clip == Clip::SlashQuick {
            [5, 6, 7, 8]
        } else {
            [13, 14, 15, 16]
        }
    }
    /// `Evade Hero` (global EVADE): StopWalker, `After Evade` SLASH, quick slash.
    fn evade_hero(&mut self, senses: Senses) {
        self.after = After::Slash;
        self.quick = true;
        self.evade_check(senses);
    }
    /// `Evade Check` and, on the same frame, `Evade Left`/`Evade Right`.
    fn evade_check(&mut self, senses: Senses) {
        self.vx = 0;
        self.invincible = false;
        self.play(Clip::Evade);
        self.phase = Phase::Evade { step: 0 };
        if senses.wall_left {
            // CANCEL -> `Evade Cancel`: SPIT -> Attack 1 Antic, SLASH -> Evade Antic.
            if self.after == After::Spit {
                self.attack1();
            }
            return;
        }
        let hero_left = senses.hero[0] < senses.position[0];
        let toward = if hero_left { -1 } else { 1 };
        self.facing = toward;
        self.turning_facing = toward;
        self.evade_speed = -toward as i32 * EVADE_SPEED;
        self.lunge = toward as i32 * LUNGE_EVADE;
    }
    /// `Set Repeater` then `Shoot Check`.
    fn set_repeater(&mut self, senses: Senses) {
        self.vx = 0;
        self.shot_repeats = 2;
        self.shoot_check(senses);
    }
    /// `Shoot Check` -> `Shoot Left/Right` -> `Shoot Antic` on one frame.
    fn shoot_check(&mut self, senses: Senses) {
        self.invincible = false;
        self.shot_repeats -= 1;
        self.play(Clip::Shoot);
        self.facing = if senses.hero[0] > senses.position[0] { 1 } else { -1 };
        self.turning_facing = self.facing;
        self.phase = Phase::Shoot { step: 0 };
        // `Spit X` = 1.1 * (hero x - x) + U(-1, 1), clamped to 15.
        let dx = senses.hero[0] - senses.position[0];
        let jitter = self.uniform(-ONE, ONE);
        let x = dx + dx / 10 + jitter;
        self.spit_x = x.clamp(-SPIT_MAX, SPIT_MAX);
    }
    pub fn tick(&mut self, senses: Senses) -> &mut Self {
        if self.phase == Phase::Dead {
            return self;
        }
        self.clip_tick = self.clip_tick.saturating_add(1);
        self.effect_tick = self.effect_tick.saturating_add(1);
        self.turn_cooldown = self.turn_cooldown.saturating_sub(1);
        match self.phase {
            Phase::Sleep => {
                if senses.wake {
                    self.wake();
                }
            }
            Phase::Shake => {
                self.wait -= 1;
                if self.wait == 0 {
                    // `Wake`: tag Spell Vulnerable, EnemyKillShake, SetInvincible(false, 0),
                    // damage 1, collider on, dynamic.
                    self.phase = Phase::Waking;
                    self.invincible = false;
                    self.direction = 0;
                    self.shake = true;
                    self.play(Clip::Wake);
                }
            }
            Phase::Waking => {
                if self.complete() {
                    self.reset(senses);
                }
            }
            Phase::Lake => {
                if senses.wake {
                    self.phase = Phase::LakeAlert;
                }
            }
            Phase::LakeAlert => self.shield_start(senses),
            Phase::Waiting => {
                if senses.camera_in_start_range {
                    self.begin_walking();
                }
                self.detect(senses);
            }
            Phase::Walking => {
                self.update_walking(senses);
                if matches!(self.phase, Phase::Walking | Phase::Turning) {
                    self.detect(senses);
                }
            }
            Phase::Turning => {
                self.vx = 0;
                if self.complete() {
                    self.facing = self.turning_facing;
                    self.begin_walking();
                }
                self.detect(senses);
            }
            Phase::Shield { high, right } => self.update_shield(senses, high, right),
            Phase::Block { .. } => {
                self.wait -= 1;
                if self.wait == 0 || (self.finishes && self.complete()) {
                    self.attack_choice(senses);
                }
            }
            Phase::Unshield { .. } => {
                if self.complete() {
                    self.reset(senses);
                }
            }
            Phase::Attack1 { step } => self.update_attack1(senses, step),
            Phase::Attack2 { step } => match step {
                0 if self.reached(10) => {
                    self.phase = Phase::Attack2 { step: 1 };
                    self.hitbox = 2;
                    self.vx = self.lunge;
                }
                1 if self.reached(11) => {
                    self.phase = Phase::Attack2 { step: 2 };
                    self.hitbox = 0;
                    self.vx = 0;
                }
                2 if self.complete() => self.reset(senses),
                _ => {}
            },
            Phase::SlashEnd => {
                if self.complete() {
                    self.reset(senses);
                }
            }
            Phase::Evade { step } => match step {
                0 if self.reached(2) => {
                    self.phase = Phase::Evade { step: 1 };
                    self.vx = self.evade_speed;
                }
                1 if self.reached(5) => {
                    self.phase = Phase::Evade { step: 2 };
                    self.vx = 0;
                }
                2 if self.complete() => {
                    // `Evade Move Check`.
                    if self.after == After::Spit {
                        self.set_repeater(senses);
                    } else {
                        self.attack1();
                    }
                }
                _ => {}
            },
            Phase::Shoot { step } => match step {
                0 if self.reached(6) => {
                    self.phase = Phase::Shoot { step: 1 };
                    self.pending_spit = true;
                }
                1 if self.complete() => {
                    // `Repeat Check`.
                    if self.shot_repeats > 0 && self.random() % 100 < REPEAT_PERCENT {
                        self.shoot_check(senses);
                    } else {
                        self.phase = Phase::Shoot { step: 2 };
                        self.play(Clip::ShootEnd);
                    }
                }
                2 if self.complete() => self.reset(senses),
                _ => {}
            },
            Phase::Dead => {}
        }
        self
    }
    /// `Walker::UpdateWalking`: wall, then the hero behind a knight that sees
    /// him in its alert range, then a missing floor.
    fn update_walking(&mut self, senses: Senses) {
        if self.turn_cooldown == 0 {
            let hero_behind = (senses.hero[0] > senses.position[0]) != (self.facing > 0);
            if senses.wall || (hero_behind && senses.can_see_hero && senses.in_alert_range) || !senses.floor_ahead {
                self.phase = Phase::Turning;
                self.turning_facing = -self.facing;
                self.turn_cooldown = TURN_COOLDOWN;
                self.vx = 0;
                self.play(Clip::Turn);
                return;
            }
        }
        self.vx = self.facing as i32 * WALK_SPEED;
    }
    fn update_shield(&mut self, senses: Senses, high: bool, right: bool) {
        let (want_high, want_right) = Self::aim(senses);
        if (want_high, want_right) != (high, right) {
            self.raise(want_high, want_right);
        }
        self.wait = self.wait.saturating_sub(1);
        if self.wait == 0 {
            // COUNTER END.
            self.attack_choice(senses);
            return;
        }
        if !(senses.in_attack_range && senses.can_see_hero) {
            let high = matches!(self.phase, Phase::Shield { high: true, .. });
            self.phase = Phase::Unshield { high };
            self.play(if high { Clip::UnshieldTop } else { Clip::UnshieldFront });
            return;
        }
        if senses.in_evade_range {
            self.evade_hero(senses);
        }
    }
    fn update_attack1(&mut self, senses: Senses, step: u8) {
        let triggers = self.slash_triggers();
        match step {
            0..=3 if self.reached(triggers[step as usize]) => {
                self.phase = Phase::Attack1 { step: step + 1 };
                match step {
                    0 => {
                        self.invincible = false;
                        self.vx = self.lunge;
                    }
                    1 => self.hitbox = 1,
                    2 => self.hitbox = 0,
                    _ => self.vx = 0,
                }
            }
            4 if self.complete() => {
                // `Slash 2?`: a hero behind him ends the chain.
                let hero_right = senses.hero[0] > senses.position[0];
                if hero_right != (self.facing > 0) {
                    self.slash_end();
                } else if Self::pick(&mut self.rng, &mut self.slash2, SLASH2_MAX, 50) == 0 {
                    self.phase = Phase::Attack2 { step: 0 };
                    self.play(Clip::Slash2);
                    self.play_effect(Effect::Slash2);
                } else {
                    self.slash_end();
                }
            }
            _ => {}
        }
    }
    fn slash_end(&mut self) {
        self.phase = Phase::SlashEnd;
        self.play(Clip::SlashEnd);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn awake() -> MossKnight {
        let mut k = MossKnight::new(7, -1, false);
        k.tick(Senses { camera_in_start_range: true, floor_ahead: true, ..Senses::default() });
        assert_eq!(k.phase(), Phase::Walking);
        k
    }
    #[test]
    fn lake_ignores_walk_and_attack_until_woken_then_shields_on_the_next_frame() {
        let mut k = awake();
        k.watch_lake();
        let mut view = seen([-ONE, 0]);
        for _ in 0..120 {
            k.tick(view);
            assert_eq!((k.phase(), k.facing(), k.velocity_x(), k.clip()), (Phase::Lake, -1, 0, Clip::LakeIdle));
            assert!(!k.invincible());
        }
        view.wake = true;
        k.tick(view);
        assert_eq!(k.phase(), Phase::LakeAlert);
        view.wake = false;
        view.hero = [ONE, 3 * ONE];
        k.tick(view);
        assert_eq!(k.phase(), Phase::Shield { high: true, right: true });
        assert!(k.invincible());
    }

    fn seen(hero: [i32; 2]) -> Senses {
        Senses {
            camera_in_start_range: true,
            floor_ahead: true,
            hero,
            in_attack_range: true,
            in_alert_range: true,
            can_see_hero: true,
            ..Senses::default()
        }
    }
    fn run(k: &mut MossKnight, s: Senses, ticks: usize) {
        for _ in 0..ticks {
            k.tick(s);
        }
    }

    #[test]
    fn walks_left_at_three_and_a_half_and_never_idles() {
        let mut k = awake();
        let s = Senses { camera_in_start_range: true, floor_ahead: true, ..Senses::default() };
        run(&mut k, s, 600);
        assert_eq!(k.phase(), Phase::Walking);
        assert_eq!(k.velocity_x(), -WALK_SPEED);
    }

    #[test]
    fn a_dormant_knight_blocks_everything_until_battle_start_then_shakes_and_wakes() {
        let mut k = MossKnight::new(3, -1, true);
        assert!(k.asleep());
        assert!(matches!(k.clip(), Clip::Dormant1 | Clip::Dormant2));
        for c in 0..4 {
            assert!(k.blocks(c, false));
            assert!(k.blocks(c, true), "Untagged while asleep: a spell is blocked too");
        }
        run(&mut k, Senses::default(), 300);
        assert!(k.asleep());
        k.wake();
        assert_eq!(k.phase(), Phase::Shake);
        run(&mut k, Senses::default(), SHAKE_TICKS as usize);
        assert_eq!(k.phase(), Phase::Waking);
        assert!(k.take_shake());
        assert!(!k.invincible());
        run(&mut k, Senses { floor_ahead: true, ..Senses::default() }, 25);
        assert_eq!(k.phase(), Phase::Walking);
    }

    #[test]
    fn the_shield_faces_the_hero_and_blocks_his_side_and_up_slashes() {
        let mut k = awake();
        k.tick(seen([3 * ONE, 0]));
        assert_eq!(k.phase(), Phase::Shield { high: false, right: true });
        assert_eq!(k.facing(), 1);
        assert!(k.blocks(2, false) && k.blocks(1, false));
        assert!(!k.blocks(0, false) && !k.blocks(3, false));
        k.tick(seen([3 * ONE, 3 * ONE]));
        assert_eq!(k.phase(), Phase::Shield { high: true, right: true });
        assert!(k.blocks(3, false), "the top shield takes the pogo");
        assert!(!k.blocks(2, false), "and a side slash hits him");
        assert!(!k.blocks(2, true));
    }

    #[test]
    fn a_blocked_hit_bumps_then_attacks() {
        let mut k = awake();
        let s = seen([3 * ONE, 0]);
        k.tick(s);
        k.blocked_hit();
        assert_eq!(k.phase(), Phase::Block { high: false });
        run(&mut k, s, BUMP_TICKS as usize);
        assert!(matches!(k.phase(), Phase::Attack1 { .. } | Phase::Evade { .. } | Phase::Shoot { .. }));
    }

    #[test]
    fn a_watcher_left_on_the_animator_ends_the_bump_with_its_clip() {
        let s = seen([3 * ONE, 0]);
        for (last, ticks) in [(Clip::Walk, BUMP_TICKS), (Clip::SlashEnd, 10), (Clip::Wake, 10), (Clip::UnshieldTop, BUMP_TICKS)] {
            let mut k = awake();
            k.play(last);
            k.tick(s);
            k.blocked_hit();
            run(&mut k, s, ticks as usize - 1);
            assert!(matches!(k.phase(), Phase::Block { .. }), "{last:?}");
            k.tick(s);
            assert!(!matches!(k.phase(), Phase::Block { .. }), "{last:?}");
        }
    }

    #[test]
    fn the_slash_lunges_at_its_trigger_frames_and_its_hitbox_is_brief() {
        let mut k = awake();
        let s = seen([3 * ONE, 0]);
        k.tick(s);
        k.attack1();
        assert!(k.invincible(), "the antic keeps the shield up");
        let mut on = 0;
        let mut lunged = false;
        for _ in 0..70 {
            k.tick(s);
            on += (k.hitbox() == 1) as u32;
            lunged |= k.velocity_x() == LUNGE;
        }
        assert!(lunged && !k.invincible());
        assert!((3..=4).contains(&on), "Slash Hitbox on from trigger 15 to 16: {on}");
        assert!(matches!(k.phase(), Phase::Attack2 { .. } | Phase::SlashEnd));
    }

    #[test]
    fn the_unshield_keeps_the_guard_up_as_the_source_does() {
        let mut k = awake();
        k.tick(seen([3 * ONE, 0]));
        let gone = Senses { camera_in_start_range: true, floor_ahead: true, hero: [3 * ONE, 0], ..Senses::default() };
        k.tick(gone);
        assert!(matches!(k.phase(), Phase::Unshield { .. }));
        run(&mut k, gone, 10);
        assert_eq!(k.phase(), Phase::Walking);
        assert!(k.invincible());
        for c in 0..4 {
            assert!(k.blocks(c, false), "Reset: direction 0 blocks every cardinal");
        }
        assert!(!k.blocks(0, true), "but a spell goes through");
    }

    #[test]
    fn spit_range_fires_one_or_two_grass_balls_at_the_hero() {
        let mut k = awake();
        let s = Senses { in_spit_range: true, hero: [-12 * ONE, 0], camera_in_start_range: true, floor_ahead: true, ..Senses::default() };
        k.tick(s);
        assert_eq!(k.phase(), Phase::Shoot { step: 0 });
        let mut balls = 0;
        for _ in 0..200 {
            k.tick(Senses { in_spit_range: false, ..s });
            if let Some(spit) = k.take_spit() {
                balls += 1;
                assert!(spit.velocity[0] < 0 && spit.velocity[0] >= -SPIT_MAX);
                assert_eq!(spit.velocity[1], SPIT_VY);
                assert_eq!(spit.offset[0], SHOT_POINT[0], "facing left, the Shot Point as authored");
            }
        }
        assert!((1..=2).contains(&balls));
    }

    #[test]
    fn evade_dodges_away_unless_a_wall_is_to_his_left() {
        let mut k = awake();
        let s = Senses { in_evade_range: true, hero: [ONE, 2 * ONE], camera_in_start_range: true, floor_ahead: true, ..Senses::default() };
        k.tick(s);
        assert_eq!(k.phase(), Phase::Evade { step: 0 });
        assert_eq!(k.facing(), 1, "faces the hero");
        run(&mut k, Senses { in_evade_range: false, ..s }, 9);
        assert_eq!(k.velocity_x(), -EVADE_SPEED);
        let mut k = awake();
        k.tick(Senses { wall_left: true, ..s });
        assert_eq!(k.phase(), Phase::Evade { step: 0 }, "SLASH after a cancel still evades");
    }
}
