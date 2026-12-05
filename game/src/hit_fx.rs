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
//! spatter (`Spatter Orange`, 5603, a Rigidbody2D at 0.75 of the 60 gravity).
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
enum MoteKind {
    /// `Hit Pt`: black, shrinking to 0.47 of its size over its life.
    Dark,
    /// `Hit Puff Med`: its colour module's opacity, 0.45 rising to 1 by a ninth of its life, 0.39 at its end.
    Puff,
    /// A spatter drop, held.
    Drop,
    /// `Hit Flash Orange`: the glow, fading to nothing over its life.
    Flash,
}
const MAX_MOTES: usize = 48;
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
/// Take a free mote (one whose life is over), or none when all are busy.
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
fn spawn(mote: Mote) {
    if let Some(m) = motes().iter_mut().find(|m| m.age >= m.life) {
        *m = mote;
    }
}
/// A launch of `speed` units a second (range) at `degrees` (range, counter-clockwise from +X), as a Q16 velocity a tick.
fn launch(degrees: (i32, i32), speed: (i32, i32)) -> [i32; 2] {
    let turn = (random(degrees.0, degrees.1).rem_euclid(360) * 4096 / 360) as u16;
    let v = per_tick(random(speed.0, speed.1)) >> 4;
    [
        v * psx_math::sincos::cos_q12(turn) / 256,
        v * psx_math::sincos::sin_q12(turn) / 256,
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
/// `InfectedEnemyEffects.RecieveHitEffect` at `at` (the enemy), struck from the side `direction` (1: the blow travels
/// right): the orange glow, the puff of smoke thrown along the blow and the spatter. The spatter's count, speeds and
/// angles are not data the install holds (`GlobalPrefabDefaults.SpawnBlood`'s arguments are code): they are read off
/// hkref's Thorns of Agony capture, three to five drops at 10 to 25 units a second, up and along the blow.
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
    let middle = if direction < 0 { 180 } else { 0 };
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
    // Up and along the blow: 30 to 80 degrees off the horizontal on the side it travels to.
    let (low, high) = if direction < 0 { (100, 150) } else { (30, 80) };
    for _ in 0..random(3, 5) {
        spawn(Mote {
            at,
            velocity: launch((low, high), (10, 25)),
            fall: -(per_tick2(45) as i16),
            delay: 0,
            age: 0,
            life: random(24, 40) as u8,
            // `spatter_orange`: 23 pixels at 64 a unit, times 0.7 to 1.3.
            size: random(4, 7) as u8,
            kind: MoteKind::Drop,
            // (1, 0.54, 0.19).
            rgb: [128, 69, 25],
        });
    }
}
/// The level (128 full) a mote is drawn at this tick, by its kind and age.
fn mote_level(m: &Mote) -> i32 {
    let (age, life) = (i32::from(m.age), i32::from(m.life).max(1));
    match m.kind {
        MoteKind::Dark | MoteKind::Drop => 128,
        MoteKind::Flash => 128 * (life - age) / life,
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
    }
}
/// The mote's size, sixteenths of a unit (of the glow's own size for the flash).
fn mote_size(m: &Mote) -> i32 {
    let size = i32::from(m.size);
    match m.kind {
        // The size module's curve, 1 to 0.473 over the life.
        MoteKind::Dark => size - size * 527 * i32::from(m.age) / (1000 * i32::from(m.life).max(1)),
        _ => size,
    }
}
fn tick_motes() {
    for m in motes().iter_mut() {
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
        m.age += 1;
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
    used
}
/// Ask for the lights the motes need, all or none, as `request` does for the slashes.
pub fn request_motes(needed: &mut [u16], needed_len: &mut usize) -> bool {
    let used = mote_lights();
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
    for m in motes().iter().filter(|m| mote_shows(m)) {
        let level = mote_level(m);
        let rgb = m.rgb.map(|c| (i32::from(c) * level / 128) as u8);
        let light = if m.kind == MoteKind::Flash { ability_art::HIT_GLOW_FLASH } else { ability_art::HIT_GLOW_DOT };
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
/// Bursts thrown so far, for the route pins.
#[no_mangle]
pub static mut HK_HIT_FX_BURSTS: u32 = 0;

fn burst() -> &'static mut Burst {
    unsafe { &mut *(&raw mut BURST) }
}
/// A value in `low..=high` from a fixed-seed generator: the same input tape gives the same slashes.
fn random(low: i32, high: i32) -> i32 {
    unsafe {
        SEED = NrLcg::step(SEED);
        low + ((SEED >> 16) as i32 * (high - low + 1)) / 65536
    }
}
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
/// `Knight Damage`'s `Gen`: two or three of each kind to the left and to the right, and the crack at
/// the Knight, mirrored by his `facing` as a child of his is.
pub fn hit(at: [i32; 2], facing: i32) {
    let c = crack();
    c.origin = at;
    c.facing = facing;
    c.age = 0;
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
    for m in motes().iter_mut() {
        m.life = 0;
    }
}
/// One 60 Hz simulation tick.
pub fn tick() {
    let c = crack();
    c.age = (c.age + 1).min(CRACK_TICKS);
    tick_motes();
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
        let (sin, cos) = (psx_math::sincos::sin_q12(turn), psx_math::sincos::cos_q12(turn));
        // The path itself follows the flight angle, not the jittered facing.
        let flight = (i32::from(s.angle).rem_euclid(360) * 4096 / 360) as u16;
        let at = [
            b.origin[0] + (travelled >> 4) * psx_math::sincos::cos_q12(flight) / 256,
            b.origin[1] + (travelled >> 4) * psx_math::sincos::sin_q12(flight) / 256,
        ];
        drawn += ability_art::draw_slash(frame, at, (sin, cos), i32::from(s.scale), camera, 128);
    }
    drawn
}
