//! The menus' own lines, every one the original's (host/menus_text.py): the Inventory pane's items, the panes'
//! names, the purchase and quit questions, the mask shard and vessel fragment screen, the first charm's tutorial,
//! the NPC title cards, the shops' sold-out conversations, Salubra's not-enough-charms lines and the pause options.

/// One Inventory pane row (`UI Inventory`'s `Build Equipment List`): shown while `min <= field <= max`, `also` is
/// set and `unless` is not (`INV_NONE`: no test). `field` is a `player_data` id, or `INV_GEO` for the wallet;
/// `count` draws the value after the name.
pub struct InvItem {
    pub name: &'static str,
    pub desc: &'static [&'static str],
    pub field: u8,
    pub min: u8,
    pub max: u8,
    pub also: u8,
    pub unless: u8,
    pub count: bool,
}
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../data/menus_text.rs"));
const _: () = assert!(INV_PAGE_GLYPHS <= crate::dialogue::CAP, "the Inventory pane outgrows the panel packets");

/// The NPC title this scene's conversation raises (`Area Title`, `NPC Title` true): super, main and sub lines.
/// A row naming the speaker wins over the scene's row for anyone (object 0).
#[inline(never)]
#[cfg_attr(target_arch = "mips", optimize(size))]
pub fn npc_title(scene: usize, speaker: Option<u32>) -> Option<&'static [&'static str; 3]> {
    let mut any = None;
    for (s, n, t) in NPC_TITLES {
        if usize::from(*s) != scene {
            continue;
        }
        if Some(*n) == speaker {
            return Some(t);
        }
        if *n == 0 {
            any = Some(t);
        }
    }
    any
}

/// `Charm Tutorial Msg`'s wait before a press counts (`Tute`: 4.5 s, at the simulation's 60 ticks a second).
const TUTE_TICKS: u16 = 270;
/// The shard and fragment screens' guard against the press that bought or took the piece: the port's, not the
/// source's (its `Heart Container UI` timeline is not reproduced).
const PIECE_TICKS: u16 = 30;
/// `Heart Container UI`: the shards now held (0 to 3), or a fused mask.
#[cfg(not(test))]
pub fn shard_screen(shards: u8, fused: bool) {
    let (i, lit) = if fused { (4, 4) } else { (usize::from(shards.min(3)), shards.min(3)) };
    let (name, lines) = SHARD_SCREEN[i];
    crate::dialogue::card_hold(name, lines, PIECE_TICKS, (lit, 4));
}
/// The vessel fragment screen: the fragments now held (0 to 2), or a fused vessel.
#[cfg(not(test))]
pub fn vessel_screen(fragments: u8, fused: bool) {
    let (i, lit) = if fused { (3, 3) } else { (usize::from(fragments.min(2)), fragments.min(2)) };
    let (name, lines) = VESSEL_SCREEN[i];
    crate::dialogue::card_hold(name, lines, PIECE_TICKS, (lit, 3));
}
/// `Charm Tutorial Msg`, for the first charm (`hasCharm` was false).
#[cfg(not(test))]
pub fn charm_tute() {
    crate::dialogue::card_hold(CHARM_TUTE[0], &CHARM_TUTE[1..], TUTE_TICKS, (0, 0));
}
