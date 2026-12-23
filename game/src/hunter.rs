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
//! Fresh dialogue presses advance one page. The tick and the panel ride in the `npc_rooms` room module
//! his room carries.
//!
//! His eyes open as the Knight enters the `Appear Region` (`Hunter Control`), and the first time he roars and holds the
//! Knight for it (`Start Roar`, `End Effect`; hunterRoared). `Spit` shakes the eyes.
//!
//! Not reproduced: `Completed`'s reward (hunterRewardOffered and the Hunter's Mark): the first part's entries cannot
//! reach the total (146), so `Completed` speaks as All Entries would.
use crate::journal::{counts, ENTRIES_TOTAL, HUNTER_APPEAR, HUNTER_CONVOS, HUNTER_LABEL, HUNTER_MARKER, HUNTER_SCENE, HUNTER_SOURCE, HUNTER_THRESHOLDS};
use crate::player_data::{self as pd, HAS_JOURNAL, HUNTER_ROARED, MET_HUNTER};

const UP: u16 = 0x10;
const DOWN: u16 = 0x40;
#[path = "page_buttons.rs"]
mod page_buttons;
const ACTIONS: u16 = UP | DOWN | page_buttons::CONTINUE;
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
    scene: usize,
    /// The conversation (`HUNTER_CONVOS` row) and the page up, or None.
    up: Option<(u8, u8)>,
    pub prompt: bool,
    previous: u16,
    release: bool,
}
impl Convo {
    pub const fn new() -> Self {
        Self { scene: usize::MAX, up: None, prompt: false, previous: 0, release: false }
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
            if self.prompt && pressed & (UP | DOWN) != 0 {
                let picked = choice(*met, counted.0, counted.1);
                // `Meet` writes metHunter as it is entered, before its line is spoken.
                *met = true;
                self.up = Some((picked as u8, 0));
                self.prompt = false;
                return true;
            }
            return false;
        };
        if scene != HUNTER_SCENE {
            self.cancel();
        } else if pressed & page_buttons::CONTINUE != 0 {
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
    /// Ticks since his eyes opened this visit, 0 before.
    static mut SEEN: u16 = 0;
    /// Ticks the roar still holds the Knight, and the Spit still shakes the eyes.
    static mut ROAR: u8 = 0;
    static mut SHAKE: u8 = 0;
    /// `Start Roar` 2 s and `End Effect` 0.3 s; `Spit`'s iTweenShakePosition 0.6 s; `Eyes Open` 9 frames at 20 a second.
    const ROAR_TICKS: u8 = 138;
    const SHAKE_TICKS: u8 = 36;
    const OPEN_TICKS: u16 = 27;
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
        unsafe { ROAR != 0 || (*(&raw const CONVO)).open() }
    }
    pub fn consumes_actions() -> bool {
        unsafe { ROAR != 0 || (*(&raw const CONVO)).consumes_actions() }
    }
    pub fn enter_scene() {
        unsafe { (SEEN, ROAR, SHAKE) = (0, 0, 0) };
    }
    /// Nothing shows in the dark until his eyes open.
    pub fn hidden(source: u32) -> bool {
        source == HUNTER_SOURCE && unsafe { (*(&raw const CONVO)).scene == HUNTER_SCENE && SEEN == 0 }
    }
    /// How far the Spit has his eyes off their place (Q16): 0.4 units, falling to nothing.
    pub fn shake(source: u32) -> [i32; 2] {
        let left = i32::from(unsafe { SHAKE });
        if left == 0 || source != HUNTER_SOURCE {
            return [0; 2];
        }
        let reach = 26214 * left / i32::from(SHAKE_TICKS);
        [if left & 2 == 0 { reach } else { -reach }, if left & 4 == 0 { reach } else { -reach }]
    }
    /// `Hunter Control`, one tick. `body` is the hero body.
    fn appear(scene: usize, body: [i32; 4]) {
        use crate::{npc_pose as pose, scene_sfx as sfx};
        unsafe {
            ROAR = ROAR.saturating_sub(1);
            SHAKE = SHAKE.saturating_sub(1);
            if scene != HUNTER_SCENE {
                return;
            }
            if SEEN == 0 {
                let a = HUNTER_APPEAR;
                if a[0] > body[2] || a[2] < body[0] || a[1] > body[3] || a[3] < body[1] {
                    return;
                }
                pose::play_role(HUNTER_SOURCE, pose::ENTER);
                if !pd::store().flag(HUNTER_ROARED) {
                    pd::store().put(HUNTER_ROARED, true);
                    ROAR = ROAR_TICKS;
                    sfx::play(sfx::MAWLEK_SCREAM);
                }
            }
            if ROAR > 18 && ROAR % 30 == 17 {
                crate::camera::request(crate::camera::Shake::Small);
            }
            SEEN = SEEN.saturating_add(1);
            if SEEN == OPEN_TICKS {
                pose::play(HUNTER_SOURCE, 0, false);
            }
        }
    }
    pub fn cancel() {
        unsafe {
            (*(&raw mut CONVO)).cancel();
            HK_HUNTER_CONVO = 0;
        }
    }
    pub fn speaking() -> Option<u32> {
        unsafe { (*(&raw const CONVO)).open() }.then_some(HUNTER_SOURCE)
    }
    pub fn owns(source: u32) -> bool {
        source == HUNTER_SOURCE
    }
    /// metHunter with `Spit` behind it: the Journal's shiny is out (pickups.rs `after_hunter`).
    pub fn spat() -> bool {
        pd::store().flag(MET_HUNTER) && unsafe { !(*(&raw const CONVO)).meeting() }
    }
    /// One tick. His room carries the `npc_rooms` module (host/code_modules.py), which holds the work; elsewhere only
    /// the roar and the shake run down.
    #[inline(always)]
    pub fn tick(scene: usize, body: [i32; 4], in_range: bool, eligible: bool, bits: u16) {
        if crate::modules::loaded(crate::modules::NPC_ROOMS) {
            tick_here(scene, body, in_range, eligible, bits);
        } else {
            unsafe {
                ROAR = ROAR.saturating_sub(1);
                SHAKE = SHAKE.saturating_sub(1);
            }
        }
    }
    #[inline(never)]
    #[cfg_attr(not(test), optimize(size))]
    fn tick_here(scene: usize, body: [i32; 4], in_range: bool, eligible: bool, bits: u16) {
        appear(scene, body);
        let eligible = eligible && unsafe { ROAR == 0 };
        let convo = unsafe { &mut *(&raw mut CONVO) };
        convo.scene = scene;
        let meeting = convo.meeting();
        let store = pd::store();
        let mut met = store.flag(MET_HUNTER);
        if convo.up.is_some() {
            crate::dialogue::speech_input(&mut convo.previous, bits);
        }
        let opened = convo.step(&mut met, store.flag(HAS_JOURNAL), counts(store), scene, in_range, eligible, bits);
        store.put(MET_HUNTER, met);
        unsafe {
            HK_HUNTER_TALKS += u32::from(opened);
            HK_HUNTER_CONVO = convo.up.map_or(0, |(c, _)| u32::from(c) + 1);
        }
        use crate::scene_sfx as sfx;
        if opened {
            crate::audio::ui_confirm();
            let talk = convo.up.map_or(0, |(c, _)| usize::from(c));
            const VOICES: [sfx::Sfx; 5] =
                [sfx::HUNTER_TALK_01, sfx::HUNTER_TALK_03, sfx::HUNTER_TALK_04, sfx::HUNTER_TALK_01, sfx::HUNTER_TALK_02];
            sfx::voice_one(VOICES[talk]);
            if talk == MEET {
                // `Meet`: TransitionToAudioSnapshot `Silent` over 2 s (the Music mixer's, level137 4367), and the
                // room's `Music Region` destroyed, so the music stays out until the scene loads again.
                crate::music::drop_regions(120);
            }
        }
        if meeting && !convo.meeting() {
            // `Spit`: the Journal comes out of the dark.
            unsafe { SHAKE = SHAKE_TICKS };
            sfx::play(sfx::MAWLEK_SPIT);
        }
    }
    /// Compose the panel or the prompt label. False when there is nothing of his to draw.
    #[inline(always)]
    pub fn prepare(camera: (i32, i32)) -> bool {
        crate::modules::loaded(crate::modules::NPC_ROOMS) && prepare_here(camera)
    }
    #[inline(never)]
    #[cfg_attr(not(test), optimize(size))]
    fn prepare_here(camera: (i32, i32)) -> bool {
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
    fn journal_meeting_stays_active_until_the_last_page() {
        let mut c = Convo::new();
        let mut met = false;
        assert!(c.step(&mut met, false, (0, 0), HUNTER_SCENE, true, true, DOWN));
        assert!(met);
        for page in 0..HUNTER_CONVOS[MEET].len() {
            assert_eq!(c.up, Some((MEET as u8, page as u8)));
            c.step(&mut met, false, (0, 0), HUNTER_SCENE, true, true, 0);
            for _ in 0..3 {
                c.step(&mut met, false, (0, 0), HUNTER_SCENE, true, true, 0x2000);
            }
        }
        assert!(!c.open() && c.consumes_actions());
        c.step(&mut met, false, (0, 0), HUNTER_SCENE, true, true, 0);
        assert!(!c.consumes_actions());
        assert!(!c.step(&mut met, false, (0, 0), HUNTER_SCENE, true, true, UP));
    }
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
