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
//! and `notifyRoom` writes `stream-notify-room` for `status`. This module
//! decides when an offer, an answer, or a candidate is required. The peer
//! connection that produces the SDP lives in the UI crate. `description` and
//! `candidate` keep the 0.74.3 shape. `broadcastStatus`'s interval is commented
//! out, so status is not sent on a timer.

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

/// `getPeerConnection` + `createOffer` after `onRemoteJoin`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OfferRequest {
    pub room: String,
    pub to: String,
    /// `peerConnection.createdAt`, sent as `description.ts`.
    pub created_at: i64,
    /// `data.monitor === true` uses `OfferToReceiveAudio` / `OfferToReceiveVideo`.
    pub monitor: bool,
    pub remote_media: Option<MediaFlags>,
    pub send_audio: bool,
    pub send_video: bool,
}

/// `onRemoteOffer`: `setRemoteDescription` then `createAnswer`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AnswerRequest {
    pub room: String,
    pub from: String,
    pub created_at: i64,
    pub sdp: String,
    pub sdp_type: String,
}

/// A remote `description` whose `type` is not `offer`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteAnswer {
    pub room: String,
    pub from: String,
    pub sdp: String,
    pub sdp_type: String,
}

/// `addIceCandidate` for a `candidate` event addressed to us.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteCandidate {
    pub room: String,
    pub from: String,
    pub candidate: String,
    pub sdp_mid: String,
    pub sdp_m_line_index: i64,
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
    /// `getLocalUserMedia` succeeded and the preview should start.
    EnsureCapture {
        room: String,
        audio: bool,
        video: bool,
    },
    NeedOffer(OfferRequest),
    NeedAnswer(AnswerRequest),
    ApplyAnswer(RemoteAnswer),
    ApplyCandidate(RemoteCandidate),
    /// `stopPeerConnection`.
    ClosePeer { room: String, peer: String },
    /// `stop` / `stopAllPeerConnections` for one room.
    StopMedia { room: String },
    /// `audioTrack.enabled`, without a new `getUserMedia`.
    TrackAudio { room: String, on: bool },
    /// `videoTrack.enabled`, without a new `getUserMedia`.
    TrackVideo { room: String, on: bool },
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
struct PeerSlot {
    id: String,
    /// `Date.now()` when `getPeerConnection` created this peer.
    created_wall: i64,
    created: Instant,
    /// `signalingState`. `onRemoteJoin` compares it to `'checking'`, which is
    /// never a signaling state, so a join always replaces the peer.
    signaling: String,
    ice: String,
    has_stream: bool,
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
    peers: Vec<PeerSlot>,
    /// Set when ICE goes `disconnected` or `closed` and no peer remains.
    alone_at: Option<Instant>,
    saw_disconnect: bool,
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
            alone_at: None,
            saw_disconnect: false,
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

    pub fn peers(&self) -> Vec<String> {
        self.peers.iter().map(|peer| peer.id.clone()).collect()
    }

    /// `$auto`, `$self`, or a remote id. The main picture follows this.
    pub fn main_target(&self) -> &str {
        &self.main_video
    }

    pub fn signaling(&self, id: &str) -> &str {
        self.peers
            .iter()
            .find(|peer| peer.id == id)
            .map(|peer| peer.signaling.as_str())
            .unwrap_or("")
    }

    pub fn ice(&self, id: &str) -> &str {
        self.peers
            .iter()
            .find(|peer| peer.id == id)
            .map(|peer| peer.ice.as_str())
            .unwrap_or("")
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
        let fresh = !self.has_local_stream;
        let captured = self.capture();
        self.active = true;
        let mut effects = Vec::new();
        if fresh && captured {
            effects.push(self.ensure_capture());
        }
        effects.push(self.emit_users("call", None));
        effects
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
        let fresh = !self.has_local_stream;
        let captured = self.capture();
        self.remote_monitoring = input.monitor == Some(true);
        self.active = true;
        let mut effects = Vec::new();
        if fresh && captured {
            effects.push(self.ensure_capture());
        }
        effects.push(self.emit_join(&input));
        effects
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
    pub fn decline(&mut self) -> Vec<CallEffect> {
        self.stop()
    }

    pub fn stop(&mut self) -> Vec<CallEffect> {
        let room = self.room.clone();
        let stop_media = self.active || self.has_local_stream || !self.peers.is_empty();
        self.active = false;
        self.remote_monitoring = false;
        self.has_local_stream = false;
        self.local_url = LocalUrl::Unset;
        self.peers.clear();
        self.remote_items.clear();
        self.alone_at = None;
        self.saw_disconnect = false;
        if stop_media {
            vec![CallEffect::StopMedia { room }]
        } else {
            Vec::new()
        }
    }

    pub fn set_audio_enabled(&mut self, enabled: bool) -> Vec<CallEffect> {
        if !self.has_local_stream {
            return Vec::new();
        }
        if enabled && !self.media.audio {
            return self.renegotiate_media(true, self.media.video);
        }
        self.audio_enabled = enabled;
        vec![CallEffect::TrackAudio {
            room: self.room.clone(),
            on: enabled,
        }]
    }

    pub fn set_video_enabled(&mut self, enabled: bool) -> Vec<CallEffect> {
        if !self.has_local_stream {
            return Vec::new();
        }
        if enabled && !self.media.video {
            return self.renegotiate_media(self.media.audio, true);
        }
        self.video_enabled = enabled;
        vec![CallEffect::TrackVideo {
            room: self.room.clone(),
            on: enabled,
        }]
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
        let mut effects = Vec::new();
        for id in ids {
            if !self.peers.iter().any(|peer| peer.id == id) {
                effects.extend(self.on_remote_join(&json!({"from": id, "room": self.room})));
            }
        }
        effects
    }

    /// `setLocalDescription` finished. `have-local-offer` is what glare compares.
    pub fn note_local_offer(&mut self, peer: &str) {
        if let Some(slot) = self.peers.iter_mut().find(|slot| slot.id == peer) {
            slot.signaling = "have-local-offer".into();
        }
    }

    /// Answer applied, or our answer was set. `signalingState` returns to `stable`.
    pub fn note_stable(&mut self, peer: &str) {
        if let Some(slot) = self.peers.iter_mut().find(|slot| slot.id == peer) {
            slot.signaling = "stable".into();
        }
    }

    /// `iceconnectionstatechange`. `disconnected` and `closed` stop that peer.
    pub fn note_ice(&mut self, peer: &str, state: &str, now: Instant) -> Vec<CallEffect> {
        let Some(slot) = self.peers.iter_mut().find(|slot| slot.id == peer) else {
            return Vec::new();
        };
        slot.ice = state.to_string();
        let gone = state == "disconnected" || state == "closed";
        self.refresh_items();
        if !gone {
            return Vec::new();
        }
        let room = self.room.clone();
        self.peers.retain(|slot| slot.id != peer);
        self.refresh_items();
        self.saw_disconnect = true;
        if self.peers.is_empty() {
            self.alone_at = Some(now);
        }
        vec![CallEffect::ClosePeer {
            room,
            peer: peer.to_string(),
        }]
    }

    /// `addstream` put a remote `MediaStream` on this peer.
    pub fn note_remote_stream(&mut self, peer: &str) {
        if let Some(slot) = self.peers.iter_mut().find(|slot| slot.id == peer) {
            slot.has_stream = true;
        }
        self.refresh_items();
    }

    /// `checkPeerConnections`: drop a peer that is not connected after 5 seconds.
    /// After `disconnected`/`closed` emptied the map, `stop()` runs 3 seconds later.
    pub fn reap(&mut self, now: Instant) -> Vec<CallEffect> {
        let stale: Vec<String> = self
            .peers
            .iter()
            .filter(|peer| {
                peer.ice != "connected"
                    && peer.ice != "completed"
                    && now.duration_since(peer.created) >= Duration::from_secs(5)
            })
            .map(|peer| peer.id.clone())
            .collect();
        let mut effects = Vec::new();
        if !stale.is_empty() {
            let room = self.room.clone();
            self.peers.retain(|peer| !stale.iter().any(|id| id == &peer.id));
            self.refresh_items();
            for peer in stale {
                effects.push(CallEffect::ClosePeer {
                    room: room.clone(),
                    peer,
                });
            }
        }
        if self.peers.is_empty() {
            if self.saw_disconnect
                && self.active
                && self
                    .alone_at
                    .is_some_and(|at| now.duration_since(at) >= Duration::from_secs(3))
            {
                effects.extend(self.stop());
            }
        } else {
            self.alone_at = None;
        }
        effects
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
        // `signalingState !== 'checking'` is always true: `'checking'` is an
        // ICE state. 0.74.3 therefore replaces the peer on every join.
        self.peers.retain(|peer| peer.id != from);
        let (to, created_at) = self.insert_peer(from);
        self.alone_at = None;
        let monitor = data.get("monitor").and_then(|value| value.as_bool()) == Some(true);
        let remote_media = data.get("media").map(|value| media_from(Some(value)));
        vec![CallEffect::NeedOffer(OfferRequest {
            room: self.room.clone(),
            to,
            created_at,
            monitor,
            remote_media,
            send_audio: self.media.audio,
            send_video: self.media.video,
        })]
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
        let Some(from) = data.get("from").and_then(|value| value.as_str()) else {
            return Vec::new();
        };
        if from.is_empty() {
            return Vec::new();
        }
        let candidate = data
            .pointer("/candidate/candidate")
            .and_then(|value| value.as_str())
            .unwrap_or("")
            .to_string();
        if candidate.is_empty() {
            return Vec::new();
        }
        let sdp_mid = data
            .pointer("/candidate/sdpMid")
            .and_then(|value| value.as_str())
            .unwrap_or("")
            .to_string();
        let sdp_m_line_index = data
            .pointer("/candidate/sdpMLineIndex")
            .and_then(|value| value.as_i64())
            .unwrap_or(0);
        vec![CallEffect::ApplyCandidate(RemoteCandidate {
            room: self.room.clone(),
            from: from.to_string(),
            candidate,
            sdp_mid,
            sdp_m_line_index,
        })]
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
        let kind = data.get("type").and_then(|value| value.as_str()).unwrap_or("");
        if kind == "offer" {
            return self.on_remote_offer(data);
        }
        self.apply_remote_answer(data)
    }

    /// `onRemoteOffer`. A local offer older than `data.ts` is replaced.
    fn on_remote_offer(&mut self, data: &Value) -> Vec<CallEffect> {
        let Some(from) = data.get("from").and_then(|value| value.as_str()) else {
            return Vec::new();
        };
        if from.is_empty() || from == self.self_id {
            return Vec::new();
        }
        let ts = data.get("ts").and_then(|value| value.as_i64()).unwrap_or(0);
        let sdp = json_sdp(data);
        if sdp.is_empty() {
            return Vec::new();
        }
        let sdp_type = data
            .pointer("/description/type")
            .and_then(|value| value.as_str())
            .unwrap_or("offer")
            .to_string();
        let reset = self
            .peers
            .iter()
            .find(|peer| peer.id == from)
            .map(|peer| {
                (peer.signaling == "have-local-offer" || peer.signaling == "stable")
                    && peer.created_wall < ts
            })
            .unwrap_or(true);
        if reset {
            self.peers.retain(|peer| peer.id != from);
            self.insert_peer(from);
        }
        let created_at = {
            let Some(slot) = self.peers.iter_mut().find(|peer| peer.id == from) else {
                return Vec::new();
            };
            if slot.ice != "new" {
                return Vec::new();
            }
            slot.signaling = "have-remote-offer".into();
            slot.created_wall
        };
        vec![CallEffect::NeedAnswer(AnswerRequest {
            room: self.room.clone(),
            from: from.to_string(),
            created_at,
            sdp,
            sdp_type,
        })]
    }

    fn apply_remote_answer(&mut self, data: &Value) -> Vec<CallEffect> {
        let Some(from) = data.get("from").and_then(|value| value.as_str()) else {
            return Vec::new();
        };
        if from.is_empty() {
            return Vec::new();
        }
        let sdp = json_sdp(data);
        if sdp.is_empty() {
            return Vec::new();
        }
        let sdp_type = data
            .pointer("/description/type")
            .and_then(|value| value.as_str())
            .unwrap_or("answer")
            .to_string();
        if let Some(slot) = self.peers.iter_mut().find(|peer| peer.id == from) {
            slot.signaling = "stable".into();
        }
        vec![CallEffect::ApplyAnswer(RemoteAnswer {
            room: self.room.clone(),
            from: from.to_string(),
            sdp,
            sdp_type,
        })]
    }

    fn insert_peer(&mut self, id: &str) -> (String, i64) {
        let created_wall = wall_ms();
        let owned = id.to_string();
        self.peers.push(PeerSlot {
            id: owned.clone(),
            created_wall,
            created: Instant::now(),
            signaling: "stable".into(),
            ice: "new".into(),
            has_stream: false,
        });
        (owned, created_wall)
    }

    fn refresh_items(&mut self) {
        self.remote_items = self
            .peers
            .iter()
            .filter(|peer| peer.has_stream)
            .map(|peer| {
                let (text, connected) = ice_state_text(&peer.ice);
                RemoteItem {
                    id: peer.id.clone(),
                    state: peer.ice.clone(),
                    state_text: text.to_string(),
                    connected,
                }
            })
            .collect();
    }

    fn ensure_capture(&self) -> CallEffect {
        CallEffect::EnsureCapture {
            room: self.room.clone(),
            audio: self.media.audio,
            video: self.media.video,
        }
    }

    /// Enabling a track the current `media` does not have deletes the stream,
    /// captures again, and joins. The old peers are closed first.
    fn renegotiate_media(&mut self, audio: bool, video: bool) -> Vec<CallEffect> {
        let room = self.room.clone();
        self.has_local_stream = false;
        self.media.audio = audio;
        self.media.video = video;
        let _captured = self.capture();
        self.peers.clear();
        self.remote_items.clear();
        let mut effects = vec![CallEffect::StopMedia { room }];
        effects.extend(self.join_call(JoinInput::default()));
        effects
    }

    /// `getLocalUserMedia`. An existing stream returns immediately.
    /// Desktop capture stops at the extension check (Electron is neither
    /// Chrome nor Firefox). The preview URL is [`LOCAL_PREVIEW`] so the panel
    /// opens before the first camera frame is drawn.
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

fn wall_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as i64)
        .unwrap_or(0)
}

fn json_sdp(data: &Value) -> String {
    data.pointer("/description/sdp")
        .and_then(|value| value.as_str())
        .unwrap_or("")
        .to_string()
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

/// An answer omits `media`. `onRemoteOffer` does not put it on the object.
pub fn answer_description_payload(
    from: &str,
    room: &str,
    to: &str,
    ts: i64,
    sdp: &str,
    sdp_type: &str,
) -> Value {
    json!({
        "to": to,
        "type": "answer",
        "ts": ts,
        "description": {"sdp": sdp, "type": sdp_type},
        "from": from,
        "room": room,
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
        assert!(emitted(&effects).is_empty());
        let CallEffect::NeedOffer(offer) = &effects[0] else {
            panic!("expected an offer request");
        };
        assert_eq!(offer.to, "peer");
        assert_eq!(offer.room, "ROOM");
        assert!(!offer.monitor);
        assert!(offer.send_video);
        assert_eq!(call.peers(), ["peer".to_string()]);
        assert_eq!(call.signaling("peer"), "stable");
        call.note_local_offer("peer");
        assert_eq!(call.signaling("peer"), "have-local-offer");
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
        assert_eq!(
            call.set_audio_enabled(false),
            vec![CallEffect::TrackAudio {
                room: "ROOM".into(),
                on: false
            }]
        );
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
    fn offer_answer_and_candidate_follow_the_peer_connection() {
        let mut call = CallSession::new("me", "ROOM");
        let _ = call.start_call(MediaFlags::video_call());
        let join = json!({"from": "peer", "room": "ROOM", "media": {"audio": true, "video": true}});
        let effects = call.on_user("join", &join, "ada", "general", "c");
        let CallEffect::NeedOffer(offer) = &effects[0] else {
            panic!("expected an offer request");
        };
        let created = offer.created_at;
        call.note_local_offer("peer");
        let offer_body = description_payload(&DescriptionParts {
            from: "me",
            room: "ROOM",
            to: "peer",
            kind: "offer",
            ts: created,
            media: call.media(),
            sdp: "v=0",
            sdp_type: "offer",
        });
        let sent = user_outbound("peer", "description", &offer_body);
        assert_eq!(sent.params[1], "description");
        assert_eq!(offer_body["media"]["video"], true);
        assert!(offer_body.get("monitor").is_none());

        let answer = answer_description_payload("peer", "ROOM", "me", created, "v=answer", "answer");
        assert!(answer.get("media").is_none());
        assert_eq!(answer["type"], "answer");
        let applied = call.on_user("description", &answer, "ada", "general", "c");
        let CallEffect::ApplyAnswer(remote) = &applied[0] else {
            panic!("expected an answer");
        };
        assert_eq!(remote.sdp, "v=answer");
        assert_eq!(call.signaling("peer"), "stable");

        let candidate = candidate_payload("peer", "ROOM", "me", "a=candidate:1", "0", 0);
        let effects = call.on_user("candidate", &candidate, "ada", "general", "c");
        let CallEffect::ApplyCandidate(got) = &effects[0] else {
            panic!("expected a candidate");
        };
        assert_eq!(got.candidate, "a=candidate:1");
        assert_eq!(got.sdp_mid, "0");
        assert_eq!(got.sdp_m_line_index, 0);
        let other = candidate_payload("peer", "ROOM", "someone", "a=candidate:2", "0", 0);
        assert!(call
            .on_user("candidate", &other, "ada", "general", "c")
            .is_empty());
    }

    #[test]
    fn an_older_offer_is_ignored_once_ice_has_left_new() {
        let mut call = CallSession::new("me", "ROOM");
        let _ = call.start_call(MediaFlags::audio_call());
        let join = json!({"from": "peer", "room": "ROOM"});
        let _ = call.on_user("join", &join, "ada", "general", "c");
        call.note_local_offer("peer");
        let _ = call.note_ice("peer", "checking", now());
        assert_eq!(call.ice("peer"), "checking");
        let stale = json!({
            "from": "peer",
            "to": "me",
            "room": "ROOM",
            "type": "offer",
            "ts": 1,
            "description": {"sdp": "v=0", "type": "offer"}
        });
        assert!(call
            .on_user("description", &stale, "ada", "general", "c")
            .is_empty());

        let fresh = json!({
            "from": "peer",
            "to": "me",
            "room": "ROOM",
            "type": "offer",
            "ts": 9_000_000_000_000_i64,
            "media": {"audio": true, "video": true},
            "description": {"sdp": "v=new", "type": "offer"}
        });
        let effects = call.on_user("description", &fresh, "ada", "general", "c");
        let CallEffect::NeedAnswer(answer) = &effects[0] else {
            panic!("expected a replacement answer");
        };
        assert_eq!(answer.sdp, "v=new");
        assert_eq!(call.ice("peer"), "new");
        assert_eq!(call.signaling("peer"), "have-remote-offer");
    }

    #[test]
    fn a_peer_that_never_connects_is_closed_after_five_seconds() {
        let mut call = CallSession::new("me", "ROOM");
        let _ = call.start_call(MediaFlags::video_call());
        let join = json!({"from": "peer", "room": "ROOM", "monitor": true, "media": {"audio": true}});
        let effects = call.on_user("join", &join, "ada", "general", "c");
        let CallEffect::NeedOffer(offer) = &effects[0] else {
            panic!("expected an offer");
        };
        assert!(offer.monitor);
        assert_eq!(offer.remote_media.as_ref().map(|media| media.audio), Some(true));
        let start = now();
        assert!(call.reap(start).is_empty());
        let closed = call.reap(start + Duration::from_secs(5));
        assert_eq!(
            closed,
            vec![CallEffect::ClosePeer {
                room: "ROOM".into(),
                peer: "peer".into()
            }]
        );
        assert!(call.peers().is_empty());
        call.note_remote_stream("peer");
        assert!(call.remote_items().is_empty());
    }

    #[test]
    fn disconnect_then_three_seconds_stops_the_call() {
        let mut call = CallSession::new("me", "ROOM");
        let _ = call.start_call(MediaFlags::video_call());
        let _ = call.on_user(
            "join",
            &json!({"from": "peer", "room": "ROOM"}),
            "ada",
            "general",
            "c",
        );
        call.note_remote_stream("peer");
        let _ = call.note_ice("peer", "connected", now());
        assert_eq!(call.remote_items().len(), 1);
        assert!(call.remote_items()[0].connected);
        let start = now();
        let closed = call.note_ice("peer", "disconnected", start);
        assert_eq!(
            closed,
            vec![CallEffect::ClosePeer {
                room: "ROOM".into(),
                peer: "peer".into()
            }]
        );
        assert!(call.reap(start + Duration::from_secs(2)).is_empty());
        let stopped = call.reap(start + Duration::from_secs(3));
        assert!(stopped
            .iter()
            .any(|effect| matches!(effect, CallEffect::StopMedia { room } if room == "ROOM")));
        assert!(!call.active());
        assert_eq!(call.local_url(), &LocalUrl::Unset);
    }

    #[test]
    fn ice_state_text_matches_update_remote_items() {
        assert_eq!(ice_state_text("checking"), ("Connecting...", false));
        assert_eq!(ice_state_text("connected"), ("Connected", true));
        assert_eq!(ice_state_text("completed"), ("Connected", true));
        assert_eq!(ice_state_text("failed"), ("Failed", false));
    }
}
