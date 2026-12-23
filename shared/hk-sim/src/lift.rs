//! `Lift Control`, the original's lift: a platform that waits at one of two floors and carries the Knight to the
//! other. host/lift.py reads every placement of the FSM and asserts the shape this follows; the numbers here are the
//! placement's own (`Spec`). The same FSM drives Room_Town_Stag_Station's `Stag Lift`, Crossroads_45's `Mines Lift`
//! and Dirtmouth's `Mines Exit Lift` (which a `Check Active` state keeps shut until `mineLiftOpened`).
//!
//! * `Pause` waits for the hero to be placed (`WaitForHeroInPosition`), then `Init` compares his y with a split
//!   (`FloatCompare`, a literal or `Hero Mid Y`): below, `Start Down` puts the lift at `Bot Start Y` and rests in
//!   `Down`; above, `Start Up` puts it at `Top Start Y` and rests in `Up`.
//! * `Up` and `Down` answer the Knight's `Collision2dEvent` (a new contact with the lift's collider, tag Player) and,
//!   every frame, the Knight on the other floor (`Up`: his y below the call split; `Down`: above it), each with
//!   TOUCHED, into `Bob` (a one-shot sound, the sprites' bob tween, `Wait` 0.5 s).
//! * `Up or Down?` turns `HeroPlatformStick` on (whatever touches the collider now moves with it) and goes the
//!   other way: `Move Up` / `Move Down` translate the lift by `Speed` per second until its y passes the end, which
//!   `Reached Top` / `Reached Bot` snap to, turning the stick off and settling (`Wait` 0.4 s) back into `Up` / `Down`.
//! * A `Head Checker` child (a thin trigger at the lift's base) sends SEND COLLIDE on a new overlap, which `Move
//!   Down` answers by turning into `Move Up`: a lift coming down on the Knight's head goes back up.
//!
//! A contact is a new one only when it starts (PlayMaker's OnCollisionEnter2D): a Knight still standing on the lift
//! when it settles does not send it off again, and one that touched it while it moved is not remembered. Every
//! number is Q16 world units or a 60 Hz tick count, as the FSM runs once per frame.

/// One placement, as host/lift.py cooks it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spec {
    /// The scene it is placed in.
    pub scene: u16,
    /// `Bot Start Y` and `Top Start Y`: the lift transform's y at each floor.
    pub bottom: i32,
    pub top: i32,
    /// `Init`'s split: the Knight below it on arrival finds the lift down.
    pub start_split: i32,
    /// `Up`'s and `Down`'s split: the Knight below it calls a lift that is up, above it one that is down.
    pub call_split: i32,
    /// `Speed` per tick.
    pub step: i32,
    /// `Bob`'s and `Reached Top`/`Reached Bot`'s `Wait`.
    pub bob_ticks: u16,
    pub settle_ticks: u16,
    /// The collider box (x0, y0, x1, y1): x in the world, y relative to the lift transform.
    pub collider: [i32; 4],
    /// The `Head Checker` trigger box the same way, or None when the lift has none (`Move Down` then never turns).
    pub head: Option<[i32; 4]>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// Resting at the top floor (`Up`).
    Up,
    /// Resting at the bottom floor (`Down`).
    Down,
    /// `Bob`, this many ticks left; then `Up or Down?` goes the other way from where it rests.
    Bob { left: u16, from_top: bool },
    MovingUp,
    MovingDown,
    /// `Reached Top` / `Reached Bot`, this many ticks left.
    Settle { left: u16, at_top: bool },
}

/// What the Knight is doing against the lift this tick.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Contact {
    /// The hero transform's y (the FSM's `Hero Y`).
    pub hero_y: i32,
    /// His body touches the lift's collider (standing on it, or against a side).
    pub touching: bool,
    /// His body overlaps the `Head Checker` trigger.
    pub head: bool,
}

/// What one tick did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Event {
    /// The lift moved this far (Q16, up positive).
    pub dy: i32,
    /// `HeroPlatformStick` is on and the Knight is touching: he moves with the lift by `dy`.
    pub carries: bool,
    /// TOUCHED: `Bob`'s one-shot sound.
    pub bobbed: bool,
    /// `Move Up` / `Move Down` began: the lift's loop starts (`AudioPlay`).
    pub started: bool,
    /// `Reached Top` / `Reached Bot`: the loop stops and the one-shot plays again.
    pub reached: bool,
}
/// Lifts one scene holds (game/src/lift.rs slots).
pub const MAX_PER_SCENE: usize = 2;
/// Edges each lift hands the Knight's solver: its box's four sides.
pub const EDGES_PER_LIFT: usize = 4;
/// The moving edges the Knight's step may meet after the room's (world.rs `KNIGHT_EXTRA_EDGES`).
pub const KNIGHT_EDGES: usize = MAX_PER_SCENE * EDGES_PER_LIFT;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lift {
    pub y: i32,
    pub phase: Phase,
    /// Two enabled Rotate FSMs on each Stag cog. Each adds one full turn
    /// per second in the direction of motion, with cog2 driven in reverse.
    pub cog_step: u8,
    touching: bool,
    head: bool,
}

impl Lift {
    /// `Pause` and `Init` for a Knight placed at `hero_y`. `Init`'s FloatCompare sends nothing on an exact tie,
    /// which would leave the source lift in `Init`; a tie rests it down here.
    pub fn enter(spec: &Spec, hero_y: i32) -> Self {
        let up = hero_y > spec.start_split;
        Self {
            y: if up { spec.top } else { spec.bottom },
            phase: if up { Phase::Up } else { Phase::Down },
            cog_step: 0,
            touching: false,
            head: false,
        }
    }
    /// The collider box in the world at the lift's current y.
    pub fn collider(&self, spec: &Spec) -> [i32; 4] {
        let c = spec.collider;
        [c[0], self.y + c[1], c[2], self.y + c[3]]
    }
    /// Level 9:1252 and level 73:3060 tween the sprites folder, leaving
    /// the platform collider and the carried Knight at the real height.
    #[inline(always)]
    pub fn sprite_y(&self, spec: &Spec) -> i32 {
        // Pairs of nine-tick iTweenMoveBy actions. Going down starts
        // with easeOutSine; reaching the top starts with easeInSine.
        // The second action retraces the samples in reverse.
        const DOWN: [i16; 10] = [0, -683, -1345, -1966, -2528, -3012, -3405, -3695, -3872, -3932];
        const UP: [i16; 10] = [0, 60, 237, 527, 920, 1405, 1966, 2587, 3249, 3932];
        let (elapsed, curve) = match self.phase {
            Phase::Bob { left, .. } => (spec.bob_ticks - left, &DOWN),
            Phase::Settle { left, at_top } => (spec.settle_ticks - left, if at_top { &UP } else { &DOWN }),
            _ => return self.y,
        };
        let index = elapsed.min(18u16.saturating_sub(elapsed));
        self.y + i32::from(curve[index as usize])
    }
    /// The `Head Checker` box in the world, if the lift has one.
    pub fn head(&self, spec: &Spec) -> Option<[i32; 4]> {
        spec.head.map(|h| [h[0], self.y + h[1], h[2], self.y + h[3]])
    }
    /// The collider as terrain edges for the Knight's solver: top, bottom, left and right sides.
    pub fn edges(&self, spec: &Spec) -> [[i32; 4]; 4] {
        let [x0, y0, x1, y1] = self.collider(spec);
        [[x0, y1, x1, y1], [x0, y0, x1, y0], [x0, y0, x0, y1], [x1, y0, x1, y1]]
    }
    pub fn moving(&self) -> bool {
        matches!(self.phase, Phase::MovingUp | Phase::MovingDown)
    }
    /// One frame of the FSM.
    pub fn step(&mut self, spec: &Spec, contact: Contact) -> Event {
        let mut event = Event::default();
        let touched = contact.touching && !self.touching;
        let headed = contact.head && !self.head;
        self.touching = contact.touching;
        self.head = contact.head;
        match self.phase {
            Phase::Up | Phase::Down => {
                let from_top = self.phase == Phase::Up;
                let called = if from_top {
                    contact.hero_y < spec.call_split
                } else {
                    contact.hero_y > spec.call_split
                };
                if touched || called {
                    self.phase = Phase::Bob { left: spec.bob_ticks, from_top };
                    event.bobbed = true;
                }
            }
            Phase::Bob { left, from_top } => {
                if left > 1 {
                    self.phase = Phase::Bob { left: left - 1, from_top };
                } else {
                    // `Up or Down?`: the stick goes on, and the lift leaves for the other floor.
                    self.phase = if from_top { Phase::MovingDown } else { Phase::MovingUp };
                    event.started = true;
                }
            }
            Phase::MovingUp => self.travel(spec, spec.step, &mut event, contact.touching),
            Phase::MovingDown => {
                if headed && spec.head.is_some() {
                    // SEND COLLIDE: `Move Up` is entered again, and its loop with it.
                    self.phase = Phase::MovingUp;
                    event.started = true;
                    self.travel(spec, spec.step, &mut event, contact.touching);
                } else {
                    self.travel(spec, -spec.step, &mut event, contact.touching);
                }
            }
            Phase::Settle { left, at_top } => {
                self.phase = if left > 1 {
                    Phase::Settle { left: left - 1, at_top }
                } else if at_top {
                    Phase::Up
                } else {
                    Phase::Down
                };
            }
        }
        event
    }
    /// `Translate` by `step`, then the `FloatCompare` against the end: past it, `Reached` snaps the lift there.
    fn travel(&mut self, spec: &Spec, step: i32, event: &mut Event, touching: bool) {
        let next = self.cog_step + if step > 0 { 1 } else { 29 };
        self.cog_step = if next >= 30 { next - 30 } else { next };
        let before = self.y;
        self.y += step;
        let reached = if step > 0 { self.y >= spec.top } else { self.y <= spec.bottom };
        if reached {
            self.y = if step > 0 { spec.top } else { spec.bottom };
            self.phase = Phase::Settle { left: spec.settle_ticks, at_top: step > 0 };
            event.reached = true;
        }
        event.dy = self.y - before;
        // The stick is on from `Up or Down?` until `Reached`'s Deactivate, which runs after its SetPosition: the
        // snap still carries.
        event.carries = touching;
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use crate::ONE;

    /// Room_Town_Stag_Station's `Stag Lift`, as host/lift.py reads it (tests/test_lift.py).
    const STAG: Spec = Spec {
        scene: 72,
        bottom: 306708,
        top: 1224606,
        start_split: 12 * ONE,
        call_split: 1135739,
        step: 5461,
        bob_ticks: 30,
        settle_ticks: 24,
        collider: [2168218, -577, 2413905, 20116],
        head: Some([2164619, -7680, 2416451, 7680]),
    };

    fn idle(y: i32) -> Contact {
        Contact { hero_y: y, touching: false, head: false }
    }

    #[test]
    fn cogs_turn_only_in_motion_and_reverse_on_the_return_trip() {
        let mut lift = Lift::enter(&STAG, STAG.bottom);
        lift.phase = Phase::MovingUp;
        for t in 1..=31 {
            lift.step(&STAG, idle(STAG.bottom));
            assert_eq!(lift.cog_step, t % 30);
        }
        lift.phase = Phase::MovingDown;
        for t in (0..31).rev() {
            lift.step(&STAG, idle(STAG.bottom));
            assert_eq!(lift.cog_step, t % 30);
        }
        assert!(matches!(lift.phase, Phase::Settle { .. }));
        lift.step(&STAG, idle(STAG.bottom));
        assert_eq!(lift.cog_step, 0);
    }

    #[test]
    fn bob_and_arrival_move_the_art_only() {
        let mut lift = Lift::enter(&STAG, STAG.bottom);
        let bounds = lift.collider(&STAG);
        for start in [true, false] {
            for top in [true, false] {
                for t in 0..24 {
                    lift.phase = if start {
                        Phase::Bob { left: STAG.bob_ticks - t, from_top: top }
                    } else {
                        Phase::Settle { left: STAG.settle_ticks - t, at_top: top }
                    };
                    let offset = lift.sprite_y(&STAG) - lift.y;
                    if t == 0 || t >= 18 {
                        assert_eq!(offset, 0);
                    } else if t == 9 {
                        assert_eq!(offset, if top && !start { 3932 } else { -3932 });
                    } else {
                        assert_eq!(offset > 0, top && !start);
                        assert!(offset.abs() < 3932);
                    }
                    assert_eq!(lift.collider(&STAG), bounds);
                }
            }
        }
    }

    #[test]
    fn it_rests_on_the_floor_the_knight_arrives_on() {
        assert_eq!(Lift::enter(&STAG, 5 * ONE).y, STAG.bottom);
        assert_eq!(Lift::enter(&STAG, 5 * ONE).phase, Phase::Down);
        assert_eq!(Lift::enter(&STAG, 21 * ONE).phase, Phase::Up);
    }

    /// The lift keeps no state across a scene load (`Lift Control`'s `Init` reads the Knight's y), so a module unload,
    /// a re-entry, a death or a reload rebuilds it from where he arrives: ridden to the top and re-entered from there,
    /// it is waiting at the top again; arriving by the bottom door, at the bottom.
    #[test]
    fn a_reload_rebuilds_the_ride_from_where_the_knight_arrives() {
        let mut lift = Lift::enter(&STAG, 5 * ONE);
        let on = Contact { hero_y: 5 * ONE, touching: true, head: false };
        let mut hero = 5 * ONE;
        for _ in 0..1000 {
            let e = lift.step(&STAG, Contact { hero_y: hero, ..on });
            if e.carries {
                hero += e.dy;
            }
        }
        assert_eq!(lift.phase, Phase::Up);
        let again = Lift::enter(&STAG, hero);
        assert_eq!((again.y, again.phase), (lift.y, lift.phase));
        let again = Lift::enter(&STAG, 5 * ONE);
        assert_eq!((again.y, again.phase), (STAG.bottom, Phase::Down));
    }

    #[test]
    fn stepping_on_bobs_then_carries_the_knight_to_the_top_and_settles() {
        let mut lift = Lift::enter(&STAG, 5 * ONE);
        let on = Contact { hero_y: 5 * ONE, touching: true, head: false };
        let e = lift.step(&STAG, on);
        assert!(e.bobbed);
        let mut hero = 5 * ONE;
        let mut ticks = 0;
        let mut started = 0;
        while !matches!(lift.phase, Phase::Up) {
            let e = lift.step(&STAG, Contact { hero_y: hero, ..on });
            started += e.started as u32;
            if e.carries {
                hero += e.dy;
            }
            ticks += 1;
            assert!(ticks < 1000);
        }
        assert_eq!(started, 1);
        assert_eq!(lift.y, STAG.top);
        // Carried the whole way: the Knight rose exactly what the lift did.
        assert_eq!(hero - 5 * ONE, STAG.top - STAG.bottom);
        // 0.5 s bob, the travel at 5 units a second, the 0.4 s settle.
        let travel = (STAG.top - STAG.bottom + STAG.step - 1) / STAG.step;
        assert_eq!(ticks, 30 + travel as u32 + 24);
        // Still standing on it: no new contact, and he is above the call split, so it stays.
        for _ in 0..200 {
            lift.step(&STAG, Contact { hero_y: hero, ..on });
        }
        assert_eq!(lift.phase, Phase::Up);
    }

    #[test]
    fn a_knight_on_the_other_floor_calls_it_without_riding() {
        let mut lift = Lift::enter(&STAG, 21 * ONE);
        assert!(lift.step(&STAG, idle(5 * ONE)).bobbed);
        let mut carried = false;
        while lift.phase != Phase::Down {
            carried |= lift.step(&STAG, idle(5 * ONE)).carries;
        }
        assert!(!carried);
        assert_eq!(lift.y, STAG.bottom);
    }

    #[test]
    fn a_lift_coming_down_on_the_knights_head_goes_back_up() {
        let mut lift = Lift::enter(&STAG, 21 * ONE);
        lift.step(&STAG, idle(5 * ONE));
        while lift.phase != Phase::MovingDown {
            lift.step(&STAG, idle(5 * ONE));
        }
        // A second of the way down, then the head.
        for _ in 0..60 {
            lift.step(&STAG, idle(5 * ONE));
        }
        let e = lift.step(&STAG, Contact { hero_y: 5 * ONE, touching: false, head: true });
        assert_eq!(lift.phase, Phase::MovingUp);
        assert!(e.started && e.dy > 0);
    }

    #[test]
    fn a_contact_held_through_the_ride_does_not_send_it_back() {
        let mut lift = Lift::enter(&STAG, 5 * ONE);
        let on = Contact { hero_y: 19 * ONE, touching: true, head: false };
        lift.step(&STAG, Contact { hero_y: 5 * ONE, ..on });
        while lift.phase != Phase::Up {
            lift.step(&STAG, on);
        }
        // Stepping off and back on is a new contact.
        lift.step(&STAG, Contact { touching: false, ..on });
        assert!(lift.step(&STAG, on).bobbed);
    }

    #[test]
    fn the_edges_close_the_collider() {
        let lift = Lift::enter(&STAG, 5 * ONE);
        let [x0, y0, x1, y1] = lift.collider(&STAG);
        let e = lift.edges(&STAG);
        assert_eq!(e[0], [x0, y1, x1, y1]);
        assert!(e.iter().all(|s| (s[0] == s[2]) != (s[1] == s[3])));
        assert!(y0 < y1 && x0 < x1);
    }
}
