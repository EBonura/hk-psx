//! Source Breakable particle families sharing the fixed particle pool.
//! Fixed-step motion, sampled curves and radius/edge contacts approximate Unity.
use psx_fx::NrLcg;
use super::{dot3, length3, mulq, range, Particle, Pool};
use hk_sim::ONE;
use psx_math::{Wide, WideU};
#[derive(Clone, Copy)]
pub struct Sample {
    pub size: [i32; 2],
    pub alpha: [u8; 2],
    pub spin: [i32; 2],
}
/// 33 sizes (Q16) as steps over their least, `<< shift` where they span more than 16 bits: a table then loses at most one
/// part in 65536, and takes 72 bytes where whole words take 132.
pub struct Sizes {
    least: i32,
    shift: u16,
    steps: [u16; 33],
}
impl Sizes {
    pub const fn new(values: [i32; 33]) -> Self {
        let (mut least, mut most, mut i) = (values[0], values[0], 0);
        while i < 33 {
            if values[i] < least {
                least = values[i];
            }
            if values[i] > most {
                most = values[i];
            }
            i += 1;
        }
        let mut shift = 0;
        while (most - least) >> shift > u16::MAX as i32 {
            shift += 1;
        }
        let mut steps = [0; 33];
        i = 0;
        while i < 33 {
            let step = (values[i] - least) >> shift;
            assert!(values[i] - least - (step << shift) <= 1);
            steps[i] = step as u16;
            i += 1;
        }
        Self { least, shift, steps }
    }
    #[inline(always)]
    fn at(&self, phase: usize) -> i32 {
        self.least + (i32::from(self.steps[phase]) << self.shift)
    }
}
/// A style's size, opacity and spin over its life: the low and high end of each, 33 values apiece. Few
/// distinct tables of each kind serve all the styles, so the cooked data stores each once (`CURVES`) and
/// a style names its curve.
#[derive(Clone, Copy)]
pub struct Curve {
    pub size: [&'static Sizes; 2],
    pub alpha: [&'static [u8; 33]; 2],
    /// One value where the spin never changes, as most do not.
    pub spin: [&'static [i32]; 2],
}
impl Curve {
    /// The sample at `phase` (0..=32).
    #[inline(always)]
    fn at(&self, phase: usize) -> Sample {
        let spin = |table: &[i32]| table[phase.min(table.len() - 1)];
        Sample {
            size: self.size.map(|table| table.at(phase)),
            alpha: [self.alpha[0][phase], self.alpha[1][phase]],
            spin: [spin(self.spin[0]), spin(self.spin[1])],
        }
    }
}
/// The same initial velocity, spin and contact response recur across many
/// styles. One exact record per distinct set in the current room.
#[derive(Clone, Copy, PartialEq)]
struct Motion {
    velocity: [[i32; 2]; 3],
    spin_speed: [i32; 2],
    spin_range: [i32; 2],
    bounce: i32,
    collision_dampen: i32,
    life_loss: i32,
    kill_speed: i32,
    radius_scale: i32,
}
const REST: Motion = Motion {
    velocity: [[0; 2]; 3],
    spin_speed: [0; 2],
    spin_range: [0; 2],
    bounce: 0,
    collision_dampen: 0,
    life_loss: 0,
    kill_speed: 0,
    radius_scale: 0,
};
#[derive(Clone, Copy)]
enum MotionKey {
    Slot(u8),
    // An isolated unit-test style can exist without a resident scene.
    #[cfg(test)]
    Fixture(Motion),
}

#[derive(Clone, Copy)]
pub struct Style {
    /// The two ends of the source start colour. Equal ends are one authored
    /// colour; differing ends are Unity's random-between-two, picked per particle.
    pub life: [u16; 2],
    pub speed: [i32; 2],
    pub size: [i32; 2],
    pub rotation: [i32; 2],
    pub colors: [[u8; 3]; 2],
    /// Each end's opacity as a fraction of the one baked into `samples`, so a
    /// single authored colour is [255,255] and costs the draw nothing.
    pub start_alpha: [u8; 2],
    pub count: u16,
    /// HKFX byte 43. Keep the four effect options packed together. The high
    /// nibble is the maximum reduction from the authored burst count.
    flags: u8,
    pub rate: i32,
    pub shape: u8,
    pub radius: i32,
    pub arc: i32,
    pub shape_scale: [i32; 3],
    pub force: [[i32; 2]; 3],
    motion: MotionKey,
    pub limit: i32,
    pub dampen: i32,
    pub collision: bool,
    /// Bits 0..7: ticks a particle that lands lives on as a splash (0 for none); 8..11 the style's
    /// frame it shows then; 12..14 its size in quarters; 15 set for a burst that flies on
    /// outside the region's collision coverage instead of pausing there.
    /// WHITE_RAMP reserves index one with zero ticks for the two-key tint.
    pub splash: u16,
    /// Q16 world units a quad grows on each side along its velocity, per unit of speed (0: a
    /// square quad turned by the particle's own angle).
    pub stretch: i32,
    pub samples: &'static Curve,
    pub frames: &'static [[u8; 3]],
}
const ADDITIVE: u8 = 1; // Full additive light instead of quarter gain.
const LANDED: u8 = 1; // Particle flag, independent of which animation cell plays.
pub(super) const FRONT: u8 = 2; // Pass after the Knight and his slash.
const ANIMATED: u8 = 4; // Clip follows age instead of a random frame.
const BOTTOM_ONLY: u8 = 8; // GlobControl lands only on contact from below.
// A splash index without a lifetime is never a landing animation.
// Here the two color endpoints vary with age, with white as the upper ramp.
const WHITE_RAMP: u16 = 0x0100;
const ACID_RAMP: u16 = 0x0200;
// Keep the resident style budget unchanged.
#[cfg(target_pointer_width = "32")]
const _: () = assert!(core::mem::size_of::<Style>() <= 176);
impl Style {
    #[inline(always)]
    fn motion(&self) -> &Motion {
        match &self.motion {
            // As with the frame table, only the admitted scene owns the
            // table. No style may be retained across a load_scene call.
            MotionKey::Slot(i) => unsafe { &(*(&raw const RESIDENT)).motions[*i as usize] },
            #[cfg(test)]
            MotionKey::Fixture(motion) => motion,
        }
    }

    #[inline(always)]
    fn draw_cell(&self, cell: u8, age: u16, life: super::NonZeroU16) -> usize {
        if self.flags & ANIMATED != 0 {
            // The 33 samples describe fades, not sprite boundaries. Quantizing
            // through them holds the first cel too long and clips the last.
            let count = self.frames.len();
            return (usize::from(age) * count / usize::from(life.get())).min(count - 1);
        }
        self.pose_cell(cell, age)
    }

    #[inline(always)]
    fn pose_cell(&self, cell: u8, age: u16) -> usize {
        // Only GlobControl has these two Once clips. Physics keeps cell
        // zero until floor contact, which resets age and selects cell 7.
        if self.flags & BOTTOM_ONLY != 0 && self.frames.len() == 15 {
            if cell == 0 {
                usize::from(age.min(18) / 3)
            } else {
                7 + usize::from(age.min(35) / 5)
            }
        } else {
            cell as usize
        }
    }
    /// A particle of this style turns into a splash where it lands.
    #[inline(always)]
    fn lands(&self) -> bool {
        self.splash & 0xff != 0
    }
    /// A particle of this style keeps flying, without contacts, outside the coverage.
    #[inline(always)]
    fn flies_free(&self) -> bool {
        self.splash & 0x8000 != 0
    }
}
/// Launch parameters shared by a scene's emitters. Keep the low, usually
/// unique half of each RNG seed with the emitter and the complete remaining
/// bits here. The signed offset doubles as a tick period on ambient owners.
#[path = "launch_key.rs"]
mod launch_key;
use launch_key::{Launch, CAPACITY as FX_MAX_LAUNCHES};
const ZERO_LAUNCH: Launch = Launch::new(0, 0);

#[derive(Clone, Copy)]
enum LaunchKey {
    Slot(u8),
    #[cfg(test)]
    Fixture(Launch),
}
#[derive(Clone, Copy)]
pub struct Emitter {
    pub scene: u8,
    pub owner: u16,
    source_lo: u16,
    pub style: u8,
    launch: LaunchKey,
    pub origin: [i32; 3],
    /// Index of the emitter's basis in the resident scene's `bases` (`axes`): a scene's emitters
    /// share few bases (Tutorial_01: 144 emitters, 55 bases), so each is kept once.
    pub basis: u8,
}
#[cfg(not(test))]
const _: () = assert!(core::mem::size_of::<Emitter>() == 20);
/// A scene's platforms that shed dust under a landing own `PLATFORM | n` (host/hk-cook fx.rs `collect_platforms`).
pub const PLATFORM: u16 = 0xD080;
impl Emitter {
    /// The size (Q16) of the platform whose dust this is: its width and height in eighths, where others keep a seed.
    #[inline]
    pub fn platform(&self) -> Option<[i32; 2]> {
        (self.owner & 0xFFE0 == PLATFORM)
            .then(|| [i32::from(self.source_lo >> 8) << 13, i32::from(self.source_lo & 0xFF) << 13])
    }
    #[inline]
    fn launch(&self) -> Launch {
        match self.launch {
            LaunchKey::Slot(i) => unsafe { (*(&raw const RESIDENT)).launches[usize::from(i)] },
            #[cfg(test)]
            LaunchKey::Fixture(x) => x,
        }
    }
    #[inline]
    pub fn angle_offset(&self) -> i32 {
        self.launch().angle_offset
    }
}
type Basis = [[i32; 3]; 3];
const _: () = assert!(FX_MAX_BASES <= u8::MAX as usize + 1, "an emitter's basis index is a u8");
const IDENTITY: Basis = [[ONE, 0, 0], [0, ONE, 0], [0, 0, ONE]];
/// The resident scene's basis `index`, as the cook gave it to each emitter that has it.
#[inline]
fn axes(index: u8) -> Basis {
    unsafe { (*(&raw const RESIDENT)).bases[index as usize] }
}
#[derive(Clone, Copy)]
pub struct Art {
    pub u: u8,
    pub v: u8,
    pub w: u8,
    pub h: u8,
    pub clut: u16,
    pub tpage: u16,
}
pub struct Upload {
    pub offset: usize,
    pub x: u16,
    pub y: u16,
    pub w: u16,
    pub h: u16,
}
/// One HLZC disc chunk per catalogue scene holding that scene's effect texels.
#[derive(Clone, Copy)]
pub struct EffectArtDesc {
    pub raw_len: usize,
    pub raw_fnv: u32,
    pub stored_len: usize,
    pub stored_fnv: u32,
}
#[cfg(not(test))]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../data/break_effects.rs"
));
#[cfg(test)]
pub static CURVES: &[Curve] = &[];
#[cfg(test)]
pub static PARTICLE_TRACKS: &[[[u32; 2]; 33]] = &[];
#[cfg(test)]
pub static EMITTER_TRACK_BASES: &[u16] = &[];
#[cfg(test)]
pub const FX_MAX_STYLES: usize = 40;
#[cfg(test)]
pub const FX_MAX_EMITTERS: usize = 128;
#[cfg(test)]
pub const FX_MAX_ART: usize = 96;
#[cfg(test)]
pub const FX_MAX_UPLOADS: usize = 64;
#[cfg(test)]
pub const FX_MAX_FRAMES: usize = 96;
#[cfg(test)]
pub const FX_MAX_BASES: usize = 8;
#[cfg(test)]
const FX_MAX_MOTIONS: usize = 24;
const _: () = assert!(FX_MAX_MOTIONS > 0 && FX_MAX_MOTIONS <= 256);
const _: () = assert!(FX_MAX_ART <= u8::MAX as usize + 1);

/// HKFX0001 has 16-bit indices. Check the full values before storing a
/// byte per binding so a malformed reference cannot wrap to valid art.
fn frame_indices(ids: [u16; 3], art: usize) -> Option<[u8; 3]> {
    if ids.iter().any(|&f| f as usize >= art) {
        return None;
    }
    Some(ids.map(|id| id as u8))
}

const _: () = assert!(FX_MAX_LAUNCHES > 0 && FX_MAX_LAUNCHES <= 256);

/// Fail admission rather than aliasing a new parameter set to a different one.
fn admit_unique<T: PartialEq>(table: &mut [T], used: &mut usize, item: T) -> Option<u8> {
    if let Some(id) = table[..*used].iter().position(|m| *m == item) {
        return Some(id as u8);
    }
    let slot = *used;
    *table.get_mut(slot)? = item;
    *used += 1;
    Some(slot as u8)
}

/// The admitted scene's effect tables, decoded from its HKFX0001 chunk at
/// scene admission (`load_scene`). Exactly one scene is resident, so these
/// bounded tables replace the per-scene linked statics; `Style::samples`
/// borrows the linked curve table and `Style::frames` this frame pool.
struct Resident {
    scene: usize,
    motions: [Motion; FX_MAX_MOTIONS],
    launches: [Launch; FX_MAX_LAUNCHES],
    styles: [Style; FX_MAX_STYLES],
    style_count: usize,
    emitters: [Emitter; FX_MAX_EMITTERS],
    emitter_count: usize,
    art: [Art; FX_MAX_ART],
    art_count: usize,
    frames: [[u8; 3]; FX_MAX_FRAMES],
    /// The distinct emitter bases, filled in first-seen order at admission; `Emitter::basis`
    /// indexes it. Every slot starts as the identity, so a hand-built emitter of index 0 has it.
    bases: [Basis; FX_MAX_BASES],
    basis_count: usize,
    /// Styles drawn as soft additive light rather than dithered coverage
    /// (`soft_styles`): the smoke and dust ones.
    soft: [bool; FX_MAX_STYLES],
    /// Each soft palette and its copy, every coloured entry semi-transparent,
    /// that soft draws use instead.
    soft_cluts: [(u16, u16); SOFT_CLUT_SLOTS.len()],
    soft_clut_count: usize,
    /// The style of the Knight's Focus dust emitters (`HERO_DUST_OWNER`), drawn brighter than the
    /// rest of the soft styles; `NO_STYLE` where the scene has none.
    hero_dust: u8,
}
/// Owner the cook gives the Knight's Focus dust emitters (host/hk-cook break_effects.rs `HERO_DUST_OWNER`).
pub const HERO_DUST_OWNER: u16 = 0xFFFF;
const NO_STYLE: u8 = u8::MAX;
/// A soft particle adds a quarter of its tinted texel (`B + F/4`), which suits a smoke that piles
/// up in dozens and left the Focus dust, faint puffs that overlap a few at a time, a trace beside
/// the original's. The dust's tint is scaled by this many halves (the GPU's texture modulation
/// reaches 2x, so the quarter is 2.5x as bright for the same palette). Measured on the ground
/// band beside the Knight while Focus runs, against a real run of the original on the same
/// view: mean light added 10.2 (original), 3.4 before, 10.4 at this gain (11.9 at a gain of 3).
const HERO_DUST_GAIN_HALVES: u32 = 5;
const EMPTY_STYLE: Style = Style {
    life: [0; 2],
    speed: [0; 2],
    size: [0; 2],
    rotation: [0; 2],
    colors: [[0; 3]; 2],
    start_alpha: [255; 2],
    count: 0,
    rate: 0,
    shape: 0,
    radius: 0,
    arc: 0,
    shape_scale: [0; 3],
    force: [[0; 2]; 3],
    motion: MotionKey::Slot(0),
    limit: 0,
    dampen: 0,
    collision: false,
    flags: 0,
    splash: 0,
    stretch: 0,
    samples: &Curve {
        size: [&Sizes::new([0; 33]); 2],
        alpha: [&[0; 33]; 2],
        spin: [&[0; 33]; 2],
    },
    frames: &[],
};
const EMPTY_EMITTER: Emitter = Emitter {
    scene: 0,
    owner: 0,
    source_lo: 0,
    style: 0,
    launch: LaunchKey::Slot(0),
    origin: [0; 3],
    basis: 0,
};
static mut RESIDENT: Resident = Resident {
    scene: usize::MAX,
    motions: [REST; FX_MAX_MOTIONS],
    launches: [ZERO_LAUNCH; FX_MAX_LAUNCHES],
    styles: [EMPTY_STYLE; FX_MAX_STYLES],
    style_count: 0,
    emitters: [EMPTY_EMITTER; FX_MAX_EMITTERS],
    emitter_count: 0,
    art: [Art {
        u: 0,
        v: 0,
        w: 0,
        h: 0,
        clut: 0,
        tpage: 0,
    }; FX_MAX_ART],
    art_count: 0,
    frames: [[0; 3]; FX_MAX_FRAMES],
    bases: [IDENTITY; FX_MAX_BASES],
    basis_count: 0,
    soft: [false; FX_MAX_STYLES],
    soft_cluts: [(0, 0); SOFT_CLUT_SLOTS.len()],
    soft_clut_count: 0,
    hero_dust: NO_STYLE,
};
/// Styles and emitters of a catalogue scene; only the resident scene has any.
pub fn scene_styles(scene: usize) -> &'static [Style] {
    let r = unsafe { &*(&raw const RESIDENT) };
    if r.scene == scene {
        &r.styles[..r.style_count]
    } else {
        &[]
    }
}
pub fn scene_emitters(scene: usize) -> &'static [Emitter] {
    let r = unsafe { &*(&raw const RESIDENT) };
    if r.scene == scene {
        &r.emitters[..r.emitter_count]
    } else {
        &[]
    }
}
fn scene_art(scene: usize) -> &'static [Art] {
    let r = unsafe { &*(&raw const RESIDENT) };
    if r.scene == scene {
        &r.art[..r.art_count]
    } else {
        &[]
    }
}
const STYLE_BYTES: usize = 172;
const EMITTER_BYTES: usize = 64;
const ART_BYTES: usize = 8;
const UPLOAD_BYTES: usize = 12;
const FRAME_BYTES: usize = 6;
fn i32_at(b: &[u8], at: usize) -> i32 {
    psx_math::le::get_i32(b, at).unwrap()
}
fn u32_at(b: &[u8], at: usize) -> u32 {
    psx_math::le::get_u32(b, at).unwrap()
}
fn u16_at(b: &[u8], at: usize) -> u16 {
    psx_math::le::get_u16(b, at).unwrap()
}
fn pair(b: &[u8], at: usize) -> [i32; 2] {
    [i32_at(b, at), i32_at(b, at + 4)]
}
/// The GPU CLUT word of a palette at VRAM `(x,y)`.
fn clut_word(x: u16, y: u16) -> u16 {
    (y << 6) | (x >> 4)
}
/// Particles drawn through the soft path, and soft palettes copied.
#[no_mangle]
pub static mut HK_SOFT_PARTICLES_DRAWN: u32 = 0;
#[no_mangle]
pub static mut HK_SOFT_PALETTES: u32 = 0;
/// VRAM rows for the semi-transparent palette copies: inside the first effect
/// rectangle (352,176,32,64) and outside every scene's uploads (the cooked
/// uploads stop at row 206 in that column). A scene whose own uploads reach
/// one leaves that slot unused.
const SOFT_CLUT_SLOTS: [(u16, u16); 4] = [(368, 239), (368, 238), (368, 237), (368, 236)];
/// Mark the soft styles and give each soft palette a copy slot.
///
/// A soft style authors less than full opacity: a curve sample below 255 or a
/// random start alpha. In the admitted scenes that is exactly the Break Dust
/// smoke (resources.assets:371); every rock, chip and shard style is opaque.
/// Its coverage art, three opacity classes dithered in 4 bpp and blended by
/// Average, piled up into a bright speckled block where the source draws
/// faint grey-blue puffs. A soft style is drawn instead from its densest art
/// through a copy of its palette with every coloured entry semi-transparent,
/// added a quarter at a time at its colour times its opacity (`B + a*F/4`):
/// on the dark backgrounds these effects play over that reads as the
/// source's translucent puffs, and dozens of overlapping ones stay short of
/// white. The effects share their
/// palettes across textures, so the copy is what keeps the rocks opaque. A
/// soft style whose palette gets no slot keeps the coverage path.
#[inline(never)]
#[cfg_attr(target_arch = "mips", optimize(size))]
fn soft_styles(r: &mut Resident, styles: usize, uploads: &[[u16; 4]]) {
    r.soft_clut_count = 0;
    let free = |&(x, y): &(u16, u16)| {
        !uploads
            .iter()
            .any(|u| x < u[0] + u[2] && u[0] < x + 16 && y >= u[1] && y < u[1] + u[3])
    };
    let mut slots = SOFT_CLUT_SLOTS.iter().copied().filter(free);
    for i in 0..styles {
        let s = &r.styles[i];
        let faint = s.start_alpha[0] < 255
            || s.flags & ADDITIVE != 0
            || s.samples
                .alpha
                .iter()
                .any(|ends| ends.iter().any(|&a| a < 255));
        let mut ok = faint && !s.frames.is_empty();
        for cell in s.frames.iter().filter(|_| faint) {
            let clut = r.art[cell[2] as usize].clut;
            if r.soft_cluts[..r.soft_clut_count]
                .iter()
                .any(|c| c.0 == clut)
            {
                continue;
            }
            match slots.next() {
                Some((x, y)) => {
                    r.soft_cluts[r.soft_clut_count] = (clut, clut_word(x, y));
                    r.soft_clut_count += 1;
                }
                None => ok = false,
            }
        }
        r.soft[i] = ok;
    }
}
/// The semi-transparent copy of a soft palette.
fn soft_clut(r: &Resident, clut: u16) -> Option<u16> {
    r.soft_cluts[..r.soft_clut_count]
        .iter()
        .find(|c| c.0 == clut)
        .map(|c| c.1)
}
/// Parse a scene's HKFX0001 chunk into the resident tables and upload its
/// texels to the fixed effect VRAM rects. Returns false on any bound or
/// format violation; nothing of the previous scene survives a failure.
#[cfg(not(test))]
#[inline(never)]
#[cfg_attr(target_arch = "mips", optimize(size))]
pub fn load_scene(scene: usize, data: &[u8]) -> bool {
    let r = unsafe { &mut *(&raw mut RESIDENT) };
    r.scene = usize::MAX;
    r.style_count = 0;
    r.emitter_count = 0;
    r.art_count = 0;
    if data.len() < 32 || &data[..8] != b"HKFX0001" {
        return false;
    }
    let counts: [usize; 6] = core::array::from_fn(|i| u32_at(data, 8 + i * 4) as usize);
    let [styles, emitters, art, uploads, frames, texel_base] = counts;
    if styles > FX_MAX_STYLES
        || emitters > FX_MAX_EMITTERS
        || art > FX_MAX_ART
        || uploads > FX_MAX_UPLOADS
        || frames > FX_MAX_FRAMES
    {
        return false;
    }
    let (s0, e0, a0, u0, f0) = (
        32,
        32 + styles * STYLE_BYTES,
        32 + styles * STYLE_BYTES + emitters * EMITTER_BYTES,
        32 + styles * STYLE_BYTES + emitters * EMITTER_BYTES + art * ART_BYTES,
        32 + styles * STYLE_BYTES
            + emitters * EMITTER_BYTES
            + art * ART_BYTES
            + uploads * UPLOAD_BYTES,
    );
    let tables_end = f0 + frames * FRAME_BYTES;
    if texel_base < tables_end || texel_base % 4 != 0 || texel_base > data.len() {
        return false;
    }
    for i in 0..frames {
        let at = f0 + i * FRAME_BYTES;
        let ids = [u16_at(data, at), u16_at(data, at + 2), u16_at(data, at + 4)];
        let Some(frame) = frame_indices(ids, art) else {
            return false;
        };
        r.frames[i] = frame;
    }
    let mut motion_count = 0;
    for i in 0..styles {
        let b = &data[s0 + i * STYLE_BYTES..s0 + (i + 1) * STYLE_BYTES];
        let curve = u16_at(b, 160) as usize;
        let first = u16_at(b, 162) as usize;
        let count = u16_at(b, 164) as usize;
        if u16_at(b, 34) < u16::from(b[43] >> 4)
            || curve >= CURVES.len()
            || first + count > frames
            || count == 0
        {
            return false;
        }
        let frame_pool: &'static [[u8; 3]] = unsafe {
            core::slice::from_raw_parts(
                (&raw const RESIDENT.frames).cast::<[u8; 3]>().add(first),
                count,
            )
        };
        let motion = Motion {
            velocity: [pair(b, 88), pair(b, 96), pair(b, 104)],
            spin_speed: pair(b, 120),
            spin_range: pair(b, 128),
            bounce: i32_at(b, 140),
            collision_dampen: i32_at(b, 144),
            life_loss: i32_at(b, 148),
            kill_speed: i32_at(b, 152),
            radius_scale: i32_at(b, 156),
        };
        let Some(slot) = admit_unique(&mut r.motions, &mut motion_count, motion) else {
            return false;
        };
        r.styles[i] = Style {
            life: [u16_at(b, 0), u16_at(b, 2)],
            speed: pair(b, 4),
            size: pair(b, 12),
            rotation: pair(b, 20),
            colors: [[b[28], b[29], b[30]], [b[31], b[32], b[33]]],
            start_alpha: [b[41], b[42]],
            count: u16_at(b, 34),
            flags: b[43],
            rate: i32_at(b, 36),
            shape: b[40],
            radius: i32_at(b, 44),
            arc: i32_at(b, 48),
            shape_scale: [i32_at(b, 52), i32_at(b, 56), i32_at(b, 60)],
            force: [pair(b, 64), pair(b, 72), pair(b, 80)],
            motion: MotionKey::Slot(slot),
            limit: i32_at(b, 112),
            dampen: i32_at(b, 116),
            collision: u32_at(b, 136) != 0,
            splash: u16_at(b, 166),
            stretch: i32_at(b, 168),
            samples: &CURVES[curve],
            frames: frame_pool,
        };
        if r.styles[i].lands() && ((r.styles[i].splash >> 8) & 15) as usize >= count {
            return false;
        }
        if r.styles[i].count == 0
            || r.styles[i].count as usize > super::CAPACITY
            || r.styles[i].rate <= 0
            || r.styles[i].life[0] == 0
        {
            return false;
        }
    }
    r.basis_count = 0;
    let mut launch_count = 0;
    for i in 0..emitters {
        let b = &data[e0 + i * EMITTER_BYTES..e0 + (i + 1) * EMITTER_BYTES];
        let basis: Basis = [
            [i32_at(b, 28), i32_at(b, 32), i32_at(b, 36)],
            [i32_at(b, 40), i32_at(b, 44), i32_at(b, 48)],
            [i32_at(b, 52), i32_at(b, 56), i32_at(b, 60)],
        ];
        let index = match r.bases[..r.basis_count].iter().position(|&known| known == basis) {
            Some(index) => index,
            // The cook sizes the table to the scene with the most (`FX_MAX_BASES`); more is a bad chunk.
            None if r.basis_count < FX_MAX_BASES => {
                r.bases[r.basis_count] = basis;
                r.basis_count += 1;
                r.basis_count - 1
            }
            None => return false,
        };
        let source = u32_at(b, 4);
        let launch = Launch::new(source, i32_at(b, 12));
        let Some(slot) = admit_unique(&mut r.launches, &mut launch_count, launch) else {
            return false;
        };
        r.emitters[i] = Emitter {
            scene: b[0],
            owner: u16_at(b, 2),
            source_lo: source as u16,
            style: b[8],
            launch: LaunchKey::Slot(slot),
            origin: [i32_at(b, 16), i32_at(b, 20), i32_at(b, 24)],
            basis: index as u8,
        };
        if r.emitters[i].style as usize >= styles || r.emitters[i].scene as usize != scene
            || (matches!(r.emitters[i].owner as usize, super::acid::VAPOUR | super::acid::VAPOUR_TAIL)
                && r.styles[r.emitters[i].style as usize].count as usize != super::acid::BATCH)
        {
            return false;
        }
    }
    for i in 0..art {
        let b = &data[a0 + i * ART_BYTES..a0 + (i + 1) * ART_BYTES];
        r.art[i] = Art {
            u: b[0],
            v: b[1],
            w: b[2],
            h: b[3],
            clut: u16_at(b, 4),
            tpage: u16_at(b, 6),
        };
    }
    let mut rects = [[0u16; 4]; FX_MAX_UPLOADS];
    for (i, rect) in rects[..uploads].iter_mut().enumerate() {
        let b = &data[u0 + i * UPLOAD_BYTES..u0 + (i + 1) * UPLOAD_BYTES];
        *rect = [u16_at(b, 4), u16_at(b, 6), u16_at(b, 8), u16_at(b, 10)];
    }
    soft_styles(r, styles, &rects[..uploads]);
    let mut copied = 0;
    for i in 0..uploads {
        // The tables above and the uploads are about 220,000 instructions: with no poll among them the load into
        // the Forgotten mound carried one over a VBlank (`HK_INPUT_MISSED_VBLANKS` 1).
        if i % 16 == 0 {
            checkpoint();
        }
        let b = &data[u0 + i * UPLOAD_BYTES..u0 + (i + 1) * UPLOAD_BYTES];
        let (offset, x, y, w, h) = (
            u32_at(b, 0) as usize,
            u16_at(b, 4),
            u16_at(b, 6),
            u16_at(b, 8),
            u16_at(b, 10),
        );
        let end = offset + w as usize * h as usize * 2;
        if offset < texel_base || end > data.len() {
            return false;
        }
        psx_vram::upload_bytes(psx_vram::VramRect::new(x, y, w, h), &data[offset..end]);
        // A soft palette also goes to its slot with every coloured entry's
        // semi-transparency bit set, so the whole sprite blends.
        if h != 1 {
            continue;
        }
        for k in 0..(w / 16) as usize {
            let Some(copy) = soft_clut(r, clut_word(x + 16 * k as u16, y)) else {
                continue;
            };
            let mut entries = [0u8; 32];
            entries.copy_from_slice(&data[offset + k * 32..offset + k * 32 + 32]);
            for e in entries.chunks_exact_mut(2) {
                let v = u16::from_le_bytes([e[0], e[1]]);
                if v != 0 {
                    e.copy_from_slice(&(v | 0x8000).to_le_bytes());
                }
            }
            psx_vram::upload_bytes(
                psx_vram::VramRect::new((copy & 63) << 4, copy >> 6, 16, 1),
                &entries,
            );
            copied += 1;
        }
    }
    // Every copy a soft style draws through must exist, or none is used.
    if copied < r.soft_clut_count {
        r.soft = [false; FX_MAX_STYLES];
        r.soft_clut_count = 0;
    }
    unsafe {
        HK_SOFT_PALETTES = r.soft_clut_count as u32;
    }
    r.hero_dust = r.emitters[..emitters]
        .iter()
        .find(|e| e.owner == HERO_DUST_OWNER)
        .map_or(NO_STYLE, |e| e.style);
    r.style_count = styles;
    r.emitter_count = emitters;
    r.art_count = art;
    r.scene = scene;
    true
}
#[inline]
fn checkpoint() {
    #[cfg(not(test))]
    crate::input::checkpoint();
}
/// `checkpoint` inside the pass, which runs on the scratchpad stack.
#[inline]
fn checkpoint_pass() {
    #[cfg(not(test))]
    crate::input::checkpoint_scratch();
}
/// Exact `pair[0]+(delta*seed)/255` without the software 64-bit division:
/// 65536 = 257*255+1, so for n = a*65536+b, n/255 = a*257+(a+b)/255.
fn lerp(pair: [i32; 2], seed: u8) -> i32 {
    if seed == 0 || pair[0] == pair[1] {
        return pair[0];
    }
    if seed == 255 {
        return pair[1];
    }
    // A difference under 2^23 keeps the product in 32 bits: one multiply and
    // one division by the constant instead of the 64-bit pair below.
    let d = pair[1].wrapping_sub(pair[0]);
    if (pair[1] >= pair[0]) == (d >= 0) && (d as u32).wrapping_add(1 << 23) < 1 << 24 {
        let n = d * seed as i32;
        let q = (n.unsigned_abs() / 255) as i32;
        return pair[0] + if n < 0 { -q } else { q };
    }
    let n = Wide::of(pair[1]).sub_w(Wide::of(pair[0])).times(seed as i32);
    let magnitude = n.abs();
    let m = WideU::from_parts(magnitude.high() as u32, magnitude.low_u32());
    let a = m.shr_u32(16);
    let b = m.low() & 0xffff;
    let q = WideU::mul(a, 257).add(WideU::of((a + b) / 255)).low();
    pair[0] + (if n.is_negative() { q.wrapping_neg() } else { q }) as i32
}
/// Clamping before division preserves the source fraction exactly. The authored
/// 3..12 speed interval needs at most150405120 in the numerator, so only future
/// wider ranges use the software64-bit division. Fast particles need no divide.
fn speed_fraction(speed: i32, range: [i32; 2]) -> u8 {
    if speed <= range[0] {
        return 0;
    }
    if speed >= range[1] {
        return 255;
    }
    let delta = speed.wrapping_sub(range[0]) as u32;
    let span = range[1].wrapping_sub(range[0]) as u32;
    // delta < span here, so the quotient is below 256.
    psx_math::int32::mul_div_u32(delta, 255, span) as u8
}
/// Preserve truncation toward zero; small components (notably source depth)
/// use the R3000's32-bit divider without changing the general wide fallback.
#[cfg(test)]
pub(super) fn scale_velocity(v: i32, scale: i32, speed: i32) -> i32 {
    match v.checked_mul(scale) {
        Some(n) => n / speed,
        None if speed > 0 && scale >= 0 && scale <= speed => {
            // Damping cannot increase magnitude, including i32::MIN. Thus the
            // unsigned quotient fits32 bits; signed restoration preserves the
            // old truncation toward zero without a software wide divider.
            let q = WideU::mul(v.unsigned_abs(), scale as u32)
                .div_rem_u32(speed as u32)
                .0
                .low();
            if v < 0 {
                q.wrapping_neg() as i32
            } else {
                q as i32
            }
        }
        None => hk_sim::fixed::mul_div_i32(v, scale, speed),
    }
}
fn phase(p: &Particle) -> usize {
    (p.age as usize * 32 / p.life.get() as usize).min(32)
}
fn sample(p: &Particle, style: &Style) -> Sample {
    style.samples.at(phase(p))
}
// Baked tracks were retired (BAKE_TRACKS=False); every emitter uses the scalar path.
fn generated_tracks(_styles: &[Style]) -> &'static [[[u32; 2]; 33]] {
    &[]
}
#[inline]
fn cached_frame(track: u16, phase: usize, tracks: &[[[u32; 2]; 33]]) -> Option<[u32; 2]> {
    if track == 0 {
        None
    } else {
        tracks.get(track as usize - 1).map(|t| t[phase])
    }
}
#[inline]
fn frame_spin(words: [u32; 2]) -> i32 {
    (words[1] << 6) as i32 >> 6
}
#[inline]
fn tick_shape(p: &Particle, s: &Style, words: Option<[u32; 2]>) -> (i32, i32) {
    if let Some(w) = words {
        (frame_spin(w), (w[0] >> 16) as i32)
    } else {
        let sample = sample(p, s);
        (
            lerp(sample.spin, p.gradient),
            mulq(
                mulq(p.size, lerp(sample.size, p.gradient)) / 2,
                s.motion().radius_scale,
            ),
        )
    }
}
#[inline]
fn size_alpha(p: &Particle, sample: Sample) -> (i32, i32) {
    // Soft blends consume the full alpha, the other materials a 3-step level.
    // Both use the same sampled curve and the same signed interpolation.
    let alpha = lerp(
        [0, lerp(sample.alpha.map(i32::from), p.gradient)],
        p.color[1],
    );
    (mulq(p.size, lerp(sample.size, p.gradient)) / 2, alpha)
}
#[cfg(test)]
fn draw_shape(p: &Particle, s: &Style, words: Option<[u32; 2]>) -> (i32, i32) {
    if let Some(w) = words {
        ((w[0] & 65535) as i32, ((w[1] >> 26) & 3) as i32)
    } else {
        let (half, alpha) = size_alpha(p, sample(p, s));
        (half, ((alpha * 3 + 127) / 255).clamp(0, 3))
    }
}
#[inline(never)]
pub fn spawn_specs(
    pool: &mut Pool,
    scene: usize,
    owner: usize,
    kind: u8,
    facing: i32,
    emitters: &[Emitter],
    styles: &[Style],
) {
    spawn_emitters(
        pool,
        scene,
        owner,
        if kind < 2 { Direction::Nail(facing) } else { Direction::Fixed(0) },
        emitters,
        styles,
        [0; 2],
        0,
    );
}
/// `spawn_specs` with every emitter moved by `offset`: an effect cooked at one
/// place and raised wherever its owner is now (a fallen stalactite's dust).
pub fn spawn_specs_at(
    pool: &mut Pool,
    scene: usize,
    owner: usize,
    emitters: &[Emitter],
    styles: &[Style],
    offset: [i32; 2],
) {
    spawn_emitters(pool, scene, owner, Direction::Fixed(0), emitters, styles, offset, 0);
}
/// `spawn_specs_at` with `salt` mixed into every emitter's random stream: a set piece raised
/// again (a door hit, a rock's next chip burst) is not a copy of the last time.
pub fn spawn_specs_salted(
    pool: &mut Pool,
    scene: usize,
    owner: usize,
    emitters: &[Emitter],
    styles: &[Style],
    offset: [i32; 2],
    salt: u32,
) {
    spawn_emitters(pool, scene, owner, Direction::Fixed(0), emitters, styles, offset, salt);
}
/// A single random fraction drives all four start channels. Store it and the
/// interpolated alpha, using the style for RGB. The common single-colour
/// emitter uses seed 0 and consumes no random number, preserving trajectories.
#[inline]
fn sample_tint(s: &Style, rng: &mut u32) -> [u8; 3] {
    let fixed = s.colors[0] == s.colors[1];
    if fixed && s.start_alpha[0] == s.start_alpha[1] {
        return [0, s.start_alpha[0], s.flags & FRONT];
    }
    let tint = (super::random(rng) >> 24) as u8;
    [if fixed { 0 } else { tint }, lerp(s.start_alpha.map(i32::from), tint) as u8, s.flags & FRONT]
}

#[inline]
fn tint_rgb(s: &Style, tint: u8) -> [u8; 3] {
    if tint == 0 {
        return s.colors[0];
    }
    core::array::from_fn(|j| lerp([s.colors[0][j] as i32, s.colors[1][j] as i32], tint) as u8)
}

#[inline]
fn particle_rgb(s: &Style, tint: u8, frame: usize, gradient: u8) -> [u8; 3] {
    if !matches!(s.splash, WHITE_RAMP | ACID_RAMP) {
        return tint_rgb(s, tint);
    }
    core::array::from_fn(|j| {
        let a = i32::from(s.colors[0][j]);
        let b = i32::from(s.colors[1][j]);
        let low = a + (((b - a) * frame as i32 + 16) >> 5);
        let v = lerp([low, 128], gradient);
        if s.splash == ACID_RAMP {
            ((v * [57, 146, 113][j] + 127) / 255) as u8
        } else {
            v as u8
        }
    })
}

#[derive(Clone, Copy)]
pub(super) enum Direction {
    Nail(i32),
    Fixed(i32),
}

#[cfg_attr(not(test), optimize(size))]
#[inline(never)]
pub(super) fn spawn_emitters(
    pool: &mut Pool,
    scene: usize,
    owner: usize,
    spread: Direction,
    emitters: &[Emitter],
    styles: &[Style],
    shift: [i32; 2],
    salt: u32,
) {
    for e in emitters
        .iter()
        .filter(|e| e.scene as usize == scene && e.owner as usize == owner)
    {
        let s = &styles[e.style as usize];
        assert!(
            s.rate > 0
                && s.count as usize <= super::CAPACITY
                && s.life[0] > 0
        );
        let launch = e.launch();
        // A child clip follows its parent transform. Fragment launch fans
        // only turn velocity, so their independent spins stay untouched.
        let vapour = matches!(owner, super::acid::VAPOUR | super::acid::VAPOUR_TAIL);
        let (origin, roll) = match spread {
            Direction::Fixed(turn) if matches!(owner, super::GULKA_MUZZLE | super::GULKA_SPLASH..=super::acid::VAPOUR_TAIL | super::TURNED..=super::TURNED_LAST) => {
                let [x, y] = crate::world::debris::rotate([e.origin[0], e.origin[1]], turn);
                ([x, y, e.origin[2]], turn)
            }
            _ => (e.origin, 0),
        };
        let mut basis = e.platform().map_or_else(|| axes(e.basis), |[w, h]| [[w, 0, 0], [0, h, 0], [0, 0, ONE]]);
        // The detached steam is pitched out of the XY plane. Turn its
        // already pitched axes in world space, once for the whole burst.
        if vapour {
            for j in 0..3 {
                let xy = crate::world::debris::rotate([basis[0][j], basis[1][j]], roll);
                basis[0][j] = xy[0];
                basis[1][j] = xy[1];
            }
        }
        let mut rng = (launch.source_hi | u32::from(e.source_lo)) ^ 0xd1b54a35 ^ salt;
        let mut search = 0;
        // Leave every fixed-count emitter's random stream untouched.
        let variation = s.flags >> 4;
        let count = if variation == 0 {
            s.count
        } else {
            s.count - range(&mut rng, [0, i32::from(variation)]) as u16
        };
        for i in 0..count {
            checkpoint();
            while search < pool.particles.len() && pool.particles[search].is_some() {
                search += 1;
            }
            if search == pool.particles.len() {
                pool.dropped = pool.dropped.saturating_add((count - i) as u32);
                break;
            }
            let life = range(&mut rng, s.life.map(i32::from)) as u16;
            let speed = range(&mut rng, s.speed);
            let size = range(&mut rng, s.size);
            let angle = range(&mut rng, s.rotation) + roll;
            let gradient = (super::random(&mut rng) >> 24) as u8;
            let color = sample_tint(s, &mut rng);
            let (local, direction) = if matches!(s.shape, 10 | 11) {
                let a = range(&mut rng, [0, s.arc]);
                let unit = crate::world::debris::rotate([ONE, 0], a);
                let p = if s.radius == 0 {
                    // A zero-radius circle still consumes its radial sample. Shape 11 instead
                    // draws a world-space box after rotating the launch velocity.
                    if s.shape == 10 {
                        super::random(&mut rng);
                    }
                    [0; 3]
                } else {
                    let radial = range(&mut rng, [0, ONE]);
                    let root = hk_sim::fixed::isqrt(WideU::mul(radial as u32, ONE as u32)) as i32;
                    [mulq(mulq(unit[0], root), s.radius), mulq(mulq(unit[1], root), s.radius), 0]
                };
                (p, [unit[0], unit[1], 0])
            } else {
                assert_eq!(s.shape, 5);
                (
                    core::array::from_fn(|j| {
                        mulq(range(&mut rng, [-ONE / 2, ONE / 2]), s.shape_scale[j])
                    }),
                    [0, 0, ONE],
                )
            };
            let offset = match spread {
                Direction::Nail(facing) => launch.angle_offset * facing,
                Direction::Fixed(_) if vapour => 0,
                Direction::Fixed(angle) => angle,
            };
            let rotate = |v: [i32; 3]| {
                let xy = crate::world::debris::rotate([v[0], v[1]], offset);
                [xy[0], xy[1], v[2]]
            };
            let local = rotate(local);
            let direction = rotate(direction);
            let direction = core::array::from_fn::<_, 3, _>(|j| dot3(basis[j], direction));
            let norm = length3(direction).max(1);
            let velocity = core::array::from_fn(|j| {
                hk_sim::fixed::mul_div_i32(direction[j], speed, norm)
                    + range(&mut rng, ordered(s.motion().velocity[j]))
            });
            pool.placed(search);
            pool.particles[search] = Some(Particle {
                position: core::array::from_fn(|j| {
                    let variation = if s.shape == 11 {
                        let d = s.shape_scale[j];
                        range(&mut rng, [-d, d])
                    } else {
                        dot3(basis[j], local)
                    };
                    origin[j] + (if j < 2 { shift[j] } else { 0 }) + variation
                }),
                velocity,
                size,
                angle,
                scene: e.scene,
                kind: e.style + 2,
                life: super::NonZeroU16::new(life).expect("positive particle lifetime"),
                age: 0,
                delay: if vapour {
                    let first = if owner == super::acid::VAPOUR { 0 } else { super::acid::BATCH };
                    super::acid::DELAYS[first + i as usize]
                } else {
                    // floor(((i + 1) * 60 * ONE - 1) / rate), capped at 255.
                    let ticks = psx_math::WideU::mul((i as u32 + 1) * 60, ONE as u32) - psx_math::WideU::of(1);
                    ticks.div_rem_u32(s.rate as u32).0.saturate_u32().min(255) as u8
                },
                // A style with a splash flies its first frame and lands in another.
                cell: {
                    let random = (super::random(&mut rng) % s.frames.len() as u32) as u8;
                    if s.lands() {
                        0
                    } else {
                        random
                    }
                },
                gradient,
                color,
            });
            pool.active_count += 1;
            pool.spawned = pool.spawned.saturating_add(1);
            search += 1;
        }
    }
    pool.publish();
}
fn ordered(p: [i32; 2]) -> [i32; 2] {
    [p[0].min(p[1]), p[0].max(p[1])]
}
/// Cache the first 32 edges that overlap the union of particle sweeps. The
/// callback returns 16 bytes through memory and a burst visits ~10k edges per
/// tick. Larger rooms stream only the tail through the same contact loop.
const EDGE_SCRATCH: usize = 32;
/// Most simulation ticks one `tick_specs` call follows the velocity through (the input queue's lag bound is 8).
pub const MAX_STEPS: u32 = 8;
/// From this many ticks a call, a particle over its speed limit takes them all at once (`Damping`).
const DAMPED_AT_ONCE: u16 = 3;
/// Most simulation ticks one `tick_specs` call may stand for. A picture that took longer than `MAX_STEPS` still
/// ages its particles by every tick: past `MAX_STEPS` they coast at the velocity they have (no further force or
/// damping), so a burst is over when its lifetime is, however slowly the frames come.
pub const MAX_TICKS: u32 = 32;
fn overlaps(e: &[i32; 4], b: &[i32; 4]) -> bool {
    e[0].min(e[2]) <= b[2]
        && e[0].max(e[2]) >= b[0]
        && e[1].min(e[3]) <= b[3]
        && e[1].max(e[3]) >= b[1]
}
/// One existing60Hz simulation callback; unrelated spatial views do not respawn.
/// Pass one integrates every particle and unions their swept boxes; only edges
/// touching that union can pass any particle's own box test, so pass two
/// collides against that exact subset. Particles never interact, so the split
/// preserves the sequential per-particle result.
#[inline(never)]
pub fn tick_specs(
    pool: &mut Pool,
    scene: usize,
    styles: &[Style],
    coverage: [i32; 4],
    count: usize,
    edge: impl Fn(usize) -> [i32; 4],
) {
    tick_specs_by(pool, scene, styles, coverage, count, edge, 1);
}
/// `tick_specs` for `steps` simulation ticks at once (1 to `MAX_TICKS`): each particle's velocity
/// follows every tick up to `MAX_STEPS` and the shape, spin, step and contacts are taken once over the distance
/// they add up to. One step is exactly one tick.
pub fn tick_specs_by(
    pool: &mut Pool,
    scene: usize,
    styles: &[Style],
    coverage: [i32; 4],
    count: usize,
    edge: impl Fn(usize) -> [i32; 4],
    steps: u32,
) {
    let mut scratch = Scratch::new();
    let pass = || {
        tick_specs_with_tracks::<SWEEPS>(
            pool,
            scene,
            styles,
            coverage,
            count,
            edge,
            &[],
            generated_tracks(styles),
            steps,
            &mut scratch,
        )
    };
    #[cfg(test)]
    pass();
    // The integration keeps more values than there are registers; its frames go on the scratchpad and
    // the pass's own tables stay on the RAM stack.
    // SAFETY: main runs this between simulation ticks and the renderer, never inside either.
    #[cfg(not(test))]
    unsafe {
        crate::spstack::sim(pass)
    };
}
/// The particles one sweep takes. A fuller pool is swept in two parts, so more slots cost no stack.
const SWEEPS: usize = 416;
/// The pass's working tables: each pending particle's swept end and radius, and the edges near the burst.
struct Scratch {
    sweeps: [core::mem::MaybeUninit<[i32; 3]>; SWEEPS],
    edges: [core::mem::MaybeUninit<[i32; 4]>; EDGE_SCRATCH],
}
impl Scratch {
    #[inline(always)]
    fn new() -> Self {
        Self {
            sweeps: [const { core::mem::MaybeUninit::uninit() }; SWEEPS],
            edges: [const { core::mem::MaybeUninit::uninit() }; EDGE_SCRATCH],
        }
    }
}

/// Fast path for almost vertical motion, common in cut grass. With X zero,
/// (|y| + 1)^2 > y^2 + z^2 iff z^2 <= 2|y|. The exact integer speed then
/// equals |y|. Scaling Y needs only the sign and Z needs one short divide.
/// Return None without writing anything if a wide operation is required.
#[inline(always)]
fn damp_vertical(v: &mut [i32; 3], limit: i32, dampen: i32) -> Option<i32> {
    if v[0] != 0 { return None; }
    let z = v[2].unsigned_abs();
    let y = v[1].unsigned_abs();
    if z > 65535 || y > i32::MAX as u32 || z * z > y * 2 { return None; }
    let speed = y as i32;
    if speed > limit {
        let target = speed - mulq(speed - limit, dampen);
        if target as u32 > y { return None; }
        let scaled = (z.checked_mul(target as u32)? / y) as i32;
        v[1] = if v[1] < 0 { -target } else { target };
        v[2] = if v[2] < 0 { -scaled } else { scaled };
    }
    Some(speed)
}

/// The speed limit over several ticks at once. Each tick adds the force, then keeps `1 - dampen` of
/// the speed over the limit, so along the flight that excess follows a geometric series.
///
/// Every tick took a root and a wide quotient per particle. A frame that ran late has more ticks to
/// follow, which made the next one later still: six barrels held the picture for up to nine vblanks.
#[derive(Clone, Copy)]
struct Damping {
    dampen: i32,
    ticks: i32,
    /// `(1 - dampen) ^ ticks`: what is left of the excess the particle came with (Q16).
    kept: i32,
    /// The same of the speed the force adds, spread evenly over the ticks (Q16).
    added: i32,
    /// The part of the excess left on average as the ticks begin (Q16).
    mean: i32,
    /// The distance is `before * old + after * new` velocity, the two adding up to `ticks` (Q12).
    before: i32,
    after: i32,
    /// `1 / (1 - dampen)`: from the last tick's kept excess to what it was before it (Q12).
    undo: i32,
}
/// `a * b`, `b` in Q12. Out of line, as `speed_from` is: `Damping::fly` calls them for its size.
#[inline(never)]
fn share(a: i32, b: i32) -> i32 {
    psx_math::int32::mul_shr_i32(a, b, 12)
}
/// The length of `v`, when its square reaches `threshold`.
#[inline(never)]
fn speed_from(v: &[i32; 3], threshold: WideU) -> Option<i32> {
    let squared = super::length_squared(*v);
    (squared >= threshold).then(|| hk_sim::fixed::isqrt(squared) as i32)
}
impl Damping {
    const NONE: Self = Self { dampen: 0, ticks: 0, kept: 0, added: 0, mean: 0, before: 0, after: 0, undo: 0 };
    /// For `0 < dampen < ONE` and 1 to `MAX_STEPS` ticks.
    fn new(dampen: i32, ticks: i32) -> Self {
        let (mut kept, mut sum) = (ONE, 0);
        for _ in 0..ticks {
            kept = mulq(kept, ONE - dampen);
            sum += kept;
        }
        // Chosen so that a flight without a force covers the series' own distance.
        let after = (((ticks * ONE - sum) as u32) << 12) / (ONE - kept) as u32;
        Self {
            dampen,
            ticks,
            kept,
            added: sum / ticks,
            mean: (ONE + sum - kept) / ticks,
            before: (ticks << 12) - after as i32,
            after: after as i32,
            undo: (ONE << 12) / (ONE - dampen),
        }
    }
    /// Fly `ticks` ticks under `force` a tick; give the distance and the last tick's speed before its damping. None, with `v` as it was, when
    /// the particle is not over the limit at both ends: then each tick has to be looked at.
    #[inline(always)]
    fn fly(&self, v: &mut [i32; 3], force: [i32; 3], limit: i32, threshold: WideU) -> Option<([i32; 3], i32)> {
        let speed = speed_from(v, threshold)?;
        // The force of a later tick meets a flight already slowed, so it turns it more: by the speed
        // at the start over the mean speed, Q12.
        let mean = limit + mulq(speed - limit, self.mean);
        // Good to 256 units a second; the fastest cooked style with damping starts at 120.
        let ratio = |a: i32, b: i32| (((a as u32 >> 4) << 12) / (b as u32 >> 4).max(1)) as i32;
        let turn = self.ticks * ratio(speed, mean);
        let pushed: [i32; 3] = core::array::from_fn(|j| v[j] + share(force[j], turn));
        let reached = speed_from(&pushed, threshold)?;
        let gained = share(mulq(reached - speed, self.added), ratio(mean, speed));
        let target = limit + mulq(speed - limit, self.kept) + gained;
        if target < limit || target > reached {
            return None;
        }
        let mut ended = pushed;
        super::damp_velocity(&mut ended, target, reached);
        let moved = core::array::from_fn(|j| share(v[j], self.before) + share(ended[j], self.after));
        *v = ended;
        Some((moved, limit + share(target - limit, self.undo)))
    }
}

#[inline(never)]
fn tick_specs_with_tracks<const BATCH: usize>(
    pool: &mut Pool,
    scene: usize,
    styles: &[Style],
    coverage: [i32; 4],
    count: usize,
    edge: impl Fn(usize) -> [i32; 4],
    track_ids: &[u16],
    tracks: &[[[u32; 2]; 33]],
    steps: u32,
    tables: &mut Scratch,
) {
    let Scratch { sweeps, edges: scratch } = tables;
    let steps = steps.clamp(1, MAX_TICKS) as u16;
    // Collision scratch stays at the resident budget. Each sweep reads
    // immutable edges and modifies only its own particle.
    let span = pool.span();
    // The differential host test fills the pool. A shorter batch there
    // exercises both cross-batch contacts and a partial last sweep.
    const { assert!(BATCH > 0 && BATCH <= SWEEPS) };
    for (k, batch) in pool.particles[..span].chunks_mut(BATCH).enumerate() {
        let mut union = [i32::MAX, i32::MAX, i32::MIN, i32::MIN];
        let mut pending = [0u32; SWEEPS.div_ceil(32)];
        // Pass one alone changes velocity/age. A pending collision keeps its
        // XY unchanged. Edges only touch XY, so store Z directly and keep the
        // whole scratch within the former 224 sweeps + 7 masks + 128 edge budget.
        const _: () = assert!(
            SWEEPS * 12 + SWEEPS.div_ceil(32) * 4 + EDGE_SCRATCH * 16
                <= 224 * 16 + 7 * 4 + 128 * 16
        );
        // Write a slot before setting its pending bit; no other slot is read.
        let mut visited = 0u32;
        // A burst's particles mostly share their damping and their ticks.
        let mut damping = Damping::NONE;
        for (index, slot) in batch.iter_mut().enumerate() {
            let Some(p) = slot.as_mut() else {
                continue;
            };
            if p.scene as usize != scene || p.kind < 2 {
                continue;
            }
            // Eight particles are a small part of a VBlank: one checkpoint for them.
            if visited & 7 == 0 {
                checkpoint_pass();
            }
            visited += 1;
            // The simulation ticks this call stands for: those left after the particle's wait.
            let mut run = steps;
            if p.delay > 0 {
                if u16::from(p.delay) >= steps {
                    p.delay -= steps as u8;
                    continue;
                }
                run = steps - u16::from(p.delay);
                p.delay = 0;
            }
            p.age = p.age.saturating_add(run);
            if p.age >= p.life.get() {
                *slot = None;
                pool.active_count -= 1;
                continue;
            }
            let s = &styles[(p.kind - 2) as usize];
            let outside = p.position[0] < coverage[0]
                || p.position[0] > coverage[2]
                || p.position[1] < coverage[1]
                || p.position[1] > coverage[3];
            if s.collision && outside && !s.flies_free() {
                continue;
            }
            let words = cached_frame(track_ids.get(k * BATCH + index).copied().unwrap_or(0), phase(p), tracks);
            let (base_spin, radius) = if s.collision && !outside {
                tick_shape(p, s, words)
            } else {
                // A free-flying step never reads a collision radius.
                (words.map_or_else(|| lerp(sample(p, s).spin, p.gradient), frame_spin), 0)
            };
            let motion = s.motion();
            let spin_range = motion.spin_range[1] > motion.spin_range[0];
            // The grass leaf's speed curve has identical endpoints. Its spin
            // never needs a root or interpolation even as velocity changes.
            let spin_by_speed = spin_range && motion.spin_speed[0] != motion.spin_speed[1];
            // A limit of zero (the smoke and dust styles) scales the velocity by one minus the
            // damping every tick, whatever the speed: the same result as scaling to
            // `speed - dampen * speed` over `speed`, without the root and the three wide quotients.
            let flat_limit = s.limit == 0 && (motion.spin_speed[0] | motion.spin_speed[1]) == 0;
            // The velocity follows every tick the call stands for; the rest (shape, spin, the step
            // and the contacts) is done once, over the distance the ticks add up to.
            let mut speed = 0;
            let mut moved = [0i32; 3];
            let followed = run.min(MAX_STEPS as u16);
            let accel = |pair: [i32; 2]| {
                if pair[0] | pair[1] == 0 { 0 } else { lerp(pair, p.gradient) / 60 }
            };
            let ax = accel(s.force[0]);
            let ay = if p.color[2] & LANDED == 0 { accel(s.force[1]) } else { 0 };
            let az = accel(s.force[2]);
            if s.limit < 0 {
                // Discrete acceleration precedes position. After n steps each axis
                // has drift n*v plus n*(n+1)/2 accelerations, even for subpixel forces.
                let n = i32::from(followed);
                let weight = (n * (n + 1)) >> 1;
                let a = [ax, ay, az];
                for j in 0..3 {
                    moved[j] = n.wrapping_mul(p.velocity[j]).wrapping_add(weight.wrapping_mul(a[j]));
                    p.velocity[j] = p.velocity[j].wrapping_add(n.wrapping_mul(a[j]));
                }
                if spin_by_speed {
                    speed = hk_sim::fixed::isqrt(super::length_squared(p.velocity)) as i32;
                }
            } else if flat_limit {
                let scale = ONE - s.dampen;
                for _ in 0..followed {
                    p.velocity[0] = mulq(p.velocity[0] + ax, scale);
                    p.velocity[1] = mulq(p.velocity[1] + ay, scale);
                    p.velocity[2] = mulq(p.velocity[2] + az, scale);
                    for j in 0..3 {
                        moved[j] += p.velocity[j];
                    }
                }
            } else {
                // Only the final speed affects spin. Earlier ticks need a root
                // only when floor(sqrt(length²)) exceeds the integer limit.
                let cutoff = s.limit as u32 + 1;
                let threshold = WideU::mul(cutoff, cutoff);
                let (limit, dampen) = (s.limit, s.dampen);
                // Worked on in registers: the copy whose address a call takes is another one.
                let mut v = p.velocity;
                let mut ticks = followed;
                if ticks >= DAMPED_AT_ONCE && 0 < dampen && dampen < ONE {
                    if (damping.dampen, damping.ticks) != (dampen, i32::from(ticks)) {
                        damping = Damping::new(dampen, i32::from(ticks));
                    }
                    if let Some((flown, ended)) = damping.fly(&mut v, [ax, ay, az], limit, threshold) {
                        (moved, speed, ticks) = (flown, ended, 0);
                    }
                }
                for tick in 1..=ticks {
                    v[0] += ax;
                    v[1] += ay;
                    v[2] += az;
                    if let Some(vertical) = damp_vertical(&mut v, limit, dampen) {
                        speed = vertical;
                    } else {
                        let squared = super::length_squared(v);
                        if squared >= threshold {
                            speed = hk_sim::fixed::isqrt(squared) as i32;
                            if speed > limit {
                                let limited = speed - mulq(speed - limit, dampen);
                                let mut damped = v;
                                super::damp_velocity(&mut damped, limited, speed);
                                v = damped;
                            }
                        } else if spin_by_speed && tick == ticks {
                            speed = hk_sim::fixed::isqrt(squared) as i32;
                        }
                    }
                    for j in 0..3 {
                        moved[j] += v[j];
                    }
                }
                p.velocity = v;
            }
            if run > followed {
                let coast = i32::from(run - followed);
                for j in 0..3 {
                    moved[j] = moved[j].saturating_add(p.velocity[j].saturating_mul(coast));
                }
            }
            let spin = base_spin
                + if spin_by_speed {
                    lerp(motion.spin_speed, speed_fraction(speed, motion.spin_range))
                } else if spin_range {
                    motion.spin_speed[0]
                } else {
                    0
                };
            if spin != 0 || !(0..360 * ONE).contains(&p.angle) {
                p.angle = (p.angle + spin * i32::from(run) / 60).rem_euclid(360 * ONE);
            }
            let next: [i32; 3] = core::array::from_fn(|j| p.position[j] + moved[j] / 60);
            if s.collision && !outside {
                let old = p.position;
                union = [
                    union[0].min(next[0].min(old[0]) - radius),
                    union[1].min(next[1].min(old[1]) - radius),
                    union[2].max(next[0].max(old[0]) + radius),
                    union[3].max(next[1].max(old[1]) + radius),
                ];
                p.position[2] = next[2];
                sweeps[index].write([next[0], next[1], radius]);
                pending[index / 32] |= 1 << (index % 32);
            } else {
                p.position = next;
            }
        }
        if pending.iter().fold(0, |bits, &word| bits | word) != 0 {
            let mut n = 0;
            // Skip empty and remote edges once for the whole burst. Resume at
            // the first unexamined edge only if the filtered list fills up.
            let mut tail = count;
            for i in 0..count {
                if i & 31 == 0 {
                    checkpoint_pass();
                }
                let e = edge(i);
                if (e[0] | e[1] | e[2] | e[3]) != 0 && overlaps(&e, &union) {
                    scratch[n].write(e);
                    n += 1;
                    if n == EDGE_SCRATCH {
                        tail = i + 1;
                        break;
                    }
                }
            }
            // Only the initialized prefix is exposed.
            let edges = unsafe { core::slice::from_raw_parts(scratch.as_ptr() as *const [i32; 4], n) };
            for word in 0..pending.len() {
                let mut bits = pending[word];
                while bits != 0 {
                    let index = word * 32 + bits.trailing_zeros() as usize;
                    bits &= bits - 1;
                    if visited & 7 == 0 {
                        checkpoint_pass();
                    }
                    visited += 1;
                    let slot = &mut batch[index];
                    let p = slot.as_mut().unwrap();
                    let s = &styles[(p.kind - 2) as usize];
                    let old = p.position;
                    let [x, y, radius] = unsafe { sweeps[index].assume_init() };
                    let mut next = [x, y, old[2]];
                    let target_y = next[1];
                    let mut normal = [0, 0];
                    collide(old, &mut next, &mut normal, radius, edges);
                    // Preserve edge order and the normal from any earlier contact.
                    // A one-edge slice keeps a single copy of the contact math.
                    for i in tail..count {
                        if i & 31 == 0 {
                            checkpoint_pass();
                        }
                        let e = edge(i);
                        if (e[0] | e[1] | e[2] | e[3]) != 0 && overlaps(&e, &union) {
                            collide(old, &mut next, &mut normal, radius, core::slice::from_ref(&e));
                        }
                    }
                    p.position = next;
                    // GlobControl.Start checks again after a wall or ceiling contact.
                    // A floor arrests a downward sweep regardless of edge winding.
                    // A later wall in the same sweep can overwrite the floor normal.
                    // Other contacts keep ordinary velocity response and gravity.
                    let bottom = target_y < old[1] && (normal[1] != 0 || next[1] > target_y);
                    if (normal[0] | normal[1]) != 0 && s.lands() && p.cell == 0 && (s.flags & BOTTOM_ONLY == 0 || bottom) {
                        p.cell = ((s.splash >> 8) & 15) as u8;
                        p.velocity = [0; 3];
                        p.color[2] |= LANDED;
                        let quarters = ((s.splash >> 12) & 7) as i32;
                        if quarters != 0 {
                            p.size = mulq(p.size, quarters * (ONE / 4));
                        }
                        p.life = super::NonZeroU16::new((s.splash & 0xff).max(1))
                            .expect("positive splash lifetime");
                        p.age = 0;
                        p.angle = if s.flags & BOTTOM_ONLY != 0 {
                            0
                        } else if normal[1].abs() >= normal[0].abs() {
                            if normal[1] > 0 {
                                0
                            } else {
                                180 * ONE
                            }
                        } else if normal[0] > 0 {
                            270 * ONE
                        } else {
                            90 * ONE
                        };
                        continue;
                    }
                    if (normal[0] | normal[1]) != 0 {
                        let unit = if normal[0] == 0 {
                            [0, normal[1].signum() * ONE]
                        } else if normal[1] == 0 {
                            [normal[0].signum() * ONE, 0]
                        } else {
                            let n = length3([normal[0], normal[1], 0]).max(1);
                            normal.map(|v| hk_sim::fixed::mul_div_i32(v, ONE, n))
                        };
                        let motion = s.motion();
                        let dot = mulq(p.velocity[0], unit[0]) + mulq(p.velocity[1], unit[1]);
                        for j in 0..2 {
                            p.velocity[j] = mulq(
                                p.velocity[j] - mulq(ONE + motion.bounce, mulq(dot, unit[j])),
                                ONE - motion.collision_dampen,
                            );
                        }
                        p.age = p.age.saturating_add(
                            ((p.life.get() as u32 * motion.life_loss.max(0) as u32) / 65536).min(65535)
                                as u16,
                        );
                        if (motion.kill_speed > 0
                            && super::length_squared(p.velocity)
                                < WideU::mul(motion.kill_speed as u32, motion.kill_speed as u32))
                            || p.age >= p.life.get()
                        {
                            *slot = None;
                            pool.active_count -= 1;
                        }
                    }
                }
            }
        }
    }
    pool.publish();
}
/// Sequential swept-circle contacts against every non-empty edge, in edge order.
#[inline(never)]
fn collide(
    old: [i32; 3],
    next: &mut [i32; 3],
    normal: &mut [i32; 2],
    radius: i32,
    edges: &[[i32; 4]],
) {
    for &[x0, y0, x1, y1] in edges {
        if next[0].max(old[0]) + radius < x0.min(x1)
            || next[0].min(old[0]) - radius > x0.max(x1)
            || next[1].max(old[1]) + radius < y0.min(y1)
            || next[1].min(old[1]) - radius > y0.max(y1)
        {
            continue;
        }
        if x0 == x1 {
            if next[0] > old[0] && old[0] + radius <= x0 && next[0] + radius > x0 {
                next[0] = x0 - radius;
                *normal = [-ONE, 0];
            } else if next[0] < old[0] && old[0] - radius >= x0 && next[0] - radius < x0 {
                next[0] = x0 + radius;
                *normal = [ONE, 0];
            }
        } else {
            let height = |x: i32| {
                y0 + hk_sim::fixed::mul_div_i32(
                    x.clamp(x0.min(x1), x0.max(x1)) - x0,
                    y1 - y0,
                    x1 - x0,
                )
            };
            let (before, surface) = if y0 == y1 {
                (y0, y0)
            } else {
                (height(old[0]), height(next[0]))
            };
            if next[1] < old[1] && old[1] - radius >= before && next[1] - radius <= surface {
                next[1] = surface + radius;
                *normal = [-(y1 - y0), x1 - x0];
            } else if next[1] > old[1] && old[1] + radius <= before && next[1] + radius >= surface {
                next[1] = surface - radius;
                *normal = [y1 - y0, -(x1 - x0)];
            }
        }
    }
}
/// A soft style's colour gain in halves. The soft path adds a quarter of the texel at colour times
/// opacity (`B + a*F/4`) where the source blends `B(1-a) + F*a`: at a gain of 2 (colour times opacity)
/// the Break Dust puffs add about a quarter of what the source puffs add on a dark room, which the
/// Crossroads' blue backgrounds hide entirely (27 puffs drawn per urn, none visible on the emulator
/// frames). 6 gives three times that. HK_DUST_GAIN overrides it for experiments.
const SOFT_GAIN_HALVES: u32 = match option_env!("HK_DUST_GAIN") {
    Some(s) => {
        let b = s.as_bytes();
        let mut i = 0;
        let mut v = 0u32;
        while i < b.len() {
            v = v * 10 + (b[i] - b'0') as u32;
            i += 1;
        }
        v
    }
    None => 6,
};
/// The corners (top left, top right, bottom left, bottom right, in the quad's own frame) of a
/// stretched particle: `half` wide on each side of its path and `half` plus `gain` times its speed
/// long on each side along it. None for a style that does not stretch, or a particle at rest.
#[inline(always)]
fn stretch_corners(p: &Particle, gain: i32, half: i32) -> Option<[[i32; 2]; 4]> {
    if gain == 0 {
        None
    } else {
        stretched_offsets(p, gain, half)
    }
}

// Keep the heavier normalization out of the square billboard path.
#[inline(never)]
#[cfg_attr(target_arch = "mips", optimize(size))]
fn stretched_offsets(p: &Particle, gain: i32, half: i32) -> Option<[[i32; 2]; 4]> {
    let speed = length3([p.velocity[0], p.velocity[1], 0]);
    if speed < ONE / 4 {
        return None;
    }
    let ux = hk_sim::fixed::mul_div_i32(p.velocity[0], ONE, speed);
    let uy = hk_sim::fixed::mul_div_i32(p.velocity[1], ONE, speed);
    let long = half + mulq(speed, gain);
    let (x, y) = (mulq(ux, long), mulq(uy, long));
    let (u, v) = (mulq(ux, half), mulq(uy, half));
    let left = [-x - v, -y + u];
    let right = [x - v, y + u];
    Some([left, right, [-right[0], -right[1]], [-left[0], -left[1]]])
}
#[inline]
fn square_corners(half: i32, angle: i32) -> [[i32; 2]; 4] {
    // Rotation::apply truncates each signed product toward zero. The other
    // corners are exact quarter turns, including at fractional Q14 angles.
    let [x, y] = crate::world::debris::Rotation::new(angle).apply([half, half]);
    [[-y, x], [x, y], [-x, -y], [y, -x]]
}
/// Both billboard shapes have opposite corners 0/3 and 1/2. Scale the centre
/// once, then add and subtract each scaled offset before the Q28 floor. Rounding
/// the centre first would shift negative and subpixel vertices by a pixel.
#[inline]
fn project_corners(
    position: [i32; 3],
    camera: (i32, i32),
    offsets: [[i32; 2]; 4],
    scale: i32,
) -> [(i32, i32); 4] {
    #[inline(always)]
    fn axis(center: Wide, off: Wide) -> [i32; 2] {
        // Shift the fractional residues into the high bits. The sum carries
        // exactly when t > !r, and the difference borrows when t > r.
        let c = center.shr_i32(28);
        let r = center.low_u32() << 4;
        let x = off.shr_i32(28);
        let t = off.low_u32() << 4;
        [c + x + i32::from(!r < t), c - x - i32::from(r < t)]
    }
    #[inline(always)]
    fn delta(position: i32, camera: i32, scale: i32) -> (Wide, i32) {
        // A wrapped subtraction differs from the mathematical result by
        // ±2^32. After the Q28 projection that adds ±16 scales to both
        // vertices on this axis and never affects the fractional carry.
        let (relative, overflow) = position.overflowing_sub(camera);
        let correction = if overflow {
            if position < 0 {
                -(scale << 4)
            } else {
                scale << 4
            }
        } else {
            0
        };
        (Wide::mul(relative, scale), correction)
    }
    let (x, dx) = delta(position[0], camera.0, scale);
    let (y, dy) = delta(position[1], camera.1, scale);
    let i = Wide::mul(offsets[0][0], scale);
    let j = Wide::mul(offsets[0][1], scale);
    let [x0, x3] = axis(x, i);
    let [y0, y3] = axis(y, j);
    // A square turns by a quarter turn between corners 0 and 1, so
    // both component products are already available.
    let ([x1, x2], [y1, y2]) = if offsets[0][0] == -offsets[1][1] && offsets[0][1] == offsets[1][0]
    {
        (axis(x, j), {
            let [a, b] = axis(y, i);
            [b, a]
        })
    } else {
        (
            axis(x, Wide::mul(offsets[1][0], scale)),
            axis(y, Wide::mul(offsets[1][1], scale)),
        )
    };
    [
        (160 + dx + x0, 120 - dy - y0),
        (160 + dx + x1, 120 - dy - y1),
        (160 + dx + x2, 120 - dy - y2),
        (160 + dx + x3, 120 - dy - y3),
    ]
}
#[cfg(not(test))]
#[inline(never)]
pub(super) fn draw_particle(p: &Particle, camera: (i32, i32)) -> bool {
    use psx_gpu::{
        material::{BlendMode, TextureMaterial},
        prim::QuadTextured,
    };
    let resident = unsafe { &*(&raw const RESIDENT) };
    let s = &scene_styles(p.scene as usize)[(p.kind - 2) as usize];
    let frame = phase(p);
    let (half, alpha) = size_alpha(p, s.samples.at(frame));
    let rgb = particle_rgb(s, p.color[0], frame, p.gradient);
    let soft = resident.soft[(p.kind - 2) as usize];
    let (art_level, tint, blend) = if soft {
        let alpha = alpha as u32;
        if alpha == 0 {
            return false;
        }
        let additive = s.flags & ADDITIVE != 0;
        let gain = if resident.hero_dust == p.kind - 2 {
            HERO_DUST_GAIN_HALVES
        } else {
            SOFT_GAIN_HALVES
        };
        let c = rgb
            .map(|v| (u32::from(v) * alpha * gain / 510).min(255) as u8);
        unsafe {
            HK_SOFT_PARTICLES_DRAWN = HK_SOFT_PARTICLES_DRAWN.wrapping_add(1);
        }
        let blend = if additive {
            BlendMode::Add
        } else {
            BlendMode::AddQuarter
        };
        (3, (c[0], c[1], c[2]), blend)
    } else {
        let level = ((alpha * 3 + 127) / 255).clamp(0, 3);
        if level == 0 {
            return false;
        }
        (
            level,
            (rgb[0], rgb[1], rgb[2]),
            BlendMode::Average,
        )
    };
    let cell = s.draw_cell(p.cell, p.age, p.life);
    let a = scene_art(p.scene as usize)[s.frames[cell][art_level as usize - 1] as usize];
    let depth = 2496922 + p.position[2];
    if depth <= ONE {
        return false;
    }
    // Source-plane particles skip the 64-bit software division exactly.
    let scale = if p.position[2] == 0 {
        crate::KNIGHT_SCALE as i32
    } else {
        super::perspective::scale(depth)
    };
    let offsets = match stretch_corners(p, s.stretch, half) {
        Some(corners) => corners,
        None => square_corners(half, p.angle),
    };
    let vertices = project_corners(p.position, camera, offsets, scale);
    if vertices.iter().all(|p| p.0 < 0)
        || vertices.iter().all(|p| p.0 >= 320)
        || vertices.iter().all(|p| p.1 < 0)
        || vertices.iter().all(|p| p.1 >= 240)
    {
        return false;
    }
    let r = (a.u as u16 + a.w as u16 - 1) as u8;
    let b = (a.v as u16 + a.h as u16 - 1) as u8;
    let template = QuadTextured::with_material(
        [(0, 0); 4],
        [(a.u, a.v), (r, a.v), (a.u, b), (r, b)],
        TextureMaterial::blended(
            if soft {
                soft_clut(resident, a.clut).unwrap_or(a.clut)
            } else {
                a.clut
            },
            a.tpage,
            tint,
            blend,
        ),
    );
    crate::render::resident_quad_tinted(
        &template,
        vertices.map(|(x, y)| (x as i16, y as i16)),
        tint,
    );
    true
}
#[cfg(test)]
pub(super) fn draw_particle(_: &Particle, _: (i32, i32)) -> bool {
    false
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn frame_indices_validate_the_wire_values_before_packing() {
        assert_eq!(frame_indices([0, 1, 255], 256), Some([0, 1, 255]));
        assert_eq!(frame_indices([0, 256, 1], 256), None);
        assert_eq!(frame_indices([65535, 2, 1], 256), None);
        assert_eq!(frame_indices([1, 2, 3], 3), None);
    }

    fn tick_reference(
        pool: &mut Pool,
        scene: usize,
        styles: &[Style],
        coverage: [i32; 4],
        count: usize,
        edge: impl Fn(usize) -> [i32; 4],
    ) {
        for slot in &mut pool.particles {
            let Some(p) = slot.as_mut() else {
                continue;
            };
            if p.scene as usize != scene || p.kind < 2 {
                continue;
            }
            checkpoint();
            if p.delay > 0 {
                p.delay -= 1;
                continue;
            }
            p.age += 1;
            if p.age >= p.life.get() {
                *slot = None;
                continue;
            }
            let s = &styles[(p.kind - 2) as usize];
            let sample = sample(p, s);
            if s.collision
                && (p.position[0] < coverage[0]
                    || p.position[0] > coverage[2]
                    || p.position[1] < coverage[1]
                    || p.position[1] > coverage[3])
            {
                continue;
            }
            for j in 0..3 {
                p.velocity[j] += lerp_reference(s.force[j], p.gradient) / 60;
            }
            let speed = length3_reference(p.velocity);
            if s.limit == 0 && (s.motion().spin_speed[0] | s.motion().spin_speed[1]) == 0 {
                // A zero limit scales by one minus the damping (tick_specs_with_tracks `flat_limit`).
                for v in &mut p.velocity {
                    *v = mulq(*v, ONE - s.dampen);
                }
            } else if s.limit >= 0 && speed > s.limit {
                let limited = speed - mulq(speed - s.limit, s.dampen);
                for v in &mut p.velocity {
                    *v = (*v as i64 * limited as i64 / speed as i64) as i32;
                }
            }
            let spin = lerp_reference(sample.spin, p.gradient)
                + if s.motion().spin_range[1] > s.motion().spin_range[0] {
                    let f = ((speed - s.motion().spin_range[0]) as i64 * 255
                        / (s.motion().spin_range[1] - s.motion().spin_range[0]) as i64)
                        .clamp(0, 255) as u8;
                    lerp_reference(s.motion().spin_speed, f)
                } else {
                    0
                };
            p.angle = (p.angle + spin / 60).rem_euclid(360 * ONE);
            let old = p.position;
            let mut next = core::array::from_fn(|j| old[j] + p.velocity[j] / 60);
            let mut normal = [0, 0];
            if s.collision {
                let radius = mulq(
                    mulq(p.size, lerp_reference(sample.size, p.gradient)) / 2,
                    s.motion().radius_scale,
                );
                for i in 0..count {
                    if i & 31 == 0 {
                        checkpoint();
                    }
                    let [x0, y0, x1, y1] = edge(i);
                    if [x0, y0, x1, y1] == [0; 4] {
                        continue;
                    }
                    if next[0].max(old[0]) + radius < x0.min(x1)
                        || next[0].min(old[0]) - radius > x0.max(x1)
                        || next[1].max(old[1]) + radius < y0.min(y1)
                        || next[1].min(old[1]) - radius > y0.max(y1)
                    {
                        continue;
                    }
                    if x0 == x1 {
                        if next[0] > old[0] && old[0] + radius <= x0 && next[0] + radius > x0 {
                            next[0] = x0 - radius;
                            normal = [-ONE, 0];
                        } else if next[0] < old[0] && old[0] - radius >= x0 && next[0] - radius < x0
                        {
                            next[0] = x0 + radius;
                            normal = [ONE, 0];
                        }
                    } else {
                        let height = |x: i32| {
                            y0 + (((x.clamp(x0.min(x1), x0.max(x1)) - x0) as i64
                                * (y1 - y0) as i64)
                                / (x1 - x0) as i64) as i32
                        };
                        let before = height(old[0]);
                        let surface = height(next[0]);
                        if next[1] < old[1]
                            && old[1] - radius >= before
                            && next[1] - radius <= surface
                        {
                            next[1] = surface + radius;
                            normal = [-(y1 - y0), x1 - x0];
                        } else if next[1] > old[1]
                            && old[1] + radius <= before
                            && next[1] + radius >= surface
                        {
                            next[1] = surface - radius;
                            normal = [y1 - y0, -(x1 - x0)];
                        }
                    }
                }
            }
            p.position = next;
            if normal != [0, 0] {
                let n = length3_reference([normal[0], normal[1], 0]).max(1);
                let unit = normal.map(|v| (v as i64 * ONE as i64 / n as i64) as i32);
                let dot = mulq(p.velocity[0], unit[0]) + mulq(p.velocity[1], unit[1]);
                for j in 0..2 {
                    p.velocity[j] = mulq(
                        p.velocity[j] - mulq(ONE + s.motion().bounce, mulq(dot, unit[j])),
                        ONE - s.motion().collision_dampen,
                    );
                }
                p.age = p.age.saturating_add(
                    ((p.life.get() as u32 * s.motion().life_loss.max(0) as u32) / 65536).min(65535) as u16,
                );
                if length3_reference(p.velocity) < s.motion().kill_speed || p.age >= p.life.get() {
                    *slot = None;
                }
            }
        }
        pool.active_count = pool.particles.iter().flatten().count() as u32;
        pool.publish();
    }
    fn lerp_reference(pair: [i32; 2], seed: u8) -> i32 {
        if pair[0] == pair[1] {
            pair[0]
        } else {
            pair[0] + (((pair[1] as i64 - pair[0] as i64) * seed as i64) / 255) as i32
        }
    }
    fn length3_reference(v: [i32; 3]) -> i32 {
        let mut n = v.iter().map(|x| (*x as i64 * *x as i64) as u64).sum::<u64>();
        let mut result = 0u64;
        let mut bit = 1u64 << 62;
        while bit > n {
            bit >>= 2;
        }
        while bit != 0 {
            if n >= result + bit {
                n -= result + bit;
                result = (result >> 1) + bit;
            } else {
                result >>= 1;
            }
            bit >>= 2;
        }
        result as i32
    }

    #[test]
    fn packed_sizes_keep_every_value() {
        let same = |v: [i32; 33]| (0..33).all(|n| Sizes::new(v).at(n) == v[n]);
        assert!(same(core::array::from_fn(|n| 65472 - n as i32 * 1999)));
        // A fade to nothing spans 17 bits and keeps its ends.
        assert!(same(core::array::from_fn(|n| if n < 32 { ONE } else { 0 })));
        let odd = core::array::from_fn(|n| 199_825 - n as i32 * 3001);
        assert!((0..33).all(|n| (0..=1).contains(&(odd[n] - Sizes::new(odd).at(n)))));
    }

    /// The three tables of 33 samples a `Curve` names, split out of a table of whole samples.
    const fn split(c: &[Sample; 33], end: usize) -> ([i32; 33], [u8; 33], [i32; 33]) {
        let (mut size, mut alpha, mut spin) = ([0; 33], [0; 33], [0; 33]);
        let mut i = 0;
        while i < 33 {
            size[i] = c[i].size[end];
            alpha[i] = c[i].alpha[end];
            spin[i] = c[i].spin[end];
            i += 1;
        }
        (size, alpha, spin)
    }
    /// `$name`: a `Curve` of the 33 whole samples `$samples`.
    macro_rules! curve {
        ($name:ident = $samples:expr) => {
            const $name: &Curve = {
                static SIZE: [Sizes; 2] = [Sizes::new(split(&$samples, 0).0), Sizes::new(split(&$samples, 1).0)];
                static ALPHA: [[u8; 33]; 2] = [split(&$samples, 0).1, split(&$samples, 1).1];
                static SPIN: [[i32; 33]; 2] = [split(&$samples, 0).2, split(&$samples, 1).2];
                &Curve {
                    size: [&SIZE[0], &SIZE[1]],
                    alpha: [&ALPHA[0], &ALPHA[1]],
                    spin: [&SPIN[0], &SPIN[1]],
                }
            };
        };
    }
    curve!(
        CURVE = [Sample {
            size: [ONE; 2],
            alpha: [255; 2],
            spin: [0; 2],
        }; 33]
    );
    const FRAMES: [[u8; 3]; 4] = [[0, 1, 2]; 4];
    const DEFAULT_MOTION: Motion = Motion {
        velocity: [[0, 0]; 3],
        spin_speed: [0, 0],
        spin_range: [0, ONE],
        bounce: 39322,
        collision_dampen: 3277,
        life_loss: 0,
        kill_speed: 0,
        radius_scale: ONE,
    };
    #[test]
    fn motion_table_reuses_exact_matches_and_rejects_overflow() {
        let mut table = [REST; 2];
        let mut count = 0;
        assert_eq!(admit_unique(&mut table, &mut count, DEFAULT_MOTION), Some(0));
        let next = Motion { radius_scale: ONE + 1, ..DEFAULT_MOTION };
        assert_eq!(admit_unique(&mut table, &mut count, next), Some(1));
        assert_eq!(admit_unique(&mut table, &mut count, DEFAULT_MOTION), Some(0));
        assert_eq!(admit_unique(&mut table, &mut count, REST), None);
        assert_eq!(count, 2);
        assert!(table[0] == DEFAULT_MOTION && table[1] == next);
    }
    const STYLE: Style = Style {
        life: [60, 60],
        speed: [0, 0],
        size: [ONE, ONE],
        rotation: [0, 0],
        colors: [[128; 3]; 2],
        start_alpha: [255; 2],
        count: 30,
        rate: 5000 * ONE,
        shape: 10,
        radius: 0,
        arc: 180 * ONE,
        shape_scale: [ONE; 3],
        force: [[0, 0]; 3],
        motion: MotionKey::Fixture(DEFAULT_MOTION),
        limit: -1,
        dampen: 0,
        collision: false,
        flags: 0,
        splash: 0,
        stretch: 0,
        samples: CURVE,
        frames: &FRAMES,
    };
    const EMITTER: Emitter = Emitter {
        scene: 0,
        owner: 7,
        source_lo: 3860,
        style: 0,
        launch: LaunchKey::Fixture(ZERO_LAUNCH),
        origin: [0, 3 * ONE, 0],
        basis: 0,
    };
    const COVER: [i32; 4] = [-100 * ONE, -100 * ONE, 100 * ONE, 100 * ONE];
    #[test]
    fn vertical_grass_keeps_speed_and_each_signed_component_exact() {
        for sign in [-1, 1] {
            for z in [-65536i32, -65535, -4097, -512, -3, -2, -1, 0, 1, 2, 3, 512, 4097, 65535, 65536] {
                let pivot = ((z.unsigned_abs().saturating_mul(z.unsigned_abs()) >> 1) as i32).min(i32::MAX - 2);
                for y in [pivot - 1, pivot, pivot + 1, ONE - 1, ONE, ONE + 1, 5 * ONE, 35 * ONE] {
                    for (limit, dampen) in [(0, ONE), (0, 0), (ONE, 19661), (12 * ONE, 6554)] {
                        let original = [0, sign * y, z];
                        let mut v = original;
                        if let Some(speed) = damp_vertical(&mut v, limit, dampen) {
                            assert_eq!(speed, length3_reference(original));
                            let mut reference = original;
                            if speed > limit {
                                let target = speed - mulq(speed - limit, dampen);
                                reference = original.map(|d| scale_velocity(d, target, speed));
                            }
                            assert_eq!(v, reference);
                        } else {
                            assert_eq!(v, original);
                        }
                    }
                }
            }
        }
        for original in [[1, ONE, 0], [0, i32::MIN, 0], [0, 1234, i32::MIN], [0, i32::MAX, 65535]] {
            let mut v = original;
            assert_eq!(damp_vertical(&mut v, ONE, 19661), None);
            assert_eq!(v, original);
        }
    }

    #[test]
    fn batched_motion_matches_discrete_acceleration_damping_spin_and_coast() {
        for limit in [-1, 0, ONE, 12 * ONE] {
            for spin_speed in [[0; 2], [-90 * ONE, 120 * ONE]] {
                let style = Style {
                    count: 1, force: [[0, -9771], [-20 * ONE; 2], [1771, 0]],
                    motion: MotionKey::Fixture(Motion { spin_speed, spin_range: [0, 15 * ONE], ..DEFAULT_MOTION }),
                    limit, dampen: 19661, ..STYLE
                };
                for run in 1..=MAX_TICKS {
                    let mut pool = Pool::new();
                    spawn_specs(&mut pool, 0, 7, 0, 1, &[EMITTER], &[style]);
                    let p = pool.particles.iter_mut().flatten().next().unwrap();
                    p.angle = 0;
                    let ay = -ONE / 3;
                    p.gradient = (run * 7) as u8;
                    p.velocity = [-ONE, ONE * (run as i32 - 8), ONE / 2];
                    let ax = lerp_reference(style.force[0], p.gradient) / 60;
                    let az = lerp_reference(style.force[2], p.gradient) / 60;
                    let a = [ax, ay, az];
                    let mut v = p.velocity;
                    let mut pos = p.position;
                    let mut moved = [0; 3];
                    let mut speed = 0;
                    for step in 0..run {
                        if step < MAX_STEPS {
                            for j in 0..3 {
                                v[j] += a[j];
                            }
                            speed = length3_reference(v);
                            if limit == 0 && spin_speed == [0; 2] {
                                v = v.map(|x| mulq(x, ONE - style.dampen));
                            } else if limit >= 0 && speed > limit {
                                let q = speed - mulq(speed - limit, style.dampen);
                                v = v.map(|x| scale_velocity(x, q, speed));
                            }
                        }
                        for j in 0..3 {
                            moved[j] += v[j];
                        }
                    }
                    for j in 0..3 {
                        pos[j] += moved[j] / 60;
                    }
                    let spin = lerp_reference(spin_speed, speed_fraction(speed, style.motion().spin_range));
                    let angle = (spin * run as i32 / 60).rem_euclid(360 * ONE);
                    tick_specs_by(&mut pool, 0, &[style], COVER, 0, |_| [0; 4], run);
                    let p = pool.particles.iter().flatten().next().unwrap();
                    if limit >= 0 && (limit, spin_speed) != (0, [0; 2]) && run >= u32::from(DAMPED_AT_ONCE) {
                        // Taken at once, not tick by tick.
                        for j in 0..3 {
                            assert!((p.velocity[j] - v[j]).abs() <= ONE / 2, "{limit} {run}: {:?} against {v:?}", p.velocity);
                            assert!((p.position[j] - pos[j]).abs() <= ONE / 8, "{limit} {run}: {:?} against {pos:?}", p.position);
                        }
                        let turned = (p.angle - angle).rem_euclid(360 * ONE);
                        assert!(turned.min(360 * ONE - turned) <= 2 * ONE, "{limit} {run}: {} against {angle}", p.angle);
                        continue;
                    }
                    assert_eq!((p.velocity, p.position, p.angle), (v, pos, angle), "{limit} {spin_speed:?} {run}");
                }
            }
        }
    }
    #[test]
    fn integer_norm_matches_previous_restoring_algorithm() {
        for v in [
            [0; 3],
            [ONE, 0, 0],
            [-ONE, 0, 0],
            [1, 1, 1],
            [i32::MAX, 0, 0],
            [i32::MIN; 3],
            [i32::MAX, i32::MIN, -1],
            [1234567, -7654321, 987654],
            [-180 * ONE, 300 * ONE, 20 * ONE],
        ] {
            assert_eq!(length3(v), length3_reference(v), "{v:?}");
        }
        let mut rng = 0x12345678u32;
        for _ in 0..20000 {
            let v = core::array::from_fn(|_| {
                rng = NrLcg::step(rng);
                (rng as i32) / 4
            });
            assert_eq!(length3(v), length3_reference(v), "{v:?}");
        }
    }
    #[test]
    fn integer_lerp_matches_previous_wide_division() {
        for pair in [
            [0, 0],
            [ONE, -ONE],
            [-2949120, 32768001],
            [32768001, -2949120],
            [5, -7],
            [1, 0],
            [-600 * ONE, 600 * ONE],
        ] {
            for seed in [0u8, 1, 2, 127, 128, 254, 255] {
                assert_eq!(
                    lerp(pair, seed),
                    lerp_reference(pair, seed),
                    "{pair:?} {seed}"
                );
            }
        }
        let mut rng = 0x9e3779b9u32;
        for _ in 0..50000 {
            let pair = core::array::from_fn(|_| {
                rng = NrLcg::step(rng);
                (rng as i32) / 4
            });
            let seed = (rng >> 24) as u8;
            assert_eq!(
                lerp(pair, seed),
                lerp_reference(pair, seed),
                "{pair:?} {seed}"
            );
        }
    }
    #[test]
    fn speed_fraction_preserves_clamps_truncation_and_wide_fallback() {
        for bounds in [
            [3 * ONE, 12 * ONE],
            [0, ONE],
            [-10 * ONE, 10 * ONE],
            [-1_000_000_000, 1_000_000_000],
        ] {
            for speed in [
                i32::MIN,
                bounds[0],
                bounds[0] + 1,
                0,
                bounds[1] - 1,
                bounds[1],
                i32::MAX,
            ] {
                let expected = ((speed as i64 - bounds[0] as i64) * 255
                    / (bounds[1] as i64 - bounds[0] as i64))
                    .clamp(0, 255) as u8;
                assert_eq!(
                    speed_fraction(speed, bounds),
                    expected,
                    "{speed} {bounds:?}"
                );
            }
        }
        for speed in (0..20 * ONE).step_by(7) {
            let expected =
                ((speed as i64 - 3 * ONE as i64) * 255 / (9 * ONE as i64)).clamp(0, 255) as u8;
            assert_eq!(speed_fraction(speed, [3 * ONE, 12 * ONE]), expected);
        }
    }
    #[test]
    fn velocity_scale_preserves_signed_rounding_and_wide_products() {
        for v in [i32::MIN, -30 * ONE, -100, -1, 0, 1, 100, 30 * ONE, i32::MAX] {
            for scale in [0, 1, 786432, i32::MAX] {
                for speed in [1, 7, ONE, 786432, i32::MAX] {
                    assert_eq!(
                        scale_velocity(v, scale, speed),
                        (v as i64 * scale as i64 / speed as i64) as i32
                    );
                }
            }
        }
    }
    #[test]
    fn narrowed_velocity_division_keeps_signed_extremes_and_general_fallback() {
        let mut seed = 0x218f937au32;
        for i in 0..300000 {
            seed = NrLcg::step(seed);
            let v = seed as i32;
            seed = NrLcg::step(seed);
            let speed = (seed & 0x7fffffff).max(1) as i32;
            seed = NrLcg::step(seed);
            let scale = if i % 4 == 0 {
                seed as i32
            } else {
                (seed % (speed as u32 + 1)) as i32
            };
            assert_eq!(
                scale_velocity(v, scale, speed),
                (v as i64 * scale as i64 / speed as i64) as i32
            );
        }
        for v in [i32::MIN, -65537, -1, 0, 1, 65537, i32::MAX] {
            for speed in [i32::MIN, -65537, -7] {
                for scale in [i32::MIN, -ONE, 0, ONE, i32::MAX] {
                    assert_eq!(
                        scale_velocity(v, scale, speed),
                        (v as i64 * scale as i64 / speed as i64) as i32
                    );
                }
            }
        }
        for v in [i32::MIN, i32::MIN + 1, -65537, -1, 0, 1, 65537, i32::MAX] {
            for speed in [1, 65535, 65536, 65537, i32::MAX] {
                for scale in [0, 1, speed / 2, speed] {
                    assert_eq!(
                        scale_velocity(v, scale, speed),
                        (v as i64 * scale as i64 / speed as i64) as i32
                    );
                }
            }
        }
    }
    #[test]
    fn a_stretched_quad_is_turned_along_its_velocity_and_longer_by_its_speed() {
        let styles = [Style { count: 1, life: [100, 100], ..STYLE }];
        let emitters = [Emitter { style: 0, source_lo: 5, ..EMITTER }];
        let mut pool = Pool::new();
        spawn_specs(&mut pool, 0, 7, 0, 1, &emitters, &styles);
        let p = pool.particles.iter_mut().flatten().next().unwrap();
        let (half, gain) = (ONE / 4, ONE / 20);
        // At rest, or for a style that does not stretch: the plain square.
        p.velocity = [0, 0, 0];
        assert!(stretch_corners(p, gain, half).is_none());
        p.velocity = [ONE * 10, 0, 0];
        assert!(stretch_corners(p, 0, half).is_none());
        // Along +x at speed 10: half + 10 * gain long each way, half wide.
        let long = half + 10 * gain;
        let c = stretch_corners(p, gain, half).unwrap();
        for (corner, expect) in c.iter().zip([[-long, half], [long, half], [-long, -half], [long, -half]]) {
            assert!((corner[0] - expect[0]).abs() <= 2 && (corner[1] - expect[1]).abs() <= 2, "{c:?}");
        }
        // Along +y: the same quad turned a quarter, so the long side is vertical.
        p.velocity = [0, ONE * 10, 0];
        let c = stretch_corners(p, gain, half).unwrap();
        assert!(c[1][1] > c[0][1] && (c[1][0] - c[0][0]).abs() <= 2 && c[1][1] - c[0][1] >= 2 * long - 4);
        // A diagonal flight keeps the width: the sides it spans are `2 * half` and `2 * long`.
        p.velocity = [ONE * 6, ONE * 8, 0];
        let c = stretch_corners(p, gain, half).unwrap();
        let side = |a: [i32; 2], b: [i32; 2]| length3([b[0] - a[0], b[1] - a[1], 0]);
        assert!((side(c[0], c[1]) - 2 * long).abs() <= 8, "{c:?}");
        assert!((side(c[0], c[2]) - 2 * half).abs() <= 8, "{c:?}");
    }
    /// A picture that took longer than `MAX_STEPS` ticks: the particles are as old as the ticks that passed, so a
    /// burst is gone when its lifetime is over however slowly the frames come (Fungus1_07: six grass patches cut
    /// at once, fifteen ticks a frame, and the leaves were still holding the pool when two death puffs asked for it).
    #[test]
    fn a_long_frame_ages_its_particles_by_every_tick_it_stands_for() {
        let styles = [Style { count: 25, life: [78, 96], speed: [3 * ONE, 35 * ONE], limit: ONE, dampen: 19661, ..STYLE }];
        let emitters = [Emitter { style: 0, source_lo: 9, ..EMITTER }];
        let mut pool = Pool::new();
        spawn_specs(&mut pool, 0, 7, 0, 1, &emitters, &styles);
        assert_eq!(pool.active(), 25);
        for _ in 0..5 {
            tick_specs_by(&mut pool, 0, &styles, COVER, 0, |_| [0; 4], 15);
        }
        assert_eq!(pool.active(), 25, "75 ticks: none is 78 old yet");
        for _ in 0..2 {
            tick_specs_by(&mut pool, 0, &styles, COVER, 0, |_| [0; 4], 15);
        }
        assert_eq!(pool.active(), 0, "105 ticks: the longest lived 96");
    }
    /// Past `MAX_STEPS` a particle coasts: with nothing acting on it, one call for sixteen ticks leaves it where
    /// sixteen calls do (it stood still for the last eight before).
    #[test]
    fn a_long_frame_carries_a_free_particle_as_far_as_its_ticks() {
        let styles = [Style { count: 12, life: [200, 400], speed: [3 * ONE, 30 * ONE], ..STYLE }];
        let emitters = [Emitter { style: 0, source_lo: 5, ..EMITTER }];
        let (mut once, mut every) = (Pool::new(), Pool::new());
        for p in [&mut once, &mut every] {
            spawn_specs(p, 0, 7, 0, 1, &emitters, &styles);
        }
        tick_specs_by(&mut once, 0, &styles, COVER, 0, |_| [0; 4], 16);
        for _ in 0..16 {
            tick_specs(&mut every, 0, &styles, COVER, 0, |_| [0; 4]);
        }
        let mut moved = 0;
        for (a, b) in once.particles.iter().zip(&every.particles) {
            if let (Some(a), Some(b)) = (a, b) {
                assert_eq!((a.velocity, a.age), (b.velocity, b.age));
                for j in 0..3 {
                    assert!((a.position[j] - b.position[j]).abs() <= 16, "{a:?} against {b:?}");
                }
                moved += 1;
            }
        }
        assert_eq!(moved, 12);
    }
    #[test]
    fn one_call_for_several_ticks_flies_as_far_as_that_many_calls() {
        // A free flight (no contacts). The velocity follows every tick either way, so it ends the
        // same and the position is the sum of the same steps, divided once. Under a speed limit that
        // is so for two ticks; more are taken at once and stay close.
        curve!(
            FLIGHT = [Sample {
                size: [ONE / 2, ONE],
                alpha: [0, 255],
                spin: [-200 * ONE, 200 * ONE],
            }; 33]
        );
        // The barrels' and the grass's, then the fastest cooked: scene 2's, scene 58's and scene 79's.
        let cases = [([3, 30], 12, 19661), ([120, 120], 0, 13107), ([50, 70], 1, 19661), ([10, 90], 12, 13107)];
        for (steps, (fastest, limit, dampen)) in (2..=MAX_STEPS).flat_map(|n| cases.map(|c| (n, c))) {
            let styles = [Style {
                count: 40,
                life: [200, 400],
                speed: fastest.map(|v| v * ONE),
                force: [[-ONE, ONE], [-86 * ONE, -40 * ONE], [-ONE, ONE]],
                limit: limit * ONE,
                dampen,
                motion: MotionKey::Fixture(Motion {
                    spin_speed: [3 * ONE, 12 * ONE],
                    spin_range: [0, ONE],
                    ..DEFAULT_MOTION
                }),
                samples: FLIGHT,
                ..STYLE
            }];
            let emitters = [Emitter { style: 0, source_lo: 77, ..EMITTER }];
            let (mut once, mut every) = (Pool::new(), Pool::new());
            for p in [&mut once, &mut every] {
                spawn_specs(p, 0, 7, 0, 1, &emitters, &styles);
                for slot in p.particles.iter_mut().flatten().step_by(3) {
                    slot.delay = (slot.delay % 5) + 1;
                }
            }
            let mut worst = [0; 2];
            for round in 0..40i32 {
                tick_specs_by(&mut once, 0, &styles, COVER, 0, |_| [0; 4], steps);
                for _ in 0..steps {
                    tick_specs(&mut every, 0, &styles, COVER, 0, |_| [0; 4]);
                }
                for (a, b) in once.particles.iter().zip(&every.particles) {
                    match (a, b) {
                        (Some(a), Some(b)) => {
                            assert_eq!((a.age, a.delay), (b.age, b.delay));
                            let exact = steps < u32::from(DAMPED_AT_ONCE);
                            for j in 0..3 {
                                let off = (a.velocity[j] - b.velocity[j]).abs();
                                worst[0] = worst[0].max(off);
                                worst[1] = worst[1].max((a.position[j] - b.position[j]).abs());
                                assert!(off <= if exact { 0 } else { 2 * ONE }, "steps {steps} round {round}: {a:?} against {b:?}");
                                assert!(
                                    (a.position[j] - b.position[j]).abs()
                                        <= if exact { steps as i32 * (round + 1) } else { ONE / 2 },
                                    "steps {steps} round {round}: {a:?} against {b:?}"
                                );
                            }
                        }
                        (None, None) => {}
                        _ => panic!("steps {steps} round {round}: one pool lost a particle"),
                    }
                }
                assert_eq!(once.active(), every.active());
            }
            println!("{steps} ticks from {fastest:?} over {limit}: velocity {:.3}, position {:.3}", worst[0] as f32 / 65536., worst[1] as f32 / 65536.);
        }
    }
    #[test]
    fn optimized_full_pool_flight_matches_naive_every_tick() {
        flight_matches_naive(0, false);
    }
    #[test]
    fn rooms_beyond_edge_scratch_cache_the_prefix_and_stream_the_tail() {
        flight_matches_naive(EDGE_SCRATCH - 3, false);
        flight_matches_naive(EDGE_SCRATCH, false);
        flight_matches_naive(EDGE_SCRATCH + 1, false);
    }
    #[test]
    fn precomputed_shape_tracks_preserve_full_trajectories_and_draw_fields() {
        flight_matches_naive(0, true);
        flight_matches_naive(EDGE_SCRATCH, true);
    }
    #[test]
    fn partial_sweep_batches_keep_global_track_indices_and_contacts() {
        flight_in_batches::<137>(EDGE_SCRATCH + 1, true);
    }
    fn flight_matches_naive(padding: usize, cached: bool) {
        flight_in_batches::<{ super::SWEEPS }>(padding, cached);
    }
    fn flight_in_batches<const BATCH: usize>(padding: usize, cached: bool) {
        curve!(
            SPIN_CURVE = [Sample {
                size: [ONE / 2, ONE],
                alpha: [0, 255],
                spin: [-200 * ONE, 200 * ONE],
            }; 33]
        );
        // The four styles author one particle more than the pool holds, so the
        // flight still runs against a full pool with exactly one drop.
        let styles = [
            Style {
                count: 88,
                life: [120, 600],
                speed: [3 * ONE, 30 * ONE],
                force: [[0, 0], [-86 * ONE, -82 * ONE], [0, 0]],
                motion: MotionKey::Fixture(Motion {
                    velocity: [[0, 0], [0, 30 * ONE], [0, 0]],
                    spin_speed: [3 * ONE, 12 * ONE],
                    spin_range: [0, ONE],
                    kill_speed: ONE,
                    radius_scale: 41288,
                    ..DEFAULT_MOTION
                }),
                limit: 12 * ONE,
                dampen: 19661,
                collision: true,
                splash: 0,
                samples: SPIN_CURVE,
                ..STYLE
            },
            Style {
                count: 271,
                rate: 150 * ONE,
                life: [36, 60],
                shape: 5,
                speed: [0, ONE],
                size: [ONE / 2, 2 * ONE],
                force: [[0, 0], [-4 * ONE, -ONE], [0, 0]],
                ..STYLE
            },
            Style {
                count: 42,
                life: [60, 480],
                speed: [5 * ONE, 25 * ONE],
                force: [[-ONE, ONE], [-50 * ONE, -40 * ONE], [-ONE, ONE]],
                limit: 0,
                dampen: 3932,
                collision: true,
                motion: MotionKey::Fixture(Motion {
                    life_loss: 19661,
                    kill_speed: ONE,
                    radius_scale: 41288,
                    ..DEFAULT_MOTION
                }),
                splash: 0,
                samples: SPIN_CURVE,
                ..STYLE
            },
            Style {
                count: 88,
                life: [600, 600],
                speed: [3 * ONE, 15 * ONE],
                force: [[0, 0], [-60 * ONE, -40 * ONE], [0, 0]],
                collision: true,
                motion: MotionKey::Fixture(Motion {
                    kill_speed: 0,
                    ..DEFAULT_MOTION
                }),
                ..STYLE
            },
        ];
        let emitters = core::array::from_fn::<_, 4, _>(|i| Emitter {
            style: i as u8,
            source_lo: 3860 + i as u16,
            origin: [i as i32 * ONE, 3 * ONE, 0],
            ..EMITTER
        });
        // Include both orientations of slopes, floor, ceiling and wall.
        let edges = [
            [-20 * ONE, 0, 20 * ONE, 0],
            [6 * ONE, -ONE, 6 * ONE, 10 * ONE],
            [-6 * ONE, 10 * ONE, -6 * ONE, -ONE],
            [-20 * ONE, 8 * ONE, 20 * ONE, 8 * ONE],
            [4 * ONE, 0, 8 * ONE, 2 * ONE],
            [0, 0, -4 * ONE, 2 * ONE],
        ];
        let (mut fast, mut reference) = (Pool::new(), Pool::new());
        for p in [&mut fast, &mut reference] {
            spawn_specs(p, 0, 7, 0, 1, &emitters, &styles);
        }
        assert_eq!(fast.active(), super::super::CAPACITY);
        assert_eq!(fast.dropped, 1);
        // Force contact cases as well as random flight, and canonicalize a360-degree spawn.
        for p in [&mut fast, &mut reference] {
            for (i, v) in [
                [0, -30 * ONE, 0],
                [30 * ONE, 0, 0],
                [-30 * ONE, 0, 0],
                [0, 30 * ONE, 0],
            ]
            .into_iter()
            .enumerate()
            {
                let q = p.particles[i].as_mut().unwrap();
                q.position = [0, 3 * ONE, 0];
                q.velocity = v;
                q.angle = 360 * ONE;
            }
        }
        // Build exact immutable phase values once for this synthetic fixture.
        // Only this synthetic test still needs the retired track IDs.
        let mut track_ids = [0u16; super::super::CAPACITY];
        let mut tracks = Vec::new();
        if cached {
            for (i, p) in fast.particles.iter().enumerate() {
                if let Some(p) = p {
                    let s = &styles[(p.kind - 2) as usize];
                    let mut valid = true;
                    let track = core::array::from_fn(|phase| {
                        let sample = s.samples.at(phase);
                        let half = mulq(p.size, lerp_reference(sample.size, p.gradient)) / 2;
                        let radius = mulq(half, s.motion().radius_scale);
                        let spin = lerp_reference(sample.spin, p.gradient);
                        let alpha = lerp_reference(sample.alpha.map(i32::from), p.gradient);
                        let level = ((alpha * 3 + 127) / 255).clamp(0, 3);
                        if !(0..=65535).contains(&half)
                            || !(0..=65535).contains(&radius)
                            || !(-(1 << 25)..(1 << 25)).contains(&spin)
                        {
                            valid = false;
                        }
                        [
                            (half as u32 & 65535) | ((radius as u32 & 65535) << 16),
                            (spin as u32 & 0x3ffffff) | ((level as u32) << 26),
                        ]
                    });
                    if valid {
                        track_ids[i] = tracks.len() as u16 + 1;
                        tracks.push(track);
                    }
                }
            }
        }
        if cached {
            assert!(
                tracks.len() > 100,
                "cached trajectory must exercise the packed path"
            );
        }
        for tick in 0..650 {
            let coverage = if (70..100).contains(&tick) {
                [-2 * ONE, -ONE, 2 * ONE, ONE]
            } else {
                COVER
            };
            let edge = |i| {
                if i >= edges.len() || (tick >= 140 && i == 0) {
                    [0; 4]
                } else {
                    edges[i]
                }
            };
            // Empty entries must not take slots. A long run of nearby edges
            // fills the filtered cache and tests the streamed tail instead.
            let filler = if padding > EDGE_SCRATCH { [-10 * ONE, 0, 10 * ONE, 0] } else { [0; 4] };
            let cached = core::array::from_fn::<_, 6, _>(edge);
            let prefix_reads = core::cell::Cell::new(0);
            let scene = if tick % 53 == 0 { 1 } else { 0 };
            tick_specs_with_tracks::<BATCH>(
                &mut fast,
                scene,
                &styles,
                coverage,
                edges.len() + padding,
                |i| {
                    if padding <= EDGE_SCRATCH || i < EDGE_SCRATCH {
                        prefix_reads.set(prefix_reads.get() + 1);
                    }
                    if i < padding { filler } else { cached[i - padding] }
                },
                &track_ids,
                &tracks,
                1,
                &mut Scratch::new(),
            );
            let limit = if padding <= EDGE_SCRATCH { padding + edges.len() } else { EDGE_SCRATCH };
            let batches = super::super::CAPACITY.div_ceil(BATCH);
            assert!(prefix_reads.get() <= limit * batches, "redundant prefix at tick {tick}");
            tick_reference(
                &mut reference,
                scene,
                &styles,
                coverage,
                edges.len() + padding,
                |i| if i < padding { filler } else { edge(i - padding) },
            );
            assert_eq!(
                format!("{:?}", fast.particles),
                format!("{:?}", reference.particles),
                "tick{tick}"
            );
            for (i, slot) in fast.particles.iter().enumerate() {
                if let Some(p) = slot {
                    let s = &styles[(p.kind - 2) as usize];
                    let words = cached_frame(track_ids[i], phase(p), &tracks);
                    assert_eq!(draw_shape(p, s, words), draw_shape(p, s, None));
                    assert_eq!(tick_shape(p, s, words), tick_shape(p, s, None));
                    let half = draw_shape(p, s, words).0;
                    super::super::perspective::assert_vertices(
                        p.position,
                        p.angle,
                        half * 2,
                        (tick * 7919, -tick * 3571),
                    );
                }
            }
            assert_eq!(
                (fast.spawned, fast.dropped, fast.drawn),
                (reference.spawned, reference.dropped, reference.drawn)
            );
        }
        assert_eq!(fast.active(), 0);
    }
    #[test]
    fn cached_sweeps_preserve_sparse_pending_slots_and_age_varying_curves() {
        const fn curve() -> [Sample; 33] {
            let mut out = [Sample {
                size: [ONE; 2],
                alpha: [255; 2],
                spin: [0; 2],
            }; 33];
            let mut i = 0;
            while i < 33 {
                out[i].size = [ONE / 4 + i as i32 * 1577, 2 * ONE - i as i32 * 1139];
                i += 1;
            }
            out
        }
        curve!(CURVE = curve());
        // One emitter fills every slot, so the loop below can rewrite them all.
        let styles = [
            Style {
                count: super::super::CAPACITY as u16,
                life: [60; 2],
                speed: [ONE, 10 * ONE],
                collision: true,
                force: [[0; 2]; 3],
                motion: MotionKey::Fixture(Motion {
                    radius_scale: 41288,
                    ..DEFAULT_MOTION
                }),
                splash: 0,
                samples: CURVE,
                ..STYLE
            },
            Style {
                collision: false,
                ..STYLE
            },
        ];
        let (mut fast, mut reference) = (Pool::new(), Pool::new());
        for pool in [&mut fast, &mut reference] {
            spawn_specs(pool, 0, 7, 0, 1, &[EMITTER], &styles);
            for (i, slot) in pool.particles.iter_mut().enumerate() {
                let p = slot.as_mut().unwrap();
                p.age = (i % 60) as u16;
                p.delay = (i % 7) as u8;
                p.scene = if i % 11 == 0 { 1 } else { 0 };
                p.kind = if i % 5 == 0 { 3 } else { 2 };
                p.position = [
                    if i % 13 == 0 {
                        101 * ONE
                    } else {
                        (i as i32 % 9 - 4) * ONE
                    },
                    ONE / 2,
                    0,
                ];
                p.velocity = [(i as i32 - 64) * 1577, -3 * ONE, i as i32 * 19];
            }
        }
        for tick in 0..75 {
            let edges = [[-20 * ONE, 0, 20 * ONE, 0], [3 * ONE, 0, 3 * ONE, 5 * ONE]];
            tick_specs(&mut fast, 0, &styles, COVER, edges.len(), |i| edges[i]);
            tick_reference(&mut reference, 0, &styles, COVER, edges.len(), |i| edges[i]);
            assert_eq!(
                format!("{:?}", fast.particles),
                format!("{:?}", reference.particles),
                "tick{tick}"
            );
            assert_eq!(fast.active(), reference.active());
        }
    }
    #[test]
    fn symmetric_corners_preserve_each_truncated_product() {
        let mut pool = Pool::new();
        spawn_specs(&mut pool, 0, 7, 0, 1, &[EMITTER], &[STYLE]);
        let p = pool.particles.iter_mut().flatten().next().unwrap();
        let mut rng = 7;
        for degree in -360..=360 {
            for half in [0, 1, 511, ONE / 3, ONE, 5 * ONE + 17] {
                rng = NrLcg::step(rng);
                let angle = degree * ONE + ((rng >> 16) as i32);
                let rotation = crate::world::debris::Rotation::new(angle);
                let reference =
                    [[-half, half], [half, half], [-half, -half], [half, -half]].map(|q| rotation.apply(q));
                assert_eq!(square_corners(half, angle), reference);
                p.velocity = [rng as i32 / 1024, NrLcg::step(rng) as i32 / 1024, 0];
                let gain = ONE / 7;
                let Some(stretched) = stretch_corners(p, gain, half) else { continue };
                let speed = length3(p.velocity);
                let ux = hk_sim::fixed::mul_div_i32(p.velocity[0], ONE, speed);
                let uy = hk_sim::fixed::mul_div_i32(p.velocity[1], ONE, speed);
                let long = half + mulq(speed, gain);
                let reference = [[-long, half], [long, half], [-long, -half], [long, -half]]
                    .map(|[a, b]| [mulq(ux, a) - mulq(uy, b), mulq(uy, a) + mulq(ux, b)]);
                assert_eq!(stretched, reference);
            }
        }
    }
    #[test]
    fn barrel_bursts_keep_all_source_counts() {
        // Keep the original lifetimes and emission rates. This isolates
        // occupancy from art and assumes equal flight times to a flat floor.
        let styles = [
            Style { count: 7, life: [54, 72], rate: 70 * ONE, ..STYLE },
            Style { count: 80, life: [30; 2], rate: 400 * ONE, ..STYLE },
            Style { count: 1, life: [21; 2], rate: 10000 * ONE, ..STYLE },
        ];
        let emitters = [EMITTER, Emitter { style: 1, ..EMITTER }, Emitter { style: 2, ..EMITTER }];
        for gap in [Some(15), Some(12), Some(9), None] {
            let mut summon = hk_sim::false_knight::Summon::new(11);
            summon.summon(8);
            let mut pool = Pool::new();
            let mut peak = 0;
            for tick in 0..210 {
                let hit = match gap {
                    Some(g) => tick % g == 0 && tick / g < 8,
                    None => summon.tick().is_some(),
                };
                if hit {
                    let salt = pool.spawned;
                    spawn_specs_salted(&mut pool, 0, 7, &emitters, &styles, [0; 2], salt);
                    peak = peak.max(pool.active());
                }
                tick_specs(&mut pool, 0, &styles, COVER, 0, |_| [0; 4]);
            }
            println!("gap {gap:?} peak {peak} dropped {}", pool.dropped);
            assert_eq!(pool.active(), 0);
            assert_eq!((pool.spawned, pool.dropped), (8 * 88, 0));
        }
    }

    #[test]
    fn overlapping_grass_bursts_keep_authored_lifetimes_and_motion() {
        // Scene 51, style 17. Each patch owns an independent burst. Stretch the
        // overlap with two simultaneous 50-particle effects from nearby enemies.
        let grass = Style {
            count: 25,
            life: [78, 96],
            speed: [3 * ONE, 35 * ONE],
            size: [19661, 26214],
            rotation: [0, 23592959],
            rate: 250 * ONE,
            radius: 48497,
            arc: 0,
            force: [[0, 0], [-8 * ONE, -4 * ONE], [0, 1771]],
            limit: ONE,
            dampen: 19661,
            motion: MotionKey::Fixture(Motion {
                spin_speed: [200 * ONE; 2],
                ..DEFAULT_MOTION
            }),
            ..STYLE
        };
        let styles = [grass, Style { count: 50, ..STYLE }];
        let (mut fast, mut reference) = (Pool::new(), Pool::new());
        for pool in [&mut fast, &mut reference] {
            for patch in 0..8 {
                let emitter = Emitter {
                    style: u8::from(patch >= 6),
                    origin: [patch * ONE, 3 * ONE, 0],
                    ..EMITTER
                };
                spawn_specs(pool, 0, 7, 0, 1, &[emitter], &styles);
            }
            assert_eq!((pool.active(), pool.dropped), (250, 0));
        }
        for tick in 0..105 {
            tick_specs(&mut fast, 0, &styles, COVER, 0, |_| [0; 4]);
            tick_reference(&mut reference, 0, &styles, COVER, 0, |_| [0; 4]);
            assert_eq!(
                format!("{:?}", fast.particles),
                format!("{:?}", reference.particles),
                "tick {tick}"
            );
            if tick == 70 {
                assert_eq!(fast.active(), 150);
            }
        }
        assert_eq!(fast.active(), 0);
    }
    #[test]
    fn detached_acid_steam_keeps_authored_timing_and_its_own_tint() {
        use super::super::acid::{BATCH, CLOUDS, DELAYS, VAPOUR, VAPOUR_TAIL};
        let style = Style {
            count: BATCH as u16, life: [36; 2], rate: 60 * ONE,
            colors: [[105, 74, 51], [79, 60, 40]], splash: ACID_RAMP, ..STYLE
        };
        let mut pool = Pool::new();
        for owner in [VAPOUR, VAPOUR_TAIL] {
            let e = Emitter { owner: owner as u16, ..EMITTER };
            spawn_emitters(&mut pool, 0, owner, Direction::Fixed(90 * ONE),
                &[e], &[style], [ONE, ONE], owner as u32);
        }
        assert_eq!((pool.active(), pool.dropped), (324, 0));
        for (slot, delay) in pool.particles.iter().zip(DELAYS) {
            assert_eq!(slot.unwrap().delay, delay);
        }
        assert_eq!(CLOUDS.iter().map(|n| (n & 15) as usize).sum::<usize>(), 241);
        assert_eq!(CLOUDS.iter().map(|n| (n >> 4) as usize).sum::<usize>(), 256);
        assert_eq!(particle_rgb(&style, 0, 0, 0), [23, 42, 23]);
        assert_eq!(particle_rgb(&style, 0, 32, 255), [29, 73, 57]);
        for _ in 0..216 {
            tick_specs(&mut pool, 0, &[style], COVER, 0, |_| [0; 4]);
        }
        assert_eq!(pool.active(), 0);
    }

    #[test]
    fn gulka_steam_interpolates_both_color_keys_with_the_alpha_gradient() {
        let colors = [[105, 74, 51], [79, 60, 40]];
        let s = Style { splash: WHITE_RAMP, colors, ..STYLE };
        assert!(!s.lands() && !s.flies_free());
        assert_eq!(particle_rgb(&s, 33, 0, 0), colors[0]);
        assert_eq!(particle_rgb(&s, 33, 32, 0), colors[1]);
        assert_eq!(particle_rgb(&s, 33, 16, 0), [92, 67, 46]);
        for frame in 0..=32 {
            assert_eq!(particle_rgb(&s, 33, frame, 255), [128, 128, 128]);
            let plain = Style { colors, ..STYLE };
            assert_eq!(particle_rgb(&plain, 33, frame, 255), tint_rgb(&plain, 33));
        }
    }

    #[test]
    fn only_the_foreground_bit_selects_the_pass_for_every_tint_mode() {
        for flags in 0..=255 {
            for colors in [[[52; 3]; 2], [[31; 3], [220; 3]]] {
                let s = Style { flags, colors, ..STYLE };
                let mut rng = 4919;
                let tint = sample_tint(&s, &mut rng);
                assert_eq!(tint[2] != 0, flags & FRONT != 0);
            }
        }
    }

    #[test]
    fn fling_count_and_world_box_are_independent_of_the_launch_direction() {
        for (count, variation, half) in [(50, 0, ONE), (10, 2, ONE + ONE / 2), (23, 7, 0)] {
            let styles = [Style {
                count,
                flags: variation << 4,
                shape: 11,
                shape_scale: [half, half, 0],
                speed: [5 * ONE; 2],
                arc: 0,
                ..STYLE
            }];
            let mut seen = 0u32;
            let mut min = [i32::MAX; 2];
            let mut max = [i32::MIN; 2];
            for salt in 0..128u32 {
                let mut pool = Pool::new();
                spawn_emitters(&mut pool, 0, 7, Direction::Fixed(0), &[EMITTER], &styles, [ONE, -ONE], salt.wrapping_mul(0x9e37_79b9));
                let n = pool.active() as u16;
                assert!((count - u16::from(variation)..=count).contains(&n));
                seen |= 1 << (count - n);
                for p in pool.particles.iter().flatten() {
                    assert_eq!(p.position[2], 0);
                    for (j, v) in [p.position[0] - ONE, p.position[1] - 2 * ONE].into_iter().enumerate() {
                        assert!(v.abs() <= half);
                        min[j] = min[j].min(v);
                        max[j] = max[j].max(v);
                    }
                }
            }
            assert_eq!(seen, (2 << variation) - 1);
            for j in 0..2 {
                assert!(min[j] <= -half * 9 / 10 && max[j] >= half * 9 / 10);
            }
        }
    }

    #[test]
    fn packed_start_colour_preserves_all_channels_and_stream_position() {
        for (colors, start_alpha) in [
            ([[128; 3]; 2], [255, 255]),
            ([[88, 93, 106]; 2], [83, 255]),
            ([[52, 23, 12], [85, 44, 18]], [255, 221]),
            ([[255, 8, 97], [8, 0, 255]], [255; 2]),
        ] {
            let s = Style { colors, start_alpha, ..STYLE };
            let mut rng = 92;
            for _ in 0..2048 {
                let mut reference = rng;
                let fraction = if colors[0] == colors[1] && start_alpha[0] == start_alpha[1] {
                    0
                } else {
                    (super::super::random(&mut reference) >> 24) as u8
                };
                let [tint, alpha, _] = sample_tint(&s, &mut rng);
                assert_eq!(rng, reference);
                let expected = core::array::from_fn(|j| {
                    lerp([colors[0][j] as i32, colors[1][j] as i32], fraction) as u8
                });
                assert_eq!(tint_rgb(&s, tint), expected);
                assert_eq!(alpha, lerp(start_alpha.map(i32::from), fraction) as u8);
            }
        }
    }

    #[test]
    fn projection_matches_carry_borrow_and_wrapped_camera_deltas() {
        let mut state = 7283u32;
        let mut word = || {
            state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            state as i32
        };
        for i in 0..20_000 {
            let (x, y) = (word(), word());
            let camera = (word(), word());
            let a = [word() >> 10, word() >> 10];
            let b = if i & 1 == 0 { [a[1], -a[0]] } else { [word() >> 10, word() >> 10] };
            let offsets = [a, b, [-b[0], -b[1]], [-a[0], -a[1]]];
            let scale = 1 + (word() & 0x1f_ffff);
            let expected = offsets.map(|v| (
                160 + Wide::of(x).plus(v[0]).sub_w(Wide::of(camera.0)).times(scale).shr_i32(28),
                120 - Wide::of(y).plus(v[1]).sub_w(Wide::of(camera.1)).times(scale).shr_i32(28),
            ));
            assert_eq!(project_corners([x, y, 0], camera, offsets, scale), expected);
        }
    }

    #[test]
    fn opposite_vertices_preserve_the_full_projection_before_floor() {
        for angle in (0..360).step_by(11) {
            for (x, y) in [(0, 0), (-1, 1), (ONE * 85 + 1, -31 * ONE + 3), (i32::MAX, i32::MIN)] {
                let camera = (-13 * ONE + 5, 71 * ONE - 17);
                let offsets = square_corners(43_019, angle * ONE + 854);
                for scale in [1, 60_693, 1_025_987] {
                    let expected = offsets.map(|v| (
                        160 + Wide::of(x).plus(v[0]).sub_w(Wide::of(camera.0)).times(scale).shr_i32(28),
                        120 - Wide::of(y).plus(v[1]).sub_w(Wide::of(camera.1)).times(scale).shr_i32(28),
                    ));
                    assert_eq!(project_corners([x, y, 0], camera, offsets, scale), expected);
                }
            }
        }
    }

    #[test]
    fn authored_count_capacity_and_owner_are_distinct_from_pool_limit() {
        // Sixteen 30-particle bursts fit. The next loses all but eight.
        let mut p = Pool::new();
        spawn_specs(&mut p, 0, 8, 0, 1, &[EMITTER], &[STYLE]);
        assert_eq!(p.active(), 0);
        for _ in 0..16 {
            spawn_specs(&mut p, 0, 7, 0, 1, &[EMITTER], &[STYLE]);
        }
        assert_eq!(p.active(), 480);
        spawn_specs(&mut p, 0, 7, 0, 1, &[EMITTER], &[STYLE]);
        assert_eq!(p.active(), 488);
        assert_eq!(p.spawned, 488);
        assert_eq!(p.dropped, 22);
        assert!(p
            .particles
            .iter()
            .flatten()
            .all(|p| p.delay == 0 && p.kind == 2 && p.cell < 4));
    }
    #[test]
    fn long_source_lifetime_and_scene_changes_do_not_restart_or_truncate() {
        let s = Style {
            life: [600; 2],
            count: 1,
            ..STYLE
        };
        let mut p = Pool::new();
        spawn_specs(&mut p, 0, 7, 0, 1, &[EMITTER], &[s]);
        let cell = p.particles[0].unwrap().cell;
        for _ in 0..300 {
            tick_specs(&mut p, 0, &[s], COVER, 0, |_| [0; 4]);
        }
        assert_eq!(p.particles[0].unwrap().age, 300);
        assert_eq!(p.particles[0].unwrap().cell, cell);
        tick_specs(&mut p, 1, &[s], COVER, 0, |_| [0; 4]);
        assert_eq!(p.particles[0].unwrap().age, 300);
        p.clear_scene(1);
        assert_eq!(p.active(), 1);
        for _ in 0..300 {
            tick_specs(&mut p, 0, &[s], COVER, 0, |_| [0; 4]);
        }
        assert_eq!(p.active(), 0);
    }
    #[test]
    fn deterministic_force_collision_and_removed_floor_change_flight() {
        let s = Style {
            count: 1,
            force: [[0, 0], [-60 * ONE; 2], [0, 0]],
            collision: true,
            life: [600; 2],
            ..STYLE
        };
        let (mut floor, mut missing) = (Pool::new(), Pool::new());
        for p in [&mut floor, &mut missing] {
            spawn_specs(p, 0, 7, 0, 1, &[EMITTER], &[s]);
        }
        for _ in 0..60 {
            tick_specs(&mut floor, 0, &[s], COVER, 1, |_| {
                [-10 * ONE, 0, 10 * ONE, 0]
            });
            tick_specs(&mut missing, 0, &[s], COVER, 1, |_| [0; 4]);
        }
        assert!(floor.particles[0].unwrap().position[1] >= ONE / 2);
        assert!(missing.particles[0].unwrap().position[1] < 0);
        let last = floor.particles[0].unwrap().position[1];
        for _ in 0..60 {
            tick_specs(&mut floor, 0, &[s], COVER, 0, |_| [0; 4]);
        }
        assert!(floor.particles[0].unwrap().position[1] < last);
    }
    #[test]
    fn splat_plays_all_seven_frames_for_three_ticks_each() {
        let clip = Style { frames: &[[0; 3]; 7], flags: ANIMATED, ..STYLE };
        let life = super::super::NonZeroU16::new(21).unwrap();
        for t in 0..21 {
            assert_eq!(clip.draw_cell(5, t, life), usize::from(t / 3));
        }
        assert_eq!(clip.draw_cell(5, 21, life), 6);
        assert_eq!(STYLE.draw_cell(2, 0, life), 2);
    }

    #[test]
    fn glob_one_shots_use_clip_ticks_then_hold_their_last_pose() {
        let glob = Style {
            flags: BOTTOM_ONLY,
            splash: 100 | 7 << 8 | 4 << 12,
            frames: &[[0; 3]; 15],
            ..STYLE
        };
        for age in 0..240u16 {
            assert_eq!(glob.pose_cell(0, age), usize::from(age.min(18) / 3), "fall tick {age}");
            assert_eq!(glob.pose_cell(7, age), 7 + usize::from(age.min(35) / 5), "land tick {age}");
            let other = Style { flags: 0, ..glob };
            assert_eq!(other.pose_cell(0, age), 0);
            assert_eq!(other.pose_cell(7, age), 7);
        }
    }

    #[test]
    fn glob_slides_off_walls_and_ceilings_then_settles_on_either_floor_winding() {
        let glob = Style {
            count: 1,
            life: [200; 2],
            force: [[0; 2], [-60 * ONE; 2], [0; 2]],
            collision: true,
            flags: BOTTOM_ONLY,
            motion: MotionKey::Fixture(Motion {
                bounce: 0,
                collision_dampen: 0,
                ..DEFAULT_MOTION
            }),
            splash: 100 | 1 << 8 | 4 << 12,
            ..STYLE
        };
        let wall = [ONE, -4 * ONE, ONE, 4 * ONE];
        let ceiling = [-4 * ONE, ONE, 4 * ONE, ONE];
        let floor = [-4 * ONE, -ONE, 4 * ONE, -ONE];
        let reverse = [floor[2], floor[3], floor[0], floor[1]];
        for (obstacle, velocity) in [
            (wall, [40 * ONE, 0, 0]),
            (ceiling, [0, 40 * ONE, 0]),
        ] {
            for ground in [floor, reverse] {
                let mut pool = Pool::new();
                spawn_specs(&mut pool, 0, 7, 0, 1, &[EMITTER], &[glob]);
                let p = pool.particles[0].as_mut().unwrap();
                p.position = [0; 3];
                p.velocity = velocity;
                tick_specs(&mut pool, 0, &[glob], COVER, 1, |_| obstacle);
                let p = pool.particles[0].unwrap();
                assert_eq!(p.cell, 0, "a side or top impact is not a landing");
                assert_eq!((p.color[2] & LANDED, p.age, p.life.get()), (0, 1, 200));
                for _ in 0..15 {
                    tick_specs(&mut pool, 0, &[glob], COVER, 2, |i| [obstacle, ground][i]);
                    if pool.particles[0].unwrap().cell == 1 {
                        break;
                    }
                }
                let p = pool.particles[0].unwrap();
                assert_eq!((p.cell, p.angle, p.age, p.life.get()), (1, 0, 0, 100));
                assert_eq!((p.velocity, p.color[2] & LANDED), ([0; 3], LANDED));
            }
            let spatter = Style { flags: 0, ..glob };
            let mut pool = Pool::new();
            spawn_specs(&mut pool, 0, 7, 0, 1, &[EMITTER], &[spatter]);
            let p = pool.particles[0].as_mut().unwrap();
            p.position = [0; 3];
            p.velocity = velocity;
            tick_specs(&mut pool, 0, &[spatter], COVER, 1, |_| obstacle);
            assert_eq!(pool.particles[0].unwrap().cell, 1, "other splashes still stick");
        }
        for corner in [[wall, floor], [floor, wall]] {
            let mut pool = Pool::new();
            spawn_specs(&mut pool, 0, 7, 0, 1, &[EMITTER], &[glob]);
            let p = pool.particles[0].as_mut().unwrap();
            p.position = [0; 3];
            p.velocity = [40 * ONE, -40 * ONE, 0];
            tick_specs(&mut pool, 0, &[glob], COVER, 2, |i| corner[i]);
            let p = pool.particles[0].unwrap();
            assert_eq!((p.cell, p.angle), (1, 0), "floor at wall corner");
        }
    }

    #[test]
    fn a_landing_particle_stops_and_turns_into_its_splash() {
        // Splash: 12 ticks, frame 1, drawn at one and a half times its size.
        let s = Style {
            count: 1,
            force: [[0, 0], [-60 * ONE; 2], [0, 0]],
            collision: true,
            life: [600; 2],
            splash: 12 | 1 << 8 | 6 << 12,
            ..STYLE
        };
        let mut pool = Pool::new();
        spawn_specs(&mut pool, 0, 7, 0, 1, &[EMITTER], &[s]);
        assert_eq!(pool.particles[0].unwrap().cell, 0, "flies its first frame");
        let mut landed = None;
        for tick in 0..120 {
            tick_specs(&mut pool, 0, &[s], COVER, 1, |_| [-10 * ONE, 0, 10 * ONE, 0]);
            let Some(p) = pool.particles[0] else {
                break;
            };
            if p.cell != 0 && landed.is_none() {
                landed = Some(tick);
                assert_eq!(p.velocity, [0; 3]);
                assert_ne!(p.color[2] & LANDED, 0);
                assert_eq!(p.size, ONE * 3 / 2);
                assert_eq!((p.age, p.life.get()), (0, 12));
                assert_eq!(p.angle, 0, "floor: upright");
            }
        }
        assert!(landed.is_some(), "it lands");
        let at = pool.particles[0];
        assert!(at.is_none(), "the splash is over after its 12 ticks");
    }
    #[test]
    fn cached_active_count_tracks_mixed_families_scenes_delays_drops_and_reuse() {
        use super::super::{Bank, EmitterSpec, Sample as LegacySample, Style as LegacyStyle};
        static CURVES: [LegacySample; 65] = [LegacySample {
            size: ONE,
            alpha: [255; 2],
        }; 65];
        // The first 245 fit; the next 105 straddle the aggregate limit.
        static LEGACY: [LegacyStyle; 2] = [LegacyStyle {
            life: [3; 2],
            speed: [0; 2],
            size: [ONE; 2],
            force: [0; 2],
            dampen: 0,
            rotation: 0,
            count: 70,
            duration: 6,
            uv_scale: ONE,
            colors: [[128; 3]; 2],
            curves: &CURVES,
        }; 2];
        let bank = Bank {
            frames: [&[], &[]],
            styles: &LEGACY,
            death_offset: [0; 3],
        };
        let source = EmitterSpec {
            state: 0,
            source: 13,
            origin: [0; 3],
            basis: [[ONE, 0, 0], [0, ONE, 0], [0, 0, ONE]],
            direction: [0, 0, ONE],
        };
        let style = Style {
            count: 70,
            life: [3; 2],
            rate: 60 * ONE,
            ..STYLE
        };
        let scan = |p: &Pool| {
            assert_eq!(p.active(), p.particles.iter().flatten().count());
            assert!(p.active() <= super::super::CAPACITY);
        };
        let mut pool = Pool::new();
        scan(&pool);
        pool.spawn_grass(0, source, bank);
        scan(&pool);
        spawn_specs(
            &mut pool,
            1,
            7,
            0,
            1,
            &[Emitter {
                scene: 1,
                ..EMITTER
            }],
            &[style],
        );
        scan(&pool);
        spawn_specs(
            &mut pool,
            0,
            7,
            0,
            1,
            &[EMITTER],
            &[Style {
                count: 105,
                ..style
            }],
        );
        scan(&pool);
        assert_eq!((pool.active(), pool.spawned, pool.dropped), (245, 245, 0));
        spawn_specs(
            &mut pool,
            0,
            7,
            0,
            1,
            &[EMITTER],
            &[Style {
                count: 105,
                ..style
            }],
        );
        scan(&pool);
        assert_eq!((pool.active(), pool.spawned, pool.dropped), (350, 350, 0));
        spawn_specs(&mut pool, 0, 7, 0, 1, &[EMITTER], &[Style { count: 184, ..style }]);
        scan(&pool);
        assert_eq!((pool.active(), pool.spawned, pool.dropped), (488, 488, 46));
        assert!(pool.particles.iter().flatten().any(|p| p.delay > 0));
        pool.clear_scene(2);
        scan(&pool);
        assert_eq!(pool.active(), 488);
        pool.tick(0, None);
        scan(&pool);
        assert_eq!(pool.active(), 488);
        for tick in 0..72 {
            pool.tick(0, Some(bank));
            scan(&pool);
            pool.tick(2, Some(bank));
            scan(&pool);
            for scene in [0, 1] {
                tick_specs(&mut pool, scene, &[style], COVER, 0, |_| [0; 4]);
                scan(&pool);
            }
            if tick == 2 {
                pool.clear_scene(1);
                scan(&pool);
                let count = pool.active();
                pool.clear_scene(1);
                scan(&pool);
                assert_eq!(pool.active(), count);
            }
            if tick == 8 {
                pool.spawn_death(2, 17, [0; 3], bank);
                scan(&pool);
            }
            if tick == 10 {
                pool.clear_scene(0);
                scan(&pool);
            }
        }
        assert_eq!((pool.active(), pool.spawned, pool.dropped), (0, 558, 46));
    }
    #[test]
    fn collision_kill_and_life_loss_remove_exactly_one_cached_slot() {
        for life_loss in [0, ONE] {
            let mut pool = Pool::new();
            let style = Style {
                count: 1,
                life: [60; 2],
                size: [ONE; 2],
                speed: [0; 2],
                force: [[0; 2]; 3],
                collision: true,
                motion: MotionKey::Fixture(Motion {
                    kill_speed: if life_loss == 0 { i32::MAX } else { 0 },
                    life_loss,
                    radius_scale: ONE,
                    ..DEFAULT_MOTION
                }),
                splash: 0,
                ..STYLE
            };
            spawn_specs(&mut pool, 0, 7, 0, 1, &[EMITTER], &[style]);
            assert_eq!(pool.active(), 1);
            let p = pool.particles[0].as_mut().unwrap();
            p.delay = 0;
            p.position = [0, ONE / 2 + 1, 0];
            p.velocity = [0, -60 * ONE, 0];
            tick_specs(&mut pool, 0, &[style], COVER, 1, |_| {
                [-10 * ONE, 0, 10 * ONE, 0]
            });
            assert_eq!(pool.active(), 0);
            assert_eq!(pool.particles.iter().flatten().count(), 0);
            tick_specs(&mut pool, 0, &[style], COVER, 1, |_| {
                [-10 * ONE, 0, 10 * ONE, 0]
            });
            assert_eq!(pool.active(), 0);
        }
    }
    #[test]
    fn positive_lifetime_eliminates_option_tag_without_reducing_capacity() {
        // The zero niche removes the tag. Ramp seed and alpha fit within
        // the same space as literal RGB, saving one word in every slot.
        assert_eq!(core::mem::size_of::<Particle>(), 44);
        assert_eq!(core::mem::size_of::<Option<Particle>>(), 44);
        assert_eq!(super::super::CAPACITY, 488);
        // 488 slots, padded scan state and counters, no retired track IDs.
        assert_eq!(core::mem::size_of::<Pool>(), 21492);
    }
    #[test]
    fn positive_lifetime_storage_preserves_full_u16_range_and_expiry() {
        for life in [1, 255, 256, 600, u16::MAX] {
            let s = Style {
                life: [life; 2],
                count: 1,
                ..STYLE
            };
            let mut p = Pool::new();
            spawn_specs(&mut p, 0, 7, 0, 1, &[EMITTER], &[s]);
            let particle = p.particles[0].as_mut().unwrap();
            assert_eq!(particle.life.get(), life);
            particle.delay = 0;
            particle.age = life - 1;
            tick_specs(&mut p, 0, &[s], COVER, 0, |_| [0; 4]);
            assert_eq!(
                p.active(),
                0,
                "lifetime {life} must expire on its original tick"
            );
            spawn_specs(&mut p, 0, 7, 0, 1, &[EMITTER], &[s]);
            assert_eq!(p.active(), 1, "the zero niche must remain reusable");
            assert_eq!(p.dropped, 0);
        }
    }
    #[test]
    fn source_break_angle_offset_changes_with_nail_direction_only() {
        let s = Style {
            count: 1,
            speed: [ONE; 2],
            arc: 0,
            ..STYLE
        };
        let e = Emitter {
            launch: LaunchKey::Fixture(Launch { angle_offset: 45 * ONE, ..ZERO_LAUNCH }),
            ..EMITTER
        };
        let launch = |kind, facing| {
            let mut p = Pool::new();
            spawn_specs(&mut p, 0, 7, kind, facing, &[e], &[s]);
            p.particles[0].unwrap().velocity
        };
        let right = launch(0, 1);
        let left = launch(0, -1);
        let up = launch(2, 1);
        assert_eq!(right[0], left[0]);
        assert_eq!(right[1], -left[1]);
        assert!(right[1] > 0);
        assert_eq!(up, [ONE, 0, 0]);
    }
    #[test]
    fn gulka_splash_keeps_the_spawn_turn_for_its_eight_poses() {
        let style = Style {
            count: 1, life: [32; 2], speed: [0; 2], rotation: [0; 2],
            frames: &[[0; 3]; 8], flags: ANIMATED, ..STYLE
        };
        let effect = Emitter { owner: super::super::GULKA_SPLASH as u16, ..EMITTER };
        let mut p = Pool::new();
        spawn_emitters(&mut p, 0, effect.owner as usize, Direction::Fixed(90 * ONE),
            &[effect], &[style], [ONE, ONE], 713);
        let shot = p.particles[0].unwrap();
        assert_eq!(shot.position, [-2 * ONE, ONE, 0]);
        assert_eq!(shot.angle, 90 * ONE);
        for age in 0..32 {
            assert_eq!(style.draw_cell(0, age, shot.life), usize::from(age / 4));
        }
    }

    #[test]
    fn ceiling_turret_turns_its_spit_clip_and_stops_at_the_ninth_tick() {
        let style = Style {
            count: 1, life: [9; 2], speed: [0; 2], rotation: [-90 * ONE; 2],
            frames: &[[0; 3]; 3], flags: ANIMATED, ..STYLE
        };
        let effect = Emitter { owner: super::super::GULKA_MUZZLE as u16, ..EMITTER };
        let mut p = Pool::new();
        spawn_emitters(&mut p, 0, effect.owner as usize, Direction::Fixed(180 * ONE),
            &[effect], &[style], [ONE, ONE], 713);
        let shot = p.particles[0].unwrap();
        assert_eq!(shot.position, [ONE, -2 * ONE, 0]);
        assert_eq!(shot.angle, 90 * ONE);
        assert_eq!(shot.life.get(), 9);
        for age in 0..9 {
            let active = p.particles[0].unwrap();
            assert_eq!(active.age, age);
            assert_eq!(style.draw_cell(0, age, active.life), usize::from(age / 3));
            tick_specs(&mut p, 0, &[style], COVER, 0, |_| [0; 4]);
        }
        assert_eq!(p.active(), 0);
    }

    #[test]
    fn reflected_projectile_rotates_the_whole_fragment_fan() {
        let style = Style { count: 3, speed: [10 * ONE, 15 * ONE], arc: 90 * ONE, ..STYLE };
        let launch = |angle| {
            let mut p = Pool::new();
            spawn_emitters(&mut p, 0, 7, Direction::Fixed(angle), &[EMITTER], &[style], [0; 2], 713);
            assert_eq!(p.active(), 3);
            core::array::from_fn::<_, 3, _>(|i| p.particles[i].unwrap().velocity)
        };
        let down = launch(-90 * ONE);
        let forward = launch(0);
        for ([x, y, _], [rot_x, rot_y, _]) in forward.into_iter().zip(down) {
            assert!(x > 0 && y > 0);
            assert!((rot_x - y).abs() <= 3 && (rot_y + x).abs() <= 3);
        }
    }
    #[test]
    fn delayed_emission_obeys_source_rate_and_legacy_tick_cannot_double_advance() {
        let s = Style {
            count: 3,
            rate: 150 * ONE,
            ..STYLE
        };
        let mut p = Pool::new();
        spawn_specs(&mut p, 0, 7, 0, 1, &[EMITTER], &[s]);
        let delays: Vec<_> = p.particles.iter().flatten().map(|p| p.delay).collect();
        assert_eq!(delays, vec![0, 0, 1]);
        p.tick(0, None);
        assert!(p.particles.iter().flatten().all(|p| p.age == 0));
        tick_specs(&mut p, 0, &[s], COVER, 0, |_| [0; 4]);
        assert_eq!(
            p.particles
                .iter()
                .flatten()
                .map(|p| p.age)
                .collect::<Vec<_>>(),
            vec![1, 1, 0]
        );
        p.clear_scene(0);
        assert_eq!(p.active(), 0);
    }
    #[test]
    fn soft_styles_are_the_faint_ones_and_draw_through_a_free_palette_copy() {
        curve!(
            OPAQUE = [Sample {
                size: [ONE; 2],
                alpha: [255; 2],
                spin: [0; 2],
            }; 33]
        );
        curve!(
            FAINT = [Sample {
                size: [ONE; 2],
                alpha: [0, 181],
                spin: [0; 2],
            }; 33]
        );
        // The effects share palettes across textures: rock and dust art on one.
        static ROCK_FRAMES: [[u8; 3]; 1] = [[0, 1, 2]];
        static DUST_FRAMES: [[u8; 3]; 1] = [[0, 1, 2]];
        let mut r = Resident {
            scene: 0,
            motions: [REST; FX_MAX_MOTIONS],
            launches: [ZERO_LAUNCH; FX_MAX_LAUNCHES],
            styles: [EMPTY_STYLE; FX_MAX_STYLES],
            style_count: 3,
            emitters: [EMPTY_EMITTER; FX_MAX_EMITTERS],
            emitter_count: 0,
            art: [Art {
                u: 0,
                v: 0,
                w: 0,
                h: 0,
                clut: 0,
                tpage: 0,
            }; FX_MAX_ART],
            art_count: 3,
            frames: [[0; 3]; FX_MAX_FRAMES],
            bases: [IDENTITY; FX_MAX_BASES],
            basis_count: 0,
            soft: [false; FX_MAX_STYLES],
            soft_cluts: [(0, 0); SOFT_CLUT_SLOTS.len()],
            soft_clut_count: 0,
            hero_dust: NO_STYLE,
        };
        for (i, clut) in [
            (0, clut_word(368, 62)),
            (1, clut_word(368, 63)),
            (2, clut_word(368, 194)),
        ] {
            r.art[i].clut = clut;
        }
        r.styles[0] = Style {
            samples: OPAQUE,
            frames: &ROCK_FRAMES,
            ..EMPTY_STYLE
        };
        r.styles[1] = Style {
            samples: FAINT,
            frames: &DUST_FRAMES,
            ..EMPTY_STYLE
        };
        // Full curve, but a random start alpha below 255 (Break Dust's 83..255).
        r.styles[2] = Style {
            samples: OPAQUE,
            start_alpha: [83, 255],
            frames: &DUST_FRAMES,
            ..EMPTY_STYLE
        };
        let uploads = [[368, 194, 16, 1], [352, 176, 5, 20]];
        soft_styles(&mut r, 3, &uploads);
        assert_eq!(&r.soft[..3], &[false, true, true]);
        // One copy for the densest art's palette, in the first free slot.
        assert_eq!(
            &r.soft_cluts[..r.soft_clut_count],
            &[(clut_word(368, 194), clut_word(368, 239))]
        );
        assert_eq!(
            soft_clut(&r, clut_word(368, 194)),
            Some(clut_word(368, 239))
        );
        assert_eq!(soft_clut(&r, clut_word(368, 62)), None);
        // A scene whose uploads cover every slot keeps everything on coverage.
        let full = [[368, 236, 16, 4]];
        soft_styles(&mut r, 3, &full);
        assert_eq!(r.soft_clut_count, 0);
        assert!(r.soft[..3].iter().all(|s| !s));
    }
}
