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

/// One guest link into `out` with `table` as the room loan table. The dev
/// 8 MiB layout is kept only when asked for (`publish`); the probe never uses it.
fn guest(python: &OsStr, out: &Path, target: &Path, table: &Path, dev: bool) -> Result<std::process::ExitStatus> {
    fs::create_dir(out)?;
    let log = fs::File::create(out.join("build.log"))?;
    let mut command = Command::new(python);
    command
        .args(["-B", "host/build_guest.py", "--no-prepass", "--work"])
        .arg(out)
        .env("HK_ROOM_LOANS_RS", table)
        .env("CARGO_TARGET_DIR", target)
        .env("HK_INTRO", "1")
        .env("HK_HOT_LAYOUT", "0")
        .env_remove("HK_GUEST_FEATURES")
        .env_remove("HK_HORNET_ART")
        .env_remove("HK_MEASURE_OVERLAP")
        .env_remove("HK_AUDIO_PROBE")
        .env_remove("PSOXIDE_PANIC_MESSAGES");
    if dev {
        command.env("HK_DEV_RAM", "8");
    } else {
        command.env_remove("HK_DEV_RAM");
    }
    Ok(command.stdout(log.try_clone()?).stderr(log).status()?)
}

fn link(python: &OsStr, out: &Path, target: &Path, table: &Path) -> Result<(PathBuf, PathBuf)> {
    let status = guest(python, out, target, table, false)?;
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
    publication(out, target)
}

/// The ELF and the shared publication's runtime of the guest link in `out`.
fn publication(out: &Path, target: &Path) -> Result<(PathBuf, PathBuf)> {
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

/// Plan the loan table from a link's transport: the rows `hk-loan-inputs` reads, laid out.
fn plan(out: &Path, banks: &OsStr, report: &OsStr) -> Result<PathBuf> {
    let input = out.join("inputs.txt");
    run_logged(
        Command::new(std::env::current_exe()?)
            .arg(out.join("transport-config.json"))
            .arg(out.join("chunks"))
            .arg(banks)
            .arg(report),
        &input,
    )?;
    let next = out.join("placements.rs");
    fs::write(&next, format!("{:?}\n", loan_layout::plan(&fs::read_to_string(input)?)?))?;
    Ok(next)
}

/// A publishable loan guest in `work/publish`, for `hk-psx-build disc --work`. A reserve link with
/// the placeholder table must be refused at publication (by the pool guarantee or by the loan proof,
/// which placeholder descriptors cannot pass); its transport plans the table; the second link with
/// that table is then published only if the publisher's own descriptor and warm-history proofs pass
/// on it (module_publish.rs `loan_proof`). `dev` keeps the 8 MiB dev layout (HK_DEV_RAM=8).
pub(super) fn publish(python: &OsStr, work: &Path, banks: &OsStr, report: &OsStr, dev: bool) -> Result<()> {
    fs::create_dir(work)?;
    let work = work.canonicalize()?;
    let target = match std::env::var_os("CARGO_TARGET_DIR") {
        Some(path) => std::path::absolute(path)?,
        None => work.join("target"),
    };
    let reserve = work.join("reserve");
    let placeholder = Path::new("host/hk-build/loan_placeholder.rs").canonicalize()?;
    let status = guest(python, &reserve, &target, &placeholder, dev)?;
    let log = fs::read_to_string(reserve.join("build.log"))?;
    if status.code() != Some(1)
        || reserve.join("runtime.exe").exists()
        || !log.lines().any(|s| {
            s.starts_with("hk-module-publish: ")
                && (s.contains("cannot hold the owned ability packs")
                    || s.contains("diagnostic room loan guest cannot be published: descriptor proof failed"))
        })
    {
        return Err(format!("expected the reserve link to be refused at publication, inspect {}/build.log", reserve.display()).into());
    }
    let table = plan(&reserve, banks, report)?;
    let out = work.join("publish");
    let status = guest(python, &out, &target, &table, dev)?;
    if !status.success() || !out.join("hk-psx-patched.exe").is_file() {
        return Err(format!("the planned loan guest was not published, inspect {}/build.log", out.display()).into());
    }
    // The proof's hashes, not its presence: the patched EXE (receipt aside), runtime.exe, history and chunks,
    // and the ELF this link wrote.
    super::loan_binding::check(&out, &fs::read(out.join("hk-psx-patched.exe"))?)?;
    let (elf, _) = publication(&out, &target)?;
    let proof: serde_json::Value = serde_json::from_slice(&fs::read(out.join("loan-proof.json"))?)?;
    if proof["elf_sha256"] != digest(&fs::read(&elf)?) {
        return Err("loan proof was made on another ELF".into());
    }
    // The publisher's proof recomputed the same plan from this link: the table converged.
    if fs::read_to_string(plan(&out, banks, report)?)? != fs::read_to_string(&table)? {
        return Err("room loan plan changed after the planned link".into());
    }
    eprintln!("Loan guest published in {}: pack it with hk-psx-build disc --work.", out.display());
    Ok(())
}
