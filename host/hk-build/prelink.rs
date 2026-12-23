//! The guest's link and publication, started beside the host tests before the cook, from a
//! snapshot of the last cook's data. A code change that adds a resident call into a code module
//! used to be refused only after the cook, the after-cook tests and the guest compile; here it
//! fails at the first phase boundary after this link has run.
//!
//! It never decides what ships, never fails a build except by that refusal, and never holds the
//! build up: any error of its own is a warning and a build without it; a snapshot not ready when
//! the cook starts, or a link still running when the guest step is due, is abandoned. The snapshot
//! (`.hkpsx/prelink/tree`) is a clone of the checkout and its last cook, with its own build
//! directory, cargo target (`.hkpsx/prelink/target`) and empty git repository, so nothing it writes
//! reaches the checkout, the disc, the cook store or the checkout's cargo targets. It runs niced,
//! on CPU the build leaves idle.
//!
//! It stops the build on one refusal only: a resident call into a module that host/code_modules.py
//! declares by name, naming no cooked file or generated item. Everything else passes and the real
//! guest build after the cook decides: a layout profile that no longer binds (the cook may have
//! changed what it measured), the refusals that depend on which modules and scenes the cook assigns,
//! a link overflow, the module pool rule, a compile error. `HK_PRELINK=0` turns it off, for a stop
//! the user knows is wrong too. `cargo hk-build prelink` on its own fails on anything but a clean
//! link.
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
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{Arc, Mutex, Once};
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

/// The one refusal whose subject is code alone (host/hk-build/module_publish.rs
/// `check_module_edges`). Matched in the log; the message from the match to the next blank line (or
/// the traceback that follows it) is the refusal's text.
const STOP: (&str, &str) = ("resident call(s) into a code module", "resident call into a module");

/// Refusals that depend on what the cook made (which modules and scenes it assigns, the functions a
/// layout profile measured): logged, never a stop.
const COOK_MAY_CHANGE: &[(&str, &str)] = &[
    ("cross-cold dependency:", "cross-cold dependency"),
    ("allocated section omitted", "section without an owner"),
    ("HI16 target bounds", "HI16 target bounds"),
    ("the layout profile binds", "layout profile bind"),
    ("layout's recorded placement", "layout profile placement"),
];

/// What a finished prelink says about the build.
#[derive(Debug, PartialEq, Eq)]
enum Outcome {
    /// Linked and published.
    Linked,
    /// Failed, but on nothing that stops the build.
    Pass,
    Stop,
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
    verdict: Option<Verdict>,
    done: bool,
}

/// Where a check happens.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum At {
    /// Before the cook writes data: a snapshot not ready by then is abandoned.
    BeforeCook,
    Boundary,
    /// The real guest step: a link still running is abandoned.
    GuestStep,
    /// The end of the `prelink` command, which waits for it (and has no cook).
    Wait,
}

/// Start the snapshot and the guest build in the background. `None` on a tree with no cook to link
/// or with `HK_PRELINK=0`. `intro` is whether the real build links the intro feature (HK_INTRO).
pub(crate) fn start(root: &Path, intro: bool) -> Option<Prelink> {
    if let Some(why) = skip_reason(root) {
        // HK_PRELINK=0 is the user's own choice: a build says nothing of it.
        if why != OFF {
            note(&format!("skipped ({why})"));
        }
        return None;
    }
    stop_on_signals();
    let dir = root.join(DIR);
    let run = format!("{}-{}", now(), std::process::id());
    let log = dir.join(format!("log-{run}.txt"));
    let slot = Arc::new(Mutex::new(Slot::Preparing));
    let (thread_slot, thread_root, thread_log) = (slot.clone(), root.to_owned(), log.clone());
    std::thread::spawn(move || {
        let started = Instant::now();
        let prepared = prepare(&thread_root, &thread_log, intro);
        let mut slot = lock(&thread_slot);
        match prepared {
            Err(error) => {
                if matches!(*slot, Slot::Preparing) {
                    *slot = Slot::Failed(error.to_string());
                }
            }
            Ok(Prepared { mut command, copied }) => {
                // Abandoned while preparing: the link never starts.
                if !matches!(*slot, Slot::Preparing) {
                    return;
                }
                match spawn_low(&mut command) {
                    Ok(child) => {
                        track(child.id() as i32);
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
        verdict: None,
        done: false,
    })
}

const OFF: &str = "HK_PRELINK=0";
const NO_BUILD: &str = "no finished build to link against: .hkpsx/build-normal.json or data/regions.rs is missing";
const NO_CLONES: &str = "the checkout is not on an APFS volume, so the snapshot would be a full copy of it and its cook";

/// Why `start` would not start a prelink in `root`, if it would not.
pub(crate) fn skip_reason(root: &Path) -> Option<&'static str> {
    if std::env::var("HK_PRELINK").is_ok_and(|v| v == "0") {
        return Some(OFF);
    }
    if !root.join(".hkpsx/build-normal.json").is_file() || !root.join("data/regions.rs").is_file() {
        return Some(NO_BUILD);
    }
    if !clones(root) {
        return Some(NO_CLONES);
    }
    None
}

/// Whether the volume holding `path` is APFS, which clones files: elsewhere the snapshot would be a
/// full copy (gigabytes), so the prelink stays off. Only macOS has APFS.
#[cfg(not(target_os = "macos"))]
fn clones(_path: &Path) -> bool {
    false
}

/// Whether the volume holding `path` is APFS, which clones files: elsewhere the snapshot would be a
/// full copy (gigabytes), so the prelink stays off.
#[cfg(target_os = "macos")]
fn clones(path: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    let Ok(path) = std::ffi::CString::new(path.as_os_str().as_bytes()) else { return false };
    // SAFETY: statfs(2) reads a NUL-terminated path and fills a zeroed struct it is handed.
    let mut fs: libc::statfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statfs(path.as_ptr(), &mut fs) } != 0 {
        return false;
    }
    // SAFETY: the kernel NUL-terminates f_fstypename within its 16 bytes.
    unsafe { std::ffi::CStr::from_ptr(fs.f_fstypename.as_ptr()) }.to_bytes() == b"apfs"
}

fn note(text: &str) {
    println!("[t+{:7.1}s]   prelink: {text}", crate::build_clock());
}

/// The guest build ready to start, and how many files the snapshot refresh cloned.
struct Prepared {
    command: Command,
    copied: usize,
}

/// Lock a mutex whose holder may have panicked: the slot's state is still the state.
fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

/// The background half's work before the link: stop a leftover run, refresh the snapshot, and
/// build the command.
fn prepare(root: &Path, log: &Path, intro: bool) -> Result<Prepared> {
    let dir = root.join(DIR);
    let tree = dir.join("tree");
    std::fs::create_dir_all(&tree)?;
    // A prelink a killed driver left running would write the tree under this one.
    stop_leftover(&dir);
    prune(&dir, &tree)?;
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
    // Each run its own log, so nothing of an earlier run is read as this one's. `log.txt`,
    // `trace-*` and `inputs.txt` are an earlier version's.
    for entry in std::fs::read_dir(&dir)?.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let old = name.starts_with("log-") || name.starts_with("trace-") || name == "log.txt" || name == "inputs.txt";
        if old && entry.path() != log {
            remove(&entry.path())?;
        }
    }
    let out = std::fs::File::create(log)?;
    let mut command = guest_command(root, &tree, intro);
    command.stdin(Stdio::null()).stdout(out.try_clone()?).stderr(out);
    Ok(Prepared { command, copied })
}

/// The snapshot's guest build: its own cargo target, and the same features as the real guest
/// build, whose HK_INTRO the intro stage sets only later.
fn guest_command(root: &Path, tree: &Path, intro: bool) -> Command {
    let mut command = Command::new(root.join(".venv/bin/python"));
    command
        .arg(tree.join("host/build_guest.py"))
        .arg("--no-prepass")
        .current_dir(tree)
        .env("CARGO_TARGET_DIR", root.join(DIR).join("target"));
    if intro {
        command.env("HK_INTRO", "1");
    } else {
        command.env_remove("HK_INTRO");
    }
    command
}

impl Prelink {
    /// At a phase boundary: an error if the prelink has finished with a stop, otherwise nothing.
    /// With `Wait` (the command on its own), an error on anything but a clean link.
    pub(crate) fn check(&mut self, at: At) -> Result<()> {
        if self.verdict.is_none() && !self.done {
            self.poll(at);
        }
        let Some(verdict) = &self.verdict else {
            return match at {
                At::Wait => Err("the guest link before the cook did not run; see the lines above".into()),
                _ => Ok(()),
            };
        };
        let stop = verdict.outcome == Outcome::Stop;
        if !self.done {
            self.done = true;
            let word = if stop { "stop" } else { "pass" };
            note(&format!("{word} ({})", verdict.rule));
            self.append(serde_json::json!({
                "time": now(), "verdict": word, "rule": verdict.rule,
                "seconds": tenths(self.start.elapsed().as_secs_f64()), "detail": verdict.detail,
            }));
        }
        if stop {
            return Err(format!(
                "the guest link before the cook was refused ({}); the full log is {}. \
                 HK_PRELINK=0 builds without this check.\n{}",
                verdict.rule,
                self.log.display(),
                verdict.detail
            )
            .into());
        }
        if at == At::Wait && verdict.outcome != Outcome::Linked {
            return Err(format!(
                "the guest link failed ({}); the full log is {}:\n{}",
                verdict.rule,
                self.log.display(),
                verdict.detail
            )
            .into());
        }
        Ok(())
    }

    /// Look at the background half; at `BeforeCook` and `GuestStep` give up on one not done.
    fn poll(&mut self, at: At) {
        let mut slot = lock(&self.slot);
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
                while matches!(*lock(&self.slot), Slot::Preparing) {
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
                if let Slot::Running(child) = &*slot {
                    untrack(child.id() as i32);
                }
                *slot = Slot::Abandoned;
                drop(slot);
                self.forget_pid();
                let log = std::fs::read_to_string(&self.log).unwrap_or_default();
                self.verdict = Some(if status.success() {
                    Verdict { outcome: Outcome::Linked, rule: "linked and published".into(), detail: String::new() }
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
        let mut slot = lock(&self.slot);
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
    let (pattern, rule) = STOP;
    if let Some(at) = lines.iter().position(|l| l.contains(pattern)) {
        let detail = text_at(at);
        // Only the `caller -> [module] callee` lines are the refusal's subject: the rest is the
        // publisher's fixed advice and the edge list's path, whose words say nothing of the cook.
        let edges = detail.lines().filter(|l| l.contains(" -> [")).collect::<Vec<_>>().join("\n");
        if edges.is_empty() {
            return pass(format!("{rule}, with no edge line to read"), detail);
        }
        if edges.split(|c: char| c.is_whitespace() || "\"'(),:".contains(c)).any(|token| {
            token.starts_with("data/") || known.data_dirs.iter().any(|dir| token.starts_with(dir.as_str()))
        }) {
            return pass(format!("{rule}, naming a cooked file"), detail);
        }
        // An edge naming an item a cooked data/*.rs defines may be the cook's to fix, which the old
        // data cannot show: it passes.
        let words = identifiers(&edges);
        if let Some(name) = words.iter().find(|w| w.len() > 3 && known.data_items.contains(**w)) {
            return pass(format!("{rule}, naming the generated item {name}"), detail);
        }
        // `[module]` in an edge line: a module the source does not declare by name is assigned
        // from cooked tables.
        let computed = edges
            .split('[')
            .skip(1)
            .filter_map(|rest| rest.split(']').next())
            .find(|name| !known.declared_modules.contains(*name));
        if let Some(name) = computed {
            return pass(format!("{rule}, naming the cook-assigned module {name}"), detail);
        }
        return Verdict { outcome: Outcome::Stop, rule: rule.into(), detail };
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
            // At least NICENESS, and never less nice than the driver already is: a process cannot
            // lower its niceness without root, so setpriority would fail.
            let nice = libc::getpriority(libc::PRIO_PROCESS, 0).max(NICENESS);
            if libc::setpriority(libc::PRIO_PROCESS, 0, nice) != 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    command.spawn()
}

/// Stop a running prelink and everything it started (cargo, rustc, the publisher), until its group
/// is empty: the interpreter may exit first and leave cargo and rustc behind.
fn stop_group(mut child: Child) {
    let group = child.id() as i32;
    let reaped = drain(group, true);
    // Untracked at once: the group is empty, so its id may be reused, and a signal handler must
    // never send it anything now.
    untrack(group);
    // A reaped leader's pid may already be another child's, so it is never waited on again. One
    // `drain` could not stop is left running rather than waited on for good.
    if !reaped {
        let _ = child.try_wait();
    }
}

/// The process group of the prelink running now, 0 for none, negated once its leader is reaped
/// (its pid is then no longer this process's child to wait on): what a signal that ends the driver
/// stops first. Its own group never sees the terminal's SIGINT, and a driver ended by a signal runs
/// no `Drop`.
static RUNNING: AtomicI32 = AtomicI32::new(0);

fn track(group: i32) {
    RUNNING.store(group, Ordering::SeqCst);
}

/// Forget `group`, and only `group`: a later prelink's stays tracked.
fn untrack(group: i32) {
    for tracked in [group, -group] {
        let _ = RUNNING.compare_exchange(tracked, 0, Ordering::SeqCst, Ordering::SeqCst);
    }
}

/// On SIGINT, SIGTERM or SIGHUP, stop the running prelink's group before the driver ends as the
/// signal would have ended it. A signal the driver was started ignoring stays ignored.
fn stop_on_signals() {
    static INSTALLED: Once = Once::new();
    INSTALLED.call_once(|| {
        for signal in [libc::SIGINT, libc::SIGTERM, libc::SIGHUP] {
            // SAFETY: sigaction(2) with zeroed (valid) structs; `on_signal` does only what is
            // async-signal-safe.
            unsafe {
                let mut action: libc::sigaction = std::mem::zeroed();
                action.sa_sigaction = on_signal as extern "C" fn(libc::c_int) as libc::sighandler_t;
                libc::sigemptyset(&mut action.sa_mask);
                let mut old: libc::sigaction = std::mem::zeroed();
                if libc::sigaction(signal, &action, &mut old) == 0 && old.sa_sigaction == libc::SIG_IGN {
                    libc::sigaction(signal, &old, std::ptr::null_mut());
                }
            }
        }
    });
}

extern "C" fn on_signal(signal: libc::c_int) {
    stop_tracked();
    // SAFETY: signal(2) and raise(2) are async-signal-safe; the signal is blocked in its handler,
    // so the default action ends the driver as soon as the handler returns.
    unsafe {
        libc::signal(signal, libc::SIG_DFL);
        libc::raise(signal);
    }
}

/// Stop the tracked group, if any (async-signal-safe: an atomic, kill, waitpid and nanosleep).
fn stop_tracked() {
    let group = RUNNING.swap(0, Ordering::SeqCst);
    if group != 0 {
        drain(group.abs(), group > 0);
    }
}

/// Signal process group `group` until it is empty: SIGTERM, up to five seconds, SIGKILL, up to two
/// more. The group is checked right before each signal and the loop ends the first time it is
/// empty, so nothing is ever sent to the id once the system may hand it to another group. `own` is
/// whether the leader is this process's unreaped child; a group of another run's is never waited
/// on. Returns whether the leader is no longer to be waited on (reaped here, by another thread, or
/// never this process's). Async-signal-safe.
fn drain(group: i32, own: bool) -> bool {
    let mut leader = own;
    let pause = || {
        let tenth = libc::timespec { tv_sec: 0, tv_nsec: 100_000_000 };
        // SAFETY: nanosleep(2) reads a valid timespec.
        unsafe { libc::nanosleep(&tenth, std::ptr::null_mut()) };
    };
    for (signal, tenths) in [(libc::SIGTERM, 50), (libc::SIGKILL, 20)] {
        if gone(group, &mut leader) {
            return true;
        }
        // SAFETY: kill(2) on a process group the caller has checked is the prelink's, and that
        // still has a process.
        unsafe { libc::kill(-group, signal) };
        for _ in 0..tenths {
            pause();
            if gone(group, &mut leader) {
                return true;
            }
        }
    }
    !leader
}

/// This thread's errno, read without allocating (async-signal-safe).
fn errno() -> libc::c_int {
    // SAFETY: the C library returns a valid pointer to the calling thread's errno.
    #[cfg(target_os = "macos")]
    unsafe {
        *libc::__error()
    }
    #[cfg(not(target_os = "macos"))]
    unsafe {
        *libc::__errno_location()
    }
}

/// Whether process group `group` has no process left. While `leader` is set, the leader is this
/// process's unreaped child and is reaped first if it has exited, so a zombie never keeps the group
/// alive; once waitpid returns it or ECHILD, `leader` is cleared and the pid, which the system may
/// hand to another of this process's children, is never waited on again (the tracked group is
/// marked reaped for a signal handler). Only ESRCH counts as empty: a group that refuses the probe
/// (EPERM) still exists. Async-signal-safe.
fn gone(group: i32, leader: &mut bool) -> bool {
    // SAFETY: waitpid(2) with WNOHANG on a pid this process has not yet reaped; kill(2) with
    // signal 0 only asks whether the group still has a process.
    unsafe {
        if *leader {
            let status = libc::waitpid(group, std::ptr::null_mut(), libc::WNOHANG);
            if status == group || (status == -1 && errno() == libc::ECHILD) {
                *leader = false;
                let _ = RUNNING.compare_exchange(group, -group, Ordering::SeqCst, Ordering::SeqCst);
            }
        }
        libc::kill(-group, 0) != 0 && errno() == libc::ESRCH
    }
}

/// Stop the group of an earlier run (`run.pid`) still building this tree, its interpreter dead or
/// not, after checking that the group still holds a process whose command line names the prelink's
/// directory (the interpreter's script, rustc's paths): a pid or group id the system has since
/// reused is left alone. An unreadable pidfile is stale.
fn stop_leftover(dir: &Path) {
    let pidfile = dir.join("run.pid");
    let pid = std::fs::read_to_string(&pidfile).ok().and_then(|t| t.trim().parse::<i32>().ok());
    let _ = std::fs::remove_file(&pidfile);
    let Some(group) = pid.filter(|&pid| pid > 1) else { return };
    let Ok(ps) = Command::new("ps").args(["-A", "-o", "pgid=,command="]).output() else {
        return;
    };
    if !in_group_naming(&String::from_utf8_lossy(&ps.stdout), group, &dir.to_string_lossy()) {
        return;
    }
    note(&format!("stopping a leftover prelink (process group {group})"));
    // Another run's group: its leader is not this process's child and is never waited on.
    drain(group, false);
}

/// Whether a `ps -o pgid=,command=` listing has a process in `group` whose command names `needle`.
fn in_group_naming(listing: &str, group: i32, needle: &str) -> bool {
    listing.lines().any(|line| {
        let (pgid, command) = line.trim_start().split_once(' ').unwrap_or((line, ""));
        pgid.parse() == Ok(group) && command.contains(needle)
    })
}

/// The most the prelink's cargo target may hold before it is dropped whole (about twice a warm one,
/// measured at 455 MB): cargo never removes the artifacts of a tool or SDK revision it no longer
/// builds. The next prelink after a drop builds cold and may be abandoned at the guest step.
const TARGET_CAP: u64 = 1 << 30;

/// Keep what a warm prelink reuses and drop what only grows. In the snapshot's `build/`, the
/// publisher's `shared-publication-*` directories (one per run, kept as evidence the prelink never
/// reads) and the content-named linker scripts and orders (`*-<16 hex>.ld`, `.order`), which each
/// run writes before cargo reads them; the maps, images and chunks it overwrites in place stay, as
/// a cargo with nothing to relink rewrites none of them. The cargo target goes whole past
/// `TARGET_CAP`. Everything removed is under `dir`, and nothing is followed through a link.
fn prune(dir: &Path, tree: &Path) -> Result<()> {
    let build = tree.join("build");
    let real = std::fs::symlink_metadata(&build).is_ok_and(|meta| meta.is_dir());
    for entry in real.then(|| std::fs::read_dir(&build)).into_iter().flatten().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let hashed = name
            .rsplit_once('.')
            .and_then(|(stem, _)| stem.rsplit_once('-'))
            .is_some_and(|(_, tail)| tail.len() == 16 && tail.bytes().all(|b| b.is_ascii_hexdigit()));
        if name.starts_with("shared-publication-") || hashed {
            remove(&entry.path())?;
        }
    }
    let target = dir.join("target");
    if size(&target) > TARGET_CAP {
        note(&format!("dropping its cargo target ({} MB), the next link builds cold", size(&target) >> 20));
        remove(&target)?;
    }
    Ok(())
}

/// The bytes of the files under `path`, links not followed.
fn size(path: &Path) -> u64 {
    match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() => {
            std::fs::read_dir(path).into_iter().flatten().flatten().map(|entry| size(&entry.path())).sum()
        }
        Ok(meta) => meta.len(),
        Err(_) => 0,
    }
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
    // `skip_reason` has checked that the volume clones; a file that still cannot be cloned (one on
    // another volume mounted inside the checkout) is copied on its own.
    crate::cook_store::clone_file(src, dst)?;
    keep_time(dst, meta.modified()?)?;
    Ok(1)
}

/// Give `dst` the modification time `when`: clonefile keeps the source's times, a fallback copy
/// does not. The copy keeps the source's mode, which may be read-only (the cook store's 0444), so
/// the time is set through a read-only handle, which futimens(2) allows the file's owner.
fn keep_time(dst: &Path, when: std::time::SystemTime) -> Result<()> {
    if std::fs::metadata(dst)?.modified()? != when {
        std::fs::File::open(dst)?.set_modified(when)?;
    }
    Ok(())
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
    fn only_the_resident_call_stops() {
        for log in [
            "psoxide-pgo: the layout profile binds 91.0% of the hot text, under the 98% it needs",
            "psoxide-pgo: the layout's recorded placement does not match",
            "Error: unapproved caller hk_psx::x::y",
            "Error: unsupported resident binding hk_psx::x at 0x80010000",
        ] {
            assert_eq!(outcome(log), Outcome::Pass, "{log}");
        }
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
    fn only_the_edge_lines_are_read_for_generated_names() {
        // The publisher's own text, as module_publish.rs writes it, around one declared edge.
        let refusal = "Error: 1 resident call(s) into a code module that /work/hk/.hkpsx/prelink/tree/host/\
                       module_edges.json does not approve:\n  hk_psx::render::draw -> [dialogue] hk_psx::dialogue::tick\n\
                       A resident function that calls into a module traps (a frozen game) in every room that does \
                       not carry the module. Either make the callee resident (drop it from the module in \
                       host/code_modules.py), or guard the call with `modules::require` and approve the edge with \
                       HK_MODULE_EDGES=update after checking each one.";
        let mut known = known();
        // Cooked items named like the advice's common words, and a data path in the edge file's.
        known.data_items.extend(["require", "module", "approve", "resident", "frozen", "checking"].map(String::from));
        known.data_dirs.push("/work/hk/.hkpsx/prelink/tree/".into());
        let verdict = classify(refusal, &known);
        assert_eq!(verdict.outcome, Outcome::Stop, "{}", verdict.rule);
        // The same names in the edge itself still pass.
        let verdict = classify(&refusal.replace("dialogue::tick", "dialogue::require"), &known);
        assert!(verdict.outcome == Outcome::Pass && verdict.rule.contains("require"), "{}", verdict.rule);
        // A refusal with no edge line to read passes.
        assert_eq!(outcome("Error: 1 resident call(s) into a code module that x does not approve:\n"), Outcome::Pass);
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
    fn the_command_fails_on_anything_but_a_clean_link() {
        let root = temp("wait");
        std::fs::create_dir_all(root.join(DIR)).unwrap();
        let run = |verdict: Option<Verdict>, slot: Slot| {
            let mut prelink = prelink_at(&root, slot);
            let ran = verdict.is_some();
            prelink.verdict = verdict;
            prelink.done = !ran;
            prelink.check(At::Wait).is_ok()
        };
        let verdict = |outcome| Some(Verdict { outcome, rule: "r".into(), detail: String::new() });
        assert!(run(verdict(Outcome::Linked), Slot::Abandoned));
        assert!(!run(verdict(Outcome::Pass), Slot::Abandoned), "failed on something else");
        assert!(!run(verdict(Outcome::Stop), Slot::Abandoned));
        assert!(!run(None, Slot::Failed("no snapshot".into())), "could not run");
        // A boundary in a build passes the same failure on.
        let mut prelink = prelink_at(&root, Slot::Abandoned);
        prelink.verdict = verdict(Outcome::Pass);
        assert!(prelink.check(At::Boundary).is_ok());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_guest_command_carries_the_intro_feature_as_the_real_build_will() {
        let env = |intro| {
            let command = guest_command(Path::new("/r"), Path::new("/r/tree"), intro);
            command.get_envs().find(|(k, _)| *k == "HK_INTRO").map(|(_, v)| v.map(|v| v.to_owned()))
        };
        assert_eq!(env(true), Some(Some("1".into())));
        assert_eq!(env(false), Some(None), "removed, whatever the driver's own environment holds");
        let command = guest_command(Path::new("/r"), Path::new("/r/tree"), false);
        let target = command.get_envs().find(|(k, _)| *k == "CARGO_TARGET_DIR").and_then(|(_, v)| v);
        assert_eq!(target, Some(std::ffi::OsStr::new("/r/.hkpsx/prelink/target")));
    }

    /// Until `ps` shows `pid` running with `needle` in its command line (a spawned process starts as
    /// a fork of this test).
    fn shows(pid: u32, needle: &Path) -> bool {
        (0..100).any(|_| {
            let out = Command::new("ps").args(["-o", "command=", "-p", &pid.to_string()]).output().unwrap();
            let ready = String::from_utf8_lossy(&out.stdout).contains(&*needle.to_string_lossy());
            if !ready {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            ready
        })
    }

    #[test]
    fn a_leftover_prelink_of_the_tree_is_stopped_and_nothing_else() {
        let root = temp("leftover");
        let script = root.join("tree/host/build_guest.py");
        write(&script, "import time\ntime.sleep(30)\n");
        let elsewhere = temp("leftover-elsewhere");
        let other = elsewhere.join("other.py");
        write(&other, "import time\ntime.sleep(30)\n");
        let mut leftover = spawn_low(Command::new("python3").arg(&script)).unwrap();
        let mut unrelated = spawn_low(Command::new("python3").arg(&other)).unwrap();
        assert!(shows(leftover.id(), &script) && shows(unrelated.id(), &other));
        let group = leftover.id() as i32;
        std::fs::write(root.join("run.pid"), group.to_string()).unwrap();
        // A real leftover is another run's, reaped by its own parent: stop_leftover never waits
        // on it, so a thread stands in for that parent.
        let parent = std::thread::spawn(move || leftover.wait());
        stop_leftover(&root);
        let _ = parent.join();
        assert!(group_gone(group));
        assert!(!root.join("run.pid").exists());
        // A pid that is not this tree's prelink is left alone, and a corrupt pidfile is dropped.
        std::fs::write(root.join("run.pid"), unrelated.id().to_string()).unwrap();
        stop_leftover(&root);
        assert!(unrelated.try_wait().unwrap().is_none(), "the unrelated process still runs");
        std::fs::write(root.join("run.pid"), "").unwrap();
        stop_leftover(&root);
        assert!(!root.join("run.pid").exists());
        stop_group(unrelated);
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&elsewhere);
    }

    #[test]
    fn a_leftover_whose_interpreter_died_is_stopped_by_its_other_members() {
        let root = temp("orphans");
        let script = root.join("tree/host/build_guest.py");
        write(&script, "import time\ntime.sleep(30)\n");
        // The leader starts the "build" and exits, as a killed interpreter leaves cargo behind.
        let command = format!("python3 '{}' & exit 0", script.display());
        let mut leader = spawn_low(Command::new("sh").args(["-c", &command])).unwrap();
        let group = leader.id() as i32;
        let _ = leader.wait();
        let listing = || {
            let out = Command::new("ps").args(["-A", "-o", "pgid=,command="]).output().unwrap();
            String::from_utf8_lossy(&out.stdout).into_owned()
        };
        let needle = root.to_string_lossy().into_owned();
        assert!((0..100).any(|_| {
            let ready = in_group_naming(&listing(), group, &needle);
            if !ready {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            ready
        }));
        std::fs::write(root.join("run.pid"), group.to_string()).unwrap();
        stop_leftover(&root);
        assert!(group_gone(group), "the orphaned member is gone");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn stop_group_empties_the_group_even_after_its_leader_exits() {
        // Leader alive: both sleeps go.
        let child = spawn_low(Command::new("sh").args(["-c", "sleep 60 & sleep 60"])).unwrap();
        let group = child.id() as i32;
        stop_group(child);
        assert!(group_gone(group));
        // Leader already exited, its sleep still in the group: the sleep goes too.
        let mut child = spawn_low(Command::new("sh").args(["-c", "sleep 60 & exit 0"])).unwrap();
        let group = child.id() as i32;
        let _ = child.try_wait();
        std::thread::sleep(std::time::Duration::from_millis(200));
        // SAFETY: signal 0 only asks whether the group still has a process.
        assert_eq!(unsafe { libc::kill(-group, 0) }, 0, "the sleep outlives its leader");
        stop_group(child);
        assert!(group_gone(group), "nothing of the group is left");
    }

    #[test]
    fn a_group_is_gone_only_once_its_last_process_is() {
        let child = spawn_low(Command::new("sh").args(["-c", "sleep 60 & exit 0"])).unwrap();
        let group = child.id() as i32;
        std::thread::sleep(std::time::Duration::from_millis(200));
        assert!(!gone(group, &mut true), "the sleep keeps the group alive after its leader exits");
        stop_group(child);
        assert!(gone(group, &mut false));
        // An exited leader left unreaped (a zombie) does not keep its empty group alive.
        let child = spawn_low(&mut Command::new("true")).unwrap();
        let group = child.id() as i32;
        std::thread::sleep(std::time::Duration::from_millis(200));
        let mut leader = true;
        assert!(gone(group, &mut leader), "the zombie leader is reaped and the group is empty");
        assert!(!leader, "a reaped leader is not waited on again");
        let started = Instant::now();
        stop_group(child);
        assert!(started.elapsed().as_millis() < 100, "an empty group is not waited on");
    }

    #[test]
    fn a_group_not_our_own_is_never_reaped() {
        let mut child = spawn_low(&mut Command::new("true")).unwrap();
        let group = child.id() as i32;
        std::thread::sleep(std::time::Duration::from_millis(200));
        assert!(!gone(group, &mut false), "the unreaped zombie still holds the group");
        assert!(child.try_wait().unwrap().is_some(), "the exit status is still this process's to collect");
    }

    #[test]
    fn a_fallback_copy_of_a_read_only_file_keeps_its_time() {
        use std::os::unix::fs::PermissionsExt;
        let dir = temp("keep-time");
        let src = dir.join("src.bin");
        write(&src, "cooked");
        let when = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000_000);
        std::fs::File::options().write(true).open(&src).unwrap().set_modified(when).unwrap();
        std::fs::set_permissions(&src, std::fs::Permissions::from_mode(0o444)).unwrap();
        // What the fallback does: a plain copy, which keeps the mode and not the time.
        let dst = dir.join("dst.bin");
        std::fs::copy(&src, &dst).unwrap();
        assert_eq!(std::fs::metadata(&dst).unwrap().permissions().mode() & 0o777, 0o444);
        keep_time(&dst, when).unwrap();
        assert_eq!(std::fs::metadata(&dst).unwrap().modified().unwrap(), when);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_group_is_matched_by_its_members_command_lines() {
        let listing = "  412 /x/.venv/bin/python /x/.hkpsx/prelink/tree/host/build_guest.py\n\
                         412 cargo build --locked --release\n\
                         413 rustc --out-dir /x/.hkpsx/prelink/target/release\n\
                        4120 /x/.hkpsx/prelink/elsewhere\n";
        assert!(in_group_naming(listing, 412, "/x/.hkpsx/prelink"));
        assert!(in_group_naming(listing, 413, "/x/.hkpsx/prelink"));
        assert!(!in_group_naming(listing, 41, "/x/.hkpsx/prelink"), "a prefix of a group id is not it");
        assert!(!in_group_naming(listing, 412, "/y/.hkpsx/prelink"));
    }

    /// Run by `a_signal_stops_the_running_prelink_first` in a process of its own: track a group,
    /// then end by SIGINT. Does nothing in an ordinary test run.
    #[test]
    fn signalled_driver() {
        if std::env::var_os("HK_PRELINK_SIGNAL_TEST").is_none() {
            return;
        }
        let child = spawn_low(Command::new("sh").args(["-c", "sleep 60 & sleep 60"])).unwrap();
        track(child.id() as i32);
        stop_on_signals();
        println!("group {}", child.id());
        std::io::stdout().flush().unwrap();
        // SAFETY: raise(2) on this test process, which the handler ends.
        unsafe { libc::raise(libc::SIGINT) };
        // Not reached when the handler ends the process as it should.
        stop_group(child);
    }

    #[test]
    fn a_signal_stops_the_running_prelink_first() {
        use std::os::unix::process::ExitStatusExt;
        let mut driver = Command::new(std::env::current_exe().unwrap());
        driver
            .args(["--exact", "prelink::tests::signalled_driver", "--nocapture", "--test-threads=1"])
            .env("HK_PRELINK_SIGNAL_TEST", "1");
        // The driver keeps SIGINT ignored when it starts ignored (`stop_on_signals`, as a background job's children
        // do), so this test would pass or fail on how it was launched. It starts the driver with the default action.
        // SAFETY: signal(2) is async-signal-safe between fork and exec.
        unsafe {
            driver.pre_exec(|| {
                libc::signal(libc::SIGINT, libc::SIG_DFL);
                Ok(())
            });
        }
        let out = driver.output().unwrap();
        let stdout = String::from_utf8_lossy(&out.stdout);
        let group: i32 = stdout
            .lines()
            .find_map(|l| l.rsplit_once("group ").map(|(_, g)| g))
            .and_then(|g| g.trim().parse().ok())
            .unwrap_or_else(|| panic!("no group in {stdout}"));
        assert_eq!(out.status.signal(), Some(libc::SIGINT), "the driver still ends by the signal");
        assert!(group_gone(group), "the prelink's group, both sleeps, is gone");
    }

    #[test]
    fn a_tree_without_a_finished_build_is_skipped_with_a_reason() {
        let root = temp("skip");
        assert!(skip_reason(&root).is_some());
        write(&root.join(".hkpsx/build-normal.json"), "{}");
        assert!(skip_reason(&root).is_some(), "data/regions.rs is missing");
        write(&root.join("data/regions.rs"), "r");
        // Absent HK_PRELINK=0 in the environment the tests run in, the tree is ready, on the APFS
        // volume that clones it; anywhere else the prelink stays off for that reason.
        let off = std::env::var("HK_PRELINK").is_ok_and(|v| v == "0");
        if !cfg!(target_os = "macos") {
            assert_eq!(skip_reason(&root), Some(if off { OFF } else { NO_CLONES }));
        } else if !off {
            assert_eq!(skip_reason(&root), None);
        }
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
    fn prune_drops_what_only_grows() {
        let dir = temp("prune");
        let tree = dir.join("tree");
        let kept = ["build/hk-psx.map", "build/chunks/art_0.raw", "build/psoxide-dev-target/CACHEDIR.TAG", "data/x.rs"];
        for kept in kept {
            write(&tree.join(kept), "kept");
        }
        for gone in [
            "build/shared-publication-abc/images/x",
            "build/hk-psx-ovl-7fc1251a5e6dbdeb.ld",
            "build/hot-text-321af12d9c60487e.order",
        ] {
            write(&tree.join(gone), "gone");
        }
        write(&dir.join("target/release/x"), "warm");
        // A link out of the prelink's directory is removed as a link, never followed.
        let outside = temp("prune-outside");
        write(&outside.join("keep.txt"), "outside");
        std::os::unix::fs::symlink(&outside, tree.join("build/shared-publication-link")).unwrap();
        prune(&dir, &tree).unwrap();
        for kept in kept {
            assert!(tree.join(kept).is_file(), "{kept}");
        }
        assert!(!tree.join("build/shared-publication-abc").exists());
        assert!(!tree.join("build/hk-psx-ovl-7fc1251a5e6dbdeb.ld").exists());
        assert!(!tree.join("build/hot-text-321af12d9c60487e.order").exists());
        assert!(std::fs::symlink_metadata(tree.join("build/shared-publication-link")).is_err());
        assert!(outside.join("keep.txt").is_file(), "nothing outside is touched");
        assert!(dir.join("target/release/x").is_file(), "a target under the cap stays warm");
        // Past the cap the target goes whole (a sparse file counts its length).
        std::fs::File::create(dir.join("target/big")).unwrap().set_len(TARGET_CAP + 1).unwrap();
        prune(&dir, &tree).unwrap();
        assert!(!dir.join("target").exists());
        // A `build` that is itself a link is not read through: what it points at stays whole.
        write(&outside.join("shared-publication-x/y"), "outside");
        remove(&tree.join("build")).unwrap();
        std::os::unix::fs::symlink(&outside, tree.join("build")).unwrap();
        prune(&dir, &tree).unwrap();
        assert!(outside.join("shared-publication-x/y").is_file(), "nothing is pruned through a linked build");
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&outside);
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn only_an_apfs_volume_clones() {
        assert!(clones(&std::env::temp_dir()), "the temporary directory is on the APFS data volume");
        assert!(!clones(Path::new("/dev")), "devfs has no clones");
        assert!(!clones(Path::new("/no/such/path")), "an unreadable volume is taken as one without clones");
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
