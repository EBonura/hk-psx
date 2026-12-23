//! The hot spring (`Spa Region`, Crossroads_30): what standing in the water does, one step a tick.
//!
//! `Spa Region` sends `START HEAL` after `Stay` (1.0 s) and `Heal Pause` (0.5 s), and `STOP HEAL` when
//! the Knight leaves. `Heal HP` then calls `AddHealth(1)` at once and every 0.7 s, and `Heal Soul`
//! `TryAddMPChargeSpa(2)` at once and every 0.05 s. Both keep polling when there is nothing to add, so
//! a hit taken in the water is healed too; their `Sound` flags drop the first time there is not, and
//! only the next `START HEAL` raises them.
use crate::{SoulReserve, VitalParams, Vitals};

const START: u8 = 90;
const HEALTH_TICKS: u8 = 42;
const SOUL_TICKS: u8 = 3;
const SOUL: u16 = 2;
/// The count wraps after one health period, which holds whole soul periods.
const _: () = assert!(HEALTH_TICKS % SOUL_TICKS == 0);

pub const SPLASH_IN: u8 = 1;
pub const SPLASH_OUT: u8 = 2;
pub const HEALING: u8 = 4;
/// A mask came back this tick (`Heal HP`'s burst).
pub const HEALED: u8 = 8;

#[derive(Clone, Copy, Default)]
pub struct HotSpring {
    /// Ticks in the water, 0 outside it.
    age: u8,
    /// `Sound`'s two flags: health, SOUL.
    sound: [bool; 2],
}

impl HotSpring {
    pub const NEW: Self = Self { age: 0, sound: [false; 2] };

    /// One tick with the Knight's box `inside` the water or not; the cues to show and play.
    pub fn step(&mut self, inside: bool, vitals: &mut Vitals, p: VitalParams, r: SoulReserve) -> u8 {
        if !inside {
            let out = if self.age != 0 { SPLASH_OUT } else { 0 };
            *self = Self::NEW;
            return out;
        }
        if self.age == 0 {
            self.age = 1;
            return SPLASH_IN;
        }
        self.age += 1;
        if self.age <= START {
            // `START HEAL`: the wrap below lands on START without passing here.
            self.sound = [self.age == START; 2];
            return 0;
        }
        let healing = self.age - START - 1;
        let mut cue = 0;
        if healing == 0 {
            if vitals.health < p.max_health {
                vitals.heal(p, 1);
                cue = HEALED;
            } else {
                self.sound[0] = false;
            }
        }
        if healing % SOUL_TICKS == 0 {
            let full = vitals.soul >= p.max_soul && vitals.reserve >= r.max;
            vitals.add_soul(p, r, SOUL);
            if full {
                self.sound[1] = false;
            }
        }
        if healing == HEALTH_TICKS - 1 {
            self.age = START;
        }
        if self.sound[0] || self.sound[1] { cue | HEALING } else { cue }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const P: VitalParams = VitalParams {
        max_health: 5,
        max_soul: 99,
        nail_damage: 5,
        soul_per_hit: 11,
        invulnerable_ticks: 78,
        hazard_invulnerable_ticks: 157,
        recoil_ticks: 12,
        freeze_ticks: 0,
        death_ticks: 60,
        recoil_speed: 15 << 16,
    };

    fn hurt(health: u16, soul: u16) -> Vitals {
        let mut v = Vitals::new(P);
        (v.health, v.soul) = (health, soul);
        v
    }

    #[test]
    fn healing_waits_ninety_ticks_then_adds_a_mask_every_forty_two() {
        let (mut spring, mut v) = (HotSpring::NEW, hurt(2, 0));
        assert_eq!(spring.step(true, &mut v, P, SoulReserve::NONE), SPLASH_IN);
        for tick in 1..=300u16 {
            let cue = spring.step(true, &mut v, P, SoulReserve::NONE);
            let healed = if tick < 90 { 0 } else { 1 + (tick - 90) / 42 };
            let steps = if tick < 90 { 0 } else { 1 + (tick - 90) / 3 };
            assert_eq!((v.health, v.soul), ((2 + healed).min(5), (steps * 2).min(99)), "tick {tick}");
            // Health is polled full at 216 and SOUL at 240: the sound stops there.
            let mask = if matches!(tick, 90 | 132 | 174) { HEALED } else { 0 };
            assert_eq!(cue, mask | if (90..240).contains(&tick) { HEALING } else { 0 }, "tick {tick}");
        }
    }

    #[test]
    fn a_hit_in_the_water_heals_silently_and_leaving_starts_over() {
        let (mut spring, mut v) = (HotSpring::NEW, hurt(5, 99));
        for _ in 0..200 {
            spring.step(true, &mut v, P, SoulReserve::NONE);
        }
        v.health = 4;
        let cues = (0..42).fold(0, |c, _| c | spring.step(true, &mut v, P, SoulReserve::NONE));
        assert_eq!((v.health, cues), (5, HEALED));
        assert_eq!(spring.step(false, &mut v, P, SoulReserve::NONE), SPLASH_OUT);
        assert_eq!(spring.step(false, &mut v, P, SoulReserve::NONE), 0);
        v.health = 1;
        for _ in 0..90 {
            spring.step(true, &mut v, P, SoulReserve::NONE);
        }
        assert_eq!(v.health, 1);
        assert_eq!(spring.step(true, &mut v, P, SoulReserve::NONE), HEALED | HEALING);
        assert_eq!(v.health, 2);
    }
}
