//! Iframe login from Rocket.Chat 0.74.3.
//!
//! `packages/rocketchat-ui-utils/client/lib/IframeLogin.js` reads four public
//! settings (`packages/rocketchat-iframe-login/server/iframe_rocketchat.js`):
//! `Accounts_iframe_enabled` (default false), `Accounts_iframe_url`,
//! `Accounts_Iframe_api_url`, and `Accounts_Iframe_api_method` (default POST).
//!
//! When those are set and `Accounts._storedLoginToken()` is empty, `tryLogin`
//! calls `HTTP.call(apiMethod, apiUrl)` with `xhr.withCredentials = true`.
//! A `loginToken` in the JSON is `Meteor.loginWithToken` (accounts-base
//! 1.4.3), which posts `{ resume }`. A `token` is
//! `Accounts.callLoginMethod({ iframe: true, token })`. REST
//! `loginCompatibility` forwards either object because it has no `password`.
//! The `{ loginToken }` body is a different handler (`login_token_server.js`)
//! and is not what this field uses.
//!
//! No token, or a rejected login, sets `reactiveIframeUrl` to the iframe page.
//! On a desktop user agent (`Electron` in `navigator.userAgent`) that URL
//! gains `?client=electron` or `&client=electron`. `main.html` then replaces
//! the login layout with `<iframe src="{{iframeUrl}}">`. The page talks back
//! with `window.postMessage` (`try-iframe-login` at `iframe_client.js:20`,
//! `login-with-token` at `:31`). Electron 2.17.11 receives that inside the
//! webview (`src/scripts/webview.js:77`). `rocketchat://auth` is registered
//! (`src/main.js:20`) but `servers.js:14` drops `token` and `userId`, so the
//! deep link does not log in. This client has no web view and does not open
//! the page.
//!
//! Logout wraps `Accounts._unstoreLoginToken` and calls `tryLogin` again.

use serde_json::{json, Value};

const ENABLED: &str = "Accounts_iframe_enabled";
const PAGE: &str = "Accounts_iframe_url";
const API: &str = "Accounts_Iframe_api_url";
const METHOD: &str = "Accounts_Iframe_api_method";

/// The four public iframe settings, with the defaults from `settings.add`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IframeSettings {
    pub enabled: bool,
    pub page_url: String,
    pub api_url: String,
    pub api_method: String,
}

/// When `tryLogin` is allowed to run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IframeMoment {
    /// The `Tracker.autorun` in `IframeLogin`. A stored login token skips it.
    Startup { stored_login_token: bool },
    /// The `_unstoreLoginToken` wrapper. It does not look at the stored token.
    Logout,
}

/// Why the full-window iframe cannot finish outside a web view.
///
/// `iframe_client.js:20` listens for `try-iframe-login` and `:31` for
/// `login-with-token`. Both are `window.postMessage` from the frame to the
/// Rocket.Chat window. Electron 2.17.11 hosts that window in a webview
/// (`src/scripts/webview.js:77`). The `rocketchat:` protocol
/// (`src/main.js:20`, `deepLinks.js:34`) reaches `servers.js:14`, which
/// keeps the host and drops `token` and `userId`.
pub const IFRAME_PAGE_BLOCK: &str = "try-iframe-login and login-with-token are window.postMessage (packages/rocketchat-iframe-login/client/iframe_client.js:20); Electron 2.17.11 receives them in the webview (src/scripts/webview.js:77), and rocketchat://auth drops the token (src/scripts/servers.js:14)";

/// What the API JSON means for the login method. `EmbedOnly` is the iframe
/// page. Nothing here is a system-browser URL.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IframeApiOutcome {
    Login {
        body: Value,
        /// Shown when `loginWithToken` fails. Not opened in the system browser.
        embed_if_rejected: String,
    },
    EmbedOnly {
        url: String,
        /// [`IFRAME_PAGE_BLOCK`]. The page is not opened.
        reason: &'static str,
    },
}

/// `GET /api/v1/settings.public` for the four iframe ids.
pub fn iframe_settings_path() -> String {
    let query = json!({ "_id": { "$in": [ENABLED, PAGE, API, METHOD] } }).to_string();
    format!(
        "/api/v1/settings.public?count=4&query={}",
        percent_encode(&query)
    )
}

/// Missing rows use the registered defaults. A present non-string is not the
/// default: `settings.get` would hand that value to the truthiness checks.
pub fn iframe_settings_from_public(body: &Value) -> IframeSettings {
    IframeSettings {
        enabled: setting_bool(body, ENABLED),
        page_url: setting_string(body, PAGE).unwrap_or_default(),
        api_url: setting_string(body, API).unwrap_or_default(),
        api_method: setting_string(body, METHOD).unwrap_or_else(|| "POST".to_string()),
    }
}

/// `tryLogin` returns immediately unless enabled and the three strings are set.
/// JavaScript truthiness: only `""` is empty. A string of spaces still runs.
pub fn try_login_ready(settings: &IframeSettings) -> bool {
    settings.enabled
        && !settings.page_url.is_empty()
        && !settings.api_url.is_empty()
        && !settings.api_method.is_empty()
}

pub fn should_try_login(settings: &IframeSettings, moment: IframeMoment) -> bool {
    if !try_login_ready(settings) {
        return false;
    }
    match moment {
        IframeMoment::Startup { stored_login_token } => !stored_login_token,
        IframeMoment::Logout => true,
    }
}

/// `iframeUrl.indexOf('?')` chooses `?` or `&`, then `client=electron` is
/// appended when the user agent contains `Electron`. This is the desktop
/// client, so the suffix is always applied. A `?` inside the hash still
/// counts, matching `indexOf` on the whole string.
pub fn electron_page_url(page_url: &str) -> String {
    let separator = if page_url.contains('?') { '&' } else { '?' };
    format!("{page_url}{separator}client=electron")
}

/// Absolute `http(s)` URLs are used as stored. A path is resolved against the
/// Rocket.Chat origin, which is what `HTTP.call` does with a relative URL.
/// Any other string is not requested.
pub fn api_endpoint(server: &str, api_url: &str) -> Option<String> {
    if api_url.starts_with("https://") || api_url.starts_with("http://") {
        return Some(api_url.to_string());
    }
    if let Some(path) = api_url.strip_prefix('/') {
        let base = server.trim().trim_end_matches('/');
        if base.starts_with("https://") || base.starts_with("http://") {
            return Some(format!("{base}/{path}"));
        }
    }
    None
}

/// `result.data.loginToken` wins, then `result.data.token`. Both must be
/// non-empty strings: the Meteor check is truthy, and the server
/// `check(token, String)` rejects anything else. `loginToken` becomes
/// `{ resume }` (`Meteor.loginWithToken`). `token` becomes
/// `{ iframe: true, token }`.
pub fn login_body(data: Option<&Value>) -> Option<Value> {
    let obj = data?.as_object()?;
    if let Some(token) = non_empty_str(obj.get("loginToken")) {
        return Some(json!({ "resume": token }));
    }
    if let Some(token) = non_empty_str(obj.get("token")) {
        return Some(json!({ "iframe": true, "token": token }));
    }
    None
}

pub fn classify_api_body(page_url: &str, data: Option<&Value>) -> IframeApiOutcome {
    let embed = electron_page_url(page_url);
    match login_body(data) {
        Some(body) => IframeApiOutcome::Login {
            body,
            embed_if_rejected: embed,
        },
        None => IframeApiOutcome::EmbedOnly {
            url: embed,
            reason: IFRAME_PAGE_BLOCK,
        },
    }
}

/// `HTTP.call` with `withCredentials`. `jar_cookie` is the cookie jar's
/// `Cookie` header for this host. `None` or `""` sends no `Cookie` header.
/// This client has no jar, so callers pass `None` rather than inventing
/// `rc_uid` / `rc_token`. A non-JSON body is `None`: Meteor leaves
/// `result.data` as a string, and `.token` on that string is unset.
pub fn call_iframe_api(method: &str, url: &str, jar_cookie: Option<&str>) -> Option<Value> {
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return None;
    }
    let method = normalized_method(method)?;
    let client = reqwest::blocking::Client::builder()
        .timeout(std::time::Duration::from_secs(30))
        .build()
        .ok()?;
    let mut request = client.request(method, url);
    if let Some(cookie) = jar_cookie.filter(|value| !value.is_empty()) {
        request = request.header(reqwest::header::COOKIE, cookie);
    }
    let response = request.send().ok()?;
    parse_json_body(response)
}

fn normalized_method(raw: &str) -> Option<reqwest::Method> {
    let mut bytes = raw.as_bytes().to_vec();
    for byte in &mut bytes {
        if byte.is_ascii_lowercase() {
            *byte = byte.to_ascii_uppercase();
        }
    }
    reqwest::Method::from_bytes(&bytes).ok()
}

fn parse_json_body(response: reqwest::blocking::Response) -> Option<Value> {
    let content_type = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("");
    if !is_application_json(content_type) {
        return None;
    }
    let bytes = response.bytes().ok()?;
    serde_json::from_slice(&bytes).ok()
}

/// Meteor's `/^application\/json\b/` on the content type.
fn is_application_json(content_type: &str) -> bool {
    let mime = content_type.split(';').next().unwrap_or("").trim();
    mime.eq_ignore_ascii_case("application/json")
}

fn non_empty_str(value: Option<&Value>) -> Option<&str> {
    match value? {
        Value::String(text) if !text.is_empty() => Some(text.as_str()),
        _ => None,
    }
}

fn find_row<'a>(body: &'a Value, id: &str) -> Option<&'a Value> {
    body.get("settings")?
        .as_array()?
        .iter()
        .find(|row| row.get("_id").and_then(Value::as_str) == Some(id))
}

fn setting_bool(body: &Value, id: &str) -> bool {
    find_row(body, id)
        .and_then(|row| row.get("value"))
        .and_then(Value::as_bool)
        == Some(true)
}

/// `None` when the row is absent (use the registered default). A present row
/// with a non-string value is `Some("")`, which fails the truthiness check.
fn setting_string(body: &Value, id: &str) -> Option<String> {
    let row = find_row(body, id)?;
    Some(
        row.get("value")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
    )
}

fn percent_encode(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{
        api_endpoint, call_iframe_api, classify_api_body, electron_page_url,
        iframe_settings_from_public, iframe_settings_path, login_body, should_try_login,
        try_login_ready, IframeApiOutcome, IframeMoment, IframeSettings, IFRAME_PAGE_BLOCK,
    };
    use serde_json::json;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::mpsc;
    use std::thread;
    use std::time::Duration;

    fn ready() -> IframeSettings {
        IframeSettings {
            enabled: true,
            page_url: "https://id.example/login".into(),
            api_url: "https://id.example/api".into(),
            api_method: "POST".into(),
        }
    }

    #[test]
    fn public_settings_use_the_registered_defaults() {
        let missing = iframe_settings_from_public(&json!({"settings": []}));
        assert_eq!(
            missing,
            IframeSettings {
                enabled: false,
                page_url: String::new(),
                api_url: String::new(),
                api_method: "POST".into(),
            }
        );
        assert!(!try_login_ready(&missing));
        let body = json!({
            "success": true,
            "settings": [
                {"_id": "Accounts_iframe_enabled", "value": true},
                {"_id": "Accounts_iframe_url", "value": "https://id.example/login"},
                {"_id": "Accounts_Iframe_api_url", "value": "/sso"},
                {"_id": "Accounts_Iframe_api_method", "value": "get"}
            ]
        });
        let settings = iframe_settings_from_public(&body);
        assert!(settings.enabled);
        assert_eq!(settings.page_url, "https://id.example/login");
        assert_eq!(settings.api_url, "/sso");
        assert_eq!(settings.api_method, "get");
        let text_true = json!({
            "settings": [{"_id": "Accounts_iframe_enabled", "value": "true"}]
        });
        assert!(!iframe_settings_from_public(&text_true).enabled);
        let path = iframe_settings_path();
        assert!(path.starts_with("/api/v1/settings.public?count=4&query="));
        assert!(path.contains("Accounts_iframe_enabled"));
        assert!(path.contains("Accounts_iframe_url"));
        assert!(path.contains("Accounts_Iframe_api_url"));
        assert!(path.contains("Accounts_Iframe_api_method"));
        assert!(!path.contains(' '));
    }

    #[test]
    fn startup_runs_only_when_enabled_complete_and_no_token_is_stored() {
        let settings = ready();
        assert!(should_try_login(
            &settings,
            IframeMoment::Startup {
                stored_login_token: false
            }
        ));
        assert!(!should_try_login(
            &settings,
            IframeMoment::Startup {
                stored_login_token: true
            }
        ));
        let mut off = settings.clone();
        off.enabled = false;
        assert!(!should_try_login(
            &off,
            IframeMoment::Startup {
                stored_login_token: false
            }
        ));
        for blank in [
            IframeSettings {
                page_url: String::new(),
                ..settings.clone()
            },
            IframeSettings {
                api_url: String::new(),
                ..settings.clone()
            },
            IframeSettings {
                api_method: String::new(),
                ..settings.clone()
            },
        ] {
            assert!(!try_login_ready(&blank));
            assert!(!should_try_login(
                &blank,
                IframeMoment::Startup {
                    stored_login_token: false
                }
            ));
        }
        let spaces = IframeSettings {
            page_url: " ".into(),
            api_url: " ".into(),
            api_method: " ".into(),
            ..settings
        };
        assert!(try_login_ready(&spaces));
    }

    #[test]
    fn logout_retries_try_login_without_looking_at_the_stored_token() {
        let settings = ready();
        assert!(should_try_login(&settings, IframeMoment::Logout));
        assert!(!should_try_login(
            &settings,
            IframeMoment::Startup {
                stored_login_token: true
            }
        ));
        let mut off = settings.clone();
        off.enabled = false;
        assert!(!should_try_login(&off, IframeMoment::Logout));
        off.enabled = true;
        off.api_url.clear();
        assert!(!should_try_login(&off, IframeMoment::Logout));
    }

    #[test]
    fn login_token_is_meteor_login_with_token_and_token_is_the_iframe_handler() {
        assert_eq!(
            login_body(Some(&json!({"loginToken": "resume-1"}))),
            Some(json!({"resume": "resume-1"}))
        );
        assert_eq!(
            login_body(Some(&json!({"token": "iframe-1"}))),
            Some(json!({"iframe": true, "token": "iframe-1"}))
        );
        assert_eq!(
            login_body(Some(
                &json!({"token": "iframe-1", "loginToken": "resume-1"})
            )),
            Some(json!({"resume": "resume-1"}))
        );
        assert_eq!(
            login_body(Some(&json!({"token": "iframe-1", "loginToken": ""}))),
            Some(json!({"iframe": true, "token": "iframe-1"}))
        );
        assert_eq!(
            login_body(Some(&json!({"loginToken": "  "}))),
            Some(json!({"resume": "  "}))
        );
        assert_ne!(
            login_body(Some(&json!({"loginToken": "resume-1"}))),
            Some(json!({"loginToken": "resume-1"}))
        );
        assert_eq!(login_body(Some(&json!({"token": ""}))), None);
        assert_eq!(login_body(Some(&json!({"token": 1}))), None);
        assert_eq!(login_body(Some(&json!("resume-1"))), None);
        assert_eq!(login_body(None), None);
    }

    #[test]
    fn electron_suffix_uses_question_mark_or_ampersand() {
        assert_eq!(
            electron_page_url("https://id.example/login"),
            "https://id.example/login?client=electron"
        );
        assert_eq!(
            electron_page_url("https://id.example/login?next=1"),
            "https://id.example/login?next=1&client=electron"
        );
        assert_eq!(
            electron_page_url("https://id.example/login#top"),
            "https://id.example/login#top?client=electron"
        );
    }

    #[test]
    fn a_missing_token_is_the_embedded_page_and_not_a_browser_handoff() {
        match classify_api_body("https://id.example/login?next=1", None) {
            IframeApiOutcome::EmbedOnly { url, reason } => {
                assert_eq!(url, "https://id.example/login?next=1&client=electron");
                assert_eq!(reason, IFRAME_PAGE_BLOCK);
                assert!(reason.contains("iframe_client.js:20"));
                assert!(reason.contains("webview.js:77"));
                assert!(reason.contains("servers.js:14"));
            }
            IframeApiOutcome::Login { .. } => panic!("empty body logged in"),
        }
        match classify_api_body("https://id.example/login", Some(&json!({"token": "t"}))) {
            IframeApiOutcome::Login {
                body,
                embed_if_rejected,
            } => {
                assert_eq!(body, json!({"iframe": true, "token": "t"}));
                assert_eq!(
                    embed_if_rejected,
                    "https://id.example/login?client=electron"
                );
            }
            IframeApiOutcome::EmbedOnly { .. } => panic!("token was dropped"),
        }
        assert_eq!(
            api_endpoint("https://chat.example/", "/sso").as_deref(),
            Some("https://chat.example/sso")
        );
        assert_eq!(
            api_endpoint("https://chat.example", "https://id.example/api").as_deref(),
            Some("https://id.example/api")
        );
        assert!(api_endpoint("https://chat.example", "javascript:alert(1)").is_none());
    }

    struct Hit {
        head: String,
    }

    fn serve(
        status: &str,
        content_type: &str,
        body: &'static [u8],
    ) -> (String, mpsc::Receiver<Hit>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let (tx, rx) = mpsc::channel();
        let status = status.to_string();
        let content_type = content_type.to_string();
        thread::spawn(move || {
            let Ok((mut sock, _)) = listener.accept() else {
                return;
            };
            let head = read_head(&mut sock);
            let payload = format!(
                "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = sock.write_all(payload.as_bytes());
            let _ = sock.write_all(body);
            let _ = tx.send(Hit { head });
        });
        (format!("http://{addr}"), rx)
    }

    fn read_head(sock: &mut std::net::TcpStream) -> String {
        sock.set_read_timeout(Some(Duration::from_secs(2))).ok();
        let mut buf = Vec::new();
        let mut tmp = [0u8; 1024];
        while !buf.windows(4).any(|window| window == b"\r\n\r\n") && buf.len() < 16384 {
            match sock.read(&mut tmp) {
                Ok(0) | Err(_) => break,
                Ok(n) => buf.extend_from_slice(&tmp[..n]),
            }
        }
        String::from_utf8_lossy(&buf).into_owned()
    }

    #[test]
    fn the_api_request_uses_the_configured_method_and_does_not_invent_cookies() {
        let (origin, rx) = serve(
            "200 OK",
            "application/json",
            br#"{"loginToken":"resume-1"}"#,
        );
        let url = format!("{origin}/sso");
        let settings = iframe_settings_from_public(&json!({
            "settings": [
                {"_id": "Accounts_iframe_enabled", "value": true},
                {"_id": "Accounts_iframe_url", "value": "https://id.example/login"},
                {"_id": "Accounts_Iframe_api_url", "value": url}
            ]
        }));
        assert_eq!(settings.api_method, "POST");
        let data = call_iframe_api(&settings.api_method, &url, None).expect("json");
        assert_eq!(login_body(Some(&data)), Some(json!({"resume": "resume-1"})));
        let hit = rx.recv_timeout(Duration::from_secs(2)).unwrap();
        let head = hit.head.to_ascii_lowercase();
        assert!(
            head.lines().next().unwrap().contains("post /sso "),
            "{}",
            hit.head
        );
        assert!(
            !head.lines().any(|line| line.starts_with("cookie:")),
            "{}",
            hit.head
        );
        assert!(!head.contains("rc_token"), "{}", hit.head);
        assert!(!head.contains("rc_uid"), "{}", hit.head);
        assert!(!head.contains("authorization"), "{}", hit.head);
    }

    #[test]
    fn a_jar_cookie_is_forwarded_and_session_cookies_are_not_added() {
        let (origin, rx) = serve(
            "401 Unauthorized",
            "application/json; charset=utf-8",
            br#"{"token":"iframe-1"}"#,
        );
        let url = format!("{origin}/sso");
        let data = call_iframe_api("get", &url, Some("sso=1")).expect("json");
        assert_eq!(
            login_body(Some(&data)),
            Some(json!({"iframe": true, "token": "iframe-1"}))
        );
        let hit = rx.recv_timeout(Duration::from_secs(2)).unwrap();
        let head = hit.head.to_ascii_lowercase();
        assert!(
            head.lines().next().unwrap().contains("get /sso "),
            "{}",
            hit.head
        );
        assert!(
            head.lines().any(|line| line == "cookie: sso=1"),
            "{}",
            hit.head
        );
        assert!(!head.contains("rc_token"), "{}", hit.head);
        assert!(!head.contains("rc_uid"), "{}", hit.head);
    }

    #[test]
    fn a_non_json_body_does_not_become_a_token() {
        let (origin, _rx) = serve("200 OK", "text/plain", br#"{"token":"iframe-1"}"#);
        assert!(call_iframe_api("POST", &format!("{origin}/sso"), None).is_none());
        assert!(call_iframe_api(" ", "http://127.0.0.1:9/nope", None).is_none());
        assert!(call_iframe_api("POST", "javascript:alert(1)", Some("sso=1")).is_none());
    }
}
