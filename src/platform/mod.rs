//! Linux/X11 host facilities. Engines do not depend on this crate.
pub mod appearance;
pub mod clipboard;
pub mod scaling;
pub mod script_worker;
pub mod worker_memory;

use mg_chassis::{
    Key,
    scripts::{ScriptRuntime, ScriptSession, SessionUpdate, SourceWireMode},
};
use mg_sparkle::{
    js_browser::Request,
    page_session::{SessionInput, SessionReply, TaskPump, automation::AutomationRequest},
    paint::Fonts,
};
use std::time::Duration;

/// A fresh service for one Browser. Its children re-exec the current executable,
/// which must dispatch the worker CLI modes before creating any other services.
#[derive(Default)]
pub struct LinuxScripts {
    pool: script_worker::ChildPool,
    observer: mg_sparkle::page_session::observer::ObserverInit,
    interactive: bool,
}

impl LinuxScripts {
    /// Interactive desktop page profile (`boa-interactive-page-v1`), keeping the
    /// identical seccomp/FD/FSIZE worker boundary with interactive opcode/heap headroom.
    pub fn interactive() -> Self {
        Self {
            pool: script_worker::ChildPool::default(),
            observer: mg_sparkle::page_session::observer::ObserverInit::Disabled,
            interactive: true,
        }
    }

    /// Trusted control-host capability, never selected from page contents.
    /// The caller must verify its entire input inventory before `start`.
    pub fn with_observer(observer: mg_sparkle::page_session::observer::ObserverInit) -> Self {
        Self {
            pool: script_worker::ChildPool::default(),
            observer,
            interactive: false,
        }
    }
}

impl ScriptRuntime for LinuxScripts {
    fn observer_expectation(&self) -> mg_sparkle::page_session::observer::ObserverExpectation {
        self.observer.expectation()
    }
    fn source_wire_mode(&self) -> SourceWireMode {
        if script_worker::legacy_test_mode() {
            SourceWireMode::Legacy
        } else {
            SourceWireMode::Modern
        }
    }
    fn is_interactive(&self) -> bool {
        self.interactive
            && !script_worker::legacy_test_mode()
            && matches!(
                self.observer,
                mg_sparkle::page_session::observer::ObserverInit::Disabled
            )
    }
    fn set_generation(&self, generation: u64) -> Result<(), String> {
        self.pool.set_generation(generation)
    }
    fn start(
        &self,
        request: Request,
        generation: u64,
    ) -> Result<(Box<dyn ScriptSession>, SessionReply), String> {
        let interactive = self.interactive
            && !script_worker::legacy_test_mode()
            && matches!(
                self.observer,
                mg_sparkle::page_session::observer::ObserverInit::Disabled
            );
        script_worker::Session::start_with_platform_and_profile(
            request,
            generation,
            self.pool.clone(),
            self.observer,
            mg_sparkle::page_session::platform::PlatformInit::default(),
            interactive,
        )
        .map(|(session, reply)| (Box::new(session) as Box<dyn ScriptSession>, reply))
    }
    fn start_with_platform(
        &self,
        request: Request,
        generation: u64,
        platform: mg_sparkle::page_session::platform::PlatformInit,
    ) -> Result<(Box<dyn ScriptSession>, SessionReply), String> {
        let constrained = script_worker::legacy_test_mode()
            || !matches!(
                self.observer,
                mg_sparkle::page_session::observer::ObserverInit::Disabled
            );
        let effective = if constrained {
            mg_sparkle::page_session::platform::PlatformInit::default()
        } else {
            platform
        };
        script_worker::Session::start_with_platform_and_profile(
            request,
            generation,
            self.pool.clone(),
            self.observer,
            effective,
            self.interactive && !constrained,
        )
        .map(|(session, reply)| (Box::new(session) as Box<dyn ScriptSession>, reply))
    }
    fn close(&self) {
        self.pool.close();
    }
    fn wait_idle(&self) -> Result<(), String> {
        self.pool.wait_idle()
    }
}
impl ScriptSession for script_worker::Session {
    fn id(&self) -> u64 {
        self.id()
    }
    fn try_dispatch(&mut self, input: SessionInput, revision: u64) -> Result<u64, String> {
        self.try_dispatch(input, revision)
    }
    fn try_task_pump(&mut self, pump: TaskPump, revision: u64) -> Result<u64, String> {
        self.try_task_pump(pump, revision)
    }
    fn try_automation(&mut self, request: AutomationRequest, revision: u64) -> Result<u64, String> {
        self.try_automation(request, revision)
    }
    fn try_console(
        &mut self,
        command: mg_sparkle::page_session::console::ConsoleCommand,
        revision: u64,
    ) -> Result<u64, String> {
        self.try_console(command, revision)
    }
    fn try_platform(
        &mut self,
        command: mg_sparkle::page_session::platform::PlatformCommand,
        revision: u64,
    ) -> Result<u64, String> {
        self.try_platform(command, revision)
    }
    fn take_console(
        &mut self,
    ) -> (
        Vec<mg_sparkle::page_session::console::ConsoleWireEntry>,
        Option<mg_sparkle::page_session::console::ConsoleResult>,
    ) {
        self.take_console()
    }
    fn try_recv(&mut self) -> Option<SessionUpdate> {
        self.try_recv().map(|update| SessionUpdate {
            generation: update.generation,
            session_id: update.session_id,
            sequence: update.sequence,
            reply: update.reply,
            automation: update.automation,
            continuation: update.continuation,
        })
    }
    fn cancel(&self) {
        self.cancel();
    }
    fn charge_active(&mut self, duration: Duration) -> Result<(), String> {
        self.charge_active(duration)
    }
}

/// Use only this keycode's row, even on maps with no Shift column.
pub fn translate_keycode(
    map: &x11rb::protocol::xproto::GetKeyboardMappingReply,
    first: u8,
    keycode: u8,
    shift: bool,
) -> Option<Key> {
    let i = usize::from(keycode.checked_sub(first)?);
    let n = usize::from(map.keysyms_per_keycode);
    let row = map.keysyms.get(i * n..(i + 1) * n)?;
    let sym = row
        .get(usize::from(shift))
        .filter(|&&sym| sym != 0)
        .or_else(|| row.first())?;
    translate_keysym(*sym)
}

/// Convert X11's key symbols at the platform boundary.
pub fn translate_keysym(sym: u32) -> Option<Key> {
    Some(match sym {
        0xff1b => Key::Escape,
        0xff0d => Key::Enter,
        0xff08 => Key::Backspace,
        0xff63 | 0xff9e => Key::Insert,
        0xffff | 0xff9f => Key::Delete,
        // X11 commonly supplies ISO_Left_Tab for Shift+Tab, not the Tab keysym.
        0xff09 | 0xfe20 => Key::Tab,
        0xff50 => Key::Home,
        0xff51 => Key::Left,
        0xff52 => Key::Up,
        0xff53 => Key::Right,
        0xff54 => Key::Down,
        0xff55 => Key::PageUp,
        0xff56 => Key::PageDown,
        0xff57 => Key::End,
        0xffc0 => Key::FindNext,
        0xffc2 => Key::Reload,
        0xffc8 => Key::Fullscreen,
        0xffc9 => Key::DeveloperTools,
        _ => {
            let code = if sym & 0xff000000 == 0x01000000 {
                sym & 0xffffff
            } else {
                sym
            };
            let ch = char::from_u32(code)?;
            // ISO modifiers and dead keys occupy the 0xfe00 block.
            if ch.is_control() || (0xfe00..=0xffff).contains(&sym) {
                return None;
            }
            Key::Character(ch)
        }
    })
}
pub fn load_fonts() -> Result<Fonts, String> {
    if let Some(path) = std::env::var_os("MGBROWSER_FONT") {
        return load_font_path(std::path::Path::new(&path));
    }
    let paths = [
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
        "/usr/share/fonts/truetype/liberation2/LiberationSans-Regular.ttf",
    ];
    let mut failures = Vec::new();
    for path in paths {
        match load_font_path(std::path::Path::new(path)) {
            Ok(fonts) => return Ok(fonts),
            Err(error) => failures.push(error),
        }
    }
    Err(format!(
        "No usable font found. Set MGBROWSER_FONT to a TrueType/OpenType font file. {}",
        failures.join("; ")
    ))
}

fn load_font_path(path: &std::path::Path) -> Result<Fonts, String> {
    let bytes = std::fs::read(path)
        .map_err(|error| format!("Cannot read font {}: {error}", path.display()))?;
    // Discover only known sibling files; parsing/shaping remains in Rust. Custom
    // faces can explicitly supply their bold companion without a font service.
    let bold_path = std::env::var_os("MGBROWSER_FONT_BOLD")
        .map(std::path::PathBuf::from)
        .or_else(|| match path.file_name()?.to_str()? {
            "DejaVuSans.ttf" => Some(path.with_file_name("DejaVuSans-Bold.ttf")),
            "LiberationSans-Regular.ttf" => Some(path.with_file_name("LiberationSans-Bold.ttf")),
            _ => None,
        });
    let bold = bold_path.and_then(|path| std::fs::read(path).ok());
    Fonts::from_bytes_with_bold(bytes, bold)
        .map_err(|error| format!("Font {}: {error}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_arrow_keysyms_reach_browser_controls() {
        assert!(matches!(translate_keysym(0xff51), Some(Key::Left)));
        assert!(matches!(translate_keysym(0xff52), Some(Key::Up)));
        assert!(matches!(translate_keysym(0xff53), Some(Key::Right)));
        assert!(matches!(translate_keysym(0xff54), Some(Key::Down)));
        assert!(matches!(translate_keysym(0xff09), Some(Key::Tab)));
        assert!(matches!(translate_keysym(0xfe20), Some(Key::Tab)));
        assert!(matches!(translate_keysym(0xffc0), Some(Key::FindNext)));
        assert!(matches!(translate_keysym(0xffc8), Some(Key::Fullscreen)));
        assert!(matches!(
            translate_keysym(0xffc9),
            Some(Key::DeveloperTools)
        ));
    }
}
