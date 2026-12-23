//! Wide-integer idioms the simulation shares, on `psx_math::Wide`.
//!
//! The guest has no 64-bit integer maths. A quantity wider than a word (a squared
//! distance, a cross product, a scaled random draw) is a [`Wide`]: one `mult` for each
//! product, no helper call. These are the few shapes that recur across the actors; each
//! is `#[inline(always)]`, so a call compiles to the instructions of the bare expression.
use psx_math::Wide;

/// `(a - b) >> 8`, the difference taken exactly (it can need 33 bits) and then scaled
/// down so its square fits a [`Wide`] with room to add two of them.
#[inline(always)]
pub fn diff8(a: i32, b: i32) -> i32 {
    Wide::of(a).sub_w(Wide::of(b)).shr_i32(8)
}

/// `dx * dx + dy * dy`.
#[inline(always)]
pub fn sum_sq(dx: i32, dy: i32) -> Wide {
    Wide::mul(dx, dx).mul_add(dy, dy)
}

/// `value * value`.
#[inline(always)]
pub fn square(value: i32) -> Wide {
    Wide::mul(value, value)
}

/// `low + ((random * (high - low)) >> 24)`: a draw of the 24-bit `random` over
/// `low..high`, rounding toward negative infinity.
#[inline(always)]
pub fn range24(random: u32, low: i32, high: i32) -> i32 {
    low + Wide::mul(random as i32, high - low).shr_i32(24)
}

/// The cross product `(b - a) x (p - a)` of two Q16 edge vectors. Cooked local
/// polygons fit +/-16 units and room bounds +/-512, so each difference fits `i32` and the
/// exact value fits a [`Wide`].
#[inline(always)]
pub fn cross(a: [i32; 2], b: [i32; 2], p: [i32; 2]) -> Wide {
    Wide::mul(b[0] - a[0], p[1] - a[1]).mul_sub(b[1] - a[1], p[0] - a[0])
}

/// `((a - b) * k) >> shift`, the difference taken exactly: the projection of a Q16
/// world offset onto the screen by a fixed-point scale. The result is the low 32 bits
/// of the shifted value (a screen offset, always small).
#[inline(always)]
pub fn project(a: i32, b: i32, k: i32, shift: u32) -> i32 {
    Wide::of(a).sub_w(Wide::of(b)).times(k).shr_i32(shift)
}

/// `dx * dx + dy * dy <= radius * radius`: is the offset inside the circle?
#[inline(always)]
pub fn within(dx: i32, dy: i32, radius: i32) -> bool {
    sum_sq(dx, dy) <= square(radius)
}

/// `floor(a * b / d)` for a divisor that is a nonzero word, as the low 32 bits: the
/// clip-time conversions (`tick * fps / 60`). One shared divide, no 64-bit helper.
#[inline(always)]
pub fn mul_div_floor(a: u32, b: u32, d: u32) -> u32 {
    psx_math::WideU::mul(a, b).div_rem_u32(d).0.low()
}

/// Unsigned sprite magnification in Q16. Facing is applied at projection.
/// Most Hornet sprites were cooked at unit scale, so the factor of ONE
/// cancels exactly even when the animation changes the sprite's size.
#[inline(always)]
pub fn sprite_scale(scale: i32, authored: i32) -> i32 {
    let magnitude = scale.unsigned_abs();
    match authored {
        crate::ONE => magnitude as i32,
        0 => crate::ONE,
        _ => mul_div_floor(magnitude, crate::ONE as u32, authored as u32) as i32,
    }
}

#[test]
fn mirrored_sprite_scales_match_the_wide_quotient() {
    use crate::ONE;
    for authored in [0, 1, ONE - 1, ONE, ONE + 1, 68_813, 90_761, 152_314, i32::MAX] {
        for scale in [i32::MIN, -ONE - 1, -ONE, -1, 0, 1, ONE - 1, ONE, ONE + 1, i32::MAX] {
            let expected = if authored == 0 {
                ONE
            } else {
                mul_div_floor(scale.unsigned_abs(), ONE as u32, authored as u32) as i32
            };
            assert_eq!(sprite_scale(scale, authored), expected, "{scale}/{authored}");
        }
    }
}

/// The sign (-1, 0 or 1) of [`cross`]: what the segment and polygon tests compare against zero.
#[inline(always)]
pub fn cross_sign(a: [i32; 2], b: [i32; 2], p: [i32; 2]) -> i32 {
    let c = cross(a, b, p);
    i32::from(c.is_positive()) - i32::from(c.is_negative())
}

/// `floor(sqrt(dx * dx + dy * dy))`, exact for every pair of words (the squares are summed
/// unsigned, so even two `i32::MIN` offsets cannot overflow).
#[inline(always)]
pub fn hypot(dx: i32, dy: i32) -> u32 {
    let (x, y) = (dx.unsigned_abs(), dy.unsigned_abs());
    isqrt(psx_math::WideU::mul(x, x).mul_add(y, y))
}

/// Vector2.ClampMagnitude: scale down only when longer than `max`. Kept out of line: the Hollow Shade's chase and the
/// Glowing Womb's hatchlings share it.
#[inline(never)]
pub fn clamp_magnitude(v: &mut [i32; 2], max: i32) {
    let (x, y) = (v[0] >> 8, v[1] >> 8);
    let limit = max >> 8;
    let length_sq = sum_sq(x, y);
    if length_sq <= square(limit) {
        return;
    }
    // The truncated >>8 magnitude underestimates, so bias the divisor up by one
    // to keep the scaled result at or under `max` when it is measured again.
    let length = isqrt_wide(length_sq).max(1) + 1;
    // limit and length come from i32 values shifted by 8, so both fit i32.
    v[0] = crate::fixed::mul_div_i32(v[0], limit, length as i32);
    v[1] = crate::fixed::mul_div_i32(v[1], limit, length as i32);
}

/// One AudioSource's rolloff: full volume to `near`, a Hermite segment from 1 down to 0 at `far`
/// (both in 1/16 units of distance from the camera), with the curve's end tangents `m0` and `m1`
/// in thousandths of the segment. A linear rolloff is `m0 = m1 = -1000`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rolloff {
    pub near: i32,
    pub far: i32,
    pub m0: i32,
    pub m1: i32,
}

/// The rolloff of the source's audio actor prefab (the `Audio Player Actor` AudioSource every
/// `RandomAudioClipTable.SpawnAndPlayOneShot` spawns, and `WaterDrip`'s own): max distance 50, custom
/// curve 1 at 0.78 of it (39 units), 0 at 0.941 (47.06), slopes -4.5455 and -9.5996.
pub const ACTOR_ROLLOFF: Rolloff = Rolloff { near: 39 * 16, far: 753, m0: -733, m1: -1547 };
/// `GrassBehaviour`'s own AudioSource: linear from 39 to 50 units.
pub const GRASS_ROLLOFF: Rolloff = Rolloff { near: 39 * 16, far: 50 * 16, m0: -1000, m1: -1000 };

/// What `rolloff` leaves of a source `dx`, `dy` (Q16 units) from the listener, in 4096ths, the
/// camera 38 units in front of the play plane (as `source_rolloff`).
pub fn rolloff_at(dx: i32, dy: i32, rolloff: Rolloff) -> i32 {
    let (x, y) = ((dx >> 12).abs().min(1000), (dy >> 12).abs().min(1000));
    let d2 = x * x + y * y + (38 * 16) * (38 * 16);
    let mut d = 38 * 16 + x.max(y);
    for _ in 0..6 {
        d = (d + d2 / d) / 2;
    }
    if d <= rolloff.near {
        return 4096;
    }
    if d >= rolloff.far {
        return 0;
    }
    let u = (d - rolloff.near) * 4096 / (rolloff.far - rolloff.near);
    let (u2, u3) = (u * u / 4096, u * u / 4096 * u / 4096);
    let h00 = 2 * u3 - 3 * u2 + 4096;
    let h10 = u3 - 2 * u2 + u;
    let h11 = u3 - u2;
    (h00 + h10 * rolloff.m0 / 1000 + h11 * rolloff.m1 / 1000).clamp(0, 4096)
}

/// What Unity's AudioSource rolloff leaves of a source `dx`, `dy` (Q16 units) from the
/// listener, in 4096ths. The listener is the camera, 38 units in front of the play plane
/// (CAM_Z), so the source is `sqrt(dx^2 + dy^2 + 38^2)` away: full volume to `min` (39 units),
/// then the source's custom curve (1 at 0.693 of `max`, 0 at `max` 56.3, slopes -5.15 and
/// -1.63) down to silence. Distances are taken in 1/16 units so the squares stay in 32 bits.
pub fn source_rolloff(dx: i32, dy: i32, min: i32, max: i32) -> i32 {
    let (x, y) = ((dx >> 12).abs().min(1000), (dy >> 12).abs().min(1000));
    let d2 = x * x + y * y + (38 * 16) * (38 * 16);
    // Integer square root by Newton steps.
    let mut d = 38 * 16 + x.max(y);
    for _ in 0..6 {
        d = (d + d2 / d) / 2;
    }
    let (lo, hi) = (min * 16, max * 16);
    if d <= lo {
        return 4096;
    }
    if d >= hi {
        return 0;
    }
    // Hermite segment on u in 0..1 over lo..hi, slopes in value per unit of u.
    let u = (d - lo) * 4096 / (hi - lo);
    let (u2, u3) = (u * u / 4096, u * u / 4096 * u / 4096);
    const M0: i32 = -1583; // -5.1528 * 0.3073, in 1/1000
    const M1: i32 = -501; // -1.6285 * 0.3073
    let h00 = 2 * u3 - 3 * u2 + 4096;
    let h10 = u3 - 2 * u2 + u;
    let h11 = u3 - u2;
    (h00 + h10 * M0 / 1000 + h11 * M1 / 1000).clamp(0, 4096)
}


/// A gravity-free dynamic body's velocity once terrain has had its say: `moved` is where a step of `velocity` / 60 carried
/// it, and an axis that fell short lost its speed (every collider here has the default material, friction 0 and bounce 0).
pub fn stopped(velocity: [i32; 2], moved: [i32; 2]) -> [i32; 2] {
    core::array::from_fn(|i| if moved[i] == velocity[i] / 60 { velocity[i] } else { 0 })
}
#[cfg(test)]
mod rolloff_tests {
    use super::{rolloff_at, source_rolloff, ACTOR_ROLLOFF, GRASS_ROLLOFF};
    const ONE: i32 = 65536;
    #[test]
    fn a_linear_rolloff_is_half_way_down_half_way_across() {
        // 44.5 units from the camera is 23.16 across the play plane.
        let half = rolloff_at(23 * ONE + 10_486, 0, GRASS_ROLLOFF);
        assert!((half - 2048).abs() < 40, "{half}");
        assert_eq!(rolloff_at(0, 0, GRASS_ROLLOFF), 4096);
        assert_eq!(rolloff_at(33 * ONE, 0, GRASS_ROLLOFF), 0); // 50.3 units away
    }
    #[test]
    fn the_actor_curve_is_silent_past_47_units() {
        assert_eq!(rolloff_at(8 * ONE, 0, ACTOR_ROLLOFF), 4096);
        // 47.1 units from the camera is 27.8 across.
        assert_eq!(rolloff_at(28 * ONE, 0, ACTOR_ROLLOFF), 0);
        let mut last = 4096;
        for x in 9..28 {
            let v = rolloff_at(x * ONE, 0, ACTOR_ROLLOFF);
            assert!(v <= last, "{x}: {v} > {last}");
            last = v;
        }
    }
    #[test]
    fn full_volume_inside_the_minimum_distance_silent_beyond_the_maximum() {
        // The listener sits 38 units off the play plane, so 39 units is 8.8 units across it.
        assert_eq!(source_rolloff(0, 0, 39, 56), 4096);
        assert_eq!(source_rolloff(8 * ONE, 0, 39, 56), 4096);
        assert_eq!(source_rolloff(50 * ONE, 0, 39, 56), 0);
        assert_eq!(source_rolloff(-60 * ONE, 30 * ONE, 39, 56), 0);
    }
    #[test]
    fn falls_monotonically_between_them() {
        let mut last = 4096;
        for x in 9..=42 {
            let level = source_rolloff(x * ONE, 0, 39, 56);
            assert!(level <= last, "x={x}: {level} > {last}");
            last = level;
        }
        assert!(source_rolloff(20 * ONE, 0, 39, 56) > 0);
        assert!(source_rolloff(20 * ONE, 0, 39, 56) < 4096);
    }
}

/// The SDK's larger maths bodies, kept once for the simulation and the game: psx-math marks them `#[inline]`, so each
/// crate that names one gets a copy of its own (the image carried `mul_div_i32`, the 64-bit root and `sin_q12`
/// twice, 1,020 bytes). Every call goes through these, so one body of each is linked. Same code, same results.
#[inline(never)]
pub fn mul_div_i32(a: i32, b: i32, c: i32) -> i32 {
    psx_math::int32::mul_div_i32(a, b, c)
}
/// `sin(angle)` in Q1.12, the angle in 4096ths of a turn (`psx_math::sincos::sin_q12`).
#[inline(never)]
pub fn sin_q12(angle_q12: u16) -> i32 {
    psx_math::sincos::sin_q12(angle_q12)
}
/// `cos(angle)`: the sine a quarter turn on, as the SDK has it.
#[inline(always)]
pub fn cos_q12(angle_q12: u16) -> i32 {
    sin_q12(angle_q12.wrapping_add(1024))
}
/// `floor(sqrt(value))` (`WideU::isqrt`).
#[inline(never)]
pub fn isqrt(value: psx_math::WideU) -> u32 {
    value.isqrt()
}
/// `floor(sqrt(value))`, 0 for a value that is not positive (`Wide::isqrt`).
#[inline(always)]
pub fn isqrt_wide(value: Wide) -> u32 {
    if value.is_positive() {
        isqrt(value.cast_unsigned())
    } else {
        0
    }
}
