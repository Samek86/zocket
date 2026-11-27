//! Presence and user profiles as Rocket.Chat 0.74.3 publishes them.
//!
//! The web client subscribes to `activeUsers`
//! (`server/publications/activeUsers.js`) and copies each user's `status`
//! from the `users` collection (`client/startup/usersObserve.js`). A user
//! who is not in that cursor is offline: the publication is
//! `findUsersNotOffline`, and a `removed` frame is what the sidebar treats
//! as offline. `users.getPresence` returns the same status under `presence`
//! (`packages/rocketchat-api/server/v1/users.js`). `users.info` returns it
//! under `user.status`.
//!
//! 0.74.3 does not emit `stream-notify-logged` `user-status`. That event is
//! not in this tag; live changes are `added` / `changed` / `removed` on the
//! `users` collection from `activeUsers`.

use std::collections::HashMap;

use serde_json::Value;

use crate::ddp::ts_string;

/// One `users` collection frame from the `activeUsers` publication.
#[derive(Debug, Clone, PartialEq)]
pub struct PresenceUpdate {
    pub id: String,
    pub username: String,
    /// Empty when the frame did not repeat `status`. The caller keeps the
    /// status it already stored.
    pub status: String,
    /// `removed`: the user left `findUsersNotOffline` and is offline.
    pub removed: bool,
    /// `utcOffset` when the frame includes it. `None` with `offset_set` is null.
    pub utc_offset: Option<f64>,
    pub offset_set: bool,
}

/// A `users.info` document, the fields the 0.74.3 user-info tab reads.
#[derive(Debug, Clone, PartialEq)]
pub struct UserProfile {
    pub id: String,
    pub username: String,
    pub name: String,
    pub status: String,
    pub utc_offset: Option<f64>,
    pub email: String,
    pub email_verified: bool,
    pub phone: String,
    pub roles: Vec<String>,
    pub created_at: String,
    pub last_login: String,
    pub active: bool,
    pub reason: String,
}

const KNOWN: &[&str] = &["online", "away", "busy", "offline"];

fn known_status(value: &Value) -> Option<String> {
    let text = value.as_str()?.trim();
    KNOWN
        .iter()
        .find(|status| **status == text)
        .map(|status| (*status).to_string())
}

/// Status from a getPresence body (`presence`), a user document (`status`),
/// or a `users.info` envelope (`user.status`). `statusConnection` is the
/// socket, not the away/busy dot, so it is ignored.
pub fn read_status(value: &Value) -> Option<String> {
    for key in ["presence", "status"] {
        if let Some(status) = value.get(key).and_then(known_status) {
            return Some(status);
        }
    }
    let user = value.get("user")?;
    for key in ["presence", "status"] {
        if let Some(status) = user.get(key).and_then(known_status) {
            return Some(status);
        }
    }
    None
}

/// `added` / `changed` / `removed` for collection `users`. Other frames are
/// not presence. A `changed` that repeats neither `status` nor `utcOffset`
/// is ignored. An offset-only change keeps the status the caller stored.
pub fn parse_users_presence(text: &str) -> Option<PresenceUpdate> {
    let value: Value = serde_json::from_str(text).ok()?;
    if value.get("collection").and_then(|v| v.as_str()) != Some("users") {
        return None;
    }
    let id = value.get("id").and_then(|v| v.as_str()).unwrap_or("");
    if id.is_empty() {
        return None;
    }
    match value.get("msg").and_then(|v| v.as_str())? {
        "removed" => Some(PresenceUpdate {
            id: id.to_string(),
            username: String::new(),
            status: "offline".into(),
            removed: true,
            utc_offset: None,
            offset_set: false,
        }),
        "added" | "changed" => {
            let fields = value.get("fields")?;
            let status = read_status(fields).unwrap_or_default();
            let offset_set = fields.get("utcOffset").is_some();
            if status.is_empty() && !offset_set {
                return None;
            }
            let username = fields
                .get("username")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            Some(PresenceUpdate {
                id: id.to_string(),
                username,
                status,
                removed: false,
                utc_offset: fields.get("utcOffset").and_then(json_f64),
                offset_set,
            })
        }
        _ => None,
    }
}

/// Fold one publication frame into the username → status map. `ids` remembers
/// which username a Meteor id belongs to, because `changed` and `removed`
/// often omit the username. Anyone still missing from `by_name` is offline.
///
/// `offsets` is `RoomManager.onlineUsers` `utcOffset`. Offline users are
/// deleted from that map, so their offset is dropped too.
pub fn apply_presence(
    ids: &mut HashMap<String, String>,
    by_name: &mut HashMap<String, String>,
    offsets: &mut HashMap<String, f64>,
    update: &PresenceUpdate,
) {
    if update.removed {
        if let Some(name) = ids.get(&update.id) {
            by_name.insert(name.clone(), "offline".into());
            offsets.remove(name);
        }
        return;
    }
    let name = if !update.username.is_empty() {
        ids.insert(update.id.clone(), update.username.clone());
        update.username.clone()
    } else if let Some(name) = ids.get(&update.id).cloned() {
        name
    } else {
        return;
    };
    if !update.status.is_empty() {
        by_name.insert(name.clone(), update.status.clone());
    }
    let status = by_name.get(&name).map(String::as_str).unwrap_or("offline");
    if status == "offline" {
        offsets.remove(&name);
        return;
    }
    if update.offset_set {
        match update.utc_offset {
            Some(hours) => {
                offsets.insert(name, hours);
            }
            None => {
                offsets.remove(&name);
            }
        }
    }
}

/// Sidebar default: a username the publication has not mentioned is offline.
pub fn presence_status<'a>(by_name: &'a HashMap<String, String>, username: &str) -> &'a str {
    by_name
        .get(username)
        .map(String::as_str)
        .filter(|status| !status.is_empty())
        .unwrap_or("offline")
}

fn json_f64(value: &Value) -> Option<f64> {
    value
        .as_f64()
        .or_else(|| value.as_i64().map(|n| n as f64))
        .or_else(|| value.as_str().and_then(|text| text.parse().ok()))
}

fn user_object(body: &Value) -> Option<&Value> {
    body.get("user").filter(|user| user.is_object())
}

/// `GET /api/v1/users.info`. `userId` wins when both are set, matching
/// `getUserFromParams` (the route accepts either).
pub fn user_info_path(user_id: &str, username: &str) -> String {
    if !user_id.is_empty() {
        format!("/api/v1/users.info?userId={}", query_escape(user_id))
    } else {
        format!("/api/v1/users.info?username={}", query_escape(username))
    }
}

fn query_escape(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// The `user` object inside a `users.info` success body.
pub fn parse_user_profile(body: &Value) -> Option<UserProfile> {
    let user = user_object(body)?;
    let username = user
        .get("username")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    if username.is_empty() {
        return None;
    }
    let email = user.pointer("/emails/0");
    Some(UserProfile {
        id: user
            .get("_id")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        username,
        name: user
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        status: read_status(user).unwrap_or_default(),
        utc_offset: user.get("utcOffset").and_then(json_f64),
        email: email
            .and_then(|v| v.get("address"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        email_verified: email
            .and_then(|v| v.get("verified"))
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
        phone: user
            .pointer("/phone/0/phoneNumber")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        roles: user
            .get("roles")
            .and_then(|v| v.as_array())
            .map(|roles| {
                roles
                    .iter()
                    .filter_map(|role| role.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default(),
        created_at: ts_string(user.get("createdAt")),
        last_login: ts_string(user.get("lastLogin")),
        active: user.get("active").and_then(|v| v.as_bool()).unwrap_or(true),
        reason: user
            .get("reason")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn apply_all(frames: &[&str]) -> (HashMap<String, String>, HashMap<String, f64>) {
        let mut ids = HashMap::new();
        let mut by_name = HashMap::new();
        let mut offsets = HashMap::new();
        for frame in frames {
            let update = parse_users_presence(frame).expect("presence frame");
            apply_presence(&mut ids, &mut by_name, &mut offsets, &update);
        }
        (by_name, offsets)
    }

    #[test]
    fn active_users_starts_offline_and_updates_live() {
        let (initial, offsets) = apply_all(&[
            r#"{"msg":"added","collection":"users","id":"id-alice","fields":{"username":"alice","name":"Alice","status":"online","utcOffset":9}}"#,
            r#"{"msg":"added","collection":"users","id":"id-bob","fields":{"username":"bob","name":"Bob","status":"away"}}"#,
        ]);
        assert_eq!(presence_status(&initial, "alice"), "online");
        assert_eq!(presence_status(&initial, "bob"), "away");
        assert_eq!(presence_status(&initial, "carol"), "offline");
        assert_ne!(presence_status(&initial, "bob"), "offline");
        assert_eq!(offsets.get("alice").copied(), Some(9.0));
        assert!(!offsets.contains_key("bob"));

        let (live, _) = apply_all(&[
            r#"{"msg":"added","collection":"users","id":"id-alice","fields":{"username":"alice","name":"Alice","status":"online"}}"#,
            r#"{"msg":"changed","collection":"users","id":"id-alice","fields":{"status":"busy"}}"#,
            r#"{"msg":"added","collection":"users","id":"id-carol","fields":{"username":"carol","status":"online"}}"#,
            r#"{"msg":"removed","collection":"users","id":"id-alice"}"#,
        ]);
        assert_eq!(presence_status(&live, "alice"), "offline");
        assert_eq!(presence_status(&live, "carol"), "online");
        assert_ne!(live.get("carol").map(String::as_str), Some("offline"));
    }

    #[test]
    fn changed_without_a_username_uses_the_id_from_added() {
        let mut ids = HashMap::new();
        let mut by_name = HashMap::new();
        let mut offsets = HashMap::new();
        let added = parse_users_presence(
            r#"{"msg":"added","collection":"users","id":"id-bob","fields":{"username":"bob","status":"offline"}}"#,
        )
        .unwrap();
        apply_presence(&mut ids, &mut by_name, &mut offsets, &added);
        assert_eq!(presence_status(&by_name, "bob"), "offline");
        let changed = parse_users_presence(
            r#"{"msg":"changed","collection":"users","id":"id-bob","fields":{"status":"away"}}"#,
        )
        .unwrap();
        apply_presence(&mut ids, &mut by_name, &mut offsets, &changed);
        assert_eq!(by_name.get("bob").map(String::as_str), Some("away"));
        assert_ne!(by_name.get("bob").map(String::as_str), Some("offline"));
    }

    #[test]
    fn get_presence_and_users_info_use_their_own_keys() {
        let presence = json!({"success": true, "presence": "busy", "connectionStatus": "online"});
        assert_eq!(read_status(&presence).as_deref(), Some("busy"));
        let info = json!({
            "success": true,
            "user": {
                "_id": "u-bob",
                "username": "bob",
                "name": "Bob Example",
                "status": "away",
                "utcOffset": -5,
                "emails": [{"address": "bob@example.com", "verified": true}],
                "phone": [{"phoneNumber": "+1-555-0100"}],
                "roles": ["user", "admin"],
                "active": true,
                "createdAt": "2018-07-10T00:00:00.000Z",
                "lastLogin": {"$date": 1531267200000_i64}
            }
        });
        assert_eq!(read_status(&info).as_deref(), Some("away"));
        let profile = parse_user_profile(&info).unwrap();
        assert_eq!(profile.username, "bob");
        assert_eq!(profile.name, "Bob Example");
        assert_eq!(profile.status, "away");
        assert_eq!(profile.utc_offset, Some(-5.0));
        assert_eq!(profile.email, "bob@example.com");
        assert!(profile.email_verified);
        assert_eq!(profile.phone, "+1-555-0100");
        assert_eq!(profile.roles, ["user", "admin"]);
        assert_eq!(profile.created_at, "2018-07-10T00:00:00.000Z");
        assert!(!profile.last_login.is_empty());
        assert_eq!(user_info_path("", "bob"), "/api/v1/users.info?username=bob");
        assert_eq!(
            user_info_path("u-bob", "bob"),
            "/api/v1/users.info?userId=u-bob"
        );
    }

    #[test]
    fn streams_are_not_presence_and_offset_only_keeps_status() {
        assert!(parse_users_presence(
            r#"{"msg":"changed","collection":"stream-notify-user","id":"x","fields":{"eventName":"uid/rooms-changed","args":[]}}"#
        )
        .is_none());
        let mut ids = HashMap::new();
        let mut by_name = HashMap::new();
        let mut offsets = HashMap::new();
        let added = parse_users_presence(
            r#"{"msg":"added","collection":"users","id":"id-alice","fields":{"username":"alice","status":"online"}}"#,
        )
        .unwrap();
        apply_presence(&mut ids, &mut by_name, &mut offsets, &added);
        let shifted = parse_users_presence(
            r#"{"msg":"changed","collection":"users","id":"id-alice","fields":{"utcOffset":9}}"#,
        )
        .unwrap();
        assert!(shifted.status.is_empty());
        apply_presence(&mut ids, &mut by_name, &mut offsets, &shifted);
        assert_eq!(presence_status(&by_name, "alice"), "online");
        assert_eq!(offsets.get("alice").copied(), Some(9.0));
        let removed =
            parse_users_presence(r#"{"msg":"removed","collection":"users","id":"id-alice"}"#)
                .unwrap();
        apply_presence(&mut ids, &mut by_name, &mut offsets, &removed);
        assert_eq!(presence_status(&by_name, "alice"), "offline");
        assert!(!offsets.contains_key("alice"));
    }
}
