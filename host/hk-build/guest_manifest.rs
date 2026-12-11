//! The guest's atlas inventory as the few facts a row cannot derive.
//!
//! `data/scene_manifest.rs` (written by host/pack_scenes.py) lists every atlas chunk as an
//! `AtlasDesc` of eight machine words. Most of them are implied: every scene's atlas rows are its
//! pages, one page a row, then one row of all its palettes, so a row's owning scene, kind, first
//! and count follow from its place in `SCENE_ATLAS_RANGES` and the scene's palette count, and its
//! raw length from the count. Only the stored length and the two FNVs are the row's own. This step
//! runs on every build, after the asset stage, like `scene_specs::pack` (so it touches no cook key):
//! it checks those facts for every row, then writes `data/scene_manifest_guest.rs`, which is the
//! manifest with the `ATLASES` block replaced by `ATLAS_STORED_LEN` (u16), `ATLAS_STORED_FNV`,
//! `ATLAS_RAW_FNV` and `SCENE_ATLAS_PALETTES` (u16 a scene). The guest expands a row to the full
//! `AtlasDesc` on use (game/src/disc.rs `atlas`), so every reader sees the same values as before;
//! a build that trusts the cook never reads `ATLAS_RAW_FNV` at run time, so it is not linked.
use super::Result;
use std::path::Path;

const PAGE_BYTES: u64 = 32768;
const PALETTE_BYTES: u64 = 32;

fn field(row: &str, name: &str) -> Result<u64> {
    let key = format!("{name}:");
    let at = row.find(&key).ok_or_else(|| format!("atlas row without {name}: {row}"))? + key.len();
    let digits: String = row[at..].chars().take_while(char::is_ascii_digit).collect();
    digits.parse().map_err(|_| format!("atlas row {name} is not a number: {row}").into())
}

/// The `(first, end)` atlas ranges of `SCENE_ATLAS_RANGES`.
fn ranges(text: &str) -> Result<Vec<(u64, u64)>> {
    let line = text
        .lines()
        .find(|l| l.starts_with("pub const SCENE_ATLAS_RANGES"))
        .ok_or("scene_manifest.rs has no SCENE_ATLAS_RANGES")?;
    let body = &line[line.find("=&[(").ok_or("SCENE_ATLAS_RANGES shape")? + 3..];
    let mut out = Vec::new();
    for pair in body.split(')').filter(|p| p.contains('(')) {
        let nums: Vec<u64> = pair
            .trim_start_matches([',', '[', ' '])
            .trim_start_matches('(')
            .split(',')
            .filter_map(|n| n.trim().parse().ok())
            .collect();
        if nums.len() != 2 {
            return Err(format!("SCENE_ATLAS_RANGES entry {pair:?}").into());
        }
        out.push((nums[0], nums[1]));
    }
    Ok(out)
}

/// The manifest with its atlas rows compacted; fails when a row does not carry the facts the guest derives.
pub fn transform(text: &str) -> Result<String> {
    let ranges = ranges(text)?;
    let mut out = String::with_capacity(text.len());
    let (mut stored_len, mut stored_fnv, mut raw_fnv) = (Vec::new(), Vec::new(), Vec::new());
    let mut palettes = vec![0u64; ranges.len()];
    let mut in_rows = false;
    for line in text.split_inclusive('\n') {
        let bare = line.trim_end_matches('\n');
        if bare.starts_with("pub const ATLASES:&[AtlasDesc]=&[") {
            in_rows = true;
            continue;
        }
        if in_rows {
            if bare == "];" {
                in_rows = false;
                let list = |v: &[u64]| v.iter().map(u64::to_string).collect::<Vec<_>>().join(",");
                out.push_str(&format!(
                    "/// Atlas rows (game/src/disc.rs `atlas` expands one): every scene's pages, one a row, then\n\
                     /// one row of all its palettes when `SCENE_ATLAS_PALETTES` is not zero (checked by\n\
                     /// host/hk-build/guest_manifest.rs).\n\
                     pub const ATLAS_STORED_LEN:&[u16]=&[{}];\n\
                     pub const ATLAS_STORED_FNV:&[u32]=&[{}];\n\
                     pub const ATLAS_RAW_FNV:&[u32]=&[{}];\n",
                    list(&stored_len),
                    list(&stored_fnv),
                    list(&raw_fnv)
                ));
                continue;
            }
            let index = stored_len.len() as u64;
            let scene = ranges
                .iter()
                .position(|&(a, b)| a <= index && index < b)
                .ok_or_else(|| format!("atlas row {index} is in no scene range"))?;
            if field(bare, "scene_index")? != scene as u64 {
                return Err(format!("atlas row {index}: scene_index differs from its range").into());
            }
            let (start, end) = ranges[scene];
            let (kind, first, count) = (field(bare, "kind")?, field(bare, "first")?, field(bare, "count")?);
            // A page row: one page, numbered from the scene's first row. A palette row: the scene's last.
            let (unit, shape) = match kind {
                0 => (PAGE_BYTES, first == index - start && count == 1),
                1 => (PALETTE_BYTES, index + 1 == end && first == 0 && count > 0 && count < 1 << 16),
                _ => return Err(format!("atlas row {index}: kind {kind}").into()),
            };
            if !shape {
                return Err(format!("atlas row {index}: not the pages-then-palettes shape").into());
            }
            if kind == 1 {
                palettes[scene] = count;
            }
            if field(bare, "raw_len")? != count * unit {
                return Err(format!("atlas row {index}: raw_len is not count x unit").into());
            }
            let len = field(bare, "stored_len")?;
            if len == 0 || len >= 1 << 16 {
                return Err(format!("atlas row {index}: stored_len {len} does not fit 16 bits").into());
            }
            stored_len.push(len);
            stored_fnv.push(field(bare, "stored_fnv")?);
            raw_fnv.push(field(bare, "raw_fnv")?);
            continue;
        }
        if bare.starts_with("pub const SCENE_ATLAS_RANGES") {
            out.push_str(line);
            out.push_str(&format!(
                "pub const SCENE_ATLAS_PALETTES:&[u16]=&[{}];\n",
                palettes.iter().map(u64::to_string).collect::<Vec<_>>().join(",")
            ));
            continue;
        }
        out.push_str(line);
    }
    let rows = stored_len.len() as u64;
    if rows == 0 || in_rows {
        return Err("scene_manifest.rs: the ATLASES block was not found or not closed".into());
    }
    if !out.contains("SCENE_ATLAS_PALETTES") {
        return Err("scene_manifest.rs: SCENE_ATLAS_RANGES must follow the ATLASES block".into());
    }
    if ranges.last().map(|r| r.1) != Some(rows) {
        return Err("SCENE_ATLAS_RANGES does not end at the last atlas row".into());
    }
    Ok(out)
}

/// Write `data/scene_manifest_guest.rs` from `data/scene_manifest.rs`.
pub fn pack(root: &Path) -> Result<()> {
    let text = std::fs::read_to_string(root.join("data/scene_manifest.rs"))?;
    let guest = transform(&text)?;
    let path = root.join("data/scene_manifest_guest.rs");
    if !std::fs::read_to_string(&path).is_ok_and(|old| old == guest) {
        std::fs::write(&path, guest)?;
    }
    Ok(())
}

/// The guest manifest on disk is today's compaction of today's manifest.
pub fn verify(root: &Path) -> Result<()> {
    let text = std::fs::read_to_string(root.join("data/scene_manifest.rs"))?;
    if std::fs::read_to_string(root.join("data/scene_manifest_guest.rs"))? != transform(&text)? {
        return Err("data/scene_manifest_guest.rs is not data/scene_manifest.rs compacted: rerun the build".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "pub struct AtlasDesc{x:u8}\npub const ATLASES:&[AtlasDesc]=&[\n\
AtlasDesc{scene_index:0,stored_len:10,stored_fnv:11,raw_len:32768,raw_fnv:12,kind:0,first:0,count:1},\n\
AtlasDesc{scene_index:0,stored_len:15,stored_fnv:16,raw_len:32768,raw_fnv:17,kind:0,first:1,count:1},\n\
AtlasDesc{scene_index:0,stored_len:20,stored_fnv:21,raw_len:96,raw_fnv:22,kind:1,first:0,count:3},\n\
AtlasDesc{scene_index:1,stored_len:30,stored_fnv:31,raw_len:32768,raw_fnv:32,kind:0,first:0,count:1},\n\
];\npub const SCENE_ATLAS_RANGES:&[(u16,u16)]=&[(0,3),(3,4)];\npub const TAIL:u8=1;\n";

    #[test]
    fn rows_are_compacted_and_the_rest_kept() {
        let out = transform(SAMPLE).unwrap();
        assert!(out.contains("pub const ATLAS_STORED_LEN:&[u16]=&[10,15,20,30];"));
        assert!(out.contains("pub const ATLAS_STORED_FNV:&[u32]=&[11,16,21,31];"));
        assert!(out.contains("pub const ATLAS_RAW_FNV:&[u32]=&[12,17,22,32];"));
        assert!(out.contains("pub const SCENE_ATLAS_PALETTES:&[u16]=&[3,0];"));
        assert!(out.contains("pub struct AtlasDesc{x:u8}") && out.contains("pub const TAIL:u8=1;"));
        assert!(!out.contains("scene_index:0,stored_len"));
    }

    #[test]
    fn a_row_that_breaks_a_derived_fact_is_refused() {
        assert!(transform(&SAMPLE.replace("raw_len:96", "raw_len:97")).is_err());
        assert!(transform(&SAMPLE.replace("first:0,count:3", "first:1,count:3")).is_err());
        assert!(transform(&SAMPLE.replace("first:1,count:1", "first:1,count:2")).is_err());
        assert!(transform(&SAMPLE.replace("scene_index:1", "scene_index:0")).is_err());
        assert!(transform(&SAMPLE.replace("(0,3),(3,4)", "(0,3),(3,5)")).is_err());
        assert!(transform(&SAMPLE.replace("stored_len:30,", "stored_len:65536,")).is_err());
        // A palette row that is not its scene's last.
        let swapped = SAMPLE.replace(
            "kind:0,first:1,count:1}",
            "kind:1,first:0,count:1}",
        );
        assert!(transform(&swapped.replace("raw_len:32768,raw_fnv:17", "raw_len:32,raw_fnv:17")).is_err());
    }
}
