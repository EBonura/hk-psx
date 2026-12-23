//! Water drips (`WaterDrip`): a drop hangs, swells, falls and splashes.
//!
//! The source coroutine, per drip: `Idle` for Random.Range(idleTimeMin,
//! idleTimeMax) with its collider off; `Drip` played to its end; `Fall` with
//! gravity on at `fallVelocity` until the collider touches terrain; then
//! stopped, moved down by `impactTranslation`, `Impact` played to its end, put
//! back where it started, and round again. Where it lands is fixed by the room,
//! so the props cooker (host/hk-cook/src/props.rs) measures each drop's fall
//! at cook time and this only keeps the clock. The art is one sheet in the
//! scene actor bank, like the arena gates', drawn after the back scenery on
//! the gameplay plane the drips use.
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../data/drips.rs"));
use psx_fx::NrLcg;
use hk_format::Room;

/// Drip sprites drawn, and drips left out for want of an animation slot (must
/// stay zero: a drop that vanishes for a frame is pop-in).
#[no_mangle]
pub static mut HK_DRIP_DRAWS: u32 = 0;
#[no_mangle]
pub static mut HK_DRIP_ART_DROPPED: u32 = 0;

const IDLE: u8 = 0;
const DRIP: u8 = 1;
const FALL: u8 = 2;
const IMPACT: u8 = 3;
/// The most drips one scene places (host/hk-cook/src/props.rs refuses more).
const MAX: usize = 16;
const _: () = assert!(MAX.is_power_of_two(), "prepare_here masks the draw index with MAX - 1");

#[derive(Clone, Copy)]
struct State {
    phase: u8,
    age: u16,
    wait: u16,
}

struct Scene {
    scene: usize,
    first: usize,
    count: usize,
    rng: u32,
    drips: [State; MAX],
}

static mut NOW: Scene = Scene {
    scene: usize::MAX,
    first: 0,
    count: 0,
    rng: 0,
    drips: [State {
        phase: IDLE,
        age: 0,
        wait: 0,
    }; MAX],
};

/// Random.Range(idleTimeMin, idleTimeMax) in ticks, from one LCG per scene so a
/// replayed route drips the same.
fn idle(rng: &mut u32) -> u16 {
    *rng = NrLcg::step(*rng);
    IDLE_MIN + ((*rng >> 16) * (IDLE_MAX - IDLE_MIN) as u32 >> 16) as u16
}

/// Ticks a play-once clip takes at its rate.
const fn clip_ticks(clip: usize) -> u16 {
    ((CLIP_FRAMES[clip].len() as u32 * 60).div_ceil(CLIP_FPS[clip] as u32)) as u16
}
/// `Drip`'s and `Impact`'s lengths, folded at compile time: the module carries no call for them.
const DRIP_TICKS: u16 = clip_ticks(DRIP as usize);
const IMPACT_TICKS: u16 = clip_ticks(IMPACT as usize);

/// The drips' code is the `drip` room module (host/code_modules.py), carried by
/// the scenes that place a drip. Elsewhere there is nothing to tick or draw. The
/// clock (`NOW`) is resident and restarts on a new scene, as the source's does.
#[inline(always)]
pub(crate) fn here() -> bool {
    crate::modules::loaded(crate::modules::DRIP)
}

/// One simulation tick of the current scene's drips; a new scene starts every
/// drop idle, as a scene load restarts each coroutine.
#[inline(always)]
pub fn tick(scene: usize) {
    if here() {
        tick_here(scene)
    } else {
        // A scene without drips: the next one with them starts every drop over.
        unsafe { (*(&raw mut NOW)).scene = usize::MAX }
    }
}

#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
fn tick_here(scene: usize) {
    let now = unsafe { &mut *(&raw mut NOW) };
    let mut ticks = 1;
    if now.scene != scene {
        let first = DRIPS.partition_point(|d| (d.0 as usize) < scene);
        let count = DRIPS[first..]
            .iter()
            .take_while(|d| d.0 as usize == scene)
            .count()
            .min(MAX);
        *now = Scene {
            scene,
            first,
            count,
            rng: 0x44_52_49_50 ^ scene as u32,
            // Each drop starts one tick before the end of `Impact`, and the room runs one tick more: that
            // tick returns every drop to `Idle` with its first wait drawn, in row order and silently, and
            // leaves it as a drop that entered `Idle` on arrival. One draw of the wait in the module.
            drips: [State {
                phase: IMPACT,
                age: IMPACT_TICKS - 1,
                wait: 0,
            }; MAX],
        };
        ticks += 1;
    }
    for _ in 0..ticks {
        step(now);
    }
}

/// One tick of every drop of `now`. The extra tick on entry only returns drops to `Idle`, so it plays no sound.
#[inline(always)]
fn step(now: &mut Scene) {
    // The scene's rows, bounds-checked once.
    let rows = &DRIPS[now.first..now.first + now.count];
    for (i, &(_, x, y, fall, _)) in rows.iter().enumerate() {
        let d = &mut now.drips[i & (MAX - 1)];
        d.age = d.age.saturating_add(1);
        // Indexed rather than matched: a module holds no jump table.
        let end = [d.wait, DRIP_TICKS, fall, IMPACT_TICKS][usize::from(d.phase & 3)];
        if d.age >= end && end != u16::MAX {
            d.phase = (d.phase + 1) % 4;
            d.age = 0;
            if d.phase == IDLE {
                d.wait = idle(&mut now.rng);
            }
            if d.phase == IMPACT {
                // `impactAudioClipTable.PlayOneShot` on the drip's own AudioSource, where it landed.
                crate::scene_sfx::drip([i32::from(x) << 10, (i32::from(y) << 10) - fall_drop(i32::from(fall))]);
            }
        }
    }
}

/// Where each visible drop is and which sprite it shows this frame.
pub struct Draws {
    count: usize,
    texture: usize,
    at: [[i32; 2]; MAX],
    sprite: [u8; MAX],
    x_scale: [i16; MAX],
}

impl Draws {
    const NONE: Self = Self {
        count: 0,
        texture: 0,
        at: [[0; 2]; MAX],
        sprite: [0; MAX],
        // Read only below `count`: zero, so the whole value is one fill.
        x_scale: [0; MAX],
    };
}

/// Pick the drops on screen and bind the sheet's slot.
#[inline(always)]
pub fn prepare(
    room: &Room,
    region: usize,
    scene: usize,
    camera: (i32, i32),
    needed: &mut [u16],
    len: &mut usize,
) -> Draws {
    if here() {
        prepare_here(room, region, scene, camera, needed, len)
    } else {
        Draws::NONE
    }
}

#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
fn prepare_here(
    room: &Room,
    region: usize,
    scene: usize,
    camera: (i32, i32),
    needed: &mut [u16],
    len: &mut usize,
) -> Draws {
    let mut draws = Draws::NONE;
    let now = unsafe { &*(&raw const NOW) };
    if now.scene != scene || now.count == 0 {
        return draws;
    }
    let Some(sheet) = sheet_frame(scene, region) else {
        return draws;
    };
    for (d, row) in now.drips[..now.count].iter().zip(&DRIPS[now.first..]) {
        let (_, x, y, fall, x_scale) = *row;
        let (x, y) = ((x as i32) << 10, (y as i32) << 10);
        // The phase is the clip; only the last two have fallen (no match: a
        // module holds no jump table). y(t) = vt - g t^2 / 2 from the source's
        // fallVelocity and gravity.
        let clip = usize::from(d.phase & 3);
        let dy = if clip < FALL as usize {
            0
        } else if clip == FALL as usize {
            fall_drop(d.age as i32)
        } else {
            fall_drop(fall as i32) + IMPACT_DROP
        };
        let y = y - dy;
        if (x - camera.0).abs() > 12 * 65536 || (y - camera.1).abs() > 10 * 65536 {
            continue;
        }
        let frames = CLIP_FRAMES[clip];
        let step = ((d.age as u32 * CLIP_FPS[clip] as u32 / 60) as usize).min(frames.len() - 1);
        // At most one draw per drop, and a scene holds at most MAX drops.
        let k = draws.count & (MAX - 1);
        draws.at[k] = [x, y];
        draws.sprite[k] = frames[step];
        draws.x_scale[k] = x_scale;
        draws.count += 1;
    }
    if draws.count == 0 {
        return draws;
    }
    let key = room.frame_grid(sheet).0;
    draws.texture = key;
    let key = key as u16;
    if !hk_sim::ascii::has(&needed[..*len], key) {
        if *len >= needed.len() {
            unsafe { HK_DRIP_ART_DROPPED = HK_DRIP_ART_DROPPED.wrapping_add(draws.count as u32) }
            draws.count = 0;
            return draws;
        }
        needed[*len] = key;
        *len += 1;
    }
    draws
}

/// The view's drip sheet frame: its scene's usual one unless the view is listed.
fn sheet_frame(scene: usize, region: usize) -> Option<usize> {
    if let Ok(i) = VIEW_ART.binary_search_by_key(&(region as u16), |&(slot, _)| slot) {
        return Some(VIEW_ART[i].1 as usize);
    }
    SCENE_ART
        .binary_search_by_key(&(scene as u8), |&(s, _)| s)
        .ok()
        .map(|i| SCENE_ART[i].1 as usize)
}

/// Distance fallen `ticks` after the drop lets go, Q16 units.
fn fall_drop(ticks: i32) -> i32 {
    // FALL_SPEED and GRAVITY are Q16 units/s and units/s^2.
    let t = ticks.min(600);
    // Each term wraps to 32 bits where the sum would, so adding them wrapped is the same.
    hk_sim::fixed::mul_div_i32(FALL_SPEED, t, 60)
        .wrapping_add(hk_sim::fixed::mul_div_i32(GRAVITY, t * t, 7200))
}

impl Draws {
    /// Nothing to draw without the module: `prepare` found no drops then.
    #[inline(always)]
    pub fn draw(&self, camera: (i32, i32)) -> u32 {
        if self.count != 0 && here() {
            self.draw_here(camera)
        } else {
            0
        }
    }

    #[inline(never)]
    #[cfg_attr(not(test), optimize(size))]
    fn draw_here(&self, camera: (i32, i32)) -> u32 {
        let n = self.count;
        for ((&p, &s), &x_scale) in self.at[..n].iter().zip(&self.sprite[..n]).zip(&self.x_scale[..n]) {
            let s = s as usize;
            let b = SPRITE_BOX[s];
            let r = SPRITE_RECT[s];
            // The parent's x scale (Crossroads_46, mirrored in 46b) on the box.
            let sx = |v: i32| psx_math::int32::mul_shr_i32(v, x_scale as i32, 12);
            let coords = [
                (sx(b[0]), b[3]),
                (sx(b[2]), b[3]),
                (sx(b[0]), b[1]),
                (sx(b[2]), b[1]),
            ];
            let mut v = [(0i16, 0i16); 4];
            for (k, (x, y)) in coords.iter().enumerate() {
                v[k] = (
                    (160 + ((((p[0] + x - camera.0) >> 8) * crate::KNIGHT_SCALE) >> 20)) as i16,
                    (120 - ((((p[1] + y - camera.1) >> 8) * crate::KNIGHT_SCALE) >> 20)) as i16,
                );
            }
            crate::render::texture_sub(self.texture, v, (128, 128, 128), r);
        }
        unsafe { HK_DRIP_DRAWS = HK_DRIP_DRAWS.wrapping_add(self.count as u32) }
        self.count as u32
    }
}
