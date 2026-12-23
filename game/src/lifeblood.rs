//! Source HealthCocoon/ScuttlerControl subset. Two authored bugs, no heap.
//! Run/land/activation/heal timings come from the installed CIL. Terrain uses
//! the existing 60Hz swept-box solver rather than claiming native Box2D parity.
use psx_fx::NrLcg;
use crate::sine::sin;
use hk_sim::{polygon_hits_box, Params, Player, ONE};
#[derive(Clone, Copy, Debug)]
pub struct Spec {
    pub scene: usize,
    pub origin: [i32; 2],
    pub bounds: [i32; 4],
    pub fling_speed: [i32; 2],
    pub fling_angle: [i32; 2],
    pub spread: [i32; 2],
    pub scale: [i32; 2],
    pub speed: [i32; 2],
    pub body: [i32; 4],
    pub gravity: i32,
    pub acceleration: i32,
    pub activate_ticks: u16,
    pub heal_ticks: u16,
    pub land_ticks: u16,
    pub bounce_ticks: u16,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Air,
    Land,
    Run,
    Bounce,
    Healing,
}
#[derive(Clone, Copy, Debug)]
pub struct Bug {
    pub body: Player,
    pub vx: i32,
    pub scale: i32,
    pub max_speed: i32,
    pub phase: Phase,
    pub age: u32,
    pub animation_age: u32,
    /// Countdown outside Run. In Run, 1 means resume at the direction read.
    pub timer: u16,
    pub direction: i32,
    bounce: BounceSample,
}
/// ObjectBounce.FixedUpdate records the displacement since its previous
/// sample and the speed immediately before integrating physics.
#[derive(Clone, Copy, Debug, Default)]
struct BounceSample {
    last: [i32; 2],
    displacement: [i32; 2],
    speed: i32,
    clock: u8,
}
impl BounceSample {
    fn sample(&mut self, body: &Player, vx: i32) {
        // Four 50 Hz callbacks per sample, on the port's 60 Hz clock.
        self.clock += 5;
        if self.clock >= 24 {
            self.clock -= 24;
            self.displacement = [body.x - self.last[0], body.y - self.last[1]];
            self.last = [body.x, body.y];
            self.speed = hk_sim::fixed::hypot(vx, body.vy) as i32;
        }
    }

    #[inline(never)]
    fn reflect(&self, rng: &mut u32, wall: bool) -> [i32; 2] {
        let [dx, dy] = self.displacement;
        let len = hk_sim::fixed::hypot(dx, dy) as i32;
        if len == 0 {
            return [0; 2];
        }
        // ObjectBounce 1170: speed * 0.45 * Random.Range(0.8, 1.2).
        let speed = mul(mul(self.speed, 29491), range(rng, [52429, 78643]));
        let reflected = if wall { [-dx, dy] } else { [dx, -dy] };
        reflected.map(|d| hk_sim::fixed::mul_div_i32(d, speed, len))
    }
}
pub struct World {
    pub bugs: [Option<Bug>; 2],
    opened: bool,
    opened_age: u16,
    rng: u32,
    pub granted: u32,
    pub struck: u32,
    /// Ticks since the last heal's screen flash began, 0 when none runs (`flash_level`).
    flash: u8,
}
/// `ScuttlerControl`'s Heal, once its 1.2 s wait ends: it spawns `screenFlash` (sharedassets6 `Screen Flash`, a
/// solid white sprite scaled over the whole view, material `UIFontBlendOverlay`, shader
/// `UI/BlendModes/Font/Overlay`), sets the material colour to (0, 0.7, 1) and its `Fade Away` FSM eases the alpha from
/// 0 to `Opacity` 1 over `In Time` 0.25 s and back to 0 over `Out Time` 0.5 s, both `EaseColor` with ease type 21,
/// `linear` in PlayMaker's `EaseType`; then the blue mask is granted. A grant at a scene unload (the `UnloadingLevel`
/// callback) has no flash.
pub const FLASH_IN: u8 = 15;
pub const FLASH_OUT: u8 = 30;
/// The flash's strength (255 at its peak) `age` ticks after it began: linear in and out, as the FSM's two
/// `EaseColor`s are. 0 before it starts and once it has gone.
pub const fn flash_level(age: u8) -> u8 {
    if age == 0 || age > FLASH_IN + FLASH_OUT {
        0
    } else if age <= FLASH_IN {
        (255 * age as u32 / FLASH_IN as u32) as u8
    } else {
        (255 * (FLASH_IN + FLASH_OUT - age) as u32 / FLASH_OUT as u32) as u8
    }
}
impl Strike {
    /// Record one struck Scuttler. There are two bugs, so a third never comes.
    pub fn add_hit(&mut self, at: [i32; 2]) {
        if let Some(slot) = self.hit_at.iter_mut().find(|s| s.is_none()) {
            *slot = Some(at);
        }
        self.hit_bugs += 1;
    }
    /// The positions of the Scuttlers struck, in strike order.
    pub fn hits(&self) -> impl Iterator<Item = [i32; 2]> + '_ {
        self.hit_at.iter().flatten().copied()
    }
}
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Strike {
    pub opened: bool,
    pub hit_bugs: u16,
    /// Where each Scuttler this swing struck was, in strike order: `ScuttlerControl.Hit` runs once
    /// per bug, so each gets its own blood, sounds and shake there.
    pub hit_at: [Option<[i32; 2]>; 2],
}
#[no_mangle]
pub static mut HK_LIFEBLOOD_OPENED: u32 = 0;
#[no_mangle]
pub static mut HK_LIFEBLOOD_ACTIVE: u32 = 0;
#[no_mangle]
pub static mut HK_LIFEBLOOD_GRANTED: u32 = 0;
#[no_mangle]
pub static mut HK_LIFEBLOOD_STRUCK: u32 = 0;
fn checkpoint() {
    #[cfg(not(test))]
    crate::input::checkpoint();
}
impl World {
    pub const fn new() -> Self {
        Self {
            bugs: [None; 2],
            opened: false,
            opened_age: 0,
            rng: 12337,
            granted: 0,
            struck: 0,
            flash: 0,
        }
    }
    pub fn reset(&mut self) {
        *self = Self::new();
        self.publish();
    }
    pub fn opened(&self) -> bool {
        self.opened
    }
    /// Only a real scene load seats the saved state. Crossing a view boundary
    /// must preserve live Scuttlers, pending heals and the current splat.
    pub fn enter_scene(&mut self, opened: bool) {
        self.opened = opened;
        self.opened_age = 15;
        self.bugs = [None; 2];
        self.flash = 0;
        self.publish();
    }
    /// Splat2 reaches its transparent seventh frame at 6/24 seconds.
    pub fn splat_visible(&self) -> bool {
        self.opened && self.opened_age < 15
    }
    /// Splat and Splat2 share all six visible poses at 24 Hz. The resident
    /// first pose also covers a full request queue. The Heal timer continues
    /// for another 57 ticks after the child's Splat has disappeared.
    #[cfg(not(test))]
    pub fn request_splats(&self, needed: &mut [u16], len: &mut usize) -> [u8; 3] {
        let mut result = [0; 3];
        if !self.opened || !here() { return result; }
        let mut seen = 0u8;
        let mut request = |age: u16| {
            if age >= 15 { return 0; }
            let pose = age * 2 / 5;
            if pose == 0 { return 1; }
            use crate::ability_art as art;
            let clip = art::SPLAT_FIRST + usize::from(pose) - 1;
            let id = art::frame_index(clip, 0);
            if seen & (1 << pose) == 0 {
                if !art::request_parts(id..id+1, needed, len) { return 1; }
                seen |= 1 << pose;
            }
            pose as u8 + 1
        };
        result[0] = request(self.opened_age);
        for (i, slot) in self.bugs.iter().enumerate() {
            if let Some(bug) = slot.as_ref().filter(|b| b.phase == Phase::Healing) {
                result[i+1] = request(LIFE_SPEC.heal_ticks - bug.timer);
            }
        }
        result
    }
    /// The heal flash's strength now (`flash_level`).
    pub fn flash(&self) -> u8 {
        flash_level(self.flash)
    }
    fn publish(&self) {
        #[cfg(not(test))]
        presentation::set_flash(self.flash());
        #[cfg(not(test))]
        unsafe {
            HK_LIFEBLOOD_OPENED = u32::from(self.opened);
            HK_LIFEBLOOD_ACTIVE = self
                .bugs
                .iter()
                .flatten()
                .filter(|b| b.phase != Phase::Healing)
                .count() as u32;
            HK_LIFEBLOOD_GRANTED = self.granted;
            HK_LIFEBLOOD_STRUCK = self.struck;
        }
    }
    #[inline(never)]
    #[cfg_attr(target_arch = "mips", optimize(size))]
    pub fn strike_with(&mut self, spec: Spec, scene: usize, polygon: &[[i32; 2]]) -> Strike {
        if scene != spec.scene || !(3..=16).contains(&polygon.len()) {
            return Strike::default();
        }
        let mut event = Strike::default();
        if !self.opened && polygon_hits_box(polygon, spec.bounds) {
            self.opened = true;
            self.opened_age = 0;
            event.opened = true;
            for slot in &mut self.bugs {
                let angle = range(&mut self.rng, spec.fling_angle);
                let speed = range(&mut self.rng, spec.fling_speed);
                let x = spec.origin[0] + range(&mut self.rng, [-spec.spread[0], spec.spread[0]]);
                let y = spec.origin[1] + range(&mut self.rng, [-spec.spread[1], spec.spread[1]]);
                let mut body = Player::spawn(x, y);
                body.vy = mul(speed, sin(angle));
                *slot = Some(Bug {
                    body,
                    vx: mul(speed, sin(angle + 90 * ONE)),
                    scale: range(&mut self.rng, spec.scale),
                    max_speed: range(&mut self.rng, spec.speed),
                    phase: Phase::Air,
                    age: 0,
                    animation_age: 0,
                    timer: 0,
                    direction: 1,
                    bounce: BounceSample::default(),
                });
            }
        }
        for bug in self.bugs.iter_mut().flatten() {
            if bug.phase == Phase::Healing || bug.age < u32::from(spec.activate_ticks) {
                continue;
            }
            if polygon_hits_box(polygon, bug.bounds(spec)) {
                bug.phase = Phase::Healing;
                bug.timer = spec.heal_ticks;
                bug.vx = 0;
                bug.body.vy = 0;
                event.add_hit([bug.body.x, bug.body.y]);
                self.struck += 1;
            }
        }
        self.publish();
        event
    }
    /// One gameplay60Hz tick. Healing delay also advances outside the current
    /// view's collision apron; views are not Unity scene unloads.
    #[inline(never)]
    pub fn tick_with(
        &mut self,
        spec: Spec,
        scene: usize,
        hero_x: i32,
        coverage: [i32; 4],
        count: usize,
        edge: impl Fn(usize) -> [i32; 4],
    ) -> u16 {
        if scene != spec.scene {
            return 0;
        }
        if self.opened {
            self.opened_age = self.opened_age.saturating_add(1);
        }
        if self.flash != 0 {
            self.flash = if self.flash >= FLASH_IN + FLASH_OUT { 0 } else { self.flash + 1 };
        }
        let mut healed = 0;
        for slot in &mut self.bugs {
            let Some(bug) = slot.as_mut() else {
                continue;
            };
            checkpoint();
            if bug.phase == Phase::Healing {
                bug.timer = bug.timer.saturating_sub(1);
                if bug.timer == 0 {
                    *slot = None;
                    healed += 1;
                }
                continue;
            }
            bug.age = bug.age.saturating_add(1);
            // Covered-room edges only; no invented collision in unloaded views.
            if bug.body.x < coverage[0]
                || bug.body.x > coverage[2]
                || bug.body.y < coverage[1]
                || bug.body.y > coverage[3]
            {
                continue;
            }
            bug.step(spec, hero_x, count, &edge, &mut self.rng);
        }
        self.granted = self.granted.saturating_add(u32::from(healed));
        if healed != 0 {
            self.flash = 1;
        }
        self.publish();
        healed
    }
    /// Original Heal registers an unload callback. Pending grants happen once
    /// on an actual scene exit; unstruck live bugs do not grant health.
    pub fn leave_scene(&mut self) -> u16 {
        let pending = self
            .bugs
            .iter()
            .flatten()
            .filter(|b| b.phase == Phase::Healing)
            .count() as u16;
        self.bugs = [None; 2];
        self.opened_age = 15;
        self.flash = 0;
        self.granted = self.granted.saturating_add(u32::from(pending));
        self.publish();
        pending
    }
}
impl Bug {
    pub fn bounds(&self, spec: Spec) -> [i32; 4] {
        [
            self.body.x + mul(spec.body[0], self.scale),
            self.body.y + mul(spec.body[1], self.scale),
            self.body.x + mul(spec.body[2], self.scale),
            self.body.y + mul(spec.body[3], self.scale),
        ]
    }
    fn step(
        &mut self,
        spec: Spec,
        hero_x: i32,
        count: usize,
        edge: &impl Fn(usize) -> [i32; 4],
        rng: &mut u32,
    ) {
        self.animation_age = self.animation_age.wrapping_add(1);
        if self.phase == Phase::Land || self.phase == Phase::Bounce {
            self.timer = self.timer.saturating_sub(1);
            if self.timer == 0 {
                self.phase = Phase::Run;
                self.animation_age = 0;
                self.timer = 1;
            }
        }
        if self.phase == Phase::Run {
            // Run.MoveNext enters at IL 104, facing and accelerating immediately.
            // A crossing yields at 404 with the old facing, then branches back
            // to 104 to read the hero's current side, even if they crossed back.
            let dir = if hero_x >= self.body.x { 1 } else { -1 };
            if self.timer == 0 && dir != self.direction {
                self.timer = 1;
            } else {
                self.timer = 0;
                self.direction = dir;
                self.vx =
                    (self.vx - dir * spec.acceleration).clamp(-self.max_speed, self.max_speed);
            }
        }
        let p = Params {
            speed: self.vx.abs(),
            gravity: spec.gravity,
            fall: i32::MAX,
            half_width: mul(spec.body[2], self.scale),
            bottom: mul(spec.body[1], self.scale),
            top: mul(spec.body[3], self.scale),
            ..Params::ZERO
        };
        self.bounce.sample(&self.body, self.vx);
        let old = self.body;
        self.body.step(p, self.vx.signum(), false, count, edge);
        if !old.grounded && self.body.grounded {
            if self.phase == Phase::Air {
                self.phase = Phase::Land;
                self.timer = spec.land_ticks;
                self.animation_age = 0;
            }
            // Land starts once. ObjectBounce responds independently on each
            // new contact. Only use a vertical normal on confirmed flat floor.
            let foot = self.body.y + p.bottom;
            if self.bounce.speed > ONE && (0..count).any(|i| {
                let [x0, y0, x1, y1] = edge(i);
                y0 == foot && y1 == foot && x0 != x1
                    && self.body.x + p.half_width > x0.min(x1) + 32
                    && self.body.x - p.half_width < x0.max(x1) - 32
            }) {
                let [vx, vy] = self.bounce.reflect(rng, false);
                // Run keeps its own X velocity between Updates and re-reads only Y.
                if self.phase != Phase::Run {
                    self.vx = vx;
                }
                self.body.vy = vy;
                self.body.grounded = vy <= 0;
            }
        } else if self.phase == Phase::Air && self.body.x != old.x + self.vx / 60 {
            // Player's X sweep clips only at vertical walls. A launched bug
            // has no Run ray yet, so ObjectBounce owns this contact.
            if self.bounce.speed > ONE {
                [self.vx, self.body.vy] = self.bounce.reflect(rng, true);
            } else {
                self.vx = 0;
            }
        }
        // ScuttlerControl.Start caches the centre offset and half-width plus 0.1.
        // Update tests along velocity, even during a change of facing.
        if self.phase == Phase::Run {
            let x = self.body.x;
            let y = self.body.y + (p.bottom + p.top) / 2;
            let reach = p.half_width + 6554;
            let end = if self.vx < 0 { x - reach } else { x + reach };
            let ray = [x.min(end), y, x.max(end), y];
            if !(0..count).any(|i| {
                let e = edge(i);
                (e[0] != e[2] || e[1] != e[3]) && hk_sim::axis_ray_hits(ray, e)
            }) {
                return;
            }
            let angles = if self.vx > 0 {
                [110 * ONE, 130 * ONE]
            } else {
                [50 * ONE, 70 * ONE]
            };
            let angle = range(rng, angles);
            self.vx = mul(5 * ONE, sin(angle + 90 * ONE));
            self.body.vy = mul(5 * ONE, sin(angle));
            self.body.grounded = false;
            self.phase = Phase::Bounce;
            self.timer = spec.bounce_ticks;
        }
    }
}
fn mul(a: i32, b: i32) -> i32 {
    psx_math::int32::mul_shr_i32(a, b, 16)
}
fn range(rng: &mut u32, span: [i32; 2]) -> i32 {
    assert!(span[1] >= span[0]);
    *rng = NrLcg::step(*rng);
    span[0] + psx_math::WideU::mul(*rng, (span[1] - span[0]) as u32).high() as i32
}
#[cfg(not(test))]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../data/lifeblood.rs"));

#[derive(Clone, Copy)]
pub struct Clip {
    pub start: usize,
    pub count: usize,
    pub fps: u32,
    pub wrap: u8,
}
#[derive(Clone, Copy)]
pub struct Art {
    pub u: u8,
    pub v: u8,
    pub w: u8,
    pub h: u8,
    pub clut: u16,
    pub tpage: u16,
    pub bounds: [i32; 4],
}
pub struct Frame {
    pub parts: &'static [Art],
}
pub struct Upload {
    pub x: u16,
    pub y: u16,
    pub w: u16,
    pub h: u16,
    pub offset: usize,
}
pub struct Binding {
    pub off: &'static [u16],
    pub edges: &'static [u16],
}
impl Bug {
    pub fn frame(&self, clips: [Clip; 3]) -> usize {
        let index = match self.phase {
            Phase::Air => 0,
            Phase::Land => 1,
            _ => 2,
        };
        let c = clips[index];
        let frame = hk_sim::fixed::mul_div_floor(u32::from(self.animation_age), u32::from(c.fps), 60) as usize;
        c.start + match c.wrap {
            0 => frame % c.count,
            // Spawn's LoopSection starts at 1. Only the initial pose plays
            // once. The cooker verifies this is the sole four-frame section.
            1 if frame > 0 => 1 + (frame - 1) % 3,
            _ => frame.min(c.count - 1),
        }
    }
}
#[cfg(not(test))]
fn site(scene: usize) -> Option<&'static (Spec, [i32; 2])> {
    LIFE_SITES.iter().find(|(spec, _)| spec.scene == scene)
}
/// The cocoon's own position: where its bursts and impacts are raised.
#[cfg(not(test))]
pub fn origin(scene: usize) -> [i32; 2] {
    site(scene).expect("opened cocoon has a site").0.origin
}
#[cfg(not(test))]
impl World {
    // Forward from the loaded-only wrapper directly to the module's
    // strike_with entry, even when the caller is compiled for size.
    #[inline(always)]
    pub fn strike(&mut self, scene: usize, polygon: &[[i32; 2]]) -> Strike {
        let Some((spec, _)) = site(scene) else { return Strike::default() };
        self.strike_with(*spec, scene, polygon)
    }
    pub fn tick(
        &mut self,
        scene: usize,
        hero_x: i32,
        coverage: [i32; 4],
        count: usize,
        edge: impl Fn(usize) -> [i32; 4],
    ) -> u16 {
        let Some((spec, _)) = site(scene) else { return 0 };
        self.tick_with(*spec, scene, hero_x, coverage, count, edge)
    }
}
#[cfg(not(test))]
mod presentation {
    use super::*;
    use crate::{render, world};
    use psx_gpu::{
        material::{BlendMode, TextureMaterial},
        ot::OrderingTable,
        prim::{QuadGouraudBlended, QuadTextured, Sprite},
    };
    use psx_vram::{upload_bytes, VramRect};
    #[no_mangle]
    pub static mut HK_LIFEBLOOD_DRAWN: u32 = 0;
    /// Upload the cocoon art from the boot art chunk the title stages.
    pub fn upload(boot: &[u8]) {
        let (at, len) = crate::boot_art::LIFE_ART;
        let data = &boot[at..at + len];
        assert!(data.len() <= 5120);
        for entry in LIFE_UPLOADS {
            assert!(hk_cache::residency::LIFE_RECTS
                .iter()
                .any(|&(x, y, w, h)| entry.x as usize >= x
                    && entry.y as usize >= y
                    && entry.x as usize + entry.w as usize <= x + w
                    && entry.y as usize + entry.h as usize <= y + h));
            let len = entry.w as usize * entry.h as usize * 2;
            upload_bytes(
                VramRect::new(entry.x, entry.y, entry.w, entry.h),
                &data[entry.offset..entry.offset + len],
            );
        }
    }
    /// The cocoon's bindings in a catalogue region, or nothing. `LIFE_BINDINGS`
    /// is sparse and sorted so the linked table grows with the cocoons rather
    /// than with every view the catalogue admits.
    fn region_binding(region: usize) -> Option<&'static Binding> {
        let key = u16::try_from(region).ok()?;
        let at = LIFE_BINDINGS.binary_search_by_key(&key, |&(r, _)| r).ok()?;
        Some(&LIFE_BINDINGS[at].1)
    }
    /// `region` is the Knight's view (the colliders he stands in), `view` the
    /// one being drawn (whose cooked cocoon draws the opened cocoon hides);
    /// they differ while the camera is outside the Knight's view's range.
    pub fn apply(life: &World, state: &mut world::State, region: usize, view: usize) {
        if let Some(b) = region_binding(view).filter(|_| life.opened()) {
            for &draw in b.off {
                render::set_visible(draw as usize, false);
            }
        }
        let bound = region_binding(region).filter(|_| life.opened());
        if let Some(b) = bound {
            state.set_lifeblood_edges(b.edges);
        } else {
            state.set_lifeblood_edges(&[]);
        }
    }
    fn material(art: Art) -> TextureMaterial {
        TextureMaterial::blended(art.clut, art.tpage, (128, 128, 128), BlendMode::Average)
    }
    fn draw_frame(
        index: usize,
        origin: [i32; 2],
        scale: [i32; 2],
        pose: u8,
        camera: (i32, i32),
    ) -> u32 {
        let mut drawn = 0;
        let binding;
        let parts = if pose > 1 {
            use crate::ability_art as art;
            binding = art::splat_art(art::frame_index(art::SPLAT_FIRST + usize::from(pose) - 2, 0));
            core::slice::from_ref(&binding)
        } else { LIFE_FRAMES[index].parts };
        for &art in parts {
            let b = art.bounds;
            let world = [[b[0], b[3]], [b[2], b[3]], [b[0], b[1]], [b[2], b[1]]];
            let vertices = world.map(|[x, y]| {
                let x = origin[0] + mul(x, scale[0].abs()) * scale[0].signum();
                let y = origin[1] + mul(y, scale[1]);
                (
                    160 + hk_sim::fixed::project(x, camera.0, crate::KNIGHT_SCALE as i32, 28),
                    120 - hk_sim::fixed::project(y, camera.1, crate::KNIGHT_SCALE as i32, 28),
                )
            });
            if vertices.iter().all(|p| p.0 < 0)
                || vertices.iter().all(|p| p.0 >= 320)
                || vertices.iter().all(|p| p.1 < 0)
                || vertices.iter().all(|p| p.1 >= 240)
            {
                continue;
            }
            let right = (u16::from(art.u) + u16::from(art.w) - 1) as u8;
            let bottom = (u16::from(art.v) + u16::from(art.h) - 1) as u8;
            let template = QuadTextured::with_material(
                [(0, 0); 4],
                [
                    (art.u, art.v),
                    (right, art.v),
                    (art.u, bottom),
                    (right, bottom),
                ],
                material(art),
            );
            let xy = vertices.map(|(x, y)| (x as i16, y as i16));
            if pose > 1 {
                // The first pose is baked cyan. Later poses share the white body palette.
                render::resident_quad_tinted(&template, xy, (0,128,128));
            } else {
                render::resident_quad(&template, xy);
            }
            drawn += 1;
        }
        drawn
    }
    #[inline(never)]
    pub fn draw(life: &World, region: usize, camera: (i32, i32), poses: [u8; 3]) -> u32 {
        let mut drawn = 0;
        if let Some((spec, splat)) = site(world::scene_of(region)) {
            drawn += if !life.opened() {
                draw_frame(INTACT, spec.origin, [ONE; 2], 0, camera)
            } else if life.splat_visible() {
                draw_frame(SPLAT, *splat, [ONE; 2], poses[0], camera)
            } else {
                0
            };
            for (i, slot) in life.bugs.iter().enumerate() {
                let Some(bug) = slot else { continue };
                let x = bug.scale * bug.direction;
                if bug.phase == Phase::Healing {
                    if poses[i+1] != 0 {
                        // sharedassets6:580 is at (+0.0332, -0.1992), scale one.
                        // Undo the cocoon's authored 2x3 scale for this child.
                        let at = [bug.body.x + mul(2176, x), bug.body.y + mul(-13055, bug.scale)];
                        drawn += draw_frame(SPLAT, at, [x/2, bug.scale/3], poses[i+1], camera);
                    }
                } else {
                    let scale = bug.scale * 2 / 3;
                    drawn += draw_frame(bug.frame(LIFE_CLIPS), [bug.body.x, bug.body.y],
                                        [scale * bug.direction, scale], 0, camera);
                }
            }
        }
        assert!(drawn <= 16);
        unsafe {
            HK_LIFEBLOOD_DRAWN = drawn;
        }
        drawn
    }
    // A HUD cell emits one packet per frame. Keep its address stable for DMA.
    // The current health count selects which transition the timestamp describes.
    union MaskPacket {
        settled: Sprite,
        moving: QuadTextured,
    }
    static mut MASKS: [MaskPacket; 22] = [const { MaskPacket {
        moving: QuadTextured::new([(0, 0); 4], [(0, 0); 4], 0, 0, (128, 128, 128)),
    } }; 22];
    static mut CHANGED: [u32; 22] = [0; 22];
    /// How many blue masks the last frame showed.
    static mut SEEN: u16 = 0;
    /// `Blue Appear`: nine frames at 20 fps. `Blue Break`: five frames at 20 fps.
    const APPEAR_VBLANKS: u32 = 27;
    const BREAK_VBLANKS: u32 = 15;
    /// The mask's size while it appears (Q16): grows from a third past its size and settles.
    fn appear_scale(age: u32) -> i32 {
        if age >= APPEAR_VBLANKS {
            return ONE;
        }
        // 0..19 vblanks: 0.3 to 1.2, then 1.2 back to 1.0.
        let rise = 19;
        if age < rise {
            ONE * 3 / 10 + (ONE * 9 / 10) * age as i32 / rise as i32
        } else {
            ONE * 12 / 10 - (ONE * 2 / 10) * (age - rise) as i32 / (APPEAR_VBLANKS - rise) as i32
        }
    }
    /// `art` centred in the 16 px mask cell at (x, y), `scale` (Q16) times its size.
    fn mask_quad(art: Art, x: i16, y: i16, scale: i32, tint: u8) -> QuadTextured {
        let (w, h) = (
            ((i32::from(art.w) * scale) >> 16) as i16,
            ((i32::from(art.h) * scale) >> 16) as i16,
        );
        let (cx, cy) = (x + art.w as i16 / 2, y + art.h as i16 / 2);
        let (x0, y0, x1, y1) = (cx - w / 2, cy - h / 2, cx - w / 2 + w, cy - h / 2 + h);
        let right = (u16::from(art.u) + u16::from(art.w) - 1) as u8;
        let bottom = (u16::from(art.v) + u16::from(art.h) - 1) as u8;
        QuadTextured::with_material(
            [(x0, y0), (x1, y0), (x0, y1), (x1, y1)],
            [(art.u, art.v), (right, art.v), (art.u, bottom), (right, bottom)],
            TextureMaterial::blended(art.clut, art.tpage, (tint, tint, tint), BlendMode::Average),
        )
    }
    /// Twenty testing masks plus the authored two-bug cocoon fit this pool. Uses the original
    /// Blue Idle image, not a blue tint of a white mask. A new mask grows in as `Blue Appear` does
    /// and a lost one swells and goes dark as `Blue Break` does (the source's frames are not
    /// kept: the bank has no room, so the first Blue Idle pose is scaled).
    /// The heal's screen flash for this frame, over the world and under the HUD. The source is an Overlay blend of
    /// (0, 0.7, 1) at the eased alpha `a`: below mid grey, which is nearly all of these scenes, Overlay is the
    /// background times `2c`, so red goes toward 0, green up by 0.4 of itself and blue up by its whole value. The
    /// PS1 has no multiply, so the flash is that change at a reference background of 0.25: red less 64a, green plus
    /// 26a, blue plus 64a, one subtract and one add.
    static mut FLASH: QuadGouraudBlended = QuadGouraudBlended::new(
        [(0, 0), (320, 0), (0, 240), (320, 240)],
        [(0, 0, 0); 4],
        BlendMode::Add,
    );
    static mut FLASH_RED: QuadGouraudBlended = QuadGouraudBlended::new(
        [(0, 0), (320, 0), (0, 240), (320, 240)],
        [(0, 0, 0); 4],
        BlendMode::Subtract,
    );
    static mut FLASH_ON: u8 = 0;
    pub fn set_flash(level: u8) {
        unsafe { FLASH_ON = level };
    }
    /// Called by render::submit after the HUD's packets go in: insertion prepends, so this one runs before them.
    pub fn append_flash(ot: &mut OrderingTable<1>) {
        let level = unsafe { FLASH_ON };
        if level == 0 {
            return;
        }
        let at = |full: u32| (full * u32::from(level) / 255) as u8;
        let screen = [(0, 0), (320, 0), (0, 240), (320, 240)];
        unsafe {
            FLASH = QuadGouraudBlended::new(screen, [(0, at(26), at(64)); 4], BlendMode::Add);
            FLASH_RED = QuadGouraudBlended::new(screen, [(at(64), 0, 0); 4], BlendMode::Subtract);
            crate::display::ot_add(ot, 0, &mut *(&raw mut FLASH), QuadGouraudBlended::WORDS);
            crate::display::ot_add(ot, 0, &mut *(&raw mut FLASH_RED), QuadGouraudBlended::WORDS);
        }
    }
    pub fn append_hud(ot: &mut OrderingTable<1>, max_health: u16, blue_health: u16) {
        assert!(
            blue_health <= 22,
            "Lifeblood HUD exceeds admitted mask count"
        );
        let parts = LIFE_FRAMES[BLUE_HUD].parts;
        assert_eq!(parts.len(), 1);
        let art = parts[0];
        let now = psx_rt::interrupts::vblank_count();
        unsafe {
            let seen = SEEN;
            for i in seen.min(blue_health)..seen.max(blue_health) {
                CHANGED[i as usize] = now;
            }
            SEEN = blue_health;
            // SAFETY: every branch writes the complete union field before linking that
            // same field once. No packet is reused until the previous frame retires.
            for i in (0..22u16).rev() {
                let slot = i as usize;
                let (x, y) = crate::hud::mask_position(max_health + i);
                if i < blue_health {
                    let age = now.wrapping_sub(CHANGED[slot]);
                    if age >= APPEAR_VBLANKS {
                        MASKS[slot].settled = Sprite::with_material(
                            x,
                            y,
                            u16::from(art.w),
                            u16::from(art.h),
                            (art.u, art.v),
                            material(art),
                        );
                        crate::display::ot_add(ot, 0, &mut MASKS[slot].settled, Sprite::WORDS);
                    } else {
                        MASKS[slot].moving = mask_quad(art, x, y, appear_scale(age), 128);
                        crate::display::ot_add(ot, 0, &mut MASKS[slot].moving, QuadTextured::WORDS);
                    }
                } else if CHANGED[slot] != 0 {
                    let age = now.wrapping_sub(CHANGED[slot]);
                    if age >= BREAK_VBLANKS {
                        CHANGED[slot] = 0;
                        continue;
                    }
                    // 1.0 to 1.5 times its size while the light drains out of it.
                    let scale = ONE + ONE / 2 * age as i32 / BREAK_VBLANKS as i32;
                    let tint = (128 - 128 * age / BREAK_VBLANKS) as u8;
                    // A slot shows a growing mask or a breaking one, never both: one packet each.
                    MASKS[slot].moving = mask_quad(art, x, y, scale, tint);
                    crate::display::ot_add(ot, 0, &mut MASKS[slot].moving, QuadTextured::WORDS);
                }
            }
        }
    }
}
#[cfg(not(test))]
pub use presentation::{append_flash, append_hud, upload};

/// The cocoon's code is the `lifeblood` room module (host/code_modules.py): resident only in
/// scenes with a cooked HealthCocoon. Elsewhere there is no cocoon to show, strike or tick.
#[cfg(not(test))]
#[inline(always)]
fn here() -> bool {
    crate::modules::loaded(crate::modules::LIFEBLOOD)
}
/// `presentation::apply` where the cocoon's room is resident; anywhere else it only clears the
/// scripted edges the cocoon owns.
#[cfg(not(test))]
#[inline(always)]
pub fn apply(life: &World, state: &mut crate::world::State, region: usize, view: usize) {
    if here() {
        presentation::apply(life, state, region, view);
    } else {
        state.set_lifeblood_edges(&[]);
    }
}
/// `presentation::draw` where the cocoon's room is resident, else nothing drawn.
#[cfg(not(test))]
#[inline(always)]
pub fn draw(life: &World, region: usize, camera: (i32, i32), poses: [u8; 3]) -> u32 {
    if here() {
        presentation::draw(life, region, camera, poses)
    } else {
        0
    }
}
/// `World::tick` where the cocoon's room is resident, else no Scuttler heals.
#[cfg(not(test))]
#[inline(always)]
pub fn tick(
    life: &mut World,
    scene: usize,
    hero_x: i32,
    coverage: [i32; 4],
    count: usize,
    edge: impl Fn(usize) -> [i32; 4],
) -> u16 {
    if here() {
        life.tick(scene, hero_x, coverage, count, edge)
    } else {
        0
    }
}
/// `World::strike` where the cocoon's room is resident, else no strike.
#[cfg(not(test))]
#[inline(always)]
pub fn strike(life: &mut World, scene: usize, polygon: &[[i32; 2]]) -> Strike {
    if here() {
        life.strike(scene, polygon)
    } else {
        Strike::default()
    }
}

/// Return the strike, the ball centre if it opened the cocoon, and the number
/// of leading hits from the nail. Only those hits play its slash impact.
/// Keep both guarded strikes in frame::simulate, the resident caller of
/// World::strike_with recorded in host/module_edges.json.
#[cfg(not(test))]
#[inline(always)]
pub fn strike_lifeblood(
    life: &mut World,
    scene: usize,
    attacks: &hk_sim::HeroAttacks,
) -> (Strike, Option<[i32; 2]>, u16) {
    let mut out = match attacks.slash() {
        Some(hit) => strike(life, scene, hit.points()),
        None => Strike::default(),
    };
    let nail_hits = out.hit_bugs;
    let mut by_spell = None;
    for attack in attacks.of(hk_sim::hero_attack::Class::Spell) {
        // HealthCocoon checks trigger tags. Keep the in-route Hero Spell
        // opener. Active Scuttlers accept all DamageEnemies hits, including
        // the Generic attacks that also travel in this queue.
        if !life.opened() && attack.source != hk_sim::hero_attack::Source::Fireball {
            continue;
        }
        let shape = attack.outlined();
        let hit = strike(life, scene, shape.points());
        if hit.opened {
            out.opened = true;
            by_spell = Some(shape.centre());
        }
        for at in hit.hits() {
            out.add_hit(at);
        }
    }
    (out, by_spell, nail_hits)
}
