//! Thorns of Agony's `Thorn Counter`: `HeroController.Update` sends `THORN COUNTER` when a hit's damage recoil ends,
//! and the vines strike `STRIKE_TICKS` later. A hazard respawn and a death end no recoil, so they send none. A strike
//! still due when the Knight dies, respawns from a hazard, takes a gate or the session resets is dropped (`reset`), so it
//! never lands in the next scene or life.
use crate::Vitals;

/// From the recoil's end to the strike: `Counter Start`'s 0.06 s wait, then the six-frame `Thorn Attack` clip at 20 fps.
pub const STRIKE_TICKS: u8 = 22;

/// The Knight's recoil at the last simulated tick, and the ticks before a due strike.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counter {
    recoil: u16,
    wait: u8,
}

impl Counter {
    pub const fn new() -> Self {
        Self { recoil: 0, wait: 0 }
    }
    /// One simulated tick of the Knight in control. Returns the strike's damage on the tick it lands, else 0; `damage` is
    /// the composed `HeroParams::thorns` (0 without the charm).
    pub fn tick(&mut self, vitals: &Vitals, damage: u16) -> u16 {
        if vitals.dead || vitals.hazard_pending {
            self.reset();
            return 0;
        }
        let ended = self.recoil == 1 && vitals.recoil_ticks == 0;
        self.recoil = vitals.recoil_ticks;
        if ended && damage != 0 {
            self.wait = STRIKE_TICKS;
            return 0;
        }
        if self.wait == 0 {
            return 0;
        }
        self.wait -= 1;
        if self.wait == 0 {
            damage
        } else {
            0
        }
    }
    /// Drop a strike still due and the recoil it was counting from.
    pub fn reset(&mut self) {
        *self = Self::new();
    }
    pub fn pending(&self) -> bool {
        self.wait != 0
    }
}

/// The cardinal (`DirectionUtils.GetCardinalDirection`: 0 right, 1 up, 2 left, 3 down) of the `Thorn Hit` wedge that
/// reaches a target `dx`, `dy` (world, y up) from the strike's centre: `Hit R`, `Hit U`, `Hit L` and `Hit D` carry
/// `direction` 0, 90, 180 and 270 and each covers its quarter around the Knight. A diagonal goes to the side wedge.
pub fn cardinal(dx: i32, dy: i32) -> u8 {
    if dx.unsigned_abs() >= dy.unsigned_abs() {
        if dx >= 0 {
            0
        } else {
            2
        }
    } else if dy > 0 {
        1
    } else {
        3
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Hurt, VitalParams};
    const P: VitalParams = VitalParams {
        max_health: 5,
        max_soul: 99,
        nail_damage: 5,
        soul_per_hit: 11,
        invulnerable_ticks: 79,
        hazard_invulnerable_ticks: 40,
        recoil_ticks: 12,
        freeze_ticks: 19,
        death_ticks: 171,
        recoil_speed: 15 * 65536,
    };
    /// Ticks the counter until the recoil of a hit has ended; returns the counter, the vitals, and the damage seen.
    fn through_recoil(c: &mut Counter, v: &mut Vitals) -> u16 {
        assert_eq!(v.hurt(P, 1, 1, false), Hurt::Recoiling);
        let mut seen = 0;
        while v.freeze_ticks != 0 || v.recoil_ticks != 0 {
            seen += c.tick(v, 5);
            v.tick();
        }
        seen + c.tick(v, 5)
    }
    #[test]
    fn the_vines_strike_once_strike_ticks_after_the_recoil_ends() {
        let (mut c, mut v) = (Counter::new(), Vitals::new(P));
        assert_eq!(through_recoil(&mut c, &mut v), 0);
        assert!(c.pending());
        let mut strikes = [0u16; STRIKE_TICKS as usize + 10];
        for s in strikes.iter_mut() {
            *s = c.tick(&v, 5);
        }
        assert_eq!(strikes.iter().filter(|&&d| d != 0).count(), 1);
        assert_eq!(strikes[STRIKE_TICKS as usize - 1], 5);
        assert!(!c.pending());
    }
    #[test]
    fn each_quarter_is_its_wedges_direction() {
        assert_eq!([cardinal(5, 1), cardinal(-1, 5), cardinal(-5, -1), cardinal(1, -5)], [0, 1, 2, 3]);
        assert_eq!([cardinal(3, 3), cardinal(-3, 3), cardinal(0, 0)], [0, 2, 0]);
    }
    #[test]
    fn without_the_charm_nothing_is_owed() {
        let (mut c, mut v) = (Counter::new(), Vitals::new(P));
        assert_eq!(v.hurt(P, 1, 1, false), Hurt::Recoiling);
        for _ in 0..200 {
            assert_eq!(c.tick(&v, 0), 0);
            v.tick();
        }
        assert!(!c.pending());
    }
    #[test]
    fn a_reset_drops_the_strike_a_gate_or_a_session_reset_would_carry() {
        let (mut c, mut v) = (Counter::new(), Vitals::new(P));
        through_recoil(&mut c, &mut v);
        assert!(c.pending());
        c.reset();
        for _ in 0..100 {
            assert_eq!(c.tick(&v, 5), 0);
        }
    }
    #[test]
    fn a_hazard_respawn_and_a_death_strike_nothing() {
        // A hazard while the strike is due drops it, and the respawn that follows owes none.
        let (mut c, mut v) = (Counter::new(), Vitals::new(P));
        through_recoil(&mut c, &mut v);
        assert_eq!(v.hurt(P, 1, 1, true), Hurt::Hazard);
        assert_eq!(c.tick(&v, 5), 0);
        assert!(!c.pending());
        v.finish_hazard_respawn(P);
        for _ in 0..100 {
            assert_eq!(c.tick(&v, 5), 0);
            v.tick();
        }
        // A hazard hit ends no recoil: from the last tick of a recoil straight into spikes.
        let (mut c, mut v) = (Counter::new(), Vitals::new(P));
        assert_eq!(v.hurt(P, 1, 1, false), Hurt::Recoiling);
        while v.freeze_ticks != 0 || v.recoil_ticks > 1 {
            c.tick(&v, 5);
            v.tick();
        }
        c.tick(&v, 5);
        v.invulnerable_ticks = 0;
        assert_eq!(v.hurt(P, 1, 1, true), Hurt::Hazard);
        assert_eq!(c.tick(&v, 5), 0);
        v.finish_hazard_respawn(P);
        for _ in 0..100 {
            assert_eq!(c.tick(&v, 5), 0);
            v.tick();
        }
        // The killing blow ends no recoil either.
        let (mut c, mut v) = (Counter::new(), Vitals::new(P));
        through_recoil(&mut c, &mut v);
        v.invulnerable_ticks = 0;
        assert_eq!(v.hurt(P, 5, 1, false), Hurt::Died);
        for _ in 0..100 {
            assert_eq!(c.tick(&v, 5), 0);
            v.tick();
        }
    }
}
