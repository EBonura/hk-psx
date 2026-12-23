//! HKFSM03 family 8: objects and spawning.
use crate::fsm3::{r_stateless, Ctx, R_CONT};
use crate::fsm3::{KID_GONE, KID_ON};
use hk_format::fsm3::{ops::object, ENT_CAGE, ENT_CAMERA, ENT_SELF};

#[inline(never)]
pub fn entry(c: &mut Ctx<'_, '_>, op: u8) -> u16 {
    if op == object::GET_OWNER {
        // GetOwner [store]: the GameObject the FSM is attached to (the actor, or the child whose FSM it is).
        let owner = c.t.bank.owner(c.f);
        c.set_obj(0, owner);
        r_stateless(c.flags)
    } else if op == object::FLING_OBJECTS_FROM_GLOBAL_POOL {
        fling(c, false)
    } else if op == object::FLING_OBJECTS_FROM_GLOBAL_POOL_VEL {
        fling(c, true)
    } else if op == object::GET_CHILD_COUNT {
        // GetChildCount [gameObject, storeResult]: the children the tree names on the actor (`Env::points`), or the cage's
        // children still in it (`Env::cage`); another object has none this tier knows. It always finishes (an unset object
        // stores nothing).
        let b = c.skip();
        let t = c.target();
        let n = if t == ENT_SELF {
            c.env().point_count as i32
        } else if t == ENT_CAGE {
            c.env().cage.count_ones() as i32
        } else {
            0
        };
        c.set(b, n);
        crate::fsm3::R_FIN
    } else if op == object::GET_RANDOM_CHILD {
        // GetRandomChild [gameObject, storeResult]: child `Random.Range(0, childCount)` of the actor, as the handle the tree
        // names it by. With no child it draws nothing and stores nothing. It always finishes.
        // Of the cage, the k-th child still in it (by bit, which is the cage's authored order; the original's order is its
        // transform's, which a returning child joins at the end).
        let b = c.skip();
        let t = c.target();
        let cage = c.env().cage;
        let n = if t == ENT_SELF {
            c.env().point_count as i32
        } else if t == ENT_CAGE {
            cage.count_ones() as i32
        } else {
            0
        };
        if n > 0 {
            let draw = (c.rand() >> 8) as i32;
            let k = psx_math::int32::mul_shr_i32(draw, n, 24) as u32;
            let child = if t == ENT_CAGE { hk_format::fsm3::ENT_CAGE_CHILD + nth_bit(cage, k) } else { c.env().child(k as usize) };
            c.set_obj(b, child);
        }
        crate::fsm3::R_FIN
    } else if op == object::DESTROY_SELF {
        // DestroySelf [detachChildren]: the FSM's GameObject is destroyed (and its children detached first when asked): the
        // actor's is a request; a child's leaves it gone.
        let detach = c.bit(0);
        let owner = c.t.bank.owner(c.f);
        destroy(c, owner, detach);
        crate::fsm3::R_FIN
    } else if op == object::DESTROY_OBJECT {
        // DestroyObject [gameObject, delay, detachChildren]: as DestroySelf, of the object named (the cook admits no delay). An
        // unset object is nothing to destroy. It always finishes.
        let t = c.obj(0);
        let detach = c.bit(2);
        destroy(c, t, detach);
        crate::fsm3::R_FIN
    } else if op == object::ACTIVATE_ALL_CHILDREN || op == object::SET_PARENT {
        // ActivateAllChildren [gameObject, activate] and SetParent [gameObject, parent, resetLocalPosition, resetLocalRotation]:
        // the tier keeps no hierarchy and its child FSMs run with the actor, so neither changes what it runs. They finish.
        crate::fsm3::R_FIN
    } else if op == object::DETACH_CHILDREN {
        // DetachChildren [gameObject]: the actor's children leave it (a request; the tier keeps no hierarchy). It always
        // finishes.
        if c.target() == ENT_SELF {
            c.env().dirty |= crate::fsm3::DIRTY_DETACH_CHILDREN;
        }
        crate::fsm3::R_FIN
    } else if op == object::CREATE_OBJECT || op == object::SPAWN_OBJECT_FROM_GLOBAL_POOL {
        // CreateObject [gameObject, spawnPoint, position, rotation, storeObject, networkInstantiate, networkGroup] and
        // SpawnObjectFromGlobalPool [gameObject, spawnPoint, position, rotation, storeObject]: a request (`Env::spawn`) the
        // adapter turns into the prefab's object at the spawn point after the pass; `storeObject` takes `ENT_SPAWNED`, which
        // the actions after it in the step (FireAtTarget) name; a None store keeps nothing. With a spawn point, `position` is
        // an offset from it and the rotation is the point's unless `rotation` is given; with none, `position` is the world
        // position (the origin when None) and the rotation is `rotation`'s or none (PlayMaker.dll and Assembly-CSharp.dll
        // `OnEnter`). The object turns about z only, so the rotation's x and y are dropped. It always finishes.
        let (prefab, point) = (c.obj(0), c.obj(1));
        let mut how = 0;
        if c.is_none(1) {
            how |= crate::fsm3::SPAWN_NO_POINT;
        }
        let place = if c.is_none(2) { [0; 2] } else { [c.comp(2, 0), c.comp(2, 1)] };
        let rotation = if c.is_none(3) {
            0
        } else {
            how |= crate::fsm3::SPAWN_TURNED;
            c.comp(3, 2)
        };
        let s = &mut c.env().spawn;
        *s = crate::fsm3::Spawn { count: 1, prefab, point, place, rotation, how, ..crate::fsm3::Spawn::NONE };
        c.set_obj(4, crate::fsm3::ENT_SPAWNED);
        crate::fsm3::R_FIN
    } else if op == object::ACTIVATE_GAME_OBJECT {
        // ActivateGameObject [gameObject, activate, recursive, resetOnExit]: switching one of the actor's children on is a
        // request (`FX_CHILD_ON`, an effect sprite the adapter presents); the tier keeps no other objects. Finished unless
        // every frame.
        // A child the adapter keeps (`Env::kids`) stays switched as set, unless it was destroyed.
        let t = c.obj(0);
        let on = c.bit(1);
        if t != ENT_SELF && c.env().point(t).is_some() && on {
            c.env().fx |= crate::fsm3::FX_CHILD_ON;
        }
        if let Some(k) = c.env().kid(t) {
            if k.flags & KID_GONE == 0 {
                k.flags = if on { k.flags | KID_ON } else { k.flags & !KID_ON };
            }
        }
        r_stateless(c.flags)
    } else if op == object::GET_HERO {
        // GetHero [storeResult]: HeroController.instance's GameObject. It always finishes.
        c.set_obj(0, hk_format::fsm3::ENT_HERO);
        crate::fsm3::R_FIN
    } else if op == object::FIND_GAME_OBJECT {
        // FindGameObject [objectName, withTag, store]: the cook admits the camera query, the hero's tag, "Player", which it
        // writes as INLINE 1, and the Hatcher cage's, "Extra Tag", INLINE 2.
        let w = c.word(1);
        let found = if w == hk_format::fsm3::operand(hk_format::fsm3::T_INLINE, 1) {
            hk_format::fsm3::ENT_HERO
        } else if w == hk_format::fsm3::operand(hk_format::fsm3::T_INLINE, 2) {
            ENT_CAGE
        } else {
            ENT_CAMERA
        };
        c.set_obj(2, found);
        r_stateless(c.flags)
    } else if op == object::GET_PARENT {
        // GetParent [gameObject, store]: the parent of every child object this tier runs is the actor.
        c.set_obj(c.skip(), ENT_SELF);
        r_stateless(c.flags)
    } else if op == object::FIND_CHILD {
        // FindChild [gameObject, childName, store]: the cook resolved the name to the child's entity handle (INLINE), or to None
        // where the object has no such child (`Transform.Find` returns null).
        let b = c.skip();
        let kid = if c.is_none(b) { hk_format::fsm3::NONE8 } else { c.int(b) as u8 };
        c.set_obj(b + 1, kid);
        r_stateless(c.flags)
    } else {
        R_CONT
    }
}

/// Destroy object `t`: the actor (a request, `DIRTY_DESTROY`), or a child the adapter keeps (gone and off for good).
#[inline(never)]
fn destroy(c: &mut Ctx<'_, '_>, t: u8, detach: bool) {
    let e = c.env();
    if t == ENT_SELF {
        e.dirty |= crate::fsm3::DIRTY_DESTROY | if detach { crate::fsm3::DIRTY_DETACH_CHILDREN } else { 0 };
    } else if let Some(k) = e.kid(t) {
        k.flags = KID_GONE;
    }
}

/// FlingObjectsFromGlobalPool [gameObject, spawnPoint, position, spawnMin, spawnMax, speedMin, speedMax, angleMin, angleMax,
/// originVariationX, originVariationY, FSM, FSMEvent]: a request (crate::fling) with the count drawn; the tree's generator
/// moves past the objects' own draws. The pooled prefab is the cook's to name by the variable slot, as this tier keeps no
/// prefab objects (so the original's null test of `gameObject` is the cook's: a family whose slot is empty flings nothing
/// there). The FSM event sent to each spawned object is the adapter's. It always finishes.
///
/// FlingObjectsFromGlobalPoolVel [gameObject, spawnPoint, position, spawnMin, spawnMax, speedMinX, speedMaxX, speedMinY,
/// speedMaxY, originVariationX, originVariationY] is the same action with the body's velocity drawn per axis instead of
/// by heading (`cartesian`): operands 5 to 8 are the x range then the y range, and it has no FSM event.
#[inline(never)]
fn fling(c: &mut Ctx<'_, '_>, cartesian: bool) -> u16 {
    let (tag, slot) = hk_format::fsm3::split(c.word(0));
    if tag != hk_format::fsm3::T_OBJ {
        return crate::fsm3::R_FIN;
    }
    let point = c.obj(1);
    let mut origin = [0, 0];
    if point != hk_format::fsm3::NONE8 {
        let p = c.env().position_of(point);
        origin = [p[0], p[1]];
    }
    if !c.is_none(2) {
        origin = [origin[0] + c.comp(2, 0), origin[1] + c.comp(2, 1)];
    }
    let (min, max) = (c.int(3), c.int(4));
    let draw = (c.rand() >> 8) as i32;
    let count = (min + psx_math::int32::mul_shr_i32(draw, max + 1 - min, 24)).clamp(0, 255);
    let seed = c.rand_state();
    for _ in 0..count as usize * crate::fling::DRAWS_PER_OBJECT {
        c.rand();
    }
    let request = crate::fling::Fling {
        object: slot as u8,
        count: count as u8,
        origin,
        speed: [c.fixed(5), c.fixed(6)],
        angle: [c.fixed(7), c.fixed(8)],
        variation: [c.fixed(9), c.fixed(10)],
        seed,
        cartesian,
    };
    c.env().fling = request;
    crate::fsm3::R_FIN
}

/// The bit number of the `k`-th set bit of `m` (k counts from 0; `k` < the bits set).
#[inline(never)]
fn nth_bit(m: u32, k: u32) -> u8 {
    let mut left = k;
    for bit in 0..32u8 {
        if m >> bit & 1 != 0 {
            if left == 0 {
                return bit;
            }
            left -= 1;
        }
    }
    0
}
