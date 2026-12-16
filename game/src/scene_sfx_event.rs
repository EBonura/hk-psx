/// A scene sound event (the cooked catalogue's index, `EVENTS` of them): wider than a byte, the catalogue passed 256.
/// Included by scene_sfx.rs; tests/npc_state_runtime.rs loads it as its `scene_sfx` module.
pub type Sfx = u16;
