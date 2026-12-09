//! WebRTC call controls from 0.74.3 `userActions.js` and `videoCall.html`.
//!
//! The picture is a black stage. There is no `MediaStream` and no
//! `RTCPeerConnection`, so nothing is captured and no offer is sent.

use std::sync::Arc;
use std::time::Instant;

use serde_json::Value;
use zocket_protocol::{
    enabled_for, fontello_glyph, CallEffect, CallSession, IncomingPrompt, MediaFlags, Outbound,
    Rc0743Session, WebRtcFrame, WebRtcScope,
};

use crate::i18n::{t, tf};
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
            "stop" => {
                call.stop();
                Vec::new()
            }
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
            call.decline();
            Vec::new()
        }
    };
    apply(ui, state, effects);
}

/// `onRemoteStatus` drops `callInProgress` after 2 seconds. The poll is 100ms.
pub fn tick(ui: &App, state: &Shared) {
    let now = Instant::now();
    let changed = {
        let mut st = state.borrow_mut();
        st.calls.values_mut().any(|call| call.expire(now))
    };
    if changed {
        refresh(ui, state);
    }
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
    let tiles = call
        .remote_items()
        .iter()
        .map(|item| CallTile {
            id: item.id.clone().into(),
            name: username_of(&st, &item.id).into(),
            state: item.state_text.clone().into(),
            connected: item.connected,
        })
        .collect();
    ui.set_call_tiles(model(tiles));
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
    let mut prompt = None;
    let mut open = None;
    let mut extension = false;
    let mut outbound = Vec::new();
    for effect in effects {
        match effect {
            CallEffect::Emit(out) => outbound.push(out),
            CallEffect::Prompt(item) => prompt = Some(item),
            CallEffect::OpenRoom(room) => open = Some(room),
            CallEffect::ExtensionPrompt => extension = true,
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
    }
    dispatch(state, outbound);
    refresh(ui, state);
}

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
