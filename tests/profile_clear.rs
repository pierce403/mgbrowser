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
