//! The Knight's last-mask warning and the parts of his death the clips do not carry.
//!
//! One mask left (`Knight Damage`, resources.assets 24999): `Last HP?` activates `Low Health Effect` (the `Low_Health_Hit`
//! clip, 1081) on the hit that leaves one mask, and `Low Health FX` (23780) runs the `Low Health Leak` particles (14557) while
//! he stays at one with no lifeblood. The death (`Hero Death Anim`, 21158): `Initiate` flares `Death Crack`
//! (`death_crack_new`, 1133), `Blow` throws `Corpse Nail Hero` (6648), `Ash Spew` spits ash (`Ash 1`
//! to `3`) to both sides until the Death clip ends, and then the head (`Corpse Head`, 6436) is thrown.
//!
//! The leak and the ash are `hit_fx` motes, the splats discs and rings (`ability_art::draw_disc`). The nail and the head are their own sprites (ability art
//! `CORPSE_NAIL`, `CORPSE_HEAD`).
use crate::ability_art;
use crate::hit_fx::{self, Grains, MoteKind};

const ONE: i32 = 65536;
/// `Physics2DSettings.m_Gravity` (globalgamemanagers): -60 units/s², per tick per tick in Q16.
const GRAVITY: i32 = 60 * ONE / 3600;

/// The splats' clips, straight between keys: ticks, inner and outer radius (sixteenths of a unit) and level. Each steps through
/// `low_health_hit0000` to `0006`, a core that opens into a ring, while it scales; the radii are where a frame's art covers
/// its rings, times the clip's scale, and the level is that cover times its fade.
/// `Low_Health_Hit`: seven frames, 25 a second, scale 1 (0.78 at the fourth) to 2.45 and 2.68, all times its parent's 2.66.
const BURST: [[u8; 4]; 9] = [
    [0, 0, 19, 128], [2, 0, 29, 128], [5, 0, 40, 110], [7, 29, 56, 80], [10, 48, 82, 115], [12, 64, 85, 80], [14, 80, 101, 45],
    [17, 85, 109, 18], [19, 88, 112, 0],
];
/// `death_crack_new`: the last four frames, 12 a second, at 2.62, 3.8, 4.64 and 10.1.
const FLARE: [[u8; 4]; 5] = [[0, 38, 71, 90], [5, 67, 118, 96], [10, 112, 149, 40], [15, 122, 154, 7], [20, 122, 154, 0]];
/// Ticks since the hit that left one mask.
static mut BURST_AGE: u8 = NEVER;
const NEVER: u8 = 0xFF;
/// The splat running now, black or white: its keys and age. The flare waits out the hit stop on its first frame, as its
/// Animator is on scaled time.
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
fn splat(white: bool) -> Option<(&'static [[u8; 4]], u8)> {
    let (keys, age): (&[[u8; 4]], u8) = if white { (&FLARE, dying().age) } else { (&BURST, unsafe { BURST_AGE }) };
    (age < keys[keys.len() - 1][0]).then_some((keys, age))
}
/// Whether either is showing, for the light they are drawn with (`hit_fx::request_motes`).
pub fn splats() -> bool {
    splat(false).is_some() || splat(true).is_some()
}
/// Draw the black burst, a child of the Knight at `hero` and just behind him, or the white flare where he died. Only after
/// `hit_fx::request_motes` said yes this frame.
#[cfg(not(test))]
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
pub fn draw_splat(white: bool, hero: [i32; 2], camera: (i32, i32)) -> u32 {
    let Some((keys, age)) = splat(white) else { return 0 };
    let i = keys.iter().rposition(|k| k[0] <= age).unwrap_or(0);
    let [a, b] = [keys[i], keys[i + 1]].map(|k| k.map(i32::from));
    let at = |v: usize| a[v] + (b[v] - a[v]) * (i32::from(age) - a[0]) / (b[0] - a[0]);
    let [x, y] = if white { dying().at } else { hero };
    let level = at(3) as u8;
    let dot = ability_art::glow_frame(ability_art::HIT_GLOW_DOT);
    ability_art::draw_disc(dot, [x, y - ONE / 2], [at(1) * 4096, at(2) * 4096], camera, (level, level, level), !white)
}
/// `Low Health Leak`: 18 a second (`Low Health FX`) from a box 0.75 units wide 0.68 below the Knight, straight up.
const LEAK: Grains = Grains {
    kind: MoteKind::Steam, count: 18, life: (60, 120), speed: (0, 1), size: (2, 13), angle: (90, 90), at: (0, -11), half: 6,
    fall: 0, drag: 0,
};
/// One side's `Ash Spew`: three spawners of two every 0.05 s, thinned from 120 a second to what the pool holds.
const ASH: Grains = Grains {
    kind: MoteKind::Shade, count: 40, life: (24, 24), speed: (25, 45), size: (3, 5), angle: (-30, 30), at: (0, 0), half: 2,
    fall: -60, drag: 0,
};
/// `Blow` follows `Start`'s 0.7 s wait; `Ash Spew` runs until the Death clip ends (18 frames at 10 fps), then the head is
/// thrown.
const BLOW_TICKS: u8 = 42;
const HEAD_TICKS: u8 = 108;

/// A thrown corpse part: tick, art, units a second, degrees, starting turn and turn a tick (4096 a revolution), gravity a
/// tick and bounce (Q8), for the Knight facing right (left mirrors).
struct Throw {
    tick: u8,
    art: usize,
    speed: i32,
    degrees: i32,
    turn: i32,
    spin: i32,
    gravity: i32,
    bounce: i32,
}
/// `Blow`: `Corpse Nail Hero` at 120 degrees, 20 u/s, 0.8 g, bounce 0.3. `Head Right`: `Corpse Head` turned -15 degrees, at
/// 100 degrees, 15 u/s, 1.5 g, bounce 0.5. The spins are not the source's (its torques act through a rigidbody inertia the
/// port does not model).
static THROWS: [Throw; 2] = [
    Throw { tick: BLOW_TICKS, art: ability_art::CORPSE_NAIL, speed: 20, degrees: 120, turn: 0, spin: 40, gravity: GRAVITY * 8 / 10, bounce: 77 },
    Throw { tick: HEAD_TICKS, art: ability_art::CORPSE_HEAD, speed: 15, degrees: 100, turn: -171, spin: 8, gravity: GRAVITY * 3 / 2, bounce: 128 },
];
#[derive(Clone, Copy)]
struct Part {
    at: [i32; 2],
    velocity: [i32; 2],
    turn: i32,
    spin: i32,
    live: bool,
}
const NO_PART: Part = Part { at: [0; 2], velocity: [0; 2], turn: 0, spin: 0, live: false };
/// `age` when he is not dying.
const ALIVE: u8 = 0xFF;
struct Death {
    /// Ticks since the hit stop ended, held once both parts are thrown.
    age: u8,
    at: [i32; 2],
    facing: i32,
    floor: i32,
    parts: [Part; 2],
}
static mut DEATH: Death = Death { age: ALIVE, at: [0; 2], facing: 1, floor: 0, parts: [NO_PART; 2] };
fn dying() -> &'static mut Death {
    unsafe { &mut *(&raw mut DEATH) }
}
/// The killing hit: the flare from now, the nail, ash and head as the death plays (`tick`). `floor` is the Knight's feet, where the
/// thrown parts come to rest; `facing` is +1 for right.
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
pub fn death(at: [i32; 2], floor: i32, facing: i32) {
    *dying() = Death { age: 0, at, facing, floor, parts: [NO_PART; 2] };
}
/// A respawn or a scene change: nothing outlives it.
pub fn clear() {
    dying().age = ALIVE;
    unsafe { BURST_AGE = NEVER };
}
/// One simulation tick, with the Knight's masks after this tick's damage and where he is. The hit that leaves him one mask
/// throws the burst (`Last HP?` follows every `DAMAGE`, hazards included).
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
pub fn tick(health: u16, blue: u16, dead: bool, at: [i32; 2]) {
    static mut SEEN: u16 = 0;
    let seen = unsafe { core::mem::replace(&mut *(&raw mut SEEN), health) };
    unsafe { BURST_AGE = BURST_AGE.saturating_add(1) };
    if health == 1 && !dead {
        if seen > 1 {
            unsafe { BURST_AGE = 0 };
        }
        if blue == 0 {
            hit_fx::stream(&LEAK, at, 1, 0);
        }
    }
    let d = dying();
    if d.age == ALIVE {
        return;
    }
    if (BLOW_TICKS..HEAD_TICKS).contains(&d.age) {
        hit_fx::stream(&ASH, d.at, 1, 0);
        hit_fx::stream(&ASH, d.at, -1, 0);
    }
    for (p, t) in d.parts.iter_mut().zip(&THROWS) {
        if d.age == t.tick && !p.live {
            let degrees = if d.facing > 0 { t.degrees } else { 180 - t.degrees };
            let velocity = hit_fx::launch((degrees, degrees), (t.speed, t.speed));
            *p = Part { at: d.at, velocity, turn: t.turn * d.facing, spin: t.spin * d.facing, live: true };
        }
        // A part at rest keeps no spin.
        if !p.live || p.spin == 0 {
            continue;
        }
        p.velocity[1] -= t.gravity;
        p.at = [p.at[0] + p.velocity[0], p.at[1] + p.velocity[1]];
        p.turn += p.spin;
        if p.at[1] <= d.floor && p.velocity[1] < 0 {
            p.at[1] = d.floor;
            p.velocity = [p.velocity[0] * t.bounce / 256, -p.velocity[1] * t.bounce / 256];
            p.spin = p.spin * t.bounce / 256;
            if p.velocity[1] < ONE / 30 || p.spin == 0 {
                // Lying where it fell: flat on its long side.
                p.spin = 0;
                p.turn = if (1024..3072).contains(&(p.turn & 4095)) { 2048 } else { 0 };
            }
        }
    }
    d.age = (d.age + 1).min(HEAD_TICKS + 1);
}
/// The thrown parts' frames while he is dying, to ask the animation cache for.
fn part_frames() -> [Option<usize>; 2] {
    let d = dying();
    core::array::from_fn(|i| (d.age != ALIVE && d.parts[i].live).then(|| ability_art::frame_index(THROWS[i].art, 0)))
}
/// Ask for this frame's animation keys (the thrown parts'). False when there is none or the cache has no room left.
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
pub fn request(needed: &mut [u16], needed_len: &mut usize) -> bool {
    let frames = part_frames();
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
/// Draw the thrown parts (after `request` said yes this frame).
#[cfg(not(test))]
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
pub fn draw(camera: (i32, i32)) -> u32 {
    let mut drawn = 0;
    for (p, frame) in dying().parts.iter().zip(part_frames()) {
        let Some(frame) = frame else { continue };
        let turn = p.turn as u16;
        let turn = (hk_sim::fixed::sin_q12(turn), hk_sim::fixed::cos_q12(turn));
        drawn += ability_art::draw_turned(frame, p.at, turn, 16, camera, 128, false);
    }
    drawn
}
