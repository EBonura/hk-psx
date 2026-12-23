//! The actions a prompt can show and the physical button each one is bound to: the one table the guest
//! draws controller icons from (pad_icon.rs) and the host bakes their tiles from (host/hk-cook pad_icons.rs).
//! No dependencies, so both sides include this file as it is.
//!
//! A string embeds an icon as one byte, `TOKEN` plus the action's number (14 to 30): below the font's first
//! character, and clear of the tab, line feed and carriage return the cook's wrapping reads as space. It
//! draws the SDK's colour tile. A dialogue box draws the ink tile instead (the font's own palette), which
//! its code asks for by action. The icon stands where the button's name stood; the words around it keep
//! the action's label.

pub const JUMP: u8 = 1;
pub const ATTACK: u8 = 2;
/// Tap casts, hold focuses.
pub const CAST: u8 = 3;
pub const DASH: u8 = 4;
pub const SUPER_DASH: u8 = 5;
pub const DREAM_NAIL: u8 = 6;
pub const QUICK_MAP: u8 = 7;
pub const QUICK_CAST: u8 = 8;
pub const INVENTORY: u8 = 9;
pub const PAUSE: u8 = 10;
/// The direction actions: up also inspects and aims the nail and the Wraiths, down looks down, pogoes and dives.
pub const UP: u8 = 11;
pub const DOWN: u8 = 12;
pub const LEFT: u8 = 13;
pub const RIGHT: u8 = 14;
/// The inventory's pane to the left and to the right.
pub const PANE_LEFT: u8 = 15;
pub const PANE_RIGHT: u8 = 16;
/// Moving with the left analogue stick (the axis, not its click): input.rs `poll_bits` folds the left
/// stick into the four direction actions, so a line that prompts movement shows it beside the D-pad's.
pub const MOVE: u8 = 17;
/// Added to an action's number: its token in a string.
pub const TOKEN: u8 = 13;
/// What an icon adds to a line's width: the 12 px tile and a pixel on each side.
pub const ADVANCE: i16 = 14;

/// The slots a tile can be baked for: the pad's sixteen buttons by bit number, then the two analogue
/// sticks as axes (the SDK's sticks.rs `Stick::Left` and `Stick::Right`).
pub const STICK_LEFT: u8 = 16;
pub const STICK_RIGHT: u8 = 17;
pub const SLOTS: usize = 18;
/// The slot each action is on: the pad's bit number of its button (psx_pad::button's order, which is the
/// order of the SDK's `buttons::ALL`), or a stick; entry 0 is no action. The game has no remapping: input.rs `bind` holds the
/// same buttons and pad_icon.rs fails the build if the two differ.
pub const BIT: [u8; 18] = [
    0xff, // none
    14,   // JUMP: Cross
    15,   // ATTACK: Square
    13,   // CAST: Circle
    9,    // DASH: R2
    8,    // SUPER_DASH: L2
    12,   // DREAM_NAIL: Triangle
    10,   // QUICK_MAP: L1
    11,   // QUICK_CAST: R1
    0,    // INVENTORY: Select
    3,    // PAUSE: Start
    4,    // UP
    6,    // DOWN
    7,    // LEFT
    5,    // RIGHT
    10,   // PANE_LEFT: L1
    11,   // PANE_RIGHT: R1
    STICK_LEFT, // MOVE
];
/// The actions some dialogue box shows, which need the ink tile as well: the first map's "HOLD" line
/// (mapper.rs `first_map_prompt`).
pub const INKED: [u8; 1] = [QUICK_MAP];
