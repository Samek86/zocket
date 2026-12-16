//! Where Ctrl+V (and the Edit menu's Paste) should land.
//!
//! A focused text field handles its own clipboard keys. The composer is used
//! only when no other field is focused, or when the composer itself is focused.
//! An image on the clipboard uploads through the composer in those same cases
//! and is ignored while a plain text field is focused.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FocusOwner {
    None,
    Composer,
    Field,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipKind {
    Empty,
    Text,
    Image,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PasteDecision {
    /// The focused field's own shortcut pastes the text.
    IntoField,
    /// Insert the clipboard text into the composer.
    IntoComposer,
    /// Upload the clipboard image from the composer.
    ComposerImage,
    Ignore,
}

pub fn focus_owner(composer: bool, other_fields: i32) -> FocusOwner {
    if composer {
        FocusOwner::Composer
    } else if other_fields > 0 {
        FocusOwner::Field
    } else {
        FocusOwner::None
    }
}

#[cfg(test)]
pub fn clip_kind(has_image: bool, text_empty: bool) -> ClipKind {
    if has_image {
        ClipKind::Image
    } else if text_empty {
        ClipKind::Empty
    } else {
        ClipKind::Text
    }
}

/// Ctrl+C copies a drag selection unless a text field owns the key. The
/// composer only owns it while it has its own selection; a caret alone
/// must not swallow the copy after a drag (blur does not always land).
pub fn copy_body_allowed(focus: FocusOwner, composer_selection_empty: bool) -> bool {
    match focus {
        FocusOwner::None => true,
        FocusOwner::Composer => composer_selection_empty,
        FocusOwner::Field => false,
    }
}

pub fn decide_paste(focus: FocusOwner, kind: ClipKind) -> PasteDecision {
    match (focus, kind) {
        (_, ClipKind::Empty) => PasteDecision::Ignore,
        (FocusOwner::Field, ClipKind::Text) => PasteDecision::IntoField,
        (FocusOwner::Field, ClipKind::Image) => PasteDecision::Ignore,
        (FocusOwner::Composer | FocusOwner::None, ClipKind::Text) => PasteDecision::IntoComposer,
        (FocusOwner::Composer | FocusOwner::None, ClipKind::Image) => PasteDecision::ComposerImage,
    }
}

#[cfg(test)]
mod tests {
    use super::{
        clip_kind, copy_body_allowed, decide_paste, focus_owner, ClipKind, FocusOwner,
        PasteDecision,
    };

    #[test]
    fn ctrl_c_copies_drag_selection_unless_a_field_owns_it() {
        assert!(copy_body_allowed(FocusOwner::None, true));
        assert!(copy_body_allowed(FocusOwner::Composer, true));
        assert!(!copy_body_allowed(FocusOwner::Composer, false));
        assert!(!copy_body_allowed(FocusOwner::Field, true));
    }

    #[test]
    fn focused_field_pastes_text_and_ignores_images() {
        let focus = focus_owner(false, 1);
        assert_eq!(focus, FocusOwner::Field);
        assert_eq!(
            decide_paste(focus, ClipKind::Text),
            PasteDecision::IntoField
        );
        assert_eq!(
            decide_paste(focus, clip_kind(true, true)),
            PasteDecision::Ignore
        );
    }

    #[test]
    fn no_focus_pastes_text_or_an_image_into_the_composer() {
        let focus = focus_owner(false, 0);
        assert_eq!(focus, FocusOwner::None);
        assert_eq!(
            decide_paste(focus, ClipKind::Text),
            PasteDecision::IntoComposer
        );
        assert_eq!(
            decide_paste(focus, ClipKind::Image),
            PasteDecision::ComposerImage
        );
        assert_eq!(
            decide_paste(FocusOwner::Composer, ClipKind::Image),
            PasteDecision::ComposerImage
        );
        assert_eq!(
            decide_paste(FocusOwner::Composer, ClipKind::Text),
            PasteDecision::IntoComposer
        );
        assert_eq!(decide_paste(focus, ClipKind::Empty), PasteDecision::Ignore);
    }
}
