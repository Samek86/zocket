//! Auto-translate (`rocketchat-autotranslate` at 0.74.3).
//!
//! The flex tab and the message menu appear when `AutoTranslate_Enabled` is
//! on and the user has `auto-translate`. The menu calls
//! `autoTranslate.translateMessage` when this language has no translation yet,
//! and otherwise flips the local `autoTranslateShowInverse` flag. The room
//! switch calls `autoTranslate.saveSettings`. The language list is
//! `autoTranslate.getSupportedLanguages`.

use serde_json::{json, Map, Value};

/// One row of `autoTranslate.getSupportedLanguages`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SupportedLanguage {
    pub code: String,
    pub name: String,
}

/// What the Toggle original/translated row does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Toggle {
    /// No `translations[language]` yet. Remember the id and call the method.
    Fetch { language: String },
    /// `autoTranslateShowInverse` was set. Unset it.
    ClearInverse,
    /// The translation is cached and inverse was unset. Set it.
    SetInverse,
}

/// `streamMessage` autotranslate callback.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamTranslate {
    Ignore,
    /// Room auto-translate is on and this language is still missing.
    MarkFetching,
    /// Drop the fetching flag. `set_inverse` is the wait-list branch, used
    /// when the room switch is off.
    ClearFetching {
        set_inverse: bool,
    },
}

/// Menu row: someone else's message, and only while the feature is allowed.
pub fn show_translate_action(enabled: bool, permitted: bool, own: bool) -> bool {
    enabled && permitted && !own
}

/// Flex tab: same gate, without the per-message author check.
pub fn show_translate_tab(enabled: bool, permitted: bool) -> bool {
    enabled && permitted
}

/// `AutoTranslate.getLanguage`. A regional tag that the language list does
/// not contain is cut to its first two characters (`en-US` → `en`).
pub fn target_language(
    preference: &str,
    user_language: &str,
    supported: &[SupportedLanguage],
) -> String {
    let language = if preference.is_empty() {
        user_language
    } else {
        preference
    };
    if language.contains('-') && !supported.iter().any(|item| item.code == language) {
        language.chars().take(2).collect()
    } else {
        language.to_string()
    }
}

/// The flex tab's selected option: the stored tag, or its two-letter prefix
/// when that prefix is in the list. Empty when neither is.
pub fn selected_language(preference: &str, supported: &[SupportedLanguage]) -> String {
    if preference.is_empty() {
        return String::new();
    }
    if supported.iter().any(|item| item.code == preference) {
        return preference.to_string();
    }
    if let Some((prefix, _)) = preference.split_once('-') {
        if supported.iter().any(|item| item.code == prefix) {
            return prefix.to_string();
        }
    }
    String::new()
}

pub fn language_name(code: &str, supported: &[SupportedLanguage]) -> String {
    let resolved = selected_language(code, supported);
    supported
        .iter()
        .find(|item| item.code == resolved)
        .map(|item| item.name.clone())
        .unwrap_or_default()
}

pub fn parse_languages(value: &Value) -> Vec<SupportedLanguage> {
    let list = value
        .as_array()
        .or_else(|| value.get("languages").and_then(|v| v.as_array()));
    list.into_iter()
        .flatten()
        .filter_map(|item| {
            let code = item.get("language")?.as_str()?.to_string();
            if code.is_empty() {
                return None;
            }
            let name = item
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or(&code)
                .to_string();
            Some(SupportedLanguage { code, name })
        })
        .collect()
}

/// `translations[language]` when it is a non-empty string. An empty string
/// is falsy in the template, so it does not count.
pub fn translation_text(raw: &Value, language: &str) -> Option<String> {
    if language.is_empty() {
        return None;
    }
    let text = raw
        .get("translations")
        .and_then(|v| v.get(language))
        .and_then(|v| v.as_str())?;
    if text.is_empty() {
        None
    } else {
        Some(text.to_string())
    }
}

/// `subscription.autoTranslate !== autoTranslateShowInverse`.
///
/// The server unsets `autoTranslate` when the switch is off, and the client
/// unsets `autoTranslateShowInverse`. Both are either absent or `true`, so
/// boolean inequality matches the JavaScript `!==`.
pub fn show_translation(room_on: bool, inverse: bool) -> bool {
    room_on != inverse
}

/// Language icon beside the time (`showTranslated`).
pub fn show_translated_mark(
    enabled: bool,
    own: bool,
    system: bool,
    fetching: bool,
    room_on: bool,
    inverse: bool,
    has_translation: bool,
) -> bool {
    if !enabled || own || system {
        return false;
    }
    fetching || (show_translation(room_on, inverse) && has_translation)
}

/// Body replacement. `None` keeps `msg`. Own and system messages keep theirs.
pub fn translated_body(
    enabled: bool,
    own: bool,
    system: bool,
    room_on: bool,
    inverse: bool,
    raw: &Value,
    language: &str,
) -> Option<String> {
    if !enabled || own || system || !show_translation(room_on, inverse) {
        return None;
    }
    translation_text(raw, language)
}

pub fn toggle_action(has_translation: bool, inverse: bool, language: &str) -> Toggle {
    if !has_translation {
        Toggle::Fetch {
            language: language.to_string(),
        }
    } else if inverse {
        Toggle::ClearInverse
    } else {
        Toggle::SetInverse
    }
}

/// Mirrors the `streamMessage` branches. `has_text` is `message.msg`.
pub fn stream_translation(
    own: bool,
    room_on: bool,
    waiting: bool,
    fetching: bool,
    has_translation: bool,
    has_text: bool,
) -> StreamTranslate {
    if own {
        return StreamTranslate::Ignore;
    }
    if room_on && has_text && !has_translation {
        StreamTranslate::MarkFetching
    } else if waiting && !room_on {
        StreamTranslate::ClearFetching { set_inverse: true }
    } else if fetching {
        StreamTranslate::ClearFetching { set_inverse: false }
    } else {
        StreamTranslate::Ignore
    }
}

/// `autoTranslate.saveSettings(rid, field, value, { defaultLanguage })`.
/// The switch sends `'1'` or `'0'`. The language sends the option value.
pub fn save_settings_params(rid: &str, field: &str, value: &str, default_language: &str) -> Value {
    json!([rid, field, value, {"defaultLanguage": default_language}])
}

/// `autoTranslate.translateMessage(message, targetLanguage)`.
pub fn translate_message_params(message: &Value, language: &str) -> Value {
    json!([message, language])
}

/// `autoTranslate.getSupportedLanguages(targetLanguage)`.
pub fn supported_languages_params(user_language: &str) -> Value {
    json!([user_language])
}

/// The language the flex tab saves is rejected when it is not in the list.
pub fn language_allowed(code: &str, supported: &[SupportedLanguage]) -> bool {
    supported.iter().any(|item| item.code == code)
}

/// Copy of `raw` with attachment `text` and `description` replaced.
///
/// `translateAttachments` skips an attachment whose `author_name` is the
/// viewer, and walks nested `attachments`. Called for another person's
/// message when the translation is showing, and for the viewer's own
/// messages whenever the feature is on.
pub fn translate_attachments(raw: &Value, language: &str, me: &str) -> Value {
    let mut copy = raw.clone();
    if language.is_empty() {
        return copy;
    }
    if let Some(list) = copy.get_mut("attachments").and_then(|v| v.as_array_mut()) {
        for attachment in list {
            rewrite_attachment(attachment, language, me);
        }
    }
    copy
}

fn rewrite_attachment(attachment: &mut Value, language: &str, me: &str) {
    let author = attachment
        .get("author_name")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    if author != me {
        if let Some(obj) = attachment.as_object_mut() {
            apply_field(obj, "text", language);
            apply_field(obj, "description", language);
        }
    }
    if let Some(nested) = attachment
        .get_mut("attachments")
        .and_then(|v| v.as_array_mut())
    {
        for child in nested {
            rewrite_attachment(child, language, me);
        }
    }
}

fn apply_field(obj: &mut Map<String, Value>, field: &str, language: &str) {
    let Some(translated) = obj
        .get("translations")
        .and_then(|v| v.get(language))
        .and_then(|v| v.as_str())
        .filter(|text| !text.is_empty())
        .map(str::to_string)
    else {
        return;
    };
    if obj.get(field).and_then(|v| v.as_str()).is_some() {
        obj.insert(field.to_string(), Value::String(translated));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ddp::method_call;

    fn langs() -> Vec<SupportedLanguage> {
        vec![
            SupportedLanguage {
                code: "en".into(),
                name: "English".into(),
            },
            SupportedLanguage {
                code: "ja".into(),
                name: "日本語".into(),
            },
            SupportedLanguage {
                code: "pt-BR".into(),
                name: "Português".into(),
            },
        ]
    }

    #[test]
    fn gates_language_and_the_toggle() {
        assert!(!show_translate_action(false, true, false));
        assert!(!show_translate_action(true, false, false));
        assert!(!show_translate_action(true, true, true));
        assert!(show_translate_action(true, true, false));
        assert!(show_translate_tab(true, true));
        assert!(!show_translate_tab(true, false));

        assert_eq!(target_language("", "ja", &langs()), "ja");
        assert_eq!(target_language("en", "ja", &langs()), "en");
        assert_eq!(target_language("en-US", "ja", &langs()), "en");
        assert_eq!(target_language("pt-BR", "en", &langs()), "pt-BR");
        assert_eq!(selected_language("en-US", &langs()), "en");
        assert_eq!(selected_language("pt-BR", &langs()), "pt-BR");
        assert_eq!(selected_language("de", &langs()), "");
        assert_eq!(language_name("ja", &langs()), "日本語");
        assert_eq!(language_name("en-US", &langs()), "English");

        let parsed = parse_languages(&json!([
            {"language": "en", "name": "English"},
            {"language": "", "name": "skip"},
            {"language": "ja", "name": "日本語"}
        ]));
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[1].name, "日本語");
    }

    #[test]
    fn display_inverse_and_the_stream() {
        let raw = json!({"msg": "hello", "translations": {"ja": "こんにちは", "en": ""}});
        assert_eq!(translation_text(&raw, "ja").as_deref(), Some("こんにちは"));
        assert_eq!(translation_text(&raw, "en"), None);
        assert!(show_translation(true, false));
        assert!(!show_translation(true, true));
        assert!(show_translation(false, true));
        assert!(!show_translation(false, false));
        assert_eq!(
            translated_body(true, false, false, true, false, &raw, "ja").as_deref(),
            Some("こんにちは")
        );
        assert_eq!(
            translated_body(true, false, false, true, true, &raw, "ja"),
            None
        );
        assert_eq!(
            translated_body(true, true, false, true, false, &raw, "ja"),
            None
        );
        assert!(show_translated_mark(
            true, false, false, false, true, false, true
        ));
        assert!(show_translated_mark(
            true, false, false, true, false, false, false
        ));
        assert!(!show_translated_mark(
            true, true, false, true, true, false, true
        ));
        assert!(!show_translated_mark(
            true, false, true, false, true, false, true
        ));

        assert_eq!(
            toggle_action(false, false, "ja"),
            Toggle::Fetch {
                language: "ja".into()
            }
        );
        assert_eq!(toggle_action(true, false, "ja"), Toggle::SetInverse);
        assert_eq!(toggle_action(true, true, "ja"), Toggle::ClearInverse);

        assert_eq!(
            stream_translation(true, true, true, true, false, true),
            StreamTranslate::Ignore
        );
        assert_eq!(
            stream_translation(false, true, false, false, false, true),
            StreamTranslate::MarkFetching
        );
        assert_eq!(
            stream_translation(false, false, true, true, true, true),
            StreamTranslate::ClearFetching { set_inverse: true }
        );
        assert_eq!(
            stream_translation(false, true, true, true, true, true),
            StreamTranslate::ClearFetching { set_inverse: false }
        );
        assert_eq!(
            stream_translation(false, false, false, false, true, true),
            StreamTranslate::Ignore
        );
    }

    #[test]
    fn calls_and_attachment_text() {
        assert_eq!(
            method_call(
                "c1",
                "autoTranslate.saveSettings",
                save_settings_params("ROOM", "autoTranslate", "1", "ja")
            ),
            json!({
                "msg": "method",
                "id": "c1",
                "method": "autoTranslate.saveSettings",
                "params": ["ROOM", "autoTranslate", "1", {"defaultLanguage": "ja"}]
            })
        );
        let message = json!({"_id": "m1", "rid": "ROOM", "msg": "hello"});
        assert_eq!(
            method_call(
                "c2",
                "autoTranslate.translateMessage",
                translate_message_params(&message, "ja")
            )["method"],
            "autoTranslate.translateMessage"
        );
        assert_eq!(supported_languages_params("ja"), json!(["ja"]));
        assert!(language_allowed("ja", &langs()));
        assert!(!language_allowed("de", &langs()));

        let raw = json!({
            "attachments": [{
                "author_name": "other",
                "text": "hello",
                "description": "pic",
                "translations": {"ja": "こんにちは"},
                "attachments": [{
                    "author_name": "me",
                    "text": "mine",
                    "translations": {"ja": "わたし"}
                }]
            }]
        });
        let rewritten = translate_attachments(&raw, "ja", "me");
        assert_eq!(rewritten["attachments"][0]["text"], "こんにちは");
        assert_eq!(rewritten["attachments"][0]["description"], "こんにちは");
        assert_eq!(
            rewritten["attachments"][0]["attachments"][0]["text"],
            "mine"
        );
    }
}
