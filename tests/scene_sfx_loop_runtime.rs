//! The scene banks' one loop slot (game/src/scene_sfx.rs) over the actual audio module, with only the SPU replaced.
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
fn take() -> Vec<Event> {
    TRACE.with(|t| std::mem::take(&mut *t.borrow_mut()))
}
impl Voice {
    pub fn new(index: u8) -> Self {
        Self(index)
    }
    pub fn configure_sample(self, _: SpuAddr, _: u32, _: Volume, _: Adsr) {}
    pub fn set_volume(self, _: Volume, _: Volume) {}
    pub fn set_pitch(self, _: Pitch) {}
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
