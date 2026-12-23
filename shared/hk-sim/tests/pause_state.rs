#![allow(dead_code)] // includes game modules by path and exercises part of each
                     // cheats asks the board what a hit costs and charges, and reconciles
                     // the all-charms grant. The real module links the cooked catalogue this harness
                     // has no manifest directory for, and an empty board composes to the base
                     // anyway, so the contract is stubbed here; tests/charms_runtime.rs exercises
                     // the real one.
                     // The real charm module `include!`s the cooked catalogue relative to its own
                     // crate, which this one is not, so the board is stubbed down to the contract
                     // `pause` actually depends on: a screen that opens, moves and closes. The board
                     // itself is exercised for real in tests/charms_runtime.rs, and
                     // tests/test_charms.py holds these constants and this contract to the real
                     // module so the stub cannot drift away from what it stands in for. The button
                     // values matter: pause.rs asserts at compile time that its own match the charm
                     // screen's, and a stub with different ones would silently defeat that.
mod charms {
    pub const UP: u16 = 0x10;
    pub const RIGHT: u16 = 0x20;
    pub const DOWN: u16 = 0x40;
    pub const LEFT: u16 = 0x80;
    pub const GRID_COLS: usize = 10;
    pub const CIRCLE: u16 = 0x2000;
    pub const CROSS: u16 = 0x4000;
    pub enum Next {
        Stay,
        Close,
        Pane,
    }
    pub struct Screen {
        pub open: bool,
        pub row: usize,
        pub worn: u8,
        pub arrow: i8,
    }
    impl Screen {
        pub const fn new() -> Self {
            Self {
                open: false,
                row: 0,
                worn: 0,
                arrow: 0,
            }
        }
        pub fn enter(&mut self) {
            *self = Self::new();
            self.open = true;
        }
        /// Empty board with one free notch. The real board is covered by tests/pause_runtime.rs.
        pub fn step(&mut self, press: u16) -> Next {
            if press & CIRCLE != 0 {
                self.open = false;
                return Next::Close;
            }
            let side = i8::from(press & RIGHT != 0) - i8::from(press & LEFT != 0);
            if self.arrow != 0 {
                if side == self.arrow || press & CROSS != 0 {
                    self.open = false;
                    return Next::Pane;
                }
                if side == -self.arrow {
                    self.arrow = 0;
                    self.worn = 0;
                }
            } else if self.worn != 0 {
                if press & DOWN != 0 {
                    self.worn = 0;
                    self.row = 0;
                } else if side < 0 {
                    self.arrow = -1;
                }
            } else if (side < 0 && self.row % GRID_COLS == 0)
                || (side > 0 && self.row % GRID_COLS == GRID_COLS - 1)
            {
                self.arrow = side;
            } else if side != 0 {
                self.row = self.row.wrapping_add_signed(side as isize);
            } else if press & UP != 0 {
                if self.row < GRID_COLS {
                    self.worn = 1;
                } else {
                    self.row -= GRID_COLS;
                }
            } else if press & DOWN != 0 && self.row < GRID_COLS * 3 {
                self.row += GRID_COLS;
            }
            Next::Stay
        }
    }
    pub fn grant_all(_: bool) {}
    pub fn on_damage(_: &mut hk_sim::Vitals, _: hk_sim::VitalParams) {}
    pub fn damage_taken(damage: u16) -> u16 {
        damage
    }
}
// The cached live parameters `cheats::params` reads: the cooked base, the
// shop, the charms, then the cheats. The real module (game/src/hero_params.rs)
// composes the shop and the board, which are not linked here, and an empty
// board in a shop nobody visited composes to the base anyway, so only the
// cheats are applied; tests/charms_runtime.rs exercises the real one.
mod hero_params {
    pub fn vitals(cheats: crate::cheats::Settings) -> hk_sim::VitalParams {
        unreachable!("this harness never reads the live parameters")
    }
}
#[allow(clippy::all, unexpected_cfgs)] // game source, linted with the game
#[path = "../../../game/src/cheats.rs"]
mod cheats;
#[allow(clippy::all, unexpected_cfgs)] // game source, linted with the game
// The journal pane, stubbed down to what `pause` drives: it opens, steps and closes; the Knight has no journal
// here, so the board's pane buttons stay on the board. game/src/journal.rs is exercised for real in
// tests/journal_runtime.rs.
mod journal {
    pub const UP: u16 = 0x10;
    pub const RIGHT: u16 = 0x20;
    pub const DOWN: u16 = 0x40;
    pub const LEFT: u16 = 0x80;
    pub const CIRCLE: u16 = 0x2000;
    pub const CROSS: u16 = 0x4000;
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub enum Step {
        Stay,
        Close,
        Pane,
    }
    pub struct Pane {
        pub open: bool,
        pub arrow: i8,
    }
    impl Pane {
        pub const fn new() -> Self {
            Self { open: false, arrow: 0 }
        }
        pub fn enter_live(&mut self) {
            self.open = true;
        }
        pub fn close(&mut self) {
            self.open = false;
        }
        pub fn step_live(&mut self, press: u16, _held: u16) -> Step {
            if press & CIRCLE != 0 {
                self.open = false;
                return Step::Close;
            }
            Step::Stay
        }
    }
    pub fn owned() -> bool {
        false
    }
}
mod save {
    pub const PROFILES: usize = 4;
}
// The title's settings, for real: the pause Options page moves the same struct.
#[allow(clippy::all, unexpected_cfgs)]
#[path = "../../../game/src/menu_state.rs"]
pub mod menu_state;
mod menu {
    pub use crate::menu_state as state;
    pub use state::Settings;
}
// The Inventory and Map panes, stubbed to what `pause` drives, as the journal is: they open, step and close, and
// Left or Right goes onto a pane arrow, the same press again changes pane. game/src/inventory.rs and
// game/src/game_map.rs link cooked tables this harness cannot reach.
macro_rules! pane_stub {
    ($name:ident, $enter:ident, $step:ident) => {
        mod $name {
            use crate::journal::{Step, CIRCLE, CROSS, LEFT, RIGHT};
            pub struct Pane {
                pub open: bool,
                pub arrow: i8,
            }
            impl Pane {
                pub const fn new() -> Self {
                    Self { open: false, arrow: 0 }
                }
                pub fn $enter(&mut self) {
                    self.open = true;
                    self.arrow = 0;
                }
                pub fn $step(&mut self, press: u16) -> Step {
                    if press & CIRCLE != 0 {
                        self.open = false;
                        return Step::Close;
                    }
                    let side = i8::from(press & RIGHT != 0) - i8::from(press & LEFT != 0);
                    if self.arrow != 0 && (side == self.arrow || press & CROSS != 0) {
                        self.open = false;
                        return Step::Pane;
                    }
                    if side != 0 {
                        self.arrow = side;
                    }
                    Step::Stay
                }
            }
        }
    };
}
pane_stub!(inventory, enter_live, step_live);
pane_stub!(game_map, enter, step);
#[path = "../../../game/src/pause.rs"]
mod pause;
fn tap(p: &mut pause::State, s: &mut menu::Settings, b: u16) -> bool {
    p.step(0, s);
    p.step(b, s)
}
#[test]
fn actions_are_edges_and_back_does_not_resume() {
    let mut p = pause::State::new();
    let mut s = menu::Settings::new();
    // Up from Resume: Quit to Menu, Charms, then Cheats.
    for _ in 0..3 {
        tap(&mut p, &mut s, 0x10);
    }
    assert_eq!(pause::row_at(p.row), pause::Row::Cheats);
    tap(&mut p, &mut s, 0x4000);
    assert!(p.cheats);
    tap(&mut p, &mut s, 0x4000);
    assert!(s.cheats.invincible);
    p.step(0x4000, &mut s);
    assert!(s.cheats.invincible);
    for _ in 0..cheats::CHEAT_ROWS {
        tap(&mut p, &mut s, 0x40);
    }
    tap(&mut p, &mut s, 0x4000);
    assert_eq!(p.action, cheats::Action::Restore);
    p.step(0x4000, &mut s);
    assert_eq!(p.action, cheats::Action::None);
    tap(&mut p, &mut s, 0x40);
    tap(&mut p, &mut s, 0x4000);
    assert_eq!(p.action, cheats::Action::AddBlue);
    tap(&mut p, &mut s, 0x40);
    tap(&mut p, &mut s, 0x4000);
    assert_eq!(p.action, cheats::Action::AddGeo);
    tap(&mut p, &mut s, 0x40);
    tap(&mut p, &mut s, 0x4000);
    assert_eq!(p.action, cheats::Action::Reset);
    assert_eq!(s.cheats, cheats::Settings::new());
    assert!(!tap(&mut p, &mut s, 0x2000));
    assert!(!p.cheats);
    assert_eq!(pause::row_at(p.row), pause::Row::Cheats);
    assert!(tap(&mut p, &mut s, 0x2000));
}
#[test]
fn the_volumes_live_on_the_options_page() {
    let mut p = pause::State::new();
    let mut s = menu::Settings::new();
    tap(&mut p, &mut s, 0x40);
    assert_eq!(pause::row_at(p.row), pause::Row::Options);
    tap(&mut p, &mut s, 0x4000);
    assert!(p.options);
    for _ in 0..pause::OPT_MUSIC {
        tap(&mut p, &mut s, 0x40);
    }
    for _ in 0..15 {
        tap(&mut p, &mut s, 0x80);
    }
    tap(&mut p, &mut s, 0x20);
    assert_eq!((s.sfx, s.ambience, s.music, s.master), (10, 10, 1, 10));
    assert_eq!(menu::state::mixed(7, 5), 3);
    assert!(!tap(&mut p, &mut s, 0x2000));
    assert!(!p.options);
    assert!(tap(&mut p, &mut s, 0x2000));
}
