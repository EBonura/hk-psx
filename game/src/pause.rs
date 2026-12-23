//! Edge-triggered pause navigation, independent of render cadence.
//!
//! The pause list is the source's (`PAUSE_CONTINUE`, `PAUSE_OPTIONS`, `PAUSE_MAIN`) with the port's own Controls
//! and Charms rows between, and the Cheats row only on a development or test disc. The inventory is the source's
//! four panes, Inventory, Charms, Journal and Map, in that order: L1 and R1 (and each pane's arrows) move between the
//! owned ones, and Select opens the one `currentInvPane` remembers (the Charms pane at a bench).
const UP: u16 = 0x10;
const RIGHT: u16 = 0x20;
const DOWN: u16 = 0x40;
const LEFT: u16 = 0x80;
const CIRCLE: u16 = 0x2000;
const CROSS: u16 = 0x4000;
// Two panels, one pad, as the tablet reader and the NPC box already are: the
// charm board names the bits it answers, so a divergence would give one of them
// the wrong button rather than failing loudly.
const _: () = assert!(
    UP == crate::charms::UP
        && DOWN == crate::charms::DOWN
        && LEFT == crate::charms::LEFT
        && RIGHT == crate::charms::RIGHT
        && CIRCLE == crate::charms::CIRCLE
        && CROSS == crate::charms::CROSS
);
/// The inventory's pane buttons (the source's `Menu Pane Left` and `Menu Pane Right`, the bumpers): L1 and R1
/// (journal.rs holds these to `psx_pad::button`).
pub(crate) const PANE_BUTTONS: u16 = 1 << 10 | 1 << 11;
const PANE_LEFT: u16 = 1 << 10;
const _: () = assert!(
    UP == crate::journal::UP
        && DOWN == crate::journal::DOWN
        && LEFT == crate::journal::LEFT
        && RIGHT == crate::journal::RIGHT
        && CIRCLE == crate::journal::CIRCLE
        && CROSS == crate::journal::CROSS
);
/// `HK_PAUSE_ROWS` bits: the pause list ends with Quit to Menu (every disc a player gets), the Cheats page
/// carries the development reset, Reset session (a test disc, `route-input`), and the list has the Cheats row
/// (a development or test disc, never a shipping one). The recorded routes move through the lists by count, and
/// were recorded with Reset session and Cheats and without Quit to Menu.
pub const QUIT: u8 = 1;
pub const RESET: u8 = 2;
pub const CHEATS: u8 = 4;
/// A shipping disc, the route-input twin and a development (8 MiB, walk) disc.
pub const SHIP: u8 = QUIT;
pub const TWIN: u8 = RESET | CHEATS;
pub const DEV: u8 = QUIT | CHEATS;
/// Which rows this disc has. Data and not a `cfg` in code, so the route-input twin links the
/// shipping build's code (docs/HOT-TEXT.md); never 0, so both builds keep it in stored data. Exported, so
/// the compiler cannot fold it. The unit tests have every row.
#[no_mangle]
static mut HK_PAUSE_ROWS: u8 = if cfg!(feature = "route-input") {
    TWIN
} else if cfg!(test) {
    QUIT | RESET | CHEATS
} else if cfg!(feature = "dev-ram-8m") {
    DEV
} else {
    SHIP
};
fn row_bits() -> u8 {
    unsafe { core::ptr::read_volatile(&raw const HK_PAUSE_ROWS) }
}
/// Whether the list ends with Quit to Menu.
pub fn quit_row() -> bool {
    row_bits() & QUIT != 0
}
/// Whether the Cheats page carries Reset session.
pub fn reset_row() -> bool {
    row_bits() & RESET != 0
}
/// Whether the list has the Cheats row.
pub fn cheats_row() -> bool {
    row_bits() & CHEATS != 0
}
/// One row of the pause list.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Row {
    Resume,
    Options,
    Controls,
    Cheats,
    Charms,
    Quit,
}
const ALL_ROWS: [Row; 6] = [Row::Resume, Row::Options, Row::Controls, Row::Cheats, Row::Charms, Row::Quit];
fn has(row: Row) -> bool {
    match row {
        Row::Cheats => cheats_row(),
        Row::Quit => quit_row(),
        _ => true,
    }
}
/// Rows on the pause list. Charms and Quit to Menu stay last, so a route counts up from Resume to them (and on
/// to Cheats) the way it always has.
pub fn rows() -> usize {
    ALL_ROWS.iter().filter(|&&r| has(r)).count()
}
/// The row at an index of the list as this disc has it.
pub fn row_at(index: usize) -> Row {
    ALL_ROWS.iter().copied().filter(|&r| has(r)).nth(index).unwrap_or(Row::Resume)
}
/// Where a row sits on this disc's list.
pub fn index_of(row: Row) -> usize {
    ALL_ROWS.iter().copied().filter(|&r| has(r)).position(|r| r == row).unwrap_or(0)
}
/// Rows on the Cheats page after the toggles: Restore, Add Lifeblood, Add Geo, Reset All, then on
/// a test disc Reset session, and Back (the labels are `dialogue.rs`'s, in the same order).
pub fn cheat_actions() -> usize {
    5 + reset_row() as usize
}
/// The Options page: Master, Sound, Ambience, Music, Camera Shake, HUD, Brightness, Back.
pub const OPTION_ROWS: usize = 8;
pub const OPT_MASTER: usize = 0;
pub const OPT_SFX: usize = 1;
pub const OPT_AMBIENCE: usize = 2;
pub const OPT_MUSIC: usize = 3;
pub const OPT_SHAKE: usize = 4;
pub const OPT_HUD: usize = 5;
pub const OPT_BRIGHTNESS: usize = 6;
/// The inventory's panes, in the source's order (`currentInvPane`).
pub const PANE_INVENTORY: u8 = 0;
pub const PANE_CHARMS: u8 = 1;
pub const PANE_JOURNAL: u8 = 2;
pub const PANE_MAP: u8 = 3;
pub const PANES: u8 = 4;
/// Whether the inventory offers this pane: the Inventory always, the Charms once `hasCharm` (a charm is owned),
/// the Journal once `hasJournal`, the Map once `hasMap`.
#[cfg(not(test))]
pub fn pane_owned(pane: u8) -> bool {
    match pane {
        PANE_INVENTORY => true,
        PANE_CHARMS => crate::shop::charms_owned(crate::charms::state()) > 0,
        PANE_JOURNAL => crate::journal::owned(),
        PANE_MAP => crate::game_map::pane_owned(),
        _ => false,
    }
}
#[cfg(test)]
pub fn pane_owned(pane: u8) -> bool {
    pane < PANES && unsafe { TEST_OWNED } & 1 << pane != 0
}
#[cfg(test)]
pub static mut TEST_OWNED: u8 = 0b1111;
#[cfg(not(test))]
fn remembered() -> u8 {
    crate::player_data::store().get(crate::player_data::CURRENT_INV_PANE).clamp(0, 3) as u8
}
#[cfg(not(test))]
fn remember(pane: u8) {
    crate::player_data::store().set(crate::player_data::CURRENT_INV_PANE, i32::from(pane));
}
#[cfg(test)]
static mut REMEMBERED: u8 = 0;
#[cfg(test)]
fn remembered() -> u8 {
    unsafe { REMEMBERED }
}
#[cfg(test)]
fn remember(pane: u8) {
    unsafe { REMEMBERED = pane }
}
#[no_mangle]
pub static mut HK_INV_PANE: u32 = 0;
pub struct State {
    pub row: usize,
    pub controls: bool,
    pub cheats: bool,
    /// The Options page is up; `option` is its cursor.
    pub options: bool,
    pub option: usize,
    pub charms: crate::charms::Screen,
    /// The Inventory pane (inventory.rs).
    pub inventory: crate::inventory::Pane,
    /// The Hunter's Journal pane (journal.rs).
    pub journal: crate::journal::Pane,
    /// The Map pane (game_map.rs).
    pub map: crate::game_map::Pane,
    pub action: crate::cheats::Action,
    /// The cheats page's Reset session row has been pressed and waits for X (yes) or O (no).
    /// The development reset used to be the Select button, which is the original's
    /// inventory button now.
    pub confirm_reset: bool,
    /// `MODAL_QUIT_TO_MENU`: Quit to Menu was chosen and waits on Yes or No (`quit_yes` is the cursor).
    pub confirm_quit: bool,
    pub quit_yes: bool,
    /// Set for the step that confirmed the reset; the caller takes it.
    pub reset_requested: bool,
    /// Set for the step that confirmed Quit to Menu; the caller takes it.
    pub quit_requested: bool,
    /// The panes were opened by the inventory button, not the list's Charms row: closing them closes the
    /// inventory and resumes, as the source's `Inventory Control` does (`Opened` CLOSE, `Can Close?`, `Close`,
    /// `Regain Control`, `Closed`). Opened from the Charms row, they go back to the list on that row.
    from_button: bool,
    previous: u16,
}
impl State {
    pub const fn new() -> Self {
        Self {
            row: 0,
            controls: false,
            cheats: false,
            options: false,
            option: 0,
            charms: crate::charms::Screen::new(),
            inventory: crate::inventory::Pane::new(),
            journal: crate::journal::Pane::new(),
            map: crate::game_map::Pane::new(),
            action: crate::cheats::Action::None,
            confirm_reset: false,
            confirm_quit: false,
            quit_yes: true,
            reset_requested: false,
            quit_requested: false,
            from_button: false,
            previous: 0,
        }
    }
    pub fn enter(&mut self, bits: u16) {
        *self = Self { previous: bits, ..Self::new() };
        self.publish();
    }
    /// Any inventory pane is up.
    pub fn pane_open(&self) -> bool {
        self.inventory.open || self.charms.open || self.journal.open || self.map.open
    }
    /// The inventory the inventory button opened is up: `Inventory Control`'s `Open` sets `disablePause`, so Start
    /// does nothing until it closes.
    pub fn button_inventory_open(&self) -> bool {
        self.from_button && self.pane_open()
    }
    /// The pane that is up, if one is.
    pub fn pane(&self) -> Option<u8> {
        if self.inventory.open {
            Some(PANE_INVENTORY)
        } else if self.charms.open {
            Some(PANE_CHARMS)
        } else if self.journal.open {
            Some(PANE_JOURNAL)
        } else if self.map.open {
            Some(PANE_MAP)
        } else {
            None
        }
    }
    fn publish(&self) {
        unsafe {
            HK_INV_PANE = self.pane().map_or(0, |p| u32::from(p) + 1);
        }
    }
    fn close_panes(&mut self) {
        self.inventory.open = false;
        self.charms.open = false;
        if self.journal.open {
            self.journal.close();
        }
        self.map.open = false;
    }
    /// Open one pane (closing any other) and remember it (`currentInvPane`).
    #[inline(never)]
    #[cfg_attr(not(test), optimize(size))]
    fn open_pane(&mut self, pane: u8) {
        self.close_panes();
        match pane {
            PANE_CHARMS => self.charms.enter(),
            PANE_JOURNAL => self.journal.enter_live(),
            PANE_MAP => self.map.enter(),
            _ => self.inventory.enter_live(),
        }
        remember(pane);
        self.publish();
    }
    /// `Move Pane L` / `Move Pane R`: the next owned pane that way, round the four.
    fn move_pane(&mut self, from: u8, dir: i8) {
        let mut pane = from;
        for _ in 0..PANES {
            pane = (pane as i8 + dir).rem_euclid(PANES as i8) as u8;
            if pane_owned(pane) {
                break;
            }
        }
        self.open_pane(pane);
    }
    /// The inventory button: the inventory on the pane `currentInvPane` remembers, or the Inventory pane. A bench
    /// changes nothing: `Inventory Control`'s `Check Current Pane` holds a `hasCharm atBench -> CHARMS` test, but it
    /// is disabled in the source (resources.assets 23965).
    pub fn enter_inventory(&mut self, bits: u16, map_shortcut: bool) {
        self.enter(bits);
        self.row = index_of(Row::Charms);
        self.from_button = true;
        let pane = if map_shortcut && pane_owned(PANE_MAP) {
            PANE_MAP
        } else if pane_owned(remembered()) {
            remembered()
        } else {
            PANE_INVENTORY
        };
        self.open_pane(pane);
    }
    /// Return true to resume. The caller freezes gameplay while handling this.
    pub fn step(&mut self, bits: u16, settings: &mut crate::menu::Settings) -> bool {
        let resume = self.step_inner(bits, settings);
        self.publish();
        resume
    }
    fn step_inner(&mut self, bits: u16, settings: &mut crate::menu::Settings) -> bool {
        self.action = crate::cheats::Action::None;
        let press = bits & !self.previous;
        self.previous = bits;
        if self.confirm_reset {
            if press & CROSS != 0 {
                self.confirm_reset = false;
                self.reset_requested = true;
            } else if press & CIRCLE != 0 {
                self.confirm_reset = false;
            }
            return false;
        }
        if self.confirm_quit {
            if press & (UP | DOWN) != 0 {
                self.quit_yes = !self.quit_yes;
            }
            if press & CROSS != 0 {
                self.confirm_quit = false;
                self.quit_requested = self.quit_yes;
            } else if press & CIRCLE != 0 {
                self.confirm_quit = false;
            }
            return false;
        }
        // Every pane owns every button while it is up, including Circle. Circle closes the inventory: back to the
        // game when the inventory button opened it, back to the pause list's Charms row when that row did.
        if let Some(pane) = self.pane() {
            let bumper = press & PANE_BUTTONS;
            if bumper != 0 {
                self.move_pane(pane, if bumper & PANE_LEFT != 0 { -1 } else { 1 });
                return false;
            }
            let step = match pane {
                PANE_INVENTORY => self.inventory.step_live(press),
                PANE_JOURNAL => self.journal.step_live(press, bits),
                PANE_MAP => self.map.step(press),
                _ => match self.charms.step(press) {
                    crate::charms::Next::Close => crate::journal::Step::Close,
                    crate::charms::Next::Pane => crate::journal::Step::Pane,
                    crate::charms::Next::Stay => crate::journal::Step::Stay,
                },
            };
            match step {
                crate::journal::Step::Close => {
                    self.close_panes();
                    self.row = index_of(Row::Charms);
                    return self.from_button;
                }
                crate::journal::Step::Pane => {
                    let dir = match pane {
                        PANE_INVENTORY => self.inventory.arrow,
                        PANE_JOURNAL => self.journal.arrow,
                        PANE_CHARMS => self.charms.arrow,
                        _ => self.map.arrow,
                    };
                    self.move_pane(pane, if dir < 0 { -1 } else { 1 });
                }
                crate::journal::Step::Stay => {}
            }
            return false;
        }
        if self.cheats {
            if press & CIRCLE != 0 {
                self.cheats = false;
                self.row = index_of(Row::Cheats);
                return false;
            }
            // Toggles, then Restore, Add Lifeblood, Add Geo, Reset All, (Reset session) and Back.
            // Derived so a new ability row cannot silently land on one of the actions.
            const TOGGLES: usize = crate::cheats::CHEAT_ROWS;
            let rows = TOGGLES + cheat_actions();
            if press & UP != 0 {
                self.row = (self.row + rows - 1) % rows;
            }
            if press & DOWN != 0 {
                self.row = (self.row + 1) % rows;
            }
            let cheats = &mut settings.cheats;
            let delta = i8::from(press & RIGHT != 0) - i8::from(press & LEFT != 0);
            if delta != 0 {
                cheats.adjust(self.row, delta);
            }
            if press & CROSS != 0 {
                match self.row {
                    r if r < TOGGLES => {
                        let delta = if cheats.enabled(r) { -1 } else { 1 };
                        cheats.adjust(r, delta);
                    }
                    r if r == TOGGLES => self.action = crate::cheats::Action::Restore,
                    r if r == TOGGLES + 1 => self.action = crate::cheats::Action::AddBlue,
                    r if r == TOGGLES + 2 => self.action = crate::cheats::Action::AddGeo,
                    r if r == TOGGLES + 3 => {
                        *cheats = crate::cheats::Settings::new();
                        self.action = crate::cheats::Action::Reset;
                    }
                    r if r == TOGGLES + 4 && reset_row() => self.confirm_reset = true,
                    _ => {
                        self.cheats = false;
                        self.row = index_of(Row::Cheats);
                    }
                }
            }
            return false;
        }
        if self.options {
            if press & UP != 0 {
                self.option = (self.option + OPTION_ROWS - 1) % OPTION_ROWS;
            }
            if press & DOWN != 0 {
                self.option = (self.option + 1) % OPTION_ROWS;
            }
            let delta = i8::from(press & RIGHT != 0) - i8::from(press & LEFT != 0);
            let level = |v: &mut u8| *v = (i16::from(*v) + i16::from(delta)).clamp(0, 10) as u8;
            match self.option {
                OPT_MASTER => level(&mut settings.master),
                OPT_SFX => level(&mut settings.sfx),
                OPT_AMBIENCE => level(&mut settings.ambience),
                OPT_MUSIC => level(&mut settings.music),
                OPT_SHAKE if delta != 0 || press & CROSS != 0 => settings.shake = !settings.shake,
                OPT_HUD if delta != 0 || press & CROSS != 0 => settings.hud = !settings.hud,
                OPT_BRIGHTNESS if delta != 0 => {
                    settings.adjust(3, delta);
                }
                _ => {}
            }
            if press & CIRCLE != 0 || (press & CROSS != 0 && self.option == OPTION_ROWS - 1) {
                self.options = false;
                self.row = index_of(Row::Options);
            }
            return false;
        }
        if self.controls {
            if press & (CIRCLE | CROSS) != 0 {
                self.controls = false;
            }
            return false;
        }
        if press & CIRCLE != 0 {
            return true;
        }
        let rows = rows();
        if press & UP != 0 {
            self.row = (self.row + rows - 1) % rows;
        }
        if press & DOWN != 0 {
            self.row = (self.row + 1) % rows;
        }
        if press & CROSS != 0 {
            match row_at(self.row) {
                Row::Resume => return true,
                Row::Options => {
                    self.options = true;
                    self.option = 0;
                }
                Row::Controls => self.controls = true,
                Row::Cheats => {
                    self.cheats = true;
                    self.row = 0;
                }
                // The port's Charms row opens the Charms pane whatever is owned: a route reaches the board by it.
                Row::Charms => {
                    self.close_panes();
                    self.charms.enter();
                }
                Row::Quit => {
                    self.confirm_quit = true;
                    self.quit_yes = true;
                }
            }
        }
        false
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn tap(p: &mut State, s: &mut crate::menu::Settings, bits: u16) -> bool {
        p.step(0, s);
        p.step(bits, s)
    }
    #[test]
    fn the_list_keeps_charms_and_quit_last_and_cheats_three_up() {
        assert_eq!(rows(), 6);
        assert_eq!(row_at(rows() - 1), Row::Quit);
        assert_eq!(row_at(rows() - 2), Row::Charms);
        assert_eq!(row_at(rows() - 3), Row::Cheats);
        assert_eq!(row_at(1), Row::Options);
    }
    #[test]
    fn options_hold_the_volumes_shake_hud_and_brightness() {
        let mut p = State::new();
        let mut s = crate::menu::Settings::new();
        tap(&mut p, &mut s, DOWN);
        tap(&mut p, &mut s, CROSS);
        assert!(p.options);
        tap(&mut p, &mut s, LEFT);
        assert_eq!(s.master, 9);
        // Held inputs do not repeat.
        p.step(LEFT, &mut s);
        assert_eq!(s.master, 9);
        tap(&mut p, &mut s, RIGHT);
        tap(&mut p, &mut s, RIGHT);
        assert_eq!(s.master, 10);
        for _ in 0..OPT_SHAKE {
            tap(&mut p, &mut s, DOWN);
        }
        tap(&mut p, &mut s, CROSS);
        assert!(!s.shake);
        tap(&mut p, &mut s, DOWN);
        tap(&mut p, &mut s, RIGHT);
        assert!(!s.hud);
        tap(&mut p, &mut s, DOWN);
        tap(&mut p, &mut s, RIGHT);
        assert_eq!(s.brightness, 1);
        assert!(!tap(&mut p, &mut s, CIRCLE));
        assert!(!p.options);
        assert_eq!(p.row, index_of(Row::Options));
    }
    #[test]
    fn controls_back_and_resume_are_separate() {
        let mut p = State::new();
        let mut s = crate::menu::Settings::new();
        tap(&mut p, &mut s, DOWN);
        tap(&mut p, &mut s, DOWN);
        assert_eq!(row_at(p.row), Row::Controls);
        assert!(!tap(&mut p, &mut s, CROSS));
        assert!(p.controls);
        assert!(!tap(&mut p, &mut s, CIRCLE));
        assert!(!p.controls);
        assert!(tap(&mut p, &mut s, CIRCLE));
        p.enter(CROSS);
        assert!(!p.step(CROSS, &mut s));
    }
    #[test]
    fn the_charm_board_takes_circle_instead_of_resuming() {
        let mut p = State::new();
        let mut s = crate::menu::Settings::new();
        tap(&mut p, &mut s, UP);
        tap(&mut p, &mut s, UP);
        assert_eq!(row_at(p.row), Row::Charms);
        assert!(!tap(&mut p, &mut s, CROSS));
        assert!(p.charms.open);
        tap(&mut p, &mut s, DOWN);
        assert_eq!(p.charms.row, crate::charms::GRID_COLS);
        tap(&mut p, &mut s, UP);
        tap(&mut p, &mut s, UP);
        assert_eq!(p.charms.worn, 1, "Up from the top row is the worn row");
        assert!(!tap(&mut p, &mut s, CIRCLE));
        assert!(!p.charms.open);
        assert_eq!(row_at(p.row), Row::Charms);
    }
    #[test]
    fn the_reset_asks_first_and_only_x_confirms() {
        let mut p = State::new();
        let mut s = crate::menu::Settings::new();
        for _ in 0..3 {
            tap(&mut p, &mut s, UP);
        }
        tap(&mut p, &mut s, CROSS);
        assert!(p.cheats);
        tap(&mut p, &mut s, UP);
        tap(&mut p, &mut s, UP);
        assert_eq!(p.row, crate::cheats::CHEAT_ROWS + 4);
        assert!(!tap(&mut p, &mut s, CROSS));
        assert!(p.confirm_reset && !p.reset_requested);
        assert!(!tap(&mut p, &mut s, CIRCLE));
        assert!(!p.confirm_reset && !p.reset_requested && p.cheats);
        tap(&mut p, &mut s, CROSS);
        assert!(!tap(&mut p, &mut s, CROSS));
        assert!(p.reset_requested && !p.confirm_reset);
        p.enter(0);
        assert!(!p.reset_requested);
    }
    #[test]
    fn the_add_geo_row_asks_for_geo_and_toggles_nothing() {
        let mut p = State::new();
        let mut s = crate::menu::Settings::new();
        for _ in 0..3 {
            tap(&mut p, &mut s, UP);
        }
        tap(&mut p, &mut s, CROSS);
        for _ in 0..4 {
            tap(&mut p, &mut s, UP);
        }
        assert_eq!(p.row, crate::cheats::CHEAT_ROWS + 2);
        tap(&mut p, &mut s, CROSS);
        assert_eq!(p.action, crate::cheats::Action::AddGeo);
        assert_eq!(s.cheats, crate::cheats::Settings::new());
        // Circle returns to the Cheats row.
        tap(&mut p, &mut s, CIRCLE);
        assert_eq!(row_at(p.row), Row::Cheats);
    }
    #[test]
    fn quit_to_menu_asks_first() {
        let mut p = State::new();
        let mut s = crate::menu::Settings::new();
        tap(&mut p, &mut s, UP);
        assert_eq!(row_at(p.row), Row::Quit);
        assert!(!tap(&mut p, &mut s, CROSS));
        assert!(p.confirm_quit && !p.quit_requested);
        // No backs out.
        tap(&mut p, &mut s, DOWN);
        assert!(!tap(&mut p, &mut s, CROSS));
        assert!(!p.confirm_quit && !p.quit_requested);
        tap(&mut p, &mut s, CROSS);
        assert!(p.confirm_quit && p.quit_yes);
        assert!(!tap(&mut p, &mut s, CROSS), "quitting is not resuming");
        assert!(p.quit_requested);
        p.enter(0);
        assert!(!p.quit_requested);
    }
    #[test]
    fn the_charm_board_s_pane_arrows_move_pane_as_the_bumpers_do() {
        let mut p = State::new();
        let mut s = crate::menu::Settings::new();
        unsafe { TEST_OWNED = 0b1111 };
        p.enter_inventory(0, false);
        p.open_pane(PANE_CHARMS);
        // Left from the first column rests on the arrow; Left again shifts to the Inventory pane.
        tap(&mut p, &mut s, LEFT);
        assert_eq!((p.pane(), p.charms.arrow), (Some(PANE_CHARMS), -1));
        tap(&mut p, &mut s, LEFT);
        assert_eq!(p.pane(), Some(PANE_INVENTORY));
        p.open_pane(PANE_CHARMS);
        p.charms.row = crate::charms::GRID_COLS - 1;
        tap(&mut p, &mut s, RIGHT);
        tap(&mut p, &mut s, CROSS);
        assert_eq!(p.pane(), Some(PANE_JOURNAL), "X on the right arrow shifts too");
    }
    #[test]
    fn map_shortcut_overrides_the_remembered_pane_without_turning_left() {
        let mut p = State::new();
        let mut s = crate::menu::Settings::new();
        unsafe { TEST_OWNED = 0b1111 };
        remember(PANE_JOURNAL);
        p.enter_inventory(PANE_LEFT, true);
        assert!(!p.step(PANE_LEFT, &mut s));
        assert_eq!(p.pane(), Some(PANE_MAP));
        assert!(tap(&mut p, &mut s, CIRCLE));
        unsafe { TEST_OWNED = 0b0001 };
        p.enter_inventory(0, true);
        assert_eq!(p.pane(), Some(PANE_INVENTORY));
        unsafe { TEST_OWNED = 0b1111 };
    }
    #[test]
    fn the_inventory_opens_the_remembered_pane_and_bumpers_skip_unowned_ones() {
        let mut p = State::new();
        let mut s = crate::menu::Settings::new();
        unsafe { TEST_OWNED = 0b0101 };
        remember(PANE_INVENTORY);
        // The remembered pane.
        p.enter_inventory(0, false);
        assert_eq!(p.pane(), Some(PANE_INVENTORY));
        // R1 skips the unowned Charms pane.
        p.step(1 << 11, &mut s);
        assert_eq!(p.pane(), Some(PANE_JOURNAL));
        assert_eq!(remembered(), PANE_JOURNAL);
        p.step(0, &mut s);
        p.step(1 << 11, &mut s);
        assert_eq!(p.pane(), Some(PANE_INVENTORY));
        p.step(0, &mut s);
        p.step(PANE_LEFT, &mut s);
        assert_eq!(p.pane(), Some(PANE_JOURNAL));
        // Circle closes the inventory the button opened, and resumes.
        assert!(tap(&mut p, &mut s, CIRCLE));
        assert_eq!(p.pane(), None);
        // With every pane owned (a charm, so at a bench too): still the remembered pane, Journal.
        unsafe { TEST_OWNED = 0b1111 };
        p.enter_inventory(0, false);
        assert_eq!(p.pane(), Some(PANE_JOURNAL));
        unsafe { TEST_OWNED = 0b0001 };
        p.enter_inventory(0, false);
        assert_eq!(p.pane(), Some(PANE_INVENTORY));
        unsafe { TEST_OWNED = 0b1111 };
    }
}
