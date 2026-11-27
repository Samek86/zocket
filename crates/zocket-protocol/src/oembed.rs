//! Link previews from `message.urls`, as Rocket.Chat 0.74.3 draws them.
//!
//! `message.js` `hasOembed` shows the widget when `API_Embed` is on, the
//! message has `urls`, and the sender is not listed in `API_EmbedDisabledFor`.
//! `baseWidget.js` picks the template. `oembedUrlWidget` shows the site
//! (`parsedUrl.host`), title, description, and image. Collapse follows
//! `oembedUrlWidget.js`: an explicit `urls[i].collapsed` wins, otherwise
//! `collapseMediaByDefault`.
//!
//! `oembedFrameWidget` shows the provider, author, and title only when both
//! the label and its URL are set, then the description and the `oembedHtml`
//! iframe. `oembedVideoWidget` is the host link, the title, and
//! `<video controls class="inline-video">`. `oembedSandstormGrain` is the
//! grain button; the click is `Meteor.call('sandstormOffer', token, descriptor)`.
//!
//! The hide control is `room.js` `click .collapse-switch`. That handler
//! writes `urls.<index>.collapsed` on the client collection
//! (`ChatMessage` is `new Mongo.Collection(null)`). It is not a DDP method.
//! `click .image-to-download` likewise sets `urls.$.downloadImages` locally.

use std::io::Read;
use std::time::Duration;

use serde_json::{json, Value};

use crate::{Auth, Error};

/// Largest preview image kept. The widget is at most 200px tall.
pub const PREVIEW_IMAGE_CAP: usize = 512 * 1024;

/// Largest video file the inline player will fetch. The browser would stream;
/// this client plays a downloaded file.
pub const MEDIA_CAP: usize = 64 * 1024 * 1024;

/// `.rc-old .inline-video` max width.
pub const VIDEO_MAX_W: f32 = 480.0;
/// `.rc-old .inline-video` max height. Compact messages use 150.
pub const VIDEO_MAX_H: f32 = 270.0;
pub const VIDEO_COMPACT_H: f32 = 150.0;

/// Which `oembedBaseWidget` template 0.74.3 would pick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreviewKind {
    /// `oembedUrlWidget`.
    Link,
    /// `headers.contentType` matches `image/*`.
    Image,
    /// `headers.contentType` matches `audio/*`. Drawn as `<audio controls>`.
    Audio,
    /// `oembedVideoWidget`. `headers.contentType` or `twitterPlayerStreamContentType` is `video/*`.
    Video,
    /// `oembedFrameWidget`. `meta.oembedHtml` is set. The HTML itself is not rendered.
    Frame,
    /// `oembedSandstormGrain`. The button calls `sandstormOffer`.
    Sandstorm,
}

/// One `message.urls` entry that `hasOembed` would hand to a widget.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preview {
    pub index: usize,
    pub kind: PreviewKind,
    pub url: String,
    pub site: String,
    pub title: String,
    pub description: String,
    /// Absolute image URL. Empty when the widget has no image.
    pub image: String,
    /// Display height cap: 200 for a direct image or `ogImageUserGenerated`, else 60.
    pub image_cap: u32,
    /// Resolved collapse (`urls[i].collapsed` or the preference).
    pub collapsed: bool,
    /// `oembedImageWidget` `loadImage` is false (`autoImageLoad` off, no `downloadImages`).
    pub click_to_load: bool,
    /// `<video><source src>`. `twitterPlayerStream`, otherwise the page url.
    pub player: String,
    /// `<source type>`. Stream content type, otherwise `headers.contentType`.
    pub mime: String,
    /// First http(s) `<iframe src>` in `oembedHtml`. The markup is not kept.
    pub frame_src: String,
    /// Iframe `width` / `height` attributes. `0` is the HTML default, 300×150.
    pub frame_w: u32,
    pub frame_h: u32,
    /// Frame provider link, or the video host link. Empty when the template's pair is incomplete.
    pub site_href: String,
    /// Frame author line. Empty unless both `oembedAuthorName` and `oembedAuthorUrl` are set.
    pub author: String,
    pub author_href: String,
    /// Frame title link (`oembedUrl`). Empty unless both the title and that URL are set.
    pub title_href: String,
    /// `sandstormOffer` arguments. Empty unless this row is a grain.
    pub offer_token: String,
    pub offer_descriptor: String,
}

/// Settings and the one preference the widgets read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmbedPolicy {
    pub api_embed: bool,
    pub disabled_for: String,
    pub collapse_media: bool,
    pub auto_image_load: bool,
    /// `Meteor.Device.isPhone()`. This desktop client is never a phone.
    pub phone: bool,
    /// `saveMobileBandwidth`. The image widget reads it only on a phone.
    pub save_mobile: bool,
}

/// `API_Embed` defaults to true in `settings.js`. A missing value stays on.
pub fn embed_enabled(value: Option<&Value>) -> bool {
    match value {
        None => true,
        Some(Value::Bool(on)) => *on,
        Some(Value::String(text)) => text != "false" && text != "0",
        Some(Value::Number(number)) => number.as_i64() != Some(0),
        _ => true,
    }
}

/// The X is offered to the message author when editing is allowed, and to
/// anyone with `edit-message`. Collapse itself is local, so the time limit
/// on edits does not apply.
pub fn can_hide_preview(own: bool, allow_edit: bool, can_edit: bool) -> bool {
    can_edit || (allow_edit && own)
}

/// `ChatMessage.update({ _id }, { $set: { 'urls.<index>.collapsed': !shown } })`.
/// `shown` is the boolean the template put on `data-collapsed`.
pub fn collapse_update(message_id: &str, index: usize, shown_collapsed: bool) -> Value {
    let key = format!("urls.{index}.collapsed");
    json!({
        "q": { "_id": message_id },
        "u": { "$set": { key: !shown_collapsed } }
    })
}

/// `ChatMessage.update({ _id, 'urls.url': url }, { $set: { 'urls.$.downloadImages': true } })`.
pub fn download_images_update(message_id: &str, url: &str) -> Value {
    json!({
        "q": { "_id": message_id, "urls.url": url },
        "u": { "$set": { "urls.$.downloadImages": true } }
    })
}

/// Write the collapse flag the minimongo update would write.
pub fn apply_collapse(message: &mut Value, index: usize, shown_collapsed: bool) -> bool {
    let Some(item) = message.pointer_mut(&format!("/urls/{index}")) else {
        return false;
    };
    let Some(obj) = item.as_object_mut() else {
        return false;
    };
    obj.insert("collapsed".into(), Value::Bool(!shown_collapsed));
    true
}

/// Set `downloadImages` on the first `urls` entry with this url, matching `$`.
pub fn apply_download_images(message: &mut Value, url: &str) -> bool {
    let Some(urls) = message
        .get_mut("urls")
        .and_then(|value| value.as_array_mut())
    else {
        return false;
    };
    for item in urls {
        if item.get("url").and_then(|value| value.as_str()) != Some(url) {
            continue;
        }
        let Some(obj) = item.as_object_mut() else {
            return false;
        };
        obj.insert("downloadImages".into(), Value::Bool(true));
        return true;
    }
    false
}

/// Keep a local collapse or click-to-load flag when a stream copy of the same
/// url arrives without one. The server never stores those fields.
pub fn keep_local_url_state(previous: &Value, next: &mut Value) {
    let Some(prev) = previous.get("urls").and_then(|value| value.as_array()) else {
        return;
    };
    let Some(urls) = next.get_mut("urls").and_then(|value| value.as_array_mut()) else {
        return;
    };
    for (index, item) in urls.iter_mut().enumerate() {
        let Some(old) = prev.get(index) else {
            continue;
        };
        if old.get("url") != item.get("url") {
            continue;
        }
        let Some(obj) = item.as_object_mut() else {
            continue;
        };
        if !obj.contains_key("collapsed") {
            if let Some(flag) = old.get("collapsed") {
                obj.insert("collapsed".into(), flag.clone());
            }
        }
        if !obj.contains_key("downloadImages") {
            if let Some(flag) = old.get("downloadImages") {
                obj.insert("downloadImages".into(), flag.clone());
            }
        }
    }
}

/// Widgets `hasOembed` would render, in `urls` order.
pub fn message_previews(message: &Value, policy: &EmbedPolicy) -> Vec<Preview> {
    if !policy.api_embed {
        return Vec::new();
    }
    let username = message
        .pointer("/u/username")
        .and_then(|value| value.as_str());
    if sender_blocked(&policy.disabled_for, username) {
        return Vec::new();
    }
    let Some(urls) = message.get("urls").and_then(|value| value.as_array()) else {
        return Vec::new();
    };
    if urls.is_empty() {
        return Vec::new();
    }
    urls.iter()
        .enumerate()
        .filter_map(|(index, item)| preview_from(item, index, policy))
        .collect()
}

/// Fit a preview image inside the widget cap and the message column.
/// A zero source size is the reserved box used before the bitmap arrives.
pub fn image_box(pixel_w: u32, pixel_h: u32, cap: u32, max_w: f32) -> (f32, f32) {
    let cap = (cap.max(1)) as f32;
    let max_w = max_w.max(1.0);
    if pixel_w == 0 || pixel_h == 0 {
        let side = cap.min(max_w);
        return (side, cap);
    }
    let mut width = pixel_w as f32;
    let mut height = pixel_h as f32;
    if height > cap {
        width *= cap / height;
        height = cap;
    }
    if width > max_w {
        height *= max_w / width;
        width = max_w;
    }
    (width, height)
}

/// True when the image host is the Rocket.Chat origin, so the request can
/// carry the same cookies the web client's `<img>` would.
pub fn preview_uses_session_auth(server: &str, image: &str) -> bool {
    let Ok(server) = url::Url::parse(server) else {
        return false;
    };
    let Ok(image) = url::Url::parse(image) else {
        return false;
    };
    server.scheme() == image.scheme()
        && server.host_str() == image.host_str()
        && server.port_or_known_default() == image.port_or_known_default()
}

/// GET a preview image. External hosts get no session headers. The read stops
/// at [`PREVIEW_IMAGE_CAP`].
pub fn fetch_preview_image(
    http: &reqwest::blocking::Client,
    auth: &Auth,
    image: &str,
) -> Result<Vec<u8>, Error> {
    if !(image.starts_with("https://") || image.starts_with("http://")) {
        return Err(Error::Message("preview image must be http(s)".into()));
    }
    let mut request = http.get(image);
    if preview_uses_session_auth(&auth.server, image) {
        request = request
            .header("X-Auth-Token", &auth.token)
            .header("X-User-Id", &auth.user_id)
            .header(
                reqwest::header::COOKIE,
                format!("rc_uid={}; rc_token={}", auth.user_id, auth.token),
            );
    }
    let response = request
        .timeout(Duration::from_secs(10))
        .send()
        .map_err(|err| Error::Message(err.to_string()))?;
    let status = response.status();
    if !status.is_success() {
        return Err(Error::Message(format!("HTTP {status}")));
    }
    let mut buf = Vec::new();
    response
        .take((PREVIEW_IMAGE_CAP as u64) + 1)
        .read_to_end(&mut buf)
        .map_err(|err| Error::Message(err.to_string()))?;
    if buf.len() > PREVIEW_IMAGE_CAP {
        return Err(Error::Message("preview image is too large".into()));
    }
    Ok(buf)
}

/// GET the bytes `<video>` or `<audio>` would load.
///
/// A relative `/file-upload` path is the Rocket.Chat origin and keeps the
/// session cookies. Any other host is fetched with no session headers, the
/// same rule as a preview image. The read stops at [`MEDIA_CAP`].
pub fn fetch_media(
    http: &reqwest::blocking::Client,
    auth: &Auth,
    url: &str,
) -> Result<Vec<u8>, Error> {
    let absolute = if url.starts_with("https://") || url.starts_with("http://") {
        url.to_string()
    } else if url.starts_with('/') {
        format!("{}{url}", auth.server)
    } else {
        return Err(Error::Message("media url must be http(s)".into()));
    };
    let mut request = http.get(&absolute);
    if preview_uses_session_auth(&auth.server, &absolute) {
        request = request
            .header("X-Auth-Token", &auth.token)
            .header("X-User-Id", &auth.user_id)
            .header(
                reqwest::header::COOKIE,
                format!("rc_uid={}; rc_token={}", auth.user_id, auth.token),
            );
    }
    let response = request
        .timeout(Duration::from_secs(30))
        .send()
        .map_err(|err| Error::Message(err.to_string()))?;
    let status = response.status();
    if !status.is_success() {
        return Err(Error::Message(format!("HTTP {status}")));
    }
    let mut buf = Vec::new();
    response
        .take((MEDIA_CAP as u64) + 1)
        .read_to_end(&mut buf)
        .map_err(|err| Error::Message(err.to_string()))?;
    if buf.len() > MEDIA_CAP {
        return Err(Error::Message("the video is too large to play".into()));
    }
    Ok(buf)
}

/// Cache key for the first frame of a video url. It is not an image URL.
pub fn poster_key(url: &str) -> String {
    format!("poster:{url}")
}

/// `Meteor.call('sandstormOffer', token, descriptor)` from `sandstormOembed`.
pub fn sandstorm_offer_params(token: &str, descriptor: &str) -> Value {
    json!([token, descriptor])
}

/// `<video><source>` when `baseWidget` would pick `oembedVideoWidget`.
pub fn video_player(item: &Value) -> Option<(String, String)> {
    let meta = item.get("meta");
    if widget_kind(item, meta) != PreviewKind::Video {
        return None;
    }
    let (player, mime) = player_source(item, meta);
    if player.is_empty() {
        None
    } else {
        Some((player, mime))
    }
}

/// Fit `.inline-video` inside the message column.
///
/// Width is 100% up to 480px. Height follows the picture and stops at 270px,
/// or 150px in a compact message. No picture yet uses a 16:9 frame.
pub fn video_box(pixel_w: u32, pixel_h: u32, column: f32, compact: bool) -> (f32, f32) {
    let max_h = if compact {
        VIDEO_COMPACT_H
    } else {
        VIDEO_MAX_H
    };
    let max_w = column.clamp(1.0, VIDEO_MAX_W);
    if pixel_w == 0 || pixel_h == 0 {
        let height = (max_w * 9.0 / 16.0).min(max_h);
        let width = (height * 16.0 / 9.0).min(max_w);
        return (width, height);
    }
    let mut width = pixel_w as f32;
    let mut height = pixel_h as f32;
    if width > max_w {
        height *= max_w / width;
        width = max_w;
    }
    if height > max_h {
        width *= max_h / height;
        height = max_h;
    }
    (width, height)
}

/// The iframe box. Compact messages force `266×150`. Otherwise the tag's
/// width and height are used, and a missing attribute is the HTML default
/// of 300×150. A box wider than the column scales down.
pub fn frame_box(attr_w: u32, attr_h: u32, column: f32, compact: bool) -> (f32, f32) {
    let column = column.max(1.0);
    if compact {
        let width = 266.0_f32.min(column);
        let height = if width < 266.0 {
            150.0 * width / 266.0
        } else {
            150.0
        };
        return (width, height);
    }
    let width = if attr_w == 0 { 300.0 } else { attr_w as f32 };
    let height = if attr_h == 0 { 150.0 } else { attr_h as f32 };
    if width <= column {
        (width, height)
    } else {
        let scale = column / width;
        (column, height * scale)
    }
}

/// `blockquote.sandstorm-grain img` is 50px wide and keeps its aspect.
pub fn grain_icon_box(pixel_w: u32, pixel_h: u32) -> (f32, f32) {
    if pixel_w == 0 || pixel_h == 0 {
        return (50.0, 50.0);
    }
    let height = 50.0 * pixel_h as f32 / pixel_w as f32;
    (50.0, height.max(1.0))
}

fn sender_blocked(list: &str, username: Option<&str>) -> bool {
    // `(list || '').split(',').map(trim).includes(username)`.
    // A missing username is `undefined`, and `includes(undefined)` is false.
    let Some(username) = username else {
        return false;
    };
    list.split(',').map(str::trim).any(|name| name == username)
}

fn preview_from(item: &Value, index: usize, policy: &EmbedPolicy) -> Option<Preview> {
    let url = item
        .get("url")
        .and_then(|value| value.as_str())
        .unwrap_or("");
    if url.is_empty() {
        return None;
    }
    let (protocol, host) = page_parts(item);
    let meta = item.get("meta");
    let kind = widget_kind(item, meta);
    // Video and frame templates are `{{#if parsedUrl}}`. An empty object is
    // truthy. The URL card does not check this. Image and audio keep the
    // host fallback `page_parts` already applies.
    if matches!(kind, PreviewKind::Video | PreviewKind::Frame) && !js_truthy(item.get("parsedUrl"))
    {
        return None;
    }
    let collapsed = kind != PreviewKind::Sandstorm && shown_collapsed(item, policy.collapse_media);
    let click_to_load = kind == PreviewKind::Image && !load_image(policy, item);
    let drawn = match kind {
        PreviewKind::Link => {
            let meta = meta?;
            let title = first_text(meta, &["ogTitle", "twitterTitle", "title", "pageTitle"]);
            let description = description_text(meta);
            if title.is_none() && description.is_none() {
                return None;
            }
            let tall = js_truthy(meta.get("ogImageUserGenerated"));
            let image = link_image(meta, &protocol, &host);
            let cap = if image.is_empty() {
                0
            } else if tall {
                200
            } else {
                60
            };
            Drawn {
                title: title.unwrap_or_default(),
                description: description.unwrap_or_default(),
                site: host,
                image,
                image_cap: cap,
                ..Drawn::empty()
            }
        }
        PreviewKind::Image => {
            if host.is_empty() && protocol.is_empty() {
                return None;
            }
            Drawn {
                site: host,
                image: url.to_string(),
                image_cap: 200,
                ..Drawn::empty()
            }
        }
        PreviewKind::Audio => {
            if host.is_empty() {
                return None;
            }
            let title = meta
                .and_then(|meta| {
                    first_text(meta, &["ogTitle", "twitterTitle", "title", "pageTitle"])
                })
                .unwrap_or_default();
            Drawn {
                title,
                site: host,
                ..Drawn::empty()
            }
        }
        PreviewKind::Video => {
            let title = meta
                .and_then(|meta| {
                    first_text(meta, &["ogTitle", "twitterTitle", "title", "pageTitle"])
                })
                .unwrap_or_default();
            let (player, mime) = player_source(item, meta);
            Drawn {
                title,
                site: host,
                player: player.clone(),
                mime,
                // The host `<a href>` is the `url` helper, which is the player source.
                site_href: player,
                ..Drawn::empty()
            }
        }
        PreviewKind::Frame => {
            let meta = meta?;
            let (site, site_href) = link_pair(meta, "oembedProviderName", "oembedProviderUrl");
            let (author, author_href) = link_pair(meta, "oembedAuthorName", "oembedAuthorUrl");
            let (title, title_href) = link_pair(meta, "oembedTitle", "oembedUrl");
            let description = first_text(meta, &["oembedDescription"]).unwrap_or_default();
            let (frame_src, frame_w, frame_h) = iframe_of(meta.get("oembedHtml"));
            Drawn {
                title,
                description,
                site,
                frame_src,
                frame_w,
                frame_h,
                site_href,
                author,
                author_href,
                title_href,
                ..Drawn::empty()
            }
        }
        PreviewKind::Sandstorm => {
            let grain = meta.and_then(|meta| meta.pointer("/sandstorm/grain"));
            let title = grain
                .and_then(|grain| grain.get("grainTitle"))
                .and_then(|value| value.as_str())
                .unwrap_or("")
                .to_string();
            let token = grain
                .and_then(|grain| grain.get("token"))
                .and_then(|value| value.as_str())
                .unwrap_or("")
                .to_string();
            let descriptor = grain
                .and_then(|grain| grain.get("descriptor"))
                .and_then(|value| value.as_str())
                .unwrap_or("")
                .to_string();
            let icon = grain
                .and_then(|grain| grain.get("appIconUrl"))
                .and_then(|value| value.as_str())
                .and_then(openable)
                .unwrap_or_default();
            let cap = if icon.is_empty() { 0 } else { 50 };
            Drawn {
                title,
                image: icon,
                image_cap: cap,
                offer_token: token,
                offer_descriptor: descriptor,
                ..Drawn::empty()
            }
        }
    };
    Some(Preview {
        index,
        kind,
        url: url.to_string(),
        site: drawn.site,
        title: drawn.title,
        description: drawn.description,
        image: drawn.image,
        image_cap: drawn.image_cap,
        collapsed,
        click_to_load,
        player: drawn.player,
        mime: drawn.mime,
        frame_src: drawn.frame_src,
        frame_w: drawn.frame_w,
        frame_h: drawn.frame_h,
        site_href: drawn.site_href,
        author: drawn.author,
        author_href: drawn.author_href,
        title_href: drawn.title_href,
        offer_token: drawn.offer_token,
        offer_descriptor: drawn.offer_descriptor,
    })
}

/// The strings a widget adds on top of an empty card.
struct Drawn {
    title: String,
    description: String,
    site: String,
    image: String,
    image_cap: u32,
    player: String,
    mime: String,
    frame_src: String,
    frame_w: u32,
    frame_h: u32,
    site_href: String,
    author: String,
    author_href: String,
    title_href: String,
    offer_token: String,
    offer_descriptor: String,
}

impl Drawn {
    fn empty() -> Self {
        Self {
            title: String::new(),
            description: String::new(),
            site: String::new(),
            image: String::new(),
            image_cap: 0,
            player: String::new(),
            mime: String::new(),
            frame_src: String::new(),
            frame_w: 0,
            frame_h: 0,
            site_href: String::new(),
            author: String::new(),
            author_href: String::new(),
            title_href: String::new(),
            offer_token: String::new(),
            offer_descriptor: String::new(),
        }
    }
}

fn widget_kind(item: &Value, meta: Option<&Value>) -> PreviewKind {
    let content = item
        .pointer("/headers/contentType")
        .and_then(|value| value.as_str())
        .unwrap_or("");
    if content.contains("image/") {
        return PreviewKind::Image;
    }
    if content.contains("audio/") {
        return PreviewKind::Audio;
    }
    let stream = meta
        .and_then(|meta| meta.get("twitterPlayerStreamContentType"))
        .and_then(|value| value.as_str())
        .unwrap_or("");
    if content.contains("video/") || stream.contains("video/") {
        return PreviewKind::Video;
    }
    if js_truthy(meta.and_then(|meta| meta.get("oembedHtml"))) {
        return PreviewKind::Frame;
    }
    // `if (this.meta && this.meta.sandstorm && this.meta.sandstorm.grain)`.
    // An empty object is truthy in JavaScript, unlike `js_truthy`.
    if grain_present(meta.and_then(|meta| meta.pointer("/sandstorm/grain"))) {
        return PreviewKind::Sandstorm;
    }
    PreviewKind::Link
}

fn shown_collapsed(item: &Value, collapse_default: bool) -> bool {
    match item.get("collapsed") {
        Some(Value::Bool(value)) => *value,
        _ => collapse_default,
    }
}

/// `oembedImageWidget` `loadImage`.
///
/// `autoImageLoad === false` hides the image only while `downloadImages == null`.
/// An explicit boolean, including `false`, still loads (`false == null` is false).
/// On a phone, `saveMobileBandwidth` does the same. Desktop never takes that branch.
fn load_image(policy: &EmbedPolicy, item: &Value) -> bool {
    let explicit = matches!(item.get("downloadImages"), Some(Value::Bool(_)));
    if !policy.auto_image_load && !explicit {
        return false;
    }
    if policy.phone && policy.save_mobile && !explicit {
        return false;
    }
    true
}

/// The row `room.slint` draws.
///
/// A collapsed image, audio clip, or URL card is `"collapsed"`. Video and
/// frame keep their kind so the host line stays while the player is hidden.
/// A grain has no collapse helper, so it is always `"grain"`.
pub fn row_kind(preview: &Preview) -> &'static str {
    match preview.kind {
        PreviewKind::Sandstorm => "grain",
        PreviewKind::Video => "video",
        PreviewKind::Frame => "frame",
        _ if preview.collapsed => "collapsed",
        PreviewKind::Image if preview.click_to_load => "click",
        PreviewKind::Image => "image",
        PreviewKind::Audio => "audio",
        PreviewKind::Link => "card",
    }
}

/// `oembedVideoWidget` `url` and `contentType` helpers.
fn player_source(item: &Value, meta: Option<&Value>) -> (String, String) {
    let stream = meta
        .and_then(|meta| text_field(meta, "twitterPlayerStream"))
        .unwrap_or("");
    let page = item
        .get("url")
        .and_then(|value| value.as_str())
        .unwrap_or("");
    let player = if stream.is_empty() { page } else { stream };
    let stream_type = meta
        .and_then(|meta| text_field(meta, "twitterPlayerStreamContentType"))
        .unwrap_or("");
    let header = item
        .pointer("/headers/contentType")
        .and_then(|value| value.as_str())
        .unwrap_or("");
    let mime = if stream_type.is_empty() {
        header
    } else {
        stream_type
    };
    (player.to_string(), mime.to_string())
}

fn text_field<'a>(meta: &'a Value, key: &str) -> Option<&'a str> {
    meta.get(key)
        .and_then(|value| value.as_str())
        .filter(|text| !text.is_empty())
}

/// Both the label and an http(s) URL, or neither. The frame template nests
/// `{{#if name}}{{#if url}}`.
fn link_pair(meta: &Value, label_key: &str, href_key: &str) -> (String, String) {
    let label = first_text(meta, &[label_key]).unwrap_or_default();
    let href = first_text(meta, &[href_key]).unwrap_or_default();
    match openable(&href) {
        Some(href) if !label.is_empty() => (label, href),
        _ => (String::new(), String::new()),
    }
}

fn iframe_of(html: Option<&Value>) -> (String, u32, u32) {
    html.and_then(|value| value.as_str())
        .and_then(parse_iframe)
        .unwrap_or((String::new(), 0, 0))
}

/// The first `<iframe>` whose `src` is http(s). Other markup is ignored.
fn parse_iframe(html: &str) -> Option<(String, u32, u32)> {
    let lower = html.to_ascii_lowercase();
    let mut from = 0;
    while let Some(rel) = lower[from..].find("<iframe") {
        let start = from + rel;
        let after = start + "<iframe".len();
        let boundary_ok = match html[after..].chars().next() {
            None => true,
            Some(ch) => ch.is_whitespace() || ch == '>',
        };
        if !boundary_ok {
            from = after;
            continue;
        }
        let Some(end) = html[after..].find('>') else {
            break;
        };
        let attrs = &html[after..after + end];
        if let Some(src) = attr_value(attrs, "src").and_then(|value| openable(&value)) {
            let width = attr_value(attrs, "width")
                .and_then(|value| parse_px(&value))
                .unwrap_or(0);
            let height = attr_value(attrs, "height")
                .and_then(|value| parse_px(&value))
                .unwrap_or(0);
            return Some((src, width, height));
        }
        from = after + end;
    }
    None
}

fn attr_value(attrs: &str, name: &str) -> Option<String> {
    let lower = attrs.to_ascii_lowercase();
    let needle = name.to_ascii_lowercase();
    let mut offset = 0;
    while let Some(pos) = lower[offset..].find(&needle) {
        let abs = offset + pos;
        let before_ok = abs == 0
            || attrs
                .as_bytes()
                .get(abs - 1)
                .is_some_and(|byte| byte.is_ascii_whitespace());
        let after = abs + needle.len();
        if before_ok {
            let rest = attrs[after..].trim_start();
            if let Some(value) = rest.strip_prefix('=') {
                return Some(read_attr_value(value.trim_start()));
            }
        }
        offset = abs + needle.len();
    }
    None
}

fn read_attr_value(value: &str) -> String {
    let mut chars = value.chars();
    match chars.next() {
        Some(quote) if quote == '"' || quote == '\'' => {
            let mut out = String::new();
            for ch in chars {
                if ch == quote {
                    break;
                }
                out.push(ch);
            }
            out
        }
        Some(ch) => {
            let mut out = String::from(ch);
            for next in chars {
                if next.is_whitespace() {
                    break;
                }
                out.push(next);
            }
            out
        }
        None => String::new(),
    }
}

fn parse_px(raw: &str) -> Option<u32> {
    let raw = raw.trim();
    if raw.is_empty() || raw.ends_with('%') {
        return None;
    }
    let raw = raw.trim_end_matches("px").trim();
    let digits: String = raw.chars().take_while(|ch| ch.is_ascii_digit()).collect();
    if digits.is_empty() {
        None
    } else {
        digits.parse().ok()
    }
}

/// An http(s) URL this client will open. `javascript:` and other schemes are dropped.
fn openable(raw: &str) -> Option<String> {
    let raw = underscore_unescape(raw.trim());
    let raw = raw.trim();
    if raw.chars().any(|ch| ch.is_whitespace() || ch.is_control()) {
        return None;
    }
    if raw.starts_with("https://") || raw.starts_with("http://") {
        return Some(raw.to_string());
    }
    raw.strip_prefix("//")
        .filter(|rest| !rest.is_empty())
        .map(|rest| format!("https://{rest}"))
}

fn page_parts(item: &Value) -> (String, String) {
    let parsed = item.get("parsedUrl");
    let protocol = parsed
        .and_then(|value| value.get("protocol"))
        .and_then(|value| value.as_str())
        .unwrap_or("");
    let host = parsed
        .and_then(|value| value.get("host"))
        .and_then(|value| value.as_str())
        .unwrap_or("");
    if !protocol.is_empty() || !host.is_empty() {
        return (protocol.to_string(), host.to_string());
    }
    let url = item
        .get("url")
        .and_then(|value| value.as_str())
        .unwrap_or("");
    let Ok(parsed) = url::Url::parse(url) else {
        return (String::new(), String::new());
    };
    let protocol = format!("{}:", parsed.scheme());
    let host = match (parsed.host_str(), parsed.port()) {
        (Some(host), Some(port)) => format!("{host}:{port}"),
        (Some(host), None) => host.to_string(),
        _ => String::new(),
    };
    (protocol, host)
}

fn link_image(meta: &Value, protocol: &str, host: &str) -> String {
    let raw = meta
        .get("ogImage")
        .and_then(|value| value.as_str())
        .map(|value| value.replace("&amp;", "&"))
        .filter(|value| !value.is_empty())
        .or_else(|| first_text(meta, &["twitterImage", "msapplicationTileImage"]));
    let Some(raw) = raw else {
        return String::new();
    };
    resolve_image(&raw, protocol, host)
}

fn resolve_image(raw: &str, protocol: &str, host: &str) -> String {
    if let Some(rest) = raw.strip_prefix("//") {
        let protocol = if protocol.is_empty() {
            "https:"
        } else {
            protocol
        };
        return format!("{protocol}//{rest}");
    }
    if raw.starts_with('/') && !host.is_empty() {
        let protocol = if protocol.is_empty() {
            "https:"
        } else {
            protocol
        };
        return format!("{protocol}//{host}{raw}");
    }
    raw.to_string()
}

fn first_text(meta: &Value, keys: &[&str]) -> Option<String> {
    for key in keys {
        if let Some(text) = meta.get(*key).and_then(|value| value.as_str()) {
            if !text.is_empty() {
                return Some(text.to_string());
            }
        }
    }
    None
}

fn description_text(meta: &Value) -> Option<String> {
    let raw = first_text(
        meta,
        &["ogDescription", "twitterDescription", "description"],
    )?;
    Some(underscore_unescape(&trim_description_marks(&raw)))
}

/// `description.replace(/(^[“\s]*)|([”\s]*$)/g, '')`.
fn trim_description_marks(text: &str) -> String {
    let start = text
        .trim_start_matches(|ch: char| ch.is_whitespace() || ch == '“')
        .trim_end_matches(|ch: char| ch.is_whitespace() || ch == '”');
    start.to_string()
}

/// Underscore `_.unescape`: `&amp; &lt; &gt; &quot; &#x27; &#x60;`.
fn underscore_unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('&') {
        out.push_str(&rest[..start]);
        let after = &rest[start..];
        let matched = [
            ("&amp;", '&'),
            ("&lt;", '<'),
            ("&gt;", '>'),
            ("&quot;", '"'),
            ("&#x27;", '\''),
            ("&#x60;", '`'),
        ]
        .into_iter()
        .find(|(entity, _)| after.starts_with(entity));
        if let Some((entity, ch)) = matched {
            out.push(ch);
            rest = &after[entity.len()..];
        } else {
            out.push('&');
            rest = &rest[start + 1..];
        }
    }
    out.push_str(rest);
    out
}

fn grain_present(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) | Some(Value::Bool(false)) => false,
        Some(Value::String(text)) => !text.is_empty(),
        Some(Value::Number(number)) => number.as_f64() != Some(0.0),
        Some(_) => true,
    }
}

fn js_truthy(value: Option<&Value>) -> bool {
    match value {
        Some(Value::Bool(on)) => *on,
        Some(Value::Number(number)) => number.as_f64() != Some(0.0),
        Some(Value::String(text)) => !text.is_empty(),
        Some(Value::Array(items)) => !items.is_empty(),
        Some(Value::Object(map)) => !map.is_empty(),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn policy() -> EmbedPolicy {
        EmbedPolicy {
            api_embed: true,
            disabled_for: String::new(),
            collapse_media: false,
            auto_image_load: true,
            phone: false,
            save_mobile: true,
        }
    }

    fn link_message() -> Value {
        json!({
            "_id": "m1",
            "u": { "_id": "u1", "username": "ada" },
            "urls": [{
                "url": "https://example.com/post",
                "parsedUrl": { "protocol": "https:", "host": "example.com" },
                "meta": {
                    "ogTitle": "A post",
                    "twitterTitle": "ignored",
                    "ogDescription": " “Hello &amp; welcome” ",
                    "ogImage": "https://cdn.example/a.png?a=1&amp;b=2",
                    "twitterImage": "https://cdn.example/fallback.png"
                }
            }]
        })
    }

    #[test]
    fn url_widget_uses_title_description_image_and_site() {
        let previews = message_previews(&link_message(), &policy());
        assert_eq!(previews.len(), 1);
        let preview = &previews[0];
        assert_eq!(preview.kind, PreviewKind::Link);
        assert_eq!(preview.site, "example.com");
        assert_eq!(preview.title, "A post");
        assert_eq!(preview.description, "Hello & welcome");
        assert_eq!(preview.image, "https://cdn.example/a.png?a=1&b=2");
        assert_eq!(preview.image_cap, 60);
        assert!(!preview.collapsed);
    }

    #[test]
    fn title_and_image_fall_through_and_user_generated_is_tall() {
        let message = json!({
            "u": { "username": "ada" },
            "urls": [{
                "url": "https://example.com/x",
                "parsedUrl": { "protocol": "https:", "host": "example.com" },
                "meta": {
                    "ogTitle": "",
                    "pageTitle": "Page",
                    "twitterImage": "//cdn.example/t.png",
                    "ogImageUserGenerated": true
                }
            }]
        });
        let preview = &message_previews(&message, &policy())[0];
        assert_eq!(preview.title, "Page");
        assert_eq!(preview.image, "https://cdn.example/t.png");
        assert_eq!(preview.image_cap, 200);
    }

    #[test]
    fn root_relative_image_uses_the_parsed_host() {
        let message = json!({
            "u": { "username": "ada" },
            "urls": [{
                "url": "https://example.com/x",
                "parsedUrl": { "protocol": "https:", "host": "example.com:8443" },
                "meta": { "ogTitle": "T", "msapplicationTileImage": "/tile.png" }
            }]
        });
        let preview = &message_previews(&message, &policy())[0];
        assert_eq!(preview.image, "https://example.com:8443/tile.png");
        assert_eq!(preview.site, "example.com:8443");
    }

    #[test]
    fn a_link_without_title_or_description_is_hidden() {
        let message = json!({
            "u": { "username": "ada" },
            "urls": [{ "url": "https://example.com", "meta": { "ogImage": "https://cdn.example/a.png" } }]
        });
        assert!(message_previews(&message, &policy()).is_empty());
    }

    #[test]
    fn api_embed_and_the_disabled_list_hide_every_url() {
        let mut off = policy();
        off.api_embed = false;
        assert!(message_previews(&link_message(), &off).is_empty());
        assert!(embed_enabled(None));
        assert!(!embed_enabled(Some(&json!(false))));
        assert!(embed_enabled(Some(&json!(true))));

        let mut named = policy();
        named.disabled_for = "beau, ada".into();
        assert!(message_previews(&link_message(), &named).is_empty());
        named.disabled_for = "beau, ada2".into();
        assert_eq!(message_previews(&link_message(), &named).len(), 1);

        let missing =
            json!({ "urls": [{ "url": "https://example.com", "meta": { "ogTitle": "T" } }] });
        assert_eq!(message_previews(&missing, &policy()).len(), 1);
        let blank = json!({
            "u": { "username": "" },
            "urls": [{ "url": "https://example.com", "meta": { "ogTitle": "T" } }]
        });
        assert!(message_previews(&blank, &policy()).is_empty());
    }

    #[test]
    fn collapse_preference_yields_to_an_explicit_flag() {
        let mut collapsed = policy();
        collapsed.collapse_media = true;
        assert!(message_previews(&link_message(), &collapsed)[0].collapsed);
        let mut open = link_message();
        open["urls"][0]["collapsed"] = json!(false);
        assert!(!message_previews(&open, &collapsed)[0].collapsed);
        open["urls"][0]["collapsed"] = json!(true);
        collapsed.collapse_media = false;
        assert!(message_previews(&open, &collapsed)[0].collapsed);
    }

    #[test]
    fn hide_and_click_to_load_match_the_local_minimongo_updates() {
        let hide = collapse_update("m1", 0, false);
        assert_eq!(
            hide,
            json!({
                "q": { "_id": "m1" },
                "u": { "$set": { "urls.0.collapsed": true } }
            })
        );
        assert!(hide.get("msg").is_none());
        assert!(hide.get("method").is_none());
        let expand = collapse_update("m1", 2, true);
        assert_eq!(expand["u"]["$set"]["urls.2.collapsed"], json!(false));

        let load = download_images_update("m1", "https://example.com/a.png");
        assert_eq!(
            load,
            json!({
                "q": { "_id": "m1", "urls.url": "https://example.com/a.png" },
                "u": { "$set": { "urls.$.downloadImages": true } }
            })
        );

        let mut message = link_message();
        assert!(apply_collapse(&mut message, 0, false));
        assert_eq!(message.pointer("/urls/0/collapsed"), Some(&json!(true)));
        assert!(apply_download_images(
            &mut message,
            "https://example.com/post"
        ));
        assert_eq!(
            message.pointer("/urls/0/downloadImages"),
            Some(&json!(true))
        );
        assert!(!apply_collapse(&mut message, 4, true));
    }

    #[test]
    fn stream_copies_keep_a_local_collapse_on_the_same_url() {
        let mut previous = link_message();
        previous["urls"][0]["collapsed"] = json!(true);
        let mut next = link_message();
        keep_local_url_state(&previous, &mut next);
        assert_eq!(next.pointer("/urls/0/collapsed"), Some(&json!(true)));

        next["urls"][0]["url"] = json!("https://example.com/other");
        next["urls"][0].as_object_mut().unwrap().remove("collapsed");
        keep_local_url_state(&previous, &mut next);
        assert!(next.pointer("/urls/0/collapsed").is_none());
    }

    #[test]
    fn image_content_type_is_the_image_widget_and_respects_auto_load() {
        let message = json!({
            "u": { "username": "ada" },
            "urls": [{
                "url": "https://example.com/pic.png",
                "parsedUrl": { "protocol": "https:", "host": "example.com" },
                "headers": { "contentType": "image/png" }
            }]
        });
        let mut lazy = policy();
        lazy.auto_image_load = false;
        let preview = &message_previews(&message, &lazy)[0];
        assert_eq!(preview.kind, PreviewKind::Image);
        assert!(preview.click_to_load);
        assert_eq!(preview.image, "https://example.com/pic.png");
        assert_eq!(preview.image_cap, 200);

        let mut forced = message.clone();
        forced["urls"][0]["downloadImages"] = json!(true);
        assert!(!message_previews(&forced, &lazy)[0].click_to_load);
        // `false == null` is false, so an explicit false still loads.
        forced["urls"][0]["downloadImages"] = json!(false);
        assert!(!message_previews(&forced, &lazy)[0].click_to_load);
    }

    #[test]
    fn save_mobile_bandwidth_hides_images_only_on_a_phone() {
        let message = json!({
            "u": { "username": "ada" },
            "urls": [{
                "url": "https://example.com/pic.png",
                "parsedUrl": { "host": "example.com", "protocol": "https:" },
                "headers": { "contentType": "image/png" }
            }]
        });
        let mut phone = policy();
        phone.phone = true;
        phone.save_mobile = true;
        let hidden = &message_previews(&message, &phone)[0];
        assert!(hidden.click_to_load);
        assert_eq!(row_kind(hidden), "click");

        phone.save_mobile = false;
        let shown = &message_previews(&message, &phone)[0];
        assert!(!shown.click_to_load);
        assert_eq!(row_kind(shown), "image");

        // Desktop ignores the preference even when it is on (the server default).
        let desktop = &message_previews(&message, &policy())[0];
        assert!(!desktop.click_to_load);
        assert_eq!(row_kind(desktop), "image");

        let mut clicked = message.clone();
        clicked["urls"][0]["downloadImages"] = json!(true);
        phone.save_mobile = true;
        assert!(!message_previews(&clicked, &phone)[0].click_to_load);
    }

    #[test]
    fn audio_is_the_player_row_and_a_collapsed_video_keeps_its_kind() {
        let audio = json!({
            "u": { "username": "ada" },
            "urls": [{
                "url": "https://cdn.example/note.mp3",
                "parsedUrl": { "host": "cdn.example", "protocol": "https:" },
                "headers": { "contentType": "audio/mpeg" }
            }]
        });
        let preview = &message_previews(&audio, &policy())[0];
        assert_eq!(preview.kind, PreviewKind::Audio);
        assert_eq!(preview.url, "https://cdn.example/note.mp3");
        assert_eq!(row_kind(preview), "audio");

        let mut collapsed = policy();
        collapsed.collapse_media = true;
        assert_eq!(
            row_kind(&message_previews(&audio, &collapsed)[0]),
            "collapsed"
        );

        let video = json!({
            "u": { "username": "ada" },
            "urls": [{
                "url": "https://cdn.example/clip.mp4",
                "parsedUrl": { "host": "cdn.example", "protocol": "https:" },
                "headers": { "contentType": "video/mp4" },
                "meta": { "ogTitle": "Clip" }
            }]
        });
        assert_eq!(row_kind(&message_previews(&video, &policy())[0]), "video");
    }

    #[test]
    fn frame_widget_keeps_the_iframe_src_and_only_paired_links() {
        let frame = json!({
            "u": { "username": "ada" },
            "urls": [{
                "url": "https://www.youtube.com/watch?v=abc",
                "parsedUrl": { "host": "www.youtube.com", "protocol": "https:" },
                "meta": {
                    "oembedHtml": "<iframe width=\"355\" height=\"200\" src=\"https://www.youtube.com/embed/abc?rel=0&amp;start=1\" frameborder=\"0\"></iframe>",
                    "oembedTitle": "A talk",
                    "oembedUrl": "https://www.youtube.com/watch?v=abc",
                    "oembedDescription": "About the talk",
                    "oembedProviderName": "YouTube",
                    "oembedProviderUrl": "https://www.youtube.com/",
                    "oembedAuthorName": "Ada",
                    "ogTitle": "not this"
                }
            }]
        });
        let preview = &message_previews(&frame, &policy())[0];
        assert_eq!(preview.kind, PreviewKind::Frame);
        assert_eq!(row_kind(preview), "frame");
        assert_eq!(preview.site, "YouTube");
        assert_eq!(preview.site_href, "https://www.youtube.com/");
        assert_eq!(preview.title, "A talk");
        assert_eq!(preview.title_href, "https://www.youtube.com/watch?v=abc");
        // Author name without `oembedAuthorUrl` is not a link.
        assert!(preview.author.is_empty());
        assert_eq!(preview.description, "About the talk");
        assert_eq!(
            preview.frame_src,
            "https://www.youtube.com/embed/abc?rel=0&start=1"
        );
        assert_eq!((preview.frame_w, preview.frame_h), (355, 200));
        assert!(!preview.description.contains("iframe"));
        assert!(!preview.title.contains('<'));
        assert!(preview.player.is_empty());

        let bare = json!({
            "u": { "username": "ada" },
            "urls": [{
                "url": "https://www.youtube.com/watch?v=abc",
                "parsedUrl": { "host": "www.youtube.com" },
                "meta": {
                    "oembedHtml": "<iframe src='https://player.example/embed/1'></iframe>",
                    "oembedTitle": "No url",
                    "oembedProviderName": "YouTube"
                }
            }]
        });
        let preview = &message_previews(&bare, &policy())[0];
        assert!(preview.site.is_empty());
        assert!(preview.title.is_empty());
        assert_eq!(preview.frame_src, "https://player.example/embed/1");
        assert_eq!((preview.frame_w, preview.frame_h), (0, 0));
        assert_eq!(frame_box(0, 0, 400.0, false), (300.0, 150.0));
        assert_eq!(frame_box(355, 200, 800.0, true), (266.0, 150.0));
        assert_eq!(frame_box(355, 200, 800.0, false), (355.0, 200.0));
    }

    #[test]
    fn a_script_src_is_not_an_iframe_and_parsed_url_is_required() {
        let script = json!({
            "u": { "username": "ada" },
            "urls": [{
                "url": "https://example.com/x",
                "parsedUrl": { "host": "example.com" },
                "meta": {
                    "oembedHtml": "<iframe src=\"javascript:alert(1)\"></iframe><iframe src=\"data:text/html,hi\"></iframe>",
                    "oembedDescription": "text only"
                }
            }]
        });
        let preview = &message_previews(&script, &policy())[0];
        assert_eq!(preview.kind, PreviewKind::Frame);
        assert!(preview.frame_src.is_empty());
        assert_eq!(preview.description, "text only");

        let missing = json!({
            "u": { "username": "ada" },
            "urls": [{
                "url": "https://cdn.example/clip.mp4",
                "headers": { "contentType": "video/mp4" },
                "meta": { "ogTitle": "Clip", "oembedHtml": "<iframe src=\"https://example.com/e\"></iframe>" }
            }]
        });
        assert!(message_previews(&missing, &policy()).is_empty());
    }

    #[test]
    fn sandstorm_grain_carries_the_offer_arguments_and_ignores_collapse() {
        let grain = json!({
            "u": { "username": "ada" },
            "urls": [{
                "url": "https://grain.example/notes",
                "meta": {
                    "sandstorm": {
                        "grain": {
                            "grainTitle": "Notes",
                            "token": "grain-token",
                            "descriptor": "desc-1",
                            "appIconUrl": "https://grain.example/icon.png"
                        }
                    }
                }
            }]
        });
        let mut collapsed = policy();
        collapsed.collapse_media = true;
        let preview = &message_previews(&grain, &collapsed)[0];
        assert_eq!(preview.kind, PreviewKind::Sandstorm);
        assert_eq!(row_kind(preview), "grain");
        assert!(!preview.collapsed);
        assert_eq!(preview.title, "Notes");
        assert_eq!(preview.offer_token, "grain-token");
        assert_eq!(preview.offer_descriptor, "desc-1");
        assert_eq!(preview.image, "https://grain.example/icon.png");
        assert_eq!(preview.image_cap, 50);
        assert!(!preview.title.contains("grain-token"));
        assert!(preview.description.is_empty());
        assert_eq!(
            sandstorm_offer_params(&preview.offer_token, &preview.offer_descriptor),
            json!(["grain-token", "desc-1"])
        );
        let call = crate::ddp::method_call(
            "1",
            "sandstormOffer",
            sandstorm_offer_params("grain-token", "desc-1"),
        );
        assert_eq!(call["method"], "sandstormOffer");
        assert_eq!(call["params"], json!(["grain-token", "desc-1"]));
        assert_eq!(grain_icon_box(100, 40), (50.0, 20.0));
        assert_eq!(grain_icon_box(0, 0), (50.0, 50.0));
    }

    #[test]
    fn video_content_type_uses_the_player_source() {
        let message = json!({
            "u": { "username": "ada" },
            "urls": [{
                "url": "https://cdn.example/clip.mp4",
                "parsedUrl": { "host": "cdn.example", "protocol": "https:" },
                "headers": { "contentType": "video/mp4" },
                "meta": { "ogTitle": "Clip", "ogDescription": "A clip" }
            }]
        });
        let preview = &message_previews(&message, &policy())[0];
        assert_eq!(preview.kind, PreviewKind::Video);
        assert_eq!(row_kind(preview), "video");
        assert_eq!(preview.site, "cdn.example");
        assert_eq!(preview.title, "Clip");
        assert_eq!(preview.player, "https://cdn.example/clip.mp4");
        assert_eq!(preview.site_href, preview.player);
        assert_eq!(preview.mime, "video/mp4");
        assert!(preview.image.is_empty());
        assert!(preview.description.is_empty());
        assert!(preview.title_href.is_empty());
        let (width, height) = video_box(0, 0, 600.0, false);
        assert!((width - 480.0).abs() < 0.01);
        assert!((height - 270.0).abs() < 0.01);
        let (width, height) = video_box(0, 0, 600.0, true);
        assert!((height - 150.0).abs() < 0.01);
        assert!((width - 150.0 * 16.0 / 9.0).abs() < 0.01);

        let stream = json!({
            "u": { "username": "ada" },
            "urls": [{
                "url": "https://twitter.example/status/1",
                "parsedUrl": { "host": "twitter.example", "protocol": "https:" },
                "headers": { "contentType": "text/html" },
                "meta": {
                    "ogTitle": "A clip",
                    "twitterPlayerStream": "https://cdn.example/stream.mp4",
                    "twitterPlayerStreamContentType": "video/mp4",
                    "oembedHtml": "<iframe src=\"https://example.com/embed\"></iframe>"
                }
            }]
        });
        let preview = &message_previews(&stream, &policy())[0];
        assert_eq!(preview.kind, PreviewKind::Video);
        assert_eq!(preview.player, "https://cdn.example/stream.mp4");
        assert_eq!(preview.mime, "video/mp4");
        assert_eq!(preview.site, "twitter.example");
        assert_eq!(
            video_player(&stream["urls"][0]),
            Some(("https://cdn.example/stream.mp4".into(), "video/mp4".into()))
        );
        assert_eq!(
            poster_key(&preview.player),
            "poster:https://cdn.example/stream.mp4"
        );

        let mut collapsed = policy();
        collapsed.collapse_media = true;
        let hidden = &message_previews(&message, &collapsed)[0];
        assert!(hidden.collapsed);
        assert_eq!(row_kind(hidden), "video");
        let mut open = message.clone();
        open["urls"][0]["collapsed"] = json!(false);
        assert!(!message_previews(&open, &collapsed)[0].collapsed);
    }

    #[test]
    fn hide_is_for_the_author_or_someone_who_may_edit() {
        assert!(can_hide_preview(true, true, false));
        assert!(!can_hide_preview(true, false, false));
        assert!(can_hide_preview(false, false, true));
        assert!(!can_hide_preview(false, true, false));
    }

    #[test]
    fn preview_images_on_another_host_do_not_use_the_session() {
        assert!(!preview_uses_session_auth(
            "https://chat.example",
            "https://cdn.example/a.png"
        ));
        assert!(preview_uses_session_auth(
            "https://chat.example",
            "https://chat.example/file-upload/id/a.png"
        ));
        assert!(!preview_uses_session_auth(
            "https://chat.example",
            "http://chat.example/file-upload/id/a.png"
        ));
    }

    #[test]
    fn image_box_caps_height_and_reserves_a_slot() {
        assert_eq!(image_box(640, 320, 60, 360.0), (120.0, 60.0));
        assert_eq!(image_box(0, 0, 200, 360.0), (200.0, 200.0));
        let (width, height) = image_box(1000, 1000, 200, 100.0);
        assert!((width - 100.0).abs() < 0.01);
        assert!((height - 100.0).abs() < 0.01);
    }
}
