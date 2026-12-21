//! Sealed on-disk cache of recent room history for instant first paint.
//! Stored via secret::seal (DPAPI on Windows), capped, reconciled by network.
use serde_json::{json, Value};
use std::collections::BTreeMap;
use zocket_protocol::ChatMessage;
const MAX_ROOMS: usize = 20;
const MAX_MSGS: usize = 50;
fn path() -> std::path::PathBuf { crate::hosts::config_dir().join("room-cache.json") }
fn load_all() -> BTreeMap<String, Vec<Value>> {
    let Ok(text) = std::fs::read_to_string(path()) else { return BTreeMap::new() };
    let Ok(v) = serde_json::from_str::<Value>(&text) else { return BTreeMap::new() };
    let (Some(kind), Some(blob)) = (v.get("kind").and_then(Value::as_str), v.get("blob").and_then(Value::as_str)) else { return BTreeMap::new() };
    let Some(plain) = crate::secret::open(kind, blob) else { return BTreeMap::new() };
    serde_json::from_str(&plain).unwrap_or_default()
}
pub fn load(room_id: &str) -> Vec<ChatMessage> {
    load_all().get(room_id).map(|rows| rows.iter().map(zocket_protocol::message_from_value).collect()).unwrap_or_default()
}
pub fn save(room_id: &str, messages: &[ChatMessage]) {
    if room_id.is_empty() || messages.is_empty() { return; }
    let mut all = load_all();
    let rows: Vec<Value> = messages.iter().rev().take(MAX_MSGS).rev().map(|m| m.raw.clone()).collect();
    all.insert(room_id.to_string(), rows);
    while all.len() > MAX_ROOMS { if let Some(k) = all.keys().next().cloned() { all.remove(&k); } else { break; } }
    let Ok(plain) = serde_json::to_string(&all) else { return };
    let Some(sealed) = crate::secret::seal(&plain) else { return };
    let dir = crate::hosts::config_dir(); let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::write(path(), json!({"kind":sealed.kind,"blob":sealed.blob}).to_string());
}
#[cfg(test)] mod tests { #[test] fn caps() { assert_eq!(super::MAX_MSGS,50); } }
