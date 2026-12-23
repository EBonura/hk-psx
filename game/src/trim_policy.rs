//! When the scenery's exact trimming (occluder holes, tile runs, alpha scissors,
//! flat cores) is worth its CPU time. Trimming saves GPU pixels and spends CPU
//! cycles, and changes no pixel, so the faster way is the right one.
//!
//! Which one that is gets measured. A slow view is drawn the other way for
//! `WINDOW` frames, then its own way again, and changes over only when the
//! other way beat both windows around it: a scene that grows lighter or heavier
//! while the Knight moves does not look like a gain. The GPU's tail after the
//! CPU's last kick used to decide, but packets now queue (packet_pages.rs), so
//! a long tail no longer says that the CPU had time to spare: Fungus1_08
//! standing has one of 263 lines and takes 5.0 vblanks trimmed, 4.0 untrimmed.

/// Presented frames in one reading.
pub const WINDOW: u8 = 8;
/// A window's vblanks up to which the view about holds 30 fps, three late frames in eight: little to
/// gain, and a trial can cost it. A frame of three vblanks runs a tick more than one of two, so a view
/// close to the edge that is drawn the slower way for a window can stay at three: Crossroads_04
/// standing went from 2.07 vblanks to 2.9 for good.
const IN_BUDGET: u8 = 2 * WINDOW + 3;
/// Windows between two trials of a view.
const REST: u8 = 12;
/// Windows of a view just bound before its first trial, so views the Knight
/// only runs through are drawn the way they were left.
const SETTLE: u8 = 2;
/// Vblanks the other way has to win by in a window.
const MARGIN: u8 = 1;
/// The longest frame that is not a loading gap.
const LONGEST: u32 = 8;

/// The readings of the bound view.
#[derive(Clone, Copy)]
pub struct Trial {
    frames: u8,
    vblanks: u8,
    /// 0: its own way, 1: the other way, 2: its own way again.
    step: u8,
    rest: u8,
    before: u8,
    other: u8,
}
const _: () = assert!(LONGEST * WINDOW as u32 <= u8::MAX as u32);

impl Trial {
    pub const NEW: Self = Self { frames: 0, vblanks: 0, step: 0, rest: SETTLE, before: 0, other: 0 };

    /// Whether the view is being drawn its own way, not on trial.
    pub fn settled(&self) -> bool {
        self.step == 0
    }

    /// Whether the next frame trims, after one that took `vblanks` with `trimming`.
    pub fn next(&mut self, trimming: bool, vblanks: u32) -> bool {
        if vblanks > LONGEST {
            let own = trimming != (self.step == 1);
            (self.frames, self.vblanks, self.step) = (0, 0, 0);
            return own;
        }
        self.vblanks += vblanks as u8;
        self.frames += 1;
        if self.frames < WINDOW {
            return trimming;
        }
        let took = self.vblanks;
        (self.frames, self.vblanks) = (0, 0);
        match self.step {
            0 if took <= IN_BUDGET => trimming,
            0 if self.rest > 0 => {
                self.rest -= 1;
                trimming
            }
            0 => {
                (self.before, self.step) = (took, 1);
                !trimming
            }
            1 => {
                (self.other, self.step) = (took, 2);
                !trimming
            }
            _ => {
                (self.step, self.rest) = (0, REST);
                trimming != (self.other + MARGIN < self.before.min(took))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `frames` frames of a view that takes `cost(frame, trimming)` vblanks:
    /// how it is drawn at the end, and how many frames were trimmed.
    fn run(mut on: bool, frames: u32, cost: impl Fn(u32, bool) -> u32) -> (bool, u32) {
        let (mut trial, mut trimmed) = (Trial::NEW, 0);
        for i in 0..frames {
            trimmed += u32::from(on);
            on = trial.next(on, cost(i, on));
        }
        // End on the view's own way.
        while !trial.settled() {
            on = trial.next(on, cost(frames, on));
        }
        (on, trimmed)
    }

    #[test]
    fn a_view_faster_untrimmed_ends_untrimmed_and_stays_there() {
        // Fungus1_08 standing: 5 vblanks trimmed, 4 untrimmed.
        let (on, trimmed) = run(true, 1000, |_, on| if on { 5 } else { 4 });
        assert!(!on);
        assert!(trimmed < 120, "{trimmed}");
    }

    #[test]
    fn a_view_faster_trimmed_goes_back_to_it_and_loses_little_to_trials() {
        for start in [true, false] {
            let (on, trimmed) = run(start, 1000, |_, on| if on { 3 } else { 4 });
            assert!(on);
            assert!(trimmed > 880, "{trimmed}");
        }
    }

    #[test]
    fn a_view_inside_its_budget_is_never_tried() {
        for start in [true, false] {
            let (on, trimmed) = run(start, 1000, |i, _| if i % 8 < 3 { 3 } else { 2 });
            assert_eq!((on, trimmed), (start, if start { 1000 } else { 0 }));
            // Half its frames late is worth a trial.
            assert_ne!(run(start, 1000, |i, on| 2 + u32::from(on == start && i % 2 == 0)).0, start);
        }
    }

    #[test]
    fn a_scene_that_changes_on_its_own_is_not_taken_for_a_gain() {
        // Lighter by the frame, then heavier by the frame, the same both ways.
        assert!(run(true, 90, |i, _| 8 - (i / 16).min(5)).0);
        assert!(run(true, 90, |i, _| 3 + (i / 16).min(5)).0);
        assert!(run(true, 1000, |_, _| 5).0);
    }

    #[test]
    fn a_loading_gap_ends_a_trial_on_the_views_own_way() {
        let mut trial = Trial::NEW;
        let mut on = true;
        while trial.settled() {
            on = trial.next(on, 5);
        }
        assert!(!on);
        assert!(trial.next(on, 9) && trial.settled());
        assert!(trial.next(true, 423) && trial.settled());
    }
}
