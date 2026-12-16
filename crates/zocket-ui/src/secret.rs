//! Resume-token storage.
//!
//! Windows seals the token with DPAPI (`CryptProtectData`) for the current user
//! and stores the blob in `servers.json`. Other platforms seal it with
//! AES-256-GCM. The key lives in `token.key` inside the zocket config directory
//! (`ZOCKET_CONFIG`, `%APPDATA%\zocket`, or `~/.config/zocket`), mode `0600`
//! where the OS allows it. The JSON file never contains the token or a password.
//! A secret-service daemon is not required for that fallback.
//!
//! Tests pass a config directory override. They do not read a live keyring.

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::Engine;
use rand::rngs::OsRng;
use rand::RngCore;

const KEY_LEN: usize = 32;
const NONCE_LEN: usize = 12;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sealed {
    pub kind: String,
    pub blob: String,
}

/// Seal `token` for `servers.json`. The returned blob is not the token.
pub fn seal(token: &str) -> Option<Sealed> {
    if token.is_empty() {
        return None;
    }
    #[cfg(windows)]
    {
        let blob = dpapi_protect(token.as_bytes()).ok()?;
        Some(Sealed {
            kind: "dpapi".into(),
            blob: base64::engine::general_purpose::STANDARD.encode(blob),
        })
    }
    #[cfg(not(windows))]
    {
        let key = file_key()?;
        let blob = aes_seal(&key, token.as_bytes()).ok()?;
        Some(Sealed {
            kind: "file".into(),
            blob,
        })
    }
}

/// Open a blob produced by [`seal`]. Anything else, including a legacy
/// plaintext field, yields `None`.
pub fn open(kind: &str, blob: &str) -> Option<String> {
    if kind.is_empty() || blob.is_empty() {
        return None;
    }
    #[cfg(windows)]
    {
        if kind != "dpapi" {
            return None;
        }
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(blob)
            .ok()?;
        let plain = dpapi_unprotect(&bytes).ok()?;
        String::from_utf8(plain).ok()
    }
    #[cfg(not(windows))]
    {
        if kind != "file" {
            return None;
        }
        let key = file_key()?;
        let plain = aes_open(&key, blob).ok()?;
        String::from_utf8(plain).ok()
    }
}

#[cfg(not(windows))]
fn aes_seal(key: &[u8; KEY_LEN], plain: &[u8]) -> Result<String, ()> {
    let cipher = Aes256Gcm::new_from_slice(key).map_err(|_| ())?;
    let mut nonce = [0u8; NONCE_LEN];
    OsRng.fill_bytes(&mut nonce);
    let cipher_text = cipher
        .encrypt(Nonce::from_slice(&nonce), plain)
        .map_err(|_| ())?;
    let mut packed = Vec::with_capacity(NONCE_LEN + cipher_text.len());
    packed.extend_from_slice(&nonce);
    packed.extend_from_slice(&cipher_text);
    Ok(base64::engine::general_purpose::STANDARD.encode(packed))
}

#[cfg(not(windows))]
fn aes_open(key: &[u8; KEY_LEN], blob: &str) -> Result<Vec<u8>, ()> {
    let packed = base64::engine::general_purpose::STANDARD
        .decode(blob)
        .map_err(|_| ())?;
    if packed.len() <= NONCE_LEN {
        return Err(());
    }
    let (nonce, cipher_text) = packed.split_at(NONCE_LEN);
    let cipher = Aes256Gcm::new_from_slice(key).map_err(|_| ())?;
    cipher
        .decrypt(Nonce::from_slice(nonce), cipher_text)
        .map_err(|_| ())
}

#[cfg(not(windows))]
fn file_key() -> Option<[u8; KEY_LEN]> {
    let path = crate::hosts::config_dir().join("token.key");
    let Some(dir) = path.parent().map(|parent| parent.to_path_buf()) else {
        return None;
    };
    let _ = std::fs::create_dir_all(&dir);
    match std::fs::read(&path) {
        Ok(bytes) => {
            // A key that is already there is never rewritten. A short or long
            // file is left byte-for-byte so a partial write can be recovered
            // instead of silently orphaning every sealed token.
            tighten_mode(&path);
            if bytes.len() != KEY_LEN {
                return None;
            }
            let mut key = [0u8; KEY_LEN];
            key.copy_from_slice(&bytes);
            Some(key)
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => publish_key(&dir, &path),
        Err(_) => None,
    }
}

/// Best-effort `0600` on a key that already exists. Failure leaves the bytes alone.
#[cfg(all(not(windows), unix))]
fn tighten_mode(path: &std::path::Path) {
    use std::os::unix::fs::PermissionsExt;
    let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
}

#[cfg(all(not(windows), not(unix)))]
fn tighten_mode(_path: &std::path::Path) {}

/// Create `token.key` without truncating a file another process just claimed.
#[cfg(not(windows))]
fn publish_key(dir: &std::path::Path, path: &std::path::Path) -> Option<[u8; KEY_LEN]> {
    use std::sync::atomic::{AtomicU64, Ordering};
    let mut key = [0u8; KEY_LEN];
    OsRng.fill_bytes(&mut key);
    static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);
    let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = dir.join(format!(".token.key.tmp-{}-{seq}", std::process::id()));
    if write_new(&tmp, &key).is_err() {
        let _ = std::fs::remove_file(&tmp);
        return None;
    }
    match std::fs::hard_link(&tmp, path) {
        Ok(()) => {
            let _ = std::fs::remove_file(&tmp);
            Some(key)
        }
        Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
            // Another process published token.key between our read and the link.
            let _ = std::fs::remove_file(&tmp);
            read_settled_key(path)
        }
        Err(_) => {
            // hard_link is not available here. Claim the final name directly.
            let _ = std::fs::remove_file(&tmp);
            match write_new(path, &key) {
                Ok(()) => Some(key),
                Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => read_settled_key(path),
                Err(_) => None,
            }
        }
    }
}

/// Read the key that won the race. A short file is retried briefly in case the
/// winner's write is not visible yet, then left untouched.
#[cfg(not(windows))]
fn read_settled_key(path: &std::path::Path) -> Option<[u8; KEY_LEN]> {
    const TRIES: usize = 5;
    for attempt in 0..TRIES {
        match std::fs::read(path) {
            Ok(bytes) if bytes.len() == KEY_LEN => {
                tighten_mode(path);
                let mut key = [0u8; KEY_LEN];
                key.copy_from_slice(&bytes);
                return Some(key);
            }
            Ok(_) if attempt + 1 < TRIES => {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            Ok(_) => return None,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound && attempt + 1 < TRIES => {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            Err(_) => return None,
        }
    }
    None
}

/// `create_new` plus a full write and sync. A partial file we created is removed
/// so a short `token.key` is not stuck in place (that length is never replaced).
/// An `AlreadyExists` error does not remove anything: that file is not ours.
#[cfg(not(windows))]
fn write_new(path: &std::path::Path, key: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut file = open_new(path)?;
    let result = file.write_all(key).and_then(|_| file.sync_all());
    if result.is_err() {
        drop(file);
        let _ = std::fs::remove_file(path);
    }
    result
}

#[cfg(all(not(windows), unix))]
fn open_new(path: &std::path::Path) -> std::io::Result<std::fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
}

#[cfg(all(not(windows), not(unix)))]
fn open_new(path: &std::path::Path) -> std::io::Result<std::fs::File> {
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
}

#[cfg(windows)]
fn dpapi_protect(plain: &[u8]) -> Result<Vec<u8>, String> {
    use windows::Win32::Foundation::{LocalFree, HLOCAL};
    use windows::Win32::Security::Cryptography::{CryptProtectData, CRYPT_INTEGER_BLOB};
    unsafe {
        let mut input = CRYPT_INTEGER_BLOB {
            cbData: plain.len() as u32,
            pbData: plain.as_ptr() as *mut u8,
        };
        let mut output = CRYPT_INTEGER_BLOB::default();
        CryptProtectData(
            &input,
            windows::core::PCWSTR::null(),
            None,
            None,
            None,
            0,
            &mut output,
        )
        .map_err(|err| err.to_string())?;
        if output.pbData.is_null() || output.cbData == 0 {
            return Err("dpapi returned an empty blob".into());
        }
        let bytes = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        let _ = LocalFree(HLOCAL(output.pbData as *mut core::ffi::c_void));
        Ok(bytes)
    }
}

/// Unseal a DPAPI blob made for the current user. The official-client
/// import uses this for `safeStorage` keys and bare DPAPI tokens; the
/// result is re-sealed through [`seal`] before it is stored.
#[cfg(windows)]
pub(crate) fn dpapi_unprotect_bytes(blob: &[u8]) -> Option<Vec<u8>> {
    dpapi_unprotect(blob).ok()
}

#[cfg(windows)]
fn dpapi_unprotect(blob: &[u8]) -> Result<Vec<u8>, String> {
    use windows::Win32::Foundation::{LocalFree, HLOCAL};
    use windows::Win32::Security::Cryptography::{CryptUnprotectData, CRYPT_INTEGER_BLOB};
    unsafe {
        let mut input = CRYPT_INTEGER_BLOB {
            cbData: blob.len() as u32,
            pbData: blob.as_ptr() as *mut u8,
        };
        let mut output = CRYPT_INTEGER_BLOB::default();
        CryptUnprotectData(&input, None, None, None, None, 0, &mut output)
            .map_err(|err| err.to_string())?;
        if output.pbData.is_null() || output.cbData == 0 {
            return Err("dpapi returned an empty blob".into());
        }
        let bytes = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        let _ = LocalFree(HLOCAL(output.pbData as *mut core::ffi::c_void));
        Ok(bytes)
    }
}

/// What the login card shows after a stored token is rejected. One attempt,
/// then the form, with the password left empty.
pub struct LoginForm {
    pub server: String,
    pub username: String,
    pub password: String,
    pub retry: bool,
}

pub fn login_after_rejected_token(server: &str, username: &str) -> LoginForm {
    LoginForm {
        server: server.to_string(),
        username: username.to_string(),
        password: String::new(),
        retry: false,
    }
}

#[cfg(test)]
mod tests {
    use super::{login_after_rejected_token, open, seal};

    #[test]
    fn sealed_token_round_trips_and_is_not_plaintext() {
        let dir = std::env::temp_dir().join(format!(
            "zocket-secret-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let _guard = crate::hosts::override_config_dir(&dir);
        let token = "test-resume-token";
        let sealed = seal(token).expect("seal");
        assert_ne!(sealed.blob, token);
        assert!(!sealed.blob.contains(token));
        assert_eq!(open(&sealed.kind, &sealed.blob).as_deref(), Some(token));
        assert!(open("plain", token).is_none());
        assert!(open(&sealed.kind, "aaaa").is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn temp_config(label: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "zocket-secret-{label}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    // Windows seals with DPAPI and never reads token.key.
    #[cfg(not(windows))]
    #[test]
    fn bad_length_token_key_is_left_byte_identical() {
        let dir = temp_config("short");
        let _guard = crate::hosts::override_config_dir(&dir);
        let path = dir.join("token.key");
        let junk = b"not-a-32-byte-key";
        std::fs::write(&path, junk).unwrap();
        assert!(seal("resume-token").is_none());
        assert_eq!(std::fs::read(&path).unwrap(), junk);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(not(windows))]
    #[test]
    fn existing_key_is_reused_and_the_file_is_unchanged() {
        let dir = temp_config("reuse");
        let _guard = crate::hosts::override_config_dir(&dir);
        let path = dir.join("token.key");
        let key = [0xABu8; 32];
        std::fs::write(&path, key).unwrap();
        let sealed = seal("resume-token").expect("seal");
        assert_eq!(std::fs::read(&path).unwrap(), key);
        assert_eq!(open(&sealed.kind, &sealed.blob).as_deref(), Some("resume-token"));
        assert_eq!(std::fs::read(&path).unwrap(), key);
        let names: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(names, vec![std::ffi::OsString::from("token.key")]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejected_token_returns_to_a_prefilled_login_once() {
        let form = login_after_rejected_token("https://chat.example.com", "alice");
        assert_eq!(form.server, "https://chat.example.com");
        assert_eq!(form.username, "alice");
        assert!(form.password.is_empty());
        assert!(!form.retry);
    }
}
