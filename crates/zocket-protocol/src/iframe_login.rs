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
//!
//! This client only GETs or POSTs that API, and only when the URL is the
//! Rocket.Chat origin or a public http(s) host. See [`iframe_api_url_allowed`].

use std::net::{Ipv4Addr, Ipv6Addr};

use serde_json::{json, Value};
use url::Url;

const ENABLED: &str = "Accounts_iframe_enabled";
const PAGE: &str = "Accounts_iframe_url";
const API: &str = "Accounts_Iframe_api_url";
const METHOD: &str = "Accounts_Iframe_api_method";

/// Login JSON is a token, not a download. Stop past 1 MiB.
const IFRAME_BODY_CAP: usize = 1024 * 1024;
/// Redirects followed by hand. The client is built with `Policy::none`.
const IFRAME_MAX_REDIRECTS: usize = 5;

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

/// `true` when an iframe API request may use `url`.
///
/// `server` is the Rocket.Chat origin. A URL on that origin is allowed even
/// when the host is loopback or a LAN address, so `http://127.0.0.1:3000`
/// can still call its own iframe API. Every other target must be http(s),
/// with a host, without userinfo, and not a private or internal name.
///
/// DNS rebinding is not stopped. A public name can still resolve to a
/// private address, and this check does not pin DNS. `2002::/16` (6to4) and
/// NAT64 addresses that embed a private IPv4 address are not rewritten
/// either. Literal private addresses, IPv4-mapped IPv6, and internal names
/// are refused. Each redirect hop is checked with this same function.
pub fn iframe_api_url_allowed(server: &str, url: &str) -> bool {
    let Ok(target) = Url::parse(url) else {
        return false;
    };
    if !is_http(&target) || !has_host(&target) || has_userinfo(&target) {
        return false;
    }
    if crate::net::session_auth_allowed(server, url) {
        return true;
    }
    host_is_public(&target)
}

/// `HTTP.call` with `withCredentials`. `jar_cookie` is the cookie jar's
/// `Cookie` header for the first host. `None` or `""` sends no `Cookie`
/// header, and a redirect to another origin drops it. Only GET and POST are
/// issued, and only when [`iframe_api_url_allowed`] says the URL (and each
/// hop) is safe. This client has no jar, so callers pass `None` rather than
/// inventing `rc_uid` / `rc_token`. A non-JSON body is `None`: Meteor leaves
/// `result.data` as a string, and `.token` on that string is unset.
pub fn call_iframe_api(
    server: &str,
    method: &str,
    url: &str,
    jar_cookie: Option<&str>,
) -> Option<Value> {
    let mut method = normalized_method(method)?;
    if !iframe_api_url_allowed(server, url) {
        return None;
    }
    let client = reqwest::blocking::Client::builder()
        .timeout(std::time::Duration::from_secs(30))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .ok()?;
    let mut current = Url::parse(url).ok()?;
    // The jar cookie is for the iframe host, which is this first URL.
    let mut cookie = jar_cookie.filter(|value| !value.is_empty());
    let mut followed = 0usize;
    loop {
        let mut request = client.request(method.clone(), current.clone());
        if let Some(value) = cookie {
            request = request.header(reqwest::header::COOKIE, value);
        }
        let response = request.send().ok()?;
        let status = response.status().as_u16();
        if matches!(status, 301 | 302 | 303 | 307 | 308) {
            if followed == IFRAME_MAX_REDIRECTS {
                return None;
            }
            let location = response
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|value| value.to_str().ok())
                .map(str::trim)
                .filter(|value| !value.is_empty())?;
            let next = current.join(location).ok()?;
            if !iframe_api_url_allowed(server, next.as_str()) {
                return None;
            }
            if !crate::net::same_origin(&current, &next) {
                cookie = None;
            }
            // 307 and 308 keep the method. 301, 302, and 303 become GET.
            // There is no request body either way.
            if matches!(status, 301 | 302 | 303) {
                method = reqwest::Method::GET;
            }
            current = next;
            followed += 1;
            continue;
        }
        return parse_json_body(response);
    }
}

/// GET and POST only, after trimming and ignoring ASCII case.
fn normalized_method(raw: &str) -> Option<reqwest::Method> {
    let method = raw.trim();
    if method.eq_ignore_ascii_case("GET") {
        Some(reqwest::Method::GET)
    } else if method.eq_ignore_ascii_case("POST") {
        Some(reqwest::Method::POST)
    } else {
        None
    }
}

fn is_http(url: &Url) -> bool {
    url.scheme() == "http" || url.scheme() == "https"
}

fn has_host(url: &Url) -> bool {
    match url.host_str() {
        Some(host) if !host.is_empty() => true,
        _ => false,
    }
}

fn has_userinfo(url: &Url) -> bool {
    !url.username().is_empty() || url.password().is_some()
}

fn host_is_public(url: &Url) -> bool {
    match url.host() {
        Some(url::Host::Ipv4(addr)) => !ipv4_is_blocked(addr),
        Some(url::Host::Ipv6(addr)) => !ipv6_is_blocked(addr),
        Some(url::Host::Domain(name)) => domain_is_public(name),
        None => false,
    }
}

/// Private, loopback, link-local, multicast, unspecified, broadcast,
/// documentation (TEST-NET), CGNAT, benchmarking, protocol assignments, and
/// the reserved class-E block. `is_shared`, `is_benchmarking`, and
/// `is_reserved` are still unstable on this toolchain, so those ranges are
/// written out. `0.0.0.0/8` ("this network") is blocked with the unspecified
/// address.
fn ipv4_is_blocked(addr: Ipv4Addr) -> bool {
    if addr.is_unspecified()
        || addr.is_loopback()
        || addr.is_private()
        || addr.is_link_local()
        || addr.is_multicast()
        || addr.is_broadcast()
        || addr.is_documentation()
    {
        return true;
    }
    let [a, b, c, _] = addr.octets();
    if a == 0 {
        return true;
    }
    // 100.64.0.0/10 CGNAT.
    if a == 100 && (b & 0xc0) == 0x40 {
        return true;
    }
    // 192.0.0.0/24 IETF protocol assignments.
    if a == 192 && b == 0 && c == 0 {
        return true;
    }
    // 198.18.0.0/15 network benchmark tests.
    if a == 198 && (b & 0xfe) == 18 {
        return true;
    }
    // 240.0.0.0/4 reserved. 255.255.255.255 is also `is_broadcast`.
    a >= 240
}

fn ipv6_is_blocked(addr: Ipv6Addr) -> bool {
    if let Some(v4) = addr.to_ipv4_mapped() {
        return ipv4_is_blocked(v4);
    }
    if addr.is_unspecified()
        || addr.is_loopback()
        || addr.is_unicast_link_local()
        || addr.is_unique_local()
        || addr.is_multicast()
    {
        return true;
    }
    // 2001:db8::/32 documentation. `Ipv6Addr::is_documentation` is unstable.
    let o = addr.octets();
    o[0] == 0x20 && o[1] == 0x01 && o[2] == 0x0d && o[3] == 0xb8
}

/// A trailing dot is the DNS root and is ignored. A single label is an
/// intranet name. `localhost` and the internal suffixes are refused in any
/// ASCII case.
fn domain_is_public(name: &str) -> bool {
    let name = name.trim_end_matches('.');
    if name.is_empty() || !name.contains('.') {
        return false;
    }
    let lower = name.to_ascii_lowercase();
    const BLOCKED: &[&str] = &[
        ".localhost",
        ".local",
        ".internal",
        ".lan",
        ".home",
        ".corp",
    ];
    !BLOCKED.iter().any(|suffix| lower.ends_with(suffix))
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
    let bytes = crate::net::read_capped(response, IFRAME_BODY_CAP, "iframe api").ok()?;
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
        iframe_api_url_allowed, iframe_settings_from_public, iframe_settings_path, login_body,
        should_try_login,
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
        let data = call_iframe_api(&origin, &settings.api_method, &url, None).expect("json");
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
        let data = call_iframe_api(&origin, "get", &url, Some("sso=1")).expect("json");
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
        assert!(call_iframe_api(&origin, "POST", &format!("{origin}/sso"), None).is_none());
        assert!(call_iframe_api(&origin, " ", "http://127.0.0.1:9/nope", None).is_none());
        assert!(
            call_iframe_api(&origin, "POST", "javascript:alert(1)", Some("sso=1")).is_none()
        );
    }

    #[test]
    fn only_get_and_post_reach_the_iframe_api() {
        // A refused method returns before any request, so the dead port
        // below is never dialed. GET/POST case and padding are accepted
        // by the same check the live tests above exercise.
        for method in ["PUT", "DELETE", "PATCH", "HEAD", "OPTIONS", "BREW", ""] {
            assert!(
                call_iframe_api(
                    "https://chat.example.com",
                    method,
                    "https://auth.example.com/api",
                    None,
                )
                .is_none(),
                "{method}"
            );
        }
    }

    #[test]
    fn private_and_internal_iframe_targets_are_refused() {
        let server = "https://chat.example.com";
        for url in [
            "http://127.0.0.1:3000/api",
            "http://10.0.0.5/api",
            "http://172.16.0.5/api",
            "http://192.168.1.5/api",
            "http://169.254.169.254/latest/meta-data",
            "http://100.64.0.5/api",
            "http://[::1]/api",
            "http://[fe80::1]/api",
            "http://[fd00::1]/api",
            "http://[::ffff:127.0.0.1]/api",
            "http://localhost/api",
            "http://foo.localhost/api",
            "http://printer.local/api",
            "http://intranet/api",
            "https://user:pass@auth.example.com/api",
            "ftp://auth.example.com/api",
        ] {
            assert!(!iframe_api_url_allowed(server, url), "{url}");
        }
        for url in [
            "https://auth.example.com/api",
            "http://8.8.8.8/api",
            "https://chat.example.com/iframe-api",
        ] {
            assert!(iframe_api_url_allowed(server, url), "{url}");
        }
    }

    #[test]
    fn the_servers_own_origin_may_be_loopback() {
        let server = "http://127.0.0.1:3000";
        assert!(iframe_api_url_allowed(server, "http://127.0.0.1:3000/iframe-api"));
        assert!(!iframe_api_url_allowed(server, "http://127.0.0.1:9999/iframe-api"));
        assert!(!iframe_api_url_allowed(server, "http://192.168.1.5/iframe-api"));
    }
}
