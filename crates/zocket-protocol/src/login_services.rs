//! Login-screen external buttons from Rocket.Chat 0.74.3.
//!
//! `packages/rocketchat-ui-login/client/login/services.js` lists every
//! `ServiceConfiguration.configurations` document, sorted by `service`.
//! The web client receives that collection as
//! `meteor_accounts_loginServiceConfiguration` from the DDP publication
//! `meteor.loginServiceConfiguration` (`accounts-base` 1.4.3). The same
//! documents, with `secret` removed, are `GET /api/v1/service.configurations`
//! (`authRequired: false`).
//!
//! A click calls `Meteor['loginWith' + name](clientConfig)` (`services.js:81`).
//! SAML (`saml_client.js`) and CAS (`cas_client.js`) open a popup and, when
//! it closes, call `login` with a credential the server stored under the
//! client token. This client opens that URL in the system browser and polls
//! `POST /api/v1/login` until the credential is stored, the user cancels, or
//! the timeout. OAuth and Blockstack do not. The OAuth `credentialSecret` is
//! written only into the callback page (`end_of_popup_response.js:19`), and
//! Blockstack `userData` is produced only on `/_blockstack/validate`.

use std::collections::HashMap;
use std::time::Duration;

use base64::Engine;
use rand::Rng;
use serde_json::{json, Value};

/// How often to ask the server whether the browser finished.
/// The web client checks `popup.closed` every 100ms locally. A server poll
/// stays slower than that.
pub const EXTERNAL_POLL_INTERVAL: Duration = Duration::from_secs(1);

/// Stop waiting. CAS and SAML credential rows expire 60 seconds after the
/// browser stores them; the wait covers the time spent on the identity page.
pub const EXTERNAL_POLL_TIMEOUT: Duration = Duration::from_secs(180);

const UNMISTAKABLE: &str = "23456789ABCDEFGHJKLMNPQRSTWXYZabcdefghijkmnopqrstuvwxyz";
const SECRET_CHARS: &str = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789-_";

/// `services.js` `longinMethods`, then `s.capitalize`.
pub fn login_with_method(service: &str) -> String {
    let tail = match service {
        "meteor-developer" => "MeteorDeveloperAccount".to_string(),
        "linkedin" => "LinkedIn".to_string(),
        other => capitalize(other),
    };
    format!("loginWith{tail}")
}

/// `underscore.string` `capitalize`: first character uppercased, the rest unchanged.
pub fn capitalize(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        None => String::new(),
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
    }
}

/// Display name and icon class from `services.js` `loginService`.
pub fn service_presentation(service: &str) -> (String, String) {
    match service {
        "meteor-developer" => ("Meteor".to_string(), "meteor".to_string()),
        "github" => ("GitHub".to_string(), "github-circled".to_string()),
        "gitlab" => ("GitLab".to_string(), "gitlab".to_string()),
        "wordpress" => ("WordPress".to_string(), "wordpress".to_string()),
        other => (capitalize(other), other.to_string()),
    }
}

/// `.external-login` background when `buttonColor` is unset (`base_old.css`).
pub fn service_css_background(service: &str) -> &'static str {
    match service {
        "facebook" => "#325c99",
        "twitter" => "#02acec",
        "google" => "#dd4b39",
        "github" => "#4c4c4c",
        "gitlab" => "#373d47",
        "trello" => "#026aa7",
        "meteor-developer" => "#de4f4f",
        "wordpress" => "#1e8cbe",
        "linkedin" => "#1b86bc",
        _ => "#1d74f5",
    }
}

/// One row of the login button list.
#[derive(Debug, Clone, PartialEq)]
pub struct LoginService {
    pub service: String,
    pub display_name: String,
    pub icon: String,
    /// `buttonColor` when the document set a non-empty string. Otherwise "".
    pub button_color: String,
    pub button_label_color: String,
    pub button_label_text: String,
    pub login_method: String,
    document: Value,
}

impl LoginService {
    pub fn document(&self) -> &Value {
        &self.document
    }

    /// Text inside the button. The stylesheet uppercases it.
    pub fn caption(&self) -> String {
        let raw = if self.button_label_text.is_empty() {
            self.display_name.as_str()
        } else {
            self.button_label_text.as_str()
        };
        raw.to_uppercase()
    }

    pub fn background(&self) -> &str {
        if self.button_color.is_empty() {
            service_css_background(&self.service)
        } else {
            self.button_color.as_str()
        }
    }

    pub fn foreground(&self) -> &str {
        if self.button_label_color.is_empty() {
            "#ffffff"
        } else {
            self.button_label_color.as_str()
        }
    }
}

/// `GET /api/v1/service.configurations`. No auth. `secret` is excluded.
pub fn service_configurations_path() -> &'static str {
    "/api/v1/service.configurations"
}

/// Public settings the button handlers read that are not on every service row.
pub fn login_service_settings_path() -> String {
    let query = json!({
        "_id": {
            "$in": [
                "API_Gitlab_URL",
                "API_GitHub_Enterprise_URL",
                "Accounts_OAuth_Dolphin_URL",
                "API_Wordpress_URL",
                "CAS_login_url"
            ]
        }
    })
    .to_string();
    format!(
        "/api/v1/settings.public?count=5&query={}",
        percent_encode(&query)
    )
}

pub fn login_service_settings(body: &Value) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let Some(rows) = body.get("settings").and_then(Value::as_array) else {
        return out;
    };
    for row in rows {
        let Some(id) = row.get("_id").and_then(Value::as_str) else {
            continue;
        };
        if let Some(value) = row.get("value").and_then(Value::as_str) {
            out.insert(id.to_string(), value.to_string());
        }
    }
    out
}

/// Sorted button list. Rows without a `service` string are skipped.
/// A `secret` field is dropped if a caller left one in.
pub fn login_services(body: &Value) -> Vec<LoginService> {
    let rows = body
        .get("configurations")
        .and_then(Value::as_array)
        .or_else(|| body.as_array());
    let Some(rows) = rows else {
        return Vec::new();
    };
    let mut services: Vec<LoginService> = rows.iter().filter_map(login_service).collect();
    services.sort_by(|left, right| left.service.cmp(&right.service));
    services
}

fn login_service(value: &Value) -> Option<LoginService> {
    let service = value.get("service")?.as_str()?.to_string();
    if service.is_empty() {
        return None;
    }
    let mut document = value.clone();
    if let Some(object) = document.as_object_mut() {
        object.remove("secret");
    }
    let (display_name, icon) = service_presentation(&service);
    Some(LoginService {
        login_method: login_with_method(&service),
        button_color: optional_string(&document, "buttonColor"),
        button_label_color: optional_string(&document, "buttonLabelColor"),
        button_label_text: optional_string(&document, "buttonLabelText"),
        service,
        display_name,
        icon,
        document,
    })
}

fn optional_string(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
        .unwrap_or("")
        .to_string()
}

/// `Random.id()` — 17 characters from the unmistakable alphabet.
pub fn random_id() -> String {
    random_string(UNMISTAKABLE, 17)
}

/// `Random.secret()` — 43 characters, the OAuth `credentialToken`.
pub fn random_secret() -> String {
    random_string(SECRET_CHARS, 43)
}

/// `loginWithSaml`: `` `id-${Random.id()}` ``.
pub fn saml_credential_token() -> String {
    format!("id-{}", random_id())
}

fn random_string(alphabet: &str, count: usize) -> String {
    let mut rng = rand::thread_rng();
    let chars: Vec<char> = alphabet.chars().collect();
    (0..count)
        .map(|_| chars[rng.gen_range(0..chars.len())])
        .collect()
}

/// Why an OAuth button cannot finish outside a web view.
///
/// `login/services.js:81` calls `Meteor.loginWith*`, which is
/// `OAuth.launchLogin`. Meteor 1.8.0.1 (`.meteor/release` of Rocket.Chat
/// 0.74.3) then renders `packages/oauth/end_of_popup_response.js:19`, which
/// gives `credentialSecret` to `window.opener` or `localStorage`. The
/// redirect style stores it in `sessionStorage` and navigates without the
/// secret (`end_of_redirect_response.js:7`). `oauth_server.js:382` replaces
/// a `redirectUrl` that is not the app host, so a `127.0.0.1` listener is
/// not a redirect the 0.74.3 server will send. Electron 2.17.11 finishes
/// the popup inside its webview (`src/scripts/webview.js:77`,
/// `allowpopups`). `only_credential_secret_for_test` (`oauth_server.js:252`)
/// is a test hook the IdP callback does not set and this client does not send.
pub const OAUTH_BLOCK: &str = "OAuth credentialSecret reaches only window.opener or localStorage (Meteor 1.8.0.1 packages/oauth/end_of_popup_response.js:19, from login/services.js:81); a loopback redirectUrl is rejected (packages/oauth/oauth_server.js:382)";

/// Why the Blockstack button cannot finish outside a web view.
///
/// `loginWithBlockstack` calls `redirectToSignIn` (`client/main.js:31`)
/// with `redirectURI` `Meteor.absoluteUrl('_blockstack/validate')`
/// (`server/settings.js:13`). That page loads Blockstack `userData`
/// (`client/routes.js:39`) and posts `{ blockstack, authResponse, userData }`.
/// `handleAccessToken` requires `userData` (`server/tokenHandler.js:18`).
/// The authenticator sends `authResponse` to that server origin, not to a
/// loopback, and the transit key stays in the page that called
/// `redirectToSignIn`.
pub const BLOCKSTACK_BLOCK: &str = "redirectToSignIn returns to the server origin (packages/rocketchat-blockstack/server/settings.js:13) and userData is produced only in that page (client/routes.js:39)";

/// What a click does. `Browser` is opened, then the login body is polled.
#[derive(Debug, Clone, PartialEq)]
pub enum ExternalStart {
    Browser {
        url: String,
        body: Value,
    },
    /// The button is on screen, and this client cannot finish that login.
    Blocked {
        message: String,
    },
    /// `loginWithCas` returns immediately when `CAS_login_url` is empty.
    Silent,
}

/// Build the popup URL and the `POST /api/v1/login` body for one button.
///
/// `credential_token` is the client token (`id-` + id for SAML, `Random.id`
/// for CAS, `Random.secret` for OAuth). Tests pass a fixed token.
pub fn start_external_login(
    server: &str,
    service: &LoginService,
    settings: &HashMap<String, String>,
    credential_token: &str,
) -> ExternalStart {
    match service.login_method.as_str() {
        "loginWithSaml" => {
            let options = client_config(&service.document);
            let provider = options
                .get("provider")
                .and_then(Value::as_str)
                .unwrap_or("undefined")
                .to_string();
            ExternalStart::Browser {
                url: saml_authorize_url(server, &provider, credential_token),
                body: crate::saml_login_body(credential_token),
            }
        }
        "loginWithCas" => {
            let login_url = cas_setting_url(settings, &service.document);
            if login_url.is_empty() {
                return ExternalStart::Silent;
            }
            ExternalStart::Browser {
                url: cas_service_url(&login_url, server, credential_token),
                body: cas_login_body(credential_token),
            }
        }
        "loginWithBlockstack" => ExternalStart::Blocked {
            message: BLOCKSTACK_BLOCK.to_string(),
        },
        // The authorize URL is the one `OAuth.launchLogin` would open. The
        // secret still never leaves the callback page, so the click stops.
        _ => match oauth_authorize_url(server, service, settings, credential_token) {
            Some(_) => ExternalStart::Blocked {
                message: OAUTH_BLOCK.to_string(),
            },
            None => ExternalStart::Blocked {
                message: format!("Service {} not configured", service.service),
            },
        },
    }
}

/// `Meteor.absoluteUrl('_saml/authorize/' + provider + '/' + credentialToken)`.
pub fn saml_authorize_url(server: &str, provider: &str, credential_token: &str) -> String {
    absolute_url(
        server,
        &format!("_saml/authorize/{provider}/{credential_token}"),
    )
}

/// `CAS_login_url` plus `service=<appUrl>/_cas/<credentialToken>`.
/// `?` when the CAS URL has no `?`, otherwise `&` (`login_url.split('?').length > 1`).
pub fn cas_service_url(login_url: &str, server: &str, credential_token: &str) -> String {
    let delim = if login_url.contains('?') { '&' } else { '?' };
    let app = absolute_url(server, "").trim_end_matches('/').to_string();
    format!("{login_url}{delim}service={app}/_cas/{credential_token}")
}

/// `{ cas: { credentialToken } }`.
pub fn cas_login_body(credential_token: &str) -> Value {
    json!({ "cas": { "credentialToken": credential_token } })
}

/// `{ oauth: { credentialToken, credentialSecret: null } }`.
///
/// `Accounts.oauth.tryLoginAfterPopupClosed` sends this when the popup did
/// not hand the secret back. The 0.74.3 server then finds no credential.
/// This client does not poll it: [`OAUTH_BLOCK`].
pub fn oauth_login_body(credential_token: &str) -> Value {
    json!({
        "oauth": {
            "credentialToken": credential_token,
            "credentialSecret": null,
        }
    })
}

fn cas_setting_url(settings: &HashMap<String, String>, document: &Value) -> String {
    if let Some(url) = settings.get("CAS_login_url") {
        return url.clone();
    }
    optional_string(document, "login_url")
}

fn oauth_authorize_url(
    server: &str,
    service: &LoginService,
    settings: &HashMap<String, String>,
    credential_token: &str,
) -> Option<String> {
    let config = &service.document;
    let options = client_config(config);
    let style = login_style(config, &options).ok()?;
    let state = oauth_state(&style, credential_token, options.get("redirectUrl"));
    let name = service.service.as_str();
    let url = match name {
        "github" => Some(github_login_url(server, config, &state)),
        "google" => Some(google_login_url(server, config, &options, &state)),
        "facebook" => Some(facebook_login_url(server, config, &options, &state)),
        "twitter" => Some(twitter_login_url(server, &state)),
        "meteor-developer" => Some(meteor_developer_login_url(server, config, &options, &state)),
        "linkedin" => Some(linkedin_login_url(server, config, &options, &state)),
        "gitlab" => Some(package_login_url(
            server,
            name,
            config,
            gitlab_server(settings),
            "/oauth/authorize",
            "read_user",
            &state,
        )),
        "github_enterprise" => enterprise_server(settings).map(|host| {
            package_login_url(
                server,
                name,
                config,
                host,
                "/login/oauth/authorize",
                "openid",
                &state,
            )
        }),
        "dolphin" => dolphin_server(settings).map(|host| {
            package_login_url(
                server,
                name,
                config,
                host,
                "/m/oauth2/auth/",
                "basic",
                &state,
            )
        }),
        _ => custom_login_url(server, name, config, settings, &state),
    }?;
    if url.starts_with("http://") || url.starts_with("https://") {
        Some(url)
    } else {
        None
    }
}

fn client_config(document: &Value) -> Value {
    document
        .get("clientConfig")
        .filter(|value| value.is_object())
        .cloned()
        .unwrap_or_else(|| json!({}))
}

/// `OAuth._loginStyle`: options, then the service document, then `popup`.
fn login_style(config: &Value, options: &Value) -> Result<String, ()> {
    let style = non_empty_str(options, "loginStyle")
        .or_else(|| non_empty_str(config, "loginStyle"))
        .unwrap_or("popup");
    if style == "popup" || style == "redirect" {
        Ok(style.to_string())
    } else {
        Err(())
    }
}

fn non_empty_str<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value
        .get(key)
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
}

/// `OAuth._stateParam`. Meteor `JSON.stringify` field order does not matter:
/// the server parses the object.
fn oauth_state(login_style: &str, credential_token: &str, redirect_url: Option<&Value>) -> String {
    let mut state = json!({
        "loginStyle": login_style,
        "credentialToken": credential_token,
        "isCordova": false,
    });
    if login_style == "redirect" {
        if let Some(url) = redirect_url
            .and_then(Value::as_str)
            .filter(|url| !url.is_empty())
        {
            state
                .as_object_mut()
                .expect("state object")
                .insert("redirectUrl".to_string(), json!(url));
        }
    }
    base64::engine::general_purpose::STANDARD.encode(state.to_string())
}

/// `OAuth._redirectUri`. No `loginStyle` on the document adds `?close`.
fn redirect_uri(server: &str, service: &str, config: &Value) -> String {
    let base = absolute_url(server, &format!("_oauth/{service}"));
    if non_empty_str(config, "loginStyle").is_some() {
        base
    } else {
        format!("{base}?close")
    }
}

fn github_login_url(server: &str, config: &Value, state: &str) -> String {
    let client_id = optional_string(config, "clientId");
    let redirect = redirect_uri(server, "github", config);
    // Default scope is `['user:email']`, each piece `encodeURIComponent`, joined by `+`.
    let scope = encode_uri_component("user:email");
    format!(
        "https://github.com/login/oauth/authorize?client_id={client_id}&scope={scope}&redirect_uri={redirect}&state={state}"
    )
}

fn google_login_url(server: &str, config: &Value, options: &Value, state: &str) -> String {
    let mut pairs: Vec<(String, String)> = Vec::new();
    push_string_pairs(config.get("loginUrlParameters"), &mut pairs);
    push_string_pairs(options.get("loginUrlParameters"), &mut pairs);
    // `email` is required. `requestPermissions` defaults to `['profile']`.
    // Object key order is email, then profile.
    let scope = "email profile".to_string();
    pairs.retain(|(key, _)| {
        !matches!(
            key.as_str(),
            "response_type" | "client_id" | "scope" | "redirect_uri" | "state"
        )
    });
    pairs.push(("response_type".into(), "code".into()));
    pairs.push(("client_id".into(), optional_string(config, "clientId")));
    pairs.push(("scope".into(), scope));
    pairs.push((
        "redirect_uri".into(),
        redirect_uri(server, "google", config),
    ));
    pairs.push(("state".into(), state.to_string()));
    let query = pairs
        .into_iter()
        .map(|(key, value)| {
            format!(
                "{}={}",
                encode_uri_component(&key),
                encode_uri_component(&value)
            )
        })
        .collect::<Vec<_>>()
        .join("&");
    format!("https://accounts.google.com/o/oauth2/auth?{query}")
}

fn push_string_pairs(value: Option<&Value>, pairs: &mut Vec<(String, String)>) {
    let Some(extra) = value.and_then(Value::as_object) else {
        return;
    };
    for (key, item) in extra {
        let Some(text) = item.as_str() else {
            continue;
        };
        if let Some(existing) = pairs.iter_mut().find(|(name, _)| name == key) {
            existing.1 = text.to_string();
        } else {
            pairs.push((key.clone(), text.to_string()));
        }
    }
}

fn facebook_login_url(server: &str, config: &Value, options: &Value, state: &str) -> String {
    let app_id = optional_string(config, "appId");
    let redirect = redirect_uri(server, "facebook", config);
    let scope = "email";
    let mut url = format!(
        "https://www.facebook.com/v3.0/dialog/oauth?client_id={app_id}&redirect_uri={redirect}&display=popup&scope={scope}&state={state}"
    );
    if let Some(auth_type) = non_empty_str(options, "auth_type") {
        url.push_str("&auth_type=");
        url.push_str(&encode_uri_component(auth_type));
    }
    url
}

fn twitter_login_url(server: &str, state: &str) -> String {
    absolute_url(
        server,
        &format!("_oauth/twitter/?requestTokenAndRedirect=true&state={state}"),
    )
}

fn meteor_developer_login_url(
    server: &str,
    config: &Value,
    options: &Value,
    state: &str,
) -> String {
    let client_id = optional_string(config, "clientId");
    let mut url = format!(
        "https://www.meteor.com/oauth2/authorize?state={state}&response_type=code&client_id={client_id}"
    );
    if let Some(hint) = non_empty_str(options, "loginHint") {
        url.push_str("&user_email=");
        url.push_str(&encode_uri_component(hint));
    }
    url.push_str("&redirect_uri=");
    url.push_str(&redirect_uri(server, "meteor-developer", config));
    url
}

/// `pauli:linkedin-oauth@1.2.0`, the package Rocket.Chat 0.74.3 pins.
/// Authorize host is the pre-2019 LinkedIn OAuth2 URL. Scopes are
/// `r_basicprofile` and `r_emailaddress`, joined with `+`.
fn linkedin_login_url(server: &str, config: &Value, _options: &Value, state: &str) -> String {
    let client_id = optional_string(config, "clientId");
    let redirect = redirect_uri(server, "linkedin", config);
    format!(
        "https://www.linkedin.com/uas/oauth2/authorization?response_type=code&client_id={client_id}&redirect_uri={redirect}&state={state}&scope=r_basicprofile+r_emailaddress"
    )
}

fn gitlab_server(settings: &HashMap<String, String>) -> String {
    settings
        .get("API_Gitlab_URL")
        .map(|url| url.trim().trim_end_matches('/').to_string())
        .filter(|url| !url.is_empty())
        .unwrap_or_else(|| "https://gitlab.com".to_string())
}

fn enterprise_server(settings: &HashMap<String, String>) -> Option<String> {
    let url = settings.get("API_GitHub_Enterprise_URL")?.trim();
    if url.is_empty() {
        None
    } else {
        Some(url.to_string())
    }
}

fn dolphin_server(settings: &HashMap<String, String>) -> Option<String> {
    let url = settings.get("Accounts_OAuth_Dolphin_URL")?.trim();
    if url.is_empty() {
        None
    } else {
        Some(url.to_string())
    }
}

fn package_login_url(
    server: &str,
    service: &str,
    config: &Value,
    host: String,
    authorize_path: &str,
    scope: &str,
    state: &str,
) -> String {
    let authorize = join_server_path(&host, authorize_path);
    custom_query(server, service, config, &authorize, scope, state)
}

fn custom_login_url(
    server: &str,
    service: &str,
    config: &Value,
    settings: &HashMap<String, String>,
    state: &str,
) -> Option<String> {
    let server_url = non_empty_str(config, "serverURL")
        .map(str::to_string)
        .or_else(|| {
            if service == "wordpress" {
                settings
                    .get("API_Wordpress_URL")
                    .map(|url| url.trim().to_string())
                    .filter(|url| !url.is_empty())
            } else {
                None
            }
        })?;
    let authorize_path = non_empty_str(config, "authorizePath").unwrap_or("/oauth/authorize");
    let authorize =
        if authorize_path.starts_with("http://") || authorize_path.starts_with("https://") {
            authorize_path.to_string()
        } else {
            // `CustomOAuth.configure` concatenates serverURL and the path. It does not insert a slash.
            format!("{server_url}{authorize_path}")
        };
    let scope = non_empty_str(config, "scope").unwrap_or("openid");
    Some(custom_query(
        server, service, config, &authorize, scope, state,
    ))
}

fn join_server_path(server: &str, path: &str) -> String {
    if path.starts_with("http://") || path.starts_with("https://") {
        return path.to_string();
    }
    format!("{server}{path}")
}

fn custom_query(
    server: &str,
    service: &str,
    config: &Value,
    authorize: &str,
    scope: &str,
    state: &str,
) -> String {
    let client_id = optional_string(config, "clientId");
    let redirect = redirect_uri(server, service, config);
    let separator = if authorize.contains('?') { '&' } else { '?' };
    format!(
        "{authorize}{separator}client_id={client_id}&redirect_uri={redirect}&response_type=code&state={state}&scope={scope}"
    )
}

/// `Meteor.absoluteUrl(path)` with `ROOT_URL` equal to the server the user typed.
pub fn absolute_url(server: &str, path: &str) -> String {
    let mut url = server.trim().trim_end_matches('/').to_string();
    if !url.ends_with('/') {
        url.push('/');
    }
    let path = path.trim_start_matches('/');
    url.push_str(path);
    url
}

/// `encodeURIComponent`.
pub fn encode_uri_component(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z'
            | b'a'..=b'z'
            | b'0'..=b'9'
            | b'-'
            | b'_'
            | b'.'
            | b'!'
            | b'~'
            | b'*'
            | b'\''
            | b'('
            | b')' => out.push(byte as char),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// Login handler text when the credential row is not stored yet.
/// SAML and OAuth use the capital N. CAS uses a lowercase n.
pub fn credential_not_ready(message: &str) -> bool {
    message == "No matching login attempt found" || message == "no matching login attempt found"
}

/// One poll observation after an attempt, a cancel, or the deadline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PollEvent {
    NotReady,
    Success,
    Failed,
    Cancel,
    Timeout,
}

/// `Wait` asks again. Anything else stops the loop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PollStop {
    Wait,
    Done,
    Stopped,
}

pub fn poll_stop(event: PollEvent) -> PollStop {
    match event {
        PollEvent::NotReady => PollStop::Wait,
        PollEvent::Success => PollStop::Done,
        PollEvent::Failed | PollEvent::Cancel | PollEvent::Timeout => PollStop::Stopped,
    }
}

/// Cancel and the deadline are checked before a not-ready result is retried.
/// A successful login is kept even if cancel won the race after the response.
pub fn poll_event(cancelled: bool, timed_out: bool, attempt: Result<(), &str>) -> PollEvent {
    if attempt.is_ok() {
        return PollEvent::Success;
    }
    if cancelled {
        return PollEvent::Cancel;
    }
    if timed_out {
        return PollEvent::Timeout;
    }
    if credential_not_ready(attempt.unwrap_err()) {
        PollEvent::NotReady
    } else {
        PollEvent::Failed
    }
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
        absolute_url, capitalize, cas_login_body, cas_service_url, credential_not_ready,
        login_service_settings, login_services, login_with_method, oauth_authorize_url,
        oauth_login_body, poll_event, poll_stop, random_id, random_secret, saml_authorize_url,
        saml_credential_token, service_configurations_path, start_external_login, ExternalStart,
        LoginService, PollEvent, PollStop, BLOCKSTACK_BLOCK, EXTERNAL_POLL_INTERVAL,
        EXTERNAL_POLL_TIMEOUT, OAUTH_BLOCK, UNMISTAKABLE,
    };
    use crate::saml_login_body;
    use serde_json::json;
    use std::collections::HashMap;
    use std::time::Duration;

    fn sample_body() -> serde_json::Value {
        json!({
            "success": true,
            "configurations": [
                {
                    "service": "saml",
                    "buttonColor": "#112233",
                    "buttonLabelColor": "#abcdef",
                    "buttonLabelText": "SSO",
                    "clientConfig": { "provider": "okta" },
                    "secret": { "privateKey": "do-not-keep" }
                },
                {
                    "service": "github",
                    "clientId": "client-1",
                    "buttonLabelText": ""
                },
                {
                    "service": "cas",
                    "login_url": "https://cas.example/login",
                    "buttonLabelText": "Campus",
                    "buttonColor": "#13679A",
                    "buttonLabelColor": "#FFFFFF"
                },
                { "service": "meteor-developer", "clientId": "md-1" },
                {
                    "service": "wordpress",
                    "serverURL": "https://cms.example",
                    "authorizePath": "/oauth/authorize",
                    "scope": "auth",
                    "clientId": "wp-1"
                },
                { "service": "gitlab", "clientId": "gl-1" },
                {
                    "service": "custom-idp",
                    "custom": true,
                    "serverURL": "https://idp.example",
                    "authorizePath": "/oauth/authorize?audience=chat",
                    "scope": "openid",
                    "clientId": "cid",
                    "buttonColor": "#010203",
                    "buttonLabelText": "Acme"
                },
                { "service": "linkedin", "clientId": "li-1" },
                { "not": "a service" }
            ]
        })
    }

    fn names(services: &[LoginService]) -> Vec<&str> {
        services
            .iter()
            .map(|service| service.service.as_str())
            .collect()
    }

    #[test]
    fn buttons_follow_the_service_sort_and_the_label_rules() {
        let services = login_services(&sample_body());
        assert_eq!(
            names(&services),
            vec![
                "cas",
                "custom-idp",
                "github",
                "gitlab",
                "linkedin",
                "meteor-developer",
                "saml",
                "wordpress",
            ]
        );
        let by: HashMap<_, _> = services
            .iter()
            .map(|service| (service.service.as_str(), service))
            .collect();

        let meteor = by["meteor-developer"];
        assert_eq!(meteor.display_name, "Meteor");
        assert_eq!(meteor.icon, "meteor");
        assert_eq!(meteor.login_method, "loginWithMeteorDeveloperAccount");
        assert_eq!(meteor.button_color, "");
        assert_eq!(meteor.background(), "#de4f4f");
        assert_eq!(meteor.caption(), "METEOR");

        let github = by["github"];
        assert_eq!(github.display_name, "GitHub");
        assert_eq!(github.icon, "github-circled");
        assert_eq!(github.login_method, "loginWithGithub");
        assert_eq!(github.button_label_text, "");
        assert_eq!(github.background(), "#4c4c4c");
        assert_eq!(github.foreground(), "#ffffff");

        let gitlab = by["gitlab"];
        assert_eq!(gitlab.display_name, "GitLab");
        assert_eq!(gitlab.icon, "gitlab");

        let wordpress = by["wordpress"];
        assert_eq!(wordpress.display_name, "WordPress");
        assert_eq!(wordpress.icon, "wordpress");

        let saml = by["saml"];
        assert_eq!(saml.display_name, "Saml");
        assert_eq!(saml.login_method, "loginWithSaml");
        assert_eq!(saml.button_color, "#112233");
        assert_eq!(saml.button_label_color, "#abcdef");
        assert_eq!(saml.button_label_text, "SSO");
        assert_eq!(saml.background(), "#112233");
        assert_eq!(saml.foreground(), "#abcdef");
        assert_eq!(saml.caption(), "SSO");
        assert!(saml.document().get("secret").is_none());

        let cas = by["cas"];
        assert_eq!(cas.button_label_text, "Campus");
        assert_eq!(cas.button_color, "#13679A");
        assert_eq!(cas.button_label_color, "#FFFFFF");
        assert_eq!(cas.login_method, "loginWithCas");

        let custom = by["custom-idp"];
        assert_eq!(custom.display_name, "Custom-idp");
        assert_eq!(custom.button_color, "#010203");
        assert_eq!(custom.button_label_text, "Acme");
        assert_eq!(custom.caption(), "ACME");
        assert_eq!(login_with_method("linkedin"), "loginWithLinkedIn");
        assert_eq!(capitalize("github_enterprise"), "Github_enterprise");
        assert!(service_configurations_path().starts_with("/api/v1/service.configurations"));
    }

    #[test]
    fn saml_authorize_url_uses_the_provider_and_the_id_token() {
        assert_eq!(
            saml_authorize_url("https://chat.example", "okta", "id-abc"),
            "https://chat.example/_saml/authorize/okta/id-abc"
        );
        assert_eq!(
            saml_authorize_url("https://chat.example/", "okta", "id-abc"),
            "https://chat.example/_saml/authorize/okta/id-abc"
        );
        let token = saml_credential_token();
        assert!(token.starts_with("id-"));
        assert_eq!(token.len(), 3 + 17);
        assert!(token[3..].chars().all(|ch| UNMISTAKABLE.contains(ch)));
        let id = random_id();
        assert_eq!(id.len(), 17);
        assert!(id.chars().all(|ch| UNMISTAKABLE.contains(ch)));
    }

    #[test]
    fn cas_login_url_picks_the_delimiter_from_the_cas_url() {
        assert_eq!(
            cas_service_url("https://cas.example/login", "https://chat.example", "tok"),
            "https://cas.example/login?service=https://chat.example/_cas/tok"
        );
        assert_eq!(
            cas_service_url(
                "https://cas.example/login?renew=true",
                "https://chat.example/",
                "tok"
            ),
            "https://cas.example/login?renew=true&service=https://chat.example/_cas/tok"
        );
        let secret = random_secret();
        assert_eq!(secret.len(), 43);
    }

    #[test]
    fn saml_and_cas_login_bodies_are_the_0743_payloads() {
        assert_eq!(
            saml_login_body("id-abc"),
            json!({"saml": true, "credentialToken": "id-abc"})
        );
        assert_eq!(
            cas_login_body("tok"),
            json!({"cas": {"credentialToken": "tok"}})
        );
        assert_eq!(
            oauth_login_body("cred"),
            json!({"oauth": {"credentialToken": "cred", "credentialSecret": null}})
        );
    }

    #[test]
    fn click_builds_the_saml_cas_and_oauth_urls() {
        let services = login_services(&sample_body());
        let mut settings = HashMap::new();
        settings.insert("API_Gitlab_URL".into(), "https://gitlab.example/".into());
        settings.insert(
            "CAS_login_url".into(),
            "https://cas.example/login?renew=true".into(),
        );

        let saml = services.iter().find(|row| row.service == "saml").unwrap();
        match start_external_login("https://chat.example", saml, &settings, "id-abc") {
            ExternalStart::Browser { url, body } => {
                assert_eq!(url, "https://chat.example/_saml/authorize/okta/id-abc");
                assert_eq!(body, saml_login_body("id-abc"));
            }
            other => panic!("saml start {other:?}"),
        }

        let cas = services.iter().find(|row| row.service == "cas").unwrap();
        match start_external_login("https://chat.example", cas, &settings, "tok") {
            ExternalStart::Browser { url, body } => {
                assert_eq!(
                    url,
                    "https://cas.example/login?renew=true&service=https://chat.example/_cas/tok"
                );
                assert_eq!(body, cas_login_body("tok"));
            }
            other => panic!("cas start {other:?}"),
        }

        let github = services.iter().find(|row| row.service == "github").unwrap();
        let github_url = oauth_authorize_url("https://chat.example", github, &settings, "cred")
            .expect("github authorize url");
        assert!(github_url.starts_with(
            "https://github.com/login/oauth/authorize?client_id=client-1&scope=user%3Aemail&redirect_uri=https://chat.example/_oauth/github?close&state="
        ));
        let state = github_url.split("&state=").nth(1).unwrap();
        let json = decode_state(state);
        assert_eq!(json["loginStyle"], "popup");
        assert_eq!(json["credentialToken"], "cred");
        assert_eq!(json["isCordova"], false);
        assert!(matches!(
            start_external_login("https://chat.example", github, &settings, "cred"),
            ExternalStart::Blocked { ref message } if message == OAUTH_BLOCK
        ));

        let gitlab = services.iter().find(|row| row.service == "gitlab").unwrap();
        let gitlab_url = oauth_authorize_url("https://chat.example", gitlab, &settings, "cred")
            .expect("gitlab authorize url");
        assert!(gitlab_url.starts_with(
            "https://gitlab.example/oauth/authorize?client_id=gl-1&redirect_uri=https://chat.example/_oauth/gitlab?close&response_type=code&state="
        ));
        assert!(gitlab_url.ends_with("&scope=read_user"));
        assert!(matches!(
            start_external_login("https://chat.example", gitlab, &settings, "cred"),
            ExternalStart::Blocked { ref message } if message == OAUTH_BLOCK
        ));

        let custom = services
            .iter()
            .find(|row| row.service == "custom-idp")
            .unwrap();
        let custom_url = oauth_authorize_url("https://chat.example", custom, &settings, "cred")
            .expect("custom authorize url");
        assert!(custom_url
            .starts_with("https://idp.example/oauth/authorize?audience=chat&client_id=cid&"));
        assert!(matches!(
            start_external_login("https://chat.example", custom, &settings, "cred"),
            ExternalStart::Blocked { ref message } if message == OAUTH_BLOCK
        ));
    }

    #[test]
    fn empty_cas_url_does_not_open_and_blockstack_does_not_start() {
        let cas = login_services(&json!({
            "configurations": [{ "service": "cas", "login_url": "https://cas.example/login" }]
        }));
        let mut settings = HashMap::new();
        settings.insert("CAS_login_url".into(), "".into());
        assert_eq!(
            start_external_login("https://chat.example", &cas[0], &settings, "tok"),
            ExternalStart::Silent
        );

        let block = login_services(&json!({
            "configurations": [{ "service": "blockstack" }]
        }));
        assert_eq!(
            start_external_login("https://chat.example", &block[0], &settings, "tok"),
            ExternalStart::Blocked {
                message: BLOCKSTACK_BLOCK.to_string(),
            }
        );
        assert_eq!(block[0].display_name, "Blockstack");
        assert!(BLOCKSTACK_BLOCK.contains("settings.js:13"));
        assert!(BLOCKSTACK_BLOCK.contains("routes.js:39"));
        assert!(OAUTH_BLOCK.contains("end_of_popup_response.js:19"));
        assert!(OAUTH_BLOCK.contains("oauth_server.js:382"));

        let bare = login_services(&json!({
            "configurations": [{ "service": "acme", "custom": true }]
        }));
        assert_eq!(
            start_external_login("https://chat.example", &bare[0], &settings, "cred"),
            ExternalStart::Blocked {
                message: "Service acme not configured".to_string(),
            }
        );
    }

    #[test]
    fn poll_stops_on_success_and_on_cancel() {
        assert_eq!(poll_stop(PollEvent::Success), PollStop::Done);
        assert_eq!(poll_stop(PollEvent::Cancel), PollStop::Stopped);
        assert_eq!(poll_stop(PollEvent::NotReady), PollStop::Wait);
        assert_eq!(poll_stop(PollEvent::Timeout), PollStop::Stopped);
        assert_eq!(poll_stop(PollEvent::Failed), PollStop::Stopped);

        assert_eq!(
            poll_event(false, false, Err("No matching login attempt found")),
            PollEvent::NotReady
        );
        assert_eq!(
            poll_event(false, false, Err("no matching login attempt found")),
            PollEvent::NotReady
        );
        assert_eq!(
            poll_event(true, false, Err("No matching login attempt found")),
            PollEvent::Cancel
        );
        assert_eq!(poll_event(true, true, Ok(())), PollEvent::Success);
        assert_eq!(
            poll_event(false, true, Err("No matching login attempt found")),
            PollEvent::Timeout
        );
        assert_eq!(
            poll_event(false, false, Err("User not found")),
            PollEvent::Failed
        );
        assert!(credential_not_ready("No matching login attempt found"));
        assert!(!credential_not_ready("Unauthorized"));
        assert!(EXTERNAL_POLL_INTERVAL >= Duration::from_millis(500));
        assert!(EXTERNAL_POLL_INTERVAL <= Duration::from_secs(5));
        assert!(EXTERNAL_POLL_TIMEOUT >= Duration::from_secs(60));
        assert_eq!(poll_stop(poll_event(false, false, Ok(()))), PollStop::Done);
        assert_eq!(
            poll_stop(poll_event(
                true,
                false,
                Err("no matching login attempt found")
            )),
            PollStop::Stopped
        );
    }

    #[test]
    fn public_settings_keep_string_values() {
        let body = json!({
            "settings": [
                {"_id": "CAS_login_url", "value": "https://cas.example/login"},
                {"_id": "API_Gitlab_URL", "value": true}
            ]
        });
        let map = login_service_settings(&body);
        assert_eq!(
            map.get("CAS_login_url").map(String::as_str),
            Some("https://cas.example/login")
        );
        assert!(!map.contains_key("API_Gitlab_URL"));
    }

    #[test]
    fn absolute_url_matches_meteor_joining() {
        assert_eq!(
            absolute_url("https://chat.example", "_oauth/github"),
            "https://chat.example/_oauth/github"
        );
        assert_eq!(
            absolute_url("https://chat.example/", "/_oauth/github"),
            "https://chat.example/_oauth/github"
        );
    }

    fn decode_state(state: &str) -> serde_json::Value {
        use base64::Engine;
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(state)
            .expect("state base64");
        serde_json::from_slice(&bytes).expect("state json")
    }
}
