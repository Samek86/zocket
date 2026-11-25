//! Share location from the `+` menu.
//!
//! 0.74.3 watches `navigator.geolocation` while MapView is enabled and a Google
//! key is set. This client asks GeoClue for the same fix. The confirm dialog
//! is `modal.open` of the static map (`Share_Location_Title`, Send, Cancel).
//! Send is DDP `sendMessage` with a GeoJSON point. Escape cancels and does
//! not send. Enter confirms, and an IME preedit still owns Enter.

use std::process::{Command, Stdio};
use std::time::Duration;

use zocket_protocol::{message_from_value, meteor_id, GeoPoint, Session};

use crate::{background, notice, session, App, Shared};

pub struct LocationDraft {
    pub room_id: String,
    pub point: GeoPoint,
}

/// One attempt after login, once MapView is on and the key is set.
pub fn ensure_watch(state: &Shared) {
    let start = {
        let st = state.borrow();
        if st.session.is_none() || st.geo_watch {
            return;
        }
        st.setting_bool("MapView_Enabled", false)
            && !st.setting_str("MapView_GMapsAPIKey", "").is_empty()
    };
    if !start {
        return;
    }
    state.borrow_mut().geo_watch = true;
    std::thread::spawn(|| {
        let point = geoclue_fix();
        let _ = slint::invoke_from_event_loop(move || {
            crate::CONTEXT.with(|context| {
                let context = context.borrow();
                if let Some((_ui, state)) = context.as_ref() {
                    state.borrow_mut().geo = point;
                }
            });
        });
    });
}

pub fn open(ui: &App, state: &Shared) {
    if ui.get_location_open() {
        return;
    }
    let Some(session) = session(state) else {
        return;
    };
    let (point, key, room) = {
        let st = state.borrow();
        let Some(point) = st.geo else {
            return;
        };
        (
            point,
            st.setting_str("MapView_GMapsAPIKey", ""),
            st.selected.clone(),
        )
    };
    if room.is_empty() || key.is_empty() {
        return;
    }
    state.borrow_mut().location = Some(LocationDraft {
        room_id: room,
        point,
    });
    ui.set_location_has_image(false);
    ui.set_location_image(slint::Image::default());
    ui.set_location_open(true);
    let url = zocket_protocol::preview_map(point, &key);
    background(
        move || {
            session
                .fetch_preview_image(&url)
                .ok()
                .and_then(|bytes| decode_map(&bytes))
        },
        |ui, state, pixels| {
            if !ui.get_location_open() || state.borrow().location.is_none() {
                return;
            }
            if let Some(pixels) = pixels {
                ui.set_location_image(slint::Image::from_rgba8(pixels));
                ui.set_location_has_image(true);
            }
        },
    );
}

pub fn dismiss(ui: &App, state: &Shared) {
    state.borrow_mut().location = None;
    ui.set_location_open(false);
    ui.set_location_has_image(false);
    ui.set_location_image(slint::Image::default());
    ui.invoke_focus_composer();
}

pub fn confirm(ui: &App, state: &Shared) {
    let draft = state.borrow_mut().location.take();
    ui.set_location_open(false);
    ui.set_location_has_image(false);
    ui.set_location_image(slint::Image::default());
    ui.invoke_focus_composer();
    let Some(draft) = draft else {
        return;
    };
    let Some(session) = session(state) else {
        return;
    };
    background(
        move || -> Result<zocket_protocol::ChatMessage, String> {
            let id = meteor_id();
            let params = zocket_protocol::location_params(&id, &draft.room_id, draft.point);
            let result = session
                .call("sendMessage", params)
                .map_err(|err| err.to_string())?;
            Ok(message_from_value(&result))
        },
        |ui, state, result| match result {
            Ok(message) => crate::push_sent(ui, state, message),
            Err(err) => notice(ui, err),
        },
    );
}

fn decode_map(bytes: &[u8]) -> Option<slint::SharedPixelBuffer<slint::Rgba8Pixel>> {
    let image = image::load_from_memory(bytes).ok()?.into_rgba8();
    let (w, h) = image.dimensions();
    if w == 0 || h == 0 {
        return None;
    }
    Some(slint::SharedPixelBuffer::clone_from_slice(
        image.as_raw(),
        w,
        h,
    ))
}

/// GeoClue2 on the system bus: the desktop stand-in for `watchPosition`.
fn geoclue_fix() -> Option<GeoPoint> {
    let created = busctl(&[
        "call",
        "org.freedesktop.GeoClue2",
        "/org/freedesktop/GeoClue2/Manager",
        "org.freedesktop.GeoClue2.Manager",
        "GetClient",
    ])?;
    let path = object_path(&created)?;
    let _ = busctl(&[
        "set-property",
        "org.freedesktop.GeoClue2",
        &path,
        "org.freedesktop.GeoClue2.Client",
        "DesktopId",
        "s",
        "zocket",
    ]);
    let _ = busctl(&[
        "set-property",
        "org.freedesktop.GeoClue2",
        &path,
        "org.freedesktop.GeoClue2.Client",
        "RequestedAccuracyLevel",
        "u",
        "8",
    ]);
    busctl(&[
        "call",
        "org.freedesktop.GeoClue2",
        &path,
        "org.freedesktop.GeoClue2.Client",
        "Start",
    ])?;
    let mut point = None;
    for _ in 0..8 {
        if let Some(found) = read_location(&path) {
            point = Some(found);
            break;
        }
        std::thread::sleep(Duration::from_millis(400));
    }
    let _ = busctl(&[
        "call",
        "org.freedesktop.GeoClue2",
        &path,
        "org.freedesktop.GeoClue2.Client",
        "Stop",
    ]);
    point
}

fn read_location(client: &str) -> Option<GeoPoint> {
    let location = busctl(&[
        "get-property",
        "org.freedesktop.GeoClue2",
        client,
        "org.freedesktop.GeoClue2.Client",
        "Location",
    ])?;
    let path = object_path(&location)?;
    if path == "/" {
        return None;
    }
    let latitude = dbus_f64(&busctl(&[
        "get-property",
        "org.freedesktop.GeoClue2",
        &path,
        "org.freedesktop.GeoClue2.Location",
        "Latitude",
    ])?)?;
    let longitude = dbus_f64(&busctl(&[
        "get-property",
        "org.freedesktop.GeoClue2",
        &path,
        "org.freedesktop.GeoClue2.Location",
        "Longitude",
    ])?)?;
    if !latitude.is_finite() || !longitude.is_finite() {
        return None;
    }
    Some(GeoPoint {
        latitude,
        longitude,
    })
}

fn busctl(args: &[&str]) -> Option<String> {
    let output = Command::new("timeout")
        .args(["--signal=KILL", "2", "busctl"])
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

fn object_path(text: &str) -> Option<String> {
    let token = text.split_whitespace().nth(1).unwrap_or(text);
    let token = token.trim_matches('"');
    if token.starts_with('/') {
        Some(token.to_string())
    } else {
        None
    }
}

fn dbus_f64(text: &str) -> Option<f64> {
    let token = text.split_whitespace().nth(1).unwrap_or(text);
    let value = token.parse::<f64>().ok()?;
    value.is_finite().then_some(value)
}
