//! The first part's enemies' own particle systems (children of their prefabs), as `hit_fx::Grains`. Each names its child,
//! the levels it was read from and the source's count where the one here is smaller: the source's bursts run to
//! hundreds of leaves a tenth of a second, of which the pool holds `MAX_MOTES`.
//!
//! The places are the child's own under the object, sixteenths of a unit, in the art's frame: a family whose art faces
//! left is thrown with its facing negated, as its transform's x scale is.
use crate::hit_fx::{Grains, MoteKind::{Blade, Cloud, Dust, Rock}};

const UP: (i16, i16) = (90, 90);
const LEAF: (u8, u8) = (5, 6);

/// `Zombie Runner`'s and `Zombie Barger`'s (and Hornhead's) `Charge Dust` (level37, level40), on through `Lunge`.
pub(super) const RUNNER_DUST: Grains =
    Grains { kind: Dust, count: 20, life: (24, 48), speed: (0, 0), size: (6, 29), angle: UP, at: (6, -21), half: 3, fall: 4, drag: 0 };
pub(super) const BARGER_DUST: Grains = Grains { count: 60, at: (9, -21), fall: 6, ..RUNNER_DUST };
/// `Mossman_Runner`'s `Pt Roll` (level128), 160 a second for 0.3 s of its `Lunge`.
pub(super) const MOSSMAN_ROLL: Grains =
    Grains { kind: Blade, count: 120, life: (42, 48), speed: (1, 7), size: LEAF, angle: (0, 180), at: (0, -20), half: 4, fall: -4, drag: 13 };
pub(super) const MOSSMAN_ROLL_TICKS: u32 = 18;
/// `Zombie Leaper`'s `Land Dust` (level57): a disc seen almost edge on.
pub(super) const LEAPER_LAND: Grains =
    Grains { kind: Dust, count: 20, life: (30, 30), speed: (1, 3), size: (10, 24), angle: (0, 180), at: (0, -22), half: 12, fall: 8, drag: 4 };
/// `Zombie Guard`'s `Stomp Dust` (of 90), `Burst Rocks Stomp` (of 40), `Dust Hit Marker` (of 90), `Burst Rocks Club` (of 30)
/// and `Run Dust` (level58).
pub(super) const GUARD_STOMP_DUST: Grains =
    Grains { kind: Dust, count: 28, life: (42, 42), speed: (5, 40), size: (10, 24), angle: UP, at: (0, -63), half: 35, fall: 0, drag: 20 };
pub(super) const GUARD_STOMP_ROCKS: Grains =
    Grains { kind: Rock, count: 24, life: (45, 72), speed: (5, 40), size: (5, 14), angle: (65, 115), at: (0, -58), half: 31, fall: -78, drag: 0 };
pub(super) const GUARD_CLUB_DUST: Grains = Grains { at: (75, -63), half: 22, speed: (5, 50), ..GUARD_STOMP_DUST };
pub(super) const GUARD_CLUB_ROCKS: Grains =
    Grains { count: 20, life: (45, 60), speed: (20, 40), size: (8, 12), angle: (57, 83), at: (71, -54), half: 19, ..GUARD_STOMP_ROCKS };
pub(super) const GUARD_RUN: Grains =
    Grains { kind: Dust, count: 60, life: (24, 48), speed: (0, 2), size: (6, 32), angle: UP, at: (-26, -60), half: 16, fall: 10, drag: 0 };
/// `Zombie Shield`'s `Dust Kick` (level54), behind each lunge.
pub(super) const SHIELD_KICK: Grains =
    Grains { kind: Dust, count: 20, life: (24, 24), speed: (2, 8), size: (8, 16), angle: (-8, 8), at: (-2, -20), half: 5, fall: 20, drag: 4 };
/// `Blocker`'s `Pt Close` (level50, of 40).
pub(super) const BLOCKER_CLOSE: Grains =
    Grains { kind: Cloud, count: 24, life: (36, 45), speed: (0, 3), size: (20, 36), angle: (0, 180), at: (6, -31), half: 26, fall: 3, drag: 0 };
/// `Roller`'s `Roll Dust` (level76, of 42 a second).
pub(super) const ROLL_DUST: Grains =
    Grains { kind: Cloud, count: 30, life: (60, 60), speed: (0, 1), size: (20, 36), angle: (0, 360), at: (0, -9), half: 4, fall: 2, drag: 0 };
/// `Moss Walker`'s `Shake Grass` at its `Shake` rate and `Hide Grass` (level128).
pub(super) const WALKER_SHAKE: Grains =
    Grains { kind: Blade, count: 35, life: (48, 60), speed: (2, 15), size: LEAF, angle: UP, at: (-1, -14), half: 22, fall: -3, drag: 13 };
pub(super) const WALKER_HIDE: Grains = Grains { count: 25, life: (48, 90), half: 17, ..WALKER_SHAKE };
/// `Plant Trap`'s `Ready Grass` (level128).
pub(super) const TRAP_READY: Grains =
    Grains { kind: Blade, count: 30, life: (78, 78), speed: (5, 40), size: LEAF, angle: UP, at: (0, -41), half: 44, fall: -5, drag: 13 };
/// `Plant Turret`'s `Burst Grass` (level140, of 40).
pub(super) const TURRET_BURST: Grains =
    Grains { kind: Blade, count: 32, life: (60, 72), speed: (1, 20), size: LEAF, angle: (42, 138), at: (0, 0), half: 12, fall: -6, drag: 20 };
/// `Grass Hopper`'s `Grass Trail` (level151), on from `Jump` to `Idle`.
pub(super) const HOPPER_TRAIL: Grains =
    Grains { kind: Blade, count: 30, life: (72, 90), speed: (0, 8), size: (6, 6), angle: (0, 360), at: (0, 3), half: 7, fall: -4, drag: 42 };
/// `Moss Charger`'s `Grass Burst` (of 300), `Grass Explode 1` (of 500), `Grass Submerge` (of 141 a second), `Charge Grass`
/// (of 200 a second), `Grass Dig` and `Range Grass` (level139).
pub(super) const CHARGER_BURST: Grains =
    Grains { kind: Blade, count: 48, life: (72, 90), speed: (0, 40), size: LEAF, angle: (12, 168), at: (0, -38), half: 14, fall: -5, drag: 13 };
pub(super) const CHARGER_EXPLODE: Grains =
    Grains { count: 60, speed: (0, 100), size: (6, 8), angle: (0, 180), at: (-1, -27), fall: -10, drag: 42, ..CHARGER_BURST };
pub(super) const CHARGER_SUBMERGE: Grains =
    Grains { count: 100, life: (60, 60), speed: (1, 4), angle: (60, 120), at: (0, -28), half: 35, fall: -8, drag: 0, ..CHARGER_BURST };
pub(super) const CHARGER_CHARGE: Grains =
    Grains { count: 36, life: (78, 78), speed: (4, 12), angle: UP, at: (-19, -28), half: 21, fall: -12, drag: 0, ..CHARGER_BURST };
pub(super) const CHARGER_DIG: Grains =
    Grains { count: 50, life: (30, 30), speed: (1, 6), angle: (62, 118), at: (0, -8), half: 8, fall: -9, drag: 0, ..CHARGER_BURST };
pub(super) const CHARGER_RANGE: Grains =
    Grains { count: 8, life: (78, 78), speed: (2, 4), angle: UP, at: (0, -32), half: 187, fall: -5, drag: 58, ..CHARGER_BURST };
/// `Moss Knight`'s `Shake Grass`, `Green Grass A` and `B` (of 100), `Move Grass 1` and `2`, its four `Idle Grass` and `Shot
/// Burst` (level149).
pub(super) const KNIGHT_SHAKE: Grains =
    Grains { kind: Blade, count: 40, life: (78, 96), speed: (5, 35), size: (6, 7), angle: UP, at: (0, -33), half: 30, fall: -6, drag: 20 };
pub(super) const KNIGHT_WAKE: Grains = Grains { count: 56, speed: (10, 65), at: (0, -38), drag: 34, ..KNIGHT_SHAKE };
pub(super) const KNIGHT_MOVE: Grains = Grains { count: 46, speed: (0, 0), at: (0, -9), half: 21, fall: -9, drag: 42, ..KNIGHT_SHAKE };
pub(super) const KNIGHT_IDLE: Grains = Grains { count: 9, speed: (0, 0), at: (0, -9), half: 18, ..KNIGHT_SHAKE };
pub(super) const KNIGHT_SHOT: Grains =
    Grains { kind: Dust, count: 16, life: (12, 30), speed: (2, 3), size: (3, 8), angle: (0, 360), at: (-31, 16), half: 4, fall: -4, drag: 20 };
/// The Massive Moss Charger's `Grass Shake`, `Grass Roar` (of 100 a second), `Grass Burst` (of 150), `Grass Submerge` (of 400 a
/// second), `Charge Grass` (of 200 a second), `Range Grass` (of 60 a second over 17.8 units each side), level156, and its
/// corpse's `Grass Explode` and each Nibbler's `Grass Explode 1` (of 500), sharedassets156.
pub(super) const MEGA_SHAKE: Grains =
    Grains { kind: Blade, count: 40, life: (72, 90), speed: (5, 10), size: (5, 8), angle: (0, 180), at: (4, -49), half: 58, fall: -15, drag: 6 };
pub(super) const MEGA_ROAR: Grains =
    Grains { count: 44, speed: (0, 50), size: LEAF, angle: (0, 360), at: (4, -36), half: 60, fall: -24, drag: 13, ..MEGA_SHAKE };
pub(super) const MEGA_BURST: Grains =
    Grains { count: 52, life: (60, 60), speed: (5, 25), size: LEAF, angle: (31, 149), at: (0, -58), half: 56, fall: -29, drag: 6, ..MEGA_SHAKE };
pub(super) const MEGA_SUBMERGE: Grains = Grains { count: 64, speed: (10, 25), ..MEGA_BURST };
pub(super) const MEGA_CHARGE: Grains =
    Grains { count: 36, life: (78, 78), speed: (4, 12), size: LEAF, angle: UP, at: (-19, -63), half: 21, fall: -12, drag: 0, ..MEGA_SHAKE };
pub(super) const MEGA_RANGE: Grains =
    Grains { count: 30, life: (78, 78), speed: (2, 4), size: LEAF, angle: UP, at: (3, -57), half: 255, fall: -5, drag: 58, ..MEGA_SHAKE };
pub(super) const MEGA_EXPLODE: Grains =
    Grains { count: 60, life: (72, 150), speed: (0, 200), size: (6, 8), angle: (0, 180), at: (-2, -52), half: 14, fall: -10, drag: 42, ..MEGA_SHAKE };
pub(super) const NIBBLER_EXPLODE: Grains = Grains { count: 20, ..CHARGER_EXPLODE };
