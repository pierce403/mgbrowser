//! Under a private xvfb-run display, queue a clear and close in one batch.
//! Usage: xvfb-run -a target/debug/examples/profile_clear_smoke target/debug/mgbrowser
use std::{
    error::Error,
    fs,
    os::unix::fs::DirBuilderExt,
    process::{Child, Command},
    thread,
    time::{Duration, Instant},
};
use x11rb::{connection::Connection, protocol::xproto::*};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

struct Browser(Child);
impl Drop for Browser {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn until<T>(mut check: impl FnMut() -> Option<T>) -> Result<T> {
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        if let Some(value) = check() {
            return Ok(value);
        }
        thread::sleep(Duration::from_millis(20));
    }
    Err("Timed out waiting for native profile check".into())
}

fn main() -> Result<()> {
    let binary = std::env::args_os().nth(1).ok_or("Executable required")?;
    if !std::env::var("XAUTHORITY")?.contains("/xvfb-run.") {
        return Err("Run under xvfb-run -a".into());
    }
    let dir = std::env::temp_dir()
        .canonicalize()?
        .join(format!("mg-clear-native-{}", std::process::id()));
    fs::DirBuilder::new().mode(0o700).create(&dir)?;
    eprintln!("Profile check in {}", dir.display());
    let profile = dir.join("selected");
    fs::create_dir(&profile)?;
    let history = profile.join("history.json");
    let storage = profile.join("local_storage.json");
    let session = profile.join("session.json");
    let visit=br#"{"version":1,"entries":[{"url":"https://fixture.example/","title":"Marker","timestamp_secs":1,"visits":1}]}"#;
    let items = br#"{"version":1,"origins":{"https://fixture.example":[["one","two"]]}}"#;
    let tabs = br#"{"version":1,"tabs":[{"url":"https://fixture.example/","title":"Tab"}]}"#;
    fs::write(&history, visit)?;
    fs::write(&storage, items)?;
    fs::write(&session, tabs)?;
    let lock = fs::File::create(profile.join(".session.lock"))?;
    lock.try_lock()?;
    let log = dir.join("browser.log");
    let mut browser = Browser(
        Command::new(fs::canonicalize(binary)?)
            .current_dir(&dir)
            .args(["--disable-scripts", "--no-auto-update", "--user-data-dir"])
            .arg(&profile)
            .arg("chrome://newtab")
            .env("HOME", &dir)
            .env("XDG_CONFIG_HOME", &dir)
            .env("XDG_CACHE_HOME", &dir)
            .env("XDG_DATA_HOME", &dir)
            .env(
                "DBUS_SESSION_BUS_ADDRESS",
                format!("unix:path={}/no-bus", dir.display()),
            )
            .stderr(fs::File::create(&log)?)
            .spawn()?,
    );
    let status = || fs::read_to_string(&log).expect("read browser log");
    let window: u32 = until(|| {
        let log = status();
        let line = log.lines().find(|line| line.starts_with("WINDOW id="))?;
        let (window, pid) = line.strip_prefix("WINDOW id=")?.split_once(" pid=")?;
        if pid.parse::<u32>().ok()? != browser.0.id() {
            return None;
        }
        window.parse().ok()
    })?;
    let (conn, screen) = x11rb::connect(None)?;
    let first = conn.setup().min_keycode;
    let map = conn
        .get_keyboard_mapping(first, conn.setup().max_keycode - first + 1)?
        .reply()?;
    let key = |symbol: u32, state: KeyButMask| -> Result<()> {
        let index = map
            .keysyms
            .chunks(usize::from(map.keysyms_per_keycode))
            .position(|keys| keys[0] == symbol)
            .ok_or("Key unavailable")?;
        conn.send_event(
            false,
            window,
            EventMask::KEY_PRESS,
            KeyPressEvent {
                response_type: KEY_PRESS_EVENT,
                detail: first + index as u8,
                root: conn.setup().roots[screen].root,
                event: window,
                state,
                same_screen: true,
                ..Default::default()
            },
        )?
        .check()?;
        Ok(())
    };
    let ctrl = KeyButMask::CONTROL;
    key(u32::from(b't'), ctrl)?;
    until(|| status().contains("groups=1 count=2").then_some(()))?;
    let clear_and_close = || -> Result<()> {
        // Pause only our child so both X11 events precede its next poll.
        let pid = i32::try_from(browser.0.id())?;
        assert!(pid > 0);
        let mut state = 0;
        // SAFETY: the owned child has not been reaped. waitpid writes to a live integer.
        unsafe {
            assert_eq!(libc::kill(pid, libc::SIGSTOP), 0);
            assert_eq!(libc::waitpid(pid, &mut state, libc::WUNTRACED), pid);
            assert!(libc::WIFSTOPPED(state));
        }
        key(0xffff, ctrl | KeyButMask::SHIFT)?;
        key(u32::from(b'w'), ctrl)?;
        // SAFETY: the same child is stopped and owned by this process.
        assert_eq!(unsafe { libc::kill(pid, libc::SIGCONT) }, 0);
        Ok(())
    };
    clear_and_close()?;
    until(|| status().contains("groups=1 count=1").then_some(()))?;
    assert!(status().contains("WORKSPACE: Could not clear saved session"));
    assert!(!status().contains("WORKSPACE: Cleared"));
    assert_eq!(fs::read(&session)?, tabs);
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&fs::read(&history)?)?["entries"],
        serde_json::json!([])
    );
    assert!(!storage.try_exists()?);
    drop(lock);
    clear_and_close()?;
    assert!(until(|| browser.0.try_wait().expect("wait for browser"))?.success());
    assert!(!session.try_exists()?);
    assert!(
        status().contains(
            "WORKSPACE: Cleared history, cookies, local storage, session and download list"
        )
    );
    fs::remove_dir_all(dir)?;
    println!("PROFILE_CLEAR_OK");
    Ok(())
}
