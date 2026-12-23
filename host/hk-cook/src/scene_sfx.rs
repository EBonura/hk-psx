//! Per-scene one-shot banks, read at the scene gate like the ambience clips.
//!
//! The resident banks (SFX, Geo, world, Focus, Runner) hold what every scene
//! can play. A sound only some scenes need (a bench, a secret, an
//! arena gate, one enemy family, the False Knight's own clips) goes in its
//! scene's bank instead: one WORLD.PAK chunk per scene, first in that scene's
//! disc group, so the gate load that reads the scene reads it too with no extra
//! seek, and the guest uploads it into SPU bytes no stem that can sound in that
//! scene uses.
//!
//! Placement is the ambience allocator's rule seen from the other side. While
//! the Knight is in scene `s` the stems that can be resident are the scene's
//! own cue and the stems of every scene one gate away (the prefetch, which also
//! covers the outgoing cue still fading after a gate). `ambience.json` records
//! both per scene, so each of `s`'s clips is placed first-fit into the gaps
//! those stems leave between ambience's start and the music ring. Banks never
//! conflict with each other: only one scene's bank is resident, and the gate
//! into the next scene replaces it. Stems that are resident but not needed and
//! sit under a bank are forgotten by the guest when the bank lands
//! (`ambience::forget`), so they reload when a later cue wants them.
//!
//! A scene's events are admitted in priority order until its gaps are full; a
//! clip that does not fit is refused and recorded with its size, never trimmed.
//!
//! A scene that refuses a clip at the rows' rates is fitted instead (`fit`):
//! the SDK's rate allocator (psx_audio_cook::rate::allocate, through
//! tools/psx-audio-cook `plan`) picks one rate per clip from the row's rate
//! down the SDK ladder, so the whole set fits the scene's gaps at the least
//! time-weighted predicted loss. Every clip the scene already held at its row
//! rate keeps a floor: its new cook must score no worse than ship6's (the
//! predictor-zero encoder at the row rate) on fwSNRseg against the source and,
//! played through the SPU's Gaussian interpolation, hold the source's level at
//! least as closely, so a lower rate is taken only where the SDK encoder's gain
//! pays for it. Only when even that cannot fit is the lowest-priority clip
//! refused, as before.
//!
//! The catalogue (`EVENTS`) is the whole contract: adding a sound is a row
//! there plus one `scene_sfx::play` call in the guest. The cook writes
//! data/scene-sfx/scene_<id>.adpcm, data/scene_sfx.rs and .hkpsx/scene-sfx.json;
//! it reads ambience.json, battle-gates.json and data/regions.json, so it runs
//! after those cooks.
//!
//! Every clip goes through the same chain the resident banks use: the clip's
//! FSB decoded by FMOD (`crate::fmod`), folded to mono and resampled by ffmpeg,
//! and encoded by the SDK's psx-audio-cook command line, which also runs the
//! rate allocator (`plan`) and the quality score (`score`).

use crate::common::{err, py_round, Result};
use crate::pyjson::{dumps, Json};
use crate::spu::{check_oneshot, fnv, mono_wav, read_wav, run, samples_of};
use hk_unity::{Obj, Source, Value};
use serde_json::Value as J;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Command;

/// Gain the scene voice plays every clip at: the source's volume 1.0 scaled
/// by a third for mix headroom, as every other bank here (cook_audio volume_q14).
const GAIN: i64 = 5461;
/// The enemies whose refused blows spawn `Block Hit` (HealthManager's preventInvincibleEffect off): its sound and its spark
/// (`break_effects::fx::FX_TINK`) go to every scene holding one.
pub const BLOCKING_ACTORS: [&str; 5] = ["Zombie Shield", "Acid Flyer", "Acid Walker", "Moss Knight", "Blocker"];
/// An empty scene still owns a chunk, so every scene group has the same shape.
const EMPTY: [u8; 16] = [0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
/// A trimmed clip ends in a linear fade this long, so the cut never clicks.
const TRIM_FADE_SECONDS: f64 = 0.02;
/// The SDK allocator's rate ladder, high to low (psx_audio_cook::rate::LADDER).
const LADDER: [i64; 20] = [
    22050, 18900, 16000, 13000, 11025, 10000, 9000, 8000, 7000, 6000, 5500, 5000, 4500, 4000, 3600,
    3200, 2800, 2400, 2000, 1600,
];
/// How far a cook's level may stray from its source's before the no-worse
/// check counts it, when ship6's own cook strayed less: fwSNRseg ignores gain.
const LEVEL_TOLERANCE_DB: f64 = 0.5;
/// Rows at this priority or later are fitted only into what the scene's other
/// clips leave after their own fit, which is made against the layout before
/// any stem was unloaded: they never move an earlier clip's rate, so adding one
/// cannot make a scene's existing sounds better or worse. They are fitted
/// together by the same allocator, into that leftover plus any unloaded stem's
/// bytes, and refused lowest priority first when even that does not fit.
const LATE_PRIORITY: i64 = 60;
/// Rows at this priority or later are spare: placed after every other clip of the scene, the late ones included, into
/// what they all leave (the same gaps the late rows take from), each at the highest rate from its row's down the SDK
/// ladder that fits a gap, and refused whole when not even 1600 Hz does. The allocator never sees them, so a spare row
/// never lowers another clip's rate or takes its place.
const SPARE_PRIORITY: i64 = 200;
/// Spare rows a scene may hold over its neighbours' stems for a fight when its bank has no room for them
/// (`fight_gaps`): Gruz Mother's body loops in Crossroads_04, the False Knight's cries in Crossroads_10. The guest uploads them when the fight starts and
/// gives the bytes back to the stems when it ends (game/src/scene_sfx.rs `fight_begin`).
const FIGHT_ROWS: [&str; 13] = [
    "big_fly_flying",
    "big_fly_charge_loop",
    "false_knight_head_hit_1",
    "false_knight_head_hit_2",
    "false_knight_head_hit_3",
    "false_knight_head_hit_4",
    "false_knight_head_hit_5",
    "false_knight_head_hit_6",
    "false_knight_attack_1",
    "false_knight_attack_2",
    "false_knight_attack_3",
    "false_knight_attack_4",
    "false_knight_attack_5",
];
/// Bank rows that lend their SPU bytes to a fight's rows. A fight row may lie over them as it may over a neighbour's
/// stem. The False Knight's entrance (`Entrance`, before he lands) and the arena gate's slam are over when the rows go
/// up at his first jump (they are 146 and 176 ticks long). The chest's lid and the secret chime cannot sound while
/// the arena is shut: they hold his other four attack cries for the fight. The guest hides a lent row while its
/// bytes are another clip's and reads every lent row back from the chunk when the fight ends
/// (game/src/scene_sfx.rs `fight_end`, the `FIGHT_LENT` span below).
const FIGHT_LENDERS: [&str; 4] = ["false_knight_ceiling_break", "gate_slam", "chest_open", "secret_discovered"];
/// A cry that never takes a lender's bytes: the first head hit stays where `recover_cries` puts it, resident from
/// the gate, so every head hit of the stuns cries as before while the lenders' rows wait for the drive (the fight's
/// song holds it until the floor breaks).
const FIGHT_RESIDENT: [&str; 1] = ["false_knight_head_hit_1"];
/// The encoder never resamples: the PCM goes in and out at one nominal rate.
const NOMINAL_RATE: u32 = 22050;
const LIMITATIONS: [&str; 3] = [
    "Every scene clip plays at source gain 1.0 and pitch 1.0 on a voice of the shared pool (game/src/audio.rs POOL_VOICES); when every pool voice is sounding, the lightest sound is cut, never a heavier one.",
    "Arena gate sounds are cooked only for the arenas the port drives (the False Knight, Brooding Mawlek, Gruz Mother, Hornet).",
    "The spells' sounds play only where their block's SPU bytes are free and after a scene that carries them was entered; elsewhere the stand-ins play.",
];

/// How a row cuts its clip's tail (`trim_tail`). No catalogue row trims since
/// 2026-10-08: a Hollow Knight sound is never cut short to save SPU RAM. A row
/// whose full tail does not fit its scene's bank gets a lower sample rate from
/// the allocator instead (the rate ladder), as the shared resampler is for.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Trim {
    /// Drop everything after the last 20 ms window whose RMS is within this
    /// many dB of the clip's peak.
    Db(i64),
    /// Keep only this many seconds, for a clip the source itself cuts short.
    Seconds(f64),
}

/// One catalogue row: (event, clip file, path id, clip name, rate, where,
/// priority, trim). Lower priority is admitted first. `place` is
/// ["scene", name, ...], ["benches"], ["secrets"], ["totems"],
/// ["secret_walls"], ["secret_floors"], ["secret_breaks"] (either,
/// host/secret_breaks.py), ["chests"], ["shinies"], ["pieces"]
/// (host/pickups.py), ["stalactites"] (scenes with a stalactite hazard),
/// ["arena", name, ...] for scenes whose arena the port drives,
/// ["family", actor name prefix], ["actor", whole names...] (scenes with a supported actor of one of
/// those names, numbered copies included), ["grass"], ["drips"], ["corpse_smash"],
/// ["all"] (every scene), ["gate_switches"] (scenes with a `Switch Control`
/// gate switch), ["nail_reject"] (scenes with an actor whose block plays
/// `sword_hit_reject`, or a TinkEffect the port carries), ["gate_openings"]
/// (scenes whose switch opens a gate that plays the row's clip) or
/// ["vine_platforms"] (scenes with a vine platform), ["environment", type, ...] (scenes whose
/// SceneManager sets one of those footstep surfaces) or ["spells"] (no scene: the spell block, `spell_block`;
/// ["spells", name, ...] also gives the named scenes a row of their own, for scenes the block is not free in).
/// A clip two scenes need is one row
/// naming both. Rates follow the measured share of source energy above the new
/// Nyquist (audio-census/prices.json).
#[derive(Clone, PartialEq, Debug)]
pub struct Event {
    pub name: &'static str,
    pub file: &'static str,
    pub path_id: i64,
    pub clip: &'static str,
    pub rate: i64,
    pub place: &'static [&'static str],
    pub priority: i64,
    pub trim: Option<Trim>,
}

#[allow(clippy::too_many_arguments)]
const fn ev(
    name: &'static str,
    file: &'static str,
    path_id: i64,
    clip: &'static str,
    rate: i64,
    place: &'static [&'static str],
    priority: i64,
    trim: Option<Trim>,
) -> Event {
    Event {
        name,
        file,
        path_id,
        clip,
        rate,
        place,
        priority,
        trim,
    }
}

pub const EVENTS: &[Event] = &[
    // The False Knight's clips (cook_audio.BOSS_REFUSED), in the order the
    // fight needs them: the slam's impact (every slam), the rage roar (three
    // rages), the final hit, the jump/landing/stagger/roll cadence, the arena
    // gates, then the dying roar and the entrance. Crossroads_10's gaps hold
    // 56,432 bytes, so each rate is the lowest that keeps nearly all of the
    // clip's energy: `loss` is the share of source energy above the new
    // Nyquist, measured on the source WAV (it matches the
    // audio-census prices where both have the clip), and `tail` what a
    // -40 dB trim drops.
    //   strike_ground 3000 Hz: loss -15.0 dB (-15.6 at 4000, -16.4 at 5512);
    //                  tail 4.54 -> 4.22 s.
    //   FKnight_Rage  3000 Hz: loss -26.1 dB (-27.5 at 4000). Played on the
    //                  shared boss voice so the rage's own slams do not cut it.
    //   boss_final_hit 5512 Hz: loss -11.4 dB, the brightest; tail 2.30 -> 1.92 s.
    //   jump, land_1st_time, damage_armour_final 5512 Hz: -18.1, -18.0, -11.4.
    //   roll 4000 Hz: -24.4 dB.
    //   gate_slam 3000 Hz: loss -13.0 dB, and -13.3 even at 5512: it is broadband.
    //   FKnight_death 3000 Hz: loss -18.2 dB, cut to `Steam`'s own 3.0 s: the
    //                  source's `Blow` follows with its own explosion.
    //   ceiling_break 3000 Hz: loss -22.2 dB (-24.9 at 4000); tail 2.42 -> 2.30 s.
    ev(
        "false_knight_strike_ground",
        "sharedassets48.assets",
        28,
        "false_knight_strike_ground",
        3000,
        &["scene", "Crossroads_10"],
        0,
        None,
    ),
    ev(
        "false_knight_rage",
        "sharedassets48.assets",
        30,
        "FKnight_Rage",
        3000,
        &["scene", "Crossroads_10"],
        1,
        None,
    ),
    ev(
        "boss_final_hit",
        "sharedassets32.assets",
        135,
        "boss_final_hit",
        5512,
        &["scene", "Crossroads_10", "Crossroads_09"],
        2,
        None,
    ),
    ev(
        "false_knight_jump",
        "sharedassets48.assets",
        45,
        "false_knight_jump",
        5512,
        &["scene", "Crossroads_10", "Crossroads_48"],
        3,
        None,
    ),
    ev(
        "false_knight_land_1st_time",
        "sharedassets6.assets",
        171,
        "false_knight_land_1st_time",
        5512,
        // Tutorial_01: `Initial Fall Impact`'s `Land` plays it as the new game's drop lands.
        &["scene", "Crossroads_10", "Crossroads_48", "Tutorial_01"],
        4,
        None,
    ),
    ev(
        "false_knight_damage_armour_final",
        "sharedassets46.assets",
        22,
        "false_knight_damage_armour_final",
        5512,
        &["scene", "Crossroads_10"],
        5,
        None,
    ),
    ev(
        "false_knight_roll",
        "sharedassets48.assets",
        21,
        "false_knight_roll",
        4000,
        &["scene", "Crossroads_10"],
        6,
        None,
    ),
    ev(
        "false_knight_death",
        "sharedassets48.assets",
        38,
        "FKnight_death",
        3000,
        &["scene", "Crossroads_10"],
        8,
        None,
    ),
    ev(
        "false_knight_ceiling_break",
        "sharedassets19.assets",
        31,
        "false_knight_ceiling_break",
        3000,
        &["scene", "Crossroads_10"],
        9,
        None,
    ),
    ev(
        "zombie_shield_raise",
        "sharedassets32.assets",
        143,
        "zombie_shield_raise",
        5512,
        &["scene", "Crossroads_10", "Crossroads_15"],
        13,
        None,
    ),
    ev(
        "zombie_shield_move",
        "sharedassets32.assets",
        87,
        "zombie_shield_move",
        5512,
        &["scene", "Crossroads_10", "Crossroads_15"],
        14,
        None,
    ),
    ev(
        "zombie_guard_footstep",
        "sharedassets48.assets",
        29,
        "zombie_guard_footstep",
        5512,
        &["scene", "Crossroads_10"],
        15,
        None,
    ),
    // `BG Control`'s own clips, only where the port drives the arena.
    ev(
        "gate_slam",
        "sharedassets27.assets",
        35,
        "gate_slam",
        3000,
        &["arena", "Crossroads_10", "Crossroads_09"],
        7,
        None,
    ),
    ev(
        "gate_open",
        "sharedassets27.assets",
        41,
        "gate_open",
        5512,
        &["arena", "Crossroads_10", "Crossroads_09"],
        10,
        None,
    ),
    // Brooding Mawlek's (Crossroads_09), in the order the fight leans on them:
    // every landing's club, the leap, the Head's spit every half second, the
    // arm swipe's whip and call, the super spit, the wake roar, the nail
    // clash, then the corpse's explosion and steam, the offscreen wake leap,
    // and the Head's second spit voice (the Boss Defeat sting is an XA song,
    // host/hk-cook/src/xa_music.rs: 25 s of music no bank holds). Rates are the
    // bank's usual 5512 Hz for the short percussive clips and 3000 to 4000 Hz
    // for the long ones, not measured per clip as the False Knight's were;
    // boss_final_hit and the gates share the False Knight's rows above.
    ev(
        "zombie_guard_club",
        "sharedassets34.assets",
        107,
        "zombie_guard_club",
        5512,
        &["scene", "Crossroads_09", "Crossroads_48"],
        0,
        None,
    ),
    ev(
        "mawlek_jump",
        "sharedassets34.assets",
        79,
        "mawlek_jump",
        5512,
        &["scene", "Crossroads_09"],
        1,
        None,
    ),
    ev(
        "mawlek_spit",
        "sharedassets33.assets",
        73,
        "mawlek_spit",
        5512,
        &["scene", "Crossroads_09"],
        3,
        None,
    ),
    ev(
        "mawlek_whip",
        "sharedassets34.assets",
        80,
        "mawlek_whip",
        5512,
        &["scene", "Crossroads_09"],
        4,
        None,
    ),
    ev(
        "mawlek_call",
        "sharedassets34.assets",
        100,
        "mawlek_call",
        5512,
        &["scene", "Crossroads_09"],
        5,
        None,
    ),
    ev(
        "mawlek_big_spit",
        "sharedassets34.assets",
        58,
        "mawlek_big_spit",
        5512,
        &["scene", "Crossroads_09"],
        6,
        None,
    ),
    ev(
        "mawlek_scream",
        "sharedassets45.assets",
        9,
        "mawlek_scream",
        4000,
        &["scene", "Crossroads_09", "Fungus1_29"],
        8,
        None,
    ),
    ev(
        "hero_parry",
        "resources.assets",
        1154,
        "hero_parry",
        5512,
        &["scene", "Crossroads_09", "Crossroads_15"],
        9,
        None,
    ),
    ev(
        "boss_explode",
        "sharedassets32.assets",
        99,
        "boss_explode",
        3000,
        &["scene", "Crossroads_09", "Fungus1_29"],
        11,
        None,
    ),
    ev(
        "boss_gushing",
        "sharedassets32.assets",
        62,
        "boss_gushing",
        3000,
        &["scene", "Crossroads_09", "Fungus1_29"],
        12,
        None,
    ),
    ev(
        "mawlek_jump_offscreen",
        "sharedassets34.assets",
        74,
        "mawlek_jump_offscreen",
        3000,
        &["scene", "Crossroads_09"],
        13,
        None,
    ),
    ev(
        "mawlek_spit_b",
        "sharedassets34.assets",
        91,
        "mawlek_spit_b",
        5512,
        &["scene", "Crossroads_09"],
        14,
        None,
    ),
    // `Bench Control` `Start Rest`.
    ev(
        "bench_rest",
        "sharedassets7.assets",
        105,
        "bench_rest",
        5512,
        &["benches"],
        20,
        None,
    ),
    // The one-way reveal controllers' sound branch (`unmasker`), and the second
    // clip of a hidden wall's `Break`. 3000 Hz: the chime holds -37.9 dB of its
    // energy above 1.5 kHz, so it loses almost nothing against 5512 Hz and a
    // -40 dB tail (3.68 of 4.03 s) and costs 6,336 bytes instead of 12,720,
    // which is what lets it into King's Pass beside the chest and the shiny.
    // Admitted after them (24): placed first, it took the gap the shiny needs.
    ev(
        "secret_discovered",
        "sharedassets6.assets",
        157,
        "secret_discovered_temp",
        3000,
        &["secrets"],
        24,
        None,
    ),
    // Hidden walls and cracked floors (host/secret_breaks.py), admitted after
    // everything a scene already had so no earlier sound loses its place. A
    // wall's `AudioPlayRandom` picks breakable_wall_hit_1 or _2 at 1:1; _1 is
    // the resident door clip (data/sfx.rs), so only _2 rides the scene bank,
    // and a wall whose scene has no room for it plays _1 every time. `Break`
    // plays breakable_wall_death; a floor's hits and break play barrel_death_1.
    // Energy above the new Nyquist (source WAV): barrel_death_1 -9.6 dB at
    // 8000 Hz, breakable_wall_hit_2 -11.8 dB at 8000, breakable_wall_death
    // -17.5 dB at 4000 (-16.1 at 5512, so the lower rate costs little).
    ev(
        "barrel_death_1",
        "sharedassets6.assets",
        107,
        "barrel_death_1",
        8000,
        &["barrels"],
        40,
        None,
    ),
    ev(
        "breakable_wall_death",
        "sharedassets6.assets",
        102,
        "breakable_wall_death",
        4000,
        &["wall_deaths"],
        41,
        None,
    ),
    ev(
        "breakable_wall_hit_2",
        "sharedassets6.assets",
        99,
        "breakable_wall_hit_2",
        8000,
        &["secret_walls"],
        42,
        None,
    ),
    // Soul totem `Hit` (soul_totem, mini_soul_totem), where a totem stands.
    ev(
        "soul_totem_slash",
        "sharedassets56.assets",
        14,
        "soul_totem_slash",
        11025,
        &["totems"],
        25,
        None,
    ),
    // All four chests play the lid and barrel_death_2 together. Premix at each bank rate.
    // `Shiny Control`'s Flash/Trink Flash/Big Get Flash all play one pickup
    // clip; heart and vessel pieces play theirs on `Get`. The chest and shiny
    // clips stay at 11025 Hz: at 8000 the chest's loses 3.1 dB more of its
    // energy above Nyquist. The piece clip loses only 0.4 dB more at 8000 Hz
    // (-10.6 to -10.2) and its -40 dB tail is -50 dB of its energy, so it is
    // 8000 Hz and trimmed: 5,424 bytes instead of 11,456, which fits the
    // 6,944-byte gap Brooding Mawlek's clips leave in Crossroads_09 for its
    // arena mask shard. Crossroads_10 has no room left after the False
    // Knight's clips, so its chest and the City Crest stay silent.
    ev(
        "chest_open",
        "sharedassets6.assets",
        158,
        "chest_open",
        11025,
        &["chests"],
        22,
        None,
    ),
    ev(
        "shiny_item_pickup",
        "resources.assets",
        1337,
        "shiny_item_pickup",
        11025,
        &["shinies"],
        23,
        None,
    ),
    ev(
        "heartpiece_collect",
        "sharedassets10.assets",
        31,
        "heartpiece_collect",
        8000,
        &["pieces"],
        23,
        None,
    ),
    // Aspid Hunter `spitter` Fire.
    ev(
        "aspid_spit",
        "sharedassets32.assets",
        118,
        "spitter_spit",
        22050,
        &["family", "Spitter"],
        30,
        None,
    ),
    // Gruz Mother's (Crossroads_04), after its arena's two gate sounds
    // (LATE_IN, priorities 60 and 61). Crossroads_04's own gaps (16,656 bytes)
    // are full with the bench, secret and wall clips this scene had; the room
    // for these is the inaudible Rain Indoor stem the scene no longer keeps
    // resident (host/hk-cook/src/ambience.rs INAUDIBLE_STEMS). They are still admitted after
    // every earlier clip (priority 62 on) and never displace one: a clip that
    // does not fit is refused and its play is a counted miss. Appended last so
    // every earlier event keeps its index.
    // The boss_* clips are the Crossroads_09/10 rows' clips under their own
    // event names, so those rows keep their priorities in their scenes.
    // The body's flying and charge loops are spare rows at the end of the
    // catalogue (`big_fly_flying`); the `Snore` child's loop is not cooked.
    ev(
        "big_fly_wall_hit",
        "sharedassets32.assets",
        66,
        "big_fly_wall_hit",
        5512,
        &["scene", "Crossroads_04"],
        62,
        None,
    ),
    ev(
        "big_fly_snore_startle",
        "sharedassets32.assets",
        78,
        "big_fly_snore_startle",
        5512,
        &["scene", "Crossroads_04"],
        63,
        None,
    ),
    ev(
        "gruz_final_hit",
        "sharedassets32.assets",
        135,
        "boss_final_hit",
        5512,
        &["scene", "Crossroads_04"],
        64,
        None,
    ),
    ev(
        "gruz_explode",
        "sharedassets32.assets",
        99,
        "boss_explode",
        3000,
        &["scene", "Crossroads_04"],
        65,
        None,
    ),
    ev(
        "gruz_gushing",
        "sharedassets32.assets",
        62,
        "boss_gushing",
        3000,
        &["scene", "Crossroads_04"],
        66,
        None,
    ),
    ev(
        "big_fly_stomache_problems_1",
        "sharedassets40.assets",
        25,
        "big_fly_stomache_problems_1",
        4000,
        &["scene", "Crossroads_04"],
        67,
        None,
    ),
    ev(
        "big_fly_stomache_problems_2",
        "sharedassets40.assets",
        26,
        "big_fly_stomache_problems_2",
        4000,
        &["scene", "Crossroads_04"],
        68,
        None,
    ),
    ev(
        "big_fly_stomache_problems_final_and_explode",
        "sharedassets40.assets",
        29,
        "big_fly_stomache_problems_final_and_explode",
        4000,
        &["scene", "Crossroads_04"],
        69,
        None,
    ),
    // StalactiteControl (Tutorial_01 and six Crossroads scenes): the up-slash
    // break (`breakSound`), a side or down hit (`hitSound`) and the fall
    // starting (`startFallSound`), in that order of priority. Late rows, so
    // they only take what every earlier clip leaves and never move one. 5512 Hz
    // like the bank's other short percussive clips, not measured per clip.
    ev(
        "stalactite_death",
        "sharedassets6.assets",
        112,
        "stalactite_death",
        5512,
        &["stalactites"],
        55,
        None,
    ),
    ev(
        "stalactite_impact",
        "sharedassets6.assets",
        95,
        "stalactite_impact",
        5512,
        &["stalactites"],
        56,
        None,
    ),
    ev(
        "stalactite_break",
        "sharedassets6.assets",
        161,
        "stalactite_break",
        5512,
        &["stalactites"],
        57,
        None,
    ),
    // A grub jar's `Bottle Control` Shatter plays one of `crystal_break_1` and `_2` (the port keeps
    // the first), and the freed grub's `Grub Control` Leave one of `grub_free_1` and `_2`. The
    // nine jars' scenes (Fungus1_13's since 12-01), late rows like the stalactites'. 5512 Hz like the bank's other short
    // percussive clips, not measured per clip. (The Great Door's stage hits, 4, 8 and 13, play
    // `breakable_wall_death`, whose row above reaches King's Pass through `wall_deaths`.)
    ev(
        "crystal_break_1",
        "resources.assets",
        1168,
        "crystal_break_1",
        5512,
        &[
            "scene",
            "Crossroads_03",
            "Crossroads_05",
            "Crossroads_31",
            "Crossroads_35",
            "Crossroads_48",
            "Fungus1_06",
            "Fungus1_07",
            "Fungus1_13",
            "Fungus1_21",
        ],
        62,
        None,
    ),
    ev(
        "grub_free_1",
        "sharedassets39.assets",
        16,
        "grub_free_1",
        5512,
        &[
            "scene",
            "Crossroads_03",
            "Crossroads_05",
            "Crossroads_31",
            "Crossroads_35",
            "Crossroads_48",
            "Fungus1_06",
            "Fungus1_07",
            "Fungus1_13",
            "Fungus1_21",
        ],
        63,
        None,
    ),
    // The other break clips ordinary Breakables author (`Breakable.breakAudioClipTable`, one clip
    // each): poles and wagons, where their scenes have room (late rows). 5512 Hz like the bank's
    // other short percussive clips.
    ev(
        "breakable_pole_death",
        "sharedassets37.assets",
        33,
        "breakable_pole_death",
        5512,
        &["poles"],
        65,
        None,
    ),
    ev(
        "wagon_death",
        "sharedassets37.assets",
        32,
        "wagon_death",
        5512,
        &["wagons"],
        66,
        None,
    ),
    // Myla (the `Miner` NPC of Crossroads_45): her AudioSource loops `Miner_idle_hum` from the
    // start of the scene (PlayOnAwake, volume 0.854, rolloff 39 to 56.3 from the camera), and
    // `Miner FX` plays one of the two pickaxe clips whenever her sprite reaches frame 20 (the
    // fifth frame of `Idle`). The hum is looped by the guest (game/src/scene_sfx.rs `make_loop`
    // sets the SPU loop flags as it uploads), so its row is an ordinary one-shot here. Late rows:
    // they take what the scene's other clips leave and move none of them.
    ev(
        "miner_idle_hum",
        "sharedassets73.assets",
        43,
        "Miner_idle_hum",
        4000,
        &["scene", "Crossroads_45"],
        62,
        None,
    ),
    ev(
        "myla_pickaxe_1",
        "sharedassets73.assets",
        46,
        "myla_pickaxe_1",
        8000,
        &["scene", "Crossroads_45"],
        63,
        None,
    ),
    ev(
        "myla_pickaxe_2",
        "sharedassets73.assets",
        44,
        "myla_pickaxe_2",
        8000,
        &["scene", "Crossroads_45"],
        64,
        None,
    ),
    // Her sung line: `Conversation Control` plays `Miner_01_sing` with the first meeting's text
    // (`Meet 1`) and with the repeat (`Meet Repeat`), which is every conversation this port has.
    ev(
        "miner_01_sing",
        "sharedassets73.assets",
        34,
        "Miner_01_sing",
        4000,
        &["scene", "Crossroads_45"],
        65,
        None,
    ),
    // The Husk Guard (`Zombie Guard`, Crossroads_48): `Wake` and `Startle` play its awake cry,
    // `Anticipate` and `Stomp Antic` one of three club-prepare clips (equal weights, pitch 0.9 to
    // 1.0), `Impact` the club (above), `Stomp Jump` and `Land` the False Knight's jump and land
    // (above, at pitch 1.2), and its AudioSource loops `zombie_guard_footstep` while `Run`
    // runs, which the guest loops (`make_loop`) from a row of its own so the False Knight's
    // one-shot footstep stays one. The corpse's `Sound` state plays `zombie_guard_death` as
    // it spawns. Late rows, like Myla's.
    ev(
        "zombie_guard_awake",
        "sharedassets58.assets",
        11,
        "zombie_guard_awake",
        8000,
        &["scene", "Crossroads_48"],
        66,
        None,
    ),
    ev(
        "zombie_guard_club_prepare",
        "sharedassets58.assets",
        10,
        "zombie_guard_club_prepare",
        8000,
        &["scene", "Crossroads_48"],
        67,
        None,
    ),
    ev(
        "zombie_guard_club_prepare_2",
        "sharedassets58.assets",
        12,
        "zombie_guard_club_prepare_2",
        8000,
        &["scene", "Crossroads_48"],
        68,
        None,
    ),
    ev(
        "zombie_guard_club_prepare_3",
        "sharedassets58.assets",
        8,
        "zombie_guard_club_prepare_3",
        8000,
        &["scene", "Crossroads_48"],
        69,
        None,
    ),
    ev(
        "zombie_guard_death",
        "sharedassets58.assets",
        9,
        "zombie_guard_death",
        8000,
        &["scene", "Crossroads_48"],
        70,
        None,
    ),
    ev(
        "zombie_guard_run_loop",
        "sharedassets48.assets",
        29,
        "zombie_guard_footstep",
        5512,
        &["scene", "Crossroads_48"],
        71,
        None,
    ),
    // The sounds the port did not play (hk-sound PROPOSAL section 3, Manny 2026-11-20), every one a late row
    // (LATE_PRIORITY on): fitted into what each scene's own clips leave plus the bytes of the stems it does not
    // keep resident (the inaudible rain loop's 15,936 above all), never moving an earlier clip's rate; a clip that
    // does not fit is refused whole and listed, and its play is a counted miss. The variants of each table are
    // interleaved by priority, so a tight scene keeps one of each kind before a second of any. Clips and owners
    // as the install has them (hk-fix 2026-11-20, read through hk-unity):
    // * GrassBehaviour (every grass patch, sharedassets6): `cutSounds` on CutReact. Its own AudioSource, linear
    //   rolloff 39 to 50. (`pushSounds` and `cutPushSounds`, played when anything enters a patch, are not here:
    //   the port has no per-tick test of the Knight against the patches, docs/SCENE_SFX.md.)
    // * Corpse.Smash (a breaker corpse: Vengefly, Gruzzer, Aspid): `splatAudioClipTable`, through the audio
    //   actor prefab (ACTOR_ROLLOFF).
    // * WaterDrip's impact: `impactAudioClipTable` (four clips, weight 1, pitch 1) on the drip's own
    //   AudioSource (the actor curve).
    ev(
        "grass_cut_4",
        "sharedassets6.assets",
        94,
        "grass_cut_4",
        11025,
        &["grass"],
        80,
        None,
    ),
    ev(
        "splat_1",
        "sharedassets6.assets",
        166,
        "splat_01",
        11025,
        &["corpse_smash"],
        81,
        None,
    ),
    ev(
        "water_drip_1",
        "sharedassets6.assets",
        183,
        "water_drip_1",
        11025,
        &["drips"],
        82,
        None,
    ),
    ev(
        "grass_cut_2",
        "sharedassets6.assets",
        139,
        "grass_cut_2",
        11025,
        &["grass"],
        83,
        None,
    ),
    ev(
        "splat_2",
        "sharedassets6.assets",
        152,
        "Splat_02",
        11025,
        &["corpse_smash"],
        84,
        None,
    ),
    ev(
        "water_drip_2",
        "sharedassets6.assets",
        136,
        "water_drip_2",
        11025,
        &["drips"],
        85,
        None,
    ),
    ev(
        "grass_cut_3",
        "sharedassets6.assets",
        174,
        "grass_cut_3",
        11025,
        &["grass"],
        86,
        None,
    ),
    ev(
        "splat_3",
        "sharedassets6.assets",
        117,
        "Splat_03",
        11025,
        &["corpse_smash"],
        87,
        None,
    ),
    ev(
        "water_drip_3",
        "sharedassets6.assets",
        109,
        "water_drip_3",
        11025,
        &["drips"],
        88,
        None,
    ),
    ev(
        "grass_cut_5",
        "sharedassets6.assets",
        143,
        "grass_cut_5",
        11025,
        &["grass"],
        89,
        None,
    ),
    ev(
        "water_drip_4",
        "sharedassets6.assets",
        175,
        "water_drip_4",
        11025,
        &["drips"],
        90,
        None,
    ),
    // hk-sound PROPOSAL section 5, item 5: the nail's tinks and the lever, late rows after the ones above, so a
    // tight scene refuses these before any of them. Clips and owners as the install has them (hk-fix 2026-11-22,
    // read through UnityPy and the Assembly-CSharp IL):
    // * HeroController.CheckForTerrainThunk (every swing, every room): a hit spawns `nailTerrainImpactEffectPrefab`
    //   (resources.assets 4719, `Nail Terrain Hit Effect`), whose AudioSource plays `sword_terrain_temp` on awake at
    //   volume 1, 2D (pan level 0, so no rolloff), pitch 0.75 to 1.25 (`AudioSourcePitchRandomizer`).
    // * The gate switch's `Switch Control` FSM, `Hit` state (Crossroads_06, Fungus1_22): AudioPlayerOneShotSingle
    //   of `switch_gate_switch` through the Audio Player Actor (ACTOR_ROLLOFF) at the switch, volume 1, pitch 1.
    // * A nail blocked by armour: TinkEffect's `blockEffect` and HealthManager.Invincible's `blockHitPrefab` (unless
    //   `preventInvincibleEffect`) are `Block Hit v2` and `Block Hit` (resources.assets 4957 and 4956), whose
    //   AudioSource plays `sword_hit_reject` on awake at volume 1 with the actor curve (39 to 47.06 units). The port
    //   plays it where it models such a block: the Husk Warrior's shield (`Zombie Shield`, preventInvincibleEffect
    //   0) and the Durandoo's detached `Shell` (`Acid Flyer`, a TinkEffect).
    ev(
        "nail_terrain",
        "resources.assets",
        1236,
        "sword_terrain_temp",
        11025,
        &["all"],
        91,
        None,
    ),
    ev(
        "switch_gate_switch",
        "sharedassets7.assets",
        106,
        "switch_gate_switch",
        11025,
        &["gate_switches"],
        92,
        None,
    ),
    ev(
        "nail_reject",
        "resources.assets",
        1278,
        "sword_hit_reject",
        11025,
        &["nail_reject"],
        93,
        None,
    ),
    // hk-sound PROPOSAL section 5, item 6: the rest of the nail's answers, late rows after the ones above.
    // * Every TinkEffect in the cooked scenes (207 of them) spawns `blockEffect` resources.assets 4957
    //   (`Block Hit v2`), whose AudioSource plays `sword_hit_reject` (the `nail_reject` row above, at
    //   TinkEffect's random pitch 0.85 to 1.15). `nail_reject` now also covers the scenes where the port
    //   carries one (`scan`): spikes and worms (hazards), the False Knight's armour `Tinger` (a nail bounce),
    //   arena, bone and toll gates and the lift's `Inactive Block` (terrain), opened chests, Hornet's `Needle
    //   Tink`.
    // * The gate a `Switch Control` opens (`switch_openings`): Crossroads_06's `Raising Pillar` FSM `Pillar
    //   Control` plays `switch_gate_gate` (sharedassets39.assets 17) entering `Shake` and `platform_dirt_fall_1`
    //   (sharedassets6.assets 170) entering `Finish Opening`; Fungus1_22's `Metal Gate` FSM `Gate` plays
    //   `gate_open` (the arenas' row) entering `Open`. AudioPlayerOneShotSingle through the Audio Player Actor
    //   (resources.assets 4126) at the gate, volume 1, pitch 1.
    // * `VinePlatformCut.Cut` (Fungus1_06, 07, 09, 14, 21, 22): PlayOneShot of `cutSound`, `vine_plat_cut`
    //   (sharedassets135.assets 14), on the parent `Vine Platform`'s AudioSource: volume 1, pitch 1, max
    //   distance 50, the actor curve (39 to 47.06 units).
    // Rates by the share of source energy above the new Nyquist, measured on the source WAV:
    //   switch_gate_gate 5512 Hz: loss -23.2 dB (-19.0 at 3000), 3.60 s.
    //   platform_dirt_fall_1 11025 Hz: loss -1.6 dB, broadband (-0.7 at 5512).
    //   vine_plat_cut 11025 Hz: loss -6.3 dB (-4.4 at 5512).
    ev(
        "switch_gate_gate",
        "sharedassets39.assets",
        17,
        "switch_gate_gate",
        5512,
        &["gate_openings"],
        94,
        None,
    ),
    ev(
        "platform_dirt_fall_1",
        "sharedassets6.assets",
        170,
        "platform_dirt_fall_1",
        11025,
        &["gate_openings"],
        95,
        None,
    ),
    ev(
        "vine_plat_cut",
        "sharedassets135.assets",
        14,
        "vine_plat_cut",
        11025,
        &["vine_platforms"],
        96,
        None,
    ),
    // The Knight's run footsteps on a surface other than Dust. `HeroController.checkEnvironment` points
    // `footStepsRunAudioSource` at the clip of PlayerData `environmentType`, which the scene's SceneManager
    // sets on entry: 1 `footstepsRunGrass` (Greenpath), 2 `footstepsRunBone` (the Shaman's temple),
    // 6 `footstepsRunWater` (Crossroads_30's spring; 3 `footstepsRunSpa` is the same clip). The Dust set is in
    // the resident hero bank (cook_audio.rs), which is full, so a surface set rides the scenes that use it:
    // ["environment", type] selects them from their SceneManager (`Scan::environments`). Late rows, at the
    // resident footsteps' 5,512 Hz, so they never move another clip. All three clips last 2.03 to 2.05 s,
    // as the Dust one does (RUN_SEQUENCE_TICKS).
    ev(
        "hero_footsteps_grass",
        "resources.assets",
        1194,
        "hero_run_footsteps_grass",
        5512,
        &["environment", "1"],
        79,
        None,
    ),
    ev(
        "hero_footsteps_bone",
        "resources.assets",
        1310,
        "hero_run_footsteps_bones",
        5512,
        &["environment", "2"],
        79,
        None,
    ),
    ev(
        "hero_footsteps_water",
        "resources.assets",
        1263,
        "hero_run_footsteps_water",
        5512,
        &["environment", "6", "3"],
        79,
        None,
    ),
    // The Vengefly King's (Fungus1_20_v02, the optional Zote rescue): `Big Buzzer`'s buzz loop (its AudioSource, looped
    // by the guest, `make_loop`), its scream (`Intro Roar`, `Check Dir`) and swoop, the corpse's `boss_final_hit` and
    // `boss_gushing` (the Crossroads_04 rows' clips under their own names), and `Zote Buzzer Control`'s `Land`. Late rows
    // like the others after them: a clip that does not fit the scene's gaps is refused, and its play is a counted miss.
    ev(
        "big_buzzer_flying_loop",
        "sharedassets32.assets",
        70,
        "big_buzzer_flying_loop",
        5512,
        &["scene", "Fungus1_20_v02"],
        80,
        None,
    ),
    ev(
        "big_buzzer_scream",
        "sharedassets32.assets",
        90,
        "big_buzzer_scream",
        5512,
        &["scene", "Fungus1_20_v02"],
        81,
        None,
    ),
    ev(
        "big_buzzer_swoop",
        "sharedassets32.assets",
        119,
        "big_buzzer_swoop",
        5512,
        &["scene", "Fungus1_20_v02"],
        82,
        None,
    ),
    ev(
        "vk_final_hit",
        "sharedassets32.assets",
        135,
        "boss_final_hit",
        5512,
        &["scene", "Fungus1_20_v02"],
        83,
        None,
    ),
    ev(
        "vk_gushing",
        "sharedassets32.assets",
        62,
        "boss_gushing",
        3000,
        &["scene", "Fungus1_20_v02"],
        84,
        None,
    ),
    ev(
        "zote_land",
        "sharedassets148.assets",
        10,
        "zote_land",
        5512,
        &["scene", "Fungus1_20_v02"],
        85,
        None,
    ),
    ev(
        "zote_battle_wound_02",
        "sharedassets32.assets",
        132,
        "Zote_battle_wound_02",
        5512,
        &["scene", "Fungus1_20_v02"],
        86,
        None,
    ),
    // Desolate Dive's and Howling Wraiths' sounds, which no per-scene row can carry: the Knight casts in any
    // scene, and a row per scene is twelve bytes of resident RAM in each. `Spell Control` (resources.assets)
    // plays each with `AudioPlay` on the Knight's AudioSource, volume 1, pitch 1: `hero_quake_spell_prepare`
    // entering `Quake Antic`, `hero_quake_spell_impact` entering `Quake1 Land`, `hero_scream_spell` entering
    // `Scream Antic1`. `["spells"]` admits them to no scene: they are one block (`spell_block`) at one SPU
    // address that every scene but the few whose stems or bank use it leaves free, uploaded from the chunk of
    // a scene that carries it and kept until something writes over it (SPELL_ROWS).
    // Rates by the share of source energy above the new Nyquist, measured on the source WAV (mono, 44,100 Hz):
    //   hero_quake_spell_prepare 3000 Hz: loss -13.2 dB (-13.7 at 5512, -15.8 at 11025), 0.55 s: what it loses
    //                  is above 5.5 kHz, so 3000 Hz costs it almost nothing more than 5512.
    //   hero_quake_spell_impact 3000 Hz: loss -14.1 dB (-16.8 at 5512, -19.9 at 11025), 1.90 s; `gate_slam`'s.
    //   hero_scream_spell 5512 Hz: loss -12.2 dB (-8.9 at 4000, -15.0 at 8000), 3.03 s; `boss_final_hit`'s.
    ev(
        "hero_quake_spell_prepare",
        "resources.assets",
        1239,
        "hero_quake_spell_prepare",
        3000,
        &["spells"],
        99,
        None,
    ),
    ev(
        "hero_quake_spell_impact",
        "resources.assets",
        1167,
        "hero_quake_spell_impact",
        3000,
        &["spells"],
        99,
        None,
    ),
    ev(
        "hero_scream_spell",
        "resources.assets",
        1197,
        "hero_scream_spell",
        5512,
        &["spells"],
        99,
        None,
    ),
    // Fury of the Fallen's activation: the Knight's `Charm Effects` `Fury` FSM (resources.assets 4333) plays
    // `hero_fury_charm_burst` (1344) with `AudioPlayerOneShotSingle` (`Audio Player UI`, volume 1, pitch 1) entering
    // `Activate`. Fury wakes in any scene, so it rides the spell block. 2.80 s; loss -19.1 dB at 3000 Hz (-22.1 at
    // 5512, -24.5 at 8000), less than the Dive's two lose at 3000. Tutorial_01's bank uses the block's bytes, so King's
    // Pass, where the charms are first worn, holds a row of its own (this one and `hero_thorn_counter`).
    ev(
        "hero_fury_charm_burst",
        "resources.assets",
        1344,
        "hero_fury_charm_burst",
        3000,
        &["spells", "Tutorial_01"],
        99,
        None,
    ),
    // Thorns of Agony's counter: the `Thorn Counter` FSM (the same object) plays `hero_thorn_counter` (1251) with
    // `AudioPlayerOneShotSingle` (volume 1, pitch 1) entering `Counter Start`, in any scene. 1.51 s; loss -15.4 dB at
    // 3000 Hz (-17.4 at 5512, -19.1 at 8000).
    ev(
        "hero_thorn_counter",
        "resources.assets",
        1251,
        "hero_thorn_counter",
        3000,
        &["spells", "Tutorial_01"],
        99,
        None,
    ),
    // HeroController.TakeDamage plays blockerImpact at full gain on a consumed shell charge.
    ev("hero_blocker_charm_block", "resources.assets", 1318,
       "hero_blocker_charm_block", 8000, &["spells"], 99, None),
    // Greenpath's Hornet (Fungus1_04): every clip her two trees play (the fight's `Control` and `Encounter`, the corpse's
    // `Control`), one row each; `HORNET_SFX` (data/hornet_sfx.rs) maps each tree's clip id to its row. They follow the
    // spell rows so every earlier event keeps its index, and they are late (priority 62 on, after the arena's two gate
    // sounds at 60 and 61, `LATE_IN`), so the scene's existing clips keep their fit. Order of admission: the attacks'
    // sounds, the landings and her voice, then the clips a random pick shares with a sibling. Rates by kind, not measured
    // per clip: 11,025 Hz for the short broadband noises, 8,000 Hz for the voices, 5,512 Hz for the needle, the sphere and
    // the run loop, 3,000 Hz for the corpse's explosion as for `boss_explode`; the allocator lowers any that does not fit.
    ev(
        "hornet_yell_04",
        "sharedassets133.assets",
        8,
        "Hornet_Fight_Yell_04",
        8000,
        &["scene", "Fungus1_04"],
        68,
        None,
    ),
    ev(
        "hornet_yell_05",
        "sharedassets133.assets",
        15,
        "Hornet_Fight_Yell_05",
        8000,
        &["scene", "Fungus1_04"],
        81,
        None,
    ),
    ev(
        "hornet_yell_06",
        "sharedassets133.assets",
        19,
        "Hornet_Fight_Yell_06",
        8000,
        &["scene", "Fungus1_04"],
        69,
        None,
    ),
    ev(
        "hornet_yell_07",
        "sharedassets133.assets",
        7,
        "Hornet_Fight_Yell_07",
        8000,
        &["scene", "Fungus1_04"],
        82,
        None,
    ),
    ev(
        "hornet_yell_03",
        "sharedassets105.assets",
        12,
        "Hornet_Fight_Yell_03",
        8000,
        // Also GP1's evade in Fungus1_02 (`Hornet Encounter` `Evade`, the same asset).
        &["scene", "Fungus1_04", "Fungus1_02", "Fungus1_19"],
        80,
        None,
    ),
    ev(
        "hornet_yell_08",
        "sharedassets133.assets",
        13,
        "Hornet_Fight_Yell_08",
        8000,
        &["scene", "Fungus1_04"],
        83,
        None,
    ),
    ev(
        "hornet_yell_09",
        "sharedassets133.assets",
        16,
        "Hornet_Fight_Yell_09",
        8000,
        &["scene", "Fungus1_04"],
        84,
        None,
    ),
    ev(
        "hornet_laugh_01",
        "sharedassets133.assets",
        10,
        "Hornet_Fight_Laugh_01",
        8000,
        &["scene", "Fungus1_04"],
        75,
        None,
    ),
    ev(
        "hornet_laugh_02",
        "sharedassets133.assets",
        17,
        "Hornet_Fight_Laugh_02",
        8000,
        &["scene", "Fungus1_04"],
        85,
        None,
    ),
    ev(
        "hornet_stun_01",
        "sharedassets133.assets",
        12,
        "Hornet_Fight_Stun_01",
        8000,
        &["scene", "Fungus1_04"],
        70,
        None,
    ),
    ev(
        "hornet_stun_03",
        "sharedassets133.assets",
        20,
        "Hornet_Fight_Stun_03",
        8000,
        &["scene", "Fungus1_04"],
        86,
        None,
    ),
    ev(
        "hornet_flourish",
        "sharedassets133.assets",
        11,
        "Hornet_Fight_Flourish_02",
        8000,
        &["scene", "Fungus1_04"],
        74,
        None,
    ),
    ev(
        "hornet_greeting",
        "sharedassets133.assets",
        9,
        "Hornet_Greenpath_01",
        8000,
        &["scene", "Fungus1_04"],
        73,
        None,
    ),
    ev(
        "hornet_dash",
        "sharedassets34.assets",
        105,
        "hornet_dash",
        11025,
        &["scene", "Fungus1_04", "Fungus1_19"],
        62,
        None,
    ),
    ev(
        "hornet_jump",
        "resources.assets",
        1268,
        "hornet_jump",
        11025,
        // Also GP3's `Leave` and `Jump Out` in Fungus1_30 (`Hornet Encounter`, the same asset).
        // Jiji's `Approach` in Room_Ouiji as well.
        &["scene", "Fungus1_04", "Fungus1_30", "Room_Ouiji"],
        67,
        None,
    ),
    ev(
        "hornet_land",
        "sharedassets28.assets",
        9,
        "hornet_ground_land",
        11025,
        // Also GP3's `Land` in Fungus1_30 (`Hornet Encounter`, the same asset).
        &["scene", "Fungus1_04", "Fungus1_30", "Fungus1_19", "Room_Ouiji"],
        66,
        None,
    ),
    ev(
        "hornet_wall_land",
        "sharedassets15.assets",
        19,
        "hornet_wall_land",
        11025,
        &["scene", "Fungus1_04"],
        78,
        None,
    ),
    ev(
        "hornet_small_jump",
        "sharedassets15.assets",
        18,
        "hornet_small_jump",
        11025,
        &["scene", "Fungus1_04"],
        79,
        None,
    ),
    ev(
        "hornet_cast",
        "sharedassets133.assets",
        14,
        "hornet_cast_multiple_attack",
        5512,
        &["scene", "Fungus1_04"],
        65,
        None,
    ),
    ev(
        "hornet_needle_throw",
        "sharedassets133.assets",
        5,
        "hornet_needle_thow",
        5512,
        &["scene", "Fungus1_04", "Fungus1_19"],
        63,
        None,
    ),
    ev(
        "hornet_needle_return",
        "sharedassets133.assets",
        18,
        "hornet_needle_throw_and_return",
        5512,
        &["scene", "Fungus1_04"],
        64,
        None,
    ),
    ev(
        "hornet_needle_catch",
        "sharedassets133.assets",
        6,
        "hornet_needle_catch",
        11025,
        &["scene", "Fungus1_04"],
        77,
        None,
    ),
    ev(
        "hornet_run_loop",
        "sharedassets130.assets",
        5,
        "hornet_footstep_run_loop",
        5512,
        &["scene", "Fungus1_04"],
        76,
        None,
    ),
    ev(
        "hornet_death_cry",
        "sharedassets105.assets",
        10,
        "Hornet_Fight_Death_01",
        8000,
        &["scene", "Fungus1_04"],
        71,
        None,
    ),
    ev(
        "hornet_stun_02",
        "sharedassets105.assets",
        14,
        "Hornet_Fight_Stun_02",
        8000,
        &["scene", "Fungus1_04"],
        87,
        None,
    ),
    ev(
        "hornet_needle_spin",
        "sharedassets105.assets",
        15,
        "hornet_needle_thow_spin",
        5512,
        &["scene", "Fungus1_04"],
        88,
        None,
    ),
    ev(
        "hornet_explode",
        "resources.assets",
        1219,
        "boss_explode_clean",
        3000,
        &["scene", "Fungus1_04"],
        72,
        None,
    ),
    // Enemy families' own sounds (install read, 2026-11-28: each placed object's AudioSource and its FSM states'
    // AudioClips). Every row is late (priority 80 and on): it takes what a scene's earlier clips leave and never
    // moves one of them. One-shots first, then the looped AudioSources (game/src/scene_sfx.rs `LOOPS`), which the
    // guest plays on the scene's one loop voice, the loudest source in earshot winning it (`loop_near`).
    // The Vengefly (`Buzzer`): `chaser`'s Startle plays one of three; its AudioSource loops `buzzer_fly`.
    ev(
        "buzzer_startle_01",
        "sharedassets6.assets",
        178,
        "buzzer_startle_01",
        8000,
        &["actor", "Buzzer"],
        80,
        None,
    ),
    ev(
        "buzzer_startle_02",
        "sharedassets6.assets",
        172,
        "buzzer_startle_02",
        8000,
        &["actor", "Buzzer"],
        81,
        None,
    ),
    ev(
        "buzzer_startle_03",
        "sharedassets6.assets",
        182,
        "buzzer_startle_03",
        8000,
        &["actor", "Buzzer"],
        82,
        None,
    ),
    // The Aspid Hatcher's `Fire`.
    ev(
        "hatcher_give_birth",
        "resources.assets",
        1225,
        "hatcher_give_birth",
        8000,
        &["actor", "Hatcher"],
        83,
        None,
    ),
    // The Baldur (`Roller`, also the Elder Baldur's): `Start` and `Stop` curl, `Collide *` hits the wall.
    ev(
        "roller_curl",
        "sharedassets32.assets",
        67,
        "roller_curl",
        8000,
        &["actor", "Roller", "Blocker"],
        84,
        None,
    ),
    ev(
        "roller_hit_wall",
        "sharedassets32.assets",
        127,
        "roller_hit_wall",
        5512,
        &["actor", "Roller", "Blocker"],
        85,
        None,
    ),
    // The Elder Baldur (`Blocker`): `Open`, `Close` and `Sleep 1`, and `Fire`'s one of two spits.
    ev(
        "blocker_open",
        "resources.assets",
        1357,
        "blocker_open",
        8000,
        &["actor", "Blocker"],
        84,
        None,
    ),
    ev(
        "blocker_close",
        "resources.assets",
        1230,
        "blocker_close",
        8000,
        &["actor", "Blocker"],
        84,
        None,
    ),
    ev(
        "blocker_spit",
        "sharedassets33.assets",
        73,
        "mawlek_spit",
        5512,
        &["actor", "Blocker"],
        85,
        None,
    ),
    ev(
        "blocker_spit_b",
        "sharedassets34.assets",
        91,
        "mawlek_spit_b",
        5512,
        &["actor", "Blocker"],
        85,
        None,
    ),
    // Mosscreep (`Moss Walker`): `Shake` plays its emerge and one of three looks.
    ev(
        "moss_flyer_walker_emerge",
        "sharedassets128.assets",
        12,
        "moss_flyer_walker_emerge",
        5512,
        &["actor", "Moss Walker"],
        86,
        None,
    ),
    ev(
        "ceiling_dropper_look_2",
        "sharedassets48.assets",
        40,
        "ceiling_dropper_look_2",
        5512,
        &["actor", "Moss Walker"],
        87,
        None,
    ),
    ev(
        "ceiling_dropper_look_4",
        "sharedassets48.assets",
        36,
        "ceiling_dropper_look_4",
        5512,
        &["actor", "Moss Walker"],
        88,
        None,
    ),
    ev(
        "ceiling_dropper_look_5",
        "sharedassets48.assets",
        37,
        "ceiling_dropper_look_5",
        5512,
        &["actor", "Moss Walker"],
        89,
        None,
    ),
    // Obble (`Fat Fly`): `Fatty Fly Attack`'s volley.
    ev(
        "spitting_zombie_spit",
        "sharedassets33.assets",
        90,
        "spitting_zombie_spit",
        11025,
        &["actor", "Fat Fly"],
        90,
        None,
    ),
    // The Moss Charger: `Emerge`, `Burst`, `Submerge` and `Dig`.
    ev(
        "moss_charger_emerge",
        "sharedassets139.assets",
        3,
        "moss_charger_emerge",
        5512,
        &["actor", "Moss Charger", "Mega Moss Charger"],
        91,
        None,
    ),
    ev(
        "moss_charger_leafy_explode",
        "sharedassets139.assets",
        4,
        "moss_charger_leafy_explode",
        5512,
        &["actor", "Moss Charger", "Moss Knight"],
        92,
        None,
    ),
    ev(
        "moss_charger_return",
        "sharedassets139.assets",
        5,
        "moss_charger_return",
        5512,
        &["actor", "Moss Charger", "Mega Moss Charger"],
        93,
        None,
    ),
    ev(
        "grub_burrow",
        "sharedassets39.assets",
        18,
        "grub_burrow",
        5512,
        &["actor", "Moss Charger", "Mega Moss Charger"],
        94,
        None,
    ),
    // Squit (`Mosquito`): `Startle`'s call, the charge's prepare and charge, the wall hit.
    ev(
        "fluke_fairy_call",
        "sharedassets27.assets",
        34,
        "fluke_fairy_call",
        8000,
        &["actor", "Mosquito"],
        95,
        None,
    ),
    ev(
        "mosquito_charge_prepare",
        "sharedassets27.assets",
        32,
        "mosquito_charge_prepare",
        8000,
        &["actor", "Mosquito"],
        96,
        None,
    ),
    ev(
        "mosquito_charge_charge",
        "sharedassets27.assets",
        38,
        "mosquito_charge_charge",
        8000,
        &["actor", "Mosquito"],
        97,
        None,
    ),
    ev(
        "mosquito_wall_hit",
        "sharedassets27.assets",
        33,
        "mosquito_wall_hit",
        8000,
        &["actor", "Mosquito"],
        98,
        None,
    ),
    // NPC voices: each conversation's `AudioPlayerOneShot` (Elderbug's states play one of five, the Snail Shaman's
    // `Meet` one of four), and the Shaman's spell sounds.
    ev(
        "elderbug_01",
        "sharedassets7.assets",
        88,
        "Elderbug_01",
        5512,
        &["scene", "Town"],
        100,
        None,
    ),
    ev(
        "elderbug_02",
        "sharedassets7.assets",
        91,
        "Elderbug_02",
        5512,
        &["scene", "Town"],
        101,
        None,
    ),
    ev(
        "elderbug_03",
        "sharedassets7.assets",
        120,
        "Elderbug_03",
        5512,
        &["scene", "Town"],
        102,
        None,
    ),
    ev(
        "elderbug_04",
        "sharedassets7.assets",
        92,
        "Elderbug_04",
        5512,
        &["scene", "Town"],
        103,
        None,
    ),
    ev(
        "elderbug_05",
        "sharedassets7.assets",
        103,
        "Elderbug_05",
        5512,
        &["scene", "Town"],
        104,
        None,
    ),
    // Elderbug's ranges (host/scene_triggers.py): Turn Range's `First Call?` and Call Range's `In`.
    ev(
        "elderbug_first_call",
        "sharedassets7.assets",
        123,
        "Elderbug_first_call",
        5512,
        &["scene", "Town"],
        105,
        None,
    ),
    ev(
        "elderbug_sad",
        "sharedassets7.assets",
        127,
        "Elderbug_sad",
        5512,
        &["scene", "Town"],
        106,
        None,
    ),
    ev(
        "sly_wake_talk",
        "sharedassets10.assets",
        30,
        "Sly_wake_talk",
        5512,
        &["scene", "Room_ruinhouse"],
        100,
        None,
    ),
    // Sly in Room_shop: every `Conversation Control` state (`Meet`, `Generic`, `Mapper`, `Store Key`) plays one of
    // `Sly_talk` to `Sly_talk_05`. His rescue uses `_03` too. The shop-only clips are appended below.
    ev(
        "sly_talk_03",
        "sharedassets10.assets",
        38,
        "Sly_talk_03",
        5512,
        &["scene", "Room_ruinhouse", "Room_shop"],
        101,
        None,
    ),
    // Iselda in Room_mapper: `Conversation Control`'s `Meet` (`Iselda_Shop_talk_01`), `Convo 1`
    // (`Iselda_Shop_talk_02`, which `shop_control`'s `Iselda` also plays as her shelf opens) and `Repeat`
    // (`Iselda_Shop_talk_03`); `Shop Anim`'s `Shop Start` plays `Iselda_Shop_Open`.
    ev(
        "iselda_shop_talk_01",
        "sharedassets12.assets",
        8,
        "Iselda_Shop_talk_01",
        5512,
        &["scene", "Room_mapper"],
        100,
        None,
    ),
    ev(
        "iselda_shop_talk_02",
        "sharedassets10.assets",
        35,
        "Iselda_Shop_talk_02",
        5512,
        &["scene", "Room_mapper"],
        101,
        None,
    ),
    ev(
        "iselda_shop_talk_03",
        "sharedassets12.assets",
        6,
        "Iselda_Shop_talk_03",
        5512,
        &["scene", "Room_mapper"],
        102,
        None,
    ),
    ev(
        "iselda_shop_open",
        "sharedassets12.assets",
        9,
        "Iselda_Shop_Open",
        5512,
        &["scene", "Room_mapper"],
        103,
        None,
    ),
    // Salubra in Room_Charm_Shop: `Conversation Control`'s `Meet` plays `Salubra_Talk`, `Generic`
    // `Salubra_Talk_04`, `Combo`, `Overcharm` and `Truth` one of `Salubra_Talk`, `_02`, `_03`; `Extra Anim`'s
    // `Shop Start` (the `Shop Region`'s SHOP START) plays `Salubra_Shop_Greet` (game/src/salubra.rs, shop.rs).
    ev(
        "salubra_talk",
        "sharedassets10.assets",
        28,
        "Salubra_Talk",
        5512,
        &["scene", "Room_Charm_Shop"],
        100,
        None,
    ),
    ev(
        "salubra_talk_02",
        "sharedassets10.assets",
        20,
        "Salubra_Talk_02",
        5512,
        &["scene", "Room_Charm_Shop"],
        101,
        None,
    ),
    ev(
        "salubra_talk_03",
        "sharedassets10.assets",
        19,
        "Salubra_Talk_03",
        5512,
        &["scene", "Room_Charm_Shop"],
        102,
        None,
    ),
    ev(
        "salubra_talk_04",
        "sharedassets10.assets",
        41,
        "Salubra_Talk_04",
        5512,
        &["scene", "Room_Charm_Shop"],
        103,
        None,
    ),
    ev(
        "salubra_shop_greet",
        "sharedassets10.assets",
        40,
        "Salubra_Shop_Greet",
        5512,
        &["scene", "Room_Charm_Shop"],
        104,
        None,
    ),
    // The shops' list (`Item List Control`, Room_shop 476, Room_mapper 475, Room_Charm_Shop 470): `Can't Buy` plays
    // `sword_hit_reject` (resources.assets 1278) and `Confirm Control`'s `Thankyou` `shiny_item_pickup` (1337); Sly's
    // `Shop Open Voice` (Room_shop 517/550) plays `Sly_shop_open` on SHOP WINDOW UP (game/src/shop.rs).
    ev(
        "sly_shop_open",
        "sharedassets17.assets",
        11,
        "Sly_shop_open",
        5512,
        &["scene", "Room_shop"],
        105,
        None,
    ),
    ev(
        "shop_reject",
        "resources.assets",
        1278,
        "sword_hit_reject",
        11025,
        &["scene", "Room_shop", "Room_mapper", "Room_Charm_Shop"],
        106,
        None,
    ),
    ev(
        "shop_thankyou",
        "resources.assets",
        1337,
        "shiny_item_pickup",
        11025,
        &["scene", "Room_shop", "Room_mapper", "Room_Charm_Shop"],
        107,
        None,
    ),
    // The stag stations (Crossroads_47, Fungus1_16_alt, Room_Town_Stag_Station): the `Bell`'s `Bell Control` `Get Parameters` plays
    // `bell_hit`; `Stag Control`'s `Arrive Pause` `stag_arrive`; `Meeting` and `Open map` one of `Stag_01` to
    // `Stag_05` (game/src/stag.rs).
    ev(
        "bell_hit",
        "sharedassets9.assets",
        45,
        "bell_hit",
        5512,
        &["scene", "Crossroads_47", "Fungus1_16_alt", "Room_Town_Stag_Station"],
        100,
        None,
    ),
    ev(
        "stag_arrive",
        "sharedassets9.assets",
        43,
        "stag_arrive",
        5512,
        &["scene", "Crossroads_47", "Fungus1_16_alt", "Room_Town_Stag_Station"],
        101,
        None,
    ),
    ev(
        "stag_01",
        "sharedassets9.assets",
        42,
        "Stag_01",
        5512,
        &["scene", "Crossroads_47", "Fungus1_16_alt", "Room_Town_Stag_Station"],
        102,
        None,
    ),
    ev(
        "stag_02",
        "sharedassets9.assets",
        44,
        "Stag_02",
        5512,
        &["scene", "Crossroads_47", "Fungus1_16_alt", "Room_Town_Stag_Station"],
        103,
        None,
    ),
    ev(
        "stag_03",
        "sharedassets9.assets",
        55,
        "Stag_03",
        5512,
        &["scene", "Crossroads_47", "Fungus1_16_alt", "Room_Town_Stag_Station"],
        104,
        None,
    ),
    ev(
        "stag_04",
        "sharedassets9.assets",
        49,
        "Stag_04",
        5512,
        &["scene", "Crossroads_47", "Fungus1_16_alt", "Room_Town_Stag_Station"],
        105,
        None,
    ),
    ev(
        "stag_05",
        "sharedassets9.assets",
        50,
        "Stag_05",
        5512,
        &["scene", "Crossroads_47", "Fungus1_16_alt", "Room_Town_Stag_Station"],
        106,
        None,
    ),
    ev(
        "shaman_01",
        "sharedassets76.assets",
        36,
        "Shaman_01",
        5512,
        &["scene", "Crossroads_ShamanTemple"],
        100,
        None,
    ),
    ev(
        "shaman_02",
        "sharedassets76.assets",
        34,
        "Shaman_02",
        5512,
        &["scene", "Crossroads_ShamanTemple"],
        101,
        None,
    ),
    ev(
        "shaman_03",
        "sharedassets76.assets",
        33,
        "Shaman_03",
        5512,
        &["scene", "Crossroads_ShamanTemple"],
        102,
        None,
    ),
    ev(
        "shaman_04",
        "sharedassets76.assets",
        37,
        "Shaman_04",
        5512,
        &["scene", "Crossroads_ShamanTemple"],
        103,
        None,
    ),
    ev(
        "shaman_charging_spell",
        "sharedassets76.assets",
        35,
        "shaman_charging_spell",
        5512,
        &["scene", "Crossroads_ShamanTemple"],
        104,
        None,
    ),
    ev(
        "shaman_spell",
        "sharedassets43.assets",
        16,
        "shaman_spell",
        5512,
        &["scene", "Crossroads_ShamanTemple"],
        105,
        None,
    ),
    ev(
        "cornifer_01",
        "sharedassets64.assets",
        12,
        "Cornifer_01",
        5512,
        &["scene", "Crossroads_33", "Fungus1_06"],
        100,
        None,
    ),
    ev(
        "cornifer_02",
        "sharedassets64.assets",
        10,
        "Cornifer_02",
        5512,
        &["scene", "Crossroads_33", "Fungus1_06"],
        101,
        None,
    ),
    ev(
        "cornifer_03",
        "sharedassets64.assets",
        6,
        "Cornifer_03",
        5512,
        &["scene", "Crossroads_33", "Fungus1_06"],
        102,
        None,
    ),
    ev(
        "cornifer_05",
        "sharedassets64.assets",
        9,
        "Cornifer_05",
        5512,
        &["scene", "Crossroads_33", "Fungus1_06"],
        103,
        None,
    ),
    ev(
        "cornifer_06",
        "sharedassets64.assets",
        11,
        "Cornifer_06",
        5512,
        &["scene", "Crossroads_33", "Fungus1_06"],
        104,
        None,
    ),
    ev(
        "cornifer_07",
        "sharedassets64.assets",
        7,
        "Cornifer_07",
        5512,
        &["scene", "Crossroads_33", "Fungus1_06"],
        105,
        None,
    ),
    ev(
        "cornifer_08",
        "sharedassets64.assets",
        8,
        "Cornifer_08",
        5512,
        &["scene", "Crossroads_33", "Fungus1_06"],
        106,
        None,
    ),
    // Msg Control's Top Up also plays this for the Journal and Cloak.
    ev(
        "spell_information_screen",
        "resources.assets",
        1221,
        "spell_information_screen",
        3000,
        &["scene", "Crossroads_33", "Fungus1_06", "Fungus1_08", "Fungus1_04"],
        107,
        None,
    ),
    ev(
        "grub_king_wave",
        "sharedassets68.assets",
        25,
        "Grub_King_wave",
        5512,
        &["scene", "Crossroads_38"],
        100,
        None,
    ),
    ev(
        "grub_king_cheer_01",
        "sharedassets68.assets",
        9,
        "Grub_king_cheer_01",
        5512,
        &["scene", "Crossroads_38"],
        101,
        None,
    ),
    ev(
        "grub_king_cheer_02",
        "sharedassets68.assets",
        15,
        "Grub_king_cheer_02",
        5512,
        &["scene", "Crossroads_38"],
        102,
        None,
    ),
    ev(
        "grub_king_cheer_03",
        "sharedassets68.assets",
        11,
        "Grub_king_cheer_03",
        5512,
        &["scene", "Crossroads_38"],
        103,
        None,
    ),
    // King's Pass's opening fall (Tutorial_01, `Initial Fall Impact` FSM `Control`, state `Flock`, all at volume
    // 1): the flock's two calls, the second 0.75 s after the first, and `S75 Opening Sting-08` through the 2D
    // actor player. Keep the original SPU fit request because the solver balances the other rows against it.
    // A tight bank refuses it, so the player streams its full 15 s of stereo on XA channel two.
    ev(
        "pigeon_fly_away_3",
        "sharedassets6.assets",
        169,
        "pigeon_fly_away_3",
        5512,
        &["scene", "Tutorial_01"],
        104,
        None,
    ),
    ev(
        "pigeon_fly_away_2",
        "sharedassets6.assets",
        104,
        "pigeon_fly_away_2",
        5512,
        &["scene", "Tutorial_01"],
        105,
        None,
    ),
    ev(
        "opening_sting",
        "sharedassets6.assets",
        125,
        "S75 Opening Sting-08",
        5512,
        &["scene", "Tutorial_01"],
        106,
        None,
    ),
    // Looped AudioSources, consecutive from `buzzer_fly` to `grub_king_cry` (game/src/scene_sfx.rs
    // `is_loop`; the spare rows after it are named there one by one). Long
    // loops start at 4,000 or 3,000 Hz; the allocator lowers any that do not fit.
    ev(
        "buzzer_fly",
        "sharedassets6.assets",
        151,
        "buzzer_fly",
        4000,
        &["actor", "Buzzer"],
        120,
        None,
    ),
    ev(
        "fly_flying",
        "sharedassets33.assets",
        22,
        "fly_flying",
        5512,
        &["actor", "Fly", "Fat Fly"],
        121,
        None,
    ),
    ev(
        "climer",
        "sharedassets37.assets",
        30,
        "climer",
        5512,
        &["actor", "Climber"],
        122,
        None,
    ),
    ev(
        "crawler",
        "sharedassets6.assets",
        129,
        "crawler",
        5512,
        &["actor", "Crawler"],
        123,
        None,
    ),
    ev(
        "spitter_fly_loop",
        "sharedassets39.assets",
        20,
        "spitter_fly_loop",
        4000,
        &["actor", "Spitter"],
        124,
        None,
    ),
    ev(
        "hatcher_fly_loop",
        "sharedassets57.assets",
        12,
        "hatcher_fly_loop",
        4000,
        &["actor", "Hatcher"],
        125,
        None,
    ),
    ev(
        "roller_rolling",
        "sharedassets32.assets",
        97,
        "roller_rolling",
        5512,
        &["actor", "Roller", "Blocker"],
        126,
        None,
    ),
    ev(
        "moss_walker_footstep_loop",
        "sharedassets128.assets",
        9,
        "moss_walker_footstep_loop",
        5512,
        &["actor", "Moss Walker"],
        127,
        None,
    ),
    ev(
        "mosquito_fly_loop",
        "sharedassets27.assets",
        37,
        "mosquito_fly_loop",
        5512,
        &["actor", "Mosquito"],
        128,
        None,
    ),
    ev(
        "moss_charger_charging",
        "sharedassets139.assets",
        6,
        "moss_charger_charging",
        5512,
        &["actor", "Moss Charger", "Mega Moss Charger"],
        129,
        None,
    ),
    ev(
        "moss_charger_small_run",
        "sharedassets139.assets",
        7,
        "moss_charger_small_run",
        5512,
        &["actor", "Moss Charger"],
        130,
        None,
    ),
    ev(
        "mossy_vagabonds_infected_throb",
        "sharedassets37.assets",
        25,
        "mossy_vagabonds_infected_throb",
        3000,
        &["actor", "Egg Sac"],
        131,
        None,
    ),
    ev(
        "cornifer_scribbling_loop",
        "sharedassets64.assets",
        14,
        "cornifer_scribbling_loop",
        4000,
        &["scene", "Crossroads_33", "Fungus1_06"],
        132,
        None,
    ),
    ev(
        "sly_dazed_loop",
        "sharedassets20.assets",
        4,
        "Sly_dazed_loop",
        3000,
        &["scene", "Room_ruinhouse"],
        134,
        None,
    ),
    ev(
        "grub_king_cry",
        "sharedassets68.assets",
        13,
        "grub_king_cry",
        4500,
        &["scene", "Crossroads_38"],
        133,
        None,
    ),
    // Spare rows (SPARE_PRIORITY on), appended so every earlier event keeps its index: each takes only what all of a
    // scene's other clips leave, at the highest ladder rate that fits, and never lowers or displaces one. Where it
    // does not fit it is refused: a one-shot's play is then a counted miss, a loop's offer is dropped (game/src/scene_sfx.rs
    // `is_loop` and `weight_of` name them one by one).
    // Gruz Mother's body AudioSource (level40 `Giant Fly`: loop, volume 1, rolloff 39 to 50, not PlayOnAwake):
    // `Fly`, `Buzz` and `Super End` play big_fly_flying (5.20 s), `Charge` swaps in big_fly_charge_loop (1.37 s),
    // `Charge Antic` and `Charge Recover L/R/U/D` stop it (AudioStop). Crossroads_04's earlier rows leave 256 bytes
    // and these need 4,784 and 1,280 bytes even at 1600 Hz (8,944 and 3,152 at their row rates), so they sound only
    // once a layout leaves that room.
    ev(
        "big_fly_flying",
        "sharedassets32.assets",
        133,
        "big_fly_flying",
        3000,
        &["scene", "Crossroads_04"],
        200,
        None,
    ),
    ev(
        "big_fly_charge_loop",
        "sharedassets32.assets",
        112,
        "big_fly_charge_loop",
        4000,
        &["scene", "Crossroads_04"],
        201,
        None,
    ),
    // The compact actor tier's clips (host/enemy_families.json, `fsm_actor::Family::sounds` and `voice_loop`):
    // Plant Turret `Wake` and `Fire` AudioPlaySimple plant_turret_emerge and plant_turret_spit; Plant Trap `Ready`
    // AudioPlaySimple plant_trap_bite_new; the Acid Walker's own AudioSource loops acid_walker_walk_loop (PlayOnAwake),
    // `Walk` AudioPlay starts it and `Blocked Down` AudioStop stops it. Every one of their AudioSources has volume 1 and
    // the actor rolloff. The Lazy Flyer's tree plays nothing.
    ev(
        "plant_trap_bite_new",
        "sharedassets128.assets",
        13,
        "plant_trap_bite_new",
        5512,
        &["actor", "Plant Trap"],
        204,
        None,
    ),
    ev(
        "plant_turret_emerge",
        "sharedassets140.assets",
        20,
        "plant_turret_emerge",
        5512,
        &["actor", "Plant Turret"],
        203,
        None,
    ),
    ev(
        "plant_turret_spit",
        "sharedassets140.assets",
        27,
        "plant_turret_spit",
        5512,
        &["actor", "Plant Turret"],
        202,
        None,
    ),
    ev(
        "acid_walker_walk_loop",
        "sharedassets140.assets",
        26,
        "acid_walker_walk_loop",
        4000,
        &["actor", "Acid Walker"],
        205,
        None,
    ),
    // King's Pass's collapsing floor (`collapse tute` `Break`, host/breakables.py): with breakable_wall_death and
    // false_knight_land_1st_time, both already in the scene, it plays this one: 6.7 s of stereo, at 3000 Hz as
    // the False Knight's long clips start; last in the scene's order, so it is refused before anything there already.
    ev(
        "break_wall_after_tutorial_area",
        "sharedassets6.assets",
        97,
        "break_wall_after_tutorial_area",
        3000,
        &["scene", "Tutorial_01"],
        206,
        None,
    ),
    // Zote's Stand (sharedassets148.assets:190) and Conversation Control (:195, Buzzer 1 and
    // Buzzer 2). Late rows after this room's existing clips, in playback order. Append the ids
    // so no earlier scene's route counters move. Keep the full tails through the rate allocator.
    ev(
        "zote_get_up",
        "sharedassets148.assets",
        11,
        "zote_get_up",
        5512,
        &["scene", "Fungus1_20_v02"],
        124,
        None,
    ),
    ev(
        "zote_02",
        "sharedassets7.assets",
        96,
        "Zote_02",
        5512,
        &["scene", "Fungus1_20_v02"],
        125,
        None,
    ),
    ev(
        "zote_01",
        "sharedassets7.assets",
        102,
        "Zote_01",
        5512,
        &["scene", "Fungus1_20_v02"],
        126,
        None,
    ),
    // Conversation Control. Myla switches from singing to speech in Meet 1 B.
    // Quirrel's first three conversations share four alternatives, Repeat has
    // its own. Append the shop alternatives too, preserving existing event ids.
    ev(
        "miner_05",
        "sharedassets73.assets",
        37,
        "Miner_05",
        5512,
        &["scene", "Crossroads_45"],
        127,
        None,
    ),
    ev(
        "quirrel_01",
        "sharedassets19.assets",
        21,
        "Quirrel_01",
        5512,
        &["scene", "Room_Slug_Shrine", "Room_temple"],
        128,
        None,
    ),
    ev(
        "quirrel_02",
        "sharedassets19.assets",
        36,
        "Quirrel_02",
        5512,
        &["scene", "Room_Slug_Shrine", "Room_temple"],
        129,
        None,
    ),
    ev(
        "quirrel_03",
        "sharedassets19.assets",
        23,
        "Quirrel_03",
        5512,
        &["scene", "Room_Slug_Shrine", "Room_temple"],
        130,
        None,
    ),
    ev(
        "quirrel_04",
        "sharedassets19.assets",
        33,
        "Quirrel_04",
        5512,
        &["scene", "Room_Slug_Shrine", "Room_temple"],
        131,
        None,
    ),
    ev(
        "quirrel_05_hmmm",
        "sharedassets19.assets",
        20,
        "Quirrel_05_hmmm",
        5512,
        &["scene", "Room_Slug_Shrine", "Room_temple"],
        132,
        None,
    ),
    ev(
        "sly_talk",
        "sharedassets10.assets",
        26,
        "Sly_talk",
        5512,
        &["scene", "Room_shop"],
        133,
        None,
    ),
    ev(
        "sly_talk_02",
        "sharedassets10.assets",
        24,
        "Sly_talk_02",
        5512,
        &["scene", "Room_shop"],
        134,
        None,
    ),
    ev(
        "sly_talk_04",
        "sharedassets17.assets",
        10,
        "Sly_talk_04",
        5512,
        &["scene", "Room_shop"],
        135,
        None,
    ),
    ev(
        "sly_talk_05",
        "sharedassets17.assets",
        12,
        "Sly_talk_05",
        5512,
        &["scene", "Room_shop"],
        136,
        None,
    ),
    ev(
        "miner_01",
        "sharedassets73.assets",
        36,
        "Miner_01",
        5512,
        &["scene", "Crossroads_45"],
        137,
        None,
    ),
    ev(
        "miner_02",
        "sharedassets73.assets",
        38,
        "Miner_02",
        5512,
        &["scene", "Crossroads_45"],
        138,
        None,
    ),
    ev(
        "miner_03",
        "sharedassets73.assets",
        41,
        "Miner_03",
        5512,
        &["scene", "Crossroads_45"],
        139,
        None,
    ),
    ev(
        "miner_04",
        "sharedassets73.assets",
        33,
        "Miner_04",
        5512,
        &["scene", "Crossroads_45"],
        140,
        None,
    ),
    ev(
        "sly_wake_01",
        "sharedassets20.assets",
        5,
        "Sly_wake_01",
        5512,
        &["scene", "Room_ruinhouse"],
        99,
        None,
    ),
    // The Jiji Door (Dirtmouth): `Activate`, `Tween Antic` and `Slam End` (game/src/jiji.rs).
    ev(
        "manhole_key_turn",
        "sharedassets7.assets",
        108,
        "manhole_key_turn",
        5512,
        &["scene", "Town"],
        149,
        None,
    ),
    ev(
        "jiji_door_open_1",
        "sharedassets7.assets",
        107,
        "jiji_door_open_pt_1",
        5512,
        &["scene", "Town"],
        150,
        None,
    ),
    ev(
        "jiji_door_open_2",
        "sharedassets7.assets",
        98,
        "jiji_door_open_pt_2",
        5512,
        &["scene", "Town"],
        151,
        None,
    ),
    // Zote in Dirtmouth: `1` and `Repeat` play `Zote_05`, `2` plays `Zote_03`.
    ev(
        "zote_05",
        "sharedassets7.assets",
        122,
        "Zote_05",
        5512,
        &["scene", "Town"],
        153,
        None,
    ),
    ev(
        "zote_03",
        "sharedassets7.assets",
        126,
        "Zote_03",
        5512,
        &["scene", "Town"],
        154,
        None,
    ),
    // Jiji (Room_Ouiji): his `Conversation Control`'s talk and greet, the summoning, and `Approach` and `Retreat`.
    ev(
        "jiji_retreat_01",
        "sharedassets28.assets",
        11,
        "Jiji_retreat_01",
        5512,
        &["scene", "Room_Ouiji"],
        100,
        None,
    ),
    ev(
        "jiji_greet",
        "sharedassets28.assets",
        14,
        "Jiji_Greet",
        5512,
        &["scene", "Room_Ouiji"],
        101,
        None,
    ),
    ev(
        "jiji_talk_01",
        "sharedassets28.assets",
        10,
        "Jiji_talk_01",
        5512,
        &["scene", "Room_Ouiji"],
        102,
        None,
    ),
    ev(
        "jiji_summon",
        "sharedassets28.assets",
        8,
        "Jiji_Summon",
        5512,
        &["scene", "Room_Ouiji"],
        103,
        None,
    ),
    ev(
        "jiji_retreat_02",
        "sharedassets28.assets",
        13,
        "Jiji_retreat_02",
        5512,
        &["scene", "Room_Ouiji"],
        104,
        None,
    ),
    ev(
        "dark_spell_absorb",
        "sharedassets28.assets",
        7,
        "dark_spell_absorb",
        5512,
        &["scene", "Room_Ouiji"],
        105,
        None,
    ),
    ev(
        "dark_spell_get",
        "resources.assets",
        1198,
        "dark_spell_get",
        5512,
        &["scene", "Room_Ouiji"],
        106,
        None,
    ),
    ev(
        "jiji_talk_03",
        "sharedassets28.assets",
        12,
        "Jiji_talk_03",
        5512,
        &["scene", "Room_Ouiji"],
        107,
        None,
    ),
    ev(
        "jiji_talk_04",
        "sharedassets28.assets",
        15,
        "Jiji_talk_04",
        5512,
        &["scene", "Room_Ouiji"],
        108,
        None,
    ),
    // The Hunter (Fungus1_08): `Meet` and `Convo 3` play `_01`, `Convo 1` `_03`, `Convo 2` `_04`, `All Entries` `_02`.
    ev(
        "hunter_talk_01",
        "sharedassets137.assets",
        22,
        "Hunter_Talk_01",
        5512,
        &["scene", "Fungus1_08"],
        155,
        None,
    ),
    ev(
        "hunter_talk_03",
        "sharedassets137.assets",
        17,
        "Hunter_Talk_03",
        5512,
        &["scene", "Fungus1_08"],
        156,
        None,
    ),
    ev(
        "hunter_talk_04",
        "sharedassets137.assets",
        18,
        "Hunter_Talk_04",
        5512,
        &["scene", "Fungus1_08"],
        157,
        None,
    ),
    ev(
        "hunter_talk_02",
        "sharedassets137.assets",
        16,
        "Hunter_Talk_02",
        5512,
        &["scene", "Fungus1_08"],
        158,
        None,
    ),
    // The Mossman_Shaker's `Attack Antic` and `Attack`, the Mossman_Runner's `Lunge`, the Grass Hopper's `Jump`, and the Husk
    // Warrior's lunges, which draw one of five swords (two here). Late rows: they take what a scene's own clips leave.
    ev(
        "mossman_shaker_explode_prepare",
        "sharedassets128.assets",
        11,
        "mossman_shaker_explode_prepare",
        5512,
        &["actor", "Mossman_Shaker"],
        207,
        None,
    ),
    ev(
        "zombie_fungus_a_explode",
        "sharedassets128.assets",
        20,
        "zombie_fungus_a_explode",
        5512,
        &["actor", "Mossman_Shaker"],
        208,
        None,
    ),
    ev(
        "mossman_roll_attack",
        "sharedassets128.assets",
        22,
        "mossman_roll_attack",
        5512,
        &["actor", "Mossman_Runner"],
        209,
        None,
    ),
    ev(
        "grass_hopper_jump",
        "sharedassets34.assets",
        73,
        "grass_hopper_jump",
        5512,
        &["actor", "Grass Hopper"],
        210,
        None,
    ),
    ev(
        "sword_1",
        "sharedassets32.assets",
        93,
        "sword_1",
        5512,
        &["actor", "Zombie Shield"],
        211,
        None,
    ),
    ev(
        "sword_5",
        "sharedassets32.assets",
        77,
        "sword_5",
        5512,
        &["actor", "Zombie Shield"],
        212,
        None,
    ),
    // The Moss Knight, the ones it misses least last: `Attack1 Lunge` and `Attack 2 Slash` its sword, every antic a rustle and
    // a cry. The Massive Moss Charger's `Shake` loops the rustle; its leap lands on `mimic_spider_land`.
    ev(
        "moss_knight_sword",
        "sharedassets149.assets",
        10,
        "moss_knight_sword",
        5512,
        &["actor", "Moss Knight"],
        213,
        None,
    ),
    ev(
        "moss_knight_rustle",
        "sharedassets137.assets",
        15,
        "moss_knight_rustle",
        5512,
        &["actor", "Moss Knight", "Mega Moss Charger"],
        214,
        None,
    ),
    ev(
        "moss_knight_spit",
        "sharedassets149.assets",
        11,
        "moss_knight_spit",
        5512,
        &["actor", "Moss Knight"],
        215,
        None,
    ),
    ev(
        "moss_knight_attack_01",
        "sharedassets149.assets",
        18,
        "Moss_Knight_attack_01",
        5512,
        &["actor", "Moss Knight"],
        216,
        None,
    ),
    ev(
        "moss_knight_attack_04",
        "sharedassets149.assets",
        8,
        "Moss_Knight_attack_04",
        5512,
        &["actor", "Moss Knight"],
        217,
        None,
    ),
    ev(
        "moss_knight_attack_02",
        "sharedassets149.assets",
        14,
        "Moss_Knight_attack_02",
        5512,
        &["actor", "Moss Knight"],
        218,
        None,
    ),
    ev(
        "moss_knight_attack_03",
        "sharedassets149.assets",
        16,
        "Moss_Knight_attack_03",
        5512,
        &["actor", "Moss Knight"],
        219,
        None,
    ),
    ev(
        "moss_knight_jump",
        "sharedassets149.assets",
        7,
        "moss_knight_jump",
        5512,
        &["actor", "Moss Knight"],
        220,
        None,
    ),
    ev(
        "moss_knight_land",
        "sharedassets149.assets",
        19,
        "moss_knight_land",
        5512,
        &["actor", "Moss Knight"],
        221,
        None,
    ),
    ev(
        "moss_knight_attack_05",
        "sharedassets149.assets",
        9,
        "Moss_Knight_attack_05",
        5512,
        &["actor", "Moss Knight"],
        222,
        None,
    ),
    ev(
        "moss_knight_attack_06",
        "sharedassets149.assets",
        6,
        "Moss_Knight_attack_06",
        5512,
        &["actor", "Moss Knight"],
        223,
        None,
    ),
    ev(
        "mimic_spider_land",
        "sharedassets156.assets",
        6,
        "mimic_spider_land",
        5512,
        &["actor", "Mega Moss Charger"],
        224,
        None,
    ),
    // The False Knight's cries, fight rows (FIGHT_ROWS): Crossroads_10's bank has no room for them, so they take the
    // neighbours' stems' bytes while the gates are shut. `Hit` and `Hit 2` play one of the six head-hit clips at random
    // (AudioPlayerOneShot), `Voice?` and `Voice? 2` one of the five attack cries.
    ev(
        "false_knight_head_hit_1",
        "sharedassets48.assets",
        35,
        "Fknight_hit_01",
        5512,
        &["scene", "Crossroads_10"],
        220,
        None,
    ),
    ev(
        "false_knight_head_hit_2",
        "sharedassets48.assets",
        24,
        "false_knight_head_damage_2",
        5512,
        &["scene", "Crossroads_10"],
        221,
        None,
    ),
    ev(
        "false_knight_head_hit_3",
        "sharedassets48.assets",
        33,
        "Fknight_hit_02",
        5512,
        &["scene", "Crossroads_10"],
        222,
        None,
    ),
    ev(
        "false_knight_head_hit_4",
        "sharedassets48.assets",
        23,
        "Fknight_hit_03",
        5512,
        &["scene", "Crossroads_10"],
        223,
        None,
    ),
    ev(
        "false_knight_head_hit_5",
        "sharedassets48.assets",
        26,
        "Fknight_hit_05",
        5512,
        &["scene", "Crossroads_10"],
        224,
        None,
    ),
    ev(
        "false_knight_head_hit_6",
        "sharedassets48.assets",
        44,
        "Fknight_hit_06",
        5512,
        &["scene", "Crossroads_10"],
        225,
        None,
    ),
    ev(
        "false_knight_attack_1",
        "sharedassets48.assets",
        32,
        "False_Knight_Attack_New_01",
        5512,
        &["scene", "Crossroads_10"],
        226,
        None,
    ),
    ev(
        "false_knight_attack_2",
        "sharedassets48.assets",
        41,
        "False_Knight_Attack_New_02",
        5512,
        &["scene", "Crossroads_10"],
        227,
        None,
    ),
    ev(
        "false_knight_attack_3",
        "sharedassets48.assets",
        20,
        "False_Knight_Attack_New_03",
        5512,
        &["scene", "Crossroads_10"],
        228,
        None,
    ),
    ev(
        "false_knight_attack_4",
        "sharedassets48.assets",
        27,
        "False_Knight_Attack_New_04",
        5512,
        &["scene", "Crossroads_10"],
        229,
        None,
    ),
    ev(
        "false_knight_attack_5",
        "sharedassets48.assets",
        18,
        "False_Knight_Attack_New_05",
        5512,
        &["scene", "Crossroads_10"],
        230,
        None,
    ),    // In Crossroads_05 the bank leaves no room for spare rows, so a minimal set (grub_alert, grub_sad_3 and one cry,
    // grub_sad_idle_02) joins that scene's fit instead (GRUB_FIT_IN).
    // `Grub Control` (level39 FSM 4852): Leave's second grub_free, Hero Close's AudioPlayRandom (grub_alert and two
    // looks), Sad Sound's three and Cry's four (Idle's WaitRandom 3 to 6 s while the Knight is away). Spare rows, in
    // that order, in grub_free_1's scenes at its rate: each sounds only where its scene leaves room, never in another
    // clip's place (game/src/frame.rs GRUB_SOUNDS).
    ev(
        "grub_free_2",
        "sharedassets39.assets",
        19,
        "grub_free_2",
        5512,
        &[
            "scene",
            "Crossroads_03",
            "Crossroads_05",
            "Crossroads_31",
            "Crossroads_35",
            "Crossroads_48",
            "Fungus1_06",
            "Fungus1_07",
            "Fungus1_13",
            "Fungus1_21",
        ],
        231,
        None,
    ),
    ev(
        "grub_alert",
        "sharedassets33.assets",
        36,
        "grub_alert",
        5512,
        &[
            "scene",
            "Crossroads_03",
            "Crossroads_31",
            "Crossroads_35",
            "Crossroads_48",
            "Fungus1_06",
            "Fungus1_07",
            "Fungus1_13",
            "Fungus1_21",
        ],
        232,
        None,
    ),
    ev(
        "grub_idle_or_look_1",
        "sharedassets33.assets",
        92,
        "grub_idle_or_look_1",
        5512,
        &[
            "scene",
            "Crossroads_03",
            "Crossroads_05",
            "Crossroads_31",
            "Crossroads_35",
            "Crossroads_48",
            "Fungus1_06",
            "Fungus1_07",
            "Fungus1_13",
            "Fungus1_21",
        ],
        233,
        None,
    ),
    ev(
        "grub_idle_or_look_2",
        "sharedassets33.assets",
        40,
        "grub_idle_or_look_2",
        5512,
        &[
            "scene",
            "Crossroads_03",
            "Crossroads_05",
            "Crossroads_31",
            "Crossroads_35",
            "Crossroads_48",
            "Fungus1_06",
            "Fungus1_07",
            "Fungus1_13",
            "Fungus1_21",
        ],
        234,
        None,
    ),
    ev(
        "grub_sad_1",
        "sharedassets33.assets",
        76,
        "grub_sad_1",
        5512,
        &[
            "scene",
            "Crossroads_03",
            "Crossroads_05",
            "Crossroads_31",
            "Crossroads_35",
            "Crossroads_48",
            "Fungus1_06",
            "Fungus1_07",
            "Fungus1_13",
            "Fungus1_21",
        ],
        235,
        None,
    ),
    ev(
        "grub_sad_2",
        "sharedassets33.assets",
        52,
        "grub_sad_2",
        5512,
        &[
            "scene",
            "Crossroads_03",
            "Crossroads_05",
            "Crossroads_31",
            "Crossroads_35",
            "Crossroads_48",
            "Fungus1_06",
            "Fungus1_07",
            "Fungus1_13",
            "Fungus1_21",
        ],
        236,
        None,
    ),
    ev(
        "grub_sad_3",
        "sharedassets33.assets",
        28,
        "grub_sad_3",
        5512,
        &[
            "scene",
            "Crossroads_03",
            "Crossroads_31",
            "Crossroads_35",
            "Crossroads_48",
            "Fungus1_06",
            "Fungus1_07",
            "Fungus1_13",
            "Fungus1_21",
        ],
        237,
        None,
    ),
    ev(
        "grub_sad_idle_01",
        "sharedassets33.assets",
        100,
        "Grub_sad_idle_01",
        5512,
        &[
            "scene",
            "Crossroads_03",
            "Crossroads_05",
            "Crossroads_31",
            "Crossroads_35",
            "Crossroads_48",
            "Fungus1_06",
            "Fungus1_07",
            "Fungus1_13",
            "Fungus1_21",
        ],
        238,
        None,
    ),
    ev(
        "grub_sad_idle_02",
        "sharedassets33.assets",
        88,
        "Grub_sad_idle_02",
        5512,
        &[
            "scene",
            "Crossroads_03",
            "Crossroads_31",
            "Crossroads_35",
            "Crossroads_48",
            "Fungus1_06",
            "Fungus1_07",
            "Fungus1_13",
            "Fungus1_21",
        ],
        239,
        None,
    ),
    ev(
        "grub_sad_idle_03",
        "sharedassets33.assets",
        45,
        "Grub_sad_idle_03",
        5512,
        &[
            "scene",
            "Crossroads_03",
            "Crossroads_05",
            "Crossroads_31",
            "Crossroads_35",
            "Crossroads_48",
            "Fungus1_06",
            "Fungus1_07",
            "Fungus1_13",
            "Fungus1_21",
        ],
        240,
        None,
    ),
    ev(
        "grub_sad_idle_04",
        "sharedassets33.assets",
        29,
        "Grub_sad_idle_04",
        5512,
        &[
            "scene",
            "Crossroads_03",
            "Crossroads_05",
            "Crossroads_31",
            "Crossroads_35",
            "Crossroads_48",
            "Fungus1_06",
            "Fungus1_07",
            "Fungus1_13",
            "Fungus1_21",
        ],
        241,
        None,
    ),
    // `Journal Msg` (resources.assets FSM 22661): `Half` plays Hunter_Journal_Short on the first kill of a name, `Full`
    // Hunter_Journal_Long when its kills are done (EnemyDeathEffects.ShowJournalUpdateMsg, only once hasJournal).
    // Spare rows in every scene: a kill can come anywhere, and each sounds only where its scene leaves room.
    ev(
        "hunter_journal_short",
        "resources.assets",
        1274,
        "Hunter_Journal_Short",
        5512,
        &["all"],
        242,
        None,
    ),
    ev(
        "hunter_journal_long",
        "resources.assets",
        1291,
        "Hunter_Journal_Long",
        5512,
        &["all"],
        243,
        None,
    ),    // Map Update Msg (sharedassets7 FSM 663) `Set`: AudioPlaySimple on its own AudioSource, ui_map_update, as a bench
    // rest adds rooms to the quill's map. Spare in every scene: a bench is in many, and it sounds where there is room.
    ev(
        "ui_map_update",
        "sharedassets7.assets",
        111,
        "ui_map_update",
        5512,
        &["all"],
        244,
        None,
    ),
    // level37:4780 Mender Bug Ctrl, Startle, AudioPlayerOneShotSingle.
    // Full clip. Even when the scene bank is full a quality-checked
    // 7000 Hz copy fits between geo and ambience.
    ev(
        "mender_startle",
        "sharedassets37.assets",
        22,
        "Mender_startle",
        11025,
        &["scene", "Crossroads_01"],
        245,
        None,
    ),
    // GrubBGControl (level68), the five idle and six wave choices. These
    // live inside the King cry allocation only when the homes are occupied.
    ev("grub_idle_01", "sharedassets68.assets", 24, "grub_idle_01", 3400, &["homes"], 133, None),
    ev("grub_idle_02", "sharedassets68.assets", 20, "grub_idle_02", 3400, &["homes"], 133, None),
    ev("grub_idle_03", "sharedassets68.assets", 26, "grub_idle_03", 3400, &["homes"], 133, None),
    ev("grub_idle_04", "sharedassets68.assets", 10, "grub_idle_04", 3400, &["homes"], 133, None),
    ev("grub_idle_06", "sharedassets68.assets", 8, "grub_idle_06", 3400, &["homes"], 133, None),
    ev("grub_wave", "sharedassets68.assets", 19, "Grub_wave", 3400, &["homes"], 133, None),
    ev("grub_wave_01", "sharedassets68.assets", 28, "Grub_wave_01", 3400, &["homes"], 133, None),
    ev("grub_wave_02", "sharedassets68.assets", 6, "Grub_wave_02", 3400, &["homes"], 133, None),
    ev("grub_wave_03", "sharedassets68.assets", 27, "Grub_wave_03", 3400, &["homes"], 133, None),
    ev("grub_wave_04", "sharedassets68.assets", 22, "Grub_wave_04", 3400, &["homes"], 133, None),
    ev("grub_wave_05", "sharedassets68.assets", 16, "Grub_wave_05", 3400, &["homes"], 133, None),
    // Stag Bell's Box Disappear Anim and Bell Up. Add these after the map
    // and station voices so no existing entry changes rate or address.
    ev("toll_machine_activate", "sharedassets9.assets", 52, "toll_machine_activate", 5512, &["station"], 134, None),
    ev("bell_rise", "sharedassets9.assets", 54, "bell_rise", 5512, &["station"], 134, None),
    // Get Fireball (level76:14187), Start and Get. The two restoration
    // rows return False Knight's resident samples to their original slots.
    ev("spell_pickup_pickup", "sharedassets27.assets", 42, "spell_pickup_pickup", 3300, &["mound"], 135, None),
    ev("spell_pickup_final_boom", "sharedassets10.assets", 36, "spell_pickup_final_boom", 4100, &["mound"], 135, None),
    ev("restore_boss_land", "sharedassets32.assets", 131, "false_knight_land", 5512, &["mound"], 135, None),
    ev("restore_boss_swing", "sharedassets48.assets", 39, "false_knight_swing", 22050, &["mound"], 135, None),
    // Spike Ball control (sharedassets140:137), Break and Nail Hit respectively.
    ev("plant_turret_projectile_break", "sharedassets140.assets", 24, "plant_turret_projectile_break",
        5512, &["actor", "Plant Turret"], 268, None),
    ev("moss_knight_projectile_break", "sharedassets140.assets", 25, "moss_knight_projectile_break",
        5512, &["actor", "Plant Turret"], 268, None),
    // Corpse Plant Turret (sharedassets140:143), Fart and Done. Both
    // AudioPlayerOneShotSingle actions use the actor player at 0.8, pitch 1.
    ev("fungus_balloon_death_3", "sharedassets140.assets", 22, "fungus_balloon_death_3",
        11025, &["actor", "Plant Turret", "Plant Turret Right"], 269, None),
    ev("fungus_balloon_death_final_pop", "sharedassets140.assets", 21, "fungus_balloon_death_final_pop",
        11025, &["actor", "Plant Turret", "Plant Turret Right"], 269, None),
    // Death Spurt's Acid state. Only two of the three scenes have Acid Boxes. `Knight Acid Death` plays it too: the other
    // scenes with acid take it as `leftover`.
    ev("acid_splash", "resources.assets", 1211, "acid_splash",
        11025, &["scene", "Fungus1_11", "Fungus1_12"], 270, None),
    // Corpse Plant Turret, ObjectBounce (sharedassets140:160).
    // Range(0, clips.Length - 1) selects slots 0 or 1, excluding the duplicate at 2.
    ev("mushroom_walk_through_1", "sharedassets56.assets", 11, "mushroom_walk_through_1",
        11025, &["actor", "Plant Turret", "Plant Turret Right"], 271, None),
    ev("mushroom_walk_through_2", "sharedassets56.assets", 12, "mushroom_walk_through_2",
        11025, &["actor", "Plant Turret", "Plant Turret Right"], 271, None),
    // The hot spring (`Spa Region`): `Enter` and `Leave` at two pitch ranges, and the loop its `Heal HP` and `Heal Soul`
    // children play while there is something to add.
    ev("water_splash", "sharedassets31.assets", 83, "water_splash",
        11025, &["scene", "Crossroads_30"], 272, None),
    ev("spa_heal", "sharedassets0.assets", 67, "spa_heal",
        8000, &["scene", "Crossroads_30"], 272, None),
    // DustyPlatform.dustFallClips (`platform_dirt_fall`, three equal weights, and `platform_fungus`, pitch 0.85 to
    // 1.15), named by the prefab of the dust, and LiftPlatform's AudioSource (pitch 0.85 to 1.15).
    ev("plat_dirt_fall_1", "sharedassets6.assets", 170, "platform_dirt_fall_1",
        5512, &["platforms", "14497"], 273, None),
    ev("plat_dirt_fall_2", "sharedassets6.assets", 164, "platform_dirt_fall_2",
        5512, &["platforms", "14497"], 274, None),
    ev("plat_dirt_fall_3", "sharedassets6.assets", 100, "platform_dirt_fall_3",
        5512, &["platforms", "14497"], 274, None),
    ev("plat_leaves_fall", "sharedassets27.assets", 39, "leaves_fall_from_platform",
        5512, &["platforms", "759"], 273, None),
    ev("plat_lift_land", "sharedassets43.assets", 15, "platform_land_from_cr7",
        11025, &["scene", "Crossroads_07"], 273, None),
    // 4 `footstepsRunMetal`: no room's own surface, only that of regions on lifts and metal platforms (`leftover`).
    ev("hero_footsteps_metal", "resources.assets", 1312, "hero_run_footsteps_metal",
        5512, &["environment", "4"], 275, None),
    // The Pigeon's `Fly` AudioPlayRandom: three equal weights, pitch 0.9 to 1.1. King's Pass's opening flock has the
    // last two as rows of its own.
    ev("pigeon_takeoff_1", "sharedassets128.assets", 15, "pigeon_fly_away",
        5512, &["actor", "Pigeon"], 277, None),
    ev("pigeon_takeoff_2", "sharedassets6.assets", 104, "pigeon_fly_away_2",
        5512, &["actor", "Pigeon"], 276, None),
    ev("pigeon_takeoff_3", "sharedassets6.assets", 169, "pigeon_fly_away_3",
        5512, &["actor", "Pigeon"], 277, None),
];

/// Gruz Mother's and Hornet's arena gates sound like every other arena's. The Husk Guard of Crossroads_21 plays the
/// clips the one in Crossroads_48 has (hk-sound PROPOSAL: 41,744 bytes at their rows' rates against the
/// 26,912 the scene had spare, before the rain loop left its cue), late there, enemy sounds before the
/// grass and drips of the rows above.
const LATE_IN: [(&str, &str, i64); 15] = [
    ("gate_slam", "Crossroads_04", 60),
    ("gate_open", "Crossroads_04", 61),
    ("gate_slam", "Fungus1_04", 60),
    ("gate_open", "Fungus1_04", 61),
    ("zombie_guard_awake", "Crossroads_21", 72),
    ("zombie_guard_club", "Crossroads_21", 73),
    ("zombie_guard_club_prepare", "Crossroads_21", 74),
    ("zombie_guard_death", "Crossroads_21", 75),
    ("zombie_guard_club_prepare_2", "Crossroads_21", 76),
    ("zombie_guard_club_prepare_3", "Crossroads_21", 77),
    ("zombie_guard_run_loop", "Crossroads_21", 78),
    // StompLand uses the False Knight clip at 1.2x. Its 4,256 bytes at
    // 4,500 Hz fit the final 4,576-byte gap. Leave all prior rows intact.
    ("false_knight_land_1st_time", "Crossroads_21", SPARE_PRIORITY + 100),
    // The Jiji Door's `Slam End`.
    ("platform_dirt_fall_1", "Town", 152),
    // The Hunter's first roar and his `Spit`.
    ("mawlek_scream", "Fungus1_08", 152),
    ("mawlek_spit", "Fungus1_08", 153),
];

/// A jarred grub with no sound is hard to find: in Crossroads_05, whose bank has no spare room for the grub rows, a
/// minimal set of its clips joins the scene's own fit at priority 59 (the last before LATE_PRIORITY) and 1600 Hz. The
/// allocator then lowers six clips one ladder step each (11,025 to 10,000 Hz: nail_terrain, splat_3, water_drip_1 to
/// _4) and refuses nothing. Crossroads_03 and Fungus1_21 were tried the same way and left out: there the fit lowered
/// clips by more than one step, and in Fungus1_21 it refused moss_knight_rustle.
const GRUB_FIT_PRIORITY: i64 = 59;
const GRUB_FIT_RATE: i64 = 1600;
const GRUB_FIT_IN: [(&str, &str, i64); 3] = [
    ("grub_alert", "Crossroads_05", GRUB_FIT_PRIORITY),
    ("grub_sad_idle_02", "Crossroads_05", GRUB_FIT_PRIORITY),
    ("grub_sad_3", "Crossroads_05", GRUB_FIT_PRIORITY),
];

/// The `["spells"]` rows, in the order of their offsets in the spell block (`spell_block`).
const SPELLS: [&str; 6] = [
    "hero_quake_spell_prepare",
    "hero_quake_spell_impact",
    "hero_scream_spell",
    "hero_fury_charm_burst",
    "hero_thorn_counter",
    "hero_blocker_charm_block",
];
/// BANKS flags: the chunk ends with the spell block, and the bank writes the block's SPU bytes.
const SPELL_CARRIED: u8 = 1;
const SPELL_CLOBBERED: u8 = 2;
const RUNNER_LOAN: u8 = 4;

/// Where the spell block goes and which chunks carry it.
#[derive(Debug, PartialEq)]
struct SpellPlan {
    /// Its SPU address: free (no stem that can sound there, no bank clip) in as many scenes as any address
    /// is, the highest such, so a bank packed first-fit from below reaches it last.
    address: i64,
    /// The scenes where it is free.
    free: Vec<i64>,
    /// The scenes whose chunk carries it: those where it is free that the Knight can enter with it gone,
    /// from a scene where it is not free (a gate away) or from nothing (a bench he respawns or continues at).
    carriers: Vec<i64>,
}

/// `spell_block`: plan `bytes` of spell clips against each scene's free SPU (`free`, gaps after its stems and
/// bank), the gate graph (`edges`) and the bench scenes.
fn spell_block(
    free: &BTreeMap<i64, Vec<(i64, i64)>>,
    bytes: i64,
    span: (i64, i64),
    edges: &[(i64, i64)],
    benches: &HashSet<i64>,
) -> Option<SpellPlan> {
    let holds = |scene: &i64, at: i64| {
        free[scene]
            .iter()
            .any(|&(lo, hi)| lo <= at && at + bytes <= hi)
    };
    let mut best: Option<(usize, i64)> = None;
    let mut at = span.0;
    while at + bytes <= span.1 {
        let count = free.keys().filter(|s| holds(s, at)).count();
        if count > 0 && best.is_none_or(|(c, _)| count >= c) {
            best = Some((count, at));
        }
        at += 16;
    }
    let (_, address) = best?;
    let free_in: Vec<i64> = free.keys().copied().filter(|s| holds(s, address)).collect();
    let taken = |s: i64| !free_in.contains(&s);
    let carriers = free_in
        .iter()
        .copied()
        .filter(|&s| {
            benches.contains(&s)
                || edges
                    .iter()
                    .any(|&(a, b)| (a == s && taken(b)) || (b == s && taken(a)))
        })
        .collect();
    Some(SpellPlan {
        address,
        free: free_in,
        carriers,
    })
}

// ---------------------------------------------------------------- numbers

/// Python's `round(x, digits)`: the correctly rounded decimal, read back.
fn round_to(x: f64, digits: usize) -> f64 {
    format!("{x:.digits$}").parse().unwrap()
}
/// Python's `a / b` for two ints, below 2**53 so both convert exactly.
fn div(a: i64, b: i64) -> f64 {
    a as f64 / b as f64
}
fn oneshot_bytes(samples: usize) -> usize {
    samples.div_ceil(28) * 16 + 16
}
fn candidate_rates(row: i64) -> Vec<i64> {
    std::iter::once(row)
        .chain(LADDER.iter().copied().filter(|&r| r < row))
        .collect()
}
fn pitch_register(rate: i64) -> i64 {
    py_round(div(rate * 4096, 44100))
}
/// RMS level in dB of full scale.
fn level_db(samples: &[i16]) -> f64 {
    if samples.is_empty() {
        return -120.0;
    }
    let sum: i64 = samples.iter().map(|&x| x as i64 * x as i64).sum();
    let power = div(sum, samples.len() as i64);
    10.0 * (power.max(1e-12) / 1073741824.0).log10()
}
/// `trim_tail`: a clip's tail cut by `trim`, ending in a linear fade, with the
/// energy of what was dropped relative to the whole, in dB.
fn trim_tail(pcm: Vec<i16>, rate: i64, trim: Option<Trim>) -> (Vec<i16>, Option<f64>) {
    let n = pcm.len();
    let Some(trim) = trim.filter(|_| n > 0) else {
        return (pcm, None);
    };
    let keep = match trim {
        Trim::Db(value) => {
            let peak = pcm.iter().map(|&x| (x as i64).abs()).max().unwrap_or(0);
            let peak = if peak == 0 { 1 } else { peak };
            let threshold = peak as f64 * 10f64.powf(value as f64 / 20.0);
            let window = ((rate / 50) as usize).max(1);
            let mut keep = window;
            for start in (0..n).step_by(window) {
                let part = &pcm[start..(start + window).min(n)];
                let sum: i64 = part.iter().map(|&x| x as i64 * x as i64).sum();
                if div(sum, part.len() as i64).sqrt() >= threshold {
                    keep = start + part.len();
                }
            }
            keep
        }
        Trim::Seconds(s) => py_round(s * rate as f64) as usize,
    };
    let keep = keep.min(n);
    let total: i64 = pcm.iter().map(|&x| x as i64 * x as i64).sum();
    let total = if total == 0 { 1 } else { total };
    let dropped: i64 = pcm[keep..].iter().map(|&x| x as i64 * x as i64).sum();
    let fade = keep.min(py_round(TRIM_FADE_SECONDS * rate as f64) as usize);
    let mut out = pcm[..keep].to_vec();
    for i in 0..fade {
        let at = keep - fade + i;
        out[at] = py_round(div(out[at] as i64 * (fade - i) as i64, fade as i64)) as i16;
    }
    let db = (dropped != 0).then(|| round_to(10.0 * div(dropped, total).log10(), 1));
    (out, db)
}

/// The predictor-zero one-shot encoder every scene bank shipped with up to
/// ship6 (host/cook_audio.py before the SDK encoder), kept only as the
/// baseline `fit`'s no-worse check measures against.
fn ship6_encode(samples: &[i16]) -> Vec<u8> {
    let mut out = Vec::new();
    for start in (0..samples.len()).step_by(28) {
        let mut block: Vec<i64> = samples[start..(start + 28).min(samples.len())]
            .iter()
            .map(|&x| x as i64)
            .collect();
        block.resize(28, 0);
        let peak = block.iter().map(|x| x.abs()).max().unwrap();
        let mut shift = 0;
        while shift < 12 && peak <= (7 * 4096) >> (shift + 1) {
            shift += 1;
        }
        let unit = 4096 >> shift;
        let n: Vec<u8> = block
            .iter()
            .map(|&x| (py_round(div(x, unit)).clamp(-8, 7) & 15) as u8)
            .collect();
        out.extend_from_slice(&[shift as u8, 0]);
        out.extend((0..28).step_by(2).map(|i| n[i] | (n[i + 1] << 4)));
    }
    out.extend_from_slice(&[12, 1]);
    out.extend_from_slice(&[0; 14]);
    out
}

// ---------------------------------------------------------------- clips

#[derive(Clone)]
struct Meta {
    seconds: f64,
    kept_seconds: f64,
    trim: Option<Trim>,
    dropped_energy_db: Option<f64>,
}

/// Chest Control / Open starts two one-shots on the same frame at pitch and volume 1.
/// Sum in i32. If the pair would clip, apply one constant gain to the whole cue,
/// including the tail, to preserve the balance without a limiter or a second voice.
fn mix_chest_open(lid: &mut [i16], impact: &[i16]) -> Result<()> {
    if impact.len() > lid.len() {
        return err("barrel_death_2 outlasts the chest_open slot");
    }
    let peak = lid.iter().zip(impact).map(|(&a, &b)| (i32::from(a) + i32::from(b)).abs())
        .max().unwrap_or(0);
    let divisor = peak.max(i32::from(i16::MAX));
    for (i, sample) in lid.iter_mut().enumerate() {
        let sum = i32::from(*sample) + i32::from(impact.get(i).copied().unwrap_or(0));
        *sample = (sum * i32::from(i16::MAX) / divisor) as i16;
    }
    Ok(())
}

/// The clip pipeline and its caches: source WAVs, resampled PCM and encoded
/// payloads, plus the psx-audio-cook command line.
struct Clips<'s> {
    root: PathBuf,
    source: &'s Source,
    scratch: PathBuf,
    binary: PathBuf,
    wavs: HashMap<(String, i64), Vec<u8>>,
    pcm: HashMap<String, (Vec<i16>, Meta)>,
    encoded: HashMap<String, Vec<u8>>,
    checked: HashMap<(String, i64), Check>,
}

#[derive(Clone)]
struct Check {
    pass: bool,
    ship6_fwsnrseg: f64,
    fwsnrseg: f64,
    ship6_level_off_db: f64,
    level_off_db: f64,
}

/// What `assemble` and `fit` need of the clip pipeline: payloads and sizes at
/// any rate, and, when a scene may be fitted, the allocator and the no-worse
/// check (Python's `clip_of` and `Measure`).
trait Audio {
    fn payload(&mut self, e: &Event, rate: i64) -> Result<Vec<u8>>;
    fn size(&mut self, e: &Event, rate: i64) -> Result<usize>;
    fn allocate(
        &mut self,
        rows: &[(Event, Vec<i64>, Vec<usize>, usize)],
        budget: i64,
    ) -> Result<Option<Vec<usize>>>;
    fn check(&mut self, e: &Event, rate: i64) -> Result<Check>;
    /// False for a pipeline without a `Measure`: refusals stand.
    fn can_fit(&self) -> bool {
        true
    }
}

impl Audio for Clips<'_> {
    fn payload(&mut self, e: &Event, rate: i64) -> Result<Vec<u8>> {
        Clips::payload(self, e, rate)
    }
    fn size(&mut self, e: &Event, rate: i64) -> Result<usize> {
        Clips::size(self, e, rate)
    }
    fn allocate(
        &mut self,
        rows: &[(Event, Vec<i64>, Vec<usize>, usize)],
        budget: i64,
    ) -> Result<Option<Vec<usize>>> {
        Clips::allocate(self, rows, budget)
    }
    fn check(&mut self, e: &Event, rate: i64) -> Result<Check> {
        Clips::check(self, e, rate)
    }
}

impl<'s> Clips<'s> {
    fn new(root: &Path, source: &'s Source) -> Result<Self> {
        // spu_cook.py `binary`: the SDK's cooker built from the pinned tree.
        let crate_dir = root.join("tools/psx-audio-cook");
        let target = crate_dir.join("target");
        run(
            Command::new("cargo")
                .args(["build", "-q", "--release", "--manifest-path"])
                .arg(crate_dir.join("Cargo.toml"))
                .arg("--target-dir")
                .arg(&target)
                .current_dir(root),
            None,
        )?;
        let scratch = std::env::temp_dir().join(format!("hk-scene-sfx-{}", std::process::id()));
        std::fs::create_dir_all(&scratch).map_err(|e| e.to_string())?;
        Ok(Self {
            root: root.to_path_buf(),
            source,
            scratch,
            binary: target.join("release/psx-audio-cook"),
            wavs: HashMap::new(),
            pcm: HashMap::new(),
            encoded: HashMap::new(),
            checked: HashMap::new(),
        })
    }

    /// `source_wav`: a row's source clip as WAV bytes, checked against its name.
    fn source_wav(&mut self, e: &Event) -> Result<Vec<u8>> {
        let key = (e.file.to_string(), e.path_id);
        if let Some(w) = self.wavs.get(&key) {
            return Ok(w.clone());
        }
        let file = self.source.file(e.file).map_err(|x| x.to_string())?;
        let obj: Obj = self
            .source
            .object(&file, e.path_id)
            .map_err(|x| x.to_string())?;
        let t = self.source.read(&obj).map_err(|x| x.to_string())?;
        let name = t.get("m_Name").and_then(Value::str).unwrap_or_default();
        if name != e.clip {
            return err(format!(
                "changed scene sound mapping: {}:{} is {name}, not {}",
                e.file, e.path_id, e.clip
            ));
        }
        let wav = crate::fmod::clip_wav(&self.root, self.source, &t)?;
        self.wavs.insert(key, wav.clone());
        Ok(wav)
    }

    /// `resampled`: a clip at `rate`, folded to mono by ffmpeg's resampler
    /// (cook_audio.py `convert_wav`) and trimmed, with its meta.
    fn resampled(&mut self, e: &Event, rate: i64) -> Result<(Vec<i16>, Meta)> {
        let key = format!("{}:{}:{rate}:{:?}", e.file, e.path_id, e.trim);
        if let Some(x) = self.pcm.get(&key) {
            return Ok(x.clone());
        }
        let data = self.source_wav(e)?;
        let wav = read_wav(&data)?;
        if wav.width != 2 || !(wav.channels == 1 || wav.channels == 2) {
            return err("unvalidated source PCM format or rate conversion");
        }
        let frames = wav.data.len() / (2 * wav.channels as usize);
        let pcm = if frames == 0 {
            Vec::new()
        } else {
            let out = run(
                Command::new("ffmpeg").args([
                    "-v",
                    "error",
                    "-i",
                    "pipe:0",
                    "-ar",
                    &rate.to_string(),
                    "-ac",
                    "1",
                    "-f",
                    "s16le",
                    "pipe:1",
                ]),
                Some(data.clone()),
            )?;
            let pcm = samples_of(&out);
            let expected = py_round(div(frames as i64 * rate, wav.rate as i64));
            if (pcm.len() as i64 - expected).abs() > 1 {
                return err(format!(
                    "resampled length {} is not the expected {expected}",
                    pcm.len()
                ));
            }
            pcm
        };
        let full = pcm.len();
        let (mut pcm, dropped) = trim_tail(pcm, rate, e.trim);
        if matches!(e.name, "fungus_balloon_death_3" | "fungus_balloon_death_final_pop") {
            for sample in &mut pcm {
                *sample = (i32::from(*sample) * 4 / 5) as i16;
            }
        }
        // The attached AudioSource has volume 0.9, not the spurt player's 0.8.
        if matches!(e.name, "mushroom_walk_through_1" | "mushroom_walk_through_2") {
            for sample in &mut pcm {
                *sample = (i32::from(*sample) * 9 / 10) as i16;
            }
        }
        if e.name == "chest_open" {
            let effect = Event { name: "barrel_death_2", clip: "barrel_death_2", path_id: 141, ..e.clone() };
            let (impact, _) = self.resampled(&effect, rate)?;
            mix_chest_open(&mut pcm, &impact)?;
        }
        let meta = Meta {
            seconds: round_to(div(full as i64, rate), 2),
            kept_seconds: round_to(div(pcm.len() as i64, rate), 2),
            trim: e.trim,
            dropped_energy_db: dropped,
        };
        self.pcm.insert(key, (pcm.clone(), meta.clone()));
        Ok((pcm, meta))
    }

    /// `encoded`: one clip through the SDK encoder, as a one-shot.
    fn payload(&mut self, e: &Event, rate: i64) -> Result<Vec<u8>> {
        let key = format!("{}:{}:{rate}:{:?}", e.file, e.path_id, e.trim);
        if let Some(x) = self.encoded.get(&key) {
            return Ok(x.clone());
        }
        let (pcm, _) = self.resampled(e, rate)?;
        let mut out = if pcm.is_empty() {
            Vec::new()
        } else {
            let (input, output) = (self.scratch.join("in.wav"), self.scratch.join("out.adpcm"));
            std::fs::write(&input, mono_wav(NOMINAL_RATE, &pcm)).map_err(|x| x.to_string())?;
            run(
                Command::new(&self.binary)
                    .arg("encode")
                    .arg(&input)
                    .arg(&output)
                    .args([
                        "--rate",
                        &NOMINAL_RATE.to_string(),
                        "--format",
                        "raw",
                        "--no-normalize",
                        "--no-flags",
                        "--loop",
                        "none",
                    ]),
                None,
            )?;
            let data = std::fs::read(&output).map_err(|x| x.to_string())?;
            if data.len() != pcm.len().div_ceil(28) * 16 {
                return err(format!(
                    "encoded {} bytes for {} samples",
                    data.len(),
                    pcm.len()
                ));
            }
            data
        };
        out.extend_from_slice(&[12, 1]);
        out.extend_from_slice(&[0; 14]);
        check_oneshot(&out)?;
        self.encoded.insert(key, out.clone());
        Ok(out)
    }

    fn size(&mut self, e: &Event, rate: i64) -> Result<usize> {
        Ok(oneshot_bytes(self.resampled(e, rate)?.0.len()))
    }

    /// `Measure.wav`: the row's source WAV in the scratch directory.
    fn wav_path(&mut self, e: &Event) -> Result<PathBuf> {
        let path = self.scratch.join(format!("{}.wav", e.name));
        if !path.exists() {
            let data = self.source_wav(e)?;
            // Score the two concurrent chest sounds against their combined source.
            // Otherwise the scorer treats the impact itself as encoder distortion.
            let data = if matches!(e.name, "chest_open" | "fungus_balloon_death_3" | "fungus_balloon_death_final_pop"
                | "mushroom_walk_through_1" | "mushroom_walk_through_2") {
                let rate = read_wav(&data)?.rate;
                let (reference, _) = self.resampled(e, i64::from(rate))?;
                mono_wav(rate, &reference)
            } else {
                data
            };
            std::fs::write(&path, data).map_err(|x| x.to_string())?;
        }
        Ok(path)
    }

    /// `Measure.score`: fwSNRseg of `payload` played at `rate` against the
    /// source, and the level offset of that playback from the band-limited source.
    fn score(&mut self, e: &Event, payload: &[u8], rate: i64) -> Result<(f64, f64)> {
        let (path, play, original) = (
            self.scratch.join("score.adpcm"),
            self.scratch.join("play.wav"),
            self.scratch.join("original.wav"),
        );
        std::fs::write(&path, payload).map_err(|x| x.to_string())?;
        let wav = self.wav_path(e)?;
        let out = run(
            Command::new(&self.binary)
                .arg("score")
                .arg(&wav)
                .arg(&path)
                .args(["--rate", &rate.to_string(), "--play"])
                .arg(&play)
                .arg("--original")
                .arg(&original),
            None,
        )?;
        let parsed: J = serde_json::from_slice(&out).map_err(|x| x.to_string())?;
        let fw = parsed["fwsnrseg"]
            .as_f64()
            .ok_or("score without fwsnrseg")?;
        let level = |p: &Path| -> Result<f64> {
            let w = read_wav(&std::fs::read(p).map_err(|x| x.to_string())?)?;
            Ok(level_db(&samples_of(&w.data)))
        };
        Ok((fw, level(&play)? - level(&original)?))
    }

    /// `Measure.allocate`: steps from the SDK allocator, or None when the
    /// rows' floors do not fit `budget`.
    fn allocate(
        &mut self,
        rows: &[(Event, Vec<i64>, Vec<usize>, usize)],
        budget: i64,
    ) -> Result<Option<Vec<usize>>> {
        let mut lines = vec![format!("budget\t{budget}")];
        for (e, rates, sizes, max_step) in rows {
            let len = self.resampled(e, e.rate)?.0.len();
            let weight = div(len as i64, e.rate).max(1e-3);
            let wav = self.wav_path(e)?;
            lines.push(format!(
                "{weight:.4}\t{max_step}\t{}\t{}\t{}",
                wav.display(),
                rates
                    .iter()
                    .map(i64::to_string)
                    .collect::<Vec<_>>()
                    .join(","),
                sizes
                    .iter()
                    .map(usize::to_string)
                    .collect::<Vec<_>>()
                    .join(",")
            ));
        }
        let request = self.scratch.join("plan.txt");
        std::fs::write(&request, lines.join("\n") + "\n").map_err(|x| x.to_string())?;
        let out = String::from_utf8(run(
            Command::new(&self.binary).arg("plan").arg(&request),
            None,
        )?)
        .map_err(|x| x.to_string())?;
        let out: Vec<&str> = out.split('\n').collect();
        if out[0].trim() == "none" {
            return Ok(None);
        }
        Ok(Some(
            out.iter()
                .filter(|l| !l.trim().is_empty())
                .map(|l| l.split('\t').next().unwrap().parse().unwrap())
                .collect(),
        ))
    }

    /// `Measure.check`: whether this cook at `rate` is no worse than ship6's
    /// at the row rate.
    fn check(&mut self, e: &Event, rate: i64) -> Result<Check> {
        let key = (e.name.to_string(), rate);
        if let Some(c) = self.checked.get(&key) {
            return Ok(c.clone());
        }
        let row = e.rate;
        let base_pcm = self.resampled(e, row)?.0;
        let (base_score, base_off) = self.score(e, &ship6_encode(&base_pcm), row)?;
        let payload = self.payload(e, rate)?;
        let (new_score, new_off) = self.score(e, &payload, rate)?;
        let c = Check {
            pass: new_score >= base_score
                && new_off.abs() <= base_off.abs().max(LEVEL_TOLERANCE_DB),
            ship6_fwsnrseg: base_score,
            fwsnrseg: new_score,
            ship6_level_off_db: round_to(base_off, 2),
            level_off_db: round_to(new_off, 2),
        };
        self.checked.insert(key, c.clone());
        Ok(c)
    }
}

impl Drop for Clips<'_> {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.scratch);
    }
}

// ---------------------------------------------------------------- planning

fn jstr(v: &J, k: &str) -> String {
    v.get(k).and_then(J::as_str).unwrap_or_default().to_string()
}
fn read_json(path: &Path) -> Result<J> {
    serde_json::from_slice(&std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?)
        .map_err(|e| e.to_string())
}

/// The break clip an ordinary Breakable's table holds when it holds exactly one of these, by event.
fn break_event(clip: &str) -> Option<&'static str> {
    match clip {
        "barrel_death_1" => Some("barrel_death_1"),
        "breakable_pole_death" => Some("breakable_pole_death"),
        "wagon_death" => Some("wagon_death"),
        _ => None,
    }
}

/// Breakables whose own break clip is a scene-bank event rather than the resident wall hit:
/// scene-qualified state id (`scene * 128 + state`) to (scene, event). The guest looks the id up in
/// `BREAK_SOUNDS`.
fn break_owners(report: &J) -> BTreeMap<i64, (i64, &'static str)> {
    let mut out = BTreeMap::new();
    for r in report["regions"].as_array().into_iter().flatten() {
        let scene = r["scene_id"].as_i64().unwrap_or(0);
        for b in r["breakables"].as_array().into_iter().flatten() {
            let options = b["audio"]["options"].as_array().cloned().unwrap_or_default();
            if options.len() != 1 {
                continue;
            }
            if let (Some(event), Some(state)) = (
                break_event(&jstr(&options[0], "name")),
                b["state_index"].as_i64(),
            ) {
                out.insert(scene * 128 + state, (scene, event));
            }
        }
    }
    out
}

/// `scene_needs`: per scene id, the events its content asks for.
/// Scenes with a `Switch Control` gate switch (host/world_links.py): a lever that waits before it opens. A
/// Vine Platform's cut (no wait) and a Toll Machine (paid, not struck) are not this switch.
fn gate_switch_scenes(report: &J) -> Result<HashSet<i64>> {
    Ok(report["regions"]
        .as_array()
        .ok_or("no regions")?
        .iter()
        .filter(|r| {
            r["levers"].as_array().into_iter().flatten().any(|l| {
                l["open_ticks"].as_i64().unwrap_or(0) > 0 && !l["toll"].as_bool().unwrap_or(false)
            })
        })
        .map(|r| r["scene_id"].as_i64().unwrap_or(0))
        .collect())
}

fn scene_needs(
    root: &Path,
    report: &J,
    gates: &[J],
    scenes: &[J],
    scanned: &Scan,
) -> Result<BTreeMap<i64, Vec<Event>>> {
    let by_name: HashMap<String, i64> = scenes
        .iter()
        .map(|s| (jstr(s, "scene_name"), s["scene_id"].as_i64().unwrap_or(0)))
        .collect();
    let regions = report["regions"].as_array().ok_or("no regions")?;
    let scene_of = |r: &J| r["scene_id"].as_i64().unwrap_or(0);
    let secrets_of = |r: &J| r["secrets"].as_array().cloned().unwrap_or_default();
    let benches: HashSet<i64> = regions
        .iter()
        .filter(|r| r["benches"].as_array().is_some_and(|b| !b.is_empty()))
        .map(scene_of)
        .collect();
    let family_in = |r: &J, set: &[i64]| {
        secrets_of(r)
            .iter()
            .any(|x| set.contains(&x["family"].as_i64().unwrap_or(0)))
    };
    let walls: HashSet<i64> = regions
        .iter()
        .filter(|r| family_in(r, &[1, 2]))
        .map(scene_of)
        .collect();
    let floors: HashSet<i64> = regions
        .iter()
        .filter(|r| family_in(r, &[3, 4]))
        .map(scene_of)
        .collect();
    // A collapsing floor's (`collapse small`) `Break` plays breakable_wall_death.
    let collapses: HashSet<i64> = regions
        .iter()
        .filter(|r| family_in(r, &[5]))
        .map(scene_of)
        .collect();
    // A hidden wall's `Break` plays the reveal chime too.
    let mut secrets: HashSet<i64> = walls.clone();
    for (k, v) in report["reveal_mask_scenes"]
        .as_object()
        .ok_or("no reveal_mask_scenes")?
    {
        if v["controllers"].as_array().into_iter().flatten().any(|c| {
            c.get("plays_sound")
                .is_some_and(|p| p.as_bool().unwrap_or(false) || p.as_i64().unwrap_or(0) != 0)
        }) {
            secrets.insert(k.parse().map_err(|_| "reveal mask scene id")?);
        }
    }
    let mut families: HashMap<String, HashSet<i64>> = HashMap::new();
    for region in regions {
        for actor in region["actors"].as_array().into_iter().flatten() {
            if actor
                .get("movement_supported")
                .is_some_and(|m| m.as_bool().unwrap_or(false))
            {
                let name = jstr(actor, "name");
                families
                    .entry(name.split(' ').next().unwrap_or("").to_string())
                    .or_default()
                    .insert(scene_of(region));
            }
        }
    }
    let stalactites: HashSet<i64> = regions
        .iter()
        .filter(|r| {
            r["hazards"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|h| jstr(h, "name").starts_with("Stalactite"))
        })
        .map(scene_of)
        .collect();
    let listing = |key: &str| -> HashSet<i64> {
        regions
            .iter()
            .filter(|r| r[key].as_array().is_some_and(|a| !a.is_empty()))
            .map(scene_of)
            .collect()
    };
    let grass = listing("grass");
    let drips: HashSet<i64> = regions
        .iter()
        .filter(|r| !r["drip_art"].is_null())
        .map(scene_of)
        .collect();
    // The breaker corpses (Corpse.breaker: Smash on landing): the Vengefly's, the Gruzzer's and the Aspid's.
    let corpse_smash: HashSet<i64> = ["Buzzer", "Fly", "Spitter"]
        .iter()
        .filter_map(|f| families.get(*f))
        .flatten()
        .copied()
        .collect();
    // Every scene: the terrain tink can sound wherever the Knight swings.
    let all: HashSet<i64> = scenes.iter().filter_map(|s| s["scene_id"].as_i64()).collect();
    let gate_switches = gate_switch_scenes(report)?;
    // A `VinePlatform` (host/world_links.py `vine_records`): a lever that opens at once, unpaid.
    let vine_platforms: HashSet<i64> = regions
        .iter()
        .filter(|r| {
            r["levers"].as_array().into_iter().flatten().any(|l| {
                l["open_ticks"].as_i64().unwrap_or(0) == 0 && !l["toll"].as_bool().unwrap_or(false)
            })
        })
        .map(scene_of)
        .collect();
    // The blocks the port plays `sword_hit_reject` for: `BLOCKING_ACTORS`, and every TinkEffect the port carries (`scan`).
    let mut nail_reject: HashSet<i64> = scanned.tinks.clone();
    nail_reject.extend(regions
        .iter()
        .filter(|r| {
            r["actors"].as_array().into_iter().flatten().any(|a| {
                a.get("movement_supported").is_some_and(|m| m.as_bool().unwrap_or(false))
                    && BLOCKING_ACTORS.iter().any(|f| jstr(a, "name").starts_with(f))
            })
        })
        .map(scene_of));
    // The Great Door's `Break 1`, `Break 2` and `Break` play `breakable_wall_death` as a secret wall does.
    let door_scenes: HashSet<i64> = regions
        .iter()
        .filter(|r| !r["great_door"].is_null())
        .map(scene_of)
        .collect();
    let owners = break_owners(report);
    let scenes_with = |event: &str| -> HashSet<i64> {
        owners
            .values()
            .filter(|(_, e)| *e == event)
            .map(|(scene, _)| *scene)
            .collect()
    };
    let (barrels, poles, wagons) = (
        scenes_with("barrel_death_1"),
        scenes_with("breakable_pole_death"),
        scenes_with("wagon_death"),
    );
    let arena_scenes: HashSet<i64> = gates.iter().filter_map(|g| g["scene"].as_i64()).collect();
    let totems_path = root.join(".hkpsx/soul-totems.json");
    let totems: HashSet<i64> = if totems_path.is_file() {
        read_json(&totems_path)?["totems"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|t| t["scene"].as_i64())
            .collect()
    } else {
        HashSet::new()
    };
    // host/pickups.py runs first and says which scenes hold what.
    let pickups_path = root.join(".hkpsx/pickups.json");
    let placed = if pickups_path.is_file() {
        read_json(&pickups_path)?
    } else {
        J::Object(Default::default())
    };
    let (mut chests, mut shinies, mut pieces) = (HashSet::new(), HashSet::new(), HashSet::new());
    for (k, v) in placed.as_object().into_iter().flatten() {
        let Some(&s) = by_name.get(k) else { continue };
        if v["chests"].as_array().is_some_and(|c| !c.is_empty()) {
            chests.insert(s);
        }
        let pickups = v["pickups"].as_array().cloned().unwrap_or_default();
        if pickups
            .iter()
            .any(|p| !p["touch"].as_bool().unwrap_or(false))
        {
            shinies.insert(s);
        }
        if pickups
            .iter()
            .any(|p| p["touch"].as_bool().unwrap_or(false))
        {
            pieces.insert(s);
        }
    }
    let mut needs: BTreeMap<i64, Vec<Event>> = scenes
        .iter()
        .map(|s| (s["scene_id"].as_i64().unwrap_or(0), Vec::new()))
        .collect();
    for event in EVENTS {
        let kind = event.place;
        let named = || -> Result<HashSet<i64>> {
            kind[1..]
                .iter()
                .map(|n| {
                    by_name
                        .get(*n)
                        .copied()
                        .ok_or_else(|| format!("no scene {n}"))
                })
                .collect()
        };
        // Scenes a widened selector reached beyond the ones the row was cooked for: their copy of the
        // row is late (see LATE_PRIORITY), so it never moves a clip those scenes already held.
        let mut late: HashSet<i64> = HashSet::new();
        let mut ids: HashSet<i64> = match kind[0] {
            "scene" => named()?,
            "arena" => named()?.intersection(&arena_scenes).copied().collect(),
            "benches" => benches.clone(),
            "secrets" => secrets.clone(),
            // A collapsing floor's touch plays breakable_wall_hit_2 too (`collapse tute` always, `collapse
            // small` as one of two), late where no hidden wall already put it.
            "secret_walls" => {
                late = collapses.difference(&walls).copied().collect();
                walls.union(&collapses).copied().collect()
            }
            "secret_breaks" => walls.union(&floors).copied().collect(),
            "barrels" => {
                late = barrels.difference(&floors).copied().collect();
                barrels.union(&floors).copied().collect()
            }
            "poles" => poles.clone(),
            "wagons" => wagons.clone(),
            "wall_deaths" => {
                let secrets: HashSet<i64> = walls.union(&floors).copied().collect();
                let widened: HashSet<i64> = door_scenes.union(&collapses).copied().collect();
                late = widened.difference(&secrets).copied().collect();
                secrets.union(&widened).copied().collect()
            }
            "secret_floors" => floors.clone(),
            "totems" => totems.clone(),
            "chests" => chests.clone(),
            "shinies" => shinies.clone(),
            "pieces" => pieces.clone(),
            "stalactites" => stalactites.clone(),
            "grass" => grass.clone(),
            "drips" => drips.clone(),
            "corpse_smash" => corpse_smash.clone(),
            "all" => all.clone(),
            "gate_switches" => gate_switches.clone(),
            "nail_reject" => nail_reject.clone(),
            "platforms" => scanned.platforms.iter().filter(|p| kind[1] == p.1.to_string()).map(|p| p.0).collect(),
            "gate_openings" => scanned
                .openings
                .iter()
                .filter(|o| o.1 == event.name)
                .map(|o| o.0)
                .collect(),
            "vine_platforms" => vine_platforms.clone(),
            "environment" => {
                let types: Vec<i64> = kind[1..]
                    .iter()
                    .map(|t| t.parse().map_err(|_| format!("environment type {t}")))
                    .collect::<Result<_>>()?;
                scanned
                    .environments
                    .iter()
                    .filter(|(_, e)| types.contains(e))
                    .map(|(s, _)| *s)
                    .collect()
            }
            // The spell block itself is no scene's; a scene named after it also holds the row in its own bank, for
            // where the block is not free (`lookup` in the guest falls back to the scene's row).
            "spells" => named()?,
            "homes" | "station" | "mound" => HashSet::new(),
            "family" => families.get(kind[1]).cloned().unwrap_or_default(),
            // Scenes with a supported actor named any of the prefixes (the whole name, or it and a space).
            "actor" => regions
                .iter()
                .filter(|r| {
                    r["actors"].as_array().into_iter().flatten().any(|a| {
                        let name = jstr(a, "name");
                        a.get("movement_supported").is_some_and(|m| m.as_bool().unwrap_or(false))
                            && kind[1..].iter().any(|p| name == *p || name.starts_with(&format!("{p} ")))
                    })
                })
                .map(scene_of)
                .collect(),
            other => return err(format!("unknown scene sound selector {other}")),
        };
        // level158:9213/9261 play sharedassets9:52 when the paid box
        // drops. 9286 and 9313 play sharedassets39:17 on the Open broadcast.
        if matches!(event.name, "toll_machine_activate" | "switch_gate_gate") {
            if let Some(&scene) = by_name.get("Fungus1_31") {
                if ids.insert(scene) {
                    late.insert(scene);
                }
            }
        }
        for scene in ids {
            if let Some(list) = needs.get_mut(&scene) {
                let mut row = event.clone();
                if late.contains(&scene) {
                    row.priority += LATE_PRIORITY;
                }
                list.push(row);
            }
        }
    }
    // A shared row a later arena needs as well, at a late priority there so
    // that scene's existing clips keep their fit (see LATE_PRIORITY).
    for event in EVENTS {
        for &(name, scene_name, priority) in LATE_IN.iter().chain(&GRUB_FIT_IN) {
            if name != event.name {
                continue;
            }
            let scene = *by_name.get(scene_name).ok_or("late scene")?;
            if let Some(list) = needs.get_mut(&scene) {
                if !list.contains(event) {
                    // GRUB_FIT_IN's rows start at the ladder's floor, so the fit makes room for the least.
                    let grub = priority == GRUB_FIT_PRIORITY;
                    list.push(Event {
                        priority,
                        rate: if grub { GRUB_FIT_RATE } else { event.rate },
                        ..event.clone()
                    });
                }
            }
        }
    }
    // A gate opening's clip whose row is placed for other scenes (Fungus1_22's `Metal Gate` plays the arenas'
    // `gate_open`): late in the switch's scene, after every row above.
    for &(scene, name, _, _) in &scanned.openings {
        let event = EVENTS.iter().find(|e| e.name == name).ok_or("opening row")?;
        if let Some(list) = needs.get_mut(&scene) {
            if !list.iter().any(|e| e.name == name) {
                list.push(Event {
                    priority: OPENING_PRIORITY,
                    ..event.clone()
                });
            }
        }
    }
    Ok(needs)
}

/// Where a gate opening's shared row goes in its switch's scene: after the catalogue's own rows.
const OPENING_PRIORITY: i64 = 97;

/// The guest finds a spell's row by its event (game/src/scene_sfx.rs `lookup`): they are the last
/// rows of the catalogue, in SPELLS order. Both are constants, so the build checks this before the
/// cook (`cargo hk-build` pre-flight) as well as here.
pub fn check_spell_rows() -> Result<()> {
    // The guest finds a spell's row by its event (game/src/scene_sfx.rs `lookup`): they are consecutive rows, in SPELLS order.
    let first = EVENTS.iter().position(|e| e.name == SPELLS[0]).ok_or("spell row")?;
    if SPELLS
        .iter()
        .enumerate()
        .any(|(i, n)| EVENTS.get(first + i).is_none_or(|e| e.name != *n))
    {
        return err("the spell rows are not consecutive in SPELLS order");
    }
    Ok(())
}

// Free one uninterrupted extension of the spell block. Only change destinations,
// never the payload order, pitch, duration, or admission of an existing row.
// Move the two samples to the verified ends of the UI and Geo banks. The
// Runner address range is unavailable here (Crossroads_16 has a Runner bank).
fn shell_room(bank: &mut Bank, tails: &[(i64, i64)]) -> Result<()> {
    if tails.len() != 2 || bank.entries.is_empty() {
        return err("missing shell sound layout");
    }
    let mut old = bank.entries[0].spu_address;
    let mut next = old;
    let mut moved = 0;
    for e in &mut bank.entries {
        if e.fight || e.spu_address != old {
            return err("shell sound needs a contiguous scene bank");
        }
        old += e.bytes as i64;
        let slot = match e.event {
            "stalactite_death" => 0,
            "grass_cut_3" => 1,
            _ => {
                e.spu_address = next;
                next += e.bytes as i64;
                continue;
            }
        };
        let (lo, hi) = tails[slot];
        if lo + e.bytes as i64 > hi || moved & (1 << slot) != 0 {
            return err("shell sound resident tail occupied");
        }
        moved |= 1 << slot;
        e.spu_address = lo;
    }
    if moved != 3 {
        return err("missing shell relocation rows");
    }
    bank.free_after += old - next;
    Ok(())
}

// The first 228 ADPCM blocks of the title-only startGame sample are free
// after the playback cursor passes them. The guest checks both the address
// and the time, and Quit to Menu reloads the entire world bank from disc.
fn local_shell(bank: &mut Bank, clips: &mut dyn Audio) -> Result<()> {
    const SHELL: &str = "hero_blocker_charm_block";
    const START: i64 = 375600;
    const SIZE: usize = 3648;
    let e = EVENTS.iter().find(|e| e.name == SHELL).ok_or("missing shell")?;
    if clips.size(e, e.rate)? != SIZE || bank.entries.iter().any(|r|
        r.spu_address < START + SIZE as i64 && r.spu_address + r.bytes as i64 > START
    ) {
        return err("title shell loan layout changed");
    }
    recover_in_tails(bank, &[SHELL], &mut [(START, START + SIZE as i64)], clips)?;
    if !bank.entries.iter().any(|r| r.event == SHELL && r.rate == e.rate
        && r.spu_address == START && r.bytes == SIZE && !r.fight) {
        return err("shell missing from title loan");
    }
    Ok(())
}

// The next 225 startGame blocks fit the two shield transitions. Keep
// Elder Baldur's original rows where present, including their precision.
fn shell_transitions(bank: &mut Bank, clips: &mut dyn Audio) -> Result<()> {
    const START: i64 = 375600 + 3648;
    const END: i64 = START + 3600;
    if bank.entries.iter().any(|r| r.spu_address < END && r.spu_address + r.bytes as i64 > START) {
        return err("title shield transition loan overlaps a sample");
    }
    let names = ["blocker_close", "blocker_open"];
    recover_in_tails(bank, &names, &mut [(START, END)], clips)?;
    if names.iter().any(|&name| !bank.entries.iter().any(|r| r.event == name && !r.fight))
        || bank.entries.iter().any(|r| (START..END).contains(&r.spu_address)
            && (r.rate != 8000 || r.spu_address + r.bytes as i64 > END)) {
        return err("shield transitions missing from title loan");
    }
    Ok(())
}

// The Mound does have a Runner. Its calls and footsteps stay available.
// Use only the title tail and the two False Knight sounds, which can be
// keyed on only in Crossroads_10. The latter room always writes both
// original clips before gameplay, including on bench or cold entry.
fn mound_sounds(root: &Path, scenes: &[J], banks: &mut BTreeMap<i64, Bank>, clips: &mut dyn Audio) -> Result<()> {
    let id = |name: &str| scenes.iter().find(|s| jstr(s, "scene_name") == name).and_then(|s| s["scene_id"].as_i64());
    let Some(mound) = id("Crossroads_ShamanTemple") else { return Ok(()); };
    let boss = id("Crossroads_10").ok_or("no restoration bank for Mound sounds")?;
    let bank = banks.get_mut(&boss).ok_or("missing boss bank")?;
    let resident = std::fs::read(root.join("data/boss_sfx.adpcm")).map_err(|e| e.to_string())?;
    let mut add = |bank: &mut Bank, name: &'static str, start: i64, end: i64| -> Result<()> {
        if bank.entries.iter().any(|r| r.spu_address < end && start < r.spu_address + r.bytes as i64) {
            return err("Mound audio loan overlaps existing sample");
        }
        recover_in_tails(bank, &[name], &mut [(start, end)], clips)?;
        let event = EVENTS.iter().find(|e| e.name == name).ok_or("unknown Mound sound")?;
        let r = bank.entries.iter().find(|r| r.event == name).ok_or("Mound sound did not fit")?;
        if r.fight || r.spu_address != start || start + r.bytes as i64 > end || r.rate != event.rate {
            return err("Mound sound placement changed");
        }
        if name.starts_with("restore_") {
            let original = resident.get((start-46608) as usize..(end-46608) as usize).ok_or("resident boss range")?;
            if original.len() != r.bytes {return err("boss clip size changed")}
            bank.chunk[r.offset..r.offset+r.bytes].copy_from_slice(original);
        }
        Ok(())
    };
    add(bank, "restore_boss_land", 46608, 50960)?;
    add(bank, "restore_boss_swing", 50960, 54096)?;
    let bank = banks.get_mut(&mound).ok_or("missing Mound bank")?;
    if bank.spells & SPELL_CARRIED != 0 {return err("spell block already appended to Mound")}
    add(bank, "spell_pickup_pickup", 379248, 388160)?;
    add(bank, "spell_pickup_final_boom", 46608, 54096)
}

/// Cook the spell block, plan it against every scene's bank (`spell_block`) and append it to the chunks
/// that carry it.
fn place_spells(
    banks: &mut BTreeMap<i64, Bank>,
    ambience: &J,
    report: &J,
    clips: &mut dyn Audio,
) -> Result<(Spells, SpellPlan)> {
    check_spell_rows()?;
    let (mut block, mut offsets) = (Vec::new(), Vec::new());
    for name in SPELLS {
        let e = EVENTS.iter().find(|e| e.name == name).ok_or("spell row")?;
        offsets.push(block.len());
        block.extend_from_slice(&clips.payload(e, e.rate)?);
    }
    let mut free = BTreeMap::new();
    for (&scene, bank) in banks.iter() {
        let taken: Vec<(i64, i64)> = bank
            .entries
            .iter()
            .map(|e| (e.spu_address, e.spu_address + e.bytes as i64))
            .collect();
        free.insert(scene, subtract(&free_gaps(ambience, scene, true)?, &taken));
    }
    let edges: Vec<(i64, i64)> = ambience["gate_edges"]
        .as_array()
        .ok_or("no gate_edges")?
        .iter()
        .filter_map(|p| Some((p.get(0)?.as_i64()?, p.get(1)?.as_i64()?)))
        .collect();
    let benches: HashSet<i64> = report["regions"]
        .as_array()
        .ok_or("no regions")?
        .iter()
        .filter(|r| r["benches"].as_array().is_some_and(|b| !b.is_empty()))
        .map(|r| r["scene_id"].as_i64().unwrap_or(0))
        .collect();
    let span = (
        ambience["spu_start"].as_i64().ok_or("spu_start")?,
        ambience["spu_ceiling"].as_i64().ok_or("spu_ceiling")?,
    );
    let plan = spell_block(&free, block.len() as i64, span, &edges, &benches)
        .ok_or("the spell block fits no scene's free SPU")?;
    // A carrier always has the spell block. Every other room needs a
    // local copy on a cold start, even when a normal gate preserves it.
    for (&id, bank) in banks.iter_mut() {
        if !plan.carriers.contains(&id) {
            local_shell(bank, clips)?;
        }
        shell_transitions(bank, clips)?;
    }
    let end = plan.address + block.len() as i64;
    for bank in banks.values_mut() {
        if bank
            .entries
            .iter()
            .any(|e| e.spu_address < end && plan.address < e.spu_address + e.bytes as i64)
        {
            bank.spells |= SPELL_CLOBBERED;
        }
    }
    for scene in &plan.carriers {
        let bank = banks.get_mut(scene).ok_or("carrier without a bank")?;
        if bank.entries.is_empty() {
            bank.chunk.clear();
        }
        bank.chunk.extend_from_slice(&block);
        bank.spells |= SPELL_CARRIED;
    }
    let address = plan.address;
    Ok((
        Spells {
            block,
            offsets,
            address,
        },
        plan,
    ))
}

/// `free_gaps`: SPU gaps between ambience's start and the ring that no stem
/// able to be resident in `scene` occupies. With `unloaded` false, the bytes of
/// a stem the scene does not keep resident stay taken.
fn free_gaps(ambience: &J, scene: i64, unloaded: bool) -> Result<Vec<(i64, i64)>> {
    let g = cue_field(ambience, scene)?;
    gaps_outside(ambience, g("mask") | g("prefetch") | if unloaded { 0 } else { g("unloaded") })
}
/// A field of `scene`'s ambience cue (0 when absent).
fn cue_field(ambience: &J, scene: i64) -> Result<impl Fn(&str) -> i64 + '_> {
    let cue = ambience["cues"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|c| c["scene"].as_i64() == Some(scene))
        .ok_or("no cue")?;
    Ok(move |k: &str| cue.get(k).and_then(J::as_i64).unwrap_or(0))
}
/// `fight_gaps`: what `free_gaps` leaves with the neighbours' stems (the cue's `prefetch`) free as well. Those
/// are loaded only for a gate out of the scene, and a fight closes the scene's gates.
fn fight_gaps(ambience: &J, scene: i64) -> Result<Vec<(i64, i64)>> {
    gaps_outside(ambience, cue_field(ambience, scene)?("mask"))
}
/// SPU gaps between ambience's start and the ring that no stem in `mask` occupies.
fn gaps_outside(ambience: &J, mask: i64) -> Result<Vec<(i64, i64)>> {
    let clips = ambience["clips"].as_array().ok_or("no clips")?;
    let mut taken: Vec<(i64, i64)> = clips
        .iter()
        .enumerate()
        .filter(|(i, _)| mask >> i & 1 != 0)
        .map(|(_, c)| {
            let a = c["spu_address"].as_i64().unwrap_or(0);
            (a, a + c["spu_bytes"].as_i64().unwrap_or(0))
        })
        .collect();
    taken.sort();
    let (mut gaps, mut at) = (
        Vec::new(),
        ambience["spu_start"].as_i64().ok_or("spu_start")?,
    );
    for (lo, hi) in taken {
        if lo > at {
            gaps.push((at, lo));
        }
        at = at.max(hi);
    }
    let ceiling = ambience["spu_ceiling"].as_i64().ok_or("spu_ceiling")?;
    if ceiling > at {
        gaps.push((at, ceiling));
    }
    Ok(gaps)
}

/// `pack`: first-fit `events` in the order given into a copy of `gaps`.
type Placed = Vec<(Event, i64)>;
type Gaps = Vec<(i64, i64)>;
/// (rate per event name, refused events, floored clips that moved).
type Fitted = (Vec<(String, i64)>, Vec<Event>, Moved);
fn pack(
    events: &[Event],
    gaps: &[(i64, i64)],
    size_of: &mut dyn FnMut(&Event) -> Result<i64>,
) -> Result<(Placed, Vec<Event>, Gaps)> {
    let mut gaps = gaps.to_vec();
    let (mut placed, mut refused) = (Vec::new(), Vec::new());
    for e in events {
        let size = size_of(e)?;
        match gaps.iter().position(|(lo, hi)| hi - lo >= size) {
            Some(n) => {
                placed.push((e.clone(), gaps[n].0));
                gaps[n].0 += size;
            }
            None => refused.push(e.clone()),
        }
    }
    Ok((placed, refused, gaps))
}

/// `subtract`: `gaps` less the (lo, hi) ranges in `taken`.
fn subtract(gaps: &[(i64, i64)], taken: &[(i64, i64)]) -> Vec<(i64, i64)> {
    let mut out = Vec::new();
    for &(lo, hi) in gaps {
        let mut cuts: Vec<(i64, i64)> = taken
            .iter()
            .filter(|&&(a, b)| a < hi && lo < b)
            .map(|&(a, b)| (lo.max(a), hi.min(b)))
            .collect();
        cuts.sort();
        let mut at = lo;
        for (a, b) in cuts {
            if a > at {
                out.push((at, a));
            }
            at = at.max(b);
        }
        if hi > at {
            out.push((at, hi));
        }
    }
    out
}

type Moved = Vec<(Event, i64, Check)>;

/// `fit`: rates for a scene whose row rates refuse something, the SDK
/// allocator's choice under the no-worse floors, placed first-fit by priority
/// or else largest first.
fn fit(
    events: &[Event],
    gaps: &[(i64, i64)],
    refused_names: &HashSet<&str>,
    clips: &mut dyn Audio,
) -> Result<Fitted> {
    let budget: i64 = gaps.iter().map(|(lo, hi)| hi - lo).sum();
    let mut events = events.to_vec();
    events.sort_by_key(|e| e.priority);
    let mut dropped = Vec::new();
    let mut floors: HashMap<&'static str, Option<usize>> =
        events.iter().map(|e| (e.name, None)).collect();
    while !events.is_empty() {
        let mut options: HashMap<&str, Vec<i64>> = HashMap::new();
        let mut sizes: HashMap<&str, Vec<usize>> = HashMap::new();
        for e in &events {
            let rates = candidate_rates(e.rate);
            // Preserve the lid attack at its original Crossroads_10 fit. The
            // added impact shifts the allocation toward lower frequencies.
            if e.name == "chest_open" {
                let min = rates.iter().rposition(|&r| r >= 8000).unwrap_or(0);
                let floor = floors.get_mut(e.name).unwrap();
                *floor = Some(floor.unwrap_or(min).min(min));
            }
            let s = rates
                .iter()
                .map(|&r| clips.size(e, r))
                .collect::<Result<Vec<_>>>()?;
            options.insert(e.name, rates);
            sizes.insert(e.name, s);
        }
        let mut limit = budget;
        while limit > 0 {
            let rows: Vec<(Event, Vec<i64>, Vec<usize>, usize)> = events
                .iter()
                .map(|e| {
                    (
                        e.clone(),
                        options[e.name].clone(),
                        sizes[e.name].clone(),
                        floors[e.name].unwrap_or(options[e.name].len() - 1),
                    )
                })
                .collect();
            let Some(steps) = clips.allocate(&rows, limit)? else {
                break;
            };
            let chosen: Vec<(String, i64)> = events
                .iter()
                .zip(&steps)
                .map(|(e, &s)| (e.name.to_string(), options[e.name][s]))
                .collect();
            let rate_of = |name: &str| chosen.iter().find(|c| c.0 == name).unwrap().1;
            // A clip the scene held at its row rate may only move down as far
            // as it still beats ship6's cook; tighten and ask again.
            let mut failed = false;
            for (e, &s) in events.iter().zip(&steps) {
                if s != 0
                    && !refused_names.contains(e.name)
                    && !clips.check(e, rate_of(e.name))?.pass
                {
                    floors.insert(e.name, Some(s - 1));
                    failed = true;
                }
            }
            if failed {
                continue;
            }
            let size_of = |e: &Event| -> i64 {
                let o = &options[e.name];
                sizes[e.name][o.iter().position(|&r| r == rate_of(e.name)).unwrap()] as i64
            };
            let mut largest = events.clone();
            largest.sort_by_key(|e| -size_of(e));
            for order in [events.clone(), largest] {
                let (_, left, _) = pack(&order, gaps, &mut |e| Ok(size_of(e)))?;
                if left.is_empty() {
                    let mut moved = Vec::new();
                    for e in &events {
                        if !refused_names.contains(e.name) && rate_of(e.name) != e.rate {
                            moved.push((
                                e.clone(),
                                rate_of(e.name),
                                clips.check(e, rate_of(e.name))?,
                            ));
                        }
                    }
                    return Ok((chosen, dropped, moved));
                }
            }
            // The total fits but the gaps' shapes do not: ask for less.
            limit -= 256;
        }
        // Even the floors do not fit: refuse the lowest-priority clip whole.
        dropped.push(events.pop().unwrap());
    }
    Ok((Vec::new(), dropped, Vec::new()))
}

struct Entry {
    event: &'static str,
    spu_address: i64,
    offset: usize,
    bytes: usize,
    rate: i64,
    /// A fight row (`FIGHT_ROWS`): not uploaded at the gate; its bytes end the bank and are read again
    /// once the fight starts (game/src/scene_sfx.rs `fight_begin`).
    fight: bool,
}
// Falling Barrel Control / Break plays sharedassets37:32, the wagon sound.
// Crossroads_10's only shiny is the City Crest. It cannot be picked up until
// Action::Died ends the fight. The guest's lent-row restore already covers
// this clip's bank span. Never move a voice or shrink a clip to fit this.
fn recover_barrel(bank: &mut Bank, pickups: &J, clips: &mut dyn Audio) -> Result<()> {
    let Some([item]) = pickups.as_array().map(Vec::as_slice) else { return Ok(()) };
    if item["after_false_knight"].as_bool() != Some(true)
        || item["name"].as_str() != Some("City Crest")
        || !bank.entries.iter().any(|r| r.fight && r.event.starts_with("false_knight_"))
        || bank.entries.iter().any(|r| r.event == "wagon_death")
    {
        return Ok(());
    }
    let Some(slot) = bank.entries.iter().find(|r| !r.fight && r.event == "shiny_item_pickup") else {
        return Ok(());
    };
    let e = EVENTS.iter().find(|e| e.name == "wagon_death").unwrap();
    let bytes = clips.size(e, e.rate)?;
    let addr = slot.spu_address;
    if bytes > slot.bytes || bank.entries.iter().any(|r| {
        r.event != slot.event && r.spu_address < addr + bytes as i64 && addr < r.spu_address + r.bytes as i64
    }) {
        return Ok(());
    }
    let payload = clips.payload(e, e.rate)?;
    if bytes == 0 || bytes % 16 != 0 || payload.len() != bytes || !clips.check(e, e.rate)?.pass {
        return err("unexpected barrel break audio");
    }
    bank.entries.push(Entry {
        event: e.name, spu_address: addr, offset: bank.chunk.len(), bytes, rate: e.rate, fight: true,
    });
    bank.chunk.extend_from_slice(&payload);
    Ok(())
}

/// Level68:2517 only plays the King's cry with zero grubs. GrubBGControl
/// cannot start until at least one has been saved outside this scene.
/// The guest filters the alternate rows before uploading either bank.
fn home_voices(bank: &mut Bank, clips: &mut dyn Audio) -> Result<()> {
    let cry = bank.entries.iter().find(|r| r.event == "grub_king_cry" && !r.fight)
        .ok_or("Grub King cry missing")?;
    let mut at = cry.spu_address;
    let end = at + cry.bytes as i64;
    for e in EVENTS.iter().filter(|e| e.place == ["homes"]) {
        let payload = clips.payload(e, e.rate)?;
        let bytes = payload.len();
        if bytes == 0 || bytes % 16 != 0 || at + bytes as i64 > end {
            return err(format!("{} exceeds the Grub King cry slot by {}", e.name, at + bytes as i64 - end));
        }
        bank.entries.push(Entry {
            event: e.name, spu_address: at, offset: bank.chunk.len(), bytes, rate: e.rate, fight: false,
        });
        bank.chunk.extend_from_slice(&payload);
        at += bytes as i64;
    }
    Ok(())
}

struct Bank {
    chunk: Vec<u8>,
    entries: Vec<Entry>,
    refused: Vec<(&'static str, usize, i64)>,
    free_before: i64,
    free_after: i64,
    fitted: Option<(Vec<(String, i64)>, Moved)>,
    /// SPELL_CARRIED and SPELL_CLOBBERED.
    spells: u8,
}

/// The title samples follow the hero bank and survive boot. Geo has its
/// own fixed base. Only the two aligned suffixes are unclaimed in every cue.
fn resident_tails(root: &Path, ambience: &J) -> Result<Gaps> {
    let size = |bank: &str, manifest: &str, key: &str| -> Result<i64> {
        let bytes = std::fs::metadata(root.join(format!("data/{bank}.adpcm")))
            .map_err(|e| format!("{bank}: {e}"))?
            .len();
        let declared = crate::ambience::bank_constant(
            &root.join(format!("data/{manifest}.rs")),
            key,
            "usize",
        )?;
        if declared <= 0 || declared % 16 != 0 || bytes != declared as u64 {
            return err(format!("{bank} audio size mismatch"));
        }
        Ok(declared)
    };
    let hero = size("sfx", "sfx", "BANK_BYTES")?;
    let ui = size("ui_sfx", "sfx", "UI_BYTES")?;
    let geo = size("geo-audio", "geo-audio", "BANK_BYTES")?;
    let end = 0x1010 + hero;
    if ambience["sfx_reservation"]["end"].as_i64() != Some(end)
        || ambience["spu_start"].as_i64() != Some(0x18000)
        || end > 0x14000
        || ui > 0x14000 - end
        || geo > 0x4000
    {
        return err("unexpected resident sound layout");
    }
    Ok(vec![(end + ui, 0x14000), (0x14000 + geo, 0x18000)])
}

/// A completely refused family is silent. Try the normal spare rate ladder
/// across all its alternatives before lowering the rate. These additional
/// rows load at entry, so neither combat nor a retreat needs a disc seek.
fn recover_cries(bank: &mut Bank, tails: &mut [(i64, i64)], clips: &mut dyn Audio) -> Result<()> {
    for family in ["false_knight_attack_", "false_knight_head_hit_"] {
        // A family whose only rows wait for a fight read is silent until then: it still gets one resident clip.
        if bank.entries.iter().any(|e| !e.fight && e.event.starts_with(family)) {
            continue;
        }
        let missing: Vec<_> = EVENTS
            .iter()
            .filter(|e| e.name.starts_with(family) && bank.refused.iter().any(|r| r.0 == e.name))
            .collect();
        let Some(first) = missing.first() else {
            continue;
        };
        let mut choice = None;
        'rate: for rate in candidate_rates(first.rate) {
            for e in &missing {
                if rate > e.rate {
                    continue;
                }
                let bytes = clips.size(e, rate)? as i64;
                if let Some((gap, _)) = tails
                    .iter()
                    .enumerate()
                    .filter(|(_, (a, b))| b - a >= bytes)
                    .min_by_key(|(_, (a, b))| b - a)
                {
                    if !clips.check(e, rate)?.pass {
                        continue;
                    }
                    choice = Some((*e, rate, gap, bytes));
                    break 'rate;
                }
            }
        }
        let Some((e, rate, gap, bytes)) = choice else {
            continue;
        };
        let payload = clips.payload(e, rate)?;
        if bytes <= 0 || bytes % 16 != 0 || payload.len() as i64 != bytes {
            return err("unexpected spare clip size");
        }
        // Fight rows must remain contiguous at the very end of the bank.
        let index = bank
            .entries
            .iter()
            .position(|r| r.fight)
            .unwrap_or(bank.entries.len());
        let offset = bank
            .entries
            .get(index)
            .map_or(bank.chunk.len(), |r| r.offset);
        if bank.entries.is_empty() {
            return err("empty boss bank");
        }
        for row in &mut bank.entries[index..] {
            row.offset += payload.len();
        }
        bank.entries.insert(
            index,
            Entry {
                event: e.name,
                spu_address: tails[gap].0,
                offset,
                bytes: payload.len(),
                rate,
                fight: false,
            },
        );
        bank.chunk.splice(offset..offset, payload);
        bank.refused.retain(|r| r.0 != e.name);
        tails[gap].0 += bytes;
    }
    Ok(())
}

/// Clips a scene plays and its bank has no room for (refused), or that its rows do not name there at all, tried in
/// this order in the two resident tails once the bank is made: no stem and no other scene clip lies there, so nothing
/// moves or drops a rate for them. Each takes the highest rate from its row's down the ladder that fits what is left
/// of a tail and passes the same check as a fitted clip; one that fits nowhere stays out.
/// - Fungus1_21: the Moss Knight's cries, jump, landing and spit were all refused (16,848 bytes against 48 free). In
///   the order the duel asks for them (lane run d1-c21-s1: attack_04 ten times of 33, attack_01 seven, attack_02 four,
///   spit, jump, land and the attack_05/06 pair three each), then the nail clash on his blade.
/// - Fungus1_32: the nail clash on the Moss Knights' blades, and the lock arena's gates (no row named the scene).
/// - Fungus1_06: a Mosquito's corpse is a breaker (`corpse.breaker`) and smashes with the splat table, which only the
///   Vengefly, Gruzzer and Aspid scenes listed.
/// - Crossroads_03: before the jar opens both the cry from afar and the alert up close were silent.
/// - Crossroads_05 and _48: restore two more Hero Close calls and a second idle cry respectively.
/// - Crossroads_21: StompJump plays the other borrowed False Knight clip.
const TAIL_IN: [(&str, &[&str]); 8] = [
    ("Crossroads_01", &["mender_startle"]),
    ("Crossroads_03", &["grub_alert", "grub_sad_idle_02"]),
    ("Crossroads_05", &["grub_idle_or_look_1", "grub_idle_or_look_2"]),
    ("Crossroads_21", &["false_knight_jump"]),
    ("Crossroads_48", &["grub_sad_idle_02"]),
    (
        "Fungus1_21",
        &[
            "moss_knight_attack_04",
            "moss_knight_attack_01",
            "moss_knight_land",
            "moss_knight_jump",
            "moss_knight_attack_02",
            "moss_knight_spit",
            "moss_knight_attack_05",
            "moss_knight_attack_06",
            "moss_knight_attack_03",
            "hero_parry",
        ],
    ),
    ("Fungus1_32", &["hero_parry", "gate_slam", "gate_open"]),
    ("Fungus1_06", &["splat_1", "splat_2", "splat_3"]),
];
fn recover_in_tails(bank: &mut Bank, names: &[&str], tails: &mut [(i64, i64)], clips: &mut dyn Audio) -> Result<()> {
    if bank.entries.is_empty() {
        return Ok(());
    }
    // What this bank already holds in a tail (`recover_cries`).
    for row in &bank.entries {
        for tail in tails.iter_mut() {
            if row.spu_address >= tail.0 && row.spu_address < tail.1 {
                tail.0 = tail.0.max(row.spu_address + row.bytes as i64);
            }
        }
    }
    for name in names {
        if bank.entries.iter().any(|r| r.event == *name) {
            continue;
        }
        let e = EVENTS.iter().find(|e| e.name == *name).ok_or("tail row")?;
        let mut choice = None;
        for rate in candidate_rates(e.rate) {
            let bytes = clips.size(e, rate)? as i64;
            let Some((gap, _)) = tails
                .iter()
                .enumerate()
                .filter(|(_, (a, b))| b - a >= bytes)
                .min_by_key(|(_, (a, b))| b - a)
            else {
                continue;
            };
            // At its row's own rate it is the clip any bank would hold; a lower rate has to pass the check.
            if rate == e.rate || clips.check(e, rate)?.pass {
                choice = Some((rate, gap, bytes));
                break;
            }
        }
        let Some((rate, gap, bytes)) = choice else {
            continue;
        };
        let payload = clips.payload(e, rate)?;
        if bytes <= 0 || bytes % 16 != 0 || payload.len() as i64 != bytes {
            return err("unexpected tail clip size");
        }
        // Fight rows must remain contiguous at the very end of the bank.
        let index = bank.entries.iter().position(|r| r.fight).unwrap_or(bank.entries.len());
        let offset = bank.entries.get(index).map_or(bank.chunk.len(), |r| r.offset);
        for row in &mut bank.entries[index..] {
            row.offset += payload.len();
        }
        bank.entries.insert(
            index,
            Entry { event: e.name, spu_address: tails[gap].0, offset, bytes: payload.len(), rate, fight: false },
        );
        bank.chunk.splice(offset..offset, payload);
        bank.refused.retain(|r| r.0 != e.name);
        tails[gap].0 += bytes;
    }
    Ok(())
}

/// A bench update needs a contiguous clip. Move a contiguous group of short
/// intact sounds to spare resident-bank space and reuse the gap. Never move
/// fight rows, upload to a live Runner bank, or accept a rate below our floor.
fn recover_bench(bank: &mut Bank, tails: &[(i64, i64)], clips: &mut dyn Audio) -> Result<()> {
    if !bank.refused.iter().any(|r| r.0 == "ui_map_update") {
        return Ok(());
    }
    if bank.entries.iter().any(|e| tails.iter().any(|&(a,b)| e.spu_address < b && e.spu_address + e.bytes as i64 > a)) {
        return Ok(()); // a future resident-tail user takes precedence
    }
    if tails.iter().enumerate().any(|(i, &(a, b))| {
        a < 0 || b < a || b > 0x18000 || (a | b) & 15 != 0
            || tails[..i].iter().any(|&(x,y)| x < b && y > a)
    }) {
        return err("invalid resident bench gaps");
    }
    let mut order: Vec<_> = (0..bank.entries.len()).filter(|&i| {
        let row = &bank.entries[i];
        !row.fight && row.spu_address >= 0x18000 && row.spu_address + row.bytes as i64 <= crate::runner_audio::SPU_BASE
    }).collect();
    order.sort_by_key(|&i| bank.entries[i].spu_address);
    let mut candidates = Vec::new();
    for (first, &index) in order.iter().enumerate() {
        let start = bank.entries[index].spu_address;
        let mut end = start;
        let mut moved = Vec::new();
        let mut free = tails.to_vec();
        for &i in &order[first..] {
            let row = &bank.entries[i];
            if row.spu_address != end {
                break;
            }
            let n = row.bytes as i64;
            let Some(gap) = free.iter_mut().filter(|(a, b)| b - a >= n).min_by_key(|(a, b)| *b - *a) else {
                break;
            };
            moved.push((i, gap.0));
            gap.0 += n;
            end += n;
            candidates.push((start, end, moved.clone()));
        }
    }
    let event = EVENTS.iter().find(|e| e.name == "ui_map_update").ok_or("bench cue")?;
    for rate in candidate_rates(event.rate) {
        let n = clips.size(event, rate)? as i64;
        let Some((start, end, changes)) = candidates
            .iter()
            .filter(|(a, b, _)| b - a >= n)
            .min_by_key(|(a, b, m)| (m.len(), b - a))
        else {
            continue;
        };
        if rate != event.rate && !clips.check(event, rate)?.pass {
            continue;
        }
        for &(i, address) in changes {
            bank.entries[i].spu_address = address;
        }
        return recover_in_tails(bank, &["ui_map_update"], &mut [(*start, *end)], clips);
    }
    Ok(())
}

/// King's Pass has no Runner family. Its collapsing floor borrows that bank
/// and its call voice until the next family swap. Keep the disabled reverb tail clear.
fn recover_collapse(bank: &mut Bank, clips: &mut dyn Audio) -> Result<()> {
    use crate::runner_audio::{SPU_BASE, SPU_END};
    const NAME: &str = "break_wall_after_tutorial_area";
    let end = SPU_END - 16;
    let Some(&(_, size, rate)) = bank.refused.iter().find(|r| r.0 == NAME) else {
        return Ok(());
    };
    if size > (end - SPU_BASE) as usize || bank.entries.iter().any(|r| r.spu_address + r.bytes as i64 > SPU_BASE) {
        return err("tutorial collapse does not fit the Runner bank");
    }
    recover_in_tails(bank, &[NAME], &mut [(SPU_BASE, end)], clips)?;
    if !bank.entries.iter().any(|r| {
        r.event == NAME && r.spu_address == SPU_BASE && !r.fight && r.rate == rate && r.bytes == size
    }) {
        return err("tutorial collapse must use its full declared clip");
    }
    Ok(())
}

/// King's Pass already owns the Runner bank until a scene change. Its floor
/// collapse must stay at the base (the guest picks its voice by address).
/// Repack whole ordinary clips into the unused suffix and the checked UI/Geo
/// tails before trying the Crawlid loop. Do not change rates or evict a sound.
/// The transaction is optional: a changed source layout keeps its old bank.
fn recover_crawler(
    bank: &mut Bank,
    gaps: &[(i64, i64)],
    tails: &[(i64, i64)],
    clips: &mut dyn Audio,
) -> Result<()> {
    use crate::runner_audio::{SPU_BASE, SPU_END};
    let Some(&(_, size, rate)) = bank.refused.iter().find(|r| r.0 == "crawler") else {
        return Ok(());
    };
    let Some(collapse) = bank
        .entries
        .iter()
        .position(|e| e.event == "break_wall_after_tutorial_area" && e.spu_address == SPU_BASE)
    else {
        return Ok(());
    };
    if bank.entries.iter().any(|e| e.fight) || size == 0 || size % 16 != 0 {
        return Ok(());
    }
    let mut space = tails.to_vec();
    space.push((SPU_BASE + bank.entries[collapse].bytes as i64, SPU_END - 16));
    space.extend_from_slice(gaps);
    let mut sorted = space.clone();
    sorted.sort();
    if sorted.iter().any(|&(a, b)| {
        a < 0
            || b < a
            || a % 16 != 0
            || b % 16 != 0
            || (a < SPU_BASE + bank.entries[collapse].bytes as i64 && b > SPU_BASE)
            || b > SPU_END - 16
    }) || sorted.windows(2).any(|p| p[0].1 > p[1].0)
    {
        return err("invalid King's Pass audio gaps");
    }
    let mut order: Vec<_> = bank
        .entries
        .iter()
        .enumerate()
        .filter(|(i, _)| *i != collapse)
        .map(|(i, e)| (i, e.bytes))
        .collect();
    let extra = bank.entries.len();
    order.push((extra, size));
    order.sort_by_key(|&(_, bytes)| std::cmp::Reverse(bytes));
    let mut locations = vec![SPU_BASE; extra + 1];
    for (index, bytes) in order {
        let Some(gap) = space
            .iter_mut()
            .filter(|(a, b)| b - a >= bytes as i64)
            .min_by_key(|(a, b)| b - a)
        else {
            return Ok(());
        };
        locations[index] = gap.0;
        gap.0 += bytes as i64;
    }
    let event = EVENTS
        .iter()
        .find(|e| e.name == "crawler")
        .ok_or("crawler row")?;
    let payload = clips.payload(event, rate)?;
    if payload.len() != size || rate != event.rate {
        return err("unexpected Crawlid loop format");
    }
    for (entry, address) in bank.entries.iter_mut().zip(&locations) {
        entry.spu_address = *address;
    }
    bank.entries.push(Entry {
        event: event.name,
        spu_address: locations[extra],
        offset: bank.chunk.len(),
        bytes: size,
        rate,
        fight: false,
    });
    bank.chunk.extend_from_slice(&payload);
    bank.refused.retain(|r| r.0 != event.name);
    bank.free_after = space[tails.len() + 1..].iter().map(|(a, b)| b - a).sum();
    Ok(())
}
fn set_rate(rates: &mut Vec<(String, i64)>, name: &str, rate: i64) {
    match rates.iter_mut().find(|r| r.0 == name) {
        Some(slot) => slot.1 = rate,
        None => rates.push((name.to_string(), rate)),
    }
}
fn rate_in(rates: &[(String, i64)], name: &str) -> Option<i64> {
    rates.iter().find(|r| r.0 == name).map(|r| r.1)
}

/// `assemble`: per scene, its chunk bytes, admitted entries and refusals.
fn assemble(
    needs: &BTreeMap<i64, Vec<Event>>,
    ambience: &J,
    clips: &mut dyn Audio,
) -> Result<BTreeMap<i64, Bank>> {
    let mut banks = BTreeMap::new();
    for (&scene, events) in needs {
        let mut late: Vec<Event> = events
            .iter()
            .filter(|e| e.priority >= LATE_PRIORITY && e.priority < SPARE_PRIORITY)
            .cloned()
            .collect();
        late.sort_by_key(|e| e.priority);
        let mut spare: Vec<Event> = events
            .iter()
            .filter(|e| e.priority >= SPARE_PRIORITY)
            .cloned()
            .collect();
        spare.sort_by_key(|e| e.priority);
        let events: Vec<Event> = events
            .iter()
            .filter(|e| e.priority < LATE_PRIORITY)
            .cloned()
            .collect();
        let gaps = free_gaps(ambience, scene, false)?;
        let all_gaps = free_gaps(ambience, scene, true)?;
        let free: i64 = gaps.iter().map(|(lo, hi)| hi - lo).sum();
        // Largest-first inside one priority would pack better, but priority is
        // the contract: a lower-priority clip never displaces a higher one.
        let mut ordered = events.clone();
        ordered.sort_by_key(|e| e.priority);
        let mut rates: Vec<(String, i64)> = Vec::new();
        for e in &ordered {
            set_rate(&mut rates, e.name, e.rate);
        }
        let size_at = |clips: &mut dyn Audio, rates: &[(String, i64)], e: &Event| -> Result<i64> {
            Ok(clips.payload(e, rate_in(rates, e.name).unwrap())?.len() as i64)
        };
        let (mut placed, mut refused, mut left) =
            pack(&ordered, &gaps, &mut |e| size_at(clips, &rates, e))?;
        let mut fitted = None;
        if !refused.is_empty() && clips.can_fit() {
            let names: HashSet<&str> = refused.iter().map(|e| e.name).collect();
            let (chosen, dropped, moved) = fit(&ordered, &gaps, &names, clips)?;
            let moved = if !chosen.is_empty() {
                for (n, r) in &chosen {
                    set_rate(&mut rates, n, *r);
                }
                let kept: Vec<Event> = ordered
                    .iter()
                    .filter(|e| chosen.iter().any(|c| c.0 == e.name))
                    .cloned()
                    .collect();
                let (p, _, l) = pack(&kept, &gaps, &mut |e| size_at(clips, &rates, e))?;
                (placed, left) = (p, l);
                if placed.len() != kept.len() {
                    let mut sized: Vec<(i64, Event)> = Vec::new();
                    for e in &kept {
                        sized.push((size_at(clips, &rates, e)?, e.clone()));
                    }
                    sized.sort_by_key(|(s, _)| -s);
                    let largest: Vec<Event> = sized.into_iter().map(|(_, e)| e).collect();
                    let (p, _, l) = pack(&largest, &gaps, &mut |e| size_at(clips, &rates, e))?;
                    (placed, left) = (p, l);
                }
                if placed.len() != kept.len() {
                    return err("fit placed what pack cannot");
                }
                refused = dropped;
                moved
            } else {
                // Nothing fits even alone: keep the plain priority packing.
                Vec::new()
            };
            let fitted_rates: Vec<(String, i64)> = ordered
                .iter()
                .filter(|e| rate_in(&rates, e.name).is_some() && !refused.contains(e))
                .map(|e| (e.name.to_string(), rate_in(&rates, e.name).unwrap()))
                .collect();
            fitted = Some((fitted_rates, moved));
        }
        if !late.is_empty() {
            let mut taken = Vec::new();
            for (e, a) in &placed {
                taken.push((*a, a + size_at(clips, &rates, e)?));
            }
            let late_gaps = subtract(&all_gaps, &taken);
            for e in &late {
                set_rate(&mut rates, e.name, e.rate);
            }
            let (mut got, mut late_refused, _) =
                pack(&late, &late_gaps, &mut |e| size_at(clips, &rates, e))?;
            if !late_refused.is_empty() && clips.can_fit() {
                let names: HashSet<&str> = late.iter().map(|e| e.name).collect();
                let (chosen, dropped, _) = fit(&late, &late_gaps, &names, clips)?;
                if !chosen.is_empty() {
                    for (n, r) in &chosen {
                        set_rate(&mut rates, n, *r);
                    }
                    let kept: Vec<Event> = late
                        .iter()
                        .filter(|e| chosen.iter().any(|c| c.0 == e.name))
                        .cloned()
                        .collect();
                    got = pack(&kept, &late_gaps, &mut |e| size_at(clips, &rates, e))?.0;
                    if got.len() != kept.len() {
                        let mut sized: Vec<(i64, Event)> = Vec::new();
                        for e in &kept {
                            sized.push((size_at(clips, &rates, e)?, e.clone()));
                        }
                        sized.sort_by_key(|(s, _)| -s);
                        let largest: Vec<Event> = sized.into_iter().map(|(_, e)| e).collect();
                        got = pack(&largest, &late_gaps, &mut |e| size_at(clips, &rates, e))?.0;
                    }
                    if got.len() != kept.len() {
                        return err("fit placed what pack cannot");
                    }
                    late_refused = dropped;
                }
            }
            placed.extend(got);
            refused.extend(late_refused);
            let mut taken = Vec::new();
            for (e, a) in &placed {
                taken.push((*a, a + size_at(clips, &rates, e)?));
            }
            left = subtract(&all_gaps, &taken);
        }
        if !spare.is_empty() {
            // What every other clip leaves, each spare row at the highest rate from its own down the ladder that
            // fits a gap (see SPARE_PRIORITY).
            let mut taken = Vec::new();
            for (e, a) in &placed {
                taken.push((*a, a + size_at(clips, &rates, e)?));
            }
            let mut gaps = subtract(&all_gaps, &taken);
            for e in &spare {
                let mut found = None;
                for rate in candidate_rates(e.rate) {
                    let size = clips.size(e, rate)? as i64;
                    if let Some(n) = gaps.iter().position(|(lo, hi)| hi - lo >= size) {
                        found = Some((rate, n, size));
                        break;
                    }
                }
                match found {
                    Some((rate, n, size)) => {
                        set_rate(&mut rates, e.name, rate);
                        placed.push((e.clone(), gaps[n].0));
                        gaps[n].0 += size;
                    }
                    None => refused.push(e.clone()),
                }
            }
            left = gaps;
        }
        // A refused fight row goes where the neighbours' stems lie, at its own rate when that fits.
        let mut fights = Vec::new();
        if refused.iter().any(|e| FIGHT_ROWS.contains(&e.name)) {
            let mut taken = Vec::new();
            for (e, a) in &placed {
                if !FIGHT_LENDERS.contains(&e.name) {
                    taken.push((*a, a + size_at(clips, &rates, e)?));
                }
            }
            let mut gaps = subtract(&fight_gaps(ambience, scene)?, &taken);
            let mut kept = Vec::new();
            for e in refused.drain(..) {
                let mut found = None;
                if FIGHT_ROWS.contains(&e.name) && !FIGHT_RESIDENT.contains(&e.name) {
                    for rate in candidate_rates(e.rate) {
                        let size = clips.size(&e, rate)? as i64;
                        if let Some(n) = gaps.iter().position(|(lo, hi)| hi - lo >= size) {
                            found = Some((rate, n, size));
                            break;
                        }
                    }
                }
                match found {
                    Some((rate, n, size)) => {
                        set_rate(&mut rates, e.name, rate);
                        fights.push((e.clone(), gaps[n].0));
                        gaps[n].0 += size;
                    }
                    None => kept.push(e),
                }
            }
            refused = kept;
        }
        let (mut chunk, mut entries) = (Vec::new(), Vec::new());
        placed.sort_by_key(|(e, _)| e.priority);
        fights.sort_by_key(|(e, _)| e.priority);
        let fight_start = placed.len();
        for (i, (e, address)) in placed.iter().chain(&fights).enumerate() {
            let rate = rate_in(&rates, e.name).unwrap();
            let payload = clips.payload(e, rate)?;
            entries.push(Entry {
                event: e.name,
                spu_address: *address,
                offset: chunk.len(),
                bytes: payload.len(),
                rate,
                fight: i >= fight_start,
            });
            chunk.extend_from_slice(&payload);
        }
        let mut refused_rows = Vec::new();
        for e in &refused {
            refused_rows.push((e.name, clips.payload(e, e.rate)?.len(), e.rate));
        }
        banks.insert(
            scene,
            Bank {
                chunk: if chunk.is_empty() {
                    EMPTY.to_vec()
                } else {
                    chunk
                },
                entries,
                refused: refused_rows,
                free_before: free,
                free_after: left.iter().map(|(lo, hi)| hi - lo).sum(),
                fitted,
                spells: 0,
            },
        );
    }
    Ok(banks)
}

// ---------------------------------------------------------------- output

/// Bytes of one entry row in a chunk's head (`frame_rows`): event, a zero byte, then the five u16 fields of
/// the guest's row, little-endian.
const ROW_BYTES: usize = 12;

/// The clips a room takes only where nothing else wants the space, the spell block included, so no other clip of it moves
/// or changes: the steps of a surface only part of it has, and the splash of the Knight's death in acid.
fn leftover(
    scenes: &[J], scanned: &Scan, ambience: &J, plan: &SpellPlan, spell_bytes: i64,
    banks: &mut BTreeMap<i64, Bank>, clips: &mut dyn Audio,
) -> Result<()> {
    const ACID: [&str; 12] = [
        "Crossroads_11_alt", "Crossroads_35", "Fungus1_01", "Fungus1_02", "Fungus1_03", "Fungus1_04", "Fungus1_07",
        "Fungus1_10", "Fungus1_13", "Fungus1_17", "Fungus1_26", "Fungus1_Slug",
    ];
    for scene in scenes {
        let Some(id) = scene["scene_id"].as_i64() else { continue };
        let Some(bank) = banks.get_mut(&id) else { continue };
        let mut names: Vec<&str> = Vec::new();
        for &(_, surface) in scanned.steps.iter().filter(|s| s.0 == id) {
            let surface = surface.to_string();
            names.extend(EVENTS.iter().find(|e| e.place == ["environment", surface.as_str()]).map(|e| e.name));
        }
        if ACID.contains(&jstr(scene, "scene_name").as_str()) {
            names.push("acid_splash");
        }
        let mut taken: Vec<(i64, i64)> =
            bank.entries.iter().map(|e| (e.spu_address, e.spu_address + e.bytes as i64)).collect();
        if plan.free.contains(&id) {
            taken.push((plan.address, plan.address + spell_bytes));
        }
        let mut gaps = subtract(&free_gaps(ambience, id, true)?, &taken);
        // A carrier's chunk ends with the spell block.
        let carried = if bank.spells & SPELL_CARRIED != 0 { spell_bytes as usize } else { 0 };
        let block = bank.chunk.split_off(bank.chunk.len() - carried);
        for name in names {
            recover_in_tails(bank, &[name], &mut gaps, clips)?;
            if !bank.entries.iter().any(|e| e.event == name) {
                let e = EVENTS.iter().find(|e| e.name == name).ok_or("leftover row")?;
                bank.refused.push((e.name, clips.size(e, e.rate)?, e.rate));
            }
        }
        bank.chunk.extend(block);
    }
    Ok(())
}

/// Put each scene's entry rows at the head of its own chunk, so they reach RAM with the bank at the gate and
/// only the resident scene's rows are kept (game/src/scene_sfx.rs `ROWS`), not every scene's. The head is
/// padded to the 16-byte ADPCM block, and every clip's chunk offset moves past it. A scene with no rows keeps
/// its chunk as it is (`EMPTY`, or the spell block alone).
fn frame_rows(banks: &mut BTreeMap<i64, Bank>) {
    for bank in banks.values_mut() {
        if bank.entries.is_empty() {
            continue;
        }
        let head = (bank.entries.len() * ROW_BYTES).div_ceil(16) * 16;
        for e in &mut bank.entries {
            e.offset += head;
        }
        let mut framed = Vec::with_capacity(head + bank.chunk.len());
        for e in &bank.entries {
            let index = EVENTS.iter().position(|x| x.name == e.event).unwrap();
            // The event's low byte, then the fight bit and the event's high bits (`fight | (index >> 8) << 1`).
            assert!(index < 1 << 15, "more scene events than an entry row's event field holds");
            framed.push(index as u8);
            framed.push(u8::from(e.fight) | ((index >> 8) << 1) as u8);
            for field in [
                packed(e.spu_address, 8),
                packed(e.offset as i64, 16),
                packed(e.bytes as i64, 16),
                packed(e.rate, 1),
                u16::try_from(pitch_register(e.rate)).unwrap(),
            ] {
                framed.extend_from_slice(&field.to_le_bytes());
            }
        }
        framed.resize(head, 0);
        framed.extend_from_slice(&bank.chunk);
        bank.chunk = framed;
    }
}

/// `value / unit` for a 16-bit entry-row field: twelve bytes a row instead of twenty.
/// SPU addresses are in 8-byte units (the SPU's own), chunk offsets and clip lengths in 16-byte ADPCM blocks.
fn packed(value: i64, unit: i64) -> u16 {
    assert!(value % unit == 0, "ENTRIES field {value} is not a multiple of {unit}");
    u16::try_from(value / unit).expect("ENTRIES field exceeds 16 bits")
}

/// Surface heights for the Splash action and the bounds the corpse crosses.
/// Validate the boxes in the source bank, rather than using the Knight's
/// damage trigger, which does not distinguish acid from other hazards.
fn gulka_acid_boxes(report: &J) -> Result<String> {
    let mut rows = std::collections::BTreeSet::new();
    let mut present = std::collections::BTreeSet::new();
    for region in report["regions"].as_array().ok_or("no regions")? {
        let scene = region["scene_id"].as_i64().ok_or("missing acid scene")?;
        if !matches!(scene, 69 | 73 | 80) {
            continue;
        }
        present.insert(scene);
        for h in region["hazards"].as_array().into_iter().flatten() {
            if h["hazard_type"].as_i64() != Some(3) {
                continue;
            }
            if h["type"] != "BoxCollider2D" || h["name"] != "Acid Box" {
                return Err("unexpected Greenpath acid collider".to_string());
            }
            let mut bounds = [0i32; 4];
            for (j, coord) in bounds.iter_mut().enumerate() {
                *coord = (h["bounds"][j].as_f64().ok_or("acid bounds")? * 65536.).round() as i32;
            }
            if bounds[0] >= bounds[2] || bounds[1] >= bounds[3] {
                return Err("empty acid collider".to_string());
            }
            rows.insert((scene, bounds));
        }
    }
    let boxes: Vec<_> = rows.into_iter().collect();
    let expected = [69, 69, 73].into_iter().filter(|scene| present.contains(scene));
    if !boxes.iter().map(|row| row.0).eq(expected) {
        return Err("expected two acid boxes in Fungus1_11 and one in Fungus1_12".to_string());
    }
    Ok(format!("pub const GULKA_ACID_BOXES:[(u8,[i32;4]);{}]={boxes:?};\n", boxes.len()))
}

fn rust(
    banks: &BTreeMap<i64, Bank>,
    owners: &BTreeMap<i64, (i64, &'static str)>,
    terrain: &[(i64, [i64; 4], u8)],
    surfaces: &[[u8; 5]],
    openings: &[(i64, &'static str, i64, [i64; 2])],
    spells: &Spells,
) -> String {
    let mut lines = vec![
        "// Generated by host/scene_sfx.py: per-scene one-shot banks, read at the scene gate."
            .to_string(),
        format!("pub const EVENTS:usize={};", EVENTS.len()),
    ];
    for (index, e) in EVENTS.iter().enumerate() {
        lines.push(format!("pub const {}:u16={index};", e.name.to_uppercase()));
    }
    lines.push("/// The gain every scene clip plays at (the source's 1.0 with the banks' mix headroom).".into());
    lines.push(format!("pub const GAIN:i16={GAIN};"));
    lines.push("/// The most entry rows a scene's chunk heads (the resident scene's are kept in `ROWS`).".into());
    lines.push(format!(
        "pub const MAX_ROWS:usize={};",
        banks.values().map(|b| b.entries.len()).max().unwrap_or(0).max(1)
    ));
    let mut rows = Vec::new();
    for bank in banks.values() {
        rows.push(format!(
            "({},{},{},{}),",
            bank.chunk.len(),
            fnv(&bank.chunk),
            bank.entries.len(),
            bank.spells | if bank.entries.iter().any(|r| r.spu_address >= crate::runner_audio::SPU_BASE) {
                RUNNER_LOAN
            } else { 0 }
        ));
    }
    lines.push(
        "/// Per guest scene id: (chunk bytes, FNV-1a, entry rows at the chunk's head, SPELL_* flags and RUNNER_LOAN). A row is"
            .into(),
    );
    lines.push(
        "/// (event low byte, fight bit | event high bits << 1, SPU address / 8, offset in the chunk / 16, bytes / 16, rate, pitch register), u16s little-endian."
            .into(),
    );
    lines.push(format!(
        "pub static BANKS:[(u32,u32,u8,u8);{}]=[{}];",
        banks.len(),
        rows.concat()
    ));
    lines.push("/// The most fight rows a bank carries, and per guest scene id that carries any: (scene id, FNV-1a of".into());
    lines.push("/// the fight rows' bytes, which follow one another in the chunk).".into());
    lines.push(format!(
        "pub const MAX_FIGHT_ROWS:usize={};",
        banks.values().map(|b| b.entries.iter().filter(|e| e.fight).count()).max().unwrap_or(0).max(1)
    ));
    lines.push(format!(
        "pub static FIGHT_FNV:&[(u8,u32)]=&[{}];",
        banks
            .iter()
            .filter_map(|(scene, b)| {
                let f: Vec<&Entry> = b.entries.iter().filter(|e| e.fight).collect();
                let lo = f.first()?.offset;
                let hi = f.last().map(|e| e.offset + e.bytes)?;
                Some(format!("({scene},{}),", fnv(&b.chunk[lo..hi])))
            })
            .collect::<String>()
    ));
    lines.push("/// Per guest scene id whose fight rows lie over bank rows: (scene id, the chunk span / 16 that holds every lent".into());
    lines.push("/// row, FNV-1a of that span). The guest reads it back when the fight ends.".into());
    lines.push(format!(
        "pub static FIGHT_LENT:&[(u8,u16,u16,u32)]=&[{}];",
        banks
            .iter()
            .filter_map(|(scene, b)| {
                let over = |e: &&Entry| {
                    !e.fight
                        && b.entries.iter().any(|f| {
                            f.fight && f.spu_address < e.spu_address + e.bytes as i64 && e.spu_address < f.spu_address + f.bytes as i64
                        })
                };
                let lo = b.entries.iter().filter(over).map(|e| e.offset).min()?;
                let hi = b.entries.iter().filter(over).map(|e| e.offset + e.bytes).max()?;
                Some(format!("({scene},{},{},{}),", packed(lo as i64, 16), packed(hi as i64, 16), fnv(&b.chunk[lo..hi])))
            })
            .collect::<String>()
    ));
    lines.push("/// Ordinary Breakables whose break clip is a scene-bank event: (scene * 128 + state, event), sorted.".into());
    lines.push(format!(
        "pub static BREAK_SOUNDS:&[(u16,u16)]=&[{}];",
        owners
            .iter()
            .map(|(id, (_, event))| {
                let index = EVENTS.iter().position(|x| x.name == *event).unwrap();
                format!("({id},{index}),")
            })
            .collect::<String>()
    ));
    lines.push("/// Regions that change the surface the Knight runs on (`Scan::surfaces`): scene, x0, y0, x1, y1.".into());
    lines.push(format!("pub static SURFACE_BOX:&[[u8;5]]=&{surfaces:?};"));
    lines.push("/// World boxes (64ths of a unit, grown to the next: x0, y0, x1, y1) of the terrain colliders whose GameObject carries an active".into());
    lines.push("/// NonThunker (TERRAIN_BOX_KIND bit 1: an edge inside gives no nail tink) or a TinkEffect (bit 2: an".into());
    lines.push("/// edge inside answers the nail with sword_hit_reject), sorted by guest scene id (TERRAIN_BOX_SCENE).".into());
    lines.push(format!(
        "pub static TERRAIN_BOX:&[[i16;4]]=&[{}];",
        terrain
            .iter()
            .map(|(_, b, _)| {
                let [x0, y0, x1, y1] = [b[0] >> 10, b[1] >> 10, (b[2] + 1023) >> 10, (b[3] + 1023) >> 10]
                    .map(|v| i16::try_from(v).expect("a terrain box within 512 units"));
                format!("[{x0},{y0},{x1},{y1}],")
            })
            .collect::<String>()
    ));
    lines.push(format!(
        "pub static TERRAIN_BOX_SCENE:&[u8]=&[{}];",
        terrain.iter().map(|(scene, _, _)| format!("{scene},")).collect::<String>()
    ));
    lines.push(format!(
        "pub static TERRAIN_BOX_KIND:&[u8]=&[{}];",
        terrain.iter().map(|(_, _, kind)| format!("{kind},")).collect::<String>()
    ));
    lines.push("/// (guest scene id, event, ticks after the gate switch is struck, Q16 world point): what the gate a".into());
    lines.push("/// Switch Control opens plays on its way open, through the audio actor at the gate.".into());
    lines.push(format!(
        "pub static SWITCH_SOUNDS:&[(u8,u16,u16,[i32;2])]=&[{}];",
        openings
            .iter()
            .map(|(scene, event, tick, at)| {
                let index = EVENTS.iter().position(|x| x.name == *event).unwrap();
                format!("({scene},{index},{tick},[{},{}]),", at[0], at[1])
            })
            .collect::<String>()
    ));
    lines.push("/// The spell block (`spell_block`): its SPU address and bytes, the BANKS flags (the chunk ends with it;".into());
    lines.push("/// the bank writes its bytes), and its clips as entry rows (the offset unused: they play from the block).".into());
    lines.push(format!("pub const SPELL_SPU:u32={};", spells.address));
    lines.push(format!("pub const SPELL_BYTES:u32={};", spells.block.len()));
    lines.push(format!("pub const SPELL_CARRIED:u8={SPELL_CARRIED};"));
    lines.push(format!("pub const SPELL_CLOBBERED:u8={SPELL_CLOBBERED};"));
    lines.push(format!("pub const RUNNER_LOAN:u8={RUNNER_LOAN};"));
    let mut rows = String::new();
    for (i, name) in SPELLS.iter().enumerate() {
        let index = EVENTS.iter().position(|e| e.name == *name).unwrap();
        let end = spells
            .offsets
            .get(i + 1)
            .copied()
            .unwrap_or(spells.block.len());
        let rate = EVENTS[index].rate;
        rows += &format!(
            "({index},{},0,{},{rate},{}),",
            packed(spells.address + spells.offsets[i] as i64, 8),
            packed((end - spells.offsets[i]) as i64, 16),
            pitch_register(rate)
        );
    }
    lines.push(format!(
        "pub static SPELL_ROWS:[(u16,u16,u16,u16,u16,u16);{}]=[{rows}];",
        SPELLS.len()
    ));
    lines.join("\n") + "\n"
}

/// The cooked spell block: its clips back to back, where each starts, and its SPU address.
struct Spells {
    block: Vec<u8>,
    offsets: Vec<usize>,
    address: i64,
}

/// A terrain box's kind bits (TERRAIN_BOX_KIND): the collider's GameObject carries an active `NonThunker`,
/// so `HeroController.CheckForTerrainThunk` gives no tink off it.
pub const BOX_NON_THUNKER: u8 = 1;
/// The collider's GameObject carries a `TinkEffect` and the port cooks the collider as terrain: the nail
/// striking it plays the block effect's `sword_hit_reject`.
pub const BOX_TINK: u8 = 2;

/// What one pass over the scenes' source objects gives the banks and the guest tables.
#[derive(Default)]
struct Scan {
    /// (guest scene id, world box in Q16, BOX_* bits), sorted.
    terrain: Vec<(i64, [i64; 4], u8)>,
    /// Scenes where the nail can strike a `TinkEffect` the port carries: as terrain, a hazard, a nail
    /// bounce, an opened chest or Hornet's thrown needle.
    tinks: HashSet<i64>,
    /// (guest scene id, event, ticks after the switch is struck, world point in Q16) for each sound the
    /// gate a `Switch Control` opens plays on its way open.
    openings: Vec<(i64, &'static str, i64, [i64; 2])>,
    /// (guest scene id, its SceneManager's `environmentType`): the Knight's footstep surface there.
    environments: Vec<(i64, i64)>,
    /// (guest scene id, its bit 7 set where the room's own surface is Dust; world box in whole units) of each region that
    /// changes the surface while the Knight is in it: an `EnviroRegion`, or the `Enviro Region` FSM that does the same.
    surfaces: Vec<[u8; 5]>,
    /// (guest scene id, surface) of the same regions, whose clip the room takes as `leftover`.
    steps: BTreeSet<(i64, i64)>,
    /// (guest scene id, the `dustPrefab` of a DustyPlatform it holds).
    platforms: HashSet<(i64, i64)>,
}

/// The cooked collider sources of one scene's regions: terrain edges, hazards and nail bounces.
fn cooked_colliders(regions: &[J], scene: i64) -> (HashSet<String>, HashSet<String>) {
    let (mut terrain, mut other) = (HashSet::new(), HashSet::new());
    for r in regions.iter().filter(|r| r["scene_id"].as_i64() == Some(scene)) {
        for s in r["edge_sources"].as_array().into_iter().flatten() {
            terrain.insert(s.as_str().unwrap_or_default().to_string());
        }
        for h in r["hazards"].as_array().into_iter().flatten() {
            other.insert(jstr(h, "collider_source"));
        }
        for p in r["pogo_targets"].as_array().into_iter().flatten() {
            other.insert(jstr(p, "source"));
        }
    }
    (terrain, other)
}

/// One pass over every scene:
/// * `HeroController.CheckForTerrainThunk` gives no tink off a collider whose GameObject carries an active
///   `NonThunker` (the King's Pass doors, arena gates, the False Knight's terrain block, chests). A
///   `TinkEffect` on a collider the port cooks as terrain (arena gates, toll gates, the bone gates, the lift's
///   `Inactive Block`) answers the nail with `sword_hit_reject`: its terrain is present exactly while the
///   object is (an open gate's edges are lifted), so the guest plays it when the swing's cast strikes an edge
///   inside the box. Both are world boxes per scene from the collider shapes. A collider the shape reader does
///   not know (an EdgeCollider2D) or a trigger is left out: a trigger is never terrain.
/// * The scenes with any `TinkEffect` the port carries (`Scan::tinks`).
/// * The sounds of the gates `Switch Control` opens (`switch_openings`).
fn scan(source: &Source, scenes: &[J], report: &J, gate_switches: &HashSet<i64>) -> Result<Scan> {
    use crate::common::{collider_polygons, component_records, go_of, q16, str_of};
    use hk_unity::scene::Scene;
    let regions = report["regions"].as_array().ok_or("no regions")?;
    let chests: HashSet<String> = regions
        .iter()
        .flat_map(|r| r["pickups"]["chests"].as_array().cloned().unwrap_or_default())
        .map(|c| jstr(&c, "source"))
        .collect();
    let hornet = report["hornet_bank_adopted"].as_bool().unwrap_or(false);
    let mut out = Scan::default();
    for s in scenes {
        let id = s["scene_id"].as_i64().ok_or("scene id")?;
        let sc = Scene::new(source, &jstr(s, "file")).map_err(|e| e.to_string())?;
        let (terrain, other) = cooked_colliders(regions, id);
        let on = |kind: &str, field: &str| -> Vec<i64> {
            let mut gids: Vec<i64> = sc
                .objects
                .iter()
                .filter(|o| o.typename == kind && o.tree.get(field).is_some_and(Value::truthy))
                .filter_map(|o| go_of(&o.tree))
                .collect();
            gids.sort();
            gids.dedup();
            gids
        };
        let managers: Vec<i64> = sc
            .objects
            .iter()
            .filter(|o| o.typename == "SceneManager")
            .map(|o| o.tree.get("environmentType").and_then(Value::int).ok_or("SceneManager without environmentType"))
            .collect::<std::result::Result<_, _>>()?;
        if managers.len() != 1 {
            return err(format!("{}: expected one SceneManager", jstr(s, "scene_name")));
        }
        out.environments.push((id, managers[0]));
        for o in &sc.objects {
            let surface = match o.typename.as_str() {
                "EnviroRegion" => o.tree.get("environmentType").and_then(Value::int),
                "PlayMakerFSM" => o
                    .tree
                    .get("fsm")
                    .filter(|f| f.get("name").and_then(Value::str).is_some_and(|n| n.contains("nviro")))
                    .and_then(|f| f.get("variables")?.get("intVariables")?.list())
                    .and_then(|v| v.iter().find(|v| v.get("name").and_then(Value::str).as_deref() == Some("Enviro Type")))
                    .and_then(|v| v.get("value")?.int()),
                _ => None,
            };
            let (Some(surface), Some(gid)) = (surface, go_of(&o.tree)) else { continue };
            // `checkEnvironment` has no clip for 7 (Crossroads_50's shore), and leaves the one playing.
            if surface == managers[0] || surface == 7 || !sc.active(gid) {
                continue;
            }
            for (_, kind, tree) in component_records(&sc, gid) {
                let Ok(polygons) = collider_polygons(&sc, gid, kind, tree) else { continue };
                let mut b = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
                for (x, y) in polygons.iter().flatten() {
                    b = [b[0].min(*x), b[1].min(*y), b[2].max(*x), b[3].max(*y)];
                }
                if b[0] > b[2] {
                    continue;
                }
                let unit = |v: f64| v.round().clamp(0.0, 255.0) as u8;
                let scene = id as u8 | if managers[0] == 0 { 0x80 } else { 0 };
                out.surfaces.push([scene, unit(b[0]), unit(b[1]), unit(b[2]), unit(b[3])]);
                out.steps.insert((id, surface));
            }
        }
        for o in sc.objects.iter().filter(|o| o.typename == "DustyPlatform") {
            if go_of(&o.tree).is_some_and(|gid| sc.active(gid)) {
                let prefab = o.tree.get("dustPrefab").and_then(|p| p.get("m_PathID")).and_then(Value::int).unwrap_or(0);
                out.platforms.insert((id, prefab));
            }
        }
        let non_thunkers = on("NonThunker", "active");
        // A TinkEffect component, or the `tink_effect` FSM two gates carry instead (Fungus1_22's `Metal Gate`
        // path 2049, Crossroads_ShamanTemple's `Bone Gate` 2144): its `Blocked Hit` plays the same
        // `sword_hit_reject` (resources.assets 1278) at pitch 0.85 to 1.15 through the audio actor, and
        // spawns the same block effect.
        let mut tinkers = on("TinkEffect", "m_Enabled");
        tinkers.extend(
            sc.objects
                .iter()
                .filter(|o| o.typename == "PlayMakerFSM")
                .filter(|o| o.tree.get("fsm").and_then(|f| f.get("name")).and_then(Value::str).as_deref() == Some("tink_effect"))
                .filter_map(|o| go_of(&o.tree)),
        );
        tinkers.sort();
        tinkers.dedup();
        let name = |gid: i64| sc.go(gid).and_then(|g| str_of(g, "m_Name").ok()).unwrap_or_default();
        let mut boxes: Vec<([i64; 4], u8)> = Vec::new();
        let mut gids: Vec<i64> = non_thunkers.iter().chain(&tinkers).copied().collect();
        gids.sort();
        gids.dedup();
        for gid in gids {
            let tink = tinkers.contains(&gid);
            let records = component_records(&sc, gid);
            // A TinkEffect the nail can reach in the port: its collider is cooked (terrain, hazard or nail
            // bounce), it is a cooked chest's `Opened`, or it is Hornet's `Needle Tink` in the fight the port runs.
            if tink
                && (records.iter().any(|r| {
                    let sid = sc.sid(r.0);
                    terrain.contains(&sid) || other.contains(&sid)
                }) || (name(gid) == "Opened"
                    && sc.ancestor_gos(gid).first().is_some_and(|p| chests.contains(&sc.sid(*p))))
                    || (hornet
                        && name(gid) == "Needle Tink"
                        && sc.ancestor_gos(gid).iter().any(|a| name(*a) == "Hornet Boss 1")))
            {
                out.tinks.insert(id);
            }
            for (cid, kind, tree) in records {
                if !matches!(kind, "BoxCollider2D" | "PolygonCollider2D")
                    || tree.get("m_IsTrigger").is_some_and(Value::truthy)
                {
                    continue;
                }
                let bits = if non_thunkers.contains(&gid) { BOX_NON_THUNKER } else { 0 }
                    | if tink && terrain.contains(&sc.sid(cid)) { BOX_TINK } else { 0 };
                if bits == 0 {
                    continue;
                }
                let Ok(polygons) = collider_polygons(&sc, gid, kind, tree) else {
                    continue;
                };
                let mut b = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
                for (x, y) in polygons.iter().flatten() {
                    b = [b[0].min(*x), b[1].min(*y), b[2].max(*x), b[3].max(*y)];
                }
                let b = [q16(b[0])?, q16(b[1])?, q16(b[2])?, q16(b[3])?];
                match boxes.iter_mut().find(|(x, _)| *x == b) {
                    Some(slot) => slot.1 |= bits,
                    None => boxes.push((b, bits)),
                }
            }
        }
        boxes.sort();
        out.terrain.extend(boxes.into_iter().map(|(b, bits)| (id, b, bits)));
        if gate_switches.contains(&id) {
            out.openings.extend(switch_openings(&sc, id)?);
        }
    }
    out.terrain.sort();
    out.openings.sort();
    out.surfaces.sort();
    Ok(out)
}

/// One FSM action's FsmObject parameter (`fsmObjectParams`), which `action_fields` does not decode.
fn object_param(state: &Value, action: usize, parameter: &str) -> Option<Value> {
    let d = state.get("actionData")?;
    let list = |k: &str| d.get(k).and_then(Value::list).unwrap_or(&[]);
    let starts = list("actionStartIndex");
    let start = starts.get(action)?.int()? as usize;
    let end = starts.get(action + 1).and_then(Value::int).map_or(list("paramName").len(), |e| e as usize);
    (start..end).find_map(|i| {
        (list("paramName").get(i)?.str()? == parameter && list("paramDataType").get(i)?.int()? == 24)
            .then(|| list("fsmObjectParams").get(list("paramDataPos").get(i)?.int()? as usize).cloned())?
    })
}

/// The sounds a gate a `Switch Control` opens plays on its way open, timed from the strike: the switch's
/// `Hit` waits, then sends `ACTIVATE` to its `Target`; from the target FSM's `ACTIVATE` transition the walk
/// follows `FINISHED`, each state's `AudioPlayerOneShotSingle` clips sounding as it is entered and the clock
/// moving on by the state's `Wait`, or by the length of the clip a state waits out with
/// `Tk2dWatchAnimationEvents` or `Tk2dPlayAnimationWithEvents` (frames over fps, played once). Every clip
/// must be a catalogue row, played at the target through the audio actor (the rolloff the guest uses).
/// Crossroads_06's `Raising Pillar` shakes (`switch_gate_gate`) and lands (`platform_dirt_fall_1`);
/// Fungus1_22's `Metal Gate` plays `gate_open`.
fn switch_openings(sc: &hk_unity::scene::Scene, scene: i64) -> Result<Vec<(i64, &'static str, i64, [i64; 2])>> {
    use crate::common::{actions, component_records, field, fsm, go_of, path_id, q16, scalar, variables};
    let wait_of = |state: &Value| -> Result<f64> {
        Ok(actions(state, "Wait")?
            .first()
            .map(|w| field(w, "time").map(|t| scalar(t).float().unwrap_or(0.0)))
            .transpose()?
            .unwrap_or(0.0))
    };
    let state_named = |f: &Value, n: &str| -> Result<Value> {
        crate::common::get(f, "states")?
            .list()
            .unwrap_or(&[])
            .iter()
            .find(|s| s.get("name").and_then(Value::str).as_deref() == Some(n))
            .cloned()
            .ok_or_else(|| format!("no state {n}"))
    };
    let next = |state: &Value, event: &str| -> Option<String> {
        state.get("transitions")?.list()?.iter().find_map(|t| {
            (t.get("fsmEvent")?.get("name")?.str()? == event).then(|| t.get("toState")?.str())?
        })
    };
    let mut out = Vec::new();
    let switches: Vec<i64> = sc
        .objects
        .iter()
        .filter(|o| o.typename == "PlayMakerFSM")
        .filter(|o| o.tree.get("fsm").and_then(|f| f.get("name")).and_then(Value::str).as_deref() == Some("Switch Control"))
        .filter_map(|o| go_of(&o.tree))
        .collect();
    for gid in switches {
        let records = component_records(sc, gid);
        let control = fsm(&records, "Switch Control")?;
        let hit = wait_of(&state_named(control, "Hit")?)?;
        if hit <= 0.0 {
            continue;
        }
        let Some((_, target)) = variables(control).into_iter().find(|(n, _)| n == "Target") else {
            return err("Switch Control without a Target");
        };
        let target = path_id(&target).filter(|&t| t != 0).ok_or("Switch Control with a null Target")?;
        let target_records = component_records(sc, target);
        let fsms: Vec<&Value> = target_records
            .iter()
            .filter(|r| r.1 == "PlayMakerFSM")
            .filter_map(|r| r.2.get("fsm"))
            .collect();
        let Some((gate, first)) = fsms.iter().find_map(|f| {
            let states = f.get("states")?.list()?;
            states.iter().find_map(|s| next(s, "ACTIVATE").filter(|_| s.get("name").and_then(Value::str).as_deref() == Some("Idle"))).map(|n| (*f, n))
        }) else {
            return err("a Switch Control target with no Idle ACTIVATE");
        };
        let animator = target_records.iter().find(|r| r.1 == "tk2dSpriteAnimator").map(|r| r.2);
        let clip_seconds = |name: &str| -> Result<f64> {
            let library = get_ref(sc, animator.ok_or("an animation wait with no tk2dSpriteAnimator")?, "library")?;
            let clip = library
                .get("clips")
                .and_then(Value::list)
                .unwrap_or(&[])
                .iter()
                .find(|c| c.get("name").and_then(Value::str).as_deref() == Some(name))
                .cloned()
                .ok_or_else(|| format!("no clip {name}"))?;
            let frames = clip.get("frames").and_then(Value::list).map_or(0, |f| f.len());
            let fps = clip.get("fps").and_then(Value::float).unwrap_or(0.0);
            if fps <= 0.0 || clip.get("wrapMode").and_then(Value::int) != Some(2) {
                return err(format!("{name} is not a clip played once"));
            }
            Ok(frames as f64 / fps)
        };
        let at = sc.point(target, 0.0, 0.0, 0.0).map_err(|e| e.to_string())?;
        let at = [q16(at[0])?, q16(at[1])?];
        let (mut clock, mut name, mut seen) = (hit, first, 0);
        loop {
            seen += 1;
            if seen > 16 {
                return err("a gate opening that does not settle");
            }
            let state = state_named(gate, &name)?;
            for (kind, index) in hk_unity::playmaker::enabled(&state) {
                if kind != "AudioPlayerOneShotSingle" {
                    continue;
                }
                let clip = object_param(&state, index, "audioClip").ok_or("an opening sound with no clip")?;
                let obj = sc.source.deref(&sc.base, clip.get("value").ok_or("clip value")?).map_err(|e| e.to_string())?;
                let t = sc.source.read(&obj).map_err(|e| e.to_string())?;
                let clip_name = t.get("m_Name").and_then(Value::str).unwrap_or_default();
                let file = obj.file.name.rsplit(['/', '\\']).next().unwrap_or_default().to_string();
                let Some(row) = EVENTS
                    .iter()
                    .find(|e| e.file == file && e.path_id == obj.path_id() && e.clip == clip_name)
                else {
                    return err(format!("gate opening clip {file}:{} {clip_name} has no catalogue row", obj.path_id()));
                };
                out.push((scene, row.name, py_round(clock * 60.0), at));
            }
            let Some(after) = next(&state, "FINISHED") else { break };
            let enabled: Vec<String> = hk_unity::playmaker::enabled(&state).into_iter().map(|(k, _)| k).collect();
            clock += if enabled.iter().any(|k| k == "Wait") {
                wait_of(&state)?
            } else if enabled.iter().any(|k| k == "Tk2dWatchAnimationEvents" || k == "Tk2dPlayAnimationWithEvents") {
                let play = actions(&state, "Tk2dPlayAnimationWithEvents")?
                    .into_iter()
                    .chain(actions(&state, "Tk2dPlayAnimation")?)
                    .next()
                    .ok_or("an animation wait with no clip")?;
                clip_seconds(&scalar(field(&play, "clipName")?).str().unwrap_or_default())?
            } else {
                0.0
            };
            name = after;
        }
    }
    Ok(out)
}

/// The object a scene component's PPtr field names, read.
fn get_ref(sc: &hk_unity::scene::Scene, tree: &Value, key: &str) -> Result<Value> {
    let obj = sc.source.deref(&sc.base, tree.get(key).ok_or_else(|| format!("no {key}"))?).map_err(|e| e.to_string())?;
    sc.source.read(&obj).map_err(|e| e.to_string())
}

fn float_or_null(v: Option<f64>) -> Json {
    v.map_or(Json::Null, Json::Float)
}
fn trim_json(t: Option<Trim>) -> Json {
    match t {
        None => Json::Null,
        Some(Trim::Db(v)) => Json::List(vec![Json::Str("db".into()), Json::Int(v)]),
        Some(Trim::Seconds(v)) => Json::List(vec![Json::Str("seconds".into()), Json::Float(v)]),
    }
}
fn check_fields(c: &Check) -> Vec<(String, Json)> {
    vec![
        ("pass".into(), Json::Bool(c.pass)),
        ("ship6_fwsnrseg".into(), Json::Float(c.ship6_fwsnrseg)),
        ("fwsnrseg".into(), Json::Float(c.fwsnrseg)),
        (
            "ship6_level_off_db".into(),
            Json::Float(c.ship6_level_off_db),
        ),
        ("level_off_db".into(), Json::Float(c.level_off_db)),
    ]
}

/// Hornet's two boss trees (host/hk-fsm `cook3::cook_hornet3`): the cooked label, its tree number in the guest (0 the
/// fight, 1 the corpse) and the file whose PPtrs its string table spells (`obj:F:P`, F 0 that file, else its F-th external).
const HORNET_TREES: [(&str, u8, &str); 2] = [("hornet3", 0, "level133"), ("hornet_corpse3", 1, "sharedassets105.assets")];
/// Unity's class id of an AudioClip.
const AUDIO_CLIP: i32 = 83;

/// The tree cooker's string table (`data/<label>_names.txt`): `string<TAB>id<TAB>text` rows, and `state<TAB>fsm<TAB>id<TAB>name`.
fn tree_names(text: &str, kind: &str) -> Vec<Vec<String>> {
    text.lines()
        .filter_map(|l| l.strip_prefix(kind).and_then(|r| r.strip_prefix('\t')))
        .map(|r| r.split('\t').map(str::to_owned).collect())
        .collect()
}

/// data/hornet_sfx.rs: every AudioClip Hornet's trees name, as (tree, clip string id, event) sorted for a binary search, and
/// the `Control` FSM's `Run` state, whose own AudioSource loop (`AudioPlayInState`) the guest keys while she is in it. Derived
/// from the trees' string tables and the source, so a clip with no catalogue row is a cook error, never a silent drop.
fn hornet_table(root: &Path, source: &Source) -> Result<String> {
    let mut rows = Vec::new();
    let mut run_state = None;
    for (label, tree, owner) in HORNET_TREES {
        let path = root.join(format!("data/{label}_names.txt"));
        let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        if tree == 0 {
            run_state = tree_names(&text, "state")
                .iter()
                .find(|r| r.len() == 3 && r[0] == "0" && r[2] == "Run")
                .and_then(|r| r[1].parse::<u8>().ok());
        }
        let file = source.file(owner).map_err(|e| e.to_string())?;
        for row in tree_names(&text, "string") {
            let Some((f, p)) = row.get(1).and_then(|t| t.strip_prefix("obj:")).and_then(|t| t.split_once(':')) else {
                continue;
            };
            let (f, p): (usize, i64) = (f.parse().map_err(|_| "obj file")?, p.parse().map_err(|_| "obj path id")?);
            if p == 0 {
                continue;
            }
            let target = if f == 0 {
                file.clone()
            } else {
                let ext = file.externals.get(f - 1).ok_or_else(|| format!("{label}: no external {f}"))?;
                source.file(&ext.path).map_err(|e| e.to_string())?
            };
            let obj = source.object(&target, p).map_err(|e| e.to_string())?;
            if obj.class_id() != AUDIO_CLIP {
                continue;
            }
            let name = target.name.rsplit(['/', '\\']).next().unwrap_or(&target.name);
            let event = EVENTS
                .iter()
                .position(|e| e.file == name && e.path_id == p)
                .ok_or_else(|| format!("{label}: the clip {name}:{p} (string {}) has no catalogue row", row[0]))?;
            let id: u8 = row[0].parse().map_err(|_| format!("{label}: string id {} is not a byte", row[0]))?;
            rows.push((tree, id, u8::try_from(event).map_err(|_| "event id")?));
        }
    }
    rows.sort();
    let run_state = run_state.ok_or("hornet3: no Control state named Run")?;
    Ok(format!(
        "// Generated by hk-cook scene-sfx: Hornet's clips by (tree, string id), and her Control FSM's Run state.\n\
         pub static HORNET_SFX:[(u8,u8,u8);{}]=[{}];\npub const HORNET_RUN_STATE:u8={run_state};\n",
        rows.len(),
        rows.iter().map(|(t, c, e)| format!("({t},{c},{e}),")).collect::<String>()
    ))
}

/// The cook: writes data/scene-sfx/, data/scene_sfx.rs and .hkpsx/scene-sfx.json
/// under `root`, and returns the summary it prints.
pub fn cook(root: &Path, source: &Source) -> Result<String> {
    let ambience = read_json(&root.join(".hkpsx/ambience.json"))?;
    let gates = read_json(&root.join(".hkpsx/battle-gates.json"))?["gates"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let report = read_json(&root.join("data/regions.json"))?;
    let scenes = report["scenes"].as_array().cloned().ok_or("no scenes")?;
    let scanned = scan(source, &scenes, &report, &gate_switch_scenes(&report)?)?;
    let needs = scene_needs(root, &report, &gates, &scenes, &scanned)?;
    let mut clips = Clips::new(root, source)?;
    let mut banks = assemble(&needs, &ambience, &mut clips)?;
    let tails = resident_tails(root, &ambience)?;
    for bank in banks.values_mut() {
        recover_cries(bank, &mut tails.clone(), &mut clips)?;
    }
    // Only a real bench and an omitted voice justify a new row. Keep Runner
    // swaps out of the first three scenes, including the Gruz Mother fight.
    for scene in &scenes {
        let Some(id) = scene["scene_id"].as_i64() else { continue; };
        let Some(bank) = banks.get_mut(&id) else { continue; };
        let scene_name = jstr(scene, "scene_name");
        match scene_name.as_str() {
            "Fungus1_31" => {
                for name in ["toll_machine_activate", "switch_gate_gate"] {
                    if !bank.entries.iter().any(|row| row.event == name && row.rate == 5512) {
                        return err(format!("Greenpath toll missing {name} at 5512 Hz"));
                    }
                }
            }
            "Crossroads_10" => {
                let path = root.join(".hkpsx/pickups.json");
                if path.is_file() {
                    recover_barrel(bank, &read_json(&path)?["Crossroads_10"]["pickups"], &mut clips)?;
                }
            }
            "Crossroads_16" => shell_room(bank, &tails)?,
            "Crossroads_38" => home_voices(bank, &mut clips)?,
            "Town" | "Crossroads_04" | "Crossroads_ShamanTemple" => recover_bench(bank, &tails, &mut clips)?,
            "Fungus1_16_alt" if bank.refused.iter().any(|r| r.0 == "ui_map_update") => {
                use crate::runner_audio::{SPU_BASE, SPU_END};
                if bank.entries.iter().any(|e| e.spu_address + e.bytes as i64 > SPU_BASE) {
                    return err("Stag Station Runner loan already occupied");
                }
                // The Stag Station has neither family. The generated actor
                // table and the gate both check the SPU loan.
                recover_in_tails(bank, &["ui_map_update"], &mut [(SPU_BASE, SPU_END - 16)], &mut clips)?;
            }
            _ => {}
        }
        if matches!(scene_name.as_str(), "Crossroads_47" | "Fungus1_16_alt" | "Room_Town_Stag_Station") {
            // All three are disjoint from Runner, proved by spec_pool at
            // link and again on admission. Greenpath lends the first 4400
            // bytes to the bench map cue. Start after it in that station.
            use crate::runner_audio::{SPU_BASE, SPU_END};
            let names = ["toll_machine_activate", "bell_rise"];
            recover_in_tails(bank, &names, &mut [(SPU_BASE, SPU_END - 16)], &mut clips)?;
            for name in names {
                if !bank.entries.iter().any(|r| r.event == name && r.rate == 5512) {
                    return err(format!("{scene_name} cannot fit station cue {name} at 5512 Hz"));
                }
            }
        }
    }
    for (scene_name, names) in TAIL_IN {
        let id = scenes.iter().find(|s| jstr(s, "scene_name") == scene_name).and_then(|s| s["scene_id"].as_i64());
        if let Some(bank) = id.and_then(|id| banks.get_mut(&id)) {
            recover_in_tails(bank, names, &mut tails.clone(), &mut clips)?;
            // The Moss Knight duel and the locked double arena have no Runner or
            // Zombie Shield. The normal SPU tails fill before their spit, jump,
            // voice variants and arena gates. Only missing names may take the
            // Runner bank, through the same verified scene loan as King's Pass.
            // spec_pool checks the generated actor families before the game links.
            if matches!(scene_name, "Fungus1_21" | "Fungus1_32") {
                use crate::runner_audio::{SPU_BASE, SPU_END};
                recover_in_tails(bank, names, &mut [(SPU_BASE, SPU_END - 16)], &mut clips)?;
            }
        }
    }
    if let Some(id) = scenes.iter().find(|s| jstr(s, "scene_name") == "Tutorial_01").and_then(|s| s["scene_id"].as_i64()) {
        if let Some(bank) = banks.get_mut(&id) {
            recover_collapse(bank, &mut clips)?;
            recover_crawler(bank, &free_gaps(&ambience, id, true)?, &tails, &mut clips)?;
        }
    }
    let (spells, plan) = place_spells(&mut banks, &ambience, &report, &mut clips)?;
    mound_sounds(root, &scenes, &mut banks, &mut clips)?;
    leftover(&scenes, &scanned, &ambience, &plan, spells.block.len() as i64, &mut banks, &mut clips)?;
    frame_rows(&mut banks);
    let out = root.join("data/scene-sfx");
    std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    for (scene, bank) in &banks {
        std::fs::write(out.join(format!("scene_{scene}.adpcm")), &bank.chunk)
            .map_err(|e| e.to_string())?;
    }
    std::fs::write(
        root.join("data/scene_sfx.rs"),
        gulka_acid_boxes(&report)? + &rust(
            &banks,
            &break_owners(&report),
            &scanned.terrain,
            &scanned.surfaces,
            &scanned.openings,
            &spells,
        ),
    )
    .map_err(|e| e.to_string())?;
    std::fs::write(root.join("data/hornet_sfx.rs"), hornet_table(root, source)?)
        .map_err(|e| e.to_string())?;
    let mut events = Vec::new();
    for e in EVENTS {
        let bytes = clips.payload(e, e.rate)?.len();
        let (_, meta) = clips.resampled(e, e.rate)?;
        events.push(Json::Obj(vec![
            ("event".into(), Json::Str(e.name.into())),
            (
                "clip".into(),
                Json::Str(format!("{}:{}", e.file, e.path_id)),
            ),
            ("name".into(), Json::Str(e.clip.into())),
            ("rate".into(), Json::Int(e.rate)),
            (
                "where".into(),
                Json::List(e.place.iter().map(|w| Json::Str(w.to_string())).collect()),
            ),
            ("priority".into(), Json::Int(e.priority)),
            ("bytes".into(), Json::Int(bytes as i64)),
            ("seconds".into(), Json::Float(meta.seconds)),
            ("kept_seconds".into(), Json::Float(meta.kept_seconds)),
            ("trim".into(), trim_json(meta.trim)),
            (
                "dropped_energy_db".into(),
                float_or_null(meta.dropped_energy_db),
            ),
        ]));
    }
    let mut scene_rows = Vec::new();
    for (scene, b) in &banks {
        let mut fields = vec![
            (
                "entries".to_string(),
                Json::List(
                    b.entries
                        .iter()
                        .map(|e| {
                            Json::Obj(vec![
                                ("event".into(), Json::Str(e.event.into())),
                                ("spu_address".into(), Json::Int(e.spu_address)),
                                ("offset".into(), Json::Int(e.offset as i64)),
                                ("bytes".into(), Json::Int(e.bytes as i64)),
                                ("rate".into(), Json::Int(e.rate)),
                                ("fight".into(), Json::Bool(e.fight)),
                            ])
                        })
                        .collect(),
                ),
            ),
            (
                "refused".into(),
                Json::List(
                    b.refused
                        .iter()
                        .map(|(n, bytes, rate)| {
                            Json::Obj(vec![
                                ("event".into(), Json::Str(n.to_string())),
                                ("bytes".into(), Json::Int(*bytes as i64)),
                                ("rate".into(), Json::Int(*rate)),
                            ])
                        })
                        .collect(),
                ),
            ),
            ("chunk_bytes".into(), Json::Int(b.chunk.len() as i64)),
            (
                "chunk_sha256".into(),
                Json::Str(
                    Sha256::digest(&b.chunk)
                        .iter()
                        .map(|x| format!("{x:02x}"))
                        .collect(),
                ),
            ),
            ("free_before".into(), Json::Int(b.free_before)),
            ("free_after".into(), Json::Int(b.free_after)),
            ("spells".into(), Json::Int(i64::from(b.spells))),
        ];
        if let Some((rates, moved)) = &b.fitted {
            fields.push((
                "fitted".into(),
                Json::Obj(vec![
                    (
                        "rates".into(),
                        Json::Obj(
                            rates
                                .iter()
                                .map(|(n, r)| (n.clone(), Json::Int(*r)))
                                .collect(),
                        ),
                    ),
                    (
                        "moved".into(),
                        Json::List(
                            moved
                                .iter()
                                .map(|(e, rate, c)| {
                                    let mut f = vec![
                                        ("event".to_string(), Json::Str(e.name.into())),
                                        ("row_rate".into(), Json::Int(e.rate)),
                                        ("rate".into(), Json::Int(*rate)),
                                    ];
                                    f.extend(check_fields(c));
                                    Json::Obj(f)
                                })
                                .collect(),
                        ),
                    ),
                ]),
            ));
        }
        scene_rows.push((scene.to_string(), Json::Obj(fields)));
    }
    let report_out = Json::Obj(vec![
        ("voice".into(), Json::Str("ambience SCENE_SFX_VOICE".into())),
        ("events".into(), Json::List(events)),
        ("scenes".into(), Json::Obj(scene_rows)),
        (
            "spells".into(),
            Json::Obj(vec![
                ("spu_address".into(), Json::Int(spells.address)),
                ("bytes".into(), Json::Int(spells.block.len() as i64)),
                (
                    "clips".into(),
                    Json::List(
                        SPELLS
                            .iter()
                            .map(|n| EVENTS.iter().find(|e| e.name == *n).unwrap())
                            .zip(&spells.offsets)
                            .map(|(e, offset)| {
                                Json::Obj(vec![
                                    ("event".into(), Json::Str(e.name.into())),
                                    (
                                        "clip".into(),
                                        Json::Str(format!("{}:{}", e.file, e.path_id)),
                                    ),
                                    ("rate".into(), Json::Int(e.rate)),
                                    ("offset".into(), Json::Int(*offset as i64)),
                                ])
                            })
                            .collect(),
                    ),
                ),
                (
                    "free_in".into(),
                    Json::List(plan.free.iter().map(|s| Json::Int(*s)).collect()),
                ),
                (
                    "carriers".into(),
                    Json::List(plan.carriers.iter().map(|s| Json::Int(*s)).collect()),
                ),
            ]),
        ),
        (
            "limitations".into(),
            Json::List(
                LIMITATIONS
                    .iter()
                    .map(|s| Json::Str(s.to_string()))
                    .collect(),
            ),
        ),
    ]);
    std::fs::create_dir_all(root.join(".hkpsx")).map_err(|e| e.to_string())?;
    std::fs::write(
        root.join(".hkpsx/scene-sfx.json"),
        dumps(&report_out) + "\n",
    )
    .map_err(|e| e.to_string())?;
    let used: Vec<(&i64, &Bank)> = banks
        .iter()
        .filter(|(_, b)| !b.entries.is_empty() || !b.refused.is_empty())
        .collect();
    let mut text = format!(
        "Scene SFX: {} scenes ask for sounds, largest chunk {} bytes\n  spells: {} bytes at {:#x}, free in {} of {} scenes, carried by scenes {:?}",
        used.len(),
        banks.values().map(|b| b.chunk.len()).max().unwrap_or(0),
        spells.block.len(),
        spells.address,
        plan.free.len(),
        banks.len(),
        plan.carriers
    );
    for (scene, bank) in used {
        let refused: Vec<String> = bank
            .refused
            .iter()
            .map(|(n, bytes, _)| format!("{n} {bytes}B"))
            .collect();
        let admitted: Vec<String> = bank
            .entries
            .iter()
            .map(|e| {
                format!(
                    "{} {}B{}",
                    e.event,
                    e.bytes,
                    if bank.fitted.is_some() {
                        format!(" @{}", e.rate)
                    } else {
                        String::new()
                    }
                )
            })
            .collect();
        text += &format!(
            "\n  scene {scene}: {}{}; {} of {} left",
            admitted.join(", "),
            if refused.is_empty() {
                String::new()
            } else {
                format!("; refused {}", refused.join(", "))
            },
            bank.free_after,
            bank.free_before
        );
    }
    Ok(text)
}

pub fn main(root: &Path, source_dir: Option<&Path>) -> Result<()> {
    let source = match source_dir {
        Some(d) => Source::new(d).map_err(|e| e.to_string())?,
        None => Source::from_doctor(root).map_err(|e| e.to_string())?,
    };
    println!("{}", cook(root, &source)?);
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn chest_open_overlaps_both_sources_and_keeps_the_lid_tail() {
        let mut lid = [4000, 14000, -1234];
        mix_chest_open(&mut lid, &[2000, -5000]).unwrap();
        assert_eq!(lid, [6000, 9000, -1234]);
        let mut loud = [i16::MIN, i16::MAX, 16384];
        mix_chest_open(&mut loud, &[i16::MIN, i16::MAX]).unwrap();
        assert_eq!(loud, [-32767, 32766, 8191]);
        assert!(mix_chest_open(&mut [0], &[1, 2]).is_err());
    }

    #[test]
    fn only_the_locked_city_crest_can_lend_barrel_audio() {
        let mut clips = fake(&[("wagon_death", 0.014)], &[("wagon_death", 5512)]);
        let mut bank = Bank {
            chunk: vec![1; 256],
            entries: vec![
                Entry { event: "shiny_item_pickup", spu_address: 8192, offset: 0, bytes: 128, rate: 8000, fight: false },
                Entry { event: "false_knight_attack_1", spu_address: 8192, offset: 128, bytes: 128, rate: 8000, fight: true },
            ],
            refused: vec![], free_before: 256, free_after: 0, fitted: None, spells: 0,
        };
        let crest = serde_json::json!([{"name":"City Crest","after_false_knight":true}]);
        recover_barrel(&mut bank, &crest, &mut clips).unwrap();
        assert_eq!(bank.entries.len(), 2, "another fight clip owns the address");
        bank.entries[1].spu_address += 128;
        for invalid in [
            serde_json::json!([]),
            serde_json::json!([{"name":"City Crest","after_false_knight":false}]),
            serde_json::json!([crest[0], crest[0]]),
        ] {
            recover_barrel(&mut bank, &invalid, &mut clips).unwrap();
            assert_eq!(bank.entries.len(), 2);
        }
        recover_barrel(&mut bank, &crest, &mut clips).unwrap();
        recover_barrel(&mut bank, &crest, &mut clips).unwrap();
        assert_eq!(bank.entries.len(), 3);
        let sound = &bank.entries[2];
        assert!(sound.fight);
        assert_eq!((sound.event, sound.offset, sound.spu_address), ("wagon_death", 256, 8192));
        assert_eq!(bank.chunk[..256], [1; 256]);
    }

    #[test]
    fn bench_update_moves_only_contiguous_whole_clips_and_keeps_the_fight_last() {
        let name = "ui_map_update";
        let mut audio = fake(&[(name, 0.014)], &[(name, 5512)]);
        let row = |n: usize, event, fight| Entry {
            event, spu_address: 0x40000 + 32 * n as i64, offset: n * 32,
            bytes: 32, rate: 8000, fight,
        };
        let mut bank = Bank {
            chunk: (0..96).collect(),
            entries: vec![row(0, "first", false), row(1, "second", false), row(2, "fight", true)],
            refused: vec![(name, 64, 5512)],
            free_before: 96, free_after: 0, fitted: None, spells: 0,
        };
        // A lower-quality clip would fit a single hole. It must not be used.
        recover_bench(&mut bank, &[(128,160)], &mut audio).unwrap();
        assert_eq!(bank.entries.len(), 3);
        assert_eq!(bank.entries[0].spu_address, 0x40000);
        assert!(recover_bench(&mut bank, &[(128,160),(144,176)], &mut audio).is_err());
        let gaps = [(128,160),(208,240)];
        bank.entries[1].spu_address += 16;
        recover_bench(&mut bank, &gaps, &mut audio).unwrap();
        assert_eq!(bank.entries.len(), 3);
        bank.entries[1].spu_address -= 16;
        recover_bench(&mut bank, &gaps, &mut audio).unwrap();
        recover_bench(&mut bank, &gaps, &mut audio).unwrap();
        assert!(bank.refused.is_empty());
        assert_eq!(bank.entries.len(),4);
        assert_eq!(bank.entries[0].spu_address,128);
        assert_eq!(bank.entries[1].spu_address,208);
        let cue = &bank.entries[2];
        assert_eq!((cue.event,cue.rate,cue.offset,cue.spu_address),(name,5512,64,0x40000));
        let last = &bank.entries[3];
        assert!(last.fight);
        assert_eq!((last.offset,last.spu_address),(128,0x40040));
        assert_eq!(&bank.chunk[..64], &(0..64).collect::<Vec<u8>>());
        assert_eq!(&bank.chunk[128..], &(64..96).collect::<Vec<u8>>());
    }
    #[test]
    fn opening_loop_uses_only_unoccupied_tails_without_moving_collapse() {
        use crate::runner_audio::{SPU_BASE, SPU_END};
        let mut audio = Fixed(HashMap::from([("crawler", 11920)]));
        let mut bank = Bank {
            entries: vec![],
            chunk: vec![],
            refused: vec![("crawler", 11920, 5512)],
            free_before: 58080,
            free_after: 256,
            fitted: None,
            spells: 0,
        };
        // The reserved Intro and exit sounds are simultaneous residents.
        let mut cursor = 246448;
        for (event, bytes) in [
            ("item", 8704),
            ("thorn", 2432),
            ("impact", 1360),
            ("other", 61264),
            ("break_wall_after_tutorial_area", 11440),
        ] {
            let spu_address = if bytes == 11440 { SPU_BASE } else { cursor };
            bank.entries.push(Entry {
                event,
                spu_address,
                offset: bank.chunk.len(),
                bytes,
                rate: 3000,
                fight: false,
            });
            cursor += bytes as i64;
            bank.chunk.resize(bank.chunk.len() + bytes, 1);
        }
        let before = bank.chunk.clone();
        let original: Vec<_> = bank.entries.iter().map(|e| e.spu_address).collect();
        let gaps = [(246448, 320464)];
        recover_crawler(&mut bank, &gaps, &[], &mut audio).unwrap();
        assert_eq!(
            bank.entries
                .iter()
                .map(|e| e.spu_address)
                .collect::<Vec<_>>(),
            original
        );
        assert_eq!(bank.chunk, before);
        assert!(recover_crawler(&mut bank, &gaps, &[(SPU_BASE, SPU_BASE + 32)], &mut audio).is_err());
        let tails = [(80496, 81920), (95808, 98304)];
        recover_crawler(&mut bank, &gaps, &tails, &mut audio).unwrap();
        assert_eq!(&bank.chunk[..before.len()], &before);
        assert_eq!(bank.chunk.len(), before.len() + 11920);
        assert!(bank.refused.is_empty());
        assert_eq!(bank.entries[4].spu_address, SPU_BASE);
        assert_eq!(bank.entries[5].rate, 5512);
        let mut spans: Vec<_> = bank
            .entries
            .iter()
            .map(|e| (e.spu_address, e.spu_address + e.bytes as i64))
            .collect();
        spans.sort();
        assert!(spans.windows(2).all(|w| w[0].1 <= w[1].0));
        let valid = [tails[0], tails[1], gaps[0], (SPU_BASE, SPU_END - 16)];
        assert!(spans
            .iter()
            .all(|&(a, b)| valid.iter().any(|&(l, h)| a >= l && b <= h)));
    }
    use super::*;

    #[test]
    fn both_get_item_cards_keep_the_information_sound_alongside_the_maps() {
        let sound = EVENTS.iter().find(|e| e.name == "spell_information_screen").unwrap();
        assert_eq!((sound.file, sound.path_id), ("resources.assets", 1221));
        assert_eq!(sound.place.first(), Some(&"scene"));
        for room in ["Crossroads_33", "Fungus1_06", "Fungus1_08", "Fungus1_04"] {
            assert!(sound.place.contains(&room), "missing information sound in {room}");
        }
    }

    fn ambience(ceiling: i64) -> J {
        // Stem 0 at 100..200, stem 1 at 300..400; the ring (ceiling) at 500.
        serde_json::json!({"spu_start": 0, "spu_ceiling": ceiling,
            "clips": [{"spu_address": 100, "spu_bytes": 100}, {"spu_address": 300, "spu_bytes": 100}],
            "cues": [{"scene": 0, "mask": 1, "prefetch": 2}, {"scene": 1, "mask": 0, "prefetch": 0}]})
    }
    fn rated(name: &'static str, rate: i64, priority: i64) -> Event {
        ev(name, "f", 1, name, rate, &["scene", "x"], priority, None)
    }
    fn check(pass: bool) -> Check {
        Check {
            pass,
            ship6_fwsnrseg: 0.0,
            fwsnrseg: 0.0,
            ship6_level_off_db: 0.0,
            level_off_db: 0.0,
        }
    }

    #[test]
    fn no_cry_bypasses_the_quality_floor() {
        let attack = "false_knight_attack_1";
        let hit = "false_knight_head_hit_1";
        let mut audio = fake(
            &[(attack, 1.08), (hit, 0.44)],
            &[(attack, 4500), (hit, 5512)],
        );
        let mut bank = Bank {
            chunk: vec![0; 16],
            entries: vec![Entry {
                event: "scene",
                spu_address: 120000,
                offset: 0,
                bytes: 16,
                rate: 4000,
                fight: false,
            }],
            refused: vec![(attack, 3424, 5512), (hit, 1408, 5512)],
            free_before: 16,
            free_after: 0,
            fitted: None,
            spells: 0,
        };
        let mut gaps = vec![(80496, 81920), (95808, 98304)];
        recover_cries(&mut bank, &mut gaps, &mut audio).unwrap();
        assert_eq!(bank.entries.len(), 2);
        assert_eq!(bank.entries[1].event, hit);
        assert_eq!(bank.refused, [(attack, 3424, 5512)]);
        assert_eq!(gaps[1], (95808, 98304));
    }
    #[test]
    fn local_shell_keeps_the_fight_suffix_and_rejects_an_overlap() {
        const SHELL: &str = "hero_blocker_charm_block";
        let mut audio = Fixed(HashMap::from([(SHELL, 3648), ("blocker_close", 1568), ("blocker_open", 2032)]));
        let mut bank = Bank {
            chunk: vec![11; 32],
            entries: vec![
                Entry { event: "first", spu_address: 512, offset: 0, bytes: 16, rate: 8000, fight: false },
                Entry { event: "last", spu_address: 576, offset: 16, bytes: 16, rate: 4000, fight: true },
            ],
            refused: vec![], free_before: 0, free_after: 0, fitted: None, spells: 0,
        };
        local_shell(&mut bank, &mut audio).unwrap();
        assert_eq!(bank.entries[1].spu_address, 375600);
        assert_eq!(bank.entries[1].rate, 8000);
        assert_eq!(bank.entries[2].offset, 3664);
        assert_eq!(&bank.chunk[3664..], &[11; 16]);
        assert!(local_shell(&mut bank, &mut audio).is_err());
        shell_transitions(&mut bank, &mut audio).unwrap();
        assert_eq!(bank.entries[2].spu_address, 375600 + 3648);
        assert_eq!(bank.entries[3].spu_address, 375600 + 3648 + 1568);
        assert_eq!(bank.entries[4].offset, 16 + 7248);
        assert_eq!(&bank.chunk[16 + 7248..], &[11; 16]);
        assert!(shell_transitions(&mut bank, &mut audio).is_err());
    }
    #[test]
    fn shell_sound_keeps_every_sample_and_rejects_an_overlapping_tail() {
        let bank = || {
            let mut b = Bank {
                chunk: vec![], entries: vec![], refused: vec![], free_before: 8192,
                free_after: 0, fitted: None, spells: 0,
            };
            for (event, bytes) in [("stalactite_death", 1360), ("grass_cut_2", 2288),
                                   ("grass_cut_3", 2496), ("nail_reject", 1680)] {
                let offset = b.chunk.len();
                b.entries.push(Entry {
                    event, bytes, offset, spu_address: 217568 + offset as i64, rate: 8000, fight: false,
                });
                b.chunk.extend(vec![b.entries.len() as u8; bytes]);
            }
            b
        };
        let tails = [(80496, 81920), (95808, 98304)];
        let mut b = bank();
        shell_room(&mut b, &tails).unwrap();
        assert_eq!(b.free_after, 3856);
        assert_eq!(b.chunk, bank().chunk);
        for (i, e) in b.entries.iter().enumerate() {
            assert_eq!(e.spu_address, [80496, 217568, 95808, 219856][i]);
            assert!(b.chunk[e.offset..e.offset + e.bytes].iter().all(|&v| v == i as u8 + 1));
        }
        assert!(shell_room(&mut bank(), &[tails[0], (95824, 98304)]).is_err());
        let mut fight = bank();
        fight.entries[2].fight = true;
        assert!(shell_room(&mut fight, &tails).is_err());
    }
    #[test]
    fn collapse_uses_only_the_verified_runner_window_at_the_declared_rate() {
        use crate::runner_audio::{SPU_BASE, SPU_END};
        let event = "break_wall_after_tutorial_area";
        let mut audio = fake(&[(event, 6.67)], &[]);
        let e = EVENTS.iter().find(|e| e.name == event).unwrap();
        let size = audio.size(e, e.rate).unwrap();
        let mut bank = Bank {
            chunk: vec![11; 32],
            entries: vec![Entry {
                event: "first", spu_address: 512, offset: 0, bytes: 32, rate: 8000, fight: false,
            }],
            refused: vec![(event, (SPU_END - SPU_BASE) as usize, e.rate)],
            free_before: 32, free_after: 0, fitted: None, spells: 0,
        };
        assert!(recover_collapse(&mut bank, &mut audio).is_err());
        bank.refused[0].1 = size;
        bank.entries[0].spu_address = SPU_BASE - 16;
        assert!(recover_collapse(&mut bank, &mut audio).is_err());
        bank.entries[0].spu_address = 512;
        recover_collapse(&mut bank, &mut audio).unwrap();
        assert!(bank.refused.is_empty());
        assert_eq!(bank.entries.len(), 2);
        let row = &bank.entries[1];
        assert_eq!((row.spu_address, row.rate, row.bytes, row.offset), (SPU_BASE, e.rate, size, 32));
        assert_eq!(&bank.chunk[..32], &[11; 32]);
        assert_eq!(bank.chunk.len(), 32 + size);
    }

    #[test]
    fn resident_tails_preserve_held_rows_and_the_fight_suffix() {
        let attack = "false_knight_attack_1";
        let hit = "false_knight_head_hit_1";
        let mut audio = fake(&[(attack, 0.013), (hit, 0.004)], &[]);
        let mut bank = Bank {
            chunk: vec![11; 48],
            entries: vec![
                Entry {
                    event: "first",
                    spu_address: 512,
                    offset: 0,
                    bytes: 32,
                    rate: 8000,
                    fight: false,
                },
                Entry {
                    event: "last",
                    spu_address: 544,
                    offset: 32,
                    bytes: 16,
                    rate: 4000,
                    fight: true,
                },
            ],
            refused: vec![(attack, 64, 5512), (hit, 32, 5512)],
            free_before: 48,
            free_after: 0,
            fitted: None,
            spells: 0,
        };
        recover_cries(&mut bank, &mut vec![(48, 64)], &mut audio).unwrap();
        assert_eq!(bank.refused.len(), 2);
        let mut gaps = vec![(48, 80), (160, 224)];
        recover_cries(&mut bank, &mut gaps, &mut audio).unwrap();
        assert_eq!(gaps, vec![(80, 80), (224, 224)]);
        assert_eq!(
            bank.entries
                .iter()
                .map(|r| (r.event, r.spu_address, r.offset, r.fight))
                .collect::<Vec<_>>(),
            [
                ("first", 512, 0, false),
                (attack, 160, 32, false),
                (hit, 48, 96, false),
                ("last", 544, 128, true)
            ]
        );
        assert!(bank.refused.is_empty());
        assert_eq!(bank.chunk[128..], [11; 16]);
        assert_eq!(bank.chunk[..32], [11; 32]);
        bank.refused.push(("false_knight_attack_2", 80, 5512));
        recover_cries(&mut bank, &mut vec![(0, 256)], &mut audio).unwrap();
        assert_eq!(bank.entries.len(), 4);
        assert_eq!(bank.refused.len(), 1);
    }

    /// Fixed payload sizes and no measure: refusals stand.
    struct Fixed(HashMap<&'static str, usize>);
    impl Audio for Fixed {
        fn payload(&mut self, e: &Event, _: i64) -> Result<Vec<u8>> {
            Ok(vec![0; self.0[e.name]])
        }
        fn size(&mut self, e: &Event, _: i64) -> Result<usize> {
            Ok(self.0[e.name])
        }
        fn allocate(
            &mut self,
            _: &[(Event, Vec<i64>, Vec<usize>, usize)],
            _: i64,
        ) -> Result<Option<Vec<usize>>> {
            unreachable!()
        }
        fn check(&mut self, _: &Event, _: i64) -> Result<Check> {
            unreachable!()
        }
        fn can_fit(&self) -> bool {
            false
        }
    }

    /// Sizes proportional to rate, a greedy allocator stand-in that lowers the
    /// largest clip one step at a time, and a no-worse check that holds each
    /// clip in `floor` at or above that rate.
    struct Fake {
        seconds: HashMap<&'static str, f64>,
        floor: HashMap<&'static str, i64>,
        asked: Vec<i64>,
    }
    impl Audio for Fake {
        fn payload(&mut self, e: &Event, rate: i64) -> Result<Vec<u8>> {
            Ok(vec![0; self.size(e, rate)?])
        }
        fn size(&mut self, e: &Event, rate: i64) -> Result<usize> {
            Ok(oneshot_bytes(
                py_round(self.seconds[e.name] * rate as f64) as usize
            ))
        }
        fn allocate(
            &mut self,
            rows: &[(Event, Vec<i64>, Vec<usize>, usize)],
            budget: i64,
        ) -> Result<Option<Vec<usize>>> {
            self.asked.push(budget);
            let mut steps = vec![0usize; rows.len()];
            if rows.iter().map(|r| r.2[r.3] as i64).sum::<i64>() > budget {
                return Ok(None);
            }
            let total = |steps: &[usize]| {
                rows.iter()
                    .zip(steps)
                    .map(|(r, &s)| r.2[s] as i64)
                    .sum::<i64>()
            };
            while total(&steps) > budget {
                let i = (0..rows.len())
                    .filter(|&i| steps[i] < rows[i].3)
                    .max_by_key(|&i| (rows[i].2[steps[i]], std::cmp::Reverse(i)))
                    .unwrap();
                steps[i] += 1;
            }
            Ok(Some(steps))
        }
        fn check(&mut self, e: &Event, rate: i64) -> Result<Check> {
            Ok(check(rate >= self.floor.get(e.name).copied().unwrap_or(0)))
        }
    }
    fn fake(seconds: &[(&'static str, f64)], floor: &[(&'static str, i64)]) -> Fake {
        Fake {
            seconds: seconds.iter().copied().collect(),
            floor: floor.iter().copied().collect(),
            asked: Vec::new(),
        }
    }
    fn needs(scene: i64, events: Vec<Event>) -> BTreeMap<i64, Vec<Event>> {
        [(scene, events)].into_iter().collect()
    }

    #[test]
    fn gaps_skip_the_scenes_own_and_neighbour_stems() {
        assert_eq!(
            free_gaps(&ambience(500), 0, true).unwrap(),
            [(0, 100), (200, 300), (400, 500)]
        );
        assert_eq!(free_gaps(&ambience(500), 1, true).unwrap(), [(0, 500)]);
    }

    #[test]
    fn priority_decides_and_a_clip_that_does_not_fit_is_refused_whole() {
        let mut audio = Fixed(
            [("a", 96), ("b", 96), ("c", 96), ("d", 96)]
                .into_iter()
                .collect(),
        );
        let n = needs(
            0,
            vec![
                rated("d", 8000, 3),
                rated("a", 8000, 0),
                rated("c", 8000, 2),
                rated("b", 8000, 1),
            ],
        );
        let banks = assemble(&n, &ambience(500), &mut audio).unwrap();
        let bank = &banks[&0];
        assert_eq!(
            bank.entries.iter().map(|e| e.event).collect::<Vec<_>>(),
            ["a", "b", "c"]
        );
        assert_eq!(
            bank.entries
                .iter()
                .map(|e| e.spu_address)
                .collect::<Vec<_>>(),
            [0, 200, 400]
        );
        assert_eq!(bank.refused, [("d", 96, 8000)]);
        assert_eq!(bank.chunk.len(), 288);
    }

    #[test]
    fn a_scene_without_sounds_still_owns_a_chunk() {
        let banks = assemble(
            &needs(1, Vec::new()),
            &ambience(500),
            &mut Fixed(HashMap::new()),
        )
        .unwrap();
        assert_eq!(banks[&1].chunk, EMPTY);
        assert!(banks[&1].entries.is_empty());
    }

    #[test]
    fn a_scene_that_fits_at_row_rates_is_not_refitted() {
        let mut m = fake(&[("a", 0.01)], &[]);
        let banks = assemble(&needs(1, vec![rated("a", 8000, 0)]), &ambience(500), &mut m).unwrap();
        assert!(banks[&1].fitted.is_none());
        assert_eq!(banks[&1].entries[0].rate, 8000);
        assert!(m.asked.is_empty());
    }

    #[test]
    fn a_refused_clip_is_fitted_by_lowering_rates() {
        // 500 bytes of gap; each clip is 256 bytes at 8000 Hz.
        let mut m = fake(&[("a", 0.05), ("b", 0.05), ("c", 0.05)], &[]);
        let banks = assemble(
            &needs(
                1,
                vec![
                    rated("a", 8000, 0),
                    rated("b", 8000, 1),
                    rated("c", 8000, 2),
                ],
            ),
            &ambience(500),
            &mut m,
        )
        .unwrap();
        let bank = &banks[&1];
        assert!(bank.refused.is_empty());
        assert_eq!(bank.entries.len(), 3);
        assert!(bank.entries.iter().map(|e| e.bytes).sum::<usize>() <= 500);
        assert!(bank.entries.iter().any(|e| e.rate < 8000));
        let (rates, _) = bank.fitted.as_ref().unwrap();
        let mut a: Vec<(String, i64)> = rates.clone();
        let mut b: Vec<(String, i64)> = bank
            .entries
            .iter()
            .map(|e| (e.event.to_string(), e.rate))
            .collect();
        a.sort();
        b.sort();
        assert_eq!(a, b);
    }

    #[test]
    fn a_held_clip_never_drops_below_its_no_worse_floor() {
        // a fits alone at its row rate, b is refused beside it; b must give.
        let mut m = fake(&[("a", 0.05), ("b", 0.05)], &[("a", 8000)]);
        let banks = assemble(
            &needs(1, vec![rated("a", 8000, 0), rated("b", 8000, 1)]),
            &ambience(490),
            &mut m,
        )
        .unwrap();
        let rate = |n: &str| {
            banks[&1]
                .entries
                .iter()
                .find(|e| e.event == n)
                .unwrap()
                .rate
        };
        assert_eq!(rate("a"), 8000);
        assert!(rate("b") < 8000);
    }

    #[test]
    fn a_spare_row_takes_only_what_is_left_and_never_moves_another() {
        // 500 bytes of gap. a and late b hold their row rates (256 and 144 bytes at 8000 Hz); spare c (256 bytes at
        // 8000 Hz) gets the 100 left at a lower ladder rate, and spare d, asked after it, finds too little and is refused.
        let mut m = fake(&[("a", 0.05), ("b", 0.025), ("c", 0.05), ("d", 0.05)], &[]);
        let banks = assemble(
            &needs(
                1,
                vec![
                    rated("d", 8000, SPARE_PRIORITY + 1),
                    rated("c", 8000, SPARE_PRIORITY),
                    rated("b", 8000, LATE_PRIORITY),
                    rated("a", 8000, 0),
                ],
            ),
            &ambience(500),
            &mut m,
        )
        .unwrap();
        let bank = &banks[&1];
        let rate = |n: &str| bank.entries.iter().find(|e| e.event == n).map(|e| e.rate);
        assert_eq!(rate("a"), Some(8000));
        assert_eq!(rate("b"), Some(8000));
        assert!(rate("c").is_some_and(|r| r < 8000 && LADDER.contains(&r)));
        assert_eq!(bank.refused.iter().map(|r| r.0).collect::<Vec<_>>(), ["d"]);
        // Nothing was refitted: the allocator was never asked.
        assert!(m.asked.is_empty());
        assert!(bank.entries.iter().map(|e| e.bytes).sum::<usize>() <= 500);
    }

    #[test]
    fn the_lowest_priority_clip_is_refused_when_floors_cannot_fit() {
        // a is 480 bytes at its 8000 Hz floor; b is 112 even at 1600 Hz.
        let mut m = fake(&[("a", 0.1), ("b", 0.1)], &[("a", 8000)]);
        let banks = assemble(
            &needs(1, vec![rated("a", 8000, 0), rated("b", 8000, 1)]),
            &ambience(500),
            &mut m,
        )
        .unwrap();
        assert_eq!(
            banks[&1]
                .entries
                .iter()
                .map(|e| (e.event, e.rate))
                .collect::<Vec<_>>(),
            [("a", 8000)]
        );
        assert_eq!(
            banks[&1].refused.iter().map(|r| r.0).collect::<Vec<_>>(),
            ["b"]
        );
    }

    #[test]
    fn each_entrys_row_heads_its_chunk_with_its_rate_and_pitch() {
        let bank = Bank {
            chunk: vec![0; 128],
            entries: vec![Entry {
                event: "bench_rest",
                spu_address: 64,
                offset: 0,
                bytes: 32,
                rate: 4000,
                fight: false,
            }],
            refused: Vec::new(),
            free_before: 0,
            free_after: 0,
            fitted: None,
            spells: SPELL_CARRIED,
        };
        let spells = Spells {
            block: vec![0; 192],
            offsets: vec![0, 32, 64, 96, 128, 160],
            address: 4096,
        };
        let mut banks: BTreeMap<i64, Bank> = [(0, bank)].into_iter().collect();
        frame_rows(&mut banks);
        // One 12-byte row, padded to a 16-byte block: the clip moves one block on.
        let chunk = banks[&0].chunk.clone();
        assert_eq!(chunk.len(), 16 + 128);
        assert_eq!(banks[&0].entries[0].offset, 16);
        let text = rust(
            &banks,
            &BTreeMap::new(),
            &[(3, [1024, 2047, 3072, 3073], BOX_NON_THUNKER | BOX_TINK)],
            &[[0x84, 1, 2, 3, 4]],
            &[(8, "switch_gate_gate", 45, [5, 6])],
            &spells,
        );
        assert!(text.contains("pub const SPELL_SPU:u32=4096;\npub const SPELL_BYTES:u32=192;"));
        assert!(text.contains(&format!(
            "pub static BANKS:[(u32,u32,u8,u8);1]=[(144,{},1,1),];",
            fnv(&chunk)
        )));
        let prepare = EVENTS
            .iter()
            .position(|e| e.name == "hero_quake_spell_prepare")
            .unwrap();
        // Each clip at the block's address plus its offset (in 8-byte units) and its own length.
        assert!(text.contains(&format!(
            "pub static SPELL_ROWS:[(u16,u16,u16,u16,u16,u16);6]=[({},512,0,2,3000,{}),({},516,0,2,3000,{}),({},520,0,2,5512,{}),({},524,0,2,3000,{}),({},528,0,2,3000,{}),({},532,0,2,8000,{}),];",
            prepare,
            pitch_register(3000),
            prepare + 1,
            pitch_register(3000),
            prepare + 2,
            pitch_register(5512),
            prepare + 3,
            pitch_register(3000),
            prepare + 4,
            pitch_register(3000),
            prepare + 5,
            pitch_register(8000)
        )));
        let index = EVENTS.iter().position(|e| e.name == "bench_rest").unwrap();
        // Address in 8-byte units, offset and length in 16-byte blocks, little-endian after the event and a zero.
        let p = pitch_register(4000) as u16;
        assert_eq!(chunk[..12], [index as u8, 0, 8, 0, 1, 0, 2, 0, 0xa0, 0x0f, p as u8, (p >> 8) as u8]);
        assert!(chunk[12..16].iter().all(|&b| b == 0));
        assert!(text.contains("pub const MAX_ROWS:usize=1;"));
        assert!(!text.contains("ENTRIES"));
        assert!(text.contains("pub static TERRAIN_BOX:&[[i16;4]]=&[[1,1,3,4],];"));
        assert!(text.contains("pub static SURFACE_BOX:&[[u8;5]]=&[[132, 1, 2, 3, 4]];"));
        assert!(text.contains("pub static TERRAIN_BOX_SCENE:&[u8]=&[3,];"));
        assert!(text.contains("pub static TERRAIN_BOX_KIND:&[u8]=&[3,];"));
        let gate = EVENTS.iter().position(|e| e.name == "switch_gate_gate").unwrap();
        assert!(text.contains(&format!("pub static SWITCH_SOUNDS:&[(u8,u16,u16,[i32;2])]=&[(8,{gate},45,[5,6]),];")));
    }

    #[test]
    fn the_spell_block_takes_the_highest_address_most_scenes_leave_free() {
        // Scene 0 is free in 0..256, scene 1 in 64..256, scene 2 in 0..96 and scene 3 nowhere.
        let free: BTreeMap<i64, Vec<(i64, i64)>> = [
            (0, vec![(0, 256)]),
            (1, vec![(64, 256)]),
            (2, vec![(0, 96)]),
            (3, vec![]),
        ]
        .into_iter()
        .collect();
        let plan = spell_block(&free, 32, (0, 256), &[], &HashSet::new()).unwrap();
        // 64..96 is free in three scenes, and nothing higher is.
        assert_eq!(plan.address, 64);
        assert_eq!(plan.free, [0, 1, 2]);
        assert!(plan.carriers.is_empty());
        // Nothing fits 300 bytes.
        assert!(spell_block(&free, 300, (0, 256), &[], &HashSet::new()).is_none());
    }

    #[test]
    fn the_spell_block_rides_the_scenes_entered_without_it() {
        // Free in 0, 1, 2 and 4; scene 3 uses its bytes. 2 and 4 are a gate from 3, 1 has a bench.
        let free: BTreeMap<i64, Vec<(i64, i64)>> = [
            (0, vec![(0, 64)]),
            (1, vec![(0, 64)]),
            (2, vec![(0, 64)]),
            (3, vec![]),
            (4, vec![(0, 64)]),
        ]
        .into_iter()
        .collect();
        let edges = [(0, 1), (1, 2), (2, 3), (3, 4)];
        let plan = spell_block(&free, 64, (0, 64), &edges, &[1].into_iter().collect()).unwrap();
        assert_eq!(plan.address, 0);
        assert_eq!(plan.free, [0, 1, 2, 4]);
        assert_eq!(plan.carriers, [1, 2, 4]);
    }

    #[test]
    fn a_db_trim_keeps_the_body_and_fades_the_cut() {
        // 100 ms at full level, then 100 ms 60 dB down, at 1000 Hz.
        let pcm: Vec<i16> = std::iter::repeat_n(10000, 100)
            .chain(std::iter::repeat_n(10, 100))
            .collect();
        let (kept, dropped) = trim_tail(pcm, 1000, Some(Trim::Db(-40)));
        assert_eq!(kept.len(), 100);
        assert_eq!(kept[0], 10000);
        assert_eq!(kept[99], 500); // the last of a 20-sample linear fade
        assert!(dropped.unwrap() < -50.0);
    }

    #[test]
    fn a_seconds_trim_cuts_where_it_is_told_and_none_keeps_all() {
        let pcm = vec![1000i16; 300];
        let (kept, dropped) = trim_tail(pcm.clone(), 100, Some(Trim::Seconds(2.0)));
        assert_eq!(kept.len(), 200);
        assert!((dropped.unwrap() - -4.8).abs() < 0.05);
        assert_eq!(trim_tail(pcm.clone(), 100, None), (pcm, None));
    }

    #[test]
    fn ship6_blocks_end_in_a_silent_terminator() {
        let out = ship6_encode(&[1000; 30]);
        assert_eq!(out.len(), 3 * 16);
        assert_eq!(&out[32..34], &[12, 1]);
        assert!(check_oneshot(&out).is_ok());
    }
}
