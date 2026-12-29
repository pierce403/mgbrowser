//! Bounded reads and single-writer locks for the desktop's JSON stores.
//! Each store owns its schema, update rules and publication under the lock.
use std::{
    fs::{self, File, OpenOptions},
    io::Read,
    os::{
        fd::AsRawFd,
        unix::fs::{DirBuilderExt, OpenOptionsExt},
    },
    path::{Path, PathBuf},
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
    pub name: &'static str,
    pub max_bytes: u64,
    pub not_regular: &'static str,
    pub too_large: &'static str,
    pub lock_name: &'static str,
    pub invalid_lock: &'static str,
    pub busy: &'static str,
}

impl StoreFile {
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

    pub fn lock(&self, parent: &Path) -> Result<StoreLock, String> {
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
        Ok(StoreLock(lock))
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
        let Ok(meta) = fs::symlink_metadata(path) else {
            return Ok(());
        };
        if !meta.is_file() {
            return Err(format!(
                "Refusing to remove non-regular {} entry",
                self.name
            ));
        }
        if let Some(parent) = path.parent()
            && parent.exists()
        {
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
pub(super) struct StoreLock(File);

impl Drop for StoreLock {
    fn drop(&mut self) {
        // A child can still hold a duplicate after this file closes.
        // SAFETY: this guard owns a live, exclusively locked descriptor.
        unsafe { libc::flock(self.0.as_raw_fd(), libc::LOCK_UN) };
    }
}

#[cfg(test)]
impl StoreLock {
    pub fn duplicate(&self) -> File {
        self.0.try_clone().unwrap()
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
