//! The Knight between taking a gate and the screen going dark, from `HeroController`
//! (`LeaveScene`, and `FixedUpdate` while `transitionState` is exiting).
//!
//! `LeaveScene` sets `transition_vel` by the gate's side and `FixedUpdate` then drives the body with
//! gravity off: the horizontal speed is `transition_vel.x`, and the vertical one is the body's own
//! plus `transition_vel.y`, every physics step. So a side gate runs him out at `RUN_SPEED`; a
//! bottom gate (`transition_vel` zero) keeps the fall he had; and a top gate (`MIN_JUMP_SPEED`
//! upward) adds 3 units a second to his rise on each of the 50 steps of a second, so he leaves
//! through the top faster and faster instead of hanging at the top of his jump.
use crate::ONE;

/// `HeroController.MIN_JUMP_SPEED`, units a second: `transition_vel.y` of a top gate.
pub const MIN_JUMP_SPEED: i32 = 3 * ONE;
/// What a top gate adds to the vertical speed on one 60 Hz tick: `MIN_JUMP_SPEED` on each
/// 0.02 s step is 150 units a second gained every second, which is 2.5 a tick.
pub const TOP_GAIN: i32 = MIN_JUMP_SPEED * 50 / 60;
/// Source gate sides (world metadata): 3 a top gate, 4 a bottom one.
pub const TOP: u8 = 3;
pub const BOTTOM: u8 = 4;

/// The vertical move of tick `age` (1 on the first tick after the gate was taken) of a Knight who
/// took a gate of `side` with vertical speed `vy`. Gravity is off, so `vy` itself does not change;
/// side gates and doors return 0 (their run or their clip is the caller's).
pub fn rise(side: u8, vy: i32, age: u16) -> i32 {
    match side {
        TOP => (vy + TOP_GAIN * i32::from(age)) / 60,
        BOTTOM => vy / 60,
        _ => 0,
    }
}
