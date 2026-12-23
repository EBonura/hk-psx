//! Map Control on the source Knight (object 3916). The map owns all
//! actions while open. Only its Walk Left and Walk Right states steer.
pub const WALK_SPEED: i32 = 4 << 16; // Map Control's Walk Speed, not the NPC walk speed.
const DOUBLE: u8 = 15;
const HOLD: u8 = 6; // Button Down Time, 0.1 seconds at 60 Hz.
const OPEN: u8 = 15; // Map Open, 3 frames at 12 Hz.
const TURN: u8 = 7; // Map Turn, 2 frames at 18 Hz, rounded up.
const AWAY: u8 = 10; // Map Away, 2 frames at 12 Hz.

#[derive(Clone, Copy, PartialEq)]
enum Button {
    Ready,
    Spent,
    CheckDouble,
    LongHold,
    Close,
    LongClose,
    DoubleFail,
    SitDown,
    SitReleased,
    SitView,
    SitClose,
}

pub struct Quick {
    pub open: bool,
    button: Button,
    ticks: u8,
    turning: i8,
}

impl Quick {
    pub const NEW: Self = Self {
        open: false,
        button: Button::Ready,
        ticks: 0,
        turning: 0,
    };

    fn closing(&self) -> bool {
        matches!(self.button, Button::Close | Button::LongClose | Button::DoubleFail)
    }

    /// level40:5036. The 15-tick wait ends on the fourth Open frame and
    /// Map Idle holds it. Close Map plays Close once, Close Anim restarts it.
    pub fn seated_clip(&self) -> Option<(usize, u32)> {
        match self.button {
            Button::SitDown | Button::SitReleased => Some((3, u32::from(DOUBLE - self.ticks))),
            Button::SitView => Some((3, 15)),
            Button::SitClose => Some((4, 25u32.saturating_sub(u32::from(self.ticks)))),
            _ => None,
        }
    }

    pub fn locks_control(&self) -> bool {
        self.open || self.closing() || matches!(self.button, Button::SitDown | Button::SitReleased | Button::SitClose)
    }

    pub fn cancel(&mut self) {
        let down = self.open
            || matches!(self.button, Button::Spent | Button::DoubleFail | Button::SitDown)
            || (self.button == Button::Ready && self.ticks != 0);
        self.reset(down);
    }

    fn reset(&mut self, down: bool) {
        *self = Self::NEW;
        if down {
            self.button = Button::Spent;
        }
    }

    /// Bench Control takes input on the first press and waits 0.25 s
    /// before Map Idle. A second press during Open Map goes to inventory.
    pub fn seated(&mut self, down: bool, can_open: impl FnOnce() -> bool) -> bool {
        use Button::*;
        match self.button {
            SitDown | SitReleased => {
                if down && self.button == SitReleased {
                    self.reset(true);
                    return can_open();
                }
                if !down {
                    self.button = SitReleased;
                }
                self.ticks -= 1;
                if self.ticks != 0 {
                    return false;
                }
                if down {
                    self.button = SitView;
                    self.open = true;
                    return true;
                }
            }
            SitView if !down => {}
            SitClose => {
                self.ticks -= 1;
                if self.ticks == 0 {
                    self.reset(down);
                }
                return false;
            }
            _ => {
                if !down {
                    self.reset(false);
                } else if self.button == Ready {
                    self.reset(true);
                    if can_open() {
                        self.button = SitDown;
                        self.ticks = DOUBLE;
                    }
                }
                return false;
            }
        }
        // Close Map takes one frame. In Close Anim, Sit Map Close
        // (five frames at 12 Hz) finishes before the one-second fallback.
        self.open = false;
        self.button = SitClose;
        self.ticks = 1 + 25;
        false
    }

    /// True once on entry to the quick map (open) or the inventory shortcut (closed).
    pub fn tick(&mut self, down: bool, grounded: bool, can_open: impl FnOnce() -> bool) -> bool {
        use Button::*;
        if self.open {
            if !grounded {
                self.reset(down);
            } else if !down {
                // Close Map hides the overlay immediately. Regain Control waits
                // for Map Away. Only Open time <= 0.25 s takes Extra Check.
                self.button = if self.button == LongHold { LongClose } else { Close };
                self.open = false;
                self.ticks = AWAY;
                self.turning = 0;
            }
        } else if self.closing() || self.button == CheckDouble {
            if down {
                if matches!(self.button, Close | CheckDouble) {
                    self.reset(true);
                    return can_open();
                }
                self.button = DoubleFail;
            }
            self.ticks -= 1;
            if self.ticks == 0 {
                self.reset(down);
            }
        } else if !down {
            if self.ticks != 0 {
                self.button = CheckDouble;
                self.ticks = DOUBLE;
            } else {
                self.button = Ready;
            }
        } else if self.button != Spent {
            // Inactive listens for wasPressed. A rejected press cannot
            // turn into another one merely because control returns.
            if (self.ticks == 0 || self.ticks == HOLD - 1) && !can_open() {
                self.reset(true);
                return false;
            }
            self.ticks += 1;
            if self.ticks == HOLD {
                self.open = true;
                self.ticks = OPEN;
                return true;
            }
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
            self.button = Button::LongHold;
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
    fn rejected_or_cancelled_press_cannot_open_later() {
        for rejected in [0, 5, 6, 7] {
            let mut q = Quick::NEW;
            for t in 0..24 {
                if rejected == 6 && t == 3 {
                    q.cancel();
                }
                let airborne = rejected == 7 && t == 7;
                assert_eq!(
                    q.tick(true, !airborne, || t != rejected),
                    rejected == 7 && t == 5,
                    "case {rejected}, tick {t}"
                );
            }
            assert!(!q.open);
            q.tick(false, true, || unreachable!());
            for t in 1..=6 {
                assert_eq!(q.tick(true, true, || true), t == 6);
            }
        }
    }

    #[test]
    fn eligibility_is_sampled_on_press_and_after_the_wait() {
        let mut q = Quick::NEW;
        for t in 1..=6 {
            assert_eq!(q.tick(true, true, || t == 1 || t == 6), t == 6);
        }
    }

    #[test]
    fn hold_rechecks_eligibility_at_the_deadline() {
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
    fn short_tap_then_second_press_requests_inventory_map_once() {
        for held in 1..HOLD {
            for gap in 1..=16 {
                let mut q = Quick::NEW;
                for _ in 0..held {
                    assert!(!q.tick(true, true, || true));
                }
                for _ in 0..gap {
                    assert!(!q.tick(false, true, || unreachable!()));
                }
                assert_eq!(q.tick(true, true, || true), gap <= 15);
                assert!(!q.open);
                for t in 2..=12 {
                    assert_eq!(q.tick(true, true, || true), gap > 15 && t == HOLD);
                }
            }
        }
    }

    #[test]
    fn second_tap_rechecks_permission_and_a_scene_change_forgets_the_first() {
        for cancelled in [true, false] {
            let mut q = Quick::NEW;
            q.tick(true, true, || true);
            q.tick(false, true, || unreachable!());
            if cancelled {
                q.cancel();
            }
            for t in 1..=8 {
                assert_eq!(q.tick(true, true, || cancelled || t > 1), cancelled && t == HOLD);
            }
        }
    }

    #[test]
    fn close_hides_the_overlay_but_retains_control_until_map_away_ends() {
        for frames in [1, 15, 16, 30] {
            for gap in 1..=11 {
                let mut q = opened();
                for _ in 0..frames {
                    q.walk(1, 1);
                }
                for t in 1..=gap {
                    assert!(!q.tick(false, true, || unreachable!()));
                    assert!(!q.open);
                    assert_eq!(q.locks_control(), t <= 10);
                    assert_eq!(q.walk(1, 1), 0);
                }
                let shortcut = frames <= 15 && gap <= 10;
                assert_eq!(q.tick(true, true, || true), shortcut);
                assert!(!q.open);
                for t in 2..=16 {
                    assert_eq!(q.tick(true, true, || true), t == HOLD && gap > 10);
                }
            }
        }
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
