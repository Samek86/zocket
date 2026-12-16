use serde_json::{json, Value};

use crate::notify::{
    audio_notice, desktop_notice, subscription_change, AudioNotice, DesktopNotice,
    SubscriptionChange,
};
use crate::otr::{parse_otr_args, OtrEvent};
use crate::webrtc::{parse_room_webrtc, parse_user_webrtc, WebRtcFrame};
use crate::ChatMessage;

#[derive(Debug, Clone, PartialEq)]
pub enum LiveEvent {
    Message(ChatMessage),
    /// `stream-notify-user` `<uid>/rooms-changed`. The room document changed.
    RoomsChanged,
    /// `stream-notify-room` `<rid>/typing`: room id, shown name, typing or stopped.
    Typing(String, String, bool),
    /// `stream-notify-room` `<rid>/deleteMessage`: room id, message id.
    Deleted(String, String),
    /// `stream-notify-room` `<rid>/deleteMessageBulk` from `cleanRoomHistory`.
    DeletedBulk(BulkDelete),
    /// `stream-notify-user` `<uid>/notification`.
    Notification(DesktopNotice),
    /// `stream-notify-user` `<uid>/audioNotification`.
    Audio(AudioNotice),
    /// `stream-notify-user` `<uid>/otr`: handshake, acknowledge, deny, end.
    Otr(OtrEvent),
    /// `stream-notify-user` `<uid>/webrtc` or `stream-notify-room` `<rid>/webrtc`.
    WebRtc(WebRtcFrame),
    /// `stream-notify-user` `<uid>/subscriptions-changed`, including unread,
    /// alert and userMentions on the subscription document.
    Subscription(SubscriptionChange),
    /// `activeUsers`: a `users` collection `added`, `changed`, or `removed`.
    Presence(crate::presence::PresenceUpdate),
    /// `stream-notify-logged`: `updateEmojiCustom`, `deleteEmojiCustom`, `updateAvatar`.
    Logged(crate::emoji::LoggedNotice),
    /// `stream-notify-all`: `updateCustomSound`, `deleteCustomSound`.
    CustomSound(crate::audio_assets::SoundChange),
    /// Meteor.Streamer `importers` event `progress`.
    ImportProgress(Value),
    /// Meteor.Streamer `apps`. `event` is `app/statusUpdate` and the like.
    /// `payload` is the first stream argument (an id string or an object).
    AppStream {
        event: String,
        payload: Value,
    },
    Disconnected(String),
    /// DDP `login` was rejected (an expired resume token, typically).
    /// The session does not retry, and the socket is closed.
    LoginFailed(String),
    /// The socket was online, dropped, and connected again.
    /// `RoomManager` then calls `loadMissedMessages` for each open room.
    Reconnected,
}

/// A DDP method call, the object `Meteor.call` writes on the websocket.
pub fn method_call(id: &str, method: &str, params: Value) -> Value {
    json!({"msg":"method","id":id,"method":method,"params":params})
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
    if collection == "stream-notify-user" && event.ends_with("/webrtc") {
        return parse_user_webrtc(args?).map(LiveEvent::WebRtc);
    }
    if collection == "stream-notify-logged" {
        return crate::emoji::logged_event(event, args?).map(LiveEvent::Logged);
    }
    if collection == "stream-notify-all" {
        return crate::audio_assets::sound_change(event, args?).map(LiveEvent::CustomSound);
    }
    if collection == "stream-importers" && event == "progress" {
        return Some(LiveEvent::ImportProgress(args?.first()?.clone()));
    }
    if collection == "stream-apps" {
        let payload = args
            .and_then(|items| items.first())
            .cloned()
            .unwrap_or(Value::Null);
        return Some(LiveEvent::AppStream {
            event: event.to_string(),
            payload,
        });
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
        if kind == "deleteMessageBulk" {
            return Some(LiveEvent::DeletedBulk(parse_bulk_delete(
                room,
                args.first()?,
            )?));
        }
        if kind == "webrtc" {
            return parse_room_webrtc(room, args).map(LiveEvent::WebRtc);
        }
    }
    None
}

/// `deleteMessageBulk` arguments: a timestamp window, optional pinned skip, optional usernames.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BulkDelete {
    pub room_id: String,
    pub oldest_ms: Option<i64>,
    pub oldest_inclusive: bool,
    pub latest_ms: Option<i64>,
    pub latest_inclusive: bool,
    pub exclude_pinned: bool,
    pub users: Vec<String>,
}

fn parse_bulk_delete(room: &str, body: &Value) -> Option<BulkDelete> {
    let ts = body.get("ts")?;
    let (oldest_ms, oldest_inclusive) = bound(ts, "$gte", "$gt")?;
    let (latest_ms, latest_inclusive) = bound(ts, "$lte", "$lt")?;
    if oldest_ms.is_none() && latest_ms.is_none() {
        return None;
    }
    let users = body
        .get("users")
        .and_then(|value| value.as_array())
        .map(|list| {
            list.iter()
                .filter_map(|value| value.as_str().map(str::to_string))
                .filter(|name| !name.is_empty())
                .collect()
        })
        .unwrap_or_default();
    Some(BulkDelete {
        room_id: room.to_string(),
        oldest_ms,
        oldest_inclusive,
        latest_ms,
        latest_inclusive,
        exclude_pinned: body
            .get("excludePinned")
            .and_then(|value| value.as_bool())
            .unwrap_or(false),
        users,
    })
}

/// One side of the `ts` query. `($gte, $gt)` or `($lte, $lt)`.
fn bound(ts: &Value, inclusive_key: &str, exclusive_key: &str) -> Option<(Option<i64>, bool)> {
    if let Some(value) = ts.get(inclusive_key) {
        return json_millis(value).map(|ms| (Some(ms), true));
    }
    if let Some(value) = ts.get(exclusive_key) {
        return json_millis(value).map(|ms| (Some(ms), false));
    }
    Some((None, true))
}

fn json_millis(value: &Value) -> Option<i64> {
    match value {
        Value::String(text) => iso_millis(text),
        Value::Number(number) => number
            .as_i64()
            .or_else(|| number.as_f64().map(|n| n as i64)),
        Value::Object(obj) => obj.get("$date").and_then(json_millis),
        _ => None,
    }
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

/// `Meteor.call('updateMessage', { _id, rid, msg })`.
pub fn update_message_params(id: &str, room_id: &str, msg: &str) -> Value {
    serde_json::json!([{ "_id": id, "rid": room_id, "msg": msg }])
}

/// `Meteor.call('deleteMessage', { _id })`.
pub fn delete_message_params(id: &str) -> Value {
    serde_json::json!([{ "_id": id }])
}

/// `Meteor.call('ignoreUser', { rid, userId, ignore })`.
///
/// `MessageAction.js` `ignore-user` passes `ignore: true`. `unignore-user`
/// passes `ignore: false`. The same object is what `userActions.js` sends.
pub fn ignore_user_params(room_id: &str, user_id: &str, ignore: bool) -> Value {
    serde_json::json!([{ "rid": room_id, "userId": user_id, "ignore": ignore }])
}

/// `Meteor.call('unreadMessages', message)` from
/// `packages/rocketchat-message-mark-as-unread/client/actionButton.js`.
///
/// The first argument is the message document. Date fields are EJSON
/// `{$date}` so the server can compare `firstUnreadMessage.ts` with the
/// subscription `ls`. The sidebar item passes `null` and a room id instead;
/// that call is not this one.
pub fn unread_messages_params(message: &ChatMessage) -> Value {
    serde_json::json!([message_argument(message)])
}

/// The message document Meteor sends as a method argument.
///
/// `unreadMessages` and `loadSurroundingMessages` both pass the whole document.
/// Date fields are EJSON `{$date}` so the server sees a `Date`.
pub fn message_argument(message: &ChatMessage) -> Value {
    let mut doc = if message.raw.is_object() {
        message.raw.clone()
    } else {
        serde_json::json!({
            "_id": message.id,
            "rid": message.room_id,
            "msg": message.text,
            "ts": message.ts,
        })
    };
    if let Some(obj) = doc.as_object_mut() {
        if obj
            .get("_id")
            .and_then(|value| value.as_str())
            .unwrap_or("")
            .is_empty()
        {
            obj.insert("_id".into(), serde_json::json!(message.id));
        }
        if obj
            .get("rid")
            .and_then(|value| value.as_str())
            .unwrap_or("")
            .is_empty()
            && !message.room_id.is_empty()
        {
            obj.insert("rid".into(), serde_json::json!(message.room_id));
        }
        if !obj.contains_key("ts") && !message.ts.is_empty() {
            obj.insert("ts".into(), serde_json::json!(message.ts));
        }
    }
    write_ejson_dates(&mut doc);
    doc
}

/// `Meteor.call('readMessages', rid)` from `readMessages.js` and the
/// Shift+Esc handler in `packages/rocketchat-ui-master/client/main.js`.
pub fn read_messages_params(room_id: &str) -> Value {
    serde_json::json!([room_id])
}

/// `Meteor.call('setReaction', reaction, messageId)` from `chatMessages.send`.
///
/// `reaction` is the `:shortcode:` key, colons included. `shouldReact` is
/// omitted, so the server toggles.
pub fn set_reaction_params(reaction: &str, message_id: &str) -> Value {
    serde_json::json!([reaction, message_id])
}

/// `Meteor.call('openRoom', rid)` when a spotlight hit is a hidden subscription
/// (`openRoom.js` sets `open: true` before the room is shown again).
pub fn open_room_params(room_id: &str) -> Value {
    serde_json::json!([room_id])
}

/// Meteor stores `ts`, `_updatedAt`, `editedAt`, `pinnedAt` and `uploadedAt`
/// as `Date`. A method argument revives them as `{$date: millis}`.
fn write_ejson_dates(value: &mut Value) {
    let ejson_date = value
        .as_object()
        .is_some_and(|obj| obj.len() == 1 && obj.contains_key("$date"));
    if ejson_date {
        let converted = date_param(Some(value));
        if !converted.is_null() {
            *value = converted;
        }
        return;
    }
    match value {
        Value::Array(items) => {
            for item in items {
                write_ejson_dates(item);
            }
        }
        Value::Object(obj) => {
            for (key, child) in obj.iter_mut() {
                if is_message_date_key(key) {
                    let converted = date_param(Some(child));
                    if !converted.is_null() {
                        *child = converted;
                    }
                } else {
                    write_ejson_dates(child);
                }
            }
        }
        _ => {}
    }
}

fn is_message_date_key(key: &str) -> bool {
    matches!(
        key,
        "ts" | "_updatedAt" | "editedAt" | "pinnedAt" | "uploadedAt"
    )
}

/// Insert `message`, or replace the row with the same `_id`. True when it was new.
pub fn upsert_message(list: &mut Vec<ChatMessage>, message: ChatMessage) -> bool {
    if let Some(existing) = list.iter_mut().find(|item| item.id == message.id) {
        *existing = message;
        false
    } else {
        list.push(message);
        true
    }
}

/// Drop one message. True when a row was removed.
pub fn remove_message(list: &mut Vec<ChatMessage>, id: &str) -> bool {
    let before = list.len();
    list.retain(|message| message.id != id);
    list.len() != before
}

/// Drop rows `cleanRoomHistory` would. Returns the ids that left the list.
pub fn remove_bulk(list: &mut Vec<ChatMessage>, bulk: &BulkDelete) -> Vec<String> {
    let mut removed = Vec::new();
    list.retain(|message| {
        if bulk_matches(message, bulk) {
            removed.push(message.id.clone());
            false
        } else {
            true
        }
    });
    removed
}

fn bulk_matches(message: &ChatMessage, bulk: &BulkDelete) -> bool {
    if !message.room_id.is_empty() && message.room_id != bulk.room_id {
        return false;
    }
    if bulk.exclude_pinned
        && message
            .raw
            .get("pinned")
            .and_then(|value| value.as_bool())
            .unwrap_or(false)
    {
        return false;
    }
    if !bulk.users.is_empty() && !bulk.users.iter().any(|user| user == &message.username) {
        return false;
    }
    let Some(ts) = iso_millis(&message.ts) else {
        return false;
    };
    if let Some(oldest) = bulk.oldest_ms {
        let before = if bulk.oldest_inclusive {
            ts < oldest
        } else {
            ts <= oldest
        };
        if before {
            return false;
        }
    }
    if let Some(latest) = bulk.latest_ms {
        let after = if bulk.latest_inclusive {
            ts > latest
        } else {
            ts >= latest
        };
        if after {
            return false;
        }
    }
    true
}

/// Stamp a local edit the way `RocketChat.updateMessage` does, until the stream copy arrives.
pub fn apply_local_edit(
    message: &mut ChatMessage,
    text: &str,
    editor_id: &str,
    editor_username: &str,
    edited_at: &str,
) {
    message.text = text.to_string();
    let Some(obj) = message.raw.as_object_mut() else {
        return;
    };
    obj.insert("msg".into(), serde_json::json!(text));
    obj.insert("editedAt".into(), serde_json::json!(edited_at));
    obj.insert(
        "editedBy".into(),
        serde_json::json!({ "_id": editor_id, "username": editor_username }),
    );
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

/// Milliseconds since the Unix epoch for an ISO-8601 timestamp.
pub fn iso_millis(text: &str) -> Option<i64> {
    iso_to_ejson(text)?
        .get("$date")
        .and_then(|value| value.as_i64())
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
    fn an_edit_replaces_the_same_message_and_keeps_edited_at() {
        let frame = r#"{"msg":"changed","collection":"stream-room-messages","fields":{"eventName":"ROOM","args":[{"_id":"m1","rid":"ROOM","msg":"changed","editedAt":"2026-11-19T04:00:00.000Z","editedBy":{"_id":"u","username":"alice"},"u":{"_id":"u","username":"alice"},"ts":"2026-11-19T03:21:05.000Z"}]}}"#;
        let Some(LiveEvent::Message(edited)) = parse_frame(frame) else {
            panic!("expected a message");
        };
        assert_eq!(edited.text, "changed");
        assert!(edited.raw.get("editedAt").is_some());
        let original = super::message_from_value(&serde_json::json!({
            "_id": "m1",
            "rid": "ROOM",
            "msg": "old",
            "u": {"username": "alice"},
            "ts": "2026-11-19T03:21:05.000Z"
        }));
        let mut list = vec![original];
        assert!(!super::upsert_message(&mut list, edited));
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].text, "changed");
        assert_eq!(
            list[0]
                .raw
                .pointer("/editedBy/username")
                .and_then(|v| v.as_str()),
            Some("alice")
        );
        super::apply_local_edit(
            &mut list[0],
            "local",
            "u",
            "alice",
            "2026-11-19T04:01:00.000Z",
        );
        assert_eq!(list[0].text, "local");
        assert!(list[0].raw.get("editedAt").is_some());
    }

    #[test]
    fn delete_message_bulk_skips_pinned_rows_and_other_users() {
        let frame = r#"{"msg":"changed","collection":"stream-notify-room","fields":{"eventName":"R1/deleteMessageBulk","args":[{"rid":"R1","excludePinned":true,"ts":{"$gte":{"$date":1700000000000},"$lte":{"$date":1700003600000}},"users":["alice"]}]}}"#;
        let Some(LiveEvent::DeletedBulk(bulk)) = parse_frame(frame) else {
            panic!("expected a bulk delete");
        };
        assert_eq!(bulk.room_id, "R1");
        assert!(bulk.exclude_pinned);
        assert_eq!(bulk.users, vec!["alice".to_string()]);
        let row = |id: &str, user: &str, ts: &str, pinned: bool| {
            super::message_from_value(&serde_json::json!({
                "_id": id,
                "rid": "R1",
                "msg": "x",
                "u": {"username": user},
                "ts": ts,
                "pinned": pinned
            }))
        };
        let mut list = vec![
            row("keep-early", "alice", "2023-11-14T22:13:19.000Z", false),
            row("drop", "alice", "2023-11-14T22:13:20.000Z", false),
            row("pinned", "alice", "2023-11-14T22:20:00.000Z", true),
            row("bob", "bob", "2023-11-14T22:20:00.000Z", false),
            row("other-room", "alice", "2023-11-14T22:20:00.000Z", false),
        ];
        list[4].room_id = "R2".into();
        let removed = super::remove_bulk(&mut list, &bulk);
        assert_eq!(removed, vec!["drop".to_string()]);
        let ids: Vec<_> = list.iter().map(|message| message.id.as_str()).collect();
        assert_eq!(ids, vec!["keep-early", "pinned", "bob", "other-room"]);
        assert!(super::remove_message(&mut list, "bob"));
        assert_eq!(
            super::delete_message_params("m9"),
            serde_json::json!([{"_id": "m9"}])
        );
        assert_eq!(
            super::update_message_params("m1", "R1", "hello"),
            serde_json::json!([{"_id": "m1", "rid": "R1", "msg": "hello"}])
        );
        let react = super::method_call(
            "3",
            "setReaction",
            super::set_reaction_params(":grinning:", "m1"),
        );
        assert_eq!(
            react.to_string(),
            r#"{"id":"3","method":"setReaction","msg":"method","params":[":grinning:","m1"]}"#
        );
    }

    #[test]
    fn ignore_user_and_unread_messages_match_the_0743_calls() {
        let ignore = super::method_call(
            "1",
            "ignoreUser",
            super::ignore_user_params("ROOM", "USER", true),
        );
        assert_eq!(
            ignore.to_string(),
            r#"{"id":"1","method":"ignoreUser","msg":"method","params":[{"ignore":true,"rid":"ROOM","userId":"USER"}]}"#
        );
        let unignore = super::method_call(
            "2",
            "ignoreUser",
            super::ignore_user_params("ROOM", "USER", false),
        );
        assert_eq!(
            unignore.to_string(),
            r#"{"id":"2","method":"ignoreUser","msg":"method","params":[{"ignore":false,"rid":"ROOM","userId":"USER"}]}"#
        );
        // The message text is an ISO timestamp on purpose: only Date fields
        // become `{$date}`. `actionButton.js` sends the whole document.
        let message = super::message_from_value(&serde_json::json!({
            "_id": "m1",
            "rid": "ROOM",
            "msg": "2023-11-14T22:13:20.000Z",
            "ts": "2023-11-14T22:13:20.000Z",
            "u": {"_id": "USER", "username": "alice"},
            "_updatedAt": {"$date": 1_700_000_000_000_i64}
        }));
        let frame = super::method_call(
            "3",
            "unreadMessages",
            super::unread_messages_params(&message),
        );
        assert_eq!(
            frame.to_string(),
            r#"{"id":"3","method":"unreadMessages","msg":"method","params":[{"_id":"m1","_updatedAt":{"$date":1700000000000},"msg":"2023-11-14T22:13:20.000Z","rid":"ROOM","ts":{"$date":1700000000000},"u":{"_id":"USER","username":"alice"}}]}"#
        );
        let already = super::message_from_value(&serde_json::json!({
            "_id": "m1",
            "rid": "ROOM",
            "msg": "2023-11-14T22:13:20.000Z",
            "ts": {"$date": 1_700_000_000_000_i64},
            "u": {"_id": "USER", "username": "alice"},
            "_updatedAt": {"$date": 1_700_000_000_000_i64}
        }));
        assert_eq!(
            super::unread_messages_params(&already),
            super::unread_messages_params(&message)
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
        let read = super::method_call("5", "readMessages", super::read_messages_params("ROOM"));
        assert_eq!(
            read.to_string(),
            r#"{"id":"5","method":"readMessages","msg":"method","params":["ROOM"]}"#
        );
        let reopen = super::method_call("6", "openRoom", super::open_room_params("ROOM"));
        assert_eq!(
            reopen.to_string(),
            r#"{"id":"6","method":"openRoom","msg":"method","params":["ROOM"]}"#
        );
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
        let avatar = r#"{"msg":"changed","collection":"stream-notify-logged","fields":{"eventName":"updateAvatar","args":[{"username":"sato"}]}}"#;
        assert_eq!(
            parse_frame(avatar),
            Some(LiveEvent::Logged(crate::emoji::LoggedNotice::UpdateAvatar(
                "sato".into()
            )))
        );
        let emoji = r#"{"msg":"changed","collection":"stream-notify-logged","fields":{"eventName":"deleteEmojiCustom","args":[{"emojiData":{"name":"bird","extension":"png"}}]}}"#;
        match parse_frame(emoji) {
            Some(LiveEvent::Logged(crate::emoji::LoggedNotice::DeleteEmoji(change))) => {
                assert_eq!(change.name, "bird");
            }
            other => panic!("unexpected {other:?}"),
        }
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
        let sound = r#"{"msg":"changed","collection":"stream-notify-all","fields":{"eventName":"updateCustomSound","args":[{"soundData":{"_id":"morning","name":"Morning","extension":"mp3"}}]}}"#;
        let progress = r#"{"msg":"changed","collection":"stream-importers","fields":{"eventName":"progress","args":[{"key":"slack","step":"importer_importing_users","count":{"completed":1,"total":4}}]}}"#;
        let status = r#"{"msg":"changed","collection":"stream-apps","fields":{"eventName":"app/statusUpdate","args":[{"appId":"abc","status":"manually_enabled"}]}}"#;
        match parse_frame(sound) {
            Some(LiveEvent::CustomSound(change)) => assert_eq!(change.id(), "morning"),
            other => panic!("unexpected {other:?}"),
        }
        match parse_frame(progress) {
            Some(LiveEvent::ImportProgress(body)) => {
                assert_eq!(body["key"], "slack");
                assert_eq!(body["count"]["completed"], 1);
            }
            other => panic!("unexpected {other:?}"),
        }
        match parse_frame(status) {
            Some(LiveEvent::AppStream { event, payload }) => {
                assert_eq!(event, "app/statusUpdate");
                assert_eq!(payload["appId"], "abc");
            }
            other => panic!("unexpected {other:?}"),
        }
    }
}
