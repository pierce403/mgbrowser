//! Use only temporary per-test files. A failed clear must be visible to the host.
use mg_browser::{local_storage::LocalStorageStore, platform, session_store::SessionStore};
use mg_chassis::{Browser, history::HistoryChange, net::Session};
use std::{collections::BTreeMap, fs, sync::Arc};

#[test]
fn clear_reports_a_busy_file_and_succeeds_after_the_lock_is_released() {
    let root = std::env::temp_dir().join(format!("mg-clear-profile-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let path = root.join("local_storage.json");
    let store = Arc::new(LocalStorageStore::at_path(path.clone()));
    let snapshot = BTreeMap::from([(
        "https://fixture.example".to_owned(),
        vec![("key".to_owned(), "value".to_owned())],
    )]);
    store.save_snapshot(&snapshot).unwrap();
    let session = Session::new();
    session.load_local_storage_snapshot(snapshot.clone());
    session.set_storage_persistence(Some(store.clone()));
    let mut page = Browser::new_with_session(
        platform::load_fonts().unwrap(),
        Arc::new(platform::LinuxScripts::default()),
        session.clone(),
    );
    let lock = fs::File::open(root.join(".local_storage.lock")).unwrap();
    lock.try_lock().unwrap();
    page.clear_browsing_data();
    assert!(page.status().contains("Could not clear"));
    let result = page.take_clear_browsing_data_result().unwrap();
    assert!(result.unwrap_err().contains("busy"));
    assert!(!page.take_clear_browsing_data());
    assert_eq!(page.take_history_changes(), [HistoryChange::ClearAll]);
    assert!(session.local_storage_snapshot().is_empty());
    assert_eq!(store.load().unwrap(), snapshot);
    drop(lock);
    page.clear_browsing_data();
    assert_eq!(page.take_clear_browsing_data_result(), Some(Ok(())));
    assert!(!path.exists());
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_non_directory_is_not_a_missing_store() {
    let root = std::env::temp_dir().join(format!("mg-clear-parent-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let parent = root.join("parent");
    let storage = LocalStorageStore::at_path(parent.join("local_storage.json"));
    let session = SessionStore::at_path(parent.join("session.json"));
    storage.clear_file().unwrap();
    session.clear().unwrap();
    fs::write(&parent, b"keep").unwrap();
    assert!(storage.clear_file().is_err());
    assert!(session.clear().is_err());
    assert_eq!(fs::read(parent).unwrap(), b"keep");
    fs::remove_dir_all(&root).unwrap();
}

fn rejected_snapshots(
    path: &std::path::Path,
    valid: &str,
    max_bytes: usize,
    too_many: serde_json::Value,
    load: impl Fn() -> Result<(), String>,
    save: impl Fn() -> Result<(), String>,
    clear: impl Fn() -> Result<(), String>,
) {
    let mut oversized = valid.as_bytes().to_vec();
    oversized.resize(max_bytes + 1, b' ');
    for original in [
        b"{".to_vec(),
        valid.replace("\"version\":1", "\"version\":2").into_bytes(),
        valid.replacen("{", "{\"unknown\":true,", 1).into_bytes(),
        too_many.to_string().into_bytes(),
        oversized,
    ] {
        fs::write(path, &original).unwrap();
        let reason = load().unwrap_err();
        assert_eq!(save().unwrap_err(), reason);
        assert!(fs::read(path).unwrap() == original);
        clear().unwrap();
        assert!(!path.exists());
        save().unwrap();
        load().unwrap();
        save().unwrap();
    }
}

#[test]
fn session_save_preserves_snapshots_that_would_not_load() {
    let root = std::env::temp_dir().join(format!("mg-session-unknown-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let path = root.join("session.json");
    let store = SessionStore::at_path(path.clone());
    let tab = mg_chassis::SessionTab {
        url: "https://example.test/".into(),
        title: "Recorded".into(),
    };
    let entry = serde_json::json!({"url": tab.url, "title": tab.title});
    rejected_snapshots(
        &path,
        r#"{"version":1,"tabs":[]}"#,
        256 * 1024,
        serde_json::json!({"version":1,"tabs":vec![entry;17]}),
        || store.load().map(drop),
        || store.save(std::slice::from_ref(&tab)).map(drop),
        || store.clear(),
    );
    assert_eq!(store.load().unwrap(), [tab]);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn local_storage_save_preserves_snapshots_that_would_not_load() {
    let root = std::env::temp_dir().join(format!("mg-storage-unknown-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let path = root.join("local_storage.json");
    let store = LocalStorageStore::at_path(path.clone());
    let origins: BTreeMap<_, _> = (0..257)
        .map(|n| {
            (
                format!("https://{n}.example.test"),
                Vec::<(String, String)>::new(),
            )
        })
        .collect();
    let current = BTreeMap::from([(
        "https://example.test".to_owned(),
        vec![("key".to_owned(), "value".to_owned())],
    )]);
    rejected_snapshots(
        &path,
        r#"{"version":1,"origins":{}}"#,
        512 * 1024,
        serde_json::json!({"version":1,"origins":origins}),
        || store.load().map(drop),
        || store.save_snapshot(&current),
        || store.clear_file(),
    );
    assert_eq!(store.load().unwrap(), current);
    fs::remove_dir_all(root).unwrap();
}
