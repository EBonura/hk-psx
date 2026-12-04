//! The guest's link and publication, started beside the host tests before the cook, from a
//! snapshot of the last cook's data. A code change that the publisher refuses (a resident call into
//! a code module) or that no longer binds the layout profile used to fail only after the cook, the
//! after-cook tests and the guest compile; here it fails at the first phase boundary after this
//! link has run.
//!
//! It never decides what ships, never fails a build except by that refusal, and never holds the
//! build up: any error of its own is a warning and a build without it; a snapshot not ready when
//! the cook starts, or a link still running when the guest step is due, is abandoned. The snapshot
//! (`.hkpsx/prelink/tree`) is a clone of the checkout and its last cook, with its own build
//! directory, cargo target (`.hkpsx/prelink/target`) and empty git repository, so nothing it writes
//! reaches the checkout, the disc, the cook store or the checkout's cargo targets. It runs at low
//! priority, on CPU the build leaves idle.
//!
//! It stops the build only on a refusal whose subject is code: a resident call into a module that
//! host/code_modules.py declares by name, naming no cooked file or generated item, at once; a layout
//! profile that no longer binds or places, only when the cook turns out to have changed nothing
//! (its cache records match the snapshot's), since a recooked function may be what moved. A refusal
//! the cook could change (a cross-cold edge, a section no image owns, HI16 bounds), a link
//! overflow, the module pool rule, a compile error or anything else passes, and the real guest
//! build after the cook decides. `HK_PRELINK=0` turns it off, for a stop the user knows is wrong too.
//!
//! Every verdict, and the real guest step's outcome after it, goes to
//! `.hkpsx/prelink/history.jsonl` (its last 500 lines), so the passes the real build then refused
//! can be counted. A tree that has never finished a build (no `.hkpsx/build-normal.json`) has no
//! cook to link against: the prelink is skipped.
use std::collections::BTreeSet;
use std::io::Write;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Instant;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

const DIR: &str = ".hkpsx/prelink";
const HISTORY_LINES: usize = 500;

/// Linked into the snapshot, not copied: nothing in the guest build writes the SDK sources (its
/// cargo output goes to the prelink's own target), the interpreter or the cargo aliases.
const LINKED: &[&str] = &[".psoxide", ".venv", ".cargo"];

/// Top-level entries never copied: the git link (the snapshot has a repository of its own), the
/// build outputs and the ignored local material. A copy of one already in the snapshot is removed.
const UNCOPIED: &[&str] = &[".git", "build", "dist", "local", "reference", "captures"];

/// `.hkpsx/` directories the guest build never reads: the big caches, the test and probe outputs,
/// the music, and the prelink's own state. A build that needs one fails on something else, which
/// passes.
const UNREAD: &[&str] = &[
    "prelink", "cook-memo", "step-cache", "dedup-cache", "music", "xa-music", "area-music", "opaque-tiles",
    "opaque-groups", "boss-sim", "geo-runtime-tests", "focus-audio-runtime-tests", "hud-tests", "world-tests",
    "native-route-probe", "validate", "pgo", "emulator", "psx-fx-target", "xa-encoder",
];

/// The cook's own records of what it made: identical bytes before and after the cook mean the
/// outputs the snapshot holds are the ones this build links.
const COOK_RECORDS: &[&str] =
    &[".hkpsx/regions-cook-cache.json", ".hkpsx/assets-cache.json", ".hkpsx/menu-cache.json"];

/// Refusals whose subject is code alone. Matched in the log; the message from the match to the
/// next blank line (or the traceback that follows it) is the refusal's text.
const STOPS: &[(&str, &str)] = &[
    ("resident call(s) into a code module", "resident call into a module"),
    ("unapproved caller ", "unapproved resident caller"),
    ("unsupported resident binding", "unsupported resident binding"),
];

/// Layout profile refusals: code, unless the cook changed a function the profile measured.
const STOPS_IF_COOK_UNCHANGED: &[(&str, &str)] = &[
    ("the layout profile binds", "layout profile bind"),
    ("layout's recorded placement", "layout profile placement"),
];

/// Refusals that depend on which modules and scenes the cook assigns: logged, never a stop.
const COOK_MAY_CHANGE: &[(&str, &str)] = &[
    ("cross-cold dependency:", "cross-cold dependency"),
    ("allocated section omitted", "section without an owner"),
    ("HI16 target bounds", "HI16 target bounds"),
];

/// What a finished prelink says about the build.
#[derive(Debug, PartialEq, Eq)]
enum Outcome {
    Pass,
    Stop,
    /// A stop that holds only if the cook changed nothing; held until that is known.
    StopIfCookUnchanged,
}

struct Verdict {
    outcome: Outcome,
    rule: String,
    detail: String,
}

/// The background half: preparing the snapshot, running the link, or given up.
enum Slot {
    Preparing,
    Running(Child),
    Failed(String),
    Abandoned,
}

pub(crate) struct Prelink {
    slot: Arc<Mutex<Slot>>,
    start: Instant,
    root: PathBuf,
    log: PathBuf,
    /// The cook records as the snapshot holds them, read by the background half.
    cook_before: Arc<Mutex<Option<String>>>,
    /// Whether the cook left its records as they were, once the cook is done.
    cook_unchanged: Option<bool>,
    verdict: Option<Verdict>,
    done: bool,
}

/// Where a check happens.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum At {
    /// Before the cook writes data: a snapshot not ready by then is abandoned.
    BeforeCook,
    /// After the cook: whether it changed anything is known from here on.
    AfterCook,
    Boundary,
    /// The real guest step: a link still running is abandoned.
    GuestStep,
    /// The end of the `prelink` command, which waits for it (and has no cook).
    Wait,
}

/// Start the snapshot and the guest build in the background. `None` on a tree with no cook to link
/// or with `HK_PRELINK=0`. `intro` is whether the real build links the intro feature (HK_INTRO).
pub(crate) fn start(root: &Path, intro: bool) -> Option<Prelink> {
    if std::env::var("HK_PRELINK").is_ok_and(|v| v == "0") {
        return None;
    }
    if !root.join(".hkpsx/build-normal.json").is_file() || !root.join("data/regions.rs").is_file() {
        note("skipped (no finished build to link against)");
        return None;
    }
    let dir = root.join(DIR);
    let run = format!("{}-{}", now(), std::process::id());
    let log = dir.join(format!("log-{run}.txt"));
    let slot = Arc::new(Mutex::new(Slot::Preparing));
    let cook_before = Arc::new(Mutex::new(None));
    let (thread_slot, thread_cook, thread_root, thread_log) =
        (slot.clone(), cook_before.clone(), root.to_owned(), log.clone());
    std::thread::spawn(move || {
        let started = Instant::now();
        let prepared = prepare(&thread_root, &thread_log, intro);
        let mut slot = thread_slot.lock().unwrap_or_else(|e| e.into_inner());
        match prepared {
            Err(error) => {
                if matches!(*slot, Slot::Preparing) {
                    *slot = Slot::Failed(error.to_string());
                }
            }
            Ok((mut command, copied, records)) => {
                // Abandoned while preparing: the link never starts.
                if !matches!(*slot, Slot::Preparing) {
                    return;
                }
                *thread_cook.lock().unwrap_or_else(|e| e.into_inner()) = records;
                match spawn_low(&mut command) {
                    Ok(child) => {
                        let _ = std::fs::write(thread_root.join(DIR).join("run.pid"), child.id().to_string());
                        note(&format!(
                            "started ({copied} files refreshed in {:.1}s), log {}",
                            started.elapsed().as_secs_f64(),
                            thread_log.display()
                        ));
                        *slot = Slot::Running(child);
                    }
                    Err(error) => *slot = Slot::Failed(error.to_string()),
                }
            }
        }
    });
    Some(Prelink {
        slot,
        start: Instant::now(),
        root: root.to_owned(),
        log,
        cook_before,
        cook_unchanged: None,
        verdict: None,
        done: false,
    })
}

fn note(text: &str) {
    println!("[t+{:7.1}s]   prelink: {text}", crate::build_clock());
}

/// The background half's work before the link: stop a leftover run, refresh the snapshot, and
/// build the command. Returns it with the number of files cloned and the snapshot's cook records.
fn prepare(root: &Path, log: &Path, intro: bool) -> Result<(Command, usize, Option<String>)> {
    let dir = root.join(DIR);
    let tree = dir.join("tree");
    std::fs::create_dir_all(&tree)?;
    // A prelink a killed driver left running would write the tree under this one.
    stop_leftover(&dir, &tree);
    let copied = snapshot(root, &tree)?;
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
    // Each run its own log, so nothing of an earlier run is read as this one's.
    for entry in std::fs::read_dir(&dir)?.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if (name.starts_with("log-") || name.starts_with("trace-") || name == "log.txt") && entry.path() != log {
            remove(&entry.path())?;
        }
    }
    let out = std::fs::File::create(log)?;
    let mut command = Command::new(root.join(".venv/bin/python"));
    command
        .arg(tree.join("host/build_guest.py"))
        .arg("--no-prepass")
        .current_dir(&tree)
        .env("CARGO_TARGET_DIR", dir.join("target"))
        .stdin(Stdio::null())
        .stdout(out.try_clone()?)
        .stderr(out);
    // The same features as the real guest build, whose HK_INTRO the intro stage sets later.
    if intro {
        command.env("HK_INTRO", "1");
    } else {
        command.env_remove("HK_INTRO");
    }
    Ok((command, copied, cook_records(&tree)))
}

/// The bytes of the cook's records under `root`, as one digest; `None` when one is missing.
fn cook_records(root: &Path) -> Option<String> {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    for rel in COOK_RECORDS {
        hasher.update(std::fs::read(root.join(rel)).ok()?);
    }
    Some(format!("{:x}", hasher.finalize()))
}

impl Prelink {
    /// At a phase boundary: an error if the prelink has finished with a stop, otherwise nothing.
    pub(crate) fn check(&mut self, at: At) -> Result<()> {
        if at == At::AfterCook && self.cook_unchanged.is_none() {
            let before = self.cook_before.lock().unwrap_or_else(|e| e.into_inner()).clone();
            self.cook_unchanged = Some(before.is_some() && before == cook_records(&self.root));
        }
        if at == At::Wait {
            // The command has no cook: the snapshot's data is the data.
            self.cook_unchanged = Some(true);
        }
        if self.verdict.is_none() && !self.done {
            self.poll(at);
        }
        let Some(verdict) = &self.verdict else { return Ok(()) };
        let stop = match verdict.outcome {
            Outcome::Pass => false,
            Outcome::Stop => true,
            Outcome::StopIfCookUnchanged => match self.cook_unchanged {
                None => return Ok(()),
                Some(unchanged) => unchanged,
            },
        };
        if !self.done {
            self.done = true;
            let rule = match (&verdict.outcome, stop) {
                (Outcome::StopIfCookUnchanged, false) => format!("{}, but the cook changed its outputs", verdict.rule),
                _ => verdict.rule.clone(),
            };
            let seconds = self.start.elapsed().as_secs_f64();
            note(&format!("{} ({rule})", if stop { "stop" } else { "pass" }));
            self.append(serde_json::json!({
                "time": now(), "verdict": if stop { "stop" } else { "pass" }, "rule": rule,
                "seconds": tenths(seconds), "detail": verdict.detail,
            }));
        }
        if !stop {
            return Ok(());
        }
        Err(format!(
            "the guest link before the cook was refused ({}); the full log is {}. \
             HK_PRELINK=0 builds without this check.\n{}",
            verdict.rule,
            self.log.display(),
            verdict.detail
        )
        .into())
    }

    /// Look at the background half; at `BeforeCook` and `GuestStep` give up on one not done.
    fn poll(&mut self, at: At) {
        let mut slot = self.slot.lock().unwrap_or_else(|e| e.into_inner());
        let status = match &mut *slot {
            Slot::Preparing if matches!(at, At::BeforeCook | At::GuestStep) => {
                // The background half sees this and never starts the link.
                *slot = Slot::Abandoned;
                drop(slot);
                self.abandon("the snapshot was not ready before the cook");
                return;
            }
            Slot::Preparing if at == At::Wait => {
                drop(slot);
                while matches!(*self.slot.lock().unwrap_or_else(|e| e.into_inner()), Slot::Preparing) {
                    std::thread::sleep(std::time::Duration::from_millis(100));
                }
                return self.poll(at);
            }
            Slot::Preparing | Slot::Abandoned => return,
            Slot::Failed(error) => {
                note(&format!("off for this build: {error}"));
                self.done = true;
                return;
            }
            Slot::Running(child) => {
                if at == At::Wait { child.wait().map(Some) } else { child.try_wait() }
            }
        };
        match status {
            Ok(None) if at == At::GuestStep => {
                // The real guest step never waits for it. Cargo writes a unit's fingerprint only
                // after the unit builds, so a killed build leaves the snapshot's target to finish
                // next time, not broken.
                if let Slot::Running(child) = std::mem::replace(&mut *slot, Slot::Abandoned) {
                    stop_group(child);
                }
                drop(slot);
                self.forget_pid();
                self.abandon("the guest step is due");
            }
            Ok(None) => {}
            Ok(Some(status)) => {
                *slot = Slot::Abandoned;
                drop(slot);
                self.forget_pid();
                let log = std::fs::read_to_string(&self.log).unwrap_or_default();
                self.verdict = Some(if status.success() {
                    Verdict { outcome: Outcome::Pass, rule: "linked and published".into(), detail: String::new() }
                } else {
                    classify(&log, &Known::read(&self.root, &self.root.join(DIR).join("tree")))
                });
            }
            Err(error) => {
                if let Slot::Running(child) = std::mem::replace(&mut *slot, Slot::Abandoned) {
                    stop_group(child);
                }
                drop(slot);
                self.forget_pid();
                note(&format!("lost ({error}); the real build decides"));
                self.done = true;
            }
        }
    }

    fn abandon(&mut self, why: &str) {
        let seconds = self.start.elapsed().as_secs_f64();
        note(&format!("abandoned after {seconds:.1}s ({why})"));
        self.append(serde_json::json!({"time": now(), "verdict": "abandoned", "seconds": tenths(seconds)}));
        self.done = true;
    }

    fn forget_pid(&self) {
        let _ = std::fs::remove_file(self.root.join(DIR).join("run.pid"));
    }

    fn append(&self, line: serde_json::Value) {
        append(&self.root, &line);
    }
}

impl Drop for Prelink {
    /// A build that ends before the guest step leaves no guest build running behind it.
    fn drop(&mut self) {
        let mut slot = self.slot.lock().unwrap_or_else(|e| e.into_inner());
        if let Slot::Running(child) = std::mem::replace(&mut *slot, Slot::Abandoned) {
            stop_group(child);
            drop(slot);
            self.forget_pid();
        }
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

/// Append a line to the history, keeping its last `HISTORY_LINES`.
fn append(root: &Path, line: &serde_json::Value) {
    let path = root.join(DIR).join("history.jsonl");
    let written = (|| -> std::io::Result<()> {
        let mut file = std::fs::OpenOptions::new().create(true).append(true).open(&path)?;
        writeln!(file, "{line}")?;
        let text = std::fs::read_to_string(&path)?;
        let lines: Vec<&str> = text.lines().collect();
        if lines.len() > HISTORY_LINES {
            let kept: String = lines[lines.len() - HISTORY_LINES..].iter().map(|l| format!("{l}\n")).collect();
            std::fs::write(&path, kept)?;
        }
        Ok(())
    })();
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
        let declared_modules = declared_modules(&modules);
        if declared_modules.is_empty() {
            // Every module then counts as computed, so no resident call stops: say why.
            note("found no module declared in host/code_modules.py; resident calls will not stop");
        }
        Known {
            data_dirs: [root, tree].iter().map(|r| format!("{}/", r.join("data").display())).collect(),
            data_items,
            declared_modules,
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

/// A failed prelink's log: what it says about the build, the rule, and the text that says so.
fn classify(log: &str, known: &Known) -> Verdict {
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
    let pass = |rule: String, detail: String| Verdict { outcome: Outcome::Pass, rule, detail };
    for (pattern, rule) in COOK_MAY_CHANGE {
        if let Some(at) = lines.iter().position(|l| l.contains(pattern)) {
            return pass(format!("{rule}, which the cook may change"), text_at(at));
        }
    }
    let stops = STOPS.iter().map(|s| (s, Outcome::Stop));
    let conditional = STOPS_IF_COOK_UNCHANGED.iter().map(|s| (s, Outcome::StopIfCookUnchanged));
    for ((pattern, rule), outcome) in stops.chain(conditional) {
        let Some(at) = lines.iter().position(|l| l.contains(pattern)) else { continue };
        let detail = text_at(at);
        if detail.split(|c: char| c.is_whitespace() || "\"'(),:".contains(c)).any(|token| {
            token.starts_with("data/") || known.data_dirs.iter().any(|dir| token.starts_with(dir.as_str()))
        }) {
            return pass(format!("{rule}, naming a cooked file"), detail);
        }
        // A refusal naming an item a cooked data/*.rs defines may be the cook's to fix, which the
        // old data cannot show: it passes.
        let words = identifiers(&detail);
        if let Some(name) = words.iter().find(|w| w.len() > 3 && known.data_items.contains(**w)) {
            return pass(format!("{rule}, naming the generated item {name}"), detail);
        }
        // `[module]` in an edge line: a module the source does not declare by name is assigned
        // from cooked tables.
        let computed = detail
            .split('[')
            .skip(1)
            .filter_map(|rest| rest.split(']').next())
            .find(|name| !known.declared_modules.contains(*name));
        if let Some(name) = computed {
            return pass(format!("{rule}, naming the cook-assigned module {name}"), detail);
        }
        return Verdict { outcome, rule: (*rule).into(), detail };
    }
    // Not a refusal it can attribute to code: the last lines say what it was.
    pass("failed on something else".into(), lines[lines.len().saturating_sub(8)..].join("\n"))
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
fn stop_group(mut child: Child) {
    if let Ok(None) = child.try_wait() {
        // SAFETY: kill(2) on the process group this driver started; no memory is shared.
        unsafe { libc::kill(-(child.id() as i32), libc::SIGTERM) };
    }
    let _ = child.wait();
}

/// Stop the group of an earlier run (`run.pid`) still building this tree, after checking that the
/// pid is still that run's interpreter and not a reused one. An unreadable pidfile is stale.
fn stop_leftover(dir: &Path, tree: &Path) {
    let pidfile = dir.join("run.pid");
    let pid = std::fs::read_to_string(&pidfile).ok().and_then(|t| t.trim().parse::<i32>().ok());
    let _ = std::fs::remove_file(&pidfile);
    let Some(pid) = pid.filter(|&pid| pid > 1) else { return };
    let Ok(command) = Command::new("ps").args(["-o", "command=", "-p", &pid.to_string()]).output() else {
        return;
    };
    let script = tree.join("host/build_guest.py");
    if !String::from_utf8_lossy(&command.stdout).contains(&*script.to_string_lossy()) {
        return;
    }
    note(&format!("stopping a leftover prelink (process group {pid})"));
    // SAFETY: kill(2) on a process group whose leader runs this tree's build_guest.py.
    unsafe { libc::kill(-pid, libc::SIGTERM) };
    for _ in 0..50 {
        // SAFETY: signal 0 only asks whether the group still has a process.
        if unsafe { libc::kill(-pid, 0) } != 0 {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    // SAFETY: as above; for whatever ignored SIGTERM for five seconds.
    unsafe { libc::kill(-pid, libc::SIGKILL) };
}

/// Bring `tree` in line with `root`: every top-level entry but the linked, uncopied and build ones,
/// a removed one removed. Returns how many files it cloned.
fn snapshot(root: &Path, tree: &Path) -> Result<usize> {
    let mut copied = 0;
    let mut seen = BTreeSet::new();
    for entry in std::fs::read_dir(root)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if LINKED.contains(&name.as_str()) || UNCOPIED.contains(&name.as_str()) {
            continue;
        }
        copied += sync(&entry.path(), &tree.join(&name), &name)?;
        seen.insert(name);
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

/// Never copied: cargo target directories (cargo marks each with CACHEDIR.TAG), Python caches, and
/// the `.hkpsx/` directories the guest build never reads.
fn skipped(src: &Path, rel: &str) -> bool {
    rel.strip_prefix(".hkpsx/").is_some_and(|name| UNREAD.contains(&name))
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

    fn outcome(log: &str) -> Outcome {
        classify(log, &known()).outcome
    }

    #[test]
    fn a_resident_call_into_a_declared_module_stops() {
        let verdict = classify(&EDGE.replace("MODULE", "dialogue"), &known());
        assert_eq!(verdict.outcome, Outcome::Stop, "{}", verdict.rule);
        assert!(verdict.detail.contains("render::draw") && !verdict.detail.contains("Traceback"));
    }

    #[test]
    fn a_resident_call_into_a_computed_module_passes() {
        let verdict = classify(&EDGE.replace("MODULE", "family_husk"), &known());
        assert!(verdict.outcome == Outcome::Pass && verdict.rule.contains("family_husk"), "{}", verdict.rule);
    }

    #[test]
    fn a_layout_refusal_stops_only_if_the_cook_changed_nothing() {
        let log = "psoxide-pgo: the layout profile binds 91.0% of the hot text, under the 98% it needs";
        assert_eq!(outcome(log), Outcome::StopIfCookUnchanged);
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
            assert_eq!(outcome(log), Outcome::Pass, "{log}");
        }
    }

    #[test]
    fn a_refusal_naming_generated_data_passes() {
        let edge = EDGE.replace("MODULE", "dialogue");
        assert_eq!(outcome(&edge.replace("render::draw", "render::SCENE_ARENA_BYTES")), Outcome::Pass);
        assert_eq!(outcome(&edge.replace("render::draw", "data/modules.rs")), Outcome::Pass);
        assert_eq!(outcome(&edge.replace("render::draw", "/work/hk/data/x.rs")), Outcome::Pass);
        // Not the checkout's data/: a path that merely contains it is still code.
        assert_eq!(outcome(&edge.replace("render::draw", "/work/hk/game/data/x.rs")), Outcome::Stop);
    }

    #[test]
    fn declared_modules_are_the_literal_names() {
        let source = "MODULES = {\n    'toll': ('*a*',),\n    # 'commented': x\n    'dialogue': (\n}\n\
                      MODULES['bank_reader'] = ('*b*',)\nfor name in x:\n    MODULES[name] = ()\n";
        let names: Vec<String> = declared_modules(source).into_iter().collect();
        assert_eq!(names, ["bank_reader", "dialogue", "toll"]);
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

    fn prelink_at(root: &Path, slot: Slot) -> Prelink {
        Prelink {
            slot: Arc::new(Mutex::new(slot)),
            start: Instant::now(),
            root: root.to_owned(),
            log: root.join("log"),
            cook_before: Arc::new(Mutex::new(None)),
            cook_unchanged: None,
            verdict: None,
            done: false,
        }
    }

    fn history(root: &Path) -> String {
        std::fs::read_to_string(root.join(DIR).join("history.jsonl")).unwrap_or_default()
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
        let mut prelink = prelink_at(&root, Slot::Running(child));
        let start = Instant::now();
        prelink.check(At::Boundary).unwrap();
        assert!(!prelink.done, "a boundary never waits");
        prelink.check(At::GuestStep).unwrap();
        assert!(start.elapsed().as_secs() < 5, "the guest step did not wait");
        assert!(group_gone(group), "the whole group is gone, the sleep included");
        assert!(history(&root).contains("\"verdict\":\"abandoned\""));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_snapshot_not_ready_before_the_cook_is_abandoned() {
        let root = temp("preparing");
        std::fs::create_dir_all(root.join(DIR)).unwrap();
        let mut prelink = prelink_at(&root, Slot::Preparing);
        prelink.check(At::Boundary).unwrap();
        assert!(!prelink.done);
        prelink.check(At::BeforeCook).unwrap();
        assert!(matches!(*prelink.slot.lock().unwrap(), Slot::Abandoned), "the link never starts");
        assert!(history(&root).contains("abandoned"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_layout_stop_waits_for_the_cook_and_holds_only_if_it_changed_nothing() {
        let root = temp("layout");
        write(&root.join(DIR).join("x"), "");
        for (records_after, stops) in [("same", true), ("recooked", false)] {
            for rel in COOK_RECORDS {
                write(&root.join(rel), "same");
            }
            let mut prelink = prelink_at(&root, Slot::Abandoned);
            *prelink.cook_before.lock().unwrap() = cook_records(&root);
            prelink.verdict = Some(Verdict {
                outcome: Outcome::StopIfCookUnchanged,
                rule: "layout profile bind".into(),
                detail: String::new(),
            });
            assert!(prelink.check(At::Boundary).is_ok(), "held until the cook is done");
            write(&root.join(COOK_RECORDS[1]), records_after);
            assert_eq!(prelink.check(At::AfterCook).is_err(), stops, "{records_after}");
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_leftover_prelink_of_the_tree_is_stopped_and_nothing_else() {
        let root = temp("leftover");
        let tree = root.join("tree");
        let script = tree.join("host/build_guest.py");
        write(&script, "import time\ntime.sleep(30)\n");
        let other = root.join("other.py");
        write(&other, "import time\ntime.sleep(30)\n");
        let mut leftover = spawn_low(Command::new("python3").arg(&script)).unwrap();
        let mut unrelated = spawn_low(Command::new("python3").arg(&other)).unwrap();
        // Until ps shows the interpreter running the script (it starts as the fork of this test).
        let shows = |pid: u32, needle: &Path| {
            let out = Command::new("ps").args(["-o", "command=", "-p", &pid.to_string()]).output().unwrap();
            String::from_utf8_lossy(&out.stdout).contains(&*needle.to_string_lossy())
        };
        assert!((0..100).any(|_| {
            let ready = shows(leftover.id(), &script) && shows(unrelated.id(), &other);
            if !ready {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            ready
        }));
        std::fs::write(root.join("run.pid"), leftover.id().to_string()).unwrap();
        stop_leftover(&root, &tree);
        let _ = leftover.wait();
        assert!(group_gone(leftover.id() as i32));
        assert!(!root.join("run.pid").exists());
        // A pid that is not this tree's prelink is left alone, and a corrupt pidfile is dropped.
        std::fs::write(root.join("run.pid"), unrelated.id().to_string()).unwrap();
        stop_leftover(&root, &tree);
        assert!(unrelated.try_wait().unwrap().is_none(), "the unrelated process still runs");
        std::fs::write(root.join("run.pid"), "").unwrap();
        stop_leftover(&root, &tree);
        assert!(!root.join("run.pid").exists());
        stop_group(unrelated);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_history_keeps_its_last_lines() {
        let root = temp("history");
        std::fs::create_dir_all(root.join(DIR)).unwrap();
        for n in 0..HISTORY_LINES + 3 {
            append(&root, &serde_json::json!({ "n": n }));
        }
        let text = history(&root);
        assert_eq!(text.lines().count(), HISTORY_LINES);
        assert!(text.starts_with("{\"n\":3}"));
        let _ = std::fs::remove_dir_all(&root);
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
        write(&root.join(".hkpsx/packed-scenes.json"), "{}");
        write(&root.join(".hkpsx/dedup-cache/big.bin"), "cache");
        std::os::unix::fs::symlink("main.rs", root.join("game/src/link")).unwrap();
        std::fs::create_dir_all(&tree).unwrap();
        snapshot(&root, &tree).unwrap();
        let old = std::fs::metadata(root.join("game/src/main.rs")).unwrap().modified().unwrap();
        assert_eq!(std::fs::metadata(tree.join("game/src/main.rs")).unwrap().modified().unwrap(), old);
        assert!(!tree.join("game/target").exists(), "a cargo target is not copied");
        assert!(tree.join("tools/target/notes.txt").is_file(), "only cargo targets are skipped");
        assert!(!tree.join(".git").exists() && !tree.join("build").exists());
        assert!(tree.join(".hkpsx/packed-scenes.json").is_file() && tree.join("data/regions.rs").is_file());
        assert!(!tree.join(".hkpsx/dedup-cache").exists(), "an unread .hkpsx directory is not copied");
        assert_eq!(std::fs::read_link(tree.join("game/src/link")).unwrap(), Path::new("main.rs"));
        write(&tree.join("build/out.bin"), "the snapshot's own output");
        std::fs::create_dir_all(tree.join(".git")).unwrap();

        std::fs::remove_file(root.join("old.toml")).unwrap();
        std::fs::remove_file(root.join("game/src/link")).unwrap();
        write(&root.join("game/src/link"), "now a file");
        write(&root.join("newdir/x.txt"), "new");
        std::fs::remove_dir_all(root.join("tools")).unwrap();
        let copied = snapshot(&root, &tree).unwrap();
        assert_eq!(copied, 2, "only the new files are cloned");
        assert!(!tree.join("old.toml").exists(), "a deleted top-level file goes");
        assert!(!tree.join("tools").exists(), "a deleted directory goes");
        assert!(tree.join("newdir/x.txt").is_file(), "a new top-level directory comes");
        assert_eq!(std::fs::read_to_string(tree.join("game/src/link")).unwrap(), "now a file");
        assert!(tree.join("build/out.bin").is_file(), "the snapshot's build output stays");
        assert!(tree.join(".git").is_dir(), "the snapshot's own repository stays");
        let _ = std::fs::remove_dir_all(&base);
    }
}
