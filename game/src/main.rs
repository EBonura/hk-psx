#![no_std]
#![no_main]
#![feature(asm_experimental_arch)]
// Size over speed for code that runs a handful of times a tick (camera.rs).
#![feature(optimize_attribute)]
#![feature(fn_align)]
extern crate psx_rt;
// The scene core: `__core_boot` is the entry (psoxide-core.ld) and its stored image rides `.data`.
extern crate psx_core;
use hk_format::{i32_at, u32_at, Room};
use hk_sim::{HeroAttacks, HeroHit, Nail, Player, ONE};
use psx_gpu::{self as gpu, display::DoubleBuffer, display::Resolution, display::VideoMode};
use psx_pad::{button, ButtonState};
use psx_telemetry::{counter, emit, stage, task};

include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../data/params.rs"));
/// Where a new game starts: x and y in Q16 world units (the `top1` gate of Tutorial_01 at x 34.5,
/// just inside the scene's top edge y 92) and the global region whose activation bounds hold that
/// point (regions.json index 78, chunk 79: x 24..48, y 91..100). The drop to SPAWN is a straight
/// fall in the shaft.
const NEW_GAME_ENTRY: (i32, i32, usize) = (34 * 65536 + 32768, 92 * 65536, 78);
mod ability_art;
mod ability_fx;
mod linked_art;
mod unpack;
mod ambience;
mod animation_cache;
mod audio;
#[cfg(feature = "audio-probe")]
mod audio_probe;
mod cd_token;
#[cfg(feature = "card-diag")]
mod card_diag;
mod bench;
mod boss_fx;
mod camera;
mod enemies;
mod exit_fade;
mod focus_audio;
mod focus_fx;
mod gate_probe;
mod gate_tour;
mod input;
mod input_queue;
mod input_sampler;
mod music;
mod persist;
mod player_data;
mod presentation;
mod save;
mod save_ui;
mod scene_transition;
mod shade;
#[cfg(feature = "trace")]
mod trace;
// The visible enemy draws are animation keys, and the cache cannot be asked for
// more than it holds: the tile budget and the four reserved keys have to leave
// the request array room for both.
const _: () = assert!(enemies::MAX_VISIBLE + hk_cache::RESERVED_SLOTS <= hk_cache::MAX_REQUESTS);
mod hud;
mod reveal_masks;
mod secret_breaks;
mod spec_pool;
mod womb;
mod world;
/// Offsets into the boot art chunk (host/build_guest.py `boot_art`).
mod boot_art {
    include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../data/boot_art.rs"));
}
mod alpha_scissor;
mod alpha_scissor_cache;
mod battle_gate_art;
mod battle_gates;
mod battle_waves;
mod blocker_roller;
mod blocker_terrain;
mod actor_persistence;
mod boss_art;
mod actor_bank;
#[cfg(feature = "hornet")]
mod boss_bank;
mod boss_hooks;
mod charms;
mod cheats;
mod hero_params;
mod decor;
mod dialogue;
mod dialogue_art;
/// The opening movies' calls (intro.rs) are compiled into every build: a disc without the movies (the test discs:
/// `route-input` replays press New Game by poll count) has no player in its boot art, and `intro::play` returns at
/// once. The route-input twin then links the shipping build's code and data, so the hot-text layout binds and is
/// placed alike in both (docs/HOT-TEXT.md).
mod intro;
mod disc;
mod spill_split;
mod display;
mod draw_packet;
mod drip;
mod fk_art;
mod frame;
mod fx;
mod game_map;
mod geo;
mod geo_audio;
mod geo_render;
mod great_door;
mod gruz_art;
mod hard_landing;
mod hit_fx;
mod hit_stop;
// The last-mask burst and steam, and with `death-fx` the death's flare, thrown parts and ash: about 3.6 and 3.2 KB of
// resident RAM, which the image does not have to spare (docs/DEATH.md), so both are features.
#[cfg(feature = "last-mask-fx")]
mod hurt_fx;
#[cfg(not(feature = "last-mask-fx"))]
#[path = "hurt_fx_off.rs"]
mod hurt_fx;
#[cfg(any(feature = "hero-light", feature = "hero-vignette"))]
mod hero_light;
mod impact;
mod lifeblood;
mod lift;
mod look_pose;
mod mapper;
mod grubfather;
mod mawlek_art;
mod menu;
mod modules;
mod pause;
mod quit;
mod pickups;
mod props;
mod render;
mod room_decode;
mod runner_audio;
mod scene_sfx;
mod scenery_geometry;
mod sine;
mod script;
mod shaman;
mod shop;
mod sly;
mod salubra;
mod hunter;
mod journal;
mod menu_text;
mod inventory;
mod stag;
mod soul_totems;
mod spstack;
mod texture_upload;
mod title;
mod toll;
mod title_card;
mod reminder;
mod scene_triggers;
mod vram_cache;
/// Canonical source admission remains closed until Runner audio and Charge Dust
/// have resident bindings. Native integration tests supply a recording sink.
/// Never admit an actor here and silently discard its presentation events.
/// Units from a gate trigger inside which its scene is prefetched (about two
/// seconds of running at the Knight's RUN_SPEED, more than a group read). A walk through 102
/// gates left 817 vblanks of black beyond half a second at 16, 735 at 32 and 644 at 64, but
/// from 24 up the route to Hornet's arena (hornet-road) lost 13 pad polls and a music refill
/// while Fungus1_21's gate loaded, and 64 once ended a gate without its room's art.
const PREFETCH_RADIUS: i32 = match option_env!("HK_PREFETCH_RADIUS") {
    Some(s) => {
        let b = s.as_bytes();
        let mut i = 0;
        let mut v = 0i32;
        while i < b.len() {
            v = v * 10 + (b[i] - b'0') as i32;
            i += 1;
        }
        v
    }
    None => 16,
};
/// `PREFETCH_RADIUS` in a room whose arena slack is at most `disc::SPILL_SLACK_MAX` sectors.
const TIGHT_RADIUS: i32 = match option_env!("HK_TIGHT_RADIUS") {
    Some(s) => {
        let b = s.as_bytes();
        let mut i = 0;
        let mut v = 0i32;
        while i < b.len() {
            v = v * 10 + (b[i] - b'0') as i32;
            i += 1;
        }
        v
    }
    None => 60,
};
#[no_mangle]
pub static mut HK_RUNNER_DUST_EVENTS: u32 = 0;
#[no_mangle]
pub static mut HK_CLIMBER_X: i32 = 0;
#[no_mangle]
pub static mut HK_CLIMBER_Y: i32 = 0;
#[no_mangle]
pub static mut HK_CLIMBER_HP: i32 = 0;
/// Runner presentation: audio through the resident Runner bank. Charge Dust is
/// counted, not drawn (recorded omission); Destroy releases the actor's voice.
fn runner_event(event: enemies::RunnerEvent) {
    use enemies::RunnerEventKind::*;
    match event.kind {
        AudioPlay => runner_audio::loop_start(event.source_id),
        MossmanAudioPlay => runner_audio::loop_start_for(event.source_id,true),
        AudioStop | Destroy => runner_audio::loop_stop(event.source_id),
        ChaseSound { pitch_q16, variant } => runner_audio::call(pitch_q16, variant),
        MossmanChaseSound {pitch_q16,variant} => runner_audio::call_for(pitch_q16,variant,true),
        DustStart | DustStop => unsafe {
            HK_RUNNER_DUST_EVENTS = HK_RUNNER_DUST_EVENTS.saturating_add(1);
        },
        // These are drained inside EnemyWorld::tick, where the projectile
        // pool and the actor pool they reach are sibling fields of the actors
        // that ask for them.
        // `Roller Assign`: it rolls the way the Blocker faces.
        Roller { velocity, offset } => blocker_roller::spawn(
            event.scene,
            [event.position[0] + offset[0], event.position[1] + offset[1]],
            velocity,
            event.facing > 0,
        ),
        Fire { .. }
        | Summon { .. }
        | Release { .. }
        | Shockwave
        | GuardWave { .. }
        | Effect { .. }
        | MawlekShots { .. }
        | ReleaseReserve => {}
    }
}
/// Read-only marker: 0 title, 1 gameplay, 2 loading, 3 disc error.
#[no_mangle]
pub static mut HK_GAME_MODE: u32 = 0;
/// One bit per cooked grass trigger; reset by the chamber's reset control.
#[no_mangle]
pub static mut HK_GRASS_CUT_MASK: u32 = 0;
#[no_mangle]
pub static mut HK_NAIL_ATTACK_COUNT: u32 = 0;
#[no_mangle]
pub static mut HK_FOCUS_STARTED: u32 = 0;
/// Desolate Dives and Howling Wraiths cast (started, whatever ended them).
#[no_mangle]
pub static mut HK_SPELL_QUAKES: u32 = 0;
#[no_mangle]
pub static mut HK_SPELL_SCREAMS: u32 = 0;
#[no_mangle]
pub static mut HK_FOCUS_COMPLETED: u32 = 0;
#[no_mangle]
pub static mut HK_FOCUS_HEALED: u32 = 0;
#[no_mangle]
pub static mut HK_FOCUS_DRAINED: u32 = 0;
#[no_mangle]
pub static mut HK_FOCUS_REFUNDED: u32 = 0;
#[no_mangle]
pub static mut HK_FOCUS_LOCKED: u32 = 0;
#[no_mangle]
pub static mut HK_REVEAL_MASKS_HIDDEN: u32 = 0;
#[no_mangle]
pub static mut HK_REVEAL_MASKS_PARTIAL: u32 = 0;
#[no_mangle]
pub static mut HK_REVEAL_MASKS_VISIBLE: u32 = 0;
// This and the helpers below it carried `#[inline(never)]` to hold `main`
// under the +/-128 KB a MIPS PC16 branch reaches. Splitting the frame loop
// into `frame::render`, `frame::interact` and `frame::simulate` is what holds
// it now, so the attributes are gone from this file: an inlining hint has to
// earn its place on its own, not stand in for a function that was too big.
fn apply_reveal_masks(state: &reveal_masks::State, region: &world::Region) {
    let counts = state.apply(
        |c| world::reveal_initial_opacity(region.scene, c),
        world::reveal_bindings(region),
    );
    unsafe {
        HK_REVEAL_MASKS_HIDDEN = counts.hidden;
        HK_REVEAL_MASKS_PARTIAL = counts.partial;
        HK_REVEAL_MASKS_VISIBLE = counts.visible;
    }
}
/// Frames an ability pose was due and its pack (`art_fx`, `art_late`, or `art_spell`'s stand-ins) was not
/// resident, so the Knight kept his ordinary pose, for the route pins (none expected).
#[no_mangle]
pub static mut HK_POSE_ART_LATE: u32 = 0;
/// `wanted_ability_pose`, where its clip's art is here: the poses of the abilities are carried packs
/// (ability_art.rs `STREAMS`) that are read only while the Knight owns the ability.
fn ability_pose(
    player: &Player,
    dream: &hk_sim::DreamNail,
    cast: &hk_sim::Cast,
) -> Option<(usize, u32)> {
    let pose = wanted_ability_pose(player, dream, cast)?;
    if ability_art::ready(pose.0) {
        return Some(pose);
    }
    unsafe {
        HK_POSE_ART_LATE = HK_POSE_ART_LATE.saturating_add(1);
    }
    None
}
/// The ability clip that owns the Knight's body this frame, if any, and how
/// far into it we are. Ordered as the source's own states are: a cast or a
/// Dream Nail takes control outright, then the dash, then the wall, then the
/// wings. The Crystal Heart has no cooked clip and keeps the fall pose.
fn wanted_ability_pose(
    player: &Player,
    dream: &hk_sim::DreamNail,
    cast: &hk_sim::Cast,
) -> Option<(usize, u32)> {
    use hk_sim::{CastPhase, DreamPhase, HeroSpell};
    // Dive and Wraiths own the body outright, in the clips `Spell Control`'s states play (the
    // `art_spell` pack). Where the pack is not resident the Crystal Heart's ground charge, the
    // ordinary fall, the hard landing's crouch and the fireball's cast stand in.
    if player.spell != HeroSpell::Off {
        return spell_pose(player);
    }
    if cast.phase != CastPhase::Off {
        let clip = if cast.phase == CastPhase::Antic {
            ability_art::FIREBALL_ANTIC
        } else {
            ability_art::FIREBALL_CAST
        };
        return Some((clip, cast.tick as u32));
    }
    if dream.phase != DreamPhase::Off {
        // DN Start, DN Charge, DN Slash Antic and DN Slash sit in phase order.
        let offset = match dream.phase {
            DreamPhase::Start => 0,
            DreamPhase::Charge => 1,
            DreamPhase::Antic => 2,
            _ => 3,
        };
        return Some((ability_art::DN_START + offset, dream.tick as u32));
    }
    // The crouch of a hard landing; a spell cast during it (CanCast does not refuse the state)
    // has already returned above.
    if let Some(pose) = hard_landing::pose(player) {
        return Some(pose);
    }
    // The Crystal Heart owns the body through all four of its phases.
    match player.super_dash {
        hk_sim::SuperDash::Charging(t) => {
            return Some((
                if player.grounded {
                    ability_art::SD_CHARGE_GROUND
                } else {
                    ability_art::SD_WALL_CHARGE
                },
                t as u32,
            ))
        }
        hk_sim::SuperDash::Ready => {
            return Some((
                if player.grounded {
                    ability_art::SD_CHARGE_GROUND
                } else {
                    ability_art::SD_WALL_CHARGE
                },
                PARAMS.super_dash_charge_ticks as u32,
            ))
        }
        hk_sim::SuperDash::Travelling(t) => return Some((ability_art::SD_DASH, t as u32)),
        hk_sim::SuperDash::Recovering(t) => {
            return Some((
                ability_art::SD_HIT_WALL,
                (PARAMS.super_dash_recover_ticks.saturating_sub(t)) as u32,
            ))
        }
        hk_sim::SuperDash::Off => {}
    }
    if player.dash_left > 0 {
        return Some((
            ability_art::DASH,
            (PARAMS.dash_ticks - player.dash_left) as u32,
        ));
    }
    if player.wall_locked {
        return Some((ability_art::WALLJUMP, player.wall_lock_ticks as u32));
    }
    if player.wall_sliding {
        return Some((ability_art::WALL_SLIDE, player.animation_tick));
    }
    if player.double_jumping {
        return Some((ability_art::DOUBLE_JUMP, player.double_jump_tick as u32));
    }
    None
}
/// The Knight's pose in a Dive or Wraiths: `Quake Antic`, `Quake Fall` (looping) until the floor,
/// `Quake Land`; `Scream Start`, `Scream` through the burst and `End Roar`, and `Scream End` for the
/// last of the cast, which is that clip's length.
#[inline(never)]
fn spell_pose(player: &Player) -> Option<(usize, u32)> {
    use hk_sim::HeroSpell;
    if !ability_art::ready(ability_art::QUAKE_ANTIC) {
        return spell_stand_in(player);
    }
    Some(match player.spell {
        HeroSpell::QuakeAntic(t) => (ability_art::QUAKE_ANTIC, t as u32),
        HeroSpell::QuakeLand(t) => (ability_art::QUAKE_LAND, t as u32),
        HeroSpell::Scream(t) => {
            let antic = SCREAM_PARAMS.antic_ticks as u32;
            let end = antic + SCREAM_PARAMS.cast_ticks as u32 - ability_art::clip_ticks(ability_art::SCREAM_END);
            let t = t as u32;
            if t < antic {
                (ability_art::SCREAM_START, t)
            } else if t < end {
                (ability_art::SCREAM, t - antic)
            } else {
                (ability_art::SCREAM_END, t - end)
            }
        }
        HeroSpell::QuakeDown | HeroSpell::Off => (ability_art::QUAKE_FALL, player.animation_tick),
    })
}
/// The stand-ins `spell_pose` falls back on while the `art_spell` pack is not resident; the fall keeps
/// the ordinary falling pose (`None`).
fn spell_stand_in(player: &Player) -> Option<(usize, u32)> {
    use hk_sim::HeroSpell;
    match player.spell {
        HeroSpell::QuakeAntic(t) => Some((ability_art::SD_CHARGE_GROUND, t as u32)),
        // `HardLand` runs at 12.5 fps; see `hard_landing::pose`.
        HeroSpell::QuakeLand(t) => Some((ability_art::HARD_LAND, t as u32 * 25 / 24)),
        HeroSpell::Scream(t) => {
            let antic = SCREAM_PARAMS.antic_ticks;
            Some(if t < antic {
                (ability_art::FIREBALL_ANTIC, t as u32)
            } else {
                (ability_art::FIREBALL_CAST, (t - antic) as u32)
            })
        }
        HeroSpell::QuakeDown | HeroSpell::Off => None,
    }
}
fn knight_frame(room: &Room, player: &Player, focus: &hk_sim::Focus) -> usize {
    let (clip, age) = if let Some((clip, age)) = focus.animation() {
        let offset = match clip {
            hk_sim::FocusClip::Focus => 0,
            hk_sim::FocusClip::Get => 1,
            hk_sim::FocusClip::End => 2,
            hk_sim::FocusClip::GetOnce => 3,
        };
        (FOCUS_CLIP_BASE + offset, age)
    } else {
        (player.animation as usize, player.animation_tick)
    };
    clip_frame(room, clip, age)
}
/// Frame of a room clip at a 60 Hz age, honouring loop / loop-section / once.
fn clip_frame(room: &Room, clip: usize, age: u32) -> usize {
    let c = room.clip(clip);
    let time = hk_sim::fixed::mul_div_floor(age as u32, c[2] as u32, 60 * 65536);
    let mode = c[3] & 65535;
    let loop_start = c[3] >> 16;
    let frame = if mode == 0 {
        time % c[1]
    } else if mode == 1 && time >= c[1] {
        loop_start + (time - loop_start) % (c[1] - loop_start)
    } else {
        time.min(c[1] - 1)
    };
    (c[0] + frame) as usize
}
fn nail_frame(room: &Room, nail: &Nail) -> Option<usize> {
    if !nail.active {
        return None;
    }
    let clip = room.clip(nail.effect_clip());
    let frame = hk_sim::fixed::mul_div_floor(nail.age as u32, clip[2] as u32, 60 * 65536);
    // Effect clips are one-shot, even while the attack recovery remains active.
    if frame >= clip[1] {
        return None;
    }
    Some((clip[0] + frame) as usize)
}
fn draw_frame(room: &Room, frame: usize, player: &Player, camera: (i32, i32), tint: u8) {
    draw_frame_scaled(room, frame, player, camera, tint, [0; 2], ONE);
}
/// `draw_frame` with the frame's box scaled by `scale` (Q16) about the local
/// `pivot`: the nail's effect under Longnail and Mark of Pride, whose cooked
/// box is the slash transform's, grown as its localScale is.
fn draw_frame_scaled(
    room: &Room,
    frame: usize,
    player: &Player,
    camera: (i32, i32),
    tint: u8,
    pivot: [i32; 2],
    scale: i32,
) {
    let f = room.frame(frame);
    let b = core::array::from_fn::<_, 4, _>(|i| i32_at(f, 4 + i * 4));
    let low = hk_sim::hero_attack::scaled([b[0], b[1]], pivot, scale);
    let high = hk_sim::hero_attack::scaled([b[2], b[3]], pivot, scale);
    let b = [low[0], low[1], high[0], high[1]];
    // Full 320x240 view: original vertical FOV, horizontally cropped to 4:3.
    let coords = [(b[0], b[3]), (b[2], b[3]), (b[0], b[1]), (b[2], b[1])];
    let mut v = [(0i16, 0i16); 4];
    for k in 0..4 {
        // Retail FaceRight uses localScale.x = -1; the atlas faces left.
        let x = player.x - coords[k].0 * player.facing - camera.0;
        let y = player.y + coords[k].1 - camera.1;
        v[k] = (
            (160 + (((x >> 8) * KNIGHT_SCALE) >> 20)) as i16,
            (120 - (((y >> 8) * KNIGHT_SCALE) >> 20)) as i16,
        );
    }
    render::texture(u32_at(f, 0) as usize, v, (tint, tint, tint));
}
/// One room frame drawn at a fixed world point on the gameplay plane, for a
/// scene fixture that stands where it was authored rather than moving.
fn draw_at(room: &Room, frame: usize, position: [i32; 2], camera: (i32, i32)) -> u32 {
    // A frame too large for one animation slot is drawn as its tiles, each
    // covering its own share of the frame's world box.
    let (_, cols, rows) = room.frame_grid(frame);
    for tile in 0..cols * rows {
        let (texture, b) = room.frame_tile(frame, tile);
        let coords = [(b[0], b[3]), (b[2], b[3]), (b[0], b[1]), (b[2], b[1])];
        let mut v = [(0i16, 0i16); 4];
        for (k, (x, y)) in coords.iter().enumerate() {
            v[k] = (
                (160 + ((((position[0] + x - camera.0) >> 8) * KNIGHT_SCALE) >> 20)) as i16,
                (120 - ((((position[1] + y - camera.1) >> 8) * KNIGHT_SCALE) >> 20)) as i16,
            );
        }
        render::texture(texture, v, (128, 128, 128));
    }
    (cols * rows) as u32
}
#[cfg(feature = "emulator-telemetry")]
fn log_state(frame: u32, p: &Player, prims: u32) {
    use core::fmt::Write;
    struct Text {
        b: [u8; 192],
        n: usize,
    }
    impl core::fmt::Write for Text {
        fn write_str(&mut self, s: &str) -> core::fmt::Result {
            for b in s.bytes() {
                if self.n < 192 {
                    self.b[self.n] = b;
                    self.n += 1;
                }
            }
            Ok(())
        }
    }
    let mut text = Text { b: [0; 192], n: 0 };
    let vb = unsafe {
        core::ptr::read_volatile(core::ptr::addr_of!(
            psx_rt::interrupts::__psx_rt_vblank_count
        ))
    };
    let _ = write!(
        text,
        "HK frame={} vb={} x={} y={} vy={} ground={} anim={} quads={}",
        frame, vb, p.x, p.y, p.vy, p.grounded, p.animation, prims
    );
    if let Ok(s) = core::str::from_utf8(&text.b[..text.n]) {
        emit::debug_log(s);
    }
}
pub(crate) static mut ROOM_CACHE: disc::Cache = unsafe { disc::Cache::new() };
static mut GEO_WORLD: geo::World = geo::World::new();
static mut LIFE_WORLD: lifeblood::World = lifeblood::World::new();
static mut PROPS_WORLD: props::World = props::World::new();
static mut PICKUPS_WORLD: pickups::World = pickups::World::new();
#[no_mangle]
pub static mut HK_HAZARD_RESPAWNS: u32 = 0;
#[no_mangle]
pub static mut HK_CRAWLER_X: i32 = 0;
#[no_mangle]
pub static mut HK_CRAWLER_Y: i32 = 0;
#[no_mangle]
pub static mut HK_CRAWLER_HP: i32 = 0;
#[no_mangle]
pub static mut HK_ENEMY_HITS: u32 = 0;
/// The damage of the last nail swing built (Fury of the Fallen included), Thorns of Agony's strikes, and the enemy hits
/// Thorns of Agony's strikes made (not a nail hit landing on the same tick).
#[no_mangle]
pub static mut HK_NAIL_DAMAGE: u32 = 0;
#[no_mangle]
pub static mut HK_THORNS: u32 = 0;
#[no_mangle]
pub static mut HK_THORN_HITS: u32 = 0;
/// 1 while the nail cannot start a swing (mid-swing or cooling down, the Knight in a hit's recoil or freeze or a hard
/// landing: a press held through those is never seen as a new one). The walk expressions derive the rest.
#[no_mangle]
pub static mut HK_NAIL_BUSY: u32 = 0;
/// The Knight's vertical speed (Q16, up positive) and the most masks he can have, for the walk expressions
/// (a jump swing waits for the top of the jump, a Focus for masks missing).
#[no_mangle]
pub static mut HK_PLAYER_VY: i32 = 0;
#[no_mangle]
pub static mut HK_HEALTH_MAX: u32 = 5;
#[no_mangle]
pub static mut HK_ENEMY_KILLS: u32 = 0;
#[no_mangle]
pub static mut HK_SOUL: u32 = 0;
#[no_mangle]
pub static mut HK_REGION_ID: u32 = 0;
#[no_mangle]
pub static mut HK_BREAK_COUNT: u32 = 0;
/// Breakables a spell broke (Vengeful Spirit's ball, attack type Spell), counted in HK_BREAK_COUNT too.
#[no_mangle]
pub static mut HK_SPELL_BREAKS: u32 = 0;
/// Ordinary breakables broken, each of which asks the camera for the source's
/// `EnemyKillShake` (`Breakable.Break`). A hidden wall's break is its own.
#[no_mangle]
pub static mut HK_BREAK_SHAKES: u32 = 0;
#[no_mangle]
pub static mut HK_HEALTH: u32 = 5;
#[no_mangle]
pub static mut HK_DEATHS: u32 = 0;
#[no_mangle]
pub static mut HK_PLAYER_X: i32 = 0;
#[no_mangle]
pub static mut HK_PLAYER_Y: i32 = 0;
/// The hazard respawn point in force (`Game::safe`): x, y (Q16 world units).
#[no_mangle]
pub static mut HK_SAFE: [i32; 2] = [0; 2];
/// Harness telemetry for side-by-side runs, published with the Knight's
/// position at the end of each simulated tick so a trace row never pairs one
/// tick's count with another's position: the Knight's facing (1 right, -1
/// left), samples consumed so far (one per tick) and the last one's buttons.
/// tools/hkref ties the count to the tape; `trace` carries the rest of the state.
#[no_mangle]
pub static mut HK_PLAYER_FACING: i32 = 0;
/// The walker's sense (read-only route telemetry): 1 while the Knight stands on the ground with no hard
/// landing's lock left and no gate entry still running (which owns the pad for its settle, fade and walk), so
/// a jump pressed now takes; 0 in the air and in either lock. A script waits for it where it used to wait a
/// fixed handful of ticks after a drop, and as the first step in a room.
#[no_mangle]
pub static mut HK_WALK_READY: u32 = 0;
#[no_mangle]
pub static mut HK_SIM_TICKS: u32 = 0;
#[no_mangle]
pub static mut HK_SIM_PAD: u32 = 0;
#[no_mangle]
pub static mut HK_PAUSED: u32 = 0;
#[no_mangle]
pub static mut HK_PAUSE_CONTROLS: u32 = 0;
/// The pause Options page is up, and its settings: master volume, camera shake (bit 8), HUD (bit 9), brightness
/// as a byte at bit 16.
#[no_mangle]
pub static mut HK_PAUSE_OPTIONS: u32 = 0;
#[no_mangle]
pub static mut HK_OPTIONS: u32 = 0x30a;
#[no_mangle]
pub static mut HK_SFX_LEVEL: u32 = 10;
#[no_mangle]
pub static mut HK_AMBIENCE_LEVEL: u32 = 10;
#[no_mangle]
pub static mut HK_GEO_LOST: u32 = 0;
#[no_mangle]
pub static mut HK_BLUE_HEALTH: u32 = 0;
/// This tick's live hero attacks, gathered once after the Knight has moved
/// and swung: Vengeful Spirit's ball, Dive's or Wraiths' hits, the nail swing,
/// the Dream Nail slash, in the order the receivers have always taken them. Every receiver reads its
/// hits from here (hk_sim::hero_attack).
#[inline(never)]
fn hero_attacks(
    nail: &Nail,
    cast: &hk_sim::Cast,
    dream: &hk_sim::DreamNail,
    player: &Player,
    cheats: &cheats::Settings,
    health: u16,
) -> HeroAttacks {
    let mut attacks = HeroAttacks::new();
    let hero = hero_params::get(*cheats);
    if let Some(ball) = cast.ball_bounds(hero.fireball) {
        attacks.push(HeroHit::spell_box(
            hk_sim::hero_attack::Source::Fireball,
            ball,
            hero.fireball.damage,
            cast.ball.facing,
        ));
    }
    player.spell_hits(&QUAKE_PARAMS, &SCREAM_PARAMS, &mut attacks);
    if nail.hitting(hero.attack) {
        // Fury of the Fallen is the one per-swing modifier: it reads the live health.
        let damage = hero.fury_damage(hero.vitals.nail_damage, health);
        unsafe {
            HK_NAIL_DAMAGE = damage as u32;
        }
        // `Slash Size Modifiers`: Longnail and Mark of Pride scale each slash about its pivot.
        if let Some(hit) = HeroHit::nail_scaled(
            nail,
            hero.attack,
            NAIL_POLYGONS,
            &charms::NAIL_PIVOTS,
            hero.slash_scale,
            player,
            damage,
        ) {
            attacks.push(hit);
        }
    }
    if dream.hitting() {
        attacks.push(HeroHit::dream(DREAM_NAIL_POLYGON, player));
    }
    attacks
}
/// The nail and Vengeful Spirit's ball against the Lifeblood cocoon and its Scuttlers. `HealthCocoon.OnTriggerEnter2D`
/// opens on the `Nail Attack` and the `Hero Spell` tags alike (a spell spawns its `spellEffects` where the nail spawns
/// `slashEffects`), and `ScuttlerControl.Hit` takes any `damages_enemy`. The second value is the ball's centre when the
/// ball, not the nail, opened the cocoon.
fn strike_lifeblood(
    life: &mut lifeblood::World,
    scene: usize,
    attacks: &HeroAttacks,
) -> (lifeblood::Strike, Option<[i32; 2]>) {
    let mut out = match attacks.slash() {
        Some(hit) => lifeblood::strike(life, scene, hit.points()),
        None => lifeblood::Strike::default(),
    };
    let mut by_spell = None;
    if let Some(ball) = attacks.iter().find(|h| h.source == hk_sim::hero_attack::Source::Fireball) {
        let ball = ball.outlined();
        let hit = lifeblood::strike(life, scene, ball.points());
        if hit.opened {
            out.opened = true;
            by_spell = Some(ball.centre());
        }
        out.hit_bugs += hit.hit_bugs;
        out.hit_at = hit.hit_at.or(out.hit_at);
    }
    (out, by_spell)
}
fn strike_great_door(door: &mut great_door::World, scene: usize, attacks: &HeroAttacks) -> great_door::Strike {
    match attacks.slash() {
        Some(hit) => door.strike(scene, hit.points()),
        None => great_door::Strike::default(),
    }
}
/// The live nail swing's world bounds.
fn nail_bounds(attacks: &HeroAttacks) -> Option<[i32; 4]> {
    attacks.slash().map(|hit| hit.bounds)
}
/// A pickup taken: its PlayerData, its saved bool and its message.
#[inline(never)]
fn take_pickup(scene: usize, p: &pickups::Pickup) {
    persist::set(persist::Kind::Pickup, scene, p.local as usize, 1);
    grant_item(p.grant, p.name, p.touch);
}
/// What an item gives, its message and its sound: a pickup's, and a reward the
/// Grubfather hands over (game/src/grubfather.rs).
#[inline(never)]
// Out of line and at size (dev 8 MiB fit, 12-05): once a pickup.
#[cfg_attr(not(test), optimize(size))]
pub(crate) fn grant_item(grant: pickups::Grant, name: &'static str, touch: bool) {
    // A shard, a fragment or the first charm raises its own held screen (menu_text.rs) instead of the banner.
    let mut screen = false;
    match grant {
        pickups::Grant::Charm(n) => {
            let first = shop::charms_owned(charms::state()) == 0;
            charms::pick_up(n as usize);
            if first {
                menu_text::charm_tute();
                screen = true;
            }
        }
        // `Trink N` and `Ore` (trinket 14): a count each, which nothing in the slice spends yet.
        pickups::Grant::Trinket(n) => {
            if let Some(f) = player_data::trinket(n) {
                let pd = player_data::store();
                pd.set(f, pd.get(f).saturating_add(1));
            }
        }
        pickups::Grant::CityKey => persist::set_player(persist::HAS_CITY_KEY),
        pickups::Grant::Ability(bit, also) => {
            persist::set_player(bit as u32);
            if also != 0 {
                player_data::store().put(also as player_data::Field, true);
            }
        }
        pickups::Grant::MaskShard => {
            shop::pick_up(|s| {
                let fused = s.add_mask_shard() > 0;
                menu_text::shard_screen(s.mask_shards, fused);
            });
            screen = true;
        }
        pickups::Grant::VesselFragment => {
            shop::pick_up(|s| {
                let fused = s.add_vessel_fragment() > 0;
                menu_text::vessel_screen(s.vessel_fragments, fused);
            });
            screen = true;
        }
        pickups::Grant::RancidEgg => {
            shop::pick_up(|s| s.rancid_eggs = s.rancid_eggs.saturating_add(1))
        }
        pickups::Grant::Journal => player_data::store().put(player_data::HAS_JOURNAL, true),
    }
    // An ability is `Shiny Control`'s big item: its own item-get panel names it (the Cloak's is
    // enemies/hornet.rs), so the corner banner of the charm and relic route must not name it too.
    if !matches!(grant, pickups::Grant::Ability(..)) && !screen {
        title_card::show_item(name);
    }
    scene_sfx::play(if touch {
        scene_sfx::HEARTPIECE_COLLECT
    } else {
        scene_sfx::SHINY_ITEM_PICKUP
    });
}
/// `Chest Control`'s `Open`: saved at once, and `Spawn Items` flings its Geo
/// through the coin pool.
#[inline(never)]
fn open_chest(geo: &mut geo::World, scene: usize, chest: &pickups::Chest) {
    persist::set(persist::Kind::Pickup, scene, chest.local as usize, 1);
    let fling = geo::Fling {
        speed: chest.speed,
        angle: chest.angle,
        spread: [0, 0],
    };
    geo.spawn_chest(
        scene,
        0x8000_0000 | chest.local as u32,
        chest.position,
        fling,
        chest.geo,
    );
    scene_sfx::play(scene_sfx::CHEST_OPEN);
    camera::request(camera::Shake::Kill);
}
/// The nail against the scene's chests; the opened chest, if any.
#[inline(never)]
fn strike_chests(
    pickups: &mut pickups::World,
    attacks: &HeroAttacks,
    body: [i32; 4],
) -> Option<&'static pickups::Chest> {
    pickups.strike(attacks.slash()?.points(), body)
}
/// Stalactites and grub jars take the nail through the same swept polygon;
/// a freed grub is recorded in the world save at once.
fn strike_props(
    props: &mut props::World,
    scene: usize,
    attacks: &HeroAttacks,
    body: [i32; 4],
) -> props::Strike {
    let Some(hit) = attacks.slash() else {
        return props::Strike::default();
    };
    // `damages_enemy`'s direction: 0 right, 90 up, 180 left, 270 down.
    let direction = match hit.cardinal() {
        1 => props::NailDirection::Up,
        3 => props::NailDirection::Down,
        0 => props::NailDirection::Right,
        _ => props::NailDirection::Left,
    };
    let strike = props.strike(hit.points(), body, direction, |local| {
        persist::set(persist::Kind::Grub, scene, local, 1)
    });
    if strike.freed > 0 {
        unsafe {
            HK_GRUBS = persist::count(persist::Kind::Grub) as u32;
        }
    }
    strike
}
/// Grubs freed, as the world save counts them.
#[no_mangle]
pub static mut HK_GRUBS: u32 = 0;
/// The Shade's body takes the nail through the same swept polygon as the rest.
fn strike_shade(shade: &mut shade::World, attacks: &HeroAttacks) -> bool {
    attacks.slash().is_some_and(|hit| shade.strike(hit.points(), hit.damage))
}
/// `nail_clash_tink`'s Blocked Hit for the Knight, wherever the FSM sits (the Shade's Slash,
/// the Mawlek's arms: one FSM, the same digest): `NailParry` arms parryInvulnTimer for
/// INVUL_TIME_PARRY, EnemyKillShake, and the parry sound where the scene's bank has it.
/// The recoil is the caller's, as it differs.
#[inline(never)]
pub fn nail_parry(player: &mut Player) {
    player.quake_invuln = shade::PARRY_INVULN_TICKS;
    camera::request(camera::Shake::Kill);
    scene_sfx::play(scene_sfx::HERO_PARRY);
}
/// `nail_clash_tink` on the Shade's Slash: `NailParry`'s parryInvulnTimer, EnemyKillShake, the
/// parry sound (where the scene's bank has it), and the recoil the slash's direction picks.
#[inline(never)]
#[cfg_attr(target_arch = "mips", optimize(size))]
fn parry_shade(
    shade: &mut shade::World,
    attacks: &HeroAttacks,
    vitals: &hk_sim::Vitals,
    response: &mut hk_sim::NailResponse,
    player: &mut Player,
) {
    let Some(hit) = attacks.slash().filter(|hit| shade.parry(hit)) else {
        return;
    };
    nail_parry(player);
    if vitals.can_control() {
        response.contact(hero_params::nail_response(), hit.kind, hit.facing, player);
    }
}
/// NailSlash.OnTriggerEnter2D's shroom branch. Only the down slash reaches it,
/// and the hero answers with ShroomBounce instead of the ordinary Bounce, so
/// this takes the contact before the pogo targets get a look at it.
fn strike_shroom(region: &world::Region, attacks: &HeroAttacks, player: &mut Player) -> bool {
    let Some(hit) = attacks.slash().filter(|hit| hit.pogo()) else {
        return false;
    };
    for shroom in world::shrooms(region) {
        if hit.hits(shroom.bounds) {
            player.shroom_bounce(PARAMS);
            return true;
        }
    }
    false
}
/// A dash is refused for the same reasons a jump is: scripted control, a
/// dialogue, a door sequence or the bench all own the Knight.
fn locked_for_dash(focus: &hk_sim::Focus, door: &great_door::World, bench: &bench::State) -> bool {
    focus.locks_control() || dialogue::open() || door.pending() || bench.locks_control()
}
/// `Hero Death Anim` `Start`: TransitionToAudioSnapshot(`Silent`, 1.0 s) on the Music mixer.
const DEATH_MUSIC_FADE_TICKS: u16 = 60;
/// Everything that follows a hit the Knight actually took. Four call sites used
/// to repeat this and the fifth, falling out of the world, had drifted and lost
/// the dialogue cancel, so a dialogue open at that moment survived the hazard
/// respawn when every other kind of damage ended it. See docs/DAMAGE.md.
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
fn respond_to_hurt(
    hurt: hk_sim::Hurt,
    player: &mut Player,
    nail: &mut Nail,
    response: &mut hk_sim::NailResponse,
    focus: &mut hk_sim::Focus,
) {
    if hurt == hk_sim::Hurt::Died {
        unsafe {
            HK_DEATHS += 1;
        }
    }
    if hurt == hk_sim::Hurt::Ignored {
        return;
    }
    let at = [player.x, player.y];
    // ResetMotion and the Superdash FSM's HERO DAMAGED: the dash and the
    // Crystal Heart end here, so the recoil owns the Knight's motion.
    player.take_hit();
    dialogue::cancel();
    audio::hurt();
    // `Knight Damage`'s `Gen` state, on the DAMAGE event TakeDamage sends:
    // AverageShake to the camera on every hit, the dark slashes it flings and
    // its Hit Crack (hit_fx.rs). Its Hit Pt particles and the vignette flash are not
    // reproduced; the last-mask burst and steam are hurt_fx.rs.
    camera::request(camera::Shake::Average);
    // The death FSM starts hero_damage and hero_death_v2 together; the hurt
    // clip above stands in for the first. Its Initiate state bursts the slashes
    // in every direction.
    if hurt == hk_sim::Hurt::Died {
        // The run's footstep sequence ends on the killing tick, with the death clip: `interact`
        // would release it only on the next tick. (HeroController.Update stops FootstepsRun on
        // the first frame the Knight is no longer running; the dead Knight never runs.)
        audio::stop_footsteps();
        audio::hero_death();
        // `Hero Death Anim`'s `Start` (resources.assets 24938) transitions the Music mixer to
        // its `Silent` snapshot over 1 s as the death clips play: a boss song and the area music
        // fade from the killing blow, not at the respawn's load. The respawn scene applies its
        // own snapshot again (`music::respawn`).
        music::boss_silence(DEATH_MUSIC_FADE_TICKS);
        hit_fx::death(at);
        hurt_fx::death(at, player.y + PARAMS.bottom, player.facing);
    } else if hurt != hk_sim::Hurt::Blocked {
        // A shell hit sets spawnDamageEffect=false but still interrupts Focus.
        hit_fx::hit(at, player.facing);
    }
    *nail = Nail::new();
    *response = hk_sim::NailResponse::new();
    focus.interrupt();
    focus_audio::interrupt();
}
/// Every source of damage to the Knight goes through here, so a new one cannot
/// take the damage and forget the response. `hazard` routes to the respawn
/// marker instead of a recoil, and the Shade Cloak's immunity is read from the
/// player rather than passed, because no caller may forget that either.
fn apply_hurt(
    cheats: &cheats::Settings,
    vitals: &mut hk_sim::Vitals,
    player: &mut Player,
    nail: &mut Nail,
    response: &mut hk_sim::NailResponse,
    focus: &mut hk_sim::Focus,
    damage: u16,
    direction: i32,
    hazard: bool,
) -> hk_sim::Hurt {
    let hurt = cheats.hurt(
        vitals,
        VITAL_PARAMS,
        damage,
        direction,
        hazard,
        player.ignores_contact(),
    );
    respond_to_hurt(hurt, player, nail, response, focus);
    hurt
}
// `VITAL_PARAMS.max_health` and `shop::STARTING_MASKS` are two cooks of the
// same source number, and `shop::vitals` replaces the first with the shop's
// own mask total. A board nobody has touched therefore has to compose back to
// exactly the cooked base; if the two ever disagreed, every new game would
// start on the wrong number of masks and nothing else would say so.
const _: () = assert!(VITAL_PARAMS.max_health == shop::STARTING_MASKS as u16);
/// The active nail polygon against the scene's soul totems; the attack counter
/// is the swing token, so one swing pays a totem once.
fn strike_totems(scene: usize, attacks: &HeroAttacks, swing: u32) -> u16 {
    attacks
        .slash()
        .map_or(0, |hit| soul_totems::strike(scene, hit.points(), swing))
}
/// The nail and Vengeful Spirit's ball against the scene's Geo rocks. `ball_before` is the ball's box a tick ago
/// (`Cast::ball_bounds_before`).
fn strike_geo(
    geo: &mut geo::World,
    scene: usize,
    attacks: &HeroAttacks,
    ball_before: Option<[i32; 4]>,
) -> geo::Strike {
    let mut out = match attacks.slash() {
        Some(hit) => geo.strike(scene, hit.points(), |each| geo_rocks(scene, each)),
        None => geo::Strike::default(),
    };
    if let Some(ball) = attacks.iter().find(|h| h.source == hk_sim::hero_attack::Source::Fireball) {
        let ball = ball.outlined();
        let before = ball_before.map(|b| {
            let source = hk_sim::hero_attack::Source::Fireball;
            hk_sim::HeroHit::spell_box(source, b, 0, ball.facing).outlined()
        });
        let before = before.as_ref().map(|b| b.points());
        let hit = geo.strike_ball(scene, ball.points(), before, |each| geo_rocks(scene, each));
        out.hits += hit.hits;
        out.depleted += hit.depleted;
        out.payout += hit.payout;
        out.at = hit.at.or(out.at);
    }
    out
}
/// The scene's rocks, read from its admitted bank one at a time.
fn geo_rocks(scene: usize, each: &mut dyn FnMut(&geo::RockSpec<'_>)) {
    for rock in world::geo_rocks(scene) {
        let mut points = [[0; 2]; 32];
        let mut lens = [0u8; 4];
        let (mut count, mut shapes) = (0, 0);
        for shape in rock.polygons().flatten().take(4) {
            let first = count;
            for point in shape.points().flatten() {
                if count < points.len() {
                    points[count] = point;
                    count += 1;
                }
            }
            lens[shapes] = (count - first) as u8;
            shapes += 1;
        }
        let packed = rock.extra(2) as u32;
        each(&geo::RockSpec {
            source_id: rock.source_id(),
            scene: scene as u8,
            state: rock.state_id() as u8,
            x: rock.extra(0),
            y: rock.extra(1),
            bounds: rock.bounds(),
            points: &points[..count],
            lens,
            hits: packed as u8,
            per_hit: (packed >> 8) as u8,
            final_payout: (packed >> 16) as u8,
            hit_cooldown: u16::from((packed >> 24) as u8),
        });
    }
}
/// Boundary backpressure is reported separately from visual-frame cadence.
#[no_mangle]
pub static mut HK_BOUNDARY_WAIT_TICKS: u32 = 0;
#[no_mangle]
pub static mut HK_BOUNDARY_WAIT_MAX: u32 = 0;
#[no_mangle]
pub static mut HK_PAD_POLL_MAX_VBLANK_GAP: u32 = 0;
/// The first scene's load as far as the opening movies allow, run during the opening poem (intro.rs); nothing on
/// a disc without them. Cold code (`.psx_cold`), as the opening movies' calls are (intro.rs).
#[optimize(size)]
#[link_section = ".psx_cold.hk_preload_first_scene"]
fn preload_first_scene() {
    let _ = unsafe { &mut *(&raw mut ROOM_CACHE) }.preload(disc::scene_index(NEW_GAME_ENTRY.2));
}

/// The walker's read-only words, published once a tick (`HK_NAIL_BUSY` here, the actor table and the False Knight's in
/// `EnemyWorld::publish_walk_words`): raw values only, the walk expressions in the gate derive what to react to.
#[optimize(size)]
#[inline(never)]
fn publish_walk_senses(game: &frame::Game) {
    unsafe {
        HK_NAIL_BUSY = u32::from(
            !(game.nail.ready() && game.vitals.can_control() && !game.player.hard_landing()),
        );
        HK_PLAYER_VY = game.player.vy;
        HK_HEALTH_MAX = VITAL_PARAMS.max_health as u32;
    }
}

/// A dev 8 MiB build (host/dev_ram.py) keeps buffers above 0x80200000. On a retail console that RAM is a mirror of
/// the 2 MiB below it, so they would land on the kernel: stop with a BREAK (the fault the gates count) before anything
/// runs. The probe writes a word 2 MiB above one of its own statics: on a mirror that store changes the static; on a
/// dev kit it lands in RAM nothing uses (the moved buffers sit at the bottom of the upper 6 MiB).
#[cfg(feature = "dev-ram-8m")]
fn require_dev_ram() {
    static mut PROBE: u32 = 0;
    const MARK: u32 = 0x4445_5638;
    let low = &raw mut PROBE;
    let high = (low as usize + 0x20_0000) as *mut u32;
    // SAFETY: `low` is this function's own static; `high` is either its mirror or unused dev-kit RAM.
    let mirrored = unsafe {
        low.write_volatile(MARK);
        high.write_volatile(!MARK);
        low.read_volatile() != MARK
    };
    if mirrored {
        panic!()
    }
}

/// The display and the frame buffers, once, at the top of `main`. Boot-only code (psoxide-boot.ld's
/// `.text.boot_only.*`, run from the module pool, where psx-rt's `__boot_entry` put it): its one caller is `main`,
/// which runs once and calls it before the title module installs there.
#[inline(never)]
#[optimize(size)]
#[cfg_attr(target_arch = "mips", link_section = ".text.boot_only.hk_psx.boot_display")]
fn boot_display() -> DoubleBuffer {
    gpu::init(VideoMode::Ntsc, Resolution::R320X240);
    psx_rt::interrupts::install_vblank_counter();
    DoubleBuffer::new(Resolution::R320X240)
}

/// What `main` does once between the display and the title: the card survey, the pad's first poll, the boot
/// splash, the slot lines, the SPU reset, the disc's directory and the world sounds the title plays. Boot-only
/// code as `boot_display` (one caller, `main`, before `title::open` installs the title module over the pool); the
/// slot lines it returns point into `slot_text` or at string constants, which stay resident.
#[inline(never)]
#[cfg_attr(target_arch = "mips", link_section = ".text.boot_only.hk_psx.boot_prefix")]
fn boot_prefix<'a>(
    fb: &mut DoubleBuffer,
    slot_text: &'a mut [[u8; 16]; save::PROFILES],
) -> ([save::Slot; save::PROFILES], Option<save::Fault>, [&'a str; save::PROFILES]) {
    gpu::set_draw_area(0, 0, 319, 239);
    gpu::set_draw_offset(0, 0);
    // The card is read before the pad sampler exists: SIO0 is not yet shared.
    let (slots, card_fault) = save::survey();
    // A launcher leaves the pad in whatever mode its last program used: the first poll asks
    // for analog and locks it (the Analog button then cannot flip it mid-play). Only now that
    // the card is done with SIO0. The game reads sticks as a second d-pad and buttons, so a
    // digital pad plays too.
    let _ = input::poll_bits();
    // The PSoXide boot splash, before anything of the title: after the card (the splash polls the pad) and
    // before the first CD read. Its code runs from the module pool, where psx-rt's `__boot_entry` put it
    // before `_start` (which flushes the whole I-cache before `main`).
    presentation::boot_splash(fb);
    // Each slot's one line on the save screen (save.rs `slot_lines`, boot-only code).
    let slot_lines = save::slot_lines(&slots, slot_text);
    audio::init();
    // The disc's directory, once, by boot-only code (disc.rs `boot_init`, run from the module pool, so before the
    // title module installs there). Retried until it reads: no scene loads without it, and nothing after boot can.
    while unsafe { &mut *(&raw mut ROOM_CACHE) }.boot_init().is_err() {}
    // Before the title: it plays two of these. A failed read is retried by
    // bootstrap's prepare_ambience, so it only costs the title its clips.
    let _ = unsafe { &mut *(&raw mut ROOM_CACHE) }.prepare_world_sfx();
    (slots, card_fault, slot_lines)
}

/// In a section of its own at the front of the text (`.psx_hot`, sdk/psoxide.ld): the game loop's code is not
/// quite the same in the shipping build and the route-input twin (register allocation differs with the features),
/// so the hot-text layout cannot bind it; placed here, it sits at the same address in both builds and ahead of the
/// laid-out text, which `psoxide-pgo place` then lays out from where it really starts (docs/HOT-TEXT.md). Aligned
/// to 64 bytes: psx-rt's `_start` ahead of it is 1,040 bytes in both builds on the scene core, so `main` starts at
/// 0x80010440 in each. It was 1 KB while `_start` weighed 956 (twin) and 972 (ship) bytes; once `_start` passed
/// 1 KB that alignment left 1,008 bytes of padding. The link pins the address (host/code_modules.py
/// `MAIN_ADDRESS`), so a `_start` that moves `main` in one build fails both links instead of splitting them.
#[no_mangle]
#[link_section = ".psx_hot.00_main"]
#[rustc_align(64)]
fn main() {
    #[cfg(feature = "dev-ram-8m")]
    require_dev_ram();
    #[cfg(feature = "dev-ram-8m")]
    enemies::clear_dev_trees();
    let mut fb = boot_display();
    presentation::start(&mut fb);
    // The renderer's working storage lives for the whole program in this
    // frame, inside the 48 KiB stack reservation (measured peak about 32 KiB,
    // boss-fight), rather than in .bss: see render::RenderScratch.
    let mut render_scratch = core::mem::MaybeUninit::<render::RenderScratch>::uninit();
    unsafe {
        render::bind_scratch(render_scratch.as_mut_ptr());
    }
    // Everything once before the title (`boot_prefix`, boot-only code).
    let mut slot_text = [[0u8; 16]; save::PROFILES];
    let (slots, card_fault, slot_lines) = boot_prefix(&mut fb, &mut slot_text);
    let profile_fault = card_fault.map_or("", |f| f.message());
    // The title's code (an overlay, title.rs) and the title art follow it on the disc, in that order;
    // menu::run uploads the art to VRAM before anything else takes the arena.
    let opened = title::open(unsafe { &mut *(&raw mut ROOM_CACHE) });
    let art = unsafe { &mut *(&raw mut ROOM_CACHE) }.menu_art().ok();
    // The art the game uploads once, from the same chunk while it is staged.
    if let Some(boot) = art {
        lifeblood::upload(boot);
    }
    // A disc that would not give the title's code starts a game with the settings a fresh card has.
    let (settings, profile) = if opened {
        title::run(&mut fb, art, &slot_lines, profile_fault)
    } else {
        (menu::Settings::new(), 0)
    };
    focus_audio::set_volume(settings.sfx);
    if opened {
        title::loading(&mut fb);
    }
    // PlayerData and SceneData, from the record itself rather than from `saved`
    // below: a stale spawn point is no reason to un-buy what the player paid
    // for. An HKS4 or HKS5 record is migrated on the way (`save::migrate`), whose
    // code rides the title's module, so this runs under the loading
    // screen and before `title::close`.
    let used = match slots[profile] {
        save::Slot::Used(s) => {
            script::boot(persist::load(&s, profile));
            true
        }
        _ => false,
    };
    if opened {
        // The pool is the rooms' from here: the first scene's modules install into it.
        title::close();
    }
    #[cfg(feature = "card-diag")]
    card_diag::run(&mut fb);
    #[cfg(feature = "audio-probe")]
    audio_probe::run(unsafe { &mut *(&raw mut ROOM_CACHE) }, &mut fb);
    let saved = match slots[profile] {
        save::Slot::Used(s) => Some(s),
        _ => None,
    }
    // A record from another disc build may name a slot this catalogue lacks.
    .filter(|s| {
        (s.region as usize) < disc::REGION_COUNT
            && world::scene_of(s.region as usize) == s.scene as usize
    });
    // A new game on a disc that carries the movies plays them first (intro.rs) and carries on from here
    // when they are over: the title's choices, the card's slots and everything loaded stay as they are.
    // The first scene's atlases go up while the poem plays: none of them may lie where the movies draw.
    #[cfg(feature = "intro")]
    const _: () = assert!(!disc::scene_clobbered(disc::scene_index(NEW_GAME_ENTRY.2)));
    if saved.is_none() {
        if let Some(boot) = art {
            // While the poem plays the first scene's load goes as far as the movies allow (disc.rs `preload`).
            intro::play(boot, &mut fb, (settings.screen_x, settings.screen_y), preload_first_scene);
        }
    }
    let pd = player_data::store();
    // Sly's half of PlayerData before the charm board, and both before the
    // first Vitals: a mask a shard fuse bought is `maxHealthBase` and Fragile
    // Heart adds to it, so the base has to be in place before anything reads
    // the composed max_health. Values the shop's record cannot hold start the
    // shelf afresh, as a record `shop::State::restore` refuses does.
    shop::boot(used.then(|| pd.shop(shop::STARTING_MASKS, shop::SOUL_PER_VESSEL)).flatten());
    charms::boot(used.then(|| pd.charms()), settings.cheats.charms);
    // Each NPC's conversation cursor, for the same reason: a stale spawn point
    // is no reason to make Elderbug introduce himself again.
    if used {
        dialogue::restore_met(pd.get(player_data::PORT_NPC_CURSORS) as u32);
    }
    let cache = unsafe { &mut *(&raw mut ROOM_CACHE) };
    let mut game = frame::Game {
        player: Player::spawn(SPAWN.0, SPAWN.1),
        vitals: settings.cheats.new_vitals(VITAL_PARAMS),
        nail: Nail::new(),
        nail_response: hk_sim::NailResponse::new(),
        thunk: hk_sim::terrain_thunk::TerrainThunk::new(),
        focus: hk_sim::Focus::new(),
        dream: hk_sim::DreamNail::new(),
        cast: hk_sim::Cast::new(),
        state: world::State::new(),
        reveals: reveal_masks::State::new(),
        enemies: enemies::EnemyWorld::new(),
        door: great_door::World::new(),
        shade: shade::World::new(),
        bench: bench::State::new(),
        camera: camera::Camera::new(),
        look: look_pose::LookPose::new(),
        geo: unsafe { &mut *(&raw mut GEO_WORLD) },
        life: unsafe { &mut *(&raw mut LIFE_WORLD) },
        props: unsafe { &mut *(&raw mut PROPS_WORLD) },
        pickups: unsafe { &mut *(&raw mut PICKUPS_WORLD) },
        settings,
        pause_menu: pause::State::new(),
        // Sly's counter. The shelf itself is `shop::state()`, because the charm
        // half of a purchase lands in `charms::state()` and the two must agree.
        shop_screen: shop::Screen::new(),
        paused: false,
        start_held: false,
        inventory_held: false,
        prev_pad: ButtonState::from_bits(0),
        save_ui: save_ui::Ui::Idle,
        save_after_card: false,
        save_requested: None,
        quitting: false,
        respawn: None,
        safe: (SPAWN.0, SPAWN.1, 0usize),
        safe_facing: 1,
        safe_on_landing: false,
        attacks: 0,
        scene_ticks: 0,
        gate_cooldown: 0,
        exit: None,
        death_hold: 0,
        region_id: 0,
        view: 0,
        wake: false,
    };
    if gate_tour::active() {
        game.settings.cheats.invincible = true;
    }
    cheats::publish(game.settings.cheats);
    // Continue: stand at the saved bench with the saved wallet and Great Door hits.
    if let Some(s) = saved {
        game.respawn = Some((s.scene as usize, s.seat, s.facing, s.region as usize));
        game.region_id = s.region as usize;
        game.player = Player::spawn(s.seat[0], s.seat[1]);
        game.player.facing = s.facing;
        game.safe = (s.seat[0], s.seat[1], game.region_id);
        game.safe_facing = s.facing;
        game.geo.restore_wallet(s.geo, geo::GEO_PARAMS);
        game.door.restore(s.door_hits);
        game.shade.restore(s.shade);
        game.shade.carry(None);
    } else if world::scene_of(NEW_GAME_ENTRY.2) == 0 && !menu::skip_drop() {
        // A new game enters King's Pass the way the source does: `GameManager.OnWillActivateFirstLevel`
        // sets the entry gate to `top1` (Tutorial_01, (34.5, 93.5)) and the Knight drops down the
        // shaft onto the ledge his death respawn marker (SPAWN) stands on. Dying before a bench
        // still respawns at the marker, which `game.safe` keeps. Every build does this, with or
        // without the opening movies (intro.rs). The one exception is a test disc (`route-input`):
        // holding L1 R1 L2 R2 while the save slot is chosen starts him on the ledge instead. The
        // recorded routes (tools/tapes) are bit-exact from that ledge, and the drop's own frame
        // timing, title card and region binds cannot be made to match the ones they were recorded in.
        game.player = Player::spawn(NEW_GAME_ENTRY.0, NEW_GAME_ENTRY.1);
        game.region_id = NEW_GAME_ENTRY.2;
        // Tutorial_01's `Initial Fall Impact` takes this fall's landing (hard_landing.rs).
        hard_landing::arm_opening_crash();
    }
    // After the Game exists, whether or not a save loaded: a new game hands
    // over an empty store and changes nothing.
    persist::apply(&mut game.state, game.geo, game.life);
    let mut frame = 0u32;
    let mut scene_ticks_scene = usize::MAX;
    let mut entry_gate: Option<usize> = None;
    let mut scene_npcs: [Option<(usize, world::Npc)>; 4] = [None; 4];
    let mut scene_npcs_scene = usize::MAX;
    let mut vram = vram_cache::Cache::new();
    let mut sim_clock = psx_rt::interrupts::vblank_count();
    // Simulation ticks at 60 Hz on the shared psx-tick clock with unbounded
    // catch-up. `sim_clock` stays the VBlank of the last tick run (input
    // stamps, rendering and presentation read it); every place that resets it
    // realigns the clock to the tick after it.
    let mut hk_clock = psx_tick::FixedClock::new(
        psx_tick::TickConfig::new(psx_tick::TickRate::HZ60),
        sim_clock.wrapping_add(1),
    );
    let mut initial = true;
    // A scene-gate load has resumed and its region setup has not yet published gameplay.
    let mut load_published_pending = false;
    // Timer1 counts HBlanks for frame-pacing telemetry only.
    psx_io::timers::set_mode(psx_io::timers::Timer::Timer1, 0x0100);
    'region: loop {
        if initial {
            unsafe {
                HK_GAME_MODE = 2;
            }
            gpu::draw_sync();
            while cache
                .prepare_ambience()
                .and_then(|_| cache.select(game.region_id))
                .is_err()
            {
                unsafe {
                    HK_GAME_MODE = 3;
                }
                vram = vram_cache::Cache::new();
                cache.reset_bootstrap();
                let opened = title::open(cache);
                let art = cache.menu_art().ok();
                if opened {
                    title::restore(art);
                    title::retry(&mut fb);
                    title::loading(&mut fb);
                    title::close();
                }
            }
            // Atlas bytes were verified/uploaded before the initial scene
            // was admitted. Every spatial view in this scene stays live.
            vram.admit_scene(game.region_id, cache.atlases_ready());
            vram.activate(game.region_id);
            // The Geo and Runner banks were streamed and uploaded by
            // prepare_ambience above, before any scene took the arena they
            // stage through; only their levels are applied here.
            hud::upload();
            dialogue::upload();
            props::upload();
            shade::upload();
            ability_art::upload();
            geo_audio::set_volume(game.settings.sfx);
            runner_audio::set_volume(game.settings.sfx);
            initial = false;
            sim_clock = psx_rt::interrupts::vblank_count();
            hk_clock.realign(sim_clock.wrapping_add(1));
            input::start(sim_clock);
            #[cfg(feature = "load-log")]
            input::log_resume();
            load_published_pending = true;
        }
        // Region entry follows a scene load or a boundary crossing without a
        // poll since the last frame. Service the pad around each bank-driven
        // pass so no stretch between polls approaches a VBlank.
        input::checkpoint();
        let r = &world::resident(game.region_id)
            .expect("admitted world metadata covers the selected region");
        let meta_region = cache
            .world_region_index(game.region_id)
            .expect("admitted world metadata covers the selected region");
        assert!(ambience::set_scene(r.scene as u8));
        music::enter_scene(r.scene);
        // The view's cooked NPC, read once: the bank record cannot change while
        // this region is resident, and the tick and the draw both want it.
        // One per view, which host/regions.py refuses to exceed.
        // Sly's `Active?` and Cornifer's `Init` read PlayerData as their rooms load (dialogue::npc_enter_scene).
        if scene_npcs_scene != r.scene {
            dialogue::npc_enter_scene(r.scene);
            // `SceneManager.Start`: the scene joins `scenesVisited` (game_map.rs).
            game_map::visit(r.scene);
        }
        let region_npc = world::npcs(r).next().filter(|n| !dialogue::npc_gone(r.scene, n.source_id));
        // Every NPC of the scene and its view, once per scene: one standing in a
        // neighbouring view is drawn when the camera shows it.
        if scene_npcs_scene != r.scene {
            scene_npcs = [None; 4];
            let mut n = 0;
            world::scene_npcs(r.scene, input::checkpoint, |slot, npc| {
                if n < scene_npcs.len() && !dialogue::npc_gone(r.scene, npc.source_id) {
                    scene_npcs[n] = Some((slot, npc));
                    n += 1;
                }
            });
            scene_npcs_scene = r.scene;
        }
        game.enemies.sync_region(r);
        if game
            .reveals
            .scene_ready(r.scene, world::reveal_masks(r.scene))
        {
            game.reveals.restore_revealed(persist::secrets(r.scene));
            // A mask a secret uncovers follows that secret's broken bit.
            let base = r.scene * world::BREAKABLES_PER_SCENE;
            game.reveals
                .restore_driven(&|local| game.state.broken(base + local));
        }
        input::checkpoint();
        let bank = vram.activate(game.region_id);
        // The first frame renders before the first tick: seat the camera in a
        // new scene now (a view change inside one scene leaves it be).
        let hero = frame::camera_hero(&game);
        game.camera.seat(r, &hero, &|id| game.state.broken(id));
        // Draw the view the camera needs, which a camera lock or the follow
        // lag can make a neighbour of the Knight's (disc::Cache::camera_view).
        let mut rv = bind_view(cache, &mut game, bank, r.scene);
        input::checkpoint();
        game.state.apply(&rv);
        apply_reveal_masks(&game.reveals, &rv);
        input::checkpoint();
        geo_render::apply(game.geo, &mut game.state, game.region_id, game.view);
        lifeblood::apply(game.life, &mut game.state, game.region_id, game.view);
        props::apply(game.view);
        lift::hide(game.view);
        pickups::apply(game.view);
        great_door::apply(&game.door, &mut game.state, game.region_id);
        battle_gates::apply(&mut game.state, game.region_id, game.view);
        blocker_terrain::apply(&mut game.state, game.region_id);
        lift::apply(&mut game.state, game.region_id);
        if load_published_pending {
            load_published_pending = false;
            if input::lock_requested() {
                sim_clock = input::lock_resume(sim_clock);
                hk_clock.realign(sim_clock.wrapping_add(1));
                input::seed_latency();
            }
            #[cfg(feature = "load-log")]
            input::log_published();
        }
        unsafe {
            HK_GAME_MODE = 1;
            HK_REGION_ID = game.region_id as u32 + 1;
        }
        let scene_ticks_scene_changed = scene_ticks_scene != r.scene;
        if scene_ticks_scene != r.scene {
            game.scene_ticks = 0;
            scene_ticks_scene = r.scene;
        }
        // The Shade's `Init` reads its casts and Fireball Level from PlayerData.
        game.shade.enter_scene(r.scene, {
            let pd = player_data::store();
            let byte = |f| pd.get(f).clamp(0, 255) as u8;
            hk_sim::shade::Spells {
                fireball: byte(player_data::SHADE_FIREBALL_LEVEL),
                mp: byte(player_data::SHADE_MP),
            }
        });
        // `Lift Control`'s `Pause` waits for the Knight to be placed; `Init` then reads his y.
        if scene_ticks_scene_changed {
            lift::enter_scene(r.scene, game.player.y);
        }
        game.props.enter_scene(r.scene, |local| {
            persist::get(persist::Kind::Grub, r.scene, local).is_some()
        });
        game.pickups.enter_scene(r.scene, &|local| {
            persist::get(persist::Kind::Pickup, r.scene, local).is_some()
        });
        unsafe {
            HK_GRUBS = persist::count(persist::Kind::Grub) as u32;
        }
        if scene_ticks_scene_changed {
            title_card::enter_scene(r.scene);
            hud::geo_refresh(game.geo.wallet());
        }
        let mut pending_target: Option<usize> = None;
        // The gate the prefetch is reading for (index into the scene's gate list).
        let mut predicted: Option<usize> = None;
        // A new scene: the gate the Knight arrived by is found at the first
        // guess. Only a gate sets the cooldown, so a boot or a respawn at a
        // bench has no arrival gate to hold back: excluding the nearest gate
        // there kept a Knight who walks straight to it from ever prefetching.
        if scene_ticks_scene_changed {
            entry_gate = (game.gate_cooldown > 0).then_some(usize::MAX);
        }
        let mut boundary_ticks = 0u32;
        let mut spatial_target = false;
        loop {
            let mut target = pending_target.take();
            let room = cache.room();
            input::checkpoint();
            render::mark_frame_start();
            gate_probe::frame(game.door.shade());
            emit::frame_begin(frame);
            emit::stage_begin(stage::RENDER);
            // The camera this frame draws with. The simulation ticks below read
            // their own (frame::simulate), so behaviour does not follow the
            // frame rate.
            let camera = game.camera.position();
            // Rebind only when the camera has left the drawn view's range.
            let c = rv.camera;
            if camera.0 < c[0]
                || camera.0 > c[2]
                || camera.1 < c[1]
                || camera.1 > c[3]
                || render::bound_view() != game.view
            {
                rv = bind_view(cache, &mut game, bank, r.scene);
            }
            if game.view != game.region_id {
                unsafe {
                    HK_VIEW_ELSEWHERE_FRAMES = HK_VIEW_ELSEWHERE_FRAMES.wrapping_add(1);
                }
            }
            // An NPC of another view the camera shows (sprite within a screen
            // plus a margin of its centre), drawn from its own view's room.
            let other = scene_npcs.iter().flatten().find(|(slot, n)| {
                *slot != game.region_id
                    && (n.position[0] - camera.0).abs() < NPC_REACH[0]
                    && (n.position[1] - camera.1).abs() < NPC_REACH[1]
            });
            let other_room = other.and_then(|(slot, _)| cache.room_for(*slot));
            let other_npc = other
                .zip(other_room.as_ref())
                .map(|((_, n), room)| (*n, room));
            // Myla's hum belongs to her scene, whichever view the camera is in; then the frame's loudest loop.
            scene_sfx::frame_loops(
                camera,
                scene_npcs.iter().flatten().next().map(|(_, n)| n.position),
            );
            // The break particles' one pass for the ticks since the last picture (world.rs).
            game.state.tick_break_particles(r, &room);
            let prims = frame::render(
                &mut game, r, &rv, &room, other_npc, &mut fb, region_npc, camera, sim_clock,
            );
            emit::counter(counter::TRI_PRIMITIVES, prims * 2);
            emit::stage_end(stage::RENDER);
            emit::stage_begin(stage::PRESENT);
            // The final list goes to the presenter, which moves the draw side and carries the flip.
            presentation::submit_final(render::final_head());
            let mut ticks = 0;
            // Idle time before the next simulation tick can already prepare
            // the current camera/state. A later changed state rejects/replaces
            // it through the same exact-key validation as any other prefix.
            let mut coverage_clock = sim_clock.wrapping_sub(1);
            // A region crossing a tick asked for is taken before the next tick, not at the end of a frame whose
            // length is the layout's: a Knight falling out of Fungus1_01b's region 727 kept its clip for up to six
            // more ticks on one disc and fell through the y 5 floor of the next (greenpath-west, lib-p7h). Once a
            // tick asks for a crossing the frame simulates no more and ends at its flip.
            let mut crossing = false;
            loop {
                // An earlier chunk may still be walking: kick the final list as
                // soon as the channel is free, then queue the display only
                // after that final list (including HUD) has reached GP0; the
                // IRQ then also waits for raster completion at a true VBlank edge.
                presentation::checkpoint();
                // A completed flip is not permission to start another expensive
                // render while sampled input still waits for simulation. Drain
                // the observed VBlanks first, including ticks spent rendering.
                if presentation::queued()
                    && !psx_rt::present::is_flip_pending()
                    && (crossing || sim_clock == psx_rt::interrupts::vblank_count())
                {
                    break;
                }
                input::checkpoint();
                let _ = cache.pump(); // Detailed errors remain in the CD markers.
                input::checkpoint();
                let now = psx_rt::interrupts::vblank_count();
                // A simulation slower than real time skips ticks rather than
                // trail its input without bound (the input queue once faulted
                // here, standing still in Crossroads_37).
                if let Some(tick) = input::bound_lag(now) {
                    sim_clock = tick;
                    hk_clock.realign(tick.wrapping_add(1));
                }
                while !crossing && hk_clock.due(now) {
                    sim_clock = hk_clock.next_due().wrapping_sub(1);
                    let raw = enemies::roar_lock(gate_tour::pad(input::consume(sim_clock)));
                    // Menus, dialogue and the shop read the pad as polled; the
                    // Knight's simulation reads it through the original's latency.
                    let pad = ButtonState::from_bits(raw);
                    let delayed = ButtonState::from_bits(input::hero_latency(raw));
                    gate_tour::tick(game.door.pending());
                    // The source scene has ended. A rendered-frame catch-up must
                    // not simulate the destination player against outgoing terrain.
                    if target.is_some_and(|id| world::scene_of(id) != r.scene) {
                        game.start_held = pad.is_held(button::START);
                        game.inventory_held = pad.is_held(input::bind::INVENTORY);
                        game.player.was_jump = pad.is_held(button::CROSS);
                        continue;
                    }
                    let ui_consumed =
                        frame::interact(&mut game, r, region_npc, pad, target.is_some());
                    let menu = ui_consumed || frame::menu_reads_pad(&game);
                    let hero = if menu { pad } else { delayed };
                    let ready_crossing = spatial_target
                        && target.is_some_and(|id| cache.is_ready(id) && vram.ready(id))
                        && world::contains(r.collision_bounds, game.player.x, game.player.y);
                    // The development reset: only a test disc's Cheats page has its row (pause.rs
                    // `reset_row`). Both builds link it, as a code module read when it is confirmed.
                    let reset = game.pause_menu.reset_requested;
                    if target.is_some() && !ready_crossing && !reset {
                        boundary_ticks = boundary_ticks.saturating_add(1);
                        unsafe {
                            HK_BOUNDARY_WAIT_TICKS = HK_BOUNDARY_WAIT_TICKS.saturating_add(1);
                            HK_BOUNDARY_WAIT_MAX = HK_BOUNDARY_WAIT_MAX.max(boundary_ticks);
                        }
                        continue;
                    }
                    boundary_ticks = 0;
                    if spatial_target {
                        target = None;
                        spatial_target = false;
                    }
                    let room = cache.room();
                    emit::task_begin(task::FIXED_UPDATE);
                    emit::stage_begin(stage::UPDATE);
                    if reset {
                        game.pause_menu.reset_requested = false;
                        sim_clock = frame::reset_session(&mut game, &mut target, sim_clock);
                        hk_clock.realign(sim_clock.wrapping_add(1));
                    } else if !game.paused && !ui_consumed && {
                        // `Death Crack` runs through the hit stop: it is not scaled by time.
                        hurt_fx::tick_unscaled();
                        // A world stop (`hit_stop`) and the Knight's own freeze run on real time side by side.
                        if hit_stop::tick() {
                            game.vitals.freeze_ticks = game.vitals.freeze_ticks.saturating_sub(1);
                            false
                        } else {
                            !game.vitals.tick()
                        }
                    } {
                        frame::simulate(
                            &mut game,
                            r,
                            &room,
                            cache,
                            meta_region,
                            hero,
                            &mut target,
                            &mut spatial_target,
                        );
                        #[cfg(feature = "tick-log")]
                        input::log_tick(!menu);
                        #[cfg(feature = "tour-walk")]
                        gate_tour::walk(&mut game.player, r.scene);
                    } else {
                        #[cfg(feature = "tick-log")]
                        input::log_tick(false);
                    }
                    game.enemies.publish_walk_words(r.scene, game.player.x, game.player.y);
                    publish_walk_senses(&game);
                    if let Some((x, y, hp)) = game.enemies.actor_state(0, 12546) {
                        unsafe {
                            HK_CRAWLER_X = x;
                            HK_CRAWLER_Y = y;
                            HK_CRAWLER_HP = hp as i32;
                        }
                    }
                    // Crossroads_01 "Climber" (HealthManager level37:5145), for route telemetry.
                    if let Some((x, y, hp)) = game.enemies.actor_state(2, 5145) {
                        unsafe {
                            HK_CLIMBER_X = x;
                            HK_CLIMBER_Y = y;
                            HK_CLIMBER_HP = hp as i32;
                        }
                    }
                    let mut cut = 0u32;
                    for (i, p) in world::region_grass(r).take(32).enumerate() {
                        if game.state.cut(p.state) {
                            cut |= 1 << i;
                        }
                    }
                    unsafe {
                        HK_GRASS_CUT_MASK = cut;
                        HK_NAIL_ATTACK_COUNT = game.attacks;
                        HK_HEALTH = game.vitals.health as u32;
                        HK_BLUE_HEALTH = game.vitals.blue_health as u32;
                        HK_SOUL = game.vitals.soul as u32;
                        HK_SIM_TICKS = input::CONSUMED;
                        HK_SIM_PAD = input::CONSUMED_PAD;
                        HK_PLAYER_X = game.player.x;
                        HK_PLAYER_Y = game.player.y;
                        HK_SAFE = [game.safe.0, game.safe.1];
                        HK_PLAYER_FACING = game.player.facing;
                        HK_WALK_READY = u32::from(
                            game.player.grounded && game.player.hard_land == 0 && !game.door.pending(),
                        );
                        HK_FOCUS_LOCKED = u32::from(game.focus.locks_control());
                    }
                    #[cfg(feature = "trace")]
                    trace::publish(&game, r.scene, game.region_id);
                    game.prev_pad = hero;
                    music::tick_regions(game.player.x, game.player.y);
                    emit::stage_end(stage::UPDATE);
                    emit::task_end(task::FIXED_UPDATE);
                    ticks += 1;
                    input::checkpoint();
                    // A crossing that is not ready yet waits at the frame's end (pending_target) as before.
                    crossing = spatial_target && target.is_some();
                }
                // Final DMA has drained, so CPU-only work may reuse packet
                // RAM while the GPU finishes its copied commands. Reflect the
                // next tick's visual state before preparing its BACK prefix.
                // The renderer stops at source boundaries when the flip arrives
                // and validates exact camera/state again before using a prefix.
                if sim_clock != coverage_clock
                    && target.is_none()
                    && presentation::queued()
                    && psx_rt::present::is_flip_pending()
                {
                    coverage_clock = sim_clock;
                    game.state.apply(&rv);
                    apply_reveal_masks(&game.reveals, &rv);
                    geo_render::apply(game.geo, &mut game.state, game.region_id, game.view);
                    lifeblood::apply(game.life, &mut game.state, game.region_id, game.view);
                    // The same bindings, in the same order, as frame::render: a
                    // view with a prop or pickup otherwise snapshots a different
                    // set of hidden draws here and its prefix can never match.
                    props::apply(game.view);
                    lift::hide(game.view);
                    pickups::apply(game.view);
                    great_door::apply(&game.door, &mut game.state, game.region_id);
                    battle_gates::apply(&mut game.state, game.region_id, game.view);
                    blocker_terrain::apply(&mut game.state, game.region_id);
                    lift::apply(&mut game.state, game.region_id);
                    let next_camera = game.camera.position();
                    // begin_deferred_swap already selected the future draw side.
                    // No draw-target writes, uploads or GPU kicks occur here.
                    unsafe {
                        spstack::sim(|| {
                            render::prepare_back_prefix(
                                next_camera,
                                fb.draw_origin().1,
                                cache.coverage(),
                            )
                        })
                    };
                }
                present_spin(sim_clock, cache);
            }
            presentation::finish();
            render::finish_gpu_frame();
            hk_clock.end_frame();
            emit::counter(counter::SIM_TICKS, ticks);
            emit::stage_end(stage::PRESENT);
            emit::counter(counter::VISUAL_FRAMES, 1);
            #[cfg(feature = "emulator-telemetry")]
            if frame % 30 == 0 {
                log_state(frame, &game.player, prims);
            }
            frame = frame.wrapping_add(1);
            // Install the approached room's code from its prefetched chunk,
            // a slice per frame (modules.rs).
            game.shade.carry(Some(r.scene));
            game.carry_streamed_art(r.scene);
            // Into the scene a gate leads to as soon as the Knight has chosen it, so the gate reads it.
            game.carry_ability_art(target.map_or(r.scene, world::scene_of));
            modules::service();
            // A room whose stream is read after its gate checks it a slice per frame (disc.rs `tail_service`).
            disc::tail_service(4096);
            // Guess the next gate every fourth frame and let the drive read
            // that scene ahead; an exit fade has already named its gate.
            if game.exit.is_none() && frame & 3 == 0 && target.is_none() {
                let next = if cfg!(feature = "prefetch-oracle") {
                    gate_tour::upcoming().map(|(_, region)| disc::scene_index(region))
                } else {
                    // A room with almost no arena slack can stage little under its own scene, so
                    // its next group is read ahead from farther (into spare VRAM pages).
                    let radius = if cache.tight() { TIGHT_RADIUS } else { PREFETCH_RADIUS };
                    game.state
                        .predict_gate(
                            r.scene,
                            &game.player,
                            predicted,
                            &mut entry_gate,
                            radius,
                        )
                        .and_then(|(i, g, distance)| {
                            // Only near a gate: a read costs the CPU its sector
                            // drain, so the drive reads for the gate the Knight is
                            // about to reach, not for every gate he passes far off.
                            (distance <= radius).then(|| {
                                predicted = Some(i);
                                disc::scene_index(g.target_region)
                            })
                        })
                };
                if let Some(scene) = next {
                    disc::prefetch_hint(scene);
                }
            }
            // The write holds the CPU for longer than a video period, so the
            // "Saving" notice has to be on screen first (save_ui.rs).
            if game.save_ui.armed() {
                let format = matches!(game.save_ui, save_ui::Ui::Saving { format: true, .. });
                let s = game.save_requested.take();
                // Card frames share SIO0 with the pad: bracket the write like a scene load
                // so the sampler drops the polls it cannot take instead of faulting.
                input::begin_scene_load(sim_clock);
                input::begin_blocking_transfer();
                let written = match &s {
                    Some(s) => save::write(
                        profile,
                        s,
                        player_data::store(),
                        persist::store().items(),
                        format,
                    ),
                    None => Err(save::Fault::Other),
                };
                if game.quitting {
                    // Quit to Menu: written, or no card to write to (nothing to keep, as on a
                    // console without one), and the program starts again at its title. Any
                    // other fault is shown and the game goes on, so a bad card never costs
                    // the player the run they meant to keep.
                    game.quitting = false;
                    // The failure notice is drawn and closed outside the pause list.
                    game.paused = false;
                    match written {
                        Ok(()) | Err(save::Fault::NoCard) => quit::to_title(),
                        Err(fault) => game.save_ui.fail(fault),
                    }
                } else {
                    game.save_ui.finish(written);
                }
                sim_clock = input::end_scene_load();
                hk_clock.realign(sim_clock.wrapping_add(1));
                input::seed_latency();
                let held = ButtonState::from_bits(input::held_buttons());
                game.player.was_jump = held.is_held(button::CROSS);
                game.start_held = held.is_held(button::START);
                game.inventory_held = held.is_held(input::bind::INVENTORY);
            }
            if let Some(id) = target {
                if !cache.is_ready(id) {
                    assert!(
                        world::scene_of(id) != r.scene,
                        "spatial region not resident"
                    );
                    audio::stop_footsteps();
                    focus_audio::interrupt();
                    unsafe {
                        HK_GAME_MODE = 2;
                    }
                    // Revoke all world views before scene metadata/geometry
                    // arenas are reused. This increments even when a retry
                    // admits the same scene at the same address.
                    game.state.begin_world_admission();
                    sim_clock = scene_transition::load(
                        cache,
                        &mut vram,
                        id,
                        sim_clock,
                        fb.display_origin().1,
                        fb.draw_origin().1,
                    )
                    .expect("scene gate load");
                    // The entry's blackout hold ran while the load finished.
                    game.door.credit_hold(
                        (unsafe { scene_transition::HK_GATE_BLACK_CREDIT } * 5 / 6).min(255) as u16,
                    );
                    hk_clock.realign(sim_clock.wrapping_add(1));
                    input::seed_latency();
                    #[cfg(feature = "load-log")]
                    input::log_resume();
                    load_published_pending = true;
                    let held = ButtonState::from_bits(input::held_buttons());
                    game.player.was_jump = held.is_held(button::CROSS);
                    game.start_held = held.is_held(button::START);
                    game.inventory_held = held.is_held(input::bind::INVENTORY);
                }
                // Every spatial view within the selected scene remains resident.
                if vram.ready(id) && matches!(cache.try_select(id), Ok(true)) {
                    game.region_id = id;
                    continue 'region;
                }
                pending_target = Some(id);
            }
        }
    }
}

/// The present loop's idle wait: nothing to simulate until the next VBlank,
/// the frame's final list still draining or its flip still queued. Returns on
/// a new VBlank, when the flip is queued (the loop may prebuild the next
/// frame then) or lands. Its own function so psoxide-pgo measure
/// --wait-range can name it (the loop around it calls out and stores, so the
/// wait-loop detector counts it as work). A flip whose GPU never signals is
/// written by hand after FLIP_TIMEOUT_VBLANKS instead of waiting forever.
#[inline(never)]
fn present_spin(sim_clock: u32, cache: &mut disc::Cache) {
    let queued = presentation::queued();
    loop {
        presentation::checkpoint();
        input::checkpoint();
        if psx_rt::interrupts::vblank_count() != sim_clock || presentation::queued() != queued {
            return;
        }
        if queued && !psx_rt::present::is_flip_pending() {
            return;
        }
        if presentation::flip_overdue() {
            presentation::force_flip();
            return;
        }
        // Idle until the flip: hash the approached room's prefetched chunks
        // in small slices so the gate need not (disc.rs).
        render::warm_step(2);
        disc::preverify_step(256);
    }
}

/// How far an NPC's position may be from the camera and still be drawn from a
/// neighbouring view: half a screen (10.8 by 8.1 units at KNIGHT_SCALE) plus
/// the largest NPC sprite's half extent, generously.
const NPC_REACH: [i32; 2] = [16 * ONE, 13 * ONE];
/// Views bound for drawing (a switch of the drawn view, not of the Knight's),
/// and frames drawn with a view other than the Knight's own.
#[no_mangle]
pub static mut HK_VIEW_BINDS: u32 = 0;
#[no_mangle]
pub static mut HK_VIEW_ELSEWHERE_FRAMES: u32 = 0;
/// The drawn view's catalogue slot plus one (HK_REGION_ID is the Knight's).
#[no_mangle]
pub static mut HK_VIEW_ID: u32 = 0;
/// Frames drawn with the camera outside every resident view's cooked camera
/// range: the scenery there was not cooked for that viewpoint.
#[no_mangle]
pub static mut HK_CAMERA_VIEW_MISS: u32 = 0;
/// Bind the scene view the camera needs to the renderer and return it: the
/// one whose cooked camera range holds the camera (disc::Cache::camera_view).
/// A no-op while that view is already bound. Every view of the admitted scene
/// is resident, so this only rebuilds the renderer's draw tables, which a
/// region change used to do every time.
#[cfg_attr(not(test), optimize(size))]
#[inline(never)]
fn bind_view(
    cache: &disc::Cache,
    game: &mut frame::Game,
    bank: usize,
    scene: usize,
) -> world::Region {
    let (x, y) = game.camera.position();
    let view = cache.camera_view(scene, x, y, game.view, game.region_id);
    let (region, budget) =
        world::resident_with_budget(view).expect("camera view in the admitted bank");
    if render::bound_view() != view {
        let room = cache.room_for(view).expect("camera view resident");
        render::init(&room, bank, view, budget, cache.coverage());
        render::bind_ramps(scene);
        unsafe {
            HK_VIEW_BINDS = HK_VIEW_BINDS.wrapping_add(1);
        }
    }
    game.view = view;
    unsafe {
        HK_VIEW_ID = view as u32 + 1;
    }
    let c = region.camera;
    if x < c[0] || x > c[2] || y < c[1] || y > c[3] {
        unsafe {
            HK_CAMERA_VIEW_MISS = HK_CAMERA_VIEW_MISS.wrapping_add(1);
        }
    }
    region
}
