//! Item cards live in resident memory so the Cloak can hold the Knight while the
//! room gives back Hornet's fight modules and loads the dash art.
use super::npc_state;

pub(super) static mut CARD_NAME: &str = "";
pub(super) static mut CARD_LINES: &[&str] = &[];
static mut CARD_PREV: u16 = 0;
pub(super) static mut CARD_PIECES: (u8, u8) = (0, 0);
#[derive(Clone, Copy)]
enum CardPhase {
    Standard,
    GetItem,
    Closing,
}
static mut CARD_PHASE: CardPhase = CardPhase::Standard;
#[no_mangle]
pub static mut HK_CARD_HELD: u32 = 0;
/// Ticks before the next input or the end of the big item closing state.
#[no_mangle]
pub static mut HK_CARD_WAIT: u16 = 0;

/// The mask shard, vessel fragment and charm tutorial screens wait for a new press.
pub fn card_hold(
    name: &'static str,
    lines: &'static [&'static str],
    min_ticks: u16,
    pieces: (u8, u8),
) {
    unsafe {
        CARD_NAME = name;
        CARD_LINES = lines;
        CARD_PIECES = pieces;
        CARD_PREV = u16::MAX;
        CARD_PHASE = CardPhase::Standard;
        HK_CARD_WAIT = min_ticks;
        HK_CARD_HELD = 1;
    }
}

const ITEM_TOP_TICKS: u16 = 150;
const ITEM_BOT_AND_STOP_TICKS: u16 = 180 + 15;
// Top Up schedules spell_information_screen after 0.75 s.
const ITEM_SOUND_TICKS: u16 = 45;

/// Msg Control sends UP to the name in Top Up. Press, Msg 1, Msg 2 and
/// Button first receive UP in Bot Up. Keep the full panel height throughout.
#[inline]
pub(super) fn visible_lines() -> &'static [&'static str] {
    unsafe {
        if matches!(CARD_PHASE, CardPhase::GetItem) && HK_CARD_WAIT > ITEM_BOT_AND_STOP_TICKS {
            &[]
        } else {
            CARD_LINES
        }
    }
}

/// Shiny Control waits for GET ITEM MSG END. At 60 Hz, Msg Control
/// (sharedassets6.assets:1180) waits 2.5 s in Top Up, 3 s in Bot Up and 0.25 s
/// in Stop Up before Detect listens for a new cast, jump or attack.
pub fn get_item_card(lines: &'static [&'static str]) {
    let Some((name, body)) = lines.split_first() else {
        return;
    };
    card_hold(name, body, ITEM_TOP_TICKS + ITEM_BOT_AND_STOP_TICKS, (0, 0));
    unsafe { CARD_PHASE = CardPhase::GetItem };
}

const CARD_SQUARE: u16 = 0x8000;
/// A session reset can interrupt either the input wait or the closing phase.
/// The next card initializes all content and edge detection in card_hold.
pub(super) fn reset() {
    unsafe {
        HK_CARD_HELD = 0;
        HK_CARD_WAIT = 0;
    }
}

pub fn card_modal() -> bool {
    unsafe { HK_CARD_HELD != 0 }
}
/// Returns true on the tick that plays the big item's information cue.
pub fn card_tick(bits: u16) -> bool {
    if !card_modal() {
        return false;
    }
    unsafe {
        let pressed = bits & !CARD_PREV;
        CARD_PREV = bits;
        HK_CARD_WAIT = HK_CARD_WAIT.saturating_sub(1);
        if HK_CARD_WAIT != 0 {
            return matches!(CARD_PHASE, CardPhase::GetItem)
                && HK_CARD_WAIT == ITEM_TOP_TICKS + ITEM_BOT_AND_STOP_TICKS - ITEM_SOUND_TICKS;
        }
        if !matches!(CARD_PHASE, CardPhase::Closing) {
            if pressed & (npc_state::CROSS | npc_state::CIRCLE | CARD_SQUARE) == 0 {
                return false;
            }
            if matches!(CARD_PHASE, CardPhase::GetItem) {
                // Down waits one second before Done sends GET ITEM MSG END.
                CARD_PHASE = CardPhase::Closing;
                HK_CARD_WAIT = 60;
                return false;
            }
        }
        HK_CARD_HELD = 0;
    }
    false
}

#[cfg(test)]
mod item_card_tests {
    use super::*;

    #[test]
    fn cloak_waits_for_a_fresh_press_and_holds_until_done() {
        for button in [npc_state::CROSS, npc_state::CIRCLE, CARD_SQUARE] {
            get_item_card(&["Cloak", "Dash"]);
            assert!(visible_lines().is_empty());
            assert!(!card_tick(0));
            for tick in 2..=149 {
                assert_eq!(card_tick(button), tick == 45, "Top Up tick {tick}");
            }
            assert!(visible_lines().is_empty());
            card_tick(button);
            assert_eq!(visible_lines(), &["Dash"]);
            for _ in 150..344 {
                card_tick(button);
            }
            assert_eq!(unsafe { HK_CARD_WAIT }, 1);
            // Holding through Detect and beyond the old eight-second timeout does nothing.
            for _ in 0..600 {
                card_tick(button);
            }
            assert!(card_modal());
            card_tick(0);
            card_tick(button);
            assert_eq!(visible_lines(), &["Dash"]);
            for _ in 0..59 {
                assert!(!card_tick(0));
            }
            assert!(card_modal());
            card_tick(0);
            assert!(!card_modal());
        }
        // A new session must release the pad even during the indefinite wait.
        get_item_card(&["Cloak", "Dash"]);
        for _ in 0..345 {
            card_tick(0);
        }
        assert!(card_modal());
        reset();
        assert!(!card_modal());
        get_item_card(&["Cloak", "Dash"]);
        reset();
        assert_eq!(unsafe { HK_CARD_WAIT }, 0);
        card_hold("Charm", &["Description"], 345, (0, 0));
        assert_eq!(visible_lines(), &["Description"]);
        for _ in 0..345 {
            assert!(!card_tick(0));
        }
        // Standard screens still close on the press, without a Down state.
        card_hold("Shard", &[], 2, (1, 4));
        card_tick(0);
        card_tick(npc_state::CROSS);
        assert!(!card_modal());
    }
}
