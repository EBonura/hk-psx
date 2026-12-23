//! The Knight's ability clips, held in linked RAM and reaching VRAM through
//! the shared animation slots, exactly as the Hollow Shade's art does.
//!
//! An ability is usable in any view, and the tightest admitted region has about
//! 19 free texture slots against the 416-slot CLUT budget, so these frames
//! cannot ride in a per-region atlas. Their keys sit above the Shade's.
//!
//! The last frames are not linked: the death clip and the respawn clips are
//! packs on the disc (`STREAMS`), carried into the room pool only while a moment
//! needs them (`ready`, frame.rs `carry_streamed_art`), and so are the effects and
//! the poses of the abilities, while the Knight owns one (frame.rs `carry_ability_art`).
//! Their keys and palettes are where they always were; only the texels and the
//! frame records travel. Frames of a pack that is not resident must not be requested.
pub use crate::shade::{Clip, Frame};
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../data/ability-art.rs"
));
/// The carried module of each streamed pack, in `STREAM_PACKS` order
/// (host/ability_art.py): the Death clip, the respawn clips, the ability effects, Desolate Dive's
/// and Howling Wraiths' art, Thorns of Agony's counter, Glowing Womb's hatchlings, then the Dream
/// Nail's and the Crystal Heart's poses. The movement abilities' poses lead `art_fx`.
#[cfg(not(test))]
const STREAMS: [usize; 9] = [
    crate::modules::ART_DEATH,
    crate::modules::ART_WAKE,
    crate::modules::ART_FX,
    crate::modules::ART_FX_SPELL,
    crate::modules::ART_SPELL,
    crate::modules::ART_THORNS,
    crate::modules::ART_WOMB,
    crate::modules::ART_LATE,
    crate::modules::ART_APPROACH,
];
/// Bytes of one streamed frame record at the head of a pack: the guest `Frame` field for field
/// (offset u32, width and height u16, palette u32, four bounds i32).
const RECORD_BYTES: usize = 28;

/// Clip indices, in the order `host/ability_art.py::ORDER` cooks them. The movement poses (`DASH` to
/// `DOUBLE_JUMP`) are in the `art_fx` pack, the Dream Nail's and the Crystal Heart's (`DN_START` to
/// `DN_START + 3`, `SD_CHARGE_GROUND` to `SD_HIT_WALL`) the `art_late` pack.
pub const DASH: usize = 0;
pub const WALL_SLIDE: usize = 1;
pub const WALLJUMP: usize = 2;
pub const DOUBLE_JUMP: usize = 3;
pub const DN_START: usize = 4;
pub const FIREBALL_ANTIC: usize = 8;
pub const FIREBALL_CAST: usize = 9;
pub const SD_CHARGE_GROUND: usize = 10;
pub const SD_WALL_CHARGE: usize = 11;
pub const SD_DASH: usize = 12;
pub const SD_HIT_WALL: usize = 13;
/// Vengeful Spirit's projectile, from its own sprite collection.
pub const BALL: usize = 14;
pub const BALL_END: usize = 15;
/// The Focus effects (additive): Lines Anim's Focus Effect and Focus Effect End, then
/// Heal Anim's Burst Effect, appended by `host/ability_art.py` after the ball clips.
pub const FOCUS_EFFECT: usize = 16;
pub const FOCUS_EFFECT_END: usize = 17;
pub const BURST_EFFECT: usize = 18;
/// The Soul Burst: the star at the Knight when the soul orb can heal (`Can Heal 2`).
pub const SOUL_BURST: usize = 19;
/// The heal's `White Flash R`: one frame of greys, faded by the draw's tint.
pub const HEAL_FLASH: usize = 20;

/// The Knight standing and looking up or down, then the clips that end a released look
/// (`host/ability_art.py` LOOK_CLIPS, after the Focus clips).
pub const LOOK_UP: usize = 21;
pub const LOOK_DOWN: usize = 22;
pub const LOOK_UP_END: usize = 23;
pub const LOOK_DOWN_END: usize = 24;
/// The crouch of a hard landing (`HardLand`, `host/ability_art.py` HARD_LAND_CLIP, after the look clips).
pub const HARD_LAND: usize = 25;
/// King's Pass's opening crash: the Knight face down after the first fall, and getting up from it
/// (`host/ability_art.py` CRASH_CLIPS).
pub const SUPER_HARD_LAND: usize = 26;
pub const GET_UP: usize = 27;
/// The two Slash Effect GhostDark clips the Knight Damage and Hero Death FSMs fling
/// (`host/ability_art.py` EFFECT_LIBRARY_CLIPS), then the Knight's death (the Hero Death object's
/// `Death` clip) and the two bench-respawn clips after it (`DEATH_CLIPS`). The slashes are linked; from
/// `DEATH` on the clips are the streamed packs (`host/ability_art.py` STREAM_PACKS).
pub const SLASH_GHOST_1: usize = 28;
pub const SLASH_GHOST_2: usize = 29;
/// The parts a death throws (`host/ability_art.py` CORPSE_CLIPS, one frame each, linked): `Corpse Nail
/// Hero`'s `sword` sprite and `Corpse Head`'s tk2d sprite (hurt_fx.rs).
pub const CORPSE_NAIL: usize = 30;
pub const CORPSE_HEAD: usize = 31;
/// The white streaks of the hit (`Damage Effect/Hit Crack`'s `hit_crack_simple`, `host/ability_art.py` HIT_CRACK):
/// linked, each frame cut to parts of one slot (`crack_parts`).
pub const HIT_CRACK: usize = 32;
/// The hit bursts' two lights (`host/ability_art.py` HIT_GLOW), linked, one part each: `HIT_GLOW_DOT`, the dot
/// `Hit Pt` throws (one unit across), and `HIT_GLOW_FLASH`, `Hit Flash Orange`'s glow at its own size (game/src/hit_fx.rs).
pub const HIT_GLOW: usize = 33;
pub const DEATH: usize = 34;
pub const SIT_FALL_ASLEEP: usize = 35;
pub const WAKE_TO_SIT: usize = 36;
/// The respawn at the new-game spawn: the lying pose, then getting up (`Wake Up Ground`).
pub const WAKE_GROUND_LIE: usize = 37;
pub const WAKE_GROUND_RISE: usize = 38;
/// The ability effects, the last streamed packs (`host/ability_art.py` FX_CLIPS): in `art_fx` the Dash
/// Burst, the double jump's wings and flash and the wall jump's puff, each drawn at the Knight (`ability_fx.rs`);
/// in `art_fx_spell` Vengeful Spirit's cast (`Fireball Top`'s blast) and the ball's wall impact. A
/// frame of one of these clips is cut to parts of one animation slot each (`fx_parts`), and a clip's
/// `start` and `count` are in whole frames of the clip, not parts.
pub const DASH_EFFECT: usize = 39;
pub const WINGS_EFFECT: usize = 40;
pub const WALL_PUFF: usize = 41;
/// The double jump's `White Flash DJ`: a small round glow of blue light.
pub const FLASH_EFFECT: usize = 42;
pub const FIREBALL_BLAST: usize = 43;
pub const WALL_IMPACT: usize = 44;
/// The `art_spell` pack: Desolate Dive's slam (`Q Slam`'s `Quake Blast`) and Howling Wraiths' heads
/// (`Scr Heads`' `Scream1`), effects cut to parts like the ones above, then the Knight's own poses for
/// both spells (`host/ability_art.py` SPELL_CLIPS), whole frames like his other clips.
pub const QUAKE_SLAM: usize = 45;
pub const SCREAM_HEADS: usize = 46;
pub const QUAKE_ANTIC: usize = 47;
pub const QUAKE_FALL: usize = 48;
pub const QUAKE_LAND: usize = 49;
pub const SCREAM_START: usize = 50;
pub const SCREAM: usize = 51;
pub const SCREAM_END: usize = 52;
/// Thorns of Agony's counter (`Thorn Counter`'s `Counter Start`), the `art_thorns` pack.
pub const THORN_ATTACK: usize = 53;
/// Glowing Womb's hatchling (the `art_womb` pack): every distinct sprite of its clips once, which `WOMB_CLIPS` and
/// `WOMB_SEQUENCE` play (game/src/womb.rs).
pub const KNIGHT_HATCHLING: usize = 54;
/// npc_control carries these frames with the speaking room, including the rescue prefab.
pub const WALK: usize = 55;
pub const TURN: usize = 56;
pub const SHELL_FIRST: usize = TURN + 1;
pub const BIT_FIRST: usize = SHELL_FIRST + 5;
pub const SPLAT_FIRST: usize = BIT_FIRST + 5;
const _: () = assert!(ABILITY_CLIPS.len() == SPLAT_FIRST + 5 && STREAM_PACKS.len() == 9);

/// Above every Shade key, which are themselves above every room texture table.
pub const KEY_BASE: u16 = crate::shade::KEY_BASE + crate::shade::SHADE_FRAMES.len() as u16;

/// The frame of `clip` at a 60 Hz age, honouring loop / loop-section / once.
pub fn frame_index(clip: usize, age: u32) -> usize {
    let c = ABILITY_CLIPS[clip];
    let frame = hk_sim::fixed::mul_div_floor(u32::from(age), u32::from(c.fps), 60) as usize;
    c.start
        + match c.wrap {
            0 => frame % c.count,
            // tk2d LoopSection: play through once, then repeat from `loopStart`.
            1 => {
                let start = ABILITY_LOOP[clip] as usize;
                if frame < c.count || start >= c.count {
                    frame.min(c.count - 1)
                } else {
                    start + (frame - start) % (c.count - start)
                }
            }
            _ => frame.min(c.count - 1),
        }
}
/// Ticks one play of a clip takes (a once clip's whole run), at the 60 Hz tick.
pub fn clip_ticks(clip: usize) -> u32 {
    let c = ABILITY_CLIPS[clip];
    (c.count as u32 * 60).div_ceil(u32::from(c.fps))
}
/// The parts (indices of `size`, `draw_light`) frame `frame` of effect clip `clip` was cut into.
pub fn fx_parts(clip: usize, frame: usize) -> core::ops::Range<usize> {
    let first = FX_CLIP_FRAMES[clip - FX_FIRST_CLIP] as usize + frame;
    FX_FRAMES[first] as usize..FX_FRAMES[first + 1] as usize
}
/// The parts (indices of `size`, `draw`) of Thorns of Agony's frame at a 60 Hz age: the clip plays once, and each frame
/// is cut to parts of one animation slot (host/ability_art.py `body_parts`).
pub fn thorn_parts(age: u32) -> core::ops::Range<usize> {
    let frame = frame_index(THORN_ATTACK, age) - ABILITY_CLIPS[THORN_ATTACK].start;
    THORN_FRAMES[frame] as usize..THORN_FRAMES[frame + 1] as usize
}
/// The parts (indices of `size`, `draw`) of frame `frame` of the hit's crack.
pub fn crack_parts(frame: usize) -> core::ops::Range<usize> {
    HIT_CRACK_FRAMES[frame] as usize..HIT_CRACK_FRAMES[frame + 1] as usize
}
/// Ask for every part of a frame cut to parts, or for none of them: false, and nothing asked for, when the cache's
/// slots are not left for all. `needed` is the frame's request list, `hk_cache::MAX_REQUESTS` long, which is the
/// cache's slot count (this file is also compiled alone by tests/look_pose_runtime.rs, without hk_cache).
/// The ability frame of a hit light: `HIT_GLOW_DOT` or `HIT_GLOW_FLASH`.
pub const HIT_GLOW_DOT: usize = 0;
pub const HIT_GLOW_FLASH: usize = 1;
pub fn glow_frame(light: usize) -> usize {
    ABILITY_CLIPS[HIT_GLOW].start as usize + light
}
pub fn request_parts(parts: core::ops::Range<usize>, needed: &mut [u16], needed_len: &mut usize) -> bool {
    if *needed_len + parts.len() > needed.len() {
        return false;
    }
    for i in parts {
        needed[*needed_len] = KEY_BASE + i as u16;
        *needed_len += 1;
    }
    true
}
/// The bytes of streamed pack `k`, when it is resident (the pool holds it), without counting a miss.
fn pack(k: usize) -> Option<&'static [u8]> {
    #[cfg(not(test))]
    {
        crate::modules::bytes(STREAMS[k])
    }
    #[cfg(test)]
    {
        [
            &include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../data/art-death.hk"))[..],
            &include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../data/art-wake.hk"))[..],
            &include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../data/art-fx.hk"))[..],
            &include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../data/art-fx-spell.hk"))[..],
            &include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../data/art-spell.hk"))[..],
            &include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../data/art-thorns.hk"))[..],
            &include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../data/art-womb.hk"))[..],
            &include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../data/art-late.hk"))[..],
            &include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../data/art-approach.hk"))[..],
        ]
        .get(k)
        .copied()
    }
}
/// The streamed pack holding frame `index`: its number, and the frame's place in it.
fn stream_of(index: usize) -> Option<(usize, usize)> {
    STREAM_PACKS
        .iter()
        .position(|&(first, count)| (first..first + count).contains(&index))
        .map(|k| (k, index - STREAM_PACKS[k].0))
}
/// The little-endian word of a pack's frame table at byte `at`. One copy: seven inline reads of four
/// bounds-checked bytes each were most of `locate`.
#[inline(never)]
fn record_word(blob: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([blob[at], blob[at + 1], blob[at + 2], blob[at + 3]])
}
/// Frame `index`'s record and the coded texels its `offset` counts from. None for a frame past the table
/// and for one whose pack is not resident.
fn locate(index: usize) -> Option<(Frame, &'static [u8])> {
    if let Some(&frame) = ABILITY_FRAMES.get(index) {
        // Linked frames are row coded one by one (game/build.rs `code_ability_frames`): offset 0 in the tile.
        let tile = crate::linked_art::coded_tile(
            &crate::linked_art::ABILITY_CODED,
            &crate::linked_art::ABILITY_CODED_AT,
            index,
        )?;
        return Some((Frame { offset: 0, ..frame }, tile));
    }
    let (k, at) = stream_of(index)?;
    let blob = pack(k)?;
    let word = |n: usize| record_word(blob, at * RECORD_BYTES + n * 4);
    let dims = word(1);
    let bounds = |n: usize| word(n) as i32;
    let frame = Frame {
        offset: word(0) as usize,
        width: dims as u16,
        height: (dims >> 16) as u16,
        clut: word(2) as usize,
        bounds: [bounds(3), bounds(4), bounds(5), bounds(6)],
    };
    Some((frame, &blob[STREAM_PACKS[k].1 * RECORD_BYTES..]))
}
/// The frame's record, if its art is here.
fn frame_record(index: usize) -> Option<Frame> {
    locate(index).map(|(frame, _)| frame)
}
/// Whether `clip` can be drawn now: always for a linked clip, for a streamed one once its pack is resident.
#[inline(never)]
pub fn ready(clip: usize) -> bool {
    let first = ABILITY_CLIPS[clip].start;
    first < ABILITY_FRAMES.len() || stream_of(first).is_some_and(|(k, _)| pack(k).is_some())
}
/// Width and height of one ability frame's texels.
pub fn size(index: usize) -> Option<(u16, u16)> {
    let frame = frame_record(index)?;
    Some((frame.width, frame.height))
}
/// Decoded texel bytes of one ability frame: 4 bpp, rows padded to whole halfwords.
pub fn texel_bytes(index: usize) -> Option<usize> {
    let frame = frame_record(index)?;
    Some((frame.width as usize + 3) / 4 * 2 * frame.height as usize)
}
/// The frame's coded texels (a linked frame in row_code.rs's code, a streamed one in packbits), running to the
/// end of the blob at worst: the decoder stops at `texel_bytes`.
fn coded(index: usize) -> Option<&'static [u8]> {
    let (frame, base) = locate(index)?;
    Some(&base[frame.offset..])
}

#[test]
fn approach_frames_fit_the_slot_and_turn_once_after_a_looping_walk() {
    assert_eq!((clip_ticks(WALK), clip_ticks(TURN)), (42, 6));
    let first = frame_index(WALK, 0);
    for age in 0..=42 {
        assert_eq!(frame_index(WALK, age), first + (age as usize / 6) % 7);
    }
    for age in 0..=6 {
        assert_eq!(frame_index(TURN, age), first + 7 + (age as usize / 3).min(1));
    }
    for index in first..first + 9 {
        let (w, h) = size(index).unwrap();
        assert!((1..=64).contains(&w) && (1..=64).contains(&h));
        let len = texel_bytes(index).unwrap();
        let mut words = 0;
        crate::unpack::decode_words(coded(index).unwrap(), len, |_| words += 1);
        assert_eq!(words, len.div_ceil(4));
    }
}
#[cfg(not(test))]
mod presentation {
    use super::*;
    use psx_gpu::{
        material::{BlendMode, TextureMaterial},
        prim::QuadTextured,
    };
    use psx_vram::{upload_bytes, Clut, VramRect};
    #[no_mangle]
    pub static mut HK_ABILITY_DRAWN: u32 = 0;
    /// One resident CLUT row per cooked palette, inside the block shade.py
    /// reserved at y482 and does not use.
    /// Decode one frame's texels into `rect` of VRAM, straight into the GPU's data port,
    /// so no staging buffer is needed. The caller has drained the GPU's DMA channel.
    /// Returns the decoded byte count.
    pub fn upload_frame(index: usize, rect: VramRect) -> Option<u32> {
        let len = texel_bytes(index)?;
        let src = coded(index)?;
        if index < ABILITY_FRAMES.len() {
            return Some(crate::linked_art::upload_coded(rect, crate::linked_art::ABILITY_CODE, src, len));
        }
        Some(crate::linked_art::upload(rect, src, len))
    }
    pub fn upload() {
        let palettes = &crate::linked_art::ABILITY_PALETTES;
        assert!(palettes.len() == PALETTE_BYTES && PALETTE_BYTES == PALETTE_COUNT * 32);
        for i in 0..PALETTE_COUNT {
            upload_bytes(
                VramRect::new(CLUT_RECT.0, CLUT_Y[i], CLUT_RECT.2, CLUT_RECT.3),
                &palettes[i * 32..i * 32 + 32],
            );
        }
    }
    /// Draw one ability frame at the Knight, mirrored by its facing.
    #[inline]
    pub fn draw(index: usize, x: i32, y: i32, facing: i32, camera: (i32, i32), tint: u8) -> u32 {
        draw_with(index, x, y, facing, camera, (tint, tint, tint), BlendMode::Average)
    }
    /// Bind a requested Splat or Splat2 pose to the Lifeblood renderer.
    pub fn splat_art(index: usize) -> crate::lifeblood::Art {
        let f = ABILITY_FRAMES[index];
        let key = KEY_BASE + index as u16;
        let (u,v) = crate::render::animation_uv(key);
        crate::lifeblood::Art {
            u, v, w: f.width as u8, h: f.height as u8, bounds: f.bounds,
            clut: Clut::new(CLUT_RECT.0, CLUT_Y[f.clut as usize]).uv_word(),
            tpage: crate::render::animation_tpage_word(key),
        }
    }
    /// A Focus effect frame: the original's Screen blend is the GPU's Add.
    #[inline]
    pub fn draw_additive(
        index: usize,
        x: i32,
        y: i32,
        facing: i32,
        camera: (i32, i32),
        tint: u8,
    ) -> u32 {
        draw_with(index, x, y, facing, camera, (tint, tint, tint), BlendMode::Add)
    }
    /// An ability effect (`ability_fx.rs`): additive light of the colour `rgb`, 128 being the
    /// texel's own level.
    #[inline]
    pub fn draw_light(
        index: usize,
        x: i32,
        y: i32,
        facing: i32,
        camera: (i32, i32),
        rgb: (u8, u8, u8),
    ) -> u32 {
        draw_with(index, x, y, facing, camera, rgb, BlendMode::Add)
    }
    /// An effect frame (the hit's crack) added at a world point, grown by `scale` sixteenths about it and
    /// mirrored by `facing` as the Knight's children are, at the light level `tint` (128 its own).
    #[inline]
    pub fn draw_scaled_light(index: usize, at: [i32; 2], facing: i32, scale: i32, camera: (i32, i32), tint: u8) -> u32 {
        scaled(index, at, facing, scale, camera, (tint, tint, tint), BlendMode::Add)
    }
    /// A hit light (`glow_frame`) centred on a world point, grown by `scale` sixteenths: added in the colour `rgb` (128 a
    /// channel being the texel's own), or subtracted (`dark`) to draw it black.
    #[inline]
    pub fn draw_glow(index: usize, at: [i32; 2], scale: i32, camera: (i32, i32), rgb: (u8, u8, u8), dark: bool) -> u32 {
        scaled(index, at, 1, scale, camera, rgb, if dark { BlendMode::Subtract } else { BlendMode::Add })
    }
    /// A hit light drawn out along `velocity` (Q16 a tick) by a fortieth of its speed a second, three quarters of a tick's
    /// travel to each end, as a stretched particle is (`velocityScale` 0.025).
    #[inline(never)]
    #[optimize(size)]
    pub fn draw_streak(
        index: usize,
        at: [i32; 2],
        velocity: [i32; 2],
        scale: i32,
        camera: (i32, i32),
        rgb: (u8, u8, u8),
    ) -> u32 {
        let Some(frame) = frame_record(index) else {
            return 0;
        };
        let b = frame.bounds;
        let [vx, vy] = velocity.map(|v| v * 3 / 4);
        let sum = ((vx.abs() + vy.abs()) >> 8).max(1);
        let world = [[b[0], b[3]], [b[2], b[3]], [b[0], b[1]], [b[2], b[1]]];
        let vertices = world.map(|[wx, wy]| {
            // Each corner moves by how far it lies along the flight: -1 to 1, Q8.
            let along = ((wx.signum() * vx + wy.signum() * vy) / sum).clamp(-256, 256);
            let (wx, wy) = (((wx * scale) >> 4) + ((vx * along) >> 8), ((wy * scale) >> 4) + ((vy * along) >> 8));
            (
                160 + hk_sim::fixed::project(at[0] + wx, camera.0, crate::KNIGHT_SCALE as i32, 28),
                120 - hk_sim::fixed::project(at[1] + wy, camera.1, crate::KNIGHT_SCALE as i32, 28),
            )
        });
        submit(index, frame, vertices, BlendMode::Add, rgb)
    }
    /// A solid quad standing on its point at `at`, `scale` sixteenths of a unit long and `width` sixteenths of that across,
    /// turned by `turn`, in the one colour `rgb`: every corner is the middle texel of the hit light `index`, unblended.
    #[inline(never)]
    #[optimize(size)]
    pub fn draw_chip(index: usize, at: [i32; 2], scale: i32, width: i32, turn: u16, camera: (i32, i32), rgb: (u8, u8, u8)) -> u32 {
        let Some(frame) = frame_record(index) else {
            return 0;
        };
        let (s, c) = (hk_sim::fixed::sin_q12(turn), hk_sim::fixed::cos_q12(turn));
        // Half the length and half the width, Q16 units over the Q12 turn.
        let (long, across) = (scale / 2, (scale * width) >> 5);
        let point = |x: i32, y: i32| {
            (
                (160 + hk_sim::fixed::project(at[0] + x, camera.0, crate::KNIGHT_SCALE as i32, 28)) as i16,
                (120 - hk_sim::fixed::project(at[1] + y, camera.1, crate::KNIGHT_SCALE as i32, 28)) as i16,
            )
        };
        let quad = [
            point(long * c, long * s),
            point(-across * s, across * c),
            point(across * s, -across * c),
            point(-long * c, -long * s),
        ];
        if quad.iter().all(|p| p.0 < 0) || quad.iter().all(|p| p.0 >= 320) || quad.iter().all(|p| p.1 < 0) || quad.iter().all(|p| p.1 >= 240) {
            return 0;
        }
        let (u, v) = crate::render::animation_uv(KEY_BASE + index as u16);
        let middle = (u + frame.width as u8 / 2, v + frame.height as u8 / 2);
        let clut = Clut::new(CLUT_RECT.0, CLUT_Y[frame.clut as usize]).uv_word();
        let tpage = crate::render::animation_tpage_word(KEY_BASE + index as u16);
        let template = QuadTextured::with_material([(0, 0); 4], [middle; 4], TextureMaterial::opaque(clut, tpage, rgb));
        crate::render::resident_quad_tinted(&template, quad, rgb);
        1
    }
    /// A soft ring taken from the picture, sixteen sides: full at `level` between a third and two thirds of the way from
    /// `inner` to `outer` (Q16 units), half that either side. With `spokes` only every other side is drawn.
    #[inline(never)]
    #[optimize(size)]
    pub fn draw_ring(index: usize, at: [i32; 2], inner: i32, outer: i32, spokes: bool, camera: (i32, i32), level: u8) -> u32 {
        // Past sixteen units all round it has left the screen.
        let Some(frame) = frame_record(index).filter(|_| inner < 16 * 65536) else {
            return 0;
        };
        let (u, v) = crate::render::animation_uv(KEY_BASE + index as u16);
        let middle = (u + frame.width as u8 / 2, v + frame.height as u8 / 2);
        let clut = Clut::new(CLUT_RECT.0, CLUT_Y[frame.clut as usize]).uv_word();
        let tpage = crate::render::animation_tpage_word(KEY_BASE + index as u16);
        let full = (level, level, level);
        let template =
            QuadTextured::with_material([(0, 0); 4], [middle; 4], TextureMaterial::blended(clut, tpage, full, BlendMode::Subtract));
        let project = |reach: i32, unit: i32, origin: i32, camera: i32| {
            hk_sim::fixed::project(origin + (reach >> 12) * unit, camera, crate::KNIGHT_SCALE as i32, 28)
        };
        let point = |side: i32, reach: i32| {
            let turn = (side * 256) as u16;
            let x = 160 + project(reach, hk_sim::fixed::cos_q12(turn), at[0], camera.0);
            let y = 120 - project(reach, hk_sim::fixed::sin_q12(turn), at[1], camera.1);
            (x.clamp(-340, 660) as i16, y.clamp(-130, 370) as i16)
        };
        let mut drawn = 0;
        for side in (0..16).step_by(if spokes { 2 } else { 1 }) {
            for band in 0..3 {
                let reach = |b: i32| inner + (outer - inner) / 3 * b;
                let (near, far) = (reach(band), reach(band + 1));
                let quad = [point(side, far), point(side + 1, far), point(side, near), point(side + 1, near)];
                let off = quad.iter().all(|p| p.0 < 0)
                    || quad.iter().all(|p| p.0 >= 320)
                    || quad.iter().all(|p| p.1 < 0)
                    || quad.iter().all(|p| p.1 >= 240);
                if !off {
                    let tint = if band == 1 { full } else { (level / 2, level / 2, level / 2) };
                    crate::render::resident_quad_tinted(&template, quad, tint);
                    drawn += 1;
                }
            }
        }
        drawn
    }
    /// A disc of `radius` (Q16 units) added in the one colour `rgb`, or subtracted (`dark`): sixteen sides, the outer
    /// fifteenth at half light. With a `hole` it is the ring from there out, all of it at full light. Every corner samples
    /// the middle texel of the hit light `index`, its full level.
    #[inline(never)]
    #[optimize(size)]
    pub fn draw_disc(index: usize, at: [i32; 2], [hole, radius]: [i32; 2], camera: (i32, i32), rgb: (u8, u8, u8), dark: bool) -> u32 {
        let Some(frame) = frame_record(index) else {
            return 0;
        };
        // Past thirty units away its corners would leave the GPU's coordinates.
        if (at[0] - camera.0).abs().max((at[1] - camera.1).abs()) > 30 * 65536 {
            return 0;
        }
        let (u, v) = crate::render::animation_uv(KEY_BASE + index as u16);
        let middle = (u + frame.width as u8 / 2, v + frame.height as u8 / 2);
        let clut = Clut::new(CLUT_RECT.0, CLUT_Y[frame.clut as usize]).uv_word();
        let tpage = crate::render::animation_tpage_word(KEY_BASE + index as u16);
        let template = QuadTextured::with_material(
            [(0, 0); 4],
            [middle; 4],
            TextureMaterial::blended(clut, tpage, rgb, if dark { BlendMode::Subtract } else { BlendMode::Add }),
        );
        let point = |side: i32, reach: i32| {
            let turn = (side * 256) as u16;
            (
                (160 + hk_sim::fixed::project(
                    at[0] + (reach >> 12) * hk_sim::fixed::cos_q12(turn),
                    camera.0,
                    crate::KNIGHT_SCALE as i32,
                    28,
                )) as i16,
                (120 - hk_sim::fixed::project(
                    at[1] + (reach >> 12) * hk_sim::fixed::sin_q12(turn),
                    camera.1,
                    crate::KNIGHT_SCALE as i32,
                    28,
                // The GPU drops a polygon over 511 lines tall.
                )).clamp(-130, 370) as i16,
            )
        };
        let inner = if hole > 0 { hole } else { radius - radius / 15 };
        let mut push = |quad: [(i16, i16); 4], rgb| {
            if quad.iter().any(|p| p.0 >= 0) && quad.iter().any(|p| p.0 < 320) {
                crate::render::resident_quad_tinted(&template, quad, rgb);
            }
        };
        // Seven slices across: the sides `i` and `i + 1` against the ones facing them.
        for i in 0..if hole > 0 { 0 } else { 7 } {
            let quad = [point(i, inner), point(i + 1, inner), point(15 - i, inner), point(14 - i, inner)];
            push(quad, rgb);
        }
        let rim = if hole > 0 { rgb } else { (rgb.0 / 2, rgb.1 / 2, rgb.2 / 2) };
        for i in 0..16 {
            let quad = [point(i, radius), point(i + 1, radius), point(i, inner), point(i + 1, inner)];
            push(quad, rim);
        }
        23
    }
    #[inline(never)]
    fn scaled(
        index: usize,
        at: [i32; 2],
        facing: i32,
        scale: i32,
        camera: (i32, i32),
        rgb: (u8, u8, u8),
        blend: BlendMode,
    ) -> u32 {
        let Some(frame) = frame_record(index) else {
            return 0;
        };
        let b = frame.bounds;
        let world = [[b[0], b[3]], [b[2], b[3]], [b[0], b[1]], [b[2], b[1]]];
        let vertices = world.map(|[wx, wy]| {
            // Bounds are at most a few units (Q16): grown by under three, they stay well inside i32.
            let (wx, wy) = ((wx * scale) >> 4, (wy * scale) >> 4);
            (
                160 + hk_sim::fixed::project(at[0] - wx * facing, camera.0, crate::KNIGHT_SCALE as i32, 28),
                120 - hk_sim::fixed::project(at[1] + wy, camera.1, crate::KNIGHT_SCALE as i32, 28),
            )
        });
        submit(index, frame, vertices, blend, rgb)
    }
    /// One slash frame at a world point, turned `sin`/`cos` (Q12) about its own origin and grown by
    /// `scale` sixteenths. The frame's bounds are in the sprite's own orientation, so this is not
    /// mirrored by a facing. The `Slash Effect GhostDark` prefabs tint the white wisp black
    /// (tk2dSprite colour 0, 0, 0 under `Sprites/Default-ColorFlash`), so the cooked light is subtracted.
    #[inline]
    pub fn draw_slash(
        index: usize,
        at: [i32; 2],
        turn: (i32, i32),
        scale: i32,
        camera: (i32, i32),
        tint: u8,
    ) -> u32 {
        turned(index, at, turn, scale, camera, tint, BlendMode::Subtract)
    }
    /// `draw_slash` for any frame: added (`additive`) or blended as the body frames are.
    #[inline]
    pub fn draw_turned(
        index: usize,
        at: [i32; 2],
        turn: (i32, i32),
        scale: i32,
        camera: (i32, i32),
        tint: u8,
        additive: bool,
    ) -> u32 {
        let blend = if additive { BlendMode::Add } else { BlendMode::Average };
        turned(index, at, turn, scale, camera, tint, blend)
    }
    #[inline(never)]
    fn turned(
        index: usize,
        at: [i32; 2],
        turn: (i32, i32),
        scale: i32,
        camera: (i32, i32),
        tint: u8,
        blend: BlendMode,
    ) -> u32 {
        let Some(frame) = frame_record(index) else {
            return 0;
        };
        let b = frame.bounds;
        let (sin, cos) = turn;
        let world = [[b[0], b[3]], [b[2], b[3]], [b[0], b[1]], [b[2], b[1]]];
        let vertices = world.map(|[wx, wy]| {
            // Each term is cut to 20 bits before the Q12 product, so none of them can overflow.
            let (wx, wy) = ((wx * scale) >> 4, (wy * scale) >> 4);
            let rx = (((wx >> 4) * cos) - ((wy >> 4) * sin)) >> 8;
            let ry = (((wx >> 4) * sin) + ((wy >> 4) * cos)) >> 8;
            (
                160 + hk_sim::fixed::project(at[0] + rx, camera.0, crate::KNIGHT_SCALE as i32, 28),
                120 - hk_sim::fixed::project(at[1] + ry, camera.1, crate::KNIGHT_SCALE as i32, 28),
            )
        });
        submit(index, frame, vertices, blend, (tint, tint, tint))
    }
    #[inline(never)]
    fn draw_with(
        index: usize,
        x: i32,
        y: i32,
        facing: i32,
        camera: (i32, i32),
        tint: (u8, u8, u8),
        blend: BlendMode,
    ) -> u32 {
        let Some(frame) = frame_record(index) else {
            return 0;
        };
        let b = frame.bounds;
        let world = [[b[0], b[3]], [b[2], b[3]], [b[0], b[1]], [b[2], b[1]]];
        let vertices = world.map(|[wx, wy]| {
            // The atlas faces left, as the room body frames do.
            let px = x - wx * facing;
            let py = y + wy;
            (
                160 + hk_sim::fixed::project(px, camera.0, crate::KNIGHT_SCALE as i32, 28),
                120 - hk_sim::fixed::project(py, camera.1, crate::KNIGHT_SCALE as i32, 28),
            )
        });
        submit(index, frame, vertices, blend, tint)
    }
    /// The quad of frame `index` at the four projected corners (top-left, top-right, bottom-left,
    /// bottom-right of the sprite), unless every corner is off one side of the screen. One copy
    /// for the three draws above.
    #[inline(never)]
    fn submit(
        index: usize,
        frame: Frame,
        vertices: [(i32, i32); 4],
        blend: BlendMode,
        tint: (u8, u8, u8),
    ) -> u32 {
        if vertices.iter().all(|p| p.0 < 0)
            || vertices.iter().all(|p| p.0 >= 320)
            || vertices.iter().all(|p| p.1 < 0)
            || vertices.iter().all(|p| p.1 >= 240)
        {
            return 0;
        }
        let (u, v) = crate::render::animation_uv(KEY_BASE + index as u16);
        let right = (u16::from(u) + frame.width - 1) as u8;
        let bottom = (u16::from(v) + frame.height - 1) as u8;
        let clut = Clut::new(CLUT_RECT.0, CLUT_Y[frame.clut as usize]).uv_word();
        let tpage = crate::render::animation_tpage_word(KEY_BASE + index as u16);
        let template = QuadTextured::with_material(
            [(0, 0); 4],
            [(u, v), (right, v), (u, bottom), (right, bottom)],
            TextureMaterial::blended(clut, tpage, tint, blend),
        );
        // `resident_quad` draws at the texel's own level whatever the template's tint: only the
        // added and subtracted (Focus, slash, crack) draws pass theirs on, since the flash fades through it.
        let level = if matches!(blend, BlendMode::Average) {
            (128, 128, 128)
        } else {
            tint
        };
        crate::render::resident_quad_tinted(
            &template,
            vertices.map(|(x, y)| (x as i16, y as i16)),
            level,
        );
        unsafe {
            HK_ABILITY_DRAWN = HK_ABILITY_DRAWN.saturating_add(1);
        }
        1
    }
}
#[cfg(not(test))]
pub use presentation::{draw, splat_art, draw_additive, draw_chip, draw_disc, draw_glow, draw_light, draw_ring, draw_scaled_light, draw_slash, draw_streak, draw_turned, upload, upload_frame};

