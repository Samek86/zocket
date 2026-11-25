//! Reply and quote in the composer, as `chatMessages.send` does them.
//!
//! `MessageAction` `reply-message` stores the message on the input
//! (`data('reply')`, `mention-user` true). `quote-message` stores the same
//! message with `mention-user` false. The permalink is not written into the
//! field. `chatMessages.send` prepends it when the field is not blank:
//! `[ ](<permalink>) `, then `@username ` when the room is not a direct
//! message, the author is someone else, and this is a reply.

/// The message the composer is replying to or quoting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplyDraft {
    pub message_id: String,
    pub room_id: String,
    pub room_kind: String,
    pub author: String,
    pub text: String,
    /// True for Reply. Quote leaves the `@username` off.
    pub mention: bool,
}

/// `s.trim(input.value) !== ''` in `chatMessages.send`. A reply with an empty
/// field does not send and does not clear the preview.
pub fn composer_has_text(input: &str) -> bool {
    !input.trim().is_empty()
}

/// The body `chatMessages.send` hands to `sendMessage` or `updateMessage`.
///
/// `permalink` is `MessageAction.getPermaLink`. `room_kind` is the room `t`
/// (`d` skips the mention). `mention` is the `mention-user` flag.
pub fn reply_message(input: &str, draft: Option<&ReplyDraft>, permalink: &str, me: &str) -> String {
    let Some(draft) = draft else {
        return input.to_string();
    };
    let mut msg = format!("[ ]({permalink}) ");
    if draft.room_kind != "d" && draft.author != me && draft.mention {
        msg.push('@');
        msg.push_str(&draft.author);
        msg.push(' ');
    }
    msg.push_str(input);
    msg
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft(kind: &str, author: &str, mention: bool) -> ReplyDraft {
        ReplyDraft {
            message_id: "m1".into(),
            room_id: "ROOM".into(),
            room_kind: kind.into(),
            author: author.into(),
            text: "the original".into(),
            mention,
        }
    }

    #[test]
    fn reply_in_a_channel_mentions_someone_else() {
        let draft = draft("c", "alice", true);
        let body = reply_message(
            "thanks",
            Some(&draft),
            "https://chat.example/channel/general?msg=m1",
            "me",
        );
        assert_eq!(
            body,
            "[ ](https://chat.example/channel/general?msg=m1) @alice thanks"
        );
    }

    #[test]
    fn quote_and_direct_and_self_skip_the_mention() {
        let link = "https://chat.example/channel/general?msg=m1";
        let quote = draft("c", "alice", false);
        assert_eq!(
            reply_message("note", Some(&quote), link, "me"),
            "[ ](https://chat.example/channel/general?msg=m1) note"
        );
        let direct = draft("d", "alice", true);
        assert_eq!(
            reply_message("note", Some(&direct), link, "me"),
            "[ ](https://chat.example/channel/general?msg=m1) note"
        );
        let mine = draft("p", "me", true);
        assert_eq!(
            reply_message("note", Some(&mine), link, "me"),
            "[ ](https://chat.example/channel/general?msg=m1) note"
        );
        assert_eq!(reply_message("note", None, link, "me"), "note");
    }

    #[test]
    fn a_blank_field_does_not_send() {
        assert!(!composer_has_text(""));
        assert!(!composer_has_text("  \n"));
        assert!(composer_has_text(" a "));
    }
}
