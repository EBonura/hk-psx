//! The Knight's live parameters: everything PlayerData, the equipped charms
//! and the cheats can move, in one record the game composes once per change.
//!
//! The source keeps these as HeroController constants (`RUN_SPEED_CH`,
//! `DASH_COOLDOWN_CH`, `ATTACK_COOLDOWN_TIME_CH`, ...) and FSM variables
//! (`Spell Control`'s `Time Per MP Drain` and `MP Cost`, `Fireball Control`'s
//! damage and scale) that each reader picks between by testing
//! `equippedCharm_N` at the moment it runs. Picking at every read is what the
//! port cannot afford, so the game folds the same tests into this record when
//! the board, the shop or a cheat changes, and every reader takes its value
//! from here instead of the cooked no-charm constant.
use crate::{AttackParams, FireballParams, FocusParams, NailResponseParams, SoulReserve, VitalParams};

#[derive(Clone, Copy)]
pub struct HeroParams {
    pub vitals: VitalParams,
    pub attack: AttackParams,
    pub fireball: FireballParams,
    pub focus: FocusParams,
    pub nail_response: NailResponseParams,
    /// `HeroController::Move` on the ground: `RUN_SPEED`, or Sprintmaster's
    /// `RUN_SPEED_CH`/`RUN_SPEED_CH_COMBO`. In the air the source always runs at
    /// `RUN_SPEED`, which stays `Params::speed`.
    pub ground_speed: i32,
    /// `HeroController::HeroDash`: `DASH_COOLDOWN`, or Dashmaster's `DASH_COOLDOWN_CH`.
    pub dash_cooldown_ticks: u16,
    /// Fragile Greed worn and unbroken, which `HealthManager::Die` tests before it raises
    /// each drop count (the game holds the cooked share).
    pub greed: bool,
    /// Gathering Swarm worn, which `GeoControl.OnEnable` tests as each coin appears (the game's Geo pool reads it).
    pub swarm: bool,
    /// The reserve vessels: the shop's `MPReserveMax` and the charmed full-vessel charge.
    pub reserve: SoulReserve,
    /// `NailSlash::StartSlash`'s localScale multiplier, Q16: `ONE` bare,
    /// Longnail's or Mark of Pride's, or theirs together.
    pub slash_scale: i32,
    /// Fury of the Fallen's slash multiplier and the health it needs exactly,
    /// (numerator, denominator, health); a zero numerator is off.
    pub fury: (u16, u16, u16),
    /// Thorns of Agony's strike damage (PlayerData `nailDamage`); 0 is off.
    pub thorns: u16,
    /// Glowing Womb's `Hatchling Spawn` and hatchling numbers; `WombParams::OFF` without the charm.
    pub womb: crate::hatchling::WombParams,
    /// The nail slashes' `damages_enemy` `magnitudeMult` (Q16): `ONE` bare, Heavy Blow's with charm 15
    /// (`Charm Effects`' `Enemy Recoil Up`). `Recoil.RecoilByDirection` scales an enemy's recoil speed by it.
    pub nail_magnitude: i32,
}
impl HeroParams {
    /// A slash's damage at `health`: Fury of the Fallen's `RoundToInt(damage * multiplier)`
    /// (`HealthManager.TakeDamage`, ties to even) while health is exactly its own, else as it is.
    pub fn fury_damage(&self, damage: u16, health: u16) -> u16 {
        let (n, d, at) = self.fury;
        if n == 0 || health != at {
            return damage;
        }
        let (n, d) = (u32::from(n), u32::from(d).max(1));
        let x = u32::from(damage) * n;
        let (q, r) = (x / d, x % d);
        let up = 2 * r > d || (2 * r == d && q & 1 == 1);
        (q + u32::from(up)).min(u32::from(u16::MAX)) as u16
    }
    /// The movement record a grounded or airborne step runs with.
    pub fn movement(&self, base: crate::Params, grounded: bool) -> crate::Params {
        crate::Params {
            speed: if grounded { self.ground_speed } else { base.speed },
            dash_cooldown_ticks: self.dash_cooldown_ticks,
            ..base
        }
    }
}
