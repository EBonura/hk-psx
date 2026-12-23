//! Goams, falling stalactites and grub jars (cooked by host/hk-cook/src/props.rs).
//!
//! None of them is an enemy, and each belongs to a scene rather than a view:
//! the state here is the current scene's, rebuilt on every scene entry the way
//! a Unity scene load rebuilds its objects, except what a save records (a
//! freed grub). Frames live in linked RAM and reach VRAM through the shared
//! 64x64 animation slots under keys above the charm board's; the cooked draws
//! they replace are hidden per drawn view, and the cooked damage boxes of
//! Goams and stalactites are ignored by `world::State::hazard_contact`, since
//! this module decides when each one hurts.
//!
//! - Goam (`Worm Control`): Up (Idle clip, 1 s), Retract (clip to its end),
//!   Down (1 s, collider off), Burst (clip to its end, collider on), repeating
//!   from `Start Down` or Up. Contact damage 1 while the collider is on.
//! - Stalactite (`StalactiteControl`): harmless while it hangs; the Knight
//!   entering its range with a clear line to it starts a 0.5 s fall delay, then
//!   it falls under gravity, hurts on contact, and embeds where it meets
//!   terrain. A nail hit (`OnTriggerEnter2D`, Nail Attack) makes it harmless
//!   and starts a hanging one falling; by the attack's direction an upward
//!   slash breaks it, a side slash bats it away 45 degrees below the
//!   horizontal and a downward one straight down, at `hitVelocity` without
//!   gravity, until it embeds. A break flings the rocks below, raises its dust
//!   where it is and plays `breakSound`; a bat plays `hitSound`, a fall
//!   starting `startFallSound`, and an embedding raises the landing dust.
//! - Stalactite rock (`Particle Rock Small`): DebrisParticle picks its sprite,
//!   scale and black tint (it is drawn without the spin of its torque step).
//!   It flies as a coin of no value in the Geo pool (`geo::ROCK`), whose
//!   ObjectBounce already reflects a body off terrain while it is faster than
//!   its threshold; FinishingRigidBody shrinks it away once it has lain for
//!   its sleep and wait, counted from its first contact. It is not recycled
//!   off screen.
//! - Grub jar (`Bottle Control` + `Grub Control`): the grub idles, and cries
//!   while the Knight is close; a nail hit on the jar with the Knight in range
//!   breaks it, the grub is freed (1 s), plays Freed and leaves.

#[derive(Clone, Copy)]
pub struct Part {
    pub offset: usize,
    pub width: u16,
    pub height: u16,
    pub clut: u8,
    pub bounds: [i32; 4],
}
#[derive(Clone, Copy)]
pub struct Clip {
    pub first: u16,
    pub count: u16,
    /// Frames per second, x256.
    pub fps: u32,
    pub wrap: u8,
    pub loop_start: u16,
}
#[derive(Clone, Copy)]
pub struct Goam {
    pub scene: u16,
    pub position: [i32; 2],
    pub quarter: u8,
    pub mirror: i8,
    pub stretch: i32,
    pub start_down: bool,
    pub collider_on: bool,
    pub hurt: [i32; 4],
    pub hazard: u32,
}
#[derive(Clone, Copy)]
pub struct Stalactite {
    pub scene: u16,
    pub position: [i32; 2],
    pub frame: u16,
    pub embedded: u16,
    /// The fallen version's hit box (a `Breakable`), relative to the position
    /// the stalactite landed at, and its drawn offset from it (Q16).
    pub embedded_hit: [i32; 4],
    pub embedded_dy: i32,
    /// Damage box relative to the position.
    pub hurt: [i32; 4],
    pub trigger: [i32; 4],
    pub hazard: u32,
}
/// The rock an upward slash flings, shared by every stalactite.
#[derive(Clone, Copy)]
pub struct RockSpec {
    /// Rocks per shatter, inclusive.
    pub count: [u16; 2],
    /// Whole units per second, inclusive.
    pub speed: [u16; 2],
    pub scale: [i32; 2],
    /// The scale the rock frames were cut at.
    pub art_scale: i32,
    /// Chance of the black tint.
    pub black: i32,
    /// Box collider in the rock's own units.
    pub collider: [i32; 4],
    /// Degrees per second of spin per unit per second of vx, at scale 1.
    pub spin: i32,
    pub gravity: i32,
    pub bounce: i32,
    pub bounce_threshold: i32,
    /// At rest this long before Physics2D puts it to sleep.
    pub sleep_ticks: u16,
    /// Asleep this long before it starts to shrink.
    pub wait_ticks: u16,
    pub shrink_ticks: u16,
}
#[derive(Clone, Copy)]
pub struct Grub {
    pub scene: u16,
    pub local: u8,
    pub jar: [i32; 2],
    pub grub: [i32; 2],
    pub mirror: i8,
    pub glass: u16,
    pub body: [i32; 4],
    pub reach: [i32; 4],
    pub close: [i32; 4],
}
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../data/props.rs"));
// The prop art is room art: it streams with the rooms that place each kind of
// prop (host/code_modules.py, modules.rs); only the palettes stay resident.
#[cfg(not(test))]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../data/props_art.rs"));

pub const MAX_GOAMS: usize = 24;
pub const MAX_STALACTITES: usize = 12;
pub const MAX_GRUBS: usize = 4;
const NONE: u16 = u16::MAX;
const ONE: i32 = hk_sim::ONE;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GoamPhase {
    Up,
    Retract,
    Down,
    Burst,
}
#[derive(Clone, Copy)]
struct GoamState {
    index: u16,
    phase: GoamPhase,
    ticks: u32,
    collider: bool,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Fall {
    Hanging,
    Triggered(u16),
    Falling,
    Embedded,
    Broken,
}
#[derive(Clone, Copy)]
struct StalactiteState {
    index: u16,
    phase: Fall,
    x: i32,
    y: i32,
    vx: i32,
    vy: i32,
    /// Struck by the nail: `heroDamage` is gone and it never hurts again.
    struck: bool,
    /// A blocked HandleTriggerEnter cannot retry until the Knight exits.
    inside_alert: bool,
    /// Batted: no gravity, and drawn turned by this many eighths of a turn
    /// (+1 counterclockwise, -1 clockwise; `body.rotation`).
    batted: Option<i8>,
}
/// The nail attack's direction, as `damages_enemy`'s `direction` sorts it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NailDirection {
    Right,
    Left,
    Up,
    Down,
}
// StalactiteControl.Fall moves down by startFallOffset (0.1 in all 23
// placements) before the coroutine waits, including a nail's Fall(0).
const START_FALL_OFFSET: i32 = (ONE + 5) / 10;

impl StalactiteState {
    /// The tip and the Embedded child both turn with the parent's local axis.
    fn axis_offset(&self, dy: i32) -> [i32; 2] {
        match self.batted {
            Some(sign) if sign != 0 => {
                let y = mulq(dy, 46341);
                [-i32::from(sign) * y, y]
            }
            _ => [0, dy],
        }
    }
    /// The `corners` turn it is drawn with: none, or an eighth either way.
    fn turn(&self) -> u8 {
        match self.batted {
            Some(1) => EIGHTH_CCW,
            Some(-1) => EIGHTH_CW,
            _ => 0,
        }
    }
}
/// `corners` turn bits above the quarter turns: a further eighth of a turn
/// counterclockwise or clockwise (a batted stalactite's `body.rotation`).
pub const EIGHTH_CCW: u8 = 4;
pub const EIGHTH_CW: u8 = 8;
/// Further `corners` bits: y scaled as x is (a rock), and the frame
/// modulated black.
pub const UNIFORM: u8 = 16;
pub const BLACK: u8 = 32;
// All 23 standing and embedded sprites lie on the same sorting layer
// and order as the floating platforms, 0.01 world units farther away.
const BEHIND_TERRAIN: u8 = 64;

pub fn has_stalactites(scene: usize) -> bool {
    STALACTITES.iter().any(|s| s.scene as usize == scene)
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GrubPhase {
    Jarred,
    Freed(u16),
    Leaving(u16),
    Gone,
}
#[derive(Clone, Copy)]
struct GrubState {
    index: u16,
    phase: GrubPhase,
    ticks: u32,
    /// Ticks to the next `Cry` (`Idle`'s WaitRandom), counted only while the Knight is away.
    cry: u16,
    close: bool,
    /// Remaining Sad Wait + Idle Wait ticks after the Knight walks away.
    wait: u8,
    facing: i8,
}
/// What a grub's `Grub Control` played this tick (`Tick::grub`), in `frame::GRUB_SOUNDS` order.
pub const GRUB_CRY: u8 = 0;
pub const GRUB_ALERT: u8 = 1;
pub const GRUB_SAD: u8 = 2;
pub const GRUB_LEAVE: u8 = 3;
pub const GRUB_DIG: u8 = 4;
/// `Sad Wait` and `Idle Wait`: 0.5 s each after the Knight walks away.
const GRUB_SAD_TICKS: u32 = 30;

/// What a tick asks of the Knight: contact damage (1, never a hazard respawn)
/// with its recoil direction.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Tick {
    pub hurt: Option<i32>,
    /// Stalactites that started to fall (`startFallSound`).
    pub fell: u8,
    /// A stalactite that embedded: its slot in the scene, its STALACTITES
    /// index and the spawn point for its landing effects.
    pub landed: Option<(u8, u16, [i32; 2])>,
    /// A grub sound and where the grub stands: its
    /// own AudioSource, the actor rolloff.
    pub grub: Option<(u8, [i32; 2])>,
}
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Strike {
    pub freed: u8,
    /// Where the last jar a nail broke stands: its glass and shatter effects go here.
    pub jar: Option<[i32; 2]>,
    pub broken: u8,
    pub batted: u8,
    /// The last struck stalactite's box, where its `Strike Nail R` spawns.
    pub impact: Option<[i32; 4]>,
    /// A stalactite an upward slash broke: its slot in the scene, its
    /// STALACTITES index and where. The caller flings its rocks (`fling`).
    pub shattered: Option<(u8, u16, [i32; 2])>,
    /// A fallen stalactite a nail hit broke: slot, index, where it lies.
    pub embedded: Option<(u8, u16, [i32; 2])>,
}

pub struct World {
    scene: usize,
    goams: [Option<GoamState>; MAX_GOAMS],
    stalactites: [Option<StalactiteState>; MAX_STALACTITES],
    grubs: [Option<GrubState>; MAX_GRUBS],
    rng: u32,
}
#[no_mangle]
pub static mut HK_GOAMS_UP: u32 = 0;
/// The walker's sense (read-only route telemetry): ticks left in the Down window of the Goam nearest the
/// Knight on his left (`HK_WALK_GOAM_LEFT`) and on his right (`HK_WALK_GOAM_RIGHT`), the one stretch in
/// which a Goam's collider is off; 0 while that Goam is hot (its collider on); `GOAM_CLEAR` when none
/// is within reach on that side. A Goam whose damage box he stands in is on both sides. A script
/// that is about to walk right waits for a value that leaves time to cross, and the wait takes no time
/// when no Goam is near.
#[no_mangle]
pub static mut HK_WALK_GOAM_LEFT: u32 = GOAM_CLEAR;
#[no_mangle]
pub static mut HK_WALK_GOAM_RIGHT: u32 = GOAM_CLEAR;
const GOAM_CLEAR: u32 = 255;
/// How far from a Goam the Knight is before the sense reports it (Q16 world units).
const GOAM_SENSE_X: i32 = 8 * ONE;
/// And how far above or below him (Q16 world units).
const GOAM_SENSE_Y: i32 = 6 * ONE;
#[no_mangle]
pub static mut HK_STALACTITES_FALLEN: u32 = 0;
#[no_mangle]
pub static mut HK_GRUBS_FREED: u32 = 0;
#[no_mangle]
pub static mut HK_PROPS_DRAWN: u32 = 0;
/// Rocks flung, and rocks a full coin pool dropped.
#[no_mangle]
pub static mut HK_STALACTITE_ROCKS: u32 = 0;
#[no_mangle]
pub static mut HK_STALACTITE_ROCKS_DROPPED: u32 = 0;
/// Fallen stalactites a nail hit broke.
#[no_mangle]
pub static mut HK_STALACTITE_EMBEDDED_BREAKS: u32 = 0;

fn overlap(a: [i32; 4], b: [i32; 4]) -> bool {
    a[0] <= b[2] && a[2] >= b[0] && a[1] <= b[3] && a[3] >= b[1]
}
fn offset(b: [i32; 4], p: [i32; 2]) -> [i32; 4] {
    [b[0] + p[0], b[1] + p[1], b[2] + p[0], b[3] + p[1]]
}
/// Ticks a once-clip takes to reach its end at its own rate.
pub fn clip_ticks(clip: usize) -> u32 {
    let c = CLIPS[clip];
    (u32::from(c.count) * 60 * 256).div_ceil(c.fps)
}
/// The frame a clip shows `ticks` after it started.
pub fn clip_frame(clip: usize, ticks: u32) -> usize {
    let c = CLIPS[clip];
    let count = u32::from(c.count);
    let elapsed = hk_sim::fixed::mul_div_floor(u32::from(ticks), u32::from(c.fps), (60 * 256)) as u32;
    let start = u32::from(c.loop_start);
    let frame = match c.wrap {
        0 => elapsed % count,
        1 if elapsed >= count && count > start => start + (elapsed - start) % (count - start),
        _ => elapsed.min(count - 1),
    };
    CLIP_FRAMES[(u32::from(c.first) + frame) as usize] as usize
}
/// `Segment` crossing any terrain edge, as the enemies' line-of-sight uses.
fn segment_hits_terrain(
    a: [i32; 2],
    b: [i32; 2],
    count: usize,
    edge: &impl Fn(usize) -> [i32; 4],
) -> bool {
    (0..count).any(|i| {
        let e = edge(i);
        !hk_sim::empty_edge(&e) && crosses(a, b, e)
    })
}

/// StalactiteControl.OnTriggerEnter2D positions the child first. Only the
/// landing effects use this 10-unit world-down cast from the body, even
/// when the nail turned the spike. A missed cast keeps the body position.
fn landing_effect([x, y]: [i32; 2], count: usize, edge: &impl Fn(usize) -> [i32; 4]) -> [i32; 2] {
    let mut nearest = y - 10 * ONE - 1;
    for i in 0..count {
        let [x0, y0, x1, y1] = edge(i);
        if x0 == x1 || x < x0.min(x1) || x > x0.max(x1) {
            continue;
        }
        let hit = if y0 == y1 {
            y0
        } else {
            y0 + hk_sim::fixed::mul_div_i32(x - x0, y1 - y0, x1 - x0)
        };
        if hit <= y && hit > nearest {
            nearest = hit;
        }
    }
    [x, if nearest >= y - 10 * ONE { nearest } else { y }]
}

use psx_fx::NrLcg;
// The guest links the enemies' own segment test once; the host tests,
// which compile this module alone, keep this copy of it.
#[cfg(not(test))]
use crate::enemies::segment_crosses as crosses;
/// Whether segment `a`-`b` crosses edge `e`.
#[cfg(test)]
fn crosses(a: [i32; 2], b: [i32; 2], e: [i32; 4]) -> bool {
    let (ox, oy) = (a[0] as i64, a[1] as i64);
    let (rx, ry) = (b[0] as i64 - ox, b[1] as i64 - oy);
    let (ax, ay) = (e[0] as i64, e[1] as i64);
    let (sx, sy) = (e[2] as i64 - ax, e[3] as i64 - ay);
    let den = rx * sy - ry * sx;
    if den == 0 {
        return false;
    }
    let (qx, qy) = (ax - ox, ay - oy);
    let (mut t, mut u, mut d) = (qx * sy - qy * sx, qx * ry - qy * rx, den);
    if d < 0 {
        t = -t;
        u = -u;
        d = -d;
    }
    t >= 0 && t <= d && u >= 0 && u <= d
}
const fn mulq(a: i32, b: i32) -> i32 {
    psx_math::Wide::mul(a, b).shr_i32(16)
}
/// The rock's body in the Geo coin pool (`geo::ROCK`): its collider at the
/// middle of its scale range, of no value, and stopped dead where it lies.
#[cfg(not(test))]
pub const ROCK_COIN: crate::geo::CoinSpec = {
    let (s, c) = (STALACTITE_ROCKS.scale, STALACTITE_ROCKS.collider);
    let s = (s[0] + s[1]) / 2;
    crate::geo::CoinSpec {
        value: 0,
        gravity: -STALACTITE_ROCKS.gravity,
        body_offset: [mulq((c[0] + c[2]) / 2, s), mulq((c[1] + c[3]) / 2, s)],
        half: [mulq((c[2] - c[0]) / 2, s), mulq((c[3] - c[1]) / 2, s)],
        pickup_offset: [0; 2],
        pickup_half: [0; 2],
        bounce: STALACTITE_ROCKS.bounce,
        threshold: STALACTITE_ROCKS.bounce_threshold,
        friction: ONE,
    }
};
/// Ticks a rock lies before it is gone: asleep, waiting and shrinking.
pub const ROCK_TICKS: u32 = (STALACTITE_ROCKS.sleep_ticks
    + STALACTITE_ROCKS.wait_ticks
    + STALACTITE_ROCKS.shrink_ticks) as u32;
/// A rock's look in its coin denomination: the frame (two bits), the black
/// tint and one of this many scales (three bits).
const ROCK_SCALES: u32 = 8;
const _: () = assert!(STALACTITE_ROCK_FRAMES.len() <= 4);
/// The frame, origin, `corners` bits and scale a rock coin is drawn with.
#[cfg(not(test))]
fn rock_draw(c: &crate::geo::Coin) -> (usize, [i32; 2], u8, i32) {
    let spec = STALACTITE_ROCKS;
    // The frames were cut at art_scale.
    const LOW: i32 =
        // psx-numeric-allow-next-line: const-evaluated by the compiler, never run on the guest
        (STALACTITE_ROCKS.scale[0] as i64 * ONE as i64 / STALACTITE_ROCKS.art_scale as i64) as i32;
    const HIGH: i32 =
        // psx-numeric-allow-next-line: const-evaluated by the compiler, never run on the guest
        (STALACTITE_ROCKS.scale[1] as i64 * ONE as i64 / STALACTITE_ROCKS.art_scale as i64) as i32;
    let look = c.denomination;
    let mut scale = LOW + (HIGH - LOW) * i32::from(look >> 3 & 7) / (ROCK_SCALES as i32 - 1);
    // FinishingRigidBody shrinks it to nothing over its last shrink_ticks.
    let shrink_from = u32::from(spec.sleep_ticks + spec.wait_ticks);
    if c.age > shrink_from {
        scale =
            scale * (ROCK_TICKS.saturating_sub(c.age)) as i32 / i32::from(spec.shrink_ticks.max(1));
    }
    let bits = UNIFORM | if look & 4 != 0 { BLACK } else { 0 };
    (
        STALACTITE_ROCK_FRAMES[usize::from(look & 3)] as usize,
        [c.x, c.y],
        bits,
        scale,
    )
}
fn polygon_box(polygon: &[[i32; 2]]) -> [i32; 4] {
    let (mut lo, mut hi) = ([i32::MAX; 2], [i32::MIN; 2]);
    for p in polygon {
        lo = [lo[0].min(p[0]), lo[1].min(p[1])];
        hi = [hi[0].max(p[0]), hi[1].max(p[1])];
    }
    [lo[0], lo[1], hi[0], hi[1]]
}
fn polygon_hits_box(polygon: &[[i32; 2]], b: [i32; 4]) -> bool {
    overlap(polygon_box(polygon), b)
}

impl World {
    pub const fn new() -> Self {
        Self {
            scene: usize::MAX,
            goams: [None; MAX_GOAMS],
            stalactites: [None; MAX_STALACTITES],
            grubs: [None; MAX_GRUBS],
            rng: 0x5eed_9ab1,
        }
    }
    /// A scene entered: every prop starts over, as the scene's objects do on a
    /// load, but a jar whose grub was freed stays broken (`freed(local)`).
    #[inline(never)]
    #[cfg_attr(not(test), optimize(size))]
    pub fn enter_scene(&mut self, scene: usize, freed: impl Fn(usize) -> bool) {
        if self.scene == scene {
            return;
        }
        self.scene = scene;
        self.goams = [None; MAX_GOAMS];
        self.stalactites = [None; MAX_STALACTITES];
        self.grubs = [None; MAX_GRUBS];
        let mut n = 0;
        for (i, g) in GOAMS
            .iter()
            .enumerate()
            .filter(|(_, g)| g.scene as usize == scene)
        {
            assert!(n < MAX_GOAMS, "Goams in one scene");
            let (phase, collider) = if g.start_down {
                (GoamPhase::Down, false)
            } else {
                (GoamPhase::Up, g.collider_on)
            };
            self.goams[n] = Some(GoamState {
                index: i as u16,
                phase,
                ticks: 0,
                collider,
            });
            n += 1;
        }
        n = 0;
        for (i, s) in STALACTITES
            .iter()
            .enumerate()
            .filter(|(_, s)| s.scene as usize == scene)
        {
            assert!(n < MAX_STALACTITES, "stalactites in one scene");
            self.stalactites[n] = Some(StalactiteState {
                index: i as u16,
                phase: Fall::Hanging,
                x: s.position[0],
                y: s.position[1],
                vx: 0,
                vy: 0,
                struck: false,
                inside_alert: false,
                batted: None,
            });
            n += 1;
        }
        n = 0;
        for (i, g) in GRUBS
            .iter()
            .enumerate()
            .filter(|(_, g)| g.scene as usize == scene)
        {
            assert!(n < MAX_GRUBS, "grub jars in one scene");
            let phase = if freed(g.local as usize) {
                GrubPhase::Gone
            } else {
                GrubPhase::Jarred
            };
            let cry = self.cry_wait();
            self.grubs[n] = Some(GrubState {
                index: i as u16,
                phase,
                ticks: 0,
                cry,
                close: false,
                wait: 0,
                facing: g.mirror,
            });
            n += 1;
        }
    }
    fn cry_wait(&mut self) -> u16 {
        let span = u32::from(GRUB_CRY_TICKS[1] - GRUB_CRY_TICKS[0]) + 1;
        GRUB_CRY_TICKS[0] + self.random(span) as u16
    }
    /// `Grub Control` for the grub in `slot`, one tick: the sound it plays, if any, and where it stands.
    #[inline(never)]
    #[cfg_attr(not(test), optimize(size))]
    fn grub_tick(&mut self, slot: usize, body: [i32; 4], centre: [i32; 2]) -> Option<(u8, [i32; 2])> {
        let mut g = self.grubs[slot]?;
        let mut sound = None;
        let spec = GRUBS[g.index as usize];
        g.ticks += 1;
        match g.phase {
            GrubPhase::Jarred => {
                let close = overlap(spec.close, body);
                let waiting = g.wait != 0;
                g.wait = g.wait.saturating_sub(1);
                if g.wait == GRUB_SAD_TICKS as u8 {
                    // Sad Sound starts Idle, then Idle Wait delays the next ENTER listener.
                    sound = Some((GRUB_SAD, spec.grub));
                    g.ticks = 0;
                } else if g.wait == 0 && close {
                    if !g.close {
                        g.close = true;
                        g.ticks = 0;
                        sound = Some((GRUB_ALERT, spec.grub));
                    }
                    // FaceObject: the grub's art faces left unmirrored.
                    g.facing = if centre[0] < spec.grub[0] { 1 } else { -1 };
                } else if g.close {
                    g.close = false;
                    g.wait = 2 * GRUB_SAD_TICKS as u8;
                    g.cry = self.cry_wait();
                } else if !waiting {
                    g.cry -= 1;
                    if g.cry == 0 {
                        // `Cry`: one of Grub_sad_idle_01 to 04, then Idle waits 3 to 6 s again.
                        sound = Some((GRUB_CRY, spec.grub));
                        g.cry = self.cry_wait();
                    }
                }
            }
            GrubPhase::Freed(left) => {
                g.phase = if left == 0 {
                    g.ticks = 0;
                    sound = Some((GRUB_LEAVE, spec.grub));
                    GrubPhase::Leaving(0)
                } else {
                    GrubPhase::Freed(left - 1)
                };
            }
            GrubPhase::Leaving(_) => {
                if g.ticks == u32::from(GRUB_LEAVE_TICKS) {
                    // Dig watches the rest of Freed rather than replacing its animation.
                    sound = Some((GRUB_DIG, spec.grub));
                }
                if g.ticks
                    >= clip_ticks(GRUB_CLIPS[2] as usize).max(u32::from(GRUB_LEAVE_TICKS))
                {
                    g.phase = GrubPhase::Gone;
                }
            }
            GrubPhase::Gone => {}
        }
        self.grubs[slot] = Some(g);
        sound
    }
    /// 0 to `span - 1`.
    fn random(&mut self, span: u32) -> u32 {
        self.rng = NrLcg::step(self.rng);
        (self.rng >> 8) % span
    }
    /// `FlingObjects` for the stalactite an upward slash broke at `at`: each
    /// rock's `DebrisParticle.OnEnable` draws its sprite, scale and tint, then
    /// the fling its speed and direction, and the Geo coin pool flies it.
    #[cfg(not(test))]
    #[inline(never)]
    pub fn fling(&mut self, geo: &mut crate::geo::World, at: [i32; 2]) {
        let spec = STALACTITE_ROCKS;
        let count =
            u32::from(spec.count[0]) + self.random(u32::from(spec.count[1] - spec.count[0]) + 1);
        for _ in 0..count {
            let mut look = self.random(STALACTITE_ROCK_FRAMES.len() as u32) as u8
                | (self.random(ROCK_SCALES) as u8) << 3;
            if (self.random(ONE as u32) as i32) < spec.black {
                look |= 4;
            }
            let speed = (u32::from(spec.speed[0])
                + self.random(u32::from(spec.speed[1] - spec.speed[0]) + 1))
                as i32
                * ONE;
            let degrees = self.random(360) as i32;
            let counter = if geo.launch_rock(self.scene, at, degrees, speed, look) {
                &raw mut HK_STALACTITE_ROCKS
            } else {
                &raw mut HK_STALACTITE_ROCKS_DROPPED
            };
            unsafe {
                *counter = (*counter).wrapping_add(1);
            }
        }
    }
    /// The cooked hazard with this source id belongs to a Goam or a stalactite
    /// of the current scene, whose damage this module runs instead.
    #[cfg_attr(not(test), optimize(size))]
    pub fn owns_hazard(&self, source_id: u32) -> bool {
        source_id != 0
            && (self
                .goams
                .iter()
                .flatten()
                .any(|g| GOAMS[g.index as usize].hazard == source_id)
                || self
                    .stalactites
                    .iter()
                    .flatten()
                    .any(|s| STALACTITES[s.index as usize].hazard == source_id))
    }
    /// Whether the nail's swept `polygon` reaches a Goam whose collider is on. A Goam is on layer 17
    /// with no NonBouncer, so `NailSlash.OnTriggerEnter2D` bounces the Knight off it on a down slash,
    /// and its TinkEffect answers any slash; both are trigger callbacks on its one BoxCollider2D,
    /// which `Worm Control` turns off in `Down` and on in `Burst`, so a retracted Goam answers
    /// neither. Read from the props table, so a Goam cooked without a hazard answers too.
    pub fn goam_struck(&self, polygon: &[[i32; 2]]) -> bool {
        polygon.len() >= 3
            && self
                .goams
                .iter()
                .flatten()
                .any(|g| g.collider && polygon_hits_box(polygon, GOAMS[g.index as usize].hurt))
    }
    /// `HK_WALK_GOAM_LEFT` and `_RIGHT` for a Knight at (`x`, `y`): on each side, the ticks left in the
    /// Down window of the Goam whose damage box is nearest across, among those within `GOAM_SENSE_Y` up
    /// or down (a room has Goams on every level of a shaft; only the ones on his own level can reach
    /// him) and `GOAM_SENSE_X` across. 0 for one that is hot, `GOAM_CLEAR` with none that near. The
    /// nearest only, so that a row of Goams is waited out one at a time rather than all together.
    fn goam_windows(&self, x: i32, y: i32) -> (u32, u32) {
        let mut sides = [(GOAM_CLEAR, GOAM_SENSE_X + 1); 2];
        for g in self.goams.iter().flatten() {
            let spec = GOAMS[g.index as usize];
            if (spec.position[1] - y).abs() > GOAM_SENSE_Y {
                continue;
            }
            let left = if g.phase == GoamPhase::Down && !g.collider {
                u32::from(GOAM_DOWN_TICKS).saturating_sub(g.ticks)
            } else {
                0
            };
            // His left is a box that ends before him, his right one that starts after him; one he
            // stands in is both.
            let (behind, ahead) = ((x - spec.hurt[2]).max(0), (spec.hurt[0] - x).max(0));
            for (side, across) in [(0, if spec.hurt[0] <= x { behind } else { i32::MAX }), (1, if spec.hurt[2] >= x { ahead } else { i32::MAX })] {
                let (window, nearest) = &mut sides[side];
                if across < *nearest || (across == *nearest && left < *window) {
                    *nearest = across;
                    *window = left;
                }
            }
        }
        let clear = |(window, nearest): (u32, i32)| if nearest > GOAM_SENSE_X { GOAM_CLEAR } else { window };
        (clear(sides[0]), clear(sides[1]))
    }
    /// One 60 Hz simulation tick. `body` is the Knight's box, `centre` his
    /// position; terrain is the resident view's edges.
    pub fn tick(
        &mut self,
        body: [i32; 4],
        centre: [i32; 2],
        count: usize,
        edge: impl Fn(usize) -> [i32; 4],
    ) -> Tick {
        let mut out = Tick::default();
        let hurt_from = |x: i32| if centre[0] < x { -1 } else { 1 };
        for g in self.goams.iter_mut().flatten() {
            let spec = GOAMS[g.index as usize];
            g.ticks += 1;
            let (next, collider) = match g.phase {
                GoamPhase::Up if g.ticks >= u32::from(GOAM_UP_TICKS) => {
                    (Some(GoamPhase::Retract), g.collider)
                }
                GoamPhase::Retract if g.ticks >= clip_ticks(GOAM_CLIPS[1] as usize) => {
                    (Some(GoamPhase::Down), false)
                }
                GoamPhase::Down if g.ticks >= u32::from(GOAM_DOWN_TICKS) => {
                    (Some(GoamPhase::Burst), true)
                }
                GoamPhase::Burst if g.ticks >= clip_ticks(GOAM_CLIPS[3] as usize) => {
                    (Some(GoamPhase::Up), g.collider)
                }
                _ => (None, g.collider),
            };
            if let Some(phase) = next {
                g.phase = phase;
                g.ticks = 0;
                g.collider = collider;
                if phase == GoamPhase::Up {
                    unsafe {
                        HK_GOAMS_UP = HK_GOAMS_UP.wrapping_add(1);
                    }
                }
            }
            if g.collider && overlap(spec.hurt, body) {
                out.hurt = Some(hurt_from(spec.position[0]));
            }
        }
        let (left, right) = self.goam_windows(centre[0], centre[1]);
        unsafe {
            HK_WALK_GOAM_LEFT = left;
            HK_WALK_GOAM_RIGHT = right;
        }
        for (slot, s) in self.stalactites.iter_mut().enumerate() {
            let Some(s) = s else { continue };
            let spec = STALACTITES[s.index as usize];
            match s.phase {
                Fall::Hanging => {
                    // StalactiteControl subscribes to OnTriggerEntered, never
                    // OnTriggerStayed. Moving out from cover is not a new entry.
                    let inside = overlap(spec.trigger, body);
                    let entered = inside && !s.inside_alert;
                    s.inside_alert = inside;
                    if entered && !segment_hits_terrain(spec.position, centre, count, &edge) {
                        s.y -= START_FALL_OFFSET;
                        s.phase = Fall::Triggered(STALACTITE_DELAY_TICKS);
                        out.fell += 1;
                    }
                }
                Fall::Triggered(0) => {
                    s.phase = Fall::Falling;
                    unsafe {
                        HK_STALACTITES_FALLEN = HK_STALACTITES_FALLEN.wrapping_add(1);
                    }
                }
                Fall::Triggered(left) => s.phase = Fall::Triggered(left - 1),
                Fall::Falling => {
                    // A batted one flies at its hit velocity, gravity scale 0.
                    if s.batted.is_none() {
                        s.vy -= STALACTITE_GRAVITY / 60;
                    }
                    let [dx, dy] = s.axis_offset(spec.hurt[1]);
                    let tip = |x: i32, y: i32| [x + dx, y + dy];
                    let before = (s.x, s.y);
                    s.x += s.vx / 60;
                    s.y += s.vy / 60;
                    if segment_hits_terrain(tip(before.0, before.1), tip(s.x, s.y), count, &edge) {
                        s.phase = Fall::Embedded;
                        out.landed = Some((slot as u8, s.index, landing_effect([s.x, s.y], count, &edge)));
                    } else if s.y < spec.position[1] - 256 * hk_sim::ONE
                        || (s.x - spec.position[0]).abs() > 256 * hk_sim::ONE
                    {
                        s.phase = Fall::Broken;
                    } else if !s.struck && overlap(offset(spec.hurt, [s.x, s.y]), body) {
                        out.hurt = Some(hurt_from(s.x));
                    }
                }
                Fall::Embedded | Fall::Broken => {}
            }
        }
        // One step per grub, out of line: inlined, the loop unrolled the whole step four times (2.5 KB resident).
        for slot in 0..MAX_GRUBS {
            if let Some(sound) = self.grub_tick(slot, body, centre) {
                out.grub = Some(sound);
            }
        }
        out
    }
    /// The nail's swept polygon this tick. Returns what broke; the caller
    /// records each freed grub (`freed_local`).
    pub fn strike(
        &mut self,
        polygon: &[[i32; 2]],
        body: [i32; 4],
        direction: NailDirection,
        mut freed_local: impl FnMut(usize),
    ) -> Strike {
        let mut out = Strike::default();
        if polygon.len() < 3 {
            return out;
        }
        for slot in 0..MAX_STALACTITES {
            let Some(s) = self.stalactites[slot].as_mut() else {
                continue;
            };
            let spec = STALACTITES[s.index as usize];
            // A fallen one is the embedded version, a `Breakable`: any nail hit
            // breaks it, whatever the direction (`Breakable.Hit`).
            if s.phase == Fall::Embedded {
                let hit = if s.turn() == 0 {
                    offset(spec.embedded_hit, [s.x, s.y])
                } else {
                    polygon_box(&corners(spec.embedded_hit, [s.x, s.y], s.turn(), ONE))
                };
                if spec.embedded != NONE && polygon_hits_box(polygon, hit) {
                    s.phase = Fall::Broken;
                    out.broken += 1;
                    out.impact = Some(hit);
                    out.embedded = Some((slot as u8, s.index, [s.x, s.y]));
                    unsafe {
                        HK_STALACTITE_EMBEDDED_BREAKS =
                            HK_STALACTITE_EMBEDDED_BREAKS.wrapping_add(1);
                    }
                }
                continue;
            }
            // The trigger fires while the nail overlaps it; a batted one that
            // is still inside the swing is not struck again.
            let hurt = offset(spec.hurt, [s.x, s.y]);
            if s.batted.is_some()
                || !matches!(s.phase, Fall::Hanging | Fall::Triggered(_) | Fall::Falling)
                || !polygon_hits_box(polygon, hurt)
            {
                continue;
            }
            // OnTriggerEnter2D calls Fall(0) whenever fallen is still false.
            if s.phase != Fall::Falling {
                s.y -= START_FALL_OFFSET;
            }
            s.struck = true;
            out.impact = Some(hurt);
            // Euler(0, 0, angle) * down * hitVelocity: (sin, -cos) of the angle.
            const DIAGONAL: i32 = 46341; // 1/sqrt(2), Q16
            let speed = psx_math::int32::mul_shr_i32(STALACTITE_HIT_SPEED, DIAGONAL, 16);
            let (eighths, vx, vy) = match direction {
                NailDirection::Up => {
                    s.phase = Fall::Broken;
                    out.broken += 1;
                    out.shattered = Some((slot as u8, s.index, [s.x, s.y]));
                    continue;
                }
                NailDirection::Right => (1, speed, -speed),
                NailDirection::Left => (-1, -speed, -speed),
                NailDirection::Down => (0, 0, -STALACTITE_HIT_SPEED),
            };
            s.phase = Fall::Falling;
            s.batted = Some(eighths);
            s.vx = vx;
            s.vy = vy;
            out.batted += 1;
        }
        for g in self.grubs.iter_mut().flatten() {
            let spec = GRUBS[g.index as usize];
            // `Shatter` runs only while the Knight stands in `Hero Range`.
            if g.phase == GrubPhase::Jarred
                && polygon_hits_box(polygon, spec.body)
                && overlap(spec.reach, body)
            {
                g.phase = GrubPhase::Freed(GRUB_FREE_TICKS);
                out.freed += 1;
                out.jar = Some(spec.jar);
                freed_local(spec.local as usize);
                // Host worlds can shatter jars concurrently. Only the guest exports the running count.
                #[cfg(not(test))]
                unsafe {
                    HK_GRUBS_FREED = HK_GRUBS_FREED.wrapping_add(1);
                }
            }
        }
        out
    }
    /// Every frame to draw now, as (frame, origin, quarter, horizontal scale).
    pub fn visible(&self, mut f: impl FnMut(usize, [i32; 2], u8, i32)) {
        for g in self.goams.iter().flatten() {
            let spec = GOAMS[g.index as usize];
            let clip = GOAM_CLIPS[match g.phase {
                GoamPhase::Up => 0,
                GoamPhase::Retract => 1,
                GoamPhase::Down => 2,
                GoamPhase::Burst => 3,
            }] as usize;
            f(
                clip_frame(clip, g.ticks),
                spec.position,
                spec.quarter,
                i32::from(spec.mirror) * spec.stretch,
            );
        }
        for s in self.stalactites.iter().flatten() {
            let spec = STALACTITES[s.index as usize];
            match s.phase {
                Fall::Broken => {}
                Fall::Embedded if spec.embedded == NONE => {}
                Fall::Embedded => {
                    let [dx, dy] = s.axis_offset(spec.embedded_dy);
                    f(spec.embedded as usize, [s.x + dx, s.y + dy], s.turn() | BEHIND_TERRAIN, hk_sim::ONE);
                }
                _ => f(spec.frame as usize, [s.x, s.y], s.turn() | BEHIND_TERRAIN, hk_sim::ONE),
            }
        }
        for g in self.grubs.iter().flatten() {
            let spec = GRUBS[g.index as usize];
            let scale = i32::from(g.facing) * hk_sim::ONE;
            match g.phase {
                GrubPhase::Jarred | GrubPhase::Freed(_) => {
                    // Neither Sad Wait nor Free changes or restarts the active animation.
                    let clip = if g.close || g.wait > GRUB_SAD_TICKS as u8 {
                        GRUB_CLIPS[1]
                    } else {
                        GRUB_CLIPS[0]
                    } as usize;
                    f(clip_frame(clip, g.ticks), spec.grub, 0, scale);
                    if g.phase == GrubPhase::Jarred {
                        f(spec.glass as usize, spec.jar, 0, hk_sim::ONE);
                    }
                }
                GrubPhase::Leaving(_) => f(
                    clip_frame(GRUB_CLIPS[2] as usize, g.ticks),
                    spec.grub,
                    0,
                    scale,
                ),
                GrubPhase::Gone => {}
            }
        }
    }
    /// The scene starts over on the next `enter_scene`, even the same one
    /// (a death reloads the scene the Knight died in).
    pub fn leave(&mut self) {
        self.scene = usize::MAX;
    }
    #[cfg(test)]
    fn goam_phase(&self, n: usize) -> (GoamPhase, bool) {
        let g = self.goams[n].unwrap();
        (g.phase, g.collider)
    }
    #[cfg(test)]
    fn fall(&self, n: usize) -> Fall {
        self.stalactites[n].unwrap().phase
    }
    #[cfg(test)]
    fn grub_phase(&self, n: usize) -> GrubPhase {
        self.grubs[n].unwrap().phase
    }
}

/// Stalactite effect owners in the cooked break effects:
/// `STALACTITE_EFFECT_OWNER | slot << 2 | kind` (host/hk-cook/src/break_effects.rs
/// `STALACTITE_OWNER`), kind 0 an upward slash's dust, 1 the landing's and 2 a fallen one's break.
pub const STALACTITE_EFFECT_OWNER: usize = 0xC000;
/// Raise one stalactite's dust where it is now: its emitters are cooked at
/// its hanging position.
#[cfg(not(test))]
#[inline(never)]
pub fn stalactite_dust(scene: usize, slot: u8, index: u16, kind: usize, at: [i32; 2]) {
    let s = STALACTITES[index as usize].position;
    let owner = STALACTITE_EFFECT_OWNER | (slot as usize) << 2 | kind;
    crate::world::particles::pool().spawn_break_at(scene, owner, [at[0] - s[0], at[1] - s[1]]);
}
/// The cooked draws the drawn view shows for props this module draws itself.
pub fn view_draws(view: usize) -> &'static [u16] {
    match BINDINGS.binary_search_by_key(&(view as u16), |&(r, _)| r) {
        Ok(at) => BINDINGS[at].1,
        Err(_) => &[],
    }
}
/// Hide them, after `world::State::apply` has reset the view's visibility.
#[cfg(not(test))]
pub fn apply(view: usize) {
    for &draw in view_draws(view) {
        crate::render::set_visible(draw as usize, false);
    }
}
/// A frame's world corners for one part, origin-relative box `b`.
pub fn corners(b: [i32; 4], origin: [i32; 2], quarter: u8, sx: i32) -> [[i32; 2]; 4] {
    // A rock scales its y extent as x: once here, on the box.
    let b = if quarter & UNIFORM != 0 {
        [b[0], mulq(b[1], sx), b[2], mulq(b[3], sx)]
    } else {
        b
    };
    // tk2d vertex order the quads use: top-left, top-right, bottom-left, bottom-right.
    let local = [[b[0], b[3]], [b[2], b[3]], [b[0], b[1]], [b[2], b[1]]];
    local.map(|[x, y]| {
        let x = psx_math::int32::mul_shr_i32(x, sx, 16);
        let (x, y) = match quarter & 3 {
            0 => (x, y),
            1 => (-y, x),
            2 => (-x, -y),
            _ => (y, -x),
        };
        // An eighth of a turn: (x -+ y, y +- x) / sqrt(2).
        let diagonal = |v: i32| psx_math::int32::mul_shr_i32(v, 46341, 16);
        let (x, y) = if quarter & EIGHTH_CCW != 0 {
            (diagonal(x - y), diagonal(x + y))
        } else if quarter & EIGHTH_CW != 0 {
            (diagonal(x + y), diagonal(y - x))
        } else {
            (x, y)
        };
        [origin[0] + x, origin[1] + y]
    })
}

#[cfg(not(test))]
mod presentation {
    use super::*;
    use psx_gpu::{
        material::{BlendMode, TextureMaterial},
        prim::QuadTextured,
    };
    use psx_vram::{upload_bytes, Clut, VramRect};
    /// Animation-cache keys, above the charm board's.
    pub const KEY_BASE: u16 = crate::journal::KEY_BASE + crate::journal::KEYS as u16;
    const _: () = assert!((KEY_BASE as usize) + PARTS.len() <= hk_cache::MAX_KEYS);
    const MAX_DRAWS: usize = 16;
    /// The frame's props, decided before the working set is prepared: only
    /// parts whose keys fit the working set are drawn.
    static mut DRAWS: [(u16, [i32; 2], u8, i32); MAX_DRAWS] = [(0, [0; 2], 0, 0); MAX_DRAWS];
    static mut DRAW_COUNT: usize = 0;
    pub fn upload() {
        for i in 0..PALETTE_COUNT {
            upload_bytes(
                VramRect::new(
                    CLUT_RECT.0,
                    CLUT_RECT.1 + i as u16,
                    CLUT_RECT.2,
                    CLUT_RECT.3,
                ),
                &PALETTES[i * 32..i * 32 + 32],
            );
        }
    }
    pub fn texels(part: usize) -> Option<(&'static [u8], u16, u16)> {
        let p = PARTS.get(part)?;
        let (package, start) = PART_ART[part];
        let art = crate::modules::data(crate::modules::ART_GRUB + package as usize)?;
        let start = start as usize;
        let len = (usize::from(p.width) + 3) / 4 * 2 * usize::from(p.height);
        art.get(start..start + len).map(|t| (t, p.width, p.height))
    }
    fn project(p: [i32; 2], camera: (i32, i32)) -> (i32, i32) {
        (
            160 + hk_sim::fixed::project(p[0], camera.0, crate::KNIGHT_SCALE as i32, 28)
                as i32,
            120 - hk_sim::fixed::project(p[1], camera.1, crate::KNIGHT_SCALE as i32, 28)
                as i32,
        )
    }
    fn on_screen(frame: usize, origin: [i32; 2], quarter: u8, sx: i32, camera: (i32, i32)) -> bool {
        let (first, count) = FRAMES[frame];
        (first..first + count).any(|part| {
            let v = corners(PARTS[part as usize].bounds, origin, quarter, sx)
                .map(|p| project(p, camera));
            !(v.iter().all(|p| p.0 < 0)
                || v.iter().all(|p| p.0 >= 320)
                || v.iter().all(|p| p.1 < 0)
                || v.iter().all(|p| p.1 >= 240))
        })
    }
    impl World {
        /// Choose this frame's props and add their keys to the working set,
        /// only as far as it has room: a prop whose parts do not all fit is
        /// left out of the frame rather than drawn in part.
        pub fn append_needed(
            &self,
            camera: (i32, i32),
            rocks: &crate::geo::World,
            needed: &mut [u16],
            len: &mut usize,
        ) {
            let mut n = 0;
            let mut add = |frame: usize, origin: [i32; 2], quarter: u8, sx: i32| {
                if n == MAX_DRAWS || !on_screen(frame, origin, quarter, sx, camera) {
                    return;
                }
                let (first, count) = FRAMES[frame];
                // A gate ends with its room's art (disc::admit_scenes); only if
                // that failed is a prop left out until its art has arrived.
                if !(first..first + count).all(|part| {
                    crate::modules::loaded(
                        crate::modules::ART_GRUB + PART_ART[part as usize].0 as usize,
                    )
                }) {
                    unsafe {
                        crate::modules::HK_MODULE_ART_LATE =
                            crate::modules::HK_MODULE_ART_LATE.saturating_add(1);
                    }
                    return;
                }
                let mut room = *len;
                for part in first..first + count {
                    let key = KEY_BASE + part;
                    if hk_sim::ascii::has(&needed[..room], key) {
                        continue;
                    }
                    if room == needed.len() {
                        return;
                    }
                    needed[room] = key;
                    room += 1;
                }
                *len = room;
                unsafe {
                    DRAWS[n] = (frame as u16, origin, quarter, sx);
                }
                n += 1;
            };
            self.visible(&mut add);
            for c in rocks.coins().filter(|c| {
                c.denomination & crate::geo::ROCK != 0 && c.scene as usize == self.scene
            }) {
                let (frame, origin, quarter, sx) = rock_draw(c);
                add(frame, origin, quarter, sx);
            }
            unsafe {
                DRAW_COUNT = n;
            }
        }
        /// None keeps the single pass. Otherwise split the same admitted
        /// queue around the terrain plane, keeping VRAM priorities intact.
        pub fn draw(&self, camera: (i32, i32), behind: Option<bool>) -> u32 {
            let mut drawn = 0;
            for i in 0..unsafe { DRAW_COUNT } {
                let (frame, origin, quarter, sx) = unsafe { DRAWS[i] };
                if behind.is_some_and(|early| (quarter & BEHIND_TERRAIN != 0) != early) {
                    continue;
                }
                let shade = if quarter & BLACK != 0 { 0 } else { 128 };
                let (first, count) = FRAMES[frame as usize];
                for part in first..first + count {
                    let p = PARTS[part as usize];
                    let key = KEY_BASE + part;
                    let (u, v) = crate::render::animation_uv(key);
                    let right = (u16::from(u) + p.width - 1) as u8;
                    let bottom = (u16::from(v) + p.height - 1) as u8;
                    let clut =
                        Clut::new(CLUT_RECT.0, CLUT_RECT.1 + u16::from(p.clut)).uv_word();
                    let template = QuadTextured::with_material(
                        [(0, 0); 4],
                        [(u, v), (right, v), (u, bottom), (right, bottom)],
                        TextureMaterial::blended(
                            clut,
                            crate::render::animation_tpage_word(key),
                            (shade, shade, shade),
                            BlendMode::Average,
                        ),
                    );
                    let verts = corners(p.bounds, origin, quarter, sx).map(|c| {
                        let (x, y) = project(c, camera);
                        (x.clamp(-1024, 1023) as i16, y.clamp(-1024, 1023) as i16)
                    });
                    crate::render::resident_quad(&template, verts);
                    drawn += 1;
                }
            }
            unsafe {
                HK_PROPS_DRAWN = drawn + if behind == Some(false) { HK_PROPS_DRAWN } else { 0 };
            }
            drawn
        }
    }
}
#[cfg(not(test))]
pub use presentation::{texels, upload, KEY_BASE};

#[cfg(test)]
mod tests {
    use super::*;
    fn scene_of<T>(list: &[T], scene: impl Fn(&T) -> u16) -> Option<usize> {
        list.first().map(|t| scene(t) as usize)
    }
    const FAR: [i32; 4] = [
        -500 * hk_sim::ONE,
        -500 * hk_sim::ONE,
        -499 * hk_sim::ONE,
        -499 * hk_sim::ONE,
    ];
    #[test]
    fn a_goam_cycles_up_retract_down_burst_and_hurts_only_with_its_collider_on() {
        let Some(scene) = scene_of(GOAMS, |g| g.scene) else {
            return;
        };
        let mut w = World::new();
        w.enter_scene(scene, |_| false);
        let first = GOAMS
            .iter()
            .position(|g| g.scene as usize == scene)
            .unwrap();
        let spec = GOAMS[first];
        let (mut phase, _) = w.goam_phase(0);
        let mut seen = std::vec::Vec::new();
        let inside = spec.hurt;
        for _ in 0..600 {
            assert!(w.tick(FAR, [0, 0], 0, |_| [0; 4]).hurt.is_none());
            let (now, _) = w.goam_phase(0);
            if now != phase {
                seen.push(now);
                phase = now;
            }
        }
        let expected = [
            GoamPhase::Retract,
            GoamPhase::Down,
            GoamPhase::Burst,
            GoamPhase::Up,
        ];
        let start = seen.iter().position(|p| *p == GoamPhase::Retract).unwrap();
        assert_eq!(&seen[start..start + 4], &expected);
        // Contact: a Knight standing in the box is hurt while the collider is
        // on and never while the Goam is down.
        let mut w = World::new();
        w.enter_scene(scene, |_| false);
        for _ in 0..600 {
            let t = w.tick(inside, [inside[0], inside[1]], 0, |_| [0; 4]);
            let (phase, collider) = w.goam_phase(0);
            if phase == GoamPhase::Down {
                assert!(!collider);
            }
            if !collider {
                // Only this Goam's box is at `inside`, unless another overlaps.
                let others = w
                    .goams
                    .iter()
                    .flatten()
                    .skip(1)
                    .any(|g| g.collider && overlap(GOAMS[g.index as usize].hurt, inside));
                assert!(t.hurt.is_none() || others);
            } else {
                assert!(t.hurt.is_some());
            }
        }
    }
    #[test]
    fn the_walker_senses_the_goam_on_each_side_while_it_is_down() {
        let Some(scene) = scene_of(GOAMS, |g| g.scene) else {
            return;
        };
        let first = GOAMS.iter().position(|g| g.scene as usize == scene).unwrap();
        let spec = GOAMS[first];
        let mut w = World::new();
        w.enter_scene(scene, |_| false);
        for _ in 0..30 {
            w.tick(FAR, [0, 0], 0, |_| [0; 4]);
            assert_eq!(
                w.goam_windows(-500 * ONE, 0),
                (GOAM_CLEAR, GOAM_CLEAR),
                "no Goam is near a Knight far away"
            );
        }
        // Standing in a Goam's own box, it is on both sides, and 0 while it is hot.
        let (mut down, mut hot) = (0, 0);
        for _ in 0..600 {
            w.tick(FAR, [spec.hurt[0], spec.position[1]], 0, |_| [0; 4]);
            let (left, right) = w.goam_windows(spec.hurt[0], spec.position[1]);
            assert_eq!(left, right, "a box he stands in is on both sides");
            assert!(left <= u32::from(GOAM_DOWN_TICKS), "it is the window's ticks left");
            down += u32::from(left > 0);
            hot += u32::from(left == 0);
        }
        assert!(down > 0 && hot > 0, "a Goam goes down and comes up in ten seconds");
        // Just left of the box it is on the right and not on the left.
        let (left, right) = w.goam_windows(spec.hurt[0] - ONE, spec.position[1]);
        assert!(right <= u32::from(GOAM_DOWN_TICKS));
        assert!(left == GOAM_CLEAR || left <= u32::from(GOAM_DOWN_TICKS));
    }
    #[test]
    fn landing_dust_uses_nearest_downward_terrain_and_falls_back_to_the_body() {
        let at = [ONE, 12 * ONE];
        let cast = |edges: &[[i32; 4]]| landing_effect(at, edges.len(), &|i| edges[i]);
        let low = [0, 2 * ONE, 2 * ONE, 2 * ONE];
        let slope = [0, 7 * ONE, 2 * ONE, 9 * ONE];
        let reverse = [2 * ONE, 9 * ONE, 0, 7 * ONE];
        let above = [0, 13 * ONE, 2 * ONE, 13 * ONE];
        assert_eq!(cast(&[low, slope, above]), [ONE, 8 * ONE]);
        assert_eq!(cast(&[above, reverse, low]), [ONE, 8 * ONE]);
        assert_eq!(cast(&[low]), [ONE, 2 * ONE]);
        let beyond = [0, 2 * ONE - 1, 2 * ONE, 2 * ONE - 1];
        let wall = [ONE / 2, 10 * ONE, ONE / 2, 13 * ONE];
        assert_eq!(cast(&[above, beyond, wall, [0; 4]]), at);
    }

    #[test]
    fn a_blocked_stalactite_rechecks_sight_only_on_a_fresh_entry() {
        let Some(&spec) = STALACTITES.first() else { return };
        let mut w = World::new();
        w.enter_scene(spec.scene as usize, |_| false);
        let [x, top] = spec.position;
        let y = spec.trigger[1] + 2 * ONE;
        let shelf = (top + y) / 2;
        let edge = |_| [x - ONE, shelf, x + ONE / 8, shelf];
        let body = |x| [x - ONE / 4, y - ONE, x + ONE / 4, y];
        let clear = x + 3 * ONE / 4;
        assert!(overlap(spec.trigger, body(x)) && overlap(spec.trigger, body(clear)));
        assert!(segment_hits_terrain(spec.position, [x, y], 1, &edge));
        assert!(!segment_hits_terrain(spec.position, [clear, y], 1, &edge));
        w.tick(body(x), [x, y], 1, edge);
        w.tick(body(clear), [clear, y], 1, edge);
        assert_eq!(w.fall(0), Fall::Hanging, "OnTriggerStayed is not a second entry");
        w.tick(FAR, [0, 0], 1, edge);
        w.tick(body(clear), [clear, y], 1, edge);
        assert_eq!(w.fall(0), Fall::Triggered(STALACTITE_DELAY_TICKS));

        // The alert trigger gates proximity only. A nail still strikes the spike.
        w.enter_scene(usize::MAX, |_| false);
        w.enter_scene(spec.scene as usize, |_| false);
        w.tick(body(x), [x, y], 1, edge);
        let b = offset(spec.hurt, spec.position);
        let poly = [[b[0], b[1]], [b[2], b[1]], [b[2], b[3]]];
        assert_eq!(w.strike(&poly, FAR, NailDirection::Down, |_| {}).batted, 1);
    }

    #[test]
    fn fall_moves_down_before_the_wait_and_only_another_fall_can_repeat_it() {
        let Some(&spec) = STALACTITES.first() else { return };
        let mut world = World::new();
        world.enter_scene(spec.scene as usize, |_| false);
        let x = spec.position[0];
        let y0 = spec.trigger[1] + ONE;
        let trigger = [x - ONE / 4, y0, x + ONE / 4, y0 + ONE];
        let where_ = [x, y0];
        let y = |w: &World| w.stalactites[0].unwrap().y;
        assert_eq!(world.tick(trigger, where_, 0, |_| [0; 4]).fell, 1);
        assert_eq!(y(&world), spec.position[1] - 6554, "Fall applies startFallOffset before its yield");
        assert_eq!(world.tick(trigger, where_, 0, |_| [0; 4]).fell, 0);
        assert_eq!(y(&world), spec.position[1] - 6554);
        let b = offset(spec.hurt, spec.position);
        let poly = [[b[0], b[1]], [b[2], b[1]], [b[2], b[3]]];
        // A nail during the delay starts Fall(0) while fallen is still false.
        assert_eq!(world.strike(&poly, FAR, NailDirection::Down, |_| {}).batted, 1);
        assert_eq!(y(&world), spec.position[1] - 2 * 6554);
        world.enter_scene(usize::MAX, |_| false);
        world.enter_scene(spec.scene as usize, |_| false);
        world.stalactites[0].as_mut().unwrap().phase = Fall::Falling;
        assert_eq!(world.strike(&poly, FAR, NailDirection::Down, |_| {}).batted, 1);
        assert_eq!(y(&world), spec.position[1], "a falling spike skips Fall(0)");
    }

    #[test]
    fn diagonal_stalactites_keep_the_embedded_child_on_the_turned_axis() {
        let Some(&spec) = STALACTITES.first() else { return };
        for direction in [-1, 1] {
            let mut world = World::new();
            world.enter_scene(spec.scene as usize, |_| false);
            let s = world.stalactites[0].as_mut().unwrap();
            s.phase = Fall::Embedded;
            s.batted = Some(direction);
            let (x, y) = (s.x, s.y);
            let mut found = None;
            world.visible(|frame, origin, turn, _| {
                if frame == spec.embedded as usize && turn & (EIGHTH_CCW | EIGHTH_CW) != 0 {
                    assert_ne!(turn & BEHIND_TERRAIN, 0);
                    found = Some(origin);
                }
            });
            let at = found.expect("the embedded child should be drawn");
            // The authored local (0,-0.3) rotates about its parent's origin.
            assert!((at[0] - x - i32::from(direction) * 13902).abs() <= 1);
            assert!((at[1] - y + 13902).abs() <= 1);
            // A nail hit on the rotated child below the pivot is outside the
            // old upright box on either side. It must still reach the breakable.
            let point = [x + i32::from(direction) * ONE / 2, y - ONE / 2];
            let points = [point, [point[0] + 100, point[1]], [point[0], point[1] + 100]];
            assert_eq!(world.strike(&points, FAR, NailDirection::Up, |_| {}).broken, 1);
        }
    }

    #[test]
    fn a_stalactite_hangs_harmless_then_falls_hurts_and_embeds() {
        let Some(scene) = scene_of(STALACTITES, |s| s.scene) else {
            return;
        };
        let mut w = World::new();
        w.enter_scene(scene, |_| false);
        let spec = STALACTITES[STALACTITES
            .iter()
            .position(|s| s.scene as usize == scene)
            .unwrap()];
        let hanging = offset(spec.hurt, spec.position);
        // Touching a hanging one does nothing, outside its trigger.
        assert!(
            w.tick(hanging, [hanging[0], hanging[1]], 0, |_| [0; 4])
                .hurt
                .is_none()
                || overlap(spec.trigger, hanging)
        );
        let mut w = World::new();
        w.enter_scene(scene, |_| false);
        let t = spec.trigger;
        let x = spec.position[0];
        let knight = [
            x - hk_sim::ONE / 2,
            t[1],
            x + hk_sim::ONE / 2,
            t[1] + 2 * hk_sim::ONE,
        ];
        let floor = t[1] - hk_sim::ONE;
        let edge = move |_| {
            [
                spec.position[0] - 4 * hk_sim::ONE,
                floor,
                spec.position[0] + 4 * hk_sim::ONE,
                floor,
            ]
        };
        w.tick(knight, [knight[0], knight[1]], 1, edge);
        assert_eq!(w.fall(0), Fall::Triggered(STALACTITE_DELAY_TICKS));
        for _ in 0..=STALACTITE_DELAY_TICKS {
            w.tick(FAR, [0, 0], 1, edge);
        }
        assert_eq!(w.fall(0), Fall::Falling);
        let mut hurt = false;
        for _ in 0..600 {
            hurt |= w
                .tick(knight, [knight[0], knight[1]], 1, edge)
                .hurt
                .is_some();
            if w.fall(0) == Fall::Embedded {
                break;
            }
        }
        assert!(hurt, "a falling stalactite hurts the Knight under it");
        assert_eq!(w.fall(0), Fall::Embedded);
        // An upward slash breaks a hanging one.
        let mut w = World::new();
        w.enter_scene(scene, |_| false);
        let box_ = offset(spec.hurt, spec.position);
        let poly = [[box_[0], box_[1]], [box_[2], box_[1]], [box_[2], box_[3]]];
        assert_eq!(w.strike(&poly, FAR, NailDirection::Up, |_| {}).broken, 1);
        assert_eq!(w.fall(0), Fall::Broken);
    }
    #[test]
    fn a_struck_stalactite_is_batted_away_harmless_and_embeds() {
        let Some(scene) = scene_of(STALACTITES, |s| s.scene) else {
            return;
        };
        let spec = STALACTITES[STALACTITES
            .iter()
            .position(|s| s.scene as usize == scene)
            .unwrap()];
        let box_ = offset(spec.hurt, spec.position);
        let poly = [[box_[0], box_[1]], [box_[2], box_[1]], [box_[2], box_[3]]];
        let floor = spec.position[1] - 6 * hk_sim::ONE;
        let edge = move |_| {
            [
                spec.position[0] - 40 * hk_sim::ONE,
                floor,
                spec.position[0] + 40 * hk_sim::ONE,
                floor,
            ]
        };
        for (direction, sign) in [
            (NailDirection::Right, 1),
            (NailDirection::Left, -1),
            (NailDirection::Down, 0),
        ] {
            let mut w = World::new();
            w.enter_scene(scene, |_| false);
            let hit = w.strike(&poly, FAR, direction, |_| {});
            assert_eq!((hit.broken, hit.batted), (0, 1));
            assert_eq!(w.fall(0), Fall::Falling);
            // Struck once: still inside the swing, it is not struck again.
            assert_eq!(w.strike(&poly, FAR, direction, |_| {}).batted, 0);
            // A Knight standing in its path is never hurt by it now.
            let mut hurt = false;
            let mut ticks = 0;
            let mut landing = None;
            while w.fall(0) == Fall::Falling && ticks < 600 {
                let s = w.stalactites[0].unwrap();
                let path = offset(spec.hurt, [s.x, s.y]);
                let step = w.tick(path, [path[0], path[1]], 1, edge);
                hurt |= step.hurt.is_some();
                landing = step.landed;
                ticks += 1;
            }
            assert!(!hurt, "a struck stalactite does not hurt");
            assert_eq!(w.fall(0), Fall::Embedded);
            let s = w.stalactites[0].unwrap();
            let (_, _, point) = landing.expect("terrain contact");
            // The collider turns with the strike. The source's separate
            // landEffectPrefabs ray still casts straight down from the body.
            let tip = if sign == 0 { spec.hurt[1] } else {
                (spec.hurt[1] as f64 * std::f64::consts::FRAC_1_SQRT_2).round() as i32
            };
            let [tx, ty] = s.axis_offset(spec.hurt[1]);
            assert!((tx + sign * tip).abs() <= 1 && (ty - tip).abs() <= 1);
            assert!(s.y + ty <= floor && s.y + ty - s.vy / 60 >= floor);
            assert_eq!(point, [s.x, floor]);
            // Straight lines at hitVelocity, 45 degrees below the horizontal
            // for a side slash: as far across as down.
            let (dx, dy) = (s.x - spec.position[0], spec.position[1] - s.y);
            assert!(dy > 0);
            assert_eq!(dx.signum(), sign);
            if sign != 0 {
                assert!((dx.abs() - dy).abs() <= 2 * hk_sim::ONE, "dx {dx} dy {dy}");
            }
            assert!(
                ticks < 60,
                "50 units a second covers six units in well under a second"
            );
        }
    }
    #[test]
    fn an_upward_slash_breaks_a_stalactite_where_it_hangs() {
        let Some(scene) = scene_of(STALACTITES, |s| s.scene) else {
            return;
        };
        let spec = STALACTITES[STALACTITES
            .iter()
            .position(|s| s.scene as usize == scene)
            .unwrap()];
        let mut w = World::new();
        w.enter_scene(scene, |_| false);
        let box_ = offset(spec.hurt, spec.position);
        let poly = [[box_[0], box_[1]], [box_[2], box_[1]], [box_[2], box_[3]]];
        let hit = w.strike(&poly, FAR, NailDirection::Up, |_| {});
        assert_eq!((hit.broken, hit.batted, hit.impact), (1, 0, Some(box_)));
        assert_eq!(
            hit.shattered.map(|(slot, _, at)| (slot, at)),
            Some((0, [spec.position[0], spec.position[1] - 6554]))
        );
        assert_eq!(w.fall(0), Fall::Broken);
        assert!(ROCK_TICKS > 0);
    }
    #[test]
    fn a_jar_breaks_only_with_the_knight_in_range_and_a_freed_grub_stays_gone() {
        let Some(scene) = scene_of(GRUBS, |g| g.scene) else {
            return;
        };
        let spec = GRUBS[GRUBS
            .iter()
            .position(|g| g.scene as usize == scene)
            .unwrap()];
        let poly = [
            [spec.body[0], spec.body[1]],
            [spec.body[2], spec.body[1]],
            [spec.body[2], spec.body[3]],
        ];
        let mut w = World::new();
        w.enter_scene(scene, |_| false);
        assert_eq!(
            w.strike(&poly, FAR, NailDirection::Right, |_| panic!("out of range"))
                .freed,
            0
        );
        let mut saved = None;
        assert_eq!(
            w.strike(&poly, spec.reach, NailDirection::Right, |l| saved = Some(l))
                .freed,
            1
        );
        assert_eq!(saved, Some(spec.local as usize));
        for _ in 0..1000 {
            w.tick(FAR, [0, 0], 0, |_| [0; 4]);
        }
        assert_eq!(w.grub_phase(0), GrubPhase::Gone);
        let mut w = World::new();
        w.enter_scene(scene, |l| l == spec.local as usize);
        assert_eq!(w.grub_phase(0), GrubPhase::Gone);
    }
    #[test]
    fn grub_finishes_sad_and_idle_waits_before_greeting_again() {
        for &spec in GRUBS {
            let mut w = World::new();
            w.enter_scene(spec.scene as usize, |_| false);
            let near = spec.close;
            let tick = |w: &mut World, body| w.tick(body, spec.grub, 0, |_| [0; 4]).grub;
            assert_eq!(tick(&mut w, near), Some((GRUB_ALERT, spec.grub)));
            for _ in 0..9 {
                assert_eq!(tick(&mut w, near), None);
            }
            assert_eq!(tick(&mut w, FAR), None);
            for t in 0..60 {
                if t > 0 {
                    assert_eq!(tick(&mut w, near), (t == 30).then_some((GRUB_SAD, spec.grub)));
                }
                let expected = if t < 30 {
                    clip_frame(GRUB_CLIPS[1] as usize, t + 10)
                } else {
                    clip_frame(GRUB_CLIPS[0] as usize, t - 30)
                };
                let mut shown = None;
                w.visible(|frame, at, _, _| {
                    if at == spec.grub {
                        shown = Some(frame);
                    }
                });
                assert_eq!(shown, Some(expected), "scene {} at tick {t}", spec.scene);
            }
            assert_eq!(tick(&mut w, near), Some((GRUB_ALERT, spec.grub)));
        }
    }

    #[test]
    fn a_shattered_grub_keeps_its_pose_until_leave_then_digs_once() {
        for &spec in GRUBS {
            let poly = [
                [spec.body[0], spec.body[1]],
                [spec.body[2], spec.body[1]],
                [spec.body[2], spec.body[3]],
            ];
            // FREE is global. It must interrupt even Sad Wait and Idle Wait.
            for (body, away, before) in [(spec.close, 0, 1), (FAR, 0, 0), (spec.close, 8, 1), (spec.close, 42, 0)] {
                let mut w = World::new();
                w.enter_scene(spec.scene as usize, |_| false);
                for _ in 0..11 {
                    w.tick(body, spec.grub, 0, |_| [0; 4]);
                }
                for _ in 0..away {
                    w.tick(FAR, spec.grub, 0, |_| [0; 4]);
                }
                let age = w.grubs[0].unwrap().ticks;
                assert_eq!(w.strike(&poly, spec.reach, NailDirection::Right, |_| {}).freed, 1);
                // frame.rs strikes before advancing props, so tick zero is the hit itself.
                for t in 0..=180 {
                    let sound = w.tick(FAR, spec.grub, 0, |_| [0; 4]).grub;
                    let expected = match t {
                        60 => Some((GRUB_LEAVE, spec.grub)),
                        150 => Some((GRUB_DIG, spec.grub)),
                        _ => None,
                    };
                    assert_eq!(sound, expected, "scene {} at tick {t}", spec.scene);
                    let mut shown = None;
                    w.visible(|frame, at, _, _| {
                        if at == spec.grub {
                            shown = Some(frame);
                        }
                        assert_ne!(at, spec.jar);
                    });
                    let expected = match t {
                        0..60 => Some(clip_frame(GRUB_CLIPS[before] as usize, age + t + 1)),
                        60..180 => Some(clip_frame(GRUB_CLIPS[2] as usize, t - 60)),
                        _ => None,
                    };
                    assert_eq!(shown, expected, "scene {} at tick {t}", spec.scene);
                }
            }
        }
    }

    #[test]
    fn a_jarred_grub_cries_greets_and_sulks_as_grub_control_does() {
        let scene = GRUBS[0].scene as usize;
        let spec = GRUBS[0];
        let mut w = World::new();
        w.enter_scene(scene, |_| false);
        let mut sounds = |w: &mut World, body: [i32; 4], ticks: u32| {
            let mut heard = [0u32; 4];
            let mut first = [u32::MAX; 4];
            for t in 0..ticks {
                if let Some((s, at)) = w.tick(body, [0, 0], 0, |_| [0; 4]).grub {
                    assert_eq!(at, spec.grub);
                    heard[s as usize] += 1;
                    first[s as usize] = first[s as usize].min(t);
                }
            }
            (heard, first)
        };
        // Away: Idle's WaitRandom 3 to 6 s between cries, and nothing else.
        let (heard, first) = sounds(&mut w, FAR, 60 * 60);
        assert!((10..=20).contains(&heard[GRUB_CRY as usize]), "{heard:?}");
        assert!(u32::from(GRUB_CRY_TICKS[0]) <= first[GRUB_CRY as usize] + 1);
        assert_eq!(heard[1..], [0, 0, 0]);
        // Close: one alert, no cries while he stays.
        let (heard, first) = sounds(&mut w, spec.close, 60 * 10);
        assert_eq!((heard, first[GRUB_ALERT as usize]), ([0, 1, 0, 0], 0));
        // Away again: the sad sound after 0.5 s, the next cry no sooner than 1 s plus the wait.
        let (heard, first) = sounds(&mut w, FAR, 60 * 3);
        assert_eq!((heard[GRUB_SAD as usize], first[GRUB_SAD as usize]), (1, GRUB_SAD_TICKS));
        assert_eq!(heard[GRUB_CRY as usize], 0);
    }
    #[test]
    fn corners_turn_and_mirror_the_frame_box() {
        let b = [-hk_sim::ONE, 0, hk_sim::ONE, 2 * hk_sim::ONE];
        assert_eq!(
            corners(b, [0, 0], 0, hk_sim::ONE)[0],
            [-hk_sim::ONE, 2 * hk_sim::ONE]
        );
        assert_eq!(
            corners(b, [0, 0], 0, -hk_sim::ONE)[0],
            [hk_sim::ONE, 2 * hk_sim::ONE]
        );
        assert_eq!(
            corners(b, [0, 0], 2, hk_sim::ONE)[0],
            [hk_sim::ONE, -2 * hk_sim::ONE]
        );
        assert_eq!(
            corners(b, [0, 0], 1, hk_sim::ONE)[0],
            [-2 * hk_sim::ONE, -hk_sim::ONE]
        );
        // A rock scales y as x; the black bit changes no corner.
        assert_eq!(
            corners(b, [0, 0], UNIFORM | BLACK, hk_sim::ONE / 2)[0],
            [-hk_sim::ONE / 2, hk_sim::ONE]
        );
    }
    #[test]
    fn every_clip_frame_and_part_exists() {
        for c in CLIPS {
            assert!(usize::from(c.first + c.count) <= CLIP_FRAMES.len());
        }
        for &f in CLIP_FRAMES {
            assert!((f as usize) < FRAMES.len());
        }
        for &(first, count) in FRAMES {
            assert!(usize::from(first + count) <= PARTS.len());
        }
        for p in PARTS {
            assert!(p.width <= 64 && p.height <= 64);
        }
    }
}
