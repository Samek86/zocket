//! Auto-update from GitHub releases (zocket-test-N pre-releases).
//!
//! Check at most once per 24 hours (persisted in `servers.json`), prompt
//! with a skip-this-version option, download the exe plus its `.sha256`
//! asset, verify the digest, then hand over to a batch script that waits
//! for this process to exit, replaces the exe, and relaunches it.

use serde_json::Value;
use sha2::{Digest, Sha256};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateInfo {
    pub tag: String,
    pub number: u64,
    pub exe_url: String,
    pub sha_url: String,
}

/// Build number baked in at release build time (`ZOCKET_BUILD_TAG=test-27`),
/// falling back to the exe file name (`zocket-test-27.exe`).
pub fn current_number() -> u64 {
    if let Some(tag) = option_env!("ZOCKET_BUILD_TAG") {
        if let Some(number) = parse_number(tag) {
            return number;
        }
    }
    std::env::current_exe()
        .ok()
        .and_then(|path| {
            path.file_name()
                .map(|name| name.to_string_lossy().into_owned())
        })
        .and_then(|name| parse_number(&name))
        .unwrap_or(0)
}

pub fn parse_number(text: &str) -> Option<u64> {
    let marker = "test-";
    let start = text.find(marker)? + marker.len();
    let digits: String = text[start..]
        .chars()
        .take_while(|ch| ch.is_ascii_digit())
        .collect();
    digits.parse().ok()
}

/// Highest `zocket-test-N` release newer than `current` that ships both
/// the exe and its `.sha256` asset. `skip` suppresses one tag.
pub fn pick(releases: &Value, current: u64, skip: &str) -> Option<UpdateInfo> {
    let mut best: Option<UpdateInfo> = None;
    for release in releases.as_array().into_iter().flatten() {
        let tag = release.get("tag_name").and_then(|v| v.as_str()).unwrap_or("");
        if tag == skip {
            continue;
        }
        let Some(number) = parse_number(tag) else {
            continue;
        };
        if number <= current || best.as_ref().is_some_and(|found| found.number >= number) {
            continue;
        }
        let assets = release.get("assets").and_then(|v| v.as_array());
        let find = |suffix: &str| {
            assets
                .into_iter()
                .flatten()
                .find(|asset| {
                    asset
                        .get("name")
                        .and_then(|v| v.as_str())
                        .is_some_and(|name| name.ends_with(suffix))
                })
                .and_then(|asset| asset.get("browser_download_url"))
                .and_then(|v| v.as_str())
                .map(str::to_string)
        };
        if let (Some(exe_url), Some(sha_url)) = (find(".exe"), find(".sha256")) {
            best = Some(UpdateInfo {
                tag: tag.to_string(),
                number,
                exe_url,
                sha_url,
            });
        }
    }
    best
}

pub fn check(skip: &str) -> Option<UpdateInfo> {
    let releases = zocket_protocol::public_json(
        "https://api.github.com",
        "/repos/Samek86/zocket/releases?per_page=20",
    )
    .ok()?;
    pick(&releases, current_number(), skip)
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Download, verify, and stage the replacement. Returns the batch script
/// path to launch before quitting.
pub fn install(info: &UpdateInfo) -> Result<std::path::PathBuf, String> {
    let exe = zocket_protocol::download_url(&info.exe_url, 200 * 1024 * 1024)
        .map_err(|err| err.to_string())?;
    let sha = zocket_protocol::download_url(&info.sha_url, 64 * 1024)
        .map_err(|err| err.to_string())?;
    let expected = String::from_utf8_lossy(&sha)
        .split_whitespace()
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    if expected.len() != 64 || sha256_hex(&exe) != expected {
        return Err("update checksum mismatch".into());
    }
    let current = std::env::current_exe().map_err(|err| err.to_string())?;
    let dir = current
        .parent()
        .ok_or("exe has no parent directory")?
        .to_path_buf();
    let staged = dir.join(format!("zocket-{}.exe.new", info.tag));
    std::fs::write(&staged, &exe).map_err(|err| err.to_string())?;
    let script = dir.join("zocket-update.bat");
    let body = format!(
        "@echo off\r\n\
         :wait\r\n\
         tasklist /FI \"PID eq {pid}\" | find \"{pid}\" >nul && (timeout /t 1 /nobreak >nul & goto wait)\r\n\
         move /y \"{staged}\" \"{current}\"\r\n\
         start \"\" \"{current}\"\r\n\
         del \"%~f0\"\r\n",
        pid = std::process::id(),
        staged = staged.display(),
        current = current.display(),
    );
    std::fs::write(&script, body).map_err(|err| err.to_string())?;
    Ok(script)
}

pub fn launch_script(script: &std::path::Path) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("cmd")
            .args(["/C", "start", "", "/min"])
            .arg(script)
            .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
            .spawn();
    }
    #[cfg(not(windows))]
    let _ = script;
}

#[cfg(test)]
mod tests {
    use super::{parse_number, pick, sha256_hex};
    use serde_json::json;

    #[test]
    fn picks_newest_release_with_exe_and_checksum() {
        let releases = json!([
            {"tag_name":"zocket-test-26","assets":[
                {"name":"zocket-test-26.exe","browser_download_url":"https://example/26.exe"},
                {"name":"zocket-test-26.exe.sha256","browser_download_url":"https://example/26.sha256"}]},
            {"tag_name":"zocket-test-28","assets":[
                {"name":"zocket-test-28.exe","browser_download_url":"https://example/28.exe"}]},
            {"tag_name":"zocket-test-27","assets":[
                {"name":"zocket-test-27.exe","browser_download_url":"https://example/27.exe"},
                {"name":"zocket-test-27.exe.sha256","browser_download_url":"https://example/27.sha256"}]}
        ]);
        let found = pick(&releases, 25, "").unwrap();
        assert_eq!(found.number, 27);
        assert!(pick(&releases, 27, "").is_none());
        assert!(pick(&releases, 25, "zocket-test-27").is_none_or(|f| f.number != 27));
        assert_eq!(parse_number("zocket-test-27.exe"), Some(27));
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
