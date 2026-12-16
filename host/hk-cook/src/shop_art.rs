//! The shop window's art (the source's `Shop Menu`, level17 and its twins): the two borders, the keeper's figurehead,
//! the list's arrows and each shelf's item sprites.
//!
//! The borders, figureheads and arrows are white line art, so they take the panel font's grey ramp as the dialogue
//! box's ornaments do (dialogue_art.rs `level`). An item's sprite is coloured: a counter's shelf is one sheet of 16 px
//! icons with one palette, which the guest borrows a charm icon row for while the window is up.
//!
//! Reads `.hkpsx/shop-table.json` (host/shops.py: the items and the sprite each prefab shows). Writes
//! `data/shop-art.hk` (the tiles' 4bpp texels back to back) and `data/shop_art.rs`; game/build.rs codes the texels and
//! host/code_modules.py keeps them in the shop's code module.
use crate::common::{err, Result};
use crate::cook::tk_sprite;
use crate::dialogue_art::{indices, whole_rows};
use crate::materials::quantize_alpha_coverage;
use crate::png::save_rgba;
use hk_pil::resample::Filter;
use hk_pil::{Image, Mode};
use hk_unity::Source;
use std::collections::HashMap;
use std::path::Path;

/// The `Shop Menu` collection (sharedassets10.assets) and its frames: the last of each `Up` clip.
const COLLECTION: i64 = 621;
const BORDER_TOP: usize = 8;
const BORDER_BOTTOM: usize = 36;
/// Sly, Iselda, Salubra: game/src/shop.rs `COUNTERS` order.
const FIGUREHEADS: [usize; 3] = [15, 27, 39];
/// `shop_up_down_arrow` (resources.assets Sprite).
const ARROW: i64 = 3228;
/// The window is 11.84 units wide, 163 px at the HUD camera's 13.8 px a unit; 174 px here, for the panel font.
const WINDOW_W: usize = 174;
/// Screen pixels a figurehead's source pixel takes, by the window's own scale.
const SLOT: usize = 64;
const ICON: usize = 16;
const ARROW_W: usize = 18;
const ARROW_H: usize = 9;

fn shrink(image: &Image, width: usize, height: usize) -> Image {
    image.resize(width, height, Filter::Lanczos)
}

/// `art` onto a 64-wide grey sheet at (`x`, `y`).
fn put(sheet: &mut [u8], art: &[u8], width: usize, x: usize, y: usize) {
    for (row, line) in art.chunks_exact(width).enumerate() {
        sheet[(y + row) * SLOT + x..][..width].copy_from_slice(line);
    }
}

pub fn main(root: &Path, source: Option<&Path>) -> Result<()> {
    let source = match source {
        Some(directory) => Source::new(directory).map_err(|e| e.to_string())?,
        None => Source::from_doctor(root).map_err(|e| e.to_string())?,
    };
    let shared = source.file("sharedassets10.assets").map_err(|e| e.to_string())?;
    let resources = source.file("resources.assets").map_err(|e| e.to_string())?;
    let object = source.object(&shared, COLLECTION).map_err(|e| e.to_string())?;
    let collection = source.read(&object).map_err(|e| e.to_string())?;
    let mut textures = HashMap::new();
    let mut frame = |id: usize| -> Result<Image> { Ok(tk_sprite(&source, &shared, &collection, id, &mut textures)?.0) };
    let preview = root.join(".hkpsx/shop-art");
    std::fs::create_dir_all(&preview).map_err(|e| e.to_string())?;

    let mut blob: Vec<u8> = Vec::new();
    // Width, height and left edge in the piece, per tile.
    let mut tiles: Vec<(usize, usize, usize)> = Vec::new();
    let mut scale = 0.0;
    let mut heights = [0usize; 2];
    for (n, id) in [BORDER_TOP, BORDER_BOTTOM].into_iter().enumerate() {
        let full = frame(id)?;
        scale = WINDOW_W as f64 / full.width as f64;
        let height = (full.height as f64 * scale).round() as usize;
        heights[n] = height;
        let small = shrink(&full, WINDOW_W, height);
        save_rgba(&preview.join(format!("border-{n}.png")), &small)?;
        let grey = indices(&small);
        for dx in (0..WINDOW_W).step_by(SLOT) {
            let width = (WINDOW_W - dx).min(SLOT);
            let part: Vec<u8> = grey.chunks_exact(WINDOW_W).flat_map(|row| row[dx..dx + width].to_vec()).collect();
            blob.extend(whole_rows(&part, width, height));
            tiles.push((width, height, dx));
        }
    }
    // One sheet a counter: the figurehead at its corner, the arrows to its right (the lower one is the upper turned
    // half round, as the source's mirrored scale leaves it).
    let arrow = {
        let object = source.object(&resources, ARROW).map_err(|e| e.to_string())?;
        let (full, _) = hk_unity::texture::sprite_image(&source, &object).map_err(|e| e.to_string())?;
        indices(&shrink(&full, ARROW_W, ARROW_H))
    };
    let turned: Vec<u8> = arrow.iter().rev().copied().collect();
    let mut heads = Vec::new();
    for id in FIGUREHEADS {
        let full = frame(id)?;
        let (w, h) = ((full.width as f64 * scale).round() as usize, (full.height as f64 * scale).round() as usize);
        // The widest figurehead (Salubra's, 51 px) leaves no room beside it, so the arrows go under.
        let rows = h + 1 + ARROW_H;
        if w > SLOT || rows > SLOT {
            return err(format!("figurehead {id} is {w} by {h}"));
        }
        let mut sheet = vec![0u8; SLOT * rows];
        put(&mut sheet, &indices(&shrink(&full, w, h)), w, 0, 0);
        put(&mut sheet, &arrow, ARROW_W, 0, h + 1);
        put(&mut sheet, &turned, ARROW_W, ARROW_W + 2, h + 1);
        blob.extend(whole_rows(&sheet, SLOT, rows));
        tiles.push((SLOT, rows, 0));
        heads.push((w, h));
    }

    // The shelves' items.
    let table: serde_json::Value =
        serde_json::from_slice(&std::fs::read(root.join(".hkpsx/shop-table.json")).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
    let rows = table["items"].as_array().ok_or("shop-table.json has no items")?;
    let counters: Vec<&str> = table["counters"]
        .as_array()
        .ok_or("shop-table.json has no counters")?
        .iter()
        .filter_map(|c| c["shop"].as_str())
        .collect();
    if counters.len() != FIGUREHEADS.len() {
        return err(format!("{} counters, {} figureheads", counters.len(), FIGUREHEADS.len()));
    }
    let mut cells = vec![0u8; rows.len()];
    let mut palettes: Vec<u8> = Vec::new();
    for shop in &counters {
        let mut seen: Vec<&str> = Vec::new();
        let mut sheet = Image::new(Mode::Rgba, SLOT, SLOT);
        for (n, row) in rows.iter().enumerate().filter(|(_, r)| r["shop"].as_str() == Some(shop)) {
            let sprite = row["sprite"].as_str().ok_or_else(|| format!("item {n} names no sprite"))?;
            let cell = match seen.iter().position(|s| *s == sprite) {
                Some(cell) => cell,
                None => {
                    let cell = seen.len();
                    if cell >= 16 {
                        return err(format!("{shop} shows more than sixteen different items"));
                    }
                    seen.push(sprite);
                    let (file, id) = sprite.rsplit_once(':').ok_or("a sprite is file:id")?;
                    let file = source.file(file).map_err(|e| e.to_string())?;
                    let object = source
                        .object(&file, id.parse().map_err(|_| "a sprite's path id")?)
                        .map_err(|e| e.to_string())?;
                    let (full, _) = hk_unity::texture::sprite_image(&source, &object).map_err(|e| e.to_string())?;
                    let fit = ICON as f64 / full.width.max(full.height) as f64;
                    let size = |n: usize| ((n as f64 * fit).round() as usize).clamp(1, ICON);
                    let (w, h) = (size(full.width), size(full.height));
                    let mut icon = shrink(&full, w, h);
                    // A hard edge, as the charm icons have.
                    for p in icon.data.chunks_exact_mut(4) {
                        p[3] = if p[3] >= 128 { 255 } else { 0 };
                    }
                    let (x, y) = (cell % 4 * ICON + (ICON - w) / 2, cell / 4 * ICON + (ICON - h) / 2);
                    sheet.paste(&icon, x as i64, y as i64, None);
                    cell
                }
            };
            cells[n] = cell as u8;
        }
        let used = seen.len().div_ceil(4).max(1) * ICON;
        sheet.data.truncate(SLOT * used * 4);
        sheet.height = used;
        save_rgba(&preview.join(format!("{shop}.png")), &sheet)?;
        let q = quantize_alpha_coverage(&sheet, 128)?;
        palettes.extend(q.palette);
        blob.extend(&q.packed);
        tiles.push((SLOT, used, 0));
    }

    std::fs::write(root.join("data/shop-art.hk"), &blob).map_err(|e| e.to_string())?;
    let list = |v: &[u8]| v.iter().map(|b| b.to_string()).collect::<Vec<_>>().join(",");
    let mut rust = String::from("// Generated by hk-cook shop-art (host/hk-cook/src/shop_art.rs).\n");
    rust += &format!("pub const SHOP_TILE_COUNT: usize = {};\n", tiles.len());
    rust += "/// Width, height and left edge in the piece: the top border's, the bottom border's, then a figurehead sheet and\n";
    rust += "/// an icon sheet a counter.\n";
    rust += &format!(
        "pub const SHOP_TILES: [(u8, u8, u8); SHOP_TILE_COUNT] = [{}];\n",
        tiles.iter().map(|(w, h, dx)| format!("({w}, {h}, {dx})")).collect::<Vec<_>>().join(", ")
    );
    rust += &format!("pub const WINDOW_W: i16 = {WINDOW_W};\n");
    rust += &format!("pub const BORDER_TILES: usize = {};\n", WINDOW_W.div_ceil(SLOT));
    rust += &format!("pub const BORDER_TOP_H: i16 = {};\npub const BORDER_BOTTOM_H: i16 = {};\n", heights[0], heights[1]);
    rust += &format!(
        "/// Each counter's figurehead, at its sheet's corner; the arrows are side by side a row under it.\npub const HEADS: [(u8, u8); {}] = [{}];\n",
        heads.len(),
        heads.iter().map(|(w, h)| format!("({w}, {h})")).collect::<Vec<_>>().join(", ")
    );
    rust += &format!("pub const ARROW_W: u8 = {ARROW_W};\npub const ARROW_H: u8 = {ARROW_H};\n");
    rust += &format!("/// Each item's cell in its counter's icon sheet, and the sheets' palettes.\npub static ICON_CELLS: [u8; {}] = [{}];\n", cells.len(), list(&cells));
    rust += &format!("pub static ICON_PALETTES: [u8; {}] = [{}];\n", palettes.len(), list(&palettes));
    std::fs::write(root.join("data/shop_art.rs"), rust).map_err(|e| e.to_string())?;
    println!("Shop art: {} tiles, {} bytes", tiles.len(), blob.len());
    Ok(())
}
