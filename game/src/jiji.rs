//! The Jiji Door in Dirtmouth and Jiji in the room behind it (host/npc_dialogue.py `cook_jiji` documents the FSMs this
//! follows and asserts them against the install).
//!
//! The door's `Conversation Control`: Up or Down asks JIJI_DOOR_KEY with a Simple Key in hand and reads JIJI_DOOR_NOKEY
//! without one. `Yes` takes the key and sets `jijiDoorUnlocked` as the box goes, then the slab drops in two steps and
//! door_jiji answers once it is down.
//!
//! Jiji stays out of sight until the Knight comes into his `Approach Range`. `Convo Choice` meets once, then goes by
//! what was said this visit (the latches) and by whether a Shade is owed: where it stands, the offer, and a Rancid Egg
//! for it. `Yes` moves the owed Shade into the room, walks the Knight aside, and Jiji raises it and sinks away until it
//! is dead.
//!
//! `Convo` is the state machine and runs on the host (its tests are below); `live` is the guest half. `tick` and
//! `prepare` are in the `jiji` room module with the text (host/code_modules.py), the rest is resident.
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../data/jiji.rs"));

const UP: u16 = 0x10;
const DOWN: u16 = 0x40;
const CROSS: u16 = 0x4000;
const CIRCLE: u16 = 0x2000;
#[path = "page_buttons.rs"]
mod page_buttons;
const ACTIONS: u16 = UP | DOWN | page_buttons::CONTINUE;

/// What is going on, in the order the source runs it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// Jiji out of sight until the Knight comes near.
    Hidden,
    /// `Approach`.
    Rise,
    /// Nothing up: the door or Jiji answers UP.
    Ready,
    Talk,
    Ask,
    /// The door: `Yes`, `Activate`, `Tween Antic`, `Slam`, `Slam End`, then open for good.
    KeyTurn,
    Unlock,
    Antic,
    Slam,
    Settle,
    Open,
    /// Jiji: `Yes`, then the Knight's walk to where he watches from.
    Paid,
    StepAside,
    CastStart,
    Cast,
    CastForm,
    CastEnd,
    Sink,
    /// The raised Shade is in the room.
    Away,
    /// `Return Pause`.
    Killed,
}
use Step::*;

/// What the last line of a talk leads to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Then {
    End,
    Ask,
    Summon,
}

/// `Conversation Control`'s bools, which last the visit.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Said {
    pub spoken: bool,
    pub no_shade: bool,
    pub no_eggs: bool,
    pub killed: bool,
    pub after_kill: bool,
}

/// What the step reads and writes outside the conversation.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Facts {
    pub unlocked: bool,
    pub keys: u8,
    pub eggs: u8,
    pub met: bool,
    pub offered: bool,
    /// The scene the owed Shade stands in.
    pub shade: Option<usize>,
}

/// What a step did, for the guest's sounds, poses and effects.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Event {
    /// The step this tick entered.
    pub entered: Option<Step>,
    /// The line this tick put up (a `TALKS` index).
    pub line: Option<u8>,
    /// A box opened on UP.
    pub opened: bool,
}

pub struct Convo {
    pub scene: usize,
    pub step: Step,
    /// Ticks in this step.
    pub age: u16,
    talks: [u8; 4],
    count: u8,
    at: u8,
    page: u8,
    then: Then,
    /// The box's cursor: 0 Yes, 1 No.
    row: u8,
    pub said: Said,
    pub prompt: bool,
    previous: u16,
    release: bool,
}

impl Convo {
    pub const fn new() -> Self {
        Self {
            scene: usize::MAX,
            step: Ready,
            age: 0,
            talks: [0; 4],
            count: 0,
            at: 0,
            page: 0,
            then: Then::End,
            row: 0,
            said: Said { spoken: false, no_shade: false, no_eggs: false, killed: false, after_kill: false },
            prompt: false,
            previous: 0,
            release: false,
        }
    }
    /// `Init`: the door is gone once unlocked; Jiji is away while his raised Shade stands in the room.
    pub fn enter(&mut self, scene: usize, facts: &Facts) {
        let previous = self.previous;
        *self = Self::new();
        self.previous = previous;
        self.release = previous & ACTIONS != 0;
        self.scene = scene;
        self.step = if scene == JIJI_SCENE {
            if facts.shade == Some(JIJI_SCENE) { Away } else { Hidden }
        } else if facts.unlocked {
            Open
        } else {
            Ready
        };
    }
    /// The Knight is held: from the talk's start until the source gives control back.
    pub fn open(&self) -> bool {
        matches!(self.step, Talk | Ask | KeyTurn | Paid | StepAside)
    }
    pub fn consumes_actions(&self) -> bool {
        self.open() || self.release
    }
    pub fn idle(&mut self, bits: u16) {
        self.previous = bits;
        if bits & ACTIONS == 0 {
            self.release = false;
        }
    }
    /// A hit or a scene change takes the box away. What has been paid for runs on.
    pub fn cancel(&mut self) {
        self.prompt = false;
        if matches!(self.step, Talk | Ask) {
            self.go(Ready);
        }
        self.release = self.previous & ACTIONS != 0;
    }
    pub fn page(&self) -> Option<u8> {
        (self.step == Talk).then_some(self.page)
    }
    pub fn row(&self) -> Option<u8> {
        (self.step == Ask).then_some(self.row)
    }
    /// Another page or line follows this one.
    pub fn more(&self) -> bool {
        self.page + 1 < TALKS[self.talks[self.at as usize] as usize + 1] || self.at + 1 < self.count
    }
    /// The slab's drop now (Q16, downward), or None where it stands or is gone.
    pub fn drop(&self) -> Option<i32> {
        // iTween easeOutSine over `Tween Antic`, easeInSine over `Slam`.
        let quarter = |ticks: u16| (i32::from(self.age.min(ticks)) * 1024 / i32::from(ticks)) as u16;
        if self.step == Antic {
            Some((hk_sim::fixed::sin_q12(quarter(ANTIC_MOVE)) * (DROP_ANTIC >> 12)) as i32)
        } else if self.step == Slam {
            Some(DROP_ANTIC + (4096 - hk_sim::fixed::cos_q12(quarter(SLAM_TICKS))) as i32 * (DROP_SLAM >> 12))
        } else if matches!(self.step, Settle | Open) {
            Some(DROP_ANTIC + DROP_SLAM)
        } else {
            None
        }
    }
    fn go(&mut self, step: Step) -> Option<Step> {
        self.step = step;
        self.age = 0;
        Some(step)
    }
    fn say(&mut self, lines: &[u8], then: Then, event: &mut Event) {
        self.talks[..lines.len()].copy_from_slice(lines);
        self.count = lines.len() as u8;
        self.at = 0;
        self.page = TALKS[lines[0] as usize];
        self.then = then;
        event.line = Some(lines[0]);
        event.entered = self.go(Talk);
    }
    fn ask(&mut self, event: &mut Event) {
        self.row = 0;
        event.entered = self.go(Ask);
    }
    /// `Convo Choice` to the talk it leads to. PlayerData is written as its state is entered; nothing between here and the
    /// box reads it, so the whole chain is decided at once.
    fn choose(&mut self, facts: &mut Facts, event: &mut Event) {
        let s = &mut self.said;
        let opening: &[u8] = if !facts.met {
            facts.met = true;
            s.spoken = true;
            &[MEET1, MEET2]
        } else if s.after_kill {
            return self.say(&[RITUAL_REPEAT], Then::End, event);
        } else if s.killed {
            s.after_kill = true;
            return self.say(&[RITUAL_COMPLETED], Then::End, event);
        } else if s.no_shade {
            return self.say(&[NOSHADE_REPEAT], Then::End, event);
        } else if s.no_eggs {
            return self.say(&[NO_EGGS_REPEAT], Then::End, event);
        } else if s.spoken {
            &[]
        } else {
            s.spoken = true;
            &[GREET]
        };
        let mut lines = [0; 5];
        let mut n = opening.len();
        lines[..n].copy_from_slice(opening);
        let mut then = Then::End;
        let mut add = |line: u8| {
            lines[n] = line;
            n += 1;
        };
        match facts.shade {
            None => {
                s.no_shade = true;
                add(NOSHADE);
            }
            Some(scene) => {
                add(SHADE_PLACE.get(scene).copied().unwrap_or(LOST_SHADE));
                add(if facts.offered { SHADE_OFFER } else { SHADE_OFFER_INTRO });
                facts.offered = true;
                if facts.eggs == 0 {
                    s.no_eggs = true;
                    add(NO_EGGS);
                } else {
                    then = Then::Ask;
                }
            }
        }
        self.say(&lines[..n], then, event);
    }
    /// One tick. `near` is whether the Knight is in the door's or Jiji's talk trigger, `close` whether he is in Jiji's
    /// `Approach Range`, `x` his own.
    #[inline(always)]
    pub fn step(&mut self, facts: &mut Facts, near: bool, close: bool, eligible: bool, bits: u16, x: i32) -> Event {
        let pressed = bits & !self.previous;
        self.previous = bits;
        if bits & ACTIONS == 0 {
            self.release = false;
        }
        let mut event = Event::default();
        self.age = self.age.saturating_add(1);
        let age = self.age;
        self.prompt = self.step == Ready && eligible && near && !self.release;
        if self.step == Ready {
            if self.prompt && pressed & (UP | DOWN) != 0 {
                self.prompt = false;
                event.opened = true;
                if self.scene == JIJI_SCENE {
                    self.choose(facts, &mut event);
                } else if facts.keys > 0 {
                    self.ask(&mut event);
                } else {
                    self.say(&[DOOR_NOKEY], Then::End, &mut event);
                }
            }
        } else if self.step == Talk {
            self.turn_page(pressed, &mut event);
        } else if self.step == Ask {
            if pressed & (UP | DOWN) != 0 {
                self.row = 1 - self.row;
            } else if pressed & CIRCLE != 0 || (pressed & CROSS != 0 && self.row == 1) {
                if self.scene == JIJI_SCENE {
                    self.say(&[DECLINE], Then::End, &mut event);
                } else {
                    event.entered = self.go(Ready);
                    self.release = true;
                }
            } else if pressed & CROSS != 0 {
                event.entered = if self.scene == JIJI_SCENE {
                    facts.eggs -= 1;
                    facts.shade = Some(JIJI_SCENE);
                    self.go(Paid)
                } else {
                    self.go(KeyTurn)
                };
            }
        } else if self.step == Hidden {
            if close {
                event.entered = self.go(Rise);
            }
        } else if self.step == StepAside {
            if x <= WATCH_X {
                self.say(&[RITUAL_BEGIN], Then::Summon, &mut event);
            }
        } else if self.step == Away {
            if facts.shade != Some(JIJI_SCENE) {
                event.entered = self.go(Killed);
            }
        } else if self.step != Open && age >= STEP_TICKS[self.step as usize] {
            let next = NEXT[self.step as usize];
            if next == Unlock {
                facts.keys -= 1;
                facts.unlocked = true;
            }
            if self.step == Killed {
                self.said.killed = true;
            }
            event.entered = self.go(next);
        }
        event
    }
    fn turn_page(&mut self, pressed: u16, event: &mut Event) {
        if pressed & page_buttons::CONTINUE != 0 {
            if self.page + 1 < TALKS[self.talks[self.at as usize] as usize + 1] {
                self.page += 1;
            } else if self.at + 1 < self.count {
                self.at += 1;
                let line = self.talks[self.at as usize];
                self.page = TALKS[line as usize];
                event.line = Some(line);
            } else if self.then == Then::Ask {
                self.ask(event);
            } else {
                event.entered = self.go(if self.then == Then::Summon { CastStart } else { Ready });
                self.release = true;
            }
        }
    }
}

/// How long each timed step runs, by `Step`, and what follows it. The steps that wait on something else hold 0.
const STEP_TICKS: [u16; 20] = {
    let mut t = [0; 20];
    t[Rise as usize] = RISE_TICKS;
    t[KeyTurn as usize] = 30;
    t[Unlock as usize] = 30;
    t[Antic as usize] = 72;
    t[Slam as usize] = SLAM_TICKS;
    t[Settle as usize] = 60;
    t[Paid as usize] = 30;
    t[CastStart as usize] = CAST_START_TICKS;
    t[Cast as usize] = 120;
    t[CastForm as usize] = 120;
    t[CastEnd as usize] = CAST_END_TICKS;
    t[Sink as usize] = SINK_TICKS;
    t[Killed as usize] = 120;
    t
};
const NEXT: [Step; 20] = {
    let mut t = [Ready; 20];
    t[KeyTurn as usize] = Unlock;
    t[Unlock as usize] = Antic;
    t[Antic as usize] = Slam;
    t[Slam as usize] = Settle;
    t[Settle as usize] = Open;
    t[Paid as usize] = StepAside;
    t[CastStart as usize] = Cast;
    t[Cast as usize] = CastForm;
    t[CastForm as usize] = CastEnd;
    t[CastEnd as usize] = Sink;
    t[Sink as usize] = Away;
    t[Killed as usize] = Rise;
    t
};
const ANTIC_MOVE: u16 = 60;
const SLAM_TICKS: u16 = 30;

/// The guest half.
#[cfg(not(test))]
mod live {
    use super::*;
    use crate::npc_pose as pose;
    use crate::player_data as pd;
    use crate::scene_sfx as sfx;
    static mut CONVO: Convo = Convo::new();
    /// Jiji's turn pose: 0 `Idle`, 1 `TurnL`, 2 `TurnR`.
    static mut SIDE: u8 = 0;
    /// The step (`Step`, in order), the line up plus one, and the boxes opened, for routes.
    #[no_mangle]
    pub static mut HK_JIJI_STEP: u32 = 0;
    #[no_mangle]
    pub static mut HK_JIJI_LINE: u32 = 0;
    #[no_mangle]
    pub static mut HK_JIJI_TALKS: u32 = 0;

    fn convo() -> &'static mut Convo {
        unsafe { &mut *(&raw mut CONVO) }
    }
    fn facts(shade: &crate::shade::World) -> Facts {
        let store = pd::store();
        let record = shade.record();
        let shop = crate::shop::state();
        Facts {
            unlocked: store.flag(pd::JIJI_DOOR_UNLOCKED),
            keys: shop.simple_keys,
            eggs: shop.rancid_eggs,
            met: store.flag(pd::JIJI_MET),
            offered: store.flag(pd::JIJI_SHADE_OFFERED),
            shade: record.present.then_some(record.scene as usize),
        }
    }
    pub fn enter_scene(scene: usize, shade: &crate::shade::World) {
        convo().enter(scene, &facts(shade));
        unsafe { SIDE = 0 };
        publish();
    }
    fn publish() {
        unsafe { HK_JIJI_STEP = convo().step as u32 };
    }
    pub fn prompting() -> bool {
        convo().prompt
    }
    pub fn open() -> bool {
        convo().open()
    }
    pub fn consumes_actions() -> bool {
        convo().consumes_actions()
    }
    pub fn idle(bits: u16) {
        convo().idle(bits);
    }
    pub fn cancel() {
        convo().cancel();
        unsafe { HK_JIJI_LINE = 0 };
        publish();
    }
    fn in_room() -> bool {
        convo().scene == JIJI_SCENE
    }
    pub fn hero_looking_up() -> bool {
        // Hero Anim lasts until Yes turns the Knight for summoning.
        in_room() && matches!(convo().step, Talk | Ask)
    }
    pub fn speaking() -> Option<u32> {
        (in_room() && convo().step == Talk).then_some(JIJI_SOURCE)
    }
    /// He is out of sight: below the floor, or gone while the Shade he raised lives.
    pub fn hidden(source: u32) -> bool {
        source == JIJI_SOURCE && in_room() && matches!(convo().step, Hidden | Away | Killed)
    }
    /// door_jiji stays shut until the slab is down, though the key has been taken.
    pub fn door_moving() -> bool {
        convo().scene == DOOR_SCENE && convo().step != Open
    }
    /// His first line is up: the title follows it.
    pub fn unnamed() -> bool {
        convo().at == 0 && convo().talks[0] == MEET1
    }
    /// The Knight walks left to where he watches the summoning from.
    pub fn motion() -> Option<(i32, i32)> {
        (convo().step == StepAside).then_some((-1, -1))
    }
    pub fn walk_age() -> Option<u32> {
        (convo().step == StepAside).then(|| u32::from(convo().age))
    }
    fn overlaps(a: [i32; 4], b: [i32; 4]) -> bool {
        a[0] <= b[2] && a[2] >= b[0] && a[1] <= b[3] && a[3] >= b[1]
    }
    /// One tick, in the two rooms that carry the module.
    #[inline(never)]
    pub fn tick(
        scene: usize,
        body: [i32; 4],
        player: &mut hk_sim::Player,
        eligible: bool,
        bits: u16,
        shade: &mut crate::shade::World,
    ) {
        let convo = convo();
        if convo.scene != scene {
            return;
        }
        let before = facts(shade);
        let mut now = before;
        let at_jiji = scene == JIJI_SCENE;
        let near = overlaps(if at_jiji { JIJI_BOUNDS } else { DOOR_BOUNDS }, body);
        let close = at_jiji && overlaps(JIJI_RANGE, body);
        if convo.page().is_some() {
            crate::dialogue::speech_input(&mut convo.previous, bits);
        }
        let event = convo.step(&mut now, near, close, eligible, bits, player.x);
        if now != before {
            let store = pd::store();
            store.put(pd::JIJI_DOOR_UNLOCKED, now.unlocked);
            store.put(pd::JIJI_MET, now.met);
            store.put(pd::JIJI_SHADE_OFFERED, now.offered);
            let shop = crate::shop::state();
            shop.simple_keys = now.keys;
            shop.rancid_eggs = now.eggs;
            if now.shade != before.shade {
                // `Yes`: shadeScene and shadePosition. He keeps his Geo and his masks.
                shade.restore(crate::shade::Record { scene: JIJI_SCENE as u32, position: SHADE_AT, ..shade.record() });
            }
            crate::persist::publish();
        }
        if let Some(line) = event.line {
            unsafe { HK_JIJI_LINE = u32::from(line) + 1 };
        }
        if convo.step != Talk {
            unsafe { HK_JIJI_LINE = 0 };
        }
        if event.opened {
            crate::audio::ui_confirm();
            unsafe { HK_JIJI_TALKS += 1 };
            if at_jiji {
                let greets = matches!(event.line, Some(NOSHADE_REPEAT | NO_EGGS_REPEAT | RITUAL_REPEAT));
                sfx::voice(if greets { &[sfx::JIJI_GREET] } else { &[sfx::JIJI_TALK_01, sfx::JIJI_TALK_03, sfx::JIJI_TALK_04] });
            }
        } else if matches!(event.line, Some(DECLINE | RITUAL_BEGIN)) {
            sfx::voice(&[sfx::JIJI_GREET]);
        }
        if let Some(step) = event.entered {
            entered(step, scene, player, shade);
        }
        if at_jiji {
            // `Approach`'s landing sound is delayed 0.65 s.
            if convo.step == Rise && convo.age == 39 {
                sfx::play_at(sfx::HORNET_LAND, JIJI_AT);
            }
            // `Anim`: he turns once the Knight passes him.
            if matches!(convo.step, Ready | Talk | Ask) {
                let side = unsafe { SIDE };
                if player.x > JIJI_AT[0] + 65536 && side != 2 {
                    unsafe { SIDE = 2 };
                    pose::play(JIJI_SOURCE, 4, false);
                } else if player.x < JIJI_AT[0] && side == 2 {
                    unsafe { SIDE = 1 };
                    pose::play(JIJI_SOURCE, 3, false);
                }
            }
            // `Pt Floor` and then `Pt Trail` loop once a second until the Shade stands.
            if matches!(convo.step, Cast | CastForm) && convo.age % 60 == 1 {
                crate::fx::raise(scene, crate::fx::JIJI_FLOOR, [0, 0]);
                if convo.step == CastForm {
                    crate::fx::raise(scene, crate::fx::JIJI_TRAIL, [0, 0]);
                }
            }
            // RumblingSmall while the Shade takes form.
            if convo.step == CastForm {
                crate::camera::rumble_small();
            }
        } else if convo.step == Settle && convo.age == 39 {
            sfx::play_at(sfx::PLATFORM_DIRT_FALL_1, DOOR_AT);
        }
        publish();
    }
    /// What a step does as it is entered.
    fn entered(step: Step, scene: usize, player: &mut hk_sim::Player, shade: &mut crate::shade::World) {
        use crate::camera::{request, Shake};
        use crate::fx::raise;
        if step == Rise {
            pose::play_role(JIJI_SOURCE, pose::ENTER);
            sfx::play_at(sfx::JIJI_RETREAT_01, JIJI_AT);
            sfx::play_at(sfx::HORNET_JUMP, JIJI_AT);
            raise(scene, crate::fx::JIJI_LAND, [0, 0]);
        } else if step == Ready && scene == JIJI_SCENE {
            if unsafe { SIDE } == 0 {
                pose::play(JIJI_SOURCE, 0, false);
            }
        } else if step == Unlock {
            sfx::play_at(sfx::MANHOLE_KEY_TURN, DOOR_AT);
        } else if step == Antic {
            request(Shake::Kill);
            raise(scene, crate::fx::JIJI_DOOR_ANTIC, [0, 0]);
            sfx::play_at(sfx::JIJI_DOOR_OPEN_1, DOOR_AT);
        } else if step == Settle {
            request(Shake::Average);
            raise(scene, crate::fx::JIJI_DOOR_SLAM, [0, 0]);
            sfx::play_at(sfx::JIJI_DOOR_OPEN_2, DOOR_AT);
        } else if step == Talk && player.x <= WATCH_X {
            // `Turn Back`: he stands at the mark and faces Jiji.
            player.facing = 1;
        } else if step == CastStart {
            pose::play_role(JIJI_SOURCE, pose::CAST_START);
        } else if step == Cast {
            pose::play_role(JIJI_SOURCE, pose::CAST);
            sfx::play_at(sfx::JIJI_SUMMON, JIJI_AT);
            sfx::play_at(sfx::DARK_SPELL_ABSORB, JIJI_AT);
        } else if step == CastEnd {
            pose::play_role(JIJI_SOURCE, pose::CAST_END);
            sfx::play_at(sfx::DARK_SPELL_GET, JIJI_AT);
            request(Shake::Average);
            raise(scene, crate::fx::JIJI_WAVE, [0, 0]);
            let byte = |f| pd::store().get(f).clamp(0, 255) as u8;
            let spells = hk_sim::shade::Spells { fireball: byte(pd::SHADE_FIREBALL_LEVEL), mp: byte(pd::SHADE_MP) };
            shade.enter_scene(scene, spells, |_| false);
        } else if step == Sink {
            pose::play_role(JIJI_SOURCE, pose::LEAVE);
            sfx::voice(&[sfx::JIJI_RETREAT_01, sfx::JIJI_RETREAT_02]);
            unsafe { SIDE = 0 };
        }
    }
    /// The `Shade Form` sprite's clip slot and age while the Shade takes form, for frame.rs to draw at `FORM_AT`.
    pub fn form(source: u32) -> Option<(usize, u32)> {
        (source == JIJI_SOURCE && in_room() && convo().step == CastForm)
            .then(|| pose::slot(source, pose::FORM).map(|slot| (slot, u32::from(convo().age))))
            .flatten()
    }
    fn draws(view: usize) -> &'static [u16] {
        DOOR_DRAWS.iter().find(|(slot, _)| *slot as usize == view).map_or(&[], |(_, draws)| draws)
    }
    /// Hide the cooked slab of the drawn view once it has left its place. Resident; the work is the module's.
    pub fn hide(view: usize) {
        if crate::modules::loaded(crate::modules::JIJI) {
            hide_slab(view);
        }
    }
    #[inline(never)]
    fn hide_slab(view: usize) {
        if convo().scene == DOOR_SCENE && convo().drop().is_some() {
            for &draw in draws(view) {
                crate::render::set_visible(draw as usize, false);
            }
        }
    }
    /// Draw it again where it is, in its own scenery pass. Once down it is gone (`Slam End` hides the sprite).
    pub fn draw(view: usize, camera: (i32, i32), front: bool) -> u32 {
        if crate::modules::loaded(crate::modules::JIJI) { draw_slab(view, camera, front) } else { 0 }
    }
    #[inline(never)]
    fn draw_slab(view: usize, camera: (i32, i32), front: bool) -> u32 {
        let c = convo();
        if c.scene != DOOR_SCENE || !matches!(c.step, Antic | Slam) {
            return 0;
        }
        let offset = [0, -c.drop().unwrap_or(0)];
        let mut n = 0;
        for &draw in draws(view) {
            if crate::render::draw_is_front(draw as usize) == front {
                n += crate::render::draw_scenery_offset(draw as usize, offset, camera);
            }
        }
        n
    }
    /// Compose the box, the question or the prompt label. False when there is nothing of theirs to draw.
    #[inline(never)]
    pub fn prepare(camera: (i32, i32)) -> bool {
        use crate::dialogue::{panel_box, panel_lines, panel_prompt, panel_text, panel_width};
        const ROW: i16 = 16;
        let c = convo();
        let at_jiji = in_room();
        if let Some(page) = c.page() {
            let mut lines = [""; MAX_LINES];
            let n = page_lines(page, &mut lines);
            panel_lines(&lines[..n], c.more());
            return true;
        }
        if let Some(row) = c.row() {
            let question = if at_jiji { OFFER_QUESTION } else { KEY_QUESTION };
            let mut lines = [""; MAX_LINES];
            let n = page_lines(TALKS[question as usize], &mut lines);
            let y = panel_box(n as i16 + 2);
            for (i, line) in lines[..n].iter().enumerate() {
                panel_text(160 - panel_width(line) / 2, y + i as i16 * ROW, line);
            }
            for (i, label) in ["Yes", "No"].iter().enumerate() {
                let y = y + (n as i16 + i as i16) * ROW;
                panel_text(146, y, label);
                if usize::from(row) == i {
                    panel_text(130, y, ">");
                }
            }
            return true;
        }
        if !c.prompt {
            return false;
        }
        if at_jiji {
            panel_prompt(camera, JIJI_MARKER, JIJI_LABEL);
        } else {
            panel_prompt(camera, DOOR_MARKER, DOOR_LABEL);
        }
        true
    }
    /// One page's lines out of the text tables, into `out`; returns how many.
    fn page_lines(page: u8, out: &mut [&'static str; MAX_LINES]) -> usize {
        let (first, last) = (JIJI_PAGES[page as usize] as usize, JIJI_PAGES[page as usize + 1] as usize);
        let n = (last - first).min(MAX_LINES);
        for (i, line) in out[..n].iter_mut().enumerate() {
            let (a, b) = (JIJI_LINES[first + i] as usize, JIJI_LINES[first + i + 1] as usize);
            // The cook writes printable ASCII only (host/npc_dialogue.py `_quote`'s rule).
            *line = unsafe { core::str::from_utf8_unchecked(&JIJI_TEXT[a..b]) };
        }
        n
    }
}
#[cfg(not(test))]
pub use live::*;

#[cfg(test)]
mod tests {
    use super::*;
    fn press(c: &mut Convo, facts: &mut Facts, bits: u16) -> Event {
        let e = c.step(facts, true, true, true, bits, WATCH_X + 1);
        c.step(facts, true, true, true, 0, WATCH_X + 1);
        e
    }
    fn wait(c: &mut Convo, facts: &mut Facts, x: i32, until: Step) {
        for _ in 0..2000 {
            if c.step == until {
                return;
            }
            c.step(facts, true, true, true, 0, x);
        }
        panic!("never reached {until:?}, at {:?}", c.step);
    }
    /// Read a talk through and return its lines.
    fn read(c: &mut Convo, facts: &mut Facts) -> Vec<u8> {
        let mut lines = vec![c.talks[c.at as usize]];
        while c.step == Talk {
            if let Some(line) = press(c, facts, CROSS).line {
                lines.push(line);
            }
        }
        lines
    }
    fn at_door(facts: &Facts) -> Convo {
        let mut c = Convo::new();
        c.enter(DOOR_SCENE, facts);
        c
    }
    fn at_jiji(facts: &mut Facts) -> Convo {
        let mut c = Convo::new();
        c.enter(JIJI_SCENE, facts);
        assert_eq!(c.step, Hidden);
        wait(&mut c, facts, 0, Ready);
        c
    }
    #[test]
    fn down_and_circle_play_the_whole_first_meeting() {
        let mut facts = Facts::default();
        let mut c = at_jiji(&mut facts);
        press(&mut c, &mut facts, DOWN);
        assert_eq!(c.step, Talk);
        let mut lines = vec![c.talks[c.at as usize]];
        for _ in 0..32 {
            if c.step != Talk {
                break;
            }
            if let Some(line) = press(&mut c, &mut facts, CIRCLE).line {
                lines.push(line);
            }
        }
        assert_eq!(lines, [MEET1, MEET2, NOSHADE]);
        assert_eq!(c.step, Ready);
    }
    #[test]
    fn the_door_without_a_key_only_reads_its_line() {
        let mut facts = Facts::default();
        let mut c = at_door(&facts);
        press(&mut c, &mut facts, UP);
        assert_eq!(read(&mut c, &mut facts), [DOOR_NOKEY]);
        assert_eq!((c.step, facts), (Ready, Facts::default()));
    }
    #[test]
    fn declining_keeps_the_key_and_asks_again() {
        let mut facts = Facts { keys: 1, ..Facts::default() };
        let mut c = at_door(&facts);
        for close in [CIRCLE, CROSS] {
            press(&mut c, &mut facts, UP);
            assert_eq!(c.step, Ask);
            if close == CROSS {
                press(&mut c, &mut facts, DOWN);
            }
            press(&mut c, &mut facts, close);
            assert_eq!((c.step, facts.keys, facts.unlocked), (Ready, 1, false));
        }
    }
    #[test]
    fn yes_spends_one_key_once_and_the_door_stays_open() {
        let mut facts = Facts { keys: 2, ..Facts::default() };
        let mut c = at_door(&facts);
        press(&mut c, &mut facts, UP);
        press(&mut c, &mut facts, CROSS);
        wait(&mut c, &mut facts, 0, Unlock);
        assert_eq!((facts.keys, facts.unlocked), (1, true));
        let mut last = -1;
        while c.step != Open {
            c.step(&mut facts, true, false, true, UP * (c.age & 1), 0);
            let drop = c.drop().unwrap_or(0);
            assert!(drop >= last, "the slab only falls");
            last = drop;
        }
        assert_eq!((facts.keys, last), (1, DROP_ANTIC + DROP_SLAM));
        assert!(!press(&mut c, &mut facts, UP).opened);
        assert_eq!(at_door(&facts).step, Open, "a reload finds it open");
    }
    #[test]
    fn jiji_meets_once_then_goes_by_what_was_said() {
        let mut facts = Facts::default();
        let mut c = at_jiji(&mut facts);
        press(&mut c, &mut facts, UP);
        assert_eq!(read(&mut c, &mut facts), [MEET1, MEET2, NOSHADE]);
        press(&mut c, &mut facts, UP);
        assert_eq!(read(&mut c, &mut facts), [NOSHADE_REPEAT]);
        // The next visit greets.
        let mut c = at_jiji(&mut facts);
        press(&mut c, &mut facts, UP);
        assert_eq!(read(&mut c, &mut facts), [GREET, NOSHADE]);
    }
    #[test]
    fn an_owed_shade_without_an_egg_is_only_offered() {
        let mut facts = Facts { met: true, shade: Some(2), ..Facts::default() };
        let mut c = at_jiji(&mut facts);
        press(&mut c, &mut facts, UP);
        assert_eq!(read(&mut c, &mut facts), [GREET, SHADE_PLACE[2], SHADE_OFFER_INTRO, NO_EGGS]);
        assert!(facts.offered && facts.shade == Some(2));
        press(&mut c, &mut facts, UP);
        assert_eq!(read(&mut c, &mut facts), [NO_EGGS_REPEAT]);
    }
    #[test]
    fn an_egg_brings_the_shade_and_jiji_comes_back_when_it_dies() {
        let mut facts = Facts { met: true, offered: true, eggs: 2, shade: Some(2), ..Facts::default() };
        let mut c = at_jiji(&mut facts);
        press(&mut c, &mut facts, UP);
        assert_eq!(read(&mut c, &mut facts), [GREET, SHADE_PLACE[2], SHADE_OFFER]);
        assert_eq!(c.step, Ask);
        press(&mut c, &mut facts, DOWN);
        press(&mut c, &mut facts, CROSS);
        assert_eq!(read(&mut c, &mut facts), [DECLINE]);
        assert_eq!((facts.eggs, facts.shade), (2, Some(2)));
        // Asked again this visit, he goes straight to the offer.
        press(&mut c, &mut facts, UP);
        assert_eq!(read(&mut c, &mut facts), [SHADE_PLACE[2], SHADE_OFFER]);
        press(&mut c, &mut facts, CROSS);
        assert_eq!((facts.eggs, facts.shade, c.step), (1, Some(JIJI_SCENE), Paid));
        wait(&mut c, &mut facts, WATCH_X + 1, StepAside);
        wait(&mut c, &mut facts, WATCH_X, Talk);
        assert_eq!(read(&mut c, &mut facts), [RITUAL_BEGIN]);
        wait(&mut c, &mut facts, 0, Away);
        assert!(!c.open(), "the Knight can fight");
        // A reload in the fight finds Jiji gone.
        let mut again = Convo::new();
        again.enter(JIJI_SCENE, &facts);
        assert_eq!(again.step, Away);
        facts.shade = None;
        wait(&mut c, &mut facts, 0, Ready);
        press(&mut c, &mut facts, UP);
        assert_eq!(read(&mut c, &mut facts), [RITUAL_COMPLETED]);
        press(&mut c, &mut facts, UP);
        assert_eq!(read(&mut c, &mut facts), [RITUAL_REPEAT]);
        assert_eq!(facts.eggs, 1);
    }
}
