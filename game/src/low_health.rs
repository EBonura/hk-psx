//! What the HUD and the sound do as the Knight runs out of masks.
//!
//! `Low Health FX` (resources.assets 23780, on the HUD's `Health`) runs while he has one mask and no lifeblood: the
//! mask shakes, a glow (`Low Health Light`, 4583) and black motes (`Low Health Particles`, 4669) come up behind it,
//! and black rays close in from the screen's edges, breathe for seven seconds and draw back (`Low Health Vignette`,
//! 4453). They are drawn over the world and under the HUD.
//!
//! `Knight Damage` `Muffle?` sends `DAMAGE LOWPASS` on every hit that is not a hazard's. `Hero Damaged Effects` (22992)
//! takes the `DamageEffects` mixer to its `Damaged` snapshot in 0.1 s, unless the hit killed, and back over 2 s from
//! 0.75 s on: the level of everything but the UI falls (the music 4.6 dB, the rest 5.3 dB) behind a 558 Hz low-pass.
//! The fall is the SPU's main volume. The low-pass is not presented: the SPU mixes every voice and the CD in dry.
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../data/low_health_rays.rs"));
#[cfg(not(test))]
use crate::render::overlay;
use hk_sim::fixed::sin_q12;
#[cfg(not(test))]
use psx_hw::gpu::{gp0, packet::FLAT_RECT};

/// Screen pixels to a unit: the HUD's masks are drawn 16 pixels apart, 0.94 units in the source.
const HUD_SCALE: i32 = 17;
/// `Health 1`, the middle of `hud_state::mask_position(0)`.
const MASK: (i32, i32) = (62, 21);
/// The rays' middle: the vignette keeps its place, (-0.52, -0.91) units, as `Pre Init` moves it to the camera.
const MIDDLE: (i32, i32) = (153, 132);
/// Q8 pixels to a table step (two texels at 64 a unit) at scale 1, by 256: 240 lines are 17.42 units.
const RAY_STEP: i32 = 110;
/// `iTweenScaleTo`'s `spring`, Q8 of the way, every four ticks of its second.
const SPRING: [i16; 16] = [0, 56, 102, 143, 178, 211, 239, 261, 275, 277, 268, 255, 249, 254, 258, 256];
/// Q8 scales: `Init`, `Up`, the far end of `Pulsing`, `Down`.
const WAITING: i32 = 1510;
const CLOSED: i32 = 1024;
const BREATH: i32 = 1408;
const GONE: i32 = 1536;
const SECOND: u16 = 60;
/// `Pulsing` waits 7 s, one way of its breath a second.
const PULSE_END: u16 = SECOND * 8;
/// How much of a full ray is taken from the picture. The source darkens in proportion, the GPU subtracts.
const DARKEST: i32 = 112;
/// Mote sizes over their life, sixteenths, Q8 units: between these two, drawn at birth.
const SMALL: [u8; 17] = [0, 75, 137, 142, 140, 136, 131, 125, 118, 109, 98, 85, 70, 53, 34, 13, 0];
const LARGE: [u8; 17] = [28, 154, 247, 247, 240, 231, 220, 207, 192, 175, 156, 135, 112, 87, 60, 31, 0];
/// They come 40 a second, number `n` at tick `n` * 3 / 2, and live one to two seconds.
const LONGEST: u16 = 120;

struct Low {
    on: bool,
    /// Ticks since it began, or since it ended; held once nothing is left to show.
    age: u16,
    /// When the last mote was born, in ticks since it began.
    stopped: u16,
    /// The vignette's Q8 scale, where its draw back started, and its fade out of 30.
    scale: i32,
    from: i32,
    fade: u8,
    /// The glow's fade out of 15.
    glow: u8,
}
static mut LOW: Low = Low { on: false, age: 1000, stopped: 0, scale: WAITING, from: WAITING, fade: 0, glow: 0 };
fn low() -> &'static mut Low {
    unsafe { &mut *(&raw mut LOW) }
}
fn between(a: i32, b: i32, q8: i32) -> i32 {
    a + ((b - a) * q8 >> 8)
}
impl Low {
    #[cfg_attr(not(test), optimize(size))]
    fn step(&mut self, on: bool) {
        if on != self.on {
            if !on {
                self.stopped = self.age;
            }
            (self.on, self.age, self.from) = (on, 0, self.scale);
        } else {
            self.age = (self.age + 1).min(u16::MAX - 1);
        }
        let closing = self.on && self.age < PULSE_END;
        self.fade = if closing { (self.fade + 1).min(30) } else { self.fade.saturating_sub(1) };
        self.glow = if self.on { (self.glow + 1).min(15) } else { self.glow.saturating_sub(1) };
        if self.on && self.age == PULSE_END {
            self.from = self.scale;
        }
        self.scale = if closing && self.age < SECOND {
            let k = usize::from(self.age / 4);
            let (a, b) = (i32::from(SPRING[k]), i32::from(SPRING[(k + 1).min(15)]));
            between(self.from, CLOSED, a + (b - a) * i32::from(self.age % 4) / 4)
        } else if closing {
            // `easeInOutSine` out and back: a cosine of two seconds.
            let turn = (self.age - SECOND) % (2 * SECOND) * 34 + 3072;
            between(CLOSED, BREATH, (sin_q12(turn) + 4096) >> 5)
        } else {
            // `easeInSine`; it is faded out long before the second ends.
            let t = if self.on { self.age - PULSE_END } else { self.age }.min(SECOND);
            between(self.from, GONE, 256 - (sin_q12(1024 + t * 17) >> 4))
        };
    }
    #[inline(never)]
    #[cfg_attr(not(test), optimize(size))]
    /// Mote `n`'s centre and width in pixels at `now` ticks, or None past its life.
    fn mote(n: u32, now: u16) -> Option<(i32, i32, i32)> {
        let age = u32::from(now).wrapping_sub(n * 3 / 2);
        let r = (n + 1).wrapping_mul(0x9E37_79B1);
        let r = (r ^ r >> 15).wrapping_mul(0x85EB_CA6B);
        let life = 60 + ((r & 63) * 61 >> 6);
        if age >= life {
            return None;
        }
        // About even over a disc of 0.55 units: a row of it is as long as an octagon's.
        let y = (r >> 6 & 255) as i32 * 19 / 256 - 9;
        let row = (13 - y.abs()).min(9);
        let x = ((r >> 14 & 255) as i32 * (2 * row + 1) >> 8) - row;
        // `Force over Lifetime`, 0.8 to 1.5 units a second a second, up.
        let push = 205 + ((r >> 26) * 182 >> 6);
        let rise = ((push * (age * age) >> 8) * (HUD_SCALE as u32 * 65536 / 7200) >> 16) as i32;
        let at = age * 256 / life * 16;
        let k = (at >> 8) as usize;
        let part = (r >> 20 & 255) as i32;
        let key = |k: usize| between(i32::from(SMALL[k]), i32::from(LARGE[k]), part);
        // The dot fills 0.6 of its texture.
        let width = between(key(k), key(k + 1), (at & 255) as i32) * HUD_SCALE * 6 / 10;
        Some((MASK.0 + x, MASK.1 - 2 - y - rise, (width + 128) >> 8))
    }
}
/// One simulation tick, with his masks after this tick's damage.
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
pub fn tick(health: u16, blue: u16) {
    low().step(health == 1 && blue == 0);
    let m = muffle();
    m.depth = if m.hold > 0 { (m.depth + MUFFLE_DEEPEST / 6).min(MUFFLE_DEEPEST) } else { m.depth.saturating_sub(1) };
    m.hold = m.hold.saturating_sub(1);
    set_level(m.depth);
}
/// `iTweenShakePosition` (0.075 units, started again every second as it dies away): where the last mask is drawn.
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
pub fn mask_shake() -> (i16, i16) {
    let l = low();
    if !l.on {
        return (0, 0);
    }
    let r = u32::from(l.age + 1).wrapping_mul(0x9E37_79B1) >> 8;
    // 1.3 pixels at the start of a second.
    let reach = 326 * i32::from(SECOND - l.age % SECOND) / i32::from(SECOND);
    let swing = |bits: u32| ((((bits & 255) as i32 * 2 - 255) * reach >> 8) + 128 >> 8) as i16;
    (swing(r), swing(r >> 8))
}
/// Everything behind the mask, over the world: after the scenery, before the HUD.
#[cfg(not(test))]
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
pub fn draw() -> u32 {
    let l = low();
    if !l.on && l.age > LONGEST {
        return 0;
    }
    // The draw mode everything after expects comes last, whatever there is room for before it.
    let mut last = [0; 9];
    last[0] = gp0::draw_mode(0, 0, 0, 0, false, true);
    crate::render::overlays(last, || draw_behind_mask(l))
}
#[cfg(not(test))]
#[cfg_attr(not(test), optimize(size))]
fn draw_behind_mask(l: &Low) -> u32 {
    let mut drawn = 0;
    let vertex = |x: i32, y: i32| (y as u32) << 16 | x as u32 & 0xFFFF;
    if l.fade > 0 {
        let step = l.scale * RAY_STEP >> 8;
        let dim = i32::from(l.fade) * DARKEST / 30;
        for &(x, y, half, near, level) in &LOW_HEALTH_RAYS {
            // Q8 pixels from the middle to the spine's end, and from there to a side.
            let (x, y) = (i32::from(x) * step, i32::from(y) * step);
            let (dx, dy) = (-y * i32::from(half) >> 8, x * i32::from(half) >> 8);
            let point = |x: i32, y: i32| (MIDDLE.0 + (x >> 8), MIDDLE.1 + (y >> 8));
            // The tip is a ray's nearest point to the middle.
            let tip = point(x * i32::from(near) >> 8, y * i32::from(near) >> 8);
            if !(-8..328).contains(&tip.0) || !(-8..248).contains(&tip.1) {
                continue;
            }
            let dark = (i32::from(level) * dim >> 8) as u32 * 0x01_01_01;
            let corner = |x: i32, y: i32| {
                let (x, y) = point(x, y);
                vertex(x, y)
            };
            let Some(w) = overlay() else { break };
            w[0] = gp0::draw_mode(0, 0, 2, 0, true, true);
            w[1] = gp0::polygon_opcode(true, true, false, true, false);
            w[2] = corner(x + dx, y + dy);
            w[3] = 0;
            w[4] = vertex(tip.0, tip.1);
            w[5] = dark;
            w[6] = corner(x, y);
            w[7] = 0;
            w[8] = corner(x - dx, y - dy);
            drawn += 1;
        }
    }
    if l.glow > 0 {
        drawn += crate::hero_light::glow(MASK, 30, [145, 157, 193].map(|c| c * u32::from(l.glow) / 15));
    }
    // The oldest that can still live to the newest.
    let (now, last) = if l.on { (l.age, l.age) } else { (l.stopped.saturating_add(l.age), l.stopped) };
    let nth = |t: u16| u32::from(t) * 2 / 3;
    let mut words: &mut [u32] = &mut [];
    'motes: for i in nth(now.saturating_sub(LONGEST))..=nth(last) {
        let Some((x, y, w)) = Low::mote(i, now) else { continue };
        // A disc is two crossed black boxes, and a box at a pixel or two.
        let cut = (w * 6 + 8) >> 4;
        let mut size = (w, w - cut);
        for _ in 0..if cut > 0 { 2 } else { w.min(1) } {
            if words.is_empty() {
                let Some(next) = overlay() else { break 'motes };
                next.fill(0);
                (words, drawn) = (next, drawn + 1);
            }
            let (rect, rest) = words.split_at_mut(3);
            rect[0] = FLAT_RECT;
            rect[1] = vertex(x - size.0 / 2, y - size.1 / 2);
            rect[2] = vertex(size.0, size.1);
            size = (size.1, size.0);
            words = rest;
        }
    }
    drawn
}

/// Steps from the full level to the `Damaged` snapshot's: a tick each on the way back (2 s), twenty on the way down
/// (0.1 s).
const MUFFLE_DEEPEST: u8 = 120;
/// `To Lowpass`'s wait.
const MUFFLE_TICKS: u8 = 45;
/// The main volume at the full level, and what a step takes off: -4.94 dB at the deepest, midway between the snapshot's two
/// levels.
const FULL: i16 = 0x3FFF;
const STEP: i16 = 59;
struct Muffle {
    hold: u8,
    depth: u8,
    shown: u8,
}
static mut MUFFLE: Muffle = Muffle { hold: 0, depth: 0, shown: 0 };
fn muffle() -> &'static mut Muffle {
    unsafe { &mut *(&raw mut MUFFLE) }
}
/// `DAMAGE LOWPASS`: a hit that left him standing.
pub fn hit() {
    muffle().hold = MUFFLE_TICKS;
}
/// The pause menu's own sounds are the UI's, which the snapshot leaves alone; the next tick takes the level up again.
pub fn paused() {
    set_level(0);
}
fn level(depth: u8) -> i16 {
    FULL - i16::from(depth) * STEP
}
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
fn set_level(depth: u8) {
    let m = muffle();
    if m.shown != depth {
        m.shown = depth;
        #[cfg(not(test))]
        {
            let v = psx_spu::Volume(level(depth));
            psx_spu::set_main_volume(v, v);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(ticks: u16, on: bool, l: &mut Low) {
        for _ in 0..ticks {
            l.step(on);
        }
    }
    #[test]
    fn rays_close_breathe_seven_seconds_and_go_while_the_glow_stays() {
        let mut l = Low { on: false, age: 1000, stopped: 0, scale: WAITING, from: WAITING, fade: 0, glow: 0 };
        at(61, true, &mut l);
        assert!((CLOSED - 8..=CLOSED + 8).contains(&l.scale), "{}", l.scale);
        assert_eq!((l.fade, l.glow), (30, 15));
        at(60, true, &mut l);
        assert!((BREATH - 8..=BREATH).contains(&l.scale), "{}", l.scale);
        at(PULSE_END - 120 + 31, true, &mut l);
        assert_eq!((l.fade, l.glow), (0, 15));
        // A heal ends all of it.
        at(16, false, &mut l);
        assert_eq!((l.on, l.glow), (false, 0));
        // It starts over on the next hit.
        at(31, true, &mut l);
        assert_eq!((l.fade, l.glow), (30, 15));
    }
    #[test]
    fn motes_are_forty_a_second_rise_and_shrink_away() {
        let live = (0..400).filter(|&n| Low::mote(n, 300).is_some()).count();
        assert!((50..=70).contains(&live), "{live}");
        for n in 0..400 {
            let born = (n * 3 / 2) as u16;
            let (x, y, _) = Low::mote(n, born).unwrap();
            assert!((x - MASK.0).abs() <= 10 && (y - MASK.1 + 2).abs() <= 10, "{x} {y}");
            let ages: Vec<_> = (0..=LONGEST).filter_map(|t| Low::mote(n, born + t)).collect();
            assert!(ages.len() >= 60 && ages.iter().all(|m| (0..=11).contains(&m.2)));
            assert!(ages.last().unwrap().1 < y - 3 && ages.last().unwrap().2 <= 1);
        }
    }
    #[test]
    fn a_hit_falls_five_decibels_in_a_tenth_and_is_back_in_two_and_three_quarter_seconds() {
        assert_eq!((level(0), level(120)), (0x3FFF, 9303));
        assert!((1..=120).all(|d| level(d) < level(d - 1)));
        hit();
        let mut seen = vec![];
        for _ in 0..200 {
            tick(5, 0);
            seen.push(muffle().depth);
        }
        assert_eq!(seen[5], MUFFLE_DEEPEST);
        assert_eq!(seen[44], MUFFLE_DEEPEST);
        assert_eq!(seen.iter().position(|&d| d == 0), Some(164));
    }
}
