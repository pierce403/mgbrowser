//! Private display shared by the unit and integration tests.
use std::time::Duration;

pub(crate) struct ClipboardDisplay(std::process::Child);

impl Drop for ClipboardDisplay {
    fn drop(&mut self) {
        // -terminate lets Xvfb remove its sockets when the last client
        // disconnects. Bound cleanup even if client setup failed.
        for _ in 0..50 {
            match self.0.try_wait() {
                Ok(Some(_)) => return,
                Ok(None) => std::thread::sleep(Duration::from_millis(10)),
                Err(_) => break,
            }
        }
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

// Never claim CLIPBOARD or PRIMARY on the caller's display, even if
// DISPLAY is set. Ask Xvfb to choose a free display and report its number.
pub(crate) fn clipboard_display() -> (ClipboardDisplay, String) {
    use std::io::{BufRead, BufReader, Read};
    use std::os::{fd::OwnedFd, unix::net::UnixStream};

    let (read, write) = UnixStream::pair().unwrap();
    read.set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    let child = std::process::Command::new("Xvfb")
        .args([
            "-displayfd",
            "1",
            "-terminate",
            "-nolisten",
            "tcp",
            "-screen",
            "0",
            "640x480x24",
        ])
        .stdout(OwnedFd::from(write))
        .spawn()
        .expect("install Xvfb to run the X11 clipboard test");
    let display = ClipboardDisplay(child);
    let mut line = String::new();
    BufReader::new(read.take(16)).read_line(&mut line).unwrap();
    let number: u16 = line
        .strip_suffix('\n')
        .expect("Xvfb did not start")
        .parse()
        .unwrap();
    (display, format!(":{number}"))
}
