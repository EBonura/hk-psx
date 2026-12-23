//! Cook each placement's tree as the light tier would take it, and say whether the cooker accepts it.
//!
//! fsm3-cookcheck ORIGINAL_WINDOWS_DATA COOK_INPUT_TSV OUT_TSV
//!
//! COOK_INPUT_TSV is hk-inventory measure's cook_input.tsv (scene, placement sid, its FSM component sids, comma
//! separated, inert ones already left out). OUT_TSV (scene, sid, result: "ok" or the refusal) goes beside the port
//! tables as port_cook.tsv, which the next measure reads. Retail files are read only.
use hk_unity::{Source, Value};
use std::io::Write;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

fn main() -> Result<()> {
    let a: Vec<_> = std::env::args().collect();
    if a.len() != 4 {
        return Err("usage: fsm3-cookcheck DATA COOK_INPUT_TSV OUT_TSV".into());
    }
    let source = Source::new(&a[1])?;
    let input = std::fs::read_to_string(&a[2])?;
    let mut out = std::io::BufWriter::new(std::fs::File::create(&a[3])?);
    writeln!(out, "scene\tsid\tresult")?;
    let (mut ok, mut refused) = (0usize, 0usize);
    // Scenes by level file, loaded once: each placement's hierarchy lets FindChild resolve as the game's cook does.
    let mut scenes: std::collections::HashMap<String, hk_unity::scene::Scene> = std::collections::HashMap::new();
    for line in input.lines().skip(1) {
        let c: Vec<&str> = line.split('\t').collect();
        let (scene, sid, comps) = (c[0], c[1], c.get(2).copied().unwrap_or(""));
        let mut trees = vec![];
        for comp in comps.split(',').filter(|s| !s.is_empty()) {
            let (f, p) = comp.rsplit_once(':').ok_or("component sid")?;
            let file = source.file(f)?;
            let obj = source.object(&file, p.parse()?)?;
            trees.push(source.read(&obj)?);
        }
        let mut fsms: Vec<(i64, &Value)> = vec![];
        for t in &trees {
            let go = t.get("m_GameObject").and_then(|v| v.get("m_PathID")).and_then(Value::int).unwrap_or(0);
            fsms.push((go, t.get("fsm").ok_or("component without an fsm")?));
        }
        // The placement's own hierarchy (its sid is the root GameObject), as the families' cooks give it.
        let hier = match sid.rsplit_once(':') {
            Some((level, root)) if level.starts_with("level") => {
                if !scenes.contains_key(level) {
                    scenes.insert(level.to_owned(), hk_unity::scene::Scene::new(&source, level).map_err(|e| e.to_string())?);
                }
                hk_fsm_cook::enemy_family::hierarchy(&scenes[level], root.parse()?).ok()
            }
            _ => None,
        };
        // The cooker's refusal text, on one line.
        let result = match hk_fsm_cook::cook3::cook_tree_in(&fsms, None, &[], hier.as_ref()) {
            Ok(_) => {
                ok += 1;
                "ok".to_owned()
            }
            Err(e) => {
                refused += 1;
                e.to_string().replace(['\t', '\n'], " ")
            }
        };
        writeln!(out, "{scene}\t{sid}\t{result}")?;
    }
    eprintln!("{ok} trees cooked, {refused} refused");
    Ok(())
}
