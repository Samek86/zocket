//! The desktop shell's server list.
//!
//! Rocket.Chat.Electron 2.17.11 stores it in `localStorage` under
//! `rocket.chat.hosts` and the active URL under `rocket.chat.currentHost`.
//! zocket keeps the same list in the user's config directory, plus the username
//! and user id. The resume token is a sealed blob ([`crate::secret`]), never a
//! password and never the raw token. A legacy `password` field is dropped on load.

use std::cell::RefCell;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::{json, Value};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostRecord {
    pub url: String,
    pub title: String,
    pub username: String,
    pub user_id: String,
    /// `dpapi` or `file`. Empty when this server has no resume token.
    pub token_kind: String,
    /// Ciphertext. Empty when there is no token. Never the token itself.
    pub token_blob: String,
    /// `Notification.permission` for this server: `granted`, `denied`, or empty
    /// (`default`). The browser stores this per origin.
    pub notification_permission: String,
    /// Room open when the app last exited on this server. Empty means home.
    pub last_room_id: String,
    /// Manual presence (`online`/`away`/`busy`/`offline`). The 0.74.3
    /// `/api/v1/me` response does not reliably carry `statusDefault`, so
    /// without this the auto-away activity tick restores online on restart
    /// and an invisible user reappears. Empty = never chosen here.
    pub presence: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Book {
    pub hosts: Vec<HostRecord>,
    pub active: String,
    /// `dialog.about` "Check for Updates on Start". There is no updater, so
    /// the flag is only remembered.
    pub check_on_start: bool,
    /// `localStorage.userLanguage` from `client/startup/i18n.js` `setLanguage`.
    pub user_language: String,
    /// `localStorage` key `rc-maxRoomsOpen`. Empty uses the default of 5.
    pub max_rooms_open: String,
    /// The Zocket.Chat introduction (home) page has been shown once.
    pub intro_shown: bool,
    pub menu_bar_visible: bool,
    pub update_skip: String,
    /// Windows native toast instead of the in-app card. Default on.
    pub toast_enabled: bool,
    /// "app" (own bottom-right window, default) | "windows" | "off".
    pub notify_mode: String,
    /// Toast body shows message content; off = sender/room only.
    pub toast_show_content: bool,
    pub api_enabled: bool,
    pub api_token_kind: String,
    pub api_token_blob: String,
    pub api_read: bool,
    pub api_send: bool,
    pub api_events: bool,
    /// Sidebar sort/group choices. The 0.74.3 server does not retain these
    /// preference keys, so they are stored locally; None = never chosen.
    pub sidebar_sort: Option<String>,
    pub sidebar_group_by_type: Option<bool>,
    pub sidebar_show_favorites: Option<bool>,
    pub sidebar_show_unread: Option<bool>,
    pub sidebar_view_mode: Option<String>,
    pub sidebar_hide_avatar: Option<bool>,
    /// View > Tray icon. Default on.
    pub tray_visible: bool,
    /// Electron zoomLevel (0 = 100%).
    pub zoom_level: f32,
    /// Last window geometry (logical px). w/h 0 = never stored.
    pub window_x: f32,
    pub window_y: f32,
    pub window_w: f32,
    pub window_h: f32,
    pub window_maximized: bool,
    /// Window > Show on unread messages.
    pub show_on_unread: bool,
    /// In-app video volume 0..1.
    pub video_volume: f32,
    /// Attachments collection filters (kind bucket + room id).
    pub attach_kind: String,
    pub attach_room: String,
    /// Right (flex) panel width, logical px, minimum 400.
    pub flex_width: f32,
    /// Why the on-disk list could not be read. Empty means the load succeeded.
    /// Not part of the JSON file; a later successful save writes a fresh list.
    pub load_error: String,
    /// Set when a corrupt `servers.json` could not be moved aside. [`Book::save`]
    /// then does nothing, so the original bytes stay for recovery.
    pub save_blocked: bool,
}

impl Default for Book {
    fn default() -> Self {
        Self {
            hosts: Vec::new(),
            active: String::new(),
            check_on_start: true,
            user_language: String::new(),
            max_rooms_open: String::new(),
            intro_shown: false,
            menu_bar_visible: true,
            update_skip: String::new(),
            toast_enabled: true,
            notify_mode: "app".into(),
            toast_show_content: true,
            api_enabled: false,
            api_token_kind: String::new(),
            api_token_blob: String::new(),
            api_read: true,
            api_send: false,
            api_events: true,
            sidebar_sort: None,
            sidebar_group_by_type: None,
            sidebar_show_favorites: None,
            sidebar_show_unread: None,
            sidebar_view_mode: None,
            sidebar_hide_avatar: None,
            tray_visible: true,
            zoom_level: 0.0,
            window_x: 0.0,
            window_y: 0.0,
            window_w: 0.0,
            window_h: 0.0,
            window_maximized: false,
            show_on_unread: false,
            video_volume: 1.0,
            attach_kind: String::new(),
            attach_room: String::new(),
            flex_width: 400.0,
            load_error: String::new(),
            save_blocked: false,
        }
    }
}

impl Book {
    pub fn load() -> Self {
        let path = store_path();
        // A missing file is a first launch. Anything else (unreadable bytes,
        // invalid JSON, a hosts field that is not a list) is kept on disk so
        // the user's servers are not replaced by an empty book.
        match std::fs::read_to_string(&path) {
            Ok(text) => match try_parse(&text) {
                Ok(book) => book,
                Err(err) => failed_load(&path, &err),
            },
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Self::default(),
            Err(err) => failed_load(&path, &err.to_string()),
        }
    }

    /// Write the list atomically. Returns false when nothing was written.
    /// A blocked save (corrupt file left in place) is a silent no-op.
    pub fn save(&self) -> bool {
        if self.save_blocked {
            return false;
        }
        let path = store_path();
        let Some(dir) = path.parent() else {
            eprintln!("servers.json: missing parent directory");
            return false;
        };
        if let Err(err) = std::fs::create_dir_all(dir) {
            eprintln!("servers.json: {err}");
            return false;
        }
        // Unique name in the same directory so the rename is atomic and two
        // saves in one process cannot share a temp file.
        static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);
        let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp = dir.join(format!(".servers.json.tmp-{}-{seq}", std::process::id()));
        let body = self.to_json();
        if let Err(err) = write_atomic(&tmp, &path, dir, body.as_bytes()) {
            let _ = std::fs::remove_file(&tmp);
            eprintln!("servers.json: {err}");
            return false;
        }
        true
    }

    /// Remember a server without touching a stored token. `username` is kept
    /// when the new value is empty so a later visit does not wipe it.
    pub fn remember(&mut self, url: String, title: String, username: String) {
        if let Some(host) = self.hosts.iter_mut().find(|host| host.url == url) {
            if !title.is_empty() {
                host.title = title;
            }
            if !username.is_empty() {
                host.username = username;
            }
        } else {
            self.hosts.push(HostRecord {
                url,
                title,
                username,
                user_id: String::new(),
                token_kind: String::new(),
                token_blob: String::new(),
                notification_permission: String::new(),
                last_room_id: String::new(),
                presence: String::new(),
            });
        }
    }

    pub fn set_session(
        &mut self,
        url: String,
        title: String,
        username: String,
        user_id: String,
        token_kind: String,
        token_blob: String,
    ) {
        if let Some(host) = self.hosts.iter_mut().find(|host| host.url == url) {
            if !title.is_empty() {
                host.title = title;
            }
            if !username.is_empty() {
                host.username = username;
            }
            if !user_id.is_empty() {
                host.user_id = user_id;
            }
            host.token_kind = token_kind;
            host.token_blob = token_blob;
        } else {
            self.hosts.push(HostRecord {
                url,
                title,
                username,
                user_id,
                token_kind,
                token_blob,
                notification_permission: String::new(),
                last_room_id: String::new(),
                presence: String::new(),
            });
        }
    }

    /// Remember `Notification.permission` for this origin. `default` is omitted.
    pub fn set_notification_permission(&mut self, url: &str, permission: &str) {
        let stored = if permission == "granted" || permission == "denied" {
            permission.to_string()
        } else {
            String::new()
        };
        if let Some(host) = self.hosts.iter_mut().find(|host| host.url == url) {
            host.notification_permission = stored;
        }
    }

    pub fn clear_token(&mut self, url: &str) {
        if let Some(host) = self.hosts.iter_mut().find(|host| host.url == url) {
            host.token_kind.clear();
            host.token_blob.clear();
        }
    }

    pub fn set_last_room(&mut self, url: &str, room_id: &str) {
        if let Some(host) = self.hosts.iter_mut().find(|host| host.url == url) {
            host.last_room_id = room_id.to_string();
        }
    }

    pub fn last_room(&self, url: &str) -> String {
        self.hosts
            .iter()
            .find(|host| host.url == url)
            .map(|host| host.last_room_id.clone())
            .unwrap_or_default()
    }

    pub fn set_presence(&mut self, url: &str, presence: &str) {
        if let Some(host) = self.hosts.iter_mut().find(|host| host.url == url) {
            host.presence = presence.to_string();
        }
    }

    pub fn presence(&self, url: &str) -> String {
        self.hosts
            .iter()
            .find(|host| host.url == url)
            .map(|host| host.presence.clone())
            .unwrap_or_default()
    }

    pub fn remove(&mut self, url: &str) {
        self.hosts.retain(|host| host.url != url);
        if self.active == url {
            self.active.clear();
        }
    }

    /// Electron `sidebar.js` `servers-sorted`. The vec order is the strip order.
    pub fn reorder(&mut self, from: usize, to: usize) {
        if from == to || from >= self.hosts.len() || to >= self.hosts.len() {
            return;
        }
        let host = self.hosts.remove(from);
        self.hosts.insert(to, host);
    }

    pub fn to_json(&self) -> String {
        let mut body = json!({
            "active": self.active,
            "checkOnStart": self.check_on_start,
            "hosts": self.hosts.iter().map(|host| {
                let mut entry = json!({
                    "url": host.url,
                    "title": host.title,
                    "username": host.username,
                    "userId": host.user_id,
                });
                if !host.token_kind.is_empty() && !host.token_blob.is_empty() {
                    entry["token"] = json!({
                        "kind": host.token_kind,
                        "blob": host.token_blob,
                    });
                }
                if !host.last_room_id.is_empty() {
                    entry["lastRoomId"] = json!(host.last_room_id);
                }
                if !host.presence.is_empty() {
                    entry["presence"] = json!(host.presence);
                }
                if host.notification_permission == "granted"
                    || host.notification_permission == "denied"
                {
                    entry["notificationPermission"] = json!(host.notification_permission);
                }
                entry
            }).collect::<Vec<_>>(),
        });
        if !self.user_language.is_empty() {
            body["userLanguage"] = json!(self.user_language);
        }
        if self.intro_shown {
            body["introShown"] = json!(true);
        }
        if !self.menu_bar_visible {
            body["menuBarVisible"] = json!(false);
        }
        if !self.tray_visible {
            body["trayVisible"] = json!(false);
        }
        if self.zoom_level.abs() > 0.001 {
            body["zoomLevel"] = json!(self.zoom_level);
        }
        if self.flex_width > 400.5 {
            body["flexWidth"] = json!(self.flex_width);
        }
        if self.show_on_unread {
            body["showOnUnread"] = json!(true);
        }
        if (self.video_volume - 1.0).abs() > 0.001 {
            body["videoVolume"] = json!(self.video_volume);
        }
        if !self.attach_kind.is_empty() || !self.attach_room.is_empty() {
            body["attachFilter"] = json!({"kind":self.attach_kind,"room":self.attach_room});
        }
        if self.window_w > 0.0 && self.window_h > 0.0 {
            body["window"] = json!({"x":self.window_x,"y":self.window_y,"w":self.window_w,"h":self.window_h,"max":self.window_maximized});
        }
        if !self.update_skip.is_empty() {
            body["updateSkip"] = json!(self.update_skip);
        }
        if self.notify_mode != "app" {
            body["notifyMode"] = json!(self.notify_mode);
        }
        if !self.toast_enabled {
            body["toastEnabled"] = json!(false);
        }
        if !self.toast_show_content {
            body["toastShowContent"] = json!(false);
        }
        if self.api_enabled { body["apiEnabled"] = json!(true); }
        if !self.api_token_blob.is_empty() { body["apiToken"] = json!({"kind":self.api_token_kind,"blob":self.api_token_blob}); }
        let mut sidebar = json!({});
        if let Some(v)=&self.sidebar_sort { sidebar["sort"]=json!(v); }
        if let Some(v)=self.sidebar_group_by_type { sidebar["groupByType"]=json!(v); }
        if let Some(v)=self.sidebar_show_favorites { sidebar["showFavorites"]=json!(v); }
        if let Some(v)=self.sidebar_show_unread { sidebar["showUnread"]=json!(v); }
        if let Some(v)=&self.sidebar_view_mode { sidebar["viewMode"]=json!(v); }
        if let Some(v)=self.sidebar_hide_avatar { sidebar["hideAvatar"]=json!(v); }
        if sidebar.as_object().is_some_and(|o|!o.is_empty()) { body["sidebarPrefs"]=sidebar; }
        body["apiScopes"] = json!({"read":self.api_read,"send":self.api_send,"events":self.api_events});
        if !self.max_rooms_open.is_empty() {
            body["rc-maxRoomsOpen"] = json!(self.max_rooms_open);
        }
        body.to_string()
    }
}

pub fn parse(text: &str) -> Book {
    try_parse(text).unwrap_or_default()
}

/// Parse a server list. A JSON error, a top-level value that is not an
/// object, or a `hosts` field that is present but not an array is `Err`.
/// A missing `hosts` field is an empty list. Callers that want a blank book
/// on failure use [`parse`]; [`Book::load`] preserves the original file.
pub fn try_parse(text: &str) -> Result<Book, String> {
    let value = serde_json::from_str::<Value>(text).map_err(|err| err.to_string())?;
    if !value.is_object() {
        return Err("servers.json top-level value is not an object".into());
    }
    if let Some(hosts) = value.get("hosts") {
        if !hosts.is_array() {
            return Err("servers.json hosts field is not an array".into());
        }
    }
    let hosts = value
        .get("hosts")
        .and_then(|v| v.as_array())
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            let url = entry.get("url").and_then(|v| v.as_str()).unwrap_or("");
            if url.is_empty() {
                return None;
            }
            let (token_kind, token_blob) = sealed_token(entry.get("token"));
            Some(HostRecord {
                url: url.to_string(),
                title: entry
                    .get("title")
                    .and_then(|v| v.as_str())
                    .filter(|title| !title.is_empty())
                    .unwrap_or(url)
                    .to_string(),
                username: entry
                    .get("username")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                user_id: entry
                    .get("userId")
                    .or_else(|| entry.get("user_id"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                token_kind,
                token_blob,
                last_room_id: entry
                    .get("lastRoomId")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                presence: entry
                    .get("presence")
                    .and_then(|v| v.as_str())
                    .filter(|v| ["online", "away", "busy", "offline"].contains(v))
                    .unwrap_or("")
                    .to_string(),
                notification_permission: entry
                    .get("notificationPermission")
                    .and_then(|v| v.as_str())
                    .filter(|value| *value == "granted" || *value == "denied")
                    .unwrap_or("")
                    .to_string(),
            })
        })
        .collect();
    Ok(Book {
        hosts,
        active: value
            .get("active")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        check_on_start: value
            .get("checkOnStart")
            .and_then(|v| v.as_bool())
            .unwrap_or(true),
        user_language: value
            .get("userLanguage")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        max_rooms_open: match value.get("rc-maxRoomsOpen") {
            Some(Value::String(text)) => text.clone(),
            Some(Value::Number(number)) => number.to_string(),
            _ => String::new(),
        },
        intro_shown: value
            .get("introShown")
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
        menu_bar_visible: value
            .get("menuBarVisible")
            .and_then(|v| v.as_bool())
            .unwrap_or(true),
        update_skip: value
            .get("updateSkip")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        toast_enabled: value.get("toastEnabled").and_then(|v| v.as_bool()).unwrap_or(true),
        notify_mode: value.get("notifyMode").and_then(|v| v.as_str()).filter(|v| ["app","windows","off"].contains(v)).unwrap_or("app").to_string(),
        toast_show_content: value.get("toastShowContent").and_then(|v| v.as_bool()).unwrap_or(true),
        api_enabled: value.get("apiEnabled").and_then(|v| v.as_bool()).unwrap_or(false),
        api_token_kind: value.pointer("/apiToken/kind").and_then(|v| v.as_str()).unwrap_or("").into(),
        api_token_blob: value.pointer("/apiToken/blob").and_then(|v| v.as_str()).unwrap_or("").into(),
        api_read: value.pointer("/apiScopes/read").and_then(|v| v.as_bool()).unwrap_or(true),
        api_send: value.pointer("/apiScopes/send").and_then(|v| v.as_bool()).unwrap_or(false),
        api_events: value.pointer("/apiScopes/events").and_then(|v| v.as_bool()).unwrap_or(true),
        sidebar_sort: value.pointer("/sidebarPrefs/sort").and_then(|v|v.as_str()).filter(|v|*v=="activity"||*v=="alphabetical").map(str::to_string),
        sidebar_group_by_type: value.pointer("/sidebarPrefs/groupByType").and_then(|v|v.as_bool()),
        sidebar_show_favorites: value.pointer("/sidebarPrefs/showFavorites").and_then(|v|v.as_bool()),
        sidebar_show_unread: value.pointer("/sidebarPrefs/showUnread").and_then(|v|v.as_bool()),
        sidebar_view_mode: value.pointer("/sidebarPrefs/viewMode").and_then(|v|v.as_str()).map(str::to_string),
        sidebar_hide_avatar: value.pointer("/sidebarPrefs/hideAvatar").and_then(|v|v.as_bool()),
        tray_visible: value.get("trayVisible").and_then(|v| v.as_bool()).unwrap_or(true),
        zoom_level: value.get("zoomLevel").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32,
        window_x: value.pointer("/window/x").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32,
        window_y: value.pointer("/window/y").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32,
        window_w: value.pointer("/window/w").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32,
        window_h: value.pointer("/window/h").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32,
        window_maximized: value.pointer("/window/max").and_then(|v| v.as_bool()).unwrap_or(false),
        show_on_unread: value.get("showOnUnread").and_then(|v| v.as_bool()).unwrap_or(false),
        video_volume: value.get("videoVolume").and_then(|v| v.as_f64()).unwrap_or(1.0) as f32,
        attach_kind: value.pointer("/attachFilter/kind").and_then(|v| v.as_str()).unwrap_or("").into(),
        attach_room: value.pointer("/attachFilter/room").and_then(|v| v.as_str()).unwrap_or("").into(),
        flex_width: (value.get("flexWidth").and_then(|v| v.as_f64()).unwrap_or(400.0) as f32).max(400.0),
        load_error: String::new(),
        save_blocked: false,
    })
}

/// Move a corrupt `servers.json` aside, or refuse future saves if it cannot
/// be moved. The replacement book is empty either way.
fn failed_load(path: &Path, detail: &str) -> Book {
    match preserve_corrupt(path) {
        Some(name) => Book {
            load_error: format!(
                "server list could not be read ({detail}); preserved as {name}"
            ),
            ..Book::default()
        },
        None => Book {
            load_error: format!(
                "server list could not be read ({detail}); file preserved in place and saving disabled"
            ),
            save_blocked: true,
            ..Book::default()
        },
    }
}

/// Rename `path` to `servers.json.corrupt-<unix secs>` in the same directory.
/// If that name is taken, append `-1`, `-2`, and so on. Returns the file name
/// that now holds the original bytes.
fn preserve_corrupt(path: &Path) -> Option<String> {
    let parent = path.parent()?;
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let stem = format!("servers.json.corrupt-{secs}");
    for n in 0..1000 {
        let name = if n == 0 {
            stem.clone()
        } else {
            format!("{stem}-{n}")
        };
        let dest = parent.join(&name);
        if dest.exists() {
            continue;
        }
        if std::fs::rename(path, &dest).is_ok() {
            return Some(name);
        }
        // Lost a race for this name. A different failure (permissions) must
        // not be reported as a successful preserve.
        if !dest.exists() {
            return None;
        }
    }
    None
}

/// Write `bytes` to `tmp` and rename it over `dest`. `dest` is never opened
/// for writing, so a crash cannot leave a truncated server list.
fn write_atomic(tmp: &Path, dest: &Path, dir: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(tmp)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    std::fs::rename(tmp, dest)?;
    sync_parent(dir);
    Ok(())
}

/// Make the rename durable. Failure here is ignored: the file data is already
/// synced and the new name is visible.
#[cfg(unix)]
fn sync_parent(dir: &Path) {
    if let Ok(file) = std::fs::File::open(dir) {
        let _ = file.sync_all();
    }
}

#[cfg(not(unix))]
fn sync_parent(_dir: &Path) {}

/// A string token is the legacy plaintext shape and is ignored. Only a
/// `{kind, blob}` object is kept, and the blob is ciphertext.
fn sealed_token(value: Option<&Value>) -> (String, String) {
    let Some(value) = value else {
        return (String::new(), String::new());
    };
    let Some(object) = value.as_object() else {
        return (String::new(), String::new());
    };
    let kind = object
        .get("kind")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let blob = object
        .get("blob")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    if kind.is_empty() || blob.is_empty() {
        (String::new(), String::new())
    } else {
        (kind, blob)
    }
}

thread_local! {
    static CONFIG_DIR: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
}

#[cfg(test)]
pub struct ConfigGuard;

#[cfg(test)]
impl Drop for ConfigGuard {
    fn drop(&mut self) {
        CONFIG_DIR.with(|cell| *cell.borrow_mut() = None);
    }
}

/// Point `config_dir` at `dir` until the guard drops. Tests only.
#[cfg(test)]
pub fn override_config_dir(dir: &Path) -> ConfigGuard {
    CONFIG_DIR.with(|cell| *cell.borrow_mut() = Some(dir.to_path_buf()));
    ConfigGuard
}

/// `ZOCKET_CONFIG`, then `%APPDATA%\zocket` on Windows, then `~/.config/zocket`.
pub fn config_dir() -> PathBuf {
    if let Some(dir) = CONFIG_DIR.with(|cell| cell.borrow().clone()) {
        return dir;
    }
    if let Some(dir) = std::env::var_os("ZOCKET_CONFIG") {
        return PathBuf::from(dir);
    }
    #[cfg(windows)]
    {
        if let Some(dir) = std::env::var_os("APPDATA") {
            return PathBuf::from(dir).join("zocket");
        }
    }
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default();
    home.join(".config").join("zocket")
}

/// Same directory as the emoji recents file.
pub fn store_path() -> PathBuf {
    config_dir().join("servers.json")
}

/// Composer drafts (`messagebox_${rid}`), persisted like the official
/// client's localStorage so a restart keeps unsent text per room.
pub fn load_drafts() -> std::collections::HashMap<String, String> {
    let Ok(text) = std::fs::read_to_string(config_dir().join("drafts.json")) else {
        return Default::default();
    };
    let Ok(value) = serde_json::from_str::<Value>(&text) else {
        return Default::default();
    };
    value
        .as_object()
        .map(|map| {
            map.iter()
                .filter(|(k, v)| k.starts_with("messagebox_") && v.as_str().is_some_and(|t| !t.is_empty()))
                .map(|(k, v)| (k.clone(), v.as_str().unwrap_or_default().to_string()))
                .collect()
        })
        .unwrap_or_default()
}

pub fn save_drafts(drafts: &std::collections::HashMap<String, String>) {
    let dir = config_dir();
    let _ = std::fs::create_dir_all(&dir);
    let map: serde_json::Map<String, Value> = drafts
        .iter()
        .filter(|(k, v)| k.starts_with("messagebox_") && !v.is_empty())
        .map(|(k, v)| (k.clone(), json!(v)))
        .collect();
    let _ = std::fs::write(dir.join("drafts.json"), Value::Object(map).to_string());
}

/// Electron Help → Reset app data deletes the user-data directory.
/// These are the files this client stores there.
pub fn reset_stored_app_data() {
    let dir = config_dir();
    for name in ["servers.json", "token.key", "emoji.json", "font.json", "scheduled.json", "presence-schedule.json", "drafts.json", "imgedit.json", "room-cache.json", "api.json", "api-audit.jsonl"] {
        let _ = std::fs::remove_file(dir.join(name));
    }
}

#[cfg(test)]
mod tests {
    use super::{parse, try_parse, Book};

    #[test]
    fn round_trip_keeps_servers_username_and_user_id_without_a_password() {
        let dir = std::env::temp_dir().join(format!(
            "zocket-hosts-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let _ = std::fs::create_dir_all(&dir);
        let _guard = super::override_config_dir(&dir);
        let token = "test-resume-token";
        let sealed = crate::secret::seal(token).expect("seal");
        let mut book = Book::default();
        book.remember(
            "https://chat.example".into(),
            "https://chat.example".into(),
            String::new(),
        );
        book.set_session(
            "https://chat.example.com".into(),
            "Example".into(),
            "alice".into(),
            "user-1".into(),
            sealed.kind.clone(),
            sealed.blob.clone(),
        );
        book.active = "https://chat.example.com".into();
        book.check_on_start = false;
        book.user_language = "ja".into();
        let json = book.to_json();
        assert!(
            !json.contains(token),
            "plaintext token landed in servers.json"
        );
        assert!(!json.contains("password"));
        let again = parse(&json);
        assert_eq!(again, book);
        assert_eq!(
            crate::secret::open(&again.hosts[1].token_kind, &again.hosts[1].token_blob).as_deref(),
            Some(token)
        );
        book.remove("https://chat.example");
        assert_eq!(book.hosts.len(), 1);
        book.clear_token("https://chat.example.com");
        assert!(book.hosts[0].token_blob.is_empty());
        book.save();
        let saved = std::fs::read_to_string(super::store_path()).unwrap();
        assert!(!saved.contains(token));
        assert!(!saved.contains("password"));
        book.remove("https://chat.example.com");
        assert!(book.hosts.is_empty());
        assert!(book.active.is_empty());
        book.remember("https://a.example".into(), "A".into(), String::new());
        book.remember("https://b.example".into(), "B".into(), String::new());
        book.reorder(0, 1);
        assert_eq!(book.hosts[0].url, "https://b.example");
        assert_eq!(book.hosts[1].url, "https://a.example");
        book.reorder(0, 0);
        book.reorder(9, 0);
        assert_eq!(book.hosts.len(), 2);
        book.save();
        std::fs::write(dir.join("emoji.json"), "{}").unwrap();
        std::fs::write(dir.join("token.key"), "secret").unwrap();
        super::reset_stored_app_data();
        assert!(!super::store_path().exists());
        assert!(!dir.join("emoji.json").exists());
        assert!(!dir.join("token.key").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn intro_flag_and_last_room_round_trip() {
        let mut book = Book::default();
        book.remember("https://chat.example".into(), "Example".into(), String::new());
        assert!(!book.intro_shown);
        assert!(book.last_room("https://chat.example").is_empty());
        book.intro_shown = true;
        book.set_last_room("https://chat.example", "room-1");
        let again = parse(&book.to_json());
        assert!(again.intro_shown);
        assert_eq!(again.last_room("https://chat.example"), "room-1");
        assert!(again.last_room("https://other.example").is_empty());
    }

    #[test]
    fn sidebar_prefs_round_trip() {
        let mut book=Book::default();
        assert!(book.sidebar_sort.is_none());
        book.sidebar_sort=Some("activity".into());
        book.sidebar_group_by_type=Some(false);
        book.sidebar_show_favorites=Some(false);
        book.sidebar_show_unread=Some(true);
        book.sidebar_view_mode=Some("condensed".into());
        book.sidebar_hide_avatar=Some(true);
        book.tray_visible=false;
        book.zoom_level=1.0;
        book.window_x=10.0; book.window_y=20.0; book.window_w=1280.0; book.window_h=800.0;
        book.window_maximized=true;
        book.show_on_unread=true;
        book.video_volume=0.5;
        book.attach_kind="image".into();
        book.attach_room="r1".into();
        book.flex_width=560.0;
        assert_eq!(parse(&book.to_json()),book);
    }
    #[test]
    fn legacy_password_is_dropped_on_load() {
        let raw = r#"{"active":"https://chat.example.com","checkOnStart":true,"hosts":[{"url":"https://chat.example.com","title":"Example","username":"alice","userId":"user-1","password":"s3cret","token":"plain-token"}]}"#;
        let mut book = parse(raw);
        assert_eq!(book.hosts.len(), 1);
        assert_eq!(book.hosts[0].username, "alice");
        assert_eq!(book.hosts[0].user_id, "user-1");
        assert!(book.hosts[0].token_kind.is_empty());
        assert!(book.hosts[0].token_blob.is_empty());
        assert!(book.hosts[0].notification_permission.is_empty());
        book.set_notification_permission("https://chat.example.com", "granted");
        assert_eq!(book.hosts[0].notification_permission, "granted");
        let saved = book.to_json();
        assert!(saved.contains("\"notificationPermission\":\"granted\""));
        let again = parse(&saved);
        assert_eq!(again.hosts[0].notification_permission, "granted");
        book.set_notification_permission("https://chat.example.com", "default");
        assert!(book.hosts[0].notification_permission.is_empty());
        let saved = book.to_json();
        assert!(!saved.contains("s3cret"));
        assert!(!saved.contains("plain-token"));
        assert!(!saved.contains("password"));
    }

    #[test]
    fn rc_max_rooms_open_round_trips_as_the_local_storage_key() {
        let book = parse(r#"{"rc-maxRoomsOpen":3,"hosts":[]}"#);
        assert_eq!(book.max_rooms_open, "3");
        let text = parse(r#"{"rc-maxRoomsOpen":"8","hosts":[]}"#);
        assert_eq!(text.max_rooms_open, "8");
        let stored = Book {
            max_rooms_open: "4".into(),
            ..Book::default()
        };
        let again = parse(&stored.to_json());
        assert_eq!(again.max_rooms_open, "4");
        assert!(!Book::default().to_json().contains("rc-maxRoomsOpen"));
    }

    fn temp_config(label: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "zocket-hosts-{label}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn corrupt_servers_file_is_preserved_and_a_later_save_is_fresh() {
        let dir = temp_config("corrupt");
        let _guard = super::override_config_dir(&dir);
        assert!(Book::load().load_error.is_empty());
        let original = b"{ this is not a server list";
        std::fs::write(super::store_path(), original).unwrap();
        let book = Book::load();
        assert!(!book.load_error.is_empty());
        assert!(book.load_error.contains("could not be read"));
        assert!(!book.save_blocked);
        assert!(!super::store_path().exists());
        let preserved: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| {
                path.file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.starts_with("servers.json.corrupt-"))
            })
            .collect();
        assert_eq!(preserved.len(), 1);
        assert_eq!(std::fs::read(&preserved[0]).unwrap(), original);
        let preserved_name = preserved[0].file_name().unwrap().to_string_lossy();
        assert!(book.load_error.contains(preserved_name.as_ref()));
        assert!(book.save());
        let saved = std::fs::read_to_string(super::store_path()).unwrap();
        let again = parse(&saved);
        assert!(again.load_error.is_empty());
        assert_eq!(again, book_without_error(&book));
        assert_eq!(std::fs::read(&preserved[0]).unwrap(), original);
        assert!(!saved.contains("this is not a server list"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn book_without_error(book: &Book) -> Book {
        Book {
            load_error: String::new(),
            ..book.clone()
        }
    }

    #[test]
    fn save_blocked_does_not_overwrite_the_file() {
        let dir = temp_config("blocked");
        let _guard = super::override_config_dir(&dir);
        let original = b"leave-this-file";
        std::fs::write(super::store_path(), original).unwrap();
        let mut book = Book::default();
        book.save_blocked = true;
        book.remember("https://chat.example".into(), "Example".into(), "alice".into());
        assert!(!book.save());
        assert_eq!(std::fs::read(super::store_path()).unwrap(), original);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn try_parse_rejects_a_non_object_and_a_non_array_hosts_field() {
        assert!(try_parse("[]").is_err());
        assert!(try_parse("null").is_err());
        assert!(try_parse("{").is_err());
        assert!(try_parse(r#"{"hosts":{"url":"https://chat.example"}}"#).is_err());
        assert!(try_parse(r#"{"hosts":"https://chat.example"}"#).is_err());
        let fallback = parse("{");
        assert!(fallback.hosts.is_empty());
        assert!(fallback.load_error.is_empty());
        assert!(!fallback.save_blocked);
        let book = try_parse(
            r#"{"active":"https://chat.example","hosts":[{"url":"https://chat.example"}]}"#,
        )
        .unwrap();
        assert_eq!(book.hosts.len(), 1);
        assert_eq!(book.active, "https://chat.example");
        assert!(book.load_error.is_empty());
        assert!(!book.save_blocked);
        let missing_hosts = try_parse(r#"{"active":"https://chat.example"}"#).unwrap();
        assert!(missing_hosts.hosts.is_empty());
        assert_eq!(missing_hosts.active, "https://chat.example");
    }
}
