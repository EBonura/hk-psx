//! HKFSM03 family 2: events and messaging.
use crate::fsm3::{r_event, r_stateless, Ctx, PH_ENTER, R_CONT};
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
    } else if op == events::TRIGGER2D_EVENT_LAYER {
        // Trigger2dEventLayer [trigger, collideTag, collideLayer, sendEvent, storeCollider]: entering (0), inside (1) or leaving
        // (2) the owner's trigger volume, by a collider of the tag (the cooker's: None any, 1 the hero's body, 2 the nail's
        // slash, 3 nothing this tier has) on the layer (None any; Terrain, 8, the room's edges against the volume of
        // `Env::terrain_fsm`; the cook refuses another). It stays active.
        let kind = c.int(0) as u8 & 3;
        let f = c.f;
        let (none, terrain_layer) = (c.is_none(1), c.int(2) == 8 && !c.is_none(2));
        let tag = c.int(1);
        let e = c.env();
        let mine = f >= 8 || (e.trigger_fsms >> f) & 1 != 0;
        let bits = if terrain_layer {
            if none && e.terrain_fsm == f {
                e.terrain_touch
            } else {
                0
            }
        } else {
            let any = (e.trigger | e.nail) & if mine { 0xff } else { 0 };
            match (none, tag) {
                (true, _) => any | if e.terrain_fsm == f { e.terrain_touch } else { 0 },
                (false, 1) if mine => e.trigger,
                (false, 2) if mine => e.nail,
                _ => 0,
            }
        };
        // The callbacks (OnTriggerEnter2D and the rest) come before the frame's updates: a state entered in this pass
        // missed them, as the one Enter's FINISHED leads back to does.
        if bits & (1 << kind) != 0 && c.phase != PH_ENTER {
            return r_event(c.event(3));
        }
        R_CONT
    } else if op == events::COLLISION2D_EVENT {
        // Collision2dEvent [collision, collideTag, sendEvent, storeCollider, storeForce]: in the enter (0) or stay (1)
        // callback, a contact of the body raises the event when the tag is None or empty (the cooker writes "" as None).
        // The tier's contacts are terrain, whose tag this tier does not keep, so a named tag never matches; exit (2) and
        // particle (3) contacts are not this tier's. It stays active.
        let kind = c.int(0);
        let listening = match kind {
            0 => crate::fsm3::PH_COLLISION_ENTER,
            1 => crate::fsm3::PH_COLLISION_STAY,
            _ => 0xff,
        };
        if c.phase == listening && c.env().contacts != 0 && c.is_none(1) {
            return r_event(c.event(2));
        }
        R_CONT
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
        // As Trigger2dEventLayer: a state entered in this pass missed this frame's callbacks.
        let entering = c.phase == PH_ENTER;
        let e = c.env();
        if !entering && (f >= 8 || (e.trigger_fsms >> f) & 1 != 0) && e.trigger & (1 << kind) != 0 {
            return r_event(c.event(3));
        }
        R_CONT
    } else {
        R_CONT
    }
}
