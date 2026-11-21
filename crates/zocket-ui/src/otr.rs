//! The OTR flex tab and the handshake it drives.
//!
//! `otrFlexTab` shows Start, the wait line, or Refresh / End. Accepting a
//! request is the sweet-alert in `rocketchat.otr.room.js`. Messages leave
//! through DDP `sendMessage` with `t: "otr"` once `seal` has wrapped them.

use serde_json::{json, Value};
use zocket_protocol::{
    both_online, message_from_value, notify_params, OtrEffect, OtrEvent, OtrRoom, Session,
};

use crate::i18n::{t, tf};
use crate::{notice, session, show_modal, view, App, Shared};

pub fn on_event(ui: &App, state: &Shared, event: OtrEvent) {
    let room_id = event.room_id.clone();
    let effects = {
        let mut st = state.borrow_mut();
        let Some(room) = ensure(&mut st, &room_id) else {
            return;
        };
        room.on_event(&event)
    };
    match effects {
        Ok(effects) => apply(ui, state, &room_id, effects),
        Err(err) => notice(ui, err.to_string()),
    }
}

pub fn start(ui: &App, state: &Shared) {
    act(ui, state, |room| room.handshake(false));
}

pub fn refresh(ui: &App, state: &Shared) {
    act(ui, state, |room| room.handshake(true));
}

pub fn end(ui: &App, state: &Shared) {
    let room_id = state.borrow().selected.clone();
    let effects = {
        let mut st = state.borrow_mut();
        let Some(room) = st.otr.get_mut(&room_id) else {
            return;
        };
        room.end()
    };
    apply(ui, state, &room_id, effects);
}

pub fn accept(ui: &App, state: &Shared, room_id: &str) {
    let effects = {
        let mut st = state.borrow_mut();
        let Some(room) = st.otr.get_mut(room_id) else {
            return;
        };
        room.accept()
    };
    match effects {
        Ok(effects) => apply(ui, state, room_id, effects),
        Err(err) => notice(ui, err.to_string()),
    }
}

pub fn decline(ui: &App, state: &Shared, room_id: &str) {
    let effects = {
        let mut st = state.borrow_mut();
        let Some(room) = st.otr.get_mut(room_id) else {
            return;
        };
        room.decline()
    };
    apply(ui, state, room_id, effects);
}

pub fn tick(ui: &App, state: &Shared) {
    let pending: Vec<String> = {
        let st = state.borrow();
        let now = std::time::Instant::now();
        st.otr
            .iter()
            .filter(|(_, room)| room.timed_out(now))
            .map(|(id, _)| id.clone())
            .collect()
    };
    for room_id in pending {
        let effects = {
            let mut st = state.borrow_mut();
            let Some(room) = st.otr.get_mut(&room_id) else {
                continue;
            };
            room.timeout()
        };
        apply(ui, state, &room_id, effects);
    }
}

/// `Some` when the room's OTR session should carry the message.
/// `None` is an ordinary send. An error means the session is up but sealing failed.
pub fn seal(state: &Shared, room_id: &str, text: &str) -> Result<Option<(String, String)>, String> {
    let st = state.borrow();
    let Some(room) = st.otr.get(room_id) else {
        return Ok(None);
    };
    if !room.established() {
        return Ok(None);
    }
    room.seal(text).map(Some).map_err(|err| err.to_string())
}

pub fn send(
    session: &zocket_protocol::Rc0743Session,
    room_id: &str,
    id: &str,
    cipher: &str,
) -> Result<zocket_protocol::ChatMessage, String> {
    let result = session
        .call(
            "sendMessage",
            json!([{ "_id": id, "rid": room_id, "msg": cipher, "t": "otr" }]),
        )
        .map_err(|err| err.to_string())?;
    Ok(message_from_value(&result))
}

/// Decrypts anything the open session can read and returns ack ciphers to store.
pub fn reveal_all(state: &Shared) -> Vec<(String, String)> {
    let mut st = state.borrow_mut();
    let rows: Vec<(String, String, String, String, Option<String>)> = st
        .messages
        .iter()
        .chain(st.flex_messages.iter())
        .map(|message| {
            (
                message.id.clone(),
                message.room_id.clone(),
                message.kind.clone(),
                message.text.clone(),
                message
                    .raw
                    .get("otrAck")
                    .and_then(|value| value.as_str())
                    .map(str::to_string),
            )
        })
        .collect();
    let mut jobs = Vec::new();
    for (id, room_id, kind, text, ack) in rows {
        if let Some(room) = st.otr.get_mut(&room_id) {
            if let Some(cipher) = room.reveal(&id, &kind, &text, ack.as_deref()) {
                jobs.push((id, cipher));
            }
        }
    }
    jobs
}

pub fn phase(st: &crate::State) -> &'static str {
    let Some(room) = st.room() else {
        return "offline";
    };
    if room.kind != "d" || !st.setting_bool("OTR_Enable", true) {
        return "unavailable";
    }
    let username = room
        .sub
        .get("name")
        .and_then(|value| value.as_str())
        .unwrap_or("");
    let mine = st
        .me
        .get("status")
        .and_then(|value| value.as_str())
        .unwrap_or("online");
    let peer = st.presence.get(username).map(String::as_str);
    if !both_online(mine, peer) {
        return "offline";
    }
    match st.otr.get(&room.id) {
        Some(otr) if otr.established() => "live",
        Some(otr) if otr.establishing() => "wait",
        _ => "start",
    }
}

/// Plaintext and the key mark (`""`, `"otr"`, `"ack"`) for one message row.
pub fn shown(st: &crate::State, message: &zocket_protocol::ChatMessage) -> (String, String) {
    if message.kind != "otr" && message.kind != "otr-ack" {
        return (message.text.clone(), String::new());
    }
    let fallback = if message.kind == "otr-ack" {
        "ack"
    } else {
        "otr"
    };
    st.otr
        .get(&message.room_id)
        .and_then(|room| room.plain(&message.id))
        .map(|(text, mark)| (text.to_string(), mark.to_string()))
        .unwrap_or_else(|| (String::new(), fallback.to_string()))
}

fn act(
    ui: &App,
    state: &Shared,
    call: impl FnOnce(&mut OtrRoom) -> Result<Vec<OtrEffect>, zocket_protocol::Error>,
) {
    let room_id = state.borrow().selected.clone();
    let effects = {
        let mut st = state.borrow_mut();
        let Some(room) = ensure(&mut st, &room_id) else {
            return;
        };
        call(room)
    };
    match effects {
        Ok(effects) => apply(ui, state, &room_id, effects),
        Err(err) => notice(ui, err.to_string()),
    }
}

fn ensure<'a>(st: &'a mut crate::State, room_id: &str) -> Option<&'a mut OtrRoom> {
    if st.otr.contains_key(room_id) {
        return st.otr.get_mut(room_id);
    }
    let user_id = st.me.get("_id").and_then(|value| value.as_str())?;
    let direct = st
        .rooms
        .iter()
        .any(|room| room.id == room_id && room.kind == "d");
    if !direct {
        return None;
    }
    let room = OtrRoom::new(user_id, room_id);
    if room.peer_id().is_empty() {
        return None;
    }
    st.otr.insert(room_id.to_string(), room);
    st.otr.get_mut(room_id)
}

fn apply(ui: &App, state: &Shared, room_id: &str, effects: Vec<OtrEffect>) {
    let lang = state.borrow().lang.clone();
    let username = peer_name(state, room_id);
    let mut dropped = false;
    for effect in effects {
        match effect {
            OtrEffect::Notify {
                peer_id,
                kind,
                data,
            } => emit_notify(state, &peer_id, &kind, data),
            OtrEffect::DeleteOld { room_id } => {
                dropped = true;
                delete_old(state, &room_id);
            }
            OtrEffect::UpdateAck { message_id, ack } => update_ack(state, message_id, ack),
            OtrEffect::Prompt => {
                let text = tf(
                    &lang,
                    "Username_wants_to_start_otr_Do_you_want_to_accept",
                    &[("username", &username)],
                );
                show_modal(
                    ui,
                    state,
                    "otr-accept",
                    &t(&lang, "OTR"),
                    &text,
                    &t(&lang, "Yes"),
                    &t(&lang, "No"),
                    false,
                    false,
                    "",
                );
                state.borrow_mut().confirm = Some(("otr-accept".into(), room_id.to_string()));
            }
            OtrEffect::ClosePrompt => {
                let open = state
                    .borrow()
                    .confirm
                    .as_ref()
                    .is_some_and(|(kind, _)| kind == "otr-accept");
                if open {
                    ui.set_modal_open(false);
                    state.borrow_mut().confirm = None;
                }
            }
            OtrEffect::Alert { key } => {
                let text = tf(&lang, key, &[("username", &username)]);
                show_modal(
                    ui,
                    state,
                    "otr-info",
                    &t(&lang, "OTR"),
                    &text,
                    "OK",
                    "",
                    false,
                    false,
                    "",
                );
            }
            OtrEffect::TimedOut => notice(ui, "Timeout"),
        }
    }
    view::header(ui, state);
    if dropped || state.borrow().flex == "otr" {
        view::messages(ui, state);
    }
    if state.borrow().flex == "otr" {
        view::flex(ui, state);
    }
}

fn emit_notify(state: &Shared, peer_id: &str, kind: &str, data: Value) {
    let Some(session) = session(state) else {
        return;
    };
    let params = notify_params(peer_id, kind, &data);
    std::thread::spawn(move || session.emit("stream-notify-user", params));
}

fn delete_old(state: &Shared, room_id: &str) {
    if let Some(session) = session(state) {
        let room_id = room_id.to_string();
        std::thread::spawn(move || {
            let _ = session.call("deleteOldOTRMessages", json!([room_id]));
        });
    }
    let mut st = state.borrow_mut();
    if st.selected == room_id {
        st.messages
            .retain(|message| message.kind != "otr" && message.kind != "otr-ack");
    }
}

fn update_ack(state: &Shared, message_id: String, ack: String) {
    let Some(session) = session(state) else {
        return;
    };
    std::thread::spawn(move || {
        let _ = session.call("updateOTRAck", json!([message_id, ack]));
    });
}

fn peer_name(state: &Shared, room_id: &str) -> String {
    let st = state.borrow();
    st.rooms
        .iter()
        .find(|room| room.id == room_id)
        .and_then(|room| room.sub.get("name").and_then(|value| value.as_str()))
        .unwrap_or("")
        .to_string()
}

pub fn dispatch_acks(state: &Shared, jobs: Vec<(String, String)>) {
    for (id, ack) in jobs {
        update_ack(state, id, ack);
    }
}
