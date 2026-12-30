//! Exercise the relaunch argument parser without opening a display or a page.
use std::process::Command;

fn accepts(tabs: &[&str]) -> bool {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_mgbrowser"));
    for url in tabs {
        cmd.args(["--restore-tab", url]);
    }
    let output = cmd.arg("--help").env_remove("DISPLAY").output().unwrap();
    if output.status.success() {
        assert!(String::from_utf8_lossy(&output.stdout).contains("mgbrowser [URL]"));
    } else {
        assert!(String::from_utf8_lossy(&output.stderr).contains("Restore supports"));
    }
    output.status.success()
}

#[test]
fn restore_arguments_accept_only_known_local_pages_and_bounded_web_tabs() {
    let local = [
        "about:blank",
        "chrome://newtab",
        "chrome://history",
        "chrome://bookmarks",
        "chrome://settings",
        "chrome://version",
        "chrome://downloads",
    ];
    assert!(accepts(&local));
    assert!(accepts(&["about:blank"; 15]));
    assert!(!accepts(&["about:blank"; 16]));
    assert!(accepts(&[
        "http://example.test/a",
        "chrome://version",
        "https://example.test/b"
    ]));
    for input in [
        "chrome://restore-session",
        "chrome://settings/",
        "chrome://history?extra",
        "chrome://other",
        "chrome://bookmarks\n",
        "about:blank#extra",
        "mg://settings",
        "about:history",
        "file:///tmp/example",
        "--script-worker",
    ] {
        assert!(!accepts(&[input]), "{input:?}");
    }
    let url = "https://example.test/";
    let longest = format!("{url}{}", "a".repeat(8191 - url.len()));
    assert!(accepts(&[&longest]));
    assert!(!accepts(&[&format!("{longest}a")]));
}
