//! Native find and page selection share the text positions from layout.
use mg_chassis::{Browser, Key, ScalePreference, history::HistoryEntry, scripts::DisabledScripts};
use mg_sparkle::paint::Fonts;
use std::sync::Arc;

fn history(scale: u16) -> Browser {
    let path = std::env::var("MGBROWSER_FONT")
        .unwrap_or_else(|_| "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf".into());
    let fonts = Fonts::from_bytes(std::fs::read(path).unwrap()).unwrap();
    let mut app = Browser::new(fonts, Arc::new(DisabledScripts));
    app.set_scale_preference(ScalePreference::Percent(scale));
    app.resize(970, 690);
    app.set_browsing_history(vec![
        HistoryEntry::new("https://example.test/1", "préCAFÉpost", 2, 1).unwrap(),
        HistoryEntry::new("https://example.test/2", "déjàCafévu", 1, 1).unwrap(),
    ]);
    app.navigate("chrome://history".into(), None, true);
    app.paint();
    app
}

#[test]
fn moving_find_swaps_both_partial_word_highlights_and_wraps() {
    for scale in [100, 200] {
        let mut app = history(scale);
        app.handle_key(Key::Character('f'), true, false, false);
        app.type_text("café");
        assert_eq!(app.find_match_count(), (1, 2));
        let first = app.paint();
        app.handle_key(Key::FindNext, false, false, false);
        let next = app.paint();
        assert_eq!(app.find_match_count(), (2, 2));
        assert_eq!(app.scroll_position(), 0);
        // The first highlight changes from orange to yellow. The
        // second changes in the opposite direction below the first.
        let mut brighter = Vec::new();
        let mut darker = Vec::new();
        for (i, (&a, &b)) in first.pixels.iter().zip(&next.pixels).enumerate() {
            let y = i / first.width as usize;
            if y < 150 * scale as usize / 100 || a == b {
                continue;
            }
            if (a >> 8) & 255 < (b >> 8) & 255 {
                brighter.push(y);
            } else {
                darker.push(y);
            }
        }
        assert!(!brighter.is_empty() && !darker.is_empty());
        assert!(brighter.last().unwrap() < darker.first().unwrap());
        app.handle_key(Key::FindNext, false, false, false);
        assert!(app.paint().pixels == first.pixels);
        app.handle_key(Key::FindNext, false, true, false);
        assert!(app.paint().pixels == next.pixels);
    }
}

#[test]
fn copying_and_repainting_selection_preserves_page_text_until_navigation() {
    let mut app = history(125);
    let before = app.paint();
    app.handle_key(Key::Character('a'), true, false, false);
    let selected = app.selected_page_text().unwrap();
    assert!(selected.contains("préCAFÉpost"));
    assert!(selected.contains("déjàCafévu"));
    let painted = app.paint();
    assert!(painted.pixels != before.pixels);
    assert_eq!(app.copy_selection(), Some(selected));
    assert!(app.paint().pixels == painted.pixels);
    app.navigate("chrome://version".into(), None, true);
    app.paint();
    assert_eq!(app.selected_page_text(), None);
}
