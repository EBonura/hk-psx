//! Streaming code modules (host/code_modules.py): bosses and enemy families
//! whose code travels with the rooms that use them.
//!
//! A room's disc group starts with its code chunk: the packages of the modules
//! its actors need. The scene streamer's predictive prefetch reads the group
//! of the gate the Knight is approaching, chunk first, and `service` installs
//! the modules from those bytes a slice per frame while he walks; the gate
//! then finds them resident. Whatever is still missing at the gate (no
//! prefetch, no room in the pool, a prefetch that lost the race) is installed
//! from the staged chunk during the admission, the old gate-time path.
//!
//! The pool is a fixed region below the stack reserve, inside one 64 KiB
//! `lui` window. A module lands at any free offset and is relocated: J26
//! jumps and W32 words shift by the distance moved, every HI16 becomes the
//! window, every LO16 shifts by one constant. Resident code reaches a module
//! only through the import sites the build lists; installing binds them,
//! evicting points them back at `__hk_module_trap`. The current room's
//! modules are pinned; anything else is evicted least recently used first.
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../data/modules.rs"));

// Both Gulka families (plant_turret and plant_turret_right) fire Spike Ball.
// Their cooked aim operation must pin the shot handlers in every affected
// room, regardless of how scene packing reorders the original scene IDs.
const _: () = {
    assert!(FSM_FAMILY_TREES[1].low() & (1 << FSM3_AIM) != 0);
    assert!(FSM_FAMILY_TREES[5].low() & (1 << FSM3_AIM) != 0);
};

/// A set of modules, one bit each: 64 of them in two words (a `u64` mask is not allowed in guest code).
/// A room's own modules (`SCENE_MODULES` for ids 0 to 31, `SCENE_MODULES_HI` above, `CODE_MASK`) may name any id below 56;
/// what gameplay carries into a room (`carry`) takes the top.
type Mods = psx_math::Mask64;

const J26: u32 = 1;
const HI16: u32 = 2;
const LO16: u32 = 3;
const W32: u32 = 4;

/// Per code chunk: byte length, byte FNV-1a (the pack directory's) and word
/// hash (what an install checks), written into the EXE by the build.
#[no_mangle]
pub static mut HK_CODE_LEN: [u32; PACKAGE_CHUNKS] = [u32::MAX; PACKAGE_CHUNKS];
#[no_mangle]
pub static mut HK_CODE_FNV: [u32; PACKAGE_CHUNKS] = [u32::MAX; PACKAGE_CHUNKS];
#[no_mangle]
pub static mut HK_CODE_HASH: [u32; PACKAGE_CHUNKS] = [u32::MAX; PACKAGE_CHUNKS];
/// A chunk shipped as HLZC (art only, host/code_modules.py `art_stored`): its
/// stored length and FNV-1a; zero length when it ships raw.
#[no_mangle]
pub static mut HK_CODE_STORED_LEN: [u32; PACKAGE_CHUNKS] = [u32::MAX; PACKAGE_CHUNKS];
#[no_mangle]
pub static mut HK_CODE_STORED_FNV: [u32; PACKAGE_CHUNKS] = [u32::MAX; PACKAGE_CHUNKS];
/// Resident import sites: (address, kind << 28 | module << 20 | target
/// offset), and each module's (first << 0 | count << 16) range. Build-written.
#[no_mangle]
pub static mut HK_MODULE_IMPORTS: [[u32; 2]; MAX_IMPORTS] = [[u32::MAX; 2]; MAX_IMPORTS];
#[no_mangle]
pub static mut HK_MODULE_IMPORT_RANGE: [u32; MODULE_COUNT] = [u32::MAX; MODULE_COUNT];

/// Bitmask of resident modules, installs (all, in the background, at a
/// gate), evictions, gates into rooms with code that found it all resident
/// (hits) or not (misses), boss/family frames refused for a missing module,
/// background installs abandoned (prefetch moved on) or skipped (no room
/// without evicting the current room's code), pool bytes in use and peak,
/// the last gate install's check, copy, fixups and binding in HBlanks.
#[no_mangle]
pub static mut HK_MODULE_RESIDENT: Mods = Mods::EMPTY;
#[no_mangle]
pub static mut HK_MODULE_INSTALLS: u32 = 0;
#[no_mangle]
pub static mut HK_MODULE_BG_INSTALLS: u32 = 0;
#[no_mangle]
pub static mut HK_MODULE_GATE_INSTALLS: u32 = 0;
#[no_mangle]
pub static mut HK_MODULE_EVICTIONS: u32 = 0;
#[no_mangle]
pub static mut HK_MODULE_GATE_HITS: u32 = 0;
#[no_mangle]
pub static mut HK_MODULE_GATE_MISSES: u32 = 0;
#[no_mangle]
pub static mut HK_MODULE_MISSING: u32 = 0;
#[no_mangle]
pub static mut HK_MODULE_BG_ABORTS: u32 = 0;
#[no_mangle]
pub static mut HK_MODULE_BG_NOROOM: u32 = 0;
#[no_mangle]
pub static mut HK_MODULE_POOL_USED: u32 = 0;
#[no_mangle]
pub static mut HK_MODULE_POOL_PEAK: u32 = 0;
#[no_mangle]
pub static mut HK_MODULE_GATE_HBLANKS: u32 = 0;
/// The last gate install's wait for its chunk's sectors, in HBlanks.
#[no_mangle]
pub static mut HK_MODULE_GATE_WAIT_HBLANKS: u32 = 0;
#[no_mangle]
pub static mut HK_MODULE_BG_FRAMES: u32 = 0;
#[no_mangle]
pub static mut HK_MODULE_TRAPS: u32 = 0;
/// Chunks read straight into the pool (code ahead of a gate, art after the
/// scene data or after a gate), and prop draws skipped because their room's
/// art had not arrived yet.
#[no_mangle]
pub static mut HK_MODULE_POOL_FETCHES: u32 = 0;
#[no_mangle]
pub static mut HK_MODULE_ART_LATE: u32 = 0;
/// Gates that had to read their room's art themselves, and the last one's cost.
#[no_mangle]
pub static mut HK_MODULE_GATE_ART_READS: u32 = 0;
#[no_mangle]
pub static mut HK_MODULE_GATE_ART_HBLANKS: u32 = 0;

extern "C" {
    static POOL_BASE: u8;
}

/// Where resident code lands when it calls a module that is not resident.
/// Nothing should: the accessors refuse first. Count it and stop loudly.
#[no_mangle]
pub extern "C" fn __hk_module_trap() -> ! {
    unsafe {
        HK_MODULE_TRAPS = HK_MODULE_TRAPS.saturating_add(1);
    }
    panic!("call into a code module that is not resident");
}

#[derive(Clone, Copy)]
struct Slot {
    offset: u32,
    bytes: u32,
    used: u32,
}
const EMPTY: Slot = Slot {
    offset: 0,
    bytes: 0,
    used: 0,
};
static mut SLOTS: [Slot; MODULE_COUNT] = [EMPTY; MODULE_COUNT];
/// The resident room (manifest index), for its art.
static mut CURRENT: usize = usize::MAX;
/// Modules the resident room's boss has given back (`retire_boss`): not wanted, not pinned, so the pool may reuse them. Empty from
/// each admission on.
static mut RETIRED: Mods = Mods::EMPTY;
/// Pool bytes a chunk read is landing in: (offset, bytes), bytes 0 when none.
static mut RESERVE: (u32, u32) = (0, 0);
static mut CLOCK: u32 = 0;

fn pinned() -> Mods {
    let scene = unsafe { CURRENT };
    if scene == usize::MAX { Mods::EMPTY } else { wanted(scene) }
}
fn pool() -> usize {
    unsafe { &raw const POOL_BASE as usize }
}
fn resident() -> Mods {
    unsafe { HK_MODULE_RESIDENT }
}
/// Module `m` is resident.
fn is_resident(m: usize) -> bool {
    resident().test(m)
}
fn slots() -> &'static mut [Slot; MODULE_COUNT] {
    unsafe { &mut *(&raw mut SLOTS) }
}
fn hblanks() -> u16 {
    psx_io::timers::counter(psx_io::timers::Timer::Timer1)
}

/// Room logic module `m` is resident: guard its entry points with this
/// where nothing should happen outside its room anyway.
pub fn loaded(m: usize) -> bool {
    resident().test(m) || ALWAYS.test(m)
}
/// Module `m` is resident and the resident room names it: a table two rooms carry in different modules is read from the
/// current room's, not from a neighbour's module that a prefetch or the last room left in the pool.
pub fn here(m: usize) -> bool {
    loaded(m) && pinned().test(m)
}
/// The code for actors of module `m` may run now.
pub fn require(m: usize) -> bool {
    if loaded(m) {
        return true;
    }
    unsafe {
        HK_MODULE_MISSING = HK_MODULE_MISSING.saturating_add(1);
    }
    false
}
/// Every module of the bitmask `m` is resident (an HKFSM03 tree's family modules); counts a miss otherwise.
pub fn require_all(m: Mods) -> bool {
    if loaded_all(m) {
        return true;
    }
    unsafe {
        HK_MODULE_MISSING = HK_MODULE_MISSING.saturating_add(1);
    }
    false
}
/// Every module of the bitmask `m` is resident, without counting a miss (a tick that simply waits for its room).
pub fn loaded_all(m: Mods) -> bool {
    m.and_not(resident().or(ALWAYS)).is_empty()
}
/// The modules `scene`'s rooms name: the low word is a table, the ids above 31 a short list of (scene, bits) rows.
/// One copy: the row scan unrolls, and every row was paid in each of the seven callers that had it inlined.
#[inline(never)]
pub fn scene_modules(scene: usize) -> Mods {
    let mut hi = 0;
    for &row in SCENE_MODULES_HI.iter() {
        if row >> 24 == scene as u32 {
            hi = row & 0x00ff_ffff;
        }
    }
    let wanted = Mods::from_words(SCENE_MODULES[scene], hi);
    if scene == unsafe { CURRENT } {
        wanted.and_not(unsafe { RETIRED })
    } else {
        wanted
    }
}
/// The resident room's boss has nothing left to do, so the modules the build names (`RETIRE_AFTER_BOSS`: Hornet's fight code once
/// she has gone and the Cloak is taken) are no longer wanted: the pool may take their place for the Knight's ability art
/// (`fx_fit`'s third row). They stay resident, and callable, until something needs the room. Idempotent; the next admission
/// wants them again.
pub fn retire_boss() {
    unsafe {
        if !RETIRED.or(RETIRE_AFTER_BOSS).and_not(RETIRED).is_empty() {
            // What the room asks for changes now (its boss's code leaves `wanted`, and the Knight's ability art is asked for
            // in its place, `fx_fit`'s third row), so a give-up recorded for the old ask must not stop the new one: the Shade's
            // art asked for beside the live boss as her fight ended found no room, and kept art_fx out after the Cloak.
            PF_GAVE_UP = (0, usize::MAX);
        }
        RETIRED = RETIRED.or(RETIRE_AFTER_BOSS);
    }
}
/// Carried data: (module, manifest scene) pairs gameplay asked for, which the
/// scene's gate loads like its own art (`carry`).
/// Every package host/code_modules.py `CARRIED` names can be asked for at once.
const CARRY_SLOTS: usize = 9;
static mut CARRIED: [(u8, u16); CARRY_SLOTS] = [(u8::MAX, u16::MAX); CARRY_SLOTS];
/// Per manifest scene, the pool sectors the optional carried packs (the Knight's ability art, `art_fx`,
/// `art_fx_spell`, `art_thorns`, `art_womb`, `art_spell` then `art_late`) may take beside the scene's own modules: byte 0 beside the Death and
/// respawn clips, byte 1 beside those and the Shade's art as well (the build's guarantee), byte 2 beside the Death and
/// respawn clips and the room less what its boss has given back (`retire_boss`). The build writes it into the image
/// (host/hk-build/module_publish.rs); until then every pack fits.
#[no_mangle]
pub static mut HK_FX_FIT: [u32; SCENE_MODULES.len()] = [0x00ff_ffff; SCENE_MODULES.len()];
/// The pool sectors each optional pack reserves, in the order above (written by the build like `HK_FX_FIT`). Kept in
/// `.data`: zero-initialised it would sit in `.bss`, which has no bytes in the image (the build's write landed on the
/// boot code linked over `.bss`'s load range, and `_start` clears `.bss` anyway).
#[no_mangle]
#[cfg_attr(target_arch = "mips", link_section = ".data.HK_FX_PACK_SECTORS")]
pub static mut HK_FX_PACK_SECTORS: [u8; 6] = [0; 6];
/// Of the optional packs `wants` asks for (bit k for pack k), the ones granted in `scene` now: taken in pack order while
/// they fit `HK_FX_FIT`'s light row, or its full row while the Shade's art is wanted there (`shade`), so a pack that
/// is not wanted never takes the room of one that is.
pub fn fx_fit(scene: usize, shade: bool, wants: u8) -> u8 {
    let fit = unsafe { HK_FX_FIT[scene] };
    let retired = scene == unsafe { CURRENT } && !unsafe { RETIRED }.is_empty();
    let row = if retired {
        2
    } else if shade {
        1
    } else {
        0
    };
    let mut room = (fit >> (8 * row)) & 0xff;
    let mut granted = 0;
    for (k, &sectors) in unsafe { &*(&raw const HK_FX_PACK_SECTORS) }.iter().enumerate() {
        if wants & (1 << k) != 0 && u32::from(sectors) <= room {
            granted |= 1 << k;
            room -= u32::from(sectors);
        }
    }
    // The placement guarantees the first four (owned) effects, including
    // combinations the old flat-pool budget could not admit.
    granted | (wants & 15)
}
/// Ask for carried data module `m` (one with its own chunk, host/code_modules.py
/// `CARRIED`) to be resident whenever manifest scene `scene` is, or for no scene
/// (`None`). A gate into that scene reads it with the scene's art; it is pinned
/// while the scene is current and evictable otherwise. Cheap: call it whenever
/// the answer may have changed.
#[cfg_attr(target_arch = "mips", optimize(size))]
#[inline(never)]
pub fn carry(m: usize, scene: Option<usize>) {
    let slots = unsafe { &mut *(&raw mut CARRIED) };
    let s = scene.map_or(u16::MAX, |s| s as u16);
    if let Some(e) = slots.iter_mut().find(|e| e.0 as usize == m) {
        e.1 = s;
        return;
    }
    if let Some(e) = slots.iter_mut().find(|e| e.0 == u8::MAX) {
        *e = (m as u8, s);
    }
}
/// Whether `m` is carried into manifest scene `scene`.
pub fn carried_into(m: usize, scene: usize) -> bool {
    unsafe { &*(&raw const CARRIED) }.iter().any(|&(k, s)| k as usize == m && s as usize == scene)
}
/// Every module `scene` needs: its rooms' own and what is carried into it.
#[cfg_attr(target_arch = "mips", optimize(size))]
#[inline(never)]
fn wanted(scene: usize) -> Mods {
    let mut w = scene_modules(scene);
    for &(m, s) in unsafe { &*(&raw const CARRIED) } {
        if m != u8::MAX && s as usize == scene {
            w.set(m as usize);
        }
    }
    w
}
/// The data modules of `m`: everything but code.
fn data_of(m: Mods) -> Mods {
    m.and_not(CODE_MASK)
}
/// The chunk that brings `scene` a missing data module: its own art chunk
/// first, then a carried module's.
fn missing_art_chunk(scene: usize) -> Option<usize> {
    let missing = data_of(wanted(scene)).and_not(resident());
    if missing.is_empty() {
        return None;
    }
    if !missing.and(scene_modules(scene)).is_empty() {
        if let Some(c) = art_chunk(scene) {
            return Some(c);
        }
    }
    (0..MODULE_COUNT)
        .find(|&m| missing.test(m) && MODULE_CHUNK[m] != u8::MAX)
        .map(|m| MODULE_CHUNK[m] as usize)
}
/// A resident data package's bytes (room art), or None while it is not.
pub fn data(m: usize) -> Option<&'static [u8]> {
    let bytes = bytes(m);
    if bytes.is_none() {
        unsafe {
            HK_MODULE_ART_LATE = HK_MODULE_ART_LATE.saturating_add(1);
        }
    }
    bytes
}
/// `data`, for art whose absence is expected and handled (a carried pack that is asked about before
/// it has arrived): no miss is counted.
pub fn bytes(m: usize) -> Option<&'static [u8]> {
    if !is_resident(m) {
        return None;
    }
    let s = slots()[m];
    Some(unsafe {
        core::slice::from_raw_parts(
            core::ptr::with_exposed_provenance::<u8>(address(s.offset)),
            s.bytes as usize,
        )
    })
}
/// A resident data package as writable memory: a room's state block (`art_hornet`), zeroed by its install. Null-free or None.
#[cfg(feature = "hornet")]
#[inline(never)]
pub fn data_mut(m: usize) -> Option<*mut u8> {
    if !is_resident(m) {
        return None;
    }
    let s = slots()[m];
    Some(core::ptr::with_exposed_provenance_mut::<u8>(address(s.offset)))
}
/// The family actors' room state block (`art_fsm_state`), zeroed by its install: None while the room's package is not resident.
#[inline(never)]
pub fn fsm_state_block() -> Option<*mut u8> {
    let s = slots()[ART_FSM_STATE];
    is_resident(ART_FSM_STATE).then(|| core::ptr::with_exposed_provenance_mut::<u8>(address(s.offset)))
}
/// The chunk that carries boot module `m` (the title's code), or None when the build links it resident.
pub const fn boot_chunk(m: usize) -> Option<usize> {
    let c = MODULE_CHUNK[m];
    if c == u8::MAX {
        None
    } else {
        Some(c as usize)
    }
}
/// Install boot module `m` from `chunk`, the staged bytes of the chunk that carries it: checked, then copied
/// into the pool and bound like any room's code. Nothing is pinned, so the first scene's modules may take
/// its place; `evict_boot` frees it earlier. True when the module is resident.
#[inline(never)]
pub fn install_boot(m: usize, chunk: &[u8]) -> bool {
    if is_resident(m) {
        return true;
    }
    let Some(c) = boot_chunk(m) else { return false };
    if chunk.len() != chunk_len(c) || chunk.as_ptr() as usize % 4 != 0 {
        return false;
    }
    let words = unsafe { core::slice::from_raw_parts(chunk.as_ptr().cast::<u32>(), chunk.len() / 4) };
    if hash(words, 0x811c_9dc5) != chunk_hash(c) {
        return false;
    }
    let Some(mut job) = find(words, m).and_then(|p| begin(p, Mods::EMPTY)) else {
        return false;
    };
    loop {
        match job.run(usize::MAX) {
            Ok(true) => return true,
            Ok(false) => {}
            Err(_) => return false,
        }
    }
}
/// Install code module `m` from its own chunk on the disc (host/code_modules.py `ON_DEMAND`, the development reset) now,
/// while a load bracket holds the drive: whatever pool fetch or background install is in flight is dropped, and the pool
/// keeps only the current room's code, so the room's art and carried packages may go (the pool fetch reads them again
/// after, `pool_service`). Nothing is pinned; `evict_boot` frees it. True when the module is resident.
#[inline(never)]
#[cfg_attr(target_arch = "mips", optimize(size))]
pub fn install_on_demand(m: usize) -> bool {
    if loaded(m) {
        return true;
    }
    let Some(c) = boot_chunk(m) else { return false };
    crate::disc::pool_cancel();
    if pf().state != Pf::Idle {
        pf_idle();
    }
    abort_background();
    let bytes = reserve_bytes(c);
    let keep = scene_modules(unsafe { CURRENT }).and(CODE_MASK);
    let Some(at) = allocate_in(bytes, keep, true) else {
        return false;
    };
    unsafe {
        RESERVE = (at, bytes);
        PF = PoolFetch {
            state: Pf::Want,
            kind: Kind::Code,
            scene: CURRENT,
            chunk: c,
            job: None,
        };
    }
    crate::disc::pool_read_begin(bytes as usize / 2048, Kind::Code);
    // Landed or dropped once the drive is done: the fetch checks and installs it, a slice at a time
    // with the pad polled between, as a gate does (`pool_gate`).
    crate::disc::pool_wait();
    while pf().state != Pf::Idle {
        crate::input::checkpoint();
        pool_service(POOL_WORDS * 4);
    }
    is_resident(m)
}
/// Free boot or on-demand module `m`'s pool bytes and point its import sites back at the trap.
#[inline(never)]
pub fn evict_boot(m: usize) {
    if is_resident(m) {
        evict(m);
    }
}
/// Every module `scene`'s actors need is resident.
pub fn all_resident(scene: usize) -> bool {
    scene_modules(scene).and_not(resident()).is_empty()
}
/// Every code module `scene`'s actors need is resident.
pub fn all_code_resident(scene: usize) -> bool {
    code_missing(scene).is_empty()
}
/// The code modules `scene` names that are not resident.
fn code_missing(scene: usize) -> Mods {
    scene_modules(scene).and(CODE_MASK).and_not(resident())
}
pub const fn code_chunk(scene: usize) -> Option<usize> {
    let c = SCENE_CODE[scene];
    if c == u8::MAX {
        None
    } else {
        Some(c as usize)
    }
}
/// The art chunk ending `scene`'s group (a package chunk id).
pub const fn art_chunk(scene: usize) -> Option<usize> {
    let c = SCENE_ART[scene];
    if c == u8::MAX {
        None
    } else {
        Some(c as usize)
    }
}
pub fn chunk_len(c: usize) -> usize {
    unsafe { core::ptr::read_volatile((&raw const HK_CODE_LEN).cast::<u32>().add(c)) as usize }
}
pub fn chunk_fnv(c: usize) -> u32 {
    unsafe { core::ptr::read_volatile((&raw const HK_CODE_FNV).cast::<u32>().add(c)) }
}
fn chunk_hash(c: usize) -> u32 {
    unsafe { core::ptr::read_volatile((&raw const HK_CODE_HASH).cast::<u32>().add(c)) }
}
/// Chunk `c` as the disc holds it: (bytes, FNV-1a), stored form if compressed.
pub fn disc_spec(c: usize) -> (usize, u32) {
    match stored_len(c) {
        0 => (chunk_len(c), chunk_fnv(c)),
        s => (s, stored_fnv(c)),
    }
}
fn stored_len(c: usize) -> usize {
    unsafe {
        core::ptr::read_volatile((&raw const HK_CODE_STORED_LEN).cast::<u32>().add(c)) as usize
    }
}
fn stored_fnv(c: usize) -> u32 {
    unsafe { core::ptr::read_volatile((&raw const HK_CODE_STORED_FNV).cast::<u32>().add(c)) }
}
/// Pool bytes a fetch of chunk `c` reserves: its packages, plus LZ4's
/// in-place margin when it ships compressed (host/code_modules.py
/// `art_reserve`, which checked the decode fits).
#[inline(never)]
#[cfg_attr(target_arch = "mips", optimize(size))]
fn reserve_bytes(c: usize) -> u32 {
    let (raw, stored) = (chunk_len(c), stored_len(c));
    if stored == 0 {
        return (raw.div_ceil(2048) * 2048) as u32;
    }
    ((raw + (stored >> 8) + 64).div_ceil(2048) * 2048).max(stored.div_ceil(2048) * 2048) as u32
}

/// A package inside a code chunk: module id, image words, fixup words.
struct Package {
    module: usize,
    image: *const u32,
    words: usize,
    fixups: *const u32,
    count: usize,
}
#[inline(never)]
fn package(words: &[u32]) -> Option<(Package, usize)> {
    let (checked, rest) = psx_residency::overlay::Package::parse(words).ok()?;
    if checked.id as usize >= MODULE_COUNT {
        return None;
    }
    Some((
        Package {
            module: checked.id as usize,
            image: checked.image.as_ptr(),
            words: checked.image.len(),
            fixups: checked.fixups.as_ptr(),
            count: checked.fixups.len(),
        },
        words.len() - rest.len(),
    ))
}
/// The package for module `m` in `chunk` (word aligned).
fn find(chunk: &[u32], m: usize) -> Option<Package> {
    let mut rest = chunk;
    while !rest.is_empty() {
        let (pkg, consumed) = package(rest)?;
        if pkg.module == m {
            return Some(pkg);
        }
        rest = &rest[consumed..];
    }
    None
}

/// Centre of the 64 KiB `lui` window holding `address`. A module never
/// straddles two (see `gap`), so one HI16 value serves all of it.
const fn window_of(address: u32) -> u32 {
    address.wrapping_add(0x8000) & 0xffff_0000
}
/// The pool's top bytes lent to the disc layer as a read buffer for spare-page prefetch
/// (`disc::Spill`): offset and length, length 0 when nothing is lent. Allocation steers around
/// it while anything else is free, and takes it back (stopping the reads into it) when not.
static mut CLAIM: (u32, u32) = (0, 0);
/// A background install's offset and length while it copies in, length 0 when none is. Its module is not resident
/// until it binds, so allocation does not see these bytes: a pool fetch planned onto them and lent reads wait until it is done (12-05: an
/// art fetch landed on the Toll module while it copied in, the Toll bound over the art, and the first Toll call ran it).
static mut INSTALLING: (u32, u32) = (0, 0);
/// Lend the pool's top `bytes` if no resident module or pending read sits there.
#[inline(never)]
#[cfg_attr(target_arch = "mips", optimize(size))]
pub fn claim_top(bytes: u32) -> Option<*mut u32> {
    let at = (POOL_BYTES as u32).checked_sub(bytes)?;
    if unsafe { INSTALLING.1 } != 0 {
        return None;
    }
    if unsafe { CLAIM.1 } != 0 {
        return (unsafe { CLAIM } == (at, bytes))
            .then(|| core::ptr::with_exposed_provenance_mut::<u32>(address(at)));
    }
    for (m, s) in slots().iter().enumerate() {
        if is_resident(m) && s.offset < at + bytes && at < s.offset + s.bytes {
            return None;
        }
    }
    let (r, rb) = unsafe { RESERVE };
    if rb != 0 && r < at + bytes && at < r + rb {
        return None;
    }
    unsafe {
        CLAIM = (at, bytes);
    }
    Some(core::ptr::with_exposed_provenance_mut::<u32>(address(at)))
}
/// Whether the pool's top `bytes` are free of resident modules and reads now.
#[inline(never)]
#[cfg_attr(target_arch = "mips", optimize(size))]
pub fn pool_has_room(bytes: u32) -> bool {
    let Some(at) = (POOL_BYTES as u32).checked_sub(bytes) else {
        return false;
    };
    if unsafe { INSTALLING.1 } != 0 {
        return false;
    }
    for (m, s) in slots().iter().enumerate() {
        if is_resident(m) && s.offset < at + bytes && at < s.offset + s.bytes {
            return false;
        }
    }
    let (r, rb) = unsafe { RESERVE };
    !(rb != 0 && r < at + bytes && at < r + rb)
}
/// Give the lent bytes back.
#[inline(never)]
#[cfg_attr(target_arch = "mips", optimize(size))]
pub fn release_claim() {
    unsafe {
        CLAIM = (0, 0);
    }
}
/// Take the lent bytes back for a module, after telling the disc layer to stop reading into them.
#[inline(never)]
#[cfg_attr(target_arch = "mips", optimize(size))]
fn reclaim() -> bool {
    if unsafe { CLAIM.1 } == 0 {
        return false;
    }
    crate::disc::spill_abort();
    release_claim();
    true
}
/// Lowest free offset that holds `bytes`, between the resident slots and
/// inside one `lui` window.
fn gap(bytes: u32) -> Option<u32> {
    gap_in(bytes, true)
}
/// `gap`, with `fenced` false for data, which no `lui` window binds.
fn gap_in(bytes: u32, fenced: bool) -> Option<u32> {
    if bytes == 0 {
        return Some(0);
    }
    if fenced && bytes > 0x1_0000 {
        // No window holds it: without this the search below moves from window to window for good. A code chunk bigger than a window
        // (the Hornet module with its fixups) is then never planned ahead of its gate; the gate stages and installs it.
        return None;
    }
    let mut at = 0u32;
    loop {
        let mut moved = false;
        let start = address(at) as u32;
        if fenced && window_of(start) != window_of(start + bytes - 1) {
            // Move to the next window's first byte.
            at = window_of(start)
                .wrapping_add(0x8000)
                .wrapping_sub(pool() as u32);
            moved = true;
        }
        for (m, s) in slots().iter().enumerate() {
            if is_resident(m) && s.offset < at + bytes && at < s.offset + s.bytes {
                at = s.offset + s.bytes;
                moved = true;
            }
        }
        let (r, rb) = unsafe { RESERVE };
        if rb != 0 && r < at + bytes && at < r + rb {
            at = r + rb;
            moved = true;
        }
        let (c, cb) = unsafe { CLAIM };
        if cb != 0 && c < at + bytes && at < c + cb {
            at = c + cb;
            moved = true;
        }
        if !moved {
            break;
        }
    }
    (at + bytes <= limit()).then_some(at)
}
/// Room for `bytes`, evicting least recently used modules outside `keep`.
#[inline(never)]
fn allocate(bytes: u32, keep: Mods) -> Option<u32> {
    allocate_in(bytes, keep, true)
}
/// `allocate`, unfenced for data (`gap_in`).
fn allocate_in(bytes: u32, keep: Mods, fenced: bool) -> Option<u32> {
    if let Some(at) = gap_in(bytes, fenced) {
        return Some(at);
    }
    if reclaim() {
        if let Some(at) = gap_in(bytes, fenced) {
            return Some(at);
        }
    }
    // Evict only the modules in one place that fits: one that keeps every
    // art package if there is such a place (art is shared by many rooms, grub
    // jars most of all, and costs a read at a gate), then the place whose most
    // recently used module is oldest, then the fewest modules. Evicting in
    // plain LRU order until a gap opens also drops modules nowhere near it.
    let mut best = Place {
        art: true,
        newest: u32::MAX,
        count: usize::MAX,
        victims: Mods::EMPTY,
        at: u32::MAX,
        fenced,
    };
    best.consider(0, bytes, keep);
    for m in 0..MODULE_COUNT {
        if is_resident(m) {
            best.consider(slots()[m].offset, bytes, keep);
            best.consider(slots()[m].offset + slots()[m].bytes, bytes, keep);
        }
    }
    let pool = pool() as u32;
    let mut w = window_of(pool).wrapping_add(0x8000);
    while w < pool + POOL_BYTES as u32 {
        best.consider(w - pool, bytes, keep);
        w = w.wrapping_add(0x1_0000);
    }
    let (r, rb) = unsafe { RESERVE };
    if rb != 0 {
        best.consider(r + rb, bytes, keep);
    }
    if best.at == u32::MAX {
        return None;
    }
    for m in 0..MODULE_COUNT {
        if best.victims.test(m) {
            evict(m);
        }
    }
    Some(best.at)
}
/// A candidate place for `allocate`: whether it evicts art, the newest module
/// it would evict, how many, which, and where.
struct Place {
    art: bool,
    newest: u32,
    count: usize,
    victims: Mods,
    at: u32,
    fenced: bool,
}
impl Place {
    #[inline(never)]
    fn consider(&mut self, at: u32, bytes: u32, keep: Mods) {
        let start = address(at) as u32;
        if bytes == 0
            || at >= POOL_BYTES as u32
            || at + bytes > limit()
            || (self.fenced && window_of(start) != window_of(start + bytes - 1))
        {
            return;
        }
        let (r, rb) = unsafe { RESERVE };
        if rb != 0 && r < at + bytes && at < r + rb {
            return;
        }
        let (c, cb) = unsafe { CLAIM };
        if cb != 0 && c < at + bytes && at < c + cb {
            return;
        }
        let (mut victims, mut newest, mut count) = (Mods::EMPTY, 0u32, 0usize);
        for (m, s) in slots().iter().enumerate() {
            if is_resident(m) && s.offset < at + bytes && at < s.offset + s.bytes {
                if keep.test(m) {
                    return;
                }
                victims.set(m);
                newest = newest.max(s.used);
                count += 1;
            }
        }
        let art = !data_of(victims).is_empty();
        if (art, newest, count) < (self.art, self.newest, self.count) {
            *self = Place {
                art,
                newest,
                count,
                victims,
                at,
                fenced: self.fenced,
            };
        }
    }
}
fn bind(m: usize, address: Option<u32>) {
    let range = unsafe {
        core::ptr::read_volatile((&raw const HK_MODULE_IMPORT_RANGE).cast::<u32>().add(m))
    };
    let (first, count) = ((range & 0xffff) as usize, (range >> 16) as usize);
    let trap = __hk_module_trap as usize as u32;
    for i in first..first + count {
        let [site, info] = unsafe {
            core::ptr::read_volatile((&raw const HK_MODULE_IMPORTS).cast::<[u32; 2]>().add(i))
        };
        let target = address.map_or(trap, |a| a + (info & 0xfffff));
        // Bound, every target is in the pool's window; unbound, the trap's.
        let window = window_of(address.unwrap_or(trap));
        let p = core::ptr::with_exposed_provenance_mut::<u32>(site as usize);
        unsafe {
            let w = p.read_volatile();
            p.write_volatile(match info >> 28 {
                J26 => (w & 0xfc00_0000) | ((target >> 2) & 0x03ff_ffff),
                HI16 => (w & 0xffff_0000) | (window >> 16),
                LO16 => (w & 0xffff_0000) | (target.wrapping_sub(window) & 0xffff),
                _ => target,
            });
        }
    }
}
/// Flush the instruction cache with no DMA channel running. A `cache_control`
/// write that changes the bus bits while a list walk is live makes the next
/// instruction fetch return the DMA's word on silicon (the Quake PSX freeze of
/// 2026-10-22), and module eviction and installation run mid-frame, where the
/// previous frame's walk can still own the channel when its textures miss the
/// texture cache. Waiting takes only the pad polls that fall due, never a
/// service, so it cannot re-enter the caller.
#[inline(never)]
fn flush_instruction_cache_idle() {
    #[cfg(target_arch = "mips")]
    while crate::render::dma_pending() {
        crate::input::poll_only();
    }
    psx_rt::cache::flush_instruction_cache();
}
fn evict(m: usize) {
    bind(m, None);
    flush_instruction_cache_idle();
    unsafe {
        HK_MODULE_RESIDENT.clear(m);
        if slots()[m].offset < POOL_BYTES as u32 {
            HK_MODULE_POOL_USED -= slots()[m].bytes;
        }
        HK_MODULE_EVICTIONS = HK_MODULE_EVICTIONS.saturating_add(1);
    }
}

/// One install, run in steps so the background path can spread it over
/// frames: copy, fix up, bind.
struct Install {
    module: usize,
    at: u32,
    step: usize,
    pkg: Package,
}
impl Install {
    /// Up to `budget` words of work; true when the module is resident.
    fn run(&mut self, budget: usize) -> Result<bool, psx_residency::overlay::Error> {
        let dst = core::ptr::with_exposed_provenance_mut::<u32>(address(self.at));
        let words = self.pkg.words;
        let address = address(self.at) as u32;
        if words != 0 {
            psx_residency::overlay::placement(
                address,
                (words * 4) as u32,
                self.module < CODE_MODULES,
            )?;
        }
        let mut left = budget;
        while left > 0 && self.step < words {
            let n = left.min(words - self.step);
            unsafe {
                core::ptr::copy_nonoverlapping(
                    self.pkg.image.add(self.step),
                    dst.add(self.step),
                    n,
                );
            }
            self.step += n;
            left -= n;
        }
        let linked = LINK_BASE + LINK_STRIDE * self.module as u32;
        while left > 0 && self.step < words + self.pkg.count {
            let f = unsafe { self.pkg.fixups.add(self.step - words).read() };
            let p = unsafe { dst.add(((f & 0x0fff_ffff) / 4) as usize) };
            unsafe {
                let w = p.read();
                p.write(psx_residency::overlay::relocate(
                    w,
                    f >> 28,
                    linked,
                    address,
                    f & 0x0fff_ffff,
                )?);
            }
            self.step += 1;
            left -= 1;
        }
        if self.step < words + self.pkg.count {
            return Ok(false);
        }
        bind(self.module, Some(address));
        flush_instruction_cache_idle();
        unsafe {
            CLOCK += 1;
            slots()[self.module] = Slot {
                offset: self.at,
                bytes: (words * 4) as u32,
                used: CLOCK,
            };
            HK_MODULE_RESIDENT.set(self.module);
            if self.at < POOL_BYTES as u32 {
                HK_MODULE_POOL_USED += (words * 4) as u32;
            }
            HK_MODULE_POOL_PEAK = HK_MODULE_POOL_PEAK.max(HK_MODULE_POOL_USED);
            HK_MODULE_INSTALLS = HK_MODULE_INSTALLS.saturating_add(1);
        }
        Ok(true)
    }
}
fn begin(pkg: Package, keep: Mods) -> Option<Install> {
    let at = allocate((pkg.words * 4) as u32, keep)?;
    // Nothing is resident until bound: a gate install runs to the end before the next placement, and a background one
    // holds pool fetches and lent reads off until it binds (`INSTALLING`).
    Some(Install {
        module: pkg.module,
        at,
        step: 0,
        pkg,
    })
}

/// Word FNV-1a, as host/code_modules.py `word_hash`.
fn hash(words: &[u32], h: u32) -> u32 {
    let mut hash = psx_pack::WordFnv32::from_state(h);
    hash.update(words);
    hash.finish()
}

// ---- background: install the predicted room's code from the prefetch.

enum Bg {
    Idle,
    Verify {
        scene: usize,
        gen: u32,
        done: usize,
        h: u32,
    },
    Install {
        scene: usize,
        gen: u32,
        job: Install,
    },
}
static mut BG: Bg = Bg::Idle;
static mut BG_DONE: (usize, u32) = (usize::MAX, 0);
/// A room whose background install gave up (no room, bad chunk): its
/// prefetch reads the whole group and the gate installs.
static mut GAVE_UP: usize = usize::MAX;
pub fn gave_up(scene: usize) -> bool {
    unsafe { GAVE_UP == scene }
}
const VERIFY_WORDS: usize = 2048;
const INSTALL_WORDS: usize = 1024;
/// At a gate the screen is black and no frame is waiting: one slice of an install does
/// this many times the in-game budget (still a few milliseconds, well inside a VBlank).
static mut AT_GATE: bool = false;
fn gate_scale() -> usize {
    // HK_NO_GATE_SLICES: study builds keep the in-game budget at a gate.
    if unsafe { AT_GATE } && option_env!("HK_NO_GATE_SLICES").is_none() {
        4
    } else {
        1
    }
}

fn bg() -> &'static mut Bg {
    unsafe { &mut *(&raw mut BG) }
}
fn abort_background() {
    if let Bg::Install { .. } | Bg::Verify { .. } = bg() {
        unsafe {
            HK_MODULE_BG_ABORTS = HK_MODULE_BG_ABORTS.saturating_add(1);
        }
    }
    *bg() = Bg::Idle;
    unsafe {
        INSTALLING = (0, 0);
    }
}

/// Once per frame. While the drive prefetches the group of the gate the
/// Knight is approaching, check its code chunk as it lands and install the
/// modules it holds that are not resident, a slice of work per frame.
pub fn service() {
    pool_service(POOL_WORDS * gate_scale());
    unsafe {
        CARRY_SETTLED = true;
    }
    let Some((scene, gen, base, landed)) = crate::disc::code_prefetch() else {
        if !matches!(bg(), Bg::Idle) {
            abort_background();
        }
        return;
    };
    let Some(c) = code_chunk(scene) else { return };
    let len = chunk_len(c);
    if matches!(bg(), Bg::Idle) {
        let missing = code_missing(scene);
        if missing.is_empty() || unsafe { BG_DONE } == (scene, gen) || landed < len {
            return;
        }
        *bg() = Bg::Verify {
            scene,
            gen,
            done: 0,
            h: 0x811c_9dc5,
        };
    }
    let chunk = unsafe { core::slice::from_raw_parts(base.cast::<u32>(), len / 4) };
    unsafe {
        HK_MODULE_BG_FRAMES = HK_MODULE_BG_FRAMES.saturating_add(1);
    }
    match bg() {
        Bg::Idle => {}
        Bg::Verify {
            scene: s,
            gen: g,
            done,
            h,
        } => {
            if (*s, *g) != (scene, gen) {
                abort_background();
                return;
            }
            let n = (VERIFY_WORDS * gate_scale()).min(chunk.len() - *done);
            *h = hash(&chunk[*done..*done + n], *h);
            *done += n;
            if *done == chunk.len() {
                if *h != chunk_hash(c) {
                    unsafe {
                        BG_DONE = (scene, gen);
                        GAVE_UP = scene;
                    }
                    abort_background();
                    return;
                }
                next_background(scene, gen, chunk);
            }
        }
        Bg::Install {
            scene: s,
            gen: g,
            job,
        } => {
            if (*s, *g) != (scene, gen) {
                abort_background();
                return;
            }
            let done = match job.run(INSTALL_WORDS * gate_scale()) {
                Ok(done) => done,
                Err(_) => {
                    unsafe {
                        GAVE_UP = scene;
                    }
                    abort_background();
                    return;
                }
            };
            if done {
                unsafe {
                    HK_MODULE_BG_INSTALLS = HK_MODULE_BG_INSTALLS.saturating_add(1);
                }
                next_background(scene, gen, chunk);
            }
        }
    }
}
fn next_background(scene: usize, gen: u32, chunk: &[u32]) {
    unsafe {
        INSTALLING = (0, 0);
    }
    let want = scene_modules(scene).and(CODE_MASK);
    let missing = code_missing(scene);
    let Some(m) = (0..CODE_MODULES).find(|&m| missing.test(m)) else {
        *bg() = Bg::Idle;
        unsafe {
            BG_DONE = (scene, gen);
        }
        return;
    };
    // Never evict the room the Knight is in, nor what this room needs.
    match find(chunk, m).and_then(|p| begin(p, pinned().or(want))) {
        Some(job) => {
            unsafe {
                INSTALLING = (job.at, (job.pkg.words * 4) as u32);
            }
            *bg() = Bg::Install { scene, gen, job }
        }
        None => {
            unsafe {
                HK_MODULE_BG_NOROOM = HK_MODULE_BG_NOROOM.saturating_add(1);
                BG_DONE = (scene, gen);
                GAVE_UP = scene;
            }
            *bg() = Bg::Idle;
        }
    }
}

/// The start of a gate admission into `scene`, before anything moves the
/// prefetched bytes: finish a background install for this room, drop any
/// other one.
pub fn gate_begin(scene: usize) {
    unsafe {
        AT_GATE = true;
    }
    gate_begin_run(scene);
    close_lease(scene);
    unsafe {
        AT_GATE = false;
    }
}
fn gate_begin_run(scene: usize) {
    pool_gate(scene);
    loop {
        crate::input::checkpoint();
        match bg() {
            Bg::Idle => return,
            Bg::Verify { scene: s, .. } | Bg::Install { scene: s, .. } if *s != scene => {
                abort_background();
                return;
            }
            _ => {}
        }
        let before = resident();
        service();
        if matches!(bg(), Bg::Idle) && resident() == before {
            return;
        }
    }
}

/// The admission of `scene`: its modules resident and pinned. `chunk` stages
/// the scene's code chunk when something is missing (the gate-time path).
pub fn admit(scene: usize, chunk: impl FnOnce() -> Option<&'static [u8]>) -> bool {
    // Code only: the room's art is read at the end of the gate (admit_art).
    unsafe {
        RETIRED = Mods::EMPTY;
    }
    let want = scene_modules(scene).and(CODE_MASK);
    unsafe {
        CURRENT = scene;
        CLOCK += 1;
        GAVE_UP = usize::MAX;
    }
    for m in 0..MODULE_COUNT {
        if wanted(scene).and(resident()).test(m) {
            slots()[m].used = unsafe { CLOCK };
        }
    }
    if want.is_empty() {
        return true;
    }
    if want.and_not(resident()).is_empty() {
        unsafe {
            HK_MODULE_GATE_HITS = HK_MODULE_GATE_HITS.saturating_add(1);
        }
        return true;
    }
    unsafe {
        HK_MODULE_GATE_MISSES = HK_MODULE_GATE_MISSES.saturating_add(1);
    }
    let t0 = hblanks();
    let Some(bytes) = chunk() else {
        fail(AdmitFail::Chunk);
        return false;
    };
    let t1 = hblanks();
    unsafe {
        HK_MODULE_GATE_WAIT_HBLANKS = t1.wrapping_sub(t0) as u32;
    }
    let Some(c) = code_chunk(scene) else {
        fail(AdmitFail::Chunk);
        return false;
    };
    if bytes.len() != chunk_len(c) || bytes.as_ptr() as usize % 4 != 0 {
        fail(AdmitFail::Length);
        return false;
    }
    let words =
        unsafe { core::slice::from_raw_parts(bytes.as_ptr().cast::<u32>(), bytes.len() / 4) };
    // In blocks with a pad service between them: the Hornet chunk is 17,000 words, and one pass over it plus the install of
    // her module outlasted two VBlanks in the gap before the first poll of the load.
    let mut h = 0x811c_9dc5;
    for block in words.chunks(INSTALL_STEP) {
        h = hash(block, h);
        crate::input::checkpoint();
    }
    if h != chunk_hash(c) {
        fail(AdmitFail::Hash);
        return false;
    }
    // True only once every wanted module is resident.
    let ok = install_missing(scene, want, words);
    // Free the art's place `install_missing` held: the gate's art read plans its own.
    if pf().state == Pf::Idle {
        release();
    }
    if !ok {
        return false;
    }
    unsafe {
        HK_MODULE_GATE_HBLANKS = hblanks().wrapping_sub(t1) as u32;
    }
    true
}
/// Why the last gate admission failed (`AdmitFail`), 0 while none has. The load reports any of them as
/// `LoadError::Checksum` (disc.rs `prepare_code`); this says which.
#[no_mangle]
pub static mut HK_MODULE_ADMIT_FAIL: u8 = 0;
#[derive(Clone, Copy)]
#[repr(u8)]
enum AdmitFail {
    /// The scene's code chunk could not be staged, or the scene has none.
    Chunk = 1,
    /// The staged chunk's length or alignment is not the build's.
    Length = 2,
    /// The staged chunk's word hash is not the build's.
    Hash = 3,
    /// A wanted module is not in the chunk, or the chunk does not parse.
    NotInChunk = 4,
    /// No place in the pool, even after starting over with only this room's code.
    NoPlace = 5,
    /// A fix-up could not be applied (`psx_residency::overlay::Error`).
    Relocate = 6,
}
fn fail(reason: AdmitFail) {
    unsafe {
        HK_MODULE_ADMIT_FAIL = reason as u8;
    }
}
/// Words of install work (copy or fix-up) or hash between two pad services on the gate path: about 20,000 cycles of each.
const INSTALL_STEP: usize = 4096;
/// Installs the wanted modules missing from the pool, largest first (first fit decreasing), each at the lowest
/// place `allocate` finds. When one finds no place beside what is resident, the pool starts over with only this
/// room's code, again largest first: from an empty pool that order packs every room's modules into the pool's
/// `lui` windows, which the build proves for each room (host/hk-build module_publish.rs). In module order it did
/// not (12-05: Fungus1_09's seven modules, 142,716 of 148,992 B, left the Mosquito and the actor FSM nowhere).
// Out of line and at size (dev 8 MiB fit, 12-05): gate-time only, its cost is the copy and fix-ups.
#[inline(never)]
#[cfg_attr(target_arch = "mips", optimize(size))]
fn install_missing(scene: usize, want: Mods, words: &[u32]) -> bool {
    // The room's own art is read after the gate (`admit_art`), but takes its place here, in size order among the code,
    // held as the reservation (the pool fetch is idle) until the code is in; `admit` frees it. Placed after the code it
    // found the code spread over what earlier rooms left (12-05: the False Knight's husks found no place in his arena and
    // his minions never came). Reapply the same art reservation after a restart.
    let mut art = match art_chunk(scene) {
        Some(c) if pf().state == Pf::Idle && art_missing(scene) => {
            reserve_bytes(c)
        }
        _ => 0,
    };
    let mut restarted = false;
    loop {
        let missing = want.and_not(resident());
        if missing.is_empty() {
            release();
            if room_ready(scene) {
                return true;
            }
            if restarted {
                fail(AdmitFail::NoPlace);
                return false;
            }
            restarted = true;
            clear_room();
            art = art_chunk(scene).map_or(0, reserve_bytes);
            continue;
        }
        let Some(pkg) = largest(words, missing).and_then(|m| find(words, m)) else {
            fail(AdmitFail::NotInChunk);
            return false;
        };
        if art > (pkg.words * 4) as u32 {
            if let Some(at) = allocate_in(art, pinned(), false) {
                unsafe {
                    RESERVE = (at, art);
                }
            }
            art = 0;
        }
        let Some(mut job) = begin(pkg, want) else {
            if restarted {
                fail(AdmitFail::NoPlace);
                return false;
            }
            restarted = true;
            clear_room();
            art = art_chunk(scene).map_or(0, reserve_bytes);
            continue;
        };
        loop {
            match job.run(INSTALL_STEP) {
                Ok(true) => break,
                Ok(false) => crate::input::checkpoint(),
                Err(_) => {
                    fail(AdmitFail::Relocate);
                    return false;
                }
            }
        }
        unsafe {
            HK_MODULE_GATE_INSTALLS = HK_MODULE_GATE_INSTALLS.saturating_add(1);
        }
        crate::input::checkpoint();
    }
}
/// The largest package in `chunk` whose module is in `missing`; the first of equals (the chunk lists modules in id
/// order, as the build's check assumes). None when one is not there or the chunk does not parse.
fn largest(chunk: &[u32], missing: Mods) -> Option<usize> {
    let mut rest = chunk;
    let (mut best, mut words) = (None, 0);
    while !rest.is_empty() {
        let (pkg, consumed) = package(rest)?;
        if missing.test(pkg.module) && (best.is_none() || pkg.words > words) {
            (best, words) = (Some(pkg.module), pkg.words);
        }
        rest = &rest[consumed..];
    }
    best
}

// ---- pool fetch: a room's code chunk (ahead of its gate) or art chunk
// (after the scene data, or after its gate) read by the drive straight into
// the pool, checked, then installed where it landed: no arena slack used,
// nothing copied unless an image would cross a `lui` window.

/// What a pool fetch brings: a code chunk (installed and bound) or an art chunk (data).
#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Code,
    Art,
}
#[derive(Clone, Copy, PartialEq)]
enum Pf {
    Idle,
    Want,
    Reading,
    Landed,
    Decode,
    Verify { done: usize, h: u32 },
    Install { at: usize },
}
/// The in-place decode of a compressed chunk the pool fetch landed.
static mut PF_DECODER: Option<crate::room_decode::Decoder> = None;
struct PoolFetch {
    state: Pf,
    kind: Kind,
    scene: usize,
    chunk: usize,
    job: Option<Install>,
}
static mut PF: PoolFetch = PoolFetch {
    state: Pf::Idle,
    kind: Kind::Code,
    scene: usize::MAX,
    chunk: 0,
    job: None,
};
/// The last (kind, scene) a fetch gave up on, so it is not tried again until
/// the next admission, or until the room's boss retires (`retire_boss`).
static mut PF_GAVE_UP: (u8, usize) = (0, usize::MAX);
const POOL_WORDS: usize = 1024;
fn pf() -> &'static mut PoolFetch {
    unsafe { &mut *(&raw mut PF) }
}
fn release() {
    unsafe {
        RESERVE = (0, 0);
    }
}
fn pf_idle() {
    release();
    let p = pf();
    crate::gate_probe::event(13, p.scene as u32, (p.kind as u32) << 8 | match p.state { Pf::Idle => 0, Pf::Want => 1, Pf::Reading => 2, Pf::Landed => 3, Pf::Decode => 4, Pf::Verify { .. } => 5, Pf::Install { .. } => 6 });
    p.state = Pf::Idle;
    p.job = None;
    unsafe {
        PF_DECODER = None;
    }
}

/// The code of `scene` is resident or on its way into the pool, so neither
/// the prefetch nor the gate needs its code chunk's sectors.
pub fn code_coming(scene: usize) -> bool {
    let p = pf();
    p.kind == Kind::Code && p.scene == scene && p.state != Pf::Idle
}
/// Plan a fetch of `scene`'s code if it is not resident (called with the
/// prefetch's predicted room, before the prefetch is planned).
pub fn plan_code(scene: usize) {
    if pf().state != Pf::Idle || code_missing(scene).is_empty() {
        return;
    }
    if let Some(c) = code_chunk(scene) {
        plan(Kind::Code, scene, c, false);
    }
}
fn plan(kind: Kind, scene: usize, c: usize, gate: bool) {
    if unsafe { PF_GAVE_UP } == (kind as u8, scene) {
        return;
    }
    let bytes = reserve_bytes(c);
    let keep = pinned().or(wanted(scene));
    let mut at = match if kind == Kind::Art { lease(scene, c) } else { Ok(None) } {
        Err(()) => return,
        Ok(Some(offset)) => Some(offset),
        Ok(None) => allocate_in(bytes, keep, kind == Kind::Code),
    };
    // At a gate the room's own art comes before what is carried into it: when the carried packs already resident (the
    // Shade's art, the Knight's ability art) leave no place for it, they may go too, and the gate reads them back after it
    // where they fit (`admit_art`). Hornet's art found no place beside them on the way in from Fungus1_21, and her fight
    // never started.
    if at.is_none() && gate && kind == Kind::Art && art_chunk(scene) == Some(c) {
        at = allocate_in(bytes, scene_modules(scene), false);
    }
    let (i, n) = unsafe { INSTALLING };
    match at {
        // On a background install's bytes: not yet, a later frame plans again.
        Some(at) if n != 0 && i < at + bytes && at < i + n => {}
        Some(at) => {
            unsafe {
                RESERVE = (at, bytes);
            }
            let p = pf();
            *p = PoolFetch {
                state: Pf::Want,
                kind,
                scene,
                chunk: c,
                job: None,
            };
        }
        None => unsafe {
            PF_GAVE_UP = (kind as u8, scene);
            if kind == Kind::Code {
                GAVE_UP = scene;
            }
        },
    }
}
/// The drive asks for a pool read when it is free (code first, then art,
/// both before the room prefetch).
#[inline(never)]
pub fn pool_want(code: bool) -> Option<(*mut u32, usize, usize)> {
    let p = pf();
    if p.state != Pf::Want || (p.kind == Kind::Code) != code {
        return None;
    }
    p.state = Pf::Reading;
    let (at, bytes) = unsafe { RESERVE };
    unsafe {
        HK_MODULE_POOL_FETCHES = HK_MODULE_POOL_FETCHES.saturating_add(1);
    }
    // A compressed chunk is read into the reservation's last sectors: its
    // stored bytes then end where the in-place decode wants them.
    let sectors = match stored_len(p.chunk) {
        0 => bytes as usize / 2048,
        s => s.div_ceil(2048),
    };
    let skip = bytes as usize - sectors * 2048;
    Some((
        core::ptr::with_exposed_provenance_mut::<u32>(address(at) + skip),
        sectors,
        p.chunk,
    ))
}
pub fn pool_landed(ok: bool) {
    let p = pf();
    if p.state != Pf::Reading {
        return;
    }
    if ok {
        p.state = Pf::Landed;
    } else {
        let (k, s) = (p.kind, p.scene);
        pf_idle();
        unsafe {
            PF_GAVE_UP = (k as u8, s);
        }
    }
}
/// Check and install a landed chunk, up to `budget` words of work.
#[inline(never)]
fn pool_service(budget: usize) {
    let p = pf();
    if p.state == Pf::Idle {
        if unsafe { AT_GATE } {
            return;
        }
        // After a gate, the room's own art; ahead of one, the next room's.
        let current = unsafe { CURRENT };
        if current != usize::MAX && art_missing(current) {
            if let Some(c) = missing_art_chunk(current) {
                plan(Kind::Art, current, c, false);
            }
        } else if let Some(next) = crate::disc::predicted_scene().filter(|&n| n != current) {
            if art_missing(next)
                && (code_missing(next).is_empty()
                    || code_chunk(next).is_none())
            {
                if let Some(c) = missing_art_chunk(next) {
                    plan(Kind::Art, next, c, false);
                }
            }
        }
        return;
    }
    let (at, _) = unsafe { RESERVE };
    let len = chunk_len(p.chunk);
    // Only borrow the verified raw extent after the DMA/decode phases.
    let raw_words = || unsafe {
        core::slice::from_raw_parts(
            core::ptr::with_exposed_provenance::<u32>(address(at)),
            len / 4,
        )
    };
    let mut left = budget;
    while left > 0 {
        match p.state {
            Pf::Idle | Pf::Want | Pf::Reading => return,
            Pf::Landed if stored_len(p.chunk) != 0 => {
                // Decode in place: the stored bytes end the reservation's
                // slice; the decoder checks their hash, and the raw packages
                // land at the reservation's front.
                let (stored, bytes) = (stored_len(p.chunk), unsafe { RESERVE.1 } as usize);
                let start = bytes - stored.div_ceil(2048) * 2048;
                unsafe {
                    PF_DECODER = Some(
                        crate::room_decode::Decoder::new_bytes(
                            stored,
                            stored_fnv(p.chunk),
                            len,
                            chunk_fnv(p.chunk),
                        )
                        .at(start),
                    );
                }
                p.state = Pf::Decode;
            }
            Pf::Decode => {
                let (stored, bytes) = (stored_len(p.chunk), unsafe { RESERVE.1 } as usize);
                let end = bytes - stored.div_ceil(2048) * 2048 + stored;
                let arena = unsafe {
                    core::slice::from_raw_parts_mut(
                        core::ptr::with_exposed_provenance_mut::<u8>(address(at)),
                        end,
                    )
                };
                let step = unsafe {
                    (*(&raw mut PF_DECODER))
                        .as_mut()
                        .map(|d| d.step(arena, left))
                };
                left = 0;
                match step {
                    Some(Ok(None)) => return,
                    Some(Ok(Some(n))) if n == len => {
                        unsafe {
                            PF_DECODER = None;
                        }
                        p.state = Pf::Install { at: 0 };
                        if budget != usize::MAX {
                            return;
                        }
                        left = usize::MAX;
                    }
                    _ => {
                        unsafe {
                            PF_DECODER = None;
                        }
                        let (k, s) = (p.kind, p.scene);
                        pf_idle();
                        unsafe {
                            PF_GAVE_UP = (k as u8, s);
                        }
                        return;
                    }
                }
            }
            Pf::Landed => {
                p.state = Pf::Verify {
                    done: 0,
                    h: 0x811c_9dc5,
                }
            }
            Pf::Verify { done, h } => {
                let words = raw_words();
                let n = left.min(words.len() - done);
                let h = hash(&words[done..done + n], h);
                left -= n;
                if done + n < words.len() {
                    p.state = Pf::Verify { done: done + n, h };
                    continue;
                }
                if h != chunk_hash(p.chunk) {
                    let (k, s) = (p.kind, p.scene);
                    pf_idle();
                    unsafe {
                        PF_GAVE_UP = (k as u8, s);
                    }
                    return;
                }
                p.state = Pf::Install { at: 0 };
            }
            Pf::Install { at: w } => {
                let words = raw_words();
                if let Some(job) = p.job.as_mut() {
                    let done = match job.run(left) {
                        Ok(done) => done,
                        Err(_) => {
                            let (k, s) = (p.kind, p.scene);
                            pf_idle();
                            unsafe {
                                PF_GAVE_UP = (k as u8, s);
                            }
                            return;
                        }
                    };
                    left = left.saturating_sub(left.min(1024));
                    if !done {
                        return;
                    }
                    unsafe {
                        HK_MODULE_BG_INSTALLS = HK_MODULE_BG_INSTALLS.saturating_add(1);
                    }
                    p.job = None;
                    continue;
                }
                // The next package that is not resident.
                if w == words.len() {
                    pf_idle();
                    return;
                }
                let Some((pkg, consumed)) = words.get(w..).and_then(package) else {
                    let (k, s) = (p.kind, p.scene);
                    pf_idle();
                    unsafe {
                        PF_GAVE_UP = (k as u8, s);
                    }
                    return;
                };
                let (m, n) = (pkg.module, pkg.words);
                if at >= limit() && (w != 0 || consumed != words.len() || pkg.count != 0 ||
                    m >= MODULE_COUNT || m < CODE_MODULES || MODULE_CHUNK[m] as usize != p.chunk) {
                    pf_idle();
                    return;
                }
                p.state = Pf::Install { at: w + consumed };
                if is_resident(m) {
                    continue;
                }
                let image = address(at) as u32 + 4 * (w as u32 + 5);
                p.job = if n == 0
                    || m >= CODE_MODULES
                    || window_of(image) == window_of(image + 4 * n as u32 - 1)
                {
                    // In place: the image is already where it will run.
                    Some(Install {
                        module: m,
                        at: image.wrapping_sub(pool() as u32),
                        step: n,
                        pkg,
                    })
                } else {
                    begin(pkg, pinned().or(wanted(p.scene)))
                };
                if p.job.is_none() {
                    let (k, s) = (p.kind, p.scene);
                    pf_idle();
                    unsafe {
                        PF_GAVE_UP = (k as u8, s);
                    }
                    return;
                }
            }
        }
    }
}
/// A gate into `scene` begins: a fetch for this room finishes now, any other
/// one is dropped (its read is waited for first: the drive owns the bytes).
fn pool_gate(scene: usize) {
    // This room's code or art is worth waiting for (a room's art is ready on
    // its first faded-in frame: no pop-in); another room's read is not.
    let mine = pf().scene == scene;
    if pf().state == Pf::Reading {
        if mine {
            crate::disc::pool_wait();
        } else {
            crate::disc::pool_cancel();
        }
    }
    let p = pf();
    match p.state {
        Pf::Idle => {}
        Pf::Want => pf_idle(),
        _ if !mine => pf_idle(),
        _ => {
            // A pool slice at a time with the pad polled between: the whole chunk in one
            // call (usize::MAX) decoded for most of a frame and carried a poll over a VBlank.
            while pf().state != Pf::Idle {
                crate::input::checkpoint();
                pool_service(POOL_WORDS * gate_scale());
            }
        }
    }
    unsafe {
        PF_GAVE_UP = (0, usize::MAX);
    }
}
/// What gameplay carries was looked at since a fight began (`hold_carry`, `service`).
static mut CARRY_SETTLED: bool = true;
/// A boss fight is starting and will take the drive: until the next `service` has planned the
/// fetches of what the fight carries, the song must not start (`fetch_pending`).
pub fn hold_carry() {
    unsafe {
        CARRY_SETTLED = false;
    }
}
/// A pool fetch still needs the drive (planned, or reading).
#[cfg_attr(target_arch = "mips", optimize(size))]
#[inline(never)]
pub fn fetch_pending() -> bool {
    if unsafe { !CARRY_SETTLED } || matches!(pf().state, Pf::Want | Pf::Reading) {
        return true;
    }
    // Carried data the current scene asked for and that is not here yet is a fetch about to be planned
    // (the Death clip behind the Shade's art ahead of a boss song, which then holds the drive for the
    // whole fight), unless the pool had no room for it.
    let current = unsafe { CURRENT };
    current != usize::MAX
        && unsafe { PF_GAVE_UP } != (Kind::Art as u8, current)
        && unsafe { &*(&raw const CARRIED) }.iter().any(|&(m, s)| {
            m != u8::MAX
                && s as usize == current
                && !is_resident(m as usize)
                && MODULE_CHUNK[m as usize] != u8::MAX
        })
}
/// Some of `scene`'s art is not resident.
pub fn art_missing(scene: usize) -> bool {
    !data_of(wanted(scene)).and_not(resident()).is_empty()
}
/// Start reading `scene`'s art into the pool if it is missing and the drive's
/// pool fetch is free: called by the gate once the group's last sector has
/// landed, so the read overlaps the scene decode. The art chunk follows the
/// group on the disc, so it starts where the gate's own read ended.
pub fn art_begin(scene: usize) -> bool {
    if !art_missing(scene) || pf().state != Pf::Idle {
        return false;
    }
    let Some(c) = missing_art_chunk(scene) else {
        return false;
    };
    unsafe {
        PF_GAVE_UP = (0, usize::MAX);
    }
    plan(Kind::Art, scene, c, true);
    if pf().state != Pf::Want {
        return false;
    }
    crate::disc::pool_read_begin(unsafe { RESERVE.1 } as usize / 2048, Kind::Art);
    true
}
/// The end of an admission: the room's art, if any is not resident yet,
/// landed (or read now) and installed, so the props are there on the first
/// faded-in frame. False when it could not be installed.
// At size (dev 8 MiB fit, 12-05): gate-time only, its cost is the read.
#[inline(never)]
#[cfg_attr(target_arch = "mips", optimize(size))]
pub fn admit_art(scene: usize) -> bool {
    if !art_missing(scene) {
        return true;
    }
    let t0 = hblanks();
    // The room's art chunk, then each carried package, one fetch at a time.
    for _ in 0..1 + CARRY_SLOTS {
        if !art_missing(scene) {
            break;
        }
        let mine = pf().kind == Kind::Art && pf().scene == scene && pf().state != Pf::Idle;
        if !mine && !art_begin(scene) {
            return false;
        }
        crate::disc::pool_wait();
        while pf().state != Pf::Idle {
            crate::input::checkpoint();
            pool_service(POOL_WORDS * if option_env!("HK_NO_GATE_SLICES").is_none() { 4 } else { 1 });
        }
    }
    unsafe {
        HK_MODULE_GATE_ART_READS = HK_MODULE_GATE_ART_READS.saturating_add(1);
        HK_MODULE_GATE_ART_HBLANKS = hblanks().wrapping_sub(t0) as u32;
    }
    !art_missing(scene)
}

// Diagnostic linker input only. A first pass reserves this exact table with
// invalid descriptors. Bind the second pass to the final transports and
// require hk-loan-inputs --verify-guest before running a diagnostic.
// The file holds the coverage arena the table was planned against, then the table (loan_layout.rs
// `Plan::source`): disc.rs sizes COVERAGE_BUFFER from the first, so a table cannot be linked beside another arena.
const ROOM_LOAN_PLAN: (usize, [[u8; 11]; SCENE_MODULES.len()]) = include!(env!("HK_ROOM_LOANS_RS"));
/// The coverage arena in bytes: at least the cook's largest bank (disc.rs checks), more when a room needs whole
/// loan sectors there to place its carried packs.
pub const LOAN_COVERAGE_BYTES: usize = ROOM_LOAN_PLAN.0;
#[no_mangle]
pub static HK_ROOM_LOANS: [[u8; 11]; SCENE_MODULES.len()] = ROOM_LOAN_PLAN.1;
static mut OPEN_SCENE: usize = usize::MAX;
static mut LIMIT: u32 = POOL_BYTES as u32;
#[inline(always)]
fn address(at: u32) -> usize {
    // Offsets into the two lower arenas wrap at the guest pointer width.
    (pool() as u32).wrapping_add(at) as usize
}
fn limit() -> u32 {
    unsafe { LIMIT }
}
fn particle_bytes(scene: usize) -> usize {
    if matches!(crate::disc::SCENE_MANIFEST[scene].scene_id, 69 | 73) {
        crate::world::particles::EXTRA_BYTES
    } else {
        0
    }
}
pub fn lease_bytes() -> usize {
    let i = unsafe { OPEN_SCENE };
    if i == usize::MAX {
        0
    } else {
        HK_ROOM_LOANS[i][10] as usize * 2048 + particle_bytes(i)
    }
}
#[inline(never)]
#[cfg_attr(target_arch = "mips", optimize(size))]
fn fixed(scene: usize, m: usize) -> Option<u32> {
    let item = HK_ROOM_LOANS[scene][m - ART_SHADE];
    let (base, end) = match item >> 6 {
        0 => (pool(), pool() + POOL_BYTES),
        1 => crate::disc::suffix(scene, false),
        2 => crate::disc::suffix(scene, true),
        _ => return None,
    };
    // Check the planner's scene high-water mark independently before
    // lending the interval above it to the room's particle bank.
    let end = if item >> 6 == 1 {
        end.min(base + HK_ROOM_LOANS[scene][10] as usize * 2048)
    } else {
        end
    };
    let start = base + 2048 * (item as usize & 63);
    let c = MODULE_CHUNK[m] as usize;
    if start + reserve_bytes(c) as usize > end || (item < 64 && start < pool() + limit() as usize) {
        return None;
    }
    Some(start.wrapping_sub(pool()) as u32)
}
#[inline(never)]
#[cfg_attr(target_arch = "mips", optimize(size))]
fn lease(scene: usize, c: usize) -> Result<Option<u32>, ()> {
    for m in ART_SHADE..MODULE_COUNT {
        if MODULE_CHUNK[m] as usize != c {
            continue;
        }
        if unsafe { OPEN_SCENE } != scene {
            return Err(());
        }
        let at = fixed(scene, m).ok_or(())?;
        if at < POOL_BYTES as u32 {
            let bytes = reserve_bytes(c);
            let (a, n) = unsafe { CLAIM };
            if n != 0 && a < at + bytes && at < a + n {
                reclaim();
            }
            // Death and wake use the same place. In two scenes the Shade
            // shares space with cheat-only art. Refuse a live conflict.
            for j in ART_SHADE..MODULE_COUNT {
                let s = slots()[j];
                if is_resident(j) && s.offset < at + bytes && at < s.offset + s.bytes {
                    if pinned().test(j) {
                        return Err(());
                    }
                    evict(j);
                }
            }
        }
        return Ok(Some(at));
    }
    Ok(None)
}
fn clear_room() {
    release();
    reclaim();
    for m in 0..MODULE_COUNT {
        if is_resident(m) {
            evict(m)
        }
    }
}
#[inline(never)]
fn room_ready(scene: usize) -> bool {
    let Some(c) = art_chunk(scene) else {
        return true;
    };
    let room = scene_modules(scene);
    data_of(room).and_not(resident()).is_empty()
        || allocate_in(reserve_bytes(c), room, false).is_some()
}
#[inline(never)]
#[cfg_attr(target_arch = "mips", optimize(size))]
fn close_lease(scene: usize) {
    crate::world::particles::detach();
    unsafe {
        OPEN_SCENE = usize::MAX;
        LIMIT = if scene == usize::MAX {
            POOL_BYTES as u32
        } else {
            HK_ROOM_LOANS[scene][9] as u32 * 2048
        };
    }
    for m in 0..MODULE_COUNT {
        if !is_resident(m) {
            continue;
        }
        let s = slots()[m];
        if m >= ART_SHADE {
            if scene == usize::MAX
                || s.offset >= POOL_BYTES as u32
                || fixed(scene, m) != Some(s.offset - 20)
            {
                evict(m);
            }
        } else if s.offset + s.bytes > limit() {
            evict(m)
        }
    }
    // Before the disc decides whether it can skip the code chunk.
    if scene != usize::MAX && all_code_resident(scene) && !room_ready(scene) {
        clear_room();
    }
}
pub fn cancel_lease() {
    pool_gate(usize::MAX);
    close_lease(usize::MAX);
}
pub fn open_lease(scene: usize) -> bool {
    for m in ART_SHADE..MODULE_COUNT {
        if HK_ROOM_LOANS[scene][m - ART_SHADE] != 255 && fixed(scene, m).is_none() {
            return false;
        }
    }
    let extra = particle_bytes(scene);
    if extra != 0 {
        let (base, end) = crate::disc::suffix(scene, false);
        let used = HK_ROOM_LOANS[scene][10] as usize * 2048;
        if base % 4 != 0 || used + extra > end.saturating_sub(base) {
            return false;
        }
        // All fixed room leases are below this interval. lease_bytes
        // includes it when the disc decides how much tail it can prefetch.
        unsafe { crate::world::particles::attach((base + used) as *mut u8) };
    }
    unsafe {
        OPEN_SCENE = scene;
    }
    true
}
