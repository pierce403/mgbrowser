//! Measure the actual built-in pages with platform fonts and Sparkle hit testing.
use mg_browser::platform::load_fonts;
use mg_chassis::{
    Browser, Key,
    bookmarks::Bookmark,
    history::HistoryEntry,
    omnibox::{InternalPage, SearchEngine, render_internal_html},
    scripts::DisabledScripts,
};
use mg_sparkle::{
    document::parse,
    paint::Fonts,
    render::{Action, Controls, Frame, TextRun, Viewport, render_scaled},
};
use std::sync::Arc;

fn layout(
    fonts: &mut Fonts,
    page: InternalPage,
    url: &str,
    title: &str,
    visits: u32,
    width: u32,
    scale: f32,
) -> Frame {
    let body = render_internal_html(
        page,
        &[],
        &[Bookmark::new(url, title).unwrap()],
        &[HistoryEntry::new(url, title, 0, visits).unwrap()],
        &[],
        SearchEngine::default(),
        "System",
        100,
        false,
    );
    render_scaled(
        &parse(&body, page.canonical_url()),
        fonts,
        Viewport {
            width,
            height: 800,
            scroll: 0,
        },
        &Controls::default(),
        scale,
    )
}

// A 36px margin surrounds each card, with a 1px border and 16px of padding.
// A run at 2x can round one logical pixel into the padding.
fn fits(x: i32, width: u32, viewport: u32) -> bool {
    x >= 53 && x + width as i32 <= viewport as i32 - 52
}

fn check_line(frame: &Frame, run: &TextRun, width: u32, url: Option<&str>) {
    let y = run.y + run.height as i32 / 2;
    for x in [run.x + 1, width as i32 - 56, width as i32 - 46] {
        let hit = frame
            .hits
            .iter()
            .find(|h| x >= h.x && x < h.x + h.w as i32 && y >= h.y && y < h.y + h.h as i32);
        let actual = hit.map(|h| match &h.action {
            Action::Link { href, .. } => href.as_str(),
            other => panic!("unexpected action {other:?} on {run:?}"),
        });
        assert_eq!(
            actual,
            url.filter(|_| x < width as i32 - 53),
            "{width} {run:?} at ({x},{y})"
        );
    }
    // The logical run remains intact for Find and Copy. Only paint and
    // hit testing are clipped. Inspect the physical pixels inside the padding.
    let canvas = &frame.canvas;
    let scale = canvas.width / width;
    let start = ((width - 51) * scale) as usize;
    let end = ((width - 39) * scale) as usize;
    for row in canvas
        .pixels
        .chunks_exact(canvas.width as usize)
        .skip(run.y as usize * scale as usize)
        .take((run.height * scale) as usize)
    {
        assert!(
            row[start..end].iter().all(|&p| p & 0xffffff == 0xffffff),
            "{width} {run:?}"
        );
    }
}

#[test]
fn saved_links_fit_the_card_at_both_scales_and_keep_their_destinations() {
    let url = format!("https://example.test/{}?q=m&x=2", "WWW-2026/".repeat(40));
    let mut fonts = load_fonts().unwrap();
    for page in [
        InternalPage::History,
        InternalPage::Bookmarks,
        InternalPage::NewTab,
    ] {
        for (width, scale) in [(360, 1.0), (640, 2.0), (1100, 1.0)] {
            let frame = layout(&mut fonts, page, &url, "", 37, width, scale);
            let lines = frame
                .text_runs
                .iter()
                .filter(|r| r.text.contains("example.test"))
                .collect::<Vec<_>>();
            let n = if page == InternalPage::NewTab { 2 } else { 1 };
            assert_eq!(lines.len(), 2 * n, "{page:?} {width} {lines:?}");
            for h in &frame.hits {
                if matches!(&h.action, Action::Link { href, .. } if href == &url) {
                    assert!(fits(h.x, h.w, width), "{page:?} {width} {h:?}");
                }
            }
            for card in lines.chunks_exact(2) {
                assert!(card[0].text.contains(&url[..128]), "{:?}", card[0]);
                assert!(card[1].text.contains(&url), "{:?}", card[1]);
                check_line(&frame, card[0], width, Some(&url));
                check_line(&frame, card[1], width, None);
            }
            if page != InternalPage::Bookmarks {
                let words = frame
                    .text_runs
                    .iter()
                    .map(|r| r.text.as_str())
                    .collect::<Vec<_>>()
                    .join(" ");
                assert!(words.contains("37 visits"), "{page:?} {width} {words}");
            }
        }
    }
}

#[test]
fn short_labels_and_addresses_stay_readable() {
    let url = "https://example.test/a?x=1&y=2";
    let frame = layout(
        &mut load_fonts().unwrap(),
        InternalPage::History,
        url,
        "A <news> & café",
        1,
        700,
        1.,
    );
    let words = frame
        .text_runs
        .iter()
        .map(|r| r.text.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    assert!(words.contains("A <news> & café"), "{words}");
    assert!(
        words.contains(url)
            && words.contains("1 visit")
            && !words.contains("1 visits")
            && !words.contains('…'),
        "{words}"
    );
    assert!(
        frame
            .hits
            .iter()
            .any(|h| matches!(&h.action, Action::Link { href, .. } if href == url))
    );
}

#[test]
fn clipped_history_text_is_still_searchable_and_copyable() {
    let mut app = Browser::new(load_fonts().unwrap(), Arc::new(DisabledScripts));
    app.resize(360, 690);
    let title = format!("{}headline", "Ω".repeat(116));
    let url = format!("https://example.test/{}article", "long/".repeat(42));
    app.set_browsing_history(vec![HistoryEntry::new(&url, &title, 0, 1).unwrap()]);
    app.navigate("chrome://history".into(), None, true);
    app.paint();
    app.handle_key(Key::Character('a'), true, false, false);
    let copied = app.copy_selection().unwrap();
    assert!(copied.contains(&title) && copied.contains(&url), "{copied}");
    for needle in ["article", "headline"] {
        app.handle_key(Key::Character('f'), true, false, false);
        app.type_text(needle);
        assert_eq!(app.find_match_count(), (1, 1), "{needle}");
        app.handle_key(Key::Escape, false, false, false);
    }
}
