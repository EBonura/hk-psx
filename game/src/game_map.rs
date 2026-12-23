//! The quick map: the source's `Map Control` FSM on the Knight, its `Quick Map`
//! FSM and the `GameMap` rules `host/game_map.py` documents, over the room art
//! that cook packs into the one texture page `hk_cache::residency::MAP_PAGE`
//! reserves. The art is uploaded once after the title and never touched again.
//!
//! Opening follows `Map Control`: the map button held for `Button Down Time`
//! (0.1 s) while the Knight could act (`CanQuickMap`), not at a bench and with
//! a map bought (`hasMap`) opens it; letting go, leaving the ground, a hit or a
//! scene gate closes it. While it is up, Map Control owns horizontal movement
//! at four units per second and the world runs on.
//! The map button is the original's Quick Map button (L1, `input::bind`). With no
//! map bought the FSM tests `hasMap` and does nothing, so neither does this.
//!
//! The page is shared with the one scene that needs all nineteen static
//! pages, the False Knight's arena: while it is admitted the map is not there
//! and the button does nothing, and the next gate out reads the art back.
//!
//! Greenpath's rooms are on a second page, `MAP_PAGE_2` (static page 17,
//! `MapArea::page` 1), under their own palette in that page's last row. The
//! scenes with eighteen or more static pages (Dirtmouth, Crossroads_04, the
//! Mound, the arena) write over it, so its bytes are linked (`PAGE_2`, the
//! cooked data/game-map-2.bin) and `restore_second` uploads them again from
//! RAM at the next gate into a scene that leaves page 17 alone: no disc read.
//!
//! What it shows follows `Quick Map`: only the area the Knight stands in, only
//! if that area's map is owned (`mapDirtmouth` is a new-save default,
//! `mapCrossroads` is Cornifer's), otherwise `NO_MAP`. Inside an owned area a
//! charted room shows its rough sprite until `scenesMapped` holds it, an
//! uncharted room only once it does, a bench pin while `hasPinBench` is set
//! and the Knight marker while Wayward Compass is worn.
//!
//! The pause inventory's Map pane (`Pane`) draws the same art for one owned
//! area at a time, Left and Right stepping through the owned areas.
//!
//! The PlayerData lives in `player_data`: the bools as fields, and
//! `scenesVisited` / `scenesMapped` as a bit per catalogue scene id in
//! `PORT_SCENES_VISITED` and `PORT_SCENES_MAPPED`. `SceneManager.Start` adds
//! every scene to `scenesVisited` as it loads (`AddSceneMapped`), except a
//! scene whose manager has `manualMapTrigger` set or sits in map zone 21 or 50
//! (`visit`, `MAP_AUTO_VISIT`).
use crate::persist;
use psx_gpu::{material::BlendMode, ot::OrderingTable, prim::QuadGouraudBlended};
use psx_vram::{upload_bytes, Clut, TextureDepth, TexturePage, VramRect};

pub struct MapTex {
    pub u: u16,
    pub v: u16,
    pub w: u16,
    pub h: u16,
}
pub struct MapArea {
    pub name: &'static str,
    /// The PlayerData field whose map this area is (`Quick Map`'s `Check
    /// Area`), or `OWNED_ALWAYS` for Dirtmouth's, a new-save default.
    pub owner: u8,
    /// 0: the rooms are on `MAP_PAGE`; 1: on `MAP_PAGE_2`.
    pub page: u8,
    pub first: u8,
    pub count: u8,
    pub w: i16,
    pub h: i16,
}
pub struct MapRoom {
    pub scene: u8,
    pub area: u8,
    pub charted: bool,
    pub x: i16,
    pub y: i16,
    pub rough: Option<MapTex>,
    pub rough_dx: i16,
    pub rough_dy: i16,
    pub full: MapTex,
}
/// A pin child of a room (`pin_bench`, `pin_spa`, `pin_grub_king`, ...): its
/// `FSM` shows it while `field` (`Pin Type Bool`) is set and `specific` is
/// `NO_FIELD` or set, and `completed` is `NO_FIELD` or not set.
/// For pin_blue_health there is no FSM. `specific` holds the source scene,
/// which may differ from the drawn room (the Mound shares Crossroads_06).
pub struct MapPin {
    pub room: u8,
    pub x: i16,
    pub y: i16,
    /// Index into `MAP_PIN_SPRITES`.
    pub sprite: u8,
    pub field: u8,
    pub specific: u8,
    pub completed: u8,
}
/// `MapPin` field for a bool the pin's FSM does not read.
pub const NO_FIELD: u8 = 255;
/// A scene's room and its tilemap rectangle (Q16 world units), or its door in
/// the scene its only gate leads to (`GameMap.PositionCompass`'s inRoom case).
pub struct SceneMap {
    pub room: u8,
    pub bounds: [i32; 4],
    pub door: Option<[i32; 2]>,
}
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../data/game_map.rs"));
#[path = "map_bounds.rs"]
mod map_bounds;
// The room art's size and checksum: the blob streams from WORLD.PAK before the
// title (disc::Cache::prepare_world_sfx) instead of being linked.
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../data/game-map.rs"));
const _: () = assert!(BANK_BYTES == 128 * (MAP_ROWS as usize + 1));
const _: () = assert!(
    MAP_PAGE_XY.0 as usize == hk_cache::residency::MAP_PAGE.0
        && MAP_PAGE_XY.1 as usize == hk_cache::residency::MAP_PAGE.1
);
// The palettes are the page's own last row, below every texel row.
const _: () = assert!(
    MAP_CLUT_XY[0].0 as usize == hk_cache::residency::MAP_PAGE.0
        && MAP_CLUT_XY[0].1 as usize
            == hk_cache::residency::MAP_PAGE.1 + hk_cache::residency::MAP_PAGE.3 - 1
);
const _: () = assert!((MAP_ROWS as usize) < hk_cache::residency::MAP_PAGE.3);
const _: () = assert!(
    MAP_PAGE_2_XY.0 as usize == hk_cache::residency::MAP_PAGE_2.0
        && MAP_PAGE_2_XY.1 as usize == hk_cache::residency::MAP_PAGE_2.1
        && MAP_CLUT_XY[4].0 == MAP_PAGE_2_XY.0
        && MAP_CLUT_XY[4].1 as usize
            == hk_cache::residency::MAP_PAGE_2.1 + hk_cache::residency::MAP_PAGE_2.3 - 1
        && (MAP_ROWS_2 as usize) < hk_cache::residency::MAP_PAGE_2.3
        && BANK_2_BYTES == 128 * MAP_ROWS_2 as usize + 32
);
// The second page's rows and palette are linked so a scene that wrote over page 17 costs no disc read to
// undo: data/game-map-2.bin, row coded (row_code.rs) by game/build.rs (`linked_art::MAP_2_CODED`, the rows then the
// palette; 10,400 B raw).
/// The CLUT index (`MAP_CLUT_XY`) of a page's rooms.
const fn room_clut(page: u8) -> usize {
    if page == 0 {
        0
    } else {
        4
    }
}

#[path = "quick_map.rs"]
mod quick_map;
pub use quick_map::WALK_SPEED;
pub const MAP_BUTTON: u16 = crate::input::bind::QUICK_MAP;
/// `MapScene` item value bits.
pub const VISITED: u8 = 1;
pub const MAPPED: u8 = 2;

static mut QUICK: quick_map::Quick = quick_map::Quick::NEW;
#[no_mangle]
pub static mut HK_MAP_OPENS: u32 = 0;
#[no_mangle]
pub static mut HK_MAP_OPEN: u32 = 0;
/// Rooms drawn by the last open frame, and whether the marker was one of them.
#[no_mangle]
pub static mut HK_MAP_ROOMS_DRAWN: u32 = 0;
#[no_mangle]
pub static mut HK_MAP_MARKER: u32 = 0;
/// Pins drawn by the last open frame.
#[no_mangle]
pub static mut HK_MAP_PINS_DRAWN: u32 = 0;
/// `scenesVisited` and `scenesMapped` counts, for routes.
#[no_mangle]
pub static mut HK_MAP_VISITED: u32 = 0;
#[no_mangle]
pub static mut HK_MAP_MAPPED: u32 = 0;
/// The owned area maps, a bit per `MAP_AREAS` row (0 Dirtmouth, 1 the Crossroads, 2 Greenpath).
#[no_mangle]
pub static mut HK_MAP_AREAS: u32 = 0;

static mut READY: bool = false;
static mut READY_2: bool = false;
pub fn ready() -> bool {
    unsafe { READY }
}
/// A scene's atlas is about to overwrite page 17: Greenpath's rooms are gone
/// until `restore_second`.
pub fn lose_second() {
    unsafe {
        READY_2 = false;
    }
    cancel();
}
/// Page 17's rooms and palette from RAM, when a scene wrote over them. Call
/// only while no admitted scene owns page 17 (disc.rs, at a gate into a scene
/// of seventeen pages or fewer, and before the title).
pub fn restore_second() {
    if unsafe { READY_2 } {
        return;
    }
    use crate::linked_art::{coded_tile, upload_coded, MAP_2_CODE, MAP_2_CODED, MAP_2_CODED_AT};
    use crate::linked_code::MAP_STRIP_ROWS;
    let upload = |rect, src, len| upload_coded(rect, MAP_2_CODE, src, len);
    const STRIPS: usize = MAP_ROWS_2.div_ceil(MAP_STRIP_ROWS) as usize;
    const _: () = assert!(MAP_2_CODED_AT.len() == STRIPS + 2);
    let Some(palette) = coded_tile(&MAP_2_CODED, &MAP_2_CODED_AT, STRIPS) else {
        return;
    };
    upload(VramRect::new(MAP_CLUT_XY[4].0, MAP_CLUT_XY[4].1, 16, 1), palette, 32);
    for i in 0..STRIPS {
        // The fade can write GPU commands. A checkpoint is safe only after
        // the preceding palette or strip has been submitted in full.
        crate::input::checkpoint();
        let Some(strip) = coded_tile(&MAP_2_CODED, &MAP_2_CODED_AT, i) else { return };
        let at = i as u16 * MAP_STRIP_ROWS;
        let height = MAP_STRIP_ROWS.min(MAP_ROWS_2 - at);
        upload(
            VramRect::new(MAP_PAGE_2_XY.0, MAP_PAGE_2_XY.1 + at, 64, height),
            strip,
            128 * usize::from(height),
        );
    }
    unsafe {
        READY_2 = true;
        HK_MAP_RESTORES_2 = HK_MAP_RESTORES_2.wrapping_add(1);
    }
}
/// Times the second page was restored from RAM.
#[no_mangle]
pub static mut HK_MAP_RESTORES_2: u32 = 0;
/// A scene's atlas is about to overwrite page 18: the map (and the Shaman)
/// cannot be drawn until disc::Cache::prepare_map reads it back.
pub fn lose() {
    unsafe {
        READY = false;
    }
    cancel();
}
/// Rows of the map page sent between two checkpoints (`upload`): about 24,000 instructions.
const UPLOAD_BAND_ROWS: u16 = 25;
/// Upload the streamed blob: the two palettes, then the page rows. Nothing
/// else ever writes page 18 or those two CLUT rows, the title art included,
/// so this happens once, before the title, and the bytes are not kept.
///
/// The page goes up in bands of `UPLOAD_BAND_ROWS` rows with `checkpoint` (the loader's) between them: the
/// GPU takes the 32,000 bytes through its FIFO at its own pace, about 240,000 instructions, and as one copy
/// they held the pad poll off for a whole VBlank in a scene load (walk-new-game-to-greenpath, the gate into
/// scene 8 at tick 37,268: `HK_INPUT_MISSED_VBLANKS` 1). Same bytes in the same place.
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
pub fn upload(blob: &[u8], checkpoint: fn()) {
    assert_eq!(blob.len(), BANK_BYTES);
    let (page, palettes) = blob.split_at(128 * MAP_ROWS as usize);
    upload_bytes(
        VramRect::new(MAP_CLUT_XY[0].0, MAP_CLUT_XY[0].1, 64, 1),
        palettes,
    );
    for (band, rows) in page.chunks(128 * UPLOAD_BAND_ROWS as usize).enumerate() {
        checkpoint();
        let y = MAP_PAGE_XY.1 + band as u16 * UPLOAD_BAND_ROWS;
        upload_bytes(VramRect::new(MAP_PAGE_XY.0, y, 64, (rows.len() / 128) as u16), rows);
    }
    unsafe {
        READY = true;
    }
}
/// Bench Control keeps animating until the seated map closes.
pub fn seated_clip() -> Option<(usize, u32)> {
    unsafe { (&*&raw const QUICK).seated_clip() }
}
/// Map Control owns input until Regain Control, even after hiding the map.
pub fn open() -> bool {
    unsafe { (&*&raw const QUICK).locks_control() }
}
/// A hit, a death, a scene gate: `Cancel All`.
pub fn cancel() {
    unsafe {
        (&mut *&raw mut QUICK).cancel();
        HK_MAP_OPEN = 0;
    }
}
const _: () = assert!(SCENE_MAP.len() <= 32 * crate::player_data::MAP_SCENE_WORDS);
/// `VISITED` and `MAPPED` of one scene.
pub fn scene_bits(scene: usize) -> u8 {
    use crate::player_data::{store, PORT_SCENES_MAPPED, PORT_SCENES_VISITED};
    let (word, bit) = (scene / 32, scene % 32);
    if word >= crate::player_data::MAP_SCENE_WORDS {
        return 0;
    }
    let pd = store();
    let on = |field: usize| pd.get(field + word) as u32 >> bit & 1 != 0;
    u8::from(on(PORT_SCENES_VISITED)) * VISITED | u8::from(on(PORT_SCENES_MAPPED)) * MAPPED
}
/// Set `bits` (`VISITED`, `MAPPED`) for one scene; they are never cleared.
pub fn add_scene_bits(scene: usize, bits: u8) {
    use crate::player_data::{store, PORT_SCENES_MAPPED, PORT_SCENES_VISITED};
    let (word, bit) = (scene / 32, scene % 32);
    if word >= crate::player_data::MAP_SCENE_WORDS {
        return;
    }
    let pd = store();
    for (flag, field) in [(VISITED, PORT_SCENES_VISITED), (MAPPED, PORT_SCENES_MAPPED)] {
        if bits & flag != 0 {
            pd.set(
                field + word,
                (pd.get(field + word) as u32 | 1 << bit) as i32,
            );
        }
    }
}
/// `SceneManager.Start`'s `AddSceneMapped`: the scene the Knight has just
/// loaded joins `scenesVisited`, unless its manager leaves that to a map
/// trigger or to its zone (`MAP_AUTO_VISIT`, cooked per scene). A visit never
/// maps anything by itself: only `update_game_map` (a bench rest, a bought
/// map) does, and only with the quill.
// Out of line and at size (dev 8 MiB fit, 12-05): once a scene entry.
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
pub fn visit(scene: usize) {
    let auto = MAP_AUTO_VISIT
        .get(scene / 32)
        .is_some_and(|word| word >> (scene % 32) & 1 != 0);
    if auto {
        add_scene_bits(scene, VISITED);
    }
    // Once per scene load, so a loaded save's counts are published too.
    publish();
}
/// `MapArea::owner` of an area whose map a new save already holds.
pub const OWNED_ALWAYS: u8 = 255;
/// The inventory's Map pane: one owned area at a time, Left and Right moving between them (the source's pane
/// shows the whole world map and zooms to an area; the port draws the area view the quick map draws).
pub struct Pane {
    pub open: bool,
    pub area: u8,
    /// The map has no pane arrows of its own: L1 and R1 move pane.
    pub arrow: i8,
}
impl Pane {
    pub const fn new() -> Self {
        Self { open: false, area: 0, arrow: 0 }
    }
    /// Open on the Knight's own area when its map is owned, else the first owned one.
    pub fn enter(&mut self) {
        self.open = true;
        self.arrow = 0;
        let here = scene_area(unsafe { SCENE }).filter(|&a| area_owned(a));
        self.area = here.or_else(|| (0..MAP_AREAS.len()).find(|&a| area_owned(a))).unwrap_or(0) as u8;
    }
    pub fn step(&mut self, press: u16) -> crate::journal::Step {
        use crate::journal::{Step, CIRCLE, LEFT, RIGHT};
        if press & CIRCLE != 0 {
            self.open = false;
            return Step::Close;
        }
        let dir = i8::from(press & RIGHT != 0) - i8::from(press & LEFT != 0);
        if dir != 0 {
            let n = MAP_AREAS.len() as i8;
            let mut a = self.area as i8;
            for _ in 0..n {
                a = (a + dir).rem_euclid(n);
                if area_owned(a as usize) {
                    break;
                }
            }
            self.area = a as u8;
        }
        Step::Stay
    }
}
/// The scene `prepare` last drew for, which the pane opens on.
static mut SCENE: usize = 0;
/// The inventory offers the Map pane once the Knight has a map.
pub fn pane_owned() -> bool {
    persist::player(persist::HAS_MAP)
}
/// The area map a room belongs to is owned (`PlayerData.HasMapForScene`).
fn area_owned(area: usize) -> bool {
    MAP_AREAS
        .get(area)
        .is_some_and(|a| a.owner == OWNED_ALWAYS || persist::player(u32::from(a.owner)))
}
fn scene_area(scene: usize) -> Option<usize> {
    let room = map_bounds::CELLS.0.get(scene)?.room;
    (room != 255).then(|| MAP_ROOMS[room as usize].area as usize)
}
/// `PlayerData.UpdateGameMap`: with the quill, every visited scene whose area
/// map is owned (`HasMapForScene`) joins `scenesMapped`. Returns whether any did.
// Compiled for size: at a bench and on a purchase.
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
pub fn update_game_map() -> bool {
    if !persist::player(persist::HAS_QUILL) {
        // A map bought without the quill still changes what is owned.
        publish();
        return false;
    }
    let mut changed = false;
    for scene in 0..SCENE_MAP.len() {
        let bits = scene_bits(scene);
        if bits & VISITED != 0 && bits & MAPPED == 0 && scene_area(scene).is_some_and(area_owned) {
            add_scene_bits(scene, MAPPED);
            changed = true;
        }
    }
    publish();
    changed
}
pub fn publish() {
    use crate::player_data::{store, MAP_SCENE_WORDS, PORT_SCENES_MAPPED, PORT_SCENES_VISITED};
    let pd = store();
    let count = |field: usize| {
        (0..MAP_SCENE_WORDS)
            .map(|w| (pd.get(field + w) as u32).count_ones())
            .sum()
    };
    let mut owned = 0;
    for area in 0..MAP_AREAS.len() {
        owned |= u32::from(area_owned(area)) << area;
    }
    unsafe {
        HK_MAP_VISITED = count(PORT_SCENES_VISITED);
        HK_MAP_MAPPED = count(PORT_SCENES_MAPPED);
        HK_MAP_AREAS = owned;
    }
}
/// One tick of `Map Control`. `can_open` is `CanQuickMap` and everything else
/// that owns the Knight (a bench, a panel, the shop); `grounded` closes it
/// (`LEFT GROUND`). Return true only for OPEN INVENTORY MAP.
pub fn tick(bits: u16, can_open: bool, grounded: bool, seated: bool) -> bool {
    let q = unsafe { &mut *(&raw mut QUICK) };
    let down = bits & MAP_BUTTON != 0;
    let allowed = || can_open && ready() && persist::player(persist::HAS_MAP);
    let opened = if seated { q.seated(down, allowed) } else { q.tick(down, grounded, allowed) };
    unsafe {
        if opened && q.open {
            HK_MAP_OPENS = HK_MAP_OPENS.wrapping_add(1);
        }
        HK_MAP_OPEN = u32::from(q.open);
    }
    opened && !q.open
}
pub fn walk(axis: i32, facing: i32) -> i32 {
    unsafe { (&mut *&raw mut QUICK).walk(axis, facing) }
}

#[repr(C, align(4))]
struct Sprite {
    tag: u32,
    mode: u32,
    color: u32,
    xy: u32,
    uv: u32,
    wh: u32,
}
const EMPTY: Sprite = Sprite {
    tag: 0,
    mode: 0,
    color: 0,
    xy: 0,
    uv: 0,
    wh: 0,
};
const CAP: usize = 64;
static mut SPRITES: [Sprite; CAP] = [const { EMPTY }; CAP];
static mut USED: usize = 0;
static mut BACKDROP: QuadGouraudBlended = QuadGouraudBlended::new(
    [(0, 0), (320, 0), (0, 240), (320, 240)],
    [(0, 0, 0); 4],
    BlendMode::Subtract,
);
static mut SHOW_BACKDROP: bool = false;
fn sprite(x: i16, y: i16, t: &MapTex, clut: usize, page: u8) {
    if x >= 320 || y >= 240 || x + (t.w as i16) <= 0 || y + (t.h as i16) <= 0 {
        return;
    }
    unsafe {
        if USED >= CAP {
            return;
        }
        let p = &mut SPRITES[USED];
        USED += 1;
        p.mode = psx_hw::gpu::gp0::draw_mode_from_texpage({
            let (px, py) = if page == 0 {
                MAP_PAGE_XY
            } else {
                MAP_PAGE_2_XY
            };
            TexturePage::new(px, py, TextureDepth::Bit4).uv_word(0) as u32
        });
        p.color = psx_hw::gpu::packet::TEXTURED_RECT | psx_hw::gpu::pack_color(0x80, 0x80, 0x80);
        p.xy = x as u16 as u32 | ((y as u16 as u32) << 16);
        p.uv = t.u as u32
            | ((t.v as u32) << 8)
            | ((Clut::new(MAP_CLUT_XY[clut].0, MAP_CLUT_XY[clut].1).uv_word() as u32) << 16);
        p.wh = t.w as u32 | ((t.h as u32) << 16);
    }
}
/// Compose the open map for the Knight in `scene` at `hero` (Q16 world). The
/// text goes through the dialogue panel's glyphs, so call after
/// `dialogue::prepare`.
#[inline(never)]
// Out of line and at size (dev 8 MiB fit, 12-05): only while the map is up.
#[cfg_attr(not(test), optimize(size))]
pub fn prepare(scene: usize, hero: [i32; 2], pane: Option<u8>) {
    unsafe {
        USED = 0;
        SHOW_BACKDROP = false;
        SCENE = scene;
    }
    if !unsafe { QUICK.open } && pane.is_none() {
        return;
    }
    unsafe {
        SHOW_BACKDROP = true;
        BACKDROP = QuadGouraudBlended::new(
            [(0, 0), (320, 0), (0, 240), (320, 240)],
            [(160, 160, 160); 4],
            BlendMode::Subtract,
        );
    }
    let here = scene_area(scene);
    let Some(area) = pane.map(usize::from).or(here).filter(|&a| area_owned(a)) else {
        let text = NO_MAP;
        crate::dialogue::panel_text(160 - crate::dialogue::panel_width(text) / 2, 112, text);
        unsafe {
            HK_MAP_ROOMS_DRAWN = 0;
            HK_MAP_MARKER = 0;
            HK_MAP_PINS_DRAWN = 0;
        }
        return;
    };
    let a = &MAP_AREAS[area];
    let ox = 160 - a.w / 2;
    let oy = 128 - a.h / 2;
    crate::dialogue::panel_text(
        160 - crate::dialogue::panel_width(a.name) / 2,
        (oy - 22).max(20),
        a.name,
    );
    let quill = persist::player(persist::HAS_QUILL);
    // The second page is restored at the gate into any scene that leaves it alone; drawing it before then
    // would show whatever a scene left there.
    let rooms_ready = a.page == 0 || unsafe { READY_2 };
    let mut drawn = 0;
    let rooms = &MAP_ROOMS[a.first as usize..a.first as usize + a.count as usize];
    let mut shown = [false; 64];
    for (i, room) in rooms.iter().enumerate() {
        let mapped = room.scene != 255 && scene_bits(room.scene as usize) & MAPPED != 0;
        // SetupMap switches the room on; RoughMapRoom picks the sprite.
        if !(room.charted || (quill && mapped)) || !rooms_ready {
            continue;
        }
        shown[i.min(63)] = true;
        drawn += 1;
        match (&room.rough, mapped) {
            (Some(t), false) => sprite(
                ox + room.x + room.rough_dx,
                oy + room.y + room.rough_dy,
                t,
                room_clut(a.page),
                a.page,
            ),
            _ => sprite(
                ox + room.x,
                oy + room.y,
                &room.full,
                room_clut(a.page),
                a.page,
            ),
        }
    }
    let mut pins_drawn = 0;
    let set = |field: u8| persist::player(u32::from(field));
    for pin in MAP_PINS {
        let local = (pin.room as usize).wrapping_sub(a.first as usize);
        if local >= rooms.len() || !set(pin.field) {
            continue;
        }
        if pin.field as usize == crate::player_data::HAS_PIN_COCOON {
            // SetupMap tests this child inside the mapped-room branch. A rough
            // chart or merely visiting the room cannot reveal the cocoon.
            let scene = pin.specific as usize;
            if !rooms_ready
                || !(quill || rooms[local].charted)
                || scene_bits(scene) & MAPPED == 0
                || persist::get(persist::Kind::Cocoon, scene, 0).is_none()
            {
                continue;
            }
        } else if !shown[local.min(63)]
            || (pin.specific != NO_FIELD && !set(pin.specific))
            || (pin.completed != NO_FIELD && set(pin.completed))
        {
            continue;
        }
        sprite(
            ox + pin.x,
            oy + pin.y,
            &MAP_PIN_SPRITES[pin.sprite as usize],
            1,
            0,
        );
        pins_drawn += 1;
    }
    let mut marker = false;
    // Wayward Compass: the Knight's own room only, so not on another area's page.
    if crate::charms::state().equipped(2) && here == Some(area) {
        if let Some(s) = map_bounds::CELLS.0.get(scene).filter(|s| s.room != 255) {
            let room = &MAP_ROOMS[s.room as usize];
            let at = s.marker(hero);
            let b = s.bounds();
            let fx = hk_sim::fixed::mul_div_i32(
                (at[0] - b[0]).clamp(0, b[2] - b[0]),
                room.full.w as i32,
                (b[2] - b[0]).max(1),
            ) as i16;
            let fy = hk_sim::fixed::mul_div_i32(
                (b[3] - at[1]).clamp(0, b[3] - b[1]),
                room.full.h as i32,
                (b[3] - b[1]).max(1),
            ) as i16;
            sprite(
                ox + room.x + fx - (MAP_MARKER.w as i16) / 2,
                oy + room.y + fy - (MAP_MARKER.h as i16) / 2,
                &MAP_MARKER,
                1,
                0,
            );
            marker = true;
        }
    }
    unsafe {
        HK_MAP_ROOMS_DRAWN = drawn;
        HK_MAP_MARKER = u32::from(marker);
        HK_MAP_PINS_DRAWN = pins_drawn;
    }
}
/// OT insertion prepends: the backdrop goes in last so it draws first, under
/// the rooms, and the marker (last composed) goes in first so it draws on top.
pub fn append(ot: &mut OrderingTable<1>) {
    unsafe {
        for i in (0..USED).rev() {
            crate::display::ot_add(ot, 0, &mut SPRITES[i], 5);
        }
        if SHOW_BACKDROP {
            crate::display::ot_add(ot, 0, &mut *(&raw mut BACKDROP), QuadGouraudBlended::WORDS);
        }
    }
}
