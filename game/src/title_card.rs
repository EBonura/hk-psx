//! Area and boss title cards (host/title_cards.py).
//!
//! Entering a scene whose `Area Title Controller` announces an area other than
//! the current one arms the card; a controller that waits for its trigger
//! holds it until the Knight is inside that box; then the source's pause (first
//! visit or later visit) runs and the card fades in, holds and fades out
//! (AreaTitleController.Finish). The current area is PlayerData `currentArea`
//! (the area's AreaTitleController `areaID`, `AREA_IDS`), saved with the game
//! and also written by the Town's `Area Resetter` FSM, so a Continue does not announce
//! the area the save was made in again. A sub-area (King's Pass, the shaman
//! temple) always shows its small card and never becomes the current area, so
//! coming back out of it announces nothing. `Only On Revisit` controllers stay
//! silent until the area has been seen once. Areas seen are kept in the world
//! store, as the source's visited bools are. Bosses call `show_boss` with their
//! own title.
//!
//! The text uses the dialogue font the disc already has for the small lines; the main line is
//! the card strip's glyphs (font_strip.rs `cook_cards`): Perpetua rasterised at 40 px, grid
//! fitted, in bands that sit in VRAM rows 500..511 and are drawn 1:1 as rectangles. A boss card is
//! the original's small capitals at the lower right (TrajanPro-Bold in two sizes, the same strip).
use psx_vram::{Clut, TextureDepth, TexturePage};
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../data/title_cards.rs"
));
use crate::menu::state::{
    CARD_ADVANCES, CARD_BANDS, CARD_BASE, CARD_CHARS, CARD_FIRST, CARD_PAGE_Y, CARD_V0,
    FONT_PAGE_Y, FONT_X, GLYPH_H, GLYPH_W,
};
use crate::persist::{self, Kind};

const NONE: u8 = u8::MAX;
const FADE: u16 = 30;
const HOLD: u16 = 150;
#[derive(Clone, Copy, PartialEq)]
enum Style {
    /// An area's first visit: the source's large title.
    Area,
    /// A later visit: its small title (placed as the large one is).
    Seen,
    Boss,
    Item,
}
/// Ticks a card waits, fades in, stays at full strength and fades out (60 Hz). An area's first
/// visit is the source's `Title Large`: `Area Title Control` waits 0.6 s (Titles Up), then fades it
/// in over 4 s (the FadeGroup's fadeInTime) while its Fleurs Up state waits 4.75 s, and fades it out
/// over 1.5 s. A later visit is `Title Small` (1.5 s in and out), held 6 s from its start. Bosses
/// and item names keep their own timing. A boss's is the original's `Boss Title` (hkref frames of the
/// False Knight): it fades in over 1.4 s, holds 4.5 s and fades out over 1.5 s, starting after the wait
/// the boss's own FSM gives it (`show_boss`'s `delay`).
const fn timing(style: Style) -> (u16, u16, u16, u16) {
    match style {
        Style::Area => (36, 240, 45, 90),
        Style::Seen => (0, 90, 270, 90),
        Style::Boss => (0, 86, 270, 92),
        Style::Item => (0, 3, 252, 8),
    }
}
/// `showing` while an item's name is up rather than a title.
const ITEM: u8 = NONE - 1;
static mut ITEM_NAME: &str = "";
struct State {
    armed: Option<usize>,
    triggered: bool,
    wait: u16,
    showing: u8,
    style: Style,
    /// Ticks a boss's card waits before it begins to fade in (an area's is in `timing`).
    delay: u16,
    age: u16,
    /// The tick a revisit's small card began its quick fade-out at (0: none), and how strong it was.
    cut: u16,
    cut_level: u8,
}
/// Ticks after an area's first-visit card has faded that `Area Title Control` keeps its Titles Down wait
/// (2 s against the 1.5 s fade): the NPCs are inert until it ends (`npcs_inert`).
const AREA_TAIL: u16 = 30;
/// A small card's quick fade-out, in ticks: `Title Small`'s fadeOutTimeFast, 0.5 s. The source runs it
/// when an NPC conversation starts (`Area Title Control`: Visited Appear, NPC CONVO START, Quick
/// Disappear). The first-visit card has no such transition: it stays up through a conversation.
const QUICK: u16 = 30;
static mut STATE: State = State {
    armed: None,
    triggered: false,
    wait: 0,
    showing: NONE,
    style: Style::Area,
    delay: 0,
    age: 0,
    cut: 0,
    cut_level: 0,
};
/// Cards shown, and the title index (plus one) of the last.
#[no_mangle]
pub static mut HK_TITLE_CARDS: u32 = 0;
#[no_mangle]
pub static mut HK_TITLE_CARD: u32 = 0;

fn state() -> &'static mut State {
    unsafe { &mut *(&raw mut STATE) }
}
fn visited(title: u8) -> bool {
    persist::get(Kind::Visited, title as usize, 0).is_some()
}
/// PlayerData `currentArea`: an area's `areaID`, which `Finish` compares with.
fn current_area() -> i32 {
    crate::player_data::store().get(crate::player_data::CURRENT_AREA)
}
fn area_id(title: u8) -> i32 {
    i32::from(AREA_IDS[title as usize])
}
fn show(title: u8, style: Style, delay: u16) {
    let s = state();
    s.showing = title;
    s.style = style;
    s.delay = delay;
    s.age = 0;
    s.cut = 0;
    unsafe {
        HK_TITLE_CARDS = HK_TITLE_CARDS.saturating_add(1);
        HK_TITLE_CARD = title as u32 + 1;
    }
}
/// A scene became current (gate, respawn or load). `Area Title Control`'s global `LEVEL LOADED` goes to
/// `Destroy`, so an area card still up from the last scene is gone, in a shop or any other room; a boss's or
/// an item's card is not that FSM's and goes its own way.
pub fn enter_scene(scene: usize) {
    let s = state();
    s.armed = None;
    if matches!(s.style, Style::Area | Style::Seen) {
        s.showing = NONE;
    }
    if let Some(i) = AREAS.iter().position(|a| a.scene as usize == scene) {
        if AREAS[i].sub_area || area_id(AREAS[i].title) != current_area() {
            s.armed = Some(i);
            s.triggered = AREAS[i].trigger.is_none();
            s.wait = if visited(AREAS[i].title) {
                AREAS[i].visited_ticks
            } else {
                AREAS[i].unvisited_ticks
            };
        }
    }
}
/// A boss's own name card, from the `Titles` sheet (e.g. `FALSE_KNIGHT`), fading in after `delay` ticks.
pub fn show_boss(title: u8, delay: u16) {
    show(title, Style::Boss, delay);
}
/// A pickup's message: the charm or item name its `Shiny Control` shows.
pub fn show_item(name: &'static str) {
    if name.is_empty() {
        return;
    }
    unsafe {
        ITEM_NAME = name;
    }
    show(ITEM, Style::Item, 0);
}
/// A new session or the development reset: nothing announced yet.
pub fn reset() {
    *state() = State {
        armed: None,
        triggered: false,
        wait: 0,
        showing: NONE,
        style: Style::Area,
        delay: 0,
        age: 0,
        cut: 0,
        cut_level: 0,
    };
}
/// While an area's first-visit title is up, the NPCs do not answer: `Area Title Control` sends
/// `BIG TITLE START` when its Fleurs Up state begins (0.6 s in) and `BIG TITLE END` when Titles Down
/// ends, and every `npc_control` goes to its `Inert` state in between (no prompt, no talking). The
/// revisit title sends neither.
#[inline(never)]
pub fn npcs_inert() -> bool {
    let s = state();
    s.showing != NONE && s.style == Style::Area && s.age >= timing(Style::Area).0
}
/// The inventory opened (`INVENTORY OPENED`): every state of `Area Title Control` ends, so the card
/// that is up is gone for good.
pub fn dismiss() {
    state().showing = NONE;
}
/// True while a card is up (a pause or the inventory does not count it down).
pub fn up() -> bool {
    state().showing != NONE
}
/// The card that is up takes its quick fade-out now, whatever its style (the bench's save
/// prompt opens after it, so the two are never drawn together).
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
pub fn quick_out() {
    let s = state();
    if s.showing != NONE && s.cut == 0 {
        (s.cut, s.cut_level) = (s.age.max(1), level(s));
    }
}
/// One simulation tick; `body` is the Knight's box.
pub fn tick(body: [i32; 4]) {
    let s = state();
    if s.showing != NONE {
        s.age += 1;
        let (_, fade_in, hold, fade_out) = timing(s.style);
        let delay = s.delay;
        if s.cut == 0 && s.style == Style::Seen && crate::dialogue::npc_speaking().is_some() {
            (s.cut, s.cut_level) = (s.age, level(s));
        }
        let tail = if s.style == Style::Area { AREA_TAIL } else { 0 };
        if s.age >= delay + fade_in + hold + fade_out + tail || (s.cut != 0 && s.age.saturating_sub(s.cut) >= QUICK) {
            s.showing = NONE;
        }
    }
    let Some(i) = s.armed else { return };
    let area = AREAS[i];
    if !s.triggered {
        let Some(b) = area.trigger else { return };
        if !(body[0] <= b[2] && body[2] >= b[0] && body[1] <= b[3] && body[3] >= b[1]) {
            return;
        }
        s.triggered = true;
    }
    if s.wait > 0 {
        s.wait -= 1;
        return;
    }
    s.armed = None;
    // AreaTitleController.Finish: a sub-area's small card, the current area untouched.
    if area.sub_area {
        show(area.title, Style::Seen, timing(Style::Seen).0);
        return;
    }
    let seen = visited(area.title);
    if (area.only_on_revisit && !seen) || area_id(area.title) == current_area() {
        return;
    }
    crate::player_data::store().set(crate::player_data::CURRENT_AREA, area_id(area.title));
    persist::set(Kind::Visited, area.title as usize, 0, 1);
    let style = if seen { Style::Seen } else { Style::Area };
    show(area.title, style, timing(style).0);
}
/// The first column of a line centred on `centre`.
fn start_x(width: i16, centre: i16) -> i16 {
    centre - width / 2
}
/// One rectangle of the frame's card, in the panels' packet table (`dialogue::raw_rect`): `wh`
/// and `uv` as the GPU packs them. The most a card draws is a small line's letters and the main
/// line's bands (two or three a glyph): Dirtmouth with The Fading Town is the worst, and a charm
/// name is at most 17.
fn rect(x: i16, y: i16, tpage: u16, uv: u32, wh: u32, level: u8) {
    crate::dialogue::raw_rect(x, y, tpage, psx_hw::gpu::packet::TEXTURED_RECT
            | psx_hw::gpu::packet::SEMI_TRANSPARENT
            | u32::from(level) * 0x0001_0101, uv, wh);
}
/// A small line, in the dialogue font, centred on `centre`.
fn line(text: &str, y: i16, level: u8, centre: i16) {
    let width: i16 = text.bytes().map(|b| crate::dialogue::advance(b)).sum();
    line_at(text, start_x(width, centre), y, level);
}
/// A small line from column `x`. A glyph-sized rectangle samples texel for texel: exact.
fn line_at(text: &str, x: i16, y: i16, level: u8) {
    let mut x = x;
    for b in text.bytes() {
        let i = (b - 32) as usize;
        if b != b' ' {
            let u = crate::dialogue::glyph_u(i) as u8;
            let v = crate::dialogue::glyph_v(i) as u8;
            let clut = Clut::new(320, 481).uv_word();
            // Added to the view: the glyph palette is semi-transparent (font_strip.rs).
            let tpage = TexturePage::new(FONT_X, FONT_PAGE_Y, TextureDepth::Bit4).uv_word(1);
            rect(
                x,
                y,
                tpage,
                u32::from(u) | (u32::from(v) << 8) | (u32::from(clut) << 16),
                GLYPH_W as u32 | ((GLYPH_H as u32) << 16),
                level,
            );
        }
        x += crate::dialogue::advance(b);
    }
}
/// An item's message: the original's, at the lower left (hkref frames of the City Crest: its name
/// starts 7.5 % of the width across, its middle 77 % down the picture).
const ITEM_X: i16 = 72;
const ITEM_Y: i16 = 177;
/// A space in the card font: a quarter of its em.
const CARD_SPACE: i16 = 10;
/// The strip's glyph for a character (a boss's has bit 7 set). The strip's characters are sorted,
/// and a linear search over them is folded into a 212 entry table of words by the compiler.
#[inline(never)]
fn card_glyph(b: u8) -> Option<usize> {
    CARD_CHARS.binary_search(&b).ok()
}
/// A space in a boss card's small capitals.
const BOSS_SPACE: i16 = 5;
/// The right edge of a boss card's lines and the baseline of its main line: the original's lower
/// right, 94 % of the width across and (the card sits under the floor line) a little above the
/// bottom edge. A card with a line below the main one lifts it so that line stays on screen.
const BOSS_RIGHT: i16 = 300;
const BOSS_BASE: i16 = 214;
const BOSS_LINE_GAP: i16 = 12;
/// A line in the card font: each glyph is a few rectangles of the strip (a band of it each), drawn
/// 1:1 from the pen position with the top of the line at `y`. An area's is centred on `anchor`; a
/// boss's is in small capitals (the strip's glyphs keyed with bit 7 set: a capital of the source text
/// is a full capital, a lowercase letter its small capital) and ends at `anchor`.
#[inline(never)] // `frame::render` is large enough already.
fn big_line(text: &str, y: i16, level: u8, anchor: i16, boss: bool) {
    let (key, space) = if boss { (0x80, BOSS_SPACE) } else { (0, CARD_SPACE) };
    let glyph = |b: u8| card_glyph(b | key);
    let width: i16 = text.bytes().map(|b| glyph(b).map_or(space, |i| CARD_ADVANCES[i] as i16)).sum();
    let mut x = if boss { anchor - width } else { start_x(width, anchor) };
    let clut = Clut::new(320, 481).uv_word();
    for b in text.bytes() {
        let Some(i) = glyph(b) else {
            x += space;
            continue;
        };
        for band in &CARD_BANDS[CARD_FIRST[i] as usize..CARD_FIRST[i + 1] as usize] {
            let (page, u) = (band.x / 256, band.x % 256);
            let tpage = TexturePage::new(page * 64, CARD_PAGE_Y, TextureDepth::Bit4).uv_word(1);
            rect(
                x + i16::from(band.dx),
                y + i16::from(band.dy),
                tpage,
                u32::from(u) | (u32::from(CARD_V0 + band.v) << 8) | (u32::from(clut) << 16),
                u32::from(band.w) | (u32::from(band.h) << 16),
                level,
            );
        }
        x += CARD_ADVANCES[i] as i16;
    }
}
/// How strong the card is now, 0 to 128.
fn level(s: &State) -> u8 {
    if s.cut != 0 {
        return (u16::from(s.cut_level) * (QUICK - s.age.saturating_sub(s.cut).min(QUICK)) / QUICK) as u8;
    }
    let (_, fade_in, hold, fade_out) = timing(s.style);
    let age = s.age.saturating_sub(s.delay);
    (if age < fade_in {
        age * 128 / fade_in
    } else if age < fade_in + hold {
        128
    } else {
        (fade_in + hold + fade_out).saturating_sub(age) * 128 / fade_out
    }) as u8
}
/// Compose this frame's card, if any, into the panels' packet table: call after `dialogue::prepare`,
/// which empties it. A paused game shows none: its clock is stopped, and the
/// pause pages are drawn over the view rather than in an opaque box that used to hide the card.
pub fn prepare(paused: bool) {
    if !paused {
        npc_prepare();
    }
    let s = state();
    if s.showing == NONE || paused {
        return;
    }
    let level = level(s);
    if level == 0 {
        return;
    }
    if s.style == Style::Item {
        line_at(unsafe { ITEM_NAME }, ITEM_X, ITEM_Y, level);
        return;
    }
    let [sup, main, sub] = TITLES[s.showing as usize];
    if s.style == Style::Boss {
        let base = if sub.is_empty() { BOSS_BASE } else { BOSS_BASE - BOSS_LINE_GAP };
        let top = base - CARD_BASE;
        if !sup.is_empty() {
            big_line(sup, top - BOSS_LINE_GAP, level, BOSS_RIGHT, true);
        }
        big_line(main, top, level, BOSS_RIGHT, true);
        if !sub.is_empty() {
            big_line(sub, top + BOSS_LINE_GAP, level, BOSS_RIGHT, true);
        }
        return;
    }
    // An area's card is the one at the top centre.
    let (y, centre) = (46, 160);
    if !sup.is_empty() {
        line(sup, y, level, centre);
    }
    big_line(main, y + 16, level, centre, false);
    if !sub.is_empty() {
        line(sub, y + 16 + 42, level, centre);
    }
}

/// The NPC title (`Area Title` with `NPC Title` set): the speaker's name, up while their conversation is (`Convo
/// Choice` raises it, `NPC TITLE DOWN` at box down takes it away). Its own state, beside the area card's: the
/// source holds it with no timer, and an area card cut by the same conversation goes its own way.
static mut NPC: Option<&'static [&'static str; 3]> = None;
static mut NPC_AGE: u8 = 0;
#[no_mangle]
pub static mut HK_NPC_TITLE: u32 = 0;
/// One tick: `talking` is whether an NPC's conversation is up in `scene`. The title follows it.
pub fn npc_tick(scene: usize, talking: bool) {
    unsafe {
        // Cornifer's waits for his introduction (`mapper::shows_title`).
        let held = crate::mapper::speaking().is_some() && !crate::mapper::shows_title();
        if talking && NPC.is_none() && !held {
            NPC = crate::menu_text::npc_title(scene, crate::dialogue::npc_speaking());
            NPC_AGE = 0;
            HK_NPC_TITLE = NPC.map_or(0, |_| scene as u32 + 1);
        } else if !talking && NPC.is_some() {
            NPC = None;
            HK_NPC_TITLE = 0;
        }
        NPC_AGE = NPC_AGE.saturating_add(1);
    }
}
/// The NPC title at the top centre, the main line in the menus' capitals, faded in over a quarter second.
fn npc_prepare() {
    let Some(&[sup, main, sub]) = (unsafe { NPC }) else {
        return;
    };
    let level = (u16::from(unsafe { NPC_AGE }) * 8).min(0x80) as u8;
    let (y, centre) = (30, 160);
    if !sup.is_empty() {
        line(sup, y, level, centre);
    }
    crate::dialogue::caps_text(centre - crate::dialogue::caps_width(main) / 2, y + 14, main, level);
    if !sub.is_empty() {
        line(sub, y + 34, level, centre);
    }
}
