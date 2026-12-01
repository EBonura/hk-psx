//! HKFSM03 family 4: transform and movement actions.
use crate::fsm3::{r_stateless, Ctx, PH_FIXED, R_CONT};
use hk_format::fsm3::{ops::transform, ENT_SELF};

#[inline(never)]
pub fn entry(c: &mut Ctx<'_, '_>, op: u8) -> u16 {
    if op == transform::TRANSLATE {
        translate(c)
    } else if op == transform::SET_VELOCITY_AS_ANGLE {
        // SetVelocityAsAngle [gameObject, angle, speed]: the actor's heading and speed. Only the sign of
        // the horizontal velocity is kept, which is all FaceDirection reads.
        let b = c.skip();
        if c.target() == ENT_SELF {
            let (angle, speed) = (c.fixed(b), c.fixed(b + 1));
            let e = c.env();
            e.angle = angle;
            e.speed = speed;
            e.vel[0] = crate::fsm3::heading_sign(angle, speed);
            e.dirty |= crate::fsm3::DIRTY_VEL;
        }
        r_stateless(c.flags)
    } else if op == transform::SET_VELOCITY2D {
        // SetVelocity2d [gameObject, vector, x, y]: a component left at None keeps its value.
        let b = c.skip();
        if c.target() == ENT_SELF {
            let (nx, ny) = (c.is_none(b + 1), c.is_none(b + 2));
            let (x, y) = (c.fixed(b + 1), c.fixed(b + 2));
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
    } else if op == transform::SET_POSITION {
        // SetPosition [gameObject, vector, x, y, z, space]: the vector (or the position), then each set component; every object
        // this tier knows is a root, so local is world.
        let b = c.skip();
        if c.target() == ENT_SELF {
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
        }
        r_stateless(c.flags)
    } else if op == transform::SET_SCALE {
        // SetScale [gameObject, vector, x, y, z]: the vector (or the current scale), then each component that is set. The
        // tier keeps the x scale of the actor (the facing); y and z are not drawn.
        let b = c.skip();
        if c.target() == ENT_SELF {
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
        r_stateless(c.flags)
    } else if op == transform::SET_ROTATION {
        // SetRotation [gameObject, quaternion, x, y, z, space...]: the sprite body is not rotated in the port.
        r_stateless(c.flags)
    } else if op == transform::ADD_FORCE2D {
        add_force2d(c)
    } else if op == transform::ADD_FORCE2D_V2 {
        add_force(c)
    } else if op == transform::DECELERATE {
        // Decelerate [gameObject, deceleration]: every fixed step, each axis toward zero.
        if c.phase == PH_FIXED {
            let rate = c.fixed(c.skip());
            c.env().dirty |= crate::fsm3::DIRTY_VEL;
            let v = &mut c.env().vel;
            for a in v.iter_mut() {
                *a = a.signum() * (a.abs() - rate).max(0);
            }
        }
        R_CONT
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

/// AddForce2d [gameObject, forceMode, atPosition, vector, x, y, vector3]: on entry and, with everyFrame, every fixed step (the
/// cooker flags it so). The force is `vector` (or zero), then `vector3`'s x and y, then x and y, whichever are set; ForceMode2D
/// Force (0) changes the unit-mass body's velocity by force times the 0.02 s step, Impulse (1) by the force. `atPosition`
/// would add a torque the port's bodies do not take; the velocity change is the same. Finished unless every frame.
#[inline(never)]
fn add_force2d(c: &mut Ctx<'_, '_>) -> u16 {
    if c.phase != PH_FIXED && c.phase != crate::fsm3::PH_ENTER {
        return R_CONT;
    }
    let b = c.skip();
    let mut f = [0, 0];
    if !c.is_none(b + 2) {
        f = [c.comp(b + 2, 0), c.comp(b + 2, 1)];
    }
    if !c.is_none(b + 5) {
        f = [c.comp(b + 5, 0), c.comp(b + 5, 1)];
    }
    for k in 0..2u8 {
        if !c.is_none(b + 3 + k) {
            f[k as usize] = c.fixed(b + 3 + k);
        }
    }
    let impulse = c.int(b) == 1;
    let e = c.env();
    for k in 0..2 {
        // One 50 Hz fixed step is 0.02 s.
        e.vel[k] += if impulse { f[k] } else { psx_math::int32::mul_shr_i32(f[k], 1311, 16) };
    }
    e.dirty |= crate::fsm3::DIRTY_VEL | crate::fsm3::DIRTY_VEL_X | crate::fsm3::DIRTY_VEL_Y;
    if c.flags & (hk_format::fsm3::F_UPDATE | hk_format::fsm3::F_FIXED) == 0 {
        crate::fsm3::R_FIN
    } else {
        R_CONT
    }
}
