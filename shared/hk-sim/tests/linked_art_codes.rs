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
    // The Shade now sends one or more packbits layers through a callback. Bind
    // both sides instead of accepting any upload near a mention of the Shade.
    let shade = guest_source("shade.rs").split_whitespace().collect::<String>();
    assert!(shade.contains(concat!(
        "for(layer,row)inlayers(index){let(src,len,width,height)=coded(layer)?;",
        "ifwidth>64||height>64||row>64-height||len>2048{returnNone;}",
        "bytes+=send(row,width,height,src,len);}"
    )), "the Shade callback must receive the bounded bytes from coded(layer)");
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
        let compact = text.split_whitespace().collect::<String>();
        let expected = match file.as_str() {
            "animation_cache.rs" => Some(concat!(
                "returncrate::shade::upload_frame(index,|row,width,height,src,len|{",
                "letmutrect=dest(slot,width,height);rect.y+=row;",
                "crate::linked_art::upload(rect,src,len)});"
            )),
            "ability_art.rs" => Some(concat!(
                "letsrc=coded(index)?;ifindex<ABILITY_FRAMES.len(){",
                "returnSome(crate::linked_art::upload_coded(rect,crate::linked_art::ABILITY_CODE,src,len));}",
                "Some(crate::linked_art::upload(rect,src,len))"
            )),
            _ => None,
        };
        assert_eq!(
            compact.matches("linked_art::upload(").count(), usize::from(expected.is_some()),
            "{file}: only the Shade and streamed abilities use the packbits upload"
        );
        if let Some(call) = expected {
            assert!(compact.contains(call), "{file}: packbits data must come from its own frame source");
        }
    }
}

#[test]
fn quick_map_strips_restore_the_original_page_and_palette() {
    let (tables, _) = build::linked_tables(&data());
    let map = tables.iter().find(|t| t.name == "MAP_2").unwrap();
    let original = std::fs::read(data().join("game-map-2.bin")).unwrap();
    let rows = (original.len() - 32) / 128;
    let strip = usize::from(build::linked_code::MAP_STRIP_ROWS);
    let count = rows.div_ceil(strip);
    assert_eq!(map.tiles.len(), count + 1);
    let mut back = Vec::new();
    for (i, tile) in map.tiles.iter().enumerate() {
        let (w, h) = if i == count { (16, 1) } else { (64, strip.min(rows - i * strip)) };
        let len = 2 * w * h;
        assert_eq!(tile.raw.len(), len);
        build::linked_code::decode(map.code, &tile.coded, w, h, len, |word| back.extend(word.to_le_bytes()));
    }
    assert_eq!(back, original);
}
