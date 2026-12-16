//! The Hunter's Journal and the Hunter's choice, compiled and run against the cooked table (data/journal.rs).
//!
//! `game/src/journal.rs` and `game/src/hunter.rs` are part of the `no_std` guest; their own `#[cfg(test)]` tests run
//! here, with `player_data.rs` beside them, as tests/save_runtime.rs compiles it.
#![allow(dead_code)]
#[path = "../game/src/player_data.rs"]
mod player_data;
#[path = "../game/src/journal.rs"]
mod journal;
// The journal's update message is drawn by the HUD message (its timing tests run here too).
#[path = "../game/src/hud_msg.rs"]
mod hud_msg;
#[path = "../game/src/hunter.rs"]
mod hunter;
