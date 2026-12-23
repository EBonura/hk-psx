//! Native run of the bench (`game/src/bench.rs`) against one stub bench: sitting, the rest, and getting off as the
//! source's `Bench Control` does it (Town RestBench, level7). The world, the prompt and the ability art are stubs.
#![allow(dead_code)]
pub mod world {
    pub struct Region {
        pub scene: usize,
    }
    #[derive(Clone, Copy)]
    pub struct Bench {
        pub bounds: [i32; 4],
        pub seat: [i32; 2],
        pub clip_base: u16,
    }
    pub fn benches(_: &Region) -> impl Iterator<Item = Bench> {
        [Bench { bounds: [0, 0, 100, 100], seat: [50, 50], clip_base: 7 }].into_iter()
    }
}
pub mod dialogue {
    pub(crate) static mut BENCH_PROMPT: Option<[i32; 2]> = None;
}
pub mod scene_triggers {
    pub fn bench_marker(_: usize, seat: [i32; 2]) -> [i32; 2] {
        seat
    }
}
pub mod ability_art {
    pub const SIT_FALL_ASLEEP: usize = 35;
    pub const WAKE_TO_SIT: usize = 36;
    pub const WAKE_GROUND_LIE: usize = 37;
    pub const WAKE_GROUND_RISE: usize = 38;
    std::thread_local!(pub static READY: std::cell::Cell<bool> = const { std::cell::Cell::new(true) });
    pub fn ready(_: usize) -> bool {
        READY.with(|r| r.get())
    }
    pub fn clip_ticks(_: usize) -> u32 {
        10
    }
}
#[path = "../game/src/bench.rs"]
pub mod bench;

pub mod shaman {
    std::thread_local!(pub static AGE: std::cell::Cell<Option<u16>> = const { std::cell::Cell::new(None) });
    pub fn rise_age() -> Option<u16> {
        AGE.get()
    }
}

use bench::State;

const BODY: [i32; 4] = [40, 40, 60, 60];

fn step(bench: &mut State, player: &mut hk_sim::Player, up: bool, leave: bool, turn: i32) -> bench::Events {
    step_map(bench, player, up, leave, turn, false)
}
fn step_map(bench: &mut State, player: &mut hk_sim::Player, up: bool, leave: bool, turn: i32, map: bool) -> bench::Events {
    let region = world::Region { scene: 0 };
    let free = !bench.locks_control();
    bench.tick(&region, BODY, player, true, free, up, leave, turn, map)
}

/// Sat, rested and listening: the tick count after which a press gets him off.
fn seated(bench: &mut State, player: &mut hk_sim::Player) {
    assert!(step(bench, player, true, false, 0).sat);
    for _ in 0..80 {
        step(bench, player, false, false, 0);
    }
    assert!(bench.seated());
}

#[test]
fn prostrate_rise_finishes_once_and_does_not_replace_an_ordinary_ground_wake() {
    let mut player = hk_sim::Player::spawn(45, 50);
    let mut bench = State::new();
    bench.prone();
    assert_eq!(bench.ability_animation(), Some((ability_art::WAKE_GROUND_LIE, 0)));
    // Compare the visible IDs, including the four sprites unique to this clip.
    let slots = [352, 346, 348, 337, 350, 338, 334, 341, 349, 342, 340, 333, 339, 347, 351, 335, 344, 332, 336, 345];
    let frames = [348, 337, 350, 338, 334, 341, 349, 342, 340, 340, 340, 340, 333, 347, 351, 335, 344, 332, 336, 345, 339];
    for t in 0..105 {
        shaman::AGE.set(Some(t));
        step(&mut bench, &mut player, false, true, 1);
        assert!(bench.respawning() && bench.locks_control());
        let (clip, age) = bench.ability_animation().unwrap();
        assert_eq!(clip, ability_art::WAKE_GROUND_RISE);
        assert_eq!(slots[(age * 18 / 60) as usize], frames[t as usize / 5], "tick {t}");
    }
    shaman::AGE.set(None);
    bench.rise();
    assert!(!bench.locks_control());
    assert!(!bench.respawning());
    assert_eq!(bench.ability_animation(), None);
    bench.respawn(false);
    step(&mut bench, &mut player, false, false, 0);
    for t in 0..153 {
        assert!(bench.locks_control());
        let (clip, age) = bench.ability_animation().unwrap();
        if t < 83 {
            assert_eq!((clip, age), (ability_art::WAKE_GROUND_LIE, t));
        } else {
            let original = [352, 346, 348, 337, 350, 338, 334, 341, 349, 349, 349, 349, 349, 347, 351, 335, 344, 332, 336, 345];
            assert_eq!(clip, ability_art::WAKE_GROUND_RISE);
            assert_eq!(slots[((age * 18 / 60) as usize).min(19)], original[(((t - 83) * 18 / 60) as usize).min(19)]);
        }
        step(&mut bench, &mut player, false, false, 0);
    }
    assert!(!bench.locks_control());
}

#[test]
fn getting_off_gives_control_back_after_the_wait_and_idle_pause() {
    let mut player = hk_sim::Player::spawn(45, 50);
    let mut bench = State::new();
    seated(&mut bench, &mut player);
    // The press: `Get Off` ends on its 0.25 s `Wait` (15 ticks, before the clip's 25), `Idle Pause` holds 0.1 s
    // (6 ticks), then `Regain Control`.
    step(&mut bench, &mut player, false, true, 0);
    let mut locked = 0;
    while bench.locks_control() {
        step(&mut bench, &mut player, false, false, 0);
        locked += 1;
        assert!(locked < 200);
    }
    assert_eq!(locked, 21);
    assert!(!bench.at_bench());
}

#[test]
fn the_get_off_clip_gives_way_to_idle_when_the_wait_ends() {
    let mut player = hk_sim::Player::spawn(45, 50);
    let mut bench = State::new();
    seated(&mut bench, &mut player);
    step(&mut bench, &mut player, false, true, 0);
    let mut clips = Vec::new();
    while bench.locks_control() {
        clips.push(bench.animation(None).map(|(c, _)| c));
        step(&mut bench, &mut player, false, false, 0);
    }
    assert_eq!(clips.iter().filter(|c| **c == Some(9)).count(), 15, "Get Off (clip base + 2) for 0.25 s");
    assert_eq!(clips.iter().filter(|c| **c == Some(0)).count(), 6, "Idle for 0.1 s");
}

#[test]
fn left_or_right_turns_the_knight_before_he_gets_off_and_up_keeps_his_facing() {
    for (turn, start, end) in [(-1, 1, -1), (1, -1, 1), (0, -1, -1), (0, 1, 1)] {
        let mut player = hk_sim::Player::spawn(45, 50);
        player.facing = start;
        let mut bench = State::new();
        seated(&mut bench, &mut player);
        step(&mut bench, &mut player, false, true, turn);
        assert_eq!(player.facing, end, "turn {turn} from {start}");
    }
}

#[test]
fn the_bench_takes_no_new_rest_until_regain_controls_half_second_ends() {
    let mut player = hk_sim::Player::spawn(45, 50);
    let mut bench = State::new();
    seated(&mut bench, &mut player);
    step(&mut bench, &mut player, false, true, 0);
    while bench.locks_control() {
        step(&mut bench, &mut player, false, false, 0);
    }
    // Free to move, but UP on the bench does nothing for 0.5 s (30 ticks)...
    for _ in 0..29 {
        assert!(!step(&mut bench, &mut player, true, false, 0).sat);
        assert!(!bench.locks_control());
    }
    // ...and sits him again once `Reactivate` has run.
    step(&mut bench, &mut player, false, false, 0);
    assert!(step(&mut bench, &mut player, true, false, 0).sat);
}

#[test]
fn resting_ten_seconds_puts_the_knight_to_sleep_once_and_a_press_still_gets_him_up() {
    let mut player = hk_sim::Player::spawn(45, 50);
    let mut bench = State::new();
    seated(&mut bench, &mut player);
    // `seated` ran 81 steps (the sat step is `Sitting(0)`'s); `Resting` listens from tick 36, so its 10 s `Wait`
    // ends at tick 636, the 638th step.
    let mut ticks = 81;
    while bench.ability_animation().is_none() {
        assert!(bench.resting());
        step(&mut bench, &mut player, false, false, 0);
        ticks += 1;
        assert!(ticks < 2000);
    }
    assert_eq!(ticks, 36 + 600 + 2);
    // The clip holds its last frame (the stub's clip is 10 ticks).
    for _ in 0..40 {
        step(&mut bench, &mut player, false, false, 0);
    }
    assert_eq!(bench.ability_animation(), Some((bench::SIT_FALL_ASLEEP_FOR_TESTS, 9)));
    let got = step(&mut bench, &mut player, false, true, 0);
    assert!(got.got_up && bench.ability_animation().is_none());
}

#[test]
fn without_the_respawn_pack_he_keeps_sitting_and_is_not_asked_again_that_rest() {
    let mut player = hk_sim::Player::spawn(45, 50);
    let mut bench = State::new();
    seated(&mut bench, &mut player);
    ability_art::READY.with(|r| r.set(false));
    let mut drowsy_at = None;
    for tick in 81..2000 {
        if bench.drowsy() && drowsy_at.is_none() {
            drowsy_at = Some(tick);
        }
        step(&mut bench, &mut player, false, false, 0);
    }
    // The pack was asked for before the sleep tick, then let go when it was not in.
    assert!(drowsy_at.is_some_and(|t| t < 638));
    assert!(!bench.drowsy());
    assert!(bench.resting() && bench.ability_animation().is_none());
    // The pack arriving later does not put him to sleep: the rest asked once.
    ability_art::READY.with(|r| r.set(true));
    for _ in 0..700 {
        step(&mut bench, &mut player, false, false, 0);
    }
    assert!(bench.resting() && bench.ability_animation().is_none() && !bench.drowsy());
    assert!(step(&mut bench, &mut player, false, true, 0).got_up);
}

#[path = "../game/src/quick_map.rs"]
mod quick_map;

#[test]
fn quill_update_finishes_all_sixteen_frames_before_resting() {
    let mut player = hk_sim::Player::spawn(45, 50);
    let mut bench = State::new();
    assert!(step(&mut bench, &mut player, true, false, 0).sat);
    for _ in 0..31 {
        if step(&mut bench, &mut player, false, false, 0).rest {
            bench.update_map();
        }
    }
    for _ in 31..36 {
        assert!(!step(&mut bench, &mut player, false, true, 0).got_up);
    }
    for age in 0..80 {
        assert_eq!(bench.animation(None), Some((12, age)));
        let source = |i| [0, [4, 5, 16][i - 10], 12 << 16, 2];
        assert_eq!(bench.room_pose(None, 13, source), Some((12, age)));
        assert_eq!(bench.room_pose(None, 10, |_| panic!("old table")), Some((8, 0)));
        assert_eq!(bench.room_pose(None, 13, |_| [0, 4, 12 << 16, 2]), Some((8, 0)));
        assert!(!bench.resting());
        assert!(!step(&mut bench, &mut player, false, true, 0).got_up);
    }
    assert!(bench.resting());
    assert!(step(&mut bench, &mut player, false, true, 0).got_up);
}

#[test]
fn seated_map_owns_the_buttons_through_sit_map_close() {
    for held in [1, 5, 6, 8, 15, 16, 40] {
        let mut player = hk_sim::Player::spawn(45, 50);
        let mut bench = State::new();
        seated(&mut bench, &mut player);
        let mut map = quick_map::Quick::NEW;
        // Wait 0.25 s to show the map. Close Map takes one frame, then
        // Sit Map Close (5/12 s) finishes ahead of the 1 s fallback.
        let leave = held.max(15) + 1 + 26;
        for t in 1..=leave {
            let down = t <= held;
            assert_eq!(map.seated(down, || bench.resting()), t == 16 && down);
            assert_eq!(map.open, t >= 16 && down);
            let event = step_map(&mut bench, &mut player, false, t > 1, 0, map.locks_control());
            assert_eq!(event.got_up, t == leave, "held {held} tick {t}");
            let pose = bench.animation(map.seated_clip());
            if t <= held.max(15) {
                assert_eq!(pose, Some((10, (t - 1).min(15))));
            } else if t < leave {
                assert_eq!(pose, Some((11, (26u32 - (leave - t)).saturating_sub(1))));
            } else {
                assert_eq!(pose, Some((9, 0)));
            }
        }
    }
}

#[test]
fn second_bench_press_requests_the_map_pane_during_open_only() {
    for gap in 1..=16 {
        let mut map = quick_map::Quick::NEW;
        assert!(!map.seated(true, || true));
        for _ in 0..gap {
            assert!(!map.seated(false, || unreachable!()));
        }
        assert_eq!(map.seated(true, || true), gap <= 14);
        assert!(!map.open);
        assert!(!map.seated(true, || unreachable!()));
    }
}

#[test]
fn hazard_respawn_reuses_the_original_twenty_sprites_at_sixteen_fps() {
    // resources.assets:20600 Hazard Respawn against the actual Wake Up Ground Rise sequence.
    let hazard = [349,349,349,349,349,349,349,349,349,349,349,349,347,351,335,344,332,336,345,7];
    let rise = [352,346,348,337,350,338,334,341,349,349,349,349,349,347,351,335,344,332,336,345];
    let mut player = hk_sim::Player::spawn(45, 50);
    let mut bench = State::new();
    for delay in [0, 15, 100] {
        bench.hazard_wake();
        for tick in 0..75 {
            ability_art::READY.with(|v| v.set(tick >= delay));
            assert!(bench.recovering() && bench.waking_on_ground() && bench.locks_control());
            assert!(!bench.seated() && !bench.respawning());
            let expected = hazard[tick * 16 / 60];
            if expected == 7 {
                assert_eq!(bench.animation(None), Some((0, 0)));
                assert_eq!(bench.ability_animation(), None);
            } else if tick < delay {
                assert_eq!(bench.ability_animation(), None);
            } else {
                let (clip, age) = bench.ability_animation().unwrap();
                assert_eq!(clip, ability_art::WAKE_GROUND_RISE);
                assert_eq!(rise[(age * 18 / 60) as usize], expected, "tick {tick}");
            }
            assert!(!step(&mut bench, &mut player, true, true, -1).sat);
        }
        assert!(!bench.locks_control() && !bench.recovering() && !bench.waking_on_ground());
    }
    ability_art::READY.with(|v| v.set(true));
}

#[test]
fn only_a_bench_respawn_requests_a_silent_map_update_once() {
    for on_bench in [false, true] {
        let mut player = hk_sim::Player::spawn(45, 50);
        let mut bench = State::new();
        bench.respawn(on_bench);
        let mut wakes = 0;
        for _ in 0..160 {
            let events = step(&mut bench, &mut player, false, false, 0);
            assert!(!events.rest && !events.sat);
            if events.woke {
                wakes += 1;
                assert!(bench.resting());
            }
        }
        assert_eq!(wakes, u32::from(on_bench));
    }
}
