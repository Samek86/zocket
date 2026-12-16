//! The desktop shell's add-server check.
//!
//! Rocket.Chat.Electron 2.17.11 `src/scripts/addServerView.js` rewrites the
//! typed URL, then `src/scripts/servers.js` `validateHost` calls
//! `GET {origin}/api/info`. A 2xx response is a Rocket.Chat server. The same
//! file's `addHost` stores the origin, lifting `user:pass@` into basic auth.

use std::sync::OnceLock;
use std::time::Duration;

use regex::Regex;
use url::Url;

/// Why `validateHost` rejected a URL, using the error strings the form switches on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostFailure {
    /// HTTP status was not 2xx (`throw 'invalid'`).
    Invalid,
    /// The 2s (form) or 5s (default) race fired (`reject('timeout')`).
    Timeout,
    /// The server answered 401. The form has a `basic-auth` message for this.
    BasicAuth,
    /// DNS, connection, or TLS failed before an HTTP status.
    Offline,
    /// The field was empty. The form leaves that as idle; a submit still needs a URL.
    Empty,
}

/// A server the shell can put in its list. `url` has no userinfo and no trailing slash.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddedHost {
    pub url: String,
    pub title: String,
    pub username: String,
    pub password: String,
}

/// What `validateHost` fetches for one input string.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InfoRequest {
    pub info_url: String,
    pub authorization: Option<String>,
}

/// `GET /api/info` on the origin, with Basic auth when the URL has userinfo.
pub fn info_request(host_url: &str) -> Option<InfoRequest> {
    let url = Url::parse(host_url).ok()?;
    if url.scheme() != "http" && url.scheme() != "https" {
        return None;
    }
    url.host_str()?;
    let origin = url.origin().ascii_serialization();
    if origin == "null" || origin.is_empty() {
        return None;
    }
    let authorization = if host_url.contains('@') {
        let username = url.username();
        let password = url.password().unwrap_or("");
        Some(format!(
            "Basic {}",
            base64(format!("{username}:{password}").as_bytes())
        ))
    } else {
        None
    };
    Some(InfoRequest {
        info_url: format!("{origin}/api/info"),
        authorization,
    })
}

/// True when the form stops rewriting and shows the error (`^https?:\/\/.+`).
pub fn input_is_final(input: &str) -> bool {
    input
        .strip_prefix("https://")
        .or_else(|| input.strip_prefix("http://"))
        .is_some_and(|rest| !rest.is_empty())
}

/// The next string `validateServerUrl` tries after a failure that is still rewriteable.
///
/// `open` becomes `https://open.rocket.chat`. `chat.example` and `localhost:3000`
/// gain an `https://` prefix. An absolute http(s) URL is not rewritten.
pub fn retry_url(input: &str) -> Option<String> {
    if input_is_final(input) {
        return None;
    }
    if !blocks_rocket_chat_suffix(input) {
        return Some(format!("https://{input}.rocket.chat"));
    }
    if !input.starts_with("http://") && !input.starts_with("https://") {
        return Some(format!("https://{input}"));
    }
    None
}

/// `addHost`: split `https://user:pass@host` and drop a trailing slash.
pub fn add_host(host_url: &str) -> AddedHost {
    let (url, username, password) = split_basic_auth(host_url);
    let url = url.trim_end_matches('/').to_string();
    AddedHost {
        title: url.clone(),
        url,
        username,
        password,
    }
}

/// `sidebar.js` initials: hostname in place of the URL, then two alphanumeric words.
pub fn server_initials(title: &str, url: &str) -> String {
    source_for_initials(title, url)
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty())
        .take(2)
        .filter_map(|word| word.chars().next())
        .map(|c| c.to_ascii_uppercase())
        .collect()
}

/// One or two letters for the server rail when no logo loaded.
/// Digits and URL noise (`http`, `www`) are skipped, so an IP is not drawn as "10".
pub fn server_monogram(title: &str, url: &str) -> String {
    let source = source_for_initials(title, url);
    let letters: String = source
        .split(|c: char| !c.is_ascii_alphabetic())
        .filter(|word| !word.is_empty())
        .filter(|word| !matches!(word.to_ascii_lowercase().as_str(), "http" | "https" | "www"))
        .take(2)
        .filter_map(|word| word.chars().next())
        .map(|c| c.to_ascii_uppercase())
        .collect();
    if !letters.is_empty() {
        return letters;
    }
    source
        .chars()
        .find(|c| c.is_ascii_alphabetic())
        .map(|c| c.to_ascii_uppercase().to_string())
        // A bare IP host has no letters; the rail must still show a mark,
        // never a lone dot.
        .unwrap_or_else(|| "Z".into())
}

fn source_for_initials(title: &str, url: &str) -> String {
    let host = Url::parse(url)
        .ok()
        .and_then(|parsed| parsed.host_str().map(str::to_string))
        .unwrap_or_default();
    if host.is_empty() {
        title.to_string()
    } else {
        title.replacen(url, &host, 1)
    }
}

/// `setHostTitle`: a bare "Rocket.Chat" title gains the URL, except on open.rocket.chat.
pub fn host_title(url: &str, page_title: &str) -> String {
    if page_title == "Rocket.Chat" && !url.contains("://open.rocket.chat") {
        format!("Rocket.Chat - {url}")
    } else if page_title.is_empty() {
        url.to_string()
    } else {
        page_title.to_string()
    }
}

/// Run the form's rewrite loop and `GET /api/info`. `timeout` is the form's 2000ms.
pub fn validate_server(input: &str, timeout: Duration) -> Result<AddedHost, HostFailure> {
    let mut current = input.trim().to_string();
    if current.is_empty() {
        return Err(HostFailure::Empty);
    }
    for _ in 0..4 {
        match probe(&current, timeout) {
            Ok(()) => return Ok(add_host(&current)),
            Err(failure) if failure_stops_rewrite(failure) || input_is_final(&current) => {
                return Err(failure);
            }
            Err(_) => match retry_url(&current) {
                Some(next) if next != current => current = next,
                _ => return Err(HostFailure::Invalid),
            },
        }
    }
    Err(HostFailure::Invalid)
}

fn failure_stops_rewrite(failure: HostFailure) -> bool {
    matches!(
        failure,
        HostFailure::BasicAuth | HostFailure::Invalid | HostFailure::Timeout
    )
}

fn probe(input: &str, timeout: Duration) -> Result<(), HostFailure> {
    let request = info_request(input).ok_or(HostFailure::Offline)?;
    // `addHost` may send Basic Authorization. Stop a hop that leaves the
    // host or downgrades https to http; reqwest would keep Authorization
    // on a same-port downgrade.
    let client = reqwest::blocking::Client::builder()
        .redirect(crate::net::redirect_policy())
        .timeout(timeout)
        .build()
        .map_err(|_| HostFailure::Offline)?;
    let mut call = client.get(&request.info_url);
    if let Some(authorization) = &request.authorization {
        call = call.header(reqwest::header::AUTHORIZATION, authorization);
    }
    match call.send() {
        Ok(response) if response.status().as_u16() == 401 => Err(HostFailure::BasicAuth),
        Ok(response) if response.status().is_success() => Ok(()),
        Ok(_) => Err(HostFailure::Invalid),
        Err(error) if error.is_timeout() => Err(HostFailure::Timeout),
        Err(_) => Err(HostFailure::Offline),
    }
}

/// `(^https?:\/\/)|(\.)|(^([^:]+:[^@]+@)?localhost(:\d+)?$)` from `addServerView.js`.
fn blocks_rocket_chat_suffix(input: &str) -> bool {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN
        .get_or_init(|| {
            Regex::new(r"(^https?://)|(\.)|(^([^:]+:[^@]+@)?localhost(:\d+)?$)").expect("pattern")
        })
        .is_match(input)
}

/// `addHost`'s `/^(https?:\/\/)([^:]+):([^@]+)@(.+)$/`.
fn split_basic_auth(host_url: &str) -> (String, String, String) {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    let pattern = PATTERN.get_or_init(|| {
        Regex::new(r"^(https?://)([^:]+):([^@]+)@(.+)$").expect("basic auth pattern")
    });
    if let Some(caps) = pattern.captures(host_url) {
        (
            format!("{}{}", &caps[1], &caps[4]),
            caps[2].to_string(),
            caps[3].to_string(),
        )
    } else {
        (host_url.to_string(), String::new(), String::new())
    }
}

fn base64(bytes: &[u8]) -> String {
    const TABLE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    let mut index = 0;
    while index + 3 <= bytes.len() {
        let n = ((bytes[index] as u32) << 16)
            | ((bytes[index + 1] as u32) << 8)
            | bytes[index + 2] as u32;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(TABLE[((n >> 6) & 63) as usize] as char);
        out.push(TABLE[(n & 63) as usize] as char);
        index += 3;
    }
    let rest = bytes.len() - index;
    if rest == 1 {
        let n = (bytes[index] as u32) << 16;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push('=');
        out.push('=');
    } else if rest == 2 {
        let n = ((bytes[index] as u32) << 16) | ((bytes[index + 1] as u32) << 8);
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(TABLE[((n >> 6) & 63) as usize] as char);
        out.push('=');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{
        add_host, host_title, info_request, input_is_final, retry_url, server_initials,
        server_monogram, validate_server, HostFailure,
    };
    use std::time::Duration;

    #[test]
    fn rewrite_follows_the_add_server_form() {
        assert_eq!(
            retry_url("open").as_deref(),
            Some("https://open.rocket.chat")
        );
        assert_eq!(
            retry_url("chat.example").as_deref(),
            Some("https://chat.example")
        );
        assert_eq!(
            retry_url("localhost:3000").as_deref(),
            Some("https://localhost:3000")
        );
        assert_eq!(
            retry_url("user:pass@localhost").as_deref(),
            Some("https://user:pass@localhost")
        );
        assert!(retry_url("https://chat.example").is_none());
        assert!(retry_url("http://127.0.0.1:3000").is_none());
        assert!(input_is_final("https://chat.example"));
        assert!(!input_is_final("http://"));
        assert!(!input_is_final("open"));
    }

    #[test]
    fn info_url_is_the_0743_api_info_route() {
        let request = info_request("http://127.0.0.1:3000/home").unwrap();
        assert_eq!(request.info_url, "http://127.0.0.1:3000/api/info");
        assert!(request.authorization.is_none());

        let authed = info_request("https://user:pass@chat.example/path").unwrap();
        assert_eq!(authed.info_url, "https://chat.example/api/info");
        assert_eq!(authed.authorization.as_deref(), Some("Basic dXNlcjpwYXNz"));
    }

    #[test]
    fn add_host_lifts_basic_auth_and_trims_the_slash() {
        let host = add_host("https://user:pass@chat.example/");
        assert_eq!(host.url, "https://chat.example");
        assert_eq!(host.title, "https://chat.example");
        assert_eq!(host.username, "user");
        assert_eq!(host.password, "pass");
        assert_eq!(server_initials(&host.title, &host.url), "CE");
        assert_eq!(
            server_initials("Rocket.Chat - https://chat.example", "https://chat.example"),
            "RC"
        );
    }

    #[test]
    fn monogram_is_letters_not_an_ip_fragment() {
        assert_eq!(
            server_monogram("Rocket.Chat - https://chat.example", "https://chat.example"),
            "RC"
        );
        assert_eq!(
            server_monogram("https://chat.example.com", "https://chat.example.com"),
            "CE"
        );
        let ip = server_monogram("http://10.1.2.3", "http://10.1.2.3");
        assert!(
            !ip.chars().any(|c| c.is_ascii_digit()),
            "ip monogram was {ip}"
        );
        assert_eq!(ip, "Z");
        assert_eq!(
            server_monogram("Rocket.Chat - http://10.0.0.1:3000", "http://10.0.0.1:3000"),
            "RC"
        );
    }

    #[test]
    fn page_title_matches_set_host_title() {
        assert_eq!(
            host_title("https://chat.example", "Rocket.Chat"),
            "Rocket.Chat - https://chat.example"
        );
        assert_eq!(
            host_title("https://open.rocket.chat", "Rocket.Chat"),
            "Rocket.Chat"
        );
        assert_eq!(host_title("https://chat.example", "general"), "general");
    }

    #[test]
    fn empty_input_does_not_call_the_network() {
        assert_eq!(
            validate_server("   ", Duration::from_millis(50)),
            Err(HostFailure::Empty)
        );
    }

    #[test]
    fn live_info_check_when_a_server_is_up() {
        let info = reqwest::blocking::Client::builder()
            .timeout(Duration::from_millis(800))
            .build()
            .unwrap()
            .get("http://127.0.0.1:3000/api/info")
            .send();
        if !info
            .map(|response| response.status().is_success())
            .unwrap_or(false)
        {
            return;
        }
        let host =
            validate_server("http://127.0.0.1:3000", Duration::from_millis(2000)).expect("info");
        assert_eq!(host.url, "http://127.0.0.1:3000");
    }
}
