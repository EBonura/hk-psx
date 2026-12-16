//! What the bosses throw up where they jump, land, slam and roar: the prefabs their FSMs spawn, shared between them.
//! `Slam Effect`, `Stun Effect` and the corpses' own are cooked art (`crate::fx`); the dust and rocks are `Grains`.
use super::{Actor, ONE};
use crate::fx;
use crate::hit_fx::{self, Grains, MoteKind::{Dust, Rock}};

/// `Dust Land Large` (sharedassets34:163, and `R`, sharedassets48:65): 200 a second for 0.2 s off the edge of a disc 2.9
/// units across its radius, seen edge on.
const LAND: Grains =
    Grains { kind: Dust, count: 40, life: (30, 30), speed: (4, 10), size: (24, 43), angle: (0, 180), at: (0, 0), half: 46, fall: 20, drag: 8 };
/// `Jump Dust` (sharedassets34:245, of 60).
const JUMP: Grains =
    Grains { kind: Dust, count: 44, life: (24, 24), speed: (5, 30), size: (8, 48), angle: (90, 90), at: (0, 0), half: 20, fall: 10, drag: 8 };
/// `Dust Impact Med` (sharedassets32:277).
const IMPACT: Grains =
    Grains { kind: Dust, count: 35, life: (36, 36), speed: (1, 7), size: (8, 32), angle: (0, 360), at: (0, -16), half: 21, fall: 10, drag: 8 };
/// `Dust Hit Plume R` (sharedassets48:66, of 90).
const PLUME: Grains =
    Grains { kind: Dust, count: 44, life: (30, 30), speed: (0, 20), size: (10, 24), angle: (90, 90), at: (0, 0), half: 28, fall: 0, drag: 8 };
/// `Particle Rock Small Transient`, as the Gruz Mother's hits and the False Knight's `Floor Break` fling it, and the
/// Mawlek's `Wake Land`'s small and large.
const ROCKS: Grains =
    Grains { kind: Rock, count: 11, life: (45, 72), speed: (10, 20), size: (5, 10), angle: (60, 120), at: (0, -14), half: 8, fall: -60, drag: 0 };
const FLOOR_ROCKS: Grains = Grains { count: 32, speed: (25, 45), angle: (80, 100), at: (0, 0), half: 0, ..ROCKS };
const WAKE_ROCKS: Grains = Grains { count: 40, speed: (15, 30), size: (5, 14), angle: (30, 150), at: (0, 0), half: 0, ..ROCKS };

/// Q16 of tenths of a unit.
const fn tenths(v: i32) -> i32 {
    v * ONE / 10
}

/// The Gruz Mother against the floor (0), the right wall (1), the roof (2) or the left wall (3): `Slam Down`, `Slam Up` and
/// the four `Charge Recover`.
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
pub(super) fn gruz(actor: &Actor, turn: usize) {
    let at = [actor.x, actor.y];
    fx::raise(actor.scene, fx::SLAM | turn, [at[0], at[1] + tenths(if turn == 0 { -7 } else { 0 })]);
    hit_fx::throw(&IMPACT, at, 1, turn as i32);
    hit_fx::throw(&ROCKS, at, 1, turn as i32);
}

/// A module may not hold a jump table (host/code_modules.py rule 2), and LLVM turns a chain of comparisons on one enum
/// into one: the bosses below test bits of the effect's number instead.
const fn bit(n: u32) -> u32 {
    1 << (n & 31)
}

/// Brooding Mawlek's `Wake Jump`, `Jump`, `Land` and `Wake Land`.
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
pub(super) fn mawlek(actor: &Actor, effect: hk_sim::mawlek::Effect) {
    use hk_sim::mawlek::Effect;
    let below = |v: i32| [actor.x, actor.y - tenths(v)];
    let e = bit(effect as u32);
    if e & bit(Effect::WakeJump as u32) != 0 {
        hit_fx::throw(&JUMP, below(12), 1, 0);
    }
    if e & bit(Effect::Jump as u32) != 0 {
        hit_fx::throw(&LAND, below(6), 1, 0);
    }
    if e & (bit(Effect::Land as u32) | bit(Effect::WakeLand as u32)) != 0 {
        fx::raise(actor.scene, fx::SLAM, below(6));
    }
    if e & bit(Effect::WakeLand as u32) != 0 {
        hit_fx::throw(&LAND, below(16), 1, 0);
        hit_fx::throw(&WAKE_ROCKS, below(5), 1, 0);
    }
}

/// The False Knight's, `ahead` the way his armour faces. His prefab is drawn at 1.3: the mace's `Slam Effect` is 5.6 to
/// 6.5 units ahead and 3.8 below.
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
pub(super) fn false_knight(actor: &Actor, effect: hk_sim::false_knight::Effect, ahead: i32) {
    use hk_sim::false_knight::Effect;
    const LANDS: u32 = bit(Effect::JumpShake as u32)
        | bit(Effect::Jump as u32)
        | bit(Effect::RageJump as u32)
        | bit(Effect::Roll as u32)
        | bit(Effect::DeathLand as u32)
        | bit(Effect::EntranceLanding as u32);
    const SLAMS: u32 = bit(Effect::Slam as u32) | bit(Effect::RageSlam as u32);
    let below = |x: i32, v: i32| [actor.x + ahead * tenths(x), actor.y - tenths(v)];
    let e = bit(effect as u32);
    if e & LANDS != 0 {
        hit_fx::throw(&LAND, below(0, 54), ahead, 0);
    }
    if e & SLAMS != 0 {
        fx::raise(actor.scene, fx::SLAM, below(60, 38));
        hit_fx::throw(&PLUME, below(60, 53), ahead, 0);
    }
    if e & bit(Effect::FloorBreak as u32) != 0 {
        fx::raise(actor.scene, fx::SLAM, below(0, 40));
        hit_fx::throw(&FLOOR_ROCKS, below(0, 50), ahead, 0);
    }
    if e & bit(Effect::StunStart as u32) != 0 {
        fx::raise(actor.scene, fx::STUN, below(0, 0));
    }
    if e & bit(Effect::DeathStart as u32) != 0 {
        hit_fx::gush(below(0, 40), hit_fx::Gush::ArmourDeath);
    }
}
