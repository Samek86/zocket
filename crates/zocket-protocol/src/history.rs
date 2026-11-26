//! `loadHistory` and `loadSurroundingMessages` as `RoomHistoryManager` calls
//! them at tag 0.74.3.
//!
//! `packages/rocketchat-ui-utils/client/lib/RoomHistoryManager.js` `getMore`
//! calls `loadHistory(rid, end, limit, ls)`. `end` is the oldest loaded
//! message `ts`, or null for the latest page. `limit` defaults to 50
//! (`defaultLimit`). The server returns newest-first
//! (`server/functions/loadMessageHistory.js`). A page shorter than `limit`
//! means there is nothing older (`hasMore`).
//!
//! `getSurroundingMessages` calls `loadSurroundingMessages(message, 50)` when
//! the id is not already loaded (`server/methods/loadSurroundingMessages.js`).
//! `moreBefore` is `hasMore`. `moreAfter` is `hasMoreNext`, which shows
//! Jump to recent messages. That button clears the window and loads the latest
//! page again.

use std::collections::HashSet;

use serde_json::{json, Value};

use crate::ddp::{date_param, message_from_value};
use crate::ChatMessage;

/// `RoomHistoryManager.defaultLimit`.
pub const HISTORY_LIMIT: i64 = 50;

/// First `limit` passed to `mentionedMessages`, `starredMessages`, and
/// `pinnedMessages`. Each template starts a `ReactiveVar` at 50.
pub const FLEX_LIST_LIMIT: i64 = 50;

/// Mentions, starred, and pinned raise that limit when `.js-list` is scrolled
/// to the bottom. The snippet tab subscribes with the same default and draws
/// `hasMore`, but `snippetedMessages.js` has no scroll handler. Search adds
/// the provider page size instead (`next_search_limit`).
pub fn flex_list_pages(id: &str) -> bool {
    matches!(id, "mentions" | "starred-messages" | "pinned-messages")
}

/// The snippet tab starts `hasMore` true and keeps the loading dots while the
/// page is full. It does not subscribe again on scroll.
pub fn snippet_shows_more(id: &str) -> bool {
    id == "snippeted-messages"
}

/// `hasMore` after the publication is ready. It starts true. The ready
/// callback sets it false only when the collection is shorter than `limit`.
pub fn publication_has_more(count: usize, limit: i64) -> bool {
    limit > 0 && count as i64 >= limit
}

/// The next publication `limit`. Mentions and pinned add 50 only while
/// `hasMore` is true (`scroll .js-list`). Starred's handler omits that check.
/// A short page has already cleared `hasMore`, and subscribing again returns
/// the same rows, so this stops there for all three.
pub fn next_flex_list_limit(limit: i64, has_more: bool) -> Option<i64> {
    if !has_more || limit <= 0 {
        None
    } else {
        Some(limit.saturating_add(FLEX_LIST_LIMIT))
    }
}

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

/// One `loadSurroundingMessages` page. Messages are oldest first, the order
/// the room list draws. `t == "command"` rows are dropped, matching
/// `getSurroundingMessages`, and do not change the two flags.
#[derive(Debug, Clone, PartialEq)]
pub struct SurroundingPage {
    pub messages: Vec<ChatMessage>,
    /// `moreBefore`: an older page may exist (`RoomHistoryManager.hasMore`).
    pub more_before: bool,
    /// `moreAfter`: the tail is not in this window (`hasMoreNext`).
    pub more_after: bool,
}

/// What the open room shows after a history call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HistoryWindow {
    pub has_more: bool,
    pub has_more_next: bool,
}

impl HistoryWindow {
    /// `hasMore = result.moreBefore`, `hasMoreNext = result.moreAfter`.
    pub fn from_surrounding(page: &SurroundingPage) -> Self {
        Self {
            has_more: page.more_before,
            has_more_next: page.more_after,
        }
    }

    /// The latest `loadHistory` page is the tail, so nothing follows it.
    /// `RoomHistoryManager.clear` does not reset `hasMoreNext`; leaving it set
    /// would keep Jump to recent messages up after the tail is on screen.
    pub fn from_latest(page: &HistoryPage) -> Self {
        Self {
            has_more: page.has_more,
            has_more_next: false,
        }
    }
}

/// `getSurroundingMessages`: scroll when the id is already loaded, otherwise
/// replace the window. No `_id`, no `rid`, or a different room does nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Jump {
    Scroll,
    Load,
    Skip,
}

pub fn jump_action<'a, I>(message: &ChatMessage, open_room: &str, loaded: I) -> Jump
where
    I: IntoIterator<Item = &'a str>,
{
    if message.id.is_empty()
        || message.room_id.is_empty()
        || open_room.is_empty()
        || message.room_id != open_room
    {
        return Jump::Skip;
    }
    if loaded.into_iter().any(|id| id == message.id) {
        Jump::Scroll
    } else {
        Jump::Load
    }
}

/// DDP params `[message, limit]`. Every 0.74.3 call site passes `50`
/// (`RoomHistoryManager.defaultLimit`), the same value as the server default.
pub fn surrounding_params(message: &ChatMessage, limit: i64) -> Value {
    json!([crate::ddp::message_argument(message), limit])
}

/// `result` of `loadSurroundingMessages`. `false` and a missing `messages`
/// array are the early return in `getSurroundingMessages` (`!result.messages`).
/// An empty array is a real page.
pub fn parse_surrounding(result: &Value) -> Option<SurroundingPage> {
    let list = result.get("messages")?.as_array()?;
    let more_before = result
        .get("moreBefore")
        .and_then(|value| value.as_bool())
        .unwrap_or(false);
    let more_after = result
        .get("moreAfter")
        .and_then(|value| value.as_bool())
        .unwrap_or(false);
    let mut messages: Vec<ChatMessage> = list
        .iter()
        .filter(|message| message.get("t").and_then(|value| value.as_str()) != Some("command"))
        .map(message_from_value)
        .filter(|message| !message.id.is_empty())
        .collect();
    messages.sort_by(|a, b| a.ts.cmp(&b.ts).then_with(|| a.id.cmp(&b.id)));
    Some(SurroundingPage {
        messages,
        more_before,
        more_after,
    })
}

/// `RoomManager` drops `stream-room-messages` while `hasMoreNext` is true, so
/// a live message does not land in the middle of a surrounding window.
pub fn accept_stream_message(has_more_next: bool) -> bool {
    !has_more_next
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

/// What `rocketchatSearch.getProvider` tells the default result template.
///
/// `result.js` reads `settings.GlobalSearchEnabled` and `settings.PageSize`.
/// A missing page size is 10, the same fallback the search call uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SearchSetup {
    pub global: bool,
    pub page_size: i64,
}

pub fn search_setup(provider: &Value) -> SearchSetup {
    let global = provider
        .pointer("/settings/GlobalSearchEnabled")
        .and_then(|value| value.as_bool())
        .unwrap_or(false);
    let page_size = provider
        .pointer("/settings/PageSize")
        .and_then(|value| value.as_i64())
        .filter(|size| *size > 0)
        .unwrap_or(10);
    SearchSetup { global, page_size }
}

/// The checkbox starts checked when global search is enabled
/// (`parentPayload.searchAll = globalSearchEnabled`, and the input has `checked`).
/// `None` means the person has not toggled it yet.
pub fn effective_search_all(setup: SearchSetup, chosen: Option<bool>) -> bool {
    chosen.unwrap_or(setup.global)
}

/// `scroll .rocket-default-search-results` while `hasMore`:
/// `payload.limit = (payload.limit || pageSize) + pageSize`.
///
/// A short page has already cleared `hasMore`
/// (`docs.length < (payload.limit || pageSize)`), so this stops there.
/// `limit` of 0 is the unset payload, which uses `pageSize` as the base.
pub fn next_search_limit(limit: i64, page_size: i64, has_more: bool) -> Option<i64> {
    if !has_more || page_size <= 0 {
        return None;
    }
    let base = if limit > 0 { limit } else { page_size };
    Some(base.saturating_add(page_size))
}

/// `Meteor.call('rocketchatSearch.search', text, {rid, uid}, {searchAll, limit})`.
pub fn search_method_params(
    text: &str,
    room_id: &str,
    uid: &str,
    search_all: bool,
    limit: i64,
) -> Value {
    json!([
        text,
        { "rid": room_id, "uid": uid },
        { "searchAll": search_all, "limit": limit }
    ])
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

    fn room_message(id: &str, room: &str) -> ChatMessage {
        crate::ddp::message_from_value(&json!({
            "_id": id,
            "rid": room,
            "msg": "hello",
            "ts": "2023-11-14T22:13:20.000Z",
            "u": {"_id": "USER", "username": "alice"},
            "_updatedAt": {"$date": 1_700_000_000_000_i64}
        }))
    }

    #[test]
    fn load_surrounding_messages_payload_matches_0743() {
        let message = room_message("m1", "ROOM");
        let params = super::surrounding_params(&message, HISTORY_LIMIT);
        let frame = crate::ddp::method_call("1", "loadSurroundingMessages", params);
        assert_eq!(
            frame.to_string(),
            r#"{"id":"1","method":"loadSurroundingMessages","msg":"method","params":[{"_id":"m1","_updatedAt":{"$date":1700000000000},"msg":"hello","rid":"ROOM","ts":{"$date":1700000000000},"u":{"_id":"USER","username":"alice"}},50]}"#
        );
        let already = crate::ddp::message_from_value(&json!({
            "_id": "m1",
            "rid": "ROOM",
            "msg": "hello",
            "ts": {"$date": 1_700_000_000_000_i64},
            "u": {"_id": "USER", "username": "alice"},
            "_updatedAt": {"$date": 1_700_000_000_000_i64}
        }));
        assert_eq!(
            super::surrounding_params(&already, 50),
            super::surrounding_params(&message, 50)
        );
        assert_eq!(super::surrounding_params(&message, 50)[1], 50);
    }

    #[test]
    fn surrounding_page_is_oldest_first_and_keeps_the_server_flags() {
        let result = json!({
            "messages": [
                {"_id":"c","rid":"ROOM","msg":"after","ts":{"$date": 1_700_000_002_000_i64},"u":{"username":"a"}},
                {"_id":"b","rid":"ROOM","msg":"cmd","t":"command","ts":{"$date": 1_700_000_001_000_i64},"u":{"username":"a"}},
                {"_id":"a","rid":"ROOM","msg":"before","ts":{"$date": 1_700_000_000_000_i64},"u":{"username":"a"}},
                {"_id":"","rid":"ROOM","msg":"blank","ts":{"$date": 1_600_000_000_000_i64},"u":{"username":"a"}}
            ],
            "moreBefore": true,
            "moreAfter": true
        });
        let page = super::parse_surrounding(&result).expect("page");
        assert!(page.more_before);
        assert!(page.more_after);
        let ids: Vec<&str> = page
            .messages
            .iter()
            .map(|message| message.id.as_str())
            .collect();
        assert_eq!(ids, ["a", "c"]);
        assert_eq!(page.messages[0].text, "before");
        let window = super::HistoryWindow::from_surrounding(&page);
        assert!(window.has_more);
        assert!(window.has_more_next);
        let latest = super::parse_history(
            &json!({"messages": [
                {"_id":"z","rid":"ROOM","msg":"tail","ts":"2020-01-01T00:00:00.000Z","u":{"username":"a"}}
            ]}),
            50,
        );
        let tail = super::HistoryWindow::from_latest(&latest);
        assert!(!tail.has_more);
        assert!(!tail.has_more_next);
    }

    #[test]
    fn denied_surrounding_call_is_not_a_page() {
        assert!(super::parse_surrounding(&json!(false)).is_none());
        assert!(super::parse_surrounding(&json!({})).is_none());
        assert!(super::parse_surrounding(&json!({"messages": null})).is_none());
        let empty = super::parse_surrounding(
            &json!({"messages": [], "moreBefore": false, "moreAfter": false}),
        )
        .expect("empty array is a page");
        assert!(empty.messages.is_empty());
    }

    #[test]
    fn jump_scrolls_when_loaded_and_skips_another_room() {
        let message = room_message("m1", "ROOM");
        assert_eq!(
            super::jump_action(&message, "ROOM", ["m0", "m1"]),
            super::Jump::Scroll
        );
        assert_eq!(
            super::jump_action(&message, "ROOM", ["m0"]),
            super::Jump::Load
        );
        assert_eq!(
            super::jump_action(&message, "OTHER", ["m1"]),
            super::Jump::Skip
        );
        let mut blank = message.clone();
        blank.id.clear();
        assert_eq!(super::jump_action(&blank, "ROOM", []), super::Jump::Skip);
        blank.id = "m1".into();
        blank.room_id.clear();
        assert_eq!(super::jump_action(&blank, "ROOM", []), super::Jump::Skip);
        assert_eq!(super::jump_action(&message, "", ["m1"]), super::Jump::Skip);
    }

    #[test]
    fn live_messages_wait_until_the_tail_is_loaded() {
        assert!(!super::accept_stream_message(true));
        assert!(super::accept_stream_message(false));
    }

    #[test]
    fn global_search_starts_checked_only_when_the_provider_allows_it() {
        let off = super::search_setup(&json!({"settings": {"PageSize": 20}}));
        assert!(!off.global);
        assert_eq!(off.page_size, 20);
        assert!(!super::effective_search_all(off, None));
        let on = super::search_setup(&json!({
            "settings": { "GlobalSearchEnabled": true, "PageSize": 0 }
        }));
        assert!(on.global);
        assert_eq!(on.page_size, 10);
        assert!(super::effective_search_all(on, None));
        assert!(!super::effective_search_all(on, Some(false)));
        assert_eq!(
            super::search_method_params("hello", "ROOM", "user", false, 10),
            json!([
                "hello",
                { "rid": "ROOM", "uid": "user" },
                { "searchAll": false, "limit": 10 }
            ])
        );
    }

    #[test]
    fn flex_lists_page_by_fifty_until_a_short_page() {
        assert!(super::flex_list_pages("mentions"));
        assert!(super::flex_list_pages("starred-messages"));
        assert!(super::flex_list_pages("pinned-messages"));
        assert!(!super::flex_list_pages("snippeted-messages"));
        assert!(!super::flex_list_pages("rocket-search"));
        assert!(!super::flex_list_pages("members-list"));

        assert!(super::publication_has_more(50, 50));
        assert!(super::publication_has_more(100, 100));
        assert!(!super::publication_has_more(49, 50));
        assert!(!super::publication_has_more(0, 50));
        assert!(!super::publication_has_more(10, 0));

        assert_eq!(super::next_flex_list_limit(50, true), Some(100));
        assert_eq!(super::next_flex_list_limit(100, true), Some(150));
        assert_eq!(super::next_flex_list_limit(50, false), None);
        assert_eq!(super::next_flex_list_limit(0, true), None);
        assert!(super::snippet_shows_more("snippeted-messages"));
        assert!(!super::snippet_shows_more("rocket-search"));
    }

    #[test]
    fn search_raises_limit_by_the_provider_page_size() {
        assert_eq!(super::next_search_limit(10, 10, true), Some(20));
        assert_eq!(super::next_search_limit(20, 10, true), Some(30));
        assert_eq!(super::next_search_limit(0, 10, true), Some(20));
        assert_eq!(super::next_search_limit(10, 20, true), Some(30));
        assert_eq!(super::next_search_limit(10, 10, false), None);
        assert_eq!(super::next_search_limit(10, 0, true), None);
        assert!(super::publication_has_more(10, 10));
        assert!(!super::publication_has_more(9, 10));
    }
}
