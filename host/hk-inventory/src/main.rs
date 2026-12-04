//! hk-inventory: a whole-game inventory of the original Hollow Knight data.
//!
//!   hk-inventory extract <hollow_knight_Data dir> <out dir> [scene name ...]
//!   hk-inventory port <repo> <git ref> <.hkpsx dir or -> <out dir>   (see port.rs)
//!   hk-inventory measure <inventory dir> <port dir> <git ref> <scope file> <out dir>   (see measure.rs)
//!
//! Reads every BuildSettings scene of the Windows install in place (read only, through
//! hk-unity) and writes tab-separated tables to <out dir>. The tables derive from the
//! original game's data, so they belong in a lane or scratch directory, never in this
//! repository. The schema of every table is in host/hk-inventory/SCHEMA.md.
//!
//! Set RAYON_NUM_THREADS to bound the per-scene parallel object read.
use hk_unity::scene::{build_settings, Scene};
use hk_unity::{Obj, Source, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Write as _;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;

mod measure;
mod port;

type Res<T> = Result<T, Box<dyn std::error::Error>>;

/// Native component types never scanned for asset references (bulk, no audio, text or flags).
const NO_SCAN: &[&str] = &[
    "GameObject", "Transform", "RectTransform", "SpriteRenderer", "MeshRenderer", "MeshFilter",
    "BoxCollider2D", "PolygonCollider2D", "EdgeCollider2D", "CircleCollider2D", "Rigidbody2D",
    "ParticleSystem", "ParticleSystemRenderer", "Animator", "LightmapSettings", "RenderSettings",
    "NavMeshSettings", "CanvasRenderer", "PlayMakerFSM",
];

/// Placement categories, strongest first. A GameObject takes the first rule it matches; the
/// rules read component type names, FSM names and the GameObject name (see SCHEMA.md).
fn classify(types: &BTreeSet<String>, fsms: &[String], name: &str) -> Option<&'static str> {
    let has = |t: &str| types.contains(t);
    let fsm = |f: &dyn Fn(&str) -> bool| fsms.iter().any(|n| f(n));
    let lname = name.to_lowercase();
    if has("HealthManager") {
        return Some("enemy");
    }
    if has("TransitionPoint") {
        return Some("gate");
    }
    if has("RestBench") || fsm(&|n| n == "Bench Control") {
        return Some("bench");
    }
    if fsm(&|n| n == "npc_control" || n == "Conversation Control" || n == "npc_dream_dialogue") {
        return Some("npc");
    }
    if fsm(&|n| n == "Shiny Control") {
        return Some("pickup");
    }
    if has("GeoRock") {
        return Some("geo_rock");
    }
    if fsm(&|n| n == "Bottle Control") || lname.starts_with("grub bottle") {
        return Some("grub");
    }
    if lname.starts_with("soul totem") || fsm(&|n| n == "soul_totem") {
        return Some("soul_totem");
    }
    if fsm(&|n| n.to_lowercase().contains("toll")) {
        return Some("toll");
    }
    if fsm(&|n| n.to_lowercase().contains("lever") || n.to_lowercase().contains("switch")) || lname.contains("lever") {
        return Some("lever");
    }
    if fsm(&|n| n.to_lowercase().contains("inspect")) || lname.contains("tablet") || lname.contains("lore") {
        return Some("tablet");
    }
    if fsm(&|n| n.to_lowercase().contains("door")) {
        return Some("door");
    }
    if fsm(&|n| n == "Battle Control" || n == "Battle Scene" || n.contains("Battle")) {
        return Some("battle");
    }
    if types.iter().any(|t| t.starts_with("Breakable")) {
        return Some("breakable");
    }
    if has("GrassCut") || has("GrassBehaviour") || has("TownGrass") {
        return Some("grass");
    }
    if has("DamageHero") {
        return Some("hazard");
    }
    if has("HazardRespawnTrigger") {
        return Some("respawn_trigger");
    }
    if has("CameraLockArea") {
        return Some("camera_lock");
    }
    if has("MusicRegion") || has("AudioZone") {
        return Some("music_region");
    }
    if !fsms.is_empty() {
        return Some("scripted");
    }
    if has("ParticleSystem") {
        return Some("particles");
    }
    if has("AudioSource") {
        return Some("audio");
    }
    None
}

/// Categories that own the objects below them (their child rows report them as owner).
fn owning(cat: &str) -> bool {
    !matches!(cat, "particles" | "audio" | "grass" | "camera_lock" | "respawn_trigger" | "hazard")
}

/// "Crawler (3)" and "Crawler 3" both become "Crawler".
fn family(name: &str) -> String {
    let mut s = name.trim().to_string();
    loop {
        let before = s.clone();
        if s.ends_with(')') {
            if let Some(i) = s.rfind(" (") {
                if s[i + 2..s.len() - 1].chars().all(|c| c.is_ascii_digit()) {
                    s.truncate(i);
                }
            }
        }
        let t = s.trim_end_matches(|c: char| c.is_ascii_digit()).trim_end().to_string();
        if !t.is_empty() {
            s = t;
        }
        if s == before {
            return s;
        }
    }
}

fn area_of(scene: &str) -> &'static str {
    let p = |x: &str| scene.starts_with(x);
    if scene == "Tutorial_01" {
        "King's Pass"
    } else if scene == "Town" {
        "Dirtmouth"
    } else if p("Crossroads") {
        "Forgotten Crossroads"
    } else if p("Fungus1") {
        "Greenpath"
    } else if p("Fungus2") {
        "Fungal Wastes"
    } else if p("Fungus3") {
        "Fog Canyon and Queen's Gardens"
    } else if p("Ruins") {
        "City of Tears"
    } else if p("RestingGrounds") {
        "Resting Grounds"
    } else if p("Cliffs") {
        "Howling Cliffs"
    } else if p("Mines") {
        "Crystal Peak"
    } else if p("Deepnest_East") {
        "Kingdom's Edge"
    } else if p("Deepnest") {
        "Deepnest"
    } else if p("Room_Colosseum") {
        "Colosseum of Fools"
    } else if p("Abyss") {
        "Ancient Basin and Abyss"
    } else if p("Waterways") {
        "Royal Waterways"
    } else if p("Hive") {
        "The Hive"
    } else if p("White_Palace") {
        "White Palace"
    } else if p("Grimm") {
        "Grimm Troupe"
    } else if p("Dream") {
        "Dreams"
    } else if p("GG_") {
        "Godhome"
    } else if p("Room_") {
        "Interior rooms"
    } else if p("Cinematic") || p("Opening") {
        "Cinematics and openings"
    } else {
        "Other"
    }
}

fn tsv(s: &str) -> String {
    s.replace(['\t', '\n', '\r'], " ")
}

/// Value, useVariable and variable name of an FsmString/FsmVar-like value or a plain string.
fn fstr(v: &Value) -> (Option<String>, bool, String) {
    match v {
        Value::Str(_) => (v.str(), false, String::new()),
        Value::Map(_) => {
            let uv = v.get("useVariable").is_some_and(Value::truthy);
            let name = v.get("name").and_then(Value::str).unwrap_or_default();
            let val = v.get("value").and_then(Value::str).or_else(|| v.get("stringValue").and_then(Value::str));
            (val, uv, name)
        }
        _ => (None, false, String::new()),
    }
}

struct Out {
    files: HashMap<&'static str, std::io::BufWriter<std::fs::File>>,
}

impl Out {
    fn new(dir: &Path) -> Res<Out> {
        std::fs::create_dir_all(dir)?;
        let heads: &[(&str, &str)] = &[
            ("scenes", "scene\tlevel\tarea\tfile_bytes\tgameobjects\tcomponents\tfsm_components\tplacements\tmap_zone\tenvironment\tdarkness\tadditive_of\terrors"),
            ("gates", "scene\tsource_sid\tgate\tkind\tenabled\tactive_fresh\ttarget_scene\tentry\tdynamic\tvia"),
            ("objects", "scene\tsid\tpath\tname\tfamily\tcategory\towner_sid\tactive_fresh\tauthored_active\tcomponents\tfsms\tcomponent_sids\tancestors"),
            ("fsm_instances", "scene\tcomponent_sid\tgo_sid\towner_sid\tfsm_name\tdef\ttemplate\tenabled"),
            ("fsm_defs", "def\tfsm_name\ttemplate\tstates\tactions_enabled\tactions_disabled\taction_types\tevents\tglobal_transitions\tfirst_seen"),
            ("fsm_states", "def\tstate\ttransitions\tactions"),
            ("fsm_actions", "def\taction_type\tcount"),
            ("refs", "scene\towner_sid\tgo_sid\tvia\tkind\tvalue\tasset_sid"),
            ("flags", "scene\towner_sid\tgo_sid\tvia\tflag_kind\tname\taccess"),
            ("errors", "scene\twhere\terror"),
        ];
        let mut files = HashMap::new();
        for (k, h) in heads {
            let mut f = std::io::BufWriter::new(std::fs::File::create(dir.join(format!("{k}.tsv")))?);
            writeln!(f, "{h}")?;
            files.insert(*k, f);
        }
        Ok(Out { files })
    }
    fn row(&mut self, table: &'static str, cols: &[&str]) {
        let line: Vec<String> = cols.iter().map(|c| tsv(c)).collect();
        let f = self.files.get_mut(table).expect("table");
        let _ = writeln!(f, "{}", line.join("\t"));
    }
}

/// (type name, object name) of an asset, cached by (file, path id).
struct Assets<'s> {
    source: &'s Source,
    cache: HashMap<(String, i64), Option<(String, String, String)>>,
}

impl<'s> Assets<'s> {
    fn lookup(&mut self, file: &Arc<hk_unity::serialized::SerializedFile>, pptr: &Value) -> Option<(String, String, String)> {
        let (fid, pid) = pptr.pptr()?;
        if pid == 0 {
            return None;
        }
        let key_file = if fid == 0 {
            file.name.clone()
        } else {
            file.externals.get(fid as usize - 1)?.path.clone()
        };
        let key = (key_file, pid);
        if let Some(v) = self.cache.get(&key) {
            return v.clone();
        }
        let got = (|| -> Option<(String, String, String)> {
            let obj: Obj = self.source.deref(file, pptr).ok()?;
            let ty = self.source.typename(&obj).ok()?;
            let name = if obj.class_id() == 114 {
                self.source.mono_head(&obj).ok()?.get("m_Name").and_then(Value::str).unwrap_or_default()
            } else if matches!(obj.class_id(), 1 | 4) {
                String::new()
            } else {
                self.source.read(&obj).ok()?.get("m_Name").and_then(Value::str).unwrap_or_default()
            };
            Some((ty, name, obj.sid()))
        })();
        self.cache.insert(key, got.clone());
        got
    }
}

/// Asset kinds a reference is kept for.
fn ref_kind(ty: &str) -> Option<&'static str> {
    Some(match ty {
        "AudioClip" => "audio_clip",
        "MusicCue" => "music_cue",
        "AtmosCue" => "atmos_cue",
        "AudioMixerSnapshot" => "mixer_snapshot",
        "tk2dSpriteAnimation" => "anim_library",
        "tk2dSpriteCollectionData" => "sprite_collection",
        "FsmTemplate" => "fsm_template",
        _ => return None,
    })
}

/// Every non-null PPtr in a value, with the field path that holds it.
fn pptrs<'v>(v: &'v Value, path: &mut String, out: &mut Vec<(String, &'v Value)>) {
    match v {
        Value::Map(fields) => {
            if v.get("m_PathID").is_some() && v.get("m_FileID").is_some() {
                if v.get("m_PathID").and_then(Value::int).unwrap_or(0) != 0 {
                    out.push((path.clone(), v));
                }
                return;
            }
            for (k, x) in fields {
                let n = path.len();
                if !path.is_empty() {
                    path.push('.');
                }
                path.push_str(k);
                pptrs(x, path, out);
                path.truncate(n);
            }
        }
        Value::List(l) => {
            for x in l {
                pptrs(x, path, out);
            }
        }
        _ => {}
    }
}

/// Every string field of a value (field name, value), nested maps included.
fn strings(v: &Value, key: &str, out: &mut Vec<(String, String)>) {
    match v {
        Value::Map(fields) => {
            for (k, x) in fields {
                strings(x, k, out);
            }
        }
        Value::List(l) => {
            for x in l {
                strings(x, key, out);
            }
        }
        Value::Str(_) => {
            let s = v.str().unwrap_or_default();
            if !s.is_empty() {
                out.push((key.to_string(), s));
            }
        }
        _ => {}
    }
}

fn is_flag_field(key: &str) -> bool {
    let k = key.to_lowercase();
    k == "boolname" || k == "intname" || k == "floatname" || k == "stringname" || k == "vector3name"
        || k == "fieldname" || k == "playerdatabool" || k == "playerdataint" || k == "pdbool" || k == "pdint"
        || k.ends_with("playerdatabool") || k.ends_with("playerdataint")
}

fn is_text_key_field(key: &str) -> Option<&'static str> {
    match key.to_lowercase().as_str() {
        "sheetname" | "sheet" | "sheettitle" | "convosheet" => Some("sheet"),
        "convname" | "convoname" | "convtitle" | "convotitle" | "key" | "textkey" | "titlekey" => Some("key"),
        _ => None,
    }
}

const SCENE_FIELDS: &[&str] = &["sceneName", "targetScene", "levelName", "scene", "sceneToLoad", "sceneNameToLoad"];
const ENTRY_FIELDS: &[&str] = &["entryGateName", "entryPoint", "entryGate", "gateName"];

struct DefSeen {
    name: String,
}

fn main() -> Res<()> {
    let args: Vec<String> = std::env::args().collect();
    if args.len() == 7 && args[1] == "measure" {
        return measure::run(Path::new(&args[2]), Path::new(&args[3]), &args[4], Path::new(&args[5]), Path::new(&args[6]));
    }
    if args.len() == 6 && args[1] == "port" {
        let cook = (args[4] != "-").then(|| Path::new(&args[4]));
        return port::run(Path::new(&args[2]), &args[3], cook, Path::new(&args[5]));
    }
    if args.len() < 4 || args[1] != "extract" {
        return Err("usage: hk-inventory extract <hollow_knight_Data dir> <out dir> [scene ...] | port <repo> <git ref> <.hkpsx dir or -> <out dir>".into());
    }
    let data = PathBuf::from(&args[2]);
    let source = Source::new(&data)?;
    let settings = build_settings(&source)?;
    let mut scenes: Vec<(usize, String, String)> = settings
        .iter()
        .map(|(n, l)| (l.trim_start_matches("level").parse::<usize>().unwrap_or(usize::MAX), n.clone(), l.clone()))
        .collect();
    scenes.sort();
    if args.len() > 4 {
        let want: BTreeSet<&String> = args[4..].iter().collect();
        scenes.retain(|(_, n, _)| want.contains(n));
    }
    let mut out = Out::new(Path::new(&args[3]))?;
    let mut assets = Assets { source: &source, cache: HashMap::new() };
    let mut defs: BTreeMap<String, DefSeen> = BTreeMap::new();
    let mut templates: HashMap<String, Value> = HashMap::new();
    let t0 = std::time::Instant::now();
    for (i, (_, name, level)) in scenes.iter().enumerate() {
        let r = scene_rows(&source, name, level, &data, &mut out, &mut assets, &mut defs, &mut templates);
        if let Err(e) = r {
            out.row("errors", &[name, "scene", &e.to_string()]);
            out.row("scenes", &[name, level, area_of(name), "", "", "", "", "", "", "", "", "", "open failed"]);
        }
        if i % 25 == 0 {
            eprintln!("{i}/{} {name} {:.0}s", scenes.len(), t0.elapsed().as_secs_f64());
        }
    }
    if args.len() == 4 {
        prefab_rows(&source, &data, &mut out, &mut assets, &mut defs, &mut templates)?;
    }
    for f in out.files.values_mut() {
        f.flush()?;
    }
    eprintln!("done: {} scenes, {} FSM definitions, {:.0}s", scenes.len(), defs.len(), t0.elapsed().as_secs_f64());
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn scene_rows(
    source: &Source,
    name: &str,
    level: &str,
    data: &Path,
    out: &mut Out,
    assets: &mut Assets,
    defs: &mut BTreeMap<String, DefSeen>,
    templates: &mut HashMap<String, Value>,
) -> Res<()> {
    let sc = Scene::open(source, level, false)?;
    for (sid, t, e) in &sc.errors {
        out.row("errors", &[name, &format!("{sid} {t}"), e]);
    }
    let go_name = |g: i64| sc.go(g).and_then(|x| x.get("m_Name")).and_then(Value::str).unwrap_or_default();
    // Components per GameObject, in object order.
    let mut comps: BTreeMap<i64, Vec<usize>> = BTreeMap::new();
    for (i, o) in sc.objects.iter().enumerate() {
        if o.typename == "GameObject" || o.typename == "Transform" {
            continue;
        }
        if let Some(g) = o.tree.get("m_GameObject").and_then(Value::pptr) {
            if g.1 != 0 {
                comps.entry(g.1).or_default().push(i);
            }
        }
    }
    let fsm_name_of = |o: &Value| -> String {
        o.get("fsm").and_then(|f| f.get("name")).and_then(Value::str).unwrap_or_default()
    };
    // Category per GameObject.
    let mut cat: HashMap<i64, &'static str> = HashMap::new();
    for (&g, idx) in &comps {
        let types: BTreeSet<String> = idx.iter().map(|&i| sc.objects[i].typename.clone()).collect();
        let fsms: Vec<String> = idx
            .iter()
            .filter(|&&i| sc.objects[i].typename == "PlayMakerFSM")
            .map(|&i| fsm_name_of(&sc.objects[i].tree))
            .collect();
        if let Some(c) = classify(&types, &fsms, &go_name(g)) {
            cat.insert(g, c);
        }
    }
    // Owner: the placement an object belongs to. Walking outward from the object, the
    // outermost owning-category GameObject wins, except that an enemy is always its own
    // placement (enemies inside a battle arena stay separate rows).
    let owner_of = |g: i64| -> i64 {
        let mut best = if cat.get(&g).is_some_and(|c| owning(c)) { g } else { 0 };
        if best != 0 && cat[&best] == "enemy" {
            return best;
        }
        for a in sc.ancestor_gos(g) {
            if let Some(c) = cat.get(&a).filter(|c| owning(c)) {
                best = a;
                if *c == "enemy" {
                    break;
                }
            }
        }
        best
    };
    let path_of = |g: i64| -> String {
        let mut names: Vec<String> = sc.ancestor_gos(g).into_iter().map(go_name).collect();
        names.reverse();
        names.push(go_name(g));
        names.join("/")
    };
    let sid0 = |g: i64| if g == 0 { String::new() } else { sc.sid(g) };
    let mut placements = 0usize;
    let mut fsm_components = 0usize;
    let (mut map_zone, mut env, mut dark) = (String::new(), String::new(), String::new());
    for (&g, idx) in &comps {
        let types: Vec<String> = idx.iter().map(|&i| sc.objects[i].typename.clone()).collect();
        let fsms: Vec<String> = idx
            .iter()
            .filter(|&&i| sc.objects[i].typename == "PlayMakerFSM")
            .map(|&i| fsm_name_of(&sc.objects[i].tree))
            .collect();
        if let Some(c) = cat.get(&g) {
            let ow = owner_of(g);
            let po = if ow == g { 0 } else { ow };
            if po == 0 {
                placements += 1;
            }
            let n = go_name(g);
            out.row(
                "objects",
                &[
                    name,
                    &sc.sid(g),
                    &path_of(g),
                    &n,
                    &family(&n),
                    c,
                    &sid0(po),
                    &(sc.active(g) as u8).to_string(),
                    &(sc.authored_active(g) as u8).to_string(),
                    &types.join(";"),
                    &fsms.join(";"),
                    &format!("[{}]", idx.iter().map(|&i| format!("\"{}\"", sc.sid(sc.objects[i].id))).collect::<Vec<_>>().join(",")),
                    &sc.ancestor_gos(g).into_iter().map(|a| sc.sid(a)).collect::<Vec<_>>().join(","),
                ],
            );
        }
        let owner = sid0(owner_of(g));
        let gsid = sc.sid(g);
        for &i in idx {
            let o = &sc.objects[i];
            let csid = sc.sid(o.id);
            let enabled = o.tree.get("m_Enabled").is_some_and(Value::truthy);
            match o.typename.as_str() {
                "SceneManager" => {
                    let f = |k: &str| o.tree.get(k).and_then(Value::int).map(|v| v.to_string()).unwrap_or_default();
                    map_zone = f("mapZone");
                    env = f("environmentType");
                    dark = f("darknessLevel");
                }
                "TransitionPoint" => {
                    let s = |k: &str| o.tree.get(k).and_then(Value::str).unwrap_or_default();
                    let kind = if o.tree.get("isADoor").is_some_and(Value::truthy) { "door" } else { "edge" };
                    out.row(
                        "gates",
                        &[name, &csid, &go_name(g), kind, &(enabled as u8).to_string(), &(sc.active(g) as u8).to_string(), &s("targetScene"), &s("entryPoint"), "0", "TransitionPoint"],
                    );
                }
                "SceneAdditiveLoadConditional" => {
                    let mut ss = vec![];
                    strings(&o.tree, "", &mut ss);
                    for (k, v) in ss {
                        if k.to_lowercase().contains("scene") {
                            out.row("gates", &[name, &csid, &go_name(g), "additive", &(enabled as u8).to_string(), &(sc.active(g) as u8).to_string(), &v, "", "0", &format!("SceneAdditiveLoadConditional.{k}")]);
                        }
                    }
                }
                _ => {}
            }
            if o.typename == "PlayMakerFSM" {
                fsm_components += 1;
                let label = go_name(g);
                let act = (sc.active(g) as u8).to_string();
                fsm_rows(source, &sc.base, name, &o.tree, &label, &act, &csid, &gsid, &owner, enabled, out, assets, defs, templates)?;
                continue;
            }
            if NO_SCAN.contains(&o.typename.as_str()) {
                continue;
            }
            // Asset references of plain components.
            let mut ps = vec![];
            pptrs(&o.tree, &mut String::new(), &mut ps);
            for (field, p) in ps {
                if p.pptr().map(|x| x.0).unwrap_or(0) == 0 {
                    continue;
                }
                if let Some((ty, an, asid)) = assets.lookup(&sc.base, p) {
                    if let Some(k) = ref_kind(&ty) {
                        out.row("refs", &[name, &owner, &gsid, &format!("{}.{field}", o.typename), k, &an, &asid]);
                    }
                }
            }
            // Flags and text keys of plain components.
            let mut ss = vec![];
            strings(&o.tree, "", &mut ss);
            let pd_type = o.typename.to_lowercase().contains("playerdata");
            for (k, v) in &ss {
                if k == "m_Name" {
                    continue;
                }
                if is_flag_field(k) || (pd_type && !k.starts_with("m_")) {
                    let access = if o.typename.starts_with("Set") || o.typename.contains("Increment") { "write" } else { "read" };
                    out.row("flags", &[name, &owner, &gsid, &format!("{}.{k}", o.typename), "playerdata", v, access]);
                }
            }
            if let Some(t) = text_pair(&ss) {
                out.row("refs", &[name, &owner, &gsid, &o.typename, "text", &t, ""]);
            }
            if o.typename.starts_with("Persistent") && o.typename.ends_with("Item") {
                let id = o.tree.get(if o.typename.contains("Int") { "persistentIntData" } else { "persistentBoolData" })
                    .and_then(|d| d.get("id")).and_then(Value::str).filter(|s| !s.is_empty()).unwrap_or_else(|| go_name(g));
                let k = if o.typename.contains("Int") { "scene_int" } else { "scene_bool" };
                out.row("flags", &[name, &owner, &gsid, &o.typename, k, &format!("{name}/{id}"), "readwrite"]);
            }
        }
    }
    let file_bytes = std::fs::metadata(data.join(level)).map(|m| m.len()).unwrap_or(0);
    out.row(
        "scenes",
        &[
            name,
            level,
            area_of(name),
            &file_bytes.to_string(),
            &sc.gos.len().to_string(),
            &(sc.objects.len() - sc.gos.len() - sc.transforms.len()).to_string(),
            &fsm_components.to_string(),
            &placements.to_string(),
            &map_zone,
            &env,
            &dark,
            "",
            &sc.errors.len().to_string(),
        ],
    );
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn fsm_rows(
    source: &Source,
    base: &Arc<hk_unity::serialized::SerializedFile>,
    scene: &str,
    tree: &Value,
    go_label: &str,
    go_active: &str,
    csid: &str,
    gsid: &str,
    owner: &str,
    enabled: bool,
    out: &mut Out,
    assets: &mut Assets,
    defs: &mut BTreeMap<String, DefSeen>,
    templates: &mut HashMap<String, Value>,
) -> Res<()> {
    // The FSM the component runs: its own, or its template's.
    let mut file = base.clone();
    let mut template_name = String::new();
    let own = tree.get("fsm").cloned().unwrap_or(Value::Bool(false));
    let fsm: Value = match tree.get("fsmTemplate") {
        Some(p) if p.get("m_PathID").and_then(Value::int).unwrap_or(0) != 0 => {
            match source.deref(base, p) {
                Ok(obj) => {
                    let key = obj.sid();
                    template_name = source.mono_head(&obj).ok().and_then(|h| h.get("m_Name").and_then(Value::str)).unwrap_or(key.clone());
                    file = obj.file.clone();
                    if !templates.contains_key(&key) {
                        let t = source.read(&obj).map(|v| v.get("fsm").cloned().unwrap_or(Value::Bool(false))).unwrap_or(Value::Bool(false));
                        templates.insert(key.clone(), t);
                    }
                    templates[&key].clone()
                }
                Err(e) => {
                    out.row("errors", &[scene, csid, &format!("template: {e}")]);
                    own
                }
            }
        }
        _ => own,
    };
    let fname = tree.get("fsm").and_then(|f| f.get("name")).and_then(Value::str).unwrap_or_default();
    // String variable values: the definition's, overridden by the component's own.
    let mut vars: HashMap<String, String> = HashMap::new();
    for src in [&fsm, tree.get("fsm").unwrap_or(&Value::Bool(false))] {
        for v in src.get("variables").and_then(|x| x.get("stringVariables")).and_then(Value::list).unwrap_or(&[]) {
            if let (Some(n), Some(val)) = (v.get("name").and_then(Value::str), v.get("value").and_then(Value::str)) {
                vars.insert(n, val);
            }
        }
    }
    // Definition hash: template or own name, states, enabled action order, transitions, events.
    let mut h = Sha256::new();
    let mut state_rows = vec![];
    let mut type_counts: BTreeMap<String, usize> = BTreeMap::new();
    let (mut en_total, mut dis_total) = (0usize, 0usize);
    let states = fsm.get("states").and_then(Value::list).unwrap_or(&[]);
    h.update(fname.as_bytes());
    let mut action_refs: Vec<(String, String, String, String, String)> = vec![]; // via, table, kind, value, extra
    for st in states {
        let sname = st.get("name").and_then(Value::str).unwrap_or_default();
        h.update([0]);
        h.update(sname.as_bytes());
        let trans = st.get("transitions").and_then(Value::list).unwrap_or(&[]);
        for t in trans {
            h.update([3]);
            let ev = t.get("fsmEvent").and_then(|e| e.get("name")).and_then(Value::str).unwrap_or_default();
            h.update(ev.as_bytes());
            h.update(t.get("toState").and_then(Value::str).unwrap_or_default().as_bytes());
        }
        let Some(d) = st.get("actionData") else { continue };
        let names = d.get("actionNames").and_then(Value::list).unwrap_or(&[]);
        let on = d.get("actionEnabled").and_then(Value::list).unwrap_or(&[]);
        let mut shorts = vec![];
        for (ai, n) in names.iter().enumerate() {
            let full = n.str().unwrap_or_default();
            let short = full.rsplit('.').next().unwrap_or("").to_string();
            let en = on.get(ai).is_some_and(Value::truthy);
            h.update([1, en as u8]);
            h.update(short.as_bytes());
            if !en {
                dis_total += 1;
                continue;
            }
            en_total += 1;
            *type_counts.entry(short.clone()).or_default() += 1;
            shorts.push(short.clone());
            let via = format!("fsm:{fname}:{sname}:{short}");
            action_detail(source, &file, d, ai, &short, &via, &vars, &mut action_refs, assets);
        }
        state_rows.push((sname, trans.len(), shorts.join(",")));
    }
    for e in fsm.get("events").and_then(Value::list).unwrap_or(&[]) {
        h.update([2]);
        h.update(e.get("name").and_then(Value::str).unwrap_or_default().as_bytes());
    }
    let def = format!("{:x}", h.finalize())[..16].to_string();
    let nevents = fsm.get("events").and_then(Value::list).map_or(0, <[_]>::len);
    let nglobal = fsm.get("globalTransitions").and_then(Value::list).map_or(0, <[_]>::len);
    out.row("fsm_instances", &[scene, csid, gsid, owner, &fname, &def, &template_name, &(enabled as u8).to_string()]);
    if !defs.contains_key(&def) {
        defs.insert(def.clone(), DefSeen { name: fname.clone() });
        let mut types = String::new();
        for (t, n) in &type_counts {
            let _ = write!(types, "{}{t}:{n}", if types.is_empty() { "" } else { "," });
        }
        out.row(
            "fsm_defs",
            &[&def, &defs[&def].name, &template_name, &state_rows.len().to_string(), &en_total.to_string(), &dis_total.to_string(), &type_counts.len().to_string(), &nevents.to_string(), &nglobal.to_string(), csid],
        );
        for (s, nt, a) in &state_rows {
            out.row("fsm_states", &[&def, s, &nt.to_string(), a]);
        }
        for (t, n) in &type_counts {
            out.row("fsm_actions", &[&def, t, &n.to_string()]);
        }
    }
    for (via, table, kind, value, extra) in action_refs {
        match table.as_str() {
            "refs" => out.row("refs", &[scene, owner, gsid, &via, &kind, &value, &extra]),
            "flags" => out.row("flags", &[scene, owner, gsid, &via, &kind, &value, &extra]),
            "gates" => {
                let (entry, dynamic) = extra.split_once('|').unwrap_or((&extra, "0"));
                let _ = kind;
                out.row("gates", &[scene, csid, go_label, "fsm", &(enabled as u8).to_string(), go_active, &value, entry, dynamic, &via])
            }
            _ => {}
        }
    }
    Ok(())
}

/// The references, flags and scene loads one enabled action names.
#[allow(clippy::too_many_arguments)]
fn action_detail(
    source: &Source,
    file: &Arc<hk_unity::serialized::SerializedFile>,
    d: &Value,
    ai: usize,
    short: &str,
    via: &str,
    vars: &HashMap<String, String>,
    rows: &mut Vec<(String, String, String, String, String)>,
    assets: &mut Assets,
) {
    let _ = source;
    let list = |k: &str| d.get(k).and_then(Value::list).unwrap_or(&[]);
    let starts: Vec<i64> = list("actionStartIndex").iter().map(|x| x.int().unwrap_or(0)).collect();
    let pnames = list("paramName");
    let kinds: Vec<i64> = list("paramDataType").iter().map(|x| x.int().unwrap_or(-1)).collect();
    let pos: Vec<i64> = list("paramDataPos").iter().map(|x| x.int().unwrap_or(0)).collect();
    let Some(&start) = starts.get(ai) else { return };
    let end = starts.get(ai + 1).copied().unwrap_or(pnames.len() as i64);
    // Object references (ObjectReference, FsmObject, FsmArray, FsmVar) resolved to assets.
    for p in start.max(0) as usize..(end.max(0) as usize).min(kinds.len()) {
        let key = match kinds[p] {
            5 => "unityObjectParams",
            24 => "fsmObjectParams",
            41 => "fsmArrayParams",
            39 => "fsmVarParams",
            _ => continue,
        };
        let Some(item) = list(key).get(pos[p].max(0) as usize) else { continue };
        let mut ps = vec![];
        pptrs(item, &mut String::new(), &mut ps);
        for (_, pp) in ps {
            if let Some((ty, an, asid)) = assets.lookup(file, pp) {
                if let Some(k) = ref_kind(&ty) {
                    rows.push((via.into(), "refs".into(), k.into(), an, asid));
                }
            }
        }
    }
    let Ok(fields) = hk_unity::playmaker::action_fields_with_plain_strings(d, ai, false) else {
        rows.push((via.into(), "refs".into(), "decode_error".into(), String::new(), String::new()));
        return;
    };
    let get = |k: &str| fields.iter().find(|(n, _)| n == k).map(|(_, v)| fstr(v));
    // Animation clips.
    if short.starts_with("Tk2d") {
        if let Some((Some(c), uv, vn)) = get("clipName") {
            rows.push((via.into(), "refs".into(), "anim_clip".into(), if uv { format!("${vn}") } else { c }, String::new()));
        }
    }
    // Scene loads: a variable is answered from the FSM's authored string variables
    // ("$name" when it has no authored value; dynamic=1 marks either case).
    let resolve = |v: Option<String>, uv: bool, vn: &str| -> String {
        if uv {
            vars.get(vn).filter(|s| !s.is_empty()).cloned().unwrap_or_else(|| format!("${vn}"))
        } else {
            v.unwrap_or_default()
        }
    };
    let loads = short.contains("Scene") && ["Transition", "Load", "Change"].iter().any(|w| short.contains(w))
        && !["Check", "Get", "Compare", "Unload"].iter().any(|w| short.contains(w));
    for sk in SCENE_FIELDS.iter().filter(|_| loads) {
        if let Some((v, uv, vn)) = get(sk) {
            let target = resolve(v, uv, &vn);
            if target.is_empty() {
                continue;
            }
            let entry = ENTRY_FIELDS
                .iter()
                .find_map(|ek| get(ek).map(|(v, uv, vn)| resolve(v, uv, &vn)))
                .unwrap_or_default();
            rows.push((via.into(), "gates".into(), short.into(), target, format!("{entry}|{}", uv as u8)));
        }
    }
    // PlayerData flags: actions named for PlayerData, and any flag-named field.
    let pd_action = short.contains("PlayerData") || short.contains("Playerdata");
    let write = ["Set", "Increment", "Decrement", "Add", "Toggle"].iter().any(|p| short.starts_with(p)) || short.contains("IntAdd");
    for (k, v) in &fields {
        let (val, uv, vn) = fstr(v);
        if val.is_none() && !uv {
            continue;
        }
        // A field bound to a variable names the variable's value (the component's own
        // override first), as the scene loads above do.
        let val = resolve(val, uv, &vn);
        if val.is_empty() || k == "gameObject" {
            continue;
        }
        if (pd_action && k.ends_with("Name")) || is_flag_field(k)
        {
            rows.push((via.into(), "flags".into(), "playerdata".into(), val.clone(), if write { "write".into() } else { "read".into() }));
        }
    }
    let mut ss: Vec<(String, String)> = vec![];
    for (k, v) in &fields {
        if let (Some(val), _, _) = fstr(v) {
            ss.push((k.clone(), val));
        }
    }
    if let Some(t) = text_pair(&ss) {
        rows.push((via.into(), "refs".into(), "text".into(), t, String::new()));
    }
    // CallMethodProper StartConversation(key, sheet) and similar calls: FsmVar string arguments.
    if short == "CallMethodProper" || short == "CallMethod" {
        let method = get("methodName").and_then(|x| x.0).unwrap_or_default();
        if method.contains("Conversation") || method.contains("Text") || method.contains("Convo") {
            let mut args = vec![];
            for p in start.max(0) as usize..(end.max(0) as usize).min(kinds.len()) {
                if kinds[p] == 39 {
                    if let Some(item) = list("fsmVarParams").get(pos[p].max(0) as usize) {
                        if let Some(sv) = item.get("stringValue").and_then(Value::str).filter(|s| !s.is_empty()) {
                            args.push(sv);
                        }
                    }
                }
            }
            if !args.is_empty() {
                let t = if args.len() >= 2 { format!("{}/{}", args[1], args[0]) } else { format!("/{}", args[0]) };
                rows.push((format!("{via}:{method}"), "refs".into(), "text".into(), t, String::new()));
            }
        }
    }
}

/// "sheet/key" from the text fields of one component or action, if it names a key.
fn text_pair(ss: &[(String, String)]) -> Option<String> {
    let mut sheet = String::new();
    let mut key = String::new();
    for (k, v) in ss {
        match is_text_key_field(k) {
            Some("sheet") if sheet.is_empty() => sheet = v.clone(),
            Some("key") if key.is_empty() => key = v.clone(),
            _ => {}
        }
    }
    (!key.is_empty()).then(|| format!("{sheet}/{key}"))
}

/// PlayMakerFSMs on prefabs in the shared asset files (spawned objects, the Knight, pooled
/// effects): FSMs no scene file places. Their rows use scene "@<file>" and the owning
/// GameObject's name in place of a placement.
fn prefab_rows(
    source: &Source,
    data: &Path,
    out: &mut Out,
    assets: &mut Assets,
    defs: &mut BTreeMap<String, DefSeen>,
    templates: &mut HashMap<String, Value>,
) -> Res<()> {
    let mut names: Vec<String> = std::fs::read_dir(data)?
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| (n.starts_with("sharedassets") || n == "resources.assets") && n.ends_with(".assets"))
        .collect();
    names.sort_by_key(|n| (n.len(), n.clone()));
    for n in names {
        let file = match source.file(&n) {
            Ok(f) => f,
            Err(e) => {
                out.row("errors", &[&format!("@{n}"), "file", &e.to_string()]);
                continue;
            }
        };
        let scene = format!("@{n}");
        for info in file.objects.iter().filter(|i| i.class_id == 114) {
            let Ok(obj) = source.object(&file, info.path_id) else { continue };
            if source.typename(&obj).ok().as_deref() != Some("PlayMakerFSM") {
                continue;
            }
            let tree = match source.read(&obj) {
                Ok(t) => t,
                Err(e) => {
                    out.row("errors", &[&scene, &obj.sid(), &e.to_string()]);
                    continue;
                }
            };
            let go = tree.get("m_GameObject").cloned().unwrap_or(Value::Bool(false));
            let label = source
                .deref(&file, &go)
                .ok()
                .and_then(|g| source.read(&g).ok())
                .and_then(|g| g.get("m_Name").and_then(Value::str))
                .unwrap_or_default();
            let enabled = tree.get("m_Enabled").is_some_and(Value::truthy);
            let gsid = go.pptr().map(|p| format!("{n}:{}", p.1)).unwrap_or_default();
            let owner = format!("prefab:{label}");
            fsm_rows(source, &file, &scene, &tree, &label, "", &obj.sid(), &gsid, &owner, enabled, out, assets, defs, templates)?;
        }
    }
    Ok(())
}
