//! The HUD's messages. Slot `CORNER` is the source's lower-left message (`Journal Update Msg`, `Map Get Msg`,
//! `Map Update Msg`): one line over a soft backboard, faded up, held, then faded down. A new one replaces the one
//! up (the map's `Init` sends DESTROY JOURNAL MSG; the journal's restarts itself). Slot `CENTRE` is the bench's
//! `Charm Equip Msg` (Bench Control `Charm Prompt?`), its lines with no board, which can stand beside a corner
//! message as the two prefabs do. `LEVEL LOADED` ends both.
//!
//! The corner prefabs' `Init` puts them at (-11.91, -6.22) under the HUD camera, 3.58 units in from the left of the
//! 16:9 view. The port's 4:3 view would cut that off, so the message keeps that distance from the view's left
//! edge, at the HUD's 14 px a unit. The text and backboards fade up over their `Up Time` 0.3 s and down over their
//! `Down Time` 0.2 s; a corner message ends 1 s after `Down`. The journal book closes on its own
//! animation clock. The map quill is still absent and the font is drawn at one size.

/// The corner prefab's root on screen.
pub const AT: (i16, i16) = (50, 207);
/// Backboard Large (pop_up_backboard, 2 x 0.88 units, x5.99 x4.15, alpha 0.703, 2.82 right and 0.12 down), Backboard
/// Small (pop_up_backboard_circ, 1.05 x 1 units, x3.62 at the root, the message at 0.8 once seen) and Map Update
/// Msg's Backboard Large under its 0.7 root: left, right, top, height.
const BOARDS: [(i16, i16, i16, i16); 3] = [(6, 174, 184, 51), (29, 71, 187, 41), (19, 137, 191, 36)];
pub const LARGE: u8 = 1;
pub const SMALL: u8 = 2;
pub const UPDATE: u8 = 3;
const BOOK: u8 = 4;
const FULL: u8 = 8;

pub const fn book_board(full: bool, seen: bool) -> u8 {
    (if seen { SMALL } else { LARGE }) | BOOK | if full { FULL } else { 0 }
}

/// resources.assets 21779. Hold the last open frame, then play the
/// selected closing clip to its blank last frame independently of text.
fn book_frame(board: u8, age: i16, hold: u16) -> Option<u8> {
    if board & BOOK == 0 || age < 0 { return None; }
    let age = age as u16;
    let full = board & FULL != 0;
    if age < hold {
        return Some(if full { 17 + (age / 3).min(8) as u8 } else { (age / 3).min(13) as u8 });
    }
    let down = age - hold;
    if full {
        (down < 18).then(|| 26 + (down / 3) as u8)
    } else {
        (down < 15).then(|| 14 + (down / 5) as u8)
    }
}

pub fn book() -> Option<u8> {
    let (msg, age) = unsafe { (*(&raw const MSG))[CORNER] }?;
    book_frame(msg.board, age, msg.hold)
}
const BOARD_LEVEL: u16 = 90;
const UP: u16 = 18;
const DOWN: u16 = 12;
const END: u16 = 60;
pub const CORNER: usize = 0;
pub const CENTRE: usize = 1;

#[derive(Clone, Copy)]
pub struct Msg {
    /// Lines split by `\n`, each centred on `x`.
    pub line: &'static str,
    /// The text's centre and its first line's top, px.
    pub x: i16,
    pub y: i16,
    /// Ticks from the start of `Up` to `Down`.
    pub hold: u16,
    /// LARGE, SMALL, UPDATE, or 0 for none, optionally with journal flags.
    pub board: u8,
}
/// Each slot's message, and ticks since its `Up` began (it starts below zero for a message whose `Init` waits a
/// frame).
static mut MSG: [Option<(Msg, i16)>; 2] = [None, None];

/// A corner message `dx` right of the root, at the root's text line.
pub const fn corner(line: &'static str, dx: i16, hold: u16, board: u8) -> Msg {
    Msg { line, x: AT.0 + dx, y: AT.1 - 7, hold, board }
}
/// Raise `msg` in `slot`, `delay` ticks before its `Up` (1 for an `Init` that waits a NextFrameEvent).
pub fn show(slot: usize, msg: Msg, delay: i16) {
    unsafe { MSG[slot] = Some((msg, -delay)) };
}
/// Start `slot`'s `Down` within `ticks`, unless it is due sooner (`Bench Down`'s 1 s, or at once).
pub fn end_in(slot: usize, ticks: u16) {
    unsafe {
        if let Some((m, age)) = &mut (*(&raw mut MSG))[slot] {
            let at = (*age).max(0) as u16 + ticks;
            if at < m.hold {
                m.hold = at;
            }
        }
    }
}
/// One simulation tick; `scene_changed` is `LEVEL LOADED`.
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
pub fn tick(scene_changed: bool) {
    for slot in unsafe { &mut *(&raw mut MSG) } {
        if let Some((m, age)) = slot {
            if scene_changed || *age >= (m.hold + END) as i16 {
                *slot = None;
            } else {
                *age += 1;
            }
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
/// The message up in `slot`, for tests and routes.
pub fn up(slot: usize) -> Option<&'static str> {
    unsafe { (*(&raw const MSG))[slot].map(|(m, _)| m.line) }
}
/// The messages for this frame, after the rest of the panel.
#[cfg(not(test))]
#[inline(never)]
pub fn prepare(paused: bool) {
    if paused {
        return;
    }
    for slot in 0..2 {
        if let Some((m, age)) = unsafe { (*(&raw const MSG))[slot] } {
            draw(&m, age);
        }
    }
}
/// One message's board and lines, out of line: the two slots' loop would carry two copies.
#[cfg(not(test))]
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
fn draw(m: &Msg, age: i16) {
    let g = gain(age, m.hold);
    if g != 0 {
        if let Some(b) = BOARDS.get(usize::from(m.board & 3).wrapping_sub(1)) {
            crate::dialogue::hud_shade(b.0, b.1, b.2, b.3, (BOARD_LEVEL * u16::from(g) / 128) as u8);
        }
    }
    if m.board & BOOK != 0 {
        crate::journal::draw_book();
    }
    if g == 0 {
        return;
    }
    // Lines split at each `\n` by hand: `str::split` brings its generic searcher.
    let (bytes, mut y, mut from) = (m.line.as_bytes(), m.y, 0);
    for at in 0..=bytes.len() {
        if at == bytes.len() || bytes[at] == b'\n' {
            let line = &m.line[from..at];
            crate::dialogue::hud_text(m.x - crate::dialogue::width(line) / 2, y, line, g);
            y += 12;
            from = at + 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn book_clips_time_all_32_poses_and_do_not_reappear_on_map_messages() {
        for (seen, hold) in [(false,255u16), (true,180)] {
            for (full,base,up,down,step) in [(false,0,14,3,5),(true,17,9,6,3)] {
                let at=|age| book_frame(book_board(full,seen),age,hold);
                assert_eq!(at(-1),None);
                for i in 0..hold as i16 {
                    assert_eq!(at(i),Some(base+(i/3).min(up-1) as u8));
                }
                for i in 0..down*step {
                    assert_eq!(at(hold as i16+i),Some(base+up as u8+(i/step) as u8));
                }
                assert_eq!(at(hold as i16+down*step),None);
            }
            assert_eq!(book_frame(LARGE,1,hold),None);
            assert_eq!(book_frame(UPDATE,1,hold),None);
        }
    }
    fn slot(s: usize) -> (Msg, i16) {
        unsafe { (*(&raw const MSG))[s].unwrap() }
    }
    #[test]
    fn messages_fade_up_hold_fade_down_end_and_end_early() {
        let hold = 255;
        assert_eq!(gain(-1, hold), 0);
        assert_eq!(gain(0, hold), 0);
        assert_eq!(gain(UP as i16, hold), 128);
        assert_eq!(gain(hold as i16 - 1, hold), 128);
        assert!(gain(hold as i16 + 6, hold) < 128);
        assert_eq!(gain((hold + DOWN) as i16, hold), 0);
        show(CORNER, corner("x", 0, hold, LARGE), 1);
        let mut ticks = 0;
        while up(CORNER).is_some() {
            tick(false);
            ticks += 1;
        }
        assert_eq!(ticks, 1 + hold + END + 1);
        show(CORNER, corner("y", 0, hold, SMALL), 0);
        show(CENTRE, corner("z", 0, 270, 0), 0);
        tick(true);
        assert!(up(CORNER).is_none() && up(CENTRE).is_none(), "LEVEL LOADED ends both");
        // One test: the slots are statics, and a parallel test would race this one for them.
        // The bench reminder goes down 1 s after the Knight gets up, or at once on a press.
        show(CENTRE, corner("r", 0, 270, 0), 0);
        for _ in 0..30 {
            tick(false);
        }
        end_in(CENTRE, 60);
        assert_eq!(slot(CENTRE).0.hold, 90);
        // An end due later does not push it back; an earlier one brings it forward.
        show(CENTRE, corner("r", 0, 270, 0), 0);
        end_in(CENTRE, 0);
        assert_eq!(slot(CENTRE).0.hold, 0);
        end_in(CENTRE, 60);
        assert_eq!(slot(CENTRE).0.hold, 0);
    }
}
