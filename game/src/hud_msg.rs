//! The HUD's lower-left messages (the source's `Journal Update Msg`, `Map Get Msg` and `Map Update Msg`): one
//! line of text over a soft backboard, faded up, held, then faded down. A new one replaces the one up (the map's
//! `Init` sends DESTROY JOURNAL MSG; the journal's restarts itself), and `LEVEL LOADED` ends it.
//!
//! Each prefab's `Init` sets its position to (-11.91, -6.22) under the HUD camera, 3.58 units in from the left of
//! the 16:9 view. The port's 4:3 view would cut that off, so the message keeps that distance from the view's left
//! edge, at the HUD's 14 px a unit. The text and backboards fade up over their `Up Time` 0.3 s and down over their
//! `Down Time` 0.2 s; the message ends 1 s after `Down`. The animations beside the text (the journal's book, the
//! map's quill) and the prefabs' icons are not drawn; the font is drawn at one size.

/// The prefab's root on screen.
const AT: (i16, i16) = (50, 207);
/// Backboard Large (pop_up_backboard, 2 x 0.88 units, x5.99 x4.15, alpha 0.703, 2.82 right and 0.12 down) and
/// Backboard Small (pop_up_backboard_circ, 1.05 x 1 units, x3.62 at the root, the message at 0.8 once seen):
/// left, right, top, height.
const LARGE: (i16, i16, i16, i16) = (6, 174, 184, 51);
const SMALL: (i16, i16, i16, i16) = (29, 71, 187, 41);
const BOARD_LEVEL: u16 = 90;
const UP: u16 = 18;
const DOWN: u16 = 12;
const END: u16 = 60;

#[derive(Clone, Copy)]
pub struct Msg {
    pub line: &'static str,
    /// The text's centre right of the root, px (its `Text` anchored x times 14, times 0.8 once seen).
    pub text_dx: i16,
    /// Ticks from the start of `Up` to `Down`.
    pub hold: u16,
    pub small: bool,
}
/// The message up, and ticks since its `Up` began (it starts below zero for a message whose `Init` waits a frame).
static mut MSG: Option<(Msg, i16)> = None;

/// Raise `msg`, `delay` ticks before its `Up` (1 for an `Init` that waits a NextFrameEvent).
pub fn show(msg: Msg, delay: i16) {
    unsafe { MSG = Some((msg, -delay)) };
}
/// One simulation tick; `scene_changed` is `LEVEL LOADED`.
pub fn tick(scene_changed: bool) {
    unsafe {
        if let Some((m, age)) = MSG {
            MSG = (!scene_changed && age < (m.hold + END) as i16).then_some((m, age + 1));
        }
    }
}
/// Brightness 0 to 128 `age` ticks after `Up`.
pub const fn gain(age: i16, hold: u16) -> u8 {
    if age < 0 {
        0
    } else if (age as u16) < hold {
        (if age as u16 >= UP { 128 } else { age as u16 * 128 / UP }) as u8
    } else {
        let down = age as u16 - hold;
        (if down >= DOWN { 0 } else { (DOWN - down) * 128 / DOWN }) as u8
    }
}
/// Whether a message is up, for tests and routes.
pub fn up() -> Option<&'static str> {
    unsafe { MSG.map(|(m, _)| m.line) }
}
/// The message for this frame, after the rest of the panel.
#[cfg(not(test))]
#[inline(never)]
pub fn prepare(paused: bool) {
    let Some((m, age)) = (unsafe { MSG }) else {
        return;
    };
    let g = gain(age, m.hold);
    if paused || g == 0 {
        return;
    }
    let b = if m.small { SMALL } else { LARGE };
    crate::dialogue::hud_shade(b.0, b.1, b.2, b.3, (BOARD_LEVEL * u16::from(g) / 128) as u8);
    let x = AT.0 + m.text_dx - crate::dialogue::width(m.line) / 2;
    crate::dialogue::hud_text(x, AT.1 - 7, m.line, g);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_message_fades_up_holds_fades_down_and_ends() {
        let hold = 255;
        assert_eq!(gain(-1, hold), 0);
        assert_eq!(gain(0, hold), 0);
        assert_eq!(gain(UP as i16, hold), 128);
        assert_eq!(gain(hold as i16 - 1, hold), 128);
        assert!(gain(hold as i16 + 6, hold) < 128);
        assert_eq!(gain((hold + DOWN) as i16, hold), 0);
        show(Msg { line: "x", text_dx: 0, hold, small: false }, 1);
        let mut ticks = 0;
        while up().is_some() {
            tick(false);
            ticks += 1;
        }
        assert_eq!(ticks, 1 + hold + END + 1);
        show(Msg { line: "y", text_dx: 0, hold, small: true }, 0);
        tick(true);
        assert!(up().is_none(), "LEVEL LOADED ends it");
    }
}
