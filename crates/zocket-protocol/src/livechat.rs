//! Livechat agent console, the first slice of `packages/rocketchat-livechat` at 0.74.3.
//!
//! The sidebar template `client/views/sideNav/livechat.html` replaces the normal
//! room list when the room type is `l` (`roomList.html` `isLivechat`). The
//! section is room-type order 5, so it sits above Unread. The header icon and
//! name come from `header.js` `channelIcon` / `LivechatRoomType.roomName`.

use serde_json::{json, Value};

use crate::group::{sidebar, HeaderAction, SideEntry, SidebarOptions};
use crate::Room;

/// DDP method. The client stub and `server/methods/changeLivechatStatus.js`
/// both flip `statusLivechat` and take no arguments.
pub const CHANGE_STATUS: &str = "livechat:changeLivechatStatus";

pub fn change_status_params() -> Value {
    json!([])
}

/// `user.statusLivechat`. Missing and any value other than `available` are off.
pub fn status_of(me: &Value) -> String {
    me.get("statusLivechat")
        .and_then(|value| value.as_str())
        .unwrap_or("")
        .to_string()
}

/// Server and client stub: `available` becomes `not-available`, everything else
/// becomes `available`.
pub fn next_agent_status(current: &str) -> &'static str {
    if current == "available" {
        "not-available"
    } else {
        "available"
    }
}

/// Optimistic `Meteor.users` write from the client method stub.
pub fn apply_agent_status(me: &mut Value, status: &str) {
    let Some(obj) = me.as_object_mut() else {
        return;
    };
    obj.insert(
        "statusLivechat".to_string(),
        Value::String(status.to_string()),
    );
}

/// A failed call puts the switch back, unless a later click already moved it.
pub fn status_after_failure(current: &str, attempted: &str, previous: &str) -> String {
    if current == attempted {
        previous.to_string()
    } else {
        current.to_string()
    }
}

/// `icon-toggle-on` while available, otherwise `icon-toggle-off`.
pub fn toggle_icon(status: &str) -> &'static str {
    if status == "available" {
        "toggle-on"
    } else {
        "toggle-off"
    }
}

/// Title on `.livechat-status` (`t('Available')` / `t('Not_Available')`).
pub fn toggle_hint_key(status: &str) -> &'static str {
    if status == "available" {
        "Available"
    } else {
        "Not_Available"
    }
}

/// `LivechatRoomType.condition`: `Livechat_enabled` and `view-l-room`.
pub fn section_visible(enabled: bool, can_view: bool) -> bool {
    enabled && can_view
}

/// What the sidebar needs besides the room list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentGate {
    pub enabled: bool,
    pub can_view: bool,
    /// `user.statusLivechat`.
    pub status: String,
}

/// `room.v.status`, or `offline` when the visitor has none (`sidebarItemIcon`).
pub fn visitor_status(room: &Room) -> String {
    room.room
        .pointer("/v/status")
        .and_then(|value| value.as_str())
        .filter(|status| !status.is_empty())
        .unwrap_or("offline")
        .to_string()
}

/// Sidebar row label (`chatRoomItem` `roomData.name`).
///
/// `fname` replaces `name` when `UI_Allow_room_names_with_special_chars` is on.
/// A blank pair falls through to `roomName`.
pub fn sidebar_label(room: &Room, special_chars: bool) -> String {
    let name = text(&room.sub, "name");
    let fname = text(&room.sub, "fname");
    if special_chars && !fname.is_empty() {
        return fname;
    }
    if !name.is_empty() {
        return name;
    }
    if !fname.is_empty() {
        return fname;
    }
    room_title(room)
}

/// `LivechatRoomType.roomName`: the room document `name`, then `fname`, then `label`.
pub fn room_title(room: &Room) -> String {
    for key in ["name", "fname", "label"] {
        let value = text(&room.room, key);
        if !value.is_empty() {
            return value;
        }
    }
    if !room.name.is_empty() {
        return room.name.clone();
    }
    text(&room.sub, "name")
}

/// Header icon for room type `l` (`header.js` `channelIcon`).
pub fn header_icon() -> &'static str {
    "livechat"
}

/// Flex buttons whose group includes `live` and whose panel this client already
/// opens. `TabBar.size` is 4, so these three stay on the bar.
///
/// `visitor-info`, `external-search`, and `visitor-history` are later screens.
/// `addGroup('message-search')` does not match the `rocket-search` button, so
/// search is not on a livechat room. Video is only registered when Jitsi is on,
/// and that button is still missing here.
pub fn room_header_actions() -> Vec<HeaderAction> {
    let specs = [
        ("uploaded-files-list", "Room_uploaded_file_list", "clip"),
        ("starred-messages", "Starred_Messages", "star"),
        ("push-notifications", "Notifications_Preferences", "bell"),
    ];
    specs
        .iter()
        .enumerate()
        .map(|(index, (id, title, icon))| HeaderAction {
            id,
            title,
            icon,
            in_more: index >= 4,
        })
        .collect()
}

/// Sidebar rows with the Livechat section in front of the normal groups.
///
/// Type `l` is left out of Channels, groups, direct messages, and Conversations
/// (`sidebar`). Unread and Favorites still take those rooms. The Livechat list
/// keeps favorites (its own query does not test `f`) and drops a room the
/// Unread section already took.
pub fn rows(
    rooms: &[Room],
    filter: &str,
    options: &SidebarOptions,
    gate: &AgentGate,
) -> Vec<SideEntry> {
    let mut rows = sidebar(rooms, filter, options);
    if !section_visible(gate.enabled, gate.can_view) {
        return rows;
    }
    let mut section = Vec::new();
    push_section(&mut section, rooms, filter, options, gate);
    section.append(&mut rows);
    section
}

fn push_section(
    rows: &mut Vec<SideEntry>,
    rooms: &[Room],
    filter: &str,
    options: &SidebarOptions,
    gate: &AgentGate,
) {
    let toggle = if gate.status == "available" {
        "on"
    } else {
        "off"
    };
    rows.push(SideEntry {
        section: true,
        id: String::new(),
        label: "Livechat".to_string(),
        kind: "section".to_string(),
        unread: 0,
        alert: false,
        // The livechat template does not draw `showRoomCounter`.
        count: 0,
        toggle: toggle.to_string(),
    });
    let mut open = open_rooms(rooms, filter, options);
    open.sort_by(|left, right| {
        sort_key(left)
            .cmp(&sort_key(right))
            .then(left.id.cmp(&right.id))
    });
    for room in open {
        rows.push(SideEntry {
            section: false,
            id: room.id.clone(),
            label: room.name.clone(),
            kind: room.kind.clone(),
            unread: room.unread,
            alert: room.alert,
            count: 0,
            toggle: String::new(),
        });
    }
}

/// Open livechat subscriptions for the section (`livechat.js` `rooms`).
fn open_rooms<'a>(rooms: &'a [Room], filter: &str, options: &SidebarOptions) -> Vec<&'a Room> {
    let filter = filter.trim().to_lowercase();
    rooms
        .iter()
        .filter(|room| room.open && room.kind == "l")
        .filter(|room| !held_by_unread(room, options))
        .filter(|room| filter.is_empty() || room.name.to_lowercase().contains(&filter))
        .collect()
}

/// Same rooms `sidebar` lifts into Unread, so they are not listed twice.
fn held_by_unread(room: &Room, options: &SidebarOptions) -> bool {
    options.show_unread && (room.alert || room.unread > 0)
}

/// `ChatSubscription.find` sort `{ t: 1, fname: 1 }`. A missing `fname` is null
/// and sorts first. Activity sort does not apply to this template.
fn sort_key(room: &Room) -> String {
    let fname = text(&room.sub, "fname");
    if fname.is_empty() {
        format!("\u{0}{}", text(&room.sub, "name"))
    } else {
        fname
    }
}

fn text(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(|item| item.as_str())
        .unwrap_or("")
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::{
        apply_agent_status, change_status_params, header_icon, next_agent_status, room_title, rows,
        section_visible, sidebar_label, status_after_failure, status_of, toggle_hint_key,
        toggle_icon, visitor_status, AgentGate, CHANGE_STATUS,
    };
    use crate::ddp::method_call;
    use crate::group::{header_actions, SidebarOptions};
    use crate::Room;
    use serde_json::{json, Value};

    fn room(id: &str, kind: &str, name: &str) -> Room {
        Room {
            id: id.into(),
            kind: kind.into(),
            name: name.into(),
            topic: String::new(),
            unread: 0,
            alert: false,
            favorite: false,
            open: true,
            last_message: String::new(),
            users_count: 1,
            sub: json!({ "name": name, "fname": name }),
            room: json!({ "name": name }),
        }
    }

    fn labels(rows: &[crate::group::SideEntry]) -> Vec<&str> {
        rows.iter().map(|row| row.label.as_str()).collect()
    }

    fn gate(status: &str) -> AgentGate {
        AgentGate {
            enabled: true,
            can_view: true,
            status: status.into(),
        }
    }

    #[test]
    fn status_flips_only_from_available_and_the_call_has_no_arguments() {
        assert_eq!(next_agent_status("available"), "not-available");
        assert_eq!(next_agent_status("not-available"), "available");
        assert_eq!(next_agent_status(""), "available");
        assert_eq!(toggle_icon("available"), "toggle-on");
        assert_eq!(toggle_icon("not-available"), "toggle-off");
        assert_eq!(toggle_hint_key("available"), "Available");
        assert_eq!(toggle_hint_key(""), "Not_Available");
        assert_eq!(CHANGE_STATUS, "livechat:changeLivechatStatus");
        assert_eq!(
            method_call("1", CHANGE_STATUS, change_status_params()),
            json!({
                "msg": "method",
                "id": "1",
                "method": "livechat:changeLivechatStatus",
                "params": []
            })
        );

        let mut me = json!({"_id": "u1", "statusLivechat": "not-available"});
        assert_eq!(status_of(&me), "not-available");
        apply_agent_status(&mut me, next_agent_status("not-available"));
        assert_eq!(status_of(&me), "available");
        apply_agent_status(&mut Value::Null, "available");
        assert_eq!(
            status_after_failure("not-available", "not-available", "available"),
            "available"
        );
        assert_eq!(
            status_after_failure("available", "not-available", "available"),
            "available"
        );
    }

    #[test]
    fn the_section_is_the_permission_and_it_leads_the_sidebar() {
        assert!(!section_visible(false, true));
        assert!(!section_visible(true, false));
        assert!(section_visible(true, true));

        let mut visitor = room("l1", "l", "sato");
        visitor.sub = json!({"name": "guest-1", "fname": "Sato"});
        visitor.room = json!({"name": "guest-1", "fname": "Sato", "v": {"status": "online"}});
        let mut hidden = room("l2", "l", "closed");
        hidden.open = false;
        let rooms = vec![
            room("c1", "c", "general"),
            visitor,
            hidden,
            room("d1", "d", "yamada"),
        ];
        let entries = rows(&rooms, "", &SidebarOptions::default(), &gate("available"));
        assert_eq!(
            labels(&entries),
            [
                "Livechat",
                "sato",
                "Channels",
                "general",
                "Direct_Messages",
                "yamada"
            ]
        );
        assert_eq!(entries[0].toggle, "on");
        assert_eq!(entries[0].count, 0);
        assert!(entries[1].toggle.is_empty());
        assert_eq!(entries[1].kind, "l");

        let off = rows(&rooms, "", &SidebarOptions::default(), &gate(""));
        assert_eq!(off[0].toggle, "off");

        let hidden_gate = AgentGate {
            enabled: false,
            can_view: true,
            status: "available".into(),
        };
        let hidden = rows(&rooms, "", &SidebarOptions::default(), &hidden_gate);
        assert_eq!(
            labels(&hidden),
            ["Channels", "general", "Direct_Messages", "yamada"]
        );
    }

    #[test]
    fn open_rooms_follow_fname_and_unread_but_not_favorites() {
        let mut ada = room("1", "l", "Ada");
        ada.sub = json!({"name": "ada", "fname": "Ada"});
        ada.favorite = true;
        let mut bob = room("2", "l", "bob");
        bob.sub = json!({"name": "bob", "fname": "bob"});
        bob.alert = true;
        bob.unread = 3;
        let mut no_fname = room("3", "l", "zed");
        no_fname.sub = json!({"name": "zed"});
        let rooms = vec![ada, bob, no_fname];

        let both = rows(&rooms, "", &SidebarOptions::default(), &gate("available"));
        let shown: Vec<&str> = both
            .iter()
            .filter(|row| row.kind == "l" || row.label == "Livechat" || row.label == "Favorites")
            .map(|row| row.label.as_str())
            .collect();
        // Missing fname sorts first. Alert stays in the list until Unread is on.
        // A favorite stays in both lists.
        assert_eq!(
            shown,
            ["Livechat", "zed", "Ada", "bob", "Favorites", "Ada"]
        );

        let unread = SidebarOptions {
            show_unread: true,
            ..SidebarOptions::default()
        };
        let lifted = rows(&rooms, "", &unread, &gate("available"));
        assert_eq!(
            labels(&lifted),
            [
                "Livechat",
                "zed",
                "Ada",
                "Unread",
                "bob",
                "Favorites",
                "Ada"
            ]
        );

        let found = rows(
            &rooms,
            "ada",
            &SidebarOptions::default(),
            &gate("available"),
        );
        let names: Vec<&str> = found
            .iter()
            .filter(|row| row.kind == "l")
            .map(|row| row.label.as_str())
            .collect();
        // The same room stays in the Livechat list and in Favorites.
        assert_eq!(names, ["Ada", "Ada"]);
    }

    #[test]
    fn merged_sidebar_still_keeps_livechat_in_front() {
        let options = SidebarOptions {
            group_by_type: false,
            show_favorites: false,
            ..SidebarOptions::default()
        };
        let rooms = vec![room("c1", "c", "general"), room("l1", "l", "visitor")];
        let merged = rows(&rooms, "", &options, &gate("available"));
        assert_eq!(
            labels(&merged),
            ["Livechat", "visitor", "Conversations", "general"]
        );
    }

    #[test]
    fn header_uses_the_room_document_and_the_live_group_buttons() {
        let mut room = room("l1", "l", "fallback");
        room.sub = json!({"name": "guest-1", "fname": "Sato"});
        room.room = json!({
            "name": "guest-1",
            "fname": "Sato",
            "label": "ignored",
            "topic": "billing",
            "v": {"status": "away"}
        });
        room.topic = "billing".into();
        assert_eq!(room_title(&room), "guest-1");
        assert_eq!(sidebar_label(&room, true), "Sato");
        assert_eq!(sidebar_label(&room, false), "guest-1");
        assert_eq!(visitor_status(&room), "away");
        assert_eq!(header_icon(), "livechat");

        room.room = json!({"fname": "Sato", "v": {}});
        assert_eq!(room_title(&room), "Sato");
        assert_eq!(visitor_status(&room), "offline");
        room.room = json!({});
        assert_eq!(room_title(&room), "fallback");

        let actions = header_actions("l", &crate::group::HeaderContext::default());
        let ids: Vec<&str> = actions.iter().map(|action| action.id).collect();
        assert_eq!(
            ids,
            [
                "uploaded-files-list",
                "starred-messages",
                "push-notifications"
            ]
        );
        assert!(actions.iter().all(|action| !action.in_more));
        assert!(!ids.contains(&"members-list"));
        assert!(!ids.contains(&"mentions"));
    }
}
