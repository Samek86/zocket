//! Window shortcuts from `packages/rocketchat-ui-master/client/main.js`.
//!
//! Ctrl or Command + P, and Ctrl or Command + K, open the sidebar spotlight
//! (`toolbarSearch.show`). Shift+Esc and Ctrl+Esc ask to mark every open
//! unread room read. A live IME preedit keeps the key. Escape while a message
//! is being edited stays with the composer (`chatMessages.keydown` stops it).

/// What the window should do with one key press.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppShortcut {
    /// The focused field, or the IME, handles the key.
    Pass,
    /// Open the sidebar search field.
    Spotlight,
    /// Open the room message search (Ctrl/Cmd+F), like the official client.
    RoomSearch,
    /// Confirm, then `readMessages` for every open unread room.
    MarkAllRead,
}

/// The second `keydown` listener in `rocketchat-ui-master/client/main.js`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TypeToFocus {
    /// Not one of the keys that listener cares about.
    Pass,
    /// `popover.close()`. The key stays with whatever is already focused.
    ClosePopover,
    /// Focus `.rc-message-box__textarea`. The key itself is not inserted.
    FocusComposer,
}

/// DOM `keyCode` for the keys `type-to-focus` can match.
///
/// `(keyCode > 45 && keyCode < 91) || keyCode === 8` is Backspace, Delete,
/// `0`-`9`, and `A`-`Z`. Other physical keys (space, slash, arrows, the
/// Japanese yen and hankaku keys) stay 0 so they do not steal focus.
pub fn dom_key_code(code: slint::winit_030::winit::keyboard::KeyCode) -> u32 {
    use slint::winit_030::winit::keyboard::KeyCode;
    const LETTERS: [KeyCode; 26] = [
        KeyCode::KeyA,
        KeyCode::KeyB,
        KeyCode::KeyC,
        KeyCode::KeyD,
        KeyCode::KeyE,
        KeyCode::KeyF,
        KeyCode::KeyG,
        KeyCode::KeyH,
        KeyCode::KeyI,
        KeyCode::KeyJ,
        KeyCode::KeyK,
        KeyCode::KeyL,
        KeyCode::KeyM,
        KeyCode::KeyN,
        KeyCode::KeyO,
        KeyCode::KeyP,
        KeyCode::KeyQ,
        KeyCode::KeyR,
        KeyCode::KeyS,
        KeyCode::KeyT,
        KeyCode::KeyU,
        KeyCode::KeyV,
        KeyCode::KeyW,
        KeyCode::KeyX,
        KeyCode::KeyY,
        KeyCode::KeyZ,
    ];
    const DIGITS: [KeyCode; 10] = [
        KeyCode::Digit0,
        KeyCode::Digit1,
        KeyCode::Digit2,
        KeyCode::Digit3,
        KeyCode::Digit4,
        KeyCode::Digit5,
        KeyCode::Digit6,
        KeyCode::Digit7,
        KeyCode::Digit8,
        KeyCode::Digit9,
    ];
    if let Some(index) = LETTERS.iter().position(|item| *item == code) {
        return 65 + index as u32;
    }
    if let Some(index) = DIGITS.iter().position(|item| *item == code) {
        return 48 + index as u32;
    }
    match code {
        KeyCode::Backspace => 8,
        KeyCode::Delete => 46,
        _ => 0,
    }
}

/// `true` when the listener would focus the message box.
///
/// Ctrl or Command closes the popover and does not move focus. A focused
/// field, the photo viewer (`#pswp`), or a missing textarea also leave the
/// key where it is. `composing` is an IME preedit: the key belongs to the
/// input method and must not move focus.
pub fn type_to_focus(
    key_code: u32,
    ctrl: bool,
    meta: bool,
    field_focused: bool,
    lightbox: bool,
    composer_present: bool,
    composing: bool,
) -> TypeToFocus {
    if composing {
        return TypeToFocus::Pass;
    }
    if ctrl || meta {
        return TypeToFocus::ClosePopover;
    }
    if !((key_code > 45 && key_code < 91) || key_code == 8) {
        return TypeToFocus::Pass;
    }
    if field_focused || lightbox || !composer_present {
        return TypeToFocus::ClosePopover;
    }
    TypeToFocus::FocusComposer
}

/// `key` is `"p"`, `"k"`, or `"Escape"`. `ctrl` is Control, `meta` is Command.
pub fn app_shortcut(
    key: &str,
    ctrl: bool,
    meta: bool,
    shift: bool,
    composing: bool,
    editing: bool,
) -> AppShortcut {
    if composing {
        return AppShortcut::Pass;
    }
    let command = ctrl || meta;
    if command && !shift && (key.eq_ignore_ascii_case("p") || key.eq_ignore_ascii_case("k")) {
        return AppShortcut::Spotlight;
    }
    if command && !shift && key.eq_ignore_ascii_case("f") {
        return AppShortcut::RoomSearch;
    }
    if key == "Escape" && (shift || ctrl) && !editing {
        return AppShortcut::MarkAllRead;
    }
    AppShortcut::Pass
}

/// Placeholder `toolbar.js` `getPlaceholder` builds on a desktop.
/// macOS uses ⌘+K. Every other desktop uses ⌃+K. The word is the `Search` string.
pub fn search_placeholder(search: &str, mac: bool) -> String {
    let keys = if mac { "\u{2318}+K" } else { "\u{2303}+K" };
    format!("{search} ({keys})")
}

#[cfg(test)]
mod tests {
    use super::{
        app_shortcut, dom_key_code, search_placeholder, type_to_focus, AppShortcut, TypeToFocus,
    };
    use slint::winit_030::winit::keyboard::KeyCode;

    #[test]
    fn ctrl_p_and_ctrl_k_open_spotlight() {
        assert_eq!(
            app_shortcut("p", true, false, false, false, false),
            AppShortcut::Spotlight
        );
        assert_eq!(
            app_shortcut("K", false, true, false, false, false),
            AppShortcut::Spotlight
        );
        assert_eq!(
            app_shortcut("p", true, false, true, false, false),
            AppShortcut::Pass
        );
        assert_eq!(
            app_shortcut("p", false, false, false, false, false),
            AppShortcut::Pass
        );
    }

    #[test]
    fn ctrl_f_opens_room_search() {
        assert_eq!(
            app_shortcut("f", true, false, false, false, false),
            AppShortcut::RoomSearch
        );
        assert_eq!(
            app_shortcut("F", false, true, false, false, false),
            AppShortcut::RoomSearch
        );
        assert_eq!(
            app_shortcut("f", true, false, true, false, false),
            AppShortcut::Pass
        );
        assert_eq!(
            app_shortcut("f", false, false, false, false, false),
            AppShortcut::Pass
        );
        assert_eq!(
            app_shortcut("f", true, false, false, true, false),
            AppShortcut::Pass
        );
    }

    #[test]
    fn shift_esc_and_ctrl_esc_mark_all_read() {
        assert_eq!(
            app_shortcut("Escape", false, false, true, false, false),
            AppShortcut::MarkAllRead
        );
        assert_eq!(
            app_shortcut("Escape", true, false, false, false, false),
            AppShortcut::MarkAllRead
        );
        assert_eq!(
            app_shortcut("Escape", false, false, false, false, false),
            AppShortcut::Pass
        );
        assert_eq!(
            app_shortcut("Escape", false, true, false, false, false),
            AppShortcut::Pass
        );
    }

    #[test]
    fn a_preedit_or_an_edit_keeps_the_key() {
        assert_eq!(
            app_shortcut("k", true, false, false, true, false),
            AppShortcut::Pass
        );
        assert_eq!(
            app_shortcut("Escape", false, false, true, true, false),
            AppShortcut::Pass
        );
        assert_eq!(
            app_shortcut("Escape", false, false, true, false, true),
            AppShortcut::Pass
        );
        assert_eq!(
            app_shortcut("p", true, false, false, false, true),
            AppShortcut::Spotlight
        );
    }

    #[test]
    fn typing_focuses_the_composer_only_when_nothing_else_has_the_key() {
        assert_eq!(dom_key_code(KeyCode::KeyA), 65);
        assert_eq!(dom_key_code(KeyCode::KeyZ), 90);
        assert_eq!(dom_key_code(KeyCode::Digit0), 48);
        assert_eq!(dom_key_code(KeyCode::Digit9), 57);
        assert_eq!(dom_key_code(KeyCode::Backspace), 8);
        assert_eq!(dom_key_code(KeyCode::Delete), 46);
        assert_eq!(dom_key_code(KeyCode::Space), 0);
        assert_eq!(dom_key_code(KeyCode::Slash), 0);
        assert_eq!(dom_key_code(KeyCode::IntlYen), 0);
        assert_eq!(dom_key_code(KeyCode::Backquote), 0);
        let focus = |code, ctrl, meta, field, light, present, composing| {
            type_to_focus(code, ctrl, meta, field, light, present, composing)
        };
        assert_eq!(
            focus(65, false, false, false, false, true, false),
            TypeToFocus::FocusComposer
        );
        assert_eq!(
            focus(8, false, false, false, false, true, false),
            TypeToFocus::FocusComposer
        );
        assert_eq!(
            focus(46, false, false, false, false, true, false),
            TypeToFocus::FocusComposer
        );
        assert_eq!(
            focus(48, false, false, false, false, true, false),
            TypeToFocus::FocusComposer
        );
        assert_eq!(
            focus(32, false, false, false, false, true, false),
            TypeToFocus::Pass
        );
        assert_eq!(
            focus(13, false, false, false, false, true, false),
            TypeToFocus::Pass
        );
        assert_eq!(
            focus(191, false, false, false, false, true, false),
            TypeToFocus::Pass
        );
        assert_eq!(
            focus(45, false, false, false, false, true, false),
            TypeToFocus::Pass
        );
        assert_eq!(
            focus(91, false, false, false, false, true, false),
            TypeToFocus::Pass
        );
        assert_eq!(
            focus(65, true, false, false, false, true, false),
            TypeToFocus::ClosePopover
        );
        assert_eq!(
            focus(65, false, true, false, false, true, false),
            TypeToFocus::ClosePopover
        );
        assert_eq!(
            focus(65, false, false, true, false, true, false),
            TypeToFocus::ClosePopover
        );
        assert_eq!(
            focus(65, false, false, false, true, true, false),
            TypeToFocus::ClosePopover
        );
        assert_eq!(
            focus(65, false, false, false, false, false, false),
            TypeToFocus::ClosePopover
        );
        assert_eq!(
            focus(65, false, false, false, false, true, true),
            TypeToFocus::Pass
        );
        assert_eq!(
            focus(65, false, false, true, false, true, true),
            TypeToFocus::Pass
        );
    }

    #[test]
    fn placeholder_uses_the_desktop_shortcut() {
        assert_eq!(search_placeholder("Search", false), "Search (\u{2303}+K)");
        assert_eq!(search_placeholder("検索", true), "検索 (\u{2318}+K)");
    }
}
