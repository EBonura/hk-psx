//! HKFSM03 family 2: events and messaging.
use crate::fsm3::{r_event, r_stateless, Ctx, R_CONT};
use hk_format::fsm3::{ops::events, NONE8};

#[inline(never)]
pub fn entry(c: &mut Ctx<'_, '_>, op: u8) -> u16 {
    if op == events::SEND_EVENT_BY_NAME {
        // SendEventByName [target, gameObject, fsmName, event, delay]: to the actor's FSMs, now or after
        // `delay` seconds. The cook admits only the owner-and-children target.
        let delay = c.fixed(4);
        let ticks = ((delay * 60 + 32768) >> 16) as u16;
        let ev = c.event(3);
        c.send(ev, NONE8, ticks);
        r_stateless(c.flags)
    } else if op == events::SET_FSM_BOOL {
        // SetFsmBool [gameObject?, fsm index, variable slot, setValue] (the cooker resolved the names in the tree): another FSM
        // of the tree takes the value. A pair outside the tree (index 255) is not this tier's. Finished unless every frame.
        let b = c.skip();
        let (f, slot, v) = (c.int(b), c.int(b + 1), c.bit(b + 2));
        if f >= 0 && (f as u8) < c.t.bank.fsm_count() {
            c.t.set_bit(f as u8, slot as usize, v);
        }
        r_stateless(c.flags)
    } else if op == events::GET_COMPONENT {
        // GetComponent [gameObject, storeComponent]: the component of the object variable's type. The tier's objects are the
        // actor's own components, which the cook checked are there (the family's required components), so the variable takes a
        // handle that is not null; another object has none of them.
        let b = c.skip();
        let found = c.target() == hk_format::fsm3::ENT_SELF;
        if found {
            c.set(b, 1);
        }
        r_stateless(c.flags)
    } else if op == events::TRIGGER2D_EVENT {
        // Trigger2dEvent [triggerType, gameObject, collideTag, sendEvent, store]: the hero entering (0),
        // inside (1) or leaving (2) the owner's trigger volume, as the actor says this tick. It stays active.
        let kind = c.int(0) as u8 & 3;
        let f = c.f;
        let e = c.env();
        if (f >= 8 || (e.trigger_fsms >> f) & 1 != 0) && e.trigger & (1 << kind) != 0 {
            return r_event(c.event(3));
        }
        R_CONT
    } else {
        R_CONT
    }
}
