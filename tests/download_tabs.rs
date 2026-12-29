//! Every pending save must complete against the row that requested it.
use mg_chassis::{
    Browser, Key,
    downloads::{DownloadState, MAX_DOWNLOAD_HISTORY},
    net::Session,
    scripts::DisabledScripts,
};
use mg_sparkle::paint::Fonts;
use std::sync::Arc;

fn tab(session: &Session) -> Browser {
    let path = std::env::var("MGBROWSER_FONT")
        .unwrap_or_else(|_| "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf".into());
    let fonts = Fonts::from_bytes(std::fs::read(path).unwrap()).unwrap();
    let mut app = Browser::new_with_session(fonts, Arc::new(DisabledScripts), session.clone());
    app.navigate("chrome://downloads".into(), None, false);
    app
}

fn save(app: &mut Browser) -> u64 {
    app.handle_key(Key::Character('s'), true, false, false);
    let pending = app.take_pending_downloads();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].url, "chrome://downloads");
    assert_eq!(pending[0].id, app.downloads().last().unwrap().id);
    pending[0].id
}

#[test]
fn saving_in_a_new_tab_keeps_the_first_tabs_file_and_path() {
    let session = Session::new();
    let mut first = tab(&session);
    let id = save(&mut first);
    first.complete_download(id, Ok("first.html".into()));

    let mut next = tab(&session);
    next.set_downloads(first.downloads().to_vec());
    let other = save(&mut next);
    next.complete_download(other, Ok("second.html".into()));
    let entries = next.downloads();
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0], first.downloads()[0]);
    assert_ne!(other, id);
    assert_eq!(entries[1].state, DownloadState::Completed);
    assert_eq!(entries[1].saved_path.as_deref(), Some("second.html"));
}

#[test]
fn two_tabs_can_start_saves_before_either_completion_arrives() {
    let session = Session::new();
    let mut a = tab(&session);
    let mut b = tab(&session);
    let first = save(&mut a);
    let second = save(&mut b);
    assert_ne!(first, second);

    b.complete_download(second, Err("fixture failure".into()));
    a.merge_download(b.downloads()[0].clone());
    assert_eq!(a.downloads().len(), 2);
    assert_eq!(a.downloads()[0].state, DownloadState::InProgress);
    a.complete_download(first, Ok("one.html".into()));
    b.merge_download(a.downloads()[0].clone());
    assert_eq!(b.downloads(), a.downloads());
    b.merge_download(a.downloads()[1].clone());
    assert_eq!(b.downloads(), a.downloads());
    assert_eq!(a.downloads()[0].state, DownloadState::Completed);
    assert_eq!(a.downloads()[1].state, DownloadState::Failed);
    assert_eq!(a.downloads()[1].error.as_deref(), Some("fixture failure"));
}

#[test]
fn imported_rows_do_not_conflict_with_a_fresh_sessions_first_save() {
    let mut app = tab(&Session::new());
    let mut source = tab(&Session::new());
    let id = save(&mut source);
    source.complete_download(id, Ok("existing.html".into()));
    let saved = source.downloads()[0].clone();
    let entries: Vec<_> = (1..=MAX_DOWNLOAD_HISTORY)
        .map(|i| {
            let mut entry = saved.clone();
            entry.id = if i == 1 { u64::MAX } else { (i - 1) as u64 };
            entry
        })
        .collect();
    app.set_downloads(entries.clone());
    let current = save(&mut app);
    assert_ne!(current, 0);
    assert!(entries.iter().all(|entry| entry.id != current));
    app.complete_download(current, Ok("new.html".into()));
    assert_eq!(app.downloads().len(), MAX_DOWNLOAD_HISTORY);
    assert_eq!(&app.downloads()[..MAX_DOWNLOAD_HISTORY - 1], &entries[1..]);
    assert_eq!(
        app.downloads().last().unwrap().saved_path.as_deref(),
        Some("new.html")
    );
}

#[test]
fn the_download_history_cap_counts_unique_rows_in_request_order() {
    let mut app = tab(&Session::new());
    let id = save(&mut app);
    app.complete_download(id, Ok("earlier.html".into()));
    let mut entry = app.downloads()[0].clone();
    let last = MAX_DOWNLOAD_HISTORY as u64 + 2;
    for i in (1..=last).rev() {
        entry.id = i;
        app.merge_download(entry.clone());
    }
    let kept: Vec<_> = app.downloads().iter().map(|entry| entry.id).collect();
    assert_eq!(kept, (3..=last).collect::<Vec<_>>());
}
