//! The scene banks' one loop slot (game/src/scene_sfx.rs) over the actual audio module, with only the SPU replaced.
//! Every looping source (Myla's hum, a Husk Guard's run, Hornet's run) shares that slot, so a source may stop only its
//! own loop: a stop for another event leaves the slot and its voice alone. Built on the cooked data/scene_sfx.rs.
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
#[path = "../game/src/audio.rs"]
mod audio;
mod ambience {
    include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../data/ambience.rs"));
    pub fn forget(_: u32, _: u32) {}
}
mod input {
    pub fn checkpoint() {}
}
mod camera {
    pub static mut HK_CAMERA_X: i32 = 0;
    pub static mut HK_CAMERA_Y: i32 = 0;
}
#[path = "../game/src/scene_sfx.rs"]
mod scene_sfx;
use scene_sfx::*;

#[repr(align(4))]
struct Chunk([u8; 1 << 18]);
static CHUNK: Chunk = Chunk([0; 1 << 18]);

/// The first scene whose bank holds `event`.
fn scene_with(event: u8) -> Option<usize> {
    (0..BANKS.len()).find(|&s| {
        let (_, _, first, count, _) = BANKS[s];
        ENTRIES[first as usize..first as usize + count as usize].iter().any(|e| e.0 == event)
    })
}

#[test]
fn a_source_stops_only_its_own_loop() {
    let loops = [MINER_IDLE_HUM, ZOMBIE_GUARD_RUN_LOOP, HORNET_RUN_LOOP];
    let mut checked = 0;
    for &event in &loops {
        let Some(scene) = scene_with(event) else { continue };
        let (size, ..) = BANKS[scene];
        upload(scene, &CHUNK.0[..size as usize]);
        take();
        loop_tick(event, 4096);
        let started = take();
        let voice = match started.last() {
            Some(Event::On(v)) => *v,
            other => panic!("loop {event} did not key on in scene {scene}: {other:?}"),
        };
        // Every other source's stop, as each runs while its own source is away (Myla's every frame in every scene).
        for &other in loops.iter().filter(|&&o| o != event) {
            loop_stop(other);
        }
        if event != MINER_IDLE_HUM {
            myla_hum((0, 0), None);
        }
        assert_eq!(take(), [], "another source's stop touched loop {event}");
        // Still the same claim: the next tick only moves its volume, no new key-on.
        loop_tick(event, 2048);
        assert_eq!(take(), [], "loop {event} lost its voice");
        loop_stop(event);
        assert_eq!(take(), [Event::Off(voice)], "the owner's stop keys off its own voice");
        loop_stop(event);
        assert_eq!(take(), [], "a second stop has nothing left to stop");
        checked += 1;
    }
    assert!(checked >= 2, "fewer than two looping sources cooked into any scene bank");
}
