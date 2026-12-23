//! Pure, bounded geometry for a source-derived SOUL orb. No GPU or asset access.
/// Keep the original first row; testing upgrades wrap below it within320px.
pub fn mask_position(index: u16) -> (i16, i16) {
    (56 + (index % 14) as i16 * 16, 14 + (index / 14) as i16 * 16)
}
pub fn geo_y(total_masks: u16) -> i16 {
    38 + total_masks.saturating_sub(1).min(30) as i16 / 14 * 16
}
#[derive(Clone, Copy)]
pub struct SoulSpec {
    pub cut_zero: i32,
    pub cut_per_mp: i32,
    pub height: u16,
    pub focus_cost: u16,
    pub eyes_at: u16,
    pub hide_at: u16,
    pub dim_gain: u8,
    pub source_max: u16,
}
#[derive(Debug, PartialEq, Eq)]
pub struct SoulState {
    pub cut: u16,
    pub gain: u8,
    pub eyes: bool,
    pub fill: bool,
}
impl SoulSpec {
    pub fn state(&self, soul: u16, max_soul: u16) -> SoulState {
        let soul = soul.min(max_soul).min(self.source_max);
        // Cooked geometry is at most32 pixels and source SOUL at most99;
        // Q16 intermediates fit i32, without guest i64 multiply/division.
        let cut = ((self.cut_zero - i32::from(soul) * self.cut_per_mp + 32768) >> 16)
            .clamp(0, i32::from(self.height)) as u16;
        SoulState {
            cut,
            gain: if soul >= self.focus_cost {
                128
            } else {
                self.dim_gain
            },
            eyes: soul >= self.eyes_at,
            fill: soul > self.hide_at && cut < self.height,
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn expanded_masks_keep_default_layout_and_clear_the_geo_label() {
        assert_eq!(mask_position(5), (136, 14));
        assert_eq!(geo_y(7), 38);
        for i in 0..31 {
            let (x, y) = mask_position(i);
            assert!((56..=264).contains(&x));
            assert!(y + 16 < geo_y(i + 1));
        }
        assert_eq!(mask_position(14), (56, 30));
        assert_eq!(geo_y(31), 70);
    }
    // Synthetic geometry; source gameplay thresholds are independent of UVs.
    fn spec() -> SoulSpec {
        SoulSpec {
            cut_zero: 20 << 16,
            cut_per_mp: 13240,
            height: 21,
            focus_cost: 33,
            eyes_at: 50,
            hide_at: 1,
            dim_gain: 55,
            source_max: 99,
        }
    }
    #[test]
    fn empty_and_focus_eye_thresholds_are_independent() {
        let p = spec();
        assert!(!p.state(0, 99).fill);
        assert!(!p.state(1, 99).fill);
        for (soul, gain, eyes) in [
            (32, 55, false),
            (33, 128, false),
            (49, 128, false),
            (50, 128, true),
            (99, 128, true),
        ] {
            let s = p.state(soul, 99);
            assert_eq!((s.gain, s.eyes, s.fill), (gain, eyes, true));
            assert!(s.cut < p.height);
        }
    }
    #[test]
    fn dynamic_and_source_maxima_both_clamp_all_outputs() {
        let p = spec();
        assert_eq!(p.state(u16::MAX, u16::MAX), p.state(99, 99));
        assert_eq!(p.state(99, 32), p.state(32, 99));
        assert_eq!(p.state(99, 0), p.state(0, 99));
    }
    #[test]
    fn every_input_produces_monotonic_bounded_crop_without_empty_draws() {
        let p = spec();
        let mut previous = p.height;
        for soul in 0..=u16::MAX {
            let s = p.state(soul, 99);
            assert!(s.cut <= previous && s.cut <= p.height);
            if s.fill {
                assert!(p.height - s.cut > 0);
            }
            previous = s.cut;
        }
    }
    #[test]
    fn extreme_surface_positions_hide_or_fill_without_uv_underflow() {
        let mut p = spec();
        p.cut_zero = 40 << 16;
        assert_eq!(p.state(33, 99).cut, p.height);
        assert!(!p.state(33, 99).fill);
        p.cut_zero = -(4 << 16);
        assert_eq!(p.state(33, 99).cut, 0);
        assert!(p.state(33, 99).fill);
    }
}

/// Blocker Shield FSM 941. Icon Pause is 0.25s. All five UI clips run
/// at 12 fps and hold the final pose until the next change.
pub struct Shell {
    pub(crate) remaining: u8,
    delay: u8,
    age: u8,
}
impl Shell {
    pub const OFF: Self = Self { remaining: 5, delay: 0, age: 0 };
    pub fn tick(&mut self, equipped: bool, blocks: u8) {
        if !equipped {
            *self = Self::OFF;
        } else if self.remaining != blocks {
            self.delay = if self.remaining == 5 || blocks > self.remaining { 15 } else { 0 };
            self.remaining = blocks;
            self.age = 0;
        } else if self.delay > 0 {
            self.delay -= 1;
        } else {
            self.age = self.age.saturating_add(1);
        }
    }
    pub fn frame(&self) -> Option<usize> {
        if self.remaining >= 5 || self.delay > 0 {
            return None;
        }
        let (first, last) = [(10,12), (8,9), (6,7), (4,5), (0,3)][self.remaining as usize];
        Some((first + usize::from(self.age / 5)).min(last))
    }
}

#[test]
fn shell_appear_four_hits_break_and_rest() {
    let mut s = Shell::OFF;
    for _ in 0..15 {
        s.tick(true, 4);
        assert_eq!(s.frame(), None);
    }
    for (hits, frames) in [(4, 0..4), (3, 4..6), (2, 6..8), (1, 8..10), (0, 10..13)] {
        for frame in frames {
            for _ in 0..5 {
                s.tick(true, hits);
                assert_eq!(s.frame(), Some(frame));
            }
        }
    }
    for _ in 0..300 { s.tick(true, 0); }
    assert_eq!(s.frame(), Some(12));
    s.tick(true, 4);
    assert_eq!(s.frame(), None);
    for _ in 0..40 { s.tick(true, 4); }
    assert_eq!(s.frame(), Some(3));
    s.tick(false, 4);
    assert_eq!(s.frame(), None);
}

/// level4:136 Blocker Shield, animation library 21758. The world shell
/// follows the focus window, independently of the HUD's icon delay.
#[derive(Clone, Copy)]
pub enum Shield {
    Off,
    Raise(u8),
    Lower(u8),
    Hit(u8),
    Break(u8),
}
impl Shield {
    pub fn fling_next(self) -> bool { matches!(self, Self::Break(49)) }
    pub fn tick(&mut self, equipped: bool, focus: bool, previous: u8, hits: u8) {
        use Shield::*;
        *self = if !equipped || (previous <= 4 && hits > previous) {
            Off
        } else if hits < previous && previous <= 4 {
            if hits == 0 { Break(0) } else { Hit(0) }
        } else {
            match *self {
                // The final hit holds pose 8 until the 0.83 s Bits event.
                Break(t) if !self.fling_next() => Break(t + 1),
                Hit(t) if t < 9 => Hit(t + 1),
                Raise(t) if focus && hits != 0 => Raise((t + 1).min(9)),
                _ if focus && hits != 0 => Raise(0),
                Raise(_) => Lower(0),
                Lower(t) if t < 8 => Lower(t + 1),
                _ => Off,
            }
        };
    }
    // Slots correspond to the five unique source sprites 0, 1, 2, 4 and 8.
    pub fn pose(self) -> Option<usize> {
        Some(match self {
            Self::Off => return None,
            Self::Raise(t) => usize::from(t / 3),
            Self::Lower(t) => 2 - usize::from(t / 3),
            Self::Hit(t) => [4, 2, 0][usize::from(t) * 18 / 60],
            Self::Break(_) => 4,
        })
    }
}

#[test]
fn shield_follows_focus_impact_break_and_rest() {
    let mut s = Shield::Off;
    for i in 0..30 {
        s.tick(true, true, 4, 4);
        assert_eq!(s.pose(), Some((i/3).min(3)));
    }
    for i in 0..9 {
        s.tick(true, false, 4, 4);
        assert_eq!(s.pose(), Some(2-i/3));
    }
    s.tick(true, false, 4, 4);
    assert_eq!(s.pose(), None);
    for hits in (1..=3).rev() {
        s.tick(true, true, hits+1, hits+1);
        for (tick, slot) in [4,4,4,4,2,2,2,0,0,0].into_iter().enumerate() {
            s.tick(true, false, if tick==0 {hits+1} else {hits}, hits);
            assert_eq!(s.pose(), Some(slot));
        }
        s.tick(true, false, hits, hits);
        assert_eq!(s.pose(), None);
    }
    s.tick(true, true, 1, 1);
    for tick in 0..50 {
        s.tick(true, false, u8::from(tick==0), 0);
        assert_eq!(s.pose(), Some(4));
        assert_eq!(s.fling_next(), tick == 49);
    }
    s.tick(true, true, 0, 0);
    assert_eq!(s.pose(), None);
    s.tick(true, false, 0, 4);
    s.tick(true, true, 4, 4);
    assert_eq!(s.pose(), Some(0));
    s.tick(false, true, 4, 4);
    assert_eq!(s.pose(), None);
}

/// Before the HUD's first tick the card supplies its settled state. Later,
/// health and clip age must be sampled on the same tick, including hit-stop.
pub fn mask_health(seen: u16, live: u16) -> u16 {
    if seen == u16::MAX { live } else { seen }
}

/// resources.assets 20665, Health Break and Health Refill. Each clip plays
/// six frames at 20 fps on the simulation's 60 Hz clock. Zero means idle.
pub fn mask_tick(age: u8, was_full: bool, full: bool) -> u8 {
    if was_full != full {
        1
    } else if age == 0 || age >= 18 {
        0
    } else {
        age + 1
    }
}

pub fn mask_pose(age: u8, full: bool) -> Option<usize> {
    if age == 0 {
        None
    } else {
        Some(usize::from((age - 1) / 3) + if full { 6 } else { 0 })
    }
}

#[test]
fn hurt_freeze_never_shows_an_empty_mask_before_the_break() {
    assert_eq!(mask_health(u16::MAX, 3), 3);
    let mut seen = 5;
    let mut age = 0;
    for _ in 0..18 {
        let full = 4 < mask_health(seen, 4);
        assert!(full);
        assert_eq!(mask_pose(age, full), None);
    }
    for tick in 0..18 {
        age = mask_tick(age, 4 < seen, false);
        seen = 4;
        let full = 4 < mask_health(seen, 4);
        assert!(!full);
        assert_eq!(mask_pose(age, full), Some(tick / 3));
    }
    assert_eq!(mask_pose(mask_tick(age, false, false), false), None);
    // A refill during a paused draw must not reinterpret a break pose.
    assert_eq!(mask_pose(7, 4 < mask_health(4, 5)), Some(2));
}

#[test]
fn white_mask_clips_play_all_six_poses_and_settle() {
    for full in [false, true] {
        let mut age = mask_tick(0, !full, full);
        for tick in 0..18 {
            assert_eq!(mask_pose(age, full), Some(tick / 3 + if full { 6 } else { 0 }));
            age = mask_tick(age, full, full);
        }
        assert_eq!(mask_pose(age, full), None);
        assert_eq!(mask_tick(age, full, full), 0);
    }
}

#[test]
fn two_hits_and_a_heal_can_overlap_and_reverse() {
    let mut ages = [0; 9];
    let mut seen = 9;
    for hp in [9, 7, 7, 7, 6, 7, 8] {
        for (i, age) in ages.iter_mut().enumerate() {
            *age = mask_tick(*age, i < seen, i < hp);
        }
        seen = hp;
    }
    assert_eq!(ages, [0, 0, 0, 0, 0, 0, 2, 1, 6]);
    assert_eq!(mask_pose(ages[8], false), Some(1));
    assert_eq!(mask_pose(ages[7], true), Some(6));
}
