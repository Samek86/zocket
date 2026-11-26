//! Logout as `sidebarHeader.js` does it at 0.74.3.
//!
//! The avatar menu calls `Meteor.logout`, and in that callback (the error
//! argument is ignored) runs `callbacks.run('afterLogoutCleanUp', user)` and
//! `Meteor.call('logoutCleanUp', user)`. `Meteor.logout` is the DDP method
//! `logout` with an empty parameter list. `logoutCleanUp` is defined in
//! `server/methods/logoutCleanUp.js` and receives `Meteor.user()`.
//!
//! The client callback `chatMessages-after-logout-cleanup` drops every
//! `localStorage` key whose name starts with `messagebox_`. `RoomManager`
//! closes open rooms and the livestream popout closes. Those caches are not
//! part of the DDP payload; the UI clears them when it handles the click.

use std::collections::HashMap;

use serde_json::{json, Value};

/// The two DDP calls, in the order `sidebarHeader.js` makes them.
pub fn logout_calls(user: &Value) -> [(&'static str, Value); 2] {
    [
        ("logout", json!([])),
        ("logoutCleanUp", json!([user.clone()])),
    ]
}

/// `Meteor.user()` as we can build it from `GET /api/v1/me`.
///
/// The REST body is that user plus `success: true` (`API.success`). The
/// method's `check(user, Object)` rejects null, so a missing `me` still
/// becomes an object with the session's id and username.
pub fn meteor_user(me: &Value, user_id: &str, username: &str) -> Value {
    let mut user = if me.is_object() {
        me.clone()
    } else {
        json!({})
    };
    if let Some(obj) = user.as_object_mut() {
        obj.remove("success");
        if obj
            .get("_id")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .is_empty()
            && !user_id.is_empty()
        {
            obj.insert("_id".into(), json!(user_id));
        }
        if obj
            .get("username")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .is_empty()
            && !username.is_empty()
        {
            obj.insert("username".into(), json!(username));
        }
    }
    user
}

/// `messagebox_${rid}` from `chatMessages.saveTextMessageBox`.
pub fn messagebox_key(room_id: &str) -> String {
    format!("messagebox_{room_id}")
}

/// `item.indexOf('messagebox_') === 0` in the `afterLogoutCleanUp` callback.
pub fn is_messagebox_draft(key: &str) -> bool {
    key.starts_with("messagebox_")
}

/// Drop composer drafts. Other localStorage keys (the login token included)
/// stay; `Meteor.logout` removes the token on its own.
pub fn drop_messagebox_drafts(store: &mut HashMap<String, String>) {
    store.retain(|key, _| !is_messagebox_draft(key));
}

/// `saveTextMessageBox`: keep `messagebox_${rid}` when the field is non-empty,
/// and remove it when `value.length` is 0. A blank room id is not a key.
/// Whitespace is stored; only `""` removes the entry.
pub fn store_messagebox(store: &mut HashMap<String, String>, room_id: &str, value: &str) {
    if room_id.is_empty() {
        return;
    }
    let key = messagebox_key(room_id);
    if value.is_empty() {
        store.remove(&key);
    } else {
        store.insert(key, value.to_string());
    }
}

/// `restoreText`. An absent key is an empty field, not an error.
pub fn load_messagebox(store: &HashMap<String, String>, room_id: &str) -> String {
    store
        .get(&messagebox_key(room_id))
        .cloned()
        .unwrap_or_default()
}

/// `GET /api/v1/settings.public` for one id. `Language` is public, so the
/// login footer can read it before anyone has logged in.
pub fn public_setting_path(id: &str) -> String {
    let query = json!({ "_id": id }).to_string();
    format!(
        "/api/v1/settings.public?count=1&query={}",
        percent_encode(&query)
    )
}

/// The `value` string of one row in a `settings.public` body.
pub fn public_setting_string(body: &Value, id: &str) -> Option<String> {
    body.get("settings")?
        .as_array()?
        .iter()
        .find(|row| row.get("_id").and_then(|value| value.as_str()) == Some(id))?
        .get("value")
        .and_then(|value| value.as_str())
        .map(str::to_string)
}

fn percent_encode(text: &str) -> String {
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

#[cfg(test)]
mod tests {
    use super::{
        drop_messagebox_drafts, is_messagebox_draft, load_messagebox, logout_calls, messagebox_key,
        meteor_user, public_setting_path, public_setting_string, store_messagebox,
    };
    use serde_json::json;
    use std::collections::HashMap;

    #[test]
    fn logout_is_the_ddp_method_then_logout_clean_up() {
        let user = json!({"_id": "user-1", "username": "alice"});
        let calls = logout_calls(&user);
        assert_eq!(calls[0].0, "logout");
        assert_eq!(calls[0].1, json!([]));
        assert_eq!(calls[1].0, "logoutCleanUp");
        assert_eq!(calls[1].1, json!([{"_id": "user-1", "username": "alice"}]));
    }

    #[test]
    fn meteor_user_drops_the_rest_success_flag_and_fills_a_missing_id() {
        let me = json!({
            "_id": "user-1",
            "username": "alice",
            "name": "Alice",
            "success": true
        });
        let user = meteor_user(&me, "other", "other");
        assert!(user.get("success").is_none());
        assert_eq!(user["_id"], "user-1");
        assert_eq!(user["username"], "alice");
        assert_eq!(user["name"], "Alice");

        let empty = meteor_user(&json!(null), "user-2", "bob");
        assert_eq!(empty["_id"], "user-2");
        assert_eq!(empty["username"], "bob");
        assert!(empty.is_object());
    }

    #[test]
    fn after_logout_clean_up_drops_messagebox_drafts_only() {
        assert_eq!(messagebox_key("room-1"), "messagebox_room-1");
        assert!(is_messagebox_draft("messagebox_room-1"));
        assert!(!is_messagebox_draft("Meteor.loginToken"));
        let mut store = HashMap::new();
        store.insert("messagebox_room-1".into(), "hello".into());
        store.insert("messagebox_".into(), "x".into());
        store.insert("Meteor.loginToken".into(), "sealed".into());
        drop_messagebox_drafts(&mut store);
        assert!(!store.keys().any(|key| key.starts_with("messagebox_")));
        assert_eq!(
            store.get("Meteor.loginToken").map(String::as_str),
            Some("sealed")
        );
    }

    #[test]
    fn each_room_keeps_its_own_composer_text() {
        let mut store = HashMap::new();
        store_messagebox(&mut store, "room-a", "hello");
        store_messagebox(&mut store, "room-b", "こんにちは");
        store_messagebox(&mut store, "", "ignored");
        assert_eq!(load_messagebox(&store, "room-a"), "hello");
        assert_eq!(load_messagebox(&store, "room-b"), "こんにちは");
        assert_eq!(load_messagebox(&store, "room-c"), "");
        assert!(!store.keys().any(|key| key == "messagebox_"));
        store_messagebox(&mut store, "room-a", " ");
        assert_eq!(load_messagebox(&store, "room-a"), " ");
        assert_eq!(load_messagebox(&store, "room-b"), "こんにちは");
        store_messagebox(&mut store, "room-a", "");
        assert_eq!(load_messagebox(&store, "room-a"), "");
        assert_eq!(
            store.get("messagebox_room-b").map(String::as_str),
            Some("こんにちは")
        );
    }

    #[test]
    fn language_setting_comes_from_the_public_settings_body() {
        let path = public_setting_path("Language");
        assert!(path.starts_with("/api/v1/settings.public?"));
        assert!(path.contains("Language"));
        assert!(!path.contains(' '));
        let body = json!({
            "success": true,
            "settings": [{"_id": "Language", "value": "ja"}]
        });
        assert_eq!(
            public_setting_string(&body, "Language").as_deref(),
            Some("ja")
        );
        assert_eq!(public_setting_string(&body, "Site_Url"), None);
    }
}
