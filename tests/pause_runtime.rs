//! The pause list (game/src/pause.rs) and its own tests, compiled against the real charm board, cheats, settings and
//! Inventory pane. The Journal and Map panes are reduced to what the list asks of them (open, their arrow, Circle);
//! their own behaviour is tested in journal_runtime.rs and mapper_runtime.rs.
#![allow(dead_code, static_mut_refs, unexpected_cfgs, clippy::all)]
pub mod dialogue {
    pub const CAP: usize = 480;
}
#[path = "../game/src/charms.rs"]
pub mod charms;
#[path = "../game/src/shop.rs"]
pub mod shop;
#[path = "../game/src/menu_text.rs"]
pub mod menu_text;
#[path = "../game/src/player_data.rs"]
pub mod player_data;
include!("../data/params.rs");
#[path = "../game/src/cheats.rs"]
mod cheats;
#[path = "../game/src/hero_params.rs"]
mod hero_params;
#[path = "../game/src/inventory.rs"]
pub mod inventory;
/// `menu::Settings` is menu.rs's re-export of menu_state.rs's.
#[path = "../game/src/menu_state.rs"]
pub mod menu;
pub mod save {
    pub const PROFILES: usize = 4;
}
pub mod journal {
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
        pub fn step_live(&mut self, press: u16, _: u16) -> Step {
            if press & CIRCLE != 0 {
                self.open = false;
                return Step::Close;
            }
            Step::Stay
        }
    }
    pub fn owned() -> bool {
        true
    }
}
pub mod game_map {
    pub struct Pane {
        pub open: bool,
        pub arrow: i8,
    }
    impl Pane {
        pub const fn new() -> Self {
            Self { open: false, arrow: 0 }
        }
        pub fn enter(&mut self) {
            self.open = true;
        }
        pub fn step(&mut self, press: u16) -> crate::journal::Step {
            if press & crate::journal::CIRCLE != 0 {
                self.open = false;
                return crate::journal::Step::Close;
            }
            crate::journal::Step::Stay
        }
    }
    pub fn pane_owned() -> bool {
        true
    }
}
// inventory.rs's `_live` pair reads the live wallet and store, outside test builds; here an empty pocket.
impl inventory::Pane {
    pub fn enter_live(&mut self) {
        self.enter(0, |_| 0);
    }
    pub fn step_live(&mut self, press: u16) -> journal::Step {
        self.step(press)
    }
}
#[path = "../game/src/pause.rs"]
pub mod pause;
