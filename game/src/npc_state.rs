//! Bounded NPC conversation state: which conversation each NPC is up to, and
//! the panel that runs the chosen one. Independent of texture residency and of
//! the panel's own drawing, the way read_state.rs is for the tablets.
/// One conversation of an NPC's cooked chain: the entries its `Conversation
/// Control` reaches, flattened into panel pages in the order its states run
/// them, and the page whose own state writes the PlayerData that moves the
/// source on to the next conversation. `advance_page` equal to the page count
/// marks the conversation the source repeats for the rest of the game.
pub struct NpcConversation {
    pub pages: &'static [&'static [&'static str]],
    pub advance_page: usize,
    /// The first page of each voiced state and its scene_sfx alternatives.
    pub voices: &'static [(u8, &'static [crate::scene_sfx::Sfx])],
    /// Pages that play the speaker's talk clip. Myla mines while singing.
    pub talk_pages: u8,
    /// It ends at the counter's shelf: one of its states sends `DO SHOP OPEN` (Iselda's `To Shop`).
    pub shop: bool,
}
/// One talkable NPC: where its prompt sits, and every conversation the cook
/// could decide, in the order a player hears them.
pub struct NpcLines {
    pub scene: usize,
    pub source_id: u32,
    pub label: &'static str,
    pub marker: [i32; 2],
    /// This NPC's own cursor inside `Cursors`.
    pub slot: u8,
    /// Its Conversation Control's `Hero Look` plays the hero's LookUp (1) or LookDown (-1) while a box is up; 0 none.
    pub look: i8,
    /// Where the Knight stands to talk (`Approach::start`): the FSM owner's x and `Move To Offset` (Q16), and the side
    /// he must stand on (-1 left, 1 right, 0 either).
    pub approach: (i32, i32, i8),
    pub conversations: &'static [NpcConversation],
    /// `Conversation Control`'s choice as the cook resolved it, in priority
    /// order: the first row whose tests hold is the conversation CONVO START
    /// plays. Empty: the conversation is the cursor's, as before the rows.
    pub choices: &'static [NpcChoice],
}
/// Something a choice reads that the port can answer at run time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pred {
    /// This NPC's cursor has reached at least this conversation of its chain:
    /// the flag the chain's earlier conversation writes (metElderbug is 1).
    Cursor(u8),
    /// A bool FSM variable a choice sets and tests while the scene lasts
    /// (Elderbug's `Given Hint`), as a bit of `Convo`'s latch word.
    Latch(u8),
    /// A `player_data` field, true when not zero.
    Field(u16),
    /// A `player_data` int field holding exactly this value (an `IntSwitch` case).
    FieldIs(u16, i32),
    /// PlayerData `hasSpell`: any spell level above zero.
    Spell,
    /// An area's visited bool, as the title cards keep it (`title_card` index).
    Visited(u8),
}
/// All of `tests` hold (each against its `expect`).
#[derive(Clone, Copy, Debug)]
pub struct Test {
    pub pred: Pred,
    pub expect: bool,
}
/// What a chosen conversation changes, on its `advance_page`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    /// Move the cursor to at least this conversation of the chain.
    Cursor(u8),
    Latch(u8),
    Unlatch(u8),
    /// `SetPlayerDataBool`/`Int`: a `player_data` field and its value.
    Field(u16, i32),
    /// `IncrementPlayerDataInt`/`PlayerDataIntAdd`: added once, on the page it is due.
    Add(u16, i32),
}
/// One row of a resolved `Convo Choice`: when its tests hold (and no earlier
/// row's did), CONVO START plays `conversation` and makes `effects` on the
/// page `advance_page` (the page whose state writes them; PlayMaker writes as
/// it enters a state, before its DialogueBox call speaks).
pub struct NpcChoice {
    pub tests: &'static [Test],
    pub conversation: u8,
    pub advance_page: u8,
    pub effects: &'static [Effect],
}
/// The run-time state a choice reads and writes beyond the cursor and the
/// latches: PlayerData, the spells, the visited areas.
pub trait Progress {
    fn holds(&self, pred: Pred) -> bool;
    fn read(&self, field: u16) -> i32;
    fn write(&mut self, field: u16, value: i32);
}
/// The same pad bits read_state.rs names; dialogue.rs asserts they agree.
pub const UP: u16 = 0x10;
pub const DOWN: u16 = 0x40;
pub const CROSS: u16 = 0x4000;
pub const CIRCLE: u16 = 0x2000;
#[path = "page_buttons.rs"]
mod page_buttons;
pub use page_buttons::CONTINUE;
pub const ACTIONS: u16 = UP | DOWN | CONTINUE;
/// Bits per NPC in the persistent word. host/npc_dialogue.py refuses a chain
/// longer than this can count, so a cursor always names a real conversation.
pub const CURSOR_BITS: u32 = 2;
pub const MAX_CONVERSATIONS: usize = 1 << CURSOR_BITS;
pub const MAX_SLOTS: usize = 32 / CURSOR_BITS as usize;
const CURSOR_MASK: u32 = (1 << CURSOR_BITS) - 1;

/// How far along its cooked chain each NPC has got. This is the port's stand-in
/// for the per-NPC PlayerData bools the source's own conversations write
/// (metElderbug, elderbugHistory1, metMiner); nothing else in the port reads
/// those fields, and this word rides in the bench save record, so a cursor
/// survives a quit exactly as the source's flags survive a save.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Cursors(u32);
impl Cursors {
    pub const fn new() -> Self {
        Self(0)
    }
    pub const fn from_bits(bits: u32) -> Self {
        Self(bits)
    }
    pub const fn bits(self) -> u32 {
        self.0
    }
    pub fn get(self, slot: u8) -> usize {
        ((self.0 >> (slot as u32 * CURSOR_BITS)) & CURSOR_MASK) as usize
    }
    pub fn set(&mut self, slot: u8, value: usize) {
        let shift = slot as u32 * CURSOR_BITS;
        self.0 = (self.0 & !(CURSOR_MASK << shift)) | ((value as u32 & CURSOR_MASK) << shift);
    }
}

#[derive(Default, Debug, PartialEq, Eq)]
pub struct Event {
    pub voice: &'static [crate::scene_sfx::Sfx],
    pub opened: bool,
    pub advanced: bool,
    pub closed: bool,
    /// The box closed on a conversation that ends at the shelf (`NpcConversation::shop`), however it was closed: the
    /// source runs `To Shop` once the last line is through, and the port's O closes early.
    pub shop: bool,
}

// npc_control, sharedassets6.assets:1071. Position and speed are Q16.
pub const WALK_SPEED: i32 = 6 << 16;
const MOVE_TIMEOUT: u8 = 3 * 60;
const SHOP_TOLERANCE: i32 = 1 << 15;
const TURN_TICKS: u8 = 6; // Knight Turn, two frames at 20 Hz.

#[derive(Clone, Copy)]
pub struct Approach {
    id: usize,
    target: i32,
    /// The way he walks, and the way he faces once there.
    side: i8,
    face: i8,
    remaining: u8,
    turn: u8,
}

impl Approach {
    pub fn start(id: usize, x: i32, facing: i32, origin: i32, offset: i32, forced: i8) -> Option<Self> {
        // Check Proximity tests wrong-side overrides first, then the right interval before the left.
        let side = if forced != 0 && x != origin { forced } else if x < origin { -1 } else { 1 };
        let target = origin + i32::from(side) * offset;
        Self { id, target, side, face: -side, remaining: MOVE_TIMEOUT, turn: TURN_TICKS }.begin(x, facing)
    }

    /// `Shop Region`'s `Check Proximity`: to `target` from either side, unless he is within `SHOP_TOLERANCE` of it.
    pub fn to_counter(x: i32, facing: i32, target: i32, face: i8) -> Option<Self> {
        let near = (x - target).abs() <= SHOP_TOLERANCE;
        let side = if x > target { -1 } else { 1 };
        let target = if near { x } else { target };
        Self { id: 0, target, side, face, remaining: MOVE_TIMEOUT, turn: TURN_TICKS }.begin(x, facing)
    }

    fn begin(mut self, x: i32, facing: i32) -> Option<Self> {
        if self.arrived(x) {
            if facing == i32::from(self.face) {
                return None;
            }
            self.remaining = 0;
        }
        Some(self)
    }

    fn arrived(&self, x: i32) -> bool {
        if self.side > 0 { x >= self.target } else { x <= self.target }
    }

    pub fn finished(&mut self, x: i32) -> bool {
        self.finished_after(x, MOVE_TIMEOUT)
    }

    /// Use the caller's Move Hero timeout without changing the walk animation clock.
    pub fn finished_after(&mut self, x: i32, move_ticks: u8) -> bool {
        if self.remaining != 0 {
            self.remaining -= 1;
            if self.arrived(x) || MOVE_TIMEOUT - self.remaining >= move_ticks {
                self.remaining = 0;
            }
            // Already facing the counter: nothing to turn.
            if self.remaining == 0 && self.face == self.side {
                self.turn = 0;
            }
        } else {
            self.turn -= 1;
        }
        self.turn == 0
    }

    pub fn direction(self) -> i32 {
        if self.remaining == 0 { 0 } else { i32::from(self.side) }
    }

    pub fn pose(self) -> (bool, u32) {
        if self.remaining == 0 {
            (true, u32::from(TURN_TICKS - self.turn))
        } else {
            (false, u32::from(MOVE_TIMEOUT - self.remaining))
        }
    }

    pub fn facing(self) -> i32 {
        i32::from(if self.remaining == 0 { self.face } else { self.side })
    }
}

/// An open NPC conversation. The tablet's `State` owns a list of world
/// triggers; an NPC's trigger is a resident world-bank record instead, so the
/// caller passes the NPC already in range and this keeps only the panel.
pub struct Convo {
    pub approach: Option<Approach>,
    pub active: Option<usize>,
    /// The choice row that picked `entry`, when the NPC has rows.
    pub row: Option<usize>,
    /// The row's effects are made (an `Add` is not idempotent).
    effected: bool,
    /// `Pred::Latch` bits. FSM variables live as long as the scene, so a
    /// scene change clears them.
    latches: u32,
    /// Each speaker owns a separate Conversation Control FSM.
    listen_pause: [u8; MAX_SLOTS],
    cast_pause: u8,
    scene: usize,
    /// The conversation chosen when the panel opened. The source runs
    /// `Convo Choice` once, on CONVO START, and not again while the box is up,
    /// so a cursor the conversation itself advances cannot switch the pages
    /// out from under the player.
    pub entry: usize,
    pub prompt: Option<usize>,
    pub page: usize,
    /// Ticks in the current talk animation, one-based so zero means idle.
    talk_ticks: u32,
    previous: u16,
    release: bool,
}
impl Convo {
    pub const fn new() -> Self {
        Self {
            approach: None,
            active: None,
            row: None,
            effected: false,
            latches: 0,
            scene: usize::MAX,
            listen_pause: [0; MAX_SLOTS],
            cast_pause: 0,
            entry: 0,
            prompt: None,
            page: 0,
            talk_ticks: 0,
            previous: 0,
            release: false,
        }
    }
    pub fn open(&self) -> bool {
        self.active.is_some() || self.approach.is_some()
    }
    pub fn consumes_actions(&self) -> bool {
        self.open() || self.release
    }
    pub fn prevents_cast(&self) -> bool {
        self.cast_pause != 0
    }
    /// Pause uses scaled time. Sample menu input so a direction held
    /// through resume cannot become a fresh Listen press.
    pub fn paused_input(&mut self, bits: u16) {
        self.previous = bits;
        self.prompt = None;
        if bits & ACTIONS == 0 {
            self.release = false;
        }
    }
    pub fn talk_age(&self) -> Option<u32> {
        self.talk_ticks.checked_sub(1)
    }
    /// Convo End and HERO DAMAGED both pass through Regain Control.
    /// Only a speaker already in Convo Start handles the damage event.
    pub fn regain_control(&mut self, lines: &[NpcLines]) {
        if let Some(id) = self.active {
            // Pause (0.5 s). Count before input, blocking the next 30 updates.
            self.listen_pause[lines[id].slot as usize] = 31;
            // HeroController.PreventCastByDialogueEnd starts a separate
            // 0.3 second CanCast lock on Regain Control, including now.
            self.cast_pause = 18;
        }
    }
    pub fn cancel(&mut self) {
        self.talk_ticks = 0;
        self.approach = None;
        self.active = None;
        self.row = None;
        self.entry = 0;
        self.prompt = None;
        self.page = 0;
        self.release = self.previous & ACTIONS != 0;
    }
    /// Whether one test holds now.
    fn holds(&self, npc: &NpcLines, cursors: &Cursors, progress: &impl Progress, test: Test) -> bool {
        let value = match test.pred {
            Pred::Cursor(at) => cursors.get(npc.slot) >= at as usize,
            Pred::Latch(bit) => self.latches & (1 << bit) != 0,
            pred => progress.holds(pred),
        };
        value == test.expect
    }
    /// `Convo Choice`: the first row whose tests all hold.
    fn choose(&self, npc: &NpcLines, cursors: &Cursors, progress: &impl Progress) -> Option<usize> {
        npc.choices.iter().position(|row| {
            row.tests
                .iter()
                .all(|&test| self.holds(npc, cursors, progress, test))
        })
    }
    #[cfg(test)]
    fn step(
        &mut self, lines: &[NpcLines], cursors: &mut Cursors, progress: &mut impl Progress,
        scene: usize, in_range: Option<u32>, eligible: bool, bits: u16,
    ) -> Event {
        self.step_at(lines, cursors, progress, scene, in_range, eligible, bits, 0, -1, |_| (0, 0, 0), |_| true)
    }

    /// The scene loads again (a death respawn into the room it was lost in): FSM-local state such as Elderbug's
    /// `Given Hint` starts over, as it does on any load in the source.
    pub fn reload_scene(&mut self) {
        self.scene = usize::MAX;
    }
    pub fn step_at(
        &mut self,
        lines: &[NpcLines],
        cursors: &mut Cursors,
        progress: &mut impl Progress,
        scene: usize,
        in_range: Option<u32>,
        eligible: bool,
        bits: u16,
        x: i32,
        facing: i32,
        position: impl FnOnce(usize) -> (i32, i32, i8),
        continue_page: impl FnOnce(&[&str]) -> bool,
    ) -> Event {
        let mut event = Event::default();
        self.cast_pause = self.cast_pause.saturating_sub(1);
        if scene != self.scene {
            self.scene = scene;
            self.latches = 0;
            self.listen_pause = [0; MAX_SLOTS];
            // Another room's table (its room module's) has other ids: what was open or walking there ends here.
            if self.open() {
                event.closed = self.active.is_some();
                self.cancel();
                return event;
            }
        }
        for pause in &mut self.listen_pause {
            *pause = pause.saturating_sub(1);
        }
        let pressed = bits & !self.previous;
        self.previous = bits;
        if bits & ACTIONS == 0 {
            self.release = false;
        }
        if let Some(id) = self.active {
            let conversation = &lines[id].conversations[self.entry];
            let pages = conversation.pages.len();
            if lines[id].scene != scene {
                self.cancel();
                event.closed = true;
            } else if pressed & CONTINUE != 0 && continue_page(conversation.pages[self.page]) {
                if self.page + 1 >= pages {
                    self.regain_control(lines);
                    self.cancel();
                    event.closed = true;
                    event.shop = conversation.shop;
                } else {
                    self.page += 1;
                    event.advanced = true;
                }
            }
        } else {
            // After Take Control the original trigger may be behind the Knight.
            // Keep the chosen speaker until Convo Start, even after release.
            let ready = if let Some(walk) = &mut self.approach {
                if !eligible || lines[walk.id].scene != scene {
                    self.cancel();
                    return event;
                }
                if !walk.finished(x) {
                    return event;
                }
                let id = walk.id;
                self.approach = None;
                Some(id)
            } else {
                None
            };
            self.prompt = if ready.is_some() {
                ready
            } else if eligible && !self.release {
                in_range.and_then(|source| {
                    lines
                        .iter()
                        .position(|n| n.scene == scene && n.source_id == source
                            && self.listen_pause[n.slot as usize] == 0)
                })
            } else {
                None
            };
            // sharedassets6:1071 sends UP PRESSED from both direction listeners.
            if ready.is_some() || pressed & (UP | DOWN) != 0 {
                if let Some(id) = self.prompt {
                    if ready.is_none() {
                        let (origin, offset, forced) = position(id);
                        self.approach = Approach::start(id, x, facing, origin, offset, forced);
                        if self.approach.is_some() {
                            self.prompt = None;
                            return event;
                        }
                    }
                    let npc = &lines[id];
                    self.row = self.choose(npc, cursors, progress);
                    self.effected = false;
                    // A cursor past the end of a shorter chain, from a record an
                    // older build wrote, reads as the repeating conversation.
                    self.entry = match self.row {
                        Some(row) => npc.choices[row].conversation as usize,
                        None => cursors.get(npc.slot).min(npc.conversations.len() - 1),
                    };
                    // Rows that cover every case always choose; a table whose
                    // rows choose nothing here opens nothing rather than guess.
                    if self.row.is_some() || npc.choices.is_empty() {
                        self.active = Some(id);
                        self.page = 0;
                        event.opened = true;
                    }
                }
            }
        }
        if let Some(id) = self.active {
            let npc = &lines[id];
            let conversation = &npc.conversations[self.entry];
            if event.opened || event.advanced {
                for &(page, voices) in conversation.voices {
                    if page as usize == self.page {
                        event.voice = voices;
                        break;
                    }
                }
            }
            if conversation.talk_pages & (1 << self.page) != 0 {
                self.talk_ticks = self.talk_ticks.saturating_add(1);
            } else {
                self.talk_ticks = 0;
            }
            // Source `Intro Main` writes metElderbug as PlayMaker enters it,
            // which is before the DialogueBox call beside the write has spoken,
            // so the cursor moves on the page that carries the write and not
            // when the panel closes. They are made once, on that page.
            if let Some(row) = self.row {
                let row = &npc.choices[row];
                if self.page >= row.advance_page as usize && !self.effected {
                    self.effected = true;
                    for &effect in row.effects {
                        match effect {
                            Effect::Cursor(at) => {
                                if cursors.get(npc.slot) < at as usize {
                                    cursors.set(npc.slot, at as usize);
                                }
                            }
                            Effect::Latch(bit) => self.latches |= 1 << bit,
                            Effect::Unlatch(bit) => self.latches &= !(1 << bit),
                            Effect::Field(field, value) => progress.write(field, value),
                            Effect::Add(field, amount) => {
                                progress.write(field, progress.read(field) + amount)
                            }
                        }
                    }
                }
            } else if self.page >= npc.conversations[self.entry].advance_page
                && self.entry + 1 < npc.conversations.len()
            {
                cursors.set(npc.slot, self.entry + 1);
            }
        }
        event
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // Elderbug's cooked shape: an intro whose second page carries the write, a
    // second conversation that writes on its first page, and a terminal one.
    static LINES: [NpcLines; 2] = [
        NpcLines {
            scene: 1,
            source_id: 1001,
            label: "Listen",
            marker: [0, 0],
            slot: 0,
            look: 0,
            approach: (0, 0, 0),
            conversations: &[
                NpcConversation {
                    pages: &[&["intro a"], &["intro b"]],
                    advance_page: 1, voices: &[], talk_pages: 255, shop: false,
                },
                NpcConversation {
                    pages: &[&["history"]],
                    advance_page: 0, voices: &[], talk_pages: 255, shop: false,
                },
                NpcConversation {
                    pages: &[&["generic"]],
                    advance_page: 1, voices: &[], talk_pages: 255, shop: false,
                },
            ],
            choices: &[],
        },
        NpcLines {
            scene: 35,
            source_id: 177,
            label: "Listen",
            marker: [0, 0],
            slot: 1,
            look: 0,
            approach: (0, 0, 0),
            conversations: &[
                NpcConversation {
                    pages: &[&["sing"], &["meet a"], &["meet b"]],
                    advance_page: 0, voices: &[(0, &[10]), (1, &[20])], talk_pages: 0b110, shop: false,
                },
                NpcConversation {
                    pages: &[&["repeat"]],
                    advance_page: 1, voices: &[(0, &[10])], talk_pages: 0, shop: false,
                },
            ],
            choices: &[],
        },
    ];
    /// PlayerData for the tests: four fields, the spells and one visited area.
    #[derive(Default)]
    struct Plain {
        fields: [i32; 4],
        spell: bool,
        visited: bool,
    }
    impl Progress for Plain {
        fn holds(&self, pred: Pred) -> bool {
            match pred {
                Pred::Field(field) => self.fields[field as usize] != 0,
                Pred::FieldIs(field, value) => self.fields[field as usize] == value,
                Pred::Spell => self.spell,
                Pred::Visited(_) => self.visited,
                _ => unreachable!("the cursor and latches are Convo's"),
            }
        }
        fn read(&self, field: u16) -> i32 {
            self.fields[field as usize]
        }
        fn write(&mut self, field: u16, value: i32) {
            self.fields[field as usize] = value;
        }
    }

    fn open(convo: &mut Convo, cursors: &mut Cursors, scene: usize, source: u32) -> Event {
        for _ in 0..30 {
            convo.step(&LINES, cursors, &mut Plain::default(), scene, Some(source), true, 0);
        }
        convo.step(&LINES, cursors, &mut Plain::default(), scene, Some(source), true, UP)
    }

    #[test]
    fn a_speedup_edge_cannot_turn_the_page_or_dismiss_the_last_line() {
        let (mut convo, mut cursors, mut pd) = (Convo::new(), Cursors::new(), Plain::default());
        assert!(open(&mut convo, &mut cursors, 1, 1001).opened);
        for page in 0..2 {
            let mut step = |bits, ready| convo.step_at(
                &LINES, &mut cursors, &mut pd, 1, Some(1001), true, bits, 0, -1, |_| (0, 0, 0),
                |lines| {
                    assert_eq!(lines, LINES[0].conversations[0].pages[page]);
                    ready
                },
            );
            for (bits, ready) in [(CROSS, false), (CROSS, true), (0, true)] {
                let event = step(bits, ready);
                assert!(!event.advanced && !event.closed && event.voice.is_empty());
            }
            let event = step(CIRCLE, true);
            assert_eq!(event.advanced, page == 0);
            assert_eq!(event.closed, page == 1);
        }
    }

    #[test]
    fn regain_control_pauses_the_speaker_and_does_not_queue_an_early_press() {
        for button in [UP, DOWN] {
            for at in [24, 27, 30, 31] {
                let (mut convo, mut cursors, mut pd) = (Convo::new(), Cursors::new(), Plain::default());
                let mut step = |c: &mut Convo, bits| c.step(&LINES, &mut cursors, &mut pd, 1, Some(1001), true, bits);
                assert!(step(&mut convo, UP).opened);
                assert!(step(&mut convo, CROSS).advanced);
                step(&mut convo, 0);
                assert!(step(&mut convo, CROSS).closed);
                for _ in 1..at {
                    step(&mut convo, 0);
                    assert!(convo.prompt.is_none());
                }
                assert_eq!(step(&mut convo, button).opened, at > 30, "press on tick {at}");
                if at <= 30 {
                    for _ in at..34 {
                        assert!(!step(&mut convo, button).opened);
                    }
                    step(&mut convo, 0);
                    assert!(step(&mut convo, button).opened);
                }
                assert_eq!(convo.entry, 1);
            }
        }
    }

    #[test]
    fn paused_input_is_sampled_without_spending_the_recovery_timers() {
        let (mut convo, mut cursors, mut pd) = (Convo::new(), Cursors::new(), Plain::default());
        assert!(open(&mut convo, &mut cursors, 1, 1001).opened);
        assert!(convo.step(&LINES, &mut cursors, &mut pd, 1, None, true, CROSS).advanced);
        assert!(convo.step(&LINES, &mut cursors, &mut pd, 1, None, true, CIRCLE).closed);
        for _ in 0..90 {
            convo.paused_input(0);
        }
        assert!(convo.prevents_cast());
        for tick in 1..=30 {
            convo.step(&LINES, &mut cursors, &mut pd, 1, Some(1001), true, 0);
            assert_eq!(convo.prevents_cast(), tick < 18);
            assert!(convo.prompt.is_none());
        }
        convo.paused_input(DOWN);
        assert!(!convo.step(&LINES, &mut cursors, &mut pd, 1, Some(1001), true, DOWN).opened);
        convo.step(&LINES, &mut cursors, &mut pd, 1, Some(1001), true, 0);
        assert!(convo.step(&LINES, &mut cursors, &mut pd, 1, Some(1001), true, DOWN).opened);
    }

    #[test]
    fn damage_during_a_page_regains_control_without_advancing_the_story() {
        let (mut convo, mut cursors, mut pd) = (Convo::new(), Cursors::new(), Plain::default());
        convo.regain_control(&LINES);
        assert!(!convo.prevents_cast());
        assert!(open(&mut convo, &mut cursors, 1, 1001).opened);
        convo.regain_control(&LINES);
        convo.cancel();
        assert!(!convo.open());
        assert!(convo.prevents_cast());
        assert_eq!(cursors.bits(), 0);
        for _ in 0..30 {
            convo.step(&LINES, &mut cursors, &mut pd, 1, Some(1001), true, 0);
            assert!(convo.prompt.is_none());
        }
        assert!(convo.step(&LINES, &mut cursors, &mut pd, 1, Some(1001), true, UP).opened);
        assert_eq!((convo.entry, convo.page), (0, 0));
    }

    #[test]
    fn prompt_continue_advances_once_per_edge_and_cannot_skip_a_story_write() {
        // Select, Start, triggers, bumpers, Triangle, Circle, Cross and Square.
        for key in [1, 8, 0x100, 0x200, 0x400, 0x800, 0x1000, CIRCLE, CROSS, 0x8000] {
            let (mut c, mut cursors, mut pd) = (Convo::new(), Cursors::new(), Plain::default());
            assert!(open(&mut c, &mut cursors, 1, 1001).opened);
            for direction in [UP, DOWN, 0x20, 0x80] {
                c.step(&LINES, &mut cursors, &mut pd, 1, None, true, direction);
                assert!(c.open() && c.page == 0);
            }
            let next = c.step(&LINES, &mut cursors, &mut pd, 1, None, true, key);
            assert!(next.advanced && !next.closed && !next.shop, "button {key:#x}");
            assert_eq!(cursors.get(0), 1);
            assert!(!c.step(&LINES, &mut cursors, &mut pd, 1, None, true, key).closed);
            c.step(&LINES, &mut cursors, &mut pd, 1, None, true, 0);
            assert!(c.step(&LINES, &mut cursors, &mut pd, 1, None, true, key).closed);
            assert!(c.consumes_actions());
        }
    }

    #[test]
    fn dialogue_end_only_locks_casting_until_three_tenths() {
        for button in [CIRCLE, CROSS] {
            let (mut convo, mut cursors, mut pd) = (Convo::new(), Cursors::new(), Plain::default());
            let mut step = |c: &mut Convo, bits| c.step(&LINES, &mut cursors, &mut pd, 1, Some(1001), true, bits);
            assert!(step(&mut convo, UP).opened);
            assert!(step(&mut convo, CROSS).advanced);
            assert!(!convo.prevents_cast());
            step(&mut convo, 0);
            assert!(step(&mut convo, button).closed);
            assert!(convo.prevents_cast());
            for tick in 1..=18 {
                step(&mut convo, 0);
                assert!(!convo.consumes_actions());
                assert_eq!(convo.prevents_cast(), tick < 18);
                assert!(convo.prompt.is_none());
            }
        }
    }

    #[test]
    fn pause_belongs_to_one_speaker_for_this_scene_load() {
        static TWO: [NpcLines; 2] = [
            NpcLines { ..LINES[0] },
            NpcLines { scene: 1, ..LINES[1] },
        ];
        let (mut convo, mut cursors, mut pd) = (Convo::new(), Cursors::new(), Plain::default());
        let mut poll = |c: &mut Convo, id, bits| c.step(&TWO, &mut cursors, &mut pd, 1, Some(id), true, bits);
        assert!(poll(&mut convo, 1001, UP).opened);
        assert!(poll(&mut convo, 1001, CROSS).advanced);
        assert!(poll(&mut convo, 1001, CIRCLE).closed);
        poll(&mut convo, 1001, 0);
        assert!(convo.prompt.is_none());
        assert!(poll(&mut convo, 177, DOWN).opened);
        assert!(poll(&mut convo, 177, CROSS).advanced);
        assert!(poll(&mut convo, 177, 0x8000).advanced);
        assert!(poll(&mut convo, 177, CIRCLE).closed);
        poll(&mut convo, 1001, 0);
        assert!(!poll(&mut convo, 1001, UP).opened);
        convo.reload_scene();
        poll(&mut convo, 1001, 0);
        assert!(poll(&mut convo, 1001, UP).opened);
    }

    #[test]
    fn either_direction_can_start_a_conversation_but_a_held_one_cannot() {
        for button in [DOWN, UP] {
            let mut convo = Convo::new();
            let mut cursors = Cursors::new();
            let mut pd = Plain::default();
            let mut poll = |eligible, bits| {
                convo.step(&LINES, &mut cursors, &mut pd, 1, Some(1001), eligible, bits)
            };
            assert!(!poll(false, button).opened);
            assert!(!poll(true, button).opened);
            poll(true, 0);
            assert!(poll(true, button).opened, "fresh press {button:#x}");
            assert!(poll(true, button | CROSS).advanced);
            assert!(poll(true, button | CIRCLE).closed);
            for _ in 0..32 {
                assert!(!poll(true, button).opened);
            }
            poll(true, 0);
            assert!(poll(true, button).opened);
        }
    }

    #[test]
    fn voice_and_talk_restart_on_the_source_state_not_each_wrapped_page() {
        let mut convo = Convo::new();
        let mut cursors = Cursors::new();
        let mut pd = Plain::default();
        let mut step = |convo: &mut Convo, bits| {
            convo.step(&LINES, &mut cursors, &mut pd, 35, Some(177), true, bits)
        };
        assert_eq!(step(&mut convo, UP).voice, &[10]);
        assert_eq!(convo.talk_age(), None);
        assert_eq!(step(&mut convo, CROSS).voice, &[20]);
        assert_eq!(convo.talk_age(), Some(0));
        assert!(step(&mut convo, CROSS).voice.is_empty());
        assert!(step(&mut convo, 0).voice.is_empty());
        let next = step(&mut convo, CROSS);
        assert!(next.advanced && next.voice.is_empty());
        assert_eq!(convo.talk_age(), Some(3));
        assert!(step(&mut convo, CIRCLE).closed);
        assert_eq!(convo.talk_age(), None);
        for _ in 0..30 {
            step(&mut convo, 0);
        }
        assert_eq!(step(&mut convo, UP).voice, &[10]);
        assert_eq!((convo.entry, convo.talk_age()), (1, None));
    }

    #[test]
    fn approach_uses_the_actual_position_and_turns_before_opening() {
        let mut convo = Convo::new();
        let mut cursors = Cursors::new();
        let mut pd = Plain::default();
        let unit = 1 << 16;
        // Start on the wrong side of a left-only speaker. Lose the trigger and
        // hold CROSS while walking. The cursor must not change until Convo Start.
        let mut x = 11 * unit;
        let mut ticks = 0;
        loop {
            let start = ticks == 0;
            let event = convo.step_at(&LINES, &mut cursors, &mut pd, 35, start.then_some(177),
                true, if start { UP } else { CROSS }, x, -1, |_| (10 * unit, 2 * unit, -1), |_| true);
            if event.opened {
                break;
            }
            assert!(convo.open() && convo.consumes_actions());
            assert!(convo.active.is_none() && convo.prompt.is_none());
            assert_eq!(cursors.bits(), 0);
            let walk = convo.approach.unwrap();
            if x > 8 * unit {
                assert_eq!((walk.direction(), walk.facing()), (-1, -1));
                assert_eq!(walk.pose(), (false, ticks));
            } else {
                assert_eq!((walk.direction(), walk.facing()), (0, 1));
                assert_eq!(walk.pose(), (true, ticks - 31));
            }
            x += walk.direction() * WALK_SPEED / 60;
            ticks += 1;
            assert!(ticks <= 37);
        }
        // Q16 division rounds down, so three world units take 31 ticks.
        assert_eq!(ticks, 31 + 6);
        assert_eq!(cursors.get(1), 1);
        assert!(!convo.step(&LINES, &mut cursors, &mut pd, 35, None, true, CROSS).closed);
    }

    #[test]
    fn approach_timeout_stops_and_turns_without_moving_through_a_wall() {
        let mut walk = Approach::start(0, 0, 1, 0, 2 << 16, 0).unwrap();
        for _ in 0..180 {
            assert_eq!(walk.direction(), 1);
            assert!(!walk.finished(0));
        }
        for tick in 1..=6 {
            assert_eq!((walk.direction(), walk.facing()), (0, -1));
            assert_eq!(walk.finished(0), tick == 6);
        }
        assert!(Approach::start(0, -3, 1, 0, 2, 0).is_none());
        let away = Approach::start(0, -3, -1, 0, 2, 0).unwrap();
        assert_eq!((away.direction(), away.facing()), (0, 1));
        assert_eq!(away.pose(), (true, 0));
        assert_eq!(Approach::start(0, -3, 1, 0, 2, 1).unwrap().direction(), 1);
    }

    #[test]
    fn approach_interruption_never_commits_a_conversation() {
        for (scene, eligible) in [(1, true), (35, false)] {
            let mut convo = Convo::new();
            let mut cursors = Cursors::new();
            let mut pd = Plain::default();
            convo.step_at(&LINES, &mut cursors, &mut pd, 35, Some(177), true, UP, 0, 1, |_| (0, 1, 0), |_| true);
            assert!(convo.open());
            assert_eq!(convo.step(&LINES, &mut cursors, &mut pd, scene, None, eligible, UP), Event::default());
            assert!(!convo.open());
            assert_eq!(cursors.bits(), 0);
            assert!(!convo.step(&LINES, &mut cursors, &mut pd, 35, Some(177), true, UP).opened);
        }
    }

    #[test]
    fn cursor_word_packs_every_slot_independently() {
        let mut cursors = Cursors::new();
        for slot in 0..MAX_SLOTS as u8 {
            cursors.set(slot, MAX_CONVERSATIONS - 1);
        }
        assert_eq!(cursors.bits(), u32::MAX);
        for slot in 0..MAX_SLOTS as u8 {
            assert_eq!(cursors.get(slot), MAX_CONVERSATIONS - 1);
        }
        cursors.set(3, 1);
        assert_eq!(cursors.get(3), 1);
        for slot in (0..MAX_SLOTS as u8).filter(|s| *s != 3) {
            assert_eq!(
                cursors.get(slot),
                MAX_CONVERSATIONS - 1,
                "slot {slot} moved"
            );
        }
        assert_eq!(Cursors::from_bits(cursors.bits()), cursors);
    }

    #[test]
    fn the_chain_advances_once_per_conversation_and_stops_at_the_repeating_one() {
        let mut cursors = Cursors::new();
        let mut convo = Convo::new();
        // The intro advances on the page that carries the write, not on close.
        assert!(open(&mut convo, &mut cursors, 1, 1001).opened);
        assert_eq!(cursors.get(0), 0);
        convo.step(&LINES, &mut cursors, &mut Plain::default(), 1, Some(1001), true, 0);
        assert!(
            convo
                .step(&LINES, &mut cursors, &mut Plain::default(), 1, Some(1001), true, CROSS)
                .advanced
        );
        assert_eq!(cursors.get(0), 1);
        // The pages in front of the player do not change under that write.
        assert_eq!(convo.entry, 0);
        convo.step(&LINES, &mut cursors, &mut Plain::default(), 1, Some(1001), true, 0);
        assert!(
            convo
                .step(&LINES, &mut cursors, &mut Plain::default(), 1, Some(1001), true, CROSS)
                .closed
        );
        // Second talk: History 1, which advances on its own first page.
        convo.step(&LINES, &mut cursors, &mut Plain::default(), 1, Some(1001), true, 0);
        open(&mut convo, &mut cursors, 1, 1001);
        assert_eq!(convo.entry, 1);
        assert_eq!(cursors.get(0), 2);
        convo.step(&LINES, &mut cursors, &mut Plain::default(), 1, Some(1001), true, 0);
        convo.step(&LINES, &mut cursors, &mut Plain::default(), 1, Some(1001), true, CROSS);
        // Third and after: the generic line, forever.
        for _ in 0..3 {
            convo.step(&LINES, &mut cursors, &mut Plain::default(), 1, Some(1001), true, 0);
            open(&mut convo, &mut cursors, 1, 1001);
            assert_eq!(convo.entry, 2);
            assert_eq!(cursors.get(0), 2);
            convo.step(&LINES, &mut cursors, &mut Plain::default(), 1, Some(1001), true, 0);
            convo.step(&LINES, &mut cursors, &mut Plain::default(), 1, Some(1001), true, CROSS);
        }
        // One NPC's progress is its own.
        assert_eq!(cursors.get(1), 0);
    }

    #[test]
    fn a_restored_word_picks_up_where_the_save_left_off() {
        let mut cursors = Cursors::new();
        cursors.set(1, 1);
        let bits = cursors.bits();
        let mut cursors = Cursors::from_bits(bits);
        let mut convo = Convo::new();
        open(&mut convo, &mut cursors, 35, 177);
        assert_eq!(convo.entry, 1);
        // Terminal: its advance page is out of reach, so nothing moves.
        assert_eq!(cursors.get(1), 1);
    }

    #[test]
    fn a_cursor_past_a_shortened_chain_reads_as_the_repeating_conversation() {
        let mut cursors = Cursors::from_bits(0);
        cursors.set(1, MAX_CONVERSATIONS - 1);
        let mut convo = Convo::new();
        open(&mut convo, &mut cursors, 35, 177);
        assert_eq!(convo.entry, LINES[1].conversations.len() - 1);
    }

    #[test]
    fn leaving_the_scene_or_pressing_circle_on_the_last_page_closes_and_holds_the_press() {
        let mut cursors = Cursors::new();
        let mut convo = Convo::new();
        open(&mut convo, &mut cursors, 1, 1001);
        assert!(
            convo
                .step(&LINES, &mut cursors, &mut Plain::default(), 35, Some(1001), true, 0)
                .closed
        );
        assert!(!convo.open());
        convo.step(&LINES, &mut cursors, &mut Plain::default(), 1, Some(1001), true, 0);
        open(&mut convo, &mut cursors, 1, 1001);
        assert!(convo.step(&LINES, &mut cursors, &mut Plain::default(), 1, None, true, CROSS).advanced);
        assert!(
            convo
                .step(&LINES, &mut cursors, &mut Plain::default(), 1, Some(1001), true, CIRCLE | 0x8000)
                .closed
        );
        assert!(convo.consumes_actions());
        convo.step(&LINES, &mut cursors, &mut Plain::default(), 1, Some(1001), true, 0x8000);
        assert!(convo.consumes_actions());
        convo.step(&LINES, &mut cursors, &mut Plain::default(), 1, Some(1001), true, 0);
        assert!(!convo.consumes_actions());
    }

    #[test]
    fn the_trigger_the_knight_stands_in_does_not_reopen_behind_a_held_press() {
        let mut cursors = Cursors::new();
        let mut convo = Convo::new();
        open(&mut convo, &mut cursors, 1, 1001);
        convo.step(&LINES, &mut cursors, &mut Plain::default(), 1, Some(1001), true, 0);
        convo.step(&LINES, &mut cursors, &mut Plain::default(), 1, Some(1001), true, CROSS);
        convo.step(&LINES, &mut cursors, &mut Plain::default(), 1, Some(1001), true, 0);
        assert!(
            convo
                .step(&LINES, &mut cursors, &mut Plain::default(), 1, Some(1001), true, CROSS)
                .closed
        );
        // The close consumed a held CROSS, and UP inside the same trigger must
        // wait for the release before it can start another conversation.
        assert!(
            !convo
                .step(&LINES, &mut cursors, &mut Plain::default(), 1, Some(1001), true, UP | CROSS)
                .opened
        );
        assert!(!convo.open());
    }

    #[test]
    fn an_ineligible_frame_never_restarts_an_open_page() {
        let mut cursors = Cursors::new();
        let mut convo = Convo::new();
        open(&mut convo, &mut cursors, 1, 1001);
        convo.step(&LINES, &mut cursors, &mut Plain::default(), 1, Some(1001), true, 0);
        convo.step(&LINES, &mut cursors, &mut Plain::default(), 1, Some(1001), true, CROSS);
        for _ in 0..10 {
            convo.step(&LINES, &mut cursors, &mut Plain::default(), 1, None, false, 0);
            assert_eq!(convo.page, 1);
            assert!(convo.open());
        }
    }

    // Elderbug's resolved `Convo Choice`, cut down: the meeting (visited the
    // Crossroads or not), Sly's news once (field 0 slyRescued, field 1
    // elderbugSpeechSly), History 1, the Greenpath hint once a scene load
    // (`Given Hint`) with a spell, and the generic line.
    static ELDERBUG: [NpcLines; 1] = [NpcLines {
        scene: 1,
        source_id: 1001,
        label: "Listen",
        marker: [0, 0],
        slot: 0,
        look: 0,
        approach: (0, 0, 0),
        conversations: &[
            NpcConversation { pages: &[&["intro"], &["main"]], advance_page: 2, voices: &[], talk_pages: 255, shop: false },
            NpcConversation { pages: &[&["history"]], advance_page: 1, voices: &[], talk_pages: 255, shop: false },
            NpcConversation { pages: &[&["generic"]], advance_page: 1, voices: &[], talk_pages: 255, shop: false },
            NpcConversation { pages: &[&["crossroads intro"], &["main"]], advance_page: 2, voices: &[], talk_pages: 255, shop: false },
            NpcConversation { pages: &[&["sly"]], advance_page: 1, voices: &[], talk_pages: 255, shop: false },
            NpcConversation { pages: &[&["greenpath"]], advance_page: 1, voices: &[], talk_pages: 255, shop: false },
        ],
        choices: &[
            NpcChoice {
                tests: &[
                    Test { pred: Pred::Cursor(1), expect: false },
                    Test { pred: Pred::Visited(0), expect: true },
                ],
                conversation: 3,
                advance_page: 1,
                effects: &[Effect::Cursor(1)],
            },
            NpcChoice {
                tests: &[Test { pred: Pred::Cursor(1), expect: false }],
                conversation: 0,
                advance_page: 1,
                effects: &[Effect::Cursor(1)],
            },
            NpcChoice {
                tests: &[
                    Test { pred: Pred::Field(0), expect: true },
                    Test { pred: Pred::Field(1), expect: false },
                ],
                conversation: 4,
                advance_page: 0,
                effects: &[Effect::Field(1, 1)],
            },
            NpcChoice {
                tests: &[Test { pred: Pred::Cursor(2), expect: false }],
                conversation: 1,
                advance_page: 0,
                effects: &[Effect::Cursor(2)],
            },
            NpcChoice {
                tests: &[
                    Test { pred: Pred::Latch(0), expect: false },
                    Test { pred: Pred::Spell, expect: true },
                ],
                conversation: 5,
                advance_page: 0,
                effects: &[Effect::Latch(0)],
            },
            NpcChoice {
                tests: &[Test { pred: Pred::Latch(0), expect: false }],
                conversation: 2,
                advance_page: 0,
                effects: &[Effect::Latch(0)],
            },
            NpcChoice { tests: &[], conversation: 2, advance_page: 0, effects: &[] },
        ],
    }];

    /// Talk once in `scene` and read every page: the conversation heard.
    fn talk(convo: &mut Convo, cursors: &mut Cursors, pd: &mut Plain, scene: usize) -> usize {
        for _ in 0..30 {
            convo.step(&ELDERBUG, cursors, pd, scene, Some(1001), true, 0);
        }
        assert!(convo.step(&ELDERBUG, cursors, pd, scene, Some(1001), true, UP).opened);
        let heard = convo.entry;
        while convo.open() {
            convo.step(&ELDERBUG, cursors, pd, scene, Some(1001), true, 0);
            convo.step(&ELDERBUG, cursors, pd, scene, Some(1001), true, CROSS);
        }
        convo.step(&ELDERBUG, cursors, pd, scene, Some(1001), true, 0);
        heard
    }

    #[test]
    fn the_rows_follow_progress_as_convo_choice_does() {
        let (mut convo, mut cursors, mut pd) = (Convo::new(), Cursors::new(), Plain::default());
        // Walked past him to the Crossroads first, with Sly already out.
        pd.visited = true;
        pd.fields[0] = 1;
        assert_eq!(talk(&mut convo, &mut cursors, &mut pd, 1), 3);
        assert_eq!(cursors.get(0), 1);
        // The meeting comes before Sly's news, which comes before History 1.
        assert_eq!(talk(&mut convo, &mut cursors, &mut pd, 1), 4);
        assert_eq!(pd.fields[1], 1);
        assert_eq!(talk(&mut convo, &mut cursors, &mut pd, 1), 1);
        assert_eq!(cursors.get(0), 2);
        // No spell yet: the generic line, and the latch is set all the same.
        assert_eq!(talk(&mut convo, &mut cursors, &mut pd, 1), 2);
        pd.spell = true;
        assert_eq!(talk(&mut convo, &mut cursors, &mut pd, 1), 2, "Given Hint lasts the scene");
        // A new scene load clears the latch: the hint once, then the generic line.
        convo.step(&ELDERBUG, &mut cursors, &mut pd, 2, None, true, 0);
        assert_eq!(talk(&mut convo, &mut cursors, &mut pd, 1), 5);
        assert_eq!(talk(&mut convo, &mut cursors, &mut pd, 1), 2);
        // The same scene loaded again (a death respawn in it) clears it too.
        convo.reload_scene();
        assert_eq!(talk(&mut convo, &mut cursors, &mut pd, 1), 5);
        assert_eq!(talk(&mut convo, &mut cursors, &mut pd, 1), 2);
    }

    #[test]
    fn a_plain_meeting_writes_the_cursor_on_its_write_page() {
        let (mut convo, mut cursors, mut pd) = (Convo::new(), Cursors::new(), Plain::default());
        convo.step(&ELDERBUG, &mut cursors, &mut pd, 1, Some(1001), true, 0);
        convo.step(&ELDERBUG, &mut cursors, &mut pd, 1, Some(1001), true, UP);
        assert_eq!((convo.entry, cursors.get(0)), (0, 0));
        convo.step(&ELDERBUG, &mut cursors, &mut pd, 1, Some(1001), true, 0);
        convo.step(&ELDERBUG, &mut cursors, &mut pd, 1, Some(1001), true, CROSS);
        assert_eq!(cursors.get(0), 1);
        assert_eq!(convo.entry, 0, "the pages in front of the player stay");
    }

    // Iselda's cooked shape: `Meet` writes metIselda and the cursor on its first page and ends at her shelf (`To
    // Shop`); `Convo 1` and `Repeat` end with the box.
    static ISELDA: [NpcLines; 1] = [NpcLines {
        scene: 67,
        source_id: 8,
        label: "Listen",
        marker: [0, 0],
        slot: 0,
        look: 0,
        approach: (0, 0, 0),
        conversations: &[
            NpcConversation { pages: &[&["meet a"], &["meet b"]], advance_page: 0, voices: &[(0, &[1])], talk_pages: 255, shop: true },
            NpcConversation { pages: &[&["greet"]], advance_page: 0, voices: &[(0, &[2])], talk_pages: 255, shop: false },
        ],
        choices: &[
            NpcChoice { tests: &[Test { pred: Pred::Cursor(1), expect: true }], conversation: 1, advance_page: 0,
                        effects: &[Effect::Cursor(2)] },
            NpcChoice { tests: &[], conversation: 0, advance_page: 0, effects: &[Effect::Cursor(1), Effect::Field(0, 1)] },
        ],
    }];

    #[test]
    fn a_meeting_that_ends_at_the_shelf_says_so_however_it_closes() {
        for close in [CROSS, CIRCLE] {
            let (mut convo, mut cursors, mut pd) = (Convo::new(), Cursors::new(), Plain::default());
            convo.step(&ISELDA, &mut cursors, &mut pd, 67, Some(8), true, 0);
            assert!(convo.step(&ISELDA, &mut cursors, &mut pd, 67, Some(8), true, UP).opened);
            assert_eq!((cursors.get(0), pd.fields[0]), (1, 1), "Meet writes as it is entered");
            convo.step(&ISELDA, &mut cursors, &mut pd, 67, Some(8), true, 0);
            let e = convo.step(&ISELDA, &mut cursors, &mut pd, 67, Some(8), true, close);
            assert!(e.advanced && !e.closed && !e.shop, "the first page is not the last");
            convo.step(&ISELDA, &mut cursors, &mut pd, 67, Some(8), true, 0);
            let e = convo.step(&ISELDA, &mut cursors, &mut pd, 67, Some(8), true, close);
            assert!(e.closed && e.shop);
        }
        // Met: `Convo 1` closes with the box.
        let (mut convo, mut cursors, mut pd) = (Convo::new(), Cursors::from_bits(1), Plain::default());
        convo.step(&ISELDA, &mut cursors, &mut pd, 67, Some(8), true, 0);
        convo.step(&ISELDA, &mut cursors, &mut pd, 67, Some(8), true, UP);
        assert_eq!(convo.entry, 1);
        convo.step(&ISELDA, &mut cursors, &mut pd, 67, Some(8), true, 0);
        let e = convo.step(&ISELDA, &mut cursors, &mut pd, 67, Some(8), true, CROSS);
        assert!(e.closed && !e.shop);
        // A scene change closes without the shelf.
        let (mut convo, mut cursors) = (Convo::new(), Cursors::new());
        convo.step(&ISELDA, &mut cursors, &mut pd, 67, Some(8), true, 0);
        convo.step(&ISELDA, &mut cursors, &mut pd, 67, Some(8), true, UP);
        let e = convo.step(&ISELDA, &mut cursors, &mut pd, 1, None, true, 0);
        assert!(e.closed && !e.shop);
    }
}
