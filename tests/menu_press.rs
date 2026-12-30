//! A click that started on an address suggestion belongs only to that menu.
use mg_browser::platform::load_fonts;
use mg_chassis::{Browser, Key, scripts::DisabledScripts};
use std::sync::Arc;

fn pressed(page: &str, y: i32) -> Browser {
    let mut app = Browser::new(load_fonts().unwrap(), Arc::new(DisabledScripts));
    app.resize(900, 600);
    app.navigate(page.to_owned(), None, true);
    app.handle_key(Key::Character('l'), true, false, false);
    app.type_text("chrome");
    app.paint();
    app.pointer_down(250, y);
    app
}

#[test]
fn escape_discards_a_press_before_repaint() {
    let mut app = pressed("about:blank", 96);
    app.handle_key(Key::Escape, false, false, false);
    app.pointer_up(250, 96);
    assert_eq!(app.page_url(), "about:blank");
}

#[test]
fn escape_does_not_send_the_release_to_the_link_underneath() {
    let mut app = pressed("chrome://newtab", 116);
    app.handle_key(Key::Escape, false, false, false);
    app.paint();
    app.pointer_up(250, 116);
    assert_eq!(app.page_url(), "chrome://newtab");
}

fn change(repaint: bool) {
    let mut app = pressed("about:blank", 96);
    app.type_text("://hist");
    if repaint {
        app.paint();
    }
    app.pointer_up(250, 96);
    assert_eq!(app.page_url(), "about:blank");
    app.paint();
    app.pointer_down(250, 96);
    app.pointer_up(250, 96);
    assert_eq!(app.page_url(), "chrome://history");
}

#[test]
fn an_edit_cancels_the_press_before_repaint() {
    change(false);
}

#[test]
fn an_edit_cancels_the_press_after_repaint() {
    change(true);
}

#[test]
fn a_repaint_without_a_change_preserves_the_press() {
    let mut app = pressed("about:blank", 96);
    app.paint();
    app.pointer_up(250, 96);
    assert_eq!(app.page_url(), "chrome://newtab");
}

#[test]
fn editing_before_a_toolbar_click_keeps_the_zoom_button_live() {
    for repaint in [false, true] {
        let mut app = Browser::new(load_fonts().unwrap(), Arc::new(DisabledScripts));
        app.resize(900, 600);
        app.set_page_zoom_percent(150);
        app.paint();
        app.handle_key(Key::Character('l'), true, false, false);
        app.type_text("chrome");
        app.pointer_down(765, 31);
        if repaint {
            app.paint();
        }
        app.pointer_up(765, 31);
        assert_eq!(app.page_zoom_percent(), 100, "repaint={repaint}");
    }
}

#[test]
fn opening_find_cancels_a_pressed_address_choice() {
    for (key, ctrl) in [(Key::Character('f'), true), (Key::FindNext, false)] {
        for repaint in [false, true] {
            let mut app = pressed("chrome://newtab", 116);
            app.handle_key(key, ctrl, false, false);
            assert!(app.find_bar_open());
            if repaint {
                app.paint();
            }
            app.pointer_up(250, 116);
            assert_eq!(
                app.page_url(),
                "chrome://newtab",
                "{key:?}, repaint={repaint}"
            );
        }
    }
}

#[test]
fn tabbing_to_the_page_cancels_a_pressed_address_choice() {
    for repaint in [false, true] {
        let mut app = pressed("chrome://newtab", 116);
        app.handle_key(Key::Tab, false, false, false);
        if repaint {
            app.paint();
        }
        app.pointer_up(250, 116);
        assert_eq!(app.page_url(), "chrome://newtab", "repaint={repaint}");
    }
}

#[test]
fn tab_without_a_field_keeps_the_visible_choice() {
    let mut app = pressed("about:blank", 96);
    app.handle_key(Key::Tab, false, false, false);
    app.paint();
    app.pointer_up(250, 96);
    assert_eq!(app.page_url(), "chrome://newtab");
}

#[test]
fn escape_while_pressing_find_does_not_reopen_it_on_release() {
    let mut app = Browser::new(load_fonts().unwrap(), Arc::new(DisabledScripts));
    app.resize(900, 600);
    app.handle_key(Key::FindNext, false, false, false);
    app.paint();
    app.pointer_down(590, 78);
    app.handle_key(Key::Escape, false, false, false);
    app.pointer_up(590, 78);
    assert!(!app.find_bar_open());
}

#[test]
fn dragging_from_a_menu_does_not_select_page_text_or_steal_find_focus() {
    let mut app = pressed("chrome://newtab", 116);
    app.handle_key(Key::Character('f'), true, false, false);
    app.pointer_move(480, 188);
    app.pointer_up(480, 188);
    app.type_text("needle");
    assert_eq!(app.find_query(), "needle");
    assert_eq!(app.selected_page_text(), None);
    assert!(app.take_clipboard_update().is_none());
}
