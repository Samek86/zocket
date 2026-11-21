//! `loadHistory` as `RoomHistoryManager` calls it at tag 0.74.3.
//!
//! `packages/rocketchat-ui-utils/client/lib/RoomHistoryManager.js` `getMore`
//! calls `loadHistory(rid, end, limit, ls)`. `end` is the oldest loaded
//! message `ts`, or null for the latest page. `limit` defaults to 50
//! (`defaultLimit`). The server returns newest-first
//! (`server/functions/loadMessageHistory.js`). A page shorter than `limit`
//! means there is nothing older (`hasMore`).

use std::collections::HashSet;

use serde_json::{json, Value};

use crate::ddp::{date_param, message_from_value};
use crate::ChatMessage;

/// `RoomHistoryManager.defaultLimit`.
pub const HISTORY_LIMIT: i64 = 50;

#[derive(Debug, Clone, PartialEq)]
pub struct HistoryPage {
    /// Oldest first, the order the message list draws.
    pub messages: Vec<ChatMessage>,
    /// True when the server returned a full page, so an older page may exist.
    pub has_more: bool,
}

/// DDP params `[rid, end, limit, ls]`. Dates are Meteor EJSON `{$date}`.
pub fn history_params(room_id: &str, end: Option<&Value>, limit: i64, ls: Option<&Value>) -> Value {
    json!([room_id, date_param(end), limit, date_param(ls)])
}

/// `result` of `loadHistory`. `false` (no access) is an empty page.
/// Messages with `t == "command"` are dropped, matching `getMore`, but they
/// still count toward `has_more`.
pub fn parse_history(result: &Value, limit: i64) -> HistoryPage {
    let Some(list) = result.get("messages").and_then(|v| v.as_array()) else {
        return HistoryPage {
            messages: Vec::new(),
            has_more: false,
        };
    };
    let has_more = limit > 0 && list.len() as i64 >= limit;
    let mut messages: Vec<ChatMessage> = list
        .iter()
        .filter(|message| message.get("t").and_then(|v| v.as_str()) != Some("command"))
        .map(message_from_value)
        .filter(|message| !message.id.is_empty())
        .collect();
    messages.reverse();
    messages.sort_by(|a, b| a.ts.cmp(&b.ts));
    HistoryPage { messages, has_more }
}

/// Older page first, then the messages already on screen. Duplicate ids in
/// the older page are dropped so a repeated cursor does not draw twice.
pub fn prepend_unique(older: Vec<ChatMessage>, existing: Vec<ChatMessage>) -> Vec<ChatMessage> {
    let mut seen: HashSet<String> = existing.iter().map(|message| message.id.clone()).collect();
    let mut out = Vec::with_capacity(older.len() + existing.len());
    for message in older {
        if message.id.is_empty() || !seen.insert(message.id.clone()) {
            continue;
        }
        out.push(message);
    }
    out.extend(existing);
    out
}

#[cfg(test)]
mod tests {
    use super::{history_params, parse_history, prepend_unique, HISTORY_LIMIT};
    use crate::ChatMessage;
    use serde_json::json;

    fn message(id: &str, text: &str) -> ChatMessage {
        ChatMessage {
            id: id.into(),
            room_id: "R".into(),
            text: text.into(),
            username: "a".into(),
            name: String::new(),
            ts: String::new(),
            kind: String::new(),
            raw: json!({"_id": id}),
        }
    }

    #[test]
    fn params_match_get_more() {
        assert_eq!(HISTORY_LIMIT, 50);
        let params = history_params(
            "RID",
            Some(&json!("2023-11-14T22:13:20.000Z")),
            HISTORY_LIMIT,
            None,
        );
        assert_eq!(params[0], "RID");
        assert_eq!(params[1]["$date"], 1_700_000_000_000_i64);
        assert_eq!(params[2], 50);
        assert!(params[3].is_null());
        let latest = history_params("RID", None, 50, Some(&json!({"$date": 5})));
        assert!(latest[1].is_null());
        assert_eq!(latest[3]["$date"], 5);
    }

    #[test]
    fn full_page_is_oldest_first_and_has_more() {
        let result = json!({
            "messages": [
                {"_id":"b","rid":"R","msg":"new","ts":{"$date": 1_700_000_000_000_i64},"u":{"username":"a"}},
                {"_id":"c","rid":"R","msg":"cmd","t":"command","ts":{"$date": 1_650_000_000_000_i64},"u":{"username":"a"}},
                {"_id":"a","rid":"R","msg":"old","ts":{"$date": 1_600_000_000_000_i64},"u":{"username":"a"}}
            ],
            "unreadNotLoaded": 3
        });
        let page = parse_history(&result, 3);
        assert!(page.has_more);
        assert_eq!(page.messages.len(), 2);
        assert_eq!(page.messages[0].id, "a");
        assert_eq!(page.messages[0].text, "old");
        assert_eq!(page.messages[0].ts, "2020-09-13T12:26:40.000Z");
        assert_eq!(page.messages[1].id, "b");
        assert_eq!(page.messages[1].ts, "2023-11-14T22:13:20.000Z");
    }

    #[test]
    fn short_page_and_denied_call_have_no_more() {
        let one = json!({
            "messages": [
                {"_id":"a","rid":"R","msg":"only","ts":"2020-01-01T00:00:00.000Z","u":{"username":"a"}}
            ]
        });
        let page = parse_history(&one, 50);
        assert!(!page.has_more);
        assert_eq!(page.messages[0].ts, "2020-01-01T00:00:00.000Z");
        let denied = parse_history(&json!(false), 50);
        assert!(!denied.has_more);
        assert!(denied.messages.is_empty());
    }

    #[test]
    fn prepend_drops_ids_already_on_screen() {
        let older = vec![message("a", "old"), message("b", "edge")];
        let existing = vec![message("b", "edge"), message("c", "new")];
        let merged = prepend_unique(older, existing);
        let ids: Vec<&str> = merged.iter().map(|message| message.id.as_str()).collect();
        assert_eq!(ids, ["a", "b", "c"]);
    }
}
