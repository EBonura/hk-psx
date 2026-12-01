//! The critter-family cooker: host/critter_families.json rows to HKFSM03 banks for shared/hk-sim `pigeon_fsm` (the Pigeon's
//! four trees: `Pigeon`, the `Hero Range` and `Enemy Range` line-of-sight children and the `Waker`).
//!
//! For each row it takes every admitted placement of the row's controller kind (data/regions.json), finds the FSMs the row
//! names on the placement and its children (in the scene file, as the enemy-family cooker does), cooks them as one tree,
//! shares identical banks, and writes `data/critter3.hkf3`, `data/critter_fsm3.rs` and per row `data/<name>3_names.txt`,
//! `data/<name>3_families.txt`. Every bank of a row must give its events and clip names the ids the first does.
use crate::cook3::{cook_tree, write_families_pub, write_names_pub, Cooked};
use crate::enemy_family::{children, records};
use hk_format::fsm3::Bank;
use hk_unity::scene::Scene;
use hk_unity::{Source, Value};
use std::collections::BTreeMap;
use std::fmt::Write;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

/// The FSM named `name` on GameObject `gid` of the scene, with its owner.
fn fsm_on(sc: &Scene, gid: i64, name: &str) -> Result<(i64, Value)> {
    let hits: Vec<Value> = records(sc, gid)
        .into_iter()
        .filter(|r| r.1 == "PlayMakerFSM")
        .filter_map(|r| r.2.get("fsm").cloned())
        .filter(|f| f.get("name").and_then(Value::str).as_deref() == Some(name))
        .collect();
    match hits.as_slice() {
        [one] => Ok((gid, one.clone())),
        _ => Err(format!("{} FSMs named {name} on object {gid}", hits.len()).into()),
    }
}

/// Cook every row of host/critter_families.json.
pub fn cook_critters(root: &std::path::Path) -> Result<()> {
    const CLIP_KEYS: [&str; 4] = ["idle1", "idle2", "idle3", "fly"];
    let manifest: serde_json::Value = serde_json::from_slice(&std::fs::read(root.join("host/critter_families.json"))?)?;
    let report: serde_json::Value = serde_json::from_slice(&std::fs::read(root.join("data/regions.json"))?)?;
    let source = Source::from_doctor(root)?;
    let mut scenes: BTreeMap<String, Scene> = BTreeMap::new();
    let mut bundle: Vec<u8> = vec![];
    let mut rows = String::new();
    let mut families = String::new();
    let mut runtime_max = 0;
    for (family, row) in manifest["families"].as_array().ok_or("critter families")?.iter().enumerate() {
        let text = |k: &str| row[k].as_str().map(str::to_owned).ok_or_else(|| format!("critter family without {k}"));
        let (name, kind, trigger_on) = (text("name")?, text("kind")?, text("trigger_on")?);
        let interpreter = row["interpreter"].as_bool().ok_or("critter family interpreter switch")?;
        let wanted: Vec<(String, String)> = row["fsms"]
            .as_array()
            .ok_or("critter fsms")?
            .iter()
            .map(|f| (f["on"].as_str().unwrap_or("").to_owned(), f["name"].as_str().unwrap_or("").to_owned()))
            .collect();
        let trigger_fsm = wanted.iter().position(|(on, _)| *on == trigger_on).ok_or("trigger_on names no FSM of the row")?;
        let mut selected = BTreeMap::new();
        for region in report["regions"].as_array().ok_or("regions")? {
            let scene = u16::try_from(region["scene_id"].as_u64().ok_or("scene")?)?;
            let file = region["scene_file"].as_str().ok_or("scene_file")?.to_owned();
            for actor in region["actors"].as_array().ok_or("actors")? {
                if actor["movement_control"]["kind"].as_str() != Some(kind.as_str()) {
                    continue;
                }
                let id = u32::try_from(actor["spec_source_id"].as_u64().ok_or("source ID")?)?;
                let gid = actor["game_object"].as_i64().ok_or("owner")?;
                selected.insert((scene, id), (file.clone(), gid));
            }
        }
        if selected.is_empty() {
            return Err(format!("{name}: no admitted placement").into());
        }
        let clip_names: Vec<String> =
            CLIP_KEYS.iter().map(|k| row["clips"][*k].as_str().map(str::to_owned).ok_or(format!("{name}: clip {k}"))).collect::<std::result::Result<_, _>>()?;
        let mut banks: Vec<Cooked> = vec![];
        let mut offsets: Vec<usize> = vec![];
        for ((scene, id), (file, gid)) in &selected {
            if !scenes.contains_key(file) {
                scenes.insert(file.clone(), Scene::new(&source, file).map_err(|e| e.to_string())?);
            }
            let sc = &scenes[file];
            let kids = children(sc, *gid)?;
            let mut trees = vec![];
            for (on, fsm_name) in &wanted {
                let owner = if on.is_empty() {
                    *gid
                } else {
                    kids.iter().find(|k| k.0 == *on).ok_or_else(|| format!("{name} {scene}:{id}: no child {on}"))?.1
                };
                trees.push(fsm_on(sc, owner, fsm_name).map_err(|e| format!("{name} {scene}:{id}: {e}"))?);
            }
            let refs: Vec<(i64, &Value)> = trees.iter().map(|(g, f)| (*g, f)).collect();
            let cooked = cook_tree(&refs).map_err(|e| format!("{name} {scene}:{id}: {e}"))?;
            if let Some(first) = banks.first() {
                let clips_agree = clip_names.iter().all(|n| first.string_id(n) == cooked.string_id(n));
                if first.events != cooked.events || !clips_agree {
                    return Err(format!("{name} {scene}:{id}: the tree's events or clip names differ from the first placement's").into());
                }
            }
            let index = match banks.iter().position(|b| b.bank == cooked.bank) {
                Some(i) => i,
                None => {
                    while bundle.len() % 4 != 0 {
                        bundle.push(0);
                    }
                    offsets.push(bundle.len());
                    bundle.extend_from_slice(&cooked.bank);
                    banks.push(cooked);
                    banks.len() - 1
                }
            };
            writeln!(rows, "({family},{scene},{id},{},{}),", offsets[index], banks[index].bank.len())?;
        }
        let first = &banks[0];
        let mut clips = vec![];
        for n in &clip_names {
            clips.push(first.string_id(n).ok_or_else(|| format!("{name}: the tree never names clip {n}"))?);
        }
        let event = |n: &str| first.event(n).unwrap_or(0xff);
        let runtime = banks.iter().map(|b| Bank::parse(&b.bank).map(|x| x.runtime_bytes()).unwrap_or(0)).max().unwrap_or(0);
        runtime_max = runtime_max.max(runtime);
        writeln!(
            families,
            "    CritterFamily {{ name: \"{name}\", interpreter: {interpreter}, ev_hero_cast_spell: {}, clips: {clips:?}, trigger_fsm: {trigger_fsm} }},",
            event("HERO CAST SPELL")
        )?;
        let label = format!("{name}3");
        write_names_pub(root, &label, first).map_err(|e| e.to_string())?;
        write_families_pub(root, &label, &banks.iter().collect::<Vec<_>>()).map_err(|e| e.to_string())?;
        println!(
            "Critter family {name}: {} placements, {} distinct banks, {} bank bytes, {runtime} runtime bytes, interpreter {interpreter}",
            selected.len(),
            banks.len(),
            banks.iter().map(|b| b.bank.len()).sum::<usize>()
        );
    }
    let table = format!(
        "// Generated by host/hk-fsm critter.rs from host/critter_families.json; do not edit.\n\
         pub static BANK:[u8;{}]=*include_bytes!(\"critter3.hkf3\");\n\
         /// (family, scene, source id, bank offset, bank length) per placement.\n\
         pub static GRAPHS:&[(u8,u16,u32,u16,u16)]=&[\n{rows}];\n\
         pub static FAMILIES:&[CritterFamily]=&[\n{families}];\n\
         pub const RUNTIME_BYTES:usize={runtime_max};\n",
        bundle.len(),
    );
    std::fs::write(root.join("data/critter3.hkf3"), &bundle)?;
    std::fs::write(root.join("data/critter_fsm3.rs"), table)?;
    Ok(())
}
