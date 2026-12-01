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
        vel: [0; 2],
        scale_x: ONE,
        fixed_steps: 0,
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
            vel,
            scale_x,
            fixed_steps: steps,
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
