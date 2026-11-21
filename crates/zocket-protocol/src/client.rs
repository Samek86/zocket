use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use tokio_tungstenite::{connect_async, tungstenite::Message};

use crate::ddp::{is_ping, message_from_value, parse_frame, LiveEvent};
use crate::{Auth, ChatMessage, Error, Member, Room, Session};

enum Command {
    Watch(String),
    Method {
        id: String,
        method: String,
        params: Value,
    },
    Stop,
}

pub struct Rc0743Session {
    http: reqwest::blocking::Client,
    auth: Auth,
    commands: Sender<Command>,
    events: Receiver<LiveEvent>,
}

impl Rc0743Session {
    pub fn login(server: &str, username: &str, password: &str) -> Result<Self, Error> {
        let server = server.trim().trim_end_matches('/').to_string();
        if !server.starts_with("http://") && !server.starts_with("https://") {
            return Err(Error::Message(
                "Server URL must start with http:// or https://".into(),
            ));
        }
        let http = reqwest::blocking::Client::builder()
            .timeout(Duration::from_secs(20))
            .build()
            .map_err(|err| Error::Message(err.to_string()))?;
        let body = http
            .post(format!("{server}/api/v1/login"))
            .json(&json!({ "username": username, "password": password }))
            .send()
            .map_err(|err| Error::Message(err.to_string()))?
            .error_for_status()
            .map_err(|err| Error::Message(login_error(err)))?
            .json::<Value>()
            .map_err(|err| Error::Message(err.to_string()))?;
        if body.get("status").and_then(|v| v.as_str()) != Some("success") {
            return Err(Error::Message(body.to_string()));
        }
        let data = body.get("data").cloned().unwrap_or(Value::Null);
        let me = data.get("me").cloned().unwrap_or(Value::Null);
        let auth = Auth {
            server: server.clone(),
            user_id: data
                .get("userId")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            token: data
                .get("authToken")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            username: me
                .get("username")
                .and_then(|v| v.as_str())
                .unwrap_or(username)
                .to_string(),
            name: me
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or(username)
                .to_string(),
        };
        if auth.token.is_empty() || auth.user_id.is_empty() {
            return Err(Error::Message("login response had no resume token".into()));
        }
        let (commands_tx, commands_rx) = mpsc::channel();
        let (events_tx, events_rx) = mpsc::channel();
        let ddp_auth = auth.clone();
        std::thread::Builder::new()
            .name("zocket-ddp".into())
            .spawn(move || ddp_thread(ddp_auth, commands_rx, events_tx))
            .map_err(|err| Error::Message(err.to_string()))?;
        Ok(Self {
            http,
            auth,
            commands: commands_tx,
            events: events_rx,
        })
    }

    fn get(&self, path: &str) -> Result<Value, Error> {
        self.http
            .get(format!("{}{path}", self.auth.server))
            .header("X-Auth-Token", &self.auth.token)
            .header("X-User-Id", &self.auth.user_id)
            .send()
            .map_err(|err| Error::Message(err.to_string()))?
            .error_for_status()
            .map_err(|err| Error::Message(err.to_string()))?
            .json::<Value>()
            .map_err(|err| Error::Message(err.to_string()))
    }

    fn post(&self, path: &str, body: Value) -> Result<Value, Error> {
        self.http
            .post(format!("{}{path}", self.auth.server))
            .header("X-Auth-Token", &self.auth.token)
            .header("X-User-Id", &self.auth.user_id)
            .json(&body)
            .send()
            .map_err(|err| Error::Message(err.to_string()))?
            .error_for_status()
            .map_err(|err| Error::Message(err.to_string()))?
            .json::<Value>()
            .map_err(|err| Error::Message(err.to_string()))
    }

    fn prefix(kind: &str) -> &'static str {
        match kind {
            "p" => "groups",
            "d" => "im",
            _ => "channels",
        }
    }
}

impl Session for Rc0743Session {
    fn auth(&self) -> &Auth {
        &self.auth
    }

    fn rooms(&self) -> Result<Vec<Room>, Error> {
        let subs = self.get("/api/v1/subscriptions.get")?;
        let rooms = self.get("/api/v1/rooms.get")?;
        let mut by_id = std::collections::HashMap::<String, Value>::new();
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
            let id = sub
                .get("rid")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            if id.is_empty() {
                continue;
            }
            let room = by_id.get(&id);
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
                topic: room
                    .and_then(|room| room.get("topic"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                unread: sub.get("unread").and_then(|v| v.as_i64()).unwrap_or(0) as i32,
                alert: sub.get("alert").and_then(|v| v.as_bool()).unwrap_or(false),
                favorite: sub.get("f").and_then(|v| v.as_bool()).unwrap_or(false),
                open: sub.get("open").and_then(|v| v.as_bool()).unwrap_or(true),
                last_message: room
                    .and_then(|room| room.get("lm"))
                    .map(|value| crate::ddp::message_from_value(&json!({"ts": value})).ts)
                    .unwrap_or_default(),
                users_count: room
                    .and_then(|room| room.get("usersCount"))
                    .and_then(|v| v.as_i64())
                    .unwrap_or(0) as i32,
            });
        }
        Ok(out)
    }

    fn history(&self, room: &Room) -> Result<Vec<ChatMessage>, Error> {
        let path = format!(
            "/api/v1/{}.history?roomId={}&count=80",
            Self::prefix(&room.kind),
            room.id
        );
        let body = self.get(&path)?;
        let mut messages: Vec<ChatMessage> = body
            .get("messages")
            .and_then(|v| v.as_array())
            .into_iter()
            .flatten()
            .map(message_from_value)
            .collect();
        messages.reverse();
        Ok(messages)
    }

    fn send(&self, room_id: &str, text: &str) -> Result<ChatMessage, Error> {
        let body = self.post(
            "/api/v1/chat.sendMessage",
            json!({ "message": { "rid": room_id, "msg": text } }),
        )?;
        Ok(message_from_value(
            body.get("message").unwrap_or(&Value::Null),
        ))
    }

    fn members(&self, room: &Room) -> Result<Vec<Member>, Error> {
        let path = format!(
            "/api/v1/{}.members?roomId={}",
            Self::prefix(&room.kind),
            room.id
        );
        let body = self.get(&path)?;
        Ok(body
            .get("members")
            .and_then(|v| v.as_array())
            .into_iter()
            .flatten()
            .map(|member| Member {
                username: member
                    .get("username")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                name: member
                    .get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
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
        let body = self.get(&path)?;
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
        if room.kind != "c" {
            return Ok(Vec::new());
        }
        let path = format!(
            "/api/v1/channels.getAllUserMentionsByChannel?roomId={}",
            room.id
        );
        let body = self.get(&path)?;
        Ok(body
            .get("mentions")
            .and_then(|v| v.as_array())
            .into_iter()
            .flatten()
            .map(message_from_value)
            .collect())
    }

    fn watch(&self, room_id: &str) {
        let _ = self.commands.send(Command::Watch(room_id.to_string()));
    }

    fn mark_read(&self, room_id: &str) {
        let _ = self.commands.send(Command::Method {
            id: format!("read-{room_id}"),
            method: "readMessages".into(),
            params: json!([room_id]),
        });
    }

    fn toggle_favorite(&self, room_id: &str, favorite: bool) {
        let _ = self.commands.send(Command::Method {
            id: format!("fav-{room_id}"),
            method: "toggleFavorite".into(),
            params: json!([room_id, favorite]),
        });
    }

    fn poll(&self) -> Vec<LiveEvent> {
        let mut events = Vec::new();
        while let Ok(event) = self.events.try_recv() {
            events.push(event);
        }
        events
    }

    fn logout(&self) -> Result<(), Error> {
        let _ = self.commands.send(Command::Stop);
        let _ = self.post("/api/v1/logout", json!({}));
        Ok(())
    }
}

fn login_error(err: reqwest::Error) -> String {
    err.to_string()
}

fn ddp_thread(auth: Auth, commands: Receiver<Command>, events: Sender<LiveEvent>) {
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
    let result = runtime.block_on(ddp_loop(auth, commands, events.clone()));
    if let Err(err) = result {
        let _ = events.send(LiveEvent::Disconnected(err));
    }
}

async fn ddp_loop(
    auth: Auth,
    commands: Receiver<Command>,
    events: Sender<LiveEvent>,
) -> Result<(), String> {
    let url = ws_url(&auth.server)?;
    let (mut socket, _) = connect_async(url).await.map_err(|err| err.to_string())?;
    socket
        .send(Message::Text(
            r#"{"msg":"connect","version":"1","support":["1","pre2","pre1"]}"#.into(),
        ))
        .await
        .map_err(|err| err.to_string())?;
    wait_connected(&mut socket).await?;
    let login = json!({
        "msg": "method",
        "method": "login",
        "id": "login",
        "params": [{ "resume": auth.token }]
    });
    socket
        .send(Message::Text(login.to_string()))
        .await
        .map_err(|err| err.to_string())?;
    let user = auth.user_id;
    for (id, event) in [
        ("sub-user", format!("{user}/subscriptions-changed")),
        ("room-user", format!("{user}/rooms-changed")),
    ] {
        let sub = json!({"msg":"sub","id":id,"name":"stream-notify-user","params":[event, false]});
        socket
            .send(Message::Text(sub.to_string()))
            .await
            .map_err(|err| err.to_string())?;
    }
    let mut room_sub: Option<String> = None;
    let mut next_id = 0u32;
    loop {
        while let Ok(command) = commands.try_recv() {
            match command {
                Command::Stop => return Ok(()),
                Command::Watch(room_id) => {
                    if let Some(id) = room_sub.take() {
                        let unsub = json!({"msg":"unsub","id":id});
                        socket
                            .send(Message::Text(unsub.to_string()))
                            .await
                            .map_err(|err| err.to_string())?;
                    }
                    next_id += 1;
                    let id = format!("room-{next_id}");
                    let sub = json!({
                        "msg": "sub",
                        "id": id,
                        "name": "stream-room-messages",
                        "params": [room_id, false]
                    });
                    socket
                        .send(Message::Text(sub.to_string()))
                        .await
                        .map_err(|err| err.to_string())?;
                    room_sub = Some(id);
                }
                Command::Method { id, method, params } => {
                    let call = json!({"msg":"method","id":id,"method":method,"params":params});
                    socket
                        .send(Message::Text(call.to_string()))
                        .await
                        .map_err(|err| err.to_string())?;
                }
            }
        }
        let next = tokio::time::timeout(Duration::from_millis(200), socket.next()).await;
        let message = match next {
            Err(_) => continue,
            Ok(None) => return Err("ddp closed".into()),
            Ok(Some(Err(err))) => return Err(err.to_string()),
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
                    socket
                        .send(Message::Text(r#"{"msg":"pong"}"#.into()))
                        .await
                        .map_err(|err| err.to_string())?;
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

async fn wait_connected(
    socket: &mut tokio_tungstenite::WebSocketStream<
        tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
    >,
) -> Result<(), String> {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(8);
    while tokio::time::Instant::now() < deadline {
        let message = tokio::time::timeout(Duration::from_secs(8), socket.next())
            .await
            .map_err(|_| "ddp connect timed out".to_string())?
            .ok_or_else(|| "ddp closed".to_string())?
            .map_err(|err| err.to_string())?;
        if let Message::Text(text) = message {
            if text.contains("\"connected\"") {
                return Ok(());
            }
        }
    }
    Err("ddp connect timed out".into())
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
    use super::ws_url;
    use crate::{connect, Session};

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
    fn live_login_history_and_send() {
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
        assert!(history
            .iter()
            .any(|message| message.text.contains("zocket dev seed")));
        let marker = format!("zocket-live-{}", std::process::id());
        let sent = session.send(&general.id, &marker).expect("send");
        assert_eq!(sent.text, marker);
        let members = session.members(general).expect("members");
        assert!(members.iter().any(|member| member.username == "admin"));
        session.watch(&general.id);
        session.mark_read(&general.id);
        std::thread::sleep(std::time::Duration::from_millis(400));
        let _ = session.poll();
    }
}
