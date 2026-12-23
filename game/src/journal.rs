//! The Hunter's Journal: the kills it records and its page in the inventory (host/journal.py reads both out of
//! the install and documents the source).
//!
//! A kill is `EnemyDeathEffects.RecordKillForJournal`: the first sets `killed<Name>` and `newData<Name>`, every
//! kill takes one off `kills<Name>` while it is above zero, and the one that reaches zero sets `newData<Name>`
//! again. The port keeps those as bits and bytes per name slot in PlayerData (`player_data::PORT_JOURNAL_*`), the
//! kills as the count taken off the new-save value so that an untouched name costs a save record nothing.
//! `CountJournalEntries`' entries and notes are derived (`counts`), as the source recounts them before reading.
//!
//! The page is `Enemy List`'s `Item List Control`, an immediate pane beside the charm board (pause.rs switches
//! panes): the killed entries in list order, the cursor on the first new one or on `lastJournalItem`, and the
//! chosen entry's portrait, name, description, then its notes once its kills are done or `KILL_COUNT_1 <n>
//! KILL_COUNT_2` until then. Choosing an entry clears its `newData` (`JournalEntryStats.Update`).
//!
//! The portraits are linked 4bpp images (data/journal.rs `PORTRAIT_ART`, run-length coded per portrait by
//! game/build.rs, at most 48 texels square) that reach VRAM
//! through one animation slot, only the chosen one, as the charm icons do. Their palette borrows the charm icons'
//! first CLUT row while the page is up: the board is not drawn then, and `give_back_clut` restores its palettes
//! before the board draws again (`charms::panel`).
//!
//! The journal update message (`ShowJournalUpdateMsg`, `msg_show` below, drawn by hud_msg.rs) shows its text,
//! its backboard, sound and book animation (`Journal Half` / `Journal Full` and their `Down` clips).
//!
//! Not reproduced: the list's new dot and completed frame as
//! the source draws them (a lit notch circle and the Hunter's mark colour stand in), the page's own backdrop (the
//! charm board's is used).
use crate::player_data::{
    self as pd, PlayerData, HAS_JOURNAL, JOURNAL_NAMES, LAST_JOURNAL_ITEM, PORT_JOURNAL_KILLED,
    PORT_JOURNAL_KILLS, PORT_JOURNAL_NEW,
};

/// One name slot: the playerDataName's index among the source list's distinct names (the bank's byte,
/// `ActorPlacement::journal`), and `kills<Name>` and `killed<Name>` on a new save (`SetupNewPlayerData` starts
/// the Crawlid killed with no kills to go).
pub struct Name {
    pub original: u8,
    pub target: u8,
    pub killed: bool,
}
/// One entry of the page, in list order.
pub struct Entry {
    /// Its name slot: two entries may share one (the Hollow Shade's is the Crawlid's).
    pub name: u8,
    pub title: &'static str,
    /// `DESC_` and `NOTE_`, wrapped to the page's right-hand column.
    pub desc: &'static [&'static str],
    pub notes: &'static [&'static str],
    /// Offset into `PORTRAIT_ART`, width and height.
    pub portrait: (u32, u8, u8),
}
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../data/journal.rs"));
const _: () = assert!(NAME_COUNT <= JOURNAL_NAMES && ENTRY_COUNT < 255);
const _: () = assert!(PORTRAIT_PALETTES.len() == ENTRY_COUNT * 32);
#[cfg(not(test))]
const _: () = assert!(PAGE_GLYPHS <= crate::dialogue::CAP, "the page's busiest frame outgrows the panel packets");

fn bit(pd: &PlayerData, base: usize, slot: usize) -> bool {
    pd.get(base + slot / 32) as u32 & (1 << (slot % 32)) != 0
}
fn put_bit(pd: &mut PlayerData, base: usize, slot: usize, on: bool) {
    let word = pd.get(base + slot / 32) as u32;
    let mask = 1u32 << (slot % 32);
    pd.set(base + slot / 32, (if on { word | mask } else { word & !mask }) as i32);
}
fn taken(pd: &PlayerData, slot: usize) -> u8 {
    (pd.get(PORT_JOURNAL_KILLS + slot / 4) as u32 >> (slot % 4 * 8)) as u8
}
/// `killed<Name>`. The bit holds where it differs from the new-save value, so a record leaves an untouched name out.
pub fn killed(pd: &PlayerData, slot: usize) -> bool {
    bit(pd, PORT_JOURNAL_KILLED, slot) != NAMES[slot].killed
}
/// `newData<Name>`.
pub fn new_data(pd: &PlayerData, slot: usize) -> bool {
    bit(pd, PORT_JOURNAL_NEW, slot)
}
/// `kills<Name>`: what is left to kill before the notes.
pub fn kills_left(pd: &PlayerData, slot: usize) -> u8 {
    NAMES[slot].target.saturating_sub(taken(pd, slot))
}
/// The name slot of a bank journal byte, if the port keeps that name.
pub fn slot_of(original: u8) -> Option<usize> {
    NAMES.iter().position(|n| n.original == original)
}
/// JournalList.UpdateEnemyList prefers lastNewJournalDataField while that
/// name is still new. Save the name slot plus one in the spare top byte of
/// the second newData word. Zero means no preference, including fresh cards.
const NEW_TAIL: usize = PORT_JOURNAL_NEW + 1;
const _: () = assert!(JOURNAL_NAMES <= 56);
/// Kills recorded, for routes.
#[no_mangle]
pub static mut HK_JOURNAL_KILLS: u32 = 0;
/// The name slot of the last kill recorded, plus one; 0 none.
#[no_mangle]
pub static mut HK_JOURNAL_LAST: u32 = 0;
/// The page: the chosen row plus one while it is up (0 closed, and 0 with nothing listed), the entries listed, and
/// the chosen entry's index in the cooked table plus one.
#[no_mangle]
pub static mut HK_JOURNAL_PAGE: u32 = 0;
#[no_mangle]
pub static mut HK_JOURNAL_LISTED: u32 = 0;
#[no_mangle]
pub static mut HK_JOURNAL_ENTRY: u32 = 0;
/// 1 while the page is up.
#[no_mangle]
pub static mut HK_JOURNAL_OPEN: u32 = 0;

/// Record a kill under the slot's original rules, including ScuttlerControl's ownership check.
/// MSG_FULL when the kill brought `kills<Name>` to zero, MSG_HALF when it was the name's first, else MSG_NONE.
pub fn record(pd: &mut PlayerData, slot: usize) -> u8 {
    // ScuttlerControl.Hit gates all three fields on hasJournal and sets
    // newData on every hit. EnemyDeathEffects counts before acquisition.
    let lifeseed = NAMES[slot].original == LIFESEED_ORIGINAL;
    if lifeseed && !pd.flag(HAS_JOURNAL) {
        return MSG_NONE;
    }
    let mut shown = MSG_NONE;
    if !killed(pd, slot) {
        shown = MSG_HALF;
        put_bit(pd, PORT_JOURNAL_KILLED, slot, !NAMES[slot].killed);
    }
    if kills_left(pd, slot) > 0 {
        let word = pd.get(PORT_JOURNAL_KILLS + slot / 4) as u32 + (1 << (slot % 4 * 8));
        pd.set(PORT_JOURNAL_KILLS + slot / 4, word as i32);
        if kills_left(pd, slot) == 0 {
            shown = MSG_FULL;
        }
    }
    if shown != MSG_NONE || lifeseed {
        put_bit(pd, PORT_JOURNAL_NEW, slot, true);
        pd.set(NEW_TAIL, (pd.get(NEW_TAIL) & 0x00ff_ffff) | (((slot + 1) as i32) << 24));
    }
    shown
}

pub const MSG_NONE: u8 = 0;
pub const MSG_HALF: u8 = 1;
pub const MSG_FULL: u8 = 2;
/// `Unseen` and `Seen` waits (4.25 s and 3 s), from `Up` on.
const MSG_HOLD: [u16; 2] = [255, 180];
/// The `Text` child's anchored x (4.28 units), at 14 px a unit, and at 0.8 of that once seen.
const MSG_TEXT_DX: [i16; 2] = [60, 48];

/// `ShowJournalUpdateMsg(full)`: the message starts over even if it is up (`SetActive(false)` then `true`). `Full`
/// and `Half` set seenHunterMsg and seenJournalMsg after testing them, so only the first of each is the large one.
#[cfg(not(test))]
fn msg_show(full: bool) {
    let seen = if full { pd::SEEN_HUNTER_MSG } else { pd::SEEN_JOURNAL_MSG };
    let store = pd::store();
    let was = usize::from(store.flag(seen));
    store.put(seen, true);
    // `Init`: one NextFrameEvent, then `Full` or `Half` and `Seen` or `Unseen` straight into `Up`.
    crate::hud_msg::show(
        crate::hud_msg::CORNER,
        crate::hud_msg::corner(
            if full { NOTIFICATION.1 } else { NOTIFICATION.0 },
            MSG_TEXT_DX[was],
            MSG_HOLD[was],
            crate::hud_msg::book_board(full, was == 1),
        ),
        1,
    );
    // `Full` / `Half`: AudioPlaySimple Hunter_Journal_Long / Hunter_Journal_Short.
    crate::scene_sfx::voice_one(if full {
        crate::scene_sfx::HUNTER_JOURNAL_LONG
    } else {
        crate::scene_sfx::HUNTER_JOURNAL_SHORT
    });
}
/// A death named by the bank, Hornet's fight or a struck Lifeseed.
#[inline(never)]
#[cfg(not(test))]
// At size (dev 8 MiB fit, 12-06): on a kill.
#[cfg_attr(not(test), optimize(size))]
pub fn record_kill(original: u8) {
    if let Some(slot) = slot_of(original) {
        let shown = record(pd::store(), slot);
        if shown != MSG_NONE && pd::store().flag(HAS_JOURNAL) {
            msg_show(shown == MSG_FULL);
        }
        unsafe {
            HK_JOURNAL_KILLS = HK_JOURNAL_KILLS.wrapping_add(1);
            HK_JOURNAL_LAST = slot as u32 + 1;
        }
    }
}
/// Greenpath's Hornet, whose fight records her own death.
#[cfg(not(test))]
pub fn record_hornet() {
    if (HORNET as usize) < NAME_COUNT {
        record_kill(NAMES[HORNET as usize].original);
    }
}
/// `CountJournalEntries` over the port's entries: (entries completed, notes completed). It weighs a name once per
/// entry that carries it, as the source's does (`killedCrawler` counts twice).
pub fn counts(pd: &PlayerData) -> (i32, i32) {
    let (mut entries, mut notes) = (0, 0);
    for e in ENTRIES.iter() {
        let slot = e.name as usize;
        entries += i32::from(killed(pd, slot));
        notes += i32::from(killed(pd, slot) && kills_left(pd, slot) == 0);
    }
    (entries, notes)
}

pub const UP: u16 = 0x10;
pub const RIGHT: u16 = 0x20;
pub const DOWN: u16 = 0x40;
pub const LEFT: u16 = 0x80;
#[path = "journal_buttons.rs"]
mod buttons;
pub use buttons::{PAGE_UP, PAGE_DOWN, stick_page};
pub const CIRCLE: u16 = 0x2000;
pub const CROSS: u16 = 0x4000;
/// What a step asks of the pause screen.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Step {
    Stay,
    /// Circle: the inventory closes.
    Close,
    /// `Move Pane L` / `Move Pane R`.
    Pane,
}
/// The page's state: the listed entries (killed ones, list order), the cursor and whether it rests on an arrow.
pub struct Pane {
    pub open: bool,
    list: [u8; ENTRY_COUNT],
    count: u8,
    pub cursor: u8,
    repeat_delay: u8,
    repeats: u8,
    /// `Arrow L` / `Arrow R`: Left or Right from the list moves onto the pane arrow, and the same press again (or
    /// X) changes pane; the other way returns to the list (`Back to Mid`).
    pub arrow: i8,
}
impl Pane {
    pub const fn new() -> Self {
        Self { open: false, list: [0; ENTRY_COUNT], count: 0, cursor: 0, arrow: 0, repeat_delay: 0, repeats: 0 }
    }
    /// `UpdateEnemyList` and `New Item?`: list the killed entries; the cursor goes to the first new one (the last
    /// name set new first), else to `lastJournalItem`.
    pub fn enter(&mut self, pd: &mut PlayerData) {
        self.open = true;
        self.arrow = 0;
        self.count = 0;
        self.repeat_delay = 0;
        self.repeats = 0;
        let mut first_new = None;
        let last = ((pd.get(NEW_TAIL) >> 24) as u8).wrapping_sub(1);
        for (i, e) in ENTRIES.iter().enumerate() {
            if !killed(pd, e.name as usize) {
                continue;
            }
            let at = self.count;
            self.list[usize::from(at)] = i as u8;
            self.count += 1;
            if new_data(pd, e.name as usize) && (first_new.is_none() || e.name == last) {
                first_new = Some(at);
            }
        }
        self.cursor = match first_new {
            Some(at) => at,
            None => (pd.get(LAST_JOURNAL_ITEM).max(0) as u8).min(self.count.saturating_sub(1)),
        };
        self.details(pd);
        self.publish();
    }
    fn publish(&self) {
        let chosen = if self.open { self.chosen_index() } else { None };
        unsafe {
            HK_JOURNAL_PAGE = chosen.map_or(0, |_| u32::from(self.cursor) + 1);
            HK_JOURNAL_LISTED = u32::from(self.count);
            HK_JOURNAL_ENTRY = chosen.map_or(0, |i| i as u32 + 1);
            HK_JOURNAL_OPEN = u32::from(self.open);
        }
    }
    /// The pane goes (a pane button, or the pause screen leaving it).
    pub fn close(&mut self) {
        self.open = false;
        self.publish();
    }
    /// The listed entries.
    pub fn listed(&self) -> &[u8] {
        &self.list[..usize::from(self.count)]
    }
    /// The chosen entry, if any is listed.
    pub fn chosen(&self) -> Option<&'static Entry> {
        self.listed().get(usize::from(self.cursor)).map(|&i| &ENTRIES[usize::from(i)])
    }
    fn chosen_index(&self) -> Option<usize> {
        self.listed().get(usize::from(self.cursor)).map(|&i| usize::from(i))
    }
    /// `Get Details`: `lastJournalItem`, and the chosen entry's new mark goes.
    fn details(&self, pd: &mut PlayerData) {
        if let Some(e) = self.chosen() {
            pd.set(LAST_JOURNAL_ITEM, i32::from(self.cursor));
            put_bit(pd, PORT_JOURNAL_NEW, e.name as usize, false);
        }
    }
    /// One edge-triggered step. `Check Up`/`Check Down` stop at the ends of the list.
    #[cfg(test)]
    pub fn step(&mut self, press: u16, pd: &mut PlayerData) -> Step {
        self.input(press, press, pd)
    }

    fn input(&mut self, mut press: u16, bits: u16, pd: &mut PlayerData) -> Step {
        // resources.assets:20564 ui_list_getinput: Still Up/Down waits
        // 0.25 s, then Repeat waits 0.15 s before each selection. Require
        // a new edge after opening a pane or leaving an arrow.
        let held = bits & (UP | DOWN);
        if !matches!(held, UP | DOWN) || self.arrow != 0 || press & (PAGE_UP | PAGE_DOWN) != 0 {
            self.repeat_delay = 0;
        } else if press & held != 0 {
            self.repeat_delay = 15 + 9;
            self.repeats = 0;
        } else if self.repeat_delay != 0 {
            self.repeat_delay -= 1;
            if self.repeat_delay == 0 {
                self.repeat_delay = 9;
                self.repeats = self.repeats.saturating_add(1);
                press |= held;
            }
        }
        let step = self.press(press, pd);
        self.publish();
        step
    }
    fn press(&mut self, press: u16, pd: &mut PlayerData) -> Step {
        if press & CIRCLE != 0 {
            self.open = false;
            return Step::Close;
        }
        let side = i8::from(press & RIGHT != 0) - i8::from(press & LEFT != 0);
        if self.arrow != 0 {
            if side == self.arrow || press & CROSS != 0 {
                self.open = false;
                return Step::Pane;
            }
            if side == -self.arrow {
                self.arrow = 0;
            }
            return Step::Stay;
        }
        if side != 0 {
            self.arrow = side;
            return Step::Stay;
        }
        let before = self.cursor;
        // Enemy List Check inc: after six repeats, move three rows.
        let mut stride = if self.repeats >= 6 && self.repeat_delay != 0 { 3 } else { 1 };
        let direction = match press & (PAGE_UP | PAGE_DOWN) {
            PAGE_UP => { stride = 6; UP }
            PAGE_DOWN => { stride = 6; DOWN }
            0 => press & (UP | DOWN),
            _ => 0,
        };
        if direction == UP {
            self.cursor = self.cursor.saturating_sub(stride);
        } else if direction == DOWN {
            self.cursor = self.cursor.saturating_add(stride).min(self.count.saturating_sub(1));
        }
        if self.cursor != before {
            self.details(pd);
        }
        Step::Stay
    }
}
#[cfg(not(test))]
impl Pane {
    /// `enter` and `step` on the one PlayerData store, for the pause screen.
    pub fn enter_live(&mut self) {
        self.enter(pd::store());
    }
    pub fn step_live(&mut self, press: u16, bits: u16) -> Step {
        self.input(press, bits, pd::store())
    }
}
#[cfg(not(test))]
const _: () = assert!(crate::pause::PANE_BUTTONS == psx_pad::button::L1 | psx_pad::button::R1);
/// Whether the Knight has the journal (the inventory offers its pane).
#[cfg(not(test))]
pub fn owned() -> bool {
    pd::store().flag(HAS_JOURNAL)
}

#[cfg(not(test))]
mod presentation {
    use super::*;
    use crate::dialogue::{panel_number, panel_text, panel_text_gain, panel_width};
    use crate::dialogue_art::DIALOGUE_BOARD_NOTCH_LIT;
    use psx_vram::{upload_bytes, Clut, VramRect};
    /// Animation-cache keys above the charm icons' and below the props'. One portrait a key; the page asks for
    /// the chosen one only.
    pub const KEY_BASE: u16 = crate::charms::KEY_BASE + crate::charms::KEYS as u16;
    pub const KEYS: usize = ENTRY_COUNT + 2;
    static mut BOOK: u8 = u8::MAX;
    const _: () = assert!(KEY_BASE as usize + KEYS <= hk_cache::MAX_KEYS);
    /// The entry whose palette is in the borrowed CLUT row, or none.
    static mut CLUT_FOR: u8 = u8::MAX;
    /// Whether `append_needed` declared the portrait this frame.
    static mut PREPARED: bool = false;
    /// The charm icons' first resident row, borrowed while the page is up.
    fn clut_rect() -> VramRect {
        let (x, y, w, h) = crate::charms::ICON_CLUT_RECT;
        VramRect::new(x, y, w, h)
    }
    /// Portrait `index` in nibble_code.rs's code (game/build.rs `code_linked_art`), for the animation cache's upload
    /// closure: the coded bytes, width and height.
    pub fn coded(index: usize) -> Option<(&'static [u8], u16, u16)> {
        let (_, w, h) = if index >= ENTRY_COUNT {
            (0, 64, 64)
        } else {
            ENTRIES.get(index)?.portrait
        };
        let src = crate::linked_art::coded_tile(&crate::linked_art::PORTRAIT_CODED, &crate::linked_art::PORTRAIT_CODED_AT, index)?;
        Some((src, u16::from(w), u16::from(h)))
    }
    /// The chosen portrait's key, for the frame's working set; nothing unless the page is up.
    #[inline(never)]
    pub fn append_needed(paused: bool, pane: &Pane, needed: &mut [u16], len: &mut usize) {
        unsafe {
            PREPARED = false;
            BOOK = u8::MAX;
        }
        if !paused {
            if let Some(frame) = crate::hud_msg::book() {
                if *len < needed.len() {
                    needed[*len] = KEY_BASE + ENTRY_COUNT as u16 + u16::from(frame >> 4);
                    *len += 1;
                    unsafe { BOOK = frame };
                }
            }
            return;
        }
        let Some(index) = pane.chosen_index().filter(|_| paused && pane.open) else {
            return;
        };
        if *len >= needed.len() {
            return;
        }
        needed[*len] = KEY_BASE + index as u16;
        *len += 1;
        unsafe { PREPARED = true };
    }
    /// The charm icons' palettes back in their row, if the page borrowed it.
    pub fn give_back_clut() {
        unsafe {
            if CLUT_FOR != u8::MAX {
                CLUT_FOR = u8::MAX;
                crate::render::wait_dma_idle();
                crate::charms::upload();
            }
        }
    }
    /// `palette` (32 bytes) in the borrowed row, as `id`'s: an entry, or above them another screen's own.
    #[inline(never)]
    pub(crate) fn borrow_clut(id: u8, palette: &[u8]) -> Clut {
        unsafe {
            if CLUT_FOR != id {
                crate::render::wait_dma_idle();
                upload_bytes(clut_rect(), palette);
                CLUT_FOR = id;
            }
        }
        let (x, y, _, _) = crate::charms::ICON_CLUT_RECT;
        Clut::new(x, y)
    }
    fn portrait(index: usize, x: i16, y: i16) {
        let (_, w, h) = ENTRIES[index].portrait;
        let clut = borrow_clut(index as u8, &PORTRAIT_PALETTES[index * 32..index * 32 + 32]).uv_word() as u32;
        let key = KEY_BASE + index as u16;
        let (u, v) = crate::render::animation_uv(key);
        crate::dialogue::raw_rect(
            x + (PORTRAIT_BOX - i16::from(w)) / 2,
            y + (PORTRAIT_BOX - i16::from(h)) / 2,
            crate::render::animation_tpage_word(key),
            psx_hw::gpu::packet::TEXTURED_RECT | 0x0080_8080,
            u32::from(u) | (u32::from(v) << 8) | (clut << 16),
            u32::from(w) | (u32::from(h) << 16),
        );
    }
    pub fn draw_book() {
        let frame = unsafe { BOOK };
        if frame == u8::MAX { return; }
        let key = KEY_BASE + ENTRY_COUNT as u16 + u16::from(frame >> 4);
        let (u, v) = crate::render::animation_uv(key);
        let u = u32::from(u) + u32::from(frame & 3) * 16;
        let v = u32::from(v) + u32::from((frame >> 2) & 3) * 16;
        let (x, y) = crate::hud_msg::AT;
        let clut = u32::from(Clut::new(320, 481).uv_word());
        crate::dialogue::raw_rect(
            x - 8, y - 8, crate::render::animation_tpage_word(key),
            psx_hw::gpu::packet::TEXTURED_RECT | 0x0080_8080,
            u | (v << 8) | (clut << 16), 16 | (16 << 16),
        );
    }
    /// The page's layout on 320x240: the list on the left, the chosen entry on the right.
    const LIST_X: i16 = 24;
    const LIST_TOP: i16 = 26;
    const LIST_PITCH: i16 = 15;
    const COL_X: i16 = 124;
    const PORTRAIT_BOX: i16 = 48;
    const PORTRAIT_Y: i16 = 8;
    const NAME_Y: i16 = 60;
    const TEXT_TOP: i16 = 78;
    const PITCH: i16 = 13;
    /// The page, as `Item List Control` lays it out: the list (a window that follows the cursor, a lit notch circle
    /// on a new entry), the pane arrows, and the chosen entry's portrait, name, description and notes or kill count.
    // Out of line and at size (dev 8 MiB fit, 12-05): drawn only while the page is up.
    #[inline(never)]
    #[cfg_attr(not(test), optimize(size))]
    pub fn panel(pane: &Pane) {
        let pd = pd::store();
        let rows = pane.listed();
        let first = usize::from(pane.cursor).saturating_sub(LIST_ROWS / 2).min(rows.len().saturating_sub(LIST_ROWS));
        let sel_y = LIST_TOP + (usize::from(pane.cursor) - first) as i16 * LIST_PITCH;
        crate::dialogue::board_backdrop(LIST_X - 8, COL_X - 12, sel_y - 1, LIST_PITCH);
        crate::dialogue::caps_text(LIST_X, 8, HEADING, 0x80);
        let art = crate::dialogue_art::board_prepared();
        for (row, &i) in rows.iter().enumerate().skip(first).take(LIST_ROWS) {
            let e = &ENTRIES[usize::from(i)];
            let y = LIST_TOP + (row - first) as i16 * LIST_PITCH;
            let slot = e.name as usize;
            // The completed frame: the notes are readable.
            let gain = if row == usize::from(pane.cursor) && pane.arrow == 0 { 0x80 } else { 0x60 };
            panel_text_gain(LIST_X, y, e.title, gain);
            if art && new_data(pd, slot) {
                crate::dialogue::board_art_rgb(DIALOGUE_BOARD_NOTCH_LIT, LIST_X - 12, y + 3, (0xd8, 0x90, 0x40));
            }
        }
        // `Arrow L` / `Arrow R`.
        panel_text_gain(4, 112, "<", if pane.arrow < 0 { 0x80 } else { 0x40 });
        panel_text_gain(308, 112, ">", if pane.arrow > 0 { 0x80 } else { 0x40 });
        let Some(index) = pane.chosen_index() else {
            return;
        };
        let e = &ENTRIES[index];
        if unsafe { PREPARED } {
            portrait(index, COL_X + (TEXT_W - PORTRAIT_BOX) / 2, PORTRAIT_Y);
        }
        let centre = COL_X + TEXT_W / 2;
        crate::dialogue::caps_text(centre - crate::dialogue::caps_width(e.title) / 2, NAME_Y, e.title, 0x80);
        let mut y = TEXT_TOP;
        for line in e.desc {
            panel_text(COL_X, y, line);
            y += PITCH;
        }
        y += PITCH / 2;
        let slot = e.name as usize;
        let left = kills_left(pd, slot);
        if left == 0 {
            for line in e.notes {
                panel_text_gain(COL_X, y, line, 0x70);
                y += PITCH;
            }
        } else {
            // `Display Kills`: KILL_COUNT_1, the count, KILL_COUNT_2, joined by spaces.
            let (before, after) = KILL_COUNT;
            panel_text(COL_X, y, before);
            let x = COL_X + panel_width(before) + panel_width(" ");
            panel_number(x, y, u32::from(left));
            let mut digits = [0u8; psx_math::fmt::U32_DEC_MAX];
            let n = psx_math::fmt::u32_dec(&mut digits, u32::from(left));
            let mut x = x + panel_width(n) + panel_width(" ");
            // KILL_COUNT_2 word by word, wrapped to the column.
            for word in hk_sim::ascii::split(after, b' ') {
                let w = panel_width(word);
                if x + w > COL_X + TEXT_W {
                    x = COL_X;
                    y += PITCH;
                }
                panel_text(x, y, word);
                x += w + panel_width(" ");
            }
        }
    }
    /// The right-hand column's width: host/journal.py TEXT_WIDTH.
    const TEXT_W: i16 = 188;
}
#[cfg(not(test))]
pub(crate) use presentation::borrow_clut;
#[cfg(not(test))]
pub use presentation::{append_needed, coded, draw_book, give_back_clut, panel, KEYS, KEY_BASE};

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn spawned_and_placed_baldurs_share_the_same_twenty_kills_even_before_the_hunter() {
        let mut pd = PlayerData::new();
        let slot = slot_of(ROLLER_ORIGINAL).unwrap();
        assert!(ENTRIES.iter().any(|e| e.name as usize == slot && e.title == "Baldur"));
        assert!(!pd.flag(HAS_JOURNAL));
        assert_eq!(record(&mut pd, slot), MSG_HALF);
        assert_eq!(kills_left(&pd, slot), 19);
        pd.put(HAS_JOURNAL, true);
        for _ in 2..20 { assert_eq!(record(&mut pd, slot), MSG_NONE); }
        assert_eq!(record(&mut pd, slot), MSG_FULL);
        assert_eq!(kills_left(&pd, slot), 0);
        assert_eq!(record(&mut pd, slot), MSG_NONE);
    }
    #[test]
    fn a_kill_marks_the_name_and_counts_down_to_the_notes() {
        let mut pd = PlayerData::new();
        let slot = (0..NAME_COUNT).find(|&s| NAMES[s].target > 0 && !NAMES[s].killed).expect("a name with kills");
        let target = NAMES[slot].target;
        assert!(!killed(&pd, slot) && kills_left(&pd, slot) == target);
        // `ShowJournalUpdateMsg`: Half on the first kill, Full on the one that finishes the notes (Full when both).
        assert_eq!(record(&mut pd, slot), if target == 1 { MSG_FULL } else { MSG_HALF });
        assert!(killed(&pd, slot) && new_data(&pd, slot));
        assert_eq!(kills_left(&pd, slot), target - 1);
        put_bit(&mut pd, PORT_JOURNAL_NEW, slot, false);
        for k in 1..target {
            assert_eq!(record(&mut pd, slot), if k == target - 1 { MSG_FULL } else { MSG_NONE });
        }
        assert_eq!(kills_left(&pd, slot), 0);
        assert!(new_data(&pd, slot), "the kill that completes the notes is new data again");
        assert_eq!(record(&mut pd, slot), MSG_NONE);
        assert_eq!(kills_left(&pd, slot), 0);
    }
    #[test]
    fn mender_death_completes_the_entry_before_meeting_the_hunter() {
        let mut pd = PlayerData::new();
        let slot = slot_of(MENDER_ORIGINAL).expect("MenderBug in original list");
        assert!(!pd.flag(HAS_JOURNAL));
        assert_eq!(kills_left(&pd, slot), 1);
        assert_eq!(record(&mut pd, slot), MSG_FULL);
        assert!(killed(&pd, slot) && new_data(&pd, slot));
        assert_eq!(kills_left(&pd, slot), 0);
        assert_eq!(record(&mut pd, slot), MSG_NONE);
    }
    #[test]
    fn lifeseed_counts_only_after_journal_and_refreshes_each_hit() {
        let mut pd = PlayerData::new();
        let slot = slot_of(LIFESEED_ORIGINAL).expect("HealthScuttler is in the original journal");
        assert!(ENTRIES.iter().any(|e| e.name as usize == slot));
        assert_eq!(record(&mut pd, slot), MSG_NONE);
        assert!(!killed(&pd, slot) && !new_data(&pd, slot));
        assert_eq!(kills_left(&pd, slot), 10);
        pd.put(HAS_JOURNAL, true);
        for hit in 1..=10 {
            put_bit(&mut pd, PORT_JOURNAL_NEW, slot, false);
            let expected = match hit {
                1 => MSG_HALF,
                10 => MSG_FULL,
                _ => MSG_NONE,
            };
            assert_eq!(record(&mut pd, slot), expected);
            assert!(killed(&pd, slot) && new_data(&pd, slot));
            assert_eq!(kills_left(&pd, slot), 10 - hit);
        }
        assert_eq!(record(&mut pd, slot), MSG_NONE);
        assert_eq!(kills_left(&pd, slot), 0);
    }
    #[test]
    fn vertical_hold_repeats_then_accelerates_until_release_or_reversal() {
        let mut pd = PlayerData::new();
        let mut pane = Pane::new();
        pane.count = ENTRY_COUNT as u8;
        pane.input(0, DOWN, &mut pd);
        assert_eq!(pane.cursor, 0);
        for t in 0..=78 {
            pane.input(if t == 0 { DOWN } else { 0 }, DOWN, &mut pd);
            let expected = match t {
                0..=23 => 1,
                24..=68 => 2 + (t - 24) / 9,
                69..=77 => 9,
                _ => 12,
            };
            assert_eq!(pane.cursor, expected, "tick {t}");
        }
        pane.input(UP, UP, &mut pd);
        assert_eq!(pane.cursor, 11);
        pane.input(0, 0, &mut pd);
        for _ in 0..30 { pane.input(0, UP, &mut pd); }
        assert_eq!(pane.cursor, 11);
    }

    #[test]
    fn right_stick_pages_six_without_reading_skipped_entries() {
        let mut pd = PlayerData::new();
        for e in &ENTRIES {
            let slot = e.name as usize;
            put_bit(&mut pd, PORT_JOURNAL_KILLED, slot, !NAMES[slot].killed);
        }
        let mut pane = Pane::new();
        pane.enter(&mut pd);
        assert_eq!(pane.cursor, 0);
        let skipped = pane.listed()[2] as usize;
        let target = pane.listed()[6] as usize;
        put_bit(&mut pd, PORT_JOURNAL_NEW, ENTRIES[skipped].name as usize, true);
        put_bit(&mut pd, PORT_JOURNAL_NEW, ENTRIES[target].name as usize, true);
        for y in [-47, 0, 47] {
            assert_eq!(stick_page(y, 47), 0);
        }
        pane.step(stick_page(48, 47), &mut pd);
        assert_eq!(pane.cursor, 6);
        assert_eq!(pd.get(LAST_JOURNAL_ITEM), 6);
        assert!(new_data(&pd, ENTRIES[skipped].name as usize));
        assert!(!new_data(&pd, ENTRIES[target].name as usize));
        pane.step(stick_page(-48, 47), &mut pd);
        pane.step(PAGE_UP, &mut pd);
        assert_eq!(pane.cursor, 0);
        pane.cursor = pane.count - 2;
        pane.step(PAGE_DOWN, &mut pd);
        assert_eq!(pane.cursor, pane.count - 1);
    }

    #[test]
    fn the_last_new_name_survives_save_and_a_different_profile() {
        let fresh: Vec<_> = ENTRIES.iter().map(|e| e.name as usize)
            .filter(|&slot| !NAMES[slot].killed).collect();
        let (a, b) = (fresh[0], *fresh.last().unwrap());
        assert_ne!(a, b);
        let mut original = PlayerData::new();
        record(&mut original, a);
        record(&mut original, b);
        let mut bytes = [0; pd::MAX_SECTION];
        let n = original.encode(&mut bytes);
        assert_eq!(PlayerData::check(&bytes[..n]), Some(n));

        let mut other = PlayerData::new();
        record(&mut other, b);
        record(&mut other, a);
        let mut restored = PlayerData::new();
        restored.decode(&bytes[..n]);
        for (profile, recent, older) in [(&mut restored, b, a), (&mut other, a, b)] {
            assert!(new_data(profile, recent) && new_data(profile, older));
            let mut pane = Pane::new();
            pane.enter(profile);
            assert_eq!(pane.chosen().map(|e| e.name as usize), Some(recent));
            assert!(new_data(profile, older));
            pane.enter(profile);
            assert_eq!(pane.chosen().map(|e| e.name as usize), Some(older));
        }
    }

    #[test]
    fn the_page_lists_killed_entries_and_starts_on_the_new_one() {
        let mut pd = PlayerData::new();
        let mut pane = Pane::new();
        pane.enter(&mut pd);
        // A new save lists what `SetupNewPlayerData` starts killed (the Crawlid, and the Hollow Shade with it).
        let at_start = ENTRIES.iter().filter(|e| NAMES[e.name as usize].killed).count();
        assert_eq!(pane.listed().len(), at_start);
        let fresh: Vec<usize> = ENTRIES.iter().map(|e| e.name as usize).filter(|&n| !NAMES[n].killed).collect();
        let (a, b) = (fresh[0], fresh[fresh.len() - 1]);
        record(&mut pd, a);
        record(&mut pd, b);
        put_bit(&mut pd, PORT_JOURNAL_NEW, a, false);
        pane.enter(&mut pd);
        assert!(pane.listed().len() >= at_start + 2);
        assert_eq!(pane.chosen().map(|e| e.name as usize), Some(b));
        assert!(!new_data(&pd, b), "choosing an entry clears its new mark");
        assert_eq!(pane.step(UP, &mut pd), Step::Stay);
        assert_eq!(pane.step(LEFT, &mut pd), Step::Stay);
        assert_eq!(pane.step(LEFT, &mut pd), Step::Pane);
        let (entries, _) = counts(&pd);
        assert!(entries >= 2);
    }
}
