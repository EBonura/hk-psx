//! The Hunter in Fungus1_08 (`Hunter Eyes`), who hands over the Hunter's Journal (host/journal.py reads and asserts
//! the FSMs this follows).
//!
//! `Conversation Control`'s `Convo Choice`: while metHunter is unset it is MEET: `Meet` sets metHunter as it is
//! entered and speaks HUNTER_MEET, and when the box closes `Spit` activates the Journal's `Shiny Item` and turns
//! his talk trigger off (`SetCollider` false). `Check Journal Placement` does the same on a later load while
//! metHunter holds and hasJournal does not, and `Reactivate After Journal Collected` turns the trigger back on with
//! `SHINY ITEM GET`. Once met, `CountJournalEntries` decides: notes at the total, COMPLETED; entries at the total,
//! ALL ENTRIES; fewer than the first threshold, CONVO 1; the second, CONVO 2; else CONVO 3.
//!
//! The panel is the dialogue panel's: X pages on, O closes. The code and text are resident (the module space is
//! full).
//!
//! Not reproduced: his roar the first time he appears (`Hunter Control` `Start Roar`, hunterRoared), his eyes
//! opening (`Eyes Open`), the Spit's shake and sound, his voice, and `Completed`'s reward (hunterRewardOffered and
//! the Hunter's Mark): the first part's entries cannot reach the total (146), so `Completed` speaks as All
//! Entries would.
use crate::journal::{counts, ENTRIES_TOTAL, HUNTER_CONVOS, HUNTER_LABEL, HUNTER_MARKER, HUNTER_SCENE, HUNTER_SOURCE, HUNTER_THRESHOLDS};
use crate::player_data::{self as pd, HAS_JOURNAL, MET_HUNTER};

const UP: u16 = 0x10;
const DOWN: u16 = 0x40;
const CROSS: u16 = 0x4000;
const CIRCLE: u16 = 0x2000;
const SQUARE: u16 = 0x8000;
/// The buttons the conversation owns while it is up.
const ACTIONS: u16 = UP | DOWN | CROSS | CIRCLE | SQUARE;
/// `HUNTER_CONVOS` rows.
const MEET: usize = 0;
const ALL_ENTRIES: usize = 4;

/// `Convo Choice` for a met Hunter: the conversation `CountJournalEntries` picks.
pub fn choice(met: bool, entries: i32, notes: i32) -> usize {
    if !met {
        MEET
    } else if notes >= ENTRIES_TOTAL || entries >= ENTRIES_TOTAL {
        ALL_ENTRIES
    } else if entries < HUNTER_THRESHOLDS.0 {
        1
    } else if entries < HUNTER_THRESHOLDS.1 {
        2
    } else {
        3
    }
}
/// Whether his talk trigger answers: off from `Spit` (or `Check Journal Placement`) until the Journal is taken.
pub fn talkable(met: bool, has_journal: bool) -> bool {
    !met || has_journal
}

pub struct Convo {
    /// The conversation (`HUNTER_CONVOS` row) and the page up, or None.
    up: Option<(u8, u8)>,
    pub prompt: bool,
    previous: u16,
    release: bool,
}
impl Convo {
    pub const fn new() -> Self {
        Self { up: None, prompt: false, previous: 0, release: false }
    }
    pub fn open(&self) -> bool {
        self.up.is_some()
    }
    pub fn consumes_actions(&self) -> bool {
        self.open() || self.release
    }
    pub fn cancel(&mut self) {
        self.up = None;
        self.prompt = false;
        self.release = self.previous & ACTIONS != 0;
    }
    /// The lines up and whether more pages follow.
    pub fn page(&self) -> Option<(&'static [&'static str], bool)> {
        let (convo, page) = self.up?;
        let pages = HUNTER_CONVOS[usize::from(convo)];
        Some((pages[usize::from(page)], usize::from(page) + 1 < pages.len()))
    }
    /// Whether the Meet conversation is up: `Spit` has not run yet.
    pub fn meeting(&self) -> bool {
        self.up.is_some_and(|(c, _)| usize::from(c) == MEET)
    }
    /// One tick. `in_range` is whether the hero body is inside his talk trigger in `scene`.
    pub fn step(&mut self, met: &mut bool, has_journal: bool, counted: (i32, i32), scene: usize, in_range: bool,
                eligible: bool, bits: u16) -> bool {
        let pressed = bits & !self.previous;
        self.previous = bits;
        if bits & ACTIONS == 0 {
            self.release = false;
        }
        let Some((convo, page)) = self.up else {
            self.prompt = eligible && !self.release && in_range && scene == HUNTER_SCENE && talkable(*met, has_journal);
            if self.prompt && pressed & UP != 0 {
                let picked = choice(*met, counted.0, counted.1);
                // `Meet` writes metHunter as it is entered, before its line is spoken.
                *met = true;
                self.up = Some((picked as u8, 0));
                self.prompt = false;
                return true;
            }
            return false;
        };
        if scene != HUNTER_SCENE || pressed & CIRCLE != 0 {
            self.cancel();
        } else if pressed & CROSS != 0 {
            if usize::from(page) + 1 < HUNTER_CONVOS[usize::from(convo)].len() {
                self.up = Some((convo, page + 1));
            } else {
                self.cancel();
            }
        }
        false
    }
}

#[cfg(not(test))]
mod live {
    use super::*;
    static mut CONVO: Convo = Convo::new();
    /// Conversations opened, for routes.
    #[no_mangle]
    pub static mut HK_HUNTER_TALKS: u32 = 0;
    /// The conversation up (a `HUNTER_CONVOS` row) plus one, 0 closed.
    #[no_mangle]
    pub static mut HK_HUNTER_CONVO: u32 = 0;
    pub fn prompting() -> bool {
        unsafe { (*(&raw const CONVO)).prompt }
    }
    pub fn open() -> bool {
        unsafe { (*(&raw const CONVO)).open() }
    }
    pub fn consumes_actions() -> bool {
        unsafe { (*(&raw const CONVO)).consumes_actions() }
    }
    pub fn cancel() {
        unsafe {
            (*(&raw mut CONVO)).cancel();
            HK_HUNTER_CONVO = 0;
        }
    }
    pub fn speaking() -> Option<u32> {
        open().then_some(HUNTER_SOURCE)
    }
    pub fn owns(source: u32) -> bool {
        source == HUNTER_SOURCE
    }
    /// metHunter with `Spit` behind it: the Journal's shiny is out (pickups.rs `after_hunter`).
    pub fn spat() -> bool {
        pd::store().flag(MET_HUNTER) && unsafe { !(*(&raw const CONVO)).meeting() }
    }
    /// One tick.
    #[inline(never)]
    pub fn tick(scene: usize, in_range: bool, eligible: bool, bits: u16) {
        let convo = unsafe { &mut *(&raw mut CONVO) };
        let store = pd::store();
        let mut met = store.flag(MET_HUNTER);
        let opened = convo.step(&mut met, store.flag(HAS_JOURNAL), counts(store), scene, in_range, eligible, bits);
        store.put(MET_HUNTER, met);
        unsafe {
            HK_HUNTER_TALKS += u32::from(opened);
            HK_HUNTER_CONVO = convo.up.map_or(0, |(c, _)| u32::from(c) + 1);
        }
        if opened {
            crate::audio::ui_confirm();
        }
    }
    /// Compose the panel or the prompt label. False when there is nothing of his to draw.
    #[inline(never)]
    pub fn prepare(camera: (i32, i32)) -> bool {
        let convo = unsafe { &*(&raw const CONVO) };
        if let Some((lines, more)) = convo.page() {
            crate::dialogue::panel_lines(lines, more);
            return true;
        }
        if !convo.prompt {
            return false;
        }
        crate::dialogue::panel_prompt(camera, HUNTER_MARKER, HUNTER_LABEL);
        true
    }
}
#[cfg(not(test))]
pub use live::*;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn convo_choice_follows_the_counts() {
        assert_eq!(choice(false, 0, 0), MEET);
        assert_eq!(choice(true, 0, 0), 1);
        assert_eq!(choice(true, HUNTER_THRESHOLDS.0, 0), 2);
        assert_eq!(choice(true, HUNTER_THRESHOLDS.1, 0), 3);
        assert_eq!(choice(true, ENTRIES_TOTAL, 0), ALL_ENTRIES);
        assert!(talkable(false, false) && !talkable(true, false) && talkable(true, true));
    }
}
