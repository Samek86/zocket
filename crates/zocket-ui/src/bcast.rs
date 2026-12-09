//! Camera broadcast (`click .js-broadcast`, then `broadcastView` in the popout).
//!
//! OAuth opens in the system browser. This client has no popup window to poll,
//! so Cancel stands in for `popup.closed`, and `userData` gaining
//! `settings.livestream` stands in for the callback page's `window.close()`.
//! Either way the next call is `livestreamGet`. The preview then captures the
//! camera and microphone with the video-message ffmpeg path and sends one
//! webm chunk on the media websocket every 100ms. Closing the preview stops
//! both.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Instant, SystemTime};

use serde_json::{json, Value};
use slint::ComponentHandle;
use zocket_protocol::{
    camera_clear_params, camera_streaming_options, camera_streaming_params, oauth_popup_url,
    parse_camera_broadcast, record_press, set_broadcast_status_params,
    set_livestream_status_params, show_camera_button, status_label, status_matches, stream_options,
    stream_status_params, user_data_has_livestream, MediaFeed, RecordPress, Session, POPUP_POLL,
    STATUS_BROADCASTING, STATUS_FINISHED, STATUS_POLL, STATUS_PREPARING, STATUS_READY,
    STATUS_STARTING, STOP_CLOSE,
};

use crate::vrec::{self, BroadcastPump};
use crate::{background, notice, session, view, App, Shared};

/// One open `broadcastView`. Drop stops ffmpeg and the media socket.
pub struct Running {
    gen: u64,
    broadcast_id: String,
    phase: String,
    minimized: bool,
    dir: PathBuf,
    preview: PathBuf,
    pump: Option<BroadcastPump>,
    socket: Option<MediaFeed>,
    seen: Option<SystemTime>,
    close_at: Option<Instant>,
    noted: bool,
    cancel: Arc<AtomicBool>,
}

impl Drop for Running {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
        if let Some(pump) = self.pump.take() {
            vrec::stop_broadcast(pump);
        }
        self.socket.take();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

enum Prepare {
    Oauth { url: String, rid: String },
    Open { body: Value },
    Failed(String),
}

enum AfterPopup {
    Open { body: Value },
    Abandoned,
    Failed(String),
}

pub fn click(ui: &App, state: &Shared) {
    if state.borrow().live.broadcast_busy {
        return;
    }
    let (rid, site, user_id) = {
        let st = state.borrow();
        if !button_visible(&st) {
            return;
        }
        let Some(room) = st.room() else {
            return;
        };
        let Some(session) = st.session.clone() else {
            notice(ui, "Not connected");
            return;
        };
        (
            room.id.clone(),
            st.setting_str("Site_Url", ""),
            session.auth().user_id.clone(),
        )
    };
    let Some(session) = session(state) else {
        return;
    };
    let gen = {
        let mut st = state.borrow_mut();
        st.live.broadcast_busy = true;
        st.live.broadcast_gen = st.live.broadcast_gen.wrapping_add(1);
        st.live.broadcast_gen
    };
    sync_flags(ui, state);
    background(
        move || (gen, prepare(session, rid, site, user_id)),
        land_prepare,
    );
}

pub fn cancel_oauth(state: &Shared) {
    if let Some(flag) = state.borrow().live.oauth_closed.clone() {
        flag.store(true, Ordering::Relaxed);
    }
}

pub fn close(ui: &App, state: &Shared) {
    abandon(state);
    hide(ui);
    sync_flags(ui, state);
}

pub fn toggle_min(ui: &App, state: &Shared) {
    let mut st = state.borrow_mut();
    let Some(cam) = st.camera.as_mut() else {
        return;
    };
    cam.minimized = !cam.minimized;
    paint(ui, cam);
}

pub fn record(ui: &App, state: &Shared) {
    let press = {
        let st = state.borrow();
        let Some(cam) = st.camera.as_ref() else {
            return;
        };
        record_press(&cam.phase)
    };
    match press {
        None => {}
        Some(RecordPress::Start) => start_live(ui, state),
        Some(RecordPress::Stop) => stop_live(ui, state),
    }
}

pub fn tick(ui: &App, state: &Shared) {
    sync_flags(ui, state);
    let due = state
        .borrow()
        .camera
        .as_ref()
        .and_then(|cam| cam.close_at)
        .is_some_and(|at| Instant::now() >= at);
    if due {
        close(ui, state);
        return;
    }
    let mut note = None;
    {
        let mut st = state.borrow_mut();
        let Some(cam) = st.camera.as_mut() else {
            return;
        };
        if cam.pump.as_mut().is_some_and(|pump| pump.exited()) && !cam.noted {
            cam.noted = true;
            note = Some("Could not open the camera".to_string());
        }
        let mut bytes = Vec::new();
        if let Some(pump) = cam.pump.as_ref() {
            while let Ok(chunk) = pump.chunks().try_recv() {
                bytes.extend_from_slice(&chunk);
            }
        }
        if let Some(socket) = cam.socket.as_ref() {
            socket.send(&bytes);
        }
        if let Some(image) = vrec::jpeg_frame(&cam.preview, &mut cam.seen) {
            ui.set_broadcast_image(image);
            ui.set_broadcast_has_frame(true);
        }
    }
    if let Some(text) = note {
        notice(ui, text);
    }
}

pub fn release(state: &Shared) {
    if let Some(flag) = state.borrow().live.oauth_abandon.clone() {
        flag.store(true, Ordering::Relaxed);
    }
    state.borrow_mut().camera.take();
}

fn button_visible(st: &crate::State) -> bool {
    let Some(room) = st.room() else {
        return false;
    };
    let options = stream_options(&room.room);
    let form = st.can("edit-room") && (st.live.editing || !options.has_source());
    show_camera_button(
        st.setting_bool("Broadcasting_enabled", false),
        st.can("edit-room"),
        form,
    )
}

fn prepare(
    session: Arc<zocket_protocol::Rc0743Session>,
    rid: String,
    site: String,
    user_id: String,
) -> Prepare {
    let docs = match session.subscribe("userData", json!([])) {
        Ok(docs) => docs,
        Err(err) => return Prepare::Failed(err.to_string()),
    };
    if !user_data_has_livestream(&docs) {
        return Prepare::Oauth {
            url: oauth_popup_url(&site, &user_id),
            rid,
        };
    }
    fetch_broadcast(session, rid)
}

fn fetch_broadcast(session: Arc<zocket_protocol::Rc0743Session>, rid: String) -> Prepare {
    match session.call(
        "livestreamGet",
        zocket_protocol::livestream_get_params(&rid),
    ) {
        Ok(body) => Prepare::Open { body },
        Err(err) => Prepare::Failed(err.to_string()),
    }
}

fn land_prepare(ui: &App, state: &Shared, result: (u64, Prepare)) {
    let (gen, step) = result;
    if state.borrow().live.broadcast_gen != gen {
        return;
    }
    match step {
        Prepare::Failed(err) => {
            state.borrow_mut().live.broadcast_busy = false;
            sync_flags(ui, state);
            notice(ui, err);
        }
        Prepare::Open { body } => {
            state.borrow_mut().live.broadcast_busy = false;
            open_preview(ui, state, &body);
            sync_flags(ui, state);
        }
        Prepare::Oauth { url, rid } => {
            if let Err(err) = opener::open(&url) {
                state.borrow_mut().live.broadcast_busy = false;
                sync_flags(ui, state);
                notice(ui, err.to_string());
                return;
            }
            let closed = Arc::new(AtomicBool::new(false));
            let abandon = Arc::new(AtomicBool::new(false));
            {
                let mut st = state.borrow_mut();
                st.live.oauth_closed = Some(closed.clone());
                st.live.oauth_abandon = Some(abandon.clone());
            }
            sync_flags(ui, state);
            let Some(session) = session(state) else {
                state.borrow_mut().live.broadcast_busy = false;
                sync_flags(ui, state);
                return;
            };
            background(
                move || (gen, after_popup(session, rid, closed, abandon)),
                land_popup,
            );
        }
    }
}

fn after_popup(
    session: Arc<zocket_protocol::Rc0743Session>,
    rid: String,
    closed: Arc<AtomicBool>,
    abandon: Arc<AtomicBool>,
) -> AfterPopup {
    loop {
        if abandon.load(Ordering::Relaxed) {
            return AfterPopup::Abandoned;
        }
        if closed.load(Ordering::Relaxed) {
            break;
        }
        std::thread::sleep(POPUP_POLL);
        if abandon.load(Ordering::Relaxed) {
            return AfterPopup::Abandoned;
        }
        if closed.load(Ordering::Relaxed) {
            break;
        }
        if let Ok(docs) = session.subscribe("userData", json!([])) {
            if user_data_has_livestream(&docs) {
                break;
            }
        }
    }
    if abandon.load(Ordering::Relaxed) {
        return AfterPopup::Abandoned;
    }
    match fetch_broadcast(session, rid) {
        Prepare::Open { body } => AfterPopup::Open { body },
        Prepare::Failed(err) => AfterPopup::Failed(err),
        Prepare::Oauth { .. } => AfterPopup::Failed("livestreamGet failed".into()),
    }
}

fn land_popup(ui: &App, state: &Shared, result: (u64, AfterPopup)) {
    let (gen, step) = result;
    {
        let mut st = state.borrow_mut();
        if st.live.broadcast_gen != gen {
            return;
        }
        st.live.broadcast_busy = false;
        st.live.oauth_closed = None;
        st.live.oauth_abandon = None;
    }
    sync_flags(ui, state);
    match step {
        AfterPopup::Abandoned => {}
        AfterPopup::Failed(err) => notice(ui, err),
        AfterPopup::Open { body } => open_preview(ui, state, &body),
    }
}

fn open_preview(ui: &App, state: &Shared, body: &Value) {
    let Some(parsed) = parse_camera_broadcast(body) else {
        notice(ui, "Livestream ID not found");
        return;
    };
    state.borrow_mut().camera.take();
    ui.set_broadcast_has_frame(false);
    ui.set_broadcast_image(slint::Image::default());
    let base = state
        .borrow()
        .setting_str("Broadcasting_media_server_url", "");
    let url = zocket_protocol::media_socket_url(&base, &parsed.socket_id);
    let socket = match MediaFeed::connect(&url) {
        Ok(socket) => Some(socket),
        Err(err) => {
            notice(ui, err);
            None
        }
    };
    let dir = std::env::temp_dir().join(format!(
        "zocket-bcast-{}-{}",
        std::process::id(),
        state.borrow().live.broadcast_gen
    ));
    let _ = std::fs::create_dir_all(&dir);
    let preview = dir.join("preview.jpg");
    let pump = if socket.is_some() {
        vrec::spawn_broadcast(&preview)
    } else {
        None
    };
    let noted = pump.is_none() && socket.is_some();
    if noted {
        notice(ui, "Could not open the camera");
    }
    let gen = state.borrow().live.broadcast_gen;
    let stream_id = parsed.stream_id.clone();
    let broadcast_id = parsed.broadcast_id.clone();
    let running = Running {
        gen,
        broadcast_id: broadcast_id.clone(),
        phase: STATUS_PREPARING.into(),
        minimized: false,
        dir,
        preview,
        pump,
        socket,
        seen: None,
        close_at: None,
        noted,
        cancel: Arc::new(AtomicBool::new(false)),
    };
    paint(ui, &running);
    state.borrow_mut().camera = Some(running);
    if stream_id.is_empty() || broadcast_id.is_empty() {
        return;
    }
    let Some(session) = session(state) else {
        return;
    };
    let cancel = state
        .borrow()
        .camera
        .as_ref()
        .map(|cam| cam.cancel.clone())
        .unwrap_or_else(|| Arc::new(AtomicBool::new(true)));
    background(
        move || (gen, wait_ready(session, stream_id, broadcast_id, cancel)),
        land_ready,
    );
}

fn wait_ready(
    session: Arc<zocket_protocol::Rc0743Session>,
    stream_id: String,
    broadcast_id: String,
    cancel: Arc<AtomicBool>,
) -> Result<(), String> {
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err("closed".into());
        }
        let status = session
            .call("livestreamStreamStatus", stream_status_params(&stream_id))
            .map_err(|err| err.to_string())?;
        if status_matches(&status, "active") {
            break;
        }
        if sleep_poll(&cancel) {
            return Err("closed".into());
        }
    }
    if cancel.load(Ordering::Relaxed) {
        return Err("closed".into());
    }
    session
        .call(
            "setLivestreamStatus",
            set_livestream_status_params(&broadcast_id, "testing"),
        )
        .map_err(|err| err.to_string())?;
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err("closed".into());
        }
        let status = session
            .call(
                "getBroadcastStatus",
                zocket_protocol::broadcast_status_params(&broadcast_id),
            )
            .map_err(|err| err.to_string())?;
        if status_matches(&status, "testing") {
            break;
        }
        if sleep_poll(&cancel) {
            return Err("closed".into());
        }
    }
    Ok(())
}

fn sleep_poll(cancel: &AtomicBool) -> bool {
    let step = std::time::Duration::from_millis(100);
    let mut left = STATUS_POLL;
    while left > std::time::Duration::ZERO {
        if cancel.load(Ordering::Relaxed) {
            return true;
        }
        let slice = step.min(left);
        std::thread::sleep(slice);
        left = left.saturating_sub(slice);
    }
    cancel.load(Ordering::Relaxed)
}

fn land_ready(ui: &App, state: &Shared, result: (u64, Result<(), String>)) {
    let (gen, result) = result;
    let still = state
        .borrow()
        .camera
        .as_ref()
        .is_some_and(|cam| cam.gen == gen && cam.phase == STATUS_PREPARING);
    if !still {
        return;
    }
    match result {
        Ok(()) => {
            let mut st = state.borrow_mut();
            let Some(cam) = st.camera.as_mut() else {
                return;
            };
            cam.phase = STATUS_READY.into();
            paint(ui, cam);
        }
        Err(err) if err == "closed" => {}
        Err(err) => notice(ui, err),
    }
}

fn start_live(ui: &App, state: &Shared) {
    let (broadcast_id, gen) = {
        let mut st = state.borrow_mut();
        let Some(cam) = st.camera.as_mut() else {
            return;
        };
        cam.phase = STATUS_STARTING.into();
        let broadcast_id = cam.broadcast_id.clone();
        let gen = cam.gen;
        paint(ui, cam);
        (broadcast_id, gen)
    };
    let rid = state.borrow().selected.clone();
    let Some(session) = session(state) else {
        return;
    };
    background(
        move || {
            session
                .call(
                    "setLivestreamStatus",
                    set_livestream_status_params(&broadcast_id, "live"),
                )
                .map_err(|err| err.to_string())?;
            session
                .call(
                    "saveRoomSettings",
                    camera_streaming_params(&rid, &broadcast_id),
                )
                .map_err(|err| err.to_string())?;
            Ok::<_, String>((gen, rid, camera_streaming_options(&broadcast_id)))
        },
        land_live,
    );
}

fn land_live(ui: &App, state: &Shared, result: Result<(u64, String, Value), String>) {
    match result {
        Ok((gen, rid, options)) => {
            let current = state.borrow().camera.as_ref().map(|cam| cam.gen);
            if current != Some(gen) {
                return;
            }
            apply_options(state, &rid, &options);
            {
                let mut st = state.borrow_mut();
                if let Some(cam) = st.camera.as_mut() {
                    if cam.phase == STATUS_STARTING {
                        cam.phase = STATUS_BROADCASTING.into();
                    }
                    paint(ui, cam);
                }
            }
            view::header(ui, state);
            if state.borrow().flex == "livestream" {
                view::flex(ui, state);
            }
        }
        Err(err) => notice(ui, err),
    }
}

fn stop_live(ui: &App, state: &Shared) {
    let (broadcast_id, gen) = {
        let mut st = state.borrow_mut();
        let Some(cam) = st.camera.as_mut() else {
            return;
        };
        cam.phase = STATUS_FINISHED.into();
        cam.close_at = Some(Instant::now() + STOP_CLOSE);
        let broadcast_id = cam.broadcast_id.clone();
        let gen = cam.gen;
        paint(ui, cam);
        (broadcast_id, gen)
    };
    let rid = state.borrow().selected.clone();
    let Some(session) = session(state) else {
        return;
    };
    background(
        move || {
            session
                .call(
                    "setBroadcastStatus",
                    set_broadcast_status_params(&broadcast_id, "complete"),
                )
                .map_err(|err| err.to_string())?;
            session
                .call("saveRoomSettings", camera_clear_params(&rid))
                .map_err(|err| err.to_string())?;
            Ok::<_, String>((gen, rid))
        },
        land_stop,
    );
}

fn land_stop(ui: &App, state: &Shared, result: Result<(u64, String), String>) {
    match result {
        Ok((gen, rid)) => {
            let current = state.borrow().camera.as_ref().map(|cam| cam.gen);
            if current != Some(gen) {
                return;
            }
            apply_options(state, &rid, &json!({}));
            {
                let mut st = state.borrow_mut();
                if st.selected == rid {
                    st.live.editing = false;
                    st.live.reseed = true;
                }
                if let Some(cam) = st.camera.as_mut() {
                    if let Some(pump) = cam.pump.take() {
                        vrec::stop_broadcast(pump);
                    }
                    cam.socket.take();
                }
            }
            view::header(ui, state);
            if state.borrow().flex == "livestream" && state.borrow().selected == rid {
                view::flex(ui, state);
            }
        }
        Err(err) => notice(ui, err),
    }
}

fn apply_options(state: &Shared, rid: &str, options: &Value) {
    let mut st = state.borrow_mut();
    if let Some(room) = st.rooms.iter_mut().find(|room| room.id == rid) {
        if !room.room.is_object() {
            room.room = json!({});
        }
        if let Some(object) = room.room.as_object_mut() {
            object.insert("streamingOptions".into(), options.clone());
        }
    }
}

fn abandon(state: &Shared) {
    let mut st = state.borrow_mut();
    if let Some(flag) = &st.live.oauth_abandon {
        flag.store(true, Ordering::Relaxed);
    }
    st.live.oauth_closed = None;
    st.live.oauth_abandon = None;
    st.live.broadcast_busy = false;
    st.live.broadcast_gen = st.live.broadcast_gen.wrapping_add(1);
    st.camera.take();
}

fn hide(ui: &App) {
    ui.set_broadcast_open(false);
    ui.set_broadcast_has_frame(false);
    ui.set_broadcast_image(slint::Image::default());
    ui.set_broadcast_min(false);
}

fn paint(ui: &App, cam: &Running) {
    ui.set_broadcast_open(true);
    ui.set_broadcast_min(cam.minimized);
    ui.set_broadcast_phase(cam.phase.clone().into());
    ui.set_broadcast_status(status_label(&cam.phase).into());
    place(ui);
}

fn place(ui: &App) {
    let scale = ui.window().scale_factor().max(0.01);
    let width = ui.window().size().width as f32 / scale;
    let height = ui.window().size().height as f32 / scale;
    if width <= 400.0 {
        ui.set_broadcast_x(0.0);
        ui.set_broadcast_y((height - 300.0).max(0.0));
    } else {
        ui.set_broadcast_x((width - 395.0).max(0.0));
        ui.set_broadcast_y(120.0);
    }
}

pub(crate) fn sync_flags(ui: &App, state: &Shared) {
    let (busy, waiting, enabled) = {
        let st = state.borrow();
        (
            st.live.broadcast_busy,
            st.live.oauth_closed.is_some(),
            st.setting_bool("Broadcasting_enabled", false),
        )
    };
    if ui.get_broadcast_oauth() != waiting {
        ui.set_broadcast_oauth(waiting);
    }
    let form = ui.global::<crate::LiveForm>();
    if form.get_broadcast_busy() != busy {
        form.set_broadcast_busy(busy);
    }
    if form.get_oauth_wait() != waiting {
        form.set_oauth_wait(waiting);
    }
    if form.get_broadcast_enabled() != enabled {
        form.set_broadcast_enabled(enabled);
    }
}
