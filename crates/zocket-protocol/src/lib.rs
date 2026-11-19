//! Rocket.Chat 0.74.3 client. The web UI talks DDP. This crate uses the REST
//! wrappers for login, the room list, history, and send, and a DDP websocket
//! for `stream-room-messages` and `stream-notify-user`.

mod client;
mod ddp;
mod group;

pub use client::Rc0743Session;
pub use ddp::{parse_frame, LiveEvent};
pub use group::{header_actions, sidebar, HeaderAction, SideEntry};

use std::fmt;

/// One open session. The UI depends on this trait, not on REST or DDP details.
pub trait Session: Send {
    fn auth(&self) -> &Auth;
    fn rooms(&self) -> Result<Vec<Room>, Error>;
    fn history(&self, room: &Room) -> Result<Vec<ChatMessage>, Error>;
    fn send(&self, room_id: &str, text: &str) -> Result<ChatMessage, Error>;
    fn members(&self, room: &Room) -> Result<Vec<Member>, Error>;
    fn files(&self, room: &Room) -> Result<Vec<String>, Error>;
    fn mentions(&self, room: &Room) -> Result<Vec<ChatMessage>, Error>;
    fn watch(&self, room_id: &str);
    fn mark_read(&self, room_id: &str);
    fn toggle_favorite(&self, room_id: &str, favorite: bool);
    fn poll(&self) -> Vec<LiveEvent>;
    fn logout(&self) -> Result<(), Error>;
}

#[derive(Debug, Clone)]
pub struct Auth {
    pub server: String,
    pub user_id: String,
    pub token: String,
    pub username: String,
    pub name: String,
}

#[derive(Debug, Clone)]
pub struct Room {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub topic: String,
    pub unread: i32,
    pub alert: bool,
    pub favorite: bool,
    pub open: bool,
    pub last_message: String,
    pub users_count: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatMessage {
    pub id: String,
    pub room_id: String,
    pub text: String,
    pub username: String,
    pub name: String,
    pub ts: String,
    /// Meteor message type (`uj`, `ul`, …). Empty for a normal message.
    pub kind: String,
}

impl ChatMessage {
    pub fn system(&self) -> bool {
        !self.kind.is_empty()
    }
}

#[derive(Debug, Clone)]
pub struct Member {
    pub username: String,
    pub name: String,
    pub status: String,
}

#[derive(Debug)]
pub enum Error {
    Message(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Message(text) => f.write_str(text),
        }
    }
}

impl std::error::Error for Error {}

pub fn connect(server: &str, username: &str, password: &str) -> Result<Rc0743Session, Error> {
    Rc0743Session::login(server, username, password)
}

pub fn display_time(ts: &str) -> String {
    // "2026-11-19T03:21:05.123Z" -> "03:21"
    if ts.len() >= 16 && ts.as_bytes().get(10) == Some(&b'T') {
        ts[11..16].to_string()
    } else {
        ts.to_string()
    }
}

pub fn display_date(ts: &str) -> String {
    if ts.len() >= 10 {
        ts[..10].to_string()
    } else {
        ts.to_string()
    }
}
