//! HKFSM03 aiming and tween actions, apart from the rest of families 4 (transform) and 5 (AI) so a room carries their code
//! only where its trees reach one of them (host/code_modules.py `split_ops` reads `TRANSFORM` and `AI` below): iTween's
//! turns, scales and moves with their easing, turning smoothly to a target, and aiming and firing at one. The kernel sends
//! an action here when its op is listed (`fsm3::dispatch`).
use crate::fsm3::{euler, r_stateless, r_with, Ctx, PH_ENTER, PH_UPDATE, R_CONT};
use hk_format::fsm3::{ops::ai, ops::transform};
use psx_math::int32::mul_shr_i32;

/// The transform actions (family 4) this module holds.
pub const TRANSFORM: &[u8] = &[
    transform::I_TWEEN_MOVE_BY,
    transform::I_TWEEN_ROTATE_TO,
    transform::ROTATE_TO,
    transform::I_TWEEN_SCALE_TO,
    transform::LOOK_AT2D_GAME_OBJECT_SMOOTH,
];
/// The AI actions (family 5) this module holds.
pub const AI: &[u8] = &[
    ai::FIRE_AT_TARGET,
    ai::GET_ANGLE_TO_TARGET2_D,
];
const TRANSFORM_BITS: [u32; 2] = crate::fsm3::op_bits(TRANSFORM);
const AI_BITS: [u32; 2] = crate::fsm3::op_bits(AI);

/// Whether this module holds action `op` of `family` (4 or 5). Inlined into the resident kernel.
#[inline(always)]
pub fn holds(family: u8, op: u8) -> bool {
    crate::fsm3::op_in(if family == 4 { TRANSFORM_BITS } else { AI_BITS }, op)
}

#[inline(never)]
pub fn transform(c: &mut Ctx<'_, '_>, op: u8) -> u16 {
    if op == transform::I_TWEEN_ROTATE_TO {
        i_tween_rotate_to(c)
    } else if op == transform::ROTATE_TO {
        rotate_to(c)
    } else if op == transform::I_TWEEN_SCALE_TO {
        i_tween_scale_to(c)
    } else if op == transform::I_TWEEN_MOVE_BY {
        i_tween_move_by(c)
    } else if op == transform::LOOK_AT2D_GAME_OBJECT_SMOOTH {
        look_at_smooth(c)
    } else {
        R_CONT
    }
}

#[inline(never)]
pub fn ai(c: &mut Ctx<'_, '_>, op: u8) -> u16 {
    if op == ai::GET_ANGLE_TO_TARGET2_D {
        get_angle_to_target(c)
    } else if op == ai::FIRE_AT_TARGET {
        fire_at_target(c)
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
            let cos = (crate::fixed::cos_q12((mul_shr_i32(p, 2048, 16) as u16) & 4095) as i32) << 4;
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
    let p = crate::fixed::mul_div_i32(elapsed, 1 << 16, total.max(1));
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
    let p = if done { 1 << 16 } else { crate::fixed::mul_div_i32(run, 1 << 16, total.max(1)) };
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
            let len = crate::fixed::isqrt(w(v[0]).add(w(v[1])).add(w(v[2]))).min(i32::MAX as u32) as i32;
            crate::fixed::mul_div_i32(len, 60 << 16, c.fixed(4).max(1))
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
    let p = if done { 1 << 16 } else { crate::fixed::mul_div_i32(elapsed, 1 << 16, total) };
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

/// GetAngleToTarget2D of the owner [target, offsetX, offsetY, storeAngle]: `Atan2` from the object to the target plus the
/// offset, in degrees, brought into [0, 360) (Assembly-CSharp.dll `DoGetAngle`). Finished unless every frame.
#[inline(never)]
fn get_angle_to_target(c: &mut Ctx<'_, '_>) -> u16 {
    let b = c.skip();
    let (me, you) = (c.target(), c.obj(b));
    let (ox, oy) = (if c.is_none(b + 1) { 0 } else { c.fixed(b + 1) }, if c.is_none(b + 2) { 0 } else { c.fixed(b + 2) });
    let e = c.env();
    let (a, t) = (e.position_of(me), e.position_of(you));
    let mut deg = crate::fsm3::atan2_deg(t[1] + oy - a[1], t[0] + ox - a[0]);
    while deg < 0 {
        deg += 360 << 16;
    }
    c.set(b + 3, deg);
    r_stateless(c.flags)
}

/// FireAtTarget [gameObject, target, speed, position, spread]: on the object CreateObject made this step, a request
/// (`Env::spawn`): the adapter aims it from where it makes it at the target's position plus `position`, turned by a
/// `Random.Range(-spread, spread)` draw, at `speed` (Assembly-CSharp.dll `DoSetVelocity`). On any other object it does
/// nothing on this tier. Finished unless every frame.
#[inline(never)]
fn fire_at_target(c: &mut Ctx<'_, '_>) -> u16 {
    if c.obj(0) == crate::fsm3::ENT_SPAWNED {
        let target = c.obj(1);
        let (speed, spread) = (c.fixed(2), if c.is_none(4) { 0 } else { c.fixed(4) });
        let offset = if c.is_none(3) { [0; 2] } else { [c.comp(3, 0), c.comp(3, 1)] };
        let s = &mut c.env().spawn;
        s.target = target;
        s.speed = speed;
        s.spread = spread;
        s.offset = offset;
    }
    r_stateless(c.flags)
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
    let step = crate::fixed::mul_div_i32(speed, e.dt_scaled, 60 << 16);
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
