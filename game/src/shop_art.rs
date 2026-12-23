//! The shop window's art (hk-cook shop-art): the borders, the keeper's figurehead, the list's arrows and the shelf's
//! item sprites. All of it, texels included, rides the shop's code module (host/code_modules.py), so every call but
//! the key range is behind `modules::loaded(SHOP)`.
use crate::dialogue::{faded, raw_rect};
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../data/shop_art.rs"));

/// Animation-cache keys above the panel ornaments'.
pub const KEY_BASE: u16 = crate::dialogue_art::KEY_BASE + crate::dialogue_art::DIALOGUE_TILE_COUNT as u16;
const _: () = assert!(KEY_BASE as usize + SHOP_TILE_COUNT <= hk_cache::MAX_KEYS);
/// The tiles every counter shares, then a figurehead sheet and an icon sheet for each.
const SHARED: usize = 2 * BORDER_TILES;
const HEAD_SHEET: usize = SHARED;
const ICON_SHEET: usize = SHARED + HEADS.len();
const _: () = assert!(SHOP_TILE_COUNT == SHARED + 2 * HEADS.len() && HEADS.len() == crate::shop::COUNTERS.len());
/// Ids in the borrowed palette row above any journal entry's (journal.rs `borrow_clut`).
const CLUT_ID: u8 = 0xF0;
const _: () = assert!(crate::journal::ENTRY_COUNT < CLUT_ID as usize);
/// Whether this frame's working set carries the art.
static mut PREPARED: bool = false;

/// The tiles of `counter`'s window for the frame's working set; the window is drawn without its art when the view has
/// claimed the cache.
#[inline(never)]
pub fn append_needed(counter: usize, needed: &mut [u16], len: &mut usize) {
    unsafe { PREPARED = *len + SHARED + 2 <= needed.len() };
    if !prepared() {
        return;
    }
    let tiles = (0..SHARED).chain([HEAD_SHEET + counter, ICON_SHEET + counter]);
    for tile in tiles {
        needed[*len] = KEY_BASE + tile as u16;
        *len += 1;
    }
}
pub fn prepared() -> bool {
    unsafe { PREPARED }
}
/// One tile, row coded (row_code.rs, game/build.rs `code_linked_art`), for the animation cache's `upload_coded` with `SHOP_CODE`.
#[inline(never)]
pub fn coded(index: usize) -> Option<(&'static [u8], usize, u16, u16)> {
    let &(w, h, _) = SHOP_TILES.get(index)?;
    let len = (usize::from(w) + 3) / 4 * 2 * usize::from(h);
    let src = crate::linked_art::coded_tile(&crate::linked_art::SHOP_CODED, &crate::linked_art::SHOP_CODED_AT, index)?;
    Some((src, len, u16::from(w), u16::from(h)))
}
/// A `w` by `h` part of `tile` from (`u`, `v`), in the font's greys.
fn part(tile: usize, (u, v): (u8, u8), (w, h): (u8, u8), x: i16, y: i16) {
    let key = KEY_BASE + tile as u16;
    let (u0, v0) = crate::render::animation_uv(key);
    let clut = u32::from(psx_vram::Clut::new(320, 481).uv_word());
    let grey = u32::from(faded(0x80));
    // Added to the view, as a fading ornament is, so that it comes up from nothing rather than from black.
    let page = crate::render::animation_tpage_word(key) & !0x60 | 0x20;
    let color = psx_hw::gpu::packet::TEXTURED_RECT | psx_hw::gpu::packet::SEMI_TRANSPARENT | grey * 0x0001_0101;
    let uv = u32::from(u0 + u) | (u32::from(v0 + v) << 8) | (clut << 16);
    raw_rect(x, y, page, color, uv, u32::from(w) | (u32::from(h) << 16));
}
/// Where each cooked border (`WINDOW_W` wide, symmetric) splits for a wider window: its left end runs to `a`, its
/// middle ornament from `c` to `WINDOW_W - c`, the right end mirrors the left; between them lie plain rails, which a
/// wider window repeats from `RAIL` columns sampled at `r`. Fractions of the cooked width, read off the source's
/// `Shop_Border_top` and `Shop_Border_Bottom` frames (their curls end near a fifth, their ornaments start past a third).
const SPLIT: [(i16, i16, i16); 2] = [
    (WINDOW_W * 19 / 100, WINDOW_W * 37 / 100, WINDOW_W * 27 / 100),
    (WINDOW_W * 14 / 100, WINDOW_W * 37 / 100, WINDOW_W * 14 / 100),
];
const RAIL: i16 = 6;
/// Cooked columns [`from`, `to`) of border `which` drawn from `x`, clipped to [`lo`, `hi`).
fn columns(which: usize, (from, to): (i16, i16), x: i16, y: i16, (lo, hi): (i16, i16)) {
    for n in 0..BORDER_TILES {
        let tile = which * BORDER_TILES + n;
        let (w, h, dx) = SHOP_TILES[tile];
        let (start, end) = (i16::from(dx).max(from), (i16::from(dx) + i16::from(w)).min(to));
        let left = (x + start - from).max(lo);
        let right = (x + end - from).min(hi);
        if start < end && left < right {
            part(tile, ((left - x + from - i16::from(dx)) as u8, 0), ((right - left) as u8, h), left, y);
        }
    }
}
/// A border (0 the top, 1 the bottom) `width` wide with its left edge at `x`, unfurled from its middle to `reveal` of
/// 128: its two ends and its middle ornament as cooked, the rails between them repeated.
pub fn border(which: usize, x: i16, y: i16, width: i16, reveal: u8) {
    let half = ((i32::from(width) * i32::from(reveal) + 255) / 256) as i16;
    let (lo, hi) = (x + width / 2 - half, x + width / 2 + half);
    let (a, c, r) = SPLIT[which];
    let n = WINDOW_W;
    let middle = x + width / 2 - (n / 2 - c);
    let right_end = x + width - a;
    columns(which, (0, a), x, y, (lo, hi));
    columns(which, (c, n - c), middle, y, (lo, hi));
    columns(which, (n - a, n), right_end, y, (lo, hi));
    let after_middle = middle + n - 2 * c;
    let mut at = x + a;
    while at < middle {
        columns(which, (r, r + RAIL), at, y, (lo.max(at), hi.min(middle)));
        at += RAIL;
    }
    let mut at = after_middle;
    while at < right_end {
        columns(which, (n - r - RAIL, n - r), at, y, (lo.max(at), hi.min(right_end)));
        at += RAIL;
    }
}
/// The keeper's figurehead centred on `x`, standing on `bottom`.
pub fn head(counter: usize, x: i16, bottom: i16) {
    let (w, h) = HEADS[counter];
    part(HEAD_SHEET + counter, (0, 0), (w, h), x - i16::from(w) / 2, bottom - i16::from(h));
}
/// The list's arrow (0 up, 1 down) centred on `x`.
pub fn arrow(counter: usize, which: u8, x: i16, y: i16) {
    let v = HEADS[counter].1 + 1;
    part(HEAD_SHEET + counter, (which * (ARROW_W + 2), v), (ARROW_W, ARROW_H), x - i16::from(ARROW_W) / 2, y);
}
/// Item `index`'s sprite at (`x`, `y`), `size` pixels square.
pub fn icon(counter: usize, index: usize, x: i16, y: i16, size: i16, gain: u8) {
    let clut = crate::journal::borrow_clut(CLUT_ID + counter as u8, &ICON_PALETTES[counter * 32..counter * 32 + 32]);
    let key = KEY_BASE + (ICON_SHEET + counter) as u16;
    let (u, v) = crate::render::animation_uv(key);
    let cell = ICON_CELLS[index];
    crate::charms::icon_quad(key, (u + cell % 4 * 16, v + cell / 4 * 16), clut, (x, y), size, faded(gain));
}
