//! WebDAV accounts, the `+` menu, and Save to WebDAV from 0.74.3.
//!
//! `messageBoxActions.js` adds an Add Server row, then one row per account in
//! the `webdavAccounts` publication, while `Webdav_Integration_Enabled` is on.
//! Choosing an account opens `webdavFilePicker` (`getWebdavFileList`, then
//! `getFileFromWebdav`). Save to WebDAV is the message menu row in
//! `actionButton.js`: it downloads `attachment.title_link` and calls
//! `uploadFileToWebdav`. The account page removes an account with
//! `removeWebdavAccount`.

use std::collections::HashSet;

use base64::Engine;
use serde_json::{json, Value};

/// One document from the `webdavAccounts` publication.
///
/// The publication fields are `_id`, `username`, `server_url`, and `name`.
/// The password stays on the server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebdavAccount {
    pub id: String,
    pub username: String,
    pub server_url: String,
    pub name: String,
}

impl WebdavAccount {
    /// `account.name || username@server` with one leading `http://` or
    /// `https://` removed from the server URL.
    pub fn label(&self) -> String {
        account_label(&self.name, &self.username, &self.server_url)
    }
}

pub fn account_label(name: &str, username: &str, server_url: &str) -> String {
    if !name.is_empty() {
        return name.to_string();
    }
    format!("{username}@{}", strip_http_scheme(server_url))
}

/// `server_url.replace(/^https?:\/\//i, '')`. Only a leading scheme is removed.
pub fn strip_http_scheme(url: &str) -> String {
    let bytes = url.as_bytes();
    if bytes.len() >= 8 && bytes[..8].eq_ignore_ascii_case(b"https://") {
        url[8..].to_string()
    } else if bytes.len() >= 7 && bytes[..7].eq_ignore_ascii_case(b"http://") {
        url[7..].to_string()
    } else {
        url.to_string()
    }
}

pub fn webdav_account(doc: &Value) -> Option<WebdavAccount> {
    let id = doc
        .get("_id")
        .and_then(|value| value.as_str())
        .filter(|id| !id.is_empty())?;
    Some(WebdavAccount {
        id: id.to_string(),
        username: text(doc, "username"),
        server_url: text(doc, "server_url"),
        name: text(doc, "name"),
    })
}

/// `webdav-upload-${account._id.toLowerCase()}`.
pub fn upload_menu_id(account_id: &str) -> String {
    format!("webdav-upload-{}", account_id.to_ascii_lowercase())
}

pub fn account_for_menu<'a>(
    accounts: &'a [WebdavAccount],
    menu_id: &str,
) -> Option<&'a WebdavAccount> {
    let id = menu_id.strip_prefix("webdav-upload-")?;
    accounts
        .iter()
        .find(|account| account.id.eq_ignore_ascii_case(id))
}

/// One `+` menu row. `kind` is `title` or `item`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlusEntry {
    pub kind: &'static str,
    pub id: String,
    pub label: String,
    pub icon: &'static str,
}

/// The WebDAV group. Hidden when the setting is off.
///
/// `actions.add` keeps the first row of a given label, so a later account
/// with the same display name is left out of this menu. The account page and
/// the save list still show every account.
pub fn plus_entries(enabled: bool, accounts: &[WebdavAccount]) -> Vec<PlusEntry> {
    if !enabled {
        return Vec::new();
    }
    let mut rows = vec![
        PlusEntry {
            kind: "title",
            id: String::new(),
            label: "WebDAV".into(),
            icon: "",
        },
        PlusEntry {
            kind: "item",
            id: "add-webdav".into(),
            label: "Add Server".into(),
            icon: "plus",
        },
    ];
    let mut seen = HashSet::new();
    for account in accounts {
        let label = account.label();
        if !seen.insert(label.clone()) {
            continue;
        }
        rows.push(PlusEntry {
            kind: "item",
            id: upload_menu_id(&account.id),
            label,
            icon: "cloud-plus",
        });
    }
    rows
}

/// `actionButton.js` `webdav-upload`. The row needs the setting, a
/// subscription for the message room, at least one account, and `message.file`.
pub fn show_save_action(
    enabled: bool,
    subscribed: bool,
    has_account: bool,
    has_file: bool,
) -> bool {
    enabled && subscribed && has_account && has_file
}

/// `message.file` is truthy. A missing file, `null`, `false`, `0`, or `""` hides the row.
pub fn message_has_file(message: &Value) -> bool {
    match message.get("file") {
        None | Some(Value::Null) | Some(Value::Bool(false)) => false,
        Some(Value::String(text)) if text.is_empty() => false,
        Some(Value::Number(number)) if number.as_i64() == Some(0) || number.as_u64() == Some(0) => {
            false
        }
        Some(_) => true,
    }
}

/// What Save to WebDAV downloads. `name` is `attachment.title`, or the last
/// path segment when that title is empty.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveTarget {
    pub name: String,
    pub link: String,
}

pub fn save_target(message: &Value) -> Option<SaveTarget> {
    let attachment = message.get("attachments")?.as_array()?.first()?;
    let link = attachment
        .get("title_link")
        .and_then(|value| value.as_str())
        .unwrap_or("");
    if link.is_empty() {
        return None;
    }
    let title = attachment
        .get("title")
        .and_then(|value| value.as_str())
        .unwrap_or("");
    let name = if title.is_empty() {
        link.rsplit('/')
            .find(|part| !part.is_empty())
            .unwrap_or("file")
            .to_string()
    } else {
        title.to_string()
    };
    Some(SaveTarget {
        name,
        link: link.to_string(),
    })
}

/// `RocketChat.getURL(path, { full: true })` against the connected server.
pub fn absolute_url(server: &str, link: &str) -> String {
    if link.starts_with("http://") || link.starts_with("https://") {
        return link.to_string();
    }
    let server = server.trim_end_matches('/');
    let link = link.trim_start_matches('/');
    format!("{server}/{link}")
}

/// True when `url` is a relative path or the same origin as `server`.
/// A different host must not receive the session token.
pub fn same_server(server: &str, url: &str) -> bool {
    if url.starts_with('/') && !url.starts_with("//") {
        return true;
    }
    let server = server.trim_end_matches('/');
    url == server || url.starts_with(&format!("{server}/"))
}

/// The add-account form. `name` is optional. The other three are required.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountDraft {
    pub name: String,
    pub server_url: String,
    pub username: String,
    pub pass: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AccountGaps {
    pub server_url: bool,
    pub username: bool,
    pub pass: bool,
}

impl AccountGaps {
    pub fn any(self) -> bool {
        self.server_url || self.username || self.pass
    }
}

/// `validate` in `addWebdavAccount.js`. An empty string is missing. A space is not.
pub fn account_gaps(draft: &AccountDraft) -> AccountGaps {
    AccountGaps {
        server_url: draft.server_url.is_empty(),
        username: draft.username.is_empty(),
        pass: draft.pass.is_empty(),
    }
}

/// `Meteor.call('addWebdavAccount', formData)`.
pub fn add_account_params(draft: &AccountDraft) -> Value {
    json!([{
        "name": draft.name,
        "serverURL": draft.server_url,
        "username": draft.username,
        "pass": draft.pass,
    }])
}

pub fn remove_account_params(account_id: &str) -> Value {
    json!([account_id])
}

pub fn list_params(account_id: &str, path: &str) -> Value {
    json!([account_id, path])
}

pub fn get_file_params(account_id: &str, file: &Value) -> Value {
    json!([account_id, file])
}

/// Meteor EJSON `Uint8Array`: `{"$binary":"<standard base64>"}` (ejson 1.1.0).
pub fn ejson_binary(bytes: &[u8]) -> Value {
    json!({ "$binary": base64::engine::general_purpose::STANDARD.encode(bytes) })
}

pub fn decode_ejson_binary(value: &Value) -> Option<Vec<u8>> {
    if let Some(encoded) = value.get("$binary").and_then(|item| item.as_str()) {
        return base64::engine::general_purpose::STANDARD
            .decode(encoded)
            .ok();
    }
    let items = value.as_array()?;
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let byte = item.as_u64().or_else(|| item.as_i64().map(|n| n as u64))?;
        if byte > 255 {
            return None;
        }
        out.push(byte as u8);
    }
    Some(out)
}

/// `Meteor.call('uploadFileToWebdav', accountId, fileData, name)`.
pub fn upload_file_params(account_id: &str, bytes: &[u8], name: &str) -> Value {
    json!([account_id, ejson_binary(bytes), name])
}

/// `{ success, message }` from `addWebdavAccount`. The message is an i18n key.
pub fn read_add(value: &Value) -> Result<String, String> {
    let message = value
        .get("message")
        .and_then(|item| item.as_str())
        .filter(|text| !text.is_empty())
        .unwrap_or(
            if value.get("success").and_then(|item| item.as_bool()) == Some(true) {
                "webdav-account-saved"
            } else {
                "unknown-write-error"
            },
        );
    if value.get("success").and_then(|item| item.as_bool()) == Some(true) {
        Ok(message.to_string())
    } else {
        Err(message.to_string())
    }
}

/// A successful upload toasts `File_uploaded`. A failure toasts `message`.
pub fn read_upload(value: &Value) -> Result<(), String> {
    if value.get("success").and_then(|item| item.as_bool()) == Some(true) {
        Ok(())
    } else {
        Err(value
            .get("message")
            .and_then(|item| item.as_str())
            .filter(|text| !text.is_empty())
            .unwrap_or("FileUpload_Error")
            .to_string())
    }
}

/// One entry from `getDirectoryContents`, kept raw for `getFileFromWebdav`.
#[derive(Debug, Clone, PartialEq)]
pub struct WebdavNode {
    pub raw: Value,
    pub filename: String,
    pub basename: String,
    pub lastmod: String,
    pub mime: String,
    pub node_type: String,
}

impl WebdavNode {
    pub fn from_value(value: Value) -> Self {
        let filename = text(&value, "filename");
        let mut basename = text(&value, "basename");
        if basename.is_empty() {
            basename = filename
                .rsplit('/')
                .find(|part| !part.is_empty())
                .unwrap_or("")
                .to_string();
        }
        Self {
            lastmod: value
                .get("lastmod")
                .and_then(|item| item.as_str())
                .unwrap_or("")
                .to_string(),
            mime: text(&value, "mime"),
            node_type: text(&value, "type"),
            filename,
            basename,
            raw: value,
        }
    }
}

pub fn read_list(value: &Value) -> Result<Vec<WebdavNode>, String> {
    if value.get("success").and_then(|item| item.as_bool()) != Some(true) {
        return Err(value
            .get("message")
            .and_then(|item| item.as_str())
            .filter(|text| !text.is_empty())
            .unwrap_or("could-not-access-webdav")
            .to_string());
    }
    Ok(value
        .get("data")
        .and_then(|item| item.as_array())
        .into_iter()
        .flatten()
        .cloned()
        .map(WebdavNode::from_value)
        .collect())
}

/// Bytes from `getFileFromWebdav`. A missing body is the failure the picker toasts.
pub fn read_file_bytes(value: &Value) -> Option<Vec<u8>> {
    if value.get("success").and_then(|item| item.as_bool()) != Some(true) {
        return None;
    }
    decode_ejson_binary(value.get("data")?)
}

/// The thumb `iconType` returns. PDF uses `file-pdf` and the class `ppt`.
/// Oasis presentation matches the document branch first, so the later
/// powerpoint check never sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeThumb {
    pub icon: &'static str,
    pub kind: &'static str,
    pub extension: String,
}

pub fn node_thumb(basename: &str, node_type: &str, mime: &str) -> NodeThumb {
    let mut extension = basename.rsplit('.').next().unwrap_or("").to_string();
    if extension == basename {
        extension.clear();
    }
    if node_type == "directory" {
        return NodeThumb {
            icon: "folder",
            kind: "directory",
            extension,
        };
    }
    let (icon, kind) = if mime.contains("application/pdf") {
        ("file-pdf", "ppt")
    } else if matches!(
        mime,
        "application/vnd.oasis.opendocument.text"
            | "application/vnd.oasis.opendocument.presentation"
    ) {
        ("file-document", "document")
    } else if matches!(
        mime,
        "application/vnd.ms-excel"
            | "application/vnd.oasis.opendocument.spreadsheet"
            | "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"
    ) {
        ("file-sheets", "sheets")
    } else if matches!(
        mime,
        "application/vnd.ms-powerpoint" | "application/vnd.oasis.opendocument.presentation"
    ) {
        ("file-sheets", "ppt")
    } else {
        ("file-generic", "")
    };
    NodeThumb {
        icon,
        kind,
        extension,
    }
}

/// Parent directory, as `#webdav-go-back` computes it.
pub fn parent_folder(current: &str) -> String {
    if current.is_empty() || current == "/" {
        return "/".into();
    }
    let current = current.strip_suffix('/').unwrap_or(current);
    match current.rfind('/') {
        Some(index) => current[..=index].to_string(),
        None => String::new(),
    }
}

pub fn folder_is_root(current: &str) -> bool {
    current == "/"
}

/// Listing mime, or `mime.lookup(name)` when the listing has none.
/// An empty result is the same as a lookup miss: the upload preview then
/// applies the file whitelist.
pub fn listed_mime(node_mime: &str, name: &str) -> String {
    if !node_mime.is_empty() {
        node_mime.to_string()
    } else {
        crate::mime_from_name(name).unwrap_or("").to_string()
    }
}

fn text(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(|item| item.as_str())
        .unwrap_or("")
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn account(id: &str, name: &str, username: &str, server: &str) -> WebdavAccount {
        WebdavAccount {
            id: id.into(),
            username: username.into(),
            server_url: server.into(),
            name: name.into(),
        }
    }

    #[test]
    fn labels_drop_one_leading_scheme_and_keep_a_name() {
        assert_eq!(
            account_label("", "ada", "HTTPS://Files.Example/remote.php/webdav"),
            "ada@Files.Example/remote.php/webdav"
        );
        assert_eq!(
            account_label("", "ada", "http://files.example/dav"),
            "ada@files.example/dav"
        );
        assert_eq!(
            account_label("Notes", "ada", "https://files.example"),
            "Notes"
        );
        assert_eq!(
            strip_http_scheme("https://https://files.example"),
            "https://files.example"
        );
        assert_eq!(strip_http_scheme("files.example"), "files.example");
    }

    #[test]
    fn publication_docs_become_accounts_without_the_password() {
        let doc = json!({
            "_id": "AbC",
            "username": "ada",
            "server_url": "https://files.example/dav",
            "name": "",
            "password": "should-not-be-kept"
        });
        let account = webdav_account(&doc).unwrap();
        assert_eq!(account.id, "AbC");
        assert_eq!(account.label(), "ada@files.example/dav");
        assert!(!doc.get("password").unwrap().is_null());
        assert!(webdav_account(&json!({"username": "ada"})).is_none());
    }

    #[test]
    fn the_plus_menu_lists_add_server_then_each_distinct_account() {
        assert!(plus_entries(
            false,
            &[account("a", "Notes", "ada", "https://files.example")]
        )
        .is_empty());
        let rows = plus_entries(
            true,
            &[
                account("AbC", "Notes", "ada", "https://files.example"),
                account("def", "", "ada", "https://files.example/dav"),
                account("ghi", "Notes", "bea", "https://other.example"),
            ],
        );
        let ids: Vec<_> = rows.iter().map(|row| row.id.as_str()).collect();
        assert_eq!(
            ids,
            vec!["", "add-webdav", "webdav-upload-abc", "webdav-upload-def"]
        );
        assert_eq!(rows[0].label, "WebDAV");
        assert_eq!(rows[1].label, "Add Server");
        assert_eq!(rows[1].icon, "plus");
        assert_eq!(rows[2].label, "Notes");
        assert_eq!(rows[2].icon, "cloud-plus");
        assert_eq!(rows[3].label, "ada@files.example/dav");
        assert!(account_for_menu(
            &[account("AbC", "Notes", "ada", "https://files.example")],
            "webdav-upload-abc"
        )
        .is_some());
    }

    #[test]
    fn save_needs_the_setting_a_subscription_an_account_and_a_file() {
        assert!(show_save_action(true, true, true, true));
        assert!(!show_save_action(false, true, true, true));
        assert!(!show_save_action(true, false, true, true));
        assert!(!show_save_action(true, true, false, true));
        assert!(!show_save_action(true, true, true, false));
        assert!(message_has_file(&json!({"file": {"_id": "f1"}})));
        assert!(!message_has_file(&json!({"msg": "hi"})));
        assert!(!message_has_file(&json!({"file": null})));
        assert!(!message_has_file(&json!({"file": ""})));
    }

    #[test]
    fn save_uses_the_attachment_title_and_makes_the_link_absolute() {
        let message = json!({
            "file": {"_id": "f1", "name": "notes.txt"},
            "attachments": [{
                "title": "notes.txt",
                "title_link": "/file-upload/f1/notes.txt"
            }]
        });
        let target = save_target(&message).unwrap();
        assert_eq!(target.name, "notes.txt");
        assert_eq!(
            absolute_url("https://chat.example/", &target.link),
            "https://chat.example/file-upload/f1/notes.txt"
        );
        assert_eq!(
            absolute_url("https://chat.example", "https://cdn.example/notes.txt"),
            "https://cdn.example/notes.txt"
        );
        assert!(same_server(
            "https://chat.example",
            "https://chat.example/file-upload/f1/notes.txt"
        ));
        assert!(!same_server(
            "https://chat.example",
            "https://cdn.example/notes.txt"
        ));
        let untitled = json!({
            "attachments": [{ "title_link": "/file-upload/f1/photo.png" }]
        });
        assert_eq!(save_target(&untitled).unwrap().name, "photo.png");
        assert!(save_target(&json!({"file": {"_id": "f1"}})).is_none());
    }

    #[test]
    fn the_add_form_requires_url_username_and_password() {
        let draft = AccountDraft {
            name: String::new(),
            server_url: "https://files.example".into(),
            username: "ada".into(),
            pass: "secret".into(),
        };
        assert!(!account_gaps(&draft).any());
        let missing = AccountDraft {
            name: "Notes".into(),
            server_url: String::new(),
            username: String::new(),
            pass: String::new(),
        };
        let gaps = account_gaps(&missing);
        assert!(gaps.server_url && gaps.username && gaps.pass);
        assert_eq!(
            add_account_params(&draft),
            json!([{
                "name": "",
                "serverURL": "https://files.example",
                "username": "ada",
                "pass": "secret"
            }])
        );
        assert_eq!(remove_account_params("abc"), json!(["abc"]));
    }

    #[test]
    fn method_replies_keep_the_i18n_key() {
        assert_eq!(
            read_add(&json!({"success": true, "message": "webdav-account-saved"})).unwrap(),
            "webdav-account-saved"
        );
        assert_eq!(
            read_add(&json!({"success": false, "message": "could-not-access-webdav"})).unwrap_err(),
            "could-not-access-webdav"
        );
        assert_eq!(
            read_add(&json!({"success": false})).unwrap_err(),
            "unknown-write-error"
        );
        assert!(read_upload(&json!({"success": true})).is_ok());
        assert_eq!(
            read_upload(&json!({"success": false, "message": "error-invalid-account"}))
                .unwrap_err(),
            "error-invalid-account"
        );
    }

    #[test]
    fn file_bytes_round_trip_as_ejson_binary() {
        let params = upload_file_params("abc", b"hi", "notes.txt");
        assert_eq!(params[0], "abc");
        assert_eq!(params[2], "notes.txt");
        assert_eq!(decode_ejson_binary(&params[1]).unwrap(), b"hi");
        let reply = json!({"success": true, "data": ejson_binary(b"hi")});
        assert_eq!(read_file_bytes(&reply).unwrap(), b"hi");
        assert!(read_file_bytes(&json!({"success": false, "message": "x"})).is_none());
        assert!(read_file_bytes(&json!({"success": true})).is_none());
        assert_eq!(list_params("abc", "/docs/"), json!(["abc", "/docs/"]));
    }

    #[test]
    fn folders_walk_to_the_parent_and_files_pick_an_icon() {
        assert_eq!(parent_folder("/"), "/");
        assert_eq!(parent_folder(""), "/");
        assert_eq!(parent_folder("/docs"), "/");
        assert_eq!(parent_folder("/docs/"), "/");
        assert_eq!(parent_folder("/docs/a"), "/docs/");
        assert_eq!(parent_folder("/docs/a/"), "/docs/");
        assert_eq!(parent_folder("docs"), "");
        assert!(folder_is_root("/"));
        assert!(!folder_is_root("/docs"));

        let pdf = node_thumb("notes.pdf", "file", "application/pdf");
        assert_eq!(pdf.icon, "file-pdf");
        assert_eq!(pdf.kind, "ppt");
        assert_eq!(pdf.extension, "pdf");
        let charset = node_thumb("notes.pdf", "file", "application/pdf; charset=binary");
        assert_eq!(charset.icon, "file-pdf");
        let presentation = node_thumb(
            "deck.odp",
            "file",
            "application/vnd.oasis.opendocument.presentation",
        );
        assert_eq!(presentation.icon, "file-document");
        assert_eq!(presentation.kind, "document");
        let sheet = node_thumb("book.xlsx", "file", "application/vnd.ms-excel");
        assert_eq!(sheet.icon, "file-sheets");
        assert_eq!(sheet.kind, "sheets");
        let slides = node_thumb("deck.ppt", "file", "application/vnd.ms-powerpoint");
        assert_eq!(slides.kind, "ppt");
        let folder = node_thumb("Photos", "directory", "");
        assert_eq!(folder.icon, "folder");
        assert_eq!(folder.extension, "");
        let plain = node_thumb("notes.txt", "file", "text/plain");
        assert_eq!(plain.icon, "file-generic");
        assert_eq!(plain.extension, "txt");
        let hidden = node_thumb(".hidden", "file", "");
        assert_eq!(hidden.extension, "hidden");

        let listed = read_list(&json!({
            "success": true,
            "data": [{
                "filename": "/docs/notes.txt",
                "basename": "notes.txt",
                "lastmod": "Wed, 01 Jan 2020 00:00:00 GMT",
                "type": "file",
                "mime": "text/plain"
            }]
        }))
        .unwrap();
        assert_eq!(listed[0].basename, "notes.txt");
        assert_eq!(
            get_file_params("abc", &listed[0].raw)[1]["filename"],
            "/docs/notes.txt"
        );
        assert_eq!(
            read_list(&json!({"success": false, "message": "could-not-access-webdav"}))
                .unwrap_err(),
            "could-not-access-webdav"
        );
        assert_eq!(listed_mime("text/plain", "notes.txt"), "text/plain");
        assert_eq!(listed_mime("", "notes.txt"), "text/plain");
        assert_eq!(listed_mime("", "no-extension"), "");
    }
}
