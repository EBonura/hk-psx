//! Journal Update Msg. Store four source clips in two portrait-sized cache
//! slots. Sprite 57 ends each closing animation by hiding the book.
use crate::common::{err, f64_of, get, int_of, path_id, str_of, Result};
use hk_pil::resample::Filter;
use hk_unity::Source;
use std::collections::HashMap;

pub fn bake(src: &Source) -> Result<Vec<u8>> {
    let f = src.file("resources.assets").map_err(|e| e.to_string())?;
    let read = |id| {
        src.object(&f, id)
            .and_then(|o| src.read(&o))
            .map_err(|e| e.to_string())
    };
    let library = read(21779)?;
    let defs = read(21085)?;
    let mut textures = HashMap::new();
    let mut frames = vec![];
    for (key, fps, ids) in [
        (
            "Journal Half",
            20.,
            &[81, 86, 75, 82, 83, 88, 89, 80, 78, 87, 74, 84, 73, 77][..],
        ),
        ("Journal Half Down", 12., &[79, 85, 76, 57][..]),
        (
            "Journal Full",
            20.,
            &[67, 58, 60, 65, 66, 71, 70, 63, 59][..],
        ),
        ("Journal Full Down", 20., &[72, 62, 68, 61, 69, 64, 57][..]),
    ] {
        let clip = get(&library, "clips")?
            .list()
            .ok_or("journal library missing")?
            .iter()
            .find(|c| str_of(c, "name").as_deref() == Ok(key))
            .ok_or("missing journal clip")?;
        let poses = get(clip, "frames")?.list().ok_or("journal poses missing")?;
        if f64_of(clip, "fps")? != fps || poses.len() != ids.len() {
            return err("unexpected journal clock");
        }
        for (pose, &id) in poses.iter().zip(ids) {
            if int_of(pose, "spriteId")? != id
                || path_id(get(pose, "spriteCollection")?) != Some(21085)
            {
                return err("unexpected journal frame");
            }
            if id != 57 {
                let (image, b) =
                    crate::cook::tk_sprite(src, &f, &defs, id as usize, &mut textures)?;
                frames.push((image.to_rgba(), b));
            }
        }
    }
    // Retain the pivot and the relative scale across the full clip.
    // The full update opens a much wider book. Fit each animation pair
    // independently so the smaller half update is still legible.
    let fit = |range: std::ops::Range<usize>| {
        8.0 / frames[range]
            .iter()
            .flat_map(|(_, b)| b)
            .fold(0f64, |m, v| m.max(v.abs()))
    };
    let scales = [fit(0..17), fit(17..32)];
    let mut pages = vec![0; 4096];
    for (n, (image, b)) in frames.iter().enumerate() {
        let scale = scales[usize::from(n >= 17)];
        let [left, bottom, right, top] = b.map(|v| (8.0 + v * scale).round() as usize);
        if left >= right || bottom >= top || right > 16 || top > 16 {
            return err("invalid journal tile bounds");
        }
        let im = image.resize(right - left, top - bottom, Filter::Lanczos);
        let mut opaque = false;
        for y in 0..im.height {
            for x in 0..im.width {
                let p = im.pixel(x, y);
                // Existing font ramp. Preserve the outline, index 0 is transparent.
                if p[3] < 8 {
                    continue;
                }
                let luma =
                    (u32::from(p[0]) + 2 * u32::from(p[1]) + u32::from(p[2])) * u32::from(p[3]);
                let ink = 1 + (luma * 14 + 130050) / 260100;
                let u = (n % 4) * 16 + left + x;
                let v = (n / 4) * 16 + 16 - top + y;
                pages[v * 32 + u / 2] |= (ink as u8) << ((u % 2) * 4);
                opaque = true;
            }
        }
        if !opaque {
            return Err(format!("blank journal pose {n}"));
        }
    }
    Ok(pages)
}

#[cfg(test)]
mod tests {
    #[test]
    #[ignore = "requires the supplied Unity installation"]
    fn journal_pages() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let source = hk_unity::Source::from_doctor(&root).unwrap();
        let bytes = super::bake(&source).unwrap();
        assert_eq!(bytes.len(), 4096);
    }
}
