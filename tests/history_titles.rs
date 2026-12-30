use mg_chassis::history::{HistoryChange, HistoryEntry, apply_in_memory};

fn visit(list: &mut Vec<HistoryEntry>, url: &str, title: &str, timestamp_secs: u64) {
    apply_in_memory(
        list,
        &HistoryChange::Record {
            url: url.to_owned(),
            title: title.to_owned(),
            timestamp_secs,
        },
    );
}

#[test]
fn a_repeat_visit_keeps_the_last_useful_title_after_cleaning() {
    let mut list = vec![];
    visit(&mut list, "HTTPS://EXAMPLE.ORG", "Morning daily", 7);
    for (i, title) in [
        "",
        "  ",
        "\r\n",
        "\u{0007}\u{001f}",
        "\t\u{80} \u{2003}",
        &format!("{}past the cutoff", " ".repeat(128)),
    ]
    .iter()
    .enumerate()
    {
        visit(&mut list, "https://example.org/", title, 1);
        assert_eq!(list.len(), 1);
        let entry = &list[0];
        assert_eq!(entry.title, "Morning daily", "revisit {i}");
        assert_eq!(entry.visits, i as u32 + 2);
        assert_eq!(entry.timestamp_secs, 7);
    }
    visit(
        &mut list,
        "https://example.org/",
        " Evening\u{0001} daily ",
        10,
    );
    assert_eq!(list[0].title, " Evening daily ");
    assert_eq!(list[0].timestamp_secs, 10);
    visit(
        &mut list,
        "https://example.org/",
        "https://example.org/",
        11,
    );
    assert_eq!(list[0].title, "https://example.org/");
}

#[test]
fn first_visit_uses_the_canonical_address_and_revisits_keep_order_and_counts() {
    let mut list = vec![];
    let first = "https://example.org/";
    visit(&mut list, "https://EXAMPLE.org", "\u{0007}\u{009f}", 8);
    assert_eq!(list[0].title, first);
    list[0].visits = u32::MAX;
    visit(&mut list, "https://example.com", "Second", 10);
    let before = list.clone();
    visit(&mut list, "about:blank", "internal", 14);
    assert_eq!(list, before);
    let name = "🦀".repeat(128);
    visit(&mut list, first, &format!("{name}extra"), 12);
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].title, name);
    assert_eq!(list[0].visits, u32::MAX);
    assert_eq!(list[0].timestamp_secs, 12);
    assert_eq!(list[1], before[0]);
}

#[test]
fn revisiting_the_oldest_at_capacity_only_evicts_on_the_next_new_visit() {
    use mg_chassis::history::MAX_HISTORY;
    let mut list = Vec::new();
    let first = "https://example.test/0";
    for i in 0..MAX_HISTORY {
        visit(
            &mut list,
            &format!("https://example.test/{i}"),
            "Title",
            i as u64,
        );
    }
    let before = list.clone();
    let at_capacity = MAX_HISTORY as u64;
    visit(&mut list, first, "", at_capacity);
    assert_eq!(
        list[0],
        HistoryEntry::new(first, "Title", at_capacity, 2).unwrap()
    );
    assert_eq!(list[1..], before[..MAX_HISTORY - 1]);

    visit(
        &mut list,
        "https://example.test/next",
        "Later",
        at_capacity + 1,
    );
    assert_eq!(list[0].title, "Later");
    assert_eq!(list[1].url, first);
    assert_eq!(list[2..], before[..MAX_HISTORY - 2]);
}
