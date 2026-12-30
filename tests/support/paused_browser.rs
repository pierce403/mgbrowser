//! A disposable native or headless child. Only its own test can pause it.
use std::{
    fs,
    os::unix::fs::DirBuilderExt,
    path::PathBuf,
    process::{Child, Command},
    thread,
    time::{Duration, Instant},
};

pub struct Instance(Child, PathBuf);

impl Drop for Instance {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
        let _ = fs::remove_dir_all(&self.1);
    }
}

impl Instance {
    pub fn launch(name: &str, display: Option<&str>) -> Self {
        let dir = std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .join(format!("mg-{name}-{}", std::process::id()));
        fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
        let mut command = Command::new(env!("CARGO_BIN_EXE_mgbrowser"));
        command
            .current_dir(&dir)
            .args(["--disable-scripts", "--no-auto-update"])
            .env("HOME", &dir)
            .env("XDG_CONFIG_HOME", &dir)
            .env("XDG_CACHE_HOME", &dir)
            .env("XDG_DATA_HOME", &dir)
            .env(
                "DBUS_SESSION_BUS_ADDRESS",
                format!("unix:path={}/no-bus", dir.display()),
            )
            .env_remove("DISPLAY")
            .env_remove("XAUTHORITY")
            .env_remove("WAYLAND_DISPLAY")
            .stderr(fs::File::create(dir.join("stderr")).unwrap());
        if let Some(display) = display {
            command.env("DISPLAY", display);
        } else {
            command.args(["--headless", "--remote-debugging-port=0"]);
        }
        Self(command.arg("chrome://newtab").spawn().unwrap(), dir)
    }

    pub fn wait_for<T>(&mut self, parse: impl Fn(&str, u32) -> Option<T>) -> T {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let output = fs::read_to_string(self.1.join("stderr")).unwrap();
            if let Some(result) = parse(&output, self.0.id()) {
                return result;
            }
            assert!(
                Instant::now() < deadline && self.0.try_wait().unwrap().is_none(),
                "{output}"
            );
            thread::sleep(Duration::from_millis(10));
        }
    }

    pub fn while_stopped(&self, action: impl FnOnce()) {
        let pid = i32::try_from(self.0.id()).unwrap();
        assert!(pid > 0);
        let mut state = 0;
        // SAFETY: Only this test owns the unreaped child. waitpid writes
        // to a valid integer and a failed assertion runs the cleanup guard.
        unsafe {
            assert_eq!(libc::kill(pid, libc::SIGSTOP), 0);
            assert_eq!(libc::waitpid(pid, &mut state, libc::WUNTRACED), pid);
            assert!(libc::WIFSTOPPED(state));
        }
        action();
        // SAFETY: The same child is still stopped and owned by this test.
        assert_eq!(unsafe { libc::kill(pid, libc::SIGCONT) }, 0);
    }
}
