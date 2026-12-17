//! The scene banks' loop slot and one-shots over the actual audio module, with the SPU replaced.
//! Every looping source (Myla's hum, a Husk Guard's run, Hornet's run) offers itself each frame and `frame_loops` keys
//! the loudest; a source may stop only its own loop: a stop for another event leaves the slot and its voice alone, and
//! a frame with no offer ends the loop. Built on the cooked data/scene_sfx.rs (its BANKS and event numbers); the rows
//! at the chunk head are written here, since the chunks themselves are on the disc.
extern crate self as psx_spu;
use std::cell::RefCell;

#[derive(Clone, Copy)]
pub struct Volume(pub i16);
#[derive(Clone, Copy)]
pub struct SpuAddr(u32);
impl SpuAddr {
    pub fn new(value: u32) -> Self {
        Self(value)
    }
}
pub struct Pitch(u16);
impl Pitch {
    pub fn raw(value: u16) -> Self {
        Self(value)
    }
}
pub struct Adsr;
impl Adsr {
    pub fn sample_one_shot() -> Self {
        Self
    }
}
pub struct Voice(u8);
#[derive(Clone, Copy, Debug, PartialEq)]
enum Event {
    On(u8),
    Off(u8),
}
thread_local! { static TRACE: RefCell<Vec<Event>> = RefCell::new(Vec::new()); }
// The production audio modules have one SPU and one process-wide bank.
static AUDIO: std::sync::Mutex<()> = std::sync::Mutex::new(());
thread_local! {
    static CONFIG: RefCell<Vec<(u8, u32, u32, u16)>> = const { RefCell::new(Vec::new()) };
}
fn take() -> Vec<Event> {
    TRACE.with(|t| std::mem::take(&mut *t.borrow_mut()))
}
impl Voice {
    pub fn new(index: u8) -> Self {
        Self(index)
    }
    pub fn configure_sample(self, addr: SpuAddr, rate: u32, _: Volume, _: Adsr) {
        CONFIG.with(|log| log.borrow_mut().push((self.0, addr.0, rate, 0)));
    }
    pub fn set_volume(self, _: Volume, _: Volume) {}
    pub fn set_pitch(self, pitch: Pitch) {
        CONFIG.with(|log| {
            if let Some(row) = log.borrow_mut().iter_mut().rev().find(|row| row.0 == self.0) {
                row.3 = pitch.0;
            }
        });
    }
    pub fn release(mask: u32) {
        TRACE.with(|t| t.borrow_mut().push(Event::Off(mask.trailing_zeros() as u8)));
    }
    pub fn start(mask: u32) {
        TRACE.with(|t| t.borrow_mut().push(Event::On(mask.trailing_zeros() as u8)));
    }
}
pub fn init() {}
pub fn upload_adpcm(_: SpuAddr, _: &[u8]) -> Result<(), ()> {
    Ok(())
}
/// `hit_fx::Death`, the one hit_fx type audio.rs names (the enemy death sound's pitch range).
mod hit_fx {
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub enum Death { Infected, Small, Large }
}
#[path = "../game/src/audio.rs"]
mod audio;
mod ambience {
    include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../data/ambience.rs"));
    pub fn forget(_: u32, _: u32) {}
}
mod input {
    pub fn checkpoint() {}
    pub fn poll_only() {}
}
mod camera {
    pub static mut HK_CAMERA_X: i32 = 0;
    pub static mut HK_CAMERA_Y: i32 = 0;
}
#[path = "../game/src/scene_sfx.rs"]
mod scene_sfx;
use scene_sfx::*;

/// The looping sources that share the slot.
const LOOPS: [Sfx; 3] = [MINER_IDLE_HUM, ZOMBIE_GUARD_RUN_LOOP, HORNET_RUN_LOOP];
/// A row of no event (past the catalogue), with no clip.
const UNUSED: Sfx = EVENTS as Sfx;
/// Bytes of each loop's stand-in clip (silent ADPCM blocks).
const CLIP: usize = 1024;

/// A scene with no spell block whose chunk has room for a row and a clip per loop, and that chunk: `LOOPS`' rows first
/// at its head (`read_rows`: the event's low byte, its high bits above a clear fight bit, then SPU address / 8, chunk offset / 16, bytes / 16, rate, pitch), every
/// other row empty.
fn chunk_with_loops() -> (usize, Vec<u8>) {
    let scene = (0..BANKS.len())
        .find(|&s| {
            let (size, _, rows, spells) = BANKS[s];
            let head = (rows as usize * 12 + 15) & !15;
            spells == 0 && rows as usize >= LOOPS.len() && head + LOOPS.len() * CLIP <= size as usize
        })
        .expect("no scene bank with room for the three loops");
    let (size, _, rows, _) = BANKS[scene];
    let head = (rows as usize * 12 + 15) & !15;
    let mut bytes = vec![0u8; size as usize];
    for i in 0..rows as usize {
        let (event, address, offset, len) = match LOOPS.get(i) {
            Some(&e) => (e, 0x1000 + (i * CLIP) as u32, (head + i * CLIP) as u32, CLIP as u32),
            None => (UNUSED, 0, 0, 0),
        };
        let at = i * 12;
        bytes[at] = event as u8;
        bytes[at + 1] = ((event >> 8) << 1) as u8;
        for (k, half) in [address / 8, offset / 16, len / 16, 11025, 0x1000].into_iter().enumerate() {
            bytes[at + 2 + 2 * k..at + 4 + 2 * k].copy_from_slice(&(half as u16).to_le_bytes());
        }
    }
    (scene, bytes)
}

/// Myla's hum is offered every frame in her scene; out of earshot it offers nothing.
const MYLA_FAR: Option<[i32; 2]> = Some([1000 << 16, 1000 << 16]);

#[test]
fn a_source_stops_only_its_own_loop() {
    let _guard = AUDIO.lock().unwrap();
    let (scene, bytes) = chunk_with_loops();
    upload(scene, &bytes);
    for &event in &LOOPS {
        take();
        loop_offer(event, 4096, 4096);
        frame_loops((0, 0), MYLA_FAR);
        let voice = match take().last() {
            Some(Event::On(v)) => *v,
            other => panic!("loop {event} did not key on: {other:?}"),
        };
        // Every other source's stop, as each runs while its own source is away, and Myla's hum out of earshot.
        loop_offer(event, 2048, 4096);
        for &other in LOOPS.iter().filter(|&&o| o != event) {
            loop_stop(other);
        }
        frame_loops((0, 0), MYLA_FAR);
        assert_eq!(take(), [], "another source's stop touched loop {event}, or it lost its voice");
        // The owner's stop keys off its own voice, and a second has nothing left to stop.
        loop_stop(event);
        assert_eq!(take(), [Event::Off(voice)], "the owner's stop keys off its own voice");
        loop_stop(event);
        assert_eq!(take(), [], "a second stop has nothing left to stop");
        // Offered again, then a frame with no offer: the loop ends.
        loop_offer(event, 4096, 4096);
        frame_loops((0, 0), MYLA_FAR);
        let voice = match take().last() {
            Some(Event::On(v)) => *v,
            other => panic!("loop {event} did not key on again: {other:?}"),
        };
        frame_loops((0, 0), MYLA_FAR);
        assert_eq!(take(), [Event::Off(voice)], "a frame with no offer ends loop {event}");
    }
}

#[test]
fn warrior_swords_play_all_five_variants_on_pool_voices_with_pitch_variation() {
    let _guard = AUDIO.lock().unwrap();
    audio::init();
    audio::upload(&vec![0; audio::BANK_BYTES]);
    let (scene, mut bytes) = chunk_with_loops();
    // Stand-in scene samples for 1 and 5. The other three are already
    // resident in the shared bank and must not key the player's nail voice.
    for (i, event) in [SWORD_1, SWORD_5].into_iter().enumerate() {
        bytes[i * 12] = event as u8;
        bytes[i * 12 + 1] = ((event >> 8) << 1) as u8;
    }
    upload(scene, &bytes);
    CONFIG.with(|log| log.borrow_mut().clear());
    warrior_sword([100 * 65536, 0]);
    CONFIG.with(|log| assert!(log.borrow().is_empty()));
    for _ in 0..128 {
        warrior_sword([0, 0]);
    }
    let rows = CONFIG.with(|log| log.take());
    assert_eq!(rows.len(), 128);
    for address in [0x1000, audio::EXTRA_SAMPLES[audio::NAIL_DOWN].0, audio::SAMPLES[3].0,
        audio::EXTRA_SAMPLES[audio::NAIL_ALT].0, 0x1000 + CLIP as u32] {
        let mut pitches = std::collections::BTreeSet::new();
        for &(voice, addr, rate, pitch) in &rows {
            assert!(audio::POOL_VOICES.contains(&voice));
            if address == addr {
                let base = if rate == 11025 { 4096 } else { 2048 };
                assert!((base * 3686 / 4096..=base * 4506 / 4096).contains(&u32::from(pitch)));
                pitches.insert(pitch);
            }
        }
        assert!(pitches.len() > 1, "address {address}, pitches {pitches:?}");
    }
    invalidate();
}

#[test]
fn false_knight_calls_have_the_same_claim_as_other_boss_sounds() {
    let _guard = AUDIO.lock().unwrap();
    let (scene, mut bytes) = chunk_with_loops();
    // Put both Voice tables on one resident row each, as in Crossroads_10.
    for (i, event) in [FALSE_KNIGHT_HEAD_HIT_1, FALSE_KNIGHT_ATTACK_1].into_iter().enumerate() {
        bytes[i * 12] = event as u8;
        bytes[i * 12 + 1] = ((event >> 8) << 1) as u8;
    }
    audio::init();
    upload(scene, &bytes);
    // A full pool during the repeated arena slams. The oldest equal
    // priority voice can yield. Ordinary World events must still wait.
    for _ in audio::POOL_VOICES {
        audio::pool_play(audio::Weight::Boss, (0x1000, 11025, 1000), None, 1024).unwrap();
        audio::movement_tick(true, true, false, false);
    }
    assert!(audio::pool_play(audio::Weight::World, (0x1000, 11025, 1000), None, 1024).is_none());
    take();
    false_knight_attack();
    false_knight_head_hit();
    let keyed: Vec<_> = take().into_iter().filter_map(|v| match v {
        Event::On(i) => Some(i),
        _ => None,
    }).collect();
    let (drops, cuts) = unsafe { (audio::HK_POOL_DROPS, audio::HK_POOL_CUTS) };
    audio::init();
    drop(_guard);
    assert_eq!(keyed, &audio::POOL_VOICES[..2]);
    assert_eq!((drops,cuts),(1,2));
}
