//! Local message reminders (Zocket.Chat-only). Rocket.Chat 0.74.3 has
//! no remind-me API, so entries live in `reminders.json` in the config
//! directory. A reminder fires a toast while the app runs; ones that
//! came due while the app was closed become `due` and are announced
//! once on startup (the persisted status keeps that from repeating).
//! Entries stay in the list, oldest first, until opened (jump to the
//! message), resnoozed, or deleted.

use serde_json::{json, Value};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub id: String,
    pub room_id: String,
    pub room_label: String,
    pub message_id: String,
    pub author: String,
    /// Login name for the avatar; empty in entries saved before v0.1.17.
    pub username: String,
    pub text: String,
    /// Unix seconds, local wall time chosen by the user.
    pub due: i64,
    /// pending | due
    pub status: String,
    pub created: i64,
}

pub fn load() -> Vec<Entry> {
    let path = crate::hosts::config_dir().join("reminders.json");
    let Ok(text) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    parse(&text)
}

pub fn parse(text: &str) -> Vec<Entry> {
    let Ok(value) = serde_json::from_str::<Value>(text) else {
        return Vec::new();
    };
    let mut entries: Vec<Entry> = value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| {
            Some(Entry {
                id: item.get("id")?.as_str()?.to_string(),
                room_id: item.get("roomId")?.as_str()?.to_string(),
                room_label: item
                    .get("roomLabel")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                message_id: item.get("messageId")?.as_str()?.to_string(),
                author: item
                    .get("author")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                username: item
                    .get("username")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                text: item
                    .get("text")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                due: item.get("due")?.as_i64()?,
                status: item
                    .get("status")
                    .and_then(|v| v.as_str())
                    .unwrap_or("pending")
                    .to_string(),
                created: item.get("created").and_then(|v| v.as_i64()).unwrap_or(0),
            })
        })
        .collect();
    sort_oldest_first(&mut entries);
    entries
}

pub fn save(entries: &[Entry]) {
    let dir = crate::hosts::config_dir();
    let _ = std::fs::create_dir_all(&dir);
    let body = Value::Array(
        entries
            .iter()
            .map(|entry| {
                json!({
                    "id": entry.id,
                    "roomId": entry.room_id,
                    "roomLabel": entry.room_label,
                    "messageId": entry.message_id,
                    "author": entry.author,
                    "username": entry.username,
                    "text": entry.text,
                    "due": entry.due,
                    "status": entry.status,
                    "created": entry.created,
                })
            })
            .collect(),
    );
    let _ = std::fs::write(dir.join("reminders.json"), body.to_string());
}

/// Oldest first: due entries by due time, then pending by due time.
/// Creation order breaks ties so the list never reshuffles.
pub fn sort_oldest_first(entries: &mut [Entry]) {
    entries.sort_by(|a, b| {
        a.due
            .cmp(&b.due)
            .then(a.created.cmp(&b.created))
            .then(a.id.cmp(&b.id))
    });
}

/// Pending entries already due at load time were missed while off.
/// Returns them (oldest first) so the caller can announce once; the
/// status flip is persisted by the caller, so it never repeats.
pub fn mark_missed(entries: &mut [Entry], now: i64) -> Vec<Entry> {
    let mut missed = Vec::new();
    for entry in entries.iter_mut() {
        if entry.status == "pending" && entry.due <= now {
            entry.status = "due".into();
            missed.push(entry.clone());
        }
    }
    sort_oldest_first(&mut missed);
    missed
}

/// Pending entries that came due while running, oldest first.
pub fn take_due(entries: &mut [Entry], now: i64) -> Vec<Entry> {
    mark_missed(entries, now)
}

pub fn due_count(entries: &[Entry]) -> i32 {
    entries.iter().filter(|entry| entry.status == "due").count() as i32
}

/// Preset due times from the 後で思い出す menu. `now` is unix seconds
/// in local time; calendar presets land at 09:00 local.
pub fn preset_due(preset: &str, now: i64) -> Option<i64> {
    match preset {
        "20m" => Some(now + 20 * 60),
        "1h" => Some(now + 3600),
        "3h" => Some(now + 3 * 3600),
        "tomorrow9" => {
            let (year, month, day, _, _) = crate::schedule::parts(now)?;
            let date = chrono::NaiveDate::from_ymd_opt(year, month, day)?
                .checked_add_days(chrono::Days::new(1))?;
            crate::schedule::parse_local(&format!("{} 09:00", date.format("%Y-%m-%d")))
        }
        "monday9" => {
            use chrono::Datelike;
            let (year, month, day, _, _) = crate::schedule::parts(now)?;
            let date = chrono::NaiveDate::from_ymd_opt(year, month, day)?;
            // Next week's Monday: 1..=7 days ahead (today being Monday
            // means the Monday of next week, not today).
            let ahead = match 7 - date.weekday().num_days_from_monday() as u64 {
                7 => 7,
                days => days,
            };
            let date = date.checked_add_days(chrono::Days::new(ahead))?;
            crate::schedule::parse_local(&format!("{} 09:00", date.format("%Y-%m-%d")))
        }
        _ => None,
    }
}

pub fn preset_label(preset: &str) -> &'static str {
    match preset {
        "20m" => "20分後",
        "1h" => "1時間後",
        "3h" => "3時間後",
        "tomorrow9" => "明日 9:00",
        "monday9" => "来週月曜 9:00",
        "custom" => "日時を指定…",
        _ => "",
    }
}

pub const PRESETS: [&str; 6] = ["20m", "1h", "3h", "tomorrow9", "monday9", "custom"];

/// Short due label for list rows: today `HH:MM`, tomorrow `明日 HH:MM`,
/// otherwise `MM/DD HH:MM`; overdue rows keep the full date.
pub fn due_label(due: i64, now: i64) -> String {
    let Some((year, month, day, hour, minute)) = crate::schedule::parts(due) else {
        return String::new();
    };
    let today = crate::schedule::parts(now);
    let tomorrow = preset_due("tomorrow9", now)
        .and_then(crate::schedule::parts)
        .map(|(y, m, d, _, _)| (y, m, d));
    if today.is_some_and(|(y, m, d, _, _)| (y, m, d) == (year, month, day)) {
        format!("{hour:02}:{minute:02}")
    } else if tomorrow == Some((year, month, day)) {
        format!("明日 {hour:02}:{minute:02}")
    } else if today.is_some_and(|(y, _, _, _, _)| y == year) {
        format!("{month}/{day} {hour:02}:{minute:02}")
    } else {
        format!("{year}/{month}/{day} {hour:02}:{minute:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::{due_count, due_label, mark_missed, parse, preset_due, sort_oldest_first, Entry};

    fn entry(id: &str, due: i64, status: &str) -> Entry {
        Entry {
            id: id.into(),
            room_id: "r".into(),
            room_label: "#general".into(),
            message_id: "m".into(),
            author: "admin".into(),
            username: "admin".into(),
            text: "hi".into(),
            due,
            status: status.into(),
            created: due,
        }
    }

    #[test]
    fn presets_land_where_named() {
        // 2026-12-28 is a Monday (local).
        let now = crate::schedule::parse_local("2026-12-28 01:40").unwrap();
        assert_eq!(
            crate::schedule::format_local(preset_due("20m", now).unwrap()),
            "2026-12-28 02:00"
        );
        assert_eq!(
            crate::schedule::format_local(preset_due("1h", now).unwrap()),
            "2026-12-28 02:40"
        );
        assert_eq!(
            crate::schedule::format_local(preset_due("3h", now).unwrap()),
            "2026-12-28 04:40"
        );
        assert_eq!(
            crate::schedule::format_local(preset_due("tomorrow9", now).unwrap()),
            "2026-12-29 09:00"
        );
        // Monday -> next week's Monday, not today.
        assert_eq!(
            crate::schedule::format_local(preset_due("monday9", now).unwrap()),
            "2027-01-04 09:00"
        );
        // Sunday 2026-12-27 -> tomorrow is Monday.
        let sunday = crate::schedule::parse_local("2026-12-27 23:00").unwrap();
        assert_eq!(
            crate::schedule::format_local(preset_due("monday9", sunday).unwrap()),
            "2026-12-28 09:00"
        );
        assert_eq!(preset_due("custom", now), None);
    }

    #[test]
    fn missed_marking_oldest_first_and_round_trip() {
        let mut entries = vec![
            entry("b", 300, "pending"),
            entry("a", 100, "pending"),
            entry("c", 9_999_999_999, "pending"),
            entry("d", 50, "due"),
        ];
        let missed = mark_missed(&mut entries, 400);
        assert_eq!(
            missed.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(),
            ["a", "b"]
        );
        // Announced once: a second pass finds nothing new.
        assert!(mark_missed(&mut entries, 500).is_empty());
        assert_eq!(due_count(&entries), 3);
        sort_oldest_first(&mut entries);
        assert_eq!(entries[0].id, "d");
        let parsed = parse(
            r#"[{"id":"1","roomId":"r","roomLabel":"general","messageId":"m1","author":"admin","text":"hi","due":100,"status":"due","created":90}]"#,
        );
        assert_eq!(parsed[0].message_id, "m1");
        assert_eq!(parsed[0].status, "due");
        assert!(parse("not json").is_empty());
    }

    #[test]
    fn due_labels() {
        let now = crate::schedule::parse_local("2026-12-28 01:40").unwrap();
        let at = |text: &str| crate::schedule::parse_local(text).unwrap();
        assert_eq!(due_label(at("2026-12-28 10:12"), now), "10:12");
        assert_eq!(due_label(at("2026-12-29 09:00"), now), "明日 09:00");
        assert_eq!(due_label(at("2027-01-04 09:00"), now), "2027/1/4 09:00");
    }
}
