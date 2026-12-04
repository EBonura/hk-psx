//! The guest's link and publication, started beside the host tests before the cook, from a
//! snapshot of the last cook's data. A code change that the publisher refuses (a resident call into
//! a code module) or that no longer binds the layout profile used to fail only after the cook, the
//! after-cook tests and the guest compile; here it fails at the first phase boundary after this
//! link has run. The real guest step never waits for it: one still running then is stopped and
//! logged as abandoned, and the real build decides.
//!
//! It never decides what ships, and it never fails a build except by that refusal: any error of
//! its own is a warning and a build without it. The snapshot (`.hkpsx/prelink/tree`) is a clone of
//! the sources and of the cooked files the last prelink read, with its own build directory and
//! cargo target (`.hkpsx/prelink/target`), so nothing it writes reaches the checkout, the disc, the
//! cook store or the checkout's cargo targets. It stops the build only on a refusal whose subject
//! is code alone: a resident call into a module that the source declares, or a layout profile that
//! no longer binds, with no cooked file, generated item or computed module named. A refusal the
//! cook could change (a cross-cold edge, a section no image owns, HI16 bounds), a link overflow,
//! the module pool rule, a compile error or anything else passes, and the real guest build after
//! the cook decides. `HK_PRELINK=0` turns it off, for a stop the user knows to be wrong too.
//!
//! Every verdict, and the real guest step's outcome after it, goes to
//! `.hkpsx/prelink/history.jsonl`, so the passes the real build then refused can be counted.
//!
//! What the snapshot copies of `data/` and `.hkpsx/` is what the last passing prelink read:
//! `host/prelink_trace/sitecustomize.py` records the Python side (opens, listings, stat probes),
//! rustc's dep-info the guest crate's includes. With no list yet, or after a prelink that failed on
//! something it cannot attribute (which a missing input would look like), it copies both whole.
//!
//! A tree that has never finished a build (no `.hkpsx/build-normal.json`) has no cook to link
//! against: the prelink is skipped.
use std::collections::BTreeSet;
use std::io::Write;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Instant;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

const DIR: &str = ".hkpsx/prelink";

/// Linked into the snapshot, not copied: nothing in the guest build writes the SDK sources (its
/// cargo output goes to the prelink's own target), the interpreter or the cargo aliases.
const LINKED: &[&str] = &[".psoxide", ".venv", ".cargo"];

/// Top-level entries never copied: the git link (the snapshot must not reach the real index), the
/// build outputs and the ignored local material. A copy of one already in the snapshot is removed.
const UNCOPIED: &[&str] = &[".git", "build", "dist", "local", "reference", "captures"];

/// The cooked trees, copied by the input list.
const COOKED: &[&str] = &["data", ".hkpsx"];

/// Refusals whose subject is code the guest links. Matched in the log; the message from the match
/// to the next blank line (or the traceback that follows it) is the refusal's text.
const STOPS: &[(&str, &str)] = &[
    ("resident call(s) into a code module", "resident call into a module"),
    ("unapproved caller ", "unapproved resident caller"),
    ("unsupported resident binding", "unsupported resident binding"),
    ("the layout profile binds", "layout profile bind"),
    ("layout's recorded placement", "layout profile placement"),
];

/// Refusals that depend on which modules and scenes the cook assigns: logged, never a stop.
const COOK_MAY_CHANGE: &[(&str, &str)] = &[
    ("cross-cold dependency:", "cross-cold dependency"),
    ("allocated section omitted", "section without an owner"),
    ("HI16 target bounds", "HI16 target bounds"),
];

pub(crate) struct Prelink {
    child: Option<Child>,
    start: Instant,
    root: PathBuf,
    log: PathBuf,
    trace: PathBuf,
    verdict: Option<Verdict>,
}

struct Verdict {
    stop: bool,
    rule: String,
    detail: String,
    seconds: f64,
}

/// Where a check happens: a phase boundary, the real guest step (which abandons a prelink still
/// running), or the end of the `prelink` command (which waits for it).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum At {
    Boundary,
    GuestStep,
    Wait,
}

/// Snapshot the tree and start the guest build in it. `None` on a tree with no cook to link, with
/// `HK_PRELINK=0`, or when anything about the prelink itself fails (a warning says what).
pub(crate) fn start(root: &Path) -> Option<Prelink> {
    if std::env::var("HK_PRELINK").is_ok_and(|v| v == "0") {
        return None;
    }
    if !root.join(".hkpsx/build-normal.json").is_file() || !root.join("data/regions.rs").is_file() {
        note("skipped (no finished build to link against)");
        return None;
    }
    match try_start(root) {
        Ok(prelink) => Some(prelink),
        Err(error) => {
            note(&format!("off for this build: {error}"));
            None
        }
    }
}

fn note(text: &str) {
    println!("[t+{:7.1}s]   prelink: {text}", crate::build_clock());
}

fn try_start(root: &Path) -> Result<Prelink> {
    let start = Instant::now();
    let dir = root.join(DIR);
    let tree = dir.join("tree");
    std::fs::create_dir_all(&tree)?;
    // A prelink a killed driver left running would write the tree under this one.
    stop_leftover(&dir, &tree)?;
    let inputs = std::fs::read_to_string(dir.join("inputs.txt"))
        .ok()
        .map(|text| text.lines().map(str::to_owned).collect::<BTreeSet<_>>());
    let copied = snapshot(root, &tree, inputs.as_ref())?;
    // An empty repository of its own: the SDK's gate reads its root and the paths under it from
    // `git rev-parse --show-toplevel`, which would otherwise find the checkout around the snapshot.
    if !tree.join(".git").is_dir() {
        let status = Command::new("git").args(["init", "-q"]).current_dir(&tree).status()?;
        if !status.success() {
            return Err(format!("git init in the snapshot failed with {status}").into());
        }
    }
    for rel in LINKED {
        let link = tree.join(rel);
        if std::fs::read_link(&link).ok().as_deref() != Some(root.join(rel).as_path()) {
            remove(&link)?;
            std::os::unix::fs::symlink(root.join(rel), &link)?;
        }
    }
    // Each run its own log and trace, so nothing of an earlier run is read as this one's.
    for entry in std::fs::read_dir(&dir)?.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with("log-") || name.starts_with("trace-") || name == "log.txt" {
            remove(&entry.path())?;
        }
    }
    let run = format!("{}-{}", now(), std::process::id());
    let log = dir.join(format!("log-{run}.txt"));
    let trace = dir.join(format!("trace-{run}"));
    std::fs::create_dir_all(&trace)?;
    let out = std::fs::File::create(&log)?;
    let python_path = match std::env::var("PYTHONPATH") {
        Ok(old) if !old.is_empty() => format!("{}:{old}", tree.join("host/prelink_trace").display()),
        _ => tree.join("host/prelink_trace").display().to_string(),
    };
    let mut command = Command::new(root.join(".venv/bin/python"));
    command
        .arg(tree.join("host/build_guest.py"))
        .arg("--no-prepass")
        .current_dir(&tree)
        .env("CARGO_TARGET_DIR", dir.join("target"))
        .env("PYTHONPATH", python_path)
        .env("HK_PRELINK_TRACE", &trace)
        .env("HK_PRELINK_TREE", &tree)
        .stdin(Stdio::null())
        .stdout(out.try_clone()?)
        .stderr(out);
    let child = spawn_low(&mut command)?;
    std::fs::write(dir.join("run.pid"), child.id().to_string())?;
    note(&format!(
        "started from the last cook ({copied} files refreshed in {:.1}s), log {}",
        start.elapsed().as_secs_f64(),
        log.display()
    ));
    Ok(Prelink { child: Some(child), start, root: root.to_owned(), log, trace, verdict: None })
}

impl Prelink {
    /// At a phase boundary: an error if the prelink has finished with a stop, otherwise nothing.
    pub(crate) fn check(&mut self, at: At) -> Result<()> {
        if self.verdict.is_none() {
            let Some(child) = self.child.as_mut() else { return Ok(()) };
            let status = if at == At::Wait { child.wait().map(Some) } else { child.try_wait() };
            let status = match status {
                Ok(status) => status,
                Err(error) => {
                    note(&format!("lost ({error}); the real build decides"));
                    self.finish();
                    self.verdict = Some(self.verdict_of(false, "lost".into(), String::new()));
                    return Ok(());
                }
            };
            let Some(status) = status else {
                if at == At::GuestStep {
                    // The real guest step never waits for it. Cargo writes a unit's fingerprint
                    // only after the unit builds, so a killed build leaves the snapshot's target to
                    // finish next time, not broken.
                    self.finish();
                    let seconds = self.start.elapsed().as_secs_f64();
                    note(&format!("abandoned after {seconds:.1}s (the guest step is due)"));
                    append(&self.root, &serde_json::json!({
                        "time": now(), "verdict": "abandoned", "seconds": tenths(seconds),
                    }));
                    self.verdict = Some(self.verdict_of(false, "abandoned".into(), String::new()));
                }
                return Ok(());
            };
            self.finish();
            let verdict = self.judge(status.success());
            note(&format!(
                "{} ({}) after {:.1}s",
                if verdict.stop { "stop" } else { "pass" },
                verdict.rule,
                verdict.seconds
            ));
            append(&self.root, &serde_json::json!({
                "time": now(), "verdict": if verdict.stop { "stop" } else { "pass" }, "rule": verdict.rule,
                "seconds": tenths(verdict.seconds), "detail": verdict.detail,
            }));
            self.verdict = Some(verdict);
        }
        match &self.verdict {
            Some(v) if v.stop => Err(format!(
                "the guest link before the cook was refused ({}); the full log is {}. \
                 HK_PRELINK=0 builds without this check.\n{}",
                v.rule,
                self.log.display(),
                v.detail
            )
            .into()),
            _ => Ok(()),
        }
    }

    fn verdict_of(&self, stop: bool, rule: String, detail: String) -> Verdict {
        Verdict { stop, rule, detail, seconds: self.start.elapsed().as_secs_f64() }
    }

    /// Stop the group if it still runs and forget it.
    fn finish(&mut self) {
        stop_group(self.child.take());
        let _ = std::fs::remove_file(self.root.join(DIR).join("run.pid"));
    }

    fn judge(&self, success: bool) -> Verdict {
        let dir = self.root.join(DIR);
        let tree = dir.join("tree");
        if success {
            // What this link read becomes what the next snapshot copies.
            if let Err(error) = write_inputs(&dir, &tree, &self.trace) {
                note(&format!("input list not written ({error}); the next snapshot copies all"));
                let _ = std::fs::remove_file(dir.join("inputs.txt"));
            }
            return self.verdict_of(false, "linked and published".into(), String::new());
        }
        let log = std::fs::read_to_string(&self.log).unwrap_or_default();
        let known = Known::read(&self.root, &tree);
        let (stop, rule, detail) = classify(&log, &known);
        if rule == "failed on something else" {
            // Perhaps an input the list missed: the next snapshot copies everything again.
            let _ = std::fs::remove_file(dir.join("inputs.txt"));
        }
        self.verdict_of(stop, rule, detail)
    }
}

impl Drop for Prelink {
    /// A build that ends before the guest step leaves no guest build running behind it.
    fn drop(&mut self) {
        self.finish();
    }
}

/// `Prelink::check` when there is one.
pub(crate) fn boundary(prelink: &mut Option<Prelink>, at: At) -> Result<()> {
    prelink.as_mut().map_or(Ok(()), |p| p.check(at))
}

/// The real guest step's outcome, after the verdict it followed, for counting false passes.
pub(crate) fn record_guest(root: &Path, ok: bool) {
    append(root, &serde_json::json!({"time": now(), "guest": if ok { "ok" } else { "failed" }}));
}

fn append(root: &Path, line: &serde_json::Value) {
    let written = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(root.join(DIR).join("history.jsonl"))
        .and_then(|mut file| writeln!(file, "{line}"));
    if let Err(error) = written {
        note(&format!("history not written: {error}"));
    }
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn tenths(seconds: f64) -> f64 {
    (seconds * 10.0).round() / 10.0
}

/// What a refusal may name that makes it the cook's business rather than the code's.
struct Known {
    /// The checkout's and the snapshot's `data/`, as absolute path prefixes.
    data_dirs: Vec<String>,
    /// Every name a cooked `data/*.rs` defines.
    data_items: BTreeSet<String>,
    /// The code modules host/code_modules.py declares by name; the rest it computes from cooked
    /// tables (the enemy family and script modules), which the old data may get wrong.
    declared_modules: BTreeSet<String>,
}

impl Known {
    fn read(root: &Path, tree: &Path) -> Known {
        let mut data_items = BTreeSet::new();
        for entry in std::fs::read_dir(tree.join("data")).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.extension().is_some_and(|e| e == "rs") {
                let source = std::fs::read_to_string(&path).unwrap_or_default();
                for pair in identifiers(&source).windows(2) {
                    if ["fn", "static", "const", "struct", "enum", "mod", "type"].contains(&pair[0]) {
                        data_items.insert(pair[1].to_owned());
                    }
                }
            }
        }
        let modules = std::fs::read_to_string(tree.join("host/code_modules.py")).unwrap_or_default();
        Known {
            data_dirs: [root, tree].iter().map(|r| format!("{}/", r.join("data").display())).collect(),
            data_items,
            declared_modules: declared_modules(&modules),
        }
    }
}

/// The names of `MODULES = { 'name': ..., }` and of `MODULES['name'] = ...` in code_modules.py.
fn declared_modules(source: &str) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    let mut inside = false;
    for line in source.lines() {
        if line.starts_with("MODULES = {") {
            inside = true;
            continue;
        }
        if inside && line.starts_with('}') {
            inside = false;
        }
        let quoted = if inside {
            line.trim_start().strip_prefix('\'').filter(|_| line.contains("':"))
        } else {
            line.strip_prefix("MODULES['")
        };
        if let Some(name) = quoted.and_then(|rest| rest.split('\'').next()) {
            if !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                names.insert(name.to_owned());
            }
        }
    }
    names
}

/// A failed prelink's log: whether it stops the build, the rule, and the text that says so.
fn classify(log: &str, known: &Known) -> (bool, String, String) {
    let lines: Vec<&str> = log.lines().collect();
    let text_at = |at: usize| {
        // The message ends at a blank line or the Python traceback that follows it, whose paths
        // and names are not the refusal's subject.
        let end = lines[at + 1..]
            .iter()
            .position(|l| l.trim().is_empty() || l.starts_with("Traceback "))
            .map_or(lines.len(), |n| at + 1 + n)
            .min(at + 60);
        lines[at..end].join("\n")
    };
    for (pattern, rule) in COOK_MAY_CHANGE {
        if let Some(at) = lines.iter().position(|l| l.contains(pattern)) {
            return (false, format!("{rule}, which the cook may change"), text_at(at));
        }
    }
    for (pattern, rule) in STOPS {
        let Some(at) = lines.iter().position(|l| l.contains(pattern)) else { continue };
        let detail = text_at(at);
        if detail.split(|c: char| c.is_whitespace() || "\"'(),:".contains(c)).any(|token| {
            token.starts_with("data/") || known.data_dirs.iter().any(|dir| token.starts_with(dir.as_str()))
        }) {
            return (false, format!("{rule}, naming a cooked file"), detail);
        }
        // A refusal naming an item a cooked data/*.rs defines may be the cook's to fix, which the
        // old data cannot show: it passes.
        let words = identifiers(&detail);
        if let Some(name) = words.iter().find(|w| w.len() > 3 && known.data_items.contains(**w)) {
            return (false, format!("{rule}, naming the generated item {name}"), detail);
        }
        // `[module]` in an edge line: a module the source does not declare by name is assigned
        // from cooked tables.
        let computed = detail
            .split('[')
            .skip(1)
            .filter_map(|rest| rest.split(']').next())
            .find(|name| !known.declared_modules.contains(*name));
        if let Some(name) = computed {
            return (false, format!("{rule}, naming the cook-assigned module {name}"), detail);
        }
        return (true, (*rule).into(), detail);
    }
    // Not a refusal it can attribute to code: the last lines say what it was.
    (false, "failed on something else".into(), lines[lines.len().saturating_sub(8)..].join("\n"))
}

fn identifiers(text: &str) -> Vec<&str> {
    text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .filter(|w| w.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_'))
        .collect()
}

/// How nice the prelink runs: it takes the CPU the cook, the host tests and the other lanes leave
/// idle.
const NICENESS: libc::c_int = 15;

/// Spawn `command` in a process group of its own (so it can be stopped whole) at `NICENESS`, which
/// cargo, rustc and the publisher inherit.
fn spawn_low(command: &mut Command) -> std::io::Result<Child> {
    command.process_group(0);
    // SAFETY: getpriority(2) and setpriority(2) are async-signal-safe and touch only the child.
    unsafe {
        command.pre_exec(|| {
            // Never below the driver's own niceness: raising priority back needs root.
            let nice = libc::getpriority(libc::PRIO_PROCESS, 0).max(NICENESS);
            if libc::setpriority(libc::PRIO_PROCESS, 0, nice) != 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    command.spawn()
}

/// Stop a running prelink and everything it started (cargo, rustc, the publisher).
fn stop_group(child: Option<Child>) {
    if let Some(mut child) = child {
        if let Ok(None) = child.try_wait() {
            // SAFETY: kill(2) on the process group this driver started; no memory is shared.
            unsafe { libc::kill(-(child.id() as i32), libc::SIGTERM) };
        }
        let _ = child.wait();
    }
}

/// Stop the group of an earlier run (`run.pid`) still building this tree, after checking that the
/// pid is still that run's interpreter and not a reused one.
fn stop_leftover(dir: &Path, tree: &Path) -> Result<()> {
    let pidfile = dir.join("run.pid");
    let Ok(text) = std::fs::read_to_string(&pidfile) else { return Ok(()) };
    let pid: i32 = text.trim().parse()?;
    let command = Command::new("ps").args(["-o", "command=", "-p", &pid.to_string()]).output()?;
    let script = tree.join("host/build_guest.py");
    if pid > 1 && String::from_utf8_lossy(&command.stdout).contains(&*script.to_string_lossy()) {
        note(&format!("stopping a leftover prelink (process group {pid})"));
        // SAFETY: kill(2) on a process group whose leader runs this tree's build_guest.py.
        unsafe { libc::kill(-pid, libc::SIGTERM) };
        for _ in 0..50 {
            // SAFETY: signal 0 only asks whether the group still has a process.
            if unsafe { libc::kill(-pid, 0) } != 0 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        // SAFETY: as above; whatever ignored SIGTERM for five seconds.
        unsafe { libc::kill(-pid, libc::SIGKILL) };
    }
    std::fs::remove_file(pidfile)?;
    Ok(())
}

/// The input list for the next snapshot: the paths under `data/` and `.hkpsx/` the Python side
/// touched (`dir/` for a listed directory, which is copied whole), and the files rustc's dep-info
/// shows the guest crates read.
fn write_inputs(dir: &Path, tree: &Path, trace: &Path) -> Result<()> {
    let mut inputs = BTreeSet::new();
    let mut traced = 0;
    for entry in std::fs::read_dir(trace)?.flatten() {
        traced += 1;
        for line in std::fs::read_to_string(entry.path())?.lines() {
            inputs.insert(line.to_owned());
        }
    }
    if traced == 0 {
        return Err("no trace was recorded".into());
    }
    let mut depinfo = Vec::new();
    find_depinfo(&dir.join("target"), &mut depinfo);
    for path in depinfo {
        for token in std::fs::read_to_string(&path)?.split_whitespace() {
            if let Some(rel) = tree_relative(tree, token.trim_end_matches(':')) {
                inputs.insert(rel);
            }
        }
    }
    inputs.retain(|rel| COOKED.iter().any(|top| rel.starts_with(&format!("{top}/"))));
    inputs.retain(|rel| !rel.starts_with(&format!("{DIR}/")));
    let text: String = inputs.iter().map(|rel| format!("{rel}\n")).collect();
    std::fs::write(dir.join("inputs.txt"), text)?;
    Ok(())
}

/// A dep-info path as a path under `tree`, its `..` resolved (hk-sim includes
/// `src/../../../data/x.rs`); relative ones are relative to the tree.
fn tree_relative(tree: &Path, token: &str) -> Option<String> {
    let mut parts: Vec<&str> = Vec::new();
    let joined = tree.join(token);
    for part in joined.to_str()?.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            part => parts.push(part),
        }
    }
    let path = format!("/{}", parts.join("/"));
    path.strip_prefix(&format!("{}/", tree.display())).map(str::to_owned)
}

/// Every `.d` dep-info file of the guest builds under the prelink's cargo target.
fn find_depinfo(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if entry.file_type().is_ok_and(|t| t.is_dir()) {
            if entry.file_name() != "incremental" && entry.file_name() != "build" {
                find_depinfo(&path, out);
            }
        } else if path.extension().is_some_and(|e| e == "d") {
            out.push(path);
        }
    }
}

/// Bring `tree` in line with `root`: every top-level entry but the linked, uncopied and build
/// ones, a removed one removed; `data/` and `.hkpsx/` whole, or only `inputs` of them when there
/// is a list. Returns how many files it cloned.
fn snapshot(root: &Path, tree: &Path, inputs: Option<&BTreeSet<String>>) -> Result<usize> {
    let mut copied = 0;
    let mut seen = BTreeSet::new();
    for entry in std::fs::read_dir(root)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if LINKED.contains(&name.as_str()) || UNCOPIED.contains(&name.as_str()) {
            continue;
        }
        seen.insert(name.clone());
        match inputs {
            Some(inputs) if COOKED.contains(&name.as_str()) => {
                copied += sync_listed(root, tree, &name, inputs)?;
            }
            _ => copied += sync(&entry.path(), &tree.join(&name), &name)?,
        }
    }
    for entry in std::fs::read_dir(tree)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        // The snapshot's own build output and git repository stay; a copied `.git` link or a
        // removed entry goes.
        let own = name == "build" || (name == ".git" && entry.file_type()?.is_dir());
        if !seen.contains(&name) && !LINKED.contains(&name.as_str()) && !own {
            remove(&entry.path())?;
        }
    }
    Ok(copied)
}

/// Sync only the listed paths under `top` (`dir/` entries whole) and remove everything else there.
fn sync_listed(root: &Path, tree: &Path, top: &str, inputs: &BTreeSet<String>) -> Result<usize> {
    let mut copied = 0;
    let mine: Vec<&String> = inputs.iter().filter(|rel| rel.starts_with(&format!("{top}/"))).collect();
    for rel in &mine {
        let rel = rel.trim_end_matches('/');
        let dst = tree.join(rel);
        if let Some(parent) = dst.parent() {
            if !std::fs::symlink_metadata(parent).is_ok_and(|m| m.is_dir()) {
                remove(parent)?;
                std::fs::create_dir_all(parent)?;
            }
        }
        copied += sync(&root.join(rel), &dst, rel)?;
    }
    let covered = |rel: &str| {
        mine.iter().any(|item| {
            let item = item.trim_end_matches('/');
            rel == item || rel.starts_with(&format!("{item}/")) || item.starts_with(&format!("{rel}/"))
        })
    };
    prune(&tree.join(top), top, &covered)?;
    Ok(copied)
}

/// Remove what `covered` does not keep under `dst`, descending into the directories it keeps.
fn prune(dst: &Path, rel: &str, covered: &dyn Fn(&str) -> bool) -> Result<()> {
    for entry in std::fs::read_dir(dst).into_iter().flatten().flatten() {
        let child = format!("{rel}/{}", entry.file_name().to_string_lossy());
        if !covered(&child) {
            remove(&entry.path())?;
        } else if entry.file_type()?.is_dir() {
            prune(&entry.path(), &child, covered)?;
        }
    }
    Ok(())
}

/// Never copied: cargo target directories (cargo marks each with CACHEDIR.TAG), Python caches, and
/// the prelink's own state and the cook memo under `.hkpsx/`.
fn skipped(src: &Path, rel: &str) -> bool {
    rel == DIR
        || rel == ".hkpsx/cook-memo"
        || src.file_name().is_some_and(|n| n == "__pycache__")
        || src.join("CACHEDIR.TAG").is_file()
}

/// Make `dst` a copy of `src` by APFS clone, touching only what changed (size or modification
/// time): cargo's freshness reads modification times, so an unchanged file keeps its own and the
/// snapshot's guest target stays warm. Returns how many files it cloned.
fn sync(src: &Path, dst: &Path, rel: &str) -> Result<usize> {
    let meta = match std::fs::symlink_metadata(src) {
        Ok(meta) => meta,
        Err(_) => {
            remove(dst)?;
            return Ok(0);
        }
    };
    if meta.file_type().is_symlink() {
        let target = std::fs::read_link(src)?;
        if std::fs::read_link(dst).ok() != Some(target.clone()) {
            remove(dst)?;
            std::os::unix::fs::symlink(target, dst)?;
        }
        return Ok(0);
    }
    if meta.is_dir() {
        if !std::fs::symlink_metadata(dst).is_ok_and(|m| m.is_dir()) {
            remove(dst)?;
            std::fs::create_dir_all(dst)?;
        }
        let mut copied = 0;
        let mut seen = BTreeSet::new();
        for entry in std::fs::read_dir(src)? {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().into_owned();
            let child = format!("{rel}/{name}");
            if skipped(&entry.path(), &child) {
                continue;
            }
            copied += sync(&entry.path(), &dst.join(&name), &child)?;
            seen.insert(name);
        }
        for entry in std::fs::read_dir(dst)? {
            let entry = entry?;
            if !seen.contains(&*entry.file_name().to_string_lossy()) {
                remove(&entry.path())?;
            }
        }
        return Ok(copied);
    }
    if let Ok(have) = std::fs::symlink_metadata(dst) {
        if have.is_file() && have.len() == meta.len() && have.modified()? == meta.modified()? {
            return Ok(0);
        }
        remove(dst)?;
    }
    crate::cook_store::clone_file(src, dst)?;
    // clonefile keeps the source's times; a fallback copy does not.
    if std::fs::metadata(dst)?.modified()? != meta.modified()? {
        std::fs::File::options().write(true).open(dst)?.set_modified(meta.modified()?)?;
    }
    Ok(1)
}

fn remove(path: &Path) -> Result<()> {
    match std::fs::symlink_metadata(path) {
        Ok(m) if m.is_dir() => std::fs::remove_dir_all(path)?,
        Ok(_) => std::fs::remove_file(path)?,
        Err(_) => {}
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known() -> Known {
        Known {
            data_dirs: vec!["/work/hk/data/".into()],
            data_items: ["SCENE_ARENA_BYTES", "hornet_art"].iter().map(|s| s.to_string()).collect(),
            declared_modules: ["dialogue", "toll"].iter().map(|s| s.to_string()).collect(),
        }
    }

    const EDGE: &str = "Error: 1 resident call(s) into a code module that host/module_edges.json does not \
                        approve:\n  hk_psx::render::draw -> [MODULE] hk_psx::dialogue::tick\n\
                        A resident function traps\nTraceback (most recent call last):\n  hornet_art";

    #[test]
    fn a_resident_call_into_a_declared_module_stops() {
        let (stop, rule, detail) = classify(&EDGE.replace("MODULE", "dialogue"), &known());
        assert!(stop, "{rule}");
        assert!(detail.contains("render::draw") && !detail.contains("Traceback"));
    }

    #[test]
    fn a_resident_call_into_a_computed_module_passes() {
        let (stop, rule, _) = classify(&EDGE.replace("MODULE", "family_husk"), &known());
        assert!(!stop && rule.contains("family_husk"), "{rule}");
    }

    #[test]
    fn overflow_pool_cook_dependent_and_other_failures_pass() {
        for log in [
            "rust-lld: error: section '.bss' will not fit in region 'IMAGE': overflowed by 4 bytes",
            "Error: whole room plus carried package exceeds fixed pool: 9 of 8",
            "error[E0425]: cannot find value `X` in this scope",
            "cross-cold dependency: f in .mod_toll reaches g of module dialogue",
            "allocated section omitted from resident/cold ownership: .text.x",
        ] {
            assert!(!classify(log, &known()).0, "{log}");
        }
    }

    #[test]
    fn a_refusal_naming_generated_data_passes() {
        let edge = EDGE.replace("MODULE", "dialogue");
        let item = edge.replace("render::draw", "render::SCENE_ARENA_BYTES");
        assert!(!classify(&item, &known()).0);
        assert!(!classify(&edge.replace("render::draw", "data/modules.rs"), &known()).0);
        assert!(!classify(&edge.replace("render::draw", "/work/hk/data/x.rs"), &known()).0);
        // Not the checkout's data/: a path that merely contains it is still code.
        assert!(classify(&edge.replace("render::draw", "/work/hk/game/data/x.rs"), &known()).0);
    }

    #[test]
    fn dep_info_paths_resolve_into_the_tree() {
        let tree = Path::new("/w/tree");
        let up = "/w/tree/shared/hk-sim/src/../../../data/crawler_fsm3.rs";
        assert_eq!(tree_relative(tree, up).as_deref(), Some("data/crawler_fsm3.rs"));
        assert_eq!(tree_relative(tree, "game/../data/a.rs").as_deref(), Some("data/a.rs"));
        assert_eq!(tree_relative(tree, "/elsewhere/data/a.rs"), None);
    }

    #[test]
    fn declared_modules_are_the_literal_names() {
        let source = "MODULES = {\n    'toll': ('*a*',),\n    # 'commented': x\n    'dialogue': (\n}\n\
                      MODULES['bank_reader'] = ('*b*',)\nfor name in x:\n    MODULES[name] = ()\n";
        let names: Vec<String> = declared_modules(source).into_iter().collect();
        assert_eq!(names, ["bank_reader", "dialogue", "toll"]);
    }

    #[test]
    fn a_prelink_still_running_when_the_guest_step_is_due_is_abandoned() {
        let root = temp("abandon");
        std::fs::create_dir_all(root.join(DIR)).unwrap();
        let child = spawn_low(Command::new("sh").args(["-c", "sleep 30 & wait"])).unwrap();
        let group = child.id() as i32;
        // SAFETY: getpriority(2) reads the child's nice value.
        let nice = unsafe { libc::getpriority(libc::PRIO_PROCESS, group as libc::id_t) };
        assert!(nice >= NICENESS, "the prelink runs niced");
        let mut prelink = Prelink {
            child: Some(child),
            start: Instant::now(),
            root: root.clone(),
            log: root.join("log"),
            trace: root.join("trace"),
            verdict: None,
        };
        let start = Instant::now();
        prelink.check(At::Boundary).unwrap();
        assert!(prelink.verdict.is_none(), "a boundary never waits");
        prelink.check(At::GuestStep).unwrap();
        assert!(start.elapsed().as_secs() < 5, "the guest step did not wait");
        assert!(group_gone(group), "the whole group is gone, the sleep included");
        let history = std::fs::read_to_string(root.join(DIR).join("history.jsonl")).unwrap();
        assert!(history.contains("\"verdict\":\"abandoned\""), "{history}");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_leftover_prelink_of_the_tree_is_stopped() {
        let root = temp("leftover");
        let tree = root.join("tree");
        std::fs::create_dir_all(tree.join("host")).unwrap();
        let script = tree.join("host/build_guest.py");
        std::fs::write(&script, "import time\ntime.sleep(30)\n").unwrap();
        let child = spawn_low(Command::new("python3").arg(&script)).unwrap();
        let group = child.id() as i32;
        std::fs::write(root.join("run.pid"), group.to_string()).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(300));
        stop_leftover(&root, &tree).unwrap();
        let mut child = child;
        let _ = child.wait();
        assert!(group_gone(group));
        assert!(!root.join("run.pid").exists());
        // A pid that is not this tree's prelink is left alone.
        std::fs::write(root.join("run.pid"), std::process::id().to_string()).unwrap();
        stop_leftover(&root, &tree).unwrap();
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Whether the group has no process left within two seconds (the signal reaches a grandchild
    /// a moment after its parent has been reaped).
    fn group_gone(group: i32) -> bool {
        (0..40).any(|_| {
            // SAFETY: signal 0 only asks whether the group still has a process.
            let gone = unsafe { libc::kill(-group, 0) } != 0;
            if !gone {
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            gone
        })
    }

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("hk-prelink-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    #[test]
    fn snapshot_follows_the_checkout() {
        let base = temp("sync");
        let (root, tree) = (base.join("root"), base.join("tree"));
        write(&root.join("Cargo.toml"), "a");
        write(&root.join("old.toml"), "gone soon");
        write(&root.join("game/src/main.rs"), "fn main() {}");
        write(&root.join("game/target/CACHEDIR.TAG"), "cargo");
        write(&root.join("game/target/x.o"), "obj");
        write(&root.join("tools/target/notes.txt"), "a plain directory named target");
        write(&root.join(".git"), "gitdir: /elsewhere");
        write(&root.join("build/hk.exe"), "output");
        write(&root.join("data/regions.rs"), "r");
        std::os::unix::fs::symlink("main.rs", root.join("game/src/link")).unwrap();
        std::fs::create_dir_all(&tree).unwrap();
        snapshot(&root, &tree, None).unwrap();
        let old = std::fs::metadata(root.join("game/src/main.rs")).unwrap().modified().unwrap();
        assert_eq!(std::fs::metadata(tree.join("game/src/main.rs")).unwrap().modified().unwrap(), old);
        assert!(!tree.join("game/target").exists(), "a cargo target is not copied");
        assert!(tree.join("tools/target/notes.txt").is_file(), "only cargo targets are skipped");
        assert!(!tree.join(".git").exists() && !tree.join("build").exists());
        assert_eq!(std::fs::read_link(tree.join("game/src/link")).unwrap(), Path::new("main.rs"));
        write(&tree.join("build/out.bin"), "the snapshot's own output");

        std::fs::remove_file(root.join("old.toml")).unwrap();
        std::fs::remove_file(root.join("game/src/link")).unwrap();
        write(&root.join("game/src/link"), "now a file");
        write(&root.join("newdir/x.txt"), "new");
        std::fs::remove_dir_all(root.join("tools")).unwrap();
        let copied = snapshot(&root, &tree, None).unwrap();
        assert_eq!(copied, 2, "only the new files are cloned");
        assert!(!tree.join("old.toml").exists(), "a deleted top-level file goes");
        assert!(!tree.join("tools").exists(), "a deleted directory goes");
        assert!(tree.join("newdir/x.txt").is_file(), "a new top-level directory comes");
        assert_eq!(std::fs::read_to_string(tree.join("game/src/link")).unwrap(), "now a file");
        assert!(tree.join("build/out.bin").is_file(), "the snapshot's build output stays");
        std::fs::create_dir_all(tree.join(".git")).unwrap();
        snapshot(&root, &tree, None).unwrap();
        assert!(tree.join(".git").is_dir(), "the snapshot's own repository stays");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_listed_snapshot_copies_and_keeps_only_the_inputs() {
        let base = temp("listed");
        let (root, tree) = (base.join("root"), base.join("tree"));
        for rel in ["data/a.rs", "data/b.hk", "data/bank/x/package.bin", "data/bank/y/package.bin", ".hkpsx/p.json"] {
            write(&root.join(rel), rel);
        }
        std::fs::create_dir_all(&tree).unwrap();
        snapshot(&root, &tree, None).unwrap();
        let inputs: BTreeSet<String> =
            ["data/a.rs", "data/bank/", ".hkpsx/p.json", "data/missing.rs"].iter().map(|s| s.to_string()).collect();
        write(&root.join("data/bank/z/package.bin"), "new in a listed directory");
        snapshot(&root, &tree, Some(&inputs)).unwrap();
        assert!(tree.join("data/a.rs").is_file() && tree.join(".hkpsx/p.json").is_file());
        assert!(!tree.join("data/b.hk").exists(), "an unread file is pruned");
        assert!(tree.join("data/bank/z/package.bin").is_file(), "a listed directory is copied whole");
        assert!(!tree.join("data/missing.rs").exists());
        let _ = std::fs::remove_dir_all(&base);
    }
}
