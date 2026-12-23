//! Salubra's conversation in Room_Charm_Shop (host/salubra.py documents the FSM this follows and asserts it
//! against the install).
//!
//! Salubra sits behind her counter off Crossroads_04's door_charmshop. Her `Conversation Control` meets once and
//! then chooses on `charmsOwned`:
//!
//! * Unmet (`metCharmSlug` unset), `Meet` sets the field and speaks CHARMSLUG_MEET_1, then `Meet2`, then `Meet 3A`
//!   with a charm owned (`hasCharm`) or `Meet 3B` without, and `To Shop` opens her shelf (`DO SHOP OPEN`,
//!   `shop::request_shelf`). While she is unmet her talk box is `Met?`'s wide one (`SALUBRA_WIDE`) and her
//!   `Shop Region` is off (`shop::Counter::needs`).
//! * Met, `Choice` says `Generic` below the first `charmsOwned` bound, then `Combo` once, `Generic` below the
//!   second bound, `Overcharm` once, below the third `Generic`, `Truth` once, then `Generic` for good. Each
//!   one-time line sets its own bool as it is entered.
//!
//! Fresh dialogue presses advance one page. The text is one byte string with line, page and
//! conversation tables, which travels in the `shop` room module her room carries for its counter, with the code
//! that reads it (host/code_modules.py).
//!
//! npc_pose handles her talk and shop clips, menu_text her title. The one unavailable reward is
//! `Give Blessing` (the Blessing row is beyond the first part: host/shops.py `LEFT_OUT_TYPES`).
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../data/salubra.rs"));

const UP: u16 = 0x10;
const DOWN: u16 = 0x40;
#[path = "page_buttons.rs"]
mod page_buttons;
const ACTIONS: u16 = UP | DOWN | page_buttons::CONTINUE;

/// Her conversations, in the order `TALKS` numbers them (host/salubra.py `STATES`).
pub const MEET: u8 = 0;
pub const MEET_2: u8 = 1;
pub const MEET_3A: u8 = 2;
pub const MEET_3B: u8 = 3;
pub const GENERIC: u8 = 4;
/// `Combo`, then `Overcharm` and `Truth`: one per `CHOICE_BOUNDS` entry.
pub const ONCE: u8 = 5;

/// The PlayerData her conversation reads and writes: `metCharmSlug` and the three one-time lines' bools.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Flags {
    pub met: bool,
    pub once: [bool; 3],
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Event {
    /// The conversation chosen as the box came up, or None.
    pub opened: Option<u8>,
    /// The meeting ended: `To Shop`.
    pub shop: bool,
}

/// `Choice` for a met Salubra: the conversation, and which one-time bool it sets as it is entered.
pub fn choose(flags: &Flags, charms_owned: u32) -> (u8, Option<usize>) {
    for (i, &bound) in CHOICE_BOUNDS.iter().enumerate() {
        if charms_owned < bound {
            return (GENERIC, None);
        }
        if !flags.once[i] {
            return (ONCE + i as u8, Some(i));
        }
    }
    (GENERIC, None)
}

pub struct Convo {
    /// The conversations this opening runs, in order (`Meet`, `Meet2`, a third), and how many.
    talks: [u8; 3],
    count: u8,
    /// Which of `talks` is speaking.
    at: u8,
    /// The page up (an index into the page table), or None.
    page: Option<u8>,
    /// This opening is the meeting, which ends at her shelf.
    meeting: bool,
    pub prompt: bool,
    previous: u16,
    release: bool,
}
impl Convo {
    pub const fn new() -> Self {
        Self { talks: [0; 3], count: 0, at: 0, page: None, meeting: false, prompt: false, previous: 0, release: false }
    }
    pub fn open(&self) -> bool {
        self.page.is_some()
    }
    pub fn page(&self) -> Option<u8> {
        self.page
    }
    /// level10:466 skips Title on the first meeting. Only Meet2 raises
    /// CHARM_SLUG, even though Meet has already set metCharmSlug.
    fn unnamed(&self) -> bool {
        self.open() && self.meeting && self.at == 0
    }
    /// Whether another page follows this one, in this conversation or the next of the opening.
    pub fn more(&self) -> bool {
        self.page.is_some_and(|p| {
            p + 1 < TALKS[self.talks[self.at as usize] as usize + 1] || self.at + 1 < self.count
        })
    }
    pub fn consumes_actions(&self) -> bool {
        self.open() || self.release
    }
    /// A tick the conversation is not stepped (its room's module is not loaded): see `sly::Convo::idle`.
    pub fn idle(&mut self, bits: u16) {
        self.previous = bits;
        if bits & ACTIONS == 0 {
            self.release = false;
        }
    }
    pub fn cancel(&mut self) {
        self.page = None;
        self.prompt = false;
        self.meeting = false;
        self.release = self.previous & ACTIONS != 0;
    }
    /// The box goes down. The last page of the meeting opens her shelf: `Meet` has already set
    /// `metCharmSlug`, which is what keeps her `Shop Region` on from here.
    fn finish(&mut self) -> bool {
        let shop = self.meeting;
        self.cancel();
        shop
    }
    /// One tick. `in_range` is whether the hero body is inside her talk box (the wide one while she is unmet:
    /// the caller tests it); `charms_owned` is `charmsOwned`, which `Choice` and `Got Charm?` read.
    #[inline(always)]
    pub fn step(
        &mut self,
        flags: &mut Flags,
        charms_owned: u32,
        scene: usize,
        in_range: bool,
        eligible: bool,
        bits: u16,
    ) -> Event {
        let pressed = bits & !self.previous;
        self.previous = bits;
        if bits & ACTIONS == 0 {
            self.release = false;
        }
        let mut event = Event::default();
        let Some(page) = self.page else {
            self.prompt = eligible && !self.release && in_range && scene == SALUBRA_SCENE;
            if self.prompt && pressed & (UP | DOWN) != 0 {
                if flags.met {
                    let (talk, sets) = choose(flags, charms_owned);
                    if let Some(i) = sets {
                        flags.once[i] = true;
                    }
                    self.talks = [talk, 0, 0];
                    self.count = 1;
                    self.meeting = false;
                } else {
                    // `Meet` sets metCharmSlug as it is entered; `Got Charm?` picks the third.
                    flags.met = true;
                    let third = if charms_owned > 0 { MEET_3A } else { MEET_3B };
                    self.talks = [MEET, MEET_2, third];
                    self.count = 3;
                    self.meeting = true;
                }
                self.at = 0;
                self.page = Some(TALKS[self.talks[0] as usize]);
                self.prompt = false;
                event.opened = Some(self.talks[0]);
            }
            return event;
        };
        if scene != SALUBRA_SCENE {
            self.cancel();
        } else if pressed & page_buttons::CONTINUE != 0 {
            let talk = self.talks[self.at as usize] as usize;
            if page + 1 < TALKS[talk + 1] {
                self.page = Some(page + 1);
            } else if self.at + 1 < self.count {
                self.at += 1;
                self.page = Some(TALKS[self.talks[self.at as usize] as usize]);
            } else {
                event.shop = self.finish();
            }
        }
        event
    }
}

/// One page's lines out of the text tables, into `out`; returns how many.
#[inline(always)]
pub fn page_lines(page: u8, out: &mut [&'static str; MAX_LINES]) -> usize {
    let first = SALUBRA_PAGES[page as usize] as usize;
    let last = SALUBRA_PAGES[page as usize + 1] as usize;
    let mut n = 0;
    while n < last - first && n < MAX_LINES {
        let (a, b) = (SALUBRA_LINES[first + n] as usize, SALUBRA_LINES[first + n + 1] as usize);
        // The cook writes printable ASCII only (host/npc_dialogue.py `_quote`'s rule).
        out[n] = unsafe { core::str::from_utf8_unchecked(&SALUBRA_TEXT[a..b]) };
        n += 1;
    }
    n
}

/// The guest half: the one conversation, its telemetry and the drawing. `tick` and `prepare` are in the `shop` room
/// module; the rest is resident and touches none of the module's tables.
#[cfg(not(test))]
mod live {
    use super::*;
    use crate::player_data::{self as pd, MET_CHARM_SLUG, SALUBRA_CONVO_COMBO};
    static mut CONVO: Convo = Convo::new();
    /// Conversations opened, for routes.
    #[no_mangle]
    pub static mut HK_SALUBRA_TALKS: u32 = 0;
    /// The conversation up, plus one (`MEET` is 1); 0 closed.
    #[no_mangle]
    pub static mut HK_SALUBRA_TALK: u32 = 0;
    /// The page up, plus one; 0 closed.
    #[no_mangle]
    pub static mut HK_SALUBRA_PAGE: u32 = 0;
    pub fn prompting() -> bool {
        unsafe { (*(&raw const CONVO)).prompt }
    }
    pub fn open() -> bool {
        unsafe { (*(&raw const CONVO)).open() }
    }
    pub fn consumes_actions() -> bool {
        unsafe { (*(&raw const CONVO)).consumes_actions() }
    }
    pub fn idle(bits: u16) {
        unsafe { (*(&raw mut CONVO)).idle(bits) }
    }
    pub fn cancel() {
        unsafe {
            (*(&raw mut CONVO)).cancel();
            HK_SALUBRA_PAGE = 0;
            HK_SALUBRA_TALK = 0;
        }
    }
    pub fn speaking() -> Option<u32> {
        open().then_some(SALUBRA_SOURCE)
    }
    pub fn unnamed() -> bool {
        unsafe { (*(&raw const CONVO)).unnamed() }
    }
    pub fn owns(source: u32) -> bool {
        source == SALUBRA_SOURCE
    }
    /// One tick. `body` is the hero body; `in_range` whether it is inside her cooked talk trigger, which is her
    /// box once she is met (`Met?` widens it only while she is not).
    #[inline(never)]
    pub fn tick(scene: usize, body: [i32; 4], in_range: bool, eligible: bool, bits: u16) {
        let convo = unsafe { &mut *(&raw mut CONVO) };
        let store = pd::store();
        let mut flags = Flags {
            met: store.flag(MET_CHARM_SLUG),
            once: [0, 1, 2].map(|i| store.flag(SALUBRA_CONVO_COMBO + i)),
        };
        let w = SALUBRA_WIDE;
        let in_range = if flags.met {
            in_range
        } else {
            w[0] <= body[2] && w[2] >= body[0] && w[1] <= body[3] && w[3] >= body[1]
        };
        let charms_owned = crate::shop::charms_owned(crate::charms::state());
        if convo.page().is_some() {
            crate::dialogue::speech_input(&mut convo.previous, bits);
        }
        let event = convo.step(&mut flags, charms_owned, scene, in_range, eligible, bits);
        store.put(MET_CHARM_SLUG, flags.met);
        for (i, &said) in flags.once.iter().enumerate() {
            store.put(SALUBRA_CONVO_COMBO + i, said);
        }
        if let Some(talk) = event.opened {
            crate::audio::ui_confirm();
            unsafe {
                HK_SALUBRA_TALKS += 1;
            }
            use crate::scene_sfx::{voice, SALUBRA_TALK, SALUBRA_TALK_02, SALUBRA_TALK_03, SALUBRA_TALK_04};
            // `Meet` plays `Salubra_Talk`, `Generic` `Salubra_Talk_04`, the one-time lines one of three.
            match talk {
                MEET => voice(&[SALUBRA_TALK]),
                GENERIC => voice(&[SALUBRA_TALK_04]),
                _ => voice(&[SALUBRA_TALK, SALUBRA_TALK_02, SALUBRA_TALK_03]),
            }
        }
        if event.shop {
            crate::shop::request_shelf();
        }
        unsafe {
            HK_SALUBRA_PAGE = convo.page().map_or(0, |p| u32::from(p) + 1);
            HK_SALUBRA_TALK = if convo.open() { u32::from(convo.talks[convo.at as usize]) + 1 } else { 0 };
        }
    }
    /// Compose the panel or the prompt label. False when there is nothing of hers to draw.
    #[inline(never)]
    pub fn prepare(camera: (i32, i32)) -> bool {
        use crate::dialogue::{panel_lines, panel_prompt};
        let convo = unsafe { &*(&raw const CONVO) };
        if let Some(page) = convo.page() {
            let mut lines = [""; MAX_LINES];
            let n = page_lines(page, &mut lines);
            panel_lines(&lines[..n], convo.more());
            return true;
        }
        if !convo.prompt {
            return false;
        }
        panel_prompt(camera, SALUBRA_MARKER, SALUBRA_LABEL);
        true
    }
}
#[cfg(not(test))]
pub use live::*;

#[cfg(test)]
mod tests {
    const CIRCLE: u16 = 0x2000;
    const CROSS: u16 = 0x4000;
    use super::*;
    fn press(c: &mut Convo, flags: &mut Flags, charms: u32, bits: u16) -> Event {
        let e = c.step(flags, charms, SALUBRA_SCENE, true, true, bits);
        c.step(flags, charms, SALUBRA_SCENE, true, true, 0);
        e
    }
    #[test]
    fn choice_follows_the_charm_bounds_and_says_each_once_line_once() {
        let mut flags = Flags { met: true, once: [false; 3] };
        assert_eq!(choose(&flags, 0), (GENERIC, None));
        assert_eq!(choose(&flags, CHOICE_BOUNDS[0]), (ONCE, Some(0)));
        flags.once[0] = true;
        assert_eq!(choose(&flags, CHOICE_BOUNDS[1] - 1), (GENERIC, None));
        assert_eq!(choose(&flags, CHOICE_BOUNDS[1]), (ONCE + 1, Some(1)));
        flags.once[1] = true;
        assert_eq!(choose(&flags, CHOICE_BOUNDS[2]), (ONCE + 2, Some(2)));
        flags.once[2] = true;
        assert_eq!(choose(&flags, 40), (GENERIC, None));
    }
    #[test]
    fn the_meeting_sets_met_runs_three_conversations_and_ends_at_the_shelf() {
        for (charms, third) in [(0, MEET_3B), (1, MEET_3A)] {
            let mut c = Convo::new();
            let mut flags = Flags::default();
            let e = press(&mut c, &mut flags, charms, UP);
            assert_eq!(e.opened, Some(MEET));
            assert!(flags.met, "Meet sets metCharmSlug as it is entered");
            assert!(c.unnamed());
            let mut seen = [c.talks[c.at as usize]; 1].to_vec();
            let mut shop = false;
            for _ in 0..32 {
                let e = press(&mut c, &mut flags, charms, if charms == 0 { CIRCLE } else { CROSS });
                shop |= e.shop;
                if !c.open() {
                    break;
                }
                let talk = c.talks[c.at as usize];
                assert_eq!(c.unnamed(), talk == MEET);
                if seen.last() != Some(&talk) {
                    seen.push(talk);
                }
            }
            assert_eq!(seen, [MEET, MEET_2, third]);
            assert!(shop && !c.open(), "To Shop opens the shelf");
            assert!(!c.unnamed());
        }
    }
    #[test]
    fn leaving_during_the_meeting_does_not_request_a_shelf_in_another_room() {
        let mut c = Convo::new();
        let mut flags = Flags::default();
        assert_eq!(press(&mut c, &mut flags, 0, DOWN).opened, Some(MEET));
        let e = c.step(&mut flags, 0, SALUBRA_SCENE + 1, false, false, 0);
        assert!(!e.shop && !c.open());
    }
    #[test]
    fn a_met_talk_ends_without_the_shelf_and_circle_advances() {
        let mut c = Convo::new();
        let mut flags = Flags { met: true, once: [false; 3] };
        assert_eq!(press(&mut c, &mut flags, 0, UP).opened, Some(GENERIC));
        assert!(!c.unnamed());
        for page in TALKS[GENERIC as usize]..TALKS[GENERIC as usize + 1] {
            assert_eq!(c.page, Some(page));
            assert!(!press(&mut c, &mut flags, 0, CIRCLE).shop);
        }
        assert!(!c.open());
        assert_eq!(press(&mut c, &mut flags, 1, UP).opened, Some(ONCE));
        assert!(flags.once[0]);
    }
}
