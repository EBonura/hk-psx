//! The interpreter measure: which PlayMaker action types block which placements.
//!
//!   hk-inventory measure <inventory dir> <port dir> <git ref> <scope file> <out dir>
//!
//! <scope file> lists scene names, one per line (build it from the database's scope table).
//! A placement (an object row with no owner, category enemy, npc or battle) runs from its
//! original data when every enabled action of every FSM on it and below it is an action type
//! the port's interpreter implements: the cooker accepts it (ops.rs ARITY) and a guest tier
//! handles it. Writes:
//!   blockers.tsv  per unimplemented type: FSM definitions, FSM instances and placements in
//!                 scope that use it, and placements for which it is the only missing type;
//!   greedy.tsv    the order that unblocks the most placements per type implemented;
//!   placements.tsv each placement in scope with its missing types.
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
    let (cr, ca, cl, cb, cn) = (col(&h, "ref")?, col(&h, "cooker_accepts")?, col(&h, "light_tier")?, col(&h, "boss_tier")?, col(&h, "action_type")?);
    let implemented: BTreeSet<String> = rows
        .iter()
        .filter(|r| r[cr] == rev && r[ca] == "1" && (r[cl] == "1" || r[cb] == "1"))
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
    let (os, osid, ocat, oown, oname, oact) = (col(&h, "scene")?, col(&h, "sid")?, col(&h, "category")?, col(&h, "owner_sid")?, col(&h, "name")?, col(&h, "active_fresh")?);
    let mut placements: BTreeMap<(String, String), (String, String, String)> = BTreeMap::new();
    for r in &rows {
        if scenes.contains(&r[os]) && r[oown].is_empty() && matches!(r[ocat].as_str(), "enemy" | "npc" | "battle") {
            placements.insert((r[os].clone(), r[osid].clone()), (r[ocat].clone(), r[oname].clone(), r[oact].clone()));
        }
    }
    // FSM definitions per placement (instances owned by it).
    let (h, rows) = read_tsv(&inv.join("raw/fsm_instances.tsv"))?;
    let (is, iown, idef) = (col(&h, "scene")?, col(&h, "owner_sid")?, col(&h, "def")?);
    let mut defs_of: BTreeMap<(String, String), BTreeSet<String>> = BTreeMap::new();
    let mut inst_of_def: HashMap<String, usize> = HashMap::new();
    for r in &rows {
        if !scenes.contains(&r[is]) {
            continue;
        }
        *inst_of_def.entry(r[idef].clone()).or_default() += 1;
        let key = (r[is].clone(), r[iown].clone());
        if placements.contains_key(&key) {
            defs_of.entry(key).or_default().insert(r[idef].clone());
        }
    }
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
        missing.insert(k.clone(), m);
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
    writeln!(p, "scene\tsid\tcategory\tname\tactive_fresh\tfsm_defs\tmissing_types")?;
    for (k, m) in &missing {
        let (c, n, a) = &placements[k];
        let nd = defs_of.get(k).map_or(0, BTreeSet::len);
        writeln!(p, "{}\t{}\t{c}\t{n}\t{a}\t{nd}\t{}", k.0, k.1, m.iter().cloned().collect::<Vec<_>>().join(","))?;
    }
    eprintln!("implemented types {}, placements {}, missing types {}", implemented.len(), missing.len(), all_missing.len());
    Ok(())
}
