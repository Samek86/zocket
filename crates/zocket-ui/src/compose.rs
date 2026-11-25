//! What the composer should do with Enter.
//!
//! Rocket.Chat 0.74.3 reads `sendOnEnter` (`chatMessages.keydown`, falling
//! back to `Accounts_Default_User_Preferences_sendOnEnter`, which is
//! `normal`). `normal` sends on Enter and inserts a newline when Shift, Ctrl,
//! Alt, or Meta is held. `alternative` swaps those. `desktop` follows `normal`
//! when `Meteor.Device.isDesktop()` is true, which it is for this client.
//!
//! The IME owns Enter while a composition is open. Confirming a candidate
//! must not also send the message.

/// Account preference `sendOnEnter`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnterMode {
    /// Enter sends. A modifier plus Enter inserts a newline. Also the unset value.
    Normal,
    /// Enter inserts a newline. A modifier plus Enter sends.
    Alternative,
    /// `normal` on a desktop, `alternative` everywhere else.
    Desktop,
}

/// Shift, Ctrl, Alt, or the Meta key. 0.74.3 treats any of them as `withModifier`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Modifiers {
    pub shift: bool,
    pub control: bool,
    pub alt: bool,
    pub meta: bool,
}

impl Modifiers {
    fn any(self) -> bool {
        self.shift || self.control || self.alt || self.meta
    }
}

/// What to do when the composer sees the Return key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnterAction {
    /// Let the input method confirm the preedit. Do not change the message list.
    ConfirmComposition,
    /// Insert a newline into the composer.
    InsertNewline,
    /// Append the composer text to the message list and clear it.
    Send,
}

/// What the composer does with one key.
///
/// Ordinary characters and IME input must reach the text field. Returning
/// `accept` from the Slint `key-pressed` handler consumes the key, so a
/// letter never appears. Enter is consumed only to send or to insert the
/// newline 0.74.3 writes itself (`insertNewLine`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ComposerKey {
    /// The field (or the IME) handles the key. Do not send.
    PassThrough,
    /// Send the current text and do not also insert a newline.
    Send,
    /// Enter should insert `\n` at the caret and not send.
    InsertNewline,
}

/// `normal`, `alternative`, and `desktop`. Anything else, including empty, is `normal`.
pub fn enter_mode(raw: &str) -> EnterMode {
    match raw {
        "alternative" => EnterMode::Alternative,
        "desktop" => EnterMode::Desktop,
        _ => EnterMode::Normal,
    }
}

/// `true` when Enter alone sends. `desktop` is active only on a desktop client.
pub fn send_on_enter_active(mode: EnterMode, is_desktop: bool) -> bool {
    match mode {
        EnterMode::Normal => true,
        EnterMode::Alternative => false,
        EnterMode::Desktop => is_desktop,
    }
}

/// `composing` is true while the IME has a preedit. That wins over every mode.
pub fn enter_action(
    mode: EnterMode,
    mods: Modifiers,
    composing: bool,
    is_desktop: bool,
) -> EnterAction {
    if composing {
        return EnterAction::ConfirmComposition;
    }
    let active = send_on_enter_active(mode, is_desktop);
    let sending = (active && !mods.any()) || (!active && mods.any());
    if sending {
        EnterAction::Send
    } else {
        EnterAction::InsertNewline
    }
}

/// `enter` is true for the Return key. Any other key, including keys typed
/// during an IME preedit, is passed through.
pub fn composer_key(
    enter: bool,
    mode: EnterMode,
    mods: Modifiers,
    composing: bool,
    is_desktop: bool,
) -> ComposerKey {
    if !enter {
        return ComposerKey::PassThrough;
    }
    match enter_action(mode, mods, composing, is_desktop) {
        EnterAction::Send => ComposerKey::Send,
        EnterAction::InsertNewline => ComposerKey::InsertNewline,
        EnterAction::ConfirmComposition => ComposerKey::PassThrough,
    }
}

/// Insert `chunk` at the caret.
///
/// `cursor` is a UTF-8 byte offset, the same unit as Slint's
/// `TextInput.cursor-position-byte-offset`. The 0.74.3 message box reads
/// `selectionStart` and inserts `:shortcode:` there
/// (`packages/rocketchat-ui-message/client/messageBox.js`). An offset that
/// lands inside a character moves back to the character boundary so a
/// Japanese caret is not split. The caller must not use this while an IME
/// preedit is open: rewriting `text` would drop the composition.
pub fn insert_at_caret(text: &str, cursor: i32, chunk: &str) -> (String, i32) {
    let at = clamp_boundary(text, cursor);
    let mut out = String::with_capacity(text.len() + chunk.len());
    out.push_str(&text[..at]);
    out.push_str(chunk);
    out.push_str(&text[at..]);
    let caret = i32::try_from(at + chunk.len()).unwrap_or(i32::MAX);
    (out, caret)
}

fn clamp_boundary(text: &str, offset: i32) -> usize {
    if offset <= 0 {
        return 0;
    }
    let offset = offset as usize;
    if offset >= text.len() {
        return text.len();
    }
    if text.is_char_boundary(offset) {
        return offset;
    }
    let mut at = offset;
    while at > 0 && !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

#[cfg(test)]
mod tests {
    use super::{
        composer_key, enter_action, enter_mode, send_on_enter_active, ComposerKey, EnterAction,
        EnterMode, Modifiers,
    };

    fn mods(shift: bool, control: bool, alt: bool, meta: bool) -> Modifiers {
        Modifiers {
            shift,
            control,
            alt,
            meta,
        }
    }

    fn action(
        mode: EnterMode,
        shift: bool,
        control: bool,
        alt: bool,
        meta: bool,
        composing: bool,
    ) -> EnterAction {
        enter_action(mode, mods(shift, control, alt, meta), composing, true)
    }

    #[test]
    fn preference_values_map_to_the_three_modes() {
        assert_eq!(enter_mode(""), EnterMode::Normal);
        assert_eq!(enter_mode("normal"), EnterMode::Normal);
        assert_eq!(enter_mode("other"), EnterMode::Normal);
        assert_eq!(enter_mode("alternative"), EnterMode::Alternative);
        assert_eq!(enter_mode("desktop"), EnterMode::Desktop);
    }

    #[test]
    fn desktop_mode_sends_on_enter_only_on_a_desktop() {
        assert!(send_on_enter_active(EnterMode::Normal, false));
        assert!(!send_on_enter_active(EnterMode::Alternative, true));
        assert!(send_on_enter_active(EnterMode::Desktop, true));
        assert!(!send_on_enter_active(EnterMode::Desktop, false));
    }

    #[test]
    fn normal_enter_sends_and_any_modifier_inserts_a_newline() {
        assert_eq!(
            action(EnterMode::Normal, false, false, false, false, false),
            EnterAction::Send
        );
        assert_eq!(
            action(EnterMode::Normal, true, false, false, false, false),
            EnterAction::InsertNewline
        );
        assert_eq!(
            action(EnterMode::Normal, false, true, false, false, false),
            EnterAction::InsertNewline
        );
        assert_eq!(
            action(EnterMode::Normal, false, false, true, false, false),
            EnterAction::InsertNewline
        );
        assert_eq!(
            action(EnterMode::Normal, false, false, false, true, false),
            EnterAction::InsertNewline
        );
    }

    #[test]
    fn alternative_enter_inserts_a_newline_and_a_modifier_sends() {
        assert_eq!(
            action(EnterMode::Alternative, false, false, false, false, false),
            EnterAction::InsertNewline
        );
        assert_eq!(
            action(EnterMode::Alternative, true, false, false, false, false),
            EnterAction::Send
        );
        assert_eq!(
            action(EnterMode::Alternative, false, true, false, false, false),
            EnterAction::Send
        );
        assert_eq!(
            action(EnterMode::Alternative, false, false, true, false, false),
            EnterAction::Send
        );
        assert_eq!(
            action(EnterMode::Alternative, false, false, false, true, false),
            EnterAction::Send
        );
    }

    #[test]
    fn desktop_mode_matches_normal_on_this_client() {
        assert_eq!(
            action(EnterMode::Desktop, false, false, false, false, false),
            EnterAction::Send
        );
        assert_eq!(
            action(EnterMode::Desktop, true, false, false, false, false),
            EnterAction::InsertNewline
        );
        assert_eq!(
            enter_action(EnterMode::Desktop, Modifiers::default(), false, false),
            EnterAction::InsertNewline
        );
        assert_eq!(
            enter_action(
                EnterMode::Desktop,
                mods(true, false, false, false),
                false,
                false
            ),
            EnterAction::Send
        );
    }

    #[test]
    fn enter_during_composition_only_confirms() {
        assert_eq!(
            action(EnterMode::Normal, false, false, false, false, true),
            EnterAction::ConfirmComposition
        );
        assert_eq!(
            action(EnterMode::Alternative, true, false, false, false, true),
            EnterAction::ConfirmComposition
        );
        assert_eq!(
            action(EnterMode::Desktop, false, true, false, false, true),
            EnterAction::ConfirmComposition
        );
    }

    #[test]
    fn letters_reach_the_field() {
        assert_eq!(
            composer_key(false, EnterMode::Normal, Modifiers::default(), false, true),
            ComposerKey::PassThrough
        );
    }

    #[test]
    fn preedit_keys_reach_the_ime() {
        assert_eq!(
            composer_key(false, EnterMode::Normal, Modifiers::default(), true, true),
            ComposerKey::PassThrough
        );
        assert_eq!(
            composer_key(true, EnterMode::Normal, Modifiers::default(), true, true),
            ComposerKey::PassThrough
        );
        assert_eq!(
            composer_key(
                true,
                EnterMode::Alternative,
                mods(true, false, false, false),
                true,
                true
            ),
            ComposerKey::PassThrough
        );
    }

    #[test]
    fn newline_enter_is_inserted_instead_of_sent() {
        assert_eq!(
            composer_key(
                true,
                EnterMode::Normal,
                mods(true, false, false, false),
                false,
                true
            ),
            ComposerKey::InsertNewline
        );
        assert_eq!(
            composer_key(
                true,
                EnterMode::Alternative,
                Modifiers::default(),
                false,
                true
            ),
            ComposerKey::InsertNewline
        );
    }

    #[test]
    fn plain_enter_sends_in_normal_mode() {
        assert_eq!(
            composer_key(true, EnterMode::Normal, Modifiers::default(), false, true),
            ComposerKey::Send
        );
        assert_eq!(
            composer_key(
                true,
                EnterMode::Alternative,
                mods(false, true, false, false),
                false,
                true
            ),
            ComposerKey::Send
        );
    }

    #[test]
    fn emoji_lands_at_the_caret() {
        let (text, caret) = super::insert_at_caret("hello world", 5, " :tada:");
        assert_eq!(text, "hello :tada: world");
        assert_eq!(caret as usize, "hello :tada:".len());
    }

    #[test]
    fn caret_at_either_end() {
        let (text, caret) = super::insert_at_caret("abc", 0, ":ok:");
        assert_eq!(text, ":ok:abc");
        assert_eq!(caret as usize, ":ok:".len());
        let (text, caret) = super::insert_at_caret("abc", 99, "!");
        assert_eq!(text, "abc!");
        assert_eq!(caret, 4);
    }

    #[test]
    fn japanese_caret_stays_on_a_character_boundary() {
        // あいう is 9 bytes; the caret after あい is byte 6.
        let (text, caret) = super::insert_at_caret("あいう", 6, ":tada:");
        assert_eq!(text, "あい:tada:う");
        assert_eq!(caret, 6 + ":tada:".len() as i32);
        // Byte 1 sits inside あ (E3 81 82). Insert before that character.
        let (text, caret) = super::insert_at_caret("あいう", 1, "X");
        assert_eq!(text, "Xあいう");
        assert_eq!(caret, 1);
        let (text, caret) = super::insert_at_caret("hello", 2, "あ");
        assert_eq!(text, "heあllo");
        assert_eq!(caret, 2 + "あ".len() as i32);
    }
}
