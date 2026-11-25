//! Read receipts from Rocket.Chat 0.74.3 `imports/message-read-receipt`.
//!
//! The check is `Template.message` `readReceipt` (`client/message.js`): it is
//! drawn when `Message_Read_Receipt_Enabled` is on, blue (`read`) when
//! `message.unread` is absent, and the component color otherwise.
//! Message info is the menu button `receipt-detail` (`client/room.js`), shown
//! when `Message_Read_Receipt_Store_Users` is on. It calls
//! `getReadReceipts({ messageId })`.

use serde_json::{json, Value};

use crate::ddp::{method_call, ts_string};

/// `Meteor.call('getReadReceipts', { messageId })`.
pub fn get_read_receipts_params(message_id: &str) -> Value {
    json!([{ "messageId": message_id }])
}

/// The DDP object that call writes.
pub fn get_read_receipts_frame(id: &str, message_id: &str) -> Value {
    method_call(id, "getReadReceipts", get_read_receipts_params(message_id))
}

/// One row of `ReadReceipt.getReceipts`: the stored receipt plus `user`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadReceipt {
    pub username: String,
    pub name: String,
    pub ts: String,
}

/// `displayName` in `readReceipts.js`: real name when `UI_Use_Real_Name` is
/// on and the user has one, otherwise the username.
pub fn receipt_display_name(use_real_name: bool, name: &str, username: &str) -> String {
    if use_real_name && !name.is_empty() {
        name.to_string()
    } else {
        username.to_string()
    }
}

/// Class on `.read-receipt`. Empty hides the check.
///
/// `"read"` is `#1d74f5`. `"unread"` is `color-component-color`.
pub fn receipt_mark(enabled: bool, message: &Value) -> &'static str {
    if !enabled {
        return "";
    }
    if message_unread(message) {
        "unread"
    } else {
        "read"
    }
}

/// `message.unread` is set while someone in the room has not seen it.
/// A missing field is read (`!this.unread` in the helper).
pub fn message_unread(message: &Value) -> bool {
    match message.get("unread") {
        Some(Value::Bool(value)) => *value,
        Some(Value::Number(number)) => number.as_i64().unwrap_or(0) != 0,
        _ => false,
    }
}

/// The array `getReadReceipts` returns. Rows without a user are skipped.
pub fn parse_read_receipts(result: &Value) -> Vec<ReadReceipt> {
    result
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|row| {
            let user = row.get("user")?;
            let username = user
                .get("username")
                .and_then(|value| value.as_str())
                .unwrap_or("")
                .to_string();
            let name = user
                .get("name")
                .and_then(|value| value.as_str())
                .unwrap_or("")
                .to_string();
            if username.is_empty() && name.is_empty() {
                return None;
            }
            Some(ReadReceipt {
                username,
                name,
                ts: ts_string(row.get("ts")),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn get_read_receipts_frame_matches_the_0743_call() {
        let frame = get_read_receipts_frame("1", "m1");
        assert_eq!(
            frame.to_string(),
            r#"{"id":"1","method":"getReadReceipts","msg":"method","params":[{"messageId":"m1"}]}"#
        );
    }

    #[test]
    fn the_check_follows_the_enabled_setting_and_unread() {
        let unread = json!({"unread": true});
        let read = json!({"msg": "hi"});
        let cleared = json!({"unread": false});
        assert_eq!(receipt_mark(false, &unread), "");
        assert_eq!(receipt_mark(true, &unread), "unread");
        assert_eq!(receipt_mark(true, &read), "read");
        assert_eq!(receipt_mark(true, &cleared), "read");
        assert!(message_unread(&json!({"unread": 1})));
    }

    #[test]
    fn receipts_keep_the_user_and_the_date() {
        let body = json!([
            {
                "_id": "r1",
                "roomId": "ROOM",
                "messageId": "m1",
                "userId": "u1",
                "ts": {"$date": 1_700_000_000_000_i64},
                "user": {"_id": "u1", "username": "alice", "name": "Alice A"}
            },
            {
                "ts": "2026-11-19T14:05:09.000Z",
                "user": {"username": "bob"}
            },
            {"userId": "gone"}
        ]);
        let rows = parse_read_receipts(&body);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].username, "alice");
        assert_eq!(rows[0].name, "Alice A");
        assert_eq!(rows[0].ts, "2023-11-14T22:13:20.000Z");
        assert_eq!(rows[1].username, "bob");
        assert_eq!(rows[1].name, "");
        assert_eq!(
            receipt_display_name(true, &rows[0].name, &rows[0].username),
            "Alice A"
        );
        assert_eq!(
            receipt_display_name(false, &rows[0].name, &rows[0].username),
            "alice"
        );
        assert_eq!(receipt_display_name(true, "", "bob"), "bob");
        assert!(parse_read_receipts(&json!({"error": "no"})).is_empty());
    }
}
