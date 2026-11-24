use serde_json::Value;

use crate::notify::{
    audio_notice, desktop_notice, subscription_change, AudioNotice, DesktopNotice,
    SubscriptionChange,
};
use crate::otr::{parse_otr_args, OtrEvent};
use crate::ChatMessage;

#[derive(Debug, Clone, PartialEq)]
pub enum LiveEvent {
    Message(ChatMessage),
    /// `stream-notify-user` `<uid>/rooms-changed`. The room document changed.
    RoomsChanged,
    /// `stream-notify-room` `<rid>/typing`: room id, username, typing or stopped.
    Typing(String, String, bool),
    /// `stream-notify-room` `<rid>/deleteMessage`: room id, message id.
    Deleted(String, String),
    /// `stream-notify-user` `<uid>/notification`.
    Notification(DesktopNotice),
    /// `stream-notify-user` `<uid>/audioNotification`.
    Audio(AudioNotice),
    /// `stream-notify-user` `<uid>/otr`: handshake, acknowledge, deny, end.
    Otr(OtrEvent),
    /// `stream-notify-user` `<uid>/subscriptions-changed`, including unread,
    /// alert and userMentions on the subscription document.
    Subscription(SubscriptionChange),
    /// `activeUsers`: a `users` collection `added`, `changed`, or `removed`.
    Presence(crate::presence::PresenceUpdate),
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
    if collection == "stream-notify-user" && event.ends_with("/rooms-changed") {
        return Some(LiveEvent::RoomsChanged);
    }
    if collection == "stream-notify-user" && event.ends_with("/subscriptions-changed") {
        return Some(LiveEvent::Subscription(subscription_change(args?)?));
    }
    if collection == "stream-notify-user" && event.ends_with("/notification") {
        return Some(LiveEvent::Notification(desktop_notice(args?.first()?)?));
    }
    if collection == "stream-notify-user" && event.ends_with("/audioNotification") {
        return Some(LiveEvent::Audio(audio_notice(args?.first()?)?));
    }
    if collection == "stream-notify-user" && event.ends_with("/otr") {
        return Some(LiveEvent::Otr(parse_otr_args(args?)?));
    }
    if collection == "stream-notify-room" {
        let (room, kind) = event.split_once('/')?;
        let args = args?;
        if kind == "typing" {
            let user = args.first()?.as_str()?.to_string();
            let on = args.get(1).and_then(|v| v.as_bool()).unwrap_or(false);
            return Some(LiveEvent::Typing(room.to_string(), user, on));
        }
        if kind == "deleteMessage" {
            let id = args.first()?.get("_id")?.as_str()?.to_string();
            return Some(LiveEvent::Deleted(room.to_string(), id));
        }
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
        raw: value.clone(),
    }
}

pub fn ts_string(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Object(obj)) => match obj.get("$date") {
            Some(Value::String(text)) => text.clone(),
            Some(other) => date_millis(other).map(millis_iso).unwrap_or_default(),
            None => String::new(),
        },
        Some(Value::Number(number)) => date_millis(&Value::Number(number.clone()))
            .map(millis_iso)
            .unwrap_or_default(),
        _ => String::new(),
    }
}

/// A Meteor date argument: ISO string or `{$date}` becomes `{$date: millis}`.
/// `None` and anything else become JSON null, which `loadHistory` treats as
/// "no cursor" (`end != null` is false).
pub fn date_param(value: Option<&Value>) -> Value {
    let Some(value) = value else {
        return Value::Null;
    };
    match value {
        Value::Null => Value::Null,
        Value::String(text) => iso_to_ejson(text).unwrap_or(Value::Null),
        Value::Number(_) => date_millis(value)
            .map(|ms| serde_json::json!({ "$date": ms }))
            .unwrap_or(Value::Null),
        Value::Object(obj) => match obj.get("$date") {
            Some(Value::String(text)) => iso_to_ejson(text).unwrap_or(Value::Null),
            Some(inner) => date_millis(inner)
                .map(|ms| serde_json::json!({ "$date": ms }))
                .unwrap_or(Value::Null),
            None => Value::Null,
        },
        _ => Value::Null,
    }
}

fn date_millis(value: &Value) -> Option<i64> {
    value.as_i64().or_else(|| {
        value
            .as_u64()
            .and_then(|n| i64::try_from(n).ok())
            .or_else(|| value.as_f64().map(|n| n.round() as i64))
    })
}

/// `YYYY-MM-DDTHH:MM:SS[.fff]Z` or a numeric offset, as `{$date: millis}`.
fn iso_to_ejson(text: &str) -> Option<Value> {
    let bytes = text.as_bytes();
    if bytes.len() < 19 || bytes.get(10) != Some(&b'T') || bytes.get(13) != Some(&b':') {
        return None;
    }
    let year: i32 = text[0..4].parse().ok()?;
    let month: u32 = text[5..7].parse().ok()?;
    let day: u32 = text[8..10].parse().ok()?;
    let hour: u32 = text[11..13].parse().ok()?;
    let minute: u32 = text[14..16].parse().ok()?;
    let second: u32 = text[17..19].parse().ok()?;
    if !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
        || hour > 23
        || minute > 59
        || second > 60
    {
        return None;
    }
    let rest = &text[19..];
    let (millis, zone) = if let Some(stripped) = rest.strip_prefix('.') {
        let digits: String = stripped
            .chars()
            .take_while(|c| c.is_ascii_digit())
            .collect();
        if digits.is_empty() {
            return None;
        }
        let mut padded = digits.clone();
        while padded.len() < 3 {
            padded.push('0');
        }
        let millis = padded[..3].parse().ok()?;
        (millis, &stripped[digits.len()..])
    } else {
        (0u32, rest)
    };
    let offset = zone_offset_ms(zone)?;
    let days = days_from_civil(year, month, day);
    let secs = days * 86_400 + i64::from(hour) * 3_600 + i64::from(minute) * 60 + i64::from(second);
    let ms = secs * 1_000 + i64::from(millis) - offset;
    Some(serde_json::json!({ "$date": ms }))
}

fn zone_offset_ms(rest: &str) -> Option<i64> {
    if rest.is_empty() || rest == "Z" {
        return Some(0);
    }
    let (sign, rest) = match rest.as_bytes().first() {
        Some(b'+') => (1i64, &rest[1..]),
        Some(b'-') => (-1i64, &rest[1..]),
        _ => return None,
    };
    let (hour, minute) = if rest.len() >= 5 && rest.as_bytes().get(2) == Some(&b':') {
        (
            rest[0..2].parse::<i64>().ok()?,
            rest[3..5].parse::<i64>().ok()?,
        )
    } else if rest.len() >= 4 {
        (
            rest[0..2].parse::<i64>().ok()?,
            rest[2..4].parse::<i64>().ok()?,
        )
    } else if rest.len() >= 2 {
        (rest[0..2].parse::<i64>().ok()?, 0)
    } else {
        return None;
    };
    Some(sign * (hour * 3_600 + minute * 60) * 1_000)
}

/// Howard Hinnant `days_from_civil`. Days since 1970-01-01.
fn days_from_civil(year: i32, month: u32, day: u32) -> i64 {
    let year = if month <= 2 {
        i64::from(year) - 1
    } else {
        i64::from(year)
    };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let yoe = (year - era * 400) as u64;
    let mp = if month > 2 { month - 3 } else { month + 9 };
    let doy = (153 * u64::from(mp) + 2) / 5 + u64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe as i64 - 719_468
}

pub fn millis_iso(ms: i64) -> String {
    let secs = ms.div_euclid(1000);
    let millis = ms.rem_euclid(1000) as u32;
    let days = secs.div_euclid(86_400);
    let sod = secs.rem_euclid(86_400) as u32;
    let hour = sod / 3_600;
    let minute = (sod % 3_600) / 60;
    let second = sod % 60;
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{millis:03}Z")
}

/// Howard Hinnant `civil_from_days`. `days` is the Unix day number.
fn civil_from_days(days: i64) -> (i32, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let mut year = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    if month <= 2 {
        year += 1;
    }
    (year as i32, month as u32, day as u32)
}

/// One document from a DDP publication (`added` / `changed` / `removed`).
#[derive(Debug, Clone, PartialEq)]
pub enum PubEvent {
    Added {
        id: String,
        fields: Value,
    },
    Changed {
        id: String,
        fields: Value,
    },
    Removed {
        id: String,
    },
    /// The publication finished its first batch (`nosub` is an error string).
    Ready {
        error: Option<String>,
    },
}

/// Frames for one subscription id. Stream `changed` frames are not publications.
fn is_stream(collection: Option<&str>) -> bool {
    collection.is_some_and(|name| name.starts_with("stream-"))
}

pub fn parse_publication(text: &str, sub_id: &str) -> Option<PubEvent> {
    let value: Value = serde_json::from_str(text).ok()?;
    let msg = value.get("msg")?.as_str()?;
    let collection = value.get("collection").and_then(|v| v.as_str());
    if is_stream(collection) {
        return None;
    }
    match msg {
        "added" => Some(PubEvent::Added {
            id: value.get("id")?.as_str()?.to_string(),
            fields: value.get("fields").cloned().unwrap_or(Value::Null),
        }),
        "changed" => Some(PubEvent::Changed {
            id: value.get("id")?.as_str()?.to_string(),
            fields: value.get("fields").cloned().unwrap_or(Value::Null),
        }),
        "removed" => Some(PubEvent::Removed {
            id: value.get("id")?.as_str()?.to_string(),
        }),
        "ready" => {
            let mine = value
                .get("subs")
                .and_then(|v| v.as_array())
                .map(|subs| subs.iter().any(|id| id.as_str() == Some(sub_id)))
                .unwrap_or(false);
            mine.then_some(PubEvent::Ready { error: None })
        }
        "nosub" if value.get("id").and_then(|v| v.as_str()) == Some(sub_id) => {
            let reason = value
                .get("error")
                .and_then(|e| e.get("reason").or_else(|| e.get("message")))
                .and_then(|v| v.as_str())
                .unwrap_or("publication failed")
                .to_string();
            Some(PubEvent::Ready {
                error: Some(reason),
            })
        }
        _ => None,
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
    fn ejson_numeric_dates_become_iso() {
        assert_eq!(
            super::ts_string(Some(&serde_json::json!({"$date": 1_700_000_000_000_i64}))),
            "2023-11-14T22:13:20.000Z"
        );
        assert_eq!(super::millis_iso(0), "1970-01-01T00:00:00.000Z");
        let shifted = super::date_param(Some(&serde_json::json!("2023-11-14T23:13:20.000+01:00")));
        assert_eq!(shifted["$date"], 1_700_000_000_000_i64);
    }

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
    fn typing_and_delete_events() {
        let typing = r#"{"msg":"changed","collection":"stream-notify-room","fields":{"eventName":"R1/typing","args":["sato",true]}}"#;
        assert_eq!(
            parse_frame(typing),
            Some(LiveEvent::Typing("R1".into(), "sato".into(), true))
        );
        let deleted = r#"{"msg":"changed","collection":"stream-notify-room","fields":{"eventName":"R1/deleteMessage","args":[{"_id":"m9"}]}}"#;
        assert_eq!(
            parse_frame(deleted),
            Some(LiveEvent::Deleted("R1".into(), "m9".into()))
        );
    }

    #[test]
    fn publication_frames_are_not_streams() {
        use super::{parse_publication, PubEvent};
        let added = r#"{"msg":"added","collection":"rocketchat_starred_message","id":"m1","fields":{"msg":"hello","rid":"R"}}"#;
        match parse_publication(added, "flex-1") {
            Some(PubEvent::Added { id, fields }) => {
                assert_eq!(id, "m1");
                assert_eq!(fields["msg"], "hello");
            }
            other => panic!("unexpected {other:?}"),
        }
        let stream = r#"{"msg":"changed","collection":"stream-room-messages","id":"id","fields":{"eventName":"R","args":[]}}"#;
        assert!(parse_publication(stream, "flex-1").is_none());
        let ready = r#"{"msg":"ready","subs":["flex-1","other"]}"#;
        assert_eq!(
            parse_publication(ready, "flex-1"),
            Some(PubEvent::Ready { error: None })
        );
        assert!(parse_publication(ready, "flex-2").is_none());
        let failed = r#"{"msg":"nosub","id":"flex-1","error":{"reason":"not allowed"}}"#;
        assert_eq!(
            parse_publication(failed, "flex-1"),
            Some(PubEvent::Ready {
                error: Some("not allowed".into())
            })
        );
    }

    #[test]
    fn subscription_change_keeps_unread_alert_and_mentions() {
        let frame = r#"{"msg":"changed","collection":"stream-notify-user","fields":{"eventName":"uid/subscriptions-changed","args":["updated",{"rid":"R1","unread":4,"alert":true,"userMentions":2}]}}"#;
        match parse_frame(frame) {
            Some(LiveEvent::Subscription(change)) => {
                assert_eq!(change.action, "updated");
                assert_eq!(change.room_id, "R1");
                assert_eq!(change.doc["unread"], 4);
                assert_eq!(change.doc["userMentions"], 2);
                assert_eq!(change.doc["alert"], true);
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn notification_and_audio_frames() {
        let desktop = r#"{"msg":"changed","collection":"stream-notify-user","fields":{"eventName":"uid/notification","args":[{"title":"sato","text":"hello","duration":2,"payload":{"_id":"m1","rid":"R1","sender":{"username":"sato"},"type":"d","name":"sato"}}]}}"#;
        match parse_frame(desktop) {
            Some(LiveEvent::Notification(notice)) => {
                assert_eq!(notice.title, "sato");
                assert_eq!(notice.room_id, "R1");
                assert_eq!(notice.duration, Some(2));
            }
            other => panic!("unexpected {other:?}"),
        }
        let audio = r#"{"msg":"changed","collection":"stream-notify-user","fields":{"eventName":"uid/audioNotification","args":[{"payload":{"_id":"m1","rid":"R1","sender":{"username":"sato"},"type":"c","name":"general"}}]}}"#;
        match parse_frame(audio) {
            Some(LiveEvent::Audio(notice)) => assert_eq!(notice.room_name, "general"),
            other => panic!("unexpected {other:?}"),
        }
        let rooms = r#"{"msg":"changed","collection":"stream-notify-user","fields":{"eventName":"uid/rooms-changed","args":["updated",{}]}}"#;
        assert_eq!(parse_frame(rooms), Some(LiveEvent::RoomsChanged));
        let otr = r#"{"msg":"changed","collection":"stream-notify-user","fields":{"eventName":"uid/otr","args":["handshake",{"roomId":"R1","userId":"PEER","publicKey":"{}","refresh":false}]}}"#;
        match parse_frame(otr) {
            Some(LiveEvent::Otr(event)) => {
                assert_eq!(event.kind, "handshake");
                assert_eq!(event.room_id, "R1");
                assert_eq!(event.user_id, "PEER");
                assert!(!event.refresh);
            }
            other => panic!("unexpected {other:?}"),
        }
    }
}
