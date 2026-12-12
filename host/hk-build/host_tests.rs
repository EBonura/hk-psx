//! The Python host suite (tests/test_*.py), split in two so a code regression fails a build in
//! minutes rather than after the whole cook.
//!
//! `tests/before_cook.txt` lists the modules that read nothing the cook writes. They run before the
//! cook starts; every other module runs after it, where the whole suite used to run. Each module
//! runs once per build either way.
//!
//! The list is not trusted. The before-cook modules run under the step tracer
//! (`host/step_trace/sitecustomize.py`), and the build stops if one of their Python processes read,
//! listed, probed or wrote anything under the cook's output directories (`data/`, `build/`, `dist/`,
//! `.hkpsx/` apart from the pre-cook files in `PRE_COOK`), or if one of them skipped a test (the
//! suite's way of saying "this output is not there yet"). The tracer cannot see what a non-Python
//! subprocess reads, so a before-cook module may run only rustc and the test binaries rustc built for
//! it (tests/test_before_cook.py checks that the Rust it compiles reads no files); anything else
//! (cargo, git, another tool, an untraced Python) stops the build too. `cargo hk-build test-split`,
//! run on a checkout that has never cooked, classifies every module the same way and prints the list.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Stdio;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// Which modules to run.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Suite {
    /// The modules `tests/before_cook.txt` lists, traced and checked.
    BeforeCook,
    /// Every other module.
    AfterCook,
}

/// What exists under the output directories before the cook starts: the doctor's record, the
/// venv lock stamp and the hydrated SDK's record and archive (prepare_cook writes all four first),
/// and this suite's own logs and traces.
const PRE_COOK: &[&str] = &[
    ".hkpsx/doctor.json",
    ".hkpsx/python-lock.sha256",
    ".hkpsx/sdk.json",
    ".hkpsx/sdk-archive.tar",
    ".hkpsx/host-tests",
    // The cook memos' default home (HK_COOK_MEMO, else here): regenerable answers that never change
    // one (host/quantize.py memo_root), which the step tracer's own policy leaves out too.
    ".hkpsx/cook-memo",
];

/// The directories the cook and the guest build write into.
const OUTPUT_DIRS: &[&str] = &["data", "build", "dist", ".hkpsx"];

/// HK_COOK_JOBS (default 6): how many modules run at once.
fn jobs() -> usize {
    std::env::var("HK_COOK_JOBS").ok().and_then(|v| v.parse().ok()).unwrap_or(6).max(1)
}

fn is_module_name(name: &str) -> bool {
    name.starts_with("test_") && name.ends_with(".py") && !name.contains('/')
}

fn before_cook_list(root: &Path) -> Result<BTreeSet<String>> {
    let path = root.join("tests/before_cook.txt");
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut listed = BTreeSet::new();
    for line in text.lines() {
        let line = line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        if !is_module_name(line) {
            return Err(format!("tests/before_cook.txt lists {line}, which is not a tests/test_*.py module name").into());
        }
        if !root.join("tests").join(line).is_file() {
            return Err(format!("tests/before_cook.txt lists {line}, which is not in tests/").into());
        }
        listed.insert(line.to_string());
    }
    Ok(listed)
}

fn all_modules(root: &Path) -> Result<Vec<String>> {
    let mut modules: Vec<String> = std::fs::read_dir(root.join("tests"))?
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|n| is_module_name(n))
        .collect();
    modules.sort();
    Ok(modules)
}

/// One module's run.
struct Outcome {
    module: String,
    status: std::process::ExitStatus,
    seconds: f64,
    /// `OK (skipped=N)` / `FAILED (..., skipped=N)` in its output.
    skipped: usize,
    /// Output-directory paths its Python processes touched (traced runs only).
    touched: Vec<String>,
    /// What it ran that the tracer cannot follow, other than rustc and the binaries rustc built
    /// (traced runs only).
    untraced: Vec<String>,
}

impl Outcome {
    /// 5: the module holds no tests (unittest's "NO TESTS RAN").
    fn passed(&self) -> bool {
        self.status.success() || self.status.code() == Some(5)
    }
}

fn log_path(root: &Path, module: &str) -> PathBuf {
    root.join(".hkpsx/host-tests").join(format!("{module}.log"))
}

fn skipped_count(log: &str) -> usize {
    // unittest's summary line: "OK (skipped=3)" or "FAILED (failures=1, skipped=2)".
    log.lines()
        .rev()
        .find(|l| l.starts_with("OK") || l.starts_with("FAILED"))
        .and_then(|l| l.split("skipped=").nth(1))
        .and_then(|rest| rest.trim_end_matches(')').split(|c: char| !c.is_ascii_digit()).next().map(str::to_string))
        .and_then(|n| n.parse().ok())
        .unwrap_or(0)
}

/// Output-directory paths one module's traced processes touched, and what it ran that the tracer
/// cannot follow, apart from rustc and the binaries those rustc runs wrote (`-o`).
fn read_trace(root: &Path, trace: &Path) -> Result<(Vec<String>, Vec<String>)> {
    let prefixes: Vec<String> = OUTPUT_DIRS.iter().map(|d| format!("{}/{d}/", root.display())).collect();
    let dirs: Vec<String> = OUTPUT_DIRS.iter().map(|d| format!("{}/{d}", root.display())).collect();
    let allowed: Vec<String> = PRE_COOK.iter().map(|p| format!("{}/{p}", root.display())).collect();
    let is_output = |path: &str| {
        let under = prefixes.iter().any(|p| path.starts_with(p.as_str())) || dirs.iter().any(|d| path == d);
        under
            && !allowed
                .iter()
                .any(|a| path == a || path.starts_with(&format!("{a}/")))
    };
    // The module's own scratch (a temporary directory it made under .hkpsx and removed, an atomic
    // write's temporary file): there when it was touched, gone when the module ended. What the
    // cook writes stays, and a probe that found nothing ("absent") is a dependency on the cook.
    let scratch = |path: &str, state: Option<&str>| state != Some("absent") && !Path::new(path).exists();
    let (mut touched, mut untraced) = (BTreeSet::new(), BTreeSet::new());
    // rustc's outputs, and every untraced launch with its resolved program and its command line.
    let (mut built, mut launched) = (BTreeSet::new(), Vec::new());
    let mut starts = BTreeSet::new();
    let mut ends = BTreeSet::new();
    for entry in std::fs::read_dir(trace)? {
        let name = entry?.file_name().to_string_lossy().to_string();
        if let Some(pid) = name.strip_suffix(".start") {
            starts.insert(pid.to_string());
        } else if let Some(pid) = name.strip_suffix(".json") {
            ends.insert(pid.to_string());
            let record: serde_json::Value = serde_json::from_slice(&std::fs::read(trace.join(&name))?)?;
            for field in ["reads", "probes", "lists", "modules", "json_reads"] {
                if let Some(map) = record[field].as_object() {
                    for (path, state) in map {
                        // Probing an output directory itself says nothing: prepare_tools makes all four.
                        let bare_dir = field == "probes" && dirs.iter().any(|d| path == d);
                        if is_output(path) && !bare_dir && !scratch(path, state.as_str()) {
                            touched.insert(format!("{field} {path}"));
                        }
                    }
                }
            }
            for field in ["writes", "removed", "rmtree"] {
                if let Some(list) = record[field].as_array() {
                    for path in list.iter().filter_map(|p| p.as_str()) {
                        if is_output(path) && Path::new(path).exists() {
                            touched.insert(format!("{field} {path}"));
                        }
                    }
                }
            }
            // Descriptor-relative renames and listings, os.system/exec/fork and trace errors: not
            // subprocess launches, which come whole in "untraced" below.
            if let Some(list) = record["unskippable"].as_array() {
                untraced.extend(
                    list.iter()
                        .filter_map(|p| p.as_str())
                        .filter(|p| !p.starts_with("subprocess "))
                        .map(str::to_string),
                );
            }
            if let Some(list) = record["untraced"].as_array() {
                for spawn in list {
                    let argv: Vec<&str> = spawn["argv"].as_array().into_iter().flatten().filter_map(|a| a.as_str()).collect();
                    let cwd = Path::new(spawn["cwd"].as_str().unwrap_or(""));
                    if argv.first() == Some(&"rustc") {
                        if let Some(at) = argv.iter().position(|a| *a == "-o") {
                            if let Some(out) = argv.get(at + 1) {
                                built.insert(cwd.join(out));
                            }
                        }
                    }
                    launched.push((cwd.join(argv.first().copied().unwrap_or("")), argv.join(" ")));
                }
            }
            // `cargo run` (accounted for by the step cache through cargo's dep-info) builds and runs a
            // program whose reads nothing here sees.
            if let Some(list) = record["spawns"].as_array() {
                for spawn in list.iter().filter(|s| s["kind"] == "cargo-run") {
                    let argv: Vec<&str> = spawn["argv"].as_array().into_iter().flatten().filter_map(|a| a.as_str()).collect();
                    untraced.insert(format!("runs {}", argv.join(" ")));
                }
            }
        }
    }
    for pid in starts.difference(&ends) {
        touched.insert(format!("process {pid} left no trace (it crashed or was killed)"));
    }
    for (program, line) in launched {
        if program.file_name().is_some_and(|n| n == "rustc") && line.starts_with("rustc ") || built.contains(&program) {
            continue;
        }
        untraced.insert(format!("runs {line}"));
    }
    Ok((touched.into_iter().collect(), untraced.into_iter().collect()))
}

/// Run `modules`, `jobs` at a time, longest first by the last run's times
/// (`.hkpsx/host-tests/times.json`), traced when `trace` is set.
///
/// The modules share no scratch paths: every test writes into its own temporary directory, the
/// few fixed `.hkpsx/<name>` build directories belong to one module each, and the shared cargo
/// target directories (shared/hk-sim, `.hkpsx/psx-fx-target`, game/) are locked by cargo, so two
/// modules wanting one wait for each other. Each module runs as `unittest discover -s tests -p
/// <file>`, which imports it exactly as the whole-suite discovery did. A module's output is kept
/// in `.hkpsx/host-tests/<module>.log`.
fn run_modules(root: &Path, mut modules: Vec<String>, trace: bool, jobs: usize) -> Result<Vec<Outcome>> {
    let dir = root.join(".hkpsx/host-tests");
    std::fs::create_dir_all(&dir)?;
    let times_path = dir.join("times.json");
    let mut times: BTreeMap<String, f64> = std::fs::read(&times_path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    // Unknown modules first (they may be slow), then the slowest.
    modules.sort_by(|a, b| {
        let t = |m: &String| times.get(m).copied().unwrap_or(f64::INFINITY);
        t(b).partial_cmp(&t(a)).unwrap_or(std::cmp::Ordering::Equal)
    });
    let trace_root = dir.join("trace");
    let python_path = match std::env::var("PYTHONPATH") {
        Ok(old) if !old.is_empty() => format!("{}:{old}", root.join("host/step_trace").display()),
        _ => root.join("host/step_trace").display().to_string(),
    };
    let mut pending = modules.into_iter();
    let mut running: Vec<(String, std::process::Child, std::time::Instant)> = Vec::new();
    let mut outcomes = Vec::new();
    loop {
        while running.len() < jobs {
            let Some(module) = pending.next() else { break };
            let log = std::fs::File::create(log_path(root, &module))?;
            let mut command = std::process::Command::new(crate::venv_python(root));
            command
                .args(["-m", "unittest", "discover", "-s", "tests", "-p", &module, "-q"])
                .env("HK_PRE_BUILD", "1")
                .current_dir(root)
                .stdin(Stdio::null())
                .stdout(log.try_clone()?)
                .stderr(log);
            if trace {
                let module_trace = trace_root.join(&module);
                if module_trace.exists() {
                    std::fs::remove_dir_all(&module_trace)?;
                }
                std::fs::create_dir_all(&module_trace)?;
                command
                    .env("PYTHONPATH", &python_path)
                    .env("HK_STEP_TRACE", &module_trace)
                    .env_remove("HK_STEP_SOURCE")
                    .env_remove("HK_STEP_IGNORE");
            }
            running.push((module, command.spawn()?, std::time::Instant::now()));
        }
        if running.is_empty() {
            break;
        }
        let mut index = 0;
        while index < running.len() {
            if let Some(status) = running[index].1.try_wait()? {
                let (module, _, began) = running.swap_remove(index);
                let seconds = began.elapsed().as_secs_f64();
                times.insert(module.clone(), seconds);
                let log = std::fs::read_to_string(log_path(root, &module)).unwrap_or_default();
                let (touched, untraced) = if trace {
                    let module_trace = trace_root.join(&module);
                    let found = read_trace(root, &module_trace)?;
                    std::fs::remove_dir_all(&module_trace)?;
                    found
                } else {
                    (Vec::new(), Vec::new())
                };
                outcomes.push(Outcome { skipped: skipped_count(&log), module, status, seconds, touched, untraced });
            } else {
                index += 1;
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    std::fs::write(&times_path, serde_json::to_vec_pretty(&times)?)?;
    outcomes.sort_by(|a, b| a.module.cmp(&b.module));
    Ok(outcomes)
}

/// Run one half of the suite and fail the build on any failure; the before-cook half also fails
/// on a module that touched the cook's outputs or skipped a test.
pub(crate) fn run(root: &Path, suite: Suite) -> Result<()> {
    let start = std::time::Instant::now();
    let listed = before_cook_list(root)?;
    let modules: Vec<String> = all_modules(root)?
        .into_iter()
        .filter(|m| listed.contains(m) == (suite == Suite::BeforeCook))
        .collect();
    let jobs = jobs();
    let label = match suite {
        Suite::BeforeCook => "python unittest, before the cook",
        Suite::AfterCook => "python unittest, after the cook",
    };
    println!("[t+{:7.1}s] + {label}: {} modules, {jobs} at a time", crate::build_clock(), modules.len());
    let outcomes = run_modules(root, modules, suite == Suite::BeforeCook, jobs)?;
    crate::step_done(label, start);
    let mut failed = 0;
    for outcome in &outcomes {
        if !outcome.passed() {
            failed += 1;
            println!("--- {} failed with {}:", outcome.module, outcome.status);
            print!("{}", std::fs::read_to_string(log_path(root, &outcome.module)).unwrap_or_default());
        }
    }
    if failed > 0 {
        return Err(format!("the host test suite failed: {failed} module(s)").into());
    }
    let mut misplaced = Vec::new();
    for outcome in outcomes.iter().filter(|_| suite == Suite::BeforeCook) {
        if !outcome.touched.is_empty() || !outcome.untraced.is_empty() || outcome.skipped > 0 {
            println!("--- {} is listed in tests/before_cook.txt but depends on the cook or runs untraced programs:", outcome.module);
            if outcome.skipped > 0 {
                println!("  skipped {} test(s) (see {})", outcome.skipped, log_path(root, &outcome.module).display());
            }
            for path in outcome.touched.iter().chain(&outcome.untraced).take(20) {
                println!("  {path}");
            }
            misplaced.push(outcome.module.clone());
        }
    }
    if !misplaced.is_empty() {
        return Err(format!(
            "{} before-cook test module(s) depend on the cook or run what the trace cannot follow; \
             take them out of tests/before_cook.txt: {}",
            misplaced.len(),
            misplaced.join(", ")
        )
        .into());
    }
    Ok(())
}

/// `cargo hk-build test-split`: on a checkout with no cook outputs, run every module traced and
/// print which ones belong before the cook (passed, skipped nothing, touched no output path).
pub(crate) fn classify(root: &Path) -> Result<()> {
    for dir in ["data", "build", "dist"] {
        // prepare_tools creates the directories; a checkout that has cooked has something in them.
        if std::fs::read_dir(root.join(dir)).is_ok_and(|mut entries| entries.next().is_some()) {
            return Err(format!(
                "{dir}/ is not empty: classify on a checkout that has never cooked (a fresh worktree), \
                 or every module would see outputs a fresh clone lacks"
            )
            .into());
        }
    }
    let outcomes = run_modules(root, all_modules(root)?, true, jobs())?;
    let mut report = serde_json::Map::new();
    let mut before = Vec::new();
    for outcome in &outcomes {
        let fits = outcome.passed() && outcome.skipped == 0 && outcome.touched.is_empty() && outcome.untraced.is_empty();
        if fits {
            before.push(outcome.module.clone());
        }
        report.insert(
            outcome.module.clone(),
            serde_json::json!({
                "before_cook": fits,
                "status": outcome.status.code(),
                "skipped": outcome.skipped,
                "seconds": outcome.seconds,
                "touched": outcome.touched,
                "untraced": outcome.untraced,
            }),
        );
    }
    let path = root.join(".hkpsx/host-tests/split.json");
    std::fs::write(&path, serde_json::to_vec_pretty(&report)?)?;
    println!("{} of {} modules need no cook output; report in {}", before.len(), outcomes.len(), path.display());
    for module in &before {
        println!("{module}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{read_trace, skipped_count};

    #[test]
    fn allows_rustc_and_what_it_built_and_nothing_else_untraced() {
        let dir = std::env::temp_dir().join(format!("hk-host-tests-trace-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let record = serde_json::json!({
            "unskippable": ["subprocess ['rustc', ...]"],
            "untraced": [
                {"argv": ["rustc", "--test", "tests/x_runtime.rs", "-o", "/tmp/hk-x/test"], "cwd": "/repo"},
                {"argv": ["/tmp/hk-x/test"], "cwd": "/repo"},
                {"argv": ["rustc", "--test", "y.rs", "-o", "scratch/probe"], "cwd": "/repo"},
                {"argv": ["scratch/probe", "--test-threads=1"], "cwd": "/repo"},
                {"argv": ["git", "rev-parse", "HEAD"], "cwd": "/repo"},
                {"argv": ["/tmp/other/test"], "cwd": "/repo"},
            ],
            "spawns": [{"kind": "cargo-run", "argv": ["cargo", "run", "--example", "e"]}, {"kind": "interpreter-query", "argv": ["file"]}],
        });
        std::fs::write(dir.join("1.start"), "").unwrap();
        std::fs::write(dir.join("1.json"), serde_json::to_vec(&record).unwrap()).unwrap();
        let (touched, untraced) = read_trace(std::path::Path::new("/repo"), &dir).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(touched.is_empty());
        assert_eq!(untraced, ["runs /tmp/other/test", "runs cargo run --example e", "runs git rev-parse HEAD"]);
    }

    #[test]
    fn reads_the_skip_count_from_the_summary() {
        assert_eq!(skipped_count("....\nRan 4 tests in 0.1s\n\nOK\n"), 0);
        assert_eq!(skipped_count("Ran 9 tests in 1s\n\nOK (skipped=7)\n"), 7);
        assert_eq!(skipped_count("Ran 9 tests\n\nFAILED (failures=1, skipped=2)\n"), 2);
        assert_eq!(skipped_count("Ran 0 tests in 0.000s\n\nNO TESTS RAN\n"), 0);
    }
}
