//! What a passing room loan proof binds (module_publish.rs `loan_proof`): the exact runtime image the
//! publisher writes, the ELF it was linked as, the warm history that ran, and the chunks the disc packs.
//! Readers check these hashes, never only that the proof file exists.
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{fs, path::Path};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// The gate receipt in the EXE header (SDK psx-iso receipt.rs, 400h..460h). `stamp_receipt` writes it after
/// publication; it changes no loaded byte, so an image is identified with it zeroed.
pub const RECEIPT: std::ops::Range<usize> = 0x400..0x460;

pub fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

/// The image's hash with the receipt area zeroed.
pub fn image_digest(exe: &[u8]) -> Result<String> {
    if exe.get(..8) != Some(b"PS-X EXE") || exe.len() < 2048 {
        return Err("not a PS-X EXE".into());
    }
    let mut bytes = exe.to_vec();
    bytes[RECEIPT].fill(0);
    Ok(digest(&bytes))
}

/// Every file of a chunk directory, by name and content, in name order.
pub fn chunks_digest(dir: &Path) -> Result<String> {
    let mut names = fs::read_dir(dir)?
        .map(|e| e.map(|e| e.file_name().to_string_lossy().into_owned()))
        .collect::<std::io::Result<Vec<_>>>()?;
    names.sort();
    let mut listing = String::new();
    for name in names {
        let path = dir.join(&name);
        if !path.is_file() {
            return Err(format!("unexpected entry {name} in the chunk directory").into());
        }
        listing.push_str(&format!("{name}\0{}\n", digest(&fs::read(path)?)));
    }
    Ok(digest(listing.as_bytes()))
}

/// The scene data a loan plan is made against and a disc packs: packed-scenes.json, scene-certificates.json and
/// every file their scene, world-metadata and coverage rows name (`*path` fields: raw, stored and split banks),
/// relative to `root`. A re-cook between the proof and the pack changes this hash.
pub fn scene_inputs_digest(root: &Path) -> Result<String> {
    let mut listing = String::new();
    for (name, groups) in [(".hkpsx/packed-scenes.json", &["scenes", "world_metadata"][..]), (".hkpsx/scene-certificates.json", &["bundles"][..])] {
        let bytes = fs::read(root.join(name)).map_err(|e| format!("{name}: {e}"))?;
        listing.push_str(&format!("{name}\0{}\n", digest(&bytes)));
        let report: Value = serde_json::from_slice(&bytes)?;
        for group in groups {
            let rows = report[group].as_array().ok_or_else(|| format!("{name}: no {group} rows"))?;
            for row in rows {
                let object = row.as_object().ok_or("scene row")?;
                for (key, value) in object {
                    if !key.ends_with("path") {
                        continue;
                    }
                    let Some(path) = value.as_str() else { continue };
                    let bytes = fs::read(root.join(path)).map_err(|e| format!("{path}: {e}"))?;
                    listing.push_str(&format!("{path}\0{}\n", digest(&bytes)));
                }
            }
        }
    }
    Ok(digest(listing.as_bytes()))
}

/// Whether a link map defines the room loan table (a `HK_ROOM_LOANS` symbol line).
pub fn links_room_loans(map: &str) -> bool {
    map.lines().any(|line| {
        let fields: Vec<_> = line.split_whitespace().collect();
        fields.len() == 5 && fields[4] == "HK_ROOM_LOANS"
    })
}

/// Whether the guest in `work` links room loans, failing closed: the publisher's modules.json must say so
/// (`room_loans`) and the guest's link map (`map`, the one the disc builder reads) must agree.
pub fn links_loans(work: &Path, map: Option<&Path>) -> Result<bool> {
    let modules: Value = serde_json::from_slice(&fs::read(work.join("modules.json"))?)?;
    let Some(flag) = modules["room_loans"].as_bool() else {
        return Err("modules.json does not say whether the guest links room loans".into());
    };
    let map = map.ok_or("no link map to confirm whether the guest links room loans")?;
    if links_room_loans(&fs::read_to_string(map)?) != flag {
        return Err(format!("modules.json (room_loans {flag}) and {} disagree on the room loan table", map.display()).into());
    }
    Ok(flag)
}

/// A published loan guest in `work`: its proof passed and was made on `exe` (receipt aside), on the runtime.exe,
/// ELF copy, history, chunks, modules.json and transport-config.json beside it, and on the scene data under `root`.
pub fn check(work: &Path, exe: &[u8], root: &Path) -> Result<()> {
    let refuse = |why: String| -> Result<()> { Err(format!("room loan guest without a matching proof: {why}").into()) };
    let Ok(bytes) = fs::read(work.join("loan-proof.json")) else {
        return refuse("no loan-proof.json".into());
    };
    let proof: Value = serde_json::from_slice(&bytes)?;
    if proof["status"] != "PASS" {
        return refuse("status is not PASS".into());
    }
    if proof["runtime_sha256"] != image_digest(exe)?.as_str() {
        return refuse("proved for another runtime image".into());
    }
    let file = |name: &str| fs::read(work.join(name)).map(|b| digest(&b)).unwrap_or_default();
    for (field, name) in [
        ("runtime_sha256", "runtime.exe"),
        ("elf_sha256", "hk-psx.elf"),
        ("history_sha256", "loan-history.rs"),
        ("modules_sha256", "modules.json"),
        ("transport_config_sha256", "transport-config.json"),
    ] {
        if proof[field] != file(name).as_str() {
            return refuse(format!("{name} differs from the proved one"));
        }
    }
    if proof["chunks_sha256"] != chunks_digest(&work.join("chunks"))?.as_str() {
        return refuse("chunks differ from the proved ones".into());
    }
    if proof["scenes_sha256"] != scene_inputs_digest(root)?.as_str() {
        return refuse("scene banks or coverage differ from the ones the plan was proved on".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_receipt_area_alone_is_ignored() {
        let mut exe = vec![0u8; 4096];
        exe[..8].copy_from_slice(b"PS-X EXE");
        let plain = image_digest(&exe).unwrap();
        exe[0x400..0x408].copy_from_slice(b"PSXGATE1");
        assert_eq!(image_digest(&exe).unwrap(), plain);
        exe[0x460] = 1;
        assert_ne!(image_digest(&exe).unwrap(), plain);
        exe[0x460] = 0;
        exe[2048] = 1;
        assert_ne!(image_digest(&exe).unwrap(), plain);
    }

    #[test]
    fn only_a_symbol_line_marks_a_loan_guest() {
        let symbol = "80108846 80108846      3bd     1                 HK_ROOM_LOANS";
        let input = "80108846 80108846      3bd     1         x.o:(.rodata.HK_ROOM_LOANS)";
        assert!(links_room_loans(symbol));
        assert!(!links_room_loans(input));
        assert!(!links_room_loans("80108846 80108846 3bd 1 HK_ROOM_LOANS_X"));
    }

    #[test]
    fn a_proof_binds_image_runtime_history_chunks_and_scenes() {
        let work = std::env::temp_dir().join(format!("hk-loan-binding-{}", std::process::id()));
        let _ = fs::remove_dir_all(&work);
        fs::create_dir_all(work.join("chunks")).unwrap();
        fs::create_dir_all(work.join("root/.hkpsx")).unwrap();
        let root = work.join("root");
        fs::write(root.join("bank.hk"), [7u8; 8]).unwrap();
        fs::write(root.join(".hkpsx/packed-scenes.json"), r#"{"scenes":[{"raw_path":"bank.hk"}],"world_metadata":[]}"#).unwrap();
        fs::write(root.join(".hkpsx/scene-certificates.json"), r#"{"bundles":[]}"#).unwrap();
        let mut exe = vec![0u8; 4096];
        exe[..8].copy_from_slice(b"PS-X EXE");
        let files = [("runtime.exe", &exe[..]), ("hk-psx.elf", b"elf"), ("loan-history.rs", b"fn main() {}"),
            ("modules.json", b"{\"room_loans\":true}"), ("transport-config.json", b"{}")];
        for (name, bytes) in files {
            fs::write(work.join(name), bytes).unwrap();
        }
        fs::write(work.join("chunks/a.raw"), [1, 2, 3, 4]).unwrap();
        assert!(check(&work, &exe, &root).is_err(), "no proof");
        let mut good = serde_json::json!({"status":"PASS","runtime_sha256":image_digest(&exe).unwrap(),
            "chunks_sha256":chunks_digest(&work.join("chunks")).unwrap(),"scenes_sha256":scene_inputs_digest(&root).unwrap()});
        good["elf_sha256"] = digest(b"elf").into();
        good["history_sha256"] = digest(b"fn main() {}").into();
        good["modules_sha256"] = digest(b"{\"room_loans\":true}").into();
        good["transport_config_sha256"] = digest(b"{}").into();
        fs::write(work.join("loan-proof.json"), good.to_string()).unwrap();
        let mut stamped = exe.clone();
        stamped[0x400] = b'P';
        assert!(check(&work, &stamped, &root).is_ok(), "the receipt changes no loaded byte");
        let mut other = exe.clone();
        other[3000] = 9;
        assert!(check(&work, &other, &root).is_err(), "another image");
        for (name, bytes) in files {
            fs::write(work.join(name), b"changed").unwrap();
            assert!(check(&work, &exe, &root).is_err(), "changed {name}");
            fs::write(work.join(name), bytes).unwrap();
        }
        fs::write(work.join("chunks/a.raw"), [1, 2, 3, 5]).unwrap();
        assert!(check(&work, &exe, &root).is_err(), "changed chunk");
        fs::write(work.join("chunks/a.raw"), [1, 2, 3, 4]).unwrap();
        fs::write(root.join("bank.hk"), [8u8; 8]).unwrap();
        assert!(check(&work, &exe, &root).is_err(), "re-cooked scene bank");
        fs::write(root.join("bank.hk"), [7u8; 8]).unwrap();
        assert!(check(&work, &exe, &root).is_ok());
        let mut failed = good.clone();
        failed["status"] = "FAIL".into();
        fs::write(work.join("loan-proof.json"), failed.to_string()).unwrap();
        assert!(check(&work, &exe, &root).is_err(), "not PASS");
        fs::write(work.join("loan-proof.json"), "{\"status\":\"PASS\"").unwrap();
        assert!(check(&work, &exe, &root).is_err(), "truncated proof");
        // The loan flag fails closed.
        fs::write(work.join("map"), "80108846 80108846 3bd 1 HK_ROOM_LOANS\n").unwrap();
        assert!(links_loans(&work, Some(&work.join("map"))).unwrap());
        assert!(links_loans(&work, None).is_err(), "no map");
        fs::write(work.join("map"), "80108846 80108846 3bd 1 OTHER\n").unwrap();
        assert!(links_loans(&work, Some(&work.join("map"))).is_err(), "map without the table, modules.json with it");
        fs::write(work.join("modules.json"), "{}").unwrap();
        assert!(links_loans(&work, Some(&work.join("map"))).is_err(), "modules.json silent");
        fs::remove_dir_all(&work).unwrap();
    }
}
