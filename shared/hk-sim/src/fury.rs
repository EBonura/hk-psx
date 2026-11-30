//! Fury of the Fallen's `Fury` FSM (the Knight's `Charm Effects`, resources.assets 4333): when the charm wakes and when it
//! sleeps again, for what it plays and shows. The slashes' damage is `HeroParams::fury_damage`, which reads the live health.
//!
//! `Idle` waits for `HERO DAMAGED`; `Check HP` then wakes it (`Activate`: `hero_fury_charm_burst`, the vignette's
//! `FadeGroupUp`) when `equippedCharm_6` is set and `health` is exactly 1 (Joni's Blessing with blue health cancels it, a
//! charm this port does not carry). Awake, `HERO DAMAGED` and `HERO HEALED` recheck the health and keep it only at 1
//! (`Stay Furied`, which plays nothing again); `HERO HEALED FULL` and `ALL CHARMS END` put it to sleep (`Deactivate`: the
//! vignette's `FadeGroupDown`). Its one-frame `Pause`/`HP Pause` waits are not kept.

/// What the charm did this tick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    /// `Activate`.
    Woke,
    /// `Deactivate`.
    Slept,
}

/// The FSM's state, and the vitals it last saw (a fall in either is `HERO DAMAGED`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Fury {
    awake: bool,
    health: u16,
    blue_health: u16,
}

impl Fury {
    pub const fn new() -> Self {
        Self { awake: false, health: 0, blue_health: 0 }
    }

    /// One tick. `at` is the health the charm needs (`HeroParams::fury`'s, 0 while the charm is not worn).
    pub fn tick(&mut self, at: u16, health: u16, blue_health: u16) -> Option<Change> {
        let damaged = health < self.health || blue_health < self.blue_health;
        self.health = health;
        self.blue_health = blue_health;
        if !self.awake {
            if damaged && at != 0 && health == at {
                self.awake = true;
                return Some(Change::Woke);
            }
            return None;
        }
        if at == 0 || health != at {
            self.awake = false;
            return Some(Change::Slept);
        }
        None
    }

    pub fn awake(&self) -> bool {
        self.awake
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_wakes_only_on_the_hit_that_leaves_one_mask_and_plays_once() {
        let mut f = Fury::new();
        assert_eq!(f.tick(1, 5, 0), None);
        assert_eq!(f.tick(1, 2, 0), None, "a hit that leaves two masks");
        assert_eq!(f.tick(1, 1, 0), Some(Change::Woke));
        assert_eq!(f.tick(1, 1, 0), None, "`Stay Furied` plays nothing");
        // A Lifeblood mask taken at one mask keeps it awake without a second burst.
        let mut f = Fury::new();
        f.tick(1, 1, 2);
        assert_eq!(f.tick(1, 1, 1), Some(Change::Woke));
        assert_eq!(f.tick(1, 1, 0), None);
    }

    #[test]
    fn it_sleeps_on_a_heal_a_death_or_the_charm_taken_off() {
        for (at, health) in [(1, 2), (1, 5), (1, 0), (0, 1)] {
            let mut f = Fury::new();
            f.tick(1, 2, 0);
            assert_eq!(f.tick(1, 1, 0), Some(Change::Woke));
            assert_eq!(f.tick(at, health, 0), Some(Change::Slept), "{at} {health}");
            assert!(!f.awake());
        }
    }

    #[test]
    fn without_the_charm_or_without_a_hit_it_never_wakes() {
        let mut f = Fury::new();
        assert_eq!(f.tick(0, 2, 0), None);
        assert_eq!(f.tick(0, 1, 0), None);
        // A Knight who starts a scene on one mask has taken no hit: `Idle` waits for `HERO DAMAGED`.
        let mut f = Fury::new();
        f.health = 1;
        assert_eq!(f.tick(1, 1, 0), None);
    }
}
