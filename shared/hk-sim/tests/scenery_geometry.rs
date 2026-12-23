#![allow(dead_code)] // includes the game module by path to run its tests
#[allow(clippy::all, unexpected_cfgs)] // game source, linted with the game
#[path = "../../../game/src/scenery_geometry.rs"]
mod scenery_geometry;
#[path = "../../../game/src/packet_budget.rs"]
mod packet_budget;
