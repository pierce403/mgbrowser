//! Atomic, user-local browsing history store (`history.json`).
//!
//! Mirrors `src/bookmarks.rs` security invariants: `O_NOFOLLOW`, regular-file
//! checks, `0o600` permissions, exclusive `.history.lock` with explicit
//! `flock(LOCK_UN)` in `Drop`, and `2 MiB` bounded reads.

use crate::store_file::StoreFile;
use mg_chassis::history::{HistoryChange, HistoryEntry, MAX_HISTORY, apply_in_memory};
use std::{
    fs::{self, OpenOptions},
    io::Write,
    os::unix::fs::OpenOptionsExt,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

const MAX_BYTES: u64 = 2 * 1024 * 1024;
static NEXT_FILE: AtomicU64 = AtomicU64::new(0);

const STORE: StoreFile = StoreFile {
    name: "history",
    max_bytes: MAX_BYTES,
    not_regular: "History must be a regular file",
    too_large: "History exceeds 2 MiB; existing file preserved",
    lock_name: ".history.lock",
    invalid_lock: "History lock must be a regular file",
    busy: "History is busy in another window; try again",
};

pub struct HistoryStore {
    path: Option<PathBuf>,
}

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Stored {
    version: u8,
    entries: Vec<Entry>,
}

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    url: String,
    title: String,
    timestamp_secs: u64,
    visits: u32,
}

impl HistoryStore {
    pub fn user() -> Self {
        Self {
            path: crate::store_file::user_path("history.json"),
        }
    }

    pub fn load(&self) -> Result<Vec<HistoryEntry>, String> {
        let path = self
            .path
            .as_ref()
            .ok_or("No absolute HOME or XDG_CONFIG_HOME; history cannot be saved")?;
        let Some(stored) = STORE.read::<Stored>(path)? else {
            return Ok(Default::default());
        };
        if stored.version != 1 || stored.entries.len() > MAX_HISTORY {
            return Err("Unsupported history version or too many entries".into());
        }
        let mut result = Vec::with_capacity(stored.entries.len());
        for entry in stored.entries {
            let item =
                HistoryEntry::new(&entry.url, &entry.title, entry.timestamp_secs, entry.visits)?;
            if result.iter().any(|h: &HistoryEntry| h.url == item.url) {
                continue;
            }
            result.push(item);
        }
        Ok(result)
    }

    pub fn apply_batch(&self, changes: &[HistoryChange]) -> Result<Vec<HistoryEntry>, String> {
        if changes.is_empty() {
            return self.load();
        }
        let path = self
            .path
            .as_ref()
            .ok_or("No absolute HOME or XDG_CONFIG_HOME; history cannot be saved")?;
        let parent = path.parent().ok_or("Invalid history path")?;
        fs::create_dir_all(parent).map_err(|e| format!("Cannot create history directory: {e}"))?;
        let _lock = STORE.lock(parent)?;
        let mut entries = self.load()?;
        for change in changes {
            apply_in_memory(&mut entries, change);
        }
        let stored = Stored {
            version: 1,
            entries: entries
                .iter()
                .map(|h| Entry {
                    url: h.url.clone(),
                    title: h.title.clone(),
                    timestamp_secs: h.timestamp_secs,
                    visits: h.visits,
                })
                .collect(),
        };
        let temporary = parent.join(format!(
            ".history-{}-{}.tmp",
            std::process::id(),
            NEXT_FILE.fetch_add(1, Ordering::Relaxed)
        ));
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&temporary)
            .map_err(|e| format!("Cannot save history: {e}"))?;
        let result = (|| -> Result<(), Box<dyn std::error::Error>> {
            serde_json::to_writer(&mut file, &stored)?;
            file.write_all(b"\n")?;
            file.sync_all()?;
            fs::rename(&temporary, path)?;
            Ok(())
        })();
        if let Err(error) = result {
            let _ = fs::remove_file(&temporary);
            return Err(format!("Cannot save history: {error}"));
        }
        Ok(entries)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch_store() -> HistoryStore {
        let dir = std::env::temp_dir().join(format!(
            "mg-history-{}-{}",
            std::process::id(),
            NEXT_FILE.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        HistoryStore {
            path: Some(dir.join("history.json")),
        }
    }

    #[test]
    fn persists_deduplicates_clears_and_rejects_symlinks() {
        let store = scratch_store();
        assert!(store.load().unwrap().is_empty());
        let entries = store
            .apply_batch(&[
                HistoryChange::Record {
                    url: "https://example.com/1".into(),
                    title: "One".into(),
                    timestamp_secs: 100,
                },
                HistoryChange::Record {
                    url: "https://example.com/2".into(),
                    title: "Two".into(),
                    timestamp_secs: 110,
                },
                HistoryChange::Record {
                    url: "https://example.com/1".into(),
                    title: "One Revisited".into(),
                    timestamp_secs: 120,
                },
            ])
            .unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].url, "https://example.com/1");
        assert_eq!(entries[0].visits, 2);
        assert_eq!(store.load().unwrap(), entries);

        let cleared = store.apply_batch(&[HistoryChange::ClearAll]).unwrap();
        assert!(cleared.is_empty());
        assert!(store.load().unwrap().is_empty());

        let path = store.path.as_ref().unwrap();
        fs::remove_file(path).unwrap();
        std::os::unix::fs::symlink("missing", path).unwrap();
        assert!(store.load().is_err());
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn store_read_limit() {
        let store = scratch_store();
        let dir = store.path.as_ref().unwrap().parent().unwrap();
        crate::store_file::check_read_limit(
            store.path.as_ref().unwrap(),
            r#"{"version":1,"entries":[]}"#,
            2 * 1024 * 1024,
            "History exceeds 2 MiB; existing file preserved",
            || store.load(),
        );
        fs::remove_dir_all(dir).unwrap();
    }
}
