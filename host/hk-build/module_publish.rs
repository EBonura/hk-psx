//! HK declarations for the shared same-link publisher. Extraction, relocation,
//! composition and hardened finalization remain in the SDK.
use psoxide_hazard::overlay_elf::{Elf, Symbol};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
mod disc;
mod loan_binding;
use std::{collections::BTreeSet, fs, path::Path, process::Command};
/// Optional carried packs `HK_FX_PACK_SECTORS` sizes (game/src/modules.rs `fx_fit`).
const FX_FIT_PACKS: usize = 6;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn owner<'a>(symbols: &[Symbol<'a>], section: usize, site: u32) -> Result<Symbol<'a>> {
    let mut found = symbols.iter().filter(|s| {
        s.section as usize == section
            && s.bytes != 0
            && site >= s.address
            && site
                .checked_add(4)
                .is_some_and(|end| end <= s.address.saturating_add(s.bytes))
    });
    let result = *found.next().ok_or("unowned resident import")?;
    if found.any(|s| s.name != result.name) {
        return Err("ambiguous resident import owner".into());
    }
    Ok(result)
}
fn read_word(bytes: &[u8], offset: u32) -> Result<u32> {
    Ok(u32::from_le_bytes(
        bytes
            .get(offset as usize..offset as usize + 4)
            .ok_or("import word outside section")?
            .try_into()?,
    ))
}
/// A mangled (v0) Rust symbol as the identifiers of its path, `hk_psx::actor_bank::bind`: the same in every build, unlike the
/// crate disambiguators (`Cs...._`) and back-references (`B7_`) the mangling adds.
fn symbol_path(name: &str) -> String {
    let Some(rest) = name.strip_prefix("_R") else {
        return name.to_owned();
    };
    let bytes = rest.as_bytes();
    let (mut parts, mut i) = (Vec::new(), 0);
    while i < bytes.len() {
        let c = bytes[i];
        if (c == b'C' && matches!(bytes.get(i + 1), Some(b's' | b'd')))
            || (c == b'B' && bytes.get(i + 1).is_some_and(|n| n.is_ascii_alphanumeric()))
        {
            i = rest[i..].find('_').map_or(bytes.len(), |at| i + at + 1);
        } else if c.is_ascii_digit() {
            let mut j = i;
            while j < bytes.len() && bytes[j].is_ascii_digit() {
                j += 1;
            }
            let length: usize = rest[i..j].parse().unwrap_or(0);
            if bytes.get(j) == Some(&b'_') {
                i = j + 1;
            } else {
                if let Some(identifier) = rest.get(j..j + length).filter(|_| length != 0) {
                    parts.push(identifier.to_owned());
                }
                i = j + length.max(1);
            }
        } else {
            i += 1;
        }
    }
    if parts.is_empty() { name.to_owned() } else { parts.join("::") }
}

/// The gate on resident code calling into a code module. A resident function that calls a module's function jumps into the
/// trap in every room that does not carry the module (a frozen game: the first nail hit on a husk did, because
/// `render::resident_quad_flash` was a member of the `hornet_art` module). Each (caller, module, callee) edge must be in the
/// reviewed list `HK_MODULE_EDGES_FILE` (host/module_edges.json); `HK_MODULE_EDGES=update`, or no list yet, writes the build's
/// edges there instead of failing.
fn check_module_edges(edges: &BTreeSet<(String, String, String)>) -> Result<()> {
    let Ok(file) = std::env::var("HK_MODULE_EDGES_FILE") else {
        return Ok(());
    };
    let approved: BTreeSet<(String, String, String)> = match fs::read(&file) {
        Ok(bytes) => serde_json::from_slice::<Vec<(String, String, String)>>(&bytes)?.into_iter().collect(),
        Err(_) => BTreeSet::new(),
    };
    let new: Vec<_> = edges.difference(&approved).collect();
    if new.is_empty() {
        return Ok(());
    }
    if approved.is_empty() || std::env::var("HK_MODULE_EDGES").is_ok_and(|v| v == "update") {
        let all: BTreeSet<_> = edges.union(&approved).collect();
        fs::write(&file, serde_json::to_vec_pretty(&all)? )?;
        eprintln!("hk-module-publish: wrote {} approved resident-to-module edges to {file}", all.len());
        return Ok(());
    }
    let lines: Vec<String> = new.iter().map(|(c, m, f)| format!("  {c} -> [{m}] {f}")).collect();
    Err(format!(
        "{} resident call(s) into a code module that {file} does not approve:\n{}\nA resident function that calls into a module \
         traps (a frozen game) in every room that does not carry the module. Either make the callee resident (drop it from the \
         module in host/code_modules.py), or guard the call with `modules::require` and approve the edge with \
         HK_MODULE_EDGES=update after checking each one.",
        new.len(),
        lines.join("\n")
    )
    .into())
}
fn describe(elf_path: &Path, declaration: &Path, output: &Path) -> Result<()> {
    let bytes = fs::read(elf_path)?;
    let elf = Elf::parse(&bytes)?;
    let symbols = elf.symbols()?;
    let declarations: Value = serde_json::from_slice(&fs::read(declaration)?)?;
    let modules = declarations["modules"]
        .as_array()
        .ok_or("module declarations")?;
    let mut images = Vec::new();
    // Every edge from one cold module into another, so one build lists them all.
    let mut cross: Vec<String> = Vec::new();
    let mut edges: BTreeSet<(String, String, String)> = BTreeSet::new();
    for module in modules {
        let name = module["name"].as_str().ok_or("module name")?;
        let id = module["id"].as_u64().ok_or("module id")?;
        let code_name = format!(".mod_{name}");
        let data_name = format!(".mod_{name}_rodata");
        let Ok((code_index, code)) = elf.section(&code_name) else {
            continue;
        };
        if code.size == 0 {
            continue;
        }
        let data = elf.section(&data_name).ok();
        let mut calls = BTreeSet::new();
        let pinned: Vec<Value> = Vec::new();
        for (index, section) in elf.sections().filter(|(_, s)| s.flags & 2 != 0) {
            if index == code_index || data.is_some_and(|(i, _)| i == index) {
                continue;
            }
            let relocations = elf.relocations(index)?;
            for relocation in &relocations {
                let is_code = relocation.target_section as usize == code_index;
                let is_data = data.is_some_and(|(i, _)| relocation.target_section as usize == i);
                if !is_code && !is_data {
                    continue;
                }
                // Any cross-cold edge is a real residency bug, never a resident import.
                if section.name.starts_with(".mod_") {
                    let caller = owner(&symbols, index, relocation.address)?;
                    let word = read_word(section.bytes, relocation.address.saturating_sub(section.address)).unwrap_or(0);
                    let target = ((relocation.address + 4) & 0xf0000000) | ((word & 0x03ffffff) << 2);
                    let callee = symbols
                        .iter()
                        .find(|s| s.address <= target && target < s.address + s.bytes.max(1) && s.bytes != 0)
                        .map_or("?", |s| s.name);
                    cross.push(format!("{} in {} reaches {callee} of module {name}", caller.name, section.name));
                    continue;
                }
                let caller = owner(&symbols, index, relocation.address)?;
                let offset = relocation
                    .address
                    .checked_sub(section.address)
                    .ok_or("site address")?;
                let instruction = read_word(section.bytes, offset)?;
                if relocation.kind == 4 && is_code && section.flags & 4 != 0 {
                    if ![
                        "4fsm3",
                        "7enemies",
                        "14blocker_roller",
                        "5frame8simulate",
                        "5frame6render",
                        "8dialogue",
                        "5frame",
                        "5title",
                        "10boss_hooks",
                    ]
                    .iter()
                    .any(|p| caller.name.contains(p))
                        // The loop that owns the frame (game/src/main.rs `main`) binds the cocoon's view.
                        && caller.name != "main"
                        // State::fling_pieces tests DEBRIS residency before iterating or decoding the pieces.
                        && !["16strike_lifeblood", "5State12fling_pieces", "5State12draw_impacts", "5State11tick_debris"]
                            .iter()
                            .any(|p| caller.name.contains(p))
                    {
                        return Err(format!("unapproved caller {}", caller.name).into());
                    }
                    let target =
                        ((relocation.address + 4) & 0xf0000000) | ((instruction & 0x03ffffff) << 2);
                    let export = symbols
                        .iter()
                        .find(|s| {
                            s.section as usize == code_index
                                && s.kind == 2
                                && s.address == target
                                && s.bytes != 0
                        })
                        .ok_or("unowned cold export")?;
                    edges.insert((symbol_path(caller.name), name.to_owned(), symbol_path(export.name)));
                    calls.insert((caller.name, export.name));
                    continue;
                }
                return Err(format!(
                    "unsupported resident binding {} at {:#x}",
                    caller.name, relocation.address
                )
                .into());
            }
        }
        images.push(json!({"name":name,"id":id,"code":code_name,"data":data.map(|_|vec![data_name]).unwrap_or_default(),"calls":calls,"pinned":pinned}));
    }
    if !cross.is_empty() {
        return Err(format!("cross-cold dependency: {}", cross.join("; ")).into());
    }
    check_module_edges(&edges)?;

    // Resident: the image, plus the scene core's stored image (psoxide-core.ld) and the boot-only memory
    // (psoxide-boot.ld) when the link has them. Both run elsewhere than they are stored; the SDK's composer writes
    // every resident section at its load address.
    let mut resident = vec![".text", ".data", ".bss"];
    for name in [".boot", ".boot_inner", ".boot_bss", ".psx_core_store"] {
        if elf.section(name).is_ok_and(|(_, section)| section.flags & 2 != 0 && section.size != 0) {
            resident.push(name);
        }
    }
    let result = json!({"header":".ps_exe_head","resident":resident,"compact_sites":"HK_MODULE_IMPORTS","compact_ranges":"HK_MODULE_IMPORT_RANGE","compact_trap":"__hk_module_trap","images":images});
    if output.exists() {
        return Err("publication declaration already exists".into());
    }

    fs::write(output, serde_json::to_vec_pretty(&result)?)?;
    Ok(())
}
fn publish(
    composer: &Path,
    elf: &Path,
    config: &Path,
    output: &Path,
    final_guard: Option<&Path>,
) -> Result<()> {
    let config: Value = serde_json::from_slice(&fs::read(config)?)?;
    let string = |value: &Value| -> Result<String> {
        Ok(value
            .as_str()
            .ok_or("publisher string declaration")?
            .to_owned())
    };
    let mut args = vec![
        elf.to_string_lossy().into_owned(),
        output.to_string_lossy().into_owned(),
        "--header".into(),
        string(&config["header"])?,
    ];
    for section in config["resident"]
        .as_array()
        .ok_or("resident declarations")?
    {
        args.extend(["--resident".into(), string(section)?]);
    }
    for (key, flag) in [
        ("compact_sites", "--compact-sites"),
        ("compact_ranges", "--compact-ranges"),
        ("compact_trap", "--compact-trap"),
    ] {
        args.extend([flag.into(), string(&config[key])?]);
    }
    for image in config["images"].as_array().ok_or("image declarations")? {
        args.extend([
            "--image".into(),
            string(&image["name"])?,
            "--id".into(),
            image["id"].as_u64().ok_or("image identity")?.to_string(),
            "--code".into(),
            string(&image["code"])?,
        ]);
        for section in image["data"].as_array().ok_or("readonly declarations")? {
            args.extend(["--data".into(), string(section)?]);
        }
        for call in image["calls"].as_array().ok_or("call declarations")? {
            let call = call.as_array().ok_or("call pair")?;
            if call.len() != 2 {
                return Err("call pair length".into());
            }
            args.extend([
                "--call".into(),
                format!("{}:{}", string(&call[0])?, string(&call[1])?),
            ]);
        }
        if !image["pinned"]
            .as_array()
            .ok_or("pinned declarations")?
            .is_empty()
        {
            return Err("HK publication forbids escaped pinned pointers".into());
        }
    }
    if let Some(guard) = final_guard {
        args.extend(["--final-guard".into(), guard.to_string_lossy().into_owned()]);
    }
    if !std::process::Command::new(composer)
        .args(args)
        .status()?
        .success()
    {
        return Err("shared publisher refused generation".into());
    }
    Ok(())
}
fn guarded(tool: &Path, arguments: &[String], log: &Path) -> Result<String> {
    let result = Command::new(tool).args(arguments).output()?;
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
    fs::write(log, &text)?;
    if !result.status.success() {
        return Err(format!("{} refused; see {}", tool.display(), log.display()).into());
    }
    Ok(text)
}
fn pipeline(elf: &Path, map: &Path, declarations: &Path, work: &Path, tools: &Path) -> Result<()> {
    if work.exists() {
        return Err("new publication directory required".into());
    }
    fs::create_dir_all(work)?;
    let config = work.join("declarations.json");
    describe(elf, declarations, &config)?;
    let raw = work.join("raw");
    publish(&tools.join("overlay-compose"), elf, &config, &raw, None)?;
    let hardened = work.join("hardened.exe");
    fs::copy(raw.join("guard.exe"), &hardened)?;
    let guard: Vec<String> = fs::read_to_string(raw.join("guard-args"))?
        .split_whitespace()
        .map(str::to_owned)
        .collect();
    let mut modules = Vec::new();
    for pair in guard.chunks_exact(2) {
        if pair[0] == "--module" {
            modules.extend_from_slice(pair);
        }
    }
    let image_args = |image: &Path, check: bool| {
        let mut args = vec![
            image.to_string_lossy().into_owned(),
            "--map".into(),
            map.to_string_lossy().into_owned(),
        ];
        if check {
            args.push("--check".into());
        }
        args.extend(guard.clone());
        args
    };
    let stack_args = |image: &Path| {
        let mut args = vec![
            image.to_string_lossy().into_owned(),
            map.to_string_lossy().into_owned(),
        ];
        args.extend(modules.clone());
        args.extend(["--forbid".into(), "__psx_rt_flush_i_cache".into()]);
        args
    };
    let patch = guarded(
        &tools.join("hazard-patch"),
        &image_args(&hardened, false),
        &work.join("patch.log"),
    )?;
    guarded(
        &tools.join("hazard-scan"),
        &image_args(&hardened, false),
        &work.join("scan.log"),
    )?;
    guarded(
        &tools.join("stack-guard"),
        &stack_args(&hardened),
        &work.join("stack.log"),
    )?;
    let final_dir = work.join("final");
    publish(
        &tools.join("overlay-compose"),
        elf,
        &config,
        &final_dir,
        Some(&hardened),
    )?;
    let final_guard = final_dir.join("guard.exe");
    guarded(
        &tools.join("hazard-patch"),
        &image_args(&final_guard, true),
        &work.join("final-check.log"),
    )?;
    guarded(
        &tools.join("hazard-scan"),
        &image_args(&final_guard, false),
        &work.join("final-scan.log"),
    )?;
    guarded(
        &tools.join("stack-guard"),
        &stack_args(&final_guard),
        &work.join("final-stack.log"),
    )?;
    let config: Value = serde_json::from_slice(&fs::read(config)?)?;
    let declarations: Value = serde_json::from_slice(&fs::read(declarations)?)?;
    let mut report = serde_json::Map::new();
    let final_runtime = fs::read(final_dir.join("runtime.exe"))?;
    let raw_elf = fs::read(elf)?;
    let parsed_elf = Elf::parse(&raw_elf)?;
    let final_symbols = parsed_elf.symbols()?;
    let ranges = final_symbols
        .iter()
        .find(|s| s.name == "HK_MODULE_IMPORT_RANGE")
        .ok_or("import range table")?;
    let load = read_word(&final_runtime, 24)?;
    let mut imports = 0;
    for module in declarations["modules"]
        .as_array()
        .ok_or("module declarations")?
    {
        let name = module["name"].as_str().ok_or("module name")?;
        let path = final_dir.join(format!("{name}.pak"));
        if !path.exists() {
            report.insert(name.to_owned(), json!({"image_bytes":0,"code_bytes":0,"fixups":0,"hazard_sites":0,"trampoline_words":0,"empty":true,"import_sites":[]}));
            continue;
        }
        let bytes = fs::read(&path)?;
        if bytes.len() % 4 != 0 {
            return Err("word-aligned final package required".into());
        }
        let words: Vec<u32> = bytes
            .chunks_exact(4)
            .map(|w| u32::from_le_bytes(w.try_into().unwrap()))
            .collect();
        let _package = psx_residency::overlay::Package::parse(&words)
            .map_err(|e| format!("final package: {e:?}"))?;
        let image = config["images"]
            .as_array()
            .ok_or("images")?
            .iter()
            .find(|i| i["name"] == name)
            .ok_or("image declaration")?;
        let id = module["id"].as_u64().ok_or("module identity")? as u32;
        let range = read_word(
            &final_runtime,
            2048 + ranges.address.checked_sub(load).ok_or("range address")?
                + id.checked_mul(4).ok_or("range identity")?,
        )?;
        let count = range >> 16;
        let _ = image;
        imports += count;
        report.insert(name.to_owned(), json!({"image_bytes":words[2]*4,"code_bytes":words[4],"fixups":words[3],"package":path,"link_address":module["linked"],"import_sites_count":count}));
    }
    fs::write(
        work.join("publication-report.json"),
        serde_json::to_vec_pretty(
            &json!({"modules":report,"import_sites":imports,"patch_log":patch,"runtime":final_dir.join("runtime.exe"),"final_guard":final_guard}),
        )?,
    )?;
    Ok(())
}
// Bind transport bytes only after the SDK has finalized code and imports.
fn assemble(elf_path: &Path, config_path: &Path, publication: &Path, output: &Path, prepare: bool) -> Result<()> {
    if prepare && ["runtime.exe", "modules.json", "transport.json"].iter().any(|file| output.join(file).exists()) {
        return Err("chunk preparation needs an unpublished work directory".into());
    }
    let elf_bytes = fs::read(elf_path)?;
    let elf = Elf::parse(&elf_bytes)?;
    let config: Value = serde_json::from_slice(&fs::read(config_path)?)?;
    let names = config["names"].as_array().ok_or("transport names")?;
    let publication_report: Value = serde_json::from_slice(&fs::read(
        publication
            .parent()
            .ok_or("publication parent")?
            .join("publication-report.json"),
    )?)?;
    let code_count = config["code_count"].as_u64().ok_or("code count")? as usize;
    let mut packages = Vec::new();
    let mut sizes = Vec::new();
    for (id, name) in names.iter().enumerate() {
        let name = name.as_str().ok_or("module name")?;
        let bytes = if id < code_count {
            let path = publication.join(format!("{name}.pak"));
            if path.exists() {
                fs::read(path)?
            } else {
                if publication_report["modules"][name]["empty"] != true {
                    return Err("missing final package without explicit empty declaration".into());
                }
                if elf
                    .section(&format!(".mod_{name}"))
                    .is_ok_and(|(_, section)| section.size != 0)
                    || elf
                        .section(&format!(".mod_{name}_rodata"))
                        .is_ok_and(|(_, section)| section.size != 0)
                {
                    return Err("missing finalized nonempty code package".into());
                }
                [0x444d4b48u32, id as u32, 0, 0, 0]
                    .iter()
                    .flat_map(|w| w.to_le_bytes())
                    .collect()
            }
        } else {
            let path = config["data"][name].as_str().ok_or("data blob path")?;
            let mut data = fs::read(path)?;
            data.resize((data.len() + 3) & !3, 0);
            let mut bytes: Vec<u8> = [0x444d4b48u32, id as u32, (data.len() / 4) as u32, 0, 0]
                .iter()
                .flat_map(|w| w.to_le_bytes())
                .collect();
            bytes.extend(data);
            bytes
        };
        if bytes.len() % 4 != 0 {
            return Err("unaligned transport package".into());
        }
        let words: Vec<u32> = bytes
            .chunks_exact(4)
            .map(|w| u32::from_le_bytes(w.try_into().unwrap()))
            .collect();
        let _ = psx_residency::overlay::Package::parse(&words)
            .map_err(|e| format!("transport package: {e:?}"))?;
        if words[1] != id as u32 {
            return Err("transport module identity".into());
        }
        sizes.push(words[2] * 4);
        packages.push(bytes);
    }
    fs::create_dir_all(output.join("chunks"))?;
    let mut runtime = fs::read(publication.join("runtime.exe"))?;
    let load = read_word(&runtime, 24)?;
    let symbols = elf.symbols()?;
    // A room loan guest (modules.rs `HK_ROOM_LOANS`) places its carried packs by a per-room plan, not in one flat pool
    // sum. For it, and only it, the two flat sums below are reported and the loan proof on this exact image decides
    // (`loan_proof`, approved by the owner on 2026-12-16): the symbol alone never publishes. Every other guest keeps both
    // flat refusals. The room-alone limit, the 64 KiB windows, the room packing and all other checks stay for every guest.
    let loans = symbols.iter().any(|s| s.name == "HK_ROOM_LOANS");
    let mut chunks = Vec::new();
    for (index, chunk) in config["chunks"]
        .as_array()
        .ok_or("chunks")?
        .iter()
        .enumerate()
    {
        let kind = chunk["kind"].as_str().ok_or("chunk kind")?;
        let ids = chunk["modules"].as_array().ok_or("chunk modules")?;
        let mut raw = Vec::new();
        for id in ids {
            raw.extend_from_slice(
                packages
                    .get(id.as_u64().ok_or("chunk id")? as usize)
                    .ok_or("chunk module bounds")?,
            );
        }
        let stem = chunk["stem"].as_str().ok_or("chunk stem")?;
        if stem.contains('/') || stem.contains("..") {
            return Err("chunk path".into());
        }
        let raw_path = output.join("chunks").join(format!("{stem}.raw"));
        fs::write(&raw_path, &raw)?;
        let stored_path = output.join("chunks").join(format!("{stem}.stored"));
        let stored = if kind != "code" && stored_path.exists() {
            Some(fs::read(&stored_path)?)
        } else {
            None
        };
        if let Some(bytes) = &stored {
            let binding: Value =
                serde_json::from_slice(&fs::read(stored_path.with_extension("binding.json"))?)?;
            let digest = |bytes: &[u8]| format!("{:x}", Sha256::digest(bytes));
            if binding["raw_sha256"] != digest(&raw) || binding["stored_sha256"] != digest(bytes) {
                return Err("stored chunk does not bind exact raw bytes".into());
            }
            if bytes.get(..4) != Some(b"HLZC") || read_word(bytes, 4)? as usize != raw.len() {
                return Err("compressed chunk identity".into());
            }
        }
        let hash_bytes = |bytes: &[u8]| {
            bytes.iter().fold(0x811c9dc5u32, |h, b| {
                (h ^ *b as u32).wrapping_mul(0x01000193)
            })
        };
        let hash_words = raw.chunks_exact(4).fold(0x811c9dc5u32, |h, b| {
            (h ^ u32::from_le_bytes(b.try_into().unwrap())).wrapping_mul(0x01000193)
        });
        let values = [
            ("HK_CODE_LEN", raw.len() as u32),
            ("HK_CODE_FNV", hash_bytes(&raw)),
            ("HK_CODE_HASH", hash_words),
            (
                "HK_CODE_STORED_LEN",
                stored.as_ref().map_or(0, |b| b.len() as u32),
            ),
            (
                "HK_CODE_STORED_FNV",
                stored.as_ref().map_or(0, |b| hash_bytes(b)),
            ),
        ];
        for (name, value) in values {
            let symbol = symbols
                .iter()
                .find(|s| s.name == name)
                .ok_or("chunk table symbol")?;
            if (index + 1) * 4 > symbol.bytes as usize {
                return Err("chunk table capacity".into());
            }
            let offset = 2048usize
                + symbol.address.checked_sub(load).ok_or("chunk table load")? as usize
                + index * 4;
            runtime
                .get_mut(offset..offset + 4)
                .ok_or("chunk table bounds")?
                .copy_from_slice(&value.to_le_bytes());
        }
        let path = output.join("chunks").join(format!("{stem}.hkmd"));
        fs::write(&path, stored.as_deref().unwrap_or(&raw))?;
        chunks.push(json!({"kind":kind,"scene_index":chunk["scene_index"],"modules":ids,"bytes":raw.len(),"stored_bytes":stored.as_ref().map_or(raw.len(),|b|b.len()),"path":path}));
    }
    // Compression needs the complete raw chunks before the publisher can
    // determine any final sizes. This stage emits no launchable image.
    if prepare {
        return Ok(());
    }
    // The Shade's art and the larger of the other carried packages (the Death clip, the respawn clips) can be in the
    // pool at once: the guest never wants the Death clip and the respawn clips together (game/src/frame.rs
    // `carry_streamed_art`), and a package nobody asks for any more is evicted for the next one. Each is read in whole
    // sectors after its 20-byte header. Hornet has no room for the Shade in this ordinary pool.
    // Diagnostic room loans place that art separately and are rejected for publication below.
    let names = config["names"].as_array().ok_or("names")?;
    let carried_of = |without_shade: bool| -> std::result::Result<u32, Box<dyn std::error::Error>> {
        let (mut shade, mut other) = (0, 0);
        for id in config["carried"].as_array().ok_or("carried")? {
            let id = id.as_u64().unwrap_or(u64::MAX) as usize;
            let bytes = (sizes.get(id).ok_or("carried id")? + 20).div_ceil(2048) * 2048;
            if names.get(id).and_then(|n| n.as_str()) == Some("art_shade") {
                shade = if without_shade { 0 } else { bytes };
            } else {
                other = other.max(bytes);
            }
        }
        Ok(shade + other)
    };
    let carried = carried_of(false)?;
    let carried_without_shade = carried_of(true)?;
    let hornet_id = names.iter().position(|n| n.as_str() == Some("hornet"));
    // Every room's own modules plus the carried packages in the pool together must fit the pool less one 4 KiB window fence.
    let pool = config["pool"].as_u64().unwrap_or(0x17000) as u32;
    let limit = pool - 0x1000;
    // A code module never straddles a 64 KiB `lui` window (game/src/modules.rs `gap_in`), so it needs a window's worth of pool
    // between the pool's start (or a window boundary) and the next boundary or the pool's end. The sum above does not say that.
    let base = config["pool_base"].as_u64().ok_or("pool base")? as u32;
    let widest = (0u32..)
        .map(|k| ((base.wrapping_add(0x8000) >> 16) + k) << 16)
        .map(|w| w.wrapping_sub(0x8000))
        .take_while(|&w| w < base + pool)
        .map(|w| (w + 0x1_0000).min(base + pool) - w.max(base))
        .max()
        .unwrap_or(0);
    let code_count = config["code_count"].as_u64().ok_or("code count")? as usize;
    for (id, size) in sizes.iter().take(code_count).enumerate() {
        if *size > widest {
            return Err(format!(
                "code module {} is {size} bytes; the widest 64 KiB window the pool (base {base:#x}, {pool:#x} bytes) holds is {widest}",
                config["names"][id].as_str().unwrap_or("?")
            )
            .into());
        }
    }
    // A room's code modules must also pack into the pool's windows together, not only each alone: the gate, when it
    // finds no place beside what is resident, starts over from an empty pool and installs the room's code largest first
    // (first of equals by id), each at the lowest offset that holds it inside one window (game/src/modules.rs
    // `install_missing`, `gap_in`). This replays that from an empty pool. 12-05: in id order Fungus1_09's seven modules,
    // 142,716 of 148,992 B, left the Mosquito and the actor FSM nowhere and the load failed as a checksum error.
    let packs = |ids: &[usize]| -> bool {
        let window = |address: u32| address.wrapping_add(0x8000) & 0xffff_0000;
        let mut code: Vec<usize> = ids.iter().copied().filter(|&id| id < code_count).collect();
        code.sort_by_key(|&id| (std::cmp::Reverse(sizes[id]), id));
        let mut placed: Vec<(u32, u32)> = Vec::new();
        for id in code {
            let bytes = sizes[id];
            if bytes == 0 {
                continue;
            }
            let mut at = 0u32;
            loop {
                let mut moved = false;
                let start = base + at;
                if window(start) != window(start + bytes - 1) {
                    at = window(start).wrapping_add(0x8000).wrapping_sub(base);
                    moved = true;
                }
                for &(offset, length) in &placed {
                    if offset < at + bytes && at < offset + length {
                        at = offset + length;
                        moved = true;
                    }
                }
                if !moved {
                    break;
                }
            }
            if at + bytes > pool {
                return false;
            }
            placed.push((at, bytes));
        }
        true
    };
    let mut table = Vec::new();
    for (index, room) in config["rooms"].as_array().ok_or("rooms")?.iter().enumerate() {
        let ids = room.as_array().ok_or("room modules")?;
        let mut need = 0u32;
        let mut listed = Vec::new();
        let mut shadeless = false;
        for id in ids {
            let id = id.as_u64().ok_or("room id")? as usize;
            shadeless |= Some(id) == hornet_id;
            need = need
                .checked_add(*sizes.get(id).ok_or("room module")?)
                .ok_or("room sum")?;
            listed.push(format!("{}={}", names[id].as_str().unwrap_or("?"), sizes[id]));
        }
        let room_ids: Vec<usize> = ids.iter().filter_map(|id| id.as_u64()).map(|id| id as usize).collect();
        if !packs(&room_ids) {
            return Err(format!(
                "room {index}'s code modules do not pack into the pool's 64 KiB windows (base {base:#x}, {pool} B), \
                 largest first from an empty pool: {}",
                listed.join(" ")
            )
            .into());
        }
        table.push((need, index, listed, shadeless));
    }
    // The guest decides which optional carried packages (the Knight's ability effects) it asks for into a
    // scene (`modules::fx_fit`): `HK_FX_FIT`, per manifest scene (a u32), the pool sectors left beside the scene's own
    // modules and the Death and respawn clips (byte 0), beside those and the Shade's art too (byte 1), and beside the
    // room less the modules its boss retires (byte 2; modules.rs `retire_boss`); `HK_FX_PACK_SECTORS`, the sectors each
    // optional pack reserves. The guest grants the packs it wants, in the order they are listed, while they fit: a pack
    // nobody wants (Thorns of Agony's art for a Knight without the charm) no longer keeps out one that is wanted (Glowing
    // Womb's hatchlings were never drawn in King's Pass, whose room the unworn packs before it had filled).
    let mut guarantee = json!(null);
    {
        let scenes = config["room_scenes"].as_array().ok_or("room_scenes")?;
        let optional: Vec<u32> = config["optional"]
            .as_array()
            .ok_or("optional")?
            .iter()
            .map(|id| {
                let id = id.as_u64().ok_or("optional id")?;
                // What the guest reserves to read the pack's chunk (modules.rs `reserve_bytes`).
                let chunk = chunks
                    .iter()
                    .find(|c| c["modules"].as_array().is_some_and(|m| m.len() == 1 && m[0].as_u64() == Some(id)))
                    .ok_or("optional chunk")?;
                let raw = chunk["bytes"].as_u64().ok_or("chunk bytes")? as usize;
                let stored = match chunk["stored_bytes"].as_u64().ok_or("chunk stored")? as usize {
                    s if s == raw => 0,
                    s => s,
                };
                let sectors = |n: usize| n.div_ceil(2048) * 2048;
                Ok(if stored == 0 {
                    sectors(raw)
                } else {
                    sectors(raw + (stored >> 8) + 64).max(sectors(stored))
                } as u32)
            })
            .collect::<std::result::Result<_, Box<dyn std::error::Error>>>()?;
        if optional.len() > FX_FIT_PACKS {
            return Err("HK_FX_PACK_SECTORS holds six optional packs".into());
        }
        let retire: Vec<u64> = config["retire"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|id| id.as_u64())
            .collect();
        let symbol = symbols
            .iter()
            .find(|s| s.name == "HK_FX_FIT")
            .ok_or("HK_FX_FIT symbol")?;
        let packs = symbols
            .iter()
            .find(|s| s.name == "HK_FX_PACK_SECTORS")
            .ok_or("HK_FX_PACK_SECTORS symbol")?;
        // Both live in `.data`: a `.bss` symbol has no bytes in the image, so a write there lands on whatever the link
        // loads over `.bss` (the boot code) and `_start` clears the value anyway.
        if packs.section != symbol.section {
            return Err("HK_FX_PACK_SECTORS is not in HK_FX_FIT's section (.data)".into());
        }
        if (packs.bytes as usize) < FX_FIT_PACKS {
            return Err("HK_FX_PACK_SECTORS capacity".into());
        }
        let mut sizes_out = [0u8; FX_FIT_PACKS];
        for (k, bytes) in optional.iter().enumerate() {
            sizes_out[k] = u8::try_from(bytes / 2048).map_err(|_| "optional pack over 255 sectors")?;
        }
        let offset = 2048 + packs.address.checked_sub(load).ok_or("fx packs load")? as usize;
        runtime
            .get_mut(offset..offset + FX_FIT_PACKS)
            .ok_or("fx packs bounds")?
            .copy_from_slice(&sizes_out);
        let limit = config["pool"].as_u64().unwrap_or(0x17000) as u32 - 0x1000;
        // The Death clip and the respawn clips: what a room carries with no Shade (`carried_without_shade`).
        let light = carried_without_shade;
        let owned = config["owned"].as_u64().unwrap_or(0) as usize;
        if owned > optional.len() {
            return Err("more owned packs than optional ones".into());
        }
        let owned_bytes: u32 = optional[..owned].iter().sum();
        // (room own + carried + owned packs, room, own, carried) of the room that needs the most.
        let mut owned_worst = (0u32, 0usize, 0u32, 0u32);
        for (position, scene) in scenes.iter().enumerate() {
            let scene = scene.as_u64().ok_or("room scene")? as usize;
            let (need, shadeless) = table
                .iter()
                .find(|e| e.1 == position)
                .map(|e| (e.0, e.3))
                .ok_or("room need")?;
            // What the room's boss gives back once she is done: the sizes of the retired modules among its own.
            let given: u32 = config["rooms"][position]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|id| id.as_u64())
                .filter(|id| retire.contains(id))
                .map(|id| sizes.get(id as usize).copied().unwrap_or(0))
                .sum();
            // Hornet's two ordinary-pool budgets exclude the separately placed Shade.
            let full = if shadeless { light } else { carried };
            let mut word = 0u32;
            for (row, (beside, need)) in [(light, need), (full, need), (light, need - given)].into_iter().enumerate() {
                let room = (limit.saturating_sub(need + beside) / 2048).min(255);
                word |= room << (8 * row);
            }
            // The owned-ability guarantee (host/code_modules.py `OWNED`): the first `owned` packs, which the disc's own
            // pickups grant, fit beside the room, the Shade's art and the Death and respawn clips (the full row), so
            // `fx_fit`, which grants in pack order, always grants them and an owned ability always draws.
            let owned_need = need + full + owned_bytes;
            if owned_need > owned_worst.0 {
                owned_worst = (owned_need, position, need, full);
            }
            if 4 * (scene + 1) > symbol.bytes as usize {
                return Err("fx fit capacity".into());
            }
            let offset = 2048
                + symbol.address.checked_sub(load).ok_or("fx fit load")? as usize
                + 4 * scene;
            runtime
                .get_mut(offset..offset + 4)
                .ok_or("fx fit bounds")?
                .copy_from_slice(&word.to_le_bytes());
        }
        let (total, room, own, beside) = owned_worst;
        eprintln!(
            "pool guarantee: owned ability packs {owned_bytes} B; worst room {room}: {own} + carried {beside} + owned \
             {owned_bytes} = {total} of {limit} ({:+}); the pool must be at least {} B (it is {pool})",
            limit as i64 - total as i64,
            total + 0x1000
        );
        guarantee = json!({"owned_bytes":owned_bytes,"worst_room":room,"worst_total":total,"pool_needed":total + 0x1000});
        if total > limit {
            if loans {
                eprintln!(
                    "pool guarantee: room loan guest: flat sum over by {} B (room {room}: {own} + carried {beside} + owned \
                     {owned_bytes} = {total} of {limit}); publication needs the loan proof",
                    total - limit
                );
            } else if crate::disc::dev_ram() {
                eprintln!("pool guarantee: DEV 8 MiB BUILD: over by {} B (refused in a shipping build)", total - limit);
            } else {
                return Err(format!(
                    "room {room} cannot hold the owned ability packs: {own} + carried {beside} + owned {owned_bytes} = {total} of {limit}"
                )
                .into());
            }
        }
    }
    table.sort_by(|a, b| b.cmp(a));
    let mut report_rooms = Vec::new();
    let carried_in = |shadeless: bool| if shadeless { carried_without_shade } else { carried };
    for (need, index, listed, shadeless) in &table {
        let carried = carried_in(*shadeless);
        // `spare` is what a room may still take in the pool (a data package, art): the gate's limit
        // less the room's own modules and the packages it carries (docs/BUDGET.md, "Module pool slack").
        report_rooms.push(json!({"room":index,"bytes":need,"carried":carried,"with_carried":need + carried,
            "spare":(limit as i64) - ((need + carried) as i64),"modules":listed}));
    }
    // Largest total first, whatever the room carries.
    table.sort_by_key(|(need, _, _, shadeless)| std::cmp::Reverse(need + carried_in(*shadeless)));
    for (need, index, listed, shadeless) in table.iter().take(6) {
        let carried = carried_in(*shadeless);
        eprintln!(
            "pool fit: room {index} {need} + carried {carried} = {} of {limit} ({:+}): {}",
            need + carried,
            (limit as i64) - ((need + carried) as i64),
            listed.join(" ")
        );
    }
    // Optional carried packages are not part of the guarantee above: the guest asks for one only when it fits
    // beside the room and whatever else is wanted (modules.rs `fits`), so they are reported, not summed.
    if let Some(optional) = config["optional"].as_array() {
        let listed: Vec<String> = optional
            .iter()
            .filter_map(|id| id.as_u64().map(|id| id as usize))
            .filter_map(|id| {
                sizes
                    .get(id)
                    .map(|size| format!("{}={}", names[id].as_str().unwrap_or("?"), (size + 20).div_ceil(2048) * 2048))
            })
            .collect();
        eprintln!("pool fit: optional carried (asked for only where they fit): {}", listed.join(" "));
    }
    // A room whose own modules exceed the pool cannot be admitted at its gate (the load fails and the game traps), in a dev
    // build as much as a shipping one: refused always (2026-12-04, Fungus1_01 at 106,636 of 106,496 B).
    if let Some((need, index, listed, _)) = table.iter().max_by_key(|e| e.0) {
        if *need > limit {
            return Err(format!("room {index} alone exceeds the module pool: {need} of {limit} B ({})", listed.join(" ")).into());
        }
    }
    if let Some((need, _, _, shadeless)) = table.first() {
        let total = need.checked_add(carried_in(*shadeless)).ok_or("carried sum")?;
        if total > limit {
            // A dev 8 MiB build (host/dev_ram.py) exists to run features before they fit: the overrun is reported
            // for the RAM ledger, not refused. A shipping build still refuses it.
            if loans {
                eprintln!(
                    "pool fit: room loan guest: whole room plus carried package over the fixed pool by {} B ({total} of \
                     {limit}); publication needs the loan proof",
                    total - limit
                );
            } else if crate::disc::dev_ram() {
                eprintln!(
                    "pool fit: DEV 8 MiB BUILD: whole room plus carried package over the fixed pool by {} B \
                     (refused in a shipping build)",
                    total - limit
                );
            } else {
                return Err(format!("whole room plus carried package exceeds fixed pool: {total} of {limit}").into());
            }
        }
    }
    let report = serde_json::to_vec_pretty(
        &json!({"chunks":chunks,"module_sizes":sizes,"carried_bytes":carried,"pool_bytes":pool,"pool_limit":limit,"owned_guarantee":guarantee,"rooms":report_rooms,"room_loans":loans}),
    )?;
    if loans {
        // Prove the image as it will be written (HK_FX_FIT, HK_FX_PACK_SECTORS and the chunk tables patched in
        // above) with the report the disc builder will read, then write exactly those bytes and check the written
        // files against the proved hashes.
        let proved = loan_proof(&tool_dir()?, elf_path, config_path, &runtime, &report, output)?;
        fs::write(output.join("runtime.exe"), &runtime)?;
        fs::write(output.join("transport.json"), &report)?;
        fs::write(output.join("modules.json"), &report)?;
        if loan_binding::digest(&fs::read(output.join("runtime.exe"))?) != proved.0
            || loan_binding::digest(&fs::read(output.join("modules.json"))?) != proved.1
        {
            for name in ["runtime.exe", "loan-proof.json", "modules.json", "transport.json"] {
                let _ = fs::remove_file(output.join(name));
            }
            return Err("diagnostic room loan guest cannot be published: written files differ from the proved ones".into());
        }
        return Ok(());
    }
    fs::write(output.join("runtime.exe"), runtime)?;
    fs::write(output.join("transport.json"), &report)?;
    fs::write(output.join("modules.json"), &report)?;
    Ok(())
}
fn tool_dir() -> Result<std::path::PathBuf> {
    Ok(std::env::current_exe()?.parent().ok_or("publisher directory")?.to_path_buf())
}

/// A guest linking the room loan table (modules.rs `HK_ROOM_LOANS`) is published only once the loan
/// probe's proofs pass on this very image (docs/BUDGET.md): `hk-loan-inputs --verify-guest` recomputes the
/// cold plan from this link's transport and chunks and compares every descriptor byte in the ELF and in
/// `runtime`, the bytes about to be written as runtime.exe (all publisher patches applied), and the warm
/// history it emits, which replays the guest's grants on those bytes, must compile with overflow checks
/// and run clean. Any failure keeps the refusal. Old proof files are removed first. The passing proof
/// binds the ELF, the image, the history and the chunks (loan_binding.rs); returns the image's hash.
fn loan_proof(tools: &Path, elf_path: &Path, config_path: &Path, runtime: &[u8], report: &[u8], output: &Path) -> Result<(String, String)> {
    let refuse = |why: &str| -> Result<(String, String)> { Err(format!("diagnostic room loan guest cannot be published: {why}").into()) };
    let proof = output.join("loan-proof.json");
    let exe = output.join("runtime.proof.exe");
    let history = output.join("loan-history.rs");
    let check = output.join("loan-history");
    let elf_copy = output.join("hk-psx.elf");
    for stale in [&proof, &exe, &history, &check, &elf_copy] {
        if stale.exists() {
            fs::remove_file(stale)?;
        }
    }
    let root = std::env::current_dir()?;
    let coverage = root.join(".hkpsx/scene-certificates.json");
    if !root.join(".hkpsx/packed-scenes.json").is_file() || !coverage.is_file() {
        return refuse("no packed scenes or coverage report in the working directory");
    }
    // The gate receipt is written after publication; the proved image has none, so its hash is the image's.
    if runtime.get(loan_binding::RECEIPT).is_none_or(|area| area.iter().any(|&b| b != 0)) {
        return refuse("the runtime image already carries a receipt");
    }
    let image = loan_binding::image_digest(runtime)?;
    // The ELF the proof reads, kept beside the image so the disc builder can check it too.
    fs::copy(elf_path, &elf_copy)?;
    let elf_path = elf_copy.as_path();
    let config = fs::read(config_path)?;
    let scenes = loan_binding::scene_inputs_digest(&root)?;
    fs::write(&exe, runtime)?;
    let verified = Command::new(tools.join("hk-loan-inputs"))
        .arg(config_path)
        .arg(output.join("chunks"))
        .arg(&root)
        .arg(&coverage)
        .arg("--verify-guest")
        .arg(elf_path)
        .arg(&exe)
        .arg("--history")
        .stdout(fs::File::create(&history)?)
        .status();
    let proved_bytes = fs::read(&exe);
    fs::remove_file(&exe)?;
    if !matches!(verified, Ok(s) if s.success()) {
        return refuse("descriptor proof failed");
    }
    if !proved_bytes.is_ok_and(|b| b == runtime)
        || fs::read(config_path)? != config
        || loan_binding::scene_inputs_digest(&root)? != scenes
    {
        return refuse("the image, transport config or scene data changed during the proof");
    }
    let built = Command::new("rustc")
        .args(["--edition=2021", "-O", "-C", "overflow-checks=yes"])
        .arg(&history)
        .arg("-o")
        .arg(&check)
        .status()?;
    if !built.success() || !Command::new(&check).stdin(std::process::Stdio::null()).status()?.success() {
        return refuse("warm history failed");
    }
    fs::write(
        &proof,
        serde_json::to_vec_pretty(&json!({
            "status": "PASS",
            "elf_sha256": loan_binding::digest(&fs::read(elf_path)?),
            "runtime_sha256": image,
            "history_sha256": loan_binding::digest(&fs::read(&history)?),
            "chunks_sha256": loan_binding::chunks_digest(&output.join("chunks"))?,
            "modules_sha256": loan_binding::digest(report),
            "transport_config_sha256": loan_binding::digest(&config),
            "scenes_sha256": scenes,
        }))?,
    )?;
    Ok((image, loan_binding::digest(report)))
}

fn main() {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    let result = match args.as_slice() {
        [command, root, work, library] if command == "pack" => disc::package(Path::new(root), &Path::new(work).join("runtime.exe"), Path::new(work), Path::new(library), &disc::Songs { xa:vec![Path::new(root).join("data/music.xa")], cdda:Vec::new() }, None, None),
        [command, elf, config, publication, output] if command == "prepare" || command == "assemble" =>
            assemble(Path::new(elf), Path::new(config), Path::new(publication), Path::new(output), command == "prepare"),
        [command, elf, declaration, output] if command == "describe" => describe(Path::new(elf), Path::new(declaration), Path::new(output)),
        [command, composer, elf, config, output] if command == "publish" => publish(Path::new(composer), Path::new(elf), Path::new(config), Path::new(output), None),
        [command, composer, elf, config, output, guard] if command == "publish" => publish(Path::new(composer), Path::new(elf), Path::new(config), Path::new(output), Some(Path::new(guard))),
        [command, elf, map, declarations, work, tools] if command == "pipeline" => pipeline(Path::new(elf), Path::new(map), Path::new(declarations), Path::new(work), Path::new(tools)),
        _ => Err("usage: hk-module-publish describe ELF MODULES_JSON NEW_DECLARATIONS_JSON; hk-module-publish publish COMPOSER ELF DECLARATIONS_JSON NEW_DIRECTORY [HARDENED_GUARD]".into()),
    };
    if let Err(error) = result {
        eprintln!("hk-module-publish: {error}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod edge_tests {
    use super::*;

    #[test]
    fn a_loan_guest_without_a_passing_proof_is_refused() {
        let work = std::env::temp_dir().join(format!("hk-loan-proof-test-{}", std::process::id()));
        fs::create_dir_all(&work).unwrap();
        // No loan tool here: the descriptor proof cannot run, so the guest stays unpublishable.
        // A stale passing proof from an earlier run is removed, not trusted.
        fs::write(work.join("loan-proof.json"), "{\"status\":\"PASS\"}").unwrap();
        let mut image = vec![0u8; 4096];
        image[..8].copy_from_slice(b"PS-X EXE");
        let error = loan_proof(&work, &work.join("hk-psx.exe"), &work.join("transport-config.json"), &image, b"{}", &work)
            .unwrap_err()
            .to_string();
        assert!(error.starts_with("diagnostic room loan guest cannot be published"), "{error}");
        assert!(!work.join("loan-proof.json").exists());
        assert!(!work.join("runtime.proof.exe").exists());
        fs::remove_dir_all(&work).unwrap();
    }

    #[test]
    fn a_symbol_is_its_path_without_the_builds_disambiguators() {
        assert_eq!(symbol_path("_RNvNtCs83EHDMRVXgH_6hk_psx6render19resident_quad_flash"), "hk_psx::render::resident_quad_flash");
        assert_eq!(symbol_path("_RNvNtCsAAAAAAAAAAA_6hk_psx6render19resident_quad_flash"), "hk_psx::render::resident_quad_flash");
        assert_eq!(
            symbol_path("_RNCNvMsh_NtCs83EHDMRVXgH_6hk_psx7enemiesNtB7_10EnemyWorld13prepare_drawss4_0B9_"),
            "hk_psx::enemies::EnemyWorld::prepare_draws"
        );
        assert_eq!(symbol_path("main"), "main");
    }
}
