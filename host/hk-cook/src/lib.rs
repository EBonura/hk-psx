//! hk-psx's cookers in Rust, replacing host/*.py one tool at a time with
//! byte-identical output.

pub mod actor_art;
pub mod actor_persistence;
pub mod actor_specs;
pub mod battle;
pub mod battle_waves;
pub mod crossroads22_bridge;
pub mod crossroads22_wave;
pub mod crawler_recoil;
pub mod shaman_runner_scene;
pub mod actors;
pub mod alpha_cover;
pub mod ambience;
pub mod area_music;
pub mod aspid;
pub mod atlas;
pub mod baldur;
pub mod benches;
pub mod blas;
pub mod blocker;
pub mod break_effects;
pub mod breakables;
pub mod catalog;
pub mod climber;
pub mod colliders;
pub mod combat;
pub mod common;
pub mod control_reminder;
pub mod const_eval;
pub mod cook;
pub mod cook_audio;
pub mod coverage;
pub mod dialogue_art;
pub mod title_clips;
pub mod title_extra;
pub mod title_particles;
pub mod title_style;
pub mod dream_nail;
pub mod effects_art;
pub mod enemy_family;
pub mod false_knight;
pub mod false_knight_art;
pub mod fk_bank;
pub mod fmod;
pub mod font_strip;
pub mod focus;
pub mod focus_art;
pub mod focus_audio;
pub mod geo_audio;
pub mod gpu_census;
pub mod gruz_art;
pub mod gruzzer;
pub mod hatcher;
pub mod husk_guard;
pub mod intro_audio;
pub mod materials;
pub mod mawlek;
pub mod mawlek_art;
pub mod music;
pub mod music_report;
pub mod numpy_math;
pub mod numpy_rng;
pub mod opaque_groups;
pub mod opaque_tiles;
pub mod packer;
pub mod pad_icons;
pub mod pigeon;
pub mod png;
pub mod polygons;
pub mod prefab;
pub mod props;
pub mod pyfloat;
pub mod pyjson;
pub mod pyset;
pub mod quality;
pub mod quantize;
pub mod recog;
pub mod region_delta;
pub mod reveal_masks;
pub mod runner;
pub mod runner_audio;
pub mod mossman_audio;
pub mod hornet_scene;
pub mod boss_art;
pub mod boss_bank;
pub mod boss_codec;
pub mod boss_measure;
pub mod husk_measure;
pub mod actor_bank;
pub mod mossman_scene;
pub mod resident_npcs;
pub mod scene_certificates;
pub mod scene_sfx;
mod shell_hud;
mod journal_hud;
pub mod shop_art;
pub mod scenery;
pub mod scenery_geometry;
pub mod secret_breaks;
pub mod spells;
pub mod spu;
pub mod static_sources;
pub mod superdash;
pub mod tilemap_fill;
pub mod vengefly;
pub mod vitals;
pub mod xa_music;
pub mod zombie_shield;

/// Recorded where a Python cooker recorded the sha256 of its own source:
/// the sha256 of the Rust module that replaced it (host/props.py -> props.rs).
pub fn tool_sha256() -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(include_bytes!("props.rs"))
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
