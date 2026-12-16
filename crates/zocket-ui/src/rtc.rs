#![cfg_attr(not(feature = "rtc"), allow(dead_code))]

//! `RTCPeerConnection` for a 0.74.3 call.
//!
//! `zocket-protocol` decides when an offer, an answer, or a candidate is
//! required. This module owns the peer connection (`webrtc` crate), the
//! camera and microphone, and the pictures drawn in the call panel.
//! Capture uses the same ffmpeg devices as a video message. Video is VP8.
//! Audio is PCMU, which the offer lists so the answer does not pick Opus.
//! Mute sends silence. Turning the camera off stops video frames.

use std::sync::{Mutex, OnceLock};

use zocket_protocol::{AnswerRequest, OfferRequest, RemoteAnswer, RemoteCandidate};

pub(crate) enum Job {
    Ensure {
        room: String,
        audio: bool,
        video: bool,
        ice: String,
    },
    Offer {
        request: OfferRequest,
        ice: String,
    },
    Answer {
        request: AnswerRequest,
        ice: String,
    },
    ApplyAnswer(RemoteAnswer),
    Candidate(RemoteCandidate),
    ClosePeer {
        room: String,
        peer: String,
    },
    StopRoom {
        room: String,
    },
    TrackAudio {
        on: bool,
    },
    TrackVideo {
        on: bool,
    },
    Shutdown,
}

pub(crate) enum RtcEvent {
    Description {
        room: String,
        peer: String,
        kind: String,
        sdp: String,
        sdp_type: String,
        ts: i64,
    },
    Candidate {
        room: String,
        peer: String,
        candidate: String,
        sdp_mid: String,
        sdp_m_line_index: i64,
    },
    Ice {
        room: String,
        peer: String,
        state: String,
    },
    RemoteStream {
        room: String,
        peer: String,
    },
}

pub(crate) struct Pictures {
    pub local: Option<slint::Image>,
    pub main: Option<slint::Image>,
    pub tiles: Vec<(String, slint::Image)>,
}

/// A 16×16 black VP8 keyframe (`ffmpeg -c:v libvpx -f ivf -frames:v 1`).
const BLACK_VP8: &[u8] = &[
    0x10, 0x02, 0x00, 0x9d, 0x01, 0x2a, 0x10, 0x00, 0x10, 0x00, 0x00, 0x47, 0x08, 0x85, 0x85, 0x88,
    0x99, 0x84, 0x88, 0x02, 0x02, 0x00, 0x0c, 0x0d, 0x60, 0x00, 0xfe, 0xff, 0xab, 0x50, 0x80,
];

/// Width and height from a VP8 keyframe header. Interframes return `None`.
pub(crate) fn vp8_key_size(frame: &[u8]) -> Option<(u16, u16)> {
    if frame.len() < 10 || frame[0] & 1 != 0 {
        return None;
    }
    if frame[3] != 0x9d || frame[4] != 0x01 || frame[5] != 0x2a {
        return None;
    }
    let width = u16::from_le_bytes([frame[6], frame[7]]) & 0x3fff;
    let height = u16::from_le_bytes([frame[8], frame[9]]) & 0x3fff;
    if width == 0 || height == 0 {
        None
    } else {
        Some((width, height))
    }
}

struct Pixels {
    w: u32,
    h: u32,
    rgba: Vec<u8>,
}

struct Shown {
    local: Option<Pixels>,
    remote: std::collections::HashMap<(String, String), Pixels>,
    gen: u64,
}

impl Shown {
    fn new() -> Self {
        Self {
            local: None,
            remote: std::collections::HashMap::new(),
            gen: 0,
        }
    }
}

struct BlitKey {
    gen: u64,
    room: String,
    main: String,
}

fn shown() -> &'static Mutex<Shown> {
    static SHOWN: OnceLock<Mutex<Shown>> = OnceLock::new();
    SHOWN.get_or_init(|| Mutex::new(Shown::new()))
}

fn store_local(frame: Pixels) {
    if let Ok(mut shown) = shown().lock() {
        shown.local = Some(frame);
        shown.gen = shown.gen.wrapping_add(1);
    }
}

fn store_remote(room: &str, peer: &str, frame: Pixels) {
    if let Ok(mut shown) = shown().lock() {
        shown
            .remote
            .insert((room.to_string(), peer.to_string()), frame);
        shown.gen = shown.gen.wrapping_add(1);
    }
}

fn to_image(frame: &Pixels) -> Option<slint::Image> {
    if frame.w == 0 || frame.h == 0 || frame.rgba.len() != frame.w as usize * frame.h as usize * 4
    {
        return None;
    }
    let buffer = slint::SharedPixelBuffer::clone_from_slice(&frame.rgba, frame.w, frame.h);
    Some(slint::Image::from_rgba8(buffer))
}

pub(crate) fn picture_gen() -> u64 {
    shown()
        .lock()
        .map(|shown| shown.gen)
        .unwrap_or(0)
}

pub(crate) fn take_pictures(room: &str, main: &str) -> Option<Pictures> {
    #[cfg(not(feature = "rtc"))]
    {
        let _ = (room, main);
        return None;
    }
    #[cfg(feature = "rtc")]
    {
        let mut key = BLIT.lock().unwrap_or_else(|err| err.into_inner());
        let shown = shown().lock().unwrap_or_else(|err| err.into_inner());
        if key.gen == shown.gen && key.room == room && key.main == main {
            return None;
        }
        key.gen = shown.gen;
        key.room = room.to_string();
        key.main = main.to_string();
        let local = shown.local.as_ref().and_then(to_image);
        let main_image = if main == "$self" || (main == "$auto" && shown.remote.is_empty()) {
            local.clone()
        } else if main == "$auto" {
            shown
                .remote
                .iter()
                .find(|((item_room, _), _)| item_room == room)
                .and_then(|(_, frame)| to_image(frame))
                .or_else(|| local.clone())
        } else {
            shown
                .remote
                .get(&(room.to_string(), main.to_string()))
                .and_then(to_image)
                .or_else(|| local.clone())
        };
        let tiles = shown
            .remote
            .iter()
            .filter(|((item_room, _), _)| item_room == room)
            .filter_map(|((_, peer), frame)| to_image(frame).map(|image| (peer.clone(), image)))
            .collect();
        Some(Pictures {
            local,
            main: main_image,
            tiles,
        })
    }
}

#[cfg(feature = "rtc")]
static BLIT: std::sync::LazyLock<Mutex<BlitKey>> = std::sync::LazyLock::new(|| {
    Mutex::new(BlitKey {
        gen: u64::MAX,
        room: String::new(),
        main: String::new(),
    })
});

#[cfg(not(feature = "rtc"))]
pub(crate) fn submit(_job: Job) {}

#[cfg(not(feature = "rtc"))]
pub(crate) fn poll_events() -> Vec<RtcEvent> {
    Vec::new()
}

#[cfg(not(feature = "rtc"))]
pub(crate) fn shutdown() {}

#[cfg(feature = "rtc")]
mod engine {
    use std::collections::HashMap;
    use std::io::{Read, Write};
    use std::process::{Child, Command, Stdio};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex, OnceLock};
    use std::time::Duration;

    use bytes::Bytes;
    use tokio::sync::{broadcast, mpsc, watch};
    use webrtc::api::interceptor_registry::register_default_interceptors;
    use webrtc::api::media_engine::{MediaEngine, MIME_TYPE_PCMU, MIME_TYPE_VP8};
    use webrtc::api::setting_engine::SettingEngine;
    use webrtc::api::APIBuilder;
    use webrtc::ice_transport::ice_candidate::{RTCIceCandidate, RTCIceCandidateInit};
    use webrtc::ice_transport::ice_connection_state::RTCIceConnectionState;
    use webrtc::ice_transport::ice_credential_type::RTCIceCredentialType;
    use webrtc::ice_transport::ice_server::RTCIceServer;
    use webrtc::interceptor::registry::Registry;
    use webrtc::media::Sample;
    use webrtc::peer_connection::configuration::RTCConfiguration;
    use webrtc::peer_connection::sdp::sdp_type::RTCSdpType;
    use webrtc::peer_connection::sdp::session_description::RTCSessionDescription;
    use webrtc::peer_connection::RTCPeerConnection;
    use webrtc::rtp::packetizer::Depacketizer;
    use webrtc::rtp_transceiver::rtp_codec::{
        RTCRtpCodecCapability, RTCRtpCodecParameters, RTPCodecType,
    };
    use webrtc::rtp_transceiver::rtp_transceiver_direction::RTCRtpTransceiverDirection;
    use webrtc::rtp_transceiver::RTCRtpTransceiverInit;
    use webrtc::track::track_local::track_local_static_sample::TrackLocalStaticSample;
    use webrtc::track::track_local::TrackLocal;
    use zocket_protocol::{parse_ice_servers, AnswerRequest, OfferRequest, RemoteAnswer, RemoteCandidate};

    use super::{store_local, store_remote, vp8_key_size, Job, RtcEvent, BLACK_VP8};

    struct Peer {
        pc: Arc<RTCPeerConnection>,
        stop: watch::Sender<bool>,
        remote_set: bool,
        pending: Vec<RTCIceCandidateInit>,
        /// `a=mid` lines from the local description. `to_json` in webrtc 0.11
        /// always reports mid `""` and index 0, so the browser would attach
        /// every candidate to the first m-line.
        mids: Arc<Mutex<LineMids>>,
    }

    struct LineMids {
        lines: Vec<(String, u16)>,
        pending: Vec<String>,
    }

    struct MediaPlan {
        send_audio: bool,
        send_video: bool,
        monitor: bool,
        recv_audio: Option<bool>,
        recv_video: Option<bool>,
    }

    struct Capture {
        children: Vec<Child>,
        stop: watch::Sender<bool>,
        preview: std::path::PathBuf,
    }

    struct Hub {
        ice: Vec<RTCIceServer>,
        peers: HashMap<(String, String), Peer>,
        rooms: std::collections::HashSet<String>,
        capture: Option<Capture>,
        audio_tx: broadcast::Sender<Bytes>,
        video_tx: broadcast::Sender<Bytes>,
        audio_live: Arc<AtomicBool>,
        video_live: Arc<AtomicBool>,
        audio_on: Arc<AtomicBool>,
        video_on: Arc<AtomicBool>,
        want_audio: bool,
        want_video: bool,
        events: std::sync::mpsc::Sender<RtcEvent>,
        silence: Option<watch::Sender<bool>>,
    }

    struct Engine {
        tx: mpsc::UnboundedSender<Job>,
        events: Mutex<std::sync::mpsc::Receiver<RtcEvent>>,
    }

    pub(crate) fn submit(job: Job) {
        if let Some(engine) = engine() {
            let _ = engine.tx.send(job);
        }
    }

    pub(crate) fn poll_events() -> Vec<RtcEvent> {
        let Some(engine) = engine() else {
            return Vec::new();
        };
        let Ok(events) = engine.events.lock() else {
            return Vec::new();
        };
        events.try_iter().collect()
    }

    pub(crate) fn shutdown() {
        if engine_slot().get().is_some() {
            submit(Job::Shutdown);
        }
    }

    fn engine_slot() -> &'static OnceLock<Engine> {
        static ENGINE: OnceLock<Engine> = OnceLock::new();
        &ENGINE
    }

    fn engine() -> Option<&'static Engine> {
        if let Some(engine) = engine_slot().get() {
            return Some(engine);
        }
        let (tx, rx) = mpsc::unbounded_channel();
        let (ev_tx, ev_rx) = std::sync::mpsc::channel();
        let started = std::thread::Builder::new()
            .name("zocket-rtc".into())
            .spawn(move || {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build();
                let Ok(runtime) = runtime else {
                    return;
                };
                runtime.block_on(serve(rx, ev_tx));
            })
            .is_ok();
        if !started {
            return None;
        }
        Some(engine_slot().get_or_init(|| Engine {
            tx,
            events: Mutex::new(ev_rx),
        }))
    }

    async fn serve(mut jobs: mpsc::UnboundedReceiver<Job>, events: std::sync::mpsc::Sender<RtcEvent>) {
        let mut hub = Hub::new(events);
        hub.spawn_silence();
        while let Some(job) = jobs.recv().await {
            hub.handle(job).await;
        }
        hub.stop_all().await;
    }

    impl Hub {
        fn new(events: std::sync::mpsc::Sender<RtcEvent>) -> Self {
            let (audio_tx, _) = broadcast::channel(32);
            let (video_tx, _) = broadcast::channel(8);
            Self {
                ice: Vec::new(),
                peers: HashMap::new(),
                rooms: std::collections::HashSet::new(),
                capture: None,
                audio_tx,
                video_tx,
                audio_live: Arc::new(AtomicBool::new(false)),
                video_live: Arc::new(AtomicBool::new(false)),
                audio_on: Arc::new(AtomicBool::new(true)),
                video_on: Arc::new(AtomicBool::new(true)),
                want_audio: false,
                want_video: false,
                events,
                silence: None,
            }
        }

        fn spawn_silence(&mut self) {
            if self.silence.is_some() {
                return;
            }
            let (stop, mut stopped) = watch::channel(false);
            let tx = self.audio_tx.clone();
            let live = self.audio_live.clone();
            self.silence = Some(stop);
            tokio::spawn(async move {
                let mut tick = tokio::time::interval(Duration::from_millis(20));
                let silence = Bytes::from_static(&[0xFF; 160]);
                loop {
                    tokio::select! {
                        _ = stopped.changed() => {
                            if *stopped.borrow() {
                                break;
                            }
                        }
                        _ = tick.tick() => {
                            if !live.load(Ordering::Relaxed) {
                                let _ = tx.send(silence.clone());
                            }
                        }
                    }
                }
            });
        }

        async fn handle(&mut self, job: Job) {
            match job {
                Job::Shutdown => self.stop_all().await,
                Job::Ensure {
                    room,
                    audio,
                    video,
                    ice,
                } => {
                    self.spawn_silence();
                    self.set_ice(&ice);
                    self.rooms.insert(room);
                    self.want_audio = audio;
                    self.want_video = video;
                    self.audio_on.store(audio, Ordering::Relaxed);
                    self.video_on.store(video, Ordering::Relaxed);
                    self.restart_capture().await;
                }
                Job::Offer { request, ice } => {
                    self.spawn_silence();
                    self.set_ice(&ice);
                    self.rooms.insert(request.room.clone());
                    self.open_offer(request).await;
                }
                Job::Answer { request, ice } => {
                    self.spawn_silence();
                    self.set_ice(&ice);
                    self.rooms.insert(request.room.clone());
                    self.open_answer(request).await;
                }
                Job::ApplyAnswer(answer) => self.apply_answer(answer).await,
                Job::Candidate(candidate) => self.add_candidate(candidate).await,
                Job::ClosePeer { room, peer } => {
                    if let Some(peer) = self.peers.remove(&(room, peer)) {
                        close_peer(peer).await;
                    }
                }
                Job::StopRoom { room } => self.stop_room(&room).await,
                Job::TrackAudio { on } => self.audio_on.store(on, Ordering::Relaxed),
                Job::TrackVideo { on } => self.video_on.store(on, Ordering::Relaxed),
            }
        }

        fn set_ice(&mut self, raw: &str) {
            self.ice = parse_ice_servers(raw)
                .into_iter()
                .map(|server| RTCIceServer {
                    urls: vec![server.urls],
                    username: server.username.unwrap_or_default(),
                    credential: server.credential.unwrap_or_default(),
                    credential_type: RTCIceCredentialType::Password,
                })
                .collect();
        }

        async fn restart_capture(&mut self) {
            self.stop_capture();
            let audio = self.want_audio;
            let video = self.want_video;
            let audio_tx = self.audio_tx.clone();
            let video_tx = self.video_tx.clone();
            let audio_live = self.audio_live.clone();
            let video_live = self.video_live.clone();
            let capture = tokio::task::spawn_blocking(move || {
                spawn_capture(audio, video, audio_tx, video_tx, audio_live, video_live)
            })
            .await
            .ok()
            .flatten();
            self.capture = capture;
        }

        fn stop_capture(&mut self) {
            self.audio_live.store(false, Ordering::Relaxed);
            self.video_live.store(false, Ordering::Relaxed);
            if let Some(capture) = self.capture.take() {
                drop_capture(capture);
            }
            if let Ok(mut shown) = super::shown().lock() {
                shown.local = None;
                shown.gen = shown.gen.wrapping_add(1);
            }
        }

        async fn stop_room(&mut self, room: &str) {
            self.rooms.remove(room);
            let gone: Vec<_> = self
                .peers
                .keys()
                .filter(|(item_room, _)| item_room == room)
                .cloned()
                .collect();
            for key in gone {
                if let Some(peer) = self.peers.remove(&key) {
                    close_peer(peer).await;
                }
            }
            if let Ok(mut shown) = super::shown().lock() {
                shown.remote.retain(|(item_room, _), _| item_room != room);
                shown.gen = shown.gen.wrapping_add(1);
            }
            if self.rooms.is_empty() {
                self.stop_capture();
            }
        }

        async fn stop_all(&mut self) {
            let peers = std::mem::take(&mut self.peers);
            for (_, peer) in peers {
                close_peer(peer).await;
            }
            self.stop_capture();
            if let Some(stop) = self.silence.take() {
                let _ = stop.send(true);
            }
        }

        async fn open_offer(&mut self, request: OfferRequest) {
            let key = (request.room.clone(), request.to.clone());
            if let Some(peer) = self.peers.remove(&key) {
                close_peer(peer).await;
            }
            let Some(peer) = self
                .make_peer(
                    &request.room,
                    &request.to,
                    MediaPlan {
                        send_audio: request.send_audio,
                        send_video: request.send_video,
                        monitor: request.monitor,
                        recv_audio: request.remote_media.as_ref().map(|media| media.audio),
                        recv_video: request.remote_media.as_ref().map(|media| media.video),
                    },
                )
                .await
            else {
                return;
            };
            let pc = peer.pc.clone();
            self.peers.insert(key, peer);
            let offer = match pc.create_offer(None).await {
                Ok(offer) => offer,
                Err(err) => {
                    eprintln!("webrtc offer: {err}");
                    return;
                }
            };
            if let Err(err) = pc.set_local_description(offer.clone()).await {
                eprintln!("webrtc local description: {err}");
                return;
            }
            let _ = self.events.send(RtcEvent::Description {
                room: request.room.clone(),
                peer: request.to.clone(),
                kind: "offer".into(),
                sdp: offer.sdp.clone(),
                sdp_type: sdp_type_name(offer.sdp_type),
                ts: request.created_at,
            });
            if let Some(peer) = self.peers.get(&(request.room.clone(), request.to.clone())) {
                note_mids(
                    &peer.mids,
                    &offer.sdp,
                    &self.events,
                    &request.room,
                    &request.to,
                );
            }
        }

        async fn open_answer(&mut self, request: AnswerRequest) {
            let key = (request.room.clone(), request.from.clone());
            if let Some(peer) = self.peers.remove(&key) {
                close_peer(peer).await;
            }
            let Some(peer) = self
                .make_peer(
                    &request.room,
                    &request.from,
                    MediaPlan {
                        send_audio: self.want_audio,
                        send_video: self.want_video,
                        monitor: false,
                        recv_audio: None,
                        recv_video: None,
                    },
                )
                .await
            else {
                return;
            };
            let desc = match RTCSessionDescription::offer(request.sdp) {
                Ok(desc) => desc,
                Err(err) => {
                    eprintln!("webrtc remote offer: {err}");
                    return;
                }
            };
            let pc = peer.pc.clone();
            if let Err(err) = pc.set_remote_description(desc).await {
                eprintln!("webrtc remote description: {err}");
                return;
            }
            let mut peer = peer;
            peer.remote_set = true;
            let pending = std::mem::take(&mut peer.pending);
            self.peers.insert(key, peer);
            flush_candidates(&pc, pending).await;
            let answer = match pc.create_answer(None).await {
                Ok(answer) => answer,
                Err(err) => {
                    eprintln!("webrtc answer: {err}");
                    return;
                }
            };
            if let Err(err) = pc.set_local_description(answer.clone()).await {
                eprintln!("webrtc local answer: {err}");
                return;
            }
            let _ = self.events.send(RtcEvent::Description {
                room: request.room.clone(),
                peer: request.from.clone(),
                kind: "answer".into(),
                sdp: answer.sdp.clone(),
                sdp_type: sdp_type_name(answer.sdp_type),
                ts: request.created_at,
            });
            if let Some(peer) = self.peers.get(&(request.room.clone(), request.from.clone())) {
                note_mids(
                    &peer.mids,
                    &answer.sdp,
                    &self.events,
                    &request.room,
                    &request.from,
                );
            }
        }

        async fn apply_answer(&mut self, answer: RemoteAnswer) {
            let key = (answer.room, answer.from);
            let desc = match answer.sdp_type.as_str() {
                "answer" => RTCSessionDescription::answer(answer.sdp),
                _ => RTCSessionDescription::offer(answer.sdp),
            };
            let Ok(desc) = desc else {
                return;
            };
            let Some(pc) = self.peers.get(&key).map(|peer| peer.pc.clone()) else {
                return;
            };
            if pc.set_remote_description(desc).await.is_err() {
                return;
            }
            let Some(peer) = self.peers.get_mut(&key) else {
                return;
            };
            peer.remote_set = true;
            let pending = std::mem::take(&mut peer.pending);
            flush_candidates(&pc, pending).await;
        }

        async fn add_candidate(&mut self, candidate: RemoteCandidate) {
            let init = RTCIceCandidateInit {
                candidate: candidate.candidate,
                sdp_mid: if candidate.sdp_mid.is_empty() {
                    None
                } else {
                    Some(candidate.sdp_mid)
                },
                sdp_mline_index: u16::try_from(candidate.sdp_m_line_index).ok(),
                username_fragment: None,
            };
            let key = (candidate.room, candidate.from);
            let pc = {
                let Some(peer) = self.peers.get_mut(&key) else {
                    return;
                };
                if !peer.remote_set {
                    if peer.pending.len() < 64 {
                        peer.pending.push(init);
                    }
                    return;
                }
                peer.pc.clone()
            };
            let _ = pc.add_ice_candidate(init).await;
        }

        async fn make_peer(
            &self,
            room: &str,
            peer_id: &str,
            plan: MediaPlan,
        ) -> Option<Peer> {
            let api = build_api().ok()?;
            let pc = api
                .new_peer_connection(RTCConfiguration {
                    ice_servers: self.ice.clone(),
                    ..Default::default()
                })
                .await
                .ok()?;
            let pc = Arc::new(pc);
            let (stop, stopped) = watch::channel(false);
            let mids = Arc::new(Mutex::new(LineMids {
                lines: Vec::new(),
                pending: Vec::new(),
            }));
            wire_peer(
                pc.clone(),
                room.to_string(),
                peer_id.to_string(),
                self.events.clone(),
                stopped,
                mids.clone(),
            )
            .await;
            let peer = Peer {
                pc: pc.clone(),
                stop,
                remote_set: false,
                pending: Vec::new(),
                mids,
            };
            if plan.send_audio && !plan.monitor {
                add_audio_track(
                    &pc,
                    self.audio_tx.subscribe(),
                    self.audio_on.clone(),
                    peer.stop.subscribe(),
                )
                .await;
            } else if plan.monitor && plan.recv_audio.unwrap_or(false) {
                let _ = pc
                    .add_transceiver_from_kind(
                        RTPCodecType::Audio,
                        Some(RTCRtpTransceiverInit {
                            direction: RTCRtpTransceiverDirection::Recvonly,
                            send_encodings: vec![],
                        }),
                    )
                    .await;
            }
            if plan.send_video && !plan.monitor {
                add_video_track(
                    &pc,
                    self.video_tx.subscribe(),
                    self.video_on.clone(),
                    self.video_live.clone(),
                    peer.stop.subscribe(),
                )
                .await;
            } else if plan.monitor && plan.recv_video.unwrap_or(false) {
                let _ = pc
                    .add_transceiver_from_kind(
                        RTPCodecType::Video,
                        Some(RTCRtpTransceiverInit {
                            direction: RTCRtpTransceiverDirection::Recvonly,
                            send_encodings: vec![],
                        }),
                    )
                    .await;
            }
            if !plan.monitor {
                if !plan.send_audio {
                    let _ = pc
                        .add_transceiver_from_kind(
                            RTPCodecType::Audio,
                            Some(RTCRtpTransceiverInit {
                                direction: RTCRtpTransceiverDirection::Recvonly,
                                send_encodings: vec![],
                            }),
                        )
                        .await;
                }
                if !plan.send_video {
                    let _ = pc
                        .add_transceiver_from_kind(
                            RTPCodecType::Video,
                            Some(RTCRtpTransceiverInit {
                                direction: RTCRtpTransceiverDirection::Recvonly,
                                send_encodings: vec![],
                            }),
                        )
                        .await;
                }
            }
            Some(peer)
        }
    }

    async fn close_peer(peer: Peer) {
        let _ = peer.stop.send(true);
        let _ = peer.pc.close().await;
    }

    async fn flush_candidates(pc: &RTCPeerConnection, pending: Vec<RTCIceCandidateInit>) {
        for init in pending {
            let _ = pc.add_ice_candidate(init).await;
        }
    }

    fn sdp_mids(sdp: &str) -> Vec<(String, u16)> {
        let mut index: Option<u16> = None;
        let mut lines = Vec::new();
        for line in sdp.lines() {
            let line = line.trim();
            if line.starts_with("m=") {
                index = Some(index.map(|value| value.saturating_add(1)).unwrap_or(0));
            } else if let Some(mid) = line.strip_prefix("a=mid:") {
                if let Some(index) = index {
                    lines.push((mid.trim().to_string(), index));
                }
            }
        }
        if lines.is_empty() {
            vec![("0".into(), 0)]
        } else {
            lines
        }
    }

    fn emit_candidates(
        events: &std::sync::mpsc::Sender<RtcEvent>,
        room: &str,
        peer: &str,
        candidate: &str,
        lines: &[(String, u16)],
    ) {
        for (mid, index) in lines {
            let _ = events.send(RtcEvent::Candidate {
                room: room.to_string(),
                peer: peer.to_string(),
                candidate: candidate.to_string(),
                sdp_mid: mid.clone(),
                sdp_m_line_index: i64::from(*index),
            });
        }
    }

    fn note_mids(
        slot: &Mutex<LineMids>,
        sdp: &str,
        events: &std::sync::mpsc::Sender<RtcEvent>,
        room: &str,
        peer: &str,
    ) {
        let lines = sdp_mids(sdp);
        let pending = {
            let Ok(mut guard) = slot.lock() else {
                return;
            };
            guard.lines.clone_from(&lines);
            std::mem::take(&mut guard.pending)
        };
        for candidate in pending {
            emit_candidates(events, room, peer, &candidate, &lines);
        }
    }

    fn sdp_type_name(kind: RTCSdpType) -> String {
        match kind {
            RTCSdpType::Offer => "offer".into(),
            RTCSdpType::Answer => "answer".into(),
            RTCSdpType::Pranswer => "pranswer".into(),
            RTCSdpType::Rollback => "rollback".into(),
            RTCSdpType::Unspecified => "offer".into(),
        }
    }

    fn ice_name(state: RTCIceConnectionState) -> &'static str {
        match state {
            RTCIceConnectionState::New => "new",
            RTCIceConnectionState::Checking => "checking",
            RTCIceConnectionState::Connected => "connected",
            RTCIceConnectionState::Completed => "completed",
            RTCIceConnectionState::Failed => "failed",
            RTCIceConnectionState::Disconnected => "disconnected",
            RTCIceConnectionState::Closed => "closed",
            RTCIceConnectionState::Unspecified => "new",
        }
    }

    fn build_api() -> Result<webrtc::api::API, webrtc::Error> {
        let mut media = MediaEngine::default();
        media.register_codec(
            RTCRtpCodecParameters {
                capability: RTCRtpCodecCapability {
                    mime_type: MIME_TYPE_PCMU.to_owned(),
                    clock_rate: 8000,
                    channels: 1,
                    sdp_fmtp_line: String::new(),
                    rtcp_feedback: vec![],
                },
                payload_type: 0,
                ..Default::default()
            },
            RTPCodecType::Audio,
        )?;
        media.register_codec(
            RTCRtpCodecParameters {
                capability: RTCRtpCodecCapability {
                    mime_type: MIME_TYPE_VP8.to_owned(),
                    clock_rate: 90000,
                    channels: 0,
                    sdp_fmtp_line: String::new(),
                    rtcp_feedback: vec![],
                },
                payload_type: 96,
                ..Default::default()
            },
            RTPCodecType::Video,
        )?;
        let registry = register_default_interceptors(Registry::new(), &mut media)?;
        let mut setting = SettingEngine::default();
        setting.set_ice_multicast_dns_mode(webrtc::ice::mdns::MulticastDnsMode::Disabled);
        Ok(APIBuilder::new()
            .with_media_engine(media)
            .with_interceptor_registry(registry)
            .with_setting_engine(setting)
            .build())
    }

    fn ivf_header(width: u16, height: u16) -> [u8; 32] {
        let mut header = [0u8; 32];
        header[0..4].copy_from_slice(b"DKIF");
        header[6..8].copy_from_slice(&32u16.to_le_bytes());
        header[8..12].copy_from_slice(b"VP80");
        header[12..14].copy_from_slice(&width.to_le_bytes());
        header[14..16].copy_from_slice(&height.to_le_bytes());
        header[16..20].copy_from_slice(&15u32.to_le_bytes());
        header[20..24].copy_from_slice(&1u32.to_le_bytes());
        header
    }

    async fn wire_peer(
        pc: Arc<RTCPeerConnection>,
        room: String,
        peer: String,
        events: std::sync::mpsc::Sender<RtcEvent>,
        mut stopped: watch::Receiver<bool>,
        mids: Arc<Mutex<LineMids>>,
    ) {
        let ice_events = events.clone();
        let ice_room = room.clone();
        let ice_peer = peer.clone();
        pc.on_ice_candidate(Box::new(move |candidate: Option<RTCIceCandidate>| {
            let events = ice_events.clone();
            let room = ice_room.clone();
            let peer = ice_peer.clone();
            let mids = mids.clone();
            Box::pin(async move {
                let Some(candidate) = candidate else {
                    return;
                };
                let Ok(init) = candidate.to_json() else {
                    return;
                };
                let lines = {
                    let Ok(mut slot) = mids.lock() else {
                        return;
                    };
                    if slot.lines.is_empty() {
                        slot.pending.push(init.candidate);
                        return;
                    }
                    slot.lines.clone()
                };
                emit_candidates(&events, &room, &peer, &init.candidate, &lines);
            })
        }));

        let state_events = events.clone();
        let state_room = room.clone();
        let state_peer = peer.clone();
        pc.on_ice_connection_state_change(Box::new(move |state| {
            let events = state_events.clone();
            let room = state_room.clone();
            let peer = state_peer.clone();
            Box::pin(async move {
                let _ = events.send(RtcEvent::Ice {
                    room,
                    peer,
                    state: ice_name(state).to_string(),
                });
            })
        }));

        let track_events = events.clone();
        let track_room = room.clone();
        let track_peer = peer.clone();
        pc.on_track(Box::new(move |track, _, _| {
            let events = track_events.clone();
            let room = track_room.clone();
            let peer = track_peer.clone();
            Box::pin(async move {
                let _ = events.send(RtcEvent::RemoteStream {
                    room: room.clone(),
                    peer: peer.clone(),
                });
                // `do_track` holds the handler lock until this future ends.
                // The read loops have to run on their own tasks or the next
                // track (the camera, after the microphone) never starts.
                if track.kind() == RTPCodecType::Video {
                    tokio::spawn(read_video(track, room, peer));
                } else {
                    tokio::spawn(read_audio(track));
                }
            })
        }));

        let pc_stop = pc.clone();
        tokio::spawn(async move {
            let _ = stopped.changed().await;
            if *stopped.borrow() {
                let _ = pc_stop.close().await;
            }
        });
    }

    async fn add_audio_track(
        pc: &RTCPeerConnection,
        mut samples: broadcast::Receiver<Bytes>,
        on: Arc<AtomicBool>,
        mut stop: watch::Receiver<bool>,
    ) {
        let track = Arc::new(TrackLocalStaticSample::new(
            RTCRtpCodecCapability {
                mime_type: MIME_TYPE_PCMU.to_owned(),
                clock_rate: 8000,
                channels: 1,
                sdp_fmtp_line: String::new(),
                rtcp_feedback: vec![],
            },
            "audio".into(),
            "zocket".into(),
        ));
        if pc
            .add_track(Arc::clone(&track) as Arc<dyn TrackLocal + Send + Sync>)
            .await
            .is_err()
        {
            return;
        }
        tokio::spawn(async move {
            let silence = Bytes::from_static(&[0xFF; 160]);
            loop {
                tokio::select! {
                    changed = stop.changed() => {
                        if changed.is_err() || *stop.borrow() {
                            break;
                        }
                    }
                    sample = samples.recv() => {
                        let data = match sample {
                            Ok(bytes) if on.load(Ordering::Relaxed) => bytes,
                            Ok(_) => silence.clone(),
                            Err(broadcast::error::RecvError::Lagged(_)) => continue,
                            Err(_) => break,
                        };
                        if track
                            .write_sample(&Sample {
                                data,
                                duration: Duration::from_millis(20),
                                ..Default::default()
                            })
                            .await
                            .is_err()
                        {
                            break;
                        }
                    }
                }
            }
        });
    }

    async fn add_video_track(
        pc: &RTCPeerConnection,
        mut samples: broadcast::Receiver<Bytes>,
        on: Arc<AtomicBool>,
        live: Arc<AtomicBool>,
        mut stop: watch::Receiver<bool>,
    ) {
        let track = Arc::new(TrackLocalStaticSample::new(
            RTCRtpCodecCapability {
                mime_type: MIME_TYPE_VP8.to_owned(),
                clock_rate: 90000,
                channels: 0,
                sdp_fmtp_line: String::new(),
                rtcp_feedback: vec![],
            },
            "video".into(),
            "zocket".into(),
        ));
        if pc
            .add_track(Arc::clone(&track) as Arc<dyn TrackLocal + Send + Sync>)
            .await
            .is_err()
        {
            return;
        }
        tokio::spawn(async move {
            let black = Bytes::from(BLACK_VP8.to_vec());
            let mut tick = tokio::time::interval(Duration::from_millis(500));
            loop {
                tokio::select! {
                    changed = stop.changed() => {
                        if changed.is_err() || *stop.borrow() {
                            break;
                        }
                    }
                    _ = tick.tick() => {
                        if (!on.load(Ordering::Relaxed) || !live.load(Ordering::Relaxed))
                            && write_video(&track, black.clone()).await.is_err()
                        {
                            break;
                        }
                    }
                    sample = samples.recv() => {
                        match sample {
                            Ok(bytes) if on.load(Ordering::Relaxed) => {
                                if write_video(&track, bytes).await.is_err() {
                                    break;
                                }
                            }
                            Ok(_) => {}
                            Err(broadcast::error::RecvError::Lagged(_)) => continue,
                            Err(_) => break,
                        }
                    }
                }
            }
        });
    }

    async fn write_video(
        track: &TrackLocalStaticSample,
        data: Bytes,
    ) -> Result<(), webrtc::Error> {
        track
            .write_sample(&Sample {
                data,
                duration: Duration::from_millis(66),
                ..Default::default()
            })
            .await
    }

    async fn read_audio(track: Arc<webrtc::track::track_remote::TrackRemote>) {
        let (tx, rx) = std::sync::mpsc::channel::<Bytes>();
        std::thread::spawn(move || play_mulaw(rx));
        let mut buf = vec![0u8; 1500];
        while let Ok((packet, _)) = track.read(&mut buf).await {
            if tx.send(Bytes::copy_from_slice(&packet.payload)).is_err() {
                break;
            }
        }
    }

    async fn read_video(
        track: Arc<webrtc::track::track_remote::TrackRemote>,
        room: String,
        peer: String,
    ) {
        let (tx, rx) = std::sync::mpsc::channel::<Bytes>();
        std::thread::spawn(move || decode_vp8(rx, room, peer));
        let mut buf = vec![0u8; 1500];
        let mut packetizer = webrtc::rtp::codecs::vp8::Vp8Packet::default();
        let mut frame = Vec::new();
        while let Ok((packet, _)) = track.read(&mut buf).await {
            if let Ok(part) = packetizer.depacketize(&packet.payload) {
                frame.extend_from_slice(&part);
                if packet.header.marker && !frame.is_empty() {
                    if tx.send(Bytes::copy_from_slice(&frame)).is_err() {
                        break;
                    }
                    frame.clear();
                }
            }
        }
    }

    fn play_mulaw(rx: std::sync::mpsc::Receiver<Bytes>) {
        let mut cmd = Command::new("ffmpeg");
        cmd.args([
            "-loglevel",
            "error",
            "-fflags",
            "nobuffer",
            "-f",
            "mulaw",
            "-ar",
            "8000",
            "-ac",
            "1",
            "-i",
            "pipe:0",
        ]);
        if cfg!(windows) {
            cmd.args(["-f", "wasapi", "default"]);
        } else if cfg!(target_os = "macos") {
            cmd.args(["-f", "audiotoolbox", "-"]);
        } else {
            cmd.args(["-f", "pulse", "default"]);
        }
        cmd.stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let Ok(mut child) = cmd.spawn() else {
            // Dropping `rx` fails `read_audio`'s `send`, which already ends
            // that loop. Draining with `recv` would sit forever on a stalled track.
            return;
        };
        if let Some(mut stdin) = child.stdin.take() {
            loop {
                match rx.recv_timeout(Duration::from_secs(15)) {
                    Ok(bytes) => {
                        if stdin.write_all(&bytes).is_err() {
                            break;
                        }
                    }
                    // Timeout: the track stalled, so stop ffmpeg and leave.
                    // Disconnect is the old `recv` error and takes this same path.
                    Err(_) => break,
                }
            }
        }
        stop_child(&mut child);
    }

    fn decode_vp8(rx: std::sync::mpsc::Receiver<Bytes>, room: String, peer: String) {
        let mut child = None;
        let mut stdin = None;
        let mut reader = None;
        let mut pts = 0u64;
        loop {
            // 15s with no frame means the track stalled. Disconnect is the
            // old `recv` error. Both stop ffmpeg and end this thread.
            let frame = match rx.recv_timeout(Duration::from_secs(15)) {
                Ok(frame) => frame,
                Err(_) => break,
            };
            if child.is_none() {
                let Some((width, height)) = vp8_key_size(&frame) else {
                    continue;
                };
                let Some(decoder) = spawn_decoder(&room, &peer) else {
                    // Dropping `rx` fails `read_video`'s `send`, which ends
                    // that loop. No drain: a stalled track would never finish.
                    return;
                };
                child = Some(decoder.0);
                stdin = Some(decoder.1);
                reader = Some(decoder.2);
                if let Some(input) = stdin.as_mut() {
                    let _ = input.write_all(&ivf_header(width, height));
                }
            }
            let Some(input) = stdin.as_mut() else {
                break;
            };
            let mut head = [0u8; 12];
            let Ok(size) = u32::try_from(frame.len()) else {
                continue;
            };
            head[0..4].copy_from_slice(&size.to_le_bytes());
            head[4..12].copy_from_slice(&pts.to_le_bytes());
            pts = pts.wrapping_add(1);
            if input.write_all(&head).is_err() || input.write_all(&frame).is_err() {
                break;
            }
        }
        drop(stdin);
        if let Some(mut child) = child {
            stop_child(&mut child);
        }
        if let Some(reader) = reader {
            let _ = reader.join();
        }
    }

    fn spawn_decoder(
        room: &str,
        peer: &str,
    ) -> Option<(
        Child,
        std::process::ChildStdin,
        std::thread::JoinHandle<()>,
    )> {
        let mut cmd = Command::new("ffmpeg");
        cmd.args([
            "-loglevel",
            "error",
            "-fflags",
            "nobuffer",
            "-flags",
            "low_delay",
            "-probesize",
            "32",
            "-f",
            "ivf",
            "-i",
            "pipe:0",
            "-vf",
            "scale=320:240",
            "-pix_fmt",
            "rgba",
            "-f",
            "rawvideo",
            "pipe:1",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
        let mut child = cmd.spawn().ok()?;
        let stdin = child.stdin.take()?;
        let mut stdout = child.stdout.take()?;
        let room = room.to_string();
        let peer = peer.to_string();
        let reader = std::thread::spawn(move || {
            let width = 320u32;
            let height = 240u32;
            let size = width as usize * height as usize * 4;
            let mut rgba = vec![0u8; size];
            while stdout.read_exact(&mut rgba).is_ok() {
                store_remote(
                    &room,
                    &peer,
                    super::Pixels {
                        w: width,
                        h: height,
                        rgba: rgba.clone(),
                    },
                );
            }
        });
        Some((child, stdin, reader))
    }

    fn spawn_capture(
        audio: bool,
        video: bool,
        audio_tx: broadcast::Sender<Bytes>,
        video_tx: broadcast::Sender<Bytes>,
        audio_live: Arc<AtomicBool>,
        video_live: Arc<AtomicBool>,
    ) -> Option<Capture> {
        let (stop, stopped) = watch::channel(false);
        let mut children = Vec::new();
        let preview = std::env::temp_dir().join(format!("zocket-call-{}.jpg", std::process::id()));
        if video {
            if let Some(child) = spawn_video(&preview, video_tx, video_live.clone(), stopped.clone())
            {
                children.push(child);
            }
        }
        if audio {
            if let Some(child) = spawn_audio(audio_tx, audio_live.clone(), stopped.clone()) {
                children.push(child);
            }
        }
        if children.is_empty() && !video && !audio {
            return None;
        }
        if children.is_empty() {
            return None;
        }
        let preview_path = preview.clone();
        std::thread::spawn(move || poll_preview(preview_path, stopped));
        Some(Capture {
            children,
            stop,
            preview,
        })
    }

    fn spawn_video(
        preview: &std::path::Path,
        tx: broadcast::Sender<Bytes>,
        live: Arc<AtomicBool>,
        stopped: watch::Receiver<bool>,
    ) -> Option<Child> {
        let mut cmd = Command::new("ffmpeg");
        cmd.args([
            "-y",
            "-loglevel",
            "error",
            "-nostdin",
            "-fflags",
            "nobuffer",
        ]);
        if !crate::vrec::push_video_input(&mut cmd) {
            return None;
        }
        cmd.args([
            "-map",
            "0:v",
            "-vf",
            "scale=320:240,fps=15",
            "-c:v",
            "libvpx",
            "-deadline",
            "realtime",
            "-cpu-used",
            "8",
            "-b:v",
            "250k",
            "-g",
            "15",
            "-f",
            "ivf",
            "pipe:1",
            "-map",
            "0:v",
            "-vf",
            "scale=320:240,fps=8",
            "-update",
            "1",
            "-q:v",
            "6",
        ])
        .arg(preview)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
        let mut child = cmd.spawn().ok()?;
        let stdout = child.stdout.take()?;
        live.store(true, Ordering::Relaxed);
        std::thread::spawn(move || {
            let mut stdout = stdout;
            let mut buf = Vec::new();
            let mut tmp = [0u8; 8192];
            loop {
                if *stopped.borrow() {
                    break;
                }
                match stdout.read(&mut tmp) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        buf.extend_from_slice(&tmp[..n]);
                        while let Some(frame) = pop_ivf(&mut buf) {
                            if tx.send(frame).is_err() {
                                return;
                            }
                        }
                    }
                }
            }
        });
        Some(child)
    }

    fn spawn_audio(
        tx: broadcast::Sender<Bytes>,
        live: Arc<AtomicBool>,
        stopped: watch::Receiver<bool>,
    ) -> Option<Child> {
        let mut cmd = Command::new("ffmpeg");
        cmd.args([
            "-y",
            "-loglevel",
            "error",
            "-nostdin",
            "-fflags",
            "nobuffer",
        ]);
        if !crate::vrec::push_audio_input(&mut cmd) {
            return None;
        }
        cmd.args(["-ac", "1", "-ar", "8000", "-f", "mulaw", "pipe:1"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut child = cmd.spawn().ok()?;
        let mut stdout = child.stdout.take()?;
        live.store(true, Ordering::Relaxed);
        std::thread::spawn(move || {
            let mut chunk = [0u8; 160];
            loop {
                if *stopped.borrow() {
                    break;
                }
                if stdout.read_exact(&mut chunk).is_err() {
                    break;
                }
                if tx.send(Bytes::copy_from_slice(&chunk)).is_err() {
                    break;
                }
            }
        });
        Some(child)
    }

    fn poll_preview(path: std::path::PathBuf, stopped: watch::Receiver<bool>) {
        let mut last = Vec::new();
        loop {
            if *stopped.borrow() {
                break;
            }
            if let Ok(bytes) = std::fs::read(&path) {
                if bytes.len() > 32 && bytes != last {
                    if let Some(frame) = decode_jpeg(&bytes) {
                        store_local(frame);
                    }
                    last = bytes;
                }
            }
            std::thread::sleep(Duration::from_millis(120));
            if stopped.has_changed().unwrap_or(false) && *stopped.borrow() {
                break;
            }
        }
    }

    fn decode_jpeg(bytes: &[u8]) -> Option<super::Pixels> {
        let image = image::load_from_memory(bytes).ok()?.into_rgba8();
        let (w, h) = image.dimensions();
        if w == 0 || h == 0 || w > 1280 || h > 720 {
            return None;
        }
        Some(super::Pixels {
            w,
            h,
            rgba: image.into_raw(),
        })
    }

    fn pop_ivf(buf: &mut Vec<u8>) -> Option<Bytes> {
        if buf.starts_with(b"DKIF") {
            if buf.len() < 32 {
                return None;
            }
            buf.drain(..32);
        }
        if buf.len() < 12 {
            return None;
        }
        let size = u32::from_le_bytes(buf[0..4].try_into().ok()?) as usize;
        if size == 0 || size > 1_000_000 || buf.len() < 12 + size {
            return None;
        }
        buf.drain(..12);
        Some(Bytes::from(buf.drain(..size).collect::<Vec<_>>()))
    }

    fn drop_capture(mut capture: Capture) {
        let _ = capture.stop.send(true);
        for child in &mut capture.children {
            stop_child(child);
        }
        let _ = std::fs::remove_file(&capture.preview);
    }

    fn stop_child(child: &mut Child) {
        #[cfg(unix)]
        {
            let _ = Command::new("kill")
                .args(["-INT", &child.id().to_string()])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
        #[cfg(not(unix))]
        {
            let _ = child.kill();
        }
        let _ = child.wait();
    }

    #[cfg(test)]
    mod mid_tests {
        use super::sdp_mids;

        #[test]
        fn mids_follow_each_media_line() {
            let sdp = "v=0\r\nm=audio 9 UDP/TLS/RTP/SAVPF 0\r\na=mid:0\r\nm=video 9 UDP/TLS/RTP/SAVPF 96\r\na=mid:1\r\n";
            assert_eq!(
                sdp_mids(sdp),
                vec![("0".to_string(), 0), ("1".to_string(), 1)]
            );
        }
    }
}

#[cfg(feature = "rtc")]
pub(crate) use engine::{poll_events, shutdown, submit};

#[cfg(test)]
mod tests {
    use super::vp8_key_size;
    use super::BLACK_VP8;

    #[test]
    fn the_embedded_vp8_keyframe_is_16_by_16() {
        assert_eq!(vp8_key_size(BLACK_VP8), Some((16, 16)));
        assert_eq!(vp8_key_size(&[0x11, 0, 0, 0x9d, 0x01, 0x2a]), None);
    }
}

/// Two peer connections on a virtual network exchange PCMU and VP8.
/// Host candidates skip 127.0.0.1 inside webrtc-ice, so the pair uses the
/// crate's virtual router instead of the machine's interfaces.
#[cfg(all(test, feature = "rtc"))]
mod loopback {
    use std::sync::Arc;
    use std::time::Duration;

    use bytes::Bytes;
    use tokio::sync::Mutex;
    use webrtc::api::interceptor_registry::register_default_interceptors;
    use webrtc::api::media_engine::{MediaEngine, MIME_TYPE_PCMU, MIME_TYPE_VP8};
    use webrtc::api::setting_engine::SettingEngine;
    use webrtc::api::APIBuilder;
    use webrtc::ice_transport::ice_connection_state::RTCIceConnectionState;
    use webrtc::interceptor::registry::Registry;
    use webrtc::media::Sample;
    use webrtc::peer_connection::configuration::RTCConfiguration;
    use webrtc::peer_connection::sdp::session_description::RTCSessionDescription;
    use webrtc::rtp_transceiver::rtp_codec::{
        RTCRtpCodecCapability, RTCRtpCodecParameters, RTPCodecType,
    };
    use webrtc::track::track_local::track_local_static_sample::TrackLocalStaticSample;
    use webrtc::track::track_local::TrackLocal;
    use webrtc::util::vnet::net::{Net, NetConfig};
    use webrtc::util::vnet::router::{Router, RouterConfig};

    use super::BLACK_VP8;

    fn engine(vnet: Arc<Net>) -> webrtc::api::API {
        let mut media = MediaEngine::default();
        media
            .register_codec(
                RTCRtpCodecParameters {
                    capability: RTCRtpCodecCapability {
                        mime_type: MIME_TYPE_PCMU.to_owned(),
                        clock_rate: 8000,
                        channels: 1,
                        sdp_fmtp_line: String::new(),
                        rtcp_feedback: vec![],
                    },
                    payload_type: 0,
                    ..Default::default()
                },
                RTPCodecType::Audio,
            )
            .expect("pcmu");
        media
            .register_codec(
                RTCRtpCodecParameters {
                    capability: RTCRtpCodecCapability {
                        mime_type: MIME_TYPE_VP8.to_owned(),
                        clock_rate: 90000,
                        channels: 0,
                        sdp_fmtp_line: String::new(),
                        rtcp_feedback: vec![],
                    },
                    payload_type: 96,
                    ..Default::default()
                },
                RTPCodecType::Video,
            )
            .expect("vp8");
        let registry =
            register_default_interceptors(Registry::new(), &mut media).expect("interceptors");
        let mut setting = SettingEngine::default();
        setting.set_vnet(Some(vnet));
        setting.set_ice_timeouts(
            Some(Duration::from_secs(1)),
            Some(Duration::from_secs(1)),
            Some(Duration::from_millis(200)),
        );
        setting.set_ice_multicast_dns_mode(webrtc::ice::mdns::MulticastDnsMode::Disabled);
        APIBuilder::new()
            .with_media_engine(media)
            .with_interceptor_registry(registry)
            .with_setting_engine(setting)
            .build()
    }

    async fn attach(router: &Arc<Mutex<Router>>, address: &str) -> Arc<Net> {
        let net = Arc::new(Net::new(Some(NetConfig {
            static_ips: vec![address.to_owned()],
            ..Default::default()
        })));
        let nic = net.get_nic().expect("nic");
        router.lock().await.add_net(Arc::clone(&nic)).await.expect("add net");
        nic.lock().await.set_router(Arc::clone(router)).await.expect("router");
        net
    }

    #[tokio::test]
    async fn a_pair_exchanges_pcmu_and_vp8() {
        let router = Arc::new(Mutex::new(
            Router::new(RouterConfig {
                cidr: "1.2.3.0/24".to_owned(),
                ..Default::default()
            })
            .expect("router"),
        ));
        let offer_net = attach(&router, "1.2.3.4").await;
        let answer_net = attach(&router, "1.2.3.5").await;
        router.lock().await.start().await.expect("start");

        let offer_pc = Arc::new(
            engine(offer_net)
                .new_peer_connection(RTCConfiguration::default())
                .await
                .expect("offer pc"),
        );
        let answer_pc = Arc::new(
            engine(answer_net)
                .new_peer_connection(RTCConfiguration::default())
                .await
                .expect("answer pc"),
        );

        let audio = Arc::new(TrackLocalStaticSample::new(
            RTCRtpCodecCapability {
                mime_type: MIME_TYPE_PCMU.to_owned(),
                clock_rate: 8000,
                channels: 1,
                sdp_fmtp_line: String::new(),
                rtcp_feedback: vec![],
            },
            "audio".into(),
            "zocket".into(),
        ));
        let video = Arc::new(TrackLocalStaticSample::new(
            RTCRtpCodecCapability {
                mime_type: MIME_TYPE_VP8.to_owned(),
                clock_rate: 90000,
                channels: 0,
                sdp_fmtp_line: String::new(),
                rtcp_feedback: vec![],
            },
            "video".into(),
            "zocket".into(),
        ));
        offer_pc
            .add_track(Arc::clone(&audio) as Arc<dyn TrackLocal + Send + Sync>)
            .await
            .expect("audio track");
        offer_pc
            .add_track(Arc::clone(&video) as Arc<dyn TrackLocal + Send + Sync>)
            .await
            .expect("video track");

        let (media_tx, mut media_rx) = tokio::sync::mpsc::unbounded_channel();
        answer_pc.on_track(Box::new(move |track, _, _| {
            let media_tx = media_tx.clone();
            Box::pin(async move {
                let kind = track.kind();
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 1500];
                    while let Ok((packet, _)) = track.read(&mut buf).await {
                        if media_tx.send((kind, packet.payload)).is_err() {
                            break;
                        }
                    }
                });
            })
        }));

        let (ice_tx, mut ice_rx) = tokio::sync::mpsc::channel(1);
        let ice_tx_answer = ice_tx.clone();
        offer_pc.on_ice_connection_state_change(Box::new(move |state| {
            let ice_tx = ice_tx.clone();
            Box::pin(async move {
                if matches!(
                    state,
                    RTCIceConnectionState::Connected | RTCIceConnectionState::Completed
                ) {
                    let _ = ice_tx.try_send(());
                }
            })
        }));
        answer_pc.on_ice_connection_state_change(Box::new(move |state| {
            let ice_tx = ice_tx_answer.clone();
            Box::pin(async move {
                if matches!(
                    state,
                    RTCIceConnectionState::Connected | RTCIceConnectionState::Completed
                ) {
                    let _ = ice_tx.try_send(());
                }
            })
        }));

        let offer = offer_pc.create_offer(None).await.expect("offer");
        let mut gathered = offer_pc.gathering_complete_promise().await;
        offer_pc
            .set_local_description(offer)
            .await
            .expect("local offer");
        let _ = gathered.recv().await;
        let local = offer_pc.local_description().await.expect("local sdp");
        assert!(
            local.sdp.contains("PCMU/8000") && local.sdp.contains("VP8/90000"),
            "the offer should name PCMU and VP8"
        );
        answer_pc
            .set_remote_description(RTCSessionDescription::offer(local.sdp).expect("remote offer"))
            .await
            .expect("remote offer");
        let answer = answer_pc.create_answer(None).await.expect("answer");
        let mut gathered = answer_pc.gathering_complete_promise().await;
        answer_pc
            .set_local_description(answer)
            .await
            .expect("local answer");
        let _ = gathered.recv().await;
        let remote = answer_pc.local_description().await.expect("answer sdp");
        offer_pc
            .set_remote_description(
                RTCSessionDescription::answer(remote.sdp).expect("remote answer"),
            )
            .await
            .expect("remote answer");

        tokio::time::timeout(Duration::from_secs(15), ice_rx.recv())
            .await
            .expect("ice timed out")
            .expect("ice closed");

        let tone = Bytes::from(vec![0x5A; 160]);
        let frame = Bytes::from(BLACK_VP8.to_vec());
        let mut saw_audio = false;
        let mut saw_video = false;
        let deadline = tokio::time::Instant::now() + Duration::from_secs(8);
        while tokio::time::Instant::now() < deadline && !(saw_audio && saw_video) {
            let _ = audio
                .write_sample(&Sample {
                    data: tone.clone(),
                    duration: Duration::from_millis(20),
                    ..Default::default()
                })
                .await;
            let _ = video
                .write_sample(&Sample {
                    data: frame.clone(),
                    duration: Duration::from_millis(66),
                    ..Default::default()
                })
                .await;
            if let Ok(Some((kind, payload))) =
                tokio::time::timeout(Duration::from_millis(40), media_rx.recv()).await
            {
                if kind == RTPCodecType::Audio && payload.windows(8).any(|chunk| chunk == [0x5A; 8])
                {
                    saw_audio = true;
                }
                if kind == RTPCodecType::Video && !payload.is_empty() {
                    saw_video = true;
                }
            }
        }
        assert!(saw_audio, "remote side never received the PCMU tone");
        assert!(saw_video, "remote side never received a VP8 frame");
        let _ = offer_pc.close().await;
        let _ = answer_pc.close().await;
    }
}
