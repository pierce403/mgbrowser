//! Resizing or refreshing a dialog must preserve or cancel a pending action.
use mg_chassis::{
    Browser, Key, ThemePreference,
    bookmarks::{Bookmark, BookmarkChange},
    downloads::{DownloadEntry, DownloadState},
    history::{HistoryChange, HistoryEntry},
    scripts::DisabledScripts,
};
use mg_sparkle::paint::Fonts;
use std::sync::Arc;

fn browser(width: u32, height: u32) -> Browser {
    let path = std::env::var("MGBROWSER_FONT")
        .unwrap_or_else(|_| "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf".into());
    let fonts = Fonts::from_bytes(std::fs::read(path).unwrap()).unwrap();
    let mut app = Browser::new(fonts, Arc::new(DisabledScripts));
    app.resize(width, height);
    app
}

fn click(app: &mut Browser, x: i32, y: i32) {
    app.paint();
    app.pointer_down(x, y);
    app.pointer_up(x, y);
}

fn enter(app: &mut Browser) {
    app.handle_key(Key::Enter, false, false, false);
}

fn tab(app: &mut Browser, count: usize) {
    for _ in 0..count {
        app.handle_key(Key::Tab, false, false, false);
    }
}

const FIRST: &str = "https://example.test/a";
const SECOND: &str = "https://example.test/b";

fn history(width: u32, height: u32) -> Browser {
    let mut app = browser(width, height);
    app.set_browsing_history(
        [FIRST, SECOND]
            .map(|url| HistoryEntry::new(url, "Fixture", 1, 1).unwrap())
            .into(),
    );
    app.handle_key(Key::Character('h'), true, false, false);
    app.paint();
    app
}

#[test]
fn disappearing_history_row_cannot_clear_the_profile() {
    for paint in [false, true] {
        let mut app = history(640, 600);
        tab(&mut app, 3); // Remove the second visit.
        app.resize(640, 240); // Only one visit fits.
        if paint {
            app.paint();
        }
        enter(&mut app);
        assert!(!app.take_clear_browsing_data());
        assert!(app.take_history_changes().is_empty());
        assert_eq!(app.browsing_history().len(), 2);
    }
}

#[test]
fn history_close_survives_appearance_of_clear_all() {
    let mut app = history(399, 600);
    app.handle_key(Key::Tab, false, true, false);
    app.resize_surface(400, 600);
    app.paint();
    enter(&mut app);
    assert!(!app.take_clear_browsing_data());
    assert_eq!(app.browsing_history().len(), 2);
}

fn download() -> DownloadEntry {
    DownloadEntry {
        id: 1,
        url: FIRST.into(),
        filename: "fixture.txt".into(),
        saved_path: None,
        mime: "text/plain".into(),
        bytes: 1,
        state: DownloadState::Completed,
        error: None,
    }
}

#[test]
fn downloads_close_survives_appearance_of_clear_all() {
    let mut app = browser(399, 600);
    app.set_downloads(vec![download()]);
    app.handle_key(Key::Character('j'), true, false, false);
    app.paint(); // Close is the only control.
    app.resize(400, 600);
    app.paint();
    enter(&mut app);
    assert_eq!(app.downloads().len(), 1);
}

#[test]
fn growing_bookmark_list_does_not_turn_close_into_remove() {
    let mut app = browser(640, 240);
    app.set_bookmarks(
        [FIRST, SECOND]
            .map(|url| Bookmark::new(url, "Fixture").unwrap())
            .into(),
    );
    app.handle_key(Key::Character('o'), true, true, false);
    app.paint();
    app.handle_key(Key::Tab, false, true, false);
    app.resize(640, 600);
    app.paint();
    enter(&mut app);
    assert!(app.take_bookmark_change().is_none());
}

#[test]
fn history_remove_follows_the_entry_when_pages_combine() {
    for paint in [false, true] {
        let mut app = history(640, 240);
        tab(&mut app, 2);
        enter(&mut app); // Next page.
        app.paint();
        tab(&mut app, 1); // Remove the second visit.
        app.resize(640, 600);
        if paint {
            app.paint();
        }
        enter(&mut app);
        assert_eq!(
            app.take_history_changes(),
            [HistoryChange::Remove(SECOND.into())]
        );
        assert_eq!(app.browsing_history()[0].url, FIRST);
    }
}

#[test]
fn closing_the_compact_menu_after_growing_does_not_zoom() {
    let mut app = browser(640, 240);
    click(&mut app, 612, 31);
    app.handle_key(Key::Tab, false, true, false);
    app.resize(640, 600);
    app.paint();
    enter(&mut app);
    assert_eq!(app.page_zoom_percent(), 100);
}

#[test]
fn hidden_settings_choice_moves_focus_to_close_without_changing_theme() {
    for (x, width, height) in [(340, 599, 600), (548, 640, 319)] {
        let mut app = browser(640, 600);
        app.set_theme_preference(ThemePreference::Dark);
        click(&mut app, 612, 31);
        click(&mut app, 500, 142);
        click(&mut app, x, 288);
        assert_eq!(app.take_search_engine_change().is_some(), x == 340);
        assert_eq!(app.take_bookmarks_bar_change(), (x == 548).then_some(true));
        app.resize(width, height);
        let frame = app.paint();
        let left = (width - (width - 40).min(600)) / 2;
        let close_y = if height < 320 {
            height - 236 + 188
        } else {
            125 + 254
        };
        let at = ((close_y + 8) * width + left + 15) as usize;
        assert_ne!(frame.pixels[at], frame.pixels[at - 3]);
        enter(&mut app);
        assert_eq!(app.take_theme_change(), None);
        assert_eq!(app.theme_preference(), ThemePreference::Dark);
        assert_ne!(app.paint().pixels[at + 4], frame.pixels[at + 4]);
    }
}

#[test]
fn clear_remains_reachable_intentionally_after_rows_are_hidden() {
    let mut app = history(640, 600);
    app.handle_key(Key::Tab, false, true, false);
    app.handle_key(Key::Tab, false, true, false); // Clear all.
    app.resize(640, 240);
    app.paint();
    enter(&mut app);
    assert!(app.take_clear_browsing_data());
    assert_eq!(app.take_history_changes(), [HistoryChange::ClearAll]);
}

#[test]
fn row_removal_is_unchanged_when_the_count_of_pages_is_unchanged() {
    let mut app = history(640, 600);
    tab(&mut app, 3);
    app.resize(600, 420);
    enter(&mut app);
    assert_eq!(
        app.take_history_changes(),
        [HistoryChange::Remove(SECOND.into())]
    );
    assert_eq!(app.browsing_history()[0].url, FIRST);
}

#[test]
fn refreshed_history_does_not_turn_close_into_remove() {
    let mut app = history(640, 600);
    let mut rows = app.browsing_history().to_vec();
    app.handle_key(Key::Tab, false, true, false);
    rows.insert(
        0,
        HistoryEntry::new("https://example.test/new", "new visit", 2, 1).unwrap(),
    );
    app.set_browsing_history(rows);
    app.paint();
    enter(&mut app);
    assert!(app.take_history_changes().is_empty());
    assert_eq!(app.browsing_history().len(), 3);
}

#[test]
fn a_disappearing_visit_cannot_turn_enter_into_a_profile_clear() {
    let mut app = history(640, 600);
    tab(&mut app, 2);
    app.set_browsing_history(app.browsing_history()[..1].to_vec());
    enter(&mut app);
    assert!(!app.take_clear_browsing_data());
    assert_eq!(app.browsing_history().len(), 1);
}

#[test]
fn removing_a_visit_does_not_arm_the_next_remove_button() {
    let mut app = history(640, 600);
    tab(&mut app, 1);
    enter(&mut app);
    app.paint();
    assert_eq!(
        app.take_history_changes(),
        [HistoryChange::Remove(FIRST.into())]
    );
    enter(&mut app);
    assert!(app.take_history_changes().is_empty());
    assert_eq!(app.browsing_history()[0].url, SECOND);
}

#[test]
fn history_refresh_cancels_a_pending_click_even_before_repaint() {
    for paint in [false, true] {
        let mut app = history(640, 600);
        app.pointer_down(555, 112);
        let mut rows = app.browsing_history().to_vec();
        rows.reverse();
        app.set_browsing_history(rows);
        if paint {
            app.paint();
        }
        app.pointer_up(555, 112);
        assert!(app.take_history_changes().is_empty());
        app.paint();
        click(&mut app, 555, 112);
        assert_eq!(
            app.take_history_changes(),
            [HistoryChange::Remove(SECOND.into())]
        );
    }
}

#[test]
fn an_arriving_download_cannot_replace_close_with_clear() {
    let mut app = browser(640, 600);
    app.handle_key(Key::Character('j'), true, false, false);
    app.paint();
    app.set_downloads(vec![download()]);
    app.paint();
    enter(&mut app);
    assert_eq!(app.downloads().len(), 1);
}

#[test]
fn a_background_bookmark_update_cannot_select_a_different_theme() {
    let mut app = browser(640, 600);
    app.set_theme_preference(ThemePreference::Dark);
    click(&mut app, 612, 31);
    click(&mut app, 500, 142);
    app.handle_key(Key::Tab, false, false, false); // System size
    app.set_bookmarks(vec![Bookmark::new(FIRST, "Fixture").unwrap()]);
    enter(&mut app);
    assert_eq!(app.take_theme_change(), None);
    assert!(app.take_scale_change().is_some());
}

#[test]
fn unchanged_history_keeps_the_selected_visit() {
    let mut app = history(640, 600);
    tab(&mut app, 3);
    app.set_browsing_history(app.browsing_history().to_vec());
    app.paint();
    enter(&mut app);
    assert_eq!(
        app.take_history_changes(),
        [HistoryChange::Remove(SECOND.into())]
    );
}

#[test]
fn reopening_after_a_closed_history_list_shrinks_uses_the_first_page_before_paint() {
    let mut app = history(640, 240);
    tab(&mut app, 2);
    enter(&mut app);
    app.paint();
    app.handle_key(Key::Escape, false, false, false);
    app.set_browsing_history(app.browsing_history()[..1].to_vec());
    app.handle_key(Key::Character('h'), true, false, false);
    tab(&mut app, 1);
    enter(&mut app);
    assert!(!app.take_clear_browsing_data());
    assert_eq!(
        app.take_history_changes(),
        [HistoryChange::Remove(FIRST.into())]
    );
}

#[test]
fn reopening_after_a_closed_bookmark_list_shrinks_uses_the_first_page_before_paint() {
    let mut app = browser(640, 240);
    let first = Bookmark::new(FIRST, "First").unwrap();
    app.set_bookmarks(vec![
        first.clone(),
        Bookmark::new(SECOND, "Second").unwrap(),
    ]);
    app.handle_key(Key::Character('o'), true, true, false);
    tab(&mut app, 2);
    enter(&mut app);
    app.paint();
    app.handle_key(Key::Escape, false, false, false);
    app.set_bookmarks(vec![first]);
    app.handle_key(Key::Character('o'), true, true, false);
    tab(&mut app, 1);
    enter(&mut app);
    assert!(matches!(
        app.take_bookmark_change(),
        Some(BookmarkChange::Remove(url)) if url == FIRST
    ));
}

fn check_toggle(key: char, other: char) {
    let mut app = browser(640, 600);
    app.navigate("chrome://downloads".into(), None, false);
    let press = |app: &mut Browser, ch| app.handle_key(Key::Character(ch), true, false, false);
    for ch in [key, key.to_ascii_uppercase()] {
        press(&mut app, ch);
        app.paint();
        press(&mut app, other); // A different dialog cannot replace this one.
        app.handle_key(Key::Character(ch), true, false, true);
        press(&mut app, 's');
        assert!(app.take_pending_downloads().is_empty());
        press(&mut app, ch);
        press(&mut app, 's');
        let saves = app.take_pending_downloads();
        assert_eq!(saves.len(), 1);
        assert_eq!(saves[0].url, "chrome://downloads");
        app.complete_download(saves[0].id, Ok("saved.html".into()));
    }
    assert_eq!(app.downloads().len(), 2);
    assert!(!app.take_clear_browsing_data());
}

#[test]
fn history_shortcut_toggles_only_its_own_dialog() {
    check_toggle('h', 'j');
}

#[test]
fn downloads_shortcut_toggles_only_its_own_dialog() {
    check_toggle('j', 'h');
}
