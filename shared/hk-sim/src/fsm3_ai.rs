//! HKFSM03 family 5: senses, facing, chasing and walking.
use crate::fsm3::{
    r_event, r_stateless, Ctx, PH_COLLISION_ENTER, PH_COLLISION_STAY, PH_ENTER, PH_FIXED, PH_UPDATE, R_CONT,
};
use crate::{WalkState, ONE};
use hk_format::fsm3::{ops::ai, ENT_SELF, F_OWNER, NONE8};
use psx_math::int32::{mul_div_i32, mul_shr_i32};

#[inline(never)]
pub fn entry(c: &mut Ctx<'_, '_>, op: u8) -> u16 {
    if op == ai::WALK_LEFT_RIGHT {
        walk_left_right(c)
    } else if op == ai::GET_DISTANCE {
        get_distance(c)
    } else if op == ai::FACE_DIRECTION {
        face_direction(c)
    } else if op == ai::CHECK_COLLISION_SIDE {
        check_collision_side(c, PH_COLLISION_STAY)
    } else if op == ai::CHECK_COLLISION_SIDE_ENTER {
        check_collision_side(c, PH_COLLISION_ENTER)
    } else if op == ai::IDLE_BUZZ {
        idle_buzz(c)
    } else if op == ai::CHASE_OBJECT {
        chase_object(c)
    } else if op == ai::FACE_OBJECT {
        face_object(c)
    } else if op == ai::CHECK_CAN_SEE_HERO {
        // CheckCanSeeHero [store]
        let v = c.env().can_see_hero;
        c.set_bit(0, v);
        r_stateless(c.flags)
    } else if op == ai::CHECK_ALERT_RANGE {
        // CheckAlertRange [range, store]
        let v = c.env().in_alert_range;
        c.set_bit(1, v);
        r_stateless(c.flags)
    } else if op == ai::GET_CAN_SEE_HERO {
        // GetCanSeeHero [lineOfSightDetector, storeResult]: the detector's answer, false when the object is null (a variable
        // GetComponent never filled, or None).
        let (tag, _) = hk_format::fsm3::split(c.word(0));
        let set = match tag {
            hk_format::fsm3::T_CELL => c.int(0) != 0,
            hk_format::fsm3::T_NONE => false,
            _ => true,
        };
        let v = set && c.env().can_see_hero;
        c.set_bit(1, v);
        r_stateless(c.flags)
    } else if op == ai::DISTANCE_FLY {
        distance_fly(c)
    } else if op == ai::CHECK_TARGET_DIRECTION {
        check_target_direction(c)
    } else if op == ai::FACE_ANGLE {
        // FaceAngle [gameObject, angleOffset]: the z angle becomes the velocity's angle plus the offset (DoAngle, IL: Atan2 of the
        // body's velocity, 0 at rest), on entry and, every frame, each fixed step (it handles FixedUpdate; the light encoder
        // files its everyFrame as an update, which runs it once a frame instead). The actor's own rotation only
        // (`Env::rotation`; the Mosquito's lunge tilt). Finished unless every frame.
        if matches!(c.phase, PH_ENTER | PH_FIXED | PH_UPDATE) && c.target() == hk_format::fsm3::ENT_SELF {
            let offset = c.fixed(c.skip());
            let e = c.env();
            let z = crate::fsm3::atan2_deg(e.vel[1], e.vel[0]) + offset;
            e.rotation = crate::fsm3::euler(z);
        }
        r_stateless(c.flags)
    } else if op == ai::GET_ANGLE_TO_TARGET2_D {
        get_angle_to_target(c)
    } else if op == ai::FIRE_AT_TARGET {
        fire_at_target(c)
    } else if op == ai::DISTANCE_BETWEEN_POINTS2_D {
        // DistanceBetweenPoints2D [distanceResult, point1, point2]: Vector2.Distance.
        let (a, b) = ([c.comp(1, 0), c.comp(1, 1), 0], [c.comp(2, 0), c.comp(2, 1), 0]);
        c.set(0, distance(a, b));
        r_stateless(c.flags)
    } else if op == ai::START_WALKER || op == ai::STOP_WALKER || op == ai::SET_WALKER_FACING {
        walker_action(c, op)
    } else if op == ai::CHECK_ALERT_RANGE_BY_NAME {
        // CheckAlertRangeByName [storeResult, childName]: AlertRange.Find(owner, childName).IsHeroInRange. The tier keeps one
        // alert range per actor (the cook's), so the name picks nothing.
        let v = c.env().in_alert_range;
        c.set_bit(0, v);
        r_stateless(c.flags)
    } else if op == ai::FIND_ALERT_RANGE {
        // FindAlertRange [store, childName]: the radius of the actor's alert circle.
        let r = c.env().alert_range;
        c.set(0, r);
        r_stateless(c.flags)
    } else {
        R_CONT
    }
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

/// WalkLeftRight of the owner [walkSpeed, spriteFacesLeft, groundLayer, turnDelay, walkAnim, turnAnim,
/// startLeft, startRight, keepDirection]: the Walker's heading, turns and speed. It never finishes.
/// The speed and sprite contract are the cook's to check; the body's own parameters carry them.
#[inline(never)]
fn walk_left_right(c: &mut Ctx<'_, '_>) -> u16 {
    let b = c.skip();
    let (left, right, keep) = (c.bit(b + 6), c.bit(b + 7), c.bit(b + 8));
    if c.phase == PH_ENTER {
        if !keep && (left || right) {
            c.env().walk = WalkState::new(if left { -1 } else { 1 }, false);
        }
    } else if c.phase == PH_UPDATE {
        let delay = c.fixed(b + 3);
        let e = c.env();
        let mut p = e.walk_params;
        p.turn_cooldown_ticks = ((delay * 60 + 65535) >> 16) as u16;
        let (g, w, l) = e.senses;
        e.velocity = e.walk.tick(p, g, w, l);
    }
    R_CONT
}

/// Euclidean distance of two points, exact to the Q16.16 floor of the root of the exact squared sum.
#[inline(never)]
pub fn distance(a: [i32; 3], b: [i32; 3]) -> i32 {
    let mut squared = psx_math::WideU::ZERO;
    for i in 0..3 {
        let delta = a[i].abs_diff(b[i]);
        squared = squared.add(psx_math::WideU::mul(delta, delta));
    }
    squared.isqrt().min(i32::MAX as u32) as i32
}

/// GetDistance [gameObject, target, storeResult].
#[inline(never)]
fn get_distance(c: &mut Ctx<'_, '_>) -> u16 {
    let b = c.skip();
    let (a, t) = (c.target(), c.obj(b));
    let d = distance(c.env().position_of(a), c.env().position_of(t));
    c.set(b + 1, d);
    r_stateless(c.flags)
}

/// FaceDirection [gameObject, spriteFacesRight, playNewAnimation, clip, pauseBetweenTurns, pauseTime, slot]:
/// face the way the body is moving (left when it is not moving), and after a turn hold the new facing for
/// `pauseTime`. The pause timer is the action's own and survives leaving the state.
#[inline(never)]
fn face_direction(c: &mut Ctx<'_, '_>) -> u16 {
    let b = c.skip();
    let slot = c.int(b + 5) as u8;
    let pause = c.scratch8(slot);
    let pausing = c.bit(b + 3);
    if pause > 0 && pausing {
        c.set_scratch8(slot, pause - 1);
        return r_stateless(c.flags);
    }
    let e = c.env();
    let want: i8 = if e.vel[0] > 0 { 1 } else { -1 };
    if want != e.facing {
        e.facing = want;
        e.dirty |= crate::fsm3::DIRTY_FACING;
        let clip = c.int(b + 2) as u32;
        let play = c.bit(b + 1);
        // The cook bounds the pause to 4 seconds, so the tick count fits a byte.
        let hold = ((c.fixed(b + 4).max(0) * 60 + 32768) >> 16) as u8;
        c.set_scratch8(slot, hold);
        if play {
            c.play(clip, 0);
        }
    } else if pause > 0 {
        c.set_scratch8(slot, pause - 1);
    }
    r_stateless(c.flags)
}

/// FaceObject [gameObject, target, spriteFacesRight, playNewAnimation, clip, resetFrame]: turn to the target.
#[inline(never)]
fn face_object(c: &mut Ctx<'_, '_>) -> u16 {
    let b = c.skip();
    let target = c.obj(b);
    let at = c.env().position_of(target)[0];
    let e = c.env();
    let (was, now) = (e.facing, if at > e.pos[0] { 1 } else { -1 });
    e.facing = now;
    e.dirty |= crate::fsm3::DIRTY_FACING;
    // A flip plays `newAnimationClip` when `playNewAnimation` is set (DoFace, IL); an unknown facing (0) is not a flip.
    if was != 0 && was != now && c.bit(b + 2) {
        let clip = c.int(b + 3) as u32;
        c.play(clip, 0);
    }
    r_stateless(c.flags)
}

/// CheckCollisionSide and its Enter form [up, right, down, left outputs, up, right, down, left events, otherLayer,
/// otherLayerNumber, ignoreTriggers]: the first contacted side, in that order, that has an event raises it. They never finish.
/// The sides are probed on the Terrain layer (8) unless `otherLayer` names another (Assembly-CSharp.dll `DoCollisionStay2D`,
/// `CheckTouching`); the tier's contacts are terrain, so a side probed on another layer (the Roller's Enemies, 11, and Soft
/// Terrain, 25) finds nothing. Terrain has no triggers, so `ignoreTriggers` changes nothing.
#[inline(never)]
fn check_collision_side(c: &mut Ctx<'_, '_>, listening: u8) -> u16 {
    if c.phase == listening && (!c.bit(8) || c.int(9) == 8) {
        let bits = c.env().contacts;
        for side in 0..4u8 {
            if bits & (1 << side) != 0 {
                let e = c.event(4 + side);
                if e != NONE8 {
                    return r_event(e);
                }
            }
        }
    }
    R_CONT
}

/// A Random.Range over Q16.16 values from the tree's generator.
#[inline(never)]
fn range(c: &mut Ctx<'_, '_>, low: i32, high: i32) -> i32 {
    let draw = (c.rand() >> 8) as i32;
    low + mul_shr_i32(draw, high - low, 24)
}

/// IdleBuzz [gameObject, waitMin, waitMax, speedMax, accelerationMax, roamingRange, slot]: roam around the
/// point it was entered at. The scratch bytes hold start x, start y (32 bits each), acceleration x, y (16 bits) and the wait left
/// (32 bits); they are the action's own across visits. One call is one fixed step; entering the state re-samples the origin
/// and runs one step.
#[inline(never)]
fn idle_buzz(c: &mut Ctx<'_, '_>) -> u16 {
    if c.phase != PH_ENTER && c.phase != PH_FIXED {
        return R_CONT;
    }
    let b = c.skip();
    let slot = c.int(b + 5) as u8;
    let (wait_min, wait_max) = (c.fixed(b), c.fixed(b + 1));
    let (speed_max, accel_max, roaming) = (c.fixed(b + 2), c.fixed(b + 3), c.fixed(b + 4));
    let pos = c.env().pos;
    if c.phase == PH_ENTER {
        c.set_scratch32(slot, pos[0]);
        c.set_scratch32(slot + 4, pos[1]);
    }
    let mut v = c.env().vel;
    let start = [c.scratch32(slot), c.scratch32(slot + 4)];
    let mut accel = [c.scratch16(slot + 8) as i32, c.scratch16(slot + 10) as i32];
    let mut wait = c.scratch32(slot + 12);
    for axis in 0..2 {
        let low = pos[axis] < start[axis] - roaming;
        let high = pos[axis] > start[axis] + roaming;
        if (low && v[axis] < 0) || (high && v[axis] > 0) {
            accel[axis] = if low { accel_max } else { -accel_max } / 2000;
            v[axis] = mul_div_i32(v[axis], 8, 9);
            wait = range(c, wait_min, wait_max);
        }
    }
    if wait <= 0 {
        for axis in 0..2 {
            let (lo, hi) = if pos[axis] < start[axis] - roaming {
                (0, accel_max)
            } else if pos[axis] > start[axis] + roaming {
                (-accel_max, 0)
            } else {
                (-accel_max, accel_max)
            };
            accel[axis] = range(c, lo, hi) / 2000;
        }
        wait = range(c, wait_min, wait_max);
    }
    if wait > 0 {
        wait -= ONE / 50;
    }
    for axis in 0..2 {
        v[axis] = (v[axis] + accel[axis]).clamp(-speed_max, speed_max);
    }
    c.env().vel = v;
    c.env().dirty |= crate::fsm3::DIRTY_VEL;
    c.set_scratch16(slot + 8, accel[0] as i16);
    c.set_scratch16(slot + 10, accel[1] as i16);
    c.set_scratch32(slot + 12, wait);
    R_CONT
}

/// ChaseObject [gameObject, target, speedMax, acceleration, targetSpread, spreadResetTimeMin, spreadResetTimeMax, slot]: every
/// fixed step, and on entry (`DoBuzz`): with a positive `targetSpread`, once the timer reaches the reset time a new spread is
/// drawn in [-targetSpread, targetSpread] on each axis, the timer cleared and the reset time drawn between its ends, and
/// otherwise the timer gains the 0.02 s step; then each axis's velocity gains `acceleration` toward the target plus its
/// spread (less while the body is not short of it) and is held to `speedMax`. The scratch words are the action's own
/// fields (spread x, y, timer, reset time; Q16.16 units and seconds), kept across visits and zero at the start, so the
/// first step draws. It never finishes.
#[inline(never)]
fn chase_object(c: &mut Ctx<'_, '_>) -> u16 {
    if c.phase != PH_ENTER && c.phase != PH_FIXED {
        return R_CONT;
    }
    let b = c.skip();
    let target = c.obj(b);
    let (speed_max, accel, spread) = (c.fixed(b + 1), c.fixed(b + 2), c.fixed(b + 3));
    let slot = c.int(b + 6) as u8;
    if spread > 0 {
        let (timer, reset) = (c.scratch32(slot + 8), c.scratch32(slot + 12));
        if timer < reset {
            c.set_scratch32(slot + 8, timer + 1311);
        } else {
            let sx = range(c, -spread, spread);
            let sy = range(c, -spread, spread);
            let (lo, hi) = (c.fixed(b + 4), c.fixed(b + 5));
            let next = range(c, lo, hi);
            c.set_scratch32(slot, sx);
            c.set_scratch32(slot + 4, sy);
            c.set_scratch32(slot + 8, 0);
            c.set_scratch32(slot + 12, next);
        }
    }
    let off = if spread > 0 { [c.scratch32(slot), c.scratch32(slot + 4)] } else { [0, 0] };
    let to = c.env().position_of(target);
    let e = c.env();
    e.dirty |= crate::fsm3::DIRTY_VEL;
    for axis in 0..2 {
        let step = if e.pos[axis] < to[axis] + off[axis] { accel } else { -accel };
        e.vel[axis] = (e.vel[axis] + step).clamp(-speed_max, speed_max);
    }
    R_CONT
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

/// DistanceFly [gameObject, target, distance, speedMax, acceleration, targetsHeight, height]: on entry and every fixed step,
/// each axis's velocity gains `acceleration` toward the target while farther than `distance` and away from it while not
/// (with `targetsHeight` the vertical axis seeks the target's height plus `height` instead, and stops at it), then each
/// is held to `speedMax`. It never finishes.
#[inline(never)]
fn distance_fly(c: &mut Ctx<'_, '_>) -> u16 {
    if c.phase != PH_ENTER && c.phase != PH_FIXED {
        return R_CONT;
    }
    let b = c.skip();
    let (me, you) = (c.target(), c.obj(b));
    let (keep, max, accel, height_mode, height) = (c.fixed(b + 1), c.fixed(b + 2), c.fixed(b + 3), c.bit(b + 4), c.fixed(b + 5));
    let (a, t) = (c.env().position_of(me), c.env().position_of(you));
    let far = distance([a[0], a[1], 0], [t[0], t[1], 0]) > keep;
    let toward = |s: i32, d: i32| if (s < d) == far { accel } else { -accel };
    let e = c.env();
    let mut v = e.vel;
    v[0] += toward(a[0], t[0]);
    if height_mode {
        let goal = t[1] + height;
        if a[1] < goal {
            v[1] += accel;
        }
        if a[1] > goal {
            v[1] -= accel;
        }
    } else {
        v[1] += toward(a[1], t[1]);
    }
    e.vel = [v[0].clamp(-max, max), v[1].clamp(-max, max)];
    e.dirty |= crate::fsm3::DIRTY_VEL | crate::fsm3::DIRTY_VEL_X | crate::fsm3::DIRTY_VEL_Y;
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
