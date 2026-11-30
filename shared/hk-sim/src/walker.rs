//! The original `Walker` MonoBehaviour, ported once for every enemy that carries it.
//!
//! Read from the IL of Assembly-CSharp.dll (types `Walker`, `Walker/States`, `Walker/StopReasons`, `WalkerAction`,
//! `StartWalker`, `StopWalker`, `SetWalkerFacing`). The PlayMaker actions reach it through `Env::walker`
//! (fsm3_ai.rs); its own `Update` is `Walker::update`, which the actor adapter calls once a tick.
//!
//! What the component asks of Unity comes from the `Env` the adapter fills: the two `Sweep` probes it casts (a wall
//! ahead, floor ahead) for each facing, because an action may turn it between the adapter's queries and its next
//! check (`WS_*` in `Env::walker_senses`); the camera's distance condition; the hero's and its own x; the
//! `LineOfSightDetector` and `AlertRange` answers (`Env::can_see_hero`, `Env::in_alert_range`). What it does to
//! Unity goes back through the same `Env`: the body's x velocity (y kept), the transform's x scale, clip plays (ids
//! `CLIP_IDLE` and the next two, which are not cooked string ids), whether its AudioSource plays, and the
//! `TURN LEFT` / `TURN RIGHT` event it sends its GameObject (`Walker::take_turn_event`).
//!
//! Times are Q16.16 simulation ticks (seconds times 60), the unit the kernel's `Wait` counts; speeds are Q16.16
//! units a second. The original's `-Mathf.Epsilon` ("no cooldown") is -1. `Random.Range` draws come from the
//! Walker's own generator, so they do not disturb the tree's.
//!
//! No method calls another that could come back to it (the guest's simulation stack refuses recursion): the
//! `Update` that `StartMoving` runs at its end is `tick`, which never takes the waiting branch, and it cannot need
//! it, because `StartMoving` leaves the waiting and stopped states first.
use crate::fsm3::{Env, DIRTY_SCALE, DIRTY_VEL, DIRTY_VEL_X, SOUND_LOOP, SOUND_LOOP_ON};
use crate::ONE;
use psx_math::int32::mul_shr_i32;

/// `Walker.States`.
pub const NOT_READY: u8 = 0;
pub const WAITING_FOR_CONDITIONS: u8 = 1;
pub const STOPPED: u8 = 2;
pub const WALKING: u8 = 3;
pub const TURNING: u8 = 4;

/// `Walker.StopReasons`: a pause of its own (`Bored`) or one an FSM ordered (`Controlled`, StopWalker).
pub const BORED: u8 = 0;
pub const CONTROLLED: u8 = 1;

/// `Env::walker_senses` bits: a wall within the forward Sweep, floor under the edge probe, each for one facing,
/// and the camera within `CameraDistanceForActivation` (60 units, 3D) of the transform.
pub const WS_WALL_LEFT: u8 = 1;
pub const WS_WALL_RIGHT: u8 = 2;
pub const WS_FLOOR_LEFT: u8 = 4;
pub const WS_FLOOR_RIGHT: u8 = 8;
pub const WS_CAMERA_NEAR: u8 = 16;

/// The clip ids the Walker plays (`idleClip`, `walkClip`, `turnClip`): above every cooked string id.
pub const CLIP_IDLE: u32 = 0xffff_ff00;
pub const CLIP_WALK: u32 = CLIP_IDLE + 1;
pub const CLIP_TURN: u32 = CLIP_IDLE + 2;

/// `WalkerParams::flags`: the component's boolean fields and which of its references are set.
pub const PAUSES: u16 = 1;
pub const PREVENT_SCALE_CHANGE: u16 = 2;
pub const PREVENT_TURN: u16 = 4;
pub const IGNORE_HOLES: u16 = 8;
pub const PREVENT_TURNING_TO_FACE_HERO: u16 = 16;
pub const WAIT_FOR_HERO_X: u16 = 32;
pub const AMBUSH: u16 = 64;
pub const START_INACTIVE: u16 = 128;
/// `lineOfSightDetector`, `alertRange` and `audioSource` are not null.
pub const HAS_LINE_OF_SIGHT: u16 = 256;
pub const HAS_ALERT_RANGE: u16 = 512;
pub const HAS_AUDIO: u16 = 1024;

/// The serialized fields of one placement's Walker, in the units above.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WalkerParams {
    /// `walkSpeedL`, `walkSpeedR` (Q16.16 units a second, signed as authored).
    pub walk_speed: [i32; 2],
    /// `pauseTimeMin`, `pauseTimeMax`: how long a bored stop lasts (Q16.16 ticks).
    pub pause_time: [i32; 2],
    /// `pauseWaitMin`, `pauseWaitMax`: how long it walks before it stops (Q16.16 ticks).
    pub pause_wait: [i32; 2],
    /// `turnPause` (Q16.16 ticks).
    pub turn_pause: i32,
    /// `waitHeroX` (Q16.16 units).
    pub wait_hero_x: i32,
    /// `rightScale` (Q16.16).
    pub right_scale: i32,
    /// `turnAfterIdlePercentage`.
    pub turn_after_idle_percentage: i32,
    /// `PAUSES` and the rest.
    pub flags: u16,
    /// Length in 60 Hz ticks of the idle, walk and turn clips (0xffff: it loops), for `Env::anim_left`.
    pub clip_ticks: [u16; 3],
}

impl WalkerParams {
    fn has(&self, flag: u16) -> bool {
        self.flags & flag != 0
    }
}

/// One Walker component.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Walker {
    pub params: WalkerParams,
    state: u8,
    stop_reason: u8,
    current_facing: i8,
    turning_facing: i8,
    did_fulfil_camera_distance_condition: bool,
    did_fulfil_hero_x_condition: bool,
    start_inactive: bool,
    /// The facing of the `TURN LEFT` / `TURN RIGHT` event sent and not yet delivered (0: none).
    turn_event: i8,
    walk_time_remaining: i32,
    pause_time_remaining: i32,
    turn_cooldown_remaining: i32,
    rng: u32,
}

impl Walker {
    /// The component as `Awake` leaves it: `NotReady`, no facing yet.
    pub const fn new(params: WalkerParams, seed: u32) -> Self {
        Self {
            params,
            state: NOT_READY,
            stop_reason: BORED,
            current_facing: 0,
            turning_facing: 0,
            did_fulfil_camera_distance_condition: false,
            did_fulfil_hero_x_condition: false,
            start_inactive: params.flags & START_INACTIVE != 0,
            turn_event: 0,
            walk_time_remaining: 0,
            pause_time_remaining: 0,
            turn_cooldown_remaining: 0,
            rng: seed,
        }
    }
    pub fn state(&self) -> u8 {
        self.state
    }
    /// `currentFacing`: +1 right, -1 left (0 before `Start`).
    pub fn facing(&self) -> i32 {
        self.current_facing as i32
    }
    pub fn turn_cooldown(&self) -> i32 {
        self.turn_cooldown_remaining
    }
    /// The `TURN LEFT` (-1) or `TURN RIGHT` (+1) event `BeginTurning` sent, once.
    pub fn take_turn_event(&mut self) -> i8 {
        core::mem::take(&mut self.turn_event)
    }

    fn next(&mut self) -> u32 {
        self.rng = psx_fx::NrLcg::step(self.rng);
        self.rng
    }
    /// `Random.Range(float, float)`: `low + (high - low) * t`, t from 24 random bits.
    fn range(&mut self, [low, high]: [i32; 2]) -> i32 {
        let draw = (self.next() >> 8) as i32;
        low + mul_shr_i32(draw, high - low, 24)
    }
    /// `Random.Range(0, 2)`.
    fn coin(&mut self) -> bool {
        self.next() >> 31 != 0
    }
    /// `Random.Range(0, 100)`.
    fn percent(&mut self) -> i32 {
        mul_shr_i32((self.next() >> 8) as i32, 100, 24)
    }

    fn set_vx(env: &mut Env, x: i32) {
        env.vel[0] = x;
        env.dirty |= DIRTY_VEL | DIRTY_VEL_X;
    }
    fn speed(&self, facing: i8) -> i32 {
        if facing > 0 {
            self.params.walk_speed[1]
        } else {
            self.params.walk_speed[0]
        }
    }
    fn play(&self, env: &mut Env, k: usize) {
        let n = (env.play_count as usize).min(env.plays.len() - 1);
        env.plays[n] = (CLIP_IDLE + k as u32, 0);
        if (env.play_count as usize) < env.plays.len() {
            env.play_count += 1;
        }
        env.anim_left = self.params.clip_ticks[k];
    }
    fn audio(&self, env: &mut Env, on: bool) {
        if self.params.has(HAS_AUDIO) {
            env.sound = (env.sound | SOUND_LOOP) & !SOUND_LOOP_ON | if on { SOUND_LOOP_ON } else { 0 };
        }
    }

    /// `Start`: the facing from the transform's scale, then `BeginWaitingForConditions` (which runs its first check).
    #[inline(never)]
    pub fn start(&mut self, env: &mut Env) {
        if self.current_facing == 0 {
            let product = mul_shr_i32(env.scale_x, self.params.right_scale, 16);
            self.current_facing = if product >= 0 { 1 } else { -1 };
        }
        if self.state == NOT_READY {
            self.turn_cooldown_remaining = -1;
            self.state = WAITING_FOR_CONDITIONS;
            self.did_fulfil_camera_distance_condition = false;
            self.did_fulfil_hero_x_condition = false;
            self.update_waiting_for_conditions(env);
        }
    }

    /// `Update`.
    #[inline(never)]
    pub fn update(&mut self, env: &mut Env) {
        if self.state == WAITING_FOR_CONDITIONS {
            self.turn_cooldown_remaining = self.turn_cooldown_remaining.saturating_sub(env.dt_scaled);
            self.update_waiting_for_conditions(env);
        } else {
            self.tick(env);
        }
    }

    /// `Update` for every state but `WaitingForConditions`.
    #[inline(never)]
    fn tick(&mut self, env: &mut Env) {
        self.turn_cooldown_remaining = self.turn_cooldown_remaining.saturating_sub(env.dt_scaled);
        match self.state {
            STOPPED => self.update_stopping(env),
            WALKING => self.update_walking(env),
            TURNING => self.update_turning(env),
            _ => {}
        }
    }

    /// `StartMoving`: leave a stop or the wait for conditions, then run `Update` at once.
    #[inline(never)]
    pub fn start_moving(&mut self, env: &mut Env) {
        if self.state == STOPPED || self.state == WAITING_FOR_CONDITIONS {
            self.start_inactive = false;
            let facing = if self.current_facing == 0 {
                if self.coin() {
                    1
                } else {
                    -1
                }
            } else {
                self.current_facing
            };
            self.begin_walking_or_turning(env, facing);
        }
        // The state is now neither of the two above, so this is the whole of `Update`.
        self.tick(env);
    }

    /// `Go(facing)`: walk that way (from a stop or a walk), or take back a turn toward it; then `Update`.
    #[inline(never)]
    pub fn go(&mut self, env: &mut Env, facing: i8) {
        self.turn_cooldown_remaining = -1;
        if self.state == STOPPED || self.state == WALKING {
            self.begin_walking_or_turning(env, facing);
        } else if self.state == TURNING && self.current_facing == facing {
            // `CancelTurn`.
            self.begin_walking(env, self.current_facing);
        }
        self.update(env);
    }

    /// `Stop(reason)`.
    #[inline(never)]
    pub fn stop(&mut self, env: &mut Env, reason: u8) {
        self.begin_stopped(env, reason);
    }

    /// `ChangeFacing(facing)`: mid-turn it retargets the turn and leaves the opposite facing current.
    #[inline(never)]
    pub fn change_facing(&mut self, facing: i8) {
        if self.state == TURNING {
            self.turning_facing = facing;
            self.current_facing = -facing;
        } else {
            self.current_facing = facing;
        }
    }

    /// `ClearTurnCooldown`.
    pub fn clear_turn_cooldown(&mut self) {
        self.turn_cooldown_remaining = -1;
    }

    /// A coin for `SetWalkerFacing`'s `randomStartDir` (`Random.Range(0, 2)`): +1 on a nonzero draw.
    pub fn random_facing(&mut self) -> i8 {
        if self.coin() {
            1
        } else {
            -1
        }
    }

    fn update_waiting_for_conditions(&mut self, env: &mut Env) {
        if !self.did_fulfil_camera_distance_condition && env.walker_senses & WS_CAMERA_NEAR != 0 {
            self.did_fulfil_camera_distance_condition = true;
        }
        if self.did_fulfil_camera_distance_condition
            && !self.did_fulfil_hero_x_condition
            && env.hero[0].abs_diff(self.params.wait_hero_x) < ONE as u32
        {
            self.did_fulfil_hero_x_condition = true;
        }
        if self.did_fulfil_camera_distance_condition
            && (!self.params.has(WAIT_FOR_HERO_X) || self.did_fulfil_hero_x_condition)
            && !self.start_inactive
            && !self.params.has(AMBUSH)
        {
            self.begin_stopped(env, BORED);
            self.start_moving(env);
        }
    }

    fn begin_stopped(&mut self, env: &mut Env, reason: u8) {
        self.state = STOPPED;
        self.stop_reason = reason;
        self.audio(env, false);
        if reason != BORED {
            return;
        }
        self.play(env, 0);
        Self::set_vx(env, 0);
        if self.params.has(PAUSES) {
            self.pause_time_remaining = self.range(self.params.pause_time);
        } else {
            self.end_stopping(env);
        }
    }

    fn update_stopping(&mut self, env: &mut Env) {
        if self.stop_reason == BORED {
            self.pause_time_remaining = self.pause_time_remaining.saturating_sub(env.dt_scaled);
            if self.pause_time_remaining <= 0 {
                self.end_stopping(env);
            }
        }
    }

    fn end_stopping(&mut self, env: &mut Env) {
        if self.current_facing == 0 {
            let facing = if self.coin() { -1 } else { 1 };
            self.begin_walking_or_turning(env, facing);
        } else if self.percent() < self.params.turn_after_idle_percentage {
            self.begin_turning(env, -self.current_facing);
        } else {
            self.begin_walking(env, self.current_facing);
        }
    }

    fn begin_walking_or_turning(&mut self, env: &mut Env, facing: i8) {
        if self.current_facing == facing {
            self.begin_walking(env, facing);
        } else {
            self.begin_turning(env, facing);
        }
    }

    fn begin_walking(&mut self, env: &mut Env, facing: i8) {
        self.state = WALKING;
        self.play(env, 1);
        if !self.params.has(PREVENT_SCALE_CHANGE) {
            env.scale_x = facing as i32 * self.params.right_scale;
            env.dirty |= DIRTY_SCALE;
        }
        self.walk_time_remaining = self.range(self.params.pause_wait);
        self.audio(env, true);
        Self::set_vx(env, self.speed(facing));
    }

    fn update_walking(&mut self, env: &mut Env) {
        let facing = self.current_facing;
        if self.turn_cooldown_remaining <= 0 {
            let (wall, floor) = if facing > 0 { (WS_WALL_RIGHT, WS_FLOOR_RIGHT) } else { (WS_WALL_LEFT, WS_FLOOR_LEFT) };
            if env.walker_senses & wall != 0 {
                self.begin_turning(env, -facing);
                return;
            }
            if !self.params.has(PREVENT_TURNING_TO_FACE_HERO)
                && (env.hero[0] > env.pos[0]) != (facing > 0)
                && self.params.has(HAS_LINE_OF_SIGHT)
                && env.can_see_hero
                && self.params.has(HAS_ALERT_RANGE)
                && env.in_alert_range
            {
                self.begin_turning(env, -facing);
                return;
            }
            if !self.params.has(IGNORE_HOLES) && env.walker_senses & floor == 0 {
                self.begin_turning(env, -facing);
                return;
            }
        }
        if self.params.has(PAUSES) {
            self.walk_time_remaining = self.walk_time_remaining.saturating_sub(env.dt_scaled);
            if self.walk_time_remaining <= 0 {
                self.begin_stopped(env, BORED);
                return;
            }
        }
        Self::set_vx(env, self.speed(facing));
    }

    fn begin_turning(&mut self, env: &mut Env, facing: i8) {
        self.state = TURNING;
        self.turning_facing = facing;
        if self.params.has(PREVENT_TURN) {
            self.end_turning(env);
            return;
        }
        self.turn_cooldown_remaining = self.params.turn_pause;
        Self::set_vx(env, 0);
        self.play(env, 2);
        self.turn_event = facing;
    }

    fn update_turning(&mut self, env: &mut Env) {
        Self::set_vx(env, 0);
        // `animator.Playing`: the clip the animator last started has not run out.
        if env.anim_left == 0 {
            self.end_turning(env);
        }
    }

    fn end_turning(&mut self, env: &mut Env) {
        self.current_facing = self.turning_facing;
        self.begin_walking(env, self.current_facing);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The Crossroads Zombie Runner's Walker (level37, host/runner.py `walker_parameters`): speeds -1.5/1.5, pauses
    /// 1.5 to 2.5 s, walks 1.5 to 4 s, turnPause 1 s, rightScale -1, pauses on, LOS, alert range and audio set.
    fn runner() -> WalkerParams {
        WalkerParams {
            walk_speed: [-(ONE + ONE / 2), ONE + ONE / 2],
            pause_time: [90 * ONE, 150 * ONE],
            pause_wait: [90 * ONE, 240 * ONE],
            turn_pause: 60 * ONE,
            wait_hero_x: 0,
            right_scale: -ONE,
            turn_after_idle_percentage: 0,
            flags: PAUSES | HAS_LINE_OF_SIGHT | HAS_ALERT_RANGE | HAS_AUDIO,
            clip_ticks: [0xffff, 0xffff, 10],
        }
    }
    fn env(senses: u8) -> Env {
        let mut e = Env::new();
        e.walker_senses = senses;
        e.scale_x = ONE;
        e
    }
    const OPEN: u8 = WS_FLOOR_LEFT | WS_FLOOR_RIGHT | WS_CAMERA_NEAR;

    #[test]
    fn start_takes_the_facing_from_the_scale_and_waits_for_the_camera() {
        let mut w = Walker::new(runner(), 1);
        let mut e = env(OPEN & !WS_CAMERA_NEAR);
        w.start(&mut e);
        // Scale 1 times rightScale -1 is negative: facing left.
        assert_eq!(w.facing(), -1);
        assert_eq!(w.state(), WAITING_FOR_CONDITIONS);
        assert_eq!(e.play_count, 0);
        let mut mirrored = Walker::new(runner(), 1);
        let mut m = env(0);
        m.scale_x = -ONE;
        mirrored.start(&mut m);
        assert_eq!(mirrored.facing(), 1);
    }

    #[test]
    fn camera_near_stops_then_starts_moving_in_one_update() {
        let mut w = Walker::new(runner(), 7);
        let mut e = env(OPEN);
        w.start(&mut e);
        // BeginStopped(0) plays Idle, stops the audio and zeroes x; StartMoving then walks the way it faces.
        assert_eq!(w.state(), WALKING);
        assert_eq!(&e.plays[..e.play_count as usize], &[(CLIP_IDLE, 0), (CLIP_WALK, 0)]);
        assert_eq!(e.sound & (SOUND_LOOP | SOUND_LOOP_ON), SOUND_LOOP | SOUND_LOOP_ON);
        assert_eq!(e.vel[0], -(ONE + ONE / 2));
        // rightScale -1 facing left: scale x stays 1.
        assert_eq!(e.scale_x, ONE);
    }

    #[test]
    fn start_inactive_and_ambush_never_leave_the_wait() {
        for flag in [START_INACTIVE, AMBUSH] {
            let mut p = runner();
            p.flags |= flag;
            let mut w = Walker::new(p, 3);
            let mut e = env(OPEN);
            w.start(&mut e);
            for _ in 0..100 {
                w.update(&mut e);
            }
            assert_eq!(w.state(), WAITING_FOR_CONDITIONS);
            // StartWalker's StartMoving releases it.
            w.start_moving(&mut e);
            assert_eq!(w.state(), WALKING);
        }
    }

    #[test]
    fn a_wall_turns_it_and_the_turn_clip_ends_the_turn() {
        let mut w = Walker::new(runner(), 9);
        let mut e = env(OPEN);
        w.start(&mut e);
        e = env(OPEN | WS_WALL_LEFT);
        w.update(&mut e);
        assert_eq!(w.state(), TURNING);
        assert_eq!(w.take_turn_event(), 1);
        assert_eq!(w.take_turn_event(), 0);
        assert_eq!(e.vel[0], 0);
        assert_eq!(e.anim_left, 10);
        assert_eq!(w.turn_cooldown(), 60 * ONE);
        // Still playing: still turning, x held at 0.
        e.anim_left = 3;
        w.update(&mut e);
        assert_eq!(w.state(), TURNING);
        e.anim_left = 0;
        e.play_count = 0;
        w.update(&mut e);
        assert_eq!(w.state(), WALKING);
        assert_eq!(w.facing(), 1);
        assert_eq!(e.vel[0], ONE + ONE / 2);
        // Facing right with rightScale -1: scale x -1.
        assert_eq!(e.scale_x, -ONE);
        assert_eq!(&e.plays[..1], &[(CLIP_WALK, 0)]);
    }

    #[test]
    fn the_turn_cooldown_blocks_the_next_wall_for_turn_pause() {
        let mut w = Walker::new(runner(), 9);
        let mut e = env(OPEN);
        w.start(&mut e);
        e.walker_senses |= WS_WALL_LEFT;
        w.update(&mut e);
        e.anim_left = 0;
        w.update(&mut e);
        assert_eq!(w.state(), WALKING);
        // One tick of the cooldown went in the update that ended the turn; a wall ahead now is ignored until it runs out.
        e.walker_senses = OPEN | WS_WALL_RIGHT;
        for _ in 0..58 {
            w.update(&mut e);
            assert_eq!(w.state(), WALKING);
        }
        w.update(&mut e);
        assert_eq!(w.state(), TURNING);
    }

    #[test]
    fn a_hole_ahead_turns_unless_holes_are_ignored() {
        let mut w = Walker::new(runner(), 2);
        let mut e = env(OPEN);
        w.start(&mut e);
        e.walker_senses = OPEN & !WS_FLOOR_LEFT;
        w.update(&mut e);
        assert_eq!(w.state(), TURNING);
        let mut p = runner();
        p.flags |= IGNORE_HOLES;
        let mut w = Walker::new(p, 2);
        let mut e = env(OPEN);
        w.start(&mut e);
        e.walker_senses = OPEN & !WS_FLOOR_LEFT;
        w.update(&mut e);
        assert_eq!(w.state(), WALKING);
    }

    #[test]
    fn it_turns_to_a_seen_hero_behind_it_only_with_both_senses() {
        let mut w = Walker::new(runner(), 4);
        let mut e = env(OPEN);
        w.start(&mut e);
        e.hero[0] = 5 * ONE;
        e.can_see_hero = true;
        w.update(&mut e);
        assert_eq!(w.state(), WALKING, "seen but out of the alert range");
        e.in_alert_range = true;
        w.update(&mut e);
        assert_eq!(w.state(), TURNING);
        let mut p = runner();
        p.flags |= PREVENT_TURNING_TO_FACE_HERO;
        let mut w = Walker::new(p, 4);
        let mut e = env(OPEN);
        w.start(&mut e);
        e.hero[0] = 5 * ONE;
        e.can_see_hero = true;
        e.in_alert_range = true;
        w.update(&mut e);
        assert_eq!(w.state(), WALKING);
    }

    #[test]
    fn walking_runs_out_into_a_bored_pause_and_back() {
        let mut w = Walker::new(runner(), 11);
        let mut e = env(OPEN);
        w.start(&mut e);
        let mut ticks = 0;
        while w.state() == WALKING {
            w.update(&mut e);
            ticks += 1;
            assert!(ticks <= 241);
        }
        // pauseWaitMin..Max is 1.5 to 4 s, drawn after the walk started (that update counted down once).
        assert!((89..=240).contains(&ticks), "{ticks}");
        assert_eq!(w.state(), STOPPED);
        assert_eq!(e.vel[0], 0);
        assert_eq!(e.sound & SOUND_LOOP_ON, 0);
        let mut paused = 0;
        while w.state() == STOPPED {
            w.update(&mut e);
            paused += 1;
            assert!(paused <= 151);
        }
        assert!((90..=150).contains(&paused), "{paused}");
        // turnAfterIdlePercentage 0: it walks on the way it faced.
        assert_eq!(w.state(), WALKING);
        assert_eq!(w.facing(), -1);
    }

    #[test]
    fn a_controlled_stop_keeps_the_clip_and_the_velocity_and_waits_for_start() {
        let mut w = Walker::new(runner(), 5);
        let mut e = env(OPEN);
        w.start(&mut e);
        e.play_count = 0;
        e.vel[0] = 123;
        w.stop(&mut e, CONTROLLED);
        assert_eq!(w.state(), STOPPED);
        assert_eq!(e.play_count, 0);
        assert_eq!(e.vel[0], 123);
        for _ in 0..500 {
            w.update(&mut e);
        }
        assert_eq!(w.state(), STOPPED);
        // SetWalkerFacing right while stopped makes right current, so StartWalker's StartMoving walks right at once (no turn).
        w.change_facing(1);
        w.start_moving(&mut e);
        assert_eq!(w.state(), WALKING);
        assert_eq!(e.vel[0], ONE + ONE / 2);
    }

    #[test]
    fn change_facing_mid_turn_retargets_the_turn() {
        let mut w = Walker::new(runner(), 6);
        let mut e = env(OPEN | WS_WALL_LEFT);
        w.start(&mut e);
        w.update(&mut e);
        assert_eq!(w.state(), TURNING);
        w.change_facing(-1);
        assert_eq!(w.facing(), 1);
        e.anim_left = 0;
        e.walker_senses = OPEN;
        w.update(&mut e);
        assert_eq!(w.facing(), -1);
    }

    #[test]
    fn go_cancels_a_turn_toward_its_own_facing() {
        let mut w = Walker::new(runner(), 6);
        let mut e = env(OPEN | WS_WALL_LEFT);
        w.start(&mut e);
        w.update(&mut e);
        assert_eq!(w.state(), TURNING);
        e.walker_senses = OPEN;
        w.go(&mut e, -1);
        assert_eq!(w.state(), WALKING);
        assert_eq!(w.facing(), -1);
        assert_eq!(e.vel[0], -(ONE + ONE / 2));
    }

    #[test]
    fn prevent_turn_flips_at_once() {
        let mut p = runner();
        p.flags |= PREVENT_TURN;
        let mut w = Walker::new(p, 1);
        let mut e = env(OPEN | WS_WALL_LEFT);
        w.start(&mut e);
        w.update(&mut e);
        assert_eq!(w.state(), WALKING);
        assert_eq!(w.facing(), 1);
        assert_eq!(w.take_turn_event(), 0);
    }
}
