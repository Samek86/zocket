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
}
