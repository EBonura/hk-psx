//! Map Control on the source Knight (object 3916). The map owns all
//! actions while open. Only its Walk Left and Walk Right states steer.
pub const WALK_SPEED: i32 = 4 << 16; // Map Control's Walk Speed, not the NPC walk speed.
const HOLD: u8 = 6; // Button Down Time, 0.1 seconds at 60 Hz.
const OPEN: u8 = 15; // Map Open, 3 frames at 12 Hz.
const TURN: u8 = 7; // Map Turn, 2 frames at 18 Hz, rounded up.

pub struct Quick {
    pub open: bool,
    release: bool,
    // Before opening this counts up to HOLD, afterwards it counts down
    // through the opening animation or a turn. No extra resident state.
    ticks: u8,
    turning: i8,
}

impl Quick {
    pub const NEW: Self = Self {
        open: false,
        release: false,
        ticks: 0,
        turning: 0,
    };

    pub fn cancel(&mut self) {
        self.release |= self.open;
        self.close();
    }

    fn close(&mut self) {
        self.open = false;
        self.ticks = 0;
        self.turning = 0;
    }

    /// True once on entry. Do not test ownership again while open.
    pub fn tick(&mut self, down: bool, grounded: bool, can_open: impl FnOnce() -> bool) -> bool {
        if !down {
            self.release = false;
            self.close();
        } else if self.open {
            if !grounded {
                self.close();
            }
        } else if !self.release && can_open() {
            self.ticks += 1;
            if self.ticks == HOLD {
                self.open = true;
                self.ticks = OPEN;
                return true;
            }
        } else {
            self.ticks = 0;
        }
        false
    }

    /// Called once per simulation tick. A turn never carries motion
    /// through a reversal, a lost input, or a higher-priority owner.
    pub fn walk(&mut self, axis: i32, facing: i32) -> i32 {
        if !self.open {
            return 0;
        }
        if self.turning != 0 && axis != i32::from(self.turning) {
            self.turning = 0;
            self.ticks = 0;
        }
        if self.ticks == 0 {
            if axis == 0 || axis == facing || self.turning != 0 {
                self.turning = 0;
                return axis;
            }
            self.turning = axis as i8;
            self.ticks = TURN;
        }
        self.ticks -= 1;
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opened() -> Quick {
        let mut q = Quick::NEW;
        for t in 1..=6 {
            assert_eq!(q.tick(true, true, || true), t == 6);
        }
        q
    }

    #[test]
    fn hold_requires_consecutive_eligible_ticks() {
        let mut q = Quick::NEW;
        for _ in 0..5 {
            assert!(!q.tick(true, true, || true));
        }
        assert!(!q.tick(true, true, || false));
        assert!(!q.tick(true, true, || true));
        assert_eq!(q.walk(1, 1), 0);
        assert_eq!(core::mem::size_of::<Quick>(), 4);
    }

    #[test]
    fn walking_waits_for_open_and_turn_animation() {
        for dir in [-1, 1] {
            let mut q = opened();
            for _ in 0..15 {
                assert_eq!(q.walk(dir, dir), 0);
                assert!(!q.tick(true, true, || unreachable!()));
            }
            assert_eq!(q.walk(dir, dir) * WALK_SPEED, dir * 262144);
            assert_eq!(q.walk(0, dir), 0);
            for _ in 0..7 {
                assert_eq!(q.walk(-dir, dir), 0);
            }
            assert_eq!(q.walk(-dir, dir), -dir);
            assert_eq!(q.walk(-dir, -dir), -dir);
        }
    }

    #[test]
    fn releasing_or_leaving_ground_clears_turn_and_motion() {
        for (held, grounded) in [(false, true), (true, false)] {
            let mut q = opened();
            for _ in 0..16 {
                q.walk(-1, 1);
            }
            assert!(!q.tick(held, grounded, || unreachable!()));
            assert!(!q.open);
            assert_eq!(q.walk(-1, 1), 0);
            assert!(!q.tick(true, true, || true));
        }
    }

    #[test]
    fn losing_direction_cancels_turn_and_damage_requires_fresh_press() {
        let mut q = opened();
        for _ in 0..16 {
            q.walk(-1, 1);
        }
        assert_eq!(q.walk(0, 1), 0);
        assert_eq!(q.walk(1, 1), 1);
        q.cancel();
        q.cancel();
        for _ in 0..30 {
            assert!(!q.tick(true, true, || unreachable!()));
            assert_eq!(q.walk(1, 1), 0);
        }
        q.tick(false, true, || unreachable!());
        for t in 1..=6 {
            assert_eq!(q.tick(true, true, || true), t == 6);
        }
    }
}
