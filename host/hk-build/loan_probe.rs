//! Two fresh, non-publishing links. The standard driver deliberately stops
//! at the flat pool check. This tool accepts only that specific refusal and
//! requires all linked inputs to converge before exercising warm transitions.
use super::{digest, loan_layout, Result};
use std::{
    ffi::OsStr,
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

fn run_logged(command: &mut Command, path: &Path) -> Result<()> {
    let output = command.stdout(fs::File::create(path)?).status()?;
    if !output.success() {
        return Err(format!("failed to generate {}", path.display()).into());
    }
    Ok(())
}

fn link(python: &OsStr, out: &Path, target: &Path, table: &Path) -> Result<(PathBuf, PathBuf)> {
    fs::create_dir(out)?;
    let log = fs::File::create(out.join("build.log"))?;
    let status = Command::new(python)
        .args(["-B", "host/build_guest.py", "--no-prepass", "--work"])
        .arg(out)
        .env("HK_ROOM_LOANS_RS", table)
        .env("CARGO_TARGET_DIR", target)
        .env("HK_INTRO", "1")
        .env("HK_HOT_LAYOUT", "0")
        .env_remove("HK_DEV_RAM")
        .env_remove("HK_GUEST_FEATURES")
        .env_remove("HK_HORNET_ART")
        .env_remove("HK_MEASURE_OVERLAP")
        .env_remove("HK_AUDIO_PROBE")
        .env_remove("PSOXIDE_PANIC_MESSAGES")
        .stdout(log.try_clone()?)
        .stderr(log)
        .status()?;
    let report = fs::read_to_string(out.join("build.log"))?;
    if status.code() != Some(1)
        || out.join("runtime.exe").exists()
        || !report.lines().any(|s| {
            s.starts_with("hk-module-publish: room ")
                && s.contains("cannot hold the owned ability packs")
        })
    {
        return Err(format!(
            "expected only a flat pool refusal, inspect {}/build.log",
            out.display()
        )
        .into());
    }
    let publications = fs::read_dir(out)?.collect::<std::io::Result<Vec<_>>>()?;
    let mut publications = publications.iter().filter(|e| {
        e.file_name()
            .to_string_lossy()
            .starts_with("shared-publication-")
    });
    let exe = publications
        .next()
        .ok_or("no publication")?
        .path()
        .join("images/final/runtime.exe");
    if publications.next().is_some() {
        return Err("multiple publications".into());
    }
    let key = digest(out.to_str().ok_or("non-UTF8 work path")?.as_bytes());
    let elf = target
        .join("hk-guest")
        .join(&key[..12])
        .join("mipsel-sony-psx/release/hk-psx.exe");
    Ok((elf, exe))
}

pub(super) fn run(python: &OsStr, work: &Path, banks: &OsStr, report: &OsStr) -> Result<()> {
    fs::create_dir(work)?;
    let work = work.canonicalize()?;
    // An explicit host cache can be shared across attempts. Both guest
    // targets are still fresh because the driver keys them by output path.
    let target = match std::env::var_os("CARGO_TARGET_DIR") {
        Some(path) => std::path::absolute(path)?,
        None => work.join("target"),
    };
    let mut table = Path::new("host/hk-build/loan_placeholder.rs").canonicalize()?;
    let mut previous = None;
    for pass in ["reserve", "relink"] {
        let out = work.join(pass);
        let (elf, exe) = link(python, &out, &target, &table)?;
        let mut command = Command::new(std::env::current_exe()?);
        command
            .arg(out.join("transport-config.json"))
            .arg(out.join("chunks"))
            .arg(banks)
            .arg(report);
        let input = out.join("inputs.txt");
        run_logged(&mut command, &input)?;
        let rows = fs::read_to_string(input)?;
        let plan = loan_layout::plan(&rows)?;
        let source = format!("{plan:?}\n");
        let next = out.join("placements.rs");
        fs::write(&next, &source)?;
        if let Some(first) = previous {
            if rows != first || fs::read_to_string(table)? != source {
                return Err("room loan inputs changed after relink".into());
            }
            let model = out.join("history.rs");
            command
                .arg("--verify-guest")
                .arg(elf)
                .arg(exe)
                .arg("--history");
            run_logged(&mut command, &model)?;
            let check = out.join("history");
            let built = Command::new("rustc")
                .args(["--edition=2021", "-O", "-C", "overflow-checks=yes"])
                .arg(model)
                .arg("-o")
                .arg(&check)
                .status()?;
            if !built.success() || !Command::new(check).stdin(Stdio::null()).status()?.success() {
                return Err("warm placement verification failed".into());
            }
            eprintln!("Diagnostic placement converged. Flat pool publication remains blocked.");
            return Ok(());
        }
        previous = Some(rows);
        table = next;
    }
    Err("missing relink".into())
}
