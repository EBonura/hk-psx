//! Per-step cache of the asset stage's Python steps.
//!
//! The whole-stage asset cache (`assets_cached` in main.rs) reruns every step when any cooker file
//! changes. Most steps read a small part of what changed, so each Python step now keeps a receipt
//! of what it read and wrote the last time it ran (`.hkpsx/step-cache/<step>.json`), traced from
//! inside every Python process of the step by `host/step_trace/sitecustomize.py`:
//!
//! - its inputs: every file it read that no process of the step had written first, with the
//!   sha256 it had before the step ran (so read-modify-write files such as data/regions.json are
//!   keyed on the version the step was given), the repository modules it imported, the
//!   directories it listed and the files whose existence or size it checked;
//! - its outputs: the final bytes of every file it wrote or removed, kept content-addressed in
//!   `.hkpsx/step-cache/objects` (APFS clones, so they cost no blocks while the live file is
//!   unchanged);
//! - a context key: the interpreter, the locked packages, the retail data directory (hashed whole
//!   by the driver before the region cook) and every `HK_`/`PSOXIDE_`/`DOTNET_` and cargo variable,
//!   except the memo and worker-count settings, which never change an answer.
//!
//! A step whose context, arguments and every recorded input still match is not run: each of its
//! outputs whose bytes differ from the recorded ones is restored from the objects. Anything the
//! trace cannot account for (a subprocess other than a traced Python child, `openssl enc` on its
//! stdin or a `cargo run` whose sources cargo's dep-info lists; a write outside the checkout and
//! the temp folders; a worker that died before writing its trace; two processes of one step that
//! disagree about a file, or one reading what another wrote) leaves no receipt, so the step runs
//! every time. When unsure the cache keys wider or not at all.

use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

const FORMAT: &str = "hk-step-cache-v1";

/// Environment variables that never change what a step writes: where the memos live and whether
/// they are verified, how many workers run, and this cache's own tracing variables.
const NEUTRAL_VARIABLES: &[&str] = &[
    "HK_COOK_MEMO",
    "HK_COOK_MEMO_VERIFY",
    "HK_QUANTIZE_MEMO",
    "HK_QUANTIZE_MEMO_VERIFY",
    "HK_COOK_JOBS",
    "HK_COOK_STORE",
    "HK_STEP_TRACE",
    "HK_STEP_SOURCE",
    "HK_STEP_IGNORE",
    "HK_STEP_CACHE",
];

/// What every step's receipt is bound to besides its own inputs.
pub struct Context {
    root: PathBuf,
    dir: PathBuf,
    source: PathBuf,
    ignore: PathBuf,
    key: String,
    /// `HK_STEP_CACHE=off`: run and trace nothing, as before this cache.
    enabled: bool,
}

fn hex(digest: impl AsRef<[u8]>) -> String {
    digest.as_ref().iter().map(|b| format!("{b:02x}")).collect()
}

fn sha256_file(path: &Path) -> std::io::Result<String> {
    let mut hasher = Sha256::new();
    let mut file = std::fs::File::open(path)?;
    std::io::copy(&mut file, &mut hasher)?;
    Ok(hex(hasher.finalize()))
}

/// The state the trace records for a file it read: its sha256, or `absent`, `dir`, `unreadable`.
fn read_state(path: &Path) -> String {
    match std::fs::metadata(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => "absent".into(),
        Err(error) if error.raw_os_error() == Some(libc::ENOTDIR) => "absent".into(),
        Err(_) => "unreadable".into(),
        Ok(meta) if meta.is_dir() => "dir".into(),
        Ok(_) => match sha256_file(path) {
            Ok(sha) => sha,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => "absent".into(),
            Err(_) => "unreadable".into(),
        },
    }
}

/// The digest of the top-level members `keys` of the JSON object in `path` (`\0names`: its member
/// names), from their raw text, or `None` when the file is not a JSON object.
fn json_digest(path: &Path, keys: &[String]) -> Option<String> {
    let text = std::fs::read(path).ok()?;
    let members: BTreeMap<String, &serde_json::value::RawValue> = serde_json::from_slice(&text).ok()?;
    let mut hasher = Sha256::new();
    for key in keys {
        hasher.update(key.as_bytes());
        hasher.update(b"\0");
        if key == "\0names" {
            for name in members.keys() {
                hasher.update(name.as_bytes());
                hasher.update(b"\n");
            }
        } else {
            match members.get(key) {
                Some(raw) => hasher.update(raw.get().as_bytes()),
                None => hasher.update(b"\0absent"),
            }
        }
        hasher.update(b"\0");
    }
    Some(hex(hasher.finalize()))
}

/// The state the trace records for a stat probe: `absent`, `dir`, `file:<size>` or `other`.
fn probe_state(path: &Path) -> String {
    match std::fs::metadata(path) {
        Err(_) => "absent".into(),
        Ok(meta) if meta.is_dir() => "dir".into(),
        Ok(meta) if meta.is_file() => format!("file:{}", meta.len()),
        Ok(_) => "other".into(),
    }
}

/// The state the trace records for a listing: the sha256 of its sorted `name\0kind` lines.
fn list_state(path: &Path) -> String {
    let Ok(entries) = std::fs::read_dir(path) else {
        return "absent".into();
    };
    let mut lines = Vec::new();
    for entry in entries.flatten() {
        let kind = match entry.file_type() {
            Ok(t) if t.is_symlink() => 'l',
            Ok(t) if t.is_dir() => 'd',
            Ok(t) if t.is_file() => 'f',
            _ => 'o',
        };
        lines.push(format!("{}\0{kind}", entry.file_name().to_string_lossy()));
    }
    lines.sort();
    hex(Sha256::digest(lines.join("\n").as_bytes()))
}

impl Context {
    /// The context for this build: `source` is the retail data directory and `source_sha256` the
    /// hash of its whole-content manifest (`.hkpsx/regions-source-inputs.json`).
    pub fn new(root: &Path, source: &Path, source_sha256: &str, memo: &Path) -> Result<Context> {
        let mut hasher = Sha256::new();
        hasher.update(FORMAT.as_bytes());
        hasher.update(source_sha256.as_bytes());
        for file in [".venv/pyvenv.cfg", "host/requirements.lock"] {
            hasher.update(file.as_bytes());
            hasher.update(read_state(&root.join(file)).as_bytes());
        }
        let mut variables: Vec<(String, String)> = std::env::vars()
            .filter(|(name, _)| {
                (name.starts_with("HK_")
                    || name.starts_with("PSOXIDE_")
                    || name.starts_with("DOTNET_")
                    || name.starts_with("CARGO_")
                    || name.starts_with("RUST"))
                    && !NEUTRAL_VARIABLES.contains(&name.as_str())
            })
            .collect();
        variables.sort();
        for (name, value) in variables {
            hasher.update(format!("\n{name}={value}").as_bytes());
        }
        let enabled = std::env::var("HK_STEP_CACHE").map_or(true, |v| v != "off");
        Ok(Context {
            root: root.to_path_buf(),
            dir: root.join(".hkpsx/step-cache"),
            source: source.canonicalize()?,
            ignore: memo.to_path_buf(),
            key: hex(hasher.finalize()),
            enabled,
        })
    }

    fn receipt_path(&self, step: &str) -> PathBuf {
        self.dir.join(format!("{step}.json"))
    }

    fn object(&self, sha: &str) -> PathBuf {
        self.dir.join("objects").join(&sha[..2]).join(sha)
    }

    /// A path as the receipt records it: relative inside the checkout, absolute outside.
    fn key_path(&self, path: &str) -> String {
        match Path::new(path).strip_prefix(&self.root) {
            Ok(rel) => rel.to_string_lossy().into_owned(),
            Err(_) => path.to_string(),
        }
    }

    fn full_path(&self, key: &str) -> PathBuf {
        if Path::new(key).is_absolute() {
            PathBuf::from(key)
        } else {
            self.root.join(key)
        }
    }

    /// Why the receipt of `step` does not vouch for a run with `argv` now, or `None` when it does.
    fn stale_reason(&self, receipt: &Value, argv: &[String]) -> Option<String> {
        if receipt["format"].as_str() != Some(FORMAT) {
            return Some("no receipt in this format".into());
        }
        if receipt["context"].as_str() != Some(self.key.as_str()) {
            return Some("interpreter, packages, retail source or environment changed".into());
        }
        if receipt["argv"] != json!(argv) {
            return Some("arguments changed".into());
        }
        let checks: [(&str, fn(&Path) -> String); 3] =
            [("inputs", read_state), ("probes", probe_state), ("lists", list_state)];
        for (table, state) in checks {
            let Some(entries) = receipt[table].as_object() else {
                return Some(format!("receipt has no {table}"));
            };
            for (path, recorded) in entries {
                if recorded.as_str() != Some(state(&self.full_path(path)).as_str()) {
                    return Some(format!("{path} changed"));
                }
            }
        }
        for (path, record) in receipt["json_inputs"].as_object().into_iter().flatten() {
            let keys: Vec<String> = record["keys"].as_array().into_iter().flatten()
                .filter_map(Value::as_str).map(str::to_string).collect();
            if json_digest(&self.full_path(path), &keys).as_deref() != record["digest"].as_str() {
                return Some(format!("{path} changed in the members the step read"));
            }
        }
        let Some(outputs) = receipt["outputs"].as_object() else {
            return Some("receipt has no outputs".into());
        };
        for (path, sha) in outputs {
            let sha = sha.as_str().unwrap_or("absent");
            if sha != "absent" && !self.object(sha).is_file() {
                return Some(format!("the kept bytes of {path} are gone"));
            }
        }
        None
    }

    /// Make every recorded output what the step left it; returns how many files changed.
    fn restore(&self, receipt: &Value) -> Result<usize> {
        let mut changed = 0;
        for (path, sha) in receipt["outputs"].as_object().into_iter().flatten() {
            let full = self.full_path(path);
            let sha = sha.as_str().unwrap_or("absent");
            if read_state(&full) == sha {
                continue;
            }
            changed += 1;
            if sha == "absent" {
                if full.is_dir() {
                    return Err(format!("step cache: {path} should be absent but is a directory").into());
                }
                std::fs::remove_file(&full)?;
                continue;
            }
            let object = self.object(sha);
            let mode = std::fs::metadata(&object)?.permissions().mode() & 0o7777;
            crate::cook_store::place_clone(&object, &full, mode | 0o200)?;
        }
        for (dir, files) in receipt["exact_dirs"].as_object().into_iter().flatten() {
            let keep: BTreeSet<&str> = files.as_array().into_iter().flatten().filter_map(Value::as_str).collect();
            let mut present = Vec::new();
            collect(&self.full_path(dir), &mut present)?;
            for file in present {
                let key = self.key_path(&file.to_string_lossy());
                if !keep.contains(key.as_str()) {
                    std::fs::remove_file(&file)?;
                    changed += 1;
                }
            }
        }
        Ok(changed)
    }

    /// Run `step` (the venv Python with `argv`) unless its receipt vouches for it; `run` runs it
    /// with the extra environment given.
    pub fn step(
        &self,
        step: &str,
        argv: &[String],
        run: impl Fn(&[(String, String)]) -> Result<()>,
    ) -> Result<()> {
        if !self.enabled {
            return run(&[]);
        }
        let receipt_path = self.receipt_path(step);
        let reason = match std::fs::read(&receipt_path).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()) {
            Some(receipt) => match self.stale_reason(&receipt, argv) {
                None => {
                    let changed = self.restore(&receipt)?;
                    let outputs = receipt["outputs"].as_object().map_or(0, Map::len);
                    println!("  step cache hit: {step} ({changed} of {outputs} outputs restored)");
                    return Ok(());
                }
                Some(reason) => reason,
            },
            None => "no receipt".into(),
        };
        println!("  step cache miss: {step}: {reason}");
        // A step that fails or is interrupted must not leave the old receipt behind.
        match std::fs::remove_file(&receipt_path) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(error.into()),
            _ => {}
        }
        let trace = self.dir.join("trace").join(step);
        if trace.exists() {
            std::fs::remove_dir_all(&trace)?;
        }
        std::fs::create_dir_all(&trace)?;
        let python_path = match std::env::var("PYTHONPATH") {
            Ok(old) if !old.is_empty() => format!("{}:{old}", self.root.join("host/step_trace").display()),
            _ => self.root.join("host/step_trace").display().to_string(),
        };
        let env = vec![
            ("PYTHONPATH".to_string(), python_path),
            ("HK_STEP_TRACE".to_string(), trace.display().to_string()),
            ("HK_STEP_SOURCE".to_string(), self.source.display().to_string()),
            ("HK_STEP_IGNORE".to_string(), self.ignore.display().to_string()),
        ];
        // A rerun after a crash (run_python retries SIGSEGV) must not merge the dead attempt's trace.
        run(&env)?;
        match self.receipt(&trace, argv) {
            Ok(receipt) => {
                std::fs::write(&receipt_path, serde_json::to_vec_pretty(&receipt)?)?;
            }
            Err(why) => println!("  step cache: {step} keeps no receipt: {why}"),
        }
        std::fs::remove_dir_all(&trace)?;
        Ok(())
    }

    /// Merge the per-process traces in `trace` into a receipt, or say why none can be kept.
    fn receipt(&self, trace: &Path, argv: &[String]) -> std::result::Result<Value, String> {
        let mut records = Vec::new();
        let mut started = 0;
        for entry in std::fs::read_dir(trace).map_err(|e| e.to_string())? {
            let path = entry.map_err(|e| e.to_string())?.path();
            match path.extension().and_then(|e| e.to_str()) {
                Some("start") => {
                    started += 1;
                    let done = path.with_extension("json");
                    let bytes = std::fs::read(&done)
                        .map_err(|_| format!("process {} left no trace (died?)", path.display()))?;
                    records.push(serde_json::from_slice::<Value>(&bytes).map_err(|e| e.to_string())?);
                }
                _ => {}
            }
        }
        if started == 0 {
            return Err("no process traced (PYTHONPATH not honoured?)".into());
        }
        let strings = |v: &Value| -> Vec<String> {
            v.as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect()
        };
        let root = self.root.to_string_lossy().to_string() + "/";
        let temp_roots = ["/tmp/", "/private/tmp/", "/var/folders/", "/private/var/folders/"];
        // Which process wrote what.
        let mut writer: BTreeMap<String, Vec<i64>> = BTreeMap::new();
        for record in &records {
            let pid = record["pid"].as_i64().unwrap_or(-1);
            if let Some(reason) = record["unskippable"].as_array().and_then(|a| a.first()) {
                return Err(format!("unaccounted: {}", reason.as_str().unwrap_or("?")));
            }
            for path in strings(&record["writes"]) {
                if !path.starts_with(&root) && !temp_roots.iter().any(|t| path.starts_with(t)) {
                    return Err(format!("writes outside the checkout: {path}"));
                }
                writer.entry(path).or_default().push(pid);
            }
        }
        let mut inputs: BTreeMap<String, String> = BTreeMap::new();
        let mut probes: BTreeMap<String, String> = BTreeMap::new();
        let mut lists: BTreeMap<String, String> = BTreeMap::new();
        let mut outputs: BTreeSet<String> = BTreeSet::new();
        let mut exact_dirs: BTreeSet<String> = BTreeSet::new();
        let merge = |table: &mut BTreeMap<String, String>, path: &str, state: &str, pid: i64| {
            if let Some(writers) = writer.get(path) {
                if writers.iter().any(|w| *w != pid) {
                    return Err(format!("{path} read by one process and written by another"));
                }
            }
            match table.get(path) {
                Some(old) if old != state => Err(format!("processes saw {path} in two states")),
                _ => {
                    table.insert(path.to_string(), state.to_string());
                    Ok(())
                }
            }
        };
        // Big JSON reports a process used only member by member: (sha it read, members).
        let mut json_reads: BTreeMap<String, (String, BTreeSet<String>)> = BTreeMap::new();
        let mut whole: BTreeSet<String> = BTreeSet::new();
        for record in &records {
            let pid = record["pid"].as_i64().unwrap_or(-1);
            let projected = record["json_reads"].as_object().cloned().unwrap_or_default();
            for (path, state) in record["reads"].as_object().into_iter().flatten() {
                let state = state.as_str().unwrap_or("");
                if let Some(read) = projected.get(path) {
                    if let Some(writers) = writer.get(path.as_str()) {
                        if writers.iter().any(|w| *w != pid) {
                            return Err(format!("{path} read by one process and written by another"));
                        }
                    }
                    let entry = json_reads.entry(path.clone()).or_insert_with(|| (state.to_string(), BTreeSet::new()));
                    if entry.0 != state || read["sha"].as_str() != Some(state) {
                        return Err(format!("processes saw {path} in two states"));
                    }
                    entry.1.extend(read["keys"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_string));
                } else {
                    whole.insert(path.clone());
                    merge(&mut inputs, path, state, pid)?;
                }
            }
            for (path, state) in record["modules"].as_object().into_iter().flatten() {
                merge(&mut inputs, path, state.as_str().unwrap_or(""), pid)?;
            }
            for (path, state) in record["probes"].as_object().into_iter().flatten() {
                merge(&mut probes, path, state.as_str().unwrap_or(""), pid)?;
            }
            for (path, state) in record["lists"].as_object().into_iter().flatten() {
                merge(&mut lists, path, state.as_str().unwrap_or(""), pid)?;
            }
            for path in strings(&record["writes"]).into_iter().chain(strings(&record["removed"])) {
                if path.starts_with(&root) {
                    outputs.insert(path);
                }
            }
            for dir in strings(&record["rmtree"]) {
                if !dir.starts_with(&root) {
                    return Err(format!("removes a tree outside the checkout: {dir}"));
                }
                exact_dirs.insert(dir);
            }
            for spawn in record["spawns"].as_array().into_iter().flatten() {
                match spawn["kind"].as_str() {
                    Some("python") | Some("interpreter-query") => {}
                    Some("openssl") => {
                        let program = spawn["program"].as_str().ok_or("openssl not found on PATH")?;
                        inputs.insert(program.to_string(), read_state(Path::new(program)));
                    }
                    Some("cargo-run") => {
                        for dep in cargo_run_sources(spawn)? {
                            let state = read_state(&dep);
                            inputs.insert(dep.to_string_lossy().into_owned(), state);
                        }
                    }
                    other => return Err(format!("unknown subprocess kind {other:?}")),
                }
            }
        }
        // A report some process read whole, or that changed since it was read, is keyed whole.
        let mut json_table = Map::new();
        for (path, (sha, keys)) in json_reads {
            if whole.contains(&path) {
                if inputs.get(&path) != Some(&sha) {
                    return Err(format!("processes saw {path} in two states"));
                }
                continue;
            }
            let keys: Vec<String> = keys.into_iter().collect();
            match (read_state(Path::new(&path)) == sha).then(|| json_digest(Path::new(&path), &keys)).flatten() {
                Some(digest) => {
                    json_table.insert(self.key_path(&path), json!({"keys": keys, "digest": digest}));
                }
                None => {
                    inputs.insert(path, sha);
                }
            }
        }
        // The rest of a removed tree is whatever the step left in it.
        let mut exact = Map::new();
        for dir in &exact_dirs {
            let mut files = Vec::new();
            collect(Path::new(dir), &mut files).map_err(|e| e.to_string())?;
            let mut keys = Vec::new();
            for file in files {
                let path = file.to_string_lossy().to_string();
                keys.push(Value::String(self.key_path(&path)));
                outputs.insert(path);
            }
            exact.insert(self.key_path(dir), Value::Array(keys));
        }
        let mut output_table = Map::new();
        for path in &outputs {
            let full = Path::new(path);
            let state = read_state(full);
            if state == "dir" || state == "unreadable" {
                return Err(format!("output {path} is {state}"));
            }
            if state != "absent" {
                let object = self.object(&state);
                if !object.is_file() {
                    let mode = std::fs::metadata(full).map_err(|e| e.to_string())?.permissions().mode() & 0o7777;
                    crate::cook_store::place_clone(full, &object, mode).map_err(|e| e.to_string())?;
                }
            }
            output_table.insert(self.key_path(path), Value::String(state));
        }
        let keyed = |table: BTreeMap<String, String>| -> Map<String, Value> {
            table.into_iter().map(|(p, s)| (self.key_path(&p), Value::String(s))).collect()
        };
        Ok(json!({
            "format": FORMAT,
            "context": self.key,
            "argv": argv,
            "inputs": keyed(inputs),
            "probes": keyed(probes),
            "lists": keyed(lists),
            "json_inputs": json_table,
            "outputs": output_table,
            "exact_dirs": exact,
        }))
    }

    /// Delete kept output bytes no receipt names any more. Returns (files, bytes) removed.
    pub fn prune(&self) -> Result<(usize, u64)> {
        if !self.enabled || !self.dir.join("objects").is_dir() {
            return Ok((0, 0));
        }
        let mut live = BTreeSet::new();
        for entry in std::fs::read_dir(&self.dir)? {
            let path = entry?.path();
            if path.extension().is_some_and(|e| e == "json") {
                let receipt: Value = serde_json::from_slice(&std::fs::read(&path)?)?;
                for sha in receipt["outputs"].as_object().into_iter().flatten().filter_map(|(_, s)| s.as_str()) {
                    live.insert(sha.to_string());
                }
            }
        }
        let mut objects = Vec::new();
        collect(&self.dir.join("objects"), &mut objects)?;
        let (mut files, mut bytes) = (0, 0);
        for object in objects {
            let name = object.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            if !live.contains(&name) {
                bytes += std::fs::metadata(&object)?.len();
                std::fs::remove_file(&object)?;
                files += 1;
            }
        }
        Ok((files, bytes))
    }
}

/// Every file under `dir`, recursively; nothing when it does not exist.
fn collect(dir: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.into()),
    };
    for entry in entries {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            collect(&entry.path(), out)?;
        } else {
            out.push(entry.path());
        }
    }
    Ok(())
}

/// The files a traced `cargo run` compiled: cargo's dep-info for its target, plus the manifest,
/// the lock file and the toolchain pin, which decide how those sources are built.
fn cargo_run_sources(spawn: &Value) -> std::result::Result<Vec<PathBuf>, String> {
    let argv: Vec<&str> = spawn["argv"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    let cwd = PathBuf::from(spawn["cwd"].as_str().ok_or("cargo run without a cwd")?);
    let flag = |name: &str| argv.iter().position(|a| *a == name).and_then(|i| argv.get(i + 1)).copied();
    let end = argv.iter().position(|a| *a == "--").unwrap_or(argv.len());
    let own = &argv[..end];
    let manifest = cwd.join(flag("--manifest-path").ok_or("cargo run without --manifest-path")?);
    let package = manifest.parent().ok_or("manifest without a directory")?.to_path_buf();
    let target = match spawn["target_dir"].as_str() {
        Some(dir) if !dir.is_empty() => cwd.join(dir),
        _ => package.join("target"),
    };
    let profile = if own.contains(&"--release") { "release" } else { "debug" };
    let info = match (flag("--example"), flag("--bin")) {
        (Some(example), _) => target.join(profile).join("examples").join(format!("{example}.d")),
        (None, Some(bin)) => target.join(profile).join(format!("{bin}.d")),
        _ => return Err("cargo run of neither an example nor a named binary".into()),
    };
    let text = std::fs::read_to_string(&info).map_err(|e| format!("{}: {e}", info.display()))?;
    let deps = text.split_once(": ").ok_or("unreadable dep-info")?.1;
    let mut sources = Vec::new();
    let mut current = String::new();
    let mut chars = deps.trim_end().chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' if chars.peek() == Some(&' ') => {
                current.push(' ');
                chars.next();
            }
            ' ' | '\n' => {
                if !current.is_empty() {
                    sources.push(PathBuf::from(std::mem::take(&mut current)));
                }
            }
            _ => current.push(c),
        }
    }
    if !current.is_empty() {
        sources.push(PathBuf::from(current));
    }
    sources.push(manifest.clone());
    let mut dir = Some(package.as_path());
    while let Some(d) = dir {
        for name in ["Cargo.lock", "rust-toolchain.toml", "rust-toolchain"] {
            if d.join(name).is_file() {
                sources.push(d.join(name));
            }
        }
        dir = d.parent();
    }
    Ok(sources)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dep_info_paths_with_spaces_are_split_on_unescaped_spaces_only() {
        let dir = std::env::temp_dir().join(format!("step-cache-depinfo-{}", std::process::id()));
        let examples = dir.join("target/debug/examples");
        std::fs::create_dir_all(&examples).unwrap();
        std::fs::write(dir.join("Cargo.toml"), "").unwrap();
        std::fs::write(examples.join("check.d"), "/x/check: /a/b.rs /c\\ d/e.rs\n").unwrap();
        let spawn = json!({"argv": ["cargo", "run", "--manifest-path", dir.join("Cargo.toml"),
            "--example", "check", "--", "x"], "cwd": "/"});
        let sources = cargo_run_sources(&spawn).unwrap();
        assert_eq!(sources[0], PathBuf::from("/a/b.rs"));
        assert_eq!(sources[1], PathBuf::from("/c d/e.rs"));
        assert_eq!(sources[2], dir.join("Cargo.toml"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn states_match_what_the_python_trace_records() {
        let dir = std::env::temp_dir().join(format!("step-cache-states-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("a"), b"abc").unwrap();
        assert_eq!(
            read_state(&dir.join("a")),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(read_state(&dir.join("missing")), "absent");
        assert_eq!(read_state(&dir.join("sub")), "dir");
        assert_eq!(probe_state(&dir.join("a")), "file:3");
        // sha256("a\0f\nsub\0d")
        let expected = hex(Sha256::digest(b"a\0f\nsub\0d"));
        assert_eq!(list_state(&dir), expected);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
