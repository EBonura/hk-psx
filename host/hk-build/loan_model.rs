// The simulation substitutes host buffers and synchronous transitions for disc DMA.
// The allocator and lease functions come from the guest at compile time.
fn bytes(c: usize) -> (usize, usize, usize) {
    *CHUNKS
        .iter()
        .find(|v| MODULE_CHUNK[v.0] as usize == c)
        .unwrap()
}
fn chunk_len(c: usize) -> usize {
    if c >= 1000 {
        ART[c - 1000] as usize
    } else {
        bytes(c).1
    }
}
fn stored_len(c: usize) -> usize {
    if c >= 1000 {
        0
    } else {
        bytes(c).2
    }
}
#[derive(Copy, Clone)]
struct Slot {
    offset: u32,
    bytes: u32,
    used: u32,
}
static mut S: [Slot; MODULE_COUNT] = [Slot {
    offset: 0,
    bytes: 0,
    used: 0,
}; MODULE_COUNT];
// The guest tracks residency outside its slots. Allocation can query
// this bitmap while it walks the slots without aliasing the slot borrow.
static mut PRESENT: [bool; MODULE_COUNT] = [false; MODULE_COUNT];
fn slots() -> &'static mut [Slot; MODULE_COUNT] {
    unsafe { &mut *(&raw mut S) }
}
fn evict(m: usize) {
    unsafe { PRESENT[m] = false }
}
fn is_resident(m: usize) -> bool {
    unsafe { PRESENT[m] }
}
fn pool_gate(_: usize) {}

mod disc {
    use super::*;
    #[derive(Clone, Copy)]
    pub struct Scene { pub scene_id: usize }
    pub const SCENE_MANIFEST: [Scene; ROOM_COUNT] = {
        let mut rows = [Scene { scene_id: 0 }; ROOM_COUNT];
        let mut i = 0;
        while i < ROOM_COUNT {
            rows[i].scene_id = SCENE_IDS[i];
            i += 1;
        }
        rows
    };
    pub fn suffix(i: usize, coverage: bool) -> (usize, usize) {
        let t = coverage as usize;
        let start = BASE[t] + END[i][t];
        (start, BASE[t] + ARENA_BYTES[t])
    }
}
mod world {
    pub mod particles {
        pub use crate::particle_lease::EXTRA_BYTES;
        static mut START: Option<usize> = None;
        pub unsafe fn attach(p: *mut u8) {
            assert_eq!(start(), None);
            START = Some(p as usize);
        }
        pub fn start() -> Option<usize> {
            unsafe { START }
        }
        pub fn detach() {
            unsafe { START = None }
        }
    }
}

fn check_bank(i: usize) {
    let used = HK_ROOM_LOANS[i][10] as usize * 2048;
    let (base, end) = disc::suffix(i, false);
    let needed = matches!(SCENE_IDS[i], 69 | 73);
    let bytes = if needed { particle_lease::EXTRA_BYTES } else { 0 };
    assert_eq!(world::particles::start(), needed.then_some(base + used));
    assert_eq!(lease_bytes(), used + bytes);
    assert!(base + lease_bytes() <= end, "scene {i}: overlapping particle lease");
    if needed {
        assert_eq!((base + used) % 4, 0);
    }
}
#[derive(Clone, Copy)]
struct Mods(u64);
impl Mods {
    const EMPTY: Self = Self(0);
    fn is_empty(self) -> bool {
        self.0 == 0
    }
    fn set(&mut self, m: usize) {
        self.0 |= 1 << m;
    }
    fn test(self, m: usize) -> bool {
        self.0 >> m & 1 != 0
    }
}
fn data_of(ms: Mods) -> Mods {
    Mods(ms.0 & (u64::MAX << CODE_MODULES))
}
fn reclaim() -> bool {
    let c = unsafe { CLAIM.1 != 0 };
    unsafe { CLAIM = (0, 0) };
    c
}
fn release() {
    unsafe { RESERVE = (0, 0) }
}
fn scene_modules(i: usize) -> Mods {
    let mut m = Mods::EMPTY;
    for &k in CODE_MODS[i].iter().chain(ART_MODS[i]) {
        m.set(k)
    }
    m
}
impl Mods {
    fn and_not(self, b: Mods) -> Mods {
        Mods(self.0 & !b.0)
    }
}
fn resident() -> Mods {
    let mut m = Mods::EMPTY;
    for k in 0..MODULE_COUNT {
        if is_resident(k) {
            m.set(k)
        }
    }
    m
}
fn all_code_resident(i: usize) -> bool {
    CODE_MODS[i].iter().all(|&m| is_resident(m))
}
fn art_chunk(i: usize) -> Option<usize> {
    (ART[i] > 0).then_some(1000 + i)
}
static mut PIN: Mods = Mods::EMPTY;
fn pinned() -> Mods {
    unsafe { PIN }
}

static mut CLAIM: (u32, u32) = (0, 0);
static mut RESERVE: (u32, u32) = (0, 0);
fn put(m: usize, at: u32, age: u32) {
    unsafe { PRESENT[m] = true }
    slots()[m] = Slot {
        offset: at,
        bytes: SIZES[m],
        used: age,
    };
}
fn transition(i: usize, age: u32, mode: u32) -> Result<(), usize> {
    close_lease(i);
    assert_eq!(world::particles::start(), None);
    assert_eq!(lease_bytes(), 0);
    let mut code = Mods::EMPTY;
    for &m in CODE_MODS[i] {
        code.set(m)
    }
    let mut room = code;
    for &m in ART_MODS[i] {
        room.set(m)
    }
    let mut keep = room;
    for m in ART_SHADE..MODULE_COUNT {
        if mode & (1 << ((m - ART_SHADE) as u32)) != 0 {
            keep.set(m)
        }
    }
    unsafe { PIN = keep };
    for m in 0..MODULE_COUNT {
        if keep.test(m) && is_resident(m) {
            slots()[m].used = age;
        }
    }
    let mut art = if (CODE_MODULES..MODULE_COUNT).any(|m| keep.test(m) && !is_resident(m)) {
        ART[i]
    } else {
        0
    };
    for restart in 0..2 {
        let mut ok = true;
        for &m in CODE_MODS[i] {
            if is_resident(m) {
                continue;
            }
            if art > SIZES[m] {
                if let Some(at) = allocate_in(art, keep, false) {
                    unsafe {
                        RESERVE = (at, art);
                    }
                }
                art = 0;
            }
            if let Some(at) = allocate(SIZES[m], code) {
                put(m, at, age)
            } else {
                ok = false;
                break;
            }
        }
        unsafe { RESERVE = (0, 0) }
        if ok && room_ready(i) {
            break;
        }
        if restart == 1 {
            return Err(100);
        }
        for m in 0..MODULE_COUNT {
            evict(m)
        }
        art = ART[i];
    }
    assert!(open_lease(i));
    check_bank(i);
    if ART_MODS[i].iter().any(|&m| !is_resident(m)) {
        let mut at = allocate_in(ART[i], keep, false)
            .or_else(|| allocate_in(ART[i], room, false))
            .ok_or(101usize)?;
        for &m in ART_MODS[i] {
            if !is_resident(m) {
                put(m, at + 20, age)
            }
            at += SIZES[m] + 20;
        }
    }
    for m in ART_SHADE..MODULE_COUNT {
        if keep.test(m) && !is_resident(m) {
            let at = lease(i, MODULE_CHUNK[m] as usize)
                .unwrap()
                .or_else(|| allocate_in(RES[m], keep, false))
                .ok_or(m)?;
            put(m, at + 20, age);
        }
    }
    for m in 0..MODULE_COUNT {
        if keep.test(m) {
            assert!(is_resident(m))
        }
    }
    if !keeps_reserve(i, keep) {
        return Err(RESERVE_BROKEN);
    }
    if !code_in_one_window() {
        return Err(WINDOW_STRADDLE);
    }
    Ok(())
}
/// A code module binds its HI16/LO16 pairs against one `lui` window (game/src/modules.rs `bind`), so none may cross a
/// window boundary. The guest's allocator keeps that (`gap_in` with `fenced`); this checks every resident code module
/// against the boundary arithmetic written out here, not the guest's `window_of`, so a fault in the guest's fence
/// is caught rather than replayed.
const WINDOW_STRADDLE: usize = 98;
fn code_in_one_window() -> bool {
    (0..CODE_MODULES).all(|m| {
        let s = slots()[m];
        if !is_resident(m) || s.bytes == 0 || s.offset >= POOL_BYTES as u32 {
            return true;
        }
        let first = pool() as u32 + s.offset;
        let last = first + s.bytes - 1;
        (first + 0x8000) >> 16 == (last + 0x8000) >> 16
    })
}
/// The 4 KiB reserve (loan_layout.rs `RESERVE`, the publisher's pool - 0x1000): what scene `i` pins in the pool, its
/// code, its art's reservation and the carried packs placed there, leaves 4096 pool bytes free.
const RESERVE_BROKEN: usize = 99;
fn keeps_reserve(i: usize, keep: Mods) -> bool {
    let mut pinned = 0;
    let mut art = false;
    for m in 0..MODULE_COUNT {
        if !keep.test(m) || !is_resident(m) || slots()[m].offset >= POOL_BYTES as u32 {
            continue;
        }
        if m < CODE_MODULES {
            pinned += SIZES[m] as usize;
        } else if m < ART_SHADE {
            art = true;
        } else {
            pinned += RES[m] as usize;
        }
    }
    if art {
        pinned += ART[i] as usize;
    }
    pinned + 4096 <= POOL_BYTES
}
/// Every carried set the guest can want in each scene, from its own functions: the Knight's ability art
/// `fx_fit` grants for each of the 64 requests on this image's tables (game/src/frame.rs `carry_ability_art`),
/// with and without the Shade's art, without a clip, with the Death clip and with the respawn clips (never both:
/// frame.rs `carry_streamed_art`), and in the boss's room once she has retired. Each set is what the guest's
/// `wanted` returns after those `carry` calls, as the pack bits transition() takes.
fn modes() -> Vec<Vec<u32>> {
    let packs = [ART_FX, ART_FX_SPELL, ART_THORNS, ART_WOMB, ART_SPELL, ART_LATE];
    let mut all = Vec::new();
    for i in 0..ROOM_COUNT {
        let mut room = Vec::new();
        let boss = !Mods(scene_modules(i).0 & RETIRE_AFTER_BOSS.0).is_empty();
        for retired in [false, true] {
            if retired && !boss {
                continue;
            }
            for shade in [false, true] {
                for wants in 0..64u8 {
                    for clip in 0..3 {
                        unsafe {
                            CURRENT = i;
                            RETIRED = if retired { RETIRE_AFTER_BOSS } else { Mods::EMPTY };
                        }
                        for m in ART_SHADE..MODULE_COUNT {
                            carry(m, None);
                        }
                        let granted = fx_fit(i, shade, wants);
                        assert_eq!(granted & !wants, 0, "fx_fit granted a pack nobody asked for");
                        carry(ART_SHADE, shade.then_some(i));
                        carry(ART_DEATH, (clip == 1).then_some(i));
                        carry(ART_WAKE, (clip == 2).then_some(i));
                        for (k, &m) in packs.iter().enumerate() {
                            carry(m, (granted >> k & 1 != 0).then_some(i));
                        }
                        let want = wanted(i);
                        assert_eq!(Mods(want.0 & ((1u64 << ART_SHADE) - 1)).0, scene_modules(i).0);
                        let mut mask = 0u32;
                        for m in ART_SHADE..MODULE_COUNT {
                            if want.test(m) {
                                mask |= 1 << (m - ART_SHADE);
                            }
                        }
                        room.push(mask);
                    }
                }
            }
        }
        all.push(room);
    }
    unsafe {
        CURRENT = usize::MAX;
        RETIRED = Mods::EMPTY;
    }
    all
}
fn main() {
    let modes = modes();
    let mut fail = [0; 102];
    const _: () = assert!(RESERVE_BROKEN < 100 && RESERVE_BROKEN >= MODULE_COUNT);
    const _: () = assert!(WINDOW_STRADDLE < 100 && WINDOW_STRADDLE >= MODULE_COUNT && WINDOW_STRADDLE != RESERVE_BROKEN);
    // Negative: the check refuses a code module laid across a window boundary inside the pool, and passes the same
    // module placed to end on the boundary. The model must not prove a layout this check cannot see.
    {
        // The pool offsets where a window ends (addresses 0x....8000), and the largest code module that fits across one.
        let boundaries: Vec<u32> = (1..=POOL_BYTES as u32)
            .filter(|&at| (pool() as u32 + at) & 0xffff == 0x8000)
            .collect();
        let (m, boundary) = (0..CODE_MODULES)
            .flat_map(|m| boundaries.iter().map(move |&b| (m, b)))
            .filter(|&(m, b)| SIZES[m] >= 2 && b >= SIZES[m] && b + SIZES[m] <= POOL_BYTES as u32)
            .max_by_key(|&(m, _)| SIZES[m])
            .expect("a window boundary inside the pool with room for a code module on both sides");
        cancel_lease();
        for j in 0..MODULE_COUNT {
            evict(j)
        }
        put(m, boundary - SIZES[m] / 2, 0);
        assert!(!code_in_one_window(), "a code module across a lui window boundary was not refused");
        put(m, boundary - SIZES[m], 0);
        assert!(code_in_one_window(), "a code module ending on a lui window boundary was refused");
        evict(m);
        println!("negative case refused: code module {m} across the window boundary at pool offset {boundary}");
    }
    // The guest's `fixed` refuses a pool slot that starts under the open lease's limit (the room's own space). The plan
    // never asks for one, so nothing below reaches that refusal: test it directly on every pool-placed carried pack of
    // this image's plan, with the limit moved over the slot's start and then onto it.
    {
        let mut cases = 0;
        for i in 0..ROOM_COUNT {
            for m in ART_SHADE..MODULE_COUNT {
                let item = HK_ROOM_LOANS[i][m - ART_SHADE];
                if item >= 64 {
                    continue;
                }
                for j in 0..MODULE_COUNT {
                    evict(j)
                }
                close_lease(i);
                assert!(open_lease(i));
                let at = fixed(i, m).unwrap_or_else(|| panic!("scene {i} pack {m}: the plan's slot is refused"));
                let planned = unsafe { LIMIT };
                unsafe { LIMIT = at + 1 };
                assert_eq!(fixed(i, m), None, "scene {i} pack {m}: a slot under the limit was accepted");
                unsafe { LIMIT = at };
                assert_eq!(fixed(i, m), Some(at), "scene {i} pack {m}: a slot starting on the limit was refused");
                unsafe { LIMIT = planned };
                cancel_lease();
                cases += 1;
            }
        }
        assert!(cases > 0);
        println!("negative cases refused: {cases} pool slots moved under the lease limit");
    }
    let mut checked = 0;
    for i in 0..ROOM_COUNT {
        cancel_lease();
        for m in 0..MODULE_COUNT {
            evict(m)
        }
        transition(i, 1, 0).unwrap();
        let mut age = 1;
        for &mask in &modes[i] {
            age += 1;
            let mut keep = scene_modules(i);
            for m in ART_SHADE..MODULE_COUNT {
                if mask & (1 << (m - ART_SHADE)) != 0 {
                    keep.set(m)
                }
            }
            unsafe { PIN = keep };
            for m in ART_SHADE..MODULE_COUNT {
                if !keep.test(m) {
                    continue;
                }
                if !is_resident(m) {
                    let at = lease(i, MODULE_CHUNK[m] as usize)
                        .expect("no overlapping live slots")
                        .expect("static placement");
                    for j in 0..MODULE_COUNT {
                        if is_resident(j) {
                            let s = slots()[j];
                            assert!(
                                s.offset + s.bytes <= at || at + RES[m] <= s.offset,
                                "scene {i} {j} {m}"
                            );
                        }
                    }
                    put(m, at + 20, age);
                }
                assert_eq!(fixed(i, m), Some(slots()[m].offset - 20));
            }
            assert!(keep.and_not(resident()).is_empty());
            assert!(keeps_reserve(i, keep), "scene {i} mask {mask}: the 4 KiB reserve");
            assert!(code_in_one_window(), "scene {i} mask {mask}: code across a lui window");
            checked += 1;
        }
    }
    assert_eq!(checked, GRANT_STATES);
    println!("{} grant states including in-scene swaps", checked);
    for mask in [219, 0] {
        for i in 0..ROOM_COUNT {
            cancel_lease();
            for m in 0..MODULE_COUNT {
                evict(m)
            }
            transition(i, 1, mask).unwrap_or_else(|e| panic!("cold {i} cannot fit {e}"));
            let cold = *slots();
            let cold_mask = unsafe { PRESENT };
            for j in 0..ROOM_COUNT {
                if i == j {
                    continue;
                }
                *slots() = cold;
                unsafe { PRESENT = cold_mask };
                if let Err(n) = transition(j, 2, 219) {
                    if fail[n] < 2 {
                        println!("source mask {mask}, {i} to {j} failed at {n}");
                    }
                    fail[n] += 1;
                }
            }
        }
    }
    println!(
        "2x{ROOM_COUNT}x{} warm scenarios, {} failed",
        ROOM_COUNT - 1,
        fail.iter().sum::<u32>()
    );
    assert!(fail.iter().all(|&n| n == 0));
    let mut state = 1408347u32;
    let mut rnd = |max: usize| {
        state = state.wrapping_mul(1664525).wrapping_add(1013904223);
        (state as usize >> 8) % max
    };
    let mut claims = 0;
    let mut prefetched = 0;
    let mut current = Mods::EMPTY;
    cancel_lease();
    for m in 0..MODULE_COUNT {
        evict(m)
    }
    for age in 0..250_000 {
        let j = rnd(ROOM_COUNT);
        let mode = modes[j][rnd(modes[j].len())];
        let predicted = if rnd(3) == 0 { rnd(ROOM_COUNT) } else { j };
        // Simulate any subset of code prefetch completing before a gate.
        for &m in CODE_MODS[predicted] {
            if rnd(2) == 0 || is_resident(m) {
                continue;
            }
            if let Some(at) = allocate(SIZES[m], current) {
                put(m, at, age);
                prefetched += 1;
            }
        }
        let top = POOL_BYTES as u32 - 16384;
        if (0..MODULE_COUNT).all(|m| {
            !is_resident(m)
                || slots()[m].offset >= POOL_BYTES as u32
                || slots()[m].offset + slots()[m].bytes <= top
        }) && rnd(2) == 0
        {
            unsafe { CLAIM = (top, 16384) }
            claims += 1;
        }
        if let Err(m) = transition(j, age, mode) {
            panic!("failed scene {j} age {age} pack {m} mask {mode}")
        }
        current = unsafe { PIN };
        assert!(code_in_one_window(), "handoff {age}: code across a lui window");
        for m in 0..MODULE_COUNT {
            if !is_resident(m) {
                continue;
            }
            let v = slots()[m];
            for k in 0..m {
                if !is_resident(k) {
                    continue;
                }
                let s = slots()[k];
                assert!(v.offset + v.bytes <= s.offset || s.offset + s.bytes <= v.offset);
            }
        }
        unsafe { CLAIM = (0, 0) }
    }
    println!("250000 continuous handoffs, {prefetched} simulated speculative code placements, {claims} top claims");
    for (m, n) in fail.iter().enumerate() {
        if *n > 0 {
            println!("module {m} {n}")
        }
    }
}
