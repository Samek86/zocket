//! Fake workspace for the spike. Each room has its own history.

/// One row in the message list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineDraft {
    pub sender: &'static str,
    pub initials: &'static str,
    pub body: String,
    pub time: String,
    pub show_header: bool,
    pub color: i32,
}

/// A room that can appear in the sidebar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoomDraft {
    pub id: u32,
    pub name: &'static str,
    pub topic: &'static str,
    pub kind: &'static str,
    pub unread: i32,
    pub mentions: i32,
    pub favorite: bool,
    pub initials: &'static str,
    pub color: i32,
}

/// One sidebar row: a section label or a room.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SideRow {
    pub room_id: i32,
    pub label: String,
    pub kind: &'static str,
    pub unread: i32,
    pub mentions: i32,
    pub initials: String,
    pub color: i32,
    pub selected: bool,
}

pub const DEVELOP_ID: u32 = 0;
pub const LONG_ID: u32 = 5;

const SENDERS: &[(&str, &str, i32)] = &[
    ("鈴木 陽子", "鈴", 0),
    ("佐藤 健", "佐", 1),
    ("高橋 大輔", "高", 2),
    ("伊藤 さくら", "伊", 3),
    ("渡辺 誠", "渡", 4),
    ("田中", "田", 5),
];

const BODIES: &[&str] = &[
    "おはようございます。今日のスタンドアップは10時からです。",
    "了解しました。資料を共有します。",
    "ビルドは通りました。起動時間だけまだ測っていません。",
    "この行は少し長くして、折り返したときにメッセージ全体を選択できるかを見るための文章です。選択は折り返しをまたいで、最後の句点まで届く必要があります。",
    "絵文字も混ぜます 👍",
    "未読の件、先に見ておきます。",
    "メンションありがとうございます。午後に返します。",
    "リストは仮想化しているので、件数を増やしても画面の外の行は作りません。",
    "シフトとエンターで改行、エンターだけで送信です。",
    "変換中のエンターは確定だけで、送信には使わないでください。",
];

pub fn rooms() -> Vec<RoomDraft> {
    let mut rooms = vec![
        RoomDraft {
            id: DEVELOP_ID,
            name: "開発",
            topic: "スプリント 24 — クライアント刷新",
            kind: "channel",
            unread: 0,
            mentions: 0,
            favorite: true,
            initials: "#",
            color: 0,
        },
        RoomDraft {
            id: 1,
            name: "高橋 大輔",
            topic: "ダイレクトメッセージ",
            kind: "dm",
            unread: 0,
            mentions: 0,
            favorite: true,
            initials: "高",
            color: 2,
        },
        RoomDraft {
            id: 2,
            name: "general",
            topic: "全員",
            kind: "channel",
            unread: 0,
            mentions: 0,
            favorite: false,
            initials: "#",
            color: 0,
        },
        RoomDraft {
            id: 3,
            name: "お知らせ",
            topic: "アナウンス",
            kind: "channel",
            unread: 2,
            mentions: 0,
            favorite: false,
            initials: "#",
            color: 0,
        },
        RoomDraft {
            id: 4,
            name: "品質管理",
            topic: "不具合と再現手順",
            kind: "private",
            unread: 0,
            mentions: 1,
            favorite: false,
            initials: "#",
            color: 0,
        },
        RoomDraft {
            id: LONG_ID,
            name: "雑談",
            topic: "長い履歴",
            kind: "channel",
            unread: 12,
            mentions: 0,
            favorite: false,
            initials: "#",
            color: 0,
        },
        RoomDraft {
            id: 6,
            name: "佐藤 健",
            topic: "ダイレクトメッセージ",
            kind: "dm",
            unread: 1,
            mentions: 0,
            favorite: false,
            initials: "佐",
            color: 1,
        },
        RoomDraft {
            id: 7,
            name: "鈴木 陽子",
            topic: "ダイレクトメッセージ",
            kind: "dm",
            unread: 0,
            mentions: 0,
            favorite: false,
            initials: "鈴",
            color: 0,
        },
        RoomDraft {
            id: 8,
            name: "伊藤 さくら",
            topic: "ダイレクトメッセージ",
            kind: "dm",
            unread: 0,
            mentions: 1,
            favorite: false,
            initials: "伊",
            color: 3,
        },
        RoomDraft {
            id: 9,
            name: "渡辺 誠",
            topic: "ダイレクトメッセージ",
            kind: "dm",
            unread: 0,
            mentions: 0,
            favorite: false,
            initials: "渡",
            color: 4,
        },
    ];
    let extra = ["設計", "営業", "サポート", "広報", "経理", "人事"];
    for (offset, name) in extra.into_iter().enumerate() {
        rooms.push(RoomDraft {
            id: 10 + offset as u32,
            name,
            topic: "チャンネル",
            kind: "channel",
            unread: if offset == 1 { 3 } else { 0 },
            mentions: 0,
            favorite: false,
            initials: "#",
            color: 0,
        });
    }
    rooms
}

pub fn room_by_id(rooms: &[RoomDraft], id: u32) -> Option<&RoomDraft> {
    rooms.iter().find(|room| room.id == id)
}

/// Opening a room clears its unread count and mention badge.
pub fn mark_read(rooms: &mut [RoomDraft], id: u32) {
    for room in rooms.iter_mut().filter(|room| room.id == id) {
        room.unread = 0;
        room.mentions = 0;
    }
}

pub fn unread_of(rooms: &[RoomDraft], id: u32) -> i32 {
    rooms
        .iter()
        .find(|room| room.id == id)
        .map(|room| room.unread)
        .unwrap_or(0)
}

/// Sidebar rows, favorites first, then channels, then direct messages.
pub fn side_rows(rooms: &[RoomDraft], selected: u32, filter: &str) -> Vec<SideRow> {
    let filter = filter.trim();
    let matches = |room: &RoomDraft| filter.is_empty() || room.name.contains(filter);
    let mut rows = Vec::new();
    push_section(&mut rows, rooms, selected, "お気に入り", |room| {
        room.favorite && matches(room)
    });
    push_section(&mut rows, rooms, selected, "チャンネル", |room| {
        room.kind != "dm" && matches(room)
    });
    push_section(
        &mut rows,
        rooms,
        selected,
        "ダイレクトメッセージ",
        |room| room.kind == "dm" && matches(room),
    );
    rows
}

fn push_section(
    rows: &mut Vec<SideRow>,
    rooms: &[RoomDraft],
    selected: u32,
    title: &str,
    include: impl Fn(&RoomDraft) -> bool,
) {
    let matched: Vec<_> = rooms.iter().filter(|room| include(room)).collect();
    if matched.is_empty() {
        return;
    }
    rows.push(SideRow {
        room_id: -1,
        label: title.to_string(),
        kind: "section",
        unread: 0,
        mentions: 0,
        initials: String::new(),
        color: 0,
        selected: false,
    });
    for room in matched {
        rows.push(SideRow {
            room_id: room.id as i32,
            label: room.name.to_string(),
            kind: room.kind,
            unread: room.unread,
            mentions: room.mentions,
            initials: room.initials.to_string(),
            color: room.color,
            selected: room.id == selected,
        });
    }
}

pub fn history(room_id: u32) -> Vec<LineDraft> {
    if room_id == DEVELOP_ID {
        return develop_history();
    }
    let count = if room_id == LONG_ID {
        300
    } else {
        8 + (room_id as usize % 5)
    };
    let mut lines = Vec::with_capacity(count);
    let mut previous: Option<&str> = None;
    for index in 0..count {
        let (sender, initials, color) = SENDERS[(index / 2 + room_id as usize) % SENDERS.len()];
        let body = if index == 3 && room_id != LONG_ID {
            format!(
                "{}\n折り返した続きの行です。部屋 {room_id} の履歴です。",
                BODIES[index % BODIES.len()]
            )
        } else {
            format!(
                "{}（{}）",
                BODIES[index % BODIES.len()],
                room_label(room_id)
            )
        };
        let minutes = 9 * 60 + (index as u32 % (10 * 60));
        let show_header = previous != Some(sender);
        previous = Some(sender);
        lines.push(LineDraft {
            sender,
            initials,
            body,
            time: format!("{:02}:{:02}", minutes / 60, minutes % 60),
            show_header,
            color,
        });
    }
    lines
}

fn room_label(room_id: u32) -> &'static str {
    room_by_id(&rooms(), room_id)
        .map(|room| room.name)
        .unwrap_or("room")
}

fn develop_history() -> Vec<LineDraft> {
    let raw = [
        (
            "鈴木 陽子",
            "鈴",
            0,
            "助かります。リリースノートの草案を共有します。",
            "10:16",
            true,
        ),
        (
            "鈴木 陽子",
            "鈴",
            0,
            "必要なら図面のほうも共有します。",
            "10:16",
            false,
        ),
        (
            "佐藤 健",
            "佐",
            1,
            "ありがとうございます。午後に目を通します。",
            "10:17",
            true,
        ),
        (
            "高橋 大輔",
            "高",
            2,
            "APIのタイムアウトを、いったん8秒に戻してみました。\n\nconst timeout = 8000;\nclient.setTimeout(timeout);\n\nまだ不安定なら、また相談させてください。",
            "10:21",
            true,
        ),
        (
            "伊藤 さくら",
            "伊",
            3,
            "了解です。明日の定例で資料を見ます。\nこの2行目まで、一度のドラッグで選択できる必要があります。",
            "10:28",
            true,
        ),
    ];
    raw.into_iter()
        .map(
            |(sender, initials, color, body, time, show_header)| LineDraft {
                sender,
                initials,
                body: body.to_string(),
                time: time.to_string(),
                show_header,
                color,
            },
        )
        .collect()
}

pub fn header_for_next(previous_sender: Option<&str>, sender: &str) -> bool {
    previous_sender != Some(sender)
}

/// Clipboard text for one message, including the sender line.
pub fn copy_message(sender: &str, time: &str, body: &str) -> String {
    format!("{sender} {time}\n{body}")
}

/// Clipboard text for every message in the open room.
pub fn copy_transcript(lines: &[LineDraft]) -> String {
    let mut out = String::new();
    for line in lines {
        if line.show_header {
            if !out.is_empty() {
                out.push('\n');
            }
            out.push_str(line.sender);
            out.push(' ');
            out.push_str(&line.time);
            out.push('\n');
        }
        out.push_str(&line.body);
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{
        copy_message, copy_transcript, header_for_next, history, mark_read, rooms, side_rows,
        unread_of, DEVELOP_ID, LONG_ID,
    };

    #[test]
    fn opening_a_room_clears_its_unread_badge() {
        let mut rooms = rooms();
        assert_eq!(unread_of(&rooms, 3), 2);
        assert_eq!(unread_of(&rooms, LONG_ID), 12);
        mark_read(&mut rooms, 3);
        assert_eq!(unread_of(&rooms, 3), 0);
        assert_eq!(unread_of(&rooms, LONG_ID), 12);
        let rows = side_rows(&rooms, 3, "");
        let notice = rows.iter().find(|row| row.label == "お知らせ").unwrap();
        assert!(notice.selected);
        assert_eq!(notice.unread, 0);
    }

    #[test]
    fn each_room_has_its_own_history() {
        let develop = history(DEVELOP_ID);
        let chat = history(LONG_ID);
        let general = history(2);
        assert!(develop[0].body.contains("リリースノート"));
        assert_eq!(chat.len(), 300);
        assert!(general.len() < 20);
        assert_ne!(develop[0].body, general[0].body);
        assert!(develop.iter().any(|line| line.body.contains('\n')));
        assert!(chat.windows(2).any(|pair| !pair[1].show_header));
    }

    #[test]
    fn sections_and_filter() {
        let rooms = rooms();
        let rows = side_rows(&rooms, DEVELOP_ID, "");
        assert!(rows
            .iter()
            .any(|row| row.kind == "section" && row.label == "お気に入り"));
        assert!(rows
            .iter()
            .any(|row| row.kind == "section" && row.label == "チャンネル"));
        assert!(rows
            .iter()
            .any(|row| row.kind == "section" && row.label == "ダイレクトメッセージ"));
        let filtered = side_rows(&rooms, DEVELOP_ID, "佐藤");
        assert!(filtered
            .iter()
            .all(|row| row.kind == "section" || row.label.contains("佐藤")));
        assert!(filtered.iter().any(|row| row.label == "佐藤 健"));
    }

    #[test]
    fn copy_message_keeps_newlines_and_transcript_joins_rooms() {
        let copied = copy_message("高橋 大輔", "10:21", "一行目\n二行目");
        assert_eq!(copied, "高橋 大輔 10:21\n一行目\n二行目");
        let lines = history(DEVELOP_ID);
        let transcript = copy_transcript(&lines);
        assert!(transcript.contains("鈴木 陽子 10:16\n"));
        assert!(transcript.contains("必要なら図面"));
        assert!(transcript.contains("const timeout = 8000;"));
        assert!(header_for_next(Some("鈴木 陽子"), "佐藤 健"));
        assert!(!header_for_next(Some("鈴木 陽子"), "鈴木 陽子"));
    }
}
