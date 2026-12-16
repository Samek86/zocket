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
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(bytes) = std::fs::read(&path) {
        if bytes.len() == KEY_LEN {
            let mut key = [0u8; KEY_LEN];
            key.copy_from_slice(&bytes);
            return Some(key);
        }
    }
    let mut key = [0u8; KEY_LEN];
    OsRng.fill_bytes(&mut key);
    write_key(&path, &key).ok()?;
    Some(key)
}

#[cfg(not(windows))]
fn write_key(path: &std::path::Path, key: &[u8]) -> Result<(), ()> {
    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(path)
            .map_err(|_| ())?;
        file.write_all(key).map_err(|_| ())?;
        Ok(())
    }
    #[cfg(not(unix))]
    {
        std::fs::write(path, key).map_err(|_| ())
    }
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

    #[test]
    fn rejected_token_returns_to_a_prefilled_login_once() {
        let form = login_after_rejected_token("https://chat.example.com", "alice");
        assert_eq!(form.server, "https://chat.example.com");
        assert_eq!(form.username, "alice");
        assert!(form.password.is_empty());
        assert!(!form.retry);
    }
}
