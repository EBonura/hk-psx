//! Every table of linked art (game/build.rs `code_linked_art`) read back through the decoder the guest uploads it
//! with: `linked_art::upload_coded` decodes with the table's own `NAME_CODE` through linked_code.rs `decode`. The
//! shop's row coded tiles once went through the packbits decoder and trapped on the 2 MiB disc the frame the shelf
//! opened; these tests fail on that before a disc is built. Needs the cooked data/ that build.rs reads.
#![allow(dead_code)]
#[path = "../../../game/build.rs"]
mod build;
#[path = "../../../game/src/nibble_code.rs"]
mod nibble_code;
#[path = "../../../game/src/row_code.rs"]
mod row_code;

use std::path::{Path, PathBuf};

fn data() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data")
}

fn guest_source(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../game/src").join(name);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

#[test]
fn every_linked_table_reads_back_through_its_own_decoder() {
    let (tables, _) = build::linked_tables(&data());
    let names: Vec<&str> = tables.iter().map(|t| t.name).collect();
    assert_eq!(names, ["DIALOGUE", "SHOP", "PORTRAIT", "MAP_2", "ABILITY"]);
    for table in &tables {
        assert!(!table.tiles.is_empty(), "{} has tiles", table.name);
        assert_eq!(build::read_back(table), None, "{}: first tile that does not read back", table.name);
    }
}

#[test]
fn the_shop_read_with_packbits_does_not_give_back_its_tiles() {
    // The defect this guards against: row coded tiles handed to unpack.rs. Either the decoder runs off the tile
    // (the guest's trap) or it gives back other bytes.
    let (tables, _) = build::linked_tables(&data());
    let shop = tables.iter().find(|t| t.name == "SHOP").expect("SHOP");
    let wrong = shop.tiles.iter().any(|tile| {
        let read = std::panic::catch_unwind(|| {
            let mut back = Vec::new();
            build::unpack::decode_words(&tile.coded, tile.raw.len(), |w| back.extend(w.to_le_bytes()));
            back
        });
        !matches!(read, Ok(back) if back.len() >= tile.raw.len() && back[..tile.raw.len()] == tile.raw[..])
    });
    assert!(wrong, "packbits must not read the shop's row code");
}

#[test]
fn guest_uploads_a_linked_table_only_with_its_own_code() {
    // Each table's tiles reach VRAM through upload_coded with that table's NAME_CODE, named where its tile is read.
    for (file, name) in [
        ("animation_cache.rs", "SHOP"),
        ("animation_cache.rs", "DIALOGUE"),
        ("animation_cache.rs", "PORTRAIT"),
        ("ability_art.rs", "ABILITY"),
        ("game_map.rs", "MAP_2"),
    ] {
        assert!(guest_source(file).contains(&format!("{name}_CODE")), "{file} uploads {name} with {name}_CODE");
    }
    // The per-coder decoders are reached only through linked_code.rs, and the packbits upload only by the two
    // packbits sources: the Shade's frames and the streamed ability frames past the linked ones.
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../game/src");
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        let file = path.file_name().unwrap().to_string_lossy().into_owned();
        if !file.ends_with(".rs") || ["linked_code.rs", "row_code.rs", "nibble_code.rs"].contains(&file.as_str()) {
            continue;
        }
        let text = std::fs::read_to_string(&path).unwrap();
        for decoder in ["row_code::decode_words", "nibble_code::decode_words", "upload_rows", "upload_nibbles"] {
            assert!(!text.contains(decoder), "{file} calls {decoder}: linked tiles go through upload_coded");
        }
        let lines: Vec<&str> = text.lines().collect();
        for (i, line) in lines.iter().enumerate() {
            if line.contains("linked_art::upload(") {
                let before = lines[i.saturating_sub(8)..i].join("\n");
                assert!(
                    before.contains("shade::coded") || before.contains("index < ABILITY_FRAMES.len()"),
                    "{file}:{}: the packbits upload outside the Shade and the streamed ability frames",
                    i + 1
                );
            }
        }
    }
}
