//! The dark slashes the Knight throws out when he is hit or dies.
//!
//! `Knight Damage` (resources.assets, on `Knight/Effects/Damage Effect`) flings two to three
//! `Slash Effect GhostDark1` and as many `GhostDark2` to each side of the Knight on every hit, at
//! 20 to 35 units a second, the left ones between 140 and 220 degrees and the right ones within 40
//! of straight ahead. `Hero Death Anim`'s `Initiate` bursts eight of each in every direction
//! (`SpawnRandomObjectsV2`, angle 0 to 360) as the body breaks up. Each is a tk2d clip that
//! recycles itself when it ends (`RecycleAfter2dtkAnimation`) and turns to face its velocity
//! (`FaceAngleSimple`).
//!
//! One burst at a time: a hit is followed by 79 ticks of invulnerability and a burst lasts about
//! twenty, so a second one only ever replaces the end of the first, and a burst's slashes all
//! share one age, so a frame needs two animation keys, not sixteen. Position is the origin plus the
//! velocity times the age, which keeps each slash to six bytes.
//!
//! The slash sprites are white wisps the prefabs tint black (tk2dSprite colour 0, 0, 0), so they are
//! subtracted. The white of the hit is `Damage Effect/Hit Crack`, which `Gen` turns on at the Knight:
//! a SpriteRenderer whose Animator clip `hit_crack_simple` steps through three sprites of streaks
//! and sparks while it grows and fades (`CRACK_KEYS`).
//!
//! `Gen` also plays `Damage Effect/Hit Pt 1` and `Hit Pt 2` (resources.assets 8103 and 8243), one unit either side
//! of the Knight: each 0.1 s at 450 a second of `particle_01`'s black dots, thrown outward within 25 degrees at 10
//! to 130 units a second, living 0.5 to 1.4 s while they shrink from one unit to 0.47 of it. Here each system throws
//! `PT_COUNT` of its 45 over the same 0.1 s (`motes`), the dot subtracted.
//!
//! An infected enemy's hit is `InfectedEnemyEffects.RecieveHitEffect` (`infected`): `Hit Flash Orange`
//! (resources.assets 6978), the 10.5-unit `hit_orange` glow fading from full to nothing over its `FadeColour`'s 0.5 s;
//! `Hit Puff Med` (4458), 0.1 s at 150 a second of orange smoke thrown along the hit within 25 degrees at 13 to 25
//! units a second, 0.5 to 1.3 units across, rising at twice the 9.81 gravity and living 0.6 s; and the orange
//! blood (`particle_orange blood`, 7991) the code asks `GlobalPrefabDefaults.SpawnBlood` for: 1.3 times the count and
//! 1.2 times the speed of each `Spray`, falling at 40 to 50 units a second squared, drawn out along its flight by a
//! fortieth of its speed, and bursting into a short wider splash where it meets the terrain.
//!
//! An infected enemy's death (`died`, `EnemyDeathEffects.EmitInfectedEffects`) throws more of it and opens an orange
//! disc (`deathWaveInfectedPrefab`, 4676, `WaveEffectControl`): its timer runs at 3 a second, which falls by a
//! twentieth each 50 Hz step to no less than a half; the disc is 5.95 units wide times one plus four times the timer
//! and fades as it nears 1. A breaker corpse that lands throws its own blood (`smash`).
//!
//! An enemy's own particle systems (the dust its charge raises, the leaves it throws when it wakes) are `Grains`: a small
//! record of the system's count, life, speed, direction, gravity and drag, thrown at once (`throw`) or kept going while
//! a clip plays (`stream`). `particle_grass_01` is a near black leaf and `rock_particles` near black chips, drawn as small
//! turning solid quads; `hot_spring_smoke` is a soft white puff at about 0.4 opacity, added. The largest bursts throw
//! fewer grains than the original's hundreds (each record gives the source's count).
//!
//! The low-health burst and leak and what the death throws are hurt_fx.rs.
use psx_fx::NrLcg;
use crate::ability_art;

/// A slash clip's length in ticks: 18 fps, six frames for the first and five for the second.
/// A burst ends with its longest.
const LIFE_TICKS: u8 = 20;
const MAX_SLASHES: usize = 16;

#[derive(Clone, Copy)]
struct Slash {
    /// Direction of flight, whole degrees.
    angle: i16,
    /// World units a second.
    speed: u8,
    /// 0 is `GhostDark1`, 1 is `GhostDark2`.
    kind: u8,
    /// Sixteenths: the prefab's own scale is baked into the frame, this is the FSM's 1 to 1.75.
    scale: u8,
    /// `Rotate Min/Max` (-30 to 30 degrees) on top of facing the velocity.
    jitter: i8,
}
struct Burst {
    origin: [i32; 2],
    age: u8,
    count: u8,
    slashes: [Slash; MAX_SLASHES],
}
const NONE: Slash = Slash {
    angle: 0,
    speed: 0,
    kind: 0,
    scale: 16,
    jitter: 0,
};
static mut BURST: Burst = Burst {
    origin: [0; 2],
    age: 0,
    count: 0,
    slashes: [NONE; MAX_SLASHES],
};
static mut SEED: u32 = 0x2545_f491;
/// `hit_crack_simple` (resources.assets 1131, 20 samples a second, 0.15 s) at the 60 Hz tick: the sprite steps 0, 1, 2
/// every 0.05 s, the scale (sixteenths, the prefab's own 2.107 included) is keyed 2.107, 2.466 and 2.737 at 0, 0.05
/// and 0.1 s, and the colour's alpha (Q7) holds 1 until 0.1 s and falls to 0 at 0.15 s. Linear between keys (the
/// clip's own are cubic); the last key holds.
const CRACK_TICKS: u8 = 9;
const CRACK_KEYS: [(u8, i32); 3] = [(0, 34), (3, 39), (6, 44)];
/// The crack's light level, the texel's own (128): the original draws the sprite at full opacity over the scene, and
/// its light added at 1.0 matches that over the dark (host/ability_art.py cooks it at the size it is drawn, so the
/// cores stay white and the halo soft without doubling).
const CRACK_LEVEL: i32 = 128;
/// `Damage Effect/Hit Crack`'s local position under the Knight, Q16 units.
const CRACK_Y: i32 = -32768;
struct Crack {
    origin: [i32; 2],
    facing: i32,
    /// Ticks since the hit; `CRACK_TICKS` when none shows.
    age: u8,
}
static mut CRACK: Crack = Crack {
    origin: [0; 2],
    facing: 1,
    age: CRACK_TICKS,
};
#[path = "shell_bits.rs"]
mod shell_bits;
static mut BITS: shell_bits::Burst = shell_bits::Burst::OFF;
fn bits() -> &'static mut shell_bits::Burst {
    unsafe { &mut *(&raw mut BITS) }
}
pub fn shell_step(origin: [i32; 2], fling: bool) {
    if fling {
        bits().fling(origin, launch, || random(-16384, 16384) * 4);
    } else {
        bits().step();
    }
}
pub fn request_bits(needed: &mut [u16], len: &mut usize) -> bool {
    let first = ability_art::ABILITY_CLIPS[ability_art::BIT_FIRST].start;
    bits().active() && ability_art::request_parts(first..first + 5, needed, len)
}
#[cfg(not(test))]
pub fn draw_bits(camera: (i32, i32)) -> u32 {
    let b = bits();
    let first = ability_art::ABILITY_CLIPS[ability_art::BIT_FIRST].start;
    let mut drawn = 0;
    for (i, bit) in b.bits.iter().enumerate() {
        let angle = b.turn(bit);
        let turn = (hk_sim::fixed::sin_q12(angle), hk_sim::fixed::cos_q12(angle));
        drawn += ability_art::draw_turned(first + i / 2, bit.at, turn, 16, camera, 128, false);
    }
    drawn
}
fn crack() -> &'static mut Crack {
    unsafe { &mut *(&raw mut CRACK) }
}
/// One particle of a hit burst (`motes`): a hit light (`ability_art::glow_frame`) that flies straight, falls or rises,
/// and shrinks or fades by its kind.
#[derive(Clone, Copy)]
struct Mote {
    /// World, Q16.
    at: [i32; 2],
    /// Q16 units a tick, and the change of the vertical one a tick.
    velocity: [i32; 2],
    fall: i16,
    /// Ticks before it shows (a system's emission is spread over its 0.1 s), its age and its life, in ticks.
    delay: u8,
    age: u8,
    life: u8,
    /// Sixteenths of the light's own size.
    size: u8,
    kind: MoteKind,
    /// The colour a lit texel adds (128 its own), at full opacity.
    rgb: [u8; 3],
}
#[derive(Clone, Copy, PartialEq)]
pub enum MoteKind {
    /// `Hit Pt`: black, shrinking to 0.47 of its size over its life.
    Dark,
    /// `Hit Puff Med`: its colour module's opacity, 0.45 rising to 1 by a ninth of its life, 0.39 at its end.
    Puff,
    /// A drop of blood, drawn out along its flight until it meets the terrain.
    Drop,
    /// Where a drop landed: wider, for a moment.
    Splash,
    /// `Hit Flash Orange`: the glow, fading to nothing over its life.
    Flash,
    /// A leaf: solid, turning as it flies. Every kind from here on is a `Grains`' and keeps its drag in `rgb[0]` and
    /// where its turn began in `rgb[1]`.
    Blade,
    /// A chip of rock.
    Rock,
    /// A puff of dust that shrinks away.
    Dust,
    /// A puff that spreads as it fades.
    Cloud,
    /// The Shade's `Particle_Shade`: a black dot that shrinks away.
    Shade,
    /// Its `Charge Particles`: one that starts out where its flight would have ended, flies in and grows before it shrinks.
    Gather,
    /// `Low Health Leak`: black, there and gone again over its life.
    Steam,
}
impl MoteKind {
    /// Thrown by `Grains`.
    fn grain(self) -> bool {
        self as u8 >= MoteKind::Blade as u8
    }
}
const MAX_MOTES: usize = 64;
/// Of each `Hit Pt` system's 45 dots, the ones thrown.
const PT_COUNT: usize = 12;
const NO_MOTE: Mote = Mote {
    at: [0; 2],
    velocity: [0; 2],
    fall: 0,
    delay: 0,
    age: 0,
    life: 0,
    size: 0,
    kind: MoteKind::Dark,
    rgb: [0; 3],
};
static mut MOTES: [Mote; MAX_MOTES] = [NO_MOTE; MAX_MOTES];
fn motes() -> &'static mut [Mote; MAX_MOTES] {
    unsafe { &mut *(&raw mut MOTES) }
}
/// World units a second to Q16 a 60 Hz tick.
const fn per_tick(units_per_second: i32) -> i32 {
    units_per_second * 65536 / 60
}
/// World units a second squared to Q16 a tick, a tick.
const fn per_tick2(units_per_second2: i32) -> i32 {
    units_per_second2 * 65536 / 3600
}
/// Take a free mote (one whose life is over); with none free, blood and the light of a hit take a grain's place.
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
fn spawn(mote: Mote) {
    let free = motes().iter().position(|m| m.age >= m.life);
    let taken = || motes().iter().position(|m| m.kind.grain()).filter(|_| !mote.kind.grain());
    if let Some(i) = free.or_else(taken) {
        motes()[i] = mote;
    }
}
/// One particle system of an enemy's, as thrown here. Places are sixteenths of a unit from the object, for an object
/// facing right on a floor.
pub struct Grains {
    pub kind: MoteKind,
    /// How many `throw` throws, over the 0.1 s such systems last; how many a second `stream` does.
    pub count: u8,
    /// Ticks, units a second and sixteenths of a unit, each between two values.
    pub life: (u8, u8),
    pub speed: (u8, u8),
    pub size: (u8, u8),
    /// Whole degrees, counter-clockwise from ahead.
    pub angle: (i16, i16),
    pub at: (i8, i8),
    /// Half the width they start across.
    pub half: u8,
    /// The change of the vertical speed, units a second each second.
    pub fall: i8,
    /// The share of the speed lost each tick, in 256ths.
    pub drag: u8,
}
/// The camera of the last frame drawn: grains that nobody could see are not thrown.
static mut VIEW: [i32; 2] = [0; 2];
/// Ticks, modulo a second: what `stream` spreads its count over.
static mut SECOND: u8 = 0;
/// Throw `grains` from an object at `at` facing `facing`, turned `quarter` quarter turns from the floor.
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
pub fn throw(grains: &Grains, at: [i32; 2], facing: i32, quarter: i32) {
    emit(grains, at, facing, quarter, i32::from(grains.count), 6);
}
/// Keep `grains` going this tick, `count` a second.
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
pub fn stream(grains: &Grains, at: [i32; 2], facing: i32, quarter: i32) {
    let (t, count) = (unsafe { i32::from(SECOND) }, i32::from(grains.count));
    emit(grains, at, facing, quarter, (t + 1) * count / 60 - t * count / 60, 0);
}
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
fn emit(g: &Grains, at: [i32; 2], facing: i32, quarter: i32, count: i32, over: i32) {
    let view = unsafe { VIEW };
    if (at[0] - view[0]).abs() > 20 * 65536 || (at[1] - view[1]).abs() > 14 * 65536 {
        return;
    }
    let pair = |(a, b): (u8, u8)| (i32::from(a), i32::from(b));
    for i in 0..count {
        let half = i32::from(g.half);
        let x = (i32::from(g.at.0) + random(-half, half)) * 4096 * facing.signum();
        let y = i32::from(g.at.1) * 4096;
        let turned = match quarter & 3 {
            0 => [x, y],
            1 => [-y, x],
            2 => [-x, -y],
            _ => [y, -x],
        };
        let mirrored = |a: i16| if facing < 0 { 180 - i32::from(a) } else { i32::from(a) };
        let (a, b) = (mirrored(g.angle.0) + 90 * quarter, mirrored(g.angle.1) + 90 * quarter);
        let life = pair(g.life);
        let size = pair(g.size);
        let velocity = launch((a.min(b), a.max(b)), pair(g.speed));
        let back = if g.kind == MoteKind::Gather { life.1 } else { 0 };
        spawn(Mote {
            at: core::array::from_fn(|i| at[i] + turned[i] - back * velocity[i]),
            velocity,
            fall: per_tick2(i32::from(g.fall)) as i16,
            delay: (i * over / count) as u8,
            age: 0,
            life: random(life.0, life.1) as u8,
            size: random(size.0, size.1) as u8,
            kind: g.kind,
            rgb: [g.drag, random(0, 255) as u8, 0],
        });
    }
}
/// A launch of `speed` units a second (range) at `degrees` (range, counter-clockwise from +X), as a Q16 velocity a tick.
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
pub fn launch(degrees: (i32, i32), speed: (i32, i32)) -> [i32; 2] {
    let turn = (random(degrees.0, degrees.1).rem_euclid(360) * 4096 / 360) as u16;
    let v = per_tick(random(speed.0, speed.1)) >> 4;
    [
        v * hk_sim::fixed::cos_q12(turn) / 256,
        v * hk_sim::fixed::sin_q12(turn) / 256,
    ]
}
/// `Hit Pt 1` and `Hit Pt 2`: `PT_COUNT` dots from a disc of radius 0.5 one unit to each side, thrown outward.
fn hit_points(at: [i32; 2]) {
    for (side, middle) in [(1, 0), (-1, 180)] {
        for i in 0..PT_COUNT {
            spawn(Mote {
                at: [at[0] + side * 65536, at[1] + random(-8, 8) * 4096],
                velocity: launch((middle - 25, middle + 25), (10, 130)),
                fall: 0,
                delay: (i * 6 / PT_COUNT) as u8,
                age: 0,
                life: random(30, 84) as u8,
                size: 16,
                kind: MoteKind::Dark,
                rgb: [128; 3],
            });
        }
    }
}
/// One call of `GlobalPrefabDefaults.SpawnBlood`, the prefab defaults' multipliers included: how many drops, how fast
/// (units a second) and between which angles (whole degrees).
struct Spray {
    count: (u8, u8),
    speed: (u8, u8),
    angle: (i16, i16),
}
/// `SpawnBlood`'s `amountMultiplier` (1.3) and `speedMultiplier` (1.2) over the caller's own numbers.
const fn spray(count: (u8, u8), speed: (u8, u8), angle: (i16, i16)) -> Spray {
    const fn scaled(v: u8, tenths: u32) -> u8 {
        ((v as u32 * tenths + 5) / 10) as u8
    }
    Spray {
        count: (scaled(count.0, 13), scaled(count.1, 13)),
        speed: (scaled(speed.0, 12), scaled(speed.1, 12)),
        angle,
    }
}
/// A hit's sprays by the blow's cardinal (0 right, 1 up, 2 left, 3 down), and the angle its puff is thrown at.
const HITS: [(&[Spray], i32); 4] = [
    (&[spray((3, 4), (10, 15), (120, 150)), spray((8, 15), (10, 25), (30, 60))], 0),
    (&[spray((8, 10), (20, 30), (80, 100))], 270),
    (&[spray((3, 4), (10, 15), (30, 60)), spray((8, 10), (15, 25), (120, 150))], 180),
    (&[spray((4, 5), (15, 25), (140, 180)), spray((4, 5), (15, 25), (0, 40))], -72),
];
/// Blood a boss throws of its own accord (`SpawnBlood`, `SpawnBloodTime`).
#[derive(Clone, Copy)]
pub enum Gush {
    /// The False Knight's `Death Anim Start`, with `Death Wave Infected`.
    ArmourDeath,
    /// Brooding Mawlek's `Wake Roar`.
    MawlekRoar,
    /// The Vengefly King's roars, to the right and to the left.
    KingRight,
    KingLeft,
}
const GUSHES: [Spray; 4] = [
    spray((50, 50), (5, 35), (20, 160)),
    spray((1, 2), (20, 30), (75, 105)),
    spray((2, 3), (10, 18), (-70, 40)),
    spray((2, 3), (10, 18), (140, 250)),
];
/// `spitter`'s `Fire Dribble`: three to five drops within 25 degrees of its shot, which left at `velocity`.
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
pub fn spit(at: [i32; 2], velocity: [i32; 2]) {
    let aim = (hk_sim::fsm3::atan2_deg(velocity[1], velocity[0]) >> 16) as i16;
    blood(at, &Spray { count: (3, 5), speed: (10, 20), angle: (aim - 25, aim + 25) });
}
/// Throw `what` at `at`.
pub fn gush(at: [i32; 2], what: Gush) {
    blood(at, &GUSHES[what as usize]);
    if matches!(what, Gush::ArmourDeath) {
        open_wave(at, 16);
    }
}
/// `Roar Wave Emitter` (sharedassets13:102) while a boss roars: every 0.15 s a dark ring leaves it and the last one goes on
/// out, two rays of streaks go before them, rubble falls from 11.7 units above and the view rumbles.
struct Roar {
    at: [i32; 2],
    /// Ticks since it began, 0 when none.
    age: u16,
    held: bool,
}
static mut ROAR: Roar = Roar { at: [0; 2], age: 0, held: false };
fn roar_state() -> &'static mut Roar {
    unsafe { &mut *(&raw mut ROAR) }
}
/// Its `Rubble Fall`: 15 a second.
const RUBBLE: Grains =
    Grains { kind: MoteKind::Rock, count: 15, life: (100, 120), speed: (6, 6), size: (6, 6), angle: (270, 270), at: (0, 0), half: 160, fall: -21, drag: 0 };
/// Keep the roar going this tick from a mouth at `at`, with `blood` every tenth of a second.
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
pub fn roar(at: [i32; 2], blood: Option<Gush>) {
    let r = roar_state();
    r.at = at;
    r.held = true;
    if r.age % 30 == 1 {
        crate::camera::request(crate::camera::Shake::Small);
    }
    if let (0, Some(blood)) = (r.age % 6, blood) {
        gush(at, blood);
    }
    stream(&RUBBLE, [at[0], at[1] + 766_771], 1, 0);
}
/// How an infected enemy dies (`EnemyDeathEffects.enemyDeathType`): what it throws, and how far its wave opens.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Death {
    /// 0: every common enemy.
    Infected,
    /// 4: a Hatcher's babies.
    Small,
    /// 5: the bosses, the Husk Guard and the Elder Baldur.
    Large,
}
const DEATH_SPRAYS: [Spray; 3] = [
    spray((8, 10), (15, 20), (0, 360)),
    spray((8, 10), (15, 20), (0, 360)),
    spray((75, 80), (20, 25), (0, 360)),
];
/// Each wave's scale, sixteenths of the sprite's own 5.95 units.
const DEATH_WAVES: [u8; 3] = [20, 8, 32];
/// `Corpse.Smash`'s blood and `CorpseHatcher.Smash`'s.
const SMASH: Spray = spray((6, 8), (10, 20), (75, 105));
const HATCHER_SMASH: Spray = spray((40, 40), (15, 20), (75, 105));
/// The cardinal of the blow landing this tick and of the one before, 4 when no nail blow landed: an enemy shows its hit
/// the tick after it is struck.
static mut BLOW: [u8; 2] = [4; 2];
/// The nail landed along `cardinal` this tick.
pub fn blow(cardinal: u8) {
    unsafe { BLOW[0] = cardinal }
}
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
fn blood(at: [i32; 2], s: &Spray) {
    for _ in 0..random(i32::from(s.count.0), i32::from(s.count.1)) {
        spawn(Mote {
            at,
            velocity: launch(
                (i32::from(s.angle.0), i32::from(s.angle.1)),
                (i32::from(s.speed.0), i32::from(s.speed.1)),
            ),
            fall: -(per_tick2(random(40, 50)) as i16),
            delay: 0,
            age: 0,
            life: random(240, 255) as u8,
            // 0.45 to 0.5 units: eight sixteenths of the dot.
            size: 8,
            kind: MoteKind::Drop,
            // (1, 0.47, 0.13).
            rgb: [128, 60, 16],
        });
    }
    floor().at = at;
    floor().stale = true;
}
/// `InfectedEnemyEffects.RecieveHitEffect` at `at` (the enemy): the orange glow, the puff of smoke thrown along the blow
/// and the blood. The blow is last tick's nail (`blow`), else from the side `direction` (1: it travels right).
pub fn infected(at: [i32; 2], direction: i32) {
    unsafe {
        HK_HIT_FX_INFECTED = HK_HIT_FX_INFECTED.saturating_add(1);
    }
    spawn(Mote {
        at,
        velocity: [0; 2],
        fall: 0,
        delay: 0,
        age: 0,
        life: 30,
        size: 16,
        kind: MoteKind::Flash,
        // `hit_orange`'s (1, 0.38, 0.01).
        rgb: [128, 49, 1],
    });
    let cardinal = match unsafe { BLOW[1] } {
        4 if direction < 0 => 2,
        4 => 0,
        c => usize::from(c),
    };
    let (sprays, middle) = HITS[cardinal];
    for s in sprays {
        blood(at, s);
    }
    for i in 0..15 {
        // `startColor` is random between two colours: (1, 0.9, 0.71) and (0.89, 0.42, 0).
        let t = random(0, 256);
        let mix = |a: i32, b: i32| (a + (b - a) * t / 256) as u8;
        spawn(Mote {
            at,
            velocity: launch((middle - 25, middle + 25), (13, 25)),
            fall: per_tick2(2 * 981 / 100) as i16,
            delay: (i * 6 / 15) as u8,
            age: 0,
            life: 36,
            size: random(8, 21) as u8,
            kind: MoteKind::Puff,
            rgb: [mix(128, 114), mix(115, 54), mix(91, 0)],
        });
    }
}
/// `EnemyDeathEffects.EmitInfectedEffects` and its small and large kinds, at the enemy's `effectOrigin`.
pub fn died(at: [i32; 2], death: Death) {
    unsafe {
        HK_HIT_FX_DEATHS = HK_HIT_FX_DEATHS.saturating_add(1);
    }
    blood(at, &DEATH_SPRAYS[death as usize]);
    open_wave(at, DEATH_WAVES[death as usize]);
}
fn open_wave(at: [i32; 2], scale: u8) {
    *wave() = Wave { at, timer: 0, rate: WAVE_RATE, scale };
}
/// `Corpse.Smash`: a breaker corpse's blood where it landed, the Hatcher's forty.
pub fn smash(at: [i32; 2], hatcher: bool) {
    blood(at, if hatcher { &HATCHER_SMASH } else { &SMASH });
}
/// The disc an infected death opens (`WaveEffectControl`), one at a time: it lasts 0.7 s and a later death's replaces it.
struct Wave {
    at: [i32; 2],
    /// Q16: 0 to 1 over the wave.
    timer: i32,
    /// Q16 a tick; 0 when none shows.
    rate: i32,
    scale: u8,
}
/// `accelStart`, 3 a second, and the half a second it never falls under, Q16 a tick.
const WAVE_RATE: i32 = 3 * 65536 / 60;
const WAVE_FLOOR: i32 = 65536 / 120;
static mut WAVE: Wave = Wave {
    at: [0; 2],
    timer: 0,
    rate: 0,
    scale: 0,
};
fn wave() -> &'static mut Wave {
    unsafe { &mut *(&raw mut WAVE) }
}
impl Wave {
    fn tick(&mut self) {
        self.timer += self.rate;
        if self.timer >= 65536 {
            self.rate = 0;
        } else if self.rate != 0 {
            // A twentieth each 50 Hz step is 0.958 each 60 Hz tick.
            self.rate = (self.rate - self.rate * 2743 / 65536).max(WAVE_FLOOR);
        }
    }
    fn shows(&self) -> bool {
        self.rate != 0
    }
    /// Q16 units: half of the sprite's 381 pixels at 64 a unit, grown by one plus four timers and the kind's scale.
    fn radius(&self) -> i32 {
        const HALF: i32 = 381 * 65536 / 128;
        ((HALF >> 8) * ((65536 + 4 * self.timer) >> 8)) / 16 * i32::from(self.scale)
    }
}
/// The terrain near the last blood thrown: the drops test these edges, not the room's hundreds.
const FLOOR_EDGES: usize = 12;
struct Floor {
    at: [i32; 2],
    count: u8,
    /// The edges are another burst's: gather them again at the next tick.
    stale: bool,
    edges: [u16; FLOOR_EDGES],
}
static mut FLOOR: Floor = Floor {
    at: [0; 2],
    count: 0,
    stale: false,
    edges: [0; FLOOR_EDGES],
};
fn floor() -> &'static mut Floor {
    unsafe { &mut *(&raw mut FLOOR) }
}
impl Floor {
    /// The terrain within eight units to the sides and below and four above: what the drops can meet on the screen.
    #[inline(never)]
    #[cfg_attr(not(test), optimize(size))]
    fn gather(&mut self, count: usize, edge: &impl Fn(usize) -> [i32; 4]) {
        self.stale = false;
        self.count = 0;
        let [x, y] = self.at;
        for i in 0..count {
            let [x0, y0, x1, y1] = edge(i);
            if x0.max(x1) < x - 8 * 65536
                || x0.min(x1) > x + 8 * 65536
                || y0.max(y1) < y - 8 * 65536
                || y0.min(y1) > y + 4 * 65536
                || usize::from(self.count) == FLOOR_EDGES
            {
                continue;
            }
            self.edges[usize::from(self.count)] = i as u16;
            self.count += 1;
        }
    }
    /// Where the step from `a` to `b` meets one of the edges.
    fn meets(&self, a: [i32; 2], b: [i32; 2], edge: &impl Fn(usize) -> [i32; 4]) -> Option<[i32; 2]> {
        for &i in &self.edges[..usize::from(self.count)] {
            let [x0, y0, x1, y1] = edge(usize::from(i));
            if x0 == x1 {
                let (low, high) = if y0 < y1 { (y0, y1) } else { (y1, y0) };
                if (a[0] < x0) != (b[0] < x0) && b[1] >= low && b[1] <= high {
                    return Some([x0, b[1]]);
                }
            } else if b[0] >= x0.min(x1) && b[0] <= x0.max(x1) {
                let h = if y0 == y1 {
                    y0
                } else if a[1].max(b[1]) < y0.min(y1) || a[1].min(b[1]) >= y0.max(y1) {
                    // The height lies in the edge's y range: the step is all on one side of it.
                    continue;
                } else {
                    y0 + hk_sim::fixed::mul_div_i32(b[0] - x0, y1 - y0, x1 - x0)
                };
                if (a[1] < h) != (b[1] < h) {
                    return Some([b[0], h]);
                }
            }
        }
        None
    }
}
/// The level (128 full) a mote is drawn at this tick, by its kind and age.
fn mote_level(m: &Mote) -> i32 {
    let (age, life) = (i32::from(m.age), i32::from(m.life).max(1));
    match m.kind {
        MoteKind::Cloud | MoteKind::Flash => 128 * (life - age) / life,
        MoteKind::Puff => {
            // 0.45 to 1 over the first ninth, held to three quarters, then to 0.39 at the end.
            let ninth = life / 9;
            let hold = life * 3 / 4;
            if age < ninth {
                58 + (128 - 58) * age / ninth.max(1)
            } else if age < hold {
                128
            } else {
                128 - (128 - 50) * (age - hold) / (life - hold).max(1)
            }
        }
        // Its colour module's opacity, 0 to 1 by 0.365 of its life and back.
        MoteKind::Steam => (age * 8 / 3).min((life - age) * 8 / 5) * 128 / life,
        _ => 128,
    }
}
/// The mote's size, sixteenths of a unit (of the glow's own size for the flash).
fn mote_size(m: &Mote) -> i32 {
    let size = i32::from(m.size);
    match m.kind {
        // The size module's curve, 1 to 0.473 over the life.
        MoteKind::Dark => size - size * 527 * i32::from(m.age) / (1000 * i32::from(m.life).max(1)),
        MoteKind::Dust | MoteKind::Shade | MoteKind::Gather => {
            let (age, life) = (i32::from(m.age), i32::from(m.life).max(1));
            let left = if m.kind == MoteKind::Gather {
                // 0 to 0.95 by a quarter of its life and 0.31 at its end.
                (4 * age).min(life + life / 8 - age * 13 / 16)
            } else {
                life - age
            };
            size * left / life
        }
        // Its size module's curve: 0.19, 0.94 by a quarter of its life, 0.68 by three quarters (it has faded by the end).
        MoteKind::Steam => {
            let (age, life) = (i32::from(m.age), i32::from(m.life).max(1));
            size * (life / 5 + 3 * age).min(life * 17 / 16 - age / 2) / life
        }
        // Its size module's curve, 0.62 to 1.
        MoteKind::Cloud => size * 5 / 8 + size * 3 * i32::from(m.age) / (8 * i32::from(m.life).max(1)),
        // Whole until the last quarter of its life, where the original's fades.
        MoteKind::Blade | MoteKind::Rock => size * (4 * i32::from(m.life - m.age)).min(i32::from(m.life)) / i32::from(m.life).max(1),
        _ => size,
    }
}
/// A splash's ticks (0.1 to 0.15 s) and its width, sixteenths of the dot (1.1 to 1.3 units).
const SPLASH_TICKS: u8 = 8;
const SPLASH_SIZE: u8 = 19;
fn tick_motes(count: usize, edge: &impl Fn(usize) -> [i32; 4]) {
    let floor = floor();
    if floor.stale {
        floor.gather(count, edge);
    }
    for (i, m) in motes().iter_mut().enumerate() {
        if m.age >= m.life {
            continue;
        }
        if m.delay > 0 {
            m.delay -= 1;
            continue;
        }
        m.at[0] += m.velocity[0];
        m.at[1] += m.velocity[1];
        m.velocity[1] += i32::from(m.fall);
        if m.kind.grain() {
            m.velocity = m.velocity.map(|v| v - v / 256 * i32::from(m.rgb[0]));
        }
        m.age += 1;
        // Half the drops each tick, over the two steps since their last turn.
        if m.kind == MoteKind::Drop && (usize::from(m.age) + i) % 2 == 0 {
            let from = [m.at[0] - 2 * m.velocity[0], m.at[1] - 2 * m.velocity[1]];
            if let Some(at) = floor.meets(from, m.at, edge) {
                m.at = at;
                m.velocity = [0; 2];
                m.fall = 0;
                m.age = 0;
                m.life = SPLASH_TICKS;
                m.size = SPLASH_SIZE;
                m.kind = MoteKind::Splash;
            } else if m.at[1] < floor.at[1] - 12 * 65536 {
                // Below the screen.
                m.life = 0;
            }
        }
    }
}
fn mote_shows(m: &Mote) -> bool {
    m.age < m.life && m.delay == 0
}
/// The lights the motes need this frame: the dot (every kind but the flash) and the glow.
fn mote_lights() -> [bool; 2] {
    let mut used = [false; 2];
    for m in motes().iter().filter(|m| mote_shows(m)) {
        used[usize::from(m.kind == MoteKind::Flash)] = true;
    }
    // The wave and the Knight's own splats are drawn with the dot's full texel.
    used[0] |= wave().shows() || roar_state().age != 0 || crate::hurt_fx::splats();
    used
}
/// Ask for the lights the motes need, all or none, as `request` does for the slashes. Called every frame, with its camera.
pub fn request_motes(camera: (i32, i32), needed: &mut [u16], needed_len: &mut usize, spell_orbs: bool) -> bool {
    unsafe { VIEW = [camera.0, camera.1] };
    let mut used = mote_lights();
    used[0] |= spell_orbs;
    let wanted = used.iter().filter(|&&u| u).count();
    if wanted == 0 || *needed_len + wanted > hk_cache::SLOTS.min(needed.len()) {
        return false;
    }
    for (light, _) in used.iter().enumerate().filter(|(_, &u)| u) {
        needed[*needed_len] = ability_art::KEY_BASE + ability_art::glow_frame(light) as u16;
        *needed_len += 1;
    }
    true
}
/// Draw the motes. Only after `request_motes` said yes this frame.
#[cfg(not(test))]
pub fn draw_motes(camera: (i32, i32)) -> u32 {
    let mut drawn = 0;
    const LEAF: (u8, u8, u8) = (5, 13, 15);
    const CHIP: (u8, u8, u8) = (18, 20, 24);
    /// `hot_spring_smoke`'s white at its colour module's 0.39.
    const SMOKE: (u8, u8, u8) = (50, 50, 50);
    let w = wave();
    if w.shows() {
        // The sprite's orange, (0.93, 0.52, 0), by one less the timer.
        let level = (65536 - w.timer) >> 9;
        let rgb = [119, 67, 0].map(|c: i32| (c * level / 128) as u8);
        let dot = ability_art::glow_frame(ability_art::HIT_GLOW_DOT);
        drawn += ability_art::draw_disc(dot, w.at, [0, w.radius()], camera, (rgb[0], rgb[1], rgb[2]), false);
    }
    let r = roar_state();
    if r.age != 0 {
        let dot = ability_art::glow_frame(ability_art::HIT_GLOW_DOT);
        // The ring's art lies 0.97 to 1.5 units out, the streaks' 0.6 to 1.8; both grow in a straight line, to 5.5 times
        // (the streaks 6) and the same again, in nine ticks each.
        let (beat, step) = (i32::from(r.age - 1) / 9, i32::from(r.age - 1) % 9);
        let grown = |to: i32, again: bool| {
            let near = 65536 + (to - 65536) / 9 * step;
            if again { (near >> 8) * (to >> 8) } else { near }
        };
        const RING: i32 = 11 * 65536 / 2;
        const RAYS: i32 = 6 * 65536;
        let mut ring = |scale: i32, spokes: bool, level: u8| {
            let (inner, outer) = if spokes { (10, 29) } else { (16, 25) };
            drawn += ability_art::draw_ring(dot, r.at, (scale >> 4) * inner, (scale >> 4) * outer, spokes, camera, level);
        };
        ring(grown(RING, false), false, 69);
        if beat != 0 {
            ring(grown(RING, true), false, 69);
        }
        if beat < 2 {
            ring(grown(RAYS, beat == 1), true, 40);
        }
    }
    for m in motes().iter().filter(|m| mote_shows(m)) {
        let level = mote_level(m);
        if m.kind.grain() {
            let dot = ability_art::glow_frame(ability_art::HIT_GLOW_DOT);
            let turn = (i32::from(m.rgb[1]) * 16 + i32::from(m.age) * 96) as u16;
            drawn += match m.kind {
                MoteKind::Blade => ability_art::draw_chip(dot, m.at, mote_size(m), 10, turn, camera, LEAF),
                MoteKind::Rock => ability_art::draw_chip(dot, m.at, mote_size(m), 14, turn, camera, CHIP),
                MoteKind::Shade | MoteKind::Gather | MoteKind::Steam => {
                    ability_art::draw_glow(dot, m.at, mote_size(m), camera, (level as u8, level as u8, level as u8), true)
                }
                _ => {
                    let smoke = (i32::from(SMOKE.0) * level / 128) as u8;
                    ability_art::draw_glow(dot, m.at, mote_size(m), camera, (smoke, smoke, smoke), false)
                }
            };
            continue;
        }
        let rgb = m.rgb.map(|c| (i32::from(c) * level / 128) as u8);
        let light = if m.kind == MoteKind::Flash { ability_art::HIT_GLOW_FLASH } else { ability_art::HIT_GLOW_DOT };
        if m.kind == MoteKind::Drop {
            let dot = ability_art::glow_frame(light);
            drawn += ability_art::draw_streak(dot, m.at, m.velocity, mote_size(m), camera, (rgb[0], rgb[1], rgb[2]));
            continue;
        }
        drawn += ability_art::draw_glow(
            ability_art::glow_frame(light),
            m.at,
            mote_size(m),
            camera,
            (rgb[0], rgb[1], rgb[2]),
            m.kind == MoteKind::Dark,
        );
    }
    drawn
}
/// Infected enemy hits shown so far, for the route pins.
#[no_mangle]
pub static mut HK_HIT_FX_INFECTED: u32 = 0;
/// Infected deaths shown so far, for the route pins.
#[no_mangle]
pub static mut HK_HIT_FX_DEATHS: u32 = 0;
/// Bursts thrown so far, for the route pins.
#[no_mangle]
pub static mut HK_HIT_FX_BURSTS: u32 = 0;

fn burst() -> &'static mut Burst {
    unsafe { &mut *(&raw mut BURST) }
}
/// A value in `low..=high` from a fixed-seed generator: the same input tape gives the same slashes.
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
fn random(low: i32, high: i32) -> i32 {
    unsafe {
        SEED = NrLcg::step(SEED);
        low + ((SEED >> 16) as i32 * (high - low + 1)) / 65536
    }
}
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
fn push(b: &mut Burst, kind: u8, angle: i32) {
    if (b.count as usize) < MAX_SLASHES {
        b.slashes[b.count as usize] = Slash {
            angle: angle as i16,
            speed: random(20, 35) as u8,
            kind,
            scale: random(16, 28) as u8,
            jitter: random(-30, 30) as i8,
        };
        b.count += 1;
    }
}
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
fn start(at: [i32; 2]) -> &'static mut Burst {
    let b = burst();
    b.origin = at;
    b.age = 0;
    b.count = 0;
    unsafe {
        HK_HIT_FX_BURSTS = HK_HIT_FX_BURSTS.saturating_add(1);
    }
    b
}
/// Both level4:219 (Blocker Shield) and the normal damage crack use
/// controller 1393 at y = -0.5. Breaking the shield raises only this light.
pub fn flash_crack(at: [i32; 2], facing: i32) {
    let c = crack();
    c.origin = at;
    c.facing = facing;
    c.age = 0;
}
/// `Knight Damage`'s `Gen`: two or three of each kind to the left and to the right, and the crack at
/// the Knight, mirrored by his `facing` as a child of his is.
pub fn hit(at: [i32; 2], facing: i32) {
    flash_crack(at, facing);
    hit_points(at);
    let b = start(at);
    for kind in 0..2 {
        for _ in 0..random(2, 3) {
            push(b, kind, random(140, 220));
        }
        for _ in 0..random(2, 3) {
            push(b, kind, random(-40, 40));
        }
    }
}
/// A burst at `at` of each kind of slash, `low` or one more of them, within `arc` degrees of `middle`.
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
pub fn fan(at: [i32; 2], low: i32, middle: i32, arc: i32) {
    let b = start(at);
    for kind in 0..2 {
        for _ in 0..random(low, low + 1) {
            push(b, kind, middle + random(-arc, arc));
        }
    }
}
/// `Hero Death Anim`'s `Initiate`: eight of each kind, in every direction.
pub fn death(at: [i32; 2]) {
    let b = start(at);
    for kind in 0..2 {
        for _ in 0..8 {
            push(b, kind, random(0, 360));
        }
    }
}
/// A scene left or a respawn: nothing outlives it.
pub fn clear() {
    burst().count = 0;
    crack().age = CRACK_TICKS;
    *bits() = shell_bits::Burst::OFF;
    crate::hud::clear_shield();
    wave().rate = 0;
    roar_state().age = 0;
    floor().count = 0;
    for m in motes().iter_mut() {
        m.life = 0;
    }
}
/// A view was entered (a scene load or a region boundary crossed): the drops' floor indexed the old view's edges,
/// another terrain's that may run past this one's, so it is gathered again from the new view's.
pub fn view_entered() {
    floor().stale = true;
}
/// One 60 Hz simulation tick, against the view's `count` terrain edges.
pub fn tick(count: usize, edge: impl Fn(usize) -> [i32; 4]) {
    let c = crack();
    c.age = (c.age + 1).min(CRACK_TICKS);
    unsafe { BLOW = [4, BLOW[0]] };
    unsafe { SECOND = (SECOND + 1) % 60 };
    wave().tick();
    let r = roar_state();
    r.age = if core::mem::take(&mut r.held) { r.age + 1 } else { 0 };
    tick_motes(count, &edge);
    let b = burst();
    if b.count == 0 {
        return;
    }
    b.age += 1;
    if b.age >= LIFE_TICKS {
        b.count = 0;
    }
}
/// The two ability frames this burst shows at its age, one per kind present.
fn frames() -> [Option<usize>; 2] {
    let b = burst();
    if b.count == 0 {
        return [None; 2];
    }
    let mut present = [false; 2];
    for s in &b.slashes[..b.count as usize] {
        present[s.kind as usize] = true;
    }
    let clip = |kind: usize| {
        let clip = ability_art::SLASH_GHOST_1 + kind;
        let age = u32::from(b.age);
        // A clip that ended before the burst does is gone, not held on its last frame.
        (age < ability_art::clip_ticks(clip)).then(|| ability_art::frame_index(clip, age))
    };
    [
        present[0].then(|| clip(0)).flatten(),
        present[1].then(|| clip(1)).flatten(),
    ]
}
/// Ask for this frame's animation keys. False, and nothing asked for, when the cache's slots are
/// not left for both (a tiled enemy can hold twenty of its twenty-four): the slashes are the one thing in a frame that may simply not draw.
pub fn request(needed: &mut [u16], needed_len: &mut usize) -> bool {
    let frames = frames();
    let wanted = frames.iter().flatten().count();
    if wanted == 0 || *needed_len + wanted > hk_cache::SLOTS.min(needed.len()) {
        return false;
    }
    for i in frames.into_iter().flatten() {
        needed[*needed_len] = ability_art::KEY_BASE + i as u16;
        *needed_len += 1;
    }
    true
}
/// The crack's frame (0 to 2) and its parts at its age, while it shows.
fn crack_frame() -> Option<core::ops::Range<usize>> {
    let age = crack().age;
    (age < CRACK_TICKS).then(|| ability_art::crack_parts(usize::from(age / 3)))
}
/// Ask for the crack's parts, all or none, as `request` does for the slashes.
pub fn request_crack(needed: &mut [u16], needed_len: &mut usize) -> bool {
    crack_frame().is_some_and(|parts| ability_art::request_parts(parts, needed, needed_len))
}
/// Draw the crack. Only after `request_crack` said yes this frame.
#[cfg(not(test))]
pub fn draw_crack(camera: (i32, i32)) -> u32 {
    let Some(parts) = crack_frame() else {
        return 0;
    };
    let c = crack();
    let age = i32::from(c.age);
    // The scale between the keys, then held; the alpha from 0.1 s to its end.
    let mut scale = CRACK_KEYS[CRACK_KEYS.len() - 1].1;
    for pair in CRACK_KEYS.windows(2) {
        let ((t0, s0), (t1, s1)) = (pair[0], pair[1]);
        let (t0, t1) = (i32::from(t0), i32::from(t1));
        if age < t1 {
            scale = s0 + (s1 - s0) * (age - t0) / (t1 - t0);
            break;
        }
    }
    let fade_from = i32::from(CRACK_KEYS[CRACK_KEYS.len() - 1].0);
    let level = if age <= fade_from {
        CRACK_LEVEL
    } else {
        CRACK_LEVEL * (i32::from(CRACK_TICKS) - age) / (i32::from(CRACK_TICKS) - fade_from)
    };
    let tint = level as u8;
    let at = [c.origin[0], c.origin[1] + CRACK_Y];
    parts
        .map(|i| ability_art::draw_scaled_light(i, at, c.facing, scale, camera, tint))
        .sum()
}
/// Draw the burst. Only after `request` said yes this frame.
#[cfg(not(test))]
pub fn draw(camera: (i32, i32)) -> u32 {
    let frames = frames();
    let b = burst();
    let mut drawn = 0;
    for s in &b.slashes[..b.count as usize] {
        let Some(frame) = frames[s.kind as usize] else {
            continue;
        };
        // Degrees to the table's 4096 a turn.
        let turn = ((i32::from(s.angle) + i32::from(s.jitter)).rem_euclid(360) * 4096 / 360) as u16;
        let travelled = i32::from(s.speed) * i32::from(b.age) * 65536 / 60;
        let (sin, cos) = (hk_sim::fixed::sin_q12(turn), hk_sim::fixed::cos_q12(turn));
        // The path itself follows the flight angle, not the jittered facing.
        let flight = (i32::from(s.angle).rem_euclid(360) * 4096 / 360) as u16;
        let at = [
            b.origin[0] + (travelled >> 4) * hk_sim::fixed::cos_q12(flight) / 256,
            b.origin[1] + (travelled >> 4) * hk_sim::fixed::sin_q12(flight) / 256,
        ];
        drawn += ability_art::draw_slash(frame, at, (sin, cos), i32::from(s.scale), camera, 128);
    }
    drawn
}
