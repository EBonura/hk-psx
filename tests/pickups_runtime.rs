//! Compile the real chest and pickup runtime against the cooked tables.
//! Presentation is stubbed by `#[cfg(not(test))]`.
#[path = "../game/src/pickups.rs"]
pub mod pickups;
#[path = "../game/src/npc_state.rs"]
mod npc_state;
#[path = "../game/src/item_card.rs"]
mod dialogue;

/// The opened-chest tink (game/src/scene_sfx.rs), silent here.
mod scene_sfx {
    include!("../game/src/scene_sfx_event.rs");
    pub fn tink() {}
}

#[test]
fn cloak_grant_follows_big_get_flash_and_hero_up_waits_for_the_panel() {
    use pickups::{World, PICKUPS};
    let Some(spec) = PICKUPS.iter().find(|p| p.after_hornet) else {
        return; // Reduced test tables don't include Fungus1_04.
    };
    let mut w = World::new();
    w.enter_scene(spec.scene as usize, &|_| false);
    w.hornet_defeated = true;
    w.collect(spec.reach, true, true, true, |_| panic!("UP must only start inspection"));
    assert!(w.inspecting_cloak());
    // A cancelled attempt must not strand an ungranted ability.
    for _ in 0..75 {
        assert!(w.kneel_tick(false).is_none());
    }
    assert!(w.kneel_tick(true).is_none());
    assert!(!w.inspecting_cloak());
    w.collect(spec.reach, false, true, true, |_| unreachable!());
    w.collect(spec.reach, true, true, true, |_| unreachable!());
    assert!(w.inspecting_cloak());
    for tick in 1..105 {
        assert!(w.kneel_tick(false).is_none(), "grant at {tick}");
    }
    assert_eq!(w.kneel_tick(false).unwrap().grant, spec.grant);
    dialogue::cloak_card(&["Cloak", "Dash"]);
    // interact() updates the card before the kneeling animation.
    for tick in 1..=560 {
        dialogue::card_tick(if tick == 501 { npc_state::CROSS } else { 0 });
        assert!(dialogue::card_modal());
        assert!(w.kneel_tick(false).is_none());
        assert!(w.kneeling());
    }
    for tick in 0..25 {
        dialogue::card_tick(0);
        assert!(!dialogue::card_modal());
        assert!(w.kneel_tick(false).is_none());
        assert!(w.kneeling(), "unlocked after {tick} ticks of Hero Up");
    }
    assert!(w.kneel_tick(false).is_none());
    assert!(!w.kneeling());
    assert!(!w.inspecting_cloak());
    w.collect(spec.reach, false, true, true, |_| unreachable!());
    w.collect(spec.reach, true, true, true, |_| unreachable!());
    assert!(!w.kneeling());
}
