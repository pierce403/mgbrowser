//! Host updates can arrive from another tab while the address menu is in use.
use mg_browser::platform::load_fonts;
use mg_chassis::{
    Browser, Key, bookmarks::Bookmark, history::HistoryEntry, scripts::DisabledScripts,
};
use std::sync::Arc;

fn places(ids: &[u8]) -> Vec<HistoryEntry> {
    ids.iter()
        .map(|id| {
            HistoryEntry::new(&format!("http://127.0.0.1:0/bird-{id}"), "cranes", 11, 1).unwrap()
        })
        .collect()
}

fn marks(ids: &[u8]) -> Vec<Bookmark> {
    places(ids)
        .into_iter()
        .map(|entry| Bookmark::new(&entry.url, &entry.title).unwrap())
        .collect()
}

fn prepare(history: &[u8], saved: &[u8], steps: usize) -> Browser {
    let mut app = Browser::new(load_fonts().unwrap(), Arc::new(DisabledScripts));
    app.resize(900, 600);
    app.set_browsing_history(places(history));
    app.set_bookmarks(marks(saved));
    app.handle_key(Key::Character('l'), true, false, false);
    app.type_text("cranes");
    for _ in 0..steps {
        app.handle_key(Key::Down, false, false, false);
    }
    app
}

fn rows(app: &mut Browser) -> Vec<u32> {
    app.paint().pixels[52 * 900..176 * 900].to_vec()
}

#[test]
fn a_history_clear_discards_the_removed_selection_and_rows() {
    let mut app = prepare(&[1, 2], &[], 2);
    let old = rows(&mut app);
    let expected = rows(&mut prepare(&[], &[], 0));
    assert!(old != expected);
    app.set_browsing_history(Vec::new());
    assert!(rows(&mut app) == expected);
}

#[test]
fn a_new_visit_moves_the_highlight_with_its_destination() {
    let mut app = prepare(&[1, 2], &[], 2);
    app.set_browsing_history(places(&[2, 1]));
    assert!(rows(&mut app) == rows(&mut prepare(&[2, 1], &[], 3)));
}

#[test]
fn removing_a_bookmark_can_reveal_a_history_match_at_a_new_index() {
    let mut app = prepare(&[1, 2], &[2], 2);
    app.set_bookmarks(Vec::new());
    assert!(rows(&mut app) == rows(&mut prepare(&[1, 2], &[], 3)));
}

#[test]
fn a_deleted_bookmark_does_not_select_its_neighbor() {
    let mut app = prepare(&[1], &[3, 4], 2);
    app.set_bookmarks(marks(&[4]));
    assert!(rows(&mut app) == rows(&mut prepare(&[1], &[4], 0)));
}

#[test]
fn changing_the_rows_cancels_the_old_press_before_and_after_paint() {
    for repaint in [false, true] {
        let mut app = prepare(&[1, 2], &[], 0);
        app.paint();
        app.pointer_down(320, 96);
        app.set_browsing_history(places(&[2]));
        if repaint {
            app.paint();
        }
        app.pointer_up(320, 96);
        assert!(
            !app.is_loading(),
            "a stale press navigated with repaint={repaint}"
        );
        assert!(rows(&mut app) == rows(&mut prepare(&[2], &[], 0)));
    }
}

#[test]
fn host_updates_do_not_reopen_the_menu_after_escape() {
    let mut app = prepare(&[1], &[2], 3);
    app.handle_key(Key::Escape, false, false, false);
    let closed = rows(&mut app);
    app.set_browsing_history(places(&[3]));
    app.set_bookmarks(marks(&[4]));
    assert!(rows(&mut app) == closed);
}

#[test]
fn a_press_before_the_new_rows_are_painted_cannot_choose_a_replacement() {
    let mut app = prepare(&[1, 2], &[], 0);
    app.paint();
    app.set_browsing_history(places(&[2]));
    app.pointer_down(320, 96);
    app.paint();
    app.pointer_up(320, 96);
    assert!(!app.is_loading());
    assert!(rows(&mut app) == rows(&mut prepare(&[2], &[], 0)));
}
