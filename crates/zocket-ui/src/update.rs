//! Auto-update from GitHub releases: stable `vX.Y.Z` releases and
//! `zocket-test-N` pre-releases.
//!
//! On Windows the GitHub API check and the exe/checksum downloads go
//! through the WinRT `HttpClient`, which honours the system proxy
//! (including PAC/WPAD and integrated proxy authentication) and the
//! Windows certificate store — the company proxy that blocks the
//! reqwest/rustls path is exactly what this is for, the same approach
//! ScrollPocket2's `net.rs` and Tetra's WinHTTP updater take. The
//! existing reqwest download stays as the non-Windows path and as a
//! fallback when the WinRT request itself fails.
//!
//! A stable release is newer than every test build of the same (or an
//! older) version line, so a `zocket-test-43` install is offered
//! `v0.1.0`, and a `v0.1.0` install is never offered a test build of
//! that line again. Test builds belong to the crate version line:
//! with `Cargo.toml` at 0.1.0, `zocket-test-44` is `0.1.0-test.44`.
//!
//! Check on every startup (after a short delay),
//! prompt with a skip-this-version option, download the exe plus its
//! `.sha256` asset, verify size/MZ/digest, then hand over to a batch
//! script that waits for this process to exit, installs the update as
//! `Zocket.Chat.exe` in the same folder (deleting a differently named
//! old exe only after the replacement succeeded), and relaunches it.

use serde_json::Value;
use sha2::{Digest, Sha256};

/// The exe name every update lands as, whatever the running exe or the
/// release asset was called.
pub const EXE_NAME: &str = "Zocket.Chat.exe";
const RELEASES_API: &str = "https://api.github.com/repos/Samek86/zocket/releases?per_page=100";
const ASSET_PREFIX: &str = "https://github.com/Samek86/zocket/releases/download/";
const API_CAP: usize = 16 * 1024 * 1024;
const EXE_CAP: usize = 200 * 1024 * 1024;
const SHA_CAP: usize = 64 * 1024;

/// A `major.minor.patch` version.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(pub [u64; 3]);

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.0[0], self.0[1], self.0[2])
    }
}

/// The crate version: the line test builds belong to, and the formal
/// version when no build tag says otherwise.
pub fn base_version() -> Version {
    parse_version(env!("CARGO_PKG_VERSION")).unwrap_or(Version([0, 1, 0]))
}

/// `v0.1.0` / `0.1.0`, exactly three numeric parts, no suffix.
pub fn parse_version(text: &str) -> Option<Version> {
    let text = text.trim();
    let text = text.strip_prefix(['v', 'V']).unwrap_or(text);
    let mut parts = text.split('.');
    let version = Version([
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
    ]);
    parts.next().is_none().then_some(version)
}

/// Where a build or a release sits in update order. Field order is the
/// comparison: version first, then stable over test, then the test
/// number — so `0.1.0` > `0.1.0-test.999` > `0.1.0-test.43`, and a
/// test build of the next line (`0.1.1-test.50`, once the crate
/// version moves) is newer than the `0.1.0` stable.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Rank {
    pub version: Version,
    pub stable: bool,
    pub number: u64,
}

impl Rank {
    pub fn stable(version: Version) -> Rank {
        Rank {
            version,
            stable: true,
            number: 0,
        }
    }

    pub fn test(version: Version, number: u64) -> Rank {
        Rank {
            version,
            stable: false,
            number,
        }
    }

    /// `0.1.0` for a stable, `0.1.0-test.43` for a test build.
    pub fn display(&self) -> String {
        if self.stable {
            self.version.to_string()
        } else {
            format!("{}-test.{}", self.version, self.number)
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateInfo {
    pub tag: String,
    /// Display version: `0.1.0` (stable) or `0.1.0-test.44`.
    pub version: String,
    pub rank: Rank,
    /// Test number, 0 for a stable release.
    pub number: u64,
    pub exe_url: String,
    pub sha_url: String,
    /// Asset file name the checksum sidecar may name.
    pub exe_name: String,
    /// Asset size from the API, 0 when the API did not say.
    pub exe_size: u64,
    /// Release-notes body from the API (Markdown), for the dialog's
    /// 今回の変更 summary. Empty when the release has no notes.
    pub notes: String,
}

/// The update dialog's notes summary: up to four bullet lines from
/// the release-notes Markdown, markers stripped, each line capped
/// with an ellipsis so the card never grows past the mockup. Plain
/// paragraphs count when a release has no bullets; headings, code
/// fences and the checksum/asset boilerplate do not.
pub fn notes_summary(body: &str) -> Vec<String> {
    let clean = |line: &str| {
        line.trim()
            .trim_start_matches(['-', '*', '+'])
            .trim()
            .replace("**", "")
            .replace('`', "")
    };
    let mut bullets: Vec<String> = Vec::new();
    let mut plain: Vec<String> = Vec::new();
    let mut fenced = false;
    for raw in body.lines() {
        let line = raw.trim();
        if line.starts_with("```") {
            fenced = !fenced;
            continue;
        }
        if fenced || line.is_empty() || line.starts_with('#') {
            continue;
        }
        let lower = line.to_ascii_lowercase();
        if lower.contains("sha-256") || lower.contains("sha256") || lower.contains(".exe") {
            continue;
        }
        if line.starts_with(['-', '*', '+']) && line[1..].starts_with(' ') {
            bullets.push(clean(line));
        } else {
            plain.push(clean(line));
        }
    }
    let mut lines = if bullets.is_empty() { plain } else { bullets };
    let truncated = lines.len() > 4;
    lines.truncate(4);
    for line in &mut lines {
        if line.chars().count() > 42 {
            *line = format!("{}…", line.chars().take(41).collect::<String>());
        }
    }
    if truncated {
        if let Some(last) = lines.last_mut() {
            if !last.ends_with('…') {
                last.push('…');
            }
        }
    }
    lines
}

/// The test number inside `zocket-test-43`, `test-43`, or a file name
/// like `zocket-test-43.exe`.
pub fn parse_number(text: &str) -> Option<u64> {
    let start = text.find("test-")? + "test-".len();
    let digits: String = text[start..]
        .chars()
        .take_while(|ch| ch.is_ascii_digit())
        .collect();
    digits.parse().ok()
}

/// A release tag's rank: `v0.1.0` stable, `zocket-test-43` a test
/// build of the current version line. Anything else is not an update.
fn tag_rank(tag: &str) -> Option<Rank> {
    if let Some(version) = parse_version(tag) {
        return Some(Rank::stable(version));
    }
    let number = tag
        .strip_prefix("zocket-test-")
        .or_else(|| tag.strip_prefix("test-"))?;
    if number.is_empty() || !number.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some(Rank::test(base_version(), number.parse().ok()?))
}

/// This build's rank from its baked tag (`ZOCKET_BUILD_TAG=v0.1.0` or
/// `zocket-test-43` at release build time) or, failing that, the exe
/// file name (`zocket-test-43.exe`). A build with neither is the
/// formal crate version. The tag wins over the file name: an updated
/// test build is renamed to `Zocket.Chat.exe`, so the name alone
/// cannot tell it from the formal release.
fn rank_for(tag: Option<&str>, file_name: Option<&str>) -> Rank {
    if let Some(tag) = tag.map(str::trim).filter(|tag| !tag.is_empty()) {
        if let Some(rank) = tag_rank(tag) {
            return rank;
        }
        if let Some(number) = parse_number(tag) {
            return Rank::test(base_version(), number);
        }
    }
    if let Some(number) = file_name.and_then(parse_number) {
        return Rank::test(base_version(), number);
    }
    Rank::stable(base_version())
}

fn current_file_name() -> Option<String> {
    std::env::current_exe().ok().and_then(|path| {
        path.file_name()
            .map(|name| name.to_string_lossy().into_owned())
    })
}

pub fn current_rank() -> Rank {
    rank_for(
        option_env!("ZOCKET_BUILD_TAG"),
        current_file_name().as_deref(),
    )
}

/// About-dialog version: `0.1.0` for the formal build,
/// `0.1.0-test.43` for a test build (by tag or by file name).
pub fn display_version() -> String {
    current_rank().display()
}

#[cfg(test)]
fn display_version_for(tag: Option<&str>, file_name: Option<&str>) -> String {
    rank_for(tag, file_name).display()
}

/// The newest release newer than `current` that ships both an exe and
/// its `.sha256` asset. `Zocket.Chat.exe` (and its sidecar) is the
/// preferred asset; a differently named exe (`zocket-test-43.exe`)
/// still counts, with its own `<name>.sha256` preferred as sidecar.
/// Drafts never count, and a stable tag marked pre-release is not a
/// stable release. `skip` suppresses one tag.
pub fn pick(releases: &Value, current: Rank, skip: &str) -> Option<UpdateInfo> {
    let mut best: Option<UpdateInfo> = None;
    for release in releases.as_array().into_iter().flatten() {
        let tag = release
            .get("tag_name")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        if tag == skip || release.get("draft").and_then(|v| v.as_bool()) == Some(true) {
            continue;
        }
        let Some(rank) = tag_rank(tag) else {
            continue;
        };
        if rank.stable && release.get("prerelease").and_then(|v| v.as_bool()) == Some(true) {
            continue;
        }
        if rank <= current || best.as_ref().is_some_and(|found| found.rank >= rank) {
            continue;
        }
        let assets: Vec<&Value> = release
            .get("assets")
            .and_then(|v| v.as_array())
            .map(|assets| assets.iter().collect())
            .unwrap_or_default();
        let asset = |name: &str| {
            assets
                .iter()
                .find(|asset| asset.get("name").and_then(|v| v.as_str()) == Some(name))
        };
        let exe = asset(EXE_NAME).or_else(|| {
            assets.iter().find(|asset| {
                asset
                    .get("name")
                    .and_then(|v| v.as_str())
                    .is_some_and(|name| name.to_ascii_lowercase().ends_with(".exe"))
            })
        });
        let Some(exe) = exe else { continue };
        let exe_name = exe
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or(EXE_NAME)
            .to_string();
        let sha = asset(&format!("{exe_name}.sha256"))
            .or_else(|| asset(&format!("{EXE_NAME}.sha256")))
            .or_else(|| {
                assets.iter().find(|asset| {
                    asset
                        .get("name")
                        .and_then(|v| v.as_str())
                        .is_some_and(|name| name.to_ascii_lowercase().ends_with(".sha256"))
                })
            });
        let Some(sha) = sha else { continue };
        let url = |asset: &Value| {
            asset
                .get("browser_download_url")
                .and_then(|v| v.as_str())
                .filter(|url| url.starts_with(ASSET_PREFIX))
                .map(str::to_string)
        };
        if let (Some(exe_url), Some(sha_url)) = (url(exe), url(sha)) {
            best = Some(UpdateInfo {
                tag: tag.to_string(),
                version: rank.display(),
                rank,
                number: rank.number,
                exe_url,
                sha_url,
                exe_name,
                exe_size: exe.get("size").and_then(|v| v.as_u64()).unwrap_or(0),
                notes: release
                    .get("body")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
            });
        }
    }
    best
}

pub fn check(skip: &str) -> Option<UpdateInfo> {
    check_detailed(skip).ok().flatten()
}

/// Like [`check`], but a manual check can tell "up to date" apart from
/// "the check itself failed".
pub fn check_detailed(skip: &str) -> Result<Option<UpdateInfo>, String> {
    let bytes = fetch_bytes(RELEASES_API, API_CAP, 30)?;
    let releases: Value =
        serde_json::from_slice(&bytes).map_err(|err| format!("update list: {err}"))?;
    Ok(pick(&releases, current_rank(), skip))
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// A checksum sidecar: 64 hex digits, optionally followed by the exe
/// name it belongs to (`"<hex>  Zocket.Chat.exe"`).
fn parse_checksum(text: &str, exe_name: &str) -> Option<String> {
    let mut parts = text.split_whitespace();
    let hex = parts.next()?;
    if hex.len() != 64 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    match parts.next() {
        None => {}
        Some(name)
            if (name.trim_start_matches('*') == exe_name
                || name.trim_start_matches('*') == EXE_NAME)
                && parts.next().is_none() => {}
        _ => return None,
    }
    Some(hex.to_ascii_lowercase())
}

/// Everything that can be checked before the file lands on disk: a
/// proxy sign-in page served as 200 fails here even if it got past
/// the host check.
fn verify_download(bytes: &[u8], info: &UpdateInfo, checksum_text: &str) -> Result<(), String> {
    if bytes.is_empty() {
        return Err("downloaded update is empty".into());
    }
    if !bytes.starts_with(b"MZ") {
        return Err("downloaded update is not an exe".into());
    }
    if info.exe_size != 0 && bytes.len() as u64 != info.exe_size {
        return Err("downloaded update size does not match the release".into());
    }
    let expected =
        parse_checksum(checksum_text, &info.exe_name).ok_or("update checksum could not be read")?;
    if sha256_hex(bytes) != expected {
        return Err("update checksum mismatch".into());
    }
    Ok(())
}

/// Download, verify, and stage the replacement. Returns the batch
/// script path to launch before quitting.
pub fn log_update(message: &str) {
    let dir = std::env::var_os("ZOCKET_CONFIG")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    use std::io::Write;
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join("update.log"))
    {
        let _ = writeln!(file, "{message}");
    }
}

pub fn install(info: &UpdateInfo) -> Result<std::path::PathBuf, String> {
    log_update(&format!("install {} from {}", info.tag, info.exe_url));
    // The sidecar first: it is tiny, so a blocked download fails fast.
    let sha = fetch_bytes(&info.sha_url, SHA_CAP, 60).inspect_err(|err| {
        log_update(&format!("checksum download failed: {err}"));
    })?;
    log_update(&format!("checksum downloaded: {} bytes", sha.len()));
    let exe = fetch_bytes(&info.exe_url, EXE_CAP, 300).inspect_err(|err| {
        log_update(&format!("exe download failed: {err}"));
    })?;
    log_update(&format!("exe downloaded: {} bytes", exe.len()));
    verify_download(&exe, info, &String::from_utf8_lossy(&sha)).inspect_err(|err| {
        log_update(&format!("verify failed: {err}"));
    })?;
    log_update("verified");

    let current = std::env::current_exe().map_err(|err| err.to_string())?;
    let dir = current
        .parent()
        .ok_or("exe has no parent directory")?
        .to_path_buf();
    let dest = dir.join(EXE_NAME);
    let staged = dir.join(format!(".Zocket.Chat.update-{}.tmp", std::process::id()));
    let staged_write = (|| -> std::io::Result<()> {
        use std::io::Write;
        let mut file = std::fs::File::create(&staged)?;
        file.write_all(&exe)?;
        file.sync_all()
    })();
    if let Err(err) = staged_write {
        let _ = std::fs::remove_file(&staged);
        return Err(format!("cannot stage update: {err}"));
    }
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let script =
        std::env::temp_dir().join(format!("zocket-update-{}-{stamp}.bat", std::process::id()));
    let body = build_replace_bat(&current, &dest, &staged, &script, std::process::id());
    if let Err(err) = std::fs::write(&script, body) {
        let _ = std::fs::remove_file(&staged);
        return Err(format!("cannot write update script: {err}"));
    }
    Ok(script)
}

/// The replace batch: wait (bounded) for this process to exit, move
/// the staged exe onto `Zocket.Chat.exe` retrying while the old exe
/// is still locked, delete a differently named old exe only after
/// that succeeded, and relaunch. A failed move relaunches the old
/// exe and cleans the staged file up. A name that differs only in
/// case gets a case-only rename, since moving over it would keep the
/// old capitalisation.
fn build_replace_bat(
    current: &std::path::Path,
    dest: &std::path::Path,
    staged: &std::path::Path,
    script: &std::path::Path,
    pid: u32,
) -> String {
    let q = |path: &std::path::Path| escape_bat_path(&path.to_string_lossy());
    let (current, dest, staged, script) = (q(current), q(dest), q(staged), q(script));
    let current_name = current
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or_default()
        .to_string();
    let same_dest = current_name.eq_ignore_ascii_case(EXE_NAME);
    let case_only = same_dest && current_name != EXE_NAME;
    let mut text = String::new();
    text.push_str("@echo off\r\n");
    text.push_str("chcp 65001 > nul\r\n");
    // Wait for the app to quit and release its exe (at most ~2 min;
    // the move retries below are the real lock check).
    text.push_str("set /a tries=0\r\n");
    text.push_str(":wait\r\n");
    text.push_str(&format!(
        "tasklist /FI \"PID eq {pid}\" 2>nul | find \"{pid}\" >nul || goto move\r\n"
    ));
    text.push_str("set /a tries+=1\r\n");
    text.push_str("if %tries% GEQ 120 goto move\r\n");
    text.push_str("timeout /t 1 /nobreak >nul\r\n");
    text.push_str("goto wait\r\n");
    text.push_str(":move\r\n");
    text.push_str("set /a tries=0\r\n");
    text.push_str(":retry\r\n");
    text.push_str(&format!("move /y \"{staged}\" \"{dest}\" >nul 2>&1\r\n"));
    text.push_str("if not errorlevel 1 goto done\r\n");
    text.push_str("set /a tries+=1\r\n");
    text.push_str("if %tries% GEQ 60 goto failed\r\n");
    text.push_str("timeout /t 1 /nobreak >nul\r\n");
    text.push_str("goto retry\r\n");
    text.push_str(":failed\r\n");
    text.push_str(&format!("del /F \"{staged}\" >nul 2>&1\r\n"));
    text.push_str(&format!("start \"\" \"{current}\"\r\n"));
    text.push_str(&format!("del \"{script}\"\r\n"));
    text.push_str("exit /b 1\r\n");
    text.push_str(":done\r\n");
    if case_only {
        text.push_str(&format!("ren \"{dest}\" \"{EXE_NAME}\" >nul 2>&1\r\n"));
    } else if !same_dest {
        text.push_str(&format!("del /F \"{current}\" >nul 2>&1\r\n"));
    }
    text.push_str(&format!("start \"\" \"{dest}\"\r\n"));
    text.push_str(&format!("del \"{script}\"\r\n"));
    text
}

/// A path inside a quoted batch string: `%` would start a variable.
fn escape_bat_path(path: &str) -> String {
    path.replace('%', "%%").replace('"', "")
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

/// One capped https GET. Windows goes through the WinRT `HttpClient`
/// (system proxy + certificate store) and falls back to reqwest when
/// that request fails; other platforms use reqwest directly.
fn fetch_bytes(url: &str, cap: usize, timeout_secs: u64) -> Result<Vec<u8>, String> {
    if !url.starts_with("https://") {
        return Err("update URL must be https".into());
    }
    #[cfg(windows)]
    {
        match winrt::fetch(url, cap, timeout_secs) {
            Ok(bytes) => return Ok(bytes),
            Err(winrt_err) => {
                return zocket_protocol::download_url(url, cap).map_err(|err| {
                    format!("system-proxy download failed ({winrt_err}); fallback: {err}")
                });
            }
        }
    }
    #[cfg(not(windows))]
    {
        let _ = timeout_secs;
        zocket_protocol::download_url(url, cap).map_err(|err| err.to_string())
    }
}

/// Whether a redirect may land on `host`: GitHub itself and its asset
/// storage. A company proxy's sign-in page lands elsewhere, which is
/// how it is told apart from the real answer.
#[cfg(any(windows, test))]
fn allowed_host(host: &str) -> bool {
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    host == "github.com"
        || host.ends_with(".github.com")
        || host == "githubusercontent.com"
        || host.ends_with(".githubusercontent.com")
}

#[cfg(windows)]
mod winrt {
    use std::time::{Duration, Instant};

    use windows::core::HSTRING;
    use windows::Foundation::{AsyncStatus, Uri};
    use windows::Storage::Streams::DataReader;
    use windows::Web::Http::Filters::{
        HttpBaseProtocolFilter, HttpCacheReadBehavior, HttpCacheWriteBehavior,
        HttpCookieUsageBehavior,
    };
    use windows::Web::Http::{HttpClient, HttpCompletionOption};
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

    use super::{allowed_host, display_version};


    /// A capped GET through the system proxy and certificate store,
    /// following redirects, with an overall deadline.
    pub fn fetch(url: &str, cap: usize, timeout_secs: u64) -> Result<Vec<u8>, String> {
        // The check/install background threads are not COM-initialised.
        // MTA so the async completions need no message pumping; an
        // already-initialised thread (changed-mode error) is fine.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let deadline = Instant::now() + Duration::from_secs(timeout_secs);
        let client = client()?;
        let uri = Uri::CreateUri(&HSTRING::from(url)).map_err(|err| err.to_string())?;
        // Headers first: the body is read below, a piece at a time,
        // so the cap is enforced while streaming, not after.
        let op = client
            .GetWithOptionAsync(&uri, HttpCompletionOption::ResponseHeadersRead)
            .map_err(|err| err.to_string())?;
        wait(
            || op.Status(),
            || {
                let _ = op.Cancel();
            },
            deadline,
        )?;
        let resp = op.GetResults().map_err(|err| err.to_string())?;
        let status = resp.StatusCode().map(|code| code.0).unwrap_or(0);
        if !(200..300).contains(&status) {
            return Err(format!("HTTP {status}"));
        }
        // Where redirects landed: a proxy sign-in page is not GitHub.
        let host = resp
            .RequestMessage()
            .and_then(|request| request.RequestUri())
            .and_then(|uri| uri.Host())
            .map(|host| host.to_string_lossy())
            .unwrap_or_default();
        if !allowed_host(&host) {
            return Err(format!("redirected to unexpected host {host}"));
        }
        let content = resp.Content().map_err(|err| err.to_string())?;
        if let Ok(length) = content
            .Headers()
            .and_then(|headers| headers.ContentLength())
        {
            if let Ok(length) = length.Value() {
                if length > cap as u64 {
                    return Err("update download is too large".into());
                }
            }
        }
        let op = content
            .ReadAsBufferAsync()
            .map_err(|err| err.to_string())?;
        wait(
            || op.Status(),
            || {
                let _ = op.Cancel();
            },
            deadline,
        )?;
        let buffer = op.GetResults().map_err(|err| err.to_string())?;
        let length = buffer.Length().map_err(|err| err.to_string())? as usize;
        if length > cap {
            return Err("update download is too large".into());
        }
        let reader = DataReader::FromBuffer(&buffer).map_err(|err| err.to_string())?;
        let mut out = vec![0u8; length];
        if length > 0 {
            reader
                .ReadBytes(&mut out)
                .map_err(|err| err.to_string())?;
        }
        Ok(out)
    }

    fn client() -> Result<HttpClient, String> {
        let filter = HttpBaseProtocolFilter::new().map_err(|err| err.to_string())?;
        let set = |result: windows::core::Result<()>| result.map_err(|err| err.to_string());
        set(filter.SetAllowUI(false))?;
        // The company proxy, when there is one, is the way out.
        set(filter.SetUseProxy(true))?;
        set(filter.SetAllowAutoRedirect(true))?;
        // Identity answers are asked for: Windows' own unpacking is
        // one more way for a proxy's compressed answer to fail, and
        // an exe does not compress usefully anyway.
        set(filter.SetAutomaticDecompression(false))?;
        set(filter.SetCookieUsageBehavior(HttpCookieUsageBehavior::NoCookies))?;
        let cache = filter.CacheControl().map_err(|err| err.to_string())?;
        set(cache.SetReadBehavior(HttpCacheReadBehavior::NoCache))?;
        set(cache.SetWriteBehavior(HttpCacheWriteBehavior::NoCache))?;
        let client = HttpClient::Create(&filter).map_err(|err| err.to_string())?;
        let headers = client
            .DefaultRequestHeaders()
            .map_err(|err| err.to_string())?;
        // GitHub's API refuses requests without a User-Agent.
        let agent = format!("Zocket.Chat/{}", display_version());
        let _ = headers
            .UserAgent()
            .and_then(|values| values.TryParseAdd(&HSTRING::from(agent.as_str())));
        let _ = headers
            .Accept()
            .and_then(|values| values.TryParseAdd(&HSTRING::from("application/vnd.github+json")));
        Ok(client)
    }

    /// Block until an async operation leaves `Started`, cancelling it
    /// at the deadline. `windows` 0.58's `.get()` has no timeout, and
    /// a stalled proxy must not hang the update forever.
    fn wait(
        status: impl Fn() -> windows::core::Result<AsyncStatus>,
        cancel: impl Fn(),
        deadline: Instant,
    ) -> Result<(), String> {
        loop {
            match status() {
                Ok(AsyncStatus::Started) => {}
                Ok(_) => return Ok(()),
                Err(err) => return Err(err.to_string()),
            }
            if Instant::now() >= deadline {
                cancel();
                return Err("update download timed out".into());
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn release(tag: &str, prerelease: bool, assets: serde_json::Value) -> serde_json::Value {
        json!({
            "tag_name": tag,
            "draft": false,
            "prerelease": prerelease,
            "assets": assets,
        })
    }

    fn asset(tag: &str, name: &str, size: u64) -> serde_json::Value {
        json!({
            "name": name,
            "size": size,
            "browser_download_url": format!(
                "https://github.com/Samek86/zocket/releases/download/{tag}/{name}"
            ),
        })
    }

    fn test_assets(tag: &str) -> serde_json::Value {
        json!([
            asset(tag, &format!("{tag}.exe"), 1234),
            asset(tag, &format!("{tag}.exe.sha256"), 85),
        ])
    }

    fn stable_assets(tag: &str) -> serde_json::Value {
        json!([
            asset(tag, "Zocket.Chat.exe", 5678),
            asset(tag, "Zocket.Chat.exe.sha256", 85),
        ])
    }

    #[test]
    fn stable_is_newer_than_every_test_build_of_its_line() {
        let base = base_version();
        let stable_tag = format!("v{base}");
        let releases = json!([
            release("zocket-test-44", true, test_assets("zocket-test-44")),
            release(&stable_tag, false, stable_assets(&stable_tag)),
            release("zocket-test-43", true, test_assets("zocket-test-43")),
        ]);
        // A test install is offered the stable, not the next test.
        let found = pick(&releases, Rank::test(base, 43), "").unwrap();
        assert_eq!(found.tag, stable_tag);
        assert_eq!(found.version, format!("{base}"));
        assert_eq!(found.exe_name, "Zocket.Chat.exe");
        assert_eq!(found.exe_size, 5678);
        // The stable install is offered neither the test builds nor
        // itself again.
        assert!(pick(&releases, Rank::stable(base), "").is_none());
        // Skipping the stable falls back to the newest test build.
        let found = pick(&releases, Rank::test(base, 43), &stable_tag).unwrap();
        assert_eq!(found.tag, "zocket-test-44");
        assert_eq!(found.version, format!("{base}-test.44"));
        assert_eq!(found.number, 44);
    }

    #[test]
    fn picks_newest_test_release_with_exe_and_checksum() {
        let base = base_version();
        let releases = json!([
            release("zocket-test-26", true, test_assets("zocket-test-26")),
            // No checksum sidecar: never offered.
            release(
                "zocket-test-28",
                true,
                json!([asset("zocket-test-28", "zocket-test-28.exe", 1)]),
            ),
            release("zocket-test-27", true, test_assets("zocket-test-27")),
        ]);
        let found = pick(&releases, Rank::test(base, 25), "").unwrap();
        assert_eq!(found.number, 27);
        assert!(pick(&releases, Rank::test(base, 27), "").is_none());
        assert!(pick(&releases, Rank::test(base, 25), "zocket-test-27")
            .is_none_or(|found| found.number != 27));
        assert_eq!(parse_number("zocket-test-27.exe"), Some(27));
    }

    #[test]
    fn zocket_chat_asset_is_preferred_and_urls_are_checked() {
        let base = base_version();
        // Both asset namings in one release: Zocket.Chat.exe wins.
        let mut assets = test_assets("zocket-test-44").as_array().unwrap().clone();
        assets.extend(stable_assets("zocket-test-44").as_array().unwrap().clone());
        let releases = json!([release("zocket-test-44", true, json!(assets))]);
        let found = pick(&releases, Rank::test(base, 43), "").unwrap();
        assert_eq!(found.exe_name, "Zocket.Chat.exe");
        assert!(found.sha_url.ends_with("Zocket.Chat.exe.sha256"));
        // A foreign download URL is refused, as are drafts and a
        // stable tag still marked pre-release.
        let foreign = json!([release(
            "v0.1.0",
            false,
            json!([
                {"name": "Zocket.Chat.exe", "size": 1,
                 "browser_download_url": "https://evil.example/Zocket.Chat.exe"},
                asset("v0.1.0", "Zocket.Chat.exe.sha256", 85),
            ]),
        )]);
        assert!(pick(&foreign, Rank::test(base, 43), "").is_none());
        let mut draft = release("v0.1.0", false, stable_assets("v0.1.0"));
        draft["draft"] = json!(true);
        assert!(pick(&json!([draft]), Rank::test(base, 43), "").is_none());
        let prerelease = json!([release("v0.1.0", true, stable_assets("v0.1.0"))]);
        assert!(pick(&prerelease, Rank::test(base, 43), "").is_none());
        // A newer stable line beats everything older.
        let newer = json!([
            release("v0.1.0", false, stable_assets("v0.1.0")),
            release("v0.2.0", false, stable_assets("v0.2.0")),
        ]);
        let found = pick(&newer, Rank::stable(base), "").unwrap();
        assert_eq!(found.version, "0.2.0");
    }

    #[test]
    fn display_version_is_formal_or_test() {
        let base = format!("{}", base_version());
        assert_eq!(display_version_for(Some(&format!("v{base}")), None), base);
        assert_eq!(display_version_for(Some(&base), None), base);
        assert_eq!(
            display_version_for(Some("zocket-test-43"), Some("Zocket.Chat.exe")),
            format!("{base}-test.43"),
            "the baked tag wins over the renamed exe"
        );
        assert_eq!(display_version_for(Some("test-43"), None), format!("{base}-test.43"));
        assert_eq!(
            display_version_for(None, Some("zocket-test-43.exe")),
            format!("{base}-test.43")
        );
        assert_eq!(display_version_for(None, Some("Zocket.Chat.exe")), base);
        assert_eq!(display_version_for(None, None), base);
        assert_eq!(
            display_version_for(Some(""), Some("zocket-ui.exe")),
            base
        );
        // Rank order behind the display strings.
        let base = base_version();
        assert!(Rank::stable(base) > Rank::test(base, 999));
        assert!(Rank::test(base, 44) > Rank::test(base, 43));
    }

    #[test]
    fn notes_summary_caps_bullets_and_skips_boilerplate() {
        let body = "## What's changed\n\n- **Search** scroll fix\n- Toolbar `emoji` fix\n- three\n- four\n- five\n\nSHA-256: abc\nAsset: Zocket.Chat.exe\n";
        assert_eq!(
            notes_summary(body),
            vec!["Search scroll fix", "Toolbar emoji fix", "three", "four…"]
        );
        assert_eq!(notes_summary("Plain line\n\nSecond"), vec!["Plain line", "Second"]);
        assert!(notes_summary("").is_empty());
        let long = format!("- {}", "あ".repeat(60));
        assert_eq!(notes_summary(&long)[0].chars().count(), 42);
    }

    #[test]
    fn downloads_must_be_a_verified_exe() {
        let info = UpdateInfo {
            tag: "v0.1.0".into(),
            version: "0.1.0".into(),
            rank: Rank::stable(base_version()),
            number: 0,
            exe_url: "https://github.com/Samek86/zocket/releases/download/v0.1.0/Zocket.Chat.exe"
                .into(),
            sha_url:
                "https://github.com/Samek86/zocket/releases/download/v0.1.0/Zocket.Chat.exe.sha256"
                    .into(),
            exe_name: "Zocket.Chat.exe".into(),
            exe_size: 4,
            notes: String::new(),
        };
        let bytes = b"MZ\x90\x00";
        let good = format!("{}  Zocket.Chat.exe", sha256_hex(bytes));
        assert!(verify_download(bytes, &info, &good).is_ok());
        assert!(verify_download(b"", &info, &good).is_err());
        assert!(verify_download(b"<html>sign in</html>", &info, &good).is_err());
        let wrong = format!("{}  Zocket.Chat.exe", sha256_hex(b"MZxx"));
        assert!(verify_download(bytes, &info, &wrong).is_err());
        assert!(verify_download(bytes, &info, "not a checksum").is_err());
        let mut sized = info.clone();
        sized.exe_size = 99;
        assert!(verify_download(bytes, &sized, &good).is_err());
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn replace_batch_installs_zocket_chat_and_deletes_old_name_after() {
        use std::path::Path;
        let bat = build_replace_bat(
            Path::new(r"C:\Apps\zocket-test-43.exe"),
            Path::new(r"C:\Apps\Zocket.Chat.exe"),
            Path::new(r"C:\Apps\.Zocket.Chat.update-1.tmp"),
            Path::new(r"C:\Temp\zocket-update-1.bat"),
            4242,
        );
        assert!(bat.contains("PID eq 4242"));
        assert!(bat
            .contains(r#"move /y "C:\Apps\.Zocket.Chat.update-1.tmp" "C:\Apps\Zocket.Chat.exe""#));
        assert!(bat.contains(r#"del /F "C:\Apps\zocket-test-43.exe""#));
        assert!(
            bat.find("move /y").unwrap()
                < bat.find("del /F \"C:\\Apps\\zocket-test-43.exe\"").unwrap(),
            "the old exe is deleted only after the move"
        );
        assert!(bat.contains(r#"start "" "C:\Apps\Zocket.Chat.exe""#));
        assert!(
            bat.contains("goto failed"),
            "a failed move relaunches the old exe"
        );
        // Already Zocket.Chat.exe: nothing to delete.
        let same = build_replace_bat(
            Path::new(r"C:\Apps\Zocket.Chat.exe"),
            Path::new(r"C:\Apps\Zocket.Chat.exe"),
            Path::new(r"D:\100%\staged.tmp"),
            Path::new(r"C:\Temp\u.bat"),
            1,
        );
        assert!(!same.contains(r#"del /F "C:\Apps\Zocket.Chat.exe""#));
        assert!(same.contains(r"D:\100%%\staged.tmp"), "% is escaped");
        // Case-only difference: renamed, not deleted.
        let lowercase = build_replace_bat(
            Path::new(r"C:\Apps\zocket.chat.exe"),
            Path::new(r"C:\Apps\Zocket.Chat.exe"),
            Path::new(r"C:\Apps\staged.tmp"),
            Path::new(r"C:\Temp\u.bat"),
            1,
        );
        assert!(lowercase.contains(r#"ren "C:\Apps\Zocket.Chat.exe" "Zocket.Chat.exe""#));
        assert!(!lowercase.contains(r#"del /F "C:\Apps\zocket.chat.exe""#));
    }

    #[test]
    fn github_hosts_are_the_only_redirect_targets() {
        assert!(allowed_host("api.github.com"));
        assert!(allowed_host("github.com"));
        assert!(allowed_host("release-assets.githubusercontent.com"));
        assert!(!allowed_host("github.com.evil.example"));
        assert!(!allowed_host("login.example.com"));
        assert!(!allowed_host(""));
    }
}
