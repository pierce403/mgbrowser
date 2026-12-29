//! Check a live keyboard change on a private Xvfb, never the user's keyboard.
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
use x11rb::{connection::Connection, protocol::xproto::*};

struct Desktop(Child, PathBuf);

impl Drop for Desktop {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
        let _ = fs::remove_dir_all(&self.1);
    }
}

#[test]
fn a_live_mapping_change_switches_the_same_key_from_new_tab_to_close_tab() {
    let (_server, display) = test_display::clipboard_display();
    let (conn, screen) = x11rb::connect(Some(&display)).unwrap();
    let code = 10;
    let map = |ch: u8| {
        conn.change_keyboard_mapping(1, code, 2, &[ch.into(), ch.to_ascii_uppercase().into()])
            .unwrap()
            .check()
            .unwrap();
    };
    map(b't');

    let home = std::env::temp_dir().join(format!("mg-keyboard-{}", std::process::id()));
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
            .args(["--no-auto-update", "--disable-scripts", "chrome://newtab"])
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
    let next = |prefix: &str| loop {
        let line = rx
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .unwrap();
        if let Some(value) = line.strip_prefix(prefix) {
            break value.to_owned();
        }
    };
    // WINDOW is emitted after reading the initial mapping.
    let window = next("WINDOW id=")
        .split_once(" pid=")
        .unwrap()
        .0
        .parse()
        .unwrap();
    let press = || {
        conn.send_event(
            false,
            window,
            EventMask::KEY_PRESS,
            KeyPressEvent {
                response_type: KEY_PRESS_EVENT,
                detail: code,
                root: conn.setup().roots[screen].root,
                event: window,
                state: KeyButMask::CONTROL,
                same_screen: true,
                ..Default::default()
            },
        )
        .unwrap()
        .check()
        .unwrap();
    };
    let prefix = format!("TABS window={window} groups=1 count=");
    press();
    loop {
        let count = next(&prefix);
        if count != "1" {
            assert_eq!(count, "2");
            break;
        }
    }
    map(b'w');
    press();
    assert_eq!(
        next(&prefix),
        "1",
        "browser did not refresh its keyboard map"
    );
}
