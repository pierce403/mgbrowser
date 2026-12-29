//! Bounded reads and atomic publication for the desktop's JSON stores.
//! Each store owns its schema and update rules.
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    os::{
        fd::AsRawFd,
        unix::fs::{DirBuilderExt, OpenOptionsExt},
    },
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

pub(super) fn user_path(name: &str) -> Option<PathBuf> {
    let root = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| {
            std::env::var_os("HOME")
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .map(|p| p.join(".config"))
        })?;
    Some(root.join("mgbrowser").join(name))
}

pub(super) struct StoreFile {
    pub temp_prefix: &'static str,
    pub open_flags: i32,
    pub serial: AtomicU64,
    pub name: &'static str,
    pub max_bytes: u64,
    pub not_regular: &'static str,
    pub too_large: &'static str,
    pub lock_name: &'static str,
    pub invalid_lock: &'static str,
    pub busy: &'static str,
}

impl StoreFile {
    pub fn next_id(&self) -> u64 {
        self.serial.fetch_add(1, Ordering::Relaxed)
    }

    pub fn read<T: serde::de::DeserializeOwned>(&self, path: &Path) -> Result<Option<T>, String> {
        if let Ok(meta) = fs::symlink_metadata(path)
            && !meta.is_file()
        {
            return Err(self.not_regular.into());
        }
        let file = match OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(path)
        {
            Ok(file) => file,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(format!("Cannot read {}: {e}", self.name)),
        };
        if !file.metadata().map_err(|e| e.to_string())?.is_file() {
            return Err(self.not_regular.into());
        }
        let mut bytes = Vec::new();
        file.take(self.max_bytes + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| e.to_string())?;
        if bytes.len() as u64 > self.max_bytes {
            return Err(self.too_large.into());
        }
        serde_json::from_slice(&bytes)
            .map(Some)
            .map_err(|_| format!("Invalid {} JSON; existing file preserved", self.name))
    }

    pub fn lock(&self, parent: &Path) -> Result<StoreLock<'_>, String> {
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(parent.join(self.lock_name))
            .map_err(|e| format!("Cannot lock {}: {e}", self.name))?;
        if !lock.metadata().map_err(|e| e.to_string())?.is_file() {
            return Err(self.invalid_lock.into());
        }
        // SAFETY: the live file owns this descriptor.
        if unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
            return Err(self.busy.into());
        }
        Ok(StoreLock {
            file: lock,
            store: self,
        })
    }

    pub fn ensure_private_parent(&self, parent: &Path) -> Result<(), String> {
        let mut builder = fs::DirBuilder::new();
        builder.recursive(true).mode(0o700);
        builder
            .create(parent)
            .map_err(|e| format!("Cannot create {} directory: {e}", self.name))
    }

    // Session and local storage can remove the file instead of saving an empty list.
    pub fn clear(&self, path: Option<&Path>) -> Result<(), String> {
        let Some(path) = path else { return Ok(()) };
        let meta = match fs::symlink_metadata(path) {
            Ok(meta) => meta,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(format!("Cannot inspect {}: {e}", self.name)),
        };
        if !meta.is_file() {
            return Err(format!(
                "Refusing to remove non-regular {} entry",
                self.name
            ));
        }
        if let Some(parent) = path.parent() {
            let _lock = self.lock(parent)?;
            match fs::remove_file(path) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(format!("Cannot clear {}: {e}", self.name)),
            }
        }
        Ok(())
    }
}

#[must_use]
pub(super) struct StoreLock<'a> {
    file: File,
    store: &'a StoreFile,
}

impl StoreLock<'_> {
    pub fn save_json(&self, path: &Path, value: &impl serde::Serialize) -> Result<(), String> {
        self.publish(path, |file| {
            serde_json::to_writer(&mut *file, value)?;
            file.write_all(b"\n")?;
            Ok(())
        })
    }

    pub fn publish(
        &self,
        path: &Path,
        write: impl FnOnce(&mut File) -> Result<(), Box<dyn std::error::Error>>,
    ) -> Result<(), String> {
        let store = self.store;
        let temporary = path.with_file_name(format!(
            "{}-{}-{}.tmp",
            store.temp_prefix,
            std::process::id(),
            store.next_id()
        ));
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .custom_flags(store.open_flags)
            .open(&temporary)
            .map_err(|e| format!("Cannot save {}: {e}", store.name))?;
        let result = (|| -> Result<(), Box<dyn std::error::Error>> {
            write(&mut file)?;
            file.sync_all()?;
            fs::rename(&temporary, path)?;
            Ok(())
        })();
        result.map_err(|error| {
            let _ = fs::remove_file(&temporary);
            format!("Cannot save {}: {error}", store.name)
        })
    }
}

impl Drop for StoreLock<'_> {
    fn drop(&mut self) {
        // A child can still hold a duplicate after this file closes.
        // SAFETY: this guard owns a live, exclusively locked descriptor.
        unsafe { libc::flock(self.file.as_raw_fd(), libc::LOCK_UN) };
    }
}

#[cfg(test)]
impl StoreLock<'_> {
    pub fn duplicate(&self) -> File {
        self.file.try_clone().unwrap()
    }
}

#[cfg(test)]
pub(super) fn check_read_limit<T: std::fmt::Debug>(
    path: &Path,
    json: &str,
    limit: usize,
    message: &str,
    load: impl Fn() -> Result<T, String>,
) {
    let mut bytes = json.as_bytes().to_vec();
    bytes.resize(limit, b' ');
    fs::write(path, &bytes).unwrap();
    load().unwrap();
    bytes.push(b' ');
    fs::write(path, &bytes).unwrap();
    assert_eq!(load().unwrap_err(), message);
    assert_eq!(fs::read(path).unwrap(), bytes);
}
