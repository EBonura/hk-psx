//! Per-scene one-shot banks (host/scene_sfx.py), read with the scene at its gate.
//!
//! The resident banks hold what every scene can play. A sound only some scenes
//! need lives in its scene's bank: one pack chunk first in that scene's disc
//! group, so the gate load reads it on the way to the scene with no extra seek,
//! and `disc::admit_scenes` hands it here after the scene's ambience stems are
//! in. Each clip goes to the SPU address the cook placed it at, in bytes no stem
//! that can sound in this scene uses; a resident stem the bank overwrites is
//! forgotten (`ambience::forget`) so it reloads when a cue wants it again.
//!
//! Playback: `play(EVENT)` with the event constants below, on a voice of the shared
//! pool (`audio::pool_play`) at the event's weight (`weight`). An event the current scene's
//! bank does not hold (not cooked for this scene, or refused for room) is a
//! no-op, counted in `HK_SCENE_SFX_MISSED`, so a call site never has to know
//! which scenes carry which sounds.
//!
//! The spells' sounds (`HERO_QUAKE_SPELL_*`, `HERO_SCREAM_SPELL`) are one block
//! at one address (`SPELL_SPU`) that no bank holds: a carrying scene's chunk ends
//! with it and uploads it when it is not in SPU, and it stays playable until a
//! stem or a bank writes over it (`SPELL_READY`).
use crate::audio::{self, Claim, Weight};
use psx_fx::NrLcg;
use psx_spu::{self as spu, SpuAddr};
// `Sfx`: one file, so tests/npc_state_runtime.rs compiles npc_state.rs against the real type.
include!("scene_sfx_event.rs");
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../data/scene_sfx.rs"));
// The Mound uses this interval only in its own scene. Crossroads_10
// writes both original resident samples back before the boss can play.
const _: () = {
    assert!(audio::BOSS_SAMPLES[0].0 == 46608 && audio::BOSS_SAMPLES[0].1 == 5512);
    assert!(audio::BOSS_SAMPLES[1].0 == 50960 && audio::BOSS_SAMPLES[1].1 == 22050);
    assert!(audio::EXTRA_SAMPLES[0].0 == 54096);
};
// The pool's first voice is the one ambience leaves for the room sounds, and no pool voice is
// one ambience or the music keys.
const _: () = {
    let pool = audio::POOL_VOICES;
    assert!(pool[0] == crate::ambience::SCENE_SFX_VOICE);
    let mut i = 0;
    while i < pool.len() {
        assert!(pool[i] != crate::ambience::MUSIC_VOICE);
        let mut j = 0;
        while j < crate::ambience::AMBIENCE_POOL_VOICES.len() {
            assert!(pool[i] != crate::ambience::AMBIENCE_POOL_VOICES[j]);
            j += 1;
        }
        i += 1;
    }
};
const NONE: usize = usize::MAX;
/// Bytes of a clip sent to the SPU between pad checkpoints. The SPU port stalls the CPU on
/// every write, so a slice takes a good fraction of a frame; 1 KiB keeps a late slice
/// from carrying a poll over a VBlank (4 KiB did, in the first load of the False Knight
/// journey).
const UPLOAD_SLICE: usize = 1024;
static mut CURRENT: usize = NONE;
/// The looping event `loop_tick` keyed and the voice it holds; when a heavier sound takes the
/// voice, the next `loop_tick` starts the loop again on another.
static mut LOOPING: Option<(Sfx, Claim)> = None;
/// The voices this bank's sounds were last handed, one per pool voice: a new bank stops those
/// still sounding, since their clips' bytes are about to be overwritten.
static mut PLAYING: [Option<Claim>; audio::POOL_VOICES.len()] = [None; audio::POOL_VOICES.len()];
/// Plays per event, and plays asked for that the resident bank does not hold.
#[no_mangle]
pub static mut HK_SCENE_SFX: [u32; EVENTS] = [0; EVENTS];
#[no_mangle]
pub static mut HK_SCENE_SFX_MISSED: u32 = 0;
/// Banks uploaded, bytes uploaded, and the scene id (plus one) now resident.
#[no_mangle]
pub static mut HK_SCENE_SFX_LOADS: u32 = 0;
#[no_mangle]
pub static mut HK_SCENE_SFX_BYTES: u32 = 0;
#[no_mangle]
pub static mut HK_SCENE_SFX_SCENE: u32 = 0;

/// Whether Desolate Dive's and Howling Wraiths' sounds (`SPELL_ROWS`) are at `SPELL_SPU`: set when a
/// carrying scene's bank uploads them (`SPELL_CARRIED`), cleared when anything writes those bytes.
static mut SPELL_READY: bool = false;

/// An entry row as cooked: (event, SPU address / 8, chunk offset / 16, bytes / 16, rate, pitch register).
type Packed = (Sfx, u16, u16, u16, u16, u16);
/// The resident scene's rows, read off the head of its chunk at `upload` (the cook puts them there, so only one
/// scene's rows are ever in RAM), and how many there are.
static mut ROWS: [Packed; MAX_ROWS] = [(0, 0, 0, 0, 0, 0); MAX_ROWS];
static mut ROW_COUNT: usize = 0;
/// The resident bank's rows: empty unless one is resident (`CURRENT`).
fn entries() -> &'static [Packed] {
    // SAFETY: the rows are only written by `upload`, on the main thread, between plays.
    unsafe { &*core::ptr::slice_from_raw_parts(core::ptr::addr_of!(ROWS).cast::<Packed>(), ROW_COUNT) }
}
/// `scene`'s rows from the head of its checked chunk (host/hk-cook/src/scene_sfx.rs `frame_rows`): 12 bytes each, the
/// event's low byte, the fight bit with the event's high bits above it, then five little-endian u16s.
fn read_rows(scene: usize, bytes: &[u8]) {
    let n = (BANKS[scene].2 as usize).min(MAX_ROWS);
    let half = |at: usize| u16::from_le_bytes([bytes[at], bytes[at + 1]]);
    let (mut rows, mut fights) = (0, 0);
    for i in 0..n {
        let at = i * 12;
        let row = (Sfx::from(bytes[at]) | Sfx::from(bytes[at + 1] >> 1) << 8, half(at + 2), half(at + 4), half(at + 6), half(at + 8), half(at + 10));
        // The King cries alone. Occupied homes take the same SPU range
        // instead. No jar can change the count in this room.
        if row.0 == GRUB_KING_CRY || (GRUB_IDLE_01..=GRUB_WAVE_05).contains(&row.0) {
            let alone = crate::persist::count(crate::persist::Kind::Grub) == 0;
            if alone != (row.0 == GRUB_KING_CRY) {
                continue;
            }
        }
        // The second byte flags a fight row (`fight_begin`): kept apart, not uploaded with the bank.
        unsafe {
            if bytes[at + 1] & 1 != 0 && fights < MAX_FIGHT_ROWS {
                FIGHT_ROWS[fights] = row;
                fights += 1;
            } else {
                ROWS[rows] = row;
                rows += 1;
            }
        }
    }
    unsafe {
        ROW_COUNT = rows;
        FIGHT.rows = fights as u8;
        FIGHT.fnv = FIGHT_FNV.iter().find(|f| f.0 as usize == scene).map_or(0, |f| f.1);
        FIGHT.lent = FIGHT_LENT
            .iter()
            .find(|f| f.0 as usize == scene)
            .map_or((0, 0, 0), |f| (u32::from(f.1) * 16, u32::from(f.2) * 16, f.3));
    }
}
/// Fight rows: clips a bank has no room for while its gates are open, which the cook placed over the
/// neighbours' ambience stems (host/hk-cook/src/scene_sfx.rs `FIGHT_ROWS`, Gruz Mother's body loops in
/// Crossroads_04). Those stems are loaded only for a gate out of the scene, and a fight closes its gates: at
/// the fight's start (`fight_begin`) the stems give their bytes up and the rows' bytes, the end of the bank's
/// chunk, are read again from the disc a few sectors at a time while the drive is idle, into the music FIFO's
/// free sectors like ambience's own clip prefetch, and uploaded; once all are in and their checksum holds, the
/// rows join the bank. At its end (`fight_end`) they leave it and the stems may load again.
static mut FIGHT_ROWS: [Packed; MAX_FIGHT_ROWS] = [(0, 0, 0, 0, 0, 0); MAX_FIGHT_ROWS];
const FIGHT_IDLE: u8 = 0;
const FIGHT_READING: u8 = 1;
const FIGHT_READY: u8 = 2;
/// Read whole and checked, waiting in the stopped music FIFO for `fight_go` (the False Knight's head-hit cries:
/// they go over clips that still sound when his song takes the drive for the rest of the fight).
const FIGHT_HELD: u8 = 3;
/// The fight is over and the bank rows it wrote over are being read back from the chunk (`fight_end`).
const FIGHT_RESTORING: u8 = 4;
/// Set in the event of a bank row whose SPU bytes hold a fight row's clip for now (host/hk-cook/src/scene_sfx.rs
/// `FIGHT_LENDERS`): no play finds the row until its own bytes are back.
const LENT: Sfx = 0x8000;
struct Fight {
    state: u8,
    hold: bool,
    /// `fight_go` came while a held read was still in flight: the rows go up as they land.
    go: bool,
    /// A lent row asked for while it was being read back (`Sfx::MAX`: none): it sounds when it is.
    owed: Sfx,
    /// The VBlank at which the last clip keyed on bytes the fight rows will take has sounded out.
    clear: u32,
    /// The chunk span that holds every lent row, and its FNV-1a (`FIGHT_LENT`).
    lent: (u32, u32, u32),
    rows: u8,
    /// The bank chunk's first disc sector (WORLD.PAK LBA), set at the gate (`set_chunk_lba`).
    lba: u32,
    /// The next chunk byte to read (a sector boundary), and the sectors of the piece in flight.
    at: u32,
    reading: u32,
    stage: *mut u32,
    fnv: u32,
    hash: psx_pack::Fnv32,
}
static mut FIGHT: Fight = Fight {
    state: FIGHT_IDLE,
    hold: false,
    go: false,
    owed: Sfx::MAX,
    clear: 0,
    lent: (0, 0, 0),
    rows: 0,
    lba: 0,
    at: 0,
    reading: 0,
    stage: core::ptr::null_mut(),
    fnv: 0,
    hash: psx_pack::Fnv32::new(),
};
/// The fight rows' clips: [state, pieces read, times they joined the bank, loops keyed on them].
#[no_mangle]
pub static mut HK_SCENE_SFX_FIGHT: [u32; 4] = [0; 4];
fn fight_rows() -> &'static [Packed] {
    // SAFETY: written by `read_rows` only, on the main thread.
    unsafe { &*core::ptr::slice_from_raw_parts(core::ptr::addr_of!(FIGHT_ROWS).cast::<Packed>(), FIGHT.rows as usize) }
}
/// The chunk bytes the fight rows' clips span (they follow one another).
fn fight_span() -> (u32, u32) {
    let f = unsafe { &*(&raw const FIGHT) };
    if f.state == FIGHT_RESTORING {
        return (f.lent.0, f.lent.1);
    }
    let rows = fight_rows();
    let (_, _, lo, _, _, _) = unpack(&rows[0]);
    let (_, _, at, n, _, _) = unpack(&rows[rows.len() - 1]);
    (lo, at + n)
}
/// Whether a fight holds any of `lo..hi` (ambience.rs leaves a stem there unloaded until it ends).
pub fn fight_overlaps(lo: u32, hi: u32) -> bool {
    (unsafe { FIGHT.state } != FIGHT_IDLE)
        && fight_rows().iter().map(unpack).any(|(_, a, _, n, _, _)| a < hi && lo < a + n)
}
/// Where the resident bank's chunk starts on the disc (disc.rs, at the gate).
pub fn set_chunk_lba(lba: u32) {
    unsafe {
        FIGHT.lba = lba;
    }
}
/// The fight began: the resident bank's fight rows take their bytes back from the stems.
/// With `hold` the bytes are read at once and kept until `fight_go`, and the fight's song waits for them.
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
pub fn fight_begin(hold: bool) {
    let f = unsafe { &mut *(&raw mut FIGHT) };
    if f.state != FIGHT_IDLE || f.rows == 0 || f.lba == 0 || unsafe { CURRENT } == NONE {
        return;
    }
    f.hold = hold;
    f.go = false;
    f.owed = Sfx::MAX;
    f.state = FIGHT_READING;
    let (lo, _) = fight_span();
    f.at = lo & !2047;
    f.hash = psx_pack::Fnv32::new();
    for (_, a, _, n, _, _) in fight_rows().iter().map(unpack) {
        crate::ambience::forget(a, a + n);
    }
    if !hold {
        lend();
    }
    unsafe {
        HK_SCENE_SFX_FIGHT[0] = FIGHT_READING as u32;
    }
}
/// The fight is over (or the rows' bytes are about to be written): the rows leave the bank.
#[inline(never)]
pub fn fight_end() {
    let f = unsafe { &mut *(&raw mut FIGHT) };
    if f.state == FIGHT_READY {
        for row in fight_rows() {
            loop_stop(row.0);
        }
        unsafe {
            ROW_COUNT -= f.rows as usize;
        }
    }
    // The bank rows the fight's clips were written over are read back; until then they stay hidden.
    f.state = FIGHT_IDLE;
    if entries().iter().any(|e| e.0 & LENT != 0) {
        f.state = FIGHT_RESTORING;
        f.hold = false;
        f.at = f.lent.0 & !2047;
        f.hash = psx_pack::Fnv32::new();
    }
    unsafe {
        HK_SCENE_SFX_FIGHT[0] = f.state as u32;
    }
}
/// Hide every bank row a fight row is about to be written over: nothing plays it until `fight_end` has read it back.
fn lend() {
    unsafe {
        for i in 0..ROW_COUNT {
            let (_, a, _, n, _, _) = unpack(&ROWS[i]);
            if fight_rows().iter().map(unpack).any(|(_, b, _, m, _, _)| a < b + m && b < a + n) {
                ROWS[i].0 |= LENT;
            }
        }
    }
}
/// A held read is still to land: the fight's song leaves the drive and the music FIFO to it (music.rs).
pub fn fight_staging() -> bool {
    let f = unsafe { &*(&raw const FIGHT) };
    f.state == FIGHT_READING && f.hold
}
/// The held rows may go up and join the bank: they do once they have landed and every clip keyed on the bytes
/// they take has sounded out (`fight_rise`, each tick).
pub fn fight_go() {
    let f = unsafe { &mut *(&raw mut FIGHT) };
    if f.state == FIGHT_HELD || f.state == FIGHT_READING {
        f.go = true;
    }
}
/// `fight_go`'s upload, on the first tick no lender's clip still sounds (`lookup` keeps `clear`): the fixed
/// timers of a fight are simulation ticks, and a frame keys a sound up to its own length late.
#[inline(never)]
fn fight_rise() {
    let f = unsafe { &mut *(&raw mut FIGHT) };
    if f.go && f.state == FIGHT_HELD && (crate::music::vblanks().wrapping_sub(f.clear) as i32) >= 0 {
        f.go = false;
        lend();
        let (_, hi) = fight_span();
        fight_put(f, f.at, hi.next_multiple_of(2048));
        fight_join(f);
    }
}
/// Upload what the staged chunk bytes `a..b` hold of the rows' clips.
fn fight_put(f: &mut Fight, a: u32, b: u32) {
    // SAFETY: the FIFO's free sectors are this read's until it is uploaded (`want_fight`).
    let data = unsafe { core::slice::from_raw_parts_mut(f.stage.cast::<u8>(), (b - a) as usize) };
    // The fight's rows, or after it the lent bank rows on their way back.
    let restoring = f.state == FIGHT_RESTORING;
    let rows = if restoring { entries() } else { fight_rows() };
    for (event, address, offset, len, _, _) in rows.iter().map(unpack) {
        let (c0, c1) = (offset.max(a), (offset + len).min(b));
        if c0 >= c1 || (restoring && event & LENT == 0) {
            continue;
        }
        let event = event & !LENT;
        // A looped clip's first block starts the loop and its last data block repeats it (`make_loop`).
        if is_loop(event) {
            for (at, flag) in [(offset, 4u8), (offset + len - 32, 3u8)] {
                if (c0..c1).contains(&at) {
                    data[(at - a) as usize + 1] = flag;
                }
            }
        }
        let part = &data[(c0 - a) as usize..(c1 - a) as usize];
        for (i, slice) in part.chunks(UPLOAD_SLICE).enumerate() {
            // A timed-out upload is latched by psx_spu (first_upload_fault); there is no per-game retry.
            let _ = spu::upload_adpcm(SpuAddr::new(address + (c0 - offset) + (i * UPLOAD_SLICE) as u32), slice);
            crate::input::poll_only();
        }
    }
}
fn fight_join(f: &mut Fight) {
    f.state = FIGHT_READY;
    unsafe {
        let n = f.rows as usize;
        for i in 0..n {
            ROWS[ROW_COUNT + i] = FIGHT_ROWS[i];
        }
        ROW_COUNT += n;
        HK_SCENE_SFX_FIGHT[0] = FIGHT_READY as u32;
        HK_SCENE_SFX_FIGHT[2] = HK_SCENE_SFX_FIGHT[2].saturating_add(1);
    }
}
/// Where the next piece lands in the music FIFO and the most sectors it may be: every one for a held read, two
/// beside a running stream, and for the read-back after the fight two the standing stream gives up.
pub fn fight_stage() -> Option<(*mut u32, usize)> {
    let f = unsafe { &*(&raw const FIGHT) };
    if f.state == FIGHT_RESTORING {
        crate::music::stage_back(2)
    } else {
        crate::music::stage(if f.hold { crate::music::stream::FIFO_SECTORS } else { 2 })
    }
}
/// The fight wants its next piece read (`fight_piece`).
pub fn fight_wanted() -> bool {
    let f = unsafe { &*(&raw const FIGHT) };
    (f.state == FIGHT_READING || f.state == FIGHT_RESTORING) && f.reading == 0
}
/// The next piece goes to `stage` (`room` free sectors there): its sectors and LBA.
pub fn fight_piece(stage: *mut u32, room: usize) -> (usize, u32) {
    let f = unsafe { &mut *(&raw mut FIGHT) };
    let (_, hi) = fight_span();
    let sectors = (hi - f.at).div_ceil(2048).min(room as u32);
    f.reading = sectors;
    f.stage = stage;
    (sectors as usize, f.lba + f.at / 2048)
}
/// The piece `want_fight` handed out has landed (or failed: it is read again).
pub fn fight_done(ok: bool) {
    let f = unsafe { &mut *(&raw mut FIGHT) };
    let sectors = core::mem::replace(&mut f.reading, 0);
    let restoring = f.state == FIGHT_RESTORING;
    if !ok || sectors == 0 || (f.state != FIGHT_READING && !restoring) {
        return;
    }
    let want = if restoring { f.lent.2 } else { f.fnv };
    let (lo, hi) = fight_span();
    let (a, b) = (f.at, f.at + sectors * 2048);
    // SAFETY: the FIFO's free sectors are this read's until it is uploaded (`want_fight`).
    let data = unsafe { core::slice::from_raw_parts(f.stage.cast::<u8>(), (sectors * 2048) as usize) };
    let (h0, h1) = (lo.max(a), hi.min(b));
    if h0 < h1 {
        f.hash.update_bulk(&data[(h0 - a) as usize..(h1 - a) as usize]);
    }
    if !f.hold {
        fight_put(f, a, b);
        f.at = b;
    }
    unsafe {
        HK_SCENE_SFX_FIGHT[1] = HK_SCENE_SFX_FIGHT[1].saturating_add(1);
    }
    // A held read is all of it or nothing: it stays where it landed.
    let hash = if b < hi {
        if !f.hold {
            return;
        }
        !want
    } else {
        f.hash.finish()
    };
    f.hash = psx_pack::Fnv32::new();
    if hash != want {
        // Read it all again.
        f.at = lo & !2047;
        return;
    }
    if restoring {
        // Every lent row has its own bytes again.
        f.state = FIGHT_IDLE;
        unsafe {
            for i in 0..ROW_COUNT {
                ROWS[i].0 &= !LENT;
            }
            HK_SCENE_SFX_FIGHT[0] = FIGHT_IDLE as u32;
        }
        if f.owed != Sfx::MAX {
            play(core::mem::replace(&mut f.owed, Sfx::MAX));
        }
        return;
    }
    if f.hold {
        // `fight_rise` takes it from here.
        f.state = FIGHT_HELD;
        unsafe {
            HK_SCENE_SFX_FIGHT[0] = FIGHT_HELD as u32;
        }
        return;
    }
    fight_join(f);
}
/// A row widened: (event, SPU address, chunk offset, bytes, rate, pitch register).
fn unpack(e: &Packed) -> (Sfx, u32, u32, u32, u32, u16) {
    (e.0, u32::from(e.1) * 8, u32::from(e.2) * 16, u32::from(e.3) * 16, u32::from(e.4), e.5)
}
/// The chunk `scene`'s group carries: its length and FNV-1a.
pub const fn chunk(scene: usize) -> (usize, u32) {
    let (len, fnv, _, _) = BANKS[scene];
    (len as usize, fnv)
}
/// The resident bank is gone (a new admission began, or something else wrote
/// its bytes). Nothing plays from it until the next `upload`.
pub fn invalidate() {
    unsafe {
        CURRENT = NONE;
        ROW_COUNT = 0;
        FIGHT.state = FIGHT_IDLE;
        FIGHT.rows = 0;
        SWITCH_CLOCK = SWITCH_IDLE;
        LOOPING = None;
        HK_SCENE_SFX_SCENE = 0;
    }
}
/// Another bank is about to write `lo..hi`: drop the resident one if it
/// overlaps, so a play never keys on bytes that are no longer its clip.
#[inline(never)]
pub fn overwritten(lo: u32, hi: u32) {
    spell_overwritten(lo, hi);
    if fight_overlaps(lo, hi) {
        fight_end();
    }
    let current = unsafe { CURRENT };
    if current != NONE
        && entries()
            .iter()
            .map(unpack)
            .any(|(_, a, _, n, _, _)| a < hi && lo < a + n)
    {
        invalidate();
    }
}
/// The spell block's bytes `lo..hi` are about to be written over.
fn spell_overwritten(lo: u32, hi: u32) {
    if lo < SPELL_SPU + SPELL_BYTES && SPELL_SPU < hi {
        unsafe {
            SPELL_READY = false;
        }
    }
}
/// One of the Shade's clips (`focus_audio::SHADE_SAMPLES`, in every room) from the Shade at `at`, its pitch drawn between `low` (/ 4096) and 1.
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
pub fn shade(clip: usize, at: [i32; 2], low: u32) {
    let (address, bytes, rate) = crate::focus_audio::SHADE_SAMPLES[clip];
    let level = source_level(at, hk_sim::fixed::ACTOR_ROLLOFF);
    if level == 0 {
        return;
    }
    let sample = (address, u32::from(rate), GAIN, audio::pitch_of(u32::from(rate)), u32::from(bytes));
    let _ = play_pool_clip(Weight::Boss, sample, level, low + table_draw(4096 - low + 1));
}
/// `bytes` is the checked chunk for guest scene `scene`. Uploads every entry to
/// its cooked address, a slice at a time with the pad serviced between, then the
/// spell block at the chunk's end when it carries one and the block is not in SPU.
#[cfg_attr(not(test), optimize(size))]
pub fn upload(scene: usize, bytes: &[u8]) {
    stop_all();
    invalidate();
    let (size, _, _, spells) = BANKS[scene];
    assert!(bytes.len() == size as usize);
    read_rows(scene, bytes);
    if spells & SPELL_CLOBBERED != 0 {
        unsafe {
            SPELL_READY = false;
        }
    }
    let rows = entries();
    let carried = spells & SPELL_CARRIED != 0 && !spell_ready();
    // The block as one more row, of no event (`Sfx::MAX`): its clips are `SPELL_ROWS`.
    let block: Packed = (
        Sfx::MAX,
        (SPELL_SPU / 8) as u16,
        (size.wrapping_sub(SPELL_BYTES) / 16) as u16,
        (SPELL_BYTES / 16) as u16,
        0,
        0,
    );
    let mut total = 0u32;
    for (event, address, offset, len, _, _) in
        rows.iter().chain(carried.then_some(&block)).map(unpack)
    {
        assert!(address % 16 == 0 && offset % 16 == 0);
        crate::ambience::forget(address, address + len);
        let clip = &bytes[offset as usize..(offset + len) as usize];
        for (slice, part) in clip.chunks(UPLOAD_SLICE).enumerate() {
            // A timed-out upload is latched by psx_spu (first_upload_fault); there is no per-game retry.
            let _ = spu::upload_adpcm(SpuAddr::new(address + (slice * UPLOAD_SLICE) as u32), part);
            crate::input::checkpoint();
        }
        if is_loop(event) {
            make_loop(address, clip);
        }
        total += len;
    }
    if carried {
        unsafe {
            SPELL_READY = true;
        }
    }
    unsafe {
        CURRENT = scene;
    }
    unsafe {
        HK_SCENE_SFX_SCENE = scene as u32 + 1;
        HK_SCENE_SFX_LOADS = HK_SCENE_SFX_LOADS.saturating_add(1);
        HK_SCENE_SFX_BYTES = HK_SCENE_SFX_BYTES.saturating_add(total);
    }
}
/// The events whose clip is a looped AudioSource: the four older ones, the catalogue's run of family and NPC
/// loops (host/hk-cook/src/scene_sfx.rs, consecutive from `buzzer_fly`), and the rows appended after that run.
const fn is_loop(event: Sfx) -> bool {
    matches!(
        event,
        MINER_IDLE_HUM
            | ZOMBIE_GUARD_RUN_LOOP
            | HORNET_RUN_LOOP
            | BIG_BUZZER_FLYING_LOOP
            | BIG_FLY_FLYING
            | BIG_FLY_CHARGE_LOOP
            | ACID_WALKER_WALK_LOOP
            | SPA_HEAL
    ) || (event >= BUZZER_FLY && event <= GRUB_KING_CRY)
}
/// Turn an uploaded one-shot into a looping sample. The cook ends every clip with a silent
/// END block after its data; the first data block gets the loop-start flag and the last one
/// loop-end with repeat, so the SPU plays the data round and round until key off.
fn make_loop(address: u32, clip: &[u8]) {
    let last = clip.len() - 32;
    for (at, flags) in [(0, 4u8), (last, 3u8)] {
        let mut block = [0u8; 16];
        block.copy_from_slice(&clip[at..at + 16]);
        block[1] = flags;
        // A timed-out upload is latched by psx_spu (first_upload_fault); there is no per-game retry.
        let _ = spu::upload_adpcm(SpuAddr::new(address + at as u32), &block);
    }
}
/// Stop every sound of this bank still sounding on a pool voice, the loop too.
fn stop_all() {
    unsafe {
        for claim in PLAYING.iter_mut() {
            if let Some(c) = claim.take() {
                audio::pool_stop(c);
            }
        }
        if let Some((_, c)) = LOOPING.take() {
            audio::pool_stop(c);
        }
    }
}
/// Keep `claim` as the sound now on its pool voice (`stop_all`).
fn remember(claim: Claim) {
    if let Some(slot) = audio::POOL_VOICES.iter().position(|&v| v == claim.voice) {
        unsafe {
            PLAYING[slot] = Some(claim);
        }
    }
}
/// How much `event` matters when every pool voice is sounding (`weight_of`), one byte per event:
/// read from a table rather than the match, which compiled to three jump tables.
static WEIGHTS: [Weight; EVENTS] = {
    let mut table = [Weight::World; EVENTS];
    let mut event = 0;
    while event < EVENTS {
        table[event] = weight_of(event as Sfx);
        event += 1;
    }
    table
};
fn weight(event: Sfx) -> Weight {
    WEIGHTS[event as usize]
}
/// A boss's or an arena's sounds outweigh an enemy's, an enemy's the world's, and an enemy's
/// footsteps go first, so a rustle or a step never cuts a roar.
const fn weight_of(event: Sfx) -> Weight {
    match event {
        // A grub's idle cry repeats every 3 to 6 s: it never takes a voice from anything else.
        GRUB_IDLE_01..=GRUB_IDLE_06 | ZOMBIE_GUARD_FOOTSTEP | GRUB_SAD_IDLE_01 | GRUB_SAD_IDLE_02 | GRUB_SAD_IDLE_03 | GRUB_SAD_IDLE_04 => {
            Weight::Ambient
        }
        // Both contiguous voice tables play during the slam sequence.
        FALSE_KNIGHT_HEAD_HIT_1..=FALSE_KNIGHT_ATTACK_5 => Weight::Boss,
        FALSE_KNIGHT_STRIKE_GROUND
        | FALSE_KNIGHT_RAGE
        | BOSS_FINAL_HIT
        | FALSE_KNIGHT_JUMP
        | FALSE_KNIGHT_LAND_1ST_TIME
        | FALSE_KNIGHT_DAMAGE_ARMOUR_FINAL
        | FALSE_KNIGHT_ROLL
        | FALSE_KNIGHT_DEATH
        | FALSE_KNIGHT_CEILING_BREAK
        | GATE_SLAM
        | GATE_OPEN
        | MAWLEK_JUMP
        | MAWLEK_SPIT
        | MAWLEK_WHIP
        | MAWLEK_CALL
        | MAWLEK_BIG_SPIT
        | MAWLEK_SCREAM
        | BOSS_EXPLODE
        | BOSS_GUSHING
        | MAWLEK_JUMP_OFFSCREEN
        | MAWLEK_SPIT_B
        | BIG_FLY_WALL_HIT
        | BIG_FLY_SNORE_STARTLE
        | GRUZ_FINAL_HIT
        | GRUZ_EXPLODE
        | GRUZ_GUSHING
        | BIG_FLY_STOMACHE_PROBLEMS_1
        | BIG_FLY_STOMACHE_PROBLEMS_2
        | BIG_FLY_STOMACHE_PROBLEMS_FINAL_AND_EXPLODE
        // The Knight's spells, as the hard landing the Dive's impact replaces.
        | HERO_QUAKE_SPELL_PREPARE
        | HERO_QUAKE_SPELL_IMPACT
        | HERO_SCREAM_SPELL
        | HERO_FURY_CHARM_BURST
        | HERO_BLOCKER_CHARM_BLOCK
        | HERO_THORN_COUNTER => Weight::Boss,
        // Hornet's, consecutive in the catalogue (host/hk-cook/src/scene_sfx.rs).
        HORNET_YELL_04..=HORNET_EXPLODE => Weight::Boss,
        // The families' one-shots (consecutive from the Vengefly's startle to the Squit's wall hit).
        BUZZER_STARTLE_01..=MOSQUITO_WALL_HIT => Weight::Enemy,
        // Their looped AudioSources yield first, as an enemy's footsteps do; NPC voices are the world's.
        BUZZER_FLY..=GRUB_KING_CRY | ACID_WALKER_WALK_LOOP => Weight::Ambient,
        // Gruz Mother's body loops yield to her own calls and impacts, not to the reserve flies' wings.
        BIG_FLY_FLYING | BIG_FLY_CHARGE_LOOP => Weight::Enemy,
        // The compact-tier families' one-shots (host/enemy_families.json).
        PLANT_TRAP_BITE_NEW | PLANT_TURRET_EMERGE | PLANT_TURRET_SPIT
        | MOSS_KNIGHT_PROJECTILE_BREAK | PLANT_TURRET_PROJECTILE_BREAK
        | FUNGUS_BALLOON_DEATH_3 | FUNGUS_BALLOON_DEATH_FINAL_POP | ACID_SPLASH
        | MUSHROOM_WALK_THROUGH_1 | MUSHROOM_WALK_THROUGH_2 => Weight::Enemy,
        ZOMBIE_SHIELD_RAISE
        | ZOMBIE_SHIELD_MOVE
        | ZOMBIE_GUARD_CLUB
        | HERO_PARRY
        | ASPID_SPIT
        | ZOMBIE_GUARD_AWAKE
        | ZOMBIE_GUARD_CLUB_PREPARE
        | ZOMBIE_GUARD_CLUB_PREPARE_2
        | ZOMBIE_GUARD_CLUB_PREPARE_3
        | ZOMBIE_GUARD_DEATH
        | ZOMBIE_GUARD_RUN_LOOP
        | SPLAT_1
        | SPLAT_2
        | SPLAT_3 => Weight::Enemy,
        GRASS_CUT_4
        | GRASS_CUT_2
        | GRASS_CUT_3
        | GRASS_CUT_5
        | WATER_DRIP_1
        | WATER_DRIP_2
        | WATER_DRIP_3
        | WATER_DRIP_4 => Weight::Ambient,
        _ => Weight::World,
    }
}
/// `GrassBehaviour.cutSounds`, `Corpse.splatAudioClipTable` and
/// `WaterDrip.impactAudioClipTable`, in the source's order. A table plays one of the clips the
/// scene's bank holds, at random with equal weights (`PlayRandomSound`, `RandomAudioClipTable`).
const GRASS_CUT: [Sfx; 4] = [GRASS_CUT_4, GRASS_CUT_2, GRASS_CUT_3, GRASS_CUT_5];
const SPLAT: [Sfx; 3] = [SPLAT_1, SPLAT_2, SPLAT_3];
const WATER_DRIP: [Sfx; 4] = [WATER_DRIP_1, WATER_DRIP_2, WATER_DRIP_3, WATER_DRIP_4];
/// The tables' own generator: audio never moves gameplay's random state.
static mut TABLE_RANDOM: u32 = 0x5446_424c;
fn table_draw(span: u32) -> u32 {
    unsafe {
        TABLE_RANDOM = NrLcg::step(TABLE_RANDOM);
        psx_math::WideU::mul(TABLE_RANDOM, span).high()
    }
}
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
fn source_level(at: [i32; 2], rolloff: hk_sim::fixed::Rolloff) -> i32 {
    let (dx, dy) = unsafe { (at[0] - crate::camera::HK_CAMERA_X, at[1] - crate::camera::HK_CAMERA_Y) };
    hk_sim::fixed::rolloff_at(dx, dy, rolloff)
}
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
fn play_pool_clip(weight: Weight, clip: (u32, u32, i16, u16, u32), level: i32, scale: u32) -> Option<Claim> {
    let (address, rate, gain, pitch, bytes) = clip;
    let gain = (i32::from(gain) * level / 4096) as i16;
    let pitch = (pitch as u32 * scale / 4096).min(0x3fff) as u16;
    let claim = audio::pool_play(weight, (address, rate, gain), Some(pitch), bytes)?;
    remember(claim);
    Some(claim)
}
/// Death Spurt stores the Audio Player that starts the 2.7 s hiss.
/// Both Done and Splash stop that player after the new clip keys on.
/// A voice number alone cannot identify the player after a louder cue.
pub fn start_spurt(at: [i32; 2]) -> [i32; 2] {
    let level = source_level(at, hk_sim::fixed::ACTOR_ROLLOFF);
    if level != 0 {
        if let Some(clip) = lookup(FUNGUS_BALLOON_DEATH_3) {
            if let Some(c) = play_pool_clip(Weight::Enemy, clip, level, 4096) {
                return [i32::from(c.voice), c.claim as i32];
            }
        }
    }
    [-1, 0]
}
pub fn stop_spurt([voice, claim]: [i32; 2]) {
    if voice >= 0 {
        audio::pool_stop(Claim { voice: voice as u8, claim: claim as u32, cut: false });
    }
}
/// One clip of `table` the resident bank holds, at random, at its gain scaled by what `rolloff`
/// leaves of a source at `at` (Q16 world) from the camera. Silent beyond the rolloff, and when the
/// bank holds none of them (the scene had no room: refused at cook time). The clip's pitch is
/// scaled by `scale` / 4096.
fn play_one_of(table: &[Sfx], at: [i32; 2], rolloff: hk_sim::fixed::Rolloff, scale: u32) {
    let current = unsafe { CURRENT };
    if current == NONE {
        return;
    }
    let level = source_level(at, rolloff);
    if level == 0 {
        return;
    }
    let held = |e: &&Sfx| entries().iter().any(|x| x.0 == **e);
    let count = table.iter().filter(held).count() as u32;
    if count == 0 {
        unsafe {
            HK_SCENE_SFX_MISSED = HK_SCENE_SFX_MISSED.saturating_add(1);
        }
        return;
    }
    let pick = table_draw(count) as usize;
    let Some(&event) = table.iter().filter(held).nth(pick) else {
        return;
    };
    if let Some(clip) = lookup(event) {
        let _ = play_pool_clip(weight(event), clip, level, scale);
    }
}
/// The False Knight's `Hit` and `Hit 2` (the Head's cry) and `Voice?` and `Voice? 2` (an attack cry): each an
/// AudioPlayerOneShot that plays one clip of its list at random, in the source's order. They are fight rows
/// (host/hk-cook/src/scene_sfx.rs `FIGHT_ROWS`), resident once `fight_begin` has read them.
const FALSE_KNIGHT_HEAD_HITS: [Sfx; 6] = [
    FALSE_KNIGHT_HEAD_HIT_1,
    FALSE_KNIGHT_HEAD_HIT_2,
    FALSE_KNIGHT_HEAD_HIT_3,
    FALSE_KNIGHT_HEAD_HIT_4,
    FALSE_KNIGHT_HEAD_HIT_5,
    FALSE_KNIGHT_HEAD_HIT_6,
];
const FALSE_KNIGHT_ATTACKS: [Sfx; 5] = [
    FALSE_KNIGHT_ATTACK_1,
    FALSE_KNIGHT_ATTACK_2,
    FALSE_KNIGHT_ATTACK_3,
    FALSE_KNIGHT_ATTACK_4,
    FALSE_KNIGHT_ATTACK_5,
];
pub fn false_knight_head_hit() {
    play_any(&FALSE_KNIGHT_HEAD_HITS);
}
pub fn false_knight_attack() {
    play_any(&FALSE_KNIGHT_ATTACKS);
}
/// One clip of `table` the resident bank holds, at random with equal weights, with no rolloff (the fight's
/// other clips play the same way). A counted miss when the bank holds none of them.
#[inline(never)]
fn play_any(table: &[Sfx]) {
    let held = |e: &&Sfx| entries().iter().any(|x| x.0 == **e);
    let count = table.iter().filter(held).count() as u32;
    if unsafe { CURRENT } == NONE || count == 0 {
        unsafe {
            HK_SCENE_SFX_MISSED = HK_SCENE_SFX_MISSED.saturating_add(1);
        }
        return;
    }
    let pick = unsafe {
        TABLE_RANDOM = NrLcg::step(TABLE_RANDOM);
        psx_math::WideU::mul(TABLE_RANDOM, count).high() as usize
    };
    if let Some(&event) = table.iter().filter(held).nth(pick) {
        play(event);
    }
}
/// A grass patch at `at` was cut (`GrassBehaviour.CutReact`).
pub fn grass_cut(at: [i32; 2]) {
    play_one_of(&GRASS_CUT, at, hk_sim::fixed::GRASS_ROLLOFF, 4096);
}
/// A breaker corpse at `at` smashed on landing (`Corpse.Smash`).
pub fn corpse_smash(at: [i32; 2]) {
    play_one_of(&SPLAT, at, hk_sim::fixed::ACTOR_ROLLOFF, 4096);
}
/// A water drip at `at` hit the ground (`WaterDrip`'s impact).
pub fn drip(at: [i32; 2]) {
    play_one_of(&WATER_DRIP, at, hk_sim::fixed::ACTOR_ROLLOFF, 4096);
}
/// The nail struck terrain (`HeroController.CheckForTerrainThunk`): the impact effect's
/// AudioSource is 2D (no rolloff) and `AudioSourcePitchRandomizer` picks its pitch in 0.75 to 1.25.
pub fn nail_terrain() {
    play_random_pitch(NAIL_TERRAIN, 3072, 2049);
}
/// `event` at a pitch scale drawn from `low` to `low + span - 1` (/ 4096): the terrain tink's and
/// the TinkEffect's pitch randomisers share one body.
#[inline(never)]
pub(crate) fn play_random_pitch(event: Sfx, low: u32, span: u32) {
    let scale = unsafe {
        TABLE_RANDOM = NrLcg::step(TABLE_RANDOM);
        low + psx_math::WideU::mul(TABLE_RANDOM, span).high()
    };
    play_pitched(event, scale);
}
/// A gate switch at `at` was struck (`Switch Control`'s `Hit`: AudioPlayerOneShotSingle through
/// the audio actor at the switch). The gate it opens plays its own sounds on its way open
/// (`SWITCH_SOUNDS`), timed from now.
pub fn gate_switch(at: [i32; 2]) {
    play_one_of(&[SWITCH_GATE_SWITCH], at, hk_sim::fixed::ACTOR_ROLLOFF, 4096);
    unsafe {
        SWITCH_CLOCK = 0;
    }
}
/// A vine platform's `Vine` at `at` was cut (`VinePlatformCut.Cut`: PlayOneShot of `cutSound` on
/// the platform's AudioSource, whose rolloff is the actor curve).
pub fn vine_cut(at: [i32; 2]) {
    play_one_of(&[VINE_PLAT_CUT], at, hk_sim::fixed::ACTOR_ROLLOFF, 4096);
}
/// Ticks left before a TinkEffect answers again (`repeatDelay`, 0.25 s), one for the port's
/// TinkEffect surfaces together rather than one per object.
static mut TINK_WAIT: u8 = 0;
/// Ticks since the last gate switch was struck, while a `SWITCH_SOUNDS` row may still be due;
/// `SWITCH_IDLE` otherwise.
static mut SWITCH_CLOCK: u16 = SWITCH_IDLE;
const SWITCH_IDLE: u16 = 600;
/// One simulation tick of the TinkEffect delay and of the opening gate's sounds.
pub fn tick() {
    fight_rise();
    unsafe {
        TINK_WAIT = TINK_WAIT.saturating_sub(1);
        if SWITCH_CLOCK < SWITCH_IDLE {
            SWITCH_CLOCK += 1;
            for &(scene, event, tick, at) in SWITCH_SOUNDS {
                if tick == SWITCH_CLOCK && scene as usize == CURRENT {
                    play_one_of(&[event], at, hk_sim::fixed::ACTOR_ROLLOFF, 4096);
                }
            }
        }
    }
}
/// Armour turned the nail at `at`: the `Block Hit` prefab's AudioSource (`sword_hit_reject`,
/// the actor curve). `HealthManager.Invincible` spawns it on every blocked hit.
pub fn nail_reject(at: [i32; 2]) {
    play_one_of(&[NAIL_REJECT], at, hk_sim::fixed::ACTOR_ROLLOFF, 4096);
}
/// A TinkEffect answered the nail (`Block Hit v2`, the same clip), at most once per 15 ticks.
/// `TinkEffect.OnTriggerEnter2D` sets the spawned effect's pitch in 0.85 to 1.15. It spawns the
/// effect within two units of the Knight, always inside the curve's full-volume 39 units of the
/// camera, so it plays at full level.
#[inline(never)]
pub fn tink() {
    unsafe {
        if TINK_WAIT != 0 {
            return;
        }
        TINK_WAIT = 15;
    }
    play_random_pitch(NAIL_REJECT, 3482, 1229);
}
/// Where the resident bank holds `event`, with the rate it was cooked at, its
/// gain, its pitch register and its bytes, for a caller that plays it on a voice of its own.
#[inline(never)]
fn lookup(event: Sfx) -> Option<(u32, u32, i16, u16, u32)> {
    let current = unsafe { CURRENT };
    // The spells' rows are consecutive events (host/hk-cook/src/scene_sfx.rs SPELLS). Where the block is not in
    // SPU a scene's own row of the event plays, if it has one (King's Pass holds the two charms' sounds).
    let spell = usize::from(event.wrapping_sub(HERO_QUAKE_SPELL_PREPARE));
    let found = if spell < SPELL_ROWS.len() && spell_ready() {
        SPELL_ROWS.get(spell)
    } else if current == NONE {
        None
    } else {
        entries().iter().find(|e| e.0 == event)
    };
    let Some((_, address, _, bytes, rate, pitch)) = found.map(unpack) else {
        unsafe {
            HK_SCENE_SFX_MISSED = HK_SCENE_SFX_MISSED.saturating_add(1);
        }
        return None;
    };
    // A fitted scene cooks a clip at its own rate (host/scene_sfx.py `fit`),
    // so the rate and pitch come from the entry; the gain is the event's.
    let gain = GAIN;
    unsafe {
        HK_SCENE_SFX[event as usize] = HK_SCENE_SFX[event as usize].saturating_add(1);
        // A clip on bytes a fight's rows are still to take: they wait until it has sounded out (`fight_rise`).
        if FIGHT.rows != 0
            && FIGHT.state != FIGHT_READY
            && fight_rows().iter().map(unpack).any(|(_, b, _, m, _, _)| address < b + m && b < address + bytes)
        {
            FIGHT.clear = crate::music::vblanks().wrapping_add(audio::clip_ticks(bytes, pitch) + 1);
        }
    }
    Some((address, rate, gain, pitch, bytes))
}
/// Great Door, Hit (level6:12139). Its two clips have equal weight. Keep
/// both on the same voice so the break and debris still have the pool.
pub fn great_door_hit() {
    if table_draw(2) != 0 && resident(BREAKABLE_WALL_HIT_2) {
        if let Some((address, rate, _, _, _)) = lookup(BREAKABLE_WALL_HIT_2) {
            // Round 0.85 and 1.15 times the fitted rate in SPU pitch units.
            let bound = |k| ((rate * k + 220_500u32) / 441_000) as u16;
            audio::door_impact(address, rate, [bound(34_816), bound(47_104)]);
            return;
        }
    }
    audio::great_door_hit();
}
/// Called only when the collapsing floor clip is resident. The caller
/// uses its SPU address to select the voice owned by the same bank.
pub fn collapse_sample() -> Option<(u32, u32, i16, u16, u32)> {
    lookup(BREAK_WALL_AFTER_TUTORIAL_AREA)
}
/// A scene sound on the resident banks' shared voice rather than a pool voice: for a long
/// clip (the False Knight's roars), where nothing else on the shared voice sounds at the
/// same time.
pub fn play_shared(event: Sfx) {
    if let Some((address, rate, gain, pitch, _)) = lookup(event) {
        audio::shared_clip(address, rate, gain, pitch);
    }
}
/// The scene-bank event that is the break clip of the ordinary Breakable `id` (scene * 128 + state),
/// for the families whose clip is not the resident wall hit (barrels, poles, wagons).
pub fn break_sound(id: usize) -> Option<Sfx> {
    let id = u16::try_from(id).ok()?;
    BREAK_SOUNDS
        .binary_search_by_key(&id, |&(owner, _)| owner)
        .ok()
        .map(|at| BREAK_SOUNDS[at].1)
}
/// Whether the spells' sounds (`HERO_QUAKE_SPELL_PREPARE`, `HERO_QUAKE_SPELL_IMPACT`, `HERO_SCREAM_SPELL`)
/// are in SPU, so `play` plays them: not where the scene's stems or bank use their bytes, nor until a scene
/// that carries them is entered after something did.
pub fn spell_ready() -> bool {
    unsafe { SPELL_READY }
}
/// Whether the resident bank holds `event`, without counting a miss.
pub fn resident(event: Sfx) -> bool {
    let current = unsafe { CURRENT };
    current != NONE && entries().iter().any(|e| e.0 & !LENT == event)
}
/// `play` with the clip's pitch scaled by `scale` / 4096. One body for every caller: inlined into
/// each call site it cost more than the sounds it plays.
#[inline(never)]
pub fn play_pitched(event: Sfx, scale: u32) {
    let Some((address, rate, gain, pitch, bytes)) = lookup(event) else {
        // A lent row asked for while the fight's end reads it back: it sounds when it is in. (During the fight
        // itself its bytes are away and nothing can ask for it: the miss `lookup` counted stands.)
        if unsafe { FIGHT.state } == FIGHT_RESTORING && entries().iter().any(|e| e.0 == event | LENT) {
            unsafe {
                FIGHT.owed = event;
            }
        }
        return;
    };
    let pitch = (pitch as u32 * scale / 4096).min(0x3fff) as u16;
    if let Some(claim) = audio::pool_play(weight(event), (address, rate, gain), Some(pitch), bytes) {
        remember(claim);
    }
}
/// The run footsteps under the Knight's `body` where the surface is not Dust (`HeroController.checkEnvironment`): the
/// bank's clip as (SPU address, rate, gain), None on the resident Dust set. The room's own surface, or that of the
/// region he is in (`SURFACE_BOX`): Metal in a room that has it, else whichever of Dust and the bank's clip the room is
/// not. Not a play: no count and no miss.
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
pub fn footsteps(body: [i32; 4]) -> Option<(u32, u32, i16)> {
    let current = unsafe { CURRENT };
    if current == NONE {
        return None;
    }
    let (mut dust, mut within) = (false, false);
    for &[scene, x0, y0, x1, y1] in SURFACE_BOX {
        if usize::from(scene & 0x7F) == current {
            dust = scene & 0x80 != 0;
            within |= crate::world::intersects([x0, y0, x1, y1].map(|v| i32::from(v) << 16), body);
        }
    }
    let (mut metal, mut other) = (None, None);
    for entry in entries() {
        match entry.0 {
            HERO_FOOTSTEPS_METAL => metal = Some(entry),
            HERO_FOOTSTEPS_GRASS | HERO_FOOTSTEPS_BONE | HERO_FOOTSTEPS_WATER => other = Some(entry),
            _ => {}
        }
    }
    let other = other.filter(|_| dust == within);
    let (_, address, _, _, rate, _) = unpack(metal.filter(|_| within).or(other)?);
    Some((address, rate, GAIN))
}
/// One scene sound on a pool voice, if the resident bank holds it.
pub fn play(event: Sfx) {
    play_pitched(event, 4096);
}
/// A looped scene sound (`make_loop`) at `level`/4096 of its gain, on a pool voice. Call every
/// frame the source can be heard: it starts the loop when it holds no voice (the first call, or
/// after a heavier sound took its voice) and otherwise only moves the volume. A zero level
/// silences it without key off, so it keeps its place in the loop.
fn loop_tick(event: Sfx, level: i32, scale: u32) {
    let Some((_, address, _, _, rate, pitch)) = (unsafe {
        let current = CURRENT;
        if current == NONE {
            None
        } else {
            entries().iter().find(|e| e.0 == event)
        }
    })
    .map(unpack) else {
        return;
    };
    let gain = GAIN;
    let gain = (i32::from(gain) * level.clamp(0, 4096) / 4096) as i16;
    let pitch = (pitch as u32 * scale / 4096).min(0x3fff) as u16;
    match unsafe { LOOPING } {
        Some((looping, claim)) if looping == event && audio::pool_holds(claim) => {
            audio::pool_set_gain(claim, gain);
            // An AudioSource's SetAudioPitch moves the loop it is playing (the Vengefly's chase).
            audio::pool_set_pitch(claim, pitch);
        }
        held => {
            if let Some((_, claim)) = held {
                audio::pool_stop(claim);
            }
            let claim = audio::pool_loop(weight(event), (address, rate, gain), Some(pitch));
            unsafe {
                LOOPING = claim.map(|c| (event, c));
                if claim.is_some() && FIGHT.state == FIGHT_READY && fight_rows().iter().any(|r| r.0 == event) {
                    HK_SCENE_SFX_FIGHT[3] = HK_SCENE_SFX_FIGHT[3].saturating_add(1);
                }
            }
        }
    }
}
/// Stop `event`'s loop, if `loop_tick` started it and it still holds the loop slot (no source offered it this frame,
/// or its source went away). The one slot is shared by every looping source, so a source stops only its own loop:
/// another's keeps playing.
pub fn loop_stop(event: Sfx) {
    unsafe {
        if let Some((looping, claim)) = LOOPING {
            if looping == event {
                LOOPING = None;
                audio::pool_stop(claim);
            }
        }
    }
}
/// Myla, the `Miner` of Crossroads_45. Her AudioSource hums (`Miner_idle_hum`, looped, volume
/// 0.854, rolloff 39 to 56.3 from the camera) from the start of the scene; her `Miner FX` FSM
/// plays one of two pickaxe clips when her sprite reaches frame id 20, the fifth frame of
/// `Idle` (`MYLA_STRIKE_FRAME`), through the same AudioSource and so the same rolloff.
pub const MYLA_STRIKE_FRAME: usize = 4;
const MYLA_VOLUME: i32 = 3498;
const MYLA_ROLLOFF: (i32, i32) = (39, 56);
fn myla_level(camera: (i32, i32), at: [i32; 2]) -> i32 {
    hk_sim::fixed::source_rolloff(at[0] - camera.0, at[1] - camera.1, MYLA_ROLLOFF.0, MYLA_ROLLOFF.1) * MYLA_VOLUME / 4096
}
/// The loudest looped source offered since the last `frame_loops`: (event, level, pitch scale / 4096, the level it
/// is compared at).
static mut OFFER: (Sfx, i32, u32, i32) = (Sfx::MAX, 0, 4096, 0);
/// A looped AudioSource of `event` sounds this tick: at `level`/4096 of its gain, its pitch scaled by `scale`/4096
/// (the loop's voice follows it). The scene has one loop voice, and the loudest offer of a frame keys it; the loop
/// already sounding is compared a third louder, so two sources at about the same distance do not take the voice
/// from each other every few frames (each take restarts a loop).
#[inline(never)]
pub fn loop_offer(event: Sfx, level: i32, scale: u32) {
    unsafe {
        let held = matches!(LOOPING, Some((e, _)) if e == event);
        let compared = if held { level + level / 3 } else { level };
        if compared > OFFER.3 && level > 0 && resident(event) {
            OFFER = (event, level, scale, compared);
        }
    }
}
/// `loop_offer` for a source at `at` (Q16 world): `volume`/4096 of the clip's gain over the rolloff every enemy
/// and NPC AudioSource of the first part has from the camera (full to 39 units, silent past 50).
#[inline(never)]
pub fn loop_near(event: Sfx, at: [i32; 2], volume: i32, scale: u32) {
    let (dx, dy) = unsafe { (at[0] - crate::camera::HK_CAMERA_X, at[1] - crate::camera::HK_CAMERA_Y) };
    loop_offer(event, hk_sim::fixed::source_rolloff(dx, dy, 39, 50) * volume / 4096, scale);
}
/// Once a frame: Myla's hum (from the start of her scene, at the camera's distance from her), then the loudest of
/// the frame's offers keys or keeps the loop voice; no offer stops it.
pub fn frame_loops(camera: (i32, i32), myla: Option<[i32; 2]>) {
    if let Some(at) = myla {
        loop_offer(MINER_IDLE_HUM, myla_level(camera, at), 4096);
    }
    let (event, level, scale, _) = unsafe { core::mem::replace(&mut *(&raw mut OFFER), (Sfx::MAX, 0, 4096, 0)) };
    if event == Sfx::MAX {
        if let Some((held, _)) = unsafe { LOOPING } {
            loop_stop(held);
        }
    } else {
        loop_tick(event, level, scale);
    }
}
/// One of `table`'s clips the bank holds, at random, from a source at `at` (the actor rolloff).
#[inline(never)]
pub fn play_any_at(table: &[Sfx], at: [i32; 2]) {
    play_one_of(table, at, hk_sim::fixed::ACTOR_ROLLOFF, 4096);
}
/// A Pigeon lifts off at `at`: `Fly`'s AudioPlayRandom, pitch 0.9 to 1.1.
#[inline(never)]
pub fn pigeon_takeoff(at: [i32; 2]) {
    const CLIPS: [Sfx; 3] = [PIGEON_TAKEOFF_1, PIGEON_TAKEOFF_2, PIGEON_TAKEOFF_3];
    play_one_of(&CLIPS, at, hk_sim::fixed::ACTOR_ROLLOFF, 3686 + table_draw(820));
}
/// A platform's dust or leaves fall (game/src/platforms.rs `landed`). The leaves' and the lifts' pitch
/// (0.85 to 1.15) stays at 1.
pub fn platform_dust(at: [i32; 2]) {
    const CLIPS: [Sfx; 5] = [PLAT_DIRT_FALL_1, PLAT_DIRT_FALL_2, PLAT_DIRT_FALL_3, PLAT_LEAVES_FALL, PLAT_LIFT_LAND];
    play_one_of(&CLIPS, at, hk_sim::fixed::ACTOR_ROLLOFF, 4096);
}
/// ZombieShieldControl's four lunges use AudioPlayRandom with five equal
/// weights. Swords 2, 3 and 4 already live in the Knight's resident bank.
#[inline(never)]
pub fn warrior_sword(at: [i32; 2]) {
    if !audio::ready() || unsafe { CURRENT } == NONE {
        return;
    }
    let level = source_level(at, hk_sim::fixed::ACTOR_ROLLOFF);
    if level == 0 {
        return;
    }
    let clip = match table_draw(5) {
        0 => lookup(SWORD_1),
        4 => lookup(SWORD_5),
        index => {
            let kind = match index { 1 => 3, 2 => 0, _ => 1 };
            let ((address, rate, gain), bytes) = audio::nail_sample(kind);
            Some((address, rate, gain, audio::pitch_of(rate), bytes))
        }
    };
    if let Some(clip) = clip {
        let scale = 3686 + table_draw(4506 - 3686 + 1);
        let _ = play_pool_clip(weight(SWORD_1), clip, level, scale);
    }
}
/// One clip from a source at `at`.
pub fn play_at(event: Sfx, at: [i32; 2]) {
    play_any_at(core::slice::from_ref(&event), at);
}
/// One clip from a source at `at` (the actor rolloff), its pitch scaled by a draw in [`low`, `high`]
/// (/ 4096; equal for a fixed pitch): an FSM one-shot whose player draws its pitch in a range
/// (AudioPlayerOneShot's Random.Range(pitchMin, pitchMax)), or one on a source whose pitch was set.
#[inline(never)]
pub fn play_at_pitch(event: Sfx, at: [i32; 2], low: u32, high: u32) {
    let mut scale = low;
    if high > low {
        unsafe {
            TABLE_RANDOM = NrLcg::step(TABLE_RANDOM);
            scale += psx_math::WideU::mul(TABLE_RANDOM, high - low + 1).high();
        }
    }
    play_one_of(core::slice::from_ref(&event), at, hk_sim::fixed::ACTOR_ROLLOFF, scale);
}
/// A clip of `table` the bank holds, at random, at full level (a voice in the conversation box); nothing, and no
/// miss counted, where the bank holds none of them.
#[inline(never)]
pub fn voice(table: &[Sfx]) {
    play_held_at(table, unsafe { [crate::camera::HK_CAMERA_X, crate::camera::HK_CAMERA_Y] });
}
/// `play_any_at` where the bank holds one of `table`'s clips; nothing, and no miss counted, where it
/// holds none (a spare row its scene had no room for).
#[inline(never)]
pub fn play_held_at(table: &[Sfx], at: [i32; 2]) {
    if table.iter().any(|&e| resident(e)) {
        play_one_of(table, at, hk_sim::fixed::ACTOR_ROLLOFF, 4096);
    }
}
/// `voice` with a single clip. Module code calls this rather than `voice(&[clip])`: a one-entry
/// table is a .data constant, and a module that names it can get its `lui` scheduled into a
/// branch delay slot that the shared publisher pairs with the wrong LO16 (hk-fix OPEN.md).
#[inline(never)]
pub fn voice_one(clip: Sfx) {
    voice(core::slice::from_ref(&clip));
}
/// Each frame her `Idle` clip is at `frame` (its own index within the clip): one pickaxe clip
/// on the frame the strike starts, if she is within earshot.
pub fn myla_strike(camera: (i32, i32), at: [i32; 2], frame: usize) {
    static mut WAS: bool = false;
    static mut RANDOM: u32 = 0x6d79_6c61;
    let striking = frame == MYLA_STRIKE_FRAME;
    let rising = striking && unsafe { !WAS };
    unsafe {
        WAS = striking;
    }
    if !rising || !resident(MYLA_PICKAXE_1) {
        return;
    }
    let level = myla_level(camera, at);
    if level == 0 {
        return;
    }
    let event = unsafe {
        RANDOM = NrLcg::step(RANDOM);
        if RANDOM >> 31 == 0 {
            MYLA_PICKAXE_1
        } else {
            MYLA_PICKAXE_2
        }
    };
    if let Some((address, rate, gain, pitch, _)) = lookup(event) {
        let gain = (i32::from(gain) * level / 4096).min(i32::from(i16::MAX)) as i16;
        audio::shared_clip(address, rate, gain, pitch);
    }
}
