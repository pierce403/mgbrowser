//! Round trips between the component, host and another browser window.
use mg_chassis::{
    bookmarks::Bookmark,
    history::{HistoryChange, HistoryEntry, apply_in_memory},
};

fn long_url(n: usize) -> String {
    let base = "https://example.test/";
    format!("{base}{}", "x".repeat(n - base.len()))
}

#[test]
fn history_fallback_is_stable_across_visits_and_host_refreshes() {
    for len in [127, 128, 129, 8191] {
        let url = long_url(len);
        for title in [
            "",
            " \n\t ",
            "\u{7}\u{1f}",
            &format!("{}hidden", " ".repeat(128)),
        ] {
            let visit = HistoryChange::Record {
                url: url.clone(),
                title: title.to_owned(),
                timestamp_secs: 19,
            };
            let mut entries = vec![];
            apply_in_memory(&mut entries, &visit);
            let first = &entries[0];
            assert_eq!(first.url, url);
            let reloaded = HistoryEntry::new(&first.url, &first.title, 19, 1).unwrap();
            assert_eq!(*first, reloaded);
            assert_eq!(first.title, &url[..len.min(128)]);
            apply_in_memory(&mut entries, &visit);
            assert_eq!(entries[0].title, reloaded.title);
            assert_eq!(entries[0].visits, 2);
            assert_eq!(entries[0].url, url);
        }
    }
}

#[test]
fn bookmark_fallback_preserves_the_full_destination_and_a_stable_label() {
    for len in [127, 128, 129, 8191] {
        let url = long_url(len);
        for title in ["", "\n \t", "\u{1f}", &format!("{}hidden", " ".repeat(128))] {
            let item = Bookmark::new(&url, title).unwrap();
            assert_eq!(item.url, url);
            assert_eq!(item, Bookmark::new(&item.url, &item.title).unwrap());
            assert_eq!(item.title, &url[..len.min(128)]);
        }
    }
}

#[test]
fn real_titles_keep_unicode_and_the_fallback_uses_the_canonical_address() {
    let url = "HTTPS://EXAMPLE.TEST:443/News";
    let name = "📰".repeat(128);
    let supplied = format!("\u{7}{name} beyond");
    for (title, expected) in [
        ("\t", "https://example.test/News"),
        (&supplied, name.as_str()),
        (" A\r\nB ", " AB "),
    ] {
        assert_eq!(Bookmark::new(url, title).unwrap().title, expected);
        assert_eq!(HistoryEntry::new(url, title, 0, 0).unwrap().title, expected);
    }
    assert!(Bookmark::new(&long_url(8192), "").is_err());
    assert!(HistoryEntry::new(&long_url(8192), "", 0, 0).is_err());
}
