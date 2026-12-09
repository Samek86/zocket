//! Camera broadcast (`liveStreamTab.js` `click .js-broadcast`, `broadcastView`).
//!
//! The button is `Broadcast my Camera` while `Broadcasting_enabled` is on and
//! the tab form is open (`canEdit` and `editing`). The click opens
//! `Site_Url/api/v1/livestream/oauth?userId=` when `settings.livestream` is
//! missing, then calls `livestreamGet`, then the preview.
//!
//! `broadcastView` connects a websocket to `Broadcasting_media_server_url` +
//! `/` + the ingestion stream name and sends each `MediaRecorder` blob while
//! the socket is open. This client has no `MediaRecorder`. The video-message
//! ffmpeg path emits webm (VP8 and Opus), which is the vp8 choice below, and
//! [`MediaFeed`] writes those bytes as binary frames.

use std::time::Duration;

use serde_json::{json, Value};
use tokio_tungstenite::tungstenite::Message;

use crate::room_edit::save_room_settings_params;

/// `mediaRecorder.start(100)`.
pub const CHUNK_MS: u64 = 100;

/// `oauth.js` `close` polls `popup.closed` on this interval.
pub const POPUP_POLL: Duration = Duration::from_millis(300);

/// `waitForStreamStatus` / `waitForBroadcastStatus` delay.
pub const STATUS_POLL: Duration = Duration::from_millis(1500);

/// `broadcastView.html` `<video width="380px">`.
pub const PREVIEW_WIDTH: u32 = 380;

/// `popout.js` closes two seconds after Stop.
pub const STOP_CLOSE: Duration = Duration::from_millis(2000);

pub const STATUS_PREPARING: &str = "preparing";
pub const STATUS_READY: &str = "ready";
pub const STATUS_STARTING: &str = "starting";
pub const STATUS_BROADCASTING: &str = "broadcasting";
pub const STATUS_FINISHED: &str = "finished";

/// What this client's capture path produces. ffmpeg `libvpx` is VP8, the
/// second `MediaRecorder` choice (`video/webm;codecs=vp8`).
pub const CAPTURE_MIME: &str = "video/webm;codecs=vp8";

/// Inside `canEdit` and `editing`, and only when `Broadcasting_enabled` is on.
pub fn show_camera_button(broadcasting_enabled: bool, can_edit: bool, form_open: bool) -> bool {
    broadcasting_enabled && can_edit && form_open
}

/// `user.settings && user.settings.livestream` in the `js-broadcast` click.
///
/// An object is truthy in that check, including `{}`. `null`, `false`, `0`,
/// and `""` are not.
pub fn livestream_settings_present(user: &Value) -> bool {
    let Some(value) = user.pointer("/settings/livestream") else {
        return false;
    };
    json_truthy(value)
}

/// `userData` rows. The publication is only the logged-in user.
pub fn user_data_has_livestream(docs: &[Value]) -> bool {
    docs.iter().any(livestream_settings_present)
}

fn json_truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(on) => *on,
        Value::Number(number) => number.as_f64().is_some_and(|n| n != 0.0),
        Value::String(text) => !text.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

/// `auth()` in `oauth.js`. A trailing slash on `Site_Url` is kept, matching
/// the template string (the callback route is what collapses `//api`).
pub fn oauth_popup_url(site_url: &str, user_id: &str) -> String {
    format!("{site_url}/api/v1/livestream/oauth?userId={user_id}")
}

/// `Meteor.call('livestreamGet', { rid })`.
pub fn livestream_get_params(rid: &str) -> Value {
    json!([{ "rid": rid }])
}

/// `livestreamGet` returns `{ id, stream, broadcast }`. `id` is
/// `stream.cdn.ingestionInfo.streamName`, the websocket path. `stream.id` and
/// `broadcast.id` are the YouTube ids the status methods take.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CameraBroadcast {
    pub socket_id: String,
    pub stream_id: String,
    pub broadcast_id: String,
}

pub fn parse_camera_broadcast(value: &Value) -> Option<CameraBroadcast> {
    let socket_id = value.get("id")?.as_str()?.to_string();
    if socket_id.is_empty() {
        return None;
    }
    let text = |pointer: &str| {
        value
            .pointer(pointer)
            .and_then(|item| item.as_str())
            .unwrap_or("")
            .to_string()
    };
    Some(CameraBroadcast {
        socket_id,
        stream_id: text("/stream/id"),
        broadcast_id: text("/broadcast/id"),
    })
}

/// `` `${Broadcasting_media_server_url}/${id}` ``.
pub fn media_socket_url(base: &str, socket_id: &str) -> String {
    format!("{base}/{socket_id}")
}

/// `new WebSocket(url)` accepts an absolute `ws:` or `wss:` URL. Anything else
/// throws before `getUserMedia`.
pub fn socket_url_accepted(url: &str) -> bool {
    let Ok(parsed) = url::Url::parse(url) else {
        return false;
    };
    matches!(parsed.scheme(), "ws" | "wss")
        && parsed.host_str().is_some_and(|host| !host.is_empty())
}

/// `MediaRecorder` mime fallback in `broadcastView.onRendered`.
pub fn recorder_mime(vp9: bool, vp8: bool, webm: bool) -> &'static str {
    if vp9 {
        "video/webm;codecs=vp9"
    } else if vp8 {
        "video/webm;codecs=vp8"
    } else if webm {
        "video/webm"
    } else {
        ""
    }
}

/// `Meteor.call('livestreamStreamStatus', { streamId })`.
pub fn stream_status_params(stream_id: &str) -> Value {
    json!([{ "streamId": stream_id }])
}

/// `Meteor.call('setLivestreamStatus', { broadcastId, status })`.
pub fn set_livestream_status_params(broadcast_id: &str, status: &str) -> Value {
    json!([{ "broadcastId": broadcast_id, "status": status }])
}

/// `Meteor.call('getBroadcastStatus', { broadcastId })`.
pub fn broadcast_status_params(broadcast_id: &str) -> Value {
    json!([{ "broadcastId": broadcast_id }])
}

/// `Meteor.call('setBroadcastStatus', { broadcastId, status })`.
pub fn set_broadcast_status_params(broadcast_id: &str, status: &str) -> Value {
    json!([{ "broadcastId": broadcast_id, "status": status }])
}

/// `startStreaming` writes these `streamingOptions` and nothing else.
pub fn camera_streaming_options(broadcast_id: &str) -> Value {
    json!({
        "id": broadcast_id,
        "url": format!("https://www.youtube.com/embed/{broadcast_id}"),
        "thumbnail": format!("https://img.youtube.com/vi/{broadcast_id}/0.jpg"),
    })
}

pub fn camera_streaming_params(rid: &str, broadcast_id: &str) -> Value {
    save_room_settings_params(
        rid,
        "streamingOptions",
        camera_streaming_options(broadcast_id),
    )
}

/// `stopStreaming` saves an empty `streamingOptions` object.
pub fn camera_clear_params(rid: &str) -> Value {
    save_room_settings_params(rid, "streamingOptions", json!({}))
}

/// The record control only acts on `ready` and `broadcasting`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordPress {
    Start,
    Stop,
}

pub fn record_press(status: &str) -> Option<RecordPress> {
    match status {
        STATUS_READY => Some(RecordPress::Start),
        STATUS_BROADCASTING => Some(RecordPress::Stop),
        _ => None,
    }
}

/// `.rc-popout__controls span` is `text-transform: capitalize`.
pub fn status_label(status: &str) -> String {
    let mut chars = status.chars();
    match chars.next() {
        None => String::new(),
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
    }
}

/// A present `Blob` is sent (`event.data` is truthy). An empty read is not a
/// blob, so it is not a frame.
pub fn chunk_payload(bytes: &[u8]) -> Option<&[u8]> {
    if bytes.is_empty() {
        None
    } else {
        Some(bytes)
    }
}

/// The DDP status methods return the YouTube status string.
pub fn status_matches(result: &Value, want: &str) -> bool {
    result.as_str() == Some(want)
}

/// Binary frames for `Broadcasting_media_server_url`. Chunks queued before
/// the handshake are sent once the socket is open, so the webm header is not
/// dropped. `readyState === 1` is the same rule after that. Drop closes the
/// socket.
pub struct MediaFeed {
    tx: tokio::sync::mpsc::UnboundedSender<Vec<u8>>,
}

impl MediaFeed {
    pub fn connect(url: &str) -> Result<Self, String> {
        if !socket_url_accepted(url) {
            return Err("media websocket url is not ws or wss".into());
        }
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        let url = url.to_string();
        std::thread::spawn(move || drive(url, rx));
        Ok(Self { tx })
    }

    pub fn send(&self, bytes: &[u8]) {
        let Some(bytes) = chunk_payload(bytes) else {
            return;
        };
        let _ = self.tx.send(bytes.to_vec());
    }
}

fn drive(url: String, mut rx: tokio::sync::mpsc::UnboundedReceiver<Vec<u8>>) {
    let Ok(rt) = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    else {
        return;
    };
    rt.block_on(async move {
        let connected = tokio::time::timeout(
            Duration::from_secs(10),
            tokio_tungstenite::connect_async(&url),
        )
        .await;
        let Ok(Ok((mut socket, _))) = connected else {
            return;
        };
        loop {
            tokio::select! {
                incoming = futures_util::StreamExt::next(&mut socket) => {
                    match incoming {
                        Some(Ok(Message::Ping(payload))) => {
                            if futures_util::SinkExt::send(&mut socket, Message::Pong(payload))
                                .await
                                .is_err()
                            {
                                break;
                            }
                        }
                        Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                        Some(Ok(_)) => {}
                    }
                }
                chunk = rx.recv() => {
                    match chunk {
                        Some(bytes) => {
                            if futures_util::SinkExt::send(&mut socket, Message::Binary(bytes))
                                .await
                                .is_err()
                            {
                                break;
                            }
                        }
                        None => break,
                    }
                }
            }
        }
        let _ = futures_util::SinkExt::close(&mut socket).await;
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_button_is_the_edit_form_when_broadcasting_is_on() {
        assert!(show_camera_button(true, true, true));
        assert!(!show_camera_button(false, true, true));
        assert!(!show_camera_button(true, false, true));
        assert!(!show_camera_button(true, true, false));
    }

    #[test]
    fn oauth_runs_only_when_livestream_settings_are_missing() {
        assert!(!livestream_settings_present(&json!({})));
        assert!(!livestream_settings_present(&json!({"settings": {}})));
        assert!(!livestream_settings_present(
            &json!({"settings": {"livestream": null}})
        ));
        assert!(!livestream_settings_present(
            &json!({"settings": {"livestream": false}})
        ));
        assert!(!livestream_settings_present(
            &json!({"settings": {"livestream": ""}})
        ));
        assert!(!livestream_settings_present(
            &json!({"settings": {"livestream": 0}})
        ));
        assert!(livestream_settings_present(
            &json!({"settings": {"livestream": {}}})
        ));
        assert!(livestream_settings_present(
            &json!({"settings": {"livestream": {"access_token": "tok"}}})
        ));
        assert!(user_data_has_livestream(&[json!({
            "_id": "user-1",
            "settings": {"livestream": {"refresh_token": "tok"}}
        })]));
        assert!(!user_data_has_livestream(&[json!({"_id": "user-1"})]));
    }

    #[test]
    fn oauth_url_and_livestream_get_match_the_click() {
        assert_eq!(
            oauth_popup_url("https://chat.example", "user-1"),
            "https://chat.example/api/v1/livestream/oauth?userId=user-1"
        );
        assert_eq!(
            oauth_popup_url("https://chat.example/", "user-1"),
            "https://chat.example//api/v1/livestream/oauth?userId=user-1"
        );
        assert_eq!(livestream_get_params("RID"), json!([{ "rid": "RID" }]));
    }

    #[test]
    fn the_socket_uses_the_ingestion_name_and_a_ws_url() {
        let body = json!({
            "id": "ingest-name",
            "stream": { "id": "stream-1", "cdn": { "ingestionInfo": { "streamName": "ingest-name" } } },
            "broadcast": { "id": "broadcast-1" }
        });
        let parsed = parse_camera_broadcast(&body).unwrap();
        assert_eq!(parsed.socket_id, "ingest-name");
        assert_eq!(parsed.stream_id, "stream-1");
        assert_eq!(parsed.broadcast_id, "broadcast-1");
        assert_eq!(
            media_socket_url("ws://media.example:8080", &parsed.socket_id),
            "ws://media.example:8080/ingest-name"
        );
        assert_eq!(
            media_socket_url("ws://media.example:8080/", &parsed.socket_id),
            "ws://media.example:8080//ingest-name"
        );
        assert!(socket_url_accepted("ws://media.example:8080/ingest-name"));
        assert!(socket_url_accepted("wss://media.example/ingest-name"));
        assert!(!socket_url_accepted("http://media.example/ingest-name"));
        assert!(!socket_url_accepted("/ingest-name"));
        assert!(!socket_url_accepted(""));
        assert!(parse_camera_broadcast(&json!({})).is_none());
        assert!(parse_camera_broadcast(&json!({"id": ""})).is_none());
    }

    #[test]
    fn the_recorder_prefers_vp9_then_vp8_then_webm() {
        assert_eq!(recorder_mime(true, true, true), "video/webm;codecs=vp9");
        assert_eq!(recorder_mime(false, true, true), "video/webm;codecs=vp8");
        assert_eq!(recorder_mime(false, false, true), "video/webm");
        assert_eq!(recorder_mime(false, false, false), "");
        assert_eq!(CAPTURE_MIME, recorder_mime(false, true, true));
    }

    #[test]
    fn status_calls_and_the_record_button_follow_the_popout() {
        assert_eq!(
            stream_status_params("stream-1"),
            json!([{ "streamId": "stream-1" }])
        );
        assert_eq!(
            set_livestream_status_params("broadcast-1", "testing"),
            json!([{ "broadcastId": "broadcast-1", "status": "testing" }])
        );
        assert_eq!(
            set_livestream_status_params("broadcast-1", "live"),
            json!([{ "broadcastId": "broadcast-1", "status": "live" }])
        );
        assert_eq!(
            broadcast_status_params("broadcast-1"),
            json!([{ "broadcastId": "broadcast-1" }])
        );
        assert_eq!(
            set_broadcast_status_params("broadcast-1", "complete"),
            json!([{ "broadcastId": "broadcast-1", "status": "complete" }])
        );
        assert!(status_matches(&json!("active"), "active"));
        assert!(!status_matches(&json!("ready"), "active"));
        assert!(!status_matches(&json!(null), "active"));
        assert_eq!(record_press(STATUS_PREPARING), None);
        assert_eq!(record_press(STATUS_STARTING), None);
        assert_eq!(record_press(STATUS_FINISHED), None);
        assert_eq!(record_press(STATUS_READY), Some(RecordPress::Start));
        assert_eq!(record_press(STATUS_BROADCASTING), Some(RecordPress::Stop));
        assert_eq!(status_label("preparing"), "Preparing");
        assert_eq!(status_label("broadcasting"), "Broadcasting");
        assert_eq!(CHUNK_MS, 100);
        assert_eq!(POPUP_POLL, Duration::from_millis(300));
        assert_eq!(STATUS_POLL, Duration::from_millis(1500));
        assert_eq!(STOP_CLOSE, Duration::from_millis(2000));
        assert_eq!(PREVIEW_WIDTH, 380);
    }

    #[test]
    fn go_live_saves_the_embed_and_stop_clears_streaming_options() {
        assert_eq!(
            camera_streaming_options("broadcast-1"),
            json!({
                "id": "broadcast-1",
                "url": "https://www.youtube.com/embed/broadcast-1",
                "thumbnail": "https://img.youtube.com/vi/broadcast-1/0.jpg",
            })
        );
        assert_eq!(
            camera_streaming_params("RID", "broadcast-1"),
            json!([
                "RID",
                "streamingOptions",
                {
                    "id": "broadcast-1",
                    "url": "https://www.youtube.com/embed/broadcast-1",
                    "thumbnail": "https://img.youtube.com/vi/broadcast-1/0.jpg",
                }
            ])
        );
        assert_eq!(
            camera_clear_params("RID"),
            json!(["RID", "streamingOptions", {}])
        );
        assert!(chunk_payload(&[1, 2]).is_some());
        assert!(chunk_payload(&[]).is_none());
    }

    #[test]
    fn the_media_socket_sends_binary_chunks_then_closes() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let (frames_tx, frames_rx) = std::sync::mpsc::channel::<Vec<u8>>();
        let (done_tx, done_rx) = std::sync::mpsc::channel::<()>();
        std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut socket = tungstenite::accept(stream).unwrap();
            loop {
                match socket.read() {
                    Ok(tungstenite::Message::Binary(data)) => frames_tx.send(data).unwrap(),
                    Ok(tungstenite::Message::Ping(payload)) => {
                        socket.send(tungstenite::Message::Pong(payload)).ok();
                    }
                    Ok(tungstenite::Message::Close(_)) => break,
                    Ok(_) => {}
                    Err(_) => break,
                }
            }
            done_tx.send(()).ok();
        });
        let feed = MediaFeed::connect(&format!("ws://{addr}/ingest-name")).unwrap();
        feed.send(b"");
        feed.send(b"one");
        feed.send(b"two");
        assert_eq!(
            frames_rx.recv_timeout(Duration::from_secs(5)).unwrap(),
            b"one"
        );
        assert_eq!(
            frames_rx.recv_timeout(Duration::from_secs(5)).unwrap(),
            b"two"
        );
        drop(feed);
        done_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(MediaFeed::connect("http://media.example/x").is_err());
    }
}
