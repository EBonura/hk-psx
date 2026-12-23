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
/// SPU RAM as the uploads leave it.
static SPU: std::sync::Mutex<Vec<u8>> = std::sync::Mutex::new(Vec::new());
pub fn upload_adpcm(at: SpuAddr, bytes: &[u8]) -> Result<(), ()> {
    let mut ram = SPU.lock().unwrap();
    ram.resize(512 * 1024, 0);
    ram[at.0 as usize..at.0 as usize + bytes.len()].copy_from_slice(bytes);
    Ok(())
}
/// `hit_fx::Death`, the one hit_fx type audio.rs names (the enemy death sound's pitch range).
mod hit_fx {
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub enum Death { Infected, Small, Large }
}
#[path = "../game/src/audio.rs"]
mod audio;
mod focus_audio {
    include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../data/focus-audio.rs"));
}
mod ambience {
    include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../data/ambience.rs"));
    pub fn forget(_: u32, _: u32) {}
}
/// The music FIFO a held fight read may fill (audio_stream.rs).
mod music {
    pub mod stream {
        pub const FIFO_SECTORS: usize = 44;
    }
    /// The FIFO's sectors a fight read may land in (0: the drive has no room for one), and the VBlank clock.
    pub static ROOM: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    pub static VBLANKS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    static mut FIFO: [u32; stream::FIFO_SECTORS * 512] = [0; stream::FIFO_SECTORS * 512];
    pub fn stage(most: usize) -> Option<(*mut u32, usize)> {
        match ROOM.load(std::sync::atomic::Ordering::Relaxed).min(most) {
            0 => None,
            n => Some(((&raw mut FIFO).cast(), n)),
        }
    }
    pub fn stage_back(most: usize) -> Option<(*mut u32, usize)> {
        stage(most)
    }
    pub fn vblanks() -> u32 {
        VBLANKS.load(std::sync::atomic::Ordering::Relaxed)
    }
}
mod input {
    pub fn checkpoint() {}
    pub fn poll_only() {}
}
mod camera {
    pub static mut HK_CAMERA_X: i32 = 0;
    pub static mut HK_CAMERA_Y: i32 = 0;
}
mod persist {
    use std::sync::atomic::{AtomicUsize, Ordering};
    pub enum Kind { Grub }
    pub static GRUBS: AtomicUsize = AtomicUsize::new(0);
    pub fn count(_: Kind) -> usize { GRUBS.load(Ordering::Relaxed) }
}
mod world {
    pub fn intersects(a: [i32; 4], b: [i32; 4]) -> bool {
        a[0] <= b[2] && a[2] >= b[0] && a[1] <= b[3] && a[3] >= b[1]
    }
}
#[path = "../game/src/scene_sfx.rs"]
mod scene_sfx;
use scene_sfx::*;

#[test]
fn great_door_hit_uses_both_real_clips_at_their_own_pitch_on_one_voice() {
    let _guard = AUDIO.lock().unwrap();
    audio::init();
    let bank = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../data/scene-sfx/scene_0.adpcm")).unwrap();
    let row = bank.chunks_exact(12).take(BANKS[0].2 as usize).find(|r| {
        Sfx::from(r[0]) | Sfx::from(r[1] >> 1) << 8 == BREAKABLE_WALL_HIT_2
    }).expect("the second hit is absent from King's Pass");
    let second = (u32::from(u16::from_le_bytes([row[2], row[3]])) * 8,
                  u32::from(u16::from_le_bytes([row[8], row[9]])));
    let first = (audio::SAMPLES[0].0, audio::SAMPLES[0].1);
    assert_ne!(first.0, second.0);
    upload(0, &bank);
    take();
    CONFIG.with(|log| log.borrow_mut().clear());
    for _ in 0..256 {
        great_door_hit();
        assert_eq!(take(), [Event::Off(15), Event::On(15)]);
    }
    let rows = CONFIG.with(|log| std::mem::take(&mut *log.borrow_mut()));
    assert_eq!(rows.len(), 256);
    for &(voice, address, rate, pitch) in &rows {
        assert_eq!(voice, 15);
        assert!([(first), second].contains(&(address, rate)));
        let bound = |k:f64| (rate as f64 * 4096.0 * k / 44100.0).round() as u16;
        assert!((bound(0.85)..=bound(1.15)).contains(&pitch));
    }
    let count = rows.iter().filter(|row| row.1 == second.0).count();
    assert!((80..=176).contains(&count));
    assert_eq!(unsafe {audio::HK_GREAT_DOOR_HIT_SFX}, 256);
    invalidate();
    for _ in 0..16 {
        great_door_hit();
    }
    CONFIG.with(|log| assert!(log.borrow().iter().all(|row| row.1 == first.0)));
    take();
    leave();
}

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
    // A pool full of different boss sounds. The oldest equal
    // priority voice can yield. Ordinary World events must still wait
    // (under repeats of one clip they need not: voice_pool.rs).
    for i in 0..audio::POOL_VOICES.len() as u32 {
        audio::pool_play(audio::Weight::Boss, (0x1000 + i * 0x400, 11025, 1000), None, 1024).unwrap();
        audio::movement_tick(true, true, false, false, || None);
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

/// A head hit before the fight rows have landed (a slow drive, or the song already holding it) cries with the
/// resident first variant: never a miss. The second variant is a fight row here, as in Crossroads_10.
#[test]
fn a_head_hit_cries_with_the_resident_variant_until_the_fight_rows_land() {
    let _guard = AUDIO.lock().unwrap();
    let (scene, mut bytes) = chunk_with_loops();
    for (i, event) in [FALSE_KNIGHT_HEAD_HIT_1, FALSE_KNIGHT_HEAD_HIT_2].into_iter().enumerate() {
        bytes[i * 12] = event as u8;
        bytes[i * 12 + 1] = ((event >> 8) << 1) as u8 | i as u8;
    }
    audio::init();
    upload(scene, &bytes);
    let missed = unsafe { HK_SCENE_SFX_MISSED };
    CONFIG.with(|log| log.borrow_mut().clear());
    // Idle (the fight has not begun), then reading (asked for, nothing landed yet).
    for reading in [false, true] {
        if reading {
            set_chunk_lba(1);
            fight_begin(false);
            assert!(fight_wanted());
        }
        for _ in 0..32 {
            false_knight_head_hit();
            for _ in 0..8 {
                audio::movement_tick(true, true, false, false, || None);
            }
        }
    }
    let rows = CONFIG.with(|log| log.take());
    let now = unsafe { HK_SCENE_SFX_MISSED };
    fight_end();
    invalidate();
    audio::init();
    drop(_guard);
    assert_eq!(now, missed);
    assert_eq!(rows.len(), 64);
    assert!(rows.iter().all(|r| r.1 == 0x1000), "{rows:?}");
}

/// The False Knight's room as cooked: its chunk (data/scene-sfx, beside the data/scene_sfx.rs these tests are built
/// on) and its rows as (event, SPU address, chunk offset, bytes, fight row).
const FK_SCENE: usize = 11;
const FK_LBA: u32 = 1000;
fn fk_chunk() -> (Vec<u8>, Vec<(Sfx, usize, usize, usize, bool)>) {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../data/scene-sfx/scene_11.adpcm");
    let chunk = std::fs::read(path).expect("the cooked Crossroads_10 chunk");
    assert_eq!(chunk.len(), BANKS[FK_SCENE].0 as usize);
    let half = |at: usize| u16::from_le_bytes([chunk[at], chunk[at + 1]]) as usize;
    let rows = (0..BANKS[FK_SCENE].2 as usize)
        .map(|i| i * 12)
        .map(|at| {
            let event = Sfx::from(chunk[at]) | Sfx::from(chunk[at + 1] >> 1) << 8;
            (event, half(at + 2) * 8, half(at + 4) * 16, half(at + 6) * 16, chunk[at + 1] & 1 != 0)
        })
        .collect();
    (chunk, rows)
}
/// The rows whose bytes the fight takes: bank rows a fight row lies over.
fn lenders(rows: &[(Sfx, usize, usize, usize, bool)]) -> Vec<(Sfx, usize, usize, usize, bool)> {
    let over = |a: &(Sfx, usize, usize, usize, bool), b: &(Sfx, usize, usize, usize, bool)| a.1 < b.1 + b.3 && b.1 < a.1 + a.3;
    rows.iter().filter(|r| !r.4 && rows.iter().any(|f| f.4 && over(r, f))).copied().collect()
}
/// Whether SPU RAM holds `row`'s own clip.
fn in_spu(chunk: &[u8], row: &(Sfx, usize, usize, usize, bool)) -> bool {
    SPU.lock().unwrap()[row.1..row.1 + row.3] == chunk[row.2..row.2 + row.3]
}
/// The drive, idle: one piece of the read the fight wants, if the FIFO has room. `spoil` flips the piece's byte at
/// the head of the fight rows' clips (a bad sector).
fn serve(chunk: &[u8], spoil: bool) -> bool {
    if !fight_wanted() {
        return false;
    }
    let Some((stage, room)) = fight_stage() else { return false };
    let (sectors, lba) = fight_piece(stage, room);
    let first = fk_chunk().1.iter().filter(|r| r.4).map(|r| r.2).min().unwrap();
    land(chunk, stage, sectors, lba, spoil.then_some(first));
    true
}
/// A piece lands; `spoil` is the chunk byte that comes off the disc wrong, if the piece holds it.
fn land(chunk: &[u8], stage: *mut u32, sectors: usize, lba: u32, spoil: Option<usize>) {
    let at = (lba - FK_LBA) as usize * 2048;
    let mut piece = vec![0u8; sectors * 2048];
    let n = piece.len().min(chunk.len() - at);
    piece[..n].copy_from_slice(&chunk[at..at + n]);
    if let Some(byte) = spoil.filter(|b| (at..at + n).contains(b)) {
        piece[byte - at] ^= 0x40;
    }
    unsafe { std::ptr::copy_nonoverlapping(piece.as_ptr(), stage.cast::<u8>(), piece.len()) };
    fight_done(true);
}
fn clock(to: u32) {
    music::VBLANKS.store(to, std::sync::atomic::Ordering::Relaxed);
}
/// Long enough for any clip to have sounded out.
fn later() -> u32 {
    let now = music::vblanks() + 100_000;
    clock(now);
    now
}
fn room(sectors: usize) {
    music::ROOM.store(sectors, std::sync::atomic::Ordering::Relaxed);
}
/// The address the last pool play keyed, if any since the log was cleared.
fn keyed() -> Vec<u32> {
    CONFIG.with(|log| log.take()).iter().map(|r| r.1).collect()
}
/// `event` asked for with every pool voice free: the addresses it keyed.
fn sound(event: Sfx) -> Vec<u32> {
    for _ in 0..1200 {
        audio::movement_tick(true, true, false, false, || None);
    }
    keyed();
    play(event);
    keyed()
}
fn state() -> u32 {
    unsafe { HK_SCENE_SFX_FIGHT[0] }
}
/// Enter the room: the bank goes up from its chunk, every bank row with its own bytes.
fn enter(chunk: &[u8], rows: &[(Sfx, usize, usize, usize, bool)]) {
    audio::init();
    upload(FK_SCENE, chunk);
    set_chunk_lba(FK_LBA);
    room(44);
    later();
    keyed();
    assert!(rows.iter().filter(|r| !r.4 && r.3 != 0).all(|r| in_spu(chunk, r)));
}
/// The fight from the landing to the rows being up, the clock at `now`.
fn fight_up(chunk: &[u8]) {
    room(44);
    fight_begin(true);
    while serve(chunk, false) {}
    assert_eq!(state(), 3, "held");
    fight_go();
    later();
    tick();
    assert_eq!(state(), 2, "joined");
}
fn leave() {
    fight_end();
    invalidate();
    audio::init();
}

/// The whole of it: the lenders sound until the rows go up, cannot sound while their bytes are away, and after
/// his death each has its own bytes back, checked, before it can sound again; one asked for meanwhile sounds then.
#[test]
fn lent_clips_never_play_other_bytes_and_come_back_after_the_fight() {
    let _guard = AUDIO.lock().unwrap();
    let (chunk, rows) = fk_chunk();
    let lent = lenders(&rows);
    let names: Vec<Sfx> = lent.iter().map(|r| r.0).collect();
    assert_eq!(names.len(), 5, "{names:?}");
    for e in [FALSE_KNIGHT_CEILING_BREAK, GATE_SLAM, CHEST_OPEN, SECRET_DISCOVERED, SHINY_ITEM_PICKUP] {
        assert!(names.contains(&e));
    }
    let row = |e: Sfx| *rows.iter().find(|r| r.0 == e).unwrap();
    // During the attack the new barrel clip borrows only the City Crest slot.
    let (crest, barrel) = (row(SHINY_ITEM_PICKUP), row(WAGON_DEATH));
    assert!(!crest.4 && barrel.4);
    assert_eq!(barrel.1, crest.1);
    assert!(barrel.3 > 0 && barrel.3 <= crest.3);
    enter(&chunk, &rows);
    // The held read lands and waits: nothing is written, every lender still plays its own clip.
    fight_begin(true);
    while serve(&chunk, false) {}
    assert_eq!(state(), 3);
    for r in &lent {
        assert!(in_spu(&chunk, r));
        assert_eq!(sound(r.0), [r.1 as u32]);
    }
    // They sound out, then the rows go up over them.
    fight_go();
    later();
    tick();
    assert_eq!(state(), 2);
    assert!(rows.iter().filter(|r| r.4).all(|r| in_spu(&chunk, r)), "every fight row's clip is up");
    let missed = unsafe { HK_SCENE_SFX_MISSED };
    for r in &lent {
        assert!(!in_spu(&chunk, r));
        assert!(resident(r.0));
        play(r.0);
        play_shared(r.0);
        assert_eq!(keyed(), [0u32; 0], "a lent row keyed on another clip's bytes");
    }
    assert_eq!(unsafe { HK_SCENE_SFX_MISSED }, missed + 2 * lent.len() as u32, "each refusal is counted");
    // The other rows of the bank are untouched and play.
    for r in rows.iter().filter(|r| !r.4 && r.3 != 0 && !names.contains(&r.0)) {
        assert!(in_spu(&chunk, r), "{}", r.0);
    }
    // His death: the read-back, two sectors at a time. A lender asked for meanwhile waits for its bytes.
    fight_end();
    assert_eq!(state(), 4);
    room(2);
    assert!(serve(&chunk, false));
    play(CHEST_OPEN);
    assert_eq!(keyed(), [0u32; 0]);
    let mut pieces = 1;
    while serve(&chunk, false) {
        pieces += 1;
        if state() == 4 {
            play(GATE_SLAM);
            play_shared(SECRET_DISCOVERED);
            assert_eq!(keyed(), [0u32; 0], "keyed during the read-back");
        }
    }
    assert!(pieces > 2);
    assert_eq!(state(), 0);
    for r in &lent {
        assert!(in_spu(&chunk, r), "{} is not back", r.0);
    }
    // What was asked for last during the read-back sounds as it ends, on its own bytes.
    assert_eq!(keyed(), [row(GATE_SLAM).1 as u32]);
    for r in &lent {
        assert_eq!(sound(r.0), [r.1 as u32]);
    }
    // Nothing asked for during the fight itself is kept to sound at his death.
    fight_up(&chunk);
    play(CHEST_OPEN);
    fight_end();
    while serve(&chunk, false) {}
    assert_eq!((state(), keyed()), (0, vec![]));
    leave();
}

/// The rows wait for a lender's clip that still sounds: the gate's slam is 177 ticks long and the first jump comes
/// 178 simulation ticks after it, which a slow frame can bring four or five VBlanks early.
#[test]
fn the_fight_rows_wait_until_the_lenders_have_sounded_out() {
    let _guard = AUDIO.lock().unwrap();
    let (chunk, rows) = fk_chunk();
    let slam = *rows.iter().find(|r| r.0 == GATE_SLAM).unwrap();
    enter(&chunk, &rows);
    let t = later();
    play(GATE_SLAM);
    let ticks = audio::clip_ticks(slam.3 as u32, 149);
    assert!((170..=180).contains(&ticks), "{ticks}");
    fight_begin(true);
    while serve(&chunk, false) {}
    fight_go();
    for now in t + 1..t + 177 {
        clock(now);
        tick();
        assert_eq!(state(), 3, "up at {now} with the slam still sounding");
        assert!(in_spu(&chunk, &slam));
    }
    clock(t + 179);
    tick();
    assert_eq!(state(), 2);
    assert!(!in_spu(&chunk, &slam));
    leave();
}

/// A slow read: `fight_go` before the held rows have landed. They go up when they have, not before.
#[test]
fn a_first_jump_before_the_read_lands_raises_the_rows_when_it_does() {
    let _guard = AUDIO.lock().unwrap();
    let (chunk, rows) = fk_chunk();
    let lent = lenders(&rows);
    enter(&chunk, &rows);
    fight_begin(true);
    room(0);
    assert!(!serve(&chunk, false));
    fight_go();
    tick();
    assert_eq!(state(), 1);
    assert!(lent.iter().all(|r| in_spu(&chunk, r)));
    room(44);
    while serve(&chunk, false) {}
    tick();
    assert_eq!(state(), 2);
    assert!(rows.iter().filter(|r| r.4).all(|r| in_spu(&chunk, r)));
    leave();
}

/// A piece that fails its checksum is read again, both ways: the fight rows do not join on it, and the lent rows
/// stay hidden until a read-back holds.
#[test]
fn a_failed_checksum_reads_again_and_shows_nothing_meanwhile() {
    let _guard = AUDIO.lock().unwrap();
    let (chunk, rows) = fk_chunk();
    let lent = lenders(&rows);
    enter(&chunk, &rows);
    fight_begin(true);
    assert!(serve(&chunk, true));
    assert_eq!(state(), 1, "a spoiled read is not held");
    fight_go();
    tick();
    assert!(lent.iter().all(|r| in_spu(&chunk, r)), "nothing went up from a spoiled read");
    while serve(&chunk, false) {}
    tick();
    assert_eq!(state(), 2);
    assert!(rows.iter().filter(|r| r.4).all(|r| in_spu(&chunk, r)));
    fight_end();
    room(2);
    // The read-back's last piece is spoiled: the whole span is read again.
    let mut spoiled = 0;
    for pass in 0..2 {
        loop {
            let hi = FIGHT_LENT.iter().find(|f| f.0 as usize == FK_SCENE).unwrap().2 as usize * 16;
            let last = !fight_wanted() || {
                let Some((stage, n)) = fight_stage() else { panic!() };
                let (sectors, lba) = fight_piece(stage, n);
                let ends = (lba - FK_LBA) as usize * 2048 + sectors * 2048 >= hi;
                land(&chunk, stage, sectors, lba, (pass == 0 && ends).then_some(hi - 1));
                spoiled += (pass == 0 && ends) as u32;
                ends
            };
            if last {
                break;
            }
        }
        if pass == 0 {
            assert_eq!(state(), 4, "shown on a failed checksum");
            for r in &lent {
                play(r.0);
            }
            assert_eq!(keyed().len(), 0);
        }
    }
    assert_eq!((spoiled, state()), (1, 0));
    keyed();
    for r in &lent {
        assert!(in_spu(&chunk, r));
        assert_eq!(sound(r.0), [r.1 as u32]);
    }
    leave();
}

/// He dies, or the Knight does, at every point of it; the room is left and entered again (a death, the bench).
/// However it ends, the next entry has every row on its own bytes and the fight runs again whole.
#[test]
fn a_fight_cut_short_anywhere_leaves_every_clip_whole_on_the_way_back() {
    let _guard = AUDIO.lock().unwrap();
    let (chunk, rows) = fk_chunk();
    let lent = lenders(&rows);
    for cut in 0..6 {
        enter(&chunk, &rows);
        fight_begin(true);
        // A read still in flight when the cut comes lands after it.
        let mut flying = None;
        match cut {
            // His death before the held read lands: nothing was lent.
            0 => {
                let (stage, n) = fight_stage().unwrap();
                let (sectors, lba) = fight_piece(stage, n);
                fight_end();
                assert_eq!(state(), 0);
                land(&chunk, stage, sectors, lba, None);
                tick();
                assert_eq!(state(), 0);
                for r in &lent {
                    assert!(in_spu(&chunk, r));
                    assert_eq!(sound(r.0), [r.1 as u32]);
                }
            }
            // His death with the rows held and not yet up.
            1 => {
                while serve(&chunk, false) {}
                fight_end();
                tick();
                assert_eq!(state(), 0);
                assert!(lent.iter().all(|r| in_spu(&chunk, r)));
            }
            // The Knight's death with the read in flight, with the rows held, and with them up.
            2 => {
                let (stage, n) = fight_stage().unwrap();
                let (sectors, lba) = fight_piece(stage, n);
                flying = Some((stage, sectors, lba));
            }
            3 => while serve(&chunk, false) {},
            4 => {
                while serve(&chunk, false) {}
                fight_go();
                later();
                tick();
                assert_eq!(state(), 2);
            }
            // The room left during the read-back, a piece in flight.
            _ => {
                while serve(&chunk, false) {}
                fight_go();
                later();
                tick();
                fight_end();
                room(2);
                assert!(serve(&chunk, false));
                let (stage, n) = fight_stage().unwrap();
                let (sectors, lba) = fight_piece(stage, n);
                flying = Some((stage, sectors, lba));
            }
        }
        // Out (the bank is dropped at the gate) and in again.
        invalidate();
        enter(&chunk, &rows);
        if let Some((stage, sectors, lba)) = flying {
            land(&chunk, stage, sectors, lba, None);
        }
        tick();
        assert_eq!(state() == 0 || cut >= 2, true);
        for r in rows.iter().filter(|r| !r.4 && r.3 != 0) {
            assert!(in_spu(&chunk, r), "cut {cut}: {} lost its bytes", r.0);
        }
        for r in &lent {
            assert_eq!(sound(r.0), [r.1 as u32], "cut {cut}");
        }
        // And the fight again, to its end.
        fight_up(&chunk);
        fight_end();
        room(2);
        while serve(&chunk, false) {}
        assert_eq!(state(), 0, "cut {cut}");
        assert!(lent.iter().all(|r| in_spu(&chunk, r)), "cut {cut}");
        leave();
    }
}

#[test]
fn grubs_and_the_lonely_king_never_share_live_spu_addresses() {
    let _guard = AUDIO.lock().unwrap();
    audio::init();
    let bank = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../data/scene-sfx/scene_30.adpcm")).unwrap();
    for count in [0, 1, 10, 0] {
        persist::GRUBS.store(count, std::sync::atomic::Ordering::Relaxed);
        upload(30, &bank);
        assert_eq!(resident(GRUB_KING_CRY), count == 0);
        for e in GRUB_IDLE_01..=GRUB_WAVE_05 {
            assert_eq!(resident(e), count != 0);
        }
        assert!(resident(GRUB_KING_CHEER_01));
        let mut live = Vec::new();
        for row in bank.chunks_exact(12).take(BANKS[30].2 as usize) {
            let event = Sfx::from(row[0]) | Sfx::from(row[1] >> 1) << 8;
            if !resident(event) {
                continue;
            }
            let half = |i| usize::from(u16::from_le_bytes([row[i], row[i + 1]]));
            let (a, offset, len) = (half(2) * 8, half(4) * 16, half(6) * 16);
            assert!(live.iter().all(|&(lo, hi)| a >= hi || a + len <= lo));
            live.push((a, a + len));
            let mut expected = bank[offset..offset + len].to_vec();
            if event == GRUB_KING_CRY {
                expected[1] = 4;
                expected[len - 31] = 3;
            }
            assert_eq!(&SPU.lock().unwrap()[a..a + len], &expected, "scene 30 event {event}");
        }
    }
}

#[test]
fn gulka_bounce_clips_and_acid_splash_reach_distinct_voices() {
    let _guard = AUDIO.lock().unwrap();
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../data");
    for scene in [69, 73, 80] {
        invalidate();
        audio::init();
        let bank = std::fs::read(dir.join(format!("scene-sfx/scene_{scene}.adpcm"))).unwrap();
        upload(scene, &bank);
        take();
        CONFIG.with(|log| log.borrow_mut().clear());
        for event in [MUSHROOM_WALK_THROUGH_1, MUSHROOM_WALK_THROUGH_2] {
            play_at_pitch(event, [0; 2], 3277, 4096);
        }
        if scene != 80 {
            play_at(ACID_SPLASH, [0; 2]);
        }
        let rows = CONFIG.with(|log| std::mem::take(&mut *log.borrow_mut()));
        let events = take();
        assert_eq!(rows.len(), if scene == 80 { 2 } else { 3 });
        for (i, &(voice, address, rate, pitch)) in rows.iter().enumerate() {
            assert!(events.contains(&Event::On(voice)));
            assert!(!rows[..i].iter().any(|r| r.1 == address || r.0 == voice));
            assert_eq!(rate, 11025);
            if i < 2 {
                assert!((819..=1024).contains(&pitch));
            } else {
                assert_eq!(pitch, 1024);
            }
        }
    }
    invalidate();
}

#[test]
fn gulka_stops_only_its_own_spurt_after_the_pop() {
    let _guard = AUDIO.lock().unwrap();
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../data");
    for scene in [69, 73, 80] {
        invalidate();
        audio::init();
        let bank = std::fs::read(dir.join(format!("scene-sfx/scene_{scene}.adpcm"))).unwrap();
        upload(scene, &bank);
        take();
        CONFIG.with(|log| log.borrow_mut().clear());
        let first = start_spurt([0; 2]);
        let second = start_spurt([0; 2]);
        assert!(first[0] >= 0 && second[0] >= 0 && first[0] != second[0]);
        play_at(FUNGUS_BALLOON_DEATH_FINAL_POP, [0; 2]);
        let rows = CONFIG.with(|log| std::mem::take(&mut *log.borrow_mut()));
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].1, rows[1].1);
        assert_ne!(rows[1].1, rows[2].1);
        assert!(rows.iter().all(|row| (row.2, row.3) == (11025, 1024)));
        assert!(take().contains(&Event::On(rows[2].0)));
        stop_spurt(first);
        assert_eq!(take(), [Event::Off(rows[0].0)]);
        // Fill the pool and replace the remaining hiss with a higher-priority
        // sound before its owner finishes. Stale claims cannot silence it.
        for i in 0..audio::POOL_VOICES.len() as u32 {
            audio::pool_play(audio::Weight::Boss, (0x1000 + i * 0x400, 11025, 1000), None, 1024).unwrap();
        }
        take();
        stop_spurt(second);
        assert!(take().is_empty());
        assert_eq!(start_spurt([0; 2]), [-1, 0]);
    }
    invalidate();
}

/// Booting from a save in a room does not inherit a neighbour's spell bank.
/// Exercise the guest's actual lookup and key-on against each cooked chunk.
#[test]
fn shell_impact_on_cold_entry_preserves_the_unplayed_start_tail() {
    let _guard = AUDIO.lock().unwrap();
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../data");
    let world = std::fs::read(dir.join("world-sfx.adpcm")).unwrap();
    let mut sample = None;
    const LOAN: usize = 375600;
    const BYTES: usize = 3648;
    for (scene, &(_, _, _, flags)) in BANKS.iter().enumerate() {
        audio::init();
        invalidate();
        overwritten(0, 512 * 1024);
        SPU.lock().unwrap().fill(0);
        audio::upload_world(&world);
        let tail = SPU.lock().unwrap()[LOAN + 7248..388160].to_vec();
        let bank = std::fs::read(dir.join(format!("scene-sfx/scene_{scene}.adpcm"))).unwrap();
        upload(scene, &bank);
        take();
        CONFIG.with(|log| log.borrow_mut().clear());
        play(HERO_BLOCKER_CHARM_BLOCK);
        let rows = CONFIG.with(|log| std::mem::take(&mut *log.borrow_mut()));
        assert_eq!(rows.len(), 1, "scene {scene}");
        let (voice, address, rate, pitch) = rows[0];
        assert!(take().contains(&Event::On(voice)), "scene {scene}");
        assert_eq!((rate, pitch), (8000, 743));
        let at = address as usize;
        assert_eq!(at == LOAN, flags & SPELL_CARRIED == 0, "scene {scene}");
        let ram = SPU.lock().unwrap();
        if scene == 44 {
            // The Mound waits for the full startGame sample. Its long
            // pickup clip can use the rest of the loan, never the Cocoon.
            assert_ne!(ram[LOAN + 7248..388160], tail);
            assert_eq!(&ram[388160..395600], &world[388160-336848..]);
        } else {
            assert_eq!(ram[LOAN + 7248..388160], tail, "scene {scene}");
        }
        let clip = &ram[at..at + BYTES];
        assert!(clip.iter().any(|&b| b != 0));
        assert!(sample.get_or_insert_with(|| clip.to_vec()).as_slice() == clip, "scene {scene}");
        drop(ram);
        for transition in [BLOCKER_CLOSE, BLOCKER_OPEN] {
            play_random_pitch(transition, 4096, 615);
            let rows = CONFIG.with(|log| std::mem::take(&mut *log.borrow_mut()));
            assert_eq!(rows.len(), 1, "scene {scene}");
            let (voice, address, _, _) = rows[0];
            assert!(take().contains(&Event::On(voice)), "scene {scene}");
            let at = address as usize;
            assert!(SPU.lock().unwrap()[at..at + 128].iter().any(|&v| v != 0));
        }
        if scene == 44 {
            for (clip, start, hz) in [(SPELL_PICKUP_PICKUP, 379248, 3300), (SPELL_PICKUP_FINAL_BOOM, 46608, 4100)] {
                play(clip);
                let rows = CONFIG.with(|log| std::mem::take(&mut *log.borrow_mut()));
                assert_eq!(rows.len(), 1);
                let (voice, address, rate, _) = rows[0];
                assert_eq!((address, rate), (start, hz));
                assert!(take().contains(&Event::On(voice)));
            }
            // The False Knight's two clips, which the always-loaded bank gives over to the Shade's.
            let original = &std::fs::read(dir.join("boss_sfx.adpcm")).unwrap()[..];
            assert_eq!(original.len(), 54096 - 46608);
            assert_ne!(&SPU.lock().unwrap()[46608..54096], original);
            invalidate();
            let boss = std::fs::read(dir.join("scene-sfx/scene_11.adpcm")).unwrap();
            upload(11, &boss);
            assert_eq!(&SPU.lock().unwrap()[46608..54096], original);
        }
    }
    invalidate();
    overwritten(0, 512 * 1024);
}
