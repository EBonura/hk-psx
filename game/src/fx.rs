//! Effects of objects the Breakable cook does not own, raised through the break-effect pool.
//!
//! The owners are the cooker's (host/hk-cook/src/break_effects/fx.rs): emitters cooked in place
//! (the Great Door's dust) take no offset; the others are cooked at their anchor's origin and
//! raised where the anchor is now. A scene whose effect art did not fit has no emitter for an
//! owner, and raising it spawns nothing.

/// The nail's hit dust, the one owner `world.rs` raises on its own.
pub const HIT_DUST: usize = crate::world::particles::HIT_DUST_OWNER;
pub const DOOR_DUST: usize = 0xD010;
pub const DOOR_RUBBLE: usize = 0xD011;
pub const DOOR_CHIPS: usize = 0xD012;
pub const HIT_CHIPS: usize = 0xD013;
pub const HIT_FLASH: usize = 0xD014;
pub const DOOR_FAST: usize = 0xD016;
pub const DOOR_PIECES: usize = 0xD017;
pub const COCOON: usize = 0xD020;
pub const COCOON_CAP_RIGHT: usize = 0xD021;
pub const COCOON_CAP_LEFT: usize = 0xD022;
pub const JAR_GLASS: usize = 0xD030;
pub const SCUTTLER_BLOOD: usize = 0xD023;
pub const COCOON_SLASH: usize = 0xD024;
pub const FK_BARREL: usize = 0xD05A;
pub const SPIKE_BALL: usize = 0xD05B;
pub const SPIKE_STRIKE: usize = 0xD05C;
pub const SPIKE_BITS: usize = 0xD05D;
pub const SPIKE_TRAIL: usize = 0xD05E;
pub const GULKA_STEAM: usize = 0xD062;
pub const GULKA_POP: usize = 0xD063;
pub const FK_DUST: usize = 0xD040;
pub const FK_MIST: usize = 0xD041;
pub const FK_FIRE: usize = 0xD042;
/// Every boss's death (game/src/boss_fx.rs): each boss scene cooks its own emitters under these two.
pub const BOSS_BLEED: usize = 0xD043;
pub const BOSS_BURST: usize = 0xD044;
pub const ORB_GET: usize = 0xD05B;
pub const BOSS_HIT: usize = 0xD045;
/// Hornet's own (host/hk-cook break_effects/fx.rs `collect_hornet`): the ghost streaks of a hit to the right, up, left and
/// down, her stagger (the False Knight's too), her hard landing, her corpse's grass as it leaps away, and the corpse's two ghost bursts.
pub const HORNET_GHOST_RIGHT: usize = 0xD046;
pub const HORNET_GHOST_UP: usize = 0xD047;
pub const HORNET_GHOST_LEFT: usize = 0xD048;
pub const HORNET_GHOST_DOWN: usize = 0xD049;
pub const STUN: usize = 0xD04A;
pub const HORNET_DUST: usize = 0xD04B;
pub const HORNET_GRASS: usize = 0xD04C;
pub const HORNET_ESCAPE: usize = 0xD04D;
pub const HORNET_GHOSTS_1: usize = 0xD04E;
pub const HORNET_GHOSTS_2: usize = 0xD04F;
/// King's Pass's opening crows (`Initial Fall Impact`'s `Flock`), cooked in place: raised at no offset.
pub const OPENING_FLOCK: usize = 0xD050;
pub const GP1_GRASS: usize = 0xD051;
pub const CROSSING_GRASS: usize = 0xD052;
pub const CROSSING_DUST: usize = 0xD053;
/// The Jiji Door and Jiji (jiji.rs), cooked in place: raised at no offset.
pub const JIJI_DOOR_ANTIC: usize = 0xD054;
pub const JIJI_DOOR_SLAM: usize = 0xD055;
pub const JIJI_LAND: usize = 0xD056;
pub const JIJI_FLOOR: usize = 0xD057;
pub const JIJI_TRAIL: usize = 0xD058;
pub const JIJI_WAVE: usize = 0xD059;
/// `Block Hit v2`, the spark of a TinkEffect (frame.rs `tink_answer`) and of a blow an enemy refuses, cooked in the scenes that hold a
/// either where their effect art has room: `TINK | turn`, turned 0, 90, 180 or 270 degrees
/// (turn 0 to 3: a right, up, left or down slash), raised where the spark stands.
pub const TINK: usize = 0xD070;
/// `Slam Effect` under a boss's slam, turned as `TINK` is, and `Nail Clash Effect` at the Knight where a blade parries the
/// nail, in the scenes that hold one.
pub const SLAM: usize = 0xD074;
pub const CLASH: usize = 0xD078;
/// `Knight Spike Death` and `Knight Acid Death`, `HAZARD_DEATH | type` (DamageHero's 2 or 3): his body while a hazard has
/// him, raised where it touched him.
pub const HAZARD_DEATH: usize = 0xD07C;
/// A thorn's answer to the nail, `THORN | turn` (turned as `TINK` is), raised where the slash meets it.
pub const THORN: usize = 0xD0A0;
/// The Knight's `Hard Land Effect`, its scene's surface variant (host/hk-cook break_effects.rs
/// `HERO_HARD_LAND_OWNER`), raised at the Knight.
pub const HARD_LAND: usize = 0xFFFA;

/// Raise `owner`'s emitters, moved by `at` (world, Q16).
#[cfg(not(test))]
#[inline(never)]
pub fn raise(scene: usize, owner: usize, at: [i32; 2]) {
    let pool = crate::world::particles::pool();
    if (TINK..HAZARD_DEATH).contains(&owner) {
        // One cooked emitter for a sprite's four turns.
        pool.spawn_directed(scene, owner & !3, at, (owner & 3) as i32 * (90 << 16));
    } else {
        pool.spawn_break_salted(scene, owner, at);
    }
}

#[cfg(not(test))]
pub fn spit_flash(scene: usize, at: [i32; 2], heading: i32) {
    use crate::world::particles::{pool, GULKA_MUZZLE};
    pool().spawn_directed(scene, GULKA_MUZZLE, at, heading);
}

#[cfg(not(test))]
pub fn gulka_splash(scene: usize, at: [i32; 2], angle: i32) {
    use crate::world::particles::{pool, GULKA_SPLASH};
    pool().spawn_directed(scene, GULKA_SPLASH, at, angle);
}

#[cfg(not(test))]
pub fn gulka_clouds(scene: usize, at: [i32; 2], angle: i32, tick: u8) {
    use crate::world::particles::{acid::*, pool};
    let counts = CLOUDS[tick as usize];
    if tick == 0 {
        pool().spawn_directed(scene, VAPOUR, at, angle);
        pool().spawn_directed(scene, VAPOUR_TAIL, at, angle);
    }
    for _ in 0..counts >> 4 {
        pool().spawn_directed(scene, SPORES, at, angle);
    }
    for _ in 0..counts & 15 {
        pool().spawn_directed(scene, BUBBLES, at, angle);
    }
}

#[cfg(not(test))]
pub fn spike_bits(scene: usize, at: [i32; 2], vx: i32, vy: i32) {
    // GetVelocityAsAngle, FloatMultiply(-1), RandomFloat(+/-45).
    let angle = -(psx_math::sincos::atan2_q12(vy, vx) as i32 * 5760);
    crate::world::particles::pool().spawn_directed(scene, SPIKE_BITS, at, angle);
}

/// HealthCocoon always releases the burst and cap. Only a nail starts
/// slashEffects. The spell's separate Fireball Hit art is not resident.
#[cfg(not(test))]
pub fn cocoon(scene: usize, at: [i32; 2], hero_x: i32, spell: Option<[i32; 2]>) {
    let from_x = spell.map_or(hero_x, |ball| ball[0]);
    raise(scene, COCOON, at);
    if spell.is_none() {
        raise(scene, COCOON_SLASH, at);
    }
    raise(scene, if at[0] >= from_x { COCOON_CAP_RIGHT } else { COCOON_CAP_LEFT }, at);
}
