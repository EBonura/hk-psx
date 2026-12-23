//! The compact actor tier on its first family, the Plant Trap (Fool Eater): the tree's clip sequence and its
//! timing, the box each frame puts on the object, and the death.
use hk_sim::fsm_actor::{self as fa, FsmActor};

const SNAP_READY: u8 = 1;
const SNAP: u8 = 2;
const RETRACT: u8 = 0;

/// Plays (tick, clip) over `ticks` ticks of a hero that is inside the trigger from tick 10 to tick 12.
fn timeline(ticks: u32, inside: impl Fn(u32) -> bool) -> Vec<(u32, u8, u32)> {
    let mut block = vec![0u32; fa::runtime_bytes(0) / 4];
    // SAFETY: the block is the family's runtime size and outlives the actor.
    let (mut trap, first) = unsafe { FsmActor::new(0, 1, block.as_mut_ptr(), 0, fa::Senses::trigger(false), &[]) };
    assert_eq!(first.play, None, "the tree plays nothing on entry: the object rests on its last Retract frame");
    let mut out = Vec::new();
    for t in 0..ticks {
        if let Some((clip, from)) = trap.tick(fa::Senses::trigger(inside(t))).play {
            out.push((t, clip, from));
        }
    }
    out
}

#[test]
fn rests_on_the_last_retract_frame() {
    let (clip, tick) = fa::rest(0);
    assert_eq!(clip, RETRACT);
    assert_eq!(fa::frame_at(0, clip, tick), 6);
    assert_eq!(fa::hurt_box(0, clip, tick), None, "a resting trap has no collider");
}

#[test]
fn a_hero_that_never_enters_leaves_it_asleep() {
    assert_eq!(timeline(600, |_| false), vec![]);
}

#[test]
fn snaps_after_the_ready_wait_then_retracts_and_cools_down() {
    let line = timeline(600, |t| (10..12).contains(&t));
    // The hero entering the detector sends DETECT the same tick (Detect Hero's Trigger2dEvent, then Hit).
    let clips: Vec<u8> = line.iter().map(|p| p.1).collect();
    assert_eq!(clips, vec![SNAP_READY, SNAP, RETRACT], "{line:?}");
    let ticks: Vec<u32> = line.iter().map(|p| p.0).collect();
    println!("plays at ticks {ticks:?}");
    // Wait 0.75 s then Wait 1.0 s: 45 and 60 ticks.
    assert_eq!(ticks[1] - ticks[0], 45);
    assert_eq!(ticks[2] - ticks[1], 60);
}

#[test]
fn only_the_snap_and_early_retract_frames_carry_a_box() {
    assert!(fa::hurt_box(0, SNAP_READY, 0).is_none());
    assert!(fa::hurt_box(0, SNAP, 0).is_some());
    assert!(fa::hurt_box(0, SNAP, 14).is_some(), "the last Snap frame holds for the rest of the Wait");
    assert!(fa::hurt_box(0, RETRACT, 0).is_some());
    assert!(fa::hurt_box(0, RETRACT, 15).is_none(), "frame 3 of Retract has no collider");
}

#[test]
fn a_second_visit_snaps_again_after_the_cooldown() {
    let line = timeline(900, |t| (10..12).contains(&t) || (400..402).contains(&t));
    let clips: Vec<u8> = line.iter().map(|p| p.1).collect();
    assert_eq!(clips, vec![SNAP_READY, SNAP, RETRACT, SNAP_READY, SNAP, RETRACT], "{line:?}");
}

#[test]
fn a_hero_standing_in_the_trigger_does_not_restart_a_snap_in_progress() {
    let line = timeline(600, |t| t >= 10);
    let clips: Vec<u8> = line.iter().map(|p| p.1).collect();
    assert_eq!(&clips[..3], &[SNAP_READY, SNAP, RETRACT]);
}

#[test]
fn dying_stops_the_tree() {
    let mut block = vec![0u32; fa::runtime_bytes(0) / 4];
    // SAFETY: as above.
    let (mut trap, _) = unsafe { FsmActor::new(0, 1, block.as_mut_ptr(), 0, fa::Senses::trigger(false), &[]) };
    trap.die();
    for t in 0..300 {
        assert_eq!(trap.tick(fa::Senses::trigger(t > 5)).play, None);
    }
    assert_eq!(fa::death(0), Some(3));
}

// The Plant Turret (Gulka), family 1, on its original `Plant Turret` tree.
const TURRET: u8 = 1;
const T_SLEEP: u8 = 0;
const T_WAKE: u8 = 1;
const T_IDLE: u8 = 2;
const T_SHOOT: u8 = 3;
const T_HIDE: u8 = 4;
const ONE: i32 = 1 << 16;

/// What one turret on a ceiling at (0, 10), turned 180 degrees, does over `ticks` with the hero at `hero(t)`: the clips it
/// plays (tick, clip), the shots it makes (tick, spawn), its rotation per tick and its invincibility.
struct Run {
    plays: Vec<(u32, u8)>,
    shots: Vec<(u32, hk_sim::fsm3::Spawn)>,
    rotation: Vec<i32>,
    invincible: Vec<Option<bool>>,
}
fn turret(ticks: u32, hero: impl Fn(u32) -> [i32; 2], terrain: &[[i32; 4]]) -> Run {
    let mut block = vec![0u32; fa::runtime_bytes(TURRET) / 4];
    let senses = |h: [i32; 2], trigger_frame: bool| fa::Senses {
        inside: false,
        pos: [0, 10 * ONE, 0],
        hero: [h[0], h[1], 0],
        terrain: terrain.as_ptr(),
        terrain_count: terrain.len() as u16,
        trigger_frame,
        terrain_inside: false,
        vel: [0; 2],
        scale_x: ONE,
        fixed_steps: 0,
        contacts: 0,
        attack_direction: 0,
        contacts_enter: 0,
        art_rotation: 0,
    };
    // SAFETY: the block is the family's runtime size and outlives the actor.
    let mut t = unsafe { FsmActor::seat(TURRET, block.as_mut_ptr(), 180 * ONE) };
    let (mut clip, mut tick) = fa::rest(TURRET);
    let mut run = Run { plays: vec![], shots: vec![], rotation: vec![], invincible: vec![] };
    for n in 0..ticks {
        tick += 1;
        let s = senses(hero(n), fa::triggered(TURRET, clip, tick));
        // SAFETY: seated above, started once.
        let out = if n == 0 { unsafe { t.start(7, 180 * ONE, s, &[12 * ONE]) } } else { t.tick(s) };
        if let Some((c, from)) = out.play {
            run.plays.push((n, c));
            (clip, tick) = (c, from);
        }
        if out.spawn.count != 0 {
            run.shots.push((n, out.spawn));
        }
        run.rotation.push(t.rotation());
        run.invincible.push(t.invincible());
    }
    run
}

#[test]
fn a_turret_sleeps_while_the_hero_is_far_or_out_of_its_cone() {
    // 20 units below is past Distance Max (12); 6 units to the side above it is outside the 40 to 140 degree cone.
    for hero in [[0, -10 * ONE], [6 * ONE, 12 * ONE]] {
        let run = turret(300, |_| hero, &[]);
        assert!(run.plays.is_empty(), "{:?}", run.plays);
        assert!(run.shots.is_empty());
        assert!(run.rotation.iter().all(|r| (*r - 180 * ONE).abs() <= ONE / 64), "it stays at rest");
    }
    assert_eq!(fa::rest(TURRET).0, T_SLEEP, "FSMActivator plays the default clip, Sleep");
}

#[test]
fn a_turret_wakes_aims_and_spits_at_a_hero_in_its_cone() {
    // The hero 6 units straight below: in range, in the cone, not closer than Hide Distance (5), nothing between.
    let run = turret(600, |_| [0, 4 * ONE], &[]);
    let clips: Vec<u8> = run.plays.iter().map(|p| p.1).collect();
    println!("plays {:?} shots at {:?}", run.plays, run.shots.iter().map(|s| s.0).collect::<Vec<_>>());
    assert_eq!(&clips[..4], &[T_WAKE, T_IDLE, T_SHOOT, T_IDLE], "{:?}", run.plays);
    assert_eq!(run.invincible[run.plays[0].0 as usize], Some(false), "Wake clears HealthManager.invincible");
    // Wake is 4 frames at 12 fps (20 ticks), then Idle Anim's Wait 0.55 s (33 ticks) before Check sees the hero again.
    assert_eq!(run.plays[1].0 - run.plays[0].0, 20);
    let (fire_tick, shot) = run.shots[0];
    assert!(fire_tick > run.plays[2].0, "the spit comes on Shoot's trigger frame");
    assert_eq!(shot.target, hk_format::fsm3::ENT_HERO);
    assert_eq!(shot.speed, 12 * ONE);
    assert!(run.shots.len() >= 2, "it keeps spitting while the hero stays: {:?}", run.shots.len());
    // LookAt2dGameObjectSmooth: the hero straight below is 270 degrees, less the 90 offset: the turret aims at 180.
    assert!(run.rotation.iter().all(|r| (*r - 180 * ONE).abs() <= 3 * ONE));
    // The spawn point is the Shot Spawn child, 1.26 units along the turret's local up, which points down at 180.
    let at = fa::point_at(TURRET, shot.point, [0, 10 * ONE], 180 * ONE);
    assert!((at[0] - 3277).abs() < 512 && (at[1] - (10 * ONE - 82575)).abs() < 512, "{at:?}");
}

#[test]
fn a_turret_hides_when_the_hero_comes_close_and_wall_blocks_its_sight() {
    // Awake, then the hero walks to 3 units below (inside Hide Distance): Hide plays and the turret is invincible.
    let run = turret(400, |t| if t < 150 { [0, 4 * ONE] } else { [0, 7 * ONE] }, &[]);
    let hide = run.plays.iter().find(|p| p.1 == T_HIDE).expect("it hides");
    assert!(hide.0 >= 150);
    assert_eq!(run.invincible[hide.0 as usize], Some(true));
    // A floor between the turret and the hero: View Obscured, so it never wakes.
    let wall = [[-5 * ONE, 7 * ONE, 5 * ONE, 7 * ONE]];
    let run = turret(300, |_| [0, 4 * ONE], &wall);
    assert!(run.plays.is_empty(), "{:?}", run.plays);
}

// The Aluba (Lazy Flyer Enemy), family 2: a kinematic body its `Lazy Flyer` tree flies left and right.
const ALUBA: u8 = 2;
const A_FLY: u8 = 0;
const A_TURN: u8 = 1;

#[test]
fn an_aluba_patrols_ten_units_either_side_of_its_start_and_turns() {
    let mut block = vec![0u32; fa::runtime_bytes(ALUBA) / 4];
    let start = [31 * ONE, 22 * ONE];
    let (mut pos, mut vel, mut scale_x, mut acc) = (start, [0, 0], ONE, 0u32);
    // SAFETY: the block is the family's runtime size and outlives the actor.
    let mut a = unsafe { FsmActor::seat(ALUBA, block.as_mut_ptr(), 0) };
    let (mut plays, mut min_x, mut max_x, mut flips) = (vec![], i32::MAX, i32::MIN, 0);
    for n in 0..3600u32 {
        // The adapter's 50 Hz steps inside the 60 Hz tick, and its move.
        acc += 50;
        let steps = (acc / 60) as u8;
        acc %= 60;
        let s = fa::Senses {
            inside: false,
            pos: [pos[0], pos[1], 0],
            hero: [0, 0, 0],
            terrain: core::ptr::null(),
            terrain_count: 0,
            trigger_frame: false,
            terrain_inside: false,
            vel,
            scale_x,
            fixed_steps: steps,
            contacts: 0,
            attack_direction: 0,
            contacts_enter: 0,
            art_rotation: 0,
        };
        // SAFETY: seated above, started once.
        let out = if n == 0 { unsafe { a.start(3, 0, s, &[]) } } else { a.tick(s) };
        if let Some((c, _)) = out.play {
            plays.push((n, c));
        }
        if (out.scale_x < 0) != (scale_x < 0) {
            flips += 1;
        }
        (vel, scale_x) = (out.vel, out.scale_x);
        pos[0] += vel[0] / 50 * i32::from(steps);
        pos[1] += vel[1] / 50 * i32::from(steps);
        min_x = min_x.min(pos[0]);
        max_x = max_x.max(pos[0]);
        if vel[0] != 0 && out.play.is_none() && plays.last().is_some_and(|p| p.1 == A_FLY) {
            assert!((3 * ONE..=4 * ONE).contains(&vel[0].abs()), "Fly Speed is 3 to 4 units a second ({})", vel[0]);
            assert_eq!(vel[0] < 0, scale_x < 0, "SetScale x -1 flies left, 1 right");
        }
        assert_eq!(vel[1], 0, "it never moves up or down");
    }
    let clips: Vec<u8> = plays.iter().map(|p| p.1).collect();
    println!("aluba plays {plays:?}, x {:.2} to {:.2}", min_x as f64 / 65536.0, max_x as f64 / 65536.0);
    assert_eq!(clips[0], A_FLY);
    assert!(clips.contains(&A_TURN), "it turns");
    assert!(flips >= 2, "it turns back and forth ({flips})");
    // Detect Turn tests the bounds only after Fly's 2 s; the turn pause (up to 1 s) and the deceleration carry it on.
    assert!(min_x > start[0] - 20 * ONE && max_x < start[0] + 20 * ONE, "it stays near its beat");
    assert!(max_x - min_x > 15 * ONE, "it covers its beat");
    assert_eq!(fa::death(ALUBA), None, "no death clip: it is gone when it dies");
}

const ACID_WALKER: u8 = 3;
const W_WALK: u8 = 0;
const W_TURN: u8 = 1;
const W_BOUNCE: u8 = 2;

/// One Acid Walker on its cooked tree: `wall(n)` says whether its Wall Range box is in terrain at tick `n`, `block(n)` whether
/// a down-slash is blocked on it then. Returns each tick's (play, velocity x, x scale).
fn acid_walker(ticks: u32, seed: u32, wall: impl Fn(u32) -> bool, block: impl Fn(u32) -> bool) -> Vec<(Option<u8>, i32, i32)> {
    let mut mem = vec![0u32; fa::runtime_bytes(ACID_WALKER) / 4];
    let (mut vel, mut scale_x, mut acc) = ([0, 0], ONE, 0u32);
    // SAFETY: the block is the family's runtime size and outlives the actor.
    let mut a = unsafe { FsmActor::seat(ACID_WALKER, mem.as_mut_ptr(), 0) };
    let mut line = Vec::new();
    for n in 0..ticks {
        acc += 50;
        let steps = (acc / 60) as u8;
        acc %= 60;
        if block(n) {
            a.blocked_down();
        }
        let s = fa::Senses {
            inside: false,
            pos: [20 * ONE, 13 * ONE, 0],
            hero: [0, 0, 0],
            terrain: core::ptr::null(),
            terrain_count: 0,
            trigger_frame: false,
            terrain_inside: wall(n),
            vel,
            scale_x,
            fixed_steps: steps,
            contacts: 0,
            attack_direction: 0,
            contacts_enter: 0,
            art_rotation: 0,
        };
        // SAFETY: seated above, started once.
        let out = if n == 0 { unsafe { a.start(seed, 0, s, &[]) } } else { a.tick(s) };
        (vel, scale_x) = (out.vel, out.scale_x);
        line.push((out.play.map(|p| p.0), vel[0], scale_x));
    }
    line
}

#[test]
fn an_acid_walker_walks_the_way_it_faces_and_turns_at_a_wall() {
    for seed in [1, 2, 3, 4] {
        let line = acid_walker(400, seed, |n| (100..103).contains(&n), |_| false);
        assert_eq!(line[0].0, Some(W_WALK), "Start Walk plays Walk on the first step");
        let (v0, s0) = (line[0].1, line[0].2);
        assert!(v0 != 0 && s0.abs() == ONE, "{v0} {s0}");
        // Left: x scale 1 and a negative speed; Right: x scale -1 and a positive one (the sprite faces left).
        assert_eq!(v0 < 0, s0 > 0, "seed {seed}: the walk follows the facing");
        // The Wall Range box meets terrain at tick 100: Detect Terrain sets Wall Range, Walk's BoolTest sends TURN.
        let turn = line.iter().position(|l| l.0 == Some(W_TURN)).expect("it turns");
        assert!((100..=102).contains(&turn), "seed {seed}: Turn at {turn}");
        assert_eq!(line[turn].1, 0, "Turn stops it");
        // Turn's clip (5 frames at 15 fps, 20 ticks) finishes, Flip mirrors and reverses, Start Walk plays Walk again.
        let back = turn + line[turn..].iter().position(|l| l.0 == Some(W_WALK)).expect("it walks again");
        assert!((turn + 19..=turn + 22).contains(&back), "seed {seed}: walks again at {back} after the turn at {turn}");
        assert_eq!(line[back].1, -v0, "the other way at the same speed");
        assert_eq!(line[back].2, -s0, "mirrored");
        assert!(line[back..].iter().all(|l| l.0 != Some(W_TURN)), "no wall: no second turn");
    }
}

#[test]
fn a_blocked_down_slash_plays_bounce_to_walk_and_it_walks_on() {
    let line = acid_walker(200, 1, |_| false, |n| n == 60);
    // Start Walk waits half a second, then Walk; the block at tick 60 reaches the tree at the start of that tick.
    assert_eq!(line[60].0, Some(W_BOUNCE), "Blocked Down plays BounceToWalk");
    let v = line[0].1;
    assert_eq!(line[61].1, v, "Walk keeps the speed Start Walk set");
    assert!(line[61..].iter().all(|l| l.0.is_none()), "nothing else plays");
}

#[test]
fn after_a_blocked_down_slash_it_walks_back_into_walk_and_turns_at_the_next_wall() {
    // Blocked Down's AudioStop finishes (OnEnter, IL), so the state finishes and FINISHED takes it back to Walk, where the
    // wall's TURN is heard. Before the light tier had AudioStop the walker stayed in Blocked Down and never turned again.
    let line = acid_walker(200, 1, |n| (100..103).contains(&n), |n| n == 60);
    assert_eq!(line[60].0, Some(W_BOUNCE));
    assert!(line[100..=102].iter().any(|l| l.0 == Some(W_TURN)), "it turns at the wall after the block");
}

#[test]
fn the_direction_table_blocks_the_down_slash_only_for_direction_four() {
    assert!(fa::blocks(4, 3));
    assert!(!fa::blocks(4, 0) && !fa::blocks(4, 1) && !fa::blocks(4, 2));
    assert!((0..4).all(|c| fa::blocks(0, c)), "0 blocks every direction (the Shell)");
    assert_eq!(fa::blocks_from(ACID_WALKER), 4);
    assert!(fa::bounce_high(ACID_WALKER) && fa::gravity(ACID_WALKER) && fa::shell(ACID_WALKER).is_some());
}

#[test]
fn a_box_meets_terrain_when_an_edge_crosses_or_lies_inside_it() {
    let b = [0, 0, 2 * ONE, 2 * ONE];
    assert!(fa::box_in_terrain(b, &[[ONE, -ONE, ONE, 3 * ONE]]), "crossing");
    assert!(fa::box_in_terrain(b, &[[ONE / 2, ONE / 2, ONE, ONE]]), "inside");
    assert!(!fa::box_in_terrain(b, &[[3 * ONE, -ONE, 3 * ONE, 3 * ONE]]), "beside");
    assert!(!fa::box_in_terrain(b, &[[-ONE, 3 * ONE, 3 * ONE, 3 * ONE]]), "above");
    assert!(fa::box_in_terrain(b, &[[-ONE, 3 * ONE, 3 * ONE, -ONE]]), "diagonal through");
}

const PRAYER_SLUG: u8 = 6;
const P_STARTLE: u8 = 1;
const P_RUN: u8 = 2;
const P_BOUNCE: u8 = 3;

/// One Prayer Slug on its cooked tree, the hero `hero_dx` to its right: `inside(n)` says whether the hero is in the Wake
/// Region at tick `n`, `wall(n)` which side (CheckCollisionSide bits) its last move stopped on. Returns each tick's
/// (play, velocity).
fn prayer_slug(ticks: u32, hero_dx: i32, inside: impl Fn(u32) -> bool, wall: impl Fn(u32) -> u8) -> Vec<(Option<u8>, [i32; 2])> {
    let mut mem = vec![0u32; fa::runtime_bytes(PRAYER_SLUG) / 4];
    let (mut vel, mut scale_x, mut acc) = ([0, 0], ONE, 0u32);
    // SAFETY: the block is the family's runtime size and outlives the actor.
    let mut a = unsafe { FsmActor::seat(PRAYER_SLUG, mem.as_mut_ptr(), 0) };
    let mut line = Vec::new();
    for n in 0..ticks {
        acc += 50;
        let steps = (acc / 60) as u8;
        acc %= 60;
        let s = fa::Senses {
            inside: inside(n),
            pos: [30 * ONE, 49 * ONE, 0],
            hero: [30 * ONE + hero_dx, 49 * ONE, 0],
            terrain: core::ptr::null(),
            terrain_count: 0,
            trigger_frame: false,
            terrain_inside: false,
            vel,
            scale_x,
            fixed_steps: steps,
            contacts: wall(n),
            attack_direction: 0,
            contacts_enter: 0,
            art_rotation: 0,
        };
        // SAFETY: seated above, started once.
        let out = if n == 0 { unsafe { a.start(7, 0, s, &[]) } } else { a.tick(s) };
        (vel, scale_x) = (out.vel, out.scale_x);
        line.push((out.play.map(|p| p.0), vel));
    }
    line
}

#[test]
fn a_prayer_slug_wakes_runs_from_the_hero_and_hops_off_a_wall() {
    // The table holds the Prayer Slug only when the families were cooked with HK_POST_BOSS_SCENES=1.
    if fa::family_count() <= usize::from(PRAYER_SLUG) {
        println!("prayer_slug not cooked (HK_POST_BOSS_SCENES off): skipped");
        return;
    }
    assert_eq!(fa::after_flag(PRAYER_SLUG), Some(0), "it waits for falseKnightDefeated");
    let asleep = prayer_slug(300, 12 * ONE, |_| false, |_| 0);
    assert!(asleep.iter().all(|l| l.0 != Some(P_STARTLE) && l.1 == [0, 0]), "no hero in the Wake Region: it idles in place");
    // The hero (to its right) steps into the Wake Region at tick 100: WAKE, Startle, then Direction sends it left.
    let line = prayer_slug(400, 6 * ONE, |n| n >= 100, |_| 0);
    let startle = line.iter().position(|l| l.0 == Some(P_STARTLE)).expect("it startles");
    assert!((100..=102).contains(&startle), "Startle at {startle}");
    let run = line.iter().position(|l| l.0 == Some(P_RUN)).expect("it runs");
    assert!(run > startle);
    assert!(line[run + 30].1[0] < 0, "it runs left, away from the hero: {:?}", line[run + 30]);
    // A wall on its left stops the run: Bump L hops it back right and up (SetVelocity2d x random, y 10).
    let hit = prayer_slug(400, 6 * ONE, |n| n >= 100, |n| if n == run as u32 + 40 { 8 } else { 0 });
    let bounce = hit.iter().position(|l| l.0 == Some(P_BOUNCE)).expect("it bounces off the wall");
    assert_eq!(bounce, run + 40, "the contact reaches CheckCollisionSide the same tick");
    assert_eq!(hit[bounce].1[1], 10 * ONE, "the hop's vertical speed");
    assert!(hit[bounce].1[0] > 0, "it hops away from the wall: {:?}", hit[bounce]);
}

const HOPPER: u8 = 4;
const H_LAND: u8 = 0;
const H_ANTIC: u8 = 1;
const H_JUMP: u8 = 2;

/// One Grass Hopper on its cooked tree, on a floor, with a wall to its right that a jump meets at tick `wall_at` after its
/// first take-off. Returns each tick's (play, velocity, art rotation, gravity written).
fn hopper(ticks: u32, seed: u32, wall_at: u32) -> Vec<(Option<u8>, [i32; 2], i32, i32)> {
    let mut mem = vec![0u32; fa::runtime_bytes(HOPPER) / 4];
    let (mut vel, mut art, mut acc, mut contacts, mut enter) = ([0, 0], 0, 0u32, 4u8, 4u8);
    let mut flying_since = None;
    // SAFETY: the block is the family's runtime size and outlives the actor.
    let mut a = unsafe { FsmActor::seat(HOPPER, mem.as_mut_ptr(), 0) };
    let mut line = Vec::new();
    for n in 0..ticks {
        acc += 50;
        let steps = (acc / 60) as u8;
        acc %= 60;
        let s = fa::Senses {
            inside: false,
            pos: [20 * ONE, 13 * ONE, 0],
            hero: [0, 0, 0],
            terrain: core::ptr::null(),
            terrain_count: 0,
            trigger_frame: false,
            terrain_inside: false,
            vel,
            scale_x: ONE,
            fixed_steps: steps,
            contacts,
            attack_direction: 0,
            contacts_enter: enter,
            art_rotation: art,
        };
        // SAFETY: seated above, started once.
        let out = if n == 0 { unsafe { a.start(seed, 0, s, &[]) } } else { a.tick(s) };
        (vel, art) = (out.vel, out.art_rotation);
        line.push((out.play.map(|p| p.0), vel, art, out.gravity));
        // The body: off the floor once it moves, on the wall `wall_at` ticks into its first flight.
        enter = 0;
        if vel != [0, 0] && flying_since.is_none() {
            flying_since = Some(n);
            contacts = 0;
        }
        if flying_since.is_some_and(|t| n == t + wall_at) {
            contacts = 2;
            enter = 2;
        }
    }
    line
}

#[test]
fn a_grass_hopper_jumps_turns_its_sprite_along_its_flight_and_sticks_to_a_wall() {
    if fa::family_count() <= usize::from(HOPPER) || !fa::turns_art(HOPPER) {
        println!("grass_hopper not cooked: skipped");
        return;
    }
    assert_eq!(fa::gravity_scale(HOPPER), ONE / 2, "the Rigidbody2D's authored gravity scale");
    for seed in [1, 2, 3] {
        let line = hopper(240, seed, 20);
        let clips: Vec<u8> = line.iter().filter_map(|l| l.0).collect();
        assert_eq!(&clips[..3], &[H_LAND, H_ANTIC, H_JUMP], "Idle, then Jump Antic, then Jump ({clips:?})");
        // Jump: a speed of 20 to 25 along 45 to 135 degrees (the floor's), gravity scale 0.5.
        let take_off = line.iter().position(|l| l.1 != [0, 0]).expect("it jumps");
        let v = line[take_off].1;
        let speed = ((v[0] as f64).hypot(v[1] as f64)) / 65536.0;
        let angle = (v[1] as f64).atan2(v[0] as f64).to_degrees();
        assert!((19.9..=25.1).contains(&speed) && (44.9..=135.1).contains(&angle), "speed {speed:.2} angle {angle:.1}");
        assert_eq!(line[take_off].3, ONE / 2);
        // In Air: the sprite turns along the velocity, less 90 degrees (SetRotation to GetVelocityAsAngle, then Rotate -90).
        let air = line[take_off + 3];
        let want = (angle - 90.0).rem_euclid(360.0);
        let got = air.2 as f64 / 65536.0;
        assert!((got - want).abs() < 1.0 || (got - want).abs() > 359.0, "art turned {got:.1}, velocity angle less 90 is {want:.1}");
        // The wall on the right: Land Right stops it, turns the sprite to 90 and takes gravity away.
        let landed = &line[take_off + 21];
        assert_eq!(landed.1, [0, 0], "it stops on the wall");
        assert_eq!(landed.2, 90 * ONE, "the sprite stands on the wall");
        assert!(line[take_off + 20..take_off + 22].iter().any(|l| l.3 == 0), "its gravity scale goes to 0");
        println!("hopper seed {seed}: clips {clips:?}, take-off {take_off} speed {speed:.2} angle {angle:.1}");
    }
}

#[test]
fn right_gulka_needs_a_clear_ray_and_its_detached_polygon_then_rotates_to_fire() {
    const RIGHT: u8 = 5;
    const ANGLE: i32 = 17694737;
    let pos = [114033, 1712456, 0]; // level141:800
    let run = |dx: i32, dy: i32, wall: bool| {
        let x = pos[0] + dx * ONE;
        let y = pos[1] + dy * ONE;
        let inside = hk_sim::polygon_hits_box(&fa::ALERT_PLANT_TURRET_RIGHT, [x - ONE / 3, y - ONE, x + ONE / 3, y + ONE]);
        // The real floor at level141:2902 blocks a ray from the world
        // origin, never the ray from the detached Alert Range. Its child
        // controller must use the same origin as the turret here.
        let terrain = [[3 * ONE, 6 * ONE, 0, 6 * ONE], [5 * ONE, 8 * ONE, 5 * ONE, 50 * ONE]];
        let mut block = vec![0u32; fa::runtime_bytes(RIGHT) / 4];
        // SAFETY: the complete aligned runtime block lives through the run.
        let mut turret = unsafe { FsmActor::seat(RIGHT, block.as_mut_ptr(), ANGLE) };
        let (mut clip, mut tick) = fa::rest(RIGHT);
        let mut shots = vec![];
        for n in 0..250 {
            tick += 1;
            let s = fa::Senses {
                inside: inside && n >= 20,
                pos,
                hero: [x, y, 0],
                terrain: terrain.as_ptr(),
                terrain_count: 1 + wall as u16,
                trigger_frame: fa::triggered(RIGHT, clip, tick),
                ..fa::Senses::trigger(false)
            };
            // SAFETY: start once, after seating, using the authored Distance Max.
            let out = if n == 0 { unsafe { turret.start(7, ANGLE, s, &[12 * ONE]) } } else { turret.tick(s) };
            if let Some(play) = out.play {
                (clip, tick) = play;
            }
            if out.spawn.count > 0 {
                shots.push((n, turret.rotation() / ONE));
            }
        }
        (inside, shots)
    };
    assert_eq!(run(5, 7, false), (false, vec![])); // inside the bounds, outside the actual wedge
    assert_eq!(run(8, 2, true), (true, vec![]));
    assert_eq!(run(3, 0, false), (true, vec![])); // too close
    assert_eq!(run(8, 0, false), (true, vec![(105, 270), (182, 270)]));
    assert_eq!(run(8, 2, false), (true, vec![(105, 284), (182, 284)]));
}
