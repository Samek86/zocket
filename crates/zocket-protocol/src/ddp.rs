use serde_json::Value;

use crate::ChatMessage;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LiveEvent {
    Message(ChatMessage),
    RoomsChanged,
    Disconnected(String),
}

pub fn parse_frame(text: &str) -> Option<LiveEvent> {
    let value: Value = serde_json::from_str(text).ok()?;
    let msg = value.get("msg")?.as_str()?;
    if msg == "ping" {
        return None;
    }
    if msg != "changed" {
        return None;
    }
    let collection = value
        .get("collection")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let fields = value.get("fields")?;
    let event = fields
        .get("eventName")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let args = fields.get("args").and_then(|v| v.as_array());
    if collection == "stream-room-messages" {
        let message = args?.first()?;
        return Some(LiveEvent::Message(message_from_value(message)));
    }
    if collection == "stream-notify-user"
        && (event.ends_with("/subscriptions-changed") || event.ends_with("/rooms-changed"))
    {
        return Some(LiveEvent::RoomsChanged);
    }
    None
}

pub fn message_from_value(value: &Value) -> ChatMessage {
    let user = value.get("u");
    ChatMessage {
        id: value
            .get("_id")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        room_id: value
            .get("rid")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        text: value
            .get("msg")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        username: user
            .and_then(|u| u.get("username"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        name: user
            .and_then(|u| u.get("name"))
            .and_then(|v| v.as_str())
            .filter(|name| !name.is_empty())
            .unwrap_or("")
            .to_string(),
        ts: ts_string(value.get("ts")),
        kind: value
            .get("t")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
    }
}

fn ts_string(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Object(obj)) => obj
            .get("$date")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        _ => String::new(),
    }
}

pub fn is_ping(text: &str) -> bool {
    serde_json::from_str::<Value>(text)
        .ok()
        .and_then(|value| {
            value
                .get("msg")
                .and_then(|v| v.as_str())
                .map(|msg| msg == "ping")
        })
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::{parse_frame, LiveEvent};

    #[test]
    fn room_message_keeps_newlines() {
        let frame = r#"{"msg":"changed","collection":"stream-room-messages","fields":{"eventName":"ROOM","args":[{"_id":"m1","rid":"ROOM","msg":"one\ntwo","u":{"username":"admin","name":"Local Admin"},"ts":"2026-11-19T03:21:05.000Z"}]}}"#;
        match parse_frame(frame) {
            Some(LiveEvent::Message(message)) => {
                assert_eq!(message.text, "one\ntwo");
                assert_eq!(message.username, "admin");
                assert_eq!(message.ts, "2026-11-19T03:21:05.000Z");
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn subscription_change_is_a_room_refresh() {
        let frame = r#"{"msg":"changed","collection":"stream-notify-user","fields":{"eventName":"uid/subscriptions-changed","args":["changed",{}]}}"#;
        assert_eq!(parse_frame(frame), Some(LiveEvent::RoomsChanged));
    }
}
