//! Native run of the Knight's pad view (`game/src/hero_pad.rs`): the hand-over between a menu and play.
//!
//! A press a menu, panel or prompt answered is the menu's. The bench's Save question closed by Cross on No took
//! the Knight off the bench one time in six (candidate c20, the diag-bench-no-downcross walk): the prompt read
//! the pad as polled, and on a tick without a FixedUpdate the Knight's late view still held the pad from before
//! the press, so the same press arrived a second time as his own.
#![allow(dead_code)]
extern crate self as psx_pad;
pub mod button {
    pub const UP: u16 = 0x0010;
    pub const RIGHT: u16 = 0x0020;
    pub const DOWN: u16 = 0x0040;
    pub const LEFT: u16 = 0x0080;
    pub const CROSS: u16 = 0x4000;
}
#[path = "../../../game/src/hero_pad.rs"]
pub mod hero_pad;
use hero_pad::Latency;

/// The main loop's glue (main.rs): one consumed tick. Returns the Knight's pad.
fn tick(l: &mut Latency, raw: u16, menu: bool) -> u16 {
    let delayed = l.delayed(raw);
    l.hero(raw, delayed, menu)
}

/// The ticks at which the Knight's pad shows a press of `b` (held now, not on his previous tick).
fn presses(hero: &[u16], b: u16) -> Vec<usize> {
    (1..hero.len()).filter(|&i| hero[i] & b != 0 && hero[i - 1] & b == 0).collect()
}

/// Every phase of the 50 Hz accumulator, every hold length: the prompt is up until the tick the press lands
/// (it closes on it), and the Knight then reads the pad late.
#[test]
fn a_press_that_closed_a_prompt_is_not_the_knights() {
    for b in [button::CROSS, button::LEFT, button::RIGHT] {
        for phase in 0..6 {
            for held in 1..8 {
                let mut l = Latency::new(phase);
                let press = 10;
                let hero: Vec<u16> = (0..40)
                    .map(|t| {
                        let raw = if (press..press + held).contains(&t) { b } else { 0 };
                        tick(&mut l, raw, t <= press)
                    })
                    .collect();
                assert_eq!(presses(&hero, b), [press], "button {b:#x} phase {phase} held {held}");
            }
        }
    }
}

/// A menu that keeps the pad until its closing press is released (the pause list, a conversation, the shop):
/// the release tick is its last, and the Knight's late view must not still hold the button after it.
#[test]
fn a_press_released_inside_a_menu_is_not_the_knights() {
    for phase in 0..6 {
        for held in 1..8 {
            let mut l = Latency::new(phase);
            let press = 10;
            let hero: Vec<u16> = (0..40)
                .map(|t| {
                    let raw = if (press..press + held).contains(&t) { button::CROSS } else { 0 };
                    tick(&mut l, raw, t <= press + held)
                })
                .collect();
            assert_eq!(presses(&hero, button::CROSS), [press], "phase {phase} held {held}");
        }
    }
}

/// Play itself is unchanged: a press reaches the Knight one tick late on a tick that holds a step, two on the
/// one in six that holds none, once; the other buttons at once.
#[test]
fn in_play_a_late_button_arrives_once_one_or_two_ticks_late() {
    let mut late = [0usize; 3];
    for phase in 0..6 {
        let mut l = Latency::new(phase);
        let hero: Vec<u16> = (0..40)
            .map(|t| tick(&mut l, if (10..13).contains(&t) { button::CROSS | button::UP } else { 0 }, false))
            .collect();
        let p = presses(&hero, button::CROSS);
        assert_eq!(p.len(), 1);
        late[p[0] - 10] += 1;
        assert_eq!(presses(&hero, button::UP), [10]);
    }
    assert_eq!(late, [0, 5, 1]);
}

/// The jump's two windows against the original's rule, for every phase of its 50 Hz steps and every tick the pad can go
/// down on: `Update` answers a press on its own frame; the ledge buffer and the queue hold two fixed steps.
#[test]
fn a_late_or_early_jump_fires_when_the_originals_does() {
    use hk_sim::{Params, Player, ONE};
    const P: Params = Params {
        speed: 8 * ONE,
        jump: 16 * ONE,
        gravity: 47 * ONE,
        fall: 20 * ONE,
        hold_ticks: 12,
        min_ticks: 5,
        jump_queue_ticks: 2,
        ledge_buffer_ticks: 2,
        half_width: ONE / 2,
        bottom: -ONE,
        top: ONE,
        ..Params::ZERO
    };
    // Whether tick `t` holds a step, by the accumulator's rule.
    let step = |phase: usize, t: usize| (phase + 5 * (t + 1)) / 6 > (phase + 5 * t) / 6;
    // The tick he leaves (or touches) the floor on, and the tick he jumps on, with the pad down from `press`.
    let run = |phase: usize, press: usize, drop: bool| {
        let mut l = Latency::new(phase as u8);
        let mut p = if drop { Player::spawn(-6 * ONE, 3 * ONE) } else { Player::spawn(-2 * ONE, ONE) };
        let (mut edge, mut jumped) = (None, None);
        for t in 0..60 {
            let raw = if t >= press { button::CROSS } else { 0 };
            let pad = l.delayed(raw);
            assert_eq!(l.stepped(), step(phase, t));
            if !l.stepped() {
                p.between_steps();
            }
            let was = p.grounded;
            p.step(P, i32::from(!drop), pad & button::CROSS != 0, 1, |_| [-40 * ONE, 0, 0, 0]);
            if p.jumping && jumped.is_none() {
                jumped = Some(t);
            }
            if jumped.is_none() && t > 1 && p.grounded != was {
                edge = edge.or(Some(t));
            }
        }
        (edge, jumped)
    };
    for phase in 0..6 {
        let steps = |after: usize, to: usize| (after + 1..=to).filter(|&t| step(phase, t)).count();
        let left = run(phase, 99, false).0.unwrap();
        for press in left..left + 7 {
            let ours = run(phase, press, false).1.is_some();
            assert_eq!(ours, steps(left, press) < 2, "ledge: phase {phase}, press {} after it", press - left);
        }
        let landed = run(phase, 99, true).0.unwrap();
        for press in landed - 7..landed {
            let ours = run(phase, press, true).1.is_some();
// The original lands only in a step, so a landing on a tick without one has no answer to compare.
            if step(phase, landed) {
                assert_eq!(ours, steps(press, landed) <= 2, "landing: phase {phase}, press {} before it", landed - press);
            }
        }
    }
}
