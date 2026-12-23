//! Glowing Womb (charm 22) in the game: the Knight's `Hatchling Spawn` and up to `Hatchling Max` hatchlings
//! (hk_sim::hatchling holds both machines and cites the original).
//!
//! Each tick, with the charm worn: the spawner runs (a hatch spends `Soul Cost` from the vessel, `TakeMP`); each hatchling
//! runs its tick, its body moves against the room's terrain (the `Terrain Detector` circle, off while it teleports) and
//! `ObjectBounce` turns it; one in `Follow` looks for an enemy in its `Enemy Range` with nothing in between, and one
//! attacking tests its `Damager` against the enemies. The first that touches one this tick lands its hit: a
//! `Source::Hatchling` hit (class Spell, attack type Generic) goes into the tick's hero attacks, so every family takes it
//! through the path the nail and spells use, and the hatchling bursts (`HIT LANDED`). A second one touching an enemy on the
//! same tick lands on the next. The enemies are the ones the last enemy pass published (`note_target`): every actor that
//! answers a hit there, and Hornet in her fight.
//!
//! A gate counts what is alive (`LEAVING SCENE`) and the next scene gets that many again at the Knight (`QUICK SPAWN`);
//! a hazard respawn recycles them (`HAZARD RELOAD`); a death and taking the charm off end them (`K HATCHLING END`); the
//! bench sends `BENCHREST` and `BENCHREST END` as `atBench` turns on and off.
//!
//! Their art is the `art_womb` pack (host/ability_art.py `WOMB_CLIPS`), carried while the charm is worn where the pool has
//! room for it (frame.rs `carry_ability_art`, bit 4): where it is not resident they still fly and fight, unseen. Their
//! sounds and the `SpawnBlood` of a hatch are not built (no SPU rows).
use crate::ability_art::{self, KNIGHT_HATCHLING, WOMB_CLIPS, WOMB_SEQUENCE};
use hk_sim::hatchling::{self as hs, Clip, Hatchling, Senses, Spawner, WombParams};
use hk_sim::hero_attack::{Class, HeroHit, Source};
use hk_sim::{Params, Player, ONE};

/// `Hatchling Max` as cooked; a larger cooked maximum is held to this many.
pub const SLOTS: usize = 4;
/// Enemies the last enemy pass published.
const TARGETS: usize = 16;
const NO_TARGET: u32 = u32::MAX;

static mut HATCHLINGS: [Option<Hatchling>; SLOTS] = [None; SLOTS];
/// The enemy each hatchling attacks (`target`), and where it was last seen: an enemy that is no longer published (dead,
/// out of the pass) leaves its last place, as the source's inactive target keeps its transform.
static mut TARGET_OF: [u32; SLOTS] = [NO_TARGET; SLOTS];
static mut TARGET_AT: [[i32; 2]; SLOTS] = [[0; 2]; SLOTS];
static mut GROUNDED: [bool; SLOTS] = [false; SLOTS];
static mut SPAWNER: Spawner = Spawner::new();
static mut SCENE: usize = usize::MAX;
static mut AT_BENCH: bool = false;
static mut DEAD: bool = false;
static mut SEED: u32 = 0x5eed_0016;
/// The published enemies: key, origin, hit box. `ACTIVE` while a hatchling is alive, so the enemy pass publishes nothing
/// otherwise.
static mut CANDIDATES: [(u32, [i32; 2], [i32; 4]); TARGETS] = [(0, [0; 2], [0; 4]); TARGETS];
static mut CANDIDATE_COUNT: usize = 0;
static mut ACTIVE: bool = false;

/// Hatches (`Hatch`) and gate respawns (`Respawn`) so far, for the walks.
#[no_mangle]
pub static mut HK_WOMB_HATCHED: u32 = 0;
#[no_mangle]
pub static mut HK_WOMB_RESPAWNED: u32 = 0;
/// Hatchlings alive now.
#[no_mangle]
pub static mut HK_WOMB_LIVE: u32 = 0;
/// Targets taken (`Follow` to `Attack`), hits landed (each a burst) and teleports home.
#[no_mangle]
pub static mut HK_WOMB_ATTACKS: u32 = 0;
#[no_mangle]
pub static mut HK_WOMB_HITS: u32 = 0;
#[no_mangle]
pub static mut HK_WOMB_TELES: u32 = 0;
/// Of the enemies' hits and kills, the hatchlings' (enemies.rs `Events::womb_hits`, the shared path).
#[no_mangle]
pub static mut HK_WOMB_ENEMY_HITS: u32 = 0;
#[no_mangle]
pub static mut HK_WOMB_KILLS: u32 = 0;
/// SOUL the hatches took.
#[no_mangle]
pub static mut HK_WOMB_SOUL_SPENT: u32 = 0;
/// The first live hatchling's position (Q16), for the stills.
#[no_mangle]
pub static mut HK_WOMB_X: i32 = 0;
#[no_mangle]
pub static mut HK_WOMB_Y: i32 = 0;
/// Hatchling frames drawn, and frames that could not be (art not resident or no animation slot).
#[no_mangle]
pub static mut HK_WOMB_DRAWN: u32 = 0;
#[no_mangle]
pub static mut HK_WOMB_UNDRAWN: u32 = 0;

/// An enemy the hatchlings can see and hit (enemies.rs, enemies/hornet.rs): its pool slot and source id (the key), its
/// origin (what `DoChaseSimple` flies at and the `Linecast` aims at) and the box hits are tested against.
#[inline(never)]
pub fn note_target(slot: usize, source_id: u32, origin: [i32; 2], bounds: [i32; 4]) {
    unsafe {
        if !ACTIVE || CANDIDATE_COUNT >= TARGETS {
            return;
        }
        CANDIDATES[CANDIDATE_COUNT] = ((slot as u32) << 24 ^ source_id, origin, bounds);
        CANDIDATE_COUNT += 1;
    }
}
fn candidates() -> &'static [(u32, [i32; 2], [i32; 4])] {
    // SAFETY: single-threaded guest; the list is written only by `note_target` during the enemy pass.
    unsafe { (&*core::ptr::addr_of!(CANDIDATES)).get_unchecked(..CANDIDATE_COUNT) }
}
/// The circle reaches the box.
fn circle_hits(centre: [i32; 2], radius: i32, b: [i32; 4]) -> bool {
    let dx = centre[0] - centre[0].clamp(b[0], b[2]);
    let dy = centre[1] - centre[1].clamp(b[1], b[3]);
    hk_sim::fixed::within(dx >> 4, dy >> 4, radius >> 4)
}
/// The `Damager` circle as an octagon (the shared hit test takes polygons and boxes).
const DAMAGER: [[i32; 2]; 8] = {
    let (r, d) = (hs::BODY_RADIUS, hs::BODY_RADIUS * 46_341 / 65_536);
    [[r, 0], [d, d], [0, r], [-d, d], [-r, 0], [-d, -d], [0, -r], [d, -d]]
};

/// What `tick` needs of the frame.
pub struct World<'a, E: Fn(usize) -> [i32; 4]> {
    pub scene: usize,
    pub hero: [i32; 2],
    /// PlayerData `disablePause`: a conversation or a scripted lock holds the Knight.
    pub paused: bool,
    pub at_bench: bool,
    /// Fury of the Fallen worn at exactly one mask (`OnEnable`: `details.damage += 5`).
    pub fury: bool,
    pub edge_count: usize,
    pub edge: &'a E,
}

/// One tick: the spawner, the hatchlings, their bodies, their targets and the hit one of them lands, if any.
#[cfg_attr(target_arch = "mips", optimize(size))]
#[inline(never)]
pub fn tick<E: Fn(usize) -> [i32; 4]>(params: WombParams, vitals: &mut hk_sim::Vitals, world: &World<'_, E>) -> Option<HeroHit> {
    // SAFETY: single-threaded guest; nothing else touches these statics during the tick.
    let slots = unsafe { &mut *core::ptr::addr_of_mut!(HATCHLINGS) };
    let spawner = unsafe { &mut *core::ptr::addr_of_mut!(SPAWNER) };
    if vitals.dead {
        // Hero Death Anim's `Send Events`: `K HATCHLING END`.
        if !unsafe { DEAD } {
            slots.iter_mut().flatten().for_each(Hatchling::charms_end);
            unsafe { DEAD = true };
        }
    } else {
        unsafe { DEAD = false };
        if unsafe { SCENE } != world.scene {
            unsafe { SCENE = world.scene };
            spawner.level_loaded();
        }
        if unsafe { AT_BENCH } != world.at_bench {
            unsafe { AT_BENCH = world.at_bench };
            for h in slots.iter_mut().flatten() {
                if world.at_bench {
                    h.bench_rest_start();
                } else {
                    h.bench_rest_end();
                }
            }
        }
        let live = slots.iter().flatten().count() as u8;
        let step = spawner.tick(&params, live, vitals.soul, world.paused);
        if step.end_all {
            slots.iter_mut().flatten().for_each(Hatchling::charms_end);
        }
        let damage = params.damage + if world.fury { 5 } else { 0 };
        if step.hatch {
            vitals.take_soul(params.soul_cost);
            vitals.soul_spent();
            unsafe {
                HK_WOMB_HATCHED = HK_WOMB_HATCHED.wrapping_add(1);
                HK_WOMB_SOUL_SPENT = HK_WOMB_SOUL_SPENT.wrapping_add(u32::from(params.soul_cost));
            }
            spawn(slots, world.hero, false, damage);
        }
        for _ in 0..step.respawn {
            unsafe { HK_WOMB_RESPAWNED = HK_WOMB_RESPAWNED.wrapping_add(1) };
            spawn(slots, world.hero, true, damage);
        }
    }
    let mut hit = None;
    for (i, slot) in slots.iter_mut().enumerate() {
        let Some(h) = slot else { continue };
        let target = unsafe { TARGET_OF[i] };
        if target != NO_TARGET {
            if let Some(&(_, at, _)) = candidates().iter().find(|c| c.0 == target) {
                unsafe { TARGET_AT[i] = at };
            }
        }
        let was_tele = h.state() == hs::State::Tele;
        let senses = Senses {
            hero: world.hero,
            target: (target != NO_TARGET).then(|| unsafe { TARGET_AT[i] }),
            grounded: unsafe { GROUNDED[i] },
            at_bench: world.at_bench,
        };
        let step = h.tick(&senses);
        if step.rest {
            h.position[1] -= hs::REST_SINK;
        }
        if !was_tele && h.state() == hs::State::Tele {
            unsafe { HK_WOMB_TELES = HK_WOMB_TELES.wrapping_add(1) };
        }
        if h.state() != hs::State::Attack {
            unsafe { TARGET_OF[i] = NO_TARGET };
        }
        unsafe { GROUNDED[i] = move_body(h, world) };
        if h.wants_target() {
            let centre = h.position;
            let seen = candidates().iter().find(|&&(_, at, b)| {
                circle_hits(centre, hs::ENEMY_RANGE, b)
                    && hk_sim::runner_senses::line_of_sight(centre, at, true, world.edge_count, world.edge).unwrap_or(true)
            });
            if let Some(&(key, at, _)) = seen {
                h.acquire();
                unsafe {
                    TARGET_OF[i] = key;
                    TARGET_AT[i] = at;
                    HK_WOMB_ATTACKS = HK_WOMB_ATTACKS.wrapping_add(1);
                }
            }
        }
        if hit.is_none() {
            if let Some((centre, radius)) = h.damager() {
                if candidates().iter().any(|&(_, _, b)| circle_hits(centre, radius, b)) {
                    let mut landed = HeroHit::polygon(Source::Hatchling, Class::Spell, &DAMAGER, centre, 1);
                    landed.damage = h.damage();
                    hit = Some(landed);
                    h.hit_landed();
                    unsafe { HK_WOMB_HITS = HK_WOMB_HITS.wrapping_add(1) };
                }
            }
        }
        if h.gone() {
            *slot = None;
            unsafe { TARGET_OF[i] = NO_TARGET };
        }
    }
    let live = slots.iter().flatten().count();
    unsafe {
        HK_WOMB_LIVE = live as u32;
        if let Some(h) = slots.iter().flatten().next() {
            HK_WOMB_X = h.position[0];
            HK_WOMB_Y = h.position[1];
        }
        ACTIVE = live != 0;
        CANDIDATE_COUNT = 0;
    }
    hit
}
/// `SpawnObjectFromGlobalPool` at the Knight into a free slot.
fn spawn(slots: &mut [Option<Hatchling>; SLOTS], at: [i32; 2], quick: bool, damage: u16) {
    if let Some(i) = slots.iter().position(Option::is_none) {
        let seed = unsafe {
            SEED = psx_fx::NrLcg::step(SEED);
            SEED
        };
        slots[i] = Some(Hatchling::spawn(at, quick, damage, seed));
        unsafe {
            TARGET_OF[i] = NO_TARGET;
            GROUNDED[i] = false;
            ACTIVE = true;
        }
    }
}
/// The physics step's move of one body by its velocity for a 60 Hz tick: through the room's terrain as a box round its
/// circle (the actors' flyer move, `Player::step` with no gravity) while its terrain collider is on, freely while it is
/// off. Returns whether its `Ground Range` touches ground.
fn move_body<E: Fn(usize) -> [i32; 4]>(h: &mut Hatchling, world: &World<'_, E>) -> bool {
    if !h.moving() {
        return false;
    }
    let v = h.velocity();
    if !h.terrain() {
        h.position[0] += v[0] / 60;
        h.position[1] += v[1] / 60;
        return false;
    }
    let centre = h.body_centre();
    let offset = centre[0] - h.position[0];
    let mut body = Player::spawn(centre[0], h.position[1]);
    let p = Params {
        speed: v[0].abs(),
        fall: 100 * ONE,
        half_width: hs::BODY_RADIUS,
        bottom: hs::BODY_OFFSET[1] - hs::BODY_RADIUS,
        top: hs::BODY_OFFSET[1] + hs::BODY_RADIUS,
        ..Params::ZERO
    };
    body.vy = v[1];
    body.step(p, v[0].signum(), false, world.edge_count, world.edge);
    let moved = [body.x - centre[0], body.y - h.position[1]];
    let blocked = [v[0] != 0 && moved[0] != v[0] / 60, v[1] != 0 && moved[1] != v[1] / 60];
    h.position = [body.x - offset, body.y];
    h.moved(blocked);
    body.grounded || (blocked[1] && v[1] < 0)
}
/// `LEAVING SCENE` (frame.rs `take_gate`): the count goes to the spawner, the bodies go.
pub fn leaving_scene(params: WombParams) {
    let slots = unsafe { &mut *core::ptr::addr_of_mut!(HATCHLINGS) };
    let live = slots.iter().flatten().count() as u8;
    unsafe { (*core::ptr::addr_of_mut!(SPAWNER)).leaving_scene(&params, live) };
    clear();
}
/// `HAZARD RELOAD`: every hatchling recycled where it is.
pub fn hazard_reload() {
    clear();
}
/// A respawn after a death or a new session: nothing carries over, and the spawner starts over at `Check Equipped`.
pub fn reset() {
    clear();
    unsafe {
        SPAWNER = Spawner::new();
        SCENE = usize::MAX;
        AT_BENCH = false;
        DEAD = false;
    }
}
fn clear() {
    unsafe {
        HATCHLINGS = [None; SLOTS];
        TARGET_OF = [NO_TARGET; SLOTS];
        GROUNDED = [false; SLOTS];
        ACTIVE = false;
        CANDIDATE_COUNT = 0;
        HK_WOMB_LIVE = 0;
    }
}
/// The cooked frame a clip shows at `age` ticks (tk2d's loop, loop section and once), through `WOMB_SEQUENCE`.
fn frame_of(clip: Clip, age: u16) -> usize {
    let (offset, count, fps, wrap, loop_start) = WOMB_CLIPS[clip as usize];
    let (count, loop_start) = (usize::from(count), usize::from(loop_start));
    let frame = hk_sim::fixed::mul_div_floor(u32::from(age), u32::from(fps), 60) as usize;
    let at = match wrap {
        0 => frame % count,
        1 if frame >= count && loop_start < count => loop_start + (frame - loop_start) % (count - loop_start),
        _ => frame.min(count - 1),
    };
    ability_art::ABILITY_CLIPS[KNIGHT_HATCHLING].start + usize::from(WOMB_SEQUENCE[usize::from(offset) + at])
}
/// Frames to draw this frame, one per visible hatchling.
static mut FRAMES: [u16; SLOTS] = [u16::MAX; SLOTS];
/// Ask for the hatchlings' animation keys. False, and nothing asked for, when the pack is not resident or the cache's
/// slots are spoken for: they may simply not draw.
#[cfg_attr(target_arch = "mips", optimize(size))]
#[inline(never)]
pub fn request(needed: &mut [u16], needed_len: &mut usize) -> bool {
    let slots = unsafe { &*core::ptr::addr_of!(HATCHLINGS) };
    let frames = unsafe { &mut *core::ptr::addr_of_mut!(FRAMES) };
    *frames = [u16::MAX; SLOTS];
    let visible = slots.iter().flatten().filter(|h| h.visible()).count() as u32;
    if visible == 0 {
        return false;
    }
    let (start, room) = (*needed_len, hk_cache::SLOTS.min(needed.len()));
    if !ability_art::ready(KNIGHT_HATCHLING) {
        unsafe { HK_WOMB_UNDRAWN = HK_WOMB_UNDRAWN.wrapping_add(visible) };
        return false;
    }
    for (i, h) in slots.iter().enumerate() {
        let Some(h) = h.as_ref().filter(|h| h.visible()) else { continue };
        let (clip, age) = h.clip();
        let frame = frame_of(clip, age) as u16;
        frames[i] = frame;
        let key = ability_art::KEY_BASE + frame;
        if hk_sim::ascii::has(&needed[start..*needed_len], key) {
            continue;
        }
        if *needed_len >= room {
            *needed_len = start;
            *frames = [u16::MAX; SLOTS];
            unsafe { HK_WOMB_UNDRAWN = HK_WOMB_UNDRAWN.wrapping_add(visible) };
            return false;
        }
        needed[*needed_len] = key;
        *needed_len += 1;
    }
    true
}
/// Draw the hatchlings `request` asked for: just behind the Knight (their z is 0.0041 to 0.0049 against his 0.004).
#[cfg(not(test))]
#[inline(never)]
pub fn draw(camera: (i32, i32)) -> u32 {
    let slots = unsafe { &*core::ptr::addr_of!(HATCHLINGS) };
    let frames = unsafe { &*core::ptr::addr_of!(FRAMES) };
    let mut drawn = 0;
    for (h, &frame) in slots.iter().zip(frames.iter()) {
        let (Some(h), true) = (h, frame != u16::MAX) else { continue };
        drawn += ability_art::draw(usize::from(frame), h.position[0], h.position[1], h.facing(), camera, 128);
    }
    unsafe { HK_WOMB_DRAWN = HK_WOMB_DRAWN.wrapping_add(drawn) };
    drawn
}
/// Whether the hatchlings' art is wanted (the charm is worn).
pub fn wants_art(params: WombParams) -> bool {
    params.on()
}
