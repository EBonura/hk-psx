//! HKFSM03 family 11: the actor's colliders. The tier keeps none of its own: an action writes a request (`Env::collider`)
//! the actor's adapter applies to its boxes.
use crate::fsm3::{Ctx, COLLIDER_CIRCLE, COLLIDER_CIRCLE_ON, R_CONT, R_FIN};
use hk_format::fsm3::{ops::collider, ENT_SELF};

#[inline(never)]
pub fn entry(c: &mut Ctx<'_, '_>, op: u8) -> u16 {
    if op == collider::SET_CIRCLE_COLLIDER {
        // SetCircleCollider [gameObject, active]: the CircleCollider2D's `enabled` (an object other than the actor has none on
        // this tier). It always finishes.
        let b = c.skip();
        if c.target() == ENT_SELF {
            let on = c.bit(b);
            let e = c.env();
            e.collider = (e.collider | COLLIDER_CIRCLE) & !COLLIDER_CIRCLE_ON | if on { COLLIDER_CIRCLE_ON } else { 0 };
        }
        R_FIN
    } else if op == collider::SET_COLLIDER {
        // SetCollider [gameObject, active]: the Collider2D's `enabled` (OnEnter, IL).
        let on = c.bit(c.skip());
        c.switch(crate::fsm3::SW_COLLIDER, on)
    } else {
        R_CONT
    }
}
