//! `HeroController.LeaveScene` and the exiting branch of `FixedUpdate`: what the Knight does while
//! the screen fades after a top or a bottom gate. Values from the original's serialized
//! HeroController (`MIN_JUMP_SPEED` 3.0) and its 0.02 s physics step.
use hk_sim::leave_scene::{rise, BOTTOM, MIN_JUMP_SPEED, TOP, TOP_GAIN};
use hk_sim::ONE;

/// The original, in its own steps: `n` physics steps of 0.02 s after `LeaveScene`, the speed set
/// before the body moves. Returns the height gained in Q16.
fn source_rise(transition_vy: i32, mut vy: i32, steps: u32) -> i32 {
    let mut y = 0;
    for _ in 0..steps {
        vy += transition_vy;
        y += vy / 50;
    }
    y
}

fn port_rise(side: u8, vy: i32, ticks: u16) -> i32 {
    (1..=ticks).map(|age| rise(side, vy, age)).sum()
}

#[test]
fn the_constant_is_the_source_value() {
    assert_eq!(MIN_JUMP_SPEED, 3 * ONE);
    assert_eq!(TOP_GAIN, 5 * ONE / 2, "3 a step, 50 steps a second, 60 ticks a second");
}

#[test]
fn a_top_gate_carries_him_up_faster_each_tick() {
    // Taken at the top of a jump: he does not hang there.
    let first = rise(TOP, 0, 1);
    assert_eq!(first, TOP_GAIN / 60);
    let mut last = first;
    for age in 2..=6 {
        let now = rise(TOP, 0, age);
        assert!(now > last, "tick {age} rises more than the one before");
        last = now;
    }
    // Still falling a little when the gate took him: the gain turns it into a rise by the second tick.
    assert!(rise(TOP, -2 * ONE, 1) > -ONE / 20);
    assert!(rise(TOP, -2 * ONE, 2) > 0);
}

#[test]
fn a_top_gate_matches_the_source_over_a_tenth_and_half_a_second() {
    for vy in [0, 5 * ONE, 16 * ONE] {
        // 6 ticks are 5 steps; 30 ticks are 25.
        for (ticks, steps) in [(6u16, 5u32), (30, 25)] {
            let want = source_rise(MIN_JUMP_SPEED, vy, steps);
            let got = port_rise(TOP, vy, ticks);
            // The two samplings of one constant gain differ by half a step of gain per second of travel.
            let slack = MIN_JUMP_SPEED * i32::from(ticks) / 60 / 2 + ONE / 64;
            assert!((got - want).abs() <= slack, "vy {vy} over {ticks} ticks: {got} for {want}");
        }
    }
}

#[test]
fn a_bottom_gate_keeps_the_fall_with_gravity_off() {
    let vy = -20 * ONE;
    for age in 1..=6 {
        assert_eq!(rise(BOTTOM, vy, age), vy / 60, "tick {age}: the same speed, no gravity");
    }
    assert_eq!(port_rise(BOTTOM, vy, 6), 6 * (vy / 60));
    assert_eq!(source_rise(0, vy, 5), 5 * (vy / 50));
    assert!((port_rise(BOTTOM, vy, 6) - source_rise(0, vy, 5)).abs() <= 8);
}

#[test]
fn side_gates_and_doors_are_not_moved_here() {
    for side in [0u8, 1, 2, 5] {
        for age in 1..=6 {
            assert_eq!(rise(side, 9 * ONE, age), 0);
            assert_eq!(rise(side, -9 * ONE, age), 0);
        }
    }
}
