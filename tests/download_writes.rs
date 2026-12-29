//! File creation and collision behavior shared by desktop and automation downloads.
use mg_browser::downloads::DownloadStore;
use mg_chassis::downloads::{MAX_DOWNLOAD_BYTES, PendingDownload};
use std::{
    fs,
    os::unix::fs::{PermissionsExt, symlink},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "mg-download-writes-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn download(name: &str) -> PendingDownload {
    PendingDownload {
        id: 1,
        url: "https://example.test/download".into(),
        suggested_filename: name.into(),
        mime: "application/gzip".into(),
        body: vec![0, 13, 255],
    }
}

#[test]
fn exact_files_are_exclusive_and_numbered_files_skip_existing_names() {
    let root = Scratch::new();
    let dir = root.0.join("nested");
    let store = DownloadStore::from_dir(Some(dir.clone()));
    let item = download("résumé.tar.gz");
    let first = DownloadStore::save_exact_named(&dir, &item.suggested_filename, b"old").unwrap();
    assert_eq!(first, dir.join("résumé.tar.gz"));
    assert!(DownloadStore::save_exact_named(&dir, &item.suggested_filename, b"new").is_err());
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
    let link = dir.join("résumé (1).tar.gz");
    symlink(&first, &link).unwrap();
    assert!(DownloadStore::save_exact_named(&dir, "résumé (1).tar.gz", b"new").is_err());
    let saved = store.save(&item).unwrap();
    assert_eq!(saved, dir.join("résumé (2).tar.gz"));
    assert_eq!(fs::read(&saved).unwrap(), item.body);
    assert_eq!(fs::read(&first).unwrap(), b"old");
    assert_eq!(fs::read_link(link).unwrap(), first);
    for path in [first, saved] {
        assert_eq!(
            fs::metadata(path).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
}

#[test]
fn invalid_names_and_directories_do_not_create_files() {
    let root = Scratch::new();
    let dir = root.0.join("unused");
    for name in ["", ".", "..", "../data", "d/e", "a\\b", "a\nb", "a\0b"] {
        assert_eq!(
            DownloadStore::save_exact_named(&dir, name, b"abc").unwrap_err(),
            "Invalid download target filename"
        );
    }
    assert!(!dir.exists());
    assert!(DownloadStore::save_exact_named(Path::new("relative"), "file", b"abc").is_err());
    let link = root.0.join("link");
    symlink(&root.0, &link).unwrap();
    let store = DownloadStore::from_dir(Some(link.clone()));
    let err = store.save(&download("link.tar.gz")).unwrap_err();
    assert!(err.contains("real directory"));
    assert_eq!(
        DownloadStore::save_exact_named(&link, "data", b"abc").unwrap_err(),
        err
    );
    assert_eq!(fs::read_dir(&root.0).unwrap().count(), 1);
}

#[test]
fn both_download_modes_accept_the_byte_limit_and_reject_one_more() {
    let root = Scratch::new();
    let dir = &root.0;
    let store = DownloadStore::from_dir(Some(dir.clone()));
    let mut data = download("file");
    data.body.resize(MAX_DOWNLOAD_BYTES, 0x5a);
    for path in [
        store.save(&data).unwrap(),
        DownloadStore::save_exact_named(dir, "exact", &data.body).unwrap(),
    ] {
        assert_eq!(fs::read(path).unwrap(), data.body);
    }
    data.body.push(1);
    assert_eq!(
        store.save(&data).unwrap_err(),
        "Download exceeds 8 MiB limit"
    );
    assert_eq!(
        DownloadStore::save_exact_named(dir, "new", &data.body).unwrap_err(),
        "Download exceeds 8 MiB limit"
    );
    assert_eq!(fs::read_dir(dir).unwrap().count(), 2);
}

#[test]
fn numbered_saves_stop_after_the_thousandth_candidate() {
    let root = Scratch::new();
    let dir = &root.0;
    let store = DownloadStore::from_dir(Some(dir.clone()));
    let mut data = download("no-extension");
    data.mime.clear();
    let first = store.save(&data).unwrap();
    assert_eq!(first, dir.join("no-extension"));
    for index in 1..999 {
        fs::hard_link(&first, dir.join(format!("no-extension ({index})"))).unwrap();
    }
    let last = store.save(&data).unwrap();
    assert_eq!(last, dir.join("no-extension (999)"));
    assert_eq!(
        store.save(&data).unwrap_err(),
        "Too many colliding download filenames in Downloads directory"
    );
    assert_eq!(fs::read_dir(dir).unwrap().count(), 1000);
    assert_eq!(fs::read(first).unwrap(), data.body);
    assert_eq!(fs::read(last).unwrap(), data.body);
}
