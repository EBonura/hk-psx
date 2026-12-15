//! HKFSM03 family 0: flow and comparison actions.
use crate::fsm3::{r_event, r_stateless, r_with, Ctx, PH_UPDATE, R_CONT, R_FIN, R_PREV};
use hk_format::fsm3::{ops::flow, NONE8};

#[inline(never)]
pub fn entry(c: &mut Ctx<'_, '_>, op: u8) -> u16 {
    if op == flow::BOOL_TEST {
        bool_test(c)
    } else if op == flow::FLOAT_COMPARE {
        float_compare(c)
    } else if op == flow::FLOAT_SWITCH {
        float_switch(c)
    } else if op == flow::INT_SWITCH {
        int_switch(c)
    } else if op == flow::GOTO_PREVIOUS_STATE {
        // GotoPreviousState []: back to the state the FSM came from, then finish (OnEnter, IL).
        R_PREV | R_FIN
    } else if op == flow::INT_COMPARE {
        int_compare(c)
    } else if op == flow::PLAYER_DATA_BOOL_TEST {
        // PlayerDataBoolTest [gameObject?, field slot, isTrue, isFalse]
        let b = c.skip();
        let e = if c.pd_read() != 0 { c.event(b + 1) } else { c.event(b + 2) };
        r_with(r_stateless(c.flags) & R_FIN != 0, e)
    } else if op == flow::BOOL_ALL_TRUE {
        bool_all_true(c)
    } else if op == flow::FLOAT_TEST_TO_BOOL {
        // FloatTestToBool [float1, float2, tolerance, equalBool, lessThanBool, greaterThanBool]: each bool that is set takes
        // its comparison (a None one is skipped by the store).
        let (x, y, tolerance) = (c.fixed(0), c.fixed(1), c.fixed(2));
        c.set_bit(3, x.abs_diff(y) <= tolerance as u32);
        c.set_bit(4, x < y);
        c.set_bit(5, x > y);
        r_stateless(c.flags)
    } else if op == flow::BOOL_TEST_MULTI {
        bool_test_multi(c)
    } else if op == flow::GAME_OBJECT_IS_NULL {
        // GameObjectIsNull [gameObject, isNull, isNotNull, storeResult]
        let null = c.obj(0) == NONE8;
        c.set_bit(3, null);
        let e = if null { c.event(1) } else { c.event(2) };
        r_with(r_stateless(c.flags) & R_FIN != 0, e)
    } else if op == flow::SEND_RANDOM_EVENT {
        send_random_event(c)
    } else if op == flow::SEND_EVENT_BY_SCALE {
        send_event_by_scale(c)
    } else if op == flow::STRING_COMPARE {
        // StringCompare [stringVariable, compareTo, equalEvent, notEqualEvent, storeResult]: the cook admits constants only
        // (a string variable no action writes is folded to its text), and the cook's strings are interned, so two equal
        // texts are one id. An unset side does nothing. Finished unless every frame.
        if c.is_none(0) || c.is_none(1) {
            return r_stateless(c.flags);
        }
        let same = c.int(0) == c.int(1);
        c.set_bit(4, same);
        r_with(r_stateless(c.flags) & R_FIN != 0, if same { c.event(2) } else { c.event(3) })
    } else if op == flow::NEXT_FRAME_EVENT {
        // NextFrameEvent [event]: finishes on its first update, not on enter, raising the event then.
        if c.phase == PH_UPDATE {
            r_with(true, c.event(0))
        } else {
            R_CONT
        }
    } else {
        R_CONT
    }
}

/// BoolTest [variable, isTrue, isFalse]: raise one by the variable. Finished unless it runs every frame.
#[inline(never)]
fn bool_test(c: &mut Ctx<'_, '_>) -> u16 {
    let e = if c.bit(0) { c.event(1) } else { c.event(2) };
    r_with(r_stateless(c.flags) & R_FIN != 0, e)
}

/// FloatCompare [float1, float2, tolerance, equal, lessThan, greaterThan].
#[inline(never)]
fn float_compare(c: &mut Ctx<'_, '_>) -> u16 {
    let (x, y, tolerance) = (c.fixed(0), c.fixed(1), c.fixed(2));
    let e = if x.abs_diff(y) <= tolerance as u32 {
        c.event(3)
    } else if x < y {
        c.event(4)
    } else {
        c.event(5)
    };
    r_with(r_stateless(c.flags) & R_FIN != 0, e)
}

/// IntCompare [integer1, integer2, equal, lessThan, greaterThan].
#[inline(never)]
fn int_compare(c: &mut Ctx<'_, '_>) -> u16 {
    let (x, y) = (c.int(0), c.int(1));
    let e = if x == y {
        c.event(2)
    } else if x < y {
        c.event(3)
    } else {
        c.event(4)
    };
    r_with(r_stateless(c.flags) & R_FIN != 0, e)
}

/// FloatSwitch [value, lessThan[], sendEvent[]]: the first threshold above the value picks the event.
#[inline(never)]
fn float_switch(c: &mut Ctx<'_, '_>) -> u16 {
    let v = c.fixed(0);
    let (n, limits) = c.array(1);
    let (_, events) = c.array(2);
    let mut e = NONE8;
    for i in 0..n {
        let w = c.array_word(limits, i);
        if v < c.value_of(w, true) {
            let w = c.array_word(events, i);
            e = c.event_of(w);
            break;
        }
    }
    r_with(r_stateless(c.flags) & R_FIN != 0, e)
}

/// IntSwitch [intVariable, compareTo[], sendEvent[]]: the event of the first entry equal to the variable; a None variable
/// raises nothing (DoIntSwitch, IL).
#[inline(never)]
fn int_switch(c: &mut Ctx<'_, '_>) -> u16 {
    let mut e = NONE8;
    if !c.is_none(0) {
        let v = c.int(0);
        let (n, values) = c.array(1);
        let (_, events) = c.array(2);
        for i in 0..n {
            let w = c.array_word(values, i);
            if v == c.value_of(w, false) {
                let w = c.array_word(events, i);
                e = c.event_of(w);
                break;
            }
        }
    }
    r_with(r_stateless(c.flags) & R_FIN != 0, e)
}

/// BoolAllTrue [variables[], trueEvent, falseEvent]: an empty list raises nothing.
#[inline(never)]
fn bool_all_true(c: &mut Ctx<'_, '_>) -> u16 {
    let (n, first) = c.array(0);
    let mut all = n != 0;
    for i in 0..n {
        let w = c.array_word(first, i);
        if !c.bit_of(w) {
            all = false;
            break;
        }
    }
    let e = if n == 0 {
        NONE8
    } else if all {
        c.event(1)
    } else {
        c.event(2)
    };
    let _ = r_event;
    r_with(r_stateless(c.flags) & R_FIN != 0, e)
}

/// SendRandomEvent [events[], weights[], delay]: one weighted event, raised at once under a millisecond of delay (the
/// original's `Fsm.Event`), else queued for that long. An empty list or a draw that falls through finishes with no event.
#[inline(never)]
fn send_random_event(c: &mut Ctx<'_, '_>) -> u16 {
    let (n, events) = c.array(0);
    let (_, weights) = c.array(1);
    if n == 0 {
        return R_FIN;
    }
    let Some(i) = c.weighted_index(weights, n) else { return R_FIN };
    let ev = c.event_of(c.array_word(events, i));
    let delay = c.fixed(2);
    // 0.001 s is 65.5 in Q16.16.
    if delay < 66 {
        r_with(true, ev)
    } else {
        // The original finishes when the delayed event has gone out; the light queue does not report that, so it
        // finishes now (as the boss tier does).
        let f = c.f;
        c.send(ev, f, ((delay * 60 + 32768) >> 16) as u16);
        R_FIN
    }
}

/// BoolTestMulti [boolVariables[], boolStates[], trueEvent, falseEvent, storeResult]: whether every variable equals its
/// state; two lists of different lengths, or an empty one, do nothing.
#[inline(never)]
fn bool_test_multi(c: &mut Ctx<'_, '_>) -> u16 {
    let (n, vars) = c.array(0);
    let (m, states) = c.array(1);
    if n == 0 || n != m {
        return r_stateless(c.flags);
    }
    let mut all = true;
    for i in 0..n {
        if c.bit_of(c.array_word(vars, i)) != c.bit_of(c.array_word(states, i)) {
            all = false;
            break;
        }
    }
    c.set_bit(4, all);
    r_with(r_stateless(c.flags) & R_FIN != 0, if all { c.event(2) } else { c.event(3) })
}

/// SendEventByScale [gameObject, eventTarget (3 operands), xScale, positiveEvent, negativeEvent, space]: the event for the
/// sign of the object's scale on x (or y), raised on the FSM itself (the cook admits the Self event target). The tier keeps
/// the actor's x scale and reads every other scale as 1 (as GetScale does); the actor is a root, so `space` makes no
/// difference. A scale of 0 takes the negative event, as the original's `<= 0` test does. It always finishes.
#[inline(never)]
fn send_event_by_scale(c: &mut Ctx<'_, '_>) -> u16 {
    let b = c.skip();
    let scale = if c.bit(b + 3) && c.target() == hk_format::fsm3::ENT_SELF { c.env().scale_x } else { crate::ONE };
    r_with(true, if scale > 0 { c.event(b + 4) } else { c.event(b + 5) })
}
