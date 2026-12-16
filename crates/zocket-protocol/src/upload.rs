//! File and image upload for Rocket.Chat 0.74.3.
//!
//! The web client does not call `POST /api/v1/rooms.upload/:rid`. It creates
//! the file in the UploadFS store `Uploads` (`fileUploadHandler.js`,
//! `jalik:ufs`) and then calls `sendFileMessage`. That store speaks Meteor
//! DDP plus a chunked HTTP protocol, and the chunk URL depends on the
//! configured backend (GridFS, filesystem, S3, Google, WebDAV). A native
//! client posts multipart to `rooms.upload/:rid` instead. That route inserts
//! into the same `Uploads` store and calls `sendFileMessage`, so the message
//! has the same attachment shape.
//!
//! Downloads stay on `GET /file-upload/:fileId/:name`
//! (`packages/rocketchat-file-upload/server/lib/requests.js`).
//! `requestCanAccessFiles` accepts the `rc_uid` / `rc_token` cookies or the
//! `X-User-Id` / `X-Auth-Token` headers.

use std::io;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use futures_util::Stream;
use serde_json::Value;

use crate::{Auth, Error};

/// Returned when the user hits Cancel. The request is dropped.
pub const CANCELLED: &str = "cancelled";

/// `FileUpload_MediaTypeWhiteList` package default in
/// `packages/rocketchat-file-upload/server/startup/settings.js`.
pub const DEFAULT_WHITELIST: &str = "image/*,audio/*,video/*,application/zip,application/x-rar-compressed,application/pdf,text/plain,application/msword,application/vnd.openxmlformats-officedocument.wordprocessingml.document";

/// `FileUpload_MaxFileSize` package default, in bytes. `-1` means no limit.
pub const DEFAULT_MAX_BYTES: i64 = 104_857_600;

/// Largest body `fetch_file` will buffer. Same 100 MiB as [`DEFAULT_MAX_BYTES`].
pub const FILE_DOWNLOAD_CAP: usize = DEFAULT_MAX_BYTES as usize;

const CHUNK: usize = 8192;

/// Byte counter and cancel flag shared with the composer bar.
pub struct Transfer {
    pub sent: Arc<AtomicU64>,
    pub total: u64,
    pub cancel: Arc<AtomicBool>,
}

/// One multipart upload. `description` is the preview field; empty omits it.
/// `msg` is the optional message body `sendFileMessage` stores.
pub struct UploadSpec {
    pub room_id: String,
    pub name: String,
    pub mime: String,
    pub bytes: Vec<u8>,
    pub description: String,
    pub msg: String,
}

/// What `fileUpload.js` refuses before it opens the preview.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UploadBlock {
    Disabled,
    Direct,
    Empty,
    Type { shown: String },
    Size { limit: String },
}

/// Settings the 0.74.3 composer reads before `fileUpload`.
#[derive(Debug, Clone)]
pub struct UploadPolicy {
    pub enabled: bool,
    pub direct_enabled: bool,
    pub direct_room: bool,
    pub whitelist: String,
    pub max_bytes: i64,
}

/// One file attachment, as `sendFileMessage` and `messageAttachment.html` draw it.
#[derive(Debug, Clone, PartialEq)]
pub struct Media {
    pub kind: MediaKind,
    pub title: String,
    pub link: String,
    pub image_url: String,
    pub description: String,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaKind {
    Image,
    Audio,
    Video,
    File,
}

/// `[42%] name`, the text `.upload-progress-text` writes.
pub fn progress_label(percent: u8, name: &str) -> String {
    format!("[{percent}%] {name}")
}

/// Floored share of `total`, capped at 100. An empty file is already done.
pub fn percent(sent: u64, total: u64) -> u8 {
    if total == 0 {
        return 100;
    }
    let pct = sent.saturating_mul(100) / total;
    u8::try_from(pct).unwrap_or(100).min(100)
}

/// `encodeURI` from `sendFileMessage`: the file name keeps `/` and the
/// unreserved characters, and every other UTF-8 byte is `%HH`.
pub fn encode_uri(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        if is_uri_unescaped(byte) {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

fn is_uri_unescaped(byte: u8) -> bool {
    matches!(
        byte,
        b'A'..=b'Z'
            | b'a'..=b'z'
            | b'0'..=b'9'
            | b';'
            | b','
            | b'/'
            | b'?'
            | b':'
            | b'@'
            | b'&'
            | b'='
            | b'+'
            | b'$'
            | b'-'
            | b'_'
            | b'.'
            | b'!'
            | b'~'
            | b'*'
            | b'\''
            | b'('
            | b')'
            | b'#'
    )
}

/// `/file-upload/${file._id}/${encodeURI(file.name)}`.
pub fn file_upload_path(file_id: &str, name: &str) -> String {
    format!("/file-upload/{file_id}/{}", encode_uri(name))
}

/// `fileUploadIsValidContentType`. An empty whitelist or `*` allows every type.
pub fn content_type_allowed(whitelist: &str, mime: &str) -> bool {
    let Some(list) = media_whitelist(whitelist) else {
        return true;
    };
    if mime.is_empty() {
        return false;
    }
    if list.iter().any(|item| item == mime) {
        return true;
    }
    let Some((major, _)) = mime.split_once('/') else {
        return false;
    };
    let wild = format!("{major}/*");
    list.iter().any(|item| item == &wild)
}

fn media_whitelist(raw: &str) -> Option<Vec<String>> {
    let raw = raw.trim();
    if raw.is_empty() || raw == "*" {
        return None;
    }
    Some(
        raw.split(',')
            .map(str::trim)
            .filter(|item| !item.is_empty())
            .map(str::to_string)
            .collect(),
    )
}

/// `mime.lookup(file.name)` for the types the 0.74.3 whitelist names, plus
/// the image, audio and video types the message box records. Unknown names
/// are `None`, which the preview shows as `*.ext`.
pub fn mime_from_name(name: &str) -> Option<&'static str> {
    Some(match extension(name).to_ascii_lowercase().as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "svg" => "image/svg+xml",
        "mp3" => "audio/mp3",
        "wav" => "audio/wav",
        "ogg" => "audio/ogg",
        "m4a" => "audio/mp4",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "mov" => "video/quicktime",
        "zip" => "application/zip",
        "rar" => "application/x-rar-compressed",
        "pdf" => "application/pdf",
        "txt" | "log" => "text/plain",
        "doc" => "application/msword",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        _ => return None,
    })
}

/// Type stored on the upload. An unknown name becomes `application/octet-stream`
/// only after the whitelist has allowed it.
pub fn upload_mime(name: &str) -> String {
    mime_from_name(name)
        .unwrap_or("application/octet-stream")
        .to_string()
}

fn extension(name: &str) -> &str {
    match name.rsplit_once('.') {
        Some((_, ext)) if !ext.is_empty() => ext,
        _ => "",
    }
}

/// `FileUpload_MaxFileSize` from a public setting value. Missing uses the
/// package default. `-1` is unlimited.
pub fn max_file_bytes(value: Option<&Value>) -> i64 {
    let Some(value) = value else {
        return DEFAULT_MAX_BYTES;
    };
    if let Some(n) = value.as_i64() {
        return n;
    }
    if let Some(n) = value.as_u64() {
        return i64::try_from(n).unwrap_or(i64::MAX);
    }
    if let Some(n) = value.as_f64() {
        if n.is_finite() {
            return n as i64;
        }
    }
    if let Some(text) = value.as_str() {
        if let Ok(n) = text.trim().parse::<i64>() {
            return n;
        }
    }
    DEFAULT_MAX_BYTES
}

/// `formatBytes` in `fileUpload.js` (base 1000, three decimals, then parseFloat).
pub fn format_upload_bytes(bytes: u64) -> String {
    if bytes == 0 {
        return "0 Bytes".into();
    }
    let k = 1000_f64;
    let sizes = ["Bytes", "KB", "MB", "GB", "TB", "PB"];
    let mut index = ((bytes as f64).ln() / k.ln()).floor() as usize;
    if index >= sizes.len() {
        index = sizes.len() - 1;
    }
    let value = (bytes as f64) / k.powi(index as i32);
    let text = format!("{value:.3}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    format!("{text} {}", sizes[index])
}

/// Client-side gate matching `fileUpload` plus `FileUpload.validateFileUpload`.
/// `mime` is empty when `mime.lookup` would return false.
pub fn check_upload(
    policy: &UploadPolicy,
    name: &str,
    mime: &str,
    size: u64,
) -> Result<(), UploadBlock> {
    if !policy.enabled {
        return Err(UploadBlock::Disabled);
    }
    if policy.direct_room && !policy.direct_enabled {
        return Err(UploadBlock::Direct);
    }
    if size == 0 {
        return Err(UploadBlock::Empty);
    }
    if !content_type_allowed(&policy.whitelist, mime) {
        let shown = if mime.is_empty() {
            let ext = extension(name);
            if ext.is_empty() {
                "*".into()
            } else {
                format!("*.{ext}")
            }
        } else {
            mime.to_string()
        };
        return Err(UploadBlock::Type { shown });
    }
    if policy.max_bytes > -1 && size > policy.max_bytes as u64 {
        return Err(UploadBlock::Size {
            limit: format_upload_bytes(policy.max_bytes as u64),
        });
    }
    Ok(())
}

/// Classify one attachment. Quotes and other non-file attachments are `None`.
pub fn attachment_media(attachment: &Value) -> Option<Media> {
    let title = text(attachment, "title");
    let description = text(attachment, "description");
    let link = text(attachment, "title_link");
    let image_url = text(attachment, "image_url");
    let audio_url = text(attachment, "audio_url");
    let video_url = text(attachment, "video_url");
    let (kind, image_url) = if !image_url.is_empty() {
        (MediaKind::Image, image_url)
    } else if !audio_url.is_empty() {
        (MediaKind::Audio, String::new())
    } else if !video_url.is_empty() {
        (MediaKind::Video, String::new())
    } else if !link.is_empty() {
        (MediaKind::File, String::new())
    } else {
        return None;
    };
    let link = if link.is_empty() {
        match kind {
            MediaKind::Audio => audio_url,
            MediaKind::Video => video_url,
            MediaKind::Image => image_url.clone(),
            MediaKind::File => String::new(),
        }
    } else {
        link
    };
    let (width, height) = dimensions(attachment);
    Some(Media {
        kind,
        title,
        link,
        image_url,
        description,
        width,
        height,
    })
}

/// `<source src>` of `<video class="inline-video">`. Empty when `video_url` is absent.
pub fn attachment_video_url(attachment: &Value) -> String {
    text(attachment, "video_url")
}

/// `messageAttachment.js` `collapsed()`. A missing field and JSON `null` are
/// both `null` in that helper, so the chevron starts open. This is not
/// `mediaCollapsed`: `collapseMediaByDefault` does not move the chevron.
pub fn attachment_collapsed(attachment: &Value) -> bool {
    match attachment.get("collapsed") {
        Some(value) if !value.is_null() => value.as_bool().unwrap_or(false),
        _ => false,
    }
}

/// `room.js` `click .collapse-switch`. `shown_collapsed` is the boolean on
/// `data-collapsed`. The update stores the opposite on the local message.
/// `ChatMessage` is `new Mongo.Collection(null)`, so this is not a DDP method.
/// The same handler writes `urls.<index>.collapsed` when `urls` is present.
pub fn apply_collapse_switch(message: &mut Value, index: usize, shown_collapsed: bool) -> bool {
    let next = Value::Bool(!shown_collapsed);
    let mut changed = false;
    if message.get("attachments").is_some() {
        if let Some(Value::Object(obj)) = message.pointer_mut(&format!("/attachments/{index}")) {
            obj.insert("collapsed".into(), next.clone());
            changed = true;
        }
    }
    if message.get("urls").is_some() {
        if let Some(Value::Object(obj)) = message.pointer_mut(&format!("/urls/{index}")) {
            obj.insert("collapsed".into(), next);
            changed = true;
        }
    }
    changed
}

/// Keep a local chevron flag when a stream copy of the same attachment arrives.
/// The server stores `collapsed` only when the sender set it. A click in this
/// client is the newer value for that attachment.
pub fn keep_local_attachment_state(previous: &Value, next: &mut Value) {
    let Some(prev) = previous
        .get("attachments")
        .and_then(|value| value.as_array())
    else {
        return;
    };
    let Some(list) = next
        .get_mut("attachments")
        .and_then(|value| value.as_array_mut())
    else {
        return;
    };
    for (index, item) in list.iter_mut().enumerate() {
        let Some(old) = prev.get(index) else {
            continue;
        };
        if !same_attachment(old, item) {
            continue;
        }
        let Some(flag) = old.get("collapsed").filter(|value| value.is_boolean()) else {
            continue;
        };
        let Some(obj) = item.as_object_mut() else {
            continue;
        };
        obj.insert("collapsed".into(), flag.clone());
    }
}

fn same_attachment(old: &Value, new: &Value) -> bool {
    let old_link = old.get("title_link");
    let new_link = new.get("title_link");
    if old_link.is_some() || new_link.is_some() {
        return old_link == new_link;
    }
    old.get("title") == new.get("title") && old.get("text") == new.get("text")
}

/// pdf.js `getViewport` scale in `message.js` `renderPdfToCanvas`.
/// User space is 72 dpi, so page 1 is rendered at 36 dpi.
pub const PDF_CANVAS_SCALE: f64 = 0.5;
pub const PDF_CANVAS_DPI: u32 = 36;

/// The link `renderPdfToCanvas` draws, or `None` when the canvas stays hidden.
///
/// `isPDF` requires attachment `type` `file`, a `title_link` that
/// `endsWith('.pdf')`, and a parent `file`. `onViewRendered` only calls the
/// renderer when `file.type` is `application/pdf`. The canvas sits in
/// `unless collapsed`, so `collapseMediaByDefault` does not hide it.
pub fn pdf_canvas_link<'a>(message: &'a Value, attachment: &'a Value) -> Option<&'a str> {
    let file_type = message
        .pointer("/file/type")
        .and_then(|value| value.as_str())?;
    if file_type != "application/pdf" {
        return None;
    }
    if attachment.get("type").and_then(|value| value.as_str()) != Some("file") {
        return None;
    }
    let link = attachment
        .get("title_link")
        .and_then(|value| value.as_str())?;
    if !link.ends_with(".pdf") {
        return None;
    }
    if attachment_collapsed(attachment) {
        return None;
    }
    Some(link)
}

/// Poll `child` until it exits or `timeout` elapses.
///
/// External parsers and players are not trusted to finish. `Child::wait`
/// would pin the caller for as long as the process lives. On timeout the
/// child is killed and reaped, and `Ok(None)` means the limit was hit
/// rather than an exit status. A real exit is `Ok(Some(status))`.
pub fn wait_child_timeout(
    child: &mut std::process::Child,
    timeout: std::time::Duration,
) -> std::io::Result<Option<std::process::ExitStatus>> {
    let start = std::time::Instant::now();
    let slice = std::time::Duration::from_millis(20);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(Some(status)),
            Ok(None) => {}
            Err(err) => {
                // Still reap. Dropping `Child` does not wait, so a later
                // exit would leave a zombie for the life of this process.
                let _ = child.kill();
                let _ = child.wait();
                return Err(err);
            }
        }
        if start.elapsed() >= timeout {
            // Reap after the kill. A process that exits in the gap still
            // has to be waited on, or it stays a zombie.
            let _ = child.kill();
            let _ = child.wait();
            return Ok(None);
        }
        let left = timeout.saturating_sub(start.elapsed());
        std::thread::sleep(slice.min(left));
    }
}

/// Page 1 of a PDF as a PNG, at [`PDF_CANVAS_DPI`].
/// `renderPdfToCanvas` uses pdf.js `getPage(1)` and `scale` 0.5.
/// A file poppler will not open returns an error. The row then stays the
/// title and the download.
pub fn render_pdf_first_page(pdf: &[u8]) -> Result<Vec<u8>, String> {
    if pdf.is_empty() {
        return Err("empty pdf".into());
    }
    if pdf.len() > 25 * 1024 * 1024 {
        return Err("pdf too large".into());
    }
    let stamp = PDF_RENDER_SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir();
    let stem = format!("zocket-pdf-{}-{}", std::process::id(), stamp);
    let pdf_path = dir.join(format!("{stem}.pdf"));
    let prefix = dir.join(&stem);
    let png_path = dir.join(format!("{stem}.png"));
    // stderr goes to a file. A pipe fills up and `wait` never returns.
    let err_path = dir.join(format!("{stem}.err"));
    let _guard = PdfTemp {
        pdf: pdf_path.clone(),
        png: png_path.clone(),
        err: err_path.clone(),
    };
    std::fs::write(&pdf_path, pdf).map_err(|err| err.to_string())?;
    let stderr = std::fs::File::create(&err_path).map_err(|err| err.to_string())?;
    let mut child = std::process::Command::new("pdftoppm")
        .args([
            "-f",
            "1",
            "-l",
            "1",
            "-r",
            &PDF_CANVAS_DPI.to_string(),
            "-png",
            "-singlefile",
        ])
        .arg(&pdf_path)
        .arg(&prefix)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(stderr)
        .spawn()
        .map_err(|err| err.to_string())?;
    let status = wait_child_timeout(&mut child, std::time::Duration::from_secs(15))
        .map_err(|err| err.to_string())?;
    let Some(status) = status else {
        return Err("pdftoppm timed out".into());
    };
    if !status.success() {
        let err_bytes = std::fs::read(&err_path).unwrap_or_default();
        let err = String::from_utf8_lossy(&err_bytes);
        let err = err.trim();
        return Err(if err.is_empty() {
            "pdftoppm failed".into()
        } else {
            err.to_string()
        });
    }
    let png = std::fs::read(&png_path).map_err(|err| err.to_string())?;
    if png.len() > 8 * 1024 * 1024 {
        return Err("pdf page too large".into());
    }
    Ok(png)
}

static PDF_RENDER_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

struct PdfTemp {
    pdf: std::path::PathBuf,
    png: std::path::PathBuf,
    err: std::path::PathBuf,
}

impl Drop for PdfTemp {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.pdf);
        let _ = std::fs::remove_file(&self.png);
        let _ = std::fs::remove_file(&self.err);
    }
}

fn text(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string()
}

fn dimensions(attachment: &Value) -> (f64, f64) {
    let width = number(attachment.pointer("/image_dimensions/width"));
    let height = number(attachment.pointer("/image_dimensions/height"));
    (width, height)
}

fn number(value: Option<&Value>) -> f64 {
    let Some(value) = value else {
        return 0.0;
    };
    value
        .as_f64()
        .or_else(|| value.as_i64().map(|n| n as f64))
        .or_else(|| value.as_u64().map(|n| n as f64))
        .unwrap_or(0.0)
}

/// Bytes from `GET /file-upload/...`, plus the name the server asked us to use.
#[derive(Debug)]
pub struct FetchedFile {
    pub content_type: String,
    /// Parsed `Content-Disposition` filename. `None` when the header is missing
    /// or does not carry a usable `filename` / `filename*` parameter.
    pub filename: Option<String>,
    pub bytes: Vec<u8>,
}

/// `filename` / `filename*` from a `Content-Disposition` header value.
///
/// Parameters are split on `;` outside of quoted strings, so a semicolon
/// inside a quoted name stays part of the name. `filename*` (RFC 5987) wins
/// over `filename` when its charset is `utf-8` or `iso-8859-1`. Any other
/// charset is ignored and the plain `filename` is used instead. An empty
/// name is `None`.
pub fn content_disposition_filename(value: &str) -> Option<String> {
    let mut extended = None;
    let mut plain = None;
    for (name, raw) in disposition_parameters(value) {
        if extended.is_none() && name.eq_ignore_ascii_case("filename*") {
            extended = decode_extended_filename(&raw);
        } else if plain.is_none() && name.eq_ignore_ascii_case("filename") {
            plain = nonempty(unquote_header(&raw));
        }
    }
    extended.or(plain)
}

fn nonempty(name: String) -> Option<String> {
    if name.trim().is_empty() {
        None
    } else {
        Some(name)
    }
}

/// `token` or `token=value` pieces. The leading disposition type (`attachment`)
/// has no `=` and is skipped by the caller.
fn disposition_parameters(value: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut rest = value.trim();
    while !rest.is_empty() {
        let (piece, next) = split_disposition_piece(rest);
        rest = next.trim_start();
        let piece = piece.trim();
        if piece.is_empty() {
            continue;
        }
        let Some((name, raw)) = piece.split_once('=') else {
            continue;
        };
        let name = name.trim();
        if name.is_empty() {
            continue;
        }
        out.push((name.to_string(), raw.trim().to_string()));
    }
    out
}

/// Split on the next `;` that is not inside a quoted string. A backslash
/// inside quotes escapes the following character, including a quote or a
/// semicolon, so those do not end the parameter.
fn split_disposition_piece(input: &str) -> (&str, &str) {
    let mut in_quotes = false;
    let mut escape = false;
    for (index, ch) in input.char_indices() {
        if escape {
            escape = false;
            continue;
        }
        if in_quotes && ch == '\\' {
            escape = true;
            continue;
        }
        if ch == '"' {
            in_quotes = !in_quotes;
            continue;
        }
        if ch == ';' && !in_quotes {
            return (&input[..index], &input[index + ch.len_utf8()..]);
        }
    }
    (input, "")
}

/// Strip one pair of surrounding quotes and RFC 2616 backslash escapes.
/// Unquoted text is returned unchanged, including raw UTF-8 Japanese or Korean.
fn unquote_header(raw: &str) -> String {
    let raw = raw.trim();
    if raw.len() < 2 || !raw.starts_with('"') || !raw.ends_with('"') {
        return raw.to_string();
    }
    let inner = &raw[1..raw.len() - 1];
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some(escaped) => out.push(escaped),
                None => out.push('\\'),
            }
        } else {
            out.push(ch);
        }
    }
    out
}

/// `charset'language'percent-encoded`. `+` is a literal plus, not a space:
/// this is an RFC 5987 value, not form data.
fn decode_extended_filename(raw: &str) -> Option<String> {
    let raw = unquote_header(raw);
    let (charset, rest) = raw.split_once('\'')?;
    let (_language, encoded) = rest.split_once('\'')?;
    let bytes = percent_decode_bytes(encoded);
    let name = match charset.trim().to_ascii_lowercase().as_str() {
        "utf-8" => String::from_utf8_lossy(&bytes).into_owned(),
        "iso-8859-1" => bytes.iter().copied().map(char::from).collect(),
        _ => return None,
    };
    nonempty(name)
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

/// `GET /file-upload/:fileId/:name` with both auth forms `requestCanAccessFiles` accepts.
///
/// `http` must use [`reqwest::redirect::Policy::none`]. The read stops at
/// [`FILE_DOWNLOAD_CAP`]. A relative path is this server; an absolute URL on
/// another host is fetched with no session headers.
///
/// The filename is taken from `Content-Disposition` when the server sends one.
/// Header bytes are decoded lossily: a Japanese name may be raw UTF-8, which
/// `HeaderValue::to_str` would reject.
pub fn fetch_file(
    http: &reqwest::blocking::Client,
    auth: &Auth,
    path: &str,
) -> Result<FetchedFile, Error> {
    fetch_file_capped(http, auth, path, FILE_DOWNLOAD_CAP)
}

/// [`fetch_file`] with an explicit byte cap. Auto-loaded images and PDF
/// canvases pass a cap below [`FILE_DOWNLOAD_CAP`].
pub fn fetch_file_capped(
    http: &reqwest::blocking::Client,
    auth: &Auth,
    path: &str,
    cap: usize,
) -> Result<FetchedFile, Error> {
    let url = if path.starts_with("http://") || path.starts_with("https://") {
        path.to_string()
    } else {
        format!("{}{path}", auth.server)
    };
    let got = crate::net::get_capped(http, auth, &url, cap, Duration::from_secs(30), "download")?;
    Ok(FetchedFile {
        content_type: got.content_type,
        filename: got
            .content_disposition
            .as_deref()
            .and_then(content_disposition_filename),
        bytes: got.bytes,
    })
}

/// Posts `spec` to `rooms.upload`. A `Transfer` reports bytes and aborts on cancel.
pub fn post_rooms_upload(
    auth: &Auth,
    spec: UploadSpec,
    transfer: Option<Transfer>,
) -> Result<Value, Error> {
    post_with_timeout(auth, spec, transfer, Duration::from_secs(120))
}

fn post_with_timeout(
    auth: &Auth,
    spec: UploadSpec,
    transfer: Option<Transfer>,
    timeout: Duration,
) -> Result<Value, Error> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|err| Error::Message(err.to_string()))?;
    runtime.block_on(send_upload(auth, spec, transfer, timeout))
}

async fn send_upload(
    auth: &Auth,
    spec: UploadSpec,
    transfer: Option<Transfer>,
    timeout: Duration,
) -> Result<Value, Error> {
    let cancel = transfer.as_ref().map(|item| item.cancel.clone());
    if cancel
        .as_ref()
        .is_some_and(|flag| flag.load(Ordering::Relaxed))
    {
        return Err(Error::Message(CANCELLED.into()));
    }
    // `rooms.upload` sends `X-Auth-Token`. Stop a redirect that would carry
    // it off this origin; reqwest cannot remove that header on the hop.
    let client = reqwest::Client::builder()
        .redirect(crate::net::redirect_policy())
        .timeout(timeout)
        .build()
        .map_err(|err| Error::Message(err.to_string()))?;
    let mime = if spec.mime.is_empty() {
        "application/octet-stream".to_string()
    } else {
        spec.mime.clone()
    };
    let total = spec.bytes.len() as u64;
    let part = if let Some(item) = transfer.as_ref() {
        let stream = byte_stream(spec.bytes, item.sent.clone(), item.cancel.clone());
        reqwest::multipart::Part::stream_with_length(reqwest::Body::wrap_stream(stream), total)
    } else {
        reqwest::multipart::Part::bytes(spec.bytes)
    };
    let part = part
        .file_name(spec.name.clone())
        .mime_str(&mime)
        .map_err(|err| Error::Message(err.to_string()))?;
    let mut form = reqwest::multipart::Form::new().text("msg", spec.msg.clone());
    if !spec.description.is_empty() {
        form = form.text("description", spec.description.clone());
    }
    let form = form.part("file", part);
    let url = format!("{}/api/v1/rooms.upload/{}", auth.server, spec.room_id);
    let pending = client
        .post(url)
        .timeout(timeout)
        .header("X-Auth-Token", &auth.token)
        .header("X-User-Id", &auth.user_id)
        .multipart(form)
        .send();
    let result = if let Some(flag) = cancel.clone() {
        tokio::select! {
            biased;
            _ = until_cancel(flag) => Err(Error::Message(CANCELLED.into())),
            response = pending => map_response(response).await,
        }
    } else {
        map_response(pending.await).await
    };
    if result.is_err()
        && cancel
            .as_ref()
            .is_some_and(|flag| flag.load(Ordering::Relaxed))
    {
        return Err(Error::Message(CANCELLED.into()));
    }
    result
}

async fn map_response(response: Result<reqwest::Response, reqwest::Error>) -> Result<Value, Error> {
    let response = response.map_err(|err| Error::Message(err.to_string()))?;
    let status = response.status();
    let body: Value = response.json().await.unwrap_or(Value::Null);
    if status.is_success() {
        return Ok(body);
    }
    let text = body
        .get("error")
        .and_then(|v| v.as_str())
        .or_else(|| body.get("message").and_then(|v| v.as_str()))
        .map(str::to_string)
        .unwrap_or_else(|| format!("HTTP {status}"));
    Err(Error::Message(text))
}

async fn until_cancel(cancel: Arc<AtomicBool>) {
    loop {
        if cancel.load(Ordering::Relaxed) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

fn byte_stream(
    bytes: Vec<u8>,
    sent: Arc<AtomicU64>,
    cancel: Arc<AtomicBool>,
) -> impl Stream<Item = Result<Vec<u8>, io::Error>> + Send {
    futures_util::stream::unfold((bytes, 0usize, sent, cancel), |state| async move {
        let (bytes, offset, sent, cancel) = state;
        if cancel.load(Ordering::Relaxed) {
            return Some((
                Err(io::Error::new(io::ErrorKind::Interrupted, CANCELLED)),
                (bytes, offset, sent, cancel),
            ));
        }
        if offset >= bytes.len() {
            return None;
        }
        let end = (offset + CHUNK).min(bytes.len());
        let chunk = bytes[offset..end].to_vec();
        sent.fetch_add(chunk.len() as u64, Ordering::Relaxed);
        Some((Ok(chunk), (bytes, end, sent, cancel)))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::mpsc;
    use std::thread;
    use std::time::Instant;

    fn policy(whitelist: &str, max_bytes: i64, direct_room: bool) -> UploadPolicy {
        UploadPolicy {
            enabled: true,
            direct_enabled: true,
            direct_room,
            whitelist: whitelist.to_string(),
            max_bytes,
        }
    }

    #[test]
    fn a_refused_file_in_a_multiple_selection_stops_the_rest() {
        // `fileUpload` pops, then returns from `uploadNextFile` on the first
        // empty file or disallowed type. Later files are not previewed.
        let gate = policy("image/png,text/plain", -1, false);
        let selected = [
            ("notes.txt", "text/plain", 4u64),
            ("photo.png", "image/png", 8u64),
            ("empty.txt", "text/plain", 0u64),
        ];
        let ordered = crate::preview_order(selected.to_vec());
        assert_eq!(
            ordered,
            [
                ("empty.txt", "text/plain", 0),
                ("photo.png", "image/png", 8),
                ("notes.txt", "text/plain", 4),
            ]
        );
        let mut shown = Vec::new();
        let mut stopped = None;
        for (name, mime, size) in ordered {
            match check_upload(&gate, name, mime, size) {
                Ok(()) => shown.push(name),
                Err(block) => {
                    stopped = Some(block);
                    break;
                }
            }
        }
        assert!(shown.is_empty());
        assert!(matches!(stopped, Some(UploadBlock::Empty)));

        let selected = [
            ("bad.exe", "", 3u64),
            ("photo.png", "image/png", 8u64),
            ("notes.txt", "text/plain", 4u64),
        ];
        let mut shown = Vec::new();
        for (name, mime, size) in crate::preview_order(selected.to_vec()) {
            if check_upload(&gate, name, mime, size).is_err() {
                break;
            }
            shown.push(name);
        }
        assert_eq!(shown, ["notes.txt", "photo.png"]);
    }

    #[test]
    fn the_whitelist_matches_fileuploadisvalidcontenttype() {
        assert!(content_type_allowed("", "image/png"));
        assert!(content_type_allowed("*", "application/octet-stream"));
        assert!(content_type_allowed(DEFAULT_WHITELIST, "image/png"));
        assert!(content_type_allowed(DEFAULT_WHITELIST, "audio/mp3"));
        assert!(content_type_allowed(DEFAULT_WHITELIST, "application/pdf"));
        assert!(!content_type_allowed(
            DEFAULT_WHITELIST,
            "application/octet-stream"
        ));
        assert!(!content_type_allowed("image/png, text/plain", ""));
        assert!(content_type_allowed(
            " image/png , text/plain ",
            "image/png"
        ));
        assert!(!content_type_allowed("image/png", "image/jpeg"));
    }

    #[test]
    fn names_use_the_0743_mime_lookup_and_encodeuri_path() {
        assert_eq!(mime_from_name("Photo.PNG"), Some("image/png"));
        assert_eq!(mime_from_name("メモ.txt"), Some("text/plain"));
        assert_eq!(mime_from_name("archive.zip"), Some("application/zip"));
        assert_eq!(mime_from_name("run.exe"), None);
        assert_eq!(upload_mime("run.exe"), "application/octet-stream");
        assert_eq!(
            file_upload_path("abc", "my file.png"),
            "/file-upload/abc/my%20file.png"
        );
        assert_eq!(
            file_upload_path("abc", "メモ.txt"),
            "/file-upload/abc/%E3%83%A1%E3%83%A2.txt"
        );
        assert_eq!(format_upload_bytes(0), "0 Bytes");
        assert_eq!(format_upload_bytes(1500), "1.5 KB");
        assert_eq!(percent(0, 100), 0);
        assert_eq!(percent(50, 100), 50);
        assert_eq!(percent(100, 100), 100);
        assert_eq!(percent(0, 0), 100);
        assert_eq!(progress_label(42, "メモ.txt"), "[42%] メモ.txt");
    }

    #[test]
    fn the_preview_refuses_what_fileupload_refuses() {
        let open = policy(DEFAULT_WHITELIST, 1000, false);
        assert_eq!(check_upload(&open, "notes.txt", "text/plain", 4), Ok(()));
        assert_eq!(
            check_upload(
                &UploadPolicy {
                    enabled: false,
                    ..open.clone()
                },
                "notes.txt",
                "text/plain",
                4
            ),
            Err(UploadBlock::Disabled)
        );
        assert_eq!(
            check_upload(
                &UploadPolicy {
                    direct_enabled: false,
                    direct_room: true,
                    ..open.clone()
                },
                "notes.txt",
                "text/plain",
                4
            ),
            Err(UploadBlock::Direct)
        );
        assert_eq!(
            check_upload(&open, "empty.txt", "text/plain", 0),
            Err(UploadBlock::Empty)
        );
        assert_eq!(
            check_upload(&open, "run.exe", "", 4),
            Err(UploadBlock::Type {
                shown: "*.exe".into()
            })
        );
        assert_eq!(
            check_upload(&open, "big.txt", "text/plain", 1001),
            Err(UploadBlock::Size {
                limit: format_upload_bytes(1000)
            })
        );
        assert_eq!(max_file_bytes(None), DEFAULT_MAX_BYTES);
        assert_eq!(max_file_bytes(Some(&json!(-1))), -1);
        assert_eq!(max_file_bytes(Some(&json!("20"))), 20);
        let unlimited = policy("", -1, false);
        assert_eq!(check_upload(&unlimited, "run.exe", "", 50_000_000), Ok(()));
    }

    #[test]
    fn attachments_match_sendfilemessage() {
        let image = json!({
            "title": "photo.png",
            "type": "file",
            "description": "sunset",
            "title_link": "/file-upload/id/photo.png",
            "title_link_download": true,
            "image_url": "/file-upload/id/photo.png",
            "image_type": "image/png",
            "image_dimensions": { "width": 800, "height": 600 }
        });
        let shown = attachment_media(&image).unwrap();
        assert_eq!(shown.kind, MediaKind::Image);
        assert_eq!(shown.link, "/file-upload/id/photo.png");
        assert_eq!(shown.image_url, "/file-upload/id/photo.png");
        assert_eq!(shown.description, "sunset");
        assert_eq!((shown.width, shown.height), (800.0, 600.0));

        let file = json!({
            "title": "notes.txt",
            "type": "file",
            "title_link": "/file-upload/id/notes.txt",
            "title_link_download": true
        });
        assert_eq!(attachment_media(&file).unwrap().kind, MediaKind::File);

        let audio = json!({
            "title": "Audio record.mp3",
            "audio_url": "/file-upload/id/Audio%20record.mp3",
            "title_link": "/file-upload/id/Audio%20record.mp3"
        });
        assert_eq!(attachment_media(&audio).unwrap().kind, MediaKind::Audio);

        let video = json!({
            "title": "clip.webm",
            "video_url": "/file-upload/id/clip.webm",
            "title_link": "/file-upload/id/clip.webm"
        });
        assert_eq!(attachment_media(&video).unwrap().kind, MediaKind::Video);
        assert_eq!(attachment_video_url(&video), "/file-upload/id/clip.webm");
        assert!(attachment_video_url(&file).is_empty());
        assert!(attachment_media(&json!({"author_name": "ada", "text": "hi"})).is_none());
    }

    #[test]
    fn the_byte_stream_counts_chunks_and_stops_when_cancelled() {
        let sent = Arc::new(AtomicU64::new(0));
        let cancel = Arc::new(AtomicBool::new(false));
        let bytes = vec![7u8; 20_000];
        let stream = byte_stream(bytes, sent.clone(), cancel.clone());
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let chunks: Vec<_> = runtime.block_on(async {
            use futures_util::StreamExt;
            stream.collect().await
        });
        assert!(chunks.iter().all(Result::is_ok));
        assert_eq!(sent.load(Ordering::Relaxed), 20_000);
        assert_eq!(percent(8192, 20_000), 40);

        cancel.store(true, Ordering::Relaxed);
        let stream = byte_stream(vec![1, 2, 3], Arc::new(AtomicU64::new(0)), cancel);
        let first = runtime.block_on(async {
            use futures_util::StreamExt;
            stream.take(1).collect::<Vec<_>>().await
        });
        assert!(first[0].is_err());
    }

    struct Captured {
        head: String,
        body: Vec<u8>,
    }

    fn header<'a>(head: &'a str, name: &str) -> Option<&'a str> {
        head.lines().find_map(|line| {
            let (key, value) = line.split_once(':')?;
            if key.eq_ignore_ascii_case(name) {
                Some(value.trim())
            } else {
                None
            }
        })
    }

    fn header_end(buf: &[u8]) -> Option<usize> {
        buf.windows(4)
            .position(|window| window == b"\r\n\r\n")
            .map(|index| index + 4)
    }

    fn read_http(sock: &mut std::net::TcpStream) -> (String, Vec<u8>) {
        sock.set_read_timeout(Some(Duration::from_secs(2))).ok();
        let mut buf = Vec::new();
        let mut tmp = [0u8; 8192];
        loop {
            match sock.read(&mut tmp) {
                Ok(0) => break,
                Ok(n) => buf.extend_from_slice(&tmp[..n]),
                Err(err)
                    if err.kind() == io::ErrorKind::TimedOut
                        || err.kind() == io::ErrorKind::WouldBlock =>
                {
                    break
                }
                Err(_) => break,
            }
            if let Some(end) = header_end(&buf) {
                let head = String::from_utf8_lossy(&buf[..end]).into_owned();
                let len = header(&head, "content-length")
                    .and_then(|value| value.parse().ok())
                    .unwrap_or(0);
                if buf.len() >= end + len {
                    return (head, buf[end..end + len].to_vec());
                }
            }
        }
        (String::from_utf8_lossy(&buf).into_owned(), Vec::new())
    }

    fn response(status: &str, content_type: &str, body: &[u8]) -> Vec<u8> {
        let head = format!(
            "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        );
        let mut out = head.into_bytes();
        out.extend_from_slice(body);
        out
    }

    fn no_redirect_client() -> reqwest::blocking::Client {
        reqwest::blocking::Client::builder()
            .timeout(Duration::from_secs(5))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap()
    }

    /// Body with no `Content-Length`, so the cap is enforced while streaming.
    fn response_stream(status: &str, content_type: &str, body: &[u8]) -> Vec<u8> {
        let head = format!(
            "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nConnection: close\r\n\r\n"
        );
        let mut out = head.into_bytes();
        out.extend_from_slice(body);
        out
    }

    fn redirect_to(location: &str) -> Vec<u8> {
        format!(
            "HTTP/1.1 302 Found\r\nLocation: {location}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        )
        .into_bytes()
    }

    fn spawn_server(reply: Vec<u8>) -> (String, mpsc::Receiver<Captured>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            let Ok((mut sock, _)) = listener.accept() else {
                return;
            };
            let (head, body) = read_http(&mut sock);
            let _ = sock.write_all(&reply);
            let _ = tx.send(Captured { head, body });
        });
        (format!("http://{addr}"), rx)
    }

    fn auth_for(server: &str) -> Auth {
        Auth {
            server: server.to_string(),
            user_id: "uid".into(),
            token: "tok".into(),
            username: "ada".into(),
            name: "Ada".into(),
        }
    }

    #[test]
    fn rooms_upload_posts_the_multipart_the_0743_route_reads() {
        let (server, rx) = spawn_server(response(
            "200 OK",
            "application/json",
            br#"{"success":true}"#,
        ));
        let bytes = b"hello-file".to_vec();
        let sent = Arc::new(AtomicU64::new(0));
        let transfer = Transfer {
            sent: sent.clone(),
            total: bytes.len() as u64,
            cancel: Arc::new(AtomicBool::new(false)),
        };
        let body = post_with_timeout(
            &auth_for(&server),
            UploadSpec {
                room_id: "ROOMID".into(),
                name: "メモ.txt".into(),
                mime: "text/plain".into(),
                bytes: bytes.clone(),
                description: "説明".into(),
                msg: String::new(),
            },
            Some(transfer),
            Duration::from_secs(5),
        )
        .unwrap();
        assert_eq!(body["success"], true);
        assert_eq!(sent.load(Ordering::Relaxed), bytes.len() as u64);
        let captured = rx.recv_timeout(Duration::from_secs(2)).unwrap();
        let head = captured.head.to_ascii_lowercase();
        assert!(
            head.lines()
                .next()
                .unwrap()
                .contains("post /api/v1/rooms.upload/roomid "),
            "{}",
            captured.head
        );
        assert_eq!(header(&captured.head, "x-auth-token"), Some("tok"));
        assert_eq!(header(&captured.head, "x-user-id"), Some("uid"));
        let raw = String::from_utf8_lossy(&captured.body);
        assert!(raw.contains("name=\"file\""), "{raw}");
        assert!(raw.contains("name=\"description\""), "{raw}");
        assert!(raw.contains("name=\"msg\""), "{raw}");
        assert!(captured
            .body
            .windows("メモ.txt".len())
            .any(|w| w == "メモ.txt".as_bytes()));
        assert!(captured
            .body
            .windows("説明".len())
            .any(|w| w == "説明".as_bytes()));
        assert!(captured
            .body
            .windows(bytes.len())
            .any(|w| w == bytes.as_slice()));
        assert!(raw.contains("text/plain"), "{raw}");
    }

    #[test]
    fn a_rejected_upload_keeps_the_server_error() {
        let (server, _rx) = spawn_server(response(
            "400 Bad Request",
            "application/json",
            br#"{"success":false,"error":"error-invalid-file-type"}"#,
        ));
        let err = post_with_timeout(
            &auth_for(&server),
            UploadSpec {
                room_id: "ROOMID".into(),
                name: "notes.txt".into(),
                mime: "text/plain".into(),
                bytes: b"x".to_vec(),
                description: String::new(),
                msg: String::new(),
            },
            None,
            Duration::from_secs(5),
        )
        .unwrap_err();
        assert_eq!(err.to_string(), "error-invalid-file-type");
    }

    #[test]
    fn cancel_aborts_before_the_mock_server_responds() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        thread::spawn(move || {
            let Ok((mut sock, _)) = listener.accept() else {
                return;
            };
            let deadline = Instant::now() + Duration::from_secs(2);
            sock.set_read_timeout(Some(Duration::from_millis(100))).ok();
            while Instant::now() < deadline {
                let mut buf = [0u8; 1024];
                match sock.read(&mut buf) {
                    Ok(0) => return,
                    Ok(_) => {}
                    Err(err)
                        if err.kind() == io::ErrorKind::TimedOut
                            || err.kind() == io::ErrorKind::WouldBlock => {}
                    Err(_) => return,
                }
            }
        });
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(150));
            flag.store(true, Ordering::Relaxed);
        });
        let started = Instant::now();
        let err = post_with_timeout(
            &auth_for(&format!("http://{addr}")),
            UploadSpec {
                room_id: "ROOMID".into(),
                name: "notes.txt".into(),
                mime: "text/plain".into(),
                bytes: b"hello-file".to_vec(),
                description: String::new(),
                msg: String::new(),
            },
            Some(Transfer {
                sent: Arc::new(AtomicU64::new(0)),
                total: 10,
                cancel,
            }),
            Duration::from_secs(3),
        )
        .unwrap_err();
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "cancel took {:?}",
            started.elapsed()
        );
        assert_eq!(err.to_string(), CANCELLED);
    }

    #[test]
    fn file_download_sends_the_cookie_and_the_auth_headers() {
        let (server, rx) = spawn_server(response("200 OK", "image/png", b"PNGDATA"));
        let path = file_upload_path("abc", "my file.png");
        let fetched = fetch_file(&no_redirect_client(), &auth_for(&server), &path).unwrap();
        assert!(
            fetched.content_type.starts_with("image/png"),
            "{}",
            fetched.content_type
        );
        assert_eq!(fetched.bytes, b"PNGDATA");
        assert!(fetched.filename.is_none());
        let captured = rx.recv_timeout(Duration::from_secs(2)).unwrap();
        let line = captured.head.lines().next().unwrap().to_ascii_lowercase();
        assert!(
            line.contains("get /file-upload/abc/my%20file.png "),
            "{}",
            captured.head
        );
        assert_eq!(header(&captured.head, "x-auth-token"), Some("tok"));
        assert_eq!(header(&captured.head, "x-user-id"), Some("uid"));
        let cookie = header(&captured.head, "cookie").unwrap();
        assert!(cookie.contains("rc_uid=uid"), "{cookie}");
        assert!(cookie.contains("rc_token=tok"), "{cookie}");
    }

    #[test]
    fn a_file_on_another_host_does_not_send_the_session() {
        let (other, rx) = spawn_server(response("200 OK", "text/plain", b"other"));
        let fetched = fetch_file(
            &no_redirect_client(),
            &auth_for("http://chat.example"),
            &format!("{other}/file-upload/id/a.bin"),
        )
        .unwrap();
        assert!(
            fetched.content_type.starts_with("text/plain"),
            "{}",
            fetched.content_type
        );
        assert_eq!(fetched.bytes, b"other");
        let captured = rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert!(
            header(&captured.head, "x-auth-token").is_none(),
            "{}",
            captured.head
        );
        assert!(
            header(&captured.head, "x-user-id").is_none(),
            "{}",
            captured.head
        );
        assert!(
            header(&captured.head, "cookie").is_none(),
            "{}",
            captured.head
        );
    }

    #[test]
    fn content_disposition_filename_keeps_japanese_and_korean() {
        // 日本語.txt
        assert_eq!(
            content_disposition_filename(
                "attachment; filename*=UTF-8''%E6%97%A5%E6%9C%AC%E8%AA%9E.txt"
            ),
            Some("日本語.txt".into())
        );
        // 한글.txt
        assert_eq!(
            content_disposition_filename("attachment; filename*=UTF-8''%ED%95%9C%EA%B8%80.txt"),
            Some("한글.txt".into())
        );
        assert_eq!(
            content_disposition_filename("attachment; filename=\"日本語.txt\""),
            Some("日本語.txt".into())
        );
        assert_eq!(
            content_disposition_filename(
                "attachment; filename=\"fallback.txt\"; filename*=UTF-8''%E6%97%A5%E6%9C%AC%E8%AA%9E.txt"
            ),
            Some("日本語.txt".into())
        );
        assert_eq!(
            content_disposition_filename(
                "attachment; filename*=UTF-8''%E6%97%A5%E6%9C%AC%E8%AA%9E.txt; filename=\"fallback.txt\""
            ),
            Some("日本語.txt".into())
        );
        assert_eq!(
            content_disposition_filename("attachment; filename=\"foo;bar.txt\"; size=3"),
            Some("foo;bar.txt".into())
        );
        assert_eq!(
            content_disposition_filename("attachment; filename=\"say \\\"hi\\\".txt\""),
            Some("say \"hi\".txt".into())
        );
        // Unknown charset is not a name; the plain parameter still is.
        assert_eq!(
            content_disposition_filename(
                "attachment; filename=\"plain.txt\"; filename*=euc-jp''%A4%A2"
            ),
            Some("plain.txt".into())
        );
        // é in ISO-8859-1 is the single byte 0xE9.
        assert_eq!(
            content_disposition_filename("attachment; filename*=iso-8859-1''caf%E9.txt"),
            Some("caf\u{00e9}.txt".into())
        );
        assert_eq!(content_disposition_filename(""), None);
        assert_eq!(content_disposition_filename("attachment"), None);
        assert_eq!(content_disposition_filename("filename*=nope"), None);
        assert_eq!(content_disposition_filename(";;;"), None);
        assert_eq!(content_disposition_filename("filename=\"\""), None);
        assert_eq!(
            content_disposition_filename("attachment; filename*=UTF-8''"),
            None
        );
    }

    #[test]
    fn a_same_origin_redirect_drops_the_session_off_host() {
        let (other, other_rx) = spawn_server(response("200 OK", "text/plain", b"there"));
        let (origin, origin_rx) = spawn_server(redirect_to(&format!("{other}/landed")));
        let fetched = fetch_file(
            &no_redirect_client(),
            &auth_for(&origin),
            "/file-upload/id/a.png",
        )
        .unwrap();
        assert!(
            fetched.content_type.starts_with("text/plain"),
            "{}",
            fetched.content_type
        );
        assert_eq!(fetched.bytes, b"there");
        let first = origin_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(header(&first.head, "x-auth-token"), Some("tok"));
        assert_eq!(header(&first.head, "x-user-id"), Some("uid"));
        let cookie = header(&first.head, "cookie").unwrap();
        assert!(cookie.contains("rc_uid=uid"), "{cookie}");
        assert!(cookie.contains("rc_token=tok"), "{cookie}");
        let second = other_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        let line = second.head.lines().next().unwrap().to_ascii_lowercase();
        assert!(line.contains("get /landed "), "{}", second.head);
        assert!(
            header(&second.head, "x-auth-token").is_none(),
            "{}",
            second.head
        );
        assert!(
            header(&second.head, "x-user-id").is_none(),
            "{}",
            second.head
        );
        assert!(header(&second.head, "cookie").is_none(), "{}", second.head);
    }

    #[test]
    fn fetch_file_capped_rejects_a_body_past_the_cap() {
        let body = vec![1u8; 32];
        let (server, _rx) =
            spawn_server(response_stream("200 OK", "application/octet-stream", &body));
        let err =
            fetch_file_capped(&no_redirect_client(), &auth_for(&server), "/file", 8).unwrap_err();
        assert_eq!(err.to_string(), "download is too large");
    }

    #[test]
    fn fetch_file_capped_rejects_a_content_length_past_the_cap() {
        let body = vec![1u8; 32];
        let (server, _rx) = spawn_server(response("200 OK", "application/octet-stream", &body));
        let err =
            fetch_file_capped(&no_redirect_client(), &auth_for(&server), "/file", 8).unwrap_err();
        assert_eq!(err.to_string(), "download is too large");
    }

    #[test]
    fn fetch_file_reads_content_disposition_filename() {
        let body = b"PNGDATA";
        let head = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Disposition: attachment; filename*=UTF-8''%E6%97%A5%E6%9C%AC%E8%AA%9E.png\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        );
        let mut reply = head.into_bytes();
        reply.extend_from_slice(body);
        let (server, _rx) = spawn_server(reply);
        let fetched = fetch_file(
            &no_redirect_client(),
            &auth_for(&server),
            "/file-upload/abc/x",
        )
        .unwrap();
        assert_eq!(fetched.filename.as_deref(), Some("日本語.png"));
        assert_eq!(fetched.bytes, b"PNGDATA");
    }

    #[test]
    fn the_collapse_chevron_starts_open_until_the_field_is_set() {
        assert!(!attachment_collapsed(&json!({"title": "notes"})));
        assert!(!attachment_collapsed(&json!({"collapsed": null})));
        assert!(!attachment_collapsed(&json!({"collapsed": false})));
        assert!(attachment_collapsed(&json!({"collapsed": true})));
    }

    #[test]
    fn the_collapse_switch_flips_the_local_attachment_and_the_url() {
        let mut message = json!({
            "attachments": [{
                "title": "notes.txt",
                "type": "file",
                "title_link": "/file-upload/id/notes.txt"
            }],
            "urls": [{ "url": "https://example.com/notes" }]
        });
        // `data-collapsed` is false while the field is unset.
        assert!(apply_collapse_switch(&mut message, 0, false));
        assert_eq!(message["attachments"][0]["collapsed"], json!(true));
        assert_eq!(message["urls"][0]["collapsed"], json!(true));
        assert!(apply_collapse_switch(&mut message, 0, true));
        assert_eq!(message["attachments"][0]["collapsed"], json!(false));
        assert_eq!(message["urls"][0]["collapsed"], json!(false));

        let mut files_only = json!({
            "attachments": [{ "title": "a" }]
        });
        assert!(apply_collapse_switch(&mut files_only, 0, false));
        assert!(files_only.get("urls").is_none());
        assert!(!apply_collapse_switch(&mut files_only, 3, false));
        assert_eq!(files_only["attachments"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn a_local_collapse_survives_the_same_attachment_on_the_stream() {
        let previous = json!({
            "attachments": [
                { "title_link": "/file-upload/id/a.pdf", "collapsed": false },
                { "title": "kept", "text": "body", "collapsed": true }
            ]
        });
        let mut next = json!({
            "attachments": [
                { "title_link": "/file-upload/id/a.pdf", "collapsed": true },
                { "title": "kept", "text": "body" },
                { "title_link": "/file-upload/id/b.pdf" }
            ]
        });
        keep_local_attachment_state(&previous, &mut next);
        assert_eq!(next["attachments"][0]["collapsed"], json!(false));
        assert_eq!(next["attachments"][1]["collapsed"], json!(true));
        assert!(next["attachments"][2].get("collapsed").is_none());

        let mut replaced = json!({
            "attachments": [{ "title_link": "/file-upload/id/other.pdf", "collapsed": true }]
        });
        keep_local_attachment_state(&previous, &mut replaced);
        assert_eq!(replaced["attachments"][0]["collapsed"], json!(true));
    }

    fn letter_pdf() -> Vec<u8> {
        let stream = b"BT /F1 24 Tf 72 720 Td (Hello) Tj ET\n";
        let objects: Vec<&[u8]> = vec![
            b"<< /Type /Catalog /Pages 2 0 R >>",
            b"<< /Type /Pages /Count 1 /Kids [3 0 R] >>",
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>",
        ];
        let mut fourth = format!("<< /Length {} >>\nstream\n", stream.len()).into_bytes();
        fourth.extend_from_slice(stream);
        fourth.extend_from_slice(b"endstream");
        let fifth = b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_vec();
        let bodies = [
            objects[0].to_vec(),
            objects[1].to_vec(),
            objects[2].to_vec(),
            fourth,
            fifth,
        ];
        let mut out = b"%PDF-1.4\n".to_vec();
        let mut offsets = vec![0usize];
        for (index, body) in bodies.iter().enumerate() {
            offsets.push(out.len());
            out.extend_from_slice(format!("{} 0 obj\n", index + 1).as_bytes());
            out.extend_from_slice(body);
            out.extend_from_slice(b"\nendobj\n");
        }
        let xref = out.len();
        out.extend_from_slice(format!("xref\n0 {}\n", bodies.len() + 1).as_bytes());
        out.extend_from_slice(b"0000000000 65535 f \n");
        for offset in offsets.iter().skip(1) {
            out.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
        }
        out.extend_from_slice(
            format!(
                "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
                bodies.len() + 1
            )
            .as_bytes(),
        );
        out
    }

    #[test]
    fn a_pdf_attachment_shows_page_one_unless_it_is_collapsed() {
        let message = json!({
            "file": { "_id": "id", "type": "application/pdf" },
            "attachments": [{
                "type": "file",
                "title": "a.pdf",
                "title_link": "/file-upload/id/a.pdf"
            }]
        });
        assert_eq!(
            pdf_canvas_link(&message, &message["attachments"][0]),
            Some("/file-upload/id/a.pdf")
        );
        let mut collapsed = message.clone();
        collapsed["attachments"][0]["collapsed"] = json!(true);
        assert!(pdf_canvas_link(&collapsed, &collapsed["attachments"][0]).is_none());
        let mut explicit = message.clone();
        explicit["attachments"][0]["collapsed"] = json!(false);
        assert!(pdf_canvas_link(&explicit, &explicit["attachments"][0]).is_some());

        let mut image = message.clone();
        image["file"]["type"] = json!("image/png");
        assert!(pdf_canvas_link(&image, &image["attachments"][0]).is_none());
        let mut upper = message.clone();
        upper["attachments"][0]["title_link"] = json!("/file-upload/id/a.PDF");
        assert!(pdf_canvas_link(&upper, &upper["attachments"][0]).is_none());
        let mut quote = message.clone();
        quote["attachments"][0]["type"] = json!("quote");
        assert!(pdf_canvas_link(&quote, &quote["attachments"][0]).is_none());
        let no_file = json!({
            "attachments": [{
                "type": "file",
                "title_link": "/file-upload/id/a.pdf"
            }]
        });
        assert!(pdf_canvas_link(&no_file, &no_file["attachments"][0]).is_none());
        assert_eq!(PDF_CANVAS_SCALE, 0.5);
        assert_eq!(PDF_CANVAS_DPI, 36);
    }

    #[test]
    fn page_one_is_rendered_at_pdfjs_half_scale() {
        let png = render_pdf_first_page(&letter_pdf()).expect("page 1");
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
        let width = u32::from_be_bytes(png[16..20].try_into().unwrap());
        let height = u32::from_be_bytes(png[20..24].try_into().unwrap());
        // Letter is 612×792 pt. Scale 0.5 is 306×396 px.
        assert_eq!((width, height), (306, 396));
        assert!(render_pdf_first_page(b"not a pdf").is_err());
        assert!(render_pdf_first_page(&[]).is_err());
    }

    // `true` and `sleep` are the short-lived commands available on Unix.
    // This crate has no other process tests, so Windows is left out.
    #[cfg(unix)]
    #[test]
    fn wait_child_timeout_returns_status_or_none() {
        let mut quick = std::process::Command::new("true").spawn().unwrap();
        let status = wait_child_timeout(&mut quick, std::time::Duration::from_secs(2))
            .unwrap()
            .expect("true exits immediately");
        assert!(status.success());

        let mut slow = std::process::Command::new("sleep")
            .arg("30")
            .spawn()
            .unwrap();
        let timed = wait_child_timeout(&mut slow, std::time::Duration::from_millis(80)).unwrap();
        assert!(timed.is_none());
    }
}
