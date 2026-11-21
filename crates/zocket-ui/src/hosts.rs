//! The desktop shell's server list.
//!
//! Rocket.Chat.Electron 2.17.11 stores it in `localStorage` under
//! `rocket.chat.hosts` and the active URL under `rocket.chat.currentHost`.
//! zocket keeps the same fields in the user's config directory. Nothing here
//! is written into the repository.

use std::path::PathBuf;

use serde_json::{json, Value};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostRecord {
    pub url: String,
    pub title: String,
    pub username: String,
    pub password: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Book {
    pub hosts: Vec<HostRecord>,
    pub active: String,
    /// `dialog.about` "Check for Updates on Start". There is no updater, so
    /// the flag is only remembered.
    pub check_on_start: bool,
}

impl Default for Book {
    fn default() -> Self {
        Self {
            hosts: Vec::new(),
            active: String::new(),
            check_on_start: true,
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

    pub fn upsert(&mut self, url: String, title: String, username: String, password: String) {
        if let Some(host) = self.hosts.iter_mut().find(|host| host.url == url) {
            if !title.is_empty() {
                host.title = title;
            }
            if !username.is_empty() {
                host.username = username;
                host.password = password;
            }
        } else {
            self.hosts.push(HostRecord {
                url,
                title,
                username,
                password,
            });
        }
    }

    pub fn remove(&mut self, url: &str) {
        self.hosts.retain(|host| host.url != url);
        if self.active == url {
            self.active.clear();
        }
    }

    pub fn to_json(&self) -> String {
        json!({
            "active": self.active,
            "checkOnStart": self.check_on_start,
            "hosts": self.hosts.iter().map(|host| json!({
                "url": host.url,
                "title": host.title,
                "username": host.username,
                "password": host.password,
            })).collect::<Vec<_>>(),
        })
        .to_string()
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
                password: entry
                    .get("password")
                    .and_then(|v| v.as_str())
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
    }
}

/// Same directory as the emoji recents file (`ZOCKET_CONFIG`, then the OS config dir).
pub fn store_path() -> PathBuf {
    if let Some(dir) = std::env::var_os("ZOCKET_CONFIG") {
        return PathBuf::from(dir).join("servers.json");
    }
    #[cfg(windows)]
    {
        if let Some(dir) = std::env::var_os("APPDATA") {
            return PathBuf::from(dir).join("zocket").join("servers.json");
        }
    }
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default();
    home.join(".config").join("zocket").join("servers.json")
}

#[cfg(test)]
mod tests {
    use super::{parse, Book};

    #[test]
    fn round_trip_keeps_order_and_the_active_server() {
        let mut book = Book::default();
        book.upsert(
            "https://chat.example".into(),
            "https://chat.example".into(),
            String::new(),
            String::new(),
        );
        book.upsert(
            "http://127.0.0.1:3000".into(),
            "Rocket.Chat - http://127.0.0.1:3000".into(),
            "user".into(),
            "pass".into(),
        );
        book.active = "http://127.0.0.1:3000".into();
        book.check_on_start = false;
        let again = parse(&book.to_json());
        assert_eq!(again, book);
        book.remove("https://chat.example");
        assert_eq!(book.hosts.len(), 1);
        book.remove("http://127.0.0.1:3000");
        assert!(book.hosts.is_empty());
        assert!(book.active.is_empty());
    }
}
