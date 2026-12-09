//! WebRTC call controls from 0.74.3 `userActions.js` and `videoCall.html`.
//!
//! The peer connection, the camera, and the microphone live in [`crate::rtc`].
//! This module turns `CallEffect` into those jobs and into the DDP writes.

use std::sync::Arc;
use std::time::Instant;

use serde_json::Value;
use zocket_protocol::{
    answer_description_payload, candidate_payload, description_payload, enabled_for,
    fontello_glyph, user_outbound, CallEffect, CallSession, DescriptionParts, IncomingPrompt,
    MediaFlags, Outbound, Rc0743Session, WebRtcFrame, WebRtcScope,
};

use crate::i18n::{t, tf};
use crate::rtc::{self, Job, RtcEvent};
use crate::{model, open_room, session, show_modal, view, App, CallButton, CallTile, Shared};

pub fn user_action(ui: &App, state: &Shared, id: &str) {
    let room_id = state.borrow().selected.clone();
    let effects = {
        let mut st = state.borrow_mut();
        let Some(call) = ensure(&mut st, &room_id) else {
            return;
        };
        match id {
            "start-video" => call.start_call(MediaFlags::video_call()),
            "start-audio" => call.start_call(MediaFlags::audio_call()),
            "join-video" | "join-audio" => call.join_from_card(),
            _ => return,
        }
    };
    apply(ui, state, effects);
}

pub fn act(ui: &App, state: &Shared, id: &str) {
    let room_id = state.borrow().selected.clone();
    let effects = {
        let mut st = state.borrow_mut();
        let Some(call) = st.calls.get_mut(&room_id) else {
            return;
        };
        match id {
            "stop" => call.stop(),
            "disable-audio" => call.set_audio_enabled(false),
            "enable-audio" => call.set_audio_enabled(true),
            "disable-video" => call.set_video_enabled(false),
            "enable-video" => call.set_video_enabled(true),
            "enable-screen-share" => call.set_screen_share(true),
            "disable-screen-share" => call.set_screen_share(false),
            "enable-overlay" => {
                call.set_overlay(true);
                Vec::new()
            }
            "disable-overlay" => {
                call.set_overlay(false);
                Vec::new()
            }
            "$self" => {
                call.pick_main("$self");
                Vec::new()
            }
            other => {
                call.pick_main(other);
                Vec::new()
            }
        }
    };
    apply(ui, state, effects);
}

pub fn on_frame(ui: &App, state: &Shared, frame: WebRtcFrame) {
    let now = Instant::now();
    let effects = {
        let mut st = state.borrow_mut();
        match frame.scope {
            WebRtcScope::User => {
                let room = frame
                    .data
                    .get("room")
                    .and_then(|value| value.as_str())
                    .unwrap_or("")
                    .to_string();
                if room.is_empty() {
                    return;
                }
                let facts = room_facts(&st, &room);
                let from = frame
                    .data
                    .get("from")
                    .and_then(|value| value.as_str())
                    .unwrap_or("");
                let username = username_of(&st, from);
                let Some((kind, name)) = facts else {
                    return;
                };
                let Some(call) = ensure(&mut st, &room) else {
                    return;
                };
                call.on_user(&frame.kind, &frame.data, &username, &name, &kind)
            }
            WebRtcScope::Room(room) => {
                if frame.kind != "status" {
                    return;
                }
                let Some(call) = st.calls.get_mut(&room) else {
                    return;
                };
                call.on_room_status(&frame.data, now)
            }
        }
    };
    apply(ui, state, effects);
}

pub fn answer(ui: &App, state: &Shared, ok: bool) {
    let prompt = state.borrow_mut().call_prompt.take();
    let Some(prompt) = prompt else {
        return;
    };
    let effects = {
        let mut st = state.borrow_mut();
        let Some(call) = st.calls.get_mut(&prompt.room) else {
            return;
        };
        if ok {
            call.accept(&prompt)
        } else {
            call.decline()
        }
    };
    apply(ui, state, effects);
}

/// `onRemoteStatus` drops `callInProgress` after 2 seconds. The poll is 100ms.
/// `checkPeerConnections` drops a peer that is still down after 5 seconds.
pub fn tick(ui: &App, state: &Shared) {
    let now = Instant::now();
    let mut batches = Vec::new();
    let changed = {
        let mut st = state.borrow_mut();
        let mut changed = false;
        let rooms: Vec<String> = st.calls.keys().cloned().collect();
        for room in rooms {
            let Some(call) = st.calls.get_mut(&room) else {
                continue;
            };
            if call.expire(now) {
                changed = true;
            }
            let extra = call.reap(now);
            if !extra.is_empty() {
                changed = true;
                batches.push(extra);
            }
        }
        changed
    };
    for effects in batches {
        apply(ui, state, effects);
    }
    if changed {
        refresh(ui, state);
    }
    drain(ui, state);
}

pub fn paint(ui: &App, state: &Shared) {
    let st = state.borrow();
    let lang = st.lang.clone();
    let you = t(&lang, "you");
    let hosts = st.flex == "user-info" || st.flex == "members-list";
    let Some(call) = st.calls.get(&st.selected) else {
        ui.set_call_inline(false);
        ui.set_call_overlay(false);
        ui.set_call_hide_user(false);
        ui.set_call_buttons(model(Vec::new()));
        ui.set_call_tiles(model(Vec::new()));
        ui.set_call_self_has(false);
        ui.set_call_main_has(false);
        return;
    };
    ui.set_call_inline(call.inline_panel() && hosts);
    ui.set_call_overlay(call.overlay_panel());
    ui.set_call_hide_user(call.video_active() && st.flex == "user-info");
    ui.set_call_main_name(call.main_name(&you, |id| username_of(&st, id)).into());
    ui.set_call_self_name(you.into());
    ui.set_call_self_visible(call.local_url().is_truthy());
    ui.set_call_audio(call.audio_enabled());
    ui.set_call_video(call.video_enabled());
    let buttons = call
        .chrome_buttons()
        .into_iter()
        .map(|button| CallButton {
            id: button.id.into(),
            glyph: fontello_glyph(button.icon).into(),
            label: if button.label_key.is_empty() {
                String::new().into()
            } else {
                t(&lang, button.label_key).into()
            },
            title: if button.title_key.is_empty() {
                String::new().into()
            } else {
                t(&lang, button.title_key).into()
            },
        })
        .collect();
    ui.set_call_buttons(model(buttons));
    let room = st.selected.clone();
    let main = call.main_target().to_string();
    let pictures = rtc::take_pictures(&room, &main);
    let tiles = call
        .remote_items()
        .iter()
        .map(|item| {
            let image = pictures.as_ref().and_then(|pictures| {
                pictures
                    .tiles
                    .iter()
                    .find(|(id, _)| id == &item.id)
                    .map(|(_, image)| image.clone())
            });
            CallTile {
                id: item.id.clone().into(),
                name: username_of(&st, &item.id).into(),
                state: item.state_text.clone().into(),
                connected: item.connected,
                has_image: image.is_some(),
                image: image.unwrap_or_default(),
            }
        })
        .collect();
    ui.set_call_tiles(model(tiles));
    if let Some(pictures) = pictures {
        ui.set_call_self_has(pictures.local.is_some());
        if let Some(image) = pictures.local {
            ui.set_call_self_image(image);
        }
        ui.set_call_main_has(pictures.main.is_some());
        if let Some(image) = pictures.main {
            ui.set_call_main_image(image);
        }
    }
}

fn refresh(ui: &App, state: &Shared) {
    let flex = state.borrow().flex.clone();
    if flex == "user-info" || flex == "members-list" {
        view::flex(ui, state);
    } else {
        paint(ui, state);
    }
}

fn apply(ui: &App, state: &Shared, effects: Vec<CallEffect>) {
    let ice = state.borrow().setting_str("WebRTC_Servers", "");
    let mut prompt = None;
    let mut open = None;
    let mut extension = false;
    let mut outbound = Vec::new();
    let mut jobs = Vec::new();
    for effect in effects {
        if let Some(job) = media_job(&ice, &effect) {
            jobs.push(job);
        }
        match effect {
            CallEffect::Emit(out) => outbound.push(out),
            CallEffect::Prompt(item) => prompt = Some(item),
            CallEffect::OpenRoom(room) => open = Some(room),
            CallEffect::ExtensionPrompt => extension = true,
            CallEffect::EnsureCapture { .. }
            | CallEffect::NeedOffer(_)
            | CallEffect::NeedAnswer(_)
            | CallEffect::ApplyAnswer(_)
            | CallEffect::ApplyCandidate(_)
            | CallEffect::ClosePeer { .. }
            | CallEffect::StopMedia { .. }
            | CallEffect::TrackAudio { .. }
            | CallEffect::TrackVideo { .. } => {}
        }
    }
    if let Some(room) = open {
        if state.borrow().selected != room {
            open_room(ui, state, room);
        }
    }
    if let Some(prompt) = prompt {
        ask(ui, state, prompt);
    }
    if extension {
        ask_extension(ui, state);
        let room = state.borrow().selected.clone();
        let dropped = state
            .borrow()
            .calls
            .get(&room)
            .is_some_and(|call| !call.has_local_stream());
        if dropped {
            jobs.push(Job::StopRoom { room });
        }
    }
    for job in jobs {
        rtc::submit(job);
    }
    dispatch(state, outbound);
    refresh(ui, state);
}

fn media_job(ice: &str, effect: &CallEffect) -> Option<Job> {
    match effect {
        CallEffect::EnsureCapture { room, audio, video } => Some(Job::Ensure {
            room: room.clone(),
            audio: *audio,
            video: *video,
            ice: ice.to_string(),
        }),
        CallEffect::NeedOffer(request) => Some(Job::Offer {
            request: request.clone(),
            ice: ice.to_string(),
        }),
        CallEffect::NeedAnswer(request) => Some(Job::Answer {
            request: request.clone(),
            ice: ice.to_string(),
        }),
        CallEffect::ApplyAnswer(answer) => Some(Job::ApplyAnswer(answer.clone())),
        CallEffect::ApplyCandidate(candidate) => Some(Job::Candidate(candidate.clone())),
        CallEffect::ClosePeer { room, peer } => Some(Job::ClosePeer {
            room: room.clone(),
            peer: peer.clone(),
        }),
        CallEffect::StopMedia { room } => Some(Job::StopRoom { room: room.clone() }),
        CallEffect::TrackAudio { on, .. } => Some(Job::TrackAudio { on: *on }),
        CallEffect::TrackVideo { on, .. } => Some(Job::TrackVideo { on: *on }),
        CallEffect::Emit(_)
        | CallEffect::Prompt(_)
        | CallEffect::OpenRoom(_)
        | CallEffect::ExtensionPrompt => None,
    }
}

fn drain(ui: &App, state: &Shared) {
    let events = rtc::poll_events();
    let gen = rtc::picture_gen();
    let pictures = gen != LAST_PICTURE.swap(gen, std::sync::atomic::Ordering::Relaxed);
    if events.is_empty() {
        if pictures {
            refresh(ui, state);
        }
        return;
    }
    let from = my_id(&state.borrow());
    let mut outbound = Vec::new();
    let mut follow = Vec::new();
    for event in events {
        match event {
            RtcEvent::Description {
                room,
                peer,
                kind,
                sdp,
                sdp_type,
                ts,
            } => {
                let media = {
                    let mut st = state.borrow_mut();
                    let Some(call) = st.calls.get_mut(&room) else {
                        continue;
                    };
                    if kind == "offer" {
                        call.note_local_offer(&peer);
                    } else {
                        call.note_stable(&peer);
                    }
                    call.media().clone()
                };
                if kind == "offer" {
                    let body = description_payload(&DescriptionParts {
                        from: &from,
                        room: &room,
                        to: &peer,
                        kind: "offer",
                        ts,
                        media: &media,
                        sdp: &sdp,
                        sdp_type: &sdp_type,
                    });
                    outbound.push(user_outbound(&peer, "description", &body));
                } else {
                    let body =
                        answer_description_payload(&from, &room, &peer, ts, &sdp, &sdp_type);
                    outbound.push(user_outbound(&peer, "description", &body));
                }
            }
            RtcEvent::Candidate {
                room,
                peer,
                candidate,
                sdp_mid,
                sdp_m_line_index,
            } => {
                let body = candidate_payload(
                    &from,
                    &room,
                    &peer,
                    &candidate,
                    &sdp_mid,
                    sdp_m_line_index,
                );
                outbound.push(user_outbound(&peer, "candidate", &body));
            }
            RtcEvent::Ice { room, peer, state: ice } => {
                let now = Instant::now();
                if let Some(call) = state.borrow_mut().calls.get_mut(&room) {
                    follow.extend(call.note_ice(&peer, &ice, now));
                }
            }
            RtcEvent::RemoteStream { room, peer } => {
                if let Some(call) = state.borrow_mut().calls.get_mut(&room) {
                    call.note_remote_stream(&peer);
                }
            }
        }
    }
    dispatch(state, outbound);
    if !follow.is_empty() {
        apply(ui, state, follow);
    } else {
        refresh(ui, state);
    }
}

static LAST_PICTURE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(u64::MAX);

fn ask(ui: &App, state: &Shared, prompt: IncomingPrompt) {
    let lang = state.borrow().lang.clone();
    let title = tf(&lang, prompt.title_key, &[("name", &prompt.title_name)]);
    state.borrow_mut().call_prompt = Some(prompt);
    show_modal(
        ui,
        state,
        "webrtc-accept",
        &title,
        &t(&lang, "Do_you_want_to_accept"),
        &t(&lang, "Yes"),
        &t(&lang, "No"),
        false,
        false,
        "",
    );
    ui.set_modal_icon("modal-success".into());
}

fn ask_extension(ui: &App, state: &Shared) {
    let lang = state.borrow().lang.clone();
    show_modal(
        ui,
        state,
        "webrtc-extension",
        &t(&lang, "Screen_Share"),
        &t(
            &lang,
            "You_need_install_an_extension_to_allow_screen_sharing",
        ),
        &t(&lang, "Install_Extension"),
        &t(&lang, "Cancel"),
        false,
        false,
        "",
    );
}

fn dispatch(state: &Shared, outbound: Vec<Outbound>) {
    let Some(session) = session(state) else {
        return;
    };
    for out in outbound {
        spawn_emit(session.clone(), out);
    }
}

fn spawn_emit(session: Arc<Rc0743Session>, out: Outbound) {
    std::thread::spawn(move || session.emit(out.method, out.params));
}

fn ensure<'a>(st: &'a mut crate::State, room_id: &str) -> Option<&'a mut CallSession> {
    let kind = st
        .rooms
        .iter()
        .find(|room| room.id == room_id)?
        .kind
        .clone();
    let on = enabled_for(
        &kind,
        st.setting_bool("WebRTC_Enable_Direct", false),
        st.setting_bool("WebRTC_Enable_Private", false),
        st.setting_bool("WebRTC_Enable_Channel", false),
    );
    if !on {
        return None;
    }
    let self_id = my_id(st);
    if self_id.is_empty() {
        return None;
    }
    if !st.calls.contains_key(room_id) {
        st.calls
            .insert(room_id.to_string(), CallSession::new(self_id, room_id));
    }
    st.calls.get_mut(room_id)
}

fn room_facts(st: &crate::State, room_id: &str) -> Option<(String, String)> {
    let room = st.rooms.iter().find(|room| room.id == room_id)?;
    let name = json_str(&room.sub, "/name");
    let name = if name.is_empty() {
        room.name.clone()
    } else {
        name
    };
    Some((room.kind.clone(), name))
}

fn username_of(st: &crate::State, id: &str) -> String {
    if id.is_empty() {
        return String::new();
    }
    if let Some(name) = st.presence_ids.get(id) {
        return name.clone();
    }
    if st.me.get("_id").and_then(|value| value.as_str()) == Some(id) {
        return st.my_username();
    }
    for member in &st.flex_members {
        if json_str(member, "/_id") == id {
            let name = json_str(member, "/username");
            if !name.is_empty() {
                return name;
            }
        }
    }
    String::new()
}

fn my_id(st: &crate::State) -> String {
    st.me
        .get("_id")
        .and_then(|value| value.as_str())
        .unwrap_or("")
        .to_string()
}

fn json_str(value: &Value, pointer: &str) -> String {
    value
        .pointer(pointer)
        .and_then(|item| item.as_str())
        .unwrap_or("")
        .to_string()
}
