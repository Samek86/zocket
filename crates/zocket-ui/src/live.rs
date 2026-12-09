//! Livestream flex tab actions.
//!
//! Play opens [`zocket_protocol::play_url`] in the system browser. 0.74.3
//! opens a YouTube iframe (`liveStreamView`). This client has no web view.
//! Camera broadcast (`broadcastView`) lives in [`crate::bcast`].
//!
//! The message and source fields stay on `LiveForm`. Paint copies the room
//! into them only when `seed` changes, so an IME preedit is not rewritten.

use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use serde_json::{json, Value};
use slint::ComponentHandle;
use zocket_protocol::{
    announcement_update, clear_streaming_options, play_url, save_streaming_options, stream_options,
    Session,
};

use crate::i18n::t;
use crate::{background, notice, session, show_modal, view, App, Shared};

/// Form state for the open livestream tab. Field text stays on `LiveForm`.
#[derive(Default)]
pub struct LiveView {
    /// `editing` ReactiveVar. The form also shows when the source URL is empty.
    pub editing: bool,
    pub room_id: String,
    /// Copy the room into the fields on the next paint.
    pub reseed: bool,
    pub busy: bool,
    pub thumb_url: String,
    pub thumb_gen: u64,
    /// `js-broadcast` is in flight (the button's `loading` class).
    pub broadcast_busy: bool,
    /// Bumps so a late oauth or `livestreamGet` reply is ignored.
    pub broadcast_gen: u64,
    /// Cancel stands in for the oauth popup's `window.close`.
    pub oauth_closed: Option<Arc<AtomicBool>>,
    /// Logout abandons the wait instead of calling `livestreamGet`.
    pub oauth_abandon: Option<Arc<AtomicBool>>,
}

pub fn paint(ui: &App, state: &Shared) {
    crate::bcast::sync_flags(ui, state);
    let (rid, options, can_edit, lang) = {
        let st = state.borrow();
        let Some(room) = st.room() else {
            return;
        };
        (
            room.id.clone(),
            stream_options(&room.room),
            st.can("edit-room"),
            st.lang.clone(),
        )
    };
    let reseed = {
        let mut st = state.borrow_mut();
        let mut reseed = st.live.reseed;
        if st.live.room_id != rid {
            st.live.room_id = rid;
            st.live.editing = false;
            reseed = true;
        }
        st.live.reseed = false;
        reseed
    };
    let editing = state.borrow().live.editing;
    let fallback = t(&lang, "Livestream_not_found");
    let shown = if options.message.is_empty() {
        fallback
    } else {
        options.message.clone()
    };
    let form = ui.global::<crate::LiveForm>();
    form.set_editing(editing);
    form.set_has_source(options.has_source());
    form.set_has_thumb(options.has_thumbnail());
    form.set_can_edit(can_edit);
    form.set_unavailable(shown.clone().into());
    form.set_source_text(options.url.clone().into());
    if reseed {
        form.set_seed_message(shown.into());
        form.set_seed_source(options.url.clone().into());
        form.set_seed_audio(options.is_audio_only);
        form.set_seed(form.get_seed().wrapping_add(1));
    }
    load_thumb(ui, state, &options.thumbnail);
}

pub fn begin_edit(ui: &App, state: &Shared) {
    {
        let mut st = state.borrow_mut();
        st.live.editing = true;
        st.live.reseed = true;
    }
    paint(ui, state);
}

pub fn cancel(ui: &App, state: &Shared) {
    state.borrow_mut().live.editing = false;
    paint(ui, state);
}

pub fn play(state: &Shared) {
    let url = {
        let st = state.borrow();
        let Some(room) = st.room() else {
            return;
        };
        let options = stream_options(&room.room);
        if !options.has_source() {
            return;
        }
        play_url(&options.url, &options.id)
    };
    if url.is_empty() {
        return;
    }
    let _ = opener::open(&url);
}

/// `click .announcement`: `openBroadcast` plays the stream. No callback opens
/// the announcement text. An unknown callback is a no-op, as an unregistered
/// `callbacks.run` is.
pub fn open_announcement(ui: &App, state: &Shared) {
    let (callback, text, lang) = {
        let st = state.borrow();
        let Some(room) = st.room() else {
            return;
        };
        let callback = room
            .room
            .pointer("/announcementDetails/callback")
            .and_then(|value| value.as_str())
            .unwrap_or("")
            .to_string();
        let text = room
            .room
            .get("announcement")
            .and_then(|value| value.as_str())
            .unwrap_or("")
            .to_string();
        (callback, text, st.lang.clone())
    };
    if callback == "openBroadcast" {
        play(state);
        return;
    }
    if !callback.is_empty() {
        return;
    }
    show_modal(
        ui,
        state,
        "announcement",
        &t(&lang, "Announcement"),
        &text,
        &t(&lang, "Close"),
        "",
        false,
        false,
        "",
    );
}

pub fn save(state: &Shared, message: String, source: String, audio: bool) {
    commit(state, save_streaming_options(&source, audio, &message));
}

pub fn clear(state: &Shared) {
    let stored = {
        let st = state.borrow();
        st.room()
            .map(|room| {
                room.room
                    .get("streamingOptions")
                    .cloned()
                    .unwrap_or(Value::Null)
            })
            .unwrap_or(Value::Null)
    };
    commit(state, clear_streaming_options(&stored));
}

fn commit(state: &Shared, options: Value) {
    let (rid, current) = {
        let st = state.borrow();
        if st.live.busy {
            return;
        }
        let Some(room) = st.room() else {
            return;
        };
        (room.id.clone(), announcement_text(&room.room))
    };
    let url = options
        .get("url")
        .and_then(|value| value.as_str())
        .unwrap_or("")
        .to_string();
    let announcement = announcement_update(&url, current.as_deref());
    let Some(session) = session(state) else {
        return;
    };
    state.borrow_mut().live.busy = true;
    background(
        move || {
            session
                .save_room_setting(&rid, "streamingOptions", options.clone())
                .map_err(|err| err.to_string())?;
            if let Some(body) = announcement.clone() {
                session
                    .save_room_setting(&rid, "roomAnnouncement", body)
                    .map_err(|err| err.to_string())?;
            }
            Ok::<_, String>((rid, options, announcement))
        },
        finish,
    );
}

fn finish(ui: &App, state: &Shared, result: Result<(String, Value, Option<Value>), String>) {
    state.borrow_mut().live.busy = false;
    match result {
        Ok((rid, options, announcement)) => {
            {
                let mut st = state.borrow_mut();
                if let Some(room) = st.rooms.iter_mut().find(|room| room.id == rid) {
                    write_options(room, &options);
                    if let Some(body) = &announcement {
                        write_announcement(room, body);
                    }
                }
                if st.selected == rid {
                    st.live.editing = false;
                    st.live.reseed = true;
                }
            }
            let lang = state.borrow().lang.clone();
            notice(ui, t(&lang, "Livestream_source_changed_succesfully"));
            if state.borrow().selected == rid {
                view::header(ui, state);
                if state.borrow().flex == "livestream" {
                    view::flex(ui, state);
                }
            }
        }
        Err(err) => notice(ui, err),
    }
}

fn load_thumb(ui: &App, state: &Shared, url: &str) {
    let gen = {
        let mut st = state.borrow_mut();
        if st.live.thumb_url == url {
            return;
        }
        st.live.thumb_url = url.to_string();
        st.live.thumb_gen = st.live.thumb_gen.wrapping_add(1);
        st.live.thumb_gen
    };
    let form = ui.global::<crate::LiveForm>();
    form.set_thumb_ready(false);
    form.set_thumb(slint::Image::default());
    if url.is_empty() {
        return;
    }
    let Some(session) = session(state) else {
        return;
    };
    let url = url.to_string();
    background(
        move || (gen, session.fetch_preview_image(&url).ok()),
        |ui, state, (gen, bytes)| {
            if state.borrow().live.thumb_gen != gen {
                return;
            }
            let Some(bytes) = bytes else {
                return;
            };
            let Some(image) = decode_image(&bytes) else {
                return;
            };
            let form = ui.global::<crate::LiveForm>();
            form.set_thumb(image);
            form.set_thumb_ready(true);
        },
    );
}

fn decode_image(bytes: &[u8]) -> Option<slint::Image> {
    let image = image::load_from_memory(bytes).ok()?.into_rgba8();
    let buffer = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(
        image.as_raw(),
        image.width(),
        image.height(),
    );
    Some(slint::Image::from_rgba8(buffer))
}

fn announcement_text(room: &Value) -> Option<String> {
    match room.get("announcement") {
        Some(Value::String(text)) => Some(text.clone()),
        Some(Value::Null) | None => None,
        Some(other) => Some(other.to_string()),
    }
}

fn write_options(room: &mut zocket_protocol::Room, options: &Value) {
    if !room.room.is_object() {
        room.room = json!({});
    }
    if let Some(object) = room.room.as_object_mut() {
        object.insert("streamingOptions".into(), options.clone());
    }
}

fn write_announcement(room: &mut zocket_protocol::Room, body: &Value) {
    if !room.room.is_object() {
        room.room = json!({});
    }
    let Some(object) = room.room.as_object_mut() else {
        return;
    };
    let message = body
        .get("message")
        .and_then(|value| value.as_str())
        .unwrap_or("");
    if message.is_empty() && body.get("callback").is_none() {
        object.insert("announcement".into(), json!(""));
        object.insert("announcementDetails".into(), json!({}));
        return;
    }
    object.insert("announcement".into(), json!(message));
    let mut details = serde_json::Map::new();
    if let Some(callback) = body.get("callback").and_then(|value| value.as_str()) {
        details.insert("callback".into(), json!(callback));
    }
    object.insert("announcementDetails".into(), Value::Object(details));
}
