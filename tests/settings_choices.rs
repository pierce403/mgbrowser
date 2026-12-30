//! Exercise the two optional Settings controls through the public desktop surface.
use mg_chassis::{Browser, ThemePreference, omnibox::SearchEngine, scripts::DisabledScripts};
use mg_sparkle::paint::Fonts;
use std::sync::Arc;

fn click(app: &mut Browser, x: i32, y: i32) {
    app.pointer_down(x, y);
    app.pointer_up(x, y);
}

fn browser() -> Browser {
    let path = std::env::var("MGBROWSER_FONT")
        .unwrap_or_else(|_| "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf".into());
    let fonts = Fonts::from_bytes(std::fs::read(path).unwrap()).unwrap();
    Browser::new(fonts, Arc::new(DisabledScripts))
}

fn open_settings(app: &mut Browser, width: i32) {
    app.paint();
    click(app, width - 28, 31);
    app.paint();
    click(app, width - 140, 142);
}

#[test]
fn settings_choices_fit_the_panel_and_keep_separate_targets() {
    let mut app = browser();
    for width in [600, 624, 640, 901] {
        app.resize(width, 600);
        app.set_theme_preference(if width <= 624 {
            ThemePreference::Light
        } else {
            ThemePreference::Dark
        });
        open_settings(&mut app, width as i32);
        let panel = (width - 40).min(600) as i32;
        let left = (width as i32 - panel) / 2;
        let right = left + panel;
        let top = 125 + 148;
        let bar = right - 130;
        for expected in [
            SearchEngine::Google,
            SearchEngine::Wikipedia,
            SearchEngine::DuckDuckGo,
        ] {
            let frame = app.paint();
            let pixel = |x: i32, y: i32| frame.pixels[(y * width as i32 + x) as usize];
            let bg = pixel(left + 4, top + 5);
            let button = pixel(left + 18, top + 3);
            assert_ne!(button, bg);
            // No lettering in the button gutters or in the outer panel margin.
            for y in top..top + 34 {
                for x in right - 12..right - 3 {
                    assert_eq!(pixel(x, y), bg, "panel edge at {width} [{x},{y}]");
                }
                for x in bar - 14..bar - 8 {
                    assert_eq!(pixel(x, y), button, "search label at {width} [{x},{y}]");
                }
            }
            click(&mut app, left + 320, top + 15);
            assert_eq!(app.take_search_engine_change(), Some(expected));
            assert_eq!(app.take_bookmarks_bar_change(), None);
        }
        for expected in [true, false] {
            app.paint();
            click(&mut app, right - 32, top + 15);
            assert_eq!(app.take_bookmarks_bar_change(), Some(expected));
            assert_eq!(app.take_search_engine_change(), None);
        }
        app.paint();
        click(&mut app, left + 48, 125 + 268);
    }
}
