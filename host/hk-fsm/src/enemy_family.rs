//! The enemy-family cooker: host/enemy_families.json rows to HKFSM03 banks and the tables the guest's
//! `hk_sim::fsm_actor` reads (docs/ENEMY-FAMILIES.md).
//!
//! For each row it finds every placement of the family in the admitted scenes (the scene files of
//! `data/regions.json`), takes the FSMs the row names (the inert ones dropped, each logged), cooks them as one
//! tree, requires every placement to cook to the same bank, and writes
//!
//! * `data/<name>3.hkf3`, `data/<name>3_names.txt`, `data/<name>3_families.txt` (the action families, which
//!   `host/code_modules.py` turns into the modules a room carries), and
//! * one `data/enemy_families.rs` for all rows: the bank, its runtime size, the clips (frames, rate, wrap),
//!   the clip a string of the tree names, the clip lengths the animation actions need, the hurt box each
//!   frame of a clip puts on the sprite (tk2d writes a Box sprite's collider into the object each time the
//!   frame changes). The trigger box of the child the tree listens on is authored per placement, so it rides in the
//!   control record and the actor spec (host/enemy_family.py).
//!
//! Python twin of the admission rules: host/enemy_family.py. Rust twin: host/hk-cook/src/enemy_family.rs.
use crate::cook3::{cook_tree_zeroed, write_families_pub, write_names_pub, Cooked};
use hk_format::fsm3::Bank;
use hk_unity::scene::Scene;
use hk_unity::{Source, Value};
use std::collections::BTreeSet;
use std::fmt::Write;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

/// One FSM a row names.
struct FsmRow {
    on: String,
    name: String,
    inert: bool,
}

/// One manifest row.
struct Row {
    name: String,
    id: u8,
    prefixes: Vec<String>,
    /// Names a prefix takes in that are another object.
    excludes: Vec<String>,
    fsms: Vec<FsmRow>,
    rest: String,
    clips: Vec<String>,
    /// The bank's runtime block in bytes, pinned in the manifest so the Python cook can lay out the room's state block without parsing banks.
    runtime: usize,
    /// Children whose positions the tree reads (a spawn point, an effect sprite): their entity handles and local offsets go
    /// in the family table (`Env::points`).
    points: Vec<String>,
    /// The tree turns the object (iTweenRotateTo, LookAt2dGameObjectSmooth, RotateTo).
    turns: bool,
    /// The object's own collider (`Family::body`): "circle" (a CircleCollider2D as its 2r square) or "box" (a BoxCollider2D,
    /// scaled by the placement's local scale), always there; anything else: none.
    body: Option<String>,
    /// The object is a kinematic body its tree moves (`Family::moves`).
    moves: bool,
    /// The x scale the tree gives the object as it starts (the Lazy Flyer's SetScale x = 1 or -1 over an authored 0.83):
    /// the box and the art take it instead of the placement's.
    scale_x: Option<f64>,
    /// Float variables whose initial value is the placement's (the control record carries it; the bank holds zero).
    vary: Vec<String>,
    /// Variables whose initial value differs between placements but that the tree writes before it reads them: the bank
    /// holds zero for every placement.
    unread_initials: Vec<String>,
    /// The row names a shot module (host/plant_turret.py): its art is the clip after the bound ones.
    shot: bool,
}

fn manifest(root: &std::path::Path) -> Result<Vec<Row>> {
    let text = std::fs::read(root.join("host/enemy_families.json"))?;
    let json: serde_json::Value = serde_json::from_slice(&text)?;
    let mut rows = Vec::new();
    for row in json["families"].as_array().ok_or("families")? {
        let strings = |key: &str| -> Result<Vec<String>> {
            row[key]
                .as_array()
                .ok_or(format!("manifest row without {key}"))?
                .iter()
                .map(|s| s.as_str().map(str::to_owned).ok_or_else(|| "manifest string".into()))
                .collect()
        };
        let mut fsms = Vec::new();
        for f in row["fsms"].as_array().ok_or("fsms")? {
            fsms.push(FsmRow {
                on: f["on"].as_str().ok_or("fsm.on")?.to_owned(),
                name: f["name"].as_str().ok_or("fsm.name")?.to_owned(),
                inert: f.get("inert").is_some(),
            });
        }
        rows.push(Row {
            name: row["name"].as_str().ok_or("name")?.to_owned(),
            id: u8::try_from(row["id"].as_u64().ok_or("id")?)?,
            prefixes: strings("name_prefixes")?,
            excludes: match row.get("exclude_prefixes") {
                Some(_) => strings("exclude_prefixes")?,
                None => Vec::new(),
            },
            fsms,
            rest: row["rest"].as_str().ok_or("rest")?.to_owned(),
            clips: strings("clips")?,
            runtime: row["runtime"].as_u64().ok_or("runtime")? as usize,
            points: match row.get("points") {
                Some(_) => strings("points")?,
                None => Vec::new(),
            },
            turns: row.get("turns").and_then(serde_json::Value::as_bool).unwrap_or(false),
            body: row.get("body").and_then(serde_json::Value::as_str).map(str::to_owned),
            moves: row.get("moves").and_then(serde_json::Value::as_bool).unwrap_or(false),
            scale_x: row.get("scale_x").and_then(serde_json::Value::as_f64),
            vary: match row.get("vary") {
                Some(_) => strings("vary")?,
                None => Vec::new(),
            },
            unread_initials: match row.get("unread_initials") {
                Some(_) => strings("unread_initials")?,
                None => Vec::new(),
            },
            shot: row.get("shot").is_some(),
        });
    }
    for (i, r) in rows.iter().enumerate() {
        if usize::from(r.id) != i {
            return Err(format!("enemy family {} has id {}, expected {i}", r.name, r.id).into());
        }
    }
    Ok(rows)
}

pub(crate) fn go_of(tree: &Value) -> Option<i64> {
    tree.get("m_GameObject").and_then(|g| g.get("m_PathID")).and_then(Value::int)
}

/// The `(path id, type, tree)` of every object of the scene on GameObject `gid`.
pub(crate) fn records<'a>(sc: &'a Scene, gid: i64) -> Vec<(i64, &'a str, &'a Value)> {
    sc.objects.iter().filter(|o| go_of(&o.tree) == Some(gid)).map(|o| (o.id, o.typename.as_str(), &o.tree)).collect()
}

/// Child GameObjects of `gid` by name.
pub(crate) fn children(sc: &Scene, gid: i64) -> Result<Vec<(String, i64)>> {
    let tid = *sc.go_transform.get(&gid).ok_or("actor has no transform")?;
    let mut out = Vec::new();
    for c in sc.transform(tid).and_then(|t| t.get("m_Children")).and_then(Value::list).unwrap_or(&[]) {
        let child_t = c.get("m_PathID").and_then(Value::int).ok_or("child")?;
        let kid = sc.transform(child_t).and_then(go_of).ok_or("child object")?;
        let name = sc.go(kid).and_then(|g| g.get("m_Name")).and_then(Value::str).unwrap_or_default();
        out.push((name, kid));
    }
    Ok(out)
}

fn q16(v: f64) -> i32 {
    (v * 65536.0).round_ties_even() as i32
}

/// A placement of a family: the FSMs of the tree in manifest order, with the object each one owns.
struct Placement {
    scene: String,
    source_id: i64,
    fsms: Vec<(i64, Value)>,
    library: String,
    /// The row's points: each child's path id and local offset (Q16).
    points: Vec<(i64, [i32; 2])>,
    /// The root's CircleCollider2D as its 2r square (Q16), when the row asks for it.
    body: Option<[i32; 4]>,
}

/// Every placement of `row` in one scene.
fn scan(sc: &Scene, row: &Row, out: &mut Vec<Placement>) -> Result<()> {
    for o in &sc.objects {
        if o.typename != "HealthManager" || !o.tree.get("m_Enabled").is_some_and(Value::truthy) {
            continue;
        }
        let Some(gid) = go_of(&o.tree) else { continue };
        let name = sc.go(gid).and_then(|g| g.get("m_Name")).and_then(Value::str).unwrap_or_default();
        if !row.prefixes.iter().any(|p| name.starts_with(p.as_str()))
            || row.excludes.iter().any(|p| name.starts_with(p.as_str()))
            || !sc.active(gid)
        {
            continue;
        }
        let own = records(sc, gid);
        let kids = children(sc, gid)?;
        let mut fsms = Vec::new();
        for want in &row.fsms {
            let owner = if want.on.is_empty() {
                gid
            } else {
                kids.iter().find(|k| k.0 == want.on).ok_or(format!("{name}: no child {}", want.on))?.1
            };
            let hits: Vec<&Value> = records(sc, owner)
                .into_iter()
                .filter(|r| r.1 == "PlayMakerFSM")
                .filter_map(|r| r.2.get("fsm"))
                .filter(|f| f.get("name").and_then(Value::str).as_deref() == Some(want.name.as_str()))
                .collect();
            if hits.len() != 1 {
                return Err(format!("{name}: expected one FSM {} on {:?}", want.name, want.on).into());
            }
            if !want.inert {
                fsms.push((owner, hits[0].clone()));
            }
        }
        let animator = own
            .iter()
            .find(|r| r.1 == "tk2dSpriteAnimator")
            .ok_or(format!("{name}: no animator"))?
            .2;
        let library = sc.deref(animator.get("library").ok_or("library")?)?.sid();
        let mut points = Vec::new();
        for want in &row.points {
            let kid = kids.iter().find(|k| k.0 == *want).ok_or(format!("{name}: no child {want}"))?.1;
            let tid = *sc.go_transform.get(&kid).ok_or("point transform")?;
            let p = sc.transform(tid).and_then(|t| t.get("m_LocalPosition")).ok_or("point position")?;
            let c = |k: &str| p.get(k).and_then(Value::float).ok_or("point coordinate");
            points.push((kid, [q16(c("x")?), q16(c("y")?)]));
        }
        let body = if row.body.as_deref() == Some("box") {
            let boxes: Vec<&Value> = own.iter().filter(|r| r.1 == "BoxCollider2D").map(|r| r.2).collect();
            let [b] = boxes.as_slice() else { return Err(format!("{name}: expected one BoxCollider2D").into()) };
            if !b.get("m_Enabled").is_some_and(Value::truthy) {
                return Err(format!("{name}: its BoxCollider2D is off").into());
            }
            let tid = *sc.go_transform.get(&gid).ok_or("actor transform")?;
            let scale = sc.transform(tid).and_then(|t| t.get("m_LocalScale")).ok_or("actor scale")?;
            let f = |v: Option<&Value>| v.and_then(Value::float).ok_or("box field");
            let (sx, sy) = (row.scale_x.map_or_else(|| f(scale.get("x")).map(f64::abs), Ok)?, f(scale.get("y"))?.abs());
            let (offset, size) = (b.get("m_Offset"), b.get("m_Size"));
            let (ox, oy) = (f(offset.and_then(|o| o.get("x")))? * sx, f(offset.and_then(|o| o.get("y")))? * sy);
            let (hx, hy) = (f(size.and_then(|o| o.get("x")))? * sx / 2.0, f(size.and_then(|o| o.get("y")))? * sy / 2.0);
            Some([q16(ox - hx), q16(oy - hy), q16(ox + hx), q16(oy + hy)])
        } else if row.body.as_deref() == Some("circle") {
            let circles: Vec<&Value> = own.iter().filter(|r| r.1 == "CircleCollider2D").map(|r| r.2).collect();
            let [circle] = circles.as_slice() else { return Err(format!("{name}: expected one CircleCollider2D").into()) };
            if !circle.get("m_Enabled").is_some_and(Value::truthy) {
                return Err(format!("{name}: its CircleCollider2D is off").into());
            }
            let f = |v: Option<&Value>| v.and_then(Value::float).ok_or("circle field");
            let offset = circle.get("m_Offset");
            let (ox, oy) = (f(offset.and_then(|o| o.get("x")))?, f(offset.and_then(|o| o.get("y")))?);
            let r = f(circle.get("m_Radius"))?;
            Some([q16(ox - r), q16(oy - r), q16(ox + r), q16(oy + r)])
        } else {
            None
        };
        out.push(Placement { scene: sc.base.name.clone(), source_id: o.id, fsms, library, points, body });
    }
    Ok(())
}

/// A clip as the guest reads it.
struct ClipRow {
    frames: u8,
    fps: u8,
    wrap: u8,
    loop_start: u8,
    /// The frame tk2d raises the clip's trigger event on (255: none; a clip with two is refused).
    trigger: u8,
}

/// The cooked clips of the row's library and the box each of their frames puts on the sprite.
struct Library {
    clips: Vec<ClipRow>,
    boxes: Vec<(u8, u8, [i32; 4])>,
}

fn library(sc: &Scene, row: &Row) -> Result<Library> {
    let source = sc.source;
    // The first placement's animator names the library; every placement's library id was checked equal.
    let hm = sc
        .objects
        .iter()
        .find(|o| {
            o.typename == "HealthManager"
                && go_of(&o.tree)
                    .and_then(|g| sc.go(g))
                    .and_then(|g| g.get("m_Name"))
                    .and_then(Value::str)
                    .is_some_and(|n| {
                        row.prefixes.iter().any(|p| n.starts_with(p.as_str())) && !row.excludes.iter().any(|p| n.starts_with(p.as_str()))
                    })
        })
        .ok_or("no placement")?;
    let gid = go_of(&hm.tree).ok_or("object")?;
    let animator = records(sc, gid).into_iter().find(|r| r.1 == "tk2dSpriteAnimator").ok_or("animator")?.2;
    let lib_obj = sc.deref(animator.get("library").ok_or("library")?)?;
    let lib = source.read(&lib_obj)?;
    let mut clips = Vec::new();
    let mut boxes = Vec::new();
    for (slot, name) in row.clips.iter().enumerate() {
        let clip = lib
            .get("clips")
            .and_then(Value::list)
            .unwrap_or(&[])
            .iter()
            .find(|c| c.get("name").and_then(Value::str).as_deref() == Some(name.as_str()))
            .ok_or(format!("library lacks clip {name}"))?;
        let frames = clip.get("frames").and_then(Value::list).ok_or("frames")?;
        let fps = clip.get("fps").and_then(Value::float).ok_or("fps")?;
        if fps.fract() != 0.0 || !(1.0..=60.0).contains(&fps) || frames.is_empty() || frames.len() > 255 {
            return Err(format!("clip {name}: unsupported rate or length").into());
        }
        let wrap = clip.get("wrapMode").and_then(Value::int).ok_or("wrapMode")?;
        let wrap = match (wrap, frames.len()) {
            (0..=2, _) => wrap as u8,
            // Single holds one frame, which is Once for a one-frame clip.
            (6, 1) => 2,
            _ => return Err(format!("clip {name}: unsupported wrap mode {wrap}").into()),
        };
        let loop_start = clip.get("loopStart").and_then(Value::int).unwrap_or(0) as u8;
        let triggers: Vec<usize> =
            frames.iter().enumerate().filter(|(_, f)| f.get("triggerEvent").is_some_and(Value::truthy)).map(|(i, _)| i).collect();
        let trigger = match triggers.as_slice() {
            [] => 255,
            [one] => *one as u8,
            _ => return Err(format!("clip {name}: more than one trigger frame").into()),
        };
        clips.push(ClipRow { frames: frames.len() as u8, fps: fps as u8, wrap, loop_start, trigger });
        let mut held: Option<[i32; 4]> = None;
        for (index, frame) in frames.iter().enumerate() {
            let coll = source.deref(&lib_obj.file, frame.get("spriteCollection").ok_or("spriteCollection")?)?;
            let collection = source.read(&coll)?;
            let id = frame.get("spriteId").and_then(Value::int).ok_or("spriteId")? as usize;
            let def = collection
                .get("spriteDefinitions")
                .and_then(Value::list)
                .and_then(|d| d.get(id))
                .ok_or("sprite definition")?;
            // Box (2): the centre and half extents of the frame. None (1): no collider. Unset (0): the last box stays.
            let now = match def.get("colliderType").and_then(Value::int) {
                Some(2) => {
                    let v = def.get("colliderVertices").and_then(Value::list).ok_or("colliderVertices")?;
                    let n = |i: usize, k: &str| v.get(i).and_then(|p| p.get(k)).and_then(Value::float).ok_or("vertex");
                    let (cx, cy, hx, hy) = (n(0, "x")?, n(0, "y")?, n(1, "x")?, n(1, "y")?);
                    Some([q16(cx - hx), q16(cy - hy), q16(cx + hx), q16(cy + hy)])
                }
                Some(1) => None,
                Some(0) => held,
                other => return Err(format!("clip {name} frame {index}: collider type {other:?}").into()),
            };
            held = now;
            // A dead actor takes no hit, so the death clip's frames need no box.
            if let Some(b) = now.filter(|_| name != "Death") {
                boxes.push((slot as u8, index as u8, b));
            }
        }
    }
    Ok(Library { clips, boxes })
}

fn rust_bytes(name: &str) -> String {
    name.to_ascii_uppercase()
}

/// Cook every row of the manifest. `data/regions.json` names the scenes the build admits.
pub fn cook_families(root: &std::path::Path) -> Result<()> {
    let rows = manifest(root)?;
    let source = Source::from_doctor(root)?;
    let regions: serde_json::Value = serde_json::from_slice(&std::fs::read(root.join("data/regions.json"))?)?;
    let mut files = BTreeSet::new();
    for region in regions["regions"].as_array().ok_or("regions")? {
        files.insert(region["scene_file"].as_str().ok_or("scene_file")?.to_owned());
    }
    let mut scenes = Vec::new();
    for file in &files {
        scenes.push(Scene::new(&source, file).map_err(|e| e.to_string())?);
    }
    let mut rs = String::from("// Generated by host/hk-fsm enemy_family.rs; do not edit.\n");
    let mut families = String::new();
    let mut runtimes = Vec::new();
    for row in &rows {
        let mut placements = Vec::new();
        for sc in &scenes {
            scan(sc, row, &mut placements)?;
        }
        if placements.is_empty() {
            return Err(format!("enemy family {}: no placement in the admitted scenes", row.name).into());
        }
        let mut cooked: Option<Cooked> = None;
        let mut dropped = 0usize;
        // The row's points as `(entity handle, local offset)`, and the body box: the same for every placement.
        let mut points: Option<Vec<(u8, [i32; 2])>> = None;
        for p in &placements {
            let trees: Vec<(i64, &Value)> = p.fsms.iter().map(|(g, f)| (*g, f)).collect();
            let zeroed: Vec<String> = row.vary.iter().chain(&row.unread_initials).cloned().collect();
            let c = cook_tree_zeroed(&trees, None, &zeroed).map_err(|e| format!("{} {}:{}: {e}", row.name, p.scene, p.source_id))?;
            let mut these = Vec::new();
            for (kid, offset) in &p.points {
                let h = *c.entities.get(kid).ok_or(format!("{} {}:{}: the tree never names point {kid}", row.name, p.scene, p.source_id))?;
                these.push((h, *offset));
            }
            match &points {
                None => points = Some(these),
                Some(first) if *first != these => {
                    return Err(format!("{}: points differ at {}:{}", row.name, p.scene, p.source_id).into())
                }
                _ => {}
            }
            if p.body != placements[0].body {
                return Err(format!("{}: the body collider differs at {}:{}", row.name, p.scene, p.source_id).into());
            }
            match &cooked {
                None => cooked = Some(c),
                Some(first) if first.bank != c.bank => {
                    return Err(format!("{}: placements cook to different banks ({}:{})", row.name, p.scene, p.source_id).into())
                }
                _ => {}
            }
            dropped += row.fsms.iter().filter(|f| f.inert).count();
        }
        let bank = cooked.ok_or("bank")?;
        if let Some(p) = placements.iter().find(|p| p.library != placements[0].library) {
            return Err(format!("{}: {}:{} has another animation library than {}:{}", row.name, p.scene, p.source_id, placements[0].scene, placements[0].source_id).into());
        }
        // The library is read once, from the first scene that holds a placement.
        let lib_scene = scenes
            .iter()
            .find(|sc| sc.base.name == placements[0].scene)
            .ok_or("scene of the first placement")?;
        let lib = library(lib_scene, row)?;
        let runtime = Bank::parse(&bank.bank).map_err(|e| format!("{e:?}"))?.runtime_bytes();
        if runtime != row.runtime {
            return Err(format!("{}: the cooked runtime block is {runtime} bytes, host/enemy_families.json pins {}", row.name, row.runtime).into());
        }
        // Which clip a string of the tree names, and how long the finite ones the animation actions wait for are.
        let mut slots = Vec::new();
        let mut env_clips = Vec::new();
        for (slot, clip) in row.clips.iter().enumerate() {
            let Some(id) = bank.string_id(clip) else { continue };
            slots.push((id, slot as u8));
            let c = &lib.clips[slot];
            if c.wrap == 2 {
                let ticks = u32::from(c.frames) * 60;
                if ticks % u32::from(c.fps) != 0 {
                    return Err(format!("{}: clip {clip} does not last a whole number of ticks", row.name).into());
                }
                env_clips.push((id, ticks / u32::from(c.fps)));
            }
        }
        if env_clips.len() > 4 {
            return Err(format!("{}: {} finite clips named by the tree, the kernel keeps four", row.name, env_clips.len()).into());
        }
        let label = format!("{}3", row.name);
        write_names_pub(root, &label, &bank).map_err(|e| e.to_string())?;
        write_families_pub(root, &label, &[&bank]).map_err(|e| e.to_string())?;
        std::fs::write(root.join(format!("data/{label}.hkf3")), &bank.bank)?;
        let up = rust_bytes(&row.name);
        writeln!(rs, "pub static BANK_{up}: [u8; {}] = *include_bytes!(\"{label}.hkf3\");", bank.bank.len())?;
        writeln!(rs, "pub const RUNTIME_{up}: usize = {runtime};")?;
        let mut env = env_clips.clone();
        env.resize(4, (u32::MAX, 0));
        writeln!(
            rs,
            "static CLIPS_{up}: [ClipInfo; {}] = [{}];",
            lib.clips.len(),
            lib.clips
                .iter()
                .map(|c| format!(
                    "ClipInfo {{ frames: {}, fps: {}, wrap: {}, loop_start: {}, trigger: {} }}",
                    c.frames, c.fps, c.wrap, c.loop_start, c.trigger
                ))
                .collect::<Vec<_>>()
                .join(", ")
        )?;
        writeln!(
            rs,
            "static BOXES_{up}: [(u8, u8, [i32; 4]); {}] = [{}];",
            lib.boxes.len(),
            lib.boxes.iter().map(|(c, f, b)| format!("({c}, {f}, {b:?})")).collect::<Vec<_>>().join(", ")
        )?;
        writeln!(
            rs,
            "static SLOTS_{up}: [(u32, u8); {}] = [{}];",
            slots.len(),
            slots.iter().map(|(i, s)| format!("({i}, {s})")).collect::<Vec<_>>().join(", ")
        )?;
        let death = row.clips.iter().position(|c| c == "Death").map_or(255, |i| i);
        let rest = row.clips.iter().position(|c| *c == row.rest).ok_or("rest clip is not a bound clip")?;
        let points = points.unwrap_or_default();
        // The cell each varying variable starts in: `(fsm, slot)`, in manifest order (the control record's `vary_q16`).
        let mut vary = Vec::new();
        for name in &row.vary {
            let hit = bank.irs.iter().enumerate().find_map(|(f, ir)| ir.vars.iter().find(|v| v.0 == *name).map(|v| (f, v.2)));
            let (f, slot) = hit.ok_or(format!("{}: no FSM declares {name}", row.name))?;
            vary.push((f as u8, slot));
        }
        writeln!(
            rs,
            "static VARY_{up}: [(u8, u16); {}] = [{}];",
            vary.len(),
            vary.iter().map(|(f, s)| format!("({f}, {s})")).collect::<Vec<_>>().join(", ")
        )?;
        writeln!(
            rs,
            "static POINTS_{up}: [(u8, [i32; 2]); {}] = [{}];",
            points.len(),
            points.iter().map(|(h, o)| format!("({h}, {o:?})")).collect::<Vec<_>>().join(", ")
        )?;
        let body = placements[0].body.map_or("None".to_owned(), |b| format!("Some({b:?})"));
        writeln!(
            families,
            "    Family {{ name: \"{}\", bank: &BANK_{up}, clips: &CLIPS_{up}, boxes: &BOXES_{up}, body: {body}, slots: &SLOTS_{up}, \
             env_clips: {env:?}, death_slot: {death}, rest_slot: {rest}, runtime: RUNTIME_{up} as u16, points: &POINTS_{up}, \
             turns: {}, vary: &VARY_{up}, shot_slot: {}, moves: {} }},",
            row.name,
            row.turns,
            if row.shot { row.clips.len() } else { 255 },
            row.moves
        )?;
        runtimes.push(runtime);
        println!(
            "Enemy family {}: {} placements in {} scenes, {} FSMs dropped as inert, {} bank bytes, {runtime} runtime bytes, {} boxed frames",
            row.name,
            placements.len(),
            placements.iter().map(|p| p.scene.as_str()).collect::<BTreeSet<_>>().len(),
            dropped,
            bank.bank.len(),
            lib.boxes.len()
        );
    }
    writeln!(rs, "pub static FAMILIES: [Family; {}] = [\n{families}];", rows.len())?;
    writeln!(rs, "/// The widest runtime block of any family: the size of an actor's tree memory.")?;
    writeln!(rs, "pub const MAX_RUNTIME: usize = {};", runtimes.iter().max().copied().unwrap_or(0))?;
    std::fs::write(root.join("data/enemy_families.rs"), rs)?;
    Ok(())
}
