//! Bounded on-disk cache for thumbnails. Oldest-modified files are evicted first.

use crate::Result;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Stable, filesystem-safe cache key for a (path, mtime, size, tag) tuple. FNV-1a 64 — no extra dependency.
pub fn cache_key(path: &str, mtime_s: u64, size: u64, tag: &str) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in path
        .bytes()
        .chain(mtime_s.to_le_bytes())
        .chain(size.to_le_bytes())
        .chain(tag.bytes())
    {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}

pub fn dir_size(dir: &Path) -> u64 {
    std::fs::read_dir(dir)
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .filter_map(|e| e.metadata().ok())
                .filter(|m| m.is_file())
                .map(|m| m.len())
                .sum()
        })
        .unwrap_or(0)
}

/// Delete oldest files until the folder is under `max_bytes`. Returns bytes freed.
pub fn enforce_limit(dir: &Path, max_bytes: u64) -> Result<u64> {
    let mut files: Vec<(PathBuf, u64, SystemTime)> = match std::fs::read_dir(dir) {
        Ok(rd) => rd
            .filter_map(|e| e.ok())
            .filter_map(|e| {
                let m = e.metadata().ok()?;
                m.is_file().then(|| {
                    (
                        e.path(),
                        m.len(),
                        m.modified().unwrap_or(SystemTime::UNIX_EPOCH),
                    )
                })
            })
            .collect(),
        Err(_) => return Ok(0),
    };
    let mut total: u64 = files.iter().map(|f| f.1).sum();
    if total <= max_bytes {
        return Ok(0);
    }
    files.sort_by_key(|f| f.2);
    let mut freed = 0;
    for (p, len, _) in files {
        if total <= max_bytes {
            break;
        }
        if std::fs::remove_file(&p).is_ok() {
            total -= len;
            freed += len;
        }
    }
    Ok(freed)
}

pub fn clear(dir: &Path) -> Result<u64> {
    enforce_limit(dir, 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn keys_are_stable_and_distinct() {
        assert_eq!(cache_key("a", 1, 2, "t"), cache_key("a", 1, 2, "t"));
        assert_ne!(cache_key("a", 1, 2, "t"), cache_key("a", 2, 2, "t"));
        assert_eq!(cache_key("a", 1, 2, "t").len(), 16);
    }

    #[test]
    fn evicts_oldest_first() {
        let d = tempfile::tempdir().unwrap();
        for (i, n) in ["old", "mid", "new"].iter().enumerate() {
            let p = d.path().join(n);
            std::fs::write(&p, vec![0u8; 100]).unwrap();
            let t = SystemTime::now() - Duration::from_secs(1000 - i as u64 * 100);
            std::fs::File::options()
                .write(true)
                .open(&p)
                .unwrap()
                .set_modified(t)
                .unwrap();
        }
        assert_eq!(dir_size(d.path()), 300);
        assert_eq!(enforce_limit(d.path(), 150).unwrap(), 200);
        assert!(d.path().join("new").exists());
        assert!(!d.path().join("old").exists());
        assert_eq!(clear(d.path()).unwrap(), 100);
    }
}
