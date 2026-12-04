//! The guest's link and publication, started beside the host tests before the cook, from a
//! snapshot of the last cook's data. A code change that the publisher refuses (a resident call into
//! a code module, a cross-cold edge, a section no image owns) or that no longer binds the layout
//! profile used to fail only after the cook, the after-cook tests and the guest compile; here it
//! fails at the first phase boundary after this link has run.
//! The real guest step never waits for it: one still running then is stopped and logged as
//! abandoned, and the real build decides.
//!
//! It never decides what ships. The snapshot (`.hkpsx/prelink/tree`) is a clone of the sources and
//! the last cook's `data/` and `.hkpsx/`, with its own build directory and cargo targets, so nothing
//! it writes reaches the checkout, the disc or the cook store. It stops the build only on a
//! publisher refusal or a profile bind failure whose message names no item the cook generates; a
//! link overflow, the module pool rule, a compile error or anything else passes, and the real guest
//! build after the cook decides. Every verdict, and the real guest step's outcome after it, goes to
//! `.hkpsx/prelink/history.jsonl`, so the passes the real build then refused can be counted.
//!
//! A tree that has never finished a build (no `.hkpsx/build-normal.json`) has no cook to link
//! against: the prelink is skipped. `HK_PRELINK=0` turns it off.
use std::collections::BTreeSet;
use std::io::Write;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Instant;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

const DIR: &str = ".hkpsx/prelink";

/// What the snapshot holds, repo-relative: every file at the top of the repository (the manifests,
/// the toolchain, the gate and SDK pins), the guest's sources, the host scripts and tools that link
/// and publish it, and the last cook's outputs. `.psoxide` and `.venv` are linked, not copied:
/// nothing in the guest build writes the SDK sources or the interpreter.
const SOURCES: &[&str] = &["game", "shared", "host", "tools", "intro", "data", ".hkpsx"];
const LINKED: &[&str] = &[".psoxide", ".venv", ".cargo"];

/// Directories never copied: cargo targets, Python caches, the prelink's own state and the cook memo.
fn skipped(rel: &str, name: &str) -> bool {
    name == "target" || name == "__pycache__" || rel == DIR || rel == ".hkpsx/cook-memo"
}

/// Publisher and profile refusals whose subject is code the guest links. Matched in the log; the
/// message from the match to the next blank line is the refusal's text.
const STOPS: &[(&str, &str)] = &[
    ("resident call(s) into a code module", "resident call into a module"),
    ("cross-cold dependency:", "cross-cold dependency"),
    ("unapproved caller ", "unapproved resident caller"),
    ("unsupported resident binding", "unsupported resident binding"),
    ("allocated section omitted", "section without an owner"),
    ("HI16 target bounds", "HI16 target bounds"),
    ("the layout profile binds", "layout profile bind"),
    ("layout's recorded placement", "layout profile placement"),
];

pub(crate) struct Prelink {
    child: Option<Child>,
    start: Instant,
    log: PathBuf,
    tree: PathBuf,
    verdict: Option<Verdict>,
}

#[derive(Clone)]
struct Verdict {
    stop: bool,
    rule: String,
    detail: String,
    seconds: f64,
}

/// Snapshot the tree and start the guest build in it, or `None` on a tree with no cook to link.
pub(crate) fn start(root: &Path) -> Result<Option<Prelink>> {
    if std::env::var("HK_PRELINK").is_ok_and(|v| v == "0") {
        return Ok(None);
    }
    if !root.join(".hkpsx/build-normal.json").is_file() || !root.join("data/regions.rs").is_file() {
        println!("[t+{:7.1}s]   prelink: skipped (no finished build to link against)", crate::build_clock());
        return Ok(None);
    }
    let start = Instant::now();
    let dir = root.join(DIR);
    let tree = dir.join("tree");
    std::fs::create_dir_all(&tree)?;
    let mut copied = 0usize;
    for entry in std::fs::read_dir(root)? {
        let entry = entry?;
        if entry.file_type()?.is_file() {
            let name = entry.file_name().to_string_lossy().into_owned();
            copied += sync(&entry.path(), &tree.join(&name), &name)?;
        }
    }
    for rel in SOURCES {
        copied += sync(&root.join(rel), &tree.join(rel), rel)?;
    }
    for rel in LINKED {
        let link = tree.join(rel);
        if std::fs::read_link(&link).ok().as_deref() != Some(root.join(rel).as_path()) {
            let _ = std::fs::remove_file(&link);
            std::os::unix::fs::symlink(root.join(rel), &link)?;
        }
    }
    let log = dir.join("log.txt");
    let out = std::fs::File::create(&log)?;
    let mut command = Command::new(root.join(".venv/bin/python"));
    command
        .arg(tree.join("host/build_guest.py"))
        .arg("--no-prepass")
        .current_dir(&tree)
        .stdin(Stdio::null())
        .stdout(out.try_clone()?)
        .stderr(out);
    let child = spawn_low(&mut command)?;
    println!(
        "[t+{:7.1}s]   prelink: started from the last cook ({copied} files refreshed in {:.1}s), log {}",
        crate::build_clock(),
        start.elapsed().as_secs_f64(),
        log.display()
    );
    Ok(Some(Prelink { child: Some(child), start, log, tree, verdict: None }))
}

impl Prelink {
    /// At a phase boundary: an error if the prelink has finished with a stop, otherwise nothing.
    pub(crate) fn check(&mut self, root: &Path, at: At) -> Result<()> {
        if self.verdict.is_none() {
            let Some(child) = self.child.as_mut() else { return Ok(()) };
            let status = if at == At::Wait { Some(child.wait()?) } else { child.try_wait()? };
            if status.is_none() && at == At::GuestStep {
                // The real guest step never waits for it: stop it and let the real build decide. Cargo
                // writes a unit's fingerprint only after the unit builds, so a killed build leaves the
                // snapshot's targets to finish next time, not broken.
                stop_group(self.child.take());
                let seconds = self.start.elapsed().as_secs_f64();
                println!("[t+{:7.1}s]   prelink: abandoned after {seconds:.1}s (the guest step is due)", crate::build_clock());
                let line = serde_json::json!({"time": now(), "verdict": "abandoned", "seconds": (seconds * 10.0).round() / 10.0});
                append(root, &line)?;
                self.verdict = Some(Verdict { stop: false, rule: "abandoned".into(), detail: String::new(), seconds });
                return Ok(());
            }
            let Some(status) = status else { return Ok(()) };
            self.child = None;
            let verdict = self.judge(status.success())?;
            println!(
                "[t+{:7.1}s]   prelink: {} ({}) after {:.1}s",
                crate::build_clock(),
                if verdict.stop { "stop" } else { "pass" },
                verdict.rule,
                verdict.seconds
            );
            record(root, &verdict)?;
            self.verdict = Some(verdict);
        }
        match &self.verdict {
            Some(v) if v.stop => Err(format!(
                "the guest link before the cook was refused ({}); the full log is {}:\n{}",
                v.rule,
                self.log.display(),
                v.detail
            )
            .into()),
            _ => Ok(()),
        }
    }

    fn judge(&self, success: bool) -> Result<Verdict> {
        let seconds = self.start.elapsed().as_secs_f64();
        let (stop, rule, detail) = if success {
            (false, "linked and published".to_owned(), String::new())
        } else {
            classify(&std::fs::read_to_string(&self.log).unwrap_or_default(), &data_items(&self.tree))
        };
        Ok(Verdict { stop, rule, detail, seconds })
    }
}

/// A failed prelink's log: whether it stops the build, the rule, and the text that says so.
fn classify(log: &str, defined: &BTreeSet<String>) -> (bool, String, String) {
    let lines: Vec<&str> = log.lines().collect();
    for (pattern, rule) in STOPS {
        let Some(at) = lines.iter().position(|l| l.contains(pattern)) else { continue };
        // The message ends at a blank line or the Python traceback that follows it, whose paths and
        // names are not the refusal's subject.
        let end = lines[at + 1..]
            .iter()
            .position(|l| l.trim().is_empty() || l.starts_with("Traceback "))
            .map_or(lines.len(), |n| at + 1 + n)
            .min(at + 60);
        let detail = lines[at..end].join("\n");
        if detail.contains("data/") {
            return (false, format!("{rule}, naming a data file"), detail);
        }
        // A refusal naming an item a cooked data/*.rs defines may be the cook's to fix, which the
        // old data cannot show: it passes.
        if let Some(name) = identifiers(&detail).into_iter().find(|w| w.len() > 3 && defined.contains(*w)) {
            return (false, format!("{rule}, naming the generated item {name}"), detail);
        }
        return (true, (*rule).into(), detail);
    }
    // Not a refusal it can attribute to code: the last lines say what it was.
    (false, "failed on something else".into(), lines[lines.len().saturating_sub(8)..].join("\n"))
}

impl Drop for Prelink {
    /// A build that ends before the guest step leaves no guest build running behind it.
    fn drop(&mut self) {
        stop_group(self.child.take());
    }
}

/// Where a check happens: a phase boundary, the real guest step (which abandons a prelink still
/// running), or the end of the `prelink` command (which waits for it).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum At {
    Boundary,
    GuestStep,
    Wait,
}

/// `Prelink::check` when there is one.
pub(crate) fn boundary(prelink: &mut Option<Prelink>, root: &Path, at: At) -> Result<()> {
    prelink.as_mut().map_or(Ok(()), |p| p.check(root, at))
}

/// How nice the prelink runs: it takes the CPU the cook, the host tests and the other lanes leave idle.
const NICENESS: libc::c_int = 15;

/// Spawn `command` in a process group of its own (so it can be stopped whole) at `NICENESS`, which
/// cargo, rustc and the publisher inherit.
fn spawn_low(command: &mut Command) -> std::io::Result<Child> {
    command.process_group(0);
    // SAFETY: setpriority(2) is async-signal-safe and touches only the forked child.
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

/// The real guest step's outcome, after the verdict it followed, for counting false passes.
pub(crate) fn record_guest(root: &Path, ok: bool) {
    let line = serde_json::json!({"time": now(), "guest": if ok { "ok" } else { "failed" }});
    let _ = append(root, &line);
}

fn record(root: &Path, v: &Verdict) -> Result<()> {
    let line = serde_json::json!({
        "time": now(), "verdict": if v.stop { "stop" } else { "pass" }, "rule": v.rule,
        "seconds": (v.seconds * 10.0).round() / 10.0, "detail": v.detail,
    });
    append(root, &line)
}

fn append(root: &Path, line: &serde_json::Value) -> Result<()> {
    let mut file =
        std::fs::OpenOptions::new().create(true).append(true).open(root.join(DIR).join("history.jsonl"))?;
    writeln!(file, "{line}")?;
    Ok(())
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Every name a cooked `data/*.rs` defines.
fn data_items(tree: &Path) -> BTreeSet<String> {
    let mut defined = BTreeSet::new();
    for entry in std::fs::read_dir(tree.join("data")).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.extension().is_some_and(|e| e == "rs") {
            let source = std::fs::read_to_string(&path).unwrap_or_default();
            for pair in identifiers(&source).windows(2) {
                if ["fn", "static", "const", "struct", "enum", "mod", "type"].contains(&pair[0]) {
                    defined.insert(pair[1].to_owned());
                }
            }
        }
    }
    defined
}

fn identifiers(text: &str) -> Vec<&str> {
    text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .filter(|w| w.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_'))
        .collect()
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
            if skipped(&child, &name) {
                continue;
            }
            copied += sync(&entry.path(), &dst.join(&name), &child)?;
            seen.insert(name);
        }
        for entry in std::fs::read_dir(dst)? {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if !seen.contains(&name) && !skipped(&format!("{rel}/{name}"), &name) {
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

    fn defined() -> BTreeSet<String> {
        ["SCENE_ARENA_BYTES", "hornet_art"].iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn a_resident_call_into_a_module_stops() {
        let log = "x\nError: 1 resident call(s) into a code module that host/module_edges.json does not approve:\n  \
                   hk_psx::render::draw -> [dialogue] hk_psx::dialogue::tick\nA resident function traps\nTraceback (most recent call last):\n  hornet_art";
        let (stop, rule, detail) = classify(log, &defined());
        assert!(stop, "{rule}");
        assert!(detail.contains("render::draw") && !detail.contains("Traceback"));
    }

    #[test]
    fn overflow_pool_and_other_failures_pass() {
        for log in [
            "rust-lld: error: section '.bss' will not fit in region 'IMAGE': overflowed by 4 bytes",
            "Error: whole room plus carried package exceeds fixed pool: 9 of 8",
            "error[E0425]: cannot find value `X` in this scope",
        ] {
            assert!(!classify(log, &defined()).0, "{log}");
        }
    }

    #[test]
    fn a_prelink_still_running_when_the_guest_step_is_due_is_abandoned() {
        let root = std::env::temp_dir().join(format!("hk-prelink-test-{}", std::process::id()));
        std::fs::create_dir_all(root.join(DIR)).unwrap();
        let child = spawn_low(Command::new("sh").args(["-c", "sleep 30 & wait"])).unwrap();
        let group = child.id() as i32;
        // SAFETY: getpriority(2) reads the child's nice value.
        assert!(unsafe { libc::getpriority(libc::PRIO_PROCESS, group as libc::id_t) } >= NICENESS, "the prelink runs niced");
        let mut prelink =
            Prelink { child: Some(child), start: Instant::now(), log: root.join("log"), tree: root.clone(), verdict: None };
        let start = Instant::now();
        prelink.check(&root, At::Boundary).unwrap();
        assert!(prelink.verdict.is_none(), "a boundary never waits");
        prelink.check(&root, At::GuestStep).unwrap();
        assert!(start.elapsed().as_secs() < 5, "the guest step did not wait");
        // SAFETY: signal 0 only asks whether the group still has a process.
        assert_ne!(unsafe { libc::kill(-group, 0) }, 0, "the whole group is gone, the sleep included");
        let history = std::fs::read_to_string(root.join(DIR).join("history.jsonl")).unwrap();
        assert!(history.contains("\"verdict\":\"abandoned\""), "{history}");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_refusal_naming_generated_data_passes() {
        let cross = "cross-cold dependency: f in .mod_a reaches g of module hornet_art";
        let (stop, rule, _) = classify(cross, &defined());
        assert!(!stop && rule.contains("hornet_art"), "{rule}");
        assert!(!classify("cross-cold dependency: in data/modules.rs", &defined()).0);
    }
}
