//! Original tablet and NPC text/Perpetua font; bounded PS1 panel adaptation.
use psx_gpu::{
    material::BlendMode,
    ot::OrderingTable,
    prim::{QuadGouraudBlended, RectFlat},
};
use crate::menu::state::{
    CAPS_H, CAPS_PER_ROW, CAPS_V0, CAPS_W, COIN_CELL, FONT_X,
    FONT_PAGE_Y, FONT_V0, GLYPH_H, GLYPH_PER_ROW, GLYPH_ROW_PITCH, GLYPH_U0, GLYPH_W,
};
use psx_hw::gpu::{gp0, packet};
use psx_vram::{upload_bytes, Clut, TextureDepth, TexturePage, VramRect};
#[path = "item_card.rs"]
mod item_card_state;
pub use item_card_state::{card_hold, card_modal, card_tick, get_item_card};
use item_card_state::{CARD_LINES, CARD_NAME, CARD_PIECES};
#[path = "npc_state.rs"]
mod npc_state;
#[path = "read_state.rs"]
mod read_state;
use npc_state::{Convo, Cursors, Effect, NpcChoice, NpcConversation, NpcLines, Pred, Progress, Test};
use read_state::{ReadPoint, State};
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../data/read_points.rs"
));
/// A cooked choice row's PlayerData field, by its original name: a name `player_data` has no row
/// for fails the build here (add the row, append only).
const fn field(name: &str) -> u16 {
    let field = crate::player_data::find(name);
    assert!(field < crate::player_data::COUNT, "a cooked NPC choice names a field player_data lacks");
    field as u16
}
/// A line of a room module's cooked text (data/npc_lines.rs `T`): `len` bytes from `at`, ASCII the cook checked.
const fn t(text: &'static [u8], at: usize, len: usize) -> &'static str {
    let (_, rest) = text.split_at(at);
    let (line, _) = rest.split_at(len);
    // SAFETY: host/npc_dialogue.py writes printable ASCII only, and cuts lines on its own offsets.
    unsafe { core::str::from_utf8_unchecked(line) }
}
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../data/npc_lines.rs"));
/// Each module's table, from inside the module (host/code_modules.py MODULES `npc_town`, `npc_rooms`). Only module
/// code may hold a module's address (the publisher refuses a resident one), so the address goes through `black_box`:
/// a function that returns a constant is otherwise folded into its caller, which would then hold it.
#[inline(never)]
fn npc_town_here() -> &'static [NpcLines] {
    core::hint::black_box(&npc_town::LINES)
}
#[inline(never)]
fn npc_rooms_here() -> &'static [NpcLines] {
    core::hint::black_box(&npc_rooms::LINES)
}
#[inline(never)]
fn npc_shop_here() -> &'static [NpcLines] {
    core::hint::black_box(&npc_shop::LINES)
}
/// A shop window tile for the animation cache (shop_art::coded, in the shop module): the call stays here, in a resident
/// function of its own, so the cache's upload path never inlines a call into the module.
#[inline(never)]
pub(crate) fn shop_tile(index: usize) -> Option<(&'static [u8], usize, u16, u16)> {
    if crate::modules::loaded(crate::modules::SHOP) { crate::shop_art::coded(index) } else { None }
}
/// The talkable NPCs of the room the Knight is in: the table of the conversation module it carries, else the few
/// resident ones (a room whose pool has no room for the shared module). Never inlined: a caller in another module
/// (the shop's counter, `met_at_counter`) would otherwise call into these modules from its own.
#[inline(never)]
fn npc_lines() -> &'static [NpcLines] {
    if crate::modules::here(crate::modules::NPC_TOWN) {
        npc_town_here()
    } else if crate::modules::here(crate::modules::NPC_ROOMS) {
        npc_rooms_here()
    } else if crate::modules::here(crate::modules::SHOP) {
        npc_shop_here()
    } else {
        &npc_resident::LINES
    }
}
/// What a choice row reads and writes outside the conversation state: the one PlayerData store,
/// the spell levels and the areas the title cards have marked seen.
struct World;
impl Progress for World {
    fn holds(&self, pred: Pred) -> bool {
        use crate::player_data as pd;
        match pred {
            Pred::Field(field) => pd::store().get(field as usize) != 0,
            Pred::FieldIs(field, value) => pd::store().get(field as usize) == value,
            // `hasSpell`: Vengeful Spirit, Desolate Dive or Howling Wraiths at any level.
            Pred::Spell => (pd::FIREBALL_LEVEL..pd::FIREBALL_LEVEL + 3).any(|f| pd::store().get(f) > 0),
            Pred::Visited(title) => {
                crate::persist::get(crate::persist::Kind::Visited, title as usize, 0).is_some()
            }
            // The cursor and the latches are `Convo`'s own.
            Pred::Cursor(_) | Pred::Latch(_) => false,
        }
    }
    fn read(&self, field: u16) -> i32 {
        crate::player_data::store().get(field as usize)
    }
    fn write(&mut self, field: u16, value: i32) {
        crate::player_data::store().set(field as usize, value);
        // HK_WORLD_PLAYER carries the low ids (metIselda) for the routes.
        crate::persist::publish();
    }
}
// Two panels, one pad. The tablet reader and the NPC panel each name the bits
// they answer, so a divergence would silently give one of them the wrong button.
const _: () = assert!(
    npc_state::UP == read_state::UP
        && npc_state::DOWN == read_state::DOWN
        && npc_state::CROSS == read_state::CROSS
        && npc_state::CIRCLE == read_state::CIRCLE
);
const _: () = {
    use crate::input::bind::*;
    assert!(npc_state::CONTINUE == (JUMP | ATTACK | CAST | DASH | SUPER_DASH | DREAM_NAIL
        | QUICK_MAP | QUICK_CAST | INVENTORY | PAUSE));
};
/// The longest chain in a cooked table, for the bound below: the conversations a cursor can
/// name. An NPC with choice rows moves its cursor only through their `Effect::Cursor`, and the
/// conversations past its chain are the rows' own.
const fn longest_chain(lines: &[NpcLines]) -> usize {
    let (mut i, mut most) = (0, 0);
    while i < lines.len() {
        let choices = lines[i].choices;
        let mut chain = if choices.is_empty() { lines[i].conversations.len() } else { 1 };
        let mut row = 0;
        while row < choices.len() {
            let mut e = 0;
            while e < choices[row].effects.len() {
                if let Effect::Cursor(at) = choices[row].effects[e] {
                    if at as usize + 1 > chain {
                        chain = at as usize + 1;
                    }
                }
                e += 1;
            }
            row += 1;
        }
        if chain > most {
            most = chain;
        }
        i += 1;
    }
    most
}
// A cursor is CURSOR_BITS wide and the word holds MAX_SLOTS of them, so a table
// past either bound would wrap one NPC's progress into the next one's. The cook
// refuses first; this is what stops a stale generated table from linking.
const fn slots_fit(lines: &[NpcLines]) -> bool {
    let mut i = 0;
    while i < lines.len() {
        if lines[i].slot as usize >= npc_state::MAX_SLOTS {
            return false;
        }
        i += 1;
    }
    true
}
const _: () = assert!(slots_fit(&npc_town::LINES) && slots_fit(&npc_rooms::LINES) && slots_fit(&npc_resident::LINES) && slots_fit(&npc_shop::LINES));
const _: () = assert!(longest_chain(&npc_town::LINES) <= npc_state::MAX_CONVERSATIONS);
const _: () = assert!(longest_chain(&npc_rooms::LINES) <= npc_state::MAX_CONVERSATIONS);
const _: () = assert!(longest_chain(&npc_resident::LINES) <= npc_state::MAX_CONVERSATIONS);
const _: () = assert!(longest_chain(&npc_shop::LINES) <= npc_state::MAX_CONVERSATIONS);
static mut STATE: State = State::new();
#[no_mangle]
pub static mut HK_READ_SOURCE: u32 = 0;
#[no_mangle]
pub static mut HK_READ_PAGE: u32 = 0;
#[no_mangle]
pub static mut HK_READ_OPENED: u32 = 0;
#[no_mangle]
pub static mut HK_READ_CLOSED: u32 = 0;
/// Glyph and art packets a frame can hold. The worst screen is the charm board (tests/charms_runtime
/// counts 357 for the longest name and description, spaces included, with every ring, circle and
/// the vessel's glow). The busiest journal page uses about 460 rectangles.
/// One extra packet covers the partial wallet group without reducing the 480 slots.
pub(crate) const CAP: usize = 480;
#[path = "glyph_packets.rs"]
mod glyph_packets;
const _: () = assert!(CAP % glyph_packets::GROUP == 0);
type Glyphs = glyph_packets::Packets<{ CAP / glyph_packets::GROUP + 1 }>;
static mut GLYPHS: Glyphs = Glyphs::new();
/// The packets from here on are the renderer's extra packet pages until a panel needs them
/// (render::return_pages): the HUD's wallet and a prompt fit in the ones before.
const LENT_FROM: usize =
    CAP / glyph_packets::GROUP + 1 - (crate::render::LENT_PAGES * crate::render::PAGE_STRIDE).div_ceil(glyph_packets::PACKET_WORDS);
const _: () = assert!(LENT_FROM * glyph_packets::GROUP >= 36);
pub(crate) fn lent_pages() -> *mut u32 {
    unsafe { (*(&raw mut GLYPHS)).tail(LENT_FROM) }
}
/// Whether the last frame composed left the lent packets alone.
pub(crate) fn pages_free() -> bool {
    unsafe { (*(&raw const GLYPHS)).used() <= LENT_FROM * glyph_packets::GROUP }
}
/// The next glyph's words, taken back from the renderer first if they are lent.
#[inline(never)]
fn glyph() -> &'static mut glyph_packets::Glyph {
    unsafe {
        let glyphs = &mut *(&raw mut GLYPHS);
        if glyphs.used() == LENT_FROM * glyph_packets::GROUP {
            crate::render::return_pages();
        }
        glyphs.next()
    }
}
/// Four for the panels; the HUD reminder (reminder.rs) appends its button after them.
const BOX_CAP: usize = 8;
static mut BOXES: [RectFlat; BOX_CAP] = [const { RectFlat::new(0, 0, 0, 0, 0, 0, 0) }; BOX_CAP];
/// The ornate panel's backboard: a 3x3 grid of translucent quads, flat in the
/// middle and fading out at every edge.
static mut BACKBOARD: [QuadGouraudBlended; BACKBOARDS] = [const {
    QuadGouraudBlended::new([(0, 0); 4], [(0, 0, 0); 4], BlendMode::Subtract)
}; BACKBOARDS];
/// Backboard quads a frame can carry: the charm board's black, nine of purple glow and two of
/// light behind the chosen slot.
const BACKBOARDS: usize = 12;
static mut BACKBOARD_COUNT: usize = 0;
static mut BOX_COUNT: usize = 0;
/// The vblank the panel now up first appeared at, and the vblank of the last frame that drew one.
static mut OPENED: u32 = 0;
static mut SEEN: u32 = 0;
/// Which screen that was, so a change of page (pause list to its controls) starts the sequence again.
static mut KIND: u8 = 0;
/// `up_age`'s last answer.
static mut AGE: u8 = 255;
/// The page being typed (the address of its lines) and its reveal clock.
static mut PAGE: (usize, read_state::Reveal) = (0, read_state::Reveal::new(0));
/// Rebuilt line slices live on the stack. Keep only the character count
/// between the draw and input ticks. Zero means no speech page is ready.
static mut DYNAMIC_LENGTH: u16 = 0;
/// How far the part being drawn has faded in, 0 to 128 (128: as it is), applied to every glyph, art
/// piece and coin drawn.
static mut FADE: u8 = 128;
/// Characters of the page's text to draw, spaces counted; no limit when it is `u16::MAX`.
static mut TYPED: u16 = u16::MAX;
/// The arrow or stop waits for the page's last character.
static mut NO_ICON: bool = false;
/// Lines of the box drawn last (0: none to fade out), and, while that box fades out after its
/// panel closed, the vblanks it has been going plus one.
static mut LAST_ROWS: u8 = 0;
static mut CLOSE: u8 = 0;
/// Frames `prepare` has composed, and the one that last drew a panel.
static mut FRAME: u32 = 0;
static mut SEEN_FRAME: u32 = 0;
/// Vblanks the panel on screen has been up, saturating. A frame draws a new panel's first when the
/// frame before it drew none. Counted in frames, not vblanks: a heavy room's frame takes five vblanks
/// (Fungus1_08), and a vblank limit restarted every pause page there each frame, so its text never faded in.
pub(crate) fn up_age(kind: u8) -> u8 {
    let now = psx_rt::interrupts::vblank_count();
    unsafe {
        if FRAME.wrapping_sub(SEEN_FRAME) > 1 || KIND != kind {
            (OPENED, PAGE.0, KIND) = (now, 0, kind);
        }
        (SEEN, SEEN_FRAME) = (now, FRAME);
        AGE = now.wrapping_sub(OPENED).min(255) as u8;
        AGE
    }
}
/// The box of a panel that closed fading out, for the 18 vblanks after it. False once it is gone.
fn closing() -> bool {
    unsafe {
        let gone = psx_rt::interrupts::vblank_count().wrapping_sub(SEEN);
        if LAST_ROWS == 0 || gone > 20 {
            LAST_ROWS = 0;
            return false;
        }
        // Without the ornaments in this frame's working set the box would be the plain fallback.
        if !crate::dialogue_art::prepared() {
            return false;
        }
        (CLOSE, NO_ICON) = (gone.min(18) as u8 + 1, true);
        ornate_frame(LAST_ROWS.into(), Under::Stop, false);
        (CLOSE, NO_ICON) = (0, false);
        true
    }
}
/// Vblanks the screen drawn this frame has been up (the charm board times its icons by it).
pub(crate) fn panel_age() -> u8 {
    unsafe { AGE }
}
/// 0 to 128 over `len` vblanks from `start`.
#[inline(never)]
pub(crate) fn ramp(age: u8, start: u8, len: u8) -> u8 {
    (u16::from(age.saturating_sub(start).min(len)) * 128 / u16::from(len)) as u8
}
/// `gain` under the current fade.
pub(crate) fn faded(gain: u8) -> u8 {
    (u16::from(gain) * u16::from(unsafe { FADE }) >> 7) as u8
}
pub fn upload() {
    // The glyph sheet itself is the title's (menu::restore uploads it from the
    // boot art chunk), and nothing between the title and play writes it over.
    // The charm board's own resident CLUTs ride with the panel font rather than
    // taking a second call site in `main`, which is at the MIPS branch limit.
    crate::charms::upload();
}
static mut CONVO: Convo = Convo::new();
/// The scene loads again where it was (a death respawn): the conversations' FSM-local latches start over.
pub fn reload_scene() {
    unsafe { (*(&raw mut CONVO)).reload_scene() };
    crate::shaman::reload_scene();
}
/// Every cooked NPC's conversation cursor. `save.rs` carries the word so it
/// survives a quit, the way the source's own metElderbug does.
static mut CURSORS: Cursors = Cursors::new();
#[no_mangle]
pub static mut HK_NPC_SOURCE: u32 = 0;
#[no_mangle]
pub static mut HK_NPC_PAGE: u32 = 0;
#[no_mangle]
pub static mut HK_NPC_OPENED: u32 = 0;
/// The open conversation, its index in the NPC's cooked list plus one (0: none open). For
/// Elderbug the list is the chain, then the choice rows' own in their priority order
/// (`.hkpsx/npc-lines.json` `choice`).
#[no_mangle]
pub static mut HK_NPC_CONVERSATION: u32 = 0;
/// `CURSORS` as one word, for the replay watches.
#[no_mangle]
pub static mut HK_NPC_MET: u32 = 0;
/// Source PlayerData `metElderbug`, projected from the slot the cook found it
/// in, for the town-elderbug route that asserts it by name.
#[no_mangle]
pub static mut HK_MET_ELDERBUG: u32 = 0;
fn publish_cursors() {
    unsafe {
        HK_NPC_MET = CURSORS.bits();
        HK_MET_ELDERBUG = MET_ELDERBUG_SLOT.map_or(0, |slot| u32::from(CURSORS.get(slot) > 0));
    }
}
/// A counter's `Intro Msg` played in place of its keeper's `Meet` (game/src/shop.rs): the keeper whose first
/// conversation ends at that counter's shelf (`To Shop`) moves past it, as the source's `metIselda` test would, so
/// talking to her afterwards is her next conversation rather than the meeting again.
#[cfg(not(test))]
pub fn met_at_counter(scene: usize) {
    for npc in npc_lines().iter().filter(|n| n.scene == scene) {
        if npc.conversations.first().is_some_and(|c| c.shop) {
            unsafe {
                if CURSORS.get(npc.slot) < 1 {
                    CURSORS.set(npc.slot, 1);
                }
            }
        }
    }
    publish_cursors();
}
/// The whole persistent word, for the bench save record.
pub fn met_bits() -> u32 {
    unsafe { CURSORS.bits() }
}
/// Restore it from a loaded record.
pub fn restore_met(bits: u32) {
    unsafe {
        CURSORS = Cursors::from_bits(bits);
    }
    publish_cursors();
}
/// A panel owns the Knight: a tablet, a conversation, Cornifer's, or the quick
/// map, which the source runs with control relinquished and pause disabled.
pub fn prevents_cast() -> bool {
    unsafe { CONVO.prevents_cast() }
}
// Out of line: called from a dozen sites a tick, inlined it was 2.9 KB of resident code (fit, 12-05).
#[inline(never)]
pub fn open() -> bool {
    crate::game_map::open() || other_panel_open()
}
/// Quick Map has a dedicated horizontal movement state. Any other panel
/// still takes movement away, including a boss cutscene.
#[inline(never)]
pub fn other_panel_open() -> bool {
    #[cfg(feature = "hornet")]
    if crate::enemies::hero_locked() {
        return true;
    }
    (unsafe { STATE.open() || CONVO.open() || (*(&raw const WALK)).is_some() })
        || card_modal()
        || crate::mapper::open()
        || crate::sly::open()
        || crate::salubra::open()
        || crate::hunter::open()
        || crate::jiji::open()
        || crate::toll::open()
        || crate::stag::open()
        || crate::shaman::open()
}
// Out of line: called from a dozen sites a tick, inlined it was 2.9 KB of resident code (fit, 12-05).
#[inline(never)]
pub fn consumes_actions() -> bool {
    (unsafe { STATE.consumes_actions() || CONVO.consumes_actions() || (*(&raw const WALK)).is_some() })
        || card_modal()
        || crate::mapper::consumes_actions()
        || crate::sly::consumes_actions()
        || crate::salubra::consumes_actions()
        || crate::hunter::consumes_actions()
        || crate::jiji::consumes_actions()
        || crate::toll::consumes_actions()
        || crate::stag::consumes_actions()
        || crate::game_map::open()
        || crate::shaman::consumes_actions()
}
pub fn hero_damaged() {
    unsafe {
        if CONVO.active.is_some() {
            CONVO.regain_control(npc_lines());
        }
    }
    cancel();
}
pub fn cancel() {
    unsafe {
        if STATE.open() {
            HK_READ_CLOSED += 1;
        }
        STATE.cancel();
        HK_READ_SOURCE = 0;
        CONVO.cancel();
        WALK = None;
        HK_NPC_SOURCE = 0;
        HK_NPC_PAGE = 0;
        HK_NPC_CONVERSATION = 0;
    }
    crate::mapper::cancel();
    crate::sly::cancel();
    crate::salubra::cancel();
    crate::hunter::cancel();
    crate::jiji::cancel();
    crate::toll::cancel();
    crate::stag::cancel();
    crate::game_map::cancel();
    crate::shaman::cancel();
}
pub fn reset() {
    item_card_state::reset();
    unsafe {
        STATE = State::new();
        HK_READ_SOURCE = 0;
        HK_READ_PAGE = 0;
        CONVO = Convo::new();
        WALK = None;
        ZOTE = None;
        CURSORS = Cursors::new();
        HK_NPC_SOURCE = 0;
        HK_NPC_PAGE = 0;
    }
    crate::mapper::cancel();
    crate::sly::cancel();
    crate::salubra::cancel();
    crate::hunter::cancel();
    crate::jiji::cancel();
    crate::toll::cancel();
    crate::stag::cancel();
    crate::game_map::cancel();
    crate::scene_triggers::reset();
    publish_cursors();
}
pub fn tick(
    scene: usize,
    player: &hk_sim::Player,
    params: hk_sim::Params,
    eligible: bool,
    bits: u16,
) {
    let body = [
        player.x - params.half_width,
        player.y + params.bottom,
        player.x + params.half_width,
        player.y + params.top,
    ];
    // One panel at a time: a tablet cannot open behind an open conversation.
    let eligible = eligible && unsafe { !CONVO.open() };
    unsafe {
        STATE.set_needs(crate::world::needs_met());
        let e = STATE.step_at(POINTS, scene, body, eligible, bits, psx_rt::interrupts::vblank_count());
        HK_READ_OPENED += u32::from(e.opened);
        HK_READ_CLOSED += u32::from(e.closed);
        HK_READ_SOURCE = STATE.active.map_or(0, |i| POINTS[i].source_id);
        HK_READ_PAGE = STATE.page as u32;
    }
}
/// The open conversation's tree runs `Hero Look`: the Knight looks up (1) or down (-1) at the speaker until
/// `Box Down`; 0 when it does not.
pub fn hero_look() -> i8 {
    // The custom FSMs bypass CONVO. Cornifer, Salubra and Stag Listen
    // use Hero Look, Jiji uses Hero Anim, and all five tolls use Box Up.
    if crate::mapper::open() || crate::salubra::open() || crate::toll::open()
        || crate::stag::listening() || crate::jiji::hero_looking_up()
    {
        return 1;
    }
    unsafe { CONVO.active.and_then(|i| npc_lines().get(i)).map_or(0, |n| n.look) }
}
/// The NPC whose conversation is open, by its cooked source object id.
pub fn npc_speaking() -> Option<u32> {
    unsafe { CONVO.active.and_then(|i| npc_lines().get(i)).map(|n| n.source_id) }
        .or_else(crate::mapper::speaking)
        .or_else(crate::sly::speaking)
        .or_else(crate::salubra::speaking)
        .or_else(crate::hunter::speaking)
        .or_else(crate::jiji::speaking)
}
/// A speaker may keep working through the first exchange. Age the talk clip
/// from its own start, independent of the room clock.
pub fn talk_age(source: u32, clock: u32) -> Option<u32> {
    // Jiji has no talk clip: he stands on the side he last turned to.
    if npc_speaking() != Some(source) || source == crate::jiji::JIJI_SOURCE {
        return None;
    }
    unsafe {
        if CONVO.active.is_some() {
            CONVO.talk_age()
        } else if source == crate::journal::HUNTER_SOURCE {
            // The Hunter has Eyes Idle in all three slots.
            Some(clock)
        } else {
            Some(crate::npc_pose::talk_age())
        }
    }
}
/// Buzzer 1 speaks before Zote introduces himself. Only Buzzer 1 B (the second page)
/// and Buzzer 2 raise his title. The speaker is active throughout, including the first page.
pub fn npc_title_visible() -> bool {
    match npc_speaking() {
        None => false,
        // `Meet 2` raises Jiji's, after the first line.
        Some(crate::jiji::JIJI_SOURCE) if crate::jiji::unnamed() => false,
        Some(_) if crate::salubra::unnamed() => false,
        Some(ZOTE_SOURCE) => unsafe { matches!(ZOTE, None) || CONVO.entry != 0 || CONVO.page != 0 },
        Some(_) => true,
    }
}

// Zote's prefab is spawned by the King's death sequence at the actual landing position.
// Only his conversation cursor survives leaving the scene. The trigger and Prompt Marker
// are local to the prefab, unlike the world coordinates of every placed NPC.
use hk_sim::vengefly_king::{Clip as ZoteClip, RescuedZote as Zote};
static mut ZOTE: Option<Zote> = None;

pub fn seat_zote(at: Option<[i32; 2]>) {
    unsafe { ZOTE = at.map(Zote::new) }
}
pub fn zote_pose() -> Option<(ZoteClip, u32)> {
    unsafe { ZOTE.map(|z| z.pose) }
}

/// A scene has loaded: the NPCs that read PlayerData once as their scene
/// loads decide whether they are there (Sly's `Active?`, Cornifer's `Init`).
// Out of line and at size (dev 8 MiB fit, 12-05): once a scene entry.
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
pub fn npc_enter_scene(scene: usize) {
    unsafe {
        ZOTE = None;
        CONVO.approach = None;
        WALK = None;
    }
    crate::npc_pose::enter_scene(scene);
    crate::sly::enter_scene(scene);
    crate::mapper::enter_scene(scene);
    crate::stag::enter_scene(scene);
    crate::hunter::enter_scene();
}
/// Whether a cooked NPC of this scene had left when it loaded: neither drawn
/// nor talked to.
pub fn npc_gone(scene: usize, source: u32) -> bool {
    // `DeactivateIfPlayerdataFalse`: Zote sits in Dirtmouth once the Vengefly King's fight left him alive.
    let zote = scene == crate::jiji::DOOR_SCENE
        && source == crate::npc_pose::ZOTE_TOWN
        && !crate::player_data::store().flag(crate::player_data::ZOTE_RESCUED_BUZZER);
    zote || crate::sly::gone(scene, source) || crate::mapper::gone(scene, source)
}
pub use npc_state::{Approach, WALK_SPEED as NPC_WALK_SPEED};

/// Where the Knight stands before a prompt outside the NPC tables answers (host/npc_dialogue.py `cook_approaches`): the object's
/// x in 1/64 unit and its y, `Move To Offset` in 1/32, and the side (1 left, 2 right) or a counter (4, 8 facing right).
struct Spot {
    scene: u8,
    y: u8,
    x: u16,
    offset: u8,
    flags: u8,
}
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../data/approaches.rs"));
/// The walk of such a prompt, and the pad bits of the last tick.
static mut WALK: Option<npc_state::Approach> = None;
static mut WALK_BITS: u16 = 0;
/// Prompts answered by a walk, for routes.
#[no_mangle]
pub static mut HK_APPROACHES: u32 = 0;

/// `Take Control`, `Check Proximity`: a fresh Up or Down on a prompt whose object walks the Knight starts the walk, and the prompt's
/// own module sees UP go down once he stands there. Returns the pad the modules read this tick. `counter` is whether the
/// prompt up is a shop's.
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
pub fn approach(scene: usize, player: &hk_sim::Player, eligible: bool, counter: bool, bits: u16) -> u16 {
    let pressed = bits & !unsafe { WALK_BITS };
    unsafe { WALK_BITS = bits };
    if let Some(walk) = unsafe { &mut *(&raw mut WALK) } {
        if eligible && !walk.finished(player.x) {
            return 0;
        }
        unsafe { WALK = None };
        return if eligible { npc_state::UP } else { 0 };
    }
    if !eligible || pressed & (npc_state::UP | npc_state::DOWN) == 0 || !(counter || module_prompting()) {
        return bits;
    }
    // The two Toll Machines and three Stag Bells use Move To Offset 1.15,
    // with the same right-first side test as inspect_region. Do not borrow
    // a nearby speaker’s spot or make payment while still walking.
    let walk = if let Some(x) = crate::toll::prompt_origin(scene).filter(|_| !counter) {
        npc_state::Approach::start(0, player.x, player.facing, x, 75_366, 0)
    } else {
        // The Mound swaps two speakers whose listening areas overlap. Use
        // the active speaker's exact centre for the side test, even at Self X.
        let origin = if !counter && scene == crate::shaman::SHAMAN_SCENE {
            crate::shaman::prompt_x()
        } else {
            None
        };
        let distance = |s: &Spot| {
            ((i32::from(s.x) << 10) - player.x).abs().max(((i32::from(s.y) << 16) - player.y).abs())
        };
        let spot = APPROACHES
            .iter()
            .filter(|s| usize::from(s.scene) == scene && (s.flags & 4 != 0) == counter)
            .filter(|s| origin.is_none_or(|x| (x + 512) >> 10 == i32::from(s.x)))
            .min_by_key(|s| distance(s));
        let Some(spot) = spot.filter(|s| distance(s) < 8 << 16) else {
            return bits;
        };
        let x = origin.unwrap_or(i32::from(spot.x) << 10);
        if counter {
            npc_state::Approach::to_counter(player.x, player.facing, x, if spot.flags & 8 != 0 { 1 } else { -1 })
        } else {
            let side = [0, -1, 1, 0][usize::from(spot.flags & 3)];
            npc_state::Approach::start(0, player.x, player.facing, x, i32::from(spot.offset) << 11, side)
        }
    };
    if walk.is_none() {
        return bits;
    }
    unsafe {
        WALK = walk;
        HK_APPROACHES += 1;
    }
    0
}
fn walking() -> Option<npc_state::Approach> {
    unsafe { CONVO.approach.or(WALK) }
}
pub fn npc_motion() -> Option<(i32, i32)> {
    walking().map(|walk| (walk.direction(), walk.facing())).or_else(crate::jiji::motion)
}

pub fn approach_pose(pickup: Option<Approach>) -> Option<(usize, u32)> {
    if let Some(age) = crate::jiji::walk_age() {
        return crate::ability_art::ready(crate::ability_art::WALK).then_some((crate::ability_art::WALK, age));
    }
    let (turn, age) = pickup.or_else(walking)?.pose();
    let clip = if turn { crate::ability_art::TURN } else { crate::ability_art::WALK };
    crate::ability_art::ready(clip).then_some((clip, age))
}

/// One tick of the NPC panel. `in_range` is the cooked NPC whose talk trigger
/// the hero body is inside; the state machine is npc_state.rs. `body` is the
/// hero body (left, bottom, right, top; Q16), for Cornifer's `Encounter Range`.
/// Returns the Geo a purchase in conversation took (Cornifer's map).
// Out of line and at size (dev 8 MiB fit, 12-05): its work runs only beside an NPC.
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
pub fn npc_tick(
    scene: usize,
    body: [i32; 4],
    facing: i32,
    in_range: Option<u32>,
    eligible: bool,
    paused: bool,
    bits: u16,
    geo: u32,
) -> u32 {
    // Cornifer speaks through his own module; every other NPC through the chain.
    // Cornifer's conversation is room logic carried by his rooms (modules.rs).
    let paid = if crate::modules::loaded(crate::modules::CORNIFER) {
        crate::mapper::tick(
            scene,
            body,
            in_range.is_some_and(|s| crate::mapper::owns(scene, s)),
            eligible && unsafe { !STATE.open() && !CONVO.open() },
            bits,
            geo,
        )
    } else {
        crate::mapper::idle(bits);
        0
    };
    // Sly's rescue is room logic in the `shop` module his rooms carry (game/src/sly.rs).
    if crate::modules::loaded(crate::modules::SHOP) {
        crate::sly::tick(
            scene,
            in_range.is_some_and(crate::sly::owns),
            eligible && unsafe { !STATE.open() && !CONVO.open() } && !crate::mapper::open(),
            bits,
        );
    } else {
        crate::sly::idle(bits);
    }
    // Salubra's conversation is room logic in the same `shop` module, which her room carries for its counter
    // (game/src/salubra.rs).
    if crate::modules::loaded(crate::modules::SHOP) {
        crate::salubra::tick(
            scene,
            body,
            in_range.is_some_and(crate::salubra::owns),
            eligible && unsafe { !STATE.open() && !CONVO.open() } && !crate::mapper::open() && !crate::sly::open(),
            bits,
        );
    } else {
        crate::salubra::idle(bits);
    }
    // The Hunter's conversation is resident (game/src/hunter.rs): the module space is full.
    crate::hunter::tick(
        scene,
        body,
        in_range.is_some_and(crate::hunter::owns),
        eligible && unsafe { !STATE.open() && !CONVO.open() } && !crate::mapper::open() && !crate::sly::open()
            && !crate::salubra::open(),
        bits,
    );
    let in_range = in_range.filter(|&s| {
        !crate::mapper::owns(scene, s) && !crate::sly::owns(s) && !crate::salubra::owns(s) && !crate::hunter::owns(s)
            && s != crate::jiji::JIJI_SOURCE
    });
    unsafe {
        let eligible = eligible
            && !STATE.open()
            && !crate::mapper::open()
            && !crate::sly::open()
            && !crate::salubra::open()
            && !crate::hunter::open();
        let convo = &mut *(&raw mut CONVO);
        if paused {
            convo.paused_input(bits);
            return paid;
        }
        let in_range = if ZOTE.is_some_and(|z| z.touches(body, ZOTE_TRIGGER)) { Some(ZOTE_SOURCE) } else { in_range };
        let lines = npc_lines();
        let event = convo.step_at(
            lines,
            &mut *(&raw mut CURSORS),
            &mut World,
            scene,
            in_range,
            eligible,
            bits,
            body[0] + (body[2] - body[0]) / 2,
            facing,
            |id| {
                let (origin, offset, side) = lines[id].approach;
                let x = if lines[id].source_id == ZOTE_SOURCE {
                    ZOTE.map_or(origin, |z| z.at[0])
                } else {
                    origin
                };
                (x, offset, side)
            },
            continue_page,
        );
        if let Some(zote) = &mut *(&raw mut ZOTE) {
            zote.animate(body, convo.open(), event.opened, event.closed);
        }
        HK_NPC_OPENED += u32::from(event.opened);
        if !event.voice.is_empty() {
            crate::scene_sfx::voice(event.voice);
        }
        if event.shop {
            // `To Shop`: `DO SHOP OPEN` to the counter's `Shop Region` (game/src/shop.rs).
            crate::shop::request_shelf();
        }
        HK_NPC_SOURCE = convo.active.and_then(|i| lines.get(i)).map_or(0, |n| n.source_id);
        HK_NPC_PAGE = convo.page as u32;
        HK_NPC_CONVERSATION = convo.active.map_or(0, |_| convo.entry as u32 + 1);
    }
    publish_cursors();
    paid
}
/// One glyph's advance, for the title cards that draw this font doubled.
pub(crate) fn advance(b: u8) -> i16 {
    ADVANCES[(b - 32) as usize] as i16
}
pub(crate) fn width(text: &str) -> i16 {
    text.bytes()
        .map(|b| if b < 32 { crate::pad_icon::ADVANCE } else { ADVANCES[(b - 32) as usize] as i16 })
        .sum()
}
/// A controller icon (pad_icon.rs: the SDK's 12 px tile of the button `action` is bound to), its top left
/// at (`x`, `y`): three textured rectangles, one a band. The colour tile is drawn as it is, the ink tile
/// as a glyph is (the font's palette, adding).
#[inline(never)]
fn icon(x: i16, y: i16, action: u8, ink: bool, gain: u8) {
    // An opaque tile cannot fade in as the adding glyphs do: at the start of a fade it would be a black
    // square, so it joins once the text is a quarter up.
    if faded(gain) < 32 {
        return;
    }
    let level = u32::from(faded(gain)) * 0x0001_0101;
    let (color, clut) = if ink {
        (packet::TEXTURED_RECT | packet::SEMI_TRANSPARENT | level, Clut::new(320, 481))
    } else {
        (packet::TEXTURED_RECT | level, Clut::new(crate::pad_icon::CLUT.0, crate::pad_icon::CLUT.1))
    };
    for i in 0..3 {
        let b = crate::pad_icon::piece(action, ink, i);
        unsafe {
            let p = glyph();
            p.mode = gp0::draw_mode_from_texpage(
                TexturePage::new(b.page_x, 256, TextureDepth::Bit4).uv_word(ink as u8) as u32,
            );
            p.color = color;
            p.xy = (x + b.dx) as u16 as u32 | (((y + b.dy) as u16 as u32) << 16);
            p.uv = u32::from(b.u) | (u32::from(b.v) << 8) | ((clut.uv_word() as u32) << 16);
            p.wh = u32::from(b.w) | (u32::from(b.h) << 16);
        }
    }
}
fn text(x: i16, y: i16, text: &str) {
    text_gain(x, y, text, 0x80);
}
/// `text` at a brightness: 0x80 draws the glyph ramp as it is, less dims it.
#[inline(never)]
fn text_gain(x: i16, y: i16, text: &str, gain: u8) {
    // Semi-transparent, adding: the glyph palette's entries carry the semi-transparency bit, so a
    // glyph's anti-aliased edge brightens what is behind it (host/hk-cook/src/font_strip.rs).
    let color = packet::TEXTURED_RECT | packet::SEMI_TRANSPARENT | u32::from(faded(gain)) * 0x0001_0101;
    let mut x = x;
    for b in text.bytes() {
        // The typewriter: the characters not yet reached are not drawn.
        if unsafe { TYPED } == 0 {
            break;
        }
        unsafe { TYPED -= 1 };
        // An action's token: the icon of its button, one pixel in from each side of its advance.
        if b < 32 {
            icon(x + 1, y, b - crate::pad_icon::actions::TOKEN, false, gain);
            x += crate::pad_icon::ADVANCE;
            continue;
        }
        assert!(b <= 126);
        let i = (b - 32) as usize;
        if b != b' ' {
            unsafe {
                let p = glyph();
                p.mode = gp0::draw_mode_from_texpage(
                    TexturePage::new(FONT_X, FONT_PAGE_Y, TextureDepth::Bit4).uv_word(1) as u32,
                );
                p.color = color;
                p.xy = x as u16 as u32 | ((y as u16 as u32) << 16);
                p.uv = glyph_u(i) as u32
                    | ((glyph_v(i) as u32) << 8)
                    | ((Clut::new(320, 481).uv_word() as u32) << 16);
                p.wh = GLYPH_W as u32 | ((GLYPH_H as u32) << 16);
            }
        }
        x += ADVANCES[i] as i16;
    }
}
/// Where a line starts that is centred on the screen, known at build time.
pub(crate) const fn centred(line: &str) -> i16 {
    let (b, mut i, mut w) = (line.as_bytes(), 0, 0);
    while i < b.len() {
        w += ADVANCES[(b[i] - 32) as usize] as i16;
        i += 1;
    }
    160 - w / 2
}
/// One line of text drawn at once through the port, for a screen with no frame being built (a room load that
/// has something to say, scene_transition.rs `tell`). The draw mode is left as it was.
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
pub(crate) fn draw_line(mut x: i16, y: i16, line: &str) {
    use crate::exit_fade::command;
    let mode = psx_io::gpu::status().bits() & 0x7ff;
    command(gp0::draw_mode_from_texpage(
        TexturePage::new(FONT_X, FONT_PAGE_Y, TextureDepth::Bit4).uv_word(1) as u32,
    ));
    for b in line.bytes() {
        let i = (b - 32) as usize;
        command(packet::TEXTURED_RECT | packet::SEMI_TRANSPARENT | 0x0080_8080);
        // The command's own words: the GPU is not ready for a command again until it has them all.
        psx_io::gpu::write_commands(&[
            x as u16 as u32 | (y as u16 as u32) << 16,
            glyph_u(i) as u32 | (glyph_v(i) as u32) << 8 | (Clut::new(320, 481).uv_word() as u32) << 16,
            GLYPH_W as u32 | (GLYPH_H as u32) << 16,
        ]);
        x += advance(b);
    }
    command(gp0::draw_mode_from_texpage(mode));
}
/// U and V of glyph cell `i` of the font image: `GLYPH_PER_ROW` cells to a row, rows
/// `GLYPH_ROW_PITCH` apart (the spare texel row keeps the texel above a cell blank).
pub(crate) const fn glyph_u(i: usize) -> usize {
    GLYPH_U0 + i % GLYPH_PER_ROW * GLYPH_W
}
pub(crate) const fn glyph_v(i: usize) -> usize {
    FONT_V0 + i / GLYPH_PER_ROW * GLYPH_ROW_PITCH
}
/// The Geo coin, a 12x12 cell of the font image's capitals rows, drawn 1:1 at (`x`, `y`).
pub(crate) fn coin(x: i16, y: i16) {
    unsafe {
        let p = glyph();
        p.mode = gp0::draw_mode_from_texpage(TexturePage::new(FONT_X, FONT_PAGE_Y, TextureDepth::Bit4).uv_word(0) as u32);
        p.color = packet::TEXTURED_RECT | u32::from(faded(0x80)) * 0x0001_0101;
        p.xy = x as u16 as u32 | ((y as u16 as u32) << 16);
        let (col, row) = (COIN_CELL % CAPS_PER_ROW, COIN_CELL / CAPS_PER_ROW);
        p.uv = (GLYPH_U0 + col * CAPS_W) as u32
            | (((FONT_V0 + CAPS_V0 + row * CAPS_H) as u32) << 8)
            | ((Clut::new(320, 481).uv_word() as u32) << 16);
        p.wh = 12 | (12 << 16);
    }
}
pub(crate) use crate::menu::state::{caps_width, CAPS_SPACE};
pub(crate) fn caps_text(x: i16, y: i16, value: &str, gain: u8) {
    let color = packet::TEXTURED_RECT | packet::SEMI_TRANSPARENT | u32::from(faded(gain)) * 0x0001_0101;
    let mut x = x;
    for b in value.bytes() {
        let Some((u, v, w, advance)) = crate::menu::state::caps_glyph(b) else {
            x += CAPS_SPACE;
            continue;
        };
        unsafe {
            let p = glyph();
            p.mode = gp0::draw_mode_from_texpage(TexturePage::new(FONT_X, FONT_PAGE_Y, TextureDepth::Bit4).uv_word(1) as u32);
            p.color = color;
            p.xy = x as u16 as u32 | ((y as u16 as u32) << 16);
            p.uv = u as u32 | (((FONT_V0 + v) as u32) << 8) | ((Clut::new(320, 481).uv_word() as u32) << 16);
            p.wh = w as u32 | ((CAPS_H as u32) << 16);
        }
        x += advance;
    }
}
fn number(x: i16, y: i16, value: u32) {
    let mut digits = [0u8; psx_math::fmt::U32_DEC_MAX];
    text(x, y, psx_math::fmt::u32_dec(&mut digits, value));
}
// The charm board composes into this same glyph and box budget, so it borrows
// the panel primitives rather than keeping a second copy of the font strip.
pub(crate) fn panel_text(x: i16, y: i16, value: &str) {
    text(x, y, value);
}
pub(crate) fn panel_number(x: i16, y: i16, value: u32) {
    number(x, y, value);
}
/// The box's Geo price as the source lays it out (`Geo Text` with its `Geo Sprite` in Text YN, level1):
/// the number starts 0.47 units left of the box's centre (7 px at the HUD's 14 px a unit) and the
/// coin sits 0.65 units left of the number's start, with no word. Left-anchored, so a longer price
/// grows to the right.
pub(crate) fn panel_price(y: i16, value: u32) {
    const NUMBER_X: i16 = 153;
    number(NUMBER_X, y, value);
    coin(NUMBER_X - 15, y - 1);
}
pub(crate) fn panel_width(value: &str) -> i16 {
    width(value)
}
/// The shop counter raises the same marker over the same world point an NPC
/// does, so it borrows the marker rather than keeping a second copy of it.
pub(crate) fn panel_prompt(camera: (i32, i32), p: [i32; 2], label: &'static str) {
    prompt_marker(camera, p, label);
}
pub(crate) fn panel_pages(pages: &[&'static [&'static str]], page: usize) {
    panel(pages, page);
}
/// Consume a fresh press on a static panel. A page must have been drawn
/// before it can advance, and a press during typing only speeds it up.
pub(crate) fn continue_page(lines: &[&str]) -> bool {
    let now = psx_rt::interrupts::vblank_count();
    unsafe {
        let (key, mut reveal) = PAGE;
        if key != lines.as_ptr() as usize {
            return false;
        }
        let next = reveal.continue_page(now, lines.iter().map(|l| l.len()).sum());
        PAGE.1 = reveal;
        next
    }
}
/// One page of lines a caller has put together itself (Sly's, out of his
/// room module's text tables), with the arrow under it when `more` follow.
/// The typewriter restarts when the first line's text moves, which it does on
/// every page of a caller whose line array is rebuilt each frame.
pub(crate) fn panel_lines(lines: &[&str], more: bool) {
    ornate_keyed(lines, more, lines.first().map_or(0, |l| l.as_ptr() as usize));
    unsafe { DYNAMIC_LENGTH = lines.iter().map(|l| l.len()).sum::<usize>() as u16 };
}
/// For a dynamic speech page only. Sample an early edge as already held
/// so the conversation still updates but cannot spend it a second time.
#[inline(never)]
pub(crate) fn speech_input(previous: &mut u16, bits: u16) {
    if bits & !*previous & npc_state::CONTINUE == 0 {
        return;
    }
    unsafe {
        let mut reveal = PAGE.1;
        if DYNAMIC_LENGTH != 0 && reveal.continue_page(psx_rt::interrupts::vblank_count(), DYNAMIC_LENGTH as usize) {
            DYNAMIC_LENGTH = 0;
            PAGE.0 = 0;
        } else {
            PAGE.1 = reveal;
            *previous |= bits & npc_state::CONTINUE;
        }
    }
}
pub(crate) fn panel_frame(x: i16, y: i16, w: u16, h: u16) {
    unsafe {
        BOXES[0] = RectFlat::new(x, y, w, h, 150, 150, 150);
        BOXES[1] = RectFlat::new(x + 2, y + 2, w - 4, h - 4, 0, 0, 0);
        BOX_COUNT = 2;
    }
}
/// The Geo count sits right of the coin the HUD draws at `GEO_COIN_X`
/// (geo_render::hud_coin), under the masks as the original's does.
pub(crate) const GEO_COIN_X: i16 = 56;
const GEO_NUMBER_X: i16 = GEO_COIN_X + 14;
#[inline(never)] // UI composition must not expand main beyond MIPS branch reach.
#[cfg_attr(not(test), optimize(size))]
pub fn prepare(
    camera: (i32, i32),
    geo: u32,
    pause: Option<(&crate::pause::State, &crate::menu::Settings)>,
    total_masks: u16,
    save_ui: crate::save_ui::Ui,
) {
    unsafe {
        FRAME = FRAME.wrapping_add(1);
        DYNAMIC_LENGTH = 0;
        (*(&raw mut GLYPHS)).clear();
        BOX_COUNT = 0;
        BACKBOARD_COUNT = 0;
        FADE = 128;
        let board = pause.is_some_and(|(p, _)| (p.pane_open() || p.cheats) && !p.confirm_reset);
        // `GAME_HUD_VISIBILITY` off hides the HUD as a board does.
        crate::hud::hide(board || !crate::hud::shown());
        if pause.is_some_and(|(p, _)| p.pane_open()) {
            // The inventory is open: the area title ends (`INVENTORY OPENED`).
            crate::title_card::dismiss();
        }
        if !board && crate::hud::shown() {
            let geo_y = crate::hud::geo_y(total_masks);
            let (shown, waiting) = crate::hud::geo_counter(geo);
            number(GEO_NUMBER_X, geo_y, shown);
            coin(GEO_COIN_X, geo_y - 1);
            if waiting != 0 {
                // GeoCounter's `Add Text` / `Subtract Text`: "+ N" under the coin (0.93 units down).
                let mut digits = [0u8; psx_math::fmt::U32_DEC_MAX];
                let n = psx_math::fmt::u32_dec(&mut digits, waiting.unsigned_abs());
                let sign = if waiting > 0 { "+" } else { "-" };
                text(GEO_COIN_X, geo_y + 13, sign);
                text(GEO_COIN_X + width(sign) + width(" "), geo_y + 13, n);
            }
        }
        (*(&raw mut GLYPHS)).finish_hud();
        if let Some((p, settings)) = pause {
            // Every pause screen is the game dimmed behind the source's own ornaments, with
            // a soft light behind the chosen row, not a box. The charm board keeps its frame.
            let fleurs = crate::dialogue_art::pause_prepared();
            if crate::pause::reset_row() && p.confirm_reset {
                pause_backdrop(1, fleurs, LIST_Y + 7 * LIST_PITCH + 3);
                text(160 - width("Reset session?") / 2, 108, "Reset session?");
                text(
                    160 - width("Back to the new game spawn.") / 2,
                    130,
                    "Back to the new game spawn.",
                );
            } else if p.confirm_quit {
                // `MODAL_QUIT_TO_MENU` over Yes and No, the bench question's rows.
                pause_backdrop(1, fleurs, LIST_Y + 7 * LIST_PITCH + 3);
                let ask = crate::menu_text::OPTION_LABELS[7];
                text(160 - width(ask) / 2, 108, ask);
                for (i, label) in ["Yes", "No"].iter().enumerate() {
                    let y = 132 + i as i16 * ORNATE_PITCH;
                    text(146, y, label);
                    if (i == 0) == p.quit_yes {
                        text(130, y, ">");
                    }
                }
            } else if p.charms.open {
                crate::charms::panel(&p.charms);
            } else if p.journal.open {
                crate::journal::panel(&p.journal);
            } else if p.inventory.open {
                crate::inventory::panel(&p.inventory);
            } else if p.map.open {
                // The area itself is game_map.rs's (composed after this), over its own dimmed backdrop.
                caps_text(24, 8, crate::menu_text::PANE_NAMES[3], 0x80);
                text(4, 112, "<");
                text(308, 112, ">");
            } else if p.options {
                pause_backdrop(3, false, LIST_Y + crate::pause::OPTION_ROWS as i16 * LIST_PITCH + 3);
                let labels = crate::menu_text::OPTION_LABELS;
                caps_text(160 - caps_width(labels[6]) / 2, LIST_Y - 24, labels[6], 0x80);
                row_glow(LIST_Y + p.option as i16 * LIST_PITCH - 1, LIST_PITCH);
                const VALUE_X: i16 = 240;
                let mut sign = [0u8; 3];
                for (i, line) in [labels[0], labels[1], "Ambience", labels[2], labels[3], labels[4], labels[5], "Back"]
                    .iter()
                    .enumerate()
                {
                    let y = LIST_Y + i as i16 * LIST_PITCH;
                    caps_text(LIST_X - 24, y + 1, line, row_gain(p.option == i));
                    match i {
                        0..=3 => {
                            let level = [settings.master, settings.sfx, settings.ambience, settings.music][i];
                            number(VALUE_X, y, u32::from(level) * 10);
                        }
                        4 | 5 => text(VALUE_X, y, if [settings.shake, settings.hud][i - 4] { "On" } else { "Off" }),
                        6 => text(VALUE_X, y, crate::menu::state::signed(settings.brightness, &mut sign)),
                        _ => {}
                    }
                }
            } else if p.cheats {
                // The rows do not leave room for the crest: the dim and the glow only.
                pause_backdrop(4, false, 0);
                caps_text(160 - caps_width("Cheats") / 2, 12, "Cheats", 0x80);
                // Twenty rows at the font's size do not fit: a window of eleven follows the cursor.
                const WINDOW: usize = 11;
                const TOP: i16 = 32;
                const CHEAT_PITCH: i16 = 14;
                let total = crate::menu::state::CHEAT_ITEMS.len() + crate::pause::cheat_actions();
                let first = p.row.saturating_sub(WINDOW / 2).min(total - WINDOW);
                row_glow(TOP + (p.row - first) as i16 * CHEAT_PITCH - 1, CHEAT_PITCH);
                for (i, line) in crate::menu::state::CHEAT_ITEMS
                    .iter()
                    .chain(
                        [
                            "Restore health + SOUL",
                            "Add 5 Lifeblood masks",
                            "Add 1,000 Geo",
                            "Turn all cheats off",
                            "Reset session",
                            "Back",
                        ]
                        .iter()
                        // A shipping disc has no Reset session row (pause.rs `reset_row`).
                        .filter(|line| crate::pause::reset_row() || **line != "Reset session"),
                    )
                    .enumerate()
                    .skip(first)
                    .take(WINDOW)
                {
                    let y = TOP + (i - first) as i16 * CHEAT_PITCH;
                    text_gain(46, y, line, row_gain(p.row == i));
                    if i < crate::menu::state::CHEAT_ITEMS.len() {
                        text_gain(
                            255,
                            y,
                            if settings.cheats.enabled(i) {
                                "ON"
                            } else {
                                "OFF"
                            },
                            row_gain(p.row == i),
                        );
                    }
                }
                // More rows above or below the window.
                if first > 0 {
                    text(296, 14, "^");
                }
                if first + WINDOW < total {
                    text(157, TOP + WINDOW as i16 * CHEAT_PITCH, "v");
                }
            } else if p.controls {
                pause_backdrop(2, fleurs, LIST_Y + 8 * 13 + 3);
                for (i, line) in [
                    // Controller icons by action (menu_state.rs has the list of tokens).
                    "\x1a \x1b / \x1e: Move",
                    "\x0e: Jump    \x0f: Nail    \x18: Inspect",
                    "\x10: Cast (tap) or Focus (hold)",
                    "\x15: Quick Cast    Air \x19 + \x0f: Pogo",
                    "\x11: Dash    Hold \x12: Crystal Heart",
                    "Hold \x13: Dream Nail",
                    "\x14: Quick Map (needs a map)",
                    "\x16: Inventory    \x1c \x1d: Panes",
                ]
                .iter()
                .enumerate()
                {
                    text(160 - width(line) / 2, LIST_Y + i as i16 * 13, line);
                }
            } else {
                pause_backdrop(3, fleurs, LIST_Y + crate::pause::rows() as i16 * LIST_PITCH + 3);
                row_glow(LIST_Y + p.row as i16 * LIST_PITCH - 1, LIST_PITCH);
                for i in 0..crate::pause::rows() {
                    use crate::pause::Row;
                    let line = match crate::pause::row_at(i) {
                        Row::Resume => "Resume",
                        Row::Options => crate::menu_text::OPTION_LABELS[6],
                        Row::Controls => "Controls",
                        Row::Cheats => "Cheats",
                        Row::Charms => "Charms",
                        Row::Quit => "Quit to Menu",
                    };
                    let y = LIST_Y + i as i16 * LIST_PITCH;
                    caps_text(LIST_X, y + 1, line, row_gain(p.row == i));
                }
            }
        } else if save_ui != crate::save_ui::Ui::Idle {
            save_notice(save_ui);
        } else if let Some(id) = STATE.active {
            panel(POINTS[id].pages, STATE.page);
        } else if let Some(npc) = CONVO.active.and_then(|id| npc_lines().get(id)) {
            panel(npc.conversations[CONVO.entry].pages, CONVO.page);
        } else if crate::mapper::prepare(camera, geo) {
        } else if crate::modules::loaded(crate::modules::SHOP) && crate::sly::prepare(camera) {
        } else if crate::modules::loaded(crate::modules::SHOP) && crate::salubra::prepare(camera) {
        } else if crate::hunter::prepare(camera) {
        } else if crate::modules::loaded(crate::modules::TOLL) && crate::toll::prepare(camera, geo) {
        } else if crate::modules::loaded(crate::modules::TOLL) && crate::stag::prepare(camera) {
        } else if crate::modules::loaded(crate::modules::SHAMAN) && crate::shaman::prepare(camera) {
        } else if crate::modules::loaded(crate::modules::JIJI) && crate::jiji::prepare(camera) {
        } else if closing() {
        } else if let Some(id) = STATE.prompt {
            prompt_marker(camera, POINTS[id].marker, POINTS[id].label);
        } else if let Some(npc) = CONVO.prompt.and_then(|id| npc_lines().get(id)) {
            let mut marker = npc.marker;
            if let Some(z) = ZOTE.filter(|_| npc.source_id == ZOTE_SOURCE) {
                marker[0] += z.at[0];
                marker[1] += z.at[1];
            }
            prompt_marker(camera, marker, npc.label);
        } else if let Some(p) = unsafe { BENCH_PROMPT } {
            // Bench Control's `In Range`: ShowPromptMarker `Rest` at the bench's own `Prompt Marker`.
            prompt_marker(camera, p, "Rest");
        } else if let Some(door) = unsafe { DOOR_PROMPT } {
            let (p, label) = crate::scene_triggers::door_prompt(door);
            prompt_marker(camera, p, label);
        } else {
            prompt_fade_out(camera);
        }
        #[cfg(feature = "card-diag")]
        crate::card_diag::overlay();
    }
}
/// The bench's Save prompt and the notices that follow it: Saving, Saved, the
/// format question and a failure, each in the conversation box.
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
fn save_notice(ui: crate::save_ui::Ui) {
    use crate::save_ui::Ui;
    // A line centred on the box, and the two answers with the cursor.
    let centered = |y: i16, line: &str| text(160 - width(line) / 2, y, line);
    let rows = |row: u8, x: i16, y: i16, labels: [&str; 2]| {
        for (i, label) in labels.iter().enumerate() {
            let y = y + i as i16 * ORNATE_PITCH;
            text(x, y, label);
            if row as usize == i {
                text(x - 16, y, ">");
            }
        }
    };
    match ui {
        Ui::Idle => {}
        // Seated at a bench. The source saves silently; this port asks first.
        Ui::Ask(row) => {
            let y = ornate_frame(3, Under::Nothing, false);
            centered(y, "Save game?");
            rows(row, 146, y + ORNATE_PITCH, ["Yes", "No"]);
        }
        Ui::Format(row) => {
            let y = ornate_frame(4, Under::Nothing, false);
            centered(y, psx_mc::ask::NOT_FORMATTED);
            centered(y + ORNATE_PITCH, psx_mc::ask::ERASES);
            rows(row, 160 - width(psx_mc::ask::ANSWERS[1]) / 2, y + 2 * ORNATE_PITCH, psx_mc::ask::ANSWERS);
        }
        Ui::Saving { format, .. } => {
            let y = ornate_frame(2, Under::Nothing, true);
            centered(
                y,
                if format {
                    "Formatting and saving..."
                } else {
                    "Saving..."
                },
            );
            centered(y + ORNATE_PITCH, "Do not remove the memory card.");
        }
        Ui::Saved(_) => {
            // The box the Saving notice used, so the one replaces the other in place; the card write
            // between them stopped the frames, which must not read as the box closing.
            unsafe { SEEN = psx_rt::interrupts::vblank_count() };
            let y = ornate_frame(1, Under::Nothing, false);
            centered(y, "Game saved");
        }
        Ui::Failed(fault) => {
            let y = ornate_frame(4, Under::Stop, false);
            centered(y, "Save failed");
            centered(y + ORNATE_PITCH, fault.message());
            centered(y + 2 * ORNATE_PITCH, fault.hint());
            let (hardware, exchange) = unsafe {
                (
                    crate::save::HK_CARD_FAULT,
                    crate::save::HK_CARD_FAULT_EXCHANGE.min(999),
                )
            };
            let mut digits = [0u8; psx_math::fmt::U32_DEC_MAX];
            let code = psx_math::fmt::u32_dec(&mut digits, fault as u32 * 10_000 + hardware * 1000 + exchange);
            let w = width("Code ") + width(code);
            text(160 - w / 2, y + 3 * ORNATE_PITCH, "Code ");
            text(160 - w / 2 + width("Code "), y + 3 * ORNATE_PITCH, code);
        }
    }
}
/// Whether a tablet or an NPC conversation is up, which is when the panel
/// wants its ornaments in the frame's animation working set (`frame.rs`).
#[inline(never)] // `frame::render` is large enough already.
pub(crate) fn panel_up(save_ui: crate::save_ui::Ui) -> bool {
    // A box fading out still needs its ornaments (`closing`).
    (unsafe { LAST_ROWS != 0 && psx_rt::interrupts::vblank_count().wrapping_sub(SEEN) <= 20 })
        || save_ui != crate::save_ui::Ui::Idle
        || unsafe { STATE.active.is_some() || CONVO.active.is_some() }
        || crate::mapper::open()
        || crate::sly::open()
        || crate::salubra::open()
        || crate::hunter::open()
        || crate::jiji::open()
        || crate::toll::open()
        || crate::stag::open()
        || crate::shaman::open()
        || crate::shop::talking()
}
/// The one text panel, shared by a tablet and an NPC conversation (and, through `panel_box`, by
/// Cornifer, the Snail Shaman and the bench's notices). A frame
/// whose working set carries the ornaments draws the source's box (fleurs
/// above and below the centred text, the arrow or the stop under it, over a
/// dark backboard); any other frame draws the plain box, which is also what
/// a view that has claimed the whole cache leaves room for.
fn panel(pages: &[&'static [&'static str]], page: usize) {
    ornate(pages[page], page + 1 < pages.len());
}
/// One ornament piece at (`x`, `y`): a textured rectangle per tile, 1:1.
fn ornament(piece: (usize, usize, u16, u16), x: i16, y: i16) {
    ornament_tint(piece, x, y, 0x80);
}
/// A flourish unfurled to `reveal` of 128: the finished piece through a window that widens from its
/// middle (the source swaps nine sprite frames; one is kept here).
fn unfurl(piece: (usize, usize, u16, u16), x: i16, y: i16, reveal: u8) {
    if reveal != 0 {
        ornament_color(piece, x, y, u32::from(faded(0x80)) * 0x0001_0101, false, reveal);
    }
}
/// One art piece of the charm board, drawn 1:1 at (`x`, `y`) at a brightness: 0x80 as it is.
pub(crate) fn board_art(piece: (usize, usize, u16, u16), x: i16, y: i16, tint: u8) {
    ornament_tint(piece, x, y, tint);
}
/// One textured rectangle for a caller that has packed its own words (the area cards' glyphs):
/// `tpage` is the page word, `uv` the texel and CLUT words and `wh` the size as the GPU takes them.
/// A frame with no room left draws without it, as the packet table is the panels' too.
pub(crate) fn raw_rect(x: i16, y: i16, tpage: u16, color: u32, uv: u32, wh: u32) {
    unsafe {
        if (*(&raw const GLYPHS)).full() {
            return;
        }
        let p = glyph();
        p.mode = gp0::draw_mode_from_texpage(u32::from(tpage));
        p.color = color;
        p.xy = x as u16 as u32 | ((y as u16 as u32) << 16);
        p.uv = uv;
        p.wh = wh;
    }
}
fn ornament_tint(piece: (usize, usize, u16, u16), x: i16, y: i16, tint: u8) {
    ornament_color(piece, x, y, u32::from(faded(tint)) * 0x0001_0101, false, 128);
}
/// One art piece of the charm board, drawn 1:1 at (`x`, `y`) in a colour (r, g, b): the grey
/// ramp times it, 0x80 a channel as it is.
pub(crate) fn board_art_rgb(piece: (usize, usize, u16, u16), x: i16, y: i16, (r, g, b): (u8, u8, u8)) {
    ornament_color(piece, x, y, u32::from(b) << 16 | u32::from(g) << 8 | u32::from(r), false, 128);
}
/// `add`: the piece is added to what is behind it (semi-transparency mode 1, B+F) instead of drawn
/// over it, as the soul vessel's glow is.
// At size (dev 8 MiB fit, 12-06): drawn only while a conversation box is up.
#[cfg_attr(not(test), optimize(size))]
fn ornament_color(
    piece: (usize, usize, u16, u16),
    x: i16,
    y: i16,
    color: u32,
    add: bool,
    reveal: u8,
) {
    let clut = Clut::new(320, 481).uv_word() as u32;
    // Fading in or out, a piece is added to the view (the palette is semi-transparent) so that it
    // fades to nothing rather than to black.
    let add = add || unsafe { FADE } < 128;
    // The window's edges, left and right of the piece's middle.
    let half = ((i32::from(piece.2) * i32::from(reveal) + 255) / 256) as i16;
    let (lo, hi) = (x + piece.2 as i16 / 2 - half, x + piece.2 as i16 / 2 + half);
    for tile in piece.0..piece.0 + piece.1 {
        let (_, w, h, dx) = crate::dialogue_art::DIALOGUE_TILES[tile];
        let (left, right) = ((x + dx as i16).max(lo), (x + dx as i16 + w as i16).min(hi));
        if right <= left {
            continue;
        }
        let (w, cut) = ((right - left) as u8, (left - x - dx as i16) as u8);
        let key = crate::dialogue_art::KEY_BASE + tile as u16;
        let (u, v) = crate::render::animation_uv(key);
        unsafe {
            let p = glyph();
            let page = crate::render::animation_tpage_word(key);
            p.mode =
                gp0::draw_mode_from_texpage(u32::from(if add { page & !0x60 | 0x20 } else { page }));
            p.color = if add { packet::TEXTURED_RECT | packet::SEMI_TRANSPARENT } else { packet::TEXTURED_RECT } | color;
            p.xy = left as u16 as u32 | ((y as u16 as u32) << 16);
            p.uv = u32::from(u + cut) | (u32::from(v) << 8) | (clut << 16);
            p.wh = u32::from(w) | (u32::from(h) << 16);
        }
    }
}
/// Pixels between a line and the next in the ornate panel, and between the top fleur and the
/// first line.
const ORNATE_PITCH: i16 = 16;
const ORNATE_GAP: i16 = 6;
/// What the ornate panel carries under its last line: the arrow while there is more to read, the
/// stop at the end, or nothing for a question or a notice.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Under {
    Nothing,
    Arrow,
    Stop,
}
/// The panel's height for `rows` lines.
fn ornate_height(rows: i16, under: Under) -> i16 {
    use crate::dialogue_art::{DIALOGUE_FLEUR_BOTTOM, DIALOGUE_FLEUR_TOP, ICON_H};
    let below = if under == Under::Nothing { 6 } else { 4 + ICON_H + 4 };
    DIALOGUE_FLEUR_TOP.3 as i16
        + ORNATE_GAP
        + rows * ORNATE_PITCH
        + below
        + DIALOGUE_FLEUR_BOTTOM.3 as i16
}
/// The conversation box around `rows` lines: the fleurs, the arrow or the stop and the backboard,
/// near the top of the screen like the source's, so the speaker below
/// stays in view; clear of the HUD's masks and Geo count above, and a full page of eight lines is
/// exactly what the screen holds from there. Returns the y of the first line, which the caller
/// draws (`ORNATE_PITCH` apart).
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
fn ornate_frame(rows: i16, under: Under, immediate: bool) -> i16 {
    use crate::dialogue_art::{
        DIALOGUE_ARROW, DIALOGUE_FLEUR_BOTTOM, DIALOGUE_FLEUR_TOP, DIALOGUE_STOP, ICON_H, ICON_W,
    };
    let top_h = DIALOGUE_FLEUR_TOP.3 as i16;
    let bottom_h = DIALOGUE_FLEUR_BOTTOM.3 as i16;
    let total = ornate_height(rows, under);
    // The box fades in over 0.5 s (`FadeGroup` on `DialogueBox`, fadeInTime 0.5); the text does not.
    let opening = unsafe {
        if CLOSE != 0 {
            // Box Down: the box fades out over 0.3 s (`FadeGroup` fadeOutTime), the text is gone at once.
            128 - ramp(CLOSE - 1, 0, 18)
        } else {
            LAST_ROWS = rows as u8;
            // A card write stalls rendering before a fresh box can fade in.
            // Keep its age current but draw the warning (or plain fallback) at once.
            let age = up_age(0);
            if immediate { 128 } else { ramp(age, 0, 30) }
        }
    };
    unsafe { FADE = opening };
    let top = 52.min(240 - total).max(40);
    // A frame whose working set lacks the ornaments (the view behind has claimed the whole
    // cache) gets a plain box of the same size, so the lines sit where they would.
    if !crate::dialogue_art::prepared() {
        // A box still fading in waits for its ornaments (they arrive within a few frames of the open, and the box
        // is faint then anyway); a plain black box drawn meanwhile read as a black flash before the text.
        if opening < 128 {
            unsafe { FADE = 0 };
            return top + top_h + ORNATE_GAP;
        }
        panel_frame(10, top - 4, 300, (total + 8) as u16);
        unsafe { FADE = 128 };
        return top + top_h + ORNATE_GAP;
    }
    let fleur = |piece: (usize, usize, u16, u16)| 160 - piece.2 as i16 / 2;
    ornament(DIALOGUE_FLEUR_TOP, fleur(DIALOGUE_FLEUR_TOP), top);
    let first = top + top_h + ORNATE_GAP;
    let after = first + rows * ORNATE_PITCH;
    let bottom_y = match under {
        Under::Nothing => after + 6,
        Under::Arrow | Under::Stop => {
            let icon_y = after + 4;
            let icon = if under == Under::Arrow { DIALOGUE_ARROW } else { DIALOGUE_STOP };
            if unsafe { !NO_ICON } {
                ornament(icon, 160 - ICON_W / 2 + (ICON_W - icon.2 as i16) / 2, icon_y);
            }
            icon_y + ICON_H + 4
        }
    };
    ornament(DIALOGUE_FLEUR_BOTTOM, fleur(DIALOGUE_FLEUR_BOTTOM), bottom_y);
    // The backboard: a 3x3 grid of translucent quads that darkens what is behind
    // the panel by a fixed amount inside and fades to nothing over the outer 24
    // pixels sideways and 10 above and below, like the source's soft backboard.
    const LEFT: i16 = 8;
    const RIGHT: i16 = 312;
    const FADE_X: i16 = 24;
    const FADE_Y: i16 = 10;
    let dark = (96 * u16::from(opening) / 128) as u8;
    let (y0, y1) = (top - 6 - FADE_Y, bottom_y + bottom_h + 6 + FADE_Y);
    soft_board([LEFT, LEFT + FADE_X, RIGHT - FADE_X, RIGHT], [y0, y0 + FADE_Y, y1 - FADE_Y, y1], dark);
    unsafe { FADE = 128 };
    first
}
/// A 3x3 grid of translucent quads that darkens what is behind it by `dark` inside and by nothing at its rim.
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
pub(crate) fn soft_board(xs: [i16; 4], ys: [i16; 4], dark: u8) {
    let node = |i: usize, j: usize| if i % 3 == 0 || j % 3 == 0 { 0 } else { dark };
    for r in 0..3 {
        for c in 0..3 {
            let (a, b, d, e) = (node(c, r), node(c + 1, r), node(c, r + 1), node(c + 1, r + 1));
            unsafe {
                BACKBOARD[r * 3 + c] = QuadGouraudBlended::new(
                    [(xs[c], ys[r]), (xs[c + 1], ys[r]), (xs[c], ys[r + 1]), (xs[c + 1], ys[r + 1])],
                    [(a, a, a), (b, b, b), (d, d, d), (e, e, e)],
                    BlendMode::Subtract,
                );
            }
        }
    }
    unsafe { BACKBOARD_COUNT = 9 };
}
/// The brightness everything the panel draws next is under, of 128 (`faded`).
pub(crate) fn set_fade(level: u8) {
    unsafe { FADE = level };
}
/// The ornate panel with one page of text: the page's lines centred, arrow or stop under them.
fn ornate(lines: &[&str], more: bool) {
    ornate_keyed(lines, more, lines.as_ptr() as usize);
}
/// `ornate`, with the typewriter keyed on `page` rather than on where the lines are.
// At size (dev 8 MiB fit, 12-06): drawn only while a conversation box is up.
#[cfg_attr(not(test), optimize(size))]
fn ornate_keyed(lines: &[&str], more: bool, page: usize) {
    let rows = lines.len().max(1) as i16;
    // The typewriter: 65 characters a second (`DialogueBox.revealSpeed`), a page from its first
    // vblank. The arrow or stop appears with the last character.
    up_age(0);
    let now = psx_rt::interrupts::vblank_count();
    let typed = unsafe {
        if STATE.open() {
            STATE.visible(now)
        } else {
            if PAGE.0 != page {
                PAGE = (page, read_state::Reveal::new(now));
            }
            PAGE.1.units(now) / 12
        }
    };
    let total: usize = lines.iter().map(|l| l.len()).sum();
    unsafe { NO_ICON = (typed as usize) < total };
    let first = ornate_frame(rows, if more { Under::Arrow } else { Under::Stop }, false);
    unsafe { TYPED = typed };
    for (i, line) in lines.iter().enumerate() {
        text(160 - width(line) / 2, first + i as i16 * ORNATE_PITCH, line);
    }
    unsafe {
        TYPED = u16::MAX;
        NO_ICON = false;
    }
}
/// The conversation box for a caller that draws its own `rows` lines (Cornifer's question, the
/// map notice, the Shaman's spell): returns the y of the first line, `ORNATE_PITCH` per row.
pub(crate) fn panel_box(rows: i16) -> i16 {
    ornate_frame(rows, Under::Nothing, false)
}
/// Where the pause screens put their pieces: the crest, the list under it and
/// the flourish under that, all centred. The HUD's masks and Geo count sit above.
const FLEUR_Y: i16 = 44;
const LIST_Y: i16 = 92;
const LIST_PITCH: i16 = 14;
const LIST_X: i16 = 64;
/// How much the game behind a pause screen is darkened, and how bright the light behind the
/// chosen row is (the source's `menu_backboard_*` and `List_Selection_Glow` sprites).
const PAUSE_DIM: u8 = 150;
const ROW_GLOW: u8 = 56;
/// The chosen row's text is full brightness, the others a step down.
pub(crate) fn row_gain(chosen: bool) -> u8 {
    if chosen {
        0x80
    } else {
        0x58
    }
}
/// The pause screens' backdrop: the whole view darkened and, when the ornaments are in
/// the frame's working set, the crest above the list and the flourish at `bottom`.
fn pause_backdrop(kind: u8, fleurs: bool, bottom: i16) {
    // GoToPauseMenu: the dimmer fades in over 0.16 s while ShowMenu runs: the crest unfurls from 0.1 s,
    // the list fades in from 0.2 s and the flourish under it unfurls from 0.2 s.
    let age = up_age(kind);
    unsafe {
        LAST_ROWS = 0;
        let dim = (u16::from(PAUSE_DIM) * u16::from(ramp(age, 0, 10)) / 128) as u8;
        BACKBOARD[0] = QuadGouraudBlended::new(
            [(0, 0), (320, 0), (0, 240), (320, 240)],
            [(dim, dim, dim); 4],
            BlendMode::Subtract,
        );
        BACKBOARD_COUNT = 1;
        BOX_COUNT = 0;
    }
    if fleurs {
        use crate::dialogue_art::{DIALOGUE_PAUSE_BOTTOM, DIALOGUE_PAUSE_TOP};
        let y = if kind == ITEM_SCREEN { ITEM_TOP } else { FLEUR_Y };
        unfurl(DIALOGUE_PAUSE_TOP, 160 - DIALOGUE_PAUSE_TOP.2 as i16 / 2, y, ramp(age, 6, 16));
        unfurl(DIALOGUE_PAUSE_BOTTOM, 160 - DIALOGUE_PAUSE_BOTTOM.2 as i16 / 2, bottom, ramp(age, 12, 16));
    }
    unsafe { FADE = ramp(age, 12, 12) };
}
/// A big item's card (`Shiny Control`'s and the Shaman's get-item message, the original's full-screen `Item Get`): the
/// whole view darkened as behind the pause screens, under their crest and, at `bottom`, their flourish when the
/// ornaments are in the frame's working set. The caller lays the item's name and lines out between them.
pub(crate) fn item_card(bottom: i16) {
    pause_backdrop(ITEM_SCREEN, crate::dialogue_art::pause_prepared(), bottom);
}
/// The card for this frame, composed after the rest of the panel; true while it is up.
// At size (dev 8 MiB fit, 12-06): its body runs only while an item's card is up.
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
pub fn card_prepare() -> bool {
    const ROW: i16 = 16;
    let (name, lines) = unsafe { (CARD_NAME, CARD_LINES) };
    if !card_modal() || name.is_empty() {
        return false;
    }
    item_card(CARD_LINE_Y + lines.len() as i16 * ROW);
    caps_text(160 - caps_width(name) / 2, CARD_NAME_Y, name, 0x80);
    for (i, line) in item_card_state::visible_lines().iter().enumerate() {
        text(160 - width(line) / 2, CARD_LINE_Y + i as i16 * ROW, line);
    }
    // The pieces: a row of squares above the name, the held ones lit.
    let (lit, of) = unsafe { CARD_PIECES };
    const SIDE: i16 = 14;
    const GAP: i16 = 4;
    let left = 160 - (i16::from(of) * (SIDE + GAP) - GAP) / 2;
    for i in 0..of.min(4) {
        let v = if i < lit { 230 } else { 60 };
        unsafe {
            BOXES[usize::from(i)] = RectFlat::new(left + i16::from(i) * (SIDE + GAP), CARD_NAME_Y - 24, SIDE as u16, SIDE as u16, v, v, v);
            BOX_COUNT = usize::from(i) + 1;
        }
    }
    true
}
/// The card's rows: the name in capitals at `CARD_NAME_Y`, the lines under it at the panel's pitch.
pub(crate) const CARD_NAME_Y: i16 = 98;
pub(crate) const CARD_LINE_Y: i16 = CARD_NAME_Y + 24;
const ITEM_SCREEN: u8 = 6;
const ITEM_TOP: i16 = 24;
// The shard and vessel counters begin 24 pixels above the title.
const _: () = assert!(ITEM_TOP + crate::dialogue_art::DIALOGUE_PAUSE_TOP.3 as i16 <= CARD_NAME_Y - 24);
/// A soft light behind the chosen row, brightest in the middle and gone at both ends.
fn row_glow(y: i16, height: i16) {
    glow(56, 264, y, height, ROW_GLOW);
}
pub(crate) fn glow(left: i16, right: i16, y: i16, height: i16, level: u8) {
    let mid = (left + right) / 2;
    let (bright, dark) = ((level, level, level), (0, 0, 0));
    unsafe {
        let n = BACKBOARD_COUNT;
        BACKBOARD[n] = QuadGouraudBlended::new(
            [(left, y), (mid, y), (left, y + height), (mid, y + height)],
            [dark, bright, dark, bright],
            BlendMode::Add,
        );
        BACKBOARD[n + 1] = QuadGouraudBlended::new(
            [(mid, y), (right, y), (mid, y + height), (right, y + height)],
            [bright, dark, bright, dark],
            BlendMode::Add,
        );
        BACKBOARD_COUNT = n + 2;
    }
}
/// The charm board's backdrop, as the source's `Charms` pane: the view blacked out, a purple glow
/// strongest up and to the left (a 3x3 grid of additive quads shaded from the middle out to
/// nothing at the screen's edge), and a soft light behind the chosen slot.
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
pub(crate) fn board_backdrop(left: i16, right: i16, y: i16, height: i16) {
    // Node colours at the four inner corners of the glow's 4x4 node grid; the outer ring is black.
    const XS: [i16; 4] = [0, 60, 180, 320];
    const YS: [i16; 4] = [0, 30, 120, 240];
    // The pane fades in over 0.2 s (FadeGroup on `Charms`).
    let fade = ramp(up_age(9), 0, 12);
    unsafe { LAST_ROWS = 0 };
    let scale = |v: u8| (u16::from(v) * u16::from(fade) / 128) as u8;
    let tone = |i: usize, j: usize| {
        let (r, g, b) = match (i, j) {
            (1, 1) => (140, 52, 196),
            (2, 1) => (96, 36, 140),
            (1, 2) => (84, 30, 124),
            (2, 2) => (44, 16, 66),
            _ => (0, 0, 0),
        };
        (scale(r), scale(g), scale(b))
    };
    let black = scale(255);
    unsafe {
        FADE = fade;
        BACKBOARD[0] = QuadGouraudBlended::new(
            [(0, 0), (320, 0), (0, 240), (320, 240)],
            [(black, black, black); 4],
            BlendMode::Subtract,
        );
        for r in 0..3 {
            for c in 0..3 {
                BACKBOARD[1 + r * 3 + c] = QuadGouraudBlended::new(
                    [(XS[c], YS[r]), (XS[c + 1], YS[r]), (XS[c], YS[r + 1]), (XS[c + 1], YS[r + 1])],
                    [tone(c, r), tone(c + 1, r), tone(c, r + 1), tone(c + 1, r + 1)],
                    BlendMode::Add,
                );
            }
        }
        BACKBOARD_COUNT = 10;
        BOX_COUNT = 0;
    }
    // The source's selection cursor breathes (four corner sprites moving 0.5 s out and 0.5 s in,
    // linear); the glow that stands in for it swells and fades on the same second.
    let beat = (psx_rt::interrupts::vblank_count() % 60) as u8;
    glow(left, right, y, height, ROW_GLOW / 2 + (if beat < 30 { beat } else { 60 - beat }) * ROW_GLOW / 60);
}
/// A one texel rule, as the source's under its "Collection" label.
pub(crate) fn board_rule(x: i16, y: i16, w: u16) {
    unsafe {
        BOXES[0] = RectFlat::new(x, y, w, 1, 150, 130, 176);
        BOX_COUNT = 1;
    }
}
/// A board art piece tinted (r, g, b) and added to what is behind it: the soul vessel's glow.
pub(crate) fn board_glow_art(piece: (usize, usize, u16, u16), x: i16, y: i16, (r, g, b): (u8, u8, u8)) {
    ornament_color(piece, x, y, u32::from(b) << 16 | u32::from(g) << 8 | u32::from(r), true, 128);
}
pub(crate) fn panel_text_gain(x: i16, y: i16, value: &str, gain: u8) {
    text_gain(x, y, value, gain);
}
/// The prompt marker last drawn: its world point, label, the vblank it first appeared at and the
/// vblank of the last frame that drew it.
static mut PROMPT: ([i32; 2], &'static str, u32, u32) = ([0; 2], "", 0, 0);
/// Vblanks a prompt takes to fade out (`FadeGroup` fadeOutTime 0.233).
const PROMPT_OUT: u32 = 14;
/// A prompt that `CONVO` does not answer is up.
fn module_prompting() -> bool {
    (unsafe { STATE.prompt.is_some() })
        || crate::shaman::prompt_x().is_some()
        || crate::mapper::prompting()
        || crate::sly::prompting()
        || crate::salubra::prompting()
        || crate::hunter::prompting()
        || crate::jiji::prompting()
        || crate::toll::prompting()
        || crate::stag::prompting()
}
/// Whether this frame needs the prompt's art: one is up, or one has just gone.
#[inline(never)]
pub(crate) fn prompt_up() -> bool {
    unsafe {
        CONVO.prompt.is_some()
            || module_prompting()
            || crate::pickups::prompt().is_some()
            || (*(&raw const BENCH_PROMPT)).is_some()
            || (!PROMPT.1.is_empty()
                && psx_rt::interrupts::vblank_count().wrapping_sub(PROMPT.3) <= PROMPT_OUT + 2)
    }
}
/// The source prompt marker over the marker's own world point (`ShowPromptMarker`: the spawned
/// `Arrow Prompt New` at the NPC's `Prompt Marker` child): the label in small capitals between a
/// curled flourish above and a chevron below, fading in over 0.4 s (its `FadeGroup`) as the flourish
/// opens, and out over 0.233 s once the prompt is gone (`HidePromptMarker`).
#[inline(never)]
fn prompt_marker(camera: (i32, i32), p: [i32; 2], label: &'static str) {
    let now = psx_rt::interrupts::vblank_count();
    let age = unsafe {
        if now.wrapping_sub(PROMPT.3) > 4 || PROMPT.0 != p {
            PROMPT.2 = now;
        }
        PROMPT = (p, label, PROMPT.2, now);
        now.wrapping_sub(PROMPT.2)
    };
    draw_prompt(camera, p, label, ramp(age.min(255) as u8, 0, 24), ramp(age.min(255) as u8, 0, 14), age);
}
/// The bench in reach (`bench.rs`): its `Prompt Marker` point (world, Q16), where the `Rest` marker stands.
pub(crate) static mut BENCH_PROMPT: Option<[i32; 2]> = None;
/// `Door Control`'s `In Range`: ShowPromptMarker `Enter` at the door's `Prompt Marker`, while the Knight stands in a
/// door gate that UP or DOWN would take (game/src/frame.rs sets it each tick it tests the gates).
pub(crate) static mut DOOR_PROMPT: Option<u8> = None;
/// The HUD's own pieces, drawn after the panel's (the control reminder, reminder.rs; the opening credits,
/// scene_triggers.rs): text at a brightness, with no typewriter and no panel fade.
pub(crate) fn hud_text(x: i16, y: i16, value: &str, gain: u8) {
    unsafe {
        TYPED = u16::MAX;
        FADE = 128;
    }
    text_gain(x, y, value, gain);
}
/// The reminder's button: `action`'s controller icon, top left at (`x`, `y`).
pub(crate) fn hud_icon(x: i16, y: i16, action: u8, gain: u8) {
    unsafe { FADE = 128 };
    icon(x, y, action, false, gain);
}
/// `action`'s controller icon in a dialogue box's ink, as one character of the box's text: it takes
/// `pad_icon::ADVANCE` of the line from `x` and the typewriter reaches it as it does a letter.
pub(crate) fn panel_icon(x: i16, y: i16, action: u8) {
    unsafe {
        if TYPED == 0 {
            return;
        }
        TYPED -= 1;
    }
    icon(x + 1, y, action, true, 0x80);
}
/// A flat box appended to what the panel drew this frame; dropped when the frame's boxes are used up.
pub(crate) fn hud_box(x: i16, y: i16, w: u16, h: u16, (r, g, b): (u8, u8, u8)) {
    unsafe {
        if BOX_COUNT < BOX_CAP {
            BOXES[BOX_COUNT] = RectFlat::new(x, y, w, h, r, g, b);
            BOX_COUNT += 1;
        }
    }
}
/// A band darkened by `level` in its middle and not at all at its left and right ends (subtracted), as the
/// reminder's `Backboard` (a soft-edged black fader).
pub(crate) fn hud_shade(left: i16, right: i16, y: i16, height: i16, level: u8) {
    let mid = (left + right) / 2;
    let (dark, none) = ((level, level, level), (0, 0, 0));
    unsafe {
        let n = BACKBOARD_COUNT;
        if n + 2 > BACKBOARDS {
            return;
        }
        BACKBOARD[n] = QuadGouraudBlended::new(
            [(left, y), (mid, y), (left, y + height), (mid, y + height)],
            [none, dark, none, dark],
            BlendMode::Subtract,
        );
        BACKBOARD[n + 1] = QuadGouraudBlended::new(
            [(mid, y), (right, y), (mid, y + height), (right, y + height)],
            [dark, none, dark, none],
            BlendMode::Subtract,
        );
        BACKBOARD_COUNT = n + 2;
    }
}
/// A prompt that was drawn a moment ago and is not any more.
#[inline(never)]
fn prompt_fade_out(camera: (i32, i32)) {
    let (p, label, gone) = unsafe {
        let gone = psx_rt::interrupts::vblank_count().wrapping_sub(PROMPT.3);
        (PROMPT.0, PROMPT.1, gone)
    };
    if !label.is_empty() && (1..=PROMPT_OUT).contains(&gone) {
        draw_prompt(camera, p, label, 128 - ramp(gone as u8, 0, PROMPT_OUT as u8), 128, 255);
    }
}
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
fn draw_prompt(camera: (i32, i32), p: [i32; 2], label: &'static str, fade: u8, open: u8, age: u32) {
    use crate::dialogue_art::DIALOGUE_PROMPT;
    let x = 160 + psx_math::int32::mul_shr_i32((p[0] - camera.0) >> 8, crate::KNIGHT_SCALE as i32, 20);
    let y = 120 - psx_math::int32::mul_shr_i32((p[1] - camera.1) >> 8, crate::KNIGHT_SCALE as i32, 20);
    let y = y.clamp(32, 220) as i16;
    if crate::dialogue_art::prompt_prepared() {
        let (x, left) = crate::menu::state::prompt_layout(x, label);
        unsafe { FADE = fade };
        unfurl(DIALOGUE_PROMPT, x - DIALOGUE_PROMPT.2 as i16 / 2, y - DIALOGUE_PROMPT.3 as i16 / 2, open);
        caps_text(left, y - 10, label, 0x80);
        unsafe { FADE = 128 };
        return;
    }
    // Without the art in this frame's working set: the label in a box, once it has stayed a while.
    if age < 4 {
        return;
    }
    let w = width(label);
    let x = (x - w as i32 / 2).clamp(4, 316 - w as i32) as i16;
    unsafe {
        BOXES[0] = RectFlat::new(x - 3, y - 2, w as u16 + 6, 18, 0, 0, 0);
        BOX_COUNT = 1;
    }
    text(x, y, label);
}
/// The wallet uses the panel font but sits under the same overlays as the masks.
pub fn append_wallet(ot: &mut OrderingTable<1>) {
    unsafe { (*(&raw mut GLYPHS)).prepend(true, |node, len| crate::display::ot_add(ot, 0, node, len)) };
}
/// Called before scenery/HUD insertions: prepend ordering puts the panel last.
pub fn append(ot: &mut OrderingTable<1>) {
    unsafe {
        (*(&raw mut GLYPHS)).prepend(false, |node, len| crate::display::ot_add(ot, 0, node, len));
        // Insertion prepends, so this lands between the box and the glyphs: a charm
        // icon sits on the board rather than behind it, and under its own row.
        crate::charms::append_icons(ot);
        for i in (0..BOX_COUNT).rev() {
            crate::display::ot_add(ot, 0, &mut BOXES[i], 3);
        }
        for i in (0..BACKBOARD_COUNT).rev() {
            crate::display::ot_add(
                ot,
                0,
                &mut *(&raw mut BACKBOARD[i]),
                QuadGouraudBlended::WORDS,
            );
        }
    }
}
