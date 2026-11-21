//! UI strings. Web-client strings are the 0.74.3 `packages/rocketchat-i18n`
//! values, copied into `i18n/{en,ja}.json` by `tools/extract_i18n.py`.
//! Desktop strings (menus, notices) follow Rocket.Chat.Electron 2.17.11
//! `src/i18n/lang/ja.i18n.json` and are written where they are used.

use std::collections::HashMap;
use std::sync::OnceLock;

use chrono::{DateTime, Datelike, Local, Timelike};

static EN: &str = include_str!("../i18n/en.json");
static JA: &str = include_str!("../i18n/ja.json");

fn table(lang: &str) -> &'static HashMap<String, String> {
    static TABLES: OnceLock<(HashMap<String, String>, HashMap<String, String>)> = OnceLock::new();
    let tables = TABLES.get_or_init(|| {
        (
            serde_json::from_str(EN).unwrap_or_default(),
            serde_json::from_str(JA).unwrap_or_default(),
        )
    });
    if lang == "ja" {
        &tables.1
    } else {
        &tables.0
    }
}

/// `TAPi18n.__(key)`: the language value, then English, then the key itself.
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
    DateTime::parse_from_rfc3339(ts)
        .ok()
        .map(|time| time.with_timezone(&Local))
}

/// moment `LT`: `A h時m分` in ja (午前6時10分), `h:mm A` in en.
pub fn time(lang: &str, ts: &str) -> String {
    let Some(time) = local(ts) else {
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
    let Some(time) = local(ts) else {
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

/// Blaze strings sometimes wrap a value in `<strong>` or `<em>`.
pub fn plain(text: &str) -> String {
    text.replace("<strong>", "")
        .replace("</strong>", "")
        .replace("<em>", "")
        .replace("</em>", "")
}

/// Notices for desktop menu items that have nothing to drive in a native client.
pub fn notice(id: &str, lang: &str) -> String {
    let ja = lang == "ja";
    match id {
        "devtools" if ja => "このネイティブクライアントにウェブ開発ツールはありません".into(),
        "devtools" => "This native client has no web developer tools".into(),
        "certificates" if ja => "保存した証明書はありません".into(),
        "certificates" => "No saved certificates".into(),
        "about" if ja => format!(
            "zocket {} — Rocket.Chat 0.74.3 用ネイティブクライアント (Slint)",
            env!("CARGO_PKG_VERSION")
        ),
        "about" => format!(
            "zocket {} — native client for Rocket.Chat 0.74.3 (Slint)",
            env!("CARGO_PKG_VERSION")
        ),
        other => t(lang, other),
    }
}

#[cfg(test)]
mod tests {
    use super::{t, tf, time, time_ago};

    #[test]
    fn japanese_strings_match_0743() {
        assert_eq!(t("ja", "Channels"), "チャンネル");
        assert_eq!(t("ja", "Private_Groups"), "プライベートグループ");
        assert_eq!(t("ja", "Direct_Messages"), "ダイレクトメッセージ");
        assert_eq!(t("ja", "Unread"), "未読");
        assert_eq!(t("ja", "Message"), "メッセージ");
        assert_eq!(t("ja", "My_Account"), "マイアカウント");
        assert_eq!(t("en", "My_Account"), "My Account");
        assert_eq!(t("ja", "Private_Channel"), "プライベートグループ");
        assert_eq!(t("ja", "Directory"), "ディレクトリ");
        assert_eq!(t("ja", "Create"), "作成");
        assert_eq!(t("en", "Search_Channels"), "Search Channels");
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
    fn moment_lt_in_japanese() {
        std::env::set_var("TZ", "UTC");
        let text = time("ja", "2026-11-19T06:10:00.000Z");
        assert!(text.starts_with("午"), "{text}");
        assert!(text.ends_with("10分"), "{text}");
    }
}
