//! The address menu must show every keyboard destination even at the minimum window size.
use mg_browser::platform::load_fonts;
use mg_chassis::{Browser, Key, ScalePreference, scripts::DisabledScripts};
use std::sync::Arc;

fn menu(width: u32, height: u32, scale: u16) -> Browser {
    let mut app = Browser::new(load_fonts().unwrap(), Arc::new(DisabledScripts));
    app.set_scale_preference(ScalePreference::Percent(scale));
    app.resize(width, height);
    app.handle_key(Key::Character('l'), true, false, false);
    app.type_text("chrome");
    app
}

fn check_rows(width: u32, height: u32, scale: u16) {
    let mut app = menu(width, height, scale);
    let first = app.paint();
    let w = first.width as usize;
    let mut last = 52 * scale as usize / 100;
    for i in 1..=6 {
        app.handle_key(Key::Down, false, false, false);
        let selected = app.paint();
        let rows = first
            .pixels
            .chunks_exact(w)
            .zip(selected.pixels.chunks_exact(w))
            .enumerate()
            .filter(|(_, (a, b))| a != b)
            .map(|(y, _)| y)
            .collect::<Vec<_>>();
        assert!(
            rows.len() >= 20 * scale as usize / 100,
            "invisible row {i} at {width}x{height}, {scale}%"
        );
        assert!(rows[0] >= last);
        last = rows.last().unwrap() + 1;
        assert!(last <= (height as usize - 29) * scale as usize / 100);
    }
    app.handle_key(Key::Down, false, false, false);
    assert!(app.paint().pixels == first.pixels);
}

#[test]
fn narrow_windows_show_the_selected_row() {
    for width in [360, 371, 372, 479, 480, 575, 576] {
        check_rows(width, 360, 100);
    }
}

#[test]
fn short_windows_show_the_selected_row() {
    for height in [240, 269, 270, 279, 280] {
        check_rows(700, height, 100);
    }
}

#[test]
fn all_six_rows_fit_above_the_status_bar_at_different_scales() {
    for scale in [75, 125, 200, 300] {
        check_rows(360, 240, scale);
    }
}

#[test]
fn regular_windows_still_show_six_rows() {
    check_rows(900, 600, 100);
}

#[test]
fn the_last_compact_row_accepts_a_click_after_resizing() {
    for scale in [100, 200] {
        let mut app = menu(900, 600, scale);
        app.handle_key(Key::Up, false, false, false);
        app.paint();
        app.resize(360, 240);
        app.paint();
        app.pointer_down(260, 192);
        app.pointer_up(260, 192);
        assert_eq!(app.page_url(), "chrome://settings");
    }
}

#[test]
fn the_menu_border_blocks_the_bookmark_underneath() {
    let mut app = menu(360, 320, 100);
    app.set_bookmarks(vec![
        mg_chassis::bookmarks::Bookmark::new("http://127.0.0.1:0/hidden", "Saved").unwrap(),
    ]);
    app.set_bookmarks_bar(true);
    app.paint();
    app.pointer_down(25, 75);
    app.pointer_up(25, 75);
    assert!(!app.is_loading());
    assert_eq!(app.page_url(), "about:blank");
    app.handle_key(Key::Up, false, false, false);
    app.handle_key(Key::Enter, false, false, false);
    assert_eq!(app.page_url(), "chrome://settings");
}

#[test]
fn clicking_the_find_border_keeps_the_search_field_focused() {
    let mut app = menu(900, 600, 100);
    app.handle_key(Key::FindNext, false, false, false);
    app.paint();
    app.pointer_down(590, 73);
    app.pointer_up(590, 73);
    app.type_text("needle");
    assert_eq!(app.find_query(), "needle");
}

#[test]
fn the_part_to_the_left_of_the_field_is_also_clickable() {
    let mut app = menu(360, 240, 100);
    app.paint();
    app.pointer_down(60, 116);
    app.pointer_up(60, 116);
    assert_eq!(app.page_url(), "chrome://history");
}
