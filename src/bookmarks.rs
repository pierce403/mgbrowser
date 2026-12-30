//! Atomic, user-local bookmarks. A lock merges edits from multiple browser windows.
use crate::store_file::StoreFile;
use mg_chassis::bookmarks::{Bookmark, BookmarkChange, MAX_BOOKMARKS};
use std::{fs, path::PathBuf};

const MAX_BYTES: u64 = 2 * 1024 * 1024;
static STORE: StoreFile = StoreFile {
    temp_prefix: ".bookmarks",
    open_flags: 0,
    serial: std::sync::atomic::AtomicU64::new(0),
    name: "bookmarks",
    max_bytes: MAX_BYTES,
    not_regular: "Bookmarks must be a regular file",
    too_large: "Bookmarks exceed 2 MiB; existing file preserved",
    lock_name: ".bookmarks.lock",
    invalid_lock: "Bookmark lock must be a regular file",
    busy: "Bookmarks are busy in another window; try again",
};

pub struct BookmarkStore {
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
}

impl BookmarkStore {
    pub(crate) fn at_path(path: PathBuf) -> Self {
        Self {
            path: path.is_absolute().then_some(path),
        }
    }

    pub fn user() -> Self {
        Self {
            path: crate::store_file::user_path("bookmarks.json"),
        }
    }
    pub fn load(&self) -> Result<Vec<Bookmark>, String> {
        let path = self
            .path
            .as_ref()
            .ok_or("No absolute HOME or XDG_CONFIG_HOME; bookmarks cannot be saved")?;
        let Some(stored) = STORE.read::<Stored>(path)? else {
            return Ok(Default::default());
        };
        if stored.version != 1 || stored.entries.len() > MAX_BOOKMARKS {
            return Err("Unsupported bookmarks version or too many entries".into());
        }
        let mut result = Vec::<Bookmark>::new();
        for entry in stored.entries {
            let bookmark = Bookmark::new(&entry.url, &entry.title)?;
            if result.iter().any(|b| b.url == bookmark.url) {
                return Err("Duplicate bookmark URL; existing file preserved".into());
            }
            result.push(bookmark);
        }
        Ok(result)
    }
    pub fn apply(&self, change: &BookmarkChange) -> Result<Vec<Bookmark>, String> {
        let path = self
            .path
            .as_ref()
            .ok_or("No absolute HOME or XDG_CONFIG_HOME; bookmarks cannot be saved")?;
        let parent = path.parent().ok_or("Invalid bookmark path")?;
        fs::create_dir_all(parent)
            .map_err(|e| format!("Cannot create bookmarks directory: {e}"))?;
        let lock = STORE.lock(parent)?;
        let mut entries = self.load()?;
        match change {
            BookmarkChange::Add(bookmark) => {
                let bookmark = Bookmark::new(&bookmark.url, &bookmark.title)?;
                if !entries.iter().any(|b| b.url == bookmark.url) {
                    if entries.len() >= MAX_BOOKMARKS {
                        return Err("Bookmark limit reached (128); remove an entry first".into());
                    }
                    entries.push(bookmark);
                }
            }
            BookmarkChange::Remove(url) => entries.retain(|b| &b.url != url),
        }
        let stored = Stored {
            version: 1,
            entries: entries
                .iter()
                .map(|b| Entry {
                    url: b.url.clone(),
                    title: b.title.clone(),
                })
                .collect(),
        };
        lock.save_json(path, &stored)?;
        Ok(entries)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::fd::AsRawFd;
    fn store() -> BookmarkStore {
        let dir = std::env::temp_dir().join(format!(
            "mg-bookmarks-{}-{}",
            std::process::id(),
            STORE.next_id()
        ));
        fs::create_dir(&dir).unwrap();
        BookmarkStore {
            path: Some(dir.join("bookmarks.json")),
        }
    }
    fn add(url: &str) -> BookmarkChange {
        BookmarkChange::Add(Bookmark::new(url, "Title").unwrap())
    }
    #[test]
    fn failed_publication_cleans_up_only_its_temporary_file() {
        let store = store();
        let path = store.path.as_ref().unwrap();
        let dir = path.parent().unwrap();
        let lock = STORE.lock(dir).unwrap();
        fs::write(path, b"prior").unwrap();
        let result = lock.publish(path, |file| {
            std::io::Write::write_all(file, b"partial")?;
            Err("fixture error".into())
        });
        assert_eq!(result.unwrap_err(), "Cannot save bookmarks: fixture error");
        assert_eq!(fs::read(path).unwrap(), b"prior");
        fs::remove_file(path).unwrap();
        fs::create_dir(path).unwrap();
        assert!(lock.save_json(path, &0).is_err());
        assert!(path.is_dir());
        assert_eq!(fs::read_dir(dir).unwrap().count(), 2);
        drop(lock);
        fs::remove_dir(path).unwrap();
        store.apply(&add("https://example.com/")).unwrap();
        assert_eq!(store.load().unwrap().len(), 1);
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn saves_reloads_deduplicates_merges_and_removes() {
        let store = store();
        assert!(store.load().unwrap().is_empty());
        store.apply(&add("https://example.com/")).unwrap();
        let second = BookmarkStore {
            path: store.path.clone(),
        };
        assert_eq!(second.apply(&add("https://example.com/")).unwrap().len(), 1);
        assert_eq!(second.apply(&add("https://example.org/")).unwrap().len(), 2);
        assert_eq!(
            store
                .apply(&BookmarkChange::Remove("https://example.com/".into()))
                .unwrap()
                .len(),
            1
        );
        assert_eq!(store.load().unwrap()[0].url, "https://example.org/");
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(store.path.as_ref().unwrap())
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
        fs::remove_dir_all(store.path.unwrap().parent().unwrap()).unwrap();
    }
    #[test]
    fn completed_edit_unlocks_even_when_a_child_holds_a_duplicate_descriptor() {
        let store = store();
        let path = store
            .path
            .as_ref()
            .unwrap()
            .parent()
            .unwrap()
            .join(".bookmarks.lock");
        let guard = STORE.lock(path.parent().unwrap()).unwrap();
        let inherited = guard.duplicate();
        assert!(store.apply(&add("https://example.com/")).is_err());
        drop(guard);
        assert_eq!(store.apply(&add("https://example.com/")).unwrap().len(), 1);
        drop(inherited);
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }
    #[test]
    fn malformed_and_symlink_files_are_preserved() {
        let store = store();
        let path = store.path.as_ref().unwrap();
        fs::write(path, b"not JSON").unwrap();
        assert!(store.apply(&add("https://example.com/")).is_err());
        assert_eq!(fs::read(path).unwrap(), b"not JSON");
        fs::remove_file(path).unwrap();
        std::os::unix::fs::symlink("missing", path).unwrap();
        assert!(store.apply(&add("https://example.com/")).is_err());
        assert!(fs::symlink_metadata(path).unwrap().file_type().is_symlink());
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }
    #[test]
    fn lock_contention_does_not_overwrite() {
        let store = store();
        let path = store.path.as_ref().unwrap();
        let lock = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(path.parent().unwrap().join(".bookmarks.lock"))
            .unwrap();
        assert_eq!(
            unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) },
            0
        );
        assert!(
            store
                .apply(&add("https://example.com/"))
                .unwrap_err()
                .contains("busy")
        );
        assert!(!path.exists());
        drop(lock);
        store.apply(&add("https://example.com/")).unwrap();
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }
    #[test]
    fn limits_and_unknown_versions_preserve_existing_data() {
        let store = store();
        let path = store.path.as_ref().unwrap();
        let entries: Vec<_> = (0..MAX_BOOKMARKS)
            .map(|i| Entry {
                url: format!("https://example.com/{i}"),
                title: "Title".into(),
            })
            .collect();
        let bytes = serde_json::to_vec(&Stored {
            version: 1,
            entries,
        })
        .unwrap();
        fs::write(path, &bytes).unwrap();
        assert!(
            store
                .apply(&add("https://example.org/"))
                .unwrap_err()
                .contains("limit")
        );
        assert_eq!(fs::read(path).unwrap(), bytes);
        for bytes in [
            b"{\"version\":2,\"entries\":[]}".to_vec(),
            vec![b' '; MAX_BYTES as usize + 1],
        ] {
            fs::write(path, &bytes).unwrap();
            assert!(store.apply(&add("https://example.com/")).is_err());
            assert_eq!(fs::read(path).unwrap(), bytes);
        }
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn store_read_limit() {
        let store = store();
        let dir = store.path.as_ref().unwrap().parent().unwrap();
        crate::store_file::check_read_limit(
            store.path.as_ref().unwrap(),
            r#"{"version":1,"entries":[]}"#,
            2 * 1024 * 1024,
            "Bookmarks exceed 2 MiB; existing file preserved",
            || store.load(),
        );
        fs::remove_dir_all(dir).unwrap();
    }
}
