//! Livestream header tab (`rocketchat-livestream` `tabBar.js`, `liveStreamTab.js`).
//!
//! The button is on channels and groups when `Livestream_enabled` is on.
//! Order is 15, or the front of the bar while the open room's
//! `streamingOptions.type` is `livestream` and `streamingOptions.id` exists.
//! Save and clear call `saveRoomSettings` with `streamingOptions`. A non-empty
//! source also writes the "Broadcast is now live" announcement (`openBroadcast`).
//!
//! 0.74.3 plays the stream in a YouTube iframe popout. [`play_url`] is the
//! address this client opens in the system browser instead.

use std::sync::OnceLock;

use regex::Regex;
use serde_json::{json, Map, Value};

use crate::room_edit::save_room_settings_params;

/// `Livestream_enabled`, and only the `channel` and `group` tab groups.
pub fn show_livestream(kind: &str, enabled: bool) -> bool {
    enabled && matches!(kind, "c" | "p")
}

/// `streamingOptions.type == "livestream"` and `streamingOptions.id` exists.
///
/// The 0.74.3 query is `{ $exists: 1 }`, so a present `null` or `""` counts.
pub fn livestream_is_live(room: &Value) -> bool {
    let Some(options) = room.get("streamingOptions") else {
        return false;
    };
    options.get("type").and_then(|value| value.as_str()) == Some("livestream")
        && options.get("id").is_some()
}

/// Room `streamingOptions` the tab reads. Missing fields are empty or false.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreamOptions {
    pub url: String,
    pub id: String,
    pub thumbnail: String,
    pub message: String,
    pub is_audio_only: bool,
}

impl StreamOptions {
    pub fn has_source(&self) -> bool {
        !self.url.is_empty()
    }

    pub fn has_thumbnail(&self) -> bool {
        !self.thumbnail.is_empty()
    }
}

pub fn stream_options(room: &Value) -> StreamOptions {
    let options = room
        .get("streamingOptions")
        .filter(|value| value.is_object());
    let text = |key: &str| {
        options
            .and_then(|value| value.get(key))
            .and_then(|value| value.as_str())
            .unwrap_or("")
            .to_string()
    };
    StreamOptions {
        url: text("url"),
        id: text("id"),
        thumbnail: text("thumbnail"),
        message: text("message"),
        is_audio_only: options
            .and_then(|value| value.get("isAudioOnly"))
            .and_then(|value| value.as_bool())
            .unwrap_or(false),
    }
}

/// `optionsFromUrl`. A YouTube watch, embed, or youtu.be URL becomes the
/// embed URL plus `id` and the `vi/<id>/0.jpg` thumbnail. Anything else keeps
/// `url` and has no id or thumbnail.
pub fn options_from_url(url: &str) -> Value {
    let mut options = Map::new();
    options.insert("url".into(), json!(url));
    if let Some(caps) = youtube_pattern().captures(url) {
        let id = caps.get(6).map(|part| part.as_str()).unwrap_or("");
        options.insert("id".into(), json!(id));
        let host = caps.get(3).map(|part| part.as_str()).unwrap_or("");
        if host.contains("youtu") {
            options.insert(
                "url".into(),
                json!(format!("https://www.youtube.com/embed/{id}")),
            );
            options.insert(
                "thumbnail".into(),
                json!(format!("https://img.youtube.com/vi/{id}/0.jpg")),
            );
        }
    }
    Value::Object(options)
}

/// Save payload: `optionsFromUrl` plus `isAudioOnly`, `message`, and
/// `type: "livestream"`.
pub fn save_streaming_options(url: &str, is_audio_only: bool, message: &str) -> Value {
    let mut options = options_from_url(url);
    if let Some(object) = options.as_object_mut() {
        object.insert("isAudioOnly".into(), json!(is_audio_only));
        object.insert("message".into(), json!(message));
        object.insert("type".into(), json!("livestream"));
    }
    options
}

/// Clear keeps the stored message and audio-only flag and drops the URL.
/// A missing object saves empty message and `isAudioOnly: false`.
pub fn clear_streaming_options(stored: &Value) -> Value {
    let message = stored
        .get("message")
        .and_then(|value| value.as_str())
        .unwrap_or("");
    let is_audio_only = stored
        .get("isAudioOnly")
        .and_then(|value| value.as_bool())
        .unwrap_or(false);
    json!({
        "message": message,
        "isAudioOnly": is_audio_only,
    })
}

/// `saveRoomSettings(rid, "streamingOptions", options)`.
pub fn streaming_settings_params(rid: &str, options: Value) -> Value {
    save_room_settings_params(rid, "streamingOptions", options)
}

const BROADCAST_MESSAGE: &str = "Broadcast is now live. Click here to watch!";

/// Announcement object saved when the source URL is not empty.
pub fn broadcast_announcement() -> Value {
    json!({
        "message": BROADCAST_MESSAGE,
        "callback": "openBroadcast",
    })
}

/// `roomAnnouncement` argument after a streaming save or clear.
///
/// A non-empty URL saves the broadcast announcement. An empty URL clears the
/// announcement unless its message is already `""` (`getMessage() !== ''`).
/// `None` means the announcement call is skipped.
pub fn announcement_update(url: &str, current: Option<&str>) -> Option<Value> {
    if !url.is_empty() {
        Some(broadcast_announcement())
    } else if should_clear_announcement(current) {
        Some(json!({}))
    } else {
        None
    }
}

/// `getMessage() !== ''`. A missing announcement still clears.
pub fn should_clear_announcement(message: Option<&str>) -> bool {
    message != Some("")
}

/// `saveRoomSettings(rid, "roomAnnouncement", body)`.
pub fn announcement_settings_params(rid: &str, body: Value) -> Value {
    save_room_settings_params(rid, "roomAnnouncement", body)
}

/// Address opened for Play and for the `openBroadcast` announcement.
///
/// An embed URL becomes `https://www.youtube.com/watch?v=<id>` when the id is
/// known (the stored id, or the id in the embed path). Other URLs are opened
/// as stored, including a YouTube watch URL and a non-YouTube source.
pub fn play_url(url: &str, id: &str) -> String {
    let path_id = embed_path_id(url).unwrap_or("");
    let id = if !id.is_empty() { id } else { path_id };
    if !id.is_empty() && is_youtube_embed(url) {
        format!("https://www.youtube.com/watch?v={id}")
    } else {
        url.to_string()
    }
}

fn youtube_pattern() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| {
        Regex::new(
            r"(http:|https:|)//(www.)?(youtu(be\.com|\.be|be\.googleapis\.com))/(video/|embed/|watch\?v=|v/|embed\?clip=)?([A-Za-z0-9._%-]*)(&\S+)?",
        )
        .expect("youtube optionsFromUrl pattern")
    })
}

fn embed_pattern() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| {
        Regex::new(r"^(?:http:|https:)//(?:www\.)?youtube\.com/embed(?:/|\?|$)([A-Za-z0-9._%-]*)")
            .expect("youtube embed pattern")
    })
}

fn is_youtube_embed(url: &str) -> bool {
    embed_pattern().is_match(url)
}

fn embed_path_id(url: &str) -> Option<&str> {
    let id = embed_pattern().captures(url)?.get(1)?.as_str();
    if id.is_empty() {
        None
    } else {
        Some(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn button_is_channels_and_groups_when_enabled() {
        assert!(show_livestream("c", true));
        assert!(show_livestream("p", true));
        assert!(!show_livestream("d", true));
        assert!(!show_livestream("l", true));
        assert!(!show_livestream("c", false));
        assert!(!show_livestream("p", false));
    }

    #[test]
    fn live_requires_the_livestream_type_and_an_id_field() {
        assert!(!livestream_is_live(&json!({})));
        assert!(!livestream_is_live(
            &json!({"streamingOptions": {"type": "call"}})
        ));
        assert!(!livestream_is_live(
            &json!({"streamingOptions": {"type": "livestream"}})
        ));
        assert!(livestream_is_live(
            &json!({"streamingOptions": {"type": "livestream", "id": "abc"}})
        ));
        assert!(livestream_is_live(
            &json!({"streamingOptions": {"type": "livestream", "id": ""}})
        ));
        assert!(livestream_is_live(
            &json!({"streamingOptions": {"type": "livestream", "id": null}})
        ));
        assert!(!livestream_is_live(
            &json!({"streamingOptions": {"id": "abc"}})
        ));
    }

    #[test]
    fn options_from_url_rewrites_youtube_watch_embed_and_short_links() {
        let id = "dQw4w9WgXcQ";
        let embed = json!({
            "url": format!("https://www.youtube.com/embed/{id}"),
            "id": id,
            "thumbnail": format!("https://img.youtube.com/vi/{id}/0.jpg"),
        });
        assert_eq!(
            options_from_url(&format!("https://www.youtube.com/watch?v={id}")),
            embed
        );
        assert_eq!(
            options_from_url(&format!("https://youtube.com/watch?v={id}")),
            embed
        );
        assert_eq!(options_from_url(&format!("https://youtu.be/{id}")), embed);
        assert_eq!(
            options_from_url(&format!("https://www.youtube.com/embed/{id}")),
            embed
        );
        assert_eq!(
            options_from_url(&format!("https://www.youtube.com/v/{id}")),
            embed
        );
        assert_eq!(
            options_from_url(&format!(
                "http://www.youtube.com/watch?v={id}&feature=share"
            )),
            embed
        );
        assert_eq!(
            options_from_url(&format!("https://youtube.googleapis.com/video/{id}")),
            embed
        );
        assert_eq!(
            options_from_url(&format!("see https://youtu.be/{id} now")),
            embed
        );
        assert_eq!(
            options_from_url("https://www.youtube.com/embed?clip=abc123"),
            json!({
                "url": "https://www.youtube.com/embed/abc123",
                "id": "abc123",
                "thumbnail": "https://img.youtube.com/vi/abc123/0.jpg",
            })
        );
        assert_eq!(
            options_from_url("https://example.com/live"),
            json!({"url": "https://example.com/live"})
        );
        assert_eq!(options_from_url(""), json!({"url": ""}));
        assert_eq!(options_from_url("ライブ"), json!({"url": "ライブ"}));
        assert_eq!(
            options_from_url("https://m.youtube.com/watch?v=dQw4w9WgXcQ"),
            json!({"url": "https://m.youtube.com/watch?v=dQw4w9WgXcQ"})
        );
    }

    #[test]
    fn save_and_clear_payloads_match_the_tab() {
        let saved = save_streaming_options("https://youtu.be/dQw4w9WgXcQ", true, "down");
        assert_eq!(
            saved,
            json!({
                "url": "https://www.youtube.com/embed/dQw4w9WgXcQ",
                "id": "dQw4w9WgXcQ",
                "thumbnail": "https://img.youtube.com/vi/dQw4w9WgXcQ/0.jpg",
                "isAudioOnly": true,
                "message": "down",
                "type": "livestream",
            })
        );
        assert_eq!(
            streaming_settings_params("RID", saved),
            json!([
                "RID",
                "streamingOptions",
                {
                    "url": "https://www.youtube.com/embed/dQw4w9WgXcQ",
                    "id": "dQw4w9WgXcQ",
                    "thumbnail": "https://img.youtube.com/vi/dQw4w9WgXcQ/0.jpg",
                    "isAudioOnly": true,
                    "message": "down",
                    "type": "livestream",
                }
            ])
        );
        let plain = save_streaming_options("https://example.com/a", false, "未配信");
        assert_eq!(
            plain,
            json!({
                "url": "https://example.com/a",
                "isAudioOnly": false,
                "message": "未配信",
                "type": "livestream",
            })
        );
        assert_eq!(
            save_streaming_options("", false, ""),
            json!({
                "url": "",
                "isAudioOnly": false,
                "message": "",
                "type": "livestream",
            })
        );
        let stored = json!({
            "url": "https://www.youtube.com/embed/dQw4w9WgXcQ",
            "id": "dQw4w9WgXcQ",
            "message": "keep me",
            "isAudioOnly": true,
            "type": "livestream",
        });
        let cleared = clear_streaming_options(&stored);
        assert_eq!(cleared, json!({"message": "keep me", "isAudioOnly": true}));
        assert_eq!(
            streaming_settings_params("RID", cleared),
            json!(["RID", "streamingOptions", {"message": "keep me", "isAudioOnly": true}])
        );
        assert_eq!(
            clear_streaming_options(&Value::Null),
            json!({"message": "", "isAudioOnly": false})
        );
    }

    #[test]
    fn announcement_is_saved_for_a_source_and_cleared_when_the_url_is_empty() {
        let body = broadcast_announcement();
        assert_eq!(
            body,
            json!({
                "message": "Broadcast is now live. Click here to watch!",
                "callback": "openBroadcast",
            })
        );
        assert_eq!(
            announcement_update("https://www.youtube.com/embed/abc", Some("old")),
            Some(body.clone())
        );
        assert_eq!(
            announcement_settings_params("RID", body),
            json!([
                "RID",
                "roomAnnouncement",
                {
                    "message": "Broadcast is now live. Click here to watch!",
                    "callback": "openBroadcast",
                }
            ])
        );
        assert_eq!(
            announcement_update("", Some("Broadcast is now live. Click here to watch!")),
            Some(json!({}))
        );
        assert_eq!(announcement_update("", None), Some(json!({})));
        assert_eq!(announcement_update("", Some("")), None);
        assert!(should_clear_announcement(Some("x")));
        assert!(should_clear_announcement(None));
        assert!(!should_clear_announcement(Some("")));
        assert_eq!(
            announcement_settings_params("RID", json!({})),
            json!(["RID", "roomAnnouncement", {}])
        );
    }

    #[test]
    fn play_url_uses_the_watch_page_for_an_embed() {
        assert_eq!(
            play_url("https://www.youtube.com/embed/dQw4w9WgXcQ", "dQw4w9WgXcQ"),
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ"
        );
        assert_eq!(
            play_url("https://www.youtube.com/embed/dQw4w9WgXcQ", ""),
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ"
        );
        assert_eq!(
            play_url("https://youtube.com/embed/abc?autoplay=1", "abc"),
            "https://www.youtube.com/watch?v=abc"
        );
        assert_eq!(
            play_url("http://www.youtube.com/embed/abc", "zzz"),
            "https://www.youtube.com/watch?v=zzz"
        );
        assert_eq!(
            play_url("https://www.youtube.com/watch?v=dQw4w9WgXcQ", "dQw4w9WgXcQ"),
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ"
        );
        assert_eq!(
            play_url("https://youtu.be/dQw4w9WgXcQ", "dQw4w9WgXcQ"),
            "https://youtu.be/dQw4w9WgXcQ"
        );
        assert_eq!(
            play_url("https://example.com/live", ""),
            "https://example.com/live"
        );
        assert_eq!(play_url("", ""), "");
    }

    #[test]
    fn stream_options_reads_the_room_document() {
        let room = json!({
            "streamingOptions": {
                "url": "https://www.youtube.com/embed/abc",
                "id": "abc",
                "thumbnail": "https://img.youtube.com/vi/abc/0.jpg",
                "message": "later",
                "isAudioOnly": true,
            }
        });
        let options = stream_options(&room);
        assert!(options.has_source());
        assert!(options.has_thumbnail());
        assert_eq!(options.id, "abc");
        assert!(options.is_audio_only);
        let empty = stream_options(&json!({}));
        assert!(!empty.has_source());
        assert!(!empty.has_thumbnail());
        assert!(!empty.is_audio_only);
    }
}
