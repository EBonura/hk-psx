//! Cornifer's conversation and the map he sells, in every scene the port has
//! him in (host/cornifer.py documents the FSM this follows and asserts it
//! against the install). The Crossroads and Greenpath Cornifers run one FSM
//! template; a `Site` row holds what differs (the area's map bool, its price
//! and greeting, his `Left Bool` and `Encountered Bool`).
//!
//! Where he is: `Encounter` sets the site's `Encountered Bool` the first time
//! the hero body enters his `Encounter Range`. A later load of any Cornifer
//! scene runs `Init`'s `Not At <area>` chain, which turns every other site
//! whose mapper was encountered into a left one, and `Check Active` removes
//! this scene's Cornifer once his own `Left Bool` is set (`enter`).
//!
//! The dialogue panel uses the same fresh continue presses as other NPCs.
//! The yes/no box is the source’s `Text YN` with its `Toll
//! Cost`: the price shows beside the question, `Yes` is not selectable while
//! the wallet is short, and Yes takes the Geo before the map is handed over.
//! The first map ever raises the source's first-map prompt (`Get F Map` to
//! `Map Input`), which waits for jump, attack, cast or the map button.
use crate::persist;

/// One Cornifer: his scene and cooked NPC, the area's toll and conversation,
/// and the PlayerData field ids his FSM's variables name.
pub struct Site {
    pub scene: usize,
    pub source: u32,
    pub label: &'static str,
    pub marker: [i32; 2],
    /// `Map Cost`: the `Prices` sheet's `MAP_<Area>` times 0.75.
    pub price: u32,
    /// `Got Map Bool`, `Left Bool` and `Encountered Bool`.
    pub map: u32,
    pub left: u32,
    pub encountered: u32,
    /// `Encounter Range`'s trigger, Q16 world units.
    pub encounter: [i32; 4],
    pub greet: &'static [&'static [&'static str]],
    pub bought: &'static [&'static [&'static str]],
    /// `Get Map`'s banner: the UI sheet's `MAP_NAME_<Area>`.
    pub map_name: &'static str,
}
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../data/cornifer.rs"));
/// Map Get Msg's `Text` anchored x, 3.64 units, at 14 px a unit.
#[cfg(not(test))]
const MAP_TEXT_DX: i16 = 51;

/// The site row for this scene, if Cornifer is placed in it.
pub fn site_of(scene: usize) -> Option<usize> {
    SITES.iter().position(|s| s.scene == scene)
}
/// `Init` as a scene with Cornifer loads: `Not At <area>` for every other site
/// (an encountered mapper elsewhere has left), then `Check Active`. Returns
/// whether this scene's Cornifer is gone.
pub fn enter(pd: &mut impl Player, scene: usize) -> bool {
    let Some(here) = site_of(scene) else {
        return false;
    };
    for (i, site) in SITES.iter().enumerate() {
        if i != here && pd.get(site.encountered) {
            pd.set(site.left);
        }
    }
    pd.get(SITES[here].left)
}
/// `Encounter`: the hero body (left, bottom, right, top; Q16) inside the
/// site's `Encounter Range` sets its `Encountered Bool`.
pub fn encounter(pd: &mut impl Player, site: &Site, body: [i32; 4]) {
    let b = site.encounter;
    if b[0] <= body[2] && b[2] >= body[0] && b[1] <= body[3] && b[3] >= body[1] && !pd.get(site.encountered) {
        pd.set(site.encountered);
    }
}

const UP: u16 = 0x10;
const DOWN: u16 = 0x40;
const CROSS: u16 = 0x4000;
const CIRCLE: u16 = 0x2000;
const SQUARE: u16 = 0x8000;
/// The buttons the conversation owns while it is up.
#[path = "page_buttons.rs"]
mod page_buttons;
const ACTIONS: u16 = UP | DOWN | page_buttons::CONTINUE;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Talk {
    Meet,
    Greet,
    Again,
    Refuse,
    NotEnough,
    Bought,
    Intro1,
    Intro2,
    Iselda,
}
impl Talk {
    pub fn pages(self, site: &Site) -> &'static [&'static [&'static str]] {
        match self {
            Talk::Meet => MEET,
            Talk::Greet => site.greet,
            Talk::Again => AGAIN,
            Talk::Refuse => REFUSE,
            Talk::NotEnough => NOT_ENOUGH,
            Talk::Bought => site.bought,
            Talk::Intro1 => INTRO_1,
            Talk::Intro2 => INTRO_2,
            Talk::Iselda => ISELDA,
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Step {
    Pages(Talk, usize),
    YesNo(u8),
    FirstMap,
}

/// The PlayerData the conversation reads and writes, so the state machine can
/// be run on the host against a plain struct.
pub trait Player {
    fn get(&self, bit: u32) -> bool;
    fn set(&mut self, bit: u32);
}

pub struct Convo {
    pub step: Option<Step>,
    pub prompt: bool,
    /// The `SITES` row the conversation (or the prompt) is about.
    pub site: usize,
    /// `Spoken`: an FSM variable, so it lasts while the scene does.
    spoken: bool,
    spoken_scene: usize,
    previous: u16,
    release: bool,
}
#[derive(Default, Debug, PartialEq, Eq)]
pub struct Event {
    pub opened: bool,
    pub paid: u32,
    pub bought: bool,
}
impl Convo {
    pub const fn new() -> Self {
        Self {
            step: None,
            prompt: false,
            site: 0,
            spoken: false,
            spoken_scene: usize::MAX,
            previous: 0,
            release: false,
        }
    }
    pub fn open(&self) -> bool {
        self.step.is_some()
    }
    pub fn consumes_actions(&self) -> bool {
        self.open() || self.release
    }
    /// A tick the conversation is not stepped: its room's module is not loaded. Keeps `previous` the pad
    /// of this tick and lets `release` go once the actions are up, as `step` does, so a `cancel` never
    /// latches from a pad seen rooms ago (the Knight would then neither jump nor swing anywhere the
    /// module is not loaded).
    pub fn idle(&mut self, bits: u16) {
        self.previous = bits;
        if bits & ACTIONS == 0 {
            self.release = false;
        }
    }
    pub fn cancel(&mut self) {
        self.step = None;
        self.prompt = false;
        self.release = self.previous & ACTIONS != 0;
    }
    /// One tick. `in_range` is whether the hero body is inside Cornifer's talk
    /// trigger in `scene`; `geo` is the wallet. A scene with no Cornifer, or
    /// one whose Cornifer has left, never prompts (the caller passes
    /// `in_range` false for a gone one).
    pub fn step(
        &mut self,
        pd: &mut impl Player,
        scene: usize,
        in_range: bool,
        eligible: bool,
        bits: u16,
        geo: u32,
        map_button: u16,
        continue_page: impl Fn(&[&str]) -> bool,
    ) -> Event {
        let pressed = bits & !self.previous;
        self.previous = bits;
        if bits & ACTIONS == 0 {
            self.release = false;
        }
        if scene != self.spoken_scene {
            self.spoken = false;
            self.spoken_scene = scene;
        }
        let mut event = Event::default();
        let here = site_of(scene);
        let Some(step) = self.step else {
            self.prompt = eligible && !self.release && in_range && here.is_some();
            if let Some(site) = here {
                self.site = site;
            }
            if self.prompt && pressed & (UP | DOWN) != 0 {
                event.opened = true;
                // Open map Shop, then Convo Choice.
                pd.set(persist::OPENED_MAPPER_SHOP);
                self.step = Some(if !pd.get(persist::MET_CORNIFER) {
                    pd.set(persist::MET_CORNIFER);
                    self.spoken = true;
                    Step::Pages(Talk::Meet, 0)
                } else if pd.get(SITES[self.site].map) {
                    if !pd.get(persist::CORNIFER_INTRODUCED) {
                        pd.set(persist::CORNIFER_INTRODUCED);
                        Step::Pages(Talk::Intro1, 0)
                    } else {
                        Step::Pages(Talk::Bought, 0)
                    }
                } else if self.spoken {
                    Step::Pages(Talk::Again, 0)
                } else {
                    self.spoken = true;
                    Step::Pages(Talk::Greet, 0)
                });
                self.prompt = false;
            }
            return event;
        };
        if here != Some(self.site) {
            self.cancel();
            return event;
        }
        let site = &SITES[self.site];
        let affordable = geo >= site.price;
        self.step = match step {
            Step::Pages(talk, page)
                if pressed & page_buttons::CONTINUE != 0 && continue_page(talk.pages(site)[page]) =>
            {
                if page + 1 < talk.pages(site).len() {
                    Some(Step::Pages(talk, page + 1))
                } else {
                    match talk {
                        // Box Down 2, Box Up YN: the cursor starts on Yes when it can.
                        Talk::Meet | Talk::Greet | Talk::Again => {
                            Some(Step::YesNo(if affordable { 0 } else { 1 }))
                        }
                        Talk::Intro1 => Some(Step::Pages(Talk::Intro2, 0)),
                        _ => None,
                    }
                }
            }
            Step::YesNo(row) => {
                if pressed & (UP | DOWN) != 0 && affordable {
                    Some(Step::YesNo(1 - row))
                } else if pressed & CROSS != 0 && row == 0 && affordable {
                    // Take Geo, then Geo Pause and GetMap and First Map?.
                    event.paid = site.price;
                    event.bought = true;
                    pd.set(site.map);
                    if !pd.get(persist::HAS_MAP) {
                        pd.set(persist::HAS_MAP);
                        Some(Step::FirstMap)
                    } else {
                        None
                    }
                } else if pressed & CIRCLE != 0 || (pressed & CROSS != 0 && row == 1) {
                    Some(Step::Pages(
                        if affordable {
                            Talk::Refuse
                        } else {
                            Talk::NotEnough
                        },
                        0,
                    ))
                } else {
                    Some(step)
                }
            }
            // Map Input: jump, attack, cast or the map button.
            Step::FirstMap if pressed & (CROSS | SQUARE | CIRCLE | map_button) != 0 => {
                Some(Step::Pages(Talk::Iselda, 0))
            }
            other => Some(other),
        };
        if self.step.is_none() {
            self.cancel();
        }
        event
    }
}

/// The guest half: the one conversation, its telemetry and its drawing. Out
/// of the host test build, which runs `Convo` against a plain `Player`.
#[cfg(not(test))]
mod live {
    use super::*;
    struct Store;
    impl Player for Store {
        fn get(&self, bit: u32) -> bool {
            persist::player(bit)
        }
        fn set(&mut self, bit: u32) {
            persist::set_player(bit)
        }
    }
    static mut CONVO: Convo = Convo::new();
    /// This scene's Cornifer had left when it loaded (`Check Active`).
    static mut GONE: bool = false;
    #[no_mangle]
    pub static mut HK_CORNIFER_TALKS: u32 = 0;
    /// The scene's Cornifer, as of its load: 0 none placed, 1 present, 2 gone (his `Left Bool` was set).
    #[no_mangle]
    pub static mut HK_CORNIFER_HERE: u32 = 0;
    /// The sites whose map is owned, a bit per `SITES` row (1 the Crossroads, 2 Greenpath), as of the last scene
    /// load or purchase.
    #[no_mangle]
    pub static mut HK_CORNIFER_MAPS: u32 = 0;
    fn publish_maps() {
        let mut maps = 0;
        for (i, site) in SITES.iter().enumerate() {
            maps |= u32::from(persist::player(site.map)) << i;
        }
        unsafe {
            HK_CORNIFER_MAPS = maps;
        }
    }
    #[no_mangle]
    pub static mut HK_CORNIFER_SOLD: u32 = 0;
    /// The open step, for routes: 0 closed, 1 pages, 2 yes/no, 3 first-map prompt.
    #[no_mangle]
    pub static mut HK_CORNIFER_STEP: u32 = 0;
    /// Cornifer's prompt is up.
    pub fn prompting() -> bool {
        unsafe { (*(&raw const CONVO)).prompt }
    }
    pub fn open() -> bool {
        unsafe { CONVO.open() }
    }
    pub fn consumes_actions() -> bool {
        unsafe { CONVO.consumes_actions() }
    }
    /// See `Mapper::idle`.
    pub fn idle(bits: u16) {
        unsafe { CONVO.idle(bits) }
    }
    pub fn cancel() {
        unsafe {
            CONVO.cancel();
            HK_CORNIFER_STEP = 0;
        }
    }
    pub fn speaking() -> Option<u32> {
        open().then(|| SITES[unsafe { CONVO.site }].source)
    }
    /// Whether his name title is up: `Title Display` raises it as a talk opens only once `corniferIntroduced` is
    /// set, and the introduction itself raises it at `Introduce 2`, after `CORNIFER_INTRO_1`.
    pub fn shows_title() -> bool {
        let convo = unsafe { &*(&raw const CONVO) };
        convo.open()
            && persist::player(persist::CORNIFER_INTRODUCED)
            && !matches!(convo.step, Some(Step::Pages(Talk::Intro1, _)))
    }
    /// Whether this cooked NPC is a Cornifer this module speaks for.
    pub fn owns(scene: usize, source: u32) -> bool {
        site_of(scene).is_some_and(|i| SITES[i].source == source)
    }
    /// A scene has loaded: `Init` (`enter`). Resident, beside `gone`, so a left
    /// Cornifer is neither drawn nor talked to whatever the module holds.
    pub fn enter_scene(scene: usize) {
        let gone = enter(&mut Store, scene);
        publish_maps();
        unsafe {
            GONE = gone;
            HK_CORNIFER_HERE = match site_of(scene) {
                None => 0,
                Some(_) if gone => 2,
                Some(_) => 1,
            };
        }
    }
    /// Whether this cooked NPC is a Cornifer gone from the scene as it loaded.
    pub fn gone(scene: usize, source: u32) -> bool {
        (unsafe { GONE }) && owns(scene, source)
    }
    /// One tick; returns the Geo the purchase took. Never inlined: it is the
    /// `cornifer` room module's entry (host/code_modules.py), so a copy inlined
    /// into its caller would be resident code and leave the module empty.
    #[inline(never)]
    pub fn tick(
        scene: usize,
        body: [i32; 4],
        in_range: bool,
        eligible: bool,
        bits: u16,
        geo: u32,
    ) -> u32 {
        let convo = unsafe { &mut *(&raw mut CONVO) };
        let before = convo.step;
        let here = site_of(scene).filter(|_| unsafe { !GONE });
        if let Some(site) = here {
            encounter(&mut Store, &SITES[site], body);
        }
        let event = convo.step(
            &mut Store,
            scene,
            in_range,
            eligible,
            bits,
            geo,
            crate::game_map::MAP_BUTTON,
            crate::dialogue::continue_page,
        );
        unsafe {
            HK_CORNIFER_TALKS += u32::from(event.opened);
            HK_CORNIFER_SOLD += u32::from(event.bought);
            HK_CORNIFER_STEP = match convo.step {
                None => 0,
                Some(Step::Pages(..)) => 1,
                Some(Step::YesNo(_)) => 2,
                Some(Step::FirstMap) => 3,
            };
        }
        if event.opened {
            crate::audio::ui_confirm();
        }
        {
            use crate::scene_sfx as sfx;
            // Each talk's first box speaks (`Conversation Control`): `Meet` and the introductions `Cornifer_01`,
            // `Greet` one of four, `Again` `Cornifer_02`, `Refuse`, `Not Enough` and the Iselda mention `Cornifer_05`.
            if let Some(Step::Pages(talk, 0)) = convo.step {
                if before != convo.step {
                    let table: &[sfx::Sfx] = if talk == Talk::Greet {
                        &[sfx::CORNIFER_03, sfx::CORNIFER_06, sfx::CORNIFER_07, sfx::CORNIFER_08]
                    } else if talk == Talk::Again {
                        &[sfx::CORNIFER_02]
                    } else if talk == Talk::Meet || talk == Talk::Intro1 || talk == Talk::Intro2 {
                        &[sfx::CORNIFER_01]
                    } else if talk == Talk::Bought {
                        &[]
                    } else {
                        &[sfx::CORNIFER_05]
                    };
                    sfx::voice(table);
                }
            }
            // `Get F Map`: the first map's jingle.
            if convo.step == Some(Step::FirstMap) && before != convo.step {
                sfx::voice(&[sfx::SPELL_INFORMATION_SCREEN]);
            }
            // His AudioSource hums and scribbles from the start of the scene; `Box Up` stops it, `End` plays it again.
            if let (Some(site), None) = (here, convo.step) {
                sfx::loop_near(sfx::CORNIFER_SCRIBBLING_LOOP, SITES[site].marker, 4096, 4096);
            }
        }
        // Geo Pause and GetMap: UpdateGameMap after the bool is set.
        if event.bought {
            crate::game_map::update_game_map();
            publish_maps();
            // `Get Map` (a map after the first): Map Get Msg at once, held 4.25 s (sharedassets64 `Map Msg`).
            if let (Some(site), false) = (here, convo.step == Some(Step::FirstMap)) {
                crate::hud_msg::show(
                    crate::hud_msg::CORNER,
                    crate::hud_msg::corner(SITES[site].map_name, MAP_TEXT_DX, 255, crate::hud_msg::LARGE),
                    0,
                );
            }
        }
        event.paid
    }
    /// The first map's prompt (`FIRST MAP UP`: GET_MAP_1, hold the map button,
    /// GET_MAP_2), which Cornifer's `Get F Map` and Iselda's both raise.
    pub fn first_map_prompt() {
        use crate::dialogue::{panel_box, panel_text, panel_width};
        // The conversation box's line pitch.
        const ROW: i16 = 16;
        let y = panel_box(3);
        panel_text(160 - panel_width(GET_MAP_1) / 2, y, GET_MAP_1);
        // The Quick Map button's glyph: `quickMap` is the left bumper (`InputHandler` defaults), L1 on the
        // PlayStation pad, which is the port's `input::bind::QUICK_MAP`.
        const _: () = assert!(crate::input::bind::QUICK_MAP == psx_pad::button::L1);
        let hold = "L1";
        let line_w = panel_width(HOLD) + 8 + panel_width(hold);
        panel_text(160 - line_w / 2, y + ROW, HOLD);
        panel_text(160 - line_w / 2 + panel_width(HOLD) + 8, y + ROW, hold);
        panel_text(160 - panel_width(GET_MAP_2) / 2, y + 2 * ROW, GET_MAP_2);
    }
    /// Compose the panel, the box or the prompt label. Returns false when there
    /// is nothing of Cornifer's to draw, so the caller can draw something else.
    pub fn prepare(camera: (i32, i32), geo: u32) -> bool {
        use crate::dialogue::{
            panel_box, panel_pages, panel_price, panel_prompt, panel_text, panel_width,
        };
        // The conversation box's line pitch.
        const ROW: i16 = 16;
        let convo = unsafe { &*(&raw const CONVO) };
        let site = &SITES[convo.site];
        match convo.step {
            Some(Step::Pages(talk, page)) => panel_pages(talk.pages(site), page),
            Some(Step::YesNo(row)) => {
                let y = panel_box(4);
                let q = PROMPT[0][0];
                panel_text(160 - panel_width(q) / 2, y, q);
                // The box's Geo Text and Geo Sprite: the coin, then the toll.
                panel_price(y + ROW, site.price);
                let affordable = geo >= site.price;
                for (i, label) in ["Yes", "No"].iter().enumerate() {
                    let y = y + (2 + i as i16) * ROW;
                    if i == 0 && !affordable {
                        continue;
                    }
                    panel_text(146, y, label);
                    if row as usize == i {
                        panel_text(130, y, ">");
                    }
                }
            }
            Some(Step::FirstMap) => first_map_prompt(),
            None => {
                if !convo.prompt {
                    return false;
                }
                panel_prompt(camera, site.marker, site.label);
            }
        }
        true
    }
}
#[cfg(not(test))]
pub use live::*;

#[cfg(test)]
mod tests {
    use super::*;
    // PlayerData field ids reach 82 (`corn_greenpathLeft`), so the fake holds 128.
    struct Pd(u128);
    impl Player for Pd {
        fn get(&self, b: u32) -> bool {
            self.0 & (1 << b) != 0
        }
        fn set(&mut self, b: u32) {
            self.0 |= 1 << b;
        }
    }
    const CROSSROADS: usize = 0;
    const GREENPATH: usize = 1;
    fn press_at(c: &mut Convo, pd: &mut Pd, site: usize, bits: u16, geo: u32) -> Event {
        let e = c.step(pd, SITES[site].scene, true, true, bits, geo, 0x100, |_| true);
        c.step(pd, SITES[site].scene, true, true, 0, geo, 0x100, |_| true);
        e
    }
    fn press(c: &mut Convo, pd: &mut Pd, bits: u16, geo: u32) -> Event {
        press_at(c, pd, CROSSROADS, bits, geo)
    }
    const CORNIFER_PRICE: u32 = SITES[CROSSROADS].price;
    fn page_through(c: &mut Convo, pd: &mut Pd, geo: u32) {
        while let Some(Step::Pages(..)) = c.step {
            press(c, pd, CROSS, geo);
        }
    }
    #[test]
    fn accelerating_the_last_line_never_confirms_the_purchase() {
        for site in [CROSSROADS, GREENPATH] {
            let (mut c, mut pd) = (Convo::new(), Pd(0));
            let price = SITES[site].price;
            press_at(&mut c, &mut pd, site, UP, price);
            for (page, &text) in MEET.iter().enumerate() {
                let mut tick = |c: &mut Convo, bits, ready| c.step(
                    &mut pd, SITES[site].scene, true, true, bits, price, 0x100,
                    |lines| { assert_eq!(lines, text); ready },
                );
                assert!(!tick(&mut c, CROSS, false).bought);
                assert!(!tick(&mut c, CROSS, true).bought);
                assert_eq!(c.step, Some(Step::Pages(Talk::Meet, page)));
                tick(&mut c, 0, true);
                assert!(!tick(&mut c, CROSS, true).bought);
                tick(&mut c, 0, true);
            }
            assert_eq!(c.step, Some(Step::YesNo(0)));
            assert!(!pd.get(SITES[site].map));
            assert!(c.step(&mut pd, SITES[site].scene, true, true, CROSS, price, 0x100,
                |_| panic!("Yes/No is separate from speech")).bought);
        }
    }
    #[test]
    fn a_cancel_never_latches_from_a_pad_seen_in_another_room() {
        // Cornifer's room: a button is down at the last tick the conversation is stepped. The Knight leaves
        // for a room where the module is not loaded (only `idle` runs) with that button let go.
        let (mut c, mut pd) = (Convo::new(), Pd(0));
        c.step(&mut pd, SITES[CROSSROADS].scene, true, true, CROSS, 0, 0x100, |_| true);
        c.idle(0);
        c.cancel();
        assert!(!c.consumes_actions(), "the stale pad was cross; the Knight let go rooms ago");
        // A button really held at the cancel is still waited out, and goes when it is let go: even with
        // no module to step the conversation.
        c.idle(CROSS);
        c.cancel();
        assert!(c.consumes_actions());
        c.idle(0);
        assert!(!c.consumes_actions());
    }
    #[test]
    fn page_buttons_do_not_skip_the_offer_or_buy_a_map() {
        for key in [CIRCLE, SQUARE, CROSS, 0x1000, 0x800, 0x400, 0x200, 0x100, 8, 1] {
            let (mut c, mut pd) = (Convo::new(), Pd(0));
            let scene = SITES[CROSSROADS].scene;
            press(&mut c, &mut pd, DOWN, 100);
            for page in 0..MEET.len() {
                assert_eq!(c.step, Some(Step::Pages(Talk::Meet, page)));
                for _ in 0..3 {
                    let e = c.step(&mut pd, scene, true, true, key, 100, 0x100, |_| true);
                    assert!(!e.bought && e.paid == 0);
                }
                c.step(&mut pd, scene, true, true, 0, 100, 0x100, |_| true);
            }
            assert_eq!(c.step, Some(Step::YesNo(0)), "key {key:x}");
            assert!(!press(&mut c, &mut pd, CIRCLE, 100).bought);
            assert_eq!(c.step, Some(Step::Pages(Talk::Refuse, 0)));
            assert!(!pd.get(persist::HAS_MAP));
        }
    }
    #[test]
    fn first_talk_meets_sells_and_mentions_iselda() {
        let (mut c, mut pd) = (Convo::new(), Pd(0));
        assert!(press(&mut c, &mut pd, UP, 100).opened);
        assert_eq!(c.step, Some(Step::Pages(Talk::Meet, 0)));
        assert!(pd.get(persist::MET_CORNIFER) && pd.get(persist::OPENED_MAPPER_SHOP));
        page_through(&mut c, &mut pd, 100);
        assert_eq!(c.step, Some(Step::YesNo(0)));
        let e = press(&mut c, &mut pd, CROSS, 100);
        assert_eq!((e.paid, e.bought), (CORNIFER_PRICE, true));
        assert!(pd.get(persist::MAP_CROSSROADS) && pd.get(persist::HAS_MAP));
        assert_eq!(c.step, Some(Step::FirstMap));
        press(&mut c, &mut pd, 0x100, 100);
        assert_eq!(c.step, Some(Step::Pages(Talk::Iselda, 0)));
        page_through(&mut c, &mut pd, 100);
        assert_eq!(c.step, None);
        // Next talk: the introduction, once, then the bought line.
        press(&mut c, &mut pd, UP, 70);
        assert_eq!(c.step, Some(Step::Pages(Talk::Intro1, 0)));
        page_through(&mut c, &mut pd, 70);
        assert_eq!(c.step, None);
        press(&mut c, &mut pd, UP, 70);
        assert_eq!(c.step, Some(Step::Pages(Talk::Bought, 0)));
    }
    #[test]
    fn a_short_wallet_cannot_say_yes_and_hears_not_enough() {
        let (mut c, mut pd) = (Convo::new(), Pd(0));
        press(&mut c, &mut pd, UP, CORNIFER_PRICE - 1);
        page_through(&mut c, &mut pd, CORNIFER_PRICE - 1);
        assert_eq!(c.step, Some(Step::YesNo(1)));
        press(&mut c, &mut pd, UP, CORNIFER_PRICE - 1);
        assert_eq!(c.step, Some(Step::YesNo(1)));
        let e = press(&mut c, &mut pd, CROSS, CORNIFER_PRICE - 1);
        assert_eq!(e.paid, 0);
        assert!(!pd.get(persist::MAP_CROSSROADS));
        assert_eq!(c.step, Some(Step::Pages(Talk::NotEnough, 0)));
        page_through(&mut c, &mut pd, 0);
        // Spoken this visit: Again, not Greet.
        press(&mut c, &mut pd, UP, 0);
        assert_eq!(c.step, Some(Step::Pages(Talk::Again, 0)));
    }
    #[test]
    fn no_with_the_geo_in_hand_is_a_refusal() {
        let (mut c, mut pd) = (Convo::new(), Pd(1 << persist::MET_CORNIFER));
        press(&mut c, &mut pd, UP, 500);
        assert_eq!(c.step, Some(Step::Pages(Talk::Greet, 0)));
        page_through(&mut c, &mut pd, 500);
        press(&mut c, &mut pd, DOWN, 500);
        press(&mut c, &mut pd, CROSS, 500);
        assert_eq!(c.step, Some(Step::Pages(Talk::Refuse, 0)));
    }
    #[test]
    fn the_sites_are_the_crossroads_and_greenpath() {
        assert_eq!(SITES.len(), 2);
        assert_eq!(SITES[CROSSROADS].map, persist::MAP_CROSSROADS);
        assert_eq!(SITES[GREENPATH].map, persist::MAP_GREENPATH);
        // `Set Map Price`: the sheet's MAP_CROSSROADS 40 and MAP_GREENPATH 80, times 0.75.
        assert_eq!((SITES[CROSSROADS].price, SITES[GREENPATH].price), (30, 60));
        assert!(SITES[CROSSROADS].scene != SITES[GREENPATH].scene);
    }
    #[test]
    fn greenpath_sells_its_own_map_and_greets_with_its_own_line() {
        let (mut c, mut pd) = (Convo::new(), Pd(0));
        // Met and holding the Crossroads map already: Greenpath still greets and sells.
        pd.set(persist::MET_CORNIFER);
        pd.set(persist::MAP_CROSSROADS);
        pd.set(persist::HAS_MAP);
        pd.set(persist::CORNIFER_INTRODUCED);
        press_at(&mut c, &mut pd, GREENPATH, UP, 100);
        assert_eq!(c.step, Some(Step::Pages(Talk::Greet, 0)));
        assert!(core::ptr::eq(Talk::Greet.pages(&SITES[GREENPATH]), SITES[GREENPATH].greet));
        while let Some(Step::Pages(..)) = c.step {
            press_at(&mut c, &mut pd, GREENPATH, CROSS, 100);
        }
        assert_eq!(c.step, Some(Step::YesNo(0)));
        let e = press_at(&mut c, &mut pd, GREENPATH, CROSS, 100);
        assert_eq!((e.paid, e.bought), (SITES[GREENPATH].price, true));
        assert!(pd.get(persist::MAP_GREENPATH));
        // Not the first map: no first-map prompt, straight to the end.
        assert_eq!(c.step, None);
        press_at(&mut c, &mut pd, GREENPATH, UP, 40);
        assert_eq!(c.step, Some(Step::Pages(Talk::Bought, 0)));
        // The Crossroads one still sells nothing new: his map is the Crossroads one, already held.
        let (mut d, _) = (Convo::new(), ());
        press_at(&mut d, &mut pd, CROSSROADS, UP, 40);
        assert_eq!(d.step, Some(Step::Pages(Talk::Bought, 0)));
    }
    #[test]
    fn a_conversation_does_not_follow_the_knight_into_the_other_site() {
        let (mut c, mut pd) = (Convo::new(), Pd(0));
        press_at(&mut c, &mut pd, CROSSROADS, UP, 100);
        assert!(c.open());
        c.step(&mut pd, SITES[GREENPATH].scene, true, true, 0, 100, 0x100, |_| true);
        assert!(!c.open());
    }
    #[test]
    fn meeting_him_in_greenpath_takes_him_out_of_the_crossroads() {
        let mut pd = Pd(0);
        let (cross, green) = (&SITES[CROSSROADS], &SITES[GREENPATH]);
        // Nothing encountered: both are there.
        assert!(!enter(&mut pd, cross.scene));
        assert!(!enter(&mut pd, green.scene));
        // The Crossroads Encounter Range: only the trigger's box sets it.
        let b = cross.encounter;
        encounter(&mut pd, cross, [b[2] + 1, b[1], b[2] + 2, b[3]]);
        assert!(!pd.get(cross.encountered));
        encounter(&mut pd, cross, [b[0], b[1], b[0] + 1, b[1] + 1]);
        assert!(pd.get(cross.encountered));
        // Back into the Crossroads scene: its own Not At is skipped, so he stays.
        assert!(!enter(&mut pd, cross.scene));
        assert!(!pd.get(cross.left));
        // Greenpath's Init: Not At Crossroads sets corn_crossroadsLeft; Greenpath's own Cornifer stays.
        assert!(!enter(&mut pd, green.scene));
        assert!(pd.get(cross.left));
        assert_eq!(cross.left, 38, "corn_crossroadsLeft");
        // And the Crossroads Cornifer's Check Active destroys him on the next load.
        assert!(enter(&mut pd, cross.scene));
        // A scene with no Cornifer runs nothing.
        assert!(!enter(&mut pd, usize::MAX));
    }
}
