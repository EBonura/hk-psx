//! Content hashes of the retail install's files, reused while a file's stat key is unchanged
//! (`.hkpsx/retail-hash-cache.json`), so the whole-install fingerprint (`source_input_fingerprints`)
//! reads only the files that changed.
//!
//! The key is (device, inode, size, mtime, ctime) in nanoseconds: ctime moves on any content
//! write, so a same-size rewrite whose mtime was set back still misses. A hash is kept only when
//! the file's stat did not change while it was read and its last change (mtime or ctime) is more
//! than `RACY_NS` before the read: a write in the same moment as the read is not trusted, and that
//! file is read again next time. A cache that does not load is empty. HK_COOK_MEMO_VERIFY=1 reads
//! every file and fails on a hash that differs from a reused one.

use super::{sha256_file, Result};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const FORMAT: &str = "hk-retail-hash-v1";
pub const CACHE: &str = ".hkpsx/retail-hash-cache.json";
pub const RACY_NS: i128 = 2_000_000_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Key([i128; 5]);

impl Key {
    pub fn of(meta: &std::fs::Metadata) -> Key {
        let ns = |s: i64, n: i64| s as i128 * 1_000_000_000 + n as i128;
        Key([
            meta.dev() as i128,
            meta.ino() as i128,
            meta.size() as i128,
            ns(meta.mtime(), meta.mtime_nsec()),
            ns(meta.ctime(), meta.ctime_nsec()),
        ])
    }

    fn last_change(&self) -> i128 {
        self.0[3].max(self.0[4])
    }
}

fn now_ns() -> i128 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos() as i128)
}

pub struct Cache {
    path: PathBuf,
    old: BTreeMap<String, (Key, String)>,
    new: BTreeMap<String, (Key, String)>,
    verify: bool,
    racy_ns: i128,
    pub reused: usize,
    pub hashed: usize,
}

impl Cache {
    /// The cache at `path`; empty when it is missing or does not load.
    pub fn open(path: &Path) -> Cache {
        Cache::with(path, std::env::var("HK_COOK_MEMO_VERIFY").as_deref() == Ok("1"), RACY_NS)
    }

    pub fn with(path: &Path, verify: bool, racy_ns: i128) -> Cache {
        Cache {
            path: path.to_path_buf(),
            old: load(path).unwrap_or_default(),
            new: BTreeMap::new(),
            verify,
            racy_ns,
            reused: 0,
            hashed: 0,
        }
    }

    /// The sha256 of `file`'s content.
    pub fn sha256(&mut self, file: &Path) -> Result<String> {
        let name = file.to_string_lossy().into_owned();
        let before = Key::of(&std::fs::metadata(file)?);
        let reusable = self.old.get(&name).filter(|(key, _)| *key == before).map(|(_, sha)| sha.clone());
        if let (Some(sha), false) = (&reusable, self.verify) {
            self.reused += 1;
            self.new.insert(name, (before, sha.clone()));
            return Ok(sha.clone());
        }
        let started = now_ns();
        let sha = sha256_file(file)?;
        self.hashed += 1;
        if let Some(old) = reusable {
            if old != sha {
                return Err(format!("retail hash cache: {name} has the same stat as when hashed but other content").into());
            }
        }
        let after = Key::of(&std::fs::metadata(file)?);
        if before == after && started - after.last_change() > self.racy_ns {
            self.new.insert(name, (after, sha.clone()));
        }
        Ok(sha)
    }

    /// Write the entries of the files hashed or reused since `open`, atomically.
    pub fn save(&self) -> Result<()> {
        let entries: serde_json::Map<String, Value> = self
            .new
            .iter()
            .map(|(name, (key, sha))| {
                let fields: Vec<String> = key.0.iter().map(i128::to_string).collect();
                (name.clone(), json!({"key": fields, "sha256": sha}))
            })
            .collect();
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let temp = self.path.with_extension(format!("json.{}.tmp", std::process::id()));
        std::fs::write(&temp, serde_json::to_vec(&json!({"format": FORMAT, "entries": entries}))?)?;
        std::fs::rename(temp, &self.path)?;
        Ok(())
    }
}

fn load(path: &Path) -> Option<BTreeMap<String, (Key, String)>> {
    let value: Value = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
    if value["format"] != FORMAT {
        return None;
    }
    let mut out = BTreeMap::new();
    for (name, entry) in value["entries"].as_object()? {
        let fields = entry["key"].as_array()?;
        if fields.len() != 5 {
            return None;
        }
        let mut key = [0i128; 5];
        for (slot, field) in key.iter_mut().zip(fields) {
            *slot = field.as_str()?.parse().ok()?;
        }
        let sha = entry["sha256"].as_str()?;
        if sha.len() != 64 || !sha.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        out.insert(name.clone(), (Key(key), sha.to_string()));
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("hk-retail-hash-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn set_mtime(path: &Path, time: SystemTime) {
        std::fs::File::options().write(true).open(path).unwrap().set_modified(time).unwrap();
    }

    /// One pass over `file` with a fresh Cache from disk: (sha, reused, hashed).
    fn pass(cache: &Path, file: &Path, racy_ns: i128) -> (String, usize, usize) {
        let mut c = Cache::with(cache, false, racy_ns);
        let sha = c.sha256(file).unwrap();
        c.save().unwrap();
        (sha, c.reused, c.hashed)
    }

    #[test]
    fn unchanged_file_is_reused_and_touch_rehashes_to_the_same_hash() {
        let d = dir("touch");
        let (cache, file) = (d.join("cache.json"), d.join("data"));
        std::fs::write(&file, b"content").unwrap();
        let (first, _, hashed) = pass(&cache, &file, 0);
        assert_eq!(hashed, 1);
        assert_eq!(pass(&cache, &file, 0), (first.clone(), 1, 0));
        set_mtime(&file, SystemTime::now() + Duration::from_secs(5));
        assert_eq!(pass(&cache, &file, 0), (first, 0, 1));
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn same_size_rewrite_with_mtime_set_back_is_read_again() {
        let d = dir("rewrite");
        let (cache, file) = (d.join("cache.json"), d.join("data"));
        std::fs::write(&file, b"aaaa").unwrap();
        let mtime = std::fs::metadata(&file).unwrap().modified().unwrap();
        let (first, _, _) = pass(&cache, &file, 0);
        std::thread::sleep(Duration::from_millis(20));
        std::fs::write(&file, b"bbbb").unwrap();
        set_mtime(&file, mtime);
        let (second, reused, hashed) = pass(&cache, &file, 0);
        assert_ne!(first, second);
        assert_eq!((reused, hashed), (0, 1));
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_file_changed_just_before_the_read_is_not_kept() {
        let d = dir("racy");
        let (cache, file) = (d.join("cache.json"), d.join("data"));
        std::fs::write(&file, b"content").unwrap();
        assert_eq!(pass(&cache, &file, RACY_NS).2, 1);
        assert_eq!(pass(&cache, &file, RACY_NS).2, 1, "a change within RACY_NS of the read is read again");
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_corrupt_cache_is_empty_and_is_replaced() {
        let d = dir("corrupt");
        let (cache, file) = (d.join("cache.json"), d.join("data"));
        std::fs::write(&file, b"content").unwrap();
        for junk in [&b"{not json"[..], br#"{"format":"hk-retail-hash-v1","entries":{"x":{"key":["1"],"sha256":"zz"}}}"#] {
            std::fs::write(&cache, junk).unwrap();
            let (sha, reused, hashed) = pass(&cache, &file, 0);
            assert_eq!((reused, hashed), (0, 1));
            assert_eq!(sha, sha256_file(&file).unwrap());
            assert_eq!(pass(&cache, &file, 0).1, 1);
        }
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn verify_fails_on_a_reused_hash_that_is_wrong() {
        let d = dir("verify");
        let (cache, file) = (d.join("cache.json"), d.join("data"));
        std::fs::write(&file, b"content").unwrap();
        pass(&cache, &file, 0);
        let mut value: Value = serde_json::from_slice(&std::fs::read(&cache).unwrap()).unwrap();
        let name = file.to_string_lossy().into_owned();
        value["entries"][&name]["sha256"] = json!("0".repeat(64));
        std::fs::write(&cache, serde_json::to_vec(&value).unwrap()).unwrap();
        assert!(Cache::with(&cache, true, 0).sha256(&file).is_err());
        assert_eq!(Cache::with(&cache, false, 0).sha256(&file).unwrap(), "0".repeat(64));
        std::fs::remove_dir_all(&d).unwrap();
    }
}
