//! Local REST + SSE external API (127.0.0.1 only, off by default).
use std::collections::{HashMap, HashSet, VecDeque};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use zocket_protocol::{ChatMessage, Rc0743Session, Room, Session};

pub const PORT: u16 = 9474;

#[derive(Clone, Default)]
pub struct Scopes { pub read: bool, pub send: bool, pub events: bool }

#[derive(Clone)]
struct Event { id: u64, kind: String, room_id: String, room_name: String, source: String, data: Value }

struct Hub {
    session: Option<Arc<Rc0743Session>>,
    token: String,
    scopes: Scopes,
    enabled: bool,
    started: bool,
    next_id: u64,
    events: VecDeque<Event>,
    subs: Vec<Sender<Event>>,
    idem: HashMap<String, (u64, Value)>,
    api_sent: HashSet<String>,
    rate: HashMap<String, (u64, u32)>,
}
impl Default for Hub {
    fn default() -> Self { Self { session: None, token: String::new(), scopes: Scopes::default(), enabled: false, started: false, next_id: 1, events: VecDeque::new(), subs: Vec::new(), idem: HashMap::new(), api_sent: HashSet::new(), rate: HashMap::new() } }
}
fn hub() -> &'static Mutex<Hub> { static H: OnceLock<Mutex<Hub>> = OnceLock::new(); H.get_or_init(|| Mutex::new(Hub::default())) }
fn now() -> u64 { SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() }

pub fn configure(session: Option<Arc<Rc0743Session>>, enabled: bool, token: String, scopes: Scopes) {
    let env_on = std::env::var("ZOCKET_API").map(|v| v == "1").unwrap_or(false);
    let env_token = std::env::var("ZOCKET_API_TOKEN").unwrap_or_default();
    let (enabled, token, scopes) = if env_on && !env_token.is_empty() {
        (true, env_token, Scopes { read: true, send: true, events: true })
    } else { (enabled, token, scopes) };
    let start = {
        let mut h = hub().lock().unwrap();
        h.session = session; h.enabled = enabled && !token.is_empty(); h.token = token; h.scopes = scopes;
        if h.enabled && !h.started { h.started = true; true } else { false }
    };
    if start {
        std::thread::spawn(|| {
            let Ok(listener) = TcpListener::bind(("127.0.0.1", PORT)) else { return };
            let _ = std::fs::write(crate::hosts::config_dir().join("api.json"), json!({"port":PORT,"version":1,"pid":std::process::id()}).to_string());
            for stream in listener.incoming().flatten() {
                std::thread::spawn(move || handle(stream));
            }
        });
    }
}

pub fn publish_message(msg: &ChatMessage, room_name: &str) {
    publish_message_event(msg, room_name, false);
}

/// Live message event. `edited` distinguishes an edit of a known message
/// from a fresh arrival. The DDP echo of an API-sent message is dropped:
/// the POST handler already published it, so consumers see it once.
pub fn publish_message_event(msg: &ChatMessage, room_name: &str, edited: bool) {
    {
        let mut h = hub().lock().unwrap();
        if h.api_sent.remove(&msg.id) { return; }
    }
    publish(if edited { "message.edited" } else { "message.created" }, msg, room_name, "user");
}
pub fn publish_deleted(room_id: &str, id: &str) {
    let msg = ChatMessage { id: id.into(), room_id: room_id.into(), text: String::new(), username: String::new(), name: String::new(), ts: String::new(), kind: String::new(), raw: Value::Null };
    publish("message.deleted", &msg, "", "user");
}
fn publish(kind: &str, msg: &ChatMessage, room_name: &str, source: &str) {
    let ev = {
        let mut h = hub().lock().unwrap();
        if !h.enabled { return; }
        let id = h.next_id; h.next_id += 1;
        let ev = Event { id, kind: kind.into(), room_id: msg.room_id.clone(), room_name: room_name.into(), source: source.into(),
            data: json!({"id":msg.id,"room_id":msg.room_id,"room_name":room_name,"sender":msg.username,"name":msg.name,"text":msg.text,"ts":msg.ts,"source":source}) };
        h.events.push_back(ev.clone());
        while h.events.len() > 1000 { h.events.pop_front(); }
        h.subs.retain(|s| s.send(ev.clone()).is_ok());
        ev
    };
    let _ = ev;
}

fn audit(action: &str, room: &str) {
    let dir = crate::hosts::config_dir(); let _ = std::fs::create_dir_all(&dir);
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("api-audit.jsonl")) {
        let _ = writeln!(f, "{}", json!({"ts":now(),"action":action,"room":room}));
    }
}
pub fn audit_recent() -> String {
    let text = std::fs::read_to_string(crate::hosts::config_dir().join("api-audit.jsonl")).unwrap_or_default();
    text.lines().rev().take(10).collect::<Vec<_>>().join("\n")
}

fn ct_eq(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    let mut diff = (a.len() ^ b.len()) as u8;
    for i in 0..a.len().max(b.len()) { diff |= a.get(i).copied().unwrap_or(0) ^ b.get(i).copied().unwrap_or(0); }
    diff == 0
}
fn pct(s: &str) -> String {
    let b = s.as_bytes(); let mut out = Vec::new(); let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&s[i+1..i+3], 16) { out.push(v); i += 3; continue; }
        }
        out.push(if b[i] == b'+' { b' ' } else { b[i] }); i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}
fn query(q: &str) -> HashMap<String, String> {
    q.split('&').filter(|p| !p.is_empty()).map(|p| { let (k, v) = p.split_once('=').unwrap_or((p, "")); (pct(k), pct(v)) }).collect()
}
fn reply(stream: &mut TcpStream, code: u32, body: Value) {
    let text = body.to_string();
    let _ = write!(stream, "HTTP/1.1 {code} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", text.len(), text);
}
fn msg_json(m: &ChatMessage) -> Value { json!({"id":m.id,"room_id":m.room_id,"sender":m.username,"name":m.name,"text":m.text,"ts":m.ts}) }
fn room_json(r: &Room) -> Value { json!({"id":r.id,"type":r.kind,"name":r.name,"unread":r.unread}) }

fn resolve(session: &Rc0743Session, spec: &str) -> Result<Room, String> {
    let rooms = session.rooms().map_err(|e| e.to_string())?;
    if let Some(name) = spec.strip_prefix('#') {
        return rooms.into_iter().find(|r| r.name == name).ok_or_else(|| "room not found".into());
    }
    if let Some(user) = spec.strip_prefix('@') {
        if let Some(r) = rooms.iter().find(|r| r.kind == "d" && (r.name == user || r.sub.get("name").and_then(|v| v.as_str()) == Some(user))) {
            return Ok(r.clone());
        }
        let body = session.post_json("/api/v1/im.create", json!({"username": user})).map_err(|e| e.to_string())?;
        let id = body.pointer("/room/_id").and_then(|v| v.as_str()).ok_or("dm create failed")?.to_string();
        let rooms = session.rooms().map_err(|e| e.to_string())?;
        return rooms.into_iter().find(|r| r.id == id).ok_or_else(|| "dm not found".into());
    }
    rooms.into_iter().find(|r| r.id == spec || r.name == spec).ok_or_else(|| "room not found".into())
}

fn handle(mut stream: TcpStream) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(30)));
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut line = String::new();
    if reader.read_line(&mut line).is_err() { return; }
    let parts: Vec<&str> = line.split_whitespace().collect();
    if parts.len() < 2 { return; }
    let (method, target) = (parts[0].to_string(), parts[1].to_string());
    let mut headers: HashMap<String, String> = HashMap::new();
    loop {
        let mut l = String::new();
        if reader.read_line(&mut l).unwrap_or(0) == 0 || l == "\r\n" || l == "\n" { break; }
        if let Some((k, v)) = l.split_once(':') { headers.insert(k.trim().to_lowercase(), v.trim().into()); }
    }
    let host = headers.get("host").cloned().unwrap_or_default();
    // Exact loopback host only: a prefix check would let a rebinding
    // domain like 127.0.0.1.example.com through.
    let host_name = host.rsplit_once(':').map(|(h, _)| h).unwrap_or(&host);
    if !matches!(host_name, "127.0.0.1" | "localhost" | "[::1]") { reply(&mut stream, 403, json!({"error":"host"})); return; }
    let len: usize = headers.get("content-length").and_then(|v| v.parse().ok()).unwrap_or(0);
    let mut body = vec![0u8; len.min(1_000_000)];
    let _ = reader.read_exact(&mut body);
    let (path, qs) = target.split_once('?').unwrap_or((&target, ""));
    let path = pct(path);
    let q = query(qs);
    if path == "/v1/health" { reply(&mut stream, 200, json!({"ok":true,"version":1})); return; }
    let (enabled, token, scopes, session) = { let h = hub().lock().unwrap(); (h.enabled, h.token.clone(), h.scopes.clone(), h.session.clone()) };
    if !enabled { reply(&mut stream, 503, json!({"error":"api disabled"})); return; }
    let auth = headers.get("authorization").cloned().unwrap_or_default();
    if !ct_eq(auth.strip_prefix("Bearer ").unwrap_or(""), &token) { reply(&mut stream, 401, json!({"error":"unauthorized"})); return; }
    let Some(session) = session else { reply(&mut stream, 503, json!({"error":"not logged in"})); return; };
    // rate limit
    {
        let mut h = hub().lock().unwrap();
        let key = if method == "POST" { "send" } else { "read" };
        let e = h.rate.entry(key.into()).or_insert((now(), 0));
        if now() - e.0 >= 60 { *e = (now(), 0); }
        e.1 += 1;
        if e.1 > if key == "send" { 30 } else { 120 } { reply(&mut stream, 429, json!({"error":"rate limit"})); return; }
    }
    let need = |ok: bool, stream: &mut TcpStream| -> bool { if !ok { reply(stream, 403, json!({"error":"scope"})); } ok };
    match (method.as_str(), path.as_str()) {
        ("GET", "/v1/rooms") => {
            if !need(scopes.read, &mut stream) { return; }
            match session.rooms() { Ok(rooms) => { audit("rooms", ""); reply(&mut stream, 200, json!({"rooms": rooms.iter().map(room_json).collect::<Vec<_>>() })); }
                Err(e) => reply(&mut stream, 502, json!({"error":e.to_string()})) }
        }
        ("GET", "/v1/users") => {
            if !need(scopes.read, &mut stream) { return; }
            let term = q.get("query").cloned().unwrap_or_default();
            match session.user_autocomplete(&term, &[]) {
                Ok(users) => reply(&mut stream, 200, json!({"users": users.iter().map(|u| json!({"username":u.get("username"),"name":u.get("name")})).collect::<Vec<_>>() })),
                Err(e) => reply(&mut stream, 502, json!({"error":e.to_string()})) }
        }
        ("POST", "/v1/messages") => {
            if !need(scopes.send, &mut stream) { return; }
            let v: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
            let room_spec = v.get("room").and_then(|x| x.as_str()).unwrap_or("");
            let text = v.get("text").and_then(|x| x.as_str()).unwrap_or("");
            if room_spec.is_empty() || text.is_empty() { reply(&mut stream, 400, json!({"error":"room and text required"})); return; }
            if let Some(key) = v.get("idempotency_key").and_then(|x| x.as_str()) {
                let h = hub().lock().unwrap();
                if let Some((ts, resp)) = h.idem.get(key) { if now() - ts < 86400 { let r = resp.clone(); drop(h); reply(&mut stream, 200, r); return; } }
            }
            match resolve(&session, room_spec).and_then(|room| {
                let name = room.name.clone();
                session.send(&room.id, text).map(|m| (room, name, m)).map_err(|e| e.to_string())
            }) {
                Ok((room, name, m)) => {
                    let resp = json!({"id":m.id,"room_id":room.id,"ts":m.ts,"source":"api"});
                    { let mut h = hub().lock().unwrap();
                      if h.api_sent.len() > 512 { h.api_sent.clear(); }
                      h.api_sent.insert(m.id.clone());
                      h.idem.retain(|_, (ts, _)| now() - *ts < 86400);
                      if let Some(key) = v.get("idempotency_key").and_then(|x| x.as_str()) { h.idem.insert(key.into(), (now(), resp.clone())); } }
                    publish("message.created", &m, &name, "api");
                    audit("send", &room.id);
                    reply(&mut stream, 201, resp);
                }
                Err(e) => reply(&mut stream, 502, json!({"error":e})),
            }
        }
        ("GET", "/v1/search") => {
            if !need(scopes.read, &mut stream) { return; }
            let text = q.get("q").cloned().unwrap_or_default();
            let limit: i64 = q.get("limit").and_then(|v| v.parse().ok()).unwrap_or(50).clamp(1, 200);
            let room_id = match q.get("room") { Some(spec) => match resolve(&session, spec) { Ok(r) => r.id, Err(e) => { reply(&mut stream, 404, json!({"error":e})); return; } },
                None => session.rooms().ok().and_then(|r| r.first().map(|x| x.id.clone())).unwrap_or_default() };
            match session.search_messages(&room_id, &text, q.get("room").is_none(), limit) {
                Ok(ms) => { audit("search", &room_id); reply(&mut stream, 200, json!({"messages": ms.iter().map(msg_json).collect::<Vec<_>>() })); }
                Err(e) => reply(&mut stream, 502, json!({"error":e.to_string()})) }
        }
        ("GET", "/v1/events") => {
            if !need(scopes.events, &mut stream) { return; }
            sse(&mut stream, &headers, &q);
        }
        ("GET", p) if p.starts_with("/v1/rooms/") && p.ends_with("/messages") => {
            if !need(scopes.read, &mut stream) { return; }
            let spec = p.trim_start_matches("/v1/rooms/").trim_end_matches("/messages").trim_matches('/');
            let limit: i64 = q.get("limit").and_then(|v| v.parse().ok()).unwrap_or(50).clamp(1, 200);
            let before = q.get("before").map(|ts| json!(ts));
            match resolve(&session, spec).and_then(|room| {
                session.load_history(&room.id, before.as_ref(), limit, None)
                    .map(|page| (room, page.messages)).map_err(|e| e.to_string())
            }) {
                Ok((room, mut ms)) => {
                    ms.sort_by(|a, b| b.ts.cmp(&a.ts)); ms.truncate(limit as usize);
                    audit("history", &room.id);
                    reply(&mut stream, 200, json!({"messages": ms.iter().map(msg_json).collect::<Vec<_>>(), "next_cursor": ms.last().map(|m| m.ts.clone())}));
                }
                Err(e) => reply(&mut stream, 502, json!({"error":e})),
            }
        }
        _ => reply(&mut stream, 404, json!({"error":"not found"})),
    }
}

fn sse(stream: &mut TcpStream, headers: &HashMap<String, String>, q: &HashMap<String, String>) {
    let last: u64 = headers.get("last-event-id").and_then(|v| v.parse().ok())
        .or_else(|| q.get("last_event_id").and_then(|v| v.parse().ok())).unwrap_or(0);
    let rooms_filter: Vec<String> = q.get("rooms").map(|s| s.split(',').map(|x| x.trim().trim_start_matches('#').to_string()).collect()).unwrap_or_default();
    let types_filter: Vec<String> = q.get("types").map(|s| s.split(',').map(|x| x.trim().to_string()).collect()).unwrap_or_default();
    let exclude_api = q.get("exclude_source").map(|s| s == "api").unwrap_or(false);
    let (tx, rx): (Sender<Event>, Receiver<Event>) = channel();
    let replay: Vec<Event> = {
        let mut h = hub().lock().unwrap();
        h.subs.push(tx);
        h.events.iter().filter(|e| e.id > last).cloned().collect()
    };
    let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\nConnection: keep-alive\r\n\r\n");
    let matches = |e: &Event| (rooms_filter.is_empty() || rooms_filter.contains(&e.room_id) || rooms_filter.contains(&e.room_name))
        && (types_filter.is_empty() || types_filter.contains(&e.kind)) && !(exclude_api && e.source == "api");
    let send_ev = |stream: &mut TcpStream, e: &Event| -> bool {
        write!(stream, "id: {}\nevent: {}\ndata: {}\n\n", e.id, e.kind, e.data).is_ok() && stream.flush().is_ok()
    };
    if last > 0 && replay.is_empty() {
        // gap unknown; tell client to resync if buffer no longer covers
        let oldest = hub().lock().unwrap().events.front().map(|e| e.id).unwrap_or(0);
        if oldest > last + 1 { let _ = write!(stream, "event: resync\ndata: {{}}\n\n"); }
    }
    for e in &replay { if matches(e) && !send_ev(stream, e) { return; } }
    audit("events", "");
    loop {
        match rx.recv_timeout(Duration::from_secs(25)) {
            Ok(e) => { if matches(&e) && !send_ev(stream, &e) { return; } }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                if write!(stream, ": heartbeat\n\n").is_err() || stream.flush().is_err() { return; }
            }
            Err(_) => return,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn auth_ct_and_query() {
        assert!(ct_eq("abc", "abc")); assert!(!ct_eq("abc", "abd"));
        assert_eq!(query("q=%E3%81%82&room=%23general").get("room").unwrap(), "#general");
    }
}
