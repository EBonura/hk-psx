//! Glowing Womb (charm 22): the Knight's `Hatchling Spawn` FSM and the `Knight Hatchling` it spawns.
//!
//! The spawner is `Hatchling Spawn` on the Knight's `Charm Effects` (resources.assets 4333, FSM component 22487).
//! `Check Equipped` tests `equippedCharm_22`; `Equipped` waits `Hatch Time` (4 s); `Can Hatch?` cancels back to it while
//! `disablePause` is set or `MPCharge` is below `Soul Cost` (8); `Check Count` cancels while `GetTagCount(Knight
//! Hatchling)` is not below `Hatchling Max` (4); `Hatch` sends `TakeMP(Soul Cost)` to the Knight and spawns `Knight
//! Hatchling` (resources.assets 4832) at his position. `LEAVING SCENE` counts what is alive (`Count Remaining`); on
//! `LEVEL LOADED` (`Charms Allowed?`) it waits 0.1 s and for the Knight to be in position (`Respawn Pause`) and spawns
//! that many again at him with `QUICK SPAWN`, then starts over at `Check Equipped`. Unequipped, it sends `K HATCHLING
//! END`, which the Hero Death FSM (resources.assets 21158, `Send Events`) also sends when he dies.
//!
//! The hatchling is the `KnightHatchling` script (Assembly-CSharp IL): a gravity-free body of mass 1 whose
//! `FixedUpdate` runs one state a 50 Hz step (here from an accumulator inside the 60 Hz tick, as `crate::shade`):
//! - `Follow`: `DoChase(hero, 2, Clamp(heroDistance + 4, 4, 18), 40, targetRadius, 0.9, offset)` with `targetRadius`
//!   drawn from 0.1..0.75 and `offset` from (-3.5..3.5, 0.25..2) at each entry, then `DoBuzz(0.75, 1, 18, 80, 110,
//!   (50, 50))`; more than 10 / 1.15 units from the Knight for 4 s (`awayTimer`) is `Tele`.
//! - `Tele`: no terrain collider, `DoChase(hero, 2, 25, 150, 0, 0, (0, -0.5))` until within 1 of him, then `TeleEnd`
//!   (`Tele End`, speed times 0.7 a step for the clip) back into `Follow`.
//! - `Attack`: entered when its `Enemy Range` (a circle of 10.99) holds an enemy in sight (a `Linecast` on Terrain and
//!   Soft Terrain finds nothing); `damageDealt` 9 for 2 s of `DoChaseSimple(target, 25, 100)`, then `Follow`. A hit it
//!   lands (`HIT LANDED`: `HealthManager.TakeDamage`, or `Invincible` for a blocked one) is `Explode`: one step, its
//!   collider off, the speed zero, `Burst`, gone.
//! - `BenchRestStart` / `BenchRestLower` / `BenchResting`: on `BENCHREST` (and when it hatches with the Knight at a
//!   bench) it buzzes 2 to 5 s over the spot, sinks with a force of 5 until its `Ground Range` touches ground, and sits
//!   (`Rest Start`); `BENCHREST END` plays `Rest End` and follows again.
//! `DoFace` turns it by its speed with `TurnToFly` / `TurnToAttack` and a pause between turns. `ObjectBounce` (factor
//! 0.4) turns it off terrain.
//!
//! The caller owns the body: it moves `position` by `velocity` against the room's terrain while `terrain` is on, reports
//! what stopped it (`moved`), tells it whether its `Ground Range` touches ground, finds the enemies in range and sight
//! (`wants_target`, `acquire`), tests the damager against them and reports a landed hit (`hit_landed`). One tick is
//! 1/60 s; positions are Q16 world units, velocities Q16 units a second.
use crate::buzz::{BuzzRange, IdleBuzz};
use crate::fixed::{clamp_magnitude, diff8, hypot};
use crate::ONE;
use crate::fixed::mul_div_i32;
use psx_math::int32::mul_shr_i32;

/// What Glowing Womb composes into `HeroParams` (host/charms.py reads it from `Hatchling Spawn` and the prefab's
/// `KnightHatchling`). Zero `hatch_ticks` is the charm not worn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WombParams {
    /// `Hatch Time` (4 s) as 60 Hz ticks: `Equipped`'s `Wait`.
    pub hatch_ticks: u16,
    /// `Soul Cost` (8): the `MPCharge` `Can Hatch?` needs and `Hatch`'s `TakeMP` spends.
    pub soul_cost: u16,
    /// `Hatchling Max` (4).
    pub max: u8,
    /// `normalDetails.damage` (9): `damageDealt` of its `DamageEnemies` while it attacks.
    pub damage: u16,
}
impl WombParams {
    pub const OFF: Self = Self { hatch_ticks: 0, soul_cost: 0, max: 0, damage: 0 };
    pub fn on(&self) -> bool {
        self.hatch_ticks != 0
    }
}

/// `Respawn Pause`'s `Wait` 0.1 s.
pub const RESPAWN_PAUSE_TICKS: u16 = 6;
/// `Enemy Range`'s CircleCollider2D radius (resources.assets 13589).
pub const ENEMY_RANGE: i32 = 720_241; // 10.99
/// The `Damager` child's trigger circle (13628, a `DamageEnemies` of attack type Generic, ignoreInvuln, direction 0) and
/// the `Terrain Detector`'s solid one (13584): the same offset and radius, in the sprite's own facing (left).
pub const BODY_OFFSET: [i32; 2] = [-7_864, -7_209]; // (-0.12, -0.11)
pub const BODY_RADIUS: i32 = 25_559; // 0.39
/// `Ground Pos` (11628) below the origin, against the terrain circle's lowest point: how far `BenchResting`'s ground
/// snap lowers a body resting on that circle.
pub const REST_SINK: i32 = 13_763; // 0.71 - (0.11 + 0.39)

/// One source fixed step, in Q16 seconds (`Time.fixedDeltaTime`).
const STEP: i32 = ONE / 50;
const TARGET_RADIUS: [i32; 2] = [6_554, 49_152]; // 0.1, 0.75
const OFFSET_X: i32 = 229_376; // 3.5
const OFFSET_Y: [i32; 2] = [16_384, 2 * ONE]; // 0.25, 2
const FOLLOW_DISTANCE: i32 = 2 * ONE;
const FOLLOW_SPEED: [i32; 2] = [4 * ONE, 18 * ONE];
const FOLLOW_FORCE: i32 = 40 * ONE;
const FOLLOW_DECELERATION: i32 = 58_982; // 0.9
const FOLLOW_BUZZ: BuzzRange = BuzzRange {
    speed_max: 18 * ONE,
    acceleration: [80 * ONE, 110 * ONE],
    roaming: [50 * ONE, 50 * ONE],
    wait: [49_152, ONE],
};
/// `GetHeroDistance() * 1.15 > 10`.
const AWAY_DISTANCE: i32 = 10 * ONE;
/// `awayTimer += fixedDeltaTime` until it reaches 4: 201 float steps.
pub const AWAY_STEPS: u16 = 201;
const TELE_SPEED: i32 = 25 * ONE;
const TELE_FORCE: i32 = 150 * ONE;
const TELE_OFFSET: i32 = -ONE / 2;
const TELE_ARRIVED: i32 = ONE;
/// `TeleEnd`: `Tele End` (4 frames at 15 fps) in fixed steps, speed times 0.7 each.
pub const TELE_END_STEPS: u8 = 14;
const TELE_END_DECELERATION: i32 = 45_875; // 0.7
const ATTACK_SPEED: i32 = 25 * ONE;
const ATTACK_FORCE: i32 = 100 * ONE;
/// `Time.time > attackFinishTime` (entry time + 2) on the 101st step after the entry.
pub const ATTACK_STEPS: u16 = 100;
/// `Spawn`: 45 units a second at 40 to 140 degrees, times 0.8 a step for `Hatch` (6 frames at 12 fps).
const HATCH_SPEED: i32 = 45 * ONE;
const HATCH_ANGLE_Q12: [i32; 2] = [455, 1_593];
pub const HATCH_STEPS: u8 = 25;
const SPAWN_DECELERATION: i32 = 52_429; // 0.8
/// `Explode`'s `WaitForSeconds` of `Burst` (6 frames at 20 fps).
pub const BURST_TICKS: u8 = 18;
/// `CharmsEnd`: `Tele Start` (5 frames at 20 fps) in fixed steps, speed times 0.8 each.
pub const CHARMS_END_STEPS: u8 = 13;
/// `WakeUp`'s `WaitForSeconds` of `Rest End` (3 frames at 12 fps).
pub const WAKE_TICKS: u8 = 15;
const BENCH_WAIT: [i32; 2] = [2 * ONE, 5 * ONE];
const BENCH_BUZZ: BuzzRange = BuzzRange {
    speed_max: 2 * ONE,
    acceleration: [30 * ONE, 50 * ONE],
    roaming: [ONE, ONE],
    wait: [49_152, ONE],
};
const LOWER_FORCE: i32 = -5 * ONE;
const LOWER_DECELERATION: i32 = 55_706; // 0.85
/// `DoFace`'s pause between turns: 0.5 s flying, 0.1 s attacking.
const TURN_PAUSE_FLY: i32 = ONE / 2;
const TURN_PAUSE_ATTACK: i32 = 6_554;
/// `ObjectBounce`: bounceFactor 0.4 times `Random.Range(0.8, 1.2)`, above a speed of 1.
const BOUNCE: [i32; 2] = [20_972, 31_457]; // 0.32, 0.48
const BOUNCE_SPEED: i32 = ONE;

/// The hatchling's tk2d clips (library resources.assets 21691), in the order host/ability_art.py `WOMB_CLIPS` cooks
/// them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Clip {
    Hatch,
    Fly,
    TurnToFly,
    Attack,
    TurnToAttack,
    Burst,
    TeleStart,
    TeleEnd,
    RestStart,
    RestEnd,
}

/// `KnightHatchling.State`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    None,
    Follow,
    Tele,
    Attack,
    BenchRestStart,
    BenchRestLower,
    BenchResting,
}

/// The coroutine running, if any.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Routine {
    None,
    /// `Spawn`'s first `yield null`.
    SpawnWait,
    Hatch,
    TeleEnd,
    /// `Explode`'s `WaitForFixedUpdate`, then its `Burst`.
    Explode,
    Burst,
    CharmsEnd,
    WakeUp,
}

/// What the caller reads of the world for one tick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Senses {
    /// The Knight's position.
    pub hero: [i32; 2],
    /// The attacked enemy's position while it exists; `None` once it is gone (Unity's null), which ends the attack.
    pub target: Option<[i32; 2]>,
    /// Its `Ground Range` touches terrain.
    pub grounded: bool,
    /// PlayerData `atBench`, which the end of `Spawn` reads.
    pub at_bench: bool,
}

/// The sounds and effects of one tick.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Step {
    /// `Spawn` hatched it: `birthSound` and its `SpawnBlood` at the Knight.
    pub birth: bool,
    /// `Attack`'s entry: `attackChargeClip`.
    pub charge: bool,
    /// `Explode`: `explodeSound`.
    pub explode: bool,
    /// Its looping `AudioSource` was started (`Some(true)`) or stopped.
    pub buzz: Option<bool>,
    /// `BenchResting`'s entry: lower the body onto the ground it touches (`REST_SINK`).
    pub rest: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hatchling {
    pub position: [i32; 2],
    velocity: [i32; 2],
    /// `AddForce` this step, applied by the physics step after the script.
    force: [i32; 2],
    state: State,
    last: State,
    routine: Routine,
    left: u8,
    quick: bool,
    /// 1 faces right, -1 left (the sprite faces left at a positive scale).
    facing: i8,
    pause: i32,
    buzz: IdleBuzz,
    target_radius: i32,
    offset: [i32; 2],
    away: u16,
    steps: u16,
    bench_steps: u16,
    target: bool,
    ranging: bool,
    collider: bool,
    terrain: bool,
    kinematic: bool,
    visible: bool,
    damage: u16,
    dealt: u16,
    clip: Clip,
    clip_age: u16,
    rng: u32,
    accumulator: u8,
    gone: bool,
}

impl Hatchling {
    /// `SpawnObjectFromGlobalPool` at `at` (`OnEnable`: hidden, no collider, no range, State None, then `Spawn`).
    /// `quick` is `QUICK SPAWN` (a gate's respawn): no `Hatch`. `damage` is `details.damage` as `OnEnable` leaves it.
    pub fn spawn(at: [i32; 2], quick: bool, damage: u16, seed: u32) -> Self {
        Self {
            position: at,
            velocity: [0; 2],
            force: [0; 2],
            state: State::None,
            last: State::None,
            routine: Routine::SpawnWait,
            left: 0,
            quick,
            facing: -1,
            pause: 0,
            buzz: IdleBuzz::new(at),
            target_radius: 0,
            offset: [0; 2],
            away: 0,
            steps: 0,
            bench_steps: 0,
            target: false,
            ranging: false,
            collider: false,
            terrain: true,
            kinematic: false,
            visible: false,
            damage,
            dealt: 0,
            clip: Clip::Fly,
            clip_age: 0,
            rng: seed | 1,
            accumulator: 0,
            gone: false,
        }
    }
    fn random(&mut self) -> u32 {
        self.rng = psx_fx::NrLcg::step(self.rng);
        self.rng >> 8
    }
    fn range(&mut self, low: i32, high: i32) -> i32 {
        crate::fixed::range24(self.random(), low, high)
    }
    fn play(&mut self, clip: Clip) {
        self.clip = clip;
        self.clip_age = 0;
    }
    /// One 60 Hz tick.
    pub fn tick(&mut self, senses: &Senses) -> Step {
        let mut step = Step::default();
        if self.gone {
            return step;
        }
        self.clip_age = self.clip_age.saturating_add(1);
        match self.routine {
            Routine::SpawnWait => {
                step.buzz = Some(true);
                self.visible = true;
                if self.quick {
                    self.routine = Routine::None;
                    self.end_spawn(senses.at_bench);
                } else {
                    self.play(Clip::Hatch);
                    let q12 = self.range(HATCH_ANGLE_Q12[0], HATCH_ANGLE_Q12[1]) as u16;
                    let cos = mul_shr_i32(HATCH_SPEED, crate::fixed::cos_q12(q12), 12);
                    let sin = mul_shr_i32(HATCH_SPEED, crate::fixed::sin_q12(q12), 12);
                    self.velocity = [cos, sin].map(|v| mul_shr_i32(v, SPAWN_DECELERATION, 16));
                    step.birth = true;
                    self.routine = Routine::Hatch;
                    self.left = HATCH_STEPS;
                }
            }
            Routine::Burst | Routine::WakeUp => {
                self.left -= 1;
                if self.left == 0 {
                    if self.routine == Routine::Burst {
                        self.gone = true;
                        return step;
                    }
                    self.routine = Routine::None;
                    self.state = State::Follow;
                }
            }
            _ => {}
        }
        self.accumulator += 50;
        if self.accumulator >= 60 {
            self.accumulator -= 60;
            self.fixed(senses, &mut step);
        }
        step
    }
    /// The end of `Spawn`: `BenchRestStart` with the Knight at a bench, else `Follow`.
    fn end_spawn(&mut self, at_bench: bool) {
        self.state = if at_bench { State::BenchRestStart } else { State::Follow };
    }
    /// One 50 Hz step: `FixedUpdate`, the physics step's forces, then the coroutines waiting on it.
    fn fixed(&mut self, senses: &Senses, step: &mut Step) {
        if self.routine == Routine::Explode {
            // `Explode`, after its `WaitForFixedUpdate`.
            self.collider = false;
            step.explode = true;
            self.velocity = [0; 2];
            self.play(Clip::Burst);
            self.routine = Routine::Burst;
            self.left = BURST_TICKS;
        }
        self.update(senses, step);
        if !self.kinematic {
            self.velocity[0] += self.force[0] / 50;
            self.velocity[1] += self.force[1] / 50;
        }
        self.force = [0; 2];
        let deceleration = match self.routine {
            Routine::Hatch | Routine::CharmsEnd => SPAWN_DECELERATION,
            Routine::TeleEnd => TELE_END_DECELERATION,
            _ => return,
        };
        self.left -= 1;
        if self.left != 0 {
            self.velocity = self.velocity.map(|v| mul_shr_i32(v, deceleration, 16));
            return;
        }
        match self.routine {
            Routine::Hatch => self.end_spawn(senses.at_bench),
            Routine::TeleEnd => self.state = State::Follow,
            _ => {
                self.visible = false;
                self.gone = true;
            }
        }
        self.routine = Routine::None;
    }
    /// `KnightHatchling.FixedUpdate`.
    fn update(&mut self, senses: &Senses, step: &mut Step) {
        let current = self.state;
        let entering = current != self.last;
        let mut next = current;
        let hero = senses.hero;
        match current {
            State::Follow => {
                if entering {
                    self.dealt = 0;
                    self.collider = true;
                    self.ranging = true;
                    self.play(Clip::Fly);
                    step.buzz = Some(true);
                    self.kinematic = false;
                    self.target_radius = self.range(TARGET_RADIUS[0], TARGET_RADIUS[1]);
                    self.offset = [self.range(-OFFSET_X, OFFSET_X), self.range(OFFSET_Y[0], OFFSET_Y[1])];
                    self.away = 0;
                }
                let distance = self.distance_to(hero);
                let speed = (distance + 4 * ONE).clamp(FOLLOW_SPEED[0], FOLLOW_SPEED[1]);
                self.face(entering, Clip::TurnToFly, TURN_PAUSE_FLY);
                let goal = [hero[0] + self.offset[0], hero[1] + self.offset[1]];
                self.chase(goal, FOLLOW_DISTANCE, speed, FOLLOW_FORCE, self.target_radius, FOLLOW_DECELERATION);
                self.do_buzz(entering, &FOLLOW_BUZZ);
                if mul_div_i32(distance, 115, 100) > AWAY_DISTANCE {
                    self.away += 1;
                    if self.away >= AWAY_STEPS {
                        next = State::Tele;
                    }
                } else {
                    self.away = 0;
                }
            }
            State::Tele => {
                if entering {
                    step.buzz = Some(false);
                    self.play(Clip::TeleStart);
                    self.ranging = false;
                    self.terrain = false;
                }
                self.chase([hero[0], hero[1] + TELE_OFFSET], FOLLOW_DISTANCE, TELE_SPEED, TELE_FORCE, 0, 0);
                if self.distance_to(hero) < TELE_ARRIVED {
                    next = State::None;
                    // `TeleEnd`: the terrain collider back, the loop, `Tele End`, and the first slowing before its yield.
                    self.terrain = true;
                    step.buzz = Some(true);
                    self.play(Clip::TeleEnd);
                    self.velocity = self.velocity.map(|v| mul_shr_i32(v, TELE_END_DECELERATION, 16));
                    self.routine = Routine::TeleEnd;
                    self.left = TELE_END_STEPS;
                }
            }
            State::Attack => {
                if entering {
                    step.buzz = Some(false);
                    step.charge = true;
                    self.play(Clip::Attack);
                    self.ranging = false;
                    self.dealt = self.damage;
                    self.steps = 0;
                } else {
                    self.steps += 1;
                }
                match senses.target {
                    Some(at) if self.steps <= ATTACK_STEPS => {
                        self.face(entering, Clip::TurnToAttack, TURN_PAUSE_ATTACK);
                        let pull = self.pull(at, ATTACK_FORCE);
                        self.add_force(pull);
                        clamp_magnitude(&mut self.velocity, ATTACK_SPEED);
                    }
                    _ => {
                        self.target = false;
                        next = State::Follow;
                    }
                }
            }
            State::BenchRestStart => {
                if entering {
                    self.velocity = [0; 2];
                    self.play(Clip::Fly);
                    let wait = self.range(BENCH_WAIT[0], BENCH_WAIT[1]);
                    self.bench_steps = ((wait * 50 + ONE - 1) / ONE) as u16;
                    self.steps = 0;
                } else {
                    self.steps += 1;
                }
                if self.steps < self.bench_steps {
                    self.do_buzz(entering, &BENCH_BUZZ);
                    self.face(entering, Clip::TurnToFly, TURN_PAUSE_FLY);
                } else {
                    next = State::BenchRestLower;
                }
            }
            State::BenchRestLower => {
                if entering {
                    self.play(Clip::Fly);
                    self.kinematic = false;
                }
                self.add_force([0, LOWER_FORCE]);
                self.velocity[0] = mul_shr_i32(self.velocity[0], LOWER_DECELERATION, 16);
                self.face(entering, Clip::TurnToFly, TURN_PAUSE_FLY);
                if senses.grounded {
                    next = State::BenchResting;
                    step.buzz = Some(false);
                    self.kinematic = true;
                    self.velocity = [0; 2];
                    self.play(Clip::RestStart);
                    step.rest = true;
                }
            }
            State::None | State::BenchResting => {}
        }
        self.last = current;
        self.state = next;
    }
    fn add_force(&mut self, f: [i32; 2]) {
        self.force[0] += f[0];
        self.force[1] += f[1];
    }
    /// `Vector2.Distance(position, hero)`.
    fn distance_to(&self, at: [i32; 2]) -> i32 {
        (hypot(diff8(at[0], self.position[0]), diff8(at[1], self.position[1])) << 8) as i32
    }
    /// `ClampMagnitude(goal - position, 1) * force`, and the distance it was measured over (Q8).
    fn pull_measured(&self, goal: [i32; 2], force: i32) -> ([i32; 2], i32) {
        let (dx, dy) = (diff8(goal[0], self.position[0]), diff8(goal[1], self.position[1]));
        let d = hypot(dx, dy) as i32;
        let divisor = d.max(256);
        ([mul_div_i32(dx, force, divisor), mul_div_i32(dy, force, divisor)], d)
    }
    fn pull(&self, goal: [i32; 2], force: i32) -> [i32; 2] {
        self.pull_measured(goal, force).0
    }
    /// `DoChase(target, distance, maxSpeed, accelerationForce, targetRadius, deceleration, offset)`, `goal` being the target
    /// plus the offset: outside the band of `radius` about `distance` it pushes toward the goal (away inside `distance`)
    /// and clamps the speed; inside the band it slows each axis by `deceleration`.
    fn chase(&mut self, goal: [i32; 2], distance: i32, speed_max: i32, force: i32, radius: i32, deceleration: i32) {
        let (pull, d) = self.pull_measured(goal, force);
        if d <= (distance - radius) >> 8 || d >= (distance + radius) >> 8 {
            let away = d < distance >> 8;
            self.add_force(if away { [-pull[0], -pull[1]] } else { pull });
            clamp_magnitude(&mut self.velocity, speed_max);
        } else {
            self.velocity = self.velocity.map(|v| mul_shr_i32(v, deceleration, 16));
        }
    }
    /// `DoBuzz` with this state's arguments; its roaming origin is taken again on a state's first step.
    fn do_buzz(&mut self, entering: bool, buzz: &BuzzRange) {
        if entering {
            self.buzz.enter(self.position);
        }
        let rng = &mut self.rng;
        let mut range = |low, high| {
            *rng = psx_fx::NrLcg::step(*rng);
            crate::fixed::range24(*rng >> 8, low, high)
        };
        self.buzz.step_range(self.position, &mut self.velocity, buzz, &mut range);
    }
    /// `DoFace(spriteFacesRight false, playNewAnimation, turn, pauseBetweenTurns, pause)`: a speed to the right faces it
    /// right, anything else left, with the turn clip from its first frame, at most once per `pause`.
    fn face(&mut self, entering: bool, turn: Clip, pause: i32) {
        if entering {
            self.pause = 0;
        }
        if self.pause <= 0 {
            let want = if self.velocity[0] > 0 { 1 } else { -1 };
            if self.facing != want {
                self.facing = want;
                self.pause = pause;
                self.play(turn);
            }
        }
        self.pause -= STEP;
    }
    /// The body after the caller's move: `blocked` is the axes terrain stopped it on. `ObjectBounce` throws it back off
    /// the contact at 0.4 of its speed (times 0.8 to 1.2) when it hit faster than 1; slower, the contact only stops it.
    pub fn moved(&mut self, blocked: [bool; 2]) {
        if !(blocked[0] || blocked[1]) {
            return;
        }
        let v = self.velocity;
        let fast = crate::fixed::sum_sq(v[0] >> 8, v[1] >> 8) > crate::fixed::square(BOUNCE_SPEED >> 8);
        let factor = self.range(BOUNCE[0], BOUNCE[1]);
        for axis in 0..2 {
            let turned = if blocked[axis] { -v[axis] } else { v[axis] };
            self.velocity[axis] = if fast {
                mul_shr_i32(turned, factor, 16)
            } else if blocked[axis] {
                0
            } else {
                v[axis]
            };
        }
    }
    /// It is in `Follow` with its `Enemy Range` live and nothing to attack: the caller looks for an enemy.
    pub fn wants_target(&self) -> bool {
        !self.gone && self.ranging && !self.target && self.state == State::Follow
    }
    /// `Enemy Range`'s `OnTriggerStayed`: an enemy in range and in sight is the target, and `Follow` becomes `Attack`.
    pub fn acquire(&mut self) {
        if self.wants_target() {
            self.target = true;
            self.state = State::Attack;
        }
    }
    /// `HIT LANDED` (`FsmHitLanded`): State None, no more damage, `Explode`.
    pub fn hit_landed(&mut self) {
        if self.dealt == 0 || self.gone {
            return;
        }
        self.state = State::None;
        self.dealt = 0;
        self.routine = Routine::Explode;
    }
    /// `K HATCHLING END` / `ALL CHARMS END` (`FsmCharmsEnd`): `Tele Start`, slowing, then gone.
    pub fn charms_end(&mut self) {
        if self.gone || matches!(self.routine, Routine::Explode | Routine::Burst | Routine::CharmsEnd) {
            return;
        }
        self.state = State::None;
        self.play(Clip::TeleStart);
        self.velocity = self.velocity.map(|v| mul_shr_i32(v, SPAWN_DECELERATION, 16));
        self.routine = Routine::CharmsEnd;
        self.left = CHARMS_END_STEPS;
    }
    /// `HAZARD RELOAD` (`FsmHazardReload`): recycled at once.
    pub fn hazard_reload(&mut self) {
        self.gone = true;
    }
    /// `BENCHREST`.
    pub fn bench_rest_start(&mut self) {
        if !self.gone {
            self.state = State::BenchRestStart;
        }
    }
    /// `BENCHREST END`: from `BenchResting`, `WakeUp` (`Rest End`, then `Follow`); from anything else, `Follow`.
    pub fn bench_rest_end(&mut self) {
        if self.gone {
            return;
        }
        if self.state == State::BenchResting {
            self.play(Clip::RestEnd);
            self.routine = Routine::WakeUp;
            self.left = WAKE_TICKS;
        } else if self.routine == Routine::None {
            self.state = State::Follow;
        }
    }
    /// The damager while it can land a hit: its centre and radius.
    pub fn damager(&self) -> Option<([i32; 2], i32)> {
        (self.collider && self.dealt != 0 && self.state == State::Attack).then(|| (self.body_centre(), BODY_RADIUS))
    }
    /// The damage its hit deals.
    pub fn damage(&self) -> u16 {
        self.dealt
    }
    /// The centre of its terrain and damage circles, which turn with it.
    pub fn body_centre(&self) -> [i32; 2] {
        [self.position[0] - BODY_OFFSET[0] * i32::from(self.facing), self.position[1] + BODY_OFFSET[1]]
    }
    pub fn velocity(&self) -> [i32; 2] {
        self.velocity
    }
    /// The body moves under physics (not kinematic, and not gone).
    pub fn moving(&self) -> bool {
        !self.gone && !self.kinematic
    }
    /// The terrain collider is on (off while it teleports).
    pub fn terrain(&self) -> bool {
        self.terrain
    }
    pub fn state(&self) -> State {
        self.state
    }
    pub fn gone(&self) -> bool {
        self.gone
    }
    pub fn visible(&self) -> bool {
        self.visible && !self.gone
    }
    pub fn facing(&self) -> i32 {
        i32::from(self.facing)
    }
    /// The clip and its age in ticks.
    pub fn clip(&self) -> (Clip, u16) {
        (self.clip, self.clip_age)
    }
    /// It is exploding (`Explode` or its `Burst`).
    pub fn exploding(&self) -> bool {
        matches!(self.routine, Routine::Explode | Routine::Burst)
    }
}

/// `Hatchling Spawn`'s states that wait on something.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Spawning {
    Unequipped,
    /// `Equipped`'s `Wait` of `Hatch Time`.
    Equipped,
    /// `Count Remaining`, waiting for `LEVEL LOADED`.
    Remaining,
    /// `Respawn Pause`.
    Pause,
}

/// What `Hatchling Spawn` does in one tick.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SpawnStep {
    /// `Hatch`: take `Soul Cost` and spawn one at the Knight.
    pub hatch: bool,
    /// `Respawn` this many with `QUICK SPAWN` at the Knight.
    pub respawn: u8,
    /// `Unequipped`: `K HATCHLING END` to every hatchling.
    pub end_all: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spawner {
    state: Spawning,
    left: u16,
    remaining: u8,
    equipped: bool,
}

impl Default for Spawner {
    fn default() -> Self {
        Self::new()
    }
}

impl Spawner {
    pub const fn new() -> Self {
        Self { state: Spawning::Unequipped, left: 0, remaining: 0, equipped: false }
    }
    /// One tick. `live` is `GetTagCount(Knight Hatchling)`, `soul` the vessel's `MPCharge`, `paused` PlayerData
    /// `disablePause`. A change of the charm is `CHARM EQUIP CHECK`.
    pub fn tick(&mut self, p: &WombParams, live: u8, soul: u16, paused: bool) -> SpawnStep {
        let mut step = SpawnStep::default();
        if p.on() != self.equipped {
            self.equipped = p.on();
            self.check_equipped(p, &mut step);
        }
        match self.state {
            Spawning::Equipped => {
                self.left = self.left.saturating_sub(1);
                if self.left == 0 {
                    // `Can Hatch?` and `Check Count`; a cancel and a hatch both wait `Hatch Time` again.
                    step.hatch = !paused && soul >= p.soul_cost && live < p.max;
                    self.left = p.hatch_ticks;
                }
            }
            Spawning::Pause => {
                self.left = self.left.saturating_sub(1);
                if self.left == 0 {
                    step.respawn = self.remaining;
                    self.remaining = 0;
                    self.check_equipped(p, &mut step);
                }
            }
            Spawning::Unequipped | Spawning::Remaining => {}
        }
        step
    }
    /// `Check Equipped`: `Wait for Hero` then `Equipped`, or `Unequipped`.
    fn check_equipped(&mut self, p: &WombParams, step: &mut SpawnStep) {
        if p.on() {
            self.state = Spawning::Equipped;
            self.left = p.hatch_ticks;
        } else {
            self.state = Spawning::Unequipped;
            step.end_all = true;
        }
    }
    /// `LEAVING SCENE`: `Count Remaining` keeps `live` for the next scene; with none it starts over.
    pub fn leaving_scene(&mut self, p: &WombParams, live: u8) -> SpawnStep {
        let mut step = SpawnStep::default();
        if live == 0 {
            self.check_equipped(p, &mut step);
        } else {
            self.state = Spawning::Remaining;
            self.remaining = live;
        }
        step
    }
    /// `LEVEL LOADED` in a gameplay scene with charms allowed: `Respawn Pause`. The caller ticks the spawner only while
    /// the Knight is in position (`WaitForHeroInPosition`).
    pub fn level_loaded(&mut self) {
        if self.state == Spawning::Remaining {
            self.state = Spawning::Pause;
            self.left = RESPAWN_PAUSE_TICKS;
        }
    }
    /// Ticks left of `Equipped`'s wait (for the walks).
    pub fn hatch_in(&self) -> Option<u16> {
        (self.state == Spawning::Equipped).then_some(self.left)
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    const P: WombParams = WombParams { hatch_ticks: 240, soul_cost: 8, max: 4, damage: 9 };
    fn senses(hero: [i32; 2]) -> Senses {
        Senses { hero, target: None, grounded: false, at_bench: false }
    }
    /// Ticks a free body (no terrain) with the Knight at `hero`, moving it by its speed.
    fn fly(h: &mut Hatchling, s: &Senses, ticks: u32) {
        for _ in 0..ticks {
            h.tick(s);
            if h.moving() {
                h.position[0] += h.velocity[0] / 60;
                h.position[1] += h.velocity[1] / 60;
            }
        }
    }
    fn hatched(seed: u32) -> Hatchling {
        let mut h = Hatchling::spawn([0; 2], false, 9, seed);
        fly(&mut h, &senses([0; 2]), 1);
        h
    }

    #[test]
    fn the_spawner_hatches_every_hatch_time_with_soul_and_room() {
        let mut s = Spawner::new();
        let mut first = None;
        for t in 1..=600u32 {
            let step = s.tick(&P, 0, 33, false);
            if step.hatch && first.is_none() {
                first = Some(t);
            }
        }
        assert_eq!(first, Some(240), "Equipped waits Hatch Time from the equip");
        // Below the cost, at the maximum, or with pause disabled: no hatch, and the wait starts again.
        for (live, soul, paused) in [(0, 7, false), (4, 99, false), (0, 99, true)] {
            let mut s = Spawner::new();
            assert!((0..1000).all(|_| !s.tick(&P, live, soul, paused).hatch));
            assert_eq!(s.hatch_in(), Some(240 - 1000 % 240));
        }
    }
    #[test]
    fn a_gate_carries_the_live_count_and_unequipping_ends_them() {
        let mut s = Spawner::new();
        s.tick(&P, 0, 0, false);
        assert_eq!(s.leaving_scene(&P, 3), SpawnStep::default());
        assert_eq!(s.tick(&P, 0, 99, false), SpawnStep::default(), "nothing until LEVEL LOADED");
        s.level_loaded();
        let steps: std::vec::Vec<_> = (0..RESPAWN_PAUSE_TICKS).map(|_| s.tick(&P, 0, 99, false)).collect();
        assert_eq!(steps.iter().map(|s| s.respawn).sum::<u8>(), 3);
        assert_eq!(steps.last().unwrap().respawn, 3, "after Respawn Pause's 0.1 s");
        assert_eq!(s.hatch_in(), Some(240), "then Check Equipped starts the wait again");
        assert!(s.leaving_scene(&P, 0) == SpawnStep::default() && s.hatch_in() == Some(240));
        assert!(s.tick(&WombParams::OFF, 2, 99, false).end_all);
    }
    #[test]
    fn a_hatch_flies_up_at_forty_five_slowing_then_follows() {
        for seed in 0..32 {
            let h = hatched(seed);
            let v = h.velocity();
            // 45 at 40..140 degrees, times 0.8 before the first yield.
            let speed = hypot(v[0] >> 8, v[1] >> 8) as i32;
            assert!((speed - 36 * 256).abs() < 64, "{speed}");
            assert!(v[1] > mul_shr_i32(36 * ONE, 41_000, 16), "upward: {v:?}");
            assert_eq!(h.clip().0, Clip::Hatch);
            let mut h = h;
            let mut steps = 0;
            while h.state() == State::None {
                fly(&mut h, &senses([0; 2]), 1);
                steps += u32::from(h.accumulator < 50);
            }
            assert_eq!(steps, u32::from(HATCH_STEPS));
            assert_eq!(h.state(), State::Follow);
        }
    }
    #[test]
    fn following_stays_near_the_knight_and_never_outruns_the_clamp() {
        let mut h = Hatchling::spawn([3 * ONE, 0], true, 9, 7);
        let s = senses([0; 2]);
        let mut worst = 0;
        for t in 0..1200 {
            fly(&mut h, &s, 1);
            let v = h.velocity();
            worst = worst.max(v[0].abs()).max(v[1].abs());
            if t > 300 {
                assert!(h.distance_to([0; 2]) < 8 * ONE, "it strays at {t}: {:?}", h.position);
            }
        }
        // 18 a side from DoBuzz, plus at most one step of DoChase's force (40 / 50).
        assert!(worst <= 18 * ONE + 40 * ONE / 50 + 64, "{worst}");
        assert_eq!(h.state(), State::Follow);
    }
    #[test]
    fn four_seconds_beyond_ten_over_one_fifteen_is_a_teleport_home() {
        let mut h = Hatchling::spawn([0; 2], true, 9, 3);
        let far = senses([9 * ONE, 0]); // 9 * 1.15 > 10
        fly(&mut h, &far, 1);
        let mut steps = 0;
        while h.state() == State::Follow {
            h.position = [0; 2];
            fly(&mut h, &far, 1);
            steps += u32::from(h.accumulator < 50);
            assert!(steps <= u32::from(AWAY_STEPS) + 1);
        }
        assert_eq!(steps, u32::from(AWAY_STEPS), "the step awayTimer reaches 4");
        assert_eq!(h.state(), State::Tele);
        // 8.6 units is not far: the timer never runs.
        let mut h = Hatchling::spawn([0; 2], true, 9, 3);
        for _ in 0..600 {
            h.position = [0; 2];
            fly(&mut h, &senses([563_610, 0]), 1);
        }
        assert_eq!(h.state(), State::Follow);
    }
    #[test]
    fn the_teleport_reaches_the_knight_without_terrain_then_ends_into_follow() {
        let mut h = Hatchling::spawn([0; 2], true, 9, 11);
        let far = senses([30 * ONE, 0]);
        fly(&mut h, &far, 1);
        h.state = State::Tele;
        fly(&mut h, &far, 2);
        assert!(!h.terrain() && h.clip().0 == Clip::TeleStart);
        let mut ticks = 0;
        while h.state() == State::Tele {
            fly(&mut h, &far, 1);
            ticks += 1;
            assert!(h.velocity()[0].abs() <= TELE_SPEED + TELE_FORCE / 50 + 64);
            assert!(ticks < 600, "never arrives");
        }
        assert!(h.terrain() && h.clip().0 == Clip::TeleEnd && h.state() == State::None);
        let mut steps = 0;
        while h.state() == State::None {
            fly(&mut h, &far, 1);
            steps += u32::from(h.accumulator < 50);
        }
        assert_eq!(steps, u32::from(TELE_END_STEPS) - 1, "the first 0.7 came before the yield");
        assert_eq!(h.state(), State::Follow);
    }
    #[test]
    fn an_attack_deals_nine_for_two_seconds_and_a_landed_hit_bursts() {
        let mut h = Hatchling::spawn([0; 2], true, 9, 5);
        let mut s = senses([0; 2]);
        fly(&mut h, &s, 3);
        assert!(h.wants_target() && h.damager().is_none(), "no damage while it follows");
        h.acquire();
        assert!(!h.wants_target());
        s.target = Some([60 * ONE, ONE]); // out of reach: it never lands
        let mut steps = 0;
        while h.state() == State::Attack {
            fly(&mut h, &s, 1);
            steps += u32::from(h.accumulator < 50);
            if steps == 1 {
                let (centre, radius) = h.damager().expect("live in Attack");
                assert_eq!((h.damage(), radius, h.clip().0), (9, BODY_RADIUS, Clip::Attack));
                assert!(centre[1] < h.position[1]);
            }
            assert!(h.velocity()[0] <= ATTACK_SPEED + ATTACK_FORCE / 50 + 64);
        }
        // The entry, 100 steps, and the step on which Time.time passes entry + 2.
        assert_eq!(steps, u32::from(ATTACK_STEPS) + 2);
        assert!(h.state() == State::Follow && h.damager().is_none());
        // A landed hit: one step, then the Burst, then gone. `Follow`'s entry switches the range back on first.
        assert!(!h.wants_target());
        fly(&mut h, &s, 2);
        h.acquire();
        fly(&mut h, &s, 2);
        h.hit_landed();
        assert!(h.damager().is_none() && h.exploding());
        let mut ticks = 0;
        while !h.gone() {
            fly(&mut h, &s, 1);
            ticks += 1;
        }
        assert!((u32::from(BURST_TICKS)..=u32::from(BURST_TICKS) + 2).contains(&ticks), "{ticks}");
        // The target gone mid-attack ends it.
        let mut h = Hatchling::spawn([0; 2], true, 9, 5);
        fly(&mut h, &senses([0; 2]), 3);
        h.acquire();
        fly(&mut h, &senses([0; 2]), 3);
        assert_eq!(h.state(), State::Follow);
    }
    #[test]
    fn do_chase_slows_inside_its_band_and_pushes_outside_it() {
        let mut h = Hatchling::spawn([0; 2], true, 9, 1);
        h.velocity = [10 * ONE, 0];
        h.chase([2 * ONE, 0], 2 * ONE, 18 * ONE, 40 * ONE, ONE / 2, FOLLOW_DECELERATION);
        assert!(h.velocity[0] < 10 * ONE - ONE / 2 && h.force == [0; 2], "0.9 inside the band");
        h.position = [-10 * ONE, 0];
        h.chase([0, 0], 2 * ONE, 18 * ONE, 40 * ONE, ONE / 2, FOLLOW_DECELERATION);
        assert!(h.force[0] > 39 * ONE, "a unit pull of 40 toward it: {:?}", h.force);
        h.force = [0; 2];
        h.position = [-ONE / 2, 0];
        h.chase([0, 0], 2 * ONE, 18 * ONE, 40 * ONE, 0, FOLLOW_DECELERATION);
        assert!(h.force[0] < 0 && h.force[0] > -21 * ONE, "inside 2 it pushes away, by under a unit: {:?}", h.force);
    }
    #[test]
    fn terrain_turns_it_at_point_four_of_its_speed() {
        let mut h = Hatchling::spawn([0; 2], true, 9, 2);
        h.velocity = [10 * ONE, 3 * ONE];
        h.moved([true, false]);
        let v = h.velocity();
        assert!(v[0] < -3 * ONE && v[0] > -5 * ONE && v[1] > 0, "{v:?}");
        h.velocity = [ONE / 2, 0];
        h.moved([true, false]);
        assert_eq!(h.velocity(), [0, 0], "slower than 1 the contact only stops it");
    }
    #[test]
    fn a_bench_rest_buzzes_sinks_sits_and_wakes() {
        let mut h = Hatchling::spawn([0; 2], true, 9, 9);
        let mut s = senses([0; 2]);
        fly(&mut h, &s, 3);
        h.bench_rest_start();
        let mut ticks = 0;
        while h.state() != State::BenchRestLower {
            fly(&mut h, &s, 1);
            ticks += 1;
        }
        assert!((119..=305).contains(&ticks), "2 to 5 s: {ticks}");
        let y = h.position[1];
        fly(&mut h, &s, 30);
        assert!(h.position[1] < y, "the force of 5 lowers it");
        s.grounded = true;
        fly(&mut h, &s, 2);
        assert_eq!((h.state(), h.clip().0, h.moving()), (State::BenchResting, Clip::RestStart, false));
        h.bench_rest_end();
        fly(&mut h, &s, u32::from(WAKE_TICKS) - 1);
        assert_eq!(h.clip().0, Clip::RestEnd);
        fly(&mut h, &s, 3);
        assert_eq!(h.state(), State::Follow);
        // Hatched with the Knight at a bench, it goes to rest instead.
        let mut h = Hatchling::spawn([0; 2], true, 9, 9);
        fly(&mut h, &Senses { at_bench: true, ..senses([0; 2]) }, 2);
        assert_eq!(h.state(), State::BenchRestStart);
    }
    #[test]
    fn the_end_of_the_charm_fades_it_and_a_hazard_takes_it_at_once() {
        let mut h = Hatchling::spawn([0; 2], true, 9, 4);
        fly(&mut h, &senses([0; 2]), 3);
        h.charms_end();
        assert_eq!(h.clip().0, Clip::TeleStart);
        let mut steps = 0;
        while !h.gone() {
            fly(&mut h, &senses([0; 2]), 1);
            steps += u32::from(h.accumulator < 50);
        }
        assert_eq!(steps, u32::from(CHARMS_END_STEPS));
        let mut h = Hatchling::spawn([0; 2], true, 9, 4);
        h.hazard_reload();
        assert!(h.gone() && !h.visible());
    }
    #[test]
    fn it_faces_its_speed_with_a_pause_between_turns() {
        let mut h = Hatchling::spawn([0; 2], true, 9, 4);
        h.velocity = [ONE, 0];
        h.face(true, Clip::TurnToFly, TURN_PAUSE_FLY);
        assert_eq!((h.facing(), h.clip().0), (1, Clip::TurnToFly));
        h.velocity = [-ONE, 0];
        for _ in 0..24 {
            h.face(false, Clip::TurnToFly, TURN_PAUSE_FLY);
            assert_eq!(h.facing(), 1, "0.5 s before it turns again");
        }
        h.face(false, Clip::TurnToFly, TURN_PAUSE_FLY);
        h.face(false, Clip::TurnToFly, TURN_PAUSE_FLY);
        assert_eq!(h.facing(), -1);
        // The circles turn with it.
        assert!(h.body_centre()[0] < 0);
    }
}
