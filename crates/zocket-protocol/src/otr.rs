//! Off-the-record messages, as `packages/rocketchat-otr` at tag 0.74.3.
//!
//! The two clients exchange P-256 public keys on `stream-notify-user`
//! `<peerId>/otr` (`Notifications.notifyUser`). Each derives 256 bits with
//! ECDH, hashes them with SHA-256 and keeps the first 16 bytes as an AES-GCM
//! key. A message is EJSON (`{$date}` for `ts`) encrypted with a 12-byte IV
//! prepended, then wrapped as Meteor EJSON binary (`{$binary}` base64). The
//! server stores that string with `t: "otr"` and never the plaintext.
//! `deleteOldOTRMessages` and `updateOTRAck` are the only OTR methods.
//!
//! The peer public key is whatever the server relays. Nothing here checks a
//! fingerprint, so a malicious or compromised server can substitute its own
//! key and read the conversation. OTR protects stored messages from passive
//! reading. It does not protect against the server itself. [`OTR_TRUST_NOTE`]
//! is that limitation in the words shown on the OTR panel.

use std::collections::HashMap;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes128Gcm, Nonce};
use base64::Engine;
use p256::elliptic_curve::sec1::ToEncodedPoint;
use p256::PublicKey;
use rand::rngs::OsRng;
use rand::RngCore;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::Error;

const ID_CHARS: &[u8] = b"23456789ABCDEFGHJKLMNPQRSTWXYZabcdefghijkmnopqrstuvwxyz";
const HANDSHAKE_WAIT: Duration = Duration::from_secs(10);

/// Disclosure for the OTR panel. Duplicated as plain text in `OtrPanel`
/// (`app.slint`): the panel looks strings up with `T.tr`, a missing key is
/// shown as the key itself, and the 0.74.3 catalogs have no string for this.
pub const OTR_TRUST_NOTE: &str = "Session keys are exchanged through the server without fingerprint verification, so a malicious or compromised server could intercept them. OTR here protects against passive reading of stored messages, not against the server itself.";

/// One `stream-notify-user` `<uid>/otr` argument list: kind, then the payload.
#[derive(Debug, Clone, PartialEq)]
pub struct OtrEvent {
    pub kind: String,
    pub room_id: String,
    pub user_id: String,
    pub public_key: String,
    pub refresh: bool,
}

/// What the room should do after a local action or an incoming event.
#[derive(Debug, Clone, PartialEq)]
pub enum OtrEffect {
    /// `Meteor.call('stream-notify-user', peer + '/otr', kind, data)`.
    Notify {
        peer_id: String,
        kind: String,
        data: Value,
    },
    /// DDP `deleteOldOTRMessages(roomId)`.
    DeleteOld { room_id: String },
    /// DDP `updateOTRAck(_id, ack)`.
    UpdateAck { message_id: String, ack: String },
    /// The other user asked to start. Confirm with [`OtrRoom::accept`].
    Prompt,
    /// The 10s handshake timer closed the prompt. No `deny` is sent.
    ClosePrompt,
    /// `Username_denied_the_OTR_session` or `Username_ended_the_OTR_session`.
    Alert { key: &'static str },
    /// Sweet-alert title `Timeout` (the key is missing in 0.74.3, so the word).
    TimedOut,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Idle,
    Establishing,
    Established,
}

struct Revealed {
    text: String,
    mark: &'static str,
}

/// One direct room's keys. The private key never leaves this process.
pub struct OtrRoom {
    user_id: String,
    room_id: String,
    peer_id: String,
    phase: Phase,
    secret: Option<p256::SecretKey>,
    public_key: Option<String>,
    session_key: Option<[u8; 16]>,
    pending_key: Option<String>,
    started: Option<Instant>,
    revealed: HashMap<String, Revealed>,
}

impl OtrRoom {
    pub fn new(user_id: impl Into<String>, room_id: impl Into<String>) -> Self {
        let user_id = user_id.into();
        let room_id = room_id.into();
        let peer_id = peer_from_room(&room_id, &user_id);
        Self {
            user_id,
            room_id,
            peer_id,
            phase: Phase::Idle,
            secret: None,
            public_key: None,
            session_key: None,
            pending_key: None,
            started: None,
            revealed: HashMap::new(),
        }
    }

    pub fn peer_id(&self) -> &str {
        &self.peer_id
    }

    pub fn established(&self) -> bool {
        self.phase == Phase::Established
    }

    pub fn establishing(&self) -> bool {
        self.phase == Phase::Establishing
    }

    /// `button.start` / `button.refresh`: new keys, then `handshake`.
    pub fn handshake(&mut self, refresh: bool) -> Result<Vec<OtrEffect>, Error> {
        if refresh {
            self.clear_keys();
        }
        self.phase = Phase::Establishing;
        self.started = Some(Instant::now());
        let public_key = self.generate_keys()?;
        Ok(vec![
            OtrEffect::DeleteOld {
                room_id: self.room_id.clone(),
            },
            self.notify(
                "handshake",
                json!({
                    "roomId": self.room_id,
                    "userId": self.user_id,
                    "publicKey": public_key,
                    "refresh": refresh,
                }),
            ),
        ])
    }

    pub fn accept(&mut self) -> Result<Vec<OtrEffect>, Error> {
        let Some(peer_key) = self.pending_key.clone() else {
            return Ok(Vec::new());
        };
        self.phase = Phase::Establishing;
        self.started = None;
        let public_key = self.generate_keys()?;
        self.derive(&peer_key)?;
        self.pending_key = None;
        self.phase = Phase::Established;
        self.started = None;
        Ok(vec![
            OtrEffect::DeleteOld {
                room_id: self.room_id.clone(),
            },
            self.notify(
                "acknowledge",
                json!({
                    "roomId": self.room_id,
                    "userId": self.user_id,
                    "publicKey": public_key,
                }),
            ),
        ])
    }

    pub fn decline(&mut self) -> Vec<OtrEffect> {
        let mut effects = self.reset_keys();
        effects.push(self.notify(
            "deny",
            json!({"roomId": self.room_id, "userId": self.user_id}),
        ));
        effects
    }

    pub fn end(&mut self) -> Vec<OtrEffect> {
        if self.phase != Phase::Established {
            return Vec::new();
        }
        let mut effects = self.reset_keys();
        effects.push(self.notify(
            "end",
            json!({"roomId": self.room_id, "userId": self.user_id}),
        ));
        effects
    }

    /// Initiator flex-tab timer, and the responder's unanswered prompt.
    pub fn timed_out(&self, now: Instant) -> bool {
        self.started
            .is_some_and(|start| now.duration_since(start) >= HANDSHAKE_WAIT)
    }

    pub fn timeout(&mut self) -> Vec<OtrEffect> {
        let had_prompt = self.pending_key.is_some() && self.phase != Phase::Established;
        let establishing = self.phase == Phase::Establishing;
        if !had_prompt && !establishing {
            return Vec::new();
        }
        if establishing {
            self.phase = Phase::Idle;
        }
        self.started = None;
        self.pending_key = None;
        let mut effects = vec![OtrEffect::ClosePrompt];
        if establishing {
            effects.push(OtrEffect::TimedOut);
        }
        effects
    }

    pub fn on_event(&mut self, event: &OtrEvent) -> Result<Vec<OtrEffect>, Error> {
        if event.user_id == self.user_id || event.room_id != self.room_id {
            return Ok(Vec::new());
        }
        match event.kind.as_str() {
            "handshake" => {
                if event.refresh && self.phase == Phase::Established {
                    let mut effects = self.reset_keys();
                    self.pending_key = Some(event.public_key.clone());
                    effects.extend(self.accept()?);
                    return Ok(effects);
                }
                if self.phase == Phase::Established {
                    let _ = self.reset_keys();
                }
                self.pending_key = Some(event.public_key.clone());
                self.started = Some(Instant::now());
                Ok(vec![OtrEffect::Prompt])
            }
            "acknowledge" => {
                self.derive(&event.public_key)?;
                self.phase = Phase::Established;
                self.started = None;
                self.pending_key = None;
                Ok(Vec::new())
            }
            "deny" => {
                if self.phase != Phase::Establishing {
                    return Ok(Vec::new());
                }
                let mut effects = self.reset_keys();
                effects.push(OtrEffect::Alert {
                    key: "Username_denied_the_OTR_session",
                });
                Ok(effects)
            }
            "end" => {
                if self.phase != Phase::Established {
                    return Ok(Vec::new());
                }
                let mut effects = self.reset_keys();
                effects.push(OtrEffect::Alert {
                    key: "Username_ended_the_OTR_session",
                });
                Ok(effects)
            }
            _ => Ok(Vec::new()),
        }
    }

    /// `onClientBeforeSendMessage`: `t` becomes `otr` and `msg` is the ciphertext.
    pub fn seal(&self, text: &str) -> Result<(String, String), Error> {
        let key = self
            .session_key
            .ok_or_else(|| Error::Message("OTR is not established".into()))?;
        let id = random_id(17);
        let ack = random_id(24);
        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        let plain = serde_json::json!({
            "_id": id,
            "text": text,
            "userId": self.user_id,
            "ack": ack,
            "ts": {"$date": ts},
        });
        let cipher = encrypt(&key, &plain.to_string())?;
        Ok((id, cipher))
    }

    /// Plaintext already opened for `message_id`, if the session could read it.
    pub fn plain(&self, message_id: &str) -> Option<(&str, &'static str)> {
        self.revealed
            .get(message_id)
            .map(|row| (row.text.as_str(), row.mark))
    }

    /// `onClientMessageReceived`. The returned cipher is sent once via `updateOTRAck`.
    pub fn reveal(
        &mut self,
        message_id: &str,
        kind: &str,
        ciphertext: &str,
        otr_ack: Option<&str>,
    ) -> Option<String> {
        if kind != "otr" && kind != "otr-ack" {
            return None;
        }
        if self.phase != Phase::Established {
            return None;
        }
        if let Some(existing) = self.revealed.get(message_id) {
            let acked = existing.mark == "ack";
            let incoming = otr_ack.is_some_and(|value| !value.is_empty());
            if acked || !incoming {
                return None;
            }
        }
        let data = decrypt(self.session_key.as_ref()?, ciphertext).ok()?;
        let text = data.get("text").and_then(|v| v.as_str()).unwrap_or("");
        let ack = data.get("ack").and_then(|v| v.as_str()).unwrap_or("");
        let user_id = data.get("userId").and_then(|v| v.as_str()).unwrap_or("");
        let mut mark = if kind == "otr-ack" { "ack" } else { "otr" };
        let mut reply = None;
        if let Some(otr_ack) = otr_ack.filter(|value| !value.is_empty()) {
            if let Ok(ack_data) = decrypt(self.session_key.as_ref()?, otr_ack) {
                if ack_data.get("text").and_then(|v| v.as_str()) == Some(ack) {
                    mark = "ack";
                }
            }
        } else if user_id != self.user_id {
            if let Ok(cipher) = encrypt_text(self.session_key.as_ref()?, ack) {
                reply = Some(cipher);
            }
        }
        let id = data
            .get("_id")
            .and_then(|v| v.as_str())
            .unwrap_or(message_id);
        self.revealed.insert(
            message_id.to_string(),
            Revealed {
                text: text.to_string(),
                mark,
            },
        );
        if id != message_id {
            self.revealed.insert(
                id.to_string(),
                Revealed {
                    text: text.to_string(),
                    mark,
                },
            );
        }
        reply
    }

    fn reset_keys(&mut self) -> Vec<OtrEffect> {
        self.clear_keys();
        self.phase = Phase::Idle;
        self.started = None;
        self.pending_key = None;
        vec![OtrEffect::DeleteOld {
            room_id: self.room_id.clone(),
        }]
    }

    fn clear_keys(&mut self) {
        self.secret = None;
        self.public_key = None;
        self.session_key = None;
        self.revealed.clear();
    }

    fn generate_keys(&mut self) -> Result<String, Error> {
        let secret = p256::SecretKey::random(&mut OsRng);
        let exported = export_public(&secret.public_key());
        self.secret = Some(secret);
        self.public_key = Some(exported.clone());
        self.session_key = None;
        self.revealed.clear();
        Ok(exported)
    }

    fn derive(&mut self, peer_jwk: &str) -> Result<(), Error> {
        let secret = self
            .secret
            .as_ref()
            .ok_or_else(|| Error::Message("OTR key was not generated".into()))?;
        self.session_key = Some(derive_session(secret, peer_jwk)?);
        Ok(())
    }

    fn notify(&self, kind: &str, data: Value) -> OtrEffect {
        OtrEffect::Notify {
            peer_id: self.peer_id.clone(),
            kind: kind.to_string(),
            data,
        }
    }
}

/// `roomId.replace(userId, '')` — a direct room id is the two user ids joined.
pub fn peer_from_room(room_id: &str, user_id: &str) -> String {
    match room_id.find(user_id) {
        Some(at) if !user_id.is_empty() => {
            let mut out = String::with_capacity(room_id.len().saturating_sub(user_id.len()));
            out.push_str(&room_id[..at]);
            out.push_str(&room_id[at + user_id.len()..]);
            out
        }
        _ => String::new(),
    }
}

/// `Meteor.user().status !== 'offline'` and the same check for the peer.
pub fn both_online(mine: &str, peer: Option<&str>) -> bool {
    mine != "offline" && matches!(peer, Some(status) if status != "offline")
}

pub fn parse_otr_args(args: &[Value]) -> Option<OtrEvent> {
    let kind = args.first()?.as_str()?.to_string();
    let data = args.get(1)?;
    let room_id = data.get("roomId").and_then(|v| v.as_str()).unwrap_or("");
    let user_id = data.get("userId").and_then(|v| v.as_str()).unwrap_or("");
    if room_id.is_empty() || user_id.is_empty() {
        return None;
    }
    let public_key = match data.get("publicKey") {
        Some(Value::String(text)) => text.clone(),
        Some(other) if !other.is_null() => other.to_string(),
        _ => String::new(),
    };
    Some(OtrEvent {
        kind,
        room_id: room_id.to_string(),
        user_id: user_id.to_string(),
        public_key,
        refresh: data
            .get("refresh")
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
    })
}

/// Params for `stream-notify-user`: event name, then the OTR type and payload.
pub fn notify_params(peer_id: &str, kind: &str, data: &Value) -> Value {
    json!([format!("{peer_id}/otr"), kind, data])
}

fn random_id(len: usize) -> String {
    let mut bytes = vec![0u8; len];
    OsRng.fill_bytes(&mut bytes);
    bytes
        .into_iter()
        .map(|b| ID_CHARS[(b as usize) % ID_CHARS.len()] as char)
        .collect()
}

fn export_public(public: &PublicKey) -> String {
    let point = public.to_encoded_point(false);
    let (Some(x_bytes), Some(y_bytes)) = (point.x(), point.y()) else {
        return String::new();
    };
    let x = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(x_bytes);
    let y = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(y_bytes);
    serde_json::json!({
        "crv": "P-256",
        "ext": true,
        "key_ops": [],
        "kty": "EC",
        "x": x,
        "y": y,
    })
    .to_string()
}

fn import_public(jwk: &str) -> Result<PublicKey, Error> {
    let value: Value = serde_json::from_str(jwk)
        .map_err(|_| Error::Message("OTR public key is not JSON".into()))?;
    if value.get("kty").and_then(|v| v.as_str()) != Some("EC")
        || value.get("crv").and_then(|v| v.as_str()) != Some("P-256")
    {
        return Err(Error::Message("OTR public key is not P-256".into()));
    }
    let x = b64url(value.get("x").and_then(|v| v.as_str()).unwrap_or(""))?;
    let y = b64url(value.get("y").and_then(|v| v.as_str()).unwrap_or(""))?;
    if x.len() != 32 || y.len() != 32 {
        return Err(Error::Message(
            "OTR public key coordinates are short".into(),
        ));
    }
    let mut sec1 = Vec::with_capacity(65);
    sec1.push(0x04);
    sec1.extend_from_slice(&x);
    sec1.extend_from_slice(&y);
    PublicKey::from_sec1_bytes(&sec1)
        .map_err(|_| Error::Message("OTR public key was rejected".into()))
}

fn b64url(text: &str) -> Result<Vec<u8>, Error> {
    base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(text)
        .or_else(|_| base64::engine::general_purpose::URL_SAFE.decode(text))
        .map_err(|_| Error::Message("OTR public key is not base64url".into()))
}

fn derive_session(secret: &p256::SecretKey, peer_jwk: &str) -> Result<[u8; 16], Error> {
    let peer = import_public(peer_jwk)?;
    let shared = p256::ecdh::diffie_hellman(secret.to_nonzero_scalar(), peer.as_affine());
    let hashed = Sha256::digest(shared.raw_secret_bytes());
    let mut key = [0u8; 16];
    key.copy_from_slice(&hashed[..16]);
    Ok(key)
}

fn encrypt(key: &[u8; 16], text: &str) -> Result<String, Error> {
    let cipher = Aes128Gcm::new_from_slice(key)
        .map_err(|_| Error::Message("OTR session key was rejected".into()))?;
    let mut iv = [0u8; 12];
    OsRng.fill_bytes(&mut iv);
    let sealed = cipher
        .encrypt(Nonce::from_slice(&iv), text.as_bytes())
        .map_err(|_| Error::Message("Encryption error.".into()))?;
    let mut output = Vec::with_capacity(iv.len() + sealed.len());
    output.extend_from_slice(&iv);
    output.extend_from_slice(&sealed);
    Ok(ejson_binary(&output))
}

fn encrypt_text(key: &[u8; 16], text: &str) -> Result<String, Error> {
    let wrapped = serde_json::json!({
        "text": text,
        "ack": random_id(24),
    });
    encrypt(key, &wrapped.to_string())
}

fn decrypt(key: &[u8; 16], message: &str) -> Result<Value, Error> {
    let bytes = parse_ejson_binary(message)?;
    if bytes.len() < 12 + 16 {
        return Err(Error::Message("Encryption error.".into()));
    }
    let (iv, sealed) = bytes.split_at(12);
    let cipher = Aes128Gcm::new_from_slice(key)
        .map_err(|_| Error::Message("OTR session key was rejected".into()))?;
    let plain = cipher
        .decrypt(Nonce::from_slice(iv), sealed)
        .map_err(|_| Error::Message("Encryption error.".into()))?;
    let text = String::from_utf8(plain).map_err(|_| Error::Message("Encryption error.".into()))?;
    serde_json::from_str(&text).map_err(|_| Error::Message("Encryption error.".into()))
}

fn ejson_binary(bytes: &[u8]) -> String {
    let encoded = base64::engine::general_purpose::STANDARD.encode(bytes);
    format!(r#"{{"$binary":"{encoded}"}}"#)
}

fn parse_ejson_binary(text: &str) -> Result<Vec<u8>, Error> {
    let value: Value = serde_json::from_str(text)
        .map_err(|_| Error::Message("OTR payload is not EJSON".into()))?;
    let encoded = value
        .get("$binary")
        .and_then(|v| v.as_str())
        .ok_or_else(|| Error::Message("OTR payload is not EJSON binary".into()))?;
    base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .map_err(|_| Error::Message("OTR payload is not base64".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn room(user: &str, id: &str) -> OtrRoom {
        OtrRoom::new(user, id)
    }

    #[test]
    fn trust_note_names_the_server_and_the_missing_fingerprint_check() {
        let note = OTR_TRUST_NOTE.to_ascii_lowercase();
        assert!(note.contains("server"), "{OTR_TRUST_NOTE}");
        assert!(
            note.contains("fingerprint") || note.contains("verification"),
            "{OTR_TRUST_NOTE}"
        );
    }

    #[test]
    fn peer_id_drops_the_first_copy_of_our_user_id() {
        assert_eq!(peer_from_room("ALICEBOB", "ALICE"), "BOB");
        assert_eq!(peer_from_room("BOBALICE", "ALICE"), "BOB");
        assert_eq!(peer_from_room("general", "ALICE"), "");
    }

    #[test]
    fn online_requires_both_statuses_other_than_offline() {
        assert!(both_online("online", Some("away")));
        assert!(both_online("busy", Some("online")));
        assert!(!both_online("offline", Some("online")));
        assert!(!both_online("online", Some("offline")));
        assert!(!both_online("online", None));
    }

    #[test]
    fn notify_frame_matches_the_0743_streamer_call() {
        let data = json!({"roomId": "R", "userId": "ME", "publicKey": "{}", "refresh": false});
        assert_eq!(
            notify_params("PEER", "handshake", &data),
            json!(["PEER/otr", "handshake", {
                "roomId": "R",
                "userId": "ME",
                "publicKey": "{}",
                "refresh": false
            }])
        );
        let event = parse_otr_args(&[
            json!("handshake"),
            json!({"roomId": "R", "userId": "PEER", "publicKey": "{\"kty\":\"EC\"}", "refresh": true}),
        ])
        .unwrap();
        assert_eq!(event.kind, "handshake");
        assert!(event.refresh);
        assert!(event.public_key.contains("EC"));
    }

    #[test]
    fn handshake_encrypts_japanese_text_and_acks_it() {
        let mut alice = room("ALICE", "ALICEBOB");
        let mut bob = room("BOB", "ALICEBOB");
        let effects = alice.handshake(false).unwrap();
        let key = match &effects[1] {
            OtrEffect::Notify {
                kind,
                data,
                peer_id,
            } => {
                assert_eq!(peer_id, "BOB");
                assert_eq!(kind, "handshake");
                assert_eq!(data["refresh"], false);
                data["publicKey"].as_str().unwrap().to_string()
            }
            other => panic!("unexpected {other:?}"),
        };
        assert!(matches!(effects[0], OtrEffect::DeleteOld { .. }));
        let incoming = parse_otr_args(&[
            json!("handshake"),
            json!({"roomId": "ALICEBOB", "userId": "ALICE", "publicKey": key, "refresh": false}),
        ])
        .unwrap();
        let prompt = bob.on_event(&incoming).unwrap();
        assert_eq!(prompt, vec![OtrEffect::Prompt]);
        let accepted = bob.accept().unwrap();
        let bob_key = match &accepted[1] {
            OtrEffect::Notify { kind, data, .. } => {
                assert_eq!(kind, "acknowledge");
                data["publicKey"].as_str().unwrap().to_string()
            }
            other => panic!("unexpected {other:?}"),
        };
        let ack = parse_otr_args(&[
            json!("acknowledge"),
            json!({"roomId": "ALICEBOB", "userId": "BOB", "publicKey": bob_key}),
        ])
        .unwrap();
        assert!(alice.on_event(&ack).unwrap().is_empty());
        assert!(alice.established() && bob.established());

        let (id, cipher) = alice.seal("こんにちは").unwrap();
        assert!(cipher.contains("$binary"));
        let reply = bob.reveal(&id, "otr", &cipher, None).unwrap();
        assert_eq!(bob.plain(&id).unwrap().0, "こんにちは");
        assert_eq!(bob.plain(&id).unwrap().1, "otr");
        assert!(bob.reveal(&id, "otr", &cipher, None).is_none());

        assert_eq!(
            alice
                .reveal(&id, "otr", &cipher, Some(&reply))
                .unwrap_or_default(),
            ""
        );
        // Alice already cached the message on the second reveal's first call.
        // The ack was stored; the mark is ack when the ciphertext matches.
        assert_eq!(alice.plain(&id).unwrap().0, "こんにちは");
        assert_eq!(alice.plain(&id).unwrap().1, "ack");
    }

    #[test]
    fn a_denied_handshake_clears_the_initiator() {
        let mut alice = room("ALICE", "ALICEBOB");
        alice.handshake(false).unwrap();
        let deny = parse_otr_args(&[
            json!("deny"),
            json!({"roomId": "ALICEBOB", "userId": "BOB"}),
        ])
        .unwrap();
        let effects = alice.on_event(&deny).unwrap();
        assert!(effects.iter().any(|effect| matches!(
            effect,
            OtrEffect::Alert {
                key: "Username_denied_the_OTR_session"
            }
        )));
        assert!(!alice.establishing());
        assert!(alice.seal("secret").is_err());
    }

    #[test]
    fn refresh_skips_the_prompt_when_a_session_is_already_up() {
        let mut alice = room("ALICE", "ALICEBOB");
        let mut bob = room("BOB", "ALICEBOB");
        let key = match &alice.handshake(false).unwrap()[1] {
            OtrEffect::Notify { data, .. } => data["publicKey"].as_str().unwrap().to_string(),
            _ => unreachable!(),
        };
        bob.on_event(
            &parse_otr_args(&[
                json!("handshake"),
                json!({"roomId": "ALICEBOB", "userId": "ALICE", "publicKey": key}),
            ])
            .unwrap(),
        )
        .unwrap();
        let bob_key = match &bob.accept().unwrap()[1] {
            OtrEffect::Notify { data, .. } => data["publicKey"].as_str().unwrap().to_string(),
            _ => unreachable!(),
        };
        alice
            .on_event(
                &parse_otr_args(&[
                    json!("acknowledge"),
                    json!({"roomId": "ALICEBOB", "userId": "BOB", "publicKey": bob_key}),
                ])
                .unwrap(),
            )
            .unwrap();

        let refreshed = alice.handshake(true).unwrap();
        let key = match &refreshed[1] {
            OtrEffect::Notify { data, .. } => {
                assert_eq!(data["refresh"], true);
                data["publicKey"].as_str().unwrap().to_string()
            }
            _ => unreachable!(),
        };
        let effects = bob.on_event(&parse_otr_args(&[
            json!("handshake"),
            json!({"roomId": "ALICEBOB", "userId": "ALICE", "publicKey": key, "refresh": true}),
        ]).unwrap()).unwrap();
        assert!(effects.iter().any(|effect| matches!(
            effect,
            OtrEffect::Notify { kind, .. } if kind == "acknowledge"
        )));
        assert!(bob.established());
        assert!(!effects
            .iter()
            .any(|effect| matches!(effect, OtrEffect::Prompt)));
    }
}
