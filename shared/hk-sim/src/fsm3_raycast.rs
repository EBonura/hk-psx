//! HKFSM03 family 6: raycasts against the room's terrain (`Env::terrain`).
//!
//! RayCast2d as Assembly-CSharp.dll's IL has it (`OnEnter`, `OnUpdate`, `DoRaycast`; `ActionHelpers.LayerArrayToLayerMask`):
//! the ray starts at `fromPosition`, plus the `fromGameObject`'s position when there is one; its direction is `direction`
//! normalized (`Space.Self` turns it by the `fromGameObject`'s rotation, which on this tier is the actor's for the actor and
//! its children, and ignores scale); its length is `distance`, or unbounded when that is not positive; nothing is cast when
//! |distance| is below `Mathf.Epsilon`.
//! The nearest hit sets `storeDidHit`, the point, normal, distance and fraction, and raises `hitEvent`; no hit clears
//! `storeDidHit` alone. With `repeatInterval` 0 the action finishes on entry, otherwise it casts again every
//! `repeatInterval` updates.
//!
//! The port's colliders on layer Terrain (8) are the room's terrain edges, so a mask that takes layer 8 casts against
//! them; other layers have no colliders on this tier. An unbounded ray is cut at `RAY_CAP`. A ray along an edge (parallel
//! and overlapping) does not hit it.
use crate::fsm3::{r_with, Ctx, PH_ENTER, R_CONT};
use hk_format::fsm3::{ops::raycast, NONE8};
use crate::fixed::mul_div_i32;
use psx_math::int32::mul_shr_i32;
use psx_math::{Wide, WideU};

/// An unbounded ray's length on this tier (Q16.16): 512 units, past any room.
pub const RAY_CAP: i32 = 512 << 16;
/// `Physics2D.DefaultRaycastLayers` (every layer but Ignore Raycast), which an empty or all-clear mask stands for.
const DEFAULT_LAYERS: u32 = !(1 << 2);
const TERRAIN_LAYER: u32 = 8;

#[inline(never)]
pub fn entry(c: &mut Ctx<'_, '_>, op: u8) -> u16 {
    if op == raycast::RAY_CAST2D || op == raycast::RAY_CAST2D_V2 {
        ray_cast2d(c, op == raycast::RAY_CAST2D_V2)
    } else if op == raycast::BOUNDS_BOX_COLLIDER {
        // BoundsBoxCollider [gameObject1, scaleVector2, scaleX, scaleY]: the named collider's bounds size, which the actor
        // supplies (`Env::bounds`), into each output that is set (GetEm, IL). Finishes unless everyFrame.
        let b = c.skip();
        let size = c.env().bounds;
        if !c.is_none(b) {
            c.set_comp(b, 0, size[0]);
            c.set_comp(b, 1, size[1]);
        }
        for k in 0..2u8 {
            if !c.is_none(b + 1 + k) {
                c.set(b + 1 + k, size[k as usize]);
            }
        }
        crate::fsm3::r_stateless(c.flags)
    } else {
        R_CONT
    }
}

/// A ray's nearest hit on a terrain edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hit {
    /// The edge's index.
    pub edge: usize,
    /// Where along the ray, Q16.16 (0 at the start, 1 at its end).
    pub fraction: i32,
    pub distance: i32,
    pub point: [i32; 2],
    /// The edge's unit normal, on the side the ray came from.
    pub normal: [i32; 2],
}

/// The nearest edge the segment from `from` along unit `dir` for `length` crosses (Q16.16 throughout). Exact: the
/// parameters are compared as ratios of 64-bit cross products.
#[inline(never)]
pub fn cast(edges: &[[i32; 4]], from: [i32; 2], dir: [i32; 2], length: i32) -> Option<Hit> {
    let r = [mul_shr_i32(dir[0], length, 16), mul_shr_i32(dir[1], length, 16)];
    if r == [0, 0] {
        return None;
    }
    let mut best: Option<(WideU, WideU, usize)> = None;
    for (i, e) in edges.iter().enumerate() {
        let s = [e[2] - e[0], e[3] - e[1]];
        if s == [0, 0] {
            continue;
        }
        let mut denom = Wide::mul(r[0], s[1]).mul_sub(r[1], s[0]);
        if denom.is_zero() {
            continue;
        }
        let q = [e[0] - from[0], e[1] - from[1]];
        let mut t = Wide::mul(q[0], s[1]).mul_sub(q[1], s[0]);
        let mut u = Wide::mul(q[0], r[1]).mul_sub(q[1], r[0]);
        if denom.is_negative() {
            denom = denom.negate();
            t = t.negate();
            u = u.negate();
        }
        if t.is_negative() || u.is_negative() || t.sub_w(denom).is_positive() || u.sub_w(denom).is_positive() {
            continue;
        }
        let (t, d) = (t.cast_unsigned(), denom.cast_unsigned());
        let nearer = match best {
            None => true,
            Some((bt, bd, _)) => WideU::cmp_ratio(t, d, bt, bd) == core::cmp::Ordering::Less,
        };
        if nearer {
            best = Some((t, d, i));
        }
    }
    let (t, d, i) = best?;
    // `v * t / d` for 0 <= t <= d, exact to the floor of its magnitude.
    let part = |v: i32| {
        let m = t.scale_by_ratio(v.unsigned_abs(), d) as i32;
        if v < 0 {
            -m
        } else {
            m
        }
    };
    let e = edges[i];
    let s = [e[2] - e[0], e[3] - e[1]];
    let mut normal = [-s[1], s[0]];
    if Wide::mul(normal[0], r[0]).mul_add(normal[1], r[1]).is_positive() {
        normal = [s[1], -s[0]];
    }
    let len = crate::fixed::isqrt_wide(Wide::mul(s[0], s[0]).mul_add(s[1], s[1])) as i32;
    Some(Hit {
        edge: i,
        fraction: part(1 << 16),
        distance: part(length),
        point: [from[0] + part(r[0]), from[1] + part(r[1])],
        normal: [mul_div_i32(normal[0], 1 << 16, len), mul_div_i32(normal[1], 1 << 16, len)],
    })
}

/// `Vector2.normalized` (Q16.16): zero stays zero.
fn normalized(v: [i32; 2]) -> [i32; 2] {
    let len = crate::fixed::isqrt_wide(Wide::mul(v[0], v[0]).mul_add(v[1], v[1])) as i32;
    if len == 0 {
        [0, 0]
    } else {
        [mul_div_i32(v[0], 1 << 16, len), mul_div_i32(v[1], 1 << 16, len)]
    }
}

/// RayCast2d [fromGameObject, fromPosition, direction, space, distance, minDepth, maxDepth, hitEvent, storeDidHit,
/// storeHitObject, storeHitPoint, storeHitNormal, storeHitDistance, storeHitFraction, repeatInterval, layerMask[],
/// invertMask, debugColor, debug, scratch slot]. The scratch half-word is `repeat`.
///
/// RayCast2dV2 has the same fields with `storeDistance` in the place of `storeHitFraction`, and its IL stores the hit's
/// fraction in `storeHitDistance` and its distance in `storeDistance` (`v2`); the rest of its methods are RayCast2d's.
#[inline(never)]
fn ray_cast2d(c: &mut Ctx<'_, '_>, v2: bool) -> u16 {
    let b = c.skip();
    let slot = c.int(b + 18) as u8;
    let interval = c.int(b + 13);
    if c.phase == PH_ENTER {
        let e = do_raycast(c, b, slot, interval, v2);
        return r_with(interval == 0, e);
    }
    let repeat = c.scratch16(slot).wrapping_sub(1);
    c.set_scratch16(slot, repeat);
    let e = if repeat == 0 { do_raycast(c, b, slot, interval, v2) } else { NONE8 };
    r_with(false, e)
}

#[inline(never)]
fn do_raycast(c: &mut Ctx<'_, '_>, b: u8, slot: u8, interval: i32, v2: bool) -> u8 {
    c.set_scratch16(slot, interval as i16);
    let distance = c.fixed(b + 3);
    if distance == 0 {
        return NONE8;
    }
    let mut from = [c.comp(b, 0), c.comp(b, 1)];
    let t = c.target();
    if t != NONE8 {
        let p = c.env().position_of(t);
        from = [from[0] + p[0], from[1] + p[1]];
    }
    let length = if distance > 0 { distance } else { RAY_CAP };
    let mut dir = normalized([c.comp(b + 1, 0), c.comp(b + 1, 1)]);
    // `Space.Self` with a `fromGameObject`: `TransformDirection`, which turns by the object's rotation and ignores its
    // scale. The actor and its children turn with the actor (`Env::rotation`; a child's own local turn is not kept).
    if t != NONE8 && c.int(b + 2) != 0 && (t == hk_format::fsm3::ENT_SELF || c.env().point(t).is_some()) {
        dir = crate::fsm3::turn(dir, c.env().rotation);
    }
    // The terrain lies at depth 0: a depth range that leaves 0 out casts at nothing.
    let (no_min, no_max) = (c.is_none(b + 4), c.is_none(b + 5));
    let depth_ok = (no_min || c.int(b + 4) <= 0) && (no_max || c.int(b + 5) >= 0);
    let (n, first) = c.array(b + 14);
    let mut mask = 0u32;
    for i in 0..n {
        mask |= 1 << (c.value_of(c.array_word(first, i), false) as u32 & 31);
    }
    if c.bit(b + 15) {
        mask = !mask;
    }
    if mask == 0 {
        mask = DEFAULT_LAYERS;
    }
    let env = c.env();
    let hit = if depth_ok && mask & (1 << TERRAIN_LAYER) != 0 && !env.terrain.is_null() {
        // SAFETY: the adapter sets `terrain` to its room's edge table of `terrain_count` entries for the step.
        let edges = unsafe { core::slice::from_raw_parts(env.terrain, env.terrain_count as usize) };
        cast(edges, from, dir, length)
    } else {
        None
    };
    c.set_bit(b + 7, hit.is_some());
    let Some(h) = hit else { return NONE8 };
    // The terrain is not an object this tier hands out.
    c.set_obj(b + 8, NONE8);
    for k in 0..2u8 {
        c.set_comp(b + 9, k, h.point[k as usize]);
        c.set_comp(b + 10, k, h.normal[k as usize]);
    }
    let (d, f) = if v2 { (h.fraction, h.distance) } else { (h.distance, h.fraction) };
    c.set(b + 11, d);
    c.set(b + 12, f);
    c.event(b + 6)
}

#[cfg(test)]
mod tests {
    use super::*;
    const ONE: i32 = 1 << 16;

    #[test]
    fn the_nearest_of_two_walls_is_hit_with_its_point_normal_and_fraction() {
        // A ray from the origin to the right for 10 units; walls at x 6 and x 3 (vertical, -2..2).
        let edges = [[6 * ONE, -2 * ONE, 6 * ONE, 2 * ONE], [3 * ONE, 2 * ONE, 3 * ONE, -2 * ONE]];
        let h = cast(&edges, [0, 0], [ONE, 0], 10 * ONE).expect("hit");
        assert_eq!(h.edge, 1);
        assert_eq!(h.distance, 3 * ONE);
        assert_eq!(h.fraction, ONE * 3 / 10);
        assert_eq!(h.point, [3 * ONE, 0]);
        // Facing the ray: the normal points back to the left whichever way the edge runs.
        assert_eq!(h.normal, [-ONE, 0]);
    }

    #[test]
    fn a_ray_short_of_the_wall_or_beside_it_misses() {
        let edges = [[6 * ONE, -2 * ONE, 6 * ONE, 2 * ONE]];
        assert_eq!(cast(&edges, [0, 0], [ONE, 0], 5 * ONE), None);
        assert_eq!(cast(&edges, [0, 3 * ONE], [ONE, 0], 10 * ONE), None);
        assert_eq!(cast(&edges, [0, 0], [-ONE, 0], 10 * ONE), None);
        // Along the edge: parallel, no hit.
        assert_eq!(cast(&edges, [6 * ONE, -5 * ONE], [0, ONE], 10 * ONE), None);
    }

    #[test]
    fn a_diagonal_ray_meets_the_floor_at_the_right_place() {
        // From (0, 4) down-right at 45 degrees onto the floor y = 0 from x -10 to 10: (4, 0) at sqrt(32) units.
        let edges = [[-10 * ONE, 0, 10 * ONE, 0]];
        let d = normalized([ONE, -ONE]);
        let h = cast(&edges, [0, 4 * ONE], d, 20 * ONE).expect("hit");
        assert!((h.point[0] - 4 * ONE).abs() < 8, "{:?}", h.point);
        assert_eq!(h.point[1].abs() < 8, true);
        assert!((h.distance - 370_727).abs() < 16, "{}", h.distance);
        assert_eq!(h.normal, [0, ONE]);
    }

    #[test]
    fn normalizing_keeps_zero_and_unit_lengths() {
        assert_eq!(normalized([0, 0]), [0, 0]);
        assert_eq!(normalized([3 * ONE, 4 * ONE]), [39_321, 52_428]);
    }
}
