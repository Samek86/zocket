//! Composer file picker, preview, and the `.upload-progress` bar.
//!
//! `messageBoxActions.js` adds Computer under `+` when `FileUpload_Enabled`
//! is on. The file input is `multiple`. `fileUpload` pops that list, so the
//! last chosen file is previewed first. Send starts that upload and opens
//! the next preview. Cancel, or a file the preview refuses, stops the rest.
//! A drop on the room calls the same path (`dropfile.rs`). `fileUpload.js` then
//! checks the type, size and emptiness, and asks for a name and description.
//! UploadFS is not practical here, so the bytes go to `rooms.upload/:rid`.
//! The bar is the `room.html` row: `[n%] name` and Cancel, which aborts the
//! request. Images preview inline; other files keep the title and download.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;

use zocket_protocol::{
    check_upload, format_upload_bytes, max_file_bytes, mime_from_name, percent, progress_label,
    UploadBlock, UploadPolicy, UploadSpec, CANCELLED, DEFAULT_WHITELIST,
};

use crate::i18n::{t, tf};
use crate::{background, model, notice, session, App, Shared, UploadBar};

/// One file waiting for the preview, or the file the preview is showing.
pub struct Picked {
    pub name: String,
    pub mime: String,
    pub bytes: Vec<u8>,
    /// First frame of a `video/*` file under 10MB. `fileUpload.js` shows a
    /// `<video>` for that case; this client has no video surface in the dialog.
    pub poster: Vec<u8>,
}

/// One upload the bar is drawing. The worker shares `sent` and `cancel`.
pub struct Live {
    pub id: i32,
    pub name: String,
    pub sent: Arc<AtomicU64>,
    pub total: u64,
    pub cancel: Arc<AtomicBool>,
    pub error: String,
}

const PREVIEW_LIMIT: usize = 10 * 1_000_000;

pub fn pick(ui: &App, state: &Shared) {
    if ui.get_upload_open() {
        return;
    }
    let lang = state.borrow().lang.clone();
    let gate = policy(&state.borrow());
    if !gate.enabled {
        notice(ui, t(&lang, "FileUpload_Disabled"));
        return;
    }
    if gate.direct_room && !gate.direct_enabled {
        notice(ui, t(&lang, "File_not_allowed_direct_messages"));
        return;
    }
    // The dialog has to run on the UI thread. `rfd` on a worker never
    // opens on the desktops where the admin import picker (UI thread) works.
    let Some(paths) = rfd::FileDialog::new().pick_files() else {
        return;
    };
    background(
        move || load_paths(&paths),
        |ui, state, pick| match pick {
            // `fileUpload` does `files.pop()`: last selected file first.
            Pick::Files(files) => enqueue(ui, state, queue_picked(files)),
            Pick::Failed(err) => notice(ui, err),
        },
    );
}

enum Pick {
    Files(Vec<Picked>),
    Failed(String),
}

/// Computer's `multiple` input, in the order `fileUpload` previews them.
fn queue_picked(files: Vec<Picked>) -> Vec<Picked> {
    zocket_protocol::preview_order(files)
}

fn load_paths(paths: &[std::path::PathBuf]) -> Pick {
    let mut files = Vec::new();
    for path in paths {
        let Some(name) = path
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
        else {
            continue;
        };
        if name.is_empty() {
            continue;
        }
        match std::fs::read(path) {
            Ok(bytes) => files.push(Picked {
                mime: mime_from_name(&name).unwrap_or("").to_string(),
                name,
                bytes,
                poster: Vec::new(),
            }),
            Err(err) => return Pick::Failed(err.to_string()),
        }
    }
    Pick::Files(files)
}

/// Files dropped on the room. The last one is previewed first (`files.pop()`).
pub fn enqueue_paths(_ui: &App, _state: &Shared, paths: Vec<std::path::PathBuf>) {
    if paths.is_empty() {
        return;
    }
    background(
        move || load_dropped(&paths),
        |ui, state, loaded| match loaded {
            Dropped::Files(files) => enqueue(ui, state, files),
            Dropped::Failed(err) => notice(ui, err),
        },
    );
}

enum Dropped {
    Files(Vec<Picked>),
    Failed(String),
}

fn load_dropped(paths: &[std::path::PathBuf]) -> Dropped {
    let mut files = Vec::new();
    let mut error = None;
    for path in paths {
        let Some(name) = path
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
            .filter(|name| !name.is_empty())
        else {
            continue;
        };
        match std::fs::read(path) {
            Ok(bytes) => files.push(Picked {
                mime: mime_from_name(&name).unwrap_or("").to_string(),
                name,
                bytes,
                poster: Vec::new(),
            }),
            Err(err) => error = Some(err.to_string()),
        }
    }
    if files.is_empty() {
        return Dropped::Failed(error.unwrap_or_else(|| "File empty".into()));
    }
    Dropped::Files(zocket_protocol::preview_order(files))
}

/// Clipboard image. Same preview and bar as a picked file.
pub fn enqueue_png(ui: &App, state: &Shared, bytes: Vec<u8>) {
    enqueue(
        ui,
        state,
        vec![Picked {
            name: "pasted-image.png".into(),
            mime: "image/png".into(),
            bytes,
            poster: Vec::new(),
        }],
    );
}

pub fn enqueue(ui: &App, state: &Shared, files: Vec<Picked>) {
    if files.is_empty() {
        return;
    }
    {
        let mut st = state.borrow_mut();
        if st.selected.is_empty() {
            return;
        }
        for file in files {
            st.upload_queue.push_back(file);
        }
    }
    if !ui.get_upload_open() {
        open_next(ui, state);
    }
}

/// Direct upload without the preview dialog (image editor Send).
pub fn send_direct(
    ui: &App,
    state: &Shared,
    room: String,
    name: String,
    mime: String,
    bytes: Vec<u8>,
) {
    let direct = state
        .borrow()
        .rooms
        .iter()
        .find(|candidate| candidate.id == room)
        .is_some_and(|candidate| candidate.kind == "d");
    if let Err(err) = check_for_room(&state.borrow(), direct, &name, &mime, bytes.len() as u64) {
        notice(ui, err);
        return;
    }
    start(ui, state, room, name, mime, bytes, String::new());
}

pub fn confirm(ui: &App, state: &Shared) {
    let name_field = ui.get_upload_name().to_string();
    let description = ui.get_upload_description().to_string();
    let draft = state.borrow_mut().upload_draft.take();
    close_preview(ui);
    let Some(draft) = draft else {
        return;
    };
    let name = if name_field.trim().is_empty() {
        draft.name.clone()
    } else {
        name_field
    };
    let room = state.borrow().selected.clone();
    if room.is_empty() {
        state.borrow_mut().upload_queue.clear();
        notice(ui, t(&state.borrow().lang, "FileUpload_Disabled"));
        return;
    }
    if let Err(block) = check_upload(
        &policy(&state.borrow()),
        &draft.name,
        &draft.mime,
        draft.bytes.len() as u64,
    ) {
        state.borrow_mut().upload_queue.clear();
        notice(ui, block_text(&state.borrow().lang, &block));
        return;
    }
    let mime = if draft.mime.is_empty() {
        "application/octet-stream".into()
    } else {
        draft.mime
    };
    start(ui, state, room, name, mime, draft.bytes, description);
    open_next(ui, state);
}

pub fn dismiss(ui: &App, state: &Shared) {
    state.borrow_mut().upload_draft = None;
    state.borrow_mut().upload_queue.clear();
    close_preview(ui);
}

pub fn stop(ui: &App, state: &Shared, id: i32) {
    let mut st = state.borrow_mut();
    let error = st
        .uploads
        .iter()
        .find(|live| live.id == id)
        .map(|live| !live.error.is_empty())
        .unwrap_or(false);
    if error {
        st.uploads.retain(|live| live.id != id);
    } else if let Some(live) = st.uploads.iter().find(|live| live.id == id) {
        live.cancel.store(true, Ordering::Relaxed);
    }
    drop(st);
    paint(ui, state);
}

pub fn reset(ui: &App, state: &Shared) {
    for live in &state.borrow().uploads {
        live.cancel.store(true, Ordering::Relaxed);
    }
    {
        let mut st = state.borrow_mut();
        st.uploads.clear();
        st.upload_queue.clear();
        st.upload_draft = None;
    }
    close_preview(ui);
    paint(ui, state);
}

pub fn tick(ui: &App, state: &Shared) {
    if state
        .borrow()
        .uploads
        .iter()
        .any(|live| live.error.is_empty())
    {
        paint(ui, state);
    }
}

pub fn finished(ui: &App, state: &Shared, (id, result): (i32, Result<(), String>)) {
    let cancelled = {
        let st = state.borrow();
        let Some(live) = st.uploads.iter().find(|live| live.id == id) else {
            return;
        };
        live.cancel.load(Ordering::Relaxed)
            || result.as_ref().err().map(String::as_str) == Some(CANCELLED)
    };
    {
        let mut st = state.borrow_mut();
        if cancelled || result.is_ok() {
            st.uploads.retain(|live| live.id != id);
        } else if let Err(err) = result {
            if let Some(live) = st.uploads.iter_mut().find(|live| live.id == id) {
                live.error = err;
            }
        }
    }
    paint(ui, state);
}

fn open_next(ui: &App, state: &Shared) {
    let picked = state.borrow_mut().upload_queue.pop_front();
    let Some(picked) = picked else {
        return;
    };
    if let Err(block) = check_upload(
        &policy(&state.borrow()),
        &picked.name,
        &picked.mime,
        picked.bytes.len() as u64,
    ) {
        state.borrow_mut().upload_queue.clear();
        notice(ui, block_text(&state.borrow().lang, &block));
        return;
    }
    let image = preview_image(&picked.mime, &picked.bytes).or_else(|| {
        if picked.mime.starts_with("video/")
            && !picked.bytes.is_empty()
            && picked.bytes.len() <= PREVIEW_LIMIT
        {
            decode_png(&picked.poster)
        } else {
            None
        }
    });
    let summary = if image.is_some() {
        String::new()
    } else {
        format!(
            "{} - {}",
            picked.name,
            format_upload_bytes(picked.bytes.len() as u64)
        )
    };
    ui.set_upload_name(picked.name.clone().into());
    ui.set_upload_description("".into());
    ui.set_upload_summary(summary.into());
    match image {
        Some(image) => {
            ui.set_upload_preview(image);
            ui.set_upload_has_preview(true);
        }
        None => {
            ui.set_upload_preview(slint::Image::default());
            ui.set_upload_has_preview(false);
        }
    }
    state.borrow_mut().upload_draft = Some(picked);
    ui.set_upload_open(true);
}

fn decode_png(bytes: &[u8]) -> Option<slint::Image> {
    if bytes.is_empty() {
        return None;
    }
    let image = image::load_from_memory(bytes).ok()?.into_rgba8();
    let (w, h) = image.dimensions();
    if w == 0 || h == 0 || w > 2000 || h > 2000 {
        return None;
    }
    Some(slint::Image::from_rgba8(
        slint::SharedPixelBuffer::clone_from_slice(image.as_raw(), w, h),
    ))
}

fn preview_image(mime: &str, bytes: &[u8]) -> Option<slint::Image> {
    if !mime.starts_with("image/") || bytes.len() > PREVIEW_LIMIT || bytes.is_empty() {
        return None;
    }
    let image = image::load_from_memory(bytes).ok()?.into_rgba8();
    let (w, h) = image.dimensions();
    let long = w.max(h);
    let image = if long > 480 {
        let scale = 480.0 / long as f32;
        crate::emoji::scale_rgba(
            &image,
            ((w as f32) * scale).round().max(1.0) as u32,
            ((h as f32) * scale).round().max(1.0) as u32,
        )
    } else {
        image
    };
    let (w, h) = image.dimensions();
    Some(slint::Image::from_rgba8(
        slint::SharedPixelBuffer::clone_from_slice(image.as_raw(), w, h),
    ))
}

fn start(
    ui: &App,
    state: &Shared,
    room: String,
    name: String,
    mime: String,
    bytes: Vec<u8>,
    description: String,
) {
    let Some(session) = session(state) else {
        return;
    };
    let id = {
        let mut st = state.borrow_mut();
        st.upload_seq = st.upload_seq.wrapping_add(1);
        st.upload_seq
    };
    let sent = Arc::new(AtomicU64::new(0));
    let cancel = Arc::new(AtomicBool::new(false));
    let total = bytes.len() as u64;
    state.borrow_mut().uploads.push(Live {
        id,
        name: name.clone(),
        sent: sent.clone(),
        total,
        cancel: cancel.clone(),
        error: String::new(),
    });
    paint(ui, state);
    let spec = UploadSpec {
        room_id: room,
        name,
        mime,
        bytes,
        description,
        msg: String::new(),
    };
    background(
        move || {
            let transfer = zocket_protocol::Transfer {
                sent,
                total,
                cancel,
            };
            let result = session
                .upload_tracked(spec, Some(transfer))
                .map(|_| ())
                .map_err(|err| err.to_string());
            (id, result)
        },
        finished,
    );
}

fn paint(ui: &App, state: &Shared) {
    let lang = state.borrow().lang.clone();
    let cancel = t(&lang, "Cancel").to_uppercase();
    let close = t(&lang, "close").to_uppercase();
    let rows: Vec<UploadBar> = state
        .borrow()
        .uploads
        .iter()
        .map(|live| {
            let pct = percent(live.sent.load(Ordering::Relaxed), live.total);
            let error = !live.error.is_empty();
            UploadBar {
                id: live.id,
                text: if error {
                    live.error.clone().into()
                } else {
                    progress_label(pct, &live.name).into()
                },
                percent: f32::from(pct) / 100.0,
                error,
                action: if error { close.clone() } else { cancel.clone() }.into(),
            }
        })
        .collect();
    ui.set_uploads(model(rows));
}

fn close_preview(ui: &App) {
    ui.set_upload_open(false);
    ui.set_upload_has_preview(false);
    ui.set_upload_preview(slint::Image::default());
    ui.set_upload_summary("".into());
}

fn policy(st: &crate::State) -> UploadPolicy {
    policy_for(st, st.room().is_some_and(|room| room.kind == "d"))
}

fn policy_for(st: &crate::State, direct_room: bool) -> UploadPolicy {
    UploadPolicy {
        enabled: st.setting_bool("FileUpload_Enabled", true),
        direct_enabled: st.setting_bool("FileUpload_Enabled_Direct", true),
        direct_room,
        whitelist: st.setting_str("FileUpload_MediaTypeWhiteList", DEFAULT_WHITELIST),
        max_bytes: max_file_bytes(st.settings.get("FileUpload_MaxFileSize")),
    }
}

/// Validate one scheduled-send attachment against the upload policy of
/// its target room (which may not be the open room).
pub fn check_for_room(
    st: &crate::State,
    direct_room: bool,
    name: &str,
    mime: &str,
    size: u64,
) -> Result<(), String> {
    check_upload(&policy_for(st, direct_room), name, mime, size)
        .map_err(|block| block_text(&st.lang, &block))
}

pub fn block_text(lang: &str, block: &UploadBlock) -> String {
    match block {
        UploadBlock::Disabled => t(lang, "FileUpload_Disabled"),
        UploadBlock::Direct => t(lang, "File_not_allowed_direct_messages"),
        UploadBlock::Empty => t(lang, "FileUpload_File_Empty"),
        UploadBlock::Type { shown } => {
            format!("{}\n{shown}", t(lang, "FileUpload_MediaType_NotAccepted"))
        }
        UploadBlock::Size { limit } => tf(
            lang,
            "File_exceeds_allowed_size_of_bytes",
            &[("size", limit)],
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::block_text;
    use zocket_protocol::UploadBlock;

    #[test]
    fn multiple_files_are_previewed_last_first() {
        let queued = super::queue_picked(vec![
            super::Picked {
                name: "a.png".into(),
                mime: "image/png".into(),
                bytes: vec![1],
                poster: Vec::new(),
            },
            super::Picked {
                name: "b.txt".into(),
                mime: "text/plain".into(),
                bytes: vec![2],
                poster: Vec::new(),
            },
            super::Picked {
                name: "c.pdf".into(),
                mime: "application/pdf".into(),
                bytes: vec![3],
                poster: Vec::new(),
            },
        ]);
        let names: Vec<&str> = queued.iter().map(|file| file.name.as_str()).collect();
        assert_eq!(names, ["c.pdf", "b.txt", "a.png"]);
    }

    #[test]
    fn a_refused_file_uses_the_0743_strings() {
        assert_eq!(block_text("en", &UploadBlock::Empty), "File empty");
        assert_eq!(
            block_text("ja", &UploadBlock::Disabled),
            "ファイルのアップロードは無効になっています。"
        );
        assert_eq!(
            block_text(
                "en",
                &UploadBlock::Size {
                    limit: "1 KB".into()
                }
            ),
            "File exceeds allowed size of 1 KB."
        );
    }
}
