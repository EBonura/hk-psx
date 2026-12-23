//! Source one-shots resident in SPU RAM. No CD seek at a gameplay event.
use psx_fx::NrLcg;
use psx_spu::{self as spu, Adsr, Pitch, SpuAddr, Voice, Volume};
#[path = "movement_audio.rs"]
mod movement;
#[path = "volume.rs"]
mod volume;
#[path = "voice_pool.rs"]
mod voice_pool;
pub use voice_pool::{clip_ticks, Claim, Weight, HELD};
static mut LEVEL: u8 = 10;
/// Every one of the SPU's 24 voices is allocated: 0..5 and16..17 here, 6..11
/// ambience, 12..14 Geo, 18..20 Focus, 21..23 Runner. Voice15 therefore
/// carries the Great Door's hit variant, the False Knight's one-shots, the
/// menu clips and the world bank's five. No scene holds both the door
/// (Tutorial_01) and the fight (Crossroads_10), the menus run with play
/// stopped, and every play reconfigures the voice so none inherits another's
/// sample address, rate or pitch. What overlaps is a kill, a death or a cocoon
/// on top of each other, which retrigger the way every event class here does.
const SHARED_VOICE: u8 = 15;
/// The hard landing's slot keeps voice 16 in this table, but 16 is a pool voice: the landing
/// takes whichever pool voice is free (`pool_play`), like the room one-shots.
const VOICES: [u8; 8] = [0, 1, 2, 3, 4, 5, 16, 17];
/// The voices shared by weight (`voice_pool`): the room one-shots' own (11, ambience's
/// SCENE_SFX_VOICE), the Geo rocks' two (13, 14), the fourth ambience voice (10, which no
/// transition needs since the inaudible rain loop left the cues) and the hard landing's (16).
/// They were idle in 99% of the measured play (hk-sound 2026-11-20); a free one is taken first.
pub const POOL_VOICES: [u8; 5] = [11, 13, 14, 10, 16];
static mut POOL: voice_pool::VoicePool<5> = voice_pool::VoicePool::new(POOL_VOICES);
/// The pool's clock: simulation ticks (`movement_tick`). It stops in a pause, so a sound
/// counts as playing a little longer than it does, never shorter.
static mut NOW: u32 = 0;
/// Pool sounds that took a voice from a sound still playing, and sounds not played because
/// every pool voice carried a heavier one.
#[no_mangle]
pub static mut HK_POOL_CUTS: u32 = 0;
#[no_mangle]
pub static mut HK_POOL_DROPS: u32 = 0;
/// Pool claims by weight (ambient, world, enemy, boss), for the journeys.
#[no_mangle]
pub static mut HK_POOL_PLAYS: [u32; 4] = [0; 4];
static mut MOVEMENT: movement::State = movement::State::new();
static mut GREAT_DOOR_RANDOM: u32 = 0x47524452;
#[no_mangle]
pub static mut HK_GREAT_DOOR_HIT_SFX: u32 = 0;
#[no_mangle]
pub static mut HK_FOOTSTEP_STARTS: u32 = 0;
#[no_mangle]
pub static mut HK_HARD_LAND_SFX: u32 = 0;
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../data/sfx.rs"));
/// The world one-shots (host/cook_audio.py WORLD_EVENTS): streamed from the
/// disc before the title into their own SPU range below the Focus bank.
mod world {
    include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../data/world-sfx.rs"));
}
pub use world::{BANK_BYTES as WORLD_BANK_BYTES, BANK_CHECKSUM as WORLD_BANK_CHECKSUM};
// The shield and Mound can use startGame after playback. The Mound
// also borrows the two boss slots until Crossroads_10 restores them.
const _: () = {
    let (at, _, _, lo, hi) = world::SAMPLES[3];
    assert!(at == 375600 && world::SAMPLES[4].0 == 388160);
    assert!(lo == 743 && hi == 743);
};
static mut WORLD_READY: bool = false;
static mut WORLD_RANDOM: u32 = 0x574f524c;
/// Plays per world event: enemy death, hero death, menu confirm, menu start,
/// cocoon break.
#[no_mangle]
pub static mut HK_WORLD_SFX: [u32; 5] = [0; 5];
// Word aligned so the upload takes the SDK's DMA path; include_bytes! alone
// promises byte alignment, and where the linker put it decided which path ran.
#[repr(C, align(4))]
struct Aligned([u8; UI_BYTES]);
static UI_CLIPS: Aligned = Aligned(*include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../data/ui_sfx.adpcm"
)));
static UI: &[u8] = &UI_CLIPS.0;
#[no_mangle]
pub static mut HK_UI_SFX: u32 = 0;
static mut BANK_READY: bool = false;
#[no_mangle]
pub static mut HK_SFX_COUNT: u32 = 0;
#[no_mangle]
pub static mut HK_SFX_EVENT_COUNTS: [u32; 8] = [0; 8];
/// One per admitted False Knight voice: landing, then mace swing.
#[no_mangle]
pub static mut HK_BOSS_SFX_COUNTS: [u32; 2] = [0; 2];

pub fn ready() -> bool {
    unsafe { BANK_READY }
}
pub fn world_ready() -> bool {
    unsafe { WORLD_READY }
}
/// The SFX volume step (0..10) every one-shot bank scales its gain by.
pub fn level() -> u8 {
    unsafe { LEVEL }
}

/// Owns the SPU reset for every bank in the game, so it runs before the title
/// screen: the retail BIOS leaves a live reverb preset behind and `spu::init`
/// is what silences it. The samples themselves arrive later, from the disc.
/// Boot-only code (`.text.boot_only.*`): main.rs calls it once, before the title
/// module installs in the module pool it runs from.
#[inline(never)]
#[cfg_attr(target_arch = "mips", link_section = ".text.boot_only.hk_psx.audio_init")]
pub fn init() {
    assert!(SAMPLES.len() == VOICES.len());
    // set_volume applies one gain to the shared voice, so everything that
    // reaches it has to carry the same source gain.
    assert!(BOSS_SAMPLES[0].2 == SAMPLES[0].2 && BOSS_SAMPLES[1].2 == SAMPLES[0].2);
    assert!(
        world::SAMPLES.len() == 5
            && world::SAMPLES
                .iter()
                .all(|s| s.2 == SAMPLES[0].2 && s.3 <= s.4)
    );
    spu::init();
    // The menu clips sit just above where the disc's SFX bank will land; that
    // upload writes only BANK_BYTES, so they survive it.
    assert!(
        UI.len() == UI_BYTES
            && UI_SAMPLES[0].0 as usize == 0x1010 + BANK_BYTES
            && 0x1010 + BANK_BYTES + UI_BYTES <= 0x14000
    );
    // A timed-out upload is latched by psx_spu (first_upload_fault); there is no per-game retry.
    let _ = spu::upload_adpcm(SpuAddr::new(UI_SAMPLES[0].0), UI);
    unsafe {
        GREAT_DOOR_RANDOM = 0x47524452;
        HK_GREAT_DOOR_HIT_SFX = 0;
        HK_BOSS_SFX_COUNTS = [0; 2];
        WORLD_RANDOM = 0x574f524c;
        HK_WORLD_SFX = [0; 5];
        HK_HERO_EXTRA_SFX = [0; 7];
        HK_ABILITY_SFX = [0; 7];
        HK_FOOTSTEP_STARTS = 0;
        HK_HARD_LAND_SFX = 0;
        MOVEMENT = movement::State::new();
        POOL = voice_pool::VoicePool::new(POOL_VOICES);
        NOW = 0;
        HK_POOL_CUTS = 0;
        HK_POOL_DROPS = 0;
        HK_POOL_PLAYS = [0; 4];
    }
}

/// Bootstrap bank upload. `bank` is the disc chunk staged in the scene arena,
/// checked for length and checksum by the loader; the SPU owns the samples
/// from here and nothing stays resident in main RAM. No voice is configured
/// until its sample is actually in SPU RAM, so a failed load leaves silence
/// rather than voices pointed at uninitialised memory.
pub fn upload(bank: &[u8]) {
    assert!(bank.len() == BANK_BYTES);
    assert!(BANK_BYTES <= 0x14000 - 0x1010);
    // A timed-out upload is latched by psx_spu (first_upload_fault); there is no per-game retry.
    let _ = spu::upload_adpcm(SpuAddr::new(0x1010), bank);
    for (index, &(address, rate, volume)) in SAMPLES.iter().enumerate() {
        if index == HARD_LAND {
            continue; // a pool voice, configured on every play
        }
        let volume = sample_gain(index, volume);
        // Pinned SDK fast release + reserved silence repeat address avoid
        // percussive sustain truncation and sample()'s indefinite release.
        Voice::new(VOICES[index]).configure_sample(
            SpuAddr::new(address),
            rate,
            Volume(volume::scale(volume, unsafe { LEVEL })),
            Adsr::sample_one_shot(),
        );
    }
    // The shared voice is left alone: every play on it configures it first,
    // and the title's start clip may still be sounding on it while this bank
    // arrives, which a reconfiguration here would re-pitch mid-play.
    unsafe {
        BANK_READY = true;
    }
}

/// The world bank, staged by the disc loader like the SFX bank. It only
/// writes SPU RAM; the shared voice is configured per play.
pub fn upload_world(bank: &[u8]) {
    assert!(bank.len() == WORLD_BANK_BYTES);
    assert!(world::SPU_BASE % 16 == 0 && world::SPU_BASE as usize + WORLD_BANK_BYTES <= 0x7fff0);
    // A bank whose upload timed out is never played (the SDK latches the fault).
    let landed = spu::upload_adpcm(SpuAddr::new(world::SPU_BASE), bank).is_ok();
    unsafe {
        WORLD_READY = landed;
    }
}

/// Apply to already playing voices too, including exact mute.
// Called from the title menu and the resume from the opening movies: one copy, not one in each.
#[inline(never)]
pub fn set_volume(level: u8) {
    unsafe {
        LEVEL = level.min(10);
    }
    for (index, &(_, _, source)) in SAMPLES.iter().enumerate() {
        if index == HARD_LAND {
            continue; // a pool voice: another sound may be playing on it
        }
        let gain = Volume(volume::scale(sample_gain(index, source), level));
        Voice::new(VOICES[index]).set_volume(gain, gain);
    }
    let gain = Volume(volume::scale(SAMPLES[0].2, level));
    Voice::new(SHARED_VOICE).set_volume(gain, gain);
}

/// The hard landing's slot in `SAMPLES`.
const HARD_LAND: usize = 6;
/// A dedicated voice's gain. The cook gives every hero clip a third of its source volume
/// (`volume_q14`, mix headroom); `hero_land_hard` is a low thump 6 to 8 dB under a nail swing
/// at the same volume, and at a third it was masked by the ambience stems, which key at full
/// gain. It plays at its source volume, 1.0, unscaled.
fn sample_gain(index: usize, cooked: i16) -> i16 {
    if index == HARD_LAND {
        0x3fff
    } else {
        cooked
    }
}
/// Retrigger the shared voice on one clip. Two owners take turns on it, so the
/// address and rate are written every time rather than left from `init`.
fn play_shared(address: u32, rate: u32, gain: i16, pitch: Option<u16>) {
    Voice::release(1 << SHARED_VOICE);
    Voice::new(SHARED_VOICE).configure_sample(
        SpuAddr::new(address),
        rate,
        Volume(volume::scale(gain, unsafe { LEVEL })),
        Adsr::sample_one_shot(),
    );
    if let Some(pitch) = pitch {
        Voice::new(SHARED_VOICE).set_pitch(Pitch::raw(pitch));
    }
    Voice::start(1 << SHARED_VOICE);
    unsafe {
        HK_SFX_COUNT = HK_SFX_COUNT.saturating_add(1);
    }
}

/// A clip from a scene bank on the shared voice (`scene_sfx::play_shared`).
pub fn shared_clip(address: u32, rate: u32, gain: i16, pitch: u16) {
    play_shared(address, rate, gain, Some(pitch));
}
/// Resident first hit. A wall or the Great Door can instead pick its scene's
/// second clip. The destruction sound plays separately at stages 4, 8 and 13.
pub fn great_door_hit() {
    let (address, rate, _) = SAMPLES[0];
    door_impact(address, rate, GREAT_DOOR_HIT_PITCH);
}
pub fn door_impact(address: u32, rate: u32, [low, high]: [u16; 2]) {
    let random = unsafe {
        GREAT_DOOR_RANDOM = NrLcg::step(GREAT_DOOR_RANDOM);
        GREAT_DOOR_RANDOM >> 16
    };
    let pitch = low as u32 + random * (high as u32 - low as u32 + 1) / 65536;
    play_shared(address, rate, SAMPLES[0].2, Some(pitch as u16));
    unsafe {
        HK_GREAT_DOOR_HIT_SFX = HK_GREAT_DOOR_HIT_SFX.saturating_add(1);
    }
}

/// `FalseyControl`'s own one-shots, both `AudioPlaySimple` at source gain and
/// pitch. `boss_land` is `S Land`, `State 2` and `Land Noise`, the armoured
/// body hitting the floor; `boss_swing` is `S Attack` and `JA Hit 2`, the mace
/// coming down. `Slam`'s own `false_knight_strike_ground` is not resident:
/// host/cook_audio.py's refusal table carries its measured size, and what the
/// slam has instead is `camera::request(Shake::Big)` on the same state.
fn boss_play(index: usize) {
    let (address, rate, gain) = BOSS_SAMPLES[index];
    play_shared(address, rate, gain, None);
    unsafe {
        HK_BOSS_SFX_COUNTS[index] = HK_BOSS_SFX_COUNTS[index].saturating_add(1);
    }
}
/// `MenuAudioController.PlaySelect` / `PlaySlider`, on the shared voice: the
/// title screen runs before any gameplay sound, and a pause menu stops play.
fn ui_play(index: usize) {
    let (address, rate, gain) = UI_SAMPLES[index];
    play_shared(address, rate, gain, None);
    unsafe {
        HK_UI_SFX = HK_UI_SFX.saturating_add(1);
    }
}
/// One world-bank clip on the shared voice, at a pitch drawn from the source's
/// own range when it has one (EnemyDeathEffects' .75..1.25). Silent, and not
/// counted, if the bank never arrived.
fn world_play(index: usize) {
    let (_, _, _, low, high) = world::SAMPLES[index];
    world_play_between(index, low, high);
}
/// `world_play` at a pitch between `low` and `high` in place of the clip's own.
#[inline(never)]
fn world_play_between(index: usize, low: u16, high: u16) {
    if !world_ready() {
        return;
    }
    let (address, rate, gain, _, _) = world::SAMPLES[index];
    let pitch = random_pitch(low, high);
    play_shared(address, rate, gain, Some(pitch));
    unsafe {
        HK_WORLD_SFX[index] = HK_WORLD_SFX[index].saturating_add(1);
    }
}
fn random_pitch(low: u16, high: u16) -> u16 {
    if low == high {
        return low;
    }
    let random = unsafe {
        WORLD_RANDOM = NrLcg::step(WORLD_RANDOM);
        WORLD_RANDOM >> 16
    };
    (low as u32 + random * (high as u32 - low as u32 + 1) / 65536) as u16
}
/// `EnemyDeathEffects.enemyDeathSwordAudio`, once per kill: a common enemy's at 0.75 to 1.25 (the clip's own range), a small
/// one's at 1.2 to 1.4 and a large one's at 0.75.
pub fn enemy_death(death: crate::hit_fx::Death) {
    let (_, _, _, low, high) = world::SAMPLES[0];
    let rate = (u32::from(low) + u32::from(high)) / 2;
    let (low, high) = match death {
        crate::hit_fx::Death::Infected => (low, high),
        crate::hit_fx::Death::Small => ((rate * 6 / 5) as u16, (rate * 7 / 5) as u16),
        crate::hit_fx::Death::Large => (low, low),
    };
    world_play_between(0, low, high);
}
/// The death FSM's `hero_death_v2` layer.
pub fn hero_death() {
    world_play(1);
}
/// `MenuAudioController.PlaySubmit`/`PlayCancel` (the same clip).
pub fn ui_confirm() {
    world_play(2);
}
/// `MenuAudioController.PlayStartGame`.
pub fn ui_start() {
    world_play(3);
}
/// `HealthCocoon.deathSound`.
pub fn cocoon_break() {
    world_play(4);
}
pub fn ui_select() {
    ui_play(0);
}
pub fn ui_slider() {
    ui_play(1);
}
pub fn boss_land() {
    boss_play(0);
}
pub fn boss_swing() {
    boss_play(1);
}

fn play(index: usize) {
    // One dedicated voice per event class. Retrigger replaces only that class;
    // jump/land, nail impacts and hurt can overlap without an unbounded pool.
    let mask = 1 << VOICES[index];
    Voice::release(mask);
    Voice::start(mask);
    unsafe {
        HK_SFX_COUNT = HK_SFX_COUNT.saturating_add(1);
        HK_SFX_EVENT_COUNTS[index] = HK_SFX_EVENT_COUNTS[index].saturating_add(1);
        if index == 7 {
            HK_FOOTSTEP_STARTS = HK_FOOTSTEP_STARTS.saturating_add(1);
        }
    }
}

/// Plays per extra hero one-shot (host/cook_audio.py HERO_EXTRA order):
/// alternate swing, down swing, dash, wall jump, wings, mantis claw, shade dash.
#[no_mangle]
pub static mut HK_HERO_EXTRA_SFX: [u32; 7] = [0; 7];
/// Plays per ability one-shot riding the Focus bank (host/focus_audio.py
/// ABILITY order): Crystal Heart charge, ready, burst, wall hit, air brake,
/// Vengeful Spirit's cast, and the soul orb's focus_ready.
#[no_mangle]
pub static mut HK_ABILITY_SFX: [u32; 7] = [0; 7];
pub const NAIL_ALT: usize = 0;
pub const NAIL_DOWN: usize = 1;
pub const DASH: usize = 2;
pub const WALLJUMP: usize = 3;
pub const WINGS: usize = 4;
pub const CLAW: usize = 5;
pub const SHADE_DASH: usize = 6;
pub const SUPER_CHARGE: usize = 0;
pub const SUPER_READY: usize = 1;
pub const SUPER_BURST: usize = 2;
pub const SUPER_WALL: usize = 3;
pub const SUPER_BRAKE: usize = 4;
pub const FIREBALL: usize = 5;
/// The soul orb's cue when the SOUL reaches a heal's cost (`Soul Orb Control`).
pub const FOCUS_READY: usize = 6;

/// Point `voice` at one clip and key it on. For the voices whose clip changes
/// from play to play (the nail's swings, voice 0's movement one-shots), so the
/// address, rate and gain are written every time.
fn play_on(voice: u8, (address, rate, gain): (u32, u32, i16)) {
    let mask = 1 << voice;
    Voice::release(mask);
    Voice::new(voice).configure_sample(
        SpuAddr::new(address),
        rate,
        Volume(volume::scale(gain, unsafe { LEVEL })),
        Adsr::sample_one_shot(),
    );
    Voice::start(mask);
    unsafe {
        HK_SFX_COUNT = HK_SFX_COUNT.saturating_add(1);
    }
}

/// The pitch register that plays `rate` samples a second (4096 is 44,100).
pub(crate) const fn pitch_of(rate: u32) -> u16 {
    let pitch = (rate * 4096 + 22_050) / 44_100;
    if pitch > 0x3fff {
        0x3fff
    } else {
        pitch as u16
    }
}

/// Key a one-shot of `bytes` at `address` on a pool voice for a sound of `weight`: the voice
/// is pointed at the clip, its rate, gain and (when given) pitch register, every time. `None`
/// when every pool voice carries a heavier sound; the sound is then not played.
pub fn pool_play(
    weight: Weight,
    (address, rate, gain): (u32, u32, i16),
    pitch: Option<u16>,
    bytes: u32,
) -> Option<Claim> {
    let length = clip_ticks(bytes, pitch.unwrap_or(pitch_of(rate)));
    pool_key(weight, (address, rate, gain), pitch, length)
}

/// `pool_play` for a looped clip: it holds its voice until `pool_stop`, or until a heavier
/// sound takes it (`pool_holds` then says false).
pub fn pool_loop(weight: Weight, sample: (u32, u32, i16), pitch: Option<u16>) -> Option<Claim> {
    pool_key(weight, sample, pitch, HELD)
}

fn pool_key(
    weight: Weight,
    (address, rate, gain): (u32, u32, i16),
    pitch: Option<u16>,
    length: u32,
) -> Option<Claim> {
    let Some(claim) = (unsafe { POOL.claim(NOW, weight, address, length) }) else {
        unsafe {
            HK_POOL_DROPS = HK_POOL_DROPS.saturating_add(1);
        }
        return None;
    };
    let mask = 1 << claim.voice;
    Voice::release(mask);
    Voice::new(claim.voice).configure_sample(
        SpuAddr::new(address),
        rate,
        Volume(volume::scale(gain, unsafe { LEVEL })),
        Adsr::sample_one_shot(),
    );
    if let Some(pitch) = pitch {
        Voice::new(claim.voice).set_pitch(Pitch::raw(pitch));
    }
    Voice::start(mask);
    unsafe {
        HK_SFX_COUNT = HK_SFX_COUNT.saturating_add(1);
        HK_POOL_PLAYS[weight as usize] = HK_POOL_PLAYS[weight as usize].saturating_add(1);
        if claim.cut {
            HK_POOL_CUTS = HK_POOL_CUTS.saturating_add(1);
        }
    }
    Some(claim)
}

/// Whether `claim` still has its voice.
pub fn pool_holds(claim: Claim) -> bool {
    unsafe { POOL.holds(claim) }
}

/// Set the gain of the sound `claim` keyed, if it still has its voice (a loop's level).
pub fn pool_set_gain(claim: Claim, gain: i16) {
    if pool_holds(claim) {
        let volume = Volume(volume::scale(gain, unsafe { LEVEL }));
        Voice::new(claim.voice).set_volume(volume, volume);
    }
}

/// Set the pitch register of the sound `claim` keyed, if it still has its voice (a loop's SetAudioPitch).
pub fn pool_set_pitch(claim: Claim, pitch: u16) {
    if pool_holds(claim) {
        Voice::new(claim.voice).set_pitch(Pitch::raw(pitch));
    }
}

/// Stop the sound `claim` keyed and free its voice; nothing when a heavier sound took it.
pub fn pool_stop(claim: Claim) {
    if pool_holds(claim) {
        Voice::release(1 << claim.voice);
        unsafe {
            POOL.release(claim);
        }
    }
}

/// Voice 0 is the breakable-wall hit's; the Knight's movement extras share it,
/// so it is pointed back at its own clip on every play.
pub fn door() {
    if !ready() {
        return;
    }
    play_on(VOICES[0], SAMPLES[0]);
    unsafe {
        HK_SFX_EVENT_COUNTS[0] = HK_SFX_EVENT_COUNTS[0].saturating_add(1);
    }
}
pub fn jump() {
    play(1);
}
pub fn land() {
    play(2);
}
pub fn nail() {
    nail_kind(0);
}
/// Shared nail samples and their lengths in the contiguous resident bank.
/// The Husk Warrior uses the same samples on separate pool voices.
pub(crate) fn nail_sample(kind: u16) -> ((u32, u32, i16), u32) {
    let (sample, next) = match kind {
        1 => (EXTRA_SAMPLES[NAIL_ALT], EXTRA_SAMPLES[NAIL_ALT + 1].0),
        3 => (EXTRA_SAMPLES[NAIL_DOWN], EXTRA_SAMPLES[NAIL_DOWN + 1].0),
        _ => (SAMPLES[3], SAMPLES[4].0),
    };
    (sample, next - sample.0)
}
/// One nail swing in `hk_sim::Nail::kind` order (normal, alternate, up, down).
/// The Knight's attack objects carry their own clips: Slash, UpSlash and
/// WallSlash `sword_3`, AltSlash `sword_4`, DownSlash `sword_2`.
pub fn nail_kind(kind: u16) {
    if !ready() {
        return;
    }
    let (sample, _) = nail_sample(kind);
    play_on(VOICES[3], sample);
    unsafe {
        HK_SFX_EVENT_COUNTS[3] = HK_SFX_EVENT_COUNTS[3].saturating_add(1);
        match kind {
            1 => HK_HERO_EXTRA_SFX[NAIL_ALT] = HK_HERO_EXTRA_SFX[NAIL_ALT].saturating_add(1),
            3 => HK_HERO_EXTRA_SFX[NAIL_DOWN] = HK_HERO_EXTRA_SFX[NAIL_DOWN].saturating_add(1),
            _ => {}
        }
    }
}
/// The Knight's movement one-shots (`DASH`..`SHADE_DASH`) on voice 0.
pub fn hero_extra(index: usize) {
    if !ready() {
        return;
    }
    play_on(VOICES[0], EXTRA_SAMPLES[index]);
    unsafe {
        HK_HERO_EXTRA_SFX[index] = HK_HERO_EXTRA_SFX[index].saturating_add(1);
    }
}
/// Crystal Heart's one-shots on voice 0, Vengeful Spirit's cast on the shared
/// voice. The clip rides the Focus bank (`focus_audio::ABILITY_SAMPLES`), so
/// the caller passes it and only calls once that bank is uploaded.
pub fn ability(index: usize, sample: (u32, u32, i16)) {
    let voice = if index == FIREBALL {
        SHARED_VOICE
    } else {
        VOICES[0]
    };
    play_on(voice, sample);
    unsafe {
        HK_ABILITY_SFX[index] = HK_ABILITY_SFX[index].saturating_add(1);
    }
}
pub fn hurt() {
    play(4);
}
/// The hard landing, on a pool voice at a boss's weight (a rustle never cuts it). Its clip
/// runs up to the footsteps' clip, the next one in the bank.
pub(crate) fn hard_land() {
    if !ready() {
        return;
    }
    let (address, rate, cooked) = SAMPLES[HARD_LAND];
    let bytes = SAMPLES[HARD_LAND + 1].0 - address;
    pool_play(Weight::Boss, (address, rate, sample_gain(HARD_LAND, cooked)), None, bytes);
    unsafe {
        HK_SFX_EVENT_COUNTS[HARD_LAND] = HK_SFX_EVENT_COUNTS[HARD_LAND].saturating_add(1);
        HK_HARD_LAND_SFX = HK_HARD_LAND_SFX.saturating_add(1);
    }
}
// Only the gameplay thread writes the dedicated damage voice.
static mut DAMAGE_DETUNED: bool = false;
pub fn enemy_hit() {
    // A previous Health Scuttler can have detuned the dedicated damage voice.
    if unsafe { DAMAGE_DETUNED } {
        Voice::new(VOICES[5]).set_pitch(Pitch::raw(pitch_of(SAMPLES[5].1)));
        unsafe { DAMAGE_DETUNED = false };
    }
    play(5);
}

/// ScuttlerControl.Hit fires resources.assets 1308 and 1248 independently,
/// each at 0.9..1.1 of its own base pitch (sharedassets6.assets:1353).
/// A swing can hit both Lifeseeds. Keep the first pair on its normal voices
/// and claim two temporary enemy voices for the second instead of rekeying
/// the same two SPU channels before the first pair can be heard.
pub fn scuttler_hit(second: bool) {
    const fn range(rate: u32) -> (u16, u16) {
        let pitch = pitch_of(rate) as u32;
        (((pitch * 9 + 5) / 10) as u16, ((pitch * 11 + 5) / 10) as u16)
    }
    let (low, high) = range(world::SAMPLES[0].1);
    if second {
        let (address, rate, gain, _, _) = world::SAMPLES[0];
        if world_ready() && pool_play(Weight::Enemy, (address, rate, gain),
            Some(random_pitch(low, high)), world::SAMPLES[1].0 - address).is_some() {
            unsafe { HK_WORLD_SFX[0] = HK_WORLD_SFX[0].saturating_add(1); }
        }
        let (low, high) = range(SAMPLES[5].1);
        if ready() && pool_play(Weight::Enemy, SAMPLES[5],
            Some(random_pitch(low, high)), SAMPLES[6].0 - SAMPLES[5].0).is_some() {
            unsafe { HK_SFX_EVENT_COUNTS[5] = HK_SFX_EVENT_COUNTS[5].saturating_add(1); }
        }
    } else {
        world_play_between(0, low, high);
        let (low, high) = range(SAMPLES[5].1);
        damage_between(low, high);
    }
}

/// `Slash Reaction`: `enemy_damage` (1248) at 0.7 to 1 of its pitch.
pub fn thorn_hit() {
    let pitch = pitch_of(SAMPLES[5].1);
    damage_between((pitch as u32 * 7 / 10) as u16, pitch);
}

/// level37:5297 EnemyDeathEffectsUninfected. Use each original clip's
/// own base pitch for its independent 0.75 to 1.25 roll.
pub fn mender_death() {
    let (_, _, _, low, high) = world::SAMPLES[0];
    world_play_between(0, low, high);
    let pitch = pitch_of(SAMPLES[5].1) as u32;
    damage_between(((pitch * 3 + 2) / 4) as u16, ((pitch * 5 + 2) / 4) as u16);
}

fn damage_between(low: u16, high: u16) {
    Voice::new(VOICES[5]).set_pitch(Pitch::raw(random_pitch(low, high)));
    unsafe { DAMAGE_DETUNED = true };
    play(5);
}

/// Call once after each consumed60Hz player physics step, replacing the old
/// standalone soft-land call. `running` describes the supported RUNNING state,
/// excluding pause/dialogue/recoil. `hard` is the simulation's verdict on this
/// tick's landing (`Player::hard_landing_tick`), which already excludes gate
/// drop-ins; NoHardLanding/acid surfaces must clear it.
/// `surface` finds the clip under him (`scene_sfx::footsteps`), asked as each run sequence starts: a run that crosses into
/// another surface changes at its next sequence, within two seconds, where the original restarts at once.
pub fn movement_tick(
    was_grounded: bool, grounded: bool, running: bool, hard: bool,
    surface: impl FnOnce() -> Option<(u32, u32, i16)>,
) {
    unsafe {
        NOW = NOW.wrapping_add(1);
    }
    let events = unsafe {
        MOVEMENT.tick(
            was_grounded,
            grounded,
            running,
            hard,
            SOFT_LANDING_TICKS,
            RUN_SEQUENCE_TICKS,
        )
    };
    if events.stop_run {
        Voice::release(1 << VOICES[7]);
    }
    match events.landing {
        movement::Landing::None => {}
        movement::Landing::Soft => play(2),
        movement::Landing::Hard => hard_land(),
    }
    if events.start_run {
        // The surface's own run clip where the scene's bank carries one, else the resident Dust set.
        match surface() {
            Some(clip) => {
                play_on(VOICES[7], clip);
                unsafe {
                    VOICE7_SURFACE = true;
                    HK_SFX_EVENT_COUNTS[7] = HK_SFX_EVENT_COUNTS[7].saturating_add(1);
                    HK_FOOTSTEP_STARTS = HK_FOOTSTEP_STARTS.saturating_add(1);
                    HK_SURFACE_FOOTSTEPS = HK_SURFACE_FOOTSTEPS.saturating_add(1);
                }
            }
            // Voice 7 still holds the Dust clip `upload` gave it unless a surface clip replaced it.
            None if unsafe { VOICE7_SURFACE } => {
                let (address, rate, gain) = SAMPLES[7];
                play_on(VOICES[7], (address, rate, sample_gain(7, gain)));
                unsafe {
                    VOICE7_SURFACE = false;
                    HK_SFX_EVENT_COUNTS[7] = HK_SFX_EVENT_COUNTS[7].saturating_add(1);
                    HK_FOOTSTEP_STARTS = HK_FOOTSTEP_STARTS.saturating_add(1);
                }
            }
            None => play(7),
        }
    }
}

/// Run sequences started on a surface clip from the scene's bank (`scene_sfx::footsteps`).
#[no_mangle]
pub static mut HK_SURFACE_FOOTSTEPS: u32 = 0;
static mut VOICE7_SURFACE: bool = false;
/// Pause/dialogue entry must stop the current sequence even when simulation
/// ticks are suspended. Preserve falling duration across that suspension.
pub fn stop_footsteps() {
    Voice::release(1 << VOICES[7]);
    unsafe {
        MOVEMENT.stop_run();
    }
}

/// Scene/respawn/Reset session: discard the previous location's fall duration.
pub fn reset_movement() {
    stop_footsteps();
    unsafe {
        MOVEMENT = movement::State::new();
    }
}
