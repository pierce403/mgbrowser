//! Address suggestions and direct submission should resolve the same built-in pages.
use mg_chassis::{
    bookmarks::Bookmark,
    history::HistoryEntry,
    omnibox::{
        InternalPage, OmniboxResolution, SearchEngine, SuggestionKind, build_suggestions,
        resolve_omnibox_input,
    },
};

fn choices(input: &str) -> Vec<String> {
    build_suggestions(input, SearchEngine::Wikipedia, &[], &[])
        .into_iter()
        .filter_map(|row| (row.kind == SuggestionKind::Internal).then_some(row.target))
        .collect()
}

#[test]
fn partial_aliases_offer_the_canonical_destinations() {
    for (prefix, page) in [
        ("  AbOuT:h ", "history"),
        ("mg://SE", "settings"),
        ("about:a", "version"),
        ("chrome://abo", "version"),
        ("mg://v", "version"),
        ("about:n", "newtab"),
        ("mg://b", "bookmarks"),
        ("about:d", "downloads"),
    ] {
        assert_eq!(choices(prefix), [format!("chrome://{page}")], "{prefix}");
    }
    assert_eq!(choices("about:b"), ["chrome://bookmarks", "about:blank"]);
    assert_eq!(choices("about:bl"), ["about:blank"]);
}

#[test]
fn prefixes_keep_the_default_action_and_the_six_row_limit() {
    for prefix in ["chrome", "mg:", "mg://", "about:"] {
        let rows = build_suggestions(prefix, SearchEngine::Google, &[], &[]);
        assert_eq!(rows.len(), 6, "{prefix}");
        let action = resolve_omnibox_input(prefix, SearchEngine::Google).unwrap();
        assert_eq!(action, OmniboxResolution::Url(rows[0].target.clone()));
        assert_eq!(
            choices(prefix),
            [
                "chrome://newtab",
                "chrome://history",
                "chrome://bookmarks",
                "chrome://downloads",
                "chrome://settings"
            ]
        );
    }
}

#[test]
fn fully_typed_aliases_stay_unique_and_keep_their_canonical_destination() {
    for (page, name) in [
        (InternalPage::History, "history"),
        (InternalPage::NewTab, "newtab"),
        (InternalPage::Bookmarks, "bookmarks"),
        (InternalPage::Settings, "settings"),
        (InternalPage::Version, "version"),
        (InternalPage::Downloads, "downloads"),
    ] {
        let dest = format!("chrome://{name}");
        for scheme in ["chrome://", "mg://", "about:"] {
            let alias = format!("{scheme}{name}");
            assert_eq!(InternalPage::parse(&alias), Some(page));
            assert_eq!(choices(&alias), [dest.clone()]);
            assert_eq!(
                choices(&format!(" {}/// ", alias.to_uppercase())),
                [dest.clone()]
            );
        }
    }
    for alias in ["about:about", "chrome://about"] {
        assert_eq!(choices(alias), ["chrome://version"]);
    }
    assert_eq!(choices("about:blank"), ["about:blank"]);
}

#[test]
fn unrelated_text_does_not_suggest_internal_pages_or_reorder_saved_rows() {
    let bm = Bookmark::new("https://one.invalid/", "History").unwrap();
    let record = HistoryEntry::new("https://two.invalid/", "History", 100, 1).unwrap();
    for word in [
        "mg://about",
        "mg:history",
        "about://",
        "about browser",
        "https://example.test/about:h",
        "history",
        "chrome://history?x=1",
    ] {
        assert_eq!(InternalPage::parse(word), None);
        assert!(choices(word).is_empty(), "{word}");
    }
    let rows = build_suggestions("history", SearchEngine::Google, &[bm], &[record]);
    assert_eq!(
        rows.into_iter().map(|row| row.kind).collect::<Vec<_>>(),
        [
            SuggestionKind::Search,
            SuggestionKind::Bookmark,
            SuggestionKind::History
        ]
    );
}

#[test]
fn accepting_a_partial_alias_opens_the_builtin_page() {
    use mg_browser::platform::load_fonts;
    use mg_chassis::{Browser, Key, scripts::DisabledScripts};
    use std::sync::Arc;

    let mut app = Browser::new(load_fonts().unwrap(), Arc::new(DisabledScripts));
    app.resize(360, 240);
    app.handle_key(Key::Character('l'), true, false, false);
    app.type_text("mg://se");
    app.handle_key(Key::Up, false, false, false);
    assert_eq!(app.page_url(), "about:blank");
    app.handle_key(Key::Enter, false, false, false);
    assert_eq!(app.page_url(), "chrome://settings");
    assert!(!app.is_loading());
    assert!(app.browsing_history().is_empty());
}
