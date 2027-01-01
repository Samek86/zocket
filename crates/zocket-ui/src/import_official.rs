//! First-run import from the official Rocket.Chat Electron client.
//!
//! What the official client (2.17.11, checked on Windows) actually stores:
//! there is no `config.json` and no `Local State` file in
//! `%APPDATA%\Rocket.Chat`. Everything lives in Chromium local storage,
//! `Local Storage\leveldb`, in plaintext — that Electron version does not
//! use `safeStorage`, so there is no DPAPI blob to unseal:
//!
//! - origin `file://`, key `rocket.chat.hosts`: a JSON object mapping each
//!   server URL to `{title, url, lastPath}`;
//! - origin `file://`, key `rocket.chat.currentHost`: the active URL;
//! - origin `https://<server>`, keys `Meteor.loginToken` (the resume
//!   token) and `Meteor.userId`.
//!
//! Newer Electron builds may wrap the token with `safeStorage` instead.
//! That is Chromium os_crypt: a `v10` AES-256-GCM blob whose key is
//! DPAPI-wrapped in `Local State` (`os_crypt.encrypted_key`). The same
//! Windows user can unseal it, so that shape — and a bare DPAPI blob —
//! is handled too. Anything unrecognized imports the server without a
//! session rather than sealing garbage.
//!
//! The import runs once, on first launch: only when zocket has no
//! `servers.json` yet and no hosts in memory. An existing zocket config
//! is never touched, and every failure is silent — a missing or corrupt
//! official profile just leaves the add-server page as it was. Imported
//! tokens are re-sealed through [`crate::secret`] like a normal login;
//! the plaintext never lands in `servers.json` or a log.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::hosts::{Book, HostRecord};

/// What an import brought over, for the user-visible notice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Imported {
    pub servers: usize,
    pub sessions: usize,
}

/// Import into `book` when this is a first launch. Returns `None` when
/// zocket is already configured, the official client is absent, or it
/// holds no servers. On success the book is saved, which also makes the
/// import one-shot: the next launch sees `servers.json` and skips it.
pub fn import_first_run(book: &mut Book) -> Option<Imported> {
    if !book.hosts.is_empty() || crate::hosts::store_path().exists() {
        return None;
    }
    // A redirected config dir is a test or a screenshot run; do not pull
    // the real profile's session into it unless asked explicitly.
    if std::env::var_os("ZOCKET_CONFIG").is_some()
        && std::env::var_os("ZOCKET_IMPORT_FROM").is_none()
    {
        return None;
    }
    let dir = official_dir()?;
    let imported = import_from(&dir, book)?;
    book.save();
    Some(imported)
}

/// The official client's user-data directory, when it exists.
/// `ZOCKET_IMPORT_FROM` points at a profile copy for testing.
fn official_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("ZOCKET_IMPORT_FROM") {
        let dir = PathBuf::from(dir);
        return dir.is_dir().then_some(dir);
    }
    #[cfg(windows)]
    let dir = std::env::var_os("APPDATA").map(|dir| PathBuf::from(dir).join("Rocket.Chat"));
    #[cfg(target_os = "macos")]
    let dir = std::env::var_os("HOME")
        .map(|dir| PathBuf::from(dir).join("Library/Application Support/Rocket.Chat"));
    #[cfg(not(any(windows, target_os = "macos")))]
    let dir = std::env::var_os("HOME").map(|dir| PathBuf::from(dir).join(".config/Rocket.Chat"));
    dir.filter(|dir| dir.is_dir())
}

/// Import from one official profile directory into an empty book.
fn import_from(dir: &Path, book: &mut Book) -> Option<Imported> {
    let storage = read_local_storage(&dir.join("Local Storage").join("leveldb"));
    let mut servers = storage
        .get(&("file://".to_string(), "rocket.chat.hosts".to_string()))
        .map(|text| parse_hosts(text))
        .unwrap_or_default();
    if servers.is_empty() {
        servers = parse_config_json(&dir.join("config.json"));
    }
    if servers.is_empty() {
        return None;
    }
    let current = storage
        .get(&("file://".to_string(), "rocket.chat.currentHost".to_string()))
        .map(|url| normalize_url(url))
        .unwrap_or_default();

    // A resume token belongs to an origin, not a URL: a server under a
    // subpath shares its origin's local storage with everything else on
    // that origin. Hand the token to a host only when the match is
    // unambiguous, or when it is the server the official client had open.
    let mut origin_counts: HashMap<String, usize> = HashMap::new();
    for (url, _) in &servers {
        *origin_counts.entry(origin_of(url)).or_default() += 1;
    }

    let mut sessions = 0;
    let mut hosts = Vec::new();
    for (url, title) in servers {
        let origin = origin_of(&url);
        let unambiguous = origin_counts.get(&origin).copied().unwrap_or(0) == 1 || url == current;
        let (mut token_kind, mut token_blob, mut user_id) =
            (String::new(), String::new(), String::new());
        if unambiguous {
            if let Some(raw) = storage.get(&(origin.clone(), "Meteor.loginToken".to_string())) {
                if let Some(token) = unseal_official_token(dir, raw) {
                    if let Some(sealed) = crate::secret::seal(&token) {
                        token_kind = sealed.kind;
                        token_blob = sealed.blob;
                        sessions += 1;
                    }
                }
            }
            if let Some(id) = storage.get(&(origin, "Meteor.userId".to_string())) {
                if !id.is_empty() && id.len() <= 128 && !id.chars().any(char::is_whitespace) {
                    user_id = id.clone();
                }
            }
        }
        hosts.push(HostRecord {
            title: if title.is_empty() { url.clone() } else { title },
            url,
            username: String::new(),
            user_id,
            token_kind,
            token_blob,
            notification_permission: String::new(),
            last_room_id: String::new(),
            presence: String::new(),
        });
    }

    book.active = if hosts.iter().any(|host| host.url == current) {
        current
    } else {
        hosts
            .first()
            .map(|host| host.url.clone())
            .unwrap_or_default()
    };
    let imported = Imported {
        servers: hosts.len(),
        sessions,
    };
    book.hosts = hosts;
    Some(imported)
}

/// Trim a trailing slash so URLs compare equal across the two clients.
fn normalize_url(url: &str) -> String {
    url.trim().trim_end_matches('/').to_string()
}

/// `scheme://authority` of a server URL, the local-storage origin.
fn origin_of(url: &str) -> String {
    let Some((scheme, rest)) = url.split_once("://") else {
        return String::new();
    };
    let authority = rest.split('/').next().unwrap_or("");
    format!("{scheme}://{authority}")
}

fn plausible_server_url(url: &str) -> bool {
    (url.starts_with("http://") || url.starts_with("https://"))
        && url.len() <= 2048
        && !url.chars().any(char::is_whitespace)
        && !origin_of(url).ends_with("://")
}

/// `rocket.chat.hosts`: an object mapping URL to `{title, url, lastPath}`.
/// An array of `{url, title}` is accepted too, in case another version
/// wrote that shape.
fn parse_hosts(text: &str) -> Vec<(String, String)> {
    let Ok(value) = serde_json::from_str::<Value>(text) else {
        return Vec::new();
    };
    parse_hosts_value(&value)
}

fn parse_hosts_value(value: &Value) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    let mut push = |url: &str, title: &str| {
        let url = normalize_url(url);
        if plausible_server_url(&url) && !out.iter().any(|(seen, _)| *seen == url) {
            out.push((url, title.trim().to_string()));
        }
    };
    match value {
        Value::Object(map) => {
            for (url, entry) in map {
                let title = entry.get("title").and_then(Value::as_str).unwrap_or("");
                let inner = entry.get("url").and_then(Value::as_str).unwrap_or(url);
                push(inner, title);
            }
        }
        Value::Array(list) => {
            for entry in list {
                match entry {
                    Value::String(url) => push(url, ""),
                    _ => {
                        let url = entry.get("url").and_then(Value::as_str).unwrap_or("");
                        let title = entry.get("title").and_then(Value::as_str).unwrap_or("");
                        push(url, title);
                    }
                }
            }
        }
        _ => {}
    }
    out
}

/// Defensive fallback for builds that keep the list in `config.json`
/// under `servers` or `hosts`. 2.17.11 has no such file.
fn parse_config_json(path: &Path) -> Vec<(String, String)> {
    let Ok(text) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    let Ok(value) = serde_json::from_str::<Value>(&text) else {
        return Vec::new();
    };
    for key in ["servers", "hosts"] {
        if let Some(list) = value.get(key) {
            let servers = parse_hosts_value(list);
            if !servers.is_empty() {
                return servers;
            }
        }
    }
    Vec::new()
}

/// Turn a stored `Meteor.loginToken` value into the resume token.
/// Plaintext (2.17.11) passes through; a `safeStorage` `v10` blob or a
/// bare DPAPI blob is unsealed for the same Windows user. Anything else
/// yields `None` and the server imports without a session.
fn unseal_official_token(dir: &Path, raw: &str) -> Option<String> {
    let raw = raw.trim();
    // Chromium safeStorage blobs start with `v10`. That prefix is not a
    // plaintext resume token, even when the rest is alphanumeric. A blob
    // that does not decrypt imports the server with no session.
    if !raw.starts_with("v10") && is_resume_token(raw) {
        return Some(raw.to_string());
    }
    // safeStorage output is a Buffer; stored as text it is either the raw
    // bytes read as Latin-1 or base64. Try both readings.
    let mut candidates: Vec<Vec<u8>> = vec![raw.bytes().collect()];
    if let Some(decoded) = base64_decode(raw) {
        candidates.push(decoded);
    }
    for bytes in candidates {
        if bytes.starts_with(b"v10") {
            if let Some(key) = os_crypt_key(dir) {
                if let Some(token) = decrypt_v10(&key, &bytes) {
                    if is_resume_token(&token) {
                        return Some(token);
                    }
                }
            }
        }
        if bytes.starts_with(&DPAPI_BLOB_MAGIC) {
            if let Some(plain) = dpapi_unprotect(&bytes) {
                if let Ok(token) = String::from_utf8(plain) {
                    if is_resume_token(token.trim()) {
                        return Some(token.trim().to_string());
                    }
                }
            }
        }
    }
    None
}

/// Meteor resume tokens are `Random.secret()` values: 43 characters from
/// a URL-safe alphabet. A looser length bound keeps other servers'
/// tokens working while still rejecting blobs and JSON.
fn is_resume_token(text: &str) -> bool {
    (16..=256).contains(&text.len())
        && text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

/// Start of a DPAPI blob (`CryptProtectData` output header).
const DPAPI_BLOB_MAGIC: [u8; 8] = [0x01, 0x00, 0x00, 0x00, 0xd0, 0x8c, 0x9d, 0xdf];

fn base64_decode(text: &str) -> Option<Vec<u8>> {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD
        .decode(text)
        .ok()
        .filter(|bytes| !bytes.is_empty())
}

/// Chromium os_crypt: `v10` + 12-byte nonce + AES-256-GCM ciphertext.
fn decrypt_v10(key: &[u8], blob: &[u8]) -> Option<String> {
    use aes_gcm::aead::{Aead, KeyInit};
    if blob.len() <= 3 + 12 || !blob.starts_with(b"v10") {
        return None;
    }
    let cipher = aes_gcm::Aes256Gcm::new_from_slice(key).ok()?;
    let plain = cipher
        .decrypt(aes_gcm::Nonce::from_slice(&blob[3..15]), &blob[15..])
        .ok()?;
    String::from_utf8(plain).ok()
}

/// The os_crypt key from `Local State`, DPAPI-unwrapped. Windows only:
/// elsewhere the key lives in a keychain this client does not read.
fn os_crypt_key(dir: &Path) -> Option<Vec<u8>> {
    let text = std::fs::read_to_string(dir.join("Local State")).ok()?;
    let value: Value = serde_json::from_str(&text).ok()?;
    let wrapped = base64_decode(value.get("os_crypt")?.get("encrypted_key")?.as_str()?)?;
    let blob = wrapped.strip_prefix(b"DPAPI")?;
    dpapi_unprotect(blob)
}

#[cfg(windows)]
fn dpapi_unprotect(blob: &[u8]) -> Option<Vec<u8>> {
    crate::secret::dpapi_unprotect_bytes(blob)
}

#[cfg(not(windows))]
fn dpapi_unprotect(_blob: &[u8]) -> Option<Vec<u8>> {
    None
}

// ---------------------------------------------------------------------
// Chromium local storage: a LevelDB of DomStorage entries.
//
// Key:   "_" + origin + 0x00 + encoding byte + script key
// Value: encoding byte + text        (1 = UTF-8, 0 = UTF-16LE)
// `META:<origin>` and `VERSION` entries are bookkeeping and are skipped.
//
// Only what the import needs is read: `.log` write-ahead batches and
// `.ldb`/`.sst` tables, applied in sequence-number order so a deleted
// token stays deleted. Checksums are verified and every length is
// bounded; a corrupt or torn tail ends that file, never the import.
// The official client may be running while this reads — files are only
// opened for reading, and a locked file is skipped.
// ---------------------------------------------------------------------

const MAX_FILE_BYTES: u64 = 128 * 1024 * 1024;
const MAX_ENTRIES: usize = 200_000;

struct Entry {
    seq: u64,
    put: bool,
    key: Vec<u8>,
    value: Vec<u8>,
}

/// Live `(origin, script key) -> text` pairs from a leveldb directory.
fn read_local_storage(dir: &Path) -> HashMap<(String, String), String> {
    let mut entries: Vec<Entry> = Vec::new();
    if let Ok(listing) = std::fs::read_dir(dir) {
        let mut paths: Vec<PathBuf> = listing
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| {
                matches!(
                    path.extension().and_then(|ext| ext.to_str()),
                    Some("log" | "ldb" | "sst")
                )
            })
            .collect();
        paths.sort();
        for path in paths {
            let Ok(meta) = std::fs::metadata(&path) else {
                continue;
            };
            if meta.len() > MAX_FILE_BYTES {
                continue;
            }
            let Ok(bytes) = std::fs::read(&path) else {
                continue;
            };
            match path.extension().and_then(|ext| ext.to_str()) {
                Some("log") => read_wal(&bytes, &mut entries),
                _ => read_table(&bytes, &mut entries),
            }
            if entries.len() > MAX_ENTRIES {
                break;
            }
        }
    }
    entries.sort_by_key(|entry| entry.seq);
    let mut live: HashMap<Vec<u8>, Vec<u8>> = HashMap::new();
    for entry in entries {
        if entry.put {
            live.insert(entry.key, entry.value);
        } else {
            live.remove(&entry.key);
        }
    }
    let mut out = HashMap::new();
    for (key, value) in live {
        if let (Some((origin, name)), Some(text)) = (decode_key(&key), decode_value(&value)) {
            out.insert((origin, name), text);
        }
    }
    out
}

fn decode_key(key: &[u8]) -> Option<(String, String)> {
    let rest = key.strip_prefix(b"_")?;
    let zero = rest.iter().position(|byte| *byte == 0)?;
    let origin = std::str::from_utf8(&rest[..zero]).ok()?.to_string();
    let name = decode_text(rest.get(zero + 1..)?)?;
    Some((origin, name))
}

fn decode_value(value: &[u8]) -> Option<String> {
    decode_text(value)
}

/// Encoding byte + text, as DomStorage writes both keys and values.
fn decode_text(bytes: &[u8]) -> Option<String> {
    let (encoding, text) = bytes.split_first()?;
    match encoding {
        1 => String::from_utf8(text.to_vec()).ok(),
        0 => {
            if text.len() % 2 != 0 {
                return None;
            }
            let units: Vec<u16> = text
                .chunks_exact(2)
                .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
                .collect();
            String::from_utf16(&units).ok()
        }
        _ => None,
    }
}

fn read_varint(bytes: &[u8], pos: &mut usize) -> Option<u64> {
    let mut result: u64 = 0;
    for shift in (0..64).step_by(7) {
        let byte = *bytes.get(*pos)?;
        *pos += 1;
        result |= u64::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return Some(result);
        }
    }
    None
}

fn read_slice<'a>(bytes: &'a [u8], pos: &mut usize) -> Option<&'a [u8]> {
    let len = usize::try_from(read_varint(bytes, pos)?).ok()?;
    let slice = bytes.get(*pos..pos.checked_add(len)?)?;
    *pos += len;
    Some(slice)
}

/// LevelDB write-ahead log: 32 KiB blocks of
/// `crc32c(4) + length(2) + type(1) + payload` records, each payload a
/// write batch (`sequence(8) + count(4) + ops`). Record types 2/3/4 are
/// first/middle/last fragments of one batch.
fn read_wal(bytes: &[u8], entries: &mut Vec<Entry>) {
    const BLOCK: usize = 32 * 1024;
    let mut pos = 0;
    let mut fragments: Vec<u8> = Vec::new();
    while pos + 7 <= bytes.len() {
        let block_left = BLOCK - (pos % BLOCK);
        if block_left < 7 {
            pos += block_left;
            continue;
        }
        let len = usize::from(u16::from_le_bytes([bytes[pos + 4], bytes[pos + 5]]));
        let kind = bytes[pos + 6];
        if len == 0 && kind == 0 {
            // Zero padding to the end of the block.
            pos += block_left;
            continue;
        }
        let Some(payload) = bytes.get(pos + 7..pos + 7 + len) else {
            break; // Torn tail: the client was killed mid-write.
        };
        let stored_crc =
            u32::from_le_bytes([bytes[pos], bytes[pos + 1], bytes[pos + 2], bytes[pos + 3]]);
        let mut crc_input = Vec::with_capacity(len + 1);
        crc_input.push(kind);
        crc_input.extend_from_slice(payload);
        if unmask_crc(stored_crc) != crc32c(&crc_input) {
            break;
        }
        pos += 7 + len;
        match kind {
            1 => read_batch(payload, entries),
            2 => fragments = payload.to_vec(),
            3 => fragments.extend_from_slice(payload),
            4 => {
                fragments.extend_from_slice(payload);
                read_batch(&fragments, entries);
                fragments.clear();
            }
            _ => break,
        }
        if entries.len() > MAX_ENTRIES {
            break;
        }
    }
}

fn read_batch(payload: &[u8], entries: &mut Vec<Entry>) {
    if payload.len() < 12 {
        return;
    }
    let mut seq = u64::from_le_bytes(payload[..8].try_into().unwrap_or([0; 8]));
    let count = u32::from_le_bytes(payload[8..12].try_into().unwrap_or([0; 4]));
    let mut pos = 12;
    for _ in 0..count.min(MAX_ENTRIES as u32) {
        let Some(&op) = payload.get(pos) else { return };
        pos += 1;
        let Some(key) = read_slice(payload, &mut pos) else {
            return;
        };
        let key = key.to_vec();
        match op {
            1 => {
                let Some(value) = read_slice(payload, &mut pos) else {
                    return;
                };
                entries.push(Entry {
                    seq,
                    put: true,
                    key,
                    value: value.to_vec(),
                });
            }
            0 => entries.push(Entry {
                seq,
                put: false,
                key,
                value: Vec::new(),
            }),
            _ => return,
        }
        seq += 1;
    }
}

/// LevelDB table (`.ldb`): data blocks of prefix-compressed entries,
/// an index block, and a 48-byte footer. Internal keys carry the
/// sequence number and put/delete type in their last 8 bytes.
fn read_table(bytes: &[u8], entries: &mut Vec<Entry>) {
    const MAGIC: u64 = 0xdb47_7524_8b80_fb57;
    if bytes.len() < 48 {
        return;
    }
    let footer = &bytes[bytes.len() - 48..];
    if u64::from_le_bytes(footer[40..48].try_into().unwrap_or([0; 8])) != MAGIC {
        return;
    }
    // Footer: metaindex handle, index handle, padding, magic.
    let mut pos = 0;
    if read_block_handle(footer, &mut pos).is_none() {
        return;
    }
    let Some(index_handle) = read_block_handle(footer, &mut pos) else {
        return;
    };
    let Some(index) = read_block(bytes, index_handle) else {
        return;
    };
    for (_, handle_bytes) in block_entries(&index) {
        let mut at = 0;
        let Some(handle) = read_block_handle(&handle_bytes, &mut at) else {
            continue;
        };
        let Some(block) = read_block(bytes, handle) else {
            continue;
        };
        for (internal_key, value) in block_entries(&block) {
            if internal_key.len() < 8 {
                continue;
            }
            let (key, tag) = internal_key.split_at(internal_key.len() - 8);
            let tag = u64::from_le_bytes(tag.try_into().unwrap_or([0; 8]));
            entries.push(Entry {
                seq: tag >> 8,
                put: tag & 0xff == 1,
                key: key.to_vec(),
                value,
            });
            if entries.len() > MAX_ENTRIES {
                return;
            }
        }
    }
}

fn read_block_handle(bytes: &[u8], pos: &mut usize) -> Option<(usize, usize)> {
    let offset = usize::try_from(read_varint(bytes, pos)?).ok()?;
    let size = usize::try_from(read_varint(bytes, pos)?).ok()?;
    Some((offset, size))
}

/// One block plus its 5-byte trailer (compression type + masked crc).
fn read_block(bytes: &[u8], (offset, size): (usize, usize)) -> Option<Vec<u8>> {
    let block = bytes.get(offset..offset.checked_add(size)?)?;
    let trailer = bytes.get(offset + size..offset + size + 5)?;
    let stored_crc = u32::from_le_bytes([trailer[1], trailer[2], trailer[3], trailer[4]]);
    let mut crc_input = Vec::with_capacity(size + 1);
    crc_input.extend_from_slice(block);
    crc_input.push(trailer[0]);
    if unmask_crc(stored_crc) != crc32c(&crc_input) {
        return None;
    }
    match trailer[0] {
        0 => Some(block.to_vec()),
        1 => snappy_decompress(block),
        _ => None,
    }
}

/// Prefix-compressed block entries; the restart array at the end is
/// not needed for a full scan.
fn block_entries(block: &[u8]) -> Vec<(Vec<u8>, Vec<u8>)> {
    let mut out = Vec::new();
    if block.len() < 4 {
        return out;
    }
    let restarts =
        u32::from_le_bytes(block[block.len() - 4..].try_into().unwrap_or([0; 4])) as usize;
    let Some(entries_end) = block.len().checked_sub(4 + restarts.saturating_mul(4)) else {
        return out;
    };
    let mut pos = 0;
    let mut key: Vec<u8> = Vec::new();
    while pos < entries_end {
        let (Some(shared), Some(non_shared), Some(value_len)) = (
            read_varint(block, &mut pos),
            read_varint(block, &mut pos),
            read_varint(block, &mut pos),
        ) else {
            break;
        };
        let (shared, non_shared, value_len) =
            (shared as usize, non_shared as usize, value_len as usize);
        if shared > key.len() {
            break;
        }
        let Some(suffix) = block.get(pos..pos.saturating_add(non_shared)) else {
            break;
        };
        key.truncate(shared);
        key.extend_from_slice(suffix);
        pos += non_shared;
        let Some(value) = block.get(pos..pos.saturating_add(value_len)) else {
            break;
        };
        pos += value_len;
        out.push((key.clone(), value.to_vec()));
        if out.len() > MAX_ENTRIES {
            break;
        }
    }
    out
}

/// Raw Snappy block format (what LevelDB writes), decompress only.
fn snappy_decompress(bytes: &[u8]) -> Option<Vec<u8>> {
    let mut pos = 0;
    let expected = usize::try_from(read_varint(bytes, &mut pos)?).ok()?;
    if expected > MAX_FILE_BYTES as usize {
        return None;
    }
    let mut out: Vec<u8> = Vec::with_capacity(expected);
    while pos < bytes.len() {
        let tag = bytes[pos];
        pos += 1;
        match tag & 0x03 {
            0 => {
                let mut len = usize::from(tag >> 2);
                if len >= 60 {
                    let extra = len - 59;
                    let raw = bytes.get(pos..pos + extra)?;
                    pos += extra;
                    len = raw.iter().enumerate().fold(0usize, |acc, (i, byte)| {
                        acc | (usize::from(*byte) << (8 * i))
                    });
                }
                let len = len + 1;
                let literal = bytes.get(pos..pos.checked_add(len)?)?;
                out.extend_from_slice(literal);
                pos += len;
            }
            kind => {
                let (len, offset) = match kind {
                    1 => {
                        let byte = usize::from(*bytes.get(pos)?);
                        pos += 1;
                        (
                            4 + usize::from((tag >> 2) & 0x7),
                            ((usize::from(tag >> 5)) << 8) | byte,
                        )
                    }
                    2 => {
                        let raw = bytes.get(pos..pos + 2)?;
                        pos += 2;
                        (
                            1 + usize::from(tag >> 2),
                            usize::from(u16::from_le_bytes([raw[0], raw[1]])),
                        )
                    }
                    _ => {
                        let raw = bytes.get(pos..pos + 4)?;
                        pos += 4;
                        (
                            1 + usize::from(tag >> 2),
                            u32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]) as usize,
                        )
                    }
                };
                if offset == 0 || offset > out.len() {
                    return None;
                }
                for _ in 0..len {
                    let byte = out[out.len() - offset];
                    out.push(byte);
                }
            }
        }
        if out.len() > expected {
            return None;
        }
    }
    (out.len() == expected).then_some(out)
}

const fn crc32c_table() -> [u32; 256] {
    let mut table = [0u32; 256];
    let mut i = 0;
    while i < 256 {
        let mut crc = i as u32;
        let mut bit = 0;
        while bit < 8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0x82f6_3b78
            } else {
                crc >> 1
            };
            bit += 1;
        }
        table[i] = crc;
        i += 1;
    }
    table
}

/// CRC-32C (Castagnoli), the LevelDB checksum.
fn crc32c(bytes: &[u8]) -> u32 {
    const TABLE: [u32; 256] = crc32c_table();
    let mut crc = !0u32;
    for byte in bytes {
        crc = TABLE[usize::from((crc ^ u32::from(*byte)) as u8)] ^ (crc >> 8);
    }
    !crc
}

/// LevelDB stores checksums masked so a stored crc does not crc itself.
fn unmask_crc(masked: u32) -> u32 {
    let rotated = masked.wrapping_sub(0xa282_ead8);
    (rotated >> 17) | (rotated << 15)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOKEN: &str = "testResumeToken_0123456789-abcdefghijXYZ";

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "zocket-import-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn mask_crc(crc: u32) -> u32 {
        ((crc >> 15) | (crc << 17)).wrapping_add(0xa282_ead8)
    }

    fn put_varint(out: &mut Vec<u8>, mut value: u64) {
        loop {
            let byte = (value & 0x7f) as u8;
            value >>= 7;
            if value == 0 {
                out.push(byte);
                return;
            }
            out.push(byte | 0x80);
        }
    }

    fn dom_key(origin: &str, name: &str) -> Vec<u8> {
        let mut key = format!("_{origin}").into_bytes();
        key.push(0);
        key.push(1);
        key.extend_from_slice(name.as_bytes());
        key
    }

    fn dom_value(text: &str) -> Vec<u8> {
        let mut value = vec![1];
        value.extend_from_slice(text.as_bytes());
        value
    }

    /// One WAL record holding one write batch.
    fn wal_record(seq: u64, ops: &[(bool, Vec<u8>, Vec<u8>)]) -> Vec<u8> {
        let mut payload = Vec::new();
        payload.extend_from_slice(&seq.to_le_bytes());
        payload.extend_from_slice(&(ops.len() as u32).to_le_bytes());
        for (put, key, value) in ops {
            payload.push(u8::from(*put));
            put_varint(&mut payload, key.len() as u64);
            payload.extend_from_slice(key);
            if *put {
                put_varint(&mut payload, value.len() as u64);
                payload.extend_from_slice(value);
            }
        }
        let mut crc_input = vec![1u8];
        crc_input.extend_from_slice(&payload);
        let mut record = Vec::new();
        record.extend_from_slice(&mask_crc(crc32c(&crc_input)).to_le_bytes());
        record.extend_from_slice(&(payload.len() as u16).to_le_bytes());
        record.push(1);
        record.extend_from_slice(&payload);
        record
    }

    fn write_profile(dir: &Path, wal: &[u8]) {
        let leveldb = dir.join("Local Storage").join("leveldb");
        std::fs::create_dir_all(&leveldb).unwrap();
        std::fs::write(leveldb.join("000003.log"), wal).unwrap();
    }

    fn official_wal() -> Vec<u8> {
        let hosts = r#"{"https://chat.example.com":{"title":"Example Chat","url":"https://chat.example.com","lastPath":"/home"},"https://other.example":{"title":"","url":"https://other.example"}}"#;
        let mut wal = wal_record(
            1,
            &[
                (
                    true,
                    dom_key("file://", "rocket.chat.hosts"),
                    dom_value(hosts),
                ),
                (
                    true,
                    dom_key("file://", "rocket.chat.currentHost"),
                    dom_value("https://other.example"),
                ),
            ],
        );
        wal.extend(wal_record(
            3,
            &[
                (
                    true,
                    dom_key("https://chat.example.com", "Meteor.loginToken"),
                    dom_value(TOKEN),
                ),
                (
                    true,
                    dom_key("https://chat.example.com", "Meteor.userId"),
                    dom_value("userId12345678901"),
                ),
            ],
        ));
        wal
    }

    #[test]
    fn crc32c_matches_the_standard_check_value() {
        assert_eq!(crc32c(b"123456789"), 0xe306_9283);
    }

    #[test]
    fn imports_servers_active_host_and_sealed_session() {
        let profile = temp_dir("profile");
        let config = temp_dir("config");
        let _guard = crate::hosts::override_config_dir(&config);
        write_profile(&profile, &official_wal());

        let mut book = Book::default();
        let imported = import_from(&profile, &mut book).expect("import");
        assert_eq!(
            imported,
            Imported {
                servers: 2,
                sessions: 1
            }
        );
        assert_eq!(book.active, "https://other.example");
        let chat = &book.hosts[0];
        assert_eq!(chat.url, "https://chat.example.com");
        assert_eq!(chat.title, "Example Chat");
        assert_eq!(chat.user_id, "userId12345678901");
        assert_eq!(
            crate::secret::open(&chat.token_kind, &chat.token_blob).as_deref(),
            Some(TOKEN)
        );
        assert!(book.hosts[1].token_blob.is_empty());
        assert_eq!(book.hosts[1].title, "https://other.example");
        assert!(
            !book.to_json().contains(TOKEN),
            "plaintext token landed in servers.json"
        );
        let _ = std::fs::remove_dir_all(&profile);
        let _ = std::fs::remove_dir_all(&config);
    }

    #[test]
    fn deleted_token_and_utf16_values_are_honored() {
        let profile = temp_dir("deleted");
        let config = temp_dir("deleted-config");
        let _guard = crate::hosts::override_config_dir(&config);
        let mut wal = official_wal();
        // Logout in the official client deletes the token; the expiry is
        // stored UTF-16, like the real profile's loginTokenExpires.
        let mut utf16_value = vec![0u8];
        for unit in "ja".encode_utf16() {
            utf16_value.extend_from_slice(&unit.to_le_bytes());
        }
        wal.extend(wal_record(
            5,
            &[
                (
                    false,
                    dom_key("https://chat.example.com", "Meteor.loginToken"),
                    Vec::new(),
                ),
                (
                    true,
                    dom_key("https://chat.example.com", "userLanguage"),
                    utf16_value,
                ),
            ],
        ));
        write_profile(&profile, &wal);

        let storage = read_local_storage(&profile.join("Local Storage").join("leveldb"));
        assert_eq!(
            storage
                .get(&("https://chat.example.com".into(), "userLanguage".into()))
                .map(String::as_str),
            Some("ja")
        );
        let mut book = Book::default();
        let imported = import_from(&profile, &mut book).expect("import");
        assert_eq!(imported.sessions, 0);
        assert!(book.hosts[0].token_blob.is_empty());
        let _ = std::fs::remove_dir_all(&profile);
        let _ = std::fs::remove_dir_all(&config);
    }

    #[test]
    fn existing_zocket_config_is_never_overwritten() {
        let profile = temp_dir("gate-profile");
        let config = temp_dir("gate-config");
        let _guard = crate::hosts::override_config_dir(&config);
        write_profile(&profile, &official_wal());
        std::env::set_var("ZOCKET_IMPORT_FROM", &profile);

        // A servers.json on disk means this is not a first launch, even
        // when it holds no hosts (the user removed them all).
        std::fs::write(crate::hosts::store_path(), r#"{"hosts":[]}"#).unwrap();
        let mut book = Book::default();
        assert!(import_first_run(&mut book).is_none());
        assert!(book.hosts.is_empty());

        // And a book that already has hosts is left alone.
        std::fs::remove_file(crate::hosts::store_path()).unwrap();
        book.remember("https://mine.example".into(), "Mine".into(), String::new());
        assert!(import_first_run(&mut book).is_none());
        assert_eq!(book.hosts.len(), 1);

        // A clean first launch imports and saves, making it one-shot.
        let mut fresh = Book::default();
        let imported = import_first_run(&mut fresh).expect("first-run import");
        assert_eq!(imported.servers, 2);
        assert!(crate::hosts::store_path().exists());
        let mut again = Book::default();
        assert!(import_first_run(&mut again).is_none());

        std::env::remove_var("ZOCKET_IMPORT_FROM");
        let _ = std::fs::remove_dir_all(&profile);
        let _ = std::fs::remove_dir_all(&config);
    }

    #[test]
    fn missing_or_corrupt_profile_fails_gracefully() {
        let config = temp_dir("corrupt-config");
        let _guard = crate::hosts::override_config_dir(&config);
        let mut book = Book::default();
        assert!(import_from(Path::new("/nonexistent/zocket-import"), &mut book).is_none());

        let profile = temp_dir("corrupt");
        write_profile(&profile, b"\xde\xad\xbe\xef not a leveldb at all");
        assert!(import_from(&profile, &mut book).is_none());
        assert!(book.hosts.is_empty());

        // A torn tail keeps the records before it.
        let mut wal = official_wal();
        wal.truncate(wal.len() - 5);
        write_profile(&profile, &wal);
        let imported = import_from(&profile, &mut book).expect("partial import");
        assert_eq!(imported.servers, 2);
        assert_eq!(imported.sessions, 0);
        let _ = std::fs::remove_dir_all(&profile);
        let _ = std::fs::remove_dir_all(&config);
    }

    #[test]
    fn subpath_server_matches_its_origin_token() {
        let profile = temp_dir("subpath");
        let config = temp_dir("subpath-config");
        let _guard = crate::hosts::override_config_dir(&config);
        let hosts =
            r#"{"https://example.com/chat":{"title":"Chat","url":"https://example.com/chat/"}}"#;
        let wal = wal_record(
            1,
            &[
                (
                    true,
                    dom_key("file://", "rocket.chat.hosts"),
                    dom_value(hosts),
                ),
                (
                    true,
                    dom_key("https://example.com", "Meteor.loginToken"),
                    dom_value(TOKEN),
                ),
            ],
        );
        write_profile(&profile, &wal);
        let mut book = Book::default();
        let imported = import_from(&profile, &mut book).expect("import");
        assert_eq!(imported.sessions, 1);
        assert_eq!(book.hosts[0].url, "https://example.com/chat");
        let _ = std::fs::remove_dir_all(&profile);
        let _ = std::fs::remove_dir_all(&config);
    }

    /// A table file with one snappy-compressed data block.
    fn table_file(entries: &[(u64, Vec<u8>, Vec<u8>)]) -> Vec<u8> {
        fn block(pairs: &[(Vec<u8>, Vec<u8>)]) -> Vec<u8> {
            let mut out = Vec::new();
            let mut last: Vec<u8> = Vec::new();
            for (key, value) in pairs {
                let shared = last
                    .iter()
                    .zip(key.iter())
                    .take_while(|(a, b)| a == b)
                    .count();
                put_varint(&mut out, shared as u64);
                put_varint(&mut out, (key.len() - shared) as u64);
                put_varint(&mut out, value.len() as u64);
                out.extend_from_slice(&key[shared..]);
                out.extend_from_slice(value);
                last = key.clone();
            }
            out.extend_from_slice(&0u32.to_le_bytes()); // restart[0]
            out.extend_from_slice(&1u32.to_le_bytes()); // restart count
            out
        }
        fn snappy_literal(data: &[u8]) -> Vec<u8> {
            // Literal-only snappy stream: valid, just not smaller.
            let mut out = Vec::new();
            put_varint(&mut out, data.len() as u64);
            let len = data.len();
            if len <= 60 {
                out.push(((len - 1) as u8) << 2);
            } else {
                out.push(60 << 2);
                out.push((len - 1) as u8);
            }
            out.extend_from_slice(data);
            out
        }
        fn with_trailer(mut out: Vec<u8>, block: &[u8], compression: u8) -> (Vec<u8>, (u64, u64)) {
            let offset = out.len() as u64;
            out.extend_from_slice(block);
            let mut crc_input = block.to_vec();
            crc_input.push(compression);
            out.push(compression);
            out.extend_from_slice(&mask_crc(crc32c(&crc_input)).to_le_bytes());
            (out, (offset, block.len() as u64))
        }

        let pairs: Vec<(Vec<u8>, Vec<u8>)> = entries
            .iter()
            .map(|(seq, key, value)| {
                let mut internal = key.clone();
                internal.extend_from_slice(&((seq << 8) | 1).to_le_bytes());
                (internal, value.clone())
            })
            .collect();
        let data = snappy_literal(&block(&pairs));
        let (mut out, data_handle) = with_trailer(Vec::new(), &data, 1);

        let mut handle_bytes = Vec::new();
        put_varint(&mut handle_bytes, data_handle.0);
        put_varint(&mut handle_bytes, data_handle.1);
        let index = block(&[(b"z".to_vec(), handle_bytes)]);
        let (out2, index_handle) = with_trailer(out, &index, 0);
        out = out2;

        let mut footer = Vec::new();
        put_varint(&mut footer, 0); // metaindex offset
        put_varint(&mut footer, 0); // metaindex size
        put_varint(&mut footer, index_handle.0);
        put_varint(&mut footer, index_handle.1);
        footer.resize(40, 0);
        footer.extend_from_slice(&0xdb47_7524_8b80_fb57u64.to_le_bytes());
        out.extend_from_slice(&footer);
        out
    }

    #[test]
    fn reads_compacted_tables_with_snappy_blocks() {
        let profile = temp_dir("table");
        let config = temp_dir("table-config");
        let _guard = crate::hosts::override_config_dir(&config);
        let leveldb = profile.join("Local Storage").join("leveldb");
        std::fs::create_dir_all(&leveldb).unwrap();
        let hosts =
            r#"{"https://chat.example.com":{"title":"Example","url":"https://chat.example.com"}}"#;
        let table = table_file(&[
            (7, dom_key("file://", "rocket.chat.hosts"), dom_value(hosts)),
            (
                8,
                dom_key("https://chat.example.com", "Meteor.loginToken"),
                dom_value(TOKEN),
            ),
        ]);
        std::fs::write(leveldb.join("000005.ldb"), table).unwrap();

        let mut book = Book::default();
        let imported = import_from(&profile, &mut book).expect("import");
        assert_eq!(
            imported,
            Imported {
                servers: 1,
                sessions: 1
            }
        );
        assert_eq!(
            crate::secret::open(&book.hosts[0].token_kind, &book.hosts[0].token_blob).as_deref(),
            Some(TOKEN)
        );
        let _ = std::fs::remove_dir_all(&profile);
        let _ = std::fs::remove_dir_all(&config);
    }

    #[test]
    fn snappy_copies_and_v10_blobs_decode() {
        // "abcabcabc": literal "abc", then copy-1 len 6 offset 3.
        let stream = [9u8, 2 << 2, b'a', b'b', b'c', 1 | (2 << 2), 3];
        assert_eq!(snappy_decompress(&stream).unwrap(), b"abcabcabc");
        assert!(snappy_decompress(&[9, 2 << 2, b'a']).is_none());

        use aes_gcm::aead::{Aead, KeyInit};
        let key = [7u8; 32];
        let cipher = aes_gcm::Aes256Gcm::new_from_slice(&key).unwrap();
        let nonce = [3u8; 12];
        let sealed = cipher
            .encrypt(aes_gcm::Nonce::from_slice(&nonce), TOKEN.as_bytes())
            .unwrap();
        let mut blob = b"v10".to_vec();
        blob.extend_from_slice(&nonce);
        blob.extend_from_slice(&sealed);
        assert_eq!(decrypt_v10(&key, &blob).as_deref(), Some(TOKEN));
        assert!(decrypt_v10(&[8u8; 32], &blob).is_none());
    }

    #[test]
    fn unrecognized_token_shapes_import_without_a_session() {
        let dir = temp_dir("shapes");
        assert_eq!(unseal_official_token(&dir, TOKEN).as_deref(), Some(TOKEN));
        assert!(unseal_official_token(&dir, "{\"not\":\"a token\"}").is_none());
        assert!(unseal_official_token(&dir, "short").is_none());
        assert!(unseal_official_token(&dir, "v10garbagegarbagegarbage").is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn config_json_fallback_and_array_hosts() {
        let profile = temp_dir("config-json");
        let config = temp_dir("config-json-config");
        let _guard = crate::hosts::override_config_dir(&config);
        std::fs::write(
            profile.join("config.json"),
            r#"{"servers":[{"url":"https://chat.example.com/","title":"Example"},"https://other.example","not a url"]}"#,
        )
        .unwrap();
        let mut book = Book::default();
        let imported = import_from(&profile, &mut book).expect("import");
        assert_eq!(
            imported,
            Imported {
                servers: 2,
                sessions: 0
            }
        );
        assert_eq!(book.hosts[0].url, "https://chat.example.com");
        assert_eq!(book.active, "https://chat.example.com");
        let _ = std::fs::remove_dir_all(&profile);
        let _ = std::fs::remove_dir_all(&config);
    }
}
