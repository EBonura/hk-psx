//! What the Massive Moss Charger's corpse lets out: apart from the boss's controller, whose room has no space for both in
//! one code module (host/code_modules.py `mega_moss_corpse`).
use crate::mega_moss_charger::{mirrored, Clip};
use crate::ONE;

/// One of the four `Moss Charger Nibbler`s the corpse lets out (sharedassets156 `Nibblers`): a small Moss Charger's
/// `Mossy Control` from its `Burst` on, thrown up, then away from the Knight and into the ground for good. It has no
/// HealthManager and no DamageHero: nothing hits it and it hits nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Nibbler {
    pub at: [i32; 2],
    pub velocity: [i32; 2],
    timer: u8,
    phase: Bite,
    clip_ticks: u8,
    dir: i8,
    grounded: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bite {
    Gone,
    Air,
    GetUp,
    Run,
    DigStart,
    Dig,
}
/// The four, where they stand in the corpse.
pub const NIBBLERS: [[i32; 2]; 4] = [[-100_270, -29_491], [-47_186, 43_254], [171_704, 43_254], [93_716, -24_904]];
impl Nibbler {
    pub const GONE: Self =
        Self { at: [0; 2], velocity: [0; 2], timer: 0, phase: Bite::Gone, clip_ticks: 0, dir: 1, grounded: false };
    /// `Start`: 28 to 38 units a second at 60 to 120 degrees, by a random turn (Q12) and speed.
    pub fn throw(at: [i32; 2], rng: &mut u32) -> Self {
        let mut roll = |span: u32| {
            *rng = psx_fx::NrLcg::step(*rng);
            ((*rng >> 16) * span) >> 16
        };
        let turn = (683 + roll(683)) as u16;
        let speed = (28 << 8) as i32 + roll(10 << 8) as i32;
        let part = |q12: i32| (speed * q12) >> 4;
        Self {
            at,
            velocity: [part(crate::fixed::cos_q12(turn)), part(crate::fixed::sin_q12(turn))],
            phase: Bite::Air,
            ..Self::GONE
        }
    }
    #[inline(always)]
    pub fn phase(&self) -> Bite {
        self.phase
    }
    #[inline(always)]
    pub fn dir(&self) -> i32 {
        self.dir as i32
    }
    #[inline(always)]
    pub fn clip(&self) -> (Clip, u32) {
        let clip = match self.phase {
            Bite::Gone | Bite::Air => Clip::Stun,
            Bite::GetUp => Clip::GetUp,
            Bite::Run => Clip::TurnRun,
            Bite::DigStart | Bite::Dig => Clip::Escape,
        };
        (clip, self.clip_ticks as u32)
    }
    /// Its body: none once it digs (`SetCollider` off, gravity 0).
    pub fn body(&self) -> Option<[i32; 4]> {
        (self.phase != Bite::Gone && !self.digging()).then(|| mirrored(crate::moss_charger::STUN, self.dir as i32))
    }
    pub fn digging(&self) -> bool {
        self.phase == Bite::DigStart || self.phase == Bite::Dig
    }
    fn enter(&mut self, phase: Bite, ticks: u16) {
        self.phase = phase;
        self.timer = ticks as u8;
        self.clip_ticks = 0;
    }
    /// One tick: `wall` 2 units ahead, `ground` 3 ahead of it, `fixed` a tick with a physics step in it. True when
    /// `Dig` starts.
    pub fn tick(&mut self, hero_x: i32, wall: bool, ground: bool, fixed: bool) -> bool {
        use crate::moss_charger as mc;
        self.clip_ticks = self.clip_ticks.saturating_add(1);
        self.timer = self.timer.saturating_sub(1);
        if self.phase == Bite::Air {
            if self.grounded {
                self.velocity[0] = 0;
                self.enter(Bite::GetUp, mc::GET_UP_TICKS);
            }
        } else if self.phase == Bite::GetUp || self.phase == Bite::Run {
            // `Direction`, and `Run`'s own check every frame: away from the Knight, who turns it by crossing.
            let away = if hero_x <= self.at[0] { 1 } else { -1 };
            if self.phase == Bite::GetUp {
                if self.timer == 0 {
                    self.dir = away;
                    self.enter(Bite::Run, mc::RUN_TICKS);
                }
            } else if self.dir != away {
                self.dir = away;
                self.enter(Bite::Run, mc::RUN_TICKS);
            } else if wall || !ground || self.timer == 0 {
                // `On Ground?` waits for the floor.
                self.timer = 1;
                if self.grounded {
                    self.enter(Bite::DigStart, mc::ESCAPE_TRIGGER_TICKS);
                    self.velocity[1] = 0;
                }
            } else if fixed {
                self.velocity[0] =
                    (self.velocity[0] + self.dir as i32 * mc::RUN_ACCELERATION).clamp(-mc::RUN_MAX, mc::RUN_MAX);
            }
        } else if self.phase == Bite::DigStart {
            if fixed {
                let v = self.velocity[0];
                self.velocity[0] = if v > 0 { (v - mc::DIG_DECELERATION).max(0) } else { (v + mc::DIG_DECELERATION).min(0) };
            }
            if self.timer == 0 {
                self.phase = Bite::Dig;
                self.timer = (mc::ESCAPE_TICKS - mc::ESCAPE_TRIGGER_TICKS) as u8;
                self.velocity[0] = 0;
                return true;
            }
        } else if self.phase == Bite::Dig && self.timer == 0 {
            self.phase = Bite::Gone;
        }
        false
    }
    /// The body's step: where it came to, its vertical speed, whether a wall stopped it and whether it stands.
    /// `ObjectBounce` gives half the speed of a contact back; one no faster than the 1.5 units a second gravity adds in
    /// a tick is only the floor it stands on.
    pub fn moved(&mut self, at: [i32; 2], vy: i32, wall: bool, grounded: bool) {
        let before = self.velocity[1];
        self.at = at;
        self.grounded = grounded;
        self.velocity[1] = vy;
        if wall {
            self.velocity[0] = if self.velocity[0].abs() > ONE { -self.velocity[0] / 2 } else { 0 };
        }
        if (grounded || vy == 0) && before.abs() > ONE + ONE / 2 {
            self.velocity[1] = -before / 2;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A flat floor at y 0 under the STUN box, no walls.
    fn step(n: &mut Nibbler) {
        let Some(b) = n.body() else {
            n.moved([n.at[0] + n.velocity[0] / 60, n.at[1]], n.velocity[1], false, true);
            return;
        };
        let vy = n.velocity[1] - 90 * ONE / 60;
        let y = n.at[1] + vy / 60;
        let floor = y + b[1] <= 0;
        n.moved([n.at[0] + n.velocity[0] / 60, if floor { -b[1] } else { y }], if floor { 0 } else { vy }, false, floor);
    }
    #[test]
    fn a_nibbler_is_thrown_up_runs_from_the_knight_and_digs_in() {
        let mut rng = 7;
        for (k, hero) in [(0, -20 * ONE), (1, 20 * ONE), (2, -20 * ONE), (3, 20 * ONE)] {
            let mut n = Nibbler::throw([0, 2 * ONE], &mut rng);
            let v = n.velocity;
            assert!((24 * ONE..=38 * ONE).contains(&v[1]) && v[0].abs() <= 19 * ONE, "{k}: {v:?}");
            let (mut ran, mut dug, mut top, mut ticks) = (0, 0, 0, 0);
            while n.phase() != Bite::Gone {
                let from = n.at[0];
                dug += n.tick(hero, false, true, ticks % 6 != 5) as u32;
                step(&mut n);
                top = top.max(n.at[1]);
                if n.phase() == Bite::Run {
                    ran += 1;
                    assert_eq!(n.dir(), -hero.signum());
                    assert!((n.at[0] - from) * n.dir() >= 0);
                }
                ticks += 1;
                assert!(ticks < 400, "{n:?}");
            }
            assert_eq!(dug, 1);
            assert!((55..=75).contains(&ran), "{ran}");
            assert!(top > 5 * ONE);
        }
    }
    #[test]
    fn a_nibbler_at_a_wall_digs_in_at_once() {
        let mut n = Nibbler::throw([0, 2 * ONE], &mut 9);
        while n.phase() != Bite::Run {
            n.tick(-ONE * 9, false, true, true);
            step(&mut n);
        }
        while !n.digging() {
            n.tick(-ONE * 9, true, true, true);
            step(&mut n);
        }
        assert!(n.velocity[0].abs() < 10 * ONE && n.body().is_none());
    }
}
