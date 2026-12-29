//! Check live key mapping and tab shortcuts on a private Xvfb, never the user's keyboard.
#[path = "../src/platform/clipboard/test_display.rs"]
mod test_display;

use std::{
    fs,
    io::{BufRead, BufReader},
    os::unix::fs::DirBuilderExt,
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};
use x11rb::{connection::Connection, protocol::xproto::*, rust_connection::RustConnection};

struct Desktop(Child, PathBuf);

impl Drop for Desktop {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
        let _ = fs::remove_dir_all(&self.1);
    }
}

const NEW_TAB: u8 = 10;
const CLOSE_TAB: u8 = 11;
const FIRST_TAB: u8 = 12;
const DELETE: u8 = 13;

struct KeyboardWindow {
    conn: RustConnection,
    root: u32,
    window: u32,
    log: mpsc::Receiver<String>,
    deadline: Instant,
}

fn with_window(initial: &str, check: impl FnOnce(&KeyboardWindow)) {
    let (_server, display) = test_display::clipboard_display();
    let (conn, screen) = x11rb::connect(Some(&display)).unwrap();
    let root = conn.setup().roots[screen].root;
    for (code, regular, shifted) in [
        (NEW_TAB, 't' as u32, 'T' as u32),
        (CLOSE_TAB, 'w' as u32, 'W' as u32),
        (FIRST_TAB, '1' as u32, '!' as u32),
        (DELETE, 0xffff, 0xffff),
    ] {
        conn.change_keyboard_mapping(1, code, 2, &[regular, shifted])
            .unwrap()
            .check()
            .unwrap();
    }

    let home = std::env::temp_dir().join(format!("mg-keyboard-{}-{display}", std::process::id()));
    fs::DirBuilder::new().mode(0o700).create(&home).unwrap();
    let mut browser = Desktop(
        Command::new(env!("CARGO_BIN_EXE_mgbrowser"))
            .env("DISPLAY", display)
            .env_remove("XAUTHORITY")
            .env("DBUS_SESSION_BUS_ADDRESS", "disabled:")
            .env("HOME", &home)
            .env("XDG_CONFIG_HOME", &home)
            .env("XDG_CACHE_HOME", &home)
            .env("XDG_DATA_HOME", &home)
            .current_dir(&home)
            .args(["--no-auto-update", "--disable-scripts", initial])
            .stderr(Stdio::piped())
            .spawn()
            .unwrap(),
        home,
    );
    let log = browser.0.stderr.take().unwrap();
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        for line in BufReader::new(log).lines().map_while(Result::ok) {
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    let deadline = Instant::now() + Duration::from_secs(15);
    // WINDOW is emitted after reading the initial mapping.
    let window = loop {
        let line = rx
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .unwrap();
        if let Some(value) = line.strip_prefix("WINDOW id=") {
            break value.split_once(" pid=").unwrap().0.parse().unwrap();
        }
    };

    check(&KeyboardWindow {
        conn,
        root,
        window,
        log: rx,
        deadline,
    });
}

impl KeyboardWindow {
    fn outcome(&self) -> String {
        let prefix = format!("TABS window={} groups=1 count=", self.window);
        loop {
            let line = self
                .log
                .recv_timeout(self.deadline.saturating_duration_since(Instant::now()))
                .unwrap();
            if let Some(count) = line.strip_prefix(&prefix) {
                return count.to_owned();
            }
            if let Some(message) = line.strip_prefix("WORKSPACE: ") {
                return message.to_owned();
            }
        }
    }

    fn wait_for_title(&self, expected: &str) {
        loop {
            let title = self
                .conn
                .get_property(
                    false,
                    self.window,
                    AtomEnum::WM_NAME,
                    AtomEnum::STRING,
                    0,
                    64,
                )
                .unwrap()
                .reply()
                .unwrap()
                .value;
            if title == expected.as_bytes() {
                return;
            }
            assert!(
                Instant::now() < self.deadline,
                "expected {expected}, saw {}",
                String::from_utf8_lossy(&title)
            );
            thread::sleep(Duration::from_millis(10));
        }
    }

    fn tabs(&self, expected: u8) {
        assert_eq!(self.outcome(), expected.to_string());
    }

    fn new_tab(&self) {
        self.press(NEW_TAB, false);
        // Some displays report the initial single tab before the first update.
        loop {
            let count = self.outcome();
            if count != "1" {
                assert_eq!(count, "2");
                break;
            }
        }
    }

    fn close_first_page(&self) {
        self.new_tab();
        self.press(FIRST_TAB, false);
        self.press(CLOSE_TAB, false);
        self.tabs(1);
    }

    fn press(&self, code: u8, shift: bool) {
        let window = self.window;
        let mut state = KeyButMask::CONTROL;
        if shift {
            state |= KeyButMask::SHIFT;
        }
        self.conn
            .send_event(
                false,
                window,
                EventMask::KEY_PRESS,
                KeyPressEvent {
                    response_type: KEY_PRESS_EVENT,
                    detail: code,
                    root: self.root,
                    event: window,
                    state,
                    same_screen: true,
                    ..Default::default()
                },
            )
            .unwrap()
            .check()
            .unwrap();
    }
}

#[test]
fn a_live_mapping_change_switches_the_same_key_from_new_tab_to_close_tab() {
    with_window("chrome://newtab", |window| {
        window.new_tab();
        window
            .conn
            .change_keyboard_mapping(1, NEW_TAB, 2, &['w' as u32, 'W' as u32])
            .unwrap()
            .check()
            .unwrap();
        window.press(NEW_TAB, false);
        assert_eq!(
            window.outcome(),
            "1",
            "browser did not refresh its keyboard map"
        );
    });
}

#[test]
fn a_refused_reopen_keeps_the_page_until_there_is_room() {
    with_window("chrome://history", |window| {
        window.close_first_page();
        // Queue input together to avoid waiting on 15 separate repaints.
        for _ in 2..=16 {
            window.press(NEW_TAB, false);
        }
        for n in 2..=16 {
            window.tabs(n);
        }
        window.press(NEW_TAB, true);
        assert!(window.outcome().contains("16 tabs reached"));
        window.press(CLOSE_TAB, false);
        window.tabs(15);
        window.wait_for_title("mgbrowser : mgbrowser");
        window.press(NEW_TAB, true);
        window.tabs(16);
        window.wait_for_title("History : mgbrowser");
    });
}

#[test]
fn clearing_browsing_data_forgets_closed_pages() {
    with_window("chrome://history", |window| {
        window.close_first_page();
        window.press(DELETE, true);
        assert!(window.outcome().starts_with("Cleared history"));
        window.press(NEW_TAB, true);
        assert_eq!(window.outcome(), "No recently closed tabs");
    });
}
