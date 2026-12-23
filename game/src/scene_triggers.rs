//! Scripted trigger boxes and the one-shot overlays the scenes raise, cooked from the source
//! (host/scene_triggers.py writes data/scene_triggers.rs; the kinds are documented there):
//!
//! * `Remind` boxes send a control reminder to the HUD (reminder.rs), at once, after a delay, or after
//!   the Knight has stayed inside; the interact reminders are one-shot (`PersistentBoolItem`), gated on
//!   a PlayerData answer, and Town's waits out the area title and 3.5 s more.
//! * `RespawnTrigger` boxes move the death respawn (`SetBenchRespawn`): type 0 wakes on the ground at
//!   the marker, type 1 asleep on the bench there; a single-use one keeps its `Activated`.
//! * Elderbug's `Turn Range` turns him to the Knight (npc_pose.rs), calls out the first time
//!   (`elderbugFirstCall`), and his `Call Range` sets
//!   `elderbug` to 1 when the Knight walks on past him unmet, which his `Meeting Choice` reads.
//!
//! Beside them: each bench's `Rest` marker point, its glow (`Detect Hero` eases its `Light` and `Lit` as the Knight
//! comes and goes, `apply_glows`), and the opening gameplay credits over King's Pass
//! (`tutorial_credits`, once, `openingCreditsPlayed`), and the Focus reminder the first hurt raises
//! (Knight Damage `Check Focus Prompt`).

use crate::persist::{self, Kind};
use crate::player_data as pd;

#[derive(Clone, Copy)]
pub enum Gate {
    None,
    /// A PlayerData bool (the cook writes it for a `Remind` gated on a bool that is not an area's visited one).
    #[allow(dead_code)]
    Field(usize),
    /// An area's visited bool (title_card.rs index).
    Visited(u8),
    MetElderbug,
}
#[derive(Clone, Copy)]
pub struct Trigger {
    pub scene: usize,
    pub kind: u8,
    /// Its `Activated` slot (persist `Kind::Trigger`), or 255 when it keeps none.
    pub local: u8,
    pub bounds: [i32; 4],
    pub a: i32,
    pub b: i32,
    pub c: i32,
    /// Remind: inert once this holds. Respawn and ranges: none.
    pub gate: Gate,
}
pub struct BenchMarker {
    pub scene: usize,
    pub seat_x: i32,
    pub marker: [i32; 2],
}
/// A `Door Control` door's `Prompt Marker` (host/scene_triggers.py `door_markers`); its x lies inside the door's
/// own trigger, which is the door gate's bounds.
pub struct DoorMarker {
    pub scene: u8,
    /// Its `Prompt Name`, an index into `DOOR_LABELS`.
    pub label: u8,
    /// In eighths of a world unit (host/scene_triggers.py DOOR_EIGHTHS).
    pub marker: [i16; 2],
}
/// The doors' `Prompt Name`s (host/scene_triggers.py DOOR_LABELS).
pub const DOOR_LABELS: [&str; 3] = ["Enter", "Ascend", "Descend"];
/// A RestBench's `Detect Range`, its fade, and per member (`Light`, `Lit`) the gain of its cooked draw at load, away
/// (`Idle`) and close (`Close`).
pub struct BenchGlow {
    pub scene: usize,
    pub bounds: [i32; 4],
    pub fade_ticks: u16,
    pub gains: [[u8; 3]; GLOW_MEMBERS],
}
pub const GLOW_MEMBERS: usize = 2;
/// One card of the credits: the scene tick it starts lighting, is full, starts fading and is gone; its
/// lines (a small line over a name, or a name alone).
pub struct CreditCard {
    pub ticks: [u16; 4],
    pub lines: [&'static str; 2],
    pub count: u8,
}
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../data/scene_triggers.rs"));

const REMIND: u8 = 1;
const RESPAWN: u8 = 2;
const TURN: u8 = 3;
const CALL: u8 = 4;
const CROSSING: u8 = 5;
const LOOK: u8 = 6;
/// Remind flags (`c` low byte); the title wait in ticks is `c >> 8`.
const DWELL: i32 = 1;
const PERSIST: i32 = 2;
const HOLD_AFTER_TITLE: i32 = 4;
/// Respawn `c`: type in bit 0, flags from bit 1, region slot from bit 8.
const SINGLE_USE: i32 = 1;
const FACING_RIGHT: i32 = 2;
const AFTER_SHAMAN: i32 = 4;

const SEEN_FOCUS_TABLET: pd::Field = pd::find("seenFocusTablet");
const _: () = assert!(SEEN_FOCUS_TABLET < pd::COUNT);
// Merge the persistent Control sender at compile time, keeping a single guest loop.
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../data/control_reminder.rs"
));
const COUNT: usize = TRIGGERS.len() + CONTROL.len();
static ALL_TRIGGERS: [Trigger; COUNT] = {
    let mut rows = [Trigger {
        scene: 0,
        kind: 0,
        local: 255,
        bounds: [0; 4],
        a: 0,
        b: 0,
        c: 0,
        gate: Gate::None,
    }; COUNT];
    let mut i = 0;
    while i < TRIGGERS.len() {
        rows[i] = TRIGGERS[i];
        i += 1;
    }
    let mut j = 0;
    while j < CONTROL.len() {
        let t = CONTROL[j];
        let mut k = 0;
        while k < i {
            assert!(rows[k].scene != t.scene || rows[k].local != t.local);
            k += 1;
        }
        rows[i] = t;
        i += 1;
        j += 1;
    }
    rows
};
const _: () = assert!(COUNT <= 32);
const GLOWS: usize = BENCH_GLOWS.len();

/// One bench's `Detect Hero`: in `Close` or `Idle`, ticks into the state's ease and the gains it eases from.
#[derive(Clone, Copy)]
struct Glow {
    inside: bool,
    elapsed: u16,
    from: [u8; GLOW_MEMBERS],
}
const GLOW_IDLE: Glow = Glow {
    inside: false,
    elapsed: 0,
    from: [128; GLOW_MEMBERS],
};

struct State {
    scene: usize,
    /// Triggers the body was inside last tick, fired this visit, and gone inert this visit.
    inside: u32,
    fired: u32,
    inert: u32,
    /// Remind: ticks inside (dwell) or since entry (delay), per trigger.
    timer: [u16; COUNT],
    /// Town's title wait: ticks left before its reminder listens.
    hold: u16,
    /// The credits' scene tick, while they play.
    credits: Option<u16>,
    /// First of two adjacent room clips and the 60 Hz age since ENTER.
    crossing: Option<(u8, u8)>,
    previous_bits: u16,
    health: u16,
    /// The `Turn Range` NPC was speaking last tick.
    turn_spoke: bool,
    glows: [Glow; GLOWS],
}
/// host/npc_sources.py `TURN_SLOTS`, after the idle and the two talk slots.
const TURN_LEFT: u8 = 3;
const TURN_RIGHT: u8 = 4;
static mut STATE: State = State {
    scene: usize::MAX,
    inside: 0,
    fired: 0,
    inert: 0,
    timer: [0; COUNT],
    hold: 0,
    credits: None,
    crossing: None,
    previous_bits: 0,
    health: 0,
    turn_spoke: false,
    glows: [GLOW_IDLE; GLOWS],
};
fn state() -> &'static mut State {
    unsafe { &mut *(&raw mut STATE) }
}
#[no_mangle]
pub static mut HK_RESPAWN_TRIGGERS: u32 = 0;
#[no_mangle]
pub static mut HK_ELDERBUG_CALLS: u32 = 0;
#[no_mangle]
pub static mut HK_CREDITS_TICK: u32 = 0;
/// The first member's (`Light`'s) gain of the last bench glow the scene ticked, in the low byte; the times the Knight
/// came into a `Detect Range`, in the bits above (walk-bench-glow).
#[no_mangle]
pub static mut HK_BENCH_GLOW: u32 = 0;

/// A new session: the next tick starts its scene afresh.
pub fn reset() {
    state().scene = usize::MAX;
    state().credits = None;
}
/// The `Rest` marker of the bench whose seat is at `seat` in `scene`; over the seat when the cook has none.
pub fn bench_marker(scene: usize, seat: [i32; 2]) -> [i32; 2] {
    BENCH_MARKERS
        .iter()
        .find(|m| m.scene == scene && m.seat_x == seat[0])
        .map_or([seat[0], seat[1] + (3 << 16)], |m| m.marker)
}

/// The `DOOR_MARKERS` row of the door gate whose trigger spans `bounds` in `scene`. None for a door the source raises
/// no prompt over (no `Prompt Name`, or none cooked). Out of line and a plain loop: as an iterator chain over the
/// table it unrolled to 1.4 KB of resident code.
#[inline(never)]
#[cfg_attr(target_arch = "mips", optimize(size))]
pub fn door_marker(scene: usize, bounds: [i32; 4]) -> Option<u8> {
    let mut i = 0;
    while i < DOOR_MARKERS.len() {
        let m = &DOOR_MARKERS[i];
        let x = i32::from(m.marker[0]) << 13;
        if usize::from(m.scene) == scene && bounds[0] <= x && x <= bounds[2] {
            return Some(i as u8);
        }
        i += 1;
    }
    None
}
/// Row `i`'s marker point and label.
pub fn door_prompt(i: u8) -> ([i32; 2], &'static str) {
    let m = &DOOR_MARKERS[usize::from(i) % DOOR_MARKERS.len()];
    ([i32::from(m.marker[0]) << 13, i32::from(m.marker[1]) << 13], DOOR_LABELS[usize::from(m.label) % DOOR_LABELS.len()])
}
const _: () = assert!(DOOR_MARKERS.len() <= 256);

fn visited(title: u8) -> bool {
    persist::get(Kind::Visited, title as usize, 0).is_some()
}
fn gate_holds(gate: Gate) -> bool {
    match gate {
        Gate::None => false,
        Gate::Field(field) => pd::store().flag(field),
        Gate::Visited(title) => visited(title),
        Gate::MetElderbug => unsafe { crate::dialogue::HK_MET_ELDERBUG != 0 },
    }
}
fn activated(t: &Trigger) -> bool {
    t.local != 0xFF && persist::get(Kind::Trigger, t.scene, t.local as usize).is_some()
}
fn activate(t: &Trigger) {
    if t.local != 0xFF {
        persist::set(Kind::Trigger, t.scene, t.local as usize, 1);
    }
}

pub struct Inputs {
    pub scene: usize,
    pub body: [i32; 4],
    pub hero_x: i32,
    pub bits: u16,
    pub dismiss_look_down: bool,
    pub paused: bool,
    /// A conversation or a tablet is open.
    pub panel: bool,
    /// The Knight is in Spell Control's `Focus` (the drain).
    pub focusing: bool,
    pub health: u16,
    pub max_health: u16,
    pub soul: u16,
    pub focus_cost: u16,
    /// The NPC in conversation (dialogue.rs `npc_speaking`).
    pub speaking: Option<u32>,
}
/// A respawn trigger moved the death respawn: the point, facing, region slot, and whether he wakes on the
/// ground (type 0) rather than on the bench there.
pub struct Respawn {
    pub at: [i32; 2],
    pub facing: i32,
    pub region: usize,
    pub ground: bool,
}

/// The animation has no control lock. Its long tail only turns off the
/// already silent grass AudioSource. Hornet is outside the room at tick 150.
pub fn crossing(scene: usize) -> Option<(u8, u8)> {
    let s = state();
    if s.scene == scene { s.crossing } else { None }
}

fn tick_crossing(s: &mut State, t: &Trigger, entered: bool) {
    use crate::scene_sfx as sound;
    let age = match s.crossing {
        None => {
            if !entered || activated(t) || gate_holds(t.gate) {
                return;
            }
            activate(t);
            0
        }
        Some((_, 150)) => {
            s.crossing = None;
            return;
        }
        Some((_, tick)) => tick + 1,
    };
    s.crossing = Some((t.a as u8, age));
    // Audio children are stationary, independent of the animated sprite.
    let at = [4693688, 813957];
    match age {
        2 => {
            crate::fx::raise(t.scene, crate::fx::CROSSING_GRASS, [0, 0]);
            sound::play_at(sound::GRASS_CUT_2, [4747428, 1249772]);
        }
        30 => {
            crate::fx::raise(t.scene, crate::fx::CROSSING_DUST, [0, 0]);
            sound::play_at(sound::HORNET_LAND, at);
        }
        60 => {
            sound::play_at(sound::HORNET_NEEDLE_THROW, at);
            sound::play_at(sound::HORNET_YELL_03, at);
        }
        86 => sound::play_at(sound::HORNET_DASH, at),
        _ => {}
    }
}

/// One simulation tick.
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
pub fn tick(i: &Inputs) -> Option<Respawn> {
    let s = state();
    if s.scene != i.scene {
        // `LEVEL LOADED`: the display goes back to Idle and every FSM starts over.
        crate::reminder::reset();
        crate::hud_msg::tick(true);
        *s = State {
            scene: i.scene,
            inside: 0,
            fired: 0,
            inert: 0,
            timer: [0; COUNT],
            hold: 0,
            credits: None,
            crossing: None,
            previous_bits: i.bits,
            health: i.health,
            turn_spoke: false,
            glows: [GLOW_IDLE; GLOWS],
        };
        // `Init` finds the members and goes to `Idle`, which eases them from their material's colour to away.
        for (glow, spec) in s.glows.iter_mut().zip(BENCH_GLOWS.iter()) {
            glow.from = spec.gains.map(|g| g[0]);
        }
        // OpeningGameplayCredits.Start: once a save, as the scene starts.
        if i.scene == CREDITS_SCENE && !pd::store().flag(pd::OPENING_CREDITS_PLAYED) {
            pd::store().put(pd::OPENING_CREDITS_PLAYED, true);
            s.credits = Some(0);
        }
    }
    if i.paused {
        return None;
    }
    let pressed = i.bits & !s.previous_bits;
    s.previous_bits = i.bits;
    if let Some(age) = s.credits {
        let last = CREDIT_CARDS.last().map_or(0, |c| c.ticks[3]);
        s.credits = (age < last).then_some(age + 1);
        unsafe { HK_CREDITS_TICK = u32::from(age) };
    }
    crate::hud_msg::tick(false);
    crate::reminder::tick(&crate::reminder::Inputs {
        attack_pressed: pressed & crate::input::bind::ATTACK != 0,
        hero_x: i.hero_x,
        focusing: i.focusing,
        looking_down: i.dismiss_look_down,
        panel: i.panel,
    });
    // Knight Damage `Check Focus Prompt`: the first hurt that leaves him short of masks, alive, with the
    // SOUL to focus and the Focus tablet read.
    if i.health < s.health
        && i.health > 0
        && i.health < i.max_health
        && i.soul >= i.focus_cost
        && !pd::store().flag(pd::PROMPT_FOCUS)
        && pd::store().flag(SEEN_FOCUS_TABLET)
    {
        pd::store().put(pd::PROMPT_FOCUS, true);
        crate::reminder::show(crate::reminder::FOCUS);
    }
    s.health = i.health;
    // Town's interact reminder is `Inert` while an area title is up and listens again `c >> 8` ticks after.
    if crate::title_card::up() {
        s.hold = u16::MAX;
    } else if s.hold == u16::MAX {
        s.hold = ALL_TRIGGERS
            .iter()
            .find(|t| t.scene == i.scene && t.kind == REMIND && t.c & HOLD_AFTER_TITLE != 0)
            .map_or(0, |t| (t.c >> 8) as u16);
    } else {
        s.hold = s.hold.saturating_sub(1);
    }
    let body = i.body;
    // `Detect Hero`: `Close` on ENTER, `Idle` on EXIT, each easing every member from where it is to its own target.
    for (n, spec) in BENCH_GLOWS.iter().enumerate() {
        if spec.scene != i.scene {
            continue;
        }
        let b = spec.bounds;
        let inside = b[0] <= body[2] && b[2] >= body[0] && b[1] <= body[3] && b[3] >= body[1];
        let glow = &mut s.glows[n];
        let mut enters = unsafe { HK_BENCH_GLOW } >> 8;
        if inside != glow.inside {
            glow.from = core::array::from_fn(|m| glow_gain(glow, spec, m));
            glow.inside = inside;
            glow.elapsed = 0;
            enters += u32::from(inside);
        } else {
            glow.elapsed = glow.elapsed.saturating_add(1).min(spec.fade_ticks);
        }
        unsafe { HK_BENCH_GLOW = enters << 8 | u32::from(glow_gain(glow, spec, 0)) };
    }
    let mut respawn = None;
    for (n, t) in ALL_TRIGGERS.iter().enumerate() {
        if t.scene != i.scene {
            continue;
        }
        // Level76:14134 enables the BoneBench trigger only after the
        // Shaman's exit conversation. Do not consume the original entry.
        if t.kind == RESPAWN && t.c & (AFTER_SHAMAN << 1) != 0 && pd::store().get(pd::SHAMAN) <= 5 {
            continue;
        }
        let bit = 1u32 << n;
        let b = t.bounds;
        let inside = b[0] <= body[2] && b[2] >= body[0] && b[1] <= body[3] && b[3] >= body[1];
        let entered = inside && s.inside & bit == 0;
        let left = !inside && s.inside & bit != 0;
        s.inside = if inside { s.inside | bit } else { s.inside & !bit };
        if s.inert & bit != 0 {
            continue;
        }
        match t.kind {
            CROSSING => tick_crossing(s, t, entered),
            REMIND => {
                if s.fired & bit != 0 || (s.timer[n] == 0 && activated(t)) || gate_holds(t.gate) {
                    s.inert |= bit;
                    continue;
                }
                if t.c & HOLD_AFTER_TITLE != 0 && s.hold != 0 {
                    continue;
                }
                let due = if t.c & DWELL != 0 {
                    // `Check`: inside for the wait; leaving goes back to `Idle`.
                    s.timer[n] = if inside { s.timer[n].saturating_add(1) } else { 0 };
                    s.timer[n] > t.b as u16
                } else if s.timer[n] > 0 || entered {
                    // Send sets Activated on entry. The delayed HUD event survives leaving
                    // the box, but changing scene cancels it without rearming the trigger.
                    if s.timer[n] == 0 && t.c & PERSIST != 0 {
                        activate(t);
                    }
                    s.timer[n] = s.timer[n].saturating_add(1);
                    s.timer[n] > t.b as u16
                } else {
                    false
                };
                if due {
                    s.fired |= bit;
                    crate::reminder::show(t.a as u8);
                    if t.c & (DWELL | PERSIST) == (DWELL | PERSIST) {
                        activate(t);
                    }
                }
            }
            RESPAWN => {
                let flags = t.c >> 1 & 0x7F;
                if !entered || (flags & SINGLE_USE != 0 && activated(t)) {
                    continue;
                }
                if flags & SINGLE_USE != 0 {
                    activate(t);
                }
                unsafe { HK_RESPAWN_TRIGGERS += 1 };
                respawn = Some(Respawn {
                    at: [t.a, t.b],
                    facing: if flags & FACING_RIGHT != 0 { 1 } else { -1 },
                    region: (t.c >> 8) as usize,
                    ground: t.c & 1 == 0,
                });
            }
            TURN => {
                // `In` plays `Turn Left` as the Knight comes in, `Out` `Turn Right` as he leaves. Conversation Control
                // takes the clip while he speaks, and as the talk ends `Check Direction 2` faces him to the Knight:
                // `Face Right` plays `Idle`, `Face Left` `Turn Left` from frame 4, its loop section.
                let speaking = i.speaking == Some(t.a as u32);
                let pose = if entered {
                    Some((TURN_LEFT, false))
                } else if left {
                    Some((TURN_RIGHT, false))
                } else if s.turn_spoke && !speaking {
                    Some(if i.hero_x >= t.b { (0, false) } else { (TURN_LEFT, true) })
                } else {
                    None
                };
                s.turn_spoke = speaking;
                if let Some((slot, held)) = pose {
                    crate::npc_pose::play(t.a as u32, slot, held);
                }
                // `First Call?`: once a save, unless he has been below already.
                if entered
                    && !pd::store().flag(pd::ELDERBUG_FIRST_CALL)
                    && !visited(crate::title_card::CROSSROADS)
                {
                    pd::store().put(pd::ELDERBUG_FIRST_CALL, true);
                    voice(crate::scene_sfx::ELDERBUG_FIRST_CALL);
                }
            }
            CALL => {
                // `Init`: cancelled for good once he was walked past (`elderbug` > 1), is met (`metElderbug`), or the
                // Knight has been below (`visitedCrossroads`). Without the met test every Town load after meeting him
                // replayed the walk-past voice as the Knight came into range (source level7 Call Range `Init`).
                let cancelled = pd::store().get(pd::ELDERBUG) > 1
                    || gate_holds(Gate::MetElderbug)
                    || visited(crate::title_card::CROSSROADS);
                if cancelled {
                    s.inert |= bit;
                } else if entered {
                    voice(crate::scene_sfx::ELDERBUG_SAD);
                    pd::store().set(pd::ELDERBUG, 1);
                    unsafe { HK_ELDERBUG_CALLS += 1 };
                    if gate_holds(Gate::MetElderbug) {
                        s.inert |= bit;
                    } else {
                        crate::npc_pose::play_role(t.a as u32, crate::npc_pose::REACH);
                    }
                } else if left {
                    // `Out`: met while he stood inside, the range is done.
                    if gate_holds(Gate::MetElderbug) {
                        s.inert |= bit;
                    } else {
                        crate::npc_pose::play_role(t.a as u32, crate::npc_pose::REACH_END);
                    }
                }
            }
            // Iselda's `Look Region`: `In` and `Out` play her two turn slots.
            LOOK if entered => crate::npc_pose::play(t.a as u32, TURN_LEFT, false),
            LOOK if left => crate::npc_pose::play(t.a as u32, TURN_RIGHT, false),
            _ => {}
        }
    }
    respawn
}
/// Member `m`'s gain now: linear from where its ease started to its state's target.
fn glow_gain(glow: &Glow, spec: &BenchGlow, m: usize) -> u8 {
    let from = i32::from(glow.from[m]);
    let to = i32::from(spec.gains[m][if glow.inside { 2 } else { 1 }]);
    (from + (to - from) * i32::from(glow.elapsed) / i32::from(spec.fade_ticks)) as u8
}
/// Every bench glow member the drawn view (catalogue `slot`) draws, at its gain, after its visibility reset.
pub fn apply_glows(slot: usize) {
    let s = state();
    let slot = slot as u16;
    let first = GLOW_DRAWS.partition_point(|&(row, ..)| row < slot);
    for &(_, glow, member, draw) in GLOW_DRAWS[first..].iter().take_while(|&&(row, ..)| row == slot) {
        let spec = &BENCH_GLOWS[glow as usize];
        // Before its scene's first tick the member stands as the scene loads it.
        let gain = if spec.scene == s.scene {
            glow_gain(&s.glows[glow as usize], spec, member as usize)
        } else {
            spec.gains[member as usize][0]
        };
        crate::render::set_gain(draw as usize, gain);
    }
}
fn voice(event: crate::scene_sfx::Sfx) {
    if crate::scene_sfx::resident(event) {
        crate::scene_sfx::play(event);
    }
}

/// The credits over the first King's Pass for this frame, after the rest of the panel: left aligned at
/// the lower right, a small line over a name, faded in and out as the animator's `m_fontColor.a` curves.
#[inline(never)]
pub fn prepare(paused: bool) {
    let Some(age) = state().credits else { return };
    if paused {
        return;
    }
    for card in CREDIT_CARDS.iter() {
        let [lit, full, fade, gone] = card.ticks;
        if age < lit || age >= gone {
            continue;
        }
        let ramp =
            |from: u16, to: u16| ((age - from) as u32 * 128 / u32::from((to - from).max(1))) as u8;
        let gain = if age < full {
            ramp(lit, full)
        } else if age < fade {
            128
        } else {
            128 - ramp(fade, gone)
        };
        if card.count == 2 {
            crate::dialogue::hud_text(CREDITS_X, 165, card.lines[0], gain);
            crate::dialogue::hud_text(CREDITS_X, 177, card.lines[1], gain);
        } else {
            crate::dialogue::hud_text(CREDITS_X, 173, card.lines[0], gain);
        }
    }
}
/// The panes' left edge as hkref frames of the first King's Pass place them.
const CREDITS_X: i16 = 201;
