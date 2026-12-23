//! level76:4142 contains 136 SpellGetOrb children. Their rigid bodies have
//! no gravity or collision response, and trackToHero is false. Evaluate the
//! flight directly at the presentation clock, without occupying the shared
//! particle pool, advancing simulation RNG, or retaining a second trail pool.

const COUNT: usize = 136;
#[path = "orb_sparks.rs"]
pub mod sparks;
const RETURN: u32 = 23;

const fn next(seed: u32) -> u32 {
    seed.wrapping_mul(1664525).wrapping_add(1013904223)
}

const fn pause(seed: u32) -> u32 {
    (seed >> 24) * 121 >> 8
}

/// Each SpellGetOrb enables its own Orb Get child on reaching the Knight.
/// Precompute coincident returns once. Simulation cannot rely on draw calls
/// since the renderer may skip several ticks during this sequence.
pub fn arrivals(tick: u16) -> u8 {
    const RETURNS: [u8; 121] = {
        let mut counts = [0; 121];
        let mut seed = 2548;
        let mut i = 0;
        while i < COUNT {
            seed = next(seed);
            counts[pause(seed) as usize] += 1;
            i += 1;
        }
        counts
    };
    let index = u32::from(tick).wrapping_sub(150 + RETURN) as usize;
    RETURNS.get(index).copied().unwrap_or(0)
}

// Q12 distance per unit initial speed after n Unity physics steps.
// Box2D damping at 50 Hz is v /= (1 + 1.5 / 50). Store every fifth
// step and interpolate the intervening four for the 60 Hz presentation.
const TRAVEL: [u16; 46] = {
    let mut out = [0; 46];
    let mut step = 0;
    let mut velocity = 1 << 20;
    let mut distance = 0;
    while step < 225 {
        velocity = (velocity * 100 + 51) / 103;
        distance += velocity;
        step += 1;
        if step % 5 == 0 {
            out[step / 5] = ((distance + 6400) / 12800) as u16;
        }
    }
    out
};

fn travel(age: u32) -> i32 {
    let index = (age / 6) as usize;
    let here = i32::from(TRAVEL[index]);
    let next = i32::from(TRAVEL[(index + 1).min(45)]);
    here + (next - here) * (age % 6) as i32 / 6
}

// SpellGetOrb.Update lerps from the stopped position back to the point of
// activation. Acceleration starts at 0.5 and increases by 12 each second.
fn remaining(age: u32) -> i32 {
    let n = age as i32;
    (600 - n * (n + 4)).max(0)
}

// Keep the loop inside the Mound module's existing guarded draw call.
#[inline(always)]
pub fn visit(age: u32, mut emit: impl FnMut([i32; 2], [i32; 2], i32)) {
    let distance = travel(age.min(270));
    let mut seed = 2548u32;
    for _ in 0..COUNT {
        seed = next(seed);
        let idle = 150 + pause(seed);
        let t = age.saturating_sub(idle);
        if t >= RETURN {
            continue;
        }
        let turn = (seed >> 12) as u16 & 4095;
        let speed = 3 * 256 + ((seed >> 4) & 255) as i32 * 17;
        let scale = 5 + ((seed & 15) * 7 >> 4) as i32;
        let r = speed * if t == 0 { distance } else { travel(idle) } >> 8;
        // OnEnable saves the unperturbed return point. Start then spreads
        // launch positions over +/- 0.1 x and +/- 0.2 y world units.
        let spread = seed.wrapping_mul(0x9e37_79b9);
        let x = (hk_sim::fixed::cos_q12(turn) * r * 5 >> 10) + ((spread >> 24) as i32 - 128) * 51;
        let y = (hk_sim::fixed::sin_q12(turn) * r >> 8) + (((spread >> 16) & 255) as i32 - 128) * 102;
        if t == 0 {
            emit([x, y], [0, 0], scale);
        } else {
            // The trail persists for 0.1 s, compressed to a single streak.
            let current = remaining(t);
            let length = remaining(t.saturating_sub(6)) - current;
            let head = [x, y].map(|v| v * current / 600);
            let tail = [x, y].map(|v| v * length / 600);
            emit(head, tail, scale);
        }
    }
}

#[cfg(not(test))]
#[inline(always)]
pub fn draw(age: u32, at: [i32; 2], camera: (i32, i32)) -> u32 {
    use crate::ability_art;
    let mut count = sparks::draw(age, at, camera);
    if age >= 270 + RETURN { return count; }
    // sharedassets27:167 is a 66x63 white sprite at 64 pixels/unit.
    // Approximate with the resident one-unit glow at the authored scale.
    let dot = ability_art::glow_frame(ability_art::HIT_GLOW_DOT);
    visit(age, |offset, tail, size| {
        let head = [at[0] + offset[0], at[1] + offset[1]];
        if tail == [0, 0] {
            count += ability_art::draw_glow(dot, head, size, camera, (128, 128, 128), false);
        } else {
            let centre = [head[0] + tail[0] / 2, head[1] + tail[1] / 2];
            count += ability_art::draw_streak(dot, centre, tail.map(|v| v * 2 / 3), size, camera, (128, 128, 128));
        }
    });
    count
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sampled_motion_stays_close_to_the_source_and_all_orbs_return() {
        for tick in 0..=270 {
            let n = (tick as f64 * 50.0 / 60.0).round() as i32;
            let exact = (1.0 - 1.03f64.powi(-n)) / 1.5;
            assert!((travel(tick) as f64 / 4096.0 - exact).abs() < 0.012);
        }
        assert!(remaining(22) > 0);
        assert_eq!(remaining(23), 0);
        let mut prior = COUNT;
        let mut saw_tail = false;
        for tick in 0..=300 {
            let mut count = 0;
            visit(tick, |pos, tail, size| {
                count += 1;
                saw_tail |= tail != [0, 0];
                assert!((5..=11).contains(&size));
                assert!(pos[0].abs() < 17 * 65536 && pos[1].abs() < 14 * 65536);
                if tick == 0 {
                    assert!(pos[0].abs() <= 6554 && pos[1].abs() <= 13108);
                }
            });
            if tick <= 150 { assert_eq!(count, COUNT); }
            assert!(count <= prior);
            assert_eq!(prior - count, usize::from(arrivals(tick as u16)));
            prior = count;
        }
        assert_eq!(prior, 0);
        assert!(saw_tail);
    }
}
