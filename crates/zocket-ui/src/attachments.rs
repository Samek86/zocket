//! All-rooms attachments collection (Zocket.Chat-only): every joined
//! room's `roomFilesWithSearchText` list fanned out in parallel, merged
//! newest-first, with type/room/search filters, image thumbnails, a
//! Space QuickLook preview, a large preview pane for the selected row,
//! and an explicit jump button to the exact message the file was
//! attached to (row click only selects).

use std::collections::HashMap;

use serde_json::{json, Value};
use slint::ComponentHandle;
use zocket_protocol::Session;

use crate::{background, model, notice, session, App, AttachChip, AttachRow, Shared};

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub id: String,
    pub room_id: String,
    pub room_label: String,
    pub name: String,
    pub mime: String,
    pub user: String,
    /// ISO timestamp (`uploadedAt`), empty when the server sent none.
    pub uploaded: String,
    pub size: i64,
    pub url: String,
    /// Message id when the file document carries one; usually empty, in
    /// which case the jump searches history for the file id.
    pub message_id: String,
}

pub struct AttachState {
    pub items: Vec<Item>,
    pub loading: bool,
    pub loaded: bool,
    pub gen: u64,
    /// "all" | "image" | "text" | "pdf" | "other"
    pub kind: String,
    /// Room id filter; empty is every room.
    pub room: String,
    pub query: String,
    /// Index into the filtered list.
    pub selected: usize,
    pub thumbs: HashMap<String, Option<slint::Image>>,
    pub preview: bool,
    pub preview_text: String,
    pub preview_note: String,
    pub preview_image: Option<slint::Image>,
    pub preview_gen: u64,
}

impl Default for AttachState {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            loading: false,
            loaded: false,
            gen: 0,
            kind: "all".into(),
            room: String::new(),
            query: String::new(),
            selected: 0,
            thumbs: HashMap::new(),
            preview: false,
            preview_text: String::new(),
            preview_note: String::new(),
            preview_image: None,
            preview_gen: 0,
        }
    }
}

pub fn extension(name: &str) -> String {
    name.rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_lowercase())
        .filter(|ext| !ext.is_empty() && ext.len() <= 10)
        .unwrap_or_default()
}

/// Filter bucket for one file: image / text / pdf / other.
pub fn kind_of(mime: &str, name: &str) -> &'static str {
    let ext = extension(name);
    if mime.starts_with("image/")
        || matches!(
            ext.as_str(),
            "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "svg" | "avif"
        )
    {
        return "image";
    }
    if mime == "application/pdf" || ext == "pdf" {
        return "pdf";
    }
    if mime.starts_with("text/")
        || matches!(
            mime,
            "application/json" | "application/xml" | "application/x-yaml"
        )
        || matches!(
            ext.as_str(),
            "txt"
                | "md"
                | "log"
                | "csv"
                | "tsv"
                | "json"
                | "xml"
                | "yml"
                | "yaml"
                | "toml"
                | "ini"
                | "rs"
                | "py"
                | "js"
                | "ts"
                | "html"
                | "css"
                | "sh"
                | "ps1"
                | "bat"
                | "c"
                | "h"
                | "cpp"
                | "java"
                | "go"
                | "sql"
        )
    {
        return "text";
    }
    "other"
}

pub fn format_size(size: i64) -> String {
    if size <= 0 {
        return String::new();
    }
    let size = size as f64;
    if size < 1024.0 {
        format!("{} B", size as i64)
    } else if size < 1024.0 * 1024.0 {
        format!("{:.1} KB", size / 1024.0)
    } else if size < 1024.0 * 1024.0 * 1024.0 {
        format!("{:.1} MB", size / (1024.0 * 1024.0))
    } else {
        format!("{:.1} GB", size / (1024.0 * 1024.0 * 1024.0))
    }
}

fn text(doc: &Value, pointer: &str) -> String {
    doc.pointer(pointer)
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string()
}

/// One `roomFilesWithSearchText` document as a collection row.
pub fn parse_file(doc: &Value, room_id: &str, room_label: &str) -> Option<Item> {
    let id = text(doc, "/_id");
    let name = text(doc, "/name");
    if id.is_empty() || name.is_empty() {
        return None;
    }
    let path = text(doc, "/path");
    let url = if path.starts_with("/file-upload/") {
        path
    } else {
        zocket_protocol::file_upload_path(&id, &name)
    };
    let user = {
        let user = text(doc, "/user/username");
        if user.is_empty() {
            text(doc, "/userId")
        } else {
            user
        }
    };
    Some(Item {
        room_id: {
            let rid = text(doc, "/rid");
            if rid.is_empty() {
                room_id.to_string()
            } else {
                rid
            }
        },
        room_label: room_label.to_string(),
        mime: text(doc, "/type"),
        uploaded: doc
            .get("uploadedAt")
            .map(|v| zocket_protocol::ts_string(Some(v)))
            .unwrap_or_default(),
        size: doc.get("size").and_then(|v| v.as_i64()).unwrap_or(0),
        message_id: text(doc, "/messageId"),
        id,
        name,
        user,
        url,
    })
}

/// Merge per-room lists: dedupe by file id, newest first.
pub fn merge(mut items: Vec<Item>) -> Vec<Item> {
    items.sort_by(|a, b| b.uploaded.cmp(&a.uploaded).then_with(|| a.id.cmp(&b.id)));
    items.dedup_by(|a, b| a.id == b.id);
    items
}

pub fn filtered(state: &AttachState) -> Vec<Item> {
    let needle = state.query.trim().to_lowercase();
    state
        .items
        .iter()
        .filter(|item| state.kind == "all" || kind_of(&item.mime, &item.name) == state.kind)
        .filter(|item| state.room.is_empty() || item.room_id == state.room)
        .filter(|item| {
            needle.is_empty()
                || item.name.to_lowercase().contains(&needle)
                || item.room_label.to_lowercase().contains(&needle)
                || item.user.to_lowercase().contains(&needle)
        })
        .cloned()
        .collect()
}

fn room_label(room: &zocket_protocol::Room) -> String {
    let name = if room.name.is_empty() {
        room.id.clone()
    } else {
        room.name.clone()
    };
    match room.kind.as_str() {
        "d" => format!("@{name}"),
        _ => format!("#{name}"),
    }
}

/// Sidebar third button: full main attachments screen (like Directory).
pub fn open(ui: &App, state: &Shared) {
    if ui.get_screen().as_str() == "attachments" {
        close(ui, state);
        return;
    }
    ui.set_screen("attachments".into());
    load(ui, state);
    let weak = ui.as_weak();
    slint::Timer::single_shot(std::time::Duration::from_millis(30), move || {
        if let Some(ui) = weak.upgrade() {
            ui.set_attach_focus_gen(ui.get_attach_focus_gen() + 1);
        }
    });
}

pub fn close(ui: &App, state: &Shared) {
    state.borrow_mut().attach.preview = false;
    ui.set_attach_preview_open(false);
    ui.set_screen("main".into());
}

fn load(ui: &App, state: &Shared) {
    let Some(session) = session(state) else {
        return;
    };
    let (rooms, gen) = {
        let mut st = state.borrow_mut();
        st.attach.gen = st.attach.gen.wrapping_add(1);
        st.attach.loading = true;
        (
            st.rooms
                .iter()
                .map(|room| (room.id.clone(), room_label(room)))
                .collect::<Vec<_>>(),
            st.attach.gen,
        )
    };
    paint(ui, state);
    background(
        move || {
            // Parallel subscriptions to the same uploads collection
            // cross-deliver added events: a doc may arrive on another
            // room's subscription (and only there). Trust the doc's own
            // rid for both room id and label; merge dedupes by file id.
            let labels: std::collections::HashMap<String, String> =
                rooms.iter().cloned().collect();
            let per_room = crate::jobs::parallel_map(rooms, 8, |(room_id, label)| {
                session
                    .room_files_limit(&room_id, "", 200)
                    .unwrap_or_default()
                    .iter()
                    .filter_map(|doc| {
                        let rid = doc.get("rid").and_then(|v| v.as_str()).unwrap_or("");
                        let label = labels.get(rid).unwrap_or(&label);
                        parse_file(doc, &room_id, label)
                    })
                    .collect::<Vec<_>>()
            });
            (gen, merge(per_room.into_iter().flatten().collect()))
        },
        |ui, state, (gen, items)| {
            {
                let mut st = state.borrow_mut();
                if st.attach.gen != gen {
                    return;
                }
                st.attach.items = items;
                st.attach.loading = false;
                st.attach.loaded = true;
                let count = filtered(&st.attach).len();
                if st.attach.selected >= count {
                    st.attach.selected = count.saturating_sub(1);
                }
            }
            if ui.get_screen().as_str() == "attachments" {
                paint(ui, state);
                fetch_thumbs(ui, state);
                fetch_preview(ui, state);
            }
        },
    );
}

type Pixels = slint::SharedPixelBuffer<slint::Rgba8Pixel>;

fn decode_scaled(bytes: &[u8], long_edge: u32) -> Option<Pixels> {
    if bytes.is_empty() {
        return None;
    }
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(64 * 1024 * 1024);
    reader.limits(limits);
    let image = reader.decode().ok()?.into_rgba8();
    let (width, height) = image.dimensions();
    let long = width.max(height);
    let image = if long > long_edge {
        let scale = long_edge as f32 / long as f32;
        crate::emoji::scale_rgba(
            &image,
            ((width as f32) * scale).round().max(1.0) as u32,
            ((height as f32) * scale).round().max(1.0) as u32,
        )
    } else {
        image
    };
    let (width, height) = image.dimensions();
    Some(Pixels::clone_from_slice(image.as_raw(), width, height))
}

fn fetch_thumbs(_ui: &App, state: &Shared) {
    let Some(session) = session(state) else {
        return;
    };
    let wanted: Vec<(String, String)> = {
        let mut st = state.borrow_mut();
        if st.attach.thumbs.len() > 320 {
            st.attach.thumbs.clear();
        }
        let wanted: Vec<(String, String)> = filtered(&st.attach)
            .iter()
            .filter(|item| kind_of(&item.mime, &item.name) == "image")
            .filter(|item| !st.attach.thumbs.contains_key(&item.id))
            .take(120)
            .map(|item| (item.id.clone(), item.url.clone()))
            .collect();
        for (id, _) in &wanted {
            st.attach.thumbs.insert(id.clone(), None);
        }
        wanted
    };
    if wanted.is_empty() {
        return;
    }
    background(
        move || {
            crate::jobs::parallel_map(wanted, 4, |(id, url)| {
                let pixels = session
                    .get_bytes_capped(&url, 16 * 1024 * 1024)
                    .ok()
                    .and_then(|fetched| decode_scaled(&fetched.bytes, 192));
                (id, pixels)
            })
        },
        |ui, state, found| {
            {
                let mut st = state.borrow_mut();
                for (id, pixels) in found {
                    st.attach
                        .thumbs
                        .insert(id, pixels.map(slint::Image::from_rgba8));
                }
            }
            if ui.get_screen().as_str() == "attachments" {
                paint(ui, state);
            }
        },
    );
}

fn meta(item: &Item) -> String {
    let mut parts = vec![item.room_label.clone()];
    if !item.user.is_empty() {
        parts.push(format!("@{}", item.user));
    }
    if !item.uploaded.is_empty() {
        parts.push(format!(
            "{} {}",
            crate::i18n::day("ja", &item.uploaded),
            crate::i18n::time("ja", &item.uploaded)
        ));
    }
    let size = format_size(item.size);
    if !size.is_empty() {
        parts.push(size);
    }
    parts.join(" · ")
}

pub fn paint(ui: &App, state: &Shared) {
    let st = state.borrow();
    let attach = &st.attach;
    let rows = filtered(attach);
    let selected = attach.selected.min(rows.len().saturating_sub(1));
    ui.set_attach_rows(model(
        rows.iter()
            .enumerate()
            .map(|(index, item)| {
                let (_, icon) = crate::view::file_kind(&item.mime);
                let thumb = attach.thumbs.get(&item.id).cloned().flatten();
                AttachRow {
                    id: item.id.clone().into(),
                    name: item.name.clone().into(),
                    meta: meta(item).into(),
                    kind: kind_of(&item.mime, &item.name).into(),
                    extension: extension(&item.name).to_uppercase().into(),
                    icon: icon.into(),
                    has_thumb: thumb.is_some(),
                    thumb: thumb.unwrap_or_default(),
                    selected: index == selected && !rows.is_empty(),
                }
            })
            .collect(),
    ));
    let count = |kind: &str| {
        attach
            .items
            .iter()
            .filter(|item| kind == "all" || kind_of(&item.mime, &item.name) == kind)
            .count()
    };
    ui.set_attach_kinds(model(
        [
            ("all", "すべて"),
            ("image", "画像"),
            ("text", "テキスト"),
            ("pdf", "PDF"),
            ("other", "その他"),
        ]
        .into_iter()
        .map(|(id, label)| AttachChip {
            id: id.into(),
            label: format!("{label} {}", count(id)).into(),
            selected: attach.kind == id,
        })
        .collect(),
    ));
    let mut room_chips = vec![AttachChip {
        id: "".into(),
        label: "全ルーム".into(),
        selected: attach.room.is_empty(),
    }];
    let mut seen: Vec<String> = Vec::new();
    for item in &attach.items {
        if !seen.contains(&item.room_id) {
            seen.push(item.room_id.clone());
            room_chips.push(AttachChip {
                id: item.room_id.clone().into(),
                label: item.room_label.clone().into(),
                selected: attach.room == item.room_id,
            });
        }
    }
    ui.set_attach_rooms(model(room_chips));
    ui.set_attach_selected(if rows.is_empty() { -1 } else { selected as i32 });
    ui.set_attach_count(
        if attach.loading {
            if attach.items.is_empty() {
                "読み込み中…".to_string()
            } else {
                format!("{}件 · 更新中…", rows.len())
            }
        } else {
            format!(
                "{}件 · クリックで選択 / Spaceでプレビュー",
                rows.len()
            )
        }
        .into(),
    );
    ui.set_attach_empty(
        if attach.loaded && rows.is_empty() {
            "該当する添付ファイルはありません"
        } else {
            ""
        }
        .into(),
    );
    // QuickLook overlay follows the selected row.
    let current = rows.get(selected);
    ui.set_attach_preview_open(attach.preview && current.is_some());
    if let Some(item) = current {
        ui.set_attach_preview_title(item.name.clone().into());
        ui.set_attach_preview_meta(meta(item).into());
        ui.set_attach_preview_kind(kind_of(&item.mime, &item.name).into());
        ui.set_attach_preview_extension(extension(&item.name).to_uppercase().into());
    } else {
        ui.set_attach_preview_title("".into());
        ui.set_attach_preview_meta("".into());
        ui.set_attach_preview_kind("".into());
        ui.set_attach_preview_extension("".into());
    }
    ui.set_attach_preview_text(attach.preview_text.clone().into());
    ui.set_attach_preview_note(attach.preview_note.clone().into());
    ui.set_attach_preview_has_image(attach.preview_image.is_some());
    if let Some(image) = &attach.preview_image {
        ui.set_attach_preview_image(image.clone());
    }
}

fn current(state: &Shared) -> Option<Item> {
    let st = state.borrow();
    let rows = filtered(&st.attach);
    rows.get(st.attach.selected.min(rows.len().saturating_sub(1)))
        .cloned()
}

pub fn set_kind(ui: &App, state: &Shared, kind: &str) {
    {
        let mut st = state.borrow_mut();
        st.attach.kind = kind.to_string();
        st.attach.selected = 0;
        st.hosts.attach_kind = kind.to_string();
        if st.persist_hosts {
            st.hosts.save();
        }
    }
    paint(ui, state);
    fetch_thumbs(ui, state);
    fetch_preview(ui, state);
}

pub fn set_room(ui: &App, state: &Shared, room: &str) {
    {
        let mut st = state.borrow_mut();
        st.attach.room = room.to_string();
        st.attach.selected = 0;
        st.hosts.attach_room = room.to_string();
        if st.persist_hosts {
            st.hosts.save();
        }
    }
    paint(ui, state);
    fetch_thumbs(ui, state);
    fetch_preview(ui, state);
}

pub fn set_query(ui: &App, state: &Shared, query: &str) {
    {
        let mut st = state.borrow_mut();
        st.attach.query = query.to_string();
        st.attach.selected = 0;
    }
    paint(ui, state);
    fetch_thumbs(ui, state);
    fetch_preview(ui, state);
}

/// Row click: select and preview only. Jumping to the message happens
/// solely from the explicit メッセージへ移動 button (act "jump").
pub fn pick(ui: &App, state: &Shared, index: i32) {
    if index < 0 {
        return;
    }
    state.borrow_mut().attach.selected = index as usize;
    paint(ui, state);
    fetch_preview(ui, state);
}

pub fn act(ui: &App, state: &Shared, action: &str) {
    match action {
        "refresh" => load(ui, state),
        "up" => move_selection(ui, state, -1),
        "down" => move_selection(ui, state, 1),
        "preview" => open_preview(ui, state),
        "close-preview" => {
            state.borrow_mut().attach.preview = false;
            paint(ui, state);
            ui.set_attach_focus_gen(ui.get_attach_focus_gen() + 1);
        }
        "prev" => move_selection(ui, state, -1),
        "next" => move_selection(ui, state, 1),
        "download" => download(ui, state),
        "jump" => {
            if let Some(item) = current(state) {
                state.borrow_mut().attach.preview = false;
                paint(ui, state);
                jump(ui, state, item);
            }
        }
        _ => {}
    }
}

/// Direct download of the selected file through the save dialog
/// (same path as a message attachment's save button).
fn download(ui: &App, state: &Shared) {
    let Some(item) = current(state) else {
        return;
    };
    let Some(session) = session(state) else {
        return;
    };
    notice(ui, format!("{} をダウンロード中…", item.name));
    let url = item.url.clone();
    let name = item.name.clone();
    background(
        move || {
            let fetched = session.get_bytes(&url).map_err(|e| e.to_string())?;
            let name = crate::gallery::download_name(&name, fetched.filename.as_deref(), &url);
            Ok::<_, String>((name, fetched.bytes))
        },
        |ui, _state, result| match result {
            Ok((name, bytes)) => crate::save_bytes(ui, name, bytes),
            Err(err) => notice(ui, err),
        },
    );
}

fn move_selection(ui: &App, state: &Shared, delta: i32) {
    let preview = {
        let mut st = state.borrow_mut();
        let count = filtered(&st.attach).len();
        if count == 0 {
            return;
        }
        let next = (st.attach.selected as i32 + delta).clamp(0, count as i32 - 1);
        st.attach.selected = next as usize;
        st.attach.preview
    };
    let _ = preview;
    paint(ui, state);
    fetch_preview(ui, state);
}

fn open_preview(ui: &App, state: &Shared) {
    state.borrow_mut().attach.preview = true;
    fetch_preview(ui, state);
}

/// Load the selected row's large preview (pane + QuickLook share it).
fn fetch_preview(ui: &App, state: &Shared) {
    let Some(item) = current(state) else {
        return;
    };
    let Some(session) = session(state) else {
        return;
    };
    let kind = kind_of(&item.mime, &item.name);
    let gen = {
        let mut st = state.borrow_mut();
        st.attach.preview_gen = st.attach.preview_gen.wrapping_add(1);
        st.attach.preview_text.clear();
        st.attach.preview_image = st.attach.thumbs.get(&item.id).cloned().flatten();
        st.attach.preview_note = match kind {
            "text" | "image" | "pdf" => "読み込み中…".into(),
            _ => "この形式はプレビューできません".into(),
        };
        st.attach.preview_gen
    };
    paint(ui, state);
    if kind == "other" {
        return;
    }
    let url = item.url.clone();
    background(
        move || {
            let result = match kind {
                "text" => session
                    .get_bytes_capped(&url, 1024 * 1024)
                    .map(|fetched| {
                        let text = String::from_utf8_lossy(&fetched.bytes).into_owned();
                        let truncated = text.chars().count() > 100_000;
                        let text: String = text.chars().take(100_000).collect();
                        (
                            text,
                            if truncated {
                                "先頭100,000文字のみ表示".to_string()
                            } else {
                                String::new()
                            },
                            None,
                        )
                    })
                    .map_err(|err| err.to_string()),
                "pdf" => session
                    .get_bytes_capped(&url, 25 * 1024 * 1024)
                    .map_err(|err| err.to_string())
                    .and_then(|fetched| {
                        let png = zocket_protocol::render_pdf_first_page(&fetched.bytes)
                            .map_err(|err| err.to_string())?;
                        decode_scaled(&png, 1400)
                            .map(|pixels| {
                                (String::new(), "PDF 1ページ目".to_string(), Some(pixels))
                            })
                            .ok_or_else(|| "PDFを描画できませんでした".to_string())
                    }),
                _ => session
                    .get_bytes_capped(&url, 16 * 1024 * 1024)
                    .map_err(|err| err.to_string())
                    .and_then(|fetched| {
                        decode_scaled(&fetched.bytes, 1600)
                            .map(|pixels| (String::new(), String::new(), Some(pixels)))
                            .ok_or_else(|| "画像を読み込めませんでした".to_string())
                    }),
            };
            (gen, result)
        },
        |ui, state, (gen, result)| {
            {
                let mut st = state.borrow_mut();
                if st.attach.preview_gen != gen {
                    return;
                }
                match result {
                    Ok((text, note, pixels)) => {
                        st.attach.preview_text = text;
                        st.attach.preview_note = note;
                        if let Some(pixels) = pixels {
                            st.attach.preview_image = Some(slint::Image::from_rgba8(pixels));
                        }
                    }
                    Err(err) => {
                        st.attach.preview_note = format!("プレビュー失敗: {err}");
                    }
                }
            }
            paint(ui, state);
        },
    );
}

/// True when a message document references this exact uploaded file.
pub fn message_has_file(raw: &Value, file_id: &str) -> bool {
    if raw.pointer("/file/_id").and_then(|v| v.as_str()) == Some(file_id) {
        return true;
    }
    let needle = format!("/file-upload/{file_id}/");
    raw.to_string().contains(&needle)
}

fn add_seconds(iso: &str, seconds: i64) -> Option<Value> {
    let parsed = chrono::DateTime::parse_from_rfc3339(iso).ok()?;
    let shifted = parsed + chrono::Duration::seconds(seconds);
    Some(json!(shifted
        .with_timezone(&chrono::Utc)
        .format("%Y-%m-%dT%H:%M:%S%.3fZ")
        .to_string()))
}

/// Find the message a file was attached to: page history backwards from
/// just after the upload time, matching the file id in each message
/// document (attachment `title_link` / `file._id`).
fn find_message(session: &zocket_protocol::Rc0743Session, item: &Item) -> Option<String> {
    if !item.message_id.is_empty() {
        return Some(item.message_id.clone());
    }
    let mut end = add_seconds(&item.uploaded, 300);
    for _ in 0..12 {
        let page = session
            .load_history(&item.room_id, end.as_ref(), 50, None)
            .ok()?;
        if let Some(message) = page
            .messages
            .iter()
            .find(|message| message_has_file(&message.raw, &item.id))
        {
            return Some(message.id.clone());
        }
        if !page.has_more {
            break;
        }
        let oldest = page.messages.first()?.ts.clone();
        if oldest.is_empty() {
            break;
        }
        end = Some(json!(oldest));
    }
    // Fallback: the latest page (message sent long after the upload).
    let page = session.load_history(&item.room_id, None, 50, None).ok()?;
    page.messages
        .iter()
        .find(|message| message_has_file(&message.raw, &item.id))
        .map(|message| message.id.clone())
}

fn jump(ui: &App, state: &Shared, item: Item) {
    let Some(session) = session(state) else {
        return;
    };
    notice(ui, format!("{} のメッセージへ移動中…", item.name));
    background(
        move || {
            let message_id = find_message(&session, &item);
            (item.room_id.clone(), message_id)
        },
        |ui, state, (room_id, message_id)| { ui.set_screen("main".into()); match message_id {
            Some(message_id) => crate::jump_to_message_id(ui, state, &room_id, &message_id),
            None => {
                crate::open_room(ui, state, room_id);
                notice(
                    ui,
                    "添付メッセージが見つかりませんでした（ルームを開きました）",
                );
            }
        } },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: &str, room: &str, name: &str, mime: &str, uploaded: &str) -> Item {
        Item {
            id: id.into(),
            room_id: room.into(),
            room_label: format!("#{room}"),
            name: name.into(),
            mime: mime.into(),
            user: "admin".into(),
            uploaded: uploaded.into(),
            size: 2048,
            url: format!("/file-upload/{id}/{name}"),
            message_id: String::new(),
        }
    }

    #[test]
    fn kind_buckets() {
        assert_eq!(kind_of("image/png", "a.png"), "image");
        assert_eq!(kind_of("", "photo.JPG"), "image");
        assert_eq!(kind_of("application/pdf", "a.bin"), "pdf");
        assert_eq!(kind_of("", "spec.pdf"), "pdf");
        assert_eq!(kind_of("text/plain", "a.txt"), "text");
        assert_eq!(kind_of("", "notes.md"), "text");
        assert_eq!(kind_of("application/zip", "a.zip"), "other");
    }

    #[test]
    fn parse_and_merge_dedupes_newest_first() {
        let doc = json!({"_id":"f1","name":"a.txt","type":"text/plain","rid":"r1",
            "user":{"username":"admin"},"uploadedAt":{"$date":1700000000000_i64},"size":12});
        let parsed = parse_file(&doc, "r1", "#general").unwrap();
        assert_eq!(parsed.url, "/file-upload/f1/a.txt");
        assert_eq!(parsed.user, "admin");
        let merged = merge(vec![
            item(
                "f1",
                "r1",
                "a.txt",
                "text/plain",
                "2026-12-20T00:00:00.000Z",
            ),
            item("f2", "r2", "b.png", "image/png", "2026-12-22T00:00:00.000Z"),
            item(
                "f1",
                "r1",
                "a.txt",
                "text/plain",
                "2026-12-20T00:00:00.000Z",
            ),
        ]);
        assert_eq!(merged.len(), 2);
        assert_eq!(merged[0].id, "f2");
    }

    #[test]
    fn filters_by_kind_room_and_search() {
        let mut state = AttachState {
            items: vec![
                item(
                    "f1",
                    "r1",
                    "notes.txt",
                    "text/plain",
                    "2026-12-22T00:00:00.000Z",
                ),
                item(
                    "f2",
                    "r2",
                    "shot.png",
                    "image/png",
                    "2026-12-21T00:00:00.000Z",
                ),
            ],
            ..AttachState::default()
        };
        assert_eq!(filtered(&state).len(), 2);
        state.kind = "image".into();
        assert_eq!(filtered(&state)[0].id, "f2");
        state.kind = "all".into();
        state.room = "r1".into();
        assert_eq!(filtered(&state)[0].id, "f1");
        state.room.clear();
        state.query = "SHOT".into();
        assert_eq!(filtered(&state)[0].id, "f2");
        state.query = "admin".into();
        assert_eq!(filtered(&state).len(), 2);
    }

    #[test]
    fn message_match_is_exact_file_id() {
        let raw = json!({"_id":"m1","file":{"_id":"f1","name":"a.txt"},
            "attachments":[{"title_link":"/file-upload/f1/a.txt"}]});
        assert!(message_has_file(&raw, "f1"));
        assert!(!message_has_file(&raw, "f2"));
        let other = json!({"_id":"m2","msg":"see /file-upload/f10/a.txt"});
        assert!(!message_has_file(&other, "f1"));
    }

    #[test]
    fn size_format() {
        assert_eq!(format_size(0), "");
        assert_eq!(format_size(512), "512 B");
        assert_eq!(format_size(2048), "2.0 KB");
        assert_eq!(format_size(3 * 1024 * 1024), "3.0 MB");
    }
}
