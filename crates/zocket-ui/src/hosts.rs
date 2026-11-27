//! The desktop shell's server list.
//!
//! Rocket.Chat.Electron 2.17.11 stores it in `localStorage` under
//! `rocket.chat.hosts` and the active URL under `rocket.chat.currentHost`.
//! zocket keeps the same list in the user's config directory, plus the username
//! and user id. The resume token is a sealed blob ([`crate::secret`]), never a
//! password and never the raw token. A legacy `password` field is dropped on load.

use std::cell::RefCell;
#[cfg(test)]
use std::path::Path;
use std::path::PathBuf;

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
}

#[derive(Clone, Debug, PartialEq, Eq)]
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
}

impl Default for Book {
    fn default() -> Self {
        Self {
            hosts: Vec::new(),
            active: String::new(),
            check_on_start: true,
            user_language: String::new(),
            max_rooms_open: String::new(),
        }
    }
}

impl Book {
    pub fn load() -> Self {
        let path = store_path();
        let Ok(text) = std::fs::read_to_string(&path) else {
            return Self::default();
        };
        parse(&text)
    }

    pub fn save(&self) {
        let path = store_path();
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(path, self.to_json());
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
        if !self.max_rooms_open.is_empty() {
            body["rc-maxRoomsOpen"] = json!(self.max_rooms_open);
        }
        body.to_string()
    }
}

pub fn parse(text: &str) -> Book {
    let Ok(value) = serde_json::from_str::<Value>(text) else {
        return Book::default();
    };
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
                notification_permission: entry
                    .get("notificationPermission")
                    .and_then(|v| v.as_str())
                    .filter(|value| *value == "granted" || *value == "denied")
                    .unwrap_or("")
                    .to_string(),
            })
        })
        .collect();
    Book {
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
    }
}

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

/// Electron Help → Reset app data deletes the user-data directory.
/// These are the files this client stores there.
pub fn reset_stored_app_data() {
    let dir = config_dir();
    for name in ["servers.json", "token.key", "emoji.json"] {
        let _ = std::fs::remove_file(dir.join(name));
    }
}

#[cfg(test)]
mod tests {
    use super::{parse, Book};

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
}
