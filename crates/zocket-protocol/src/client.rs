use std::collections::{HashMap, VecDeque};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use tokio_tungstenite::{connect_async, tungstenite::Message};

use crate::ddp::{
    is_ping, message_from_value, method_call, parse_frame, parse_publication, LiveEvent, PubEvent,
};
use crate::directory::{self, BrowsePage, BrowseQuery};
use crate::group::activity_stamp;
use crate::presence::{parse_user_profile, parse_users_presence, user_info_path, UserProfile};
use crate::{
    Auth, ChatMessage, Error, FetchedFile, Member, Room, Session, SlashCommand, SlashMessage,
};

enum Command {
    /// Visible room plus every room `RoomManager` still has open.
    Watch {
        visible: String,
        open: Vec<String>,
    },
    Method {
        id: String,
        method: String,
        params: Value,
        reply: Option<Sender<Result<Value, String>>>,
    },
    /// One publication. Documents arrive on `events`; `ready` (or `nosub`) closes it.
    Subscribe {
        id: String,
        name: String,
        params: Value,
        events: Sender<PubEvent>,
    },
    Stop,
}

pub struct Rc0743Session {
    http: reqwest::blocking::Client,
    /// File, preview, and media GETs. Built with `redirect::Policy::none` so
    /// [`crate::net::get_capped`] can drop `X-Auth-Token` when a hop leaves
    /// the Rocket.Chat origin. reqwest 0.12 cannot strip that header itself.
    fetch: reqwest::blocking::Client,
    auth: Auth,
    commands: Mutex<Sender<Command>>,
    events: Mutex<Receiver<LiveEvent>>,
    /// Ids whose waiter gave up. The DDP thread drops a matching command
    /// instead of sending it. Shared so `call` can cancel after it returns.
    cancelled: Arc<Mutex<CancelledIds>>,
    next_call: std::sync::atomic::AtomicU64,
}

fn http_client() -> Result<reqwest::blocking::Client, Error> {
    // REST calls send `X-Auth-Token`. Stop a redirect that leaves the origin
    // or downgrades to http; the policy cannot remove the header.
    reqwest::blocking::Client::builder()
        .redirect(crate::net::redirect_policy())
        .timeout(Duration::from_secs(30))
        .user_agent("zocket")
        .build()
        .map_err(|err| Error::Message(err.to_string()))
}

/// `Policy::none` is required. [`crate::net::get_capped`] follows redirects
/// and attaches `requestCanAccessFiles` headers only on the session origin.
fn fetch_client() -> Result<reqwest::blocking::Client, Error> {
    reqwest::blocking::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|err| Error::Message(err.to_string()))
}

fn normalize(server: &str) -> Result<String, Error> {
    let server = server.trim().trim_end_matches('/').to_string();
    if !server.starts_with("http://") && !server.starts_with("https://") {
        return Err(Error::Message(
            "Server URL must start with http:// or https://".into(),
        ));
    }
    Ok(server)
}

/// REST errors from 0.74.3 carry `error` (and sometimes `errorType`) in the body.
fn read_json(response: reqwest::blocking::Response) -> Result<Value, Error> {
    let status = response.status();
    let body: Value = response.json().unwrap_or(Value::Null);
    if status.is_success() {
        return Ok(body);
    }
    let text = body
        .get("error")
        .and_then(|v| v.as_str())
        .or_else(|| body.get("message").and_then(|v| v.as_str()))
        .map(str::to_string)
        .unwrap_or_else(|| format!("HTTP {status}"));
    Err(Error::Message(text))
}

/// Like `read_json`, but an error string is `errorType` when the route set one.
fn read_api(response: reqwest::blocking::Response) -> Result<Value, Error> {
    let status = response.status();
    let body: Value = response.json().unwrap_or(Value::Null);
    if status.is_success() {
        return Ok(body);
    }
    Err(Error::Message(crate::rest_error_code(
        &body,
        status.as_u16(),
    )))
}

/// Marketplace `fetch` with no session headers.
pub fn fetch_public_json(url: &str) -> Result<Value, Error> {
    let response = http_client()?
        .get(url)
        .send()
        .map_err(|err| Error::Message(err.to_string()))?;
    read_json(response)
}

pub fn public_post(server: &str, path: &str, body: Value) -> Result<Value, Error> {
    let server = normalize(server)?;
    let response = http_client()?
        .post(format!("{server}{path}"))
        .json(&body)
        .send()
        .map_err(|err| Error::Message(err.to_string()))?;
    read_json(response)
}

pub fn public_json(server: &str, path: &str) -> Result<Value, Error> {
    let server = normalize(server)?;
    let response = http_client()?
        .get(format!("{server}{path}"))
        .send()
        .map_err(|err| Error::Message(err.to_string()))?;
    read_json(response)
}

/// One DDP method on a socket that is not logged in. `sendConfirmationEmail`
/// is `Meteor.call` from the login form, and it has no REST wrapper.
/// Percent-encode a query value (UTF-8 bytes, unreserved kept).
pub(crate) fn query_escape(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

pub fn call_public_method(server: &str, method: &str, params: Value) -> Result<Value, Error> {
    let server = normalize(server)?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|err| Error::Message(err.to_string()))?;
    runtime
        .block_on(public_method_call(&server, method, params))
        .map_err(Error::Message)
}

pub fn public_get(server: &str, path: &str) -> Result<(String, Vec<u8>), Error> {
    let server = normalize(server)?;
    let response = http_client()?
        .get(format!("{server}{path}"))
        .send()
        .map_err(|err| Error::Message(err.to_string()))?
        .error_for_status()
        .map_err(|err| Error::Message(err.to_string()))?;
    let kind = content_type(&response);
    // No smaller caller cap: this is the public re-export of an unauthenticated
    // GET, used for assets rather than a known small document.
    let bytes = crate::net::read_capped(response, crate::upload::FILE_DOWNLOAD_CAP, "download")?;
    Ok((kind, bytes))
}

/// Unauthenticated download of an absolute https URL (update assets).
/// Redirects are followed; no session headers exist to leak.
pub fn download_url(url: &str, cap: usize) -> Result<Vec<u8>, Error> {
    if !url.starts_with("https://") {
        return Err(Error::Message("download URL must be https".into()));
    }
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(300))
        .user_agent("zocket")
        .build()
        .map_err(|err| Error::Message(err.to_string()))?;
    let response = client
        .get(url)
        .send()
        .map_err(|err| Error::Message(err.to_string()))?
        .error_for_status()
        .map_err(|err| Error::Message(err.to_string()))?;
    crate::net::read_capped(response, cap, "download")
}

fn content_type(response: &reqwest::blocking::Response) -> String {
    response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string()
}

fn text(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string()
}

/// `data.userId` / `data.authToken` / `data.me` from a successful login or resume.
pub fn auth_from_login(server: &str, fallback_user: &str, body: &Value) -> Result<Auth, Error> {
    if body.get("status").and_then(|v| v.as_str()) != Some("success") {
        let message = body
            .get("error")
            .and_then(|v| v.as_str())
            .or_else(|| body.get("message").and_then(|v| v.as_str()))
            .unwrap_or("login failed");
        return Err(Error::Message(message.to_string()));
    }
    let data = body.get("data").cloned().unwrap_or(Value::Null);
    let me = data.get("me").cloned().unwrap_or(Value::Null);
    let username = me
        .get("username")
        .and_then(|v| v.as_str())
        .filter(|name| !name.is_empty())
        .unwrap_or(fallback_user)
        .to_string();
    let auth = Auth {
        server: server.to_string(),
        user_id: text(&data, "userId"),
        token: text(&data, "authToken"),
        username: username.clone(),
        name: me
            .get("name")
            .and_then(|v| v.as_str())
            .filter(|name| !name.is_empty())
            .unwrap_or(&username)
            .to_string(),
    };
    if auth.token.is_empty() || auth.user_id.is_empty() {
        return Err(Error::Message("login response had no resume token".into()));
    }
    Ok(auth)
}

fn login_flags(http: &reqwest::blocking::Client, server: &str) -> Result<crate::LoginFlags, Error> {
    let response = http
        .get(format!("{server}{}", crate::login_flags_path()))
        .send()
        .map_err(|err| Error::Message(err.to_string()))?;
    let body = read_json(response)?;
    Ok(crate::login_flags_from_public(&body))
}

fn login_miss(kind: crate::LoginKind, err: Error) -> crate::LoginError {
    crate::login_failure(kind, err.to_string())
}

/// `tryLogin` against one server. `LoggedIn` is a session. `EmbedOnly` is the
/// iframe page the web client would show. This client does not open that URL.
/// `reason` is [`crate::iframe_login::IFRAME_PAGE_BLOCK`]. `jar_cookie` is an
/// existing cookie jar header for the API host. Pass `None` when this process
/// has no jar.
pub enum IframeRun {
    Skipped,
    LoggedIn(Rc0743Session),
    EmbedOnly { url: String, reason: &'static str },
}

pub fn run_iframe_login(
    server: &str,
    moment: crate::iframe_login::IframeMoment,
    jar_cookie: Option<&str>,
) -> IframeRun {
    let Ok(body) = public_json(server, &crate::iframe_login::iframe_settings_path()) else {
        return IframeRun::Skipped;
    };
    let settings = crate::iframe_login::iframe_settings_from_public(&body);
    if !crate::iframe_login::should_try_login(&settings, moment) {
        return IframeRun::Skipped;
    }
    let outcome = match crate::iframe_login::api_endpoint(server, &settings.api_url) {
        Some(endpoint) => {
            let data = crate::iframe_login::call_iframe_api(
                server,
                &settings.api_method,
                &endpoint,
                jar_cookie,
            );
            crate::iframe_login::classify_api_body(&settings.page_url, data.as_ref())
        }
        None => crate::iframe_login::classify_api_body(&settings.page_url, None),
    };
    match outcome {
        crate::iframe_login::IframeApiOutcome::Login {
            body,
            embed_if_rejected,
        } => match Rc0743Session::login_with_body(server, body) {
            Ok(session) => IframeRun::LoggedIn(session),
            Err(_) => IframeRun::EmbedOnly {
                url: embed_if_rejected,
                reason: crate::iframe_login::IFRAME_PAGE_BLOCK,
            },
        },
        crate::iframe_login::IframeApiOutcome::EmbedOnly { url, reason } => {
            IframeRun::EmbedOnly { url, reason }
        }
    }
}

fn spawn_session(http: reqwest::blocking::Client, auth: Auth) -> Result<Rc0743Session, Error> {
    let fetch = fetch_client()?;
    let (commands_tx, commands_rx) = mpsc::channel();
    let (events_tx, events_rx) = mpsc::channel();
    let cancelled = Arc::new(Mutex::new(CancelledIds::new()));
    let ddp_auth = auth.clone();
    let ddp_cancelled = Arc::clone(&cancelled);
    std::thread::Builder::new()
        .name("zocket-ddp".into())
        .spawn(move || ddp_thread(ddp_auth, commands_rx, events_tx, ddp_cancelled))
        .map_err(|err| Error::Message(err.to_string()))?;
    Ok(Rc0743Session {
        http,
        fetch,
        auth,
        commands: Mutex::new(commands_tx),
        events: Mutex::new(events_rx),
        cancelled,
        next_call: std::sync::atomic::AtomicU64::new(1),
    })
}

impl Rc0743Session {
    pub fn login(server: &str, username: &str, password: &str) -> Result<Self, Error> {
        Self::login_with(server, username, password, None)
    }

    /// Form login. `code` is the TOTP or backup code `TOTPPassword.js` sends
    /// after a password login answers `totp-required`. LDAP and Crowd are
    /// selected in `login_for_form` from the public settings.
    pub fn login_with(
        server: &str,
        username: &str,
        password: &str,
        code: Option<&str>,
    ) -> Result<Self, Error> {
        Self::login_for_form(server, username, password, code)
            .map_err(|err| Error::Message(err.message))
    }

    /// The login form. Reads public `LDAP_Enable` / `CROWD_Enable` and posts
    /// the `loginWithPassword`, `loginWithLDAP`, or `loginWithCrowd` object.
    /// `LoginError::ask_code` is set only for the password method.
    pub fn login_for_form(
        server: &str,
        username: &str,
        password: &str,
        code: Option<&str>,
    ) -> Result<Self, crate::LoginError> {
        let server =
            normalize(server).map_err(|err| login_miss(crate::LoginKind::Password, err))?;
        let http = http_client().map_err(|err| login_miss(crate::LoginKind::Password, err))?;
        let flags = login_flags(&http, &server)
            .map_err(|err| login_miss(crate::LoginKind::Password, err))?;
        let kind = crate::login_kind(flags);
        let response = http
            .post(format!("{server}/api/v1/login"))
            .json(&crate::login_request(kind, username, password, code))
            .send()
            .map_err(|err| login_miss(kind, Error::Message(err.to_string())))?;
        let body = read_json(response).map_err(|err| login_miss(kind, err))?;
        let auth = auth_from_login(&server, username.trim(), &body)
            .map_err(|err| login_miss(kind, err))?;
        spawn_session(http, auth).map_err(|err| login_miss(kind, err))
    }

    /// `/login-token/:token`. `{ loginToken }` on `POST /api/v1/login`.
    pub fn login_with_token(server: &str, token: &str) -> Result<Self, Error> {
        let server = normalize(server)?;
        let token = token.trim();
        if token.is_empty() {
            return Err(Error::Message("missing login token".into()));
        }
        let http = http_client()?;
        let response = http
            .post(format!("{server}/api/v1/login"))
            .json(&crate::login_token_body(token))
            .send()
            .map_err(|err| Error::Message(err.to_string()))?;
        let body = read_json(response)?;
        let auth = auth_from_login(&server, "", &body)?;
        spawn_session(http, auth)
    }

    /// `/home?saml_idp_credentialToken=`. `{ saml, credentialToken }` on
    /// `POST /api/v1/login`. The button that opens `/_saml/authorize` uses the
    /// same body.
    pub fn login_with_saml(server: &str, credential_token: &str) -> Result<Self, Error> {
        if credential_token.is_empty() {
            return Err(Error::Message("missing SAML credential".into()));
        }
        Self::login_with_body(server, crate::saml_login_body(credential_token))
    }

    /// `POST /api/v1/login` with a body `loginCompatibility` forwards unchanged
    /// (no `password` field): SAML, CAS, and OAuth.
    pub fn login_with_body(server: &str, body: Value) -> Result<Self, Error> {
        let server = normalize(server)?;
        let http = http_client()?;
        let response = http
            .post(format!("{server}/api/v1/login"))
            .json(&body)
            .send()
            .map_err(|err| Error::Message(err.to_string()))?;
        let body = read_json(response)?;
        let auth = auth_from_login(&server, "", &body)?;
        spawn_session(http, auth)
    }

    /// Resume a stored session. `POST /api/v1/login` with `{resume: token}` is the
    /// 0.74.3 REST form of Meteor's resume login. The DDP thread then sends
    /// `{resume: token}` as well. An expired token is an error and is not retried.
    pub fn resume(server: &str, token: &str) -> Result<Self, Error> {
        let server = normalize(server)?;
        if token.is_empty() {
            return Err(Error::Message("missing resume token".into()));
        }
        let http = http_client()?;
        let response = http
            .post(format!("{server}/api/v1/login"))
            .json(&crate::resume_login_body(token))
            .send()
            .map_err(|err| Error::Message(err.to_string()))?;
        let body = read_json(response)?;
        let auth = auth_from_login(&server, "", &body)?;
        spawn_session(http, auth)
    }

    fn send_command(&self, command: Command) {
        if let Ok(sender) = self.commands.lock() {
            let _ = sender.send(command);
        }
    }

    fn cancel_id(&self, id: &str) {
        if let Ok(mut set) = self.cancelled.lock() {
            set.cancel(id);
        }
    }

    fn prefix(kind: &str) -> &'static str {
        match kind {
            "p" => "groups",
            "d" => "im",
            _ => "channels",
        }
    }

    /// `mentionedMessages`: messages in the room that mention the logged-in user.
    /// `limit` starts at 50 and grows by 50 when the list is scrolled to the bottom.
    pub fn mentioned(&self, room_id: &str, limit: i64) -> Result<Vec<ChatMessage>, Error> {
        self.message_publication("mentionedMessages", room_id, limit)
    }

    /// `starredMessages`: messages this user starred in the room.
    pub fn starred(&self, room_id: &str, limit: i64) -> Result<Vec<ChatMessage>, Error> {
        self.message_publication("starredMessages", room_id, limit)
    }

    /// `pinnedMessages`.
    pub fn pinned(&self, room_id: &str, limit: i64) -> Result<Vec<ChatMessage>, Error> {
        self.message_publication("pinnedMessages", room_id, limit)
    }

    /// `snippetedMessages`: messages in the room with `snippeted: true`.
    /// The 0.74.3 tab does not raise this limit on scroll.
    pub fn snippeted(&self, room_id: &str) -> Result<Vec<ChatMessage>, Error> {
        self.message_publication(
            "snippetedMessages",
            room_id,
            crate::history::FLEX_LIST_LIMIT,
        )
    }

    /// `snippetedMessage`: one snippet, for `/snippet/:id/:name`.
    pub fn snippet_message(&self, id: &str) -> Result<Option<Value>, Error> {
        let docs = self.subscribe("snippetedMessage", json!([id]))?;
        Ok(docs.into_iter().next())
    }

    fn message_publication(
        &self,
        name: &str,
        room_id: &str,
        limit: i64,
    ) -> Result<Vec<ChatMessage>, Error> {
        let limit = if limit > 0 {
            limit
        } else {
            crate::history::FLEX_LIST_LIMIT
        };
        let docs = self.subscribe(name, json!([room_id, limit]))?;
        let mut messages: Vec<ChatMessage> = docs.iter().map(message_from_value).collect();
        messages.sort_by(|a, b| b.ts.cmp(&a.ts));
        Ok(messages)
    }

    /// `roomFilesWithSearchText`. An empty `search` is the unfiltered list.
    pub fn room_files(&self, room_id: &str, search: &str) -> Result<Vec<Value>, Error> {
        self.room_files_limit(room_id, search, 50)
    }

    /// `roomFilesWithSearchText` with an explicit page size (the
    /// all-rooms attachments collection asks for more per room).
    pub fn room_files_limit(
        &self,
        room_id: &str,
        search: &str,
        limit: i64,
    ) -> Result<Vec<Value>, Error> {
        let text = if search.is_empty() {
            Value::Null
        } else {
            Value::String(search.to_string())
        };
        let mut docs = self.subscribe("roomFilesWithSearchText", json!([room_id, text, limit]))?;
        docs.sort_by(|a, b| {
            let stamp = |file: &Value| {
                file.get("uploadedAt")
                    .map(|v| crate::ddp::ts_string(Some(v)))
                    .unwrap_or_default()
            };
            stamp(b).cmp(&stamp(a))
        });
        Ok(docs)
    }

    /// `getUsersOfRoom(rid, showAll)`. `show_all` false is the online filter
    /// the members list opens with.
    pub fn users_of_room(&self, room_id: &str, show_all: bool) -> Result<(i64, Vec<Value>), Error> {
        let body = self.call("getUsersOfRoom", json!([room_id, show_all]))?;
        let total = body.get("total").and_then(|v| v.as_i64()).unwrap_or(0);
        let records = body
            .get("records")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        Ok((total, records))
    }

    /// Server-side message search over the FULL room history.
    ///
    /// REST `GET /api/v1/chat.search?roomId&searchText&count&offset`
    /// (0.74.3) searches every message in the room on the server, not
    /// just the history page the client has scrolled into. Verified live
    /// against the dev server: an old code-block message outside the
    /// loaded page is found. `messages.search` exists too but returned
    /// nothing on 0.74.3, so `chat.search` is the route.
    ///
    /// `search_all` (the `#global-search` checkbox / sidebar global
    /// search) fans the same REST search out over every joined room and
    /// merges by time. `limit` is the merged total; each room is asked
    /// for up to `limit` (paginated, see `collect_search_pages`) so an
    /// older match in a quiet room is not crowded out by a busy room.
    /// Room failures are counted in the outcome instead of being
    /// swallowed; if every room fails the search itself errors.
    pub fn search_messages(&self, room_id:&str, text:&str, search_all:bool, limit:i64) -> Result<Vec<ChatMessage>,Error> {
        Ok(self.search_messages_streaming(room_id,text,search_all,limit,&[],None,&mut |_|{},&mut |_,_|{})?.messages)
    }
    pub fn search_messages_streaming(
        &self,
        room_id: &str,
        text: &str,
        search_all: bool,
        limit: i64,
        known_rooms: &[String],
        cancel: Option<&std::sync::atomic::AtomicBool>,
        on_partial: &mut dyn FnMut(Vec<ChatMessage>),
        on_progress: &mut dyn FnMut(usize, usize),
    ) -> Result<SearchOutcome, Error> {
        let count = limit.max(1);
        // Every joined room, including ones never opened in this session:
        // subscriptions.get is the joined list (DMs and private groups
        // included), rooms.get and the caller's already-loaded sidebar
        // rooms are unioned in case either source omits a room type.
        // count=1000 asks for the whole joined list instead of a server
        // default page; ignored harmlessly where unsupported.
        let rooms = if search_all {
            let subs = self.get_json("/api/v1/subscriptions.get?count=1000").ok();
            let listed = self.get_json("/api/v1/rooms.get?count=1000").ok();
            if subs.is_none() && listed.is_none() {
                eprintln!("zocket: global search room list failed (subscriptions.get and rooms.get); searching {} known rooms", known_rooms.len() + 1);
            }
            joined_room_ids(room_id, known_rooms, subs.as_ref(), listed.as_ref())
        } else {
            vec![room_id.to_string()]
        };
        on_progress(0, rooms.len());
        // One search call per room is the only route when the server's
        // GlobalSearchEnabled setting is off (messageSearch with no room
        // returns empty then), but both transports are rate limited on a
        // stock 0.74.3: REST chat.search allows 10 calls/60s per endpoint
        // and DDP messageSearch 10 calls/10s per method. Fanning 170
        // rooms out at once therefore failed 167 of them with
        // too-many-requests. So: use the single global call when the
        // provider allows it, otherwise queue the rooms over both
        // transports (separate quotas), pace batches once a rate limit
        // is seen, and retry rate-limited rooms after the wait the
        // server names instead of counting them failed. Partial results
        // and progress stream as rooms complete; cancel stops the queue.
        if search_all && rooms.len() > 1 {
            if let Some(outcome) = self.global_search_once(text, count, &rooms, cancel) {
                on_progress(rooms.len(), rooms.len());
                on_partial(outcome.messages.clone());
                return Ok(outcome);
            }
        }
        #[derive(Clone, Copy, PartialEq)]
        enum Lane {
            Ddp,
            Rest,
        }
        struct Pending {
            rid: String,
            lane: Lane,
            tried_ddp: bool,
            tried_rest: bool,
            attempts: usize,
        }
        let mut pending: VecDeque<Pending> = rooms
            .iter()
            .enumerate()
            .map(|(index, rid)| Pending {
                rid: rid.clone(),
                // The first rooms ride the REST quota in parallel with
                // the DDP lane; the rest queue on DDP (6x the quota).
                lane: if search_all && index < 8 { Lane::Rest } else { Lane::Ddp },
                tried_ddp: false,
                tried_rest: false,
                attempts: 0,
            })
            .collect();
        let mut messages: Vec<ChatMessage> = Vec::new();
        let mut done = 0usize;
        let mut failed = 0usize;
        let mut first_error: Option<String> = None;
        let mut cancelled = false;
        let mut cursors: Vec<SearchCursor> = Vec::new();
        let mut ddp_paced = false;
        let mut ddp_next = std::time::Instant::now();
        let mut rest_next = std::time::Instant::now();
        while !pending.is_empty() {
            if cancel.is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Relaxed)) {
                cancelled = true;
                break;
            }
            let now = std::time::Instant::now();
            let mut batch: Vec<Pending> = Vec::new();
            let mut rest: VecDeque<Pending> = VecDeque::new();
            let (mut ddp_taken, mut rest_taken) = (0usize, 0usize);
            while let Some(item) = pending.pop_front() {
                let take = match item.lane {
                    Lane::Ddp => ddp_taken < 8 && (!ddp_paced || now >= ddp_next),
                    Lane::Rest => rest_taken < 8 && now >= rest_next,
                };
                if take {
                    match item.lane {
                        Lane::Ddp => ddp_taken += 1,
                        Lane::Rest => rest_taken += 1,
                    }
                    batch.push(item);
                } else {
                    rest.push_back(item);
                }
            }
            pending = rest;
            if batch.is_empty() {
                // Every queued room is cooling down; wait for the
                // earliest lane, in slices so cancel stays responsive.
                let wake = pending
                    .iter()
                    .map(|item| match item.lane {
                        Lane::Ddp => ddp_next,
                        Lane::Rest => rest_next,
                    })
                    .min()
                    .unwrap_or(now);
                if !sleep_until_cancel(wake, cancel) {
                    cancelled = true;
                    break;
                }
                continue;
            }
            let batch_start = std::time::Instant::now();
            let found: Vec<(Pending, Vec<ChatMessage>, Option<String>)> =
                std::thread::scope(|scope| {
                    let handles: Vec<_> = batch
                        .into_iter()
                        .map(|item| {
                            scope.spawn(move || {
                                let result = match item.lane {
                                    Lane::Ddp => self
                                        .call(
                                            "messageSearch",
                                            json!([server_search_text(text), item.rid, count]),
                                        )
                                        .map(|body| {
                                            body.pointer("/message/docs")
                                                .and_then(|v| v.as_array())
                                                .into_iter()
                                                .flatten()
                                                .map(message_from_value)
                                                .collect::<Vec<_>>()
                                        })
                                        .map_err(|err| err.to_string()),
                                    Lane::Rest => self
                                        .get_json(&chat_search_path(&item.rid, text, count, 0))
                                        .map(|body| {
                                            body.get("messages")
                                                .and_then(|v| v.as_array())
                                                .into_iter()
                                                .flatten()
                                                .map(message_from_value)
                                                .collect::<Vec<_>>()
                                        })
                                        .map_err(|err| err.to_string()),
                                };
                                match result {
                                    Ok(part) => (item, part, None),
                                    Err(error) => (item, Vec::new(), Some(error)),
                                }
                            })
                        })
                        .collect();
                    handles
                        .into_iter()
                        .filter_map(|h| h.join().ok())
                        .collect()
                });
            let mut retry: Vec<Pending> = Vec::new();
            for (mut item, mut part, error) in found {
                match item.lane {
                    Lane::Ddp => item.tried_ddp = true,
                    Lane::Rest => item.tried_rest = true,
                }
                item.attempts += 1;
                match error {
                    None => {
                        cursors.push(initial_search_cursor(&item.rid, &part, count, false));
                        messages.append(&mut part);
                        done += 1;
                    }
                    Some(error) if is_rate_limit_error(&error) && item.attempts < 60 => {
                        let wait = rate_wait_secs(&error);
                        match item.lane {
                            Lane::Ddp => {
                                ddp_paced = true;
                                // 10 calls/10s stock: an 8-room batch
                                // every 8.5s stays under it, and the
                                // server-named wait wins when longer.
                                ddp_next = (batch_start + Duration::from_millis(8500))
                                    .max(std::time::Instant::now() + Duration::from_secs(wait));
                                if !item.tried_rest && std::time::Instant::now() >= rest_next {
                                    item.lane = Lane::Rest;
                                }
                            }
                            Lane::Rest => {
                                rest_next =
                                    std::time::Instant::now() + Duration::from_secs(wait.max(1));
                                item.lane = Lane::Ddp;
                            }
                        }
                        retry.push(item);
                    }
                    Some(error)
                        if (item.lane == Lane::Ddp && !item.tried_rest)
                            || (item.lane == Lane::Rest && !item.tried_ddp) =>
                    {
                        eprintln!(
                            "zocket: search lane failed for one room, trying the other: {error}"
                        );
                        item.lane = match item.lane {
                            Lane::Ddp => Lane::Rest,
                            Lane::Rest => Lane::Ddp,
                        };
                        retry.push(item);
                    }
                    Some(error) => {
                        cursors.push(initial_search_cursor(&item.rid, &part, count, true));
                        messages.append(&mut part);
                        failed += 1;
                        done += 1;
                        eprintln!("zocket: search failed for one room: {error}");
                        if first_error.is_none() {
                            first_error = Some(error);
                        }
                    }
                }
            }
            // Retries go back at the front so progress order stays
            // roughly room order and a cooling lane does not starve
            // rooms behind it (the batch picker skips cooling lanes).
            for item in retry.into_iter().rev() {
                pending.push_front(item);
            }
            on_progress(done, rooms.len());
            let mut partial = messages.clone();
            partial.sort_by(|a, b| b.ts.cmp(&a.ts));
            partial.dedup_by(|a, b| a.id == b.id);
            partial.truncate(count as usize);
            on_partial(partial);
            if ddp_paced && pending.iter().any(|item| item.lane == Lane::Ddp) {
                if !sleep_until_cancel(ddp_next, cancel) {
                    cancelled = true;
                    break;
                }
            }
        }
        messages.sort_by(|a, b| b.ts.cmp(&a.ts));
        messages.dedup_by(|a, b| a.id == b.id);
        messages.truncate(count as usize);
        if failed > 0 {
            eprintln!(
                "zocket: search finished with {failed}/{} rooms failed, {} results",
                rooms.len(),
                messages.len()
            );
        }
        if !cancelled && !rooms.is_empty() && failed >= rooms.len() {
            return Err(Error::Message(format!(
                "search failed in all {} rooms: {}",
                rooms.len(),
                first_error.unwrap_or_else(|| "unknown error".to_string())
            )));
        }
        let has_older = cursors.iter().any(|cursor| !cursor.exhausted);
        Ok(SearchOutcome {
            messages,
            rooms_total: rooms.len(),
            rooms_failed: failed,
            first_error,
            cursors,
            scanned: 0,
            has_older,
        })
    }

    /// Single-call all-rooms search, when the server provider has
    /// GlobalSearchEnabled on: `messageSearch` with no room searches
    /// every room the user can access in one DDP call, so no fan-out
    /// and no rate-limit queue. With the setting off the same call
    /// returns empty docs (indistinguishable from no matches), so the
    /// provider flag is checked first and `None` falls back to the
    /// queued per-room search. A rate-limited or failed call also
    /// falls back rather than reporting a false empty result.
    fn global_search_once(
        &self,
        text: &str,
        count: i64,
        rooms: &[String],
        cancel: Option<&std::sync::atomic::AtomicBool>,
    ) -> Option<SearchOutcome> {
        if cancel.is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Relaxed)) {
            return None;
        }
        let provider = self.call("rocketchatSearch.getProvider", json!([])).ok()?;
        let enabled = provider
            .pointer("/settings/GlobalSearchEnabled")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        if !enabled {
            return None;
        }
        let body = self
            .call(
                "messageSearch",
                json!([server_search_text(text), Value::Null, count]),
            )
            .ok()?;
        let mut messages: Vec<ChatMessage> = body
            .pointer("/message/docs")
            .and_then(|v| v.as_array())
            .into_iter()
            .flatten()
            .map(message_from_value)
            .collect();
        messages.sort_by(|a, b| b.ts.cmp(&a.ts));
        messages.dedup_by(|a, b| a.id == b.id);
        let truncated = messages.len() as i64 >= count;
        messages.truncate(count as usize);
        // Cursors for the older-history walk: a truncated global page
        // may hide older matches in any room, so no room is exhausted
        // then; an untruncated page proves every room is done.
        let cursors = rooms
            .iter()
            .map(|rid| {
                let mine: Vec<ChatMessage> = messages
                    .iter()
                    .filter(|message| &message.room_id == rid)
                    .cloned()
                    .collect();
                let mut cursor = initial_search_cursor(rid, &mine, count, false);
                cursor.exhausted = !truncated;
                cursor
            })
            .collect::<Vec<_>>();
        let has_older = cursors.iter().any(|cursor| !cursor.exhausted);
        Some(SearchOutcome {
            messages,
            rooms_total: rooms.len(),
            rooms_failed: 0,
            first_error: None,
            cursors,
            scanned: 0,
            has_older,
        })
    }

    /// Expand a search (all rooms, or the single room's cursor) into
    /// older history. 0.74.3
    /// `chat.search` ignores `offset` and caps at 100 matches per room,
    /// so older matches are found by walking `loadHistory` backwards
    /// from each room cursor and matching locally. Each call scans at
    /// most 2000 messages per room (or collects `limit` matches per
    /// room); call again with the returned cursors to go further back.
    pub fn search_older_streaming(
        &self,
        text: &str,
        cursors: &[SearchCursor],
        limit: i64,
        cancel: Option<&std::sync::atomic::AtomicBool>,
        on_progress: &mut dyn FnMut(usize, usize),
    ) -> Result<SearchOutcome, Error> {
        let matcher = SearchMatcher::new(text);
        let active: Vec<SearchCursor> = cursors.iter().filter(|c| !c.exhausted).cloned().collect();
        on_progress(0, active.len());
        let mut messages = Vec::new();
        let mut out_cursors: Vec<SearchCursor> = cursors.iter().filter(|c| c.exhausted).cloned().collect();
        let mut failed = 0usize;
        let mut first_error = None;
        let mut scanned_total = 0usize;
        let mut done = 0usize;
        // loadHistory is a DDP method too (10 calls/10s stock), and a
        // room walk can need many pages: pace batches and retry
        // rate-limited rooms from their cursor instead of failing
        // them, same as the initial search queue.
        let mut queue: VecDeque<(SearchCursor, Vec<ChatMessage>, usize, usize)> = active
            .iter()
            .cloned()
            .map(|cursor| (cursor, Vec::new(), 0, 0))
            .collect();
        let mut paced = false;
        let mut next_batch = std::time::Instant::now();
        while !queue.is_empty() {
            if cancel.is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Relaxed)) {
                out_cursors.extend(queue.into_iter().map(|(cursor, _, _, _)| cursor));
                break;
            }
            if paced && !sleep_until_cancel(next_batch, cancel) {
                out_cursors.extend(queue.into_iter().map(|(cursor, _, _, _)| cursor));
                break;
            }
            let chunk: Vec<(SearchCursor, Vec<ChatMessage>, usize, usize)> =
                queue.drain(..queue.len().min(8)).collect();
            let chunk_len = chunk.len();
            let batch_start = std::time::Instant::now();
            let results: Vec<(SearchCursor, Vec<ChatMessage>, usize, usize, Option<String>)> =
                std::thread::scope(|scope| {
                    let handles: Vec<_> = chunk
                        .into_iter()
                        .map(|(cursor, found, scanned, attempts)| {
                            let matcher = &matcher;
                            scope.spawn(move || {
                                let mut cursor = cursor;
                                let mut found = found;
                                let mut scanned = scanned;
                                let mut error = None;
                                while found.len() < limit.max(1) as usize && scanned < 2000 {
                                    if cancel.is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Relaxed)) {
                                        break;
                                    }
                                    let before_ts = cursor.before.as_ref().map(|v| crate::ddp::ts_string(Some(v))).unwrap_or_default();
                                    match self.load_history(&cursor.room_id, cursor.before.as_ref(), 100, None) {
                                        Ok(page) => {
                                            if page.messages.is_empty() {
                                                cursor.exhausted = true;
                                                break;
                                            }
                                            let oldest = page.messages.iter().min_by(|a, b| a.ts.cmp(&b.ts)).cloned();
                                            scanned += page.messages.len();
                                            cursor.scanned += page.messages.len();
                                            for message in page.messages {
                                                if !before_ts.is_empty() && message.ts >= before_ts {
                                                    continue;
                                                }
                                                if matcher.matches(&message) {
                                                    found.push(message);
                                                }
                                            }
                                            match oldest {
                                                Some(oldest) if before_ts.is_empty() || oldest.ts < before_ts => {
                                                    cursor.before = oldest.raw.get("ts").cloned();
                                                }
                                                _ => {
                                                    cursor.exhausted = true;
                                                    break;
                                                }
                                            }
                                            if !page.has_more {
                                                cursor.exhausted = true;
                                                break;
                                            }
                                        }
                                        Err(err) => {
                                            error = Some(err.to_string());
                                            break;
                                        }
                                    }
                                }
                                (cursor, found, scanned, attempts + 1, error)
                            })
                        })
                        .collect();
                    handles
                        .into_iter()
                        .map(|h| h.join().unwrap_or_else(|_| (SearchCursor::default(), Vec::new(), 0, 1, Some("search thread panicked".to_string()))))
                        .collect()
                });
            let mut finished = 0usize;
            for (cursor, mut found, scanned, attempts, error) in results {
                if let Some(error) = &error {
                    if is_rate_limit_error(error) && attempts < 60 && !cursor.room_id.is_empty() {
                        paced = true;
                        next_batch = (batch_start + Duration::from_millis(8500)).max(
                            std::time::Instant::now()
                                + Duration::from_secs(rate_wait_secs(error)),
                        );
                        queue.push_back((cursor, found, scanned, attempts));
                        continue;
                    }
                }
                finished += 1;
                if !cursor.room_id.is_empty() {
                    out_cursors.push(cursor);
                }
                scanned_total += scanned;
                if let Some(error) = error {
                    failed += 1;
                    if first_error.is_none() {
                        first_error = Some(error);
                    }
                }
                messages.append(&mut found);
            }
            let _ = chunk_len;
            done += finished;
            on_progress(done, active.len());
        }
        messages.sort_by(|a, b| b.ts.cmp(&a.ts));
        messages.dedup_by(|a, b| a.id == b.id);
        messages.truncate(limit.max(1) as usize);
        let has_older = out_cursors.iter().any(|cursor| !cursor.exhausted);
        Ok(SearchOutcome {
            messages,
            rooms_total: cursors.len(),
            rooms_failed: failed,
            first_error,
            cursors: out_cursors,
            scanned: scanned_total,
            has_older,
        })
    }

    /// DDP `browseChannels`, the call `directory.js` makes.
    pub fn browse_channels(&self, query: &BrowseQuery) -> Result<BrowsePage, Error> {
        let body = self.call("browseChannels", directory::browse_channels_params(query))?;
        Ok(directory::parse_browse_page(&body))
    }

    /// REST `GET /api/v1/directory`. The route calls `browseChannels` with the same
    /// text, type, sort, offset and limit.
    pub fn directory(&self, query: &BrowseQuery) -> Result<BrowsePage, Error> {
        let body = self.get_json(&directory::directory_path(query))?;
        Ok(directory::parse_browse_page(&body))
    }

    /// DDP `roomNameExists`. The argument is the room name, despite the server
    /// parameter being called `rid`.
    pub fn room_name_exists(&self, name: &str) -> Result<bool, Error> {
        let body = self.call("roomNameExists", json!([name]))?;
        Ok(body.as_bool().unwrap_or(false))
    }

    /// DDP `createChannel` or `createPrivateGroup`.
    /// Returns the room object (`rid`, `name`) from `createRoom`.
    /// `extra.tokenpass` is set only for a private channel with Token Controlled Access.
    pub fn create_room(
        &self,
        private: bool,
        name: &str,
        members: &[String],
        read_only: bool,
        extra: &directory::RoomExtras,
    ) -> Result<Value, Error> {
        let method = if private {
            "createPrivateGroup"
        } else {
            "createChannel"
        };
        self.call(
            method,
            directory::create_room_params(name, members, read_only, extra),
        )
    }

    /// Publication `userAutocomplete`. `createChannel.js` subscribes with
    /// `{ term, exceptions }` and reads `username` / `name`.
    pub fn user_autocomplete(
        &self,
        term: &str,
        exceptions: &[String],
    ) -> Result<Vec<Value>, Error> {
        self.subscribe(
            "userAutocomplete",
            crate::user_autocomplete_params(term, exceptions),
        )
    }

    /// DDP `saveRoomSettings(rid, setting, value)`, one changed field.
    pub fn save_room_setting(
        &self,
        room_id: &str,
        setting: &str,
        value: Value,
    ) -> Result<Value, Error> {
        self.call(
            "saveRoomSettings",
            crate::save_room_settings_params(room_id, setting, value),
        )
    }

    /// DDP `archiveRoom`.
    pub fn archive_room(&self, room_id: &str) -> Result<Value, Error> {
        self.call("archiveRoom", crate::room_id_params(room_id))
    }

    /// DDP `unarchiveRoom`.
    pub fn unarchive_room(&self, room_id: &str) -> Result<Value, Error> {
        self.call("unarchiveRoom", crate::room_id_params(room_id))
    }

    /// DDP `cleanRoomHistory`, repeating while a page removes exactly 2000.
    pub fn clean_room_history(&self, room_id: &str, call: &crate::CleanCall) -> Result<i64, Error> {
        crate::run_clean_room_history(self, room_id, call)
    }

    /// DDP `mailMessages`.
    pub fn mail_messages(&self, draft: &crate::MailDraft) -> Result<Value, Error> {
        crate::send_mail(self, draft)
    }

    /// DDP `addUsersToRoom({ rid, users })`. `users` are usernames.
    pub fn add_users_to_room(&self, room_id: &str, users: &[String]) -> Result<Value, Error> {
        self.call(
            "addUsersToRoom",
            crate::add_users_to_room_params(room_id, users),
        )
    }

    /// DDP `spotlight` for the message `@` popup: other users, excluding the
    /// ones already listed. `messagePopupConfig.js` passes `{ users: true }`.
    pub fn spotlight_users(
        &self,
        text: &str,
        exclude: &[String],
        room_id: &str,
    ) -> Result<Vec<crate::SpotlightUser>, Error> {
        let body = self.call(
            "spotlight",
            crate::spotlight_user_params(text, exclude, room_id),
        )?;
        Ok(crate::parse_spotlight_users(&body))
    }

    /// DDP `spotlight` for the message `#` popup. `messagePopupConfig.js`
    /// passes `{ rooms: true }` and `null` usernames. The server omits rooms
    /// the caller is already subscribed to.
    pub fn spotlight_rooms(
        &self,
        text: &str,
        room_id: &str,
    ) -> Result<Vec<crate::SpotlightRoom>, Error> {
        let body = self.call("spotlight", crate::spotlight_room_params(text, room_id))?;
        Ok(crate::parse_spotlight_rooms(&body))
    }

    /// DDP `spotlight` for the sidebar toolbar.
    ///
    /// `toolbar.js` passes the stripped text, the current user plus local DM
    /// names, and `{ users, rooms }`. It does not pass a room id.
    pub fn spotlight_sidebar(
        &self,
        scope: &crate::SpotlightScope,
        me: &crate::SpotlightSelf,
        direct_names: &[String],
    ) -> Result<Value, Error> {
        self.call(
            "spotlight",
            crate::spotlight_sidebar_params(scope, me, direct_names),
        )
    }

    /// DDP `openRoom`. Spotlight opens a hidden subscription with this before
    /// showing the room (`packages/rocketchat-lib/client/lib/openRoom.js`).
    pub fn reopen_room(&self, room_id: &str) {
        self.fire("openRoom", crate::ddp::open_room_params(room_id));
    }

    /// REST `users.info`. The 0.74.3 user-info tab loads the same document
    /// through the `fullUserData` publication (`getFullUserData`).
    pub fn user_info(&self, user_id: &str, username: &str) -> Result<UserProfile, Error> {
        let body = self.get_json(&user_info_path(user_id, username))?;
        parse_user_profile(&body)
            .ok_or_else(|| Error::Message("users.info returned no user".into()))
    }

    /// DDP `blockUser` / `unblockUser`. `blocked` is the other user's id.
    pub fn set_block(&self, room_id: &str, blocked: &str, block: bool) -> Result<Value, Error> {
        let method = if block { "blockUser" } else { "unblockUser" };
        self.call(method, json!([{"rid": room_id, "blocked": blocked}]))
    }

    /// DDP `muteUserInRoom` / `unmuteUserInRoom`.
    pub fn set_mute(&self, room_id: &str, username: &str, mute: bool) -> Result<Value, Error> {
        let method = if mute {
            "muteUserInRoom"
        } else {
            "unmuteUserInRoom"
        };
        self.call(method, json!([{"rid": room_id, "username": username}]))
    }

    /// DDP `ignoreUser`. `ignore` false is Unignore.
    pub fn set_ignore(&self, room_id: &str, user_id: &str, ignore: bool) -> Result<Value, Error> {
        self.call(
            "ignoreUser",
            crate::ddp::ignore_user_params(room_id, user_id, ignore),
        )
    }

    /// DDP `unreadMessages` with the message document.
    ///
    /// `packages/rocketchat-message-mark-as-unread/client/actionButton.js`
    /// calls `Meteor.call('unreadMessages', message)`. On success the web
    /// client closes the room and routes home.
    pub fn mark_message_unread(&self, message: &ChatMessage) -> Result<Value, Error> {
        self.call(
            "unreadMessages",
            crate::ddp::unread_messages_params(message),
        )
    }

    /// DDP `getReadReceipts({ messageId })` from `readReceipts.js`.
    pub fn get_read_receipts(&self, message_id: &str) -> Result<Value, Error> {
        self.call(
            "getReadReceipts",
            crate::receipt::get_read_receipts_params(message_id),
        )
    }

    /// DDP `removeUserFromRoom`.
    pub fn remove_user(&self, room_id: &str, username: &str) -> Result<Value, Error> {
        self.call(
            "removeUserFromRoom",
            json!([{"rid": room_id, "username": username}]),
        )
    }

    /// DDP `addRoomOwner` / `removeRoomOwner` and the leader and moderator twins.
    pub fn set_room_role(
        &self,
        room_id: &str,
        user_id: &str,
        role: &str,
        add: bool,
    ) -> Result<Value, Error> {
        let method = match (role, add) {
            ("owner", true) => "addRoomOwner",
            ("owner", false) => "removeRoomOwner",
            ("leader", true) => "addRoomLeader",
            ("leader", false) => "removeRoomLeader",
            ("moderator", true) => "addRoomModerator",
            ("moderator", false) => "removeRoomModerator",
            _ => return Err(Error::Message("unknown room role".into())),
        };
        self.call(method, json!([room_id, user_id]))
    }

    /// DDP `createDirectMessage`. Directory opens a user with this, then the DM.
    pub fn create_direct_message(&self, username: &str) -> Result<String, Error> {
        let body = self.call("createDirectMessage", json!([username]))?;
        body.get("rid")
            .and_then(|v| v.as_str())
            .map(str::to_string)
            .ok_or_else(|| Error::Message("createDirectMessage returned no rid".into()))
    }

    /// DDP `getRoomByTypeAndName`. Directory opens a channel by its name.
    pub fn room_by_type_and_name(&self, kind: &str, name: &str) -> Result<Value, Error> {
        self.call("getRoomByTypeAndName", json!([kind, name]))
    }

    /// DDP `joinRoom`. Used when a directory channel is not in the subscription list.
    pub fn join_room(&self, room_id: &str) -> Result<Value, Error> {
        self.call("joinRoom", json!([room_id]))
    }

    /// A DDP method whose result the caller does not wait for. OTR uses this
    /// for `stream-notify-user`, the same call `Notifications.notifyUser` makes.
    pub fn emit(&self, method: &str, params: Value) {
        self.fire(method, params);
    }

    fn fire(&self, method: &str, params: Value) {
        let id = self
            .next_call
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.send_command(Command::Method {
            id: format!("fire-{id}"),
            method: method.into(),
            params,
            reply: None,
        });
    }

    /// `loadHistory(rid, end, limit, ls)`. `end` is the oldest loaded `ts`
    /// (`None` is the latest page). `ls` is the subscription last-seen date.
    /// Same arguments as `RoomHistoryManager.getMore`.
    pub fn load_history(
        &self,
        room_id: &str,
        end: Option<&Value>,
        limit: i64,
        ls: Option<&Value>,
    ) -> Result<crate::HistoryPage, Error> {
        let result = self.call(
            "loadHistory",
            crate::history::history_params(room_id, end, limit, ls),
        )?;
        Ok(crate::history::parse_history(&result, limit))
    }

    /// `loadSurroundingMessages(message, 50)`. Same arguments as
    /// `RoomHistoryManager.getSurroundingMessages` when the id is not loaded.
    pub fn load_surrounding(
        &self,
        message: &crate::ChatMessage,
    ) -> Result<crate::SurroundingPage, Error> {
        let result = self.call(
            "loadSurroundingMessages",
            crate::history::surrounding_params(message, crate::HISTORY_LIMIT),
        )?;
        crate::history::parse_surrounding(&result)
            .ok_or_else(|| Error::Message("loadSurroundingMessages returned no messages".into()))
    }

    /// `loadNextMessages(rid, end, 50)`. `end` is the newest loaded `ts`.
    /// Same arguments as `RoomHistoryManager.getMoreNext`.
    pub fn load_next(&self, room_id: &str, end: &Value) -> Result<crate::NextPage, Error> {
        let result = self.call(
            "loadNextMessages",
            crate::history::next_params(room_id, end, crate::HISTORY_LIMIT),
        )?;
        Ok(crate::history::parse_next(&result, crate::HISTORY_LIMIT))
    }

    /// `loadMissedMessages(rid, start)`. `start` is the newest non-temp `ts`.
    /// Same arguments as `RoomManager.loadMissedMessages` after reconnect.
    pub fn load_missed(
        &self,
        room_id: &str,
        start: &Value,
    ) -> Result<Vec<crate::ChatMessage>, Error> {
        let result = self.call(
            "loadMissedMessages",
            crate::history::missed_params(room_id, start),
        )?;
        Ok(crate::history::parse_missed(&result))
    }
}

impl Rc0743Session {
    /// Multipart `POST /api/v1/rooms.upload/:rid`, with byte progress and cancel.
    ///
    /// `transfer` is optional. Audio messages pass `None`. A file picked from
    /// the composer passes a `Transfer` so the bar can move and Cancel can
    /// abort the request.
    pub fn upload_tracked(
        &self,
        spec: crate::upload::UploadSpec,
        transfer: Option<crate::upload::Transfer>,
    ) -> Result<Value, Error> {
        crate::upload::post_rooms_upload(&self.auth, spec, transfer)
    }

    /// `DELETE /api/...` with the session headers. Apps uninstall uses this.
    pub fn delete_json(&self, path: &str) -> Result<Value, Error> {
        let response = self
            .http
            .delete(format!("{}{path}", self.auth.server))
            .header("X-Auth-Token", &self.auth.token)
            .header("X-User-Id", &self.auth.user_id)
            .send()
            .map_err(|err| Error::Message(err.to_string()))?;
        read_api(response)
    }

    /// JSON `POST` that keeps `errorType` as the error string (import toasts).
    pub fn post_api(&self, path: &str, body: Value) -> Result<Value, Error> {
        let response = self
            .http
            .post(format!("{}{path}", self.auth.server))
            .header("X-Auth-Token", &self.auth.token)
            .header("X-User-Id", &self.auth.user_id)
            .json(&body)
            .send()
            .map_err(|err| Error::Message(err.to_string()))?;
        read_api(response)
    }

    /// JSON `GET` that keeps `errorType` as the error string.
    pub fn get_api(&self, path: &str) -> Result<Value, Error> {
        let response = self
            .http
            .get(format!("{}{path}", self.auth.server))
            .header("X-Auth-Token", &self.auth.token)
            .header("X-User-Id", &self.auth.user_id)
            .send()
            .map_err(|err| Error::Message(err.to_string()))?;
        read_api(response)
    }

    /// Multipart file post. The field name is `app` for an Apps zip.
    pub fn post_file(
        &self,
        path: &str,
        field: &str,
        filename: &str,
        mime: &str,
        bytes: Vec<u8>,
    ) -> Result<Value, Error> {
        let mime = if mime.is_empty() {
            "application/octet-stream"
        } else {
            mime
        };
        let part = reqwest::blocking::multipart::Part::bytes(bytes)
            .file_name(filename.to_string())
            .mime_str(mime)
            .map_err(|err| Error::Message(err.to_string()))?;
        let form = reqwest::blocking::multipart::Form::new().part(field.to_string(), part);
        // The Apps zip post sends `X-Auth-Token` on its own client.
        let client = reqwest::blocking::Client::builder()
            .redirect(crate::net::redirect_policy())
            .timeout(Duration::from_secs(300))
            .build()
            .map_err(|err| Error::Message(err.to_string()))?;
        let response = client
            .post(format!("{}{path}", self.auth.server))
            .header("X-Auth-Token", &self.auth.token)
            .header("X-User-Id", &self.auth.user_id)
            .multipart(form)
            .send()
            .map_err(|err| Error::Message(err.to_string()))?;
        read_api(response)
    }
}

impl Session for Rc0743Session {
    fn auth(&self) -> &Auth {
        &self.auth
    }

    fn get_json(&self, path: &str) -> Result<Value, Error> {
        let response = self
            .http
            .get(format!("{}{path}", self.auth.server))
            .header("X-Auth-Token", &self.auth.token)
            .header("X-User-Id", &self.auth.user_id)
            .send()
            .map_err(|err| Error::Message(err.to_string()))?;
        read_json(response)
    }

    fn post_json(&self, path: &str, body: Value) -> Result<Value, Error> {
        let response = self
            .http
            .post(format!("{}{path}", self.auth.server))
            .header("X-Auth-Token", &self.auth.token)
            .header("X-User-Id", &self.auth.user_id)
            .json(&body)
            .send()
            .map_err(|err| Error::Message(err.to_string()))?;
        read_json(response)
    }

    fn get_bytes(&self, path: &str) -> Result<FetchedFile, Error> {
        // `/file-upload/:fileId/:name` is authorized by the rc_uid / rc_token
        // cookies or the same X-User-Id / X-Auth-Token headers. Still capped
        // at `FILE_DOWNLOAD_CAP`. `fetch` does not follow redirects itself.
        crate::upload::fetch_file(&self.fetch, &self.auth, path)
    }

    fn get_bytes_capped(&self, path: &str, cap: usize) -> Result<FetchedFile, Error> {
        crate::upload::fetch_file_capped(&self.fetch, &self.auth, path, cap)
    }

    fn fetch_preview_image(&self, url: &str) -> Result<Vec<u8>, Error> {
        crate::oembed::fetch_preview_image(&self.fetch, &self.auth, url)
    }

    fn fetch_media(&self, url: &str) -> Result<Vec<u8>, Error> {
        crate::oembed::fetch_media(&self.fetch, &self.auth, url)
    }

    fn upload(
        &self,
        room_id: &str,
        name: &str,
        mime: &str,
        data: Vec<u8>,
        msg: &str,
    ) -> Result<Value, Error> {
        self.upload_tracked(
            crate::upload::UploadSpec {
                room_id: room_id.to_string(),
                name: name.to_string(),
                mime: mime.to_string(),
                bytes: data,
                description: String::new(),
                msg: msg.to_string(),
            },
            None,
        )
    }

    fn subscribe(&self, name: &str, params: Value) -> Result<Vec<Value>, Error> {
        let id = self
            .next_call
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let sub_id = format!("flex-{id}");
        let (tx, rx) = mpsc::channel();
        self.send_command(Command::Subscribe {
            id: sub_id.clone(),
            name: name.into(),
            params,
            events: tx,
        });
        let mut docs: HashMap<String, Value> = HashMap::new();
        let deadline = std::time::Instant::now() + Duration::from_secs(30);
        loop {
            let left = deadline.saturating_duration_since(std::time::Instant::now());
            if left.is_zero() {
                self.cancel_id(&sub_id);
                return Err(Error::Timeout(format!("{name} timed out")));
            }
            match rx.recv_timeout(left) {
                Ok(PubEvent::Added { id, fields }) | Ok(PubEvent::Changed { id, fields }) => {
                    let entry = docs.entry(id.clone()).or_insert_with(|| json!({"_id": id}));
                    if let (Some(obj), Some(patch)) = (entry.as_object_mut(), fields.as_object()) {
                        for (key, value) in patch {
                            obj.insert(key.clone(), value.clone());
                        }
                    }
                }
                Ok(PubEvent::Removed { id }) => {
                    docs.remove(&id);
                }
                Ok(PubEvent::Ready {
                    error: Some(reason),
                }) => return Err(Error::Message(reason)),
                Ok(PubEvent::Ready { error: None }) => {
                    return Ok(docs.into_values().collect());
                }
                Err(RecvTimeoutError::Timeout) => {
                    self.cancel_id(&sub_id);
                    return Err(Error::Timeout(format!("{name} timed out")));
                }
                Err(RecvTimeoutError::Disconnected) => {
                    return Err(Error::Message("disconnected".into()));
                }
            }
        }
    }

    fn call(&self, method: &str, params: Value) -> Result<Value, Error> {
        let id = self
            .next_call
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let call_id = format!("call-{id}");
        let (tx, rx) = mpsc::channel();
        self.send_command(Command::Method {
            id: call_id.clone(),
            method: method.into(),
            params,
            reply: Some(tx),
        });
        match rx.recv_timeout(Duration::from_secs(30)) {
            Ok(Ok(value)) => Ok(value),
            Ok(Err(err)) => Err(Error::Message(err)),
            Err(RecvTimeoutError::Timeout) => {
                // Not sent yet: the DDP thread drops it. Already sent: the
                // server may still run it. See [`Session::call`].
                self.cancel_id(&call_id);
                Err(Error::Timeout(format!("{method} timed out")))
            }
            Err(RecvTimeoutError::Disconnected) => Err(Error::Message("disconnected".into())),
        }
    }

    fn rooms(&self) -> Result<Vec<Room>, Error> {
        let subs = self.get_json("/api/v1/subscriptions.get")?;
        let rooms = self.get_json("/api/v1/rooms.get")?;
        let mut by_id = HashMap::<String, Value>::new();
        for room in rooms
            .get("update")
            .and_then(|v| v.as_array())
            .into_iter()
            .flatten()
        {
            if let Some(id) = room.get("_id").and_then(|v| v.as_str()) {
                by_id.insert(id.to_string(), room.clone());
            }
        }
        let mut out = Vec::new();
        for sub in subs
            .get("update")
            .and_then(|v| v.as_array())
            .into_iter()
            .flatten()
        {
            let id = text(sub, "rid");
            if id.is_empty() {
                continue;
            }
            let room = by_id.get(&id).cloned().unwrap_or(Value::Null);
            let kind = sub
                .get("t")
                .and_then(|v| v.as_str())
                .unwrap_or("c")
                .to_string();
            let name = sub
                .get("fname")
                .and_then(|v| v.as_str())
                .filter(|name| !name.is_empty())
                .or_else(|| sub.get("name").and_then(|v| v.as_str()))
                .unwrap_or("")
                .to_string();
            out.push(Room {
                id,
                kind,
                name,
                topic: text(&room, "topic"),
                unread: sub.get("unread").and_then(|v| v.as_i64()).unwrap_or(0) as i32,
                alert: sub.get("alert").and_then(|v| v.as_bool()).unwrap_or(false),
                favorite: sub.get("f").and_then(|v| v.as_bool()).unwrap_or(false),
                open: sub.get("open").and_then(|v| v.as_bool()).unwrap_or(true),
                last_message: activity_stamp(sub, &room),
                users_count: room.get("usersCount").and_then(|v| v.as_i64()).unwrap_or(0) as i32,
                sub: sub.clone(),
                room,
            });
        }
        Ok(out)
    }

    fn history(&self, room: &Room) -> Result<Vec<ChatMessage>, Error> {
        Ok(self
            .load_history(&room.id, None, crate::HISTORY_LIMIT, room.sub.get("ls"))?
            .messages)
    }

    fn send(&self, room_id: &str, text: &str) -> Result<ChatMessage, Error> {
        let body = self.post_json(
            "/api/v1/chat.sendMessage",
            json!({ "message": { "rid": room_id, "msg": text } }),
        )?;
        Ok(message_from_value(
            body.get("message").unwrap_or(&Value::Null),
        ))
    }

    fn slash_commands(&self) -> Result<Vec<SlashCommand>, Error> {
        crate::slash::list_commands(self)
    }

    fn slash_command(&self, cmd: &str, params: &str, msg: &SlashMessage) -> Result<Value, Error> {
        let (method, params) = crate::slash_command_call(cmd, params, msg);
        self.call(method, params)
    }

    fn members(&self, room: &Room) -> Result<Vec<Member>, Error> {
        let path = format!(
            "/api/v1/{}.members?roomId={}",
            Self::prefix(&room.kind),
            room.id
        );
        let body = self.get_json(&path)?;
        Ok(body
            .get("members")
            .and_then(|v| v.as_array())
            .into_iter()
            .flatten()
            .map(|member| Member {
                username: text(member, "username"),
                name: text(member, "name"),
                status: member
                    .get("status")
                    .and_then(|v| v.as_str())
                    .unwrap_or("offline")
                    .to_string(),
            })
            .collect())
    }

    fn files(&self, room: &Room) -> Result<Vec<String>, Error> {
        let path = format!(
            "/api/v1/{}.files?roomId={}",
            Self::prefix(&room.kind),
            room.id
        );
        let body = self.get_json(&path)?;
        Ok(body
            .get("files")
            .and_then(|v| v.as_array())
            .into_iter()
            .flatten()
            .map(|file| {
                file.get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("(file)")
                    .to_string()
            })
            .collect())
    }

    fn mentions(&self, room: &Room) -> Result<Vec<ChatMessage>, Error> {
        self.mentioned(&room.id, crate::history::FLEX_LIST_LIMIT)
    }

    fn watch(&self, visible: &str, open: &[String]) {
        self.send_command(Command::Watch {
            visible: visible.to_string(),
            open: open.to_vec(),
        });
    }

    fn mark_read(&self, room_id: &str) {
        self.fire("readMessages", crate::ddp::read_messages_params(room_id));
    }

    fn toggle_favorite(&self, room_id: &str, favorite: bool) {
        self.fire(
            "toggleFavorite",
            crate::group::toggle_favorite_params(room_id, favorite),
        );
    }

    fn hide_room(&self, room_id: &str) -> Result<(), Error> {
        self.call("hideRoom", crate::group::hide_room_params(room_id))
            .map(|_| ())
    }

    fn leave_room(&self, room_id: &str) -> Result<(), Error> {
        self.call("leaveRoom", crate::group::leave_room_params(room_id))
            .map(|_| ())
    }

    fn mark_unread(&self, room_id: &str) -> Result<(), Error> {
        self.call(
            "unreadMessages",
            crate::group::unread_messages_params(room_id),
        )
        .map(|_| ())
    }

    fn notify_typing(&self, room_id: &str, shown_name: &str, typing: bool) {
        self.emit(
            crate::typing::METHOD,
            crate::typing::typing_params(room_id, shown_name, typing),
        );
    }

    fn poll(&self) -> Vec<LiveEvent> {
        let mut events = Vec::new();
        if let Ok(receiver) = self.events.lock() {
            while let Ok(event) = receiver.try_recv() {
                events.push(event);
            }
        }
        events
    }

    fn shutdown(&self) {
        self.send_command(Command::Stop);
    }

    fn logout(&self, me: &Value) -> Result<(), Error> {
        // `sidebarHeader.js`: Meteor.logout, then logoutCleanUp, then home.
        // Stop only after both methods have been written. The callback runs
        // even when `logout` fails, so a method error does not skip the second call.
        let user = crate::logout::meteor_user(me, &self.auth.user_id, &self.auth.username);
        for (method, params) in crate::logout::logout_calls(&user) {
            let _ = self.call(method, params);
        }
        self.send_command(Command::Stop);
        Ok(())
    }
}

/// Commands parked while the socket is down. Past this, the newest call
/// fails instead of the queue growing. `Watch` still replaces an older one.
const MAX_BUFFERED_COMMANDS: usize = 256;

/// Cancelled call and subscription ids. Oldest entries are dropped so a
/// stuck socket cannot grow this without bound.
const MAX_CANCELLED_IDS: usize = 4096;

/// Insertion-ordered set of ids whose waiter gave up.
struct CancelledIds {
    ids: VecDeque<String>,
}

impl CancelledIds {
    fn new() -> Self {
        Self {
            ids: VecDeque::new(),
        }
    }

    fn cancel(&mut self, id: impl Into<String>) {
        let id = id.into();
        if self.ids.iter().any(|existing| existing == &id) {
            return;
        }
        if self.ids.len() >= MAX_CANCELLED_IDS {
            self.ids.pop_front();
        }
        self.ids.push_back(id);
    }

    fn is_cancelled(&self, id: &str) -> bool {
        self.ids.iter().any(|existing| existing == id)
    }

    fn forget(&mut self, id: &str) {
        if let Some(index) = self.ids.iter().position(|existing| existing == id) {
            self.ids.remove(index);
        }
    }
}

/// Commands that arrived while the socket was down, replayed on the next connect.
struct Resume {
    /// Room on screen. Typing is subscribed for this id only.
    visible: String,
    /// Rooms `RoomManager` still has open. Message and delete streams stay up.
    open: Vec<String>,
    /// True once a connection has finished login and its subscriptions.
    /// The next successful connect is a Meteor reconnect.
    online: bool,
    buffered: Vec<Command>,
}

fn ddp_thread(
    auth: Auth,
    commands: Receiver<Command>,
    events: Sender<LiveEvent>,
    cancelled: Arc<Mutex<CancelledIds>>,
) {
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(err) => {
            let _ = events.send(LiveEvent::Disconnected(err.to_string()));
            return;
        }
    };
    let result = runtime.block_on(ddp_session(auth, commands, events.clone(), cancelled));
    if let Err(err) = result {
        let _ = events.send(LiveEvent::Disconnected(err));
    }
}

/// Why one socket attempt ended. `LoginFailed` stops the session.
/// `Transient` is retried with backoff.
enum DdpFailure {
    LoginFailed(String),
    Transient(String),
}

impl From<String> for DdpFailure {
    fn from(reason: String) -> Self {
        DdpFailure::Transient(reason)
    }
}

impl From<&str> for DdpFailure {
    fn from(reason: &str) -> Self {
        DdpFailure::Transient(reason.to_string())
    }
}

/// Meteor's DDP client retries after the socket drops. `Stop` (logout) ends it.
/// A connect that follows an online session emits [`LiveEvent::Reconnected`]
/// only after `login` succeeds. A rejected resume token emits
/// [`LiveEvent::LoginFailed`] and does not retry.
async fn ddp_session(
    auth: Auth,
    mut commands: Receiver<Command>,
    events: Sender<LiveEvent>,
    cancelled: Arc<Mutex<CancelledIds>>,
) -> Result<(), String> {
    let mut resume = Resume {
        visible: String::new(),
        open: Vec::new(),
        online: false,
        buffered: Vec::new(),
    };
    let mut backoff = 1u64;
    loop {
        match ddp_loop(&auth, &mut commands, &events, &mut resume, &cancelled).await {
            Ok(()) => {
                release_commands(std::mem::take(&mut resume.buffered), "disconnected");
                return Ok(());
            }
            Err(DdpFailure::LoginFailed(reason)) => {
                let _ = events.send(LiveEvent::LoginFailed(reason));
                release_commands(std::mem::take(&mut resume.buffered), "disconnected");
                return Ok(());
            }
            Err(DdpFailure::Transient(err)) => {
                let _ = events.send(LiveEvent::Disconnected(err));
                if !backoff_or_stop(&mut commands, &mut resume, backoff, &cancelled).await {
                    release_commands(std::mem::take(&mut resume.buffered), "disconnected");
                    return Ok(());
                }
                backoff = (backoff * 2).min(30);
            }
        }
    }
}

/// Wait `seconds`, parking commands that arrive so the next connect can send them.
/// `false` means logout or a dropped command channel: stop retrying.
async fn backoff_or_stop(
    commands: &mut Receiver<Command>,
    resume: &mut Resume,
    seconds: u64,
    cancelled: &Mutex<CancelledIds>,
) -> bool {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(seconds);
    loop {
        if tokio::time::Instant::now() >= deadline {
            return true;
        }
        match commands.try_recv() {
            Ok(Command::Stop) => return false,
            Ok(command) => {
                if let Some(id) = command_id(&command) {
                    if take_cancelled(cancelled, id) {
                        continue;
                    }
                }
                if let Some(rejected) = push_buffered(&mut resume.buffered, command) {
                    release_commands(vec![rejected], "disconnected: too many queued commands");
                }
            }
            Err(TryRecvError::Empty) => {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            Err(TryRecvError::Disconnected) => return false,
        }
    }
}

fn release_commands(commands: Vec<Command>, reason: &str) {
    for command in commands {
        match command {
            Command::Method { reply, .. } => {
                if let Some(reply) = reply {
                    let _ = reply.send(Err(reason.to_string()));
                }
            }
            Command::Subscribe { events, .. } => {
                let _ = events.send(crate::ddp::PubEvent::Ready {
                    error: Some(reason.to_string()),
                });
            }
            Command::Watch { .. } | Command::Stop => {}
        }
    }
}

/// Park `command` while the socket is down.
/// `Watch` replaces any buffered `Watch`. `Stop` is always kept.
/// When the buffer is already at [`MAX_BUFFERED_COMMANDS`], the command is
/// returned so the caller can fail it instead of queueing.
fn push_buffered(buffer: &mut Vec<Command>, command: Command) -> Option<Command> {
    if matches!(command, Command::Stop) {
        buffer.push(command);
        return None;
    }
    if matches!(command, Command::Watch { .. }) {
        if let Some(slot) = buffer
            .iter_mut()
            .find(|item| matches!(item, Command::Watch { .. }))
        {
            *slot = command;
            return None;
        }
    }
    if buffer.len() >= MAX_BUFFERED_COMMANDS {
        return Some(command);
    }
    buffer.push(command);
    None
}

fn command_id(command: &Command) -> Option<&str> {
    match command {
        Command::Method { id, .. } | Command::Subscribe { id, .. } => Some(id),
        Command::Watch { .. } | Command::Stop => None,
    }
}

/// `true` when `id` was cancelled. The id is removed so the set does not keep it.
fn take_cancelled(cancelled: &Mutex<CancelledIds>, id: &str) -> bool {
    let Ok(mut set) = cancelled.lock() else {
        return false;
    };
    if set.is_cancelled(id) {
        set.forget(id);
        true
    } else {
        false
    }
}

fn forget_cancelled(cancelled: &Mutex<CancelledIds>, id: &str) {
    if let Ok(mut set) = cancelled.lock() {
        set.forget(id);
    }
}

/// Commands already written on this socket. Tell their waiters the socket
/// died and do not replay them: a method may have run.
fn abandon_inflight(
    pending: &mut HashMap<String, Sender<Result<Value, String>>>,
    publications: &mut HashMap<String, Sender<PubEvent>>,
    cancelled: &Mutex<CancelledIds>,
) {
    let mut set = cancelled.lock().ok();
    for (id, reply) in pending.drain() {
        let _ = reply.send(Err("disconnected".into()));
        if let Some(set) = set.as_mut() {
            set.forget(&id);
        }
    }
    for (id, events) in publications.drain() {
        let _ = events.send(PubEvent::Ready {
            error: Some("disconnected".into()),
        });
        if let Some(set) = set.as_mut() {
            set.forget(&id);
        }
    }
}

type Socket =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

async fn send(socket: &mut Socket, value: Value) -> Result<(), String> {
    socket
        .send(Message::Text(value.to_string()))
        .await
        .map_err(|err| err.to_string())
}

async fn sync_room_streams(
    socket: &mut Socket,
    held: &mut crate::rooms_open::HeldStreams,
    next_id: &mut u32,
    visible: &str,
    open: &[String],
) -> Result<(), String> {
    let (changes, next, id) = crate::rooms_open::plan_stream_sync(held, visible, open, *next_id);
    for change in changes {
        match change {
            crate::rooms_open::StreamChange::Unsub { id } => {
                send(socket, json!({"msg":"unsub","id":id})).await?;
            }
            crate::rooms_open::StreamChange::Sub { id, name, event } => {
                send(
                    socket,
                    json!({"msg":"sub","id":id,"name":name,"params":[event, false]}),
                )
                .await?;
            }
        }
    }
    *held = next;
    *next_id = id;
    Ok(())
}

async fn ddp_loop(
    auth: &Auth,
    commands: &mut Receiver<Command>,
    events: &Sender<LiveEvent>,
    resume: &mut Resume,
    cancelled: &Mutex<CancelledIds>,
) -> Result<(), DdpFailure> {
    let url = ws_url(&auth.server)?;
    let (mut socket, _) = connect_async(url).await.map_err(|err| err.to_string())?;
    send(
        &mut socket,
        json!({"msg":"connect","version":"1","support":["1","pre2","pre1"]}),
    )
    .await?;
    wait_connected(&mut socket).await?;
    send(
        &mut socket,
        json!({"msg":"method","method":"login","id":"login","params":[{ "resume": auth.token }]}),
    )
    .await?;
    // Subscriptions wait until `login` returns. A rejected resume token
    // stops the session; a timeout is a transient drop and retries.
    wait_for_login(&mut socket, events).await?;
    let user = &auth.user_id;
    for (id, event) in [
        ("sub-user", format!("{user}/subscriptions-changed")),
        ("room-user", format!("{user}/rooms-changed")),
        ("notify-user", format!("{user}/notification")),
        ("audio-user", format!("{user}/audioNotification")),
        ("otr-user", format!("{user}/otr")),
        ("webrtc-user", format!("{user}/webrtc")),
    ] {
        send(
            &mut socket,
            json!({"msg":"sub","id":id,"name":"stream-notify-user","params":[event, false]}),
        )
        .await?;
    }
    // `Notifications.onLogged`: Meteor.Streamer('notify-logged').
    for (id, event) in [
        ("emoji-update", "updateEmojiCustom"),
        ("emoji-delete", "deleteEmojiCustom"),
        ("avatar-update", "updateAvatar"),
    ] {
        send(
            &mut socket,
            json!({"msg":"sub","id":id,"name":"stream-notify-logged","params":[event, false]}),
        )
        .await?;
    }
    // `Notifications.onAll`: Meteor.Streamer('notify-all'). Custom sounds.
    for (id, event) in [
        ("sound-update", "updateCustomSound"),
        ("sound-delete", "deleteCustomSound"),
    ] {
        send(
            &mut socket,
            json!({"msg":"sub","id":id,"name":"stream-notify-all","params":[event, false]}),
        )
        .await?;
    }
    // Meteor.Streamer: subscription name is `stream-${name}`, then the event.
    // Apps listens on login. Import progress is the `importers` streamer.
    let stream = json!({"useCollection": false, "args": []});
    for (id, name, event) in [
        ("import-progress", "stream-importers", "progress"),
        ("apps-added", "stream-apps", "app/added"),
        ("apps-removed", "stream-apps", "app/removed"),
        ("apps-updated", "stream-apps", "app/updated"),
        ("apps-status", "stream-apps", "app/statusUpdate"),
        ("apps-setting", "stream-apps", "app/settingUpdated"),
    ] {
        send(
            &mut socket,
            json!({"msg":"sub","id":id,"name":name,"params":[event, stream]}),
        )
        .await?;
    }
    // `activeUsers` stays open. `ready` does not unsubscribe it: the cursor
    // keeps sending `added` / `changed` / `removed` for users who are not offline.
    send(
        &mut socket,
        json!({"msg":"sub","id":"active-users","name":"activeUsers","params":[]}),
    )
    .await?;
    let mut held = crate::rooms_open::HeldStreams::default();
    let mut pending: HashMap<String, Sender<Result<Value, String>>> = HashMap::new();
    let mut publications: HashMap<String, Sender<PubEvent>> = HashMap::new();
    let mut next_id = 0u32;
    let mut booted = false;
    let mut queued: VecDeque<Command> = std::mem::take(&mut resume.buffered).into();
    for command in &queued {
        if let Command::Watch { visible, open } = command {
            resume.visible.clone_from(visible);
            resume.open.clone_from(open);
        }
    }
    // Every exit after this point tells sent-but-unanswered waiters the
    // socket is gone. Commands still in `queued` were not written, so they
    // go back on the buffer and replay if the session retries.
    let loop_result: Result<(), DdpFailure> = async {
        loop {
            let command = if let Some(command) = queued.pop_front() {
                Some(command)
            } else {
                match commands.try_recv() {
                    Ok(command) => Some(command),
                    Err(TryRecvError::Empty) => None,
                    Err(TryRecvError::Disconnected) => return Ok(()),
                }
            };
            if let Some(command) = command {
                match command {
                    Command::Stop => return Ok(()),
                    Command::Watch { visible, open } => {
                        resume.visible.clone_from(&visible);
                        resume.open.clone_from(&open);
                        sync_room_streams(&mut socket, &mut held, &mut next_id, &visible, &open)
                            .await?;
                    }
                    Command::Method {
                        id,
                        method,
                        params,
                        reply,
                    } => {
                        if take_cancelled(cancelled, &id) {
                            continue;
                        }
                        if let Some(reply) = reply {
                            pending.insert(id.clone(), reply);
                        }
                        send(&mut socket, method_call(&id, &method, params)).await?;
                    }
                    Command::Subscribe {
                        id,
                        name,
                        params,
                        events: sub_events,
                    } => {
                        if take_cancelled(cancelled, &id) {
                            continue;
                        }
                        publications.insert(id.clone(), sub_events);
                        send(
                            &mut socket,
                            json!({"msg":"sub","id":id,"name":name,"params":params}),
                        )
                        .await?;
                    }
                }
                continue;
            }
            if !booted {
                booted = true;
                if held.rooms.is_empty() && !resume.open.is_empty() {
                    let visible = resume.visible.clone();
                    let open = resume.open.clone();
                    sync_room_streams(&mut socket, &mut held, &mut next_id, &visible, &open)
                        .await?;
                }
                // First connect leaves this false until the subscriptions are up,
                // matching `connectionWasOnline` starting true (no missed load).
                // A later connect is the offline → connected edge. Login has
                // already succeeded: this is the reconnect the UI reloads for.
                if resume.online {
                    let _ = events.send(LiveEvent::Reconnected);
                }
                resume.online = true;
            }
            let next = tokio::time::timeout(Duration::from_millis(100), socket.next()).await;
            let message = match next {
                Err(_) => continue,
                Ok(None) => return Err("ddp closed".into()),
                Ok(Some(Err(err))) => return Err(err.to_string().into()),
                Ok(Some(Ok(message))) => message,
            };
            match message {
                Message::Ping(payload) => {
                    socket
                        .send(Message::Pong(payload))
                        .await
                        .map_err(|err| err.to_string())?;
                }
                Message::Text(text) => {
                    if is_ping(&text) {
                        send(&mut socket, json!({"msg":"pong"})).await?;
                        continue;
                    }
                    if let Some(update) = parse_users_presence(&text) {
                        let _ = events.send(LiveEvent::Presence(update));
                        continue;
                    }
                    if let Some((id, result)) = parse_result(&text) {
                        forget_cancelled(cancelled, &id);
                        if let Some(reply) = pending.remove(&id) {
                            let _ = reply.send(result);
                        }
                        continue;
                    }
                    let mut finished: Option<String> = None;
                    for id in publications.keys() {
                        if let Some(event) = parse_publication(&text, id) {
                            if matches!(event, PubEvent::Ready { .. }) {
                                finished = Some(id.clone());
                            }
                            if let Some(sender) = publications.get(id) {
                                let _ = sender.send(event);
                            }
                            break;
                        }
                    }
                    if let Some(id) = finished {
                        publications.remove(&id);
                        forget_cancelled(cancelled, &id);
                        send(&mut socket, json!({"msg":"unsub","id":id})).await?;
                        continue;
                    }
                    if let Some(event) = parse_frame(&text) {
                        let _ = events.send(event);
                    }
                }
                Message::Close(_) => return Err("ddp closed".into()),
                _ => {}
            }
        }
    }
    .await;
    let mut restored = Vec::from(queued);
    restored.append(&mut resume.buffered);
    resume.buffered = restored;
    abandon_inflight(&mut pending, &mut publications, cancelled);
    loop_result
}

/// A DDP `result` frame: `{"msg":"result","id":…,"result":…}` or with `error`.
fn parse_result(text: &str) -> Option<(String, Result<Value, String>)> {
    let value: Value = serde_json::from_str(text).ok()?;
    if value.get("msg")?.as_str()? != "result" {
        return None;
    }
    let id = value.get("id")?.as_str()?.to_string();
    if let Some(error) = value.get("error") {
        let reason = error
            .get("reason")
            .or_else(|| error.get("message"))
            .and_then(|v| v.as_str())
            .unwrap_or("error")
            .to_string();
        return Some((id, Err(reason)));
    }
    Some((id, Ok(value.get("result").cloned().unwrap_or(Value::Null))))
}

/// The `login` method's `result` frame, if this text is that frame.
/// Other ids and non-results are `None`.
fn classify_login_frame(text: &str) -> Option<Result<Value, String>> {
    let (id, result) = parse_result(text)?;
    if id == "login" {
        Some(result)
    } else {
        None
    }
}

/// Read until the `login` result. Ping is answered. Presence and other
/// live frames are forwarded. Anything else is ignored.
async fn wait_for_login(socket: &mut Socket, events: &Sender<LiveEvent>) -> Result<(), DdpFailure> {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(15);
    loop {
        let left = deadline.saturating_duration_since(tokio::time::Instant::now());
        if left.is_zero() {
            return Err(DdpFailure::Transient("login timed out".into()));
        }
        let message = match tokio::time::timeout(left, socket.next()).await {
            Err(_) => return Err(DdpFailure::Transient("login timed out".into())),
            Ok(None) => return Err(DdpFailure::Transient("ddp closed".into())),
            Ok(Some(Err(err))) => return Err(DdpFailure::Transient(err.to_string())),
            Ok(Some(Ok(message))) => message,
        };
        match message {
            Message::Ping(payload) => {
                socket
                    .send(Message::Pong(payload))
                    .await
                    .map_err(|err| DdpFailure::Transient(err.to_string()))?;
            }
            Message::Text(text) => {
                if is_ping(&text) {
                    send(socket, json!({"msg":"pong"}))
                        .await
                        .map_err(DdpFailure::Transient)?;
                    continue;
                }
                if let Some(result) = classify_login_frame(&text) {
                    return match result {
                        Ok(_) => Ok(()),
                        Err(reason) => Err(DdpFailure::LoginFailed(reason)),
                    };
                }
                if let Some(update) = parse_users_presence(&text) {
                    let _ = events.send(LiveEvent::Presence(update));
                    continue;
                }
                if let Some(event) = parse_frame(&text) {
                    let _ = events.send(event);
                }
            }
            Message::Close(_) => return Err(DdpFailure::Transient("ddp closed".into())),
            _ => {}
        }
    }
}

async fn public_method_call(server: &str, method: &str, params: Value) -> Result<Value, String> {
    let url = ws_url(server)?;
    let (mut socket, _) = connect_async(url).await.map_err(|err| err.to_string())?;
    send(
        &mut socket,
        json!({"msg":"connect","version":"1","support":["1","pre2","pre1"]}),
    )
    .await?;
    wait_connected(&mut socket).await?;
    send(&mut socket, method_call("public-1", method, params)).await?;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(30);
    while tokio::time::Instant::now() < deadline {
        let message = tokio::time::timeout(Duration::from_secs(30), socket.next())
            .await
            .map_err(|_| "method timed out".to_string())?
            .ok_or_else(|| "ddp closed".to_string())?
            .map_err(|err| err.to_string())?;
        match message {
            Message::Ping(payload) => {
                socket
                    .send(Message::Pong(payload))
                    .await
                    .map_err(|err| err.to_string())?;
            }
            Message::Text(text) => {
                if is_ping(&text) {
                    send(&mut socket, json!({"msg":"pong"})).await?;
                    continue;
                }
                if let Some((id, result)) = parse_result(&text) {
                    if id == "public-1" {
                        return result;
                    }
                }
            }
            Message::Close(_) => return Err("ddp closed".into()),
            _ => {}
        }
    }
    Err("method timed out".into())
}

/// `true` when `text` is a DDP `connected` handshake.
/// A document that merely mentions the word is not.
fn is_connected_frame(text: &str) -> bool {
    let Ok(value) = serde_json::from_str::<Value>(text) else {
        return false;
    };
    value.get("msg").and_then(|value| value.as_str()) == Some("connected")
}

/// DDP `failed` during the handshake: reason and version when the server sent them.
fn failed_connect_frame(text: &str) -> Option<String> {
    let value: Value = serde_json::from_str(text).ok()?;
    if value.get("msg").and_then(|value| value.as_str()) != Some("failed") {
        return None;
    }
    let reason = value
        .get("reason")
        .and_then(|value| value.as_str())
        .filter(|text| !text.is_empty());
    let version = value
        .get("version")
        .and_then(|value| value.as_str())
        .filter(|text| !text.is_empty());
    Some(match (reason, version) {
        (Some(reason), Some(version)) => format!("ddp failed: {reason} ({version})"),
        (Some(reason), None) => format!("ddp failed: {reason}"),
        (None, Some(version)) => format!("ddp failed: {version}"),
        (None, None) => "ddp failed".to_string(),
    })
}

async fn wait_connected(socket: &mut Socket) -> Result<(), String> {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(8);
    while tokio::time::Instant::now() < deadline {
        let message = tokio::time::timeout(Duration::from_secs(8), socket.next())
            .await
            .map_err(|_| "ddp connect timed out".to_string())?
            .ok_or_else(|| "ddp closed".to_string())?
            .map_err(|err| err.to_string())?;
        if let Message::Text(text) = message {
            if is_connected_frame(&text) {
                return Ok(());
            }
            if let Some(reason) = failed_connect_frame(&text) {
                return Err(reason);
            }
        }
    }
    Err("ddp connect timed out".into())
}

/// Result of a (possibly all-rooms) message search. `rooms_failed`
/// counts rooms whose `chat.search` errored; their results are missing
/// from `messages`, so the caller can warn instead of presenting a
/// partial result as complete.
#[derive(Debug, Clone, Default)]
pub struct SearchOutcome {
    pub messages: Vec<ChatMessage>,
    pub rooms_total: usize,
    pub rooms_failed: usize,
    pub first_error: Option<String>,
    pub cursors: Vec<SearchCursor>,
    pub scanned: usize,
    pub has_older: bool,
}

/// Per-room position for expanding a search into older history.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SearchCursor {
    pub room_id: String,
    pub before: Option<Value>,
    pub exhausted: bool,
    pub scanned: usize,
}

fn initial_search_cursor(room_id: &str, messages: &[ChatMessage], requested: i64, failed: bool) -> SearchCursor {
    let oldest = messages.iter().min_by(|a, b| a.ts.cmp(&b.ts));
    SearchCursor {
        room_id: room_id.to_string(),
        before: oldest.and_then(|message| message.raw.get("ts").cloned()),
        // A full page may hide older matches behind the server cap.
        // A failed room stays expandable from the newest history.
        exhausted: !failed && (messages.len() as i64) < requested,
        scanned: 0,
    }
}

struct SearchMatcher {
    needle: String,
    regex: Option<regex::Regex>,
}

impl SearchMatcher {
    fn new(query: &str) -> Self {
        let query = query.trim();
        let regex = query
            .strip_prefix('/')
            .and_then(|rest| rest.rfind('/').map(|end| (&rest[..end], &rest[end + 1..])))
            .and_then(|(pattern, flags)| {
                let mut builder = regex::RegexBuilder::new(pattern);
                builder.case_insensitive(flags.contains('i'));
                builder.multi_line(flags.contains('m'));
                builder.build().ok()
            });
        Self {
            needle: query.to_lowercase(),
            regex,
        }
    }

    fn matches(&self, message: &ChatMessage) -> bool {
        let mut haystacks = vec![message.text.as_str()];
        let mut owned = Vec::new();
        if let Some(attachments) = message.raw.get("attachments").and_then(|v| v.as_array()) {
            for attachment in attachments {
                for key in ["title", "description", "text"] {
                    if let Some(text) = attachment.get(key).and_then(|v| v.as_str()) {
                        owned.push(text.to_string());
                    }
                }
            }
        }
        haystacks.extend(owned.iter().map(|text| text.as_str()));
        match &self.regex {
            Some(regex) => haystacks.iter().any(|text| regex.is_match(text)),
            // Plain text is a case-insensitive substring. Multi-word
            // ASCII went to the server as token search, so the older
            // walk accepts a message containing every word instead of
            // demanding the exact phrase.
            None => {
                let words: Vec<&str> = self.needle.split_whitespace().collect();
                haystacks.iter().any(|text| {
                    let text = text.to_lowercase();
                    words.iter().all(|word| text.contains(word))
                })
            }
        }
    }
}

/// The `searchText` actually sent to the server.
///
/// Plain text goes through the default provider's MongoDB `$text`
/// index, which matches whole tokens only: on 0.74.3 a plain `AI`
/// finds a standalone "AI" but misses `AI活用` / `生成AI`, and a plain
/// `お疲れ様` finds nothing at all, so a global search for a common
/// term reported no messages. The provider does honour an explicit
/// `/pattern/flags` RegExp, which is a substring match. So a plain
/// single term, and any term containing non-ASCII (Japanese text has
/// no token boundaries for the index to split on), is sent as an
/// escaped case-insensitive RegExp. A user-written `/pattern/flags`
/// is passed through untouched, and multi-word ASCII keeps the
/// server's token search.
fn server_search_text(text: &str) -> String {
    let text = text.trim();
    if is_user_regex(text) {
        return text.to_string();
    }
    let single_term = !text.chars().any(char::is_whitespace);
    if !single_term && text.is_ascii() {
        return text.to_string();
    }
    let mut escaped = String::with_capacity(text.len() + 4);
    escaped.push('/');
    for ch in text.chars() {
        if matches!(
            ch,
            '.' | '*' | '+' | '?' | '^' | '$' | '{' | '}' | '(' | ')' | '|' | '[' | ']' | '\\'
                | '/'
        ) {
            escaped.push('\\');
        }
        escaped.push(ch);
    }
    escaped.push_str("/i");
    escaped
}

/// `/pattern/` or `/pattern/flags` as the search hint documents.
fn is_user_regex(text: &str) -> bool {
    let Some(rest) = text.strip_prefix('/') else {
        return false;
    };
    let Some(close) = rest.rfind('/') else {
        return false;
    };
    close > 0 && rest[close + 1..].chars().all(|ch| ch.is_ascii_alphabetic())
}

/// One `chat.search` page request. `offset` pages past the newest
/// `count` matches, so a room can be walked beyond a server-side cap
/// on `count`.
fn chat_search_path(room_id: &str, text: &str, count: i64, offset: i64) -> String {
    format!(
        "/api/v1/chat.search?roomId={}&searchText={}&count={count}&offset={offset}",
        query_escape(room_id),
        query_escape(&server_search_text(text))
    )
}

/// Collect up to `limit` matches from one room through `fetch(count,
/// offset)`, in pages of at most 100. A page shorter than requested
/// usually means the room is exhausted, but it can also mean the
/// server caps `count` below the request; then the cap is adopted as
/// the page size and paging continues at that size until a page comes
/// back short at the adopted size (or empty). 0.74.3 ignores `offset`
/// and repeats the first page, so a page with no new ids also ends
/// the walk. A fetch error keeps what was already collected and is
/// reported alongside it.
fn collect_search_pages<T, F, K>(
    limit: i64,
    cancel: Option<&std::sync::atomic::AtomicBool>,
    key: K,
    mut fetch: F,
) -> (Vec<T>, Option<String>)
where
    F: FnMut(i64, i64) -> Result<Vec<T>, String>,
    K: Fn(&T) -> String,
{
    let limit = limit.max(1) as usize;
    let mut collected: Vec<T> = Vec::new();
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut offset: i64 = 0;
    let mut page_cap: i64 = 100;
    while collected.len() < limit {
        if cancel.is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Relaxed)) {
            break;
        }
        let want = page_cap.min((limit - collected.len()) as i64);
        match fetch(want, offset) {
            Ok(page) => {
                if page.is_empty() {
                    break;
                }
                let got = page.len() as i64;
                offset += got;
                let fresh: Vec<T> = page
                    .into_iter()
                    .filter(|item| seen.insert(key(item)))
                    .collect();
                if fresh.is_empty() {
                    break;
                }
                collected.extend(fresh);
                if got < want {
                    if page_cap == got {
                        // Short page at the adopted page size: exhausted.
                        break;
                    }
                    // Server cap (or a short final page): adopt the size
                    // and probe once more at it; an exhausted room
                    // answers empty/short and the loop ends.
                    page_cap = got;
                }
            }
            Err(error) => return (collected, Some(error)),
        }
    }
    collected.truncate(limit);
    (collected, None)
}

/// A rate-limit rejection from either transport. REST answers 429 with
/// `error-too-many-requests`; DDP answers a Meteor.Error with the same
/// code. `read_json`/`parse_result` keep only the human text, which
/// still carries "too many requests" and the wait in seconds.
fn is_rate_limit_error(error: &str) -> bool {
    let lower = error.to_lowercase();
    lower.contains("too-many-requests") || lower.contains("too many requests")
}

/// Seconds the server asked us to wait ("You must wait 60 seconds
/// before trying this endpoint again"), defaulting to the DDP method
/// window when the text carries no number.
fn rate_wait_secs(error: &str) -> u64 {
    let lower = error.to_lowercase();
    if let Some(pos) = lower.find("wait ") {
        let digits: String = lower[pos + 5..]
            .chars()
            .take_while(|ch| ch.is_ascii_digit())
            .collect();
        if let Ok(secs) = digits.parse::<u64>() {
            return secs.clamp(1, 300);
        }
    }
    10
}

/// Sleep until `wake`, returning false when cancelled meanwhile.
fn sleep_until_cancel(
    wake: std::time::Instant,
    cancel: Option<&std::sync::atomic::AtomicBool>,
) -> bool {
    loop {
        if cancel.is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Relaxed)) {
            return false;
        }
        let now = std::time::Instant::now();
        if now >= wake {
            return true;
        }
        std::thread::sleep((wake - now).min(Duration::from_millis(100)));
    }
}

/// Joined-room ids for an all-rooms search: the current room first, then
/// every room the caller already knows (the sidebar list), then
/// `subscriptions.get` (`update[].rid`, the joined list) and `rooms.get`
/// (`update[]._id`). Deduped, order preserved, blanks dropped.
fn joined_room_ids(
    current: &str,
    known: &[String],
    subs: Option<&Value>,
    rooms: Option<&Value>,
) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut push = |id: &str| {
        if !id.is_empty() && !out.iter().any(|seen| seen == id) {
            out.push(id.to_string());
        }
    };
    push(current);
    for id in known {
        push(id);
    }
    if let Some(body) = subs {
        for sub in body.get("update").and_then(|v| v.as_array()).into_iter().flatten() {
            if let Some(id) = sub.get("rid").and_then(|v| v.as_str()) {
                push(id);
            }
        }
    }
    if let Some(body) = rooms {
        for room in body.get("update").and_then(|v| v.as_array()).into_iter().flatten() {
            if let Some(id) = room.get("_id").and_then(|v| v.as_str()) {
                push(id);
            }
        }
    }
    out
}

pub fn ws_url(server: &str) -> Result<String, String> {
    let mut url = reqwest::Url::parse(server).map_err(|err| err.to_string())?;
    match url.scheme() {
        "https" => url.set_scheme("wss").map_err(|_| "wss".to_string())?,
        "http" => url.set_scheme("ws").map_err(|_| "ws".to_string())?,
        other => return Err(format!("unsupported scheme {other}")),
    }
    url.set_path("/websocket");
    Ok(url.to_string())
}

#[cfg(test)]
mod tests {
    use super::{
        auth_from_login, chat_search_path, classify_login_frame, collect_search_pages, initial_search_cursor, SearchMatcher,
        is_connected_frame, is_rate_limit_error, joined_room_ids, parse_result, push_buffered, rate_wait_secs, server_search_text,
        ws_url, CancelledIds,
        Command, MAX_BUFFERED_COMMANDS, MAX_CANCELLED_IDS,
    };
    use crate::{connect, Error, Session};
    use serde_json::json;

    #[test]
    fn rate_limit_errors_carry_their_wait() {
        // Stock 0.74.3 REST (10/60s) and DDP method (10/10s) texts.
        let rest = "Error, too many requests. Please slow down. You must wait 60 seconds before trying this endpoint again [error-too-many-requests]";
        assert!(is_rate_limit_error(rest));
        assert_eq!(rate_wait_secs(rest), 60);
        let ddp = "Error, too many requests. Please slow down. You must wait 3 seconds before trying again.";
        assert!(is_rate_limit_error(ddp));
        assert_eq!(rate_wait_secs(ddp), 3);
        assert!(!is_rate_limit_error("error-room-not-found"));
        assert_eq!(rate_wait_secs("too-many-requests"), 10);
    }

    #[test]
    fn global_search_covers_every_joined_room() {
        // A never-opened private group only in subscriptions, a DM only in
        // the caller's sidebar list, a channel only in rooms.get: all are
        // searched, current room first, no duplicates.
        let subs = json!({"update": [
            {"rid": "CURRENT", "t": "c"},
            {"rid": "UNOPENED", "t": "p"},
            {"rid": "", "t": "c"}
        ]});
        let rooms = json!({"update": [{"_id": "CURRENT"}, {"_id": "LISTED"}]});
        let known = vec!["DM-ROOM".to_string(), "UNOPENED".to_string()];
        assert_eq!(
            joined_room_ids("CURRENT", &known, Some(&subs), Some(&rooms)),
            vec!["CURRENT", "DM-ROOM", "UNOPENED", "LISTED"]
        );
        // Either source failing still leaves the other plus known rooms.
        assert_eq!(
            joined_room_ids("CURRENT", &known, None, Some(&rooms)),
            vec!["CURRENT", "DM-ROOM", "UNOPENED", "LISTED"]
        );
        assert_eq!(
            joined_room_ids("CURRENT", &[], None, None),
            vec!["CURRENT"]
        );
    }

    #[test]
    fn older_search_matcher_and_cursor() {
        let message = crate::ChatMessage {
            id: "m1".into(),
            room_id: "r1".into(),
            text: "Hello AI world".into(),
            username: "a".into(),
            name: "A".into(),
            ts: "2021-01-01T00:00:00.000Z".into(),
            kind: String::new(),
            raw: json!({"ts": "2021-01-01T00:00:00.000Z"}),
        };
        assert!(SearchMatcher::new("ai").matches(&message));
        // Substring inside a word, and multi-word token search: the
        // older-history walk must not demand the exact phrase.
        assert!(SearchMatcher::new("ell").matches(&message));
        assert!(SearchMatcher::new("world hello").matches(&message));
        assert!(!SearchMatcher::new("hello missing").matches(&message));
        assert!(SearchMatcher::new("/^hello/i").matches(&message));
        assert!(!SearchMatcher::new("missing").matches(&message));
        let full = initial_search_cursor("r1", std::slice::from_ref(&message), 1, false);
        assert!(!full.exhausted);
        assert_eq!(full.before, Some(json!("2021-01-01T00:00:00.000Z")));
        let short = initial_search_cursor("r1", std::slice::from_ref(&message), 100, false);
        assert!(short.exhausted);
    }

    #[test]
    fn chat_search_pages_with_count_and_offset() {
        assert_eq!(
            chat_search_path("ROOM 1", "two words", 100, 200),
            "/api/v1/chat.search?roomId=ROOM%201&searchText=two%20words&count=100&offset=200"
        );
    }

    #[test]
    fn plain_search_terms_become_substring_regex() {
        // The $text index misses AI embedded in Japanese and Japanese
        // substrings entirely; an escaped /term/i finds them.
        assert_eq!(server_search_text("AI"), "/AI/i");
        assert_eq!(server_search_text("お疲れ様"), "/お疲れ様/i");
        assert_eq!(server_search_text("AI 活用"), "/AI 活用/i");
        // Regex metacharacters in a plain term stay literal.
        assert_eq!(server_search_text("a.b"), "/a\\.b/i");
        assert_eq!(server_search_text("C:\\share"), "/C:\\\\share/i");
        // A user-written regex and multi-word ASCII pass through.
        assert_eq!(server_search_text("/^AI$/i"), "/^AI$/i");
        assert_eq!(server_search_text("two words"), "two words");
    }

    #[test]
    fn search_pagination_walks_past_a_server_count_cap() {
        // Server caps count at 50 although 100 was requested, and the
        // room holds 230 matches: paging at the adopted cap collects
        // the full requested limit, oldest included.
        let total = 230i64;
        let mut requests = Vec::new();
        let (found, error) = collect_search_pages(200, None, |x: &i64| x.to_string(), |count, offset| {
            requests.push((count, offset));
            let served = count.min(50);
            let end = (offset + served).min(total);
            Ok((offset..end).collect::<Vec<i64>>())
        });
        assert_eq!(error, None);
        assert_eq!(found, (0..200).collect::<Vec<i64>>());
        assert_eq!(requests[0], (100, 0));
        assert!(requests.iter().all(|&(_, offset)| offset < 200));
    }

    #[test]
    fn search_pagination_stops_on_short_or_empty_page() {
        // No cap, 30 matches, limit 100: one short page plus the probe
        // that confirms exhaustion.
        let (found, error) = collect_search_pages(100, None, |x: &i64| x.to_string(), |count, offset| {
            let end = (offset + count).min(30);
            Ok((offset..end.max(offset)).collect::<Vec<i64>>())
        });
        assert_eq!(error, None);
        assert_eq!(found.len(), 30);
        // Empty room: a single request.
        let mut calls = 0;
        let (found, error) = collect_search_pages::<i64, _, _>(100, None, |x: &i64| x.to_string(), |_, _| {
            calls += 1;
            Ok(Vec::new())
        });
        assert_eq!(error, None);
        assert!(found.is_empty());
        assert_eq!(calls, 1);
        // Exactly one full page at the limit: no extra request.
        let mut calls = 0;
        let (found, _) = collect_search_pages(100, None, |x: &i64| x.to_string(), |count, offset| {
            calls += 1;
            Ok((offset..offset + count).collect::<Vec<i64>>())
        });
        assert_eq!(found.len(), 100);
        assert_eq!(calls, 1);
    }

    #[test]
    fn search_pagination_keeps_pages_before_an_error() {
        let mut calls = 0;
        let (found, error) = collect_search_pages(200, None, |x: &i64| x.to_string(), |count, offset| {
            calls += 1;
            if calls == 1 {
                Ok((offset..offset + count).collect::<Vec<i64>>())
            } else {
                Err("boom".to_string())
            }
        });
        assert_eq!(found.len(), 100);
        assert_eq!(error.as_deref(), Some("boom"));
        // First-page error: nothing collected, error reported (the
        // caller counts the room as failed instead of swallowing it).
        let (found, error) =
            collect_search_pages::<i64, _, _>(100, None, |x: &i64| x.to_string(), |_, _| Err("down".to_string()));
        assert!(found.is_empty());
        assert_eq!(error.as_deref(), Some("down"));
    }

    #[test]
    fn search_pagination_stops_when_the_server_ignores_offset() {
        // 0.74.3 chat.search ignores offset and repeats the first page:
        // the walk must stop instead of collecting duplicates up to
        // the limit.
        let mut calls = 0;
        let (found, error) = collect_search_pages(200, None, |x: &i64| x.to_string(), |count, _offset| {
            calls += 1;
            Ok((0..count.min(15)).collect::<Vec<i64>>())
        });
        assert_eq!(error, None);
        assert_eq!(found, (0..15).collect::<Vec<i64>>());
        assert_eq!(calls, 2);
    }

    #[test]
    fn websocket_url_uses_the_0743_path() {
        assert_eq!(
            ws_url("http://127.0.0.1:3000").unwrap(),
            "ws://127.0.0.1:3000/websocket"
        );
        assert_eq!(
            ws_url("https://chat.example").unwrap(),
            "wss://chat.example/websocket"
        );
    }

    #[test]
    fn resume_login_body_keeps_the_rotated_token() {
        let body = json!({
            "status": "success",
            "data": {
                "userId": "user-1",
                "authToken": "rotated-token",
                "me": { "username": "alice", "name": "Alice" }
            }
        });
        let auth = auth_from_login("https://chat.example.com", "alice", &body).unwrap();
        assert_eq!(auth.server, "https://chat.example.com");
        assert_eq!(auth.user_id, "user-1");
        assert_eq!(auth.token, "rotated-token");
        assert_eq!(auth.username, "alice");
        assert_eq!(auth.name, "Alice");
    }

    #[test]
    fn rejected_resume_body_is_an_error() {
        let body = json!({ "status": "error", "error": "Your session has expired" });
        let err = auth_from_login("https://chat.example.com", "alice", &body).unwrap_err();
        let text = err.to_string();
        assert_eq!(text, "Your session has expired");
        assert!(!text.contains("authToken"));
    }

    #[test]
    fn method_results_and_errors() {
        let (id, ok) = parse_result(r#"{"msg":"result","id":"call-1","result":{"a":1}}"#).unwrap();
        assert_eq!(id, "call-1");
        assert_eq!(ok.unwrap()["a"], 1);
        let (_, err) = parse_result(
            r#"{"msg":"result","id":"call-2","error":{"error":"x","reason":"Not allowed"}}"#,
        )
        .unwrap();
        assert_eq!(err.unwrap_err(), "Not allowed");
        assert!(parse_result(r#"{"msg":"changed"}"#).is_none());
    }

    #[test]
    fn connected_frame_is_the_handshake_msg() {
        assert!(is_connected_frame(r#"{"msg":"connected","session":"x"}"#));
        assert!(!is_connected_frame(
            r#"{"msg":"changed","fields":{"connected":true}}"#
        ));
        assert!(!is_connected_frame(
            r#"{"msg":"result","result":"connected"}"#
        ));
        assert!(!is_connected_frame("garbage"));
    }

    #[test]
    fn login_results_are_classified_and_other_frames_are_not() {
        let ok = classify_login_frame(r#"{"msg":"result","id":"login","result":{"id":"user-1"}}"#)
            .unwrap()
            .unwrap();
        assert_eq!(ok["id"], "user-1");
        let err = classify_login_frame(
            r#"{"msg":"result","id":"login","error":{"error":403,"reason":"Your session has expired"}}"#,
        )
        .unwrap()
        .unwrap_err();
        assert_eq!(err, "Your session has expired");
        assert!(classify_login_frame(r#"{"msg":"result","id":"call-1","result":"ok"}"#).is_none());
        assert!(classify_login_frame(r#"{"msg":"changed","fields":{"connected":true}}"#).is_none());
    }

    fn queued_method(id: impl Into<String>) -> Command {
        Command::Method {
            id: id.into(),
            method: "sendMessage".into(),
            params: json!([]),
            reply: None,
        }
    }

    #[test]
    fn push_buffered_coalesces_watch_and_rejects_when_full() {
        let mut buffer = vec![Command::Watch {
            visible: "a".into(),
            open: vec!["a".into()],
        }];
        assert!(push_buffered(
            &mut buffer,
            Command::Watch {
                visible: "b".into(),
                open: vec!["b".into()],
            },
        )
        .is_none());
        assert_eq!(buffer.len(), 1);
        match &buffer[0] {
            Command::Watch { visible, open } => {
                assert_eq!(visible, "b");
                assert_eq!(open.as_slice(), ["b"]);
            }
            _ => panic!("watch was not replaced"),
        }

        let mut buffer = Vec::new();
        assert!(push_buffered(
            &mut buffer,
            Command::Watch {
                visible: "a".into(),
                open: Vec::new(),
            },
        )
        .is_none());
        for i in 0..MAX_BUFFERED_COMMANDS - 1 {
            assert!(push_buffered(&mut buffer, queued_method(i.to_string())).is_none());
        }
        assert_eq!(buffer.len(), MAX_BUFFERED_COMMANDS);
        assert!(push_buffered(
            &mut buffer,
            Command::Watch {
                visible: "z".into(),
                open: vec!["z".into()],
            },
        )
        .is_none());
        assert_eq!(buffer.len(), MAX_BUFFERED_COMMANDS);
        match &buffer[0] {
            Command::Watch { visible, .. } => assert_eq!(visible, "z"),
            _ => panic!("full buffer did not coalesce watch"),
        }
        let rejected = push_buffered(&mut buffer, queued_method("extra")).unwrap();
        match rejected {
            Command::Method { id, .. } => assert_eq!(id, "extra"),
            _ => panic!("full buffer did not reject the method"),
        }
        assert!(push_buffered(&mut buffer, Command::Stop).is_none());
        assert!(matches!(buffer.last(), Some(Command::Stop)));
    }

    #[test]
    fn cancelled_ids_forget_and_drop_the_oldest() {
        let mut set = CancelledIds::new();
        set.cancel("a");
        set.cancel("a");
        assert!(set.is_cancelled("a"));
        set.forget("a");
        assert!(!set.is_cancelled("a"));

        for i in 0..MAX_CANCELLED_IDS {
            set.cancel(format!("id-{i}"));
        }
        assert!(set.is_cancelled("id-0"));
        assert!(set.is_cancelled("id-1"));
        set.cancel("overflow");
        assert!(!set.is_cancelled("id-0"));
        assert!(set.is_cancelled("id-1"));
        assert!(set.is_cancelled("overflow"));
        set.forget("overflow");
        assert!(!set.is_cancelled("overflow"));
    }

    #[test]
    fn timeout_error_matches_message_display() {
        let err = Error::Timeout("sendMessage timed out".into());
        assert!(err.is_timeout());
        assert_eq!(err.to_string(), "sendMessage timed out");
        let other = Error::Message("sendMessage timed out".into());
        assert!(!other.is_timeout());
        assert_eq!(other.to_string(), err.to_string());
    }

    #[test]
    fn live_login_history_send_and_method_call() {
        let info = reqwest::blocking::get("http://127.0.0.1:3000/api/info");
        if !info
            .map(|response| response.status().is_success())
            .unwrap_or(false)
        {
            return;
        }
        let session = connect("http://127.0.0.1:3000", "admin", "adminadmin").expect("login");
        assert!(!session.auth().token.is_empty());
        let rooms = session.rooms().expect("rooms");
        let general = rooms
            .iter()
            .find(|room| room.name == "general")
            .expect("general");
        let history = session.history(general).expect("history");
        assert!(!history.is_empty());
        let marker = format!("zocket-live-{}", std::process::id());
        let sent = session.send(&general.id, &marker).expect("send");
        assert_eq!(sent.text, marker);
        let members = session.members(general).expect("members");
        assert!(members.iter().any(|member| member.username == "admin"));
        let prefs = session
            .get_json("/api/v1/users.getPreferences")
            .expect("prefs");
        assert!(prefs.get("preferences").is_some());
        let settings = session
            .call("getUserRoles", serde_json::json!([]))
            .expect("ddp method");
        assert!(settings.is_array());
        let listed = crate::BrowseQuery {
            text: String::new(),
            kind: "channels".into(),
            sort_by: "usersCount".into(),
            sort_direction: "desc".into(),
            page: 0,
            limit: 50,
        };
        let browsed = session.browse_channels(&listed).expect("browseChannels");
        assert!(
            browsed.results.iter().any(|room| room["name"] == "general"),
            "browseChannels did not list general"
        );
        let via_rest = session.directory(&listed).expect("directory");
        assert!(via_rest.total >= 1, "directory returned nothing");
        assert!(session.room_name_exists("general").expect("roomNameExists"));
        session.watch(&general.id, std::slice::from_ref(&general.id));
        session.mark_read(&general.id);
        std::thread::sleep(std::time::Duration::from_millis(400));
        let _ = session.poll();
    }
}
