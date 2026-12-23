//! Controller icons: the SDK's prompt tiles (psx_font::buttons and sticks, baked by host/hk-cook/src/pad_icons.rs into
//! the art the title uploads) are the only picture of a button the game draws. A prompt names an ACTION
//! (pad_actions.rs); this module resolves it to the button it is bound to and to that button's tile. The two
//! text paths (dialogue.rs and the title's menu.rs) draw the tile where a string holds the action's token.
use crate::menu::state::{PAD_BANDS, PAD_BYTES, PAD_RECTS, PAD_ROW, PAD_UPRIGHT};
#[path = "pad_actions.rs"]
pub mod actions;
pub use actions::ADVANCE;

// One binding table: every action's bit in `actions::BIT` is the button input.rs binds it to, every action
// has its colour tile, and every action a dialogue box shows has its ink tile. A change on either side
// that the other does not follow stops the build here.
const _: () = {
    use crate::input::bind;
    use actions::*;
    use psx_pad::button;
    let pairs = [
        (JUMP, bind::JUMP),
        (ATTACK, bind::ATTACK),
        (CAST, bind::CAST),
        (DASH, bind::DASH),
        (SUPER_DASH, bind::SUPER_DASH),
        (DREAM_NAIL, bind::DREAM_NAIL),
        (QUICK_MAP, bind::QUICK_MAP),
        (QUICK_CAST, bind::QUICK_CAST),
        (INVENTORY, bind::INVENTORY),
        (PAUSE, bind::PAUSE),
        (UP, button::UP),
        (DOWN, button::DOWN),
        (LEFT, button::LEFT),
        (RIGHT, button::RIGHT),
        (PANE_LEFT, button::L1),
        (PANE_RIGHT, button::R1),
    ];
    assert!(pairs.len() + 2 == BIT.len());
    let mut i = 0;
    while i < pairs.len() {
        assert!(pairs[i].0 as usize == i + 1);
        assert!(1u16 << BIT[i + 1] == pairs[i].1);
        assert!(PAD_ROW[0][BIT[i + 1] as usize] != 255);
        i += 1;
    }
    let mut i = 0;
    while i < INKED.len() {
        assert!(PAD_ROW[1][BIT[INKED[i] as usize] as usize] != 255);
        i += 1;
    }
    // The left stick's axis, which input.rs `poll_bits` reads as the direction actions.
    assert!(MOVE as usize == BIT.len() - 1 && BIT[MOVE as usize] == STICK_LEFT);
    assert!(PAD_ROW[0][STICK_LEFT as usize] != 255);
    assert!(TOKEN + MOVE < 32);
};

/// The one byte string that draws `action`'s icon in a line of text.
pub fn token(action: u8) -> &'static str {
    const ALL: &str = "\x0e\x0f\x10\x11\x12\x13\x14\x15\x16\x17\x18\x19\x1a\x1b\x1c\x1d\x1e";
    const _: () = assert!(ALL.as_bytes()[0] == actions::TOKEN + 1 && ALL.len() == actions::BIT.len() - 1);
    &ALL[usize::from(action) - 1..usize::from(action)]
}
/// One band of a tile, ready to draw: where it goes from the tile's top left, its size, the texture page's
/// x and its u and v (the page's y is 256).
pub struct Piece {
    pub dx: i16,
    pub dy: i16,
    pub w: u16,
    pub h: u16,
    pub page_x: u16,
    pub u: u8,
    pub v: u8,
}
/// The tile of the button or stick `action` is bound to, in the ink style (the font's palette) or the
/// colour one (`CLUT`): band `i` of its three. A lying band is 12 texels by 4 rows and the next one goes
/// under it; an upright one (`PAD_UPRIGHT`) is 4 by 12 and the next one goes to its right.
#[inline(never)]
pub fn piece(action: u8, ink: bool, i: usize) -> Piece {
    let band = PAD_BANDS[usize::from(PAD_ROW[usize::from(ink)][usize::from(actions::BIT[usize::from(action)])])][i];
    let step = 4 * i as i16;
    let (dx, dy, w, h) = if band[0] & PAD_UPRIGHT != 0 { (step, 0, 4, 12) } else { (0, step, 12, 4) };
    Piece { dx, dy, w, h, page_x: u16::from(band[0] & !PAD_UPRIGHT) * 64, u: band[1], v: band[2] }
}
// The palette is where the VRAM map keeps a slot from the scenes for it (disc.rs holds the scenes to that).
const _: () = assert!(
    hk_cache::residency::PAD_RECTS[0].0 == PAD_RECTS[0].0 as usize
        && hk_cache::residency::PAD_RECTS[0].1 == PAD_RECTS[0].1 as usize
);
/// Where the colour tiles' palette is in VRAM.
pub const CLUT: (u16, u16) = (PAD_RECTS[0].0, PAD_RECTS[0].1);
/// Upload the baked art (`data/pad-icons.hk`, a part of the boot art chunk): the palette and the rectangles
/// of bands. The tiles in the card strip's spare columns arrive with the strip.
pub fn upload(data: &[u8]) {
    assert_eq!(data.len(), PAD_BYTES);
    let mut at = 0;
    for (x, y, w, h) in PAD_RECTS {
        let len = usize::from(w) * usize::from(h) * 2;
        psx_vram::upload_bytes(psx_vram::VramRect::new(x, y, w, h), &data[at..at + len]);
        at += len;
    }
}
