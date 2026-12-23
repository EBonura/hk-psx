//! The table-driven recognizer for enemies that run their original PlayMaker trees on the compact actor tier
//! (host/enemy_families.json). Ported from host/enemy_family.py; the parity gate compares the two control records.
//!
//! A row names the placements (name prefixes and components), the FSMs they carry with the digest of each, the child
//! object whose trigger box the tree listens on, the clips the guest binds and the clip the object rests on. The
//! cooker for the banks is host/hk-fsm `enemy_family.rs`.

use crate::common::{component_records, err, get, kid, kids, py_round, Result};
use crate::cook_audio::{js, u};
use crate::false_knight::fsm_digest;
use crate::pyjson::Json;
use crate::recog::xy;
use hk_unity::scene::Scene;
use hk_unity::{Source, Value};

const MANIFEST: &str = include_str!("../../enemy_families.json");
const BASIS_TOLERANCE: f64 = 1e-5;

/// One FSM a row pins.
struct FsmRow {
    only_actor: Option<String>,
    on: String,
    name: String,
    digest: String,
}

/// One manifest row.
struct Row {
    name: String,
    id: i64,
    prefixes: Vec<String>,
    /// Names a prefix takes in that are another object (`Plant Turret Right` under `Plant Turret`).
    excludes: Vec<String>,
    components: Vec<String>,
    fsms: Vec<FsmRow>,
    trigger_child: Option<String>,
    rest: String,
    clips: Vec<String>,
    limitations: Vec<String>,
    /// The FSMs are authored off and the FSMActivator switches them on.
    activator: bool,
    /// The tree turns the object: any rotation of unit scale is admitted.
    turns: bool,
    /// Float variables whose initial value is the placement's, and variables the tree writes before it reads.
    vary: Vec<String>,
    unread_initials: Vec<String>,
    /// The x scale the tree gives the object as it starts (the art takes it).
    scale_x: Option<f64>,
    /// Any uniform positive scale of the placement is admitted (the art and box take it).
    scaled: bool,
    /// The tree moves its object and plays its clip on its first step (no rest-frame check).
    moves: bool,
    /// The HealthManager is invincible from this `invincibleFromDirection` (the guest's direction test; 0: none).
    blocks_from: i64,
    /// The family table carries the body boxes (`body: boxes`), not the spec.
    family_body: bool,
    /// An upright moving actor carries its own solid box in ActorSpec.bounds.
    placement_box: bool,
    /// The PlayerData bool the placements wait for: they come from a loader's alternative scene (host/enemy_family.py).
    after_flag: Option<String>,
    /// The child that carries the tk2dSprite and its animator, seated on the object (host/enemy_family.py `sprite_child`).
    sprite_child: Option<String>,
}

impl Row {
    fn trees_for<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a FsmRow> {
        self.fsms.iter().filter(move |f| f.only_actor.as_deref().is_none_or(|n| n == name))
    }

    /// Whether the row names a placement called `name`.
    fn names(&self, name: &str) -> bool {
        self.prefixes.iter().any(|p| name.starts_with(p.as_str())) && !self.excludes.iter().any(|p| name.starts_with(p.as_str()))
    }
}

fn rows() -> Result<Vec<Row>> {
    let json: serde_json::Value = serde_json::from_str(MANIFEST).map_err(|e| e.to_string())?;
    let strings = |row: &serde_json::Value, key: &str| -> Result<Vec<String>> {
        row[key]
            .as_array()
            .ok_or(format!("manifest row without {key}"))?
            .iter()
            .map(|s| s.as_str().map(str::to_owned).ok_or_else(|| "manifest string".to_string()))
            .collect()
    };
    let mut out = Vec::new();
    for row in json["families"].as_array().ok_or("families")? {
        let mut fsms = Vec::new();
        for f in row["fsms"].as_array().ok_or("fsms")? {
            if f.get("only_actor").is_some() && f["inert"].as_str().is_none() {
                return err("only inert FSMs may be placement-specific");
            }
            fsms.push(FsmRow {
                only_actor: f.get("only_actor").map(|v| v.as_str().map(str::to_owned).ok_or("fsm.only_actor")).transpose()?,
                on: f["on"].as_str().ok_or("fsm.on")?.to_owned(),
                name: f["name"].as_str().ok_or("fsm.name")?.to_owned(),
                digest: f["digest"].as_str().ok_or("fsm.digest")?.to_owned(),
            });
        }
        out.push(Row {
            name: row["name"].as_str().ok_or("name")?.to_owned(),
            id: row["id"].as_i64().ok_or("id")?,
            prefixes: strings(row, "name_prefixes")?,
            excludes: if row.get("exclude_prefixes").is_some() { strings(row, "exclude_prefixes")? } else { Vec::new() },
            components: strings(row, "components")?,
            fsms,
            trigger_child: row["trigger_child"].as_str().map(str::to_owned),
            rest: row["rest"].as_str().ok_or("rest")?.to_owned(),
            clips: strings(row, "clips")?,
            limitations: strings(row, "limitations")?,
            activator: row["activator"].as_bool().unwrap_or(false),
            turns: row["turns"].as_bool().unwrap_or(false),
            vary: if row.get("vary").is_some() { strings(row, "vary")? } else { Vec::new() },
            unread_initials: if row.get("unread_initials").is_some() { strings(row, "unread_initials")? } else { Vec::new() },
            scale_x: row["scale_x"].as_f64(),
            scaled: row["scaled"].as_bool().unwrap_or(false),
            moves: row["moves"].as_bool().unwrap_or(false),
            blocks_from: row["blocks_from"].as_i64().unwrap_or(0),
            family_body: row["body"].as_str() == Some("boxes"),
            placement_box: row["body"].as_str() == Some("placement_box"),
            after_flag: row["after_flag"].as_str().map(str::to_owned),
            sprite_child: row["sprite_child"].as_str().map(str::to_owned),
        });
    }
    Ok(out)
}

/// Whether a manifest row names a placement called `name`.
pub fn named(name: &str) -> Result<bool> {
    Ok(rows()?.iter().any(|r| r.names(name)))
}

/// The control record of a placement of a manifest family, or an error naming what differs.
pub fn recognize(sc: &Scene, source: &Source, gid: i64, name: &str) -> Result<Json> {
    let all = rows()?;
    let row = all
        .iter()
        .find(|r| r.names(name))
        .ok_or_else(|| format!("no enemy family row names {name}"))?;
    let records = component_records(sc, gid);
    if row.components.iter().any(|c| !records.iter().any(|r| r.1 == c)) {
        return err(format!("{}: a required component is missing", row.name));
    }
    let children = kids(sc, gid)?;
    let mut found: Vec<(String, String, &Value, bool)> = Vec::new();
    for r in records.iter().filter(|r| r.1 == "PlayMakerFSM") {
        if let Some(fsm) = r.2.get("fsm") {
            let n = fsm.get("name").and_then(Value::str).unwrap_or_default();
            found.push((String::new(), n, fsm, get(r.2, "m_Enabled")?.truthy()));
        }
    }
    for want in row.trees_for(name) {
        if !want.on.is_empty() && kid(&children, &want.on).is_none() {
            return err(format!("{}: missing child {}", row.name, want.on));
        }
    }
    for (on, k) in &children {
        for r in component_records(sc, *k).into_iter().filter(|r| r.1 == "PlayMakerFSM") {
            if let Some(fsm) = r.2.get("fsm") {
                let n = fsm.get("name").and_then(Value::str).unwrap_or_default();
                found.push((on.clone(), n, fsm, get(r.2, "m_Enabled")?.truthy()));
            }
        }
    }
    let mut keys: Vec<(&str, &str)> = found.iter().map(|f| (f.0.as_str(), f.1.as_str())).collect();
    keys.sort();
    let mut wanted: Vec<(&str, &str)> = row.trees_for(name).map(|f| (f.on.as_str(), f.name.as_str())).collect();
    wanted.sort();
    if keys != wanted {
        return err(format!("{}: unexpected PlayMaker FSM set", row.name));
    }
    // A row with `activator`: the FSMs are authored off and the FSMActivator switches them on (FSMActivator.Activate).
    if row.activator && !records.iter().any(|r| r.1 == "FSMActivator" && r.2.get("m_Enabled").is_some_and(Value::truthy)) {
        return err(format!("{}: no enabled FSMActivator to switch its trees on", row.name));
    }
    // Placement-varying initial values: the digest leaves them out (host/enemy_family.py).
    let ignore: Vec<&str> = row.vary.iter().chain(&row.unread_initials).map(String::as_str).collect();
    for want in row.trees_for(name) {
        let Some(hit) = found.iter().rev().find(|f| f.0 == want.on && f.1 == want.name) else {
            return err(format!("{}: FSM {} missing", row.name, want.name));
        };
        if (!hit.3 && !row.activator) || fsm_digest(hit.2, &ignore)? != want.digest {
            return err(format!("{}: FSM {} differs from the pinned original", row.name, want.name));
        }
    }
    let mut vary_q16 = Vec::new();
    for name in &row.vary {
        let values: Vec<f64> = found
            .iter()
            .filter_map(|f| f.2.get("variables").and_then(|v| v.get("floatVariables")).and_then(Value::list))
            .flatten()
            .filter(|v| v.get("name").and_then(Value::str).as_deref() == Some(name.as_str()))
            .filter_map(|v| v.get("value").and_then(Value::float))
            .collect();
        let [value] = values.as_slice() else { return err(format!("{}: expected one float variable {name}", row.name)) };
        vary_q16.push(Json::Int(py_round(value * 65536.0)));
    }
    let zero = |v: &Value, keys: &[&str], want: f64| -> bool {
        keys.iter().all(|k| v.get(k).and_then(Value::float) == Some(want))
    };
    let trigger_q16 = match &row.trigger_child {
        Some(child) => trigger_box(sc, &children, &row.name, child)?,
        // A tree that listens on no trigger box gets a box at the origin it never reads.
        None => [0; 4],
    };
    // The world basis: a quarter turn of unit scale, or any proper rotation of unit scale for a tree that turns its object.
    let tid = *sc.go_transform.get(&gid).ok_or("actor has no transform")?;
    let mut m = u(sc.world(tid))?;
    // The guest mirrors the sprite and body together. A centred wake trigger is invariant.
    let direction = if row.placement_box && m[0][0] < 0.0 { 1 } else { -1 };
    if direction == 1 {
        m[0][0] = -m[0][0];
        m[1][0] = -m[1][0];
    }
    let degrees = m[1][0].atan2(m[0][0]).to_degrees();
    let (rotation_q16, cos, sin) = if row.placement_box {
        if trigger_q16[0] != -trigger_q16[2] {
            return err("unsupported placement box basis or trigger");
        }
        (0, 1.0, 0.0)
    } else if row.turns {
        (py_round(degrees.rem_euclid(360.0) * 65536.0).rem_euclid(360 * 65536), degrees.to_radians().cos(), degrees.to_radians().sin())
    } else {
        let quarter = py_round(degrees / 90.0).rem_euclid(4);
        let (cos, sin) = [(1.0, 0.0), (0.0, 1.0), (-1.0, 0.0), (0.0, -1.0)][quarter as usize];
        (quarter * 90 * 65536, cos, sin)
    };
    let basis = [[cos, -sin], [sin, cos]];
    // A `scaled` row admits a uniform positive scale: the basis divided by it must be the rotation.
    let s = if row.scaled && !row.placement_box { m[0][0].hypot(m[1][0]) } else { 1.0 };
    if s <= 0.0 || (0..2).any(|i| (0..2).any(|j| (m[i][j] / s - basis[i][j]).abs() > BASIS_TOLERANCE)) {
        return err("unsupported enemy family rotation or scale");
    }
    // `sprite_child`: the sprite and its animator sit on a child seated on the object (host/enemy_family.py).
    let art_records = match &row.sprite_child {
        None => records.clone(),
        Some(want) => {
            let kid = children.iter().find(|k| k.0 == *want).ok_or_else(|| format!("{}: missing child {want}", row.name))?.1;
            let t = sc.transform(*sc.go_transform.get(&kid).ok_or("sprite child transform")?).ok_or("sprite child transform")?;
            let seated = t.get("m_LocalPosition").is_some_and(|v| zero(v, &["x", "y"], 0.0))
                && t.get("m_LocalScale").is_some_and(|v| zero(v, &["x", "y", "z"], 1.0))
                && t.get("m_LocalRotation").is_some_and(|v| zero(v, &["x", "y", "z"], 0.0) && zero(v, &["w"], 1.0));
            if !sc.active(kid) || !seated {
                return err(format!("{}: the {want} child is not seated on the actor", row.name));
            }
            component_records(sc, kid)
        }
    };
    let animator = art_records.iter().rev().find(|r| r.1 == "tk2dSpriteAnimator").map(|r| r.2);
    let sprite = art_records.iter().rev().find(|r| r.1 == "tk2dSprite").map(|r| r.2);
    let (Some(animator), Some(sprite)) = (animator, sprite) else {
        return err(format!("{}: unsupported sprite scale", row.name));
    };
    let scale = get(sprite, "_scale")?;
    if !zero(scale, &["x", "y", "z"], 1.0) {
        return err(format!("{}: unsupported sprite scale", row.name));
    }
    let library = u(source.read(&u(sc.deref(get(animator, "library")?))?))?;
    let clips = get(&library, "clips")?.list().unwrap_or(&[]);
    let by_name = |n: &str| clips.iter().find(|c| c.get("name").and_then(Value::str).as_deref() == Some(n));
    if row.clips.iter().any(|c| by_name(c).is_none()) {
        return err(format!("{}: animation library lacks a clip", row.name));
    }
    if row.activator {
        // FSMActivator.Activate plays the animator's default clip: the object shows it until its tree plays one.
        let default = get(animator, "defaultClipId")?.int().and_then(|i| usize::try_from(i).ok()).and_then(|i| clips.get(i));
        if default.and_then(|c| c.get("name")).and_then(Value::str).as_deref() != Some(row.rest.as_str()) {
            return err(format!("{}: the default clip FSMActivator plays is not {}", row.name, row.rest));
        }
    } else if !row.moves {
        let rest = by_name(&row.rest).ok_or("rest clip")?;
        let last = get(rest, "frames")?.list().unwrap_or(&[]).last().and_then(|f| f.get("spriteId")).and_then(Value::int);
        if last != get(sprite, "_spriteId")?.int() {
            return err(format!("{}: the authored sprite is not the last frame of {}", row.name, row.rest));
        }
    }
    let mut bindings = vec![("walk".to_string(), js(&row.rest)), ("turn".to_string(), js(&row.rest))];
    for (i, c) in row.clips.iter().enumerate() {
        bindings.push((format!("f{i}"), js(c)));
    }
    let mut record = vec![
        ("kind".into(), js("FsmActor")),
        ("guest_enabled".into(), Json::Bool(true)),
        ("family".into(), js(&row.name)),
        ("family_id".into(), Json::Int(row.id)),
        ("rotation_q16".into(), Json::Int(rotation_q16)),
        ("vary_q16".into(), Json::List(vary_q16)),
        ("trigger_q16".into(), Json::List(trigger_q16.iter().map(|&v| Json::Int(v)).collect())),
        ("no_corpse".into(), Json::Bool(true)),
        ("art_axes".into(), js("basis")),
        ("art_bindings".into(), Json::Obj(bindings)),
    ];
    if let Some(sx) = row.scale_x {
        record.push(("art_sx".into(), Json::Float(sx)));
    }
    // `blocks_from`: an invincible HealthManager that blocks from one direction (HealthManager.IsBlockingByDirection); the
    // guest tests the direction (`fsm_actor::blocks`), so the spec's own flag is off.
    if row.blocks_from != 0 {
        let health = records.iter().find(|r| r.1 == "HealthManager").map(|r| r.2).ok_or("HealthManager")?;
        if !get(health, "invincible")?.truthy() || get(health, "invincibleFromDirection")?.int() != Some(row.blocks_from) {
            return err(format!("{}: the HealthManager does not block from direction {}", row.name, row.blocks_from));
        }
        record.push(("invincible".into(), Json::Bool(false)));
        record.push(("invincible_from_direction".into(), Json::Int(row.blocks_from)));
    }
    if row.family_body {
        record.push(("family_body".into(), Json::Bool(true)));
    }
    if row.placement_box {
        record.push(("placement_box".into(), Json::Bool(true)));
        record.push(("initial_direction".into(), Json::Int(direction)));
    }
    if let Some(flag) = &row.after_flag {
        if sc.after_flag(gid) != Some(flag.as_str()) {
            return err(format!("{}: not a placement of an alternative scene loaded after {flag}", row.name));
        }
        record.push(("admit_from_additive_scene".into(), Json::Bool(true)));
    }
    record.push(("limitations".into(), Json::List(row.limitations.iter().map(|s| js(s)).collect())));
    Ok(Json::Obj(record))
}

/// The trigger box of child `child`, seated on the actor (unit scale, no turn; its local offset moves the box), in the
/// actor's own frame (Q16).
fn trigger_box(sc: &Scene, children: &[(String, i64)], family: &str, child: &str) -> Result<[i64; 4]> {
    let trigger = kid(children, child).ok_or("trigger child")?;
    let ttid = *sc.go_transform.get(&trigger).ok_or("trigger transform")?;
    let local = sc.transform(ttid).ok_or("transform missing")?;
    let zero = |v: &Value, keys: &[&str], want: f64| -> bool {
        keys.iter().all(|k| v.get(k).and_then(Value::float) == Some(want))
    };
    // Seated: unit scale and no turn. A child moved off the origin (the Prayer Slug's Wake Region) carries its box with it.
    if !sc.active(trigger)
        || !zero(get(local, "m_LocalScale")?, &["x", "y", "z"], 1.0)
        || !(zero(get(local, "m_LocalRotation")?, &["x", "y", "z"], 0.0)
            && get(local, "m_LocalRotation")?.get("w").and_then(Value::float) == Some(1.0))
    {
        return err(format!("{family}: the {child} child is not seated on the actor"));
    }
    let trigger_records = component_records(sc, trigger);
    let boxes: Vec<&Value> = trigger_records.iter().filter(|r| r.1 == "BoxCollider2D").map(|r| r.2).collect();
    if boxes.len() != 1 || !get(boxes[0], "m_Enabled")?.truthy() || !get(boxes[0], "m_IsTrigger")?.truthy() {
        return err(format!("{family}: unsupported {child} trigger"));
    }
    let (box_offset, at) = (xy(boxes[0], "m_Offset")?, xy(local, "m_LocalPosition")?);
    let offset = [box_offset[0] + at[0], box_offset[1] + at[1]];
    let size = xy(boxes[0], "m_Size")?;
    Ok([
        py_round((offset[0] - size[0] / 2.0) * 65536.0),
        py_round((offset[1] - size[1] / 2.0) * 65536.0),
        py_round((offset[0] + size[0] / 2.0) * 65536.0),
        py_round((offset[1] + size[1] / 2.0) * 65536.0),
    ])
}

#[test]
fn only_the_grimmkin_placement_needs_the_extra_tree() {
    let row = rows().unwrap().into_iter().find(|r| r.name == "grass_hopper").unwrap();
    let tree_names = |name: &str| row.trees_for(name).map(|f| f.name.clone()).collect::<Vec<_>>();
    for n in 0..8 {
        let name = if n == 0 { "Grass Hopper".to_owned() } else { format!("Grass Hopper ({n})") };
        assert!(row.names(&name));
        if n == 3 {
            assert_eq!(tree_names(&name), ["Crazy Hopper", "FSM", "Damage Flash"]);
        } else {
            assert_eq!(tree_names(&name), ["Crazy Hopper", "Damage Flash"]);
        }
    }
}

#[test]
#[ignore = "requires the installed game"]
fn every_authored_grass_hopper_matches_its_own_pinned_tree_set() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let source = Source::from_doctor(&root).unwrap();
    let sc = Scene::new(&source, "level151").unwrap();
    let mut count = 0;
    for &gid in sc.gos.keys() {
        let name = sc.go(gid).and_then(|g| g.get("m_Name")).and_then(Value::str).unwrap_or_default();
        if !name.starts_with("Grass Hopper") || !sc.active(gid) {
            continue;
        }
        recognize(&sc, &source, gid, &name).unwrap();
        let wrong = if name == "Grass Hopper (3)" { "Grass Hopper" } else { "Grass Hopper (3)" };
        assert!(recognize(&sc, &source, gid, wrong).is_err());
        count += 1;
    }
    assert_eq!(count, 8);
}

#[test]
fn gulka_with_the_detached_alert_cannot_use_the_common_tree() {
    let rows = rows().unwrap();
    let matching = |name: &str| rows.iter().filter(|r| r.names(name)).map(|r| r.name.clone()).collect::<Vec<_>>();
    assert_eq!(matching("Plant Turret Right"), ["plant_turret_right"]);
    assert_eq!(matching("Plant Turret (5)"), ["plant_turret"]);
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let source = Source::from_doctor(&root).unwrap();
    let sc = Scene::new(&source, "level141").unwrap();
    recognize(&sc, &source, 800, "Plant Turret Right").unwrap();
    assert!(recognize(&sc, &source, 800, "Plant Turret").is_err());
}

#[test]
#[ignore = "requires the installed game"]
fn gulka_detached_scenery_brackets_every_original_turret() {
    use crate::common::{f64_of, int_of};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let source = Source::from_doctor(&root).unwrap();
    let cook = std::fs::read_to_string(root.join("host/cook.py")).unwrap();
    let table = cook.split_once("\nGULKA_PLANES=").unwrap().1.split_once("\n\n").unwrap().0;
    let planes: serde_json::Value = serde_json::from_str(table).unwrap();
    assert_eq!(planes.as_object().unwrap().len(), 3);
    for (file, count) in [("level140", 3), ("level141", 6), ("level156", 3)] {
        let sc = Scene::new(&source, file).unwrap();
        let mut left = planes[file].as_object().unwrap().clone();
        assert_eq!(left.len(), count * 2);
        for &gid in sc.gos.keys() {
            let name = sc.go(gid).and_then(|g| g.get("m_Name")).and_then(Value::str).unwrap_or_default();
            if !name.starts_with("Plant Turret") || !sc.active(gid) {
                continue;
            }
            let parts = kids(&sc, gid).unwrap();
            for (leaf, depth) in [("Under", 0.01), ("Cover", -0.01)] {
                let child = kid(&parts, leaf).unwrap();
                assert!(sc.active(child));
                let records = component_records(&sc, child);
                let find = |kind| records.iter().find(|r| r.1 == kind).unwrap();
                let (id, _, sprite) = *find("tk2dSprite");
                let local = get(find("Transform").2, "m_LocalPosition").unwrap();
                let key = sc.sid(id);
                assert_eq!(left.remove(&key).unwrap().as_f64(), Some(depth), "{key}");
                assert!((f64_of(local, "z").unwrap() - depth).abs() < 1e-6);
                assert_eq!(int_of(sprite, "_spriteId").unwrap(), 18);
                assert_eq!(int_of(find("MeshRenderer").2, "m_Enabled").unwrap(), 1);
                assert_eq!(int_of(find("tk2dSpriteAnimator").2, "playAutomatically").unwrap(), 0);
            }
        }
        assert!(left.is_empty(), "unmatched {file} entries: {left:?}");
    }
}
