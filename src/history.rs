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

fn json_bytes(value: &impl serde::Serialize) -> Result<u64, String> {
    serde_json::to_vec(value)
        .map(|v| v.len() as u64)
        .map_err(|e| format!("Cannot save history: {e}"))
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
        // Keep the newest prefix that the next launch can read. Count
        // escaped JSON bytes, commas and the terminating newline.
        let mut stored = Stored {
            version: 1,
            entries: Vec::new(),
        };
        let mut bytes = json_bytes(&stored)? + 1;
        for h in &entries {
            let entry = Entry {
                url: h.url.clone(),
                title: h.title.clone(),
                timestamp_secs: h.timestamp_secs,
                visits: h.visits,
            };
            bytes += u64::from(!stored.entries.is_empty()) + json_bytes(&entry)?;
            if bytes > MAX_BYTES {
                break;
            }
            stored.entries.push(entry);
        }
        entries.truncate(stored.entries.len());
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

    fn visit(i: usize, padding: usize) -> HistoryChange {
        HistoryChange::Record {
            url: format!("https://history.example/{i:03}/{}", "x".repeat(padding)),
            title: "🧭\\\"".repeat(30),
            timestamp_secs: (1000 + i) as u64,
        }
    }

    #[test]
    fn history_byte_limit_keeps_the_newest_visits_and_allows_more_edits() {
        let store = scratch_store();
        let changes: Vec<_> = (0..MAX_HISTORY).map(|i| visit(i, 6800)).collect();
        let saved = store.apply_batch(&changes).unwrap();
        assert!(saved.len() < MAX_HISTORY);
        assert_eq!(saved[0].timestamp_secs, (999 + MAX_HISTORY) as u64);
        assert!(
            saved
                .windows(2)
                .all(|w| w[0].timestamp_secs == w[1].timestamp_secs + 1)
        );
        assert_eq!(store.load().unwrap(), saved);
        let again = store.apply_batch(&changes[MAX_HISTORY - 1..]).unwrap();
        assert_eq!(again[0].visits, 2);
        assert_eq!(store.load().unwrap(), again);
        store.apply_batch(&[HistoryChange::ClearAll]).unwrap();
        assert!(store.load().unwrap().is_empty());
        fs::remove_dir_all(store.path.unwrap().parent().unwrap()).unwrap();
    }

    #[test]
    fn history_byte_limit_counts_escapes_commas_and_the_final_newline() {
        let store = scratch_store();
        let path = store.path.as_ref().unwrap();
        let size = || fs::metadata(path).unwrap().len() as usize;
        store.apply_batch(&[HistoryChange::ClearAll]).unwrap();
        let envelope = size();
        store.apply_batch(&[visit(0, 0)]).unwrap();
        // Each of 256 entries has the same encoded size. The first has no comma.
        let padding = MAX_BYTES as usize / 256 - (size() - envelope) - 1;
        for extra in [0, 1] {
            let mut batch = vec![HistoryChange::ClearAll];
            batch.push(visit(0, padding + 1 - envelope));
            batch.extend((1..255).map(|i| visit(i, padding)));
            batch.push(visit(255, padding + extra));
            let saved = store.apply_batch(&batch).unwrap();
            assert_eq!(size() == MAX_BYTES as usize, extra == 0);
            assert_eq!(saved.len(), 256 - extra);
            assert_eq!(saved.last().unwrap().timestamp_secs, 1000 + extra as u64);
            assert_eq!(store.load().unwrap(), saved);
        }
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }
}
