//! The interpreter measure: which PlayMaker action types block which placements.
//!
//!   hk-inventory measure <inventory dir> <port dir> <git ref> <scope file> <out dir>
//!
//! <scope file> lists scene names, one per line (build it from the database's scope table).
//! A placement (an object row with no owner, category enemy, npc or battle) runs from its
//! original data when every enabled action of every FSM on it and below it is an action type
//! the port's interpreter implements: the cooker accepts it (ops.rs ARITY) and the light tier
//! (hk-sim fsm3_*.rs) handles it. The boss tier (fsm3b) runs only the boss banks the port cooks
//! as such, so a type it alone handles does not count: a boss placement shows as blocked by them.
//! An FSM the port's family table marks inert (port_inert.tsv) is not wanted on that family's
//! placements. When the port directory holds port_cook.tsv (the port's fsm3-cookcheck over
//! cook_input.tsv, which this writes), a placement whose tree the cooker refuses is blocked by
//! that refusal ("cook: ...").
//!
//! Only placements the scope's route can meet are counted. The route sets a PlayerData value
//! when a scene it reaches writes it (any write, any condition: an over-estimate). A scene in
//! the scope file is reached, except an additive alternative (altSceneNameToLoad), which is
//! reached when its loader's scene is and the route sets the loader's needsPlayerDataBool.
//! A placement is met when its scene is reached and it is active on a fresh save, or when
//! the route sets a PlayerData bool that a gate on it or an ancestor tests (Deactivate or
//! ActivateIfPlayerdata components, PlayerDataBoolTest in an FSM). The rest go to gated.tsv,
//! not to the gaps. Writes:
//!   blockers.tsv  per unimplemented type: FSM definitions, FSM instances and placements in
//!                 scope that use it, and placements for which it is the only missing type;
//!   greedy.tsv    the order that unblocks the most placements per type implemented;
//!   placements.tsv each placement met, with its missing types and the flags it waits on;
//!   gated.tsv     each placement in scope the route does not meet, and why.
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::Write;
use std::path::Path;

type Res<T> = Result<T, Box<dyn std::error::Error>>;

fn read_tsv(p: &Path) -> Res<(Vec<String>, Vec<Vec<String>>)> {
    let text = std::fs::read_to_string(p)?;
    let mut lines = text.lines();
    let head: Vec<String> = lines.next().unwrap_or("").split('\t').map(str::to_owned).collect();
    let rows = lines.map(|l| l.split('\t').map(str::to_owned).collect()).collect();
    Ok((head, rows))
}

fn col(head: &[String], name: &str) -> Res<usize> {
    head.iter().position(|h| h == name).ok_or_else(|| format!("column {name}").into())
}

pub fn run(inv: &Path, port: &Path, rev: &str, scope: &Path, out: &Path) -> Res<()> {
    std::fs::create_dir_all(out)?;
    let scenes: BTreeSet<String> = std::fs::read_to_string(scope)?.lines().map(|l| l.trim().to_owned()).filter(|l| !l.is_empty()).collect();
    // Implemented types.
    let (h, rows) = read_tsv(&port.join("port_fsm_ops.tsv"))?;
    let (cr, ca, cl, cn) = (col(&h, "ref")?, col(&h, "cooker_accepts")?, col(&h, "light_tier")?, col(&h, "action_type")?);
    let implemented: BTreeSet<String> = rows
        .iter()
        .filter(|r| r[cr] == rev && r[ca] == "1" && r[cl] == "1")
        .map(|r| r[cn].clone())
        .collect();
    // Types per definition.
    let (h, rows) = read_tsv(&inv.join("raw/fsm_actions.tsv"))?;
    let (cd, ct) = (col(&h, "def")?, col(&h, "action_type")?);
    let mut types: HashMap<String, BTreeSet<String>> = HashMap::new();
    for r in &rows {
        types.entry(r[cd].clone()).or_default().insert(r[ct].clone());
    }
    // Placements in scope.
    let (h, rows) = read_tsv(&inv.join("raw/objects.tsv"))?;
    let (os, osid, ocat, oown, oname, oact, oanc) =
        (col(&h, "scene")?, col(&h, "sid")?, col(&h, "category")?, col(&h, "owner_sid")?, col(&h, "name")?, col(&h, "active_fresh")?, col(&h, "ancestors")?);
    let objects = rows;
    let route = Route::new(inv, &scenes)?;
    let mut placements: BTreeMap<(String, String), (String, String, String)> = BTreeMap::new();
    let mut after: BTreeMap<(String, String), String> = BTreeMap::new();
    let mut gated: Vec<[String; 6]> = vec![];
    for r in &objects {
        if !(scenes.contains(&r[os]) && r[oown].is_empty() && matches!(r[ocat].as_str(), "enemy" | "npc" | "battle")) {
            continue;
        }
        let key = (r[os].clone(), r[osid].clone());
        let mut gate = |why: &str, flags: String| gated.push([key.0.clone(), key.1.clone(), r[ocat].clone(), r[oname].clone(), why.to_owned(), flags]);
        if let Some(need) = route.unreached.get(&r[os]) {
            gate("scene loads only after a flag the route does not set", need.clone());
            continue;
        }
        if r[oact] != "1" {
            let chain = std::iter::once(r[osid].as_str()).chain(r[oanc].split(',').filter(|s| !s.is_empty()));
            let tested: BTreeSet<&String> = chain.flat_map(|g| route.tests.get(&(r[os].clone(), g.to_owned())).into_iter().flatten()).collect();
            let set: Vec<&str> = tested.iter().filter(|f| route.set.contains(**f)).map(|f| f.as_str()).collect();
            if set.is_empty() {
                let why = if tested.is_empty() { "inactive on a fresh save, no PlayerData gate found" } else { "behind a flag the route does not set" };
                gate(why, tested.iter().map(|f| f.as_str()).collect::<Vec<_>>().join(","));
                continue;
            }
            after.insert(key.clone(), set.join(","));
        }
        placements.insert(key, (r[ocat].clone(), r[oname].clone(), r[oact].clone()));
    }
    // The port's inert FSMs (port_inert.tsv): on a placement of the family, an FSM of that name on the root ("" on) or on the
    // named child is one the port drops on purpose, so its types are not wanted.
    let name_of: HashMap<&str, &str> = objects.iter().map(|r| (r[osid].as_str(), r[oname].as_str())).collect();
    let inert: Vec<(Vec<String>, Vec<String>, String, String)> = match read_tsv(&port.join("port_inert.tsv")) {
        Ok((h, rows)) => {
            let (cr, cp, ce, co, cf) = (col(&h, "ref")?, col(&h, "name_prefixes")?, col(&h, "exclude_prefixes")?, col(&h, "on")?, col(&h, "fsm_name")?);
            let split = |x: &str| x.split('|').filter(|s| !s.is_empty()).map(str::to_owned).collect::<Vec<_>>();
            rows.iter().filter(|r| r[cr] == rev).map(|r| (split(&r[cp]), split(&r[ce]), r[co].clone(), r[cf].clone())).collect()
        }
        Err(_) => vec![],
    };
    let dropped = |owner: &str, go: &str, fsm: &str| {
        let (on, placed) = (name_of.get(go).copied().unwrap_or(""), name_of.get(owner).copied().unwrap_or(""));
        inert.iter().any(|(pre, ex, child, name)| {
            name == fsm
                && pre.iter().any(|p| placed.starts_with(p.as_str()))
                && !ex.iter().any(|e| placed.starts_with(e.as_str()))
                && if child.is_empty() { go == owner } else { on == child }
        })
    };
    // FSM definitions per placement (instances owned by it).
    let (h, rows) = read_tsv(&inv.join("raw/fsm_instances.tsv"))?;
    let (is, iown, idef, igo, iname, icomp) =
        (col(&h, "scene")?, col(&h, "owner_sid")?, col(&h, "def")?, col(&h, "go_sid")?, col(&h, "fsm_name")?, col(&h, "component_sid")?);
    let mut trees: BTreeMap<(String, String), Vec<String>> = BTreeMap::new();
    let mut defs_of: BTreeMap<(String, String), BTreeSet<String>> = BTreeMap::new();
    let mut inst_of_def: HashMap<String, usize> = HashMap::new();
    for r in &rows {
        if !scenes.contains(&r[is]) {
            continue;
        }
        *inst_of_def.entry(r[idef].clone()).or_default() += 1;
        let key = (r[is].clone(), r[iown].clone());
        if placements.contains_key(&key) && !dropped(&r[iown], &r[igo], &r[iname]) {
            trees.entry(key.clone()).or_default().push(r[icomp].clone());
            defs_of.entry(key).or_default().insert(r[idef].clone());
        }
    }
    // The port's cook of each placement's tree (written by the port's fsm3-cookcheck from cook_input.tsv), when present.
    let refused: HashMap<(String, String), String> = match read_tsv(&port.join("port_cook.tsv")) {
        Ok((h, rows)) => {
            let (cs, ci, cr) = (col(&h, "scene")?, col(&h, "sid")?, col(&h, "result")?);
            rows.iter().filter(|r| r[cr] != "ok").map(|r| ((r[cs].clone(), r[ci].clone()), r[cr].clone())).collect()
        }
        Err(_) => HashMap::new(),
    };
    // Missing types per placement.
    let mut missing: BTreeMap<(String, String), BTreeSet<String>> = BTreeMap::new();
    for k in placements.keys() {
        let mut m = BTreeSet::new();
        for d in defs_of.get(k).into_iter().flatten() {
            for t in types.get(d).into_iter().flatten() {
                if !implemented.contains(t) {
                    m.insert(t.clone());
                }
            }
        }
        // The port's cooker refused the placement's tree (port_cook.tsv): a blocker of its own, named by the refusal. A
        // refusal for a type with no measured operand count, or one the census does not map, is the type's, already listed.
        if let Some(why) = refused.get(k) {
            if !why.contains("without a measured operand count") && !why.starts_with("unmapped action") {
                m.insert(format!("cook: {why}"));
            }
        }
        missing.insert(k.clone(), m);
    }
    // The trees to cook (cook_input.tsv), for the port's fsm3-cookcheck: each placement's wanted FSM components.
    let mut ci = std::io::BufWriter::new(std::fs::File::create(out.join("cook_input.tsv"))?);
    writeln!(ci, "scene\tsid\tcomponents")?;
    for (k, c) in &trees {
        writeln!(ci, "{}\t{}\t{}", k.0, k.1, c.join(","))?;
    }
    // Blockers.
    let scope_defs: BTreeSet<&String> = inst_of_def.keys().collect();
    let mut b = std::io::BufWriter::new(std::fs::File::create(out.join("blockers.tsv"))?);
    writeln!(b, "action_type\tdefs_in_scope\tinstances_in_scope\tplacements_using\tenemies_using\tnpcs_using\tplacements_only_blocker")?;
    let mut all_missing: BTreeSet<String> = BTreeSet::new();
    for m in missing.values() {
        all_missing.extend(m.iter().cloned());
    }
    for d in &scope_defs {
        for t in types.get(*d).into_iter().flatten() {
            if !implemented.contains(t) {
                all_missing.insert(t.clone());
            }
        }
    }
    let mut brows = vec![];
    for t in &all_missing {
        let defs: Vec<&&String> = scope_defs.iter().filter(|d| types.get(**d).is_some_and(|s| s.contains(t))).collect();
        let inst: usize = defs.iter().map(|d| inst_of_def[**d]).sum();
        let using: Vec<&(String, String)> = missing.iter().filter(|(_, m)| m.contains(t)).map(|(k, _)| k).collect();
        let en = using.iter().filter(|k| placements[**k].0 == "enemy").count();
        let np = using.iter().filter(|k| placements[**k].0 == "npc").count();
        let only = missing.values().filter(|m| m.len() == 1 && m.contains(t)).count();
        brows.push((using.len(), t.clone(), defs.len(), inst, en, np, only));
    }
    brows.sort_by(|a, b| b.0.cmp(&a.0).then(b.2.cmp(&a.2)).then(a.1.cmp(&b.1)));
    for (u, t, d, i, e, n, o) in &brows {
        writeln!(b, "{t}\t{d}\t{i}\t{u}\t{e}\t{n}\t{o}")?;
    }
    // Greedy in batches: each step takes the blocked placement whose remaining missing types
    // unblock the most placements per type added, adds all of those types, and records how
    // many placements became runnable. Placements with no FSM are not FSM-driven and are
    // left out of the curve (they are counted in the step 0 row).
    let fsm_driven: Vec<&(String, String)> = missing.keys().filter(|k| defs_of.get(*k).is_some_and(|d| !d.is_empty())).collect();
    let no_fsm = missing.len() - fsm_driven.len();
    let mut g = std::io::BufWriter::new(std::fs::File::create(out.join("greedy.tsv"))?);
    writeln!(g, "step	types_added	cumulative_types	newly_runnable	newly_enemies	newly_npcs	runnable_total	fsm_driven_total	no_fsm_placements	types")?;
    let mut done: BTreeSet<String> = BTreeSet::new();
    let runs = |done: &BTreeSet<String>, k: &(String, String)| missing[k].iter().all(|t| done.contains(t));
    let count = |done: &BTreeSet<String>| fsm_driven.iter().filter(|k| runs(done, k)).count();
    writeln!(g, "0	0	0	{}			{}	{}	{no_fsm}	(today)", count(&done), count(&done), fsm_driven.len())?;
    let mut step = 0;
    let mut total_types = 0;
    loop {
        let blocked: Vec<&&(String, String)> = fsm_driven.iter().filter(|k| !runs(&done, k)).collect();
        if blocked.is_empty() {
            break;
        }
        let mut best: Option<(f64, usize, BTreeSet<String>)> = None;
        let mut tried: BTreeSet<Vec<String>> = BTreeSet::new();
        for k in &blocked {
            let add: BTreeSet<String> = missing[**k].difference(&done).cloned().collect();
            if !tried.insert(add.iter().cloned().collect()) {
                continue;
            }
            let mut d2 = done.clone();
            d2.extend(add.iter().cloned());
            let gain = blocked.iter().filter(|b| runs(&d2, b)).count();
            let score = gain as f64 / add.len() as f64;
            if best.as_ref().is_none_or(|b| score > b.0 || (score == b.0 && add.len() < b.2.len())) {
                best = Some((score, gain, add));
            }
        }
        let (_, _, add) = best.unwrap();
        let newly: Vec<&&&(String, String)> = {
            let mut d2 = done.clone();
            d2.extend(add.iter().cloned());
            blocked.iter().filter(|b| runs(&d2, b)).collect()
        };
        done.extend(add.iter().cloned());
        step += 1;
        total_types += add.len();
        let e = newly.iter().filter(|k| placements[***k].0 == "enemy").count();
        let n = newly.iter().filter(|k| placements[***k].0 == "npc").count();
        writeln!(g, "{step}	{}	{total_types}	{}	{e}	{n}	{}	{}		{}", add.len(), newly.len(), count(&done), fsm_driven.len(), add.iter().cloned().collect::<Vec<_>>().join(","))?;
    }
    let mut p = std::io::BufWriter::new(std::fs::File::create(out.join("placements.tsv"))?);
    writeln!(p, "scene\tsid\tcategory\tname\tactive_fresh\tafter_flags\tfsm_defs\tmissing_types")?;
    for (k, m) in &missing {
        let (c, n, a) = &placements[k];
        let nd = defs_of.get(k).map_or(0, BTreeSet::len);
        let f = after.get(k).map_or("", String::as_str);
        writeln!(p, "{}\t{}\t{c}\t{n}\t{a}\t{f}\t{nd}\t{}", k.0, k.1, m.iter().cloned().collect::<Vec<_>>().join(","))?;
    }
    let mut q = std::io::BufWriter::new(std::fs::File::create(out.join("gated.tsv"))?);
    writeln!(q, "scene\tsid\tcategory\tname\treason\tflags")?;
    for g in &gated {
        writeln!(q, "{}", g.join("\t"))?;
    }
    eprintln!(
        "implemented types {}, placements met {}, gated {}, missing types {}, route flags {}",
        implemented.len(),
        missing.len(),
        gated.len(),
        all_missing.len(),
        route.set.len()
    );
    Ok(())
}

/// What the route through the scope reaches: the PlayerData values it sets, the scenes it
/// cannot load, and the PlayerData bools each GameObject's gates test.
struct Route {
    set: BTreeSet<String>,
    /// Scene -> the loader flag it waits on.
    unreached: BTreeMap<String, String>,
    /// (scene, GameObject sid) -> PlayerData bools tested there.
    tests: HashMap<(String, String), BTreeSet<String>>,
}

impl Route {
    fn new(inv: &Path, scenes: &BTreeSet<String>) -> Res<Route> {
        let (h, flags) = read_tsv(&inv.join("raw/flags.tsv"))?;
        let (fs, fg, fv, fk, fn_, fa) = (col(&h, "scene")?, col(&h, "go_sid")?, col(&h, "via")?, col(&h, "flag_kind")?, col(&h, "name")?, col(&h, "access")?);
        let pd: Vec<&Vec<String>> = flags.iter().filter(|r| r[fk] == "playerdata").collect();
        let mut tests: HashMap<(String, String), BTreeSet<String>> = HashMap::new();
        let mut loader: HashMap<String, String> = HashMap::new();
        for r in &pd {
            let v = &r[fv];
            if r[fa] == "read" && (v.ends_with(":PlayerDataBoolTest") || v.starts_with("DeactivateIfPlayerdata") || v.starts_with("ActivateIfPlayerdata")) {
                tests.entry((r[fs].clone(), r[fg].clone())).or_default().insert(r[fn_].clone());
            }
            if v == "SceneAdditiveLoadConditional.needsPlayerDataBool" {
                loader.insert(r[fs].clone(), r[fn_].clone());
            }
        }
        // Additive alternatives: (alt scene, loader scene).
        let (h, gates) = read_tsv(&inv.join("raw/gates.tsv"))?;
        let (gs, gk, gt, gv) = (col(&h, "scene")?, col(&h, "kind")?, col(&h, "target_scene")?, col(&h, "via")?);
        let alts: Vec<(String, String)> = gates
            .iter()
            .filter(|r| r[gk] == "additive" && r[gv] == "SceneAdditiveLoadConditional.altSceneNameToLoad" && scenes.contains(&r[gt]))
            .map(|r| (r[gt].clone(), r[gs].clone()))
            .collect();
        let mut unreached: BTreeMap<String, String> = alts.iter().map(|(a, l)| (a.clone(), loader.get(l).cloned().unwrap_or_default())).collect();
        let set = loop {
            let set: BTreeSet<String> = pd.iter().filter(|r| r[fa].contains("write") && scenes.contains(&r[fs]) && !unreached.contains_key(&r[fs])).map(|r| r[fn_].clone()).collect();
            let before = unreached.len();
            let blocked: BTreeSet<String> = unreached.keys().cloned().collect();
            unreached.retain(|alt, need| !(set.contains(need) && alts.iter().any(|(a, l)| a == alt && scenes.contains(l) && !blocked.contains(l))));
            if unreached.len() == before {
                break set;
            }
        };
        Ok(Route { set, unreached, tests })
    }
}
