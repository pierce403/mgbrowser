//! Observe the parsed form and generated URLs without submitting to a live provider.
use mg_browser::platform::load_fonts;
use mg_chassis::{
    Browser,
    omnibox::{
        OmniboxResolution, SearchEngine, SuggestionKind, build_suggestions, resolve_omnibox_input,
    },
    scripts::DisabledScripts,
};
use mg_sparkle::document::Item;
use std::sync::Arc;

const ENGINES: [(SearchEngine, &str, &str); 3] = [
    (
        SearchEngine::DuckDuckGo,
        "https://html.duckduckgo.com/html/",
        "q",
    ),
    (SearchEngine::Google, "https://www.google.com/search", "q"),
    (
        SearchEngine::Wikipedia,
        "https://en.wikipedia.org/w/index.php",
        "search",
    ),
];

fn check_form(app: &Browser, engine: SearchEngine, action: &str, field: &str) {
    assert_eq!(app.page_url(), "chrome://newtab");
    let doc = app.document();
    assert_eq!(doc.forms.len(), 1);
    assert_eq!(doc.forms[0].action, action);
    assert_eq!(doc.forms[0].method, "get");
    assert!(doc.forms[0].fields.is_empty());
    let fields = doc
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Input {
                form: Some(0),
                name,
                ..
            } => Some(name.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(fields, [field]);
    assert!(
        doc.items
            .iter()
            .any(|item| matches!(item, Item::Text { text, .. } if text.contains(engine.label())))
    );
}

#[test]
fn new_tab_uses_the_selected_action_and_field() {
    let mut app = Browser::new(load_fonts().unwrap(), Arc::new(DisabledScripts));
    for (engine, action, field) in ENGINES {
        app.set_search_engine(engine);
        app.navigate("chrome://newtab".into(), None, true);
        check_form(&app, engine, action, field);
    }
}

#[test]
fn a_change_updates_the_already_open_new_tab() {
    let mut app = Browser::new(load_fonts().unwrap(), Arc::new(DisabledScripts));
    app.navigate("about:newtab".into(), None, true);
    for (engine, action, field) in ENGINES.into_iter().cycle().take(4) {
        app.set_search_engine(engine);
        check_form(&app, engine, action, field);
        assert!(app.take_search_engine_change().is_none());
    }
}

#[test]
fn typed_provider_urls_stay_addresses_even_under_a_different_provider() {
    for (provider, action, field) in ENGINES {
        let url = format!("{action}?{field}=a+test");
        for (engine, ..) in ENGINES {
            let items = build_suggestions(&url, engine, &[], &[]);
            assert_eq!(items.len(), 1);
            assert_eq!(
                items[0].kind,
                SuggestionKind::Navigate,
                "{provider:?} under {engine:?}"
            );
            assert_eq!(items[0].target, url);
            assert_eq!(items[0].label, url);
        }
    }
}

#[test]
fn actual_queries_keep_the_omnibox_encoding_and_search_label() {
    let q = "  Rust & café + 2?  ";
    for (engine, action, field) in ENGINES {
        let url = format!("{action}?{field}=Rust+%26+caf%C3%A9+%2B+2%3F");
        assert_eq!(engine.search_url(q), url);
        assert_eq!(
            resolve_omnibox_input(q, engine),
            Some(OmniboxResolution::Url(url.clone()))
        );
        let items = build_suggestions(q, engine, &[], &[]);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].kind, SuggestionKind::Search);
        assert_eq!(items[0].target, url);
        assert_eq!(
            items[0].label,
            format!("Search {} for \"{}\"", engine.label(), q.trim())
        );
    }
}

#[test]
fn changing_engine_updates_an_open_list_and_keeps_the_selected_destination() {
    use mg_chassis::{Key, bookmarks::Bookmark};
    let prepare = |engine, steps| {
        let mut app = Browser::new(load_fonts().unwrap(), Arc::new(DisabledScripts));
        app.resize(900, 600);
        app.set_search_engine(engine);
        app.set_bookmarks(vec![
            Bookmark::new("https://example.org/", "cranes").unwrap(),
        ]);
        app.handle_key(Key::Character('l'), true, false, false);
        app.type_text("cranes");
        for _ in 0..steps {
            app.handle_key(Key::Down, false, false, false);
        }
        app
    };
    // Compare the two suggestion rows with typing the same query under the new engine.
    let rows = |app: &mut Browser| app.paint().pixels[54 * 900..114 * 900].to_vec();
    for steps in [1, 2] {
        let mut live = prepare(SearchEngine::DuckDuckGo, steps);
        let previous = rows(&mut live);
        let expected = rows(&mut prepare(SearchEngine::Wikipedia, steps));
        assert!(previous != expected);
        live.set_search_engine(SearchEngine::Wikipedia);
        assert!(rows(&mut live) == expected, "selection {steps}");
    }
}
