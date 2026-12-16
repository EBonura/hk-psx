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

/// Whether a link map defines the room loan table (a `HK_ROOM_LOANS` symbol line).
pub fn links_room_loans(map: &str) -> bool {
    map.lines().any(|line| {
        let fields: Vec<_> = line.split_whitespace().collect();
        fields.len() == 5 && fields[4] == "HK_ROOM_LOANS"
    })
}

/// A published loan guest in `work`: its proof passed, and was made on `exe` (receipt aside), on the
/// runtime.exe the publisher wrote, on the chunks in `work/chunks` and on the history beside it.
pub fn check(work: &Path, exe: &[u8]) -> Result<()> {
    let refuse = |why: &str| -> Result<()> { Err(format!("room loan guest without a matching proof: {why}").into()) };
    let Ok(bytes) = fs::read(work.join("loan-proof.json")) else {
        return refuse("no loan-proof.json");
    };
    let proof: Value = serde_json::from_slice(&bytes)?;
    let image = image_digest(exe)?;
    let published = fs::read(work.join("runtime.exe")).map(|b| digest(&b)).unwrap_or_default();
    let history = fs::read(work.join("loan-history.rs")).map(|b| digest(&b)).unwrap_or_default();
    if proof["status"] != "PASS" {
        return refuse("status is not PASS");
    }
    if proof["runtime_sha256"] != image.as_str() {
        return refuse("proved for another runtime image");
    }
    if proof["runtime_sha256"] != published.as_str() {
        return refuse("runtime.exe differs from the proved image");
    }
    if proof["history_sha256"] != history.as_str() {
        return refuse("loan-history.rs differs from the history that ran");
    }
    if proof["chunks_sha256"] != chunks_digest(&work.join("chunks"))?.as_str() {
        return refuse("chunks differ from the proved ones");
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
    fn a_proof_binds_image_runtime_history_and_chunks() {
        let work = std::env::temp_dir().join(format!("hk-loan-binding-{}", std::process::id()));
        let _ = fs::remove_dir_all(&work);
        fs::create_dir_all(work.join("chunks")).unwrap();
        let mut exe = vec![0u8; 4096];
        exe[..8].copy_from_slice(b"PS-X EXE");
        fs::write(work.join("runtime.exe"), &exe).unwrap();
        fs::write(work.join("loan-history.rs"), "fn main() {}").unwrap();
        fs::write(work.join("chunks/a.raw"), [1, 2, 3, 4]).unwrap();
        assert!(check(&work, &exe).is_err(), "no proof");
        let proof = |runtime: &str, chunks: &str| {
            serde_json::json!({"status":"PASS","runtime_sha256":runtime,"history_sha256":digest(b"fn main() {}"),
                "chunks_sha256":chunks})
        };
        let good = proof(&image_digest(&exe).unwrap(), &chunks_digest(&work.join("chunks")).unwrap());
        fs::write(work.join("loan-proof.json"), good.to_string()).unwrap();
        let mut stamped = exe.clone();
        stamped[0x400] = b'P';
        assert!(check(&work, &stamped).is_ok(), "the receipt changes no loaded byte");
        let mut other = exe.clone();
        other[3000] = 9;
        assert!(check(&work, &other).is_err(), "another image");
        fs::write(work.join("chunks/a.raw"), [1, 2, 3, 5]).unwrap();
        assert!(check(&work, &exe).is_err(), "changed chunk");
        fs::write(work.join("chunks/a.raw"), [1, 2, 3, 4]).unwrap();
        fs::write(work.join("loan-history.rs"), "fn main() { }").unwrap();
        assert!(check(&work, &exe).is_err(), "changed history");
        fs::write(work.join("loan-history.rs"), "fn main() {}").unwrap();
        let mut failed = good.clone();
        failed["status"] = "FAIL".into();
        fs::write(work.join("loan-proof.json"), failed.to_string()).unwrap();
        assert!(check(&work, &exe).is_err(), "not PASS");
        fs::write(work.join("loan-proof.json"), "{\"status\":\"PASS\"").unwrap();
        assert!(check(&work, &exe).is_err(), "truncated proof");
        fs::remove_dir_all(&work).unwrap();
    }
}
