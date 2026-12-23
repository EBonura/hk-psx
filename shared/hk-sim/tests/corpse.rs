use hk_sim::{Corpse, CorpsePhase, CorpseSpec, ONE};
const SPEC: CorpseSpec = CorpseSpec {
    air_clip: 13,
    land_clip: 14,
    bounds: [-46080, -55296, 47104, 4096],
    spawn_offset: [0, 32768],
    bounce_factor: 19661,
    fling_speed: 15 * hk_sim::ONE,
    gravity: 48 * hk_sim::ONE,
    breaker: false,
    smash_bounces: 0,
    remove_after_land: 0,
    hold_ticks: 0,
};
fn floor(_: usize) -> [i32; 4] {
    [-100 * ONE, 0, 100 * ONE, 0]
}

#[test]
fn turret_soft_contact_is_a_single_rebound_without_resting_chatter() {
    let turret = CorpseSpec {
        bounds: [-29245, -19436, 25149, 22508], spawn_offset: [0; 2],
        gravity: 42 * ONE, bounce_factor: 52429, fling_speed: 10 * ONE,
        ..SPEC
    };
    for seed in 0..256 {
        for (vy, bounce) in [(6_553, false), (6_554, false), (6_555, true), (ONE / 2, true)] {
            let mut body = Corpse::spawn(turret, 0, 19436, 3, 1, seed);
            body.vy = -vy;
            let mut control = body;
            control.tick(turret, 1, floor);
            assert_eq!(control.bounce_stamp(), seed);
            body.tick_with_threshold(turret, 1, floor, 6_554);
            assert_eq!(body.bounce_stamp() != seed, bounce);
            assert_eq!(body.vy > 0, bounce);
            for _ in 0..180 {
                body.tick_with_threshold(turret, 1, floor, 6_554);
            }
            let stamp = body.bounce_stamp();
            for _ in 0..60 {
                body.tick_with_threshold(turret, 1, floor, 6_554);
            }
            assert_eq!(body.bounce_stamp(), stamp, "continued rebound at seed {seed} speed {vy}");
            assert_eq!(body.vy, 0);
        }
    }
}
#[test]
fn source_launch_cardinals_and_animation_switch_are_bounded() {
    let right = Corpse::spawn(SPEC, 0, 2 * ONE, 0, 1, 12546);
    let left = Corpse::spawn(SPEC, 0, 2 * ONE, 0, -1, 12546);
    assert_eq!((right.vx, right.vy), (491520, 851338));
    assert_eq!((left.vx, left.vy), (-491520, 851338));
    assert_eq!(right.y, 2 * ONE + 32768);
    assert_eq!(right.clip(SPEC), 13);
    let down = Corpse::spawn(SPEC, 0, 2 * ONE, 3, 1, 12546);
    assert_eq!((down.vx, down.vy), (0, -15 * ONE));
    for seed in 0..1000 {
        let up = Corpse::spawn(SPEC, 0, 2 * ONE, 2, 1, seed);
        assert!(up.vx.abs() <= 330765);
        assert!(up.vy >= 1234360 && up.vy <= 1277952);
    }
}
#[test]
fn landed_corpse_keeps_original_final_sprite_after_one_second_and_long_wait() {
    let mut c = Corpse::spawn(SPEC, 0, 2 * ONE, 0, 1, 12546);
    for _ in 0..300 {
        c.tick(SPEC, 1, floor);
        if c.phase == CorpsePhase::Land {
            break;
        }
    }
    assert_eq!(c.phase, CorpsePhase::Land);
    assert_eq!(c.animation_tick, 0);
    assert_eq!(c.clip(SPEC), 14);
    for _ in 0..59 {
        c.tick(SPEC, 1, floor);
    }
    assert_eq!(c.phase, CorpsePhase::Land);
    c.tick(SPEC, 1, floor);
    assert_eq!(c.phase, CorpsePhase::Rest);
    for _ in 0..3600 {
        c.tick(SPEC, 1, floor);
    }
    assert!(c.visible());
    assert_eq!(c.clip(SPEC), 14);
    assert!(c.vx.abs() < ONE);
    assert!((c.y + SPEC.bounds[1]).abs() < ONE / 10);
}
#[test]
fn unsupported_void_does_not_create_a_floor_and_source_air_limit_removes() {
    let mut c = Corpse::spawn(SPEC, 0, 0, 3, 1, 12546);
    for _ in 0..120 {
        c.tick(SPEC, 0, |_| panic!());
    }
    assert_eq!(c.phase, CorpsePhase::Removed);
    assert!(!c.visible());
}
#[test]
fn identical_source_seed_and_edges_produce_identical_physics() {
    let mut a = Corpse::spawn(SPEC, 0, 2 * ONE, 2, 1, 12547);
    let mut b = a;
    for _ in 0..300 {
        a.tick(SPEC, 1, floor);
        b.tick(SPEC, 1, floor);
        assert_eq!(
            (a.x, a.y, a.vx, a.vy, a.phase),
            (b.x, b.y, b.vx, b.vy, b.phase)
        );
    }
    assert!(core::mem::size_of::<Corpse>() <= 48);
}

#[test]
fn source_bounce_factor_changes_rebound_without_changing_launch_or_rng_owner() {
    let crawler = CorpseSpec {
        bounds: [-ONE / 4, -ONE / 4, ONE / 4, ONE / 4],
        spawn_offset: [0; 2],
        ..SPEC
    };
    let runner = CorpseSpec {
        bounce_factor: 13107,
        ..crawler
    };
    for seed in 0..256 {
        let mut a = Corpse::spawn(crawler, 0, ONE / 4, 3, 1, seed);
        let mut b = Corpse::spawn(runner, 0, ONE / 4, 3, 1, seed);
        assert_eq!((a.vx, a.vy), (b.vx, b.vy));
        a.tick(crawler, 1, floor);
        b.tick(runner, 1, floor);
        assert_eq!(a.phase, CorpsePhase::Land);
        assert_eq!(b.phase, CorpsePhase::Land);
        // Source base .2 has [.16,.24] rebound, versus [.24,.36] at base .3.
        assert!((15 * 10486..=15 * 15728).contains(&b.vy));
        assert!((15 * 15729..=15 * 23593).contains(&a.vy));
        assert!(b.vy < a.vy);
    }
    let mut resting = Corpse::spawn(
        CorpseSpec {
            bounce_factor: 0,
            ..crawler
        },
        0,
        ONE / 4,
        3,
        1,
        0,
    );
    resting.tick(
        CorpseSpec {
            bounce_factor: 0,
            ..crawler
        },
        1,
        floor,
    );
    assert_eq!(resting.vy, 0);
}

#[test]
#[should_panic(expected = "invalid corpse bounce factor")]
fn unsupported_restitution_cannot_overflow_contact_products() {
    Corpse::spawn(
        CorpseSpec {
            bounce_factor: i32::MAX,
            ..SPEC
        },
        0,
        0,
        0,
        1,
        0,
    );
}

/// Source `Corpse Egg Sac`: no Rigidbody2D, so its Control FSM holds Death for
/// 1.4 seconds (84 ticks) and then plays four Burst frames at 18 fps.
const HELD: CorpseSpec = CorpseSpec {
    bounds: [0; 4],
    spawn_offset: [0, 0],
    bounce_factor: 0,
    fling_speed: 0,
    gravity: 0,
    remove_after_land: 14,
    hold_ticks: 84,
    ..SPEC
};
fn no_terrain(_: usize) -> [i32; 4] {
    panic!("a corpse without a body never reads terrain")
}
#[test]
fn held_corpse_plays_both_clips_where_it_spawned_and_then_leaves() {
    let mut c = Corpse::spawn(HELD, 7 * ONE, 3 * ONE, 0, 1, 12546);
    assert_eq!((c.x, c.y, c.vx, c.vy), (7 * ONE, 3 * ONE, 0, 0));
    for _ in 0..83 {
        c.tick(HELD, 0, no_terrain);
        assert_eq!((c.phase, c.clip(HELD)), (CorpsePhase::Air, HELD.air_clip));
    }
    c.tick(HELD, 0, no_terrain);
    assert_eq!(
        (c.phase, c.clip(HELD), c.animation_tick),
        (CorpsePhase::Land, HELD.land_clip, 0)
    );
    for _ in 0..13 {
        c.tick(HELD, 0, no_terrain);
        assert!(c.visible());
    }
    c.tick(HELD, 0, no_terrain);
    assert_eq!(c.phase, CorpsePhase::Removed);
    assert!(!c.visible());
    // The spawn point is the whole trajectory, and removal is terminal.
    assert_eq!((c.x, c.y), (7 * ONE, 3 * ONE));
    c.tick(HELD, 0, no_terrain);
    assert_eq!(c.phase, CorpsePhase::Removed);
}
#[test]
fn held_corpse_ignores_the_hit_cardinal_that_launches_a_flung_one() {
    for kind in 0..4 {
        let held = Corpse::spawn(HELD, 0, 0, kind, 1, 12546);
        assert_eq!((held.vx, held.vy), (0, 0));
        let flung = Corpse::spawn(SPEC, 0, 0, kind, 1, 12546);
        assert!(flung.vx != 0 || flung.vy != 0);
    }
}


/// Crossroads_07's small platform (x 8.758 to 12.710, y 6.614 to 7.491, the box Climber 7 circles)
/// and the floor 3 units under it, as the cooked pack's edges.
const PLATFORM: [[i32; 4]; 5] = [
    [573_964, 433_455, 832_963, 433_455],
    [832_963, 433_455, 832_963, 490_930],
    [832_963, 490_930, 573_964, 490_930],
    [573_964, 490_930, 573_964, 433_455],
    [18 * ONE, 3 * ONE, 0, 3 * ONE],
];
fn platform(i: usize) -> [i32; 4] {
    PLATFORM[i]
}
/// The Climber's corpse (sharedassets37.assets:69): its box is a quarter of the Knight's, its
/// origin at the foot.
const TIKTIK: CorpseSpec = CorpseSpec {
    air_clip: 26,
    land_clip: 27,
    bounds: [-29696, -1024, 19456, 37888],
    spawn_offset: [0, 0],
    bounce_factor: 29491,
    fling_speed: 20 * ONE,
    gravity: 48 * ONE,
    breaker: false,
    smash_bounces: 0,
    remove_after_land: 0,
    hold_ticks: 0,
};
fn inside_platform(c: &Corpse) -> bool {
    let b = if c.facing < 0 { TIKTIK.bounds } else { [-TIKTIK.bounds[2], TIKTIK.bounds[1], -TIKTIK.bounds[0], TIKTIK.bounds[3]] };
    c.x + b[2] > 573_964 && c.x + b[0] < 832_963 && c.y + b[3] > 433_455 && c.y + b[1] < 490_930
}
fn settle(c: &mut Corpse) {
    for _ in 0..600 {
        c.tick(TIKTIK, PLATFORM.len(), platform);
    }
}
#[test]
fn a_corpse_made_inside_a_wall_or_a_ceiling_is_pushed_out_to_the_open_side() {
    // Hanging from the underside, its foot on the rock at y 6.614: the unrotated corpse box
    // ([-0.02, 0.58] above the origin) is made inside the platform. Without the push the swept
    // solver never meets the edge it starts across and the body rests on the underside edge,
    // inside the rock: the owner's sinking Tiktik, and what walk-tiktik-ceiling measured on the
    // disc before this change (rest at x 11.22, y 6.63).
    let hanging = |seed| Corpse::spawn(TIKTIK, 11 * ONE, 433_455, 0, -1, seed);
    let mut sunk = hanging(6858);
    settle(&mut sunk);
    assert!(inside_platform(&sunk), "the old path rested at {:?}", (sunk.x, sunk.y));
    let mut ceiling = hanging(6858);
    assert!(ceiling.fresh(TIKTIK));
    ceiling.depenetrate(TIKTIK, [11 * ONE, 433_455 - 30_000], PLATFORM.len(), platform);
    assert_eq!(ceiling.y + TIKTIK.bounds[3], 433_455, "pushed down until its top meets the underside");
    settle(&mut ceiling);
    assert!(!inside_platform(&ceiling));
    assert_eq!(ceiling.phase, CorpsePhase::Rest);
    assert_eq!(ceiling.y + TIKTIK.bounds[1], 3 * ONE, "at rest on the floor under the platform");
    // On the right end wall, its foot at x 12.71, its body out to the right: pushed out to the
    // right, the open side, and it falls to the floor outside.
    let mut c = Corpse::spawn(TIKTIK, 832_963, 7 * ONE, 0, -1, 6858);
    c.depenetrate(TIKTIK, [832_963 + 30_000, 7 * ONE], PLATFORM.len(), platform);
    assert!(!inside_platform(&c));
    assert_eq!(c.x + TIKTIK.bounds[0], 832_963, "pushed right until its left side meets the wall");
    settle(&mut c);
    assert!(!inside_platform(&c));
    // On the top, its box (which reaches 0.02 under the origin) clear of the rock: nothing moves.
    let mut top = Corpse::spawn(TIKTIK, 11 * ONE, 490_930 - TIKTIK.bounds[1], 0, -1, 6858);
    let before = (top.x, top.y);
    top.depenetrate(TIKTIK, [11 * ONE, 490_930 + 30_000], PLATFORM.len(), platform);
    assert_eq!((top.x, top.y), before);
    // A corpse that has moved is never pushed again by the caller's test.
    top.tick(TIKTIK, PLATFORM.len(), platform);
    assert!(!top.fresh(TIKTIK));
}
