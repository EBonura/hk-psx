//! Exercise Map Control against the actual Knight terrain sweep.
#[path = "../../../game/src/quick_map.rs"]
mod quick_map;
use hk_sim::{Params, Player, ONE};
use quick_map::{Quick, WALK_SPEED};

fn walk(edges: &[[i32; 4]]) -> (Player, Quick) {
    let mut hero = Player::spawn(0, ONE);
    hero.grounded = true;
    hero.facing = 1;
    let mut map = Quick::NEW;
    let p = Params {
        speed: WALK_SPEED,
        gravity: 48 * ONE,
        fall: 20 * ONE,
        half_width: ONE / 4,
        bottom: -ONE,
        top: ONE / 4,
        ..Params::ZERO
    };
    for _ in 0..6 {
        map.tick(true, hero.grounded, || true);
    }
    for _ in 0..75 {
        let dir = map.walk(1, hero.facing);
        hero.step(p, dir, false, edges.len(), |i| edges[i]);
        map.tick(true, hero.grounded, || hero.grounded);
    }
    (hero, map)
}

#[test]
fn walking_follows_the_floor_and_stops_at_a_wall() {
    let floor = [-10 * ONE, 0, 10 * ONE, 0];
    let (hero, map) = walk(&[floor]);
    assert_eq!(hero.x, (4 * ONE / 60) * 60);
    assert!(hero.grounded && map.open);

    let (hero, map) = walk(&[floor, [3 * ONE, 0, 3 * ONE, 6 * ONE]]);
    assert_eq!(hero.x, 3 * ONE - ONE / 4);
    assert!(hero.grounded && map.open);
}

#[test]
fn walking_off_a_ledge_exits_quick_map() {
    let (hero, map) = walk(&[[-10 * ONE, 0, ONE, 0]]);
    assert!(!hero.grounded);
    assert!(!map.open);
    assert!(hero.y < ONE);
}
