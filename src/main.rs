//! Linux window/event-loop composition for the Mg components.
use mg_browser::platform::{self, script_worker};
use mg_browser::{COMPILED, REVISION, desktop, updater};
use mg_chassis::{Browser as App, JourneyOptions};
use std::error::Error;
#[global_allocator]
static ALLOCATOR: platform::worker_memory::WorkerAllocator =
    platform::worker_memory::WorkerAllocator;
fn main() -> Result<(), Box<dyn Error>> {
    // Worker dispatch must precede fonts, display, networking and debug-server setup.
    match std::env::args_os()
        .nth(1)
        .as_deref()
        .and_then(std::ffi::OsStr::to_str)
    {
        Some("--about") => {
            println!(
                "mgbrowser {}\nCompiled: {COMPILED}\nCommit: {REVISION}\nExperimental Preview : Apache-2.0",
                env!("CARGO_PKG_VERSION")
            );
            return Ok(());
        }
        Some("--update") => {
            println!("{}", updater::update(&std::env::current_exe()?)?);
            return Ok(());
        }
        Some("--version" | "-V") => {
            println!("mgbrowser {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        Some("--help" | "-h") => {
            println!(
                "Toolbar: Back, Forward, Refresh/Stop, Bookmark, Omnibox URL/Search, DevTools (</>), Menu.\nAlt+Left/Right: history; Ctrl+R/F5: refresh; Ctrl+Shift+R: hard reload; Esc: stop.\nCtrl+D: bookmark; Ctrl+Shift+O: bookmarks; Ctrl+Shift+B: bookmarks bar.\nCtrl+H: history; Ctrl+J: downloads; Ctrl+F / F3 / Shift+F3: find in page.\nCtrl+S: save page; Ctrl+U: view page source; Ctrl+Shift+Del: clear browsing data.\nHover a link for its URL; Ctrl+click, middle-click or right-click > Open link in new tab.\nRight-click > Inspect element, F12 or Ctrl+Shift+I: DevTools side panel.\nCtrl+Shift+C/J/E/P: Elements, Console, Network & Performance tabs.\n"
            );
            println!(
                "Ctrl+T: new tab; Ctrl+Shift+T: reopen closed tab; Ctrl+N: new window.\nCtrl+W: close tab; Ctrl+Shift+W: close window; Ctrl+1..9 / Ctrl+Tab: switch tabs; F11: fullscreen.\nInternal pages: chrome://newtab, chrome://history, chrome://bookmarks, chrome://downloads, chrome://settings, chrome://version.\nDrag tabs to reorder, detach into windows or split left/right; middle-click or right-click tabs.\nMenu > Settings: theme, browser size, search engine and bookmarks bar (saved automatically).\nSize defaults to the desktop DPI; Ctrl+plus/minus changes size, Ctrl+0 restores System.\nAlt+plus/minus/0 or Ctrl+Wheel zooms the current tab (25%..500%) without scaling chrome.\nMenu > About: version, compile time and commit.\n  --about                      Print build details\n  --update                     Check, verify and install a newer release\n  --restore-session            Reopen tabs saved from the previous desktop session\n  --no-auto-update             Disable background updates for this launch\nMGBROWSER_NO_AUTO_UPDATE=1 also disables background checks.\n"
            );
            println!(
                "mgbrowser {} : Experimental Preview\nUsage: mgbrowser [URL] [OPTIONS]\nExample: mgbrowser https://example.com/\n\n  --user-data-dir DIR           Keep desktop settings and browsing data in DIR\n  --profile [URL]              Profile page load, external scripts, and render cache\n  --disable-scripts             Disable isolated Boa page JavaScript\n  --enable-scripts              Explicitly enable isolated Boa page JavaScript (default)\n  --remote-debugging-port PORT  Enable partial loopback CDP (0: free port)\n  --script-worker-selftest      Check restricted worker isolation\n  --version                    Print version\n  --help                       Show this help\n\nRequires Linux x86_64, X11/XWayland and a DejaVu/Liberation font.\nSet MGBROWSER_FONT to a TrueType/OpenType font file if needed.\nCtrl+L address; Enter navigate; Tab fields; Alt+Left back; wheel scroll.\nModern-web compatibility is poor. Do not use for sensitive browsing.",
                env!("CARGO_PKG_VERSION")
            );
            return Ok(());
        }
        Some("--script-worker") => script_worker::worker_entry(),
        Some("--script-session") => script_worker::session_entry(),
        Some("--script-session-interactive") => script_worker::interactive_session_entry(),
        #[cfg(all(
            feature = "legacy-test-engine",
            target_os = "linux",
            target_arch = "x86_64"
        ))]
        Some("--legacy-script-worker") => script_worker::legacy_worker_entry(),
        #[cfg(all(
            feature = "legacy-test-engine",
            target_os = "linux",
            target_arch = "x86_64"
        ))]
        Some("--legacy-script-session") => script_worker::legacy_session_entry(),
        Some("--script-session-selftest") => {
            script_worker::session_selftest()?;
            return Ok(());
        }
        Some("--script-worker-selftest") => {
            script_worker::selftest()?;
            return Ok(());
        }
        Some("--script-selftest") => {
            script_worker::selftest()?;
            script_worker::session_selftest()?;
            return Ok(());
        }
        _ => {}
    }
    let session = mg_chassis::net::Session::new();
    let mut scripts_enabled = true;
    let mut journey = JourneyOptions::default();
    let executable = std::env::current_exe()?;
    let mut auto_update = updater::automatic_enabled(&executable);
    let args: Vec<_> = std::env::args_os()
        .skip(1)
        .map(|s| {
            s.into_string()
                .map_err(|_| "Expected UTF-8 command-line arguments")
        })
        .collect::<Result<_, _>>()?;
    let value_arg = |i: usize| {
        args.get(i)
            .filter(|s| s.as_str() != "--user-data-dir" && !s.starts_with("--user-data-dir="))
    };
    let automation_mode = args.iter().any(|arg| {
        matches!(
            arg.as_str(),
            "--remote-debugging-pipe"
                | "--headless"
                | "--no-startup-window"
                | "--enable-automation"
                | "--user-data-dir"
        ) || arg.starts_with("--headless=")
            || arg.starts_with("--user-data-dir=")
    });
    let mut initial = "https://example.com/".to_string();
    let mut has_initial_url = false;
    let mut restart_scripts = true;
    let mut interactive_script_flag = false;
    let mut restore_tabs = Vec::new();
    let mut restore_session = false;
    let mut user_data_dir: Option<std::path::PathBuf> = None;
    let mut debug_port: Option<u16> = None;
    let mut remote_debugging_pipe = false;
    let mut headless = false;
    let mut no_startup_window = false;
    let mut profile_mode = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--no-auto-update" => auto_update = false,
            "--restore-session" => restore_session = true,
            "--remote-debugging-pipe" => remote_debugging_pipe = true,
            "--interactive-script-profile" => interactive_script_flag = true,
            "--headless" => headless = true,
            value if value.starts_with("--headless=") => {
                headless = value != "--headless=false" && value != "--headless=0";
            }
            "--no-startup-window" => no_startup_window = true,
            "--enable-automation" => {}
            "--user-data-dir" => {
                i += 1;
                let dir = args
                    .get(i)
                    .filter(|s| !s.is_empty() && !s.starts_with('-'))
                    .ok_or("--user-data-dir requires a directory")?;
                user_data_dir = Some(dir.into());
            }
            value if value.starts_with("--user-data-dir=") => {
                let dir = value.strip_prefix("--user-data-dir=").unwrap();
                if dir.is_empty() {
                    return Err("--user-data-dir requires a directory".into());
                }
                user_data_dir = Some(dir.into());
            }
            "--profile" => {
                profile_mode = true;
                if let Some(next) = args.get(i + 1)
                    && !next.starts_with('-')
                {
                    initial = next.clone();
                    has_initial_url = true;
                    i += 1;
                }
            }
            "--restore-tab" => {
                i += 1;
                let url = args.get(i).ok_or("--restore-tab requires an HTTP(S) URL")?;
                if restore_tabs.len() >= 15
                    || url.len() > 8191
                    || !(url.starts_with("http://") || url.starts_with("https://"))
                    || url.chars().any(char::is_control)
                {
                    return Err("Restore supports at most 16 tabs with bounded HTTP(S) URLs".into());
                }
                restore_tabs.push(url.clone());
            }
            "--enable-scripts" => {
                scripts_enabled = true;
                restart_scripts = true;
            }
            #[cfg(feature = "legacy-test-engine")]
            "--legacy-page-tests" => script_worker::use_legacy_for_tests(),
            "--disable-scripts" => {
                scripts_enabled = false;
                restart_scripts = false;
            }
            "--remote-debugging-port" => {
                i += 1;
                debug_port = Some(
                    args.get(i)
                        .ok_or("--remote-debugging-port requires a port")?
                        .parse()?,
                );
            }
            value if value.starts_with("--remote-debugging-port=") => {
                debug_port = Some(value.split_once('=').unwrap().1.parse()?);
            }
            "--smoke-search" => {
                i += 1;
                journey.query = Some(
                    value_arg(i)
                        .ok_or("--smoke-search requires a query")?
                        .clone(),
                );
            }
            "--smoke-events" => {
                journey.events = true;
                journey.query = Some("Rust & café".into());
            }
            "--exit-after-smoke" => journey.exit_after = true,
            "--evidence-dir" => {
                i += 1;
                journey.evidence_dir = value_arg(i)
                    .ok_or("--evidence-dir requires a directory")?
                    .clone();
            }
            "--help" => {
                println!(
                    "mgbrowser [URL] [--profile] [--disable-scripts | --enable-scripts] [--remote-debugging-port PORT] [--smoke-search QUERY | --smoke-events] [--exit-after-smoke] [--evidence-dir DIR]\nBoa page JavaScript runs in a restricted worker by default; see docs/BOA.md.\nCDP is opt-in, loopback-only, partial; port 0 selects an available port. See docs/CDP.md.\nCtrl+L address; Enter navigate/submit; Tab fields; mouse click links; wheel scroll; Alt+Left back.\nRequires X11/XWayland and a font file (MGBROWSER_FONT can override)."
                );
                return Ok(());
            }
            value if automation_mode && value.starts_with("--") => {}
            value if value.starts_with('-') => {
                return Err(format!("Unknown option: {value}").into());
            }
            value => {
                initial = value.to_string();
                has_initial_url = true;
            }
        }
        i += 1;
    }
    let use_interactive_scripts = interactive_script_flag
        || (!automation_mode
            && debug_port.is_none()
            && !remote_debugging_pipe
            && journey.query.is_none()
            && !journey.events
            && !journey.exit_after);
    let script_runtime = if use_interactive_scripts {
        platform::LinuxScripts::interactive()
    } else {
        platform::LinuxScripts::default()
    };
    let mut app = App::new_with_session(
        platform::load_fonts()?,
        std::sync::Arc::new(script_runtime),
        session.clone(),
    );
    app.set_scripts_enabled(scripts_enabled);
    app.set_build_info(env!("CARGO_PKG_VERSION"), COMPILED, REVISION);
    if profile_mode {
        app.navigate(initial, None, true);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while app.is_loading() {
            if std::time::Instant::now() >= deadline {
                return Err(format!("Profile navigation timed out: {}", app.status()).into());
            }
            app.poll();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let _ = app.paint();
        let uncached = app.performance_profile().last_frame.clone();
        if !app.last_load_succeeded() {
            println!("{}", app.performance_report());
            return Err(format!("Profile navigation failed: {}", app.status()).into());
        }
        let initial_scroll = app.scroll_position();
        app.scroll_by(120);
        let _ = app.paint();
        let scroll_cached = app.performance_profile().last_frame.clone();
        let did_scroll = app.scroll_position() != initial_scroll;
        app.request_redraw();
        let _ = app.paint();
        let ui_cached = app.performance_profile().last_frame.clone();
        println!("{}", app.performance_report());
        println!(
            "Repaint Benchmark (complete Browser paints, including composition/chrome):\n  Initial paint [{}]: {:.2} ms (style {:.2} ms, layout {:.2} ms, paint {:.2} ms)\n  Scroll attempt [{}; {}]: {:.2} ms (style {:.2} ms, layout {:.2} ms, paint {:.2} ms)\n  UI redraw [{}]: {:.2} ms\nStatus: {}",
            uncached.cache_label(),
            uncached.total_ms,
            uncached.style_ms,
            uncached.layout_ms,
            uncached.paint_ms,
            if did_scroll {
                "position changed"
            } else {
                "no movement: page fits viewport"
            },
            scroll_cached.cache_label(),
            scroll_cached.total_ms,
            scroll_cached.style_ms,
            scroll_cached.layout_ms,
            scroll_cached.paint_ms,
            ui_cached.cache_label(),
            ui_cached.total_ms,
            app.status()
        );
        return Ok(());
    }
    let abs_user_data_dir = user_data_dir.map(std::path::absolute).transpose()?;
    let allow_default_profile = !headless || std::env::var_os("XDG_CONFIG_HOME").is_some();
    use mg_browser::{local_storage::LocalStorageStore, session_store::SessionStore};
    if abs_user_data_dir.is_some() || allow_default_profile {
        let store = std::sync::Arc::new(
            abs_user_data_dir
                .as_ref()
                .map_or_else(LocalStorageStore::user, |dir| {
                    LocalStorageStore::at_path(dir.join("local_storage.json"))
                }),
        );
        if let Ok(snapshot) = store.load() {
            session.load_local_storage_snapshot(snapshot);
        }
        session.set_storage_persistence(Some(store));
    }
    let mut previous_session = if abs_user_data_dir.is_some() || allow_default_profile {
        abs_user_data_dir
            .as_ref()
            .map_or_else(SessionStore::user, |dir| {
                SessionStore::at_path(dir.join("session.json"))
            })
            .load()
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    if restore_session && !previous_session.is_empty() {
        let saved = std::mem::take(&mut previous_session);
        let mut iter = saved.into_iter();
        if !has_initial_url && let Some(first) = iter.next() {
            initial = first.url;
            has_initial_url = true;
        }
        let available = 15 - restore_tabs.len();
        restore_tabs.extend(iter.by_ref().take(available).map(|tab| tab.url));
        previous_session.extend(iter);
    }
    // Test journeys/CDP are deterministic and never initiate unattended updates.
    if journey.query.is_some() || debug_port.is_some() || automation_mode {
        auto_update = false;
    }
    app.configure_journey(journey);
    desktop::run_with_data_dir(
        app,
        desktop::Options {
            initial,
            has_initial_url,
            restore_tabs,
            previous_session,
            executable,
            scripts: restart_scripts,
            interactive_scripts: use_interactive_scripts,
            auto_update,
            debug_port,
            remote_debugging_pipe,
            headless,
            no_startup_window,
            session,
        },
        abs_user_data_dir.as_deref(),
    )
}
