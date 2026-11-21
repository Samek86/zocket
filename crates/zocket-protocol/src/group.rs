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

/// Sidebar options from the user preferences (`sidebarShowUnread`,
/// `sidebarShowFavorites`, `sidebarGroupByType`, `sidebarSortby`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SidebarOptions {
    pub show_unread: bool,
    pub show_favorites: bool,
    pub group_by_type: bool,
    pub sort_by_activity: bool,
}

impl Default for SidebarOptions {
    /// The `Accounts_Default_User_Preferences_*` defaults at 0.74.3.
    fn default() -> Self {
        Self {
            show_unread: false,
            show_favorites: true,
            group_by_type: true,
            sort_by_activity: false,
        }
    }
}

/// Sort key of `roomList.js`: the subscription `name` (the username for a DM),
/// or the last message time when sorting by activity.
fn sort_rooms(rooms: &mut [&Room], by_activity: bool) {
    if by_activity {
        rooms.sort_by(|a, b| b.last_message.cmp(&a.last_message));
    } else {
        rooms.sort_by_key(|room| {
            room.sub
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or(&room.name)
                .to_lowercase()
        });
    }
}

/// Section titles are i18n keys: `Unread`, `Favorites`, `Channels`,
/// `Private_Groups`, `Direct_Messages`, `Conversations`.
pub fn sidebar(rooms: &[Room], filter: &str, options: &SidebarOptions) -> Vec<SideEntry> {
    let filter = filter.trim().to_lowercase();
    let mut open: Vec<&Room> = rooms
        .iter()
        .filter(|room| room.open)
        .filter(|room| filter.is_empty() || room.name.to_lowercase().contains(&filter))
        .collect();
    sort_rooms(&mut open, options.sort_by_activity);

    let mut rows = Vec::new();
    let mut taken: Vec<&str> = Vec::new();
    if options.show_unread {
        let unread: Vec<&Room> = open
            .iter()
            .copied()
            .filter(|room| room.alert || room.unread > 0)
            .collect();
        taken.extend(unread.iter().map(|room| room.id.as_str()));
        push_section(&mut rows, "Unread", unread);
    }
    if options.show_favorites {
        let fav: Vec<&Room> = open
            .iter()
            .copied()
            .filter(|room| room.favorite && !taken.contains(&room.id.as_str()))
            .collect();
        taken.extend(fav.iter().map(|room| room.id.as_str()));
        push_section(&mut rows, "Favorites", fav);
    }
    let rest: Vec<&Room> = open
        .iter()
        .copied()
        .filter(|room| !taken.contains(&room.id.as_str()))
        .collect();
    if options.group_by_type {
        for (title, kinds) in [
            ("Channels", &["c"][..]),
            ("Private_Groups", &["p"][..]),
            ("Direct_Messages", &["d"][..]),
            ("Livechat", &["l"][..]),
        ] {
            let group: Vec<&Room> = rest
                .iter()
                .copied()
                .filter(|room| kinds.contains(&room.kind.as_str()))
                .collect();
            push_section(&mut rows, title, group);
        }
    } else {
        push_section(&mut rows, "Conversations", rest);
    }
    rows
}

fn push_section(rows: &mut Vec<SideEntry>, title: &str, rooms: Vec<&Room>) {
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeaderAction {
    pub id: &'static str,
    /// i18n key of the title.
    pub title: &'static str,
    pub icon: &'static str,
    pub in_more: bool,
}

/// What the room header can show for this user and server.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HeaderContext {
    pub otr_enabled: bool,
    pub can_mail: bool,
    pub can_prune: bool,
    pub can_add_users: bool,
}

/// `RocketChat.TabBar` buttons in `order`, filtered by room type and permission.
/// The bar shows the first four; the rest sit behind the kebab (`TabBar.size` = 4).
pub fn header_actions(kind: &str, context: &HeaderContext) -> Vec<HeaderAction> {
    let direct = kind == "d";
    let candidates: [(&'static str, &'static str, &'static str, bool); 13] = [
        ("channel-settings", "Room_Info", "info-circled", true),
        ("rocket-search", "Search_Messages", "magnifier", true),
        ("user-info", "User_Info", "user", direct),
        ("members-list", "Members_List", "team", !direct),
        (
            "addUsers",
            "Add_users",
            "user-plus",
            !direct && context.can_add_users,
        ),
        (
            "uploaded-files-list",
            "Room_uploaded_file_list",
            "clip",
            true,
        ),
        ("mentions", "Mentions", "at", !direct),
        ("starred-messages", "Starred_Messages", "star", true),
        (
            "keyboard-shortcut-list",
            "Keyboard_Shortcuts_Title",
            "keyboard",
            true,
        ),
        ("mail-messages", "Mail_Messages", "mail", context.can_mail),
        ("pinned-messages", "Pinned_Messages", "pin", true),
        ("otr", "OTR", "key", direct && context.otr_enabled),
        (
            "push-notifications",
            "Notifications_Preferences",
            "bell",
            true,
        ),
    ];
    let mut actions: Vec<HeaderAction> = candidates
        .iter()
        .filter(|candidate| candidate.3)
        .map(|(id, title, icon, _)| HeaderAction {
            id,
            title,
            icon,
            in_more: false,
        })
        .collect();
    if context.can_prune {
        actions.push(HeaderAction {
            id: "clean-history",
            title: "Prune_Messages",
            icon: "trash",
            in_more: false,
        });
    }
    for (index, action) in actions.iter_mut().enumerate() {
        action.in_more = index >= 4;
    }
    actions
}

#[cfg(test)]
mod tests {
    use super::{header_actions, sidebar, HeaderContext, SidebarOptions};
    use crate::Room;
    use serde_json::json;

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
            sub: json!({ "name": name }),
            room: serde_json::Value::Null,
        }
    }

    #[test]
    fn default_groups_and_favorites() {
        let rooms = vec![
            room("1", "c", "general", false, false),
            room("2", "c", "design", true, false),
            room("3", "p", "leadership", false, false),
            room("4", "d", "tester", false, true),
        ];
        let rows = sidebar(&rooms, "", &SidebarOptions::default());
        let labels: Vec<&str> = rows.iter().map(|row| row.label.as_str()).collect();
        assert_eq!(
            labels,
            [
                "Favorites",
                "design",
                "Channels",
                "general",
                "Private_Groups",
                "leadership",
                "Direct_Messages",
                "tester"
            ]
        );
    }

    #[test]
    fn unread_on_top_takes_rooms_out_of_their_groups() {
        let rooms = vec![
            room("1", "c", "zocket", false, true),
            room("2", "c", "general", false, false),
            room("3", "d", "sato", false, true),
        ];
        let options = SidebarOptions {
            show_unread: true,
            ..SidebarOptions::default()
        };
        let rows = sidebar(&rooms, "", &options);
        let labels: Vec<&str> = rows.iter().map(|row| row.label.as_str()).collect();
        assert_eq!(labels, ["Unread", "sato", "zocket", "Channels", "general"]);
    }

    #[test]
    fn filter_matches_names() {
        let rooms = vec![
            room("1", "c", "general", false, false),
            room("2", "c", "design", false, false),
        ];
        let rows = sidebar(&rooms, "des", &SidebarOptions::default());
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1].label, "design");
    }

    #[test]
    fn direct_header_matches_the_owner_server() {
        let context = HeaderContext {
            otr_enabled: true,
            ..HeaderContext::default()
        };
        let actions = header_actions("d", &context);
        let bar: Vec<&str> = actions
            .iter()
            .filter(|a| !a.in_more)
            .map(|a| a.icon)
            .collect();
        let more: Vec<&str> = actions
            .iter()
            .filter(|a| a.in_more)
            .map(|a| a.title)
            .collect();
        assert_eq!(bar, ["info-circled", "magnifier", "user", "clip"]);
        assert_eq!(
            more,
            [
                "Starred_Messages",
                "Keyboard_Shortcuts_Title",
                "Pinned_Messages",
                "OTR",
                "Notifications_Preferences"
            ]
        );
    }

    #[test]
    fn channel_header_for_an_admin() {
        let context = HeaderContext {
            otr_enabled: true,
            can_mail: true,
            can_prune: true,
            can_add_users: true,
        };
        let actions = header_actions("c", &context);
        let bar: Vec<&str> = actions
            .iter()
            .filter(|a| !a.in_more)
            .map(|a| a.id)
            .collect();
        assert_eq!(
            bar,
            [
                "channel-settings",
                "rocket-search",
                "members-list",
                "addUsers"
            ]
        );
        let more: Vec<&str> = actions.iter().filter(|a| a.in_more).map(|a| a.id).collect();
        assert_eq!(
            more,
            [
                "uploaded-files-list",
                "mentions",
                "starred-messages",
                "keyboard-shortcut-list",
                "mail-messages",
                "pinned-messages",
                "push-notifications",
                "clean-history"
            ]
        );
    }
}
