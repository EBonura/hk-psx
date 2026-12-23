//! The Knight's view of the pad: the original's input latency, and the hand-over between a menu and play.
//!
//! The original reads input in Update and moves the Hero in the next FixedUpdate (input.rs has the
//! arithmetic), so LEFT, RIGHT and CROSS reach the Knight a tick or two late; a menu, panel or prompt
//! answers the pad as polled, and the Knight reads it as polled while one is up.
use psx_pad::button;

/// The buttons the Knight takes late.
pub const LATE: u16 = button::LEFT | button::RIGHT | button::CROSS;

pub struct Latency {
    /// The pad of the previous consumed tick.
    previous: u16,
    /// What the last FixedUpdate-holding tick took, held through a tick with none.
    taken: u16,
    /// Sixths of a fixed 50 Hz step accumulated: each 60 Hz tick adds five, a step is due at six.
    phase: u8,
}
impl Latency {
    pub const fn new(phase: u8) -> Self {
        Self { previous: 0, taken: 0, phase }
    }
    /// After a scene load or card write: `held` is the last loading poll.
    pub fn seed(&mut self, held: u16, phase: u8) {
        *self = Self { previous: held, taken: held, phase };
    }
    /// This tick's pad with the late buttons of the previous consumed tick. Once per consumed tick.
    pub fn delayed(&mut self, raw: u16) -> u16 {
        self.phase += 5;
        if self.phase >= 6 {
            self.phase -= 6;
            self.taken = self.previous;
        }
        let out = (raw & !LATE) | (self.taken & LATE);
        self.previous = raw;
        out
    }
    /// Whether the tick `delayed` just took holds a source step.
    pub fn stepped(&self) -> bool {
        self.phase != 5
    }
    /// The pad the Knight reads this tick: `raw` while a menu reads the pad, else `delayed` (this tick's).
    /// A menu tick is taken as polled, so the first tick of play after it continues from the pad the menu
    /// answered: without that, a tick that holds no step kept the pad from before the menu's last press (or
    /// before its release), and the Knight read that press a second time as his own.
    pub fn hero(&mut self, raw: u16, delayed: u16, menu: bool) -> u16 {
        if menu {
            self.taken = raw;
            raw
        } else {
            delayed
        }
    }
}
