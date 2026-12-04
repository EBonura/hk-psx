//! What the port does today, read mechanically from the port's own files.
//!
//!   hk-inventory port <repo> <git ref> <cook dir (.hkpsx) or -> <out dir>
//!
//! Two kinds of input:
//! - committed source at <git ref> (read with `git show`, so any branch can be measured
//!   without a checkout): the admitted scene list (host/quality.py SCENE_TABLE), the
//!   PlayerData names the save stores (game/src/player_data.rs NAMES), the FSM action
//!   types the HKFSM03 cooker accepts and the guest interpreter handles, and the walks;
//! - cook outputs in a build tree's .hkpsx directory: every original source id
//!   (`levelN:pathID`, `sharedassetsN.assets:pathID`, `resources.assets:pathID`) any
//!   JSON output names, with the key path that names it. Coverage states are joins of
//!   the inventory's ids against these rows (host/hk-inventory/coverage.sql).
use serde_json::Value as J;
use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::Path;
use std::process::Command;

type Res<T> = Result<T, Box<dyn std::error::Error>>;

fn git_show(repo: &Path, rev: &str, path: &str) -> Res<String> {
    let o = Command::new("git").arg("-C").arg(repo).arg("show").arg(format!("{rev}:{path}")).output()?;
    if !o.status.success() {
        return Err(format!("git show {rev}:{path} failed").into());
    }
    Ok(String::from_utf8_lossy(&o.stdout).into_owned())
}

fn git_ls(repo: &Path, rev: &str, dir: &str) -> Res<Vec<String>> {
    let o = Command::new("git").arg("-C").arg(repo).args(["ls-tree", "-r", "--name-only", rev, dir]).output()?;
    Ok(String::from_utf8_lossy(&o.stdout).lines().map(str::to_owned).collect())
}

/// Every `'key': 'value'` pair of one line of Python literal text.
fn py_pairs(line: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let mut rest = line;
    while let Some(i) = rest.find('\'') {
        let r = &rest[i + 1..];
        let Some(j) = r.find('\'') else { break };
        let key = &r[..j];
        let after = r[j + 1..].trim_start();
        if let Some(v) = after.strip_prefix(':') {
            let v = v.trim_start();
            let (val, used) = if let Some(s) = v.strip_prefix('\'') {
                let e = s.find('\'').unwrap_or(s.len());
                (s[..e].to_string(), v.len() - s.len() + e + 1)
            } else {
                let e = v.find([',', '}']).unwrap_or(v.len());
                (v[..e].trim().to_string(), e)
            };
            out.insert(key.to_string(), val);
            rest = &v[used.min(v.len())..];
        } else {
            rest = &r[j + 1..];
        }
    }
    out
}

/// The constant name host/hk-fsm `fsm3-ops` generates for an action type (same rule).
fn upper_snake(name: &str) -> String {
    let mut out = String::new();
    let chars: Vec<char> = name.chars().collect();
    for (i, c) in chars.iter().enumerate() {
        if i > 0 && c.is_ascii_uppercase() && (chars[i - 1].is_ascii_lowercase() || chars[i - 1].is_ascii_digit()) {
            out.push('_');
        }
        out.push(c.to_ascii_uppercase());
    }
    out
}

fn is_sid(s: &str) -> bool {
    let Some((f, p)) = s.rsplit_once(':') else { return false };
    if p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    (f.starts_with("level") && f[5..].bytes().all(|b| b.is_ascii_digit()) && f.len() > 5)
        || (f.starts_with("sharedassets") && f.ends_with(".assets"))
        || f == "resources.assets"
}

/// Walk one JSON value, recording (key path, sid). Array indices are dropped from the
/// path. An object with an integer `game_object` and a `levelN:` source also yields
/// `levelN:<game_object>` under `<path>.game_object`.
fn walk(v: &J, path: &mut String, out: &mut BTreeSet<(String, String)>) {
    match v {
        J::String(s) if is_sid(s) => {
            out.insert((path.clone(), s.clone()));
        }
        J::Array(a) => {
            for x in a {
                walk(x, path, out);
            }
        }
        J::Object(m) => {
            if let (Some(go), Some(J::String(src))) = (m.get("game_object").and_then(J::as_i64), m.get("source")) {
                if let Some((f, _)) = src.rsplit_once(':') {
                    if f.starts_with("level") {
                        out.insert((format!("{path}.game_object"), format!("{f}:{go}")));
                    }
                }
            }
            for (k, x) in m {
                let n = path.len();
                // Numeric keys (scene ids) are data, not structure.
                let key = if k.bytes().all(|b| b.is_ascii_digit()) { "#" } else { k.as_str() };
                if !path.is_empty() {
                    path.push('.');
                }
                path.push_str(key);
                walk(x, path, out);
                path.truncate(n);
            }
        }
        _ => {}
    }
}

fn row<W: Write>(w: &mut W, cols: &[&str]) -> Res<()> {
    let line: Vec<String> = cols.iter().map(|c| c.replace(['\t', '\n'], " ")).collect();
    writeln!(w, "{}", line.join("\t"))?;
    Ok(())
}

fn create(dir: &Path, name: &str, head: &str) -> Res<std::io::BufWriter<std::fs::File>> {
    let mut f = std::io::BufWriter::new(std::fs::File::create(dir.join(name))?);
    writeln!(f, "{head}")?;
    Ok(f)
}

pub fn run(repo: &Path, rev: &str, cook: Option<&Path>, out: &Path) -> Res<()> {
    std::fs::create_dir_all(out)?;
    // Admitted scenes.
    let quality = git_show(repo, rev, "host/quality.py")?;
    let start = quality.find("SCENE_TABLE = (").ok_or("SCENE_TABLE not found")?;
    let end = quality[start..].find("\n)\n").map(|e| start + e).unwrap_or(quality.len());
    let mut f = create(out, "port_scenes.tsv", "ref\tscene_id\tscene\tfile")?;
    for line in quality[start..end].lines() {
        let p = py_pairs(line);
        if let (Some(id), Some(n), Some(file)) = (p.get("scene_id"), p.get("scene_name"), p.get("file")) {
            row(&mut f, &[rev, id, n, file])?;
        }
    }
    // PlayerData names the save stores.
    let pd = git_show(repo, rev, "game/src/player_data.rs")?;
    let mut f = create(out, "port_flags.tsv", "ref\tid\tname")?;
    if let Some(s) = pd.find("pub const NAMES") {
        let body = &pd[s..];
        let body = &body[body.find('=').unwrap_or(0)..body.find("];").unwrap_or(body.len())];
        let mut i = 0;
        for part in body.split('"').skip(1).step_by(2) {
            row(&mut f, &[rev, &i.to_string(), part])?;
            i += 1;
        }
    }
    // The compact tier's inert FSMs (host/enemy_families.json): a family placement whose FSM the port drops on purpose.
    let mut f = create(out, "port_inert.tsv", "ref\tfamily\tname_prefixes\texclude_prefixes\ton\tfsm_name")?;
    if let Ok(text) = git_show(repo, rev, "host/enemy_families.json") {
        let v: serde_json::Value = serde_json::from_str(&text)?;
        let list = |x: &serde_json::Value| x.as_array().map(|a| a.iter().filter_map(|s| s.as_str()).collect::<Vec<_>>().join("|")).unwrap_or_default();
        for fam in v["families"].as_array().into_iter().flatten() {
            for fsm in fam["fsms"].as_array().into_iter().flatten().filter(|x| x.get("inert").is_some()) {
                let name = fam["name"].as_str().unwrap_or("");
                let (pre, ex) = (list(&fam["name_prefixes"]), list(&fam["exclude_prefixes"]));
                row(&mut f, &[rev, name, &pre, &ex, fsm["on"].as_str().unwrap_or(""), fsm["name"].as_str().unwrap_or("")])?;
            }
        }
    }
    // FSM action types: census family (families.rs MAP), cooker acceptance (ops.rs ARITY
    // != 0xff), guest handlers (`<family>::CONST` references in shared/hk-sim fsm3 files).
    let fams = git_show(repo, rev, "host/hk-fsm/src/families.rs")?;
    let ops = git_show(repo, rev, "shared/hk-format/src/fsm3/ops.rs")?;
    let mut map: Vec<(String, String)> = vec![];
    if let Some(s) = fams.find("const MAP") {
        for line in fams[s..].lines().skip(1) {
            if line.trim_start().starts_with("];") {
                break;
            }
            let q: Vec<&str> = line.split('"').collect();
            if q.len() >= 4 {
                map.push((q[1].to_string(), q[3].to_string()));
            }
        }
    }
    // Family modules in ops.rs order: "/// Family N (name)." then "pub mod m {".
    let mut fam_mods: Vec<(String, String)> = vec![]; // (family string, module)
    let mut pending: Option<String> = None;
    for line in ops.lines() {
        let t = line.trim();
        if let Some(r) = t.strip_prefix("/// Family ") {
            if let (Some(a), Some(b)) = (r.find('('), r.rfind(')')) {
                pending = Some(r[a + 1..b].to_string());
            }
        } else if let Some(r) = t.strip_prefix("pub mod ") {
            if let Some(fam) = pending.take() {
                fam_mods.push((fam, r.trim_end_matches('{').trim().to_string()));
            }
        }
    }
    let arity: Vec<u32> = {
        let s = ops.find("pub static ARITY").ok_or("ARITY")?;
        let b = &ops[s..];
        let b = &b[b.find("= [").ok_or("ARITY [")? + 3..b.find("];").ok_or("ARITY ]")?];
        b.split(',').filter_map(|x| x.trim().parse().ok()).collect()
    };
    let base: Vec<u32> = {
        let s = ops.find("pub static BASE").ok_or("BASE")?;
        let b = &ops[s..];
        let b = &b[b.find("= [").ok_or("BASE [")? + 3..b.find("];").ok_or("BASE ]")?];
        b.split(',').filter_map(|x| x.trim().parse().ok()).collect()
    };
    let mut handled: BTreeMap<(String, String), BTreeSet<&str>> = BTreeMap::new();
    for file in git_ls(repo, rev, "shared/hk-sim/src")? {
        let tier = if file.contains("/fsm3b/") {
            "boss"
        } else if file.rsplit('/').next().is_some_and(|n| n.starts_with("fsm3_")) {
            "light"
        } else {
            continue;
        };
        let text = git_show(repo, rev, &file)?;
        for (_, m) in &fam_mods {
            let pat = format!("{m}::");
            let mut rest = text.as_str();
            while let Some(i) = rest.find(&pat) {
                let before_ok = i == 0 || !rest.as_bytes()[i - 1].is_ascii_alphanumeric() && rest.as_bytes()[i - 1] != b'_';
                let r = &rest[i + pat.len()..];
                let e = r.find(|c: char| !(c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')).unwrap_or(r.len());
                if before_ok && e > 0 && r.as_bytes()[0].is_ascii_uppercase() {
                    handled.entry((m.clone(), r[..e].to_string())).or_default().insert(tier);
                }
                rest = r;
            }
        }
    }
    let mut f = create(out, "port_fsm_ops.tsv", "ref\taction_type\tfamily\tcooker_accepts\tlight_tier\tboss_tier")?;
    for (fi, (fam, module)) in fam_mods.iter().enumerate() {
        let mut names: Vec<&str> = map.iter().filter(|(_, f)| f == fam).map(|(n, _)| n.as_str()).collect();
        names.sort();
        for (op, n) in names.iter().enumerate() {
            let acc = base.get(fi).and_then(|b| arity.get(*b as usize + op)).is_some_and(|a| *a != 255);
            let tiers = handled.get(&(module.clone(), upper_snake(n)));
            let has = |t: &str| tiers.is_some_and(|s| s.contains(t)) as u8;
            row(&mut f, &[rev, n, fam, &(acc as u8).to_string(), &has("light").to_string(), &has("boss").to_string()])?;
        }
    }
    // Walks: scene names in the text and file name, and region ids they assert.
    let mut f = create(out, "port_walks.tsv", "ref\twalk\tsignal\tvalue")?;
    for file in git_ls(repo, rev, "tools/walks")?.into_iter().chain(git_ls(repo, rev, "tools/tapes")?) {
        if !(file.ends_with(".walk") || file.ends_with(".pins")) {
            continue;
        }
        let text = git_show(repo, rev, &file)?;
        let mut seen = BTreeSet::new();
        for tok in text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')) {
            let scene = tok == "Tutorial_01" || tok == "Town" || tok.starts_with("Crossroads_") || tok.starts_with("Fungus1_")
                || tok.starts_with("Room_") || tok.starts_with("Fungus2_") || tok.starts_with("Ruins");
            if scene {
                seen.insert(("scene_name", tok.to_string()));
            }
        }
        for line in text.lines() {
            if let Some(i) = line.find("HK_REGION_ID") {
                let r = &line[i + 12..];
                let d: String = r.trim_start_matches(|c: char| !c.is_ascii_digit()).chars().take_while(char::is_ascii_digit).collect();
                if !d.is_empty() {
                    seen.insert(("region_id", d));
                }
            }
            let t = line.trim_start();
            if let Some(c) = t.strip_prefix("card") {
                seen.insert(("card", c.trim_start_matches([' ', '=']).trim().to_string()));
            }
            if let Some(c) = t.strip_prefix("include ") {
                seen.insert(("include", c.trim().to_string()));
            }
        }
        for tok in text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')) {
            if tok.starts_with("HK_") {
                seen.insert(("counter", tok.to_string()));
            }
        }
        for (k, v) in seen {
            row(&mut f, &[rev, &file, k, &v])?;
        }
    }
    // Cook outputs: every original id named anywhere, with its key path.
    let mut f = create(out, "port_sids.tsv", "file\tkey_path\tsid")?;
    let mut r = create(out, "port_regions.tsv", "chunk_id\tscene")?;
    let mut po = create(out, "port_objects.tsv", "scene\tlist\tsource\tgo_sid\tname\tcontroller\tmovement_supported\tfsm_ids\tlimitations")?;
    let mut seen_po = BTreeSet::new();
    if let Some(cook) = cook {
        let mut files = vec![];
        let mut stack = vec![cook.to_path_buf()];
        while let Some(d) = stack.pop() {
            for e in std::fs::read_dir(&d)?.flatten() {
                let p = e.path();
                let name = e.file_name().to_string_lossy().into_owned();
                if p.is_dir() {
                    if !matches!(name.as_str(), "dedup-cache" | "precook-logs" | "world-import" | "cook-store") {
                        stack.push(p);
                    }
                } else if name.ends_with(".json") && e.metadata().map(|m| m.len()).unwrap_or(0) < 400_000_000 {
                    files.push(p);
                }
            }
        }
        files.sort();
        for p in files {
            let rel = p.strip_prefix(cook).unwrap_or(&p).to_string_lossy().into_owned();
            let Ok(text) = std::fs::read(&p) else { continue };
            let Ok(v) = serde_json::from_slice::<J>(&text) else {
                eprintln!("skip (not JSON): {rel}");
                continue;
            };
            if rel == "selected-regions.json" {
                for reg in v.get("regions").and_then(J::as_array).into_iter().flatten() {
                    if let (Some(c), Some(s)) = (reg.get("chunk_id").and_then(J::as_i64), reg.get("scene_name").and_then(J::as_str)) {
                        row(&mut r, &[&c.to_string(), s])?;
                    }
                    // Cooked per-room objects (repeated per region: deduplicated).
                    let scene = reg.get("scene_name").and_then(J::as_str).unwrap_or("");
                    for (list, items) in reg.as_object().into_iter().flatten() {
                        for it in items.as_array().into_iter().flatten() {
                            let Some(src) = it.get("source").and_then(J::as_str) else { continue };
                            if !is_sid(src) || !seen_po.insert((scene.to_string(), list.clone(), src.to_string())) {
                                continue;
                            }
                            let file = src.rsplit_once(':').map(|x| x.0).unwrap_or("");
                            let go = match it.get("game_object") {
                                Some(J::Number(n)) => format!("{file}:{n}"),
                                Some(J::String(g)) => g.clone(),
                                _ => String::new(),
                            };
                            let mc = it.get("movement_control");
                            let kind = mc.and_then(|m| m.get("kind")).and_then(J::as_str).unwrap_or("");
                            let ms = it.get("movement_supported").map(|v| v.to_string()).unwrap_or_default();
                            let fsms: Vec<String> = it.get("fsm_ids").and_then(J::as_array).into_iter().flatten().filter_map(|x| x.as_str().map(str::to_owned)).collect();
                            let lim = it.get("limitations").and_then(J::as_array).map_or(0, Vec::len);
                            let name = it.get("name").and_then(J::as_str).unwrap_or("");
                            row(&mut po, &[scene, list, src, &go, name, kind, &ms, &fsms.join(";"), &lim.to_string()])?;
                        }
                    }
                }
            }
            let mut set = BTreeSet::new();
            walk(&v, &mut String::new(), &mut set);
            for (k, sid) in set {
                row(&mut f, &[&rel, &k, &sid])?;
            }
        }
    }
    Ok(())
}
