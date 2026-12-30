//! Every pending save must complete against the row that requested it.
use mg_chassis::{
    Browser, Key,
    downloads::{DownloadState, MAX_DOWNLOAD_HISTORY},
    net::Session,
    scripts::DisabledScripts,
};
use mg_sparkle::paint::Fonts;
use std::sync::Arc;

fn tab(session: &Session) -> Browser {
    let path = std::env::var("MGBROWSER_FONT")
        .unwrap_or_else(|_| "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf".into());
    let fonts = Fonts::from_bytes(std::fs::read(path).unwrap()).unwrap();
    let mut app = Browser::new_with_session(fonts, Arc::new(DisabledScripts), session.clone());
    app.navigate("chrome://downloads".into(), None, false);
    app
}

fn save(app: &mut Browser) -> u64 {
    app.handle_key(Key::Character('s'), true, false, false);
    let pending = app.take_pending_downloads();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].url, "chrome://downloads");
    assert_eq!(pending[0].id, app.downloads().last().unwrap().id);
    pending[0].id
}

#[test]
fn saving_in_a_new_tab_keeps_the_first_tabs_file_and_path() {
    let session = Session::new();
    let mut first = tab(&session);
    let id = save(&mut first);
    first.complete_download(id, Ok("first.html".into()));

    let mut next = tab(&session);
    next.set_downloads(first.downloads().to_vec());
    let other = save(&mut next);
    next.complete_download(other, Ok("second.html".into()));
    let entries = next.downloads();
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0], first.downloads()[0]);
    assert_ne!(other, id);
    assert_eq!(entries[1].state, DownloadState::Completed);
    assert_eq!(entries[1].saved_path.as_deref(), Some("second.html"));
}

#[test]
fn two_tabs_can_start_saves_before_either_completion_arrives() {
    let session = Session::new();
    let mut a = tab(&session);
    let mut b = tab(&session);
    let first = save(&mut a);
    let second = save(&mut b);
    assert_ne!(first, second);

    b.complete_download(second, Err("fixture failure".into()));
    a.merge_download(b.downloads()[0].clone());
    assert_eq!(a.downloads().len(), 2);
    assert_eq!(a.downloads()[0].state, DownloadState::InProgress);
    a.complete_download(first, Ok("one.html".into()));
    b.merge_download(a.downloads()[0].clone());
    assert_eq!(b.downloads(), a.downloads());
    b.merge_download(a.downloads()[1].clone());
    assert_eq!(b.downloads(), a.downloads());
    assert_eq!(a.downloads()[0].state, DownloadState::Completed);
    assert_eq!(a.downloads()[1].state, DownloadState::Failed);
    assert_eq!(a.downloads()[1].error.as_deref(), Some("fixture failure"));
}

#[test]
fn imported_rows_do_not_conflict_with_a_fresh_sessions_first_save() {
    let mut app = tab(&Session::new());
    let mut source = tab(&Session::new());
    let id = save(&mut source);
    source.complete_download(id, Ok("existing.html".into()));
    let saved = source.downloads()[0].clone();
    let entries: Vec<_> = (1..=MAX_DOWNLOAD_HISTORY)
        .map(|i| {
            let mut entry = saved.clone();
            entry.id = if i == 1 { u64::MAX } else { (i - 1) as u64 };
            entry
        })
        .collect();
    app.set_downloads(entries.clone());
    let current = save(&mut app);
    assert_ne!(current, 0);
    assert!(entries.iter().all(|entry| entry.id != current));
    app.complete_download(current, Ok("new.html".into()));
    assert_eq!(app.downloads().len(), MAX_DOWNLOAD_HISTORY);
    assert_eq!(&app.downloads()[..MAX_DOWNLOAD_HISTORY - 1], &entries[1..]);
    assert_eq!(
        app.downloads().last().unwrap().saved_path.as_deref(),
        Some("new.html")
    );
}

#[test]
fn the_download_history_cap_counts_unique_rows_in_request_order() {
    let mut app = tab(&Session::new());
    let id = save(&mut app);
    app.complete_download(id, Ok("earlier.html".into()));
    let mut entry = app.downloads()[0].clone();
    let last = MAX_DOWNLOAD_HISTORY as u64 + 2;
    for i in (1..=last).rev() {
        entry.id = i;
        app.merge_download(entry.clone());
    }
    let kept: Vec<_> = app.downloads().iter().map(|entry| entry.id).collect();
    assert_eq!(kept, (3..=last).collect::<Vec<_>>());
}

#[test]
fn a_full_save_queue_does_not_discard_a_pending_row_or_claim_another_save() {
    let mut app = tab(&Session::new());
    app.navigate("chrome://version".into(), None, false);
    for _ in 0..MAX_DOWNLOAD_HISTORY {
        app.handle_key(Key::Character('s'), true, false, false);
    }
    let full = app.downloads().to_vec();
    assert_eq!(full.len(), MAX_DOWNLOAD_HISTORY);
    app.handle_key(Key::Character('s'), true, false, false);
    assert_eq!(app.downloads()[0].id, full[0].id);
    assert_eq!(app.downloads(), full);
    assert!(app.status().contains("queue is full"));
    let pending = app.take_pending_downloads();
    assert_eq!(pending.len(), MAX_DOWNLOAD_HISTORY);
    // The host took the files, but has not acknowledged any writes yet.
    app.handle_key(Key::Character('s'), true, false, false);
    assert_eq!(app.downloads()[0].id, full[0].id);
    assert_eq!(app.downloads(), full);
    assert!(app.take_pending_downloads().is_empty());
    for (request, row) in pending.iter().zip(full) {
        assert_eq!(request.id, row.id);
        app.complete_download(row.id, Ok("saved.html".into()));
    }
    assert!(
        app.downloads()
            .iter()
            .all(|d| d.state == DownloadState::Completed)
    );
    app.handle_key(Key::Character('s'), true, false, false);
    assert_eq!(app.take_pending_downloads().len(), 1);
}

#[test]
fn completed_and_failed_results_are_shared_once_and_imports_do_not_echo() {
    let session = Session::new();
    let mut first = tab(&session);
    let mut second = tab(&session);
    let a = save(&mut first);
    let b = save(&mut first);
    assert!(first.take_download_results().is_empty());
    first.complete_download(b, Err("disk full".into()));
    first.complete_download(a, Ok("a.html".into()));
    let finished = first.take_download_results();
    assert_eq!(finished, first.downloads());
    assert_eq!(finished[1].error.as_deref(), Some("disk full"));
    for entry in finished {
        second.merge_download(entry);
    }
    assert_eq!(first.downloads(), second.downloads());
    assert!(first.take_download_results().is_empty());
    assert!(second.take_download_results().is_empty());
    let id = save(&mut first);
    first.complete_download(id, Err("cleared".into()));
    first.set_downloads(vec![]);
    assert!(first.take_download_results().is_empty());
}

#[test]
fn a_pending_link_has_a_reserved_slot_and_reports_failure_to_other_tabs() {
    use std::{
        io::{BufRead, BufReader, ErrorKind, Write},
        net::TcpListener,
        thread,
        time::{Duration, Instant},
    };

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/", listener.local_addr().unwrap());
    listener.set_nonblocking(true).unwrap();
    let mut app = tab(&Session::new());
    app.resize(800, 600);
    let deadline = Instant::now() + Duration::from_secs(10);
    let wait = || {
        assert!(Instant::now() < deadline, "download fixture deadline");
        thread::sleep(Duration::from_millis(5));
    };
    let respond = |path: &str, status: &str, body: &str| {
        let mut stream = loop {
            match listener.accept() {
                Ok((stream, _)) => break stream,
                Err(e) if e.kind() == ErrorKind::WouldBlock => wait(),
                Err(e) => panic!("{e}"),
            }
        };
        stream
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let mut input = BufReader::new(&stream);
        let mut line = String::new();
        input.read_line(&mut line).unwrap();
        assert!(line.starts_with(&format!("GET {path} ")));
        loop {
            line.clear();
            assert_ne!(input.read_line(&mut line).unwrap(), 0);
            if line == "\r\n" {
                break;
            }
        }
        write!(
            stream,
            "HTTP/1.1 {status}\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        ).unwrap();
    };

    app.navigate(url.clone(), None, true);
    respond(
        "/",
        "200 OK",
        "<!doctype html><style>body{margin:0}a{display:block;width:260px;height:80px}</style><a href=/missing download=report.txt>Download</a>",
    );
    while app.is_loading() {
        app.poll();
        wait();
    }
    app.paint();
    app.pointer_down(30, 91);
    app.pointer_up(30, 91);
    assert_eq!(app.downloads().len(), 1);
    assert_eq!(app.downloads()[0].state, DownloadState::InProgress);
    assert!(app.take_download_results().is_empty());
    let active_id = app.downloads()[0].id;
    for _ in 1..MAX_DOWNLOAD_HISTORY {
        app.handle_key(Key::Character('s'), true, false, false);
    }
    app.handle_key(Key::Character('s'), true, false, false);
    assert_eq!(app.downloads()[0].id, active_id);
    assert!(app.status().contains("queue is full"));
    assert_eq!(app.take_pending_downloads().len(), MAX_DOWNLOAD_HISTORY - 1);
    respond("/missing", "404 Not Found", "not here");
    while app.downloads()[0].state == DownloadState::InProgress {
        app.poll();
        wait();
    }
    let rows = app.take_download_results();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].state, DownloadState::Failed);
    assert_eq!(rows[0].error.as_deref(), Some("HTTP 404"));
    assert_eq!(rows[0].filename, "report.txt");
    assert!(app.take_pending_downloads().is_empty());
    assert!(app.take_download_results().is_empty());
    assert_eq!(app.page_url(), url);
}

#[test]
fn later_saves_cannot_evict_an_outstanding_request_at_the_history_limit() {
    let session = Session::new();
    let mut app = tab(&session);
    let mut other = tab(&session);
    let slow = save(&mut app);
    for _ in 0..MAX_DOWNLOAD_HISTORY {
        let id = save(&mut other);
        other.complete_download(id, Ok("quick.html".into()));
        app.merge_download(other.downloads().last().unwrap().clone());
    }
    assert_eq!(app.downloads().len(), MAX_DOWNLOAD_HISTORY);
    assert_eq!(app.downloads()[0].id, slow);
    let next = save(&mut app);
    assert_eq!(app.downloads().len(), MAX_DOWNLOAD_HISTORY);
    assert_eq!(app.downloads()[0].id, slow);
    app.complete_download(next, Ok("next.html".into()));
    app.complete_download(slow, Ok("slow.html".into()));
    let results = app.take_download_results();
    assert_eq!(results.len(), 2);
    assert_eq!(results[0].saved_path.as_deref(), Some("slow.html"));
    assert_eq!(results[1].saved_path.as_deref(), Some("next.html"));
}

#[test]
fn clearing_downloads_retains_files_awaiting_a_write() {
    let mut app = tab(&Session::new());
    let saved = save(&mut app);
    app.complete_download(saved, Ok("done.html".into()));
    let err = save(&mut app);
    app.complete_download(err, Err("fixture failure".into()));
    let pending = save(&mut app);
    app.handle_key(Key::Character('j'), true, false, false);
    app.handle_key(Key::Enter, false, false, false);
    assert_eq!(app.downloads().len(), 1);
    assert_eq!(app.downloads()[0].id, pending);
    assert!(app.take_download_results().is_empty());
    // Ctrl+S must not reach the page behind the still-open dialog.
    app.handle_key(Key::Character('s'), true, false, false);
    assert!(app.take_pending_downloads().is_empty());
    app.complete_download(pending, Ok("later.html".into()));
    let result = app.take_download_results();
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].saved_path.as_deref(), Some("later.html"));
}

#[test]
fn clear_requests_reach_other_tabs_once_and_keep_pending_writes() {
    let session = Session::new();
    let mut one = tab(&session);
    let mut two = tab(&session);
    let first = save(&mut one);
    one.complete_download(first, Err("missing".into()));
    two.merge_download(one.downloads()[0].clone());
    let pending = save(&mut two);
    assert!(!one.download_clear_requested());
    one.handle_key(Key::Character('j'), true, false, false);
    one.handle_key(Key::Enter, false, false, false);
    assert!(one.download_clear_requested());
    assert!(one.downloads().is_empty());
    for app in [&mut one, &mut two] {
        app.clear_finished_downloads();
        assert!(!app.download_clear_requested());
        assert!(app.take_download_results().is_empty());
    }
    assert_eq!(two.downloads().len(), 1);
    assert_eq!(two.downloads()[0].id, pending);

    // With only an active transfer left, the only button is Close.
    two.handle_key(Key::Character('j'), true, false, false);
    two.handle_key(Key::Enter, false, false, false);
    assert!(!two.download_clear_requested());
    two.complete_download(pending, Ok("pending.html".into()));
    one.merge_download(two.take_download_results().pop().unwrap());
    assert_eq!(one.downloads(), two.downloads());
}

#[test]
fn completion_does_not_turn_close_into_clear() {
    for repaint in [false, true] {
        let mut app = tab(&Session::new());
        let pending = save(&mut app);
        app.handle_key(Key::Character('j'), true, false, false);
        app.paint(); // Only Close is available.
        app.complete_download(pending, Ok("done.html".into()));
        if repaint {
            app.paint();
        }
        app.handle_key(Key::Enter, false, false, false);
        assert_eq!(app.downloads().len(), 1);
        assert!(!app.download_clear_requested());
    }
}

fn response_page(mime: &str, body: &[u8]) -> Browser {
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::time::{Duration, Instant};

    let mut app = tab(&Session::new());
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    server.set_nonblocking(true).unwrap();
    let url = format!("http://{}/page.html", server.local_addr().unwrap());
    app.navigate(url.clone(), None, true);
    let timeout = Duration::from_secs(5);
    let deadline = Instant::now() + timeout;
    let mut stream = loop {
        match server.accept() {
            Ok((s, _)) => break s,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock && Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(5))
            }
            Err(e) => panic!("missing page request: {e}"),
        }
    };
    stream.set_nonblocking(false).unwrap();
    stream.set_read_timeout(Some(timeout)).unwrap();
    stream.set_write_timeout(Some(timeout)).unwrap();
    let mut reader = BufReader::new(&stream);
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    assert!(line.starts_with("GET /page.html "));
    loop {
        line.clear();
        assert_ne!(reader.read_line(&mut line).unwrap(), 0);
        if line == "\r\n" {
            break;
        }
    }
    write!(&stream,"HTTP/1.1 200 OK\r\nContent-Type: {mime}; charset=UTF-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",body.len()).unwrap();
    stream.write_all(body).unwrap();
    drop(stream);
    while app.is_loading() && Instant::now() < deadline {
        app.poll();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(
        !app.is_loading() && app.last_load_succeeded(),
        "{}",
        app.status()
    );
    assert_eq!(app.page_url(), url);
    app
}

fn saved_body(app: &mut Browser) -> Vec<u8> {
    app.handle_key(Key::Character('s'), true, false, false);
    let mut pending = app.take_pending_downloads();
    assert_eq!(pending.len(), 1, "{}", app.status());
    let file = pending.pop().unwrap();
    assert_eq!(file.url, app.page_url());
    assert_eq!(file.body.len(), app.downloads().last().unwrap().bytes);
    file.body
}

#[test]
fn save_page_writes_the_complete_decoded_html_across_the_preview_limit() {
    let cap = 256 * 1024;
    for size in [0, cap, cap + 1, 1024 * 1024] {
        let body = if size == 0 {
            String::new()
        } else {
            format!("<!--{}--><p>end</p>", "x".repeat(size - 17))
        };
        assert_eq!(body.len(), size);
        let mut app = response_page("text/html", body.as_bytes());
        let saved = saved_body(&mut app);
        assert_eq!(saved.len(), size);
        assert!(saved == body.as_bytes());
    }
}

#[test]
fn save_page_keeps_the_character_split_by_the_preview_boundary() {
    let body = format!("<!--{}🍎--><p>end</p>", "x".repeat(256 * 1024 - 5));
    let mut app = response_page("text/html", body.as_bytes());
    let saved = saved_body(&mut app);
    assert_eq!(saved.len(), body.len());
    assert!(saved == body.as_bytes());
}

#[test]
fn save_page_reports_unavailable_source_without_enqueuing_partial_files() {
    let body = format!("<!--{}-->", "x".repeat(1024 * 1024));
    for mime in ["text/html", "text/plain"] {
        let mut app = response_page(mime, body.as_bytes());
        app.handle_key(Key::Character('s'), true, false, false);
        assert!(app.take_pending_downloads().is_empty(), "{mime}");
        assert!(app.downloads().is_empty());
        assert!(app.status().contains("complete source"), "{}", app.status());
        assert_eq!(app.take_download_warning(), Some(app.status()));
        assert!(app.take_download_warning().is_none());
    }
    let mut app = response_page("text/plain", b"plain source");
    assert_eq!(saved_body(&mut app), b"plain source");
}

#[test]
fn save_page_uses_the_current_internal_document_after_clear() {
    let mut app = tab(&Session::new());
    let previous = save(&mut app);
    app.complete_download(previous, Ok("earlier.html".into()));
    app.navigate("chrome://downloads".into(), None, false);
    app.clear_finished_downloads();
    let html = String::from_utf8(saved_body(&mut app)).unwrap();
    assert!(html.contains("Downloads (0)"));
    assert!(!html.contains("earlier.html"));
}

#[test]
fn save_page_tracks_refreshes_beyond_the_inspector_preview() {
    use mg_chassis::history::HistoryEntry;

    let entries = |last: &str| {
        (0..48)
            .map(|i| {
                let url = format!("https://example.test/{i}/{}", "a".repeat(3200));
                let title = if i == 47 { last } else { "Example" };
                HistoryEntry::new(&url, title, 0, 1).unwrap()
            })
            .collect()
    };
    let mut app = tab(&Session::new());
    app.set_browsing_history(entries("before"));
    app.navigate("chrome://history".into(), None, false);
    app.set_browsing_history(entries("latest"));
    let html = String::from_utf8(saved_body(&mut app)).unwrap();
    assert!(html.len() > 256 * 1024);
    assert!(html.contains(">latest</a>"));
    assert!(!html.contains(">before</a>"));
    assert!(html.ends_with("</body>"));
}
