//! External login on the 0.74.3 password form and the token route.
//!
//! `packages/rocketchat-ui-login/client/login/form.js` submits the same email
//! and password fields, then picks the Meteor method:
//! `loginWithPassword`, `loginWithLDAP` when `LDAP_Enable` is set, and
//! `loginWithCrowd` when `CROWD_Enable` is set. Crowd is assigned second, so
//! it wins when both settings are on. The setting id is `CROWD_Enable`
//! (`packages/rocketchat-crowd/server/settings.js`), public like `LDAP_Enable`.
//!
//! Both helpers call `Accounts.callLoginMethod`. REST `POST /api/v1/login`
//! forwards that object: `loginCompatibility` returns the body unchanged when
//! it has no `password` field (`packages/rocketchat-api/server/api.js`).
//!
//! Token login is the route `/login-token/:token` in
//! `packages/rocketchat-token-login/client/login_token_client.js`. It calls
//! `login` with `{ loginToken }`. The handler reads `services.loginToken.token`
//! and removes it. This desktop shell has no separate server field on the web
//! form, so Connect on that absolute URL is the same navigation.

use serde_json::{json, Value};

use crate::login_payload;

/// Which `login` object the password form sends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoginKind {
    Password,
    Ldap,
    Crowd,
}

/// `LDAP_Enable` and `CROWD_Enable` from one `settings.public` body.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LoginFlags {
    pub ldap: bool,
    pub crowd: bool,
}

/// A failed form login. `ask_code` is the `TOTPPassword.js` retry, which wraps
/// `loginWithPassword` only. LDAP and Crowd do not open that dialog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoginError {
    pub message: String,
    pub ask_code: bool,
}

impl std::fmt::Display for LoginError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for LoginError {}

/// `GET /api/v1/settings.public` for the two ids the form reads before submit.
pub fn login_flags_path() -> String {
    let query = json!({ "_id": { "$in": ["LDAP_Enable", "CROWD_Enable"] } }).to_string();
    format!(
        "/api/v1/settings.public?count=2&query={}",
        percent_encode(&query)
    )
}

/// Boolean `value: true` only. A missing row is the setting's default, off.
pub fn login_flags_from_public(body: &Value) -> LoginFlags {
    LoginFlags {
        ldap: setting_enabled(body, "LDAP_Enable"),
        crowd: setting_enabled(body, "CROWD_Enable"),
    }
}

/// The form's `if` chain. Crowd overwrites LDAP.
pub fn login_kind(flags: LoginFlags) -> LoginKind {
    if flags.crowd {
        LoginKind::Crowd
    } else if flags.ldap {
        LoginKind::Ldap
    } else {
        LoginKind::Password
    }
}

/// The JSON object `Meteor.call('login', …)` receives for this submit.
///
/// The username is `s.trim`'d. The password is not. A TOTP `code` is added
/// only for `loginWithPassword`, which is the method `TOTPPassword.js` patches.
pub fn login_request(kind: LoginKind, username: &str, password: &str, code: Option<&str>) -> Value {
    let username = username.trim();
    match kind {
        LoginKind::Password => login_payload(username, password, code),
        LoginKind::Ldap => json!({
            "ldap": true,
            "username": username,
            "ldapPass": password,
            "ldapOptions": {},
        }),
        LoginKind::Crowd => json!({
            "crowd": true,
            "username": username,
            "crowdPassword": password,
        }),
    }
}

/// `ask_code` when this attempt was `loginWithPassword` and the server said
/// `totp-required`. LDAP and Crowd keep the server text and do not ask.
pub fn login_failure(kind: LoginKind, message: impl Into<String>) -> LoginError {
    let message = message.into();
    let ask_code = kind == LoginKind::Password && crate::is_totp_required(&message);
    LoginError { message, ask_code }
}

/// Origin plus token from `/login-token/:token`. Anything else is `None`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoginTokenLink {
    pub server: String,
    pub token: String,
}

pub fn parse_login_token_url(input: &str) -> Option<LoginTokenLink> {
    let url = url::Url::parse(input.trim()).ok()?;
    if url.scheme() != "http" && url.scheme() != "https" {
        return None;
    }
    let mut segments = url.path_segments()?;
    if segments.next()? != "login-token" {
        return None;
    }
    let token = segments.next()?.to_string();
    if token.is_empty() || segments.any(|segment| !segment.is_empty()) {
        return None;
    }
    let server = url.origin().ascii_serialization();
    if server == "null" || server.is_empty() {
        return None;
    }
    Some(LoginTokenLink { server, token })
}

/// Body `loginCompatibility` passes through to the `login-token` handler.
pub fn login_token_body(token: &str) -> Value {
    json!({ "loginToken": token })
}

fn setting_enabled(body: &Value, id: &str) -> bool {
    body.get("settings")
        .and_then(Value::as_array)
        .and_then(|rows| {
            rows.iter()
                .find(|row| row.get("_id").and_then(Value::as_str) == Some(id))
        })
        .and_then(|row| row.get("value"))
        .and_then(Value::as_bool)
        == Some(true)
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
        login_failure, login_flags_from_public, login_flags_path, login_kind, login_request,
        login_token_body, parse_login_token_url, LoginFlags, LoginKind,
    };
    use serde_json::json;

    fn flags(ldap: bool, crowd: bool) -> LoginFlags {
        LoginFlags { ldap, crowd }
    }

    #[test]
    fn form_picks_password_then_ldap_then_crowd() {
        assert_eq!(login_kind(flags(false, false)), LoginKind::Password);
        assert_eq!(login_kind(flags(true, false)), LoginKind::Ldap);
        assert_eq!(login_kind(flags(false, true)), LoginKind::Crowd);
        assert_eq!(login_kind(flags(true, true)), LoginKind::Crowd);
    }

    #[test]
    fn public_settings_enable_only_a_boolean_true() {
        let body = json!({
            "success": true,
            "settings": [
                {"_id": "LDAP_Enable", "value": true},
                {"_id": "CROWD_Enable", "value": false}
            ]
        });
        assert_eq!(login_flags_from_public(&body), flags(true, false));
        let crowd = json!({
            "settings": [
                {"_id": "LDAP_Enable", "value": "true"},
                {"_id": "CROWD_Enable", "value": true}
            ]
        });
        assert_eq!(login_flags_from_public(&crowd), flags(false, true));
        assert_eq!(
            login_flags_from_public(&json!({"settings": []})),
            flags(false, false)
        );
        let path = login_flags_path();
        assert!(path.starts_with("/api/v1/settings.public?"));
        assert!(path.contains("LDAP_Enable"));
        assert!(path.contains("CROWD_Enable"));
        assert!(!path.contains(' '));
    }

    #[test]
    fn login_bodies_match_the_0743_helpers() {
        assert_eq!(
            login_request(LoginKind::Password, " ada ", "secret", None),
            json!({"username": "ada", "password": "secret"})
        );
        assert_eq!(
            login_request(LoginKind::Password, "ada", "secret", Some("123456")),
            json!({"username": "ada", "password": "secret", "code": "123456"})
        );
        assert_eq!(
            login_request(LoginKind::Ldap, " ada ", "secret", Some("123456")),
            json!({
                "ldap": true,
                "username": "ada",
                "ldapPass": "secret",
                "ldapOptions": {}
            })
        );
        assert_eq!(
            login_request(LoginKind::Crowd, "ada", "secret", None),
            json!({"crowd": true, "username": "ada", "crowdPassword": "secret"})
        );
    }

    #[test]
    fn totp_prompt_stays_on_the_password_method() {
        let password = login_failure(LoginKind::Password, "totp-required");
        assert!(password.ask_code);
        assert_eq!(password.message, "totp-required");
        let ldap = login_failure(LoginKind::Ldap, "totp-required");
        assert!(!ldap.ask_code);
        let crowd = login_failure(LoginKind::Crowd, "TOTP Required");
        assert!(!crowd.ask_code);
        let invalid = login_failure(LoginKind::Password, "totp-invalid");
        assert!(!invalid.ask_code);
    }

    #[test]
    fn login_token_route_is_the_origin_and_one_segment() {
        let link = parse_login_token_url("https://chat.example/login-token/abc").unwrap();
        assert_eq!(link.server, "https://chat.example");
        assert_eq!(link.token, "abc");
        assert_eq!(login_token_body(&link.token), json!({"loginToken": "abc"}));

        let port = parse_login_token_url("http://127.0.0.1:3000/login-token/tok/?x=1").unwrap();
        assert_eq!(port.server, "http://127.0.0.1:3000");
        assert_eq!(port.token, "tok");

        let auth = parse_login_token_url("https://user:pw@chat.example/login-token/abc/").unwrap();
        assert_eq!(auth.server, "https://chat.example");
        assert_eq!(auth.token, "abc");

        assert!(parse_login_token_url("https://chat.example/home").is_none());
        assert!(parse_login_token_url("https://chat.example/login-token").is_none());
        assert!(parse_login_token_url("https://chat.example/login-token/").is_none());
        assert!(parse_login_token_url("https://chat.example/login-token/a/b").is_none());
        assert!(parse_login_token_url("chat.example/login-token/abc").is_none());
    }
}
