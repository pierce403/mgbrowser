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

#[test]
fn find_keeps_lowercase_expansions_whole_and_skips_overlaps() {
    let mut app = history(100);
    app.set_browsing_history(vec![
        HistoryEntry::new("https://example.test/3", "ΩİΩ aAaAaZ", 3, 1).unwrap(),
        HistoryEntry::new("https://example.test/4", "𐐏ΜΟΝΟΣ", 2, 1).unwrap(),
    ]);
    app.paint();
    for (query, expected) in [
        ("ωi", 0),       // partial expansion at the end
        ("\u{307}ω", 0), // partial expansion at the start
        ("ωi\u{307}ω", 1),
        ("ωİω", 1),
        ("𐐷μ", 1),
        ("aaaaz", 1), // reuse the repeated prefix after the first mismatch
        ("aa", 2),    // do not count overlapping pairs
    ] {
        app.handle_key(Key::Character('f'), true, false, false);
        app.type_text(query);
        assert_eq!(app.find_match_count().1, expected, "{query:?}");
        app.handle_key(Key::Escape, false, false, false);
    }
}

#[test]
fn find_stops_at_the_match_limit_and_wraps_back_to_the_start() {
    let mut app = history(100);
    let title = "Ω".repeat(128);
    app.set_browsing_history(
        (0..33)
            .map(|i| HistoryEntry::new(&format!("https://example.test/{i}"), &title, i, 1).unwrap())
            .collect(),
    );
    app.paint();
    app.handle_key(Key::Character('f'), true, false, false);
    app.type_text("ω");
    assert_eq!(app.find_match_count(), (1, 4096));
    app.handle_key(Key::FindNext, false, true, false);
    assert_eq!(app.find_match_count(), (4096, 4096));
    app.handle_key(Key::FindNext, false, false, false);
    assert_eq!(app.find_match_count(), (1, 4096));
}

#[test]
fn keyboard_word_moves_and_deletion_split_at_hyphens_and_keep_underscores() {
    let mut app = history(100);
    app.handle_key(Key::Character('l'), true, false, false);
    let prefix = "a".repeat(8100);
    app.type_text(&format!("{prefix} café-猫_2🙂"));
    app.handle_key(Key::Left, true, true, false);
    assert_eq!(app.copy_selection().as_deref(), Some("猫_2🙂"));
    app.handle_key(Key::Left, false, false, false);
    app.handle_key(Key::Backspace, true, false, false);
    app.handle_key(Key::Right, true, true, false);
    assert_eq!(app.copy_selection().as_deref(), Some("猫_2"));
    app.handle_key(Key::Left, false, false, false);
    app.handle_key(Key::Delete, true, false, false);
    app.handle_key(Key::Character('a'), true, false, false);
    assert_eq!(app.copy_selection(), Some(format!("{prefix} 🙂")));
}

fn refresh_history(app: &mut Browser, rows: usize) {
    app.set_browsing_history(
        (0..rows)
            .map(|i| {
                let title = if i + 1 == rows {
                    "Current edition"
                } else {
                    "More items"
                };
                HistoryEntry::new(
                    &format!("https://example.test/item{i}"),
                    title,
                    (rows - i) as u64,
                    1,
                )
                .unwrap()
            })
            .collect(),
    );
}

#[test]
fn find_uses_the_replacement_document_even_if_the_first_paint_is_late() {
    for paint in [true, false] {
        let mut app = history(100);
        refresh_history(&mut app, 1);
        if paint {
            app.paint();
        }
        app.handle_key(Key::Character('f'), true, false, false);
        app.type_text("current");
        app.paint();
        assert_eq!(app.find_match_count(), (1, 1), "paint before input {paint}");
        app.paint();
        assert_eq!(app.find_match_count(), (1, 1));
    }
}

#[test]
fn a_search_for_replaced_page_text_has_no_stale_highlights() {
    let mut app = history(100);
    refresh_history(&mut app, 1);
    app.handle_key(Key::Character('f'), true, false, false);
    app.type_text("café");
    app.paint();
    assert_eq!(app.find_match_count(), (0, 0));
}

#[test]
fn selecting_all_after_document_replacement_never_copies_the_previous_page() {
    for paint in [true, false] {
        let mut app = history(100);
        refresh_history(&mut app, 1);
        if paint {
            app.paint();
        }
        app.handle_key(Key::Character('a'), true, false, false);
        let text = app.copy_selection().unwrap();
        assert!(
            text.contains("Current edition") && !text.contains("préCAFÉpost"),
            "paint before input {paint} copied {text}"
        );
    }
}

#[test]
fn delayed_paint_finds_a_match_below_the_first_viewport() {
    let mut expected = None;
    for paint in [true, false] {
        let mut app = history(100);
        refresh_history(&mut app, 28);
        if paint {
            app.paint();
        }
        app.handle_key(Key::Character('f'), true, false, false);
        app.type_text("current");
        let frame = app.paint();
        assert_eq!(app.find_match_count(), (1, 1), "paint before input {paint}");
        assert!(app.scroll_position() > 0);
        if let Some(pixels) = expected {
            assert!(frame.pixels == pixels);
        }
        expected = Some(frame.pixels);
    }
}

#[test]
fn stepping_find_uses_a_page_replaced_after_typing() {
    let mut app = history(100);
    app.handle_key(Key::Character('f'), true, false, false);
    app.type_text("café");
    assert_eq!(app.find_match_count(), (1, 2));
    refresh_history(&mut app, 1);
    app.handle_key(Key::FindNext, false, false, false);
    assert_eq!(app.find_match_count(), (0, 0));
    app.paint();
    assert_eq!(app.find_match_count(), (0, 0));
}

#[test]
fn selecting_all_on_blank_cannot_select_the_previous_page() {
    let mut app = history(100);
    app.navigate("about:blank".into(), None, true);
    app.handle_key(Key::Character('a'), true, false, false);
    assert_eq!(app.selected_page_text(), None);
    assert_eq!(app.copy_selection(), None);
}

#[test]
fn fresh_pointer_selection_ignores_a_stale_frame() {
    let mut app = history(100);
    app.navigate("about:blank".into(), None, true);
    for _ in 0..2 {
        app.pointer_down(58, 176);
        app.pointer_up(58, 176);
    }
    assert_eq!(app.selected_page_text(), None);
}

#[test]
fn find_after_zoom_uses_the_new_text_positions() {
    let mut expected = None;
    for paint in [true, false] {
        let mut app = history(100);
        refresh_history(&mut app, 28);
        app.paint();
        app.set_page_zoom_percent(150);
        if paint {
            app.paint();
        }
        app.handle_key(Key::Character('f'), true, false, false);
        app.type_text("current");
        let frame = app.paint();
        assert_eq!(app.find_match_count(), (1, 1));
        let scroll = app.scroll_position();
        assert!(scroll > 0);
        if let Some((pos, pixels)) = expected {
            assert_eq!(scroll, pos);
            assert!(frame.pixels == pixels);
        }
        expected = Some((scroll, frame.pixels));
    }
}
