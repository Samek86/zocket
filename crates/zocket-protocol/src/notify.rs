//! Desktop and audio notifications, and the unread badge, as the 0.74.3
//! client applies them.
//!
//! The server emits `stream-notify-user` `<uid>/notification`
//! (`packages/rocketchat-lib/server/functions/notifications/desktop.js`) and
//! `<uid>/audioNotification` (`audio.js`). The client decides whether the
//! focused window still plays a sound in `client/notifications/notification.js`
//! and `packages/rocketchat-ui/client/lib/notification.js`.
//!
//! Unread, alert and mention counters travel on `subscriptions-changed`
//! (`server/publications/subscription.js`). The tray badge is Electron's total
//! (`tray_summary`, including mentions). The window title and the favicon
//! badge are `Session.unread` from `client/startup/unread.js` (`session_unread`),
//! which does not include mention counters.
//!
//! Per-room desktop and audio preferences are saved with
//! `saveNotificationSettings`, `saveDesktopNotificationDuration` and
//! `saveAudioNotificationValue`
//! (`packages/rocketchat-push-notifications/server/methods/saveNotificationSettings.js`).

use serde_json::{json, Value};

use crate::Room;

/// One desktop notification from `<uid>/notification`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesktopNotice {
    pub title: String,
    pub text: String,
    /// Seconds from the event. `None` when the server omitted it. `0` is the
    /// same as omitted: the client falls through to the user preference.
    pub duration: Option<i64>,
    pub message_id: String,
    pub room_id: String,
    pub room_type: String,
    pub room_name: String,
    pub sender: String,
    /// Message type (`e2e`, …) from `payload.message.t`.
    pub message_type: String,
}

/// One audio notification from `<uid>/audioNotification`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioNotice {
    pub message_id: String,
    pub room_id: String,
    pub room_type: String,
    pub room_name: String,
    pub sender: String,
}

/// `subscriptions-changed` args: the client action and the subscription document.
#[derive(Debug, Clone, PartialEq)]
pub struct SubscriptionChange {
    /// `inserted`, `updated` or `removed`.
    pub action: String,
    pub room_id: String,
    pub doc: Value,
}

/// What the tray and the taskbar overlay draw. A count is the summed `unread`
/// (Electron's numeric badge). A dot is an alert with nothing to count
/// (`Session.unread === '•'`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayMark {
    None,
    Dot,
    Count(u32),
}

impl TrayMark {
    /// The glyph Electron paints: `9+` above nine, `•` for an alert.
    pub fn glyph(self) -> &'static str {
        match self {
            TrayMark::None => "",
            TrayMark::Dot => "•",
            TrayMark::Count(n) if n > 9 => "9+",
            TrayMark::Count(1) => "1",
            TrayMark::Count(2) => "2",
            TrayMark::Count(3) => "3",
            TrayMark::Count(4) => "4",
            TrayMark::Count(5) => "5",
            TrayMark::Count(6) => "6",
            TrayMark::Count(7) => "7",
            TrayMark::Count(8) => "8",
            TrayMark::Count(9) => "9",
            TrayMark::Count(_) => "9+",
        }
    }
}

/// Totals behind the tray icon. Electron sums numeric `Session.unread` values
/// and also falls back to mention counters; that fallback is `mentions` here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TraySummary {
    pub mark: TrayMark,
    pub unread: i32,
    pub mentions: i32,
}

/// `Session.get('unread')` from `client/startup/unread.js`.
///
/// A count of 1..=999 is a JavaScript number, so Favico paints it red
/// (`#ac1b1b`). `999+` and `•` are strings, so Favico paints them green
/// (`#3d8a3a`). `''` clears the badge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionUnread {
    Clear,
    Count(u32),
    Overflow,
    Dot,
}

impl SessionUnread {
    /// The value interpolated into `document.title` and `favico.badge`.
    pub fn text(self) -> String {
        match self {
            SessionUnread::Clear => String::new(),
            SessionUnread::Count(count) => count.to_string(),
            SessionUnread::Overflow => "999+".to_string(),
            SessionUnread::Dot => "•".to_string(),
        }
    }

    /// `typeof unread !== 'number'` selects the green favicon badge.
    pub fn badge_rgb(self) -> Option<[u8; 3]> {
        match self {
            SessionUnread::Clear => None,
            SessionUnread::Count(_) => Some([0xac, 0x1b, 0x1b]),
            SessionUnread::Overflow | SessionUnread::Dot => Some([0x3d, 0x8a, 0x3a]),
        }
    }
}

/// `document.title = unread === '' ? siteName : `(${ unread }) ${ siteName }``.
pub fn window_title(unread: SessionUnread, site_name: &str) -> String {
    match unread {
        SessionUnread::Clear => site_name.to_string(),
        other => format!("({}) {}", other.text(), site_name),
    }
}

/// Whether a `notification` event plays a sound and opens a desktop toast.
/// The desktop app is not the embedded layout, so the branch is the `else` in
/// `notification.js`. `showDesktop` then suppresses the toast when this room
/// is focused, and when the user is busy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DesktopPlan {
    pub play_sound: bool,
    pub show_desktop: bool,
}

pub fn desktop_plan(focused: bool, same_room: bool, mute_focused: bool, busy: bool) -> DesktopPlan {
    let outside = !focused || !same_room;
    DesktopPlan {
        play_sound: !busy && (outside || !mute_focused),
        show_desktop: outside && !busy,
    }
}

/// `audioNotification` handler, then `KonchatNotification.newMessage`'s busy check.
pub fn play_audio(focused: bool, same_room: bool, mute_focused: bool, busy: bool) -> bool {
    if busy {
        return false;
    }
    !focused || !same_room || !mute_focused
}

/// Sound id `newMessage` actually plays. `none` is silence. An empty room
/// value, or the flex-tab default `0`, uses the account preference.
pub fn message_sound<'a>(room_value: Option<&'a str>, account: &'a str) -> Option<&'a str> {
    match room_value.map(str::trim).filter(|value| !value.is_empty()) {
        Some("none") => None,
        Some("0") | None => account_sound(account),
        Some(value) => Some(value),
    }
}

fn account_sound(account: &str) -> Option<&str> {
    let account = account.trim();
    if account.is_empty() || account == "none" {
        None
    } else {
        Some(account)
    }
}

/// `notification.duration - 0 || preference`. Zero and missing both fall through.
pub fn effective_duration(event_duration: Option<i64>, preference: i64) -> i64 {
    match event_duration {
        Some(seconds) if seconds > 0 => seconds,
        _ => preference.max(0),
    }
}

/// `notifyNewRoom`: a room that just alerted, has never been read, and is not
/// the one on screen. Busy users hear nothing.
pub fn should_play_new_room(
    busy: bool,
    opened_name: Option<&str>,
    sub_name: &str,
    has_last_seen: bool,
    alert: bool,
) -> bool {
    if busy || !alert || has_last_seen {
        return false;
    }
    opened_name != Some(sub_name)
}

pub fn desktop_notice(value: &Value) -> Option<DesktopNotice> {
    let _ = value.as_object()?;
    let payload = value.get("payload");
    Some(DesktopNotice {
        title: string_at(value, "title"),
        text: string_at(value, "text"),
        duration: value.get("duration").and_then(json_i64),
        message_id: nested(payload, &["_id"]),
        room_id: nested(payload, &["rid"]),
        room_type: nested(payload, &["type"]),
        room_name: nested(payload, &["name"]),
        sender: nested(payload, &["sender", "username"]),
        message_type: nested(payload, &["message", "t"]),
    })
}

pub fn audio_notice(value: &Value) -> Option<AudioNotice> {
    let _ = value.as_object()?;
    let payload = value.get("payload");
    Some(AudioNotice {
        message_id: nested(payload, &["_id"]),
        room_id: nested(payload, &["rid"]),
        room_type: nested(payload, &["type"]),
        room_name: nested(payload, &["name"]),
        sender: nested(payload, &["sender", "username"]),
    })
}

pub fn subscription_change(args: &[Value]) -> Option<SubscriptionChange> {
    let action = args.first()?.as_str()?.to_string();
    let doc = args.get(1).cloned().unwrap_or(Value::Null);
    let room_id = doc
        .get("rid")
        .and_then(|value| value.as_str())
        .unwrap_or("")
        .to_string();
    Some(SubscriptionChange {
        action,
        room_id,
        doc,
    })
}

/// Copy the published subscription fields onto the room the sidebar already holds.
/// `unread`, `alert` and `userMentions` are the counters the badge reads.
pub fn apply_subscription(room: &mut Room, doc: &Value) {
    if let (Some(sub), Some(patch)) = (room.sub.as_object_mut(), doc.as_object()) {
        for (key, value) in patch {
            sub.insert(key.clone(), value.clone());
        }
    } else if doc.is_object() {
        room.sub = doc.clone();
    }
    if let Some(unread) = doc.get("unread").and_then(json_i64) {
        room.unread = unread as i32;
    }
    if let Some(alert) = doc.get("alert").and_then(|value| value.as_bool()) {
        room.alert = alert;
    }
    if let Some(favorite) = doc.get("f").and_then(|value| value.as_bool()) {
        room.favorite = favorite;
    }
    if let Some(open) = doc.get("open").and_then(|value| value.as_bool()) {
        room.open = open;
    }
    if let Some(kind) = doc
        .get("t")
        .and_then(|value| value.as_str())
        .filter(|kind| !kind.is_empty())
    {
        room.kind = kind.to_string();
    }
    if let Some(name) = doc
        .get("fname")
        .and_then(|value| value.as_str())
        .filter(|name| !name.is_empty())
        .or_else(|| {
            doc.get("name")
                .and_then(|value| value.as_str())
                .filter(|name| !name.is_empty())
        })
    {
        room.name = name.to_string();
    }
    crate::group::refresh_activity(room);
}

/// One open subscription considered by `client/startup/unread.js` and the
/// Shift+Esc / Ctrl+Esc handler in `main.js`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnreadRoom {
    pub rid: String,
    pub open: bool,
    pub alert: bool,
    pub unread: i32,
    pub hide_unread: bool,
    /// Subscription `unreadAlert`. Empty when the field is unset.
    pub unread_alert: String,
}

/// Room ids `main.js` passes to `readMessages` after the clear-all confirm.
///
/// The shortcut does nothing when `Session.unread` is `''`. That session
/// value counts open subscriptions that do not hide their unread status.
/// The calls themselves include every open subscription with `alert` or
/// `unread > 0`, including ones that hide the badge.
pub fn mark_all_read_rids(rooms: &[UnreadRoom], user_unread_alert: bool) -> Vec<String> {
    if !unread_badge_visible(rooms, user_unread_alert) {
        return Vec::new();
    }
    rooms
        .iter()
        .filter(|room| room.open && (room.alert || room.unread > 0))
        .map(|room| room.rid.clone())
        .collect()
}

fn unread_badge_visible(rooms: &[UnreadRoom], user_unread_alert: bool) -> bool {
    let mut count = 0i32;
    let mut dot = false;
    for room in rooms.iter().filter(|room| room.open && !room.hide_unread) {
        if !(room.alert || room.unread > 0) {
            continue;
        }
        count = count.saturating_add(room.unread.max(0));
        if room.alert
            && room.unread_alert != "nothing"
            && (room.unread_alert == "all" || user_unread_alert)
        {
            dot = true;
        }
    }
    count > 0 || dot
}

/// Fields `Subscriptions.setAsUnreadByRoomIdAndUserId` writes.
///
/// `unreadMessages` sets `open`, `alert` and `ls` (the message `ts`). It does
/// not change the `unread` counter. The sidebar bolds the row from `alert`.
pub fn apply_marked_unread(room: &mut Room, message_ts: &Value) {
    room.alert = true;
    room.open = true;
    if !room.sub.is_object() {
        room.sub = json!({});
    }
    if let Some(obj) = room.sub.as_object_mut() {
        obj.insert("open".into(), json!(true));
        obj.insert("alert".into(), json!(true));
        let ls = crate::ddp::date_param(Some(message_ts));
        if !ls.is_null() {
            obj.insert("ls".into(), ls);
        }
    }
}

/// Tray menu: Show or Hide, check for updates, then Quit.
/// `hidden` is `!isMainWindowVisible`.
pub fn tray_menu(hidden: bool, japanese: bool) -> (&'static str, &'static str, &'static str) {
    let show = if hidden {
        if japanese {
            "表示"
        } else {
            "Show"
        }
    } else if japanese {
        "隠す"
    } else {
        "Hide"
    };
    let update = if japanese {
        "アップデートを確認"
    } else {
        "Check for Updates"
    };
    let quit = if japanese { "終了" } else { "Quit" };
    (show, update, quit)
}

/// What the window-close path does in `mainWindow.js` once the tray exists.
/// A visible tray sets `hideOnClose`. Without it, Windows minimizes and
/// Linux quits. macOS hides either way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloseAction {
    Hide,
    Minimize,
    Quit,
}

pub fn close_action(tray_visible: bool, os: &str) -> CloseAction {
    if tray_visible || os == "macos" {
        CloseAction::Hide
    } else if os == "windows" {
        CloseAction::Minimize
    } else {
        CloseAction::Quit
    }
}

/// Electron 2.17.11 `src/scripts/tray.js` tooltip, including the grammar of
/// the English string (`a unread`).
pub fn tray_tooltip(app: &str, summary: &TraySummary, japanese: bool) -> String {
    let count = if summary.unread > 0 {
        summary.unread
    } else {
        summary.mentions
    };
    match summary.mark {
        TrayMark::None => {
            if japanese {
                format!("{app}: 未読のメッセージはありません")
            } else {
                format!("{app}: no unread message")
            }
        }
        TrayMark::Dot => {
            if japanese {
                format!("{app}: 未読のメッセージがあります")
            } else {
                format!("{app}: you have unread messages")
            }
        }
        TrayMark::Count(_) if count == 1 => {
            if japanese {
                format!("{app}: 未読のメンション/ダイレクトメッセージがあります")
            } else {
                format!("{app}: you have a unread mention/direct message")
            }
        }
        TrayMark::Count(_) => {
            if japanese {
                format!("{app}: 未読のメンション/ダイレクトメッセージが {count} 件あります")
            } else {
                format!("{app}: you have {count} unread mentions/direct messages")
            }
        }
    }
}

pub fn tray_summary(rooms: &[Room], user_unread_alert: bool) -> TraySummary {
    let mut unread = 0i32;
    let mut mentions = 0i32;
    let mut dot = false;
    for room in rooms.iter().filter(|room| counts_toward_badge(room)) {
        let room_mentions = json_i64(room.sub.get("userMentions").unwrap_or(&Value::Null))
            .unwrap_or(0)
            .max(0) as i32;
        mentions += room_mentions;
        if room.alert || room.unread > 0 {
            unread += room.unread.max(0);
            if room_sets_unread_dot(room, user_unread_alert) {
                dot = true;
            }
        }
    }
    let mark = if unread > 0 {
        TrayMark::Count(unread.min(999) as u32)
    } else if mentions > 0 {
        TrayMark::Count(mentions.min(999) as u32)
    } else if dot {
        TrayMark::Dot
    } else {
        TrayMark::None
    };
    TraySummary {
        mark,
        unread,
        mentions,
    }
}

fn counts_toward_badge(room: &Room) -> bool {
    room.open
        && !room
            .sub
            .get("hideUnreadStatus")
            .and_then(|value| value.as_bool())
            .unwrap_or(false)
}

/// `subscription.alert === true && subscription.unreadAlert !== 'nothing'`
/// and (`unreadAlert === 'all'` or the account preference is not false).
fn room_sets_unread_dot(room: &Room, user_unread_alert: bool) -> bool {
    if !room.alert {
        return false;
    }
    let preference = room
        .sub
        .get("unreadAlert")
        .and_then(|value| value.as_str())
        .unwrap_or("");
    preference != "nothing" && (preference == "all" || user_unread_alert)
}

/// `Session.unread` for the window title and `favico.badge`.
///
/// Open subscriptions with `hideUnreadStatus !== true` contribute. The sum of
/// `unread` wins: above 999 the session value is the string `999+`, otherwise
/// the number. A remaining alert with a zero sum is `•`. Mentions are not
/// counted. `user_unread_alert` is `getUserPreference(_, 'unreadAlert')`,
/// which is true when the account has not set it.
pub fn session_unread(rooms: &[Room], user_unread_alert: bool) -> SessionUnread {
    let mut count = 0i64;
    let mut dot = false;
    for room in rooms.iter().filter(|room| counts_toward_badge(room)) {
        if !(room.alert || room.unread > 0) {
            continue;
        }
        count += i64::from(room.unread.max(0));
        if room_sets_unread_dot(room, user_unread_alert) {
            dot = true;
        }
    }
    if count > 999 {
        SessionUnread::Overflow
    } else if count > 0 {
        SessionUnread::Count(count as u32)
    } else if dot {
        SessionUnread::Dot
    } else {
        SessionUnread::Clear
    }
}

/// The DDP method a room notification field saves with, and whether the value
/// is one `saveNotificationSettings` accepts.
#[derive(Debug, Clone, PartialEq)]
pub enum NotificationCall {
    /// `saveNotificationSettings(roomId, field, value)` with a string value.
    Settings(String),
    /// `saveDesktopNotificationDuration(roomId, seconds)`.
    Duration(i64),
    /// `saveAudioNotificationValue(roomId, value)`. `0` is the account default.
    Audio(Value),
}

pub fn notification_call(field: &str, value: &str) -> Option<(&'static str, NotificationCall)> {
    const CHOICES: &[&str] = &[
        "desktopNotifications",
        "audioNotifications",
        "mobilePushNotifications",
        "emailNotifications",
    ];
    const FLAGS: &[&str] = &[
        "disableNotifications",
        "hideUnreadStatus",
        "muteGroupMentions",
        "unreadAlert",
    ];
    const LEVELS: &[&str] = &["all", "mentions", "nothing", "default"];
    if CHOICES.contains(&field) {
        if !LEVELS.contains(&value) {
            return None;
        }
        return Some((
            "saveNotificationSettings",
            NotificationCall::Settings(value.to_string()),
        ));
    }
    if FLAGS.contains(&field) {
        if value != "0" && value != "1" {
            return None;
        }
        return Some((
            "saveNotificationSettings",
            NotificationCall::Settings(value.to_string()),
        ));
    }
    match field {
        "desktopNotificationDuration" => {
            let seconds = value.parse::<i64>().ok()?;
            Some((
                "saveDesktopNotificationDuration",
                NotificationCall::Duration(seconds),
            ))
        }
        "audioNotificationValue" => {
            let stored = if value == "0" {
                Value::from(0)
            } else {
                Value::String(value.to_string())
            };
            Some((
                "saveAudioNotificationValue",
                NotificationCall::Audio(stored),
            ))
        }
        _ => None,
    }
}

/// `underscore.string` `stripTags`, enough for a notification body.
pub fn strip_tags(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut inside = false;
    for ch in text.chars() {
        match ch {
            '<' => inside = true,
            '>' if inside => inside = false,
            _ if !inside => out.push(ch),
            _ => {}
        }
    }
    out
}

fn string_at(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(|item| item.as_str())
        .unwrap_or("")
        .to_string()
}

fn nested(value: Option<&Value>, path: &[&str]) -> String {
    let mut current = value;
    for key in path {
        current = current.and_then(|item| item.get(*key));
    }
    current
        .and_then(|item| item.as_str())
        .unwrap_or("")
        .to_string()
}

fn json_i64(value: &Value) -> Option<i64> {
    match value {
        Value::Number(number) => number.as_i64(),
        Value::String(text) => text.parse().ok(),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn room(id: &str, unread: i32, alert: bool, mentions: i64, hidden: bool) -> Room {
        Room {
            id: id.into(),
            kind: "c".into(),
            name: id.into(),
            topic: String::new(),
            unread,
            alert,
            favorite: false,
            open: true,
            last_message: String::new(),
            users_count: 1,
            sub: json!({
                "name": id,
                "userMentions": mentions,
                "hideUnreadStatus": hidden,
                "alert": alert,
                "unread": unread,
            }),
            room: Value::Null,
        }
    }

    #[test]
    fn desktop_and_audio_payloads_match_the_0743_emitters() {
        let desktop = json!({
            "title": "sato",
            "text": "<b>hello</b>",
            "duration": 3,
            "payload": {
                "_id": "m1",
                "rid": "R1",
                "sender": {"_id": "u", "username": "sato"},
                "type": "d",
                "name": "sato",
                "message": {"msg": "hello", "t": "e2e"}
            }
        });
        let notice = desktop_notice(&desktop).unwrap();
        assert_eq!(notice.title, "sato");
        assert_eq!(notice.room_id, "R1");
        assert_eq!(notice.sender, "sato");
        assert_eq!(notice.message_type, "e2e");
        assert_eq!(notice.duration, Some(3));
        assert_eq!(strip_tags(&notice.text), "hello");

        let audio = json!({
            "payload": {"_id": "m1", "rid": "R1", "sender": {"username": "sato"}, "type": "c", "name": "general"}
        });
        let audio = audio_notice(&audio).unwrap();
        assert_eq!(audio.room_name, "general");
        assert_eq!(audio.room_type, "c");
    }

    #[test]
    fn subscription_change_carries_unread_alert_and_mentions() {
        let args = vec![
            json!("updated"),
            json!({"rid": "R1", "unread": 4, "alert": true, "userMentions": 2, "groupMentions": 1}),
        ];
        let change = subscription_change(&args).unwrap();
        assert_eq!(change.action, "updated");
        assert_eq!(change.room_id, "R1");
        let mut room = room("R1", 0, false, 0, false);
        apply_subscription(&mut room, &change.doc);
        assert_eq!(room.unread, 4);
        assert!(room.alert);
        assert_eq!(room.sub["userMentions"], 2);
        assert_eq!(room.sub["groupMentions"], 1);
        let unread_count = room.unread;
        apply_marked_unread(&mut room, &json!("2023-11-14T22:13:20.000Z"));
        assert!(room.alert);
        assert!(room.open);
        assert_eq!(room.unread, unread_count);
        assert_eq!(room.sub["alert"], true);
        assert_eq!(room.sub["open"], true);
        assert_eq!(room.sub["ls"]["$date"], 1_700_000_000_000_i64);
    }

    #[test]
    fn focus_rules_follow_notification_js() {
        let focused_here = desktop_plan(true, true, false, false);
        assert!(focused_here.play_sound);
        assert!(!focused_here.show_desktop);
        let muted = desktop_plan(true, true, true, false);
        assert!(!muted.play_sound);
        assert!(!muted.show_desktop);
        let other_room = desktop_plan(true, false, true, false);
        assert!(other_room.play_sound && other_room.show_desktop);
        let busy = desktop_plan(false, false, false, true);
        assert!(!busy.play_sound && !busy.show_desktop);
        assert!(!play_audio(true, true, true, false));
        assert!(play_audio(true, true, false, false));
        assert!(!play_audio(false, false, false, true));
    }

    #[test]
    fn sound_choice_and_duration_follow_konchat() {
        assert_eq!(message_sound(Some("none"), "chime"), None);
        assert_eq!(message_sound(Some("door"), "chime"), Some("door"));
        assert_eq!(message_sound(Some("0"), "chime"), Some("chime"));
        assert_eq!(message_sound(None, "none"), None);
        assert_eq!(effective_duration(Some(0), 4), 4);
        assert_eq!(effective_duration(Some(2), 4), 2);
        assert_eq!(effective_duration(None, 0), 0);
    }

    #[test]
    fn tray_badge_sums_unread_and_uses_a_dot_for_a_quiet_alert() {
        let rooms = vec![
            room("a", 2, true, 1, false),
            room("b", 3, true, 0, false),
            room("hidden", 9, true, 4, true),
        ];
        let summary = tray_summary(&rooms, true);
        assert_eq!(summary.unread, 5);
        assert_eq!(summary.mentions, 1);
        assert_eq!(summary.mark, TrayMark::Count(5));
        assert_eq!(summary.mark.glyph(), "5");

        let mut quiet = room("c", 0, true, 0, false);
        quiet.sub["unreadAlert"] = json!("all");
        assert_eq!(tray_summary(&[quiet], false).mark, TrayMark::Dot);

        let mut silenced = room("d", 0, true, 0, false);
        silenced.sub["unreadAlert"] = json!("nothing");
        assert_eq!(tray_summary(&[silenced], true).mark, TrayMark::None);

        let mut mentions_only = room("e", 0, false, 2, false);
        mentions_only.unread = 0;
        assert_eq!(
            tray_summary(&[mentions_only], true).mark,
            TrayMark::Count(2)
        );
        assert_eq!(TrayMark::Count(12).glyph(), "9+");
        let summary = tray_summary(&rooms, true);
        assert_eq!(
            tray_tooltip("zocket", &summary, false),
            "zocket: you have 5 unread mentions/direct messages"
        );
        assert!(tray_tooltip("zocket", &summary, true).contains("5"));
        assert_eq!(
            tray_tooltip(
                "zocket",
                &TraySummary {
                    mark: TrayMark::None,
                    unread: 0,
                    mentions: 0
                },
                false
            ),
            "zocket: no unread message"
        );
        assert_eq!(tray_menu(true, false), ("Show", "Check for Updates", "Quit"));
        assert_eq!(tray_menu(false, false), ("Hide", "Check for Updates", "Quit"));
        assert_eq!(tray_menu(true, true), ("表示", "アップデートを確認", "終了"));
        assert_eq!(tray_menu(false, true), ("隠す", "アップデートを確認", "終了"));
        assert_eq!(close_action(true, "linux"), CloseAction::Hide);
        assert_eq!(close_action(false, "linux"), CloseAction::Quit);
        assert_eq!(close_action(false, "windows"), CloseAction::Minimize);
        assert_eq!(close_action(true, "windows"), CloseAction::Hide);
        assert_eq!(close_action(false, "macos"), CloseAction::Hide);
    }

    #[test]
    fn session_unread_matches_unread_js_title_and_favico_color() {
        let rooms = vec![
            room("a", 2, true, 1, false),
            room("b", 3, true, 0, false),
            room("hidden", 9, true, 4, true),
        ];
        assert_eq!(session_unread(&rooms, true), SessionUnread::Count(5));
        assert_eq!(
            window_title(SessionUnread::Count(5), "アオイ工業"),
            "(5) アオイ工業"
        );
        assert_eq!(
            SessionUnread::Count(5).badge_rgb(),
            Some([0xac, 0x1b, 0x1b])
        );

        assert_eq!(
            session_unread(&[room("full", 999, true, 0, false)], true),
            SessionUnread::Count(999)
        );
        assert_eq!(
            session_unread(
                &[
                    room("a", 600, true, 0, false),
                    room("b", 500, false, 0, false)
                ],
                true
            ),
            SessionUnread::Overflow
        );
        assert_eq!(
            window_title(SessionUnread::Overflow, "Rocket.Chat"),
            "(999+) Rocket.Chat"
        );
        assert_eq!(
            SessionUnread::Overflow.badge_rgb(),
            Some([0x3d, 0x8a, 0x3a])
        );

        let mut quiet = room("c", 0, true, 0, false);
        quiet.sub["unreadAlert"] = json!("all");
        assert_eq!(session_unread(&[quiet], false), SessionUnread::Dot);
        assert_eq!(
            window_title(SessionUnread::Dot, "Rocket.Chat"),
            "(•) Rocket.Chat"
        );
        assert_eq!(SessionUnread::Dot.badge_rgb(), Some([0x3d, 0x8a, 0x3a]));

        let mut mentions_mode = room("d", 0, true, 0, false);
        mentions_mode.sub["unreadAlert"] = json!("mentions");
        assert_eq!(
            session_unread(std::slice::from_ref(&mentions_mode), false),
            SessionUnread::Clear
        );
        assert_eq!(
            session_unread(std::slice::from_ref(&mentions_mode), true),
            SessionUnread::Dot
        );

        let mut silenced = room("e", 0, true, 0, false);
        silenced.sub["unreadAlert"] = json!("nothing");
        assert_eq!(session_unread(&[silenced], true), SessionUnread::Clear);
        assert_eq!(
            window_title(SessionUnread::Clear, "Rocket.Chat"),
            "Rocket.Chat"
        );
        assert_eq!(window_title(SessionUnread::Clear, ""), "");
        assert_eq!(SessionUnread::Clear.badge_rgb(), None);

        // An unset room preference follows the account flag. Mentions never
        // become Session.unread (the tray still counts them).
        assert_eq!(
            session_unread(&[room("g", 0, true, 0, false)], false),
            SessionUnread::Clear
        );
        assert_eq!(
            session_unread(&[room("g", 0, true, 0, false)], true),
            SessionUnread::Dot
        );
        let mentions_only = room("m", 0, false, 3, false);
        assert_eq!(
            session_unread(std::slice::from_ref(&mentions_only), true),
            SessionUnread::Clear
        );
        assert_eq!(
            tray_summary(std::slice::from_ref(&mentions_only), true).mark,
            TrayMark::Count(3)
        );

        let mut counted = room("f", 2, true, 0, false);
        counted.sub["unreadAlert"] = json!("all");
        assert_eq!(session_unread(&[counted], true), SessionUnread::Count(2));

        let mut closed = room("z", 4, true, 0, false);
        closed.open = false;
        assert_eq!(session_unread(&[closed], true), SessionUnread::Clear);
    }

    #[test]
    fn new_room_sound_matches_notify_new_room() {
        assert!(should_play_new_room(false, None, "general", false, true));
        assert!(!should_play_new_room(
            false,
            Some("general"),
            "general",
            false,
            true
        ));
        assert!(!should_play_new_room(false, None, "general", true, true));
        assert!(!should_play_new_room(true, None, "general", false, true));
        assert!(!should_play_new_room(false, None, "general", false, false));
    }

    #[test]
    fn room_preference_calls_match_save_notification_settings() {
        assert_eq!(
            notification_call("desktopNotifications", "mentions").unwrap(),
            (
                "saveNotificationSettings",
                NotificationCall::Settings("mentions".into())
            )
        );
        assert_eq!(
            notification_call("audioNotifications", "all").unwrap().0,
            "saveNotificationSettings"
        );
        assert!(notification_call("desktopNotifications", "nope").is_none());
        assert_eq!(
            notification_call("disableNotifications", "1").unwrap().1,
            NotificationCall::Settings("1".into())
        );
        assert!(notification_call("hideUnreadStatus", "yes").is_none());
        assert_eq!(
            notification_call("desktopNotificationDuration", "3").unwrap(),
            (
                "saveDesktopNotificationDuration",
                NotificationCall::Duration(3)
            )
        );
        assert_eq!(
            notification_call("audioNotificationValue", "0").unwrap(),
            (
                "saveAudioNotificationValue",
                NotificationCall::Audio(json!(0))
            )
        );
        assert_eq!(
            notification_call("audioNotificationValue", "chime")
                .unwrap()
                .1,
            NotificationCall::Audio(json!("chime"))
        );
        assert_eq!(
            notification_call("audioNotificationValue", "morning")
                .unwrap()
                .1,
            NotificationCall::Audio(json!("morning"))
        );
        assert_eq!(message_sound(Some("morning"), "chime"), Some("morning"));
        assert_eq!(message_sound(Some("0"), "door"), Some("door"));
        assert!(notification_call("notAField", "1").is_none());
    }

    fn unread(
        rid: &str,
        open: bool,
        alert: bool,
        unread: i32,
        hide: bool,
        mode: &str,
    ) -> UnreadRoom {
        UnreadRoom {
            rid: rid.into(),
            open,
            alert,
            unread,
            hide_unread: hide,
            unread_alert: mode.into(),
        }
    }

    #[test]
    fn mark_all_reads_every_open_unread_when_the_badge_is_showing() {
        let rooms = vec![
            unread("visible", true, false, 2, false, ""),
            unread("hidden-badge", true, true, 4, true, ""),
            unread("closed", false, true, 9, false, ""),
            unread("quiet", true, false, 0, false, ""),
        ];
        assert_eq!(
            mark_all_read_rids(&rooms, true),
            vec!["visible".to_string(), "hidden-badge".to_string()]
        );
    }

    #[test]
    fn mark_all_does_nothing_when_session_unread_is_blank() {
        let only_hidden = vec![unread("secret", true, true, 3, true, "")];
        assert!(mark_all_read_rids(&only_hidden, true).is_empty());
        let nothing = vec![unread("dotless", true, true, 0, false, "nothing")];
        assert!(mark_all_read_rids(&nothing, true).is_empty());
        let pref_off = vec![unread("quiet-alert", true, true, 0, false, "")];
        assert!(mark_all_read_rids(&pref_off, false).is_empty());
        let dot = vec![unread("alert-only", true, true, 0, false, "")];
        assert_eq!(
            mark_all_read_rids(&dot, true),
            vec!["alert-only".to_string()]
        );
    }
}
