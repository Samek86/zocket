//! Reply and quote in the composer, as `chatMessages.send` does them.
//!
//! `MessageAction` `reply-message` stores the message on the input
//! (`data('reply')`, `mention-user` true). `quote-message` stores the same
//! message with `mention-user` false. The permalink is not written into the
//! field. Official `chatMessages.send` prepends `[ ](<permalink>) `,
//! then `@username ` when the room is not a direct message, the author
//! is someone else, and this is a reply. Zocket writes `[](<permalink>)`
//! with no spaces: the official spaces rendered as a leading indent
//! before the reply text once leading-space preservation landed.

/// The message the composer is replying to or quoting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplyDraft {
    pub message_id: String,
    /// Room whose composer shows the preview. `paint_reply` keeps it while this
    /// matches the open room.
    pub room_id: String,
    /// Room the message belongs to. Empty means `room_id`. Broadcast reply
    /// shows the preview in the direct message and still permalinks this room.
    pub source_room_id: String,
    pub room_kind: String,
    pub author: String,
    pub text: String,
    /// True for Reply. Quote, and the broadcast Reply button, leave the
    /// `@username` off (`mention-user` is not set).
    pub mention: bool,
}

/// `message.html` `broadcast()`: another person's normal message in a broadcast room.
///
/// `message_type` is `message.t` (empty for a normal message). `private` is
/// `message.private`. The button is hidden on the viewer's own messages.
pub fn show_broadcast_reply(
    room_broadcast: bool,
    private: bool,
    message_type: &str,
    author_id: &str,
    me_id: &str,
) -> bool {
    room_broadcast
        && !private
        && message_type.is_empty()
        && !author_id.is_empty()
        && author_id != me_id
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
    let mut msg = format!("[]({permalink})");
    if draft.room_kind != "d" && draft.author != me && draft.mention {
        msg.push('@');
        msg.push_str(&draft.author);
        msg.push(' ');
    }
    msg.push_str(input);
    msg
}

/// Display text with a leading quote permalink removed. Official
/// clients write `[ ](<permalink>) ` (space link text + trailing
/// space); rendering that verbatim leaves a leading indent before
/// the reply text. Only a `?msg=` permalink prefix is stripped, and
/// only its one trailing space, so authored indentation after it
/// (or anywhere else) is preserved.
pub fn strip_quote_prefix(text: &str) -> &str {
    for open in ["[ ](", "[]("] {
        if let Some(rest) = text.strip_prefix(open) {
            if let Some(end) = rest.find(')') {
                let (url, after) = rest.split_at(end);
                if url.contains("?msg=") || url.contains("&msg=") {
                    return after[1..].strip_prefix(' ').unwrap_or(&after[1..]);
                }
            }
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft(kind: &str, author: &str, mention: bool) -> ReplyDraft {
        ReplyDraft {
            message_id: "m1".into(),
            room_id: "ROOM".into(),
            source_room_id: String::new(),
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
            "[](https://chat.example/channel/general?msg=m1)@alice thanks"
        );
    }

    #[test]
    fn quote_and_direct_and_self_skip_the_mention() {
        let link = "https://chat.example/channel/general?msg=m1";
        let quote = draft("c", "alice", false);
        assert_eq!(
            reply_message("note", Some(&quote), link, "me"),
            "[](https://chat.example/channel/general?msg=m1)note"
        );
        let direct = draft("d", "alice", true);
        assert_eq!(
            reply_message("note", Some(&direct), link, "me"),
            "[](https://chat.example/channel/general?msg=m1)note"
        );
        let mine = draft("p", "me", true);
        assert_eq!(
            reply_message("note", Some(&mine), link, "me"),
            "[](https://chat.example/channel/general?msg=m1)note"
        );
        assert_eq!(reply_message("note", None, link, "me"), "note");
    }

    #[test]
    fn sent_body_has_no_leading_space() {
        let draft = draft("c", "alice", true);
        let body = reply_message("thanks", Some(&draft), "https://h/channel/g?msg=m1", "me");
        assert_eq!(body, "[](https://h/channel/g?msg=m1)@alice thanks");
        assert_eq!(strip_quote_prefix(&body), "@alice thanks");
        // Official format with spaces displays without the indent.
        assert_eq!(
            strip_quote_prefix("[ ](https://h/channel/g?msg=m1) @alice thanks"),
            "@alice thanks"
        );
        // Authored indent after the prefix and plain links stay.
        assert_eq!(
            strip_quote_prefix("[ ](https://h/channel/g?msg=m1)  indented"),
            " indented"
        );
        assert_eq!(strip_quote_prefix("[ ](https://example.com) hi"), "[ ](https://example.com) hi");
        assert_eq!(strip_quote_prefix("  hello"), "  hello");
    }

    #[test]
    fn a_blank_field_does_not_send() {
        assert!(!composer_has_text(""));
        assert!(!composer_has_text("  \n"));
        assert!(composer_has_text(" a "));
    }

    #[test]
    fn broadcast_reply_is_someone_elses_normal_message() {
        assert!(show_broadcast_reply(true, false, "", "alice", "me"));
        assert!(!show_broadcast_reply(false, false, "", "alice", "me"));
        assert!(!show_broadcast_reply(true, true, "", "alice", "me"));
        assert!(!show_broadcast_reply(true, false, "uj", "alice", "me"));
        assert!(!show_broadcast_reply(true, false, "", "me", "me"));
        assert!(!show_broadcast_reply(true, false, "", "", "me"));
    }

    #[test]
    fn broadcast_reply_quotes_without_a_mention() {
        let mut draft = draft("c", "alice", false);
        draft.source_room_id = "CHAN".into();
        draft.room_id = "DM".into();
        assert_eq!(
            reply_message(
                "thanks",
                Some(&draft),
                "https://chat.example/channel/news?msg=m1",
                "me"
            ),
            "[](https://chat.example/channel/news?msg=m1)thanks"
        );
    }
}
