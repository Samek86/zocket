//! DDP `spotlight` as the 0.74.3 message popup and the sidebar toolbar call it.
//!
//! `messagePopupConfig.js` fills the `@` list with `spotlight(text, usernames,
//! { users: true }, rid)` once the people already seen in the room are fewer
//! than five. The `#` list calls `spotlight(text, null, { rooms: true }, rid)`
//! once subscribed channels are fewer than five. The sidebar
//! (`packages/rocketchat-ui-sidenav/client/toolbar.js`) calls
//! `spotlight(text, usernames, { users, rooms })` with no room id: the fourth
//! argument is the Meteor callback. The method returns `{ users, rooms }`.

use serde_json::{json, Value};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpotlightUser {
    pub username: String,
    pub name: String,
    pub status: String,
}

/// Arguments of `Meteor.call('spotlight', text, usernames, { users: true }, rid)`.
pub fn spotlight_user_params(text: &str, exclude: &[String], room_id: &str) -> Value {
    json!([text, exclude, { "users": true }, room_id])
}

/// Arguments of `Meteor.call('spotlight', text, null, { rooms: true }, rid)`.
///
/// `messagePopupConfig.js` passes `null` for the username list. The server
/// (`server/publications/spotlight.js`) only searches rooms when
/// `type.rooms` is true, and only outside the caller's subscriptions.
pub fn spotlight_room_params(text: &str, room_id: &str) -> Value {
    json!([text, Value::Null, { "rooms": true }, room_id])
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpotlightRoom {
    pub id: String,
    pub name: String,
    /// Room type: `c` channel, `p` private group.
    pub kind: String,
}

pub fn parse_spotlight_rooms(body: &Value) -> Vec<SpotlightRoom> {
    body.get("rooms")
        .and_then(|value| value.as_array())
        .into_iter()
        .flatten()
        .filter_map(|room| {
            let name = room
                .get("name")
                .and_then(|value| value.as_str())
                .unwrap_or("")
                .trim();
            if name.is_empty() {
                return None;
            }
            let kind = room
                .get("t")
                .and_then(|value| value.as_str())
                .unwrap_or("c");
            // The channel popup only lists channels and private groups.
            if kind != "c" && kind != "p" {
                return None;
            }
            let id = room
                .get("_id")
                .and_then(|value| value.as_str())
                .unwrap_or("")
                .to_string();
            Some(SpotlightRoom {
                id,
                name: name.to_string(),
                kind: kind.to_string(),
            })
        })
        .collect()
}

/// What `toolbar.js` `getFilter` does with the search field before the query.
///
/// A leading `#` searches channels only (`t: c`, `users: false`). A leading
/// `@` searches direct messages only (`t: d`, `rooms: false`). The server
/// receives the text after that prefix is removed. Both checks run, so `#@x`
/// ends as a direct-message search for `x` with both flags false.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpotlightScope {
    pub text: String,
    pub users: bool,
    pub rooms: bool,
    /// `Some("c")` or `Some("d")` when the prefix restricted the local query.
    pub kind: Option<&'static str>,
}

pub fn spotlight_scope(raw: &str) -> SpotlightScope {
    let mut text = raw;
    let mut users = true;
    let mut rooms = true;
    let mut kind = None;
    if let Some(rest) = text.strip_prefix('#') {
        text = rest;
        users = false;
        kind = Some("c");
    }
    if let Some(rest) = text.strip_prefix('@') {
        text = rest;
        rooms = false;
        kind = Some("d");
    }
    SpotlightScope {
        text: text.to_string(),
        users,
        rooms,
        kind,
    }
}

/// The signed-in user `toolbar.js` puts first in the `usernames` argument.
/// Meteor's `findOne` always includes `_id` along with `name` and `username`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpotlightSelf {
    pub id: String,
    pub name: String,
    pub username: String,
}

/// One subscription the toolbar can match. The local query does not require
/// `open: true`: hidden rooms are searchable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpotlightSub {
    /// Subscription `_id`. The popup's records are keyed by this.
    pub sub_id: String,
    pub rid: String,
    pub kind: String,
    pub name: String,
    pub fname: String,
    pub unread: i32,
    pub mentions: i32,
    pub alert: bool,
    /// Comparable `ls`. Empty when the subscription has none.
    pub ls: String,
    pub last_message: String,
    pub open: bool,
    pub hide_unread: bool,
    /// Subscription `unreadAlert` (`all`, `mentions`, `nothing`). Empty when unset.
    pub unread_alert: String,
}

/// Where a spotlight row came from. Opening it is not the same call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpotlightSource {
    /// Already subscribed. `reopen` is `open === false` (`openRoom` then the room).
    Subscription { closed: bool },
    /// A `spotlight` user. Open the DM, or `createDirectMessage` when there is none.
    User,
    /// A room the caller is not subscribed to. `openRoom` joins a public channel.
    Room,
}

/// One row of the toolbar result list, local matches first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpotlightHit {
    pub id: String,
    pub rid: String,
    pub kind: String,
    pub name: String,
    pub fname: String,
    pub unread: i32,
    pub mentions: i32,
    pub alert: bool,
    pub last_message: String,
    pub hide_unread: bool,
    pub source: SpotlightSource,
}

impl SpotlightHit {
    /// Stable id for the result row. Local rows use the room id, not the subscription id.
    pub fn key(&self) -> String {
        match self.source {
            SpotlightSource::Subscription { .. } => format!("sub:{}", self.rid),
            SpotlightSource::User => format!("user:{}", self.name),
            SpotlightSource::Room => format!("room:{}", self.id),
        }
    }

    pub fn action(&self) -> SpotlightAction {
        match &self.source {
            SpotlightSource::Subscription { closed } => SpotlightAction::Open {
                rid: self.rid.clone(),
                reopen: *closed,
            },
            SpotlightSource::User => SpotlightAction::Direct {
                username: self.name.clone(),
            },
            SpotlightSource::Room => SpotlightAction::Join {
                rid: self.id.clone(),
            },
        }
    }
}

/// What selecting the row does. `toolbar.js` `getValue` calls
/// `roomTypes.openRouteLink`, and `openRoom` creates a DM or loads a room
/// the client does not have yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpotlightAction {
    Open { rid: String, reopen: bool },
    Direct { username: String },
    Join { rid: String },
}

/// Local half of `toolbar.js` `getFilter`.
///
/// Case-insensitive substring on `name` and `fname`, excluding the opened
/// room, limited to 20, sorted by `unread` descending then `ls` descending.
/// The server is asked only when this returns fewer than 20.
pub fn local_spotlight(subs: &[SpotlightSub], raw: &str, opened_room: &str) -> Vec<SpotlightHit> {
    let scope = spotlight_scope(raw);
    let needle = scope.text.to_lowercase();
    let mut matched: Vec<&SpotlightSub> = subs
        .iter()
        .filter(|sub| !sub.rid.is_empty())
        .filter(|sub| opened_room.is_empty() || sub.rid != opened_room)
        .filter(|sub| scope.kind.map(|kind| sub.kind == kind).unwrap_or(true))
        .filter(|sub| {
            needle.is_empty() || contains_ci(&sub.name, &needle) || contains_ci(&sub.fname, &needle)
        })
        .collect();
    matched.sort_by(|a, b| b.unread.cmp(&a.unread).then_with(|| b.ls.cmp(&a.ls)));
    matched.truncate(20);
    matched
        .into_iter()
        .map(|sub| SpotlightHit {
            id: sub.sub_id.clone(),
            rid: sub.rid.clone(),
            kind: sub.kind.clone(),
            name: sub.name.clone(),
            fname: sub.fname.clone(),
            unread: sub.unread,
            mentions: sub.mentions,
            alert: sub.alert,
            last_message: sub.last_message.clone(),
            hide_unread: sub.hide_unread,
            source: SpotlightSource::Subscription { closed: !sub.open },
        })
        .collect()
}

fn contains_ci(haystack: &str, needle_lower: &str) -> bool {
    haystack.to_lowercase().contains(needle_lower)
}

/// Arguments of `Meteor.call('spotlight', text, usernames, type)` from
/// `toolbar.js`. There is no room id.
///
/// `usernames` is the current user document, then the `name` of each local
/// direct-message hit (the username). Both `users` and `rooms` are present.
pub fn spotlight_sidebar_params(
    scope: &SpotlightScope,
    me: &SpotlightSelf,
    direct_names: &[String],
) -> Value {
    let mut usernames = vec![json!({
        "_id": me.id,
        "name": me.name,
        "username": me.username,
    })];
    for name in direct_names {
        usernames.push(json!(name));
    }
    json!([
        scope.text,
        usernames,
        { "users": scope.users, "rooms": scope.rooms }
    ])
}

/// Usernames `toolbar.js` pushes onto `usernamesFromClient` from the local hits.
pub fn spotlight_direct_names(local: &[SpotlightHit]) -> Vec<String> {
    local
        .iter()
        .filter(|hit| hit.kind == "d")
        .map(|hit| hit.name.clone())
        .collect()
}

/// Append `spotlight` users and rooms the way `getFromServer` does.
///
/// Users become direct rows (`t: 'd'`, `name` is the username, `fname` is the
/// real name). Rooms already in the local list (same `_id`) are skipped. An
/// empty addition leaves the local list, because the client only replaces the
/// popup when `resultsFromServer` is non-empty.
pub fn merge_spotlight(local: &[SpotlightHit], body: &Value) -> Vec<SpotlightHit> {
    let mut extra = Vec::new();
    if let Some(users) = body.get("users").and_then(|value| value.as_array()) {
        for user in users {
            let username = user
                .get("username")
                .and_then(|value| value.as_str())
                .unwrap_or("")
                .trim();
            if username.is_empty() {
                continue;
            }
            extra.push(SpotlightHit {
                id: user
                    .get("_id")
                    .and_then(|value| value.as_str())
                    .unwrap_or("")
                    .to_string(),
                rid: String::new(),
                kind: "d".into(),
                name: username.to_string(),
                fname: user
                    .get("name")
                    .and_then(|value| value.as_str())
                    .unwrap_or("")
                    .to_string(),
                unread: 0,
                mentions: 0,
                alert: false,
                last_message: String::new(),
                hide_unread: false,
                source: SpotlightSource::User,
            });
        }
    }
    if let Some(rooms) = body.get("rooms").and_then(|value| value.as_array()) {
        for room in rooms {
            let id = room
                .get("_id")
                .and_then(|value| value.as_str())
                .unwrap_or("")
                .to_string();
            if id.is_empty() || local.iter().any(|hit| hit.id == id) {
                continue;
            }
            let name = room
                .get("name")
                .and_then(|value| value.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            extra.push(SpotlightHit {
                id,
                rid: String::new(),
                kind: room
                    .get("t")
                    .and_then(|value| value.as_str())
                    .unwrap_or("c")
                    .to_string(),
                name,
                fname: room
                    .get("fname")
                    .and_then(|value| value.as_str())
                    .unwrap_or("")
                    .to_string(),
                unread: 0,
                mentions: 0,
                alert: false,
                last_message: room
                    .pointer("/lastMessage/msg")
                    .and_then(|value| value.as_str())
                    .unwrap_or("")
                    .to_string(),
                hide_unread: false,
                source: SpotlightSource::Room,
            });
        }
    }
    if extra.is_empty() {
        return local.to_vec();
    }
    let mut out = local.to_vec();
    out.extend(extra);
    out
}

pub fn parse_spotlight_users(body: &Value) -> Vec<SpotlightUser> {
    body.get("users")
        .and_then(|value| value.as_array())
        .into_iter()
        .flatten()
        .filter_map(|user| {
            let username = user.get("username")?.as_str()?.trim();
            if username.is_empty() {
                return None;
            }
            let name = user
                .get("name")
                .and_then(|value| value.as_str())
                .unwrap_or("")
                .to_string();
            let status = user
                .get("status")
                .and_then(|value| value.as_str())
                .filter(|status| !status.is_empty())
                .unwrap_or("offline")
                .to_string();
            Some(SpotlightUser {
                username: username.to_string(),
                name,
                status,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{
        local_spotlight, merge_spotlight, parse_spotlight_rooms, parse_spotlight_users,
        spotlight_direct_names, spotlight_room_params, spotlight_scope, spotlight_sidebar_params,
        spotlight_user_params, SpotlightAction, SpotlightHit, SpotlightSelf, SpotlightSource,
        SpotlightSub,
    };
    use serde_json::json;

    #[test]
    fn user_call_matches_the_message_popup() {
        let params = spotlight_user_params("al", &["alice".into()], "room-1");
        assert_eq!(params[0], "al");
        assert_eq!(params[1], json!(["alice"]));
        assert_eq!(params[2]["users"], true);
        assert!(params[2].get("rooms").is_none());
        assert_eq!(params[3], "room-1");
    }

    #[test]
    fn parses_users_and_skips_blanks() {
        let body = json!({
            "users": [
                {"username": "alice", "name": "Alice", "status": "online"},
                {"username": "bob", "name": "Bob"},
                {"username": "  ", "name": "Nope"},
                {"name": "Missing"}
            ],
            "rooms": [{"name": "general"}]
        });
        let users = parse_spotlight_users(&body);
        assert_eq!(users.len(), 2);
        assert_eq!(users[0].username, "alice");
        assert_eq!(users[0].name, "Alice");
        assert_eq!(users[0].status, "online");
        assert_eq!(users[1].status, "offline");
        assert!(parse_spotlight_users(&json!({})).is_empty());
    }

    #[test]
    fn room_call_matches_the_channel_popup() {
        let params = spotlight_room_params("gen", "room-1");
        assert_eq!(params[0], "gen");
        assert!(params[1].is_null());
        assert_eq!(params[2]["rooms"], true);
        assert!(params[2].get("users").is_none());
        assert_eq!(params[3], "room-1");
    }

    #[test]
    fn parses_channel_rows_and_skips_directs() {
        let body = json!({
            "users": [{"username": "alice", "name": "Alice"}],
            "rooms": [
                {"_id": "c1", "name": "general-test", "t": "c"},
                {"_id": "p1", "name": "secrets", "t": "p"},
                {"_id": "d1", "name": "alice", "t": "d"},
                {"_id": "x", "name": "  ", "t": "c"},
                {"name": "missing-id", "t": "c"}
            ]
        });
        let rooms = parse_spotlight_rooms(&body);
        assert_eq!(rooms.len(), 3);
        assert_eq!(rooms[0].name, "general-test");
        assert_eq!(rooms[0].kind, "c");
        assert_eq!(rooms[1].kind, "p");
        assert_eq!(rooms[2].id, "");
        assert_eq!(rooms[2].name, "missing-id");
        assert!(parse_spotlight_rooms(&json!({})).is_empty());
    }

    fn sub(id: &str, rid: &str, kind: &str, name: &str, unread: i32, ls: &str) -> SpotlightSub {
        SpotlightSub {
            sub_id: id.into(),
            rid: rid.into(),
            kind: kind.into(),
            name: name.into(),
            fname: String::new(),
            unread,
            mentions: 0,
            alert: unread > 0,
            ls: ls.into(),
            last_message: String::new(),
            open: true,
            hide_unread: false,
            unread_alert: String::new(),
        }
    }

    #[test]
    fn hash_and_at_narrow_the_toolbar_query() {
        let channels = spotlight_scope("#Gen");
        assert_eq!(channels.text, "Gen");
        assert!(!channels.users);
        assert!(channels.rooms);
        assert_eq!(channels.kind, Some("c"));
        let people = spotlight_scope("@ada");
        assert_eq!(people.text, "ada");
        assert!(people.users);
        assert!(!people.rooms);
        assert_eq!(people.kind, Some("d"));
        let both = spotlight_scope("#@x");
        assert_eq!(both.text, "x");
        assert!(!both.users);
        assert!(!both.rooms);
        assert_eq!(both.kind, Some("d"));
        assert_eq!(spotlight_scope("plain").kind, None);
    }

    #[test]
    fn local_list_excludes_the_open_room_and_sorts_unread_then_ls() {
        let subs = vec![
            sub("s1", "r1", "c", "general", 0, "2020-01-01T00:00:00.000Z"),
            sub("s2", "r2", "c", "design", 3, "2019-01-01T00:00:00.000Z"),
            sub("s3", "r3", "d", "ada", 3, "2021-01-01T00:00:00.000Z"),
            sub(
                "s4",
                "r4",
                "p",
                "Design-Review",
                1,
                "2018-01-01T00:00:00.000Z",
            ),
        ];
        let rows = local_spotlight(&subs, "", "r1");
        assert_eq!(
            rows.iter().map(|hit| hit.rid.as_str()).collect::<Vec<_>>(),
            vec!["r3", "r2", "r4"]
        );
        let named = local_spotlight(&subs, "des", "");
        assert_eq!(
            named
                .iter()
                .map(|hit| hit.name.as_str())
                .collect::<Vec<_>>(),
            vec!["design", "Design-Review"]
        );
        let channels = local_spotlight(&subs, "#des", "");
        assert_eq!(channels.len(), 1);
        assert_eq!(channels[0].name, "design");
        let people = local_spotlight(&subs, "@a", "");
        assert_eq!(people.len(), 1);
        assert_eq!(people[0].kind, "d");
        assert!(local_spotlight(&subs, "zzz", "").is_empty());
    }

    #[test]
    fn local_list_stops_at_twenty() {
        let subs: Vec<_> = (0..25)
            .map(|index| {
                sub(
                    &format!("s{index}"),
                    &format!("r{index}"),
                    "c",
                    &format!("room{index}"),
                    index,
                    "",
                )
            })
            .collect();
        let rows = local_spotlight(&subs, "", "");
        assert_eq!(rows.len(), 20);
        assert_eq!(rows[0].unread, 24);
        assert_eq!(rows[19].unread, 5);
    }

    #[test]
    fn sidebar_call_matches_toolbar_js() {
        let scope = spotlight_scope("gen");
        let me = SpotlightSelf {
            id: "me".into(),
            name: "Me".into(),
            username: "me".into(),
        };
        let params = spotlight_sidebar_params(&scope, &me, &["alice".into()]);
        let frame = crate::ddp::method_call("4", "spotlight", params);
        assert_eq!(
            frame.to_string(),
            r#"{"id":"4","method":"spotlight","msg":"method","params":["gen",[{"_id":"me","name":"Me","username":"me"},"alice"],{"rooms":true,"users":true}]}"#
        );
        let people = spotlight_scope("@bob");
        let people_frame = crate::ddp::method_call(
            "5",
            "spotlight",
            spotlight_sidebar_params(&people, &me, &["bob".into()]),
        );
        assert_eq!(
            people_frame.to_string(),
            r#"{"id":"5","method":"spotlight","msg":"method","params":["bob",[{"_id":"me","name":"Me","username":"me"},"bob"],{"rooms":false,"users":true}]}"#
        );
        let rooms = spotlight_scope("#gen");
        assert_eq!(
            spotlight_sidebar_params(&rooms, &me, &[])[2],
            json!({"rooms": true, "users": false})
        );
    }

    #[test]
    fn merge_appends_people_then_rooms_and_skips_known_ids() {
        let local = vec![SpotlightHit {
            id: "sub1".into(),
            rid: "r1".into(),
            kind: "c".into(),
            name: "general".into(),
            fname: String::new(),
            unread: 1,
            mentions: 0,
            alert: true,
            last_message: "hi".into(),
            hide_unread: false,
            source: SpotlightSource::Subscription { closed: false },
        }];
        assert_eq!(spotlight_direct_names(&local), Vec::<String>::new());
        let same = merge_spotlight(&local, &json!({"users": [], "rooms": []}));
        assert_eq!(same, local);
        let body = json!({
            "users": [
                {"_id": "u1", "username": "ada", "name": "Ada Lovelace", "status": "online"},
                {"_id": "u2", "username": "  "}
            ],
            "rooms": [
                {"_id": "sub1", "name": "duplicate", "t": "c"},
                {"_id": "c9", "name": "outside", "t": "c", "lastMessage": {"msg": "hello"}}
            ]
        });
        let rows = merge_spotlight(&local, &body);
        assert_eq!(rows.len(), 3);
        assert_eq!(
            rows[1].action(),
            SpotlightAction::Direct {
                username: "ada".into()
            }
        );
        assert_eq!(rows[1].fname, "Ada Lovelace");
        assert_eq!(rows[2].action(), SpotlightAction::Join { rid: "c9".into() });
        assert_eq!(rows[2].last_message, "hello");
        assert_eq!(rows[2].kind, "c");
    }

    #[test]
    fn closed_subscription_reopens_and_a_user_starts_a_dm() {
        let mut closed = sub("s", "r", "d", "ada", 0, "");
        closed.open = false;
        let hits = local_spotlight(&[closed], "", "");
        assert_eq!(
            hits[0].action(),
            SpotlightAction::Open {
                rid: "r".into(),
                reopen: true
            }
        );
    }
}
