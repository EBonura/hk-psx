//! The critter-family cooker: host/critter_families.json rows to HKFSM03 banks for the hk-sim adapters that run a placement's
//! original trees beside a hand-written controller in a dev build (`pigeon_fsm`: the Pigeon's four trees; `hatcher_fsm`: the
//! Hatcher with its `alert_range` child, and the Hatcher Baby).
//!
//! For each row it takes every admitted placement of the row's controller kind (data/regions.json), finds the FSMs the row
//! names on the placement and its children (in the scene file, as the enemy-family cooker does), cooks them as one tree,
//! shares identical banks, and writes per table (the row's `table`, `critter` unless named) `data/<table>3.hkf3` and
//! `data/<table>_fsm3.rs`, and per row `data/<name>3_names.txt`, `data/<name>3_families.txt`. Every bank of a row must give its
//! events, clip names and states the ids the first does.
use crate::cook3::{cook_tree_in, write_families_pub, write_names_pub, Cooked};
use crate::enemy_family::{children, hierarchy, named_clips, records};
use hk_format::fsm3::Bank;
use hk_unity::scene::Scene;
use hk_unity::{Source, Value};
use std::collections::BTreeMap;
use std::fmt::Write;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

/// The FSM named `name` on GameObject `gid` of the scene, with its owner; with `every`, each FSM of that name, in the
/// object's component order (at least one).
fn fsm_on(sc: &Scene, gid: i64, name: &str, every: bool) -> Result<Vec<(i64, Value)>> {
    let hits: Vec<(i64, Value)> = records(sc, gid)
        .into_iter()
        .filter(|r| r.1 == "PlayMakerFSM")
        .filter_map(|r| r.2.get("fsm").cloned())
        .filter(|f| f.get("name").and_then(Value::str).as_deref() == Some(name))
        .map(|f| (gid, f))
        .collect();
    if hits.len() == 1 || (every && !hits.is_empty()) {
        Ok(hits)
    } else {
        Err(format!("{} FSMs named {name} on object {gid}", hits.len()).into())
    }
}

/// The 60 Hz length of clip `name` of the placement's animation library when it plays once (None: it loops), rounded up to
/// the tick it completes on.
fn clip_ticks(sc: &Scene, gid: i64, name: &str) -> Result<Option<u16>> {
    let animator = records(sc, gid).into_iter().find(|r| r.1 == "tk2dSpriteAnimator").ok_or("no tk2dSpriteAnimator")?.2;
    let lib = sc.source.read(&sc.deref(animator.get("library").ok_or("library")?).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    let clip = lib
        .get("clips")
        .and_then(Value::list)
        .unwrap_or(&[])
        .iter()
        .find(|c| c.get("name").and_then(Value::str).as_deref() == Some(name))
        .ok_or(format!("library lacks clip {name}"))?;
    let frames = clip.get("frames").and_then(Value::list).map_or(0, |f| f.len()) as u32;
    let fps = clip.get("fps").and_then(Value::float).ok_or("fps")?;
    let wrap = clip.get("wrapMode").and_then(Value::int).ok_or("wrapMode")?;
    if wrap == 0 || wrap == 1 {
        return Ok(None);
    }
    if wrap != 2 || fps.fract() != 0.0 || fps < 1.0 {
        return Err(format!("clip {name}: a once-clip at a fractional rate").into());
    }
    // tk2d completes it on the frame its clock passes the last frame: the first whole tick at or past frames / fps.
    Ok(Some(u16::try_from((frames * 60).div_ceil(fps as u32))?))
}

/// One output table: the banks of its rows and the generated lines.
#[derive(Default)]
struct Table {
    bundle: Vec<u8>,
    rows: String,
    families: String,
    runtime_max: usize,
    count: usize,
    /// Each row's runtime bytes (`RUNTIME_<NAME>`).
    consts: String,
    /// The children the placements' trees name (`Env::points`), and each GRAPHS row's set.
    point_sets: Vec<Vec<(u8, [i32; 2])>>,
    graph_points: String,
}

/// Cook every row of host/critter_families.json.
pub fn cook_critters(root: &std::path::Path) -> Result<()> {
    let manifest: serde_json::Value = serde_json::from_slice(&std::fs::read(root.join("host/critter_families.json"))?)?;
    let report: serde_json::Value = serde_json::from_slice(&std::fs::read(root.join("data/regions.json"))?)?;
    let source = Source::from_doctor(root)?;
    let mut scenes: BTreeMap<String, Scene> = BTreeMap::new();
    let mut tables: BTreeMap<String, Table> = BTreeMap::new();
    for row in manifest["families"].as_array().ok_or("critter families")? {
        let text = |k: &str| row[k].as_str().map(str::to_owned).ok_or_else(|| format!("critter family without {k}"));
        let (name, kind) = (text("name")?, text("kind")?);
        let table_name = row["table"].as_str().unwrap_or("critter").to_owned();
        let interpreter = row["interpreter"].as_bool().ok_or("critter family interpreter switch")?;
        let list = |k: &str| -> Vec<String> {
            row[k].as_array().map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_owned)).collect()).unwrap_or_default()
        };
        let (clip_names, event_names, state_names) = (list("clips"), list("events"), list("states"));
        if clip_names.len() > 8 || event_names.len() > 4 || state_names.len() > 8 {
            return Err(format!("{name}: more than 8 clips, 4 events or 8 states").into());
        }
        // `every`: the object may carry more than one FSM of that name (the Acid Flyer's lead `Tween`); all of them, in order.
        let wanted: Vec<(String, String, bool)> = row["fsms"]
            .as_array()
            .ok_or("critter fsms")?
            .iter()
            .map(|f| {
                let every = f["every"].as_bool().unwrap_or(false);
                (f["on"].as_str().unwrap_or("").to_owned(), f["name"].as_str().unwrap_or("").to_owned(), every)
            })
            .collect();
        let trigger_fsm = match row["trigger_on"].as_str() {
            Some(on) => wanted.iter().position(|(o, _, _)| o == on).ok_or("trigger_on names no FSM of the row")? as u8,
            None => 255,
        };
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
        let table = tables.entry(table_name.clone()).or_default();
        let family = table.count;
        table.count += 1;
        let mut banks: Vec<Cooked> = vec![];
        let mut offsets: Vec<usize> = vec![];
        let mut finite: Option<Vec<Option<u16>>> = None;
        // `(string id, AudioClip name)` of the clips the trees name (CritterFamily::sounds), the same for every placement.
        let mut sounds: Option<Vec<(u32, String)>> = None;
        for ((scene, id), (file, gid)) in &selected {
            if !scenes.contains_key(file) {
                scenes.insert(file.clone(), Scene::new(&source, file).map_err(|e| e.to_string())?);
            }
            let sc = &scenes[file];
            let kids = children(sc, *gid)?;
            let mut trees = vec![];
            for (on, fsm_name, every) in &wanted {
                let owner = if on.is_empty() {
                    *gid
                } else {
                    kids.iter().find(|k| k.0 == *on).ok_or_else(|| format!("{name} {scene}:{id}: no child {on}"))?.1
                };
                trees.extend(fsm_on(sc, owner, fsm_name, *every).map_err(|e| format!("{name} {scene}:{id}: {e}"))?);
            }
            let refs: Vec<(i64, &Value)> = trees.iter().map(|(g, f)| (*g, f)).collect();
            let hier = hierarchy(sc, *gid).map_err(|e| format!("{name} {scene}:{id}: {e}"))?;
            let cooked = cook_tree_in(&refs, None, &[], Some(&hier)).map_err(|e| format!("{name} {scene}:{id}: {e}"))?;
            // A reference's file id is its scene's, so the string ids are compared, not the references.
            let mut named: Vec<(u32, String)> = named_clips(sc, &trees)?
                .into_iter()
                .filter_map(|(key, clip)| cooked.string_id(&key).map(|i| (i, clip)))
                .collect();
            named.sort();
            if sounds.as_ref().is_some_and(|s| *s != named) {
                return Err(format!("{name} {scene}:{id}: the trees' AudioClips differ from the first placement's").into());
            }
            sounds = Some(named);
            let set = match table.point_sets.iter().position(|p| *p == cooked.points) {
                Some(i) => i,
                None => {
                    table.point_sets.push(cooked.points.clone());
                    table.point_sets.len() - 1
                }
            };
            write!(table.graph_points, "{set},")?;
            if let Some(first) = banks.first() {
                let clips_agree = clip_names.iter().all(|n| first.string_id(n) == cooked.string_id(n));
                let states_agree = state_names.iter().all(|n| first.state(0, n) == cooked.state(0, n));
                if first.events != cooked.events || !clips_agree || !states_agree {
                    return Err(format!("{name} {scene}:{id}: the tree's events, clip names or states differ from the first placement's").into());
                }
            }
            // The lengths of the once-clips the animation actions wait for, from the placement's own library.
            let lengths = clip_names.iter().map(|n| clip_ticks(sc, *gid, n)).collect::<Result<Vec<_>>>().map_err(|e| format!("{name} {scene}:{id}: {e}"))?;
            if finite.as_ref().is_some_and(|f| *f != lengths) {
                return Err(format!("{name} {scene}:{id}: clip lengths differ from the first placement's").into());
            }
            finite = Some(lengths);
            let index = match banks.iter().position(|b| b.bank == cooked.bank) {
                Some(i) => i,
                None => {
                    while table.bundle.len() % 4 != 0 {
                        table.bundle.push(0);
                    }
                    offsets.push(table.bundle.len());
                    table.bundle.extend_from_slice(&cooked.bank);
                    banks.push(cooked);
                    banks.len() - 1
                }
            };
            writeln!(table.rows, "({family},{scene},{id},{},{}),", offsets[index], banks[index].bank.len())?;
        }
        let first = &banks[0];
        let mut clips = [u32::MAX; 8];
        let mut env_clips = vec![];
        for (k, n) in clip_names.iter().enumerate() {
            // A clip the tree never names stays u32::MAX (the Pigeon names all four; a family may bind one only its caller plays).
            let Some(id) = first.string_id(n) else { continue };
            clips[k] = id;
            if let Some(Some(ticks)) = finite.as_ref().map(|f| f[k]) {
                env_clips.push((id, ticks));
            }
        }
        if env_clips.len() > 4 {
            return Err(format!("{name}: more than 4 once-clips for Env::clips").into());
        }
        env_clips.resize(4, (u32::MAX, 0));
        let mut events = [0xffu8; 4];
        for (k, n) in event_names.iter().enumerate() {
            events[k] = first.event(n).unwrap_or(0xff);
        }
        let mut states = [0xffu8; 8];
        for (k, n) in state_names.iter().enumerate() {
            states[k] = first.state(0, n).ok_or_else(|| format!("{name}: no state {n} in the first FSM"))?;
        }
        let runtime = banks.iter().map(|b| Bank::parse(&b.bank).map(|x| x.runtime_bytes()).unwrap_or(0)).max().unwrap_or(0);
        table.runtime_max = table.runtime_max.max(runtime);
        writeln!(table.consts, "pub const RUNTIME_{}:usize={runtime};", name.to_uppercase())?;
        writeln!(
            table.families,
            "    CritterFamily {{ name: \"{name}\", interpreter: {interpreter}, events: {events:?}, clips: {clips:?}, env_clips: {env_clips:?}, states: {states:?}, trigger_fsm: {trigger_fsm}, sounds: &{:?} }},",
            // Only a row whose adapter presents its sounds carries the names (`sounds` true): the rest would be resident
            // strings nothing reads.
            if row["sounds"].as_bool().unwrap_or(false) { sounds.unwrap_or_default() } else { vec![] }
        )?;
        let label = format!("{name}3");
        write_names_pub(root, &label, first).map_err(|e| e.to_string())?;
        write_families_pub(root, &label, &banks.iter().collect::<Vec<_>>()).map_err(|e| e.to_string())?;
        println!(
            "Critter family {name} (table {table_name}): {} placements, {} distinct banks, {} bank bytes, {runtime} runtime bytes, interpreter {interpreter}",
            selected.len(),
            banks.len(),
            banks.iter().map(|b| b.bank.len()).sum::<usize>()
        );
    }
    for (name, t) in &tables {
        let out = format!(
            "// Generated by host/hk-fsm critter.rs from host/critter_families.json; do not edit.\n\
             pub static BANK:[u8;{}]=*include_bytes!(\"{name}3.hkf3\");\n\
             /// (family, scene, source id, bank offset, bank length) per placement.\n\
             pub static GRAPHS:&[(u8,u16,u32,u16,u16)]=&[\n{}];\n\
             pub static FAMILIES:&[CritterFamily]=&[\n{}];\n\
             pub const RUNTIME_BYTES:usize={};\n{}\
             /// The children each placement's tree names, as `(entity handle, offset from the actor)` (`Env::points`), and the\n\
             /// set of each GRAPHS row.\n\
             pub static POINT_SETS:&[&[(u8,[i32;2])]]=&[{}];\n\
             pub static GRAPH_POINTS:&[u8]=&[{}];\n",
            t.bundle.len(),
            t.rows,
            t.families,
            t.runtime_max,
            t.consts,
            t.point_sets.iter().map(|p| format!("&{p:?}")).collect::<Vec<_>>().join(","),
            t.graph_points,
        );
        if t.point_sets.len() > 255 {
            return Err(format!("{name}: more than 255 point sets").into());
        }
        std::fs::write(root.join(format!("data/{name}3.hkf3")), &t.bundle)?;
        std::fs::write(root.join(format!("data/{name}_fsm3.rs")), out)?;
    }
    Ok(())
}
