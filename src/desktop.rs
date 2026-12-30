//! Native desktop composition. Engine state remains in Chassis.
use crate::{
    platform,
    settings::{Preferences, Settings},
    updater,
    workspace::{Limits, PaneId, Removed, Side, TabId, WindowId, Workspace},
};
use mg_chassis::{Browser as App, BrowserCdp, ColorScheme, TargetAction, TargetOutcome};
use mg_sparkle::paint::{Canvas, Fonts};
use std::{
    collections::BTreeMap,
    error::Error,
    path::PathBuf,
    thread,
    time::{Duration, Instant},
};
use x11rb::{
    connection::Connection,
    protocol::{Event, xproto::*},
    rust_connection::RustConnection,
    wrapper::ConnectionExt as _,
};

type PasteTarget = (TabId, mg_chassis::PasteDestination);

pub struct Options {
    pub initial: String,
    pub has_initial_url: bool,
    pub restore_tabs: Vec<String>,
    pub previous_session: Vec<mg_chassis::SessionTab>,
    pub executable: PathBuf,
    pub scripts: bool,
    pub interactive_scripts: bool,
    pub auto_update: bool,
    pub debug_port: Option<u16>,
    pub remote_debugging_pipe: bool,
    pub headless: bool,
    pub no_startup_window: bool,
    pub session: mg_chassis::net::Session,
}

const BG: u32 = 0xfafbf8;
const STRIP: u32 = 34;
const DIVIDER: u32 = 6;
const TAB_LIMIT: &str = "Maximum 16 tabs reached. Close a tab first.";

#[derive(Clone, Copy)]
struct NativeWindow {
    xid: u32,
    gc: u32,
    width: u32,
    height: u32,
    scale: u16,
    theme: Option<ColorScheme>,
    dirty: bool,
}

struct Atoms {
    protocols: u32,
    close: u32,
    theme: u32,
    utf8: u32,
    icon: u32,
    icon_data: Vec<u32>,
    wm_state: u32,
    fullscreen: u32,
}

#[derive(Clone, Copy)]
struct TabContextMenu {
    window: WindowId,
    pane: PaneId,
    tab: TabId,
    x: i32,
    y: i32,
}

const TAB_MENU_ITEMS: [&str; 6] = [
    "New tab",
    "Duplicate tab",
    "Reload",
    "Close tab",
    "Close other tabs",
    "Reopen closed tab",
];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum DropTarget {
    Strip(PaneId, usize),
    Edge(WindowId, Side),
}

struct Drag {
    tab: TabId,
    start: (i16, i16),
    moving: bool,
    target: Option<DropTarget>,
}

#[derive(Clone, Copy)]
struct PaneRect {
    pane: PaneId,
    x: u32,
    width: u32,
    top: u32,
    height: u32,
}

struct Desktop {
    space: Workspace<App>,
    root: u32,
    native: BTreeMap<WindowId, NativeWindow>,
    initial_tab: TabId,
    strip: bool,
    drag: Option<Drag>,
    fonts: Fonts,
    system_theme: ColorScheme,
    system_scale: u16,
    scripts: bool,
    interactive_scripts: bool,
    session: mg_chassis::net::Session,
    notice: Option<(String, Instant)>,
    titles: BTreeMap<TabId, String>,
    closed_tabs: Vec<String>,
    previous_session: Vec<mg_chassis::SessionTab>,
    tab_menu: Option<TabContextMenu>,
}

enum TargetHostError {
    Rejected(String),
    Native(String),
}

fn target_name(initial: TabId, tab: TabId) -> String {
    if tab == initial {
        "page-1".into()
    } else {
        format!("page-{}", tab.get())
    }
}

fn target_tab<T>(space: &Workspace<T>, initial: TabId, target: &str) -> Result<TabId, String> {
    space
        .tabs()
        .find_map(|(tab, _)| (target_name(initial, tab) == target).then_some(tab))
        .ok_or_else(|| "Unknown or closed target".into())
}

fn closable_target<T>(space: &Workspace<T>, initial: TabId, target: &str) -> Result<TabId, String> {
    let tab = target_tab(space, initial, target)?;
    if space.tabs().count() == 1 {
        return Err("Closing the last native tab is not supported through CDP".into());
    }
    Ok(tab)
}

impl Desktop {
    fn create_native(
        &self,
        conn: &RustConnection,
        atoms: &Atoms,
        screen_num: usize,
        size: (u32, u32),
        position: (i16, i16),
    ) -> Result<NativeWindow, Box<dyn Error>> {
        let screen = &conn.setup().roots[screen_num];
        let window = conn.generate_id()?;
        let gc = conn.generate_id()?;
        conn.create_window(
            screen.root_depth,
            window,
            screen.root,
            position.0.clamp(
                0,
                u32::from(screen.width_in_pixels)
                    .saturating_sub(size.0)
                    .min(i16::MAX as u32) as i16,
            ),
            position.1.clamp(
                0,
                u32::from(screen.height_in_pixels)
                    .saturating_sub(size.1)
                    .min(i16::MAX as u32) as i16,
            ),
            size.0 as u16,
            size.1 as u16,
            0,
            WindowClass::INPUT_OUTPUT,
            0,
            &CreateWindowAux::new().background_pixel(BG).event_mask(
                EventMask::EXPOSURE
                    | EventMask::STRUCTURE_NOTIFY
                    | EventMask::KEY_PRESS
                    | EventMask::BUTTON_PRESS
                    | EventMask::BUTTON_RELEASE
                    | EventMask::POINTER_MOTION
                    | EventMask::LEAVE_WINDOW
                    | EventMask::FOCUS_CHANGE,
            ),
        )?
        .check()?;
        let mut gc_created = false;
        let configure = (|| -> Result<(), Box<dyn Error>> {
            conn.change_property8(
                PropMode::REPLACE,
                window,
                AtomEnum::WM_CLASS,
                AtomEnum::STRING,
                b"mgbrowser\0mgbrowser\0",
            )?;
            conn.change_property32(
                PropMode::REPLACE,
                window,
                atoms.protocols,
                AtomEnum::ATOM,
                &[atoms.close],
            )?;
            conn.change_property32(
                PropMode::REPLACE,
                window,
                atoms.icon,
                AtomEnum::CARDINAL,
                &atoms.icon_data,
            )?;
            conn.create_gc(gc, window, &CreateGCAux::new())?.check()?;
            gc_created = true;
            conn.map_window(window)?.check()?;
            conn.flush()?;
            Ok(())
        })();
        if let Err(error) = configure {
            if gc_created {
                let _ = conn.free_gc(gc);
            }
            let _ = conn.destroy_window(window);
            return Err(error);
        }
        eprintln!("WINDOW id={window} pid={}", std::process::id());
        Ok(NativeWindow {
            xid: window,
            gc,
            width: size.0,
            height: size.1,
            scale: 100,
            theme: None,
            dirty: true,
        })
    }

    fn window_id(&self, xid: u32) -> Option<WindowId> {
        self.native
            .iter()
            .find_map(|(&id, window)| (window.xid == xid).then_some(id))
    }

    fn active_in(&self, window: WindowId) -> TabId {
        let state = self.space.window(window).unwrap();
        self.space.pane(state.focused_pane()).unwrap().active()
    }

    fn rects(&self, window: WindowId) -> Vec<PaneRect> {
        let native = self.native[&window];
        let groups = self.space.window(window).unwrap().panes();
        let top = if self.strip {
            scaled_dimension(STRIP, native.scale)
        } else {
            0
        };
        let divider = if groups.len() == 2 {
            scaled_dimension(DIVIDER, native.scale)
        } else {
            0
        };
        let available = native.width.saturating_sub(divider);
        groups
            .iter()
            .enumerate()
            .map(|(index, pane)| {
                let x = if index == 0 {
                    0
                } else {
                    available / 2 + divider
                };
                let width = if groups.len() == 1 {
                    native.width
                } else if index == 0 {
                    available / 2
                } else {
                    available - available / 2
                };
                PaneRect {
                    pane: pane.id(),
                    x,
                    width,
                    top,
                    height: native.height.saturating_sub(top),
                }
            })
            .collect()
    }

    fn dirty_all(&mut self) {
        for window in self.native.values_mut() {
            window.dirty = true;
        }
    }

    fn notify(&mut self, message: impl Into<String>) {
        let message = message.into();
        eprintln!("WORKSPACE: {message}");
        self.notice = Some((message, Instant::now() + Duration::from_secs(6)));
        self.dirty_all();
    }

    fn clear_saved_data(
        &mut self,
        storage: Result<(), String>,
        history: &crate::history::HistoryStore,
        session_store: &crate::session_store::SessionStore,
    ) -> String {
        let mut failed = Vec::new();
        if history
            .apply_batch(&[mg_chassis::history::HistoryChange::ClearAll])
            .is_err()
        {
            failed.push("history");
        }
        if storage.is_err() {
            failed.push("local storage");
        }
        if session_store.clear().is_err() {
            failed.push("session");
        }
        self.previous_session.clear();
        self.closed_tabs.clear();
        for (_, app) in self.space.tabs_mut() {
            // The clear precedes the next input and poll. Discard older
            // queued visits and the ClearAll we have just handled.
            app.take_history_changes();
            app.set_browsing_history(Vec::new());
            app.set_downloads(Vec::new());
            app.set_previous_session(Vec::new());
            app.refresh_current_internal_page();
        }
        if failed.is_empty() {
            "Cleared history, cookies, local storage, session and download list".into()
        } else {
            format!("Could not clear saved {}", failed.join(", "))
        }
    }

    fn cancel_input(&mut self) {
        for (_, app) in self.space.tabs_mut() {
            app.cancel_pointer_input();
        }
    }

    fn focus_window(&mut self, window: WindowId) -> Result<(), crate::workspace::Error> {
        let pane = self
            .space
            .window(window)
            .ok_or(crate::workspace::Error::UnknownWindow)?
            .focused_pane();
        // A release delivered after native focus moves must not activate a press
        // in the old page. Same-window grab/ungrab notifications preserve it.
        if self.space.focused_window() != Some(window) {
            self.cancel_input();
        }
        self.space.focus_pane(pane)
    }

    fn queue_clipboard(
        &mut self,
        conn: &RustConnection,
        clipboard: &mut platform::clipboard::X11Clipboard<PasteTarget>,
    ) -> Result<(), Box<dyn Error>> {
        let active = self.space.active_tab();
        for (id, app) in self.space.tabs_mut() {
            if let Some(update) = app.take_clipboard_update() {
                clipboard.apply_update(conn, update)?;
            }
            if let Some(req) = app.take_paste_request()
                && Some(id) == active
                && let Some((_, text, and_go)) =
                    clipboard.queue_paste(conn, (id, app.paste_destination()), req)?
            {
                app.complete_paste(&text, and_go);
            }
        }
        Ok(())
    }

    fn accepts_paste(&mut self, (tab, destination): PasteTarget) -> bool {
        self.space.active_tab() == Some(tab)
            && self
                .space
                .get_mut(tab)
                .is_some_and(|app| app.paste_destination() == destination)
    }

    fn deliver_paste(&mut self, result: Option<(PasteTarget, String, bool)>) {
        if let Some((target, text, and_go)) = result
            && self.accepts_paste(target)
        {
            self.space
                .get_mut(target.0)
                .unwrap()
                .complete_paste(&text, and_go);
        }
    }

    fn cancel_drag(&mut self, conn: &RustConnection) -> Result<(), Box<dyn Error>> {
        if self.drag.take().is_some() {
            conn.ungrab_pointer(x11rb::CURRENT_TIME)?;
            self.dirty_all();
        }
        self.cancel_input();
        Ok(())
    }

    fn sync_geometry(&mut self, conn: &RustConnection) -> Result<(), Box<dyn Error>> {
        let count = self.space.tabs().count();
        if count < self.space.limits().tabs
            && self
                .notice
                .as_ref()
                .is_some_and(|(text, _)| text == TAB_LIMIT)
        {
            self.notice = None;
        }
        for (_, app) in self.space.tabs_mut() {
            app.set_restart_tab_count(count);
        }
        let ids = self.native.keys().copied().collect::<Vec<_>>();
        for id in ids {
            let scale = self
                .space
                .get(self.active_in(id))
                .unwrap()
                .effective_scale_percent();
            let groups = self.space.window(id).unwrap().panes().len() as u32;
            let native = self.native.get_mut(&id).unwrap();
            native.scale = scale;
            let min_width = scaled_dimension(360 * groups + DIVIDER * (groups - 1), scale);
            let min_height = scaled_dimension(240 + if self.strip { STRIP } else { 0 }, scale);
            // Real split groups must each retain Chassis's complete 360px toolbar.
            if groups > 1 && (native.width < min_width || native.height < min_height) {
                native.width = native.width.max(min_width).min(4800);
                native.height = native.height.max(min_height).min(3600);
                conn.configure_window(
                    native.xid,
                    &ConfigureWindowAux::new()
                        .width(native.width)
                        .height(native.height),
                )?;
            }
            x11rb::properties::WmSizeHints {
                min_size: Some((min_width as i32, min_height as i32)),
                max_size: Some((4800, 3600)),
                ..Default::default()
            }
            .set_normal_hints(conn, native.xid)?;
            native.dirty = true;
            for rect in self.rects(id) {
                let tabs = self.space.pane(rect.pane).unwrap().tabs().to_vec();
                for tab in tabs {
                    self.space
                        .get_mut(tab)
                        .unwrap()
                        .resize_surface(rect.width, rect.height);
                }
            }
            eprintln!(
                "TABS window={} groups={} count={count}",
                self.native[&id].xid, groups
            );
        }
        Ok(())
    }

    fn record_closed_url(&mut self, url: &str) {
        if (url.starts_with("http://")
            || url.starts_with("https://")
            || url.starts_with("chrome://"))
            && url != "chrome://newtab"
        {
            if self.closed_tabs.len() >= 32 {
                self.closed_tabs.remove(0);
            }
            self.closed_tabs.push(url.to_string());
        }
    }

    fn fresh_tab(
        &mut self,
        pane: PaneId,
        url: Option<String>,
        bookmarks: &crate::bookmarks::BookmarkStore,
        conn: &RustConnection,
    ) -> Result<(), Box<dyn Error>> {
        self.fresh_tab_with_focus(pane, url, true, bookmarks, conn)
            .map(|_| ())
    }

    fn fresh_tab_with_focus(
        &mut self,
        pane: PaneId,
        url: Option<String>,
        activate: bool,
        bookmarks: &crate::bookmarks::BookmarkStore,
        conn: &RustConnection,
    ) -> Result<bool, Box<dyn Error>> {
        if self.space.tabs().count() >= self.space.limits().tabs {
            self.notify(TAB_LIMIT);
            return Ok(false);
        }
        let app = match self.tab_payload(bookmarks, false, false) {
            Ok(app) => app,
            Err(error) => {
                self.notify(format!("Cannot create tab: {error}"));
                return Ok(false);
            }
        };
        self.cancel_drag(conn)?;
        match self.insert_tab_with_focus(pane, app, url, activate) {
            Ok(_) => {
                self.sync_geometry(conn)?;
                Ok(true)
            }
            Err(error) => {
                self.notify(error.to_string());
                Ok(false)
            }
        }
    }

    fn fresh_window(
        &mut self,
        url: Option<String>,
        bookmarks: &crate::bookmarks::BookmarkStore,
        conn: &RustConnection,
        atoms: &Atoms,
        screen_num: usize,
    ) -> Result<(), Box<dyn Error>> {
        if self.space.tabs().count() >= self.space.limits().tabs {
            self.notify(TAB_LIMIT);
            return Ok(());
        }
        if self.space.windows().count() >= self.space.limits().windows {
            self.notify("Maximum 4 windows reached; close a window first");
            return Ok(());
        }
        let app = match self.tab_payload(bookmarks, false, false) {
            Ok(app) => app,
            Err(error) => {
                self.notify(format!("Cannot create window: {error}"));
                return Ok(());
            }
        };
        self.cancel_drag(conn)?;
        let size = self
            .space
            .focused_window()
            .and_then(|w| self.native.get(&w))
            .map(|n| (n.width, n.height))
            .unwrap_or((1024, 720));
        let native = self.create_native(conn, atoms, screen_num, size, (72, 72))?;
        match self.space.open_window(app) {
            Ok(opened) => {
                if let Some(url) = url {
                    self.space
                        .get_mut(opened.tab)
                        .unwrap()
                        .navigate(url, None, true);
                }
                self.native.insert(opened.window, native);
                self.sync_geometry(conn)?;
            }
            Err(rejected) => {
                conn.destroy_window(native.xid)?;
                conn.free_gc(native.gc)?;
                self.notify(rejected.error.to_string());
            }
        }
        Ok(())
    }

    fn reopen_closed_tab(
        &mut self,
        pane: PaneId,
        bookmarks: &crate::bookmarks::BookmarkStore,
        conn: &RustConnection,
    ) -> Result<(), Box<dyn Error>> {
        let Some(url) = self.closed_tabs.last().cloned() else {
            self.notify("No recently closed tabs");
            return Ok(());
        };
        if self.fresh_tab_with_focus(pane, Some(url), true, bookmarks, conn)? {
            self.closed_tabs.pop();
        }
        Ok(())
    }

    fn session_tabs(&self) -> Vec<mg_chassis::SessionTab> {
        self.space
            .windows()
            .flat_map(|(_, window)| window.panes())
            .flat_map(|pane| pane.tabs())
            .filter_map(|&tab| {
                let page = self.space.get(tab)?;
                // Keep the displayed page until a new document commits.
                crate::session_store::sanitize_session_tab(page.page_url(), &page.visible_title())
            })
            .take(crate::session_store::MAX_SESSION_TABS)
            .collect()
    }

    // Only a tab that actually starts reopening consumes a saved entry.
    // Leave the suffix available in every window if we hit a tab limit.
    fn restore_session(
        &mut self,
        tab: TabId,
        mut open: impl FnMut(&mut Self, String, bool) -> Result<bool, Box<dyn Error>>,
    ) -> Result<(), Box<dyn Error>> {
        let mut opened = 0;
        while let Some(saved) = self.previous_session.get(opened) {
            let url = saved.url.clone();
            let page = self.space.get_mut(tab).unwrap();
            if opened == 0
                && !page.is_loading()
                && matches!(page.page_url(), "chrome://newtab" | "about:blank")
            {
                page.navigate(url, None, true);
                if !page.is_loading() {
                    break;
                }
            } else if !open(self, url, opened == 0)? {
                break;
            }
            opened += 1;
        }
        self.previous_session.drain(..opened);
        for (_, page) in self.space.tabs_mut() {
            page.set_previous_session(self.previous_session.clone());
        }
        if self.previous_session.is_empty() {
            self.notify(format!(
                "Restored {opened} tab{} from previous session",
                if opened == 1 { "" } else { "s" }
            ));
        } else if self.space.tabs().count() == self.space.limits().tabs {
            self.notify("Close a tab and choose Restore session again.");
        }
        Ok(())
    }

    fn toggle_fullscreen(
        &self,
        window: WindowId,
        conn: &RustConnection,
        atoms: &Atoms,
    ) -> Result<(), Box<dyn Error>> {
        let Some(native) = self.native.get(&window) else {
            return Ok(());
        };
        let event = ClientMessageEvent::new(
            32,
            native.xid,
            atoms.wm_state,
            [2, atoms.fullscreen, 0, 1, 0],
        );
        conn.send_event(
            false,
            self.root,
            EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
            event,
        )?;
        conn.flush()?;
        Ok(())
    }

    fn tab_payload(
        &self,
        bookmarks: &crate::bookmarks::BookmarkStore,
        blank: bool,
        debugging: bool,
    ) -> Result<App, String> {
        let fonts = self.fonts.for_new_page();
        let active = self
            .space
            .active_tab()
            .and_then(|tab| self.space.get(tab))
            .ok_or("No active native tab")?;
        let mut app = tab_with_session(fonts, &self.session, self.interactive_scripts, blank);
        app.set_theme_preference(active.theme_preference());
        app.set_scale_preference(active.scale_preference());
        app.set_search_engine(active.search_engine());
        app.set_bookmarks_bar(active.bookmarks_bar());
        app.set_browsing_history(active.browsing_history().to_vec());
        // Only the originating tab owns the active fetch. It might close
        // before the next result, so never copy its in-progress placeholder.
        app.set_downloads(
            active
                .downloads()
                .iter()
                .filter(|row| row.state != mg_chassis::downloads::DownloadState::InProgress)
                .cloned()
                .collect(),
        );
        app.set_previous_session(self.previous_session.clone());
        app.set_system_theme(self.system_theme);
        app.set_system_scale(self.system_scale);
        app.set_scripts_enabled(self.scripts);
        app.set_debugging(debugging);
        app.set_host_clipboard_enabled(true);
        load_bookmarks(&mut app, bookmarks);
        Ok(app)
    }

    fn insert_tab(
        &mut self,
        pane: PaneId,
        app: App,
        url: Option<String>,
    ) -> Result<TabId, crate::workspace::Error> {
        self.insert_tab_with_focus(pane, app, url, true)
    }

    fn insert_tab_with_focus(
        &mut self,
        pane: PaneId,
        app: App,
        url: Option<String>,
        activate: bool,
    ) -> Result<TabId, crate::workspace::Error> {
        let tab = if activate {
            self.space.open_tab(pane, app)
        } else {
            self.space.open_background_tab(pane, app)
        }
        .map_err(|error| error.error)?;
        // Ownership and permissions precede any request or worker startup.
        if let Some(url) = url {
            self.space.get_mut(tab).unwrap().navigate(url, None, true);
        }
        self.strip = true;
        eprintln!("TAB opened={} pane={}", tab.get(), pane.get());
        Ok(tab)
    }

    fn target_action(
        &mut self,
        action: &TargetAction,
        bookmarks: &crate::bookmarks::BookmarkStore,
        conn: &RustConnection,
    ) -> Result<TargetOutcome, TargetHostError> {
        match action {
            TargetAction::Create { url } => {
                if self.space.tabs().count() >= self.space.limits().tabs {
                    return Err(TargetHostError::Rejected("Maximum16 tabs reached".into()));
                }
                let pane = self
                    .space
                    .active_tab()
                    .and_then(|tab| self.space.location(tab))
                    .map(|location| location.pane)
                    .ok_or_else(|| TargetHostError::Rejected("No active native pane".into()))?;
                let app = self
                    .tab_payload(bookmarks, true, true)
                    .map_err(TargetHostError::Rejected)?;
                self.cancel_drag(conn)
                    .map_err(|error| TargetHostError::Native(error.to_string()))?;
                let navigation = (!url.is_empty() && url != "about:blank").then(|| url.clone());
                let tab = self
                    .insert_tab(pane, app, navigation)
                    .map_err(|error| TargetHostError::Rejected(error.to_string()))?;
                self.sync_geometry(conn)
                    .map_err(|error| TargetHostError::Native(error.to_string()))?;
                Ok(TargetOutcome::Created(target_name(self.initial_tab, tab)))
            }
            TargetAction::Close { target } => {
                let tab = closable_target(&self.space, self.initial_tab, target)
                    .map_err(TargetHostError::Rejected)?;
                self.close_tab(tab, conn)
                    .map_err(|error| TargetHostError::Native(error.to_string()))?;
                Ok(TargetOutcome::Closed)
            }
            TargetAction::Activate { target } => {
                let tab = target_tab(&self.space, self.initial_tab, target)
                    .map_err(TargetHostError::Rejected)?;
                self.activate_tab(tab, conn)
                    .map_err(|error| TargetHostError::Native(error.to_string()))?;
                Ok(TargetOutcome::Activated)
            }
        }
    }

    fn tick_cdp(
        &mut self,
        protocol: &mut BrowserCdp,
        bookmarks: &crate::bookmarks::BookmarkStore,
        conn: &RustConnection,
    ) -> Result<(), String> {
        let names = self
            .space
            .tabs()
            .map(|(tab, _)| target_name(self.initial_tab, tab))
            .collect::<Vec<_>>();
        let mut pages = self
            .space
            .tabs_mut()
            .zip(&names)
            .map(|((_, app), name)| (name.as_str(), app))
            .collect::<Vec<_>>();
        protocol.tick_pages_with_target_host(&mut pages)?;
        drop(pages);
        if let Some(request) = protocol.take_target_request() {
            let (outcome, native_error) =
                match self.target_action(request.action(), bookmarks, conn) {
                    Ok(outcome) => (Ok(outcome), None),
                    Err(TargetHostError::Rejected(error)) => (Err(error), None),
                    Err(TargetHostError::Native(error)) => (Err(error.clone()), Some(error)),
                };
            // The old borrowed roster is gone before any native mutation. Rebuild
            // it even on failure so partial native work cannot report success.
            let names = self
                .space
                .tabs()
                .map(|(tab, _)| target_name(self.initial_tab, tab))
                .collect::<Vec<_>>();
            let mut pages = self
                .space
                .tabs_mut()
                .zip(&names)
                .map(|((_, app), name)| (name.as_str(), app))
                .collect::<Vec<_>>();
            protocol.complete_target_request(request, outcome, &mut pages)?;
            // An activation can fail after selection without changing membership.
            // Such X11 failures also retire debugging rather than claim success.
            if let Some(error) = native_error {
                return Err(error);
            }
        }
        Ok(())
    }

    fn cleanup(&mut self, removed: Removed, conn: &RustConnection) -> Result<(), Box<dyn Error>> {
        if let Some(id) = removed.window
            && let Some(native) = self.native.remove(&id)
        {
            conn.destroy_window(native.xid)?;
            conn.free_gc(native.gc)?;
        }
        Ok(())
    }

    fn close_tab(&mut self, tab: TabId, conn: &RustConnection) -> Result<(), Box<dyn Error>> {
        self.tab_menu = None;
        self.cancel_drag(conn)?;
        let closed = self.space.close_tab(tab)?;
        self.record_closed_url(closed.payload.page_url());
        self.cleanup(closed.removed, conn)?;
        drop(closed.payload);
        if !self.space.is_empty() {
            self.sync_geometry(conn)?;
        }
        Ok(())
    }

    fn close_window(
        &mut self,
        id: WindowId,
        destroyed: bool,
        conn: &RustConnection,
    ) -> Result<(), Box<dyn Error>> {
        self.tab_menu = None;
        self.cancel_drag(conn)?;
        if let Some(win) = self.space.window(id) {
            let urls = win
                .panes()
                .iter()
                .flat_map(|p| p.tabs().iter())
                .filter_map(|&t| self.space.get(t).map(|a| a.page_url().to_string()))
                .collect::<Vec<_>>();
            for url in urls {
                self.record_closed_url(&url);
            }
        }
        self.space.close_window(id)?;
        if let Some(window) = self.native.remove(&id) {
            if !destroyed {
                conn.destroy_window(window.xid)?;
            }
            conn.free_gc(window.gc)?;
        }
        if !self.space.is_empty() {
            self.sync_geometry(conn)?;
        }
        Ok(())
    }

    fn select(&mut self, tab: TabId) -> Result<(), Box<dyn Error>> {
        self.cancel_input();
        self.space.select_tab(tab)?;
        self.space.get_mut(tab).unwrap().request_redraw();
        self.dirty_all();
        Ok(())
    }

    fn activate_tab(&mut self, tab: TabId, conn: &RustConnection) -> Result<(), Box<dyn Error>> {
        let location = self
            .space
            .location(tab)
            .ok_or(crate::workspace::Error::UnknownTab)?;
        let xid = self
            .native
            .get(&location.window)
            .ok_or("Target native window is unavailable")?
            .xid;
        self.cancel_drag(conn)?;
        self.select(tab)?;
        conn.configure_window(xid, &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE))?
            .check()?;
        conn.set_input_focus(InputFocus::PARENT, xid, x11rb::CURRENT_TIME)?
            .check()?;
        conn.flush()?;
        Ok(())
    }

    fn strip_hit(&self, window: WindowId, x: i16, y: i16) -> Option<(PaneId, Option<TabId>, bool)> {
        if !self.strip || x < 0 || y < 0 {
            return None;
        }
        let native = self.native[&window];
        let rect = self.rects(window).into_iter().find(|rect| {
            u32::from(x as u16) >= rect.x && u32::from(x as u16) < rect.x + rect.width
        })?;
        if u32::from(y as u16) >= rect.top {
            return None;
        }
        let local_x =
            logical_coordinate((i32::from(x) - rect.x as i32) as i16, native.scale).max(0) as u32;
        let width = ((u64::from(rect.width) * 100).div_ceil(u64::from(native.scale))) as u32;
        if local_x >= width.saturating_sub(30) {
            return Some((rect.pane, None, false));
        }
        let pane = self.space.pane(rect.pane).unwrap();
        let tab_width = (width.saturating_sub(30) / pane.tabs().len() as u32).clamp(1, 200);
        let tab = *pane.tabs().get((local_x / tab_width) as usize)?;
        Some((
            rect.pane,
            Some(tab),
            tab_width >= 52 && local_x % tab_width >= tab_width - 18,
        ))
    }

    fn page_hit(&self, window: WindowId, x: i16, y: i16) -> Option<(PaneId, TabId, i32, i32)> {
        if x < 0 || y < 0 {
            return None;
        }
        let scale = self.native[&window].scale;
        self.rects(window).into_iter().find_map(|rect| {
            if u32::from(x as u16) < rect.x
                || u32::from(x as u16) >= rect.x + rect.width
                || u32::from(y as u16) < rect.top
            {
                return None;
            }
            Some((
                rect.pane,
                self.space.pane(rect.pane).unwrap().active(),
                logical_coordinate((i32::from(x) - rect.x as i32) as i16, scale),
                logical_coordinate((i32::from(y) - rect.top as i32) as i16, scale),
            ))
        })
    }

    fn drag_target(
        &self,
        root: (i16, i16),
        conn: &RustConnection,
    ) -> Result<Option<DropTarget>, Box<dyn Error>> {
        let stacking = conn.query_tree(self.root)?.reply()?.children;
        let mut candidates = Vec::new();
        for (&id, window) in &self.native {
            let mut ancestor = window.xid;
            for _ in 0..32 {
                let tree = conn.query_tree(ancestor)?.reply()?;
                if tree.parent == self.root || tree.parent == x11rb::NONE {
                    break;
                }
                ancestor = tree.parent;
            }
            candidates.push((
                stacking
                    .iter()
                    .position(|&xid| xid == ancestor)
                    .unwrap_or(0),
                id,
                *window,
            ));
        }
        candidates.sort_by_key(|(position, _, _)| *position);
        for (_, id, window) in candidates.into_iter().rev() {
            let translated = conn
                .translate_coordinates(self.root, window.xid, root.0, root.1)?
                .reply()?;
            let (x, y) = (translated.dst_x, translated.dst_y);
            if x < 0 || y < 0 || x as u32 >= window.width || y as u32 >= window.height {
                continue;
            }
            if self.strip && (y as u32) < scaled_dimension(STRIP, window.scale) {
                let rect = self
                    .rects(id)
                    .into_iter()
                    .find(|rect| x as u32 >= rect.x && (x as u32) < rect.x + rect.width);
                if let Some(rect) = rect {
                    let pane = self.space.pane(rect.pane).unwrap();
                    let width =
                        ((u64::from(rect.width) * 100).div_ceil(u64::from(window.scale))) as u32;
                    let tab_width =
                        (width.saturating_sub(30) / pane.tabs().len() as u32).clamp(1, 200);
                    let local =
                        logical_coordinate((i32::from(x) - rect.x as i32) as i16, window.scale)
                            .max(0) as u32;
                    return Ok(Some(DropTarget::Strip(
                        rect.pane,
                        (local / tab_width) as usize,
                    )));
                }
            }
            let edge = scaled_dimension(80, window.scale);
            if (x as u32) < edge {
                return Ok(Some(DropTarget::Edge(id, Side::Left)));
            }
            if x as u32 >= window.width.saturating_sub(edge) {
                return Ok(Some(DropTarget::Edge(id, Side::Right)));
            }
            // A release over page content is cancellation, not detachment.
            return Ok(Some(DropTarget::Strip(
                self.space.window(id).unwrap().focused_pane(),
                usize::MAX,
            )));
        }
        Ok(None)
    }

    fn press(
        &mut self,
        window: WindowId,
        e: ButtonPressEvent,
        conn: &RustConnection,
        bookmarks: &crate::bookmarks::BookmarkStore,
    ) -> Result<(), Box<dyn Error>> {
        if self.drag.is_some() {
            self.cancel_drag(conn)?;
        }
        if let Some(menu) = self.tab_menu.take() {
            self.dirty_all();
            if menu.window == window && e.detail == 1 {
                let scale = self.native[&window].scale;
                let lx = logical_coordinate(e.event_x, scale);
                let ly = logical_coordinate(e.event_y, scale);
                let menu_w = 176i32;
                let menu_h = TAB_MENU_ITEMS.len() as i32 * 26 + 8;
                if lx >= menu.x
                    && lx < menu.x + menu_w
                    && ly >= menu.y + 4
                    && ly < menu.y + menu_h - 4
                {
                    let item = ((ly - (menu.y + 4)) / 26) as usize;
                    match item {
                        0 => self.fresh_tab(menu.pane, None, bookmarks, conn)?,
                        1 => {
                            let url = self
                                .space
                                .get(menu.tab)
                                .map(|a| a.page_url().to_string())
                                .filter(|u| !u.is_empty());
                            self.fresh_tab(menu.pane, url, bookmarks, conn)?;
                        }
                        2 => {
                            if let Some(app) = self.space.get_mut(menu.tab) {
                                app.reload();
                            }
                        }
                        3 => self.close_tab(menu.tab, conn)?,
                        4 => {
                            if let Some(pane) = self.space.pane(menu.pane) {
                                let others = pane
                                    .tabs()
                                    .iter()
                                    .copied()
                                    .filter(|&t| t != menu.tab)
                                    .collect::<Vec<_>>();
                                for other in others {
                                    if self.space.location(other).is_some() {
                                        self.close_tab(other, conn)?;
                                    }
                                }
                            }
                        }
                        5 => self.reopen_closed_tab(menu.pane, bookmarks, conn)?,
                        _ => {}
                    }
                    return Ok(());
                }
            }
        }
        if let Some((pane, tab, close)) = self.strip_hit(window, e.event_x, e.event_y) {
            if e.detail == 2 {
                if let Some(tab) = tab {
                    return self.close_tab(tab, conn);
                }
                return Ok(());
            }
            if e.detail == 3 {
                if let Some(tab) = tab {
                    let scale = self.native[&window].scale;
                    let max_x = ((u64::from(self.native[&window].width) * 100)
                        .div_ceil(u64::from(scale)) as i32
                        - 180)
                        .max(0);
                    let lx = logical_coordinate(e.event_x, scale).clamp(0, max_x);
                    self.tab_menu = Some(TabContextMenu {
                        window,
                        pane,
                        tab,
                        x: lx,
                        y: STRIP as i32,
                    });
                    self.dirty_all();
                }
                return Ok(());
            }
            if e.detail == 1 {
                if let Some(tab) = tab {
                    if close {
                        return self.close_tab(tab, conn);
                    }
                    self.select(tab)?;
                    let grab = conn
                        .grab_pointer(
                            false,
                            self.native[&window].xid,
                            EventMask::BUTTON_RELEASE | EventMask::POINTER_MOTION,
                            GrabMode::ASYNC,
                            GrabMode::ASYNC,
                            x11rb::NONE,
                            x11rb::NONE,
                            e.time,
                        )?
                        .reply()?;
                    if grab.status == GrabStatus::SUCCESS {
                        self.drag = Some(Drag {
                            tab,
                            start: (e.root_x, e.root_y),
                            moving: false,
                            target: None,
                        });
                    } else {
                        self.notify("Cannot capture pointer for tab drag; tab remains selected");
                    }
                } else {
                    self.fresh_tab(pane, None, bookmarks, conn)?;
                }
                return Ok(());
            }
        }
        if let Some((pane, tab, x, y)) = self.page_hit(window, e.event_x, e.event_y) {
            if self.space.active_tab() != Some(tab) {
                self.cancel_input();
                self.space.focus_pane(pane)?;
                self.dirty_all();
            }
            let app = self.space.get_mut(tab).unwrap();
            match e.detail {
                1 => app.pointer_down_with_modifiers(x, y, e.state.contains(KeyButMask::CONTROL)),
                2 => app.middle_click_at(x, y),
                3 => app.context_menu_at(x, y),
                4 => {
                    app.pointer_move(x, y);
                    if e.state.contains(KeyButMask::CONTROL) {
                        let _ = app.wheel_zoom_at(x, y, true);
                    } else {
                        app.wheel_scroll_by(-100);
                    }
                }
                5 => {
                    app.pointer_move(x, y);
                    if e.state.contains(KeyButMask::CONTROL) {
                        let _ = app.wheel_zoom_at(x, y, false);
                    } else {
                        app.wheel_scroll_by(100);
                    }
                }
                8 => app.back(),
                9 => app.forward(),
                _ => {}
            }
        }
        Ok(())
    }

    fn clear_hover(&mut self) {
        for (_, app) in self.space.tabs_mut() {
            app.pointer_move(-1, -1);
        }
    }

    fn pointer_motion(
        &mut self,
        e: MotionNotifyEvent,
        conn: &RustConnection,
    ) -> Result<(), Box<dyn Error>> {
        if self.drag.is_some() {
            return self.motion((e.root_x, e.root_y), conn);
        }
        if let Some(window) = self.window_id(e.event)
            && let Some((_, tab, x, y)) = self.page_hit(window, e.event_x, e.event_y)
        {
            for (id, app) in self.space.tabs_mut() {
                if id == tab {
                    app.pointer_move(x, y);
                } else {
                    app.pointer_move(-1, -1);
                }
            }
        } else {
            self.clear_hover();
        }
        Ok(())
    }

    fn motion(&mut self, root: (i16, i16), conn: &RustConnection) -> Result<(), Box<dyn Error>> {
        let Some(drag) = &self.drag else {
            return Ok(());
        };
        let Some(app) = self.space.get(drag.tab) else {
            return self.cancel_drag(conn);
        };
        let scale = app.effective_scale_percent();
        let threshold = scaled_dimension(8, scale) as i32;
        let moving = drag.moving
            || (i32::from(root.0) - i32::from(drag.start.0))
                .abs()
                .max((i32::from(root.1) - i32::from(drag.start.1)).abs())
                >= threshold;
        let target = if moving {
            self.drag_target(root, conn)?
        } else {
            None
        };
        let drag = self.drag.as_mut().unwrap();
        if drag.moving != moving || drag.target != target {
            drag.moving = moving;
            drag.target = target;
            self.dirty_all();
        }
        Ok(())
    }

    fn release(
        &mut self,
        window: WindowId,
        e: ButtonReleaseEvent,
        conn: &RustConnection,
        atoms: &Atoms,
        screen_num: usize,
    ) -> Result<(), Box<dyn Error>> {
        if e.detail != 1 {
            return Ok(());
        }
        if self.drag.is_some() {
            self.motion((e.root_x, e.root_y), conn)?;
            let Some(drag) = self.drag.take() else {
                return Ok(());
            };
            conn.ungrab_pointer(e.time)?;
            self.dirty_all();
            if !drag.moving {
                return Ok(());
            }
            let result = match drag.target {
                Some(DropTarget::Strip(_, usize::MAX)) => return Ok(()),
                Some(DropTarget::Strip(pane, index)) => {
                    let source = self.space.location(drag.tab).unwrap();
                    let len = self.space.pane(pane).unwrap().tabs().len()
                        - usize::from(source.pane == pane);
                    self.space
                        .move_tab(drag.tab, pane, index.min(len))
                        .map(|removed| (None, removed))
                }
                Some(DropTarget::Edge(id, side)) => self
                    .space
                    .dock_tab(drag.tab, id, side)
                    .map(|(_, removed)| (None, removed)),
                None => match self.space.prepare_detach(drag.tab) {
                    Ok(plan) => {
                        let source = self.native[&self.space.location(drag.tab).unwrap().window];
                        match self.create_native(
                            conn,
                            atoms,
                            screen_num,
                            (source.width, source.height),
                            (e.root_x, e.root_y),
                        ) {
                            Ok(native) => match self.space.commit_detach(plan) {
                                Ok((opened, removed)) => {
                                    Ok((Some((opened.window, native)), removed))
                                }
                                Err(error) => {
                                    conn.destroy_window(native.xid)?;
                                    conn.free_gc(native.gc)?;
                                    Err(error)
                                }
                            },
                            Err(error) => {
                                self.notify(format!("Cannot detach tab: {error}"));
                                return Ok(());
                            }
                        }
                    }
                    Err(error) => Err(error),
                },
            };
            match result {
                Ok((new_window, removed)) => {
                    if let Some((id, native)) = new_window {
                        self.native.insert(id, native);
                    }
                    self.cleanup(removed, conn)?;
                    self.cancel_input();
                    self.sync_geometry(conn)?;
                }
                Err(error) => self.notify(error.to_string()),
            }
        } else if let Some((_, tab, x, y)) = self.page_hit(window, e.event_x, e.event_y) {
            self.space.get_mut(tab).unwrap().pointer_up_with_modifiers(
                x,
                y,
                e.state.contains(KeyButMask::CONTROL),
            );
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn key(
        &mut self,
        window: WindowId,
        key: mg_chassis::Key,
        ctrl: bool,
        shift: bool,
        alt: bool,
        conn: &RustConnection,
        bookmarks: &crate::bookmarks::BookmarkStore,
        atoms: &Atoms,
        screen_num: usize,
    ) -> Result<(), Box<dyn Error>> {
        if self.tab_menu.take().is_some() {
            self.dirty_all();
            if matches!(key, mg_chassis::Key::Escape) {
                return Ok(());
            }
        }
        if matches!(key, mg_chassis::Key::Escape) && self.drag.take().is_some() {
            conn.ungrab_pointer(x11rb::CURRENT_TIME)?;
            self.cancel_input();
            self.dirty_all();
            return Ok(());
        }
        if self.drag.is_some() {
            self.cancel_drag(conn)?;
        }
        if !ctrl && !alt && matches!(key, mg_chassis::Key::Fullscreen) {
            return self.toggle_fullscreen(window, conn, atoms);
        }
        let tab = self.active_in(window);
        let pane = self.space.location(tab).unwrap().pane;
        if ctrl && !alt {
            match key {
                mg_chassis::Key::Character('t' | 'T') if shift => {
                    return self.reopen_closed_tab(pane, bookmarks, conn);
                }
                mg_chassis::Key::Character('t' | 'T') => {
                    return self.fresh_tab(pane, None, bookmarks, conn);
                }
                mg_chassis::Key::Character('w' | 'W') if shift => {
                    return self.close_window(window, false, conn);
                }
                mg_chassis::Key::Character('w' | 'W') => return self.close_tab(tab, conn),
                mg_chassis::Key::Character('n' | 'N') if !shift => {
                    return self.fresh_window(None, bookmarks, conn, atoms, screen_num);
                }
                mg_chassis::Key::Character(d @ '1'..='8') if !shift => {
                    let index = (d as u8 - b'1') as usize;
                    if let Some(&target) = self.space.pane(pane).unwrap().tabs().get(index) {
                        return self.select(target);
                    }
                    return Ok(());
                }
                mg_chassis::Key::Character('9') if !shift => {
                    if let Some(&target) = self.space.pane(pane).unwrap().tabs().last() {
                        return self.select(target);
                    }
                    return Ok(());
                }
                mg_chassis::Key::Tab => {
                    let group = self.space.pane(pane).unwrap();
                    let index = group.tabs().iter().position(|&id| id == tab).unwrap();
                    let next = if shift {
                        (index + group.tabs().len() - 1) % group.tabs().len()
                    } else {
                        (index + 1) % group.tabs().len()
                    };
                    return self.select(group.tabs()[next]);
                }
                _ => {}
            }
        }
        self.space
            .get_mut(tab)
            .unwrap()
            .handle_key(key, ctrl, shift, alt);
        Ok(())
    }

    fn paint(&mut self, conn: &RustConnection, depth: u8) -> Result<(), Box<dyn Error>> {
        let changed = self
            .space
            .tabs()
            .map(|(id, app)| (id, app.visible_title()))
            .collect::<BTreeMap<_, _>>();
        if self.titles != changed {
            self.titles = changed;
            self.dirty_all();
        }
        if self
            .notice
            .as_ref()
            .is_some_and(|(_, until)| Instant::now() >= *until)
        {
            self.notice = None;
            self.dirty_all();
        }
        let windows = self.native.keys().copied().collect::<Vec<_>>();
        for id in windows {
            let native = self.native[&id];
            let rects = self.rects(id);
            let mut drew = false;
            for rect in &rects {
                let tab = self.space.pane(rect.pane).unwrap().active();
                let app = self.space.get_mut(tab).unwrap();
                app.advance_scroll(Instant::now());
                let dirty = app.is_dirty() || native.dirty;
                if dirty {
                    let canvas = app.paint();
                    upload(
                        conn,
                        native,
                        depth,
                        &canvas,
                        (rect.x, rect.top),
                        (rect.width, rect.height),
                    )?;
                    app.advance_journey(&canvas);
                    drew = true;
                } else if app.journey_needs_redraw() {
                    app.request_redraw();
                }
                if self.strip && dirty {
                    self.paint_strip(id, *rect, conn, depth)?;
                }
            }
            if rects.len() == 2 && (native.dirty || drew) {
                let divider = Canvas::new(
                    scaled_dimension(DIVIDER, native.scale),
                    native.height,
                    0x59675b,
                );
                upload(
                    conn,
                    native,
                    depth,
                    &divider,
                    (rects[0].width, 0),
                    (divider.width, native.height),
                )?;
            }
            if native.dirty || drew {
                let title = format!(
                    "{} : mgbrowser",
                    self.space.get(self.active_in(id)).unwrap().visible_title()
                );
                conn.change_property8(
                    PropMode::REPLACE,
                    native.xid,
                    AtomEnum::WM_NAME,
                    AtomEnum::STRING,
                    title.as_bytes(),
                )?;
                if let Some((message, _)) = &self.notice {
                    let message = message.clone();
                    self.paint_label(
                        id,
                        0,
                        native
                            .height
                            .saturating_sub(scaled_dimension(29, native.scale)),
                        native.width,
                        &message,
                        0x9f202b,
                        0xffffff,
                        conn,
                        depth,
                    )?;
                }
                if let Some(drag) = &self.drag
                    && drag.moving
                {
                    let preview = match drag.target {
                        Some(DropTarget::Edge(window, side)) if window == id => Some(match side {
                            Side::Left => "Drop: split left",
                            Side::Right => "Drop: split right",
                        }),
                        Some(DropTarget::Strip(pane, index))
                            if index != usize::MAX
                                && self
                                    .space
                                    .window(id)
                                    .unwrap()
                                    .panes()
                                    .iter()
                                    .any(|group| group.id() == pane) =>
                        {
                            Some("Drop: move tab here")
                        }
                        None if self
                            .space
                            .location(drag.tab)
                            .is_some_and(|location| location.window == id) =>
                        {
                            Some("Release outside to detach; Escape cancels")
                        }
                        _ => None,
                    };
                    if let Some(label) = preview {
                        self.paint_label(
                            id,
                            0,
                            scaled_dimension(STRIP, native.scale),
                            native.width,
                            label,
                            0x345c36,
                            0xffffff,
                            conn,
                            depth,
                        )?;
                    }
                }
                if let Some(menu) = self.tab_menu
                    && menu.window == id
                {
                    let dark = self
                        .space
                        .get(self.active_in(id))
                        .unwrap()
                        .effective_theme()
                        == ColorScheme::Dark;
                    let (bg, border, ink) = if dark {
                        (0x28312b, 0x455348, 0xe7eee6)
                    } else {
                        (0xffffff, 0xc9d2c5, 0x26342b)
                    };
                    let menu_w = 176u32;
                    let menu_h = TAB_MENU_ITEMS.len() as u32 * 26 + 8;
                    let mut canvas =
                        Canvas::new_scaled(menu_w, menu_h, bg, f32::from(native.scale) / 100.);
                    canvas.rect(0, 0, menu_w, menu_h, border);
                    canvas.rect(1, 1, menu_w - 2, menu_h - 2, bg);
                    for (idx, item) in TAB_MENU_ITEMS.iter().enumerate() {
                        canvas.text(&mut self.fonts, 12, 8 + idx as i32 * 26, item, 13., ink);
                    }
                    let px = scaled_dimension(menu.x.max(0) as u32, native.scale);
                    let py = scaled_dimension(menu.y.max(0) as u32, native.scale);
                    upload(
                        conn,
                        native,
                        depth,
                        &canvas,
                        (px, py),
                        (
                            native.width.saturating_sub(px),
                            native.height.saturating_sub(py),
                        ),
                    )?;
                }
                self.native.get_mut(&id).unwrap().dirty = false;
            }
        }
        conn.flush()?;
        Ok(())
    }

    fn paint_strip(
        &mut self,
        id: WindowId,
        rect: PaneRect,
        conn: &RustConnection,
        depth: u8,
    ) -> Result<(), Box<dyn Error>> {
        let native = self.native[&id];
        let pane = self.space.pane(rect.pane).unwrap();
        let dark = self.space.get(pane.active()).unwrap().effective_theme() == ColorScheme::Dark;
        let (background, button, ink, accent) = if dark {
            (0x202622, 0x323c35, 0xe7eee6, 0xa7dba6)
        } else {
            (0xeef1e9, 0xe3e9df, 0x26342b, 0x345c36)
        };
        let width = ((u64::from(rect.width) * 100).div_ceil(u64::from(native.scale))) as u32;
        let mut canvas = Canvas::new_scaled(
            width.max(1),
            STRIP,
            background,
            f32::from(native.scale) / 100.,
        );
        canvas.rect(0, 0, width, STRIP, background);
        let tab_width = (width.saturating_sub(30) / pane.tabs().len() as u32).clamp(1, 200);
        for (index, &tab) in pane.tabs().iter().enumerate() {
            let x = index as i32 * tab_width as i32;
            canvas.rect(
                x + 1,
                2,
                tab_width.saturating_sub(2),
                STRIP - 3,
                if tab == pane.active() {
                    button
                } else {
                    background
                },
            );
            if tab == pane.active() {
                canvas.rect(
                    x + 1,
                    STRIP as i32 - 3,
                    tab_width.saturating_sub(2),
                    2,
                    accent,
                );
            }
            let room = tab_width.saturating_sub(if tab_width >= 52 { 30 } else { 10 });
            let title = fitted(
                &mut self.fonts,
                &self
                    .titles
                    .get(&tab)
                    .cloned()
                    .unwrap_or_else(|| "New tab".into()),
                room as f32,
                13.,
            );
            canvas.text(&mut self.fonts, x + 6, 9, &title, 13., ink);
            if tab_width >= 52 {
                canvas.text(&mut self.fonts, x + tab_width as i32 - 15, 8, "×", 15., ink);
            }
        }
        canvas.text(
            &mut self.fonts,
            width.saturating_sub(23) as i32,
            6,
            "+",
            20.,
            ink,
        );
        upload(
            conn,
            native,
            depth,
            &canvas,
            (rect.x, 0),
            (rect.width, rect.top),
        )
    }

    fn paint_label(
        &mut self,
        id: WindowId,
        x: u32,
        y: u32,
        width: u32,
        text: &str,
        background: u32,
        ink: u32,
        conn: &RustConnection,
        depth: u8,
    ) -> Result<(), Box<dyn Error>> {
        let native = self.native[&id];
        let logical_width = ((u64::from(width) * 100).div_ceil(u64::from(native.scale))) as u32;
        let mut canvas = Canvas::new_scaled(
            logical_width.max(1),
            29,
            background,
            f32::from(native.scale) / 100.,
        );
        canvas.rect(0, 0, logical_width, 29, background);
        let text = fitted(
            &mut self.fonts,
            text,
            logical_width.saturating_sub(16) as f32,
            13.,
        );
        canvas.text(&mut self.fonts, 8, 7, &text, 13., ink);
        upload(
            conn,
            native,
            depth,
            &canvas,
            (x, y),
            (width, native.height.saturating_sub(y)),
        )
    }
}

fn fitted(fonts: &mut Fonts, text: &str, width: f32, size: f32) -> String {
    let mut text = text.chars().take(256).collect::<String>();
    while !text.is_empty() && fonts.width(&text, size) > width {
        text.pop();
    }
    text
}

fn membership_changed<T>(previous: &mut Vec<TabId>, space: &Workspace<T>) -> bool {
    let current = space.tabs().map(|(id, _)| id).collect::<Vec<_>>();
    if *previous == current {
        return false;
    }
    *previous = current;
    true
}

fn upload(
    conn: &RustConnection,
    window: NativeWindow,
    depth: u8,
    canvas: &Canvas,
    offset: (u32, u32),
    clip: (u32, u32),
) -> Result<(), Box<dyn Error>> {
    let width = canvas.width.min(clip.0);
    let height = canvas.height.min(clip.1);
    if width == 0 || height == 0 {
        return Ok(());
    }
    let rows = (200_000 / (width as usize * 4)).max(1);
    for first in (0..height as usize).step_by(rows) {
        let end = (first + rows).min(height as usize);
        let mut data = Vec::with_capacity((end - first) * width as usize * 4);
        for row in first..end {
            let start = row * canvas.width as usize;
            data.extend(
                canvas.pixels[start..start + width as usize]
                    .iter()
                    .flat_map(|pixel| pixel.to_le_bytes()),
            );
        }
        conn.put_image(
            ImageFormat::Z_PIXMAP,
            window.xid,
            window.gc,
            width as u16,
            (end - first) as u16,
            offset.0 as i16,
            (offset.1 + first as u32) as i16,
            0,
            depth,
            &data,
        )?;
    }
    Ok(())
}

fn scaled_dimension(logical: u32, percent: u16) -> u32 {
    ((u64::from(logical) * u64::from(percent.clamp(75, 300)) + 50) / 100).min(u64::from(u32::MAX))
        as u32
}

fn logical_coordinate(physical: i16, percent: u16) -> i32 {
    let percent = percent.clamp(75, 300);
    if physical < 0 {
        return (i32::from(physical) * 100).div_euclid(i32::from(percent));
    }
    // Canvas rounds each edge. Find the last logical edge whose scaled
    // position is strictly below the physical pixel's center.
    let scale = f64::from(f32::from(percent) / 100.);
    ((f64::from(physical) + 0.5) / scale).ceil() as i32 - 1
}

fn set_size_hints<C: Connection>(
    conn: &C,
    window: Window,
    percent: u16,
) -> Result<(), Box<dyn Error>> {
    x11rb::properties::WmSizeHints {
        min_size: Some((
            scaled_dimension(360, percent) as i32,
            scaled_dimension(240, percent) as i32,
        )),
        max_size: Some((4800, 3600)),
        ..Default::default()
    }
    .set_normal_hints(conn, window)?;
    Ok(())
}

static NEXT_DOWNLOAD_GUID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

fn bind_debugging_pipe() -> Result<BrowserCdp, String> {
    use std::os::fd::FromRawFd;
    let valid =
        unsafe { libc::fcntl(3, libc::F_GETFD) != -1 && libc::fcntl(4, libc::F_GETFD) != -1 };
    if !valid {
        return Err("--remote-debugging-pipe requires open file descriptors 3 and 4".into());
    }
    let reader = unsafe { std::fs::File::from_raw_fd(3) };
    let writer = unsafe { std::fs::File::from_raw_fd(4) };
    Ok(BrowserCdp::bind_pipe(Box::new(reader), Box::new(writer)))
}

fn save_cdp_or_user_download(
    pending: &mg_chassis::downloads::PendingDownload,
    downloads: &crate::downloads::DownloadStore,
    cdp: Option<&BrowserCdp>,
    frame_id: &str,
) -> Result<PathBuf, String> {
    let seq = NEXT_DOWNLOAD_GUID.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let guid = format!("{:08x}-0000-4000-8000-{seq:012x}", std::process::id());
    use crate::downloads::DownloadStore;
    let policy = cdp.and_then(BrowserCdp::download_behavior);
    let path = policy.and_then(|cfg| cfg.download_path.as_deref());
    // Route every outcome through the same terminal event, including
    // failure to resolve a directory before any write is attempted.
    let res = match (policy.map(|cfg| cfg.behavior.as_str()), path) {
        (Some("deny"), _) => Err("Download denied by Browser.setDownloadBehavior".into()),
        (Some("allowAndName"), path) => path
            .map(std::path::Path::new)
            .or_else(|| downloads.directory())
            .ok_or_else(|| "No downloadPath configured for allowAndName".to_owned())
            .and_then(|dir| DownloadStore::save_exact_named(dir, &guid, &pending.body)),
        (Some("allow"), Some(path)) => {
            DownloadStore::from_dir(Some(PathBuf::from(path))).save(pending)
        }
        _ => downloads.save(pending),
    };
    if let Some(protocol) = cdp {
        let state = if res.is_ok() { "completed" } else { "canceled" };
        protocol.emit_download_events(
            frame_id,
            &guid,
            &pending.url,
            &pending.suggested_filename,
            state,
            pending.body.len(),
        );
    }
    res
}

fn tab_with_session(
    fonts: Fonts,
    session: &mg_chassis::net::Session,
    interactive_scripts: bool,
    blank: bool,
) -> App {
    let scripts = std::sync::Arc::new(if interactive_scripts {
        platform::LinuxScripts::interactive()
    } else {
        platform::LinuxScripts::default()
    });
    let mut app = if blank {
        App::new_blank_with_session(fonts, scripts, session.clone())
    } else {
        App::new_with_session(fonts, scripts, session.clone())
    };
    app.set_build_info(env!("CARGO_PKG_VERSION"), crate::COMPILED, crate::REVISION);

    app
}

fn load_bookmarks(app: &mut App, bookmarks: &crate::bookmarks::BookmarkStore) {
    match bookmarks.load() {
        Ok(entries) => app.set_bookmarks(entries),
        Err(error) => app.set_bookmark_status(error),
    }
}

fn load_preferences(
    app: &mut App,
    history: &crate::history::HistoryStore,
    settings: &Settings,
    previous_session: &[mg_chassis::SessionTab],
) {
    app.set_previous_session(previous_session.to_vec());
    if let Ok(entries) = history.load() {
        app.set_browsing_history(entries);
    }
    match settings.load() {
        Ok(preferences) => {
            app.set_theme_preference(preferences.theme);
            app.set_scale_preference(preferences.scale);
            app.set_search_engine(preferences.search_engine);
            app.set_bookmarks_bar(preferences.bookmarks_bar);
        }
        Err(error) => {
            eprintln!("SETTINGS: {error}");
            app.set_settings_status(error);
        }
    }
}

struct HeadlessRuntime {
    initial: String,
    has_initial_url: bool,
    restore_tabs: Vec<String>,
    cdp: Option<BrowserCdp>,
    remote_debugging_pipe: bool,
    no_startup_window: bool,
    downloads: crate::downloads::DownloadStore,
    tabs: HeadlessTabs,
}

struct HeadlessTabs {
    fonts: Fonts,
    session: mg_chassis::net::Session,
    bookmarks: crate::bookmarks::BookmarkStore,
    history: crate::history::HistoryStore,
    selected: Option<(Settings, Vec<mg_chassis::SessionTab>)>,
    scripts: bool,
    interactive_scripts: bool,
    debugging: bool,
}

impl HeadlessTabs {
    fn open(&self, blank: bool) -> App {
        let fonts = self.fonts.for_new_page();
        let mut page = tab_with_session(fonts, &self.session, self.interactive_scripts, blank);
        page.set_chrome(false);
        page.resize_surface(1280, 720);
        page.set_scripts_enabled(self.scripts);
        page.set_debugging(self.debugging);
        load_bookmarks(&mut page, &self.bookmarks);
        if let Some((settings, previous_session)) = &self.selected {
            load_preferences(&mut page, &self.history, settings, previous_session);
        }
        page
    }
}

fn run_headless(mut initial_app: App, mut rt: HeadlessRuntime) -> Result<(), Box<dyn Error>> {
    let mut pages: BTreeMap<u64, App> = BTreeMap::new();
    let mut next_id: u64 = 1;
    if !rt.no_startup_window || rt.has_initial_url {
        initial_app.set_chrome(false);
        initial_app.resize_surface(1280, 720);
        initial_app.set_debugging(rt.tabs.debugging);
        initial_app.navigate(rt.initial.clone(), None, true);
        let id = next_id;
        next_id += 1;
        pages.insert(id, initial_app);
    }
    for url in rt.restore_tabs.drain(..) {
        if pages.len() >= Limits::default().tabs {
            break;
        }
        let mut page = rt.tabs.open(false);
        page.navigate(url, None, true);
        let id = next_id;
        next_id += 1;
        pages.insert(id, page);
    }
    loop {
        for page in pages.values_mut() {
            page.poll();
        }
        let ids: Vec<u64> = pages.keys().copied().collect();
        for id in ids {
            let new_tab = pages.get_mut(&id).and_then(App::take_new_tab_request_full);
            if let Some(req) = new_tab
                && pages.len() < Limits::default().tabs
            {
                let mut page = rt.tabs.open(false);
                page.navigate(req.url, None, true);
                let new_id = next_id;
                next_id += 1;
                pages.insert(new_id, page);
            }
            let hist_changes = pages
                .get_mut(&id)
                .map(App::take_history_changes)
                .unwrap_or_default();
            if !hist_changes.is_empty()
                && let Ok(updated) = rt.tabs.history.apply_batch(&hist_changes)
            {
                for page in pages.values_mut() {
                    page.set_browsing_history(updated.clone());
                }
            }
            let pending_downloads = pages
                .get_mut(&id)
                .map(App::take_pending_downloads)
                .unwrap_or_default();
            let frame_id = format!("page-{id}");
            for pending in pending_downloads {
                match save_cdp_or_user_download(&pending, &rt.downloads, rt.cdp.as_ref(), &frame_id)
                {
                    Ok(saved_path) => {
                        if let Some(page) = pages.get_mut(&id) {
                            page.complete_download(
                                pending.id,
                                Ok(saved_path.display().to_string()),
                            );
                        }
                    }
                    Err(error) => {
                        if let Some(page) = pages.get_mut(&id) {
                            page.complete_download(pending.id, Err(error));
                        }
                    }
                }
            }
        }
        if let Some(protocol) = &mut rt.cdp {
            let names: Vec<String> = pages.keys().map(|id| format!("page-{id}")).collect();
            let mut roster: Vec<(&str, &mut App)> = pages
                .values_mut()
                .zip(&names)
                .map(|(page, name)| (name.as_str(), page))
                .collect();
            protocol.tick_pages_with_target_host(&mut roster)?;
            drop(roster);
            if let Some(request) = protocol.take_target_request() {
                let outcome = match request.action() {
                    TargetAction::Create { url } => {
                        if pages.len() >= Limits::default().tabs {
                            Err("Maximum16 tabs reached".into())
                        } else {
                            let mut page = rt.tabs.open(true);
                            let id = next_id;
                            next_id += 1;
                            if !url.is_empty() && url != "about:blank" {
                                page.navigate(url.clone(), None, true);
                            }
                            let name = format!("page-{id}");
                            eprintln!("TAB opened={id} pane=1");
                            pages.insert(id, page);
                            Ok(TargetOutcome::Created(name))
                        }
                    }
                    TargetAction::Close { target } => {
                        let parsed = target
                            .strip_prefix("page-")
                            .and_then(|n| n.parse::<u64>().ok())
                            .filter(|&id| {
                                format!("page-{id}") == *target && pages.contains_key(&id)
                            });
                        match parsed {
                            Some(id) => {
                                pages.remove(&id);
                                Ok(TargetOutcome::Closed)
                            }
                            None => Err("Unknown or closed target".into()),
                        }
                    }
                    TargetAction::Activate { target } => {
                        let exists = target
                            .strip_prefix("page-")
                            .and_then(|n| n.parse::<u64>().ok())
                            .is_some_and(|id| {
                                format!("page-{id}") == *target && pages.contains_key(&id)
                            });
                        if exists {
                            Ok(TargetOutcome::Activated)
                        } else {
                            Err("Unknown or closed target".into())
                        }
                    }
                };
                let names: Vec<String> = pages.keys().map(|id| format!("page-{id}")).collect();
                let mut roster: Vec<(&str, &mut App)> = pages
                    .values_mut()
                    .zip(&names)
                    .map(|(page, name)| (name.as_str(), page))
                    .collect();
                protocol.complete_target_request(request, outcome, &mut roster)?;
            }
            if protocol.take_close_request() || (rt.remote_debugging_pipe && protocol.pipe_eof()) {
                return Ok(());
            }
        }
        let journey_result = pages.values().find_map(App::journey_result);
        if let Some(success) = journey_result {
            if !success {
                std::process::exit(2);
            }
            return Ok(());
        }
        thread::sleep(Duration::from_millis(2));
    }
}

pub fn run(app: App, options: Options) -> Result<(), Box<dyn Error>> {
    run_with_data_dir(app, options, None)
}

/// Use the same explicit profile for desktop stores, headless tabs and relaunch.
pub fn run_with_data_dir(
    mut app: App,
    options: Options,
    data_dir: Option<&std::path::Path>,
) -> Result<(), Box<dyn Error>> {
    use crate::{bookmarks::BookmarkStore, history::HistoryStore, session_store::SessionStore};
    if data_dir.is_some_and(|dir| !dir.is_absolute()) {
        return Err("Expected an absolute user data directory".into());
    }
    let Options {
        initial,
        has_initial_url,
        restore_tabs,
        previous_session,
        executable,
        scripts: restart_scripts,
        interactive_scripts,
        auto_update,
        debug_port,
        remote_debugging_pipe,
        headless,
        no_startup_window,
        session,
    } = options;
    let file = |name: &str| data_dir.map(|dir| dir.join(name));
    let settings = file("settings.json").map_or_else(Settings::user, Settings::at_path);
    let bookmarks = file("bookmarks.json").map_or_else(BookmarkStore::user, BookmarkStore::at_path);
    let history = file("history.json").map_or_else(HistoryStore::user, HistoryStore::at_path);
    let session_store = file("session.json").map_or_else(SessionStore::user, SessionStore::at_path);
    let downloads = crate::downloads::DownloadStore::user();
    load_bookmarks(&mut app, &bookmarks);
    load_preferences(&mut app, &history, &settings, &previous_session);
    let (update_tx, update_rx) = std::sync::mpsc::channel();
    let mut update_running = false;
    let mut restart_ready = false;
    let mut next_update = std::time::Instant::now();
    app.set_update_status(
        if auto_update {
            "Automatic updates enabled"
        } else {
            "Automatic checks off; use Check for updates"
        }
        .into(),
    );
    let mut cdp = if remote_debugging_pipe {
        Some(bind_debugging_pipe()?)
    } else {
        debug_port.map(BrowserCdp::bind).transpose()?
    };
    if let Some(protocol) = &mut cdp
        && (headless || no_startup_window || remote_debugging_pipe)
    {
        protocol.set_allow_zero_targets(true);
    }
    app.set_debugging(cdp.is_some());
    let fonts = app.fonts_for_new_page();
    if headless {
        return run_headless(
            app,
            HeadlessRuntime {
                initial,
                has_initial_url,
                restore_tabs,
                tabs: HeadlessTabs {
                    fonts,
                    session,
                    bookmarks,
                    history,
                    selected: data_dir.map(|_| (settings, previous_session)),
                    scripts: restart_scripts,
                    interactive_scripts,
                    debugging: cdp.is_some(),
                },
                cdp,
                remote_debugging_pipe,
                no_startup_window,
                downloads,
            },
        );
    }
    let (conn, screen_num) = x11rb::connect(None).map_err(|error| {
        format!("Cannot open X11 display: {error}. Run inside an X11 or XWayland desktop with DISPLAY set.")
    })?;
    let screen = &conn.setup().roots[screen_num];
    let mut x11_clipboard =
        platform::clipboard::X11Clipboard::<PasteTarget>::new(&conn, screen.root)?;
    app.set_host_clipboard_enabled(true);
    let system_scale = platform::scaling::read_scale(&conn, screen_num).unwrap_or(100);
    app.set_system_scale(system_scale);
    let applied_scale = app.effective_scale_percent();
    let surface_width = scaled_dimension(app.width(), applied_scale)
        .min(
            u32::from(screen.width_in_pixels)
                .saturating_sub(80)
                .max(360),
        )
        .min(4800);
    let surface_height = scaled_dimension(app.height(), applied_scale)
        .min(
            u32::from(screen.height_in_pixels)
                .saturating_sub(80)
                .max(240),
        )
        .min(3600);
    app.resize_surface(surface_width, surface_height);
    let mut next_scale_check = std::time::Instant::now() + Duration::from_secs(2);
    eprintln!("DISPLAY_SCALE system={system_scale}% effective={applied_scale}%");
    let depth = screen.root_depth;
    let format = conn
        .setup()
        .pixmap_formats
        .iter()
        .find(|f| f.depth == depth)
        .ok_or("Unsupported X11 visual")?;
    if format.bits_per_pixel != 32 || conn.setup().image_byte_order != ImageOrder::LSB_FIRST {
        return Err("Initial window backend requires a 32-bit little-endian pixel surface".into());
    }
    let window = conn.generate_id()?;
    let gc = conn.generate_id()?;
    conn.create_window(
        depth,
        window,
        screen.root,
        40,
        40,
        surface_width as u16,
        surface_height as u16,
        0,
        WindowClass::INPUT_OUTPUT,
        0,
        &CreateWindowAux::new().background_pixel(BG).event_mask(
            EventMask::EXPOSURE
                | EventMask::STRUCTURE_NOTIFY
                | EventMask::KEY_PRESS
                | EventMask::BUTTON_PRESS
                | EventMask::BUTTON_RELEASE
                | EventMask::POINTER_MOTION
                | EventMask::LEAVE_WINDOW
                | EventMask::FOCUS_CHANGE,
        ),
    )?;
    set_size_hints(&conn, window, applied_scale)?;
    conn.change_property8(
        PropMode::REPLACE,
        window,
        AtomEnum::WM_NAME,
        AtomEnum::STRING,
        b"mgbrowser - research browser",
    )?;
    conn.change_property8(
        PropMode::REPLACE,
        window,
        AtomEnum::WM_CLASS,
        AtomEnum::STRING,
        b"mgbrowser\0mgbrowser\0",
    )?;
    let protocols = conn.intern_atom(false, b"WM_PROTOCOLS")?.reply()?.atom;
    let theme_atom = conn
        .intern_atom(false, b"_GTK_THEME_VARIANT")?
        .reply()?
        .atom;
    let utf8_atom = conn.intern_atom(false, b"UTF8_STRING")?.reply()?.atom;
    let system_themes = platform::appearance::spawn_watcher();
    let window_theme = None;
    let icon_atom = conn.intern_atom(false, b"_NET_WM_ICON")?.reply()?.atom;
    let icon = image::load_from_memory_with_format(
        include_bytes!("../assets/mgbrowser-32.png"),
        image::ImageFormat::Png,
    )?
    .into_rgba8();
    let mut icon_data = vec![icon.width(), icon.height()];
    icon_data.extend(icon.pixels().map(|pixel| {
        (u32::from(pixel[3]) << 24)
            | (u32::from(pixel[0]) << 16)
            | (u32::from(pixel[1]) << 8)
            | u32::from(pixel[2])
    }));
    conn.change_property32(
        PropMode::REPLACE,
        window,
        icon_atom,
        AtomEnum::CARDINAL,
        &icon_data,
    )?;
    let close = conn.intern_atom(false, b"WM_DELETE_WINDOW")?.reply()?.atom;
    let wm_state = conn.intern_atom(false, b"_NET_WM_STATE")?.reply()?.atom;
    let fullscreen = conn
        .intern_atom(false, b"_NET_WM_STATE_FULLSCREEN")?
        .reply()?
        .atom;
    conn.change_property32(
        PropMode::REPLACE,
        window,
        protocols,
        AtomEnum::ATOM,
        &[close],
    )?;
    conn.create_gc(gc, window, &CreateGCAux::new())?;
    conn.map_window(window)?;
    conn.flush()?;
    let first = conn.setup().min_keycode;
    let read_mapping = || -> Result<_, Box<dyn Error>> {
        Ok(conn
            .get_keyboard_mapping(first, conn.setup().max_keycode - first + 1)?
            .reply()?)
    };
    let mut mapping = Some(read_mapping()?);
    eprintln!("WINDOW id={window} pid={}", std::process::id());
    if !no_startup_window || has_initial_url {
        app.navigate(initial, None, true);
    }
    let mut space = Workspace::new(Limits::default())?;
    let opened = space.open_window(app).map_err(|error| error.error)?;
    let atoms = Atoms {
        protocols,
        close,
        theme: theme_atom,
        utf8: utf8_atom,
        icon: icon_atom,
        icon_data,
        wm_state,
        fullscreen,
    };
    let mut desktop = Desktop {
        space,
        root: screen.root,
        native: BTreeMap::from([(
            opened.window,
            NativeWindow {
                xid: window,
                gc,
                width: surface_width,
                height: surface_height,
                scale: applied_scale,
                theme: window_theme,
                dirty: true,
            },
        )]),
        initial_tab: opened.tab,
        strip: false,
        drag: None,
        fonts,
        system_theme: ColorScheme::Light,
        system_scale,
        scripts: restart_scripts,
        interactive_scripts,
        session,
        notice: None,
        titles: BTreeMap::new(),
        closed_tabs: Vec::new(),
        previous_session,
        tab_menu: None,
    };
    for url in restore_tabs {
        desktop.fresh_tab(opened.pane, Some(url), &bookmarks, &conn)?;
    }
    let mut update_status = if auto_update {
        "Automatic updates enabled"
    } else {
        "Automatic checks off; use Check for updates"
    }
    .to_string();
    let mut update_progress = None;
    let mut last_tabs = Vec::new();
    let mut last_seen_session: Vec<mg_chassis::SessionTab> = Vec::new();
    loop {
        let clear_notice = loop {
            // Complete a clear before a queued close can drop its initiating tab.
            if desktop
                .space
                .tabs()
                .any(|(_, app)| app.download_clear_requested())
            {
                for (_, app) in desktop.space.tabs_mut() {
                    app.clear_finished_downloads();
                }
            }
            let clear = desktop
                .space
                .tabs_mut()
                .find_map(|(_, app)| app.take_clear_browsing_data_result());
            if let Some(storage) = clear {
                break Some(desktop.clear_saved_data(storage, &history, &session_store));
            }
            // Recheck between events, even if the same tab gains focus again.
            if x11_clipboard
                .paste_target()
                .is_some_and(|target| !desktop.accepts_paste(target))
            {
                x11_clipboard.cancel_paste(&conn)?;
            }
            let Some(event) = conn.poll_for_event()? else {
                break None;
            };
            let mut clipboard_input = false;
            match event {
                Event::Expose(e) => {
                    if let Some(id) = desktop.window_id(e.window) {
                        desktop.native.get_mut(&id).unwrap().dirty = true;
                    }
                }
                Event::ConfigureNotify(e) => {
                    if let Some(id) = desktop.window_id(e.window) {
                        let native = desktop.native.get_mut(&id).unwrap();
                        let width = u32::from(e.width).clamp(1, 4800);
                        let height = u32::from(e.height).clamp(1, 3600);
                        if native.width != width || native.height != height {
                            native.width = width;
                            native.height = height;
                            desktop.cancel_drag(&conn)?;
                            desktop.sync_geometry(&conn)?;
                        }
                    }
                }
                Event::ButtonPress(e) => {
                    x11_clipboard.note_timestamp(e.time);
                    if let Some(id) = desktop.window_id(e.event) {
                        clipboard_input = true;
                        desktop.press(id, e, &conn, &bookmarks)?;
                    }
                }
                Event::ButtonRelease(e) => {
                    x11_clipboard.note_timestamp(e.time);
                    if let Some(id) = desktop.window_id(e.event) {
                        clipboard_input = true;
                        desktop.release(id, e, &conn, &atoms, screen_num)?;
                    }
                }
                Event::MotionNotify(e) => {
                    x11_clipboard.note_timestamp(e.time);
                    desktop.pointer_motion(e, &conn)?;
                }
                Event::LeaveNotify(e) if e.mode == NotifyMode::NORMAL && desktop.drag.is_none() => {
                    desktop.clear_hover();
                }
                Event::MappingNotify(e) if e.request == Mapping::KEYBOARD => mapping = None,
                Event::KeyPress(e) => {
                    x11_clipboard.note_timestamp(e.time);
                    if let Some(id) = desktop.window_id(e.event) {
                        let shift = e.state.contains(KeyButMask::SHIFT);
                        let ctrl = e.state.contains(KeyButMask::CONTROL);
                        let alt = e.state.contains(KeyButMask::MOD1);
                        // Coalesce changes until the next key for a browser window.
                        let map = match &mapping {
                            Some(map) => map,
                            None => mapping.insert(read_mapping()?),
                        };
                        if let Some(key) = platform::translate_keycode(map, first, e.detail, shift)
                        {
                            clipboard_input = true;
                            desktop.key(
                                id, key, ctrl, shift, alt, &conn, &bookmarks, &atoms, screen_num,
                            )?;
                        }
                    }
                }
                Event::SelectionRequest(e) => {
                    x11_clipboard.handle_selection_request(&conn, e)?;
                }
                Event::SelectionClear(e) => {
                    x11_clipboard.handle_selection_clear(e);
                }
                Event::SelectionNotify(e) => {
                    desktop.deliver_paste(x11_clipboard.handle_selection_notify(&conn, e)?);
                }
                Event::PropertyNotify(e) => {
                    desktop.deliver_paste(x11_clipboard.handle_property_notify(&conn, e)?);
                }
                Event::ClientMessage(e) if e.data.as_data32()[0] == close => {
                    if let Some(id) = desktop.window_id(e.window) {
                        desktop.close_window(id, false, &conn)?;
                    }
                }
                Event::DestroyNotify(e) => {
                    if let Some(id) = desktop.window_id(e.window) {
                        desktop.close_window(id, true, &conn)?;
                    }
                }
                Event::FocusIn(e) => {
                    if let Some(id) = desktop.window_id(e.event) {
                        desktop.focus_window(id)?;
                    }
                }
                _ => {}
            }
            if clipboard_input {
                desktop.queue_clipboard(&conn, &mut x11_clipboard)?;
            }
            if desktop.space.is_empty() {
                return Ok(());
            }
        };
        for (_, app) in desktop.space.tabs_mut() {
            app.poll();
        }
        x11_clipboard.expire_stale(&conn, Instant::now())?;
        desktop.queue_clipboard(&conn, &mut x11_clipboard)?;
        desktop.deliver_paste(x11_clipboard.start_queued_paste(&conn)?);
        let ids = desktop.space.tabs().map(|(id, _)| id).collect::<Vec<_>>();
        for id in ids {
            if let Some(req) = desktop
                .space
                .get_mut(id)
                .unwrap()
                .take_new_tab_request_full()
                && let Some(location) = desktop.space.location(id)
            {
                desktop.fresh_tab_with_focus(
                    location.pane,
                    Some(req.url),
                    !req.background,
                    &bookmarks,
                    &conn,
                )?;
            }
            if desktop
                .space
                .get_mut(id)
                .unwrap()
                .take_restore_session_request()
                && !desktop.previous_session.is_empty()
                && let Some(location) = desktop.space.location(id)
            {
                desktop.restore_session(id, |host, url, focus| {
                    host.fresh_tab_with_focus(location.pane, Some(url), focus, &bookmarks, &conn)
                })?;
            }
            let hist_changes = desktop.space.get_mut(id).unwrap().take_history_changes();
            if !hist_changes.is_empty() {
                let updated = match history.apply_batch(&hist_changes) {
                    Ok(entries) => entries,
                    Err(_) => desktop
                        .space
                        .get(id)
                        .map(|a| a.browsing_history().to_vec())
                        .unwrap_or_default(),
                };
                for (_, app) in desktop.space.tabs_mut() {
                    app.set_browsing_history(updated.clone());
                    if matches!(app.page_url(), "chrome://history" | "chrome://newtab") {
                        app.refresh_current_internal_page();
                    }
                }
            }
            let pending_downloads = desktop.space.get_mut(id).unwrap().take_pending_downloads();
            let frame_id = target_name(desktop.initial_tab, id);
            for pending in pending_downloads {
                let result =
                    save_cdp_or_user_download(&pending, &downloads, cdp.as_ref(), &frame_id);
                let message = match &result {
                    Ok(path) => {
                        let name = path
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or(&pending.suggested_filename);
                        format!("Saved download: {name}")
                    }
                    Err(error) => format!("Download failed: {error}"),
                };
                let app = desktop.space.get_mut(id).unwrap();
                app.complete_download(pending.id, result.map(|path| path.display().to_string()));
                desktop.notify(message);
            }
            if let Some(message) = desktop.space.get_mut(id).unwrap().take_download_warning() {
                desktop.notify(message);
            }
            for done in desktop.space.get_mut(id).unwrap().take_download_results() {
                for (tid, other) in desktop.space.tabs_mut() {
                    if tid != id {
                        other.merge_download(done.clone());
                    }
                }
            }
            let refresh = desktop.space.get_mut(id).unwrap().take_bookmark_refresh();
            let change = desktop.space.get_mut(id).unwrap().take_bookmark_change();
            if refresh || change.is_some() {
                let result = if let Some(change) = &change {
                    bookmarks.apply(change)
                } else {
                    bookmarks.load()
                };
                match result {
                    Ok(entries) => {
                        for (_, app) in desktop.space.tabs_mut() {
                            app.set_bookmarks(entries.clone());
                            if matches!(app.page_url(), "chrome://bookmarks" | "chrome://newtab") {
                                app.refresh_current_internal_page();
                            }
                        }
                        if let Some(change) = change {
                            desktop.space.get_mut(id).unwrap().set_bookmark_status(
                                match change {
                                    mg_chassis::bookmarks::BookmarkChange::Add(_) => {
                                        "Bookmark saved"
                                    }
                                    mg_chassis::bookmarks::BookmarkChange::Remove(_) => {
                                        "Bookmark removed"
                                    }
                                }
                                .into(),
                            );
                        }
                    }
                    Err(error) => desktop
                        .space
                        .get_mut(id)
                        .unwrap()
                        .set_bookmark_status(error),
                }
            }
        }
        let current_session = desktop.session_tabs();
        if current_session != last_seen_session {
            if clear_notice.is_some() {
                last_seen_session = current_session;
            } else if !current_session.is_empty() {
                if let Err(error) = session_store.save(&current_session) {
                    eprintln!("SESSION: {error}");
                    desktop.notify("Could not save open tabs");
                }
                last_seen_session = current_session;
            }
        }
        while let Ok(theme) = system_themes.try_recv() {
            desktop.system_theme = theme;
            for (_, app) in desktop.space.tabs_mut() {
                app.set_system_theme(theme);
            }
            desktop.dirty_all();
        }
        let mut geometry_changed = false;
        if Instant::now() >= next_scale_check {
            let scale = platform::scaling::read_scale(&conn, screen_num).unwrap_or(100);
            if desktop.system_scale != scale {
                desktop.system_scale = scale;
                for (_, app) in desktop.space.tabs_mut() {
                    app.set_system_scale(scale);
                }
                geometry_changed = true;
            }
            next_scale_check = Instant::now() + Duration::from_secs(2);
        }
        let mut preferences = None;
        for (_, app) in desktop.space.tabs_mut() {
            let theme = app.take_theme_change().is_some();
            let scale = app.take_scale_change().is_some();
            let search = app.take_search_engine_change().is_some();
            let bar = app.take_bookmarks_bar_change().is_some();
            if theme || scale || search || bar {
                preferences = Some(Preferences {
                    theme: app.theme_preference(),
                    scale: app.scale_preference(),
                    search_engine: app.search_engine(),
                    bookmarks_bar: app.bookmarks_bar(),
                });
                geometry_changed |= scale;
            }
        }
        if let Some(preferences) = preferences {
            let status = match settings.save(preferences) {
                Ok(()) => "Settings saved".into(),
                Err(error) => {
                    eprintln!("SETTINGS: {error}");
                    format!("Session only: {error}")
                }
            };
            for (_, app) in desktop.space.tabs_mut() {
                app.set_theme_preference(preferences.theme);
                app.set_scale_preference(preferences.scale);
                app.set_search_engine(preferences.search_engine);
                app.set_bookmarks_bar(preferences.bookmarks_bar);
                app.set_settings_status(status.clone());
                if app.page_url() == "chrome://settings" {
                    app.refresh_current_internal_page();
                }
            }
            desktop.dirty_all();
        }
        if geometry_changed {
            desktop.cancel_drag(&conn)?;
            desktop.sync_geometry(&conn)?;
        }
        let windows = desktop.native.keys().copied().collect::<Vec<_>>();
        for id in windows {
            let theme = desktop
                .space
                .get(desktop.active_in(id))
                .unwrap()
                .effective_theme();
            let native = desktop.native.get_mut(&id).unwrap();
            if native.theme != Some(theme) {
                conn.change_property8(
                    PropMode::REPLACE,
                    native.xid,
                    atoms.theme,
                    atoms.utf8,
                    if theme == ColorScheme::Dark {
                        b"dark"
                    } else {
                        b""
                    },
                )?;
                native.theme = Some(theme);
                native.dirty = true;
            }
        }
        let requested = desktop.space.tabs_mut().fold(false, |requested, (_, app)| {
            app.take_update_request() || requested
        });
        if !update_running
            && !restart_ready
            && (requested || (auto_update && Instant::now() >= next_update))
        {
            update_running = true;
            next_update = Instant::now() + Duration::from_secs(24 * 60 * 60);
            update_status = "Checking for updates...".into();
            update_progress = None;
            for (_, app) in desktop.space.tabs_mut() {
                app.set_update_status(update_status.clone());
            }
            let tx = update_tx.clone();
            let target = executable.clone();
            thread::spawn(move || {
                let result = updater::update_with_progress(&target, &mut |event| {
                    let _ = tx.send(event);
                });
                let _ = tx.send(updater::UpdateEvent::Finished(result));
            });
        }
        while let Ok(event) = update_rx.try_recv() {
            match event {
                updater::UpdateEvent::Status(status) => {
                    update_status = status.into();
                    update_progress = None;
                    for (_, app) in desktop.space.tabs_mut() {
                        app.set_update_status(update_status.clone());
                    }
                }
                updater::UpdateEvent::Download { received, total } => {
                    update_progress = Some((received, total));
                    for (_, app) in desktop.space.tabs_mut() {
                        app.set_update_progress(received, total);
                    }
                }
                updater::UpdateEvent::Finished(result) => {
                    update_running = false;
                    restart_ready = result
                        .as_ref()
                        .is_ok_and(|message| message.starts_with("Installed "));
                    update_status =
                        result.unwrap_or_else(|error| format!("Update failed: {error}"));
                    update_progress = None;
                    eprintln!("UPDATE: {update_status}");
                    for (_, app) in desktop.space.tabs_mut() {
                        app.set_restart_available(restart_ready);
                        app.set_update_status(update_status.clone());
                    }
                }
            }
        }
        let count = desktop.space.tabs().count();
        if membership_changed(&mut last_tabs, &desktop.space) {
            for (_, app) in desktop.space.tabs_mut() {
                app.set_restart_tab_count(count);
                app.set_restart_available(restart_ready);
                app.set_update_status(update_status.clone());
                if let Some((received, total)) = update_progress {
                    app.set_update_progress(received, total);
                }
                app.set_debugging(cdp.is_some());
            }
        }
        let restart = desktop.space.tabs_mut().fold(false, |requested, (_, app)| {
            app.take_restart_request() || requested
        });
        if restart && restart_ready {
            let urls = desktop
                .space
                .windows()
                .flat_map(|(_, window)| window.panes())
                .flat_map(|pane| pane.tabs())
                .map(|&tab| {
                    let url = desktop.space.get(tab).unwrap().page_url();
                    crate::restart::committed_url(url).to_owned()
                })
                .collect::<Vec<_>>();
            match crate::restart::launch_in_profile(
                &executable,
                &urls,
                restart_scripts,
                auto_update,
                data_dir,
            ) {
                Ok(child) => {
                    eprintln!("RESTART: launched pid={}", child.id());
                    return Ok(());
                }
                Err(error) => {
                    for (_, app) in desktop.space.tabs_mut() {
                        app.set_update_status(error.clone());
                    }
                }
            }
        }
        if let Some(protocol) = &mut cdp {
            if let Err(error) = desktop.tick_cdp(protocol, &bookmarks, &conn) {
                cdp = None;
                for (_, app) in desktop.space.tabs_mut() {
                    app.set_debugging(false);
                }
                desktop.notify(format!("Remote debugging stopped: {error}"));
            } else if protocol.take_close_request()
                || (remote_debugging_pipe && protocol.pipe_eof())
            {
                return Ok(());
            }
            desktop.queue_clipboard(&conn, &mut x11_clipboard)?;
        }
        if let Some(message) = clear_notice {
            desktop.notify(message);
        }
        desktop.paint(&conn, depth)?;
        let journey_result = desktop
            .space
            .tabs()
            .find_map(|(_, app)| app.journey_result());
        if let Some(success) = journey_result {
            if !success {
                drop(desktop);
                std::process::exit(2);
            }
            return Ok(());
        }
        thread::sleep(Duration::from_millis(if cdp.is_some() { 2 } else { 16 }));
    }
}

#[cfg(test)]
mod display_coordinate_tests {
    use super::*;

    #[test]
    fn target_identity_keeps_initial_alias_and_survives_native_moves_without_reuse() {
        let mut space = Workspace::new(Limits::default()).unwrap();
        let initial = space.open_window("initial").unwrap();
        assert_ne!(initial.tab.get(), 1);
        let second = space.open_tab(initial.pane, "second").unwrap();
        let second_name = format!("page-{}", second.get());
        assert_eq!(target_name(initial.tab, initial.tab), "page-1");
        assert_eq!(target_tab(&space, initial.tab, "page-1"), Ok(initial.tab));
        assert_eq!(target_tab(&space, initial.tab, &second_name), Ok(second));
        for invalid in [
            "page-0",
            "page-01",
            "page-+1",
            "frame-1",
            "page-18446744073709551616",
        ] {
            assert!(target_tab(&space, initial.tab, invalid).is_err());
        }
        assert!(target_tab(&space, initial.tab, &format!("page-{}", initial.tab.get())).is_err());

        let plan = space.prepare_detach(second).unwrap();
        space.commit_detach(plan).unwrap();
        assert_eq!(target_tab(&space, initial.tab, &second_name), Ok(second));
        space.move_tab(second, initial.pane, 0).unwrap();
        assert_eq!(target_tab(&space, initial.tab, &second_name), Ok(second));
        space.select_tab(initial.tab).unwrap();
        assert_eq!(target_tab(&space, initial.tab, &second_name), Ok(second));

        space.close_tab(initial.tab).unwrap();
        assert!(target_tab(&space, initial.tab, "page-1").is_err());
        assert_eq!(target_tab(&space, initial.tab, &second_name), Ok(second));
        let replacement = space.open_tab(initial.pane, "replacement").unwrap();
        assert!(replacement.get() > second.get());
        assert_ne!(target_name(initial.tab, replacement), "page-1");
        assert!(target_tab(&space, initial.tab, "page-1").is_err());
    }

    #[test]
    fn target_close_guard_rejects_stale_and_final_tabs_without_changing_selection() {
        let mut space = Workspace::new(Limits::default()).unwrap();
        let initial = space.open_window("initial").unwrap();
        assert!(closable_target(&space, initial.tab, "page-1").is_err());
        assert_eq!(space.active_tab(), Some(initial.tab));
        assert_eq!(space.tabs().count(), 1);
        let second = space.open_tab(initial.pane, "second").unwrap();
        let second_name = target_name(initial.tab, second);
        assert_eq!(
            closable_target(&space, initial.tab, "page-1"),
            Ok(initial.tab)
        );
        assert_eq!(
            closable_target(&space, initial.tab, &second_name),
            Ok(second)
        );
        assert!(closable_target(&space, initial.tab, "page-999").is_err());
        assert_eq!(space.active_tab(), Some(second));
        space.close_tab(initial.tab).unwrap();
        assert!(closable_target(&space, initial.tab, "page-1").is_err());
        assert!(closable_target(&space, initial.tab, &second_name).is_err());
        assert_eq!(space.active_tab(), Some(second));
        assert_eq!(space.get(second), Some(&"second"));
        assert_eq!(space.tabs().count(), 1);
    }

    fn two_windows() -> (Desktop, crate::workspace::Opened, crate::workspace::Opened) {
        let app = || {
            App::new(
                platform::load_fonts().unwrap(),
                std::sync::Arc::new(mg_chassis::scripts::DisabledScripts),
            )
        };
        let mut space = Workspace::new(Limits::default()).unwrap();
        let first = space.open_window(app()).map_err(|r| r.error).unwrap();
        let second = space.open_window(app()).map_err(|r| r.error).unwrap();
        space.focus_pane(first.pane).unwrap();
        let desktop = Desktop {
            space,
            root: 0,
            native: BTreeMap::new(),
            initial_tab: first.tab,
            strip: false,
            drag: None,
            fonts: platform::load_fonts().unwrap(),
            system_theme: ColorScheme::Light,
            system_scale: 100,
            scripts: false,
            interactive_scripts: false,
            session: mg_chassis::net::Session::default(),
            notice: None,
            titles: BTreeMap::new(),
            closed_tabs: Vec::new(),
            previous_session: Vec::new(),
            tab_menu: None,
        };
        (desktop, first, second)
    }

    #[test]
    fn clearing_with_unavailable_history_still_forgets_recently_closed_tabs() {
        let (mut desktop, _, _) = two_windows();
        desktop.record_closed_url("https://example.test/closed");
        desktop.record_closed_url("chrome://history");
        assert_eq!(desktop.closed_tabs.len(), 2);
        let result = desktop.clear_saved_data(
            Ok(()),
            &crate::history::HistoryStore::at_path(PathBuf::new()),
            &crate::session_store::SessionStore::at_path(PathBuf::new()),
        );
        assert_eq!(result, "Could not clear saved history");
        assert!(desktop.closed_tabs.is_empty());
        assert_eq!(desktop.space.tabs().count(), 2);
    }

    #[test]
    fn pending_navigation_keeps_the_displayed_page_in_the_session() {
        use std::io::{BufRead, BufReader, ErrorKind, Write};

        let (mut desktop, first, _) = two_windows();
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        server.set_nonblocking(true).unwrap();
        let origin = format!("http://{}", server.local_addr().unwrap());
        let url = format!("{origin}/shown");
        let page = desktop.space.get_mut(first.tab).unwrap();
        page.navigate(url.clone(), None, true);
        let timeout = Duration::from_secs(5);
        let deadline = Instant::now() + timeout;
        let mut socket = loop {
            match server.accept() {
                Ok((socket, _)) => break socket,
                Err(e) if e.kind() == ErrorKind::WouldBlock && Instant::now() < deadline => {
                    thread::sleep(Duration::from_millis(5))
                }
                Err(e) => panic!("session fixture: {e}"),
            }
        };
        socket.set_nonblocking(false).unwrap();
        socket.set_read_timeout(Some(timeout)).unwrap();
        socket.set_write_timeout(Some(timeout)).unwrap();
        let mut lines = BufReader::new(&socket).lines();
        assert!(lines.next().unwrap().unwrap().starts_with("GET /shown "));
        assert!(lines.any(|line| line.unwrap().is_empty()));
        let body = "<title>Shown</title>";
        write!(
            socket,
            "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\n\
             Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
        .unwrap();
        drop(socket);
        while page.is_loading() {
            assert!(Instant::now() < deadline, "{}", page.status());
            page.poll();
            thread::sleep(Duration::from_millis(5));
        }
        assert!(page.last_load_succeeded());
        let shown = [mg_chassis::SessionTab {
            url,
            title: "HTTP: Not secure | Shown".into(),
        }];
        assert_eq!(desktop.session_tabs(), shown);

        // Keep the second response pending and the other window on New Tab.
        let page = desktop.space.get_mut(first.tab).unwrap();
        page.navigate(format!("{origin}/next"), None, true);
        assert!(page.is_loading());
        assert_eq!(desktop.session_tabs(), shown);
        let page = desktop.space.get_mut(first.tab).unwrap();
        page.handle_key(mg_chassis::Key::Escape, false, false, false);
        assert!(!page.is_loading());
        assert_eq!(desktop.session_tabs(), shown);
    }

    #[test]
    fn restore_retries_only_the_unopened_tabs_in_another_window() {
        let (mut desktop, first, second) = two_windows();
        for (_, page) in desktop.space.tabs_mut() {
            page.navigate("chrome://history".into(), None, true);
        }
        let saved = ["a", "b", "c"].map(|label| mg_chassis::SessionTab {
            url: format!("https://example.test/{label}"),
            title: label.into(),
        });
        desktop.previous_session = saved.to_vec();
        let mut opened = vec![];
        for (tab, limit) in [(first.tab, 0), (first.tab, 1), (second.tab, 3)] {
            let start = opened.len();
            desktop
                .restore_session(tab, |_, url, focus| {
                    assert_eq!(focus, opened.len() == start);
                    if opened.len() == limit {
                        return Ok(false);
                    }
                    opened.push(url);
                    Ok(true)
                })
                .unwrap();
            assert_eq!(opened.len(), limit);
            assert_eq!(desktop.previous_session, saved[limit..]);
            for (_, page) in desktop.space.tabs() {
                assert_eq!(page.previous_session(), &saved[limit..]);
            }
        }
        assert_eq!(opened, saved.map(|entry| entry.url));
    }

    #[test]
    fn native_focus_transfer_cancels_old_press_but_same_window_focus_preserves_it() {
        let (mut desktop, first, second) = two_windows();
        let first_app = desktop.space.get_mut(first.tab).unwrap();
        let baseline = first_app.paint().pixels;
        let menu_x = first_app.width() as i32 - 40;
        first_app.pointer_down(menu_x, 20);
        desktop.focus_window(second.window).unwrap();
        assert_eq!(desktop.space.focused_window(), Some(second.window));
        let first_app = desktop.space.get_mut(first.tab).unwrap();
        first_app.pointer_up(menu_x, 20);
        assert_eq!(first_app.paint().pixels, baseline);

        desktop.focus_window(first.window).unwrap();
        desktop
            .space
            .get_mut(first.tab)
            .unwrap()
            .pointer_down(menu_x, 20);
        // X11 sends focus notifications during grabs without changing windows.
        desktop.focus_window(first.window).unwrap();
        let first_app = desktop.space.get_mut(first.tab).unwrap();
        first_app.pointer_up(menu_x, 20);
        assert_ne!(
            first_app.paint().pixels,
            baseline,
            "same-window focus must still open the menu"
        );
    }

    #[test]
    fn native_pixels_belong_to_the_logical_cell_that_painted_them() {
        for percent in 75..=300 {
            let canvas = Canvas::new_scaled(1, 1, 0, f32::from(percent) / 100.);
            for pixel in 0..1024 {
                let x = i64::from(logical_coordinate(pixel, percent));
                let p = i64::from(pixel);
                assert!(
                    canvas.physical_edge(x) <= p && p < canvas.physical_edge(x + 1),
                    "physical {p} mapped to {x} at {percent}%"
                );
            }
        }
    }

    #[test]
    fn native_coordinates_and_sizes_follow_the_same_scale() {
        for percent in [75, 100, 125, 150, 175, 200, 250, 300] {
            assert_eq!(scaled_dimension(400, percent), 4 * u32::from(percent));
            assert_eq!(logical_coordinate((4 * percent) as i16, percent), 400);
            assert_eq!(
                logical_coordinate(-1, percent),
                -1 - i32::from(percent == 75)
            );
        }
        assert_eq!(logical_coordinate(501, 200), 250);
        assert_eq!(scaled_dimension(u32::MAX, 300), u32::MAX);
    }

    #[test]
    fn same_count_replacement_receives_shared_host_state_but_moves_do_not_reset_it() {
        let mut space = Workspace::new(Limits::default()).unwrap();
        let first = space.open_window(()).unwrap();
        let second = space.open_tab(first.pane, ()).unwrap();
        let mut previous = Vec::new();
        assert!(membership_changed(&mut previous, &space));
        assert!(!membership_changed(&mut previous, &space));
        space.close_tab(second).unwrap();
        let replacement = space.open_tab(first.pane, ()).unwrap();
        assert_eq!(space.tabs().count(), 2);
        assert!(membership_changed(&mut previous, &space));
        let plan = space.prepare_detach(replacement).unwrap();
        space.commit_detach(plan).unwrap();
        assert!(!membership_changed(&mut previous, &space));
    }
}

#[cfg(test)]
mod headless_tests {
    use super::*;
    #[test]
    fn selected_tabs_start_with_their_profiles_history_and_preferences() {
        use mg_chassis::{history::HistoryChange, omnibox::SearchEngine};
        let dir = std::env::temp_dir().join(format!("mg-headless-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let settings = Settings::at_path(dir.join("settings.json"));
        settings
            .save(Preferences {
                search_engine: SearchEngine::Wikipedia,
                ..Default::default()
            })
            .unwrap();
        let mut tabs = HeadlessTabs {
            fonts: platform::load_fonts().unwrap(),
            session: mg_chassis::net::Session::new(),
            bookmarks: crate::bookmarks::BookmarkStore::at_path(dir.join("bookmarks.json")),
            history: crate::history::HistoryStore::at_path(dir.join("history.json")),
            scripts: false,
            interactive_scripts: false,
            debugging: true,
            selected: Some((settings, Vec::new())),
        };
        let visits = tabs
            .history
            .apply_batch(&[HistoryChange::Record {
                url: "https://fixture.example/".into(),
                title: "Marker".into(),
                timestamp_secs: 123,
            }])
            .unwrap();
        for blank in [true, false] {
            let page = tabs.open(blank);
            assert_eq!(page.browsing_history(), &visits);
            assert_eq!(page.search_engine(), SearchEngine::Wikipedia);
        }
        tabs.selected = None;
        let page = tabs.open(true);
        assert!(page.browsing_history().is_empty());
        assert_ne!(page.search_engine(), SearchEngine::Wikipedia);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
