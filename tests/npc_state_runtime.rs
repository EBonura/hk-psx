//! NPC conversations and item cards use the real input state without a renderer.
/// The guest's scene sound event type, from the file scene_sfx.rs includes (the rest of that module drives the SPU).
mod scene_sfx {
    include!("../game/src/scene_sfx_event.rs");
}
#[path = "../game/src/npc_state.rs"]
mod npc_state;
#[path = "../game/src/item_card.rs"]
mod item_card_state;
