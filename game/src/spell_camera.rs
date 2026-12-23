//! Ancestral Mound Get Fireball. All four iTweenMoveBy actions target
//! Main Camera Obj. Evaluated at the same age as Collect Magical, so a
//! skipped frame cannot skip a movement and a pause cannot move the lens.

/// Signed camera displacement, Q8 world units relative to Z=-38.1.
/// iTween 13 = easeOutSine, 21 = linear. The second Start move begins at
/// 2.5s. Its slope continues into the 2s Rumble move.
pub fn depth(tick: u16) -> i32 {
    let t = i32::from(tick);
    match t {
        0..=71 => -(640 * hk_sim::fixed::sin_q12(((t * 1024 + 36) / 72) as u16) + 2048 >> 12),
        72..=149 => -640,
        150..=299 => -640 + ((t - 150) * 32 + 1) / 3,
        300..=314 => {
            960 - (960 * hk_sim::fixed::sin_q12((((t - 300) * 1024 + 7) / 15) as u16) + 2048 >> 12)
        }
        _ => 0,
    }
}

/// Q12 change in magnification. The cook saves scale = focal / (z + 38.1)
/// for each layer. 120 / tan(12 degrees) * 32 rounds to 18066.
/// The Mound's view spans 26045..80015 in Q12. Bound unexpected values
/// so the denominator remains positive even if the level is replaced.
pub fn factor(z: i32, scale: i32) -> i32 {
    (1 << 27) / (32768 - (z * scale.clamp(0, 131072)) / 18066)
}

/// Apply perspective to unrounded Q8 scenery before clipping against
/// the screen. This permits newly visible edge pixels on the pullback.
#[inline(never)]
pub fn project(xy: &[i32; 8], cx: i32, cy: i32, scale: i32, z: i32) -> [i32; 8] {
    let f = factor(z, scale);
    core::array::from_fn(|k| {
        psx_math::int32::mul_shr_i32(xy[k] - if k & 1 == 0 { cx } else { cy }, f, 12)
    })
}

/// Moving sprites are already on the actor plane. Preserve packet colours,
/// UVs, CLUTs and texture pages and scale only the four signed vertices.
#[inline(never)]
pub fn actor(words: &mut [u32; 9], scale: i32) {
    for i in [1, 3, 5, 7] {
        let coord = words[i];
        let x = (coord as i16 as i32) - 160;
        let y = ((coord as i32) >> 16) - 120;
        let x = 160 + ((x * scale + 2048) >> 12);
        let y = 120 + ((y * scale + 2048) >> 12);
        words[i] = u32::from(x as u16) | (y as u32) << 16;
    }
}
