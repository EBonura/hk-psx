//! Resident scenery plus bounded animation residency and SDK DMA packets.
use crate::animation_cache;
use crate::{
    alpha_scissor,
    draw_packet::Packet,
    scenery_geometry::{self, Quad, UvRect},
};
use hk_format::coverage::CoverageView;
use hk_format::{u32_at, Room, Texture};
use psx_gpu::{self as gpu, ot::OrderingTable, prim::QuadTextured};
use psx_vram::{Clut, TextureDepth, TexturePage};
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../data/scenery_budgets.rs"
));
#[path = "packet_pages.rs"]
mod packet_pages;
#[path = "back_prebuild.rs"]
mod back_prebuild;
#[path = "trim_policy.rs"]
mod trim_policy;
#[path = "core_map_cache.rs"]
mod core_map_cache;
#[path = "draw_visibility.rs"]
mod draw_visibility;
#[path = "occluder_snapshot.rs"]
mod occluder_snapshot;
#[path = "opaque_groups.rs"]
mod opaque_groups;
#[path = "scenery_color.rs"]
mod scenery_color;
#[path = "texture_template.rs"]
mod texture_template;
use texture_template::{BoundTexture, TextureTemplate};
#[path = "tile_coverage.rs"]
mod tile_coverage;
#[path = "tile_events.rs"]
mod tile_events;
#[path = "tile_frame_cache.rs"]
mod tile_frame_cache;
use draw_visibility::DRAW_ENABLED;
pub use draw_visibility::{reset_visibility, set_gain, set_opacity, set_visible};
/// A zero-initialised CPU-only buffer that a dev 8 MiB build (host/dev_ram.py high_buffers) links at an absolute
/// address above 2 MiB instead of `.bss`: the static, or in that build an `extern` of the same type, and an accessor.
/// The accessor is a resident call in a dev build so module relocations stay in bounds. Only buffers whose all-zero
/// power-on state is their initial value, which the CPU fills before reading and no DMA channel touches.
macro_rules! dev_high {
    ($name:ident, $sym:literal, $ty:ty, $init:expr, $get:ident) => {
        #[cfg(not(feature = "dev-ram-8m"))]
        static mut $name: $ty = $init;
        #[cfg(feature = "dev-ram-8m")]
        unsafe extern "C" {
            #[link_name = $sym]
            static mut $name: $ty;
        }
        #[cfg_attr(feature = "dev-ram-8m", inline(never))]
        #[cfg_attr(not(feature = "dev-ram-8m"), inline(always))]
        fn $get() -> &'static mut $ty {
            // SAFETY: single-threaded guest; in a dev build the linker gives the symbol its own range.
            // In a dev build the symbol is absolute (host/dev_ram.py), which a code module may not relocate
            // against (overlay_pack "undeclared cold dependency"). inline(never) alone does not keep the
            // address here: LLVM folds the constant return value into the caller (it did into lift's
            // draw_here), so the dev build hides the pointer from the optimiser.
            #[cfg(feature = "dev-ram-8m")]
            return unsafe { &mut *core::hint::black_box(&raw mut $name) };
            #[cfg(not(feature = "dev-ram-8m"))]
            unsafe { &mut *(&raw mut $name) }
        }
    };
}
static mut CORE_MAP_CACHE: core_map_cache::Cache = core_map_cache::Cache::new();
#[path = "packet_budget.rs"]
mod packet_budget;
use packet_budget::{ADMISSION, FAN_WORDS, WORD_CAP};
// All packet writers share the same counted stream. The one light fan
// can spend up to eight more nodes, but still has to fit that stream.
static mut STREAM: packet_budget::Stream = packet_budget::stream(0, LIGHT_RESERVE);
// Final-list ownership matches HUD/dialogue: not mutated until DMA completes.
static mut TRANSITION: gpu::prim::QuadGouraudBlended = gpu::prim::QuadGouraudBlended::new(
    [(0, 0), (320, 0), (0, 240), (320, 240)],
    [(0, 0, 0); 4],
    gpu::material::BlendMode::Subtract,
);
const MAX_DRAWS: usize = crate::disc::SCENE_DRAW_CAPACITY;
const _: () = assert!(MAX_DRAWS <= 1024);
// Only non-streamed draws with a certificate enter this list. The cooker
// verifies every local binding (including repeated references) before
// emitting the largest list. The dev high-RAM layout reserves a full view.
#[cfg(not(feature = "dev-ram-8m"))]
const MAX_TILE_DRAWS: usize = crate::disc::COVERAGE_TILE_CAPACITY;
#[cfg(feature = "dev-ram-8m")]
const MAX_TILE_DRAWS: usize = MAX_DRAWS;
const _: () = assert!(MAX_TILE_DRAWS <= MAX_DRAWS);
dev_high!(TILE_DRAWS, "HK_RENDER_TILE_DRAWS", [(u16, u16); MAX_TILE_DRAWS], [(0, 0); MAX_TILE_DRAWS], tile_draws);
static mut TILE_DRAW_COUNT: usize = 0;
const MAX_TILE_GROUPS: usize = 32;
static mut TILE_GROUPS: [opaque_groups::Group; MAX_TILE_GROUPS] = [opaque_groups::Group {
    certificate: 0,
    members: [u16::MAX; 4],
}; MAX_TILE_GROUPS];
static mut TILE_GROUP_COUNT: usize = 0;
static mut TILE_MAX_RANK: u16 = 0;
#[cfg(not(feature = "dev-ram-8m"))]
type TileEvents = tile_events::Events<MAX_DRAWS, 128>;
#[cfg(feature = "dev-ram-8m")]
type TileEvents = tile_events::Events<MAX_DRAWS>;
dev_high!(TILE_EVENTS, "HK_TILE_EVENTS", TileEvents, TileEvents::new(), tile_events_buf);
static mut TILE_CERTIFIED: [u32; MAX_DRAWS / 32] = [0; MAX_DRAWS / 32];
static mut TILE_GENERATION: u32 = 0;
static mut TILE_ELIGIBILITY_DIRTY: bool = false;
static mut TILE_PREPARED: tile_frame_cache::Prepared = tile_frame_cache::Prepared::new();
static mut BACK_PREFIX: back_prebuild::Prefix = back_prebuild::Prefix::new();
// Valid only with BACK_PREFIX. Save initialized entries, never scratch padding
// or uninitialized bool fields; begin clears scratch before a hit restores it.
static mut PREFIX_OCCLUDERS: occluder_snapshot::Snapshot<Occluder, MAX_OCCLUDERS> =
    occluder_snapshot::Snapshot::new();
#[cfg(target_arch = "mips")]
const _: () =
    assert!(core::mem::size_of::<occluder_snapshot::Snapshot<Occluder, MAX_OCCLUDERS>>() == 108);
static mut PREFIX_TEXTURES: [u32; MAX_TEXTURES / 32] = [0; MAX_TEXTURES / 32];
static mut BACK_PREBUILD_ALLOWED: bool = false;
#[no_mangle]
pub static mut HK_BACK_PREBUILDS: u32 = 0;
#[no_mangle]
pub static mut HK_BACK_PREBUILD_HITS: u32 = 0;
#[no_mangle]
pub static mut HK_BACK_PREBUILD_MISSES: u32 = 0;
#[no_mangle]
pub static mut HK_BACK_PREBUILD_PACKETS: u32 = 0;
#[no_mangle]
pub static mut HK_BACK_PREBUILD_LINES: u32 = 0;
#[no_mangle]
pub static mut HK_TILE_PREPARES: u32 = 0;
#[no_mangle]
pub static mut HK_TILE_PREPARE_HITS: u32 = 0;
#[no_mangle]
pub static mut HK_TILE_PREPARE_MISSES: u32 = 0;
#[no_mangle]
pub static mut HK_TILE_COVERAGE_CANDIDATES: u32 = 0;
#[no_mangle]
pub static mut HK_TILE_COVERAGE_LOOKUPS: u32 = 0;
#[no_mangle]
pub static mut HK_TILE_COVERAGE_TILES: u32 = 0;
#[no_mangle]
pub static mut HK_TILE_OCCLUSION_QUADS: u32 = 0;
#[no_mangle]
pub static mut HK_TILE_SAVED_PIXELS: u32 = 0;
#[no_mangle]
pub static mut HK_TILE_FALLBACKS: u32 = 0;
const FRONT: u8 = 1;
const LEGAL_EXTENT: u8 = 2;
const BLACK_AVERAGE: u8 = 4;
const SCISSOR_CANDIDATE: u8 = 8;
const EMPTY_TEXTURE: u8 = 16;
const SOLID_BLACK: u8 = 32;
/// One scenery draw exactly as the view cooks it (hk_format `Room::draw`, 44
/// bytes, little-endian): read in place from the resident scene bank, which
/// stays unchanged until `release_scene`. Only the mutable state lives here:
/// `DRAW_FLAGS` and `DRAW_COLORS`. Copying every record into a 48-byte array
/// cost 33 KiB of RAM and most of a view bind's time.
#[repr(C)]
struct Draw {
    texture: u16,
    front: u16,
    scale: i32,
    xy: [i32; 8],
    tint: [u8; 3],
    black: u8,
}
const _: () = assert!(core::mem::size_of::<Draw>() == 44);
// The scene's records are contiguous and word-aligned. Store each local
// draw's word displacement so MIPS uses a shift, never a multiply by 44
// in the drawing loop. Keep the 8 MiB developer linker layout unchanged.
#[cfg(feature = "dev-ram-8m")]
type DrawWord = u32;
#[cfg(not(feature = "dev-ram-8m"))]
type DrawWord = u16;
const _: () = assert!(opaque_groups::GROUP_POOL_CAPACITY * 11 <= DrawWord::MAX as usize);
dev_high!(DRAW_RECORDS, "HK_RENDER_DRAW_RECORDS", [DrawWord; MAX_DRAWS], [0; MAX_DRAWS], draw_records);
static mut DRAW_FLAGS: [u8; MAX_DRAWS] = [0; MAX_DRAWS];
// RGB below the immutable scenery_bounds byte. Visibility updates retain
// the high byte, and with_material takes the actual command from the GPU
// template. This keeps all 768 bounds without a separate array.
static mut DRAW_COLORS: [u32; MAX_DRAWS] = [0; MAX_DRAWS];
/// The bound view's record of draw `i` (`i < DRAW_COUNT`).
#[inline(always)]
unsafe fn draw_record(i: usize) -> &'static Draw {
    // init established the base from the complete section, and each
    // displacement from a checked, aligned 44-byte record of that section.
    unsafe { &*POOL_RECORDS.cast::<u32>().add(draw_records()[i] as usize).cast::<Draw>() }
}
impl Draw {
    #[inline(always)]
    fn texture(&self) -> usize {
        self.texture as usize
    }
    #[inline(always)]
    fn tint(&self) -> (u8, u8, u8) {
        (self.tint[0], self.tint[1], self.tint[2])
    }
}
const MAX_TEXTURES: usize = crate::disc::SCENE_TEXTURE_CAPACITY;
// Every scene load rewrites all bound templates. Streamed textures are rebound before drawing.
dev_high!(
    TEMPLATES,
    "HK_RENDER_TEMPLATES",
    [BoundTexture; MAX_TEXTURES],
    [BoundTexture::ZERO; MAX_TEXTURES],
    templates
);
const _: () = assert!(core::mem::size_of::<BoundTexture>() == 8);
// And the other dev-high buffers: covers SCENE_TEXTURE_CAPACITY x 4, the pool info GROUP_POOL_CAPACITY x 2 and
// the tile events at their fixed size.
const _: () = assert!(core::mem::size_of::<tile_events::Events<MAX_DRAWS>>() == 1800 + 2 * MAX_DRAWS);
/// The frame's packets, back to back in one word arena: each takes its own words and its link word
/// (a plain quad 10, a black or flat quad 6, a ramp pass 10 or 11, a hero-light triangle 8, a
/// scissored piece 12 plus two restore words per group), where a slot sized for the largest used to cost every packet 14 words
/// so the packets of a range read from `NEXT` upwards are newest first, and the SDK's counted-stream
/// link (one pass, prepending each) leaves them in drawing order without an index per packet.
///
/// What bounds it: a view's mandatory scenery packets (the cooker's `scenery_packets`, at most
/// ADMISSION - DYNAMIC_PACKET_RESERVE) are plain quads, black quads or ramp passes, at most
/// MANDATORY_WORDS each; the dynamic reserve's packets (actors, effects, Geo) are plain quads, at
/// most DYNAMIC_WORDS each. Optional words (scissored pieces, black cores, hit flashes, the hero
/// light's fan) are spent only from what that bound leaves of WORD_CAP (EXTRA_WORD_ALLOWANCE),
/// beside the packet allowance, and an optional draw without them falls back to its plain packet
/// or is skipped and counted, as it was when the packet allowance ran out. WORD_CAP is the most
/// any frame of the walks needed for the bound to leave it the optional words it spent (12,311,
/// feature buf-peaks, HK_PACKET_STATS[7]: walk-mega-moss-charger, Greenpath) plus 489 (4 %).
const MANDATORY_WORDS: usize = 11;
const DYNAMIC_WORDS: usize = 10;
const SCISSORED_WORDS: usize = 14;
const PLAIN_WORDS: usize = 10;
const _: () = assert!(PLAIN_WORDS == packet_budget::PARTICLE_WORDS);
const BLACK_WORDS: usize = 6;
/// A ramp pass without its restore word.
const RAMP_WORDS: usize = 10;
const _: () = assert!(
    WORD_CAP
        >= MANDATORY_WORDS * (ADMISSION - DYNAMIC_PACKET_RESERVE)
            + DYNAMIC_WORDS * DYNAMIC_PACKET_RESERVE
            + LIGHT_RESERVE * FAN_WORDS
);
/// Logical packet budget and packet order are independent of the physical
/// pages. PAGE_FLOOR is the logical index of the first word on the page
/// being built. A page has its own extra Packet of padding, so a short
/// packet's full typed view never overlaps the next page.
///
/// Three pages are the renderer's own. Four more are the tail of the panel
/// glyph packets (dialogue.rs), which nothing writes until the scenery is
/// built and only a panel ever needs: a full page waits in a queue there
/// while the CPU builds on, instead of the CPU waiting for the GPU.
pub(crate) const PAGE_WORDS: usize = 576;
pub(crate) const PAGE_STRIDE: usize = PAGE_WORDS + SCISSORED_WORDS;
const OWN_PAGES: usize = 3;
pub(crate) const LENT_PAGES: usize = 4;
const _: () = assert!(OWN_PAGES + LENT_PAGES <= packet_pages::MOST);
static mut ARENA: [[u32; PAGE_STRIDE]; OWN_PAGES] = [[0; PAGE_STRIDE]; OWN_PAGES];
static mut NEXT: usize = WORD_CAP;
static mut PAGE_FLOOR: usize = WORD_CAP - PAGE_WORDS;
static mut PREBUILDING: bool = false;
/// The rotation (packet_pages.rs) and the first word of the page being built.
static mut QUEUE: packet_pages::Pages = packet_pages::Pages::new(OWN_PAGES, PAGE_WORDS);
static mut PAGE_AT: *mut u32 = (&raw mut ARENA).cast();
#[inline(always)]
unsafe fn queue() -> &'static mut packet_pages::Pages {
    unsafe { &mut *(&raw mut QUEUE) }
}
/// The word of the current page that the packets reach down to.
#[inline(always)]
unsafe fn built() -> usize {
    unsafe { NEXT.wrapping_sub(PAGE_FLOOR) }
}
#[inline(always)]
unsafe fn page() -> *mut u32 {
    unsafe { PAGE_AT }
}
#[inline(always)]
unsafe fn page_at(page: usize) -> *mut u32 {
    unsafe {
        if page < OWN_PAGES {
            (&raw mut ARENA).cast::<[u32; PAGE_STRIDE]>().add(page).cast()
        } else {
            crate::dialogue::lent_pages().add((page - OWN_PAGES) * PAGE_STRIDE)
        }
    }
}
/// Start the frame's (or, after a flush, the rest of the frame's) packets on
/// the first page. The channel no longer reads any page.
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
unsafe fn first_page(pages: usize) {
    unsafe {
        KICKED = USED;
        queue().restart(pages, PAGE_WORDS);
        PAGE_AT = page_at(0);
        PAGE_FLOOR = NEXT.wrapping_sub(PAGE_WORDS);
    }
}
/// Only used when the current batch cannot fit on the active page. A page the
/// channel may still read is never written: with none free, wait for the walk
/// to end and hand over the next chunk. The pad is polled on every change, wait or not: a long build passes
/// few other checkpoints. Normal audio checkpoints remain outside it.
#[cold]
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
unsafe fn change_page(words: usize) {
    unsafe {
        if PREBUILDING || NEXT < words || words > PAGE_WORDS {
            overflow();
        }
        crate::input::poll_only();
        let page = loop {
            if let Some(page) = queue().advance(built(), PAGE_WORDS) {
                break page;
            }
            submit_page(queue().chunk());
        };
        PAGE_AT = page_at(page);
        PAGE_FLOOR = NEXT.wrapping_sub(PAGE_WORDS);
    }
}
/// A panel needs the glyph packets the renderer borrowed: hand over every
/// packet built so far, wait for the channel to read them, and finish the
/// frame on the renderer's own pages. Called before the first such glyph.
#[cold]
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
pub(crate) fn return_pages() {
    unsafe {
        if queue().count() == OWN_PAGES {
            return;
        }
        submit_page(queue().waiting());
        // An empty chunk, once the channel has read that one.
        submit_page(1);
        first_page(OWN_PAGES);
    }
}

/// Storage for the next packet, `words` long with its link word: write it, then `push(words)`.
/// Both limits are checked here, once, before anything is written.
#[inline(always)]
unsafe fn slot(words: usize) -> &'static mut Packet {
    unsafe {
        if USED >= STREAM.nodes {
            overflow();
        }
        if NEXT < PAGE_FLOOR + words {
            change_page(words);
        }
        &mut *page().add(NEXT - PAGE_FLOOR - words).cast::<Packet>()
    }
}
/// Commit the packet written at `slot(words)`.
#[inline(always)]
unsafe fn push(words: usize) {
    unsafe {
        USED += 1;
        NEXT -= words;
    }
}
/// One shared panic for every packet site: an assert at each inlined `push` cost its own call
/// and location record.
#[cold]
#[inline(never)]
fn overflow() -> ! {
    panic!("packet arena overflow");
}
#[path = "spell_camera.rs"]
mod spell_camera;
static mut CAMERA_DZ: i32 = 0;
// The single renderer walks one draw at a time. Keep the transformed quad
// out of the 1 KiB scratchpad call chain shared with ramp emission and pad IO.
static mut CAMERA_QUAD: [i32; 8] = [0; 8];
static mut ACTOR_MAG: i32 = 4096;
pub fn spell_lens(tick: u16) {
    let dz = spell_camera::depth(tick);
    unsafe {
        CAMERA_DZ = dz;
        ACTOR_MAG = if dz == 0 { 4096 } else { spell_camera::factor(dz, crate::KNIGHT_SCALE) };
    }
}
/// A plain quad from the dynamic paths (actors, effects, Geo, the HUD), out of line: they are a
/// few dozen a frame against hundreds of scenery packets, and inlined at every caller the write
/// and `push` cost about 1 KB of code.
#[inline(never)]
fn push_plain(mut words: [u32; 9]) {
    unsafe {
        if ACTOR_MAG != 4096 { spell_camera::actor(&mut words, ACTOR_MAG); }
        slot(PLAIN_WORDS).write_plain(words);
        push(PLAIN_WORDS);
    }
}
/// The Mound can have more than a thousand drifting lights at once.
/// Group up to four sprites per tag. Count each word against optional FX
/// space, including its scoped additive draw mode and restore.
#[no_mangle]
pub static mut HK_ORB_SPARKS_SKIPPED: u32 = 0;
#[inline(never)]
pub fn spark_batch(records: &[[u32; 3]]) -> u32 {
    if records.is_empty() { return 0; }
    let words = 3 + 3 * records.len();
    unsafe {
        if records.len() > Packet::SPARKS_PER_NODE || EXTRA_USED >= EXTRA_ALLOWANCE
            || EXTRA_WORDS + words > EXTRA_WORD_ALLOWANCE || !fits(1, words) {
            HK_ORB_SPARKS_SKIPPED = HK_ORB_SPARKS_SKIPPED.wrapping_add(records.len() as u32);
            return 0;
        }
        if NEXT < PAGE_FLOOR + words { change_page(words); }
        let out = core::slice::from_raw_parts_mut(page().add(NEXT - PAGE_FLOOR - words), words);
        Packet::write_sparks(out, records);
        EXTRA_USED += 1;
        EXTRA_WORDS += words;
        push(words);
    }
    1
}
/// A packet for nine words of the caller's own primitives, already in the list for the caller to fill in place (a spare
/// word is 0, GP0's no-op), from the frame's optional words: None when it has none left (counted with the hero light's).
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
pub fn overlay() -> Option<&'static mut [u32; 9]> {
    reserve_overlay().then(|| unsafe {
        let p = slot(PLAIN_WORDS);
        p.tag = 9 << 24;
        push(PLAIN_WORDS);
        &mut *p.words.as_mut_ptr().cast()
    })
}
/// Whether the frame's optional words had one more overlay packet, which is now the caller's.
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
fn reserve_overlay() -> bool {
    unsafe {
        if EXTRA_USED >= EXTRA_ALLOWANCE || EXTRA_WORDS + PLAIN_WORDS > EXTRA_WORD_ALLOWANCE || !fits(1, PLAIN_WORDS) {
            HK_GLOW_SKIPPED += 1;
            return false;
        }
        EXTRA_USED += 1;
        EXTRA_WORDS += PLAIN_WORDS;
    }
    true
}
/// `draw`'s overlays with `last` behind them: its packet is taken first, so nothing they draw can leave it out.
pub fn overlays(last: [u32; 9], draw: impl FnOnce() -> u32) -> u32 {
    if !reserve_overlay() {
        return 0;
    }
    let drawn = draw();
    push_plain(last);
    drawn + 1
}
pub fn actor_mag() -> i32 {
    unsafe { ACTOR_MAG }
}
/// Room for `n` more packets of up to `words` words each.
#[inline(always)]
unsafe fn fits(n: usize, words: usize) -> bool {
    unsafe { USED + n <= STREAM.nodes && n * words <= NEXT }
}
/// Reserve the entire uninterrupted group before writing any part of it.
#[inline(always)]
unsafe fn push_scissored(quad: [u32; 9], rects: &[[i16; 4]]) {
    unsafe {
        let n = rects.len();
        let words = Packet::scissored_words(n);
        if USED + n > STREAM.nodes || words > NEXT {
            overflow();
        }
        let at = NEXT - words;
        if at < PAGE_FLOOR {
            change_page(words);
        }
        let out = core::slice::from_raw_parts_mut(page().add(at - PAGE_FLOOR), words);
        Packet::write_scissored_reversed(out, quad, rects, FRAMEBUFFER_Y);
        USED += n;
        NEXT = at;
    }
}
/// Clear the links a retained back prefix took when it was last drawn, leaving each tag its word
/// count with every link bit clear for the counted stream.
#[inline(never)]
unsafe fn untag_prefix() {
    unsafe {
        let base = page();
        let mut w = NEXT;
        while w < STREAM.words {
            let tag = base.add(w - PAGE_FLOOR);
            *tag &= 0xff00_0000;
            w += (*tag >> 24) as usize + 1;
        }
    }
}
/// Link the packets of the oldest `count` waiting pages into slot 0 of `ot`, in drawing order, and
/// count those pages as read by the channel.
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
unsafe fn link_since_kick(ot: &mut OrderingTable<1>, count: usize) {
    // SAFETY: every writer sets the full tag to count << 24. A reused prefix
    // passes through untag_prefix before linking. The pages are CPU-owned here.
    unsafe {
        queue().hand_over(count, built(), PAGE_WORDS, |page, low, high| {
            let base = page_at(page);
            ot.resume_frame().add_counted_stream_unchecked(base.add(low), base.add(high));
        });
        KICKED = if queue().unkicked(built()) { usize::MAX } else { USED };
    }
}
static mut OT: OrderingTable<1> = OrderingTable::new();
/// Packets are kicked progressively as their own DMA lists whenever the
/// channel is free, so the GPU starts within the first draws of a frame and
/// rasterises while the CPU builds the rest. Each page stays immutable until its
/// walk ends. Normal handovers retain the previous cadence and cap.
const CHUNKS: usize = 64;
static mut CHUNK_OT: OrderingTable<1> = OrderingTable::new();
static mut CHUNK_COUNT: usize = 0;
/// `USED` at the last handover when it took every packet, else a count no frame reaches.
static mut KICKED: usize = 0;
static mut USED: usize = 0;
/// Textures whose every texel is the opaque black word0x0001. Any draw of one
/// at full opacity is an exact flat opaque black quad whatever its tint or
/// blend mode: the STP-clear texel ignores ABR and black modulates to black.
static mut SOLID_TEXTURES: [u32; MAX_TEXTURES / 32] = [0; MAX_TEXTURES / 32];
/// Shares the lifetime of POOL_RECORDS and the alpha covers. A scene bind
/// replaces this pointer before deriving a draw. Unused slots read as zero.
static mut ATTRIBUTES: *const [hk_format::TextureRecord] = &[];
#[inline(always)]
fn attribute_of(texture: usize) -> hk_format::TextureAttribute {
    // SAFETY: only called during binding, warming and drawing of the admitted
    // bank. No borrow escapes this lookup or crosses a scene load.
    unsafe { hk_format::TextureAttribute::read(&*ATTRIBUTES, texture) }
}
const OCCLUDER_MIN_AREA: i32 = 2048;
// Immutable eligibility is established once per region. Dynamic visibility,
// gain and opacity are still checked before each frame's occluder selection.
// derive_draw only admits FRONT draws as occluders and BACK draws as
// solid cores. Store the two disjoint lists at opposite ends of one array.
// Reading the core list from the end preserves candidate tie order.
static mut OCCLUDER_DRAWS: [u16; MAX_DRAWS] = [0; MAX_DRAWS];
static mut OCCLUDER_DRAW_COUNT: usize = 0;
// Fully opaque rotated back masks use their actual convex-quad interior.
static mut SOLID_CORE_DRAW_COUNT: usize = 0;
static mut SOLID_CORE_CACHE: solid_occluder::Cache = solid_occluder::Cache::new();

#[no_mangle]
pub static mut HK_SOLID_CORE_CACHE_HITS: u32 = 0;
#[no_mangle]
pub static mut HK_SOLID_CORE_CACHE_MISSES: u32 = 0;
#[no_mangle]
pub static mut HK_SOLID_CORE_OCCLUDERS: u32 = 0;

/// Frame pacing in scanlines (Timer1 counts HBlanks): time from the frame's
/// start to its first DMA kick, its final kick and its display-flip request.
#[no_mangle]
pub static mut HK_FRAME_FIRST_KICK_LINES: u32 = 0;
#[no_mangle]
pub static mut HK_FRAME_LAST_KICK_LINES: u32 = 0;
#[no_mangle]
pub static mut HK_FRAME_FLIP_LINES: u32 = 0;
static mut FRAME_START_LINE: u16 = 0;
/// The frame's packet use, measurement builds only (feature buf-peaks): the last submitted frame's
/// packets, arena words and optional packets, the most of each seen, the last frame's optional
/// words, and the most arena any frame needed for the bound to leave it the optional words it
/// spent (including the room's lease, when it has one).
#[cfg(feature = "buf-peaks")]
#[no_mangle]
pub static mut HK_PACKET_STATS: [u32; 8] = [0; 8];
pub fn frame_lines() -> u32 {
    psx_io::timers::counter(psx_io::timers::Timer::Timer1).wrapping_sub(unsafe { FRAME_START_LINE })
        as u32
}
pub fn mark_frame_start() {
    unsafe {
        FRAME_START_LINE = psx_io::timers::counter(psx_io::timers::Timer::Timer1);
    }
}
#[no_mangle]
pub static mut HK_CORE_QUADS: u32 = 0;
#[no_mangle]
pub static mut HK_OCCLUSION_QUADS: u32 = 0;
#[no_mangle]
pub static mut HK_OCCLUSION_SAVED_PIXELS: u32 = 0;
#[path = "occluder_admission.rs"]
mod occluder_admission;
#[path = "scenery_occlusion.rs"]
mod occlusion;
#[path = "solid_occluder.rs"]
mod solid_occluder;
use occlusion::{rect_area, subtract, Pieces};
#[path = "occlusion_scratch.rs"]
mod occlusion_scratch;
use occlusion_scratch::{Occluder, Occluders, Storage as Scratch, MAX_OCCLUDERS};
/// The renderer's RAM scratch: the occlusion workspace and the repair grid,
/// about 2.2 KiB. `main` keeps one in its frame, inside the stack reservation,
/// for the whole program and binds it with `bind_scratch` before rendering.
pub struct RenderScratch {
    occlusion: Scratch,
    grid: scenery_geometry::Grid,
}
static mut GRID: *mut scenery_geometry::Grid = core::ptr::null_mut();
/// # Safety
/// Call once, before any frame, with storage that outlives every render call.
pub unsafe fn bind_scratch(scratch: *mut RenderScratch) {
    unsafe {
        occlusion_scratch::bind(&raw mut (*scratch).occlusion);
        GRID = &raw mut (*scratch).grid;
    }
}
#[path = "scenery_bounds.rs"]
mod scenery_bounds;
static mut DRAW_COUNT: usize = 0;
static mut PASS_BOUNDS: scenery_bounds::PassBounds = scenery_bounds::PassBounds::new(0);
static mut ACTIVE_BANK: usize = 0;
static mut TEXTURE_COUNT: usize = 0;
static mut STREAMED: [u32; MAX_TEXTURES / 32] = [0; MAX_TEXTURES / 32];
// Preserve cooked draw order while toggling authored whole-sprite variants.
// This is transient room state, reset when starting or respawning.
static mut VISIBLE: [u32; MAX_DRAWS / 32] = [0; MAX_DRAWS / 32];
static mut GAINS: [u8; MAX_DRAWS] = [128; MAX_DRAWS];
static mut OPACITIES: [u8; MAX_DRAWS] = [0; MAX_DRAWS];
static mut BLACK_MASKS: [u32; MAX_TEXTURES / 32] = [0; MAX_TEXTURES / 32];
static mut FADE_CLUT_READY: bool = false;
// Shared 16-word reservation, disjoint from scenery banks, animation and HUD.
const FADE_CLUT_X: u16 = 320;
const FADE_CLUT_Y: u16 = 480;
const FADE_CLUT: [u8; 32] = [
    0, 0, 255, 255, 0, 128, 0, 128, 0, 128, 0, 128, 0, 128, 0, 128, 0, 128, 0, 128, 0, 128, 0, 128,
    0, 128, 0, 128, 0, 128, 0, 128,
];
// Hit flash silhouette: every drawn palette index of a 4bpp texture becomes
// STP white, index 0 stays transparent, so an Add-blended second draw of an
// actor frame through this CLUT adds `tint` over exactly its opaque texels.
// (320,492) is one of the four CLUT rows the Shade reservation leaves free
// (docs/BUDGET.md).
const FLASH_CLUT_X: u16 = 320;
const FLASH_CLUT_Y: u16 = 492;
const FLASH_CLUT: [u8; 32] = [
    0, 0, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255,
    255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255,
];
#[no_mangle]
pub static mut HK_FLASH_QUADS: u32 = 0;
#[no_mangle]
pub static mut HK_FLASH_SKIPPED: u32 = 0;
// The source texture records already store cover offsets. Borrow those tables
// once per scene instead of copying MAX_TEXTURES pointers. The 8 MiB linker
// still reserves the previous table's upper bound, including its alignment.
struct CoverTables {
    records: *const [u8],
    stream: *const [u8],
}
impl CoverTables {
    const EMPTY: Self = Self { records: &[], stream: &[] };

    // SAFETY: the renderer releases this pair before Cache::select can
    // reuse the scene. No borrow may survive release_scene.
    #[inline]
    unsafe fn get(&self, texture: usize) -> &[u8] {
        unsafe { hk_format::cover_at(&*self.records, &*self.stream, texture) }
            .unwrap_or(&[255; 20])
    }
}
const _: () = assert!(core::mem::size_of::<CoverTables>() <= MAX_TEXTURES * core::mem::size_of::<alpha_scissor::Cover>());
#[cfg(target_pointer_width = "32")]
const _: () = assert!(core::mem::size_of::<alpha_scissor::Cover>() == 4);
dev_high!(
    COVERS,
    "HK_RENDER_COVERS",
    CoverTables,
    CoverTables::EMPTY,
    covers
);
static mut EXTRA_ALLOWANCE: usize = 0;
/// What the scenery's optional trimming may spend of `EXTRA_ALLOWANCE`. The
/// hero light's fan is optional too and comes after the back pass, so
/// trimming that spent the whole allowance used to drop the light on frames
/// the GPU had been busy on, and keep it otherwise: it came and went with the
/// frame rate. Trimming changes no pixel, so it leaves the fan its room.
static mut SCENERY_ALLOWANCE: usize = 0;
#[cfg(feature = "hero-light")]
const LIGHT_RESERVE: usize = packet_budget::FAN_NODES;
#[cfg(not(feature = "hero-light"))]
const LIGHT_RESERVE: usize = 0;
static mut EXTRA_USED: usize = 0;
/// The optional words this view may spend (see ARENA), what the scenery's trimming may spend of
/// them (the hero light's fan keeps LIGHT_RESERVE triangles), and what this frame has spent.
static mut EXTRA_WORD_ALLOWANCE: usize = 0;
static mut SCENERY_WORD_ALLOWANCE: usize = 0;
static mut EXTRA_WORDS: usize = 0;
/// The view's mandatory scenery packets, for the measurement counters.
#[cfg(feature = "buf-peaks")]
static mut VIEW_SCENERY_PACKETS: usize = 0;
/// Optional words a draw of `pieces` scissored pieces and `cores` black cores spends beyond the
/// plain packet the bound already holds for it.
#[inline(always)]
fn trim_words(pieces: usize, cores: usize) -> usize {
    (Packet::scissored_words(pieces) + cores * BLACK_WORDS).saturating_sub(MANDATORY_WORDS)
}
static mut FRAMEBUFFER_Y: u16 = 0;
// Cumulative diagnostics wrap after u32::MAX; they never control rendering.
#[no_mangle]
pub static mut HK_SCENERY_REPAIRS: u32 = 0;
#[no_mangle]
pub static mut HK_SCENERY_REPAIR_FAILURES: u32 = 0;
#[no_mangle]
pub static mut HK_SCISSOR_QUADS: u32 = 0;
#[no_mangle]
pub static mut HK_SCISSOR_SAVED_PIXELS: u32 = 0;
#[no_mangle]
pub static mut HK_SCISSOR_CAPACITY_FALLBACKS: u32 = 0;
fn vertex(p: (i16, i16)) -> u32 {
    (p.0 as u16 as u32) | ((p.1 as u16 as u32) << 16)
}
/// Called after final GPU/DMA retirement, before any scene/atlas replacement.
pub fn release_scene() {
    assert!(!dma_pending() && !crate::presentation::pending());
    unsafe {
        BOUND_VIEW = usize::MAX;
        (&mut *(&raw mut BACK_PREFIX)).invalidate();
        (&mut *(&raw mut TILE_PREPARED)).invalidate();
        BACK_PREBUILD_ALLOWED = false;
        // The transition drains drawing and calls release_scene before Cache::select
        // can reuse the bank, even when loading the new bank subsequently fails.
        *covers() = CoverTables::EMPTY;
        ATTRIBUTES = &[];
        TEXTURE_COUNT = 0;
        DRAW_COUNT = 0;
        PASS_BOUNDS = scenery_bounds::PassBounds::new(0);
        POOL_COUNT = 0;
        TILE_DRAW_COUNT = 0;
        TILE_GROUP_COUNT = 0;
        TILE_MAX_RANK = 0;
        TILE_GENERATION = TILE_GENERATION.wrapping_add(1);
    }
    animation_cache::init();
}
/// The view `init` last bound (its draws are the ones `scenery` draws), or
/// usize::MAX once a scene gate has released it.
static mut BOUND_VIEW: usize = usize::MAX;
pub fn bound_view() -> usize {
    unsafe { BOUND_VIEW }
}
#[inline(never)]
#[optimize(size)]
#[cfg_attr(not(test), optimize(size))]
pub fn init(
    room: &Room,
    bank: usize,
    region: usize,
    scenery_packets: usize,
    coverage: CoverageView<'_>,
    has_spikes: bool,
) {
    crate::input::checkpoint_scratch();
    unsafe {
        BOUND_VIEW = region;
        // Binding a view retires its predecessor's prebuilt prefix. The
        // physical arena and each DMA page retain their original sizes.
        STREAM = packet_budget::stream(crate::world::particles::leased_quads(), LIGHT_RESERVE);
        EARLY_BACK = EARLY_UNKNOWN;
        TRIMMING = !CPU_VIEWS.contains(&(bank, region));
        TRIM_TRIAL = trim_policy::Trial::NEW;
        // The vignette words belong to the old view's draws: remake them all.
        #[cfg(feature = "hero-vignette")]
        {
            VIGNETTE_ON = false;
        }
        (&mut *(&raw mut BACK_PREFIX)).invalidate();
        BACK_PREBUILD_ALLOWED = false;
        (&mut *(&raw mut TILE_PREPARED)).invalidate();
        TILE_GENERATION = TILE_GENERATION.wrapping_add(1);
        TILE_ELIGIBILITY_DIRTY = false;
        TILE_CERTIFIED = [0; MAX_DRAWS / 32];
        let scene_changed = TEXTURE_COUNT == 0 || ACTIVE_BANK != bank;
        if scene_changed {
            animation_cache::init();
        }
        ACTIVE_BANK = bank;
        assert!(room.counts[1] <= MAX_TEXTURES);
        crate::boss_hooks::bind_bank(room, bank);
        DRAW_COUNT = room.counts[2];
        // Keep the entire section in range even when warm_step caches
        // only the first part of a large scene. Legacy rooms do not warm.
        let pool = room.pool_draw_bytes();
        assert!(pool.len() / 4 <= DrawWord::MAX as usize);
        POOL_RECORDS = pool.as_ptr().cast::<Draw>();
        assert!(DRAW_COUNT <= MAX_DRAWS);
        TEXTURE_COUNT = room.counts[1];
        // The cooker bounds every mandatory child, even if all source draws
        // are visible. Optional scissors can only spend the remaining capacity.
        EXTRA_ALLOWANCE = packet_budget::optional(scenery_packets, DYNAMIC_PACKET_RESERVE);
        SCENERY_ALLOWANCE = EXTRA_ALLOWANCE.saturating_sub(LIGHT_RESERVE);
        EXTRA_WORD_ALLOWANCE = WORD_CAP
            .checked_sub(MANDATORY_WORDS * scenery_packets + DYNAMIC_WORDS * DYNAMIC_PACKET_RESERVE)
            .expect("scenery word budget");
        SCENERY_WORD_ALLOWANCE = EXTRA_WORD_ALLOWANCE.saturating_sub(LIGHT_RESERVE * FAN_WORDS);
        #[cfg(feature = "buf-peaks")]
        {
            VIEW_SCENERY_PACKETS = scenery_packets;
        }
        if scene_changed {
            STREAMED = [0; MAX_TEXTURES / 32];
            BLACK_MASKS = [0; MAX_TEXTURES / 32];
            SOLID_TEXTURES = [0; MAX_TEXTURES / 32];
            ATTRIBUTES = crate::disc::scene_texture_records(bank);
            let (records, stream) = room.cover_tables();
            *covers() = CoverTables { records, stream };
        }
        if !FADE_CLUT_READY {
            // First room only; FIFO upload owns static bytes and precedes any
            // room packets. No per-frame transfer or DMA lifetime is added.
            gpu::draw_sync();
            psx_vram::upload_bytes(
                psx_vram::VramRect::new(FADE_CLUT_X, FADE_CLUT_Y, 16, 1),
                &FADE_CLUT,
            );
            psx_vram::upload_bytes(
                psx_vram::VramRect::new(FLASH_CLUT_X, FLASH_CLUT_Y, 16, 1),
                &FLASH_CLUT,
            );
            FADE_CLUT_READY = true;
            #[cfg(feature = "hero-light")]
            crate::hero_light::upload();
        }
        draw_visibility::begin_region();
        // Texture state first (it reads no draw), so a single pass over the
        // draws below can decode each one and file it everywhere it belongs.
        // Separate passes re-read every 48-byte draw from RAM each time; on a
        // view bind mid-fight that was most of render::init's cost.
        if scene_changed {
            for i in 0..room.counts[1] {
                if i & 31 == 0 {
                    crate::input::checkpoint_scratch();
                }
                let t = room.texture(i);
                let flags = attribute_of(i).flags;
                if !t.is_streamed() && flags & 1 != 0 {
                    BLACK_MASKS[i / 32] |= 1 << (i % 32);
                }
                // Flags are derived from the exact final atlas words before its
                // startup upload. Compact resident scenes keep no duplicate texels.
                if !t.is_streamed() && flags & 2 != 0 {
                    SOLID_TEXTURES[i / 32] |= 1 << (i % 32);
                }
                if t.is_streamed() {
                    STREAMED[i / 32] |= 1 << (i % 32);
                    templates()[i] = BoundTexture::ZERO;
                } else {
                    let page = crate::disc::scene_page_base(bank) + t.page as usize;
                    let (x, y) = hk_cache::residency::page_xy(page);
                    let tp = TexturePage::new(x, y, TextureDepth::Bit4);
                    templates()[i] = template(t, tp, t.u, t.v);
                }
            }
            POOL_COUNT = 0;
            WARM_NEXT = 0;
            if room.scene_resident() {
                let count = room.pool_draw_count().min(POOL_INFO_CAPACITY);
                if count > 0 {
                    assert!(POOL_RECORDS as usize & 3 == 0);
                    POOL_COUNT = count;
                    pool_info()[..count].fill(UNBOUND_DRAW);
                }
            }
        }
        PREFIX_TEXTURES.fill(0);
        BACK_PREBUILD_ALLOWED = true;
        // Bind shared immutable draw identities once per region. Sorting by
        // (front, draw) lets the frame collector visit latest sources first:
        // back draws fill TILE_DRAWS from the start, front ones from the end
        // (reversed below), and the two never meet (at most DRAW_COUNT).
        TILE_DRAW_COUNT = 0;
        let mut tile_fronts = 0;
        let certs = coverage.pool_map();
        // Immutable cover/axis tests belong to activation, not every rendered
        // frame. A rejected candidate still draws its original complete quad.
        OCCLUDER_DRAW_COUNT = 0;
        SOLID_CORE_DRAW_COUNT = 0;
        let mut passes = scenery_bounds::PassBounds::new(DRAW_COUNT);
        for i in 0..DRAW_COUNT {
            if i & 31 == 0 {
                crate::input::checkpoint_scratch();
            }
            let record = room.draw(i).as_ptr().cast::<Draw>();
            // Scene banks and their draw sections are word aligned.
            assert!(record as usize & 3 == 0);
            draw_records()[i] = ((record as usize - POOL_RECORDS as usize) >> 2) as DrawWord;
            let d = &*record;
            let texture = d.texture();
            let pool = room.draw_pool_index(i);
            let info = match pool {
                Some(p) if p < POOL_COUNT => {
                    let cached = pool_info()[p];
                    if cached == UNBOUND_DRAW {
                        let info = derive_draw(d);
                        pool_info()[p] = draw_memo::pack(info) as _;
                        info
                    } else {
                        draw_memo::unpack(cached as u8, d.front, &d.xy)
                    }
                }
                _ => derive_draw(d),
            };
            DRAW_COLORS[i] = scenery_color::command(
                u32::from(info) << 24, d.tint(), 128, 128 | if d.black == 1 { 256 } else { 0 },
            );
            let flags = DRAW_ENABLED | ((info >> 8) as u8 & STATIC_FLAGS);
            DRAW_FLAGS[i] = flags;
            let front = flags & FRONT != 0;
            passes.bind(i, front);
            if !front {
                passes.bind_depth(i, d.scale == crate::KNIGHT_SCALE);
            }
            let streamed = STREAMED[texture / 32] & (1 << (texture % 32)) != 0;
            if !front {
                PREFIX_TEXTURES[texture / 32] |= 1 << (texture % 32);
                if streamed {
                    BACK_PREBUILD_ALLOWED = false;
                }
            }
            if !streamed {
                if let Some(pool) = pool {
                    if let Some(&cert) = certs.get(pool) {
                        if cert != tile_coverage::NO_CERT {
                            assert!(TILE_DRAW_COUNT + tile_fronts < MAX_TILE_DRAWS);
                            if front {
                                tile_fronts += 1;
                                tile_draws()[MAX_TILE_DRAWS - tile_fronts] = (i as u16, cert);
                            } else {
                                tile_draws()[TILE_DRAW_COUNT] = (i as u16, cert);
                                TILE_DRAW_COUNT += 1;
                            }
                            TILE_CERTIFIED[i / 32] |= 1 << (i % 32);
                            // Saved tile rows also depend on foreground proofs
                            // outside the rectangular occluder candidate list.
                            PREFIX_TEXTURES[texture / 32] |= 1 << (texture % 32);
                        }
                    }
                }
            }
            if info & OCCLUDER_CANDIDATE != 0 {
                OCCLUDER_DRAWS[OCCLUDER_DRAW_COUNT] = i as u16;
                OCCLUDER_DRAW_COUNT += 1;
                // A prefix also depends on later foreground opacity proofs.
                // Any future template rebind must invalidate that saved work.
                PREFIX_TEXTURES[texture / 32] |= 1 << (texture % 32);
            } else if info & SOLID_CORE_CANDIDATE != 0 {
                OCCLUDER_DRAWS[MAX_DRAWS - 1 - SOLID_CORE_DRAW_COUNT] = i as u16;
                SOLID_CORE_DRAW_COUNT += 1;
            }
        }
        passes.finish_depth(has_spikes);
        PASS_BOUNDS = passes;
        // The front entries, in draw order, after the back ones.
        let tiles = tile_draws();
        tiles[MAX_TILE_DRAWS - tile_fronts..].reverse();
        tiles.copy_within(MAX_TILE_DRAWS - tile_fronts.., TILE_DRAW_COUNT);
        TILE_DRAW_COUNT += tile_fronts;
        bind_tile_groups(room, coverage);
    }
    reset_visibility();
    crate::input::checkpoint_scratch();
}
/// The flags a draw's record and its scene textures fix for the whole scene.
const STATIC_FLAGS: u8 =
    FRONT | LEGAL_EXTENT | BLACK_AVERAGE | SCISSOR_CANDIDATE | EMPTY_TEXTURE | SOLID_BLACK;
/// `derive_draw` bits above the static flags (shifted by 8).
const OCCLUDER_CANDIDATE: u16 = 1 << 14;
const SOLID_CORE_CANDIDATE: u16 = 1 << 15;
/// What `derive_draw` found for each draw of the scene's shared pool, kept
/// for the scene: views share pool draws, so a view bind after the first
/// derives only draws no earlier view of the scene had. Cleared on a scene
/// change. Most of a bind's time was this derivation.
// This is a memo only. Scene admission, record indexing and the active
// draw set retain their full sizes. Larger scenes derive the remaining
// draw records once per view bind, through the same path as legacy rooms.
// The frame renderer reads the bound records, never this warm-up table.
const RETAIL_DRAW_MEMO: usize = 512;
const POOL_INFO_CAPACITY: usize = if !cfg!(feature = "dev-ram-8m")
    && opaque_groups::GROUP_POOL_CAPACITY > RETAIL_DRAW_MEMO {
    RETAIL_DRAW_MEMO
} else {
    opaque_groups::GROUP_POOL_CAPACITY
};
#[path = "draw_memo.rs"]
mod draw_memo;
// Keep the developer build's existing high RAM ABI and full scene pool.
#[cfg(feature = "dev-ram-8m")]
dev_high!(POOL_INFO, "HK_POOL_INFO", [u16; POOL_INFO_CAPACITY], [0; POOL_INFO_CAPACITY], pool_info);
#[cfg(not(feature = "dev-ram-8m"))]
dev_high!(POOL_INFO, "HK_POOL_INFO", [u8; POOL_INFO_CAPACITY], [0; POOL_INFO_CAPACITY], pool_info);
// derive_draw returns immediately for EMPTY_TEXTURE before admitting
// SOLID_BLACK. No possible projection can set both flags in the upper byte.
#[cfg(feature = "dev-ram-8m")]
const UNBOUND_DRAW: u16 = u16::MAX;
#[cfg(not(feature = "dev-ram-8m"))]
const UNBOUND_DRAW: u8 = u8::MAX;
/// The bound scene's draw pool, which `warm_step` derives ahead of the views
/// that will use it, and how far it has got.
static mut POOL_RECORDS: *const Draw = core::ptr::null();
static mut POOL_COUNT: usize = 0;
static mut WARM_NEXT: usize = 0;
/// Derive up to `count` more draws of the bound scene's pool into the cache,
/// in the idle time a queued flip leaves, so that the first bind of a view
/// finds them (a view bind mid-fight used to derive every one of its draws in
/// the frame that needed them). Packets are unaffected: a draw derives the
/// same way here or in `init`.
pub fn warm_step(count: usize) {
    unsafe {
        let end = (WARM_NEXT + count).min(POOL_COUNT);
        while WARM_NEXT < end {
            let p = WARM_NEXT;
            WARM_NEXT += 1;
            if pool_info()[p] != UNBOUND_DRAW {
                continue;
            }
            let d = &*POOL_RECORDS.add(p);
            if d.texture() >= TEXTURE_COUNT {
                continue;
            }
            pool_info()[p] = draw_memo::pack(derive_draw(d)) as _;
        }
    }
}
/// A draw's bounds indices (low byte), static flags (bits 8..14) and its
/// occluder and solid-core admissions: everything `init` derives from the
/// record and the scene's texture state, none of it from the view.
#[inline(never)]
fn derive_draw(d: &Draw) -> u16 {
    unsafe {
        let texture = d.texture();
        let bounds = scenery_bounds::projection_key(&d.xy) as u16;
        let mut flags = u8::from(d.front != 0) * FRONT
            | u8::from(scenery_geometry::legal_extent_q8(&d.xy)) * LEGAL_EXTENT
            | u8::from(d.black == 1) * BLACK_AVERAGE;
        // SAFETY: init and warm_step only derive draws of the admitted scene.
        let cover = covers().get(texture);
        if cover[0] == 0 {
            return bounds | ((flags | EMPTY_TEXTURE) as u16) << 8;
        }
        let xy = &d.xy;
        let axis = bounds == scenery_bounds::AXIS as u16;
        if axis && cover[0] <= 4 {
            let uv = uv_rect(&templates()[texture]);
            let full = cover[0] == 1
                && cover[4] == 0
                && cover[5] == 0
                && cover[6] as u16 + 1 == uv.w
                && cover[7] as u16 + 1 == uv.h;
            if !full {
                flags |= SCISSOR_CANDIDATE;
            }
        }
        if SOLID_TEXTURES[texture / 32] & (1 << (texture % 32)) != 0 {
            flags |= SOLID_BLACK;
        }
        let mut info = bounds | (flags as u16) << 8;
        if flags & FRONT != 0
            && (flags & SOLID_BLACK != 0 || attribute_of(texture).opaque_core[2] != 0)
            && occluder_admission::possible(&d.xy, OCCLUDER_MIN_AREA)
        {
            info |= OCCLUDER_CANDIDATE;
        }
        if flags & (FRONT | SOLID_BLACK) == SOLID_BLACK && !axis {
            // Optimization admission only: smaller/unproven geometry still
            // renders normally. Full opacity remains a live per-frame test.
            let extent = |max: i32, min: i32, limit: i32| {
                psx_math::Wide::of(max).sub_w(psx_math::Wide::of(min)).plus(255).sar(8).min(psx_math::Wide::of(limit)).low()
            };
            let w = extent(*xy.iter().step_by(2).max().unwrap(), *xy.iter().step_by(2).min().unwrap(), 320);
            let h = extent(*xy.iter().skip(1).step_by(2).max().unwrap(), *xy.iter().skip(1).step_by(2).min().unwrap(), 240);
            if w * h >= 8192 {
                info |= SOLID_CORE_CANDIDATE;
            }
        }
        info
    }
}
/// Groups are valid only when every original member is in this region. The
/// bounded table adds optional proofs; omitted groups retain normal rendering.
fn bind_tile_groups(room: &Room, coverage: CoverageView<'_>) {
    unsafe {
        TILE_GROUP_COUNT = 0;
        // One inverse map replaces repeated group×member×draw searches at
        // region activation. Duplicate pool references preserve the first local
        // occurrence, exactly matching the original membership resolver.
        const _: () = assert!(opaque_groups::GROUP_POOL_CAPACITY <= 4096);
        let mut pool_to_local = [u16::MAX; opaque_groups::GROUP_POOL_CAPACITY];
        for i in 0..DRAW_COUNT {
            if i & 31 == 0 {
                crate::input::checkpoint_scratch();
            }
            if let Some(pool) = room.draw_pool_index(i) {
                if let Some(slot) = pool_to_local.get_mut(pool) {
                    if *slot == u16::MAX {
                        *slot = i as u16;
                    }
                }
            }
        }
        for group in coverage.groups() {
            crate::input::checkpoint_scratch();
            let Some(local) = opaque_groups::resolve_indexed(group, &pool_to_local) else {
                continue;
            };
            let members = local.members.iter().copied().take_while(|&i| i != u16::MAX);
            if !members.clone().all(|i| {
                let texture = draw_record(i as usize).texture();
                DRAW_FLAGS[i as usize] & (FRONT | SOLID_BLACK | BLACK_AVERAGE)
                    == (FRONT | SOLID_BLACK | BLACK_AVERAGE)
                    && STREAMED[texture / 32] & (1 << (texture % 32)) == 0
            }) {
                continue;
            }
            if TILE_GROUP_COUNT == MAX_TILE_GROUPS {
                break;
            }
            for i in members {
                let i = i as usize;
                let texture = draw_record(i).texture();
                TILE_CERTIFIED[i / 32] |= 1 << (i % 32);
                PREFIX_TEXTURES[texture / 32] |= 1 << (texture % 32);
            }
            TILE_GROUPS[TILE_GROUP_COUNT] = local;
            TILE_GROUP_COUNT += 1;
        }
    }
}

/// Every later opaque rectangle of this frame: whole quads of solid black
/// textures and nonzero STP-clear cores of any texture, at full opacity. Draw order is
/// every back draw in index order, then every front draw.
#[inline(never)]
fn collect_occluders(camera: (i32, i32)) {
    unsafe {
        let scratch = occlusion_scratch::base();
        let occluders = &mut *Scratch::occluders(scratch);
        occluders.clear();
        for candidate in 0..OCCLUDER_DRAW_COUNT {
            if candidate & 31 == 0 {
                crate::input::checkpoint_scratch();
            }
            let i = OCCLUDER_DRAWS[candidate] as usize;
            let d = draw_record(i);
            // Admission proved nonempty art with an opaque core.
            // Gameplay may still hide or fade it, so check the live state.
            if DRAW_FLAGS[i] & DRAW_ENABLED == 0 || OPACITIES[i] != 128 {
                continue;
            }
            let solid = DRAW_FLAGS[i] & SOLID_BLACK != 0;
            let core = attribute_of(d.texture()).opaque_core;
            if !solid && core[2] == 0 {
                continue;
            }
            let cx = psx_math::int32::mul_shr_i32(camera.0 >> 8, d.scale as i32, 12);
            let cy = psx_math::int32::mul_shr_i32(camera.1 >> 8, d.scale as i32, 12);
            let v: [(i32, i32); 4] = core::array::from_fn(|k| {
                (
                    160 + ((d.xy[k * 2] - cx) >> 8),
                    120 - ((d.xy[k * 2 + 1] - cy) >> 8),
                )
            });
            if v[0].1 != v[1].1 || v[0].0 != v[2].0 || v[1].0 != v[3].0 || v[2].1 != v[3].1 {
                continue;
            }
            let bw = (v[0].0.max(v[1].0).min(320) - v[0].0.min(v[1].0).max(0)).max(0);
            let bh = (v[0].1.max(v[2].1).min(240) - v[0].1.min(v[2].1).max(0)).max(0);
            if bw * bh < OCCLUDER_MIN_AREA * 2 {
                continue;
            }
            if !(DRAW_FLAGS[i] & LEGAL_EXTENT != 0 || scenery_geometry::legal(&v)) {
                continue;
            }
            let xy = v.map(|p| (p.0 as i16, p.1 as i16));
            let rect = if solid {
                let l = xy[0].0.min(xy[1].0).max(0);
                let r = xy[0].0.max(xy[1].0).min(320);
                let t = xy[0].1.min(xy[2].1).max(0);
                let b = xy[0].1.max(xy[2].1).min(240);
                if !(l < r && t < b) {
                    continue;
                }
                [l, t, r, b]
            } else {
                let uv = uv_rect(&templates()[d.texture()]);
                match (&mut *(&raw mut CORE_MAP_CACHE)).map(xy, uv.w, uv.h, core) {
                    Some(r) => r,
                    None => continue,
                }
            };
            let area = rect_area(&rect);
            if area < OCCLUDER_MIN_AREA {
                continue;
            }
            // Keep the largest rectangles: replace the smallest when full.
            let slot = if occluders.len() < MAX_OCCLUDERS {
                occluders.len()
            } else {
                let (k, smallest) = occluders
                    .as_slice()
                    .iter()
                    .enumerate()
                    .map(|(k, o)| (k, rect_area(&o.rect)))
                    .min_by_key(|&(_, a)| a)
                    .unwrap();
                if smallest >= area {
                    continue;
                }
                k
            };
            occluders.set(
                slot,
                Occluder {
                    front: DRAW_FLAGS[i] & FRONT != 0,
                    draw: i as u16,
                    rect,
                },
            );
        }
        collect_solid_core(camera, occluders);
        let union = &mut *Scratch::union(scratch);
        *union = [i16::MAX, i16::MAX, i16::MIN, i16::MIN];
        for o in occluders.as_slice() {
            *union = [
                union[0].min(o.rect[0]),
                union[1].min(o.rect[1]),
                union[2].max(o.rect[2]),
                union[3].max(o.rect[3]),
            ];
        }
    }
}
/// Add one conservative interior of a later opaque back mask. Source-order
/// tests in both occlusion paths restrict it to earlier back draws. Existing
/// foreground occluders keep their slots. No rendering geometry is altered.
#[inline(never)]
fn collect_solid_core(camera: (i32, i32), occluders: &mut Occluders) {
    unsafe {
        if occluders.len() == MAX_OCCLUDERS || SOLID_CORE_DRAW_COUNT == 0 {
            return;
        }
        let cache = &mut *(&raw mut SOLID_CORE_CACHE);
        let mut best = None;
        let mut score = OCCLUDER_MIN_AREA - 1;
        for candidate in 0..SOLID_CORE_DRAW_COUNT {
            let i = OCCLUDER_DRAWS[MAX_DRAWS - 1 - candidate] as usize;
            let d = draw_record(i);
            if DRAW_FLAGS[i] & DRAW_ENABLED == 0 || OPACITIES[i] != 128 {
                continue;
            }
            let cx = psx_math::int32::mul_shr_i32(camera.0 >> 8, d.scale as i32, 12);
            let cy = psx_math::int32::mul_shr_i32(camera.1 >> 8, d.scale as i32, 12);
            let v = core::array::from_fn::<_, 4, _>(|k| {
                (
                    160 + ((d.xy[k * 2] - cx) >> 8),
                    120 - ((d.xy[k * 2 + 1] - cy) >> 8),
                )
            });
            let l = v.iter().map(|p| p.0).min().unwrap().max(0);
            let r = v.iter().map(|p| p.0).max().unwrap().min(320);
            let t = v.iter().map(|p| p.1).min().unwrap().max(0);
            let b = v.iter().map(|p| p.1).max().unwrap().min(240);
            if l >= r || t >= b || (r - l) * (b - t) < 8192 {
                continue;
            }
            // This is exactly the original packet path. Oversized repair quads
            // remain untouched; there is no subdivision cost in this collector.
            if !(DRAW_FLAGS[i] & LEGAL_EXTENT != 0 || scenery_geometry::legal(&v)) {
                continue;
            }
            if let Some(rect) = cache.map(v.map(|(x, y)| (x as i16, y as i16))) {
                let area = rect_area(&rect);
                if area > score {
                    score = area;
                    best = Some((i, rect));
                }
            }
        }
        if let Some((i, rect)) = best {
            occluders.set(
                occluders.len(),
                Occluder {
                    front: false,
                    draw: i as u16,
                    rect,
                },
            );
            HK_SOLID_CORE_OCCLUDERS = HK_SOLID_CORE_OCCLUDERS.wrapping_add(1);
        }
        let (hits, misses) = cache.stats();
        HK_SOLID_CORE_CACHE_HITS = hits;
        HK_SOLID_CORE_CACHE_MISSES = misses;
    }
}
/// Translate host-certified masks; the grid owns no GPU or DMA references.
#[inline(never)]
fn collect_tile_coverage(camera: (i32, i32), coverage: CoverageView<'_>) {
    unsafe {
        let grid = &mut *Scratch::tile_owners(occlusion_scratch::base());
        let certs = coverage.tile_certs();
        let bits = coverage.tile_bits();
        let group_certs = coverage.group_certs();
        let group_bits = coverage.group_bits();
        TILE_MAX_RANK = 0;
        let (mut candidates, mut lookups, mut tiles) = (0u32, 0u32, 0u32);
        for candidate in (0..TILE_DRAW_COUNT).rev() {
            if candidate & 31 == 0 {
                crate::input::checkpoint_scratch();
            }
            let (draw, cert) = tile_draws()[candidate];
            let i = draw as usize;
            let d = draw_record(i);
            // A draw the pass skips (no visible texel, or a cover not read yet) must
            // not claim tiles: what it would hide is then simply never drawn.
            if DRAW_FLAGS[i] & (DRAW_ENABLED | EMPTY_TEXTURE) != DRAW_ENABLED || OPACITIES[i] != 128 {
                continue;
            }
            let cx = psx_math::int32::mul_shr_i32(camera.0 >> 8, d.scale as i32, 12);
            let cy = psx_math::int32::mul_shr_i32(camera.1 >> 8, d.scale as i32, 12);
            let origin = (160 + ((d.xy[0] - cx) >> 8), 120 - ((d.xy[1] - cy) >> 8));
            if !tile_coverage::intersects(certs, cert, origin) {
                continue;
            }
            // Cropped certificate bounds lie inside every phase's source
            // AABB. Its tile preflight proves viewport overlap, satisfying
            // LEGAL_EXTENT's absolute-coordinate and triangle-edge contract.
            if DRAW_FLAGS[i] & LEGAL_EXTENT == 0 {
                let v = core::array::from_fn::<_, 4, _>(|k| {
                    (
                        160 + ((d.xy[k * 2] - cx) >> 8),
                        120 - ((d.xy[k * 2 + 1] - cy) >> 8),
                    )
                });
                if !scenery_geometry::legal(&v) {
                    continue;
                }
            }
            let rank = tile_coverage::rank(i, DRAW_FLAGS[i] & FRONT != 0);
            candidates += 1;
            let (added, reads) = tile_coverage::claim(certs, bits, cert, origin, rank, grid);
            if added != 0 && TILE_MAX_RANK == 0 {
                TILE_MAX_RANK = rank;
            }
            tiles += added;
            lookups += reads;
        }
        // Joint seam coverage remains valid only until its earliest member.
        // Upgrade earlier owners without displacing any later single proof.
        for group in &TILE_GROUPS[..TILE_GROUP_COUNT] {
            crate::input::checkpoint_scratch();
            let first = draw_record(group.members[0] as usize);
            let cx = psx_math::int32::mul_shr_i32(camera.0 >> 8, first.scale as i32, 12);
            let cy = psx_math::int32::mul_shr_i32(camera.1 >> 8, first.scale as i32, 12);
            let origin = (
                160 + ((first.xy[0] - cx) >> 8),
                120 - ((first.xy[1] - cy) >> 8),
            );
            if !opaque_groups::intersects(group_certs, group.certificate, origin) {
                continue;
            }
            let mut guard = opaque_groups::Guard::new();
            for i in group.members.iter().copied().take_while(|&i| i != u16::MAX) {
                let i = i as usize;
                let d = draw_record(i);
                let eligible = DRAW_FLAGS[i] & (DRAW_ENABLED | FRONT | SOLID_BLACK | BLACK_AVERAGE)
                    == (DRAW_ENABLED | FRONT | SOLID_BLACK | BLACK_AVERAGE)
                    && DRAW_FLAGS[i] & EMPTY_TEXTURE == 0
                    && OPACITIES[i] == 128
                    && d.scale == first.scale
                    && STREAMED[d.texture() / 32] & (1 << (d.texture() % 32)) == 0;
                let v = core::array::from_fn(|k| {
                    (
                        160 + ((d.xy[k * 2] - cx) >> 8),
                        120 - ((d.xy[k * 2 + 1] - cy) >> 8),
                    )
                });
                guard.push(tile_coverage::rank(i, true), d.scale, eligible, &v);
            }
            if let Some((origin, rank)) = guard.finish() {
                let (added, reads) = opaque_groups::claim(
                    group_certs,
                    group_bits,
                    group.certificate,
                    origin,
                    rank,
                    grid,
                );
                if added != 0 {
                    TILE_MAX_RANK = TILE_MAX_RANK.max(rank);
                }
                candidates += 1;
                tiles += added;
                lookups += reads;
            }
        }
        tile_events_buf()
            .build(grid, &mut *Scratch::tile_rows(occlusion_scratch::base()));
        HK_TILE_COVERAGE_CANDIDATES = HK_TILE_COVERAGE_CANDIDATES.wrapping_add(candidates);
        HK_TILE_COVERAGE_LOOKUPS = HK_TILE_COVERAGE_LOOKUPS.wrapping_add(lookups);
        HK_TILE_COVERAGE_TILES = HK_TILE_COVERAGE_TILES.wrapping_add(tiles);
    }
}
/// Called after both scenery passes and all current frame packet emission.
/// Only CPU scratch/events change; prior DMA packets and VRAM remain untouched.
/// Any later certified eligibility change or camera change rejects this result.
#[inline(never)]
pub fn prepare_tile_coverage(camera: (i32, i32), coverage: CoverageView<'_>) {
    unsafe {
        if (&*(&raw const TILE_PREPARED)).matches(camera, TILE_GENERATION) {
            return;
        }
        let scratch = occlusion_scratch::base();
        // Switch the exclusive workspace to owner collection; claim requires0.
        Scratch::initialize_owners_at(scratch);
        collect_tile_coverage(camera, coverage);
        // Events and rows now own all coverage information. No owner reference
        // survives the collector; reinitialize the overlaid drawing workspace.
        Scratch::initialize_draw_at(scratch);
        (&mut *(&raw mut TILE_PREPARED)).save(
            camera,
            TILE_GENERATION,
            &*Scratch::tile_rows(scratch),
            TILE_MAX_RANK,
        );
        HK_TILE_PREPARES = HK_TILE_PREPARES.wrapping_add(1);
    }
}
/// Prepare CPU packet words only after the previous final DMA has drained.
/// Main supplies the next framebuffer and final visual state, once per new
/// simulation clock while its presentation is queued. A replacement discards
/// the old prefix before touching tile Events. No GP0 commands are issued.
#[inline(never)]
pub fn prepare_back_prefix(camera: (i32, i32), framebuffer_y: u16, coverage: CoverageView<'_>) {
    let camera = scenery_camera(camera);
    if !crate::presentation::queued() || !psx_rt::present::is_flip_pending() {
        return;
    }
    unsafe {
        let prefix = &mut *(&raw mut BACK_PREFIX);
        if prefix.next == DRAW_COUNT
            && prefix.matches(camera, framebuffer_y)
            && draw_visibility::matches_snapshot(prefix.state())
        {
            return;
        }
        prefix.invalidate();
        prepare_tile_coverage(camera, coverage);
        if !BACK_PREBUILD_ALLOWED || !psx_rt::present::is_flip_pending() {
            return;
        }
        let Some(count) = draw_visibility::sparse_snapshot(prefix.state_mut()) else {
            return;
        };
        // The final list has drained (presentation::queued), so packet RAM is free to reuse.
        // Animation uploads/completion still belong to the post-flip begin.
        collect_occluders(camera);
        restore_tile_coverage(camera);
        if !psx_rt::present::is_flip_pending() {
            return;
        }
        USED = 0;
        EXTRA_USED = 0;
        EXTRA_WORDS = 0;
        NEXT = STREAM.words;
        CHUNK_COUNT = 0;
        first_page(OWN_PAGES);
        FRAMEBUFFER_Y = framebuffer_y;
        let started = psx_io::timers::counter(psx_io::timers::Timer::Timer1);
        PREBUILDING = true;
        let (emitted, next) = scenery_range(camera, Layer::Back, 0, true);
        PREBUILDING = false;
        let scratch = occlusion_scratch::base();
        (&mut *(&raw mut PREFIX_OCCLUDERS)).save(
            (&*Scratch::occluders(scratch)).as_slice(),
            &*Scratch::union(scratch),
        );
        prefix.save(
            camera,
            framebuffer_y,
            count,
            next,
            USED,
            NEXT,
            EXTRA_USED,
            EXTRA_WORDS,
            emitted,
            TILE_MAX_RANK,
            &*Scratch::tile_rows(occlusion_scratch::base()),
        );
        HK_BACK_PREBUILDS = HK_BACK_PREBUILDS.wrapping_add(1);
        HK_BACK_PREBUILD_LINES = HK_BACK_PREBUILD_LINES.wrapping_add(
            psx_io::timers::counter(psx_io::timers::Timer::Timer1).wrapping_sub(started) as u32,
        );
    }
}
#[inline]
fn tile_eligibility_changed(draw: usize) {
    unsafe {
        if TILE_CERTIFIED[draw / 32] & (1 << (draw % 32)) != 0 {
            TILE_ELIGIBILITY_DIRTY = true;
            TILE_GENERATION = TILE_GENERATION.wrapping_add(1);
            (&mut *(&raw mut TILE_PREPARED)).invalidate();
        }
    }
}
/// Stage tile scissors after the existing exact alpha/core/occlusion pieces.
/// The output scratch is disjoint. Failed bounds or budget checks retain input.
#[inline(never)]
fn tile_visibility(input: &Pieces, out: &mut Pieces, rank: u16, core_packets: usize) -> i32 {
    unsafe {
        if rank >= TILE_MAX_RANK || input.len() == 0 {
            return 0;
        }
        let before = input.as_slice().iter().map(rect_area).sum::<i32>();
        if before < occlusion::MIN_SAVED_PIXELS {
            return 0;
        }
        let rows = &*Scratch::tile_rows(occlusion_scratch::base());
        if !occlusion::tile_runs::any_hidden(input.as_slice(), rows) {
            return 0;
        }
        if !occlusion::tile_runs::visible_runs_rows(input.as_slice(), rows, out) {
            HK_TILE_FALLBACKS = HK_TILE_FALLBACKS.wrapping_add(1);
            return 0;
        }
        let removed = before - out.as_slice().iter().map(rect_area).sum::<i32>();
        if removed < occlusion::MIN_SAVED_PIXELS {
            return 0;
        }
        let extra = (out.len() + core_packets).saturating_sub(1);
        if extra > SCENERY_ALLOWANCE.saturating_sub(EXTRA_USED) {
            HK_TILE_FALLBACKS = HK_TILE_FALLBACKS.wrapping_add(1);
            return 0;
        }
        HK_TILE_OCCLUSION_QUADS = HK_TILE_OCCLUSION_QUADS.wrapping_add(1);
        HK_TILE_SAVED_PIXELS = HK_TILE_SAVED_PIXELS.wrapping_add(removed as u32);
        removed
    }
}
const fn bound_material(clut: u16, tpage: u16) -> gpu::material::TextureMaterial {
    gpu::material::TextureMaterial::blended(
        clut,
        tpage,
        (128, 128, 128),
        gpu::material::BlendMode::Add,
    )
}
const BOUND_COMMAND: u32 = bound_material(0, 0).flat_textured_polygon_header(true);
const _: () = assert!(bound_material(0, 0).texture_page_word() != 0);

fn template(t: Texture, tp: TexturePage, u: u16, v: u16) -> BoundTexture {
    let palette = crate::disc::scene_palette_base(unsafe { ACTIVE_BANK }) + t.palette as usize;
    let (x, y) = hk_cache::residency::clut_xy(
        palette / hk_cache::residency::CLUTS,
        palette % hk_cache::residency::CLUTS,
    );
    let cl = Clut::new(x, y);
    let uv = [
        (u as u8, v as u8),
        ((u + t.width - 1) as u8, v as u8),
        (u as u8, (v + t.height - 1) as u8),
        ((u + t.width - 1) as u8, (v + t.height - 1) as u8),
    ];
    BoundTexture::from_rect(&QuadTextured::with_material(
        [(0, 0); 4],
        uv,
        bound_material(cl.uv_word(), tp.uv_word(0)),
    ))
}
/// Supply all animation textures this frame will reference (Knight + nail).
/// Prepare before framebuffer clear; texture uploads never follow draw packets.
// Never inlined: `main` is one 611-line function whose generated code sits
// against the 128 KB a MIPS PC16 branch reaches, and absorbing a body this
// size pushes a branch out of range. The assembler reports only "out of
// range PC16 fixup" when that happens, naming nothing.
#[inline(never)]
pub fn begin(room: &Room, animation_ids: &[u16], framebuffer_y: u16) -> hk_cache::Stats {
    begin_frame(framebuffer_y);
    bind_animation(room, animation_ids, false)
}
/// The packet half of `begin`: the frame's packet pool and occlusion workspace.
/// Prior-frame references have ended; DMA only owns ARENA.
#[inline(never)]
pub fn begin_frame(framebuffer_y: u16) {
    unsafe {
        // The exact trimming below (occluder holes, tile runs, alpha scissors, flat cores)
        // saves GPU pixels and spends CPU cycles. `trim_policy` measures which way the bound
        // view is faster; the picture is the same.
        let trial = &mut *(&raw mut TRIM_TRIAL);
        let trim = trial.next(TRIMMING, crate::presentation::HK_FRAME_VBLANKS);
        if trim != TRIMMING {
            TRIMMING = trim;
            if trial.settled() {
                remember_cpu_view(!trim);
            }
        }
        // Measurement builds only (docs/REPIN-LOG.md): pin the policy to one state.
        #[cfg(feature = "trim-force-on")]
        {
            TRIMMING = true;
        }
        #[cfg(feature = "trim-force-off")]
        {
            TRIMMING = false;
        }
        CPU_BOUND = !TRIMMING;
        Scratch::initialize_at(occlusion_scratch::base());
        USED = 0;
        NEXT = STREAM.words;
        CHUNK_COUNT = 0;
        // A panel up in the last frame is most likely up in this one: then its packets stay its own.
        first_page(if crate::dialogue::pages_free() { OWN_PAGES + LENT_PAGES } else { OWN_PAGES });
        EXTRA_USED = 0;
        EXTRA_WORDS = 0;
        FRAMEBUFFER_Y = framebuffer_y;
    }
}
/// Whether the back pass may be built and kicked before this frame's
/// animation working set is bound (see frame::render): no back draw streams
/// through the animation cache, and no frame of the view's room binds a
/// texture the back pass, its occluders or its tile proofs read, so the
/// rebinding below cannot change one of its packets. Worked out after an
/// activation by scanning every frame of the room, a slice per asking frame
/// (the whole scan in one frame cost about as much as the rest of an activation
/// and pushed a boss-fight frame past two vblanks). Only a frame after a
/// GPU-bound one asks, so the slice spends the CPU time the last frame left
/// idle: its GPU tail less EARLY_SCAN_MARGIN lines. Until the scan ends the
/// answer is "not early", which draws the same packets. Remembered per view
/// for the scene, so crossing back and forth between views pays once.
static mut EARLY_BACK: u8 = EARLY_UNKNOWN;
static mut CPU_BOUND: bool = false;
/// Whether the bound view's scenery is trimmed, and the readings that decide it.
static mut TRIMMING: bool = true;
static mut TRIM_TRIAL: trim_policy::Trial = trim_policy::Trial::NEW;
/// Views (bank, view) found faster without trimming, so they start without it
/// when they are bound again instead of paying a trial to find out.
static mut CPU_VIEWS: [(usize, usize); 8] = [(usize::MAX, 0); 8];
static mut CPU_VIEW_NEXT: usize = 0;
#[inline(never)]
fn remember_cpu_view(cpu: bool) {
    unsafe {
        let key = (ACTIVE_BANK, BOUND_VIEW);
        if cpu {
            if !CPU_VIEWS.contains(&key) {
                CPU_VIEWS[CPU_VIEW_NEXT] = key;
                CPU_VIEW_NEXT = (CPU_VIEW_NEXT + 1) % CPU_VIEWS.len();
            }
        } else {
            for v in CPU_VIEWS.iter_mut() {
                if *v == key {
                    *v = (usize::MAX, 0);
                }
            }
        }
    }
}
const EARLY_UNKNOWN: u8 = 0;
const EARLY_NO: u8 = 1;
const EARLY_YES: u8 = 2;
static mut EARLY_VIEWS: [(usize, usize, u8); 8] = [(usize::MAX, 0, EARLY_UNKNOWN); 8];
static mut EARLY_NEXT: usize = 0;
const EARLY_SCAN_MARGIN: u32 = 24;
/// The scan in progress: its view key and the next room frame to look at.
static mut EARLY_SCAN: (usize, usize, usize) = (usize::MAX, usize::MAX, 0);
#[inline(never)]
fn early_back_allowed(room: &Room) -> bool {
    unsafe {
        if EARLY_BACK == EARLY_UNKNOWN {
            let key = (ACTIVE_BANK, BOUND_VIEW);
            if let Some(e) = EARLY_VIEWS.iter().find(|e| (e.0, e.1) == key) {
                EARLY_BACK = e.2;
            } else {
                if (EARLY_SCAN.0, EARLY_SCAN.1) != key {
                    EARLY_SCAN = (key.0, key.1, 0);
                }
                let budget = HK_FRAME_FLIP_LINES
                    .saturating_sub(HK_FRAME_LAST_KICK_LINES)
                    .saturating_sub(EARLY_SCAN_MARGIN)
                    .max(8);
                let started = frame_lines();
                let mut end = EARLY_SCAN.2;
                let mut conflict = !BACK_PREBUILD_ALLOWED;
                while !conflict && end < room.counts[3] {
                    let f = end;
                    end += 1;
                    if f & 31 == 0 {
                        crate::input::checkpoint_scratch();
                    }
                    conflict = frame_conflicts(room, f);
                    if conflict {
                        break;
                    }
                    if f & 15 == 15 && frame_lines().wrapping_sub(started) >= budget {
                        break;
                    }
                }
                EARLY_SCAN.2 = end;
                if !conflict && end < room.counts[3] {
                    return false;
                }
                let value = if conflict { EARLY_NO } else { EARLY_YES };
                EARLY_VIEWS[EARLY_NEXT] = (key.0, key.1, value);
                EARLY_NEXT = (EARLY_NEXT + 1) % EARLY_VIEWS.len();
                EARLY_SCAN = (usize::MAX, usize::MAX, 0);
                EARLY_BACK = value;
            }
        }
        EARLY_BACK == EARLY_YES
    }
}
#[no_mangle]
pub static mut HK_EARLY_BACK_CONFLICTS: u32 = 0;
#[no_mangle]
pub static mut HK_EARLY_BACK_FRAMES: u32 = 0;
/// Only worth it while the GPU is the bottleneck: the uploads may have to
/// wait for the early back pass's DMA, which costs a CPU-bound frame time. The
/// last frame's GPU tail (its flip was queued this many lines after its final
/// CPU kick) says which; either order emits the same packets.
const EARLY_BACK_TAIL_LINES: u32 = 40;
/// Whether binding frame `f` of `room` could rebind a texture the back
/// pass, its occluders or its tile proofs read.
fn frame_conflicts(room: &Room, f: usize) -> bool {
    let base = u32_at(room.frame(f), 0) as usize;
    if base >= room.counts[1] {
        return true;
    }
    let (base, cols, rows) = room.frame_grid(f);
    unsafe {
        (base..base + cols * rows)
            .any(|id| id >= MAX_TEXTURES || PREFIX_TEXTURES[id / 32] & (1 << (id % 32)) != 0)
    }
}
/// The early-back test for one frame drawn from another view's room (an NPC
/// the camera shows from a view other than the Knight's): the view scan in
/// `early_back_allowed` covers only the bound view's frames, so a frame from
/// elsewhere is checked as it is drawn. A few tiles, so every frame can ask.
pub fn early_back_frame(room: &Room, f: usize) -> bool {
    !frame_conflicts(room, f)
}
pub fn early_back(room: &Room) -> bool {
    unsafe {
        HK_FRAME_FLIP_LINES > HK_FRAME_LAST_KICK_LINES
            && HK_FRAME_FLIP_LINES - HK_FRAME_LAST_KICK_LINES >= EARLY_BACK_TAIL_LINES
            && early_back_allowed(room)
    }
}
/// Wait until the GPU DMA channel has taken every kicked packet, so the CPU
/// may write GP0 directly (animation uploads) without interleaving with it.
#[inline(never)]
pub fn wait_dma_idle() {
    while dma_pending() {
        crate::input::checkpoint_scratch();
    }
}
/// The animation half of `begin`: upload missing frames and point their
/// templates at the cache slots. After an early back pass the uploads wait for
/// its DMA to finish (animation_cache::prepare) and land before every packet
/// that samples them.
#[inline(never)]
pub fn bind_animation(room: &Room, animation_ids: &[u16], early: bool) -> hk_cache::Stats {
    // A scene's stream tail has just landed: frames cached from its empty gap are blank, so start over.
    #[cfg(not(test))]
    if crate::disc::tail_flush() {
        animation_cache::init();
    }
    let stats = animation_cache::prepare(room, animation_ids);
    unsafe {
        for &id in animation_ids {
            // Shade keys have no room texture or template; they are drawn
            // through resident_quad with the slot UV from animation_uv.
            if id >= crate::shade::KEY_BASE {
                continue;
            }
            // Future callers must not rebind any template referenced by a
            // retained BACK prefix or its foreground occluders, even if a
            // nonstreamed ID is supplied.
            if PREFIX_TEXTURES[id as usize / 32] & (1 << (id as usize % 32)) != 0 {
                (&mut *(&raw mut BACK_PREFIX)).invalidate();
                // An early back pass would already have drawn with the old
                // template. EARLY_BACK rules this out; the count proves it.
                if early {
                    HK_EARLY_BACK_CONFLICTS = HK_EARLY_BACK_CONFLICTS.wrapping_add(1);
                }
            }
            let t = room.texture(id as usize);
            let slot = animation_cache::slot(id);
            let (u, v) = animation_cache::uv(slot);
            let (px, py) = animation_cache::page(slot);
            templates()[id as usize] = template(t, TexturePage::new(px, py, TextureDepth::Bit4), u, v);
        }
    }
    stats
}
/// Every animation key one frame needs. A frame too large for one 64x64 slot
/// binds a rectangle of them, so it contributes one key per tile.
pub fn append_frame_keys(room: &Room, frame: usize, needed: &mut [u16], len: &mut usize) {
    let (base, cols, rows) = room.frame_grid(frame);
    for tile in 0..(cols * rows).min(needed.len() - *len) {
        needed[*len] = (base + tile) as u16;
        *len += 1;
    }
}
/// The slot UV of a prepared animation key, for art with no room template.
pub fn animation_uv(id: u16) -> (u8, u8) {
    let (u, v) = animation_cache::uv(animation_cache::slot(id));
    (u as u8, v as u8)
}
/// The texture page word that goes with `animation_uv`. The slots span two
/// VRAM regions, so this is not the same page for every key.
pub fn animation_tpage_word(id: u16) -> u16 {
    let (x, y) = animation_cache::page(animation_cache::slot(id));
    TexturePage::new(x, y, TextureDepth::Bit4).uv_word(0)
}
pub fn finish_gpu_frame() {
    // Main has already observed DMA idle and the flip landed: the frame's walks have ended
    // before any packet or texture-cache storage is reused.
    animation_cache::complete();
}
pub fn dma_pending() -> bool {
    psx_io::dma::is_busy(psx_io::dma::Channel::Gpu)
}
pub const SOURCE_ALPHA_COVERAGE: u8 = 1;
#[no_mangle]
pub static mut HK_DYNAMIC_HIDDEN_QUADS: u32 = 0;
/// Whether a scene texture streams through the animation cache, rather than
/// sitting in the scene's texture pages.
pub fn streamed(id: usize) -> bool {
    unsafe { STREAMED[id / 32] & (1 << (id % 32)) != 0 }
}
pub fn texture(id: usize, verts: [(i16, i16); 4], tint: (u8, u8, u8)) {
    texture_material_alpha(id, verts, tint, 0);
}
/// The hit flash over an actor frame already drawn with `texture`: the same
/// quad through the white silhouette CLUT, Add-blended and modulated by `tint`.
/// It is optional, so it only spends packets the view's scissor allowance has
/// left; without them the flash is skipped and counted, never asserted.
pub fn texture_flash(id: usize, verts: [(i16, i16); 4], tint: (u8, u8, u8)) {
    unsafe {
        assert!(id < TEXTURE_COUNT);
        if EXTRA_USED >= EXTRA_ALLOWANCE
            || USED + 1 >= STREAM.nodes
            || EXTRA_WORDS + PLAIN_WORDS > EXTRA_WORD_ALLOWANCE
        {
            HK_FLASH_SKIPPED = HK_FLASH_SKIPPED.wrapping_add(1);
            return;
        }
        if occlusion_scratch::dynamic_hidden(
            verts,
            (&*Scratch::occluders(occlusion_scratch::base())).as_slice(),
        ) {
            return;
        }
        if STREAMED[id / 32] & (1 << (id % 32)) != 0 {
            animation_cache::slot(id as u16);
        }
        let mut words = quad_words(&templates()[id].expand(), verts, tint, None, 128);
        // Semi-transparent command bit, the silhouette CLUT, ABR 1 (B+F).
        words[0] |= 1 << 25;
        words[2] = (words[2] & 0xffff)
            | ((Clut::new(FLASH_CLUT_X, FLASH_CLUT_Y).uv_word() as u32) << 16);
        words[4] = (words[4] & !(3 << 21)) | (1 << 21);
        push_plain(words);
        EXTRA_USED += 1;
        EXTRA_WORDS += PLAIN_WORDS;
        HK_FLASH_QUADS = HK_FLASH_QUADS.wrapping_add(1);
    }
}
/// The CLUT word of palette `palette` of the active scene bank: what `template` computes for a texture's own palette. The boss
/// bank's chunk textures carry its shared palettes into the scene's CLUTs (boss_bank.rs).
pub fn clut_word(palette: u16) -> u16 {
    let palette = crate::disc::scene_palette_base(unsafe { ACTIVE_BANK }) + palette as usize;
    let (x, y) = hk_cache::residency::clut_xy(
        palette / hk_cache::residency::CLUTS,
        palette % hk_cache::residency::CLUTS,
    );
    Clut::new(x, y).uv_word()
}
/// `texture_flash` for a quad that has a template of its own rather than a room texture: the same silhouette CLUT, Add blend and
/// optional-allowance rules.
#[inline(never)]
pub fn resident_quad_flash(template: &QuadTextured, verts: [(i16, i16); 4], tint: (u8, u8, u8)) {
    unsafe {
        if EXTRA_USED >= EXTRA_ALLOWANCE
            || USED + 1 >= STREAM.nodes
            || EXTRA_WORDS + PLAIN_WORDS > EXTRA_WORD_ALLOWANCE
        {
            HK_FLASH_SKIPPED = HK_FLASH_SKIPPED.wrapping_add(1);
            return;
        }
        if occlusion_scratch::dynamic_hidden(
            verts,
            (&*Scratch::occluders(occlusion_scratch::base())).as_slice(),
        ) {
            return;
        }
        let mut words = quad_words(&TextureTemplate::from_quad(template), verts, tint, None, 128);
        words[0] |= 1 << 25;
        words[2] = (words[2] & 0xffff)
            | ((Clut::new(FLASH_CLUT_X, FLASH_CLUT_Y).uv_word() as u32) << 16);
        words[4] = (words[4] & !(3 << 21)) | (1 << 21);
        push_plain(words);
        EXTRA_USED += 1;
        EXTRA_WORDS += PLAIN_WORDS;
        HK_FLASH_QUADS = HK_FLASH_QUADS.wrapping_add(1);
    }
}
/// A texel rectangle `[x, y, w, h]` of one texture, measured from its origin:
/// art cooked as several sprites in one texture (battle_gate_art.rs packs every
/// arena gate pose into one animation slot), so it costs a view one texture
/// record however many poses it shows.
#[inline(never)]
pub fn texture_sub(id: usize, verts: [(i16, i16); 4], tint: (u8, u8, u8), rect: [u8; 4]) {
    unsafe {
        assert!(id < TEXTURE_COUNT);
        if occlusion_scratch::dynamic_hidden(
            verts,
            (&*Scratch::occluders(occlusion_scratch::base())).as_slice(),
        ) {
            record_dynamic_hidden_quad();
            return;
        }
        if STREAMED[id / 32] & (1 << (id % 32)) != 0 {
            animation_cache::slot(id as u16);
        }
        let t = &templates()[id];
        let (u, v) = (
            (t.uv0_clut & 255) as u8 + rect[0],
            ((t.uv0_clut >> 8) & 255) as u8 + rect[1],
        );
        let (r, b) = (u + rect[2] - 1, v + rect[3] - 1);
        push_plain(quad_words(
            &t.expand(),
            verts,
            tint,
            Some([(u, v), (r, v), (u, b), (r, b)]),
            128,
        ));
    }
}
#[cfg(feature = "hero-light")]
#[no_mangle]
pub static mut HK_GLOW_QUADS: u32 = 0;
#[cfg(feature = "hero-light")]
#[no_mangle]
pub static mut HK_GLOW_SKIPPED: u32 = 0;
/// The hero light's fan (hero_light.rs): GP0(26h) textured triangles. Like the
/// hit flash it spends the frame's optional words. Its eight nodes can
/// exceed the ordinary optional count when the room has fewer to spare.
#[cfg(feature = "hero-light")]
pub fn light_fan(tris: &[[u32; 7]]) -> u32 {
    unsafe {
        if tris.is_empty() {
            return 0;
        }
        if !packet_budget::fan_fits(
            STREAM, tris.len(), USED, EXTRA_USED, EXTRA_ALLOWANCE, EXTRA_WORDS, EXTRA_WORD_ALLOWANCE,
        ) {
            HK_GLOW_SKIPPED = HK_GLOW_SKIPPED.wrapping_add(1);
            return 0;
        }
        for tri in tris {
            let p = slot(FAN_WORDS);
            p.tag = 7 << 24;
            p.words[..7].copy_from_slice(tri);
            push(FAN_WORDS);
            EXTRA_USED += 1;
            EXTRA_WORDS += FAN_WORDS;
        }
        HK_GLOW_QUADS = HK_GLOW_QUADS.wrapping_add(tris.len() as u32);
        tris.len() as u32
    }
}
/// The vignette centre on screen for this frame's scenery, or None.
/// The hero vignette (hero_light.rs) darkens each scenery draw by 1-alpha at
/// its nearest point to the Knight, through the draw's own texture
/// modulation: B*(1-alpha), at no GPU cost. The words are made in
/// `set_vignette`'s own loop, a sixteenth of the draws a game tick, and the
/// scenery loop only reads the word instead of the draw's colour: any work
/// added inside that loop measured far dearer than the same work outside it.
/// A word's darkening is at most fifteen ticks old, a quarter of a second
/// whatever the frame rate; the vignette changes over tens of pixels, so while
/// the camera scrolls the darkening trails it slightly. A word is indexed by
/// the bound view's draw, so `init` turns the vignette off and the next `set_vignette` remakes every word: before, a view
/// bind kept the old view's words for up to sixteen frames, and scenery took
/// another draw's colour and darkness (black where that draw was far from the
/// Knight), then came back a sixteenth at a time.
#[cfg(feature = "hero-vignette")]
static mut VIGNETTE_ALPHA: [u8; MAX_DRAWS] = [0; MAX_DRAWS];
#[cfg(feature = "hero-vignette")]
static mut VIGNETTE_ON: bool = false;
/// Vignette words found not to match their own draw's colour and factor: a
/// word left from another view's draw, or from a colour that has changed
/// since. validate requires 0 on every route.
#[no_mangle]
pub static mut HK_VIGNETTE_STALE: u32 = 0;
#[cfg(feature = "hero-vignette")]
static mut VIGNETTE_CHECK: usize = 0;
/// The unshaded colour is exactly reconstructible from gain, opacity and
/// the immutable draw. Keep only the shaded command plus one factor byte.
#[inline]
#[allow(unused_variables)]
pub(super) fn vignette_recolor(draw: usize) {
    #[cfg(feature = "hero-vignette")]
    unsafe {
        if VIGNETTE_ON {
            DRAW_COLORS[draw] = scenery_color::shaded_command(
                DRAW_COLORS[draw], VIGNETTE_ALPHA[draw], OPACITIES[draw],
            );
        }
    }
}
#[cfg(feature = "hero-vignette")]
#[inline(never)]
pub fn set_vignette(centre: Option<(i32, i32)>, camera: (i32, i32), tick: bool) {
    unsafe {
        let Some((kx, ky)) = centre else {
            if VIGNETTE_ON {
                VIGNETTE_ON = false;
                (&mut *(&raw mut BACK_PREFIX)).invalidate();
                for i in 0..DRAW_COUNT {
                    draw_visibility::refresh_color(i);
                }
            }
            return;
        };
        let first = !VIGNETTE_ON;
        if !first && !tick {
            return;
        }
        // A prepared prefix carries the words this changes.
        (&mut *(&raw mut BACK_PREFIX)).invalidate();
        VIGNETTE_ON = true;
        // Every draw the first time, then a sixteenth each game tick from that
        // tick's own start, so the words follow the Knight at one speed whatever
        // the frame rate: stepping, not skipping, so idle entries cost nothing.
        let (start, step) = if first {
            (0, 1)
        } else {
            (crate::input::CONSUMED as usize & 15, 16)
        };
        // Every word must be its own draw's colour darkened by its own factor,
        // whenever it is read. One word a tick is checked, in turn, which
        // costs next to nothing and still sees the words a bind left behind
        // (they stay up to sixteen ticks).
        if !first && DRAW_COUNT > 0 {
            if VIGNETTE_CHECK >= DRAW_COUNT {
                VIGNETTE_CHECK = 0;
            }
            let k = VIGNETTE_CHECK;
            VIGNETTE_CHECK += 1;
            if DRAW_COLORS[k] != scenery_color::shaded_command(
                draw_visibility::base_color(k), VIGNETTE_ALPHA[k], OPACITIES[k],
            ) {
                HK_VIGNETTE_STALE = HK_VIGNETTE_STALE.wrapping_add(1);
            }
        }
        for i in (start..DRAW_COUNT).step_by(step) {
            let d = draw_record(i);
            // The draw's projected bounds, as render::scenery projects them.
            // A 32-bit product when it fits: |camera>>8| stays under 2^16 and
            // all but the nearest foreground layers' scales under 2^15.
            let (cx, cy) = if d.scale >= 0 && d.scale < 1 << 15 {
                (
                    ((camera.0 >> 8) * d.scale) >> 12,
                    ((camera.1 >> 8) * d.scale) >> 12,
                )
            } else {
                (
                    psx_math::int32::mul_shr_i32(camera.0 >> 8, d.scale as i32, 12),
                    psx_math::int32::mul_shr_i32(camera.1 >> 8, d.scale as i32, 12),
                )
            };
            let b = scenery_bounds::project_unclipped(&d.xy, (DRAW_COLORS[i] >> 24) as u8, cx, cy);
            let dx = if kx < b[0] {
                b[0] - kx
            } else if kx > b[2] {
                kx - b[2]
            } else {
                0
            };
            let dy = if ky < b[1] {
                b[1] - ky
            } else if ky > b[3] {
                ky - b[3]
            } else {
                0
            };
            let alpha = crate::hero_light::vignette_alpha(dx, dy);
            VIGNETTE_ALPHA[i] = alpha as u8;
            draw_visibility::refresh_color(i);
        }
    }
}
/// Whether scenery draw `draw` of the bound region has a binary black texture,
/// the only kind the subtractive reveal fade (`set_opacity`) can take down.
pub fn black_mask(draw: usize) -> bool {
    unsafe {
        draw < DRAW_COUNT && {
            let t = draw_record(draw).texture();
            BLACK_MASKS[t / 32] & (1 << (t % 32)) != 0
        }
    }
}
/// Whether scenery draw `draw` belongs to the front pass (source z < 0).
pub fn draw_is_front(draw: usize) -> bool {
    unsafe { draw < DRAW_COUNT && DRAW_FLAGS[draw] & FRONT != 0 }
}
/// A scenery draw moved by a world offset (Q16), for a hidden wall's recoil.
/// The caller has hidden the cooked draw for this frame.
pub fn draw_scenery_offset(draw: usize, offset: [i32; 2], camera: (i32, i32)) -> u32 {
    unsafe {
        if draw >= DRAW_COUNT {
            return 0;
        }
        let d = draw_record(draw);
        let shift = |v: i32| psx_math::int32::mul_shr_i32(v >> 8, d.scale as i32, 12);
        let (dx, dy) = (shift(offset[0]), shift(offset[1]));
        let xy: [i32; 8] = core::array::from_fn(|k| d.xy[k] + if k % 2 == 0 { dx } else { dy });
        draw_scenery_xy(draw, xy, camera)
    }
}
/// A scenery draw at other world corners (Q16, the cook's corner order), for
/// a cracked floor's sagging planks. The caller has hidden the cooked draw.
pub fn draw_scenery_quad(draw: usize, quad: [[i32; 2]; 4], camera: (i32, i32)) -> u32 {
    unsafe {
        if draw >= DRAW_COUNT {
            return 0;
        }
        let scale = draw_record(draw).scale as i32;
        let xy: [i32; 8] =
            core::array::from_fn(|k| psx_math::int32::mul_shr_i32(quad[k / 2][k % 2] >> 8, scale, 12));
        draw_scenery_xy(draw, xy, camera)
    }
}
/// One scenery texture at projected Q8 corners through the dynamic packet
/// path, with the draw's own tint and material. Streamed textures and
/// corners outside the GPU's range draw nothing.
fn draw_scenery_xy(draw: usize, xy: [i32; 8], camera: (i32, i32)) -> u32 {
    unsafe {
        let d = draw_record(draw);
        if STREAMED[d.texture() / 32] & (1 << (d.texture() % 32)) != 0
            || DRAW_FLAGS[draw] & EMPTY_TEXTURE != 0
            || !fits(1, PLAIN_WORDS)
        {
            return 0;
        }
        let cx = psx_math::int32::mul_shr_i32(camera.0 >> 8, d.scale as i32, 12);
        let cy = psx_math::int32::mul_shr_i32(camera.1 >> 8, d.scale as i32, 12);
        let v: [(i32, i32); 4] = core::array::from_fn(|k| {
            (
                160 + ((xy[k * 2] - cx) >> 8),
                120 - ((xy[k * 2 + 1] - cy) >> 8),
            )
        });
        if v.iter()
            .any(|p| p.0 < -1023 || p.0 > 1023 || p.1 < -1023 || p.1 > 1023)
        {
            return 0;
        }
        if v.iter().all(|p| p.0 < 0)
            || v.iter().all(|p| p.0 > 320)
            || v.iter().all(|p| p.1 < 0)
            || v.iter().all(|p| p.1 > 240)
        {
            return 0;
        }
        let verts = v.map(|p| (p.0 as i16, p.1 as i16));
        let opacity = 128
            | if DRAW_FLAGS[draw] & BLACK_AVERAGE != 0 {
                256
            } else {
                0
            };
        push_plain(quad_words(
            &templates()[d.texture()].expand(),
            verts,
            d.tint(),
            None,
            opacity,
        ));
        1
    }
}
/// Small, independently resident Geo art uses the same bounded DMA packet pool.
/// A quad drawn over everything the scenery drew, the HUD's Geo coin: never
/// hidden by an occluder, because it is drawn after them all.
pub fn hud_quad(template: &QuadTextured, verts: [(i16, i16); 4], tint: (u8, u8, u8)) {
    unsafe {
        push_plain(quad_words(&TextureTemplate::from_quad(template), verts, tint, None, 128));
    }
}
// Keep the resident counter address out of cold renderer-loop scheduling.
#[inline(never)]
fn record_dynamic_hidden_quad() {
    unsafe {
        HK_DYNAMIC_HIDDEN_QUADS = HK_DYNAMIC_HIDDEN_QUADS.wrapping_add(1);
    }
}
pub fn resident_quad(template: &QuadTextured, verts: [(i16, i16); 4]) {
    resident_quad_tinted(template, verts, (128, 128, 128));
}
/// `resident_quad` modulated by `tint` (128 is the texel's own colour): the
/// break effects' authored particle colours.
pub fn resident_quad_tinted(template: &QuadTextured, verts: [(i16, i16); 4], tint: (u8, u8, u8)) {
    unsafe {
        if occlusion_scratch::dynamic_hidden(
            verts,
            (&*Scratch::occluders(occlusion_scratch::base())).as_slice(),
        ) {
            record_dynamic_hidden_quad();
            return;
        }
        push_plain(quad_words(&TextureTemplate::from_quad(template), verts, tint, None, 128));
    }
}
/// The selected texture has baked source/lifetime alpha coverage0,1/2,1.
/// Keep straight RGB: Average supplies source-over at the half-alpha midpoint.
/// This is spatial alpha quantization, not arbitrary continuous GPU blending.
pub fn texture_material_alpha(id: usize, verts: [(i16, i16); 4], tint: (u8, u8, u8), material: u8) {
    assert!(material <= SOURCE_ALPHA_COVERAGE);
    unsafe {
        assert!(id < TEXTURE_COUNT);
        if occlusion_scratch::dynamic_hidden(
            verts,
            (&*Scratch::occluders(occlusion_scratch::base())).as_slice(),
        ) {
            record_dynamic_hidden_quad();
            return;
        }
        if STREAMED[id / 32] & (1 << (id % 32)) != 0 {
            animation_cache::slot(id as u16);
        }
        let mut words = quad_words(&templates()[id].expand(), verts, tint, None, 128);
        if material == SOURCE_ALPHA_COVERAGE {
            words[4] &= !(3 << 21);
        }
        push_plain(words);
    }
}
fn quad_words(
    t: &TextureTemplate,
    v: [(i16, i16); 4],
    tint: (u8, u8, u8),
    uv: Option<[(u8, u8); 4]>,
    opacity: u16,
) -> [u32; 9] {
    let mut words = t.words(v.map(vertex));
    words[0] = (t.color_cmd & 0xff00_0000)
        | tint.0 as u32
        | ((tint.1 as u32) << 8)
        | ((tint.2 as u32) << 16);
    if let Some(uv) = uv {
        for i in 0..4 {
            words[2 + i * 2] =
                (words[2 + i * 2] & 0xffff_0000) | uv[i].0 as u32 | ((uv[i].1 as u32) << 8);
        }
    }
    // Bit8 is explicit source material admission; STP0 opaque texels ignore ABR.
    if opacity & 256 != 0 {
        words[4] &= !(3 << 21);
        // The nonzero opaque sentinel0x0001 must sample successfully, then
        // modulate to true black. Red127 maps its one red bit to zero; STP
        // remains clear so its coverage is opaque on every background.
        words[0] = (words[0] & !255) | 127;
    }
    let opacity = opacity & 255;
    if opacity < 128 {
        // An opaque black source texel ignores ABR; use the admitted alternate
        // CLUT to make only its solid mask samples subtractive. Intermediate
        // alpha approximates B-alpha*white, not Unity's B*(1-alpha).
        // Alpha0 is culled before packet construction;128 retains exact source.
        let a = opacity as u32;
        words[0] = (words[0] & 0xff00_0000) | a | (a << 8) | (a << 16);
        words[2] = (words[2] & 0xffff)
            | ((Clut::new(FADE_CLUT_X, FADE_CLUT_Y).uv_word() as u32) << 16);
        words[4] = (words[4] & !(3 << 21)) | (2 << 21);
    }
    words
}
fn uv_rect(t: &BoundTexture) -> UvRect {
    let u = (t.uv0_clut & 255) as u16;
    let v = ((t.uv0_clut >> 8) & 255) as u16;
    UvRect {
        u,
        v,
        w: (t.uv3_tpage & 255) as u16 - u + 1,
        h: (t.uv3_tpage as u16 >> 8) - v + 1,
    }
}
/// Subtract later opaque black rectangles from rotated quads too. The
/// emulator clips spans per scanline and samples texels from per-pixel plane
/// equations, so the draw area cannot change what the surviving pixels
/// sample; verified by byte comparison of final frames (PERFORMANCE.md).
const ROTATED_OCCLUSION: bool = true;
#[no_mangle]
pub static mut HK_ROTATED_OCCLUSION_QUADS: u32 = 0;
#[no_mangle]
pub static mut HK_HIDDEN_QUADS: u32 = 0;
#[no_mangle]
pub static mut HK_HIDDEN_PIXELS: u32 = 0;
/// True when every on-screen pixel of the quad's bounding box is covered by
/// the union of occluder rectangles drawn after draw `i`.
fn hidden_by_occluders(bbox: &[i32; 4], i: usize, front: bool) -> bool {
    unsafe {
        let scratch = occlusion_scratch::base();
        let occluders = (&*Scratch::occluders(scratch)).as_slice();
        if occluders.is_empty() {
            return false;
        }
        let [l, t, r, b] = *bbox;
        if !(l < r && t < b) {
            return false;
        }
        let u = *Scratch::union(scratch);
        if l < i32::from(u[0]) || t < i32::from(u[1]) || r > i32::from(u[2]) || b > i32::from(u[3])
        {
            return false;
        }
        // Cheap passes first: keep only later occluders that overlap the box,
        // and answer at once when one of them contains it.
        let mut hits = 0u8;
        let mut n = 0;
        let mut covered = 0i32;
        for (k, o) in occluders.iter().enumerate() {
            if !((o.front && !front) || (o.front == front && o.draw as usize > i)) {
                continue;
            }
            let q = &o.rect;
            if i32::from(q[0]) >= r
                || i32::from(q[2]) <= l
                || i32::from(q[1]) >= b
                || i32::from(q[3]) <= t
            {
                continue;
            }
            if i32::from(q[0]) <= l
                && i32::from(q[1]) <= t
                && i32::from(q[2]) >= r
                && i32::from(q[3]) >= b
            {
                HK_HIDDEN_QUADS = HK_HIDDEN_QUADS.wrapping_add(1);
                HK_HIDDEN_PIXELS = HK_HIDDEN_PIXELS.wrapping_add((r - l) as u32 * (b - t) as u32);
                return true;
            }
            covered += (i32::from(q[2]).min(r) - i32::from(q[0]).max(l))
                * (i32::from(q[3]).min(b) - i32::from(q[1]).max(t));
            hits |= 1u8 << k;
            n += 1;
        }
        // The union of the overlaps is at most their summed area, so a box
        // larger than that sum keeps a visible pixel whatever the subtraction
        // below would do. Most partly covered boxes stop here instead of
        // paying for one rectangle subtraction per occluder.
        if n < 2 || covered < (r - l) * (b - t) {
            return false;
        }
        let packed_bbox = bbox.map(|v| v as i16);
        let pieces = &mut *Scratch::hidden(scratch);
        pieces.set_slice(core::slice::from_ref(&packed_bbox));
        for (k, o) in occluders.iter().enumerate() {
            if hits & (1u8 << k) == 0 {
                continue;
            }
            // Capacity overflow keeps the current
            // partition, which stays conservative.
            if subtract(pieces, &o.rect) {
                if pieces.len() == 0 {
                    HK_HIDDEN_QUADS = HK_HIDDEN_QUADS.wrapping_add(1);
                    HK_HIDDEN_PIXELS =
                        HK_HIDDEN_PIXELS.wrapping_add((r - l) as u32 * (b - t) as u32);
                    return true;
                }
            }
        }
        false
    }
}
#[no_mangle]
pub static mut HK_TILE_HIDDEN_QUADS: u32 = 0;
/// True when every 16-pixel tile under the quad's on-screen box is certified
/// opaque by strictly later draws (the rows `tile_visibility` trims with), so
/// none of its pixels survives. Skipping it up front saves the scissor, core,
/// hole and tile partitions that would otherwise reduce it to nothing.
#[inline]
fn tile_hidden(bbox: &[i32; 4], i: usize, front: bool) -> bool {
    unsafe {
        let [l, t, r, b] = *bbox;
        if TILE_MAX_RANK == 0 || tile_coverage::rank(i, front) >= TILE_MAX_RANK || !(l < r && t < b)
        {
            return false;
        }
        let first = l as usize >> 4;
        let end = (r as usize + 15) >> 4;
        let mask = ((1u32 << end) - 1) ^ ((1u32 << first) - 1);
        let rows = &*Scratch::tile_rows(occlusion_scratch::base());
        for row in (t as usize >> 4)..((b as usize + 15) >> 4) {
            if rows[row] & mask != mask {
                return false;
            }
        }
        HK_TILE_HIDDEN_QUADS = HK_TILE_HIDDEN_QUADS.wrapping_add(1);
        true
    }
}
#[inline(never)]
fn restore_tile_coverage(camera: (i32, i32)) {
    unsafe {
        if let Some(max_rank) = (&mut *(&raw mut TILE_PREPARED)).take(
            camera,
            TILE_GENERATION,
            &mut *Scratch::tile_rows(occlusion_scratch::base()),
        ) {
            TILE_MAX_RANK = max_rank;
            HK_TILE_PREPARE_HITS = HK_TILE_PREPARE_HITS.wrapping_add(1);
        } else {
            // Coverage is optional. CPU-busy frames use the established
            // alpha/rectangle path instead of delaying their first DMA.
            TILE_MAX_RANK = 0;
            HK_TILE_PREPARE_MISSES = HK_TILE_PREPARE_MISSES.wrapping_add(1);
        }
    }
}
/// Scenery reads the camera only as `camera>>8` (the Q8 world offset every
/// projection multiplies by a draw's scale). Dropping the bits below that
/// changes no packet, and lets the exact-key prefix and tile caches hit while
/// the follow camera's damping creeps by a few Q16 units a tick.
#[inline]
fn scenery_camera(camera: (i32, i32)) -> (i32, i32) {
    (camera.0 & !255, camera.1 & !255)
}
#[inline(never)]
pub fn scenery(camera: (i32, i32), front: bool) -> u32 {
    let camera = scenery_camera(camera);
    let mut start = 0;
    let mut emitted = 0;
    if !front {
        unsafe {
            let prefix = &mut *(&raw mut BACK_PREFIX);
            if CAMERA_DZ != 0 {
                // Previous-frame occlusion and prebuilt pages assume the
                // standard camera plane. Never let them erase new edges.
                let scratch = occlusion_scratch::base();
                (&mut *Scratch::occluders(scratch)).clear();
                *Scratch::union(scratch) = [i16::MAX, i16::MAX, i16::MIN, i16::MIN];
                TILE_MAX_RANK = 0;
            } else if prefix.matches(camera, FRAMEBUFFER_Y)
                && draw_visibility::matches_snapshot(prefix.state())
            {
                let scratch = occlusion_scratch::base();
                let saved = &*(&raw const PREFIX_OCCLUDERS);
                let occluders = &mut *Scratch::occluders(scratch);
                occluders.clear();
                for (i, &value) in saved.entries().iter().enumerate() {
                    occluders.set(i, value);
                }
                *Scratch::union(scratch) = saved.union();
                USED = prefix.packets;
                NEXT = prefix.next_word;
                untag_prefix();
                EXTRA_USED = prefix.extra;
                EXTRA_WORDS = prefix.extra_words;
                start = prefix.next;
                emitted = prefix.emitted;
                TILE_MAX_RANK = prefix.max_rank;
                (*Scratch::tile_rows(occlusion_scratch::base())).copy_from_slice(&prefix.rows);
                HK_BACK_PREBUILD_HITS = HK_BACK_PREBUILD_HITS.wrapping_add(1);
                HK_BACK_PREBUILD_PACKETS = HK_BACK_PREBUILD_PACKETS.wrapping_add(USED as u32);
            } else {
                HK_BACK_PREBUILD_MISSES = HK_BACK_PREBUILD_MISSES.wrapping_add(1);
                collect_occluders(camera);
                restore_tile_coverage(camera);
            }
            prefix.invalidate();
        }
    }
    emitted + scenery_range(camera, if front { Layer::Front } else { Layer::Back }, start, false).0
}

pub fn split_terrain() -> bool {
    unsafe { !PASS_BOUNDS.terrain().is_empty() }
}

pub fn terrain(camera: (i32, i32)) -> u32 {
    scenery_range(scenery_camera(camera), Layer::Terrain, 0, false).0
}

#[derive(Clone, Copy, PartialEq)]
enum Layer {
    Back,
    Terrain,
    Front,
}
#[inline(never)]
fn scenery_range(camera: (i32, i32), layer: Layer, start: usize, prebuilding: bool) -> (u32, usize) {
    let mut n = 0;
    let front = layer == Layer::Front;
    let mut next;
    let mut visited = 0u32;
    unsafe {
        // A complete back prefix still covers the entire source list, even
        // when we skip a suffix of foreground draws.
        next = DRAW_COUNT;
        if start == 0 && layer == Layer::Back {
            // A back pass from the first draw: the ramp backdrop starts over.
            RAMP_BACKDROP_FRESH = true;
        }
        let scratch = occlusion_scratch::base();
        let occluders = (&*Scratch::occluders(scratch)).as_slice();
        let occluder_union = &*Scratch::union(scratch);
        let range = match layer {
            Layer::Back => start..PASS_BOUNDS.terrain().start,
            Layer::Terrain => PASS_BOUNDS.terrain(),
            Layer::Front => PASS_BOUNDS.range(true, start, DRAW_COUNT),
        };
        for i in range {
            // Never stop inside a source's repair/scissor group or after its
            // tile event without emitting it. One whole source is atomic.
            // Mixed views can contain opposite-pass draws inside the bounds.
            let flags = DRAW_FLAGS[i];
            if (flags & FRONT != 0) != front {
                continue;
            }
            // Prebuild never submits GPU work. Stop before a potential
            // repair or when the largest single legal source (32 scissors
            // and a core, or at most three ramp passes) cannot fit.
            const SOURCE_WORDS: usize = occlusion::MAX_PIECES * SCISSORED_WORDS + BLACK_WORDS;
            const _: () = assert!(SOURCE_WORDS <= PAGE_WORDS && SOURCE_WORDS >= 3 * (RAMP_WORDS + 1));
            if prebuilding && (flags & LEGAL_EXTENT == 0
                || NEXT < PAGE_FLOOR + SOURCE_WORDS || !psx_rt::present::is_flip_pending()) {
                next = i;
                break;
            }
            visited = visited.wrapping_add(1);
            if visited & 31 == 0 {
                crate::input::checkpoint_scratch();
            }
            // Start rasterising after the first emitted draw; subsequent
            // chunks retain the established eight-source-draw cadence.
            if !prebuilding && (visited & 7 == 0 || (CHUNK_COUNT == 0 && USED != 0)) {
                kick_ready();
            }
            // Retire ownership only in the pass that actually draws this
            // source. Front ownership must survive the entire back pass so a
            // foreground mask hides back geometry regardless of authored
            // source index; the front pass then retires those owners in its
            // own source order. Invisible sources are still retired when they
            // belong to the active pass, preserving the event protocol.
            if TILE_MAX_RANK != 0 {
                tile_events_buf().reach(i, front, &mut *Scratch::tile_rows(scratch));
            }
            if flags & DRAW_ENABLED == 0 {
                continue;
            }
            let d = draw_record(i);
            // Nothing to draw, unless it is an alpha-ramp band (no texture).
            if flags & EMPTY_TEXTURE != 0 && d.black != RAMP {
                continue;
            }
            // Distant parallax layers can overflow the pre-shift i32 product.
            // The cooker proves the shifted values/subtractions fit i32.
            let cx = psx_math::int32::mul_shr_i32(camera.0 >> 8, d.scale as i32, 12);
            let cy = psx_math::int32::mul_shr_i32(camera.1 >> 8, d.scale as i32, 12);
            let (xy, cx, cy) = if CAMERA_DZ == 0 {
                (&d.xy, cx, cy)
            } else {
                CAMERA_QUAD = spell_camera::project(&d.xy, cx, cy, d.scale, CAMERA_DZ);
                (&*(&raw const CAMERA_QUAD), 0, 0)
            };
            let Some((bbox, v)) = scenery_bounds::visible(xy, (DRAW_COLORS[i] >> 24) as u8, cx, cy, |bounds| {
                hidden_by_occluders(bounds, i, front) || tile_hidden(bounds, i, front)
            }) else {
                continue;
            };
            if flags & EMPTY_TEXTURE != 0 {
                #[cfg(feature = "hero-vignette")]
                let f = if VIGNETTE_ON { 256 - u32::from(VIGNETTE_ALPHA[i]) } else { 256 };
                #[cfg(not(feature = "hero-vignette"))]
                let f = 256;
                n += ramp_band(d, f.min(256), v);
                continue;
            }
            let t = &templates()[d.texture()];
            let uv = uv_rect(t);
            let opacity = OPACITIES[i] as u16 | if flags & BLACK_AVERAGE != 0 { 256 } else { 0 };
            if (CAMERA_DZ == 0 && flags & LEGAL_EXTENT != 0) || scenery_geometry::legal(&v) {
                let xy = v.map(|p| (p.0 as i16, p.1 as i16));
                if flags & SOLID_BLACK != 0 && opacity & 255 == 128 && opacity & 256 != 0 {
                    slot(BLACK_WORDS).write_black(xy.map(vertex));
                    push(BLACK_WORDS);
                    n += 1;
                    continue;
                }
                // Cache RGB only: the current template still supplies its
                // command byte, including animation-template rebinding.
                let words = scenery_color::with_material(
                    t.expand().words(xy.map(vertex)),
                    DRAW_COLORS[i],
                    opacity,
                    Clut::new(FADE_CLUT_X, FADE_CLUT_Y).uv_word() as u32,
                );
                // Keep the original alpha partition alive for the capacity
                // fallback below while scenery scratch undergoes subtraction.
                let mut alpha_storage = core::mem::MaybeUninit::uninit();
                let scissors = if flags & SCISSOR_CANDIDATE != 0 {
                    let out = alpha_scissor::MappedScissors::initialize(&mut alpha_storage);
                    // SAFETY: the scene remains bound for this entire draw. Mapping
                    // copies the rectangles it needs, never this borrow.
                    if alpha_scissor::map(xy, uv.w, uv.h, || covers().get(d.texture()), out) {
                        Some(&*out)
                    } else {
                        None
                    }
                } else {
                    None
                };
                // Flat core and bounded multi-rectangle occlusion: exact partitions of
                // the original pixels, bounded by MAX_PIECES and the packet allowance.
                // Draw-area clipping retains original vertices and UV planes for
                // rotated quads too; a flat black core is exact only on the
                // black-average path, which zeroes the sentinel texel's red bit.
                let axis = xy[0].1 == xy[1].1
                    && xy[0].0 == xy[2].0
                    && xy[1].0 == xy[3].0
                    && xy[2].1 == xy[3].1;
                // On-screen bounding box of the quad; for axis-aligned quads
                // this is the quad itself.
                let bbox = bbox.map(|v| v as i16);
                let [bl, bt, br, bb] = bbox;
                let box_area = if bl < br && bt < bb {
                    (br - bl) as i32 * (bb - bt) as i32
                } else {
                    0
                };
                let pieces = &mut *Scratch::scenery(scratch);
                pieces.clear();
                if let Some(s) = &scissors {
                    pieces.set_slice(s.as_slice());
                } else if box_area > 0 {
                    pieces.push([bl, bt, br, bb]);
                }
                let mut core_rect = None;
                let mut saved = 0i32;
                // Ordinary RGB zero modulates every STP-clear texel to opaque
                // black; unlike the material-specific sentinel correction, its
                // larger general opaque core is also an exact flat replacement.
                // A vignette may darken a nonblack tint all the way to zero.
                // Only the original black command permits the flat core.
                let zero_tint = opacity == 128 && DRAW_COLORS[i] & 0x00ff_ffff == 0
                    && draw_visibility::base_color(i) & 0x00ff_ffff == 0;
                let flat = opacity & 255 == 128 && (opacity & 256 != 0 || zero_tint);
                let core = if flat && axis && box_area >= OCCLUDER_MIN_AREA {
                    if zero_tint {
                        attribute_of(d.texture()).opaque_core
                    } else {
                        attribute_of(d.texture()).black_core
                    }
                } else {
                    [0; 4]
                };
                if core[2] != 0 {
                    if let Some(core) = (&mut *(&raw mut CORE_MAP_CACHE)).map(xy, uv.w, uv.h, core)
                    {
                        if rect_area(&core) >= 256 && subtract(pieces, &core) {
                            core_rect = Some(core);
                        }
                    }
                }
                let holes = &mut *Scratch::holes(scratch);
                holes.clear();
                // Reject impossible savings before copying and ranking holes.
                // Alpha scissors and core subtraction only remove bbox pixels.
                let possible_holes = !CPU_BOUND
                    && (axis || ROTATED_OCCLUSION)
                    && box_area >= OCCLUDER_MIN_AREA
                    && !occluders.is_empty()
                    && occlusion::can_save_minimum(&bbox, occluder_union);
                for o in &occluders[..if possible_holes { occluders.len() } else { 0 }] {
                    if !((o.front && !front) || (o.front == front && o.draw as usize > i)) {
                        continue;
                    }
                    if !occlusion::can_save_minimum(&bbox, &o.rect) {
                        continue;
                    }
                    holes.push(o.rect);
                }
                if holes.len() != 0 {
                    saved = occlusion::subtract_many(pieces, holes.as_slice());
                }
                let tile_saved = if CPU_BOUND {
                    0
                } else {
                    tile_visibility(
                        pieces,
                        holes,
                        tile_coverage::rank(i, front),
                        usize::from(core_rect.is_some()),
                    )
                };
                let pieces = if tile_saved > 0 {
                    saved += tile_saved;
                    holes
                } else {
                    pieces
                };
                if core_rect.is_some() || saved > 0 {
                    let extra = (pieces.len() + usize::from(core_rect.is_some())).saturating_sub(1);
                    let extra_words = trim_words(pieces.len(), usize::from(core_rect.is_some()));
                    if extra <= SCENERY_ALLOWANCE.saturating_sub(EXTRA_USED)
                        && extra_words <= SCENERY_WORD_ALLOWANCE.saturating_sub(EXTRA_WORDS)
                    {
                        EXTRA_USED += extra;
                        EXTRA_WORDS += extra_words;
                        push_scissored(words, pieces.as_slice());
                        if let Some(c) = core_rect {
                            let q = [(c[0], c[1]), (c[2], c[1]), (c[0], c[3]), (c[2], c[3])];
                            slot(BLACK_WORDS).write_black(q.map(vertex));
                            push(BLACK_WORDS);
                            HK_CORE_QUADS = HK_CORE_QUADS.wrapping_add(1);
                        }
                        if saved > 0 {
                            HK_OCCLUSION_QUADS = HK_OCCLUSION_QUADS.wrapping_add(1);
                            HK_OCCLUSION_SAVED_PIXELS =
                                HK_OCCLUSION_SAVED_PIXELS.wrapping_add(saved as u32);
                            if !axis {
                                HK_ROTATED_OCCLUSION_QUADS =
                                    HK_ROTATED_OCCLUSION_QUADS.wrapping_add(1);
                            }
                        }
                        n += pieces.len() as u32 + u32::from(core_rect.is_some());
                        continue;
                    }
                    HK_SCISSOR_CAPACITY_FALLBACKS = HK_SCISSOR_CAPACITY_FALLBACKS.wrapping_add(1);
                }
                if let Some(scissors) = scissors {
                    let extra = scissors.len().saturating_sub(1);
                    let extra_words = trim_words(scissors.len(), 0);
                    if extra <= SCENERY_ALLOWANCE.saturating_sub(EXTRA_USED)
                        && extra_words <= SCENERY_WORD_ALLOWANCE.saturating_sub(EXTRA_WORDS)
                    {
                        EXTRA_USED += extra;
                        EXTRA_WORDS += extra_words;
                        push_scissored(words, scissors.as_slice());
                        HK_SCISSOR_QUADS = HK_SCISSOR_QUADS.wrapping_add(scissors.len() as u32);
                        HK_SCISSOR_SAVED_PIXELS =
                            HK_SCISSOR_SAVED_PIXELS.wrapping_add(scissors.saved_pixels());
                        n += scissors.len() as u32;
                        continue;
                    }
                    HK_SCISSOR_CAPACITY_FALLBACKS = HK_SCISSOR_CAPACITY_FALLBACKS.wrapping_add(1);
                }
                slot(PLAIN_WORDS).write_plain(words);
                push(PLAIN_WORDS);
                n += 1;
            } else {
                // Oversized repair retains its existing packet construction.
                let gain = GAINS[i] as u16;
                let tint = (
                    (d.tint[0] as u16 * gain / 128) as u8,
                    (d.tint[1] as u16 * gain / 128) as u8,
                    (d.tint[2] as u16 * gain / 128) as u8,
                );
                // Poll on both sides of the repair, outside its stack frame.
                // Music service can itself need the full controller path.
                crate::input::checkpoint_scratch();
                n += repair(&t.expand(), v, uv, tint, opacity, i, front);
                crate::input::checkpoint_scratch();
            }
        }
    }
    if !prebuilding {
        kick_ready();
    }
    (n, next)
}
/// Material byte of an alpha-ramp band (host/ramps.py): an untextured
/// gouraud band whose tint bytes are its alphas at its two edges and its
/// colour (0 black, else one more than its sheet's slot in the scene's tint
/// table, host/scene_grading.py `ramp_table`).
const RAMP: u8 = 2;
/// The alphas where `ramp_band`'s rule changes (host/ramps.py SPLIT_ALPHAS):
/// add or subtract below the first, an average with the tint first from the
/// second, a flat quad from the third.
const RAMP_NET_BELOW: i32 = 64;
const RAMP_TINT_FIRST: i32 = 128;
const RAMP_FLAT: i32 = 240;
/// The bound scene's sheet colours, one per tint slot, and its mean graded
/// scenery colour, the stand-in for what is behind a sheet.
static mut RAMP_TINTS: &[[u8; 3]] = &[];
static mut RAMP_MEAN: [u8; 3] = [0; 3];
/// Per screen row, the original's blend of the ramp bands drawn so far this
/// frame across the whole screen width over the scene mean (undimmed): the
/// stand-in for what is behind the next band. Without it, a band over another fog sheet took the scene mean
/// for B, and since each blend rule's error is (w - 1 + a)*(B - M), w the
/// weight the rule leaves on B (1, 1/2, 1/4, 0), the output stepped by
/// (B - M) times the change in w wherever the rule changed (alpha 64, 160,
/// 240): up to 70 levels of green in Fungus1_10, where up to four sheets
/// overlap. Filled with the mean on the first band after RAMP_BACKDROP_FRESH.
static mut RAMP_BACKDROP: [[u8; 3]; 240] = [[0; 3]; 240];
static mut RAMP_BACKDROP_FRESH: bool = true;
/// The scene's alpha-ramp colours (data/scene_grading.rs SCENE_FOGS).
pub fn bind_ramps(scene: usize) {
    // The table rides with the scene grading the hero light includes.
    #[cfg(any(feature = "hero-light", feature = "hero-vignette"))]
    let (tints, mean) = crate::hero_light::scene_fog(scene);
    #[cfg(not(any(feature = "hero-light", feature = "hero-vignette")))]
    let (tints, mean) = {
        let _ = scene;
        (&[] as &[[u8; 3]], [0u8; 3])
    };
    unsafe {
        RAMP_TINTS = tints;
        RAMP_MEAN = mean;
    }
}
/// One alpha-ramp band at screen vertices `v`: the original's B*(1 - a) + T*a
/// with the PS1's blend equations (host/ramps.py has the derivation). S, the
/// stand-in for B at each edge of the band, is RAMP_BACKDROP at that edge's
/// row (the ramp bands already drawn this frame over the scene's mean
/// scenery colour M):
///
/// * a < 1/4: B + a*(T - S), a subtract pass for the channels where S is
///   above T and an add pass for those below;
/// * 1/4 <= a < 1/2: one average pass of F = S + 2a*(T - S), B/2 + F/2;
/// * a >= 1/2: an average pass of T first (the blend at 1/2, whatever B is),
///   then one of the two above for a' = 2a - 1 with (S + T)/2 for S;
/// * a >= 240/255: a flat quad of T.
///
/// The rule is taken at the band's middle alpha (the cooker splits bands
/// where it changes). Alpha runs linearly from the band's first edge
/// (vertices 0 and 1) to its second. The band is axis aligned (the cooker
/// admits no other), so clipping it to the screen and taking the alpha at the
/// clipped edges is exact. The vignette's `factor` (256 full) scales the
/// colours. A band is never faded (`set_opacity` takes only black-mask
/// textures). Returns the packets written, at most host/ramps.py
/// `band_packets` for the band (per-edge stand-ins change no pass count: the
/// add/subtract rule already allows both passes).
#[inline(never)]
unsafe fn ramp_band(d: &Draw, factor: u32, v: [(i32, i32); 4]) -> u32 {
    use psx_hw::gpu::gp0;
    let (left, right) = (v[0].0.min(v[1].0).max(0), v[0].0.max(v[1].0).min(320));
    let (y0, y1) = (v[0].1, v[2].1);
    let (top, bottom) = (y0.min(y1).max(0), y0.max(y1).min(240));
    if left >= right || top >= bottom {
        return 0;
    }
    let backdrop = &mut *(&raw mut RAMP_BACKDROP);
    if RAMP_BACKDROP_FRESH {
        RAMP_BACKDROP_FRESH = false;
        backdrop.fill(RAMP_MEAN);
    }
    let dim = |c: [u8; 3]| c.map(|x| (x as i32 * factor as i32) >> 8);
    // The cook gives every coloured band a slot of its scene's table.
    let tints: &[[u8; 3]] = RAMP_TINTS;
    let full = match (d.tint[2] as usize).checked_sub(1) {
        Some(slot) => tints.get(slot).copied().unwrap_or([0; 3]),
        None => [0; 3],
    };
    let tint = dim(full);
    let (a0, a1) = (d.tint[0] as i32, d.tint[1] as i32);
    // Alpha at a row edge, the one nearer the first edge first.
    let alpha = |y: i32| (a0 + hk_sim::fixed::mul_div_i32(a1 - a0, y - y0, y1 - y0)).clamp(0, 255);
    let mid = (a0 + a1) >> 1;
    let n = if mid >= RAMP_FLAT {
        let quad = [(left, top), (right, top), (left, bottom), (right, bottom)];
        slot(BLACK_WORDS).write_flat(ramp_mix(false, 255, [0; 3], tint), quad.map(|p| vertex((p.0 as i16, p.1 as i16))));
        push(BLACK_WORDS);
        1
    } else {
        let (e0, e1) = if y0 <= y1 { (top, bottom) } else { (bottom, top) };
        let quad = [(left, e0), (right, e0), (left, e1), (right, e1)].map(|p| vertex((p.0 as i16, p.1 as i16)));
        // After k leading averages with T, what is left to blend is a' = 2^k*a - (2^k - 1)
        // over (B + (2^k - 1)*T) / 2^k, whose stand-in is the same mix of S.
        let k = (mid >= RAMP_TINT_FIRST) as i32;
        let lift = |a: i32| (a << k) - ((1 << k) - 1) * 255;
        let (l0, l1) = (lift(alpha(e0)).clamp(0, 255), lift(alpha(e1)).clamp(0, 255));
        // The stand-in at each edge's own row (the bottom edge is exclusive).
        let base = |e: i32| -> [i32; 3] {
            let s = dim(backdrop[if e == top { top } else { bottom - 1 } as usize]);
            core::array::from_fn(|c| (s[c] + ((1 << k) - 1) * tint[c]) >> k)
        };
        let (s0, s1) = (base(e0), base(e1));
        let mode = |semi: u32| gp0::draw_mode(0, 0, semi, 0, true, true);
        let mut passes = [(0u32, [0u32; 2]); 3];
        let mut n = 0;
        if k != 0 {
            passes[n] = (mode(0), [ramp_mix(false, 255, [0; 3], tint); 2]);
            n += 1;
        }
        if lift(mid) < RAMP_NET_BELOW {
            // Subtract the channels where S is above T, then add those below.
            for (semi, sign) in [(2, -1), (1, 1)] {
                let colours = [ramp_mix(false, sign * l0, s0, tint), ramp_mix(false, sign * l1, s1, tint)];
                if colours != [0; 2] {
                    passes[n] = (mode(semi), colours);
                    n += 1;
                }
            }
        } else {
            passes[n] = (mode(0), [ramp_mix(true, 2 * l0, s0, tint), ramp_mix(true, 2 * l1, s1, tint)]);
            n += 1;
        }
        let restore = gp0::draw_mode(0, 0, 0, 0, false, true);
        for (i, &(m, colours)) in passes[..n].iter().enumerate() {
            let last = i + 1 == n;
            let words = if last { RAMP_WORDS + 1 } else { RAMP_WORDS };
            slot(words).write_ramp(m, colours, quad, last.then_some(restore));
            push(words);
        }
        n as u32
    };
    // The original's blend of this band over the backdrop, row by row
    // (x / 255 as (x * 257) >> 16, within one level). Only a band across the
    // whole screen width: a row has one stand-in, and a sheet that ends on
    // screen (Fungus1_01's, at its west end) would give it to the pixels past
    // its end too (offline: a 34-pixel strip stepped by 54 levels there).
    if left != 0 || right != 320 {
        return n;
    }
    for y in top..bottom {
        let a = alpha(y);
        let row = &mut backdrop[y as usize];
        for c in 0..3 {
            let b = row[c] as i32;
            row[c] = (b + (((full[c] as i32 - b) * a * 257) >> 16)) as u8;
        }
    }
    n
}
/// One colour word of a ramp pass: per channel o + m*(t - s)/255, clamped to
/// 0..255, where o is s for an average pass and 0 for an add or subtract pass
/// (m negative for a subtract pass: only the channels where s is above t
/// survive the clamp).
#[inline(never)]
fn ramp_mix(average: bool, m: i32, s: [i32; 3], t: [i32; 3]) -> u32 {
    let mut word = 0;
    for c in 0..3 {
        let o = if average { s[c] } else { 0 };
        word |= ((o + m * (t[c] - s[c]) / 255).clamp(0, 255) as u32) << (8 * c);
    }
    word
}
// Card I/O and quad repair are synchronous and never overlap. The loan ends
// after copying all child packets, before the caller can use the card.
type Children = [Quad; 64];
const _: () = {
    assert!(core::mem::size_of::<Children>() <= crate::save::MAX_LEN);
    assert!(core::mem::align_of::<Children>() <= core::mem::align_of::<crate::save::Scratch>());
    // No padding may ever be written into the byte array.
    assert!(core::mem::size_of::<Quad>() == 4 * (2 * 2 + 2));
};
#[no_mangle]
pub static mut HK_REPAIR_OCCLUSION_QUADS: u32 = 0;
#[no_mangle]
pub static mut HK_REPAIR_OCCLUSION_SAVED_PIXELS: u32 = 0;
#[inline(never)]
fn repair(
    t: &TextureTemplate,
    v: [(i32, i32); 4],
    uv: UvRect,
    tint: (u8, u8, u8),
    opacity: u16,
    draw: usize,
    front: bool,
) -> u32 {
    unsafe {
        let mut lease = crate::save::scratch();
        // Scratch is aligned and large enough. Quad contains only i16 and
        // u8 pairs, so every bit pattern is valid. Only read the prefix
        // initialized by subdivide_in. Nothing retains this reference.
        let children = &mut *lease.0.as_mut_ptr().cast::<Children>();
        let count = match scenery_geometry::subdivide_in(v, uv, children, &mut *GRID) {
            Ok(count) => count,
            Err(_) => {
                HK_SCENERY_REPAIR_FAILURES = HK_SCENERY_REPAIR_FAILURES.wrapping_add(1);
                panic!("scenery subdivision");
            }
        };
        let scratch = occlusion_scratch::base();
        let occluders = (&*Scratch::occluders(scratch)).as_slice();
        let union = &*Scratch::union(scratch);
        let pieces = &mut *Scratch::scenery(scratch);
        let holes = &mut *Scratch::holes(scratch);
        let mut emitted = 0;
        for child in &children[..count] {
            let words = quad_words(t, child.xy, tint, Some(child.uv), opacity);
            // Clip only the original emitted child packet. Restarting geometry
            // or UV interpolation here would change its samples and seams.
            let l = child.xy.iter().map(|p| p.0).min().unwrap().max(0);
            let r = child.xy.iter().map(|p| p.0).max().unwrap().min(320);
            let top = child.xy.iter().map(|p| p.1).min().unwrap().max(0);
            let bottom = child.xy.iter().map(|p| p.1).max().unwrap().min(240);
            if l >= r || top >= bottom {
                continue;
            }
            let bbox = [l, top, r, bottom];
            holes.clear();
            if !occluders.is_empty() && occlusion::can_save_minimum(&bbox, union) {
                for o in occluders {
                    if !((o.front && !front) || (o.front == front && o.draw as usize > draw)) {
                        continue;
                    }
                    if occlusion::can_save_minimum(&bbox, &o.rect) {
                        holes.push(o.rect);
                    }
                }
            }
            pieces.clear();
            pieces.push(bbox);
            let mut saved = if holes.len() != 0 {
                occlusion::subtract_many(pieces, holes.as_slice())
            } else {
                0
            };
            let tile_saved = tile_visibility(pieces, holes, tile_coverage::rank(draw, front), 0);
            let chosen = if tile_saved > 0 {
                saved += tile_saved;
                &*holes
            } else {
                &*pieces
            };
            if saved > 0 {
                // Mandatory repair children were reserved by the cooker.
                // Only final extra scissors consume the shared optional reserve.
                let extra = chosen.len().saturating_sub(1);
                let extra_words = trim_words(chosen.len(), 0);
                if extra <= SCENERY_ALLOWANCE.saturating_sub(EXTRA_USED)
                    && extra_words <= SCENERY_WORD_ALLOWANCE.saturating_sub(EXTRA_WORDS)
                {
                    EXTRA_USED += extra;
                    EXTRA_WORDS += extra_words;
                    push_scissored(words, chosen.as_slice());
                    emitted += chosen.len() as u32;
                    HK_REPAIR_OCCLUSION_QUADS = HK_REPAIR_OCCLUSION_QUADS.wrapping_add(1);
                    HK_REPAIR_OCCLUSION_SAVED_PIXELS =
                        HK_REPAIR_OCCLUSION_SAVED_PIXELS.wrapping_add(saved as u32);
                    continue;
                }
                HK_SCISSOR_CAPACITY_FALLBACKS = HK_SCISSOR_CAPACITY_FALLBACKS.wrapping_add(1);
            }
            slot(PLAIN_WORDS).write_plain(words);
            push(PLAIN_WORDS);
            emitted += 1;
        }
        HK_SCENERY_REPAIRS = HK_SCENERY_REPAIRS.wrapping_add(1);
        emitted
    }
}

/// Hand every packet built since the last handover to the presenter as one chunk (a `Part::More`)
/// if the slot is empty and the channel is idle. Never waits: a busy channel or a full slot just
/// leaves the packets for a later call or the final list, so the CPU stays ahead of the GPU.
/// The idle channel is the old rule and it matters: a chunk handed over behind a walking one
/// used up the frame's chunks early on small lists and left a long final list (c37-stand's mean
/// frame was 7 percent longer); chunks built only when the channel is free are the big ones.
pub fn kick_ready() {
    unsafe {
        if USED == KICKED || CHUNK_COUNT >= CHUNKS || psx_rt::present::is_slot_full() || psx_rt::present::is_flip_pending() || dma_pending() {
            return;
        }
        submit_page(queue().chunk());
    }
}
/// Hand over the oldest `count` waiting pages once the last chunk has been read.
/// SAFETY: the SDK's explicit barrier retires all previous reads before we
/// reuse the OT. No page is written again while the queue counts it as walked.
#[inline(never)]
unsafe fn submit_page(count: usize) {
    unsafe {
        // Service the pad while the SDK would wait for a slot, flip, or walk.
        // Keep the idle barrier and its stall recovery even after both bounds.
        let start = psx_rt::interrupts::vblank_count();
        for _ in 0..16_384 {
            if !psx_rt::present::is_slot_full() && !psx_rt::present::is_flip_pending() && !dma_pending() {
                break;
            }
            psx_rt::present::kick();
            crate::input::poll_only();
            if psx_rt::interrupts::vblank_count().wrapping_sub(start) >= 2 {
                break;
            }
        }
        psx_rt::present::wait_idle();
        let ot = &mut *(&raw mut CHUNK_OT);
        ot.clear();
        link_since_kick(ot, count);
        crate::presentation::submit_more(ot.submit_head());
        if CHUNK_COUNT == 0 {
            HK_FRAME_FIRST_KICK_LINES = frame_lines();
        }
        CHUNK_COUNT += 1;
    }
}
/// Build the final list (everything not yet kicked, then HUD and dialogue on
/// top). It is not kicked here: an earlier chunk may still be walking, and
/// main hands it to the presenter (`final_head`), which starts it once the
/// channel is idle while the waits run simulation ticks and input checkpoints.
// Never inlined: `main` is one 611-line function whose generated code sits
// against the 128 KB a MIPS PC16 branch reaches, and absorbing a body this
// size pushes a branch out of range. The assembler reports only "out of
// range PC16 fixup" when that happens, naming nothing.
#[inline(never)]
pub fn submit(
    health: u16,
    max_health: u16,
    soul: u16,
    max_soul: u16,
    paused: bool,
    blue_health: u16,
    transition: u8,
) {
    crate::input::checkpoint_scratch();
    animation_cache::submit();
    // One owner, no mutation until main observes DMA and GPU completion.
    unsafe {
        let ot = &mut *(&raw mut OT);
        ot.clear();
        // The list's last node is GP0(1Fh): psx-rt applies the queued flip
        // only once the GPU has drawn everything before it. Everything below
        // goes in at slot 0, ahead of it.
        ot.end_with_draw_done();
        // OT insertion prepends: this packet executes after scenery and HUD.
        if transition != 0 {
            TRANSITION = gpu::prim::QuadGouraudBlended::new(
                [(0, 0), (320, 0), (0, 240), (320, 240)],
                [(transition, transition, transition); 4],
                gpu::material::BlendMode::Subtract,
            );
            crate::display::ot_add(
                ot,
                0,
                &mut *(&raw mut TRANSITION),
                gpu::prim::QuadGouraudBlended::WORDS,
            );
        }
        // BRIGHTNESS (display.rs): over everything below, under the fade to black.
        crate::display::append(ot);
        crate::dialogue::append(ot);
        // Between the HUD and the panel text: the map's backdrop and rooms go
        // over the world and the HUD, its area name over them.
        crate::game_map::append(ot);
        // The Shaman's black and fade: over the world and the HUD, under the
        // panel text, so the spell's message shows on black.
        crate::shaman::append(ot);
        crate::dialogue::append_wallet(ot);
        crate::hud::append(ot, health, max_health, soul, max_soul, paused, blue_health);
        // A Lifeblood heal's screen flash: over the world, under the HUD (inserted after it, so it runs first).
        crate::lifeblood::append_flash(ot);
        // One pass of sixteen instructions a packet: the whole final list is a fraction of a
        // millisecond, so one input checkpoint replaces the one every 32 packets a slower link took.
        crate::input::checkpoint_scratch();
        link_since_kick(ot, queue().waiting());
        #[cfg(feature = "buf-peaks")]
        {
            let words = (STREAM.words - NEXT) as u32;
            // The arena this frame would have needed for the bound to leave it the optional
            // words it spent: the view's mandatory and dynamic bound plus those words.
            let need = (STREAM.words - WORD_CAP + MANDATORY_WORDS * VIEW_SCENERY_PACKETS
                + DYNAMIC_WORDS * DYNAMIC_PACKET_RESERVE
                + EXTRA_WORDS) as u32;
            let s = &mut *(&raw mut HK_PACKET_STATS);
            s[0] = USED as u32;
            s[1] = words;
            s[2] = EXTRA_USED as u32;
            s[3] = s[3].max(USED as u32);
            s[4] = s[4].max(words);
            s[5] = s[5].max(EXTRA_USED as u32);
            s[6] = EXTRA_WORDS as u32;
            s[7] = s[7].max(need);
        }
    }
    crate::input::checkpoint_scratch();
}
/// The final list's head, for `presentation::submit_final`.
pub fn final_head() -> *const u32 {
    unsafe {
        if CHUNK_COUNT == 0 {
            HK_FRAME_FIRST_KICK_LINES = frame_lines();
        }
        (&*(&raw const OT)).submit_head()
    }
}
