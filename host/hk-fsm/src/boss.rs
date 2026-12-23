//! Boss trees (docs/FSM-V2-DESIGN.md 2.4, 2.5): the HKFSM03 bank of a boss's FSMs plus the scene objects they act on.
//!
//! A boss is a graph of GameObjects, not a body: the cooker lists the boss's subtree (its hit boxes, its sensing ranges,
//! its needle, its effect sprites), numbers them in the order the bank's object handles use, and writes each one's
//! starting state for the runtime's `World` (shared/hk-sim `fsm3_world`). It also resolves what the original's actions
//! name at run time but the tree fixes at build time: another FSM's variable, by (FSM name, variable name).
use crate::cook3::Cooked;
use crate::v3::*;
use hk_format::fsm3::{ops, Bank};
use hk_unity::{Source, Value};
use std::collections::{BTreeMap, HashMap};

/// One scene object of a boss tree, in tree handle order.
#[derive(Clone, Debug)]
pub struct EntRec {
    pub path_id: i64,
    pub name: String,
    /// Handle of the parent among the tree's objects (None for the root or an object outside the tree).
    pub parent: Option<u8>,
    pub active: bool,
    pub pos: [f64; 3],
    pub scale: [f64; 2],
    /// The z Euler angle of the local rotation, degrees.
    pub rot: f64,
    pub mesh: bool,
    pub collider: bool,
    pub trigger: bool,
    pub kinematic: bool,
    /// Has a Rigidbody2D.
    pub body: bool,
    pub gravity: f64,
    pub damage: u32,
    /// The collider's bounding box: a BoxCollider2D's size and offset, a polygon's point extent, a circle's 2r square.
    pub box_size: [f64; 2],
    pub box_offset: [f64; 2],
    /// A CircleCollider2D: the runtime tests it as a circle of radius `box_size[0] / 2`.
    pub round: bool,
    /// A PolygonCollider2D's first path, in the collider's local space with its offset applied (the runtime tests the
    /// polygon itself, not the box).
    pub poly: Vec<[f64; 2]>,
    /// Component class names on the object (for the adapter's reading of what it is).
    pub components: Vec<String>,
}

fn v3(v: Option<&Value>) -> [f64; 3] {
    let g = |k: &str| v.and_then(|v| v.get(k)).and_then(Value::float).unwrap_or(0.0);
    [g("x"), g("y"), g("z")]
}

/// Read the objects of `roots`' subtrees and `extra` from `level`, assigning tree handles through `ctx` (objects the
/// FSMs already name keep the handle they have).
pub fn read_entities(source: &Source, level: &str, roots: &[i64], extra: &[i64], ctx: &mut TreeCtx) -> Result<Vec<EntRec>> {
    let file = source.file(level)?;
    // A GameObject of this file; an id that is another class (a prefab of another file shares ids) reads as nothing.
    let go_tree = |pid: i64| -> Result<Value> {
        let obj = source.object(&file, pid)?;
        if obj.class_id() != 1 {
            return Err("not a GameObject".into());
        }
        Ok(source.read(&obj)?)
    };
    // Walk the subtrees through the Transform children, in file order.
    let mut order: Vec<i64> = vec![];
    let transform_of = |go: &Value| -> Result<i64> {
        for c in go.get("m_Component").and_then(Value::list).ok_or("components")? {
            let id = c.get("component").and_then(|v| v.get("m_PathID")).and_then(Value::int).ok_or("component")?;
            if source.object(&file, id)?.class_id() == 4 {
                return Ok(id);
            }
        }
        Err("object without a Transform".into())
    };
    let mut stack: Vec<i64> = roots.iter().rev().copied().collect();
    while let Some(g) = stack.pop() {
        if order.contains(&g) {
            continue;
        }
        order.push(g);
        let t = source.read(&source.object(&file, transform_of(&go_tree(g)?)?)?)?;
        let mut kids = vec![];
        for ch in t.get("m_Children").and_then(Value::list).unwrap_or(&[]) {
            let tid = ch.get("m_PathID").and_then(Value::int).ok_or("child")?;
            let tt = source.read(&source.object(&file, tid)?)?;
            kids.push(tt.get("m_GameObject").and_then(|v| v.get("m_PathID")).and_then(Value::int).ok_or("child object")?);
        }
        stack.extend(kids.into_iter().rev());
    }
    for e in extra {
        if !order.contains(e) {
            order.push(*e);
        }
    }
    for g in &order {
        ctx.entity(*g);
    }
    // Handles in tree order.
    let mut by_handle: BTreeMap<u8, i64> = BTreeMap::new();
    for (&p, &h) in &ctx.entities {
        by_handle.insert(h, p);
    }
    let handle_of: HashMap<i64, u8> = ctx.entities.clone();
    let mut out = vec![];
    for (&h, &pid) in &by_handle {
        let go = match go_tree(pid) {
            Ok(g) if g.get("m_Name").is_some() => g,
            // A pool prefab or an object of another file: listed so the handle exists, with nothing in it.
            _ => {
                out.push(EntRec {
                    path_id: pid, name: String::new(), parent: None, active: false, pos: [0.0; 3], scale: [1.0; 2], rot: 0.0, mesh: false,
                    collider: false, trigger: false, kinematic: false, body: false, gravity: 0.0, damage: 0, box_size: [0.0; 2], box_offset: [0.0; 2],
                    round: false, poly: vec![], components: vec![],
                });
                continue;
            }
        };
        let name = go.get("m_Name").and_then(Value::str).unwrap_or_default();
        let active = go.get("m_IsActive").is_some_and(Value::truthy);
        let mut rec = EntRec {
            path_id: pid, name, parent: None, active, pos: [0.0; 3], scale: [1.0; 2], rot: 0.0, mesh: false, collider: false, trigger: false,
            kinematic: false, body: false, gravity: 0.0, damage: 0, box_size: [0.0; 2], box_offset: [0.0; 2], round: false, poly: vec![], components: vec![],
        };
        for c in go.get("m_Component").and_then(Value::list).unwrap_or(&[]) {
            let id = c.get("component").and_then(|v| v.get("m_PathID")).and_then(Value::int).ok_or("component")?;
            let obj = source.object(&file, id)?;
            let kind = if obj.class_id() == 114 { source.typename(&obj)? } else { class_name(obj.class_id()).to_owned() };
            rec.components.push(kind.clone());
            let tree = source.read(&obj)?;
            match kind.as_str() {
                "Transform" => {
                    rec.pos = v3(tree.get("m_LocalPosition"));
                    let s = v3(tree.get("m_LocalScale"));
                    rec.scale = [s[0], s[1]];
                    let q = tree.get("m_LocalRotation");
                    let qf = |k: &str| q.and_then(|v| v.get(k)).and_then(Value::float).unwrap_or(0.0);
                    rec.rot = 2.0 * qf("z").atan2(qf("w")).to_degrees();
                    if let Some(f) = tree.get("m_Father").and_then(|v| v.get("m_PathID")).and_then(Value::int).filter(|f| *f != 0) {
                        let ft = source.read(&source.object(&file, f)?)?;
                        let pg = ft.get("m_GameObject").and_then(|v| v.get("m_PathID")).and_then(Value::int).ok_or("parent object")?;
                        rec.parent = handle_of.get(&pg).copied();
                    }
                }
                "MeshRenderer" | "SpriteRenderer" => rec.mesh = tree.get("m_Enabled").is_some_and(Value::truthy),
                "BoxCollider2D" | "CircleCollider2D" | "PolygonCollider2D" => {
                    rec.collider |= tree.get("m_Enabled").is_some_and(Value::truthy);
                    rec.trigger |= tree.get("m_IsTrigger").is_some_and(Value::truthy);
                    collider_shape(&mut rec, &kind, &tree)?;
                }
                "Rigidbody2D" => {
                    rec.body = true;
                    rec.kinematic = tree.get("m_BodyType").and_then(Value::int) == Some(1) || tree.get("m_IsKinematic").is_some_and(Value::truthy);
                    rec.gravity = tree.get("m_GravityScale").and_then(Value::float).unwrap_or(1.0);
                }
                "DamageHero" => rec.damage = tree.get("damageDealt").and_then(Value::int).unwrap_or(1) as u32,
                _ => {}
            }
        }
        out.push(rec);
        let _ = h;
    }
    Ok(out)
}

/// The geometry of one 2D collider component into `rec`: the box the runtime overlaps, and for a circle or a polygon the
/// shape it tests exactly. The runtime keeps one shape an object, so an object with two colliders is refused.
fn collider_shape(rec: &mut EntRec, kind: &str, tree: &Value) -> Result<()> {
    if rec.components.iter().filter(|c| c.ends_with("Collider2D")).count() > 1 {
        return Err(format!("{}: two colliders on one object", rec.name).into());
    }
    let g = |v: Option<&Value>, k: &str| v.and_then(|v| v.get(k)).and_then(Value::float).unwrap_or(0.0);
    let o = tree.get("m_Offset");
    let offset = [g(o, "x"), g(o, "y")];
    match kind {
        "BoxCollider2D" => {
            let s = tree.get("m_Size");
            rec.box_size = [g(s, "x"), g(s, "y")];
            rec.box_offset = offset;
        }
        "CircleCollider2D" => {
            let d = 2.0 * tree.get("m_Radius").and_then(Value::float).unwrap_or(0.0);
            rec.box_size = [d, d];
            rec.box_offset = offset;
            rec.round = true;
        }
        _ => {
            // PolygonCollider2D: Unity tests every path; the boss trees' polygons each have one.
            let paths = tree.get("m_Points").and_then(|p| p.get("m_Paths")).and_then(Value::list).ok_or("polygon paths")?;
            if paths.len() != 1 {
                return Err(format!("{}: polygon collider with {} paths", rec.name, paths.len()).into());
            }
            let pts: Vec<[f64; 2]> = paths[0].list().ok_or("polygon path")?.iter().map(|p| [g(Some(p), "x") + offset[0], g(Some(p), "y") + offset[1]]).collect();
            if !(3..=16).contains(&pts.len()) {
                return Err(format!("{}: polygon collider with {} points", rec.name, pts.len()).into());
            }
            let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
            for p in &pts {
                for k in 0..2 {
                    lo[k] = lo[k].min(p[k]);
                    hi[k] = hi[k].max(p[k]);
                }
            }
            rec.box_size = [hi[0] - lo[0], hi[1] - lo[1]];
            rec.box_offset = [(hi[0] + lo[0]) / 2.0, (hi[1] + lo[1]) / 2.0];
            rec.poly = pts;
        }
    }
    Ok(())
}

fn class_name(id: i32) -> &'static str {
    match id {
        4 => "Transform",
        23 => "MeshRenderer",
        33 => "MeshFilter",
        50 => "Rigidbody2D",
        58 => "CircleCollider2D",
        60 => "PolygonCollider2D",
        61 => "BoxCollider2D",
        82 => "AudioSource",
        198 => "ParticleSystem",
        199 => "ParticleSystemRenderer",
        212 => "SpriteRenderer",
        _ => "Other",
    }
}

/// A boss tree: the bank, the object table and the names its ids stand for.
pub struct BossCooked {
    pub cooked: Cooked,
    pub ents: Vec<EntRec>,
    /// Per FSM, the handle of the object it is attached to.
    pub owners: Vec<u8>,
}

/// Every PlayMakerFSM of one level file: `(owner GameObject, source id, FSM name)`, in file order.
pub fn level_fsms(source: &Source, level: &str) -> Result<Vec<(i64, String, String)>> {
    let file = source.file(level)?;
    let mut out = vec![];
    for info in &file.objects {
        if info.class_id != 114 {
            continue;
        }
        let obj = source.object(&file, info.path_id)?;
        if source.typename(&obj).map_or(true, |t| t != "PlayMakerFSM") {
            continue;
        }
        let tree = source.read(&obj)?;
        let go = tree.get("m_GameObject").and_then(|p| p.pptr()).map(|p| p.1).ok_or("FSM owner")?;
        let name = tree.get("fsm").and_then(|f| f.get("name")).and_then(Value::str).unwrap_or_default();
        out.push((go, obj.sid(), name));
    }
    Ok(out)
}

/// The GameObject of `level` named `name` (it must be the only one).
pub fn find_object(source: &Source, level: &str, name: &str) -> Result<i64> {
    let file = source.file(level)?;
    let mut found = None;
    for info in &file.objects {
        if info.class_id != 1 {
            continue;
        }
        let obj = source.object(&file, info.path_id)?;
        let tree = source.read(&obj)?;
        if tree.get("m_Name").and_then(Value::str).as_deref() == Some(name) && found.replace(info.path_id).is_some() {
            return Err(format!("{level} has two objects named {name}").into());
        }
    }
    found.ok_or_else(|| format!("{level} has no object named {name}").into())
}

/// The PlayerData fields Hornet's FSMs read and write, in the order of the adapter's local reserve (`hornet::HORNET_FIELDS`).
pub const HORNET_FIELDS: [&str; 6] = ["hornetGreenpath", "hornet1Defeated", "disablePause", "dreamerScene1", "hasDash", "equippedCharm_15"];

/// Greenpath's Hornet (Fungus1_04_boss, level133): the boss object, the FSMs of its subtree and the Encounter FSM that
/// wakes it. Returns `(boss object, [(owner object, FSM source id)])`.
pub fn hornet_inputs(source: &Source) -> Result<(i64, Vec<(i64, String)>)> {
    const LEVEL: &str = "level133";
    let boss = find_object(source, LEVEL, "Hornet Boss 1")?;
    let kids = crate::census::hierarchy(source, LEVEL)?;
    let mut tree = vec![];
    let mut stack = vec![boss];
    while let Some(g) = stack.pop() {
        tree.push(g);
        if let Some(c) = kids.get(&g) {
            stack.extend(c.iter().copied());
        }
    }
    let fsms = level_fsms(source, LEVEL)?;
    // The Encounter FSM rides in the same tree: it wakes the boss and shuts the gates.
    let mut sources: Vec<(i64, String)> = vec![];
    for g in &tree {
        for (go, sid, _) in fsms.iter().filter(|(go, _, _)| go == g) {
            sources.push((*go, sid.clone()));
        }
    }
    let encounter: Vec<_> = fsms.iter().filter(|(_, _, n)| n == "Encounter").collect();
    match encounter.as_slice() {
        [(go, sid, _)] => sources.push((*go, sid.clone())),
        _ => return Err(format!("{} Encounter FSMs in {LEVEL}", encounter.len()).into()),
    }
    Ok((boss, sources))
}

/// `Corpse Hornet 1`, the prefab Hornet's death effects spawn (sharedassets105): the object and the FSMs of its subtree.
/// Its Control FSM writes `hornet1Defeated` in its first state and sends `HORNET LEAVE` to the Cloak Corpse in its last.
pub fn hornet_corpse_inputs(source: &Source) -> Result<(i64, Vec<(i64, String)>)> {
    const FILE: &str = "sharedassets105.assets";
    const ROOT: i64 = 30;
    let kids = crate::census::hierarchy(source, FILE)?;
    let mut tree = vec![];
    let mut stack = vec![ROOT];
    while let Some(g) = stack.pop() {
        tree.push(g);
        if let Some(c) = kids.get(&g) {
            stack.extend(c.iter().copied());
        }
    }
    let fsms = level_fsms(source, FILE)?;
    let sources: Vec<(i64, String)> =
        tree.iter().flat_map(|g| fsms.iter().filter(move |(go, _, _)| go == g).map(|(go, sid, _)| (*go, sid.clone()))).collect();
    if sources.is_empty() {
        return Err("Corpse Hornet 1 has no FSM".into());
    }
    Ok((ROOT, sources))
}

/// The first component of script class `class` on GameObject `go` of `level` (a MonoBehaviour), as the type tree reads it.
pub fn component_on(source: &Source, level: &str, go: i64, class: &str) -> Result<Option<Value>> {
    let file = source.file(level)?;
    for info in &file.objects {
        if info.class_id != 114 {
            continue;
        }
        let obj = source.object(&file, info.path_id)?;
        if source.typename(&obj).map_or(true, |t| t != class) {
            continue;
        }
        let tree = source.read(&obj)?;
        if tree.get("m_GameObject").and_then(|p| p.pptr()).map(|p| p.1) == Some(go) {
            return Ok(Some(tree));
        }
    }
    Ok(None)
}

/// What the adapter needs of the boss that is not in the tree: the HealthManager's points, the Recoil component's numbers and
/// the arena the ConstrainPosition holds it in, as Rust constants; and the ids of the events and the FSM the adapter addresses
/// by name.
pub fn hornet_extra(source: &Source, boss: i64, cooked: &Cooked) -> Result<String> {
    use std::fmt::Write;
    let q = |f: f64| (f * 65536.0).round() as i32;
    let num = |v: &Value, k: &str| -> Result<f64> {
        match v.get(k) {
            Some(Value::F32(x)) => Ok(*x as f64),
            Some(Value::F64(x)) => Ok(*x),
            Some(Value::Int(x)) => Ok(*x as f64),
            _ => Err(format!("component field {k}").into()),
        }
    };
    let need = |class: &str| -> Result<Value> {
        match component_on(source, "level133", boss, class)? {
            Some(v) => Ok(v),
            None => Err(format!("Hornet Boss 1 has no {class}").into()),
        }
    };
    let health = need("HealthManager")?;
    let recoil = need("Recoil")?;
    let constrain = need("ConstrainPosition")?;
    let mut out = String::new();
    let _ = writeln!(out, "/// `HealthManager.hp` and the evasion window (`invulnerableTime`) in Q16.16 seconds.");
    let _ = writeln!(out, "pub const HEALTH: i32 = {};", num(&health, "hp")? as i32);
    let _ = writeln!(out, "pub const INVULNERABLE_TIME: i32 = {};", q(num(&health, "invulnerableTime")?));
    let _ = writeln!(out, "/// `Recoil`: the speed, the time it lasts (seconds) and whether a hit from below leaves it in place.");
    let _ = writeln!(out, "pub const RECOIL_SPEED: i32 = {};", q(num(&recoil, "recoilSpeedBase")?));
    let _ = writeln!(out, "pub const RECOIL_TIME: i32 = {};", q(num(&recoil, "recoilDuration")?));
    let _ = writeln!(out, "pub const PREVENT_RECOIL_UP: bool = {};", num(&recoil, "preventRecoilUp")? != 0.0);
    let _ = writeln!(out, "/// `ConstrainPosition`: the arena's x range, which the body never leaves.");
    let _ = writeln!(out, "pub const ARENA_X: [i32; 2] = [{}, {}];", q(num(&constrain, "xMin")?), q(num(&constrain, "xMax")?));
    out.push_str(&string_consts(&cooked.strings));
    for name in ["TOOK DAMAGE", "STUN DAMAGE", "ATTACKED", "CONVO_FINISH", "WAKE", "START", "HORNET KILLED", "HORNET LEAVE", "BG CLOSE", "EnemyKillShake", "AverageShake"] {
        if let Some(i) = cooked.events.iter().position(|e| e == name) {
            let _ = writeln!(out, "pub const EV_{}: u8 = {i};", const_name(name));
        }
    }
    if let Some(i) = cooked.names.iter().position(|n| n == "Encounter") {
        let _ = writeln!(out, "/// The Encounter FSM, which a nail strike on its box starts.");
        let _ = writeln!(out, "pub const FSM_ENCOUNTER: u8 = {i};");
    }
    // HealthManager.Start keeps the boss object's FSM named `Stun Control` (or `Stun`); TakeDamage sends it `STUN DAMAGE` after
    // every hit that leaves the boss alive.
    let stun = cooked.names.iter().position(|n| n == "Stun Control" || n == "Stun").ok_or("Hornet has no Stun Control FSM")?;
    let _ = writeln!(out, "/// The Stun Control FSM, which `HealthManager.TakeDamage` sends `STUN DAMAGE` after a hit she lives through.");
    let _ = writeln!(out, "pub const FSM_STUN_CONTROL: u8 = {stun};");
    let detect = attack_detect_box(source)?;
    let _ = writeln!(out, "/// The Encounter's `Attack Detect` children (their `Detect` FSM): the world box a `Hero Spell` entering sends `ATTACKED` to");
    let _ = writeln!(out, "/// the Encounter from (min x, min y, max x, max y).");
    let _ = writeln!(out, "pub const ATTACK_DETECT: [i32; 4] = [{}, {}, {}, {}];", q(detect[0]), q(detect[1]), q(detect[2]), q(detect[3]));
    Ok(out)
}

/// The world box of the Encounter's `Attack Detect` children in level133. Each carries a `Detect` FSM whose only trigger is a
/// `Trigger2dEvent` on tag `Hero Spell` (`NAIL HIT`), and whose `Send` state sends `ATTACKED` to its parent, the Encounter
/// (`Idle` -> `Attacked` -> `Leap Antic`: the fight starts without the conversation). `Detect` unparents the object as it starts,
/// so the box stays where the scene put it. Both copies are the same box; anything else is refused.
fn attack_detect_box(source: &Source) -> Result<[f64; 4]> {
    const LEVEL: &str = "level133";
    let file = source.file(LEVEL)?;
    let read = |pid: i64| -> Result<Value> { Ok(source.read(&source.object(&file, pid)?)?) };
    let component = |go: &Value, class: i32| -> Result<Option<Value>> {
        for c in go.get("m_Component").and_then(Value::list).ok_or("components")? {
            let id = c.get("component").and_then(|v| v.get("m_PathID")).and_then(Value::int).ok_or("component")?;
            let obj = source.object(&file, id)?;
            if obj.class_id() == class {
                return Ok(Some(source.read(&obj)?));
            }
        }
        Ok(None)
    };
    let fsms = level_fsms(source, LEVEL)?;
    let encounter = match fsms.iter().filter(|(_, _, n)| n == "Encounter").collect::<Vec<_>>().as_slice() {
        [(go, _, _)] => *go,
        other => return Err(format!("{} Encounter FSMs in {LEVEL}", other.len()).into()),
    };
    let mut boxes: Vec<[f64; 4]> = vec![];
    for (go, _, name) in fsms.iter().filter(|(_, _, n)| n == "Detect") {
        let tree = read(*go)?;
        if tree.get("m_Name").and_then(Value::str).as_deref() != Some("Attack Detect") {
            return Err(format!("{LEVEL}: a Detect FSM ({name}) off an Attack Detect object").into());
        }
        // World position: the local positions and scales up the parent chain (no rotation anywhere on it).
        let mut transform = component(&tree, 4)?.ok_or("Attack Detect has no Transform")?;
        let mut parent_go = None;
        let (mut at, mut scale) = ([0.0f64; 2], [1.0f64; 2]);
        let mut chain = vec![];
        loop {
            let q = transform.get("m_LocalRotation");
            let qz = q.and_then(|v| v.get("z")).and_then(Value::float).unwrap_or(0.0);
            if qz.abs() > 1e-6 {
                return Err(format!("{LEVEL}: Attack Detect sits under a rotation").into());
            }
            chain.push((v3(transform.get("m_LocalPosition")), v3(transform.get("m_LocalScale"))));
            let father = transform.get("m_Father").and_then(|v| v.get("m_PathID")).and_then(Value::int).unwrap_or(0);
            if father == 0 {
                break;
            }
            transform = read(father)?;
            if parent_go.is_none() {
                parent_go = transform.get("m_GameObject").and_then(|v| v.get("m_PathID")).and_then(Value::int);
            }
        }
        if parent_go != Some(encounter) {
            return Err(format!("{LEVEL}: an Attack Detect that is not the Encounter's child").into());
        }
        for (pos, s) in chain.iter().rev() {
            at = [at[0] + pos[0] * scale[0], at[1] + pos[1] * scale[1]];
            scale = [scale[0] * s[0], scale[1] * s[1]];
        }
        let collider = component(&tree, 61)?.ok_or("Attack Detect has no BoxCollider2D")?;
        let (size, offset) = (v3(collider.get("m_Size")), v3(collider.get("m_Offset")));
        let c = [at[0] + offset[0] * scale[0], at[1] + offset[1] * scale[1]];
        let h = [(size[0] * scale[0]).abs() / 2.0, (size[1] * scale[1]).abs() / 2.0];
        boxes.push([c[0] - h[0], c[1] - h[1], c[0] + h[0], c[1] + h[1]]);
    }
    match boxes.as_slice() {
        [first, rest @ ..] if rest.iter().all(|b| b == first) => Ok(*first),
        [] => Err(format!("{LEVEL}: no Attack Detect").into()),
        _ => Err(format!("{LEVEL}: the Attack Detect boxes differ").into()),
    }
}

/// `HORNET LEAVE` and `EnemyKillShake` as Rust constant names: HORNET_LEAVE, ENEMY_KILL_SHAKE.
fn const_name(name: &str) -> String {
    let mut out = String::new();
    let mut prev_lower = false;
    for c in name.chars() {
        if c == ' ' {
            out.push('_');
            prev_lower = false;
        } else {
            if c.is_uppercase() && prev_lower {
                out.push('_');
            }
            out.push(c.to_ascii_uppercase());
            prev_lower = c.is_lowercase();
        }
    }
    out
}

/// The tree string ids of the names the adapter classifies native calls by (`CallMethodProper`'s behaviour and method,
/// `SendMessage`'s method). `FreezeMoment` (GameManager's hit stop, sent by the corpse's `Blow`) is written for every tree, as
/// -2 (no string has that id) when the tree never names it, so the adapter can test any tree's calls for it.
fn string_consts(strings: &[String]) -> String {
    use std::fmt::Write;
    let mut out = String::new();
    for name in ["HeroController", "RelinquishControl", "RegainControl", "DialogueBox", "StartConversation", "GameManager", "AwardAchievement", "FreezeMoment"] {
        let upper: String = name.chars().enumerate().fold(String::new(), |mut a, (k, c)| {
            if c.is_uppercase() && k > 0 {
                a.push('_');
            }
            a.push(c.to_ascii_uppercase());
            a
        });
        if let Some(i) = strings.iter().position(|s| s == name) {
            let _ = writeln!(out, "pub const S_{upper}: i32 = {i};");
        } else if name == "FreezeMoment" {
            let _ = writeln!(out, "pub const S_{upper}: i32 = -2;");
        }
    }
    out
}

/// The event ids the corpse's table names for the adapter.
pub fn corpse_extra(cooked: &Cooked) -> String {
    use std::fmt::Write;
    let mut out = string_consts(&cooked.strings);
    for name in ["HORNET KILLED", "HORNET LEAVE", "EnemyKillShake", "AverageShake"] {
        if let Some(i) = cooked.events.iter().position(|e| e == name) {
            let _ = writeln!(out, "pub const EV_{}: u8 = {i};", const_name(name));
        }
    }
    out
}

/// The sprite clips each animated object of the tree can play, as Rust tables: every clip of its animator's library whose name
/// the tree mentions (its cooked string id), with its length in 60 Hz ticks, whether it ends, and the ticks at which frame
/// triggers show; and the clip each animator starts on its own (`defaultClipId`), whose id is `0x8000_0000 | clip index`
/// when the tree never names it.
pub fn clips_table(source: &Source, level: &str, b: &BossCooked) -> Result<(String, serde_json::Value)> {
    use std::fmt::Write;
    let file = source.file(level)?;
    let by_go: HashMap<i64, usize> = b.ents.iter().enumerate().map(|(i, e)| (e.path_id, i)).collect();
    let ids: HashMap<&str, usize> = b.cooked.strings.iter().enumerate().map(|(i, s)| (s.as_str(), i)).collect();
    let mut rows: Vec<(usize, u32, u32, bool, [u32; 3])> = vec![];
    let mut libs: Vec<String> = vec![];
    let mut ent_lib: Vec<u8> = vec![255; b.ents.len()];
    let mut defaults: Vec<(usize, u32)> = vec![];
    let mut manifest: Vec<serde_json::Value> = vec![];
    let num = |v: Option<&Value>| -> f64 {
        match v {
            Some(Value::F32(x)) => *x as f64,
            Some(Value::F64(x)) => *x,
            Some(Value::Int(x)) => *x as f64,
            _ => 0.0,
        }
    };
    for info in &file.objects {
        if info.class_id != 114 {
            continue;
        }
        let obj = source.object(&file, info.path_id)?;
        if source.typename(&obj).map_or(true, |t| t != "tk2dSpriteAnimator") {
            continue;
        }
        let tree = source.read(&obj)?;
        let Some(go) = tree.get("m_GameObject").and_then(|p| p.pptr()).map(|p| p.1) else { continue };
        let Some(&ent) = by_go.get(&go) else { continue };
        let Some(lib) = tree.get("library") else { continue };
        if lib.pptr().is_none_or(|p| p.1 == 0) {
            continue;
        }
        let library_obj = source.deref(&file, lib)?;
        let library = source.read(&library_obj)?;
        let lib_index = match libs.iter().position(|l| *l == library_obj.sid()) {
            Some(i) => i,
            None => {
                libs.push(library_obj.sid());
                libs.len() - 1
            }
        };
        ent_lib[ent] = lib_index as u8;
        let clips = library.get("clips").and_then(Value::list).unwrap_or(&[]);
        let default = num(tree.get("defaultClipId")) as usize;
        // The art cook needs the library, the sprite's own scale and tint, and the object's scale as authored in the world.
        let mut sprite_scale = [1.0, 1.0];
        let mut alpha = 1.0;
        for other in &file.objects {
            if other.class_id != 114 {
                continue;
            }
            let o = source.object(&file, other.path_id)?;
            if source.typename(&o).map_or(true, |t| t != "tk2dSprite") {
                continue;
            }
            let t = source.read(&o)?;
            if t.get("m_GameObject").and_then(|p| p.pptr()).map(|p| p.1) == Some(go) {
                sprite_scale = [num(t.get("_scale").and_then(|v| v.get("x"))), num(t.get("_scale").and_then(|v| v.get("y")))];
                alpha = num(t.get("_color").and_then(|v| v.get("a")));
            }
        }
        let mut world = [1.0f64, 1.0];
        let mut at = Some(ent);
        while let Some(i) = at {
            world = [world[0] * b.ents[i].scale[0], world[1] * b.ents[i].scale[1]];
            at = b.ents[i].parent.map(|p| p as usize);
        }
        let mut manifest_clips = vec![];
        let mut manifest_default = serde_json::Value::Null;
        for (index, clip) in clips.iter().enumerate() {
            let name = clip.get("name").and_then(Value::str).unwrap_or_default();
            let named = ids.get(name.as_str()).copied();
            if named.is_none() && index != default {
                continue;
            }
            let id = named.map_or(0x8000_0000 | index as u32, |i| i as u32);
            let frames = clip.get("frames").and_then(Value::list).unwrap_or(&[]);
            let fps = num(clip.get("fps")).max(0.001);
            let wrap = num(clip.get("wrapMode")) as i64;
            let once = wrap == 2 || wrap == 6;
            let len = ((frames.len() as f64) * 60.0 / fps).round().max(1.0) as u32;
            let mut trig = [0xffff_u32; 3];
            let mut at = 0;
            for (i, f) in frames.iter().enumerate() {
                if f.get("triggerEvent").is_some_and(Value::truthy) && at < 3 {
                    trig[at] = ((i as f64) * 60.0 / fps).round() as u32;
                    at += 1;
                }
            }
            rows.push((lib_index, id, len.min(0xfffe), once, trig));
            manifest_clips.push(serde_json::json!({"name": name, "id": id}));
            if index == default && num(tree.get("playAutomatically")) != 0.0 {
                defaults.push((ent, id));
                manifest_default = serde_json::json!({"name": name, "id": id});
            }
        }
        manifest.push(serde_json::json!({
            "ent": ent, "go": go, "library": library_obj.sid(), "sprite_scale": sprite_scale, "world_scale": world,
            "alpha": alpha, "clips": manifest_clips, "default": manifest_default,
        }));
    }
    rows.sort();
    rows.dedup();
    defaults.sort();
    let mut out = String::new();
    let _ = writeln!(out, "/// Per sprite library and clip: length in ticks, whether it ends, the frame-trigger ticks.");
    let _ = writeln!(out, "pub static CLIPS:[crate::fsm3_world::ClipInfo;{}]=[", rows.len());
    for (lib, id, len, once, t) in &rows {
        let _ = writeln!(out, "    crate::fsm3_world::ClipInfo{{lib:{lib},id:{id},len:{len},once:{once},trig:[{},{},{}]}},", t[0], t[1], t[2]);
    }
    let _ = writeln!(out, "];");
    let _ = writeln!(out, "/// The library each animated object plays from (255: none).");
    let _ = writeln!(out, "pub static ENT_LIB:[u8;{}]={:?};", ent_lib.len(), ent_lib);
    let _ = writeln!(out, "/// The clip each animator plays by itself when its object wakes.");
    let _ = writeln!(out, "pub static DEFAULT_CLIPS:[(u8,u32);{}]={:?};", defaults.len(), defaults.iter().map(|(e, i)| (*e as u8, *i)).collect::<Vec<_>>());
    Ok((out, serde_json::json!({"level": level, "ents": manifest})))
}

/// Cook the FSMs `fsms` (`(owner object, FSM)`) as one boss tree whose scene objects are the subtrees of `roots` plus the
/// objects the FSMs name. `fields` is the PlayerData list the player-data actions resolve against.
pub fn cook_boss_tree(source: &Source, level: &str, fsms: &[(i64, &Value)], roots: &[i64], fields: Option<&[String]>) -> Result<BossCooked> {
    let mut ctx = TreeCtx::new();
    ctx.boss = true;
    let mut stats = Stats::default();
    for (go, _) in fsms {
        ctx.entity(*go);
    }
    let mut irs = vec![];
    for (go, fsm) in fsms {
        let mut ir = Enc::new(&mut ctx, &mut stats, fsm)?.encode()?;
        ir.owner = ctx.entity(*go);
        irs.push(ir);
    }
    if !stats.unsupported.is_empty() {
        return Err(format!("unsupported parameter forms: {:?}", stats.unsupported).into());
    }
    if stats.string_const_vars > 0 && stats.string_writers > 0 {
        return Err("a string variable is written, so it cannot be folded to its initial text".into());
    }
    if stats.class_mismatch != 0 || stats.float_overflow != 0 {
        return Err(format!("{} variable class mismatches, {} Q16.16 overflows {:?}", stats.class_mismatch, stats.float_overflow, stats.overflowed).into());
    }
    for ir in &irs {
        for st in &ir.states {
            for a in &st.actions {
                if !ops::known(a.family, a.op) {
                    return Err(format!("FSM {}: an action type without a measured operand count (family {}, op {})", ir.name, a.family, a.op).into());
                }
            }
        }
    }
    // Resolve PlayerData names, then cross-FSM variables. Names the cooker needs from the string table are read before the
    // entity table adds its own.
    crate::cook3::resolve_player_data_pub(&mut irs, &ctx, fields)?;
    resolve_fsm_vars(&mut irs, &ctx)?;
    check_boss_contracts(&irs, &ctx)?;
    let ents = read_entities(source, level, roots, &[], &mut ctx)?;
    for e in &ents {
        ctx.string(&e.name);
    }
    if ents.len() > 32 {
        return Err(format!("{} scene objects, the runtime's table holds 32", ents.len()).into());
    }
    let senders = irs
        .iter()
        .flat_map(|ir| ir.states.iter().flat_map(|s| s.actions.iter()))
        .filter(|a| ["SendEventByName", "SendEvent", "SendRandomEvent"].iter().any(|n| op_of(n) == Some((a.family, a.op))))
        .count();
    // A send may reach several FSMs, so the queue is wider than the number of sites.
    let queue_cap = u8::try_from((senders * 2).min(32)).unwrap_or(32);
    let (bank, _, _) = serialize_tier(&irs, ctx.events.len(), ctx.entities.len(), ctx.strings.len(), queue_cap, true)?;
    Bank::parse(&bank).map_err(|e| format!("cooked bank failed the guest's own check: {e:?}"))?;
    let mut strings = vec![String::new(); ctx.strings.len()];
    for (s, i) in &ctx.strings {
        strings[*i as usize] = s.clone();
    }
    let owners = irs.iter().map(|ir| ir.owner).collect();
    let names = irs.iter().map(|ir| ir.name.clone()).collect();
    let cooked = Cooked { bank, events: ctx.events.clone(), strings, irs, names, entities: ctx.entities.clone(), points: vec![], points_on: 0 };
    Ok(BossCooked { cooked, ents, owners })
}

/// The text a constant operand names, if it is a string constant.
fn const_text<'a>(ir: &FsmIr, ctx: &'a TreeCtx, w: u16) -> Option<&'a str> {
    let (tag, p) = (w >> 13, (w & 0x1fff) as usize);
    if tag != T_CONST {
        return None;
    }
    let id = *ir.pool.get(p)?;
    ctx.strings.iter().find(|(_, i)| **i == id).map(|(s, _)| s.as_str())
}

/// `SetFsm*` / `GetFsm*`: the FSM and variable are named by strings; when exactly one FSM of the tree has that name and a
/// variable of that name, the operands become the FSM's index and the variable's slot. A pair the tree does not have is
/// left as names (the engine owns it).
pub(crate) fn resolve_fsm_vars(irs: &mut [FsmIr], ctx: &TreeCtx) -> Result<()> {
    let kinds: Vec<(&str, u16)> = vec![
        ("SetFsmBool", T_BIT),
        ("SetFsmFloat", T_CELL),
        ("SetFsmString", T_CELL),
        ("SetFsmGameObject", T_OBJ),
        ("GetFsmInt", T_CELL),
        ("GetFsmFloat", T_CELL),
        ("GetFsmGameObject", T_OBJ),
    ];
    let table: Vec<(String, Vec<(String, u16, u16)>)> = irs.iter().map(|ir| (ir.name.clone(), ir.vars.clone())).collect();
    for ir in irs.iter_mut() {
        let pool_len = ir.pool.len();
        let _ = pool_len;
        for si in 0..ir.states.len() {
            for ai in 0..ir.states[si].actions.len() {
                let a = ir.states[si].actions[ai].clone();
                let Some((_, tag)) = kinds.iter().find(|(n, _)| op_of(n) == Some((a.family, a.op))) else { continue };
                // [gameObject?, fsmName, variableName, value]
                let b = (a.flags & F_OWNER == 0) as usize;
                let (Some(fsm_name), Some(var_name)) = (const_text(ir, ctx, a.operands[b]), const_text(ir, ctx, a.operands[b + 1])) else {
                    return Err("SetFsm/GetFsm with a variable FSM or variable name".into());
                };
                let mut hits = vec![];
                for (fi, (fname, vars)) in table.iter().enumerate() {
                    // An empty FSM name addresses the object's first FSM, which the cooker cannot name.
                    if (fsm_name.is_empty() || fname == fsm_name) && vars.iter().any(|(n, t, _)| n == var_name && t == tag) {
                        hits.push((fi, vars.iter().find(|(n, _, _)| n == var_name).map(|v| v.2).unwrap_or(0)));
                    }
                }
                if hits.len() == 1 {
                    ir.states[si].actions[ai].operands[b] = opd(T_INLINE, hits[0].0 as u32)?;
                    ir.states[si].actions[ai].operands[b + 1] = opd(T_INLINE, hits[0].1 as u32)?;
                } else if hits.len() > 1 {
                    return Err(format!("{}/{}: FSM {fsm_name:?} variable {var_name:?} is ambiguous ({} FSMs)", ir.name, ir.state_names[si], hits.len()).into());
                } else {
                    // The engine's: 255 says so; the names ride along as string ids.
                    let ids = (ir.pool.iter().position(|v| Some(*v) == ctx.strings.get(fsm_name).copied()), ir.pool.iter().position(|v| Some(*v) == ctx.strings.get(var_name).copied()));
                    let _ = ids;
                    ir.states[si].actions[ai].operands[b] = opd(T_INLINE, 255)?;
                }
            }
        }
    }
    Ok(())
}

/// What the boss tier's handlers rely on and do not re-check at run time.
fn check_boss_contracts(irs: &[FsmIr], ctx: &TreeCtx) -> Result<()> {
    let activate = op_of("ActivateGameObject");
    let ease_ok = |e: i64| matches!(e, 0..=5 | 12..=14 | 21);
    let _ = ease_ok;
    for ir in irs {
        for st in &ir.states {
            for a in &st.actions {
                if Some((a.family, a.op)) == activate {
                    // [gameObject, activate, recursive, resetOnExit]: the kernel has no state-exit hook.
                    let b = (a.flags & F_OWNER == 0) as usize;
                    if a.operands[b + 2] != opd(T_INLINE, 0)? {
                        return Err(format!("{}: ActivateGameObject with resetOnExit", ir.name).into());
                    }
                }
                let _ = ctx;
            }
        }
    }
    Ok(())
}

/// The entity table and the constants the Hornet adapter reads, as the Rust source `data/<label>_fsm3.rs` carries.
pub fn rust_table(label: &str, b: &BossCooked, extra: &str) -> String {
    use std::fmt::Write;
    let q = |f: f64| (f * 65536.0).round() as i32;
    let strings: HashMap<&str, usize> = b.cooked.strings.iter().enumerate().map(|(i, s)| (s.as_str(), i)).collect();
    let mut out = String::new();
    let _ = writeln!(out, "// {label}: the boss tree's bank and scene objects (host/hk-fsm boss.rs).");
    let bank_len = b.cooked.bank.len();
    let _ = writeln!(out, "pub static BANK:[u8;{bank_len}]=*include_bytes!(\"{label}.hkf3\");");
    let runtime = Bank::parse(&b.cooked.bank).map(|x| x.runtime_bytes()).unwrap_or(0);
    let _ = writeln!(out, "pub const RUNTIME_BYTES:usize={runtime};");
    let _ = writeln!(out, "pub static ENTS:[crate::fsm3_world::EntInit;{}]=[", b.ents.len());
    for e in &b.ents {
        let mut flags = 0u8;
        if e.active {
            flags |= 1;
        }
        if e.mesh {
            flags |= 2;
        }
        if e.collider {
            flags |= 4;
        }
        if e.trigger {
            flags |= 8;
        }
        if e.kinematic {
            flags |= 16;
        }
        if e.body {
            flags |= 64;
        }
        if e.round {
            flags |= 128;
        }
        let name = strings.get(e.name.as_str()).copied().unwrap_or(0xffff);
        let _ = writeln!(
            out,
            "    crate::fsm3_world::EntInit{{parent:{},flags:{flags},pos:[{},{},{}],scale:[{},{}],rot:{},gravity:{},damage:{},name:{name},box_size:[{},{}],box_offset:[{},{}]}},// {}",
            e.parent.unwrap_or(255),
            q(e.pos[0]),
            q(e.pos[1]),
            q(e.pos[2]),
            q(e.scale[0]),
            q(e.scale[1]),
            q(e.rot),
            q(e.gravity),
            e.damage,
            q(e.box_size[0]),
            q(e.box_size[1]),
            q(e.box_offset[0]),
            q(e.box_offset[1]),
            e.name
        );
    }
    let _ = writeln!(out, "];");
    // The polygon colliders, by object handle (`hornet::Data::polys`).
    let polys: Vec<(usize, &EntRec)> = b.ents.iter().enumerate().filter(|(_, e)| !e.poly.is_empty()).collect();
    let _ = writeln!(out, "pub static POLYS:[(u8,&[[i32;2]]);{}]=[", polys.len());
    for (h, e) in polys {
        let pts: Vec<String> = e.poly.iter().map(|p| format!("[{},{}]", q(p[0]), q(p[1]))).collect();
        let _ = writeln!(out, "    ({h},&[{}]),// {}", pts.join(","), e.name);
    }
    let _ = writeln!(out, "];");
    let _ = writeln!(out, "pub static OWNERS:[u8;{}]={:?};", b.owners.len(), b.owners);
    out.push_str(extra);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Hornet's polygon and circle colliders keep the scene's geometry (points with the collider offset applied, in
    /// units). Needs the Steam data `.hkpsx/doctor.json` names; skipped without it.
    #[test]
    fn hornet_colliders_keep_their_shapes() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let Ok(source) = Source::from_doctor(&root) else {
            eprintln!("no .hkpsx/doctor.json: skipped");
            return;
        };
        let (boss, _) = hornet_inputs(&source).unwrap();
        let ents = read_entities(&source, "level133", &[boss], &[], &mut TreeCtx::new()).unwrap();
        let ent = |n: &str| ents.iter().find(|e| e.name == n).unwrap_or_else(|| panic!("{n}"));
        let near = |a: f64, b: f64| (a - b).abs() < 0.001;
        let poly = |n: &str, want: &[[f64; 2]]| {
            let e = ent(n);
            assert_eq!(e.poly.len(), want.len(), "{n}");
            assert!(e.poly.iter().zip(want).all(|(p, w)| near(p[0], w[0]) && near(p[1], w[1])), "{n}: {:?}", e.poly);
            assert!(!e.round);
            // The box is the points' extent.
            let (x0, x1) = want.iter().fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(p[0]), b.max(p[0])));
            assert!(near(e.box_size[0], x1 - x0) && near(e.box_offset[0], (x0 + x1) / 2.0), "{n}");
        };
        let dash = [[-0.334, -0.672], [-0.379, -0.907], [-2.149, -0.861]];
        poly("Needle", &[[0.660, 0.099], [0.653, -0.133], [-1.817, -0.002]]);
        poly("Hit GDash", &dash);
        poly("Hit ADash", &dash);
        poly(
            "A Dash Range",
            &[[0.027, 0.242], [25.436, 18.406], [26.451, -21.549], [7.355, -21.339], [0.008, -0.186], [-6.961, -21.219], [-25.192, -21.337], [-24.868, 19.831]],
        );
        for (n, r) in [("Sphere Ball", 2.53), ("Sphere Range", 3.43)] {
            let e = ent(n);
            assert!(e.round && e.poly.is_empty(), "{n}");
            assert!(near(e.box_size[0], 2.0 * r) && near(e.box_size[1], 2.0 * r), "{n}: {:?}", e.box_size);
            assert!(near(e.box_offset[0], -0.0625) && near(e.box_offset[1], -0.28125), "{n}: {:?}", e.box_offset);
        }
        // Box colliders are as before.
        let tink = ent("Needle Tink");
        assert!(!tink.round && tink.poly.is_empty() && tink.box_size[0] > 3.0);
    }
}
