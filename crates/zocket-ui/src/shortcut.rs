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
    /// Confirm, then `readMessages` for every open unread room.
    MarkAllRead,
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
    use super::{app_shortcut, search_placeholder, AppShortcut};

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
    fn placeholder_uses_the_desktop_shortcut() {
        assert_eq!(search_placeholder("Search", false), "Search (\u{2303}+K)");
        assert_eq!(search_placeholder("検索", true), "検索 (\u{2318}+K)");
    }
}
