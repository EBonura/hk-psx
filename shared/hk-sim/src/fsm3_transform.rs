//! HKFSM03 family 4: transform and movement actions.
use crate::fsm3::{euler, r_stateless, r_with, Ctx, PH_ENTER, PH_FIXED, PH_UPDATE, R_CONT};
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
    } else if op == transform::ACCELERATE_VELOCITY {
        accelerate_velocity(c)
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
    } else if op == transform::I_TWEEN_ROTATE_TO {
        i_tween_rotate_to(c)
    } else if op == transform::I_TWEEN_SCALE_TO {
        i_tween_scale_to(c)
    } else if op == transform::I_TWEEN_MOVE_BY {
        i_tween_move_by(c)
    } else if op == transform::LOOK_AT2D_GAME_OBJECT_SMOOTH {
        look_at_smooth(c)
    } else if op == transform::ROTATE_TO {
        rotate_to(c)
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
    } else if op == transform::ADD_FORCE2D {
        add_force2d(c)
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
    } else if op == transform::CONSTRAIN_MOVEMENT {
        constrain_movement(c)
    } else {
        R_CONT
    }
}

/// ConstrainMovement [gameObject, xConstrain, yConstrain, scratch slot]: `OnEnter` keeps the object's position
/// (xPrev, yPrev, the slot's two words); each `OnUpdate` clamps x into [xPrev - xConstrain, xPrev + xConstrain] and y
/// likewise, sets the position and keeps it as the new previous one. It never finishes. Only the actor's own position is
/// written on this tier.
#[inline(never)]
fn constrain_movement(c: &mut Ctx<'_, '_>) -> u16 {
    let b = c.skip();
    let slot = c.int(b + 2) as u8;
    let t = c.target();
    let p = c.env().position_of(t);
    if c.phase == PH_ENTER {
        c.set_scratch32(slot, p[0]);
        c.set_scratch32(slot + 4, p[1]);
        return R_CONT;
    }
    if c.phase != PH_UPDATE {
        return R_CONT;
    }
    let (xc, yc) = (c.fixed(b), c.fixed(b + 1));
    let (xp, yp) = (c.scratch32(slot), c.scratch32(slot + 4));
    let clamp = |v: i32, prev: i32, k: i32| {
        if v > prev + k {
            prev + k
        } else if v < prev - k {
            prev - k
        } else {
            v
        }
    };
    let (x, y) = (clamp(p[0], xp, xc), clamp(p[1], yp, yc));
    if t == ENT_SELF {
        let e = c.env();
        e.pos[0] = x;
        e.pos[1] = y;
    }
    let q = c.env().position_of(t);
    c.set_scratch32(slot, q[0]);
    c.set_scratch32(slot + 4, q[1]);
    R_CONT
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

/// iTween's ease functions the cook admits (`iTween.EaseType`: 14 easeInOutSine, 19 easeOutCirc, 20 easeInOutCirc, 21 linear), from
/// Assembly-CSharp.dll: `start + (end - start) * f(p)` with p in [0, 1], Q16.16.
#[inline(never)]
pub fn ease(kind: i32, start: i32, end: i32, p: i32) -> i32 {
    // sqrt(x) of a Q16.16 x in [0, 1].
    let root = |x: i32| -> i32 {
        if x >= 1 << 16 {
            1 << 16
        } else {
            psx_math::int32::isqrt_u32((x.max(0) as u32) << 16) as i32
        }
    };
    let span = end - start;
    match kind {
        // easeInOutSine: -end / 2 * (cos(pi * value) - 1) + start; pi * value is p half turns, 2048 table units.
        14 => {
            let cos = (psx_math::sincos::cos_q12((mul_shr_i32(p, 2048, 16) as u16) & 4095) as i32) << 4;
            start - mul_shr_i32(span / 2, cos - (1 << 16), 16)
        }
        // easeOutCirc: value -= 1; end * sqrt(1 - value * value) + start.
        19 => {
            let v = p - (1 << 16);
            start + mul_shr_i32(span, root((1 << 16) - mul_shr_i32(v, v, 16)), 16)
        }
        // easeInOutCirc: value /= .5; below 1, -end / 2 * (sqrt(1 - v * v) - 1) + start; else v -= 2, end / 2 * (sqrt(1 - v * v)
        // + 1) + start.
        20 => {
            let v = p * 2;
            if v < 1 << 16 {
                start - mul_shr_i32(span / 2, root((1 << 16) - mul_shr_i32(v, v, 16)) - (1 << 16), 16)
            } else {
                let v = v - (2 << 16);
                start + mul_shr_i32(span / 2, root((1 << 16) - mul_shr_i32(v, v, 16)) + (1 << 16), 16)
            }
        }
        _ => start + mul_shr_i32(span, p, 16),
    }
}

/// iTween.clerp(start, end, 1): `end` moved by a whole turn when that makes the way from `start` shorter than half a turn.
#[inline(always)]
fn clerp_end(start: i32, end: i32) -> i32 {
    let d = end - start;
    if d < -(180 << 16) {
        end + (360 << 16)
    } else if d > 180 << 16 {
        end - (360 << 16)
    } else {
        end
    }
}

/// iTweenRotateTo of the owner [id, transformRotation, vectorRotation, time, delay, speed, easeType, loopType, space,
/// startEvent, finishEvent, realTime, stopOnExit, loopDontFinish, scratch]: from the rotation on entry to `vectorRotation`'s
/// z (iTween's GenerateRotateToTargets and clerp: the short way round), eased over `time` (ApplyRotateToTargets); when the
/// time is up the object stands at the end and the action finishes with `finishEvent`. The cook admits only a vector
/// target, no delay, no speed and no loop (cook3.rs). The scratch keeps the elapsed ticks, the start and the end.
#[inline(never)]
fn i_tween_rotate_to(c: &mut Ctx<'_, '_>) -> u16 {
    let b = c.skip();
    let slot = c.int(b + 14) as u8;
    let total = c.fixed(b + 3).max(0) * 60;
    if c.phase == PH_ENTER {
        let start = c.env().rotation;
        let end = clerp_end(start, if c.is_none(b + 2) { 0 } else { c.comp(b + 2, 2) });
        c.set_scratch32(slot, 0);
        c.set_scratch32(slot + 4, start);
        c.set_scratch32(slot + 8, end);
        return R_CONT;
    }
    if c.phase != PH_UPDATE {
        return R_CONT;
    }
    let (start, end) = (c.scratch32(slot + 4), c.scratch32(slot + 8));
    let elapsed = c.scratch32(slot);
    if elapsed >= total {
        c.env().rotation = euler(end);
        return r_with(true, c.event(b + 10));
    }
    let p = psx_math::int32::mul_div_i32(elapsed, 1 << 16, total.max(1));
    let kind = c.int(b + 6);
    c.env().rotation = euler(ease(kind, start, end, p));
    let dt = if c.bit(b + 11) { c.env().dt_real } else { c.env().dt_scaled };
    c.set_scratch32(slot, elapsed.saturating_add(dt));
    R_CONT
}

/// iTweenScaleTo [gameObject, id, transformScale, vectorScale, time, delay, speed, easeType, loopType, startEvent, finishEvent,
/// realTime, stopOnExit, loopDontFinish, scratch] on a child the adapter keeps (`Env::kids`; the light tier keeps no other
/// object's scale): after `delay` the child's x and y scale ease from what they are then to `vectorScale`'s over `time`
/// (iTween's GenerateScaleToTargets, ApplyScaleToTargets); when the time is up the child stands at the end and the action
/// finishes with `finishEvent`. The cook admits only a vector target, no speed, no loop, and a tween that stops with the
/// state. Scratch: the elapsed time (Q16.16 ticks, from entry), the start x and y (taken when the delay is over).
#[inline(never)]
fn i_tween_scale_to(c: &mut Ctx<'_, '_>) -> u16 {
    let b = c.skip();
    let t = c.target();
    let slot = c.int(b + 13) as u8;
    if c.phase == PH_ENTER {
        c.set_scratch32(slot, 0);
    }
    if c.phase == crate::fsm3::PH_FIXED || c.env().kid(t).is_none() {
        return R_CONT;
    }
    let delay = if c.is_none(b + 4) { 0 } else { c.fixed(b + 4).max(0) * 60 };
    let total = (if c.is_none(b + 3) { 1 << 16 } else { c.fixed(b + 3).max(0) }) * 60;
    let elapsed = c.scratch32(slot);
    let end = [c.comp(b + 2, 0), c.comp(b + 2, 1)];
    let dt = if c.bit(b + 10) { c.env().dt_real } else { c.env().dt_scaled };
    c.set_scratch32(slot, elapsed.saturating_add(dt));
    if elapsed < delay {
        return R_CONT;
    }
    // The update on which the delay ran out starts the tween from the scale the child has then.
    let start = if elapsed - delay < dt.max(1) {
        let s = c.env().kid(t).map_or([crate::ONE; 2], |k| k.scale);
        c.set_scratch32(slot + 4, s[0]);
        c.set_scratch32(slot + 8, s[1]);
        s
    } else {
        [c.scratch32(slot + 4), c.scratch32(slot + 8)]
    };
    let run = elapsed - delay;
    let done = run >= total;
    let p = if done { 1 << 16 } else { psx_math::int32::mul_div_i32(run, 1 << 16, total.max(1)) };
    let kind = c.int(b + 6);
    let now = [ease(kind, start[0], end[0], p), ease(kind, start[1], end[1], p)];
    if let Some(k) = c.env().kid(t) {
        k.scale = now;
    }
    if done {
        return r_with(true, c.event(b + 9));
    }
    R_CONT
}

/// iTweenMoveBy of the owner [id, vector, time, delay, speed, easeType, loopType, space, orientToPath, lookAtObject,
/// lookAtVector, lookTime, axis, startEvent, finishEvent, realTime, stopOnExit, loopDontFinish, scratch] (Assembly-CSharp.dll
/// `iTweenMoveBy.DoiTween`, `iTween.GenerateMoveByTargets`, `ApplyMoveByTargets`): the tween lasts `time` (1 s when None), or
/// the vector's length over `speed` when a speed is given. Each update applies the eased offset at the running time, then
/// adds the frame's time; the actor moves by the change in the offset since the last update (iTween translates, so other
/// motion composes with it). At the end the whole vector has been applied and the finish event is sent. The cook admits it
/// only on the owner, in world space, with no delay, no loop, no orientation or look target, and stopOnExit set. A MoveBy
/// started by another FSM of the tree disposes this one (`Env::move_tween`, iTween.ConflictCheck): it stops where it is and
/// never sends its event. Scratch: elapsed, total (Q16.16 frames), the offset applied so far in x and y.
#[inline(never)]
fn i_tween_move_by(c: &mut Ctx<'_, '_>) -> u16 {
    let slot = c.int(18) as u8;
    let v = [c.comp(1, 0), c.comp(1, 1), c.comp(1, 2)];
    if c.phase == PH_ENTER {
        let total = if c.is_none(4) {
            (if c.is_none(2) { 1 << 16 } else { c.fixed(2).max(0) }) * 60
        } else {
            let w = |x: i32| psx_math::WideU::mul(x.unsigned_abs(), x.unsigned_abs());
            let len = w(v[0]).add(w(v[1])).add(w(v[2])).isqrt().min(i32::MAX as u32) as i32;
            psx_math::int32::mul_div_i32(len, 60 << 16, c.fixed(4).max(1))
        };
        c.set_scratch32(slot, 0);
        c.set_scratch32(slot + 4, total.max(1));
        c.set_scratch32(slot + 8, 0);
        c.set_scratch32(slot + 12, 0);
        let f = c.f;
        c.env().move_tween = f;
        return R_CONT;
    }
    // Another FSM's MoveBy started since: this one was disposed (iTween.ConflictCheck), so it neither moves nor finishes.
    if c.phase != PH_UPDATE || c.env().move_tween != c.f {
        return R_CONT;
    }
    let (elapsed, total) = (c.scratch32(slot), c.scratch32(slot + 4));
    let done = elapsed >= total;
    let p = if done { 1 << 16 } else { psx_math::int32::mul_div_i32(elapsed, 1 << 16, total) };
    let kind = c.int(5);
    let now = [ease(kind, 0, v[0], p), ease(kind, 0, v[1], p)];
    let was = [c.scratch32(slot + 8), c.scratch32(slot + 12)];
    c.set_scratch32(slot + 8, now[0]);
    c.set_scratch32(slot + 12, now[1]);
    let e = c.env();
    e.pos[0] += now[0] - was[0];
    e.pos[1] += now[1] - was[1];
    if done {
        return r_with(true, c.event(14));
    }
    let dt = if c.bit(15) { c.env().dt_real } else { c.env().dt_scaled };
    c.set_scratch32(slot, elapsed.saturating_add(dt));
    R_CONT
}

/// LookAt2dGameObjectSmooth of the owner [targetObject, rotationOffset, speed, debug, debugLineColor], on entry and every
/// update (Assembly-CSharp.dll `DoLookAt`): the angle to the target is brought into [0, 360), the goal is that less
/// `rotationOffset`, and the z angle steps `speed` degrees a frame toward it, landing on it when a step passes it. The goal
/// is not wrapped, so a goal below zero keeps the object turning, as in the original. It never finishes.
#[inline(never)]
fn look_at_smooth(c: &mut Ctx<'_, '_>) -> u16 {
    let b = c.skip();
    let you = c.obj(b);
    if you == hk_format::fsm3::NONE8 {
        return R_CONT;
    }
    let (offset, speed) = (c.fixed(b + 1), c.fixed(b + 2));
    let e = c.env();
    let (a, t) = (e.pos, e.position_of(you));
    let mut angle = crate::fsm3::atan2_deg(t[1] - a[1], t[0] - a[0]);
    while angle < 0 {
        angle += 360 << 16;
    }
    let goal = angle - offset;
    if e.rotation < goal {
        e.rotation = euler(e.rotation + speed);
        if e.rotation > goal {
            e.rotation = euler(goal);
        }
    }
    if e.rotation > goal {
        e.rotation = euler(e.rotation - speed);
        if e.rotation < goal {
            e.rotation = euler(goal);
        }
    }
    R_CONT
}

/// RotateTo of the owner [targetAngle, speed], every update only (Assembly-CSharp.dll `DoRotateTo`): the z angle turns
/// `speed` degrees a second the short way toward `targetAngle` (counter-clockwise when the difference is in [-360, -180) or
/// [0, 180]) and lands on it when a step passes it. It never finishes.
#[inline(never)]
fn rotate_to(c: &mut Ctx<'_, '_>) -> u16 {
    if c.phase != PH_UPDATE {
        return R_CONT;
    }
    let b = c.skip();
    let (target, speed) = (c.fixed(b), c.fixed(b + 1));
    let e = c.env();
    let step = psx_math::int32::mul_div_i32(speed, e.dt_scaled, 60 << 16);
    let d = target - e.rotation;
    let ccw = if d < 0 { d < -(180 << 16) } else { d <= 180 << 16 };
    if ccw {
        e.rotation = euler(e.rotation + step);
        if e.rotation > target {
            e.rotation = euler(target);
        }
    } else {
        e.rotation = euler(e.rotation - step);
        if e.rotation < target {
            e.rotation = euler(target);
        }
    }
    R_CONT
}

/// AccelerateVelocity [gameObject, xAccel, yAccel, xMaxSpeed, yMaxSpeed]: each fixed step, each axis that is not None gains
/// its acceleration and is clamped to +-max (DoSetVelocity, OnFixedUpdate, IL). It never finishes.
#[inline(never)]
fn accelerate_velocity(c: &mut Ctx<'_, '_>) -> u16 {
    let b = c.skip();
    if c.phase != PH_FIXED || c.target() != ENT_SELF {
        return R_CONT;
    }
    let mut v = c.env().vel;
    let mut dirty = crate::fsm3::DIRTY_VEL;
    for (k, bit) in [(0u8, crate::fsm3::DIRTY_VEL_X), (1, crate::fsm3::DIRTY_VEL_Y)] {
        if !c.is_none(b + k) {
            let m = c.fixed(b + 2 + k);
            // Mathf.Clamp(v, -m, m): the lower bound is tested first.
            let x = v[k as usize] + c.fixed(b + k);
            v[k as usize] = if x < -m { -m } else if x > m { m } else { x };
            dirty |= bit;
        }
    }
    let e = c.env();
    e.vel = v;
    e.dirty |= dirty;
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
