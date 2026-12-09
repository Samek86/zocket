use serde_json::{json, Value};

use crate::ddp::ts_string;
use crate::Room;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SideEntry {
    pub section: bool,
    pub id: String,
    pub label: String,
    pub kind: String,
    pub unread: i32,
    pub alert: bool,
    /// Rooms under this section when `roomCounterSidebar` is on. `0` draws no badge.
    pub count: i32,
    /// Livechat agent switch on the section header. `""`, `"on"`, or `"off"`.
    pub toggle: String,
}

/// Sidebar options from the user preferences (`sidebarShowUnread`,
/// `sidebarShowFavorites`, `sidebarGroupByType`, `sidebarSortby`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SidebarOptions {
    pub show_unread: bool,
    pub show_favorites: bool,
    pub group_by_type: bool,
    pub sort_by_activity: bool,
    /// `roomCounterSidebar`. The section header badge (`roomList.html` `showRoomCounter`).
    pub room_counter: bool,
}

impl Default for SidebarOptions {
    /// The `Accounts_Default_User_Preferences_*` defaults at 0.74.3.
    fn default() -> Self {
        Self {
            show_unread: false,
            show_favorites: true,
            group_by_type: true,
            sort_by_activity: false,
            room_counter: false,
        }
    }
}

/// Comparable timestamp for activity sort.
///
/// `roomList.js` sorts the subscription by `lm` descending. The 0.74.3
/// `rooms/get` payload does not include `lm`; the client copies
/// `lastMessage` and `_updatedAt` onto the subscription, and a missing room
/// falls back to `subscription.ts`. Prefer a real last-message time when one
/// is present: subscription `lm`, room `lm`, `lastMessage.ts`, then
/// `_updatedAt`, then `subscription.ts`.
pub fn activity_stamp(sub: &Value, room: &Value) -> String {
    let candidates = [
        sub.get("lm"),
        room.get("lm"),
        room.pointer("/lastMessage/ts"),
        sub.pointer("/lastMessage/ts"),
        room.get("_updatedAt"),
        sub.get("ts"),
    ];
    for value in candidates.into_iter().flatten() {
        let stamp = ts_string(Some(value));
        if !stamp.is_empty() {
            return stamp;
        }
    }
    String::new()
}

/// Keep the newest activity time already stored on the room.
pub fn refresh_activity(room: &mut Room) {
    let stamp = activity_stamp(&room.sub, &room.room);
    if stamp.as_str() > room.last_message.as_str() {
        room.last_message = stamp;
    }
}

/// A message just arrived. Newer than the stored activity moves the room up
/// the activity list; an older history page does not.
pub fn note_message(room: &mut Room, ts: &str, text: &str) {
    if ts.is_empty() || (!room.last_message.is_empty() && ts <= room.last_message.as_str()) {
        return;
    }
    if !room.room.is_object() {
        room.room = serde_json::json!({});
    }
    if let Some(obj) = room.room.as_object_mut() {
        obj.insert("lm".into(), Value::String(ts.to_string()));
        obj.insert(
            "lastMessage".into(),
            serde_json::json!({"ts": ts, "msg": text}),
        );
    }
    room.last_message = ts.to_string();
}

/// Sort key of `roomList.js`: the subscription `name` (the username for a DM),
/// or the last message time when sorting by activity (newest first).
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
///
/// Room type `l` is not one of these groups. `livechat::rows` draws that
/// section. Unread and Favorites still include those rooms.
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
        push_section(&mut rows, "Unread", unread, options.room_counter);
    }
    if options.show_favorites {
        let fav: Vec<&Room> = open
            .iter()
            .copied()
            .filter(|room| room.favorite && !taken.contains(&room.id.as_str()))
            .collect();
        taken.extend(fav.iter().map(|room| room.id.as_str()));
        push_section(&mut rows, "Favorites", fav, options.room_counter);
    }
    let rest: Vec<&Room> = open
        .iter()
        .copied()
        .filter(|room| !taken.contains(&room.id.as_str()) && room.kind != "l")
        .collect();
    if options.group_by_type {
        for (title, kinds) in [
            ("Channels", &["c"][..]),
            ("Private_Groups", &["p"][..]),
            ("Direct_Messages", &["d"][..]),
        ] {
            let group: Vec<&Room> = rest
                .iter()
                .copied()
                .filter(|room| kinds.contains(&room.kind.as_str()))
                .collect();
            push_section(&mut rows, title, group, options.room_counter);
        }
    } else {
        push_section(&mut rows, "Conversations", rest, options.room_counter);
    }
    rows
}

fn push_section(rows: &mut Vec<SideEntry>, title: &str, rooms: Vec<&Room>, counter: bool) {
    if rooms.is_empty() {
        return;
    }
    let count = rooms.len() as i32;
    rows.push(SideEntry {
        section: true,
        id: String::new(),
        label: title.to_string(),
        kind: "section".to_string(),
        unread: 0,
        alert: false,
        // `{{#if .}}` on the cursor count. An empty section is not pushed.
        count: if counter { count } else { 0 },
        toggle: String::new(),
    });
    for room in rooms {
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
    /// `Message_AllowSnippeting`. The snippet flex tab is removed when it is off.
    pub allow_snippets: bool,
    /// `AutoTranslate_Enabled` and the `auto-translate` permission.
    pub allow_autotranslate: bool,
    /// `Jitsi_Enabled`. Channels also need `jitsi_channels`.
    pub jitsi: bool,
    /// `Jitsi_Enable_Channels`.
    pub jitsi_channels: bool,
    /// `bigbluebutton_Enabled`.
    pub bbb: bool,
    /// `bigbluebutton_enable_d` / `_p` / `_c`.
    pub bbb_direct: bool,
    pub bbb_private: bool,
    pub bbb_channel: bool,
    /// `streamingOptions.type == "call"`. The button's order becomes -1.
    pub bbb_live: bool,
    /// `Livestream_enabled`.
    pub livestream: bool,
    /// `streamingOptions.type == "livestream"` and `streamingOptions.id` exists.
    /// The button's order becomes -1 and the bar shows five buttons.
    pub livestream_live: bool,
    /// Broadcast room without `view-broadcast-member-list`.
    pub hide_members: bool,
}

/// `RocketChat.TabBar` buttons in `order`, filtered by room type and permission.
/// The bar shows the first four; the rest sit behind the kebab (`TabBar.size` = 4).
/// A live livestream sets that size to 5.
pub fn header_actions(kind: &str, context: &HeaderContext) -> Vec<HeaderAction> {
    if kind == "l" {
        return crate::livechat::room_header_actions();
    }
    let direct = kind == "d";
    // Tab order is `TabBar.addButton` `order`, then package load order for ties.
    // Auto-translate (order 20) is registered before snippets (also 20).
    let candidates: Vec<(&str, &str, &str, bool)> = vec![
        ("channel-settings", "Room_Info", "info-circled", true),
        ("rocket-search", "Search_Messages", "magnifier", true),
        ("user-info", "User_Info", "user", direct),
        (
            "members-list",
            "Members_List",
            "team",
            !direct && !context.hide_members,
        ),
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
        // Jitsi is order 12. Livestream is 15, or -1 while a stream is live
        // (inserted below). BBB is also 15. `rocketchat:livestream` loads before
        // `rocketchat:videobridge`, so a stable sort keeps livestream first.
        (
            "video",
            "Video Chat",
            "video",
            crate::conference::show_jitsi(kind, context.jitsi, context.jitsi_channels),
        ),
        (
            "livestream",
            "Livestream",
            "podcast",
            !context.livestream_live
                && crate::livestream::show_livestream(kind, context.livestream),
        ),
        (
            "bbb_video",
            "BBB Video Chat",
            "video",
            !context.bbb_live
                && crate::conference::show_bbb(
                    kind,
                    context.bbb,
                    context.bbb_direct,
                    context.bbb_private,
                    context.bbb_channel,
                ),
        ),
        (
            "autotranslate",
            "Auto_Translate",
            "language",
            context.allow_autotranslate,
        ),
        (
            "snippeted-messages",
            "snippet-message",
            "code",
            context.allow_snippets,
        ),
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
    if context.bbb_live
        && crate::conference::show_bbb(
            kind,
            context.bbb,
            context.bbb_direct,
            context.bbb_private,
            context.bbb_channel,
        )
    {
        actions.insert(
            0,
            HeaderAction {
                id: "bbb_video",
                title: "BBB Video Chat",
                icon: "video",
                in_more: false,
            },
        );
    }
    if context.livestream_live && crate::livestream::show_livestream(kind, context.livestream) {
        actions.insert(
            0,
            HeaderAction {
                id: "livestream",
                title: "Livestream",
                icon: "podcast",
                in_more: false,
            },
        );
    }
    // `tabBar.js` sets `TabBar.size` to 5 while the open room is a livestream.
    let bar = if context.livestream_live
        && crate::livestream::show_livestream(kind, context.livestream)
    {
        5
    } else {
        4
    };
    for (index, action) in actions.iter_mut().enumerate() {
        action.in_more = index >= bar;
    }
    actions
}

/// One row of the sidebar room menu (`sidebarItem.js`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoomMenuEntry {
    pub id: &'static str,
    pub label_key: &'static str,
    pub icon: &'static str,
    /// Leave uses the popover `error` modifier.
    pub danger: bool,
}

/// What `sidebarItem.js` needs to decide which rows to show.
///
/// `alert` is the subscription flag after `chatRoomItem` clears it when
/// `hideUnreadStatus` is set. Mark as read is shown only while that flag is on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoomMenuRoom {
    pub kind: String,
    pub alert: bool,
    pub favorite: bool,
    pub favorite_enabled: bool,
    pub subscribed: bool,
    pub has_room: bool,
    pub allow_leave_channel: bool,
    pub allow_leave_group: bool,
    /// `room.cl`. `None` means the field is absent, which still allows leave.
    pub can_leave: Option<bool>,
}

/// Menu rows in the 0.74.3 order: hide, read or unread, favorite, leave.
pub fn room_menu(room: &RoomMenuRoom) -> Vec<RoomMenuEntry> {
    let mut items = vec![RoomMenuEntry {
        id: "hide",
        label_key: "Hide_room",
        icon: "eye-off",
        danger: false,
    }];
    if room.alert {
        items.push(RoomMenuEntry {
            id: "read",
            label_key: "Mark_as_read",
            icon: "flag",
            danger: false,
        });
    } else {
        items.push(RoomMenuEntry {
            id: "unread",
            label_key: "Mark_as_unread",
            icon: "flag",
            danger: false,
        });
    }
    if room.favorite_enabled && room.subscribed {
        items.push(RoomMenuEntry {
            id: "favorite",
            label_key: if room.favorite {
                "Unfavorite"
            } else {
                "Favorite"
            },
            icon: "star",
            danger: false,
        });
    }
    if show_leave(room) {
        items.push(RoomMenuEntry {
            id: "leave",
            label_key: "Leave_room",
            icon: "sign-out",
            danger: true,
        });
    }
    items
}

/// `canLeave` in `sidebarItem.js`: no room document, a false `cl`, a DM or
/// livechat, or a missing `leave-c` / `leave-p` permission hides the row.
fn show_leave(room: &RoomMenuRoom) -> bool {
    if !room.has_room || room.can_leave == Some(false) {
        return false;
    }
    if room.kind == "c" && !room.allow_leave_channel {
        return false;
    }
    if room.kind == "p" && !room.allow_leave_group {
        return false;
    }
    !matches!(room.kind.as_str(), "d" | "l")
}

/// `RoomTypeConfig.getUiText` for hide (`leave` false) and leave.
/// Livechat's leave warning is `Hide_Livechat_Warning`.
pub fn room_warning_key(kind: &str, leave: bool) -> &'static str {
    match (leave, kind) {
        (false, "p") => "Hide_Group_Warning",
        (false, "d") => "Hide_Private_Warning",
        (false, "l") => "Hide_Livechat_Warning",
        (false, _) => "Hide_Room_Warning",
        (true, "p") => "Leave_Group_Warning",
        (true, "d") => "Leave_Private_Warning",
        (true, "l") => "Hide_Livechat_Warning",
        (true, _) => "Leave_Room_Warning",
    }
}

/// Mark unread always returns home. Hide and leave do so only for the open room.
pub fn returns_home(action: &str, room_was_open: bool) -> bool {
    match action {
        "unread" => true,
        "hide" | "leave" => room_was_open,
        _ => false,
    }
}

/// `leaveRoom` throws `error-you-are-last-owner` when this user is the only owner.
pub fn sole_room_owner<'a>(
    user_id: &str,
    roles: impl IntoIterator<Item = (&'a str, &'a [String])>,
) -> bool {
    let mut owners = Vec::new();
    for (id, list) in roles {
        if list.iter().any(|role| role == "owner") {
            owners.push(id);
        }
    }
    owners.len() == 1 && owners[0] == user_id
}

/// The DDP `reason` (or the error code) from that Meteor.Error.
pub fn is_last_owner_error(message: &str) -> bool {
    let lower = message.to_lowercase();
    lower.contains("error-you-are-last-owner") || lower.contains("last owner")
}

pub fn hide_room_params(room_id: &str) -> Value {
    json!([room_id])
}

pub fn leave_room_params(room_id: &str) -> Value {
    json!([room_id])
}

pub fn read_messages_params(room_id: &str) -> Value {
    json!([room_id])
}

/// `Meteor.call('unreadMessages', null, rid)` from the sidebar popover.
pub fn unread_messages_params(room_id: &str) -> Value {
    json!([Value::Null, room_id])
}

pub fn toggle_favorite_params(room_id: &str, favorite: bool) -> Value {
    json!([room_id, favorite])
}

fn patch_sub(room: &mut Room, pairs: &[(&str, Value)]) {
    if !room.sub.is_object() {
        room.sub = json!({});
    }
    let Some(sub) = room.sub.as_object_mut() else {
        return;
    };
    for (key, value) in pairs {
        sub.insert((*key).to_string(), value.clone());
    }
}

/// Client `hideRoom` stub and `hideByRoomIdAndUserId`: `open` and `alert` off.
pub fn mark_room_hidden(room: &mut Room) {
    room.open = false;
    room.alert = false;
    patch_sub(room, &[("open", json!(false)), ("alert", json!(false))]);
}

/// `setAsReadByRoomIdAndUserId`.
pub fn mark_room_read(room: &mut Room) {
    room.open = true;
    room.alert = false;
    room.unread = 0;
    patch_sub(
        room,
        &[
            ("open", json!(true)),
            ("alert", json!(false)),
            ("unread", json!(0)),
            ("userMentions", json!(0)),
            ("groupMentions", json!(0)),
        ],
    );
}

/// `setAsUnreadByRoomIdAndUserId` sets `alert`. A zero counter becomes 1 so the
/// sidebar badge changes; the stream can replace it when the server sends one.
pub fn mark_room_unread(room: &mut Room) {
    room.open = true;
    room.alert = true;
    if room.unread < 1 {
        room.unread = 1;
    }
    let unread = room.unread;
    patch_sub(
        room,
        &[
            ("open", json!(true)),
            ("alert", json!(true)),
            ("unread", json!(unread)),
        ],
    );
}

/// Client `toggleFavorite` stub: subscription field `f`.
pub fn mark_room_favorite(room: &mut Room, favorite: bool) {
    room.favorite = favorite;
    patch_sub(room, &[("f", json!(favorite))]);
}

#[cfg(test)]
mod tests {
    use super::{
        header_actions, hide_room_params, is_last_owner_error, leave_room_params,
        mark_room_favorite, mark_room_hidden, mark_room_read, mark_room_unread,
        read_messages_params, returns_home, room_menu, room_warning_key, sidebar, sole_room_owner,
        toggle_favorite_params, unread_messages_params, HeaderContext, RoomMenuRoom,
        SidebarOptions,
    };
    use crate::ddp::method_call;
    use crate::Room;
    use serde_json::{json, Value};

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
    fn livechat_rooms_stay_out_of_the_type_groups() {
        let rooms = vec![
            room("1", "c", "general", false, false),
            room("2", "l", "visitor", true, false),
            room("3", "l", "waiting", false, true),
        ];
        let grouped = sidebar(&rooms, "", &SidebarOptions::default());
        let labels: Vec<&str> = grouped.iter().map(|row| row.label.as_str()).collect();
        assert_eq!(labels, ["Favorites", "visitor", "Channels", "general"]);

        let unread = SidebarOptions {
            show_unread: true,
            ..SidebarOptions::default()
        };
        let grouped = sidebar(&rooms, "", &unread);
        let labels: Vec<&str> = grouped.iter().map(|row| row.label.as_str()).collect();
        assert_eq!(
            labels,
            [
                "Unread",
                "waiting",
                "Favorites",
                "visitor",
                "Channels",
                "general"
            ]
        );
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

    fn room_at(id: &str, kind: &str, name: &str, favorite: bool, last: &str) -> Room {
        let mut room = room(id, kind, name, favorite, false);
        room.last_message = last.into();
        room
    }

    #[test]
    fn activity_orders_each_section_newest_first_and_name_is_alphabetical() {
        let rooms = vec![
            room_at("1", "c", "zeta", false, "2018-07-10T00:00:00.000Z"),
            room_at("2", "c", "alpha", true, "2019-01-01T00:00:00.000Z"),
            room_at("3", "c", "mid", true, "2020-06-01T00:00:00.000Z"),
            room_at("4", "d", "bob", false, ""),
            room_at("5", "d", "alice", false, "2021-01-01T00:00:00.000Z"),
        ];
        let activity = SidebarOptions {
            sort_by_activity: true,
            ..SidebarOptions::default()
        };
        let rows = sidebar(&rooms, "", &activity);
        let labels: Vec<&str> = rows.iter().map(|row| row.label.as_str()).collect();
        assert_eq!(
            labels,
            [
                "Favorites",
                "mid",
                "alpha",
                "Channels",
                "zeta",
                "Direct_Messages",
                "alice",
                "bob"
            ]
        );

        let named = sidebar(&rooms, "", &SidebarOptions::default());
        let names: Vec<&str> = named.iter().map(|row| row.label.as_str()).collect();
        assert_eq!(
            names,
            [
                "Favorites",
                "alpha",
                "mid",
                "Channels",
                "zeta",
                "Direct_Messages",
                "alice",
                "bob"
            ]
        );
    }

    #[test]
    fn activity_stamp_prefers_lm_then_last_message_then_updated_at() {
        let sub_lm = json!({"lm": "2021-05-01T00:00:00.000Z", "name": "alice"});
        let room_old = json!({
            "lm": "2020-01-01T00:00:00.000Z",
            "lastMessage": {"ts": "2019-01-01T00:00:00.000Z"},
            "_updatedAt": "2018-07-10T00:00:00.000Z"
        });
        assert_eq!(
            super::activity_stamp(&sub_lm, &room_old),
            "2021-05-01T00:00:00.000Z"
        );

        let no_lm = json!({"name": "bob", "ts": "2017-01-01T00:00:00.000Z"});
        let last_only = json!({
            "lastMessage": {"ts": {"$date": 1531180800000_i64}},
            "_updatedAt": "2018-01-01T00:00:00.000Z"
        });
        assert_eq!(
            super::activity_stamp(&no_lm, &last_only),
            "2018-07-10T00:00:00.000Z"
        );

        let bare = json!({});
        let updated = json!({"_updatedAt": "2018-07-10T12:00:00.000Z"});
        assert_eq!(
            super::activity_stamp(&bare, &updated),
            "2018-07-10T12:00:00.000Z"
        );
        assert_eq!(
            super::activity_stamp(&no_lm, &serde_json::Value::Null),
            "2017-01-01T00:00:00.000Z"
        );
        assert_eq!(super::activity_stamp(&bare, &serde_json::Value::Null), "");

        let mut room = room("1", "c", "general", false, false);
        room.room = json!({"_updatedAt": "2018-01-01T00:00:00.000Z"});
        super::refresh_activity(&mut room);
        assert_eq!(room.last_message, "2018-01-01T00:00:00.000Z");
        super::note_message(&mut room, "2020-06-01T00:00:00.000Z", "hello");
        assert_eq!(room.last_message, "2020-06-01T00:00:00.000Z");
        super::note_message(&mut room, "2019-01-01T00:00:00.000Z", "older");
        assert_eq!(room.last_message, "2020-06-01T00:00:00.000Z");
        assert_eq!(room.room["lastMessage"]["msg"], "hello");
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
            ..HeaderContext::default()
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

        let mut with_tools = context.clone();
        with_tools.allow_autotranslate = true;
        with_tools.allow_snippets = true;
        let more: Vec<&str> = header_actions("c", &with_tools)
            .iter()
            .filter(|action| action.in_more)
            .map(|action| action.id)
            .collect();
        assert_eq!(
            more,
            [
                "uploaded-files-list",
                "mentions",
                "starred-messages",
                "keyboard-shortcut-list",
                "mail-messages",
                "pinned-messages",
                "autotranslate",
                "snippeted-messages",
                "push-notifications",
                "clean-history"
            ]
        );
        let direct: Vec<&str> = header_actions("d", &with_tools)
            .iter()
            .map(|action| action.id)
            .collect();
        assert!(direct
            .windows(2)
            .any(|pair| pair == ["autotranslate", "snippeted-messages"]));
    }

    #[test]
    fn jitsi_and_bbb_follow_tab_order() {
        let mut context = HeaderContext {
            jitsi: true,
            jitsi_channels: true,
            bbb: true,
            bbb_direct: true,
            bbb_private: true,
            bbb_channel: true,
            ..HeaderContext::default()
        };
        let ids: Vec<&str> = header_actions("c", &context)
            .iter()
            .map(|action| action.id)
            .collect();
        let video = ids.iter().position(|id| *id == "video").unwrap();
        let bbb = ids.iter().position(|id| *id == "bbb_video").unwrap();
        let pinned = ids.iter().position(|id| *id == "pinned-messages").unwrap();
        assert!(pinned < video && video < bbb);
        assert!(
            header_actions("c", &context)
                .iter()
                .find(|action| action.id == "video")
                .unwrap()
                .in_more
        );
        assert!(header_actions("d", &context)
            .iter()
            .any(|action| action.id == "video"));
        context.jitsi_channels = false;
        assert!(!header_actions("c", &context)
            .iter()
            .any(|action| action.id == "video"));
        assert!(header_actions("p", &context)
            .iter()
            .any(|action| action.id == "video"));
        context.bbb_channel = false;
        assert!(!header_actions("c", &context)
            .iter()
            .any(|action| action.id == "bbb_video"));
        context.bbb_channel = true;
        context.bbb_live = true;
        let live = header_actions("c", &context);
        assert_eq!(live[0].id, "bbb_video");
        assert!(!live[0].in_more);
        context.hide_members = true;
        assert!(!header_actions("c", &context)
            .iter()
            .any(|action| action.id == "members-list"));
    }

    #[test]
    fn livestream_button_follows_tab_order() {
        let off = HeaderContext {
            livestream: false,
            livestream_live: true,
            ..HeaderContext::default()
        };
        assert!(!header_actions("c", &off)
            .iter()
            .any(|action| action.id == "livestream"));

        let mut context = HeaderContext {
            livestream: true,
            jitsi: true,
            jitsi_channels: true,
            bbb: true,
            bbb_channel: true,
            ..HeaderContext::default()
        };
        assert!(!header_actions("d", &context)
            .iter()
            .any(|action| action.id == "livestream"));
        let ids: Vec<&str> = header_actions("p", &context)
            .iter()
            .map(|action| action.id)
            .collect();
        assert!(ids.contains(&"livestream"));
        let ids: Vec<&str> = header_actions("c", &context)
            .iter()
            .map(|action| action.id)
            .collect();
        let video = ids.iter().position(|id| *id == "video").unwrap();
        let stream = ids.iter().position(|id| *id == "livestream").unwrap();
        let bbb = ids.iter().position(|id| *id == "bbb_video").unwrap();
        let pinned = ids.iter().position(|id| *id == "pinned-messages").unwrap();
        assert!(pinned < video && video < stream && stream < bbb);
        assert!(
            header_actions("c", &context)
                .iter()
                .find(|action| action.id == "livestream")
                .unwrap()
                .in_more
        );

        context.livestream_live = true;
        let live = header_actions("c", &context);
        assert_eq!(live[0].id, "livestream");
        assert!(!live[0].in_more);
        assert_eq!(live[0].icon, "podcast");
        // TabBar.size becomes 5, so the fifth button stays on the bar.
        assert!(!live[4].in_more);
        assert!(live[5].in_more);

        context.bbb_live = true;
        let both = header_actions("c", &context);
        assert_eq!(both[0].id, "livestream");
        assert_eq!(both[1].id, "bbb_video");
    }

    fn base_menu(kind: &str) -> RoomMenuRoom {
        RoomMenuRoom {
            kind: kind.into(),
            alert: false,
            favorite: false,
            favorite_enabled: true,
            subscribed: true,
            has_room: true,
            allow_leave_channel: true,
            allow_leave_group: true,
            can_leave: None,
        }
    }

    fn menu_ids(room: &RoomMenuRoom) -> Vec<&'static str> {
        room_menu(room).into_iter().map(|entry| entry.id).collect()
    }

    #[test]
    fn channel_menu_follows_unread_favorite_and_leave() {
        let mut unread = base_menu("c");
        unread.alert = true;
        assert_eq!(menu_ids(&unread), ["hide", "read", "favorite", "leave"]);
        assert_eq!(room_menu(&unread)[2].label_key, "Favorite");

        let mut favorite = base_menu("c");
        favorite.favorite = true;
        assert_eq!(menu_ids(&favorite), ["hide", "unread", "favorite", "leave"]);
        assert_eq!(room_menu(&favorite)[2].label_key, "Unfavorite");
        assert!(room_menu(&favorite)[3].danger);

        let mut no_leave = base_menu("c");
        no_leave.allow_leave_channel = false;
        assert_eq!(menu_ids(&no_leave), ["hide", "unread", "favorite"]);
        no_leave.allow_leave_channel = true;
        no_leave.has_room = false;
        assert!(!menu_ids(&no_leave).contains(&"leave"));
        no_leave.has_room = true;
        no_leave.can_leave = Some(false);
        assert!(!menu_ids(&no_leave).contains(&"leave"));
        no_leave.can_leave = Some(true);
        assert!(menu_ids(&no_leave).contains(&"leave"));
    }

    #[test]
    fn private_group_direct_and_favorite_setting() {
        assert_eq!(
            menu_ids(&base_menu("p")),
            ["hide", "unread", "favorite", "leave"]
        );
        let mut group = base_menu("p");
        group.allow_leave_group = false;
        assert!(!menu_ids(&group).contains(&"leave"));

        let mut direct = base_menu("d");
        direct.alert = true;
        direct.favorite = true;
        assert_eq!(menu_ids(&direct), ["hide", "read", "favorite"]);
        assert_eq!(room_menu(&direct)[2].label_key, "Unfavorite");
        assert!(!menu_ids(&base_menu("l")).contains(&"leave"));

        let mut plain = base_menu("c");
        plain.favorite_enabled = false;
        assert!(!menu_ids(&plain).contains(&"favorite"));
        plain.favorite_enabled = true;
        plain.subscribed = false;
        assert!(!menu_ids(&plain).contains(&"favorite"));
    }

    #[test]
    fn warning_keys_and_where_the_action_sends_the_user() {
        assert_eq!(room_warning_key("c", false), "Hide_Room_Warning");
        assert_eq!(room_warning_key("p", false), "Hide_Group_Warning");
        assert_eq!(room_warning_key("d", false), "Hide_Private_Warning");
        assert_eq!(room_warning_key("l", false), "Hide_Livechat_Warning");
        assert_eq!(room_warning_key("c", true), "Leave_Room_Warning");
        assert_eq!(room_warning_key("p", true), "Leave_Group_Warning");
        assert_eq!(room_warning_key("d", true), "Leave_Private_Warning");
        assert_eq!(room_warning_key("l", true), "Hide_Livechat_Warning");

        assert!(returns_home("unread", false));
        assert!(returns_home("hide", true));
        assert!(!returns_home("hide", false));
        assert!(returns_home("leave", true));
        assert!(!returns_home("leave", false));
        assert!(!returns_home("read", true));
        assert!(!returns_home("favorite", true));
    }

    #[test]
    fn menu_calls_use_the_0743_ddp_payloads() {
        let frame = |method: &str, params: Value| method_call("call-1", method, params);
        assert_eq!(
            frame("hideRoom", hide_room_params("ROOM")),
            json!({"msg":"method","id":"call-1","method":"hideRoom","params":["ROOM"]})
        );
        assert_eq!(
            frame("leaveRoom", leave_room_params("ROOM")),
            json!({"msg":"method","id":"call-1","method":"leaveRoom","params":["ROOM"]})
        );
        assert_eq!(
            frame("readMessages", read_messages_params("ROOM")),
            json!({"msg":"method","id":"call-1","method":"readMessages","params":["ROOM"]})
        );
        assert_eq!(
            frame("unreadMessages", unread_messages_params("ROOM")),
            json!({"msg":"method","id":"call-1","method":"unreadMessages","params":[null,"ROOM"]})
        );
        assert_eq!(
            frame("toggleFavorite", toggle_favorite_params("ROOM", true)),
            json!({"msg":"method","id":"call-1","method":"toggleFavorite","params":["ROOM", true]})
        );
        assert!(is_last_owner_error(
            "You are the last owner. Please set new owner before leaving the room."
        ));
        assert!(is_last_owner_error("error-you-are-last-owner"));
        assert!(!is_last_owner_error("Not allowed"));
        let owner = vec!["owner".to_string()];
        let member = vec!["user".to_string()];
        assert!(sole_room_owner("me", [("me", owner.as_slice())]));
        assert!(!sole_room_owner(
            "me",
            [("me", owner.as_slice()), ("other", owner.as_slice())]
        ));
        assert!(!sole_room_owner("me", [("other", owner.as_slice())]));
        assert!(!sole_room_owner("me", [("me", member.as_slice())]));
    }

    #[test]
    fn menu_actions_update_the_sidebar() {
        let mut rooms = vec![
            room("1", "c", "general", false, true),
            room("2", "c", "design", false, false),
        ];
        mark_room_read(&mut rooms[0]);
        assert_eq!(rooms[0].unread, 0);
        assert!(!rooms[0].alert);
        assert_eq!(rooms[0].sub["userMentions"], 0);
        mark_room_unread(&mut rooms[0]);
        assert!(rooms[0].alert);
        assert_eq!(rooms[0].unread, 1);

        mark_room_hidden(&mut rooms[1]);
        let labels: Vec<_> = sidebar(&rooms, "", &SidebarOptions::default())
            .into_iter()
            .map(|entry| entry.label)
            .collect();
        assert_eq!(labels, ["Channels", "general"]);

        mark_room_favorite(&mut rooms[0], true);
        let labels: Vec<_> = sidebar(&rooms, "", &SidebarOptions::default())
            .into_iter()
            .map(|entry| entry.label)
            .collect();
        assert_eq!(labels, ["Favorites", "general"]);
        rooms.retain(|room| room.id != "1");
        assert!(sidebar(&rooms, "", &SidebarOptions::default()).is_empty());
    }

    #[test]
    fn room_counter_is_the_section_size_when_the_preference_is_on() {
        let rooms = vec![
            room("1", "c", "general", false, false),
            room("2", "c", "design", false, false),
            room("3", "d", "sato", false, false),
        ];
        let off = sidebar(&rooms, "", &SidebarOptions::default());
        assert!(off.iter().all(|row| row.count == 0));
        let options = SidebarOptions {
            room_counter: true,
            ..SidebarOptions::default()
        };
        let on = sidebar(&rooms, "", &options);
        let channels = on.iter().find(|row| row.label == "Channels").unwrap();
        let directs = on
            .iter()
            .find(|row| row.label == "Direct_Messages")
            .unwrap();
        assert_eq!(channels.count, 2);
        assert_eq!(directs.count, 1);
        assert!(on
            .iter()
            .filter(|row| !row.section)
            .all(|row| row.count == 0));
    }
}
