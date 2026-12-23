//! Blocker HUD Icon (resources 5433), animation library 21758.
//! The atlas shares the health page. Uploads occupy only unused SOUL cells.
use crate::common::{err, get, int_of, str_of, Result};
use hk_pil::{resample::Filter, Image, Mode};
use hk_unity::Source;
use std::collections::HashMap;

pub fn bake(src: &Source) -> Result<Vec<u8>> {
    let f = src.file("resources.assets").map_err(|e| e.to_string())?;
    let read = |id| {
        src.object(&f, id)
            .and_then(|o| src.read(&o))
            .map_err(|e| e.to_string())
    };
    let library = read(21758)?;
    let defs = read(23643)?;
    let mut textures = HashMap::new();
    // Upper 32 rows are the four larger impact poses. The next eight
    // rows hold two sets of small icons. The last sixteen hold break 1.
    let mut sheet = Image::new(Mode::Rgba, 32, 64);
    let mut seen = 0;
    for clip in get(&library, "clips")?.list().ok_or("no shell clips")? {
        let name = str_of(clip, "name")?;
        if !name.starts_with("UI ") {
            continue;
        }
        if crate::common::f64_of(clip, "fps")? != 12.0 {
            return err("shell HUD clock changed");
        }
        for frame in get(clip, "frames")?.list().ok_or("no shell frames")? {
            let id = int_of(frame, "spriteId")? as usize;
            if crate::common::path_id(get(frame, "spriteCollection")?) != Some(23643) {
                return err("unexpected shell collection");
            }
            let (x, y, cell) = match id {
                10..=13 => ((id - 10) * 8, 32, 8),
                15 | 17 | 19 | 26 => ((if id == 26 { 3 } else { (id - 15) / 2 }) * 8, 40, 8),
                14 => (0, 48, 16),
                16 | 18 | 20 | 21 => (
                    if id == 18 || id == 21 { 16 } else { 0 },
                    if id >= 20 { 16 } else { 0 },
                    16,
                ),
                _ => return err("unexpected shell HUD sprite"),
            };
            if [10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 26].get(seen) != Some(&id) {
                return err("shell HUD clip order changed");
            }
            seen += 1;
            let (im, b) = crate::cook::tk_sprite(src, &f, &defs, id, &mut textures)?;
            let scale = (cell as f64 / (b[2] - b[0]).max(b[3] - b[1])).min(7.4);
            let w = ((b[2] - b[0]) * scale).round() as usize;
            let h = ((b[3] - b[1]) * scale).round() as usize;
            let tile = im.to_rgba().resize(w, h, Filter::Lanczos);
            sheet.paste(
                &tile,
                (x + (cell - w) / 2) as i64,
                (y + (cell - h) / 2) as i64,
                None,
            );
        }
    }
    if seen != 13 {
        return err("incomplete shell HUD library");
    }
    let q = crate::quantize::atlas_quantizer(&sheet, 32, 64)?;
    let mut out = q.palette;
    for (x, y, w, h) in [
        (0, 0, 32, 32),
        (0, 32, 32, 8),
        (0, 40, 32, 8),
        (0, 48, 16, 16),
    ] {
        for j in y..y + h {
            let at = j * 32 + x;
            for pair in q.plane[at..at + w].chunks_exact(2) {
                out.push(pair[0] | pair[1] << 4);
            }
        }
    }
    Ok(out)
}
