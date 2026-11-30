//! Source-derived Hollow Shade `Shade Control` FSM: alert, chase, the
//! Position approach and the lunging Slash, the Shadow Ball it casts when the
//! Knight died owning Vengeful Spirit, the Max Roam retreat and the death
//! sequence. Evidence: .hkpsx/shade/CONTRACT.md and host/shade.py's audit.
//!
//! The caller owns physics (gravity-free dynamic body), the alert circle and
//! line of sight, Recoil, hits, the Shadow Ball's flight, the Geo pool and the
//! soul limiter. `Spells` is what `Init` reads from PlayerData
//! (`shadeFireballLevel` and `shadeMP`). The Quake and Scream branches are
//! gated on `shadeQuakeLevel` and `shadeScreamLevel`, which no first-part run
//! can raise above 0 (host/shade.py proves each gate), so `Quake?`, `Scream?`
//! and `Q Other?`'s Will Quake and Will Scream always fall through here. The
//! source rolls `SendRandomEvent` in Attack Choice whether or not FIREBALL can
//! lead anywhere; here the roll is drawn only when it can, so a Shade without
//! a cast draws exactly what it drew before. The source 50 Hz fixed steps run
//! from an accumulator inside the 60 Hz tick.
use crate::buzz::{clamp, distance_fly_height};
use crate::ONE;

pub const ALERT_RADIUS: i32 = 476448; // 7.27
pub const CHASE_SPEED_MAX: i32 = 4 * ONE;
pub const CHASE_ACCELERATION: i32 = 13107; // .2 per fixed step
/// ChaseObjectV2 AddForce 8 at the source 0.02 fixed step, mass 1.
pub const CHASE_FORCE: i32 = 10486;
pub const POSITION_DISTANCE: i32 = 3 * ONE;
pub const SLASH_RANGE: i32 = 5 * ONE;
pub const SAME_Y_TOLERANCE: i32 = 13107; // .2
pub const MAX_ROAM: i32 = 25 * ONE;
pub const LUNGE_SPEED: i32 = 8 * ONE;
pub const STARTLE_TICKS: u16 = 35; // 7 frames at 12 fps
pub const FLY_WAIT_MIN: u16 = 60; // WaitRandom 1..2 s
pub const FLY_WAIT_SPAN: u16 = 60;
pub const POSITION_TIMEOUT: u16 = 360; // Wait 6
pub const SLASH_ANTIC_TICKS: u16 = 30; // 6 frames at 12 fps
pub const SLASH_TICKS: u16 = 5; // Wait .083
pub const SLASH_BOX_TICKS: u16 = 1; // Slash (2 at 24 fps) has already completed
pub const SLASH_CD_TICKS: u16 = 10; // 2 frames at 12 fps
pub const RETREAT_START_TICKS: u16 = 26; // 7 frames at 16 fps
pub const RETREAT_TICKS: u16 = 60; // iTweenMoveTo time 1, easeInOutCubic
pub const RETREAT_END_TICKS: u16 = 26;
pub const DEATH_START_TICKS: u16 = 30; // Wait .5
pub const DEATH_TICKS: u16 = 45; // Death, 12 frames at 16 fps
pub const DECELERATION: i32 = 55706; // Decelerate .85 retained per fixed step
/// Attack Choice: FIREBALL at weight .2 against SLASH at .8.
pub const FIREBALL_ODDS: u32 = 5;
/// Fireball Pos: DistanceFly 12 (speed 4, acceleration .2, level with the hero);
/// ATTACK when the distance is within 1 of 12 and level, or after Wait 3.
pub const FIREBALL_DISTANCE: i32 = 12 * ONE;
pub const FIREBALL_TOLERANCE: i32 = ONE;
pub const FIREBALL_POS_TIMEOUT: u16 = 180;
/// Cast Antic: X and Y Speed times .8 per fixed step, Wait .5.
pub const CAST_ANTIC_TICKS: u16 = 30;
pub const CAST_ANTIC_DECEL: i32 = 52429;
/// Left 2 / Right 2: `X Speed` 10 away from the side the Shade faces; Charge Wait .25.
pub const CAST_RECOIL: i32 = 10 * ONE;
pub const CHARGE_WAIT_TICKS: u16 = 15;
/// Cast then Decel until the Cast clip (8 frames at 12 fps) completes, speed
/// times .9 per fixed step; Cast itself lasts one frame (NextFrameEvent).
pub const CAST_TICKS: u16 = 40;
pub const CAST_DECEL: i32 = 58982;
/// Cooldown: the same .9, Wait .25.
pub const COOLDOWN_TICKS: u16 = 15;
/// The Shadow Ball: Shoot R / Shoot L SetVelocity2d 20; `Shadow ball` Wait 1,
/// then Fade plays Fireball End (4 frames at 24 fps) without slowing it.
pub const BALL_SPEED: i32 = 20 * ONE;
pub const BALL_TICKS: u16 = 60;
pub const BALL_END_TICKS: u16 = 10;
/// Shade Cast Ring (Left 2 / Right 2's CreateObject): Cast Ring, 8 frames at 20 fps,
/// then DeactivateAfter2dtkAnimation.
pub const RING_TICKS: u16 = 24;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Idle,
    Startle,
    Fly,
    Position,
    SlashAntic,
    /// The damage box is live for exactly this phase.
    Slash,
    SlashBox,
    SlashCd,
    /// Sp Check's CAST: Fireball Pos, Cast Antic, Cast Charge's Charge Wait,
    /// Cast with Decel, Cooldown.
    FireballPos,
    CastAntic,
    ChargeWait,
    Cast,
    Cooldown,
    RetreatStart,
    Retreat,
    RetreatEnd,
    DeathStart,
    Death,
    /// Removed; the caller drops the Shade.
    Gone,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Clip {
    Idle,
    Startle,
    Fly,
    TurnToFly,
    SlashAntic,
    Slash,
    SlashCd,
    CastAntic,
    CastCharge,
    Cast,
    RetreatStart,
    RetreatEnd,
    DeathStart,
    Death,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Velocity([i32; 2]),
    /// Retreat's iTween path, as a straight interpolation to the start.
    MoveTo([i32; 2]),
    Play(Clip, u32),
    Facing(i32),
    /// The Slash child's polygon collider and its Slash Effect clip.
    SlashOn,
    SlashOff,
    /// Left 2 / Right 2: a Shade Cast Ring at the Shade, mirrored with its facing.
    Ring,
    /// Shoot R (1) or Shoot L (-1): a Shadow Ball leaves the Shade's position.
    Shoot(i32),
    /// Cast's `AverageShake` to the camera.
    Shake,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Actions {
    // Fly's worst tick: its velocity, a turn (Facing and TurnToFly) and the
    // retreat's clip and SlashOff.
    values: [Option<Action>; 5],
    count: u8,
}
impl Actions {
    const fn new() -> Self {
        Self {
            values: [None; 5],
            count: 0,
        }
    }
    fn push(&mut self, action: Action) {
        self.values[self.count as usize] = Some(action);
        self.count += 1;
    }
    pub fn iter(&self) -> impl Iterator<Item = Action> + '_ {
        self.values[..self.count as usize]
            .iter()
            .map(|a| a.unwrap())
    }
}
/// What `Init` reads from PlayerData: `shadeFireballLevel` (the Knight's
/// `fireballLevel` at death) and `shadeMP`, the casts it has (one, plus one per
/// 33 SOUL of `MPReserveMax`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Spells {
    pub fireball: u8,
    pub mp: u8,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Senses {
    pub position: [i32; 2],
    pub hero: [i32; 2],
    /// Inside the 7.27 alert circle AND an unobstructed line of sight.
    pub can_see_hero: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shade {
    phase: Phase,
    velocity: [i32; 2],
    start: [i32; 2],
    retreat_from: [i32; 2],
    timer: u16,
    facing: i32,
    fixed_accumulator: u8,
    spells: Spells,
    /// The FSM's `X Speed` from Left 2 / Right 2, which Cast sets as the velocity.
    cast_speed: i32,
    rng: u32,
}
impl Shade {
    /// `start` is the spawn position, which Max Roam measures against.
    pub fn new(start: [i32; 2], seed: u32, spells: Spells) -> Self {
        Self {
            phase: Phase::Idle,
            velocity: [0; 2],
            start,
            retreat_from: start,
            timer: 0,
            facing: -1,
            fixed_accumulator: 0,
            spells,
            cast_speed: 0,
            rng: seed,
        }
    }
    pub fn spells(self) -> Spells {
        self.spells
    }
    pub fn phase(self) -> Phase {
        self.phase
    }
    pub fn velocity(self) -> [i32; 2] {
        self.velocity
    }
    pub fn facing(self) -> i32 {
        self.facing
    }
    /// The Slash child's damage box is only live during the Slash state.
    pub fn slashing(self) -> bool {
        self.phase == Phase::Slash
    }
    /// Alive for hit and contact purposes: the death sequence is not, nor the
    /// retreat from Retreat Start's SetCollider false to Retreat Reset's true.
    pub fn vulnerable(self) -> bool {
        !matches!(
            self.phase,
            Phase::RetreatStart | Phase::Retreat | Phase::RetreatEnd | Phase::DeathStart | Phase::Death | Phase::Gone
        )
    }
    fn random(&mut self) -> u32 {
        self.rng = psx_fx::NrLcg::step(self.rng);
        self.rng >> 8
    }
    /// HealthManager death: the corpse FSM's Death Start owns the Geo return.
    pub fn die(&mut self) -> Actions {
        let mut out = Actions::new();
        if !self.vulnerable() {
            return out;
        }
        self.phase = Phase::DeathStart;
        self.timer = DEATH_START_TICKS;
        self.velocity = [0; 2];
        out.push(Action::Velocity([0; 2]));
        out.push(Action::Play(Clip::DeathStart, 0));
        out.push(Action::SlashOff);
        out
    }
    /// Only Idle listens for TOOK DAMAGE.
    pub fn took_damage(&mut self, senses: Senses) -> Actions {
        let mut out = Actions::new();
        if self.phase == Phase::Idle {
            self.startle(senses, &mut out);
        }
        out
    }
    fn startle(&mut self, _senses: Senses, out: &mut Actions) {
        self.phase = Phase::Startle;
        self.timer = STARTLE_TICKS;
        out.push(Action::Play(Clip::Startle, 0));
    }
    fn begin_fly(&mut self, out: &mut Actions) {
        self.phase = Phase::Fly;
        self.timer = FLY_WAIT_MIN + (self.random() % (FLY_WAIT_SPAN as u32 + 1)) as u16;
        out.push(Action::Play(Clip::Fly, 0));
    }
    /// FaceObject every frame: the sprite faces the hero, with no pause.
    fn face_hero(&mut self, senses: Senses, out: &mut Actions) {
        let want = if senses.hero[0] > senses.position[0] {
            1
        } else {
            -1
        };
        if want != self.facing {
            self.facing = want;
            out.push(Action::Facing(want));
            out.push(Action::Play(Clip::TurnToFly, 0));
        }
    }
    /// ChaseObject.DoBuzz then ChaseObjectV2.DoChase, in the source order.
    fn chase(&mut self, senses: Senses) {
        let mut v = self.velocity;
        for (axis, slot) in v.iter_mut().enumerate() {
            *slot += if senses.hero[axis] > senses.position[axis] {
                CHASE_ACCELERATION
            } else {
                -CHASE_ACCELERATION
            };
        }
        clamp(&mut v, CHASE_SPEED_MAX);
        // ClampMagnitude(hero - self, 1) * accelerationForce, then a magnitude clamp.
        let dx = crate::fixed::diff8(senses.hero[0], senses.position[0]);
        let dy = crate::fixed::diff8(senses.hero[1], senses.position[1]);
        let length = crate::fixed::hypot(dx, dy);
        if length > 0 {
            // dx and dy are i32 differences shifted by 8, so they and length fit i32.
            v[0] += psx_math::int32::mul_div_i32(dx, CHASE_FORCE, length as i32);
            v[1] += psx_math::int32::mul_div_i32(dy, CHASE_FORCE, length as i32);
        }
        clamp_magnitude(&mut v, CHASE_SPEED_MAX);
        self.velocity = v;
    }
    /// Fly's ATTACK and Position's END: `Quake?` and `Scream?` fall through at
    /// level 0, then Attack Choice rolls FIREBALL at .2. Sp Check RETURNs to the
    /// roll without a level or a cast left, so then only SLASH comes of it; with
    /// both, FIREBALL takes Fireball Pos, whose entry spends one of `SP`. SLASH
    /// reaches `Q Other?`, whose Will Quake and Will Scream also fall through at
    /// level 0, and so Position.
    fn attack_chain(&mut self) {
        let s = self.spells;
        if s.fireball >= 1 && s.mp >= 1 && self.random() % FIREBALL_ODDS == 0 {
            self.spells.mp -= 1;
            self.phase = Phase::FireballPos;
            self.timer = FIREBALL_POS_TIMEOUT;
            return;
        }
        self.phase = Phase::Position;
        self.timer = POSITION_TIMEOUT;
    }
    /// DistanceFly toward `distance` from the hero, level with it.
    fn keep_distance(&mut self, senses: Senses, distance: i32, out: &mut Actions) {
        let mut v = self.velocity;
        distance_fly_height(
            senses.position,
            senses.hero,
            distance,
            0,
            CHASE_SPEED_MAX,
            CHASE_ACCELERATION,
            &mut v,
        );
        self.velocity = v;
        out.push(Action::Velocity(v));
    }
    /// Both speeds times `factor` (Q16): GetVelocity2d, FloatMultiplyV2 on each, SetVelocity2d.
    fn decelerate(&mut self, factor: i32, out: &mut Actions) {
        for axis in self.velocity.iter_mut() {
            *axis = psx_math::int32::mul_shr_i32(*axis, factor, 16);
        }
        out.push(Action::Velocity(self.velocity));
    }
    /// Distance from the spawn beyond Max Roam sends RETREAT from Fly/Position.
    fn roamed(&self, senses: Senses) -> bool {
        let dx = crate::fixed::diff8(senses.position[0], self.start[0]);
        let dy = crate::fixed::diff8(senses.position[1], self.start[1]);
        crate::fixed::sum_sq(dx, dy) > crate::fixed::square(MAX_ROAM >> 8)
    }
    fn begin_retreat(&mut self, senses: Senses, out: &mut Actions) {
        self.phase = Phase::RetreatStart;
        self.timer = RETREAT_START_TICKS;
        self.retreat_from = senses.position;
        out.push(Action::Play(Clip::RetreatStart, 0));
        out.push(Action::SlashOff);
    }
    /// One nominal 60 Hz frame.
    pub fn tick(&mut self, senses: Senses) -> Actions {
        let mut out = Actions::new();
        if self.phase == Phase::Gone {
            return out;
        }
        self.fixed_accumulator += 50;
        let fixed = self.fixed_accumulator >= 60;
        if fixed {
            self.fixed_accumulator -= 60;
        }
        match self.phase {
            Phase::Idle => {
                if senses.can_see_hero {
                    self.startle(senses, &mut out);
                }
            }
            Phase::Startle => {
                self.timer -= 1;
                if self.timer == 0 {
                    self.begin_fly(&mut out);
                }
            }
            Phase::Fly => {
                if fixed {
                    self.chase(senses);
                    out.push(Action::Velocity(self.velocity));
                }
                self.face_hero(senses, &mut out);
                if self.roamed(senses) {
                    self.begin_retreat(senses, &mut out);
                    return out;
                }
                self.timer -= 1;
                if self.timer == 0 {
                    self.attack_chain();
                }
            }
            Phase::FireballPos => {
                if fixed {
                    self.keep_distance(senses, FIREBALL_DISTANCE, &mut out);
                }
                self.face_hero(senses, &mut out);
                if self.roamed(senses) {
                    self.begin_retreat(senses, &mut out);
                    return out;
                }
                let dx = crate::fixed::diff8(senses.hero[0], senses.position[0]);
                let dy = crate::fixed::diff8(senses.hero[1], senses.position[1]);
                let d = crate::fixed::sum_sq(dx, dy);
                // FloatTestToBool 12, tolerance 1, into `In Slash Range`, then the same Y test.
                let in_range = d >= crate::fixed::square((FIREBALL_DISTANCE - FIREBALL_TOLERANCE) >> 8)
                    && d <= crate::fixed::square((FIREBALL_DISTANCE + FIREBALL_TOLERANCE) >> 8);
                let same_y = (senses.hero[1] - senses.position[1]).abs() <= SAME_Y_TOLERANCE;
                self.timer -= 1;
                if (in_range && same_y) || self.timer == 0 {
                    self.phase = Phase::CastAntic;
                    self.timer = CAST_ANTIC_TICKS;
                    out.push(Action::Play(Clip::CastAntic, 0));
                }
            }
            Phase::CastAntic => {
                if fixed {
                    self.decelerate(CAST_ANTIC_DECEL, &mut out);
                }
                self.timer -= 1;
                if self.timer == 0 {
                    // Cast Charge stops the Shade; Check Dir 2 then Left 2 or Right 2 in the
                    // same frame: `X Speed` 10 away from the faced side, and the Cast Ring.
                    self.velocity = [0; 2];
                    self.cast_speed = -self.facing * CAST_RECOIL;
                    self.phase = Phase::ChargeWait;
                    self.timer = CHARGE_WAIT_TICKS;
                    out.push(Action::Velocity([0; 2]));
                    out.push(Action::Play(Clip::CastCharge, 0));
                    out.push(Action::Ring);
                }
            }
            Phase::ChargeWait => {
                self.timer -= 1;
                if self.timer == 0 {
                    // Check Dir 3, Shoot R / Shoot L, then Cast: the shake, the clip and
                    // SetVelocity2d (X Speed, 0).
                    self.velocity = [self.cast_speed, 0];
                    self.phase = Phase::Cast;
                    self.timer = CAST_TICKS;
                    out.push(Action::Shoot(self.facing));
                    out.push(Action::Velocity(self.velocity));
                    out.push(Action::Play(Clip::Cast, 0));
                    out.push(Action::Shake);
                }
            }
            Phase::Cast => {
                // Cast holds for its one frame; Decel slows from the next until the clip completes.
                if fixed && self.timer < CAST_TICKS {
                    self.decelerate(CAST_DECEL, &mut out);
                }
                self.timer -= 1;
                if self.timer == 0 {
                    self.phase = Phase::Cooldown;
                    self.timer = COOLDOWN_TICKS;
                    out.push(Action::Play(Clip::Fly, 0));
                }
            }
            Phase::Cooldown => {
                if fixed {
                    self.decelerate(CAST_DECEL, &mut out);
                }
                self.timer -= 1;
                if self.timer == 0 {
                    self.begin_fly(&mut out);
                }
            }
            Phase::Position => {
                if fixed {
                    let mut v = self.velocity;
                    distance_fly_height(
                        senses.position,
                        senses.hero,
                        POSITION_DISTANCE,
                        0,
                        CHASE_SPEED_MAX,
                        CHASE_ACCELERATION,
                        &mut v,
                    );
                    self.velocity = v;
                    out.push(Action::Velocity(self.velocity));
                }
                self.face_hero(senses, &mut out);
                if self.roamed(senses) {
                    self.begin_retreat(senses, &mut out);
                    return out;
                }
                let dx = crate::fixed::diff8(senses.hero[0], senses.position[0]);
                let dy = crate::fixed::diff8(senses.hero[1], senses.position[1]);
                let in_range = crate::fixed::sum_sq(dx, dy) < crate::fixed::square(SLASH_RANGE >> 8);
                let same_y = (senses.hero[1] - senses.position[1]).abs() <= SAME_Y_TOLERANCE;
                if in_range && same_y {
                    self.phase = Phase::SlashAntic;
                    self.timer = SLASH_ANTIC_TICKS;
                    out.push(Action::Play(Clip::SlashAntic, 0));
                    return out;
                }
                self.timer -= 1;
                if self.timer == 0 {
                    // Wait 6's END re-enters the attack chain at Quake?.
                    self.attack_chain();
                }
            }
            Phase::SlashAntic => {
                if fixed {
                    let mut v = self.velocity;
                    distance_fly_height(
                        senses.position,
                        senses.hero,
                        POSITION_DISTANCE,
                        0,
                        CHASE_SPEED_MAX,
                        CHASE_ACCELERATION,
                        &mut v,
                    );
                    self.velocity = v;
                    out.push(Action::Velocity(self.velocity));
                }
                self.timer -= 1;
                if self.timer == 0 {
                    // Check Dir: the sprite faces left, so facing -1 lunges left.
                    self.velocity = [self.facing * LUNGE_SPEED, 0];
                    self.phase = Phase::Slash;
                    self.timer = SLASH_TICKS;
                    out.push(Action::Velocity(self.velocity));
                    out.push(Action::Play(Clip::Slash, 0));
                    out.push(Action::SlashOn);
                }
            }
            Phase::Slash => {
                self.timer -= 1;
                if self.timer == 0 {
                    self.phase = Phase::SlashBox;
                    self.timer = SLASH_BOX_TICKS;
                    out.push(Action::SlashOff);
                }
            }
            Phase::SlashBox => {
                self.timer -= 1;
                if self.timer == 0 {
                    self.phase = Phase::SlashCd;
                    self.timer = SLASH_CD_TICKS;
                    out.push(Action::Play(Clip::SlashCd, 0));
                }
            }
            Phase::SlashCd => {
                self.timer -= 1;
                if self.timer == 0 {
                    self.begin_fly(&mut out);
                }
            }
            Phase::RetreatStart => {
                if fixed {
                    // Decelerate .85 retained per fixed step.
                    for axis in self.velocity.iter_mut() {
                        *axis = psx_math::int32::mul_shr_i32(*axis, DECELERATION, 16);
                    }
                    out.push(Action::Velocity(self.velocity));
                }
                self.timer -= 1;
                if self.timer == 0 {
                    self.phase = Phase::Retreat;
                    self.timer = RETREAT_TICKS;
                    self.retreat_from = senses.position;
                    self.velocity = [0; 2];
                    out.push(Action::Velocity([0; 2]));
                }
            }
            Phase::Retreat => {
                self.timer -= 1;
                let eased = ease_in_out_cubic(((RETREAT_TICKS - self.timer) as i32) * ONE / RETREAT_TICKS as i32);
                // to - from fits i32 while positions stay inside +/-2^30.
                let at = |from: i32, to: i32| from + psx_math::int32::mul_shr_i32(to - from, eased, 16);
                out.push(Action::MoveTo([
                    at(self.retreat_from[0], self.start[0]),
                    at(self.retreat_from[1], self.start[1]),
                ]));
                if self.timer == 0 {
                    self.phase = Phase::RetreatEnd;
                    self.timer = RETREAT_END_TICKS;
                    out.push(Action::Play(Clip::RetreatEnd, 0));
                }
            }
            Phase::RetreatEnd => {
                self.timer -= 1;
                if self.timer == 0 {
                    // Retreat Reset returns to Idle with the Idle clip.
                    self.phase = Phase::Idle;
                    out.push(Action::Play(Clip::Idle, 0));
                }
            }
            Phase::DeathStart => {
                self.timer -= 1;
                if self.timer == 0 {
                    self.phase = Phase::Death;
                    self.timer = DEATH_TICKS;
                    out.push(Action::Play(Clip::Death, 0));
                }
            }
            Phase::Death => {
                self.timer -= 1;
                if self.timer == 0 {
                    self.phase = Phase::Gone;
                }
            }
            Phase::Gone => {}
        }
        out
    }
}
/// The Shadow Ball, flying on its own once Shoot R or Shoot L has made it: a
/// gravity-free trigger body, so no terrain stops it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShadowBall {
    origin: [i32; 2],
    /// 1 for Shoot R; Shoot L also mirrors the ball (SetScale x -1).
    pub facing: i32,
    pub age: u16,
}
impl ShadowBall {
    pub fn new(position: [i32; 2], facing: i32) -> Self {
        Self {
            origin: position,
            facing,
            age: 0,
        }
    }
    /// Where it is: 20 units a second from where it was made (the 60 Hz frame's
    /// share of the source's fixed steps, without drift).
    pub fn position(&self) -> [i32; 2] {
        let travelled = psx_math::int32::mul_div_i32(BALL_SPEED, i32::from(self.age), 60);
        [self.origin[0] + self.facing * travelled, self.origin[1]]
    }
    /// One 60 Hz step; false once Fade's Fireball End has played (Destroy).
    pub fn tick(&mut self) -> bool {
        self.age += 1;
        self.age < BALL_TICKS + BALL_END_TICKS
    }
    /// Past `Shadow ball`'s Wait 1, in Fade.
    pub fn fading(&self) -> bool {
        self.age >= BALL_TICKS
    }
    /// The ball-local box (authored flying right), mirrored with the ball.
    pub fn bounds(&self, local: [i32; 4]) -> [i32; 4] {
        mirrored(self.position(), self.facing, local)
    }
}
/// A box authored on an object whose localScale x is `facing` (1 keeps it, -1
/// mirrors it about the object's origin).
pub fn mirrored(at: [i32; 2], facing: i32, local: [i32; 4]) -> [i32; 4] {
    let (x0, x1) = if facing > 0 {
        (local[0], local[2])
    } else {
        (-local[2], -local[0])
    };
    [at[0] + x0, at[1] + local[1], at[0] + x1, at[1] + local[3]]
}
/// iTween's easeInOutCubic of `t` in 0..=ONE (Q16): 4t^3 below half, then
/// 1 - (2 - 2t)^3 / 2.
fn ease_in_out_cubic(t: i32) -> i32 {
    let cube = |v: i32| psx_math::int32::mul_shr_i32(psx_math::int32::mul_shr_i32(v, v, 16), v, 16);
    if t < ONE / 2 {
        4 * cube(t)
    } else {
        ONE - cube(2 * (ONE - t)) / 2
    }
}
/// Vector2.ClampMagnitude: scale down only when longer than `max`.
fn clamp_magnitude(v: &mut [i32; 2], max: i32) {
    let (x, y) = (v[0] >> 8, v[1] >> 8);
    let limit = max >> 8;
    let square = crate::fixed::sum_sq(x, y);
    if square <= crate::fixed::square(limit) {
        return;
    }
    // The truncated >>8 magnitude underestimates, so bias the divisor up by one
    // to keep the scaled result at or under `max` when it is measured again.
    let length = square.isqrt().max(1) + 1;
    // limit and length come from i32 values shifted by 8, so both fit i32.
    v[0] = psx_math::int32::mul_div_i32(v[0], limit, length as i32);
    v[1] = psx_math::int32::mul_div_i32(v[1], limit, length as i32);
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    const START: [i32; 2] = [0, 0];
    fn senses(shade: [i32; 2], hero: [i32; 2], see: bool) -> Senses {
        Senses {
            position: shade,
            hero,
            can_see_hero: see,
        }
    }
    fn run(s: &mut Shade, at: [i32; 2], hero: [i32; 2], see: bool, ticks: u32) {
        for _ in 0..ticks {
            s.tick(senses(at, hero, see));
        }
    }
    /// Advance to a phase within a bounded number of ticks.
    fn until(s: &mut Shade, at: [i32; 2], hero: [i32; 2], phase: Phase) {
        for _ in 0..600 {
            if s.phase() == phase {
                return;
            }
            s.tick(senses(at, hero, true));
        }
        panic!("phase not reached");
    }
    #[test]
    fn sight_startles_then_chases_and_the_chase_speed_stays_bounded() {
        let mut s = Shade::new(START, 1, Spells::default());
        s.tick(senses(START, [10 * ONE, 0], false));
        assert_eq!(s.phase(), Phase::Idle);
        s.tick(senses(START, [10 * ONE, 0], true));
        assert_eq!(s.phase(), Phase::Startle);
        run(&mut s, START, [10 * ONE, 0], true, STARTLE_TICKS as u32);
        assert_eq!(s.phase(), Phase::Fly);
        // ChaseObjectV2's ClampMagnitude bounds the Fly speed, unlike the
        // per-axis DistanceFly clamp that Position uses.
        while s.phase() == Phase::Fly {
            s.tick(senses(START, [10 * ONE, 0], true));
            let v = s.velocity();
            let speed = crate::fixed::hypot(v[0] >> 8, v[1] >> 8);
            assert!(speed <= (CHASE_SPEED_MAX >> 8) as u32, "speed {speed}");
        }
        assert_eq!(s.phase(), Phase::Position);
        assert_eq!(s.facing(), 1);
    }
    #[test]
    fn position_only_slashes_in_range_and_level_with_the_hero() {
        let mut s = Shade::new(START, 7, Spells::default());
        // Fly waits 1..2 s before the attack chain, whatever the hero does.
        until(&mut s, START, [20 * ONE, 0], Phase::Position);
        // Level but beyond the 5-unit slash range stays in Position.
        run(&mut s, START, [20 * ONE, 0], true, 5);
        assert_eq!(s.phase(), Phase::Position);
        // In range but not level stays in Position.
        run(&mut s, START, [ONE, 4 * ONE], true, 5);
        assert_eq!(s.phase(), Phase::Position);
        s.tick(senses(START, [ONE, SAME_Y_TOLERANCE], true));
        assert_eq!(s.phase(), Phase::SlashAntic);
    }
    #[test]
    fn the_slash_lunges_toward_the_faced_side_and_only_damages_during_slash() {
        let mut s = Shade::new(START, 3, Spells::default());
        until(&mut s, START, [-20 * ONE, 0], Phase::Position);
        s.tick(senses(START, [-ONE, 0], true));
        assert_eq!(s.phase(), Phase::SlashAntic);
        assert_eq!(s.facing(), -1);
        assert!(!s.slashing());
        run(&mut s, START, [-ONE, 0], true, SLASH_ANTIC_TICKS as u32);
        assert_eq!(s.phase(), Phase::Slash);
        assert_eq!(s.velocity(), [-LUNGE_SPEED, 0]);
        assert!(s.slashing());
        run(&mut s, START, [-ONE, 0], true, SLASH_TICKS as u32);
        assert!(!s.slashing());
        run(
            &mut s,
            START,
            [-ONE, 0],
            true,
            (SLASH_BOX_TICKS + SLASH_CD_TICKS) as u32,
        );
        assert_eq!(s.phase(), Phase::Fly);
    }
    #[test]
    fn roaming_past_max_roam_retreats_to_the_spawn_and_returns_to_idle() {
        let mut s = Shade::new(START, 5, Spells::default());
        let far = [30 * ONE, 0];
        s.tick(senses(START, far, true));
        run(&mut s, START, far, true, STARTLE_TICKS as u32);
        assert_eq!(s.phase(), Phase::Fly);
        s.tick(senses(far, far, true));
        assert_eq!(s.phase(), Phase::RetreatStart);
        run(&mut s, far, far, true, RETREAT_START_TICKS as u32);
        assert_eq!(s.phase(), Phase::Retreat);
        let mut last = far;
        for _ in 0..RETREAT_TICKS {
            for action in s.tick(senses(last, far, true)).iter() {
                if let Action::MoveTo(p) = action {
                    last = p;
                }
            }
        }
        assert_eq!(last, START);
        assert_eq!(s.phase(), Phase::RetreatEnd);
        run(&mut s, START, far, false, RETREAT_END_TICKS as u32);
        assert_eq!(s.phase(), Phase::Idle);
    }
    #[test]
    fn death_runs_its_sequence_once_and_stops_being_vulnerable() {
        let mut s = Shade::new(START, 9, Spells::default());
        assert!(s.vulnerable());
        assert!(s
            .die()
            .iter()
            .any(|a| a == Action::Play(Clip::DeathStart, 0)));
        assert!(!s.vulnerable());
        assert_eq!(
            s.die().iter().count(),
            0,
            "a second death is not a second sequence"
        );
        run(&mut s, START, START, false, DEATH_START_TICKS as u32);
        assert_eq!(s.phase(), Phase::Death);
        run(&mut s, START, START, false, DEATH_TICKS as u32);
        assert_eq!(s.phase(), Phase::Gone);
        run(&mut s, START, START, false, 10);
        assert_eq!(s.phase(), Phase::Gone);
    }
    #[test]
    fn taking_damage_only_startles_from_idle() {
        let mut s = Shade::new(START, 2, Spells::default());
        assert_eq!(
            s.took_damage(senses(START, [ONE, 0], false)).iter().count(),
            1
        );
        assert_eq!(s.phase(), Phase::Startle);
        assert_eq!(
            s.took_damage(senses(START, [ONE, 0], false)).iter().count(),
            0
        );
    }
    #[test]
    fn one_fly_tick_can_chase_turn_and_retreat_at_once() {
        let mut s = Shade::new(START, 4, Spells::default());
        let right = [10 * ONE, 0];
        s.tick(senses(START, right, true));
        run(&mut s, START, right, true, STARTLE_TICKS as u32);
        assert_eq!(s.phase(), Phase::Fly);
        s.tick(senses(START, right, true));
        assert_eq!(s.facing(), 1);
        // The next tick is a fixed step, and on it the hero is behind a Shade past Max Roam.
        while s.fixed_accumulator < 10 {
            s.tick(senses(START, right, true));
        }
        assert_eq!(s.phase(), Phase::Fly);
        let far = [30 * ONE, 0];
        let out = s.tick(senses(far, [29 * ONE, 0], true));
        assert_eq!(out.iter().count(), 5);
        assert!(matches!(out.iter().next(), Some(Action::Velocity(_))));
        assert!(out.iter().any(|a| a == Action::Facing(-1)));
        assert_eq!(s.phase(), Phase::RetreatStart);
    }
    #[test]
    fn the_retreat_is_untouchable_and_eases_in_and_out_on_a_cubic() {
        let mut s = Shade::new(START, 5, Spells::default());
        let far = [30 * ONE, 0];
        s.tick(senses(START, far, true));
        run(&mut s, START, far, true, STARTLE_TICKS as u32);
        s.tick(senses(far, far, true));
        assert_eq!(s.phase(), Phase::RetreatStart);
        assert!(!s.vulnerable(), "Retreat Start's SetCollider false");
        run(&mut s, far, far, true, RETREAT_START_TICKS as u32);
        let mut path = std::vec::Vec::new();
        for _ in 0..RETREAT_TICKS {
            assert!(!s.vulnerable());
            for a in s.tick(senses(far, far, true)).iter() {
                if let Action::MoveTo(p) = a {
                    path.push(p[0]);
                }
            }
        }
        assert_eq!(path.len(), RETREAT_TICKS as usize);
        assert_eq!(*path.last().unwrap(), 0);
        // Half way at half time; a sixth of the way in, 4 * (1/6)^3 of the path.
        assert!((path[29] - 15 * ONE).abs() < ONE / 64, "{}", path[29]);
        assert!((path[9] - (30 * ONE - 30 * ONE * 4 / 216)).abs() < ONE / 64, "{}", path[9]);
        assert!(path.windows(2).all(|w| w[1] <= w[0]));
        assert!(!s.vulnerable(), "still off through Retreat End");
        run(&mut s, START, far, false, RETREAT_END_TICKS as u32);
        assert_eq!(s.phase(), Phase::Idle);
        assert!(s.vulnerable(), "Retreat Reset's SetCollider true");
    }
    const ARMED: Spells = Spells { fireball: 1, mp: 1 };
    /// Drive a Shade at a fixed distance from the hero until it shoots, and return
    /// the actions of each tick from Fireball Pos on with the phase after it.
    fn cast(seed: u32, hero: [i32; 2]) -> (Shade, std::vec::Vec<(Phase, Actions)>) {
        let mut s = Shade::new(START, seed, ARMED);
        let mut log = std::vec::Vec::new();
        for _ in 0..20_000 {
            let out = s.tick(senses(START, hero, true));
            if s.phase() == Phase::FireballPos || !log.is_empty() {
                log.push((s.phase(), out));
                if s.phase() == Phase::Fly && log.len() > 1 {
                    return (s, log);
                }
            }
        }
        panic!("no Shadow Ball in 20,000 ticks");
    }
    #[test]
    fn a_shade_with_vengeful_spirit_casts_one_shadow_ball_per_cast_it_holds() {
        let hero = [12 * ONE, 0];
        let (mut s, log) = cast(11, hero);
        assert_eq!(s.spells().mp, 0, "Fireball Pos spends one of SP");
        let shots: std::vec::Vec<_> = log
            .iter()
            .flat_map(|(_, out)| out.iter())
            .filter_map(|a| if let Action::Shoot(f) = a { Some(f) } else { None })
            .collect();
        assert_eq!(shots, [1], "one ball, toward the faced hero on the right");
        // With no cast left, Sp Check returns to the roll: only the Slash remains.
        for _ in 0..20_000 {
            s.tick(senses(START, hero, true));
            assert_ne!(s.phase(), Phase::FireballPos);
        }
    }
    #[test]
    fn the_cast_runs_antic_charge_cast_and_cooldown_for_the_source_times() {
        // Twelve units out and level: Fireball Pos attacks on its first tick.
        let (_, log) = cast(11, [12 * ONE, 0]);
        let count = |p: Phase| log.iter().filter(|(phase, _)| *phase == p).count();
        assert_eq!(count(Phase::CastAntic), CAST_ANTIC_TICKS as usize);
        assert_eq!(count(Phase::ChargeWait), CHARGE_WAIT_TICKS as usize);
        assert_eq!(count(Phase::Cast), CAST_TICKS as usize);
        assert_eq!(count(Phase::Cooldown), COOLDOWN_TICKS as usize);
        // Cast Charge stops it and plays its clip with the ring; Cast recoils 10 away
        // from the faced side (right, so left) and shakes the camera.
        let (_, charge) = log.iter().find(|(p, _)| *p == Phase::ChargeWait).unwrap();
        assert!(charge.iter().any(|a| a == Action::Velocity([0; 2])));
        assert!(charge.iter().any(|a| a == Action::Ring));
        let (_, shot) = log.iter().find(|(_, out)| out.iter().any(|a| matches!(a, Action::Shoot(_)))).unwrap();
        assert!(shot.iter().any(|a| a == Action::Velocity([-CAST_RECOIL, 0])));
        assert!(shot.iter().any(|a| a == Action::Shake));
        assert!(shot.iter().any(|a| a == Action::Play(Clip::Cast, 0)));
    }
    #[test]
    fn fireball_pos_waits_three_seconds_for_its_range_then_casts_anyway() {
        // Point blank: never 11 to 13 units out, so the Wait 3 sends ATTACK.
        let (_, log) = cast(11, [ONE, 0]);
        assert_eq!(
            log.iter().filter(|(p, _)| *p == Phase::FireballPos).count(),
            FIREBALL_POS_TIMEOUT as usize
        );
    }
    #[test]
    fn the_shadow_ball_flies_twenty_units_a_second_for_its_wait_and_fade() {
        let mut ball = ShadowBall::new([ONE, 2 * ONE], -1);
        let mut ticks = 0;
        while ball.tick() {
            ticks += 1;
        }
        assert_eq!(ticks + 1, (BALL_TICKS + BALL_END_TICKS) as usize);
        assert!(ball.fading());
        let travelled = ONE - ball.position()[0];
        assert!((travelled - 20 * ONE * 70 / 60).abs() <= 1, "{travelled}");
        assert_eq!(ball.position()[1], 2 * ONE);
        assert_eq!(ball.bounds([0, -ONE, 2 * ONE, ONE])[2], ball.position()[0]);
    }
}
