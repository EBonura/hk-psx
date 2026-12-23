//! Compile the real chest and pickup runtime against the cooked tables.
//! Presentation is stubbed by `#[cfg(not(test))]`.
#[path = "../game/src/pickups.rs"]
pub mod pickups;
#[path = "../game/src/npc_state.rs"]
mod npc_state;
#[path = "../game/src/item_card.rs"]
mod dialogue;

/// The opened-chest tink is silent here. Count big-item flash requests
/// separately from the grant and banner path in main.rs.
mod scene_sfx {
    include!("../game/src/scene_sfx_event.rs");
    pub fn tink() {}
    pub const SHINY_ITEM_PICKUP: Sfx = 33;
    std::thread_local! {
        static FLASHES: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    }
    pub fn play(event: Sfx) {
        assert_eq!(event, SHINY_ITEM_PICKUP);
        FLASHES.set(FLASHES.get() + 1);
    }
    pub fn flashes() -> u32 {
        FLASHES.get()
    }
}

#[test]
fn big_item_sound_is_on_the_flash_one_second_before_the_grant() {
    for spec in pickups::PICKUPS.iter().filter(|p| p.after_false_knight || p.after_hornet || p.after_hunter) {
        let mut w = pickups::World::new();
        w.enter_scene(spec.scene as usize, &|_| false);
        w.hornet_defeated = true;
        w.hunter_met = true;
        for _ in 0..40 {
            w.shiny_drop_tick(|_| (spec.position, true));
            w.collect(spec.reach, false, true, false, |_| unreachable!());
        }
        w.collect(spec.reach, true, true, false, |_| unreachable!());
        let before = scene_sfx::flashes();
        let big = spec.after_hornet || spec.after_hunter;
        for tick in 1..=160 {
            let grant = w.kneel_tick(false);
            assert_eq!(grant.is_some(), tick == if big { 105 } else { 45 });
            // Ordinary shinies still sound at the grant in main.rs.
            assert_eq!(scene_sfx::flashes() - before, u32::from(big && tick >= 45),
                       "scene {}, tick {tick}", spec.scene);
        }
    }
}

#[test]
fn cloak_inspect_requires_a_fresh_up_or_down_press_even_after_an_interruption() {
    use pickups::{World, PICKUPS};
    let Some(spec) = PICKUPS.iter().find(|p| p.after_hornet) else { return };
    for button in [npc_state::UP, npc_state::DOWN] {
        let mut w = World::new();
        w.enter_scene(spec.scene as usize, &|_| false);
        w.hornet_defeated = true;
        let poll = |w: &mut World, free, bits| {
            let up = bits & npc_state::UP != 0;
            let down = bits & npc_state::DOWN != 0;
            w.collect_pad(spec.reach, free, up, down, true, true, |_| unreachable!());
        };
        poll(&mut w, true, 0);
        poll(&mut w, true, button);
        assert!(w.inspecting_cloak(), "fresh {button:#x}");
        assert!(w.kneel_tick(true).is_none());
        poll(&mut w, false, button);
        poll(&mut w, true, button);
        assert!(!w.kneeling(), "held through recovery {button:#x}");
        poll(&mut w, true, 0);
        poll(&mut w, false, button);
        poll(&mut w, true, button);
        assert!(!w.kneeling(), "pressed while blocked {button:#x}");
        poll(&mut w, true, 0);
        poll(&mut w, true, button);
        assert!(w.inspecting_cloak());
    }
}

#[test]
fn reentering_after_hornet_skips_the_fall_and_offers_the_unclaimed_cloak_once() {
    let Some(spec) = pickups::PICKUPS.iter().find(|p| p.after_hornet) else { return };
    let mut w = pickups::World::new();
    let scene = spec.scene as usize;
    w.enter_scene(scene, &|_| false);
    // The initial visit is still waiting for HORNET LEAVE.
    w.collect(spec.reach, true, true, true, |_| unreachable!());
    assert!(!w.kneeling());
    w.leave();
    w.enter_scene(scene, &|_| false);
    w.hornet_defeated = true;
    w.collect(spec.reach, true, true, true, |_| unreachable!());
    assert!(w.inspecting_cloak());
    let mut taken = None;
    for _ in 0..140 {
        if let Some(item) = w.kneel_tick(false) {
            assert!(taken.replace(item.local as usize).is_none());
        }
    }
    assert!(!w.kneeling());
    assert_eq!(taken, Some(spec.local as usize));
    w.leave();
    w.enter_scene(scene, &|local| Some(local) == taken);
    w.hornet_defeated = true;
    w.collect(spec.reach, true, true, true, |_| unreachable!());
    assert!(!w.kneeling());
}

#[test]
fn city_crest_requires_a_fresh_direction_after_false_knight() {
    let Some(spec) = pickups::PICKUPS.iter().find(|p| p.after_false_knight) else { return };
    // level46:264 Key Giver waits for FK DEATH, then inspect (496)
    // listens for both buttons. Holding one into the unlock is not a press.
    for up in [false, true] {
        let mut w = pickups::World::new();
        w.enter_scene(spec.scene as usize, &|_| false);
        for won in [false, true] {
            w.collect_pad(spec.reach, true, up, !up, won, true, |_| unreachable!());
            assert!(!w.kneeling());
        }
        w.collect_pad(spec.reach, true, false, false, true, true, |_| unreachable!());
        w.collect_pad(spec.reach, true, up, !up, true, true, |_| unreachable!());
        assert!(w.kneeling(), "up={up}");
        assert!(!w.inspecting_cloak());
    }
}

#[test]
fn journal_waits_for_big_get_flash_like_the_cloak() {
    let Some(spec) = pickups::PICKUPS.iter().find(|p| p.after_hunter) else { return };
    assert_eq!(spec.grant, pickups::Grant::Journal);
    let mut w = pickups::World::new();
    w.enter_scene(spec.scene as usize, &|_| false);
    w.hunter_met = true;
    let x = spec.position[0] + 32768;
    for abort in [true, false] {
        for _ in 0..40 {
            w.shiny_drop_tick(|_| (spec.position, true));
            w.collect(spec.reach, false, false, false, |_| unreachable!());
        }
        w.collect(spec.reach, true, false, false, |_| unreachable!());
        assert!(w.kneeling());
        assert!(!w.inspecting_cloak());
        for tick in 1..105 {
            assert!(w.inspect_tick(x, -1, tick == 60, false).is_none(), "early grant at {tick}");
            assert!(w.kneeling(), "Big Get Flash cannot abort on a nonfatal hit");
        }
        let grant = w.inspect_tick(x, -1, false, abort);
        assert_eq!(grant.map(|p| p.grant), (!abort).then_some(spec.grant));
    }
    // Journal waits for GET ITEM MSG END. Select is the action being
    // explained, while only cast, jump and attack answer Detect.
    dialogue::get_item_card(&["Journal", "Select"]);
    let mut poll = |bits| {
        dialogue::card_tick(bits);
        assert!(w.inspect_tick(x, -1, false, false).is_none());
        w.kneeling()
    };
    assert!(poll(0));
    for _ in 1..345 {
        assert!(poll(npc_state::CROSS));
    }
    assert!(poll(0));
    assert!(poll(1)); // Select
    assert!(dialogue::card_modal());
    assert!(poll(npc_state::CIRCLE));
    for _ in 1..60 {
        assert!(poll(0));
    }
    assert!(dialogue::card_modal());
    assert!(poll(0));
    assert!(!dialogue::card_modal());
    let (frames, fps) = pickups::KNEEL_CLIPS[2];
    let up_ticks = (frames.len() as u32 * 60 * 256).div_ceil(fps);
    for tick in 1..=up_ticks {
        assert_eq!(poll(0), tick < up_ticks);
    }
}

#[test]
fn every_inspectable_shiny_uses_the_same_approach_across_view_changes() {
    for spec in pickups::PICKUPS.iter().filter(|p| !p.touch) {
        for side in [-1, 1] {
            let mut w = pickups::World::new();
            let scene = usize::from(spec.scene);
            w.enter_scene(scene, &|id| usize::from(spec.chest) == id);
            if spec.released_by != 0 {
                pickups::release(spec.released_by);
            }
            w.hornet_defeated = true;
            w.hunter_met = true;
            // Supply the Land state for the static approach fixture. The
            // separate trajectory test exercises moving reach on real flings.
            w.grubsong_tick(true, false, |at| (at, true));
            let sample = |w: &mut pickups::World, free, press| {
                w.collect_pad(spec.reach, free, press && side < 0, press && side > 0, true, true, |_| unreachable!());
            };
            for _ in 0..40 {
                w.shiny_drop_tick(|_| (spec.position, true));
                w.tick_chests(|_| unreachable!());
                sample(&mut w, true, false);
            }
            sample(&mut w, false, true);
            sample(&mut w, true, true);
            assert!(!w.kneeling(), "held through a control lock in {scene}");
            sample(&mut w, true, false);
            sample(&mut w, true, true);
            let mut x = spec.position[0] + side * 5000;
            for tick in 0..8 {
                // The same scene, even during a walk, cannot reseat the item.
                w.enter_scene(scene, &|_| panic!("unexpected restore"));
                assert!(w.inspect_tick(x, side, false, false).is_none());
                let walk = w.approach.expect("the kneel skipped Check Proximity");
                assert_eq!(walk.pose(), if tick < 2 { (false, tick) } else { (true, tick - 2) });
                x += walk.direction() * (npc_state::WALK_SPEED / 60);
            }
            let mut grants = 0;
            for tick in 1..=160 {
                w.enter_scene(scene, &|_| unreachable!());
                if let Some(item) = w.inspect_tick(x, -side, false, false) {
                    assert_eq!(item.grant, spec.grant);
                    if spec.after_false_knight {
                        assert_eq!(tick, 45);
                    }
                    grants += 1;
                }
            }
            assert_eq!(grants, 1, "scene {scene}");
            assert!(!w.kneeling());
            sample(&mut w, true, false);
            sample(&mut w, true, true);
            assert!(!w.kneeling(), "a taken shiny cannot repeat in scene {scene}");
        }
    }
}

#[test]
fn cloak_approach_walks_away_then_turns_before_hero_down() {
    let Some(spec) = pickups::PICKUPS.iter().find(|p| p.after_hornet) else { return };
    let x = spec.position[0];
    for side in [-1, 1] {
        let mut w = pickups::World::new();
        w.enter_scene(spec.scene as usize, &|_| false);
        w.hornet_defeated = true;
        w.collect(spec.reach, true, true, true, |_| unreachable!());
        let mut at = x + side * 5000;
        for tick in 0..8 {
            assert!(w.inspect_tick(at, side, false, false).is_none());
            let walk = w.approach.expect("the kneel skipped Check Proximity");
            assert_eq!(walk.pose(), if tick < 2 { (false, tick) } else { (true, tick - 2) });
            assert_eq!(walk.facing(), if tick < 2 { side } else { -side });
            at += walk.direction() * (npc_state::WALK_SPEED / 60);
        }
        assert!((at - x) * side >= 16384);
        for _ in 0..104 {
            assert!(w.inspect_tick(at, -side, false, false).is_none());
            assert!(w.approach.is_none());
        }
        assert_eq!(w.inspect_tick(at, -side, false, false).unwrap().grant, spec.grant);
    }
}

#[test]
fn blocked_cloak_walk_times_out_and_damage_cancels_the_approach() {
    let Some(spec) = pickups::PICKUPS.iter().find(|p| p.after_hornet) else { return };
    let at = spec.position[0] + 5000;
    let mut w = pickups::World::new();
    w.enter_scene(spec.scene as usize, &|_| false);
    w.hornet_defeated = true;
    w.collect(spec.reach, true, true, true, |_| unreachable!());
    assert!(w.inspect_tick(at, -1, false, false).is_none());
    assert_eq!(w.approach.unwrap().direction(), 1);
    assert!(w.inspect_tick(at, 1, true, false).is_none());
    assert!(!w.kneeling() && w.approach.is_none());
    w.collect(spec.reach, false, true, true, |_| unreachable!());
    w.collect(spec.reach, true, true, true, |_| unreachable!());
    for _ in 0..60 {
        assert!(w.inspect_tick(at, 1, false, false).is_none());
        assert_eq!(w.approach.unwrap().direction(), 1);
    }
    for _ in 0..6 {
        assert!(w.inspect_tick(at, 1, false, false).is_none());
        assert_eq!(w.approach.unwrap().direction(), 0);
        assert_eq!(w.approach.unwrap().facing(), -1);
    }
    assert!(w.inspect_tick(at, -1, false, false).is_none());
    assert!(w.kneeling() && w.approach.is_none());
}

#[test]
fn cloak_flash_survives_a_hit_but_never_grants_on_death() {
    let Some(spec) = pickups::PICKUPS.iter().find(|p| p.after_hornet) else { return };
    let at = spec.position[0] + 32768;
    for abort in [false, true] {
        let mut w = pickups::World::new();
        w.enter_scene(spec.scene as usize, &|_| false);
        w.hornet_defeated = true;
        w.collect(spec.reach, true, true, true, |_| unreachable!());
        for tick in 1..105 {
            assert!(w.inspect_tick(at, -1, tick >= 46, abort && tick == 75).is_none());
        }
        let granted = w.inspect_tick(at, -1, true, false);
        assert_eq!(granted.is_some(), !abort);
        if abort {
            w.collect(spec.reach, false, true, true, |_| unreachable!());
            w.collect(spec.reach, true, true, true, |_| unreachable!());
            assert!(w.inspecting_cloak());
        }
    }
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
    // Hero Down still listens for damage up to the flash boundary.
    for _ in 0..44 {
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
    dialogue::get_item_card(&["Cloak", "Dash"]);
    // interact() updates the card before the kneeling animation.
    for tick in 1..=560 {
        dialogue::card_tick(if tick == 501 { npc_state::CROSS } else { 0 });
        assert!(dialogue::card_modal());
        assert!(w.kneel_tick(tick == 150).is_none());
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

#[test]
fn grubfather_issues_the_fifth_piece_before_the_separate_touch() {
    use pickups::{Grant, World, PICKUPS};
    let Some(piece) = PICKUPS.iter().find(|p| p.grub_piece) else {
        // The tiny, uncooked fixture in test_pickups.py has no Grubfather room.
        return;
    };
    assert_eq!((piece.scene, piece.local, piece.grant), (30, 0, Grant::MaskShard));
    let body = |x, y| [x - 16384, y - 91136, x + 16384, y - 7168];
    let x = (piece.reach[0] + piece.reach[2]) / 2;
    let y = (piece.reach[1] + piece.reach[3]) / 2;
    let far = body(40 * 65536, 222208);
    let floor = body(x, 222208);
    let touch = body(x, y + 32768);
    let corner = body(x + 16384 + 30000, y + 91136 + 30000);
    let mut world = World::new();
    let visible = |w: &World| {
        let mut count = 0;
        w.visible(|_, point, _| {
            assert_eq!(point, piece.position);
            count += 1;
        });
        count
    };
    world.enter_scene(30, &|_| false);
    for _ in 0..500 {
        world.collect_pad(touch, true, true, false, true, true, |_| panic!("ordinary pickup"));
        assert!(world.grub_piece_tick(false, false, touch).is_none());
    }
    assert_eq!(visible(&world), 0);
    for _ in 0..243 {
        assert!(world.grub_piece_tick(true, false, far).is_none());
    }
    assert_eq!(visible(&world), 0);
    assert!(world.grub_piece_tick(true, false, far).is_none());
    assert_eq!(visible(&world), 1);
    for _ in 0..30 {
        assert!(world.grub_piece_tick(true, false, touch).is_none());
        assert!(!world.kneeling());
    }
    world.enter_scene(4, &|_| false);
    world.enter_scene(30, &|_| false);
    for _ in 0..342 {
        assert!(world.grub_piece_tick(true, false, far).is_none());
    }
    for (b, blocked) in [(floor, false), (corner, false), (touch, true), (touch, false), (far, false)] {
        assert!(world.grub_piece_tick(true, blocked, b).is_none());
        assert!(!world.kneeling());
        assert_eq!(visible(&world), 1);
    }
    assert!(world.grub_piece_tick(true, false, touch).is_none());
    assert!(world.kneeling());
    assert_eq!(visible(&world), 0);
    for _ in 0..35 {
        assert!(world.grub_piece_tick(true, false, touch).is_none());
        assert!(world.kneeling());
    }
    let got = world.grub_piece_tick(true, false, touch).unwrap();
    assert_eq!(got.grant, Grant::MaskShard);
    assert!(!world.kneeling());
    assert!(world.grub_piece_tick(true, false, touch).is_none());
    world.enter_scene(4, &|_| false);
    world.enter_scene(30, &|local| local == usize::from(got.local));
    for _ in 0..350 {
        assert!(world.grub_piece_tick(true, false, touch).is_none());
        assert_eq!(visible(&world), 0);
    }
}

#[test]
fn grub_piece_idle_subscribes_to_enter_without_replaying_an_existing_contact() {
    use pickups::{World, PICKUPS};
    let Some(piece) = PICKUPS.iter().find(|p| p.grub_piece) else { return };
    let x = (piece.reach[0] + piece.reach[2]) / 2;
    let y = (piece.reach[1] + piece.reach[3]) / 2;
    let touch = [x - 16384, y - 32768, x + 16384, y + 32768];
    let far = [0, 0, 65536, 65536];
    for (revisit, visible_at) in [(false, 244), (true, 311)] {
        let mut w = World::new();
        w.enter_scene(30, &|_| false);
        assert!(w.grub_piece_tick(false, false, far).is_none());
        if revisit {
            assert!(w.grub_piece_tick(true, false, far).is_none());
            w.enter_scene(4, &|_| false);
            w.enter_scene(30, &|_| false);
        }
        for tick in 1..=visible_at + 36 {
            let body = if tick < visible_at + 30 { far } else { touch };
            assert!(w.grub_piece_tick(true, false, body).is_none());
            assert!(!w.kneeling(), "existing contact replayed at {tick}");
            let mut visible = false;
            w.visible(|_, _, _| visible = true);
            assert_eq!(visible, tick >= visible_at, "revisit={revisit}, tick={tick}");
        }
        assert!(w.grub_piece_tick(true, false, far).is_none());
        assert!(w.grub_piece_tick(true, false, touch).is_none());
        assert!(w.kneeling());
    }
}

#[test]
fn grub_piece_accepts_a_fresh_contact_on_the_first_idle_tick() {
    use pickups::{World, PICKUPS};
    let Some(piece) = PICKUPS.iter().find(|p| p.grub_piece) else { return };
    let x = (piece.reach[0] + piece.reach[2]) / 2;
    let y = (piece.reach[1] + piece.reach[3]) / 2;
    let touch = [x - 16384, y - 32768, x + 16384, y + 32768];
    let far = [0, 0, 65536, 65536];
    for (issued_on_entry, idle_at) in [(false, 275), (true, 342)] {
        let mut w = World::new();
        w.enter_scene(30, &|_| false);
        if !issued_on_entry {
            assert!(w.grub_piece_tick(false, false, far).is_none());
        }
        for _ in 1..idle_at {
            assert!(w.grub_piece_tick(true, false, far).is_none());
        }
        assert!(!w.kneeling());
        assert!(w.grub_piece_tick(true, false, touch).is_none());
        assert!(w.kneeling());
    }
}

#[path = "../game/src/sine.rs"]
mod sine;
#[path = "../game/src/geo.rs"]
mod geo;

#[test]
fn grubsong_flies_only_when_issued_and_waits_for_a_fresh_inspect_after_landing() {
    use hk_sim::ONE;
    use pickups::{Grant, World, PICKUPS};
    let Some(song) = PICKUPS.iter().find(|p| p.grant == Grant::Charm(3)) else { return };
    assert_eq!((song.scene, song.local), (30, 1));
    let coin = geo::CoinSpec {
        value: 1, gravity: -90 * ONE, half: [ONE / 4; 2], body_offset: [0; 2],
        pickup_offset: [0; 2], pickup_half: [ONE / 4; 2],
        bounce: ONE / 2, threshold: ONE, friction: 13107,
    };
    let params = geo::Params { coins: [coin; 3], pickup_ticks: 15, wallet_max: 99999 };
    let far = [0; 4];
    let coverage = [0, 0, 70 * ONE, 40 * ONE];
    let body = |x| [x - ONE / 4, 2 * ONE, x + ONE / 4, 3 * ONE];
    let mut w = World::new();
    let mut g = geo::World::new();
    w.enter_scene(30, &|_| false);
    w.grubsong_tick(false, false, |_| unreachable!());
    w.collect_pad(song.reach, true, true, false, true, true, |_| unreachable!());
    w.visible(|_, _, _| panic!("visible before reward 10"));
    assert!(!w.kneeling());
    for seed in 1..=64 {
        let mut at = song.position;
        for step in 0..300 {
            w.grubsong_tick(true, false, |origin| {
                let result = g.grubsong(30, origin, seed + step);
                at = result.0;
                if step == 0 {
                    assert_eq!(result, (origin, false));
                }
                if step == 299 {
                    assert!(result.1);
                    assert_eq!(at[1], 2 * ONE + 17203);
                }
                result
            });
            w.collect_pad(body(at[0]), true, true, false, true, true, |_| unreachable!());
            assert!(!w.kneeling(), "held UP");
            let mut visible = None;
            w.visible(|_, pos, _| visible = Some(pos));
            assert_eq!(visible, Some(at));
            g.tick(30, params, far, [0; 2], coverage, 1, |_| [0, 2 * ONE, 70 * ONE, 2 * ONE]);
        }
        assert_eq!((g.wallet(), g.active()), (0, 0));
        w.collect_pad(body(at[0]), true, false, false, true, true, |_| unreachable!());
        w.collect_pad(body(at[0]), true, false, true, true, true, |_| unreachable!());
        assert!(w.kneeling());
        let x = at[0] + ONE / 2;
        let abort = seed < 64;
        for _ in 0..44 {
            assert!(w.inspect_tick(x, -1, false, false).is_none());
        }
        let got = w.inspect_tick(x, -1, abort, false);
        if abort {
            assert!(got.is_none());
            assert!(!w.kneeling());
            w.enter_scene(4, &|_| false);
            g.leave_scene(30, params);
            w.enter_scene(30, &|_| false);
        } else {
            assert_eq!(got.unwrap().grant, Grant::Charm(3));
        }
    }
    for owned in [false, true] {
        w.enter_scene(4, &|_| false);
        w.enter_scene(30, &|local| !owned && local == 1);
        w.grubsong_tick(true, owned, |_| panic!("flung after claim"));
        w.collect_pad(far, true, false, false, true, true, |_| unreachable!());
        w.visible(|_, _, _| panic!("visible after claim"));
    }
}

#[test]
fn grubsong_clears_the_lower_views_roof_and_lands_on_the_cooked_floor() {
    use hk_sim::ONE;
    use pickups::{Grant, PICKUPS};
    let Some(song) = PICKUPS.iter().find(|p| p.grant == Grant::Charm(3)) else { return };
    let root = std::path::Path::new(file!()).parent().unwrap().join("../data/regions");
    let mut union = Vec::new();
    let mut lower = Vec::new();
    for chunk in 466..=471 {
        let data = std::fs::read(root.join(format!("chunk_{chunk}.hk"))).unwrap();
        assert_eq!(&data[..8], b"HKROOM02");
        let word = |at| i32::from_le_bytes(data[at..at + 4].try_into().unwrap());
        let count = |i: usize| word(8 + 4 * i) as usize;
        let start = 40 + 16 * count(1) + 44 * count(2) + 20 * count(3) + 16 * count(4);
        for i in 0..count(5) {
            let edge: [i32; 4] = core::array::from_fn(|k| word(start + 16 * i + 4 * k));
            if chunk == 467 { lower.push(edge); }
            if !union.contains(&edge) { union.push(edge); }
        }
    }
    let coin = geo::CoinSpec {
        value: 1, gravity: -90 * ONE, half: [ONE / 4; 2], body_offset: [0; 2],
        pickup_offset: [0; 2], pickup_half: [ONE / 4; 2],
        bounce: ONE / 2, threshold: ONE, friction: 13107,
    };
    let params = geo::Params { coins: [coin; 3], pickup_ticks: 15, wallet_max: 99999 };
    // Include up to 0.40 half extent and 0.50 units of motion per
    // step in each direction. No skipped roof, wall, slope or floor.
    for &[x, y, xx, yy] in &union {
        let pad = 19 * ONE / 20;
        assert!(x.max(xx) < 33 * ONE - pad || x.min(xx) > 43 * ONE + pad
            || y.max(yy) < 16 * ONE - pad || y.min(yy) > 19 * ONE + pad,
            "Grubsong flight pocket intersects {:?}", [x, y, xx, yy]);
    }
    let apron = [20 * ONE, -10 * ONE, 50 * ONE, 16 * ONE];
    let all = [-4 * ONE, -10 * ONE, 74 * ONE, 31 * ONE];
    // The Geo showers originate at two heights directly under the
    // same opening. Compare their paths against the complete room.
    // Use the level68 denomination sizes without requiring a cooked
    // data/geo.rs when this target is compiled with the fixture table.
    let coin_spec = |value, gravity, offset, half, bounce| geo::CoinSpec {
        value, gravity, body_offset: offset, half, pickup_offset: offset, pickup_half: half,
        bounce, threshold: ONE, friction: 13107,
    };
    let money = geo::Params { coins: [
        coin_spec(1, -90 * ONE, [-768,-3840], [14592,14592], 45875),
        coin_spec(5, -90 * ONE, [-768,0], [16128,26112], 39322),
        coin_spec(25, -105 * ONE, [768,0], [22272,23040], 26214),
    ], pickup_ticks: 15, wallet_max: 9999999 };
    let fling = geo::Fling { speed: [20*ONE,25*ONE], angle: [80*ONE,100*ONE], spread: [0,0] };
    for y in [955619,1017415] {
        let mut a = geo::World::new();
        let mut b = geo::World::new();
        for w in [&mut a, &mut b] {
            assert!(w.spawn_chest(30, 0x4000_0001, [2512650,y], fling, [21,21,21]));
        }
        for t in 0..300 {
            let p = money;
            a.tick(30, p, [0; 4], [0; 2], apron, lower.len(), |i| lower[i]);
            b.tick(30, p, [0; 4], [0; 2], all, union.len(), |i| union[i]);
            assert_eq!(a.active(), b.active());
            for (c,d) in a.coins().zip(b.coins()) {
                assert_eq!((c.x,c.y,c.vx,c.vy), (d.x,d.y,d.vx,d.vy), "Geo 467 vs full room, y={y} tick={t}");
            }
        }
        assert_eq!(a.active(), 63);
        assert!(a.coins().all(|c| c.landed && c.y < 3 * ONE));
    }
    // In an unrelated room a coin over the top of the apron falls back into it (`kept_in_view`), and one well past its side,
    // over ground that is not loaded, waits where it is.
    let settle = |x: i32| {
        let mut other = geo::World::new();
        assert!(other.spawn_chest(31, 1, [x, 17*ONE], fling, [1,0,0]));
        for _ in 0..60 {
            other.tick(31, money, [0; 4], [0; 2], apron, 0, |_| unreachable!());
        }
        let coin = other.coins().next().unwrap();
        (coin.x, coin.y)
    };
    assert!(settle(38*ONE).1 < 16*ONE);
    assert_eq!(settle(52*ONE), (52*ONE,17*ONE));
    for seed in 1..=128 {
        let mut a = geo::World::new();
        let mut b = geo::World::new();
        for t in 0..300 {
            let actual = a.grubsong(30, song.position, seed);
            let expected = b.grubsong(30, song.position, seed);
            assert_eq!(actual, expected, "467 vs all six views at tick {t}, seed {seed}");
            if t == 299 {
                assert!(actual.1);
                assert_eq!(actual.0[1], 2 * ONE + 17203);
            }
            a.tick(30, params, [0; 4], [0; 2], apron, lower.len(), |i| lower[i]);
            b.tick(30, params, [0; 4], [0; 2], all, union.len(), |i| union[i]);
        }
    }
}

#[test]
fn fury_flies_both_ways_and_settles_inside_the_cooked_kings_pass_chamber() {
    use hk_sim::ONE;
    use pickups::{Grant, PICKUPS, World};
    let Some(fury) = PICKUPS.iter().find(|p| p.scene == 0 && p.grant == Grant::Charm(6)) else { return };
    // Pre-cook tests can still have the old synthetic right-hand endpoint.
    if fury.fling.is_some() { return; }
    let data = std::fs::read(std::path::Path::new(file!()).parent().unwrap().join("../data/regions/chunk_24.hk")).unwrap();
    let word = |at| i32::from_le_bytes(data[at..at + 4].try_into().unwrap());
    let count = |i: usize| word(8 + 4 * i) as usize;
    let start = 40 + 16 * count(1) + 44 * count(2) + 20 * count(3) + 16 * count(4);
    let edge = |i: usize| core::array::from_fn(|k| word(start + 16 * i + 4 * k));
    let coin = geo::CoinSpec {
        value: 1, gravity: -90 * ONE, half: [ONE / 4; 2], body_offset: [0; 2],
        pickup_offset: [0; 2], pickup_half: [ONE / 4; 2],
        bounce: ONE / 2, threshold: ONE, friction: 13107,
    };
    let params = geo::Params { coins: [coin; 3], pickup_ticks: 15, wallet_max: 99999 };
    let coverage = [168 * ONE, 11 * ONE, 192 * ONE, 27 * ONE];
    let mut sides = [0; 2];
    let origin = fury.position;
    for seed in 0..128 {
        let mut g = geo::World::new();
        let mut apex = 0;
        let mut w = World::new();
        w.enter_scene(0, &|id| id == usize::from(fury.chest));
        for tick in 0..=240 {
            let mut result = None;
            w.shiny_drop_tick(|at| {
                let state = g.shiny_drop(0, at, seed + tick);
                result = Some(state);
                state
            });
            let (pos, landed) = result.unwrap();
            let body = [pos[0] - ONE / 4, pos[1], pos[0] + ONE / 4, pos[1] + ONE];
            let mut visible = None;
            w.visible(|_, at, _| visible = Some(at));
            assert_eq!(visible, Some(pos));
            w.collect_pad(body, true, true, false, true, true, |_| unreachable!());
            assert!(!w.kneeling(), "held UP must not collect a flying or settling body");
            apex = apex.max(pos[1]);
            if tick == 0 { assert_eq!((pos, landed), (origin, false)); }
            if tick == 240 {
                assert!(landed && pos[1] > coverage[1], "seed {seed}: {pos:?}, apex {apex}, landed {landed}");
                assert!(apex > origin[1] + 3 * ONE, "seed {seed}: {pos:?}, apex {apex}");
                sides[usize::from(pos[0] > origin[0])] += 1;
                w.collect_pad(body, true, false, false, true, true, |_| unreachable!());
                w.collect_pad(body, true, false, true, true, true, |_| unreachable!());
                assert!(w.kneeling());
            }
            g.tick(0, params, [0; 4], [0; 2], coverage, count(5), edge);
        }
        assert_eq!((g.wallet(), g.active()), (0, 0));
    }
    assert!(sides.into_iter().all(|n| n > 0));
}

#[test]
fn journal_and_egg_wait_for_release_then_settle_in_their_cooked_chambers() {
    use hk_sim::ONE;
    let root = std::path::Path::new(file!()).parent().unwrap().join("../data/regions");
    let coin = geo::CoinSpec {
        value: 1, gravity: -90 * ONE, half: [ONE / 4; 2], body_offset: [0; 2],
        pickup_offset: [0; 2], pickup_half: [ONE / 4; 2],
        bounce: ONE / 2, threshold: ONE, friction: 13107,
    };
    let params = geo::Params { coins: [coin; 3], pickup_ticks: 15, wallet_max: 99999 };
    let mut positions = std::collections::BTreeMap::new();
    for (scene, chunk, bounds) in [
        (42, 619, [91, 38, 121, 64]), (42, 620, [115, 38, 145, 64]),
        (42, 608, [91, 22, 121, 48]), (42, 609, [115, 22, 145, 48]),
        (52, 823, [43, 22, 73, 48]), (52, 822, [19, 22, 49, 48]),
    ] {
        let Some(spec) = pickups::PICKUPS.iter().find(|p| usize::from(p.scene) == scene) else { continue };
        let origin = spec.fling.unwrap();
        let data = std::fs::read(root.join(format!("chunk_{chunk}.hk"))).unwrap();
        let word = |at| i32::from_le_bytes(data[at..at + 4].try_into().unwrap());
        let count = |i: usize| word(8 + 4 * i) as usize;
        let start = 40 + 16 * count(1) + 44 * count(2) + 20 * count(3) + 16 * count(4);
        let edge = |i: usize| core::array::from_fn(|k| word(start + 16 * i + 4 * k));
        let mut sides = [0; 2];
        for seed in 0..128 {
            let mut g = geo::World::new();
            let mut w = pickups::World::new();
            w.enter_scene(scene, &|_| false);
            let sample = |w: &mut pickups::World| w.collect_pad([0;4], true, false, false, true, true, |_| unreachable!());
            sample(&mut w);
            w.shiny_drop_tick(|_| panic!("early release"));
            if scene == 42 { pickups::release(spec.released_by); } else { w.hunter_met = true; }
            sample(&mut w);
            for tick in 0..=240 {
                let mut at = None;
                w.shiny_drop_tick(|from| {
                    assert_eq!(from, origin);
                    let state = g.shiny_drop(scene, from, seed + tick);
                    at = Some(state);
                    state
                });
                let (pos, landed) = at.unwrap();
                if let Some(prev) = positions.insert((scene, seed, tick), pos) { assert_eq!(prev,pos,"chunk {chunk}, seed {seed}, tick {tick}"); }
                let body = [pos[0] - ONE / 4, pos[1], pos[0] + ONE / 4, pos[1] + ONE];
                if tick == 2 {
                    assert!(pos[1] > origin[1], "scene {scene} chunk {chunk} seed {seed} pos {pos:?} vs {origin:?}");
                    sides[usize::from(pos[0] > origin[0])] += 1;
                }
                if !landed {
                    w.collect_pad(body, true, tick % 2 == 0, false, true, true, |_| unreachable!());
                    assert!(!w.kneeling(), "midair inspect");
                }
                if tick == 240 {
                    assert!(landed, "scene {scene} chunk {chunk} seed {seed} pos {pos:?}");
                    sample(&mut w);
                    w.collect_pad(body, true, false, true, true, true, |_| unreachable!());
                    assert!(w.kneeling());
                }
                g.tick(scene, params, [0; 4], [0; 2], bounds.map(|v| v * ONE), count(5), edge);
            }
        }
        if scene == 52 {
            assert_eq!(sides, [128, 0], "both Fling? transitions select Fling R");
        } else {
            assert!(sides.into_iter().all(|n| n > 0));
        }
    }
}
