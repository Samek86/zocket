//! WebRTC calls as `packages/rocketchat-webrtc` and the user-card actions at 0.74.3.
//!
//! `WebRTC.getInstanceByRoomId` exists only when the subscription is loaded and
//! the public setting for that room type is on (`WebRTC_Enable_Direct`,
//! `WebRTC_Enable_Private`, `WebRTC_Enable_Channel`). The user card's video and
//! audio rows come from `userActions.js`. They return with no button when
//! `localUrl === null` and `remoteItems` is empty. A fresh `ReactiveVar` is
//! `undefined`, and `stop()` sets `undefined` again. 0.74.3 never assigns
//! `null`, so that check does not hide the buttons while the call is idle.
//!
//! `videoButtons.html` is imported from `client/index.js` and no parent
//! includes it, so those start and join buttons are not on screen.
//!
//! Signaling matches `Notifications`: `notifyUsersOfRoom` writes
//! `stream-notify-room-users`, the server fans that out to each other
//! subscriber's `stream-notify-user`, `notifyUser` writes `stream-notify-user`,
//! and `notifyRoom` writes `stream-notify-room` for `status`. There is no
//! `RTCPeerConnection` in this client, so `description` and `candidate` are
//! shaped like 0.74.3 and are not produced from an offer or an ICE agent.
//! `broadcastStatus`'s interval is commented out, so status is not sent on a timer.

use std::time::{Duration, Instant};

use serde_json::{json, Map, Value};

/// `videoButtons` is not included by any template in 0.74.3.
pub const VIDEO_BUTTONS_RENDERED: bool = false;

/// Stand-in for `URL.createObjectURL(localStream)`. Not a media blob.
pub const LOCAL_PREVIEW: &str = "local";

pub const USERS_OF_ROOM: &str = "stream-notify-room-users";
pub const NOTIFY_USER: &str = "stream-notify-user";
pub const NOTIFY_ROOM: &str = "stream-notify-room";

/// `onRemoteStatus` clears `callInProgress` after this long.
pub const CALL_IN_PROGRESS: Duration = Duration::from_secs(2);

/// Chrome, Firefox, and Electron set `screenShareAvailable`. This client
/// replaces Rocket.Chat.Electron, whose user agent contains `Electron`.
pub const SCREEN_SHARE_AVAILABLE: bool = true;

/// `localUrl` as a `ReactiveVar` stores it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LocalUrl {
    /// No initial value, and the value `stop()` writes (`undefined`).
    Unset,
    /// The `=== null` value that hides the user-card buttons when nobody
    /// is remote. 0.74.3 does not assign this.
    Null,
    /// `URL.createObjectURL(stream)`, or [`LOCAL_PREVIEW`] here.
    Url(String),
}

impl LocalUrl {
    /// `localUrl.get() === null`.
    pub fn is_null(&self) -> bool {
        matches!(self, Self::Null)
    }

    /// `localUrl.get() != null`. A blob URL opens the in-call panel.
    pub fn is_set(&self) -> bool {
        matches!(self, Self::Url(_))
    }

    /// Truthy `localUrl.get()`, which hides the user card in `showUserInfo`.
    pub fn is_truthy(&self) -> bool {
        match self {
            Self::Url(url) => !url.is_empty(),
            Self::Unset | Self::Null => false,
        }
    }
}

/// `this.media`. `desktop` is absent until screen share writes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MediaFlags {
    pub audio: bool,
    pub video: bool,
    pub desktop: Option<bool>,
}

impl Default for MediaFlags {
    fn default() -> Self {
        Self {
            audio: true,
            video: false,
            desktop: None,
        }
    }
}

impl MediaFlags {
    pub fn video_call() -> Self {
        Self {
            audio: true,
            video: true,
            desktop: None,
        }
    }

    pub fn audio_call() -> Self {
        Self {
            audio: true,
            video: false,
            desktop: None,
        }
    }

    pub fn to_value(&self) -> Value {
        let mut map = Map::new();
        map.insert("audio".into(), json!(self.audio));
        map.insert("video".into(), json!(self.video));
        if let Some(desktop) = self.desktop {
            map.insert("desktop".into(), json!(desktop));
        }
        Value::Object(map)
    }
}

/// One STUN or TURN row from `WebRTC_Servers`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IceServer {
    pub urls: String,
    pub username: Option<String>,
    pub credential: Option<String>,
}

/// `WebRTC_Enable_*` for `subscription.t`. Anything else has no instance.
pub fn enabled_for(kind: &str, direct: bool, private: bool, channel: bool) -> bool {
    match kind {
        "d" => direct,
        "p" => private,
        "c" => channel,
        _ => false,
    }
}

/// `settings.get('WebRTC_Servers')` split the way `WebRTCClass` builds `iceServers`.
pub fn parse_ice_servers(raw: &str) -> Vec<IceServer> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    let flat: String = trimmed.chars().filter(|ch| !ch.is_whitespace()).collect();
    flat.split(',')
        .filter(|server| !server.is_empty())
        .map(one_ice_server)
        .collect()
}

fn one_ice_server(server: &str) -> IceServer {
    let mut parts: Vec<&str> = server.split('@').collect();
    let urls = parts.pop().unwrap_or("").to_string();
    if parts.len() == 1 {
        let creds: Vec<&str> = parts[0].split(':').collect();
        let username = decode_component(creds.first().copied().unwrap_or(""));
        let credential = decode_component(creds.get(1).copied().unwrap_or("undefined"));
        IceServer {
            urls,
            username: Some(username),
            credential: Some(credential),
        }
    } else {
        IceServer {
            urls,
            username: None,
            credential: None,
        }
    }
}

fn decode_component(text: &str) -> String {
    let mut out = String::new();
    let bytes = text.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            if let Ok(byte) = u8::from_str_radix(
                std::str::from_utf8(&bytes[index + 1..index + 3]).unwrap_or(""),
                16,
            ) {
                out.push(byte as char);
                index += 3;
                continue;
            }
        }
        out.push(bytes[index] as char);
        index += 1;
    }
    out
}

/// One user-card row from the video and audio functions in `userActions.js`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CallAction {
    pub id: &'static str,
    pub icon: &'static str,
    pub label_key: &'static str,
}

/// The two call rows, or nothing. `direct_actions` is `userDetailShowAll`.
pub fn user_card_call_actions(
    self_user: bool,
    direct_actions: bool,
    enabled: bool,
    local_url: &LocalUrl,
    remote_len: usize,
    call_in_progress: bool,
) -> Vec<CallAction> {
    if self_user || !direct_actions || !enabled {
        return Vec::new();
    }
    if local_url.is_null() && remote_len == 0 {
        return Vec::new();
    }
    if call_in_progress {
        vec![
            CallAction {
                id: "join-video",
                icon: "video",
                label_key: "Join_video_call",
            },
            CallAction {
                id: "join-audio",
                icon: "mic",
                label_key: "Join_audio_call",
            },
        ]
    } else {
        vec![
            CallAction {
                id: "start-video",
                icon: "video",
                label_key: "Start_video_call",
            },
            CallAction {
                id: "start-audio",
                icon: "mic",
                label_key: "Start_audio_call",
            },
        ]
    }
}

/// A button on the in-call panel (`videoCall.html`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChromeButton {
    pub id: &'static str,
    pub icon: &'static str,
    pub label_key: &'static str,
    pub title_key: &'static str,
}

/// Fontello `content` for the `<i class="icon-*">` glyphs on that panel.
pub fn fontello_glyph(icon: &str) -> &'static str {
    match icon {
        "stop" => "\u{e884}",
        "mute" => "\u{e83d}",
        "mic" => "\u{e83c}",
        "eye" => "k",
        "eye-off" => "l",
        "desktop" => "\u{e890}",
        "resize-full-alt" => "\u{e846}",
        "resize-small" => "\u{e847}",
        _ => "",
    }
}

/// Arguments `joinCall` actually reads. The user-card click passes
/// `{audio, video}` with no `media` field, so both flags stay `None`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct JoinInput {
    pub to: Option<String>,
    /// `None` is the JS `undefined` that JSON omits. Only `Some(true)` notifies one user.
    pub monitor: Option<bool>,
    pub media: Option<MediaFlags>,
}

/// One DDP method `Client::emit` should fire.
#[derive(Clone, Debug, PartialEq)]
pub struct Outbound {
    pub method: &'static str,
    pub params: Value,
}

/// What the room should do after a local click or an incoming event.
#[derive(Clone, Debug, PartialEq)]
pub enum CallEffect {
    Emit(Outbound),
    /// `modal.open` "Do you want to accept?" unless `autoAccept`.
    Prompt(IncomingPrompt),
    /// `FlowRouter.goToRoomById`.
    OpenRoom(String),
    /// Screen share on Electron: neither extension is installed.
    ExtensionPrompt,
}

/// The accept dialog. `icon` is the fontello name 0.74.3 puts in the title.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IncomingPrompt {
    pub room: String,
    pub from: String,
    pub monitor: Option<bool>,
    pub media: MediaFlags,
    pub title_key: &'static str,
    pub title_name: String,
    pub icon: &'static str,
}

/// A `stream-notify-user` or `stream-notify-room` `webrtc` frame.
#[derive(Clone, Debug, PartialEq)]
pub struct WebRtcFrame {
    pub scope: WebRtcScope,
    pub kind: String,
    pub data: Value,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WebRtcScope {
    User,
    Room(String),
}

/// One remote tile. Nothing fills this without `getRemoteStreams`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteItem {
    pub id: String,
    pub state: String,
    pub state_text: String,
    pub connected: bool,
}

/// `iceConnectionState` text from `updateRemoteItems`.
pub fn ice_state_text(state: &str) -> (&'static str, bool) {
    match state {
        "checking" => ("Connecting...", false),
        "connected" | "completed" => ("Connected", true),
        "disconnected" => ("Disconnected", false),
        "failed" => ("Failed", false),
        "closed" => ("Closed", false),
        _ => ("", false),
    }
}

#[derive(Debug)]
pub struct CallSession {
    self_id: String,
    room: String,
    local_url: LocalUrl,
    remote_items: Vec<RemoteItem>,
    call_in_progress: bool,
    call_until: Option<Instant>,
    audio_enabled: bool,
    video_enabled: bool,
    overlay_enabled: bool,
    screen_share_available: bool,
    screen_share_enabled: bool,
    active: bool,
    remote_monitoring: bool,
    auto_accept: bool,
    media: MediaFlags,
    has_local_stream: bool,
    main_video: String,
    peers: Vec<String>,
}

impl CallSession {
    pub fn new(self_id: impl Into<String>, room: impl Into<String>) -> Self {
        Self {
            self_id: self_id.into(),
            room: room.into(),
            local_url: LocalUrl::Unset,
            remote_items: Vec::new(),
            call_in_progress: false,
            call_until: None,
            audio_enabled: true,
            video_enabled: true,
            overlay_enabled: false,
            screen_share_available: SCREEN_SHARE_AVAILABLE,
            screen_share_enabled: false,
            active: false,
            remote_monitoring: false,
            auto_accept: false,
            media: MediaFlags::default(),
            has_local_stream: false,
            main_video: "$auto".into(),
            peers: Vec::new(),
        }
    }

    pub fn room(&self) -> &str {
        &self.room
    }

    pub fn local_url(&self) -> &LocalUrl {
        &self.local_url
    }

    pub fn set_local_url(&mut self, url: LocalUrl) {
        self.local_url = url;
    }

    pub fn remote_len(&self) -> usize {
        self.remote_items.len()
    }

    pub fn remote_items(&self) -> &[RemoteItem] {
        &self.remote_items
    }

    pub fn in_progress(&self, now: Instant) -> bool {
        self.call_in_progress && self.call_until.is_some_and(|until| now < until)
    }

    /// Clears `callInProgress` once the 2s timeout has passed.
    pub fn expire(&mut self, now: Instant) -> bool {
        if self.call_in_progress && !self.in_progress(now) {
            self.call_in_progress = false;
            self.call_until = None;
            return true;
        }
        false
    }

    pub fn audio_enabled(&self) -> bool {
        self.audio_enabled
    }

    pub fn video_enabled(&self) -> bool {
        self.video_enabled
    }

    pub fn overlay_enabled(&self) -> bool {
        self.overlay_enabled
    }

    pub fn screen_share_available(&self) -> bool {
        self.screen_share_available
    }

    pub fn screen_share_enabled(&self) -> bool {
        self.screen_share_enabled
    }

    pub fn active(&self) -> bool {
        self.active
    }

    pub fn auto_accept(&self) -> bool {
        self.auto_accept
    }

    pub fn set_auto_accept(&mut self, on: bool) {
        self.auto_accept = on;
    }

    pub fn media(&self) -> &MediaFlags {
        &self.media
    }

    pub fn has_local_stream(&self) -> bool {
        self.has_local_stream
    }

    pub fn peers(&self) -> &[String] {
        &self.peers
    }

    /// `localUrl != null` or at least one remote item.
    pub fn video_active(&self) -> bool {
        self.local_url.is_set() || !self.remote_items.is_empty()
    }

    /// `membersList` `{{> videoCall}}` with no `overlay` argument.
    pub fn inline_panel(&self) -> bool {
        self.video_active() && !self.overlay_enabled
    }

    /// `main.html` `{{> videoCall overlay=true}}`.
    pub fn overlay_panel(&self) -> bool {
        self.video_active() && self.overlay_enabled
    }

    pub fn chrome_buttons(&self) -> Vec<ChromeButton> {
        if !self.video_active() {
            return Vec::new();
        }
        let mut buttons = vec![ChromeButton {
            id: "stop",
            icon: "stop",
            label_key: "Stop",
            title_key: "",
        }];
        if self.audio_enabled {
            buttons.push(ChromeButton {
                id: "disable-audio",
                icon: "mute",
                label_key: "",
                title_key: "Mute",
            });
        } else {
            buttons.push(ChromeButton {
                id: "enable-audio",
                icon: "mic",
                label_key: "",
                title_key: "Unmute",
            });
        }
        if self.video_enabled {
            buttons.push(ChromeButton {
                id: "disable-video",
                icon: "eye-off",
                label_key: "",
                title_key: "",
            });
        } else {
            buttons.push(ChromeButton {
                id: "enable-video",
                icon: "eye",
                label_key: "",
                title_key: "",
            });
        }
        if self.screen_share_available {
            buttons.push(ChromeButton {
                id: if self.screen_share_enabled {
                    "disable-screen-share"
                } else {
                    "enable-screen-share"
                },
                icon: "desktop",
                label_key: "",
                title_key: "",
            });
        }
        buttons.push(ChromeButton {
            id: if self.overlay_enabled {
                "disable-overlay"
            } else {
                "enable-overlay"
            },
            icon: if self.overlay_enabled {
                "resize-small"
            } else {
                "resize-full-alt"
            },
            label_key: "",
            title_key: "",
        });
        buttons
    }

    /// `mainVideoUsername` for the current main tile.
    pub fn main_name(&self, you: &str, username_of: impl Fn(&str) -> String) -> String {
        if self.main_video == "$self" {
            return you.to_string();
        }
        if self.main_video == "$auto" {
            if let Some(remote) = self.remote_items.first() {
                return username_of(&remote.id);
            }
            return you.to_string();
        }
        if self
            .remote_items
            .iter()
            .any(|item| item.id == self.main_video)
        {
            return username_of(&self.main_video);
        }
        you.to_string()
    }

    pub fn pick_main(&mut self, id: &str) {
        if id == "$self" || self.remote_items.iter().any(|item| item.id == id) {
            self.main_video = id.to_string();
        } else {
            self.main_video = "$auto".into();
        }
    }

    /// `startCall`. The callback runs after `getUserMedia`, including on error.
    pub fn start_call(&mut self, media: MediaFlags) -> Vec<CallEffect> {
        self.media = media;
        let _captured = self.capture();
        self.active = true;
        vec![self.emit_users("call", None)]
    }

    /// The user-card Join click. `{audio, video}` is not `data.media`.
    pub fn join_from_card(&mut self) -> Vec<CallEffect> {
        self.join_call(JoinInput::default())
    }

    pub fn join_call(&mut self, input: JoinInput) -> Vec<CallEffect> {
        if let Some(media) = &input.media {
            if media.audio {
                self.media.audio = true;
            }
            if media.video {
                self.media.video = true;
            }
        }
        let _captured = self.capture();
        self.remote_monitoring = input.monitor == Some(true);
        self.active = true;
        vec![self.emit_join(&input)]
    }

    pub fn accept(&mut self, prompt: &IncomingPrompt) -> Vec<CallEffect> {
        let mut effects = vec![CallEffect::OpenRoom(prompt.room.clone())];
        effects.extend(self.join_call(JoinInput {
            to: Some(prompt.from.clone()),
            monitor: prompt.monitor,
            media: Some(prompt.media.clone()),
        }));
        effects
    }

    /// No on the accept dialog. `stop()` does not answer the call.
    pub fn decline(&mut self) {
        self.stop();
    }

    pub fn stop(&mut self) {
        self.active = false;
        self.remote_monitoring = false;
        self.has_local_stream = false;
        self.local_url = LocalUrl::Unset;
        self.peers.clear();
        self.remote_items.clear();
    }

    pub fn set_audio_enabled(&mut self, enabled: bool) -> Vec<CallEffect> {
        if !self.has_local_stream {
            return Vec::new();
        }
        if enabled && !self.media.audio {
            self.has_local_stream = false;
            self.media.audio = true;
            let _captured = self.capture();
            self.peers.clear();
            self.remote_items.clear();
            return self.join_call(JoinInput::default());
        }
        self.audio_enabled = enabled;
        Vec::new()
    }

    pub fn set_video_enabled(&mut self, enabled: bool) -> Vec<CallEffect> {
        if !self.has_local_stream {
            return Vec::new();
        }
        if enabled && !self.media.video {
            self.has_local_stream = false;
            self.media.video = true;
            let _captured = self.capture();
            self.peers.clear();
            self.remote_items.clear();
            return self.join_call(JoinInput::default());
        }
        self.video_enabled = enabled;
        Vec::new()
    }

    /// `setScreenShareEnabled`. Enabling hits the extension check and stops.
    pub fn set_screen_share(&mut self, enabled: bool) -> Vec<CallEffect> {
        if !self.has_local_stream {
            return Vec::new();
        }
        self.media.desktop = Some(enabled);
        self.has_local_stream = false;
        if !self.capture() {
            return vec![CallEffect::ExtensionPrompt];
        }
        self.screen_share_enabled = enabled;
        self.peers.clear();
        self.remote_items.clear();
        self.join_call(JoinInput::default())
    }

    pub fn set_overlay(&mut self, on: bool) {
        self.overlay_enabled = on;
    }

    pub fn on_user(
        &mut self,
        kind: &str,
        data: &Value,
        from_username: &str,
        room_name: &str,
        room_kind: &str,
    ) -> Vec<CallEffect> {
        let data_room = data
            .get("room")
            .and_then(|value| value.as_str())
            .unwrap_or("");
        if data_room != self.room {
            return Vec::new();
        }
        match kind {
            "call" => self.on_remote_call(data, from_username, room_name, room_kind),
            "join" => self.on_remote_join(data),
            "candidate" => self.on_remote_candidate(data),
            "description" => self.on_remote_description(data),
            _ => Vec::new(),
        }
    }

    pub fn on_room_status(&mut self, data: &Value, now: Instant) -> Vec<CallEffect> {
        self.call_in_progress = true;
        self.call_until = Some(now + CALL_IN_PROGRESS);
        if !self.active {
            return Vec::new();
        }
        let mut ids = Vec::new();
        if let Some(from) = data.get("from").and_then(|value| value.as_str()) {
            if from != self.self_id {
                ids.push(from.to_string());
            }
        }
        if let Some(list) = data
            .get("remoteConnections")
            .and_then(|value| value.as_array())
        {
            for row in list {
                if let Some(id) = row.get("id").and_then(|value| value.as_str()) {
                    if id != self.self_id {
                        ids.push(id.to_string());
                    }
                }
            }
        }
        for id in ids {
            if !self.peers.iter().any(|peer| peer == &id) {
                let _ = self.on_remote_join(&json!({"from": id, "room": self.room}));
            }
        }
        Vec::new()
    }

    fn on_remote_call(
        &mut self,
        data: &Value,
        from_username: &str,
        room_name: &str,
        room_kind: &str,
    ) -> Vec<CallEffect> {
        let from = data
            .get("from")
            .and_then(|value| value.as_str())
            .unwrap_or("")
            .to_string();
        let monitor = data.get("monitor").and_then(|value| value.as_bool());
        let media = media_from(data.get("media"));
        let prompt = incoming_prompt(
            &self.room,
            &from,
            monitor,
            media,
            from_username,
            room_name,
            room_kind,
        );
        if self.auto_accept {
            return self.accept(&prompt);
        }
        vec![CallEffect::Prompt(prompt)]
    }

    fn on_remote_join(&mut self, data: &Value) -> Vec<CallEffect> {
        if !self.active {
            return Vec::new();
        }
        let Some(from) = data.get("from").and_then(|value| value.as_str()) else {
            return Vec::new();
        };
        if from.is_empty() || from == self.self_id {
            return Vec::new();
        }
        if !self.peers.iter().any(|peer| peer == from) {
            self.peers.push(from.to_string());
        }
        // `createOffer` needs `RTCPeerConnection`. No description is sent.
        Vec::new()
    }

    fn on_remote_candidate(&mut self, data: &Value) -> Vec<CallEffect> {
        if !self.active {
            return Vec::new();
        }
        let to = data
            .get("to")
            .and_then(|value| value.as_str())
            .unwrap_or("");
        if to != self.self_id {
            return Vec::new();
        }
        Vec::new()
    }

    fn on_remote_description(&mut self, data: &Value) -> Vec<CallEffect> {
        if !self.active {
            return Vec::new();
        }
        let to = data
            .get("to")
            .and_then(|value| value.as_str())
            .unwrap_or("");
        if to != self.self_id {
            return Vec::new();
        }
        Vec::new()
    }

    /// `getLocalUserMedia`. An existing stream returns immediately.
    /// Desktop capture stops at the extension check (Electron is neither
    /// Chrome nor Firefox). A camera capture has no `MediaStream`; the
    /// preview URL is [`LOCAL_PREVIEW`] so the panel can open.
    fn capture(&mut self) -> bool {
        if self.has_local_stream {
            return true;
        }
        if self.media.desktop == Some(true) {
            return false;
        }
        self.has_local_stream = true;
        self.local_url = LocalUrl::Url(LOCAL_PREVIEW.into());
        self.video_enabled = self.media.video;
        self.audio_enabled = self.media.audio;
        true
    }

    fn emit_users(&self, kind: &str, monitor: Option<bool>) -> CallEffect {
        CallEffect::Emit(Outbound {
            method: USERS_OF_ROOM,
            params: json!([
                format!("{}/webrtc", self.room),
                kind,
                signal_body(&self.self_id, &self.room, &self.media, monitor)
            ]),
        })
    }

    fn emit_join(&self, input: &JoinInput) -> CallEffect {
        let body = signal_body(&self.self_id, &self.room, &self.media, input.monitor);
        if input.monitor == Some(true) {
            let to = input.to.clone().unwrap_or_default();
            CallEffect::Emit(Outbound {
                method: NOTIFY_USER,
                params: json!([format!("{to}/webrtc"), "join", body]),
            })
        } else {
            CallEffect::Emit(Outbound {
                method: USERS_OF_ROOM,
                params: json!([format!("{}/webrtc", self.room), "join", body]),
            })
        }
    }
}

fn media_from(value: Option<&Value>) -> MediaFlags {
    let Some(value) = value else {
        return MediaFlags::default();
    };
    MediaFlags {
        audio: value
            .get("audio")
            .and_then(|item| item.as_bool())
            .unwrap_or(false),
        video: value
            .get("video")
            .and_then(|item| item.as_bool())
            .unwrap_or(false),
        desktop: value.get("desktop").and_then(|item| item.as_bool()),
    }
}

fn signal_body(from: &str, room: &str, media: &MediaFlags, monitor: Option<bool>) -> Value {
    let mut map = Map::new();
    map.insert("from".into(), json!(from));
    map.insert("room".into(), json!(room));
    map.insert("media".into(), media.to_value());
    if let Some(monitor) = monitor {
        map.insert("monitor".into(), json!(monitor));
    }
    Value::Object(map)
}

fn incoming_prompt(
    room: &str,
    from: &str,
    monitor: Option<bool>,
    media: MediaFlags,
    from_username: &str,
    room_name: &str,
    room_kind: &str,
) -> IncomingPrompt {
    let (icon, title_key, title_name) = if monitor == Some(true) {
        (
            "eye",
            "WebRTC_monitor_call_from_%s",
            from_username.to_string(),
        )
    } else if room_kind == "d" {
        if media.video {
            (
                "videocam",
                "WebRTC_direct_video_call_from_%s",
                from_username.to_string(),
            )
        } else {
            (
                "phone",
                "WebRTC_direct_audio_call_from_%s",
                from_username.to_string(),
            )
        }
    } else if media.video {
        (
            "videocam",
            "WebRTC_group_video_call_from_%s",
            room_name.to_string(),
        )
    } else {
        (
            "phone",
            "WebRTC_group_audio_call_from_%s",
            room_name.to_string(),
        )
    };
    IncomingPrompt {
        room: room.to_string(),
        from: from.to_string(),
        monitor,
        media,
        title_key,
        title_name,
        icon,
    }
}

/// `stream-notify-user` `<uid>/webrtc`: `[type, data]`.
pub fn parse_user_webrtc(args: &[Value]) -> Option<WebRtcFrame> {
    let kind = args.first()?.as_str()?.to_string();
    if kind.is_empty() {
        return None;
    }
    Some(WebRtcFrame {
        scope: WebRtcScope::User,
        kind,
        data: args.get(1).cloned().unwrap_or(Value::Null),
    })
}

/// `stream-notify-room` `<rid>/webrtc`. Only `status` is handled by the transport.
pub fn parse_room_webrtc(room: &str, args: &[Value]) -> Option<WebRtcFrame> {
    let kind = args.first()?.as_str()?.to_string();
    if kind.is_empty() || room.is_empty() {
        return None;
    }
    Some(WebRtcFrame {
        scope: WebRtcScope::Room(room.to_string()),
        kind,
        data: args.get(1).cloned().unwrap_or(Value::Null),
    })
}

/// Fields `sendDescription` puts on the `notifyUser` object.
pub struct DescriptionParts<'a> {
    pub from: &'a str,
    pub room: &'a str,
    pub to: &'a str,
    pub kind: &'a str,
    pub ts: i64,
    pub media: &'a MediaFlags,
    pub sdp: &'a str,
    pub sdp_type: &'a str,
}

/// The object `sendDescription` would hand to `notifyUser`.
pub fn description_payload(parts: &DescriptionParts<'_>) -> Value {
    json!({
        "to": parts.to,
        "type": parts.kind,
        "ts": parts.ts,
        "media": parts.media.to_value(),
        "description": {"sdp": parts.sdp, "type": parts.sdp_type},
        "from": parts.from,
        "room": parts.room,
    })
}

/// The object `sendCandidate` would hand to `notifyUser`.
pub fn candidate_payload(
    from: &str,
    room: &str,
    to: &str,
    candidate: &str,
    sdp_mid: &str,
    sdp_m_line_index: i64,
) -> Value {
    json!({
        "to": to,
        "candidate": {
            "candidate": candidate,
            "sdpMLineIndex": sdp_m_line_index,
            "sdpMid": sdp_mid,
        },
        "from": from,
        "room": room,
    })
}

/// `sendStatus` after `broadcastStatus`. The interval that would call it is commented out.
pub fn status_payload(from: &str, media: &MediaFlags, remote: &[(&str, MediaFlags)]) -> Value {
    let remote_connections: Vec<Value> = remote
        .iter()
        .map(|(id, media)| json!({"id": id, "media": media.to_value()}))
        .collect();
    json!({
        "media": media.to_value(),
        "remoteConnections": remote_connections,
        "from": from,
    })
}

pub fn status_outbound(room: &str, body: &Value) -> Outbound {
    Outbound {
        method: NOTIFY_ROOM,
        params: json!([format!("{room}/webrtc"), "status", body]),
    }
}

pub fn user_outbound(user_id: &str, kind: &str, body: &Value) -> Outbound {
    Outbound {
        method: NOTIFY_USER,
        params: json!([format!("{user_id}/webrtc"), kind, body]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{parse_frame, LiveEvent};

    fn now() -> Instant {
        Instant::now()
    }

    fn emitted(effects: &[CallEffect]) -> Vec<&Outbound> {
        effects
            .iter()
            .filter_map(|effect| match effect {
                CallEffect::Emit(outbound) => Some(outbound),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn buttons_follow_the_user_card_guards() {
        let _rendered = VIDEO_BUTTONS_RENDERED;
        assert!(!_rendered);
        let idle = LocalUrl::Unset;
        assert!(user_card_call_actions(true, true, true, &idle, 0, false).is_empty());
        assert!(user_card_call_actions(false, false, true, &idle, 0, false).is_empty());
        assert!(user_card_call_actions(false, true, false, &idle, 0, false).is_empty());
        assert!(user_card_call_actions(false, true, true, &LocalUrl::Null, 0, false).is_empty());
        let shown = user_card_call_actions(false, true, true, &idle, 0, false);
        assert_eq!(
            shown.iter().map(|row| row.id).collect::<Vec<_>>(),
            ["start-video", "start-audio"]
        );
        assert_eq!(shown[0].label_key, "Start_video_call");
        assert_eq!(shown[1].icon, "mic");
        let joining = user_card_call_actions(false, true, true, &idle, 0, true);
        assert_eq!(
            joining.iter().map(|row| row.label_key).collect::<Vec<_>>(),
            ["Join_video_call", "Join_audio_call"]
        );
        let during = user_card_call_actions(false, true, true, &LocalUrl::Null, 1, false);
        assert_eq!(during[0].id, "start-video");
        assert!(enabled_for("c", false, false, true));
        assert!(enabled_for("p", false, true, false));
        assert!(enabled_for("d", true, false, false));
        assert!(!enabled_for("d", false, true, true));
        assert!(!enabled_for("l", true, true, true));
    }

    #[test]
    fn ice_servers_match_the_default_setting() {
        let servers = parse_ice_servers(
            "stun:stun.l.google.com:19302, stun:23.21.150.121, team%40rocket.chat:demo@turn:numb.viagenie.ca:3478",
        );
        assert_eq!(servers.len(), 3);
        assert_eq!(servers[0].urls, "stun:stun.l.google.com:19302");
        assert!(servers[0].username.is_none());
        assert_eq!(servers[1].urls, "stun:23.21.150.121");
        assert_eq!(servers[2].username.as_deref(), Some("team@rocket.chat"));
        assert_eq!(servers[2].credential.as_deref(), Some("demo"));
        assert_eq!(servers[2].urls, "turn:numb.viagenie.ca:3478");
        assert!(parse_ice_servers("   ").is_empty());
    }

    #[test]
    fn start_video_emits_call_and_opens_the_panel() {
        let mut call = CallSession::new("me", "ROOM");
        let effects = call.start_call(MediaFlags::video_call());
        let sent = emitted(&effects);
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].method, USERS_OF_ROOM);
        assert_eq!(
            sent[0].params,
            json!([
                "ROOM/webrtc",
                "call",
                {
                    "from": "me",
                    "room": "ROOM",
                    "media": {"audio": true, "video": true}
                }
            ])
        );
        assert!(sent[0].params[2].get("monitor").is_none());
        assert!(call.active());
        assert!(call.video_active());
        assert!(call.inline_panel());
        assert!(!call.overlay_panel());
        assert_eq!(call.local_url(), &LocalUrl::Url(LOCAL_PREVIEW.into()));
        assert!(call.video_enabled());
        let ids: Vec<_> = call
            .chrome_buttons()
            .iter()
            .map(|button| button.id)
            .collect();
        assert_eq!(
            ids,
            [
                "stop",
                "disable-audio",
                "disable-video",
                "enable-screen-share",
                "enable-overlay"
            ]
        );
    }

    #[test]
    fn start_audio_keeps_video_off_and_card_join_does_not_replace_media() {
        let mut call = CallSession::new("me", "ROOM");
        let _ = call.start_call(MediaFlags::audio_call());
        assert!(!call.media().video);
        assert!(!call.video_enabled());
        call.stop();
        assert_eq!(call.local_url(), &LocalUrl::Unset);
        assert!(!call.video_active());
        let _ = call.start_call(MediaFlags::video_call());
        let effects = call.join_from_card();
        let sent = emitted(&effects);
        assert_eq!(sent[0].method, USERS_OF_ROOM);
        assert_eq!(sent[0].params[1], "join");
        assert_eq!(sent[0].params[2]["media"]["video"], true);
        assert!(sent[0].params[2].get("monitor").is_none());
    }

    #[test]
    fn monitor_join_notifies_one_user() {
        let mut call = CallSession::new("me", "ROOM");
        let effects = call.join_call(JoinInput {
            to: Some("peer".into()),
            monitor: Some(true),
            media: Some(MediaFlags::audio_call()),
        });
        let sent = emitted(&effects);
        assert_eq!(sent[0].method, NOTIFY_USER);
        assert_eq!(sent[0].params[0], "peer/webrtc");
        assert_eq!(sent[0].params[1], "join");
        assert_eq!(sent[0].params[2]["monitor"], true);
        assert_eq!(sent[0].params[2]["from"], "me");
    }

    #[test]
    fn incoming_call_prompts_and_accept_or_decline() {
        let mut call = CallSession::new("me", "DM");
        let data = json!({
            "from": "peer",
            "room": "DM",
            "media": {"audio": true, "video": true}
        });
        let effects = call.on_user("call", &data, "ada", "ada", "d");
        let CallEffect::Prompt(prompt) = &effects[0] else {
            panic!("expected a prompt");
        };
        assert_eq!(prompt.title_key, "WebRTC_direct_video_call_from_%s");
        assert_eq!(prompt.title_name, "ada");
        assert_eq!(prompt.icon, "videocam");
        let prompt = prompt.clone();
        let accepted = call.accept(&prompt);
        assert!(matches!(&accepted[0], CallEffect::OpenRoom(room) if room == "DM"));
        let sent = emitted(&accepted);
        assert_eq!(sent[0].params[1], "join");
        assert_eq!(sent[0].params[2]["media"]["video"], true);
        assert!(call.active());

        let mut call = CallSession::new("me", "DM");
        let _ = call.on_user("call", &data, "ada", "ada", "d");
        call.decline();
        assert!(!call.active());
        assert_eq!(call.local_url(), &LocalUrl::Unset);

        let mut audio = CallSession::new("me", "DM");
        let audio_data = json!({"from": "peer", "room": "DM", "media": {"audio": true}});
        let effects = audio.on_user("call", &audio_data, "ada", "ada", "d");
        let CallEffect::Prompt(prompt) = &effects[0] else {
            panic!("expected a prompt");
        };
        assert_eq!(prompt.title_key, "WebRTC_direct_audio_call_from_%s");
        assert_eq!(prompt.icon, "phone");

        let mut group = CallSession::new("me", "ROOM");
        let group_data = json!({
            "from": "peer",
            "room": "ROOM",
            "media": {"audio": true, "video": true}
        });
        let effects = group.on_user("call", &group_data, "ada", "general", "c");
        let CallEffect::Prompt(prompt) = &effects[0] else {
            panic!("expected a prompt");
        };
        assert_eq!(prompt.title_key, "WebRTC_group_video_call_from_%s");
        assert_eq!(prompt.title_name, "general");

        let quiet = json!({"from": "peer", "room": "ROOM", "media": {"audio": true}});
        let effects = group.on_user("call", &quiet, "ada", "general", "c");
        let CallEffect::Prompt(prompt) = &effects[0] else {
            panic!("expected a prompt");
        };
        assert_eq!(prompt.title_key, "WebRTC_group_audio_call_from_%s");

        let watched = json!({
            "from": "peer",
            "room": "ROOM",
            "monitor": true,
            "media": {"audio": true, "video": true}
        });
        let effects = group.on_user("call", &watched, "ada", "general", "c");
        let CallEffect::Prompt(prompt) = &effects[0] else {
            panic!("expected a prompt");
        };
        assert_eq!(prompt.title_key, "WebRTC_monitor_call_from_%s");
        assert_eq!(prompt.icon, "eye");
        assert_eq!(prompt.title_name, "ada");
    }

    #[test]
    fn auto_accept_joins_without_a_prompt() {
        let mut call = CallSession::new("me", "ROOM");
        call.set_auto_accept(true);
        let data = json!({
            "from": "peer",
            "room": "ROOM",
            "media": {"audio": true, "video": false}
        });
        let effects = call.on_user("call", &data, "ada", "general", "c");
        assert!(effects
            .iter()
            .any(|effect| matches!(effect, CallEffect::OpenRoom(_))));
        assert!(emitted(&effects).iter().any(|out| out.params[1] == "join"));
        assert!(!effects
            .iter()
            .any(|effect| matches!(effect, CallEffect::Prompt(_))));
        assert!(call.active());
    }

    #[test]
    fn a_wrong_room_and_a_join_do_not_invent_an_offer() {
        let mut call = CallSession::new("me", "ROOM");
        let other = json!({"from": "peer", "room": "OTHER", "media": {"video": true}});
        assert!(call
            .on_user("call", &other, "ada", "general", "c")
            .is_empty());
        let _ = call.start_call(MediaFlags::video_call());
        let join = json!({"from": "peer", "room": "ROOM", "media": {"audio": true, "video": true}});
        let effects = call.on_user("join", &join, "ada", "general", "c");
        assert!(effects.is_empty());
        assert_eq!(call.peers(), ["peer".to_string()]);
        let offer = description_payload(&DescriptionParts {
            from: "me",
            room: "ROOM",
            to: "peer",
            kind: "offer",
            ts: 10,
            media: call.media(),
            sdp: "v=0",
            sdp_type: "offer",
        });
        assert_eq!(offer["description"]["sdp"], "v=0");
        assert_eq!(offer["type"], "offer");
        assert_eq!(offer["to"], "peer");
        let candidate = candidate_payload("me", "ROOM", "peer", "a=candidate:1", "0", 0);
        assert_eq!(candidate["candidate"]["sdpMid"], "0");
        let outbound = user_outbound("peer", "description", &offer);
        assert_eq!(outbound.method, NOTIFY_USER);
        assert_eq!(outbound.params[0], "peer/webrtc");
        assert_eq!(outbound.params[1], "description");
    }

    #[test]
    fn status_marks_the_call_in_progress_for_two_seconds() {
        let mut call = CallSession::new("me", "ROOM");
        let start = now();
        let body = status_payload(
            "peer",
            &MediaFlags::video_call(),
            &[("me", MediaFlags::audio_call())],
        );
        let outbound = status_outbound("ROOM", &body);
        assert_eq!(outbound.method, NOTIFY_ROOM);
        assert_eq!(outbound.params[0], "ROOM/webrtc");
        assert_eq!(outbound.params[1], "status");
        assert_eq!(body["from"], "peer");
        assert_eq!(body["remoteConnections"][0]["id"], "me");
        let _ = call.on_room_status(&body, start);
        assert!(call.in_progress(start));
        assert!(!call.in_progress(start + CALL_IN_PROGRESS));
        assert!(call.expire(start + CALL_IN_PROGRESS));
        assert!(!call.in_progress(start + CALL_IN_PROGRESS));
    }

    #[test]
    fn mute_overlay_and_screen_share_follow_the_panel() {
        let mut call = CallSession::new("me", "ROOM");
        let _ = call.start_call(MediaFlags::video_call());
        assert!(call.set_audio_enabled(false).is_empty());
        assert!(!call.audio_enabled());
        let ids: Vec<_> = call
            .chrome_buttons()
            .iter()
            .map(|button| button.id)
            .collect();
        assert!(ids.contains(&"enable-audio"));
        call.set_overlay(true);
        assert!(call.overlay_panel());
        assert!(!call.inline_panel());
        let ids: Vec<_> = call
            .chrome_buttons()
            .iter()
            .map(|button| button.id)
            .collect();
        assert!(ids.contains(&"disable-overlay"));
        let effects = call.set_screen_share(true);
        assert_eq!(effects, vec![CallEffect::ExtensionPrompt]);
        assert!(!call.screen_share_enabled());
        assert!(!call.has_local_stream());
        assert!(call.video_active());
        assert!(call.set_audio_enabled(true).is_empty());
    }

    #[test]
    fn frames_parse_user_and_room_webrtc() {
        let user = r#"{"msg":"changed","collection":"stream-notify-user","fields":{"eventName":"me/webrtc","args":["call",{"from":"peer","room":"ROOM","media":{"audio":true,"video":true}}]}}"#;
        match parse_frame(user) {
            Some(LiveEvent::WebRtc(frame)) => {
                assert_eq!(frame.scope, WebRtcScope::User);
                assert_eq!(frame.kind, "call");
                assert_eq!(frame.data["room"], "ROOM");
            }
            other => panic!("unexpected {other:?}"),
        }
        let room = r#"{"msg":"changed","collection":"stream-notify-room","fields":{"eventName":"ROOM/webrtc","args":["status",{"from":"peer","media":{"audio":true},"remoteConnections":[]}]}}"#;
        match parse_frame(room) {
            Some(LiveEvent::WebRtc(frame)) => {
                assert_eq!(frame.scope, WebRtcScope::Room("ROOM".into()));
                assert_eq!(frame.kind, "status");
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn ice_state_text_matches_update_remote_items() {
        assert_eq!(ice_state_text("checking"), ("Connecting...", false));
        assert_eq!(ice_state_text("connected"), ("Connected", true));
        assert_eq!(ice_state_text("completed"), ("Connected", true));
        assert_eq!(ice_state_text("failed"), ("Failed", false));
    }
}
