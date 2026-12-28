//! Local scheduled sends. Rocket.Chat 0.74.3 has no scheduled-message
//! API, so entries live in `scheduled.json` in the config directory and
//! fire while the app runs. Entries that came due while the app was off
//! become `missed`: they are never auto-sent on launch; the user picks
//! send-now or a new time in the schedule panel (red badge on the button).

use serde_json::{json, Value};

/// One file to upload right after the scheduled message. Only the path
/// is persisted; bytes are read at send time, so a moved/deleted file
/// fails that entry (message still sends) instead of bloating the JSON.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileRef {
    pub name: String,
    pub mime: String,
    pub path: String,
    pub size: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub id: String,
    pub room_id: String,
    pub room_label: String,
    pub text: String,
    /// Unix seconds, local wall time chosen by the user.
    pub due: i64,
    /// pending | sent | failed | missed
    pub status: String,
    /// Uploaded immediately after the message, in order.
    pub files: Vec<FileRef>,
}

pub fn load() -> Vec<Entry> {
    let path = crate::hosts::config_dir().join("scheduled.json");
    let Ok(text) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    parse(&text)
}

pub fn parse(text: &str) -> Vec<Entry> {
    let Ok(value) = serde_json::from_str::<Value>(text) else {
        return Vec::new();
    };
    value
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
                text: item.get("text")?.as_str()?.to_string(),
                due: item.get("due")?.as_i64()?,
                status: item
                    .get("status")
                    .and_then(|v| v.as_str())
                    .unwrap_or("pending")
                    .to_string(),
                files: item
                    .get("files")
                    .and_then(|v| v.as_array())
                    .into_iter()
                    .flatten()
                    .filter_map(|file| {
                        Some(FileRef {
                            name: file.get("name")?.as_str()?.to_string(),
                            mime: file
                                .get("mime")
                                .and_then(|v| v.as_str())
                                .unwrap_or("")
                                .to_string(),
                            path: file.get("path")?.as_str()?.to_string(),
                            size: file.get("size").and_then(|v| v.as_i64()).unwrap_or(0),
                        })
                    })
                    .collect(),
            })
        })
        .collect()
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
                    "text": entry.text,
                    "due": entry.due,
                    "status": entry.status,
                    "files": entry.files.iter().map(|file| json!({
                        "name": file.name,
                        "mime": file.mime,
                        "path": file.path,
                        "size": file.size,
                    })).collect::<Vec<_>>(),
                })
            })
            .collect(),
    );
    let _ = std::fs::write(dir.join("scheduled.json"), body.to_string());
}

/// Pending entries already due at load time were missed while off.
pub fn mark_missed(entries: &mut [Entry], now: i64) -> usize {
    let mut missed = 0;
    for entry in entries {
        if entry.status == "pending" && entry.due <= now {
            entry.status = "missed".into();
            missed += 1;
        }
    }
    missed
}

pub fn missed_count(entries: &[Entry]) -> i32 {
    entries.iter().filter(|entry| entry.status == "missed").count() as i32
}

/// Unsent entries shown on the scheduled-list button: pending + missed.
/// Sent (and failed) entries do not count.
pub fn unsent_count(entries: &[Entry]) -> i32 {
    entries
        .iter()
        .filter(|entry| entry.status == "pending" || entry.status == "missed")
        .count() as i32
}

pub fn sent_count(entries: &[Entry]) -> i32 {
    entries.iter().filter(|entry| entry.status == "sent").count() as i32
}

/// Drop every sent entry; returns how many were removed.
pub fn clear_sent(entries: &mut Vec<Entry>) -> usize {
    let before = entries.len();
    entries.retain(|entry| entry.status != "sent");
    before - entries.len()
}

/// `YYYY-MM-DD HH:MM` local time to unix seconds.
pub fn parse_local(text: &str) -> Option<i64> {
    use chrono::TimeZone;
    let naive = chrono::NaiveDateTime::parse_from_str(text.trim(), "%Y-%m-%d %H:%M").ok()?;
    chrono::Local
        .from_local_datetime(&naive)
        .single()
        .map(|time| time.timestamp())
}

pub fn format_local(due: i64) -> String {
    use chrono::TimeZone;
    chrono::Local
        .timestamp_opt(due, 0)
        .single()
        .map(|time| time.format("%Y-%m-%d %H:%M").to_string())
        .unwrap_or_default()
}

/// Local `(year, month, day, hour, minute)` of a due time.
pub fn parts(due: i64) -> Option<(i32, u32, u32, u32, u32)> {
    use chrono::{Datelike, TimeZone, Timelike};
    let time = chrono::Local.timestamp_opt(due, 0).single()?;
    Some((
        time.year(),
        time.month(),
        time.day(),
        time.hour(),
        time.minute(),
    ))
}

/// Same local time of day on another date (calendar picker).
pub fn with_date(due: i64, year: i32, month: u32, day: u32) -> Option<i64> {
    let (_, _, _, hour, minute) = parts(due)?;
    parse_local(&format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}"))
}

/// Same local date at another time of day (hour/minute picker).
pub fn with_time(due: i64, hour: u32, minute: u32) -> Option<i64> {
    let (year, month, day, _, _) = parts(due)?;
    parse_local(&format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}"))
}

/// 42 calendar cells (6 weeks, Sunday first) for a month; `None` pads the
/// weeks before the 1st and after the last day.
pub fn calendar(year: i32, month: u32) -> Vec<Option<u32>> {
    use chrono::Datelike;
    let Some(first) = chrono::NaiveDate::from_ymd_opt(year, month, 1) else {
        return vec![None; 42];
    };
    let lead = first.weekday().num_days_from_sunday() as usize;
    let (next_year, next_month) = shift_month(year, month, 1);
    let days = chrono::NaiveDate::from_ymd_opt(next_year, next_month, 1)
        .map(|next| (next - first).num_days() as u32)
        .unwrap_or(30);
    (0..42)
        .map(|index| {
            if index < lead {
                None
            } else {
                let day = (index - lead + 1) as u32;
                (day <= days).then_some(day)
            }
        })
        .collect()
}

pub fn shift_month(year: i32, month: u32, delta: i32) -> (i32, u32) {
    let total = year * 12 + (month as i32 - 1) + delta;
    (total.div_euclid(12), (total.rem_euclid(12) + 1) as u32)
}

pub fn status_label(status: &str) -> &'static str {
    match status {
        "sent" => "送信済み",
        "failed" => "失敗",
        "missed" => "未送信（期限超過）",
        _ => "待機中",
    }
}

#[cfg(test)]
mod tests {
    use super::{
        calendar, clear_sent, format_local, mark_missed, missed_count, parse, parse_local,
        parts, sent_count, shift_month, unsent_count, with_date, with_time, Entry,
    };

    #[test]
    fn calendar_picker_cells_and_parts() {
        // 2027-01-01 is a Friday: 5 leading blanks in a Sunday-first grid.
        let cells = calendar(2027, 1);
        assert_eq!(cells.len(), 42);
        assert_eq!(&cells[..6], &[None, None, None, None, None, Some(1)]);
        assert_eq!(cells.iter().flatten().count(), 31);
        // February in a leap year.
        assert_eq!(calendar(2028, 2).iter().flatten().count(), 29);
        assert_eq!(shift_month(2026, 12, 1), (2027, 1));
        assert_eq!(shift_month(2027, 1, -1), (2026, 12));
        assert_eq!(shift_month(2026, 12, 14), (2028, 2));

        let due = parse_local("2026-12-21 15:30").unwrap();
        assert_eq!(parts(due), Some((2026, 12, 21, 15, 30)));
        // Arbitrary future date keeps the time; arbitrary time keeps the date.
        assert_eq!(
            format_local(with_date(due, 2027, 3, 9).unwrap()),
            "2027-03-09 15:30"
        );
        assert_eq!(
            format_local(with_time(due, 9, 5).unwrap()),
            "2026-12-21 09:05"
        );
        assert_eq!(with_date(due, 2027, 2, 30), None);
    }

    #[test]
    fn missed_marking_and_round_trip() {
        let mut entries = vec![
            Entry {
                id: "1".into(),
                room_id: "r".into(),
                room_label: "#general".into(),
                text: "hi".into(),
                due: 100,
                status: "pending".into(),
                files: Vec::new(),
            },
            Entry {
                id: "2".into(),
                room_id: "r".into(),
                room_label: "#general".into(),
                text: "later".into(),
                due: 9_999_999_999,
                status: "pending".into(),
                files: vec![super::FileRef {
                    name: "a.png".into(),
                    mime: "image/png".into(),
                    path: "C:\\tmp\\a.png".into(),
                    size: 12,
                }],
            },
        ];
        assert_eq!(mark_missed(&mut entries, 200), 1);
        assert_eq!(missed_count(&entries), 1);
        let due = parse_local("2030-01-02 03:04").unwrap();
        assert_eq!(format_local(due), "2030-01-02 03:04");
        let parsed = parse(
            r#"[{"id":"1","roomId":"r","roomLabel":"general","text":"hi","due":100,"status":"missed","files":[{"name":"a.png","mime":"image/png","path":"C:/tmp/a.png","size":12}]}]"#,
        );
        assert_eq!(parsed[0].status, "missed");
        assert_eq!(parsed[0].files.len(), 1);
        assert_eq!(parsed[0].files[0].name, "a.png");
        // Entries saved before attachments existed still parse.
        let old = parse(
            r#"[{"id":"2","roomId":"r","roomLabel":"g","text":"hi","due":100,"status":"pending"}]"#,
        );
        assert!(old[0].files.is_empty());
    }

    #[test]
    fn unsent_count_and_clear_sent() {
        let mk = |id: &str, status: &str| Entry {
            id: id.into(),
            room_id: "r".into(),
            room_label: "#general".into(),
            text: "hi".into(),
            due: 100,
            status: status.into(),
            files: Vec::new(),
        };
        let mut entries = vec![
            mk("1", "pending"),
            mk("2", "missed"),
            mk("3", "sent"),
            mk("4", "sent"),
            mk("5", "failed"),
        ];
        assert_eq!(unsent_count(&entries), 2);
        assert_eq!(sent_count(&entries), 2);
        assert_eq!(clear_sent(&mut entries), 2);
        assert_eq!(entries.len(), 3);
        assert!(entries.iter().all(|entry| entry.status != "sent"));
        assert_eq!(unsent_count(&entries), 2);
    }
}
