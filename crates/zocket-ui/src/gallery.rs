//! In-app image lightbox, following PhotoSwipe as Rocket.Chat 0.74.3 wires it
//! (`packages/rocketchat-ui/client/views/app/photoswipe.js`).
//!
//! Clicking a `.gallery-item` opens the overlay (`bgOpacity: 0.8`). Arrows and
//! left/right move through `.gallery-item` nodes in list order and wrap
//! (`loop` defaults to true). A single image hides the arrows. Escape and a
//! click outside the image close it. Zoom is a multiplier on the contain-fit
//! of the full bitmap: the pixels on screen are a Lanczos resample of that
//! bitmap, not an upscale of an already fitted preview.

use image::RgbaImage;
use serde_json::Value;
use zocket_protocol::{message_previews, ChatMessage, EmbedPolicy, PreviewKind};

/// Logical margin around the fitted image (PhotoSwipe's frame, plus the controls).
pub const MARGIN: f32 = 48.0;

/// Which `.gallery-item` the click came from. Url images and attachments
/// share index numbers, so the lightbox matches on this as well.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageSource {
    /// `oembedImageWidget` `<img class="gallery-item">`.
    Url,
    /// `messageAttachment` `lazyloadImage` with `class="gallery-item"`.
    Attachment,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub message_id: String,
    pub index: usize,
    pub source: ImageSource,
    pub image_url: String,
    pub title_link: String,
    pub title: String,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewGeom {
    pub zoom: f32,
    pub pan_x: f32,
    pub pan_y: f32,
}

impl Default for ViewGeom {
    fn default() -> Self {
        Self {
            zoom: 1.0,
            pan_x: 0.0,
            pan_y: 0.0,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Open {
    pub items: Vec<Item>,
    pub index: usize,
    pub geom: ViewGeom,
    pub full: Option<RgbaImage>,
    pub bytes: Vec<u8>,
    pub name: String,
    pub gen: u64,
    pub view_w: f32,
    pub view_h: f32,
    pub dpi: f32,
}

impl Default for Open {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            index: 0,
            geom: ViewGeom::default(),
            full: None,
            bytes: Vec::new(),
            name: String::new(),
            gen: 0,
            view_w: 0.0,
            view_h: 0.0,
            dpi: 1.0,
        }
    }
}

pub struct Painted {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub image: RgbaImage,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Activate {
    /// In-app lightbox. Do not hand the file to the OS.
    Lightbox,
    /// Non-image attachment. The existing open path may run.
    External,
}

pub fn activate(image_url: &str) -> Activate {
    if image_url.is_empty() {
        Activate::External
    } else {
        Activate::Lightbox
    }
}

/// How an image or audio attachment is drawn.
///
/// `messageAttachment.js`: `mediaCollapsed` is `attachments[].collapsed` when
/// that field is set, otherwise `collapseMediaByDefault === true`. `loadImage`
/// is false when `autoImageLoad === false` unless `downloadImages` is true
/// (the click-to-load flag). Collapse wins, matching the template: the
/// click-to-load block sits inside `unless mediaCollapsed`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImagePaint {
    Show,
    Collapsed,
    ClickToLoad,
}

pub fn image_paint(
    auto_load: bool,
    collapse_default: bool,
    collapsed: Option<bool>,
    download_images: bool,
) -> ImagePaint {
    if collapsed.unwrap_or(collapse_default) {
        return ImagePaint::Collapsed;
    }
    if !download_images && !auto_load {
        return ImagePaint::ClickToLoad;
    }
    ImagePaint::Show
}

/// `.gallery-item` nodes in document order: each message's visible direct
/// image URLs (`oembedImageWidget`, skipped while collapsed or click-to-load),
/// then that message's image attachments.
pub fn room_images(messages: &[ChatMessage], policy: &EmbedPolicy) -> Vec<Item> {
    let mut out = Vec::new();
    for message in messages {
        for preview in message_previews(&message.raw, policy) {
            if preview.kind != PreviewKind::Image || preview.collapsed || preview.click_to_load {
                continue;
            }
            out.push(Item {
                message_id: message.id.clone(),
                index: preview.index,
                source: ImageSource::Url,
                image_url: preview.image.clone(),
                title_link: preview.url.clone(),
                title: String::new(),
            });
        }
        let Some(list) = message.raw.get("attachments").and_then(|v| v.as_array()) else {
            continue;
        };
        for (index, attachment) in list.iter().enumerate() {
            let image_url = field(attachment, "image_url");
            if image_url.is_empty() {
                continue;
            }
            let title_link = field(attachment, "title_link");
            out.push(Item {
                message_id: message.id.clone(),
                index,
                source: ImageSource::Attachment,
                image_url: image_url.clone(),
                title_link: if title_link.is_empty() {
                    image_url
                } else {
                    title_link
                },
                title: field(attachment, "title"),
            });
        }
    }
    out
}

pub fn show_nav(len: usize) -> bool {
    len > 1
}

/// PhotoSwipe `loop: true`. `None` when there is nothing to move to.
pub fn step(len: usize, index: usize, delta: i32) -> Option<usize> {
    if len <= 1 {
        return None;
    }
    let len = len as i32;
    Some((index as i32 + delta).rem_euclid(len) as usize)
}

/// How long a saved name may be, in UTF-8 bytes. The cut is on a char boundary
/// so a Japanese or Korean character is never split in half.
const MAX_FILE_NAME_BYTES: usize = 200;

/// Extensions that must not be handed to the OS opener. The check is the final
/// extension only (`notes.pdf.exe` counts, `notes.exe.pdf` does not).
const EXECUTABLE_EXTENSIONS: &[&str] = &[
    "exe",
    "com",
    "bat",
    "cmd",
    "scr",
    "pif",
    "msi",
    "msp",
    "cpl",
    "jar",
    "jse",
    "vbe",
    "vbs",
    "js",
    "wsf",
    "wsh",
    "ps1",
    "psm1",
    "reg",
    "lnk",
    "url",
    "hta",
    "ins",
    "isp",
    "msc",
    "gadget",
    "application",
    "xbap",
    "dll",
    "sys",
    "drv",
    "ocx",
    "inf",
    "scf",
    "wsc",
    "sct",
    "sh",
    "bash",
    "zsh",
    "app",
    "dmg",
    "pkg",
    "deb",
    "rpm",
    "run",
    "bin",
];

/// Decode `%XX` as a path segment. Invalid `%` sequences stay as written, and
/// `+` stays `+` (this is not `application/x-www-form-urlencoded`).
pub fn percent_decode_utf8(text: &str) -> String {
    String::from_utf8_lossy(&percent_decode_bytes(text)).into_owned()
}

fn percent_decode_bytes(text: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    let mut rest = text;
    while !rest.is_empty() {
        if let Some((byte, next)) = take_percent_byte(rest) {
            out.push(byte);
            rest = next;
            continue;
        }
        let ch = rest.chars().next().unwrap();
        let width = ch.len_utf8();
        out.extend_from_slice(&rest.as_bytes()[..width]);
        rest = &rest[width..];
    }
    out
}

fn take_percent_byte(text: &str) -> Option<(u8, &str)> {
    let bytes = text.as_bytes();
    if bytes.len() < 3 || bytes[0] != b'%' {
        return None;
    }
    let hi = hex_nibble(bytes[1])?;
    let lo = hex_nibble(bytes[2])?;
    Some(((hi << 4) | lo, &text[3..]))
}

fn hex_nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// A single path component safe to join onto a directory.
///
/// Unicode letters, including Japanese and Korean, are kept. Characters that
/// are illegal in a Windows file name, and ASCII controls, become `_`.
/// Trailing dots and spaces are stripped because Windows deletes them and a
/// name like `setup.exe.` would otherwise hide its extension. Reserved device
/// names (`CON`, `COM1`, …) get a `_` prefix so they can be saved. An empty
/// or dot-only result is `file`.
pub fn sanitize_file_name(name: &str) -> String {
    let mut cleaned = String::with_capacity(name.len());
    for ch in name.chars() {
        if ch.is_control() || matches!(ch, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
            cleaned.push('_');
        } else {
            cleaned.push(ch);
        }
    }
    let trimmed = trim_file_tail(&cleaned);
    if trimmed.is_empty() {
        return "file".into();
    }
    let named = if is_reserved_device(trimmed) {
        let mut with_prefix = String::with_capacity(trimmed.len() + 1);
        with_prefix.push('_');
        with_prefix.push_str(trimmed);
        with_prefix
    } else {
        trimmed.to_string()
    };
    let capped = cap_file_name(&named);
    if capped.is_empty() {
        "file".into()
    } else {
        capped
    }
}

fn trim_file_tail(name: &str) -> &str {
    name.trim().trim_end_matches(['.', ' '])
}

/// Windows device names, compared case-insensitively against the stem (the
/// text before the first `.`). `CON.txt` and `CON` are both reserved; `COM10`
/// and `file.CON` are not.
fn is_reserved_device(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name);
    let stem = stem.trim_end_matches(['.', ' ']);
    if stem.is_empty() {
        return false;
    }
    let upper = stem.to_ascii_uppercase();
    matches!(upper.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (upper.len() == 4
            && (upper.starts_with("COM") || upper.starts_with("LPT"))
            && matches!(upper.as_bytes()[3], b'1'..=b'9'))
}

fn cap_file_name(name: &str) -> String {
    if name.len() <= MAX_FILE_NAME_BYTES {
        return name.to_string();
    }
    if let Some((stem, ext)) = split_extension(name) {
        if !ext.is_empty() && ext.len() < MAX_FILE_NAME_BYTES {
            let budget = MAX_FILE_NAME_BYTES - ext.len();
            let stem = truncate_on_boundary(stem, budget);
            let stem = stem.trim_end_matches(['.', ' ']);
            if !stem.is_empty() {
                let mut out = String::with_capacity(stem.len() + ext.len());
                out.push_str(stem);
                out.push_str(ext);
                return out;
            }
        }
    }
    let trimmed = truncate_on_boundary(name, MAX_FILE_NAME_BYTES);
    trimmed.trim_end_matches(['.', ' ']).to_string()
}

fn split_extension(name: &str) -> Option<(&str, &str)> {
    let index = name.rfind('.')?;
    if index == 0 || index + 1 >= name.len() {
        return None;
    }
    Some((&name[..index], &name[index..]))
}

fn truncate_on_boundary(text: &str, max: usize) -> &str {
    if text.len() <= max {
        return text;
    }
    let mut end = max;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// Last segment of a file URL, safe to use as one file name.
///
/// The query and fragment are dropped before the split, and both `/` and `\`
/// are separators, so a `%2F` or `%5C` that survives into the segment is
/// decoded and then turned into `_` by [`sanitize_file_name`]. It cannot
/// introduce another directory. The previous empty-segment fallback was
/// `"image"`. Nothing asserted that string, so a missing name is `"file"`,
/// the same placeholder [`sanitize_file_name`] uses.
pub fn file_name(link: &str) -> String {
    let path = strip_url_tail(link);
    let segment = path.rsplit(['/', '\\']).next().unwrap_or("");
    if segment.is_empty() {
        return "file".into();
    }
    sanitize_file_name(&percent_decode_utf8(segment))
}

fn strip_url_tail(link: &str) -> &str {
    let without_fragment = link.split_once('#').map(|(head, _)| head).unwrap_or(link);
    without_fragment
        .split_once('?')
        .map(|(head, _)| head)
        .unwrap_or(without_fragment)
}

/// `title` (already a display name, not a URL) wins, then a Content-Disposition
/// filename, then [`file_name`] of the link. Each candidate is sanitized.
/// Whitespace-only candidates are skipped. Nothing here percent-decodes: the
/// disposition string is already decoded, and a title may contain a literal `%`.
pub fn download_name(title: &str, disposition: Option<&str>, link: &str) -> String {
    if let Some(name) = preferred_name(title) {
        return name;
    }
    if let Some(raw) = disposition {
        if let Some(name) = preferred_name(raw) {
            return name;
        }
    }
    file_name(link)
}

fn preferred_name(raw: &str) -> Option<String> {
    if raw.trim().is_empty() {
        None
    } else {
        Some(sanitize_file_name(raw))
    }
}

/// Final extension, after the same trailing-dot and trailing-space trim a
/// saved name gets. `setup.exe.` is still an executable. A name with no
/// extension is not.
pub fn is_executable_name(name: &str) -> bool {
    let trimmed = trim_file_tail(name);
    let Some((_, ext)) = trimmed.rsplit_once('.') else {
        return false;
    };
    if ext.is_empty() {
        return false;
    }
    EXECUTABLE_EXTENSIONS
        .iter()
        .any(|item| ext.eq_ignore_ascii_case(item))
}

/// Full-file URL. `title_link` is the original upload; `image_url` is the preview.
pub fn full_url<'a>(title_link: &'a str, image_url: &'a str) -> &'a str {
    if !title_link.is_empty() {
        title_link
    } else {
        image_url
    }
}

pub fn fit_scale(img_w: f32, img_h: f32, view_w: f32, view_h: f32, margin: f32) -> f32 {
    let avail_w = (view_w - margin * 2.0).max(1.0);
    let avail_h = (view_h - margin * 2.0).max(1.0);
    (avail_w / img_w.max(1.0)).min(avail_h / img_h.max(1.0))
}

pub fn clamp_zoom(zoom: f32) -> f32 {
    if !zoom.is_finite() {
        return 1.0;
    }
    zoom.clamp(1.0, 8.0)
}

/// Double-click toggles between fit and 2×, the desktop half of PhotoSwipe's
/// double-tap (back to the initial fit once zoomed).
pub fn toggled_zoom(zoom: f32) -> f32 {
    if (clamp_zoom(zoom) - 1.0).abs() < 0.05 {
        2.0
    } else {
        1.0
    }
}

/// Wheel zoom. Slint reports wheel-up as a positive `delta_y`; that zooms
/// in, wheel-down zooms out. `1.0` is contain-fit.
pub fn wheel_zoom(zoom: f32, delta_y: f32) -> f32 {
    if delta_y == 0.0 || !delta_y.is_finite() {
        return clamp_zoom(zoom);
    }
    let steps = (delta_y / 30.0).clamp(-4.0, 4.0);
    clamp_zoom(clamp_zoom(zoom) * 1.1_f32.powf(steps))
}

/// Image and viewport sizes the zoom math shares.
pub struct Frame {
    pub img_w: f32,
    pub img_h: f32,
    pub view_w: f32,
    pub view_h: f32,
    pub margin: f32,
}

pub fn clamp_pan(pan_x: f32, pan_y: f32, zoom: f32, frame: &Frame) -> (f32, f32) {
    let fit = fit_scale(
        frame.img_w,
        frame.img_h,
        frame.view_w,
        frame.view_h,
        frame.margin,
    );
    let draw_w = frame.img_w * fit * clamp_zoom(zoom);
    let draw_h = frame.img_h * fit * clamp_zoom(zoom);
    let limit_w = (frame.view_w - frame.margin * 2.0).max(1.0);
    let limit_h = (frame.view_h - frame.margin * 2.0).max(1.0);
    let max_x = ((draw_w - limit_w) / 2.0).max(0.0);
    let max_y = ((draw_h - limit_h) / 2.0).max(0.0);
    (
        finite(pan_x).clamp(-max_x, max_x),
        finite(pan_y).clamp(-max_y, max_y),
    )
}

pub fn drag_by(geom: ViewGeom, dx: f32, dy: f32, frame: &Frame) -> ViewGeom {
    if clamp_zoom(geom.zoom) <= 1.01 {
        return ViewGeom {
            zoom: 1.0,
            pan_x: 0.0,
            pan_y: 0.0,
        };
    }
    let (pan_x, pan_y) = clamp_pan(geom.pan_x + dx, geom.pan_y + dy, geom.zoom, frame);
    ViewGeom {
        zoom: clamp_zoom(geom.zoom),
        pan_x,
        pan_y,
    }
}

pub fn zoom_about(
    geom: ViewGeom,
    new_zoom: f32,
    cursor_x: f32,
    cursor_y: f32,
    frame: &Frame,
) -> ViewGeom {
    let new_zoom = clamp_zoom(new_zoom);
    let zoom = clamp_zoom(geom.zoom);
    let (pan_x, pan_y) = clamp_pan(geom.pan_x, geom.pan_y, zoom, frame);
    let fit = fit_scale(
        frame.img_w,
        frame.img_h,
        frame.view_w,
        frame.view_h,
        frame.margin,
    );
    let draw_w = frame.img_w * fit * zoom;
    let draw_h = frame.img_h * fit * zoom;
    let origin_x = (frame.view_w - draw_w) / 2.0 + pan_x;
    let origin_y = (frame.view_h - draw_h) / 2.0 + pan_y;
    let rel_x = if draw_w > 0.0 {
        (cursor_x - origin_x) / draw_w
    } else {
        0.5
    };
    let rel_y = if draw_h > 0.0 {
        (cursor_y - origin_y) / draw_h
    } else {
        0.5
    };
    let next_w = frame.img_w * fit * new_zoom;
    let next_h = frame.img_h * fit * new_zoom;
    let next_x = cursor_x - rel_x * next_w;
    let next_y = cursor_y - rel_y * next_h;
    let (pan_x, pan_y) = clamp_pan(
        next_x - (frame.view_w - next_w) / 2.0,
        next_y - (frame.view_h - next_h) / 2.0,
        new_zoom,
        frame,
    );
    ViewGeom {
        zoom: new_zoom,
        pan_x,
        pan_y,
    }
}

/// Lanczos the visible part of `src` (the full bitmap) to the physical pixel
/// size of the viewport intersection.
pub fn paint(
    src: &RgbaImage,
    view_w: f32,
    view_h: f32,
    margin: f32,
    geom: &ViewGeom,
    dpi: f32,
) -> Painted {
    let img_w = src.width() as f32;
    let img_h = src.height() as f32;
    let zoom = clamp_zoom(geom.zoom);
    let frame = Frame {
        img_w,
        img_h,
        view_w,
        view_h,
        margin,
    };
    let (pan_x, pan_y) = clamp_pan(geom.pan_x, geom.pan_y, zoom, &frame);
    let fit = fit_scale(img_w, img_h, view_w, view_h, margin);
    let draw_w = (img_w * fit * zoom).max(1.0);
    let draw_h = (img_h * fit * zoom).max(1.0);
    let origin_x = (view_w - draw_w) / 2.0 + pan_x;
    let origin_y = (view_h - draw_h) / 2.0 + pan_y;
    let x0 = origin_x.max(0.0);
    let y0 = origin_y.max(0.0);
    let x1 = (origin_x + draw_w).min(view_w.max(1.0));
    let y1 = (origin_y + draw_h).min(view_h.max(1.0));
    if x1 <= x0 + 0.5 || y1 <= y0 + 0.5 || src.width() == 0 || src.height() == 0 {
        return Painted {
            x: 0.0,
            y: 0.0,
            w: 1.0,
            h: 1.0,
            image: RgbaImage::new(1, 1),
        };
    }
    let sx0 = ((x0 - origin_x) / draw_w * img_w).clamp(0.0, img_w);
    let sy0 = ((y0 - origin_y) / draw_h * img_h).clamp(0.0, img_h);
    let sx1 = ((x1 - origin_x) / draw_w * img_w).clamp(0.0, img_w);
    let sy1 = ((y1 - origin_y) / draw_h * img_h).clamp(0.0, img_h);
    let dpi = if dpi.is_finite() && dpi > 0.0 {
        dpi
    } else {
        1.0
    };
    let dest_w = ((x1 - x0) * dpi).round().max(1.0) as u32;
    let dest_h = ((y1 - y0) * dpi).round().max(1.0) as u32;
    let crop_x = (sx0.floor() as u32).min(src.width().saturating_sub(1));
    let crop_y = (sy0.floor() as u32).min(src.height().saturating_sub(1));
    let crop_r = (sx1.ceil() as u32).clamp(crop_x + 1, src.width());
    let crop_b = (sy1.ceil() as u32).clamp(crop_y + 1, src.height());
    let cropped =
        image::imageops::crop_imm(src, crop_x, crop_y, crop_r - crop_x, crop_b - crop_y).to_image();
    let image = crate::emoji::scale_rgba(&cropped, dest_w, dest_h);
    Painted {
        x: x0,
        y: y0,
        w: x1 - x0,
        h: y1 - y0,
        image,
    }
}

fn field(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string()
}

fn finite(value: f32) -> f32 {
    if value.is_finite() {
        value
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::{
        activate, download_name, drag_by, file_name, fit_scale, image_paint, is_executable_name,
        paint, percent_decode_utf8, room_images, sanitize_file_name, show_nav, step, toggled_zoom,
        wheel_zoom, Activate, Frame, ImagePaint, ImageSource, ViewGeom, MARGIN,
    };
    use image::{Rgba, RgbaImage};
    use serde_json::json;
    use zocket_protocol::ChatMessage;

    #[test]
    fn image_prefs_collapse_before_the_click_to_load_placeholder() {
        assert_eq!(image_paint(true, false, None, false), ImagePaint::Show);
        assert_eq!(
            image_paint(false, false, None, false),
            ImagePaint::ClickToLoad
        );
        assert_eq!(image_paint(false, false, None, true), ImagePaint::Show);
        assert_eq!(image_paint(true, true, None, false), ImagePaint::Collapsed);
        assert_eq!(image_paint(false, true, None, false), ImagePaint::Collapsed);
        assert_eq!(
            image_paint(true, true, Some(false), false),
            ImagePaint::Show
        );
        assert_eq!(
            image_paint(false, false, Some(true), true),
            ImagePaint::Collapsed
        );
    }

    fn message(id: &str, attachments: serde_json::Value) -> ChatMessage {
        ChatMessage {
            id: id.into(),
            room_id: "room".into(),
            text: String::new(),
            username: "alice".into(),
            name: "Alice".into(),
            ts: String::new(),
            kind: String::new(),
            raw: json!({ "attachments": attachments }),
        }
    }

    #[test]
    fn image_click_does_not_take_the_opener_path() {
        assert_eq!(activate("/file-upload/a/photo.png"), Activate::Lightbox);
        assert_eq!(activate(""), Activate::External);
        assert_eq!(
            activate("https://chat.example.com/file.png"),
            Activate::Lightbox
        );
    }

    #[test]
    fn room_images_follow_list_order_including_several_on_one_message() {
        let messages = vec![
            message(
                "m1",
                json!([
                    { "title": "notes.pdf", "title_link": "/file-upload/a/notes.pdf" },
                    { "title": "one.png", "title_link": "/file-upload/a/one.png", "image_url": "/file-upload/a/one.png" }
                ]),
            ),
            message(
                "m2",
                json!([
                    { "title": "two.png", "title_link": "/file-upload/a/two.png", "image_url": "/file-upload/a/two.png" },
                    { "title": "three.png", "title_link": "/file-upload/a/three.png", "image_url": "/file-upload/a/three.png" }
                ]),
            ),
        ];
        let items = room_images(&messages, &gallery_policy());
        let ids: Vec<_> = items
            .iter()
            .map(|item| (item.message_id.as_str(), item.index, item.title.as_str()))
            .collect();
        assert_eq!(
            ids,
            vec![
                ("m1", 1, "one.png"),
                ("m2", 0, "two.png"),
                ("m2", 1, "three.png")
            ]
        );
        assert!(show_nav(items.len()));
        assert!(!show_nav(1));
        assert_eq!(step(items.len(), 0, -1), Some(2));
        assert_eq!(step(items.len(), 2, 1), Some(0));
        assert_eq!(step(items.len(), 1, 1), Some(2));
        assert_eq!(step(1, 0, 1), None);
        assert_eq!(file_name("/file-upload/a/My%20photo.png"), "My photo.png");
        assert!(items
            .iter()
            .all(|item| item.source == ImageSource::Attachment));
    }

    fn gallery_policy() -> zocket_protocol::EmbedPolicy {
        zocket_protocol::EmbedPolicy {
            api_embed: true,
            disabled_for: String::new(),
            collapse_media: false,
            auto_image_load: true,
            phone: false,
            save_mobile: true,
        }
    }

    #[test]
    fn a_direct_image_url_joins_the_gallery_before_attachments() {
        let message = ChatMessage {
            id: "m1".into(),
            room_id: "room".into(),
            text: String::new(),
            username: "alice".into(),
            name: "Alice".into(),
            ts: String::new(),
            kind: String::new(),
            raw: json!({
                "u": { "username": "alice" },
                "urls": [
                    {
                        "url": "https://cdn.example/pic.png",
                        "parsedUrl": { "host": "cdn.example", "protocol": "https:" },
                        "headers": { "contentType": "image/png" }
                    },
                    {
                        "url": "https://cdn.example/hidden.png",
                        "parsedUrl": { "host": "cdn.example", "protocol": "https:" },
                        "headers": { "contentType": "image/png" },
                        "collapsed": true
                    }
                ],
                "attachments": [
                    { "title": "one.png", "title_link": "/file-upload/a/one.png", "image_url": "/file-upload/a/one.png" }
                ]
            }),
        };
        let items = room_images(&[message], &gallery_policy());
        let shown: Vec<_> = items
            .iter()
            .map(|item| (item.source, item.index, item.image_url.as_str()))
            .collect();
        assert_eq!(
            shown,
            vec![
                (ImageSource::Url, 0, "https://cdn.example/pic.png"),
                (ImageSource::Attachment, 0, "/file-upload/a/one.png"),
            ]
        );
    }

    #[test]
    fn zoom_and_pan_stay_on_the_full_bitmap() {
        let fit = fit_scale(400.0, 200.0, 440.0, 280.0, MARGIN);
        assert!((fit - 0.86).abs() < 0.02 || (fit - (344.0 / 400.0)).abs() < 0.001);
        // Wheel up (positive Slint delta) zooms in, down zooms out.
        assert!((wheel_zoom(1.0, 30.0) - 1.1).abs() < 0.02);
        assert!(wheel_zoom(2.0, -30.0) < 2.0);
        assert!((wheel_zoom(2.0, -30.0) - 2.0 / 1.1).abs() < 0.02);
        assert_eq!(wheel_zoom(1.0, 0.0), 1.0);
        assert_eq!(toggled_zoom(1.0), 2.0);
        assert_eq!(toggled_zoom(2.0), 1.0);
        let frame = Frame {
            img_w: 400.0,
            img_h: 200.0,
            view_w: 800.0,
            view_h: 600.0,
            margin: MARGIN,
        };
        let fitted = drag_by(
            ViewGeom {
                zoom: 1.0,
                pan_x: 40.0,
                pan_y: 40.0,
            },
            10.0,
            10.0,
            &frame,
        );
        assert_eq!(fitted.pan_x, 0.0);
        assert_eq!(fitted.pan_y, 0.0);
        let panned = drag_by(
            ViewGeom {
                zoom: 4.0,
                pan_x: 0.0,
                pan_y: 0.0,
            },
            30.0,
            -12.0,
            &frame,
        );
        assert!(panned.pan_x > 0.0);
        assert!(panned.pan_y < 0.0);

        let mut src = RgbaImage::new(80, 40);
        for pixel in src.pixels_mut() {
            *pixel = Rgba([20, 40, 200, 255]);
        }
        src.put_pixel(0, 0, Rgba([255, 0, 0, 255]));
        let painted = paint(&src, 400.0, 300.0, MARGIN, &ViewGeom::default(), 2.0);
        assert!(painted.w <= 400.0 - MARGIN);
        assert!(painted.h <= 300.0 - MARGIN);
        assert_eq!(painted.image.width(), (painted.w * 2.0).round() as u32);
        assert_eq!(painted.image.height(), (painted.h * 2.0).round() as u32);
        let mid_x = painted.image.width() / 2;
        let mid_y = painted.image.height() / 2;
        let middle = painted.image.get_pixel(mid_x, mid_y);
        assert!(middle[2] > middle[0], "fit resample left the blue field");
        let zoomed = paint(
            &src,
            400.0,
            300.0,
            MARGIN,
            &ViewGeom {
                zoom: 4.0,
                pan_x: 0.0,
                pan_y: 0.0,
            },
            1.0,
        );
        assert!(zoomed.w > painted.w);
        assert_eq!(zoomed.image.width(), zoomed.w.round() as u32);
    }

    #[test]
    fn file_names_keep_japanese_and_korean_and_stay_one_component() {
        assert_eq!(
            file_name("/file-upload/abc/%E6%97%A5%E6%9C%AC%E8%AA%9E.txt"),
            "日本語.txt"
        );
        assert_eq!(
            file_name("/file-upload/abc/%ED%95%9C%EA%B8%80.txt?download=1#top"),
            "한글.txt"
        );
        assert_eq!(sanitize_file_name("日本語.txt"), "日本語.txt");
        assert_eq!(sanitize_file_name("한글 파일.txt"), "한글 파일.txt");
        assert_eq!(
            sanitize_file_name("日本語/ファイル\\b:c.txt"),
            "日本語_ファイル_b_c.txt"
        );

        let slipped = file_name("/file-upload/a/..%2F..%2Fetc%2Fpasswd");
        assert_eq!(slipped, ".._.._etc_passwd");
        assert!(!slipped.contains('/'));
        assert!(!slipped.contains('\\'));
        let back = file_name("/file-upload/a/..%5C..%5CWindows%5CSystem32");
        assert_eq!(back, ".._.._Windows_System32");
        assert!(!back.contains('/'));
        assert!(!back.contains('\\'));
        assert_eq!(file_name("/file-upload/a/.."), "file");
        assert_eq!(file_name("/file-upload/a/%2e%2e"), "file");
        assert_eq!(file_name(r"C:\fakepath\写真.png"), "写真.png");

        assert_eq!(sanitize_file_name("CON"), "_CON");
        assert_eq!(sanitize_file_name("con.txt"), "_con.txt");
        assert_eq!(file_name("/a/COM1.tar.gz"), "_COM1.tar.gz");
        assert_eq!(sanitize_file_name("LPT9"), "_LPT9");
        assert_eq!(sanitize_file_name("COM10"), "COM10");
        assert_eq!(sanitize_file_name("file.CON"), "file.CON");
        assert_eq!(sanitize_file_name("..."), "file");
        assert_eq!(sanitize_file_name(" . "), "file");
        assert_eq!(file_name(""), "file");
        assert_eq!(file_name("/dir/"), "file");

        assert!(is_executable_name("setup.exe."));
        assert!(is_executable_name("setup.EXE. "));
        assert!(is_executable_name("notes.pdf.exe"));
        assert!(!is_executable_name("notes.exe.pdf"));
        assert!(!is_executable_name("readme"));
        assert!(!is_executable_name("photo.png"));

        assert_eq!(percent_decode_utf8("100%done"), "100%done");
        assert_eq!(percent_decode_utf8("%"), "%");
        assert_eq!(percent_decode_utf8("%2"), "%2");
        assert_eq!(percent_decode_utf8("%GG"), "%GG");
        assert_eq!(percent_decode_utf8("a+b%20c"), "a+b c");
        assert_eq!(file_name("/a/100%done.txt"), "100%done.txt");
        assert_eq!(file_name("/a/a+b.txt"), "a+b.txt");

        assert_eq!(
            download_name("日本語.txt", Some("other.bin"), "/file-upload/a/x.exe"),
            "日本語.txt"
        );
        assert_eq!(
            download_name("  ", Some("写真.png"), "/file-upload/a/x.bin"),
            "写真.png"
        );
        assert_eq!(
            download_name("", None, "/file-upload/a/My%20photo.png"),
            "My photo.png"
        );
        // A title is not a URL, so `%20` stays three characters.
        assert_eq!(
            download_name("My%20photo.png", None, "/a/other.bin"),
            "My%20photo.png"
        );
        assert_eq!(download_name("a/../../b.png", None, "/x"), "a_.._.._b.png");

        let capped = sanitize_file_name(&format!("{}.png", "あ".repeat(80)));
        assert!(capped.len() <= 200, "{}", capped.len());
        assert!(capped.ends_with(".png"), "{capped}");
        assert!(capped.contains('あ'));
    }
}
