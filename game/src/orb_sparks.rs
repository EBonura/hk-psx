//! level76:10033 ptIdle (12/s, 0.75..1s) and :9956 ptZoom
//! (25/s, 0.5s). These particles are in world space. Sample the birth
//! position on the orb path, so the sparks linger after the orb moves.
//! The clocks come from the simulation, never a previous display frame.
use super::{next, pause, remaining, travel, COUNT, RETURN};

/// 7 and 5 pixel discs in two fixed 8x8 sprite cells, using the resident font's grey ramp.
pub const ATLAS: [u8; 64] = {
    let mut data = [0; 64];
    let mut n = 0;
    while n < 2 {
        let (x0, r) = [(0, 3), (8, 2)][n];
        let mut i = 0;
        let side = r * 2 + 1;
        while i < side * side {
            let dx = i % side - r;
            let dy = i / side - r;
            let rr = (r + 1) * (r + 1);
            let q = rr - dx * dx - dy * dy;
            if q > 0 {
                let a = (x0 + i % side + (i / side) * 16) as usize;
                data[a >> 1] |= (((15 * q * q + rr * rr / 2) / (rr * rr)) as u8) << ((a & 1) * 4);
            }
            i += 1;
        }
        n += 1;
    }
    data
};

#[inline(always)]
pub fn visit(age: u32, mut emit: impl FnMut([i32; 2], usize, u8)) {
    let mut seed = 2548;
    for i in 0..COUNT {
        seed = next(seed);
        if i & 15 == 0 {
            #[cfg(not(test))]
            crate::input::poll_only();
        }
        let idle = 150 + pause(seed);
        if age >= idle + 60 {
            continue;
        }
        let turn = (seed >> 12) as u16 & 4095;
        let velocity = 3 * 256 + ((seed >> 4) & 255) as i32 * 17;
        let vx = hk_sim::fixed::cos_q12(turn) * 5;
        let vy = hk_sim::fixed::sin_q12(turn) * 4;
        let spread = seed.wrapping_mul(0x9e37_79b9);
        let start = [
            ((spread >> 24) as i32 - 128) * 51,
            (((spread >> 16) & 255) as i32 - 128) * 102,
        ];
        // Idle births occur every fifth tick. On recall ptIdle stops and
        // ptZoom takes its first step after ceil(60/25) ticks.
        let mut born = age.saturating_sub(60) / 5 * 5 + 5;
        let mut zoom = 0;
        loop {
            if born >= idle {
                zoom += 1;
                born = idle + (zoom * 12 + 4) / 5;
                if born >= idle + RETURN {
                    break;
                }
            }
            if born > age {
                break;
            }
            let age_in = age - born;
            let h = next(seed ^ born.wrapping_mul(0x9e37_79b9));
            let life = if zoom == 0 { 45 + (h >> 28) } else { 30 };
            if age_in < life {
                let d = velocity * travel(born.min(idle)) >> 8;
                let mut offset = [start[0] + (vx * d >> 10), start[1] + (vy * d >> 10)];
                if zoom != 0 {
                    let portion = remaining(born - idle);
                    offset = offset.map(|v| v * portion / 600);
                }
                // Disc projection of the emitter. ptIdle also has a
                // random force of +/-1 on each axis, integrated as a*t²/2.
                let drift = if zoom == 0 {
                    age_in as i32 * age_in as i32 / 14
                } else {
                    0
                };
                let radius = if zoom == 0 { 204 } else { 280 };
                let u = (h & 255) as i32 - 128;
                let v = ((h >> 8) & 255) as i32 - 128;
                let jitter = next(h);
                offset[0] += radius * (u + v) + drift * ((jitter >> 24) as i32 - 128);
                offset[1] += radius * (u - v) + drift * (((jitter >> 16) & 255) as i32 - 128);
                let size = (((h >> 16) & 255) * 3 >> 8) as usize;
                let gain = ((life - age_in) * 480 / life).min(128) as u8;
                emit(offset, size, gain);
            }
            if zoom == 0 {
                born += 5
            }
        }
    }
}

#[cfg(not(test))]
#[inline(always)]
pub fn draw(age: u32, at: [i32; 2], camera: (i32, i32)) -> u32 {
    let scale = crate::KNIGHT_SCALE * crate::render::actor_mag() >> 12;
    let mut packets = [[0; 3]; crate::draw_packet::Packet::SPARKS_PER_NODE];
    let mut n = 0;
    let mut count = 0;
    let clut = u32::from(psx_vram::Clut::new(320, 481).uv_word()) << 16;
    visit(age, |p, index, gain| {
        let side = if index == 0 { 7 } else { 5 };
        let gain = if index == 2 { gain / 2 } else { gain };
        let x = 160 + hk_sim::fixed::project(at[0] + p[0], camera.0, scale, 28) - side / 2;
        let y = 120 - hk_sim::fixed::project(at[1] + p[1], camera.1, scale, 28) - side / 2;
        if x >= 320 || y >= 240 || x + side <= 0 || y + side <= 0 {
            return;
        }
        packets[n] = [
            psx_hw::gpu::packet::TEXTURED_RECT | (2 << 27) | (1 << 25) | u32::from(gain) * 0x10101,
            u32::from(x as u16) | (y as u32) << 16,
            clut | (24 << 8) | if index == 0 { 208 } else { 216 },
        ];
        n += 1;
        if n == packets.len() {
            count += crate::render::spark_batch(&packets);
            n = 0;
        }
    });
    count + crate::render::spark_batch(&packets[..n])
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn secondary_lights_remain_at_birth_positions_through_the_return() {
        let mut maximum = 0;
        let mut prior = 0;
        let mut after = 0;
        for age in 0..=330 {
            let mut n = 0;
            visit(age, |p, index, gain| {
                n += 1;
                assert!(index < 3 && gain > 0 && gain <= 128);
                assert!(p[0].abs() < 19 * 65536 && p[1].abs() < 16 * 65536);
            });
            if age < 45 {
                assert_eq!(n, COUNT * (age as usize / 5));
            }
            if age == 296 { after = n; }
            maximum = maximum.max(n);
            prior = n;
        }
        assert!(after > 0);
        assert_eq!(prior, 0);
        eprintln!("Maximum live sparks {maximum}, after recall {after}");
    }
}
