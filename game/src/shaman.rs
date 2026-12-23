//! The Snail Shaman and Vengeful Spirit, earned in play (host/shaman.py reads
//! and asserts the FSMs this follows).
//!
//! PlayerData `shaman` is 0..6 (player_data's field) and `fireballLevel` is
//! `persist`'s own level. 4 and 5 come from an Elder Baldur's death
//! (blocker_terrain.rs `shaman_update`); then `Shaman Killed Blocker` stands
//! behind the Bone Gate, and talking to him opens it (its bit is a link,
//! host/world_links.py, set through `world::State::open_scripted_gate`) and
//! moves `shaman` to 6, which removes him on reentry. The Shaman's frames and the spell's orb are in the
//! quick map's texture page (host/game_map.py packs them, with their two
//! palettes in the page's last row), streamed before the title with the map:
//! no linked RAM, no animation slot.
//!
//! The pickup is the source's sequence cut to what the port can show: the
//! orb goes, the Knight is held through the charge, rumble and fall. After the
//! landing clip the screen goes black, and on black the Knight is moved to
//! where he wakes with 100 SOUL. Two seconds later the spell and the two
//! respawn points are set in memory. The get-item message waits for a fresh
//! press. Fade Back takes 3.5 s including 3 s of easing. A direction (except
//! Down), jump or attack then starts Prostrate Rise, which owns the controls
//! until its 21 frames finish.
//! The Knight uses all five Collect Magical clips, including the two
//! separate partial loops. Pickup motes reuse the resident hit light. Conversation frames use
//! the first Mound view's resident atlas rather than map space.
use crate::persist;
#[path = "shaman_orbs.rs"]
mod orbs;
#[cfg(not(test))]
pub use orbs::sparks::ATLAS as SPARKS;
pub use crate::shade::Clip;
/// One frame in the map page: its texels, palette (index into
/// `game_map::MAP_CLUT_XY`) and world box around the placement, Q16.
pub struct MapFrame {
    pub u: u16,
    pub v: u16,
    pub w: u16,
    pub h: u16,
    pub clut: usize,
    pub bounds: [i32; 4],
}
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../data/shaman.rs"));
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../data/shaman_art.rs"
));

const UP: u16 = 0x10;
const RIGHT: u16 = 0x20;
const DOWN: u16 = 0x40;
const LEFT: u16 = 0x80;
const CROSS: u16 = 0x4000;
const CIRCLE: u16 = 0x2000;
const SQUARE: u16 = 0x8000;
#[path = "page_buttons.rs"]
mod page_buttons;
#[path = "get_item_timing.rs"]
mod timing;
const ACTIONS: u16 = UP | DOWN | page_buttons::CONTINUE;
/// PlayerData `shaman`.
pub fn state(pd: &impl Player) -> u8 {
    pd.shaman()
}
fn set_state(pd: &mut impl Player, value: u8) {
    pd.set_shaman(value);
}

/// Tick lengths at 60 Hz, from the FSM waits.
pub const SUMMON_TICKS: u16 = 180; // Summon Anim: Wait 3
pub const APPEAR_TICKS: u16 = 60; // Spell Appear: Wait 1
pub const ABSORB_TICKS: u16 = 300; // Get Fireball: Start 3 + Rumble 2
const GET_TICKS: u16 = 9 * 60 / 12; // Collect Magical 3
const LAND_TICKS: u16 = 2 * 60 / 12; // Collect Magical Land
pub const BLACK_TICKS: u16 = 120; // Check Fall: Black, Wait 2
pub const FADE_TICKS: u16 = 180; // Fade Back: EaseColor 3
const WAIT_FOR_INPUT_TICKS: u16 = 210; // Fade Back: Wait 3.5 runs alongside EaseColor
const GET_UP_TICKS: u16 = 21 * 60 / 12; // resources.assets:20600 Prostrate Rise

#[cfg(not(test))]
use crate::PARAMS;
#[cfg(test)]
mod hero {
    include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../data/params.rs"));
}
#[cfg(test)]
use hero::PARAMS;

// Child y=0.77 plus level76:9310 offset −0.5078125, half-height 0.76.
const CUTSCENE_BOTTOM: i32 = -32625;
const FLOOR_Y: i32 = 7 << 16;

/// The pickup positions Fireball Getter at the hero, then releases its own
/// Knight at the end of Collect Magical 3. Over the whole orb trigger the
/// only layer-8 support is the flat y=7 floor. See test_spell_fall_source.
fn spell_fall_ticks(body_top: i32) -> u16 {
    let mut gap = (body_top - PARAMS.top + CUTSCENE_BOTTOM - FLOOR_Y) * 1000;
    // Fixed 50 Hz semi-implicit gravity, 60 × 0.75 / 50² = 0.018
    // units per step squared. Use thousandths of Q16 to avoid drift.
    let (mut drop, mut steps) = (0, 0);
    while gap > 0 {
        drop += 18 << 16;
        gap -= drop;
        steps += 1;
    }
    (steps * 6 + 2) / 5 // nearest 60 Hz tick
}

/// Which of the Mound's three Shamans stands (each `Check Active`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Who {
    /// `Shaman Meeting`, before the spell.
    Meeting,
    /// `Shaman Trapped`, behind the gate from the spell until `shaman` reaches 4.
    Trapped,
    /// `Shaman Killed Blocker`, behind the gate while `shaman` is 4 or 5.
    Killed,
}
impl Who {
    pub fn at(self) -> [i32; 2] {
        match self {
            Self::Meeting => MEETING_AT,
            Self::Trapped => TRAPPED_AT,
            Self::Killed => KILLED_AT,
        }
    }
}

pub trait Player {
    fn fireball(&self) -> u8;
    fn set_fireball(&mut self, level: u8);
    fn shaman(&self) -> u8;
    fn set_shaman(&mut self, value: u8);
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Talk {
    Meet,
    Summoned1,
    Summoned2,
    Trapped1,
    Trapped2,
    KilledBlocker1,
    KilledBlocker2,
    OpenGate,
    OpenedGate,
}
impl Talk {
    fn speaker(self) -> Who {
        match self {
            Talk::Meet | Talk::Summoned1 | Talk::Summoned2 => Who::Meeting,
            Talk::Trapped1 | Talk::Trapped2 => Who::Trapped,
            Talk::KilledBlocker1 | Talk::KilledBlocker2 | Talk::OpenGate | Talk::OpenedGate => Who::Killed,
        }
    }
    pub fn pages(self) -> &'static [&'static [&'static str]] {
        match self {
            Talk::Meet => MEET,
            Talk::Summoned1 => SUMMONED1,
            Talk::Summoned2 => SUMMONED2,
            Talk::Trapped1 => TRAPPED1,
            Talk::Trapped2 => TRAPPED2,
            Talk::KilledBlocker1 => KILLEDBLOCKER1,
            Talk::KilledBlocker2 => KILLEDBLOCKER2,
            Talk::OpenGate => OPENGATE,
            Talk::OpenedGate => OPENEDGATE,
        }
    }
    /// What the box going down leads to, however it is closed: `Meet` the summon, a Killed Blocker line `Open gate`.
    fn after(self) -> Option<Phase> {
        match self {
            Talk::Meet => Some(Phase::Summon(0)),
            Talk::KilledBlocker1 | Talk::KilledBlocker2 => Some(Phase::Gate(0)),
            _ => None,
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Phase {
    Talk(Talk, usize),
    Summon(u16),
    Appear(u16),
    Absorb(u16),
    Black(u16),
    Message(u16),
    Closing(u16),
    Fade(u16),
    Prostrate,
    GetUp(u16),
    /// `Open gate`: OPEN sent to the Bone Gate, then `GATE_TICKS` before `Open Gate Dial`.
    Gate(u16),
}
#[derive(Default, Debug, PartialEq, Eq)]
pub struct Event {
    pub opened: bool,
    pub summon: bool,
    pub orb_taken: bool,
    pub big_shake: bool,
    pub land: bool,
    pub wake: bool,
    pub set_respawns: bool,
    pub risen: bool,
    /// `Open gate` sent the Bone Gate its OPEN this tick.
    pub open_gate: bool,
}

pub struct Shaman {
    pub phase: Option<Phase>,
    pub prompt: Option<Who>,
    scene: usize,
    orb: bool,
    black_at: u16,
    previous: u16,
    release: bool,
    listen_pause: [u8; 3],
    cast_pause: u8,
    /// Check Proximity walks out on the same side npc_control latched.
    hero_on_right: bool,
    /// Time since an exchange began or its final page closed. This clock
    /// advances on simulation ticks only, independent of text page age.
    speech: u16,
    /// `Shaman Killed Blocker` has stood this visit: his `Check Active` does not run again before the next entry,
    /// so he stays after his own `Open Gate Dial` sets 6, and a talk then says `Opened`.
    killed_here: bool,
}
impl Shaman {
    /// The Hero LookUp action appears only in these level76 conversations
    /// (14121 and 14220). In particular Open Gate Dial is not Opened.
    pub fn hero_look(&self) -> bool {
        matches!(
            self.phase,
            Some(Phase::Talk(Talk::Meet | Talk::Summoned1 | Talk::Summoned2 | Talk::OpenedGate, _))
        )
    }
    /// Turn Hero? sends LOOK END only if already facing left. The summon
    /// locks movement, so idle alone cannot start LookUpEnd on this tick.
    pub fn hero_look_end(&self) -> bool {
        self.hero_on_right && self.phase == Some(Phase::Summon(0))
    }
    /// TurnToIdle starts with the two Turn cels at 12 fps, not the
    /// approach clip's 20. On the right the hero uses LookUpEnd instead.
    pub fn turn_age(&self) -> Option<u32> {
        match self.phase {
            Some(Phase::Summon(t)) if !self.hero_on_right && t < 10 => Some(if t < 5 { 0 } else { 3 }),
            _ => None,
        }
    }
    /// 2080 is placed at scale X -1 with Turns To Speak off. 1835 and
    /// 2861 turn back at Summon and Convo End respectively.
    pub fn mirrored(&self, who: Who) -> bool {
        who == Who::Trapped
            || (self.hero_on_right && matches!(self.phase, Some(Phase::Talk(..) | Phase::Gate(_))))
    }
    pub const fn new() -> Self {
        Self {
            phase: None,
            prompt: None,
            scene: usize::MAX,
            orb: false,
            black_at: 0,
            previous: 0,
            release: false,
            listen_pause: [0; 3],
            cast_pause: 0,
            hero_on_right: false,
            speech: u16::MAX,
            killed_here: false,
        }
    }
    /// Who stands this tick: `standing`, and the Killed Blocker one at 6 for the rest of a visit he stood in.
    pub fn present(&self, pd: &impl Player) -> Option<Who> {
        match Self::standing(pd) {
            None if self.killed_here && state(pd) == 6 => Some(Who::Killed),
            who => who,
        }
    }
    pub fn open(&self) -> bool {
        self.phase.is_some()
    }
    pub fn consumes_actions(&self) -> bool {
        self.open() || self.release
    }
    pub fn prevents_cast(&self) -> bool {
        self.cast_pause != 0
    }
    // level76:14119,14151,14223 npc_control. Convo End (also reached
    // via HERO DAMAGED) returns control. Only this speaker waits 0.5 s,
    // while PreventCastByDialogueEnd lasts 0.3 s including this tick.
    fn regain_control(&mut self, who: Who) {
        self.listen_pause[who as usize] = 31;
        self.cast_pause = 18;
    }
    pub fn orb(&self) -> bool {
        self.orb
    }
    pub fn rumbling(&self) -> bool {
        matches!(self.phase, Some(Phase::Absorb(t)) if (180..ABSORB_TICKS).contains(&t))
    }
    /// Vengeful Spirit's Get relinquishes control, zeros motion and
    /// disables gravity on the real hero while the cutscene actor falls.
    pub fn hold_hero(&self, p: &mut hk_sim::Player, jump: bool) -> bool {
        if !matches!(self.phase, Some(Phase::Absorb(_) | Phase::Black(0))) {
            return false;
        }
        p.vy = 0;
        p.jumping = false;
        p.was_jump = jump;
        p.jump_queuing = false;
        p.double_jumping = false;
        p.dash_left = 0;
        p.wall_locked = false;
        p.wall_sliding = false;
        true
    }
    /// Collect Magical slots in the first Mound view. The Get Fireball
    /// child starts 0.77 above its parent. Its own collider contacts the
    /// floor 0.5078125 + 0.76 below that centre. The real body never falls.
    pub fn spell_pose(&self, y: i32) -> Option<(usize, u32, i32)> {
        let Some(Phase::Absorb(t)) = self.phase else { return None };
        let land = self.black_at - LAND_TICKS;
        if t >= land {
            return Some((4, u32::from(t - land), FLOOR_Y + 83087));
        }
        let start = ABSORB_TICKS + GET_TICKS;
        let top = y + 50463;
        if t < 180 {
            return Some((0, u32::from(t), top));
        }
        if t < ABSORB_TICKS {
            return Some((1, u32::from(t - 180), top));
        }
        if t < start {
            return Some((2, u32::from(t - ABSORB_TICKS), top));
        }
        // Accumulated distance at the nearest 50 Hz physics sample.
        let age = t - start;
        let n = (i32::from(age) * 5 + 3) / 6;
        let drop = (n * (n + 1) * (9 << 16) + 500) / 1000;
        Some((3, u32::from(age), top - drop))
    }
    /// Which Shaman stands in the Mound: the Meeting one before the spell, the
    /// Trapped one after it until `shaman` reaches 4, the Killed Blocker one at 4
    /// and 5, none from 6 (each one's `Check Active`).
    pub fn standing(pd: &impl Player) -> Option<Who> {
        if pd.fireball() == 0 {
            Some(Who::Meeting)
        } else {
            match state(pd) {
                0..=3 => Some(Who::Trapped),
                4 | 5 => Some(Who::Killed),
                _ => None,
            }
        }
    }
    /// Sample the controller while paused without running the orb or the NPC clocks.
    pub fn paused(&mut self, bits: u16) {
        self.previous = bits;
        if bits & ACTIONS == 0 {
            self.release = false;
        }
        self.prompt = None;
    }
    /// Outside the Mound only the hero's cast lock travels to the next room.
    pub fn idle(&mut self, scene: usize, bits: u16) {
        self.paused(bits);
        self.cast_pause = self.cast_pause.saturating_sub(1);
        if scene != self.scene {
            self.scene = scene;
            self.phase = None;
            self.orb = false;
            self.killed_here = false;
            self.listen_pause = [0; 3];
        }
    }
    pub fn cancel(&mut self) {
        // A hit only closes a conversation; the pickup has taken control.
        if let Some(Phase::Talk(talk, _)) = self.phase {
            self.regain_control(talk.speaker());
            self.phase = None;
            self.speech = 0;
        }
        self.prompt = None;
        self.release = self.previous & ACTIONS != 0;
    }
    /// ReadyForRespawn reloads the entire scene even if the death was in
    /// the Mound itself. Keep the sampled pad but discard this visit's FSMs.
    pub fn reload_scene(&mut self) {
        *self = Self { previous: self.previous, ..Self::new() };
    }
    /// One tick. `body` is the hero box, `eligible` whether he could talk.
    pub fn step(
        &mut self,
        pd: &mut impl Player,
        scene: usize,
        body: [i32; 4],
        eligible: bool,
        bits: u16,
        continue_page: impl FnOnce(&[&str]) -> bool,
    ) -> Event {
        let pressed = bits & !self.previous;
        self.previous = bits;
        if bits & ACTIONS == 0 {
            self.release = false;
        }
        let mut event = Event::default();
        self.cast_pause = self.cast_pause.saturating_sub(1);
        for pause in &mut self.listen_pause {
            *pause = pause.saturating_sub(1);
        }
        if scene != self.scene {
            self.scene = scene;
            self.listen_pause = [0; 3];
            self.phase = None;
            self.speech = u16::MAX;
            self.killed_here = false;
            // Check Summoned, on the Mound's entry.
            if scene == SHAMAN_SCENE && pd.fireball() == 0 {
                let s = state(pd);
                if s == 1 {
                    set_state(pd, 2);
                }
                self.orb = s == 1 || s == 2;
            } else {
                self.orb = false;
            }
        }
        if scene != SHAMAN_SCENE {
            self.prompt = None;
            return event;
        }
        // His `Check Active` also runs on UPDATE SHAMAN, which a Baldur's death in the room broadcasts.
        self.killed_here |= Self::standing(pd) == Some(Who::Killed);
        // After both introductions, each additional 380 ticks spans
        // exactly four standing or nineteen sitting loops.
        self.speech = if self.speech == 511 { 132 } else { self.speech.saturating_add(1) };
        let overlaps =
            |r: [i32; 4]| r[0] <= body[2] && r[2] >= body[0] && r[1] <= body[3] && r[3] >= body[1];
        match self.phase {
            None => {
                self.prompt = None;
                // The orb's own trigger takes the hero whatever he is doing.
                if self.orb && pd.fireball() == 0 && overlaps(ORB_TRIGGER) {
                    self.orb = false;
                    self.black_at = ABSORB_TICKS + GET_TICKS + spell_fall_ticks(body[3]) + LAND_TICKS;
                    self.phase = Some(Phase::Absorb(0));
                    event.orb_taken = true;
                    return event;
                }
                let Some(who) = self.present(pd) else {
                    return event;
                };
                let trigger = match who {
                    Who::Meeting => MEETING_TRIGGER,
                    Who::Trapped => TRAPPED_TRIGGER,
                    // Open Gate Dial resizes only the width, leaving the
                    // initial talk reachable from behind the gate.
                    Who::Killed if state(pd) == 6 => [
                        KILLED_AT[0] - (3 << 16),
                        KILLED_TRIGGER[1],
                        KILLED_AT[0] + (3 << 16),
                        KILLED_TRIGGER[3],
                    ],
                    Who::Killed => KILLED_TRIGGER,
                };
                if eligible && !self.release && self.listen_pause[who as usize] == 0 && overlaps(trigger) {
                    self.prompt = Some(who);
                    if pressed & (UP | DOWN) != 0 {
                        event.opened = true;
                        self.prompt = None;
                        let talk = match who {
                            Who::Trapped => {
                                if state(pd) < 3 {
                                    set_state(pd, 3);
                                    Talk::Trapped1
                                } else {
                                    Talk::Trapped2
                                }
                            }
                            Who::Meeting => match state(pd) {
                                0 => Talk::Meet,
                                1 => Talk::Summoned1,
                                _ => Talk::Summoned2,
                            },
                            // `Convo Choice`: 4 is `Killed Blocker 1`, 5 `Killed Blocker 2`, 6 `Opened`.
                            Who::Killed => match state(pd) {
                                4 => Talk::KilledBlocker1,
                                5 => Talk::KilledBlocker2,
                                _ => Talk::OpenedGate,
                            },
                        };
                        self.hero_on_right = body[0] + body[2] > 2 * who.at()[0];
                        self.speech = 0;
                        self.phase = Some(Phase::Talk(talk, 0));
                    }
                }
            }
            Some(Phase::Talk(talk, page)) => {
                // Early presses speed up the typewriter. Only CONVO_FINISH
                // on the last complete page may summon or send OPEN.
                if pressed & page_buttons::CONTINUE != 0 && continue_page(talk.pages()[page]) {
                    self.phase = if page + 1 < talk.pages().len() {
                        Some(Phase::Talk(talk, page + 1))
                    } else {
                        self.speech = 0;
                        talk.after()
                    };
                    if self.phase.is_none() {
                        self.regain_control(talk.speaker());
                        self.release = true;
                    }
                }
                // `Open gate`: FindGameObject("Bone Gate"), OPEN to it, then its wait.
                event.open_gate = self.phase == Some(Phase::Gate(0));
                event.summon = self.phase == Some(Phase::Summon(0));
            }
            Some(Phase::Gate(t)) => {
                self.phase = Some(if t + 1 >= GATE_TICKS {
                    // `Open Gate Dial`: shaman 6 and SHAMAN_OPEN_GATE; the FSM ends after it.
                    set_state(pd, 6);
                    self.speech = 0;
                    Phase::Talk(Talk::OpenGate, 0)
                } else {
                    Phase::Gate(t + 1)
                });
            }
            Some(Phase::Summon(t)) => {
                self.phase = Some(if t + 1 >= SUMMON_TICKS {
                    // Spell Appear: BigShake, shaman 1, the orb.
                    set_state(pd, 1);
                    self.orb = true;
                    event.big_shake = true;
                    Phase::Appear(0)
                } else {
                    Phase::Summon(t + 1)
                });
            }
            Some(Phase::Appear(t)) => {
                self.phase = if t + 1 >= APPEAR_TICKS {
                    self.regain_control(Who::Meeting);
                    None
                } else {
                    Some(Phase::Appear(t + 1))
                };
            }
            Some(Phase::Absorb(t)) => {
                event.big_shake = t + 1 == ABSORB_TICKS;
                event.land = t + 1 + LAND_TICKS == self.black_at;
                self.phase = Some(if t + 1 >= self.black_at {
                    Phase::Black(0)
                } else {
                    Phase::Absorb(t + 1)
                });
            }
            Some(Phase::Black(t)) => {
                // Black grants SOUL immediately. Set Respawns follows its two-second wait.
                event.wake = t == 0;
                self.phase = Some(if t + 1 >= BLACK_TICKS {
                    pd.set_fireball(1);
                    event.set_respawns = true;
                    Phase::Message(timing::UNTIL_DETECT)
                } else {
                    Phase::Black(t + 1)
                });
            }
            Some(Phase::Message(wait)) => {
                // Check Fall spawns UI Msg Get Item and awaits GET ITEM MSG END.
                let left = wait.saturating_sub(1);
                self.phase = Some(if left == 0 && pressed & (CROSS | CIRCLE | SQUARE) != 0 {
                    Phase::Closing(timing::DOWN_TICKS)
                } else {
                    Phase::Message(left)
                });
            }
            Some(Phase::Closing(wait)) => {
                self.phase = Some(if wait <= 1 {
                    Phase::Fade(0)
                } else {
                    Phase::Closing(wait - 1)
                });
            }
            Some(Phase::Fade(t)) => {
                self.phase = Some(if t + 1 >= WAIT_FOR_INPUT_TICKS {
                    Phase::Prostrate
                } else {
                    Phase::Fade(t + 1)
                });
            }
            Some(Phase::Prostrate) => {
                if pressed & (LEFT | RIGHT | UP | CROSS | SQUARE) != 0 {
                    self.phase = Some(Phase::GetUp(0));
                }
            }
            Some(Phase::GetUp(t)) => {
                // Check Fall waits for Prostrate Rise's animation completion.
                if t + 1 >= GET_UP_TICKS {
                    set_state(pd, 2);
                    self.phase = None;
                    event.risen = true;
                } else {
                    self.phase = Some(Phase::GetUp(t + 1));
                }
            }
        }
        event
    }
    /// Screen darkness: 255 on black and behind the message, easing back.
    pub fn shade(&self) -> u8 {
        match self.phase {
            Some(Phase::Black(_) | Phase::Message(_) | Phase::Closing(_)) => 255,
            Some(Phase::Fade(t)) if t < FADE_TICKS => (255 - u32::from(t) * 255 / u32::from(FADE_TICKS)) as u8,
            _ => 0,
        }
    }
    /// Slots follow resident_npcs::SHAMAN. Turn runs through three
    /// frames at 12 Hz before returning to Idle. Trapped never turns.
    fn conversation(&self, who: Who) -> Option<(usize, u32)> {
        let age = self.speech as u32;
        match self.phase {
            Some(Phase::Talk(line, _)) => {
                if who == Who::Trapped {
                    return Some((2, age));
                }
                if self.hero_on_right && line != Talk::OpenGate {
                    return Some(if age < 15 { (4, age) } else { (0, age - 15) });
                }
                Some((0, age))
            }
            None if who == Who::Trapped && age < 70 => Some((3, age)),
            None | Some(Phase::Gate(_)) if age < 10 => Some((1, age)),
            _ => None,
        }
    }
    /// The frame the Shaman shows at a 60 Hz age: `Summon` while summoning,
    /// `Sit Idle` when trapped, `Idle` otherwise (the Killed Blocker one's default clip).
    pub fn frame(&self, who: Who, age: u32) -> usize {
        let (clip, age) = match self.phase {
            Some(Phase::Summon(t)) => (1, u32::from(t)),
            _ => (if who == Who::Trapped { 2 } else { 0 }, age),
        };
        let c = &SHAMAN_CLIPS[clip];
        let f = hk_sim::fixed::mul_div_floor(u32::from(age), u32::from(c.fps), 60) as usize;
        c.start
            + if clip == 1 && f >= c.count {
                // Summon loops from the second frame of six (sharedassets76:107).
                1 + (f - 1) % (c.count - 1)
            } else if c.wrap == 0 {
                f % c.count
            } else {
                f.min(c.count - 1)
            }
    }
}

#[cfg(not(test))]
mod live {
    use super::*;
    use crate::game_map::{MAP_CLUT_XY, MAP_PAGE_XY};
    use psx_gpu::ot::OrderingTable;
    use psx_gpu::{
        material::{BlendMode, TextureMaterial},
        prim::{QuadGouraudBlended, QuadTextured},
    };
    use psx_vram::{Clut, TextureDepth, TexturePage};
    struct Store;
    impl Player for Store {
        fn fireball(&self) -> u8 {
            persist::level(persist::FIREBALL_LEVEL)
        }
        fn set_fireball(&mut self, level: u8) {
            persist::set_level(persist::FIREBALL_LEVEL, level)
        }
        fn shaman(&self) -> u8 {
            crate::player_data::store().get(crate::player_data::SHAMAN) as u8
        }
        fn set_shaman(&mut self, value: u8) {
            crate::player_data::store().set(crate::player_data::SHAMAN, i32::from(value));
            persist::publish();
        }
    }
    static mut SHAMAN: Shaman = Shaman::new();
    #[no_mangle]
    pub static mut HK_SHAMAN_STATE: u32 = 0;
    /// 0 idle, 1 talk, 2 summon, 3 appear, 4 absorb, 5 black, 6 message,
    /// 7 fade, 8 prostrate, 9 gate, 10 message input, 11 message down, 12 rising.
    #[no_mangle]
    pub static mut HK_SHAMAN_PHASE: u32 = 0;
    #[no_mangle]
    pub static mut HK_SHAMAN_TALKS: u32 = 0;
    #[no_mangle]
    pub static mut HK_SPELL_EARNED: u32 = 0;
    #[no_mangle]
    pub static mut HK_SHAMAN_DRAWN: u32 = 0;
    /// `Open gate` OPENs the Shaman sent the Bone Gate (each queued its bit).
    #[no_mangle]
    pub static mut HK_BONE_GATE_OPENS: u32 = 0;
    /// 1 while the Bone Gate's bit is set (the gate gone), read each tick of the Mound's module.
    #[no_mangle]
    pub static mut HK_BONE_GATE_OPEN: u32 = 0;
    fn me() -> &'static mut Shaman {
        unsafe { &mut *(&raw mut SHAMAN) }
    }
    pub fn open() -> bool {
        me().open()
    }
    pub fn presenting_spell() -> bool {
        matches!(me().phase, Some(Phase::Message(_) | Phase::Closing(_)))
    }
    pub fn hero_look() -> (bool, bool) {
        let s = me();
        (s.hero_look(), s.hero_look_end())
    }
    pub fn turn_pose() -> Option<(usize, u32)> {
        use crate::ability_art::{ready, TURN};
        let age = me().turn_age()?;
        ready(TURN).then_some((TURN, age))
    }
    pub fn consumes_actions() -> bool {
        me().consumes_actions()
    }
    pub fn prevents_cast() -> bool {
        me().prevents_cast()
    }
    pub fn hold_hero(p: &mut hk_sim::Player, jump: bool) -> bool {
        me().hold_hero(p, jump)
    }
    pub fn spell_pose(y: i32) -> Option<(usize, u32, i32)> {
        me().spell_pose(y)
    }
    pub fn paused(bits: u16) {
        me().paused(bits)
    }
    /// The Trapped and Killed actors have different centres in the same
    /// listening area. Check Proximity uses the current speaker's Self X.
    pub fn prompt_x() -> Option<i32> {
        Some(me().prompt?.at()[0])
    }
    pub fn cancel() {
        me().cancel()
    }
    pub fn reload_scene() {
        me().reload_scene()
    }
    pub fn shade() -> u8 {
        me().shade()
    }
    pub fn rise_age() -> Option<u16> {
        match me().phase {
            Some(Phase::GetUp(t)) => Some(t),
            _ => None,
        }
    }
    /// Away from the Mound's rooms (the module is not resident).
    pub fn idle(scene: usize, bits: u16) {
        me().idle(scene, bits)
    }
    /// One tick. The `shaman` room module's entry (host/code_modules.py), with `Shaman::step`: never inlined.
    #[inline(never)]
    pub fn tick(
        scene: usize,
        body: [i32; 4],
        eligible: bool,
        bits: u16,
        world: &mut crate::world::State,
    ) -> Event {
        let before = me().phase;
        let event = me().step(&mut Store, scene, body, eligible, bits, crate::dialogue::continue_page);
        // `Open gate`'s OPEN: the Bone Gate plays its opening and its bit is set after it (BONE_GATE_WAIT), the
        // terrain and the drawn gate bound to the bit going with it.
        if event.open_gate && BONE_GATE_ID != usize::MAX && world.open_scripted_gate(BONE_GATE_ID, BONE_GATE_WAIT) {
            unsafe {
                HK_BONE_GATE_OPENS += 1;
            }
        }
        {
            use crate::scene_sfx as sfx;
            let now = me().phase;
            if let Some(Phase::Absorb(t)) = now {
                let at = [body[0] + crate::PARAMS.half_width, body[3] - crate::PARAMS.top];
                for _ in 0..super::orbs::arrivals(t) {
                    crate::fx::raise(scene, crate::fx::ORB_GET, at);
                }
            }
            if event.orb_taken {
                crate::focus_fx::white_flash();
                sfx::play(sfx::SPELL_PICKUP_PICKUP);
            }
            if event.big_shake && matches!(before, Some(Phase::Absorb(_))) {
                // Get, not Spell Appear: a second White Flash R at the hero,
                // plus White Wave at the stationary Fireball Getter.
                crate::focus_fx::white_flash();
                let at = [body[0] + crate::PARAMS.half_width, body[3] - crate::PARAMS.top];
                crate::fx::raise(scene, crate::fx::BOSS_BURST, at);
                sfx::play(sfx::SPELL_PICKUP_FINAL_BOOM);
            }
            // level76 Conversation Control. The gate's follow-up page
            // has no voice action. A later visit to Opened does.
            if event.opened {
                if let Some(Phase::Talk(talk, _)) = now {
                    match talk {
                        Talk::Meet | Talk::Trapped1 | Talk::KilledBlocker1 | Talk::KilledBlocker2 => {
                            sfx::voice(&[sfx::SHAMAN_01, sfx::SHAMAN_02, sfx::SHAMAN_03, sfx::SHAMAN_04]);
                        }
                        Talk::Trapped2 => sfx::voice_one(sfx::SHAMAN_01),
                        Talk::Summoned2 => sfx::voice_one(sfx::SHAMAN_03),
                        Talk::Summoned1 | Talk::OpenedGate => sfx::voice_one(sfx::SHAMAN_04),
                        Talk::OpenGate => {}
                    }
                }
            }
            if event.summon {
                sfx::voice_one(sfx::SHAMAN_CHARGING_SPELL);
            }
            if now == Some(Phase::Appear(0)) && before != now {
                sfx::voice_one(sfx::SHAMAN_SPELL);
            }
        }
        unsafe {
            HK_BONE_GATE_OPEN = u32::from(BONE_GATE_ID != usize::MAX && world.broken(BONE_GATE_ID));
            HK_SHAMAN_STATE = u32::from(state(&Store));
            HK_SHAMAN_TALKS += u32::from(event.opened);
            HK_SPELL_EARNED += u32::from(event.set_respawns);
            HK_SHAMAN_PHASE = match me().phase {
                None => 0,
                Some(Phase::Talk(..)) => 1,
                Some(Phase::Summon(_)) => 2,
                Some(Phase::Appear(_)) => 3,
                Some(Phase::Absorb(_)) => 4,
                Some(Phase::Black(_)) => 5,
                Some(Phase::Message(0)) => 10,
                Some(Phase::Message(_)) => 6,
                Some(Phase::Closing(_)) => 11,
                Some(Phase::Fade(_)) => 7,
                Some(Phase::Prostrate) => 8,
                Some(Phase::GetUp(_)) => 12,
                Some(Phase::Gate(_)) => 9,
            };
        }
        if event.opened {
            crate::audio::ui_confirm();
        }
        if event.orb_taken {
            crate::camera::request(crate::camera::Shake::Kill);
        }
        if me().rumbling() {
            crate::camera::rumble_medium();
        }
        if event.big_shake {
            crate::camera::request(crate::camera::Shake::Big);
        }
        if event.land {
            // Check Fall 14190 plays hero_land_hard at full volume.
            // Use the resident mono variant, without a second scene row.
            crate::audio::hard_land();
        }
        event
    }
    /// What the Mound shows this frame: the Shaman's frame and where, and the orb.
    fn visible(scene: usize, age: u32) -> [Option<(usize, [i32; 2], bool)>; 2] {
        if scene != SHAMAN_SCENE {
            return [None, None];
        }
        let s = me();
        let shaman = s.present(&Store).map(|who| (s.frame(who, age), who.at(), s.mirrored(who)));
        [shaman, s.orb().then_some((ORB_FRAME, ORB_AT, false))]
    }
    /// Reflect about the transform origin, not the centre of the sprite.
    #[inline(never)]
    pub fn draw(
        scene: usize, age: u32, camera: (i32, i32), cache: &crate::disc::Cache,
        region: usize, pickup: Option<[i32; 2]>,
    ) -> u32 {
        let mut drawn = 0;
        // Only once the page is up: the art is the map blob's.
        if !crate::game_map::ready() {
            return 0;
        }
        let tpage = TexturePage::new(MAP_PAGE_XY.0, MAP_PAGE_XY.1, TextureDepth::Bit4).uv_word(0);
        let talk = me().present(&Store).and_then(|who| me().conversation(who));
        for (index, at, mirror) in visible(scene, age).into_iter().flatten() {
            if index != ORB_FRAME {
                if let Some((slot, tick)) = talk {
                    let first = crate::disc::scene_region(crate::disc::scene_index(region));
                    if let Some(bank) = cache.room_for(first) {
                        let f = crate::clip_frame(&bank, bank.counts[4] - 10 + slot, tick);
                        drawn += crate::draw_at(&bank, f, at, camera, mirror);
                        continue;
                    }
                }
            }
            let f = &SHAMAN_FRAMES[index];
            let (u, v) = (f.u as u8, f.v as u8);
            let mut b = f.bounds;
            if mirror {
                (b[0], b[2]) = (-b[2], -b[0]);
            }
            let world = [[b[0], b[3]], [b[2], b[3]], [b[0], b[1]], [b[2], b[1]]];
            let vertices = world.map(|[wx, wy]| {
                let (px, py) = (at[0] + wx, at[1] + wy);
                (
                    160 + hk_sim::fixed::project(px, camera.0, crate::KNIGHT_SCALE as i32, 28),
                    120 - hk_sim::fixed::project(py, camera.1, crate::KNIGHT_SCALE as i32, 28),
                )
            });
            if vertices.iter().all(|p| p.0 < 0)
                || vertices.iter().all(|p| p.0 >= 320)
                || vertices.iter().all(|p| p.1 < 0)
                || vertices.iter().all(|p| p.1 >= 240)
            {
                continue;
            }
            let right = (f.u + f.w - 1) as u8;
            let (u, right) = if mirror { (right, u) } else { (u, right) };
            let bottom = (f.v + f.h - 1) as u8;
            let clut = Clut::new(MAP_CLUT_XY[f.clut].0, MAP_CLUT_XY[f.clut].1).uv_word();
            let template = QuadTextured::with_material(
                [(0, 0); 4],
                [(u, v), (right, v), (u, bottom), (right, bottom)],
                TextureMaterial::blended(clut, tpage, (128, 128, 128), BlendMode::Average),
            );
            crate::render::resident_quad(&template, vertices.map(|(x, y)| (x as i16, y as i16)));
            drawn += 1;
        }
        unsafe {
            HK_SHAMAN_DRAWN = HK_SHAMAN_DRAWN.saturating_add(drawn);
        }
        if let (Some(at), Some(Phase::Absorb(t))) = (pickup, me().phase) {
            drawn += super::orbs::draw(u32::from(t), at, camera);
        }
        drawn
    }
    /// The black and the fade, drawn under the panel text so the message
    /// shows on black; and the prompt label, panels and message through the
    /// dialogue glyphs. Returns false when there is nothing to compose.
    static mut VEIL: QuadGouraudBlended = QuadGouraudBlended::new(
        [(0, 0), (320, 0), (0, 240), (320, 240)],
        [(0, 0, 0); 4],
        BlendMode::Subtract,
    );
    static mut VEILED: bool = false;
    /// Once per rendered frame, whatever the dialogue panel draws.
    pub fn prepare_veil() {
        let shade = me().shade();
        // The flash belongs to Get, before the fall, not to the later blackout.
        let flash = match me().phase {
            Some(Phase::Absorb(t)) if t <= ABSORB_TICKS && t + FLASH_TICKS >= ABSORB_TICKS => {
                ((t + FLASH_TICKS - ABSORB_TICKS) * 255 / FLASH_TICKS) as u8
            }
            _ => 0,
        };
        unsafe {
            VEILED = shade != 0 || flash != 0;
            VEIL = if flash != 0 {
                QuadGouraudBlended::new([(0, 0), (320, 0), (0, 240), (320, 240)], [(flash, flash, flash); 4], BlendMode::Add)
            } else {
                QuadGouraudBlended::new([(0, 0), (320, 0), (0, 240), (320, 240)], [(shade, shade, shade); 4], BlendMode::Subtract)
            };
        }
    }
    const FLASH_TICKS: u16 = 12;
    /// The `shaman` module's (dialogue::prepare asks only where it is resident): never inlined.
    #[inline(never)]
    // At opt-level s the state base reached the card branch on a shared `lui` the publisher pairs with the wrong HI16.
    #[optimize(speed)]
    pub fn prepare(camera: (i32, i32)) -> bool {
        use crate::dialogue::{panel_pages, panel_prompt, panel_text, panel_width};
        let s = me();
        match s.phase {
            Some(Phase::Talk(talk, page)) => {
                panel_pages(talk.pages(), page);
                true
            }
            Some(Phase::Message(_) | Phase::Closing(_)) => {
                // The spell's full-screen card, as the Cloak's: its name in capitals, then the lines.
                use crate::dialogue::{caps_text, caps_width, item_card, CARD_LINE_Y, CARD_NAME_Y};
                const ROW: i16 = 16;
                item_card(CARD_LINE_Y + (1 + SPELL_NOTE.len() as i16) * ROW);
                caps_text(160 - caps_width(SPELL_NAME) / 2, CARD_NAME_Y, SPELL_NAME, 0x80);
                if matches!(s.phase, Some(Phase::Message(wait)) if wait > timing::BOT_AND_STOP_TICKS) {
                    return true;
                }
                let y = CARD_LINE_Y - ROW;
                // The cast button's icon (the source's `BUTTON_DESC_TAP` and its button sprite).
                let o = crate::pad_icon::token(crate::pad_icon::actions::CAST);
                let w = panel_width(TAP) + 6 + panel_width(o) + 6 + panel_width(SPELL_LINE);
                let x = 160 - w / 2;
                panel_text(x, y + ROW, TAP);
                panel_text(x + panel_width(TAP) + 6, y + ROW, o);
                panel_text(
                    x + panel_width(TAP) + 6 + panel_width(o) + 6,
                    y + ROW,
                    SPELL_LINE,
                );
                for (i, line) in SPELL_NOTE.iter().enumerate() {
                    panel_text(160 - panel_width(line) / 2, y + (2 + i as i16) * ROW, line);
                }
                true
            }
            None => match s.prompt {
                Some(who) => {
                    match who {
                        Who::Meeting => panel_prompt(camera, MEETING_MARKER, MEETING_LABEL),
                        Who::Trapped => panel_prompt(camera, TRAPPED_MARKER, TRAPPED_LABEL),
                        Who::Killed => panel_prompt(camera, KILLED_MARKER, KILLED_LABEL),
                    }
                    true
                }
                None => false,
            },
            _ => false,
        }
    }
    pub fn append(ot: &mut OrderingTable<1>) {
        unsafe {
            if VEILED {
                crate::display::ot_add(ot, 0, &mut *(&raw mut VEIL), QuadGouraudBlended::WORDS);
            }
        }
    }
}
#[cfg(not(test))]
pub use live::*;

#[cfg(test)]
mod tests {
    use super::*;
    struct Pd(u32, u8);
    impl Player for Pd {
        fn fireball(&self) -> u8 {
            self.1
        }
        fn set_fireball(&mut self, l: u8) {
            self.1 = l;
        }
        // The whole value, as player_data's field holds it (4 to 6 do not fit HKS5's two bits).
        fn shaman(&self) -> u8 {
            self.0 as u8
        }
        fn set_shaman(&mut self, v: u8) {
            self.0 = u32::from(v);
        }
    }
    fn at(r: [i32; 4]) -> [i32; 4] {
        let x = (r[0] + r[2]) / 2;
        let y = (r[1] + r[3]) / 2;
        [x - 19000, y - 5000, x + 19000, y + 80000]
    }
    fn run(s: &mut Shaman, pd: &mut Pd, body: [i32; 4], bits: u16) -> Event {
        let e = s.step(pd, SHAMAN_SCENE, body, true, bits, |_| true);
        let f = s.step(pd, SHAMAN_SCENE, body, true, 0, |_| true);
        Event {
            opened: e.opened || f.opened,
            summon: e.summon || f.summon,
            orb_taken: e.orb_taken || f.orb_taken,
            big_shake: e.big_shake || f.big_shake,
            land: e.land || f.land,
            wake: e.wake || f.wake,
            set_respawns: e.set_respawns || f.set_respawns,
            risen: e.risen || f.risen,
            open_gate: e.open_gate || f.open_gate,
        }
    }
    #[test]
    fn standing_and_seated_talk_clips_follow_simulation_time_and_pause() {
        let (mut s, mut pd) = (Shaman::new(), Pd(0, 0));
        let mut right = at(MEETING_TRIGGER);
        right[0] += 1 << 16;
        right[2] += 1 << 16;
        assert!(s.step(&mut pd, SHAMAN_SCENE, right, true, UP, |_| true).opened);
        assert_eq!(s.conversation(Who::Meeting), Some((4, 0)));
        for _ in 0..15 { s.step(&mut pd, SHAMAN_SCENE, right, true, 0, |_| true); }
        assert_eq!(s.conversation(Who::Meeting), Some((0, 0)));
        for _ in 0..40 { s.paused(0); }
        assert_eq!(s.conversation(Who::Meeting), Some((0, 0)));
        s.step(&mut pd, SHAMAN_SCENE, right, true, CROSS, |_| true);
        assert_eq!(s.phase, Some(Phase::Talk(Talk::Meet, 1)));
        assert_eq!(s.conversation(Who::Meeting), Some((0, 1)));
        s.cancel();
        assert_eq!(s.conversation(Who::Meeting), Some((1, 0)));
        s.phase = Some(Phase::Talk(Talk::Trapped1, 0));
        assert_eq!(s.conversation(Who::Trapped), Some((2, 0)));
        s.cancel();
        for t in 0..70 {
            assert_eq!(s.conversation(Who::Trapped), Some((3, t)));
            s.step(&mut pd, SHAMAN_SCENE, right, true, 0, |_| true);
        }
        assert_eq!(s.conversation(Who::Trapped), None);
    }
    #[test]
    fn summon_plays_its_single_intro_then_repeats_five_frames() {
        let mut s = Shaman::new();
        for t in 0..SUMMON_TICKS {
            s.phase = Some(Phase::Summon(t));
            let f = t as usize / 5;
            assert_eq!(s.frame(Who::Meeting, 0), 5 + if f == 0 { 0 } else { 1 + (f - 1) % 5 });
        }
    }
    #[test]
    fn approach_from_left_turns_before_the_hero_idles() {
        let (mut s, mut pd) = (Shaman::new(), Pd(0, 0));
        let mut left = at(MEETING_TRIGGER);
        left[0] -= 2 << 16;
        left[2] -= 2 << 16;
        assert!(run(&mut s, &mut pd, left, UP).opened);
        assert_eq!(s.turn_age(), None);
        for _ in Talk::Meet.pages() {
            s.step(&mut pd, SHAMAN_SCENE, left, true, 0, |_| true);
            s.step(&mut pd, SHAMAN_SCENE, left, true, CROSS, |_| true);
        }
        assert_eq!(s.phase, Some(Phase::Summon(0)));
        for t in 0..=10 {
            assert_eq!(s.turn_age(), (t < 10).then_some(if t < 5 { 0 } else { 3 }));
            s.step(&mut pd, SHAMAN_SCENE, left, true, 0, |_| true);
        }
    }
    #[test]
    fn hero_looks_only_in_the_authored_shaman_exchanges() {
        for (start, spell, trigger, talk, look) in [
            (0, 0, MEETING_TRIGGER, Talk::Meet, true),
            (2, 0, MEETING_TRIGGER, Talk::Summoned2, true),
            (2, 1, TRAPPED_TRIGGER, Talk::Trapped1, false),
            (3, 1, TRAPPED_TRIGGER, Talk::Trapped2, false),
            (4, 1, KILLED_TRIGGER, Talk::KilledBlocker1, false),
            (5, 1, KILLED_TRIGGER, Talk::KilledBlocker2, false),
        ] {
            let (mut s, mut pd, near) = (Shaman::new(), Pd(start, spell), at(trigger));
            assert!(!s.hero_look());
            assert!(run(&mut s, &mut pd, near, UP).opened);
            assert_eq!(s.phase, Some(Phase::Talk(talk, 0)));
            for page in 1..=talk.pages().len() {
                assert_eq!(s.hero_look(), look, "{talk:?}");
                let e = run(&mut s, &mut pd, near, CROSS);
                assert_eq!(e.summon, talk == Talk::Meet && page == talk.pages().len());
            }
            assert!(!s.hero_look());
        }
        let mut s = Shaman::new();
        for (talk, look) in [(Talk::Summoned1, true), (Talk::OpenGate, false), (Talk::OpenedGate, true)] {
            s.phase = Some(Phase::Talk(talk, 0));
            assert_eq!(s.hero_look(), look);
            s.cancel();
            assert!(!s.hero_look());
        }
    }
    #[test]
    fn shaman_cannot_immediately_restart_after_close_or_hero_damage() {
        for damage in [false, true] {
            let (mut s, mut pd) = (Shaman::new(), Pd(2, 1));
            let near = at(TRAPPED_TRIGGER);
            assert!(run(&mut s, &mut pd, near, UP).opened);
            if damage {
                s.cancel();
            } else {
                while s.open() {
                    s.step(&mut pd, SHAMAN_SCENE, near, true, CROSS, |_| true);
                    if s.open() {
                        s.step(&mut pd, SHAMAN_SCENE, near, true, 0, |_| true);
                    }
                }
            }
            assert!(!s.open());
            assert!(s.prevents_cast());
            for _ in 0..60 {
                s.paused(UP);
            }
            assert!(s.prevents_cast());
            for tick in 1..=30 {
                let bits = if tick % 2 == 0 { DOWN } else { 0 };
                assert!(!s.step(&mut pd, SHAMAN_SCENE, near, true, bits, |_| true).opened);
                assert!(!s.consumes_actions());
                assert_eq!(s.prevents_cast(), tick < 18);
                assert_eq!(s.prompt, None, "early prompt after {tick} ticks, damage={damage}");
            }
            assert!(s.step(&mut pd, SHAMAN_SCENE, near, true, UP, |_| true).opened);
            assert_eq!(s.phase, Some(Phase::Talk(Talk::Trapped2, 0)));
        }
    }
    #[test]
    fn another_speaker_and_the_orb_do_not_wait_for_the_last_speaker() {
        let (mut s, mut pd) = (Shaman::new(), Pd(2, 1));
        assert!(run(&mut s, &mut pd, at(TRAPPED_TRIGGER), UP).opened);
        s.cancel();
        pd.set_shaman(4);
        s.paused(DOWN);
        let near = at(KILLED_TRIGGER);
        assert!(!s.step(&mut pd, SHAMAN_SCENE, near, true, DOWN, |_| true).opened);
        assert_eq!(s.prompt, Some(Who::Killed));
        assert!(s.step(&mut pd, SHAMAN_SCENE, near, true, UP, |_| true).opened);
        s.cancel();
        for tick in 1..=18 {
            s.idle(SHAMAN_SCENE + 1, 0);
            assert_eq!(s.prevents_cast(), tick < 18);
        }

        let (mut s, mut pd) = (Shaman::new(), Pd(1, 0));
        assert!(run(&mut s, &mut pd, at(MEETING_TRIGGER), UP).opened);
        s.cancel();
        s.paused(UP);
        assert!(s.orb());
        assert!(s.step(&mut pd, SHAMAN_SCENE, at(ORB_TRIGGER), false, UP, |_| true).orb_taken);
    }
    #[test]
    fn the_killed_blocker_shaman_opens_the_gate_and_then_says_opened() {
        for (start, first) in [(4, Talk::KilledBlocker1), (5, Talk::KilledBlocker2)] {
            let (mut s, mut pd) = (Shaman::new(), Pd(start, 1));
            assert_eq!(Shaman::standing(&pd), Some(Who::Killed));
            let near = at(KILLED_TRIGGER);
            // The return shaft drops us east of the shrunken trigger. Before OPEN
            // that position must still be able to talk through the closed gate.
            let mut shaft = near;
            shaft[0] = 44 << 16;
            shaft[2] = 45 << 16;
            s.step(&mut pd, SHAMAN_SCENE, shaft, true, 0, |_| true);
            assert_eq!(s.prompt, Some(Who::Killed));
            s.step(&mut pd, SHAMAN_SCENE, near, true, 0, |_| true);
            assert_eq!(s.prompt, Some(Who::Killed));
            assert!(run(&mut s, &mut pd, near, UP).opened);
            assert_eq!(s.phase, Some(Phase::Talk(first, 0)));
            for page in 1..first.pages().len() {
                assert!(!run(&mut s, &mut pd, near, CIRCLE).open_gate);
                assert_eq!(s.phase, Some(Phase::Talk(first, page)));
            }
            let e = run(&mut s, &mut pd, near, CIRCLE);
            assert!(e.open_gate);
            assert_eq!(s.phase, Some(Phase::Gate(1)));
            for _ in 1..GATE_TICKS {
                assert!(!s.step(&mut pd, SHAMAN_SCENE, near, true, 0, |_| true).open_gate);
            }
            assert_eq!(s.phase, Some(Phase::Talk(Talk::OpenGate, 0)));
            assert_eq!(state(&pd), 6);
            while s.open() {
                run(&mut s, &mut pd, near, CROSS);
            }
            // Gone from the next entry, still here this visit: a talk now is `Opened`.
            assert_eq!(Shaman::standing(&pd), None);
            assert_eq!(s.present(&pd), Some(Who::Killed));
            for _ in 1..=30 {
                s.step(&mut pd, SHAMAN_SCENE, near, true, 0, |_| true);
            }
            assert_eq!(s.prompt, Some(Who::Killed));
            assert!(!run(&mut s, &mut pd, shaft, UP).opened);
            assert_eq!(s.prompt, None);
            // Both sides of the original resized collider in Q16.
            for (x, expected) in [(2376990, false), (2376991, true), (2770207, true), (2770208, false)] {
                let mut edge = near;
                edge[0] = x - if x < KILLED_AT[0] { 38000 } else { 0 };
                edge[2] = edge[0] + 38000;
                s.step(&mut pd, SHAMAN_SCENE, edge, true, 0, |_| true);
                assert_eq!(s.prompt.is_some(), expected);
            }
            run(&mut s, &mut pd, near, UP);
            assert_eq!(s.phase, Some(Phase::Talk(Talk::OpenedGate, 0)));
            for _ in 1..Talk::OpenedGate.pages().len() {
                run(&mut s, &mut pd, near, CIRCLE);
            }
            s.step(&mut pd, SHAMAN_SCENE, near, true, SQUARE, |_| true);
            assert!(!s.open());
            assert!(s.consumes_actions());
            s.step(&mut pd, SHAMAN_SCENE, near, true, 0, |_| true);
            assert!(!s.consumes_actions());
            s.step(&mut pd, SHAMAN_SCENE + 1, near, true, 0, |_| true);
            s.step(&mut pd, SHAMAN_SCENE, near, true, 0, |_| true);
            assert_eq!(s.present(&pd), None);
            assert_eq!(s.prompt, None);
        }
    }
    #[test]
    fn same_mound_death_rechecks_the_current_speaker_and_summon() {
        let mut s = Shaman::new();
        let mut pd = Pd(4, 1);
        let near = at(KILLED_TRIGGER);
        assert!(run(&mut s, &mut pd, near, DOWN).opened);
        for _ in 0..128 {
            if !s.open() {
                break;
            }
            run(&mut s, &mut pd, near, CROSS);
        }
        assert!(!s.open());
        assert_eq!(state(&pd), 6);
        // Ordinary damage and a bank change keep the same visit.
        s.cancel();
        s.step(&mut pd, SHAMAN_SCENE, near, true, 0, |_| true);
        assert_eq!(s.present(&pd), Some(Who::Killed));
        s.reload_scene();
        s.step(&mut pd, SHAMAN_SCENE, near, true, UP, |_| true);
        assert_eq!(s.present(&pd), None);
        assert!(!s.open());
        assert_eq!(state(&pd), 6);

        // Dying before taking the orb must run Check Summoned again.
        let (mut s, mut pd) = (Shaman::new(), Pd(0, 0));
        let near = at(MEETING_TRIGGER);
        assert!(run(&mut s, &mut pd, near, UP).opened);
        for _ in 0..200 {
            if !s.open() {
                break;
            }
            run(&mut s, &mut pd, near, CROSS);
        }
        assert!(s.orb() && !s.open());
        assert_eq!(state(&pd), 1);
        s.step(&mut pd, SHAMAN_SCENE, near, false, DOWN, |_| true);
        s.reload_scene();
        assert!(!s.step(&mut pd, SHAMAN_SCENE, near, true, DOWN, |_| true).opened);
        assert!(s.orb());
        assert_eq!(state(&pd), 2);
        assert!(run(&mut s, &mut pd, near, UP).opened);
        assert_eq!(s.phase, Some(Phase::Talk(Talk::Summoned2, 0)));
    }
    #[test]
    fn a_shaman_at_6_on_entry_is_not_there() {
        let (mut s, mut pd) = (Shaman::new(), Pd(6, 1));
        s.step(&mut pd, SHAMAN_SCENE, at(KILLED_TRIGGER), true, 0, |_| true);
        assert_eq!(s.present(&pd), None);
        assert_eq!(s.prompt, None);
    }
    #[test]
    fn held_continue_cannot_summon_the_spell_from_page_one() {
        for key in [CIRCLE, SQUARE, CROSS, 0x1000, 0x800, 0x400, 0x200, 0x100, 8, 1] {
            let (mut s, mut pd) = (Shaman::new(), Pd(0, 0));
            let near = at(MEETING_TRIGGER);
            run(&mut s, &mut pd, near, DOWN);
            assert!(Talk::Meet.pages().len() > 1);
            for page in 0..Talk::Meet.pages().len() {
                assert_eq!(s.phase, Some(Phase::Talk(Talk::Meet, page)));
                s.step(&mut pd, SHAMAN_SCENE, near, true, key, |_| true);
                if page + 1 < Talk::Meet.pages().len() {
                    for _ in 0..4 {
                        s.step(&mut pd, SHAMAN_SCENE, near, true, key, |_| true);
                    }
                    s.step(&mut pd, SHAMAN_SCENE, near, true, 0, |_| true);
                }
                assert!(!s.orb());
                assert_eq!(state(&pd), 0);
            }
            assert_eq!(s.phase, Some(Phase::Summon(0)));
        }
    }
    #[test]
    fn the_spell_waits_for_the_cutscene_knight_to_reach_the_actual_floor() {
        // HeroController body at the two extreme orb contacts. At 50 Hz
        // these take 19 and 24 physics steps to hit the floor at y=7.
        for (hero_y, fall) in [(696430, 23), (832701, 29)] {
            let (mut s, mut pd) = (Shaman::new(), Pd(2, 0));
            let body = [1260000, hero_y - 91136, 1292768, hero_y - 7168];
            let mut hero = hk_sim::Player::spawn(1276384, hero_y);
            hero.jumping = true;
            hero.vy = 9 << 16;
            hero.jump_queuing = true;
            assert!(!s.hold_hero(&mut hero, false));
            assert_eq!(hero.vy, 9 << 16);
            assert!(s.step(&mut pd, SHAMAN_SCENE, body, false, 0, |_| true).orb_taken);
            assert!(s.hold_hero(&mut hero, true));
            assert!(hero.was_jump && !hero.jumping && !hero.jump_queuing);
            let start_y = hero_y + 50463;
            assert_eq!(s.spell_pose(hero.y), Some((0, 0, start_y)));
            let black = 300 + 45 + fall + 10;
            let mut last_y = start_y;
            for t in 1..=black + 120 {
                // Only the touch position matters, even if the real hero moves.
                let e = s.step(&mut pd, SHAMAN_SCENE, [0; 4], false, 0, |_| true);
                assert_eq!(s.hold_hero(&mut hero, false), t <= black);
                assert_eq!((hero.x, hero.y, hero.vy), (1276384, hero_y, 0));
                assert!(!hero.grounded);
                assert_eq!(e.land, t == black - 10, "landing sound at {t}");
                if t < black {
                    let (clip, age, y) = s.spell_pose(hero.y).unwrap();
                    assert!(y <= last_y);
                    if t < 180 {
                        assert_eq!((clip, age, y), (0, t, start_y));
                    } else if t < 300 {
                        assert_eq!((clip, age, y), (1, t - 180, start_y));
                    } else if t < 345 {
                        assert_eq!((clip, age, y), (2, t - 300, start_y));
                    } else if t < black - 10 {
                        assert_eq!((clip, age), (3, t - 345));
                        assert!(y > 541839);
                    } else {
                        assert_eq!((clip, age, y), (4, t - (black - 10), 541839));
                    }
                    last_y = y;
                } else {
                    assert_eq!(s.spell_pose(hero.y), None);
                }
                assert_eq!(e.big_shake, t == 300, "BigShake at {t}");
                assert_eq!(s.rumbling(), (180..300).contains(&t), "RumblingMed at {t}");
                assert_eq!(s.shade() == 255, t >= black, "Black at {t}");
                assert_eq!(e.wake, t == black + 1, "SOUL at {t}");
                assert_eq!(e.set_respawns, t == black + 120, "spell at {t}");
                assert_eq!(pd.fireball(), u8::from(t == black + 120));
            }
        }
    }
    #[test]
    fn spell_message_rejects_early_and_held_input_then_closes_before_the_fade() {
        for button in [CROSS, CIRCLE, SQUARE] {
            let (mut s, mut pd) = (Shaman::new(), Pd(2, 0));
            let orb = at(ORB_TRIGGER);
            assert!(s.step(&mut pd, SHAMAN_SCENE, orb, false, 0, |_| true).orb_taken);
            // at(ORB_TRIGGER) takes 23 physics steps (28 simulated ticks).
            for tick in 1..=503 {
                let event = s.step(&mut pd, SHAMAN_SCENE, orb, false, 0, |_| true);
                assert_eq!(event.set_respawns, tick == 503);
            }
            assert_eq!(pd.fireball(), 1);
            // The first tap and a press held across Detect must both be ignored.
            for tick in 1..=350 {
                let bits = if tick == 1 || tick >= 344 { button } else { 0 };
                assert_eq!(s.step(&mut pd, SHAMAN_SCENE, orb, false, bits, |_| true), Event::default());
                assert_eq!(s.shade(), 255, "message tick {tick}");
            }
            s.cancel();
            for bits in [0, RIGHT, UP, 0x1000, 0x0008, 0, button] {
                assert_eq!(s.step(&mut pd, SHAMAN_SCENE, orb, false, bits, |_| true), Event::default());
                assert_eq!(s.shade(), 255);
            }
            for tick in 1..=60 {
                s.step(&mut pd, SHAMAN_SCENE, orb, false, button, |_| true);
                assert_eq!(s.shade(), 255);
                assert_eq!(s.phase == Some(Phase::Fade(0)), tick == 60);
            }
            for tick in 1..=210 {
                let bits = if tick >= 181 { RIGHT } else { 0 };
                assert_eq!(s.step(&mut pd, SHAMAN_SCENE, orb, false, bits, |_| true), Event::default());
                assert_eq!(s.shade() == 0, tick >= 180);
                assert_eq!(s.phase == Some(Phase::Prostrate), tick == 210);
            }
            assert!(!s.step(&mut pd, SHAMAN_SCENE, orb, false, RIGHT, |_| true).risen);
            s.step(&mut pd, SHAMAN_SCENE, orb, false, 0, |_| true);
            assert!(!s.step(&mut pd, SHAMAN_SCENE, orb, false, RIGHT, |_| true).risen);
            for tick in 1..=105 {
                assert!(s.consumes_actions());
                let event = s.step(&mut pd, SHAMAN_SCENE, orb, false, button, |_| true);
                assert_eq!(event.risen, tick == 105, "rise tick {tick}");
            }
            assert!(!s.open());
        }
    }
    #[test]
    fn the_spell_is_met_summoned_taken_and_woken_from() {
        let (mut s, mut pd) = (Shaman::new(), Pd(0, 0));
        let near = at(MEETING_TRIGGER);
        s.step(&mut pd, SHAMAN_SCENE, near, true, 0, |_| true);
        assert_eq!(s.prompt, Some(Who::Meeting));
        assert!(!s.orb());
        assert!(run(&mut s, &mut pd, near, UP).opened);
        assert_eq!(s.phase, Some(Phase::Talk(Talk::Meet, 0)));
        while let Some(Phase::Talk(..)) = s.phase {
            run(&mut s, &mut pd, near, CROSS);
        }
        let mut big = false;
        while s.open() {
            big |= s.step(&mut pd, SHAMAN_SCENE, near, true, 0, |_| true).big_shake;
        }
        assert!(big);
        assert!(s.orb());
        assert_eq!(state(&pd), 1);
        // Talking again this visit: Summoned 1.
        for _ in 0..30 {
            s.step(&mut pd, SHAMAN_SCENE, near, true, 0, |_| true);
            assert_eq!(s.prompt, None);
        }
        run(&mut s, &mut pd, near, UP);
        assert_eq!(s.phase, Some(Phase::Talk(Talk::Summoned1, 0)));
        while s.open() {
            run(&mut s, &mut pd, near, CROSS);
        }
        // Into the orb.
        let e = s.step(&mut pd, SHAMAN_SCENE, at(ORB_TRIGGER), true, 0, |_| true);
        assert!(e.orb_taken);
        assert!(!s.orb());
        for _ in 0..383 {
            assert!(!s.step(&mut pd, SHAMAN_SCENE, near, true, 0, |_| true).wake);
        }
        for tick in 0..BLACK_TICKS {
            let event = s.step(&mut pd, SHAMAN_SCENE, near, true, CROSS, |_| true);
            assert_eq!(event.wake, tick == 0);
            assert_eq!(event.set_respawns, tick + 1 == BLACK_TICKS);
            assert_eq!(pd.fireball(), u8::from(tick + 1 == BLACK_TICKS), "black tick {tick}");
        }
        assert_eq!(s.step(&mut pd, SHAMAN_SCENE, near, true, 0, |_| true), Event::default());
        assert_eq!(pd.fireball(), 1);
        assert_eq!(s.phase, Some(Phase::Message(344)));
        assert_eq!(s.shade(), 255);
        for _ in 0..343 {
            s.step(&mut pd, SHAMAN_SCENE, near, true, 0, |_| true);
        }
        assert_eq!(s.phase, Some(Phase::Message(1)));
        s.step(&mut pd, SHAMAN_SCENE, near, true, CROSS, |_| true);
        assert_eq!(s.phase, Some(Phase::Closing(60)));
        for _ in 0..60 + 210 {
            s.step(&mut pd, SHAMAN_SCENE, near, true, 0, |_| true);
        }
        assert_eq!(s.phase, Some(Phase::Prostrate));
        for key in [DOWN, CIRCLE, 0] {
            assert!(!s.step(&mut pd, SHAMAN_SCENE, near, true, key, |_| true).risen);
            assert_eq!(s.phase, Some(Phase::Prostrate));
        }
        assert!(!s.step(&mut pd, SHAMAN_SCENE, near, true, RIGHT, |_| true).risen);
        for tick in 1..=105 {
            assert_eq!(state(&pd), 1, "shaman set before animation finished at {tick}");
            assert_eq!(s.step(&mut pd, SHAMAN_SCENE, near, true, 0, |_| true).risen, tick == 105);
        }
        assert_eq!(state(&pd), 2);
        assert!(!s.open());
        // Now the Trapped Shaman: once Trapped 1, then Trapped 2.
        assert_eq!(Shaman::standing(&pd), Some(Who::Trapped));
        let trapped = at(TRAPPED_TRIGGER);
        run(&mut s, &mut pd, trapped, UP);
        assert_eq!(s.phase, Some(Phase::Talk(Talk::Trapped1, 0)));
        assert_eq!(state(&pd), 3);
        while s.open() {
            run(&mut s, &mut pd, trapped, CROSS);
        }
        for _ in 1..30 {
            s.step(&mut pd, SHAMAN_SCENE, trapped, true, 0, |_| true);
        }
        run(&mut s, &mut pd, trapped, UP);
        assert_eq!(s.phase, Some(Phase::Talk(Talk::Trapped2, 0)));
    }
    #[test]
    fn reentry_restores_only_an_unearned_spell() {
        let orb = at(ORB_TRIGGER);
        for earned in [false, true] {
            let (mut s, mut pd) = (Shaman::new(), Pd(2, 0));
            assert!(s.step(&mut pd, SHAMAN_SCENE, orb, true, 0, |_| true).orb_taken);
            for _ in 0..383 + BLACK_TICKS - 1 {
                assert!(!s.step(&mut pd, SHAMAN_SCENE, orb, false, 0, |_| true).set_respawns);
            }
            s.cancel(); // Damage cancellation cannot dismiss a pickup in progress.
            assert_eq!(s.phase, Some(Phase::Black(BLACK_TICKS - 1)));
            if earned {
                assert!(s.step(&mut pd, SHAMAN_SCENE, orb, false, 0, |_| true).set_respawns);
            }
            s.idle(SHAMAN_SCENE + 1, 0);
            s.step(&mut pd, SHAMAN_SCENE, [0; 4], true, 0, |_| true);
            assert_eq!(s.orb(), !earned);
            assert_eq!(s.step(&mut pd, SHAMAN_SCENE, orb, true, 0, |_| true).orb_taken, !earned);
        }
    }
    #[test]
    fn leaving_after_the_summon_brings_the_orb_back_and_summoned_2() {
        let (mut s, mut pd) = (Shaman::new(), Pd(0, 0));
        set_state(&mut pd, 1);
        s.step(&mut pd, SHAMAN_SCENE, [0; 4], true, 0, |_| true);
        assert_eq!(state(&pd), 2);
        assert!(s.orb());
        run(&mut s, &mut pd, at(MEETING_TRIGGER), UP);
        assert_eq!(s.phase, Some(Phase::Talk(Talk::Summoned2, 0)));
    }
}
