//! Station machinery, arrival and Shaman conversations use spare static
//! atlas pages. Existing stream indices and texels stay unchanged.
use crate::{
    actor_art::{guest_wrap, ArtBank, Clip, Frame},
    atlas::Atlas,
    common::{components, f64_of, get},
    cook::{focal, tk_sprite, CAM_Z},
    mossman_scene::append_bank,
    quantize, region_delta,
};
use hk_unity::{scene::Scene, Source, Value};
use serde_json::{json, Value as Json};
use sha2::{Digest, Sha256};
use std::{collections::HashMap, fs, path::Path};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

type Spec = (&'static str, &'static str, usize, f64);
// Fixed slots after Idle. Box_idle and Grate_idle each reference
// the same sprite as frame zero of their disappearance animation.
const STATION: &[Spec] = &[
    ("Arrival Anim", "Arrive", 42, 15.),
    ("Arrival Dust", "Arrive_smoke", 44, 15.),
    ("Station Bell", "Box_disappear", 36, 15.),
    ("Stag_tunnel_Grate", "Grate_disappear", 19, 15.),
    ("Station Bell", "Bell_stand_appear", 7, 15.),
    ("Station Bell", "Bell_stand", 1, 20.),
    ("Bell", "Bell_idle", 24, 15.),
    ("Bell", "Bell_ring R", 32, 15.),
];
const TOLL: &[Spec] = &[
    ("Toll Gate Machine", "Box_disappear", 36, 15.),
    ("Toll Gate Machine", "Box_disappear_quick", 16, 15.),
    ("Toll Gate", "Toll Gate Open", 10, 12.),
];
const SHAMAN: &[Spec] = &[
    ("Shaman Meeting", "Talk", 21, 12.),
    ("Shaman Meeting", "Talk End", 7, 12.),
    ("Shaman Meeting", "Sit Talk", 11, 12.),
    ("Shaman Meeting", "Sit Talk End", 14, 12.),
    ("Shaman Meeting", "Turn", 8, 12.),
    ("Knight Cutscene Animator", "Collect Magical 1", 6, 12.),
    ("Knight Cutscene Animator", "Collect Magical 2", 11, 12.),
    ("Knight Cutscene Animator", "Collect Magical 3", 9, 12.),
    ("Knight Cutscene Animator", "Collect Magical Fall", 5, 12.),
    ("Knight Cutscene Animator", "Collect Magical Land", 2, 12.),
];
fn art(
    source: &Source,
    file: &str,
    anchor: i64,
    mirrored: bool,
    clips: &[Spec],
) -> Result<ArtBank> {
    let sc = Scene::new(source, file)?;
    let origin = sc.point(anchor, 0., 0., 0.)?;
    let mut bank = ArtBank::new(Atlas::standard());
    let mut textures = HashMap::new();
    for &(child, name, count, fps) in clips {
        let arrival = child.starts_with("Arrival ");
        let pickup = child == "Knight Cutscene Animator";
        let mut ids = sc.gos.keys().copied().filter(|&id| {
            sc.go(id)
                .and_then(|g| g.get("m_Name"))
                .and_then(Value::str)
                .as_deref()
                == Some(child)
                && (!arrival || sc.ancestor_gos(id).first() == Some(&anchor))
        });
        let gid = ids.next().ok_or("missing Stag art")?;
        if ids.next().is_some() {
            return Err("ambiguous station art".into());
        }
        let parts = components(&sc, gid)?;
        let component = |kind| {
            parts
                .iter()
                .find(|p| p.1 == kind)
                .map(|p| p.2)
                .ok_or("Stag child component")
        };
        let anim = component("tk2dSpriteAnimator")?;
        let sprite = component("tk2dSprite")?;
        let lib = sc.deref(get(anim, "library")?)?;
        let library = source.read(&lib)?;
        let clip = get(&library, "clips")?
            .list()
            .ok_or("library")?
            .iter()
            .find(|c| c.get("name").and_then(Value::str).as_deref() == Some(name))
            .ok_or("arrival clip")?;
        let frames = get(clip, "frames")?.list().ok_or("arrival frames")?;
        let pos = sc.point(gid, 0., 0., 0.)?;
        // Get puts Knight Get Fireball at the real hero's position and
        // copies its facing. The proxy then falls with its own collider.
        // The guest supplies this actor's centre, not the Shaman's.
        let origin = if file == "level158" {
            // Both machines share a clip and both mirrored gates share a
            // second one. The guest supplies the four separate pivots.
            pos
        } else if pickup {
            if sc.ancestor_gos(gid).first() != Some(&2548)
                || (pos[1] - sc.point(2548, 0., 0., 0.)?[1] - 0.77).abs() > 0.00001
            {
                return Err("unexpected Knight Get Fireball pivot".into());
            }
            pos
        } else {
            origin
        };
        let m = sc.world(sc.go_transform[&gid])?;
        let scale = get(sprite, "_scale")?;
        let sx = m[0][0] * f64_of(scale, "x")?;
        if lib.sid()
            != (if pickup {
                "resources.assets:20600"
            } else if child == "Shaman Meeting" {
                "sharedassets76.assets:107"
            } else if arrival {
                "sharedassets9.assets:204"
            } else if child == "Toll Gate" {
                "sharedassets9.assets:197"
            } else {
                "sharedassets9.assets:202"
            })
            || frames.len() != count
            || f64_of(clip, "fps")? != fps
            || (arrival && sx != (if mirrored { -1. } else { 1. }))
            || (pickup && sx != 1.)
            || m[0][1] != 0.
            || m[1][0] != 0.
            || m[1][1] * f64_of(scale, "y")? != 1.
            || f64_of(get(sprite, "_color")?, "a")? != 1.
        {
            return Err(format!("unexpected {name} transform or timing").into());
        }
        bank.clips.push(Clip {
            name: name.into(),
            start: bank.frames.len(),
            count,
            fps,
            wrap: guest_wrap(clip)?,
            loop_start: get(clip, "loopStart")?.int().ok_or("loop start")?,
        });
        let collection = source.deref(&lib.file, get(&frames[0], "spriteCollection")?)?;
        let defs = source.read(&collection)?;
        for frame in frames {
            if source
                .deref(&lib.file, get(frame, "spriteCollection")?)?
                .sid()
                != collection.sid()
            {
                return Err("Stag clip mixes sprite collections".into());
            }
            let index = usize::try_from(get(frame, "spriteId")?.int().ok_or("sprite ID")?)?;
            let (mut image, mut b) =
                tk_sprite(source, &collection.file, &defs, index, &mut textures)?;
            if sx < 0. {
                image = image.flip_left_right();
                b = [-b[2], b[1], -b[0], b[3]];
            }
            b[0] *= sx.abs();
            b[2] *= sx.abs();
            let px = focal() / -CAM_Z;
            let texture = bank.atlas.add(
                &image,
                (b[2] - b[0]) * px,
                (b[3] - b[1]) * px,
                false,
                &quantize::atlas_quantizer,
            )?;
            for (axis, x) in b.iter_mut().enumerate() {
                *x += pos[axis % 2] - origin[axis % 2];
                if x.abs() > 16. {
                    return Err("station frame outside NPC coordinate limits".into());
                }
            }
            bank.frames.push(Frame {
                texture,
                box_: b,
                sprite: format!("{}:{index}", collection.sid()),
                box_q16: None,
                event: frame.clone(),
            });
        }
    }
    bank.atlas.pack()?;
    Ok(bank)
}

fn greenpath_toll(root: &Path, source: &Source, regions: &mut [Json], outputs: &mut Vec<(std::path::PathBuf, Vec<u8>)>) -> Result<()> {
    let rows = regions.iter_mut().filter(|r| r["scene_id"] == 63);
    let mut rows = rows.collect::<Vec<_>>();
    if rows.is_empty() {
        // The guest also builds with the introductory subset.
        outputs.push((root.join("data/toll_visuals.rs"),
            b"const PIVOT:[[i32;2];4]=[[0;2];4];\nconst VIEWS:&[(u16,[u16;4])]=&[];\n".to_vec()));
        return Ok(());
    }
    rows.sort_unstable_by_key(|r| r["chunk_id"].as_u64());
    let sc = Scene::new(source, "level158")?;
    let sites = [686, 1811, 2280, 2713];
    let mut sprites = Vec::new();
    let mut pivot = Vec::new();
    for id in sites {
        let pos = sc.point(id, 0., 0., 0.)?;
        pivot.push([(pos[0]*65536.).round() as i32, (pos[1]*65536.).round() as i32]);
        let sprite = components(&sc, id)?.into_iter().find(|(_, kind, _)| *kind == "tk2dSprite")
            .ok_or("missing Greenpath toll sprite")?.0;
        sprites.push(format!("level158:{sprite}"));
    }
    let mut views = Vec::new();
    let mut first = None;
    for row in rows {
        if row["scene_name"] != "Fungus1_31" { return Err("toll scene moved".into()); }
        let id = row["chunk_id"].as_u64().ok_or("toll view")?;
        let data: Json = serde_json::from_slice(&fs::read(root.join(format!("data/regions/region-{id}/scene.json")))?)?;
        let draws = data["draws"].as_array().ok_or("toll draw table")?;
        let mask = sprites.iter().map(|source| draws.iter().position(|d| d["source"] == *source)
            .map_or(u16::MAX, |i| i as u16)).collect::<Vec<_>>();
        if mask.iter().any(|&i| i != u16::MAX) { views.push((id, mask)); }
        first.get_or_insert(row);
    }
    if (0..4).any(|i| !views.iter().any(|(_, mask)| mask[i] != u16::MAX)) {
        return Err("missing toll sprites".into());
    }
    let row = first.unwrap();
    if row.get("toll_bank_bytes").is_some() { return Err("duplicate toll animation".into()); }
    let bank = art(source, "level158", 686, false, TOLL)?;
    let room = root.join(row["path"].as_str().ok_or("toll path")?);
    let raw = fs::read(&room)?;
    let pack = append_bank(&raw, &bank, region_delta::layout(&raw)?.counts[4] as usize, true)?;
    let layout = region_delta::layout(&pack)?;
    row["bytes"] = json!(pack.len());
    row["sha256"] = json!(format!("{:x}", Sha256::digest(&pack)));
    row["pages"] = json!(layout.counts[0]);
    row["textures"] = json!(layout.counts[1]);
    row["stream_bytes"] = json!(pack.len() - layout.stream);
    row["toll_bank_bytes"] = json!(pack.len() - raw.len());
    outputs.push((room, pack));
    let table = format!("const PIVOT:[[i32;2];4]={pivot:?};\nconst VIEWS:&[(u16,[u16;4])]=&{views:?};\n");
    outputs.push((root.join("data/toll_visuals.rs"), table.into_bytes()));
    Ok(())
}

#[test]
#[ignore = "requires the local game source and uncooked toll region"]
fn greenpath_toll_art() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let source = Source::from_doctor(&root).unwrap();
    let mut report: Json = serde_json::from_slice(&fs::read(root.join("data/regions.json")).unwrap()).unwrap();
    let mut outputs = Vec::new();
    greenpath_toll(&root, &source, report["regions"].as_array_mut().unwrap(), &mut outputs).unwrap();
    assert_eq!(outputs.len(), 2);
    let layout = region_delta::layout(&outputs[0].1).unwrap();
    let old = fs::read(&outputs[0].0).unwrap();
    let before = region_delta::layout(&old).unwrap();
    assert_eq!(layout.counts[3], before.counts[3] + 62);
    assert_eq!(layout.counts[4], before.counts[4] + 3);
    assert_eq!(layout.counts[2], before.counts[2]);
    let table = std::str::from_utf8(&outputs[1].1).unwrap();
    assert_eq!(table.matches(", [").count(), 15); // three pivot separators, twelve visible views
}

pub fn cook(root: &Path) -> Result<()> {
    let source = Source::from_doctor(root)?;
    let path = root.join("data/regions.json");
    let mut report: Json = serde_json::from_slice(&fs::read(&path)?)?;
    let regions = report["regions"].as_array_mut().ok_or("regions absent")?;
    let mut outputs = Vec::new();
    greenpath_toll(root, &source, regions, &mut outputs)?;
    for (file, scene, stag) in [
        ("level77", 38, 155),
        ("level145", 71, 105),
        ("level9", 72, 255),
    ] {
        let bank = art(&source, file, stag, scene == 72, STATION)?;
        let mut found = false;
        for row in regions.iter_mut().filter(|r| r["scene_id"] == scene) {
            let Some(npc) = row["npcs"]
                .as_array_mut()
                .and_then(|ns| ns.iter_mut().find(|n| n["game_object"] == stag))
            else {
                continue;
            };
            let clip_base = npc["clip_base"].as_u64().ok_or("station clip")? as usize;
            if npc["clips"] != json!(["Idle"]) || npc["mirrored"] != (scene == 72) {
                return Err("unexpected Stag NPC layout".into());
            }
            npc["clips"] = json!(std::iter::once("Idle")
                .chain(bank.clips.iter().map(|c| c.name.as_str()))
                .collect::<Vec<_>>());
            npc["slots"] = npc["clips"].clone();
            let room = root.join(row["path"].as_str().ok_or("station path")?);
            let raw = fs::read(&room)?;
            if region_delta::layout(&raw)?.counts[4] as usize != clip_base + 1 {
                return Err("station clips must follow Idle".into());
            }
            let pack = append_bank(&raw, &bank, clip_base + 1, true)?;
            let layout = region_delta::layout(&pack)?;
            row["bytes"] = json!(pack.len());
            row["sha256"] = json!(format!("{:x}", Sha256::digest(&pack)));
            row["pages"] = json!(layout.counts[0]);
            row["textures"] = json!(layout.counts[1]);
            row["stream_bytes"] = json!(pack.len() - layout.stream);
            row["npc_bank_bytes"] = json!(
                row["npc_bank_bytes"].as_u64().ok_or("NPC bytes")?
                    + (pack.len() - raw.len()) as u64
            );
            outputs.push((room, pack));
            found = true;
        }
        if !found {
            return Err("Stag not found in station".into());
        }
    }
    // Every view shares the same texture table. Only the first view in
    // the scene needs to carry the ten clip records. Guest indexes them
    // relative to the end of that view's clip table.
    let row = regions
        .iter_mut()
        .filter(|r| r["scene_id"] == 44)
        .min_by_key(|r| r["chunk_id"].as_u64())
        .ok_or("missing Mound")?;
    if row["scene_name"] != "Crossroads_ShamanTemple" || row.get("shaman_bank_bytes").is_some() {
        return Err("unexpected Mound bank".into());
    }
    let bank = art(&source, "level76", 1835, false, SHAMAN)?;
    let room = root.join(row["path"].as_str().ok_or("Mound path")?);
    let raw = fs::read(&room)?;
    let pack = append_bank(
        &raw,
        &bank,
        region_delta::layout(&raw)?.counts[4] as usize,
        true,
    )?;
    let layout = region_delta::layout(&pack)?;
    row["bytes"] = json!(pack.len());
    row["sha256"] = json!(format!("{:x}", Sha256::digest(&pack)));
    row["pages"] = json!(layout.counts[0]);
    row["textures"] = json!(layout.counts[1]);
    row["stream_bytes"] = json!(pack.len() - layout.stream);
    row["shaman_bank_bytes"] = json!(pack.len() - raw.len());
    outputs.push((room, pack));
    report["total_pack_bytes"] = json!(regions
        .iter()
        .map(|r| r["bytes"].as_u64().unwrap())
        .sum::<u64>());
    outputs.push((path, serde_json::to_vec_pretty(&report)?));
    for (path, data) in outputs {
        let next = path.with_extension("stag-next");
        fs::write(&next, data)?;
        fs::rename(next, path)?;
    }
    Ok(())
}
