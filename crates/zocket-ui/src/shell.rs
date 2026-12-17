//! Desktop shell actions from Rocket.Chat.Electron 2.17.11 `src/scripts/menus.js`.
//!
//! Zoom uses the Electron 7 menu roles (`zoomLevel` steps of 0.5, factor
//! `1.2^level`). Back and Forward are `webview.goBack` / `goForward`. Those
//! history entries are room routes. This client has no webview, so the stack
//! is the rooms opened on the current server. `""` is home.

/// Electron's `zoomin` / `zoomout` roles add or subtract this from `zoomLevel`.
pub const ZOOM_STEP: f32 = 0.5;

/// Chromium keeps page zoom between about 25% and 500%.
const ZOOM_MIN: f32 = -7.604;
const ZOOM_MAX: f32 = 8.827;

pub fn clamp_zoom_level(level: f32) -> f32 {
    level.clamp(ZOOM_MIN, ZOOM_MAX)
}

pub fn zoom_in(level: f32) -> f32 {
    clamp_zoom_level(level + ZOOM_STEP)
}

pub fn zoom_out(level: f32) -> f32 {
    clamp_zoom_level(level - ZOOM_STEP)
}

/// `webContents.zoomFactor`: `Math.pow(1.2, zoomLevel)`.
pub fn zoom_factor(level: f32) -> f32 {
    1.2f32.powf(clamp_zoom_level(level))
}

/// Rooms opened on one server, newest at the end of `back`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RoomTrail {
    back: Vec<String>,
    current: String,
    forward: Vec<String>,
}

impl RoomTrail {
    /// `""` is the home screen (no open room). The same place twice is one entry.
    pub fn visit(&mut self, id: &str) {
        if self.current == id {
            return;
        }
        self.back.push(std::mem::take(&mut self.current));
        self.current = id.to_string();
        self.forward.clear();
    }

    pub fn back(&mut self) -> Option<String> {
        let previous = self.back.pop()?;
        self.forward.push(std::mem::take(&mut self.current));
        self.current = previous;
        Some(self.current.clone())
    }

    pub fn forward(&mut self) -> Option<String> {
        let next = self.forward.pop()?;
        self.back.push(std::mem::take(&mut self.current));
        self.current = next;
        Some(self.current.clone())
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }
}

/// First tile origin and stride in the 68px server strip (`sidebar.js`).
pub const TILE_ORIGIN: f32 = 14.0;
pub const TILE_STRIDE: f32 = 58.0;

/// Drop index while dragging a server tile. `y_px` is the pointer in the strip.
pub fn drop_index(y_px: f32, count: usize) -> usize {
    if count == 0 {
        return 0;
    }
    let raw = ((y_px - TILE_ORIGIN) / TILE_STRIDE).round();
    let index = if raw.is_finite() { raw as i32 } else { 0 };
    index.clamp(0, count as i32 - 1) as usize
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShellCommand {
    AddServer,
    Quit,
    Reload,
    ReloadIgnoringCache,
    Certificates,
    DevTools,
    Back,
    Forward,
    ZoomReset,
    ZoomIn,
    ZoomOut,
    /// Index into the saved server list. Electron binds `CommandOrControl+N`
    /// for every server; only the digit keys 1 through 8 are real shortcuts.
    Server(usize),
    Minimize,
    Close,
    Docs,
    Issue,
    Learn,
    ResetAppData,
}

/// Help menu URLs from `menus.js` `open-url`.
pub fn help_url(command: ShellCommand) -> Option<&'static str> {
    match command {
        ShellCommand::Docs => Some("https://rocket.chat/docs"),
        ShellCommand::Issue => {
            Some("https://github.com/RocketChat/Rocket.Chat.Electron/issues/new")
        }
        ShellCommand::Learn => Some("https://rocket.chat"),
        _ => None,
    }
}

/// Accelerators from `menus.js`. Nothing is taken while an IME preedit is open.
///
/// `primary` is Ctrl, or Command on macOS (`CommandOrControl`). The menu also
/// labels the Windows keys, so Ctrl is accepted on every platform.
pub fn shell_command(
    key: &str,
    ctrl: bool,
    alt: bool,
    meta: bool,
    shift: bool,
    composing: bool,
    mac: bool,
) -> Option<ShellCommand> {
    if composing || key.is_empty() {
        return None;
    }
    let primary = ctrl || (mac && meta);
    if !alt && !shift && primary {
        if let Some(index) = digit_index(key) {
            return Some(ShellCommand::Server(index));
        }
    }
    if primary && !alt && !shift && key == "0" {
        return Some(ShellCommand::ZoomReset);
    }
    if primary && !alt && (key == "+" || key == "=") {
        return Some(ShellCommand::ZoomIn);
    }
    if primary && !alt && (key == "-" || key == "_") {
        return Some(ShellCommand::ZoomOut);
    }
    let back = (!primary && alt && !shift && key == "ArrowLeft") || (mac && meta && key == "[");
    if back {
        return Some(ShellCommand::Back);
    }
    let forward = (!primary && alt && !shift && key == "ArrowRight") || (mac && meta && key == "]");
    if forward {
        return Some(ShellCommand::Forward);
    }
    // AddServer (Ctrl+N) hidden for single-server use; command kept for later.
    // if primary && !alt && !shift && key.eq_ignore_ascii_case("n") {
    //     return Some(ShellCommand::AddServer);
    // }
    if primary && !alt && !shift && key.eq_ignore_ascii_case("q") {
        return Some(ShellCommand::Quit);
    }
    if primary && !alt && !shift && key.eq_ignore_ascii_case("r") {
        return Some(ShellCommand::Reload);
    }
    if primary && !alt && shift && key.eq_ignore_ascii_case("r") {
        return Some(ShellCommand::Reload);
    }
    if primary && !alt && shift && key.eq_ignore_ascii_case("i") {
        return Some(ShellCommand::DevTools);
    }
    if primary && !alt && !shift && key.eq_ignore_ascii_case("m") {
        return Some(ShellCommand::Minimize);
    }
    if primary && !alt && !shift && key.eq_ignore_ascii_case("w") {
        return Some(ShellCommand::Close);
    }
    None
}

fn digit_index(key: &str) -> Option<usize> {
    let mut chars = key.chars();
    let digit = chars.next()?;
    if chars.next().is_some() || !('1'..='8').contains(&digit) {
        return None;
    }
    Some(digit as usize - '1' as usize)
}

/// Menu ids that are not single key presses (`menu-command` from the bar).
pub fn menu_command(id: &str) -> Option<ShellCommand> {
    Some(match id {
        "back" => ShellCommand::Back,
        "forward" => ShellCommand::Forward,
        "zoom-reset" => ShellCommand::ZoomReset,
        "zoom-in" => ShellCommand::ZoomIn,
        "zoom-out" => ShellCommand::ZoomOut,
        "reload-cache" => ShellCommand::ReloadIgnoringCache,
        "certificates" => ShellCommand::Certificates,
        "docs" => ShellCommand::Docs,
        "issue" => ShellCommand::Issue,
        "learn" => ShellCommand::Learn,
        "reset" => ShellCommand::ResetAppData,
        "devtools" => ShellCommand::DevTools,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::{
        drop_index, menu_command, shell_command, zoom_factor, zoom_in, zoom_out, RoomTrail,
        ShellCommand, ZOOM_STEP,
    };

    fn key(
        key: &str,
        ctrl: bool,
        alt: bool,
        meta: bool,
        shift: bool,
        composing: bool,
        mac: bool,
    ) -> Option<ShellCommand> {
        shell_command(key, ctrl, alt, meta, shift, composing, mac)
    }

    #[test]
    fn zoom_steps_match_electron_7_and_stop_near_the_chromium_limits() {
        assert_eq!(ZOOM_STEP, 0.5);
        assert!((zoom_factor(0.0) - 1.0).abs() < 1e-5);
        assert!((zoom_in(0.0) - 0.5).abs() < 1e-5);
        assert!((zoom_out(0.0) + 0.5).abs() < 1e-5);
        let up = zoom_factor(0.5);
        assert!(up > 1.0 && up < 1.2);
        let mut level = 0.0;
        for _ in 0..40 {
            level = zoom_in(level);
        }
        assert!(zoom_factor(level) <= 5.01);
        level = 0.0;
        for _ in 0..40 {
            level = zoom_out(level);
        }
        assert!(zoom_factor(level) >= 0.24);
    }

    #[test]
    fn room_trail_is_the_webview_back_stack() {
        let mut trail = RoomTrail::default();
        trail.visit("a");
        trail.visit("a");
        trail.visit("b");
        assert_eq!(trail.back().as_deref(), Some("a"));
        assert_eq!(trail.back().as_deref(), Some(""));
        assert!(trail.back().is_none());
        assert_eq!(trail.forward().as_deref(), Some("a"));
        assert_eq!(trail.forward().as_deref(), Some("b"));
        assert!(trail.forward().is_none());
        trail.back();
        trail.visit("c");
        assert!(trail.forward().is_none());
        assert_eq!(trail.back().as_deref(), Some("a"));
        trail.clear();
        assert!(trail.back().is_none());
        assert!(trail.forward().is_none());
    }

    #[test]
    fn ctrl_1_through_8_select_servers_and_ime_keeps_the_key() {
        assert_eq!(
            key("1", true, false, false, false, false, false),
            Some(ShellCommand::Server(0))
        );
        assert_eq!(
            key("8", true, false, false, false, false, false),
            Some(ShellCommand::Server(7))
        );
        assert_eq!(key("9", true, false, false, false, false, false), None);
        assert_eq!(key("1", false, false, false, false, false, false), None);
        assert_eq!(key("1", true, true, false, false, false, false), None);
        assert_eq!(key("1", true, false, false, true, false, false), None);
        assert_eq!(key("1", true, false, false, false, true, false), None);
        assert_eq!(
            key("3", false, false, true, false, false, true),
            Some(ShellCommand::Server(2))
        );
    }

    #[test]
    fn view_menu_keys_match_21711() {
        assert_eq!(
            key("0", true, false, false, false, false, false),
            Some(ShellCommand::ZoomReset)
        );
        assert_eq!(
            key("=", true, false, false, true, false, false),
            Some(ShellCommand::ZoomIn)
        );
        assert_eq!(
            key("-", true, false, false, false, false, false),
            Some(ShellCommand::ZoomOut)
        );
        assert_eq!(
            key("ArrowLeft", false, true, false, false, false, false),
            Some(ShellCommand::Back)
        );
        assert_eq!(
            key("ArrowRight", false, true, false, false, false, false),
            Some(ShellCommand::Forward)
        );
        assert_eq!(
            key("[", false, false, true, false, false, true),
            Some(ShellCommand::Back)
        );
        assert_eq!(
            key("]", false, false, true, false, false, true),
            Some(ShellCommand::Forward)
        );
        assert_eq!(
            key("ArrowLeft", false, true, false, false, true, false),
            None
        );
        assert_eq!(key("ArrowLeft", true, false, false, false, false, false), None);
        assert_eq!(key("n", true, false, false, false, false, false), None);
        assert_eq!(
            key("r", true, false, false, true, false, false),
            Some(ShellCommand::Reload)
        );
        assert_eq!(menu_command("certificates"), Some(ShellCommand::Certificates));
        assert_eq!(
            super::help_url(ShellCommand::Docs),
            Some("https://rocket.chat/docs")
        );
    }

    #[test]
    fn a_drag_lands_on_the_tile_under_the_pointer() {
        assert_eq!(drop_index(14.0 + 25.0, 3), 0);
        assert_eq!(drop_index(14.0 + 58.0 + 25.0, 3), 1);
        assert_eq!(drop_index(-40.0, 3), 0);
        assert_eq!(drop_index(10_000.0, 3), 2);
        assert_eq!(drop_index(0.0, 0), 0);
    }
}
