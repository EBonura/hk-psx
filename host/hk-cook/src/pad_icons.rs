//! The controller icons' baker. The tiles come from the SDK's prompt modules, `psx_font::buttons`
//! and `psx_font::sticks`, and from nowhere else: the 12 px tile of
//! every button and stick an action of game/src/pad_actions.rs is bound to, in the colour style, and in the ink style for the actions a
//! dialogue box shows. Main RAM cannot hold them, so they are baked into VRAM art the title uploads once.
//!
//! VRAM has no free rectangle a row of whole tiles fits, so a tile is three bands and the bands fill what is
//! free, all of it in the texture pages at y 256:
//! - `STRIP`, 64 x 4 halfwords at (320, 460), the rows under the font image: seven tiles, each three bands
//!   of 12 x 4 texels side by side;
//! - the columns of the area cards' strip (font_strip.rs `CARD_RECT`) that no card glyph uses: whole tiles,
//!   their three 12 x 4 bands one under the other;
//! - the font image's own blank columns (the four texels left of its cells and the texels right of them):
//!   tiles cut the other way, three bands of 4 x 12 texels one under the other in the column.
//!
//! Not everything the VRAM map called spare in the CLUT rows below y 480 is free: (320, 482) down holds the
//! Shade's, the abilities', the charms' and the props' palette rows (data/*.rs `CLUT_RECT`), and (368, 480) and
//! (368, 481) are the hero light's ramp and its palette, uploaded with the first room (game/src/hero_light.rs;
//! candidate c18 drew its tiles from there as palette stripes).
//!
//! The colour style's palette is the module's `CLUT`, in a row of that strip the hero light leaves, (368, 483)
//! (shared/hk-cache residency.rs `PAD_RECTS`, `HERO_LIGHT_RECT`): no scene palette slot. The ink style is coverage 0 to 15,
//! which is what the font's own palette is a ramp of (font_strip.rs `palette`), so an ink tile draws as a glyph
//! does. `data/pad-icons.hk` is the palette and `STRIP`; the guest's table is appended to
//! `data/font_layout.rs` (`PAD_BANDS`, by slot through `PAD_ROW`).
use crate::common::{err, Result};
use crate::font_strip::{CARD_PAGES, CARD_PAGE_W, CARD_RECT};

pub use psx_font::{buttons, sticks};

#[path = "../../../game/src/pad_actions.rs"]
#[allow(dead_code)]
pub mod actions;

use buttons::Style;

/// A tile's side in texels, the rows of a band, and the bands of a tile.
pub const TILE: usize = 12;
pub const BAND_ROWS: usize = 4;
pub const BANDS: usize = TILE / BAND_ROWS;
/// The texture pages' y, and their width in halfwords.
const PAGE_Y: usize = 256;
const PAGE_HALFWORDS: usize = 64;
/// x, y, width and height in halfwords.
pub const CLUT_RECT: (usize, usize, usize, usize) = (368, 483, 16, 1);
pub const STRIP: (usize, usize, usize, usize) = (320, 460, 64, 4);
/// The rectangles of `data/pad-icons.hk`, in its order.
pub const RECTS: [(usize, usize, usize, usize); 2] = [CLUT_RECT, STRIP];
/// The font image in VRAM (shared/hk-cache residency.rs `FONT_RECT`), and its columns the tiles may use where
/// they are blank: the texels left of the glyph cells and the first four right of them.
pub const FONT_RECT: (usize, usize, usize, usize) = (320, 360, 64, crate::font_strip::IMAGE_ROWS);
const FONT_COLUMNS: [usize; 2] =
    [0, crate::font_strip::GLYPH_U0 + crate::font_strip::PER_ROW * crate::font_strip::CELL_W];
/// Set in a band's page byte: the band is 4 texels by 12 rows and the tile's bands lie left to right.
pub const UPRIGHT: u8 = 0x80;
pub const BLOB_BYTES: usize = {
    let (mut n, mut i) = (0, 0);
    while i < RECTS.len() {
        n += RECTS[i].2 * RECTS[i].3 * 2;
        i += 1;
    }
    n
};

/// One band: the texture page's x in pages of 64 halfwords (with `UPRIGHT` for a 4 x 12 band), then u and v in
/// that page.
pub type Band = [u8; 3];
pub struct Baked {
    /// `data/pad-icons.hk`: `RECTS` one after the other.
    pub blob: Vec<u8>,
    /// Each baked tile's bands, top to bottom.
    pub bands: Vec<[Band; BANDS]>,
    /// By style (colour, ink) and slot (pad bit, then the sticks: `actions::SLOTS`), the tile's row in `bands`;
    /// 255 where none is baked.
    pub rows: [[u8; actions::SLOTS]; 2],
}

/// The tiles the game needs, as (style, slot): the colour tile of every bound button and stick in slot
/// order, then the ink tile of the ones `actions::INKED` are on.
pub fn required() -> Vec<(Style, usize)> {
    let mut colour = [false; actions::SLOTS];
    for &bit in &actions::BIT[1..] {
        colour[usize::from(bit)] = true;
    }
    let mut out: Vec<(Style, usize)> = (0..actions::SLOTS).filter(|&b| colour[b]).map(|b| (Style::Colour, b)).collect();
    let mut ink = [false; actions::SLOTS];
    for &action in &actions::INKED {
        ink[usize::from(actions::BIT[usize::from(action)])] = true;
    }
    out.extend((0..actions::SLOTS).filter(|&b| ink[b]).map(|b| (Style::Ink, b)));
    out
}

/// The palette and every tile the bake can take, for the build's cook cache keys: the modules are the SDK's,
/// outside the sources those keys hash.
pub fn picture_bytes() -> Vec<u8> {
    let mut out: Vec<u8> = buttons::CLUT.iter().flat_map(|e| e.to_le_bytes()).collect();
    for style in [Style::Colour, Style::Ink] {
        for bit in 0..actions::SLOTS {
            out.extend(export(style, bit));
        }
    }
    out
}

/// The module's 12 px tile as one palette index per texel, row by row.
pub fn export(style: Style, bit: usize) -> [u8; TILE * TILE] {
    let words = match bit {
        b if b == usize::from(actions::STICK_LEFT) => sticks::Stick::Left.px12(style),
        b if b == usize::from(actions::STICK_RIGHT) => sticks::Stick::Right.px12(style),
        b => buttons::ALL[b].px12(style),
    };
    let mut out = [0u8; TILE * TILE];
    for (y, row) in words.iter().enumerate() {
        for x in 0..TILE {
            out[y * TILE + x] = ((row[x / 4] >> ((x % 4) * 4)) & 15) as u8;
        }
    }
    out
}

/// A scratch VRAM the size of the console's, in halfwords, to place bands in and read them back from.
struct Vram(Vec<u16>);
impl Vram {
    fn new() -> Self {
        Self(vec![0; 1024 * 512])
    }
    fn put(&mut self, page: usize, u: usize, v: usize, index: u8) {
        let at = (PAGE_Y + v) * 1024 + page * PAGE_HALFWORDS + u / 4;
        let shift = (u % 4) * 4;
        self.0[at] = self.0[at] & !(15 << shift) | (u16::from(index) << shift);
    }
    fn get(&self, page: usize, u: usize, v: usize) -> u8 {
        ((self.0[(PAGE_Y + v) * 1024 + page * PAGE_HALFWORDS + u / 4] >> ((u % 4) * 4)) & 15) as u8
    }
    fn upload(&mut self, (x, y, w, h): (usize, usize, usize, usize), bytes: &[u8]) {
        assert_eq!(bytes.len(), w * h * 2);
        for (i, pair) in bytes.chunks_exact(2).enumerate() {
            self.0[(y + i / w) * 1024 + x + i % w] = u16::from_le_bytes([pair[0], pair[1]]);
        }
    }
    fn bytes(&self, (x, y, w, h): (usize, usize, usize, usize)) -> Vec<u8> {
        (0..h).flat_map(|r| (0..w).flat_map(move |c| self.0[(y + r) * 1024 + x + c].to_le_bytes())).collect()
    }
}

/// A band whose first texel is `texel` texels right of halfword (`x`, `y`), lying (12 x 4) or upright (4 x 12).
fn band_at(x: usize, y: usize, texel: usize, upright: bool) -> Result<Band> {
    let page = x / PAGE_HALFWORDS;
    let u = (x % PAGE_HALFWORDS) * 4 + texel;
    let (w, h) = if upright { (BAND_ROWS, TILE) } else { (TILE, BAND_ROWS) };
    if y < PAGE_Y || u + w > 256 || y - PAGE_Y + h > 256 {
        return err("a controller icon band leaves its texture page");
    }
    Ok([page as u8 | if upright { UPRIGHT } else { 0 }, u as u8, (y - PAGE_Y) as u8])
}
/// Where texel (`x`, `y`) of a tile is in VRAM, through its bands: page, u, v.
pub fn texel_of(place: &[Band; BANDS], x: usize, y: usize) -> (usize, usize, usize) {
    let upright = place[0][0] & UPRIGHT != 0;
    let (band, dx, dy) = if upright { (&place[x / BAND_ROWS], x % BAND_ROWS, y) } else { (&place[y / BAND_ROWS], x, y % BAND_ROWS) };
    (usize::from(band[0] & !UPRIGHT), usize::from(band[1]) + dx, usize::from(band[2]) + dy)
}
fn rect_of(r: (u16, u16, u16, u16)) -> (usize, usize, usize, usize) {
    (usize::from(r.0), usize::from(r.1), usize::from(r.2), usize::from(r.3))
}

/// Bake `required()`. `font` is the font image's texels (`font_strip::Strip::blob` after its palette), `card`
/// the area cards' strip (`font_strip::Cards::blob`) and `card_free` its 1280 texel columns no card glyph
/// touches: the tiles `STRIP` cannot hold go to those columns and to the font image's blank ones.
pub fn bake(font: &mut [u8], card: &mut [u8], card_free: &[bool]) -> Result<Baked> {
    let tiles = required();
    let card_rect = rect_of(CARD_RECT);
    if card_free.len() != CARD_PAGES * CARD_PAGE_W
        || card.len() != card_rect.2 * card_rect.3 * 2
        || font.len() != FONT_RECT.2 * FONT_RECT.3 * 2
    {
        return err("the font image or the card strip is not the size the controller icons expect");
    }
    let mut vram = Vram::new();
    vram.upload(card_rect, card);
    vram.upload(FONT_RECT, font);
    // Every place a tile can go, in the order they fill.
    let mut places: Vec<[Band; BANDS]> = Vec::new();
    for k in 0..STRIP.2 * 4 / TILE / BANDS {
        let mut t = [[0; 3]; BANDS];
        for (b, band) in t.iter_mut().enumerate() {
            *band = band_at(STRIP.0, STRIP.1, (k * BANDS + b) * TILE, false)?;
        }
        places.push(t);
    }
    let mut x = 0;
    while x + TILE <= card_free.len() {
        if x / CARD_PAGE_W != (x + TILE - 1) / CARD_PAGE_W {
            x = (x / CARD_PAGE_W + 1) * CARD_PAGE_W;
        } else if let Some(taken) = (0..TILE).rev().find(|&i| !card_free[x + i]) {
            x += taken + 1;
        } else {
            let mut t = [[0; 3]; BANDS];
            for (b, band) in t.iter_mut().enumerate() {
                *band = band_at(card_rect.0 + x / 4, card_rect.1 + b * BAND_ROWS, x % 4, false)?;
            }
            places.push(t);
            x += TILE;
        }
    }
    // The font image's blank columns: upright bands wherever four texels by twelve rows hold no ink.
    let font_page = FONT_RECT.0 / PAGE_HALFWORDS;
    let mut upright = Vec::new();
    for u0 in FONT_COLUMNS {
        let mut row = 0;
        while row + TILE <= FONT_RECT.3 {
            let v0 = FONT_RECT.1 - PAGE_Y + row;
            let blank = (0..TILE).all(|y| (0..BAND_ROWS).all(|x| vram.get(font_page, u0 + x, v0 + y) == 0));
            if blank {
                upright.push(band_at(FONT_RECT.0, FONT_RECT.1 + row, u0, true)?);
                row += TILE;
            } else {
                row += 1;
            }
        }
    }
    for t in upright.chunks_exact(BANDS) {
        places.push([t[0], t[1], t[2]]);
    }
    if places.len() < tiles.len() {
        return err(format!("{} controller icons asked, VRAM has room for {}", tiles.len(), places.len()));
    }
    for (i, e) in buttons::CLUT.iter().enumerate() {
        vram.0[CLUT_RECT.1 * 1024 + CLUT_RECT.0 + i] = *e;
    }
    let mut rows = [[255u8; actions::SLOTS]; 2];
    let mut bands = Vec::new();
    for (row, (&(style, bit), place)) in tiles.iter().zip(&places).enumerate() {
        let texels = export(style, bit);
        for y in 0..TILE {
            for x in 0..TILE {
                let (page, u, v) = texel_of(place, x, y);
                vram.put(page, u, v, texels[y * TILE + x]);
            }
        }
        rows[usize::from(style == Style::Ink)][bit] = row as u8;
        bands.push(*place);
    }
    card.copy_from_slice(&vram.bytes(card_rect));
    font.copy_from_slice(&vram.bytes(FONT_RECT));
    let blob: Vec<u8> = RECTS.iter().flat_map(|&r| vram.bytes(r)).collect();
    assert_eq!(blob.len(), BLOB_BYTES);
    let baked = Baked { blob, bands, rows };
    verify(&baked, font, card)?;
    Ok(baked)
}

/// What the guest will sample: upload `baked.blob`, the font image and the card strip as the title does, read
/// every baked tile back through its bands and compare it with the module's export, and the palette with `CLUT`.
pub fn verify(baked: &Baked, font: &[u8], card: &[u8]) -> Result<()> {
    let mut vram = Vram::new();
    vram.upload(rect_of(CARD_RECT), card);
    vram.upload(FONT_RECT, font);
    let mut at = 0;
    for rect in RECTS {
        let len = rect.2 * rect.3 * 2;
        vram.upload(rect, &baked.blob[at..at + len]);
        at += len;
    }
    for (i, e) in buttons::CLUT.iter().enumerate() {
        if vram.0[CLUT_RECT.1 * 1024 + CLUT_RECT.0 + i] != *e {
            return err("the controller icons' palette is not the module's CLUT");
        }
    }
    let tiles = required();
    if baked.bands.len() != tiles.len() {
        return err("the controller icon table does not hold every required tile");
    }
    for (style, bit) in tiles {
        let row = baked.rows[usize::from(style == Style::Ink)][bit];
        let Some(place) = baked.bands.get(usize::from(row)) else {
            return err(format!("no tile for slot {bit} in {style:?}"));
        };
        let want = export(style, bit);
        for y in 0..TILE {
            for x in 0..TILE {
                let (page, u, v) = texel_of(place, x, y);
                if vram.get(page, u, v) != want[y * TILE + x] {
                    return err(format!("the baked tile of slot {bit} in {style:?} is not the module's"));
                }
            }
        }
    }
    Ok(())
}

/// The guest's table, appended to `data/font_layout.rs`.
pub fn rust(baked: &Baked) -> String {
    let rects: Vec<String> = RECTS.iter().map(|r| format!("({}, {}, {}, {})", r.0, r.1, r.2, r.3)).collect();
    let row = |r: &[u8; actions::SLOTS]| r.iter().map(u8::to_string).collect::<Vec<_>>().join(", ");
    let bands: Vec<String> = baked
        .bands
        .iter()
        .map(|t| format!("[{}]", t.iter().map(|b| format!("[{}, {}, {}]", b[0], b[1], b[2])).collect::<Vec<_>>().join(", ")))
        .collect();
    format!(
        "/// The controller icons (host/hk-cook/src/pad_icons.rs, from game/sdk/buttons.rs): `data/pad-icons.hk` is these\n\
         /// rectangles one after the other, x, y, width and height in halfwords; the first is the colour palette.\n\
         pub const PAD_BYTES: usize = {bytes};\n\
         pub const PAD_RECTS: [(u16, u16, u16, u16); {n}] = [{rects}];\n\
         /// A tile is {tile} px square, in {count} bands: {tile} x {rows} one under the other, or {rows} x {tile} side by side\n\
         /// where the band's page byte has `PAD_UPRIGHT`.\n\
         pub const PAD_UPRIGHT: u8 = {upright};\n\
         pub const PAD_TILE: u16 = {tile};\n\
         pub const PAD_BAND_ROWS: u16 = {rows};\n\
         /// By style (colour, ink) and slot (pad bit, then the two sticks): the tile's row of `PAD_BANDS`, 255 where\n\
         /// none is baked.\n\
         pub const PAD_ROW: [[u8; {slots}]; 2] = [[{colour}], [{ink}]];\n\
         /// Each tile's bands, in order: the texture page's x in pages of 64 halfwords (its y is 256), u and v.\n\
         pub static PAD_BANDS: [[[u8; 3]; {count}]; {tiles}] = [{bands}];\n",
        bytes = baked.blob.len(),
        n = RECTS.len(),
        slots = actions::SLOTS,
        upright = UPRIGHT,
        rects = rects.join(", "),
        tile = TILE,
        count = BANDS,
        rows = BAND_ROWS,
        colour = row(&baked.rows[0]),
        ink = row(&baked.rows[1]),
        tiles = baked.bands.len(),
        bands = bands.join(", "),
    )
}
