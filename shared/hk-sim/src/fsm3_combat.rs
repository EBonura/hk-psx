//! HKFSM03 family 12: the actor's HealthManager. The tier keeps no health of its own: an action writes a request
//! (`Env::health`, `Env::hp`) the actor's adapter applies to its health after the pass.
use crate::fsm3::{Ctx, HEALTH_DIE, HEALTH_DEATH_RESET, HEALTH_DEATH_RESET_ON, HEALTH_HP, HEALTH_IS_DEAD, HEALTH_IS_DEAD_ON, RECOIL_FREEZE, RECOIL_FREEZE_ON, R_CONT, R_FIN};
use hk_format::fsm3::{ops::combat, ENT_SELF};

#[inline(never)]
pub fn entry(c: &mut Ctx<'_, '_>, op: u8) -> u16 {
    // Each writes the HealthManager of its target (the owner, or a named object: on this tier only the actor has one) and
    // always finishes.
    if c.target() != ENT_SELF {
        let writes = op == combat::SET_HP
            || op == combat::SET_HEALTH_MANAGER_RESET
            || op == combat::SET_IS_DEAD
            || op == combat::SET_RECOIL_FREEZE
            || op == combat::INSTA_DEATH
            || op == combat::SET_GEO_DROP
            || op == combat::SET_RECOIL_SPEED;
        return if writes || op == combat::SET_INVINCIBLE {
            R_FIN
        } else {
            R_CONT
        };
    }
    let b = c.skip();
    if op == combat::SET_DAMAGE_HERO_AMOUNT {
        // SetDamageHeroAmount [target, damageDealt]: the actor's `DamageHero.damageDealt` (a request, `Env::damage_hero`). It
        // finishes only when it wrote (OnEnter, IL): a None amount leaves the state waiting, as in the original. The tier takes
        // the actor to carry a DamageHero (the Hatcher Baby, its one user so far, does).
        if c.is_none(b) {
            return R_CONT;
        }
        let v = c.int(b).clamp(0, 127) as i8;
        c.env().damage_hero = v;
        R_FIN
    } else if op == combat::SET_HP {
        // SetHP [target, hp]: `HealthManager.hp`, unless hp is None.
        if !c.is_none(b) {
            let hp = c.int(b);
            let e = c.env();
            e.hp = hp;
            e.health |= HEALTH_HP;
        }
        R_FIN
    } else if op == combat::SET_HEALTH_MANAGER_RESET {
        // SetHealthManagerReset [target, reset]: `HealthManager.deathReset`.
        let on = c.bit(b);
        let e = c.env();
        e.health = (e.health | HEALTH_DEATH_RESET) & !HEALTH_DEATH_RESET_ON | if on { HEALTH_DEATH_RESET_ON } else { 0 };
        R_FIN
    } else if op == combat::SET_INVINCIBLE {
        // SetInvincible [target, Invincible, InvincibleFromDirection]: `HealthManager.IsInvincible` unless None. The
        // direction is not kept on this tier (the Plant Turret writes 0, no direction).
        if !c.is_none(b) {
            let on = c.bit(b);
            let e = c.env();
            e.health = (e.health | crate::fsm3::HEALTH_INVINCIBLE) & !crate::fsm3::HEALTH_INVINCIBLE_ON
                | if on { crate::fsm3::HEALTH_INVINCIBLE_ON } else { 0 };
        }
        R_FIN
    } else if op == combat::SET_IS_DEAD {
        // SetIsDead [target, setValue]: `HealthManager.SetIsDead`, which sets `isDead`.
        let on = c.bit(b);
        let e = c.env();
        e.health = (e.health | HEALTH_IS_DEAD) & !HEALTH_IS_DEAD_ON | if on { HEALTH_IS_DEAD_ON } else { 0 };
        R_FIN
    } else if op == combat::INSTA_DEATH {
        // InstaDeath [target, direction]: `HealthManager.Die(Mathf.Sign(direction), Generic, false)` unless the target is
        // already dead (the adapter's to test: it holds `isDead`). A request; it always finishes.
        let sign = if c.fixed(b) < 0 { -1 } else { 1 };
        let e = c.env();
        e.die_dir = sign;
        e.health |= HEALTH_DIE;
        R_FIN
    } else if op == combat::SET_GEO_DROP {
        // SetGeoDrop [target, smallGeo, mediumGeo, largeGeo]: `HealthManager.SetGeoSmall`, `SetGeoMedium` and `SetGeoLarge`
        // for each count that is not None. It always finishes.
        for k in 0..3u8 {
            if !c.is_none(b + k) {
                let v = c.int(b + k).clamp(0, i16::MAX as i32) as i16;
                c.env().geo[k as usize] = v;
            }
        }
        R_FIN
    } else if op == combat::SET_RECOIL_SPEED {
        // SetRecoilSpeed [target, newRecoilSpeed]: `Recoil.SetRecoilSpeed` (OnEnter, IL).
        let s = c.fixed(b);
        let e = c.env();
        e.recoil |= crate::fsm3::RECOIL_SPEED;
        e.recoil_speed = s;
        R_FIN
    } else if op == combat::SET_RECOIL_FREEZE {
        // SetRecoilFreeze [target, freeze]: the target's `Recoil.freezeInPlace`.
        let on = c.bit(b);
        let e = c.env();
        e.recoil = RECOIL_FREEZE | if on { RECOIL_FREEZE_ON } else { 0 };
        R_FIN
    } else {
        R_CONT
    }
}
