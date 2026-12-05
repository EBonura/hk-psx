//! The HUD's control reminder: the source's `Control Reminder Display` (resources.assets 21427, under
//! the HUD camera), a button icon and a label over a soft dark band at the bottom of the view.
//!
//! The display waits in `Idle` for `REMINDER <X>`, fades up over 1 s (its FadeGroup's fadeInTime) and
//! stays until its own end: Attack on `ListenForAttack`, Jump once the Knight leaves x 109 to 114, Focus
//! on `PROMPT FOCUS END` (Knight Spell Control's `Focus`), Interact after `Wait 4.0`, or at once when a
//! conversation or a tablet opens (`HIDE INTERACT REMINDER`, `LORE PROMPT UP`). The input-ended ones run
//! `Down Wait` (until it has been up 1 s), `Down Pause` (1 s), then `Down` (a 1 s fade); Interact goes
//! straight to `Down`. `LEVEL LOADED` puts it back in `Idle` from any state.
//!
//! The senders are the cooked trigger boxes (scene_triggers.rs) and the first-hurt Focus check. The
//! labels are the `Prompts` sheet's PROMPT_ATTACK, PROMPT_JUMP, PROMPT_INTERACT, PROMPT_FOCUS and
//! PROMPT_LOOK_DOWN; the icon is the PS1 pad's button for the action (input.rs `bind`).

use crate::dialogue::{hud_box, hud_shade, hud_text};

pub const ATTACK: u8 = 1;
pub const JUMP: u8 = 2;
pub const INTERACT: u8 = 3;
pub const FOCUS: u8 = 4;
pub const LOOK_DOWN: u8 = 5;
const LABELS: [&str; 6] = ["", "Attack", "Jump", "Interact", "Focus", "Look Down"];

/// FadeGroup fadeInTime and fadeOutTime, 1.0 s each; `Down Wait`'s 1 s and `Down Pause`'s 1 s.
const FADE_TICKS: u16 = 60;
const HOLD_TICKS: u16 = 60;
/// Interact's `Wait 4.0`.
const INTERACT_TICKS: u16 = 240;
/// The display's `Jump` state ends once the hero's x leaves 109 to 114 (world units, Tutorial_01's pit).
const JUMP_SPAN: [i32; 2] = [109 << 16, 114 << 16];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Idle,
    Up,
    DownWait,
    DownPause,
    Down,
}
struct Display {
    id: u8,
    phase: Phase,
    /// Ticks in the current phase, and ticks since the reminder came up.
    age: u16,
    shown: u16,
    /// Brightness, 0 to 128, when `Down` began.
    from: u8,
}
static mut DISPLAY: Display = Display { id: 0, phase: Phase::Idle, age: 0, shown: 0, from: 0 };
#[no_mangle]
pub static mut HK_REMINDER: u32 = 0;
/// Each reminder raised so far, counted (one byte each: attack, jump, interact, focus).
#[no_mangle]
pub static mut HK_REMINDERS_SHOWN: u32 = 0;

fn display() -> &'static mut Display {
    unsafe { &mut *(&raw mut DISPLAY) }
}
/// `REMINDER <X>`: taken only in `Idle`.
pub fn show(id: u8) {
    let d = display();
    if d.phase != Phase::Idle || id as usize >= LABELS.len() || id == 0 {
        return;
    }
    *d = Display { id, phase: Phase::Up, age: 0, shown: 0, from: 0 };
    unsafe {
        HK_REMINDER = u32::from(id);
        if id <= 4 {
            HK_REMINDERS_SHOWN = HK_REMINDERS_SHOWN.wrapping_add(1 << ((id - 1) * 8));
        }
    }
}
/// `LEVEL LOADED`.
pub fn reset() {
    *display() = Display { id: 0, phase: Phase::Idle, age: 0, shown: 0, from: 0 };
    unsafe { HK_REMINDER = 0 };
}
fn level(d: &Display) -> u8 {
    match d.phase {
        Phase::Idle => 0,
        Phase::Down => (u16::from(d.from) * FADE_TICKS.saturating_sub(d.age) / FADE_TICKS) as u8,
        _ => (d.shown.min(FADE_TICKS) * 128 / FADE_TICKS) as u8,
    }
}
/// What the frame tells the display this tick.
pub struct Inputs {
    pub attack_pressed: bool,
    pub hero_x: i32,
    pub focusing: bool,
    pub looking_down: bool,
    /// A conversation or a tablet is open.
    pub panel: bool,
}
/// One simulation tick (not while paused).
pub fn tick(i: &Inputs) {
    let d = display();
    if d.phase == Phase::Idle {
        return;
    }
    d.age = d.age.saturating_add(1);
    d.shown = d.shown.saturating_add(1);
    match d.phase {
        Phase::Up => {
            let ended = match d.id {
                ATTACK => i.attack_pressed,
                JUMP => i.hero_x < JUMP_SPAN[0] || i.hero_x > JUMP_SPAN[1],
                FOCUS => i.focusing,
                LOOK_DOWN => i.looking_down,
                _ => false,
            };
            if d.id == INTERACT && (i.panel || d.age >= INTERACT_TICKS) {
                (d.from, d.phase, d.age) = (level(d), Phase::Down, 0);
            } else if ended {
                (d.phase, d.age) = (Phase::DownWait, 0);
            }
        }
        Phase::DownWait => {
            if d.shown >= HOLD_TICKS {
                (d.phase, d.age) = (Phase::DownPause, 0);
            }
        }
        Phase::DownPause => {
            if d.age >= HOLD_TICKS {
                (d.from, d.phase, d.age) = (level(d), Phase::Down, 0);
            }
        }
        Phase::Down => {
            if d.age >= FADE_TICKS {
                reset();
            }
        }
        Phase::Idle => {}
    }
}
/// Icon centre and label left edge, from the display's layout at the HUD's 14 px a unit: `ActionButton` at
/// (-1.47, -6.9), the `Text` anchored at (10.55, -6.85) left aligned; the `Backboard` (black_fader, 126 x 128
/// px at 33.6 px a unit, scaled 2.958 x 0.615, alpha 0.422) about 155 x 33 px under both.
const ICON: (i16, i16) = (139, 217);
const LABEL_X: i16 = 168;
const BAND: (i16, i16, i16, i16) = (90, 246, 201, 33);
const BAND_LEVEL: u16 = 108;

/// The display for this frame, after the rest of the panel.
#[inline(never)]
pub fn prepare(paused: bool) {
    let d = display();
    let gain = level(d);
    if paused || gain == 0 {
        return;
    }
    hud_shade(BAND.0, BAND.1, BAND.2, BAND.3, (BAND_LEVEL * u16::from(gain) / 128) as u8);
    let shade = |v: u16| (v * u16::from(gain) / 128) as u8;
    let (x, y) = ICON;
    // The button: a light disc (three boxes) with the action's mark in black.
    let disc = (shade(200), shade(200), shade(200));
    hud_box(x - 5, y - 7, 11, 15, disc);
    hud_box(x - 7, y - 5, 15, 11, disc);
    hud_box(x - 6, y - 6, 13, 13, disc);
    let ink = (0, 0, 0);
    match d.id {
        // Square: an outline.
        ATTACK => {
            hud_box(x - 3, y - 3, 7, 1, ink);
            hud_box(x - 3, y + 3, 7, 1, ink);
            hud_box(x - 3, y - 2, 1, 5, ink);
            hud_box(x + 3, y - 2, 1, 5, ink);
        }
        // Cross: two strokes of three steps each way.
        JUMP => {
            hud_box(x - 3, y - 3, 2, 2, ink);
            hud_box(x + 2, y - 3, 2, 2, ink);
            hud_box(x - 1, y - 1, 3, 3, ink);
            hud_box(x - 3, y + 2, 2, 2, ink);
            hud_box(x + 2, y + 2, 2, 2, ink);
        }
        // Circle: a ring of four boxes.
        FOCUS => {
            hud_box(x - 2, y - 4, 5, 1, ink);
            hud_box(x - 2, y + 4, 5, 1, ink);
            hud_box(x - 4, y - 2, 1, 5, ink);
            hud_box(x + 4, y - 2, 1, 5, ink);
        }
        // The d-pad's up (Interact) or down (Look Down): an arrow.
        _ => {
            let up = d.id == INTERACT;
            let s = |dy: i16| if up { y + dy } else { y - dy };
            hud_box(x, s(-4) - if up { 0 } else { 1 }, 1, 2, ink);
            hud_box(x - 1, s(-2) - if up { 0 } else { 1 }, 3, 2, ink);
            hud_box(x - 2, s(0) - if up { 0 } else { 1 }, 5, 1, ink);
            hud_box(x, s(1) - if up { 0 } else { 3 }, 1, 4, ink);
        }
    }
    hud_text(LABEL_X, y - 7, LABELS[d.id as usize], gain);
}
