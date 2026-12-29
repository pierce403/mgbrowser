//! Linux can interrupt a socket read with a timeout after a process resumes.
//! Pause only the headless test child. Keep the same WebSocket and a partially
//! read HTTP request open through each pause.
#![cfg(target_os = "linux")]

use std::{
    fs,
    io::{Read, Write},
    net::{Ipv4Addr, TcpStream},
    os::unix::fs::DirBuilderExt,
    path::PathBuf,
    process::{Child, Command},
    thread,
    time::{Duration, Instant},
};
use tungstenite::Message;

struct Instance(Child, PathBuf);
impl Drop for Instance {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
        let _ = fs::remove_dir_all(&self.1);
    }
}

impl Instance {
    fn resume_after_pause(&self) {
        let pid = i32::try_from(self.0.id()).unwrap();
        assert!(pid > 0);
        let mut state = 0;
        // SAFETY: Only this test owns the unreaped child. waitpid writes
        // to a valid integer and a failed assertion runs the cleanup guard.
        unsafe {
            assert_eq!(libc::kill(pid, libc::SIGSTOP), 0);
            assert_eq!(libc::waitpid(pid, &mut state, libc::WUNTRACED), pid);
            assert!(libc::WIFSTOPPED(state));
            assert_eq!(libc::kill(pid, libc::SIGCONT), 0);
        }
    }
}

#[test]
fn resume_preserves_the_debugger_and_partial_discovery_request() {
    let dir = std::env::temp_dir()
        .canonicalize()
        .unwrap()
        .join(format!("mg-cdp-resume-{}", std::process::id()));
    fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
    let log = dir.join("stderr");
    let mut browser = Instance(
        Command::new(env!("CARGO_BIN_EXE_mgbrowser"))
            .current_dir(&dir)
            .args([
                "--disable-scripts",
                "--no-auto-update",
                "--headless",
                "--remote-debugging-port=0",
                "chrome://newtab",
            ])
            .env("HOME", &dir)
            .env("XDG_CONFIG_HOME", &dir)
            .env("XDG_CACHE_HOME", &dir)
            .env("XDG_DATA_HOME", &dir)
            .env_remove("DISPLAY")
            .stderr(fs::File::create(&log).unwrap())
            .spawn()
            .unwrap(),
        dir,
    );
    let deadline = Instant::now() + Duration::from_secs(10);
    let port: u16 = loop {
        let output = fs::read_to_string(&log).unwrap();
        if let Some((_, rest)) = output.split_once("CDP listening on ws://127.0.0.1:")
            && let Some((port, _)) = rest.split_once('/')
        {
            break port.parse().unwrap();
        }
        assert!(
            Instant::now() < deadline && browser.0.try_wait().unwrap().is_none(),
            "{output}"
        );
        thread::sleep(Duration::from_millis(10));
    };
    let tcp = || {
        let stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        stream
            .set_write_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        stream
    };
    let (mut client, _) = tungstenite::client(
        format!("ws://127.0.0.1:{port}/devtools/browser/browser-1"),
        tcp(),
    )
    .unwrap();
    for id in 1..=4 {
        let mut discovery = tcp();
        discovery.write_all(b"GET /json/vers").unwrap();
        thread::sleep(Duration::from_millis(60));
        browser.resume_after_pause();
        let message = serde_json::json!({"id":id,"method":"Browser.getVersion"});
        client
            .send(Message::Text(message.to_string().into()))
            .unwrap();
        let output = client.read().unwrap();
        let reply: serde_json::Value = serde_json::from_str(output.to_text().unwrap()).unwrap();
        assert_eq!(reply["id"], id);
        assert_eq!(reply["result"]["protocolVersion"], "1.3");
        write!(
            discovery,
            "ion HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n"
        )
        .unwrap();
        let mut response = String::new();
        discovery.read_to_string(&mut response).unwrap();
        assert!(
            response.starts_with("HTTP/1.1 200") && response.contains("webSocketDebuggerUrl"),
            "{response}"
        );
    }
}
