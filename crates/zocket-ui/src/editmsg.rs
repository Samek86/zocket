//! Edit and delete, as 0.74.3 `chatMessages.js` and `MessageAction.js` do them.
//!
//! The menu follows `MessageAction` order and the block-minute settings.
//! Up at the start of the composer edits the previous own message. Escape
//! puts the original text back, and a second Escape leaves edit mode.
//! An empty composer while editing asks to delete. Keys during an IME
//! preedit are not handled here: the field returns them to the input method.

use std::collections::HashMap;

use serde_json::Value;

pub const KEY_UP: &str = "\u{F700}";
pub const KEY_DOWN: &str = "\u{F701}";

/// Settings and permissions that gate the Edit and Delete menu entries.
#[derive(Debug, Clone, Copy)]
pub struct Policy {
    pub allow_edit: bool,
    pub allow_delete: bool,
    pub block_edit_minutes: i64,
    pub block_delete_minutes: i64,
    pub can_edit: bool,
    pub can_delete: bool,
    pub can_force_delete: bool,
    /// Unix seconds. `moment().diff(ts, 'minutes')` is measured against this.
    pub now_secs: i64,
}

/// The message the menu or the composer is looking at.
#[derive(Debug, Clone, Copy)]
pub struct Subject<'a> {
    pub own: bool,
    pub system: bool,
    pub ts: &'a str,
}

/// What an arrow key does once the popup and the IME have declined it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arrow {
    /// The text field handles the key.
    Pass,
    /// Consume the key and do nothing (Down at the end while not editing).
    Swallow,
    /// Edit an older own message, or the last one when not editing.
    Older,
    /// Edit a newer own message, or leave edit mode past the last one.
    Newer,
    /// Alt+Up while the caret is not at 0. Move the caret to the start.
    JumpStart,
    /// Alt+Down. Move the caret to the end of the field.
    JumpEnd,
    /// Alt+Up at offset 0. Edit the previous own message, then put the caret at 0.
    OlderThenStart,
    /// Alt+Down at the end while editing. Step, then put the caret at the end.
    NewerThenEnd,
}

/// Where Up/Down moves inside the `.own:not(.system)` list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// `caret_at_end` is false when moving to a newer message (caret at 0).
    Edit {
        index: usize,
        caret_at_end: bool,
    },
    /// Down past the newest own message restores the pre-edit draft.
    Leave,
    None,
}

/// `Message_AllowEditing_BlockEditInMinutes` stored as a number or a numeric string.
pub fn minutes_setting(value: Option<&Value>) -> i64 {
    let Some(value) = value else {
        return 0;
    };
    value
        .as_i64()
        .or_else(|| value.as_u64().and_then(|n| i64::try_from(n).ok()))
        .or_else(|| value.as_f64().map(|n| n as i64))
        .or_else(|| value.as_str().and_then(|text| text.parse().ok()))
        .unwrap_or(0)
}

/// Whole minutes from `ts` to `now_secs`, truncated toward zero like moment.
pub fn minutes_between(ts: &str, now_secs: i64) -> Option<i64> {
    let ms = zocket_protocol::iso_millis(ts)?;
    Some((now_secs - ms.div_euclid(1000)).div_euclid(60))
}

pub fn is_own(user_id: &str, username: &str, my_id: &str, my_name: &str) -> bool {
    if !user_id.is_empty() && !my_id.is_empty() {
        user_id == my_id
    } else {
        !username.is_empty() && username == my_name
    }
}

/// `MessageAction` edit condition. A missing `ts` hides the entry when blocking is on.
pub fn show_edit(policy: &Policy, message: &Subject) -> bool {
    if !(policy.can_edit || (policy.allow_edit && message.own)) {
        return false;
    }
    within_block(policy.block_edit_minutes, message.ts, policy.now_secs, true)
}

/// `MessageAction` delete condition. `force-delete-message` ignores the block.
pub fn show_delete(policy: &Policy, message: &Subject) -> bool {
    let allowed =
        policy.can_delete || (policy.allow_delete && message.own) || policy.can_force_delete;
    if !allowed {
        return false;
    }
    if policy.can_force_delete {
        return true;
    }
    within_block(
        policy.block_delete_minutes,
        message.ts,
        policy.now_secs,
        true,
    )
}

/// `chatMessages.edit`: system messages are skipped, and the block uses `>`.
pub fn may_enter(policy: &Policy, message: &Subject) -> bool {
    if message.system || !(policy.can_edit || (policy.allow_edit && message.own)) {
        return false;
    }
    within_block(
        policy.block_edit_minutes,
        message.ts,
        policy.now_secs,
        false,
    )
}

/// `deleteMsg` refuses when the block has passed, unless force-delete is held.
pub fn delete_is_blocked(policy: &Policy, message: &Subject) -> bool {
    if policy.can_force_delete || policy.block_delete_minutes == 0 {
        return false;
    }
    match minutes_between(message.ts, policy.now_secs) {
        Some(diff) => diff > policy.block_delete_minutes,
        None => false,
    }
}

/// `menu` uses `< minutes`. Entering edit uses `>`, so the exact minute still opens.
fn within_block(minutes: i64, ts: &str, now_secs: i64, menu: bool) -> bool {
    if minutes == 0 {
        return true;
    }
    match minutes_between(ts, now_secs) {
        Some(diff) if menu => diff < minutes,
        Some(diff) => diff <= minutes,
        // `undefined < n` is false, so the menu hides. `undefined > n` is false, so edit still opens.
        None => !menu,
    }
}

/// Up and Down from `chatMessages.keydown`.
///
/// `caret` is `selectionEnd` (the higher offset). Shift lets the field extend
/// the selection. An open popup or a preedit owns the key. Alt+Up moves to
/// offset 0 and Alt+Down to the end (`setCursorPosition`). At offset 0 or the
/// end the edit step still runs, and the alt branch then places the caret.
#[allow(clippy::too_many_arguments)]
pub fn arrow(
    key: &str,
    shift: bool,
    alt: bool,
    composing: bool,
    caret: i32,
    text_len: i32,
    editing: bool,
    popup_open: bool,
) -> Arrow {
    if composing || shift || popup_open {
        return Arrow::Pass;
    }
    if key == KEY_UP {
        if caret <= 0 {
            if alt {
                Arrow::OlderThenStart
            } else {
                Arrow::Older
            }
        } else if alt {
            Arrow::JumpStart
        } else {
            Arrow::Pass
        }
    } else if key == KEY_DOWN {
        if caret >= text_len {
            if alt {
                if editing {
                    Arrow::NewerThenEnd
                } else {
                    Arrow::JumpEnd
                }
            } else if editing {
                Arrow::Newer
            } else {
                Arrow::Swallow
            }
        } else if alt {
            Arrow::JumpEnd
        } else {
            Arrow::Pass
        }
    } else {
        Arrow::Pass
    }
}

/// `index` is the position in the own, non-system list. `None` means the
/// message being edited is not in that list (someone else's message).
pub fn step(older: bool, editing: bool, index: Option<usize>, len: usize) -> Step {
    if older {
        let next = if editing {
            index.and_then(|i| i.checked_sub(1))
        } else {
            len.checked_sub(1)
        };
        return match next {
            Some(index) => Step::Edit {
                index,
                caret_at_end: true,
            },
            None => Step::None,
        };
    }
    if !editing {
        return Step::None;
    }
    match index {
        Some(i) if i + 1 < len => Step::Edit {
            index: i + 1,
            caret_at_end: false,
        },
        Some(_) => Step::Leave,
        None if len > 0 => Step::Edit {
            index: 0,
            caret_at_end: false,
        },
        None => Step::None,
    }
}

/// Description wins over a stored draft. Otherwise the draft, then `msg`.
pub fn edit_body<'a>(
    text: &'a str,
    description: Option<&'a str>,
    draft: Option<&'a str>,
) -> &'a str {
    description.or(draft).unwrap_or(text)
}

pub fn attachment_description(raw: &Value) -> Option<&str> {
    raw.pointer("/attachments/0/description")
        .and_then(|value| value.as_str())
        .filter(|text| !text.is_empty())
}

pub fn remember_draft(
    drafts: &mut HashMap<String, String>,
    id: &str,
    current: &str,
    original: &str,
) {
    if current == original {
        drafts.remove(id);
    } else {
        drafts.insert(id.to_string(), current.to_string());
    }
}

/// First Escape restores `original`. A second one, when the field already matches, leaves.
pub fn escape_restores(current: &str, original: &str) -> bool {
    current != original
}

#[cfg(test)]
mod tests {
    use super::{
        arrow, attachment_description, delete_is_blocked, edit_body, escape_restores, may_enter,
        minutes_between, minutes_setting, remember_draft, show_delete, show_edit, step, Arrow,
        Policy, Step, Subject, KEY_DOWN, KEY_UP,
    };
    use serde_json::json;
    use std::collections::HashMap;

    const TS: &str = "2023-11-14T22:13:20.000Z";
    const NOW: i64 = 1_700_000_000 + 4 * 60;

    fn policy() -> Policy {
        Policy {
            allow_edit: true,
            allow_delete: true,
            block_edit_minutes: 0,
            block_delete_minutes: 0,
            can_edit: false,
            can_delete: false,
            can_force_delete: false,
            now_secs: NOW,
        }
    }

    fn own() -> Subject<'static> {
        Subject {
            own: true,
            system: false,
            ts: TS,
        }
    }

    #[test]
    fn four_minutes_separate_the_sample_stamp() {
        assert_eq!(minutes_between(TS, NOW), Some(4));
        assert_eq!(minutes_between("", NOW), None);
    }

    #[test]
    fn block_settings_accept_numbers_and_numeric_strings() {
        assert_eq!(minutes_setting(None), 0);
        assert_eq!(minutes_setting(Some(&json!(5))), 5);
        assert_eq!(minutes_setting(Some(&json!(5.0))), 5);
        assert_eq!(minutes_setting(Some(&json!("15"))), 15);
        assert_eq!(minutes_setting(Some(&json!(null))), 0);
    }

    #[test]
    fn own_message_can_be_edited_and_deleted_until_the_block() {
        let message = own();
        assert!(show_edit(&policy(), &message));
        assert!(show_delete(&policy(), &message));
        assert!(may_enter(&policy(), &message));

        let mut blocked = policy();
        blocked.block_edit_minutes = 5;
        blocked.block_delete_minutes = 5;
        assert!(show_edit(&blocked, &message), "4 < 5 still shows Edit");
        assert!(may_enter(&blocked, &message));
        assert!(show_delete(&blocked, &message));

        blocked.block_edit_minutes = 4;
        blocked.block_delete_minutes = 4;
        assert!(
            !show_edit(&blocked, &message),
            "the menu uses a strict less-than"
        );
        assert!(
            may_enter(&blocked, &message),
            "the exact minute still opens from the composer"
        );
        assert!(!show_delete(&blocked, &message));

        blocked.block_edit_minutes = 3;
        blocked.block_delete_minutes = 3;
        assert!(!may_enter(&blocked, &message));
        assert!(delete_is_blocked(&blocked, &message));
    }

    #[test]
    fn permissions_cover_other_people_and_force_delete_ignores_the_block() {
        let other = Subject {
            own: false,
            system: false,
            ts: TS,
        };
        assert!(!show_edit(&policy(), &other));
        assert!(!show_delete(&policy(), &other));
        let mut mod_policy = policy();
        mod_policy.can_edit = true;
        mod_policy.can_delete = true;
        assert!(show_edit(&mod_policy, &other));
        assert!(show_delete(&mod_policy, &other));

        let mut blocked = policy();
        blocked.block_delete_minutes = 1;
        blocked.can_force_delete = true;
        assert!(show_delete(&blocked, &other));
        assert!(!delete_is_blocked(&blocked, &other));
    }

    #[test]
    fn editing_off_hides_the_entry_and_system_messages_do_not_open() {
        let mut off = policy();
        off.allow_edit = false;
        off.allow_delete = false;
        assert!(!show_edit(&off, &own()));
        assert!(!show_delete(&off, &own()));
        let system = Subject {
            own: true,
            system: true,
            ts: TS,
        };
        assert!(show_edit(&policy(), &system));
        assert!(!may_enter(&policy(), &system));
    }

    #[test]
    fn system_messages_delete_by_own_or_permission_not_by_systemness() {
        // A pin announcement by me: deletable like my other messages.
        let mine = Subject {
            own: true,
            system: true,
            ts: TS,
        };
        assert!(show_delete(&policy(), &mine));
        // Someone else's system message: only with a delete permission
        // (admin / moderator), never by default.
        let theirs = Subject {
            own: false,
            system: true,
            ts: TS,
        };
        assert!(!show_delete(&policy(), &theirs));
        let mut admin = policy();
        admin.can_delete = true;
        assert!(show_delete(&admin, &theirs));
        let mut force = policy();
        force.can_force_delete = true;
        force.block_delete_minutes = 1;
        assert!(show_delete(&force, &theirs), "force ignores the block");
        // Deleting switched off server-wide: own system rows hide too,
        // unless a permission overrides the setting.
        let mut off = policy();
        off.allow_delete = false;
        assert!(!show_delete(&off, &mine));
        off.can_delete = true;
        assert!(show_delete(&off, &mine));
    }

    #[test]
    fn missing_timestamp_hides_the_menu_but_still_opens_from_the_composer() {
        let message = Subject {
            own: true,
            system: false,
            ts: "",
        };
        let mut blocked = policy();
        blocked.block_edit_minutes = 10;
        assert!(!show_edit(&blocked, &message));
        assert!(may_enter(&blocked, &message));
        assert!(!delete_is_blocked(&blocked, &message));
    }

    #[test]
    fn up_at_the_start_edits_and_ime_keys_pass_through() {
        assert_eq!(
            arrow(KEY_UP, false, false, false, 0, 0, false, false),
            Arrow::Older
        );
        assert_eq!(
            arrow(KEY_UP, false, false, false, 3, 10, true, false),
            Arrow::Pass
        );
        assert_eq!(
            arrow(KEY_UP, false, false, true, 0, 0, false, false),
            Arrow::Pass,
            "a preedit owns the arrow"
        );
        assert_eq!(
            arrow(KEY_UP, true, false, false, 0, 0, false, false),
            Arrow::Pass
        );
        assert_eq!(
            arrow(KEY_UP, false, false, false, 0, 0, false, true),
            Arrow::Pass,
            "the mention popup owns Up"
        );
        assert_eq!(
            arrow(KEY_DOWN, false, false, false, 4, 4, false, false),
            Arrow::Swallow
        );
        assert_eq!(
            arrow(KEY_DOWN, false, false, false, 4, 4, true, false),
            Arrow::Newer
        );
        assert_eq!(
            arrow(KEY_DOWN, false, false, false, 1, 4, true, false),
            Arrow::Pass
        );
        assert_eq!(
            arrow("a", false, false, false, 0, 0, false, false),
            Arrow::Pass
        );
    }

    #[test]
    fn alt_arrows_jump_to_the_ends_and_still_step_at_the_boundary() {
        assert_eq!(
            arrow(KEY_UP, false, true, false, 4, 10, false, false),
            Arrow::JumpStart
        );
        assert_eq!(
            arrow(KEY_UP, false, true, false, 0, 10, false, false),
            Arrow::OlderThenStart
        );
        assert_eq!(
            arrow(KEY_DOWN, false, true, false, 2, 10, true, false),
            Arrow::JumpEnd
        );
        assert_eq!(
            arrow(KEY_DOWN, false, true, false, 10, 10, true, false),
            Arrow::NewerThenEnd
        );
        assert_eq!(
            arrow(KEY_DOWN, false, true, false, 10, 10, false, false),
            Arrow::JumpEnd
        );
        assert_eq!(
            arrow(KEY_UP, true, true, false, 4, 10, false, false),
            Arrow::Pass,
            "shift wins over alt"
        );
        assert_eq!(
            arrow(KEY_DOWN, false, true, true, 2, 10, false, false),
            Arrow::Pass,
            "a preedit owns alt+down"
        );
        assert_eq!(
            arrow(KEY_UP, false, true, false, 4, 10, false, true),
            Arrow::Pass,
            "the popup owns alt+up"
        );
    }

    #[test]
    fn arrow_walks_own_messages_and_leaves_past_the_newest() {
        assert_eq!(
            step(true, false, None, 3),
            Step::Edit {
                index: 2,
                caret_at_end: true
            }
        );
        assert_eq!(step(true, false, None, 0), Step::None);
        assert_eq!(
            step(true, true, Some(1), 3),
            Step::Edit {
                index: 0,
                caret_at_end: true
            }
        );
        assert_eq!(step(true, true, Some(0), 3), Step::None);
        assert_eq!(step(true, true, None, 3), Step::None);
        assert_eq!(
            step(false, true, Some(1), 3),
            Step::Edit {
                index: 2,
                caret_at_end: false
            }
        );
        assert_eq!(step(false, true, Some(2), 3), Step::Leave);
        assert_eq!(
            step(false, true, None, 2),
            Step::Edit {
                index: 0,
                caret_at_end: false
            }
        );
        assert_eq!(step(false, false, None, 3), Step::None);
    }

    #[test]
    fn edit_body_prefers_a_description_over_a_draft() {
        assert_eq!(edit_body("msg", Some("caption"), Some("draft")), "caption");
        assert_eq!(edit_body("msg", None, Some("draft")), "draft");
        assert_eq!(edit_body("msg", None, None), "msg");
        let raw = json!({"attachments": [{"description": "caption"}]});
        assert_eq!(attachment_description(&raw), Some("caption"));
        assert_eq!(
            attachment_description(&json!({"attachments": [{"description": ""}]})),
            None
        );
    }

    #[test]
    fn drafts_drop_when_the_text_matches_and_escape_restores_first() {
        let mut drafts = HashMap::new();
        remember_draft(&mut drafts, "m1", "changed", "original");
        assert_eq!(drafts.get("m1").map(String::as_str), Some("changed"));
        remember_draft(&mut drafts, "m1", "original", "original");
        assert!(!drafts.contains_key("m1"));
        assert!(escape_restores("changed", "original"));
        assert!(!escape_restores("original", "original"));
        assert!(escape_restores("編集", "原文"));
    }
}
