//! LINE-style announce (Zocket.Chat-only), carried by reactions so every
//! client sees the same state without a server change: registering adds
//! a 📢 (`:loudspeaker:`) reaction, ending someone else's announce adds
//! 🔕 (`:no_bell:`), and ending your own removes your 📢. The latest
//! 📢 message in the loaded history is the banner; a 🔕 on it
//! invalidates it (an older 📢 does not resurface). Hiding is local to
//! this PC, keyed by room + message, in `announce-hidden.json`.

use std::collections::HashSet;

use serde_json::{json, Value};
use zocket_protocol::ChatMessage;

pub const MEGA: &str = ":loudspeaker:";
pub const NO_BELL: &str = ":no_bell:";

/// Usernames who reacted with `emoji` on this message.
pub fn reactors(message: &ChatMessage, emoji: &str) -> Vec<String> {
    crate::strings(
        message
            .raw
            .get("reactions")
            .and_then(|reactions| reactions.get(emoji))
            .and_then(|value| value.get("usernames")),
    )
}

pub fn has_reaction(message: &ChatMessage, emoji: &str, username: &str) -> bool {
    reactors(message, emoji).iter().any(|user| user == username)
}

/// The current announce: the latest message carrying 📢, unless a 🔕
/// invalidates it or the user hid it on this PC. Messages are in
/// chronological order, so scanning from the end finds the latest.
pub fn current<'a>(
    messages: &'a [ChatMessage],
    room_id: &str,
    hidden: &HashSet<(String, String)>,
) -> Option<&'a ChatMessage> {
    let latest = messages
        .iter()
        .rev()
        .find(|message| !reactors(message, MEGA).is_empty())?;
    if !reactors(latest, NO_BELL).is_empty() {
        return None;
    }
    if hidden.contains(&(room_id.to_string(), latest.id.clone())) {
        return None;
    }
    Some(latest)
}

/// What registering / ending should toggle. `chat.react` toggles, so an
/// action is only sent when it changes the state the right way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Toggle {
    AddMega,
    RemoveMega,
    AddNoBell,
    RemoveNoBell,
}

/// Registering: add my 📢 if absent (never toggle it off), and clear my
/// own 🔕 so a re-register revives an announce I ended.
pub fn register_toggles(message: &ChatMessage, me: &str) -> Vec<Toggle> {
    let mut out = Vec::new();
    if !has_reaction(message, MEGA, me) {
        out.push(Toggle::AddMega);
    }
    if has_reaction(message, NO_BELL, me) {
        out.push(Toggle::RemoveNoBell);
    }
    out
}

/// Ending: my own 📢 comes off; someone else's gets my 🔕 override.
pub fn end_toggles(message: &ChatMessage, me: &str) -> Vec<Toggle> {
    if has_reaction(message, MEGA, me) {
        vec![Toggle::RemoveMega]
    } else if !has_reaction(message, NO_BELL, me) {
        vec![Toggle::AddNoBell]
    } else {
        Vec::new()
    }
}

pub fn toggle_emoji(toggle: Toggle) -> &'static str {
    match toggle {
        Toggle::AddMega | Toggle::RemoveMega => MEGA,
        Toggle::AddNoBell | Toggle::RemoveNoBell => NO_BELL,
    }
}

pub fn load_hidden() -> HashSet<(String, String)> {
    let path = crate::hosts::config_dir().join("announce-hidden.json");
    let Ok(text) = std::fs::read_to_string(path) else {
        return HashSet::new();
    };
    parse_hidden(&text)
}

pub fn parse_hidden(text: &str) -> HashSet<(String, String)> {
    let Ok(value) = serde_json::from_str::<Value>(text) else {
        return HashSet::new();
    };
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| {
            Some((
                item.get("roomId")?.as_str()?.to_string(),
                item.get("messageId")?.as_str()?.to_string(),
            ))
        })
        .collect()
}

pub fn save_hidden(hidden: &HashSet<(String, String)>) {
    let dir = crate::hosts::config_dir();
    let _ = std::fs::create_dir_all(&dir);
    let mut rows: Vec<_> = hidden.iter().collect();
    rows.sort();
    let value: Vec<Value> = rows
        .into_iter()
        .map(|(room, message)| json!({"roomId": room, "messageId": message}))
        .collect();
    let _ = std::fs::write(
        dir.join("announce-hidden.json"),
        Value::Array(value).to_string(),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(id: &str, reactions: Value) -> ChatMessage {
        ChatMessage {
            id: id.into(),
            room_id: "room".into(),
            text: format!("text {id}"),
            username: "alice".into(),
            name: "Alice".into(),
            ts: String::new(),
            kind: String::new(),
            raw: json!({"reactions": reactions}),
        }
    }

    fn mega(users: &[&str]) -> Value {
        json!({":loudspeaker:": {"usernames": users}})
    }

    #[test]
    fn latest_mega_wins_and_no_bell_invalidates() {
        let hidden = HashSet::new();
        let messages = vec![
            message("old", mega(&["alice"])),
            message("plain", json!({})),
            message("new", mega(&["bob"])),
        ];
        assert_eq!(current(&messages, "room", &hidden).unwrap().id, "new");
        // 🔕 on the latest invalidates it; the older 📢 stays buried.
        let ended = vec![
            message("old", mega(&["alice"])),
            message(
                "new",
                json!({":loudspeaker:": {"usernames": ["bob"]},
                       ":no_bell:": {"usernames": ["alice"]}}),
            ),
        ];
        assert!(current(&ended, "room", &hidden).is_none());
        assert!(current(&messages[..2], "room", &hidden).is_some());
    }

    #[test]
    fn hidden_is_keyed_by_room_and_message() {
        let messages = vec![message("new", mega(&["bob"]))];
        let mut hidden = HashSet::new();
        hidden.insert(("room".to_string(), "new".to_string()));
        assert!(current(&messages, "room", &hidden).is_none());
        assert!(current(&messages, "other", &hidden).is_some());
        let round = parse_hidden(
            &json!([{"roomId": "room", "messageId": "new"}]).to_string(),
        );
        assert_eq!(round, hidden);
    }

    #[test]
    fn register_and_end_toggles() {
        let mine = message("m", mega(&["me"]));
        assert!(register_toggles(&mine, "me").is_empty());
        assert_eq!(end_toggles(&mine, "me"), vec![Toggle::RemoveMega]);
        let theirs = message("t", mega(&["bob"]));
        assert_eq!(register_toggles(&theirs, "me"), vec![Toggle::AddMega]);
        assert_eq!(end_toggles(&theirs, "me"), vec![Toggle::AddNoBell]);
        // I ended it with 🔕; re-registering clears my 🔕 and adds 📢.
        let ended = message(
            "e",
            json!({":loudspeaker:": {"usernames": ["bob"]},
                   ":no_bell:": {"usernames": ["me"]}}),
        );
        assert_eq!(
            register_toggles(&ended, "me"),
            vec![Toggle::AddMega, Toggle::RemoveNoBell]
        );
        assert!(end_toggles(&ended, "me").is_empty());
    }
}
