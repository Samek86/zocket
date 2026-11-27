//! External login on the 0.74.3 password form and the token routes.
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
//! The form callback then branches on `error.error`: `no-valid-email` opens
//! the email-verification state (`sendConfirmationEmail`),
//! `error-user-is-not-activated` toasts `Wait_activation_warning`, and every
//! other failure toasts `User_not_found_or_incorrect_password`. TOTP wraps
//! `loginWithPassword` only.
//!
//! Token entry points this shell can take from a pasted URL:
//! `/login-token/:token` (`login_token_client.js`) posts `{ loginToken }`.
//! `?resumeToken=` (`client/startup/loginViaQuery.js`) posts `{ resume }`.
//! `/home?saml_idp_credentialToken=` (`client/routes/router.js`) posts
//! `{ saml: true, credentialToken }`. The SAML button, OAuth, CAS, iframe,
//! and Blockstack each open a browser popup or an embedded page. This client
//! has no browser surface, so those controls stay unreachable.

use std::sync::OnceLock;

use regex::Regex;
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
    pub kind: LoginKind,
}

impl std::fmt::Display for LoginError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for LoginError {}

/// What `form.js` does with a failed `loginWithPassword`, `loginWithLDAP`, or
/// `loginWithCrowd` callback. The message is the REST `error` code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoginOutcome {
    /// `TOTPPassword.js` opens the code dialog. Password method only.
    AskCode,
    /// A wrong authenticator or backup code. Password method only.
    InvalidCode,
    /// `error.error === 'no-valid-email'` switches to email verification.
    VerifyEmail,
    /// `error-user-is-not-activated` toasts `Wait_activation_warning`.
    NotActivated,
    /// Every other failure toasts `User_not_found_or_incorrect_password`.
    Rejected,
}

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
    LoginError {
        message,
        ask_code,
        kind,
    }
}

/// The `form.js` submit callback, after the TOTP wrapper has had its turn.
pub fn login_outcome(kind: LoginKind, message: &str) -> LoginOutcome {
    if kind == LoginKind::Password && crate::is_totp_required(message) {
        return LoginOutcome::AskCode;
    }
    if kind == LoginKind::Password && crate::is_totp_invalid(message) {
        return LoginOutcome::InvalidCode;
    }
    if message == "no-valid-email" {
        return LoginOutcome::VerifyEmail;
    }
    if message == "error-user-is-not-activated" {
        return LoginOutcome::NotActivated;
    }
    LoginOutcome::Rejected
}

/// Login-state checks in `form.js` `validate`. A string of spaces is truthy,
/// so only `""` is invalid. The username check is reported first.
pub fn login_field_error(username: &str, password: &str) -> Option<&'static str> {
    if username.is_empty() {
        return Some("Invalid_email");
    }
    if password.is_empty() {
        return Some("Invalid_pass");
    }
    None
}

/// `form.js` email test: `/\b[A-Z0-9._%+-]+@[A-Z0-9.-]+\.[A-Z]+\b/i`.
pub fn email_is_valid(email: &str) -> bool {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN
        .get_or_init(|| {
            Regex::new(r"(?i)\b[A-Z0-9._%+-]+@[A-Z0-9.-]+\.[A-Z]+\b").expect("email pattern")
        })
        .is_match(email)
}

/// `Meteor.call('sendConfirmationEmail', s.trim(email))`.
pub fn confirmation_email_params(email: &str) -> Value {
    json!([email.trim()])
}

/// A pasted URL that logs in without the password form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoginLink {
    /// `/login-token/:token` → `{ loginToken }`.
    ServiceToken { server: String, token: String },
    /// `?resumeToken=` → `Meteor.loginWithToken` → `{ resume }`.
    ResumeToken { server: String, token: String },
    /// `/home?saml_idp_credentialToken=` → `{ saml: true, credentialToken }`.
    SamlCredential { server: String, token: String },
}

impl LoginLink {
    pub fn server(&self) -> &str {
        match self {
            Self::ServiceToken { server, .. }
            | Self::ResumeToken { server, .. }
            | Self::SamlCredential { server, .. } => server,
        }
    }

    pub fn token(&self) -> &str {
        match self {
            Self::ServiceToken { token, .. }
            | Self::ResumeToken { token, .. }
            | Self::SamlCredential { token, .. } => token,
        }
    }
}

/// Origin plus token from `/login-token/:token`. Anything else is `None`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoginTokenLink {
    pub server: String,
    pub token: String,
}

pub fn parse_login_token_url(input: &str) -> Option<LoginTokenLink> {
    match parse_login_link(input)? {
        LoginLink::ServiceToken { server, token } => Some(LoginTokenLink { server, token }),
        _ => None,
    }
}

/// The login URL the add-server field and the login server field accept.
///
/// The path token wins, because that route is the page. On `/home` the SAML
/// query wins over `resumeToken`, because `router.js` handles that page.
/// `resumeToken` is read on every other URL, matching `loginViaQuery.js`.
/// The index route `FlowRouter.go('home')` drops the query, so
/// `/?saml_idp_credentialToken=` is not a SAML login.
pub fn parse_login_link(input: &str) -> Option<LoginLink> {
    let url = url::Url::parse(input.trim()).ok()?;
    if url.scheme() != "http" && url.scheme() != "https" {
        return None;
    }
    let server = url.origin().ascii_serialization();
    if server == "null" || server.is_empty() {
        return None;
    }
    let segments: Vec<&str> = url
        .path_segments()
        .map(|parts| parts.filter(|part| !part.is_empty()).collect())
        .unwrap_or_default();
    if let [head, token] = segments.as_slice() {
        if *head == "login-token" && !token.is_empty() {
            return Some(LoginLink::ServiceToken {
                server,
                token: (*token).to_string(),
            });
        }
    }
    if segments.len() == 1 && segments[0] == "home" {
        if let Some(token) = query_first(&url, "saml_idp_credentialToken") {
            if !token.is_empty() {
                return Some(LoginLink::SamlCredential { server, token });
            }
        }
    }
    if let Some(token) = query_first(&url, "resumeToken") {
        if !token.is_empty() {
            return Some(LoginLink::ResumeToken { server, token });
        }
    }
    None
}

/// Body `loginCompatibility` passes through to the `login-token` handler.
pub fn login_token_body(token: &str) -> Value {
    json!({ "loginToken": token })
}

/// `Meteor.loginWithToken` → `{ resume }`. No `password` field, so REST
/// forwards it unchanged.
pub fn resume_login_body(token: &str) -> Value {
    json!({ "resume": token })
}

/// IdP-initiated SAML on the home route. No `password` field, so REST
/// forwards it to the `saml` login handler.
pub fn saml_login_body(credential_token: &str) -> Value {
    json!({
        "saml": true,
        "credentialToken": credential_token,
    })
}

fn query_first(url: &url::Url, key: &str) -> Option<String> {
    url.query_pairs()
        .find(|(name, _)| name == key)
        .map(|(_, value)| value.into_owned())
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
        confirmation_email_params, email_is_valid, login_failure, login_field_error,
        login_flags_from_public, login_flags_path, login_kind, login_outcome, login_request,
        login_token_body, parse_login_link, parse_login_token_url, resume_login_body,
        saml_login_body, LoginFlags, LoginKind, LoginLink, LoginOutcome,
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
        assert_eq!(password.kind, LoginKind::Password);
        assert_eq!(password.message, "totp-required");
        let ldap = login_failure(LoginKind::Ldap, "totp-required");
        assert!(!ldap.ask_code);
        assert_eq!(ldap.kind, LoginKind::Ldap);
        let crowd = login_failure(LoginKind::Crowd, "TOTP Required");
        assert!(!crowd.ask_code);
        let invalid = login_failure(LoginKind::Password, "totp-invalid");
        assert!(!invalid.ask_code);
    }

    #[test]
    fn form_callback_matches_login_with_password_ldap_and_crowd() {
        assert_eq!(
            login_outcome(LoginKind::Password, "totp-required"),
            LoginOutcome::AskCode
        );
        assert_eq!(
            login_outcome(LoginKind::Password, "totp-invalid"),
            LoginOutcome::InvalidCode
        );
        assert_eq!(
            login_outcome(LoginKind::Ldap, "totp-required"),
            LoginOutcome::Rejected
        );
        assert_eq!(
            login_outcome(LoginKind::Crowd, "LDAP-login-error"),
            LoginOutcome::Rejected
        );
        assert_eq!(
            login_outcome(LoginKind::Ldap, "no-valid-email"),
            LoginOutcome::VerifyEmail
        );
        assert_eq!(
            login_outcome(LoginKind::Password, "error-user-is-not-activated"),
            LoginOutcome::NotActivated
        );
        assert_eq!(
            login_outcome(LoginKind::Crowd, "Unauthorized"),
            LoginOutcome::Rejected
        );
    }

    #[test]
    fn login_fields_use_the_form_empty_checks() {
        assert_eq!(login_field_error("", "secret"), Some("Invalid_email"));
        assert_eq!(login_field_error("ada", ""), Some("Invalid_pass"));
        assert_eq!(login_field_error(" ", "secret"), None);
        assert_eq!(login_field_error("ada", " "), None);
        assert_eq!(login_field_error("ada", "secret"), None);
    }

    #[test]
    fn email_verification_uses_the_form_pattern_and_trimmed_call() {
        assert!(email_is_valid("ada@example.com"));
        assert!(email_is_valid("Ada@Example.COM"));
        assert!(email_is_valid("see ada@example.com today"));
        assert!(!email_is_valid(""));
        assert!(!email_is_valid("ada"));
        assert!(!email_is_valid("ada@example"));
        assert_eq!(
            confirmation_email_params("  ada@example.com  "),
            json!(["ada@example.com"])
        );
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

    #[test]
    fn pasted_urls_pick_the_route_that_0743_runs() {
        let service =
            parse_login_link("https://chat.example/login-token/abc?resumeToken=zzz").unwrap();
        assert_eq!(
            service,
            LoginLink::ServiceToken {
                server: "https://chat.example".into(),
                token: "abc".into(),
            }
        );

        let resume =
            parse_login_link("https://chat.example/channel/general?resumeToken=a%2Bb").unwrap();
        assert_eq!(
            resume,
            LoginLink::ResumeToken {
                server: "https://chat.example".into(),
                token: "a+b".into(),
            }
        );
        assert_eq!(resume_login_body(resume.token()), json!({"resume": "a+b"}));

        let plus = parse_login_link("http://127.0.0.1:3000/?resumeToken=a+b").unwrap();
        assert_eq!(plus.server(), "http://127.0.0.1:3000");
        assert_eq!(plus.token(), "a b");

        let saml = parse_login_link(
            "https://chat.example/home?saml_idp_credentialToken=id-1&resumeToken=zzz",
        )
        .unwrap();
        assert_eq!(
            saml,
            LoginLink::SamlCredential {
                server: "https://chat.example".into(),
                token: "id-1".into(),
            }
        );
        assert_eq!(
            saml_login_body(saml.token()),
            json!({"saml": true, "credentialToken": "id-1"})
        );

        let home_resume = parse_login_link("https://chat.example/home/?resumeToken=tok").unwrap();
        assert!(matches!(home_resume, LoginLink::ResumeToken { .. }));

        assert!(parse_login_link("https://chat.example/?saml_idp_credentialToken=id-1").is_none());
        assert!(parse_login_link("https://chat.example/home?saml_idp_credentialToken=").is_none());
        assert!(parse_login_link("https://chat.example/home?resumeToken=").is_none());
        assert!(parse_login_link("https://chat.example/login").is_none());
    }
}
