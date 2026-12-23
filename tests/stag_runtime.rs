//! Native run of the stag stations (`game/src/stag.rs`) against the cooked table (`data/stag.rs`). The guest half (the one
//! station, its telemetry, its sounds and its drawing) is out of the test build.
#![allow(dead_code)]
#[path = "../game/src/stag.rs"]
mod stag;
