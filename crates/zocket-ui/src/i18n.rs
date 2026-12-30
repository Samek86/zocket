//! UI strings. Web-client strings are the 0.74.3 `packages/rocketchat-i18n`
//! values, copied into `i18n/{en,ja}.json` by `tools/extract_i18n.py`.
//! Desktop strings (menus, notices) follow Rocket.Chat.Electron 2.17.11
//! `src/i18n/lang/ja.i18n.json` and are written where they are used.

use std::collections::HashMap;
use std::sync::OnceLock;

use chrono::{DateTime, Datelike, FixedOffset, Local, TimeZone, Timelike, Utc};

/// Parsed catalogs, one language at a time. Parsing every shipped locale up
/// front cost tens of MB of heap for strings nobody reads; only the active
/// language (and English, the fallback) is ever parsed, and a language switch
/// parses one more.
fn catalog(code: &'static str) -> &'static HashMap<String, String> {
    static TABLES: OnceLock<
        std::sync::Mutex<HashMap<&'static str, &'static HashMap<String, String>>>,
    > = OnceLock::new();
    let tables = TABLES.get_or_init(|| std::sync::Mutex::new(HashMap::new()));
    let mut tables = tables.lock().expect("catalog lock");
    if let Some(table) = tables.get(code) {
        return table;
    }
    let raw = crate::i18n_catalog::CATALOGS
        .iter()
        .find(|(id, _)| *id == code)
        .map(|(_, raw)| *raw)
        .unwrap_or("{}");
    let table: &'static HashMap<String, String> =
        Box::leak(Box::new(serde_json::from_str(raw).unwrap_or_default()));
    tables.insert(code, table);
    table
}

fn catalog_code(code: &str) -> Option<&'static str> {
    crate::i18n_catalog::CATALOGS
        .iter()
        .find(|(id, _)| id.eq_ignore_ascii_case(code))
        .map(|(id, _)| *id)
}

fn table(lang: &str) -> &'static HashMap<String, String> {
    catalog(ui_language(lang))
}

/// Catalog id for a saved or server language tag.
///
/// `ja-JP` uses Japanese. A regional tag that is not a shipped file is cut to
/// its language (`en-US` → `en`, `zh-CN` → `zh`). Anything else uses English.
pub fn ui_language(code: &str) -> &'static str {
    let filtered = filter_language(code);
    if let Some(found) = catalog_code(&filtered) {
        return found;
    }
    let primary = filtered.split(['-', '_']).next().unwrap_or("");
    catalog_code(primary).unwrap_or("en")
}

/// `client/startup/i18n.js` `filterLanguage`. `pt-br` becomes `pt-BR`.
/// A region that is already upper case is left alone, matching the regex
/// `([a-z]{2})-([a-z]{2})`.
pub fn filter_language(language: &str) -> String {
    let chars: Vec<char> = language.chars().collect();
    if chars.len() < 5 {
        return language.to_string();
    }
    for index in 0..=chars.len() - 5 {
        let region_end = index + 5;
        if chars[index].is_ascii_lowercase()
            && chars[index + 1].is_ascii_lowercase()
            && chars[index + 2] == '-'
            && chars[index + 3].is_ascii_lowercase()
            && chars[index + 4].is_ascii_lowercase()
            && (region_end == chars.len() || !chars[region_end].is_ascii_lowercase())
        {
            let mut out: String = chars[..index].iter().collect();
            out.push(chars[index]);
            out.push(chars[index + 1]);
            out.push('-');
            out.push(chars[index + 3].to_ascii_uppercase());
            out.push(chars[index + 4].to_ascii_uppercase());
            out.extend(chars[region_end..].iter());
            return out;
        }
    }
    language.to_string()
}

/// `login/footer.js` `suggestAnotherLanguageFor`.
///
/// `current` is `localStorage.userLanguage` (`None` when the key is missing,
/// which is JavaScript `null`). `server` is `RocketChat.settings.get('Language')`
/// (`None` before the setting has arrived, which is `undefined`).
/// `null !== undefined`, so both missing still suggests `en`.
/// `None` hides `.js-switch-language` because `languageVersion` is falsy.
pub fn suggested_login_language(current: Option<&str>, server: Option<&str>) -> Option<String> {
    let same = matches!((server, current), (Some(server), Some(current)) if server == current);
    if !same {
        return Some(
            server
                .filter(|value| !value.is_empty())
                .unwrap_or("en")
                .to_string(),
        );
    }
    let current = current.unwrap_or("");
    if current.starts_with("en") {
        None
    } else {
        Some("en".into())
    }
}

/// `TAPi18n.__('Language_Version', { lng })` for the suggested language.
/// Empty when the footer helper's `languageVersion` is falsy.
pub fn login_language_label(suggested: Option<&str>) -> String {
    match suggested {
        Some(lang) if !lang.is_empty() => t(lang, "Language_Version"),
        _ => String::new(),
    }
}

/// `TAPi18n.__(key)`: the language value, then English, then the key itself.
/// Catalog values are Blaze HTML. Callers that render markup (`<em>` in
/// system-message templates becomes bold) keep it; native labels strip
/// tags through [`plain`] (the Slint `T` lookup does).
pub fn t(lang: &str, key: &str) -> String {
    table(lang)
        .get(key)
        .or_else(|| table("en").get(key))
        .cloned()
        .unwrap_or_else(|| key.to_string())
}

/// `TAPi18n.__(key, { var: value })` with `__var__` placeholders, or `%s` in order.
pub fn tf(lang: &str, key: &str, args: &[(&str, &str)]) -> String {
    let mut text = t(lang, key);
    for (name, value) in args {
        text = text.replace(&format!("__{name}__"), value);
    }
    for (_, value) in args {
        if let Some(at) = text.find("%s") {
            text.replace_range(at..at + 2, value);
        }
    }
    text
}

/// i18next sprintf: `%1$s` positional (highest index first), then leftover `%s`.
pub fn sprintf(lang: &str, key: &str, args: &[&str]) -> String {
    let mut text = t(lang, key);
    for index in (0..args.len()).rev() {
        text = text.replace(&format!("%{}$s", index + 1), args[index]);
    }
    for value in args {
        if let Some(at) = text.find("%s") {
            text.replace_range(at..at + 2, value);
        }
    }
    text
}

/// The UI language is Japanese for now, whatever the OS, the server, or the
/// account preference says. A settings choice comes later; until then every
/// path that would pick a language lands here.
pub const DEFAULT_LANGUAGE: &str = "ja";

pub fn os_language() -> &'static str {
    if let Ok(value) = std::env::var("ZOCKET_LANG") {
        return if value.to_lowercase().starts_with("ja") {
            "ja"
        } else {
            "en"
        };
    }
    let lang = std::env::var("LC_ALL")
        .or_else(|_| std::env::var("LANG"))
        .unwrap_or_default();
    if lang.to_lowercase().starts_with("ja") || os_japanese() {
        "ja"
    } else {
        "en"
    }
}

fn os_japanese() -> bool {
    #[cfg(windows)]
    {
        unsafe { GetUserDefaultUILanguage() & 0x3ff == 0x11 }
    }
    #[cfg(not(windows))]
    {
        false
    }
}

#[cfg(windows)]
extern "system" {
    fn GetUserDefaultUILanguage() -> u16;
}

pub fn local(ts: &str) -> Option<DateTime<Local>> {
    local_in(ts, &Local)
}

/// Same parse in an explicit zone. Tests use `Utc` so expected strings do not
/// depend on the machine timezone (`TZ` is ignored by `Local` on Windows).
fn local_in<Tz: TimeZone>(ts: &str, tz: &Tz) -> Option<DateTime<Tz>> {
    DateTime::parse_from_rfc3339(ts)
        .ok()
        .map(|time| time.with_timezone(tz))
}

/// User-info clock: moment `LT` in `utcOffset`, then ` (UTC ±H)`.
/// `午後2時51分 (UTC +9)` for 14:51 in UTC+9.
pub fn offset_clock(lang: &str, hours: f64, now: DateTime<Utc>) -> String {
    let minutes = (hours * 60.0).round() as i32;
    let Some(zone) = FixedOffset::east_opt(minutes * 60) else {
        return String::new();
    };
    let local = now.with_timezone(&zone);
    let clock = format_clock(lang, local.hour(), local.minute());
    format!("{clock} (UTC {})", offset_label(hours))
}

fn format_clock(lang: &str, hour24: u32, minute: u32) -> String {
    let pm = hour24 >= 12;
    let hour = match hour24 % 12 {
        0 => 12,
        hour => hour,
    };
    if lang == "ja" {
        format!("{}{}時{}分", if pm { "午後" } else { "午前" }, hour, minute)
    } else {
        format!("{}:{:02} {}", hour, minute, if pm { "PM" } else { "AM" })
    }
}

fn offset_label(hours: f64) -> String {
    if (hours - hours.round()).abs() < 0.001 {
        let whole = hours.round() as i32;
        if whole > 0 {
            format!("+{whole}")
        } else {
            whole.to_string()
        }
    } else if hours > 0.0 {
        format!("+{hours}")
    } else {
        hours.to_string()
    }
}

/// moment `LT`: `A h時m分` in ja (午前6時10分), `h:mm A` in en.
pub fn time(lang: &str, ts: &str) -> String {
    time_in(lang, ts, &Local)
}

fn time_in<Tz: TimeZone>(lang: &str, ts: &str, tz: &Tz) -> String {
    let Some(time) = local_in(ts, tz) else {
        return String::new();
    };
    let (pm, hour) = time.hour12();
    if lang == "ja" {
        format!(
            "{}{}時{}分",
            if pm { "午後" } else { "午前" },
            hour,
            time.minute()
        )
    } else {
        format!(
            "{}:{:02} {}",
            hour,
            time.minute(),
            if pm { "PM" } else { "AM" }
        )
    }
}

/// `clockMode` from `formatDate.js`. `0` and a missing value use
/// `Message_TimeFormat`, whose default is localized `LT`. `1` is moment
/// `h:mm A` and `2` is moment `H:mm`, both without a locale.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClockMode {
    Default,
    Hour12,
    Hour24,
}

pub fn clock_mode(value: Option<&serde_json::Value>) -> ClockMode {
    let number = match value {
        Some(serde_json::Value::Number(number)) => number.as_i64(),
        Some(serde_json::Value::String(text)) => text.trim().parse().ok(),
        _ => None,
    };
    match number {
        Some(1) => ClockMode::Hour12,
        Some(2) => ClockMode::Hour24,
        _ => ClockMode::Default,
    }
}

/// Message row clock. `formatTime` in `packages/rocketchat-lib/client/lib/formatDate.js`.
pub fn message_time(lang: &str, ts: &str, mode: ClockMode) -> String {
    message_time_in(lang, ts, mode, &Local)
}

fn message_time_in<Tz: TimeZone>(lang: &str, ts: &str, mode: ClockMode, tz: &Tz) -> String {
    match mode {
        ClockMode::Default => time_in(lang, ts, tz),
        ClockMode::Hour12 => hour12_in(ts, tz),
        ClockMode::Hour24 => hour24_in(ts, tz),
    }
}

/// moment `h:mm A`: `2:05 PM`, `12:05 AM`. No leading zero on the hour.
fn hour12_in<Tz: TimeZone>(ts: &str, tz: &Tz) -> String {
    let Some(time) = local_in(ts, tz) else {
        return String::new();
    };
    let (pm, hour) = time.hour12();
    format!(
        "{}:{:02} {}",
        hour,
        time.minute(),
        if pm { "PM" } else { "AM" }
    )
}

/// moment `H:mm`: `14:05`, `0:05`. No leading zero on the hour.
fn hour24_in<Tz: TimeZone>(ts: &str, tz: &Tz) -> String {
    let Some(time) = local_in(ts, tz) else {
        return String::new();
    };
    format!("{}:{:02}", time.hour(), time.minute())
}

/// `messageAttachment.js` `time()`. Today is `formatTime`. An older day is
/// `formatDateAndTime`: clock mode `1` is `MMMM D, Y h:mm A`, mode `2` is
/// `MMMM D, Y H:mm`, and the default is `Message_TimeAndDateFormat` (`LLL`).
pub fn attachment_time(lang: &str, ts: &str, mode: ClockMode) -> String {
    attachment_time_in(lang, ts, mode, &Local)
}

fn attachment_time_in<Tz: TimeZone>(lang: &str, ts: &str, mode: ClockMode, tz: &Tz) -> String {
    let Some(when) = local_in(ts, tz) else {
        return String::new();
    };
    if when.date_naive() == Utc::now().with_timezone(tz).date_naive() {
        return message_time_in(lang, ts, mode, tz);
    }
    match mode {
        ClockMode::Hour12 => month_day_clock_in(ts, true, tz),
        ClockMode::Hour24 => month_day_clock_in(ts, false, tz),
        ClockMode::Default => date_time_in(lang, ts, tz),
    }
}

/// moment `MMMM D, Y` plus `h:mm A` or `H:mm`. These two clock modes are not localized.
fn month_day_clock_in<Tz: TimeZone>(ts: &str, twelve: bool, tz: &Tz) -> String {
    let Some(time) = local_in(ts, tz) else {
        return String::new();
    };
    const MONTHS: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    let clock = if twelve {
        hour12_in(ts, tz)
    } else {
        hour24_in(ts, tz)
    };
    format!(
        "{} {}, {} {clock}",
        MONTHS[time.month0() as usize],
        time.day(),
        time.year()
    )
}

/// `helpers.timeAgo`: today is moment `LT`, yesterday is `yesterday`, older is the
/// same calendar date the message list uses (`LL`).
pub fn time_ago(lang: &str, ts: &str) -> String {
    let Some(when) = local(ts) else {
        return String::new();
    };
    let today = Local::now().date_naive();
    let day_only = when.date_naive();
    if day_only == today {
        time(lang, ts)
    } else if today.pred_opt() == Some(day_only) {
        t(lang, "yesterday")
    } else {
        day(lang, ts)
    }
}

/// moment `LL`: `YYYY年M月D日` in ja, `MMMM D, YYYY` in en.
pub fn day(lang: &str, ts: &str) -> String {
    day_in(lang, ts, &Local)
}

fn day_in<Tz: TimeZone>(lang: &str, ts: &str, tz: &Tz) -> String {
    let Some(time) = local_in(ts, tz) else {
        return String::new();
    };
    if lang == "ja" {
        format!("{}年{}月{}日", time.year(), time.month(), time.day())
    } else {
        const MONTHS: [&str; 12] = [
            "January",
            "February",
            "March",
            "April",
            "May",
            "June",
            "July",
            "August",
            "September",
            "October",
            "November",
            "December",
        ];
        format!(
            "{} {}, {}",
            MONTHS[time.month0() as usize],
            time.day(),
            time.year()
        )
    }
}

/// moment `L LT` from `oauthApps.js` `dateFormated`.
/// English is `MM/DD/YYYY h:mm A`. Japanese moment 2.22.2 is `YYYY/MM/DD HH:mm`.
pub fn date_lt(lang: &str, ts: &str) -> String {
    date_lt_in(lang, ts, &Local)
}

fn date_lt_in<Tz: TimeZone>(lang: &str, ts: &str, tz: &Tz) -> String {
    let Some(time) = local_in(ts, tz) else {
        return String::new();
    };
    if lang == "ja" {
        format!(
            "{:04}/{:02}/{:02} {:02}:{:02}",
            time.year(),
            time.month(),
            time.day(),
            time.hour(),
            time.minute()
        )
    } else {
        let (pm, hour) = time.hour12();
        format!(
            "{:02}/{:02}/{} {}:{:02} {}",
            time.month(),
            time.day(),
            time.year(),
            hour,
            time.minute(),
            if pm { "PM" } else { "AM" }
        )
    }
}

/// moment `L LTS` from `readReceipts.js`. English is `MM/DD/YYYY h:mm:ss A`.
/// Japanese moment 2.22.2 is `YYYY/MM/DD HH:mm:ss`. The clock is local.
pub fn receipt_stamp(lang: &str, ts: &str) -> String {
    receipt_stamp_in(lang, ts, &Local)
}

fn receipt_stamp_in<Tz: TimeZone>(lang: &str, ts: &str, tz: &Tz) -> String {
    let Some(time) = local_in(ts, tz) else {
        return String::new();
    };
    if lang == "ja" {
        format!(
            "{:04}/{:02}/{:02} {:02}:{:02}:{:02}",
            time.year(),
            time.month(),
            time.day(),
            time.hour(),
            time.minute(),
            time.second()
        )
    } else {
        let (pm, hour) = time.hour12();
        format!(
            "{:02}/{:02}/{} {}:{:02}:{:02} {}",
            time.month(),
            time.day(),
            time.year(),
            hour,
            time.minute(),
            time.second(),
            if pm { "PM" } else { "AM" }
        )
    }
}

/// moment `L HH:mm:ss:SSSS` from `integrationsOutgoingHistory.js` `formatDateDetail`.
/// `SSSS` is the millisecond times 10, four digits. English `L` is `MM/DD/YYYY`.
/// Japanese `L` is `YYYY/MM/DD`. The clock is local.
pub fn history_detail(lang: &str, ts: &str) -> String {
    history_detail_in(lang, ts, &Local)
}

fn history_detail_in<Tz: TimeZone>(lang: &str, ts: &str, tz: &Tz) -> String {
    let Some(time) = local_in(ts, tz) else {
        return String::new();
    };
    let frac = time.timestamp_subsec_millis() * 10;
    let clock = format!(
        "{:02}:{:02}:{:02}:{:04}",
        time.hour(),
        time.minute(),
        time.second(),
        frac
    );
    if lang == "ja" {
        format!(
            "{:04}/{:02}/{:02} {clock}",
            time.year(),
            time.month(),
            time.day()
        )
    } else {
        format!(
            "{:02}/{:02}/{} {clock}",
            time.month(),
            time.day(),
            time.year()
        )
    }
}

/// moment `LLL`: `YYYY年M月D日Ah時m分` in ja, `MMMM D, YYYY h:mm A` in en.
pub fn date_time(lang: &str, ts: &str) -> String {
    date_time_in(lang, ts, &Local)
}

fn date_time_in<Tz: TimeZone>(lang: &str, ts: &str, tz: &Tz) -> String {
    if local_in(ts, tz).is_none() {
        return String::new();
    }
    if lang == "ja" {
        format!("{}{}", day_in(lang, ts, tz), time_in(lang, ts, tz))
    } else {
        format!("{} {}", day_in(lang, ts, tz), time_in(lang, ts, tz))
    }
}

/// Blaze strings sometimes carry HTML (`<strong>`, `<em>`, and the ja
/// `Showing_results` is `<p><b>__count__</b> 件の結果を表示</p>`). Strip every
/// tag so no raw markup reaches a native label; a `<` that does not open a
/// tag (no closing `>`, or a space right after) is kept as text.
pub fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find('<') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        match after.find('>') {
            Some(close)
                if after.starts_with(|c: char| c.is_ascii_alphabetic() || c == '/')
                    && !after[..close].contains('<') =>
            {
                // Line/paragraph breaks become a space so words do not fuse.
                let tag = after[..close].trim_start_matches('/');
                rest = &after[close + 1..];
                if (tag.starts_with("br") || tag == "p")
                    && !out.is_empty()
                    && !out.ends_with(char::is_whitespace)
                    && !rest.is_empty()
                    && !rest.starts_with(char::is_whitespace)
                {
                    out.push(' ');
                }
            }
            _ => {
                out.push('<');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// Rocket.Chat.Electron 2.17.11 `src/i18n/lang/{en,ja}.i18n.json` strings for the
/// add-server page, the About dialog and the server context menu.
/// `None` means the key belongs to the web client table.
pub fn shell(lang: &str, key: &str) -> Option<String> {
    let ja = lang == "ja";
    let text = match key {
        "shell.prompt" => {
            if ja {
                "サーバーのURLを入力してください"
            } else {
                "Enter your server URL"
            }
        }
        "shell.connect" => {
            if ja {
                "接続"
            } else {
                "Connect"
            }
        }
        "shell.imported-session" => {
            if ja {
                "公式Rocket.Chatからサーバーとログイン情報をインポートしました"
            } else {
                "Imported your servers and sign-in from the official Rocket.Chat app"
            }
        }
        "shell.imported-servers" => {
            if ja {
                "公式Rocket.Chatからサーバーをインポートしました。再ログインしてください"
            } else {
                "Imported your servers from the official Rocket.Chat app. Please sign in again"
            }
        }
        "shell.validating" => {
            if ja {
                "検証中..."
            } else {
                "Validating..."
            }
        }
        "shell.invalid" => {
            if ja {
                "無効なURL"
            } else {
                "Invalid url"
            }
        }
        "shell.invalid-host" => {
            if ja {
                "そのURLで有効なサーバーは見つかりません"
            } else {
                "No valid server found at the URL"
            }
        }
        "shell.timeout" => {
            if ja {
                "再接続がタイムアウトしました"
            } else {
                "Timeout trying to connect"
            }
        }
        "shell.auth" => {
            if ja {
                "認証が必要です。username:password@host を試してみてください。"
            } else {
                "Auth needed, try username:password@host"
            }
        }
        "shell.offline" => {
            if ja {
                "インターネット接続を確認してください!"
            } else {
                "Check your Internet connection!"
            }
        }
        "shell.version" => {
            if ja {
                "バージョン"
            } else {
                "Version"
            }
        }
        "shell.check-updates" => {
            if ja {
                "アップデートを確認"
            } else {
                "Check for Updates"
            }
        }
        "shell.check-on-start" => {
            if ja {
                "起動時に更新を確認"
            } else {
                "Check for Updates on Start"
            }
        }
        "shell.no-updates" => {
            if ja {
                "利用可能な更新はありません。"
            } else {
                "No updates are available."
            }
        }
        "shell.copyright" => {
            let year = Local::now().year();
            return Some(if ja {
                format!("著作権 © {year}, zocket")
            } else {
                format!("Copyright © {year}, zocket")
            });
        }
        "shell.reset-title" => {
            if ja {
                "アプリのデータをリセット"
            } else {
                "Reset app data"
            }
        }
        "shell.reset-message" => {
            if ja {
                "すべてのチームからログアウトしアプリを元の設定に戻すことができます。 これは元に戻すことはできません。"
            } else {
                "This will sign you out from all your teams and reset the app back to its original settings. This cannot be undone."
            }
        }
        "shell.reset-yes" => {
            if ja {
                "はい"
            } else {
                "Yes"
            }
        }
        "shell.reset-cancel" => {
            if ja {
                "キャンセル"
            } else {
                "Cancel"
            }
        }
        "shell.reload-server" => {
            if ja {
                "サーバーを再読み込み"
            } else {
                "Reload server"
            }
        }
        "shell.remove-server" => {
            if ja {
                "サーバーを削除"
            } else {
                "Remove server"
            }
        }
        "shell.open-devtools" => {
            if ja {
                "開発ツールを開く"
            } else {
                "Open DevTools"
            }
        }
        _ => return None,
    };
    Some(text.to_string())
}

/// Notices for desktop menu items that have nothing to drive in a native client.
pub fn notice(id: &str, lang: &str) -> String {
    let ja = lang == "ja";
    match id {
        // Electron calls `webContents.undo` / `cut` / `selectAll`. Slint keeps
        // that stack inside the focused field, and a menu click must not steal
        // an IME preedit, so the keys stay with the field.
        "undo" if ja => "元に戻すは文字入力の Ctrl+Z です".into(),
        "undo" => "Undo is Ctrl+Z in the text field".into(),
        "redo" if ja => "やり直しは文字入力の Ctrl+Y です".into(),
        "redo" => "Redo is Ctrl+Y in the text field".into(),
        "cut" if ja => "切り取りは文字入力の Ctrl+X です".into(),
        "cut" => "Cut is Ctrl+X in the text field".into(),
        "select-all" if ja => "全て選択は文字入力の Ctrl+A です".into(),
        "select-all" => "Select all is Ctrl+A in the text field".into(),
        "devtools" if ja => "このネイティブクライアントにウェブ開発ツールはありません".into(),
        "devtools" => "This native client has no web developer tools".into(),
        "certificates" if ja => "保存した証明書はありません".into(),
        "certificates" => "No saved certificates".into(),
        "about" if ja => format!(
            "zocket {} — ネイティブクライアント (Slint)",
            env!("CARGO_PKG_VERSION")
        ),
        "about" => format!(
            "zocket {} — native desktop client (Slint)",
            env!("CARGO_PKG_VERSION")
        ),
        other => t(lang, other),
    }
}

#[cfg(test)]
mod tests {
    use super::{
        attachment_time, attachment_time_in, clock_mode, date_lt_in, date_time_in,
        filter_language, history_detail_in, login_language_label, message_time, plain,
        message_time_in, offset_clock, receipt_stamp_in, shell, suggested_login_language, t,
        tf, time_ago, time_in, ui_language, ClockMode,
    };
    use chrono::{DateTime, Local, Utc};
    use serde_json::json;

    #[test]
    fn plain_strips_blaze_html() {
        // ja `Showing_results` as shipped in the catalog.
        assert_eq!(
            plain("<p><b>15</b> 件の結果を表示</p>"),
            "15 件の結果を表示"
        );
        assert_eq!(plain("Showing <strong>3</strong> results"), "Showing 3 results");
        assert_eq!(plain("<em>note</em>"), "note");
        assert_eq!(plain("a < b and c > d"), "a < b and c > d");
        assert_eq!(plain("plain text"), "plain text");
    }

    #[test]
    fn electron_shell_strings_match_21711() {
        assert_eq!(
            shell("ja", "shell.prompt").unwrap(),
            "サーバーのURLを入力してください"
        );
        assert_eq!(shell("en", "shell.connect").unwrap(), "Connect");
        assert_eq!(shell("ja", "shell.connect").unwrap(), "接続");
        assert_eq!(shell("en", "shell.invalid").unwrap(), "Invalid url");
        assert_eq!(shell("ja", "shell.validating").unwrap(), "検証中...");
        assert_eq!(
            shell("en", "shell.no-updates").unwrap(),
            "No updates are available."
        );
        assert_eq!(
            shell("ja", "shell.no-updates").unwrap(),
            "利用可能な更新はありません。"
        );
        assert_eq!(
            shell("ja", "shell.remove-server").unwrap(),
            "サーバーを削除"
        );
        assert!(shell("en", "shell.copyright")
            .unwrap()
            .starts_with("Copyright © "));
        assert!(shell("ja", "Channels").is_none());
    }

    #[test]
    fn login_footer_suggests_the_other_language_version() {
        assert_eq!(filter_language("pt-br"), "pt-BR");
        assert_eq!(filter_language("en-us"), "en-US");
        assert_eq!(filter_language("en-US"), "en-US");
        assert_eq!(filter_language("ja"), "ja");
        assert_eq!(ui_language("ja-JP"), "ja");
        assert_eq!(ui_language("en-US"), "en");
        assert_eq!(ui_language("de"), "de");
        assert_eq!(ui_language("pt-br"), "pt-BR");
        assert_eq!(ui_language("zh-CN"), "zh");
        assert_eq!(ui_language("zz"), "en");
        assert_eq!(t("de", "Language"), "Sprache");
        assert_eq!(t("fr", "Language"), "Langue");
        assert_eq!(t("zh", "Language"), "语言");
        assert_eq!(t("pt-BR", "Language"), "Idioma");
        assert_eq!(
            shell("en", "shell.reset-title").as_deref(),
            Some("Reset app data")
        );
        assert_eq!(shell("ja", "shell.reset-yes").as_deref(), Some("はい"));

        // Server English, UI Japanese: the button offers English.
        assert_eq!(
            suggested_login_language(Some("ja"), Some("en")).as_deref(),
            Some("en")
        );
        // Both English: `languageVersion` is falsy and the button is hidden.
        assert_eq!(suggested_login_language(Some("en"), Some("en")), None);
        // Server Japanese and the UI already Japanese: offer English.
        assert_eq!(
            suggested_login_language(Some("ja"), Some("ja")).as_deref(),
            Some("en")
        );
        // Server Japanese, UI English: offer Japanese.
        assert_eq!(
            suggested_login_language(Some("en"), Some("ja")).as_deref(),
            Some("ja")
        );
        // Setting not loaded yet (`undefined !== 'en'`): suggest English.
        assert_eq!(
            suggested_login_language(Some("en"), None).as_deref(),
            Some("en")
        );
        assert_eq!(
            suggested_login_language(None, Some("ja")).as_deref(),
            Some("ja")
        );
        // `en-US` matches `/^en/`, so the button hides when that is also the server language.
        assert_eq!(suggested_login_language(Some("en-US"), Some("en-US")), None);
        assert_eq!(
            suggested_login_language(Some("EN"), Some("EN")).as_deref(),
            Some("en")
        );

        assert_eq!(login_language_label(Some("en")), "English Version");
        assert_eq!(login_language_label(Some("ja")), "日本語バージョン");
        assert_eq!(login_language_label(Some("ja-JP")), "日本語バージョン");
        assert_eq!(
            login_language_label(suggested_login_language(Some("en"), Some("ja")).as_deref()),
            "日本語バージョン"
        );
        assert_eq!(
            login_language_label(suggested_login_language(Some("ja"), Some("ja")).as_deref()),
            "English Version"
        );
        assert_eq!(login_language_label(None), "");
    }

    #[test]
    fn japanese_strings_match_0743() {
        assert_eq!(t("ja", "Channels"), "チャンネル");
        assert_eq!(t("ja", "Private_Groups"), "プライベートグループ");
        assert_eq!(t("ja", "Direct_Messages"), "ダイレクトメッセージ");
        assert_eq!(t("en", "Available"), "Available");
        assert_eq!(t("en", "Not_Available"), "Not Available");
        assert_eq!(t("ja", "Available"), "利用できます");
        assert_eq!(t("ja", "Not_Available"), "利用不可");
        assert_eq!(t("ja", "Unread"), "未読");
        assert_eq!(t("ja", "Message"), "メッセージ");
        assert_eq!(t("ja", "My_Account"), "マイアカウント");
        assert_eq!(t("en", "My_Account"), "My Account");
        assert_eq!(t("ja", "Private_Channel"), "プライベートグループ");
        assert_eq!(t("ja", "Directory"), "ディレクトリ");
        assert_eq!(t("ja", "Create"), "作成");
        assert_eq!(t("en", "Search_Channels"), "Search Channels");
        assert_eq!(t("ja", "Verify"), "確認します");
        assert_eq!(
            t("en", "Disable_two-factor_authentication"),
            "Disable two-factor authentication"
        );
        assert_eq!(
            tf("en", "You_have_n_codes_remaining", &[("number", "12")]),
            "You have 12 codes remaining."
        );
        assert_eq!(
            tf("ja", "Scan_QR_code_alternative_s", &[("code", "ABC")]),
            "QRコードをスキャンできない場合は、代わりに手動でコードを入力することができます: ABC"
        );
    }

    #[test]
    fn placeholders_follow_tapi18n() {
        assert_eq!(
            tf(
                "ja",
                "User_added_by",
                &[("user_by", "admin"), ("user_added", "sato")]
            ),
            "<em>admin</em> がユーザー <em>sato</em> を追加しました。"
        );
        assert_eq!(
            tf(
                "ja",
                "S_new_messages_since_s",
                &[("count", "3"), ("since", "午前6時10分")]
            ),
            "3 件の新しいメッセージが 午前6時10分 以降に投稿されています"
        );
    }

    #[test]
    fn directory_dates_keep_the_year_for_older_rows() {
        let text = time_ago("en", "2020-01-02T15:00:00.000Z");
        assert!(text.contains("2020"), "{text}");
        let japanese = time_ago("ja", "2020-01-02T15:00:00.000Z");
        assert!(japanese.contains("2020"), "{japanese}");
    }

    #[test]
    fn oauth_app_time_is_moment_l_lt() {
        assert_eq!(
            date_lt_in("en", "2026-11-19T14:05:09.000Z", &Utc),
            "11/19/2026 2:05 PM"
        );
        assert_eq!(
            date_lt_in("en", "2026-11-19T00:00:00.000Z", &Utc),
            "11/19/2026 12:00 AM"
        );
        assert_eq!(
            date_lt_in("ja", "2026-11-19T14:05:09.000Z", &Utc),
            "2026/11/19 14:05"
        );
        assert_eq!(
            date_lt_in("ja", "2026-11-19T00:00:00.000Z", &Utc),
            "2026/11/19 00:00"
        );
        assert_eq!(date_lt_in("en", "", &Utc), "");
    }

    #[test]
    fn read_receipt_time_is_moment_l_lts() {
        assert_eq!(
            receipt_stamp_in("en", "2026-11-19T14:05:09.000Z", &Utc),
            "11/19/2026 2:05:09 PM"
        );
        assert_eq!(
            receipt_stamp_in("en", "2026-11-19T00:00:00.000Z", &Utc),
            "11/19/2026 12:00:00 AM"
        );
        assert_eq!(
            receipt_stamp_in("ja", "2026-11-19T14:05:09.000Z", &Utc),
            "2026/11/19 14:05:09"
        );
        assert_eq!(
            receipt_stamp_in("ja", "2026-11-19T00:00:00.000Z", &Utc),
            "2026/11/19 00:00:00"
        );
    }

    #[test]
    fn outgoing_history_detail_is_moment_l_with_fractional_seconds() {
        assert_eq!(
            history_detail_in("en", "2026-11-19T14:05:09.123Z", &Utc),
            "11/19/2026 14:05:09:1230"
        );
        assert_eq!(
            history_detail_in("ja", "2026-11-19T00:00:00.005Z", &Utc),
            "2026/11/19 00:00:00:0050"
        );
    }

    #[test]
    fn attachment_time_is_the_clock_today_and_the_date_later() {
        assert_eq!(
            attachment_time_in("en", "2020-01-02T15:21:00.000Z", ClockMode::Default, &Utc),
            "January 2, 2020 3:21 PM"
        );
        assert_eq!(
            attachment_time_in("ja", "2020-01-02T15:21:00.000Z", ClockMode::Default, &Utc),
            "2020年1月2日午後3時21分"
        );
        assert_eq!(
            attachment_time_in("ja", "2020-01-02T15:21:00.000Z", ClockMode::Hour12, &Utc),
            "January 2, 2020 3:21 PM"
        );
        assert_eq!(
            attachment_time_in("en", "2020-01-02T15:21:00.000Z", ClockMode::Hour24, &Utc),
            "January 2, 2020 15:21"
        );
        let now = Local::now().to_rfc3339();
        assert_eq!(
            attachment_time("en", &now, ClockMode::Default),
            message_time("en", &now, ClockMode::Default)
        );
    }

    #[test]
    fn moment_lll_joins_the_date_and_the_clock() {
        assert_eq!(
            date_time_in("en", "2026-11-20T15:21:00.000Z", &Utc),
            "November 20, 2026 3:21 PM"
        );
        assert_eq!(
            date_time_in("ja", "2026-11-20T15:21:00.000Z", &Utc),
            "2026年11月20日午後3時21分"
        );
    }

    #[test]
    fn user_timezone_is_the_japanese_clock_plus_offset() {
        let now = DateTime::parse_from_rfc3339("2026-11-16T05:51:00Z")
            .unwrap()
            .with_timezone(&Utc);
        assert_eq!(offset_clock("ja", 9.0, now), "午後2時51分 (UTC +9)");
        assert_eq!(offset_clock("en", 9.0, now), "2:51 PM (UTC +9)");
        assert_eq!(offset_clock("ja", -5.0, now), "午前12時51分 (UTC -5)");
    }

    #[test]
    fn moment_lt_in_japanese() {
        let text = time_in("ja", "2026-11-19T06:10:00.000Z", &Utc);
        assert!(text.starts_with("午"), "{text}");
        assert!(text.ends_with("10分"), "{text}");
    }

    #[test]
    fn clock_mode_follows_format_time() {
        let morning = "2026-11-19T06:10:00.000Z";
        let afternoon = "2026-11-19T14:05:00.000Z";
        let midnight = "2026-11-19T00:05:00.000Z";
        assert_eq!(clock_mode(None), ClockMode::Default);
        assert_eq!(clock_mode(Some(&json!(0))), ClockMode::Default);
        assert_eq!(clock_mode(Some(&json!(1))), ClockMode::Hour12);
        assert_eq!(clock_mode(Some(&json!(2))), ClockMode::Hour24);
        assert_eq!(clock_mode(Some(&json!("2"))), ClockMode::Hour24);
        assert_eq!(
            message_time_in("ja", morning, ClockMode::Default, &Utc),
            "午前6時10分"
        );
        assert_eq!(message_time_in("en", morning, ClockMode::Default, &Utc), "6:10 AM");
        assert_eq!(message_time_in("ja", afternoon, ClockMode::Hour12, &Utc), "2:05 PM");
        assert_eq!(message_time_in("en", afternoon, ClockMode::Hour12, &Utc), "2:05 PM");
        assert_eq!(message_time_in("ja", midnight, ClockMode::Hour12, &Utc), "12:05 AM");
        assert_eq!(message_time_in("en", afternoon, ClockMode::Hour24, &Utc), "14:05");
        assert_eq!(message_time_in("ja", morning, ClockMode::Hour24, &Utc), "6:10");
        assert_eq!(message_time_in("en", midnight, ClockMode::Hour24, &Utc), "0:05");
    }
}
