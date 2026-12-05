//! The inventory's Inventory pane (`UI Inventory`): the nail, the spells, the abilities, the keys, the
//! trinkets, the mask shards and vessel fragments, and the Geo, each listed while its PlayerData says the Knight
//! has it (`Build Equipment List`), with the chosen one's name and description beside the list.
//!
//! The source lays the items out in a fixed grid of icons; the port has no icon art for them, so the pane is the
//! journal's list-and-column layout over the same items in the source's order. Left and Right from the list go
//! onto the pane arrows, as the journal's do.
use crate::journal::{Step, CIRCLE, CROSS, DOWN, LEFT, RIGHT, UP};
use crate::menu_text::{InvItem, INV_GEO, INV_ITEMS, INV_LIST_ROWS, INV_NONE};

const ITEM_CAP: usize = 40;
const _: () = assert!(INV_ITEMS.len() <= ITEM_CAP);

#[no_mangle]
pub static mut HK_INV_LISTED: u32 = 0;
#[no_mangle]
pub static mut HK_INV_CURSOR: u32 = 0;

pub struct Pane {
    pub open: bool,
    list: [u8; ITEM_CAP],
    count: u8,
    pub cursor: u8,
    /// The Geo the Knight carried as the pane opened (nothing moves the wallet while the game is paused).
    geo: u32,
    /// As the journal's: Left or Right from the list rests on the pane arrow; the same press again (or X) moves
    /// pane, the other way returns to the list.
    pub arrow: i8,
}
/// An item's value: its PlayerData field, or the wallet.
fn value(field: u8, geo: u32, get: &impl Fn(usize) -> i32) -> i32 {
    match field {
        INV_GEO => geo.min(i32::MAX as u32) as i32,
        INV_NONE => 0,
        f => get(usize::from(f)),
    }
}
/// `Build Equipment List`'s test for one item.
pub fn shown(item: &InvItem, geo: u32, get: &impl Fn(usize) -> i32) -> bool {
    let v = value(item.field, geo, get);
    (item.field == INV_NONE || (i32::from(item.min) <= v && v <= i32::from(item.max)))
        && (item.also == INV_NONE || get(usize::from(item.also)) != 0)
        && (item.unless == INV_NONE || get(usize::from(item.unless)) == 0)
}
impl Pane {
    pub const fn new() -> Self {
        Self { open: false, list: [0; ITEM_CAP], count: 0, cursor: 0, geo: 0, arrow: 0 }
    }
    /// List what is owned; the Geo row (`max` 0 in the table means any amount) always shows.
    pub fn enter(&mut self, geo: u32, get: impl Fn(usize) -> i32) {
        self.open = true;
        self.arrow = 0;
        self.geo = geo;
        self.count = 0;
        for (i, item) in INV_ITEMS.iter().enumerate() {
            if item.field == INV_GEO || shown(item, geo, &get) {
                self.list[usize::from(self.count)] = i as u8;
                self.count += 1;
            }
        }
        self.cursor = self.cursor.min(self.count.saturating_sub(1));
        self.publish();
    }
    fn publish(&self) {
        unsafe {
            HK_INV_LISTED = if self.open { u32::from(self.count) } else { 0 };
            HK_INV_CURSOR = u32::from(self.cursor);
        }
    }
    pub fn listed(&self) -> &[u8] {
        &self.list[..usize::from(self.count)]
    }
    pub fn chosen(&self) -> Option<&'static InvItem> {
        self.listed().get(usize::from(self.cursor)).map(|&i| &INV_ITEMS[usize::from(i)])
    }
    pub fn geo(&self) -> u32 {
        self.geo
    }
    pub fn step(&mut self, press: u16) -> Step {
        let step = self.press(press);
        self.publish();
        step
    }
    fn press(&mut self, press: u16) -> Step {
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
        if press & UP != 0 && self.cursor > 0 {
            self.cursor -= 1;
        }
        if press & DOWN != 0 && self.cursor + 1 < self.count {
            self.cursor += 1;
        }
        Step::Stay
    }
}
#[cfg(not(test))]
impl Pane {
    /// `enter` and `step` on the live PlayerData store and wallet, for the pause screen. The charm board and the
    /// shop keep their own halves until a save, so the store is brought up to date first.
    pub fn enter_live(&mut self) {
        crate::player_data::snapshot();
        let pd = crate::player_data::store();
        self.enter(unsafe { WALLET }, |f| pd.get(f));
    }
    pub fn step_live(&mut self, press: u16) -> Step {
        self.step(press)
    }
}
/// The wallet as the pause opened (frame.rs sets it before the inventory steps).
#[cfg(not(test))]
static mut WALLET: u32 = 0;
#[cfg(not(test))]
pub fn set_wallet(geo: u32) {
    unsafe { WALLET = geo }
}

#[cfg(not(test))]
mod presentation {
    use super::*;
    use crate::dialogue::{caps_text, caps_width, panel_number, panel_text, panel_text_gain, panel_width};
    const LIST_X: i16 = 24;
    const LIST_TOP: i16 = 26;
    const LIST_PITCH: i16 = 15;
    const COL_X: i16 = 124;
    const NAME_Y: i16 = 40;
    const TEXT_TOP: i16 = 62;
    const PITCH: i16 = 13;
    const TEXT_W: i16 = 188;
    /// The pane: the heading, the list in a window that follows the cursor (a counted item shows its count), the
    /// pane arrows, and the chosen item's name and description.
    // Out of line and at size (dev 8 MiB fit, 12-05): drawn only while the pane is up.
    #[inline(never)]
    #[cfg_attr(not(test), optimize(size))]
    pub fn panel(pane: &Pane) {
        let rows = pane.listed();
        let first = usize::from(pane.cursor)
            .saturating_sub(INV_LIST_ROWS / 2)
            .min(rows.len().saturating_sub(INV_LIST_ROWS));
        let sel_y = LIST_TOP + (usize::from(pane.cursor) - first) as i16 * LIST_PITCH;
        crate::dialogue::board_backdrop(LIST_X - 8, COL_X - 12, sel_y - 1, LIST_PITCH);
        let heading = crate::menu_text::PANE_NAMES[0];
        caps_text(LIST_X, 8, heading, 0x80);
        let pd = crate::player_data::store();
        let get = |f: usize| pd.get(f);
        for (row, &i) in rows.iter().enumerate().skip(first).take(INV_LIST_ROWS) {
            let item = &INV_ITEMS[usize::from(i)];
            let y = LIST_TOP + (row - first) as i16 * LIST_PITCH;
            let gain = if row == usize::from(pane.cursor) && pane.arrow == 0 { 0x80 } else { 0x60 };
            panel_text_gain(LIST_X, y, item.name, gain);
            if item.count {
                let v = value(item.field, pane.geo(), &get).max(0) as u32;
                panel_number(LIST_X + panel_width(item.name) + panel_width(" "), y, v);
            }
        }
        panel_text_gain(4, 112, "<", if pane.arrow < 0 { 0x80 } else { 0x40 });
        panel_text_gain(308, 112, ">", if pane.arrow > 0 { 0x80 } else { 0x40 });
        let Some(item) = pane.chosen() else {
            return;
        };
        let centre = COL_X + TEXT_W / 2;
        caps_text(centre - caps_width(item.name) / 2, NAME_Y, item.name, 0x80);
        let mut y = TEXT_TOP;
        for line in item.desc {
            panel_text(COL_X, y, line);
            y += PITCH;
        }
    }
}
#[cfg(not(test))]
pub use presentation::panel;
