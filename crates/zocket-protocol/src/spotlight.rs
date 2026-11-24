//! DDP `spotlight` as the 0.74.3 message popup calls it.
//!
//! `messagePopupConfig.js` fills the `@` list with `spotlight(text, usernames,
//! { users: true }, rid)` once the people already seen in the room are fewer
//! than five. The `#` list calls `spotlight(text, null, { rooms: true }, rid)`
//! once subscribed channels are fewer than five. The method returns
//! `{ users, rooms }`.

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
        parse_spotlight_rooms, parse_spotlight_users, spotlight_room_params, spotlight_user_params,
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
}
