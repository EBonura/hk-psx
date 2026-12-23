//! The controller prompts come from the SDK's `psx_font` modules and nowhere else.
use psx_font::buttons;

/// Every binding the game has resolves to a tile, in psx_pad bit order, in both styles and at the size the panels
/// use; index zero of a colour tile is transparent somewhere and every tile has ink.
#[test]
fn every_button_has_a_tile_in_both_styles() {
    use buttons::{Button, Style, ALL, CLUT};
    assert_eq!((ALL.len(), CLUT.len()), (16, 16));
    for (bit, button) in ALL.into_iter().enumerate() {
        assert_eq!(button.mask(), 1 << bit);
        assert_eq!(Button::from_mask(1 << bit), Some(button));
        for style in [Style::Colour, Style::Ink] {
            let tile = button.px16(style);
            let pixels = tile.iter().flatten().flat_map(|w| (0..4).map(move |i| (w >> (4 * i)) & 15));
            let (mut clear, mut inked) = (0, 0);
            for p in pixels {
                clear += u32::from(p == 0);
                inked += u32::from(p != 0);
            }
            assert!(clear != 0 && inked != 0, "{button:?} {style:?}");
        }
    }
    assert_eq!(Button::from_mask(3), None);
}

#[path = "../../../shared/hk-cache/src/residency.rs"]
#[allow(dead_code)]
mod residency;

/// A font image and a card strip with nothing in them, and ones whose glyph cells are all ink and whose strip a
/// glyph uses in every column but the last sixty.
fn sheets() -> [(Vec<u8>, Vec<u8>, Vec<bool>); 2] {
    use hk_cook::font_strip::{CARD_PAGES, CARD_PAGE_W, CARD_STRIP_BYTES, CELL_W, GLYPH_U0, IMAGE_ROWS, PER_ROW};
    let width = CARD_PAGES * CARD_PAGE_W;
    let mut busy = vec![false; width];
    busy[width - 60..].fill(true);
    let mut font = vec![0u8; IMAGE_ROWS * 128];
    for row in 0..IMAGE_ROWS {
        for u in GLYPH_U0..GLYPH_U0 + PER_ROW * CELL_W {
            font[row * 128 + u / 2] |= 9 << ((u % 2) * 4);
        }
    }
    [(vec![0; IMAGE_ROWS * 128], vec![0; CARD_STRIP_BYTES], vec![true; width]), (font, vec![0x5a; CARD_STRIP_BYTES], busy)]
}

/// The baker's tiles are the modules' exports, texel for texel, read back the way the guest samples them
/// (texture page, u, v of each band, lying or upright); the palette is the module's; the game's glyphs keep
/// their texels.
#[test]
fn baked_tiles_equal_the_modules_exports() {
    use hk_cook::pad_icons::{self, actions, buttons as baked_from, BANDS, BAND_ROWS, TILE, UPRIGHT};
    for (mut font, mut card, free) in sheets() {
        let (font_before, card_before) = (font.clone(), card.clone());
        let baked = pad_icons::bake(&mut font, &mut card, &free).expect("bake");
        pad_icons::verify(&baked, &font, &card).expect("verify");
        // The palette leads the blob, entry for entry.
        for (i, e) in baked_from::CLUT.iter().enumerate() {
            assert_eq!(&baked.blob[i * 2..i * 2 + 2], &e.to_le_bytes());
        }
        assert_eq!(baked_from::CLUT, buttons::CLUT);
        // Every action has its colour tile, the dialogue boxes' actions their ink tile, and nothing else is baked.
        let mut want = std::collections::BTreeSet::new();
        for action in 1..actions::BIT.len() {
            let bit = usize::from(actions::BIT[action]);
            assert_ne!(baked.rows[0][bit], 255, "action {action}");
            want.insert((0, bit));
        }
        for action in actions::INKED {
            let bit = usize::from(actions::BIT[usize::from(action)]);
            assert_ne!(baked.rows[1][bit], 255, "ink of action {action}");
            want.insert((1, bit));
        }
        let got: std::collections::BTreeSet<(usize, usize)> =
            (0..2).flat_map(|s| (0..actions::SLOTS).map(move |b| (s, b))).filter(|&(s, b)| baked.rows[s][b] != 255).collect();
        assert_eq!(got, want);
        assert_eq!(baked.bands.len(), want.len());
        // No stick click stands in for a stick: L3 and R3 (pad bits 1 and 2) are not baked, the left stick is.
        assert_eq!((baked.rows[0][1], baked.rows[0][2]), (255, 255));
        assert_ne!(baked.rows[0][usize::from(actions::STICK_LEFT)], 255);
        // Independently of `verify`: a tile's texels through its bands against `px12`, word for word.
        let width = free.len();
        let texel = |page: usize, u: usize, v: usize| -> u8 {
            let (x, y) = (page * 64 + u / 4, 256 + v);
            let half = |bytes: &[u8], i: usize| u16::from_le_bytes([bytes[i * 2], bytes[i * 2 + 1]]);
            let mut at = 0;
            let mut word = None;
            for (rx, ry, w, h) in pad_icons::RECTS {
                if x >= rx && x < rx + w && y >= ry && y < ry + h {
                    word = Some(half(&baked.blob[at..], (y - ry) * w + x - rx));
                }
                at += w * h * 2;
            }
            let (fx, fy, fw, fh) = pad_icons::FONT_RECT;
            if x >= fx && x < fx + fw && y >= fy && y < fy + fh {
                word = Some(half(&font, (y - fy) * fw + x - fx));
            }
            let word = word.unwrap_or_else(|| {
                assert!(x < width / 4 && (500..512).contains(&y), "a band outside every rectangle");
                half(&card, (y - 500) * (width / 4) + x)
            });
            ((word >> ((u % 4) * 4)) & 15) as u8
        };
        for (style_at, style) in [buttons::Style::Colour, buttons::Style::Ink].into_iter().enumerate() {
            let sticks = [pad_icons::sticks::Stick::Left, pad_icons::sticks::Stick::Right];
            let style_of = [pad_icons::buttons::Style::Colour, pad_icons::buttons::Style::Ink][style_at];
            let tiles = buttons::ALL
                .into_iter()
                .map(|b| (format!("{b:?}"), b.px12(style)))
                .chain(sticks.into_iter().map(|s| (format!("{s:?} stick"), s.px12(style_of))));
            for (bit, (button, words)) in tiles.enumerate() {
                let row = baked.rows[style_at][bit];
                if row == 255 {
                    continue;
                }
                for (b, band) in baked.bands[usize::from(row)].iter().enumerate() {
                    let upright = band[0] & UPRIGHT != 0;
                    let (w, h) = if upright { (BAND_ROWS, TILE) } else { (TILE, BAND_ROWS) };
                    for y in 0..h {
                        for x in 0..w {
                            let (tx, ty) = if upright { (b * BAND_ROWS + x, y) } else { (x, b * BAND_ROWS + y) };
                            let want = (words[ty][tx / 4] >> ((tx % 4) * 4)) & 15;
                            let got = texel(usize::from(band[0] & !UPRIGHT), usize::from(band[1]) + x, usize::from(band[2]) + y);
                            assert_eq!(u16::from(got), want, "{button} {style:?} band {b} at {x},{y}");
                        }
                    }
                }
            }
        }
        assert_eq!(BANDS * BAND_ROWS, TILE);
        // A column a card glyph uses is untouched, and so is every texel of the font image that held ink.
        for (x, _) in free.iter().enumerate().filter(|(_, f)| !**f) {
            for y in 0..12 {
                let i = y * width + x;
                assert_eq!((card[i / 2] >> ((i % 2) * 4)) & 15, (card_before[i / 2] >> ((i % 2) * 4)) & 15);
            }
        }
        for (now, was) in font.iter().zip(&font_before) {
            for shift in [0, 4] {
                assert!((was >> shift) & 15 == 0 || (now >> shift) & 15 == (was >> shift) & 15);
            }
        }
    }
}

/// No two bands share a texel, and the rectangles are the ones the VRAM map claims.
#[test]
fn bands_are_disjoint_and_inside_the_claimed_rectangles() {
    use hk_cook::pad_icons::{self, BAND_ROWS, TILE, UPRIGHT};
    assert_eq!(pad_icons::RECTS, residency::PAD_RECTS);
    assert_eq!(pad_icons::FONT_RECT, residency::FONT_RECT);
    // The palette takes no scene palette slot of any bank: the scenes keep the whole of theirs.
    assert_eq!(residency::SCENE_CLUTS, residency::CLUTS);
    for bank in 0..residency::BANKS {
        for palette in 0..residency::CLUTS {
            let (x, y) = residency::clut_xy(bank, palette);
            assert_ne!((usize::from(x), usize::from(y)), (pad_icons::CLUT_RECT.0, pad_icons::CLUT_RECT.1));
        }
    }
    // Nor a row of the hero light's, which is uploaded in play.
    let light = residency::HERO_LIGHT_RECT;
    assert!(pad_icons::CLUT_RECT.0 != light.0 || pad_icons::CLUT_RECT.1 >= light.1 + light.3);
    for (mut font, mut card, free) in sheets() {
        let baked = pad_icons::bake(&mut font, &mut card, &free).expect("bake");
        let mut seen = std::collections::BTreeSet::new();
        for tile in &baked.bands {
            for band in tile {
                let (w, h) = if band[0] & UPRIGHT != 0 { (BAND_ROWS, TILE) } else { (TILE, BAND_ROWS) };
                for y in 0..h {
                    for x in 0..w {
                        let at = (usize::from(band[0] & !UPRIGHT) * 256 + usize::from(band[1]) + x, usize::from(band[2]) + y);
                        assert!(seen.insert(at), "two bands share texel {at:?}");
                    }
                }
            }
        }
        assert_eq!(seen.len(), baked.bands.len() * TILE * TILE);
    }
}

/// With too few free columns the bake refuses instead of dropping an icon.
#[test]
fn a_full_card_strip_is_refused() {
    use hk_cook::font_strip::{CARD_PAGES, CARD_PAGE_W, CARD_STRIP_BYTES, IMAGE_ROWS};
    let err = hk_cook::pad_icons::bake(
        &mut vec![0x11; IMAGE_ROWS * 128],
        &mut vec![0; CARD_STRIP_BYTES],
        &vec![false; CARD_PAGES * CARD_PAGE_W],
    );
    assert!(err.is_err());
}
