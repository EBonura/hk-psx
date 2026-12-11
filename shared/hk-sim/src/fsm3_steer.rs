//! HKFSM03 steering actions, apart from the rest of families 4 (transform) and 5 (AI) so a room carries their code only
//! where its trees reach one of them (host/code_modules.py `split_ops` reads `TRANSFORM` and `AI` below): forces,
//! acceleration and constraints, turning to an angle, the target's side, and the WalkerActions with the shared Walker (the
//! module carries it and the Walker families' adapter). The kernel sends an action here when its op is listed
//! (`fsm3::dispatch`).
use crate::fsm3::{euler, r_stateless, Ctx, PH_ENTER, PH_FIXED, PH_UPDATE, R_CONT};
use hk_format::fsm3::{ops::ai, ops::transform, ENT_SELF, F_OWNER, NONE8};

/// The transform actions (family 4) this module holds.
pub const TRANSFORM: &[u8] = &[
    transform::ACCELERATE_VELOCITY,
    transform::ADD_FORCE2D,
    transform::CONSTRAIN_MOVEMENT,
    transform::ROTATE_TO,
];
/// The AI actions (family 5) this module holds.
pub const AI: &[u8] = &[
    ai::CHECK_TARGET_DIRECTION,
    ai::SET_WALKER_FACING,
    ai::START_WALKER,
    ai::STOP_WALKER,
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
    if op == transform::ACCELERATE_VELOCITY {
        accelerate_velocity(c)
    } else if op == transform::ROTATE_TO {
        rotate_to(c)
    } else if op == transform::ADD_FORCE2D {
        add_force2d(c)
    } else if op == transform::CONSTRAIN_MOVEMENT {
        constrain_movement(c)
    } else {
        R_CONT
    }
}

#[inline(never)]
pub fn ai(c: &mut Ctx<'_, '_>, op: u8) -> u16 {
    if op == ai::CHECK_TARGET_DIRECTION {
        check_target_direction(c)
    } else if op == ai::START_WALKER || op == ai::STOP_WALKER || op == ai::SET_WALKER_FACING {
        walker_action(c, op)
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

/// The WalkerAction family on the owner's Walker (walker.rs), as `WalkerAction.OnEnter`/`OnUpdate` apply them:
/// StartWalker [walkRight], StopWalker [], SetWalkerFacing [walkRight, randomStartDir]. Their FsmOwnerDefault is the base
/// class's field, so it comes last; when it names another object (no Walker on this tier) nothing happens. Finished
/// unless it runs every frame.
#[inline(never)]
fn walker_action(c: &mut Ctx<'_, '_>, op: u8) -> u16 {
    let own = if op == ai::START_WALKER {
        1
    } else if op == ai::STOP_WALKER {
        0
    } else {
        2
    };
    let on_self = c.flags & F_OWNER != 0 || c.obj(own) == ENT_SELF;
    let walker = c.env().walker;
    if !on_self || walker.is_null() {
        return r_stateless(c.flags);
    }
    let (none, right, random) = (c.is_none(0), c.bit(0), op == ai::SET_WALKER_FACING && c.bit(1));
    let facing: i8 = if right { 1 } else { -1 };
    // SAFETY: the adapter points `env.walker` at its own Walker for the length of the step; `Env` does not hold it otherwise.
    let w = unsafe { &mut *walker };
    let env = c.env();
    if op == ai::START_WALKER {
        // `walkRight` None: StartMoving; else Go that way. Then ClearTurnCooldown.
        if none {
            w.start_moving(env);
        } else {
            w.go(env, facing);
        }
        w.clear_turn_cooldown();
    } else if op == ai::STOP_WALKER {
        w.stop(env, crate::walker::CONTROLLED);
    } else if random {
        let f = w.random_facing();
        w.change_facing(f);
    } else if !none {
        w.change_facing(facing);
    }
    r_stateless(c.flags)
}

/// CheckTargetDirection [gameObject, target, aboveEvent, belowEvent, rightEvent, leftEvent, aboveBool, belowBool, rightBool,
/// leftBool]: in the IL's order right, left, above, below, each bool takes whether the target is that way (strictly) and the
/// side's event is raised; the first raised is this action's, any later one is queued after the pass.
#[inline(never)]
fn check_target_direction(c: &mut Ctx<'_, '_>) -> u16 {
    let b = c.skip();
    let (me, you) = (c.target(), c.obj(b));
    let (a, t) = (c.env().position_of(me), c.env().position_of(you));
    // Operand offsets of (event, bool) from `b`, in the order the original tests them.
    let sides = [(3u8, t[0] > a[0]), (4, t[0] < a[0]), (1, t[1] > a[1]), (2, t[1] < a[1])];
    let mut first = NONE8;
    for (k, on) in sides {
        c.set_bit(b + 4 + k, on);
        let e = c.event(b + k);
        if on && e != NONE8 {
            if first == NONE8 {
                first = e;
            } else {
                let f = c.f;
                c.send(e, f, 0);
            }
        }
    }
    crate::fsm3::r_with(r_stateless(c.flags) & crate::fsm3::R_FIN != 0, first)
}
