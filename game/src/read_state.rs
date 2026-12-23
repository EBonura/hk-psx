//! Bounded tablet interaction state; independent of texture/region residency.
#[derive(Clone, Copy)]
pub struct ReadPoint {
    pub scene: usize,
    pub source_id: u32,
    pub polygon: &'static [[i32; 2]],
    pub marker: [i32; 2],
    pub pages: &'static [&'static [&'static str]],
    pub label: &'static str,
    /// The need (host/world.py GATE_NEEDS, one-based; 0 none) under which the sign is gone: Town's map shop notice
    /// hangs on Mappers_house/closed, which `Check Opened` turns off once openedMapperShop is set.
    pub hidden_by: u8,
}
pub const UP: u16 = 0x10;
pub const DOWN: u16 = 0x40;
pub const CROSS: u16 = 0x4000;
pub const CIRCLE: u16 = 0x2000;
#[path = "page_buttons.rs"]
mod page_buttons;
const ACTIONS: u16 = UP | DOWN | page_buttons::CONTINUE;

/// DialogueBox reveals 65 characters per second, then 200 after SPEEDUP.
/// One 60 Hz vblank adds 13 or 40 twelfths of a character.
#[derive(Clone, Copy)]
pub(super) struct Reveal {
    since: u32,
    progress: u16,
    fast: bool,
}
impl Reveal {
    pub(super) const fn new(now: u32) -> Self {
        Self { since: now, progress: 0, fast: false }
    }
    pub(super) fn units(self, now: u32) -> u16 {
        let age = now.wrapping_sub(self.since).min(1000);
        (u32::from(self.progress) + age * if self.fast { 40 } else { 13 }) as u16
    }
    pub(super) fn continue_page(&mut self, now: u32, length: usize) -> bool {
        let units = self.units(now);
        if usize::from(units / 12) >= length {
            return true;
        }
        if !self.fast {
            *self = Self { since: now, progress: units, fast: true };
        }
        false
    }
}
#[derive(Default, Debug, PartialEq, Eq)]
pub struct Event {
    pub opened: bool,
    pub advanced: bool,
    pub closed: bool,
}
pub struct State {
    pub active: Option<usize>,
    pub prompt: Option<usize>,
    pub page: usize,
    reveal: Reveal,
    previous: u16,
    release: bool,
    /// Bit n set: need n + 1 is met, so a point `hidden_by` it is not there (`set_needs`).
    needs: u8,
}
impl State {
    pub const fn new() -> Self {
        Self {
            active: None,
            prompt: None,
            page: 0,
            reveal: Reveal::new(0),
            previous: 0,
            release: false,
            needs: 0,
        }
    }
    /// The needs met now (bit n for need n + 1), read before each `step`.
    pub fn set_needs(&mut self, needs: u8) {
        self.needs = needs;
    }
    pub fn open(&self) -> bool {
        self.active.is_some()
    }
    pub fn consumes_actions(&self) -> bool {
        self.open() || self.release
    }
    pub fn cancel(&mut self) {
        self.active = None;
        self.prompt = None;
        self.page = 0;
        self.release = self.previous & ACTIONS != 0;
    }
    pub fn visible(&self, now: u32) -> u16 {
        self.reveal.units(now) / 12
    }
    pub fn step_at(
        &mut self,
        points: &[ReadPoint],
        scene: usize,
        body: [i32; 4],
        eligible: bool,
        bits: u16,
        now: u32,
    ) -> Event {
        let pressed = bits & !self.previous;
        self.previous = bits;
        if bits & ACTIONS == 0 {
            self.release = false;
        }
        let mut event = Event::default();
        if let Some(id) = self.active {
            if points[id].scene != scene {
                self.cancel();
                event.closed = true;
                return event;
            }
            if pressed & page_buttons::CONTINUE != 0 {
                let length = points[id].pages[self.page].iter().map(|line| line.len()).sum();
                if !self.reveal.continue_page(now, length) {
                    return event;
                }
                if self.page + 1 < points[id].pages.len() {
                    self.page += 1;
                    self.reveal = Reveal::new(now);
                    event.advanced = true;
                } else {
                    self.cancel();
                    event.closed = true;
                }
            }
            return event;
        }
        self.prompt = if eligible && !self.release {
            points
                .iter()
                .position(|p| {
                    p.scene == scene
                        && (p.hidden_by == 0 || self.needs >> (p.hidden_by - 1) & 1 == 0)
                        && hk_sim::polygon_hits_box(p.polygon, body)
                })
        } else {
            None
        };
        if pressed & (UP | DOWN) != 0 {
            if let Some(id) = self.prompt {
                self.active = Some(id);
                self.page = 0;
                self.reveal = Reveal::new(now);
                event.opened = true;
            }
        }
        event
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    impl State {
        // The page navigation tests press after the text has finished appearing.
        fn step(&mut self, points: &[ReadPoint], scene: usize, body: [i32; 4], eligible: bool, bits: u16) -> Event {
            self.step_at(points, scene, body, eligible, bits, self.reveal.since.wrapping_add(600))
        }
    }
    #[test]
    fn typing_consumes_early_edges_and_resets_speed_between_pages() {
        let mut state = State::new();
        let start = u32::MAX;
        assert!(state.step_at(&POINTS, 0, BODY, true, UP, start).opened);
        assert_eq!(state.visible(0), 1);
        assert!(!state.step_at(&POINTS, 0, BODY, true, CIRCLE, 0).advanced);
        assert_eq!(state.visible(1), 4);
        assert!(!state.step_at(&POINTS, 0, BODY, true, CIRCLE, 2).advanced);
        assert!(state.step_at(&POINTS, 0, BODY, true, CROSS, 3).advanced);
        assert_eq!(state.visible(6), 3);
        assert!(!state.step_at(&POINTS, 0, BODY, true, 8, 6).closed);
        assert!(!state.step_at(&POINTS, 0, BODY, true, 8, 7).closed);
        state.step_at(&POINTS, 0, BODY, true, 0, 8);
        assert!(state.step_at(&POINTS, 0, BODY, true, 8, 9).closed);
    }
    static POINTS: [ReadPoint; 2] = [
        ReadPoint {
            scene: 0,
            source_id: 1,
            polygon: &[[0, 0], [100, 0], [100, 100], [0, 100]],
            marker: [50, 150],
            pages: &[&["first"], &["second"]],
            label: "Inspect",
            hidden_by: 0,
        },
        ReadPoint {
            scene: 1,
            source_id: 2,
            polygon: &[[0, 0], [100, 0], [100, 100], [0, 100]],
            marker: [50, 150],
            pages: &[&["other"]],
            label: "Inspect",
            hidden_by: 0,
        },
    ];
    const BODY: [i32; 4] = [20, 20, 30, 30];
    #[test]
    fn fresh_up_requires_eligibility_and_true_polygon_overlap() {
        let mut s = State::new();
        assert!(!s.step(&POINTS, 0, BODY, false, UP).opened);
        assert!(!s.step(&POINTS, 0, BODY, true, UP).opened);
        s.step(&POINTS, 0, BODY, true, 0);
        assert!(s.step(&POINTS, 0, BODY, true, UP).opened);
        assert_eq!(s.active, Some(0));
        s.cancel();
        s.step(&POINTS, 0, [200, 200, 210, 210], true, 0);
        assert!(!s.step(&POINTS, 0, [200, 200, 210, 210], true, UP).opened);
    }
    #[test]
    fn pages_advance_on_edges_and_closing_consumes_held_buttons() {
        let mut s = State::new();
        s.step(&POINTS, 0, BODY, true, UP);
        assert!(s.step(&POINTS, 0, BODY, true, CROSS).advanced);
        assert_eq!(s.page, 1);
        assert!(!s.step(&POINTS, 0, BODY, true, CROSS).closed);
        s.step(&POINTS, 0, BODY, true, 0);
        assert!(s.step(&POINTS, 0, BODY, true, CROSS).closed);
        assert!(s.consumes_actions());
        s.step(&POINTS, 0, BODY, true, CROSS);
        assert!(s.consumes_actions());
        s.step(&POINTS, 0, BODY, true, 0);
        assert!(!s.consumes_actions());
    }
    #[test]
    fn cancel_damage_and_scene_change_release_modal_lock() {
        let mut s = State::new();
        s.step(&POINTS, 0, BODY, true, DOWN);
        assert!(s.open());
        assert!(s.step(&POINTS, 0, BODY, true, CIRCLE).advanced);
        s.step(&POINTS, 0, BODY, true, 0);
        assert!(s.step(&POINTS, 0, BODY, true, CIRCLE).closed);
        s.step(&POINTS, 0, BODY, true, 0);
        s.step(&POINTS, 0, BODY, true, UP);
        assert!(s.step(&POINTS, 1, BODY, true, 0).closed);
        s.step(&POINTS, 1, BODY, true, UP);
        assert_eq!(s.active, Some(1));
        s.cancel();
        assert!(!s.open());
    }
    #[test]
    fn tutorial_second_page_requires_a_fresh_input() {
        for key in [CROSS, CIRCLE, 0x1000, 0x8000, 0x100, 0x200, 0x400, 0x800, 8, 1] {
            let mut s = State::new();
            assert!(s.step(&POINTS, 0, BODY, true, UP).opened);
            assert!(s.step(&POINTS, 0, BODY, true, key).advanced);
            assert!(!s.step(&POINTS, 0, BODY, true, key).closed);
            assert_eq!(s.page, 1);
            s.step(&POINTS, 0, BODY, true, 0);
            assert!(s.step(&POINTS, 0, BODY, true, key).closed);
            assert!(s.consumes_actions());
            s.step(&POINTS, 0, BODY, true, 0);
            assert!(!s.consumes_actions());
        }
    }
    #[test]
    fn attack_held_during_close_is_consumed_until_release() {
        let mut s = State::new();
        s.step(&POINTS, 0, BODY, true, UP);
        s.step(&POINTS, 0, BODY, true, 0x8000);
        assert!(s.step(&POINTS, 0, BODY, true, CIRCLE | 0x8000).closed);
        s.step(&POINTS, 0, BODY, true, 0x8000);
        assert!(s.consumes_actions());
        s.step(&POINTS, 0, BODY, true, 0);
        assert!(!s.consumes_actions());
    }
    #[test]
    fn residency_and_ineligible_frames_do_not_restart_an_open_page() {
        let mut s = State::new();
        s.step(&POINTS, 0, BODY, true, UP);
        s.step(&POINTS, 0, BODY, true, CROSS);
        for _ in 0..10 {
            s.step(&POINTS, 0, BODY, false, 0);
            assert_eq!(s.page, 1);
            assert!(s.open());
        }
    }
    #[test]
    fn a_sign_its_need_hides_does_not_open() {
        static SIGN: [ReadPoint; 1] = [ReadPoint {
            scene: 0,
            source_id: 3,
            polygon: &[[0, 0], [100, 0], [100, 100], [0, 100]],
            marker: [50, 150],
            pages: &[&["opening soon"]],
            label: "Inspect",
            hidden_by: 2,
        }];
        let mut s = State::new();
        s.set_needs(0b01);
        s.step(&SIGN, 0, BODY, true, 0);
        assert!(s.step(&SIGN, 0, BODY, true, UP).opened, "another need met leaves it");
        s.cancel();
        s.step(&SIGN, 0, BODY, true, 0);
        s.set_needs(0b10);
        assert!(!s.step(&SIGN, 0, BODY, true, UP).opened, "its need met hides it");
        assert_eq!(s.prompt, None);
    }
}
