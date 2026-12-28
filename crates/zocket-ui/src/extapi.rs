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
fn room_json(r: &Room) -> Value { json!({"id":r.id,"type":r.kind,"name":r.name,"unread":r.unread,"alert":r.alert,"last_read":zocket_protocol::ts_string(r.sub.get("ls"))}) }
fn unread_messages(session:&Rc0743Session, room:&Room, limit:i64) -> Result<Vec<ChatMessage>,String> {
    let since=zocket_protocol::ts_string(room.sub.get("ls"));
    let want=limit.max(room.unread as i64).clamp(1,200);
    let page=session.load_history(&room.id,None,want,room.sub.get("ls")).map_err(|e|e.to_string())?;
    let mut ms:Vec<_>=page.messages.into_iter().filter(|m| since.is_empty() || m.ts>since).collect();
    ms.sort_by(|a,b|a.ts.cmp(&b.ts));
    if ms.len()>limit as usize { ms=ms.split_off(ms.len()-limit as usize); }
    Ok(ms)
}


fn b64_encode(data:&[u8])->String{const T:&[u8]=b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";let mut o=String::new();for c in data.chunks(3){let n=c.len();let v=((c[0] as u32)<<16)|((*c.get(1).unwrap_or(&0) as u32)<<8)|(*c.get(2).unwrap_or(&0) as u32);o.push(T[(v>>18)as usize&63]as char);o.push(T[(v>>12)as usize&63]as char);o.push(if n>1{T[(v>>6)as usize&63]as char}else{'='});o.push(if n>2{T[v as usize&63]as char}else{'='});}o}
fn b64_decode(s:&str)->Result<Vec<u8>,String>{let mut vals=Vec::new();for ch in s.bytes().filter(|b|!b.is_ascii_whitespace()){let v=match ch{b'A'..=b'Z'=>ch-b'A',b'a'..=b'z'=>ch-b'a'+26,b'0'..=b'9'=>ch-b'0'+52,b'+'=>62,b'/'=>63,b'='=>break,_=>return Err("bad base64".into())};vals.push(v);}let mut o=Vec::new();for c in vals.chunks(4){if c.len()<2{break;}o.push((c[0]<<2)|(c[1]>>4));if c.len()>2{o.push(((c[1]&15)<<4)|(c[2]>>2));}if c.len()>3{o.push(((c[2]&3)<<6)|c[3]);}}Ok(o)}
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

fn reminder_json(e: &crate::reminders::Entry) -> Value {
    json!({"id":e.id,"room_id":e.room_id,"room_label":e.room_label,"message_id":e.message_id,"author":e.author,"text":e.text,"due":e.due,"status":e.status,"created":e.created})
}
fn catchup_json(i: &crate::catchup::Item) -> Value {
    json!({"key":i.key,"priority":i.priority,"category":i.category,"tag":i.tag,"room_id":i.room_id,"room_label":i.room_label,"message_id":i.message_id,"reminder_id":i.reminder_id,"author":i.author,"username":i.username,"text":i.text,"ts":i.ts,"unread":i.unread})
}
fn room_snap(r: &Room) -> crate::catchup::RoomSnap {
    crate::catchup::RoomSnap {
        id: r.id.clone(),
        label: if r.kind == "d" { r.name.clone() } else if r.name.is_empty() { r.id.clone() } else { format!("#{}", r.name) },
        kind: r.kind.clone(),
        unread: r.unread,
        user_mentions: r.sub.get("userMentions").and_then(|v| v.as_i64()).unwrap_or(0) as i32,
        group_mentions: r.sub.get("groupMentions").and_then(|v| v.as_i64()).unwrap_or(0) as i32,
        favorite: r.favorite,
        muted: crate::catchup::muted(&r.sub),
        ls: zocket_protocol::ts_string(r.sub.get("ls")),
        attempts: 0,
    }
}
/// Catch-up items over the REST API. Same queue discipline as the UI:
/// batches of four rooms, paced, one retry on too-many-requests.
/// `loadHistory` only, so fetching never marks anything read.
fn catchup_items(session: &Rc0743Session, limit: usize) -> Result<Vec<crate::catchup::Item>, String> {
    let me = session.auth().username.clone();
    let rooms = session.rooms().map_err(|e| e.to_string())?;
    let mut queue: Vec<crate::catchup::RoomSnap> = rooms.iter().map(room_snap)
        .filter(|r| !r.muted && (r.unread > 0 || r.user_mentions > 0)).collect();
    let now = now() as i64;
    let mut items: Vec<crate::catchup::Item> = crate::reminders::load().iter()
        .filter(|e| e.status == "due")
        .map(|e| crate::catchup::reminder_item(e, now)).collect();
    let mut first = true;
    while !queue.is_empty() {
        if !first { std::thread::sleep(Duration::from_millis(250)); }
        first = false;
        let batch: Vec<_> = queue.drain(..queue.len().min(4)).collect();
        let results = crate::jobs::parallel_map(batch, 4, |room| {
            let want = (room.unread as i64).clamp(1, 50);
            let ls = if room.ls.is_empty() { None } else { Some(json!(room.ls)) };
            match session.load_history(&room.id, None, want, ls.as_ref()) {
                Ok(page) => (room.clone(), page.messages.iter()
                    .filter(|m| room.ls.is_empty() || m.ts > room.ls)
                    .filter_map(|m| crate::catchup::classify(&room, m, &me)).collect::<Vec<_>>(), None),
                Err(err) => (room, Vec::new(), Some(err.to_string())),
            }
        });
        let mut rate = false;
        for (room, found, error) in results {
            match error {
                None => items.extend(found),
                Some(e) if crate::catchup::is_rate_limited(&e) && room.attempts == 0 => {
                    rate = true;
                    let mut retry = room; retry.attempts += 1; queue.push(retry);
                }
                Some(_) => {}
            }
        }
        if rate && !queue.is_empty() { std::thread::sleep(Duration::from_secs(5)); }
    }
    crate::catchup::sort_items(&mut items);
    items.truncate(limit);
    Ok(items)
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
        let key = if method == "GET" { "read" } else { "send" };
        let e = h.rate.entry(key.into()).or_insert((now(), 0));
        if now() - e.0 >= 60 { *e = (now(), 0); }
        e.1 += 1;
        if e.1 > if key == "send" { 30 } else { 120 } { reply(&mut stream, 429, json!({"error":"rate limit"})); return; }
    }
    let need = |ok: bool, stream: &mut TcpStream| -> bool { if !ok { reply(stream, 403, json!({"error":"scope"})); } ok };
    match (method.as_str(), path.as_str()) {
        ("GET", "/v1/rooms") => {
            if !need(scopes.read, &mut stream) { return; }
            match session.rooms() { Ok(mut rooms) => { let term=q.get("query").cloned().unwrap_or_default().to_lowercase();
                if !term.is_empty() { rooms.retain(|r| r.name.to_lowercase().contains(&term) || r.id==term); }
                if let Some(t)=q.get("type") { rooms.retain(|r| &r.kind==t); }
                let total=rooms.len(); let offset:usize=q.get("offset").and_then(|v|v.parse().ok()).unwrap_or(0);
                let limit:usize=q.get("limit").and_then(|v|v.parse().ok()).unwrap_or(200).clamp(1,1000);
                let page:Vec<_>=rooms.into_iter().skip(offset).take(limit).collect();
                audit("rooms", ""); reply(&mut stream, 200, json!({"rooms": page.iter().map(room_json).collect::<Vec<_>>(), "total":total, "offset":offset, "limit":limit, "next_offset": if offset+page.len()<total {json!(offset+page.len())} else {Value::Null}})); }
                Err(e) => reply(&mut stream, 502, json!({"error":e.to_string()})) }
        }
        ("GET", "/v1/users") => {
            if !need(scopes.read, &mut stream) { return; }
            let term = q.get("query").cloned().unwrap_or_default();
            match session.user_autocomplete(&term, &[]) {
                Ok(users) => { let offset:usize=q.get("offset").and_then(|v|v.parse().ok()).unwrap_or(0);
                    let limit:usize=q.get("limit").and_then(|v|v.parse().ok()).unwrap_or(50).clamp(1,200);
                    let total=users.len(); let page:Vec<_>=users.into_iter().skip(offset).take(limit).collect();
                    reply(&mut stream, 200, json!({"users": page.iter().map(|u| json!({"username":u.get("username"),"name":u.get("name")})).collect::<Vec<_>>(), "total":total, "offset":offset, "limit":limit})); }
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
        ("GET", "/v1/unread") => {
            if !need(scopes.read, &mut stream) { return; }
            let limit: i64 = q.get("limit_per_room").and_then(|v| v.parse().ok()).unwrap_or(50).clamp(1, 200);
            let include = q.get("include_messages").map(|v| v!="false" && v!="0").unwrap_or(true);
            match session.rooms() {
                Ok(mut rooms) => {
                    if let Some(spec)=q.get("room") { match resolve(&session,spec){Ok(r)=>rooms.retain(|x|x.id==r.id),Err(e)=>{reply(&mut stream,404,json!({"error":e}));return;}} }
                    rooms.retain(|r| r.unread>0 || r.alert);
                    rooms.sort_by(|a,b| b.unread.cmp(&a.unread).then(b.last_message.cmp(&a.last_message)));
                    let total: i32 = rooms.iter().map(|r|r.unread.max(0)).sum();
                    let mut out=Vec::new();
                    for room in &rooms {
                        let mut item=room_json(room);
                        if include { match unread_messages(&session,room,limit){Ok(ms)=>{item["messages"]=json!(ms.iter().map(msg_json).collect::<Vec<_>>()); item["returned"]=json!(ms.len()); item["truncated"]=json!(room.unread as usize>ms.len());} Err(e)=>{item["error"]=json!(e);}} }
                        out.push(item);
                    }
                    audit("unread","");
                    reply(&mut stream,200,json!({"total_unread":total,"rooms":out}));
                }
                Err(e)=>reply(&mut stream,502,json!({"error":e.to_string()}))
            }
        }
        ("GET", "/v1/catchup") => {
            if !need(scopes.read, &mut stream) { return; }
            let limit: usize = q.get("limit").and_then(|v| v.parse().ok()).unwrap_or(100).clamp(1, 500);
            match catchup_items(&session, limit) {
                Ok(items) => { audit("catchup", ""); reply(&mut stream, 200, json!({"items": items.iter().map(catchup_json).collect::<Vec<_>>() })); }
                Err(e) => reply(&mut stream, 502, json!({"error":e})),
            }
        }
        ("GET", "/v1/reminders") => {
            if !need(scopes.read, &mut stream) { return; }
            let entries = crate::reminders::load();
            audit("reminders", "");
            reply(&mut stream, 200, json!({"reminders": entries.iter().map(reminder_json).collect::<Vec<_>>() }));
        }
        ("POST", "/v1/reminders") => {
            if !need(scopes.send, &mut stream) { return; }
            let v: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
            let room_spec = v.get("room").and_then(|x| x.as_str()).unwrap_or("");
            let message_id = v.get("message_id").and_then(|x| x.as_str()).unwrap_or("");
            let now = now() as i64;
            let due = v.get("due").and_then(|x| x.as_i64())
                .or_else(|| v.get("preset").and_then(|x| x.as_str()).and_then(|p| crate::reminders::preset_due(p, now)));
            let Some(due) = due.filter(|due| *due > now) else {
                reply(&mut stream, 400, json!({"error":"due (future unix seconds) or preset 20m|1h|3h|tomorrow9|monday9 required"})); return;
            };
            if room_spec.is_empty() || message_id.is_empty() { reply(&mut stream, 400, json!({"error":"room and message_id required"})); return; }
            match resolve(&session, room_spec) {
                Ok(room) => {
                    let mut entries = crate::reminders::load();
                    let entry = crate::reminders::Entry {
                        id: format!("{}-{}-{}", now, message_id, entries.len()),
                        room_id: room.id.clone(),
                        room_label: room_snap(&room).label,
                        message_id: message_id.to_string(),
                        author: v.get("author").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                        username: v.get("username").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                        text: v.get("text").and_then(|x| x.as_str()).unwrap_or("").chars().take(140).collect(),
                        due, status: "pending".into(), created: now,
                    };
                    entries.push(entry.clone());
                    crate::reminders::sort_oldest_first(&mut entries);
                    crate::reminders::save(&entries);
                    audit("reminder-create", &room.id);
                    reply(&mut stream, 201, reminder_json(&entry));
                }
                Err(e) => reply(&mut stream, 404, json!({"error":e})),
            }
        }
        ("DELETE", p) if p.starts_with("/v1/reminders/") => {
            if !need(scopes.send, &mut stream) { return; }
            let id = p.trim_start_matches("/v1/reminders/").trim_matches('/');
            let mut entries = crate::reminders::load();
            let before = entries.len();
            entries.retain(|e| e.id != id);
            if entries.len() == before { reply(&mut stream, 404, json!({"error":"reminder not found"})); return; }
            crate::reminders::save(&entries);
            audit("reminder-delete", "");
            reply(&mut stream, 200, json!({"ok":true,"id":id}));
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

        ("GET", "/v1/me") => { if !need(scopes.read,&mut stream){return;}
            match session.get_json("/api/v1/me") { Ok(v)=>reply(&mut stream,200,json!({"username":v.get("username"),"name":v.get("name"),"status":v.get("status"),"status_text":v.get("statusText")})), Err(e)=>reply(&mut stream,502,json!({"error":e.to_string()})) } }
        ("POST", "/v1/presence") => { if !need(scopes.send,&mut stream){return;}
            let v:Value=serde_json::from_slice(&body).unwrap_or(Value::Null);
            let status=v.get("status").and_then(|x|x.as_str()).unwrap_or("");
            if !matches!(status,"online"|"away"|"busy"|"offline") { reply(&mut stream,400,json!({"error":"status online|away|busy|offline"})); return; }
            let text=v.get("status_text").and_then(|x|x.as_str()).unwrap_or("");
            let r=session.call("UserPresence:setDefaultStatus",json!([status])).and_then(|_| if text.is_empty(){Ok(Value::Null)}else{session.post_json("/api/v1/users.setStatus",json!({"message":text}))});
            match r { Ok(_)=>{audit("presence","");reply(&mut stream,200,json!({"ok":true,"status":status}));} Err(e)=>reply(&mut stream,502,json!({"error":e.to_string()})) } }
        ("POST", "/v1/dm") => { if !need(scopes.send,&mut stream){return;}
            let v:Value=serde_json::from_slice(&body).unwrap_or(Value::Null);
            let user=v.get("username").and_then(|x|x.as_str()).unwrap_or("");
            match resolve(&session,&format!("@{user}")) { Ok(r)=>{audit("dm",&r.id);reply(&mut stream,200,room_json(&r));} Err(e)=>reply(&mut stream,502,json!({"error":e})) } }
        ("POST", p) if p.starts_with("/v1/rooms/") && (p.ends_with("/read")||p.ends_with("/unread")||p.ends_with("/typing")||p.ends_with("/upload")) => {
            if !need(scopes.send,&mut stream){return;}
            let spec=p.trim_start_matches("/v1/rooms/").rsplit_once('/').map(|(a,_)|a).unwrap_or("");
            let action=p.rsplit('/').next().unwrap_or("");
            match resolve(&session,spec) { Ok(room)=>{
                let v:Value=serde_json::from_slice(&body).unwrap_or(Value::Null);
                let r:Result<Value,String>=match action {
                    "read"=>{session.mark_read(&room.id);Ok(json!({"ok":true}))}
                    "unread"=>session.mark_unread(&room.id).map(|_|json!({"ok":true})).map_err(|e|e.to_string()),
                    "typing"=>{session.notify_typing(&room.id,&session.auth().name,v.get("typing").and_then(|x|x.as_bool()).unwrap_or(true));Ok(json!({"ok":true}))}
                    _=>{ let name=v.get("filename").and_then(|x|x.as_str()).unwrap_or("file");
                         let mime=v.get("mime").and_then(|x|x.as_str()).unwrap_or("application/octet-stream");
                         let data=match b64_decode(v.get("data_base64").and_then(|x|x.as_str()).unwrap_or("")){Ok(d)=>d,Err(e)=>{reply(&mut stream,400,json!({"error":e}));return;}};
                         if data.len()>25_000_000 {Err("file too large (25MB cap)".into())} else {session.upload(&room.id,name,mime,data,v.get("text").and_then(|x|x.as_str()).unwrap_or("")).map_err(|e|e.to_string())} }
                };
                match r { Ok(v)=>{audit(action,&room.id);reply(&mut stream,200,v);} Err(e)=>reply(&mut stream,502,json!({"error":e})) }
            } Err(e)=>reply(&mut stream,404,json!({"error":e})) } }
        ("GET", p) if p.starts_with("/v1/rooms/") => {
            if !need(scopes.read,&mut stream){return;}
            let rest=p.trim_start_matches("/v1/rooms/");
            let (spec,sub)=match rest.rsplit_once('/') { Some((a,b)) if matches!(b,"members"|"files"|"pinned"|"starred"|"mentions")=>(a,b), _=>(rest,"info") };
            match resolve(&session,spec) { Ok(room)=>{
                let limit:i64=q.get("limit").and_then(|v|v.parse().ok()).unwrap_or(50).clamp(1,200);
                match sub {
                    "members"=>match session.members(&room){Ok(ms)=>reply(&mut stream,200,json!({"members":ms.iter().map(|m|json!({"username":m.username,"name":m.name,"status":m.status})).collect::<Vec<_>>()})),Err(e)=>reply(&mut stream,502,json!({"error":e.to_string()}))},
                    "files"=>match session.room_files_limit(&room.id,q.get("query").map(|s|s.as_str()).unwrap_or(""),limit){Ok(fs)=>reply(&mut stream,200,json!({"files":fs.iter().map(|f|json!({"id":f.get("_id"),"name":f.get("name"),"size":f.get("size"),"type":f.get("type"),"url":f.get("url"),"uploaded_at":zocket_protocol::ts_string(f.get("uploadedAt"))})).collect::<Vec<_>>()})),Err(e)=>reply(&mut stream,502,json!({"error":e.to_string()}))},
                    "pinned"|"starred"|"mentions"=>{let r=match sub{"pinned"=>session.pinned(&room.id,limit),"starred"=>session.starred(&room.id,limit),_=>session.mentioned(&room.id,limit)};
                        match r{Ok(ms)=>reply(&mut stream,200,json!({"messages":ms.iter().map(msg_json).collect::<Vec<_>>()})),Err(e)=>reply(&mut stream,502,json!({"error":e.to_string()}))}}
                    _=>{let mut v=room_json(&room);v["topic"]=json!(room.topic);v["users_count"]=json!(room.users_count);reply(&mut stream,200,v);}
                } audit(sub,&room.id);
            } Err(e)=>reply(&mut stream,404,json!({"error":e})) } }
        ("POST", p) if p.starts_with("/v1/messages/") => {
            if !need(scopes.send,&mut stream){return;}
            let rest=p.trim_start_matches("/v1/messages/");
            let Some((id,action))=rest.rsplit_once('/') else { reply(&mut stream,404,json!({"error":"not found"})); return; };
            let v:Value=serde_json::from_slice(&body).unwrap_or(Value::Null);
            let r:Result<Value,String>=match action {
                "react"=>session.call("setReaction",zocket_protocol::set_reaction_params(v.get("reaction").and_then(|x|x.as_str()).unwrap_or(""),id)).map(|_|json!({"ok":true})).map_err(|e|e.to_string()),
                "edit"=>session.call("updateMessage",zocket_protocol::update_message_params(id,v.get("room_id").and_then(|x|x.as_str()).unwrap_or(""),v.get("text").and_then(|x|x.as_str()).unwrap_or(""))).map(|_|json!({"ok":true})).map_err(|e|e.to_string()),
                "delete"=>session.call("deleteMessage",zocket_protocol::delete_message_params(id)).map(|_|json!({"ok":true})).map_err(|e|e.to_string()),
                "pin"=>session.post_json("/api/v1/chat.pinMessage",json!({"messageId":id})).map(|_|json!({"ok":true})).map_err(|e|e.to_string()),
                "unpin"=>session.post_json("/api/v1/chat.unPinMessage",json!({"messageId":id})).map(|_|json!({"ok":true})).map_err(|e|e.to_string()),
                "star"=>session.post_json("/api/v1/chat.starMessage",json!({"messageId":id})).map(|_|json!({"ok":true})).map_err(|e|e.to_string()),
                "unstar"=>session.post_json("/api/v1/chat.unStarMessage",json!({"messageId":id})).map(|_|json!({"ok":true})).map_err(|e|e.to_string()),
                _=>Err("unknown action".into()),
            };
            match r { Ok(v)=>{audit(action,"");reply(&mut stream,200,v);} Err(e)=>reply(&mut stream,502,json!({"error":e})) } }
        ("GET", "/v1/download") => { if !need(scopes.read,&mut stream){return;}
            let url=q.get("url").cloned().unwrap_or_default();
            // Only same-server file paths; never arbitrary URLs (SSRF/privacy).
            if !url.starts_with("/file-upload/") && !url.starts_with("/ufs/") { reply(&mut stream,400,json!({"error":"url must be a server file path"})); return; }
            match session.get_bytes_capped(&url,10_000_000) { Ok(f)=>{audit("download","");reply(&mut stream,200,json!({"filename":f.filename,"content_type":f.content_type,"size":f.bytes.len(),"data_base64":b64_encode(&f.bytes)}));} Err(e)=>reply(&mut stream,502,json!({"error":e.to_string()})) } }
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


/// Stdio MCP adapter (`--mcp`): thin JSON-RPC wrapper over the local REST
/// API. Token comes from ZOCKET_API_TOKEN (never argv), port from
/// ZOCKET_API_PORT (default 9474). The GUI app must be running with the
/// external API enabled; scopes still apply server-side.
pub fn run_mcp() {
    use std::io::BufRead as _;
    let stdin = std::io::stdin();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() { continue; }
        let Ok(req) = serde_json::from_str::<Value>(&line) else { continue };
        let id = req.get("id").cloned().unwrap_or(Value::Null);
        let method = req.get("method").and_then(|v| v.as_str()).unwrap_or("");
        let result: Value = match method {
            "initialize" => json!({"protocolVersion":req.pointer("/params/protocolVersion").cloned().unwrap_or(json!("2024-11-05")),"capabilities":{"tools":{}},"serverInfo":{"name":"zocket-chat","version":env!("CARGO_PKG_VERSION")}}),
            "notifications/initialized" | "notifications/cancelled" => continue,
            "ping" => json!({}),
            "tools/list" => json!({"tools": mcp_tools()}),
            "tools/call" => {
                let name = req.pointer("/params/name").and_then(|v| v.as_str()).unwrap_or("");
                let args = req.pointer("/params/arguments").cloned().unwrap_or(json!({}));
                match mcp_call(name, &args) {
                    Ok(v) => json!({"content":[{"type":"text","text":v.to_string()}],"structuredContent":v,"isError":false}),
                    Err(e) => json!({"content":[{"type":"text","text":e}],"isError":true}),
                }
            }
            _ => { println!("{}", json!({"jsonrpc":"2.0","id":id,"error":{"code":-32601,"message":"method not found"}})); continue; }
        };
        println!("{}", json!({"jsonrpc":"2.0","id":id,"result":result}));
        let _ = std::io::stdout().flush();
    }
}
fn mcp_tools() -> Value { json!([
 {"name":"list_rooms","description":"List/search joined channels, groups and DMs with unread counts (paginated)","inputSchema":{"type":"object","properties":{"query":{"type":"string"},"type":{"type":"string","enum":["c","p","d"]},"limit":{"type":"integer"},"offset":{"type":"integer"}}}},
 {"name":"list_people","description":"Search people by username/name (paginated)","inputSchema":{"type":"object","properties":{"query":{"type":"string"},"limit":{"type":"integer"},"offset":{"type":"integer"}}}},
 {"name":"get_unread","description":"Unread rooms, counts, and messages since last read","inputSchema":{"type":"object","properties":{"room":{"type":"string"},"limit_per_room":{"type":"integer","minimum":1,"maximum":200},"include_messages":{"type":"boolean"}}}},
 {"name":"get_history","description":"Recent messages in a room (#channel, @user, or id)","inputSchema":{"type":"object","properties":{"room":{"type":"string"},"limit":{"type":"integer"}},"required":["room"]}},
 {"name":"search_messages","description":"Search messages","inputSchema":{"type":"object","properties":{"q":{"type":"string"},"room":{"type":"string"},"limit":{"type":"integer"}},"required":["q"]}},
 {"name":"room_info","description":"Room info, members, files, pinned, starred or mentions","inputSchema":{"type":"object","properties":{"room":{"type":"string"},"view":{"type":"string","enum":["info","members","files","pinned","starred","mentions"]},"limit":{"type":"integer"}},"required":["room"]}},
 {"name":"message_action","description":"react/edit/delete/pin/unpin/star/unstar a message (send scope; server enforces own-message rules)","inputSchema":{"type":"object","properties":{"message_id":{"type":"string"},"action":{"type":"string"},"reaction":{"type":"string"},"text":{"type":"string"},"room_id":{"type":"string"}},"required":["message_id","action"]}},
 {"name":"mark_read","description":"Explicitly mark a room read or unread","inputSchema":{"type":"object","properties":{"room":{"type":"string"},"read":{"type":"boolean"}},"required":["room"]}},
 {"name":"set_presence","description":"Set own presence status","inputSchema":{"type":"object","properties":{"status":{"type":"string","enum":["online","away","busy","offline"]},"status_text":{"type":"string"}},"required":["status"]}},
 {"name":"open_dm","description":"Open/create a DM with a user","inputSchema":{"type":"object","properties":{"username":{"type":"string"}},"required":["username"]}},
 {"name":"upload_file","description":"Upload a file (base64, 25MB cap) to a room","inputSchema":{"type":"object","properties":{"room":{"type":"string"},"filename":{"type":"string"},"mime":{"type":"string"},"data_base64":{"type":"string"},"text":{"type":"string"}},"required":["room","filename","data_base64"]}},
 {"name":"send_message","description":"Send a message as the user (send scope required)","inputSchema":{"type":"object","properties":{"room":{"type":"string"},"text":{"type":"string"},"idempotency_key":{"type":"string"}},"required":["room","text"]}},
 {"name":"get_catchup","description":"Catch-up inbox: overdue reminders, mentions, DMs, favorites, group mentions, unread (priority, oldest first). Fetching does not mark read","inputSchema":{"type":"object","properties":{"limit":{"type":"integer","minimum":1,"maximum":500}}}},
 {"name":"list_reminders","description":"List local message reminders, oldest first","inputSchema":{"type":"object","properties":{}}},
 {"name":"create_reminder","description":"Remind about a message later (send scope). preset 20m|1h|3h|tomorrow9|monday9 or due unix seconds","inputSchema":{"type":"object","properties":{"room":{"type":"string"},"message_id":{"type":"string"},"preset":{"type":"string","enum":["20m","1h","3h","tomorrow9","monday9"]},"due":{"type":"integer"},"author":{"type":"string"},"text":{"type":"string"}},"required":["room","message_id"]}},
 {"name":"delete_reminder","description":"Delete a reminder by id (send scope)","inputSchema":{"type":"object","properties":{"id":{"type":"string"}},"required":["id"]}}
])}
fn pct_enc(s:&str)->String{ s.bytes().map(|b| match b { b'A'..=b'Z'|b'a'..=b'z'|b'0'..=b'9'|b'-'|b'_'|b'.'|b'~' => (b as char).to_string(), _=>format!("%{b:02X}") }).collect() }
fn mcp_http(method:&str, path:&str, body:Option<Value>) -> Result<Value,String> {
    let token = std::env::var("ZOCKET_API_TOKEN").map_err(|_| "ZOCKET_API_TOKEN is not set".to_string())?;
    let port: u16 = std::env::var("ZOCKET_API_PORT").ok().and_then(|v|v.parse().ok()).unwrap_or(PORT);
    let mut stream = TcpStream::connect(("127.0.0.1",port)).map_err(|e| format!("cannot reach Zocket.Chat API on 127.0.0.1:{port} (app running? external API enabled?): {e}"))?;
    let payload = body.map(|b|b.to_string()).unwrap_or_default();
    write!(stream,"{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer {token}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",payload.len()).map_err(|e|e.to_string())?;
    let mut resp=String::new(); stream.read_to_string(&mut resp).map_err(|e|e.to_string())?;
    let (head,body)=resp.split_once("\r\n\r\n").ok_or("bad HTTP response")?;
    let code:u32=head.split_whitespace().nth(1).and_then(|v|v.parse().ok()).unwrap_or(0);
    let v:Value=serde_json::from_str(body).unwrap_or(json!({"raw":body}));
    if (200..300).contains(&code) { Ok(v) } else { Err(format!("HTTP {code}: {v}")) }
}
fn mcp_call(name:&str, a:&Value) -> Result<Value,String> {
    let s=|k:&str| a.get(k).and_then(|v|v.as_str()).unwrap_or("").to_string();
    match name {
        "list_rooms"=>{ let mut p=format!("/v1/rooms?limit={}&offset={}",a.get("limit").and_then(|v|v.as_i64()).unwrap_or(200),a.get("offset").and_then(|v|v.as_i64()).unwrap_or(0));
            if !s("query").is_empty(){p+=&format!("&query={}",pct_enc(&s("query")));}
            if !s("type").is_empty(){p+=&format!("&type={}",pct_enc(&s("type")));}
            mcp_http("GET",&p,None) }
        "list_people"=>mcp_http("GET",&format!("/v1/users?query={}&limit={}&offset={}",pct_enc(&s("query")),a.get("limit").and_then(|v|v.as_i64()).unwrap_or(50),a.get("offset").and_then(|v|v.as_i64()).unwrap_or(0)),None),
        "get_unread"=>{ let mut p=format!("/v1/unread?limit_per_room={}",a.get("limit_per_room").and_then(|v|v.as_i64()).unwrap_or(50));
            if !s("room").is_empty(){p+=&format!("&room={}",pct_enc(&s("room")));}
            if a.get("include_messages").and_then(|v|v.as_bool())==Some(false){p+="&include_messages=false";}
            mcp_http("GET",&p,None) }
        "get_history"=>mcp_http("GET",&format!("/v1/rooms/{}/messages?limit={}",pct_enc(&s("room")),a.get("limit").and_then(|v|v.as_i64()).unwrap_or(50)),None),
        "search_messages"=>{ let mut p=format!("/v1/search?q={}&limit={}",pct_enc(&s("q")),a.get("limit").and_then(|v|v.as_i64()).unwrap_or(50));
            if !s("room").is_empty(){p+=&format!("&room={}",pct_enc(&s("room")));} mcp_http("GET",&p,None) }
        "room_info"=>{let view=s("view");let path=if view.is_empty()||view=="info"{format!("/v1/rooms/{}",pct_enc(&s("room")))}else{format!("/v1/rooms/{}/{}?limit={}",pct_enc(&s("room")),view,a.get("limit").and_then(|v|v.as_i64()).unwrap_or(50))};mcp_http("GET",&path,None)}
        "message_action"=>mcp_http("POST",&format!("/v1/messages/{}/{}",pct_enc(&s("message_id")),s("action")),Some(json!({"reaction":s("reaction"),"text":s("text"),"room_id":s("room_id")}))),
        "mark_read"=>mcp_http("POST",&format!("/v1/rooms/{}/{}",pct_enc(&s("room")),if a.get("read").and_then(|v|v.as_bool())==Some(false){"unread"}else{"read"}),Some(json!({}))),
        "set_presence"=>mcp_http("POST","/v1/presence",Some(json!({"status":s("status"),"status_text":s("status_text")}))),
        "open_dm"=>mcp_http("POST","/v1/dm",Some(json!({"username":s("username")}))),
        "upload_file"=>mcp_http("POST",&format!("/v1/rooms/{}/upload",pct_enc(&s("room"))),Some(json!({"filename":s("filename"),"mime":s("mime"),"data_base64":s("data_base64"),"text":s("text")}))),
        "send_message"=>mcp_http("POST","/v1/messages",Some(json!({"room":s("room"),"text":s("text"),"idempotency_key":a.get("idempotency_key").cloned().unwrap_or(Value::Null)}))),
        "get_catchup"=>mcp_http("GET",&format!("/v1/catchup?limit={}",a.get("limit").and_then(|v|v.as_i64()).unwrap_or(100)),None),
        "list_reminders"=>mcp_http("GET","/v1/reminders",None),
        "create_reminder"=>mcp_http("POST","/v1/reminders",Some(json!({"room":s("room"),"message_id":s("message_id"),"preset":a.get("preset").cloned().unwrap_or(Value::Null),"due":a.get("due").cloned().unwrap_or(Value::Null),"author":s("author"),"text":s("text")}))),
        "delete_reminder"=>mcp_http("DELETE",&format!("/v1/reminders/{}",pct_enc(&s("id"))),None),
        _=>Err(format!("unknown tool {name}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn mcp_tools_include_unread() { let t=mcp_tools(); assert!(t.as_array().unwrap().iter().any(|x|x["name"]=="get_unread")); assert_eq!(pct_enc("#general"),"%23general"); }
    #[test] fn mcp_tools_include_catchup_and_reminders() { let t=mcp_tools(); for name in ["get_catchup","list_reminders","create_reminder","delete_reminder"] { assert!(t.as_array().unwrap().iter().any(|x|x["name"]==name), "{name}"); } }
    #[test] fn auth_ct_and_query() {
        assert!(ct_eq("abc", "abc")); assert!(!ct_eq("abc", "abd"));
        assert_eq!(query("q=%E3%81%82&room=%23general").get("room").unwrap(), "#general");
    }
}
