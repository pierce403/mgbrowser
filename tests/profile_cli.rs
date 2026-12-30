//! Headless CLI acceptance against deterministic, owned HTTP responses.
use std::{
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    process::{Command, Output},
    thread,
    time::Duration,
};

fn fixture(status: &str, body: &str) -> (String, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    listener.set_nonblocking(true).unwrap();
    let status = status.to_owned();
    let body = body.to_owned();
    let server = thread::spawn(move || {
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while std::time::Instant::now() < deadline {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    stream
                        .set_read_timeout(Some(Duration::from_secs(2)))
                        .unwrap();
                    let mut request = String::new();
                    BufReader::new(&stream).read_line(&mut request).unwrap();
                    assert!(request.starts_with("GET /fixture "));
                    write!(stream, "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
                    return;
                }
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(5))
                }
                Err(error) => panic!("fixture accept: {error}"),
            }
        }
        panic!("profile CLI never requested its fixture");
    });
    (format!("http://{address}/fixture"), server)
}

fn profile(status: &str, body: &str) -> Output {
    let (url, server) = fixture(status, body);
    let output = Command::new(env!("CARGO_BIN_EXE_mgbrowser"))
        .args(["--profile", &url, "--disable-scripts"])
        .env_remove("DISPLAY")
        .output()
        .unwrap();
    server.join().unwrap();
    output
}

#[test]
fn short_profile_labels_noop_scroll_and_real_frame_hit_without_a_display() {
    let output = profile(
        "200 OK",
        "<style>p{color:#123456}</style><p>Short fixture</p>",
    );
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report = String::from_utf8(output.stdout).unwrap();
    assert!(
        report.contains("Scroll attempt [no movement: page fits viewport; frame cache hit]"),
        "{report}"
    );
    assert!(report.contains("UI redraw [frame cache hit]"));
    assert!(report.contains("Chrome/Inspector:"));
    assert!(report.contains("Requested worker allocation:"));
    assert!(report.contains("Shaping lookups (Fonts lifetime):"));
}

#[test]
fn tall_profile_measures_an_actual_style_cached_scroll() {
    let output = profile(
        "200 OK",
        &format!(
            "<style>p{{margin:8px}}</style>{}",
            "<p>Long scrolling fixture</p>".repeat(60)
        ),
    );
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report = String::from_utf8(output.stdout).unwrap();
    assert!(
        report.contains("Scroll attempt [position changed; style cache hit]"),
        "{report}"
    );
}

#[test]
fn failed_http_profile_returns_failure_and_preserves_diagnostics() {
    let output = profile("404 Not Found", "<p>Missing fixture</p>");
    assert!(!output.status.success());
    let report = String::from_utf8(output.stdout).unwrap();
    assert!(report.contains("Performance Dashboard"));
    assert!(report.contains("unsuccessful response or load failure"));
    assert!(!report.contains("Repaint Benchmark"));
    assert!(String::from_utf8_lossy(&output.stderr).contains("Profile navigation failed"));
}

#[test]
fn explicit_profile_keeps_headless_visits_out_of_the_default_store() {
    use std::{fs, time::Instant};
    for mode in ["implicit", "split", "joined"] {
        let root = std::env::temp_dir().join(format!("mg-user-data-{}-{mode}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let default = root.join("config/mgbrowser");
        let selected = root.join("selected = profile");
        let (url, server) = fixture("200 OK", "<title>Profile fixture</title>");
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_mgbrowser"));
        cmd.current_dir(&root)
            .env("XDG_CONFIG_HOME", root.join("config"))
            .env("HOME", &root)
            .env_remove("DISPLAY")
            .args(["--no-auto-update", "--disable-scripts", "--headless"]);
        if mode == "split" {
            cmd.args(["--user-data-dir", "selected = profile"]);
        } else if mode == "joined" {
            cmd.arg(format!("--user-data-dir={}", selected.display()));
        }
        let mut child = cmd.arg(&url).spawn().unwrap();
        let deadline = Instant::now() + Duration::from_secs(15);
        while !selected.join("history.json").exists()
            && !default.join("history.json").exists()
            && Instant::now() < deadline
            && matches!(child.try_wait(), Ok(None))
        {
            thread::sleep(Duration::from_millis(10));
        }
        let _ = child.kill();
        child.wait().unwrap();
        server.join().unwrap();
        let (used, unused) = if mode == "implicit" {
            (default, selected)
        } else {
            (selected, default)
        };
        let bytes = fs::read(used.join("history.json"));
        let changed_other = unused.exists();
        fs::remove_dir_all(&root).unwrap();
        assert!(!changed_other, "{mode} touched the other profile");
        let value: serde_json::Value = serde_json::from_slice(&bytes.unwrap()).unwrap();
        assert_eq!(value["entries"][0]["url"], url);
    }
}

#[test]
fn missing_profile_directory_is_an_argument_error() {
    for args in [
        &["--user-data-dir"][..],
        &["--user-data-dir="],
        &["--user-data-dir", ""],
        &["--user-data-dir", "--disable-scripts"],
    ] {
        let result = Command::new(env!("CARGO_BIN_EXE_mgbrowser"))
            .args(["--no-auto-update", "--disable-scripts", "chrome://newtab"])
            .args(args)
            .env_remove("DISPLAY")
            .env_remove("HOME")
            .env_remove("XDG_CONFIG_HOME")
            .output()
            .unwrap();
        assert!(!result.status.success());
        assert!(
            String::from_utf8_lossy(&result.stderr)
                .contains("--user-data-dir requires a directory")
        );
    }
}

#[test]
fn other_flags_cannot_swallow_the_profile_switch() {
    for option in ["--evidence-dir", "--smoke-search"] {
        for flag in ["--user-data-dir", "--user-data-dir=selected"] {
            let result = Command::new(env!("CARGO_BIN_EXE_mgbrowser"))
                .args([
                    "--no-auto-update",
                    "--disable-scripts",
                    "chrome://newtab",
                    option,
                    flag,
                ])
                .env_remove("DISPLAY")
                .env_remove("HOME")
                .env_remove("XDG_CONFIG_HOME")
                .output()
                .unwrap();
            assert!(!result.status.success());
            assert!(
                String::from_utf8_lossy(&result.stderr).contains(&format!("{option} requires a"))
            );
        }
    }
}

#[test]
fn invalid_profile_argument_fails_without_a_panic() {
    use std::os::unix::ffi::OsStrExt;
    let result = Command::new(env!("CARGO_BIN_EXE_mgbrowser"))
        .arg(std::ffi::OsStr::from_bytes(b"--user-data-dir=/tmp/\xff"))
        .env_remove("DISPLAY")
        .env_remove("HOME")
        .env_remove("XDG_CONFIG_HOME")
        .output()
        .unwrap();
    assert!(!result.status.success());
    assert!(
        String::from_utf8_lossy(&result.stderr).contains("Expected UTF-8 command-line arguments")
    );
}
