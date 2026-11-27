//! Administration → Apps from Rocket.Chat 0.74.3.
//!
//! `apps/is-enabled` chooses the what-is-it page or the marketplace.
//! The list is `apps.js`: marketplace `https://marketplace.rocket.chat/v1`
//! at `marketplaceApiVersion` `1.4.0` (`@rocket.chat/apps-engine` in 0.74.3),
//! plus `GET /api/apps`. Install posts `{ url }` to `/api/apps/` or
//! `/api/apps/:id`. Manage is `appManage.js`: status, delete, settings, apis.
//! Logs are `appLogs.js`.

use serde_json::{json, Value};

use crate::admin_pages::js_parse_int;

pub const MARKETPLACE: &str = "https://marketplace.rocket.chat";
pub const MARKETPLACE_VERSION: &str = "1.4.0";

/// Hardcoded copy in `appWhatIsIt.html` (`occured` is the 0.74.3 spelling).
pub const PAGE_ERROR: &str = "Sadly, an error has occured while loading this page.";

const ENABLED: &[&str] = &["auto_enabled", "manually_enabled"];

pub fn marketplace_list_url() -> String {
    format!("{MARKETPLACE}/v1/apps?version={MARKETPLACE_VERSION}")
}

pub fn marketplace_categories_url() -> String {
    format!("{MARKETPLACE}/v1/categories")
}

pub fn marketplace_versions_url(id: &str) -> String {
    format!("{MARKETPLACE}/v1/apps/{id}?version={MARKETPLACE_VERSION}")
}

pub fn marketplace_download_url(id: &str, version: &str) -> String {
    format!("{MARKETPLACE}/v1/apps/{id}/download/{version}")
}

pub fn enabled_status(status: &str) -> bool {
    ENABLED.contains(&status)
}

pub fn status_label_key(status: &str) -> String {
    format!("App_status_{status}")
}

/// `POST /api/apps/:id/status`. Activate is `manually_enabled`.
pub fn status_body(activate: bool) -> Value {
    json!({
        "status": if activate { "manually_enabled" } else { "manually_disabled" },
    })
}

/// Marketplace rows are `{ latest }`. A flat app object is wrapped the same way
/// `getInstalledApps` wraps `data.apps`.
pub fn as_latest_list(value: &Value) -> Vec<Value> {
    let Some(items) = value.as_array() else {
        return Vec::new();
    };
    items
        .iter()
        .map(|item| {
            if item.get("latest").is_some() {
                item.clone()
            } else {
                json!({ "latest": item })
            }
        })
        .collect()
}

pub fn wrap_installed(apps: &[Value]) -> Vec<Value> {
    apps.iter().map(|app| json!({ "latest": app })).collect()
}

fn latest(app: &Value) -> &Value {
    app.get("latest").unwrap_or(app)
}

fn latest_id(app: &Value) -> String {
    text(latest(app), "id")
}

/// Sets `latest._installed` from the installed ids. The install button is
/// `searchType == marketplace && _installed === false`.
pub fn tag_installed(apps: &mut [Value], installed: &[Value]) {
    let ids: Vec<String> = installed.iter().map(latest_id).collect();
    for app in apps {
        let id = latest_id(app);
        let installed = ids.iter().any(|known| known == &id);
        if let Some(obj) = app
            .get_mut("latest")
            .and_then(|value| value.as_object_mut())
        {
            obj.insert("_installed".into(), json!(installed));
        }
    }
}

pub fn show_download(marketplace: bool, app: &Value) -> bool {
    marketplace
        && latest(app)
            .get("_installed")
            .and_then(|value| value.as_bool())
            == Some(false)
}

/// Case-sensitive column sort. Descending is the reverse of ascending.
/// The 0.74.3 comparator returns `1` for every pair while inverted, so it
/// does not reverse; this client sorts the column both ways.
pub fn sort_apps(apps: &mut [Value], column: &str, desc: bool) {
    apps.sort_by(|left, right| {
        let order = column_text(left, column).cmp(&column_text(right, column));
        if desc {
            order.reverse()
        } else {
            order
        }
    });
}

fn column_text(app: &Value, column: &str) -> String {
    js_text(latest(app).get(column).unwrap_or(&Value::Null))
}

fn js_text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Number(number) => number.to_string(),
        Value::Bool(flag) => flag.to_string(),
        Value::Array(items) => items.iter().map(js_text).collect::<Vec<_>>().join(","),
        Value::Null => String::new(),
        _ => String::new(),
    }
}

/// `name.toLowerCase().includes(search)`.
pub fn name_matches(app: &Value, search: &str) -> bool {
    let name = text(latest(app), "name").to_lowercase();
    name.contains(&search.to_lowercase())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppRow {
    pub id: String,
    pub name: String,
    pub author: String,
    pub categories: String,
    pub summary: String,
    pub description: String,
    pub installed: bool,
    pub offer_install: bool,
}

pub fn app_row(app: &Value, marketplace: bool) -> AppRow {
    let latest = latest(app);
    let summary = text(latest, "summary");
    let description = text(latest, "description");
    AppRow {
        id: text(latest, "id"),
        name: text(latest, "name"),
        author: text_path(latest, "/author/name"),
        categories: js_text(latest.get("categories").unwrap_or(&Value::Null)),
        summary: if summary.is_empty() {
            description.clone()
        } else {
            summary.clone()
        },
        description: if summary.is_empty() {
            String::new()
        } else {
            description
        },
        installed: latest.get("_installed").and_then(|value| value.as_bool()) == Some(true),
        offer_install: show_download(marketplace, app),
    }
}

/// Highest `version` in a marketplace detail payload. An array is what
/// `appManage.js` sorts with `semver`. An object with `version` is that app.
pub fn highest_version(value: &Value) -> Option<Value> {
    if let Some(items) = value.as_array() {
        let mut best: Option<Value> = None;
        for item in items {
            let version = item
                .get("version")
                .and_then(|value| value.as_str())
                .unwrap_or("");
            let replace = match &best {
                None => true,
                Some(current) => semver_gt(
                    version,
                    current
                        .get("version")
                        .and_then(|value| value.as_str())
                        .unwrap_or(""),
                ),
            };
            if replace {
                best = Some(item.clone());
            }
        }
        return best;
    }
    if value.get("version").is_some() {
        return Some(value.clone());
    }
    value.get("latest").cloned()
}

/// Local app wins. `installed` is set, categories come from the marketplace,
/// and `newVersion` is set when the remote version is greater.
pub fn manage_app(local: Option<&Value>, remote: Option<&Value>) -> Value {
    if let Some(local) = local {
        let mut app = local.clone();
        if let Some(obj) = app.as_object_mut() {
            obj.insert("installed".into(), json!(true));
            if let Some(remote) = remote {
                if let Some(categories) = remote.get("categories") {
                    obj.insert("categories".into(), categories.clone());
                }
                let remote_version = remote
                    .get("version")
                    .and_then(|value| value.as_str())
                    .unwrap_or("");
                let local_version = obj
                    .get("version")
                    .and_then(|value| value.as_str())
                    .unwrap_or("");
                if semver_gt(remote_version, local_version) {
                    obj.insert("newVersion".into(), json!(remote_version));
                }
            }
        }
        app
    } else {
        remote.cloned().unwrap_or(Value::Null)
    }
}

/// `semver.gt`. A version that does not parse is not greater.
pub fn semver_gt(left: &str, right: &str) -> bool {
    match (Semver::parse(left), Semver::parse(right)) {
        (Some(left), Some(right)) => left.cmp(&right) == std::cmp::Ordering::Greater,
        _ => false,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Semver {
    numbers: Vec<u64>,
    pre: Vec<Id>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Id {
    Num(u64),
    Text(String),
}

impl Semver {
    fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        if text.is_empty() {
            return None;
        }
        let (core, pre) = text.split_once('-').unwrap_or((text, ""));
        if core.is_empty() || !core.chars().all(|ch| ch.is_ascii_digit() || ch == '.') {
            return None;
        }
        let numbers: Vec<u64> = core
            .split('.')
            .map(|part| part.parse().ok())
            .collect::<Option<_>>()?;
        if numbers.is_empty() {
            return None;
        }
        let pre = if pre.is_empty() {
            Vec::new()
        } else {
            pre.split('.')
                .map(|part| {
                    if !part.is_empty() && part.chars().all(|ch| ch.is_ascii_digit()) {
                        Id::Num(part.parse().unwrap_or(0))
                    } else {
                        Id::Text(part.to_string())
                    }
                })
                .collect()
        };
        Some(Self { numbers, pre })
    }
}

impl Ord for Semver {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        let len = self.numbers.len().max(other.numbers.len());
        for index in 0..len {
            let left = self.numbers.get(index).copied().unwrap_or(0);
            let right = other.numbers.get(index).copied().unwrap_or(0);
            if left != right {
                return left.cmp(&right);
            }
        }
        match (self.pre.is_empty(), other.pre.is_empty()) {
            (true, false) => std::cmp::Ordering::Greater,
            (false, true) => std::cmp::Ordering::Less,
            _ => self.pre.cmp(&other.pre),
        }
    }
}

impl PartialOrd for Semver {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Id {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        match (self, other) {
            (Id::Num(left), Id::Num(right)) => left.cmp(right),
            (Id::Num(_), Id::Text(_)) => std::cmp::Ordering::Less,
            (Id::Text(_), Id::Num(_)) => std::cmp::Ordering::Greater,
            (Id::Text(left), Id::Text(right)) => left.cmp(right),
        }
    }
}

impl PartialOrd for Id {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

/// `i18nPlaceholder || ' '`, and `value` falls back to `packageValue`.
/// Hidden settings are omitted. Object key order is kept.
pub fn morph_settings(body: &Value) -> Vec<Value> {
    let map = body
        .get("settings")
        .and_then(|value| value.as_object())
        .or_else(|| body.as_object());
    let Some(map) = map else {
        return Vec::new();
    };
    map.values()
        .filter(|setting| setting.get("hidden").and_then(|value| value.as_bool()) != Some(true))
        .map(|setting| {
            let mut setting = setting.clone();
            if let Some(obj) = setting.as_object_mut() {
                let placeholder = obj
                    .get("i18nPlaceholder")
                    .and_then(|value| value.as_str())
                    .unwrap_or("");
                if placeholder.is_empty() {
                    obj.insert("i18nPlaceholder".into(), json!(" "));
                }
                let value = match obj.get("value") {
                    Some(value) if !value.is_null() => value.clone(),
                    _ => obj.get("packageValue").cloned().unwrap_or(Value::Null),
                };
                obj.insert("value".into(), value.clone());
                obj.insert("oldValue".into(), value);
                obj.insert("hasChanged".into(), json!(false));
            }
            setting
        })
        .collect()
}

/// String, password, int, and color inputs trim. `int` is `parseInt`.
/// `code` keeps the editor text, including surrounding space.
pub fn set_setting_text(setting: &mut Value, raw: &str) {
    let kind = setting
        .get("type")
        .and_then(|value| value.as_str())
        .unwrap_or("");
    let value = if kind == "code" {
        json!(raw)
    } else {
        let trimmed = raw.trim();
        match kind {
            "int" => match js_parse_int(trimmed) {
                Some(number) => json!(number),
                None => Value::Null,
            },
            "boolean" => json!(trimmed == "1"),
            _ => json!(trimmed),
        }
    };
    write_setting(setting, value);
}

pub fn set_setting_bool(setting: &mut Value, on: bool) {
    write_setting(setting, json!(on));
}

pub fn set_setting_choice(setting: &mut Value, key: &str) {
    write_setting(setting, json!(key));
}

fn write_setting(setting: &mut Value, value: Value) {
    let changed = setting.get("oldValue") != Some(&value);
    if let Some(obj) = setting.as_object_mut() {
        obj.insert("value".into(), value);
        obj.insert("hasChanged".into(), json!(changed));
    }
}

pub fn changed_app_settings(settings: &[Value]) -> Vec<Value> {
    settings
        .iter()
        .filter(|setting| setting.get("hasChanged").and_then(|value| value.as_bool()) == Some(true))
        .cloned()
        .collect()
}

pub fn apply_saved(settings: &mut [Value], updated: &[Value]) {
    for saved in updated {
        let Some(id) = saved.get("id").and_then(|value| value.as_str()) else {
            continue;
        };
        let Some(value) = saved.get("value") else {
            continue;
        };
        if let Some(setting) = settings
            .iter_mut()
            .find(|setting| text(setting, "id") == id)
        {
            if let Some(obj) = setting.as_object_mut() {
                obj.insert("value".into(), value.clone());
                obj.insert("oldValue".into(), value.clone());
            }
        }
    }
    for setting in settings.iter_mut() {
        if let Some(obj) = setting.as_object_mut() {
            obj.insert("hasChanged".into(), json!(false));
        }
    }
}

/// `apps/` for a new install. `apps/:id` when `newVersion` is set (an update)
/// or the install page was opened to update that id.
pub fn install_api_path(update_id: &str) -> String {
    if update_id.is_empty() {
        "/api/apps/".into()
    } else {
        format!("/api/apps/{update_id}")
    }
}

pub fn install_body(url: &str) -> Value {
    json!({ "url": url })
}

/// Navigates to the app when the result has an id and no compiler error.
/// A missing `compilerErrors` array stays on the page (the 0.74.3 `.length` throws).
pub fn installed_id(result: &Value) -> Option<String> {
    let errors = result.get("compilerErrors")?.as_array()?;
    let status = result
        .pointer("/app/status")
        .and_then(|value| value.as_str())
        .unwrap_or("");
    if !errors.is_empty() || status == "compiler_error" {
        return None;
    }
    let id = result.pointer("/app/id").and_then(|value| value.as_str())?;
    if id.is_empty() {
        None
    } else {
        Some(id.to_string())
    }
}

pub fn compiler_note(result: &Value) -> String {
    let Some(errors) = result
        .get("compilerErrors")
        .and_then(|value| value.as_array())
    else {
        return String::new();
    };
    let lines: Vec<String> = errors
        .iter()
        .map(|error| {
            error
                .get("message")
                .or_else(|| error.get("error"))
                .and_then(|value| value.as_str())
                .map(str::to_string)
                .unwrap_or_else(|| error.to_string())
        })
        .collect();
    if lines.is_empty() {
        result
            .pointer("/app/status")
            .and_then(|value| value.as_str())
            .unwrap_or("")
            .to_string()
    } else {
        lines.join("\n")
    }
}

/// A `.zip` file is `application/zip`, which is what the file input reports.
pub fn zip_file(name: &str, mime: &str) -> bool {
    mime == "application/zip" || name.to_ascii_lowercase().ends_with(".zip")
}

pub fn support_is_email(value: &str) -> bool {
    let Some((user, host)) = value.split_once('@') else {
        return false;
    };
    !user.is_empty()
        && !user.contains(' ')
        && host.contains('.')
        && !host.starts_with('.')
        && !host.ends_with('.')
        && !value.contains(' ')
}

/// `Utilities.curl` joined with spaces. `newLine` is the token `\\\n   `.
pub fn curl_line(method: &str, url: &str, example: &Value) -> String {
    let mut cmd = vec!["curl".to_string(), "-X".into(), method.to_uppercase()];
    let mut rendered = url.to_string();
    if let Some(params) = example.get("params").and_then(|value| value.as_object()) {
        for (key, value) in params {
            rendered = rendered.replace(&format!(":{key}"), &js_text(value));
        }
    }
    if let Some(query) = example.get("query").and_then(|value| value.as_object()) {
        let query = query
            .iter()
            .map(|(key, value)| format!("{key}={}", js_text(value)))
            .collect::<Vec<_>>()
            .join("&");
        if !query.is_empty() {
            rendered.push('?');
            rendered.push_str(&query);
        }
    }
    cmd.push(rendered);
    let new_line = "\\\n   ";
    let mut header_keys = Vec::new();
    if let Some(headers) = example.get("headers").and_then(|value| value.as_object()) {
        for (key, value) in headers {
            let key = key.to_lowercase();
            let val = js_text(value);
            header_keys.push(key.clone());
            cmd.push(new_line.into());
            cmd.push("-H".into());
            let header = if val.is_empty() {
                format!("\"{key};\"")
            } else {
                format!("\"{key}: {val}\"")
            };
            cmd.push(header);
        }
    }
    if let Some(content) = example.get("content") {
        if !content.is_null() {
            let body = if content.is_object() || content.is_array() {
                if !header_keys.iter().any(|key| key == "content-type") {
                    cmd.push(new_line.into());
                    cmd.push("-H".into());
                    cmd.push("\"content-type: application/json\"".into());
                }
                content.to_string()
            } else {
                js_text(content)
            };
            cmd.push(new_line.into());
            cmd.push("--data-binary".into());
            cmd.push(format!("'{body}'"));
        }
    }
    cmd.join(" ")
}

pub fn api_url(server: &str, computed: &str) -> String {
    if computed.starts_with("http://") || computed.starts_with("https://") {
        return computed.to_string();
    }
    let server = server.trim().trim_end_matches('/');
    let path = computed.trim_start_matches('/');
    if server.is_empty() {
        format!("/{path}")
    } else {
        format!("{server}/{path}")
    }
}

pub fn methods_label(methods: &Value) -> String {
    methods
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|value| value.as_str())
                .map(|value| value.to_uppercase())
                .collect::<Vec<_>>()
                .join("|")
        })
        .unwrap_or_default()
}

/// Pretty JSON, with the `\\n` sequences `jsonStringify` turns into breaks
/// left as real newlines in the text.
pub fn log_args(args: &Value) -> String {
    if args.is_null() {
        return String::new();
    }
    let text = if args.is_string() {
        args.as_str().unwrap_or("").to_string()
    } else {
        serde_json::to_string_pretty(args).unwrap_or_default()
    };
    text.replace("\\\\n", "\n")
}

fn text(doc: &Value, key: &str) -> String {
    doc.get(key)
        .and_then(|value| value.as_str())
        .unwrap_or("")
        .to_string()
}

fn text_path(doc: &Value, path: &str) -> String {
    doc.pointer(path)
        .and_then(|value| value.as_str())
        .unwrap_or("")
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marketplace_urls_use_the_0743_engine_version() {
        assert_eq!(
            marketplace_list_url(),
            "https://marketplace.rocket.chat/v1/apps?version=1.4.0"
        );
        assert_eq!(
            marketplace_download_url("abc", "1.2.3"),
            "https://marketplace.rocket.chat/v1/apps/abc/download/1.2.3"
        );
        assert!(enabled_status("auto_enabled"));
        assert!(enabled_status("manually_enabled"));
        assert!(!enabled_status("manually_disabled"));
        assert_eq!(status_body(true)["status"], "manually_enabled");
        assert_eq!(status_body(false)["status"], "manually_disabled");
    }

    #[test]
    fn list_tags_installed_apps_and_sorts_by_name() {
        let mut market = as_latest_list(&json!([
            {"latest": {"id": "b", "name": "Beta", "categories": ["Tools"]}},
            {"latest": {"id": "a", "name": "Alpha", "summary": "Short", "description": "Long", "author": {"name": "Ada"}}}
        ]));
        let installed = wrap_installed(&[json!({"id": "b", "name": "Beta"})]);
        tag_installed(&mut market, &installed);
        assert!(!show_download(true, &market[0]));
        assert_eq!(market[0]["latest"]["_installed"], true);
        assert_eq!(market[1]["latest"]["_installed"], false);
        assert!(show_download(true, &market[1]));
        assert!(!show_download(false, &market[1]));
        sort_apps(&mut market, "name", false);
        assert_eq!(latest_id(&market[0]), "a");
        sort_apps(&mut market, "name", true);
        assert_eq!(latest_id(&market[0]), "b");
        let row = app_row(&market[1], true);
        assert_eq!(row.name, "Alpha");
        assert_eq!(row.author, "Ada");
        assert_eq!(row.summary, "Short");
        assert_eq!(row.description, "Long");
        assert!(name_matches(&market[1], "alp"));
        assert!(!name_matches(&market[1], "zzz"));
    }

    #[test]
    fn semver_orders_releases_above_prereleases() {
        assert!(semver_gt("1.2.0", "1.1.9"));
        assert!(!semver_gt("1.0.0", "1.0.0"));
        assert!(semver_gt("1.0.0", "1.0.0-beta"));
        assert!(semver_gt("1.0.0-beta.2", "1.0.0-beta.1"));
        assert!(semver_gt("1.0.0-beta", "1.0.0-alpha"));
        assert!(!semver_gt("nope", "1.0.0"));
    }

    #[test]
    fn manage_marks_an_update_and_settings_track_changes() {
        let remote = highest_version(&json!([
            {"version": "1.0.0", "categories": ["Old"]},
            {"version": "1.2.0", "categories": ["Tools"]}
        ]))
        .unwrap();
        assert_eq!(remote["version"], "1.2.0");
        let app = manage_app(
            Some(&json!({"id": "a", "version": "1.0.0", "name": "Demo"})),
            Some(&remote),
        );
        assert_eq!(app["installed"], true);
        assert_eq!(app["newVersion"], "1.2.0");
        assert_eq!(app["categories"][0], "Tools");
        let only_remote = manage_app(None, Some(&json!({"id": "a", "version": "1.2.0"})));
        assert!(only_remote.get("installed").is_none());

        let mut settings = morph_settings(&json!({
            "settings": {
                "token": {"id": "token", "type": "string", "value": null, "packageValue": "x", "i18nPlaceholder": ""},
                "limit": {"id": "limit", "type": "int", "value": 2},
                "secret": {"id": "secret", "type": "string", "hidden": true, "value": "no"}
            }
        }));
        assert_eq!(settings.len(), 2);
        let token = settings.iter().find(|item| item["id"] == "token").unwrap();
        assert_eq!(token["value"], "x");
        assert_eq!(token["i18nPlaceholder"], " ");
        assert_eq!(token["hasChanged"], false);
        let limit = settings
            .iter_mut()
            .find(|item| item["id"] == "limit")
            .unwrap();
        set_setting_text(limit, " 15px");
        assert_eq!(limit["value"], 15);
        assert_eq!(limit["hasChanged"], true);
        let token = settings
            .iter_mut()
            .find(|item| item["id"] == "token")
            .unwrap();
        set_setting_bool(token, true);
        assert_eq!(changed_app_settings(&settings).len(), 2);
        apply_saved(&mut settings, &[json!({"id": "limit", "value": 15})]);
        let limit = settings.iter().find(|item| item["id"] == "limit").unwrap();
        assert_eq!(limit["oldValue"], 15);
        assert_eq!(limit["hasChanged"], false);
    }

    #[test]
    fn install_path_and_compiler_errors_stay_on_the_page() {
        assert_eq!(install_api_path(""), "/api/apps/");
        assert_eq!(install_api_path("abc"), "/api/apps/abc");
        assert_eq!(
            install_body("https://example/a.zip")["url"],
            "https://example/a.zip"
        );
        let ok = json!({"app": {"id": "abc", "status": "initialized"}, "compilerErrors": []});
        assert_eq!(installed_id(&ok).as_deref(), Some("abc"));
        let bad = json!({"app": {"id": "abc", "status": "compiler_error"}, "compilerErrors": []});
        assert!(installed_id(&bad).is_none());
        let noted = json!({"compilerErrors": [{"message": "bad token"}], "app": {"status": "compiler_error"}});
        assert_eq!(compiler_note(&noted), "bad token");
        assert!(installed_id(&json!({"app": {"id": "abc"}})).is_none());
        assert!(zip_file("Demo.ZIP", ""));
        assert!(zip_file("demo.bin", "application/zip"));
        assert!(!zip_file("demo.txt", "text/plain"));
    }

    #[test]
    fn curl_matches_utilities_and_mail_is_detected() {
        let line = curl_line(
            "post",
            "https://chat.example/api/apps/abc/:path",
            &json!({
                "params": {"path": "run"},
                "query": {"q": "1"},
                "content": {"ok": true}
            }),
        );
        assert_eq!(
            line,
            "curl -X POST https://chat.example/api/apps/abc/run?q=1 \\\n    -H \"content-type: application/json\" \\\n    --data-binary '{\"ok\":true}'"
        );
        assert!(support_is_email("ada@example.com"));
        assert!(!support_is_email("https://example.com"));
        assert_eq!(
            api_url("https://chat.example/", "/api/apps/x"),
            "https://chat.example/api/apps/x"
        );
        assert_eq!(methods_label(&json!(["get", "post"])), "GET|POST");
        assert_eq!(log_args(&json!({"a": 1})), "{\n  \"a\": 1\n}");
        assert_eq!(log_args(&Value::Null), "");
    }
}
