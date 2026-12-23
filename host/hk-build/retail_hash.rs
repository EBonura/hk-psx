//! Content hashes of the retail install's files, reused while a file's stat key is unchanged
//! (`.hkpsx/retail-hash-cache.json`), so the whole-install fingerprint (`source_input_fingerprints`)
//! reads only the files that changed.
//!
//! The key is (device, inode, size, mtime, ctime) in nanoseconds: ctime moves on any content
//! write, so a same-size rewrite whose mtime was set back still misses. A hash is kept only when
//! the file's stat did not change while it was read and its last change (mtime or ctime) is more
//! than `RACY_NS` before the read: a write in the same moment as the read is not trusted, and that
//! file is read again next time. A cache that does not load is empty.
//!
//! The key is only as strong as the filesystem's ctime, so the cache is used only on local
//! filesystems whose ctime the kernel keeps (APFS, HFS+, ext4, xfs, btrfs). On any other
//! filesystem (network mounts, FAT, FUSE, ...) and off Unix every file is read every time, and the
//! walk prints one line saying why. HK_COOK_MEMO_VERIFY=1 reads every file and fails on a hash that
//! differs from a reused one.

use super::{sha256_file, Result};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const FORMAT: &str = "hk-retail-hash-v1";
pub(super) const CACHE: &str = ".hkpsx/retail-hash-cache.json";
const RACY_NS: i128 = 2_000_000_000;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Key([i128; 5]);

impl Key {
    /// None where the stat key cannot be trusted: the file is then read every time.
    #[cfg(unix)]
    fn of(meta: &std::fs::Metadata) -> Option<Key> {
        use std::os::unix::fs::MetadataExt;
        let ns = |s: i64, n: i64| s as i128 * 1_000_000_000 + n as i128;
        Some(Key([
            meta.dev() as i128,
            meta.ino() as i128,
            meta.size() as i128,
            ns(meta.mtime(), meta.mtime_nsec()),
            ns(meta.ctime(), meta.ctime_nsec()),
        ]))
    }

    #[cfg(not(unix))]
    fn of(_meta: &std::fs::Metadata) -> Option<Key> {
        None
    }

    fn dev(&self) -> i128 {
        self.0[0]
    }

    fn last_change(&self) -> i128 {
        self.0[3].max(self.0[4])
    }
}

/// The filesystem `path` is on, and whether its ctime can be trusted for the stat key.
#[cfg(target_os = "macos")]
fn filesystem(path: &Path) -> (String, bool) {
    use std::os::unix::ffi::OsStrExt;
    let Ok(c_path) = std::ffi::CString::new(path.as_os_str().as_bytes()) else {
        return ("unknown".into(), false);
    };
    let mut fs: libc::statfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statfs(c_path.as_ptr(), &mut fs) } != 0 {
        return ("unknown".into(), false);
    }
    let name = unsafe { std::ffi::CStr::from_ptr(fs.f_fstypename.as_ptr()) }
        .to_string_lossy()
        .into_owned();
    let local = fs.f_flags & libc::MNT_LOCAL as u32 != 0;
    let trusted = local && matches!(name.as_str(), "apfs" | "hfs");
    (name, trusted)
}

#[cfg(target_os = "linux")]
fn filesystem(path: &Path) -> (String, bool) {
    use std::os::unix::ffi::OsStrExt;
    const EXT4: i64 = 0xEF53;
    const XFS: i64 = 0x5846_5342;
    const BTRFS: i64 = 0x9123_683E;
    // In memory and local, so its ctimes are the kernel's own: /tmp on Debian and Fedora, where the
    // tests below make their files.
    const TMPFS: i64 = 0x0102_1994;
    let Ok(c_path) = std::ffi::CString::new(path.as_os_str().as_bytes()) else {
        return ("unknown".into(), false);
    };
    let mut fs: libc::statfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statfs(c_path.as_ptr(), &mut fs) } != 0 {
        return ("unknown".into(), false);
    }
    let magic = fs.f_type as i64;
    let trusted = matches!(magic, EXT4 | XFS | BTRFS | TMPFS);
    (format!("{magic:#x}"), trusted)
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn filesystem(_path: &Path) -> (String, bool) {
    ("unknown".into(), false)
}

fn now_ns() -> i128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos() as i128)
}

pub(super) struct Cache {
    path: PathBuf,
    old: BTreeMap<String, (Key, String)>,
    new: BTreeMap<String, (Key, String)>,
    verify: bool,
    racy_ns: i128,
    /// Per device: whether its filesystem's ctime is trusted (`filesystem`).
    devices: BTreeMap<i128, bool>,
    pub(super) reused: usize,
    pub(super) hashed: usize,
}

impl Cache {
    /// The cache at `path`; empty when it is missing or does not load.
    pub(super) fn open(path: &Path) -> Cache {
        let verify = std::env::var("HK_COOK_MEMO_VERIFY").as_deref() == Ok("1");
        Cache::with(path, verify, RACY_NS)
    }

    fn with(path: &Path, verify: bool, racy_ns: i128) -> Cache {
        Cache {
            path: path.to_path_buf(),
            old: load(path).unwrap_or_default(),
            new: BTreeMap::new(),
            verify,
            racy_ns,
            devices: BTreeMap::new(),
            reused: 0,
            hashed: 0,
        }
    }

    /// Whether `key`'s device is on a filesystem the stat key can be trusted on; says once why not.
    fn trusted(&mut self, key: &Key, file: &Path) -> bool {
        *self.devices.entry(key.dev()).or_insert_with(|| {
            let (name, trusted) = filesystem(file);
            if !trusted {
                println!(
                    "Retail hash cache off for {}: filesystem {name} is not a local one with a \
                     trusted ctime, so its files are read every time",
                    file.display()
                );
            }
            trusted
        })
    }

    /// The sha256 of `file`'s content.
    pub(super) fn sha256(&mut self, file: &Path) -> Result<String> {
        self.sha256_with(file, sha256_file)
    }

    fn sha256_with(
        &mut self,
        file: &Path,
        read: impl Fn(&Path) -> Result<String>,
    ) -> Result<String> {
        let name = file.to_string_lossy().into_owned();
        let before = match Key::of(&std::fs::metadata(file)?) {
            Some(key) if self.trusted(&key, file) => key,
            _ => {
                self.hashed += 1;
                return read(file);
            }
        };
        let reusable = self
            .old
            .get(&name)
            .filter(|(key, _)| *key == before)
            .map(|(_, sha)| sha.clone());
        if let (Some(sha), false) = (&reusable, self.verify) {
            self.reused += 1;
            self.new.insert(name, (before, sha.clone()));
            return Ok(sha.clone());
        }
        let started = now_ns();
        let sha = read(file)?;
        self.hashed += 1;
        if let Some(old) = reusable {
            if old != sha {
                return Err(format!(
                    "retail hash cache: {name} has the same stat as when hashed but other content"
                )
                .into());
            }
        }
        let after = Key::of(&std::fs::metadata(file)?);
        if after.as_ref() == Some(&before) && started - before.last_change() > self.racy_ns {
            self.new.insert(name, (before, sha.clone()));
        }
        Ok(sha)
    }

    /// Write the entries of the files hashed or reused since `open`, atomically.
    pub(super) fn save(&self) -> Result<()> {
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
        let temp = self
            .path
            .with_extension(format!("json.{}.tmp", std::process::id()));
        let body = serde_json::to_vec(&json!({"format": FORMAT, "entries": entries}))?;
        if let Err(error) =
            std::fs::write(&temp, body).and_then(|_| std::fs::rename(&temp, &self.path))
        {
            let _ = std::fs::remove_file(&temp);
            return Err(error.into());
        }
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

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::time::Duration;

    fn dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("hk-retail-hash-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn set_mtime(path: &Path, time: SystemTime) {
        std::fs::File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(time)
            .unwrap();
    }

    /// One pass over `file` with a fresh Cache from disk: (sha, reused, hashed).
    fn pass(cache: &Path, file: &Path, racy_ns: i128) -> (String, usize, usize) {
        let mut c = Cache::with(cache, false, racy_ns);
        let sha = c.sha256(file).unwrap();
        c.save().unwrap();
        (sha, c.reused, c.hashed)
    }

    /// Rewrite one field of `file`'s saved key.
    fn edit_key(cache: &Path, file: &Path, field: usize, value: i128) {
        let mut doc: Value = serde_json::from_slice(&std::fs::read(cache).unwrap()).unwrap();
        doc["entries"][file.to_string_lossy().as_ref()]["key"][field] = json!(value.to_string());
        std::fs::write(cache, serde_json::to_vec(&doc).unwrap()).unwrap();
    }

    fn saved_key(cache: &Path, file: &Path) -> Option<Value> {
        let doc: Value = serde_json::from_slice(&std::fs::read(cache).unwrap()).unwrap();
        doc["entries"]
            .get(file.to_string_lossy().as_ref())
            .map(|e| e["key"].clone())
    }

    #[test]
    fn the_temp_dir_is_on_a_trusted_filesystem() {
        // Every other test relies on it; on an untrusted one they would only show hashing.
        assert!(
            filesystem(&std::env::temp_dir()).1,
            "{:?}",
            filesystem(&std::env::temp_dir())
        );
    }

    #[test]
    fn unchanged_file_is_reused_and_a_touch_rehashes_then_reuses() {
        let d = dir("touch");
        let (cache, file) = (d.join("cache.json"), d.join("data"));
        std::fs::write(&file, b"content").unwrap();
        let (first, _, hashed) = pass(&cache, &file, 0);
        assert_eq!(hashed, 1);
        assert_eq!(pass(&cache, &file, 0), (first.clone(), 1, 0));
        set_mtime(&file, SystemTime::now() - Duration::from_secs(3600));
        assert_eq!(
            pass(&cache, &file, 0),
            (first.clone(), 0, 1),
            "the touch is a miss"
        );
        assert_eq!(
            pass(&cache, &file, 0),
            (first, 1, 0),
            "the touched file's new entry is reused"
        );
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
    fn another_device_or_inode_is_a_miss() {
        let d = dir("devino");
        let (cache, file) = (d.join("cache.json"), d.join("data"));
        std::fs::write(&file, b"content").unwrap();
        pass(&cache, &file, 0);
        let key = saved_key(&cache, &file).unwrap();
        for field in [0, 1] {
            let real: i128 = key[field].as_str().unwrap().parse().unwrap();
            edit_key(&cache, &file, field, real + 1);
            assert_eq!(pass(&cache, &file, 0).1, 0, "field {field}");
            assert_eq!(
                pass(&cache, &file, 0).1,
                1,
                "field {field} kept again from the real stat"
            );
        }
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_file_changed_just_before_the_read_is_not_kept() {
        let d = dir("racy");
        let (cache, file) = (d.join("cache.json"), d.join("data"));
        std::fs::write(&file, b"content").unwrap();
        assert_eq!(pass(&cache, &file, RACY_NS).2, 1);
        assert_eq!(
            pass(&cache, &file, RACY_NS).2,
            1,
            "a change within RACY_NS of the read is read again"
        );
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_file_changed_during_the_read_is_not_kept() {
        let d = dir("during");
        let (cache, file) = (d.join("cache.json"), d.join("data"));
        std::fs::write(&file, b"content").unwrap();
        set_mtime(&file, SystemTime::now() - Duration::from_secs(3600));
        let mut c = Cache::with(&cache, false, 0);
        let sha = c
            .sha256_with(&file, |path| {
                let sha = sha256_file(path);
                std::fs::write(path, b"changed while read").unwrap();
                sha
            })
            .unwrap();
        c.save().unwrap();
        std::fs::write(d.join("ref"), b"content").unwrap();
        assert_eq!(sha, sha256_file(&d.join("ref")).unwrap());
        assert!(
            saved_key(&cache, &file).is_none(),
            "the stat moved during the read"
        );
        assert_eq!(pass(&cache, &file, 0), (sha256_file(&file).unwrap(), 0, 1));
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_corrupt_cache_is_empty_and_is_replaced() {
        let d = dir("corrupt");
        let (cache, file) = (d.join("cache.json"), d.join("data"));
        std::fs::write(&file, b"content").unwrap();
        for junk in [
            &b"{not json"[..],
            br#"{"format":"hk-retail-hash-v1","entries":{"x":{"key":["1"],"sha256":"zz"}}}"#,
        ] {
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
        assert_eq!(
            Cache::with(&cache, false, 0).sha256(&file).unwrap(),
            "0".repeat(64)
        );
        std::fs::remove_dir_all(&d).unwrap();
    }
}
