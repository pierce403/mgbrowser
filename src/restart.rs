//! User-requested relaunch of the installed executable, not the running inode.
use std::{
    path::Path,
    process::{Child, Command},
};

/// Preserve launch policy and reopen the committed page with a fresh session.
/// Debug ports and test-journey arguments are deliberately not replayed.
pub fn launch(target: &Path, url: &str, scripts: bool, auto_update: bool) -> Result<Child, String> {
    launch_tabs(target, &[url.to_owned()], scripts, auto_update)
}

/// Reopen committed pages in a single window. Live sessions and pane placement
/// are deliberately not serialized. Arguments never pass through a shell.
pub fn launch_tabs(
    target: &Path,
    urls: &[String],
    scripts: bool,
    auto_update: bool,
) -> Result<Child, String> {
    launch_in_profile(target, urls, scripts, auto_update, None)
}

pub(crate) fn launch_in_profile(
    target: &Path,
    urls: &[String],
    scripts: bool,
    auto_update: bool,
    data_dir: Option<&Path>,
) -> Result<Child, String> {
    restart_command(target, urls, scripts, auto_update, data_dir)?
        .spawn()
        .map_err(|e| format!("Restart failed; this window remains open: {e}"))
}

// Do not turn a local tab into a network request when restarting.
pub(crate) fn committed_url(url: &str) -> &str {
    use mg_chassis::omnibox::InternalPage;
    if url.starts_with("http://") || url.starts_with("https://") {
        url
    } else {
        InternalPage::parse(url)
            .unwrap_or(InternalPage::Blank)
            .canonical_url()
    }
}

/// Admit only bounded web addresses and the exact built-in page names.
pub fn valid_tab_url(url: &str) -> bool {
    url.len() <= 8191 && !url.chars().any(char::is_control) && committed_url(url) == url
}

fn restart_command(
    target: &Path,
    urls: &[String],
    scripts: bool,
    auto_update: bool,
    data_dir: Option<&Path>,
) -> Result<Command, String> {
    if !target.is_absolute() {
        return Err("Restart target must be an absolute executable path".into());
    }
    if urls.is_empty() || urls.len() > 16 {
        return Err("Restart requires between 1 and 16 committed pages".into());
    }
    if !urls.iter().all(|url| valid_tab_url(url)) {
        return Err("Restart requires HTTP(S) or built-in URLs of at most 8191 bytes".into());
    }
    let mut command = Command::new(target);
    command.arg(&urls[0]);
    for url in &urls[1..] {
        command.args(["--restore-tab", url]);
    }
    if scripts {
        command.arg("--enable-scripts");
    } else {
        command.arg("--disable-scripts");
    }
    if !auto_update {
        command.arg("--no-auto-update");
    }
    if let Some(dir) = data_dir {
        let name = dir
            .to_str()
            .ok_or("Restart requires a UTF-8 profile directory")?;
        command.arg("--user-data-dir").arg(name);
    }
    Ok(command)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_invalid_target_and_option_like_urls_without_launching() {
        assert!(launch(Path::new("mgbrowser"), "https://example.com/", false, false).is_err());
        assert!(
            launch(
                Path::new("/missing-mgbrowser"),
                "--script-worker",
                false,
                false
            )
            .is_err()
        );
        assert!(
            launch(
                Path::new("/missing-mgbrowser"),
                "https://example.com/",
                false,
                false
            )
            .unwrap_err()
            .contains("remains open")
        );
    }

    #[test]
    fn preserves_all_tab_urls_and_policy_as_literal_arguments() {
        let urls = vec![
            "https://example.com/?q=a&x=1".into(),
            "about:blank".into(),
            "chrome://history".into(),
            "http://localhost:7878/search?q=Rust%20%26%20caf%C3%A9".into(),
            "https://example.com/quote'and;semicolon".into(),
        ];
        let command =
            restart_command(Path::new("/tmp/mgbrowser"), &urls, true, false, None).unwrap();
        let args: Vec<_> = command
            .get_args()
            .map(|arg| arg.to_str().unwrap())
            .collect();
        assert_eq!(
            args,
            vec![
                urls[0].as_str(),
                "--restore-tab",
                urls[1].as_str(),
                "--restore-tab",
                urls[2].as_str(),
                "--restore-tab",
                urls[3].as_str(),
                "--restore-tab",
                urls[4].as_str(),
                "--enable-scripts",
                "--no-auto-update",
            ]
        );
        assert!(!args.iter().any(|arg| arg.contains("remote-debugging")));

        let dir = Path::new("/tmp/selected = profile");
        let selected =
            restart_command(Path::new("/tmp/mgbrowser"), &urls, true, false, Some(dir)).unwrap();
        let mut expected = args;
        expected.extend(["--user-data-dir", dir.to_str().unwrap()]);
        assert!(selected.get_args().eq(expected));
        use std::os::unix::ffi::OsStrExt;
        let invalid = Path::new(std::ffi::OsStr::from_bytes(b"/tmp/\xff"));
        assert!(
            restart_command(
                Path::new("/tmp/mgbrowser"),
                &urls,
                true,
                false,
                Some(invalid)
            )
            .is_err()
        );
    }

    #[test]
    fn rejects_invalid_tab_sets_before_spawning() {
        let target = Path::new("/tmp/mgbrowser");
        for urls in [
            vec!["chrome://restore-session".into()],
            vec!["about:blank?x".into()],
            vec!["file:///tmp/test".into()],
            vec![],
            vec!["https://example.com/".into(); 17],
            vec!["https://example.com/".into(), "--script-worker".into()],
            vec![format!("https://example.com/{}", "x".repeat(8192))],
            vec!["https://example.com/\0".into()],
            vec!["https://example.com/\n".into()],
        ] {
            assert!(restart_command(target, &urls, false, true, None).is_err());
        }
        let valid = vec!["https://example.com/".into(); 16];
        assert!(restart_command(target, &valid, false, true, None).is_ok());
    }
}
