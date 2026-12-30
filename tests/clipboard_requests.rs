//! Overlapping X11 selection requests on an isolated virtual display.
#[path = "../src/platform/clipboard/test_display.rs"]
mod test_display;

use mg_browser::platform::clipboard::X11Clipboard;
use mg_chassis::{ClipboardUpdate, PasteRequest, PasteSource};
use std::time::{Duration, Instant};
use test_display::{ClipboardDisplay, clipboard_display};
use x11rb::{
    connection::Connection,
    protocol::{Event, xproto::SelectionNotifyEvent},
    rust_connection::RustConnection,
};

struct Transfers {
    owner: RustConnection,
    source: X11Clipboard<u8>,
    requester: RustConnection,
    sink: X11Clipboard<u8>,
    _server: ClipboardDisplay,
}

fn event<T>(conn: &RustConnection, select: impl Fn(Event) -> Option<T>) -> T {
    let until = Instant::now() + Duration::from_secs(3);
    while Instant::now() < until {
        if let Some(event) = conn.poll_for_event().unwrap().and_then(&select) {
            return event;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    panic!("X11 selection transfer timed out");
}

impl Transfers {
    fn new() -> Self {
        let (server, name) = clipboard_display();
        let client = || {
            let (conn, index) = x11rb::connect(Some(&name)).unwrap();
            let clip = X11Clipboard::new(&conn, conn.setup().roots[index].root).unwrap();
            (conn, clip)
        };
        let (owner, source) = client();
        let (requester, mut sink) = client();
        sink.apply_update(
            &requester,
            ClipboardUpdate {
                clipboard: None,
                primary: Some("local".into()),
            },
        )
        .unwrap();
        Self {
            owner,
            source,
            requester,
            sink,
            _server: server,
        }
    }

    // Receive the real notification but let each test choose when to process it.
    fn reply(&mut self, id: u8, text: &str, and_go: bool) -> SelectionNotifyEvent {
        self.source
            .apply_update(
                &self.owner,
                ClipboardUpdate {
                    clipboard: Some(text.to_string()),
                    primary: None,
                },
            )
            .unwrap();
        let request = PasteRequest {
            source: PasteSource::Clipboard,
            and_go,
        };
        assert_eq!(
            self.sink
                .request_paste(&self.requester, id, request)
                .unwrap(),
            None
        );
        let req = event(&self.owner, |e| match e {
            Event::SelectionRequest(req) => Some(req),
            _ => None,
        });
        self.source
            .handle_selection_request(&self.owner, req)
            .unwrap();
        event(&self.requester, |e| match e {
            Event::SelectionNotify(reply) => Some(reply),
            _ => None,
        })
    }

    fn deliver(&mut self, reply: SelectionNotifyEvent) -> Option<(u8, String, bool)> {
        self.sink
            .handle_selection_notify(&self.requester, reply)
            .unwrap()
    }
}

#[test]
fn old_notification_cannot_complete_a_new_paste_and_go() {
    let mut transfers = Transfers::new();
    let first = transfers.reply(5, "first", false);
    let second = transfers.reply(7, "second", true);
    assert_eq!(transfers.deliver(first), None);
    assert_eq!(transfers.deliver(second), Some((7, "second".into(), true)));
    assert_eq!(transfers.deliver(second), None);
}

#[test]
fn local_primary_paste_supersedes_an_external_clipboard_reply() {
    let mut transfers = Transfers::new();
    let old = transfers.reply(4, "external", false);
    let req = PasteRequest {
        source: PasteSource::Primary,
        and_go: false,
    };
    assert_eq!(
        transfers
            .sink
            .request_paste(&transfers.requester, 6, req)
            .unwrap(),
        Some((6, "local".into(), false))
    );
    assert_eq!(transfers.deliver(old), None);
}

#[test]
fn expired_reply_cannot_consume_the_next_transfer() {
    let mut transfers = Transfers::new();
    let old = transfers.reply(3, "old", false);
    transfers
        .sink
        .expire_stale(
            &transfers.requester,
            Instant::now() + Duration::from_secs(5),
        )
        .unwrap();
    let next = transfers.reply(3, "new", false);
    assert_eq!(transfers.deliver(old), None);
    assert_eq!(transfers.deliver(next), Some((3, "new".into(), false)));
}

#[test]
fn string_fallback_keeps_the_time_of_the_request() {
    use x11rb::protocol::xproto::AtomEnum;
    let mut transfers = Transfers::new();
    let mut first = transfers.reply(3, "text", false);
    // The owner declines UTF8_STRING after a different input timestamp.
    first.property = x11rb::NONE;
    transfers.sink.note_timestamp(first.time.wrapping_add(25));
    assert_eq!(transfers.deliver(first), None);
    let retry = event(&transfers.owner, |e| match e {
        Event::SelectionRequest(req) => Some(req),
        _ => None,
    });
    assert_eq!(retry.target, u32::from(AtomEnum::STRING));
    assert_eq!(retry.requestor, first.requestor);
    assert_eq!(retry.time, first.time);
}

#[test]
fn an_expired_incremental_transfer_releases_its_reply_window() {
    use x11rb::{
        errors::ReplyError,
        protocol::{
            ErrorKind,
            xproto::{ConnectionExt, PropMode},
        },
        wrapper::ConnectionExt as _,
    };
    let mut transfers = Transfers::new();
    let first = transfers.reply(4, "text", false);
    let incr = transfers
        .owner
        .intern_atom(false, b"INCR")
        .unwrap()
        .reply()
        .unwrap()
        .atom;
    transfers
        .owner
        .change_property32(
            PropMode::REPLACE,
            first.requestor,
            first.property,
            incr,
            &[4],
        )
        .unwrap()
        .check()
        .unwrap();
    assert_eq!(transfers.deliver(first), None);
    transfers
        .requester
        .get_window_attributes(first.requestor)
        .unwrap()
        .reply()
        .unwrap();
    transfers
        .sink
        .expire_stale(
            &transfers.requester,
            Instant::now() + Duration::from_secs(5),
        )
        .unwrap();
    let err = transfers
        .requester
        .get_window_attributes(first.requestor)
        .unwrap()
        .reply()
        .unwrap_err();
    assert!(matches!(err, ReplyError::X11Error(e) if e.error_kind==ErrorKind::Window));
}

#[cfg(target_os = "linux")]
#[path = "support/paused_browser.rs"]
mod paused_browser;

#[cfg(target_os = "linux")]
enum PasteBatch {
    Cut,
    DelayedEdit,
    DelayedDelete,
    DelayedShortcut,
}

#[cfg(target_os = "linux")]
fn native_paste_batch(batch: PasteBatch) {
    use x11rb::protocol::xproto::*;
    let (_server, name) = clipboard_display();
    let (conn, screen) = x11rb::connect(Some(&name)).unwrap();
    let root = conn.setup().roots[screen].root;
    let mut clip = X11Clipboard::<u8>::new(&conn, root).unwrap();
    let (kind, expected) = match batch {
        PasteBatch::Cut => ("queued-paste", "ab"),
        PasteBatch::DelayedDelete => ("delayed-delete", "a"),
        PasteBatch::DelayedEdit => ("delayed-paste", "ab"),
        PasteBatch::DelayedShortcut => ("shortcut-paste", "alate"),
    };
    let mut browser = paused_browser::Instance::launch(kind, Some(&name));
    let window: u32 = browser.wait_for(|output, pid| {
        let (_, line) = output.split_once("WINDOW id=")?;
        let (window, owner) = line.lines().next()?.split_once(" pid=")?;
        (owner.parse::<u32>().ok()? == pid).then(|| window.parse().unwrap())
    });
    let first = conn.setup().min_keycode;
    let map = conn
        .get_keyboard_mapping(first, conn.setup().max_keycode - first + 1)
        .unwrap()
        .reply()
        .unwrap();
    let send = |key: u32, state| {
        let index = map
            .keysyms
            .chunks(usize::from(map.keysyms_per_keycode))
            .position(|row| row[0] == key)
            .unwrap();
        conn.send_event(
            false,
            window,
            EventMask::KEY_PRESS,
            KeyPressEvent {
                response_type: KEY_PRESS_EVENT,
                detail: first + index as u8,
                root,
                event: window,
                state,
                same_screen: true,
                ..Default::default()
            },
        )
        .unwrap()
        .check()
        .unwrap();
    };
    let key = |key: u8, state| send(u32::from(key), state);
    let ctrl = KeyButMask::CONTROL;
    let none = KeyButMask::default();
    let request = PasteRequest {
        source: PasteSource::Clipboard,
        and_go: false,
    };
    if !matches!(batch, PasteBatch::Cut) {
        clip.apply_update(
            &conn,
            ClipboardUpdate {
                clipboard: Some("late".into()),
                primary: None,
            },
        )
        .unwrap();
        key(b'l', ctrl);
        key(b'a', none);
        if matches!(batch, PasteBatch::DelayedDelete) {
            key(b'b', none);
            send(0xff51, none); // Left
        }
        key(b'v', ctrl);
        let pending = event(&conn, |e| match e {
            Event::SelectionRequest(req) => Some(req),
            _ => None,
        });
        // An edit supersedes the transfer. Ctrl+8 is ignored in a
        // one-tab window, so it must leave the transfer intact.
        browser.while_stopped(|| {
            if matches!(batch, PasteBatch::DelayedDelete) {
                send(0xffff, none); // Delete changes the text but leaves the caret still.
            } else if matches!(batch, PasteBatch::DelayedEdit) {
                key(b'b', none);
            } else {
                key(b'8', ctrl);
            }
            clip.handle_selection_request(&conn, pending).unwrap();
            key(b'a', ctrl);
            key(b'c', ctrl);
        });
        let clear = event(&conn, |e| match e {
            Event::SelectionClear(sc) => Some(sc),
            _ => None,
        });
        clip.handle_selection_clear(clear);
    } else {
        // Cut a, paste it, type b and copy the result within one native poll.
        browser.while_stopped(|| {
            key(b'l', ctrl);
            key(b'a', none);
            key(b'a', ctrl);
            key(b'x', ctrl);
            key(b'v', ctrl);
            key(b'b', none);
            key(b'a', ctrl);
            key(b'c', ctrl);
        });
        let clipboard = conn
            .intern_atom(false, b"CLIPBOARD")
            .unwrap()
            .reply()
            .unwrap()
            .atom;
        let deadline = Instant::now() + Duration::from_secs(3);
        while conn
            .get_selection_owner(clipboard)
            .unwrap()
            .reply()
            .unwrap()
            .owner
            == x11rb::NONE
        {
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    assert_eq!(clip.request_paste(&conn, 1, request).unwrap(), None);
    let response = event(&conn, |e| match e {
        Event::SelectionNotify(reply) => Some(reply),
        _ => None,
    });
    assert_eq!(
        clip.handle_selection_notify(&conn, response).unwrap(),
        Some((1, expected.into(), false))
    );
}

#[cfg(target_os = "linux")]
#[test]
fn owned_paste_precedes_the_next_key_in_a_single_native_batch() {
    native_paste_batch(PasteBatch::Cut);
}

#[cfg(target_os = "linux")]
#[test]
fn a_late_external_reply_cannot_follow_a_new_edit() {
    native_paste_batch(PasteBatch::DelayedEdit);
}

#[cfg(target_os = "linux")]
#[test]
fn an_ignored_shortcut_keeps_the_pending_paste() {
    native_paste_batch(PasteBatch::DelayedShortcut);
}

#[cfg(target_os = "linux")]
#[test]
fn a_forward_delete_supersedes_the_pending_paste_without_moving_the_caret() {
    native_paste_batch(PasteBatch::DelayedDelete);
}
