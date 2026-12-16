//! HTTP limits for session cookies and `X-Auth-Token`.
//!
//! `requestCanAccessFiles` accepts `rc_uid` / `rc_token` or `X-User-Id` /
//! `X-Auth-Token` (`packages/rocketchat-file-upload/server/lib/requests.js`).
//! The web client sends those cookies only to the Rocket.Chat origin. An
//! attachment or oEmbed URL may be absolute and may redirect, including to
//! another host or from https down to http. reqwest 0.12 forwards custom
//! headers such as `X-Auth-Token` on every hop, and its redirect `Attempt`
//! cannot remove them, so a client that already carries the token must refuse
//! a hop that leaves the origin. File and preview GETs follow hops themselves
//! and attach the token only while the URL is still that origin.

use std::io::Read;
use std::time::Duration;

use url::Url;

use crate::{Auth, Error};

/// Scheme, host, and port. An omitted port is the scheme default (80 or 443).
pub(crate) fn same_origin(a: &Url, b: &Url) -> bool {
    a.scheme() == b.scheme()
        && a.host_str() == b.host_str()
        && a.port_or_known_default() == b.port_or_known_default()
}

/// True when `url` is the Rocket.Chat origin in `server`, so a request may
/// carry the session the way the web client's `<img>` would.
pub(crate) fn session_auth_allowed(server: &str, url: &str) -> bool {
    let Ok(server) = Url::parse(server) else {
        return false;
    };
    let Ok(url) = Url::parse(url) else {
        return false;
    };
    same_origin(&server, &url)
}

/// A redirect the token may follow when the client cannot strip headers.
///
/// Same origin is safe. http→https on the same host is safe because the token
/// already traveled in cleartext to that host. https→http would put an
/// https-only token on the wire. A different host or port is a different
/// listener.
pub(crate) fn redirect_allowed(prev: &Url, next: &Url) -> bool {
    if same_origin(prev, next) {
        return true;
    }
    http_upgrades_to_https(prev, next)
}

/// http→https, same host. An explicit port must not move. Omitted ports are
/// 80 and 443, the ordinary TLS upgrade.
fn http_upgrades_to_https(prev: &Url, next: &Url) -> bool {
    if prev.scheme() != "http" || next.scheme() != "https" || prev.host_str() != next.host_str() {
        return false;
    }
    match (prev.port(), next.port()) {
        (None, None) | (Some(80), None) | (None, Some(443)) | (Some(80), Some(443)) => true,
        (Some(from), Some(to)) => from == to,
        _ => false,
    }
}

/// Stop a hop that would carry `X-Auth-Token` off the origin or onto http.
/// A chain that already lists ten URLs (`previous().len() < 10`) is not followed.
pub(crate) fn redirect_policy() -> reqwest::redirect::Policy {
    reqwest::redirect::Policy::custom(|attempt| {
        let follow = attempt.previous().len() < 10
            && attempt
                .previous()
                .last()
                .is_some_and(|prev| redirect_allowed(prev, attempt.url()));
        if follow {
            attempt.follow()
        } else {
            attempt.stop()
        }
    })
}

/// Read a body, refusing it before the copy when the announced length is
/// already over `cap`. A missing length is streamed and stopped at `cap`.
pub(crate) fn read_capped(
    response: reqwest::blocking::Response,
    cap: usize,
    what: &str,
) -> Result<Vec<u8>, Error> {
    if announced_len(&response).is_some_and(|len| len > cap as u64) {
        return Err(Error::Message(format!("{what} is too large")));
    }
    let mut buf = Vec::new();
    response
        .take((cap as u64) + 1)
        .read_to_end(&mut buf)
        .map_err(|err| Error::Message(err.to_string()))?;
    if buf.len() > cap {
        return Err(Error::Message(format!("{what} is too large")));
    }
    Ok(buf)
}

/// `Content-Length`, or the body size hint when that is all reqwest knows.
fn announced_len(response: &reqwest::blocking::Response) -> Option<u64> {
    let header = response
        .headers()
        .get(reqwest::header::CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse().ok());
    match (response.content_length(), header) {
        (Some(hint), Some(header)) => Some(hint.max(header)),
        (Some(hint), None) => Some(hint),
        (None, Some(header)) => Some(header),
        (None, None) => None,
    }
}

/// Body from [`get_capped`], plus the headers a file download needs.
#[derive(Debug)]
pub(crate) struct CappedGet {
    pub content_type: String,
    /// `Content-Disposition`, decoded lossily. A Japanese name may be raw
    /// UTF-8, which `HeaderValue::to_str` would reject.
    pub content_disposition: Option<String>,
    pub bytes: Vec<u8>,
}

/// GET `url`, following at most five redirects by hand.
///
/// `http` must be built with [`reqwest::redirect::Policy::none`]. A client
/// that follows redirects itself would attach `X-Auth-Token` on the first
/// hop and reqwest would copy it onto the next. The token and the `rc_uid` /
/// `rc_token` cookie are sent only when the first URL and the current hop
/// are both the session origin. A cross-origin URL never receives them, and
/// a same-origin URL that redirects elsewhere drops them.
pub(crate) fn get_capped(
    http: &reqwest::blocking::Client,
    auth: &Auth,
    url: &str,
    cap: usize,
    timeout: Duration,
    what: &str,
) -> Result<CappedGet, Error> {
    let mut current = Url::parse(url).map_err(|err| Error::Message(err.to_string()))?;
    require_http(&current, what)?;
    // The first URL decides whether any hop may carry the session. A later
    // hop still has to be that same origin.
    let initial_same = session_auth_allowed(&auth.server, current.as_str());
    let mut followed = 0usize;
    loop {
        let send_auth = initial_same && session_auth_allowed(&auth.server, current.as_str());
        let mut request = http.get(current.clone()).timeout(timeout);
        if send_auth {
            request = request
                .header("X-Auth-Token", &auth.token)
                .header("X-User-Id", &auth.user_id)
                .header(
                    reqwest::header::COOKIE,
                    format!("rc_uid={}; rc_token={}", auth.user_id, auth.token),
                );
        }
        let response = request
            .send()
            .map_err(|err| Error::Message(err.to_string()))?;
        let status = response.status();
        // 301, 302, 303, 307, and 308 are the redirects reqwest would follow.
        if matches!(status.as_u16(), 301 | 302 | 303 | 307 | 308) {
            if followed == 5 {
                return Err(Error::Message("too many redirects".into()));
            }
            let location = response
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|value| value.to_str().ok())
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .ok_or_else(|| Error::Message("redirect had no Location".into()))?;
            current = current
                .join(location)
                .map_err(|err| Error::Message(err.to_string()))?;
            require_http(&current, what)?;
            followed += 1;
            continue;
        }
        if !status.is_success() {
            return Err(Error::Message(format!("HTTP {status}")));
        }
        let content_type = response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .unwrap_or("")
            .to_string();
        let content_disposition = response
            .headers()
            .get(reqwest::header::CONTENT_DISPOSITION)
            .map(|value| String::from_utf8_lossy(value.as_bytes()).into_owned());
        let bytes = read_capped(response, cap, what)?;
        return Ok(CappedGet {
            content_type,
            content_disposition,
            bytes,
        });
    }
}

fn require_http(url: &Url, what: &str) -> Result<(), Error> {
    if url.scheme() == "http" || url.scheme() == "https" {
        Ok(())
    } else {
        Err(Error::Message(format!("{what} must be http(s)")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::thread;
    use std::time::Duration;

    fn url(text: &str) -> Url {
        Url::parse(text).unwrap()
    }

    #[test]
    fn redirect_allowed_stays_on_the_origin_or_upgrades_http() {
        assert!(redirect_allowed(
            &url("https://chat.example/a"),
            &url("https://chat.example/b")
        ));
        assert!(redirect_allowed(
            &url("http://chat.example/a"),
            &url("http://chat.example:80/b")
        ));
        assert!(!redirect_allowed(
            &url("https://chat.example/a"),
            &url("https://cdn.example/b")
        ));
        assert!(!redirect_allowed(
            &url("https://chat.example/a"),
            &url("http://chat.example/a")
        ));
        assert!(redirect_allowed(
            &url("http://chat.example/a"),
            &url("https://chat.example/a")
        ));
        assert!(redirect_allowed(
            &url("http://chat.example:3000/a"),
            &url("https://chat.example:3000/a")
        ));
        assert!(!redirect_allowed(
            &url("http://chat.example:3000/a"),
            &url("https://chat.example:8443/a")
        ));
        assert!(!redirect_allowed(
            &url("https://chat.example:3000/a"),
            &url("https://chat.example:3001/a")
        ));
    }

    #[test]
    fn session_auth_follows_the_rocket_chat_origin_only() {
        assert!(session_auth_allowed(
            "https://chat.example",
            "https://chat.example/file-upload/id/a.png"
        ));
        assert!(!session_auth_allowed(
            "https://chat.example",
            "https://cdn.example/a.png"
        ));
        assert!(!session_auth_allowed(
            "https://chat.example",
            "http://chat.example/file-upload/id/a.png"
        ));
        assert!(!session_auth_allowed(
            "not a url",
            "https://chat.example/a.png"
        ));
        assert!(!session_auth_allowed("https://chat.example", "://nope"));
    }

    #[test]
    fn a_redirect_loop_is_refused() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let origin = format!("http://{addr}/loop");
        let redirect_to = origin.clone();
        thread::spawn(move || {
            for _ in 0..8 {
                let Ok((mut sock, _)) = listener.accept() else {
                    return;
                };
                sock.set_read_timeout(Some(Duration::from_secs(2))).ok();
                let mut buf = Vec::new();
                let mut tmp = [0u8; 1024];
                while !buf.windows(4).any(|window| window == b"\r\n\r\n") {
                    match sock.read(&mut tmp) {
                        Ok(0) => break,
                        Ok(n) => buf.extend_from_slice(&tmp[..n]),
                        Err(_) => break,
                    }
                    if buf.len() > 8192 {
                        break;
                    }
                }
                let body = format!(
                    "HTTP/1.1 302 Found\r\nLocation: {redirect_to}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                );
                let _ = sock.write_all(body.as_bytes());
            }
        });
        let http = reqwest::blocking::Client::builder()
            .timeout(Duration::from_secs(5))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap();
        let auth = Auth {
            server: format!("http://{addr}"),
            user_id: "uid".into(),
            token: "tok".into(),
            username: "ada".into(),
            name: "Ada".into(),
        };
        let err = get_capped(
            &http,
            &auth,
            &origin,
            64,
            Duration::from_secs(5),
            "download",
        )
        .unwrap_err();
        assert_eq!(err.to_string(), "too many redirects");
    }
}
