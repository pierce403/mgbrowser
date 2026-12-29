//! Native Inspector input through the public Chassis embedding API.
use mg_chassis::{Browser, Key, scripts::DisabledScripts};
use mg_sparkle::paint::Fonts;
use std::sync::Arc;

fn inspector() -> Browser {
    let path = std::env::var("MGBROWSER_FONT")
        .unwrap_or_else(|_| "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf".into());
    let fonts = Fonts::from_bytes(std::fs::read(path).unwrap()).unwrap();
    let mut browser = Browser::new(fonts, Arc::new(DisabledScripts));
    browser.resize(1100, 600);
    let rows = (1..=24)
        .map(|i| {
            mg_chassis::history::HistoryEntry::new(
                &format!("https://example.test/{i}"),
                "Fixture",
                i,
                1,
            )
            .unwrap()
        })
        .collect();
    browser.set_browsing_history(rows);
    browser.navigate("chrome://history".into(), None, true);
    assert_eq!(browser.document().title, "History");
    browser.toggle_devtools();
    browser.paint();
    browser
}

fn click(browser: &mut Browser, x: i32, y: i32) {
    browser.pointer_down(x, y);
    browser.pointer_up(x, y);
    browser.paint();
}

fn wheel_during_history(width: u32) {
    let mut browser = inspector();
    click(&mut browser, 1074, 32); // Menu
    click(&mut browser, 990, 246); // History
    browser.resize(width, 600);
    browser.pointer_move(width as i32 - 12, 330);
    let dialog = browser.paint().pixels;
    browser.wheel_scroll_by(100);
    assert!(
        browser.paint().pixels == dialog,
        "wheel changed the dialog view"
    );
    browser.handle_key(Key::Escape, false, false, false);
    let shown = browser.paint().pixels;
    assert!(shown != dialog, "History did not dismiss");
    let mut control = inspector();
    control.resize(width, 600);
    control.pointer_move(width as i32 - 12, 330);
    assert!(
        shown == control.paint().pixels,
        "covered Inspector scrolled"
    );
    browser.wheel_scroll_by(100);
    assert!(
        browser.paint().pixels != shown,
        "visible Inspector did not scroll"
    );
    assert_eq!(browser.scroll_position(), 0);
}

#[test]
fn docked_inspector_ignores_wheel_behind_history() {
    wheel_during_history(1100);
}

#[test]
fn compact_inspector_ignores_wheel_behind_history() {
    wheel_during_history(640);
}

#[test]
fn context_menu_keeps_the_selected_element_in_place() {
    let mut browser = inspector();
    let open_and_close = |browser: &mut Browser, scroll: bool| {
        browser.context_menu_at(840, 154);
        let menu = browser.paint().pixels;
        if scroll {
            browser.pointer_move(900, 215);
            browser.wheel_scroll_by(100);
            assert!(
                browser.paint().pixels == menu,
                "wheel moved the covered tree"
            );
        }
        browser.handle_key(Key::Escape, false, false, false);
        let restored = browser.paint().pixels;
        assert!(menu != restored, "context menu did not dismiss");
        restored
    };
    let before = open_and_close(&mut browser, false);
    assert!(before == open_and_close(&mut browser, true));
    browser.wheel_scroll_by(100);
    assert!(
        browser.paint().pixels != before,
        "visible tree did not scroll"
    );
    assert_eq!(browser.scroll_position(), 0);
}
