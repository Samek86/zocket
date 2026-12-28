//! Catch-up inbox (Zocket.Chat-only): every unread message across
//! rooms in one priority list, oldest first within a priority:
//! overdue reminder > direct mention > DM > favorite room > group
//! mention (@all/@here) > unread. Muted rooms are excluded. Fetching
//! uses `loadHistory` only and never marks anything read; marking
//! read is an explicit per-item action.

use zocket_protocol::ChatMessage;

#[derive(Clone, Debug, PartialEq)]
pub struct RoomSnap {
    pub id: String,
    pub label: String,
    pub kind: String,
    pub unread: i32,
    pub user_mentions: i32,
    pub group_mentions: i32,
    pub favorite: bool,
    pub muted: bool,
    /// Last-seen timestamp (ISO), empty when never read.
    pub ls: String,
    pub attempts: u8,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub key: String,
    /// 0 reminder, 1 direct mention, 2 DM, 3 favorite, 4 group
    /// mention, 5 unread.
    pub priority: u8,
    /// Chip category: reminder | mention | dm | unread.
    pub category: String,
    pub tag: String,
    pub room_id: String,
    pub room_label: String,
    pub message_id: String,
    /// Reminder entry id for priority 0, else empty.
    pub reminder_id: String,
    pub author: String,
    pub username: String,
    pub text: String,
    /// ISO timestamp; reminders carry their due time formatted.
    pub ts: String,
    pub time_label: String,
    pub unread: i32,
}

pub fn muted(sub: &serde_json::Value) -> bool {
    sub.get("disableNotifications")
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
        || sub.get("desktopNotifications").and_then(|v| v.as_str()) == Some("nothing")
}

/// Sidebar badge before the list is fetched: unread messages in
/// non-muted rooms plus overdue reminders.
pub fn badge_count(rooms: &[RoomSnap], due_reminders: i32) -> i32 {
    rooms
        .iter()
        .filter(|room| !room.muted)
        .map(|room| room.unread.max(0))
        .sum::<i32>()
        + due_reminders.max(0)
}

fn mention_kind(message: &ChatMessage, me: &str) -> (bool, bool) {
    let mut direct = false;
    let mut group = false;
    for mention in message
        .raw
        .get("mentions")
        .and_then(|v| v.as_array())
        .into_iter()
        .flatten()
    {
        match mention.get("username").and_then(|v| v.as_str()) {
            Some(name) if name == me => direct = true,
            Some("all") | Some("here") => group = true,
            _ => {}
        }
    }
    (direct, group)
}

/// Classify one unread message. `None` for own/system messages.
pub fn classify(room: &RoomSnap, message: &ChatMessage, me: &str) -> Option<Item> {
    if message.username == me || !message.kind.is_empty() {
        return None;
    }
    let (direct, group) = mention_kind(message, me);
    let (priority, category, tag) = if direct {
        (1, "mention", "メンション")
    } else if room.kind == "d" {
        (2, "dm", "DM")
    } else if room.favorite {
        (3, "unread", "お気に入り")
    } else if group {
        (4, "mention", "@all")
    } else {
        (5, "unread", "未読")
    };
    Some(Item {
        key: format!("{}:{}", room.id, message.id),
        priority,
        category: category.into(),
        tag: tag.into(),
        room_id: room.id.clone(),
        room_label: room.label.clone(),
        message_id: message.id.clone(),
        reminder_id: String::new(),
        author: if message.name.is_empty() {
            message.username.clone()
        } else {
            message.name.clone()
        },
        username: message.username.clone(),
        text: message.text.chars().take(200).collect(),
        ts: message.ts.clone(),
        time_label: time_label(&message.ts),
        unread: room.unread,
    })
}

pub fn reminder_item(entry: &crate::reminders::Entry, now: i64) -> Item {
    Item {
        key: format!("reminder:{}", entry.id),
        priority: 0,
        category: "reminder".into(),
        tag: "リマインド".into(),
        room_id: entry.room_id.clone(),
        room_label: entry.room_label.clone(),
        message_id: entry.message_id.clone(),
        reminder_id: entry.id.clone(),
        author: entry.author.clone(),
        username: if entry.username.is_empty() {
            entry.author.clone()
        } else {
            entry.username.clone()
        },
        text: entry.text.clone(),
        ts: crate::schedule::format_local(entry.due),
        time_label: crate::reminders::due_label(entry.due, now),
        unread: 0,
    }
}

/// Priority first, oldest first inside a priority.
pub fn sort_items(items: &mut [Item]) {
    items.sort_by(|a, b| {
        a.priority
            .cmp(&b.priority)
            .then(a.ts.cmp(&b.ts))
            .then(a.key.cmp(&b.key))
    });
}

pub fn filtered<'a>(items: &'a [Item], filter: &str) -> Vec<&'a Item> {
    items
        .iter()
        .filter(|item| filter == "all" || item.category == filter)
        .collect()
}

pub fn chip_counts(items: &[Item]) -> Vec<(&'static str, &'static str, usize)> {
    [
        ("all", "すべて"),
        ("mention", "メンション"),
        ("dm", "DM"),
        ("unread", "未読"),
        ("reminder", "リマインド"),
    ]
    .into_iter()
    .map(|(id, label)| {
        let count = if id == "all" {
            items.len()
        } else {
            items.iter().filter(|item| item.category == id).count()
        };
        (id, label, count)
    })
    .collect()
}

/// `HH:MM` today, `MM/DD HH:MM` otherwise, from an ISO timestamp
/// converted to local time. Falls back to the raw time slice.
pub fn time_label(ts: &str) -> String {
    if let Ok(parsed) = chrono::DateTime::parse_from_rfc3339(ts) {
        let local = parsed.with_timezone(&chrono::Local);
        let today = chrono::Local::now().date_naive();
        if local.date_naive() == today {
            return local.format("%H:%M").to_string();
        }
        return local.format("%m/%d %H:%M").to_string();
    }
    ts.get(11..16).unwrap_or("").to_string()
}

/// User-facing summary when some rooms could not be fetched, so an
/// empty or partial list never silently reads as "no unread".
pub fn failure_notice(failed_rooms: usize) -> Option<String> {
    if failed_rooms == 0 {
        None
    } else {
        Some(format!(
            "{failed_rooms}件の部屋の未読を取得できませんでした"
        ))
    }
}

pub fn is_rate_limited(error: &str) -> bool {
    let lower = error.to_lowercase();
    lower.contains("too-many-requests")
        || lower.contains("too many requests")
        || lower.contains("429")
        || lower.contains("rate limit")
}

#[cfg(test)]
mod tests {
    use super::{
        badge_count, chip_counts, classify, failure_notice, filtered, is_rate_limited, sort_items,
        Item, RoomSnap,
    };
    use serde_json::json;
    use zocket_protocol::ChatMessage;

    fn room(kind: &str, favorite: bool) -> RoomSnap {
        RoomSnap {
            id: "r1".into(),
            label: "#general".into(),
            kind: kind.into(),
            unread: 3,
            user_mentions: 0,
            group_mentions: 0,
            favorite,
            muted: false,
            ls: String::new(),
            attempts: 0,
        }
    }

    fn message(username: &str, mentions: serde_json::Value, ts: &str) -> ChatMessage {
        ChatMessage {
            id: format!("m-{ts}"),
            room_id: "r1".into(),
            text: "hi".into(),
            username: username.into(),
            name: username.into(),
            ts: ts.into(),
            kind: String::new(),
            raw: json!({"mentions": mentions}),
        }
    }

    #[test]
    fn priority_order_and_categories() {
        let me = "admin";
        let direct = classify(
            &room("c", false),
            &message("a", json!([{"username": "admin"}]), "2026-12-28T01:00:00.000Z"),
            me,
        )
        .unwrap();
        assert_eq!((direct.priority, direct.category.as_str()), (1, "mention"));
        let dm = classify(&room("d", false), &message("a", json!([]), "2026-12-28T00:00:00.000Z"), me).unwrap();
        assert_eq!(dm.priority, 2);
        let fav = classify(&room("c", true), &message("a", json!([{"username": "all"}]), "2026-12-28T00:00:00.000Z"), me).unwrap();
        assert_eq!(fav.priority, 3, "favorite beats group mention");
        let group = classify(&room("c", false), &message("a", json!([{"username": "here"}]), "2026-12-28T00:00:00.000Z"), me).unwrap();
        assert_eq!((group.priority, group.category.as_str()), (4, "mention"));
        let plain = classify(&room("c", false), &message("a", json!([]), "2026-12-28T00:00:00.000Z"), me).unwrap();
        assert_eq!(plain.priority, 5);
        // Own and system messages never enter the inbox.
        assert!(classify(&room("c", false), &message("admin", json!([]), "2026-12-28T00:00:00.000Z"), me).is_none());
        let mut system = message("a", json!([]), "2026-12-28T00:00:00.000Z");
        system.kind = "uj".into();
        assert!(classify(&room("c", false), &system, me).is_none());

        let mut items = vec![plain, group, direct, dm];
        sort_items(&mut items);
        assert_eq!(
            items.iter().map(|i| i.priority).collect::<Vec<_>>(),
            [1, 2, 4, 5]
        );
        assert_eq!(filtered(&items, "mention").len(), 2);
        let chips = chip_counts(&items);
        assert_eq!(chips[0].2, 4);
        assert_eq!(chips[1].2, 2);
    }

    #[test]
    fn badge_excludes_muted_and_rate_errors() {
        let mut rooms = vec![room("c", false), room("d", false)];
        rooms[1].muted = true;
        rooms[1].unread = 10;
        assert_eq!(badge_count(&rooms, 2), 5);
        assert!(is_rate_limited("error-too-many-requests"));
        assert!(is_rate_limited("HTTP 429"));
        assert!(!is_rate_limited("not found"));
        let _: Option<Item> = None;
    }

    #[test]
    fn failure_notice_only_when_rooms_failed() {
        assert_eq!(failure_notice(0), None);
        assert_eq!(
            failure_notice(3).as_deref(),
            Some("3件の部屋の未読を取得できませんでした")
        );
    }
}
