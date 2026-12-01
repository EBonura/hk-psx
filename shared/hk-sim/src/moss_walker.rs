//! Source-derived Moss Walker (Mosscreep) `Moss Walker` FSM: buried in a tuft
//! until the Knight comes in sight, shakes and appears, walks at 3 units/s
//! turning at ledges (and, walking left, at walls), and buries itself again
//! once the Knight has been seen and left. Evidence: hk-enemies
//! scratch/research/moss_walker.md (FSM dump of level128/134/136/139/147,
//! Assembly-CSharp and PlayMaker IL).
//!
//! `Check Type` picks one of three surfaces from the transform (`Surface`):
//! the floor walker has gravity 1 and recoils; the wall and roof walkers have
//! gravity 0, `Recoil` frozen at speed 0, and walk along their own axis (the
//! wall one along world y). Their child rays are the floor walker's under the
//! placement's transform: `RayCast2dV2` (Assembly-CSharp IL, `DoRaycast`)
//! takes the child's world position as the origin and `TransformDirection`
//! of the local direction, which turns with the rotation and ignores scale.
//! On every wall and roof placement that points `Edge Range` and `Ground
//! Range` away from the surface the walker clings to, so it never turns: it
//! loops `Walking` -> `Turn Check` -> `Cancel Frame` once a frame and slides
//! on at its velocity until terrain stops it.
//!
//! The caller owns the body against terrain, the three child point rays
//! (`climber_ray_hit` geometry: origin mirrors with the scale, direction turns
//! with the rotation only), the `Wake Range` circle and its terrain line,
//! hits, corpse and draws. Rays are cast only when `needs` asks, as the source
//! casts them (on Walking's enter and every third Update after it; Ground
//! Range on a Turn Check, which follows a turning cast in the same frame).
use crate::ONE;

pub const HEALTH: i16 = 10;
pub const WALK_SPEED: i32 = 3 * ONE;
/// `Wake Range`: CircleCollider2D r 8.27 on the actor origin (Q16).
pub const WAKE_RADIUS: i32 = 541983;
/// `Wake Pause` WaitRandom 0..1 s.
pub const WAKE_PAUSE_TICKS: u16 = 60;
/// `Shake` Wait 1.2 s.
pub const SHAKE_TICKS: u16 = 72;
/// `Appear`: five frames at 10 fps, to completion.
pub const APPEAR_TICKS: u16 = 30;
/// `Walk Start` Wait 0.1 s.
pub const WALK_START_TICKS: u16 = 6;
/// `Turn`: three frames at 12 fps, to completion.
pub const TURN_TICKS: u16 = 15;
/// `Bury`: five frames at 12 fps, to completion.
pub const BURY_TICKS: u16 = 25;
/// `Wake` sets Hide Timer to Random 3..5 s; `Check Hide` resets it to 1 s.
pub const HIDE_TICKS: [u16; 2] = [180, 300];
pub const HIDE_RECHECK_TICKS: u16 = 60;
/// RayCast2dV2 repeatInterval 3.
pub const RAY_INTERVAL: u8 = 3;
/// Child ray origins (local, facing-left frame) and lengths: `Edge Range`
/// down 1.0, `Wall Range` along local -x 0.5, `Ground Range` down 1.0.
pub const EDGE_ORIGIN: [i32; 2] = [-59638, -42598];
pub const WALL_ORIGIN: [i32; 2] = [-26214, -24904];
pub const GROUND_ORIGIN: [i32; 2] = [0, -20316];
pub const EDGE_LENGTH: i32 = ONE;
pub const WALL_LENGTH: i32 = ONE / 2;
pub const GROUND_LENGTH: i32 = ONE;

/// `Check Type`: the surface the walker was placed on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Surface {
    /// `Floor`: velocity (+-3, 0), gravity 1, recoil 15.
    Floor,
    /// `Roof`: velocity (+-3, 0), gravity 0, recoil frozen.
    Roof,
    /// `Wall`: velocity (0, +-3), gravity 0, recoil frozen.
    Wall,
}
impl Surface {
    /// `Check Type`'s three `FloatCompare`s in their authored order, on the
    /// world `eulerAngles.z` (as quarter turns; the cook refuses an angle more
    /// than the compare's 1 degree tolerance off one) and the world y scale:
    /// 90 is WALL before the scale is read, a y scale of -1 is ROOF, and
    /// anything else (0, or FINISHED) is FLOOR.
    pub const fn check_type(quarter: u8, flip_y: bool) -> Self {
        if quarter == 1 {
            Self::Wall
        } else if flip_y {
            Self::Roof
        } else {
            Self::Floor
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Rest,
    WakePause,
    Shake,
    Appear,
    WalkStart,
    Walking,
    TurnCheck,
    CancelFrame,
    Turn,
    Bury,
    Dead,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Clip {
    Walk,
    Turn,
    Rest,
    Shake,
    Appear,
    Bury,
}
impl Clip {
    pub const COUNT: usize = 6;
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sound {
    /// `moss_flyer_walker_emerge` plus one of `ceiling_dropper_look_2/4/5`.
    Emerge,
    /// The footstep loop starts (`Walk Start`) or stops (`Hide`).
    LoopOn,
    LoopOff,
}
/// Which senses the next tick reads; the caller computes only these.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Needs {
    pub wake_range: bool,
    pub walk_rays: bool,
    pub ground_ray: bool,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Senses {
    /// Hero overlapping the 8.27 circle and an unobstructed line to it.
    pub wake_range: bool,
    /// `Edge Range` and `Wall Range` hits, when `walk_rays` was asked.
    pub edge: bool,
    pub wall: bool,
    pub ground: bool,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Step {
    pub play: Option<Clip>,
    pub sound: Option<Sound>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MossWalker {
    phase: Phase,
    timer: u16,
    hide_timer: u16,
    ray_clock: u8,
    edge: bool,
    wall: bool,
    encountered: bool,
    /// +1 right (source scale.x -1), -1 left: Check Dir reads the scale.
    /// On a wall, +1 is `UP RIGHT`'s up and -1 `LEFT DOWN`'s down.
    facing: i8,
    /// Speed along the surface's axis (x on a floor or roof, y on a wall).
    vx: i32,
    surface: Surface,
    clip: Clip,
    rng: u32,
}
impl MossWalker {
    /// `roams` is the `Roams` bool: it skips the burial and walks from the
    /// first frame, with a Hide Timer of zero.
    pub fn new(facing: i8, roams: bool, seed: u32, surface: Surface) -> Self {
        let mut m = Self {
            phase: Phase::Rest,
            timer: 0,
            hide_timer: 0,
            ray_clock: 0,
            edge: true,
            wall: false,
            encountered: false,
            facing,
            vx: 0,
            clip: Clip::Rest,
            rng: seed,
            surface,
        };
        if roams {
            let mut step = Step::default();
            m.activate(&mut step);
        }
        m
    }
    pub fn phase(&self) -> Phase {
        self.phase
    }
    pub fn facing(&self) -> i32 {
        self.facing as i32
    }
    pub fn clip(&self) -> Clip {
        self.clip
    }
    pub fn surface(&self) -> Surface {
        self.surface
    }
    /// The body's velocity the source last set (SetVelocity2d of `Current
    /// Velocity`, `UR Velocity` or `LD Velocity` as `Check Dir` chose), which
    /// the caller's frictionless body keeps until terrain stops it.
    pub fn velocity(&self) -> [i32; 2] {
        if self.surface == Surface::Wall {
            [0, self.vx]
        } else {
            [self.vx, 0]
        }
    }
    /// `SetGravity2dScale`: 1 on the floor, 0 on a wall or roof.
    pub fn gravity(&self) -> bool {
        self.surface == Surface::Floor
    }
    /// `SetRecoilFreeze`: false on the floor (recoil speed 15); a wall or
    /// roof walker freezes instead, which is `stopped`.
    pub fn recoils(&self) -> bool {
        self.surface == Surface::Floor
    }
    /// A blocking contact zeroed the body's velocity along its axis (Box2D, no
    /// friction), or `Recoil::Freeze` did: it zeroes the velocity every fixed
    /// step for the recoil duration and `CancelRecoil` restores nothing, so
    /// the walker stays still until a state sets the velocity again.
    pub fn stopped(&mut self) {
        self.vx = 0;
    }
    /// Buried: invincible with no hit effect, no contact damage, and an
    /// active NonBouncer (a down-slash does not pogo off the tuft).
    pub fn hidden(&self) -> bool {
        matches!(
            self.phase,
            Phase::Rest | Phase::WakePause | Phase::Shake | Phase::Appear | Phase::Bury
        )
    }
    pub fn dead(&self) -> bool {
        self.phase == Phase::Dead
    }
    pub fn die(&mut self) {
        self.phase = Phase::Dead;
        self.vx = 0;
    }
    pub fn needs(&self) -> Needs {
        let hide_due = matches!(self.phase, Phase::WalkStart | Phase::Walking | Phase::CancelFrame)
            && self.hide_timer <= 1;
        // `Walking`'s enter casts both rays: after `Cancel Frame`, at the end
        // of `Walk Start`'s wait, and after a hide check restarts the walk.
        let entering = self.phase == Phase::CancelFrame
            || (self.phase == Phase::WalkStart && self.timer == 1)
            || hide_due;
        let walk_rays = entering
            || (self.phase == Phase::Walking
                && (self.ray_clock.wrapping_add(1)).is_multiple_of(RAY_INTERVAL));
        Needs {
            wake_range: matches!(self.phase, Phase::Rest) || hide_due,
            walk_rays,
            // A cast that turns it reaches `Turn Check` in the same frame.
            ground_ray: walk_rays,
        }
    }
    fn random(&mut self) -> u32 {
        self.rng = psx_fx::NrLcg::step(self.rng);
        self.rng >> 8
    }
    fn play(&mut self, clip: Clip, step: &mut Step) {
        self.clip = clip;
        step.play = Some(clip);
    }
    /// `Activate` -> `Check Dir` -> `Up Right`/`Left Down` -> `Walk Start`.
    fn activate(&mut self, step: &mut Step) {
        self.walk_start(step);
    }
    fn walk_start(&mut self, step: &mut Step) {
        self.phase = Phase::WalkStart;
        self.timer = WALK_START_TICKS;
        self.vx = self.facing as i32 * WALK_SPEED;
        step.sound = Some(Sound::LoopOn);
        self.play(Clip::Walk, step);
    }
    /// `Walking`'s enter, in the frame that reaches it: Wall false, Edge
    /// true, both casts (their results are this frame's senses), then the two
    /// `BoolTest`s, which can send TURN at once.
    fn enter_walking(&mut self, senses: Senses, step: &mut Step) {
        self.phase = Phase::Walking;
        self.ray_clock = 0;
        self.edge = senses.edge;
        self.wall = senses.wall;
        self.turn_test(senses, step);
    }
    /// `Walking`'s `BoolTest`s: TURN -> `Turn Check`, whose `Ground Range`
    /// cast decides in the same frame between `Turn` and `Cancel Frame` (a
    /// `NextFrameEvent`, the only frame boundary in the loop).
    fn turn_test(&mut self, senses: Senses, step: &mut Step) {
        if self.edge && !self.wall {
            return;
        }
        if senses.ground {
            self.phase = Phase::Turn;
            self.timer = TURN_TICKS;
            self.vx = 0;
            self.play(Clip::Turn, step);
        } else {
            self.phase = Phase::CancelFrame;
        }
    }
    /// `Set Encountered` -> `Check Hide`: bury when the Knight has been met
    /// and is gone, else restart the velocity and walk on for a second.
    fn check_hide(&mut self, senses: Senses, step: &mut Step) {
        let wake = senses.wake_range;
        if !self.encountered && wake {
            self.encountered = true;
        }
        self.hide_timer = HIDE_RECHECK_TICKS;
        if !self.encountered || wake {
            // `Restart Velocity` -> `Walking`, in the same frame.
            self.vx = self.facing as i32 * WALK_SPEED;
            self.enter_walking(senses, step);
        } else {
            self.phase = Phase::Bury;
            self.timer = BURY_TICKS;
            self.vx = 0;
            step.sound = Some(Sound::LoopOff);
            self.play(Clip::Bury, step);
        }
    }
    /// One nominal 60 Hz frame.
    pub fn tick(&mut self, senses: Senses) -> Step {
        let mut step = Step::default();
        match self.phase {
            Phase::Dead => {}
            Phase::Rest => {
                self.encountered = true;
                if senses.wake_range {
                    self.phase = Phase::WakePause;
                    self.timer =
                        psx_math::WideU::mul(self.random(), WAKE_PAUSE_TICKS as u32 + 1).shr_u32(24) as u16;
                    if self.timer == 0 {
                        self.shake(&mut step);
                    }
                }
            }
            Phase::WakePause => {
                self.timer -= 1;
                if self.timer == 0 {
                    self.shake(&mut step);
                }
            }
            Phase::Shake => {
                self.timer -= 1;
                if self.timer == 0 {
                    self.phase = Phase::Appear;
                    self.timer = APPEAR_TICKS;
                    self.play(Clip::Appear, &mut step);
                    let span = (HIDE_TICKS[1] - HIDE_TICKS[0]) as u32 + 1;
                    self.hide_timer = HIDE_TICKS[0] + psx_math::WideU::mul(self.random(), span).shr_u32(24) as u16;
                }
            }
            Phase::Appear => {
                self.timer -= 1;
                if self.timer == 0 {
                    self.activate(&mut step);
                }
            }
            Phase::WalkStart | Phase::Walking => {
                self.hide_timer = self.hide_timer.saturating_sub(1);
                if self.hide_timer == 0 {
                    self.check_hide(senses, &mut step);
                    return step;
                }
                if self.phase == Phase::WalkStart {
                    self.timer -= 1;
                    if self.timer == 0 {
                        self.enter_walking(senses, &mut step);
                    }
                    return step;
                }
                // `RayCast2dV2`'s repeat: a cast every third Update after the
                // enter's.
                self.ray_clock = self.ray_clock.wrapping_add(1);
                if self.ray_clock.is_multiple_of(RAY_INTERVAL) {
                    self.edge = senses.edge;
                    self.wall = senses.wall;
                }
                self.turn_test(senses, &mut step);
            }
            // Reached only through `turn_test`, which settles it in the frame
            // it is entered; kept as a state for callers that read the phase.
            Phase::TurnCheck => {}
            // `Cancel Frame`'s `NextFrameEvent`: Walking's enter this frame,
            // which counts the Hide Timer as `Walking`'s update would.
            Phase::CancelFrame => {
                self.hide_timer = self.hide_timer.saturating_sub(1);
                if self.hide_timer == 0 {
                    self.phase = Phase::Walking;
                    self.check_hide(senses, &mut step);
                    return step;
                }
                self.enter_walking(senses, &mut step);
            }
            Phase::Turn => {
                self.timer -= 1;
                if self.timer == 0 {
                    // `Flip` -> `Check Dir` -> `Walk Start`.
                    self.facing = -self.facing;
                    self.walk_start(&mut step);
                }
            }
            Phase::Bury => {
                self.timer -= 1;
                if self.timer == 0 {
                    // `Rest` keeps the last Bury frame showing.
                    self.phase = Phase::Rest;
                }
            }
        }
        step
    }
    fn shake(&mut self, step: &mut Step) {
        self.phase = Phase::Shake;
        self.timer = SHAKE_TICKS;
        step.sound = Some(Sound::Emerge);
        self.play(Clip::Shake, step);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn walk_to(m: &mut MossWalker, phase: Phase, senses: Senses, limit: u32) -> u32 {
        for t in 0..limit {
            if m.phase() == phase {
                return t;
            }
            m.tick(senses);
        }
        panic!("never reached {phase:?}: {:?}", m.phase());
    }
    const SEEN: Senses = Senses {
        wake_range: true,
        edge: true,
        wall: false,
        ground: true,
    };
    #[test]
    fn buried_until_seen_then_shakes_appears_and_walks_left() {
        let mut m = MossWalker::new(-1, false, 9, Surface::Floor);
        for _ in 0..100 {
            m.tick(Senses {
                wake_range: false,
                ..SEEN
            });
            assert_eq!(m.phase(), Phase::Rest);
            assert!(m.hidden());
        }
        m.tick(SEEN);
        let t = walk_to(&mut m, Phase::Shake, SEEN, WAKE_PAUSE_TICKS as u32 + 2);
        assert!(t <= WAKE_PAUSE_TICKS as u32 + 1);
        assert_eq!(
            walk_to(&mut m, Phase::Appear, SEEN, 100),
            SHAKE_TICKS as u32
        );
        assert_eq!(
            walk_to(&mut m, Phase::WalkStart, SEEN, 100),
            APPEAR_TICKS as u32
        );
        assert!(!m.hidden());
        assert_eq!(
            m.velocity(),
            [-WALK_SPEED, 0],
            "authored scale 1 faces left and walks left"
        );
        assert_eq!(m.clip(), Clip::Walk);
    }
    #[test]
    fn a_lost_ledge_turns_it_only_when_its_feet_still_touch_ground() {
        let mut m = MossWalker::new(-1, true, 1, Surface::Floor);
        // `Walk Start`'s wait ends in `Walking`'s enter, whose casts are read
        // in that frame.
        assert_eq!(m.phase(), Phase::WalkStart);
        while m.phase() == Phase::WalkStart {
            let entering = m.needs().walk_rays;
            m.tick(SEEN);
            assert!(m.phase() == Phase::WalkStart || entering, "the enter frame casts");
        }
        assert_eq!(m.phase(), Phase::Walking);
        // The next casts are three Updates later; the two between read nothing.
        assert!(!m.needs().walk_rays);
        m.tick(SEEN);
        assert!(!m.needs().walk_rays);
        m.tick(SEEN);
        assert!(m.needs().walk_rays && m.needs().ground_ray);
        let ledge = Senses {
            edge: false,
            ..SEEN
        };
        // No ground under its feet either: `Turn Check` cancels in the same
        // frame, and `Cancel Frame` waits for the next one.
        m.tick(Senses {
            ground: false,
            ..ledge
        });
        assert_eq!(m.phase(), Phase::CancelFrame);
        assert!(m.needs().walk_rays, "Walking's enter after Cancel Frame casts");
        // Walking's enter sees the ledge again, and this time the ground: Turn.
        let step = m.tick(ledge);
        assert_eq!(
            (m.phase(), step.play, m.vx),
            (Phase::Turn, Some(Clip::Turn), 0)
        );
        assert_eq!(
            walk_to(&mut m, Phase::WalkStart, SEEN, 40),
            TURN_TICKS as u32
        );
        assert_eq!((m.facing(), m.velocity()), (1, [WALK_SPEED, 0]));
    }
    #[test]
    fn met_and_left_it_buries_after_its_hide_timer() {
        let mut m = MossWalker::new(-1, false, 4, Surface::Floor);
        m.tick(SEEN);
        walk_to(&mut m, Phase::WalkStart, SEEN, 300);
        let gone = Senses {
            wake_range: false,
            ..SEEN
        };
        let t = walk_to(&mut m, Phase::Bury, gone, 400);
        assert!(
            (HIDE_TICKS[0] as u32 - 1..=HIDE_TICKS[1] as u32).contains(&t),
            "{t}"
        );
        assert!(m.hidden());
        assert_eq!(walk_to(&mut m, Phase::Rest, gone, 40), BURY_TICKS as u32);
    }
    #[test]
    fn a_roamer_walks_until_it_has_met_the_hero_and_lost_it() {
        let mut m = MossWalker::new(1, true, 2, Surface::Floor);
        assert_eq!((m.phase(), m.velocity()), (Phase::WalkStart, [WALK_SPEED, 0]));
        let gone = Senses {
            wake_range: false,
            ..SEEN
        };
        for _ in 0..600 {
            m.tick(gone);
            assert!(!m.hidden(), "never met: it keeps walking");
        }
        // Seen at a one-second check: `Set Encountered`.
        for _ in 0..HIDE_RECHECK_TICKS + 1 {
            m.tick(SEEN);
            assert!(!m.hidden());
        }
        let t = walk_to(&mut m, Phase::Bury, gone, 200);
        assert!(t <= HIDE_RECHECK_TICKS as u32 + 1, "{t}");
    }

    /// `Check Type` on the placements read from the install: Fungus1_01
    /// `Moss Walker (1)` (90, y scale -1) and Fungus1_13 `Moss Walker` (90,
    /// y scale 1) are WALL, Fungus1_11 `Moss Walker` (0, y scale -1) ROOF,
    /// Fungus1_21 `Moss Walker (1)` (0, x scale -1) a mirrored FLOOR.
    #[test]
    fn check_type_reads_the_angle_before_the_y_scale() {
        assert_eq!(Surface::check_type(1, true), Surface::Wall);
        assert_eq!(Surface::check_type(1, false), Surface::Wall);
        assert_eq!(Surface::check_type(0, true), Surface::Roof);
        assert_eq!(Surface::check_type(0, false), Surface::Floor);
    }
    /// A wall walker (x scale 1: `LEFT DOWN`) walks down the wall without
    /// gravity or recoil. Its rays point off the wall, so every `Walking` enter
    /// turns to `Turn Check`, misses the ground and cancels: it never turns,
    /// and the Hide Timer still runs a second a second.
    #[test]
    fn a_wall_walker_slides_down_never_turns_and_hides_on_time() {
        let mut m = MossWalker::new(-1, false, 4, Surface::Wall);
        assert!(!m.gravity() && !m.recoils());
        let off_the_wall = Senses {
            wake_range: true,
            edge: false,
            wall: false,
            ground: false,
        };
        m.tick(off_the_wall);
        walk_to(&mut m, Phase::WalkStart, off_the_wall, 300);
        assert_eq!(m.velocity(), [0, -WALK_SPEED]);
        let gone = Senses {
            wake_range: false,
            ..off_the_wall
        };
        let mut ticks = 0;
        while m.phase() != Phase::Bury {
            assert_ne!(m.phase(), Phase::Turn, "a wall walker never turns");
            assert!(ticks < 400, "never buried");
            m.tick(gone);
            ticks += 1;
        }
        assert!(
            (HIDE_TICKS[0] as u32 - 1..=HIDE_TICKS[1] as u32).contains(&ticks),
            "{ticks}"
        );
    }
    /// `Recoil::Freeze` zeroes the velocity and nothing restores it until a
    /// state sets it again (`Restart Velocity` at the next hide check).
    #[test]
    fn a_frozen_wall_walker_stays_still_until_its_hide_check() {
        let mut m = MossWalker::new(1, true, 3, Surface::Wall);
        let seen = Senses {
            wake_range: true,
            edge: false,
            wall: false,
            ground: false,
        };
        // A roamer's Hide Timer starts at zero: the first frame's check meets
        // the Knight and sets the one-second recheck.
        m.tick(seen);
        assert_eq!(m.velocity(), [0, WALK_SPEED]);
        m.stopped();
        let mut t = 0;
        while m.velocity() == [0, 0] {
            m.tick(seen);
            t += 1;
            assert!(t <= HIDE_RECHECK_TICKS as u32, "restarted at the hide check");
        }
        assert!(t + 1 >= HIDE_RECHECK_TICKS as u32, "{t}");
        assert_eq!(m.velocity(), [0, WALK_SPEED]);
    }
}
