//! DDP `spotlight` as the 0.74.3 message popup calls it.
//!
//! `messagePopupConfig.js` fills the `@` list with `spotlight(text, usernames,
//! { users: true }, rid)` once the people already seen in the room are fewer
//! than five. The method returns `{ users, rooms }`.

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
    use super::{parse_spotlight_users, spotlight_user_params};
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
}
