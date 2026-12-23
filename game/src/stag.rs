//! The stag stations (host/stag.py documents the FSMs this follows and asserts them against the install).
//!
//! A station's toll box is a toll machine (game/src/toll.rs pays it: `Yes` sets the station's opened field and
//! `stationsOpened`). Once the station is open, its `Bell` rings to a nail hit and sends STAG BELL RUNG; a Stag away
//! from this station (`stagPosition` is another's number) arrives, taking `stagPosition`, and stands there. Up or Down in
//! his `Travel Range` runs `Meeting` (STAG_MEET, which sets `metStag`) the first time, then `Open map`: the stag
//! menu lists every station whose row `UI List Stag` shows. Choosing the station he is at cancels (`Current
//! Location Check`); choosing another sets `stagPosition` and rides there (`Fade`, `Go To Stag Cutscene`): the
//! Knight arrives at the destination's door_stagExit (`CinematicPlayer.FinishVideo`), where the Stag is already
//! present because `stagPosition` is that station's.
//!
//! The state machine is `Stag`, run on the host in its tests; the guest half (`live`) is in the `toll` room
//! module, which every station room carries for its bell box (host/code_modules.py).
//!
//! Cinematic_Stag_travel is still a fade. Dirtmouth's station has no gate on its menu row.
//! Its lift, Gate Switch and Station Door
//! are game/src/lift.rs and the shared switches (host/world_links.py).
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../data/stag.rs"));

const UP: u16 = 0x10;
// Stag Bell on level77:1077, level145:1769 and level9:1227. Yes runs
// LookUpEnd (resources.assets:20600, 3 frames at 20 fps), then a half
// second pause. Box_disappear finishes before its 3.5 second failsafe.
// Bell Up Pause waits 2.3s. Both box clips use sharedassets9.assets:202.
const BOX_DROP: u16 = 3 * 3 + 30;
const GRATE: u16 = BOX_DROP + 36 * 4;
const BELL_UP: u16 = GRATE + 138;
const READY: u16 = BELL_UP + 7 * 4;
const DOWN: u16 = 0x40;
const CROSS: u16 = 0x4000;
const CIRCLE: u16 = 0x2000;
#[path = "page_buttons.rs"]
mod page_buttons;
const ACTIONS: u16 = UP | DOWN | page_buttons::CONTINUE;

/// The PlayerData a station reads and writes.
pub trait Fields {
    fn flag(&self, field: usize) -> bool;
    fn stag_position(&self) -> i32;
    fn set_stag_position(&mut self, position: i32);
    fn met_stag(&self) -> bool;
    fn set_met_stag(&mut self);
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Phase {
    /// Not a station scene, or the station is shut (`Station Closed`).
    Shut,
    /// Already paid, but the bell child only activates in Opened.
    Opening(u16),
    /// Open, the Stag at another station: the bell calls him.
    Away,
    /// STAG BELL RUNG: `Arrive Pause` to `Activate 2`, this many ticks left.
    Arriving(u16),
    /// He stands here; `Travel Range` answers UP.
    Present,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Panel {
    /// `Meeting`: this page of STAG_MEET, which goes on to the menu.
    Meet(u8),
    /// `Open map`: the menu, the cursor on this listed row.
    Menu(u8),
    /// His own `Conversation Control` (`Listen`): this line, this page.
    Line(Line, u8),
}
/// What `Listen` says: `Meet` (unmet), the station's line once per visit, then `Exhausted`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Line {
    Meet,
    Location,
    End,
}
/// Which prompt is up.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Prompt {
    /// `Travel Range`: `Listen` until he is met (`Met Before?`), then `Travel`.
    Travel,
    /// His `npc_control`: `Listen`.
    Listen,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Event {
    pub box_drop: bool,
    pub bell_up: bool,
    /// The bell rang.
    pub rang: bool,
    /// The ring called him: `Arrive Pause` (`stag_arrive`).
    pub called: bool,
    /// Arrive's two animation events start and stop the rumble.
    pub rumble: bool,
    pub impact: bool,
    /// The Stag finished arriving.
    pub arrived: bool,
    /// A panel came up: the menu or `Meeting` (`Open map`, `Meeting`), or a `Listen` line.
    pub opened: bool,
    /// The `Listen` line that came up, if that is what opened.
    pub line: Option<Line>,
    /// `Fade`: ride to this `STATIONS` index.
    pub travel: Option<u8>,
}

pub struct Stag {
    /// The `STATIONS` row of the loaded scene, if it has one.
    here: Option<u8>,
    pub phase: Phase,
    pub panel: Option<Panel>,
    pub prompt: Option<Prompt>,
    /// `Location Convo`, an FSM variable: the station's line has been said this visit.
    location_said: bool,
    /// 8 frames of ring then 24 looping idle frames, all at 15 Hz.
    bell_age: u8,
    previous: u16,
    release: bool,
}

/// A `Listen` line's pages in the text tables: its first and the one after its last.
pub fn line_pages(line: Line, s: &Station) -> [u8; 2] {
    match line {
        Line::Meet => MEET,
        Line::Location => s.location,
        Line::End => END_SPEAK,
    }
}
/// One page's lines out of the text tables, into `out`; returns how many.
#[inline(always)]
pub fn page_lines(page: u8, out: &mut [&'static str; MAX_LINES]) -> usize {
    let first = STAG_PAGES[page as usize] as usize;
    let last = STAG_PAGES[page as usize + 1] as usize;
    let mut n = 0;
    while n < last - first && n < MAX_LINES {
        let (a, b) = (STAG_LINES[first + n] as usize, STAG_LINES[first + n + 1] as usize);
        // The cook writes printable ASCII only (host/npc_dialogue.py `_quote`'s rule).
        out[n] = unsafe { core::str::from_utf8_unchecked(&STAG_TEXT[a..b]) };
        n += 1;
    }
    n
}
/// The `STATIONS` row of a scene.
pub fn station_of(scene: usize) -> Option<u8> {
    STATIONS.iter().position(|s| s.scene == scene).map(|i| i as u8)
}
fn overlaps(a: [i32; 4], b: [i32; 4]) -> bool {
    a[0] <= b[2] && a[2] >= b[0] && a[1] <= b[3] && a[3] >= b[1]
}
/// The menu rows `UI List Stag` shows, in order, as `MENU` indices.
pub fn listed(fields: &impl Fields) -> impl Iterator<Item = u8> + '_ {
    MENU.iter()
        .enumerate()
        .filter(move |(_, r)| r.listed_when.map_or(true, |f| fields.flag(f)))
        .map(|(i, _)| i as u8)
}

impl Stag {
    pub const fn new() -> Self {
        Self {
            here: None,
            phase: Phase::Shut,
            panel: None,
            prompt: None,
            location_said: false,
            bell_age: 32,
            previous: 0,
            release: false,
        }
    }
    /// `Stag Control`'s `Init` as the scene loads: `Check if Station Opened`, `Check Position`.
    pub fn enter_scene(&mut self, scene: usize, fields: &impl Fields) {
        self.here = station_of(scene);
        self.panel = None;
        self.prompt = None;
        self.location_said = false;
        self.bell_age = 32;
        self.phase = match self.here.map(|i| &STATIONS[i as usize]) {
            None => Phase::Shut,
            Some(s) if !fields.flag(s.opened) => Phase::Shut,
            Some(s) if fields.stag_position() == s.position => Phase::Present,
            Some(_) => Phase::Away,
        };
    }
    pub fn open(&self) -> bool {
        self.panel.is_some()
    }
    pub fn consumes_actions(&self) -> bool {
        self.open() || self.release || matches!(self.phase, Phase::Opening(0..=9))
    }
    /// The Listen conversation alone plays Hero Look. Travel uses a
    /// separate Meeting state and menu, even when it shows the same text.
    pub fn listening(&self) -> bool {
        matches!(self.panel, Some(Panel::Line(..)))
    }
    pub fn title(&self) -> bool {
        matches!(self.panel, Some(Panel::Meet(_) | Panel::Line(..)))
    }
    /// Activate reveals the idle sprite as soon as Arrive ends. Only
    /// Activate 2, after its 0.75 s wait, enables the travel trigger.
    pub fn visible(&self) -> bool {
        matches!(self.phase, Phase::Present | Phase::Arriving(1..=45))
    }
    /// Arrive Anim starts both children together. Activate disables both
    /// when the 42-frame body finishes, before the 44-frame smoke ends.
    fn arrival(&self) -> Option<u32> {
        if let Phase::Arriving(left @ 46..=213) = self.phase {
            return Some((213 - left) as u32);
        }
        None
    }
    /// Slots follow hk-cook's resident_npcs. Idle frame zero is also the
    /// start of the box and grate disappearances. The grate is behind
    /// everything, then the Stag and dust, then the bell in front.
    fn layers(&self, mut draw: impl FnMut(usize, u32)) {
        let age = match self.phase {
            Phase::Shut => 0,
            Phase::Opening(t) => t.saturating_sub(1),
            _ => READY,
        };
        if age < GRATE + 19 * 4 {
            draw(4, age.saturating_sub(GRATE) as u32);
        }
        if age < GRATE {
            draw(3, age.saturating_sub(BOX_DROP) as u32);
        } else if age >= READY {
            if let Some(tick) = self.arrival() {
                draw(1, tick);
                draw(2, tick);
            }
            draw(6, 0);
            // Both Ring L and Ring R request Bell_ring R (level77:1076).
            if self.bell_age < 32 {
                draw(8, self.bell_age as u32);
            } else {
                draw(7, (self.bell_age - 32) as u32);
            }
        } else if age >= BELL_UP {
            draw(5, (age - BELL_UP) as u32);
        }
    }
    pub fn present(&self) -> bool {
        self.phase == Phase::Present
    }
    pub fn idle(&mut self, bits: u16) {
        self.previous = bits;
        if bits & ACTIONS == 0 {
            self.release = false;
        }
    }
    pub fn cancel(&mut self) {
        self.panel = None;
        self.prompt = None;
        self.release = self.previous & ACTIONS != 0;
    }
    /// Payment persists immediately. Returning to the room starts at Opened.
    pub fn opened(&mut self, fields: &impl Fields) {
        if let Some(s) = self.here.map(|i| &STATIONS[i as usize]) {
            if self.phase == Phase::Shut && fields.flag(s.opened) {
                self.phase = Phase::Opening(0);
            }
        }
    }
    /// One tick. `slash` is the bounds of the nail's swing this tick (`damages_enemy`), `body` the hero body.
    pub fn step(
        &mut self,
        fields: &mut impl Fields,
        slash: Option<[i32; 4]>,
        body: [i32; 4],
        eligible: bool,
        bits: u16,
    ) -> Event {
        let pressed = bits & !self.previous;
        self.previous = bits;
        if bits & ACTIONS == 0 {
            self.release = false;
        }
        let mut event = Event::default();
        let Some(index) = self.here else {
            return event;
        };
        let s = &STATIONS[index as usize];
        if let Phase::Opening(age) = self.phase {
            if age < READY {
                event.box_drop = age == BOX_DROP;
                event.bell_up = age == BELL_UP;
                self.phase = Phase::Opening(age + 1);
                return event;
            }
            self.phase = if fields.stag_position() == s.position { Phase::Present } else { Phase::Away };
        }
        // `Bell Control`: active while the station is open; a hit rings it. Only `Set Can Talk` (the Stag away)
        // answers STAG BELL RUNG.
        // level77:1076 Ring L/R waits 0.4s before Detect accepts a new
        // hit. The same slash can overlap on several simulation ticks.
        self.bell_age = if self.bell_age == 127 { 32 } else { self.bell_age + 1 };
        if self.phase != Phase::Shut && self.bell_age >= 24 && slash.is_some_and(|b| overlaps(b, s.bell)) {
            self.bell_age = 0;
            event.rang = true;
            if self.phase == Phase::Away {
                // `Opened?` sets stagPosition as he is called.
                fields.set_stag_position(s.position);
                self.phase = Phase::Arriving(s.arrive_ticks);
                event.called = true;
            }
        }
        if let Phase::Arriving(left) = self.phase {
            self.phase = if left <= 1 { Phase::Present } else { Phase::Arriving(left - 1) };
            // sharedassets9.assets:204 Arrive, 42 frames at 15 Hz after
            // Arrive Pause (1 s). Trigger frames 9 and 36 enter Shaking
            // and Shake respectively. Only animation completion activates.
            let elapsed = s.arrive_ticks - left + 1;
            event.rumble = (96..204).contains(&elapsed);
            event.impact = elapsed == 204;
            event.arrived = self.phase == Phase::Present;
        }
        let Some(panel) = self.panel else {
            let ready = eligible && !self.release && self.present();
            self.prompt = if ready && overlaps(body, s.travel) {
                Some(Prompt::Travel)
            } else if ready && overlaps(body, s.listen) {
                Some(Prompt::Listen)
            } else {
                None
            };
            if self.prompt.is_some() && pressed & (UP | DOWN) != 0 {
                event.opened = true;
                self.panel = Some(match self.prompt {
                    Some(Prompt::Travel) if fields.met_stag() => Panel::Menu(0),
                    Some(Prompt::Travel) => {
                        fields.set_met_stag();
                        Panel::Meet(0)
                    }
                    // `Remember Convo`: MEET while unmet; `Convo Choice`: the station's line, then `Exhausted`.
                    _ => {
                        let line = if !fields.met_stag() {
                            fields.set_met_stag();
                            Line::Meet
                        } else if !self.location_said {
                            self.location_said = true;
                            Line::Location
                        } else {
                            Line::End
                        };
                        event.line = Some(line);
                        Panel::Line(line, 0)
                    }
                });
                self.prompt = None;
            }
            return event;
        };
        match panel {
            Panel::Line(line, page) => {
                let pages = line_pages(line, s);
                if pressed & page_buttons::CONTINUE == 0 {
                    return event;
                }
                if page + 1 >= pages[1] - pages[0] {
                    // `Talk End Anim`, `Box Down`: back to him, no menu.
                    self.cancel();
                } else {
                    self.panel = Some(Panel::Line(line, page + 1));
                }
            }
            Panel::Meet(page) => {
                if pressed & page_buttons::CONTINUE != 0 {
                    // `Box Down` goes on to `Open map`.
                    self.panel = Some(if page + 1 < MEET[1] - MEET[0] {
                        Panel::Meet(page + 1)
                    } else {
                        Panel::Menu(0)
                    });
                }
            }
            Panel::Menu(row) => {
                let rows = listed(fields).count() as u8;
                if pressed & CIRCLE != 0 || rows == 0 {
                    // The menu's cancel: `HUD Return`, `Meeting End`.
                    self.cancel();
                } else if pressed & DOWN != 0 {
                    self.panel = Some(Panel::Menu((row + 1) % rows));
                } else if pressed & UP != 0 {
                    self.panel = Some(Panel::Menu((row + rows - 1) % rows));
                } else if pressed & CROSS != 0 {
                    let to = listed(fields).nth(row as usize).map(|m| MENU[m as usize].station);
                    self.cancel();
                    // `Current Location Check`: the station he stands at cancels.
                    if let Some(to) = to.filter(|&to| STATIONS[to as usize].position != s.position) {
                        fields.set_stag_position(STATIONS[to as usize].position);
                        event.travel = Some(to);
                    }
                }
            }
        }
        event
    }
}

/// The guest half: the one station, its telemetry and its drawing. `tick` and `prepare` are in the `toll` room
/// module; the rest is resident.
#[cfg(not(test))]
mod live {
    use super::*;
    use crate::player_data::{self as pd, MET_STAG, STAG_POSITION};
    struct Store;
    impl Fields for Store {
        fn flag(&self, field: usize) -> bool {
            pd::store().flag(field)
        }
        fn stag_position(&self) -> i32 {
            pd::store().get(STAG_POSITION)
        }
        fn set_stag_position(&mut self, position: i32) {
            pd::store().set(STAG_POSITION, position);
        }
        fn met_stag(&self) -> bool {
            pd::store().flag(MET_STAG)
        }
        fn set_met_stag(&mut self) {
            pd::store().put(MET_STAG, true);
        }
    }
    static mut STATION: Stag = Stag::new();
    /// A ride chosen this tick, which the frame takes as an exit (`take_travel`).
    static mut TRAVEL: Option<u8> = None;
    /// Rings of the bell, arrivals, rides, and the phase (0 shut, 1 away, 2 arriving, 3 present), for routes.
    #[no_mangle]
    pub static mut HK_STAG_RINGS: u32 = 0;
    #[no_mangle]
    pub static mut HK_STAG_ARRIVALS: u32 = 0;
    #[no_mangle]
    pub static mut HK_STAG_RIDES: u32 = 0;
    #[no_mangle]
    pub static mut HK_STAG_PHASE: u32 = 0;
    /// The panel: 0 none, 1 STAG_MEET on the way to the menu, 2 the menu; `Listen`'s 3 Meet, 4 the station's
    /// line, 5 Exhausted.
    #[no_mangle]
    pub static mut HK_STAG_PANEL: u32 = 0;
    fn station() -> &'static mut Stag {
        unsafe { &mut *(&raw mut STATION) }
    }
    pub fn enter_scene(scene: usize) {
        station().enter_scene(scene, &Store);
        unsafe { SLASH = None; }
        publish();
    }
    pub fn open() -> bool {
        station().open()
    }
    pub fn title() -> bool {
        station().title()
    }
    pub fn listening() -> bool {
        station().listening()
    }
    pub fn prompting() -> bool {
        station().prompt.is_some()
    }
    pub fn consumes_actions() -> bool {
        station().consumes_actions()
    }
    pub fn idle(bits: u16) {
        station().idle(bits)
    }
    pub fn cancel() {
        station().cancel();
        unsafe {
            HK_STAG_PANEL = 0;
        }
    }
    /// Whether this cooked NPC is a station's Stag who is not standing there (away or still arriving).
    pub fn gone(scene: usize, source: u32) -> bool {
        STATIONS.iter().any(|s| s.scene == scene && s.source == source) && !station().visible()
    }
    pub fn at_station() -> bool {
        station().here.is_some()
    }
    #[inline(never)]
    pub fn draw(n: &crate::world::Npc, bank: &crate::Room, camera: (i32, i32)) -> u32 {
        let st = station();
        let Some(i) = st.here else { return 0 };
        if STATIONS[i as usize].source != n.source_id { return 0; }
        let mut prims = 0;
        st.layers(|slot, age| {
            let f = crate::clip_frame(bank, n.clip_base as usize + slot, age);
            prims += crate::draw_at(bank, f, n.position, camera, false);
        });
        prims
    }
    /// The bell box was paid (game/src/toll.rs).
    pub fn box_paid() {
        station().opened(&Store);
        publish();
    }
    /// The nail's swing this tick, which the bell answers on the station's next tick.
    static mut SLASH: Option<[i32; 4]> = None;
    pub fn note_slash(bounds: Option<[i32; 4]>) {
        unsafe {
            if bounds.is_some() {
                SLASH = bounds;
            }
        }
    }
    pub fn take_slash() -> Option<[i32; 4]> {
        unsafe { (*(&raw mut SLASH)).take() }
    }
    /// The ride chosen this tick: the destination's arrival point and region.
    pub fn take_travel() -> Option<&'static Station> {
        unsafe { (*(&raw mut TRAVEL)).take() }.map(|i| &STATIONS[i as usize])
    }
    fn publish() {
        unsafe {
            HK_STAG_PHASE = match station().phase {
                Phase::Shut | Phase::Opening(_) => 0,
                Phase::Away => 1,
                Phase::Arriving(_) => 2,
                Phase::Present => 3,
            };
            HK_STAG_PANEL = match station().panel {
                None => 0,
                Some(Panel::Meet(_)) => 1,
                Some(Panel::Menu(_)) => 2,
                Some(Panel::Line(Line::Meet, _)) => 3,
                Some(Panel::Line(Line::Location, _)) => 4,
                Some(Panel::Line(Line::End, _)) => 5,
            };
        }
    }
    /// One tick.
    #[inline(never)]
    pub fn tick(slash: Option<[i32; 4]>, body: [i32; 4], eligible: bool, bits: u16) {
        let st = station();
        if st.title() {
            crate::dialogue::speech_input(&mut st.previous, bits);
        }
        let event = st.step(&mut Store, slash, body, eligible, bits);
        unsafe {
            HK_STAG_RINGS += u32::from(event.rang);
            HK_STAG_ARRIVALS += u32::from(event.arrived);
            if let Some(to) = event.travel {
                HK_STAG_RIDES += 1;
                TRAVEL = Some(to);
            }
        }
        use crate::scene_sfx::{voice, voice_one, BELL_HIT, STAG_01, STAG_02, STAG_03, STAG_04, STAG_05, STAG_ARRIVE};
        if event.rumble {
            crate::camera::rumble_small();
        } else if event.impact {
            crate::camera::request(crate::camera::Shake::Average);
        }
        if event.box_drop {
            voice_one(crate::scene_sfx::TOLL_MACHINE_ACTIVATE);
        }
        if event.bell_up {
            voice_one(crate::scene_sfx::BELL_RISE);
        }
        if event.rang {
            voice_one(BELL_HIT);
        }
        if event.called {
            voice_one(STAG_ARRIVE);
        }
        if event.opened {
            crate::audio::ui_confirm();
            // `Meeting`, `Open map`, `Meet` and `Convo Choice` each play one of his five; `Exhausted` plays `Stag_01`.
            if event.line == Some(Line::End) {
                voice_one(STAG_01);
            } else {
                voice(&[STAG_01, STAG_02, STAG_03, STAG_04, STAG_05]);
            }
        }
        if event.travel.is_some() {
            crate::persist::publish();
        }
        publish();
    }
    /// Compose the panel or the prompt label. False when there is nothing of the station's to draw.
    #[inline(never)]
    pub fn prepare(camera: (i32, i32)) -> bool {
        use crate::dialogue::{panel_box, panel_lines, panel_prompt, panel_text, panel_width};
        const ROW: i16 = 16;
        let s = station();
        match s.panel {
            Some(Panel::Meet(page)) => {
                let mut lines = [""; MAX_LINES];
                let n = page_lines(MEET[0] + page, &mut lines);
                panel_lines(&lines[..n], true);
                true
            }
            Some(Panel::Line(line, page)) => {
                let pages = line_pages(line, &STATIONS[s.here.unwrap_or(0) as usize]);
                let mut lines = [""; MAX_LINES];
                let n = page_lines(pages[0] + page, &mut lines);
                panel_lines(&lines[..n], pages[0] + page + 1 < pages[1]);
                true
            }
            Some(Panel::Menu(cursor)) => {
                let rows = listed(&Store).count() as i16;
                let y = panel_box(rows + 2);
                panel_text(160 - panel_width(TITLE) / 2, y, TITLE);
                for (i, m) in listed(&Store).enumerate() {
                    let label = MENU[m as usize].label;
                    let y = y + (i as i16 + 2) * ROW;
                    panel_text(160 - panel_width(label) / 2, y, label);
                    if i == cursor as usize {
                        panel_text(160 - panel_width(label) / 2 - 16, y, ">");
                    }
                }
                true
            }
            None => {
                let (Some(prompt), Some(here)) = (s.prompt, s.here.map(|i| &STATIONS[i as usize])) else {
                    return false;
                };
                match prompt {
                    // `Met Before?` relabels the Travel Range's prompt `Listen` until he is met; then `Travel`.
                    Prompt::Travel => {
                        let label = if Store.met_stag() { "Travel" } else { "Listen" };
                        panel_prompt(camera, here.marker, label);
                    }
                    Prompt::Listen => panel_prompt(camera, here.listen_marker, "Listen"),
                }
                true
            }
        }
    }
}
#[cfg(not(test))]
pub use live::*;

#[cfg(test)]
mod tests {
    use super::*;
    struct Pd {
        flags: [bool; 256],
        position: i32,
        met: bool,
    }
    impl Fields for Pd {
        fn flag(&self, field: usize) -> bool {
            self.flags[field]
        }
        fn stag_position(&self) -> i32 {
            self.position
        }
        fn set_stag_position(&mut self, position: i32) {
            self.position = position;
        }
        fn met_stag(&self) -> bool {
            self.met
        }
        fn set_met_stag(&mut self) {
            self.met = true;
        }
    }
    fn fresh() -> Pd {
        Pd { flags: [false; 256], position: -1, met: false }
    }
    fn press(st: &mut Stag, pd: &mut Pd, slash: Option<[i32; 4]>, body: [i32; 4], bits: u16) -> Event {
        let e = st.step(pd, slash, body, true, bits);
        let r = st.step(pd, None, body, true, 0);
        Event { arrived: e.arrived || r.arrived, ..e }
    }
    #[test]
    fn a_shut_station_ignores_the_bell_and_an_open_one_calls_the_stag() {
        let s = &STATIONS[0];
        let mut pd = fresh();
        let mut st = Stag::new();
        st.enter_scene(s.scene, &pd);
        assert_eq!(st.phase, Phase::Shut);
        assert!(!st.step(&mut pd, Some(s.bell), s.travel, true, 0).rang);
        pd.flags[s.opened] = true;
        st.opened(&pd);
        for age in 0..349 {
            let e = st.step(&mut pd, Some(s.bell), s.travel, true, 0);
            assert_eq!(st.consumes_actions(), age < 9, "RegainControl at LookUpEnd");
            assert_eq!(e.box_drop, age == 39);
            assert_eq!(e.bell_up, age == 321);
            assert!(!e.rang && !e.called && !st.present());
        }
        let e = st.step(&mut pd, Some(s.bell), s.travel, true, 0);
        assert!(e.rang);
        assert_eq!(pd.position, s.position, "Opened? takes stagPosition as he is called");
        assert!(!e.rumble && !e.impact);
        for elapsed in 2..=s.arrive_ticks {
            let tick = st.step(&mut pd, None, s.travel, true, 0);
            assert_eq!(tick.rumble, (96..204).contains(&elapsed));
            assert_eq!(tick.impact, elapsed == 204);
            assert_eq!(st.arrival(), (60..228).contains(&elapsed).then(|| (elapsed - 60) as u32));
            assert_eq!(st.visible(), elapsed >= 228);
            assert_eq!(st.present(), elapsed == 273);
        }
        assert!(st.present());
    }
    #[test]
    fn machinery_tracks_payment_ring_arrival_and_idle_on_all_three_stations() {
        let layers = |st: &Stag| {
            let mut frames = Vec::new();
            st.layers(|slot, tick| frames.push((slot, tick)));
            frames
        };
        for s in STATIONS {
            let mut pd = fresh();
            pd.position = -1;
            let mut st = Stag::new();
            st.enter_scene(s.scene, &pd);
            assert_eq!(layers(&st), [(4, 0), (3, 0)]);
            pd.flags[s.opened] = true;
            st.opened(&pd);
            for t in 0u32..349 {
                st.step(&mut pd, None, s.travel, true, 0);
                let expected = match t {
                    0..=182 => vec![(4, 0), (3, t.saturating_sub(39))],
                    183..=258 => vec![(4, t - 183)],
                    259..=320 => vec![],
                    _ => vec![(5, t - 321)],
                };
                assert_eq!(layers(&st), expected);
            }
            for t in 0u32..260 {
                st.step(&mut pd, (t == 0).then_some(s.bell), s.travel, true, 0);
                let bell = if t < 32 { (8, t) } else { (7, (t - 32) % 96) };
                let showing = layers(&st);
                if (60..228).contains(&(t + 1)) {
                    assert_eq!(showing, [(1, t - 59), (2, t - 59), (6, 0), bell]);
                } else {
                    assert_eq!(showing, [(6, 0), bell]);
                }
            }
        }
    }
    #[test]
    fn ringing_rearms_after_twenty_four_ticks_without_restarting_arrival() {
        let s = &STATIONS[0];
        let mut pd = fresh();
        pd.flags[s.opened] = true;
        let mut st = Stag::new();
        st.enter_scene(s.scene, &pd);
        for tick in 0..=48 {
            let e = st.step(&mut pd, Some(s.bell), s.travel, true, 0);
            assert_eq!(e.rang, tick % 24 == 0);
            assert_eq!(e.called, tick == 0);
        }
        assert_eq!(st.phase, Phase::Arriving(s.arrive_ticks - 49));
        st.enter_scene(s.scene, &pd);
        let e = st.step(&mut pd, Some(s.bell), s.travel, true, 0);
        assert!(e.rang && !e.called);
    }
    #[test]
    fn leaving_during_the_drop_keeps_the_purchase_but_skips_the_animation_on_return() {
        for s in STATIONS {
            let mut pd = fresh();
            let mut st = Stag::new();
            st.enter_scene(s.scene, &pd);
            pd.flags[s.opened] = true;
            st.opened(&pd);
            for _ in 0..40 {
                st.step(&mut pd, None, s.travel, true, 0);
            }
            st.enter_scene(s.scene, &pd);
            let e = st.step(&mut pd, Some(s.bell), s.travel, true, 0);
            assert!(e.rang && !e.box_drop && !e.bell_up);
        }
    }
    #[test]
    fn the_first_talk_meets_then_the_menu_and_the_station_he_is_at_cancels() {
        let s = &STATIONS[0];
        let mut pd = fresh();
        pd.flags[s.opened] = true;
        pd.position = s.position;
        let mut st = Stag::new();
        st.enter_scene(s.scene, &pd);
        assert!(st.present());
        press(&mut st, &mut pd, None, s.travel, DOWN);
        assert_eq!(st.panel, Some(Panel::Meet(0)));
        assert!(st.title());
        assert!(!st.listening());
        assert!(pd.met);
        for _ in MEET[0]..MEET[1] {
            press(&mut st, &mut pd, None, s.travel, CIRCLE);
        }
        assert_eq!(st.panel, Some(Panel::Menu(0)));
        assert!(!st.title());
        assert!(!st.listening());
        // Only rows whose gate is set: this station's own (listed by its opened field) and the ungated ones.
        let here = listed(&pd).position(|m| MENU[m as usize].station == 0);
        if let Some(row) = here {
            for _ in 0..row {
                press(&mut st, &mut pd, None, s.travel, DOWN);
            }
            let e = press(&mut st, &mut pd, None, s.travel, CROSS);
            assert_eq!(e.travel, None, "Current Location Check cancels");
            assert!(!st.open());
        }
    }
    #[test]
    fn listen_meets_then_says_the_station_line_once_then_exhausted() {
        let s = &STATIONS[0];
        let mut pd = fresh();
        pd.flags[s.opened] = true;
        pd.position = s.position;
        let mut st = Stag::new();
        st.enter_scene(s.scene, &pd);
        let mut lines = Vec::new();
        for _ in 0..3 {
            let e = press(&mut st, &mut pd, None, s.listen, UP);
            lines.push(e.line.expect("Listen opens a line"));
            assert!(st.listening());
            while st.open() {
                press(&mut st, &mut pd, None, s.listen, CROSS);
            }
            assert!(st.panel.is_none(), "Listen never opens the menu");
        }
        assert_eq!(lines, [Line::Meet, Line::Location, Line::End]);
        assert!(pd.met);
        // A new visit says the station's line again.
        st.enter_scene(s.scene, &pd);
        assert_eq!(press(&mut st, &mut pd, None, s.listen, UP).line, Some(Line::Location));
    }
    #[test]
    fn a_ride_sets_stag_position_to_the_destination() {
        if STATIONS.len() < 2 {
            return;
        }
        let (a, b) = (&STATIONS[0], &STATIONS[1]);
        let mut pd = fresh();
        pd.flags[a.opened] = true;
        pd.flags[b.opened] = true;
        pd.position = a.position;
        pd.met = true;
        let mut st = Stag::new();
        st.enter_scene(a.scene, &pd);
        press(&mut st, &mut pd, None, a.travel, UP);
        let row = listed(&pd).position(|m| MENU[m as usize].station == 1).expect("the other station is listed");
        for _ in 0..row {
            press(&mut st, &mut pd, None, a.travel, DOWN);
        }
        let e = press(&mut st, &mut pd, None, a.travel, CROSS);
        assert_eq!(e.travel, Some(1));
        assert_eq!(pd.position, b.position);
        // On arrival he is there.
        let mut there = Stag::new();
        there.enter_scene(b.scene, &pd);
        assert!(there.present());
    }
}
