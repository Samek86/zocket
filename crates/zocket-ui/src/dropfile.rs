//! File drag onto the open room.
//!
//! winit reports `HoveredFile` / `DroppedFile` for an OS file drag (the same
//! drags `dragenter` accepts: not plain text). The pointer has to be inside
//! the room column, which is `.dropzone`. Once that happens the overlay stays
//! up until the drag leaves the window, because 0.74.3 pins it over the whole
//! viewport. A drop then joins the upload queue. `fileUpload` pops, so the
//! last file is previewed first.

use std::cell::RefCell;
use std::path::PathBuf;
use std::time::Duration;

use slint::ComponentHandle;
use zocket_protocol::{over_room, show_overlay, RoomColumn};

use crate::upload;
use crate::{App, Shared};

struct Drag {
    hovering: bool,
    x: f32,
    y: f32,
    have_cursor: bool,
    paths: Vec<PathBuf>,
    armed: bool,
}

impl Drag {
    fn new() -> Self {
        Self {
            hovering: false,
            x: 0.0,
            y: 0.0,
            have_cursor: false,
            paths: Vec::new(),
            armed: false,
        }
    }
}

thread_local! {
    static DRAG: RefCell<Drag> = RefCell::new(Drag::new());
}

pub fn cursor() -> Option<(f32, f32)> {
    DRAG.with(|drag| {
        let drag = drag.borrow();
        drag.have_cursor.then_some((drag.x, drag.y))
    })
}

pub fn move_cursor(ui: &App, state: &Shared, x: f32, y: f32) {
    DRAG.with(|drag| {
        let mut drag = drag.borrow_mut();
        drag.x = x;
        drag.y = y;
        drag.have_cursor = true;
        let hovering = drag.hovering;
        drop(drag);
        if hovering {
            paint(ui, state);
        }
    });
}

pub fn hover(ui: &App, state: &Shared) {
    DRAG.with(|drag| drag.borrow_mut().hovering = true);
    paint(ui, state);
}

pub fn cancel(ui: &App) {
    DRAG.with(|drag| {
        let mut drag = drag.borrow_mut();
        drag.hovering = false;
        if !drag.armed {
            drag.paths.clear();
        }
    });
    ui.set_drop_over(false);
}

pub fn dropped(ui: &App, state: &Shared, path: PathBuf) {
    let accept = ui.get_drop_over() || overlay_now(ui, state);
    if !accept {
        return;
    }
    let start = DRAG.with(|drag| {
        let mut drag = drag.borrow_mut();
        drag.paths.push(path);
        let start = !drag.armed;
        drag.armed = true;
        start
    });
    if start {
        slint::Timer::single_shot(Duration::from_millis(40), flush_drop);
    }
}

/// Hide the overlay when the room it belonged to is gone.
pub fn sync(ui: &App, state: &Shared) {
    if ui.get_drop_over() && !can_drop(ui, state) {
        ui.set_drop_over(false);
    }
}

fn flush_drop() {
    let paths = DRAG.with(|drag| {
        let mut drag = drag.borrow_mut();
        drag.armed = false;
        drag.hovering = false;
        std::mem::take(&mut drag.paths)
    });
    crate::CONTEXT.with(|context| {
        let context = context.borrow();
        let Some((weak, state)) = context.as_ref() else {
            return;
        };
        let Some(ui) = weak.upgrade() else {
            return;
        };
        ui.set_drop_over(false);
        upload::enqueue_paths(&ui, state, paths);
    });
}

fn paint(ui: &App, state: &Shared) {
    let hovering = DRAG.with(|drag| drag.borrow().hovering);
    let show = if ui.get_drop_over() && hovering {
        can_drop(ui, state)
    } else {
        hovering && overlay_now(ui, state)
    };
    if ui.get_drop_over() != show {
        ui.set_drop_over(show);
    }
}

fn overlay_now(ui: &App, state: &Shared) -> bool {
    let over = DRAG.with(|drag| {
        let drag = drag.borrow();
        if !drag.have_cursor {
            return false;
        }
        over_room(room_column(ui), drag.x, drag.y)
    });
    show_overlay(over, can_drop(ui, state), true)
}

fn can_drop(ui: &App, state: &Shared) -> bool {
    if ui.get_screen() != "main" || !ui.get_room_open() {
        return false;
    }
    let st = state.borrow();
    let Some(room) = st.room() else {
        return false;
    };
    let loaded = room.room.is_object();
    let read_only = room.room.get("ro").and_then(|value| value.as_bool()) == Some(true);
    let muted_owned: Vec<String> = room
        .room
        .get("muted")
        .and_then(|value| value.as_array())
        .map(|list| {
            list.iter()
                .filter_map(|value| value.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    let muted_is_array = room
        .room
        .get("muted")
        .and_then(|value| value.as_array())
        .is_some();
    let muted_refs: Vec<&str> = muted_owned.iter().map(String::as_str).collect();
    let muted = muted_is_array.then_some(muted_refs.as_slice());
    let my_id = st
        .me
        .get("_id")
        .and_then(|value| value.as_str())
        .unwrap_or("");
    let owner = st
        .room_roles
        .get(my_id)
        .is_some_and(|roles| roles.iter().any(|role| role == "owner"));
    zocket_protocol::user_can_drop(loaded, read_only, muted, &st.my_username(), owner)
}

pub fn room_column(ui: &App) -> RoomColumn {
    let scale = ui.window().scale_factor();
    let width = ui.window().size().width as f32 / scale;
    let height = ui.window().size().height as f32 / scale;
    let strip = if ui.get_show_servers() { 68.0 } else { 0.0 };
    let flex = if ui.get_flex_open() { 400.0 } else { 0.0 };
    RoomColumn {
        left: strip + 280.0,
        right: width - flex,
        top: 0.0,
        bottom: height,
    }
}
