use crate::Room;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SideEntry {
    pub section: bool,
    pub id: String,
    pub label: String,
    pub kind: String,
    pub unread: i32,
    pub alert: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeaderAction {
    pub id: &'static str,
    pub title: &'static str,
    pub icon: &'static str,
    pub in_more: bool,
}

/// Sidebar rows for the 0.74.3 defaults: group by type, favorites on,
/// unread-on-top off. Favorites are removed from the type groups.
pub fn sidebar(
    rooms: &[Room],
    filter: &str,
    show_unread: bool,
    show_favorites: bool,
) -> Vec<SideEntry> {
    let filter = filter.trim().to_lowercase();
    let mut open: Vec<&Room> = rooms
        .iter()
        .filter(|room| room.open)
        .filter(|room| filter.is_empty() || room.name.to_lowercase().contains(&filter))
        .collect();
    open.sort_by_key(|room| room.name.to_lowercase());

    let mut rows = Vec::new();
    if show_unread {
        let unread: Vec<&Room> = open.iter().copied().filter(|room| room.alert).collect();
        push_section(&mut rows, "Unread", unread);
    }
    let favorite_ids: Vec<String> = if show_favorites {
        let fav: Vec<&Room> = open.iter().copied().filter(|room| room.favorite).collect();
        let ids = fav.iter().map(|room| room.id.clone()).collect();
        push_section(&mut rows, "Favorites", fav);
        ids
    } else {
        Vec::new()
    };
    for (title, kind) in [
        ("Channels", "c"),
        ("Private Groups", "p"),
        ("Direct Messages", "d"),
    ] {
        let group: Vec<&Room> = open
            .iter()
            .copied()
            .filter(|room| {
                room.kind == kind
                    && !favorite_ids.iter().any(|id| id == &room.id)
                    && !(show_unread && room.alert)
            })
            .collect();
        push_section(&mut rows, title, group);
    }
    rows
}

fn push_section(rows: &mut Vec<SideEntry>, title: &str, rooms: Vec<&Room>) {
    let rooms: Vec<&Room> = rooms.into_iter().collect();
    if rooms.is_empty() {
        return;
    }
    rows.push(SideEntry {
        section: true,
        id: String::new(),
        label: title.to_string(),
        kind: "section".to_string(),
        unread: 0,
        alert: false,
    });
    for room in rooms {
        rows.push(SideEntry {
            section: false,
            id: room.id.clone(),
            label: room.name.clone(),
            kind: room.kind.clone(),
            unread: room.unread,
            alert: room.alert,
        });
    }
}

/// Room-header actions in `TabBar` order. The bar shows the first four; the
/// rest sit behind the kebab (`TabBar.size` defaults to 4). Threads and
/// discussions are not in 0.74.3. The video button is off unless WebRTC is
/// enabled, which it is not by default, so it is not in this list.
pub fn header_actions(kind: &str) -> Vec<HeaderAction> {
    let mut actions = vec![
        HeaderAction {
            id: "info",
            title: "Room Info",
            icon: "info-circled",
            in_more: false,
        },
        HeaderAction {
            id: "search",
            title: "Search Messages",
            icon: "magnifier",
            in_more: false,
        },
    ];
    if kind == "d" {
        actions.push(HeaderAction {
            id: "user",
            title: "User Info",
            icon: "user",
            in_more: false,
        });
        actions.push(HeaderAction {
            id: "files",
            title: "Files",
            icon: "clip",
            in_more: false,
        });
    } else {
        actions.push(HeaderAction {
            id: "members",
            title: "Members",
            icon: "team",
            in_more: false,
        });
        actions.push(HeaderAction {
            id: "add",
            title: "Add users",
            icon: "user-plus",
            in_more: false,
        });
        actions.push(HeaderAction {
            id: "files",
            title: "Files",
            icon: "clip",
            in_more: true,
        });
        actions.push(HeaderAction {
            id: "mentions",
            title: "Mentions",
            icon: "at",
            in_more: true,
        });
    }
    actions.extend([
        HeaderAction {
            id: "starred",
            title: "Starred",
            icon: "star",
            in_more: true,
        },
        HeaderAction {
            id: "shortcuts",
            title: "Keyboard Shortcuts",
            icon: "keyboard",
            in_more: true,
        },
        HeaderAction {
            id: "pinned",
            title: "Pinned",
            icon: "pin",
            in_more: true,
        },
        HeaderAction {
            id: "notifications",
            title: "Notifications",
            icon: "bell",
            in_more: true,
        },
    ]);
    actions
}

#[cfg(test)]
mod tests {
    use super::{header_actions, sidebar};
    use crate::Room;

    fn room(id: &str, kind: &str, name: &str, favorite: bool, alert: bool) -> Room {
        Room {
            id: id.into(),
            kind: kind.into(),
            name: name.into(),
            topic: String::new(),
            unread: if alert { 2 } else { 0 },
            alert,
            favorite,
            open: true,
            last_message: String::new(),
            users_count: 1,
        }
    }

    #[test]
    fn default_groups_put_favorites_ahead_of_types() {
        let rooms = vec![
            room("1", "c", "zocket", false, false),
            room("2", "c", "general", true, false),
            room("3", "p", "leadership", false, false),
            room("4", "d", "tester", false, true),
        ];
        let rows = sidebar(&rooms, "", false, true);
        let labels: Vec<&str> = rows.iter().map(|row| row.label.as_str()).collect();
        assert_eq!(
            labels,
            vec![
                "Favorites",
                "general",
                "Channels",
                "zocket",
                "Private Groups",
                "leadership",
                "Direct Messages",
                "tester",
            ]
        );
    }

    #[test]
    fn unread_on_top_is_opt_in() {
        let rooms = vec![room("4", "d", "tester", false, true)];
        let off = sidebar(&rooms, "", false, true);
        assert!(off.iter().any(|row| row.label == "Direct Messages"));
        assert!(!off.iter().any(|row| row.label == "Unread"));
        let on = sidebar(&rooms, "", true, true);
        assert_eq!(on[0].label, "Unread");
        assert!(!on.iter().any(|row| row.label == "Direct Messages"));
    }

    #[test]
    fn channel_header_keeps_the_first_four_visible() {
        let actions = header_actions("c");
        let visible: Vec<&str> = actions
            .iter()
            .filter(|action| !action.in_more)
            .map(|action| action.id)
            .collect();
        assert_eq!(visible, vec!["info", "search", "members", "add"]);
        assert!(actions
            .iter()
            .any(|action| action.id == "mentions" && action.in_more));
        assert!(actions
            .iter()
            .any(|action| action.id == "pinned" && action.in_more));
        assert!(!actions.iter().any(|action| action.id == "threads"));
    }

    #[test]
    fn direct_header_uses_user_info_instead_of_members() {
        let actions = header_actions("d");
        let visible: Vec<&str> = actions
            .iter()
            .filter(|action| !action.in_more)
            .map(|action| action.id)
            .collect();
        assert_eq!(visible, vec!["info", "search", "user", "files"]);
        assert!(!actions.iter().any(|action| action.id == "mentions"));
    }
}
