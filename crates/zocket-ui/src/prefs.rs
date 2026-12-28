//! My Account > Preferences, in the order of 0.74.3
//! `packages/rocketchat-ui-account/client/accountPreferences.html`.

use serde_json::{json, Map, Value};

use crate::i18n::t;
use crate::{PrefOption, PrefRow};

/// Every `packages/rocketchat-i18n` language shipped with Rocket.Chat 0.74.3.
/// The name is the native name from tap-i18n `language_names.js`.
pub use crate::i18n_catalog::LANGUAGE_NAMES as LANGUAGES;

enum Kind {
    Section,
    Radio(&'static [(&'static str, &'static str)]),
    Select(&'static [(&'static str, &'static str)]),
    /// `newRoomNotification`: None, Door (Default), then `CustomSounds.getList`.
    RoomSound,
    /// `newMessageNotification`: None, Chime (Default), then the same list.
    MessageSound,
    Number,
    Textarea,
    DontAsk,
    Button(&'static str),
}

const TRUE_FALSE: &[(&str, &str)] = &[("true", "True"), ("false", "False")];
const ON_OFF: &[(&str, &str)] = &[("true", "On"), ("false", "Off")];
const NOTIFY_MODE: &[(&str, &str)] = &[
    ("app", "Zocket.Chat通知（右下）"),
    ("windows", "Windows通知"),
    ("off", "オフ"),
];
const NOTIFY: &[(&str, &str)] = &[
    ("default", "Default"),
    ("all", "All_messages"),
    ("mentions", "Mentions"),
    ("nothing", "Nothing"),
];
const EMAIL: &[(&str, &str)] = &[
    ("default", "Default"),
    ("nothing", "Email_Notification_Mode_Disabled"),
    ("mentions", "Email_Notification_Mode_All"),
];
const CLOCK: &[(&str, &str)] = &[("0", "Default"), ("1", "12_Hour"), ("2", "24_Hour")];
const VIEW: &[(&str, &str)] = &[("0", "Normal"), ("1", "Cozy"), ("2", "Compact")];
const ENTER: &[(&str, &str)] = &[
    ("normal", "Enter_Normal"),
    ("alternative", "Enter_Alternative"),
    ("desktop", "Only_On_Desktop"),
];

/// (preference key, i18n label, kind, description key)
const FORM: &[(&str, &str, Kind, &str)] = &[
    ("", "Localization", Kind::Section, ""),
    ("language", "Language", Kind::Select(&[]), ""),
    ("", "表示（Zocket.Chat）", Kind::Section, ""),
    (
        "zocketFont",
        "フォント",
        Kind::Button("フォント設定…"),
        "アプリ全体のフォントと基本サイズ。日本語は自動フォールバックします。",
    ),
    ("", "Global", Kind::Section, ""),
    (
        "dontAskAgainList",
        "Dont_ask_me_again_list",
        Kind::DontAsk,
        "",
    ),
    ("", "User_Presence", Kind::Section, ""),
    (
        "enableAutoAway",
        "Enable_Auto_Away",
        Kind::Radio(TRUE_FALSE),
        "",
    ),
    (
        "idleTimeLimit",
        "Idle_Time_Limit",
        Kind::Number,
        "Idle_Time_Limit_Description",
    ),
    ("", "Notifications", Kind::Section, ""),
    (
        "desktopNotificationsTest",
        "Desktop_Notifications",
        Kind::Button("Test_Desktop_Notifications"),
        "Desktop_Notifications_Enabled",
    ),
    ("zocketNotifyMode", "デスクトップ通知（Zocket.Chat）", Kind::Select(NOTIFY_MODE), ""),
    ("zocketToastContent", "通知にメッセージ内容を表示", Kind::Radio(ON_OFF), ""),
    (
        "desktopNotificationDuration",
        "Notification_Duration",
        Kind::Number,
        "",
    ),
    (
        "desktopNotifications",
        "Notification_Desktop_Default_For",
        Kind::Select(NOTIFY),
        "",
    ),
    (
        "mobileNotifications",
        "Notification_Mobile_Default_For",
        Kind::Select(NOTIFY),
        "",
    ),
    (
        "emailNotificationMode",
        "Email_Notification_Mode",
        Kind::Select(EMAIL),
        "You_need_to_verifiy_your_email_address_to_get_notications",
    ),
    ("", "Messages", Kind::Section, ""),
    (
        "unreadAlert",
        "Unread_Tray_Icon_Alert",
        Kind::Radio(ON_OFF),
        "",
    ),
    ("clockMode", "Message_TimeFormat", Kind::Select(CLOCK), ""),
    ("useEmojis", "Use_Emojis", Kind::Radio(TRUE_FALSE), ""),
    (
        "convertAsciiEmoji",
        "Convert_Ascii_Emojis",
        Kind::Radio(TRUE_FALSE),
        "",
    ),
    (
        "autoImageLoad",
        "Auto_Load_Images",
        Kind::Radio(TRUE_FALSE),
        "",
    ),
    (
        "saveMobileBandwidth",
        "Save_Mobile_Bandwidth",
        Kind::Radio(TRUE_FALSE),
        "",
    ),
    (
        "collapseMediaByDefault",
        "Collapse_Embedded_Media_By_Default",
        Kind::Radio(TRUE_FALSE),
        "",
    ),
    (
        "hideUsernames",
        "Hide_usernames",
        Kind::Radio(TRUE_FALSE),
        "",
    ),
    ("hideRoles", "Hide_roles", Kind::Radio(TRUE_FALSE), ""),
    ("hideFlexTab", "Hide_flextab", Kind::Radio(TRUE_FALSE), ""),
    ("hideAvatars", "Hide_Avatars", Kind::Radio(TRUE_FALSE), ""),
    (
        "messageViewMode",
        "View_mode",
        Kind::Select(VIEW),
        "Message_view_mode_info",
    ),
    (
        "sendOnEnter",
        "Enter_Behaviour",
        Kind::Select(ENTER),
        "Enter_Behaviour_Description",
    ),
    ("", "Sidebar", Kind::Section, ""),
    (
        "roomCounterSidebar",
        "Show_room_counter_on_sidebar",
        Kind::Radio(TRUE_FALSE),
        "",
    ),
    ("", "Highlights", Kind::Section, ""),
    (
        "highlights",
        "Highlights_List",
        Kind::Textarea,
        "Highlights_How_To",
    ),
    ("", "Sound", Kind::Section, ""),
    (
        "newRoomNotification",
        "New_Room_Notification",
        Kind::RoomSound,
        "",
    ),
    (
        "newMessageNotification",
        "New_Message_Notification",
        Kind::MessageSound,
        "",
    ),
    (
        "muteFocusedConversations",
        "Mute_Focused_Conversations",
        Kind::Radio(TRUE_FALSE),
        "",
    ),
    (
        "notificationsSoundVolume",
        "Notifications_Sound_Volume",
        Kind::Number,
        "",
    ),
    ("", "My Data", Kind::Section, ""),
    ("downloadMyData", "", Kind::Button("Download_My_Data"), ""),
    ("exportMyData", "", Kind::Button("Export_My_Data"), ""),
];

pub fn value(prefs: &Map<String, Value>, key: &str) -> String {
    match prefs.get(key) {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Bool(flag)) => flag.to_string(),
        Some(Value::Number(number)) => number.to_string(),
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(|item| item.as_str())
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

fn default_value(key: &str) -> &'static str {
    match key {
        "enableAutoAway" | "useEmojis" | "convertAsciiEmoji" | "autoImageLoad"
        | "saveMobileBandwidth" | "unreadAlert"
        | "muteFocusedConversations" | "zocketToastContent" => "true",
        "zocketNotifyMode" => "app",
        "collapseMediaByDefault" | "hideUsernames" | "hideRoles" | "hideFlexTab"
        | "hideAvatars" | "roomCounterSidebar" => "false",
        "idleTimeLimit" => "300",
        "desktopNotificationDuration" => "0",
        "notificationsSoundVolume" => "100",
        "clockMode" | "messageViewMode" => "0",
        "sendOnEnter" => "normal",
        "desktopNotifications" | "mobileNotifications" | "emailNotificationMode" => "default",
        _ => "",
    }
}

fn label_for(lang: &str, options: &[(&str, &str)], current: &str) -> String {
    options
        .iter()
        .find(|(value, _)| *value == current)
        .map(|(_, key)| t(lang, key))
        .unwrap_or_else(|| {
            options
                .first()
                .map(|(_, key)| t(lang, key))
                .unwrap_or_default()
        })
}

pub fn options(
    key: &str,
    lang: &str,
    assets: &[zocket_protocol::AudioAsset],
) -> Vec<(String, String)> {
    if key == "language" {
        return LANGUAGES
            .iter()
            .map(|(code, name)| (code.to_string(), name.to_string()))
            .collect();
    }
    if key == "newRoomNotification" || key == "newMessageNotification" {
        return sound_pairs(key == "newRoomNotification", lang, assets);
    }
    FORM.iter()
        .find(|row| row.0 == key)
        .map(|row| match &row.2 {
            Kind::Select(list) | Kind::Radio(list) => list
                .iter()
                .map(|(value, label)| (value.to_string(), t(lang, label)))
                .collect(),
            _ => Vec::new(),
        })
        .unwrap_or_default()
}

fn sound_pairs(
    new_room: bool,
    lang: &str,
    assets: &[zocket_protocol::AudioAsset],
) -> Vec<(String, String)> {
    zocket_protocol::account_sounds(new_room, assets)
        .into_iter()
        .map(|slot| match slot {
            zocket_protocol::ListedSound::None => ("none".into(), t(lang, "None")),
            zocket_protocol::ListedSound::Door => {
                ("door".into(), format!("Door ({})", t(lang, "Default")))
            }
            zocket_protocol::ListedSound::Chime => {
                ("chime".into(), format!("Chime ({})", t(lang, "Default")))
            }
            zocket_protocol::ListedSound::AccountDefault => ("0".into(), t(lang, "Default")),
            zocket_protocol::ListedSound::Asset { id, name } => (id, name),
        })
        .collect()
}

pub fn rows(
    prefs: &Map<String, Value>,
    lang: &str,
    download_enabled: bool,
    dont_ask_selected: &str,
    desktop_permission: &str,
    assets: &[zocket_protocol::AudioAsset],
) -> Vec<PrefRow> {
    let mut out = Vec::new();
    let mut first = true;
    // `accountPreferences.js` hides `#convertAsciiEmoji` while `useEmojis` is off.
    let emojis_on = flag(prefs, "useEmojis", true);
    for (key, label, kind, description) in FORM {
        if *key == "convertAsciiEmoji" && !emojis_on {
            continue;
        }
        // `userDataDownloadEnabled` is `UserData_EnableDownload !== false`.
        if !download_enabled
            && (*key == "downloadMyData" || *key == "exportMyData" || *label == "My Data")
        {
            continue;
        }
        // Missing keys show the 0.74.3 `Accounts_Default_User_Preferences_*`
        // default, like the official form, instead of a blank control.
        let current = {
            let shown = value(prefs, key);
            if shown.is_empty() {
                default_value(key).to_string()
            } else {
                shown
            }
        };
        let mut row = PrefRow {
            kind: "".into(),
            key: (*key).into(),
            label: if label.is_empty() {
                "".into()
            } else {
                t(lang, label).into()
            },
            value: current.clone().into(),
            placeholder: "".into(),
            description: if description.is_empty() {
                "".into()
            } else {
                t(lang, description).into()
            },
            options: Default::default(),
        };
        match kind {
            Kind::Section => {
                row.kind = "section".into();
                row.key = if first { "first".into() } else { "".into() };
                first = false;
            }
            Kind::Radio(list) => {
                row.kind = "radio".into();
                let opts: Vec<PrefOption> = list
                    .iter()
                    .map(|(value, label)| PrefOption {
                        value: (*value).into(),
                        label: t(lang, label).into(),
                    })
                    .collect();
                row.options = std::rc::Rc::new(slint::VecModel::from(opts)).into();
            }
            Kind::Select(list) => {
                row.kind = "select".into();
                row.placeholder = if *key == "language" {
                    LANGUAGES
                        .iter()
                        .find(|(code, _)| *code == current)
                        .map(|(_, name)| name.to_string())
                        .unwrap_or_else(|| t(lang, "Default"))
                        .into()
                } else {
                    label_for(lang, list, &current).into()
                };
            }
            Kind::RoomSound | Kind::MessageSound => {
                row.kind = "select".into();
                let pairs = sound_pairs(matches!(kind, Kind::RoomSound), lang, assets);
                row.placeholder = sound_placeholder(&pairs, &current).into();
            }
            Kind::Number => row.kind = "number".into(),
            Kind::Textarea => row.kind = "textarea".into(),
            Kind::DontAsk => {
                row.kind = "dont-ask".into();
                let entries = dont_ask_list(prefs.get(*key));
                let opts: Vec<PrefOption> = entries
                    .iter()
                    .map(|entry| PrefOption {
                        value: entry.action.clone().into(),
                        label: if entry.label.is_empty() {
                            entry.action.clone().into()
                        } else {
                            entry.label.clone().into()
                        },
                    })
                    .collect();
                row.options = std::rc::Rc::new(slint::VecModel::from(opts)).into();
                row.value = dont_ask_selected.into();
            }
            Kind::Button(text) => {
                row.kind = "button".into();
                row.placeholder = t(lang, text).into();
                row.description = "".into();
            }
        }
        if *key == "desktopNotificationsTest" {
            let control = zocket_protocol::desktop_notification_control(
                zocket_protocol::desktop_permission(desktop_permission),
            );
            row.description = t(lang, control.status_key).into();
            if let Some(button) = control.button_key {
                row.kind = "button".into();
                row.placeholder = t(lang, button).into();
            } else {
                row.kind = "status".into();
                row.placeholder = "".into();
            }
        }
        out.push(row);
    }
    out
}

fn sound_placeholder(pairs: &[(String, String)], current: &str) -> String {
    if current.is_empty() {
        return pairs
            .first()
            .map(|(_, label)| label.clone())
            .unwrap_or_default();
    }
    pairs
        .iter()
        .find(|(value, _)| value == current)
        .map(|(_, label)| label.clone())
        .unwrap_or_else(|| current.to_string())
}

/// Rendering flags for the saved preferences this client applies.
///
/// Missing booleans follow `Accounts_Default_User_Preferences_*` in 0.74.3:
/// ASCII conversion and auto-load images default on; hide usernames, hide
/// avatars, and collapse media default off. `clockMode` `0` is the server
/// `Message_TimeFormat` (localized `LT`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RenderFlags {
    pub hide_usernames: bool,
    pub hide_avatars: bool,
    pub convert_ascii: bool,
    pub auto_image_load: bool,
    pub collapse_media: bool,
    /// `useEmojis`. Missing follows the server default, which is on.
    /// Off skips `emojiParser` (no images, no ASCII conversion).
    pub use_emojis: bool,
    /// `saveMobileBandwidth`. Default on. Only a phone applies it.
    pub save_mobile: bool,
    /// `0` default, `1` 12-hour, `2` 24-hour.
    pub clock_mode: i64,
    /// `messageViewMode`: `0` normal, `1` cozy, `2` compact.
    pub message_view_mode: i64,
}

fn flag(prefs: &Map<String, Value>, key: &str, default: bool) -> bool {
    match prefs.get(key) {
        Some(Value::Bool(value)) => *value,
        Some(Value::String(text)) if text == "true" || text == "false" => text == "true",
        _ => default,
    }
}

fn clock_number(prefs: &Map<String, Value>) -> i64 {
    match prefs.get("clockMode") {
        Some(Value::Number(number)) => number.as_i64().unwrap_or(0),
        Some(Value::String(text)) => text.trim().parse().unwrap_or(0),
        _ => 0,
    }
}

/// `room.js` `messageViewMode`: `['', 'cozy', 'compact'][viewMode]`, else normal.
pub fn message_view_mode(prefs: &Map<String, Value>) -> i64 {
    let mode = match prefs.get("messageViewMode") {
        Some(Value::Number(number)) => number.as_i64().unwrap_or(0),
        Some(Value::String(text)) => text.trim().parse().unwrap_or(0),
        _ => 0,
    };
    if (0..=2).contains(&mode) {
        mode
    } else {
        0
    }
}

/// Horizontal inset of `.message` (`padding-left` + avatar + gap + `padding-right`).
/// Normal is 24+36+10+50. Cozy keeps the 70px left and uses 20px on the right.
/// Compact is 10+20+7+15.
pub fn message_inset(mode: i64) -> f32 {
    match mode {
        1 => 90.0,
        2 => 52.0,
        _ => 120.0,
    }
}

/// `enableAutoAway` defaults on. `idleTimeLimit` is seconds; `0` and a missing
/// value use 300 (`startup.js` `|| 300`). The timer wants milliseconds.
/// `None` means the timer is not running.
pub fn auto_away_ms(prefs: &Map<String, Value>) -> Option<u64> {
    if !flag(prefs, "enableAutoAway", true) {
        return None;
    }
    let seconds = match prefs.get("idleTimeLimit") {
        Some(Value::Number(number)) => number.as_i64().unwrap_or(0),
        Some(Value::String(text)) => text.trim().parse().unwrap_or(0),
        _ => 0,
    };
    let seconds = if seconds > 0 { seconds as u64 } else { 300 };
    Some(seconds.saturating_mul(1000))
}

/// Saved highlight words. Blank entries are dropped, matching `s.isBlank`.
pub fn highlight_words(prefs: &Map<String, Value>) -> Vec<String> {
    match prefs.get("highlights") {
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(|item| item.as_str())
            .map(str::trim)
            .filter(|word| !word.is_empty())
            .map(str::to_string)
            .collect(),
        Some(Value::String(text)) => text
            .split([',', '\n'])
            .map(str::trim)
            .filter(|word| !word.is_empty())
            .map(str::to_string)
            .collect(),
        _ => Vec::new(),
    }
}

/// `UserData_EnableDownload !== false`. A missing public setting stays on.
pub fn data_download_enabled(value: Option<&Value>) -> bool {
    value.and_then(|item| item.as_bool()).unwrap_or(true)
}

/// Copy for the success modal `accountPreferences.js` `downloadMyData` opens.
/// `None` when the method returned nothing. The text key is empty when the
/// client opens the title alone.
pub fn download_dialog(result: &Value) -> Option<(&'static str, &'static str)> {
    if !result.is_object() {
        return None;
    }
    if result.get("requested").and_then(|value| value.as_bool()) == Some(true) {
        return Some((
            "UserDataDownload_Requested",
            "UserDataDownload_Requested_Text",
        ));
    }
    if let Some(operation) = result.get("exportOperation") {
        if operation.get("status").and_then(|value| value.as_str()) == Some("completed") {
            return Some((
                "UserDataDownload_Requested",
                "UserDataDownload_CompletedRequestExisted_Text",
            ));
        }
        return Some((
            "UserDataDownload_Requested",
            "UserDataDownload_RequestExisted_Text",
        ));
    }
    Some(("UserDataDownload_Requested", ""))
}

pub fn render_flags(prefs: &Map<String, Value>) -> RenderFlags {
    RenderFlags {
        hide_usernames: flag(prefs, "hideUsernames", false),
        hide_avatars: flag(prefs, "hideAvatars", false),
        convert_ascii: flag(prefs, "convertAsciiEmoji", true),
        auto_image_load: flag(prefs, "autoImageLoad", true),
        collapse_media: flag(prefs, "collapseMediaByDefault", false),
        use_emojis: flag(prefs, "useEmojis", true),
        save_mobile: flag(prefs, "saveMobileBandwidth", true),
        clock_mode: clock_number(prefs),
        message_view_mode: message_view_mode(prefs),
    }
}

/// One `dontAskAgainList` entry: `{ action, label }`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DontAsk {
    pub action: String,
    pub label: String,
}

pub fn dont_ask_list(value: Option<&Value>) -> Vec<DontAsk> {
    let Some(Value::Array(items)) = value else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            let action = item.get("action").and_then(|value| value.as_str())?;
            if action.is_empty() {
                return None;
            }
            let label = item
                .get("label")
                .and_then(|value| value.as_str())
                .unwrap_or("")
                .to_string();
            Some(DontAsk {
                action: action.to_string(),
                label,
            })
        })
        .collect()
}

pub fn dont_ask_value(list: &[DontAsk]) -> Value {
    Value::Array(
        list.iter()
            .map(|entry| json!({"action": entry.action, "label": entry.label}))
            .collect(),
    )
}

/// `modal.js` skips the dialog when the list already has this `action`.
pub fn dont_ask_skipped(list: &[DontAsk], action: &str) -> bool {
    list.iter().any(|entry| entry.action == action)
}

/// `js-dont-ask-remove` calls `HTMLSelectElement.remove(index)`.
/// Nothing selected yields index `-1`, and that removes nothing.
pub fn remove_dont_ask(list: &[DontAsk], selected: &str) -> Vec<DontAsk> {
    if selected.is_empty() {
        return list.to_vec();
    }
    let Some(index) = list.iter().position(|entry| entry.action == selected) else {
        return list.to_vec();
    };
    let mut next = list.to_vec();
    next.remove(index);
    next
}

/// Confirm with the checkbox checked appends `{ action, label }`.
pub fn push_dont_ask(list: &[DontAsk], action: &str, label: &str) -> Vec<DontAsk> {
    let mut next = list.to_vec();
    next.push(DontAsk {
        action: action.to_string(),
        label: label.to_string(),
    });
    next
}

/// The value `saveUserPreferences` expects for a key edited as text.
pub fn typed(key: &str, raw: &str) -> Value {
    match key {
        "idleTimeLimit"
        | "desktopNotificationDuration"
        | "notificationsSoundVolume"
        | "clockMode"
        | "messageViewMode" => raw
            .trim()
            .parse::<i64>()
            .map(Value::from)
            .unwrap_or(Value::Null),
        "highlights" => Value::Array(
            raw.split(['\n', ','])
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|s| Value::String(s.into()))
                .collect(),
        ),
        _ if raw == "true" || raw == "false" => Value::Bool(raw == "true"),
        _ => Value::String(raw.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::{
        auto_away_ms, data_download_enabled, dont_ask_list, dont_ask_skipped, dont_ask_value,
        highlight_words, message_inset, options, push_dont_ask, remove_dont_ask, render_flags,
        rows, typed,
    };
    use serde_json::json;
    use slint::Model;

    #[test]
    fn missing_preferences_show_official_defaults() {
        let prefs = json!({});
        let rows = rows(prefs.as_object().unwrap(), "ja", true, "", "granted", &[]);
        let get = |key: &str| rows.iter().find(|row| row.key == key).unwrap().value.to_string();
        assert_eq!(get("enableAutoAway"), "true");
        assert_eq!(get("idleTimeLimit"), "300");
        assert_eq!(get("useEmojis"), "true");
        assert_eq!(get("hideRoles"), "false");
    }

    #[test]
    fn form_follows_the_0743_template() {
        let prefs = json!({"language": "ja", "enableAutoAway": true, "idleTimeLimit": 300});
        let rows = rows(prefs.as_object().unwrap(), "ja", true, "", "default", &[]);
        let sections: Vec<String> = rows
            .iter()
            .filter(|row| row.kind == "section")
            .map(|row| row.label.to_string())
            .collect();
        assert_eq!(sections[0], "ローカライズ");
        assert_eq!(sections.len(), 10);
        let language = rows.iter().find(|row| row.key == "language").unwrap();
        assert_eq!(language.placeholder, "日本語");
        let choices = options("language", "en", &[]);
        assert!(choices.len() > 50);
        assert!(choices
            .iter()
            .any(|(code, name)| code == "de" && name == "Deutsch"));
        assert!(choices
            .iter()
            .any(|(code, name)| code == "pt-BR" && name == "Português do Brasil"));
        let idle = rows.iter().find(|row| row.key == "idleTimeLimit").unwrap();
        assert_eq!(idle.value, "300");
    }

    #[test]
    fn edited_values_keep_their_types() {
        assert_eq!(typed("idleTimeLimit", "120"), json!(120));
        assert_eq!(typed("enableAutoAway", "false"), json!(false));
        assert_eq!(typed("highlights", "a, b\nc"), json!(["a", "b", "c"]));
        assert_eq!(typed("sendOnEnter", "desktop"), json!("desktop"));
    }

    #[test]
    fn saved_message_preferences_use_the_0743_defaults() {
        let empty = json!({});
        let flags = render_flags(empty.as_object().unwrap());
        assert!(!flags.hide_usernames);
        assert!(!flags.hide_avatars);
        assert!(flags.convert_ascii);
        assert!(flags.use_emojis);
        assert!(flags.save_mobile);
        assert!(flags.auto_image_load);
        assert!(!flags.collapse_media);
        assert_eq!(flags.clock_mode, 0);
        assert_eq!(flags.message_view_mode, 0);
        assert_eq!(auto_away_ms(empty.as_object().unwrap()), Some(300_000));
        assert!(highlight_words(empty.as_object().unwrap()).is_empty());
        assert!(data_download_enabled(None));
        assert!(!data_download_enabled(Some(&json!(false))));

        let saved = json!({
            "hideUsernames": true,
            "hideAvatars": true,
            "convertAsciiEmoji": false,
            "autoImageLoad": false,
            "useEmojis": false,
            "saveMobileBandwidth": false,
            "collapseMediaByDefault": true,
            "clockMode": 2,
            "messageViewMode": 2,
            "enableAutoAway": false,
            "idleTimeLimit": 90,
            "highlights": ["Rocket", "  ", "会議"]
        });
        let flags = render_flags(saved.as_object().unwrap());
        assert!(flags.hide_usernames);
        assert!(flags.hide_avatars);
        assert!(!flags.convert_ascii);
        assert!(!flags.use_emojis);
        assert!(!flags.save_mobile);
        assert!(!flags.auto_image_load);
        assert!(flags.collapse_media);
        assert_eq!(flags.clock_mode, 2);
        assert_eq!(flags.message_view_mode, 2);
        assert_eq!(auto_away_ms(saved.as_object().unwrap()), None);
        assert_eq!(
            highlight_words(saved.as_object().unwrap()),
            vec!["Rocket".to_string(), "会議".to_string()]
        );
        assert_eq!(message_inset(0), 120.0);
        assert_eq!(message_inset(1), 90.0);
        assert_eq!(message_inset(2), 52.0);

        let text = json!({
            "hideUsernames": "true",
            "convertAsciiEmoji": "false",
            "clockMode": "1"
        });
        let flags = render_flags(text.as_object().unwrap());
        assert!(flags.hide_usernames);
        assert!(!flags.convert_ascii);
        assert_eq!(flags.clock_mode, 1);
    }

    #[test]
    fn idle_limit_uses_300_when_the_field_is_blank_or_zero() {
        let zero = json!({"enableAutoAway": true, "idleTimeLimit": 0});
        assert_eq!(auto_away_ms(zero.as_object().unwrap()), Some(300_000));
        let saved = json!({"idleTimeLimit": 90});
        assert_eq!(auto_away_ms(saved.as_object().unwrap()), Some(90_000));
    }

    #[test]
    fn data_download_modal_follows_the_method_result() {
        use super::download_dialog;
        assert_eq!(download_dialog(&json!(null)), None);
        assert_eq!(
            download_dialog(&json!({"requested": true, "exportOperation": {"status": "pending"}})),
            Some((
                "UserDataDownload_Requested",
                "UserDataDownload_Requested_Text"
            ))
        );
        assert_eq!(
            download_dialog(
                &json!({"requested": false, "exportOperation": {"status": "completed"}})
            ),
            Some((
                "UserDataDownload_Requested",
                "UserDataDownload_CompletedRequestExisted_Text"
            ))
        );
        assert_eq!(
            download_dialog(&json!({"requested": false, "exportOperation": {"status": "pending"}})),
            Some((
                "UserDataDownload_Requested",
                "UserDataDownload_RequestExisted_Text"
            ))
        );
        assert_eq!(
            download_dialog(&json!({})),
            Some(("UserDataDownload_Requested", ""))
        );
    }

    #[test]
    fn my_data_buttons_hide_when_the_setting_is_off() {
        let prefs = json!({});
        let hidden = rows(prefs.as_object().unwrap(), "en", false, "", "default", &[]);
        assert!(hidden
            .iter()
            .all(|row| row.key != "downloadMyData" && row.key != "exportMyData"));
        assert!(hidden.iter().all(|row| row.label != "My Data"));
        let shown = rows(prefs.as_object().unwrap(), "en", true, "", "default", &[]);
        assert!(shown.iter().any(|row| row.key == "downloadMyData"));
        assert!(shown.iter().any(|row| row.key == "exportMyData"));
    }

    #[test]
    fn use_emojis_hides_the_ascii_row() {
        let on = json!({});
        let shown = rows(on.as_object().unwrap(), "en", true, "", "default", &[]);
        assert!(shown.iter().any(|row| row.key == "convertAsciiEmoji"));
        let off = json!({"useEmojis": false});
        let hidden = rows(off.as_object().unwrap(), "en", true, "", "default", &[]);
        assert!(hidden.iter().all(|row| row.key != "convertAsciiEmoji"));
        assert!(hidden.iter().any(|row| row.key == "useEmojis"));
    }

    #[test]
    fn dont_ask_list_selects_removes_and_appends_hide_room() {
        let stored = json!([
            {"action": "hideRoom", "label": "Hide Room"},
            {"action": "other", "label": "Other"}
        ]);
        let list = dont_ask_list(Some(&stored));
        assert!(dont_ask_skipped(&list, "hideRoom"));
        assert!(!dont_ask_skipped(&list, "leaveRoom"));
        assert_eq!(remove_dont_ask(&list, ""), list);
        assert_eq!(remove_dont_ask(&list, "missing"), list);
        let removed = remove_dont_ask(&list, "hideRoom");
        assert_eq!(removed.len(), 1);
        assert_eq!(removed[0].action, "other");
        assert!(!dont_ask_skipped(&removed, "hideRoom"));
        let added = push_dont_ask(&removed, "hideRoom", "Hide Room");
        assert_eq!(
            dont_ask_value(&added),
            json!([
                {"action": "other", "label": "Other"},
                {"action": "hideRoom", "label": "Hide Room"}
            ])
        );

        let prefs = json!({"dontAskAgainList": stored});
        let rows = rows(
            prefs.as_object().unwrap(),
            "en",
            true,
            "hideRoom",
            "default",
            &[],
        );
        let row = rows
            .iter()
            .find(|row| row.key == "dontAskAgainList")
            .unwrap();
        assert_eq!(row.kind, "dont-ask");
        assert_eq!(row.value, "hideRoom");
        assert_eq!(row.options.row_count(), 2);
        assert_eq!(row.options.row_data(0).unwrap().label, "Hide Room");
        assert_eq!(row.options.row_data(0).unwrap().value, "hideRoom");
    }

    #[test]
    fn desktop_notification_row_follows_the_permission() {
        let prefs = json!({});
        let ask = rows(prefs.as_object().unwrap(), "en", true, "", "default", &[]);
        let row = ask
            .iter()
            .find(|row| row.key == "desktopNotificationsTest")
            .unwrap();
        assert_eq!(row.kind, "button");
        assert_eq!(row.placeholder, "Enable Desktop Notifications");
        assert_eq!(row.description, "Desktop Notifications are Not Enabled");

        let granted = rows(prefs.as_object().unwrap(), "en", true, "", "granted", &[]);
        let row = granted
            .iter()
            .find(|row| row.key == "desktopNotificationsTest")
            .unwrap();
        assert_eq!(row.placeholder, "Test Desktop Notifications");
        assert_eq!(row.description, "Desktop Notifications are Enabled");

        let denied = rows(prefs.as_object().unwrap(), "ja", true, "", "denied", &[]);
        let row = denied
            .iter()
            .find(|row| row.key == "desktopNotificationsTest")
            .unwrap();
        assert_eq!(row.kind, "status");
        assert_eq!(row.placeholder, "");
        assert!(row.description.starts_with("デスクトップ通知が無効"));
    }

    #[test]
    fn sound_selects_list_door_chime_and_custom_assets() {
        let assets = zocket_protocol::merge_audio_assets(&[json!({
            "_id": "morning",
            "name": "Morning",
            "extension": "mp3"
        })]);
        let room = options("newRoomNotification", "en", &assets);
        assert_eq!(room[0], ("none".into(), "None".into()));
        assert_eq!(room[1], ("door".into(), "Door (Default)".into()));
        assert!(room.iter().any(|(id, name)| id == "beep" && name == "Beep"));
        assert!(room
            .iter()
            .any(|(id, name)| id == "morning" && name == "Morning"));
        assert!(room.iter().all(|(id, _)| id != "chime"));

        let message = options("newMessageNotification", "ja", &assets);
        assert_eq!(message[1].0, "chime");
        assert_eq!(message[1].1, "Chime (デフォルト)");
        assert!(message.iter().any(|(id, _)| id == "morning"));

        let prefs = json!({"newRoomNotification": "morning", "newMessageNotification": "none"});
        let rows = rows(
            prefs.as_object().unwrap(),
            "en",
            true,
            "",
            "default",
            &assets,
        );
        let room_row = rows
            .iter()
            .find(|row| row.key == "newRoomNotification")
            .unwrap();
        assert_eq!(room_row.placeholder, "Morning");
        let message_row = rows
            .iter()
            .find(|row| row.key == "newMessageNotification")
            .unwrap();
        assert_eq!(message_row.placeholder, "None");
    }
}
