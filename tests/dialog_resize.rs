//! A change of dialog geometry must not turn Enter into a different action.
use mg_chassis::{
    Browser, Key, ThemePreference,
    bookmarks::Bookmark,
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

#[test]
fn downloads_close_survives_appearance_of_clear_all() {
    let mut app = browser(399, 600);
    app.set_downloads(vec![DownloadEntry {
        id: 1,
        url: FIRST.into(),
        filename: "fixture.txt".into(),
        saved_path: None,
        mime: "text/plain".into(),
        bytes: 1,
        state: DownloadState::Completed,
        error: None,
    }]);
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
