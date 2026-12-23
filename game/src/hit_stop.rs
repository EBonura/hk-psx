//! The world's hit stop: `GameManager.FreezeMoment(type)`, which ramps `Time.timeScale` down to 0, holds it and ramps it
//! back, all in real time. The Knight's own hurt and death freeze is `Vitals::freeze_ticks` (hk-sim vitals.rs); this is
//! the same stop asked for by anything else: every kill (`EnemyDeathEffects.RecieveDeathEvent` with `doKillFreeze`, set in
//! every death-effects component the cook reads) and a boss tree's `SendMessage FreezeMoment`.
//!
//! A ramp is held as the game time it costs: half of each ramp plus the hold, at 60 ticks a second
//! (`GameManager.FreezeMoment` IL, review 12-04): type 0 is 0.01 s down, 0.35 s held, 0.1 s up; type 1 0.04, 0.03, 0.04;
//! types 3 to 5 0.01, 0.25, 0.1. Type 2 is a slow motion (to 0.15 for 2 s), not a stop, and asks nothing here. Stops that
//! overlap run at once, as the coroutines do: the longer one is what is left.

/// Game ticks each `FreezeMoment` type stops the world for.
const TICKS: [u8; 6] = [24, 4, 0, 18, 18, 18];
/// `EnemyDeathEffects`' kill stop.
pub const KILL: i32 = 1;
/// `nail_clash_tink`'s stop when the nail meets a blade.
pub const PARRY: i32 = 3;

static mut LEFT: u8 = 0;
/// Stops asked for and ticks the world stood still, for the walks' checks.
#[no_mangle]
pub static mut HK_HIT_STOPS: u32 = 0;
#[no_mangle]
pub static mut HK_HIT_STOP_TICKS: u32 = 0;

/// `GameManager.FreezeMoment(kind)`.
pub fn freeze_moment(kind: i32) {
    let Some(&ticks) = usize::try_from(kind).ok().and_then(|k| TICKS.get(k)) else { return };
    // SAFETY: the guest is single-threaded and no interrupt handler touches it.
    unsafe {
        if ticks != 0 {
            HK_HIT_STOPS = HK_HIT_STOPS.wrapping_add(1);
        }
        LEFT = LEFT.max(ticks);
    }
}

/// One tick of real time: true while the world stands still this tick.
pub fn tick() -> bool {
    // SAFETY: as in `freeze_moment`.
    unsafe {
        if LEFT == 0 {
            return false;
        }
        LEFT -= 1;
        HK_HIT_STOP_TICKS = HK_HIT_STOP_TICKS.wrapping_add(1);
        true
    }
}

/// A new session: nothing stopped.
pub fn reset() {
    // SAFETY: as in `freeze_moment`.
    unsafe { LEFT = 0 };
}
