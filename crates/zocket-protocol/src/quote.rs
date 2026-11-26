//! Quote attachment links from `jumpToMessage.js`.
//!
//! A quote attachment's `message_link` is the permalink
//! `<site>/(channel|group|direct)/<name>?msg=<id>`. The time on the block is
//! that link. Opening it is the same as `?msg=` on the room route:
//! `loadSurroundingMessages` for `{ _id, rid }`.

/// One `?msg=` permalink.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageLink {
    /// Room `t`: `c`, `p`, or `d`.
    pub kind: String,
    /// Room name, or the other person's username for a direct message.
    pub name: String,
    pub message_id: String,
}

/// Parse `message_link`. `None` when there is no `msg` query or the path is
/// not a channel, group, or direct route.
pub fn parse_message_link(url: &str) -> Option<MessageLink> {
    let without_hash = url.split('#').next().unwrap_or(url);
    let (path, query) = without_hash.split_once('?')?;
    let message_id = query_param(query, "msg")?;
    if message_id.is_empty() {
        return None;
    }
    let segments: Vec<&str> = path
        .trim_end_matches('/')
        .split('/')
        .filter(|segment| !segment.is_empty())
        .collect();
    let name = segments.last().copied()?;
    let route = segments.get(segments.len().wrapping_sub(2)).copied()?;
    let kind = match route {
        "channel" => "c",
        "group" => "p",
        "direct" => "d",
        _ => return None,
    };
    Some(MessageLink {
        kind: kind.to_string(),
        name: crate::decode_uri_component(name),
        message_id: message_id.to_string(),
    })
}

fn query_param<'a>(query: &'a str, key: &str) -> Option<&'a str> {
    query.split('&').find_map(|pair| {
        let (name, value) = pair.split_once('=')?;
        (name == key).then_some(value)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channel_group_and_direct_permalinks() {
        assert_eq!(
            parse_message_link("https://chat.example/channel/general?msg=m1"),
            Some(MessageLink {
                kind: "c".into(),
                name: "general".into(),
                message_id: "m1".into(),
            })
        );
        assert_eq!(
            parse_message_link("https://chat.example/group/secret?layout=embedded&msg=abc"),
            Some(MessageLink {
                kind: "p".into(),
                name: "secret".into(),
                message_id: "abc".into(),
            })
        );
        assert_eq!(
            parse_message_link("/direct/ada?msg=m9#room"),
            Some(MessageLink {
                kind: "d".into(),
                name: "ada".into(),
                message_id: "m9".into(),
            })
        );
    }

    #[test]
    fn the_room_name_is_decoded_and_other_urls_are_not_quotes() {
        assert_eq!(
            parse_message_link("https://chat.example/channel/a%20b?msg=m1")
                .unwrap()
                .name,
            "a b"
        );
        assert!(parse_message_link("https://chat.example/channel/general").is_none());
        assert!(parse_message_link("https://example.com/watch?v=1").is_none());
        assert!(parse_message_link("snippet:m1/note.txt").is_none());
        assert!(parse_message_link("https://chat.example/channel/general?msg=").is_none());
    }
}
