//! Bounded source grass/death particle systems. Source art/curves are cooked;
//! 60Hz integration, finite RNG precision and native damping remain approximations.
use psx_fx::NrLcg;
use core::num::NonZeroU16;
use hk_format::{u32_at, Room};
use hk_sim::ONE;
#[path = "break_effects.rs"]
pub mod break_effects;
#[path = "particle_perspective.rs"]
mod perspective;
/// Slots shared by the grass, death and break families. Must stay a multiple of
/// 32, which `break_effects::tick_specs` assumes for its pending bitmap, and
/// must agree with `POOL_CAPACITY` in host/break_effects.py, which refuses any
/// source emitter authored above it. The pool is static, so each slot costs
/// linked RAM rather than main's stack frame.
pub const CAPACITY: usize = 224;
/// The break-effect owner of `Dust Hit Med` raised at a nail hit (host/hk-cook break_effects/fx.rs).
pub const HIT_DUST_OWNER: usize = 0xD001;
/// A scene's own enemy death puff and grass leaves where it has no grass/death bank (game/src/fx.rs).
pub const DEATH_PUFF_OWNER: usize = 0xD060;
pub const GRASS_OWNER: usize = 0xD061;
/// Owners `AMBIENT_OWNER | n` are a scene's looping scenery systems (`Pool::raise_ambient`).
pub const AMBIENT_OWNER: u16 = 0xE000;
/// How far (Q16 world, x and y) from the camera a looping system is still raised: the 320x240 view's half
/// extent at the Knight's depth plus a margin for particles that drift in from just off screen.
const AMBIENT_REACH: [i32; 2] = [16 * ONE, 12 * ONE];
#[derive(Clone, Copy, Debug)]
pub struct Sample {
    pub size: i32,
    pub alpha: [u8; 2],
}
#[derive(Clone, Copy, Debug)]
pub struct Style {
    pub life: [u8; 2],
    pub speed: [i32; 2],
    pub size: [i32; 2],
    pub force: [i32; 2],
    pub dampen: i32,
    pub rotation: i32,
    pub count: u8,
    pub duration: u8,
    pub uv_scale: i32,
    pub colors: [[u8; 3]; 2],
    pub curves: &'static [Sample],
}
#[derive(Clone, Copy, Debug)]
pub struct EmitterSpec {
    pub state: u16,
    pub source: u32,
    pub origin: [i32; 3],
    pub basis: [[i32; 3]; 3],
    pub direction: [i32; 3],
}
#[derive(Clone, Copy, Debug)]
pub struct Bank {
    pub frames: [&'static [[u16; 4]]; 2],
    pub styles: &'static [Style],
    pub death_offset: [i32; 3],
}
#[derive(Clone, Copy, Debug)]
struct Particle {
    position: [i32; 3],
    velocity: [i32; 3],
    size: i32,
    force: i32,
    angle: i32,
    scene: u8,
    kind: u8,
    // Authored lifetimes are strictly positive. The zero niche makes
    // Option<Particle> the same size as Particle, saving four bytes per slot.
    life: NonZeroU16,
    age: u16,
    delay: u8,
    cell: u8,
    gradient: u8,
    color: [u8; 3],
    /// This particle's share of its style's baked start alpha, 255 when the
    /// style authored one start colour. Break families only; the legacy grass
    /// and death styles have no per-particle opacity and always store 255.
    start_alpha: u8,
}
pub struct Pool {
    particles: [Option<Particle>; CAPACITY],
    // One-based immutable track IDs; zero means scalar/no particle.
    // Empty slots therefore use the all-zero scalar sentinel.
    tracks: [u16; CAPACITY],
    /// Every occupied slot is below this one. Spawns fill the lowest free
    /// slots, so the scans stop here instead of stepping over the empty tail
    /// (a quarter of the break particles' tick was that step).
    high: u16,
    /// Simulation ticks of the break particles put off by `tick_break`.
    pending_steps: u8,
    active_count: u32,
    pub spawned: u32,
    pub dropped: u32,
    pub drawn: u32,
}
/// The one live pool, resident rather than carried.
///
/// It used to be a by-value field of `world::State`, which is a field of
/// `frame::Game`, which is a local of `main`: all of it sat in main's stack
/// frame, against a 48 KiB reservation whose high-water is unmeasured. Here it
/// is static, so it spends the linked gap the budget report actually tracks and
/// a capacity change costs main's frame nothing.
///
/// `geo::World` and `lifeblood::World` solve the same problem by handing `main`
/// a `&'static mut` to keep in `frame::Game`. That shape does not transfer:
/// `frame::Game` is built once, but `world::State` is replaced wholesale on
/// reset, and a reference field would need a second aliasing `&'static mut` at
/// every one. So this follows `shop::state()` and `charms::state()` instead,
/// which exist for the same reason: one resident copy nothing can duplicate.
static mut POOL: Pool = Pool::new();
pub fn pool() -> &'static mut Pool {
    unsafe { &mut *core::ptr::addr_of_mut!(POOL) }
}
#[no_mangle]
pub static mut HK_PARTICLES_ACTIVE: u32 = 0;
/// Looping scenery systems raised (`Pool::raise_ambient`), for walks.
#[no_mangle]
pub static mut HK_AMBIENT_RAISED: u32 = 0;
#[no_mangle]
pub static mut HK_PARTICLES_SPAWNED: u32 = 0;
#[no_mangle]
pub static mut HK_PARTICLES_DROPPED: u32 = 0;
#[no_mangle]
pub static mut HK_PARTICLES_DRAWN: u32 = 0;
impl Pool {
    pub const fn new() -> Self {
        Self {
            particles: [None; CAPACITY],
            tracks: [0; CAPACITY],
            high: 0,
            pending_steps: 0,
            active_count: 0,
            spawned: 0,
            dropped: 0,
            drawn: 0,
        }
    }
    pub fn active(&self) -> usize {
        self.active_count as usize
    }
    /// The slots a scan visits: every occupied one, in slot order.
    #[inline(always)]
    fn span(&self) -> usize {
        self.high as usize
    }
    /// Record a particle placed in `slot`.
    #[inline(always)]
    fn placed(&mut self, slot: usize) {
        if slot >= self.high as usize {
            self.high = slot as u16 + 1;
        }
    }
    fn publish(&mut self) {
        while self.high > 0 && self.particles[self.high as usize - 1].is_none() {
            self.high -= 1;
        }
        // Native tests independently recount every published mutation batch;
        // the guest reads only the exact cached count, even for empty pools.
        #[cfg(test)]
        assert_eq!(self.active(), self.particles.iter().flatten().count());
        #[cfg(target_arch = "mips")]
        unsafe {
            core::ptr::write_volatile(
                core::ptr::addr_of_mut!(HK_PARTICLES_ACTIVE),
                self.active() as u32,
            );
            core::ptr::write_volatile(core::ptr::addr_of_mut!(HK_PARTICLES_SPAWNED), self.spawned);
            core::ptr::write_volatile(core::ptr::addr_of_mut!(HK_PARTICLES_DROPPED), self.dropped);
            core::ptr::write_volatile(core::ptr::addr_of_mut!(HK_PARTICLES_DRAWN), self.drawn);
        }
    }
    pub fn clear_scene(&mut self, scene: usize) {
        let span = self.span();
        for (i, p) in self.particles[..span].iter_mut().enumerate() {
            if p.as_ref().is_some_and(|p| p.scene as usize == scene) {
                *p = None;
                self.tracks[i] = 0;
                self.active_count -= 1;
            }
        }
        if self.active_count == 0 {
            self.pending_steps = 0;
        }
        self.publish();
    }
    pub fn spawn_break(&mut self, scene: usize, owner: usize, kind: u8, facing: i32) {
        break_effects::spawn_specs(
            self,
            scene,
            owner,
            kind,
            facing,
            break_effects::scene_emitters(scene),
            break_effects::scene_styles(scene),
        );
    }
    /// `spawn_break` with `owner`'s emitters moved by `offset`.
    pub fn spawn_break_at(&mut self, scene: usize, owner: usize, offset: [i32; 2]) {
        break_effects::spawn_specs_at(
            self,
            scene,
            owner,
            break_effects::scene_emitters(scene),
            break_effects::scene_styles(scene),
            offset,
        );
    }
    /// `spawn_break_at` for a set piece that is raised again and again (a nail hit's dust, a door's
    /// chips): the particles already spawned seed the stream, so no two raises are the same.
    pub fn spawn_break_salted(&mut self, scene: usize, owner: usize, offset: [i32; 2]) {
        let salt = self.spawned.wrapping_mul(0x9e37_79b9);
        break_effects::spawn_specs_salted(
            self,
            scene,
            owner,
            break_effects::scene_emitters(scene),
            break_effects::scene_styles(scene),
            offset,
            salt,
        );
    }
    /// One simulation tick has passed for the break particles. They are only drawn, so the work
    /// waits for the next picture (`tick_break`) and is done there once for all the ticks since
    /// the last: a burst of eighty shards cost half a vblank a tick, and a simulation tick that
    /// takes a vblank never lets the frame it is in end.
    pub fn defer_break_tick(&mut self) {
        if self.active_count != 0 {
            self.pending_steps = (self.pending_steps + 1).min(break_effects::MAX_STEPS as u8);
        }
    }
    /// The break particles' pass for the ticks put off since the last one, before a picture.
    pub fn tick_break(
        &mut self,
        scene: usize,
        coverage: [i32; 4],
        count: usize,
        edge: impl Fn(usize) -> [i32; 4],
    ) {
        let steps = u32::from(core::mem::take(&mut self.pending_steps));
        if steps == 0 {
            return;
        }
        break_effects::tick_specs_by(
            self,
            scene,
            break_effects::scene_styles(scene),
            coverage,
            count,
            edge,
            steps,
        );
    }
    /// The scene's looping scenery systems (owners `AMBIENT_OWNER | n`, host/hk-cook
    /// break_effects/scenery.rs): each emitter is raised every `angle_offset` ticks (its period, with
    /// its count thinned to the scene's share of the pool at cook time) while its origin is within
    /// `AMBIENT_REACH` of the camera. One call per simulation tick.
    #[cfg(not(test))]
    #[inline(never)]
    pub fn raise_ambient(&mut self, scene: usize) {
        // The simulation's own tick count (main.rs), so a period does not drift with dropped frames.
        let (tick, cx, cy) =
            unsafe { (crate::HK_SIM_TICKS, crate::camera::HK_CAMERA_X, crate::camera::HK_CAMERA_Y) };
        let emitters = break_effects::scene_emitters(scene);
        for e in emitters.iter().filter(|e| e.owner & 0xF000 == AMBIENT_OWNER) {
            let period = e.angle_offset as u32;
            if period == 0
                || tick.wrapping_add(u32::from(e.owner)) % period != 0
                || (e.origin[0] - cx).abs() > AMBIENT_REACH[0]
                || (e.origin[1] - cy).abs() > AMBIENT_REACH[1]
            {
                continue;
            }
            self.spawn_break_salted(scene, usize::from(e.owner), [0, 0]);
            unsafe { HK_AMBIENT_RAISED = HK_AMBIENT_RAISED.wrapping_add(1) };
        }
    }
    pub fn spawn_grass(&mut self, scene: usize, emitter: EmitterSpec, bank: Bank) {
        self.spawn(scene, 0, emitter, bank);
    }
    pub fn spawn_death(&mut self, scene: usize, source: u32, position: [i32; 3], bank: Bank) {
        let origin = core::array::from_fn(|i| position[i] + bank.death_offset[i]);
        self.spawn(
            scene,
            1,
            EmitterSpec {
                state: 0,
                source,
                origin,
                basis: [[ONE, 0, 0], [0, ONE, 0], [0, 0, ONE]],
                direction: [0, 0, ONE],
            },
            bank,
        );
    }
    #[inline(never)]
    #[cfg_attr(not(test), optimize(size))]
    fn spawn(&mut self, scene: usize, kind: usize, emitter: EmitterSpec, bank: Bank) {
        assert!(scene < 256);
        let style = bank.styles[kind];
        assert!(style.duration > 0 && style.curves.len() == 65);
        let mut rng = emitter.source ^ 0xb5297a4d;
        let mut search = 0;
        for i in 0..style.count {
            while search < CAPACITY && self.particles[search].is_some() {
                search += 1;
            }
            if search == CAPACITY {
                self.dropped = self.dropped.saturating_add((style.count - i) as u32);
                break;
            }
            let life = range(&mut rng, [style.life[0] as i32, style.life[1] as i32]) as u16;
            let speed = range(&mut rng, style.speed);
            let size = range(&mut rng, style.size);
            let force = range(&mut rng, style.force);
            let angle = range(&mut rng, [0, 360 * ONE - 1]);
            let color_seed = (random(&mut rng) >> 24) as i32;
            let color = core::array::from_fn(|j| {
                (style.colors[0][j] as i32
                    + (style.colors[1][j] as i32 - style.colors[0][j] as i32) * color_seed / 255)
                    as u8
            });
            let gradient = (random(&mut rng) >> 24) as u8;
            let (offset, direction) = if kind == 0 {
                let p = core::array::from_fn::<_, 3, _>(|_| range(&mut rng, [-ONE / 2, ONE / 2]));
                (
                    core::array::from_fn(|j| dot3(emitter.basis[j], p)),
                    emitter.direction,
                )
            } else {
                // Uniform sphere volume via bounded rejection. Explicit rare fallback
                // reports no false source-RNG parity; all positions stay in source radius1.
                let mut p = [0, 0, ONE / 2];
                for _ in 0..16 {
                    let trial = core::array::from_fn::<_, 3, _>(|_| range(&mut rng, [-ONE, ONE]));
                    let n = length3(trial);
                    if n > 0 && n <= ONE {
                        p = trial;
                        break;
                    }
                }
                let n = length3(p);
                (p, core::array::from_fn(|j| divq(p[j], n)))
            };
            self.tracks[search] = 0;
            self.placed(search);
            self.particles[search] = Some(Particle {
                position: core::array::from_fn(|j| emitter.origin[j] + offset[j]),
                velocity: core::array::from_fn(|j| mulq(direction[j], speed)),
                size,
                force,
                angle,
                scene: scene as u8,
                kind: kind as u8,
                life: NonZeroU16::new(life).expect("positive particle lifetime"),
                age: 0,
                delay: (((i as u16 + 1) * style.duration as u16 - 1) / style.count as u16) as u8,
                cell: if kind == 0 {
                    (random(&mut rng) % 3) as u8
                } else {
                    0
                },
                gradient,
                color,
                start_alpha: 255,
            });
            self.active_count += 1;
            self.spawned = self.spawned.saturating_add(1);
            search += 1;
        }
        self.publish();
    }
    /// Tick through the existing fixed simulation clock. Metadata is scene-wide;
    /// crossing grid cells never restarts an emitter or swaps a particle's cell.
    #[inline(never)]
    pub fn tick(&mut self, scene: usize, bank: Option<Bank>) {
        let Some(bank) = bank else {
            return;
        };
        let span = self.span();
        for slot in &mut self.particles[..span] {
            let Some(p) = slot else {
                continue;
            };
            if p.scene as usize != scene || p.kind >= 2 {
                continue;
            }
            #[cfg(target_arch = "mips")]
            crate::input::checkpoint();
            if p.delay > 0 {
                p.delay -= 1;
                continue;
            }
            p.age += 1;
            if p.age >= p.life.get() {
                *slot = None;
                self.active_count -= 1;
                continue;
            }
            let style = bank.styles[p.kind as usize];
            p.velocity[1] += p.force / 60;
            // isqrt(L) > ONE exactly when L >= (ONE+1)^2: below that the root
            // is never needed.
            if length_squared(p.velocity) >= psx_math::WideU::mul(ONE as u32 + 1, ONE as u32 + 1) {
                let speed = length3(p.velocity);
                if speed > ONE {
                    // Source LimitVelocity.dampen is a fractional reduction above speed1;
                    // native substep/delta scaling is not exposed in the serialized data.
                    let limited = speed - mulq(speed - ONE, style.dampen);
                    damp_velocity(&mut p.velocity, limited, speed);
                }
            }
            for j in 0..3 {
                p.position[j] += p.velocity[j] / 60;
            }
            p.angle = (p.angle + style.rotation / 60).rem_euclid(360 * ONE);
        }
        self.publish();
    }
    /// The break particles that go in front of the Knight and his slash (`Style` additive bit 1),
    /// after everything that is behind him; counted with the rest in `drawn`.
    #[inline(never)]
    #[cfg_attr(target_arch = "mips", optimize(size))]
    pub fn draw_front(&mut self, scene: usize, camera: (i32, i32)) -> u32 {
        let span = self.span();
        let before = self.drawn;
        for (i, slot) in self.particles[..span].iter().enumerate() {
            let Some(p) = slot.as_ref() else {
                continue;
            };
            if p.scene as usize == scene && p.kind >= 2 && p.delay == 0 {
                self.drawn +=
                    u32::from(break_effects::draw_particle(p, self.tracks[i], camera, true));
                // A burst's draw can outlast a vblank: take the pad poll that came due, every 16th
                // particle (every one cost 2 to 3 % of a burst's frame time).
                #[cfg(not(test))]
                if i & 15 == 0 {
                    crate::input::poll_only();
                }
            }
        }
        self.publish();
        self.drawn - before
    }
    #[inline(never)]
    pub fn draw(
        &mut self,
        scene: usize,
        bank: Option<Bank>,
        room: &Room,
        camera: (i32, i32),
    ) -> u32 {
        self.drawn = 0;
        let span = self.span();
        for (i, slot) in self.particles[..span].iter().enumerate() {
            let Some(p) = slot.as_ref() else {
                continue;
            };
            if p.scene as usize == scene && p.kind >= 2 && p.delay == 0 {
                self.drawn +=
                    u32::from(break_effects::draw_particle(p, self.tracks[i], camera, false));
                // A burst's draw can outlast a vblank: take the pad poll that came due, every 16th
                // particle (every one cost 2 to 3 % of a burst's frame time).
                #[cfg(not(test))]
                if i & 15 == 0 {
                    crate::input::poll_only();
                }
            }
        }
        let Some(bank) = bank else {
            self.publish();
            return self.drawn;
        };
        for p in self.particles[..span]
            .iter()
            .flatten()
            .filter(|p| p.scene as usize == scene && p.delay == 0 && p.kind < 2)
        {
            let kind = p.kind as usize;
            let style = bank.styles[kind];
            let phase = (p.age as usize * 64 / p.life.get() as usize).min(64);
            let sample = style.curves[phase];
            let alpha = sample.alpha[0] as i32
                + (sample.alpha[1] as i32 - sample.alpha[0] as i32) * p.gradient as i32 / 255;
            let level = (alpha * 4 + 127) / 255;
            if level == 0 {
                continue;
            }
            let cell = if kind == 0 {
                p.cell as usize
            } else {
                ((p.age as u32 * 9 * style.uv_scale as u32) / (p.life.get() as u32 * 65536)).min(8)
                    as usize
            };
            let frame = bank.frames[kind][cell][level as usize - 1];
            let texture = u32_at(room.frame(frame as usize), 0) as usize;
            assert!(!room.texture(texture).is_streamed());
            let half = mulq(p.size, sample.size) / 2;
            let mut verts = [(0i16, 0i16); 4];
            // Same perspective as the source room camera; source particles retain Z.
            let depth = 2496922 + p.position[2];
            if depth <= ONE {
                continue;
            }
            let scale = perspective::scale(depth);
            let rotation = crate::world::debris::Rotation::new(p.angle);
            for (dst, corner) in
                verts
                    .iter_mut()
                    .zip([[-half, half], [half, half], [-half, -half], [half, -half]])
            {
                let v = rotation.apply(corner);
                let x = p.position[0] + v[0] - camera.0;
                let y = p.position[1] + v[1] - camera.1;
                *dst = (
                    (160 + psx_math::int32::mul_shr_i32(x >> 8, scale as i32, 20)) as i16,
                    (120 - psx_math::int32::mul_shr_i32(y >> 8, scale as i32, 20)) as i16,
                );
            }
            if verts.iter().all(|v| v.0 < 0)
                || verts.iter().all(|v| v.0 >= 320)
                || verts.iter().all(|v| v.1 < 0)
                || verts.iter().all(|v| v.1 >= 240)
            {
                continue;
            }
            crate::render::texture_material_alpha(
                texture,
                verts,
                (p.color[0], p.color[1], p.color[2]),
                crate::render::SOURCE_ALPHA_COVERAGE,
            );
            self.drawn += 1;
        }
        self.publish();
        self.drawn
    }
}
fn random(seed: &mut u32) -> u32 {
    *seed = NrLcg::step(*seed);
    *seed
}
fn range(seed: &mut u32, b: [i32; 2]) -> i32 {
    b[0] + psx_math::WideU::mul(random(seed), (b[1] - b[0] + 1) as u32).high() as i32
}
fn mulq(a: i32, b: i32) -> i32 {
    psx_math::int32::mul_shr_trunc_i32(a, b, 16)
}
fn divq(a: i32, b: i32) -> i32 {
    psx_math::int32::mul_div_i32(a, ONE, b)
}
fn dot3(a: [i32; 3], b: [i32; 3]) -> i32 {
    mulq(a[0], b[0]) + mulq(a[1], b[1]) + mulq(a[2], b[2])
}
fn length_squared(v: [i32; 3]) -> psx_math::WideU {
    v.iter().fold(psx_math::WideU::ZERO, |sum, x| sum.mul_add(x.unsigned_abs(), x.unsigned_abs()))
}
/// Exact floor length. Outlined once: legacy and break particles share this
/// hot path, and psx-math's root inlines about 1 KB of unrolled code.
#[inline(never)]
fn length3(v: [i32; 3]) -> i32 {
    length_squared(v).isqrt() as i32
}
/// Each component times `limited / speed`, truncated toward zero: the same
/// result as `break_effects::scale_velocity`, bit for bit.
///
/// A burst particle above the speed limit almost always overflows 32 bits in
/// `v * limited`, so scale_velocity paid one software 64/32 divide per
/// component. Here the only wide divide is the Q31 ratio, once per particle.
/// `|v| * ratio >> 31` then lands on the exact quotient or one below it
/// (the ratio's floor loses under one part in 2^31 and `|v| <= 2^31`), and the
/// remainder `|v| * limited - q * speed` tells which: it is below `2 * speed`,
/// so it fits 32 bits and wrapping word multiplies compute it exactly.
fn damp_velocity(velocity: &mut [i32; 3], limited: i32, speed: i32) {
    if speed <= 0 || limited < 0 || limited > speed {
        // A dampen outside [0, ONE] (not in the cooked styles) can push the
        // ratio past one; keep the general path for it.
        for v in velocity {
            *v = break_effects::scale_velocity(*v, limited, speed);
        }
        return;
    }
    let (limited, speed) = (limited as u32, speed as u32);
    // floor(limited * 2^31 / speed) <= 2^31 because limited <= speed.
    let ratio = psx_math::WideU::from_parts(limited >> 1, limited << 31)
        .div_rem_u32(speed)
        .0
        .low();
    for v in velocity {
        let magnitude = v.unsigned_abs();
        let mut q = psx_math::WideU::mul(magnitude, ratio).shr_u32(31);
        let rest = magnitude
            .wrapping_mul(limited)
            .wrapping_sub(q.wrapping_mul(speed));
        if rest >= speed {
            q += 1;
        }
        *v = if *v < 0 {
            q.wrapping_neg() as i32
        } else {
            q as i32
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Keep the prior full legacy update as the differential oracle: compare
    /// every surviving particle and lifecycle field after every fixed tick.
    fn legacy_reference(pool: &mut Pool, scene: usize, bank: Option<Bank>, paths: &mut [usize; 2]) {
        let Some(bank) = bank else {
            return;
        };
        for slot in &mut pool.particles {
            let Some(p) = slot else {
                continue;
            };
            if p.scene as usize != scene || p.kind >= 2 {
                continue;
            }
            if p.delay > 0 {
                p.delay -= 1;
                continue;
            }
            p.age += 1;
            if p.age >= p.life.get() {
                *slot = None;
                continue;
            }
            let style = bank.styles[p.kind as usize];
            p.velocity[1] += p.force / 60;
            let speed = length3(p.velocity);
            if speed > ONE {
                let limited = speed - mulq(speed - ONE, style.dampen);
                for v in &mut p.velocity {
                    paths[usize::from(v.checked_mul(limited).is_none())] += 1;
                    *v = (*v as i64 * limited as i64 / speed as i64) as i32;
                }
            }
            for j in 0..3 {
                p.position[j] += p.velocity[j] / 60;
            }
            p.angle = (p.angle + style.rotation / 60).rem_euclid(360 * ONE);
        }
        pool.active_count = pool.particles.iter().flatten().count() as u32;
    }
    fn wide_scale(v: i32, limited: i32, speed: i32) -> i32 {
        (v as i64 * limited as i64 / speed as i64) as i32
    }
    fn damped(v: [i32; 3], limited: i32, speed: i32) -> [i32; 3] {
        let mut out = v;
        damp_velocity(&mut out, limited, speed);
        out
    }
    /// The shared ratio must not cost a single LSB anywhere a legacy particle
    /// can be: speeds just above the ONE limit up to far past the cooked
    /// styles' launch speeds, every dampen in [0, ONE], components of either
    /// sign up to the full speed. An error bound of zero is the bar because
    /// the pool test below compares the whole simulation for equality.
    #[test]
    fn damped_velocity_is_exact_over_the_particle_ranges() {
        let mut checked = 0u32;
        for speed in (ONE + 1..=256 * ONE)
            .step_by(131_071)
            .chain([ONE + 1, 30 * ONE])
        {
            for dampen in (0..=ONE).step_by(4099).chain([1, 19661, ONE]) {
                let limited = speed - mulq(speed - ONE, dampen);
                for v in (-speed..=speed)
                    .step_by(speed as usize / 97)
                    .chain([-speed, -1, 0, 1, speed])
                {
                    let w = speed - v.abs();
                    let velocity = [v, -w, w / 3];
                    let expected = velocity.map(|c| wide_scale(c, limited, speed));
                    assert_eq!(
                        damped(velocity, limited, speed),
                        expected,
                        "{velocity:?} {limited} {speed}"
                    );
                    checked += 1;
                }
            }
        }
        assert!(checked > 300_000, "{checked}");
        // And anywhere in the domain the helper claims: any component, any
        // 0 <= limited <= speed, including the ratio's ends and i32::MIN.
        let mut seed = 0x5eed_1e57u32;
        for i in 0..200_000 {
            let speed = (random(&mut seed) & 0x7fff_ffff).max(1) as i32;
            let limited = match i % 8 {
                0 => speed,
                1 => 0,
                2 => speed - 1,
                _ => (random(&mut seed) % (speed as u32 + 1)) as i32,
            };
            let v = [random(&mut seed) as i32, i32::MIN, i32::MAX];
            let expected = v.map(|c| wide_scale(c, limited, speed));
            assert_eq!(
                damped(v, limited, speed),
                expected,
                "{v:?} {limited} {speed}"
            );
        }
        // Outside [0, speed] the general path answers, as before.
        for (limited, speed) in [(-ONE, 2 * ONE), (3 * ONE, 2 * ONE), (ONE, -ONE)] {
            let v = [7 * ONE, -9 * ONE, 1];
            assert_eq!(
                damped(v, limited, speed),
                v.map(|c| wide_scale(c, limited, speed))
            );
        }
    }
    #[test]
    fn legacy_full_pool_matches_wide_reference_through_expiry_and_scene_changes() {
        static CURVES: [Sample; 1] = [Sample {
            size: ONE,
            alpha: [255; 2],
        }];
        const STYLE: Style = Style {
            life: [80, 96],
            speed: [0, ONE],
            size: [ONE; 2],
            force: [0; 2],
            dampen: 19661,
            rotation: -231 * ONE,
            count: 1,
            duration: 1,
            uv_scale: ONE,
            colors: [[128; 3]; 2],
            curves: &CURVES,
        };
        static STYLES: [Style; 2] = [
            STYLE,
            Style {
                dampen: 0,
                rotation: 377 * ONE,
                ..STYLE
            },
        ];
        let bank = Bank {
            frames: [&[], &[]],
            styles: &STYLES,
            death_offset: [0; 3],
        };
        let mut fast = Pool::new();
        for i in 0..CAPACITY {
            let velocity = match i % 7 {
                0 => [0; 3],
                1 => [-1, 7, 0],
                2 => [ONE, 0, 0],
                3 => [2 * ONE, -ONE, 1],
                4 => [1_000_000_000, -500_000_000, 0],
                5 => [-123_456_789, 987_654, 31],
                _ => [7 * ONE, -9 * ONE, 3 * ONE],
            };
            fast.placed(i);
            fast.particles[i] = Some(Particle {
                position: [i as i32, -12345, 765],
                velocity,
                size: ONE,
                force: if i % 7 == 0 { 0 } else { -137 * ONE },
                angle: if i % 2 == 0 { -1 } else { 360 * ONE + 1 },
                scene: (i % 3) as u8,
                kind: (i % 5 % 3) as u8,
                life: NonZeroU16::new(80 + (i % 17) as u16).unwrap(),
                age: (i % 11) as u16,
                delay: (i % 4) as u8,
                cell: (i % 9) as u8,
                gradient: i as u8,
                color: [37, 89, 123],
                start_alpha: 255,
            });
        }
        fast.active_count = CAPACITY as u32;
        fast.spawned = CAPACITY as u32;
        fast.dropped = 11;
        fast.drawn = 17;
        let mut reference = Pool {
            particles: fast.particles,
            tracks: [0; CAPACITY],
            high: fast.high,
            pending_steps: 0,
            active_count: CAPACITY as u32,
            spawned: CAPACITY as u32,
            dropped: 11,
            drawn: 17,
        };
        let mut paths = [0; 2];
        for tick in 0..384 {
            let scene = tick / 17 % 3;
            let selected = if tick % 19 == 0 { None } else { Some(bank) };
            fast.tick(scene, selected);
            legacy_reference(&mut reference, scene, selected, &mut paths);
            assert_eq!(fast.active(), reference.active(), "tick {tick}");
            for (index, (actual, expected)) in
                fast.particles.iter().zip(&reference.particles).enumerate()
            {
                match (actual, expected) {
                    (None, None) => {}
                    (Some(a), Some(b)) => {
                        perspective::assert_vertices(
                            a.position,
                            a.angle,
                            a.size,
                            (tick as i32 * 7919, -(tick as i32) * 3571),
                        );
                        assert_eq!(
                            (a.position, a.velocity, a.angle, a.force, a.age, a.delay),
                            (b.position, b.velocity, b.angle, b.force, b.age, b.delay),
                            "tick {tick},slot {index}"
                        );
                        assert_eq!(
                            (a.size, a.scene, a.kind, a.life, a.cell, a.gradient, a.color),
                            (b.size, b.scene, b.kind, b.life, b.cell, b.gradient, b.color)
                        );
                    }
                    _ => panic!("lifecycle mismatch at tick {tick},slot {index}"),
                }
            }
            assert_eq!(
                (fast.spawned, fast.dropped, fast.drawn),
                (reference.spawned, reference.dropped, reference.drawn)
            );
        }
        assert!(
            paths[0] > 100 && paths[1] > 100,
            "exercise native and wide paths: {paths:?}"
        );
        assert!(
            fast.particles.iter().flatten().all(|p| p.kind >= 2),
            "all legacy particles expire"
        );
    }
}
