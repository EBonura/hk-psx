//! Source-derived Massive Moss Charger (Fungus1_29 `Mega Moss Charger`, its own
//! 35-state `Mossy Control`). Evidence: the placement's FSM read from level156
//! (states and every action's fields, pinned by digest in host/mega_moss_charger.py),
//! its child objects (`Attack Range`, `Wake Range`, `Terrain Checker` and the four
//! damage polygons), the corpse prefab's FSM, and the IL of `SendRandomEventV2`,
//! `SetCollider` (`GetComponent<Collider2D>`: the root's PolygonCollider2D, the
//! body) and `Recoil.RecoilByDirection` (HIT RIGHT/LEFT, speed 0 here).
//!
//! The fight: buried until the Knight walks into `Wake Range`, it shakes for 3 s
//! (`megaMossChargerEncountered`), shows the area title, roars for 2 s (`Roar
//! Lock` on the Knight) and sinks. From then on it waits under the grass for the
//! Knight to enter `Attack Range`, comes up 14 units to one side of him (the other
//! side if that is past the arena's end) and either charges across at 18 units a
//! second until terrain ends the charge, or leaps (21.6 across, 30 up, gravity
//! 1.25) and slams down; `SendRandomEventV2` lets at most three charges or two
//! leaps run in a row. A nail hit on the front of a charge pushes it back at 10
//! for 0.25 s. It is vulnerable from `Emerge`/`Leap Start` until `Submerge CD`.
//!
//! Hits and contact: the root's body polygon is on from `Emerge` until `Submerge
//! CD` (never during a leap) and each state switches one child polygon on or off
//! (`Charge Hit`, `Crouch Hit`, `Burrow Hit`, `Leap Hit`). Every one carries
//! `DamageHero` 1 and is a child collider of the HealthManager's object, so the
//! nail lands on whichever is on; `hurt_box` is their union.
//!
//! `tick` is one nominal 60 Hz frame; `Decelerate` (0.7 per fixed step, each axis
//! toward zero) runs on the 50 Hz fixed step from an accumulator and on entry, as
//! the Moss Charger's does (crate::moss_charger). The caller owns the body, its
//! terrain contacts and the hero overlaps it is asked for.
use crate::ONE;

pub const HEALTH: i16 = 100;
/// `Charge Speed`.
pub const CHARGE_SPEED: i32 = 18 * ONE;
/// `Emerge`: `Emerge Speed` = `Current Charge Speed` * 0.25.
pub const EMERGE_DIVISOR: i32 = 4;
/// `Leap Launch`: `Current Charge Speed` * 1.2 across, 30 up.
/// 18 * 1.2000000476837158 (the float the FSM multiplies by), Q16.
pub const LEAP_SPEED: i32 = 1_415_578;
pub const LEAP_RISE: i32 = 30 * ONE;
/// `SetGravity2dScale` 1.25 in `Leap Launch`, 0 at `Land`, Q16.
pub const LEAP_GRAVITY_SCALE_Q16: i32 = 5 * ONE / 4;
/// `Leap Start`'s `Translate` 0.1 up from the start height.
pub const LEAP_LIFT: i32 = 6554;
/// `Hit Right`/`Hit Left`: `SetVelocity2d` 10 away from the strike for `Wait` 0.25 s.
pub const HIT_PUSH: i32 = 10 * ONE;
pub const HIT_PUSH_TICKS: u16 = 15;
/// `Emerge Right`/`Left`: `RandomFloat(14, 14)` from the Knight's x.
pub const APPEAR_DISTANCE: i32 = 14 * ONE;
/// `Init`: `X Min`/`X Max` are the start x less/plus half `Attack Range`'s width, 3 inside.
pub const RANGE_MARGIN: i32 = 3 * ONE;
/// `Start Pause` Wait 0.1 s.
pub const START_PAUSE_TICKS: u16 = 6;
/// `Shake` Wait 3 s, `Roar` Wait 2 s.
pub const SHAKE_TICKS: u16 = 180;
pub const ROAR_TICKS: u16 = 120;
/// `Emerge Pause` WaitRandom 0.5 to 1 s.
pub const EMERGE_PAUSE_TICKS: [u16; 2] = [30, 60];
/// `Appear` (6 frames at 15 fps) and `Leap Antic` (2 at 15), to completion.
pub const APPEAR_TICKS: u16 = 24;
pub const LEAP_ANTIC_TICKS: u16 = 8;
/// `Disappear 1`..`4` (2, 4, 2, 4 frames at 12 fps), to completion.
pub const SUBMERGE_TICKS: [u16; 4] = [10, 20, 10, 20];
/// `Submerge CD` Wait 0.75 s.
pub const SUBMERGE_CD_TICKS: u16 = 45;
/// `Decelerate` 0.7 per fixed step.
pub const DECELERATION: i32 = 45_875;
/// `SendRandomEventV2`'s `eventMax`: CHARGE 3, LEAP 2 in a row.
pub const MAX_CHARGES: u8 = 3;
pub const MAX_LEAPS: u8 = 2;
/// `Attack Range`, deparented at `Init`, relative to the start position (Q16): 42.56 wide.
pub const ATTACK_RANGE: [i32; 4] = [-1_394_606, -250_573, 1_394_606, -160_024];
/// Half `Attack Range`'s width, `Attack Range Length`.
pub const ATTACK_HALF_WIDTH: i32 = 1_394_606;
/// `Wake Range`, relative to the body (Q16).
pub const WAKE_RANGE: [i32; 4] = [-426_639, -288_686, 426_639, 131_938];
/// `Terrain Checker`, relative to the body at scale x +1 (it faces the charge): its
/// trigger entering terrain sends SUBMERGE.
pub const TERRAIN_CHECKER: [i32; 4] = [279_998, -148_111, 460_718, -82_575];
/// The four child polygons' bounds at scale x +1 (Q16); the body polygon is `CHARGE_HIT`'s.
pub const CHARGE_HIT: [i32; 4] = [-279_973, -217_254, 254_312, 64_142];
pub const CROUCH_HIT: [i32; 4] = [-286_868, -218_601, 281_341, -64_866];
pub const BURROW_HIT: [i32; 4] = [-154_721, -219_948, 230_163, 29_684];
pub const LEAP_HIT: [i32; 4] = [-291_089, -223_243, 273_803, 106_557];

/// The bank's clips, in host/mega_moss_charger.py `CLIPS` order (the bank's clip index).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Clip {
    Sleep,
    Shake,
    Roar,
    Appear,
    Charge,
    Disappear1,
    Disappear2,
    Disappear3,
    Disappear4,
    LeapAntic,
    Leap,
    /// The corpse's, then the Nibblers' four.
    DeathFall,
    Death,
    Stun,
    GetUp,
    TurnRun,
    Escape,
}
/// A child damage polygon switched on by the state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Piece {
    Charge,
    Crouch,
    Burrow,
    Leap,
}
impl Piece {
    pub const fn bounds(self) -> [i32; 4] {
        match self {
            Self::Charge => CHARGE_HIT,
            Self::Crouch => CROUCH_HIT,
            Self::Burrow => BURROW_HIT,
            Self::Leap => LEAP_HIT,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    StartPause,
    Sleep,
    Shake,
    Roar,
    /// `Submerge 1`..`4` as 0..3.
    Submerge(u8),
    SubmergeCd,
    Hidden,
    EmergePause,
    /// `Pause`/`Pause 2`: one frame, then `Emerge Left` (false) or `Emerge Right` (true).
    Flip(bool),
    Emerge,
    Charge,
    /// `Hit Right`/`Hit Left`'s pushback.
    HitPush,
    LeapAntic,
    /// `Leap Launch`'s `NextFrameEvent`.
    LeapLaunch,
    InAir,
    /// `Corpse Mega Moss Charger`'s `In Air`, `Land`, `Steam` and `Ready`; the body is gone at its `Blow`.
    Corpse(u8),
    /// Gone: after `Blow`, or beaten on an earlier visit.
    Dead,
}
/// What the corpse's tick starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CorpseCue {
    None,
    Land,
    /// `boss_gushing`, `BigShake`, the rumble and the blood.
    Steam,
    /// `boss_explode`, `BigShake`, the grass, and the Nibblers.
    Blow,
}
/// `Land`, `Steam` and `Ready`'s waits: 0.5, 3 and 1 s.
pub const CORPSE_TICKS: [u16; 3] = [30, 180, 60];
/// `corpseSpawnPoint` above the body, and the corpse's BoxCollider2D (sharedassets156:215). Its gravity scale is 1.
pub const CORPSE_LIFT: i32 = ONE / 2;
pub const CORPSE_BOX: [i32; 4] = [-248_324, -245_854, 314_057, -19_086];

#[inline(always)]
pub(crate) const fn mirrored(b: [i32; 4], dir: i32) -> [i32; 4] {
    if dir < 0 { [-b[2], b[1], -b[0], b[3]] } else { b }
}

/// What one tick asks the caller to present. The audio, particles and area title
/// are not presented (see host/mega_moss_charger.py `limitations`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Step {
    pub play: Option<Clip>,
    /// `SetPosition`: the body moves here outright.
    pub teleport: Option<[i32; 2]>,
    /// `Shake`'s `SetPlayerDataBool megaMossChargerEncountered`.
    pub encountered: bool,
    /// `Roar`'s ROAR ENTER (true) and `Roar End`'s ROAR EXIT (false).
    pub roar_lock: Option<bool>,
    /// `AverageShake` (`Emerge`, `Leap Start`, `Land`).
    pub shake: bool,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Senses {
    pub hero_x: i32,
    /// The Knight's body overlaps `Wake Range` (asked while asleep).
    pub in_wake_range: bool,
    /// The Knight's body overlaps `Attack Range` (asked while hidden).
    pub in_attack_range: bool,
    /// A terrain contact stopped the body along x (`Collision2dEventLayer` layer 8).
    pub blocked: bool,
    /// `Terrain Checker` overlaps terrain this frame; its trigger sends SUBMERGE
    /// on entry only.
    pub checker_in_terrain: bool,
    /// The body's y now (`In Air`'s `GetPosition`).
    pub y: i32,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MegaMossCharger {
    phase: Phase,
    timer: u16,
    start: [i32; 2],
    x_min: i32,
    x_max: i32,
    appear_x: i32,
    /// `Current Charge Speed`, signed.
    speed: i32,
    velocity: [i32; 2],
    gravity: bool,
    dir: i8,
    clip: Clip,
    body: bool,
    piece: Option<Piece>,
    shown: bool,
    invincible: bool,
    checker_was_in: bool,
    /// `Ct Charge`, `Ct Leap`.
    in_a_row: [u8; 2],
    fixed_accumulator: u8,
    rng: u32,
}
impl MegaMossCharger {
    /// `Start Pause` -> `Init`, which reads `megaMossChargerEncountered`: a Knight
    /// who has met it finds it already hidden.
    pub fn new(start: [i32; 2], encountered: bool, seed: u32) -> Self {
        let mut m = Self {
            phase: Phase::StartPause,
            timer: START_PAUSE_TICKS,
            start,
            x_min: start[0] - ATTACK_HALF_WIDTH + RANGE_MARGIN,
            x_max: start[0] + ATTACK_HALF_WIDTH - RANGE_MARGIN,
            appear_x: start[0],
            speed: 0,
            velocity: [0; 2],
            gravity: false,
            dir: 1,
            clip: Clip::Sleep,
            body: false,
            piece: None,
            shown: true,
            invincible: false,
            checker_was_in: false,
            in_a_row: [0; 2],
            fixed_accumulator: 0,
            rng: seed,
        };
        if encountered {
            m.timer = 0;
        }
        m
    }
    pub fn phase(&self) -> Phase {
        self.phase
    }
    pub fn clip(&self) -> Clip {
        self.clip
    }
    pub fn start(&self) -> [i32; 2] {
        self.start
    }
    pub fn range(&self) -> [i32; 2] {
        [self.x_min, self.x_max]
    }
    pub fn dir(&self) -> i32 {
        self.dir as i32
    }
    pub fn velocity(&self) -> [i32; 2] {
        self.velocity
    }
    /// Gravity scale of the body, Q16.
    pub fn gravity_scale(&self) -> i32 {
        if self.gravity {
            LEAP_GRAVITY_SCALE_Q16
        } else {
            0
        }
    }
    /// The mesh renderer: off while hidden.
    pub fn shown(&self) -> bool {
        self.shown && self.phase != Phase::Dead
    }
    pub fn invincible(&self) -> bool {
        self.invincible
    }
    pub fn dead(&self) -> bool {
        matches!(self.phase, Phase::Corpse(_) | Phase::Dead)
    }
    /// `ZERO HP` -> `Detach`: the FSM stops and `EnemyDeathEffects` puts the corpse in the body's place, still
    /// (`corpseFlingSpeed` 0). `turned` is the way a hit from the side leaves it looking: at who struck it.
    pub fn die(&mut self, turned: Option<i32>) {
        self.phase = Phase::Corpse(0);
        self.velocity = [0; 2];
        self.body = false;
        self.piece = None;
        self.shown = true;
        self.clip = Clip::DeathFall;
        if let Some(dir) = turned {
            self.dir = dir as i8;
        }
    }
    /// The corpse's state, 0 `In Air` to 3 `Ready`, or 4 once it has blown.
    #[inline(always)]
    pub fn corpse_stage(&self) -> u8 {
        if let Phase::Corpse(n) = self.phase { n } else { 4 }
    }
    /// One tick of the corpse; `grounded` is its body's after the last step.
    #[inline(always)]
    pub fn corpse_tick(&mut self, grounded: bool) -> CorpseCue {
        let Phase::Corpse(n) = self.phase else { return CorpseCue::None };
        if n == 0 {
            if grounded {
                self.phase = Phase::Corpse(1);
                self.timer = CORPSE_TICKS[0];
                self.clip = Clip::Death;
                return CorpseCue::Land;
            }
            return CorpseCue::None;
        }
        self.timer -= 1;
        if self.timer != 0 {
            return CorpseCue::None;
        }
        if n == 3 {
            self.phase = Phase::Dead;
            return CorpseCue::Blow;
        }
        self.phase = Phase::Corpse(n + 1);
        self.timer = CORPSE_TICKS[n as usize];
        if n == 1 { CorpseCue::Steam } else { CorpseCue::None }
    }
    /// Ticks left of the corpse's state.
    #[inline(always)]
    pub fn corpse_left(&self) -> u16 {
        self.timer
    }
    /// The corpse's box, mirrored to its facing.
    #[inline(always)]
    pub fn corpse_box(&self) -> [i32; 4] {
        mirrored(CORPSE_BOX, self.dir as i32)
    }
    /// Which hero overlaps the next tick reads.
    pub fn needs_wake_range(&self) -> bool {
        self.phase == Phase::Sleep
    }
    pub fn needs_attack_range(&self) -> bool {
        self.phase == Phase::Hidden
    }
    /// The union of the colliders on (body polygon and the state's child polygon),
    /// relative to the body and mirrored to the facing; `None` while nothing is on.
    pub fn hurt_box(&self) -> Option<[i32; 4]> {
        let mut out: Option<[i32; 4]> = self.body.then_some(CHARGE_HIT);
        if let Some(p) = self.piece {
            let b = p.bounds();
            out = Some(match out {
                Some(o) => [o[0].min(b[0]), o[1].min(b[1]), o[2].max(b[2]), o[3].max(b[3])],
                None => b,
            });
        }
        out.map(|b| if self.dir < 0 { [-b[2], b[1], -b[0], b[3]] } else { b })
    }
    /// `Terrain Checker` relative to the body, mirrored to the facing.
    pub fn terrain_checker(&self) -> [i32; 4] {
        let b = TERRAIN_CHECKER;
        if self.dir < 0 {
            [-b[2], b[1], -b[0], b[3]]
        } else {
            b
        }
    }
    fn random(&mut self) -> u32 {
        self.rng = psx_fx::NrLcg::step(self.rng);
        self.rng >> 8
    }
    fn play(&mut self, clip: Clip, step: &mut Step) {
        self.clip = clip;
        step.play = Some(clip);
    }
    fn decelerate(&mut self) {
        for v in &mut self.velocity {
            *v = if *v > 0 { (*v - DECELERATION).max(0) } else { (*v + DECELERATION).min(0) };
        }
    }
    /// `Init` -> `Sleep`, or straight to `Hidden` for a Knight who has met it.
    fn init(&mut self, encountered: bool) {
        self.body = false;
        self.phase = if encountered { Phase::Hidden } else { Phase::Sleep };
        if encountered {
            self.shown = false;
        }
    }
    fn submerge(&mut self, n: u8, step: &mut Step) {
        self.phase = Phase::Submerge(n);
        self.timer = SUBMERGE_TICKS[n as usize];
        self.decelerate();
        // `Submerge 1` Crouch on (Charge off), `2` Charge on (Crouch off), `3` Burrow on
        // (Charge off), `4` Burrow off.
        self.piece = match n {
            0 => Some(Piece::Crouch),
            1 => Some(Piece::Charge),
            2 => Some(Piece::Burrow),
            _ => None,
        };
        self.play(
            [Clip::Disappear1, Clip::Disappear2, Clip::Disappear3, Clip::Disappear4][n as usize],
            step,
        );
    }
    /// `Hero Beyond?`, then `Left or Right?`.
    fn choose_side(&mut self, hero_x: i32, step: &mut Step) {
        if hero_x > self.x_max || hero_x < self.x_min {
            self.phase = Phase::Hidden;
            return;
        }
        let right = self.random() & 0x8000 != 0;
        self.emerge_side(right, hero_x, step);
    }
    /// `Emerge Right` (14 right of the Knight, charging left) or `Emerge Left`; past
    /// the arena's end it waits a frame (`Pause`/`Pause 2`) and tries the other side.
    fn emerge_side(&mut self, right: bool, hero_x: i32, step: &mut Step) {
        if right {
            self.appear_x = hero_x + APPEAR_DISTANCE;
            self.dir = -1;
            self.speed = -CHARGE_SPEED;
            if self.appear_x > self.x_max {
                self.phase = Phase::Flip(false);
                return;
            }
        } else {
            self.appear_x = hero_x - APPEAR_DISTANCE;
            self.dir = 1;
            self.speed = CHARGE_SPEED;
            if self.appear_x < self.x_min {
                self.phase = Phase::Flip(true);
                return;
            }
        }
        self.attack_choice(step);
    }
    /// `Music 2` -> `Attack Choice`: `SendRandomEventV2`, CHARGE and LEAP even,
    /// redrawn while the drawn one has already run its maximum in a row.
    fn attack_choice(&mut self, step: &mut Step) {
        let leap = loop {
            let pick = (self.random() & 0x8000 != 0) as usize;
            if self.in_a_row[pick] < [MAX_CHARGES, MAX_LEAPS][pick] {
                let n = self.in_a_row[pick] + 1;
                self.in_a_row = [0; 2];
                self.in_a_row[pick] = n;
                break pick == 1;
            }
        };
        step.shake = true;
        self.invincible = false;
        self.shown = true;
        if leap {
            // `Leap Start`: no collider is switched on until `Leap Launch`.
            self.phase = Phase::LeapAntic;
            self.timer = LEAP_ANTIC_TICKS;
            step.teleport = Some([self.appear_x, self.start[1] + LEAP_LIFT]);
            self.play(Clip::LeapAntic, step);
        } else {
            self.phase = Phase::Emerge;
            self.timer = APPEAR_TICKS;
            step.teleport = Some([self.appear_x, self.start[1]]);
            self.velocity = [self.speed / EMERGE_DIVISOR, 0];
            self.body = true;
            self.piece = Some(Piece::Charge);
            self.play(Clip::Appear, step);
        }
    }
    fn charge(&mut self, step: &mut Step) {
        let replay = self.phase != Phase::Charge;
        self.phase = Phase::Charge;
        self.velocity = [self.speed, 0];
        if replay {
            self.play(Clip::Charge, step);
        }
    }
    /// `Recoil.RecoilByDirection`'s HIT RIGHT (`cardinal` 0) or HIT LEFT (2), which
    /// only `Charge` answers: a strike against the charge's front pushes it back.
    pub fn struck(&mut self, cardinal: u8) -> Step {
        let mut step = Step::default();
        if self.phase != Phase::Charge || (cardinal != 0 && cardinal != 2) {
            return step;
        }
        let rightward = cardinal == 0;
        if (rightward && self.speed > 0) || (!rightward && self.speed < 0) {
            // FINISHED straight back into `Charge`.
            self.charge(&mut step);
        } else {
            self.phase = Phase::HitPush;
            self.timer = HIT_PUSH_TICKS;
            self.velocity = [if rightward { HIT_PUSH } else { -HIT_PUSH }, 0];
        }
        step
    }
    /// One nominal 60 Hz frame.
    pub fn tick(&mut self, senses: Senses, encountered: bool) -> Step {
        let mut step = Step::default();
        self.fixed_accumulator += 50;
        let fixed = self.fixed_accumulator >= 60;
        if fixed {
            self.fixed_accumulator -= 60;
        }
        // The trigger's OnTriggerEnter2D: only the frame it enters terrain.
        let checker_entered = senses.checker_in_terrain && !self.checker_was_in;
        self.checker_was_in = senses.checker_in_terrain;
        match self.phase {
            Phase::Corpse(_) | Phase::Dead => {}
            Phase::StartPause => {
                self.timer = self.timer.saturating_sub(1);
                if self.timer == 0 {
                    self.init(encountered);
                    if self.phase == Phase::Sleep {
                        self.play(Clip::Sleep, &mut step);
                    }
                }
            }
            Phase::Sleep => {
                if senses.in_wake_range {
                    self.phase = Phase::Shake;
                    self.timer = SHAKE_TICKS;
                    step.encountered = true;
                    self.play(Clip::Shake, &mut step);
                }
            }
            Phase::Shake => {
                self.timer -= 1;
                if self.timer == 0 {
                    // `Title?` and `Music` take no frame.
                    self.phase = Phase::Roar;
                    self.timer = ROAR_TICKS;
                    step.roar_lock = Some(true);
                    self.play(Clip::Roar, &mut step);
                }
            }
            Phase::Roar => {
                self.timer -= 1;
                if self.timer == 0 {
                    step.roar_lock = Some(false);
                    self.submerge(0, &mut step);
                }
            }
            Phase::Submerge(n) => {
                if fixed {
                    self.decelerate();
                }
                self.timer -= 1;
                if self.timer == 0 {
                    if n < 3 {
                        self.submerge(n + 1, &mut step);
                    } else {
                        self.phase = Phase::SubmergeCd;
                        self.timer = SUBMERGE_CD_TICKS;
                        self.body = false;
                        self.velocity = [0; 2];
                        self.invincible = true;
                        self.shown = false;
                        step.teleport = Some(self.start);
                    }
                }
            }
            Phase::SubmergeCd => {
                self.timer -= 1;
                if self.timer == 0 {
                    self.phase = Phase::Hidden;
                }
            }
            Phase::Hidden => {
                if senses.in_attack_range {
                    let span = (EMERGE_PAUSE_TICKS[1] - EMERGE_PAUSE_TICKS[0]) as u32 + 1;
                    self.phase = Phase::EmergePause;
                    self.timer = EMERGE_PAUSE_TICKS[0]
                        + psx_math::WideU::mul(self.random(), span).shr_u32(24) as u16;
                }
            }
            Phase::EmergePause => {
                self.timer -= 1;
                if self.timer == 0 {
                    self.choose_side(senses.hero_x, &mut step);
                }
            }
            Phase::Flip(right) => self.emerge_side(right, senses.hero_x, &mut step),
            Phase::Emerge => {
                self.timer -= 1;
                if self.timer == 0 {
                    self.charge(&mut step);
                }
            }
            Phase::Charge => {
                if senses.blocked || checker_entered {
                    self.submerge(0, &mut step);
                }
            }
            Phase::HitPush => {
                self.timer -= 1;
                if self.timer == 0 {
                    self.charge(&mut step);
                }
            }
            Phase::LeapAntic => {
                self.timer -= 1;
                if self.timer == 0 {
                    self.phase = Phase::LeapLaunch;
                    self.piece = Some(Piece::Leap);
                    self.speed = if self.speed < 0 { -LEAP_SPEED } else { LEAP_SPEED };
                    self.velocity = [self.speed, LEAP_RISE];
                    self.gravity = true;
                    self.play(Clip::Leap, &mut step);
                }
            }
            Phase::LeapLaunch => self.phase = Phase::InAir,
            Phase::InAir => {
                if senses.y <= self.start[1] {
                    // `Land`: gravity off, back on the start height, then `Submerge 1`.
                    self.gravity = false;
                    self.velocity[1] = 0;
                    step.teleport = Some([i32::MIN, self.start[1]]);
                    step.shake = true;
                    self.piece = None;
                    self.submerge(0, &mut step);
                }
            }
        }
        step
    }
    /// The caller moved the body; its velocity after terrain contacts.
    pub fn moved(&mut self, velocity: [i32; 2]) {
        if self.phase != Phase::Dead {
            self.velocity = velocity;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: [i32; 2] = [49 * ONE, 10 * ONE];

    fn run(m: &mut MegaMossCharger, senses: Senses, limit: u32, until: impl Fn(&MegaMossCharger) -> bool) -> u32 {
        for t in 0..limit {
            if until(m) {
                return t;
            }
            m.tick(senses, false);
        }
        panic!("not reached: {:?}", m.phase());
    }
    fn awake() -> MegaMossCharger {
        let mut m = MegaMossCharger::new(START, false, 7);
        run(&mut m, Senses::default(), 10, |m| m.phase() == Phase::Sleep);
        m
    }

    #[test]
    fn its_corpse_lands_steams_and_blows() {
        let mut m = awake();
        m.die(Some(-1));
        assert!(m.dead() && m.shown() && m.hurt_box().is_none() && m.dir() == -1);
        assert_eq!((m.corpse_tick(false), m.clip()), (CorpseCue::None, Clip::DeathFall));
        assert_eq!((m.corpse_tick(true), m.clip()), (CorpseCue::Land, Clip::Death));
        let wait = |m: &mut MegaMossCharger, want| (1..400).find(|_| {
            let cue = m.corpse_tick(true);
            assert!(cue == CorpseCue::None || cue == want);
            cue == want
        });
        assert_eq!(wait(&mut m, CorpseCue::Steam), Some(30));
        assert_eq!(wait(&mut m, CorpseCue::Blow), Some(240));
        assert!(m.dead() && !m.shown());
        assert_eq!(m.corpse_tick(true), CorpseCue::None);
    }
    #[test]
    fn it_sleeps_until_woken_shakes_roars_and_sinks() {
        let mut m = awake();
        assert!(m.hurt_box().is_none(), "no collider while it sleeps");
        let step = m.tick(Senses { in_wake_range: true, ..Senses::default() }, false);
        assert!(step.encountered);
        assert_eq!(run(&mut m, Senses::default(), 400, |m| m.phase() == Phase::Roar), SHAKE_TICKS as u32);
        assert_eq!(run(&mut m, Senses::default(), 400, |m| m.phase() == Phase::Submerge(0)), ROAR_TICKS as u32);
        let t = run(&mut m, Senses::default(), 400, |m| m.phase() == Phase::Hidden);
        assert_eq!(t, SUBMERGE_TICKS.iter().sum::<u16>() as u32 + SUBMERGE_CD_TICKS as u32);
        assert!(!m.shown() && m.invincible() && m.hurt_box().is_none());
    }

    #[test]
    fn a_knight_who_met_it_finds_it_hidden() {
        let mut m = MegaMossCharger::new(START, true, 7);
        m.tick(Senses::default(), true);
        assert_eq!(m.phase(), Phase::Hidden);
        assert!(!m.shown());
    }

    #[test]
    fn it_emerges_fourteen_from_the_knight_inside_the_arena() {
        let mut m = MegaMossCharger::new(START, true, 3);
        m.tick(Senses::default(), true);
        let hero_x = START[0];
        let s = Senses { hero_x, in_attack_range: true, ..Senses::default() };
        let mut appeared = None;
        for _ in 0..200 {
            let step = m.tick(s, true);
            if let Some(p) = step.teleport {
                appeared = Some(p);
                break;
            }
        }
        let p = appeared.expect("emerged");
        assert_eq!((p[0] - hero_x).abs(), APPEAR_DISTANCE);
        assert_eq!(m.dir(), if p[0] > hero_x { -1 } else { 1 });
        assert!(!m.invincible());
    }

    #[test]
    fn near_the_arena_end_it_comes_up_on_the_far_side() {
        let mut m = MegaMossCharger::new(START, true, 11);
        m.tick(Senses::default(), true);
        // 2 inside X Max: the right side is past it, so every emergence is on the left.
        let hero_x = m.range()[1] - 2 * ONE;
        for seed in 0..8u32 {
            let mut m = MegaMossCharger::new(START, true, seed);
            m.tick(Senses::default(), true);
            let s = Senses { hero_x, in_attack_range: true, ..Senses::default() };
            let p = loop {
                if let Some(p) = m.tick(s, true).teleport {
                    break p;
                }
            };
            assert_eq!(p[0], hero_x - APPEAR_DISTANCE);
            assert_eq!(m.dir(), 1);
        }
    }

    #[test]
    fn a_knight_beyond_the_arena_sends_it_back_under() {
        let mut m = MegaMossCharger::new(START, true, 5);
        m.tick(Senses::default(), true);
        let s = Senses { hero_x: m.range()[1] + ONE, in_attack_range: true, ..Senses::default() };
        run(&mut m, s, 100, |m| m.phase() == Phase::EmergePause);
        run(&mut m, s, 100, |m| m.phase() == Phase::Hidden);
    }

    #[test]
    fn never_more_than_three_charges_or_two_leaps_in_a_row() {
        let mut m = MegaMossCharger::new(START, true, 1);
        let mut run_len = [0u8; 2];
        let mut last = None;
        for _ in 0..200 {
            let mut step = Step::default();
            m.attack_choice(&mut step);
            let kind = (m.phase() == Phase::LeapAntic) as usize;
            if last == Some(kind) {
                run_len[kind] += 1;
            } else {
                run_len = [0; 2];
                run_len[kind] = 1;
            }
            last = Some(kind);
            assert!(run_len[0] <= MAX_CHARGES && run_len[1] <= MAX_LEAPS, "{run_len:?}");
        }
    }

    #[test]
    fn a_charge_ends_on_terrain_and_a_front_hit_pushes_it_back() {
        let mut m = MegaMossCharger::new(START, true, 9);
        m.speed = -CHARGE_SPEED;
        m.dir = -1;
        let mut step = Step::default();
        m.charge(&mut step);
        assert_eq!(m.velocity(), [-CHARGE_SPEED, 0]);
        // A rightward strike meets a leftward charge head on.
        m.struck(0);
        assert_eq!((m.phase(), m.velocity()), (Phase::HitPush, [HIT_PUSH, 0]));
        run(&mut m, Senses::default(), 30, |m| m.phase() == Phase::Charge);
        assert_eq!(m.velocity(), [-CHARGE_SPEED, 0]);
        // A strike from behind changes nothing.
        m.struck(2);
        assert_eq!(m.phase(), Phase::Charge);
        // The checker entering terrain ends it.
        m.tick(Senses { checker_in_terrain: true, ..Senses::default() }, true);
        assert_eq!(m.phase(), Phase::Submerge(0));
    }

    #[test]
    fn a_leap_has_no_collider_until_launch_and_lands_on_its_start_height() {
        let mut m = MegaMossCharger::new(START, true, 2);
        m.speed = CHARGE_SPEED;
        m.dir = 1;
        m.in_a_row = [MAX_CHARGES, 0];
        let mut step = Step::default();
        m.attack_choice(&mut step);
        assert_eq!(m.phase(), Phase::LeapAntic);
        assert!(m.hurt_box().is_none());
        run(&mut m, Senses { y: START[1] + ONE, ..Senses::default() }, 20, |m| m.phase() == Phase::InAir);
        assert_eq!(m.velocity(), [LEAP_SPEED, LEAP_RISE]);
        assert_eq!(m.hurt_box(), Some(LEAP_HIT));
        assert_eq!(m.gravity_scale(), LEAP_GRAVITY_SCALE_Q16);
        let step = m.tick(Senses { y: START[1] - 1, ..Senses::default() }, true);
        assert_eq!(step.teleport, Some([i32::MIN, START[1]]));
        assert_eq!((m.phase(), m.gravity_scale()), (Phase::Submerge(0), 0));
        assert_eq!(m.hurt_box(), Some(CROUCH_HIT), "after a leap only the crouch polygon");
    }
}
