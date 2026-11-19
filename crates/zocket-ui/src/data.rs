//! Fixed sample data for the spike. Nothing here talks to a server.

/// One row in the message list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineDraft {
    pub sender: &'static str,
    pub body: String,
    pub time: String,
    pub show_header: bool,
}

/// Sidebar row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoomDraft {
    pub name: &'static str,
    pub kind: &'static str,
    pub unread: i32,
    pub mentions: i32,
}

const SENDERS: &[&str] = &["田中", "佐藤", "鈴木", "高橋", "渡辺", "伊藤"];

const BODIES: &[&str] = &[
    "おはようございます。今日のスタンドアップは10時からです。",
    "了解しました。資料を #zocket に置いておきます。",
    "ビルドは通りました。起動時間だけまだ測っていません。",
    "日本語入力の下線がキャレットの位置に出るか、あとで確認します。",
    "この行は少し長くして、折り返したときに選択とコピーができるかを見るための文章です。",
    "絵文字も混ぜます 👍 🎉",
    "未読の件、先に見ておきます。",
    "メンションありがとうございます。午後に返します。",
    "リストは仮想化しているので、300件でも全部をウィジェットにしません。",
    "シフトとエンターで改行、エンターだけで送信です。",
    "変換中のエンターは確定だけで、送信には使わないでください。",
    "ウィンドウを切り替えても、変換中の文字が欠けないかを見ます。",
    "スクロールしても先頭のメッセージは残っています。",
    "フォントは Noto Sans JP を同梱しています。",
    "サイドバーの赤い数字は未読、橙はメンションです。",
];

/// Thirty rooms: channels, one private group, and direct messages.
pub fn rooms() -> Vec<RoomDraft> {
    let mut rooms = vec![
        RoomDraft {
            name: "#general",
            kind: "channel",
            unread: 4,
            mentions: 1,
        },
        RoomDraft {
            name: "#zocket",
            kind: "channel",
            unread: 12,
            mentions: 3,
        },
        RoomDraft {
            name: "#design",
            kind: "channel",
            unread: 0,
            mentions: 0,
        },
        RoomDraft {
            name: "#random",
            kind: "channel",
            unread: 2,
            mentions: 0,
        },
        RoomDraft {
            name: "leadership",
            kind: "private",
            unread: 1,
            mentions: 1,
        },
    ];
    let people = [
        "田中",
        "佐藤",
        "鈴木",
        "高橋",
        "渡辺",
        "伊藤",
        "山本",
        "中村",
        "小林",
        "加藤",
        "吉田",
        "山田",
        "佐々木",
        "山口",
        "松本",
        "井上",
        "木村",
        "林",
        "斎藤",
        "清水",
        "山崎",
        "森",
        "池田",
        "橋本",
        "阿部",
    ];
    for (index, name) in people.into_iter().enumerate() {
        let unread = if index % 4 == 0 {
            (index as i32 % 7) + 1
        } else {
            0
        };
        let mentions = if index % 5 == 0 { 1 } else { 0 };
        rooms.push(RoomDraft {
            name,
            kind: "dm",
            unread,
            mentions,
        });
    }
    debug_assert_eq!(rooms.len(), 30);
    rooms
}

/// Three hundred messages, grouped when the same sender speaks twice in a row.
pub fn initial_lines() -> Vec<LineDraft> {
    let mut lines = Vec::with_capacity(300);
    let mut previous: Option<&str> = None;
    for index in 0..300 {
        // Two messages from the same person, then the next person.
        let sender = SENDERS[(index / 2) % SENDERS.len()];
        let body = BODIES[index % BODIES.len()];
        let minutes = 9 * 60 + (index as u32 % (12 * 60));
        let time = format!("{:02}:{:02}", minutes / 60, minutes % 60);
        let show_header = previous != Some(sender);
        previous = Some(sender);
        lines.push(LineDraft {
            sender,
            body: body.to_string(),
            time,
            show_header,
        });
    }
    lines
}

/// Header is shown when the sender changes, including the first row.
pub fn header_for_next(previous_sender: Option<&str>, sender: &str) -> bool {
    previous_sender != Some(sender)
}

#[cfg(test)]
mod tests {
    use super::{header_for_next, initial_lines, rooms};

    #[test]
    fn sidebar_has_thirty_rooms() {
        let rooms = rooms();
        assert_eq!(rooms.len(), 30);
        assert!(rooms
            .iter()
            .any(|room| room.name == "#zocket" && room.mentions > 0));
        assert!(rooms.iter().any(|room| room.kind == "private"));
        assert!(rooms.iter().any(|room| room.kind == "dm"));
    }

    #[test]
    fn history_has_three_hundred_grouped_rows() {
        let lines = initial_lines();
        assert_eq!(lines.len(), 300);
        assert!(lines[0].show_header);
        assert!(lines.iter().any(|line| !line.show_header));
        assert!(lines.iter().all(|line| !line.body.is_empty()));
        for window in lines.windows(2) {
            let grouped = window[0].sender == window[1].sender;
            assert_eq!(!window[1].show_header, grouped);
        }
    }

    #[test]
    fn header_follows_the_previous_sender() {
        assert!(header_for_next(None, "田中"));
        assert!(!header_for_next(Some("田中"), "田中"));
        assert!(header_for_next(Some("田中"), "佐藤"));
    }
}
