//! NPC conversations and item cards use the real input state without a renderer.
#[path = "../game/src/npc_state.rs"]
mod npc_state;
#[path = "../game/src/item_card.rs"]
mod item_card_state;
/// The voice ids' type (game/src/scene_sfx.rs `Sfx`); the state module only carries them.
mod scene_sfx {
    pub type Sfx = u16;
}
