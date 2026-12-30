//! Run an owned copy of one resource test with the default thread stack.
use std::{
    io::Read,
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

struct OwnedChild(Child);

impl Drop for OwnedChild {
    fn drop(&mut self) {
        // Reap the child even if a wait, output read or assertion fails.
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

pub enum Output {
    Inherit,
    Quiet,
    Capture { limit: u64, inherit_stdin: bool },
}

fn output(reader: impl Read, limit: u64) -> String {
    let mut bytes = Vec::new();
    reader.take(limit + 1).read_to_end(&mut bytes).unwrap();
    assert!(
        bytes.len() as u64 <= limit,
        "Child output exceeded {limit} bytes"
    );
    String::from_utf8_lossy(&bytes).into_owned()
}

#[track_caller]
pub fn run(test: &str, flag: &str, timeout_secs: u64, poll_ms: u64, streams: Output) {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args(["--exact", test, "--nocapture"])
        .env(flag, "1")
        .env_remove("RUST_MIN_STACK");
    if !matches!(
        streams,
        Output::Capture {
            inherit_stdin: true,
            ..
        }
    ) {
        command.stdin(Stdio::null());
    }
    match streams {
        Output::Inherit => {}
        Output::Quiet => {
            command.stdout(Stdio::null());
        }
        Output::Capture { .. } => {
            command.stdout(Stdio::piped()).stderr(Stdio::piped());
        }
    }
    let mut child = OwnedChild(command.spawn().expect("start owned default-stack test"));
    let deadline = Instant::now() + Duration::from_secs(timeout_secs);
    let status = loop {
        if let Some(status) = child.0.try_wait().unwrap() {
            break status;
        }
        assert!(Instant::now() < deadline, "{test} timed out");
        std::thread::sleep(Duration::from_millis(poll_ms));
    };
    if let Output::Capture { limit, .. } = streams {
        let stdout = output(child.0.stdout.take().unwrap(), limit);
        let stderr = output(child.0.stderr.take().unwrap(), limit);
        assert!(
            status.success(),
            "{test} failed: {status}\n{stdout}\n{stderr}"
        );
    } else {
        assert!(status.success(), "{test} failed: {status}");
    }
}
