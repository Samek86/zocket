//! What the composer should do with Enter.
//!
//! The IME owns Enter while a composition is open. Confirming a candidate
//! must not also send the message.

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
/// letter never appears. Only a plain Enter is consumed, and that sends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ComposerKey {
    /// The field (or the IME) handles the key. Do not send.
    PassThrough,
    /// Plain Enter. Send the current text and do not also insert a newline.
    Send,
}

/// `enter` is true for the Return key. Any other key, including keys typed
/// during an IME preedit, is passed through.
pub fn composer_key(enter: bool, shift: bool, composing: bool) -> ComposerKey {
    if enter_action(shift, composing) == EnterAction::Send && enter {
        ComposerKey::Send
    } else {
        ComposerKey::PassThrough
    }
}

/// `shift` is the Shift modifier. `composing` is true while the IME has a preedit.
pub fn enter_action(shift: bool, composing: bool) -> EnterAction {
    if composing {
        EnterAction::ConfirmComposition
    } else if shift {
        EnterAction::InsertNewline
    } else {
        EnterAction::Send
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
    use super::{composer_key, enter_action, ComposerKey, EnterAction};

    #[test]
    fn enter_sends_when_idle() {
        assert_eq!(enter_action(false, false), EnterAction::Send);
    }

    #[test]
    fn shift_enter_inserts_a_newline() {
        assert_eq!(enter_action(true, false), EnterAction::InsertNewline);
    }

    #[test]
    fn enter_during_composition_only_confirms() {
        assert_eq!(enter_action(false, true), EnterAction::ConfirmComposition);
    }

    #[test]
    fn shift_enter_during_composition_still_confirms() {
        assert_eq!(enter_action(true, true), EnterAction::ConfirmComposition);
    }

    #[test]
    fn letters_reach_the_field() {
        assert_eq!(composer_key(false, false, false), ComposerKey::PassThrough);
    }

    #[test]
    fn preedit_keys_reach_the_ime() {
        assert_eq!(composer_key(false, false, true), ComposerKey::PassThrough);
        assert_eq!(composer_key(true, false, true), ComposerKey::PassThrough);
    }

    #[test]
    fn shift_enter_reaches_the_field_as_a_newline() {
        assert_eq!(composer_key(true, true, false), ComposerKey::PassThrough);
    }

    #[test]
    fn plain_enter_sends() {
        assert_eq!(composer_key(true, false, false), ComposerKey::Send);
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
