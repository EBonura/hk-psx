//! HKFSM03 family 2: events and messaging.
use crate::fsm3::{r_event, r_stateless, Ctx, PH_ENTER, R_CONT};
use hk_format::fsm3::{ops::events, NONE8};

#[inline(never)]
pub fn entry(c: &mut Ctx<'_, '_>, op: u8) -> u16 {
    if op == events::CALL_METHOD_PROPER {
        // CallMethodProper [gameObject, behaviour, methodName (the cook's CALL_* code), parameters[], storeResult]: the call,
        // then Finish (OnEnter, IL). GetAttackDirection returns HealthManager.directionOfLastAttack; the others are requests.
        let b = c.skip();
        let code = c.int(b + 1) as u8;
        if code == crate::fsm3::CALL_GET_ATTACK_DIRECTION {
            let d = c.env().attack_direction;
            c.set(b + 3, d);
        } else {
            let t = c.target();
            c.env().call = (code, t);
        }
        crate::fsm3::R_FIN
    } else if op == events::SEND_MESSAGE {
        // SendMessage [gameObject, delivery, options, method, argument]: a request (`Env::message`) for the actor's own
        // scripts; another object's are not modelled on this tier. It always finishes.
        let b = c.skip();
        if c.target() == hk_format::fsm3::ENT_SELF {
            let (method, arg) = (c.int(b + 2) as u32, c.int(b + 3));
            c.env().message = (method, arg);
        }
        crate::fsm3::R_FIN
    } else if op == events::SEND_EVENT_BY_NAME {
        // SendEventByName [target, gameObject, fsmName, event, delay]: to the actor's FSMs, now or after
        // `delay` seconds. An event to a cage child (target GameObject) is an order the adapter delivers after the pass
        // (`Env::order`; its delay is not kept: the Hatcher's is 0).
        let ev = c.event(3);
        let to = c.obj(1);
        if c.int(0) & 15 == 1 && hk_format::fsm3::is_cage_child(to) {
            c.env().order_to(to).event = ev;
            return r_stateless(c.flags);
        }
        let delay = c.fixed(4);
        let ticks = ((delay * 60 + 32768) >> 16) as u16;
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
    } else if op == events::GET_COLLISION2D_INFO {
        // GetCollision2dInfo [gameObjectHit, relativeVelocity, relativeSpeed, contactPoint, contactNormal, shapeCount,
        // physics2dMaterialName]: the cook admits the contact normal alone. A contact of the body this step gives the normal
        // of the first side touched (up, right, down, left, the order CheckCollisionSide reads): it points out of the surface
        // into the body, so the ground under it reads (0, 1). With no contact there is no collision info and nothing is
        // stored. It always finishes.
        let bits = c.env().contacts;
        if let Some(side) = (0..4u8).find(|s| bits & (1 << s) != 0) {
            const NORMAL: [[i32; 2]; 4] = [[0, -crate::ONE], [-crate::ONE, 0], [0, crate::ONE], [crate::ONE, 0]];
            c.set_comp(4, 0, NORMAL[side as usize][0]);
            c.set_comp(4, 1, NORMAL[side as usize][1]);
            c.set_comp(4, 2, 0);
        }
        crate::fsm3::R_FIN
    } else if op == events::GET_FSM_FLOAT {
        // GetFsmFloat [gameObject?, FSM index, variable slot, storeValue] (the cooker resolved the names in the tree): the
        // float of another FSM of the tree, stored unless storeValue is None. A pair outside the tree (index 255) reads
        // nothing. Finished unless every frame.
        let b = c.skip();
        let (f, slot) = (c.int(b), c.int(b + 1));
        if c.target() == hk_format::fsm3::ENT_SELF && f >= 0 && (f as u8) < c.t.bank.fsm_count() {
            let v = c.t.cell(f as u8, slot as usize);
            c.set(b + 2, v);
        }
        r_stateless(c.flags)
    } else if op == events::SEND_TRIGGER2_DEVENT_BY_NAME {
        send_trigger2d_event_by_name(c)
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

/// SendTrigger2DEventByName [eventTarget (3 operands), trigger, collideTag, collideLayer, sendEvent, storeCollider]: the
/// hero or the nail (by the cooker's tag code, as Trigger2dEventLayer reads it: None any, 1 the hero's body, 2 the nail's
/// slash, 3 nothing this tier has) entering (0), inside (1) or leaving (2) the owner's trigger volume raises the event the
/// name gives (the cooker wrote it as an event operand; "" is none) on the event target: the FSM itself (target 0) or, for
/// a GameObject target (1), the FSMs of the actor's tree through the queue. The cook admits no layer filter and no
/// stored collider. It stays active; a state entered in this pass missed this frame's callbacks.
#[inline(never)]
fn send_trigger2d_event_by_name(c: &mut Ctx<'_, '_>) -> u16 {
    let kind = c.int(3) as u8 & 3;
    let (f, entering) = (c.f, c.phase == PH_ENTER);
    let (none, tag) = (c.is_none(4), c.int(4));
    let e = c.env();
    let mine = f >= 8 || (e.trigger_fsms >> f) & 1 != 0;
    let bits = match (none, tag) {
        (true, _) => (e.trigger | e.nail) & if mine { 0xff } else { 0 } | if e.terrain_fsm == f { e.terrain_touch } else { 0 },
        (false, 1) if mine => e.trigger,
        (false, 2) if mine => e.nail,
        _ => 0,
    };
    if entering || bits & (1 << kind) == 0 {
        return R_CONT;
    }
    let ev = c.event(6);
    if c.int(0) == 0 {
        return crate::fsm3::r_with(false, ev);
    }
    c.send(ev, NONE8, 0);
    R_CONT
}
