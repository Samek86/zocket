//! Jitsi and BigBlueButton header tabs (`rocketchat-videobridge` `tabBar.js`).
//!
//! Jitsi confirms, then calls `jitsi:updateTimeout` and opens
//! `https://domain/prefix + uniqueID + rid`. BigBlueButton calls `bbbJoin`
//! or `bbbEnd`. The meeting page itself is an iframe; this client opens that
//! URL in the system browser.

use serde_json::{json, Value};

use crate::action_link::jitsi_timeout_ms;

/// `Jitsi_Enabled`, and channels only when `Jitsi_Enable_Channels` is on.
pub fn show_jitsi(kind: &str, enabled: bool, channels: bool) -> bool {
    if !enabled {
        return false;
    }
    match kind {
        "d" | "p" => true,
        "c" => channels,
        _ => false,
    }
}

/// `bigbluebutton_Enabled` plus the per-type switches. Groups are `direct`,
/// `group` (`p`), and `channel`.
pub fn show_bbb(kind: &str, enabled: bool, direct: bool, private: bool, channel: bool) -> bool {
    if !enabled {
        return false;
    }
    match kind {
        "d" => direct,
        "p" => private,
        "c" => channel,
        _ => false,
    }
}

/// `(ssl ? https : http) + domain + / + prefix + uniqueID + rid`.
pub fn jitsi_url(ssl: bool, domain: &str, prefix: &str, unique_id: &str, room_id: &str) -> String {
    let scheme = if ssl { "https" } else { "http" };
    format!("{scheme}://{domain}/{prefix}{unique_id}{room_id}")
}

/// `Meteor.call('jitsi:updateTimeout', rid)`.
pub fn jitsi_timeout_params(room_id: &str) -> Value {
    json!([room_id])
}

/// The server writes `jitsiTimeout` when the call is new or within 15 seconds
/// of ending. `None` means the stored value stays.
pub fn advance_jitsi_timeout(existing_ms: Option<i64>, now_ms: i64) -> Option<i64> {
    match existing_ms {
        Some(existing) if existing > now_ms => {
            if (existing - now_ms) / 1000 <= 15 {
                Some(existing + 25_000)
            } else {
                None
            }
        }
        _ => Some(now_ms + 35_000),
    }
}

/// `streamingOptions.type == "call"`. Livestream uses `livestream`.
pub fn bbb_is_live(room: &Value) -> bool {
    room.pointer("/streamingOptions/type")
        .and_then(|value| value.as_str())
        == Some("call")
}

/// Remember a joined call so the header dot appears before the room stream.
pub fn set_streaming_call(room: &mut Value, live: bool) {
    if !room.is_object() {
        *room = json!({});
    }
    let Some(object) = room.as_object_mut() else {
        return;
    };
    if live {
        object.insert("streamingOptions".into(), json!({"type": "call"}));
    } else {
        object.insert("streamingOptions".into(), json!({}));
    }
}

/// `room.jitsiTimeout` as a Mongo date, the shape `setJitsiTimeout` stores.
pub fn set_jitsi_timeout(room: &mut Value, ms: i64) {
    if !room.is_object() {
        *room = json!({});
    }
    if let Some(object) = room.as_object_mut() {
        object.insert("jitsiTimeout".into(), json!({"$date": ms}));
    }
}

pub fn read_jitsi_timeout(room: &Value) -> Option<i64> {
    jitsi_timeout_ms(room.get("jitsiTimeout"))
}

/// `bbbJoin({ rid })` and `bbbEnd({ rid })`.
pub fn bbb_call_params(room_id: &str) -> Value {
    json!([{"rid": room_id}])
}

pub fn bbb_join_url(result: &Value) -> Option<String> {
    let url = result.get("url").and_then(|value| value.as_str())?;
    if url.is_empty() {
        None
    } else {
        Some(url.to_string())
    }
}

/// Direct rooms can always start. Other rooms need `call-management`.
/// The package default roles are admin, owner, and moderator.
pub fn can_manage_call(kind: &str, global: bool, room_roles: &[String]) -> bool {
    if kind == "d" {
        return true;
    }
    global
        || room_roles
            .iter()
            .any(|role| matches!(role.as_str(), "admin" | "owner" | "moderator"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ddp::method_call;

    #[test]
    fn jitsi_url_and_timeout_follow_the_videobridge() {
        assert!(!show_jitsi("c", true, false));
        assert!(show_jitsi("c", true, true));
        assert!(show_jitsi("d", true, false));
        assert!(!show_jitsi("d", false, true));
        assert!(!show_jitsi("l", true, true));
        assert_eq!(
            jitsi_url(true, "meet.jit.si", "RocketChat", "abc", "RID"),
            "https://meet.jit.si/RocketChatabcRID"
        );
        assert_eq!(
            jitsi_url(false, "meet.example", "P", "", "R"),
            "http://meet.example/PR"
        );
        assert_eq!(
            method_call("c1", "jitsi:updateTimeout", jitsi_timeout_params("RID")),
            json!({"msg":"method","id":"c1","method":"jitsi:updateTimeout","params":["RID"]})
        );
        let now = 1_700_000_000_000;
        assert_eq!(advance_jitsi_timeout(None, now), Some(now + 35_000));
        assert_eq!(
            advance_jitsi_timeout(Some(now - 1), now),
            Some(now + 35_000)
        );
        assert_eq!(advance_jitsi_timeout(Some(now + 20_000), now), None);
        assert_eq!(
            advance_jitsi_timeout(Some(now + 10_000), now),
            Some(now + 35_000)
        );
    }

    #[test]
    fn bbb_join_end_and_live_flag() {
        assert!(show_bbb("d", true, true, true, false));
        assert!(!show_bbb("c", true, true, true, false));
        assert!(show_bbb("c", true, false, false, true));
        assert!(!show_bbb("p", false, true, true, true));
        assert_eq!(bbb_call_params("RID"), json!([{"rid": "RID"}]));
        assert_eq!(
            bbb_join_url(&json!({"url": "https://meet.example/join"})).as_deref(),
            Some("https://meet.example/join")
        );
        assert!(bbb_join_url(&json!({})).is_none());
        let mut room = json!({});
        assert!(!bbb_is_live(&room));
        set_streaming_call(&mut room, true);
        assert!(bbb_is_live(&room));
        set_jitsi_timeout(&mut room, 50);
        assert_eq!(read_jitsi_timeout(&room), Some(50));
        set_streaming_call(&mut room, false);
        assert!(!bbb_is_live(&room));
        assert!(can_manage_call("d", false, &[]));
        assert!(!can_manage_call("c", false, &["user".into()]));
        assert!(can_manage_call("c", false, &["moderator".into()]));
        assert!(can_manage_call("p", true, &[]));
    }
}
