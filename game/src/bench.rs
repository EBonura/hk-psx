//! RestBench subset of the source `Bench Control` FSM (host/benches.py): UP
//! inside the trigger starts the rest, the Knight slides to the seat and sits
//! (Sit, then Sit Idle), Rest Burst heals and sets the respawn marker and
//! offers a save. Movement, jump or attack gets off (Get Off, then Idle) and
//! control returns half a second later. While resting the quick map opens
//! (`Open Map`, input waits for `Sit Map Close`) and after
//! `Resting`'s 10 s `Wait` the Knight falls asleep once (`Fall Asleep`, the
//! `Sleeping` bool) until he gets up. The charm reminder and the map update
//! banner are raised by frame.rs at the rest. The map clips occupy slots 3..=5 in the seated bank.
//! Tilt remains unmodelled.
use crate::{
    ability_art,
    world::{Bench, Region},
};

/// iTween 0.2 s move plus the 0.3 s wait before Rest Burst.
const REST_BURST_TICK: u16 = 30;
/// Rest Burst, Pause 0.1 s, Save Game: input is listened to from here.
const RESTING_TICK: u16 = 36;
/// `Get Off` plays its clip (five frames at 12 fps, 25 ticks) beside a 0.25 s `Wait`, and the first FINISHED leaves
/// the state, so the wait ends it; `Idle Pause` then plays `Idle` for 0.1 s and `Regain Control` gives control back.
const GET_OFF_CLIP_TICKS: u16 = 15;
const GET_OFF_TICKS: u16 = GET_OFF_CLIP_TICKS + 6;
/// `Regain Control`'s 0.5 s `Wait` before `Reactivate` returns the bench to `Idle`: the Knight moves freely, but the
/// bench takes no new rest until it ends.
const REACTIVATE_TICKS: u16 = 30;
const SEAT_SLIDE_TICKS: u16 = 12; // iTween 0.2 s
#[cfg(test)]
pub const SIT_FALL_ASLEEP_FOR_TESTS: usize = ability_art::SIT_FALL_ASLEEP;
/// `Resting`'s `Wait 10` before `Fall Asleep`.
const SLEEP_TICKS: u16 = 600;
/// The respawn clips' pack is carried this long before the Knight would fall asleep, so it is in by then.
const SLEEP_FETCH_TICKS: u16 = 120;
/// `Init Resting` after a death: `Sit Fall Asleep` for 1.2 s (73 frames from the state's entry to `Startle` on the
/// original, which plays `Wake To Sit`).
const ASLEEP_TICKS: u16 = 73;
/// The camera fades back in over this many ticks as the respawned Knight appears (`RESPAWN` sent to
/// the camera's fade FSM: its `FadeIn` state waits 0.6 s, 30 physics steps on the original).
const FADE_IN_TICKS: u16 = 36;
/// `Wake Up Ground`'s 25 identical lying frames at 18 fps.
const LYING_TICKS: u32 = 25 * 60 / 18;
/// The whole `Wake Up Ground` clip: the lying frames, 20 rising frames and one last standing frame (not
/// cooked: the idle pose follows it) at 18 fps. The original gives control back when it completes
/// (153 ticks after the clip starts, measured with hkref), so the last rising frame is held for the
/// standing frame's ticks.
const WAKE_GROUND_TICKS: u32 = 46 * 60 / 18;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Idle,
    /// A death respawn that waits for its scene to load and tick, to find the bench it woke on.
    Respawned,
    Asleep(u16),
    Waking(u16),
    /// A death respawn at the new-game spawn waiting for its first tick (`Wake Up Ground`).
    RespawnedGround,
    Lying(u16),
    Rising(u16),
    /// Hazard Respawn (resources.assets:20600), 20 frames at 16 fps.
    Hazard(u16),
    /// Vengeful Spirit's pickup: the Knight lies where he woke (`Wake Up Ground`'s lying frame) until the Shaman's
    /// `Regain Control` (`rise`).
    Prone,
    Sitting(u16),
    GettingOff(u16),
    /// Control is back; the bench waits out `Regain Control` before it can be sat on again.
    Reactivating(u16),
}
pub struct State {
    phase: Phase,
    /// The respawn found its bench: the Knight stays seated after waking, as after a rest. A card
    /// whose marker is not at a bench (the seeded test fixtures) wakes and then stands.
    at_bench: bool,
    seat: [i32; 2],
    clip_base: u16,
    start_x: i32,
    /// The `Sitting` tick `Resting` (re)started at: input and the sleep wait count from here.
    listen_from: u16,
    /// The `Sitting` tick the Knight fell asleep at (0 awake), and `Sleeping` (he does not fall asleep twice).
    asleep_at: u16,
    slept: bool,
}
#[no_mangle]
pub static mut HK_BENCH_RESTS: u32 = 0;
/// Death respawns that woke asleep on a bench, and ones that woke on the ground, for the route pins.
#[no_mangle]
pub static mut HK_BENCH_WAKES: u32 = 0;
#[no_mangle]
pub static mut HK_GROUND_WAKES: u32 = 0;
/// Whether the bench or a wake holds the Knight (any phase but Idle), for the routes.
#[no_mangle]
pub static mut HK_BENCH_HOLDS: u8 = 0;
#[derive(Clone, Copy, Default)]
pub struct Events {
    /// Rest Burst this tick: heal to full and set the respawn marker, then save.
    pub rest: bool,
    /// `Start Rest` this tick, which plays `bench_rest`.
    pub sat: bool,
    /// `Game Paused?` to `Charm Msg Down`: the Knight gets up this tick.
    pub got_up: bool,
    /// Startle reached Update Map Silently after a death at a bench.
    pub woke: bool,
}
/// A tick count for the hint's every-eighth-tick bench search.
static mut SCAN: u8 = 0;
impl State {
    pub const fn new() -> Self {
        Self {
            phase: Phase::Idle,
            at_bench: false,
            seat: [0; 2],
            clip_base: 0,
            start_x: 0,
            listen_from: RESTING_TICK,
            asleep_at: 0,
            slept: false,
        }
    }
    /// A death respawn is under way: the scene is loading or the Knight is waking (`Respawned` to `Rising`).
    pub fn respawning(&self) -> bool {
        matches!(
            self.phase,
            Phase::Respawned
                | Phase::Asleep(_)
                | Phase::Waking(_)
                | Phase::RespawnedGround
                | Phase::Lying(_)
                | Phase::Rising(_)
                | Phase::Prone
        )
    }
    /// A hazard returns to the checkpoint in this scene, not the last bench.
    pub fn hazard_wake(&mut self) {
        self.phase = Phase::Hazard(0);
    }
    pub fn recovering(&self) -> bool {
        matches!(self.phase, Phase::Hazard(_))
    }
    /// Back from a hazard, or from a death without a bench, and not yet up: `FinishedEnteringScene` ends `disablePause`
    /// after the clip there, and before he wakes on a bench.
    pub fn waking_on_ground(&self) -> bool {
        matches!(self.phase, Phase::Hazard(_) | Phase::Respawned | Phase::RespawnedGround | Phase::Lying(_) | Phase::Rising(_))
    }
    /// After the black of Vengeful Spirit's pickup: lying until `rise`.
    pub fn prone(&mut self) {
        self.phase = Phase::Prone;
    }
    /// `Regain Control`: Check Fall's Get Up has already played to completion.
    pub fn rise(&mut self) {
        if self.phase == Phase::Prone {
            self.phase = Phase::Idle;
        }
    }
    pub fn locks_control(&self) -> bool {
        !matches!(self.phase, Phase::Idle | Phase::Reactivating(_))
    }
    pub fn seated(&self) -> bool {
        matches!(self.phase, Phase::Sitting(_))
    }
    /// `Resting` (or asleep in it): the quick map may open.
    pub fn resting(&self) -> bool {
        matches!(self.phase, Phase::Sitting(t) if t >= self.listen_from)
    }
    /// Seated long enough that the respawn clips' pack (`Sit Fall Asleep`) should be carried in.
    pub fn drowsy(&self) -> bool {
        matches!(self.phase, Phase::Sitting(t) if !self.slept && t + SLEEP_FETCH_TICKS >= self.listen_from + SLEEP_TICKS)
            || (self.asleep_at != 0 && self.seated())
    }
    /// `PlayerData.atBench`: `Bench Control` sets it at `Start Rest` and in `Init Resting` (a
    /// respawn asleep on the bench) and clears it at `Wake?`, as the Knight gets off.
    pub fn at_bench(&self) -> bool {
        match self.phase {
            Phase::Sitting(_) => true,
            Phase::Asleep(_) | Phase::Waking(_) => self.at_bench,
            _ => false,
        }
    }
    pub fn seat(&self) -> [i32; 2] {
        self.seat
    }
    /// Only Update Map plays Map Update (16 frames at 12 Hz). Startle's
    /// Update Map Silently after death skips it.
    pub fn update_map(&mut self) {
        self.listen_from = RESTING_TICK + 80;
    }
    /// Actor clips follow the Knight's clips in the same table. A staged
    /// bank predating the three map clips must never draw those actors as
    /// the Knight or index past the table while a bench is in use.
    pub fn room_pose(
        &self,
        map: Option<(usize, u32)>,
        count: usize,
        clip: impl Fn(usize) -> [u32; 4],
    ) -> Option<(usize, u32)> {
        let pose = self.animation(map)?;
        let base = self.clip_base as usize;
        if pose.0 >= base + 3 {
            let matches = |i, frames| {
                let c = clip(base + i);
                c[1] == frames && c[2] == 12 << 16
            };
            if base + 5 >= count || !matches(3, 4) || !matches(4, 5) || !matches(5, 16) {
                return Some((base + 1, 0));
            }
        }
        Some(pose)
    }

    pub fn animation(&self, map: Option<(usize, u32)>) -> Option<(usize, u32)> {
        match self.phase {
            Phase::Idle
            | Phase::Respawned
            | Phase::Asleep(_)
            | Phase::Waking(_)
            | Phase::RespawnedGround
            | Phase::Lying(_)
            | Phase::Rising(_)
            | Phase::Prone
            | Phase::Reactivating(_) => None,
            // The twentieth frame is sprite 7, also the first room Idle frame.
            Phase::Hazard(t) => (t >= 72).then_some((0, 0)),
            Phase::Sitting(t) => Some(if let Some((offset, age)) = map {
                (self.clip_base as usize + offset, age)
            } else if t >= RESTING_TICK && t < self.listen_from {
                (self.clip_base as usize + 5, u32::from(t - RESTING_TICK))
            } else if t < 18 {
                (self.clip_base as usize, t as u32)
            } else {
                (self.clip_base as usize + 1, (t - 18) as u32)
            }),
            Phase::GettingOff(t) => Some(if t < GET_OFF_CLIP_TICKS {
                (self.clip_base as usize + 2, t as u32)
            } else {
                (0, (t - GET_OFF_CLIP_TICKS) as u32)
            }),
        }
    }
    pub fn reset(&mut self) {
        self.phase = Phase::Idle;
    }
    /// The Knight comes back from a death at his bench: asleep, then waking, with control locked.
    pub fn respawn(&mut self, at_bench: bool) {
        self.phase = if at_bench {
            Phase::Respawned
        } else {
            Phase::RespawnedGround
        };
    }
    /// The ability clip (`ability_art`) that owns the body while the Knight sleeps or wakes.
    pub fn ability_animation(&self) -> Option<(usize, u32)> {
        match self.phase {
            Phase::Asleep(t) => Some((ability_art::SIT_FALL_ASLEEP, u32::from(t))),
            // `Fall Asleep` on a bench he rests at: the clip plays once and holds its last frame.
            Phase::Sitting(t) if self.asleep_at != 0 => Some((
                ability_art::SIT_FALL_ASLEEP,
                u32::from(t - self.asleep_at).min(ability_art::clip_ticks(ability_art::SIT_FALL_ASLEEP) - 1),
            )),
            Phase::Waking(t) => Some((ability_art::WAKE_TO_SIT, u32::from(t))),
            Phase::Lying(t) => Some((ability_art::WAKE_GROUND_LIE, u32::from(t))),
            // Only once the lying art is in (it streams with the scene, `carry_streamed_art`); he stands until then.
            Phase::Prone if ability_art::ready(ability_art::WAKE_GROUND_LIE) => {
                let Some(t) = crate::shaman::rise_age() else {
                    return Some((ability_art::WAKE_GROUND_LIE, 0));
                };
                // Prostrate Rise plays at 12 fps. Index the existing 18 fps Wake
                // Up Ground Rise by the shared sprite IDs in resources.assets:20600.
                // The wake pack holds extra Prostrate sprites in slots 9..12.
                const AGES: [u8; 21] = [
                    7, 10, 14, 17, 20, 24, 27, 30, 34, 34, 34, 34, 37, 44, 47, 50, 54, 57, 60, 64, 40,
                ];
                Some((ability_art::WAKE_GROUND_RISE, u32::from(AGES[usize::from(t / 5)])))
            }
            // The unmodified ground rise holds 349 through slots 8..12.
            Phase::Rising(t) => Some((ability_art::WAKE_GROUND_RISE, match t {
                30..=43 => 27,
                _ => u32::from(t),
            })),
            Phase::Hazard(t) if t < 72 && ability_art::ready(ability_art::WAKE_GROUND_RISE) => {
                // Twelve frames of 349, then 347,351,335,344,332,336,345. The
                // 18 fps ground rise already carries these in slots 8 and 13..19.
                let frame = u32::from(t) * 4 / 15;
                let rise = if frame < 12 { 8 } else { frame + 1 };
                Some((ability_art::WAKE_GROUND_RISE, (rise * 10 + 2) / 3))
            }
            _ => None,
        }
    }
    /// Screen darkness while the respawned Knight fades in, 0 (none) to 255 (black).
    pub fn fade_shade(&self) -> u8 {
        match self.phase {
            Phase::Respawned | Phase::RespawnedGround => 255,
            Phase::Asleep(t) | Phase::Lying(t) | Phase::Hazard(t) if t < FADE_IN_TICKS => {
                (255 - u32::from(t) * 255 / u32::from(FADE_IN_TICKS)) as u8
            }
            _ => 0,
        }
    }
    /// One tick. `up_pressed` is the UP edge, `leave` any jump/attack/direction
    /// press and `turn` the side a LEFT (-1) or RIGHT (+1) press asks for, 0 for
    /// neither; the hero body is the Knight's collision box.
    pub fn tick(
        &mut self,
        region: &Region,
        hero_body: [i32; 4],
        player: &mut hk_sim::Player,
        grounded: bool,
        can_control: bool,
        up_pressed: bool,
        leave: bool,
        turn: i32,
        map_open: bool,
    ) -> Events {
        let mut events = Events::default();
        unsafe {
            HK_BENCH_HOLDS = u8::from(self.locks_control());
        }
        match self.phase {
            Phase::Idle => {
                if !(grounded && can_control) {
                    unsafe { crate::dialogue::BENCH_PROMPT = None };
                    return events;
                }
                // The hint needs the search only every eighth tick (it walks the room's objects: on
                // secret-c37's thirteen husks every tick cost 0.04 of a vblank a frame); a press searches.
                let scan = unsafe {
                    SCAN = SCAN.wrapping_add(1);
                    SCAN & 7 == 0
                };
                if !up_pressed && !scan {
                    return events;
                }
                let bench = crate::world::benches(region).find(|b: &Bench| {
                    b.bounds[0] <= hero_body[2]
                        && b.bounds[2] >= hero_body[0]
                        && b.bounds[1] <= hero_body[3]
                        && b.bounds[3] >= hero_body[1]
                });
                // Bench Control's `In Range` raises the `Rest` marker over the bench (`ShowPromptMarker` at its
                // `Prompt Marker` child; host/scene_triggers.py cooks the point).
                unsafe {
                    crate::dialogue::BENCH_PROMPT =
                        bench.map(|b| crate::scene_triggers::bench_marker(region.scene, b.seat))
                };
                if !up_pressed {
                    return events;
                }
                if let Some(bench) = bench {
                    events.sat = true;
                    unsafe { crate::dialogue::BENCH_PROMPT = None };
                    self.phase = Phase::Sitting(0);
                    (self.listen_from, self.asleep_at, self.slept) = (RESTING_TICK, 0, false);
                    self.seat = bench.seat;
                    self.clip_base = bench.clip_base;
                    self.start_x = player.x;
                }
            }
            Phase::Respawned => {
                // The respawn clips are a carried pack (ability_art.rs `STREAMS`): the screen stays
                // black until it is in, which is at the first tick unless the pool fetch lost its race.
                if !ability_art::ready(ability_art::SIT_FALL_ASLEEP) {
                    return events;
                }
                // The marker put the Knight on the seat: the bench is the one he stands in.
                let found = crate::world::benches(region).find(|b: &Bench| {
                    b.bounds[0] <= hero_body[2]
                        && b.bounds[2] >= hero_body[0]
                        && b.bounds[1] <= hero_body[3]
                        && b.bounds[3] >= hero_body[1]
                });
                self.at_bench = found.is_some();
                if let Some(bench) = found {
                    self.seat = bench.seat;
                    self.clip_base = bench.clip_base;
                }
                self.phase = Phase::Asleep(0);
                unsafe {
                    HK_BENCH_WAKES += 1;
                }
            }
            Phase::RespawnedGround => {
                if !ability_art::ready(ability_art::WAKE_GROUND_LIE) {
                    return events;
                }
                self.phase = Phase::Lying(0);
                unsafe {
                    HK_GROUND_WAKES += 1;
                }
            }
            Phase::Lying(t) => {
                // The lying pose is one cooked frame held for the clip's first 25 frames.
                self.phase = if u32::from(t) + 1 >= LYING_TICKS {
                    Phase::Rising(0)
                } else {
                    Phase::Lying(t + 1)
                };
            }
            // Held until the Shaman's `Regain Control` (`rise`).
            Phase::Prone => {}
            Phase::Hazard(t) => {
                // Disc latency cannot extend the lock or the invulnerability timer.
                self.phase = if t + 1 < 75 { Phase::Hazard(t + 1) } else { Phase::Idle };
            }
            Phase::Rising(t) => {
                self.phase = if u32::from(t) + 1 >= WAKE_GROUND_TICKS - LYING_TICKS {
                    Phase::Idle
                } else {
                    Phase::Rising(t + 1)
                };
            }
            Phase::Asleep(t) => {
                player.vy = 0;
                player.jumping = false;
                self.phase = if t + 1 >= ASLEEP_TICKS {
                    Phase::Waking(0)
                } else {
                    Phase::Asleep(t + 1)
                };
            }
            Phase::Waking(t) => {
                player.vy = 0;
                player.jumping = false;
                // Seated and listening for input, as after the Rest Burst.
                self.phase = if t + 1 >= ability_art::clip_ticks(ability_art::WAKE_TO_SIT) as u16 {
                    if self.at_bench {
                        (self.listen_from, self.asleep_at, self.slept) = (RESTING_TICK, 0, false);
                        events.woke = true;
                        Phase::Sitting(RESTING_TICK + 1)
                    } else {
                        Phase::Idle
                    }
                } else {
                    Phase::Waking(t + 1)
                };
            }
            Phase::Sitting(t) => {
                // Start Rest slides the Knight onto the seat; it stays put after.
                if t < SEAT_SLIDE_TICKS {
                    // seat - start fits i32 while positions stay inside +/-2^30.
                    player.x = self.start_x
                        + hk_sim::fixed::mul_div_i32(
                            self.seat[0] - self.start_x,
                            t as i32 + 1,
                            SEAT_SLIDE_TICKS as i32,
                        );
                }
                player.vy = 0;
                player.jumping = false;
                if t == REST_BURST_TICK {
                    events.rest = true;
                    unsafe {
                        HK_BENCH_RESTS = HK_BENCH_RESTS.saturating_add(1);
                    }
                }
                if map_open {
                    // `Open Map` to `Close Anim`: the map owns the buttons, the sleeping pose gives way to the
                    // map, including Close Anim. Resting resumes on the next tick.
                    self.asleep_at = 0;
                    self.listen_from = t.saturating_add(1);
                    self.phase = Phase::Sitting(t.saturating_add(1));
                } else if t >= self.listen_from && leave {
                    // `Get Left` / `Get Right` set `Face Hero Right`, and `Facing?` turns the Knight that way before
                    // `Get Off`; `Get Up` (jump, attack, up, down) keeps the way he faces.
                    if turn != 0 {
                        player.facing = turn;
                    }
                    self.phase = Phase::GettingOff(0);
                    self.asleep_at = 0;
                    events.got_up = true;
                } else {
                    // Asked once a rest: with the respawn pack in (carried from `drowsy`), he falls asleep;
                    // without it he keeps sitting, and the pack is no longer asked for this rest.
                    if !self.slept && t >= self.listen_from.saturating_add(SLEEP_TICKS) {
                        self.slept = true;
                        if ability_art::ready(ability_art::SIT_FALL_ASLEEP) {
                            self.asleep_at = t.max(1);
                        }
                    }
                    self.phase = Phase::Sitting(t.saturating_add(1));
                }
            }
            Phase::GettingOff(t) => {
                player.vy = 0;
                self.phase = if t + 1 >= GET_OFF_TICKS {
                    Phase::Reactivating(0)
                } else {
                    Phase::GettingOff(t + 1)
                };
            }
            Phase::Reactivating(t) => {
                unsafe { crate::dialogue::BENCH_PROMPT = None };
                self.phase = if t + 1 >= REACTIVATE_TICKS {
                    Phase::Idle
                } else {
                    Phase::Reactivating(t + 1)
                };
            }
        }
        events
    }
}
