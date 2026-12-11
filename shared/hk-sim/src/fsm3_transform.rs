//! HKFSM03 family 4: transform and movement actions.
use crate::fsm3::{euler, r_stateless, Ctx, PH_ENTER, PH_FIXED, R_CONT};
use psx_math::int32::mul_shr_i32;
use hk_format::fsm3::{ops::transform, ENT_SELF};

#[inline(never)]
pub fn entry(c: &mut Ctx<'_, '_>, op: u8) -> u16 {
    if op == transform::TRANSLATE {
        translate(c)
    } else if op == transform::SET_VELOCITY_AS_ANGLE {
        // SetVelocityAsAngle [gameObject, angle, speed]: the actor's heading and speed, and the velocity `speed` along
        // `angle` (DoSetVelocity, IL). A horizontal component that comes out zero keeps the heading's sign, as the float
        // cosine's residue does at 90 and 270 degrees, which is what FaceDirection reads.
        let b = c.skip();
        if c.target() == ENT_SELF {
            let (angle, speed) = (c.fixed(b), c.fixed(b + 1));
            let q12 = psx_math::int32::mul_div_i32(angle.rem_euclid(360 * crate::ONE), 4096, 360 * crate::ONE) as u16;
            let x = psx_math::int32::mul_shr_i32(speed, psx_math::sincos::cos_q12(q12), 12);
            let e = c.env();
            e.angle = angle;
            e.speed = speed;
            e.vel[0] = if x == 0 { crate::fsm3::heading_sign(angle, speed) } else { x };
            e.vel[1] = psx_math::int32::mul_shr_i32(speed, psx_math::sincos::sin_q12(q12), 12);
            e.dirty |= crate::fsm3::DIRTY_VEL;
        }
        r_stateless(c.flags)
    } else if op == transform::SET_VELOCITY2D {
        // SetVelocity2d [gameObject, vector, x, y]: the vector unless None (else the body's velocity), then each component that
        // is set (DoSetVelocity, IL).
        let b = c.skip();
        let t = c.target();
        let vector = !c.is_none(b);
        let v = [c.comp(b, 0), c.comp(b, 1)];
        if hk_format::fsm3::is_cage_child(t) {
            // A cage child's velocity is an order (`Env::order`).
            let (nx, ny) = (c.is_none(b + 1) && !vector, c.is_none(b + 2) && !vector);
            let x = if c.is_none(b + 1) { v[0] } else { c.fixed(b + 1) };
            let y = if c.is_none(b + 2) { v[1] } else { c.fixed(b + 2) };
            let o = c.env().order_to(t);
            if !nx {
                o.vel[0] = x;
                o.set |= crate::fsm3::ORDER_VEL_X;
            }
            if !ny {
                o.vel[1] = y;
                o.set |= crate::fsm3::ORDER_VEL_Y;
            }
        } else if t == ENT_SELF {
            let (nx, ny) = (c.is_none(b + 1) && !vector, c.is_none(b + 2) && !vector);
            let x = if c.is_none(b + 1) { v[0] } else { c.fixed(b + 1) };
            let y = if c.is_none(b + 2) { v[1] } else { c.fixed(b + 2) };
            let e = c.env();
            e.dirty |= crate::fsm3::DIRTY_VEL;
            if !nx {
                e.vel[0] = x;
                e.dirty |= crate::fsm3::DIRTY_VEL_X;
            }
            if !ny {
                e.vel[1] = y;
                e.dirty |= crate::fsm3::DIRTY_VEL_Y;
            }
        }
        r_stateless(c.flags)
    } else if op == transform::ROTATE {
        rotate(c)
    } else if op == transform::SET_IS_KINEMATIC2D {
        // SetIsKinematic2d [gameObject, isKinematic]: the Rigidbody2D's `isKinematic` (DoSetIsKinematic, IL).
        let on = c.bit(c.skip());
        c.switch(crate::fsm3::SW_KINEMATIC, on)
    } else if op == transform::SET_GRAVITY2D_SCALE {
        // SetGravity2dScale [gameObject, gravityScale]: the Rigidbody2D's `gravityScale` (DoSetGravityScale, IL).
        let g = c.fixed(c.skip());
        if c.target() == ENT_SELF {
            c.env().gravity = g;
        }
        crate::fsm3::R_FIN
    } else if op == transform::GET_VELOCITY2D {
        // GetVelocity2d [gameObject, vector, x, y, space]: store the components that name a variable.
        let b = c.skip();
        let v = c.env().vel;
        if !c.is_none(b + 1) {
            c.set(b + 1, v[0]);
        }
        if !c.is_none(b + 2) {
            c.set(b + 2, v[1]);
        }
        r_stateless(c.flags)
    } else if op == transform::GET_POSITION {
        // GetPosition [gameObject, vector, x, y, z, space]: every object this tier knows is a root, so local is world.
        let b = c.skip();
        let t = c.target();
        let p = c.env().position_of(t);
        for k in 0..3u8 {
            c.set_comp(b, k, p[k as usize]);
            c.set(b + 1 + k, p[k as usize]);
        }
        r_stateless(c.flags)
    } else if op == transform::GET_SCALE {
        // GetScale [gameObject, vector, x, y, z, space]: the tier keeps the actor's x and y scales; z reads 1.
        let b = c.skip();
        let (x, y) = if c.target() == ENT_SELF { (c.env().scale_x, c.env().scale_y) } else { (crate::ONE, crate::ONE) };
        let v = [x, y, crate::ONE];
        for k in 0..3u8 {
            c.set_comp(b, k, v[k as usize]);
            c.set(b + 1 + k, v[k as usize]);
        }
        r_stateless(c.flags)
    } else if op == transform::SET_POSITION {
        // SetPosition [gameObject, vector, x, y, z, space]: the vector (or the position), then each set component; every object
        // this tier knows is a root, so local is world.
        let b = c.skip();
        let t = c.target();
        if t == ENT_SELF {
            let mut p = c.env().pos;
            if !c.is_none(b) {
                p = [c.comp(b, 0), c.comp(b, 1), c.comp(b, 2)];
            }
            for k in 0..3u8 {
                if !c.is_none(b + 1 + k) {
                    p[k as usize] = c.fixed(b + 1 + k);
                }
            }
            c.env().pos = p;
        } else if hk_format::fsm3::is_cage_child(t) {
            // A cage child's position is an order (`Env::order`), x and y as set (the vector's, then each component's); the
            // cage children are roots once out of the cage, so the space is world.
            let mut p = [0; 2];
            let mut set = 0;
            if !c.is_none(b) {
                p = [c.comp(b, 0), c.comp(b, 1)];
                set = crate::fsm3::ORDER_POS_X | crate::fsm3::ORDER_POS_Y;
            }
            for k in 0..2u8 {
                if !c.is_none(b + 1 + k) {
                    p[k as usize] = c.fixed(b + 1 + k);
                    set |= crate::fsm3::ORDER_POS_X << k;
                }
            }
            let o = c.env().order_to(t);
            for k in 0..2 {
                if set & crate::fsm3::ORDER_POS_X << k != 0 {
                    o.pos[k] = p[k];
                }
            }
            o.set |= set;
        }
        r_stateless(c.flags)
    } else if op == transform::SET_SCALE {
        // SetScale [gameObject, vector, x, y, z]: the vector (or the current scale), then each component that is set. The
        // tier keeps the x scale of the actor (the facing; y and z are not drawn), and x and y of a child the adapter keeps.
        let b = c.skip();
        let t = c.target();
        if t != ENT_SELF {
            let vector = (!c.is_none(b)).then(|| [c.comp(b, 0), c.comp(b, 1)]);
            let each = [(!c.is_none(b + 1)).then(|| c.fixed(b + 1)), (!c.is_none(b + 2)).then(|| c.fixed(b + 2))];
            if let Some(k) = c.env().kid(t) {
                for i in 0..2 {
                    k.scale[i] = each[i].or(vector.map(|v| v[i])).unwrap_or(k.scale[i]);
                }
            }
        } else {
            let mut x = c.env().scale_x;
            if !c.is_none(b) {
                x = c.comp(b, 0);
            }
            if !c.is_none(b + 1) {
                x = c.fixed(b + 1);
            }
            let e = c.env();
            e.scale_x = x;
            e.dirty |= crate::fsm3::DIRTY_SCALE;
        }
        r_stateless(c.flags)
    } else if op == transform::FLIP_SCALE {
        // FlipScale [gameObject, flipHorizontally, flipVertically]
        let b = c.skip();
        if c.target() == ENT_SELF && c.bit(b) {
            let e = c.env();
            e.scale_x = -e.scale_x;
            e.dirty |= crate::fsm3::DIRTY_SCALE;
        }
        if c.target() == ENT_SELF && c.bit(b + 1) {
            let e = c.env();
            e.scale_y = -e.scale_y;
        }
        r_stateless(c.flags)
    } else if op == transform::GET_ROTATION {
        // GetRotation [gameObject, quaternion, vector, xAngle, yAngle, zAngle, space]: the actor's euler angles (it turns about z
        // only; a root's local angles are its world angles). The quaternion is not kept.
        let b = c.skip();
        if c.target() == ENT_SELF {
            let z = c.env().rotation;
            c.set_comp(b + 1, 0, 0);
            c.set_comp(b + 1, 1, 0);
            c.set_comp(b + 1, 2, z);
            c.set(b + 2, 0);
            c.set(b + 3, 0);
            c.set(b + 4, z);
        }
        r_stateless(c.flags)
    } else if op == transform::SET_ROTATION {
        // SetRotation [gameObject, quaternion, vector, xAngle, yAngle, zAngle, space]: the actor's z angle (`Env::rotation`)
        // from the vector, then zAngle, when set (DoSetRotation, IL: the quaternion and x, y are not kept; the actor turns
        // about z only). On the child that carries the sprite (`Env::art`) it turns the drawn art instead; other objects are
        // not turned on this tier.
        let b = c.skip();
        let t = c.target();
        let art = t != ENT_SELF && t == c.env().art;
        if t == ENT_SELF || art {
            let mut z = None;
            if !c.is_none(b + 1) {
                z = Some(c.comp(b + 1, 2));
            }
            if !c.is_none(b + 4) {
                z = Some(c.fixed(b + 4));
            }
            if let Some(z) = z {
                let e = c.env();
                if art {
                    e.art_rotation = euler(z);
                } else {
                    e.rotation = euler(z);
                }
            }
        }
        r_stateless(c.flags)
    } else if op == transform::ADD_FORCE2D_V2 {
        add_force(c)
    } else if op == transform::DECELERATE_V2 {
        // DecelerateV2 [gameObject, deceleration]: on entry and every fixed step each velocity component is multiplied by the
        // factor; one that would flip sign stops instead (the boss tier's rule). It never finishes.
        if (c.phase == PH_ENTER || c.phase == PH_FIXED) && c.target() == ENT_SELF {
            let k = c.fixed(c.skip());
            let e = c.env();
            for v in e.vel.iter_mut() {
                let after = mul_shr_i32(*v, k, 16);
                *v = if (*v < 0) != (after < 0) && after != 0 { 0 } else { after };
            }
            e.dirty |= crate::fsm3::DIRTY_VEL | crate::fsm3::DIRTY_VEL_X | crate::fsm3::DIRTY_VEL_Y;
        }
        R_CONT
    } else if op == transform::DECELERATE {
        // Decelerate [gameObject, deceleration]: on entry (OnEnter calls DecelerateSelf) and every fixed step, each axis
        // toward zero.
        if c.phase == PH_ENTER || c.phase == PH_FIXED {
            let rate = c.fixed(c.skip());
            c.env().dirty |= crate::fsm3::DIRTY_VEL;
            let v = &mut c.env().vel;
            for a in v.iter_mut() {
                *a = a.signum() * (a.abs() - rate).max(0);
            }
        }
        R_CONT
    } else if op == transform::GET_VELOCITY_AS_ANGLE {
        // GetVelocityAsAngle [gameObject, storeAngle]: `Atan2(vx, -vy)` in degrees less 90, wrapped into [0, 360) when
        // negative. Only the actor has a body on this tier.
        let b = c.skip();
        if c.target() == ENT_SELF {
            let v = c.env().vel;
            let mut a = crate::fsm3::atan2_deg(v[0], -v[1]) - (90 << 16);
            if a < 0 {
                a += 360 << 16;
            }
            c.set(b, a);
        }
        r_stateless(c.flags)
    } else {
        R_CONT
    }
}

/// Translate of the owner [vector, x, y, z, space, perSecond]. A NONE component adds nothing. In Self
/// space the walker's local x runs against its heading (the sprite faces left natively).
#[inline(never)]
fn translate(c: &mut Ctx<'_, '_>) -> u16 {
    let b = c.skip();
    let mut dx = if c.is_none(b + 1) { 0 } else { c.fixed(b + 1) };
    let mut dy = if c.is_none(b + 2) { 0 } else { c.fixed(b + 2) };
    if c.int(b + 4) != 0 {
        dx *= -c.env().walk.direction;
    }
    if c.bit(b + 5) {
        dx /= 60;
        dy /= 60;
    }
    let e = c.env();
    e.pos[0] += dx;
    e.pos[1] += dy;
    r_stateless(c.flags)
}

/// AddForce2dV2 [gameObject, atPosition, vector, x, y, vector3, maxSpeed, maxSpeedX, maxSpeedY] (parameters from b): a force on the
/// unit-mass body, applied each fixed step (the action also acts on entry), then the speed caps that are set.
/// A component or cap left at None is not applied. The trace does not carry velocities, so this is checked by
/// its events (the state it lives in), not numerically.
#[inline(never)]
fn add_force(c: &mut Ctx<'_, '_>) -> u16 {
    if c.phase != PH_FIXED && c.phase != crate::fsm3::PH_ENTER {
        return R_CONT;
    }
    let b = c.skip();
    let comp = |c: &Ctx<'_, '_>, n: u8| if c.is_none(n) { 0 } else { c.fixed(n) };
    let (fx, fy) = (comp(c, b + 2), comp(c, b + 3));
    let (cap, cap_x, cap_y) = (c.is_none(b + 5), c.is_none(b + 6), c.is_none(b + 7));
    let (max, max_x, max_y) = (comp(c, b + 5), comp(c, b + 6), comp(c, b + 7));
    let e = c.env();
    e.dirty |= crate::fsm3::DIRTY_VEL;
    // One 50 Hz fixed step is 0.02 s.
    e.vel[0] += psx_math::int32::mul_shr_i32(fx, 1311, 16);
    e.vel[1] += psx_math::int32::mul_shr_i32(fy, 1311, 16);
    if !cap_x {
        e.vel[0] = e.vel[0].clamp(-max_x, max_x);
    }
    if !cap_y {
        e.vel[1] = e.vel[1].clamp(-max_y, max_y);
    }
    let _ = (cap, max);
    R_CONT
}

/// Rotate [gameObject, vector, xAngle, yAngle, zAngle, space, perSecond]: Transform.Rotate by the angles (the vector when it
/// is set), times the frame time with perSecond (DoRotate, IL). Without everyFrame it rotates on entry and finishes; with it,
/// it waits for the update and never finishes (OnEnter, OnUpdate). The light tier keeps the actor's z rotation and its sprite
/// child's (`Env::art`), so only the z angle of a Rotate on one of those is applied; another object's turn is not modelled.
/// The cook refuses a fixed or late Rotate.
#[inline(never)]
fn rotate(c: &mut Ctx<'_, '_>) -> u16 {
    let every = c.flags & hk_format::fsm3::F_UPDATE != 0;
    if every == (c.phase == PH_ENTER) {
        return R_CONT;
    }
    let b = c.skip();
    let t = c.target();
    let art = t != ENT_SELF && t == c.env().art;
    if t == ENT_SELF || art {
        // The vector when it is set, then each angle that is set over it (a None angle reads 0).
        let mut z = if !c.is_none(b + 3) || c.is_none(b) { c.fixed(b + 3) } else { c.comp(b, 2) };
        if c.bit(b + 5) {
            z = psx_math::int32::mul_div_i32(z, c.env().dt_scaled, 60 << 16);
        }
        let e = c.env();
        if art {
            e.art_rotation = (e.art_rotation + z).rem_euclid(360 << 16);
        } else {
            e.rotation = (e.rotation + z).rem_euclid(360 << 16);
        }
    }
    if every {
        R_CONT
    } else {
        crate::fsm3::R_FIN
    }
}
