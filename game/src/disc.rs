//! Exclusive scene-gate loading or joint bootstrap residency. Each admitted
//! scene keeps immutable spatial views; only an exclusive select() at a drained,
//! blacked-out scene transition may reclaim the arena and replace static art.
use crate::room_decode::{Decoder, Error as DecodeError};
use hk_format::coverage::{CoverageValidation, CoverageView, Expected as CoverageExpected};
use hk_format::{Room, Scene, WorldMeta};
use psx_core::abi::cd_op;
use psx_core::link as core_cd;
use psx_pack::cd::{SECTOR_WORDS, WORLD_PACK_DEFAULT_LBA};
use psx_pack::{parse_entry, parse_header, PackEntry, SECTOR_BYTES};
/// The loader's names for the SDK's one-transfer CD engine with a sector count
/// (`psx_cdstream::counted`): one read or head park at a time, its progress while sectors land,
/// cancel, and the hand-off of the controller to the polled XA player. The engine stores one
/// sector per CD interrupt from the dispatcher, on the dispatcher's own stack, so a scene group's
/// sectors keep landing while the loader decodes the ones before them. A read a room load waits
/// for is tried again for as long as it takes (`psx_cdstream::required`).
mod cd_stream {
    use psx_cdstream::{counted, required, Config, IrqMaskPolicy, Request, SubmitError};
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Status {
        Idle,
        Busy,
        Done,
        Failed(u32),
    }
    /// 600 VBlanks without progress fail a transfer. The CD source is open only while a request
    /// runs, so the polled XA player has the controller to itself whenever the engine is idle.
    const CONFIG: Config = Config {
        timeout_vblanks: 600,
        irq_mask_policy: IrqMaskPolicy::OnlyWhileBusy,
        ..Config::DEFAULT
    };
    /// `sectors_landed()` already counted in `HK_CD_SECTORS_READ`.
    static mut SEEN: u32 = 0;
    /// The latest failure's code, kept for the gates (walks, pins, gatetool, hkperf); 0 while
    /// no transfer has failed. The engine's own `last_error()` clears at the next submit.
    #[no_mangle]
    pub static mut HK_CD_STREAM_ERROR: u32 = 0;
    #[inline(never)]
    #[cfg_attr(not(test), optimize(size))]
    fn submit(request: Request) -> Result<(), u32> {
        match required::start(request) {
            Ok(()) => Ok(()),
            Err(SubmitError::QueueFull) => Err(0xfc00_0000),
            Err(_) => Err(0xfd00_0000),
        }
    }
    /// Read `count` sectors from program-relative `lba` into `destination`.
    ///
    /// # Safety
    /// `destination` is word aligned, holds `count` sectors and is neither read nor written
    /// until `status` leaves `Busy`.
    pub unsafe fn start(destination: *mut u32, count: usize, lba: u32) -> Result<(), u32> {
        // SAFETY: the caller's contract above is `new_raw`'s.
        submit(unsafe { Request::new_raw(lba, count as u32, destination) })
    }
    /// Leave the head next to `lba` (reads the sector before it).
    pub fn park(lba: u32) -> Result<(), u32> {
        submit(Request::park(lba))
    }
    /// Sectors of the current request stored so far. Out of line, as `status`: each is called
    /// from a dozen places in the loader.
    #[inline(never)]
    pub fn received() -> usize {
        required::received() as usize
    }
    /// Take a failed read's next step (`psx_cdstream::required::retry`). From a room load's waits only.
    #[inline(always)]
    pub fn retry() {
        if required::retry() {
            crate::scene_transition::tell(required::notice());
        }
    }
    /// Requests accepted so far, parks included.
    pub fn starts() -> u32 {
        counted::submissions()
    }
    /// Stop the current request at its next sector; `status` stays `Busy` until the drive paused.
    pub fn cancel() {
        required::cancel();
    }
    /// `Done` (a cancel included) and `Failed` only once the drive has stopped, so the next
    /// `start` is accepted.
    #[inline(never)]
    pub fn status() -> Status {
        // The handler's sectors join the polled ones in HK_CD_SECTORS_READ here, at the
        // loader's next look (every load loop asks until the transfer is over).
        let landed = counted::sectors_landed();
        // SAFETY: one thread; the interrupt handler never touches these.
        unsafe {
            super::HK_CD_SECTORS_READ =
                super::HK_CD_SECTORS_READ.wrapping_add(landed.wrapping_sub(SEEN));
            SEEN = landed;
        }
        match required::status(super::load_waits()) {
            psx_cdstream::Status::Idle => Status::Idle,
            psx_cdstream::Status::Done => Status::Done,
            // A cancel ends Failed with no error code: the loader counts it as Done.
            psx_cdstream::Status::Failed => match counted::last_error() {
                0 => Status::Done,
                code => {
                    // SAFETY: one thread; the interrupt handler never touches it.
                    unsafe { HK_CD_STREAM_ERROR = code };
                    Status::Failed(code)
                }
            },
            _ => Status::Busy,
        }
    }
    /// Take the engine over from the polled title-time reader (once, from the main stack).
    pub fn install() {
        let _ = required::install(CONFIG);
    }
    /// Whether the polled XA player may use the controller: nothing in flight and the drive
    /// stopped (the source is closed then).
    pub fn idle() -> bool {
        required::is_idle()
    }
}
// The manifest with its atlas rows reduced to the facts a row cannot derive (host/hk-build/guest_manifest.rs):
// `ATLAS_STORED_LEN`, `ATLAS_STORED_FNV`, `ATLAS_RAW_FNV` and `SCENE_ATLAS_PALETTES`; `atlas` expands a row.
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../data/scene_manifest_guest.rs"
));
/// The atlas rows of the manifest, every scene's together.
pub const ATLAS_COUNT: usize = ATLAS_STORED_LEN.len();
const _: () = assert!(ATLAS_STORED_FNV.len() == ATLAS_COUNT && ATLAS_RAW_FNV.len() == ATLAS_COUNT);
const _: () = assert!(SCENE_ATLAS_PALETTES.len() == SCENE_ATLAS_RANGES.len());
/// Atlas chunk `i` (manifest order) with the facts the cook checked and the manifest leaves out put back: the
/// owning scene, the kind, first and count (a scene's pages, one a row, then one row of all its palettes), the
/// raw length. A build that trusts the cook never checks the raw FNV (room_decode.rs `TRUST_COOK`), so it reads
/// zero there and `ATLAS_RAW_FNV` is not linked.
pub const fn atlas(i: usize) -> AtlasDesc {
    let scene = atlas_scene(i);
    let (start, end) = SCENE_ATLAS_RANGES[scene];
    let palettes = SCENE_ATLAS_PALETTES[scene] as usize;
    let (kind, first, count) = if palettes != 0 && i + 1 == end as usize {
        (1u8, 0, palettes)
    } else {
        (0u8, i - start as usize, 1)
    };
    AtlasDesc {
        scene_index: scene,
        stored_len: ATLAS_STORED_LEN[i] as usize,
        stored_fnv: ATLAS_STORED_FNV[i],
        raw_len: count * if kind == 0 { 32768 } else { 32 },
        raw_fnv: if crate::room_decode::TRUST_COOK { 0 } else { ATLAS_RAW_FNV[i] },
        kind,
        first,
        count,
    }
}
/// The manifest scene that owns atlas chunk `i`.
const fn atlas_scene(i: usize) -> usize {
    let mut scene = 0;
    while scene < SCENE_ATLAS_RANGES.len() {
        if i < SCENE_ATLAS_RANGES[scene].1 as usize {
            return scene;
        }
        scene += 1;
    }
    panic!("an atlas row outside every scene range")
}
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../data/scene_coverage_manifest.rs"
));
pub const SCENE_COUNT: usize = SCENE_MANIFEST.len();
pub const ROOM_CAPACITY: usize = SCENE_ARENA_BYTES;
// The index owns exactly the generated pack described by the manifests.  This
// used to be an arbitrary 256-entry ceiling, which would reject a legitimate
// whole-world pack before any scene could be admitted.  Deriving both tables
// from the generated inventories keeps the wire/index widths honest as the
// catalog grows while preserving bounded no_std storage.
use crate::world::particles::break_effects::EFFECT_ART_MANIFEST;
/// The ADPCM banks streamed from the disc: SFX, Geo and Runner at bootstrap, in
/// upload order, then the world one-shots, which `prepare_world_sfx` reads
/// before the title screen because the title menu plays two of them. That one
/// sits first on the disc, straight after the pack header `init` has just read,
/// so the read before the title seeks nowhere.
/// Each entry is the chunk's exact byte length and its FNV-1a checksum, taken
/// from the same generated manifest the owning module reads. Linking these
/// banks into `.data` cost 109,536 bytes of RAM for samples the SPU owns after
/// one upload; they are staged in the scene arena instead, like the ambience
/// clips and the Focus bank, and nothing stays resident.
///
/// The fifth is not audio: the quick map's room art (`game_map`), read right
/// after the world bank and uploaded to its own VRAM page, which the title
/// art does not touch. Linked, it cost 25 KB of RAM for texels VRAM owns.
const AUDIO_BANKS: [(usize, u32); 6] = [
    (crate::audio::BANK_BYTES, crate::audio::BANK_CHECKSUM),
    (
        crate::geo_audio::BANK_BYTES,
        crate::geo_audio::BANK_CHECKSUM,
    ),
    (
        crate::runner_audio::BANK_BYTES,
        crate::runner_audio::BANK_CHECKSUM,
    ),
    (
        crate::audio::WORLD_BANK_BYTES,
        crate::audio::WORLD_BANK_CHECKSUM,
    ),
    (crate::game_map::BANK_BYTES, crate::game_map::BANK_CHECKSUM),
    (crate::runner_audio::MOSSMAN_BANK_BYTES,crate::runner_audio::MOSSMAN_BANK_CHECKSUM),
];
/// `AUDIO_BANKS` index of the world one-shots, and of the map art.
const WORLD_BANK: usize = 3;
const MAP_BANK: usize = 4;
const MOSSMAN_BANK:usize=5;
// Chunk `i` carries id `i+1`, numbered by kind in these runs. Naming each
// boundary once keeps `chunk_spec`, `group_of` and the per-chunk call sites
// below reading the same arithmetic instead of three copies of it. Where a
// chunk sits on the disc is a separate question, answered by `member`.
const CLIP_COUNT: usize = crate::ambience::CLIPS.len();
const ATLAS_INDEX: usize = SCENE_COUNT + CLIP_COUNT;
const FOCUS_INDEX: usize = ATLAS_INDEX + ATLAS_COUNT;
const COVERAGE_INDEX: usize = FOCUS_INDEX + 1;
const METADATA_INDEX: usize = COVERAGE_INDEX + COVERAGE_MANIFEST.len();
const EFFECT_INDEX: usize = METADATA_INDEX + WORLD_META_MANIFEST.len();
const BANK_INDEX: usize = EFFECT_INDEX + EFFECT_ART_MANIFEST.len();
/// Area music premixes, streamed a chunk at a time and never staged whole.
const MUSIC_INDEX: usize = BANK_INDEX + AUDIO_BANKS.len();
use crate::music::MUSIC_TRACKS;
/// Per-scene one-shot banks (scene_sfx.rs), by manifest scene: the first chunk
/// of each scene's disc group. Numbered last so no older chunk id moved.
const SCENE_SFX_INDEX: usize = MUSIC_INDEX + MUSIC_TRACKS.len();
/// The title art (host/cook_menu.py), read into the arena before the title and
/// uploaded to VRAM; numbered last so no older chunk id moved.
const MENU_INDEX: usize = SCENE_SFX_INDEX + SCENE_COUNT;
/// Code chunks (modules.rs), one per scene whose actors need a code module,
/// numbered after the title art. Each heads its scene's disc group, so the
/// prefetch of that group brings the room's code first.
const CODE_INDEX: usize = MENU_INDEX + 1;
const PACK_CHUNKS: usize = CODE_INDEX + crate::modules::PACKAGE_CHUNKS;
/// Where `Cache::title_code` reads the title's code: behind the title art's common part.
static TITLE_CODE_AT: usize = crate::boot_art::BOOT_COMMON_BYTES;
/// The stream tails of the scenes read in two parts (host/scene_bank.py `split_stream`), one chunk each,
/// numbered after the package chunks and filed last in their scene's group, where no gate reads them.
const TAIL_INDEX: usize = PACK_CHUNKS;
/// The row of `SCENE_SPLITS` for manifest scene `scene`, if its stream is read after its gate.
const fn split_index(scene: usize) -> Option<usize> {
    let mut k = 0;
    while k < SCENE_SPLITS.len() {
        if SCENE_SPLITS[k].scene == scene {
            return Some(k);
        }
        k += 1;
    }
    None
}
const fn tail_slots(scene: usize) -> usize {
    split_index(scene).is_some() as usize
}
const TAIL_COUNT: usize = SCENE_SPLITS.len();
/// Position of manifest scene `scene`'s tail among the tail chunks (the splits are in manifest order).
const fn tail_ordinal(scene: usize) -> usize {
    match split_index(scene) {
        Some(k) => k,
        None => 0,
    }
}
/// The manifest scene that owns tail chunk `k`.
const fn tail_scene(k: usize) -> usize {
    SCENE_SPLITS[k].scene
}
/// Bytes the gate decodes for manifest scene `scene`'s scene chunk: the whole bank, or its head.
const fn head_len(scene: usize) -> usize {
    match split_index(scene) {
        Some(k) => SCENE_SPLITS[k].head_len,
        None => SCENE_MANIFEST[scene].raw_len,
    }
}
/// One spec chunk per manifest scene (spec_pool.rs): the scene's `ActorSpec`s and `CorpseSpec`s, filed in its
/// group just before the scene chunk and numbered after the stream tails.
const SPEC_INDEX: usize = TAIL_INDEX + TAIL_COUNT;
const TOTAL_CHUNKS: usize = SPEC_INDEX + SCENE_COUNT;
/// Whether the chunk carries its own checksum (a spec chunk: its length is the cook's constant, its hash in its frame).
const fn self_checked(index: usize) -> bool {
    index >= SPEC_INDEX && index < TOTAL_CHUNKS
}
/// The payloads sit on the disc in the order they are read, not by kind.
/// Group 0 is boot's, in its read order: the world bank, the title's code and the title art
/// (all before the title), then bootstrap's SFX bank, Focus bank, Geo and Runner banks; then the ambience clips, which a scene gate reads
/// when its area first needs them (see `prepare_scene_ambience`). Group `1+s` is
/// everything a scene gate reads for manifest scene `s`, in the order
/// `admit_scenes` reads it: the scene's one-shot bank, coverage, effect art,
/// atlases, the scene, its world metadata. Filed by kind, one gate load was five long seeks across
/// the pack (about 0.3 s each in the emulator); grouped, every read after a
/// load's first starts on the sector the previous one ended. host/build_guest.py
/// writes the same order into the pack's directory. The last group is the area
/// music premixes, which only the refill reads, a chunk at a time. The world
/// one-shot bank heads group 0: adding it moved every later chunk by the same
/// sectors, so the distance of every seek a gate load makes is unchanged.
const GROUPS: usize = 3 + SCENE_COUNT;
const MUSIC_GROUP: usize = GROUPS - 2;
/// The carried data packages (modules::carry), each a chunk of its own.
const DATA_GROUP: usize = GROUPS - 1;
/// The title's own code chunk (modules.rs `BOOT_CODE_CHUNKS`, 0 or 1): the third member of group 0, read
/// right before the title art it heads.
const TITLE_CHUNKS: usize = crate::modules::BOOT_CODE_CHUNKS;
/// Package chunk index of the first carried data package: after the room code and art chunks and the title's.
const DATA_START: usize = crate::modules::CODE_CHUNKS + crate::modules::ART_CHUNKS + TITLE_CHUNKS;
const BOOT_CHUNKS: usize = AUDIO_BANKS.len() + CLIP_COUNT + 2 + TITLE_CHUNKS;
const fn scene_atlases(scene: usize) -> usize {
    (SCENE_ATLAS_RANGES[scene].1 - SCENE_ATLAS_RANGES[scene].0) as usize
}
/// 1 when manifest scene `scene`'s group starts with a code chunk.
const fn code_slots(scene: usize) -> usize {
    crate::modules::code_chunk(scene).is_some() as usize
}
/// 1 when manifest scene `scene`'s group ends with an art chunk.
const fn art_slots(scene: usize) -> usize {
    crate::modules::art_chunk(scene).is_some() as usize
}
const fn group_len(group: usize) -> usize {
    if group == 0 {
        BOOT_CHUNKS
    } else if group == MUSIC_GROUP {
        MUSIC_TRACKS.len()
    } else if group == DATA_GROUP {
        crate::modules::DATA_CHUNKS
    } else {
        6 + scene_atlases(group - 1) + code_slots(group - 1) + art_slots(group - 1) + tail_slots(group - 1)
    }
}
/// The members a gate stages: the whole group but its art chunk, which is
/// read on its own into the pool (modules.rs), and its stream tail, which the room
/// reads after the gate (`tail_service`); a gate reads neither.
const fn staged_len(group: usize) -> usize {
    group_len(group) - art_slots(group - 1) - tail_slots(group - 1)
}
/// Chunk index of the `j`th payload of `group`, in disc order.
const fn member(group: usize, j: usize) -> usize {
    if group == 0 {
        if TITLE_CHUNKS == 1 && j == 2 {
            return CODE_INDEX + crate::modules::CODE_CHUNKS + crate::modules::ART_CHUNKS;
        }
        // The members after the title's chunk are numbered as they were without it.
        let j = if j > 2 { j - TITLE_CHUNKS } else { j };
        return match j {
            0 => BANK_INDEX + WORLD_BANK,
            1 => BANK_INDEX + MAP_BANK,
            2 => MENU_INDEX,
            3 => BANK_INDEX,
            4 => FOCUS_INDEX,
            5 | 6 => BANK_INDEX + j - 4,
            7 => BANK_INDEX + MOSSMAN_BANK,
            _ => SCENE_COUNT + j - 8,
        };
    }
    if group == MUSIC_GROUP {
        return MUSIC_INDEX + j;
    }
    if group == DATA_GROUP {
        return CODE_INDEX + DATA_START + j;
    }
    let scene = group - 1;
    let atlases = scene_atlases(scene);
    if let Some(k) = crate::modules::code_chunk(scene) {
        if j == 0 {
            return CODE_INDEX + k;
        }
    }
    if tail_slots(scene) == 1 && j == group_len(group) - 1 {
        return TAIL_INDEX + tail_ordinal(scene);
    }
    if let Some(k) = crate::modules::art_chunk(scene) {
        if j == group_len(group) - 1 - tail_slots(scene) {
            return CODE_INDEX + k;
        }
    }
    let j = j - code_slots(scene);
    if j == 0 {
        SCENE_SFX_INDEX + scene
    } else if j == 1 {
        COVERAGE_INDEX + scene
    } else if j == 2 {
        EFFECT_INDEX + SCENE_MANIFEST[scene].scene_id as usize
    } else if j < 3 + atlases {
        ATLAS_INDEX + SCENE_ATLAS_RANGES[scene].0 as usize + j - 3
    } else if j == 3 + atlases {
        SPEC_INDEX + scene
    } else if j == 4 + atlases {
        scene
    } else {
        METADATA_INDEX + scene
    }
}
/// The inverse of `member`: which group a chunk index is filed in, and where.
fn group_of(index: usize) -> Option<(usize, usize)> {
    let (group, j) = if index < SCENE_COUNT {
        (1 + index, 4 + scene_atlases(index))
    } else if index < ATLAS_INDEX {
        (0, 8 + index - SCENE_COUNT)
    } else if index < FOCUS_INDEX {
        let s = atlas_scene(index - ATLAS_INDEX);
        (1 + s, 3 + index - ATLAS_INDEX - SCENE_ATLAS_RANGES[s].0 as usize)
    } else if index < COVERAGE_INDEX {
        (0, 4)
    } else if index < METADATA_INDEX {
        (1 + index - COVERAGE_INDEX, 1)
    } else if index < EFFECT_INDEX {
        let s = index - METADATA_INDEX;
        (1 + s, 5 + scene_atlases(s))
    } else if index < BANK_INDEX {
        // Effect art is filed by scene id, the groups by manifest index.
        let id = index - EFFECT_INDEX;
        (
            1 + SCENE_MANIFEST
                .iter()
                .position(|d| d.scene_id as usize == id)?,
            2,
        )
    } else if index == BANK_INDEX + WORLD_BANK {
        (0, 0)
    } else if index == BANK_INDEX + MAP_BANK {
        (0, 1)
    } else if index == BANK_INDEX+MOSSMAN_BANK {
        (0,7)
    } else if index < MUSIC_INDEX {
        (
            0,
            if index == BANK_INDEX {
                3
            } else {
                4 + index - BANK_INDEX
            },
        )
    } else if index < SCENE_SFX_INDEX {
        (MUSIC_GROUP, index - MUSIC_INDEX)
    } else if index < MENU_INDEX {
        (1 + index - SCENE_SFX_INDEX, 0)
    } else if index == MENU_INDEX {
        (0, 2)
    } else if index < PACK_CHUNKS {
        let k = index - CODE_INDEX;
        let title = crate::modules::CODE_CHUNKS + crate::modules::ART_CHUNKS;
        if TITLE_CHUNKS == 1 && k == title {
            return Some((0, 2));
        }
        if k >= DATA_START {
            return Some((DATA_GROUP, k - DATA_START));
        }
        let g = 1 + crate::modules::CHUNK_SCENE[k];
        return Some(if k < crate::modules::CODE_CHUNKS {
            (g, 0)
        } else {
            (g, group_len(g) - 1 - tail_slots(g - 1))
        });
    } else if index < SPEC_INDEX {
        let g = 1 + tail_scene(index - TAIL_INDEX);
        return Some((g, group_len(g) - 1));
    } else if index < TOTAL_CHUNKS {
        (1 + index - SPEC_INDEX, 3 + scene_atlases(index - SPEC_INDEX))
    } else {
        return None;
    };
    // A scene group's code chunk, if it has one, comes first; group 0's title chunk is its third member.
    Some(if group > 0 && group < MUSIC_GROUP {
        (group, j + code_slots(group - 1))
    } else if group == 0 && j >= 2 {
        (group, j + TITLE_CHUNKS)
    } else {
        (group, j)
    })
}
/// Static pages manifest scene `index` uploads.
fn scene_pages(index: usize) -> usize {
    let (start, end) = SCENE_ATLAS_RANGES[index];
    let (start, end) = (start as usize, end as usize);
    (start..end)
        .map(atlas)
        .filter(|a| a.kind == 0)
        .map(|a| a.count)
        .sum()
}
/// Times the quick map's page was read back after a nineteen-page scene.
#[no_mangle]
pub static mut HK_MAP_RELOADS: u32 = 0;
const PACK_HEADER_SECTORS: usize = (28 + TOTAL_CHUNKS * 24).div_ceil(SECTOR_BYTES);
// The directory is staged in the scene arena, so a catalogue whose directory
// outgrew the arena must fail the build, not the boot.
const _: () = assert!(PACK_HEADER_SECTORS * SECTOR_BYTES <= SCENE_ARENA_BYTES);
// A gate names its destination as one u32 of its scene's world metadata bank,
// with the catalogue slot in the low sixteen bits and the target scene above
// it (`crate::world::gates`). A catalogue longer than that field can address
// would hand out slots a gate cannot name, and the wrap would be silent, so it
// fails the build here as well as at the cook. host/world.py MAX_REGIONS is the
// host half of the same ceiling and refuses first; this is the guest's own.
const _: () = assert!(REGION_SCENE_LOCAL.len() <= 1 << 16);
// The owner half of a REGION_SCENE_LOCAL slot is a u8; host/pack_scenes.py refuses an overflow
// where the mapping is built.
const _: () = assert!(SCENE_COUNT <= 1 << 8);
const EMPTY: usize = usize::MAX;
/// Byte operations one decoder step may run between pad checkpoints during a load. 4096
/// took about a VBlank on a dense room (the False Knight journey's first load) before the
/// format walks went (`room_decode::TRUST_COOK`); a step now costs a few milliseconds. On a tour
/// of 102 gates the lz4 phase fell from 289 to 202 ms a gate at 8,192 (169 at 16,384, which
/// lost pad polls in journey-kings and journey-crossroads).
const DECODE_STEP: usize = match option_env!("HK_DECODE_STEP") {
    Some(s) => parse_usize(s),
    None => 8192,
};
/// Bytes past the scene arena that only a scene group staged in the tail may
/// use (see `stage_group`). Zero keeps today's RAM; a prefetch that does not
/// fit the resident scene's slack can be given more here.
const PREFETCH_EXTRA: usize = match option_env!("HK_PREFETCH_EXTRA") {
    Some(s) => parse_usize(s),
    None => 0,
};
const fn parse_usize(s: &str) -> usize {
    let b = s.as_bytes();
    let mut i = 0;
    let mut v = 0;
    while i < b.len() {
        v = v * 10 + (b[i] - b'0') as usize;
        i += 1;
    }
    v
}
/// The opening movies' player buffers (intro.rs) are lent the arena before the first scene loads, so the
/// arena is never smaller than they are.
const INTRO_FLOOR: usize = crate::boot_art::INTRO_PLAYER_BYTES.next_multiple_of(SECTOR_BYTES);
/// The arena is also never smaller than the room the gates' prefetches were measured with. Each scene's
/// prefetch takes what the arena leaves past the resident scene and its bank, and a prefix that no longer
/// fits that slack is read at the gate instead: when the largest bank shrank and the arena with it, the
/// slack of every other scene went down too and the new-game-to-crest walk's 14 loads took 141 more ticks
/// (12%). With 207 sectors they take what they took with the 208 the scenes set before.
const STAGING_FLOOR: usize = 207 * SECTOR_BYTES;
const fn max(a: usize, b: usize) -> usize {
    if a > b {
        a
    } else {
        b
    }
}
/// The arena a scene group is staged in: the scene arena plus that extra, at least both floors.
const ARENA_TOTAL: usize = max(
    (SCENE_ARENA_BYTES + PREFETCH_EXTRA) & !(SECTOR_BYTES - 1),
    max(INTRO_FLOOR, STAGING_FLOOR),
);
const _: () = assert!(ARENA_TOTAL >= SCENE_ARENA_BYTES & !(SECTOR_BYTES - 1));
const BUFFER_BYTES: usize = if ARENA_TOTAL > SCENE_ARENA_BYTES {
    ARENA_TOTAL
} else {
    SCENE_ARENA_BYTES
};
#[repr(C, align(4))]
struct Buffer {
    words: [u32; BUFFER_BYTES / 4],
}
// Preserve the linked symbol so build memory accounting measures actual bytes.
static mut BUFFERS: Buffer = Buffer {
    words: [0; BUFFER_BYTES / 4],
};
/// The scene arena's length, for the compile-time check that the opening movies' player fits it (intro.rs).
pub const ARENA_BYTES: usize = BUFFER_BYTES;
/// The scene arena's address and length. The opening movies (intro.rs) buffer their frames in it: the title
/// is over and nothing in it is needed before the first scene is loaded.
pub fn arena() -> (usize, usize) {
    ((&raw mut BUFFERS) as usize, BUFFER_BYTES)
}
/// Where an admission's chunks come from.
#[derive(Clone, Copy)]
enum Stage {
    /// Each chunk read on its own to the front of its slice (the path a
    /// group too large for the arena still takes).
    Read,
    /// The whole scene group sits at `base`, the arena tail, in disc order:
    /// sectors `..pre` were prefetched, `pre..` arrive through one read
    /// started at the gate, and each chunk decodes in place once its
    /// sectors have landed. The gate read runs while the prefetched chunks,
    /// which come first, decode.
    Tail { base: usize, pre: usize },
    /// A group staged in two windows (`Cache::split_fits`): the first `a`
    /// sectors as `Tail` stages a whole group, then, once a chunk of the second
    /// window is asked for, the rest read into the tail over the spent first window
    /// (`Cache::split_b` says where, once that read has started).
    Split { base: usize, pre: usize, a: usize },
}
/// The linked coverage arena: the size the room loan table was planned against (modules.rs
/// `LOAN_COVERAGE_BYTES`), never below the cook's largest bank. hk-loan-inputs --verify-guest checks the linked
/// symbol's size against the plan.
const COVERAGE_BUFFER_BYTES: usize = crate::modules::LOAN_COVERAGE_BYTES;
const _: () = assert!(COVERAGE_BUFFER_BYTES >= COVERAGE_ARENA_BYTES && COVERAGE_BUFFER_BYTES % 4 == 0);
// The dev 8 MiB arena is sized by host/dev_ram.py from the cooked figure alone.
#[cfg(feature = "dev-ram-8m")]
const _: () = assert!(COVERAGE_BUFFER_BYTES == COVERAGE_ARENA_BYTES);
#[repr(C, align(4))]
struct CoverageBuffer {
    words: [u32; COVERAGE_BUFFER_BYTES / 4],
}
#[cfg(not(feature = "dev-ram-8m"))]
static mut COVERAGE_BUFFER: CoverageBuffer = CoverageBuffer {
    words: [0; COVERAGE_BUFFER_BYTES / 4],
};
// A dev 8 MiB build (host/dev_ram.py high_buffers) links the arena at an absolute address above 2 MiB.
#[cfg(feature = "dev-ram-8m")]
unsafe extern "C" {
    #[link_name = "HK_COVERAGE_BUFFER"]
    static mut COVERAGE_BUFFER: CoverageBuffer;
}
#[no_mangle]
pub static mut HK_COVERAGE_LOADS: u32 = 0;
#[no_mangle]
pub static mut HK_COVERAGE_BYTES: u32 = 0;
#[no_mangle]
pub static mut HK_COVERAGE_SCENE: u32 = 0;
/// FNV-1a over the little-endian bytes of `value`, folded into `hash`: `psx_pack::Fnv32::update` in a const fn.
const fn fnv_word(mut hash: u32, value: u32) -> u32 {
    let mut i = 0;
    while i < 4 {
        hash = (hash ^ ((value >> (8 * i)) & 0xff)).wrapping_mul(0x0100_0193);
        i += 1;
    }
    hash
}
/// The coverage manifest's `atlas_fnv` for `scene`: FNV-1a over each atlas row's kind, first, count, raw length and raw FNV.
const fn atlas_fingerprint(scene: usize) -> u32 {
    let (start, end) = SCENE_ATLAS_RANGES[scene];
    let mut hash = 0x811c_9dc5;
    let mut i = start as usize;
    while i < end as usize {
        let a = atlas(i);
        hash = fnv_word(hash, a.kind as u32);
        hash = fnv_word(hash, a.first as u32);
        hash = fnv_word(hash, a.count as u32);
        hash = fnv_word(hash, a.raw_len as u32);
        hash = fnv_word(hash, ATLAS_RAW_FNV[i]);
        i += 1;
    }
    hash
}
/// The checks `Cache::init` ran over the generated manifests on every boot, run by the compiler instead: every
/// operand is a `const` of this build, so a boot could only ever pass them. 0 when they hold, else the
/// `LoadError` the boot used to return. A gate-load build only: the joint layout keeps its refusal at run time.
const fn manifest_error() -> u8 {
    if !SCENE_GATE_LOAD {
        return 0;
    }
    if COVERAGE_MANIFEST.len() != SCENE_COUNT
        || WORLD_META_MANIFEST.len() != SCENE_COUNT
        || COVERAGE_ARENA_BYTES % 4 != 0
        || WORLD_META_ARENA_BYTES % 4 != 0
        || WORLD_META_ARENA_BYTES == 0
        || COVERAGE_GRID_SHIFT != 2
        || COVERAGE_GROUP_POOL_CAPACITY > 4096
    {
        return LoadError::Coverage as u8;
    }
    if SCENE_COUNT == 0 || SCENE_ARENA_BYTES % 4 != 0 || SCENE_REGIONS.len() != SCENE_COUNT {
        return LoadError::RoomMismatch as u8;
    }
    let mut offset = 0usize;
    let mut i = 0;
    while i < SCENE_MANIFEST.len() {
        let d = SCENE_MANIFEST[i];
        if SCENE_GATE_LOAD {
            offset = 0;
        }
        let split_bad = match split_index(i) {
            Some(k) => {
                // A scene read in two parts: the gap lies inside the bank, takes the head's whole length
                // past its start in one move, and is whole sectors the drive writes in place.
                let sp = SCENE_SPLITS[k];
                sp.gap_len % SECTOR_BYTES != 0
                    || sp.gap_off % 4 != 0
                    || sp.head_len + sp.gap_len != d.raw_len
                    || sp.gap_off > sp.head_len
                    || sp.head_len - sp.gap_off > sp.gap_len
            }
            None => false,
        };
        if d.ram_offset != offset
            || d.arena_capacity != SCENE_ARENA_BYTES.saturating_sub(offset)
            || d.raw_len == 0
            || d.raw_len > d.arena_capacity
            || d.stored_len == 0
            || d.stored_len.div_ceil(SECTOR_BYTES) > d.arena_capacity / SECTOR_BYTES
            || SCENE_REGIONS[i] as usize >= REGION_SCENE_LOCAL.len()
            || scene_index(SCENE_REGIONS[i] as usize) != i
            || split_bad
        {
            return LoadError::RoomMismatch as u8;
        }
        offset = match offset.checked_add(d.raw_len) {
            Some(n) => match n.checked_add(3) {
                Some(n) => n & !3,
                None => return LoadError::RoomMismatch as u8,
            },
            None => return LoadError::RoomMismatch as u8,
        };
        i += 1;
    }
    if offset > SCENE_ARENA_BYTES {
        return LoadError::RoomMismatch as u8;
    }
    let owners = region_owners();
    let mut r = 0;
    while r < owners.len() {
        if owners[r] as usize >= SCENE_COUNT {
            return LoadError::RoomMismatch as u8;
        }
        r += 1;
    }
    // Each scene owns an exact contiguous atlas inventory. Exclusive
    // scene plans overlap physical slots only across different owners.
    if SCENE_ATLAS_RANGES.len() != SCENE_COUNT {
        return LoadError::RoomMismatch as u8;
    }
    let (mut pages, mut palettes, mut previous, mut peak_pages, mut peak_palettes) =
        (0usize, 0usize, 0usize, 0usize, 0usize);
    let mut scene = 0;
    while scene < SCENE_ATLAS_RANGES.len() {
        let (start, end) = SCENE_ATLAS_RANGES[scene];
        let (start, end) = (start as usize, end as usize);
        if start != previous || end <= start || end > ATLAS_COUNT {
            return LoadError::RoomMismatch as u8;
        }
        if SCENE_GATE_LOAD {
            pages = 0;
            palettes = 0;
        }
        let d = SCENE_MANIFEST[scene];
        if d.page_base != pages || d.palette_base != palettes {
            return LoadError::RoomMismatch as u8;
        }
        let mut k = start;
        while k < end {
            let a = atlas(k);
            let unit = match a.kind {
                0 => 32768usize,
                1 => 32usize,
                _ => return LoadError::RoomMismatch as u8,
            };
            let next = if a.kind == 0 { pages } else { palettes };
            if a.scene_index != scene
                || a.count == 0
                || a.first != next
                || a.count * unit != a.raw_len
                || a.raw_len > SCENE_ARENA_BYTES
                || a.stored_len == 0
                || a.stored_len.div_ceil(SECTOR_BYTES) > SCENE_ARENA_BYTES / SECTOR_BYTES
            {
                return LoadError::RoomMismatch as u8;
            }
            if a.kind == 0 {
                pages += a.count;
            } else {
                palettes += a.count;
            }
            k += 1;
        }
        if pages > hk_cache::residency::STATIC_PAGES || palettes > hk_cache::residency::SCENE_CLUTS {
            return LoadError::RoomMismatch as u8;
        }
        if pages > peak_pages {
            peak_pages = pages;
        }
        if palettes > peak_palettes {
            peak_palettes = palettes;
        }
        previous = end;
        scene += 1;
    }
    if previous != ATLAS_COUNT
        || peak_pages != SCENE_TOTAL_PAGES
        || peak_palettes != SCENE_TOTAL_PALETTES
    {
        return LoadError::RoomMismatch as u8;
    }
    let mut scene = 0;
    while scene < COVERAGE_MANIFEST.len() {
        let c = COVERAGE_MANIFEST[scene];
        let d = SCENE_MANIFEST[scene];
        if c.scene_id != d.scene_id as u32
            || c.scene_raw_fnv != d.raw_fnv
            || c.atlas_fnv != atlas_fingerprint(scene)
            || c.chunk_id != COVERAGE_INDEX + scene + 1
            || c.draw_pool_count == 0
            || c.draw_pool_count as usize > COVERAGE_GROUP_POOL_CAPACITY
            || c.raw_len < 80
            || c.raw_len > COVERAGE_ARENA_BYTES
            || c.raw_len % 4 != 0
            || c.raw_len > SCENE_ARENA_BYTES
            || c.stored_len == 0
            || c.stored_len.div_ceil(SECTOR_BYTES) > SCENE_ARENA_BYTES / SECTOR_BYTES
        {
            return LoadError::Coverage as u8;
        }
        scene += 1;
    }
    let mut scene = 0;
    while scene < WORLD_META_MANIFEST.len() {
        let m = WORLD_META_MANIFEST[scene];
        let d = SCENE_MANIFEST[scene];
        if m.scene_id != d.scene_id as u32
            || m.raw_len < 160
            || m.raw_len > WORLD_META_ARENA_BYTES
            || m.raw_len % 4 != 0
            || m.stored_len == 0
            || m.stored_len.div_ceil(SECTOR_BYTES) > SCENE_ARENA_BYTES / SECTOR_BYTES
            || m.chunk_id != METADATA_INDEX + scene + 1
        {
            return LoadError::WorldMeta as u8;
        }
        scene += 1;
    }
    0
}
const _: () = assert!(manifest_error() == 0, "the generated scene manifests disagree; see disc.rs manifest_error");
/// Manifest scene that owns each catalogue slot: the only per-view table the disc keeps. A slot's
/// scene-local room index is not stored; `local_index` derives it, which holds because the views of
/// a scene are contiguous and in order (host/pack_scenes.py `manifest` refuses a pack where they
/// are not, and the check below refuses a generated table that disagrees).
/// Catalogue slots on the disc.
pub const REGION_COUNT: usize = REGION_SCENE_LOCAL.len();
static REGION_OWNER: [u8; REGION_COUNT] = region_owners();
const fn region_owners() -> [u8; REGION_COUNT] {
    let mut owners = [0u8; REGION_COUNT];
    let mut region = 0;
    while region < owners.len() {
        let (owner, local) = REGION_SCENE_LOCAL[region];
        assert!(
            region == SCENE_REGIONS[owner as usize] as usize + local as usize,
            "a scene's views must be contiguous catalogue slots in room order"
        );
        owners[region] = owner;
        region += 1;
    }
    owners
}
pub const fn scene_index(region: usize) -> usize {
    REGION_OWNER[region] as usize
}
/// The catalogue scene id of each manifest scene (a byte each: `world::scene_of`).
pub static SCENE_IDS: [u8; SCENE_COUNT] = scene_ids();
const fn scene_ids() -> [u8; SCENE_COUNT] {
    let mut ids = [0u8; SCENE_COUNT];
    let mut scene = 0;
    while scene < SCENE_COUNT {
        assert!(SCENE_MANIFEST[scene].scene_id < 256, "a catalogue scene id is a byte");
        ids[scene] = SCENE_MANIFEST[scene].scene_id as u8;
        scene += 1;
    }
    ids
}
/// The room index of catalogue slot `region` inside its scene's bank.
pub const fn local_index(region: usize) -> usize {
    region - SCENE_REGIONS[scene_index(region)] as usize
}
/// The manifest index of catalogue scene `scene_id`, if the disc carries it.
pub fn manifest_index(scene_id: usize) -> Option<usize> {
    SCENE_MANIFEST
        .iter()
        .position(|d| d.scene_id as usize == scene_id)
}
pub const fn scene_page_base(scene: usize) -> usize {
    SCENE_MANIFEST[scene].page_base
}
pub const fn scene_palette_base(scene: usize) -> usize {
    SCENE_MANIFEST[scene].palette_base
}
/// Like the renderer's draw records, these bytes are immutable from scene
/// admission until the next gate load. Return a raw slice so no reference
/// to the old contents survives reuse of the scene arena.
pub fn scene_texture_records(scene: usize) -> *const [hk_format::TextureRecord] {
    let cache = unsafe { &*(&raw const crate::ROOM_CACHE) };
    cache.scene(scene).texture_records()
}
pub const fn scene_region(scene: usize) -> usize {
    SCENE_REGIONS[scene] as usize
}
/// Chunk-table index of one bootstrap audio bank, after the effect art chunks.
/// The host packer appends them in the same order, so existing chunk ids are
/// unchanged.
const fn audio_bank_index(bank: usize) -> usize {
    BANK_INDEX + bank
}
/// The chunk's `chunk_spec` checksum is a word hash (room_decode.rs `word_hash`, host/scene_bank.py
/// `stored_hash`), not FNV-1a: scenes, atlases and world metadata. The pack directory's own checksum for
/// them is FNV-1a (mkisopsx) and is not compared; the decoder checks the bytes against the word hash.
const fn word_hashed(index: usize) -> bool {
    index < SCENE_COUNT
        || (index >= ATLAS_INDEX && index < FOCUS_INDEX)
        || (index >= METADATA_INDEX && index < EFFECT_INDEX)
        || (index >= TAIL_INDEX && index < TOTAL_CHUNKS)
}
/// How chunk `index` of manifest scene `scene`'s group decodes in place where it is staged: its raw
/// length and the lowest arena offset its output starts at (raw 0: used as it lies, never decoded).
/// None for a chunk no gate stages.
fn in_place(scene: usize, index: usize) -> Option<(usize, usize)> {
    Some(if index < SCENE_COUNT {
        (head_len(index), SCENE_MANIFEST[index].ram_offset)
    } else if (ATLAS_INDEX..FOCUS_INDEX).contains(&index) {
        (atlas(index - ATLAS_INDEX).raw_len, 0)
    } else if (COVERAGE_INDEX..METADATA_INDEX).contains(&index) {
        (COVERAGE_MANIFEST[index - COVERAGE_INDEX].raw_len, 0)
    } else if (METADATA_INDEX..EFFECT_INDEX).contains(&index) {
        (
            WORLD_META_MANIFEST[index - METADATA_INDEX].raw_len,
            (SCENE_MANIFEST[scene].raw_len + 3) & !3,
        )
    } else if (EFFECT_INDEX..BANK_INDEX).contains(&index) {
        (EFFECT_ART_MANIFEST[index - EFFECT_INDEX].raw_len, 0)
    }
    // The scene's one-shot bank is uploaded as it lies, never decoded; so is its spec chunk.
    else if (SCENE_SFX_INDEX..PACK_CHUNKS).contains(&index) || self_checked(index) {
        (0, 0)
    } else {
        return None;
    })
}
/// Stored byte length, payload checksum and staging capacity of one pack chunk,
/// by chunk index. Every field of that chunk's directory entry except its
/// sector offset follows from this triple and the index itself, which is why
/// `init` can check the whole directory against the generated manifests and
/// then let go of it.
fn chunk_spec(index: usize) -> Option<(usize, u32, usize)> {
    Some(if index < SCENE_COUNT {
        let d = &SCENE_MANIFEST[index];
        (d.stored_len, d.stored_fnv, d.arena_capacity)
    } else if index < ATLAS_INDEX {
        let clip = &crate::ambience::CLIPS[index - SCENE_COUNT];
        (clip.byte_len, clip.checksum, SCENE_ARENA_BYTES)
    } else if index < FOCUS_INDEX {
        let k = index - ATLAS_INDEX;
        (ATLAS_STORED_LEN[k] as usize, ATLAS_STORED_FNV[k], SCENE_ARENA_BYTES)
    } else if index < COVERAGE_INDEX {
        (
            crate::focus_audio::BANK_BYTES,
            crate::focus_audio::BANK_CHECKSUM,
            SCENE_ARENA_BYTES,
        )
    } else if index < METADATA_INDEX {
        let c = &COVERAGE_MANIFEST[index - COVERAGE_INDEX];
        (c.stored_len, c.stored_fnv, SCENE_ARENA_BYTES)
    } else if index < EFFECT_INDEX {
        let m = &WORLD_META_MANIFEST[index - METADATA_INDEX];
        (m.stored_len, m.stored_fnv, SCENE_ARENA_BYTES)
    } else if index < BANK_INDEX {
        let f = &EFFECT_ART_MANIFEST[index - EFFECT_INDEX];
        (f.stored_len, f.stored_fnv, SCENE_ARENA_BYTES)
    } else if index < MUSIC_INDEX {
        let (size, checksum) = AUDIO_BANKS[index - BANK_INDEX];
        (size, checksum, SCENE_ARENA_BYTES)
    }
    // Streamed into the music FIFO a chunk at a time, never staged whole.
    else if index < SCENE_SFX_INDEX {
        let t = &MUSIC_TRACKS[index - MUSIC_INDEX];
        (t.byte_len, t.checksum, usize::MAX)
    } else if index < MENU_INDEX {
        let (len, fnv) =
            crate::scene_sfx::chunk(SCENE_MANIFEST[index - SCENE_SFX_INDEX].scene_id as usize);
        (len, fnv, SCENE_ARENA_BYTES)
    } else if index == MENU_INDEX {
        // The chunk holds the nine other title styles after the part the boot reads (`menu_art`), so
        // it is larger than the arena; only the common part and one style are ever staged at once.
        (
            crate::boot_art::BOOT_ART_BYTES,
            crate::boot_art::BOOT_ART_CHECKSUM,
            usize::MAX,
        )
    } else if index < PACK_CHUNKS {
        let (len, fnv) = crate::modules::disc_spec(index - CODE_INDEX);
        (len, fnv, SCENE_ARENA_BYTES)
    } else if index < SPEC_INDEX {
        // The stream tail lands in its scene's gap, whole sectors, as it is stored.
        let d = &SCENE_SPLITS[index - TAIL_INDEX];
        (d.gap_len, d.tail_stored_fnv, d.gap_len)
    } else if index < TOTAL_CHUNKS {
        // The cook pads every spec chunk to the same length; its checksum is in its frame.
        (crate::spec_pool::CHUNK_BYTES, 0, SCENE_ARENA_BYTES)
    } else {
        return None;
    })
}
/// FNV-1a over `bytes`, servicing the pad between blocks (the title's art chunks are 100 KB and more).
/// Whether the opening movies' display buffers (`intro::MOVIE_BUFFERS`, 320 by 240 halfwords each, which the
/// player clears and fills) cover any VRAM that scene `scene`'s atlases are uploaded to. The first scene's
/// atlases go up before the movies, so main.rs asserts at build time that none is lost.
#[cfg(feature = "intro")]
pub const fn scene_clobbered(scene: usize) -> bool {
    let (mut i, end) = (SCENE_ATLAS_RANGES[scene].0 as usize, SCENE_ATLAS_RANGES[scene].1 as usize);
    while i < end {
        let a = atlas(i);
        let mut k = a.first;
        while k < a.first + a.count {
            // The page and palette layouts of hk_cache::residency (`page_xy`, `clut_xy`), as consts.
            let (x, y, w, h) = if a.kind == 0 {
                (384 + (k % 10) * 64, (k / 10) * 256, 64, 256)
            } else {
                let (bank, p) = (k / hk_cache::residency::CLUTS, k % hk_cache::residency::CLUTS);
                match bank {
                    0 if p < 400 => ((p % 20) * 16, 480 + p / 20, 16, 1),
                    0 => (336, 480 + (p - 400), 16, 1),
                    1 => (320 + (p % 4) * 16, 256 + p / 4, 16, 1),
                    2 => (320 + (p % 4) * 16, 360 + p / 4, 16, 1),
                    _ => (352 + (p % 2) * 16, 32 + p / 2, 16, 1),
                }
            };
            let mut b = 0;
            while b < crate::intro::MOVIE_BUFFERS.len() {
                let (bx, by) = (
                    crate::intro::MOVIE_BUFFERS[b].0 as usize,
                    crate::intro::MOVIE_BUFFERS[b].1 as usize,
                );
                if x < bx + 320 && bx < x + w && y < by + 240 && by < y + h {
                    return true;
                }
                b += 1;
            }
            k += 1;
        }
        i += 1;
    }
    false
}
fn fnv(bytes: &[u8]) -> u32 {
    let mut hash = psx_pack::Fnv32::new();
    for block in bytes.chunks(1024) {
        crate::input::checkpoint();
        hash.update_bulk(block);
    }
    hash.finish()
}
/// A title style other than the default (host/build_guest.py `boot_art`), or `None` when the disc does not
/// give it. The options page calls this with the title's song stopped.
pub fn style_art(style: usize) -> Option<&'static [u8]> {
    let cache = unsafe { &mut *(&raw mut crate::ROOM_CACHE) };
    // SAFETY of the lifetime: the bytes live in the scene arena, which nothing else touches while the title is up.
    cache.style_art(style).ok().map(|b| unsafe { core::slice::from_raw_parts(b.as_ptr(), b.len()) })
}
pub struct Cache {
    pub title_done: Option<u32>,
    /// Sector offset of the first chunk of each disc group (see `member`), taken
    /// from the directory `init` validated. Together with `chunk_spec` this is
    /// the whole directory: `entry` rebuilds any of its entries on demand, so
    /// the 20-byte-per-chunk table and the sectors it was read from do not stay
    /// resident. At 47 scenes that table and its header were 21,888 bytes of
    /// `.data`; at the full catalogue they would be about 221,000.
    group_bases: [u32; GROUPS],
    ready: bool,
    loaded_scenes: usize,
    loaded_atlases: usize,
    selected: usize,
    resident_scene: usize,
    atlas_scene: usize,
    coverage_scene: usize,
    coverage_len: usize,
    metadata_scene: usize,
    metadata_len: usize,
    /// Where a `Stage::Split` admission's second window was read to.
    split_b: Option<usize>,
    /// The admitted bank's view, taken once when admission completes and
    /// dropped with it. Rebuilding it re-read the header on every lookup.
    metadata_view: Option<WorldMeta<'static>>,
    /// Manifest index of the scene whose effect texels sit in the effect VRAM rects.
    effect_scene: usize,
    /// The scene whose sound effects, coverage, effect art and atlases `preload` put in place before the
    /// opening movies took the arena, or `PRELOAD_NONE`. The scene's admission consumes it. Both fields exist
    /// in every build, so that the cache's layout, and the code of every function that reads it, is the
    /// shipping build's in the test discs too (docs/HOT-TEXT.md).
    preloaded: u16,
    /// `preload` is running the admission: it stops after the atlases and leaves the code to the real one.
    early: bool,
}
const PRELOAD_NONE: u16 = u16::MAX;
#[no_mangle]
pub static mut HK_SCENE_LOADS: u32 = 0;
#[no_mangle]
pub static mut HK_SCENE_READ_ID: u32 = 0;
#[no_mangle]
pub static mut HK_SCENE_DECODE_ID: u32 = 0;
#[no_mangle]
pub static mut HK_REGION_ACTIVATIONS: u32 = 0;
#[no_mangle]
pub static mut HK_ROOM_STORED_HITS: u32 = 0;
#[no_mangle]
pub static mut HK_ROOM_STORED_COMPLETIONS: u32 = 0;
#[no_mangle]
pub static mut HK_ROOM_DECODE_PHASE: u32 = 11;
#[no_mangle]
pub static mut HK_ROOM_READ_REGION: u32 = 0;
#[no_mangle]
pub static mut HK_ROOM_DECODE_REGION: u32 = 0;
#[no_mangle]
pub static mut HK_CD_SECTORS_READ: u32 = 0;
/// Sectors the scene loader asked for itself: the directory, chunk reads and
/// whole-group reads at admissions. HK_CD_SECTORS_READ also counts the
/// background transfers gameplay now runs on purpose (area music refills, the
/// room and clip prefetches); this one must not move while a scene plays.
#[no_mangle]
pub static mut HK_SCENE_SECTORS_READ: u32 = 0;
fn scene_sectors(count: usize) {
    unsafe {
        HK_SCENE_SECTORS_READ = HK_SCENE_SECTORS_READ.saturating_add(count as u32);
    }
}
#[no_mangle]
pub static mut HK_ROOM_BYTES: u32 = 0;
#[no_mangle]
pub static mut HK_ROOM_LOAD_STATE: u32 = 0;
#[no_mangle]
pub static mut HK_ROOM_LOAD_ERROR: u32 = 0;
#[no_mangle]
pub static mut HK_CD_DIAG: u32 = 0;
#[no_mangle]
pub static mut HK_ROOM_CACHE_HITS: u32 = 0;
#[no_mangle]
pub static mut HK_REGION_LOADS: u32 = 0;
#[derive(Copy, Clone, Debug)]
#[repr(u32)]
pub enum LoadError {
    Prepare = 1,
    HeaderRead = 2,
    HeaderInvalid = 3,
    RoomMismatch = 4,
    PayloadRead = 5,
    Checksum = 6,
    RoomFormat = 7,
    Decompress = 8,
    Ambience = 9,
    Coverage = 10,
    WorldMeta = 11,
    EffectArt = 12,
}

/// Check a staged HKWMTA01 bank against the scene manifest before gameplay
/// receives any world object view.  The caller owns the backing bytes; this
/// function only returns a borrow after both the wire format and the
/// scene/raw-bank/fingerprint identities match.
// Out of line and at size (dev 8 MiB fit, 12-05): once a scene load.
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
pub fn checked_world_metadata<'a>(
    bytes: &'a [u8],
    scene: usize,
) -> Result<WorldMeta<'a>, LoadError> {
    let expected = WORLD_META_MANIFEST.get(scene).ok_or(LoadError::WorldMeta)?;
    // The checked parse grows with the scene's objects; poll between regions.
    let bank =
        WorldMeta::parse_with(bytes, crate::input::checkpoint).map_err(|_| LoadError::WorldMeta)?;
    if bank
        .check_identity(expected.scene_id, expected.raw_fnv, &expected.fingerprint)
        .is_err()
    {
        return Err(LoadError::WorldMeta);
    }
    Ok(bank)
}
fn mark(state: u32, error: u32) {
    unsafe {
        core::ptr::write_volatile(&raw mut HK_ROOM_LOAD_STATE, state);
        core::ptr::write_volatile(&raw mut HK_ROOM_LOAD_ERROR, error);
    }
}
/// The loader's cooperative checkpoint: the input and music services and, while the opening poem is on
/// screen during the first scene's early load, the poem's next frame (intro.rs `tick`). Only the admission
/// calls it: nothing a scratchpad stack entry reaches may, because the poem's frame is drawn by the opening
/// program through a pointer, which the stack guard cannot bound. A call, not inline code, in the build that
/// has the poem: the admission has a few dozen of them.
///
/// The same shape in every build (a test disc has no poem): the code of the frame path is then the shipping
/// build's in the route-input twin too, which the hot-text layout binds to (docs/HOT-TEXT.md).
#[inline(never)]
#[optimize(size)]
fn checkpoint() {
    crate::input::checkpoint();
    crate::intro::tick();
    retry_read();
}
/// Every wait of a room load comes here: a failed read it cannot go on without is tried again, and the
/// player told once that has not helped for a while.
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
fn retry_read() {
    if load_waits() {
        cd_stream::retry();
    }
}
/// The scene core's idle hook (CORE-ABI.md 3.1): every look of every CD wait inside the core takes the pad poll
/// that comes due, as HK's own polled waits did between looks, so a route tape's polls land where they did.
extern "C" fn core_idle() {
    crate::input::poll_only();
}
/// After the scene core's reads and Pauses, the first command to the drive goes through the core's command slot
/// (`cd_op::COMMAND`), which proves the Pause the last read ended with (SDK scene-core rule: a program that drives
/// the controller itself after `psx_core_read` or `psx_core_pause` sends its first command through op 0). The
/// counted stream engine (`psx_cdstream`) and the XA player talk to the registers themselves, so this GetStat hands
/// them a drive that is proven stopped, as the polled reader's own proven Pause did before the core.
#[inline(never)]
fn core_prove_stop() -> bool {
    // SAFETY: op COMMAND with no parameter bytes and no response buffer.
    let r = unsafe { core_cd::cd(cd_op::COMMAND, 0, u32::from(psx_hw::cd::CMD_GETSTAT) << 8, core::ptr::null_mut()) };
    // The low byte is the outcome.
    r & 0xff == cd_op::ACKNOWLEDGED
}
/// Read `sectors` from member LBA `lba` into the scene arena through the scene core: one seek-first start, the
/// core's retries and its proven Pause at the end.
fn core_read(lba: u32, sectors: usize) -> bool {
    if sectors * SECTOR_BYTES > SCENE_ARENA_BYTES {
        return false;
    }
    // SAFETY: the arena holds `sectors` sectors (checked above), word aligned; `boot_init` is the only caller and
    // refuses to run while a scene owns the arena.
    if unsafe { core_cd::read(lba, sectors as u32, (&raw mut BUFFERS.words).cast::<u32>(), None) } != 0 {
        return false;
    }
    unsafe { HK_CD_SECTORS_READ = HK_CD_SECTORS_READ.saturating_add(sectors as u32) };
    scene_sectors(sectors);
    true
}
impl Cache {
    /// Safety: exactly one Cache owns BUFFERS and the CD controller.
    pub const unsafe fn new() -> Self {
        Self {
            title_done: None,
            group_bases: [0; GROUPS],
            ready: false,
            loaded_scenes: 0,
            loaded_atlases: 0,
            selected: EMPTY,
            resident_scene: EMPTY,
            atlas_scene: EMPTY,
            coverage_scene: EMPTY,
            coverage_len: 0,
            metadata_scene: EMPTY,
            metadata_len: 0,
            split_b: None,
            metadata_view: None,
            effect_scene: EMPTY,
            preloaded: PRELOAD_NONE,
            early: false,
        }
    }
    /// The directory is checked: `boot_init` has run and passed. Every reader calls this first.
    #[inline(always)]
    fn init(&mut self) -> Result<(), LoadError> {
        if self.ready {
            Ok(())
        } else {
            Err(LoadError::HeaderInvalid)
        }
    }
    /// Read and check the pack's directory, find MUSIC.XA and hand the drive to the stream engine, once, at boot
    /// (main.rs, right after `audio::init` and before the title module installs). Boot-only code (psoxide-boot.ld's
    /// `.text.boot_only.*`, run from the module pool), so it costs no resident byte; nothing after boot may call it,
    /// and nothing needs to: `ready` is never cleared once set. A failure is retried by main.rs until the
    /// directory reads and checks, as the bootstrap's retry loop did before (no scene can load without it).
    #[inline(never)]
    #[cfg_attr(not(test), optimize(size))]
    #[cfg_attr(target_arch = "mips", link_section = ".text.boot_only.hk_psx.cache_boot_init")]
    pub fn boot_init(&mut self) -> Result<(), LoadError> {
        if self.ready {
            return Ok(());
        }
        // The generated manifests' own consistency is a compile-time fact (`MANIFESTS_CHECKED` below); only the
        // effect-art manifest, a `static`, is still checked here.
        if !SCENE_GATE_LOAD {
            return Err(LoadError::Coverage);
        }
        if EFFECT_ART_MANIFEST.len() != SCENE_COUNT
            || EFFECT_ART_MANIFEST.iter().any(|f| {
                f.raw_len == 0
                    || f.raw_len % 4 != 0
                    || f.raw_len > SCENE_ARENA_BYTES
                    || f.stored_len == 0
                    || f.stored_len.div_ceil(SECTOR_BYTES) > SCENE_ARENA_BYTES / SECTOR_BYTES
            })
        {
            return Err(LoadError::RoomMismatch);
        }
        // The directory is staged in the scene arena and dropped once checked,
        // like the ADPCM banks and the per-scene effect art. Refuse if anything
        // is admitted; main.rs calls this at boot, long before the first scene is read.
        if self.loaded_scenes != 0 {
            return Err(LoadError::HeaderRead);
        }
        // The scene core owns the drive's polled reads (CORE-ABI.md 3): its waits take the pad poll. HK never
        // switches scenes itself, so it never reads SCENES.TBL (the core reads it on a program's first switch).
        core_cd::set_idle_hook(Some(core_idle));
        // The whole directory in one read: its size is the build's (PACK_HEADER_SECTORS).
        if !core_read(WORLD_PACK_DEFAULT_LBA, PACK_HEADER_SECTORS) {
            return Err(LoadError::HeaderRead);
        }
        let h = {
            let first = unsafe {
                core::slice::from_raw_parts((&raw const BUFFERS.words).cast::<u8>(), SECTOR_BYTES)
            };
            parse_header(first).ok_or(LoadError::HeaderInvalid)?
        };
        if h.chunk_count as usize != TOTAL_CHUNKS
            || h.header_sectors as usize != PACK_HEADER_SECTORS
            || h.table_bytes as usize != TOTAL_CHUNKS * 24
        {
            return Err(LoadError::HeaderInvalid);
        }
        // Every field of every entry is checked against the generated manifests
        // and the running sector cursor, exactly as when the parsed table was
        // kept: an entry that passes is bit-for-bit what `entry` reconstructs,
        // so dropping the table below loses no proof, only the bytes. All that
        // survives is where each disc group starts, which the cursor has. The
        // directory lists chunks in disc order and never repeats an id, so a
        // walk of `member` that matches it entry for entry and ends on its
        // last one has visited every chunk exactly once.
        let bytes = unsafe {
            core::slice::from_raw_parts(
                (&raw const BUFFERS.words).cast::<u8>(),
                PACK_HEADER_SECTORS * SECTOR_BYTES,
            )
        };
        let mut next = PACK_HEADER_SECTORS;
        let mut position = 0usize;
        for group in 0..GROUPS {
            self.group_bases[group] = next as u32;
            for j in 0..group_len(group) {
                let i = member(group, j);
                let (size, checksum, capacity) = chunk_spec(i).ok_or(LoadError::HeaderInvalid)?;
                let e = parse_entry(bytes, position).ok_or(LoadError::HeaderInvalid)?;
                if size == 0
                    || size.div_ceil(SECTOR_BYTES) > capacity / SECTOR_BYTES
                    || group_of(i) != Some((group, j))
                    || e.chunk_id as usize != i + 1
                    || e.byte_size as usize != size
                    || (!word_hashed(i) && !self_checked(i) && e.checksum != checksum)
                    || e.sector_offset as usize != next
                    || e.sector_count as usize != size.div_ceil(SECTOR_BYTES)
                {
                    return Err(LoadError::RoomMismatch);
                }
                next = next
                    .checked_add(e.sector_count as usize)
                    .ok_or(LoadError::HeaderInvalid)?;
                position += 1;
            }
        }
        if next != h.total_sectors as usize || position != TOTAL_CHUNKS {
            return Err(LoadError::HeaderInvalid);
        }
        // MUSIC.XA by name: the pack's cooked layout does not fix where the XA songs
        // sit, and a disc that moves this program keeps the name. Read through the
        // scene core, before the CD interrupt owns the controller.
        self.find_xa();
        if !core_prove_stop() {
            return Err(LoadError::Prepare);
        }
        cd_stream::install();
        self.ready = true;
        for k in 0..crate::modules::PACKAGE_CHUNKS {
            let e = self.entry(CODE_INDEX + k)?;
            unsafe {
                PACKAGE_LBA[k] = e.sector_offset;
            }
        }
        for track in 0..MUSIC_TRACKS.len() {
            let e = self.entry(MUSIC_INDEX + track)?;
            crate::music::set_track_lba(track, WORLD_PACK_DEFAULT_LBA + e.sector_offset);
        }
        for clip in 0..CLIP_COUNT {
            let e = self.entry(SCENE_COUNT + clip)?;
            crate::ambience::set_clip_lba(clip, WORLD_PACK_DEFAULT_LBA + e.sector_offset);
        }
        for (slot, bank) in [(0, 2), (1, MOSSMAN_BANK), (2, MAP_BANK)] {
            let e = self.entry(audio_bank_index(bank))?;
            unsafe {
                BANK_LBA[slot] = WORLD_PACK_DEFAULT_LBA + e.sector_offset;
            }
        }
        unsafe {
            DRIVE.installed = true;
        }
        Ok(())
    }
    /// `(lba, size in bytes)` of MUSIC.XA in the root directory, from the primary
    /// volume descriptor and the first sector of the root directory (a handful of
    /// files). Stages both in the arena's first sector, which the pack header
    /// check above has finished with.
    /// Boot-only code that only `boot_init` calls (`.text.boot_inner.*`).
    #[inline(never)]
    #[cfg_attr(target_arch = "mips", link_section = ".text.boot_inner.hk_psx.find_xa")]
    fn find_xa(&mut self) {
        let mut lba = psx_io::iso::PVD_LBA;
        // SAFETY: an empty assembly block that returns its operand. The compiler is not told the
        // first sector is the descriptor: told, it copies the whole read for each of the two.
        unsafe { core::arch::asm!("/* {0} */", inout(reg) lba, options(pure, nomem, nostack, preserves_flags)) };
        loop {
            // Nothing looks for the file again: without it the songs in it are gone until power-off. So this
            // read is tried until it works, as `boot_init`'s caller does for the pack header.
            while !core_read(lba, 1) {}
            let s = unsafe { &*(&raw const BUFFERS.words).cast::<[u8; psx_io::iso::BYTES]>() };
            if lba != psx_io::iso::PVD_LBA {
                if let Some((lba, size)) = psx_io::iso::find_in_directory(s, crate::music::XA_NAME) {
                    crate::music::set_xa_file(lba, size);
                }
                return;
            }
            let Some((root, _)) = psx_io::iso::root_directory(s) else { return };
            lba = root;
        }
    }
    /// Rebuild one directory entry. `init` compared this exact reconstruction
    /// against the directory the cook wrote, chunk by chunk, before `ready`
    /// was set, so the entry returned here is the checked one; the payload it
    /// points at is still checked again by its own decoder or hash on read.
    /// Where the stream tail of manifest scene `scene` starts on the disc.
    fn tail_lba(&self, scene: usize) -> Result<u32, LoadError> {
        Ok(WORLD_PACK_DEFAULT_LBA + self.entry(TAIL_INDEX + tail_ordinal(scene))?.sector_offset)
    }
    fn entry(&self, index: usize) -> Result<PackEntry, LoadError> {
        if !self.ready {
            return Err(LoadError::HeaderInvalid);
        }
        let (size, checksum, _) = chunk_spec(index).ok_or(LoadError::HeaderInvalid)?;
        // Sector offsets are a prefix sum, so add up the chunks before this one
        // inside its own disc group; the groups before it cost nothing. A
        // group is at most a scene's atlases plus four, and this is only
        // reached at bootstrap and at a blacked-out scene gate, never in a tick.
        let (group, position) = group_of(index).ok_or(LoadError::HeaderInvalid)?;
        let mut sector_offset = self.group_bases[group] as usize;
        for j in 0..position {
            sector_offset += chunk_spec(member(group, j))
                .ok_or(LoadError::HeaderInvalid)?
                .0
                .div_ceil(SECTOR_BYTES);
        }
        Ok(PackEntry {
            chunk_id: index as u32 + 1,
            sector_offset: sector_offset as u32,
            sector_count: size.div_ceil(SECTOR_BYTES) as u32,
            byte_size: size as u32,
            checksum,
        })
    }
    /// Sectors of manifest scene `scene`'s disc group, and where chunk `j` of
    /// it starts inside the group.
    fn group_sectors(&self, scene: usize) -> usize {
        let g = 1 + scene;
        (0..staged_len(g))
            .map(|j| chunk_spec(member(g, j)).map_or(0, |c| c.0.div_ceil(SECTOR_BYTES)))
            .sum()
    }
    /// Sectors of members `j0..j1` of scene `scene`'s group.
    #[inline(never)]
    fn window_sectors(&self, scene: usize, j0: usize, j1: usize) -> usize {
        let g = 1 + scene;
        (j0..j1)
            .map(|j| chunk_spec(member(g, j)).map_or(0, |c| c.0.div_ceil(SECTOR_BYTES)))
            .sum()
    }
    /// Whether members `j0..j1` of scene `scene`'s group, staged together at
    /// the arena tail, each decode in place where they land. Each chunk
    /// decodes over the slice from its own output base to the end of its
    /// stored bytes, so a chunk early in the window has only what lies below
    /// it; the in-place margin is the one host/pack_scenes.py sizes the arena
    /// with. A window that merely fits the arena can still fail this:
    /// Tutorial_01's whole group did once Crossroads_10 grew the arena past
    /// it, and its first member's decode ran into its own compressed bytes.
    fn window_fits(&self, scene: usize, j0: usize, j1: usize) -> bool {
        let total = self.window_sectors(scene, j0, j1);
        if total == 0 || total * SECTOR_BYTES > ARENA_TOTAL {
            return false;
        }
        self.window_fits_at(scene, j0, j1, ARENA_TOTAL - total * SECTOR_BYTES)
    }
    /// `window_fits` with the window starting at `base` rather than at the
    /// arena tail.
    #[inline(never)]
    fn window_fits_at(&self, scene: usize, j0: usize, j1: usize, base: usize) -> bool {
        let g = 1 + scene;
        let total = self.window_sectors(scene, j0, j1);
        if total == 0 || base % 4 != 0 || base + total * SECTOR_BYTES > ARENA_TOTAL {
            return false;
        }
        let mut first = 0usize;
        for j in j0..j1 {
            let index = member(g, j);
            let Some((stored, _, _)) = chunk_spec(index) else {
                return false;
            };
            let Some((raw, lo)) = in_place(scene, index) else {
                return false;
            };
            let end = base + first * SECTOR_BYTES + stored;
            if end < lo || end - lo < raw + (stored >> 8) + 32 {
                return false;
            }
            first += stored.div_ceil(SECTOR_BYTES);
        }
        true
    }
    fn tail_fits(&self, scene: usize) -> bool {
        self.window_fits(scene, 0, staged_len(1 + scene))
    }
    /// A group too large for the arena whole can still be staged in two
    /// windows: first everything the gate consumes before the scene decode
    /// (coverage, effect art, the atlases, which go to VRAM and the coverage
    /// buffer), then the scene and its metadata bank, read into the tail once
    /// the first window is spent. The first window is the part a background
    /// prefetch can hold under the resident scene, so the gate reads only the
    /// second. Crossroads_10's group is 252 sectors against a 209-sector arena
    /// since the False Knight's pages and parts joined it; its first window is
    /// 151 and its second 101.
    ///
    /// When that first window is itself too large, the second starts earlier:
    /// the first member it can start at with both windows fitting, so a group
    /// whose first window outgrows the arena by a sector still stages in two
    /// rather than chunk by chunk. Fungus1_06's first window (its code chunk,
    /// a 79-sector SFX bank, 15 atlases) grew from 204 to 208 sectors against
    /// a 207-sector arena when its code chunk grew from 34 to 38 sectors;
    /// read chunk by chunk with no prefetch, its gate from Fungus1_02 went
    /// from 89 to 414 ticks. Returns where the second window starts, None
    /// when the group stages whole or not at all.
    #[inline(never)]
    fn split_at(&self, scene: usize) -> Option<usize> {
        if self.tail_fits(scene) {
            return None;
        }
        let n = staged_len(1 + scene);
        let mut k = n - 2;
        while k > 0 {
            if self.window_fits(scene, 0, k) && self.window_fits(scene, k, n) {
                return Some(k);
            }
            k -= 1;
        }
        None
    }
    fn split_fits(&self, scene: usize) -> bool {
        self.split_at(scene).is_some()
    }
    /// Where a split group's second window goes: as low as its members'
    /// in-place decodes allow (the scene chunk's, in practice), so the first
    /// window's highest chunks, which the gate decodes last, lie above it and
    /// decode while it is read.
    #[inline(never)]
    // Compiled for size: once a scene load.
    #[cfg_attr(not(test), optimize(size))]
    fn split_b_base(&self, scene: usize) -> usize {
        let g = 1 + scene;
        let n = staged_len(g);
        let k = self.split_at(scene).unwrap_or(n - 2);
        let b = self.window_sectors(scene, k, n) * SECTOR_BYTES;
        // Each member needs its stored end at least raw+margin past its output
        // base; the lowest window start that gives every member that.
        let mut low = 0usize;
        let mut first = 0usize;
        for j in 0..n {
            let index = member(g, j);
            let (Some((stored, _, _)), Some((raw, lo))) = (chunk_spec(index), in_place(scene, index))
            else {
                return ARENA_TOTAL - b;
            };
            // The read can overlap A's last decodes. Their stored inputs
            // are above B, but their outputs start at the arena floor.
            // Fungus1_04 used to overwrite B's first atlas this way.
            if j < k {
                low = low.max(lo + raw);
                continue;
            }
            low = low
                .max((lo + raw + (stored >> 8) + 32).saturating_sub(stored + first * SECTOR_BYTES));
            first += stored.div_ceil(SECTOR_BYTES);
        }
        let low = low.next_multiple_of(4);
        if self.window_fits_at(scene, k, n, low) {
            low
        } else {
            ARENA_TOTAL - b
        }
    }
    /// Sectors a prefetch of `scene` may hold: the whole group when it stages
    /// whole, the first window when it stages in two, none otherwise.
    #[inline(never)]
    fn staged_prefix(&self, scene: usize) -> usize {
        if self.tail_fits(scene) {
            self.group_sectors(scene)
        } else if let Some(k) = self.split_at(scene) {
            self.window_sectors(scene, 0, k)
        } else {
            0
        }
    }
    /// Sectors at the head of `scene`'s group that no read needs: its code
    /// chunk, when every module the room needs is resident.
    fn code_skip(&self, scene: usize) -> usize {
        crate::modules::code_chunk(scene)
            .filter(|_| {
                crate::modules::all_code_resident(scene) || crate::modules::code_coming(scene)
            })
            .map_or(0, |k| crate::modules::chunk_len(k).div_ceil(SECTOR_BYTES))
    }
    /// First disc sector of scene `scene`'s group, as a WORLD.PAK-relative LBA.
    fn group_lba(&self, scene: usize) -> u32 {
        WORLD_PACK_DEFAULT_LBA + self.group_bases[1 + scene]
    }
    /// Choose how the admission of `scene` stages its chunks. A group that fits
    /// the arena is staged whole at the tail: what a prefetch already put
    /// there stays, and the rest is one read (one seek) started now, so later
    /// chunks keep arriving while earlier ones decode.
    #[inline(never)]
    // Compiled for size: once a scene load.
    #[cfg_attr(not(test), optimize(size))]
    fn stage_group(&mut self, scene: usize) -> Result<Stage, LoadError> {
        self.init()?;
        unsafe {
            GROUP_LANDED = usize::MAX;
        }
        let split = self.split_fits(scene);
        let total = self.staged_prefix(scene);
        if total == 0 {
            prefetch_discard();
            return Ok(Stage::Read);
        }
        let base = ARENA_TOTAL - total * SECTOR_BYTES;
        // `skip`: the code chunk's sectors when the room's code is already
        // resident (installed while the Knight walked here); nothing reads
        // them. They count as staged, so every chunk keeps its place.
        let (mut skip, mut held, adopted) = prefetch_take(scene, total, self.code_skip(scene), !split);

        // The sectors a prefix kept in spare VRAM pages come back to their places in the group.
        let (spill_first, spill_held) = unsafe { SPILL_TAKEN };
        if spill_held > 0 {
            if self.restore_spill(base, spill_first, spill_held) {
                unsafe {
                    HK_SPILL_RESTORED += spill_held as u32;
                }
                crate::gate_probe::note(22, spill_held as u32);
            } else {
                // Not what went in: read the group's own sectors from the disc.
                unsafe {
                    HK_SPILL_BAD += 1;
                }
                skip = spill_first;
                held = 0;
            }
        }
        crate::gate_probe::event(9, scene as u32, (skip + held) as u32 | (adopted as u32) << 15);
        let pre = skip + held;
        if adopted {
            // The prefetch still reading is exactly the read this gate would
            // start: decode its chunks as they land instead of waiting for all.
            crate::gate_probe::note(20, pre as u32);
            crate::gate_probe::note(21, total as u32);
            return Ok(Stage::Tail { base, pre });
        }
        crate::gate_probe::note(20, pre as u32);
        crate::gate_probe::note(21, total as u32);
        if held > 0 && pre < total {
            // A partial prefetch is the group's prefix, left at the very end
            // of the arena while the resident scene still needed the rest.
            // Slide it down to where the whole group goes (a few ms).
            let arena = unsafe {
                core::slice::from_raw_parts_mut((&raw mut BUFFERS.words).cast::<u8>(), ARENA_TOTAL)
            };
            let from = ARENA_TOTAL - held * SECTOR_BYTES;
            let to = base + skip * SECTOR_BYTES;
            let mut done = 0;
            while done < held * SECTOR_BYTES {
                let n = (held * SECTOR_BYTES - done).min(16384);
                arena.copy_within(from + done..from + done + n, to + done);
                done += n;
                checkpoint();
            }
        }
        if pre < total {
            crate::gate_probe::set(crate::gate_probe::DRIVE);
            // Music that outlasts this read is refilled at the gate's end
            // rather than with two seeks now.
            if crate::music::outlasts_read(total - pre) {
                // Stopping a top-up pays for a short read; a long one would
                // leave the next gate short of music instead.
                if total - pre <= CUT_MUSIC_MAX {
                    cut_music();
                }
                drive_idle();
            } else {
                room_drive();
            }
            crate::gate_probe::set(crate::gate_probe::CD);
            crate::gate_probe::read_started();
            let destination = unsafe {
                (&raw mut BUFFERS.words)
                    .cast::<u8>()
                    .add(base + pre * SECTOR_BYTES)
                    .cast::<u32>()
            };
            if let Err(diag) = unsafe {
                cd_stream::start(destination, total - pre, self.group_lba(scene) + pre as u32)
            } {
                unsafe {
                    HK_CD_DIAG = diag;
                }
                return Err(LoadError::PayloadRead);
            }
            scene_sectors(total - pre);
        }
        if split {
            unsafe {
                HK_SPLIT_GATES = HK_SPLIT_GATES.saturating_add(1);
            }
            self.split_b = None;
            return Ok(Stage::Split {
                base,
                pre,
                a: total,
            });
        }
        Ok(Stage::Tail { base, pre })
    }
    /// Make chunk `index`'s stored bytes available for a decode over the
    /// slice that starts at `lo`: the slice's end and where the stored bytes
    /// begin inside it (zero: at the front, the decoder relocates them).
    #[inline(never)]
    // Compiled for size: once a chunk of a scene load; the drive is what it waits for.
    #[cfg_attr(not(test), optimize(size))]
    fn stage(&mut self, index: usize, st: Stage, lo: usize) -> Result<(usize, usize), LoadError> {
        let e = self.entry(index)?;
        match st {
            Stage::Read => {
                self.read(e, lo)?;
                Ok((SCENE_ARENA_BYTES, 0))
            }
            Stage::Tail { base, pre } => {
                let (group, _) = group_of(index).ok_or(LoadError::HeaderInvalid)?;
                let first = (e.sector_offset - self.group_bases[group]) as usize;
                let need = (first + e.sector_count as usize).saturating_sub(pre);
                // The group's read is over and the drive moved on (the room's
                // art): what it stored was counted when it ended.
                let landed = unsafe { GROUP_LANDED };
                if landed != usize::MAX {
                    if landed < need {
                        return Err(LoadError::PayloadRead);
                    }
                } else if need > 0 {
                    crate::gate_probe::set(crate::gate_probe::CD);
                    loop {
                        if cd_stream::received() >= need {
                            break;
                        }
                        match cd_stream::status() {
                            cd_stream::Status::Failed(diag) => {
                                unsafe {
                                    HK_CD_DIAG = diag;
                                }
                                return Err(LoadError::PayloadRead);
                            }
                            cd_stream::Status::Done | cd_stream::Status::Idle => {
                                if cd_stream::received() < need {
                                    return Err(LoadError::PayloadRead);
                                }
                                break;
                            }
                            cd_stream::Status::Busy => {
                                checkpoint();
                                core::hint::spin_loop();
                            }
                        }
                    }
                    crate::gate_probe::set(crate::gate_probe::OTHER);
                }
                let start = base + first * SECTOR_BYTES;
                if start < lo {
                    return Err(LoadError::RoomMismatch);
                }
                Ok((start + e.byte_size as usize, start - lo))
            }
            Stage::Split { base, pre, a } => {
                let (group, _) = group_of(index).ok_or(LoadError::HeaderInvalid)?;
                let first = (e.sector_offset - self.group_bases[group]) as usize;
                let scene = group - 1;
                let b_sectors = self.group_sectors(scene) - a;
                // The second window's read starts once every first-window
                // chunk it overlaps is spent: at the first chunk above it, or
                // at the scene chunk. The gate consumes in group order, which
                // is address order within the window, so that is exact.
                let b_low = self.split_b_base(scene);
                let b_end = b_low + b_sectors * SECTOR_BYTES;
                if self.split_b.is_none() && (first >= a || base + first * SECTOR_BYTES >= b_end) {
                    crate::gate_probe::set(crate::gate_probe::CD);
                    // The rest of the first window may still be arriving.
                    loop {
                        match cd_stream::status() {
                            cd_stream::Status::Busy => {
                                checkpoint();
                                core::hint::spin_loop();
                            }
                            cd_stream::Status::Failed(diag) => {
                                unsafe {
                                    HK_CD_DIAG = diag;
                                }
                                return Err(LoadError::PayloadRead);
                            }
                            cd_stream::Status::Done | cd_stream::Status::Idle => break,
                        }
                    }
                    crate::gate_probe::set(crate::gate_probe::DRIVE);
                    room_drive();
                    crate::gate_probe::set(crate::gate_probe::CD);
                    crate::gate_probe::read_started();
                    let destination = unsafe {
                        (&raw mut BUFFERS.words)
                            .cast::<u8>()
                            .add(b_low)
                            .cast::<u32>()
                    };
                    if let Err(diag) = unsafe {
                        cd_stream::start(destination, b_sectors, self.group_lba(scene) + a as u32)
                    } {
                        unsafe {
                            HK_CD_DIAG = diag;
                        }
                        return Err(LoadError::PayloadRead);
                    }
                    scene_sectors(b_sectors);
                    self.split_b = Some(b_low);
                }
                if first < a {
                    // A first-window chunk: already landed (the read above only
                    // starts once the first window's own read is over).
                    let start = base + first * SECTOR_BYTES;
                    if self.split_b.is_none() {
                        return self.stage(index, Stage::Tail { base, pre }, lo);
                    }
                    if start < lo {
                        return Err(LoadError::RoomMismatch);
                    }
                    return Ok((start + e.byte_size as usize, start - lo));
                }
                let b_base = self.split_b.ok_or(LoadError::RoomMismatch)?;
                let need = first - a + e.sector_count as usize;
                crate::gate_probe::set(crate::gate_probe::CD);
                loop {
                    if cd_stream::received() >= need {
                        break;
                    }
                    match cd_stream::status() {
                        cd_stream::Status::Failed(diag) => {
                            unsafe {
                                HK_CD_DIAG = diag;
                            }
                            return Err(LoadError::PayloadRead);
                        }
                        cd_stream::Status::Done | cd_stream::Status::Idle => {
                            if cd_stream::received() < need {
                                return Err(LoadError::PayloadRead);
                            }
                            break;
                        }
                        cd_stream::Status::Busy => {
                            checkpoint();
                            core::hint::spin_loop();
                        }
                    }
                }
                crate::gate_probe::set(crate::gate_probe::OTHER);
                let start = b_base + (first - a) * SECTOR_BYTES;
                if start < lo {
                    return Err(LoadError::RoomMismatch);
                }
                Ok((start + e.byte_size as usize, start - lo))
            }
        }
    }
    /// The destination is a private suffix; terminal Done includes Pause so
    /// no IRQ can continue writing when decoding or SPU upload begins.
    /// Inlined into its loaders, as main's build had it: out of line it made each caller
    /// larger, and the loaders sit in front of the hot text.
    #[inline(always)]
    fn read(&mut self, entry: PackEntry, offset: usize) -> Result<(), LoadError> {
        crate::gate_probe::set(crate::gate_probe::DRIVE);
        room_drive();
        crate::gate_probe::set(crate::gate_probe::CD);
        crate::gate_probe::read_started();
        if offset % 4 != 0
            || offset > SCENE_ARENA_BYTES
            || entry.sector_count as usize > (SCENE_ARENA_BYTES - offset) / SECTOR_BYTES
        {
            return Err(LoadError::RoomMismatch);
        }
        let destination = unsafe {
            (&raw mut BUFFERS.words)
                .cast::<u8>()
                .add(offset)
                .cast::<u32>()
        };
        if let Err(diag) = unsafe {
            cd_stream::start(
                destination,
                entry.sector_count as usize,
                WORLD_PACK_DEFAULT_LBA + entry.sector_offset,
            )
        } {
            unsafe {
                HK_CD_DIAG = diag;
            }
            return Err(LoadError::PayloadRead);
        }
        scene_sectors(entry.sector_count as usize);
        loop {
            checkpoint();
            match cd_stream::status() {
                cd_stream::Status::Done => {
                    crate::gate_probe::set(crate::gate_probe::OTHER);
                    return Ok(());
                }
                cd_stream::Status::Failed(diag) => {
                    unsafe {
                        HK_CD_DIAG = diag;
                    }
                    return Err(LoadError::PayloadRead);
                }
                cd_stream::Status::Idle | cd_stream::Status::Busy => core::hint::spin_loop(),
            }
        }
    }
    /// Stage one ADPCM bank in the arena front and hand back its exact checked
    /// bytes. The caller uploads them to the SPU and keeps nothing, the same
    /// deal `prepare_effect_art` makes with VRAM.
    ///
    /// Bootstrap only, and the refusal below is the whole reason: the banks
    /// share the scene arena, so a load while a scene is admitted would write
    /// over the resident scene and every view borrowed from it.
    ///
    /// The arena is word aligned and the bank starts at its front, which is
    /// what keeps the SDK's SPU DMA upload path available; the banks used to
    /// get that from their own `repr(align(4))` static.
    /// Two passes through a stack sector preserve every admitted arena byte.
    /// The first validates the complete bank; the second installs it while
    /// publication is revoked. I/O/hash failure cannot publish a partial bank.
    /// (A single validate-and-install pass measured slower on the gate tour: the voices' release
    /// then has to finish before the read instead of behind the validating pass.)
    #[inline(never)]
    #[cfg_attr(not(test), optimize(size))]
    fn prepare_runner_audio(&mut self,scene:usize)->Result<(),LoadError> {
        // A room without a Runner or Zombie Shield never plays the bank: keep whichever family the
        // SPU holds, so only the gate into a room of the other family pays for the swap.
        let Some(mossman)=runner_family(scene) else {return Ok(());};
        if crate::runner_audio::family_ready(mossman) {return Ok(());}
        self.init()?;
        let index=if mossman {MOSSMAN_BANK}else{2};
        let (size,checksum)=AUDIO_BANKS[index];
        let entry=self.entry(audio_bank_index(index))?;
        if entry.byte_size as usize!=size || size%16!=0 || size>20464 {return Err(LoadError::RoomMismatch);}
        let end = entry.sector_offset.checked_add(entry.sector_count).ok_or(LoadError::HeaderInvalid)?;
        if entry.sector_count as usize != size.div_ceil(SECTOR_BYTES)
            || entry.sector_offset < self.group_bases[0] || end > self.group_bases[1] {
            return Err(LoadError::HeaderInvalid);
        }
        let lba = WORLD_PACK_DEFAULT_LBA.checked_add(entry.sector_offset).ok_or(LoadError::HeaderInvalid)?;
        lba.checked_add(entry.sector_count).ok_or(LoadError::HeaderInvalid)?;
        // Read ahead with the prefetch: validate and upload it from RAM.
        let b = prefetch_state().bank;
        if b.ok && !b.map && b.scene == scene && b.sectors == size.div_ceil(SECTOR_BYTES) {
            prefetch_state().bank.ok = false;
            let bytes = unsafe {
                core::slice::from_raw_parts((&raw const BUFFERS.words).cast::<u8>().add(b.at), size)
            };
            let mut hash = psx_pack::Fnv32::new();
            let mut good = true;
            for (i, part) in bytes.chunks(SECTOR_BYTES).enumerate() {
                crate::input::checkpoint();
                good &= crate::runner_audio::validate_fragment(mossman, i * SECTOR_BYTES, part);
                hash.update_bulk(part);
            }
            if good && hash.finish() == checksum && crate::runner_audio::begin_overlay() {
                for (i, part) in bytes.chunks(SECTOR_BYTES).enumerate() {
                    crate::input::checkpoint();
                    crate::runner_audio::upload_fragment(i * SECTOR_BYTES, part);
                }
                crate::runner_audio::finish_overlay(mossman);
                unsafe {
                    HK_BANK_AHEAD_USED += 1;
                }
                return Ok(());
            }
        }
        unsafe {
            HK_BANK_GATE_READS += 1;
        }
        prefetch_discard();
        room_drive();
        let mut words=[0u32;SECTOR_WORDS];
        for pass in 0..2 {
            if pass==1 && !crate::runner_audio::begin_overlay() {return Err(LoadError::RoomMismatch);}
            // A stream session of the scene core (CORE-ABI.md 3.1): one seek-first start, then a sector at a time into
            // `words`, validated (and on the second pass uploaded) as it lands, then the core's proven Pause.
            if core_cd::client_attach()!=0 {return Err(LoadError::PayloadRead);}
            if core_cd::stream_open(lba,0)!=0 {
                core_cd::client_detach();
                return Err(LoadError::PayloadRead);
            }
            let result=(|| {
                let mut hash=psx_pack::Fnv32::new();
                let mut offset=0;
                while offset<size {
                    checkpoint();
                    // SAFETY: `words` is one sector, word aligned.
                    if unsafe{core_cd::stream_sector(words.as_mut_ptr())}!=0 {return Err(LoadError::PayloadRead);}
                    unsafe{HK_CD_SECTORS_READ=HK_CD_SECTORS_READ.saturating_add(1)};
                    scene_sectors(1);
                    let n=(size-offset).min(SECTOR_BYTES);
                    let bytes=unsafe{core::slice::from_raw_parts(words.as_ptr().cast::<u8>(),n)};
                    if !crate::runner_audio::validate_fragment(mossman,offset,bytes){return Err(LoadError::RoomMismatch);}
                    hash.update_bulk(bytes);
                    if pass==1 {crate::runner_audio::upload_fragment(offset,bytes);}
                    offset+=n;
                }
                if hash.finish()!=checksum {return Err(LoadError::RoomMismatch);}
                Ok(())
            })();
            let paused=core_cd::pause();
            core_cd::client_detach();
            result?;
            if paused!=0 || !core_prove_stop() {return Err(LoadError::PayloadRead);}
        }
        crate::runner_audio::finish_overlay(mossman);
        Ok(())
    }
    #[inline(never)]
    #[cfg_attr(not(test), optimize(size))]
    fn audio_bank(&mut self, bank: usize) -> Result<&[u8], LoadError> {
        self.init()?;
        if self.loaded_scenes != 0 {
            return Err(LoadError::Ambience);
        }
        let (size, checksum) = AUDIO_BANKS[bank];
        let entry = self.entry(audio_bank_index(bank))?;
        if entry.byte_size as usize != size {
            return Err(LoadError::RoomMismatch);
        }
        self.read(entry, 0)?;
        let bytes =
            unsafe { core::slice::from_raw_parts((&raw const BUFFERS.words).cast::<u8>(), size) };
        // The header entry was matched against this same pair at init(); this
        // checks the payload the drive actually delivered, as the scene, atlas
        // and coverage decoders do through the decoder's own checksum.
        let mut hash = psx_pack::Fnv32::new();
        for block in bytes.chunks(1024) {
            checkpoint();
            hash.update_bulk(block);
        }
        if hash.finish() != checksum {
            return Err(LoadError::Checksum);
        }
        Ok(bytes)
    }
    /// Bootstrap-only ambient loading reuses free RAM before any scene is
    /// admitted. Later calls are no-ops: all ambient samples live in SPU or
    /// the dedicated main-RAM stream cache, with no playback-time CD access.
    ///
    /// The three sample banks load here for the same reason and under the same
    /// invariant. SPU order matters and is preserved: `audio::init` already
    /// reset the SPU before the title screen, and nothing below resets it, so
    /// the SFX bank goes first, then ambience, Focus, Geo and Runner above it.
    #[inline(never)]
    #[cfg_attr(not(test), optimize(size))]
    pub fn prepare_ambience(&mut self) -> Result<(), LoadError> {
        if crate::audio::ready()
            && crate::ambience::is_ready()
            && crate::focus_audio::ready()
            && crate::geo_audio::ready()
            && crate::runner_audio::ready()
            && crate::audio::world_ready()
            && crate::game_map::ready()
        {
            return Ok(());
        }
        if self.loaded_scenes != 0 {
            mark(3, LoadError::Ambience as u32);
            return Err(LoadError::Ambience);
        }
        mark(1, 0);
        let result = (|| {
            self.init()?;
            if !crate::audio::ready() {
                let bank = self.audio_bank(0)?;
                crate::audio::upload(bank);
            }
            // No clip yet: each is read by the scene gate whose area first plays it.
            crate::ambience::begin_load();
            if !crate::ambience::finish_load() {
                return Err(LoadError::Ambience);
            }
            if !crate::focus_audio::ready() {
                let entry = self.entry(FOCUS_INDEX)?;
                self.read(entry, 0)?;
                let bytes = unsafe {
                    core::slice::from_raw_parts(
                        (&raw const BUFFERS.words).cast::<u8>(),
                        entry.byte_size as usize,
                    )
                };
                if !crate::focus_audio::upload(bytes) {
                    return Err(LoadError::Ambience);
                }
            }
            if !crate::geo_audio::ready() {
                let bank = self.audio_bank(1)?;
                crate::geo_audio::upload(bank);
            }
            if !crate::runner_audio::ready() {
                let bank = self.audio_bank(2)?;
                crate::runner_audio::upload(bank);
            }
            // Only when the read before the title failed; it is normally done.
            self.prepare_world_sfx()?;
            Ok(())
        })();
        if let Err(error) = result {
            mark(3, error as u32);
        }
        result
    }
    /// The world one-shots (enemy death, the Knight's death, menu confirm and
    /// start, the Lifeblood cocoon), read before the title screen: the title
    /// menu plays two of them, and before it nothing else owns the drive or the
    /// arena. The pad sampler is not running yet, so the read consumes no poll
    /// and an input tape stays aligned. A failure costs those sounds until
    /// bootstrap reads the bank again through `prepare_ambience`'s retry.
    ///
    /// The quick map's art follows it on the disc and is read here too, for
    /// the same reasons, and uploaded to its page, which the title art does
    /// not touch.
    pub fn prepare_world_sfx(&mut self) -> Result<(), LoadError> {
        if !crate::audio::world_ready() {
            let bank = self.audio_bank(WORLD_BANK)?;
            crate::audio::upload_world(bank);
        }
        if !crate::game_map::ready() {
            let blob = self.audio_bank(MAP_BANK)?;
            crate::game_map::upload(blob, checkpoint);
        }
        crate::game_map::restore_second();
        Ok(())
    }
    /// The title art's common part, staged in the arena front: before the title (nothing
    /// else owns the drive or the arena then) and on a failed load's retry
    /// screen. The caller uploads it to VRAM before the arena is used again. The rest of the
    /// chunk is the other title styles (`style_art`).
    pub fn menu_art(&mut self) -> Result<&[u8], LoadError> {
        self.stage_menu(0, crate::boot_art::BOOT_COMMON_BYTES, 0, crate::boot_art::BOOT_COMMON_CHECKSUM)
    }
    /// The title's code (modules.rs `TITLE`): its chunk, which heads the title art on the disc, read into the arena
    /// behind the art's common part and installed into the pool. Before the title and on a failed load's retry
    /// screen, right after `menu_art` (whose bytes it leaves alone); `title::close` evicts the module again. Does
    /// nothing in a build that links the title resident (`HK_RESIDENT_MODULES`).
    #[inline(never)]
    pub fn title_code(&mut self) -> Result<(), LoadError> {
        let Some(chunk) = crate::modules::boot_chunk(crate::modules::TITLE) else {
            return Ok(());
        };
        self.init()?;
        if self.loaded_scenes != 0 {
            return Err(LoadError::Ambience);
        }
        let entry = self.entry(CODE_INDEX + chunk)?;
        // Read at run time, not folded: the common part's size differs between the shipping and the
        // route-input build, and folded it made this the one function whose code differs between them,
        // which a searched hot-text placement (game/hk.layout) cannot list for both.
        // SAFETY: a plain read of an immutable static.
        let at = unsafe { core::ptr::read_volatile(&raw const TITLE_CODE_AT) };
        self.read(entry, at)?;
        let bytes = unsafe {
            core::slice::from_raw_parts(
                (&raw const BUFFERS.words).cast::<u8>().add(at),
                entry.byte_size as usize,
            )
        };
        if fnv(bytes) != entry.checksum {
            return Err(LoadError::Checksum);
        }
        if crate::modules::install_boot(crate::modules::TITLE, bytes) {
            Ok(())
        } else {
            Err(LoadError::Checksum)
        }
    }
    /// One of the other title styles, read from its sectors of the title chunk into the arena after
    /// the common part (which stays in place): its background and its extras, from the
    /// background's first byte. Only before the first scene is loaded, and with the title's song stopped.
    #[inline(never)]
    pub fn style_art(&mut self, style: usize) -> Result<&[u8], LoadError> {
        let (start, extra_at, extra_len, checksum) = crate::boot_art::STYLE_ART[style];
        self.stage_menu(start as usize, (extra_at + extra_len) as usize, crate::boot_art::BOOT_COMMON_BYTES, checksum)
    }
    /// Bytes `from..to` of the title chunk (`from` on a sector boundary), staged `at` bytes into the arena and
    /// checked against `checksum`.
    #[inline(never)]
    fn stage_menu(&mut self, from: usize, to: usize, at: usize, checksum: u32) -> Result<&[u8], LoadError> {
        self.init()?;
        if self.loaded_scenes != 0 {
            return Err(LoadError::Ambience);
        }
        let entry = self.entry(MENU_INDEX)?;
        if entry.byte_size as usize != crate::boot_art::BOOT_ART_BYTES {
            return Err(LoadError::RoomMismatch);
        }
        let first = from / SECTOR_BYTES;
        let part = PackEntry {
            sector_offset: entry.sector_offset + first as u32,
            sector_count: (to.div_ceil(SECTOR_BYTES) - first) as u32,
            ..entry
        };
        self.read(part, at)?;
        let bytes = unsafe {
            core::slice::from_raw_parts((&raw const BUFFERS.words).cast::<u8>().add(at), to - from)
        };
        if fnv(bytes) != checksum {
            return Err(LoadError::Checksum);
        }
        Ok(bytes)
    }
    /// Read the quick map's art back into static page 18 after a scene that
    /// needed all nineteen pages (the False Knight's arena) wrote over it, at
    /// the first gate into a scene that leaves the page alone. Staged at the
    /// arena front like an ambience clip, before the scene's own reads.
    #[inline(never)]
    #[cfg_attr(not(test), optimize(size))]
    fn prepare_map(&mut self, scene: usize) -> Result<(), LoadError> {
        // The second page comes back from RAM, before this scene's atlases, which leave it alone.
        if scene_pages(scene) < hk_cache::residency::STATIC_PAGES - 1 {
            crate::game_map::restore_second();
        }
        if !map_needed(scene) {
            return Ok(());
        }
        // Read ahead below the prefix (`bank_needed`): checked against the manifest's FNV and uploaded
        // from RAM. Taken at the gate's start, beside the runner bank, before anything stages over it.
        let b = prefetch_state().bank;
        let (size, checksum) = AUDIO_BANKS[MAP_BANK];
        prefetch_state().bank.map = false;
        if b.ok && b.map && b.scene == scene && b.sectors == size.div_ceil(SECTOR_BYTES) {
            prefetch_state().bank.ok = false;
            let bytes = unsafe {
                core::slice::from_raw_parts((&raw const BUFFERS.words).cast::<u8>().add(b.at), size)
            };
            let mut hash = psx_pack::Fnv32::new();
            for block in bytes.chunks(1024) {
                checkpoint();
                hash.update_bulk(block);
            }
            if hash.finish() == checksum {
                crate::game_map::upload(bytes, checkpoint);
                unsafe {
                    HK_BANK_AHEAD_USED += 1;
                    HK_MAP_RELOADS = HK_MAP_RELOADS.saturating_add(1);
                }
                return Ok(());
            }
        }
        prefetch_guard(crate::game_map::BANK_BYTES.div_ceil(SECTOR_BYTES) * SECTOR_BYTES);
        let blob = self.audio_bank(MAP_BANK)?;
        crate::game_map::upload(blob, checkpoint);
        unsafe {
            HK_MAP_RELOADS = HK_MAP_RELOADS.saturating_add(1);
        }
        Ok(())
    }
    /// Stage one ambience clip in the arena front and hand it to the mixer,
    /// which checks it and moves it to RAM or to its SPU address.
    fn ambience_clip(&mut self, index: usize) -> Result<(), LoadError> {
        if self.loaded_scenes != 0 {
            return Err(LoadError::Ambience);
        }
        let entry = self.entry(SCENE_COUNT + index)?;
        self.read(entry, 0)?;
        let bytes = unsafe {
            core::slice::from_raw_parts(
                (&raw const BUFFERS.words).cast::<u8>(),
                entry.byte_size as usize,
            )
        };
        crate::gate_probe::set(crate::gate_probe::AMBIENCE);
        if !crate::ambience::upload(index, bytes) {
            return Err(LoadError::Ambience);
        }
        Ok(())
    }
    /// Load the ambience clips the scene's cue plays that its area has not
    /// loaded yet, while the arena is still free to stage them. Most gates
    /// stay inside one area and read nothing here.
    #[inline(never)]
    #[cfg_attr(not(test), optimize(size))]
    fn prepare_scene_ambience(&mut self, scene: usize) -> Result<(), LoadError> {
        self.init()?;
        let wanted = crate::ambience::missing(SCENE_MANIFEST[scene].scene_id);
        for index in 0..CLIP_COUNT {
            if wanted & (1 << index) != 0 {
                self.ambience_clip(index)?;
            }
        }
        Ok(())
    }
    /// The scene's one-shot bank, first in its group: checked, then uploaded
    /// to the SPU addresses the cook placed it at (scene_sfx.rs). The bytes
    /// are the group's own prefix, consumed before any decode reuses them.
    // Out of line and at size (dev 8 MiB fit, 12-05): once a scene load.
    #[inline(never)]
    #[cfg_attr(not(test), optimize(size))]
    fn prepare_scene_sfx(&mut self, scene: usize, st: Stage) -> Result<(), LoadError> {
        crate::scene_sfx::invalidate();
        let id = SCENE_MANIFEST[scene].scene_id as usize;
        let (len, checksum) = crate::scene_sfx::chunk(id);
        let (end, input) = self.stage(SCENE_SFX_INDEX + scene, st, 0)?;
        if end < input + len {
            return Err(LoadError::RoomMismatch);
        }
        let bytes = unsafe {
            core::slice::from_raw_parts((&raw const BUFFERS.words).cast::<u8>().add(input), len)
        };
        let mut hash = psx_pack::Fnv32::new();
        let mut sum = checksum;
        if !preverified(SCENE_SFX_INDEX + scene) {
            for block in bytes.chunks(1024) {
                checkpoint();
                hash.update_bulk(block);
            }
            sum = hash.finish();
        }
        if sum != checksum {
            return Err(LoadError::Checksum);
        }
        // At pitch 743 the first 453 ADPCM blocks of startGame last
        // 1.586 s, all 785 blocks last 2.75 s. Allow a partial first IRQ.
        // Keep armed through early preload, a fast second gate and retries.
        if let Some(start) = self.title_done {
            let blanks = if id == crate::shaman::SHAMAN_SCENE { 168 } else { 98 };
            while psx_rt::interrupts::vblank_count().wrapping_sub(start) < blanks {
                if !psx_rt::interrupts::try_wait_vblank(4_000_000) {
                    return Err(LoadError::Ambience);
                }
            }
            if psx_rt::interrupts::vblank_count().wrapping_sub(start) >= 168 {
                self.title_done = None;
            }
        }
        // King's Pass and two Moss Knight rooms use a bank with no Runner or Shield.
        // Drain all three voices before writing and publish only after upload.
        let borrow = crate::scene_sfx::BANKS[id].3 & crate::scene_sfx::RUNNER_LOAN != 0;
        if borrow && (runner_family(scene).is_some() || !crate::runner_audio::begin_overlay()) {
            return Err(LoadError::RoomMismatch);
        }
        crate::scene_sfx::upload(id, bytes);
        if borrow {
            crate::runner_audio::finish_scene_loan();
        }
        let code = crate::modules::code_chunk(scene).map_or(0, |k| crate::modules::chunk_len(k).div_ceil(SECTOR_BYTES));
        crate::scene_sfx::set_chunk_lba(self.group_lba(scene) + code as u32);
        Ok(())
    }
    /// The scene's enemy types (spec_pool.rs), the group's chunk before the scene: decoded into the pool
    /// from the bytes where they landed, before any decode reuses them.
    #[inline(never)]
    #[cfg_attr(not(test), optimize(size))]
    fn prepare_specs(&mut self, scene: usize, st: Stage) -> Result<(), LoadError> {
        let (end, input) = self.stage(SPEC_INDEX + scene, st, 0)?;
        let len = crate::spec_pool::CHUNK_BYTES;
        if end < input + len {
            return Err(LoadError::RoomMismatch);
        }
        let bytes = unsafe {
            core::slice::from_raw_parts((&raw const BUFFERS.words).cast::<u8>().add(input), len)
        };
        if crate::spec_pool::load(SCENE_MANIFEST[scene].scene_id as usize, bytes) {
            Ok(())
        } else {
            Err(LoadError::RoomMismatch)
        }
    }
    /// The scene's code modules (modules.rs): resident already when the
    /// prefetch let them install while the Knight walked here; otherwise
    /// installed now from the group's first chunk. Nothing of the outgoing
    /// scene runs during an admission, and nothing of this one yet.
    #[inline(never)]
    #[cfg_attr(not(test), optimize(size))]
    fn prepare_code(&mut self, scene: usize, st: Stage) -> Result<(), LoadError> {
        let Some(k) = crate::modules::code_chunk(scene) else {
            crate::modules::admit(scene, || None);
            return Ok(());
        };
        let len = crate::modules::chunk_len(k);
        let ok = crate::modules::admit(scene, || {
            let (end, input) = self.stage(CODE_INDEX + k, st, 0).ok()?;
            if end < input + len {
                return None;
            }
            Some(unsafe {
                core::slice::from_raw_parts((&raw const BUFFERS.words).cast::<u8>().add(input), len)
            })
        });
        if ok {
            Ok(())
        } else {
            Err(LoadError::Checksum)
        }
    }
    /// Stages proofs only while no geometry view is admitted, then preserves
    /// their checked bytes in the separate scene-owned coverage arena.
    #[inline(never)]
    #[cfg_attr(not(test), optimize(size))]
    fn prepare_coverage(&mut self, scene: usize, st: Stage) -> Result<(), LoadError> {
        self.init()?;
        let c = COVERAGE_MANIFEST[scene];
        if self.coverage_scene == scene && self.coverage_len == c.raw_len {
            return Ok(());
        }
        if self.loaded_scenes != 0 {
            return Err(LoadError::Coverage);
        }
        self.coverage_scene = EMPTY;
        self.coverage_len = 0;
        unsafe {
            HK_COVERAGE_SCENE = 0;
            HK_COVERAGE_BYTES = 0;
        }
        let (end, input) = self.stage(c.chunk_id - 1, st, 0)?;
        let arena =
            unsafe { core::slice::from_raw_parts_mut((&raw mut BUFFERS.words).cast::<u8>(), end) };
        let mut decoder = Decoder::new_bytes(c.stored_len, c.stored_fnv, c.raw_len, c.raw_fnv)
            .at(input)
            .hashed(preverified(c.chunk_id - 1));
        loop {
            checkpoint();
            unsafe {
                HK_ROOM_DECODE_PHASE = decoder.phase_id();
            }
            crate::gate_probe::set(crate::gate_probe::decoder(decoder.phase_id()));
            match decoder.step(arena, DECODE_STEP) {
                Ok(Some(len)) => {
                    if len != c.raw_len {
                        return Err(LoadError::Coverage);
                    }
                    break;
                }
                Ok(None) => {}
                Err(error) => {
                    return Err(match error {
                        DecodeError::Checksum => LoadError::Checksum,
                        DecodeError::Decompress => LoadError::Decompress,
                        DecodeError::RoomFormat => LoadError::Coverage,
                    })
                }
            }
        }
        crate::gate_probe::set(crate::gate_probe::COVERAGE_CHECK);
        let expected = CoverageExpected {
            scene_id: c.scene_id,
            scene_raw_fnv: c.scene_raw_fnv,
            atlas_fnv: c.atlas_fnv,
            draw_pool_count: c.draw_pool_count,
        };
        let mut check = CoverageValidation::new(&arena[..c.raw_len], expected)
            .map_err(|_| LoadError::Coverage)?;
        loop {
            checkpoint();
            if check.step(32).map_err(|_| LoadError::Coverage)? {
                break;
            }
        }
        check.finish().map_err(|_| LoadError::Coverage)?;
        let destination = unsafe {
            core::slice::from_raw_parts_mut(
                (&raw mut COVERAGE_BUFFER.words).cast::<u8>(),
                c.raw_len,
            )
        };
        for (source, destination) in arena[..c.raw_len]
            .chunks(1024)
            .zip(destination.chunks_mut(1024))
        {
            checkpoint();
            destination.copy_from_slice(source);
        }
        self.coverage_scene = scene;
        self.coverage_len = c.raw_len;
        unsafe {
            HK_COVERAGE_LOADS = HK_COVERAGE_LOADS.saturating_add(1);
            HK_COVERAGE_BYTES = c.raw_len as u32;
            HK_COVERAGE_SCENE = scene as u32 + 1;
        }
        Ok(())
    }
    /// Decode the scene's effect texels into the arena front and upload them to
    /// the fixed effect VRAM rects. Runs before the scene decode owns the arena;
    /// VRAM keeps the texels, so nothing stays resident in RAM.
    #[inline(never)]
    #[cfg_attr(not(test), optimize(size))]
    fn prepare_effect_art(&mut self, scene: usize, st: Stage) -> Result<(), LoadError> {
        self.init()?;
        let f = EFFECT_ART_MANIFEST[SCENE_MANIFEST[scene].scene_id as usize];
        if self.effect_scene == scene {
            return Ok(());
        }
        if self.loaded_scenes != 0 {
            return Err(LoadError::EffectArt);
        }
        self.effect_scene = EMPTY;
        let (end, input) = self.stage(
            EFFECT_INDEX + SCENE_MANIFEST[scene].scene_id as usize,
            st,
            0,
        )?;
        let arena =
            unsafe { core::slice::from_raw_parts_mut((&raw mut BUFFERS.words).cast::<u8>(), end) };
        let mut decoder = Decoder::new_bytes(f.stored_len, f.stored_fnv, f.raw_len, f.raw_fnv)
            .at(input)
            .hashed(preverified(
                EFFECT_INDEX + SCENE_MANIFEST[scene].scene_id as usize,
            ));
        loop {
            checkpoint();
            crate::gate_probe::set(crate::gate_probe::decoder(decoder.phase_id()));
            match decoder.step(arena, DECODE_STEP) {
                Ok(Some(len)) => {
                    if len != f.raw_len {
                        return Err(LoadError::EffectArt);
                    }
                    break;
                }
                Ok(None) => {}
                Err(error) => {
                    return Err(match error {
                        DecodeError::Checksum => LoadError::Checksum,
                        DecodeError::Decompress => LoadError::Decompress,
                        DecodeError::RoomFormat => LoadError::EffectArt,
                    })
                }
            }
        }
        crate::gate_probe::set(crate::gate_probe::UPLOAD);
        psx_gpu::draw_sync();
        // The last decoder step, the GPU drain and the two uploads below were one stretch between pad polls: on
        // one build the Crossroads_07 load of journey-crossroads carried a poll over a VBlank (759,177 bus cycles
        // in that tick against 571,236 a VBlank) when the loads' work moved by a tick.
        checkpoint();
        if !crate::world::particles::break_effects::load_scene(
            SCENE_MANIFEST[scene].scene_id as usize,
            &arena[..f.raw_len],
        ) {
            return Err(LoadError::EffectArt);
        }
        // The scene's Geo bank (coins and rocks) follows the particle art in the same chunk.
        checkpoint();
        if !crate::geo_render::upload_scene(&arena[..f.raw_len]) {
            return Err(LoadError::EffectArt);
        }
        self.effect_scene = scene;
        Ok(())
    }
    /// Stage and validate the immutable HKWMTA bank before any scene object
    /// view is published. Metadata is copied into the unused, aligned tail of
    /// the admitted scene arena; the scene decoder only writes the scene's
    /// raw prefix and later CD scratch reads stay in the arena's front.
    #[inline(never)]
    #[cfg_attr(not(test), optimize(size))]
    fn prepare_metadata(&mut self, scene: usize, st: Stage) -> Result<(), LoadError> {
        self.init()?;
        let m = WORLD_META_MANIFEST[scene];
        if self.metadata_scene == scene && self.metadata_len == m.raw_len {
            return Ok(());
        }
        // The resident scene owns the arena; the bank lives in the tail beyond it.
        if self.loaded_scenes == 0 || (SCENE_GATE_LOAD && self.resident_scene != scene) {
            return Err(LoadError::WorldMeta);
        }
        self.revoke_metadata();
        let scene_tail = (SCENE_MANIFEST[scene].raw_len.saturating_add(3)) & !3;
        // The scene's own bank, which host/pack_scenes.py sized this arena to
        // hold behind every scene (not the widest bank of all).
        let own = ((m.raw_len + 3) & !3).max(m.stored_len.div_ceil(SECTOR_BYTES) * SECTOR_BYTES);
        if scene_tail
            .checked_add(own)
            .is_none_or(|end| end > SCENE_ARENA_BYTES)
        {
            return Err(LoadError::WorldMeta);
        }
        // Read and decode in place within the tail: the decoder relocates the
        // compressed bytes to the end of this slice, never over the scene.
        let (end, input) = self.stage(m.chunk_id - 1, st, scene_tail)?;
        let tail = unsafe {
            core::slice::from_raw_parts_mut(
                (&raw mut BUFFERS.words).cast::<u8>().add(scene_tail),
                end - scene_tail,
            )
        };
        let mut decoder = Decoder::new_bytes(m.stored_len, m.stored_fnv, m.raw_len, m.bank_fnv)
                .word_stored()
            .at(input)
            .hashed(preverified(m.chunk_id - 1));
        loop {
            checkpoint();
            crate::gate_probe::set(crate::gate_probe::decoder(decoder.phase_id()));
            match decoder.step(tail, DECODE_STEP) {
                Ok(Some(len)) => {
                    if len != m.raw_len {
                        return Err(LoadError::WorldMeta);
                    }
                    break;
                }
                Ok(None) => {}
                Err(error) => {
                    return Err(match error {
                        DecodeError::Checksum => LoadError::Checksum,
                        DecodeError::Decompress => LoadError::Decompress,
                        DecodeError::RoomFormat => LoadError::WorldMeta,
                    })
                }
            }
        }
        crate::gate_probe::set(crate::gate_probe::META_CHECK);
        let bank = checked_world_metadata(&tail[..m.raw_len], scene)?;
        let expected_regions = REGION_OWNER.iter().filter(|&&owner| owner as usize == scene).count();
        if bank.region_count() != expected_regions {
            return Err(LoadError::WorldMeta);
        }
        let mut previous_global = 0;
        let mut mapped = 0;
        for region in bank.regions() {
            checkpoint();
            let global = region.global_id() as usize;
            if global <= previous_global
                || global > REGION_SCENE_LOCAL.len()
                || scene_index(global - 1) != scene
            {
                return Err(LoadError::WorldMeta);
            }
            // The bank is the only source of region bounds and camera; the
            // slot's owner was checked above through REGION_SCENE_LOCAL
            // (manifest scene indices, unlike world::scene_of's scene ids).
            // Neighbours are global chunk ids (1-based) of catalogue slots.
            for encoded in region.neighbours() {
                let encoded = encoded.map_err(|_| LoadError::WorldMeta)? as usize;
                if encoded == 0 || encoded > REGION_SCENE_LOCAL.len() {
                    return Err(LoadError::WorldMeta);
                }
            }
            previous_global = global;
            mapped += 1;
        }
        if mapped != expected_regions {
            return Err(LoadError::WorldMeta);
        }
        self.metadata_scene = scene;
        self.metadata_len = m.raw_len;
        let bytes = unsafe {
            core::slice::from_raw_parts(
                (&raw const BUFFERS.words).cast::<u8>().add(scene_tail),
                m.raw_len,
            )
        };
        // Admission already ran the complete checked parse and the legacy
        // differential; re-validating every section on each spatial lookup
        // cost several VBlanks per tick and overflowed the input queue.
        self.metadata_view = Some(unsafe { WorldMeta::validated_view(bytes) });
        Ok(())
    }
    /// Every path that stops the bank bytes being the admitted ones.
    fn revoke_metadata(&mut self) {
        self.metadata_scene = EMPTY;
        self.metadata_len = 0;
        self.metadata_view = None;
    }
    /// Exclusive atlas admission. No Scene/Room view may exist while this
    /// buffer is scratch; completed chunks remain in VRAM across retries.
    #[inline(never)]
    #[cfg_attr(not(test), optimize(size))]
    fn prepare_atlases(&mut self, scene: usize, st: Stage) -> Result<(), LoadError> {
        self.init()?;
        if self.atlases_ready() && (!SCENE_GATE_LOAD || self.atlas_scene == scene) {
            return Ok(());
        }
        if self.loaded_scenes != 0 {
            return Err(LoadError::RoomMismatch);
        }
        let (start, end) = if SCENE_GATE_LOAD {
            (
                SCENE_ATLAS_RANGES[scene].0 as usize,
                SCENE_ATLAS_RANGES[scene].1 as usize,
            )
        } else {
            (0, ATLAS_COUNT)
        };
        if self.atlas_scene != scene {
            self.loaded_atlases = start;
            self.atlas_scene = scene;
        }
        while self.loaded_atlases < end {
            let a = atlas(self.loaded_atlases);
            let (end, input) = self.stage(ATLAS_INDEX + self.loaded_atlases, st, 0)?;
            let arena = unsafe {
                core::slice::from_raw_parts_mut((&raw mut BUFFERS.words).cast::<u8>(), end)
            };
            let mut decoder = Decoder::new_bytes(a.stored_len, a.stored_fnv, a.raw_len, a.raw_fnv)
                .word_stored()
                .at(input)
                .hashed(preverified(ATLAS_INDEX + self.loaded_atlases));
            loop {
                checkpoint();
                unsafe {
                    HK_ROOM_DECODE_PHASE = decoder.phase_id();
                }
                crate::gate_probe::set(crate::gate_probe::decoder(decoder.phase_id()));
                match decoder.step(arena, DECODE_STEP) {
                    Ok(Some(len)) => {
                        if len != a.raw_len {
                            return Err(LoadError::RoomMismatch);
                        }
                        break;
                    }
                    Ok(None) => {}
                    Err(error) => {
                        return Err(match error {
                            DecodeError::Checksum => LoadError::Checksum,
                            DecodeError::Decompress => LoadError::Decompress,
                            DecodeError::RoomFormat => LoadError::RoomFormat,
                        })
                    }
                }
            }
            crate::gate_probe::set(crate::gate_probe::UPLOAD);
            // Page 18 is the quick map's until a nineteen-page scene takes it, page 17 its second until an
            // eighteen-page one does.
            if a.kind == 0 && a.first + a.count >= hk_cache::residency::STATIC_PAGES {
                crate::game_map::lose();
            }
            if a.kind == 0 && a.first + a.count >= hk_cache::residency::STATIC_PAGES - 1 {
                crate::game_map::lose_second();
            }
            crate::vram_cache::upload_atlas(&a, &arena[..a.raw_len]);
            self.loaded_atlases += 1;
        }
        Ok(())
    }
    pub fn atlases_ready(&self) -> bool {
        if SCENE_GATE_LOAD {
            self.atlas_scene < SCENE_COUNT
                && self.loaded_atlases == SCENE_ATLAS_RANGES[self.atlas_scene].1 as usize
        } else {
            self.loaded_atlases == ATLAS_COUNT
        }
    }
    /// audio_probe.rs: read every chunk of scene group `scene` (modulo the
    /// catalogue) through the arena, checking nothing and admitting nothing.
    #[cfg(feature = "audio-probe")]
    pub fn probe_read_group(&mut self, scene: usize) -> Result<u32, LoadError> {
        self.init()?;
        let group = 1 + scene % SCENE_COUNT;
        let mut sectors = 0;
        for j in 0..group_len(group) {
            let e = self.entry(member(group, j))?;
            self.read(e, 0)?;
            sectors += e.sector_count;
        }
        Ok(sectors)
    }
    /// audio_probe.rs: one scene chunk at the far end of the scene groups.
    #[cfg(feature = "audio-probe")]
    pub fn probe_far_read(&mut self) -> Result<(), LoadError> {
        self.init()?;
        let e = self.entry(member(SCENE_COUNT, staged_len(SCENE_COUNT) - 2))?;
        self.read(e, 0)
    }
    /// Before a gate's load is tried again: stop what it still reads and forget the scene it half brought in.
    /// What read ahead goes too, so that every byte comes from the disc again. The admission itself revokes the
    /// rest, and the atlases, sounds and coverage it checked already are kept.
    #[inline(never)]
    #[cfg_attr(not(test), optimize(size))]
    pub fn begin_again(&mut self) {
        crate::modules::cancel_lease();
        prefetch_discard();
        pool_cancel();
        cd_stream::cancel();
        while matches!(cd_stream::status(), cd_stream::Status::Busy) {
            crate::input::checkpoint();
        }
        self.loaded_scenes = 0;
        self.resident_scene = EMPTY;
        self.selected = EMPTY;
    }

    /// Retry UI overwrites atlas VRAM with title art. Revoke all startup
    /// admissions before it runs, so the retry uploads every affected page.
    /// Exclusive &mut self ensures no Room/Scene view survives this reset.
    pub fn reset_bootstrap(&mut self) {
        crate::modules::cancel_lease();
        prefetch_discard();
        cd_stream::cancel();
        while matches!(cd_stream::status(), cd_stream::Status::Busy) {
            core::hint::spin_loop();
        }
        if unsafe { DRIVE.music } {
            unsafe {
                DRIVE.music = false;
            }
            crate::music::read_done(false, true);
        }
        if unsafe { DRIVE.clip } {
            unsafe {
                DRIVE.clip = false;
            }
            crate::ambience::abort_prefetch();
            crate::ambience::prefetch_done(false);
        }
        if unsafe { DRIVE.fight } {
            unsafe {
                DRIVE.fight = false;
            }
            crate::scene_sfx::fight_done(false);
        }
        if unsafe { DRIVE.pool } {
            unsafe {
                DRIVE.pool = false;
            }
            crate::modules::pool_landed(false);
        }
        tail_disarm();
        self.loaded_scenes = 0;
        self.loaded_atlases = 0;
        self.selected = EMPTY;
        self.resident_scene = EMPTY;
        self.atlas_scene = EMPTY;
        self.coverage_scene = EMPTY;
        self.coverage_len = 0;
        self.revoke_metadata();
        self.effect_scene = EMPTY;
        self.preloaded = PRELOAD_NONE;
        unsafe {
            HK_COVERAGE_SCENE = 0;
            HK_COVERAGE_BYTES = 0;
        }
    }

    // Keep the large startup decoder outside main's bounded MIPS branch span.
    #[inline(never)]
    #[cfg_attr(not(test), optimize(size))]
    fn admit_scenes(&mut self, wanted: usize) -> Result<(), LoadError> {
        // Before any read or slide moves the prefetched bytes: finish a
        // background code install for this room, or drop one for another.
        crate::gate_probe::set(crate::gate_probe::RELOCATE);
        if !self.early && (self.loaded_scenes == 0 || self.resident_scene != wanted) {
            crate::modules::gate_begin(wanted);
        }
        crate::gate_probe::set(crate::gate_probe::HASH_RAW);
        self.prepare_runner_audio(wanted)?;
        // A map bank read ahead goes up now, before the gate stages anything over it; otherwise this
        // leaves it to the read below (the same call after the ambience).
        let ahead = prefetch_state().bank;
        if self.loaded_scenes == 0 && ahead.ok && ahead.map && ahead.scene == wanted {
            self.prepare_map(wanted)?;
        }
        crate::gate_probe::set(crate::gate_probe::VALIDATE);
        unsafe {
            GATE_VERIFIED = psx_math::Mask64::EMPTY;
            GATE_SCENE = EMPTY;
        }
        if SCENE_GATE_LOAD && self.resident_scene != wanted {
            // &mut self excludes every outgoing Room/Scene view. Readiness is
            // revoked before any CD/decode/upload may overwrite those bytes.
            self.loaded_scenes = 0;
            self.resident_scene = EMPTY;
            self.selected = EMPTY;
        }
        if self.loaded_scenes == 0 {
            // Every decode below relocates its compressed payload to the end of
            // the arena it is given, so the metadata bank staged in the arena
            // tail cannot survive them: revoke it now and admit it last.
            self.revoke_metadata();
            // The arena is about to be overwritten, the previous room's stream tail with it.
            tail_disarm();
        }
        if self.loaded_scenes == 0 {
            // A clip stages at the arena front, under a prefetched tail.
            if crate::ambience::missing(SCENE_MANIFEST[wanted].scene_id) != 0 {
                prefetch_guard(AMBIENCE_STAGE_BYTES);
            }
            self.prepare_scene_ambience(wanted)?;
            self.prepare_map(wanted)?;
        }
        // What `preload` put in place before the opening movies took the arena is used once, by this
        // admission; the rest of the group is read chunk by chunk, as a group too large for the arena is.
        // (A disc without the movies runs the same code: nothing ever sets either.)
        let (early, preloaded) = (
            self.early,
            core::mem::replace(&mut self.preloaded, PRELOAD_NONE) == wanted as u16,
        );
        let st = if early || preloaded {
            Stage::Read
        } else if self.loaded_scenes == 0 {
            self.stage_group(wanted)?
        } else {
            Stage::Read
        };
        // The code chunk heads the group, so it is consumed first, in disc order. The early pass leaves it:
        // the code installs into the pool, where the opening program is.
        if self.loaded_scenes == 0 && !early {
            self.prepare_code(wanted, st)?;
        }
        if self.loaded_scenes == 0 && !preloaded {
            self.prepare_scene_sfx(wanted, st)?;
        }
        self.prepare_coverage(wanted, st)?;
        self.prepare_effect_art(wanted, st)?;
        self.prepare_atlases(wanted, st)?;
        if early {
            self.preloaded = wanted as u16;
            return Ok(());
        }
        self.prepare_specs(wanted, st)?;
        while self.loaded_scenes < if SCENE_GATE_LOAD { 1 } else { SCENE_COUNT } {
            let index = if SCENE_GATE_LOAD {
                wanted
            } else {
                self.loaded_scenes
            };
            let d = SCENE_MANIFEST[index];
            unsafe {
                HK_SCENE_READ_ID = index as u32 + 1;
            }
            let (end, input) = self.stage(index, st, d.ram_offset)?;
            // The group's last sectors (metadata) follow the scene chunk: once
            // they are in, the room's art reads while the scene decodes.
            if SCENE_GATE_LOAD
                && matches!(st, Stage::Tail { .. })
                && crate::modules::art_missing(wanted)
            {
                while matches!(cd_stream::status(), cd_stream::Status::Busy) {
                    checkpoint();
                }
                unsafe {
                    GROUP_LANDED = cd_stream::received();
                }
                crate::modules::art_begin(wanted);
            }
            unsafe {
                HK_SCENE_READ_ID = 0;
                HK_SCENE_DECODE_ID = index as u32 + 1;
            }
            let arena = unsafe {
                core::slice::from_raw_parts_mut(
                    (&raw mut BUFFERS.words).cast::<u8>().add(d.ram_offset),
                    end - d.ram_offset,
                )
            };
            // A scene read in two parts decodes only its head here; the gap for its stream opens below.
            let split = split_index(index).map(|k| SCENE_SPLITS[k]);
            let mut decoder = match split {
                Some(sp) => Decoder::new_bytes(d.stored_len, d.stored_fnv, sp.head_len, sp.head_fnv),
                None => Decoder::new_scene(d.stored_len, d.stored_fnv, d.raw_len, d.raw_fnv),
            }
            .word_stored()
            .at(input)
            .hashed(preverified(index));
            loop {
                checkpoint();
                unsafe {
                    HK_ROOM_DECODE_PHASE = decoder.phase_id();
                }
                crate::gate_probe::set(crate::gate_probe::decoder(decoder.phase_id()));
                match decoder.step(arena, DECODE_STEP) {
                    Ok(Some(len)) => {
                        if len != head_len(index) {
                            return Err(LoadError::RoomMismatch);
                        }
                        break;
                    }
                    Ok(None) => {}
                    Err(error) => {
                        return Err(match error {
                            DecodeError::Checksum => LoadError::Checksum,
                            DecodeError::Decompress => LoadError::Decompress,
                            DecodeError::RoomFormat => LoadError::RoomFormat,
                        })
                    }
                }
            }
            if let Some(sp) = split {
                open_gap(&d, &sp);
            }
            crate::gate_probe::set(crate::gate_probe::SCENE_CHECK);
            let scene = unsafe { Scene::validated_view(&arena[..d.raw_len]) };
            if scene.id() != d.scene_id {
                return Err(LoadError::RoomMismatch);
            }
            if scene.draw_pool_count() != COVERAGE_MANIFEST[index].draw_pool_count as usize {
                return Err(LoadError::Coverage);
            }
            let (start, end) = SCENE_ATLAS_RANGES[index];
            let (start, end) = (start as usize, end as usize);
            let mut counts = [0; 2];
            for a in (start..end).map(atlas) {
                counts[a.kind as usize] += a.count;
            }
            if counts != [scene.page_count(), scene.palette_count()] {
                return Err(LoadError::RoomMismatch);
            }
            let mut mapped = 0;
            for (region, &s) in REGION_OWNER.iter().enumerate() {
                if s as usize == index {
                    mapped += 1;
                    if scene.chunk_id(local_index(region)) != Some(region + 1) {
                        return Err(LoadError::RoomMismatch);
                    }
                }
            }
            if mapped != scene.room_count() {
                return Err(LoadError::RoomMismatch);
            }
            self.resident_scene = index;
            self.loaded_scenes += 1;
            if split.is_some() {
                // The stream follows the gate: read into the gap by the drive once it is free (`pump`).
                tail_arm(index, self.tail_lba(index)?);
            }
            unsafe {
                HK_SCENE_LOADS = HK_SCENE_LOADS.saturating_add(1);
                HK_SCENE_DECODE_ID = 0;
            }
            // Joint mode preserves this immutable prefix during later reads.
            // Exclusive mode admits no second scene until the next gate.
        }
        // Last: the bank decodes inside the arena tail beyond the resident
        // scene, which no later decode touches until the next admission.
        self.prepare_metadata(wanted, st)?;
        if !crate::modules::open_lease(wanted) {
            return Err(LoadError::RoomMismatch);
        }
        unsafe {
            GATE_VERIFIED = psx_math::Mask64::EMPTY;
            GATE_SCENE = EMPTY;
        }

        // The room's art is part of the room: a gate does not end without it.
        if !crate::modules::admit_art(wanted) {
            // Never seen in the gates; the props it would draw stay hidden
            // (props.rs) and the art follows after the gate.
            unsafe {
                HK_MODULE_GATE_ART_MISSED = HK_MODULE_GATE_ART_MISSED.saturating_add(1);
            }
        }
        // The metadata and the art are in: the gap is free to be read. Not at a gate (the walk goes on first).
        if !unsafe { TAIL_DEFER } {
            tail_finish();
        }
        Ok(())
    }
    /// The part of the first scene's admission that does not need the scene arena for good, done while
    /// the opening poem plays (intro.rs): the bootstrap's sound banks, the scene's ambience, sound effects,
    /// coverage, effect art and atlases. The movies then take the arena, and the admission itself (`select`)
    /// finds this done and reads what is left: the scene, its metadata and its code. Every step checks what
    /// it reads as the admission does; a failure leaves the rest to it. In every build (a disc without the movies
    /// never calls it), so that the loader's call graph and code are the shipping build's (docs/HOT-TEXT.md).
    #[inline(never)]
    #[cfg_attr(not(test), optimize(size))]
    pub fn preload(&mut self, scene: usize) -> Result<(), LoadError> {
        self.prepare_ambience()?;
        if self.loaded_scenes != 0 {
            return Err(LoadError::RoomMismatch);
        }
        self.early = true;
        let result = self.admit_scenes(scene);
        self.early = false;
        result
    }
    /// Exclusive admission at title or a drained scene gate; spatial selection uses try_select().
    pub fn select(&mut self, region: usize) -> Result<(), LoadError> {
        if region >= REGION_SCENE_LOCAL.len() {
            return Err(LoadError::RoomMismatch);
        }
        mark(1, 0);
        bank_settle();
        if let Err(error) = self.admit_scenes(scene_index(region)) {
            mark(3, error as u32);
            return Err(error);
        }
        self.try_select(region).and_then(|ready| {
            if ready {
                Ok(())
            } else {
                Err(LoadError::RoomMismatch)
            }
        })
    }
    pub fn try_select(&mut self, region: usize) -> Result<bool, LoadError> {
        if region >= REGION_SCENE_LOCAL.len() {
            return Err(LoadError::RoomMismatch);
        }
        if !self.is_ready(region) {
            return Ok(false);
        }
        if self.selected != region {
            unsafe {
                HK_REGION_ACTIVATIONS = HK_REGION_ACTIVATIONS.saturating_add(1);
                if self.selected != EMPTY {
                    HK_ROOM_CACHE_HITS = HK_ROOM_CACHE_HITS.saturating_add(1);
                }
            }
            self.selected = region;
        }
        unsafe {
            HK_ROOM_BYTES = SCENE_MANIFEST[scene_index(region)].raw_len as u32;
        }
        mark(2, 0);
        Ok(true)
    }
    /// Spatial requests never initiate I/O. A nonresident scene requires select().
    pub fn request(&mut self, region: usize) -> Result<bool, LoadError> {
        if region >= REGION_SCENE_LOCAL.len() {
            Err(LoadError::RoomMismatch)
        } else {
            Ok(self.is_ready(region))
        }
    }
    /// Plan the read for the latest prefetch hint: the hinted group's prefix
    /// that fits the arena tail the resident scene leaves free.
    // Out of line and at size (dev 8 MiB fit, 12-06): it plans at most once per hint and returns early otherwise.
    #[inline(never)]
    #[cfg_attr(target_arch = "mips", optimize(size))]
    pub fn pump(&mut self) -> Result<(), LoadError> {
        let p = prefetch_state();
        let scene = p.hint;
        if scene == EMPTY
            || !self.ready
            || self.loaded_scenes != 1
            || scene >= SCENE_COUNT
            || scene == self.resident_scene
            || !self.metadata_admitted()
        {
            return Ok(());
        }
        spill_upload();
        // A code-only prefetch whose code has since installed: plan the rest.
        // (Planning again whenever code took slack from data restarted reads
        // the gate then waited for: Crossroads_09 +43 vblanks on the tour.)
        let replan =
            p.scene == scene && p.state == Fetch::Ready && p.code_only && self.code_skip(scene) > 0;
        if p.scene == scene && p.state != Fetch::Idle && !replan {
            p.want = None;
            return Ok(());
        }
        // A read for a scene no longer expected is stopped; it lands as Idle.
        if p.state == Fetch::Reading {
            crate::gate_probe::event(10, p.scene as u32, scene as u32);
            cd_stream::cancel();
        }
        if p.want.is_some_and(|w| w.0 == scene) {
            return Ok(());
        }
        // The room's code goes straight into the pool (modules.rs) ahead of
        // any prefetch, even for a group the gate reads chunk by chunk.
        crate::modules::plan_code(scene);
        // What the gate will stage at the tail: the whole group, or the first
        // of its two windows. A group it reads chunk by chunk gets nothing,
        // because a prefetch of it would only be wasted drive time.
        let total = self.staged_prefix(scene);
        if total == 0 {
            return Ok(());
        }
        let resident = ((SCENE_MANIFEST[self.resident_scene].raw_len + 3) & !3) + self.metadata_len + crate::modules::lease_bytes();
        // A room whose code is resident needs none of its code chunk. One
        // whose code is not gets its code chunk read on its own first, so the
        // modules install while the Knight walks and the group's prefix then
        // follows without it (modules.rs).
        let skip = self.code_skip(scene);
        let slack = ARENA_TOTAL.saturating_sub(resident) / SECTOR_BYTES;
        let code = crate::modules::code_chunk(scene)
            .map_or(0, |k| crate::modules::chunk_len(k).div_ceil(SECTOR_BYTES));
        // Reading the code chunk on its own first (CODE_FIRST) lets the
        // modules install sooner, but with many rooms carrying code it cost
        // the group prefix whenever the gate came quickly (well-drop: +16
        // vblanks), so the whole group is read with its code at its head.
        let code_only =
            CODE_FIRST && skip == 0 && code > 0 && code <= slack && !crate::modules::gave_up(scene);
        // A room of the other runner audio family: its bank rides below the prefix.
        let bank = bank_needed(scene);
        let slack = if bank > 0 && slack > bank { slack - bank } else if bank > 0 { 0 } else { slack };
        // Spare VRAM pages hold the first sectors of a prefix the slack cannot. Only a prefix planned on
        // this path holds any: the bank and code-only paths never asked the plan (crate::spill_split).
        let (skip, held) = crate::spill_split::prefix_start(
            skip,
            if !code_only && bank == 0 {
                match self.spill_plan(scene, skip, total, slack) {
                    None => return Ok(()),
                    planned => planned,
                }
            } else {
                None
            },
        );
        let sectors = if code_only {
            code
        } else {
            (total - skip).min(slack)
        };
        if sectors == 0 {
            return Ok(());
        }
        // A spill plan still short of its sectors reads its next bursts through the slack this
        // prefix lands in (12-06: a Ready prefix lost its last sectors to one, and the gate that
        // took it failed the decoder's checksum). This prefix was planned without it: drop it
        // (with no plan, or one lent pool bytes, the reset is harmless and costs fewer bytes than asking).
        if !spill_state().ready {
            spill_reset();
        }
        plan_bank(scene, sectors, bank);
        let destination = unsafe {
            (&raw mut BUFFERS.words)
                .cast::<u8>()
                .add(ARENA_TOTAL - sectors * SECTOR_BYTES)
                .cast::<u32>()
        };
        // The group's prefix: the chunks the gate decodes first, so the rest
        // can still be arriving while they decode.
        crate::gate_probe::event(2, scene as u32, sectors as u32 | (skip as u32) << 10);
        p.spill_first = skip - held;
        p.spill_want = held;
        p.want = Some((
            scene,
            total,
            sectors,
            self.group_lba(scene) + skip as u32,
            destination,
            skip,
            code_only,
        ));
        Ok(())
    }
    /// Plan holding the first sectors of `scene`'s prefix after `skip` in spare VRAM pages when the
    /// arena slack alone leaves too much of it to the gate. None while that is under way; else the
    /// sectors held (0: none).
    #[inline(never)]
    #[cfg_attr(target_arch = "mips", optimize(size))]
    fn spill_plan(&self, scene: usize, skip: usize, total: usize, slack: usize) -> Option<usize> {
        let s = spill_state();
        if s.scene == scene && s.first == skip {
            return if s.ready { Some(s.want) } else { None };
        }
        // A roomy arena spills too when the group stages in two windows and the first outgrows the slack
        // (Fungus1_21 into Hornet's Fungus1_04: what the slack cannot hold was read in the black).
        if !SPILL_ON
            || s.failed == scene
            || (slack > SPILL_SLACK_MAX && self.tail_fits(scene))
            || total < skip + slack + 4
        {
            return Some(0);
        }
        let page0 = SCENE_MANIFEST[self.resident_scene].page_base + scene_pages(self.resident_scene);
        let spare = SPILL_PAGE_LIMIT.saturating_sub(page0);
        let want = (total - skip - slack).min(spare * 16);
        if want < 4 {
            return Some(0);
        }
        // Bursts go through the slack when it holds a few sectors, else through bytes the
        // module pool lends.
        let (bounce, pool, bsz) = if slack >= 4 {
            let bsz = slack.min(SPILL_BURST_MAX);
            let at = ARENA_TOTAL - bsz * SECTOR_BYTES;
            (unsafe { (&raw mut BUFFERS.words).cast::<u8>().add(at).cast::<u32>() }, false, bsz)
        } else if crate::modules::pool_has_room(8 * SECTOR_BYTES as u32) {
            // Lent per burst (`start_spill`), so the pool is never held against its own
            // fetches between them.
            (core::ptr::null_mut(), true, 8)
        } else {
            return Some(0);
        };
        let (flight, flight_plan, burst, plan) = (s.flight, s.flight_plan, s.burst, s.plan.wrapping_add(1));
        let failed = s.failed;
        let claimed = s.claimed && flight;
        if s.claimed && !flight {
            crate::modules::release_claim();
        }
        *s = Spill {
            scene,
            first: skip,
            want,
            done: 0,
            lba: self.group_lba(scene) + skip as u32,
            page0,
            bounce,
            pool,
            claimed,
            bounce_sectors: bsz,
            burst: if flight { burst } else { 0 },
            flight,
            landed: false,
            ready: false,
            plan,
            flight_plan,
            failed,
            sums: [0; 20],
        };
        if flight {
            cd_stream::cancel();
        }
        // The bursts pass through the slack, where another room's prefix may be waiting.
        let p = prefetch_state();
        if p.state == Fetch::Ready && p.scene != scene {
            p.state = Fetch::Idle;
            p.scene = EMPTY;
            p.generation += 1;
            unsafe {
                HK_PREFETCH_WASTED += 1;
            }
        }
        None
    }
    /// Read the sectors `spill_take` found held in VRAM back into the arena at `base` (the group's
    /// start). False if a page no longer sums to what went in.
    #[inline(never)]
    #[cfg_attr(target_arch = "mips", optimize(size))]
    fn restore_spill(&mut self, base: usize, first: usize, want: usize) -> bool {
        let s = spill_state();
        let (mut done, mut sum) = (0, 0u32);
        while done < want {
            // A few sectors at a time (about 1 ms of word reads and sums), the pad polled
            // between them and while the exit fade's last frame is still on the GPU.
            while !crate::vram_cache::gpu_idle() {
                crate::input::checkpoint();
            }
            let n = (16 - done % 16).min(want - done).min(4);
            let dst = unsafe {
                (&raw mut BUFFERS.words)
                    .cast::<u8>()
                    .add(base + (first + done) * SECTOR_BYTES)
                    .cast::<u32>()
            };
            // Safety: the group's window at the arena's tail holds every sector of the prefix.
            if !unsafe { crate::vram_cache::spill_read(s.page0 + done / 16, done % 16, n, dst) } {
                return false;
            }
            sum = spill_sum(sum, dst, n * SECTOR_BYTES / 4);
            done += n;
            // The sums are per page, over the page's sectors in order.
            if done % 16 == 0 || done == want {
                if sum != s.sums[(done - 1) / 16] {
                    return false;
                }
                sum = 0;
            }
            crate::input::checkpoint();
        }
        true
    }
    /// Whether the resident scene leaves so little of the arena that a prefix staged under it
    /// is small (the rooms `spill_plan` serves).
    pub fn tight(&self) -> bool {
        if self.loaded_scenes != 1 || self.resident_scene >= SCENE_COUNT {
            return false;
        }
        let resident = ((SCENE_MANIFEST[self.resident_scene].raw_len + 3) & !3) + self.metadata_len + crate::modules::lease_bytes();
        ARENA_TOTAL.saturating_sub(resident) / SECTOR_BYTES <= SPILL_SLACK_MAX
    }
    pub fn prefetch_regions(&mut self, _regions: &[usize]) {}
    pub fn prefetch(&mut self, _region: usize) -> bool {
        false
    }
    pub fn protect_upload(&mut self, region: Option<usize>) -> bool {
        region.is_none_or(|r| self.is_ready(r))
    }
    pub fn pending(&self) -> Option<usize> {
        None
    }
    pub fn is_ready(&self, region: usize) -> bool {
        REGION_OWNER.get(region).is_some_and(|&scene| {
            let scene = scene as usize;
            if runner_family(scene).is_some_and(|m| !crate::runner_audio::family_ready(m)) {return false;}
            if SCENE_GATE_LOAD {
                self.loaded_scenes == 1
                    && scene == self.resident_scene
                    && self.atlas_scene == scene
                    && self.atlases_ready()
                    && self.coverage_scene == scene
                    && self.coverage_len == COVERAGE_MANIFEST[scene].raw_len
                    && self.metadata_scene == scene
                    && self.metadata_len == WORLD_META_MANIFEST[scene].raw_len
                    && self.effect_scene == scene
            } else {
                false
            }
        })
    }
    pub fn room_for(&self, region: usize) -> Option<Room<'_>> {
        if !self.is_ready(region) {
            return None;
        }
        self.scene(scene_index(region)).room(local_index(region))
    }
    fn scene(&self, index: usize) -> Scene<'_> {
        assert!(if SCENE_GATE_LOAD {
            self.loaded_scenes == 1 && index == self.resident_scene
        } else {
            index < self.loaded_scenes
        });
        let d = &SCENE_MANIFEST[index];
        let bytes = unsafe {
            core::slice::from_raw_parts(
                (&raw const BUFFERS.words).cast::<u8>().add(d.ram_offset),
                d.raw_len,
            )
        };
        unsafe { Scene::validated_view(bytes) }
    }
    pub fn coverage(&self) -> CoverageView<'_> {
        assert!(
            self.is_ready(self.selected),
            "No admitted coverage selected"
        );
        let bytes = unsafe {
            core::slice::from_raw_parts(
                (&raw const COVERAGE_BUFFER.words).cast::<u8>(),
                self.coverage_len,
            )
        };
        // Only exact checked bytes are copied here; &self ties the view to the
        // scene owner and prevents select/reset from reclaiming it while used.
        unsafe { CoverageView::validated_view(bytes) }
    }
    /// Return the checked world bank that belongs to the selected scene. The
    /// metadata buffer is immutable until the next exclusive admission, just
    /// like the scene and coverage views returned above.
    pub fn world_metadata(&self) -> WorldMeta<'_> {
        self.metadata_view
            .expect("No admitted world metadata selected")
    }
    /// True while a world bank is admitted and its bytes are immutable.
    pub fn metadata_admitted(&self) -> bool {
        self.metadata_view.is_some()
    }
    /// Bank index of a canonical region slot inside the admitted scene bank,
    /// or None while that scene's metadata is not the admitted one. Resolved
    /// once per region entry so per-tick trigger reads need no id scan.
    pub fn world_region_index(&self, region_id: usize) -> Option<usize> {
        let owner = *REGION_OWNER.get(region_id)? as usize;
        if self.metadata_scene != owner
            || self.metadata_len != WORLD_META_MANIFEST.get(owner)?.raw_len
        {
            return None;
        }
        let bank = self.world_metadata();
        (0..bank.region_count()).find(|&index| {
            bank.region(index)
                .is_some_and(|r| r.global_id() as usize == region_id + 1)
        })
    }
    /// Resolve a spatial point through the admitted scene bank. `scene` is
    /// the catalogue scene id (as in `world::Region::scene`), not a manifest
    /// index. The returned index is the canonical global region slot used by
    /// the existing room and gameplay tables.
    pub fn locate(&self, scene: usize, x: i32, y: i32) -> Option<usize> {
        self.locate_box(scene, x, y).0
    }
    /// The view to draw with the camera at (x, y): one whose cooked camera
    /// range holds it. A view carries every sprite overlapping its own camera
    /// range widened by half a screen (host/cook.py), so drawing any other one
    /// leaves a strip of missing scenery at the screen edge, which is what a
    /// scene-wide camera lock or the follow damping did to the Knight's view.
    /// `keep` (the view drawn now) wins while it still holds the camera, then
    /// `knight` (the Knight's own view), then the first in bank order; when
    /// none holds it, the one it overshoots least. Views of `scene` only.
    #[inline(never)]
    pub fn camera_view(&self, scene: usize, x: i32, y: i32, keep: usize, knight: usize) -> usize {
        if !self.metadata_admitted() {
            return knight;
        }
        let bank = self.world_metadata();
        if bank.scene_id() as usize != scene {
            return knight;
        }
        let over = |c: [i32; 4]| (c[0] - x).max(x - c[2]).max(c[1] - y).max(y - c[3]).max(0);
        let ours = |id: usize| {
            id < REGION_SCENE_LOCAL.len()
                && crate::world::scene_of(id) == scene
                && self.is_ready(id)
        };
        let mut best = (i32::MAX, knight);
        for id in [keep, knight] {
            if !ours(id) {
                continue;
            }
            if let Some(r) = bank.region_by_global_id(id as u32 + 1) {
                let o = over(r.camera());
                if o == 0 {
                    return id;
                }
                if o < best.0 {
                    best = (o, id);
                }
            }
        }
        for region in bank.regions() {
            let Some(id) = (region.global_id() as usize).checked_sub(1) else {
                continue;
            };
            if !ours(id) {
                continue;
            }
            let o = over(region.camera());
            if o == 0 {
                return id;
            }
            if o < best.0 {
                best = (o, id);
            }
        }
        best.1
    }
    /// `locate`, answered from `located` while the point stays inside the box
    /// the last full scan returned for the same admitted bank and scene.
    #[inline(never)]
    pub fn locate_cached(
        &self,
        scene: usize,
        x: i32,
        y: i32,
        located: &mut Located,
    ) -> Option<usize> {
        let b = located.rect;
        if located.bank as usize == self.metadata_scene
            && located.scene as usize == scene
            && self.metadata_admitted()
            && x >= b[0]
            && x <= b[2]
            && y >= b[1]
            && y <= b[3]
        {
            return (located.slot != u16::MAX).then_some(located.slot as usize);
        }
        let (slot, rect) = self.locate_box(scene, x, y);
        *located = if self.metadata_admitted() {
            Located {
                bank: self.metadata_scene as u16,
                scene: scene as u16,
                slot: slot.map_or(u16::MAX, |s| s as u16),
                rect,
            }
        } else {
            Located::NONE
        };
        slot
    }
    /// The first region of the bank containing the point, in bank order, and
    /// a box around the point where every point has that same answer: inside
    /// the found region and outside every region before it (or every region,
    /// for no answer). A region the scene filter rejects never answers, so it
    /// does not shrink the box.
    #[inline(never)]
    fn locate_box(&self, scene: usize, x: i32, y: i32) -> (Option<usize>, [i32; 4]) {
        let point = [x, y, x, y];
        if !self.metadata_admitted() {
            return (None, point);
        }
        let bank = self.world_metadata();
        let mut rect = [i32::MIN, i32::MIN, i32::MAX, i32::MAX];
        if bank.scene_id() as usize != scene {
            return (None, rect);
        }
        let mut index = 0;
        while index < bank.region_count() {
            let Some(region) = bank.region(index) else {
                return (None, point);
            };
            let bounds = region.bounds();
            if x >= bounds[0] && x <= bounds[2] && y >= bounds[1] && y <= bounds[3] {
                let global = region.global_id() as usize;
                if global >= 1
                    && global <= REGION_SCENE_LOCAL.len()
                    && crate::world::scene_of(global - 1) == scene
                {
                    return (
                        Some(global - 1),
                        [
                            rect[0].max(bounds[0]),
                            rect[1].max(bounds[1]),
                            rect[2].min(bounds[2]),
                            rect[3].min(bounds[3]),
                        ],
                    );
                }
            } else {
                exclude(&mut rect, bounds, x, y);
            }
            index += 1;
        }
        (None, rect)
    }
    pub fn room(&self) -> Room<'_> {
        self.room_for(self.selected)
            .expect("No admitted scene selected")
    }
}

/// One actor's last `Cache::locate` answer and the box it holds in. Keyed by
/// the admitted bank's manifest index, whose bytes are the same every time
/// that scene is admitted, and by the scene asked about.
#[derive(Clone, Copy)]
pub struct Located {
    bank: u16,
    scene: u16,
    slot: u16,
    rect: [i32; 4],
}
impl Located {
    pub const NONE: Self = Self {
        bank: u16::MAX,
        scene: u16::MAX,
        slot: u16::MAX,
        rect: [0; 4],
    };
}
const _: () =
    assert!(REGION_SCENE_LOCAL.len() < u16::MAX as usize && SCENE_COUNT < u16::MAX as usize);
/// Shrink `rect` (which holds the point) until it misses the closed box `b`
/// (which does not), keeping the largest of the cuts that separate them.
fn exclude(rect: &mut [i32; 4], b: [i32; 4], x: i32, y: i32) {
    if b[0] > rect[2] || b[2] < rect[0] || b[1] > rect[3] || b[3] < rect[1] {
        return;
    }
    let area = |r: [i32; 4]| {
        ((r[2] as u32).wrapping_sub(r[0] as u32) >> 17)
            * ((r[3] as u32).wrapping_sub(r[1] as u32) >> 17)
    };
    let mut best: Option<[i32; 4]> = None;
    let mut keep = |r: [i32; 4]| {
        if best.is_none_or(|k| area(r) > area(k)) {
            best = Some(r);
        }
    };
    if x < b[0] {
        keep([rect[0], rect[1], rect[2].min(b[0] - 1), rect[3]]);
    }
    if x > b[2] {
        keep([rect[0].max(b[2] + 1), rect[1], rect[2], rect[3]]);
    }
    if y < b[1] {
        keep([rect[0], rect[1], rect[2], rect[3].min(b[1] - 1)]);
    }
    if y > b[3] {
        keep([rect[0], rect[1].max(b[3] + 1), rect[2], rect[3]]);
    }
    if let Some(r) = best {
        *rect = r;
    }
}

/// The admitted world bank for gameplay modules that only hold a catalogue
/// region. The view is retired by `State::begin_world_admission` before the
/// next exclusive admission overwrites the arena tail.
pub fn admitted_world_metadata() -> Option<WorldMeta<'static>> {
    let cache = unsafe { &*(&raw const crate::ROOM_CACHE) };
    cache.metadata_admitted().then(|| cache.world_metadata())
}

/// Largest ambience clip, rounded to sectors: what `prepare_scene_ambience`
/// may stage at the arena front.
const AMBIENCE_STAGE_BYTES: usize = clip_stage_bytes();
const fn clip_stage_bytes() -> usize {
    let mut i = 0;
    let mut max = 0;
    while i < CLIP_COUNT {
        let n = crate::ambience::CLIPS[i].byte_len.div_ceil(SECTOR_BYTES) * SECTOR_BYTES;
        if n > max {
            max = n;
        }
        i += 1;
    }
    max
}
/// Background read of the scene group the Knight is expected to enter next.
/// It lands in the arena tail the resident scene leaves free (its slack), so
/// it costs no RAM of its own: the whole group when it fits, else the group's
/// prefix (coverage, effect art, the first atlases), and the gate reads the
/// rest. The drive runs it between music refills; a gate consumes it.
#[derive(Clone, Copy, PartialEq)]
enum Fetch {
    Idle,
    Reading,
    Ready,
}
struct Prefetch {
    /// Manifest scene the gameplay side asked for (EMPTY: none).
    hint: usize,
    /// What is (being) staged: scene, group sectors, prefix sectors held.
    scene: usize,
    total: usize,
    sectors: usize,
    state: Fetch,
    /// Where the staged prefix starts, and a count bumped whenever those
    /// bytes may change, so a background code install can tell.
    base: *const u8,
    generation: u32,
    /// Leading group sectors the prefetch did not read (the code chunk of a
    /// room whose code was resident when it was planned).
    skip: usize,
    /// The read holds only the code chunk (the group follows once it installs).
    code_only: bool,
    /// The next read `pump` should start: scene, total, prefix sectors, LBA, destination.
    want: Option<(usize, usize, usize, u32, *mut u32, usize, bool)>,
    /// The runner audio bank the room's family needs when the SPU holds the other
    /// one, read ahead of the group into the free arena below it so the gate
    /// uploads it from RAM instead of reading it (and discarding the prefetch).
    bank: Bank,
    /// A partial prefix leaves the head parked at the first sector it lacks
    /// (see `maybe_park`): where that is, a park in flight, and the transfer
    /// count after the park (the head is still there while it has not moved).
    park_lba: u32,
    park_flight: bool,
    parked: u32,
    /// The first group sector and count of the sectors this prefix keeps in spare VRAM
    /// pages (`Spill`); the arena part starts after them (`skip` includes them).
    spill_first: usize,
    spill_want: usize,
}
#[derive(Clone, Copy)]
struct Bank {
    /// Read to start: destination, sectors, LBA.
    want: Option<(*mut u32, usize, u32)>,
    /// Manifest scene it was staged for (EMPTY: none), arena offset, byte length, landed whole.
    scene: usize,
    /// The bank held: the quick map's (`MAP_BANK`) rather than a runner audio family's.
    map: bool,
    at: usize,
    sectors: usize,
    ok: bool,
    /// A bank read is the transfer in flight, and the plan it belongs to.
    flight: bool,
    seq: u32,
    flight_seq: u32,
}
const NO_BANK: Bank = Bank {
    want: None,
    scene: EMPTY,
    map: false,
    at: 0,
    sectors: 0,
    ok: false,
    flight: false,
    seq: 0,
    flight_seq: 0,
};
static mut PREFETCH: Prefetch = Prefetch {
    hint: EMPTY,
    scene: EMPTY,
    total: 0,
    sectors: 0,
    state: Fetch::Idle,
    base: core::ptr::null(),
    generation: 0,
    skip: 0,
    code_only: false,
    want: None,
    bank: NO_BANK,
    park_lba: 0,
    park_flight: false,
    parked: u32::MAX,
    spill_first: 0,
    spill_want: 0,
};
/// Rooms whose arena slack is at most this many sectors use spare pages; a room with more keeps the
/// slack-first prefetch, which starts reading the arena part at once.
const SPILL_SLACK_MAX: usize = 24;
/// Spare static pages as prefetch room. A prefix the arena's slack cannot hold keeps its first
/// sectors in the static pages the resident scene does not use (16 sectors a page: a scene of 13
/// pages leaves five), read a few sectors at a time through the slack and uploaded between
/// frames. The gate reads them back into the arena (`restore_spill`) and finds them staged; the
/// arena part of the prefix starts after them. Each page's words are summed on the way out and
/// back, so a page something else wrote over is read again from the disc instead. Off with
/// HK_NO_SPILL.
const SPILL_ON: bool = option_env!("HK_NO_SPILL").is_none();
/// The static page the quick map owns is never used.
const SPILL_PAGE_LIMIT: usize = 18;
const SPILL_BURST_MAX: usize = 16;
struct Spill {
    /// Manifest scene the held sectors belong to (EMPTY: none).
    scene: usize,
    /// First group sector held, sectors wanted and sectors in VRAM so far.
    first: usize,
    want: usize,
    done: usize,
    lba: u32,
    /// First spare page, and where the bursts are read to: the slack's tail, or bytes the
    /// module pool lends (`pool`, which `release_claim` gives back).
    page0: usize,
    bounce: *mut u32,
    pool: bool,
    /// The pool's bytes are lent now (from a burst's start to its upload or end).
    claimed: bool,
    bounce_sectors: usize,
    /// Sectors of the burst in flight or landed and waiting for the GPU.
    burst: usize,
    flight: bool,
    landed: bool,
    ready: bool,
    /// Bumped by every plan, so a burst of an older plan is dropped when it lands.
    plan: u32,
    flight_plan: u32,
    /// The scene a plan failed for, which is not tried again.
    failed: usize,
    sums: [u32; 20],
}
static mut SPILL: Spill = Spill {
    scene: EMPTY,
    first: 0,
    want: 0,
    done: 0,
    lba: 0,
    page0: 0,
    bounce: core::ptr::null_mut(),
    pool: false,
    claimed: false,
    bounce_sectors: 0,
    burst: 0,
    flight: false,
    landed: false,
    ready: false,
    plan: 0,
    flight_plan: 0,
    failed: EMPTY,
    sums: [0; 20],
};
/// What the gate takes: first group sector and count of the sectors it restores from VRAM.
static mut SPILL_TAKEN: (usize, usize) = (0, 0);
#[no_mangle]
pub static mut HK_SPILL_SECTORS: u32 = 0;
#[no_mangle]
pub static mut HK_SPILL_BURSTS: u32 = 0;
#[no_mangle]
pub static mut HK_SPILL_RESTORED: u32 = 0;
#[no_mangle]
pub static mut HK_SPILL_BAD: u32 = 0;
fn spill_state() -> &'static mut Spill {
    unsafe { &mut *(&raw mut SPILL) }
}
/// Forget the plan (a burst in flight lands as one of an older plan and is dropped).
#[inline(never)]
#[cfg_attr(target_arch = "mips", optimize(size))]
fn spill_reset() {
    let s = spill_state();
    if s.claimed && !s.flight {
        crate::modules::release_claim();
        s.claimed = false;
    }
    s.scene = EMPTY;
    s.landed = false;
    s.ready = false;
    s.burst = if s.flight { s.burst } else { 0 };
    s.done = 0;
    s.want = 0;
    s.plan = s.plan.wrapping_add(1);
}
#[inline(never)]
#[cfg_attr(target_arch = "mips", optimize(size))]
fn spill_sum(mut hash: u32, words: *const u32, count: usize) -> u32 {
    for i in 0..count {
        // SAFETY: the callers pass `count` words of an arena or pool buffer.
        hash = hash.rotate_left(5) ^ unsafe { words.add(i).read() };
    }
    hash
}
#[no_mangle]
pub static mut HK_PREFETCH_READS: u32 = 0;
/// Gates that took their runner audio bank from the prefetch's RAM copy.
#[no_mangle]
pub static mut HK_BANK_AHEAD_USED: u32 = 0;
/// Gates that read the runner audio bank themselves (and dropped the prefetch).
#[no_mangle]
pub static mut HK_BANK_GATE_READS: u32 = 0;
/// WORLD.PAK-relative LBA of the two runner audio banks (`AUDIO_BANKS` 2 and `MOSSMAN_BANK`) and of the
/// quick map's bank (`MAP_BANK`, slot 2).
static mut BANK_LBA: [u32; 3] = [0; 3];
/// Park the head at the first sector a partial prefix lacks, so the gate's read of
/// the rest pays no long seek (a music refill in between moves the head away; this
/// brings it back). Off with HK_NO_PARK.
const PARK_ON: bool = option_env!("HK_NO_PARK").is_none();
fn maybe_park() -> bool {
    let p = prefetch_state();
    if !PARK_ON
        || p.state != Fetch::Ready
        || p.scene == EMPTY
        || p.skip + p.sectors >= p.total
        || p.park_lba == 0
        || p.parked == cd_stream::starts()
    {
        return false;
    }
    crate::gate_probe::ctx(4);
    if cd_stream::park(p.park_lba).is_ok() {
        p.park_flight = true;
        unsafe {
            DRIVE.prefetch = true;
        }
        true
    } else {
        false
    }
}
/// Let a bank read or a park in flight land (the gate starts reads of its own).
#[inline(never)]
fn bank_settle() {
    while (prefetch_state().bank.flight || prefetch_state().park_flight || spill_state().flight)
        && unsafe { DRIVE.prefetch }
    {
        crate::input::checkpoint();
        land_prefetch();
    }
}
/// Whether the gate into `scene` swaps the runner audio family.
pub fn bank_pending(scene: usize) -> bool {
    runner_family(scene).is_some_and(|m| !crate::runner_audio::family_ready(m))
}
/// Sectors of the runner audio bank `scene`'s family needs, 0 when the SPU already holds it.
/// Otherwise the quick map's bank when the gate into `scene` would read it back (`Cache::prepare_map`:
/// a nineteen-page scene such as the False Knight's arena took page 18, and `scene` leaves it alone), so
/// those 16 sectors ride below the prefix instead of costing two seeks to the disc's start in the black.
fn bank_needed(scene: usize) -> usize {
    if option_env!("HK_NO_BANK_AHEAD").is_some() {
        return 0;
    }
    match runner_family(scene) {
        Some(m) if !crate::runner_audio::family_ready(m) => {
            AUDIO_BANKS[if m { MOSSMAN_BANK } else { 2 }].0.div_ceil(SECTOR_BYTES)
        }
        _ if map_needed(scene) => AUDIO_BANKS[MAP_BANK].0.div_ceil(SECTOR_BYTES),
        _ => 0,
    }
}
/// Whether the gate into `scene` reads the quick map back (the same test as `Cache::prepare_map`).
fn map_needed(scene: usize) -> bool {
    !crate::game_map::ready() && scene_pages(scene) < hk_cache::residency::STATIC_PAGES
}
/// The runner audio family `scene` plays (true: Mossman), None for a room that places no Runner and
/// no Zombie Shield.
fn runner_family(scene: usize) -> Option<bool> {
    // Looked up once per scene: the scan walks the scene's actor specs, which `is_ready` would otherwise
    // repeat every frame and flush the 1 KiB data cache with.
    static mut FAMILY: [u8; SCENE_COUNT] = [0; SCENE_COUNT];
    let family = unsafe { &mut *(&raw mut FAMILY) };
    if family[scene] == 0 {
        family[scene] = match crate::world::runner_family(SCENE_MANIFEST[scene].scene_id as usize) {
            None => 1,
            Some(false) => 2,
            Some(true) => 3,
        };
    }
    match family[scene] {
        1 => None,
        2 => Some(false),
        _ => Some(true),
    }
}
/// Plan the bank read for the group prefix of `sectors` just planned (the bank
/// goes right below it): `bank` sectors from `bank_needed`, 0 for none.
fn plan_bank(scene: usize, sectors: usize, bank: usize) {
    let p = prefetch_state();
    let b = &mut p.bank;
    b.want = None;
    b.ok = false;
    b.scene = EMPTY;
    b.map = false;
    b.seq = b.seq.wrapping_add(1);
    if bank == 0 || sectors == 0 {
        return;
    }
    let runner = runner_family(scene).filter(|&m| !crate::runner_audio::family_ready(m));
    b.map = runner.is_none();
    let slot = match runner {
        Some(m) => m as usize,
        None => 2,
    };
    let lba = unsafe { BANK_LBA[slot] };
    if lba == 0 {
        return;
    }
    b.at = ARENA_TOTAL - (sectors + bank) * SECTOR_BYTES;
    b.sectors = bank;
    b.scene = scene;
    let dest = unsafe { (&raw mut BUFFERS.words).cast::<u8>().add(b.at).cast::<u32>() };
    b.want = Some((dest, bank, lba));
}
#[no_mangle]
pub static mut HK_PREFETCH_SECTORS: u32 = 0;
/// Gate loads that found some of their group prefetched, and the sectors reused.
#[no_mangle]
pub static mut HK_PREFETCH_HITS: u32 = 0;
/// Gates that took over their room's prefetch while it was still reading.
#[no_mangle]
pub static mut HK_PREFETCH_ADOPTED: u32 = 0;
#[no_mangle]
pub static mut HK_PREFETCH_HIT_SECTORS: u32 = 0;
/// Gates that staged their scene's group in two windows (`Stage::Split`).
#[no_mangle]
pub static mut HK_SPLIT_GATES: u32 = 0;
/// Prefetches read and then dropped (the Knight went elsewhere).
#[no_mangle]
pub static mut HK_PREFETCH_WASTED: u32 = 0;
fn prefetch_state() -> &'static mut Prefetch {
    unsafe { &mut *(&raw mut PREFETCH) }
}
/// Gameplay's guess at the next scene (a manifest index). Cheap; the read is
/// planned in `Cache::pump` and started by the drive when it is free.
pub fn prefetch_hint(scene: usize) {
    if PREFETCH_ON {
        let p = prefetch_state();
        if p.hint != scene {
            crate::gate_probe::event(1, scene as u32, 0);
        }
        p.hint = scene;
    }
}
/// Study builds can turn the prefetch off (HK_NO_PREFETCH) to measure cold gates.
pub const PREFETCH_ON: bool = option_env!("HK_NO_PREFETCH").is_none();
/// Stored-hash checks of a prefetched group's chunks, done in the present
/// loop's idle time (main.rs `present_spin`) so the gate can skip them: each
/// chunk's bytes are hashed where they landed against the same checksum its
/// decoder would check, and a gate that uses that very prefetch starts those
/// decoders past their stored hash (room_decode.rs `hashed`).
/// `first`: where member `j` starts in the group, in sectors.
struct Verify {
    generation: u32,
    scene: usize,
    j: usize,
    first: usize,
    pos: usize,
    hash: u32,
    mask: psx_math::Mask64,
}
static mut VERIFY: Verify = Verify {
    generation: u32::MAX,
    scene: EMPTY,
    j: 0,
    first: 0,
    pos: 0,
    hash: 0x811c9dc5,
    mask: psx_math::Mask64::EMPTY,
};
impl Verify {
    fn next(&mut self, sectors: usize) {
        self.j += 1;
        self.first += sectors;
        self.pos = 0;
        self.hash = 0x811c9dc5;
    }
}
static mut GATE_VERIFIED: psx_math::Mask64 = psx_math::Mask64::EMPTY;
static mut GATE_SCENE: usize = EMPTY;
#[no_mangle]
pub static mut HK_PREVERIFIED_BYTES: u32 = 0;
#[no_mangle]
pub static mut HK_PREVERIFIED_CHUNKS: u32 = 0;
#[no_mangle]
pub static mut HK_GATE_PREVERIFIED: u32 = 0;
/// Chunk `index` of the scene being admitted was hashed ahead of the gate.
#[inline(never)]
fn preverified(index: usize) -> bool {
    let Some((g, j)) = group_of(index) else {
        return false;
    };
    let yes = g == 1 + unsafe { GATE_SCENE } && unsafe { GATE_VERIFIED }.test(j);
    if yes {
        unsafe {
            HK_GATE_PREVERIFIED = HK_GATE_PREVERIFIED.saturating_add(1);
        }
    }
    yes
}
/// Hash up to `budget` more bytes of the ready prefetch's chunks.
#[inline(never)]
pub fn preverify_step(mut budget: usize) {
    let p = prefetch_state();
    if p.state != Fetch::Ready || p.scene == EMPTY {
        return;
    }
    let v = unsafe { &mut *(&raw mut VERIFY) };
    if v.generation != p.generation || v.scene != p.scene {
        *v = Verify {
            generation: p.generation,
            scene: p.scene,
            j: 0,
            first: 0,
            pos: 0,
            hash: 0x811c9dc5,
            mask: psx_math::Mask64::EMPTY,
        };
    }
    let g = 1 + p.scene;
    let n = staged_len(g);
    while budget > 0 && v.j < n.min(64) {
        let Some((size, checksum, _)) = chunk_spec(member(g, v.j)) else {
            v.j = n;
            break;
        };
        // Hash member j only if the prefetch holds all of it.
        let sectors = size.div_ceil(SECTOR_BYTES);
        if self_checked(member(g, v.j)) {
            v.next(sectors);
            continue;
        }
        if v.first < p.skip || v.first + sectors > p.skip + p.sectors {
            v.next(sectors);
            continue;
        }
        let bytes = unsafe {
            core::slice::from_raw_parts(p.base.add((v.first - p.skip) * SECTOR_BYTES), size)
        };
        let index = member(g, v.j);
        let word = word_hashed(index);
        let mut m = (size - v.pos).min(budget);
        if word && m < size - v.pos {
            // The word hash takes whole words but for the chunk's last piece.
            m &= !3;
            if m == 0 {
                break;
            }
        }
        if word {
            v.hash = crate::room_decode::word_hash(v.hash, &bytes[v.pos..v.pos + m]);
        } else {
            let mut h = psx_pack::Fnv32::from_state(v.hash);
            h.update_bulk(&bytes[v.pos..v.pos + m]);
            v.hash = h.finish();
        }
        v.pos += m;
        budget -= m;
        unsafe {
            HK_PREVERIFIED_BYTES = HK_PREVERIFIED_BYTES.wrapping_add(m as u32);
        }
        if v.pos == size {
            let sealed = if word {
                crate::room_decode::word_finish(v.hash, size)
            } else {
                v.hash
            };
            if sealed == checksum {
                v.mask.set(v.j);
                unsafe {
                    HK_PREVERIFIED_CHUNKS += 1;
                }
            }
            v.next(sectors);
        }
    }
}
/// Read an approached room's code chunk alone before its group (off: see `Cache::pump`).
const CODE_FIRST: bool = false;
/// The code sectors this admission skips and the group sectors after them a
/// prefetch left at the arena tail, consumed by this admission (zero when
/// there is none). A prefetch still reading is waited for when it is this
/// scene's and cancelled otherwise. `skip_now` is what the gate would skip
/// on its own; a prefetch that skipped code the room no longer has resident
/// is dropped.
#[inline(never)]
fn prefetch_take(scene: usize, total: usize, skip_now: usize, adopt: bool) -> (usize, usize, bool) {
    bank_settle();
    spill_upload();
    let p = prefetch_state();
    crate::gate_probe::event(
        12,
        (p.state as u32) | (p.skip as u32) << 4 | ((p.scene == scene) as u32) << 14 | ((p.total == total) as u32) << 15,
        skip_now as u32 | (p.sectors as u32) << 8,
    );
    // A whole-group prefetch of this room still reading lands where the gate
    // stages (the arena's end), from the same sector: the gate takes it over.
    unsafe {
        SPILL_TAKEN = (0, 0);
    }
    if adopt
        && p.state == Fetch::Reading
        && unsafe { DRIVE.prefetch }
        && p.scene == scene
        && p.total == total
        && !p.code_only
        && p.skip + p.sectors == total
        && (p.skip == 0 || skip_now > 0)
        && p.spill_want == 0
    {
        let skip = p.skip;
        unsafe {
            DRIVE.prefetch = false;
            GATE_VERIFIED = psx_math::Mask64::EMPTY;
            GATE_SCENE = scene;
            HK_PREFETCH_ADOPTED += 1;
        }
        p.state = Fetch::Idle;
        p.scene = EMPTY;
        p.want = None;
        p.hint = EMPTY;
        p.generation += 1;
        return (skip, 0, true);
    }
    if p.state == Fetch::Reading {
        if p.scene != scene {
            cd_stream::cancel();
        }
        while unsafe { DRIVE.prefetch } {
            crate::input::checkpoint();
            land_prefetch();
        }
    }
    let mut k = if p.state == Fetch::Ready && p.scene == scene && p.total == total {
        p.sectors
    } else {
        0
    };
    if k > 0 && p.skip > 0 && skip_now == 0 {
        k = 0;
    }
    // A prefix that began in spare VRAM pages is used only with them.
    if k > 0 && !spill_take(p, scene) {
        k = 0;
    }
    let mut skip = if k > 0 { p.skip } else { skip_now };
    if k == 0 {
        // Without an arena part the sectors already in spare VRAM pages still count.
        let s = spill_state();
        if s.scene == scene && s.first == skip_now && s.done > 0 {
            unsafe {
                SPILL_TAKEN = (s.first, s.done);
            }
            skip = s.first + s.done;
        }
        spill_reset();
    }
    // The chunks the idle time already hashed, if this prefetch is the one used.
    let v = unsafe { &*(&raw const VERIFY) };
    unsafe {
        GATE_VERIFIED = if k > 0 && v.generation == p.generation && v.scene == scene {
            v.mask
        } else {
            psx_math::Mask64::EMPTY
        };
        GATE_SCENE = scene;
    }
    if k > 0 {
        unsafe {
            HK_PREFETCH_HITS += 1;
            HK_PREFETCH_HIT_SECTORS += k as u32;
        }
    } else if p.state == Fetch::Ready {
        unsafe {
            HK_PREFETCH_WASTED += 1;
        }
    }
    p.state = Fetch::Idle;
    p.scene = EMPTY;
    p.want = None;
    p.hint = EMPTY;
    p.generation += 1;
    (skip, k, false)
}
/// Whether the prefix `p` can be used: when it began with sectors held in spare VRAM pages, those
/// are still the plan's and complete, and are left for the gate to restore (`SPILL_TAKEN`).
#[inline(never)]
#[cfg_attr(target_arch = "mips", optimize(size))]
fn spill_take(p: &Prefetch, scene: usize) -> bool {
    let s = spill_state();
    if p.spill_want == 0 {
        spill_reset();
        return true;
    }
    let ok = s.ready
        && s.scene == scene
        && s.first == p.spill_first
        && s.want == p.spill_want
        && p.skip == p.spill_first + p.spill_want;
    unsafe {
        SPILL_TAKEN = if ok { (s.first, s.want) } else { (0, 0) };
    }
    spill_reset();
    ok
}
/// Drop a prefetch whose bytes the arena front up to `bytes` would overwrite.
#[inline(never)]
fn prefetch_guard(bytes: usize) {
    bank_settle();
    let p = prefetch_state();
    if p.state == Fetch::Reading {
        while unsafe { DRIVE.prefetch } {
            crate::input::checkpoint();
            land_prefetch();
        }
    }
    if p.state == Fetch::Ready && ARENA_TOTAL - p.sectors * SECTOR_BYTES < bytes {
        p.state = Fetch::Idle;
        p.scene = EMPTY;
        p.generation += 1;
        unsafe {
            HK_PREFETCH_WASTED += 1;
        }
    }
}
/// Forget any prefetch (the tail is about to be reused).
#[inline(never)]
fn prefetch_discard() {
    bank_settle();
    let p = prefetch_state();
    p.bank.want = None;
    p.bank.ok = false;
    p.bank.scene = EMPTY;
    if p.state == Fetch::Reading {
        cd_stream::cancel();
        while unsafe { DRIVE.prefetch } {
            crate::input::checkpoint();
            land_prefetch();
        }
    }
    p.state = Fetch::Idle;
    p.scene = EMPTY;
    p.want = None;
    p.hint = EMPTY;
    p.generation += 1;
    spill_reset();
}
/// The prefetch of a scene with a code chunk, as far as it has landed: the
/// scene, the generation, where its staged prefix (code chunk first) starts
/// and how many of its bytes are in.
pub fn code_prefetch() -> Option<(usize, u32, *const u8, usize)> {
    let p = prefetch_state();
    if p.scene == EMPTY || p.skip > 0 || crate::modules::code_chunk(p.scene).is_none() {
        return None;
    }
    let landed = match p.state {
        Fetch::Ready => p.sectors * SECTOR_BYTES,
        Fetch::Reading if unsafe { DRIVE.prefetch } => cd_stream::received() * SECTOR_BYTES,
        _ => return None,
    };
    Some((p.scene, p.generation, p.base, landed))
}
/// A prefetch read finished: it is usable only if every sector landed.
fn land_prefetch() {
    let d = unsafe { &mut *(&raw mut DRIVE) };
    if !d.prefetch {
        return;
    }
    let p = prefetch_state();
    let sp = spill_state();
    if sp.flight {
        // A spare-page burst is in flight.
        match cd_stream::status() {
            cd_stream::Status::Done => {
                d.prefetch = false;
                sp.flight = false;
                if sp.flight_plan == sp.plan && sp.scene != EMPTY {
                    if cd_stream::received() == sp.burst {
                        sp.landed = true;
                    } else {
                        sp.failed = sp.scene;
                        spill_reset();
                    }
                } else {
                    sp.burst = if sp.landed { sp.burst } else { 0 };
                    if sp.claimed {
                        crate::modules::release_claim();
                        sp.claimed = false;
                    }
                }
            }
            cd_stream::Status::Failed(diag) => {
                d.prefetch = false;
                sp.flight = false;
                unsafe {
                    HK_CD_DIAG = diag;
                }
                if sp.flight_plan == sp.plan && sp.scene != EMPTY {
                    sp.failed = sp.scene;
                    spill_reset();
                } else if sp.claimed {
                    crate::modules::release_claim();
                    sp.claimed = false;
                }
            }
            cd_stream::Status::Idle | cd_stream::Status::Busy => {}
        }
        return;
    }
    if p.park_flight || p.bank.flight {
        // A side transfer (a runner audio bank read or a head park) is in flight.
        match cd_stream::status() {
            cd_stream::Status::Done => {
                d.prefetch = false;
                if p.bank.flight {
                    p.bank.ok = cd_stream::received() == p.bank.sectors
                        && p.bank.seq == p.bank.flight_seq;
                } else {
                    p.parked = cd_stream::starts();
                }
                p.bank.flight = false;
                p.park_flight = false;
            }
            cd_stream::Status::Failed(diag) => {
                d.prefetch = false;
                p.bank.flight = false;
                p.park_flight = false;
                unsafe {
                    HK_CD_DIAG = diag;
                }
            }
            cd_stream::Status::Idle | cd_stream::Status::Busy => {}
        }
        return;
    }
    match cd_stream::status() {
        cd_stream::Status::Done => {
            d.prefetch = false;
            crate::gate_probe::event(4, p.scene as u32, cd_stream::received() as u32);
            p.state = if cd_stream::received() == p.sectors {
                Fetch::Ready
            } else {
                Fetch::Idle
            };
            if p.state == Fetch::Idle {
                p.scene = EMPTY;
                p.generation += 1;
            }
        }
        cd_stream::Status::Failed(diag) => {
            d.prefetch = false;
            unsafe {
                HK_CD_DIAG = diag;
            }
            p.state = Fetch::Idle;
            p.scene = EMPTY;
            p.generation += 1;
        }
        cd_stream::Status::Idle | cd_stream::Status::Busy => {}
    }
}
/// Upload a landed spare-page burst once the GPU is idle.
#[inline(never)]
#[cfg_attr(target_arch = "mips", optimize(size))]
pub fn spill_upload() {
    let s = spill_state();
    // Ready for a command and for DMA (GPUSTAT bits 26 and 28): the GPU has finished the last
    // frame, so the upload does not wait on it.
    if !s.landed || crate::presentation::pending() || !crate::vram_cache::gpu_idle() {
        return;
    }
    let bytes = unsafe { core::slice::from_raw_parts(s.bounce.cast::<u8>(), s.burst * SECTOR_BYTES) };
    let page = s.done / 16;
    let seed = if s.done % 16 == 0 { 0 } else { s.sums[page] };
    s.sums[page] = spill_sum(seed, s.bounce, s.burst * SECTOR_BYTES / 4);
    crate::vram_cache::spill_write(s.page0 + page, s.done % 16, s.burst, bytes);
    unsafe {
        HK_SPILL_SECTORS += s.burst as u32;
    }
    s.done += s.burst;
    s.burst = 0;
    s.landed = false;
    if s.claimed {
        crate::modules::release_claim();
        s.claimed = false;
    }
    if s.done >= s.want {
        s.ready = true;
    }
}
/// The module pool wants the bytes it lent: stop reading into them and drop the plan.
#[inline(never)]
#[cfg_attr(target_arch = "mips", optimize(size))]
pub fn spill_abort() {
    let s = spill_state();
    if s.flight {
        cd_stream::cancel();
        let mut spins = 0u32;
        while s.flight && unsafe { DRIVE.prefetch } && spins < 4_000_000 {
            land_prefetch();
            spins += 1;
        }
        s.flight = false;
    }
    s.claimed = false;
    s.pool = false;
    s.failed = s.scene;
    spill_reset();
}
/// Start the next burst of a spare-page plan, a few sectors through the arena's slack.
#[inline(never)]
#[cfg_attr(target_arch = "mips", optimize(size))]
fn start_spill() -> bool {
    let sp = spill_state();
    if sp.scene == EMPTY || sp.ready || sp.flight || sp.landed || sp.done >= sp.want {
        return false;
    }
    if sp.pool {
        match crate::modules::claim_top(8 * SECTOR_BYTES as u32) {
            Some(ptr) => {
                sp.bounce = ptr;
                sp.claimed = true;
            }
            None => return false,
        }
    }
    // A burst stays inside one page, whose sectors sit in consecutive rows.
    let n = sp
        .bounce_sectors
        .min(16 - sp.done % 16)
        .min(sp.want - sp.done);
    match unsafe { cd_stream::start(sp.bounce, n, sp.lba + sp.done as u32) } {
        Ok(()) => {
            sp.flight = true;
            sp.flight_plan = sp.plan;
            sp.burst = n;
            unsafe {
                DRIVE.prefetch = true;
                HK_SPILL_BURSTS += 1;
            }
            true
        }
        Err(diag) => {
            unsafe {
                HK_CD_DIAG = diag;
            }
            sp.failed = sp.scene;
            spill_reset();
            false
        }
    }
}
fn start_prefetch() -> bool {
    let p = prefetch_state();
    // The room's runner audio bank first: 10 sectors, and the gate then has it.
    if p.want.is_some() {
        if let Some((destination, sectors, lba)) = p.bank.want.take() {
            crate::gate_probe::event(15, p.bank.scene as u32, sectors as u32);
            // Safety: the arena tail below the group prefix is free of the resident
            // scene and its metadata (Cache::pump checked the slack).
            if unsafe { cd_stream::start(destination, sectors, lba) }.is_ok() {
                p.bank.flight = true;
                p.bank.flight_seq = p.bank.seq;
                unsafe {
                    DRIVE.prefetch = true;
                }
                return true;
            }
            p.bank.scene = EMPTY;
        }
    }
    let Some((scene, total, sectors, lba, destination, skip, code_only)) = p.want.take() else {
        return false;
    };
    if p.state == Fetch::Ready && p.scene != scene {
        unsafe {
            HK_PREFETCH_WASTED += 1;
        }
    }
    p.scene = scene;
    p.total = total;
    p.sectors = sectors;
    p.park_lba = lba + sectors as u32;
    p.parked = u32::MAX;
    p.base = destination.cast::<u8>();
    p.generation += 1;
    p.skip = skip;
    p.code_only = code_only;
    // Safety: the tail from `destination` is free of the resident scene and its
    // metadata (Cache::pump checked the slack) until the next gate consumes it.
    crate::gate_probe::event(3, scene as u32, sectors as u32);
    match unsafe { cd_stream::start(destination, sectors, lba) } {
        Ok(()) => {
            p.state = Fetch::Reading;
            unsafe {
                DRIVE.prefetch = true;
                HK_PREFETCH_READS += 1;
                HK_PREFETCH_SECTORS += sectors as u32;
            }
            true
        }
        Err(diag) => {
            p.state = Fetch::Idle;
            p.scene = EMPTY;
            unsafe {
                HK_CD_DIAG = diag;
            }
            false
        }
    }
}

/// The one drive. Room loads, area music refills and XA all go through
/// here, so no two of them ever overlap. A refill runs in the background from
/// the CD interrupt; a room read waits for one in flight to land, and during a
/// load the refill only runs between room reads if the music FIFO is running
/// low. XA holds the drive until the fight that asked for it ends.
struct Drive {
    installed: bool,
    music: bool,
    loading: bool,
    cdda: bool,
    prefetch: bool,
    clip: bool,
    pool: bool,
    tail: bool,
    fight: bool,
}
static mut DRIVE: Drive = Drive {
    installed: false,
    music: false,
    loading: false,
    cdda: false,
    prefetch: false,
    clip: false,
    pool: false,
    tail: false,
    fight: false,
};
/// WORLD.PAK-relative LBA of each package chunk (modules.rs), from the checked directory.
static mut PACKAGE_LBA: [u32; crate::modules::PACKAGE_CHUNKS] = [0; crate::modules::PACKAGE_CHUNKS];
/// The room the gameplay side expects next (prefetch hint, or the prefetch in flight).
pub fn predicted_scene() -> Option<usize> {
    let p = prefetch_state();
    if p.hint != EMPTY {
        Some(p.hint)
    } else if p.state != Fetch::Idle && p.scene != EMPTY {
        Some(p.scene)
    } else {
        None
    }
}
/// Stop whatever read the stream engine has in flight and wait until the drive has paused: the
/// program is about to hand the drive to the scene core for good (quit.rs).
pub fn stop_for_exit() {
    cd_stream::cancel();
    while matches!(cd_stream::status(), cd_stream::Status::Busy) {
        crate::input::checkpoint();
    }
}
/// Wait for a pool read in flight to land (a gate needs the drive and the bytes).
pub fn pool_wait() {
    while unsafe { DRIVE.pool } {
        crate::input::checkpoint();
        retry_read();
        land_pool();
    }
}
static mut POOL_SECTORS: usize = 0;
/// Stop a pool read (a gate does not wait for art, or for another room's code).
pub fn pool_cancel() {
    if !unsafe { DRIVE.pool } {
        return;
    }
    cd_stream::cancel();
    while unsafe { DRIVE.pool } {
        crate::input::checkpoint();
        land_pool();
    }
}
/// Open the gap a scene read in two parts leaves for its stream: the head decoded, everything from the gap's
/// start moves up by its length and the gap is zeroed (`room_decode::Gap`), a slice at a time with the pad polled.
#[inline(never)]
#[cfg_attr(target_arch = "mips", optimize(size))]
fn open_gap(d: &SceneDesc, sp: &SplitDesc) {
    crate::gate_probe::set(crate::gate_probe::RELOCATE);
    let mut gap = crate::room_decode::Gap::new(sp.gap_off, sp.gap_len, sp.head_len);
    // The whole bank, not the decode slice: the slice ends where the staged bytes do, which may be short
    // of the gap's far end (the gap lies in the arena below the metadata bank).
    let bank = unsafe {
        core::slice::from_raw_parts_mut((&raw mut BUFFERS.words).cast::<u8>().add(d.ram_offset), d.raw_len)
    };
    loop {
        checkpoint();
        if gap.step(bank, DECODE_STEP) {
            break;
        }
    }
}
/// The stream of a scene read in two parts (host/scene_bank.py `split_stream`) is its own chunk, filed last in the
/// scene's group: after the gate has decoded the head and opened the gap, the drive reads it straight into the
/// gap, whole sectors in bursts, `tail_service` checks its word hash in idle slices, and `tail_ready` says when
/// the room's streamed art is there. Until then the gap is zero, so a streamed texture drawn too early is
/// transparent, not noise.
const TAIL_IDLE: u8 = 0;
/// Armed, waiting for the drive.
const TAIL_WANT: u8 = 1;
const TAIL_READING: u8 = 2;
const TAIL_HASHING: u8 = 3;
const TAIL_READY: u8 = 4;
/// Three reads or checks failed: the room plays without its streamed art.
const TAIL_FAILED: u8 = 5;
struct Tail {
    scene: usize,
    state: u8,
    /// The burst in flight was cancelled (a gate wants the drive), not failed.
    cancelled: bool,
    tries: u8,
    lba: u32,
    /// Sectors landed so far (the read goes in bursts, so a music refill the FIFO needs can go between them).
    done: usize,
    /// Sectors in the burst in flight.
    burst: usize,
    pos: usize,
    hash: u32,
}
static mut TAIL: Tail = Tail {
    scene: EMPTY,
    state: TAIL_IDLE,
    cancelled: false,
    tries: 0,
    lba: 0,
    done: 0,
    burst: 0,
    pos: 0,
    hash: 0,
};
/// Sectors a tail burst reads: about 0.1 s of drive time.
const TAIL_BURST: usize = 16;
/// The tail's state (0 none, 1 waiting for the drive, 2 reading, 3 checking, 4 in place, 5 given up).
#[no_mangle]
pub static mut HK_TAIL_STATE: u32 = 0;
#[no_mangle]
pub static mut HK_TAIL_READS: u32 = 0;
#[no_mangle]
pub static mut HK_TAIL_ERRORS: u32 = 0;
fn tail() -> &'static mut Tail {
    unsafe { &mut *(&raw mut TAIL) }
}
fn tail_set(state: u8) {
    tail().state = state;
    unsafe {
        HK_TAIL_STATE = state as u32;
    }
}
/// Set when the tail has just been checked: frames the animation cache took from the still empty gap are stale.
static mut TAIL_FLUSH: bool = false;
/// True once after the tail turns ready (the frame loop empties the animation cache then).
pub fn tail_flush() -> bool {
    unsafe { core::mem::replace(&mut TAIL_FLUSH, false) }
}
/// The resident scene's stream is in place (true for a scene read whole, and for one whose tail gave up).
pub fn tail_ready() -> bool {
    matches!(tail().state, TAIL_IDLE | TAIL_READY | TAIL_FAILED)
}
/// Whether the load in progress may leave its room's stream tail to be read after it (`scene_transition::load`: a gate
/// the Knight walked into). Any other load (the title's continue, a respawn) reads it before the room starts, so
/// a route that begins in the arena finds its art there.
static mut TAIL_DEFER: bool = false;
pub fn defer_tail(on: bool) {
    unsafe {
        TAIL_DEFER = on;
    }
}
/// Read and check the tail now, with the pad polled meanwhile.
#[inline(never)]
#[cfg_attr(target_arch = "mips", optimize(size))]
fn tail_finish() {
    loop {
        checkpoint();
        match tail().state {
            TAIL_WANT => {
                room_drive();
                start_tail();
            }
            TAIL_READING => land_tail(),
            TAIL_HASHING => tail_service(8192),
            _ => break,
        }
    }
}
/// Forget the tail: the arena is about to be overwritten.
#[inline(never)]
#[cfg_attr(target_arch = "mips", optimize(size))]
fn tail_disarm() {
    tail_pause();
    tail().scene = EMPTY;
    tail_set(TAIL_IDLE);
}
/// Stop a tail read in flight (a gate needs the drive); it starts over when the drive is free again.
#[inline(never)]
#[cfg_attr(target_arch = "mips", optimize(size))]
fn tail_pause() {
    if unsafe { DRIVE.tail } {
        tail().cancelled = true;
        cd_stream::cancel();
        while unsafe { DRIVE.tail } {
            crate::input::checkpoint();
            land_tail();
        }
    }
    // The bursts that landed stay; the one cut short is read again. A tail whose sectors are all in keeps
    // checking.
    if tail().state == TAIL_READING {
        tail_set(TAIL_WANT);
    }
}
/// A scene read in two parts was just admitted: its tail is to be read.
fn tail_arm(scene: usize, lba: u32) {
    let t = tail();
    t.scene = scene;
    t.lba = lba;
    t.done = 0;
    t.pos = 0;
    t.tries = 0;
    tail_set(TAIL_WANT);
}
/// A read or a check failed: again, or give up after three.
#[inline(never)]
#[cfg_attr(target_arch = "mips", optimize(size))]
fn tail_retry() {
    unsafe {
        HK_TAIL_ERRORS = HK_TAIL_ERRORS.saturating_add(1);
    }
    let t = tail();
    t.tries += 1;
    t.pos = 0;
    t.done = 0;
    tail_set(if t.tries >= 3 { TAIL_FAILED } else { TAIL_WANT });
}
/// The split of the scene the tail belongs to.
fn tail_split() -> SplitDesc {
    SCENE_SPLITS[tail_ordinal(tail().scene)]
}
#[inline(never)]
#[cfg_attr(target_arch = "mips", optimize(size))]
fn start_tail() -> bool {
    let t = tail();
    if t.state != TAIL_WANT || t.scene == EMPTY {
        return false;
    }
    let sp = tail_split();
    let burst = (sp.gap_len / SECTOR_BYTES - t.done).min(TAIL_BURST);
    // Safety: the gap is this read's until it lands (the room draws none of it, `tail_ready`).
    let destination = unsafe {
        (&raw mut BUFFERS.words)
            .cast::<u8>()
            .add(SCENE_MANIFEST[t.scene].ram_offset + sp.gap_off + t.done * SECTOR_BYTES)
            .cast::<u32>()
    };
    match unsafe { cd_stream::start(destination, burst, t.lba + t.done as u32) } {
        Ok(()) => {
            t.burst = burst;
            unsafe {
                DRIVE.tail = true;
                HK_TAIL_READS = HK_TAIL_READS.saturating_add(1);
            }
            tail_set(TAIL_READING);
            true
        }
        Err(diag) => {
            unsafe {
                HK_CD_DIAG = diag;
            }
            tail_retry();
            false
        }
    }
}
#[inline(never)]
#[cfg_attr(target_arch = "mips", optimize(size))]
fn land_tail() {
    let d = unsafe { &mut *(&raw mut DRIVE) };
    if !d.tail {
        return;
    }
    let t = tail();
    let status = cd_stream::status();
    if t.cancelled && !matches!(status, cd_stream::Status::Busy) {
        // Cut short by `tail_pause`: not an error, the burst is read again later.
        d.tail = false;
        t.cancelled = false;
        tail_set(TAIL_WANT);
        return;
    }
    match status {
        cd_stream::Status::Done => {
            d.tail = false;
            if t.scene != EMPTY && cd_stream::received() == t.burst {
                t.done += t.burst;
                if t.done * SECTOR_BYTES == tail_split().gap_len {
                    t.pos = 0;
                    t.hash = crate::room_decode::FNV;
                    tail_set(TAIL_HASHING);
                } else {
                    // The next burst starts when the drive is free and the music has had its turn.
                    tail_set(TAIL_WANT);
                }
            } else {
                tail_retry();
            }
        }
        cd_stream::Status::Failed(diag) => {
            d.tail = false;
            unsafe {
                HK_CD_DIAG = diag;
            }
            tail_retry();
        }
        cd_stream::Status::Idle | cd_stream::Status::Busy => {}
    }
}
/// Check the tail's word hash `budget` bytes at a time, once per frame from the main loop.
#[inline(never)]
#[cfg_attr(target_arch = "mips", optimize(size))]
pub fn tail_service(budget: usize) {
    let t = tail();
    if t.state != TAIL_HASHING || t.scene == EMPTY {
        return;
    }
    let sp = tail_split();
    let n = (sp.gap_len - t.pos).min(budget & !3);
    // Safety: the gap is whole and not written while it is checked (`tail_pause` stops a read first).
    let bytes = unsafe {
        core::slice::from_raw_parts(
            (&raw const BUFFERS.words)
                .cast::<u8>()
                .add(SCENE_MANIFEST[t.scene].ram_offset + sp.gap_off + t.pos),
            n,
        )
    };
    t.hash = crate::room_decode::word_hash(t.hash, bytes);
    t.pos += n;
    if t.pos == sp.gap_len {
        if crate::room_decode::word_finish(t.hash, sp.gap_len) == sp.tail_stored_fnv {
            tail_set(TAIL_READY);
            unsafe {
                TAIL_FLUSH = true;
            }
        } else {
            tail_retry();
        }
    }
}
fn land_pool() {
    let d = unsafe { &mut *(&raw mut DRIVE) };
    if !d.pool {
        return;
    }
    match cd_stream::status() {
        cd_stream::Status::Done => {
            d.pool = false;
            crate::gate_probe::event(6, cd_stream::received() as u32, unsafe { POOL_SECTORS } as u32);
            crate::modules::pool_landed(cd_stream::received() == unsafe { POOL_SECTORS });
        }
        cd_stream::Status::Failed(diag) => {
            d.pool = false;
            unsafe {
                HK_CD_DIAG = diag;
            }
            crate::modules::pool_landed(false);
        }
        cd_stream::Status::Idle | cd_stream::Status::Busy => {}
    }
}
// One copy: the drive's pump and a read wanted now (`pool_read_begin`) both start pool reads.
#[inline(never)]
fn start_pool(code: bool) -> bool {
    let Some((destination, sectors, chunk)) = crate::modules::pool_want(code) else {
        return false;
    };
    crate::gate_probe::event(5, chunk as u32, sectors as u32);
    // Safety: the pool bytes are reserved for this read until it lands (modules.rs).
    match unsafe {
        cd_stream::start(
            destination,
            sectors,
            WORLD_PACK_DEFAULT_LBA + PACKAGE_LBA[chunk],
        )
    } {
        Ok(()) => {
            unsafe {
                DRIVE.pool = true;
                POOL_SECTORS = sectors;
            }
            true
        }
        Err(diag) => {
            unsafe {
                HK_CD_DIAG = diag;
            }
            crate::modules::pool_landed(false);
            false
        }
    }
}
#[no_mangle]
pub static mut HK_DRIVE_MUSIC_WAIT_TICKS: u32 = 0;
/// Sectors the gate's group read stored, once it is over and the drive has
/// started the room's art (usize::MAX while the group read is the last one).
static mut GROUP_LANDED: usize = usize::MAX;
/// Gates that ended without their room's art (a read or allocation failed).
#[no_mangle]
pub static mut HK_MODULE_GATE_ART_MISSED: u32 = 0;
/// Once per VBlank from `music::service`: land a finished refill, start the
/// next one when the drive is free.
pub fn pump() {
    let d = unsafe { &mut *(&raw mut DRIVE) };
    if !d.installed || d.cdda {
        return;
    }
    if d.music {
        match cd_stream::status() {
            cd_stream::Status::Done => {
                d.music = false;
                crate::music::read_done(true, d.loading);
            }
            cd_stream::Status::Failed(diag) => {
                d.music = false;
                unsafe {
                    HK_CD_DIAG = diag;
                }
                crate::music::read_done(false, d.loading);
            }
            cd_stream::Status::Idle | cd_stream::Status::Busy => {}
        }
        return;
    }
    if d.prefetch {
        land_prefetch();
        return;
    }
    if d.pool {
        land_pool();
        return;
    }
    if d.tail {
        land_tail();
        return;
    }
    if d.fight {
        match cd_stream::status() {
            cd_stream::Status::Done => {
                d.fight = false;
                crate::scene_sfx::fight_done(true);
            }
            cd_stream::Status::Failed(diag) => {
                d.fight = false;
                unsafe {
                    HK_CD_DIAG = diag;
                }
                crate::scene_sfx::fight_done(false);
            }
            cd_stream::Status::Idle | cd_stream::Status::Busy => {}
        }
        return;
    }
    if d.clip {
        match cd_stream::status() {
            cd_stream::Status::Done => {
                d.clip = false;
                crate::ambience::prefetch_done(true);
            }
            cd_stream::Status::Failed(diag) => {
                d.clip = false;
                unsafe {
                    HK_CD_DIAG = diag;
                }
                crate::ambience::prefetch_done(false);
            }
            cd_stream::Status::Idle | cd_stream::Status::Busy => {}
        }
        return;
    }
    // A room read outside a gate load (bootstrap, a probe) holds the
    // transfer without the load flag: leave it be.
    if d.loading || matches!(cd_stream::status(), cd_stream::Status::Busy) {
        return;
    }
    // Priorities: music that is not comfortably buffered, then the room
    // prefetch, then the next area's ambience clips, then ordinary music
    // top-ups. The room prefetch goes first because it only exists when a gate
    // is predicted within reach and saves the whole group read; the clips are
    // wanted from the moment a scene is entered, are small, and nearly always
    // land long before the Knight reaches another area's gate.
    if !crate::music::fifo_comfortable() {
        if let Some((destination, sectors, lba)) = crate::music::want_read(false) {
            start_music(destination, sectors, lba);
            return;
        }
    }
    // A room's code and art ahead of its gate, then its data: the pool reads
    // are small and need no arena slack, and art read here is a read command
    // the gate does not issue (a gate ends with its room's art).
    if start_pool(true) {
        return;
    }
    if start_pool(false) {
        return;
    }
    if start_tail() {
        return;
    }
    if start_spill() {
        return;
    }
    // A fight's clips (scene_sfx.rs `fight_begin`): a few sectors, wanted while it lasts.
    if let Some((destination, room)) = crate::scene_sfx::fight_wanted().then(crate::scene_sfx::fight_stage).flatten() {
        let (sectors, lba) = crate::scene_sfx::fight_piece(destination, room);
        // Safety: the stage buffer is the fight read's until fight_done.
        match unsafe { cd_stream::start(destination, sectors, lba) } {
            Ok(()) => d.fight = true,
            Err(diag) => {
                unsafe {
                    HK_CD_DIAG = diag;
                }
                crate::scene_sfx::fight_done(false);
            }
        }
        return;
    }
    if start_prefetch() {
        return;
    }
    if let Some((destination, sectors, lba)) = crate::ambience::want_prefetch() {
        // Safety: the stage buffer is the clip prefetch's until prefetch_done.
        crate::gate_probe::event(8, sectors as u32, 0);
        match unsafe { cd_stream::start(destination, sectors, lba) } {
            Ok(()) => d.clip = true,
            Err(diag) => {
                unsafe {
                    HK_CD_DIAG = diag;
                }
                crate::ambience::prefetch_done(false);
            }
        }
        return;
    }
    if let Some((destination, sectors, lba)) = crate::music::want_read(false) {
        start_music(destination, sectors, lba);
        return;
    }
    maybe_park();
}
fn start_music(destination: *mut u32, sectors: usize, lba: u32) {
    crate::gate_probe::event(7, sectors as u32, 0);
    // Safety: the music FIFO owns these sectors until read_done.
    match unsafe { cd_stream::start(destination, sectors, lba) } {
        Ok(()) => unsafe {
            DRIVE.music = true;
        },
        Err(diag) => {
            unsafe {
                HK_CD_DIAG = diag;
            }
            crate::music::read_done(false, unsafe { DRIVE.loading });
        }
    }
}
/// Before every room read: let a refill in flight land, then make one the
/// music FIFO cannot wait for.
/// Start the pool read wanted now (a gate's own art, or a code module read on demand, `sectors`
/// long, of `kind`) as soon as the drive is free; `pool_wait` lands it.
pub fn pool_read_begin(sectors: usize, kind: crate::modules::Kind) {
    crate::gate_probe::set(crate::gate_probe::DRIVE);
    while matches!(cd_stream::status(), cd_stream::Status::Busy) {
        crate::input::checkpoint();
        retry_read();
    }
    // A music refill here would cost two seeks for a read of a few sectors;
    // it waits for the gate's end unless music is short.
    if crate::music::outlasts_read(sectors) {
        cut_music();
        drive_idle();
    } else {
        room_drive();
    }
    crate::gate_probe::set(crate::gate_probe::CD);
    crate::gate_probe::read_started();
    start_pool(kind == crate::modules::Kind::Code);
}
/// The longest gate read that stops a music top-up in flight (`cut_music`).
const CUT_MUSIC_MAX: usize = 64;
/// Stop a music top-up in flight at a gate, keeping the sectors that landed
/// (the caller checked the buffered music outlasts the gate's read): the gate
/// does not wait for the rest of it, nor for its seek back.
fn cut_music() {
    if !unsafe { DRIVE.installed && DRIVE.music } {
        return;
    }
    cd_stream::cancel();
    // Ours from here: `pump` must not land it as a whole read (it does not
    // start another during a load).
    unsafe {
        DRIVE.music = false;
    }
    // The drive stops at the next sector once it has found one: a refill still seeking (about
    // 19 VBlanks at the far end of the disc) is waited out here, so the pad and the audio stream
    // are served meanwhile (journey-crossroads missed 8 VBlanks of polls and underran a stream
    // when its gate cut a refill that was still seeking).
    while matches!(cd_stream::status(), cd_stream::Status::Busy) {
        crate::input::checkpoint();
    }
    let landed = match cd_stream::status() {
        cd_stream::Status::Failed(_) => 0,
        _ => cd_stream::received(),
    };
    crate::music::read_cut(landed);
}
/// Wait for any background read to land, starting none.
fn drive_idle() {
    let d = unsafe { &raw mut DRIVE };
    while unsafe { (*d).installed && ((*d).music || (*d).prefetch || (*d).clip || (*d).pool || (*d).tail) } {
        crate::input::checkpoint();
        retry_read();
        land_prefetch();
        land_pool();
        land_tail();
    }
}
fn room_drive() {
    let d = unsafe { &raw mut DRIVE };
    if !unsafe { (*d).installed } {
        return;
    }
    let begin = psx_rt::interrupts::vblank_count();
    while unsafe { (*d).music || (*d).prefetch || (*d).clip || (*d).pool || (*d).tail } {
        crate::input::checkpoint();
        retry_read();
        land_prefetch();
        land_pool();
        land_tail();
    }
    if unsafe { (*d).loading } {
        if let Some((destination, sectors, lba)) = crate::music::want_read(true) {
            start_music(destination, sectors, lba);
            while unsafe { (*d).music } {
                crate::input::checkpoint();
            }
        }
    }
    unsafe {
        HK_DRIVE_MUSIC_WAIT_TICKS = HK_DRIVE_MUSIC_WAIT_TICKS
            .saturating_add(psx_rt::interrupts::vblank_count().wrapping_sub(begin));
    }
}
/// Whether the read in flight is one a room load cannot go on without. A read for later (music, a
/// clip, a prefetch) that fails is dropped as ever; its room reads what it needs itself.
fn load_waits() -> bool {
    let d = unsafe { &*(&raw const DRIVE) };
    d.loading && !(d.music || d.prefetch || d.clip || d.fight || d.tail)
}
/// A scene gate's load holds the drive for room reads; XA stops first.
pub fn begin_load() {
    crate::music::release_cdda();
    crate::ambience::abort_prefetch();
    // The room's stream tail is of no use to a gate: stop its read; it starts again if the room stays.
    tail_pause();
    unsafe {
        DRIVE.loading = true;
    }
}
pub fn end_load() {
    unsafe {
        DRIVE.loading = false;
    }
}
/// XA may have the drive once no refill is in flight and no load holds it.
pub fn cdda_acquire() -> bool {
    let d = unsafe { &mut *(&raw mut DRIVE) };
    // A pool fetch still to start (the Shade's art ahead of a fight) goes first.
    if d.music || d.loading || d.prefetch || d.clip || d.fight || d.pool || d.tail || crate::modules::fetch_pending() {
        return false;
    }
    if d.installed && !cd_stream::idle() {
        return false;
    }
    d.cdda = true;
    true
}
pub fn cdda_release() {
    let d = unsafe { &mut *(&raw mut DRIVE) };
    d.cdda = false;
}

/// Half-open interval available after this scene's resident bytes.
pub fn suffix(scene: usize, coverage: bool) -> (usize, usize) {
    let (base, used, capacity) = if coverage {
        (
            (&raw mut COVERAGE_BUFFER) as usize,
            COVERAGE_MANIFEST[scene].raw_len,
            COVERAGE_BUFFER_BYTES,
        )
    } else {
        (
            (&raw mut BUFFERS) as usize,
            ((SCENE_MANIFEST[scene].raw_len + 3) & !3) + WORLD_META_MANIFEST[scene].raw_len,
            ARENA_TOTAL,
        )
    };
    (base + used, base + capacity)
}
