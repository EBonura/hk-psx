//! The HKFSM03 kernel on hand-assembled banks: the PlayMaker rules every cooked tree relies on (action order,
//! interruption by an event, FINISHED, the transition budget, delayed and cross-FSM events, a Wait).
use hk_format::fsm3::{self as f3, ops, Bank, FINISHED, F_UPDATE, NONE8};
use hk_sim::fsm3::{Env, Tree, PH_UPDATE};

const T_CONST: u16 = f3::T_CONST;

struct Action {
    family: u8,
    op: u8,
    flags: u8,
    operands: Vec<u16>,
}
struct State {
    transitions: Vec<(u8, u8)>,
    actions: Vec<Action>,
}
struct Fsm {
    states: Vec<State>,
    globals: Vec<(u8, u8)>,
    cells: u16,
    bits: u16,
    scratch: u8,
    pool: Vec<i32>,
    /// Array lists: a count word, then the elements (an ARRAY operand's payload is the word index of the count).
    arrays: Vec<u16>,
    /// Object handle slots (each starts unset).
    objs: u16,
    start: u8,
}
fn op(tag: u16, payload: u16) -> u16 {
    f3::operand(tag, payload)
}
fn ev(e: u8) -> u16 {
    op(f3::T_EVENT, e as u16)
}
fn lit(v: i32) -> u16 {
    op(f3::T_INLINE, (v as u16) & 0x1fff)
}
fn none() -> u16 {
    op(f3::T_NONE, 0)
}
fn state(transitions: &[(u8, u8)], actions: Vec<Action>) -> State {
    State { transitions: transitions.to_vec(), actions }
}
fn bool_test(bit: u16, t: u16, f: u16, flags: u8) -> Action {
    Action { family: 0, op: ops::flow::BOOL_TEST, flags, operands: vec![op(f3::T_BIT, bit), t, f] }
}
fn put(b: &mut Vec<u8>, v: u16) {
    b.extend(v.to_le_bytes());
}

/// Serialize a tree in the documented layout (host/hk-fsm `v3::serialize` is the cooker's; this is the test's own).
fn assemble(fsms: &[Fsm], events: usize, queue: u8) -> Vec<u8> {
    let mut b = vec![];
    b.extend(b"HKF3");
    b.extend([f3::VERSION, fsms.len() as u8, events as u8, 1]);
    put(&mut b, 0);
    b.extend([queue, 0, 0, 0, 0, 0]);
    let dir_at = b.len();
    b.resize(dir_at + f3::DIR * fsms.len(), 0);
    let mask = fsms.len().div_ceil(8);
    let map_at = b.len();
    b.resize(map_at + events * mask, 0);
    for (f, fsm) in fsms.iter().enumerate() {
        for (e, _) in fsm.states.iter().flat_map(|s| s.transitions.iter()).chain(fsm.globals.iter()) {
            b[map_at + *e as usize * mask + f / 8] |= 1 << (f % 8);
        }
    }
    for (f, fsm) in fsms.iter().enumerate() {
        while b.len() % 2 != 0 {
            b.push(0);
        }
        let start = b.len();
        let table = b.len();
        b.resize(table + 4 * fsm.states.len(), 0);
        let mut blocks = vec![];
        for s in &fsm.states {
            blocks.push(((b.len() - start) / 2) as u16);
            for (e, t) in &s.transitions {
                b.extend([*e, *t]);
            }
            for a in &s.actions {
                b.extend([a.family | a.flags << 4, a.op]);
                for o in &a.operands {
                    put(&mut b, *o);
                }
            }
        }
        for (i, s) in fsm.states.iter().enumerate() {
            b[table + 4 * i..table + 4 * i + 2].copy_from_slice(&blocks[i].to_le_bytes());
            b[table + 4 * i + 2] = s.actions.len() as u8;
            b[table + 4 * i + 3] = s.transitions.len() as u8;
        }
        let globals_at = b.len();
        for (e, t) in &fsm.globals {
            b.extend([*e, *t]);
        }
        let arrays_at = b.len();
        for w in &fsm.arrays {
            put(&mut b, *w);
        }
        while b.len() % 4 != 0 {
            b.push(0);
        }
        let pool_at = b.len();
        for v in &fsm.pool {
            b.extend(v.to_le_bytes());
        }
        let init_at = b.len();
        b.extend(std::iter::repeat(NONE8).take(fsm.objs as usize));
        let end = b.len();
        let d = dir_at + f3::DIR * f;
        let rec = &mut b[d..d + f3::DIR];
        rec[0] = fsm.states.len() as u8;
        rec[1] = fsm.globals.len() as u8;
        rec[2] = fsm.start;
        rec[3] = fsm.states.iter().map(|s| s.actions.len()).max().unwrap_or(0).div_ceil(8) as u8;
        rec[4..6].copy_from_slice(&fsm.cells.to_le_bytes());
        rec[6..8].copy_from_slice(&fsm.bits.to_le_bytes());
        rec[8..10].copy_from_slice(&fsm.objs.to_le_bytes());
        rec[10] = fsm.scratch;
        for (k, v) in [start, globals_at, arrays_at, pool_at, init_at, end].iter().enumerate() {
            rec[12 + 2 * k..14 + 2 * k].copy_from_slice(&(*v as u16).to_le_bytes());
        }
        rec[24..26].copy_from_slice(&(fsm.pool.len() as u16).to_le_bytes());
        rec[28..30].copy_from_slice(&(fsm.arrays.len() as u16).to_le_bytes());
    }
    let len = b.len() as u32;
    b[12..16].copy_from_slice(&len.to_le_bytes());
    b
}
fn fsm(states: Vec<State>) -> Fsm {
    Fsm { states, globals: vec![], cells: 1, bits: 2, scratch: 0, pool: vec![], arrays: vec![], objs: 0, start: 0 }
}

struct Run {
    bank: &'static [u8],
    mem: Vec<u32>,
    env: Env,
}
impl Run {
    fn new(fsms: &[Fsm], events: usize, queue: u8) -> Self {
        let bank: &'static [u8] = Box::leak(assemble(fsms, events, queue).into_boxed_slice());
        let b = Bank::parse(bank).expect("assembled bank parses");
        let mut env = Env::new();
        let mut mem = vec![0u32; b.runtime_bytes().div_ceil(4)];
        // SAFETY: `mem` is the bank's runtime size, 4-aligned.
        unsafe { Tree::init(b, mem.as_mut_ptr().cast(), &mut env, 1) };
        Run { bank, mem, env }
    }
    fn tree(&mut self) -> Tree<'_> {
        // SAFETY: laid out by `new` for this bank.
        unsafe { Tree::attach(Bank::from_verified(self.bank), self.mem.as_mut_ptr().cast(), &mut self.env) }
    }
}

#[test]
fn a_state_whose_actions_all_finish_raises_finished_once() {
    // S0: BoolTest(false -> no event) finishes on entry; FINISHED -> S1; S1 has nothing to do.
    let f = fsm(vec![state(&[(FINISHED, 1)], vec![bool_test(0, none(), none(), 0)]), state(&[], vec![])]);
    let mut run = Run::new(&[f], 1, 0);
    run.tree().step(PH_UPDATE);
    assert_eq!(run.tree().state(0), 1);
    run.tree().step(PH_UPDATE);
    assert_eq!(run.tree().state(0), 1, "FINISHED is sent once per entry");
}

#[test]
fn an_event_interrupts_the_actions_after_it() {
    // S0: set bit0, BoolTest(bit0 -> E1), then SetFloatValue(cell0 = 7). E1 -> S1; the set must never run.
    let f2 = fsm(vec![
        state(
            &[(1, 1)],
            vec![
                Action { family: 1, op: ops::math::SET_BOOL_VALUE, flags: 0, operands: vec![op(f3::T_BIT, 0), lit(1)] },
                bool_test(0, ev(1), none(), 0),
                Action {
                    family: 1,
                    op: ops::math::SET_FLOAT_VALUE,
                    flags: 0,
                    operands: vec![op(f3::T_CELL, 0), lit(7)],
                },
            ],
        ),
        state(&[], vec![]),
    ]);
    let mut run = Run::new(&[f2], 2, 0);
    run.tree().step(PH_UPDATE);
    assert_eq!(run.tree().state(0), 1);
    assert_eq!(run.tree().cell(0, 0), 0, "the SetFloatValue after the event did not run");
}

#[test]
fn a_loop_of_empty_states_runs_out_of_transition_budget_and_stops() {
    // Two empty states: each raises FINISHED on entry and the other takes it.
    let f = fsm(vec![state(&[(FINISHED, 1)], vec![]), state(&[(FINISHED, 0)], vec![])]);
    let mut run = Run::new(&[f], 1, 0);
    run.tree().step(PH_UPDATE);
    assert!(run.tree().dead(0), "the budget stopped it");
    assert_eq!(run.tree().faults(), 1);
    // A stopped FSM does nothing further.
    let at = run.tree().state(0);
    run.tree().step(PH_UPDATE);
    assert_eq!(run.tree().state(0), at);
}

#[test]
fn a_global_transition_is_taken_from_any_state_after_the_states_own() {
    let mut f = fsm(vec![
        state(&[(2, 1)], vec![bool_test(0, none(), none(), F_UPDATE)]),
        state(&[], vec![]),
        state(&[], vec![]),
    ]);
    f.globals = vec![(1, 2), (2, 2)];
    let mut run = Run::new(&[f], 3, 0);
    run.tree().step(PH_UPDATE);
    run.tree().event(0, 1);
    assert_eq!(run.tree().state(0), 2, "the global takes E1 from S0");
    // S0's own transition for E2 wins over the global one: go back to S0 first.
    let mut g = fsm(vec![
        state(&[(2, 1)], vec![bool_test(0, none(), none(), F_UPDATE)]),
        state(&[], vec![]),
        state(&[], vec![]),
    ]);
    g.globals = vec![(2, 2)];
    let mut run = Run::new(&[g], 3, 0);
    run.tree().step(PH_UPDATE);
    run.tree().event(0, 2);
    assert_eq!(run.tree().state(0), 1);
}

#[test]
fn an_event_sent_to_the_tree_reaches_the_other_fsm_after_the_sender_finishes_its_pass() {
    // FSM 0 raises E1 to the whole tree with SendEventByName; FSM 1 waits in S0 for E1.
    let send = Action {
        family: 2,
        op: ops::events::SEND_EVENT_BY_NAME,
        flags: 0,
        operands: vec![lit(1), none(), none(), ev(1), lit(0)],
    };
    let a = fsm(vec![state(&[], vec![send])]);
    let b = fsm(vec![state(&[(1, 1)], vec![bool_test(0, none(), none(), F_UPDATE)]), state(&[], vec![])]);
    let mut run = Run::new(&[a, b], 2, 1);
    run.tree().step(PH_UPDATE);
    assert_eq!(run.tree().state(1), 1, "delivered in the same step, from the queue and not by a nested call");
}

#[test]
fn a_delayed_event_waits_its_ticks() {
    // SendEventByName with a 0.05 s delay is 3 ticks.
    let delay = op(T_CONST, 0);
    let send = Action {
        family: 2,
        op: ops::events::SEND_EVENT_BY_NAME,
        flags: 0,
        operands: vec![lit(1), none(), none(), ev(1), delay],
    };
    let mut a = fsm(vec![state(&[(1, 1)], vec![send]), state(&[], vec![])]);
    a.pool = vec![(0.05 * 65536.0f64).round() as i32];
    let mut run = Run::new(&[a], 2, 1);
    let mut at = None;
    for tick in 0..8 {
        run.tree().step(PH_UPDATE);
        if run.tree().state(0) == 1 && at.is_none() {
            at = Some(tick);
        }
    }
    assert_eq!(at, Some(3));
}

#[test]
fn a_wait_counts_ticks_and_raises_its_event() {
    // Wait 0.5 s (game time): time, finishEvent, realTime, scratch slot.
    let wait = Action {
        family: 3,
        op: ops::timers::WAIT,
        flags: F_UPDATE,
        operands: vec![op(T_CONST, 0), ev(1), lit(0), lit(0)],
    };
    let mut a = fsm(vec![state(&[(1, 1)], vec![wait]), state(&[], vec![])]);
    a.pool = vec![32768];
    a.scratch = 4;
    let mut run = Run::new(&[a], 2, 0);
    for tick in 1..=40 {
        run.tree().step(PH_UPDATE);
        assert_eq!(run.tree().state(0) == 1, tick >= 30, "tick {tick}");
    }
    let _ = NONE8;
}

// ---- the light tier's handlers for the Walker family (shared/hk-sim walker.rs, walker_fsm.rs), each against the original's
// C# as read from Assembly-CSharp.dll's IL ----

fn act(family: u8, op: u8, flags: u8, operands: Vec<u16>) -> Action {
    Action { family, op, flags, operands }
}
fn cell(i: u16) -> u16 {
    op(f3::T_CELL, i)
}
fn bit(i: u16) -> u16 {
    op(f3::T_BIT, i)
}

#[test]
fn bool_flip_inverts_and_finishes() {
    // BoolFlip.OnEnter: boolVariable = !boolVariable; Finish(). Two states flipping the same bit, FINISHED between them.
    let flip = || act(1, ops::math::BOOL_FLIP, 0, vec![bit(0)]);
    let f = fsm(vec![state(&[(FINISHED, 1)], vec![flip()]), state(&[], vec![flip()])]);
    let mut run = Run::new(&[f], 1, 0);
    run.tree().step(PH_UPDATE);
    assert_eq!(run.tree().state(0), 1, "BoolFlip finished, so FINISHED fired");
    assert!(!run.tree().bit_value(0, 0), "flipped twice: false again");
}

#[test]
fn float_multiply_scales_the_variable() {
    // FloatMultiply: floatVariable *= multiplyBy (Zombie Swipe's Face Left: Lunge Speed Adjust * -1).
    let mut f = fsm(vec![state(
        &[],
        vec![
            act(1, ops::math::SET_FLOAT_VALUE, 0, vec![cell(0), op(T_CONST, 0)]),
            act(1, ops::math::FLOAT_MULTIPLY, 0, vec![cell(0), lit(-1)]),
        ],
    )]);
    f.pool = vec![6 * 65536 + 32768];
    let mut run = Run::new(&[f], 1, 0);
    run.tree().step(PH_UPDATE);
    assert_eq!(run.tree().cell(0, 0), -(6 * 65536 + 32768));
}

#[test]
fn get_component_then_get_can_see_hero_reads_the_detector() {
    // GetComponent (owner) stores the LineOfSightDetector into an object variable; GetCanSeeHero reads it every frame,
    // false while the object is null.
    let f = fsm(vec![
        state(&[(FINISHED, 1)], vec![act(2, ops::events::GET_COMPONENT, f3::F_OWNER, vec![cell(0)])]),
        state(&[], vec![act(5, ops::ai::GET_CAN_SEE_HERO, F_UPDATE, vec![cell(0), bit(0)])]),
    ]);
    let mut run = Run::new(&[f], 1, 0);
    run.env.can_see_hero = true;
    run.tree().step(PH_UPDATE);
    assert_ne!(run.tree().cell(0, 0), 0, "the component was found");
    assert!(run.tree().bit_value(0, 0));
    run.env.can_see_hero = false;
    run.tree().step(PH_UPDATE);
    assert!(!run.tree().bit_value(0, 0), "every frame");
    // Without the GetComponent the variable stays null and the answer is false whatever the detector says.
    let g = fsm(vec![state(&[], vec![act(5, ops::ai::GET_CAN_SEE_HERO, F_UPDATE, vec![cell(0), bit(0)])])]);
    let mut run = Run::new(&[g], 1, 0);
    run.env.can_see_hero = true;
    run.tree().step(PH_UPDATE);
    assert!(!run.tree().bit_value(0, 0));
}

#[test]
fn set_scale_flip_scale_and_get_position_act_on_the_actor() {
    // SetScale (owner) [vector None, x 1, y None, z None]; FlipScale (owner) [flipH true, flipV false]; GetPosition (owner)
    // [vector None, x cell0, y cell1, z None, space world].
    let f = Fsm {
        cells: 2,
        ..fsm(vec![state(
            &[],
            vec![
                act(4, ops::transform::SET_SCALE, f3::F_OWNER, vec![none(), lit(1), none(), none()]),
                act(4, ops::transform::FLIP_SCALE, f3::F_OWNER, vec![lit(1), lit(0)]),
                act(4, ops::transform::GET_POSITION, f3::F_OWNER, vec![none(), cell(0), cell(1), none(), lit(0)]),
            ],
        )])
    };
    let mut run = Run::new(&[f], 1, 0);
    run.env.scale_x = 3 * 65536;
    run.env.pos = [12 * 65536, -5 * 65536, 0];
    run.tree().step(PH_UPDATE);
    assert_eq!(run.env.scale_x, -65536, "set to 1, then flipped");
    assert_eq!((run.tree().cell(0, 0), run.tree().cell(0, 1)), (12 * 65536, -5 * 65536));
}

#[test]
fn send_random_event_raises_a_weighted_event_at_once() {
    // SendRandomEvent [events [E1, E2], weights [0, 1], delay 0]: the only weighted event is raised at once (Fsm.Event),
    // and the action finishes.
    let mut f = fsm(vec![
        state(&[(1, 1), (2, 2)], vec![act(0, ops::flow::SEND_RANDOM_EVENT, 0, vec![op(f3::T_ARRAY, 0), op(f3::T_ARRAY, 3), lit(0)])]),
        state(&[], vec![]),
        state(&[], vec![]),
    ]);
    f.arrays = vec![2, ev(1), ev(2), 2, lit(0), lit(1)];
    let mut run = Run::new(&[f], 3, 0);
    run.tree().step(PH_UPDATE);
    assert_eq!(run.tree().state(0), 2);
}

#[test]
fn audio_play_random_picks_by_weight_and_draws_its_pitch() {
    // AudioPlayRandom [gameObject, audioClips [a, b], weights [0, 1], pitchMin 1, pitchMax 1]: clip 1 at pitch 1.
    let mut f = fsm(vec![state(
        &[],
        vec![act(
            9,
            ops::audio::AUDIO_PLAY_RANDOM,
            0,
            vec![none(), op(f3::T_ARRAY, 0), op(f3::T_ARRAY, 3), lit(1), lit(1)],
        )],
    )]);
    f.arrays = vec![2, lit(5), lit(6), 2, lit(0), lit(1)];
    let mut run = Run::new(&[f], 1, 0);
    run.tree().step(PH_UPDATE);
    assert_ne!(run.env.sound & hk_sim::fsm3::SOUND_RANDOM, 0);
    assert_eq!((run.env.sound_pick, run.env.pitch), (1, 65536));
}

#[test]
fn walker_actions_drive_the_actors_walker() {
    use hk_sim::walker::{self, Walker, WalkerParams};
    // S0: StopWalker; S1: SetWalkerFacing [walkRight true, randomStartDir false]; S2: StartWalker [walkRight None].
    let f = fsm(vec![
        state(&[(FINISHED, 1)], vec![act(5, ops::ai::STOP_WALKER, f3::F_OWNER, vec![])]),
        state(&[(FINISHED, 2)], vec![act(5, ops::ai::SET_WALKER_FACING, f3::F_OWNER, vec![lit(1), lit(0)])]),
        state(&[], vec![act(5, ops::ai::START_WALKER, f3::F_OWNER, vec![none()])]),
    ]);
    let params = WalkerParams {
        walk_speed: [-65536, 65536],
        pause_time: [60 * 65536; 2],
        pause_wait: [60 * 65536; 2],
        turn_pause: 60 * 65536,
        wait_hero_x: 0,
        right_scale: -65536,
        turn_after_idle_percentage: 0,
        flags: walker::PAUSES,
        clip_ticks: [0xffff; 3],
    };
    let mut w = Walker::new(params, 1);
    let mut run = Run::new(&[f], 1, 0);
    run.env.walker_senses = walker::WS_CAMERA_NEAR | walker::WS_FLOOR_LEFT | walker::WS_FLOOR_RIGHT;
    w.start(&mut run.env);
    assert_eq!((w.state(), w.facing()), (walker::WALKING, -1));
    run.env.walker = &mut w;
    run.tree().step(PH_UPDATE);
    run.env.walker = core::ptr::null_mut();
    // Stopped (Controlled), faced right, then StartMoving walked right at once and the turn cooldown is clear.
    assert_eq!((w.state(), w.facing()), (walker::WALKING, 1));
    assert_eq!(run.env.vel[0], 65536);
    assert!(w.turn_cooldown() < 0);
}

// ---- batch 2: the line-of-sight child FSM's types (hero_detect_lineofsight) ----

#[test]
fn get_hero_set_vector2_xy_and_distance_between_points2d() {
    // GetHero [obj0]; SetVector2XY [cell0..1, None, x 3, y None] then [cell2..3, cell0..1 (value), None, y 4];
    // DistanceBetweenPoints2D [cell4, cell0..1, cell2..3]: |(3, 0) - (3, 4)| = 4.
    let f = Fsm {
        cells: 5,
        objs: 1,
        ..fsm(vec![state(
            &[],
            vec![
                act(8, ops::object::GET_HERO, 0, vec![op(f3::T_OBJ, 0)]),
                act(1, ops::math::SET_VECTOR2_XY, 0, vec![cell(0), none(), lit(3), none()]),
                act(1, ops::math::SET_VECTOR2_XY, 0, vec![cell(2), cell(0), none(), lit(4)]),
                act(5, ops::ai::DISTANCE_BETWEEN_POINTS2_D, 0, vec![cell(4), cell(0), cell(2)]),
            ],
        )])
    };
    let mut run = Run::new(&[f], 1, 0);
    run.tree().step(PH_UPDATE);
    let t = run.tree();
    assert_eq!(t.obj(0, 0), f3::ENT_HERO);
    assert_eq!((t.cell(0, 0), t.cell(0, 1)), (3 * 65536, 0));
    assert_eq!((t.cell(0, 2), t.cell(0, 3)), (3 * 65536, 4 * 65536));
    assert_eq!(t.cell(0, 4), 4 * 65536);
}

#[test]
fn bool_flip_every_frame_flips_each_update() {
    let f = fsm(vec![state(&[], vec![act(1, ops::math::BOOL_FLIP_EVERY_FRAME, F_UPDATE, vec![bit(0)])])]);
    let mut run = Run::new(&[f], 1, 0);
    run.tree().step(PH_UPDATE);
    // Entry flips, then the same tick's update pass flips again.
    assert!(!run.tree().bit_value(0, 0));
    run.tree().step(PH_UPDATE);
    assert!(run.tree().bit_value(0, 0));
}

#[test]
fn ray_cast2d_hits_the_terrain_raises_its_event_and_repeats() {
    // RayCast2d (owner) [fromPosition None, direction (1, 0) pool, space world, distance 10, min None, max None, hitEvent E1,
    // storeDidHit bit0, hitObject None, point None, normal None, distance cell0, fraction None, repeatInterval 2,
    // layerMask [8], invert false, debugColor None, debug false, slot 0]. A wall at x 6: hit at 6, E1 -> state 1, where a
    // second cast with interval 2 repeats every second update.
    let cast = |event: u16, interval: i32| {
        act(
            6,
            ops::raycast::RAY_CAST2D,
            f3::F_OWNER | F_UPDATE,
            vec![
                none(),
                op(T_CONST, 0),
                lit(0),
                lit(10),
                none(),
                none(),
                event,
                bit(0),
                none(),
                none(),
                none(),
                cell(0),
                none(),
                lit(interval),
                op(f3::T_ARRAY, 0),
                lit(0),
                none(),
                lit(0),
                lit(0),
            ],
        )
    };
    let mut f = Fsm {
        scratch: 2,
        ..fsm(vec![state(&[(1, 1)], vec![cast(ev(1), 0)]), state(&[], vec![cast(none(), 2)])])
    };
    f.pool = vec![65536, 0];
    f.arrays = vec![1, lit(8)];
    let mut run = Run::new(&[f], 2, 0);
    let wall = Box::leak(Box::new([[6 * 65536, -65536, 6 * 65536, 65536]]));
    run.env.terrain = wall.as_ptr();
    run.env.terrain_count = 1;
    run.tree().step(PH_UPDATE);
    assert_eq!(run.tree().state(0), 1, "the hit raised E1");
    assert!(run.tree().bit_value(0, 0));
    assert_eq!(run.tree().cell(0, 0), 6 * 65536);
    // The kernel runs the new state's update pass in the tick it entered it, which counted `repeat` down once; with the
    // terrain gone, the next update casts again and misses, then one update waits and the one after casts.
    run.env.terrain_count = 0;
    run.tree().step(PH_UPDATE);
    assert!(!run.tree().bit_value(0, 0), "the second update since the cast casts again and misses");
    run.env.terrain_count = 1;
    run.tree().step(PH_UPDATE);
    assert!(!run.tree().bit_value(0, 0), "one update after a cast: no cast");
    run.tree().step(PH_UPDATE);
    assert!(run.tree().bit_value(0, 0), "two after: it casts and hits");
}

// ---- batch 3: emission, null tests, vector scaling, alert ranges, audio clips and the HealthManager writes ----

#[test]
fn game_object_is_null_and_vector3_multiply() {
    // GameObjectIsNull [obj0 (unset), isNull E1, isNotNull None, storeResult bit0]; Vector3Multiply [cell0..2, -2].
    let mut f = Fsm {
        cells: 3,
        objs: 1,
        ..fsm(vec![
            state(
                &[(1, 1)],
                vec![
                    act(1, ops::math::SET_FLOAT_VALUE, 0, vec![cell(1), lit(3)]),
                    act(1, ops::math::VECTOR3_MULTIPLY, 0, vec![cell(0), op(T_CONST, 0)]),
                    act(0, ops::flow::GAME_OBJECT_IS_NULL, 0, vec![op(f3::T_OBJ, 0), ev(1), none(), bit(0)]),
                ],
            ),
            state(&[], vec![]),
        ])
    };
    f.pool = vec![-2 * 65536];
    let mut run = Run::new(&[f], 2, 0);
    run.tree().step(PH_UPDATE);
    assert_eq!(run.tree().state(0), 1);
    assert!(run.tree().bit_value(0, 0));
    assert_eq!(run.tree().cell(0, 1), -6 * 65536);
}

#[test]
fn emission_alert_range_by_name_audio_clip_and_health_requests() {
    let f = fsm(vec![state(
        &[],
        vec![
            act(10, ops::fx::SET_PARTICLE_EMISSION, f3::F_OWNER, vec![lit(0)]),
            act(5, ops::ai::CHECK_ALERT_RANGE_BY_NAME, 0, vec![bit(0), lit(0)]),
            act(9, ops::audio::SET_AUDIO_CLIP, f3::F_OWNER, vec![lit(7)]),
            act(12, ops::combat::SET_HP, f3::F_OWNER, vec![lit(5)]),
            act(12, ops::combat::SET_HEALTH_MANAGER_RESET, f3::F_OWNER, vec![lit(1)]),
            act(12, ops::combat::SET_IS_DEAD, f3::F_OWNER, vec![lit(0)]),
        ],
    )]);
    let mut run = Run::new(&[f], 1, 0);
    run.env.in_alert_range = true;
    run.tree().step(PH_UPDATE);
    use hk_sim::fsm3 as k;
    assert_eq!(run.env.fx & (k::FX_EMISSION_ON | k::FX_EMISSION_OFF), k::FX_EMISSION_OFF);
    assert!(run.tree().bit_value(0, 0));
    assert_eq!((run.env.sound & k::SOUND_CLIP, run.env.audio_clip), (k::SOUND_CLIP, 7));
    assert_eq!(run.env.hp, 5);
    assert_eq!(
        run.env.health,
        k::HEALTH_HP | k::HEALTH_DEATH_RESET | k::HEALTH_DEATH_RESET_ON | k::HEALTH_IS_DEAD
    );
}

#[test]
fn float_subtract_takes_a_step_or_a_rate() {
    // FloatSubtract [cell0, 2, perSecond false] then [cell1, 60, perSecond true]: one tick is 1/60 s, so 1 per tick.
    let f = Fsm {
        cells: 2,
        ..fsm(vec![state(
            &[],
            vec![
                act(1, ops::math::FLOAT_SUBTRACT, 0, vec![cell(0), lit(2), lit(0)]),
                act(1, ops::math::FLOAT_SUBTRACT, 0, vec![cell(1), lit(60), lit(1)]),
            ],
        )])
    };
    let mut run = Run::new(&[f], 1, 0);
    run.tree().step(PH_UPDATE);
    assert_eq!((run.tree().cell(0, 0), run.tree().cell(0, 1)), (-2 * 65536, -65536));
}

#[test]
fn fling_objects_from_global_pool_draws_its_count_and_leaves_a_replayable_request() {
    // FlingObjectsFromGlobalPool [obj0, spawnPoint None, position (2, 3) pool, min 3, max 3, speed 5..10, angle 0..360,
    // variation 0.25 x 0.25, FSM None, event None], then RandomFloat [0, 1, cell2] to see the generator moved past the
    // objects' twelve draws.
    let mut f = Fsm {
        cells: 3,
        objs: 1,
        ..fsm(vec![state(
            &[],
            vec![
                act(
                    8,
                    ops::object::FLING_OBJECTS_FROM_GLOBAL_POOL,
                    0,
                    vec![
                        op(f3::T_OBJ, 0),
                        none(),
                        op(T_CONST, 0),
                        lit(3),
                        lit(3),
                        lit(5),
                        lit(10),
                        lit(0),
                        lit(360),
                        op(T_CONST, 3),
                        op(T_CONST, 3),
                        none(),
                        none(),
                    ],
                ),
                act(1, ops::math::RANDOM_FLOAT, 0, vec![lit(0), lit(1), cell(2)]),
            ],
        )])
    };
    f.pool = vec![2 * 65536, 3 * 65536, 0, 16384];
    let mut run = Run::new(&[f], 1, 0);
    run.tree().step(PH_UPDATE);
    let fl = run.env.fling;
    assert_eq!((fl.object, fl.count, fl.origin), (0, 3, [2 * 65536, 3 * 65536]));
    assert_eq!((fl.speed, fl.angle, fl.variation), ([5 * 65536, 10 * 65536], [0, 360 * 65536], [16384, 16384]));
    // The seed is the generator after the count draw (seed 1 at init, one step).
    let after_count = psx_fx::NrLcg::step(1);
    assert_eq!(fl.seed, after_count);
    let mut rng = after_count;
    for _ in 0..12 + 1 {
        rng = psx_fx::NrLcg::step(rng);
    }
    let expected = psx_math::int32::mul_shr_i32((rng >> 8) as i32, 65536, 24);
    assert_eq!(run.tree().cell(0, 2), expected);
}

#[test]
fn find_game_object_by_the_player_tag_is_the_hero_and_collision_sides_skip_unset_events() {
    // FindGameObject [name "", tag INLINE 1 (the cooker's "Player"), obj0]; CheckCollisionSide in the collision-stay phase with
    // only the bottom event set: a contact on the right (no event) and the bottom raises the bottom's.
    let f = Fsm {
        objs: 1,
        ..fsm(vec![
            state(
                &[(1, 1)],
                vec![
                    act(8, ops::object::FIND_GAME_OBJECT, 0, vec![op(T_CONST, 0), lit(1), op(f3::T_OBJ, 0)]),
                    act(
                        5,
                        ops::ai::CHECK_COLLISION_SIDE,
                        0,
                        vec![none(), none(), none(), none(), none(), none(), ev(1), none(), lit(0), lit(0), lit(0)],
                    ),
                ],
            ),
            state(&[], vec![]),
        ])
    };
    let mut f = f;
    f.pool = vec![0];
    let mut run = Run::new(&[f], 2, 0);
    run.tree().step(PH_UPDATE);
    assert_eq!(run.tree().obj(0, 0), f3::ENT_HERO);
    assert_eq!(run.tree().state(0), 0);
    run.env.contacts = 2 | 4;
    run.tree().step(hk_sim::fsm3::PH_COLLISION_STAY);
    assert_eq!(run.tree().state(0), 1);
}

#[test]
fn set_fsm_bool_writes_another_fsm_of_the_tree() {
    // FSM 0: SetFsmBool (owner) [fsm 1, slot 1, true]; FSM 1 holds the bit. An index outside the tree (255) writes nothing.
    let a = fsm(vec![state(
        &[],
        vec![
            act(2, ops::events::SET_FSM_BOOL, f3::F_OWNER, vec![lit(1), lit(1), lit(1)]),
            act(2, ops::events::SET_FSM_BOOL, f3::F_OWNER, vec![lit(255), lit(0), lit(1)]),
        ],
    )]);
    let b = fsm(vec![state(&[], vec![])]);
    let mut run = Run::new(&[a, b], 1, 0);
    run.tree().step(PH_UPDATE);
    assert!(run.tree().bit_value(1, 1));
    assert!(!run.tree().bit_value(1, 0));
    assert!(!run.tree().bit_value(0, 0));
}

#[test]
fn add_force2d_random_int_circle_collider_and_sprite_scale() {
    use hk_sim::fsm3 as k;
    // AddForce2d (owner, every fixed step) [Force, atPosition None, vector None, x 50, y None, vector3 None]: 50 * 0.02 = 1
    // a fixed step; RandomInt [3, 3, cell0, inclusive]; SetCircleCollider (owner) [false]; Tk2dSpriteSetScale (owner)
    // [(-1, 1, 1), everyframe false].
    let mut f = fsm(vec![state(
        &[],
        vec![
            act(4, ops::transform::ADD_FORCE2D, f3::F_OWNER | f3::F_FIXED, vec![lit(0), none(), none(), lit(50), none(), none()]),
            act(1, ops::math::RANDOM_INT, 0, vec![lit(3), lit(3), cell(0), lit(1)]),
            act(11, ops::collider::SET_CIRCLE_COLLIDER, f3::F_OWNER, vec![lit(0)]),
            act(7, ops::animation::TK2D_SPRITE_SET_SCALE, f3::F_OWNER, vec![op(T_CONST, 0), lit(0)]),
        ],
    )]);
    f.pool = vec![-65536, 65536, 65536];
    let mut run = Run::new(&[f], 1, 0);
    run.tree().step(PH_UPDATE);
    // On entry: one push of 50 * 1311 >> 16.
    let push = psx_math::int32::mul_shr_i32(50 << 16, 1311, 16);
    assert_eq!(run.env.vel, [push, 0]);
    assert_eq!(run.tree().cell(0, 0), 3);
    assert_eq!(run.env.collider, k::COLLIDER_CIRCLE);
    assert_eq!(run.env.sprite_scale, [-65536, 65536]);
    run.tree().step(k::PH_FIXED);
    assert_eq!(run.env.vel, [2 * push, 0], "every fixed step");
}

#[test]
fn float_add_audio_play_and_detach_children() {
    use hk_sim::fsm3 as k;
    let f = fsm(vec![state(
        &[],
        vec![
            act(1, ops::math::FLOAT_ADD, 0, vec![cell(0), lit(2), lit(0)]),
            act(9, ops::audio::AUDIO_PLAY, f3::F_OWNER, vec![lit(1), none(), none()]),
            act(9, ops::audio::AUDIO_PLAY, f3::F_OWNER, vec![lit(1), lit(9), none()]),
            act(8, ops::object::DETACH_CHILDREN, f3::F_OWNER, vec![]),
        ],
    )]);
    let mut run = Run::new(&[f], 1, 0);
    run.tree().step(PH_UPDATE);
    assert_eq!(run.tree().cell(0, 0), 2 * 65536);
    assert_eq!(run.env.sound & (k::SOUND_PLAY | k::SOUND_ONE_SHOT), k::SOUND_PLAY | k::SOUND_ONE_SHOT);
    assert_eq!(run.env.one_shot, 9);
    assert_ne!(run.env.dirty & k::DIRTY_DETACH_CHILDREN, 0);
}

#[test]
fn distance_fly_closes_and_backs_off_and_collision2d_event_takes_a_contact() {
    use hk_sim::fsm3 as k;
    // DistanceFly (owner, fixed) [hero, distance 2, speedMax 1, acceleration 0.25 (pool), targetsHeight false, height 0];
    // Collision2dEvent [enter, tag None, E1, None, None].
    let mut f = Fsm {
        objs: 1,
        ..fsm(vec![
            state(
                &[(1, 1)],
                vec![
                    act(8, ops::object::GET_HERO, 0, vec![op(f3::T_OBJ, 0)]),
                    act(
                        5,
                        ops::ai::DISTANCE_FLY,
                        f3::F_OWNER | f3::F_FIXED,
                        vec![op(f3::T_OBJ, 0), lit(2), lit(1), op(T_CONST, 0), lit(0), lit(0)],
                    ),
                    act(2, ops::events::COLLISION2D_EVENT, f3::F_UPDATE, vec![lit(0), none(), ev(1), none(), none()]),
                ],
            ),
            state(&[], vec![]),
        ])
    };
    f.pool = vec![16384];
    let mut run = Run::new(&[f], 2, 0);
    run.env.hero = [10 << 16, 0, 0];
    run.tree().step(PH_UPDATE);
    // Far (10 > 2) and the hero to the right and level: x gains 0.25, y loses 0.25 (not below: away is down).
    assert_eq!(run.env.vel, [16384, -16384]);
    for _ in 0..10 {
        run.tree().step(k::PH_FIXED);
    }
    assert_eq!(run.env.vel[0], 65536, "held to speedMax");
    // Close (1 < 2): it backs off on x.
    run.env.hero = [1 << 16, 0, 0];
    run.tree().step(k::PH_FIXED);
    assert_eq!(run.env.vel[0], 65536 - 16384);
    assert_eq!(run.tree().state(0), 0);
    run.env.contacts = 4;
    run.tree().step(k::PH_COLLISION_ENTER);
    assert_eq!(run.tree().state(0), 1);
}

#[test]
fn plant_turret_rotation_actions_turn_the_actor() {
    use hk_sim::fsm3 as k;
    const DEG: i32 = 1 << 16;
    // iTweenRotateTo (owner) [id, transformRotation, vectorRotation (0, 0, 90), time 0.5, delay 0, speed, easeInOutCirc (20),
    // loop 0, space 0, startEvent, finishEvent E1, realTime, stopOnExit, loopDontFinish, scratch 0], then E1 -> state 1.
    let mut f = Fsm {
        scratch: 12,
        ..fsm(vec![
            state(
                &[(1, 1)],
                vec![act(
                    4,
                    ops::transform::I_TWEEN_ROTATE_TO,
                    f3::F_OWNER | F_UPDATE,
                    vec![
                        none(),
                        none(),
                        op(T_CONST, 0),
                        op(T_CONST, 3),
                        lit(0),
                        none(),
                        lit(20),
                        lit(0),
                        lit(0),
                        none(),
                        ev(1),
                        lit(0),
                        lit(1),
                        lit(1),
                        lit(0),
                    ],
                )],
            ),
            state(&[], vec![]),
        ])
    };
    f.pool = vec![0, 0, 90 << 16, 32768];
    let mut run = Run::new(&[f], 2, 0);
    let (mut steps, mut saw_half) = (0, false);
    while run.tree().state(0) == 0 && steps < 40 {
        run.tree().step(PH_UPDATE);
        saw_half |= run.env.rotation == 45 * DEG;
        steps += 1;
    }
    assert!(saw_half, "easeInOutCirc passes 45 degrees at half time");
    assert!((31..=33).contains(&steps), "0.5 s of ticks, then the finish event ({steps})");
    assert_eq!(run.env.rotation, 90 * DEG);

    // LookAt2dGameObjectSmooth (owner) [hero, rotationOffset 90, speed 3, debug, colour]: the hero straight left is 180
    // degrees, the goal 90; from 100 it steps 3 a call (entry and update both call it) and lands on 90.
    let f = Fsm {
        objs: 1,
        ..fsm(vec![state(
            &[],
            vec![
                act(8, ops::object::GET_HERO, 0, vec![op(f3::T_OBJ, 0)]),
                act(
                    4,
                    ops::transform::LOOK_AT2D_GAME_OBJECT_SMOOTH,
                    f3::F_OWNER | F_UPDATE,
                    vec![op(f3::T_OBJ, 0), lit(90), lit(3), lit(0), none()],
                ),
            ],
        )])
    };
    let mut run = Run::new(&[f], 1, 0);
    run.env.hero = [-10 << 16, 0, 0];
    run.env.rotation = 100 * DEG;
    run.tree().step(PH_UPDATE);
    assert_eq!(run.env.rotation, 94 * DEG);
    run.tree().step(PH_UPDATE);
    assert_eq!(run.env.rotation, 91 * DEG);
    run.tree().step(PH_UPDATE);
    assert_eq!(run.env.rotation, 90 * DEG, "a step past the goal lands on it");
    run.tree().step(PH_UPDATE);
    assert_eq!(run.env.rotation, 90 * DEG);

    // RotateTo (owner) [targetAngle 30, speed 60 a second], update only: one degree a tick, then it holds.
    let f = fsm(vec![state(&[], vec![act(4, ops::transform::ROTATE_TO, f3::F_OWNER | F_UPDATE, vec![lit(30), lit(60)])])]);
    let mut run = Run::new(&[f], 1, 0);
    for _ in 0..40 {
        run.tree().step(PH_UPDATE);
    }
    assert_eq!(run.env.rotation, 30 * DEG);

    // GetRotation (owner) [quaternion, vector, x, y, z, space]: z reads the actor's angle into a variable.
    let f = fsm(vec![state(&[], vec![act(4, ops::transform::GET_ROTATION, f3::F_OWNER, vec![none(), none(), none(), none(), cell(0), lit(0)])])]);
    let mut run = Run::new(&[f], 1, 0);
    run.env.rotation = 180 * DEG;
    run.tree().step(PH_UPDATE);
    assert_eq!(run.tree().cell(0, 0), 180 * DEG);
    let _ = k::PH_ENTER;
}

#[test]
fn plant_turret_senses_shot_and_health_requests() {
    use hk_sim::fsm3 as k;
    const DEG: i32 = 1 << 16;
    // GetAngleToTarget2D (owner) [hero, 0, 0, cell 0]: the hero down-left is 225 degrees.
    // FloatTestToBool [cell 0, 200, 0, bit 0, bit 1, bit 2]: greater.
    // FloatAddV2 [cell 1, 5, perSecond, activeBool bit 3 (false)]: nothing; [cell 2, 5, perSecond, None]: adds.
    // CreateObject [prefab, point, None, None, store obj 1, 0, 0] then FireAtTarget [obj 1, hero, 12, None, 0].
    // SetInvincible (owner) [true, 0].
    let mut f = Fsm {
        objs: 2,
        cells: 3,
        bits: 4,
        ..fsm(vec![state(
            &[],
            vec![
                act(8, ops::object::GET_HERO, 0, vec![op(f3::T_OBJ, 0)]),
                act(5, ops::ai::GET_ANGLE_TO_TARGET2_D, f3::F_OWNER, vec![op(f3::T_OBJ, 0), lit(0), lit(0), cell(0)]),
                act(0, ops::flow::FLOAT_TEST_TO_BOOL, 0, vec![cell(0), op(T_CONST, 0), lit(0), bit(0), bit(1), bit(2)]),
                act(1, ops::math::FLOAT_ADD_V2, 0, vec![cell(1), lit(5), lit(0), bit(3)]),
                act(1, ops::math::FLOAT_ADD_V2, 0, vec![cell(2), lit(5), lit(0), none()]),
                act(8, ops::object::CREATE_OBJECT, 0, vec![none(), none(), none(), none(), op(f3::T_OBJ, 1), lit(0), lit(0)]),
                act(5, ops::ai::FIRE_AT_TARGET, 0, vec![op(f3::T_OBJ, 1), op(f3::T_OBJ, 0), lit(12), none(), op(T_CONST, 1)]),
                act(12, ops::combat::SET_INVINCIBLE, f3::F_OWNER, vec![lit(1), lit(0)]),
            ],
        )])
    };
    f.pool = vec![200 << 16, 0];
    let mut run = Run::new(&[f], 1, 0);
    run.env.hero = [-(1 << 16), -(1 << 16), 0];
    run.tree().step(PH_UPDATE);
    let angle = run.tree().cell(0, 0);
    assert!((angle - 225 * DEG).abs() < DEG / 8, "225 degrees, near enough ({angle})");
    assert_eq!(run.tree().cell(0, 1), 0, "an activeBool that is false holds the add");
    assert_eq!(run.tree().cell(0, 2), 5 << 16);
    assert_eq!(run.env.spawn.count, 1);
    assert_eq!(run.env.spawn.target, f3::ENT_HERO);
    assert_eq!(run.env.spawn.speed, 12 << 16);
    assert_eq!(run.env.health & (k::HEALTH_INVINCIBLE | k::HEALTH_INVINCIBLE_ON), k::HEALTH_INVINCIBLE | k::HEALTH_INVINCIBLE_ON);
    let block = run.tree().block();
    assert!(!block.bit_value(0, 0) && !block.bit_value(0, 1) && block.bit_value(0, 2), "225 is greater than 200");
}

#[test]
fn bool_test_multi_and_wait_random() {
    // BoolTestMulti [vars [bit 0, bit 1], states [true, false], E1, None, store bit 2]: bit 0 set, bit 1 clear -> E1.
    let mut f = Fsm {
        bits: 3,
        ..fsm(vec![
            state(
                &[(1, 1)],
                vec![
                    act(1, ops::math::SET_BOOL_VALUE, 0, vec![bit(0), lit(1)]),
                    act(0, ops::flow::BOOL_TEST_MULTI, 0, vec![op(f3::T_ARRAY, 0), op(f3::T_ARRAY, 3), ev(1), none(), bit(2)]),
                ],
            ),
            // WaitRandom [1, 1, E1, realTime, scratch 0]: one second, then state 2.
            state(&[(1, 2)], vec![act(3, ops::timers::WAIT_RANDOM, F_UPDATE, vec![lit(1), lit(1), ev(1), lit(0), lit(0)])]),
            state(&[], vec![]),
        ])
    };
    f.scratch = 4;
    f.arrays = vec![2, bit(0), bit(1), 2, lit(1), lit(0)];
    let mut run = Run::new(&[f], 2, 0);
    run.tree().step(PH_UPDATE);
    assert_eq!(run.tree().state(0), 1);
    let mut ticks = 0;
    while run.tree().state(0) == 1 && ticks < 100 {
        run.tree().step(PH_UPDATE);
        ticks += 1;
    }
    assert!((59..=61).contains(&ticks), "one second of ticks ({ticks})");
}

#[test]
fn chase_object_draws_a_spread_and_redraws_it_after_the_reset_time() {
    use hk_sim::fsm3 as k;
    // ChaseObject (owner, fixed) [hero, speedMax 5, acceleration 1, targetSpread 2, reset 0.04 .. 0.04 s (pool), slot 0]:
    // the first step draws a spread; with the hero 1 unit right of the body, the x push goes either way by the spread's
    // side of -1 ... the reset time is two fixed steps, so the third step draws again.
    let mut f = Fsm {
        objs: 1,
        scratch: 16,
        ..fsm(vec![state(
            &[],
            vec![
                act(8, ops::object::GET_HERO, 0, vec![op(f3::T_OBJ, 0)]),
                act(
                    5,
                    ops::ai::CHASE_OBJECT,
                    f3::F_OWNER | f3::F_FIXED,
                    vec![op(f3::T_OBJ, 0), lit(5), lit(1), lit(2), op(T_CONST, 0), op(T_CONST, 0), lit(0)],
                ),
            ],
        )])
    };
    f.pool = vec![2622];
    let mut run = Run::new(&[f], 1, 0);
    run.env.hero = [65536, 0, 0];
    run.tree().step(PH_UPDATE);
    let spread = [run.tree().scratch_word(0, 0), run.tree().scratch_word(0, 4)];
    assert!(spread.iter().all(|s| s.abs() <= 2 * 65536) && spread != [0, 0], "{spread:?}");
    assert_eq!(run.tree().scratch_word(0, 12), 2622, "reset time drawn");
    // x: the body (0) short of hero x + spread decides the sign of the push.
    let expect_x = if 0 < 65536 + spread[0] { 65536 } else { -65536 };
    assert_eq!(run.env.vel[0], expect_x);
    run.tree().step(k::PH_FIXED);
    assert_eq!(run.tree().scratch_word(0, 8), 1311, "the timer gains a step");
    run.tree().step(k::PH_FIXED);
    run.tree().step(k::PH_FIXED);
    assert_eq!(run.tree().scratch_word(0, 8), 0, "reached the reset time: drawn again");
}

#[test]
fn trigger2d_event_layer_tells_the_nail_from_the_hero() {
    // Trigger2dEventLayer [enter, tag 2 (the cooker's "Nail Attack"), layer None, E1, None]: the hero walking in does nothing,
    // the slash entering raises E1.
    let f = fsm(vec![
        state(&[(1, 1)], vec![act(2, ops::events::TRIGGER2D_EVENT_LAYER, F_UPDATE, vec![lit(0), lit(2), none(), ev(1), none()])]),
        state(&[], vec![]),
    ]);
    let mut run = Run::new(&[f], 2, 0);
    run.env.trigger = 3;
    run.tree().step(PH_UPDATE);
    assert_eq!(run.tree().state(0), 0);
    run.env.trigger = 0;
    run.env.nail = 1;
    run.tree().step(PH_UPDATE);
    assert_eq!(run.tree().state(0), 1);
}

#[test]
fn trigger2d_event_layer_on_terrain_reads_the_named_volume() {
    // Wall Range's Detect Terrain: [enter, tag None, layer 8, E1, None] in FSM 0, whose volume is the terrain's.
    let f = fsm(vec![
        state(&[(1, 1)], vec![act(2, ops::events::TRIGGER2D_EVENT_LAYER, F_UPDATE, vec![lit(0), none(), lit(8), ev(1), none()])]),
        state(&[], vec![]),
    ]);
    let mut run = Run::new(&[f], 2, 0);
    run.env.trigger = 1;
    run.env.terrain_fsm = 0;
    run.tree().step(PH_UPDATE);
    assert_eq!(run.tree().state(0), 0, "the hero is not terrain");
    run.env.terrain_touch = 1;
    run.tree().step(PH_UPDATE);
    assert_eq!(run.tree().state(0), 1);
}

// ---- round 4 greedy: ConstrainMovement, GetVector2XY, RayCast2dV2, SetParticleEmissionRate, SetRecoilFreeze ----

#[test]
fn ray_cast2d_v2_stores_the_fraction_as_hit_distance_and_the_distance_apart() {
    // RayCast2dV2 (owner) [None, direction (1, 0), world, distance 10, None, None, None, None, None, None, None,
    // storeHitDistance cell0, storeDistance cell1, repeatInterval 0, [8], false, None, false, slot 0]: a wall at x 6.
    let mut f = Fsm {
        cells: 2,
        scratch: 2,
        ..fsm(vec![state(
            &[],
            vec![act(
                6,
                ops::raycast::RAY_CAST2D_V2,
                f3::F_OWNER,
                vec![
                    none(),
                    op(T_CONST, 0),
                    lit(0),
                    lit(10),
                    none(),
                    none(),
                    none(),
                    none(),
                    none(),
                    none(),
                    none(),
                    cell(0),
                    cell(1),
                    lit(0),
                    op(f3::T_ARRAY, 0),
                    lit(0),
                    none(),
                    lit(0),
                    lit(0),
                ],
            )],
        )])
    };
    f.pool = vec![65536, 0];
    f.arrays = vec![1, lit(8)];
    let mut run = Run::new(&[f], 1, 0);
    let wall = Box::leak(Box::new([[6 * 65536, -65536, 6 * 65536, 65536]]));
    run.env.terrain = wall.as_ptr();
    run.env.terrain_count = 1;
    run.tree().step(PH_UPDATE);
    assert_eq!(run.tree().cell(0, 0), 6 * 65536 / 10, "the fraction");
    assert_eq!(run.tree().cell(0, 1), 6 * 65536, "the distance");
}

#[test]
fn constrain_movement_clamps_each_step_to_the_last_position() {
    // ConstrainMovement (owner, update) [xConstrain 1, yConstrain 2, slot 0].
    let f = Fsm {
        scratch: 8,
        ..fsm(vec![state(&[], vec![act(4, ops::transform::CONSTRAIN_MOVEMENT, f3::F_OWNER | F_UPDATE, vec![lit(1), lit(2), lit(0)])])])
    };
    let mut run = Run::new(&[f], 1, 0);
    run.tree().step(PH_UPDATE);
    run.env.pos = [5 * 65536, -5 * 65536, 0];
    run.tree().step(PH_UPDATE);
    assert_eq!(run.env.pos, [65536, -2 * 65536, 0]);
    // Inside the bounds of the new previous position: left as it is.
    run.env.pos = [0, -65536, 0];
    run.tree().step(PH_UPDATE);
    assert_eq!(run.env.pos, [0, -65536, 0]);
    run.env.pos = [-5 * 65536, 0, 0];
    run.tree().step(PH_UPDATE);
    assert_eq!(run.env.pos, [-65536, 0, 0]);
}

#[test]
fn get_vector2_xy_stores_the_components_that_name_a_variable() {
    // SetVector2XY [cell0..1, None, 3, 4]; GetVector2XY [cell0..1, cell2, None].
    let f = Fsm {
        cells: 4,
        ..fsm(vec![state(
            &[],
            vec![
                act(1, ops::math::SET_VECTOR2_XY, 0, vec![cell(0), none(), lit(3), lit(4)]),
                act(1, ops::math::GET_VECTOR2_XY, 0, vec![cell(0), cell(2), none()]),
            ],
        )])
    };
    let mut run = Run::new(&[f], 1, 0);
    run.tree().step(PH_UPDATE);
    assert_eq!(run.tree().cell(0, 2), 3 * 65536);
    assert_eq!(run.tree().cell(0, 3), 0);
}

#[test]
fn set_recoil_freeze_and_set_particle_emission_rate_finish_on_entry() {
    // SetParticleEmissionRate (owner) [rate 0]; SetRecoilFreeze (owner) [true]; FINISHED -> S1.
    let f = fsm(vec![
        state(
            &[(FINISHED, 1)],
            vec![
                act(10, ops::fx::SET_PARTICLE_EMISSION_RATE, f3::F_OWNER, vec![lit(0)]),
                act(12, ops::combat::SET_RECOIL_FREEZE, f3::F_OWNER, vec![lit(1)]),
            ],
        ),
        state(&[], vec![]),
    ]);
    let mut run = Run::new(&[f], 1, 0);
    run.tree().step(PH_UPDATE);
    assert_eq!(run.tree().state(0), 1);
    assert_eq!(run.env.recoil, hk_sim::fsm3::RECOIL_FREEZE | hk_sim::fsm3::RECOIL_FREEZE_ON);
}

#[test]
fn get_velocity_as_angle_set_float_value_v2_and_get_vector3_xyz() {
    // GetVelocityAsAngle (owner) [cell0]; SetFloatValueV2 [cell1, 7, bit0 (false)] and [cell2, 8, None];
    // SetVector2XY [cell3..5, None, 1, 2] (a vector3's x and y); GetVector3XYZ [cell3..5, cell6, None, cell7].
    let f = Fsm {
        cells: 8,
        ..fsm(vec![state(
            &[],
            vec![
                act(4, ops::transform::GET_VELOCITY_AS_ANGLE, f3::F_OWNER, vec![cell(0)]),
                act(1, ops::math::SET_FLOAT_VALUE_V2, 0, vec![cell(1), lit(7), bit(0)]),
                act(1, ops::math::SET_FLOAT_VALUE_V2, 0, vec![cell(2), lit(8), none()]),
                act(1, ops::math::SET_VECTOR2_XY, 0, vec![cell(3), none(), lit(1), lit(2)]),
                act(1, ops::math::GET_VECTOR3_XYZ, 0, vec![cell(3), cell(6), none(), cell(7)]),
            ],
        )])
    };
    let mut run = Run::new(&[f], 1, 0);
    // Straight up: Atan2(0, -1) is 180 degrees, less 90.
    run.env.vel = [0, 65536];
    run.tree().step(PH_UPDATE);
    let t = run.tree();
    assert!((t.cell(0, 0) - 90 * 65536).abs() < 65536 / 8, "{}", t.cell(0, 0));
    assert_eq!(t.cell(0, 1), 0, "activeBool false: not set");
    assert_eq!(t.cell(0, 2), 8 * 65536);
    assert_eq!((t.cell(0, 6), t.cell(0, 7)), (65536, 0));
}

#[test]
fn get_velocity_as_angle_wraps_below_zero() {
    // Moving right: Atan2(1, 0) is 90, less 90 = 0; moving down: Atan2(0, 1) = 0, less 90 = -90 -> 270.
    let f = Fsm { cells: 1, ..fsm(vec![state(&[], vec![act(4, ops::transform::GET_VELOCITY_AS_ANGLE, f3::F_OWNER | F_UPDATE, vec![cell(0)])])]) };
    let mut run = Run::new(&[f], 1, 0);
    run.env.vel = [65536, 0];
    run.tree().step(PH_UPDATE);
    assert!(run.tree().cell(0, 0).abs() < 65536 / 8, "{}", run.tree().cell(0, 0));
    run.env.vel = [0, -65536];
    run.tree().step(PH_UPDATE);
    assert!((run.tree().cell(0, 0) - 270 * 65536).abs() < 65536 / 8, "{}", run.tree().cell(0, 0));
}

#[test]
fn get_child_count_and_get_random_child_read_the_children_the_tree_names() {
    // GetChildCount (owner) [cell0]; GetRandomChild (owner) [obj0]; both on an actor with three named children (handles 5, 6,
    // 7). The random child is Random.Range(0, 3) from the tree's generator, as RandomInt draws it.
    static CHILDREN: [(u8, [i32; 2]); 3] = [(5, [0, 0]), (6, [65536, 0]), (7, [0, 65536])];
    let build = || Fsm {
        objs: 1,
        ..fsm(vec![state(
            &[],
            vec![
                act(8, ops::object::GET_CHILD_COUNT, f3::F_OWNER, vec![cell(0)]),
                act(8, ops::object::GET_RANDOM_CHILD, f3::F_OWNER, vec![op(f3::T_OBJ, 0)]),
            ],
        )])
    };
    let mut run = Run::new(&[build()], 1, 0);
    run.env.points = CHILDREN.as_ptr();
    run.env.point_count = 3;
    run.tree().step(PH_UPDATE);
    assert_eq!(run.tree().cell(0, 0), 3);
    let draw = (psx_fx::NrLcg::step(1) >> 8) as i32;
    let want = CHILDREN[psx_math::int32::mul_shr_i32(draw, 3, 24) as usize].0;
    assert_eq!(run.tree().obj(0, 0), want);
    // With no children: a count of 0, nothing stored and no draw.
    let mut run = Run::new(&[build()], 1, 0);
    run.tree().step(PH_UPDATE);
    assert_eq!(run.tree().cell(0, 0), 0);
    assert_eq!(run.tree().obj(0, 0), NONE8);
    assert_eq!(run.tree().rng(), 1);
}

#[test]
fn get_collision2d_info_stores_the_normal_of_the_first_side_touched() {
    // GetCollision2dInfo [None x4, normal cell0..2, None, None] in the enter pass.
    let build = || Fsm {
        cells: 3,
        ..fsm(vec![state(
            &[],
            vec![act(2, ops::events::GET_COLLISION2D_INFO, 0, vec![none(), none(), none(), none(), cell(0), none(), none()])],
        )])
    };
    // The ground under the body (bit 2) pushes it up; the right wall (bit 1) sorts before it and pushes left.
    let mut run = Run::new(&[build()], 1, 0);
    run.env.contacts = 4;
    run.tree().step(PH_UPDATE);
    assert_eq!([run.tree().cell(0, 0), run.tree().cell(0, 1), run.tree().cell(0, 2)], [0, 65536, 0]);
    let mut run = Run::new(&[build()], 1, 0);
    run.env.contacts = 2 | 4;
    run.tree().step(PH_UPDATE);
    assert_eq!([run.tree().cell(0, 0), run.tree().cell(0, 1)], [-65536, 0]);
    // No contact, no collision info: the variable is left alone.
    let mut run = Run::new(&[build()], 1, 0);
    run.tree().step(PH_UPDATE);
    assert_eq!([run.tree().cell(0, 0), run.tree().cell(0, 1)], [0, 0]);
}

#[test]
fn insta_death_set_geo_drop_and_set_audio_volume_write_their_requests() {
    use hk_sim::fsm3 as k;
    // InstaDeath (owner) [direction -3]; SetGeoDrop (owner) [5, None, 9]; SetAudioVolume (owner) [0.5 (pool)].
    let mut f = fsm(vec![state(
        &[],
        vec![
            act(12, ops::combat::INSTA_DEATH, f3::F_OWNER, vec![lit(-3)]),
            act(12, ops::combat::SET_GEO_DROP, f3::F_OWNER, vec![lit(5), none(), lit(9)]),
            act(9, ops::audio::SET_AUDIO_VOLUME, f3::F_OWNER, vec![op(T_CONST, 0)]),
        ],
    )]);
    f.pool = vec![32768];
    let mut run = Run::new(&[f], 1, 0);
    assert_eq!((run.env.geo, run.env.volume), ([-1; 3], -1));
    run.tree().step(PH_UPDATE);
    assert_eq!(run.env.health & k::HEALTH_DIE, k::HEALTH_DIE);
    assert_eq!(run.env.die_dir, -1);
    assert_eq!(run.env.geo, [5, -1, 9], "None leaves the count alone");
    assert_eq!(run.env.volume, 32768);
    // A zero or positive direction reads as +1 (Mathf.Sign(0) is 1).
    let g = fsm(vec![state(&[], vec![act(12, ops::combat::INSTA_DEATH, f3::F_OWNER, vec![lit(0)])])]);
    let mut run = Run::new(&[g], 1, 0);
    run.env.die_dir = -1;
    run.tree().step(PH_UPDATE);
    assert_eq!(run.env.die_dir, 1);
}

#[test]
fn send_event_by_scale_picks_the_event_by_the_sign_of_the_scale() {
    // SendEventByScale (owner) [target 0 (self), None, None, xScale true, E1 (+), E2 (-), space 0]; E1 -> S1, E2 -> S2.
    let build = || {
        fsm(vec![
            state(
                &[(1, 1), (2, 2)],
                vec![act(0, ops::flow::SEND_EVENT_BY_SCALE, f3::F_OWNER, vec![lit(0), none(), none(), lit(1), ev(1), ev(2), lit(0)])],
            ),
            state(&[], vec![]),
            state(&[], vec![]),
        ])
    };
    let mut run = Run::new(&[build()], 3, 0);
    run.env.scale_x = 65536;
    run.tree().step(PH_UPDATE);
    assert_eq!(run.tree().state(0), 1);
    let mut run = Run::new(&[build()], 3, 0);
    run.env.scale_x = -65536;
    run.tree().step(PH_UPDATE);
    assert_eq!(run.tree().state(0), 2);
    // A scale of 0 is not above zero: the negative event.
    let mut run = Run::new(&[build()], 3, 0);
    run.env.scale_x = 0;
    run.tree().step(PH_UPDATE);
    assert_eq!(run.tree().state(0), 2);
}

#[test]
fn string_compare_takes_equal_or_not_equal_by_the_interned_ids() {
    // StringCompare [pool0, pool1, E1 (equal), E2 (not equal), bit0]: ids 4 and 4, then 4 and 5.
    let build = |b: i32| {
        let mut f = fsm(vec![
            state(
                &[(1, 1), (2, 2)],
                vec![act(0, ops::flow::STRING_COMPARE, 0, vec![op(T_CONST, 0), op(T_CONST, 1), ev(1), ev(2), bit(0)])],
            ),
            state(&[], vec![]),
            state(&[], vec![]),
        ]);
        f.pool = vec![4, b];
        f
    };
    let mut run = Run::new(&[build(4)], 3, 0);
    run.tree().step(PH_UPDATE);
    assert_eq!(run.tree().state(0), 1);
    assert!(run.tree().bit_value(0, 0));
    let mut run = Run::new(&[build(5)], 3, 0);
    run.tree().step(PH_UPDATE);
    assert_eq!(run.tree().state(0), 2);
    assert!(!run.tree().bit_value(0, 0));
}

#[test]
fn send_trigger2d_event_by_name_tells_the_tree_when_the_hero_enters_and_leaves() {
    use hk_sim::fsm3 as k;
    // Detector FSM 0 (the child's): SendTrigger2DEventByName [GameObject target (1, obj0), None, trigger 0 (enter), tag None,
    // layer None, ALERT (E1), None] and the same for leaving (2) with event E2 ("" is None: nothing). FSM 1 (the actor's)
    // takes E1 into S1. Entering the volume raises it through the queue.
    let det = Fsm {
        objs: 1,
        ..fsm(vec![state(
            &[],
            vec![
                act(2, ops::events::SEND_TRIGGER2_DEVENT_BY_NAME, F_UPDATE, vec![lit(1), op(f3::T_OBJ, 0), none(), lit(0), none(), none(), ev(1), none()]),
                act(2, ops::events::SEND_TRIGGER2_DEVENT_BY_NAME, F_UPDATE, vec![lit(1), op(f3::T_OBJ, 0), none(), lit(2), none(), none(), none(), none()]),
            ],
        )])
    };
    let actor = fsm(vec![state(&[(1, 1)], vec![]), state(&[], vec![])]);
    let mut run = Run::new(&[det, actor], 2, 4);
    run.tree().step(PH_UPDATE);
    assert_eq!(run.tree().state(1), 0);
    run.env.trigger = 2;
    run.tree().step(PH_UPDATE);
    assert_eq!(run.tree().state(1), 0, "inside is not entering");
    run.env.trigger = 1;
    run.tree().step(PH_UPDATE);
    assert_eq!(run.tree().state(1), 1, "entering reached the actor's FSM");
    // Leaving raises no event (the name is empty) and the sender stays active.
    run.env.trigger = 4;
    run.tree().step(PH_UPDATE);
    assert_eq!(run.tree().state(0), 0);
    assert_eq!(k::PH_UPDATE, 1);
}

#[test]
fn get_fsm_float_reads_a_float_of_another_fsm_of_the_tree() {
    // FSM 0: GetFsmFloat (owner) [FSM 1, cell 1, store cell0]; a pair outside the tree (255) stores nothing; FSM 1's cell 1 holds 6.
    let a = Fsm {
        cells: 2,
        ..fsm(vec![state(
            &[],
            vec![
                act(2, ops::events::GET_FSM_FLOAT, f3::F_OWNER, vec![lit(255), lit(0), cell(1)]),
                act(2, ops::events::GET_FSM_FLOAT, f3::F_OWNER, vec![lit(1), lit(1), cell(0)]),
            ],
        )])
    };
    let b = Fsm { cells: 2, ..fsm(vec![state(&[], vec![])]) };
    let mut run = Run::new(&[a, b], 1, 0);
    run.tree().set_cell(1, 1, 6 * 65536);
    run.tree().step(PH_UPDATE);
    assert_eq!(run.tree().cell(0, 0), 6 * 65536);
    assert_eq!(run.tree().cell(0, 1), 0);
}

#[test]
fn fling_objects_from_global_pool_vel_draws_its_velocity_per_axis() {
    // FlingObjectsFromGlobalPoolVel [obj0, None, None, 2, 2, x 1..4 (pool), y 15..20, variation 0, 0]: the same count draw and
    // four draws an object as the heading form, the velocity as drawn.
    let mut f = Fsm {
        objs: 1,
        ..fsm(vec![state(
            &[],
            vec![act(
                8,
                ops::object::FLING_OBJECTS_FROM_GLOBAL_POOL_VEL,
                0,
                vec![op(f3::T_OBJ, 0), none(), none(), lit(2), lit(2), op(T_CONST, 0), lit(4), lit(15), lit(20), lit(0), lit(0)],
            )],
        )])
    };
    f.pool = vec![65536];
    let mut run = Run::new(&[f], 1, 0);
    run.tree().step(PH_UPDATE);
    let fl = run.env.fling;
    assert!(fl.cartesian);
    assert_eq!((fl.object, fl.count), (0, 2));
    assert_eq!((fl.speed, fl.angle), ([65536, 4 * 65536], [15 * 65536, 20 * 65536]));
    let o = fl.object(1);
    assert!((65536..=4 * 65536).contains(&o.vel[0]) && (15 * 65536..=20 * 65536).contains(&o.vel[1]), "{o:?}");
    // The tree's generator moved past the two objects' draws: the count draw plus eight.
    let mut rng = 1;
    for _ in 0..1 + 2 * 4 {
        rng = psx_fx::NrLcg::step(rng);
    }
    assert_eq!(run.tree().rng(), rng);
}

#[test]
fn the_round_five_action_types_have_arities() {
    use hk_format::fsm3::ops::{arity, known};
    for (family, op, n) in [
        (0u8, ops::flow::SEND_EVENT_BY_SCALE, 8usize),
        (0, ops::flow::STRING_COMPARE, 5),
        (2, ops::events::GET_COLLISION2D_INFO, 7),
        (2, ops::events::GET_FSM_FLOAT, 4),
        (2, ops::events::SEND_TRIGGER2_DEVENT_BY_NAME, 8),
        (8, ops::object::FLING_OBJECTS_FROM_GLOBAL_POOL_VEL, 11),
        (8, ops::object::GET_CHILD_COUNT, 2),
        (8, ops::object::GET_RANDOM_CHILD, 2),
        (9, ops::audio::SET_AUDIO_VOLUME, 2),
        (12, ops::combat::INSTA_DEATH, 2),
        (12, ops::combat::SET_GEO_DROP, 4),
    ] {
        assert!(known(family, op), "family {family} op {op}");
        assert_eq!(arity(family, op, 0), n);
    }
}

#[test]
fn the_cage_tag_finds_the_cage_and_a_drawn_child_takes_orders() {
    // The Hatcher's Initiate, Hatched Max Check and Fire in one state: FindGameObject [name "", tag INLINE 2 (the cooker's
    // "Extra Tag"), obj0]; GetChildCount [obj0, cell0]; GetRandomChild [obj0, obj1]; SetPosition [obj1, None, x 3, y -1, None,
    // space]; SendEventByName [GameObject, obj1, None, E1, 0]; SetVelocity2d [obj1, None, None, y -5]. The cage holds
    // children 1, 4 and 6 (a bit each).
    let f = Fsm {
        objs: 2,
        ..fsm(vec![state(
            &[],
            vec![
                act(8, ops::object::FIND_GAME_OBJECT, 0, vec![op(T_CONST, 0), lit(2), op(f3::T_OBJ, 0)]),
                act(8, ops::object::GET_CHILD_COUNT, 0, vec![op(f3::T_OBJ, 0), cell(0)]),
                act(8, ops::object::GET_RANDOM_CHILD, 0, vec![op(f3::T_OBJ, 0), op(f3::T_OBJ, 1)]),
                act(4, ops::transform::SET_POSITION, 0, vec![op(f3::T_OBJ, 1), none(), lit(3), lit(-1), none(), lit(0)]),
                act(2, ops::events::SEND_EVENT_BY_NAME, 0, vec![lit(1), op(f3::T_OBJ, 1), none(), ev(1), lit(0)]),
                act(4, ops::transform::SET_VELOCITY2D, 0, vec![op(f3::T_OBJ, 1), none(), none(), lit(-5)]),
            ],
        )])
    };
    let mut f = f;
    f.pool = vec![0];
    let mut run = Run::new(&[f], 2, 1);
    run.env.cage = 1 << 1 | 1 << 4 | 1 << 6;
    run.env.pos = [7 << 16, 9 << 16, 0];
    run.tree().step(PH_UPDATE);
    assert_eq!(run.tree().obj(0, 0), f3::ENT_CAGE);
    assert_eq!(run.tree().cell(0, 0), 3);
    let draw = (psx_fx::NrLcg::step(1) >> 8) as i32;
    let k = psx_math::int32::mul_shr_i32(draw, 3, 24) as usize;
    let child = f3::ENT_CAGE_CHILD + [1, 4, 6][k];
    assert_eq!(run.tree().obj(0, 1), child);
    let o = run.env.order;
    assert_eq!((o.handle, o.event), (child, 1));
    assert_eq!(o.set, hk_sim::fsm3::ORDER_POS_X | hk_sim::fsm3::ORDER_POS_Y | hk_sim::fsm3::ORDER_VEL_Y);
    assert_eq!((o.pos, o.vel[1]), ([3 << 16, -(1 << 16)], -5 << 16));
    // The actor itself did not move, and the event did not reach its own FSM.
    assert_eq!(run.env.pos, [7 << 16, 9 << 16, 0]);
    assert_eq!(run.tree().state(0), 0);
}

#[test]
fn set_velocity2d_takes_its_vector_then_its_components_and_set_damage_hero_amount_finishes() {
    // SetVelocity2d (owner) [vector pool[0..2] = (2, 3), x None, y -1]: the vector, then y (DoSetVelocity, IL);
    // SetDamageHeroAmount (owner) [2].
    let mut f = fsm(vec![
        state(
            &[(FINISHED, 1)],
            vec![
                act(4, ops::transform::SET_VELOCITY2D, f3::F_OWNER, vec![op(T_CONST, 0), none(), lit(-1)]),
                act(12, ops::combat::SET_DAMAGE_HERO_AMOUNT, f3::F_OWNER, vec![lit(2)]),
            ],
        ),
        state(&[], vec![]),
    ]);
    f.pool = vec![2 << 16, 3 << 16];
    let mut run = Run::new(&[f], 1, 0);
    run.env.vel = [9, 9];
    run.tree().step(PH_UPDATE);
    run.tree().step(PH_UPDATE);
    assert_eq!(run.env.vel, [2 << 16, -(1 << 16)]);
    assert_eq!(run.env.damage_hero, 2);
    assert_eq!(run.tree().state(0), 1);
}

#[test]
fn goto_previous_state_loops_back_and_int_switch_picks_the_equal_entry() {
    // The Moss Charger's Line Loop: S0 [IntAdd cell0 + 1, IntCompare cell0 > 2 -> E1]; FINISHED -> S1, which is
    // GotoPreviousState (back to S0). E1 -> S2: IntSwitch [cell0, [1, 3], [E2, E3]] raises E3 -> S3.
    let f = fsm(vec![
        state(
            &[(FINISHED, 1), (1, 2)],
            vec![
                act(1, ops::math::INT_ADD, 0, vec![cell(0), lit(1)]),
                act(0, ops::flow::INT_COMPARE, 0, vec![cell(0), lit(2), none(), none(), ev(1)]),
            ],
        ),
        state(&[], vec![act(0, ops::flow::GOTO_PREVIOUS_STATE, 0, vec![])]),
        state(&[(2, 0), (3, 3)], vec![act(0, ops::flow::INT_SWITCH, 0, vec![cell(0), op(f3::T_ARRAY, 0), op(f3::T_ARRAY, 3)])]),
        state(&[], vec![]),
    ]);
    let mut f = f;
    f.arrays = vec![2, lit(1), lit(3), 2, ev(2), ev(3)];
    let mut run = Run::new(&[f], 4, 0);
    run.tree().step(PH_UPDATE);
    assert_eq!(run.tree().cell(0, 0), 3, "three visits of S0, two of them by GotoPreviousState");
    assert_eq!(run.tree().state(0), 3, "IntSwitch matched 3, its second entry");
    assert_eq!(run.tree().previous(0), 2);
}

#[test]
fn accelerate_velocity_float_divide_bounds_box_collider_and_sprite_color() {
    use hk_sim::fsm3 as k;
    // BoundsBoxCollider [obj, None, cell0, None]; FloatDivide [cell0, 2]; FloatOperator [cell0, 1, Subtract, cell1];
    // Tk2dSpriteSetColor (owner) [color, false];
    // AccelerateVelocity (owner, fixed) [x 0.5, None, max 1, None].
    let mut f = fsm(vec![state(
        &[],
        vec![
            act(6, ops::raycast::BOUNDS_BOX_COLLIDER, 0, vec![op(f3::T_OBJ, 0), none(), cell(0), none()]),
            act(1, ops::math::FLOAT_DIVIDE, 0, vec![cell(0), lit(2)]),
            act(1, ops::math::FLOAT_OPERATOR, 0, vec![cell(0), lit(1), lit(1), cell(1)]),
            act(7, ops::animation::TK2D_SPRITE_SET_COLOR, f3::F_OWNER, vec![op(T_CONST, 0), lit(0)]),
            act(4, ops::transform::ACCELERATE_VELOCITY, f3::F_OWNER | f3::F_FIXED, vec![op(T_CONST, 1), none(), lit(1), none()]),
        ],
    )]);
    f.objs = 1;
    f.cells = 2;
    f.pool = vec![0, 32768];
    let mut run = Run::new(&[f], 1, 0);
    run.env.bounds = [9 << 16, 3 << 16];
    run.env.vel = [0, -(2 << 16)];
    run.tree().step(PH_UPDATE);
    assert_eq!(run.tree().cell(0, 0), 9 << 15, "half the width");
    assert_eq!(run.tree().cell(0, 1), 7 << 15, "FloatOperator Subtract: 4.5 - 1");
    assert_eq!(run.env.vel, [0, -(2 << 16)], "no fixed step yet");
    run.tree().step(k::PH_FIXED);
    assert_eq!(run.env.vel, [32768, -(2 << 16)], "y is None: untouched");
    run.tree().step(k::PH_FIXED);
    run.tree().step(k::PH_FIXED);
    assert_eq!(run.env.vel[0], 65536, "clamped to the max");
    assert_ne!(run.env.dirty & k::DIRTY_VEL_X, 0);
    assert_eq!(run.env.dirty & k::DIRTY_VEL_Y, 0);
}

#[test]
fn renderer_collider_body_audio_stop_recoil_and_message_requests() {
    use hk_sim::fsm3 as k;
    // All on the owner: SetMeshRenderer [false]; SetCollider [true]; SetIsKinematic2d [true]; SetGravity2dScale [1.5];
    // AudioStop []; SetRecoilSpeed [0]; SendMessage [0, 1, "SetActive" (string 9), 0]; SetIntValue [cell0, 4];
    // IntAddV2 [cell0, -1]; and on another object SetMeshRenderer [true], which this tier drops.
    let mut f = fsm(vec![state(
        &[],
        vec![
            act(7, ops::animation::SET_MESH_RENDERER, f3::F_OWNER, vec![lit(0)]),
            act(11, ops::collider::SET_COLLIDER, f3::F_OWNER, vec![lit(1)]),
            act(4, ops::transform::SET_IS_KINEMATIC2D, f3::F_OWNER, vec![lit(1)]),
            act(4, ops::transform::SET_GRAVITY2D_SCALE, f3::F_OWNER, vec![op(T_CONST, 0)]),
            act(9, ops::audio::AUDIO_STOP, f3::F_OWNER, vec![]),
            act(12, ops::combat::SET_RECOIL_SPEED, f3::F_OWNER, vec![lit(0)]),
            act(2, ops::events::SEND_MESSAGE, f3::F_OWNER, vec![lit(0), lit(1), lit(9), lit(0)]),
            act(1, ops::math::SET_INT_VALUE, 0, vec![cell(0), lit(4)]),
            act(1, ops::math::INT_ADD_V2, 0, vec![cell(0), lit(-1)]),
            act(7, ops::animation::SET_MESH_RENDERER, 0, vec![op(f3::T_OBJ, 0), lit(1)]),
        ],
    )]);
    f.objs = 1;
    f.pool = vec![98304];
    let mut run = Run::new(&[f], 1, 0);
    assert_eq!(run.env.gravity, k::UNWRITTEN);
    run.env.recoil_speed = 7;
    run.tree().step(PH_UPDATE);
    let sw = run.env.switches;
    assert_eq!(sw & (k::SW_MESH | k::SW_MESH_ON), k::SW_MESH, "renderer off; the other object's is not the actor's");
    assert_eq!(sw & (k::SW_COLLIDER | k::SW_COLLIDER_ON), k::SW_COLLIDER | k::SW_COLLIDER_ON);
    assert_eq!(sw & (k::SW_KINEMATIC | k::SW_KINEMATIC_ON), k::SW_KINEMATIC | k::SW_KINEMATIC_ON);
    assert_ne!(sw & k::SW_AUDIO_STOP, 0);
    assert_eq!(run.env.gravity, 98304);
    assert_eq!((run.env.recoil & k::RECOIL_SPEED, run.env.recoil_speed), (k::RECOIL_SPEED, 0));
    assert_eq!(run.env.message, (9, 0));
    assert_eq!(run.tree().cell(0, 0), 3);
}

#[test]
fn audio_player_one_shot_single_draws_its_pitch_only_when_it_plays() {
    use hk_sim::fsm3 as k;
    // [audioPlayer obj0, spawnPoint obj1, clip 5, pitch 0.9..1.1, volume 1, delay 0, store None]: obj1 unset plays nothing
    // and draws nothing; set (GetOwner), the clip plays and one draw is taken.
    let shot = || act(9, ops::audio::AUDIO_PLAYER_ONE_SHOT_SINGLE, 0, vec![op(f3::T_OBJ, 0), op(f3::T_OBJ, 1), lit(5), op(T_CONST, 0), op(T_CONST, 1), lit(1), lit(0), none()]);
    let mut f = fsm(vec![
        state(&[(FINISHED, 1)], vec![shot()]),
        state(&[], vec![act(8, ops::object::GET_OWNER, 0, vec![op(f3::T_OBJ, 1)]), shot()]),
    ]);
    f.objs = 2;
    f.pool = vec![58982, 72090];
    let mut run = Run::new(&[f], 1, 0);
    let before = run.tree().rng();
    run.tree().step(PH_UPDATE);
    assert_eq!(run.tree().state(0), 1);
    assert_eq!(run.env.one_shot, 5);
    assert_ne!(run.env.sound & k::SOUND_ONE_SHOT, 0);
    assert_eq!(run.tree().rng(), psx_fx::NrLcg::step(before), "one draw, by the second state's action only");
}

#[test]
fn call_method_proper_answers_the_attack_direction_and_requests_the_rest() {
    use hk_sim::fsm3 as k;
    // CallMethodProper (owner) [HealthManager, GetAttackDirection (code 1), [], cell0]; then [HeroController,
    // RelinquishControl (code 2), [], None] on obj0.
    let mut f = fsm(vec![state(
        &[],
        vec![
            act(2, ops::events::CALL_METHOD_PROPER, f3::F_OWNER, vec![lit(0), lit(1), op(f3::T_ARRAY, 0), cell(0)]),
            act(2, ops::events::CALL_METHOD_PROPER, 0, vec![op(f3::T_OBJ, 0), lit(0), lit(2), op(f3::T_ARRAY, 0), none()]),
        ],
    )]);
    f.objs = 1;
    f.arrays = vec![0];
    let mut run = Run::new(&[f], 1, 0);
    run.env.attack_direction = 3;
    run.tree().step(PH_UPDATE);
    assert_eq!(run.tree().cell(0, 0), 3);
    assert_eq!(run.env.call.0, k::CALL_RELINQUISH_CONTROL);
}

#[test]
fn rotate_turns_the_actor_once_or_every_update() {
    use hk_sim::fsm3 as k;
    // S0: Rotate (owner) [vector None, x None, y None, z 30, space 1, perSecond 0] finishes on entry; FINISHED -> S1:
    // Rotate (owner, everyFrame) [.., z -90 ..] waits for the update and turns each one.
    let rot = |z: i32, flags: u8| act(4, ops::transform::ROTATE, f3::F_OWNER | flags, vec![none(), none(), none(), lit(z), lit(1), lit(0)]);
    let f = fsm(vec![state(&[(FINISHED, 1)], vec![rot(30, 0)]), state(&[], vec![rot(-90, F_UPDATE)])]);
    let mut run = Run::new(&[f], 1, 0);
    run.tree().step(PH_UPDATE);
    assert_eq!(run.tree().state(0), 1);
    let first = run.env.rotation;
    assert_eq!(first, 300 << 16, "30 on S0's entry, then S1's first update turns it by -90 (wrapped)");
    run.tree().step(PH_UPDATE);
    assert_eq!(run.env.rotation, 210 << 16, "every update, never finishing");
    run.tree().step(k::PH_FIXED);
    assert_eq!(run.env.rotation, 210 << 16, "not in the fixed pass");
}

#[test]
fn acid_flyer_tween_sets_its_vector_then_moves_by_it_at_its_speed() {
    const U: i32 = 1 << 16;
    // The Acid Flyer's Tween FSM, cut down: SetVector3Value [cell0..2 <- (0, 3, 0)], then iTweenMoveBy (owner) [id, cell0..2,
    // time, delay 0, speed 6, easeInOutSine (14), loop 0, space 0, orientToPath 0, lookAtObject, lookAtVector, lookTime 0,
    // axis 0, startEvent, finishEvent E1, realTime 0, stopOnExit 1, loopDontFinish 1, scratch 0], then E1 -> state 2.
    let tween = vec![
        none(),
        cell(0),
        none(),
        lit(0),
        op(T_CONST, 3),
        lit(14),
        lit(0),
        lit(0),
        lit(0),
        none(),
        none(),
        lit(0),
        lit(0),
        none(),
        ev(1),
        lit(0),
        lit(1),
        lit(1),
        lit(0),
    ];
    let mut f = Fsm {
        cells: 3,
        scratch: 24,
        ..fsm(vec![
            state(&[(0, 1)], vec![act(1, ops::math::SET_VECTOR3_VALUE, 0, vec![cell(0), op(T_CONST, 0)])]),
            state(&[(1, 2)], vec![act(4, ops::transform::I_TWEEN_MOVE_BY, f3::F_OWNER | F_UPDATE, tween)]),
            state(&[], vec![]),
        ])
    };
    f.pool = vec![0, 3 * U, 0, 6 * U];
    let mut run = Run::new(&[f], 2, 0);
    run.env.pos = [10 * U, 20 * U, 0];
    run.tree().step(PH_UPDATE);
    assert_eq!(run.tree().state(0), 1, "SetVector3Value finishes on entry");
    assert_eq!((run.tree().cell(0, 0), run.tree().cell(0, 1), run.tree().cell(0, 2)), (0, 3 * U, 0));
    let mut steps = 0;
    let mut saw_half = false;
    while run.tree().state(0) == 1 && steps < 60 {
        run.tree().step(PH_UPDATE);
        let y = run.env.pos[1] - 20 * U;
        saw_half |= (y - 3 * U / 2).abs() < U / 16;
        if steps == 5 {
            // Something else moves the actor mid-tween: iTween translates, so the push stays.
            run.env.pos[0] += 2 * U;
        }
        steps += 1;
    }
    assert!(saw_half, "easeInOutSine passes half the way at half time");
    assert!((30..=32).contains(&steps), "3 units at 6 a second is 0.5 s of ticks, then the finish event ({steps})");
    assert_eq!(run.env.pos, [12 * U, 23 * U, 0], "the whole vector is applied and the push composes");
}

#[test]
fn spawn_position_and_rotation_overrides_ride_with_the_request() {
    use hk_sim::fsm3 as k;
    const U: i32 = 1 << 16;
    // The Mosquito's SpawnObjectFromGlobalPool [prefab, point obj 0, position None, rotation cell 0..2 (0, 0, 30), store obj 1].
    let mut f = Fsm {
        objs: 2,
        cells: 3,
        ..fsm(vec![state(
            &[(0, 1)],
            vec![
                act(1, ops::math::SET_VECTOR3_VALUE, 0, vec![cell(0), op(T_CONST, 0)]),
                act(8, ops::object::SPAWN_OBJECT_FROM_GLOBAL_POOL, 0, vec![none(), op(f3::T_OBJ, 0), none(), cell(0), op(f3::T_OBJ, 1)]),
            ],
        ), state(&[], vec![])])
    };
    f.pool = vec![0, 0, 30 * U];
    let mut run = Run::new(&[f], 2, 0);
    run.tree().step(PH_UPDATE);
    let s = run.env.spawn;
    assert_eq!((s.count, s.how, s.rotation, s.place), (1, k::SPAWN_TURNED, 30 * U, [0, 0]));
    assert_eq!(run.tree().obj(0, 1), k::ENT_SPAWNED, "the store takes the made object");

    // The Dream Dialogue's CreateObject [prefab, no point, position (2, 5, 0), no rotation, no store]: a world position, and
    // nothing stored.
    let mut f = Fsm {
        objs: 1,
        ..fsm(vec![state(&[], vec![act(8, ops::object::CREATE_OBJECT, 0, vec![none(), none(), op(T_CONST, 0), none(), none(), lit(0), lit(0)])])])
    };
    f.pool = vec![2 * U, 5 * U, 0];
    let mut run = Run::new(&[f], 1, 0);
    run.tree().step(PH_UPDATE);
    let s = run.env.spawn;
    assert_eq!((s.count, s.how, s.place), (1, k::SPAWN_NO_POINT, [2 * U, 5 * U]));
}

#[test]
fn collision_sides_probed_on_another_layer_find_no_terrain_contact() {
    // The Roller's pair: CheckCollisionSide [.., right E1, .., otherLayer 1, Enemies (11), ignoreTriggers 1] does not hear a
    // terrain contact; [.., left E2, otherLayer 0, 0, ignoreTriggers 1] does.
    let side = |right: u16, left: u16, other: i32, layer: i32| {
        act(5, ops::ai::CHECK_COLLISION_SIDE, 0, vec![none(), none(), none(), none(), none(), right, none(), left, lit(other), lit(layer), lit(1)])
    };
    let f = fsm(vec![
        state(&[(1, 1), (2, 2)], vec![side(ev(1), none(), 1, 11), side(none(), ev(2), 0, 0)]),
        state(&[], vec![]),
        state(&[], vec![]),
    ]);
    let mut run = Run::new(&[f], 3, 0);
    run.tree().step(PH_UPDATE);
    run.env.contacts = 2 | 8;
    run.tree().step(hk_sim::fsm3::PH_COLLISION_STAY);
    assert_eq!(run.tree().state(0), 2, "the Enemies probe hears nothing; the terrain probe hears the left side");
}

#[test]
fn cached_fsm_bases_preserve_offsets_across_the_byte_boundary() {
    // Two headers and three queue slots put the first cell at 28. The first
    // FSM also needs a bit byte rounded to a word before the next region.
    for cells in [247u16, 248, 249] {
        let mut first = fsm(vec![state(&[], vec![])]);
        first.cells = cells;
        let mut run = Run::new(&[first, fsm(vec![state(&[], vec![])])], 1, 3);
        let second = 28 + usize::from(cells) * 4 + 4;
        let offset = run.mem[6].to_ne_bytes()[3];
        assert_eq!(offset, u8::try_from(second / 4).unwrap_or(0));
        // SAFETY: Run::new initialized the block for this exact bank.
        let block = unsafe { hk_sim::fsm3::Block::new(Bank::from_verified(run.bank), run.mem.as_mut_ptr().cast()) };
        block.set_cell(0, 0, 17);
        block.set_cell(1, 0, 23);
        assert_eq!(run.mem[second / 4], 23);
        // A block without a cached base must give the same results.
        run.mem[6] &= u32::from_ne_bytes([255, 255, 255, 0]);
        let block = unsafe { hk_sim::fsm3::Block::new(Bank::from_verified(run.bank), run.mem.as_mut_ptr().cast()) };
        assert_eq!(block.cell(1, 0), 23);
        assert_eq!(block.cell(0, 0), 17);
        assert_eq!(run.tree().state(0), 0);
    }
}
