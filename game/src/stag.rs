//! The stag stations (host/stag.py documents the FSMs this follows and asserts them against the install).
//!
//! A station's toll box is a toll machine (game/src/toll.rs pays it: `Yes` sets the station's opened field and
//! `stationsOpened`). Once the station is open, its `Bell` rings to a nail hit and sends STAG BELL RUNG; a Stag away
//! from this station (`stagPosition` is another's number) arrives, taking `stagPosition`, and stands there. UP in
//! his `Travel Range` runs `Meeting` (STAG_MEET, which sets `metStag`) the first time, then `Open map`: the stag
//! menu lists every station whose row `UI List Stag` shows. Choosing the station he is at cancels (`Current
//! Location Check`); choosing another sets `stagPosition` and rides there (`Fade`, `Go To Stag Cutscene`): the
//! Knight arrives at the destination's door_stagExit (`CinematicPlayer.FinishVideo`), where the Stag is already
//! present because `stagPosition` is that station's.
//!
//! The state machine is `Station`, run on the host in its tests; the guest half (`live`) is in the `toll` room
//! module, which every station room carries for its bell box (host/code_modules.py).
//!
//! Not reproduced: the box's disappearance, the grate and the bell's rise (art), the Stag's `Arrive` clip and dust
//! (he appears when it would end), Cinematic_Stag_travel (a fade), his own conversation (`Conversation Control`),
//! and Dirtmouth's station (host/stag.py `left_out`).
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../data/stag.rs"));

const UP: u16 = 0x10;
const DOWN: u16 = 0x40;
const CROSS: u16 = 0x4000;
const CIRCLE: u16 = 0x2000;
const SQUARE: u16 = 0x8000;
/// The buttons the panel owns while it is up.
const ACTIONS: u16 = UP | DOWN | CROSS | CIRCLE | SQUARE;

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
    /// Open, the Stag at another station: the bell calls him.
    Away,
    /// STAG BELL RUNG: `Arrive Pause` to `Activate 2`, this many ticks left.
    Arriving(u16),
    /// He stands here; `Travel Range` answers UP.
    Present,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Panel {
    /// `Meeting`: this page of STAG_MEET.
    Meet(u8),
    /// `Open map`: the menu, the cursor on this listed row.
    Menu(u8),
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Event {
    /// The bell rang.
    pub rang: bool,
    /// The ring called him: `Arrive Pause` (`stag_arrive`).
    pub called: bool,
    /// The Stag finished arriving.
    pub arrived: bool,
    pub opened: bool,
    /// `Fade`: ride to this `STATIONS` index.
    pub travel: Option<u8>,
}

pub struct Station {
    /// The `STATIONS` row of the loaded scene, if it has one.
    here: Option<u8>,
    pub phase: Phase,
    pub panel: Option<Panel>,
    pub prompt: bool,
    previous: u16,
    release: bool,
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

impl Station {
    pub const fn new() -> Self {
        Self { here: None, phase: Phase::Shut, panel: None, prompt: false, previous: 0, release: false }
    }
    /// `Stag Control`'s `Init` as the scene loads: `Check if Station Opened`, `Check Position`.
    pub fn enter_scene(&mut self, scene: usize, fields: &impl Fields) {
        self.here = station_of(scene);
        self.panel = None;
        self.prompt = false;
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
        self.open() || self.release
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
        self.prompt = false;
        self.release = self.previous & ACTIONS != 0;
    }
    /// The bell box was paid this tick (`Yes`): the station is open, and its bell can ring.
    pub fn opened(&mut self, fields: &impl Fields) {
        if let Some(s) = self.here.map(|i| &STATIONS[i as usize]) {
            if self.phase == Phase::Shut && fields.flag(s.opened) {
                self.phase = if fields.stag_position() == s.position { Phase::Present } else { Phase::Away };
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
        // `Bell Control`: active while the station is open; a hit rings it. Only `Set Can Talk` (the Stag away)
        // answers STAG BELL RUNG.
        if self.phase != Phase::Shut && slash.is_some_and(|b| overlaps(b, s.bell)) {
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
            event.arrived = self.phase == Phase::Present;
        }
        let Some(panel) = self.panel else {
            self.prompt = eligible && !self.release && self.present() && overlaps(body, s.travel);
            if self.prompt && pressed & UP != 0 {
                self.prompt = false;
                event.opened = true;
                self.panel = Some(if fields.met_stag() {
                    Panel::Menu(0)
                } else {
                    fields.set_met_stag();
                    Panel::Meet(0)
                });
            }
            return event;
        };
        match panel {
            Panel::Meet(page) => {
                if pressed & CIRCLE != 0 {
                    self.cancel();
                } else if pressed & CROSS != 0 {
                    // `Box Down` goes on to `Open map`.
                    self.panel = Some(if (page as usize) + 1 < MEET.len() {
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
    static mut STATION: Station = Station::new();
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
    /// The panel: 0 none, 1 STAG_MEET, 2 the menu.
    #[no_mangle]
    pub static mut HK_STAG_PANEL: u32 = 0;
    fn station() -> &'static mut Station {
        unsafe { &mut *(&raw mut STATION) }
    }
    pub fn enter_scene(scene: usize) {
        station().enter_scene(scene, &Store);
        publish();
    }
    pub fn open() -> bool {
        station().open()
    }
    pub fn prompting() -> bool {
        station().prompt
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
        STATIONS.iter().any(|s| s.scene == scene && s.source == source) && !station().present()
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
    pub fn take_travel() -> Option<&'static super::Station> {
        unsafe { (*(&raw mut TRAVEL)).take() }.map(|i| &STATIONS[i as usize])
    }
    fn publish() {
        unsafe {
            HK_STAG_PHASE = match station().phase {
                Phase::Shut => 0,
                Phase::Away => 1,
                Phase::Arriving(_) => 2,
                Phase::Present => 3,
            };
            HK_STAG_PANEL = match station().panel {
                None => 0,
                Some(Panel::Meet(_)) => 1,
                Some(Panel::Menu(_)) => 2,
            };
        }
    }
    /// One tick.
    #[inline(never)]
    pub fn tick(slash: Option<[i32; 4]>, body: [i32; 4], eligible: bool, bits: u16) {
        let event = station().step(&mut Store, slash, body, eligible, bits);
        unsafe {
            HK_STAG_RINGS += u32::from(event.rang);
            HK_STAG_ARRIVALS += u32::from(event.arrived);
            if let Some(to) = event.travel {
                HK_STAG_RIDES += 1;
                TRAVEL = Some(to);
            }
        }
        use crate::scene_sfx::{voice, BELL_HIT, STAG_01, STAG_02, STAG_03, STAG_04, STAG_05, STAG_ARRIVE};
        if event.rang {
            voice(&[BELL_HIT]);
        }
        if event.called {
            voice(&[STAG_ARRIVE]);
        }
        if event.opened {
            crate::audio::ui_confirm();
            // `Meeting` and `Open map` each play one of his five.
            voice(&[STAG_01, STAG_02, STAG_03, STAG_04, STAG_05]);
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
                panel_lines(MEET[page as usize], true);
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
            None if s.prompt => {
                let here = s.here.map(|i| &STATIONS[i as usize]);
                // `Met Before?` relabels the prompt `Listen` until he is met; then `Travel`.
                let label = if Store.met_stag() { "Travel" } else { "Listen" };
                if let Some(here) = here {
                    panel_prompt(camera, here.marker, label);
                }
                true
            }
            None => false,
        }
    }
}
#[cfg(not(test))]
pub use live::*;

#[cfg(test)]
mod tests {
    use super::*;
    #[derive(Default)]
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
        Pd { position: -1, ..Default::default() }
    }
    fn press(st: &mut Station, pd: &mut Pd, slash: Option<[i32; 4]>, body: [i32; 4], bits: u16) -> Event {
        let e = st.step(pd, slash, body, true, bits);
        let r = st.step(pd, None, body, true, 0);
        Event { arrived: e.arrived || r.arrived, ..e }
    }
    #[test]
    fn a_shut_station_ignores_the_bell_and_an_open_one_calls_the_stag() {
        let s = &STATIONS[0];
        let mut pd = fresh();
        let mut st = Station::new();
        st.enter_scene(s.scene, &pd);
        assert_eq!(st.phase, Phase::Shut);
        assert!(!st.step(&mut pd, Some(s.bell), s.travel, true, 0).rang);
        pd.flags[s.opened] = true;
        st.opened(&pd);
        assert_eq!(st.phase, Phase::Away);
        let e = st.step(&mut pd, Some(s.bell), s.travel, true, 0);
        assert!(e.rang);
        assert_eq!(pd.position, s.position, "Opened? takes stagPosition as he is called");
        for _ in 0..s.arrive_ticks {
            st.step(&mut pd, None, s.travel, true, 0);
        }
        assert!(st.present());
    }
    #[test]
    fn the_first_talk_meets_then_the_menu_and_the_station_he_is_at_cancels() {
        let s = &STATIONS[0];
        let mut pd = fresh();
        pd.flags[s.opened] = true;
        pd.position = s.position;
        let mut st = Station::new();
        st.enter_scene(s.scene, &pd);
        assert!(st.present());
        press(&mut st, &mut pd, None, s.travel, UP);
        assert_eq!(st.panel, Some(Panel::Meet(0)));
        assert!(pd.met);
        for _ in 0..MEET.len() {
            press(&mut st, &mut pd, None, s.travel, CROSS);
        }
        assert_eq!(st.panel, Some(Panel::Menu(0)));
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
        let mut st = Station::new();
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
        let mut there = Station::new();
        there.enter_scene(b.scene, &pd);
        assert!(there.present());
    }
}
