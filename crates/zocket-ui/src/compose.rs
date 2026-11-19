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
    use super::{enter_action, EnterAction};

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
}
