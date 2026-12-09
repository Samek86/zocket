//! Livechat agent console from `packages/rocketchat-livechat` at 0.74.3.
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
    /// Role `livechat-manager` (`hasRole`, not a permission).
    pub manager: bool,
    /// `Livechat_Routing_Method`. The queue link needs `Least_Amount`.
    pub routing: String,
    /// `Livechat_show_queue_list_link`.
    pub show_queue_link: bool,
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

/// Sidebar id of the queue link (`pathSection="livechat-queue"`).
pub const QUEUE_ROW: &str = "livechat-queue";

/// `showQueueLink`: routing is `Least_Amount`, and the user is a
/// `livechat-manager` or an available agent while the list setting is on.
pub fn queue_link_visible(routing: &str, manager: bool, status: &str, show_link: bool) -> bool {
    routing == "Least_Amount" && queue_page_allowed(manager, status, show_link)
}

/// `livechatQueue` `hasPermission`. The route does not re-check routing.
pub fn queue_page_allowed(manager: bool, status: &str, show_link: bool) -> bool {
    manager || (status == "available" && show_link)
}

/// Flex buttons whose group includes `live`. `TabBar.size` is 4.
///
/// `visitor-info` is order 0. Files and starred are order 3. Notifications
/// are order 100. `addGroup('message-search')` does not match `rocket-search`,
/// so search is not on a livechat room. Video stays off this bar. Knowledge
/// base (`external-search`, order 10) is the fourth button. Past chats
/// (`visitor-history`, order 11) and notifications (order 100) sit in the kebab.
pub fn room_header_actions() -> Vec<HeaderAction> {
    let specs = [
        ("visitor-info", "Visitor_Info", "info-circled", false),
        (
            "uploaded-files-list",
            "Room_uploaded_file_list",
            "clip",
            false,
        ),
        ("starred-messages", "Starred_Messages", "star", false),
        ("external-search", "Knowledge_Base", "lightbulb", false),
        ("visitor-history", "Past_Chats", "chat", true),
        (
            "push-notifications",
            "Notifications_Preferences",
            "bell",
            true,
        ),
    ];
    specs
        .iter()
        .map(|(id, title, icon, in_more)| HeaderAction {
            id,
            title,
            icon,
            in_more: *in_more,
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
    // The link is the first row of the open-livechat list, before the rooms.
    // The name is the literal `Queue` from the template, not an i18n key.
    if queue_link_visible(
        &gate.routing,
        gate.manager,
        &gate.status,
        gate.show_queue_link,
    ) {
        rows.push(SideEntry {
            section: false,
            id: QUEUE_ROW.to_string(),
            label: "Queue".to_string(),
            kind: "queue".to_string(),
            unread: 0,
            alert: false,
            count: 0,
            toggle: String::new(),
        });
    }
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

/// `AccountBox` Livechat item: `Livechat_enabled` and `view-livechat-manager`.
pub fn manager_visible(enabled: bool, can_manage: bool) -> bool {
    enabled && can_manage
}

/// One row of the sidebar options popover. AccountBox items come first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OptionsItem {
    pub id: &'static str,
    pub label: &'static str,
    pub icon: &'static str,
}

/// `sidebarHeader.js` options column: `AccountBox.getItems()` then Administration.
/// Livechat is the only `AccountBox.addItem` in 0.74.3.
pub fn options_menu(admin: bool, livechat: bool) -> Vec<OptionsItem> {
    let mut items = Vec::new();
    if livechat {
        items.push(OptionsItem {
            id: "livechat",
            label: "Livechat",
            icon: "livechat",
        });
    }
    if admin {
        items.push(OptionsItem {
            id: "administration",
            label: "Administration",
            icon: "customize",
        });
    }
    items
}

/// The options toolbar button shows when either column has a row.
pub fn show_options(admin: bool, livechat: bool) -> bool {
    admin || livechat
}

/// `livechatCurrentChats` starts at 20 and Load more adds 20.
pub const CHAT_PAGE: i64 = 20;

pub fn next_chat_limit(limit: i64) -> i64 {
    limit.saturating_add(CHAT_PAGE)
}

/// Filter object sent as the first argument of `livechat:rooms`.
///
/// The form always includes `name`, `agent`, and `status` (empty strings stay).
/// `from` and `to` are omitted when the field was empty. Millis are local
/// midnight of the parsed moment `L` date, as EJSON `{$date}`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RoomFilter {
    pub name: String,
    pub agent: String,
    pub status: String,
    pub from: Option<i64>,
    pub to: Option<i64>,
}

pub fn rooms_params(filter: &RoomFilter, offset: i64, limit: i64) -> Value {
    let mut body = serde_json::Map::new();
    body.insert("name".into(), Value::String(filter.name.clone()));
    body.insert("agent".into(), Value::String(filter.agent.clone()));
    body.insert("status".into(), Value::String(filter.status.clone()));
    if let Some(ms) = filter.from {
        body.insert("from".into(), json!({ "$date": ms }));
    }
    if let Some(ms) = filter.to {
        body.insert("to".into(), json!({ "$date": ms }));
    }
    json!([Value::Object(body), offset, limit])
}

/// One current-chats row. `open` is the room document's `open` flag (`!!` is
/// not used: only boolean true is Opened).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatRow {
    pub id: String,
    pub name: String,
    pub agent: String,
    pub started_ms: Option<i64>,
    pub last_ms: Option<i64>,
    pub open: bool,
    pub remove: bool,
}

/// `LivechatRoom.find({ t: 'l' }, { sort: { ts: -1 } })`.
///
/// A missing `ts` sorts last. The trash icon needs `remove-closed-livechat-rooms`
/// and `isClosed` (`!this.open`).
pub fn current_chats(docs: &[Value], can_remove: bool) -> Vec<ChatRow> {
    let mut rows: Vec<ChatRow> = docs
        .iter()
        .filter(|doc| doc.get("t").and_then(|value| value.as_str()) == Some("l"))
        .map(|doc| ChatRow {
            id: text(doc, "_id"),
            name: text(doc, "fname"),
            agent: doc
                .pointer("/servedBy/username")
                .and_then(|value| value.as_str())
                .unwrap_or("")
                .to_string(),
            started_ms: field_ms(doc.get("ts")),
            last_ms: field_ms(doc.get("lm")),
            open: doc.get("open").and_then(|value| value.as_bool()) == Some(true),
            remove: false,
        })
        .collect();
    for row in &mut rows {
        row.remove = can_remove && !row.open;
    }
    rows.sort_by(|left, right| {
        right
            .started_ms
            .cmp(&left.started_ms)
            .then(left.id.cmp(&right.id))
    });
    rows
}

pub fn status_key(open: bool) -> &'static str {
    if open {
        "Opened"
    } else {
        "Closed"
    }
}

/// One enabled department on the queue page, with the agents that survive
/// the offline checkbox.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueueDepartment {
    pub id: String,
    pub name: String,
    pub show_offline: bool,
    pub agents: Vec<QueueAgent>,
}

/// One `livechatQueueUser` row. `count` and `order` are the raw fields.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueueAgent {
    pub username: String,
    pub count: String,
    pub order: String,
}

/// Enabled departments (`enabled: true`), name order, each with its queue
/// users sorted by `count`, `order`, then `username`.
///
/// A user is listed when that department's checkbox is on, or when both
/// collections match: a `users` document whose `status` is not `offline`
/// (a missing status still matches `$ne`), and an `agentUsers` document
/// with `statusLivechat == "available"`.
pub fn queue_departments(
    departments: &[Value],
    queue_users: &[Value],
    meteor_users: &[Value],
    agents: &[Value],
    show_offline: &[String],
) -> Vec<QueueDepartment> {
    let mut rows: Vec<QueueDepartment> = departments
        .iter()
        .filter(|doc| doc.get("enabled").and_then(|value| value.as_bool()) == Some(true))
        .map(|doc| {
            let id = text(doc, "_id");
            let offline = show_offline.iter().any(|item| item == &id);
            QueueDepartment {
                id,
                name: text(doc, "name"),
                show_offline: offline,
                agents: Vec::new(),
            }
        })
        .collect();
    rows.sort_by(|left, right| left.name.cmp(&right.name).then(left.id.cmp(&right.id)));
    for row in &mut rows {
        let mut agents_in = queue_users
            .iter()
            .filter(|doc| text(doc, "departmentId") == row.id)
            .map(|doc| {
                let agent_id = text(doc, "agentId");
                let shown = row.show_offline
                    || (meteor_not_offline(meteor_users, &agent_id)
                        && agent_available(agents, &agent_id));
                (doc, shown)
            })
            .filter(|(_, shown)| *shown)
            .map(|(doc, _)| doc)
            .collect::<Vec<_>>();
        agents_in.sort_by(|left, right| {
            number_key(left, "count")
                .cmp(&number_key(right, "count"))
                .then(number_key(left, "order").cmp(&number_key(right, "order")))
                .then(text(left, "username").cmp(&text(right, "username")))
                .then(text(left, "_id").cmp(&text(right, "_id")))
        });
        row.agents = agents_in
            .into_iter()
            .map(|doc| QueueAgent {
                username: text(doc, "username"),
                count: number_text(doc.get("count")),
                order: number_text(doc.get("order")),
            })
            .collect();
    }
    rows
}

/// `Meteor.users.findOne({ _id, status: { $ne: 'offline' } })`.
fn meteor_not_offline(users: &[Value], id: &str) -> bool {
    if id.is_empty() {
        return false;
    }
    users.iter().any(|user| {
        text(user, "_id") == id
            && user.get("status").and_then(|value| value.as_str()) != Some("offline")
    })
}

/// `AgentUsers.findOne({ _id, statusLivechat: 'available' })`.
fn agent_available(agents: &[Value], id: &str) -> bool {
    if id.is_empty() {
        return false;
    }
    agents
        .iter()
        .any(|agent| text(agent, "_id") == id && text(agent, "statusLivechat") == "available")
}

/// Missing and non-numeric values sort first, the same side as Mongo nulls
/// in an ascending sort.
fn number_key(doc: &Value, key: &str) -> Option<i64> {
    match doc.get(key) {
        Some(Value::Number(number)) => number
            .as_i64()
            .or_else(|| number.as_f64().map(|value| value as i64)),
        Some(Value::String(text)) => text.parse().ok(),
        _ => None,
    }
}

fn number_text(value: Option<&Value>) -> String {
    match value {
        Some(Value::Number(number)) => {
            if let Some(whole) = number.as_i64() {
                whole.to_string()
            } else if let Some(float) = number.as_f64() {
                if float.fract() == 0.0 {
                    format!("{}", float as i64)
                } else {
                    format!("{float}")
                }
            } else {
                String::new()
            }
        }
        Some(Value::String(text)) => text.clone(),
        _ => String::new(),
    }
}

/// `livechat:visitorHistory` argument `{ rid }`.
pub fn visitor_history_params(room_id: &str) -> Value {
    json!([{ "rid": room_id }])
}

/// `room.v._id` for the history query.
pub fn room_visitor_id(room: &Value) -> String {
    room.pointer("/v/_id")
        .and_then(|value| value.as_str())
        .unwrap_or("")
        .to_string()
}

/// One earlier room of the same visitor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PastChat {
    pub id: String,
    pub ts_ms: Option<i64>,
    pub label: String,
}

/// `visitorHistory` `previousChats`: other rooms of this visitor, newest `ts`
/// first. A missing `ts` sorts last.
pub fn past_chats(docs: &[Value], room_id: &str, visitor_id: &str) -> Vec<PastChat> {
    if visitor_id.is_empty() {
        return Vec::new();
    }
    let mut rows: Vec<PastChat> = docs
        .iter()
        .filter(|doc| text(doc, "_id") != room_id)
        .filter(|doc| room_visitor_id(doc) == visitor_id)
        .map(|doc| PastChat {
            id: text(doc, "_id"),
            ts_ms: field_ms(doc.get("ts")),
            label: text(doc, "label"),
        })
        .collect();
    rows.sort_by(|left, right| right.ts_ms.cmp(&left.ts_ms).then(left.id.cmp(&right.id)));
    rows
}

/// `moment(ts).format('L LTS')`, plus ` - ${label}` when `label` is set.
pub fn past_title(stamp: &str, label: &str) -> String {
    if label.is_empty() {
        stamp.to_string()
    } else {
        format!("{stamp} - {label}")
    }
}

/// `moment(field)` is the current time when the field is missing.
pub fn moment_ms(value: Option<&Value>, now_ms: i64) -> i64 {
    field_ms(value).unwrap_or(now_ms)
}

/// `LivechatRoomType.canSendMessage`: only `room.open === true`.
pub fn sends_messages(open_field: Option<&Value>) -> bool {
    open_field.and_then(|value| value.as_bool()) == Some(true)
}

pub fn remove_room_params(room_id: &str) -> Value {
    json!([room_id])
}

/// Blank and whitespace-only comments stay in the dialog
/// (`Please_add_a_comment_to_close_the_room`). The sent comment is not trimmed.
pub fn close_comment_error(comment: &str) -> Option<&'static str> {
    if comment.is_empty() || comment.trim().is_empty() {
        Some("Please_add_a_comment_to_close_the_room")
    } else {
        None
    }
}

pub fn close_room_params(room_id: &str, comment: &str) -> Value {
    json!([room_id, comment])
}

/// `livechat:transfer`. A chosen user wins; otherwise a department. Neither
/// still calls the method with only `roomId`, the same as an untouched form.
pub fn transfer_params(room_id: &str, user_id: &str, department_id: &str) -> Value {
    let mut body = serde_json::Map::new();
    body.insert("roomId".into(), Value::String(room_id.to_string()));
    if !user_id.is_empty() {
        body.insert("userId".into(), Value::String(user_id.to_string()));
    } else if !department_id.is_empty() {
        body.insert(
            "departmentId".into(),
            Value::String(department_id.to_string()),
        );
    }
    json!([Value::Object(body)])
}

pub fn save_info_params(guest_id: &str, room_id: &str, seed: &EditSeed) -> Value {
    json!([
        {
            "_id": guest_id,
            "name": seed.name,
            "email": seed.email,
            "phone": seed.phone,
        },
        {
            "_id": room_id,
            "topic": seed.topic,
            "tags": seed.tags,
        }
    ])
}

pub fn return_inquiry_params(room_id: &str) -> Value {
    json!([room_id])
}

pub fn visitor_params(room_id: &str) -> Value {
    json!([{ "rid": room_id }])
}

/// Agents the forward select lists: not me, not offline, livechat available.
/// Sort is `name`, then `username`.
pub fn forward_agents(agents: &[Value], my_id: &str) -> Vec<Value> {
    let mut rows: Vec<Value> = agents
        .iter()
        .filter(|agent| text(agent, "_id") != my_id)
        .filter(|agent| text(agent, "status") != "offline")
        .filter(|agent| text(agent, "statusLivechat") == "available")
        .cloned()
        .collect();
    rows.sort_by(|left, right| {
        text(left, "name")
            .cmp(&text(right, "name"))
            .then(text(left, "username").cmp(&text(right, "username")))
            .then(text(left, "_id").cmp(&text(right, "_id")))
    });
    rows
}

pub fn agent_label(agent: &Value) -> String {
    let name = text(agent, "name");
    if !name.is_empty() {
        name
    } else {
        text(agent, "username")
    }
}

/// `LivechatDepartment.find({ enabled: true })`. Order is the publication order.
pub fn enabled_departments(departments: &[Value]) -> Vec<Value> {
    departments
        .iter()
        .filter(|department| {
            department.get("enabled").and_then(|value| value.as_bool()) == Some(true)
        })
        .cloned()
        .collect()
}

/// `visitorInfo` `canSeeButtons`: the `livechat-manager` role, or a subscription.
pub fn can_see_buttons(is_manager: bool, subscribed: bool) -> bool {
    is_manager || subscribed
}

pub fn guest_pool(routing: &str) -> bool {
    routing == "Guest_Pool"
}

/// A real subscription document has `_id` (synthetic rows opened from Current
/// chats do not). `canSeeButtons` uses `Subscriptions.findOne({ rid })`.
pub fn has_subscription(sub: &Value) -> bool {
    sub.get("_id").and_then(|value| value.as_str()).is_some()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditSeed {
    pub name: String,
    pub email: String,
    pub phone: String,
    pub topic: String,
    pub tags: String,
}

/// Edit form values. Tags use `Array#toString` (comma, no space), not `joinTags`.
pub fn edit_seed(visitor: &Value, room: &Value) -> EditSeed {
    EditSeed {
        name: text(visitor, "name"),
        email: visitor
            .pointer("/visitorEmails/0/address")
            .and_then(|value| value.as_str())
            .unwrap_or("")
            .to_string(),
        phone: visitor
            .pointer("/phone/0/phoneNumber")
            .and_then(|value| value.as_str())
            .unwrap_or("")
            .to_string(),
        topic: text(room, "topic"),
        tags: tags_field(room.get("tags")),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomRow {
    pub label: String,
    pub value: String,
}

/// `visitorInfo` `customFields`. `None` when both `livechatData` maps are empty
/// (the heading stays hidden). An empty vec still shows the heading: every
/// value was hidden or had no field definition.
pub fn custom_rows(visitor: &Value, room: &Value, fields: &[Value]) -> Option<Vec<CustomRow>> {
    let data = merged_livechat_data(visitor.get("livechatData"), room.get("livechatData"));
    if data.is_empty() {
        return None;
    }
    let mut rows = Vec::new();
    for (id, value) in data {
        let Some(field) = fields.iter().find(|field| text(field, "_id") == id) else {
            continue;
        };
        if text(field, "visibility") == "hidden" {
            continue;
        }
        rows.push(CustomRow {
            label: text(field, "label"),
            value: display_value(&value),
        });
    }
    Some(rows)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NavPage {
    pub title: String,
    pub href: String,
    pub ts_ms: Option<i64>,
}

/// `visitorNavigation` pages for this room, newest first.
/// An empty title is the `Empty_title` string (the caller translates it).
pub fn navigation_pages(docs: &[Value], room_id: &str) -> Vec<NavPage> {
    let mut pages: Vec<NavPage> = docs
        .iter()
        .filter(|doc| text(doc, "rid") == room_id)
        .map(|doc| NavPage {
            title: doc
                .pointer("/navigation/page/title")
                .and_then(|value| value.as_str())
                .unwrap_or("")
                .to_string(),
            href: doc
                .pointer("/navigation/page/location/href")
                .and_then(|value| value.as_str())
                .unwrap_or("")
                .to_string(),
            ts_ms: field_ms(doc.get("ts")),
        })
        .collect();
    pages.sort_by(|left, right| {
        right
            .ts_ms
            .cmp(&left.ts_ms)
            .then(left.href.cmp(&right.href))
    });
    pages
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VisitorMail {
    pub address: String,
    pub verified: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VisitorFace {
    pub name: String,
    pub username: String,
    /// Empty when `userAgent` is missing. The status icon is inside that check.
    pub status: String,
    pub utc: String,
    pub emails: Vec<VisitorMail>,
    pub phones: Vec<String>,
    pub created_ms: Option<i64>,
    pub last_login_ms: Option<i64>,
    pub show_login: bool,
    pub ip: String,
    pub os: String,
    pub os_icon: String,
    pub browser: String,
    pub browser_icon: String,
}

/// The visitor card. Status, OS, and browser are filled only when `userAgent`
/// is set, matching the `user()` helper.
pub fn visitor_face(visitor: &Value, room: &Value) -> VisitorFace {
    let agent = text(visitor, "userAgent");
    let parsed = if agent.is_empty() {
        None
    } else {
        Some(parse_user_agent(&agent))
    };
    let status = if parsed.is_some() {
        room.pointer("/v/status")
            .and_then(|value| value.as_str())
            .filter(|status| !status.is_empty())
            .unwrap_or("offline")
            .to_string()
    } else {
        String::new()
    };
    let (os, os_icon, browser, browser_icon) = match parsed {
        Some(parsed) => (
            parsed.os,
            parsed.os_icon,
            parsed.browser,
            parsed.browser_icon,
        ),
        None => (String::new(), String::new(), String::new(), String::new()),
    };
    VisitorFace {
        name: text(visitor, "name"),
        username: text(visitor, "username"),
        status,
        utc: scalar_text(visitor.get("utc")),
        emails: visitor_emails(visitor.get("visitorEmails")),
        phones: visitor_phones(visitor.get("phone")),
        created_ms: field_ms(visitor.get("createdAt")),
        last_login_ms: field_ms(visitor.get("lastLogin")),
        show_login: visitor
            .get("lastLogin")
            .is_some_and(|value| !value.is_null()),
        ip: text(visitor, "ip"),
        os,
        os_icon,
        browser,
        browser_icon,
    }
}

/// OS and browser names from the subset of ua-parser-js 0.7 that the visitor
/// card displays. The icon is `name.toLowerCase()`, except Mac OS and iOS,
/// which use `apple`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedAgent {
    pub os: String,
    pub os_icon: String,
    pub browser: String,
    pub browser_icon: String,
}

pub fn parse_user_agent(agent: &str) -> ParsedAgent {
    let (os_name, os_version) = os_of(agent);
    let (browser_name, browser_version) = browser_of(agent);
    ParsedAgent {
        os: join_name(os_name, os_version.as_deref()),
        os_icon: os_icon(os_name),
        browser: join_name(browser_name, browser_version.as_deref()),
        browser_icon: browser_name.unwrap_or("").to_lowercase(),
    }
}

pub fn room_facebook(room: &Value) -> String {
    room.pointer("/facebook/page/name")
        .and_then(|value| value.as_str())
        .unwrap_or("")
        .to_string()
}

pub fn room_sms(room: &Value) -> bool {
    match room.get("sms") {
        Some(Value::Bool(value)) => *value,
        Some(Value::String(value)) => !value.is_empty(),
        Some(Value::Object(_)) | Some(Value::Array(_)) => true,
        Some(Value::Number(value)) => value.as_f64().unwrap_or(0.0) != 0.0,
        _ => false,
    }
}

pub fn room_topic(room: &Value) -> String {
    text(room, "topic")
}

pub fn room_tags(room: &Value) -> String {
    match room.get("tags") {
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(|item| item.as_str())
            .collect::<Vec<_>>()
            .join(", "),
        Some(Value::String(value)) if !value.is_empty() => value.clone(),
        _ => String::new(),
    }
}

fn field_ms(value: Option<&Value>) -> Option<i64> {
    let value = value?;
    let iso = crate::ddp::ts_string(Some(value));
    if iso.is_empty() {
        None
    } else {
        crate::ddp::iso_millis(&iso)
    }
}

fn tags_field(value: Option<&Value>) -> String {
    match value {
        Some(Value::Array(items)) => items
            .iter()
            .map(|item| match item {
                Value::String(text) => text.clone(),
                other => other.to_string(),
            })
            .collect::<Vec<_>>()
            .join(","),
        Some(Value::String(text)) => text.clone(),
        _ => String::new(),
    }
}

fn visitor_emails(value: Option<&Value>) -> Vec<VisitorMail> {
    let Some(Value::Array(items)) = value else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            let address = text(item, "address");
            if address.is_empty() {
                None
            } else {
                Some(VisitorMail {
                    address,
                    verified: item.get("verified").and_then(|value| value.as_bool()) == Some(true),
                })
            }
        })
        .collect()
}

fn visitor_phones(value: Option<&Value>) -> Vec<String> {
    let Some(Value::Array(items)) = value else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            let number = text(item, "phoneNumber");
            if number.is_empty() {
                None
            } else {
                Some(number)
            }
        })
        .collect()
}

fn scalar_text(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(text)) if !text.is_empty() => text.clone(),
        Some(Value::Number(number)) => number.to_string(),
        Some(Value::Bool(value)) => value.to_string(),
        _ => String::new(),
    }
}

fn display_value(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Number(number) => number.to_string(),
        Value::Bool(value) => value.to_string(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

fn merged_livechat_data(visitor: Option<&Value>, room: Option<&Value>) -> Vec<(String, Value)> {
    let mut rows: Vec<(String, Value)> = Vec::new();
    extend_data(&mut rows, visitor);
    extend_data(&mut rows, room);
    rows
}

fn extend_data(rows: &mut Vec<(String, Value)>, value: Option<&Value>) {
    let Some(Value::Object(obj)) = value else {
        return;
    };
    for (key, item) in obj {
        if let Some((_, slot)) = rows.iter_mut().find(|(id, _)| id == key) {
            *slot = item.clone();
        } else {
            rows.push((key.clone(), item.clone()));
        }
    }
}

fn join_name(name: Option<&str>, version: Option<&str>) -> String {
    match (name, version.filter(|version| !version.is_empty())) {
        (Some(name), Some(version)) => format!("{name} {version}"),
        (Some(name), None) => name.to_string(),
        _ => String::new(),
    }
}

fn os_icon(name: Option<&str>) -> String {
    match name {
        Some("Mac OS" | "iOS") => "apple".into(),
        Some(name) => name.to_lowercase(),
        None => String::new(),
    }
}

fn os_of(agent: &str) -> (Option<&str>, Option<String>) {
    if agent.contains("iPhone") || agent.contains("iPad") || agent.contains("iPod") {
        return (
            Some("iOS"),
            version_after(agent, &["iPhone OS ", "CPU OS ", "OS "]),
        );
    }
    if let Some(version) = capture_after(agent, "Android ") {
        return (Some("Android"), Some(version));
    }
    if let Some(nt) = capture_after(agent, "Windows NT ") {
        let pair = nt.split('.').take(2).collect::<Vec<_>>().join(".");
        let version = match pair.as_str() {
            "10.0" => "10".to_string(),
            "6.3" => "8.1".to_string(),
            "6.2" => "8".to_string(),
            "6.1" => "7".to_string(),
            "6.0" => "Vista".to_string(),
            "5.1" => "XP".to_string(),
            other => other.to_string(),
        };
        return (Some("Windows"), Some(version));
    }
    if agent.contains("Mac OS X") {
        let version = capture_after(agent, "Mac OS X ").map(|text| text.replace('_', "."));
        return (Some("Mac OS"), version);
    }
    if agent.contains("Linux") {
        return (Some("Linux"), None);
    }
    (None, None)
}

fn browser_of(agent: &str) -> (Option<&str>, Option<String>) {
    if let Some(version) = token_version(agent, "Edg/") {
        return (Some("Edge"), Some(version));
    }
    if let Some(version) = token_version(agent, "Edge/") {
        return (Some("Edge"), Some(version));
    }
    if let Some(version) = token_version(agent, "OPR/") {
        return (Some("Opera"), Some(version));
    }
    if let Some(version) = token_version(agent, "Chrome/") {
        return (Some("Chrome"), Some(version));
    }
    if let Some(version) = token_version(agent, "Firefox/") {
        return (Some("Firefox"), Some(version));
    }
    if agent.contains("MSIE") || agent.contains("Trident/") {
        let version = token_version(agent, "MSIE ").or_else(|| token_version(agent, "rv:"));
        return (Some("IE"), version);
    }
    if agent.contains("Safari") {
        if let Some(version) = token_version(agent, "Version/") {
            let name = if agent.contains("Mobile") {
                "Mobile Safari"
            } else {
                "Safari"
            };
            return (Some(name), Some(version));
        }
    }
    (None, None)
}

fn version_after(agent: &str, markers: &[&str]) -> Option<String> {
    for marker in markers {
        if let Some(version) = capture_after(agent, marker) {
            return Some(version.replace('_', "."));
        }
    }
    None
}

fn capture_after(agent: &str, marker: &str) -> Option<String> {
    let rest = agent.split_once(marker)?.1;
    let token: String = rest
        .chars()
        .take_while(|ch| ch.is_ascii_digit() || *ch == '.' || *ch == '_')
        .collect();
    if token.is_empty() {
        None
    } else {
        Some(token)
    }
}

fn token_version(agent: &str, marker: &str) -> Option<String> {
    capture_after(agent, marker).map(|token| token.replace('_', "."))
}

/// One manager sidebar row that this client can open. The flex template lists
/// every route; rows without a screen stay off the nav.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ManagerLink {
    pub id: &'static str,
    pub label: &'static str,
}

/// `livechatFlex.html` order. The dashboard route is not a row in that list.
pub fn manager_links() -> &'static [ManagerLink] {
    &[
        ManagerLink {
            id: "current",
            label: "Current_Chats",
        },
        ManagerLink {
            id: "analytics",
            label: "Analytics",
        },
        ManagerLink {
            id: "monitor",
            label: "Real_Time_Monitoring",
        },
        ManagerLink {
            id: "users",
            label: "User_management",
        },
        ManagerLink {
            id: "departments",
            label: "Departments",
        },
        ManagerLink {
            id: "triggers",
            label: "Triggers",
        },
        ManagerLink {
            id: "fields",
            label: "Custom_Fields",
        },
        ManagerLink {
            id: "installation",
            label: "Installation",
        },
        ManagerLink {
            id: "appearance",
            label: "Appearance",
        },
        ManagerLink {
            id: "webhooks",
            label: "Webhooks",
        },
        ManagerLink {
            id: "facebook",
            label: "Facebook Messenger",
        },
        ManagerLink {
            id: "office",
            label: "Office_Hours",
        },
    ]
}

/// `livechatDashboard.html`. The content heading is the literal `Dashboard`,
/// not the route title `Livechat_Dashboard`. `requiresPermission` draws that
/// heading only for `view-livechat-manager`; otherwise the body is empty.
pub fn dashboard_heading(can_manage: bool) -> Option<&'static str> {
    can_manage.then_some("Dashboard")
}

/// The sidebar item stays lit on the edit route as well as the list.
pub fn manager_link_on(id: &str, chats: bool, page: &str) -> bool {
    match id {
        "current" => page.is_empty() && chats,
        "users" => page == "users",
        "departments" => page == "departments" || page == "department",
        "triggers" => page == "triggers" || page == "trigger",
        "fields" => page == "fields" || page == "field",
        "installation" => page == "installation",
        "appearance" => page == "appearance",
        "analytics" => page == "analytics",
        "monitor" => page == "monitor",
        "webhooks" => page == "webhooks",
        "facebook" => page == "facebook",
        "office" => page == "office",
        _ => false,
    }
}

/// `{{#if}}` in the department table. Only a real boolean true is not enough:
/// any JS truthy value is Yes.
pub fn yes_no_key(value: Option<&Value>) -> &'static str {
    if truthy(value) {
        "Yes"
    } else {
        "No"
    }
}

fn truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(flag)) => *flag,
        Some(Value::Number(number)) => number.as_f64().is_some_and(|value| value != 0.0),
        Some(Value::String(text)) => !text.is_empty(),
        Some(Value::Array(_) | Value::Object(_)) => true,
    }
}

/// One `livechatDepartments` row. The template does not sort; this client
/// orders by name then `_id` because the subscription result is unordered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DepartmentRow {
    pub id: String,
    pub name: String,
    pub description: String,
    pub agents: String,
    pub enabled: &'static str,
    pub registration: &'static str,
}

pub fn department_rows(docs: &[Value]) -> Vec<DepartmentRow> {
    let mut rows: Vec<DepartmentRow> = docs
        .iter()
        .filter_map(|doc| {
            let id = text(doc, "_id");
            if id.is_empty() {
                return None;
            }
            Some(DepartmentRow {
                id,
                name: text(doc, "name"),
                description: text(doc, "description"),
                agents: number_text(doc.get("numAgents")),
                enabled: yes_no_key(doc.get("enabled")),
                registration: yes_no_key(doc.get("showOnRegistration")),
            })
        })
        .collect();
    rows.sort_by(|left, right| left.name.cmp(&right.name).then(left.id.cmp(&right.id)));
    rows
}

/// `livechat:departments` with no argument is the list.
pub fn departments_list_params() -> Value {
    json!([])
}

/// Edit passes the id. New passes null: `FlowRouter.getParam('_id')` is
/// undefined and EJSON writes null, so the publication queries `_id: null`.
pub fn departments_one_params(id: &str) -> Value {
    if id.is_empty() {
        json!([null])
    } else {
        json!([id])
    }
}

pub fn department_agents_params(id: &str) -> Value {
    json!([id])
}

pub fn agents_subscription_params() -> Value {
    json!([])
}

pub fn remove_department_params(id: &str) -> Value {
    json!([id])
}

/// Radios on the department form. `None` means neither button is checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DepartmentForm {
    pub id: String,
    pub enabled: Option<bool>,
    pub name: String,
    pub description: String,
    /// Missing `showOnRegistration` is Yes (`=== undefined && value === true`).
    /// `null` and any other type check neither radio.
    pub show_on_registration: Option<bool>,
}

/// New form's reactive value is `{ enabled: true }`. Show-on-registration is
/// missing, and the helper checks Yes for that.
pub fn blank_department() -> DepartmentForm {
    department_form(&json!({ "enabled": true }))
}

pub fn department_form(doc: &Value) -> DepartmentForm {
    DepartmentForm {
        id: text(doc, "_id"),
        enabled: match doc.get("enabled") {
            Some(Value::Bool(value)) => Some(*value),
            _ => None,
        },
        name: text(doc, "name"),
        description: text(doc, "description"),
        show_on_registration: match doc.get("showOnRegistration") {
            None => Some(true),
            Some(Value::Bool(value)) => Some(*value),
            Some(_) => None,
        },
    }
}

pub fn radio_choice(value: Option<bool>) -> &'static str {
    match value {
        Some(true) => "yes",
        Some(false) => "no",
        None => "",
    }
}

pub fn choice_enabled(choice: &str) -> Option<bool> {
    match choice {
        "yes" => Some(true),
        "no" => Some(false),
        _ => None,
    }
}

/// Enabled is checked before the name, and both toasts return before Saving.
pub fn department_error(enabled: Option<bool>, name: &str) -> Option<&'static str> {
    if enabled.is_none() {
        return Some("Please_select_enabled_yes_or_no");
    }
    if name.trim().is_empty() {
        return Some("Please_fill_a_name");
    }
    None
}

/// Arguments of `livechat:saveDepartment`. Name and description are trimmed.
/// `count` and `order` stay the input strings (`.val()`).
#[derive(Debug, Clone, PartialEq)]
pub struct DepartmentSave {
    pub id: String,
    pub enabled: bool,
    pub name: String,
    pub description: String,
    pub show_on_registration: bool,
    pub agents: Vec<Value>,
}

pub fn department_params(save: &DepartmentSave) -> Value {
    json!([
        save.id,
        {
            "enabled": save.enabled,
            "name": save.name.trim(),
            "description": save.description.trim(),
            "showOnRegistration": save.show_on_registration,
        },
        save.agents,
    ])
}

/// A department-agent document with `count` and `order` as input strings.
pub fn agent_record(doc: &Value) -> Value {
    let mut obj = doc.as_object().cloned().unwrap_or_default();
    let count = number_text(doc.get("count"));
    let order = number_text(doc.get("order"));
    obj.insert("count".into(), Value::String(count));
    obj.insert("order".into(), Value::String(order));
    Value::Object(obj)
}

/// `click .available-agents li`: `agentId` becomes the user id and `_id` is
/// removed. Count and order inputs start empty.
pub fn added_agent(user: &Value) -> Value {
    let mut obj = user.as_object().cloned().unwrap_or_default();
    if let Some(id) = obj.remove("_id") {
        obj.insert("agentId".into(), id);
    }
    obj.insert("count".into(), Value::String(String::new()));
    obj.insert("order".into(), Value::String(String::new()));
    Value::Object(obj)
}

fn sort_agents(agents: &mut [Value]) {
    agents.sort_by(|left, right| {
        text(left, "username")
            .cmp(&text(right, "username"))
            .then(text(left, "agentId").cmp(&text(right, "agentId")))
    });
}

/// `selectedAgents`: username order. Rows without an agent id or username
/// cannot be saved (`agentId` and `username` are required strings).
pub fn selected_agents(docs: &[Value]) -> Vec<Value> {
    let mut rows: Vec<Value> = docs
        .iter()
        .filter(|doc| !text(doc, "agentId").is_empty() && !text(doc, "username").is_empty())
        .map(agent_record)
        .collect();
    sort_agents(&mut rows);
    rows
}

/// One `AgentUsers` row still available. Sorted by username, like the cursor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentChoice {
    pub id: String,
    pub username: String,
}

pub fn available_agents(users: &[Value], selected: &[Value]) -> Vec<AgentChoice> {
    let mut rows: Vec<AgentChoice> = users
        .iter()
        .filter_map(|user| {
            let username = text(user, "username");
            let id = text(user, "_id");
            if username.is_empty() || id.is_empty() {
                return None;
            }
            if selected
                .iter()
                .any(|agent| text(agent, "username") == username)
            {
                return None;
            }
            Some(AgentChoice { id, username })
        })
        .collect();
    rows.sort_by(|left, right| {
        left.username
            .cmp(&right.username)
            .then(left.id.cmp(&right.id))
    });
    rows
}

pub fn with_agent(agents: &[Value], user: &Value) -> Vec<Value> {
    let mut next = agents.to_vec();
    let username = text(user, "username");
    if username.is_empty() || text(user, "_id").is_empty() {
        return next;
    }
    if next.iter().any(|agent| text(agent, "username") == username) {
        return next;
    }
    next.push(added_agent(user));
    sort_agents(&mut next);
    next
}

/// The trash icon removes that agent. New rows have no `_id`, so this matches
/// `agentId` (the click target) rather than `_id === undefined`.
pub fn without_agent(agents: &[Value], agent_id: &str) -> Vec<Value> {
    agents
        .iter()
        .filter(|agent| text(agent, "agentId") != agent_id)
        .cloned()
        .collect()
}

pub fn write_agent_inputs(agents: &mut [Value], agent_id: &str, count: &str, order: &str) {
    let Some(agent) = agents
        .iter_mut()
        .find(|agent| text(agent, "agentId") == agent_id)
    else {
        return;
    };
    let Some(obj) = agent.as_object_mut() else {
        return;
    };
    obj.insert("count".into(), Value::String(count.to_string()));
    obj.insert("order".into(), Value::String(order.to_string()));
}

/// One `livechatCustomFields` row. The Field column is `_id`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomFieldRow {
    pub id: String,
    pub label: String,
    pub scope: String,
    pub visibility: String,
}

pub fn custom_field_rows(docs: &[Value]) -> Vec<CustomFieldRow> {
    let mut rows: Vec<CustomFieldRow> = docs
        .iter()
        .filter_map(|doc| {
            let id = text(doc, "_id");
            if id.is_empty() {
                return None;
            }
            Some(CustomFieldRow {
                id,
                label: text(doc, "label"),
                scope: text(doc, "scope"),
                visibility: text(doc, "visibility"),
            })
        })
        .collect();
    rows.sort_by(|left, right| left.id.cmp(&right.id));
    rows
}

pub fn custom_fields_list_params() -> Value {
    json!([])
}

/// Same null-for-new rule as departments. `s.trim(null)` is empty, so a new
/// form's subscription returns every custom field and `findOne` misses.
pub fn custom_fields_one_params(id: &str) -> Value {
    if id.is_empty() {
        json!([null])
    } else {
        json!([id])
    }
}

pub fn remove_custom_field_params(id: &str) -> Value {
    json!([id])
}

/// The form. A new field is `{}`: scope and visibility fall through to the
/// first `<option>` (visitor, visible) because neither `selected` is set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomFieldForm {
    pub id: String,
    pub field: String,
    pub label: String,
    pub scope: String,
    pub visibility: String,
    pub locked: bool,
}

pub fn custom_field_form(doc: &Value) -> CustomFieldForm {
    let id = text(doc, "_id");
    let scope = match text(doc, "scope").as_str() {
        "room" => "room",
        _ => "visitor",
    };
    let visibility = match text(doc, "visibility").as_str() {
        "hidden" => "hidden",
        _ => "visible",
    };
    CustomFieldForm {
        field: id.clone(),
        locked: !id.is_empty(),
        id,
        label: text(doc, "label"),
        scope: scope.to_string(),
        visibility: visibility.to_string(),
    }
}

/// `/^[0-9a-zA-Z-_]+$/`. The hyphen is literal: `A-Z` consumes the range, so
/// letters, digits, `-`, and `_` pass. The check runs on the raw input.
pub fn custom_field_name_ok(field: &str) -> bool {
    !field.is_empty()
        && field
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_')
}

pub fn custom_field_error(field: &str, label: &str) -> Option<&'static str> {
    if !custom_field_name_ok(field) {
        return Some("error-invalid-custom-field-name");
    }
    if label.trim().is_empty() {
        return Some("Please_fill_a_label");
    }
    None
}

/// Arguments of `livechat:saveCustomField`. Label and field are not trimmed.
/// Scope and visibility are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomFieldSave {
    pub id: String,
    pub field: String,
    pub label: String,
    pub scope: String,
    pub visibility: String,
}

pub fn custom_field_params(save: &CustomFieldSave) -> Value {
    json!([
        save.id,
        {
            "field": save.field,
            "label": save.label,
            "scope": save.scope.trim(),
            "visibility": save.visibility.trim(),
        }
    ])
}

/// One `livechatTriggers` row. The template does not sort; this client orders
/// by name then `_id` because the subscription result is unordered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TriggerRow {
    pub id: String,
    pub name: String,
    pub description: String,
    pub enabled: &'static str,
}

pub fn trigger_rows(docs: &[Value]) -> Vec<TriggerRow> {
    let mut rows: Vec<TriggerRow> = docs
        .iter()
        .filter_map(|doc| {
            let id = text(doc, "_id");
            if id.is_empty() {
                return None;
            }
            Some(TriggerRow {
                id,
                name: text(doc, "name"),
                description: text(doc, "description"),
                enabled: yes_no_key(doc.get("enabled")),
            })
        })
        .collect();
    rows.sort_by(|left, right| left.name.cmp(&right.name).then(left.id.cmp(&right.id)));
    rows
}

/// `livechat:triggers` with no argument is the list.
pub fn triggers_list_params() -> Value {
    json!([])
}

/// Edit passes the id. New passes null: `FlowRouter.getParam('_id')` is
/// undefined and EJSON writes null, so the publication queries `_id: null`.
pub fn triggers_one_params(id: &str) -> Value {
    if id.is_empty() {
        json!([null])
    } else {
        json!([id])
    }
}

pub fn remove_trigger_params(id: &str) -> Value {
    json!([id])
}

/// `Livechat_Routing_Method === 'Guest_Pool'` disables the queue sender.
pub fn queue_sender_disabled(routing: &str) -> bool {
    routing == "Guest_Pool"
}

/// One condition row. Both inputs stay in the form; save reads the visible one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TriggerCondition {
    pub name: String,
    pub page_url: String,
    pub time_on_site: String,
}

impl TriggerCondition {
    fn blank() -> Self {
        Self {
            name: "page-url".into(),
            page_url: String::new(),
            time_on_site: String::new(),
        }
    }

    /// The value `livechatTriggersForm` puts on the condition it saves.
    pub fn visible_value(&self) -> &str {
        if self.name == "time-on-site" {
            &self.time_on_site
        } else {
            &self.page_url
        }
    }
}

/// One send-message action. The select has no other action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TriggerAction {
    pub sender: String,
    pub agent_name: String,
    pub message: String,
}

impl TriggerAction {
    fn blank() -> Self {
        Self {
            sender: String::new(),
            agent_name: String::new(),
            message: String::new(),
        }
    }
}

/// The trigger form. `enabled` is `None` when neither radio matches
/// (`$eq` boolean). `run_once` is `yes`, `no`, or `""` (neither radio).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TriggerForm {
    pub id: String,
    pub name: String,
    pub description: String,
    pub enabled: Option<bool>,
    pub run_once: String,
    pub conditions: Vec<TriggerCondition>,
    pub actions: Vec<TriggerAction>,
}

/// New form: neither Enabled radio, Run once is No, one empty page-url
/// condition, and one send-message action with no sender.
pub fn blank_trigger() -> TriggerForm {
    TriggerForm {
        id: String::new(),
        name: String::new(),
        description: String::new(),
        enabled: None,
        run_once: "no".into(),
        conditions: vec![TriggerCondition::blank()],
        actions: vec![TriggerAction::blank()],
    }
}

/// `(trigger && trigger.runOnce) || false`, then `$eq` against true and false.
/// A boolean selects a radio. A truthy non-boolean matches neither. Falsy
/// values become false, so No is checked.
pub fn run_once_choice(value: Option<&Value>) -> &'static str {
    match value {
        Some(Value::Bool(true)) => "yes",
        None | Some(Value::Null) | Some(Value::Bool(false)) => "no",
        Some(Value::Number(number)) if number.as_f64() == Some(0.0) => "no",
        Some(Value::String(text)) if text.is_empty() => "no",
        Some(_) => "",
    }
}

pub fn trigger_form(doc: &Value) -> TriggerForm {
    let mut form = blank_trigger();
    form.id = text(doc, "_id");
    form.name = text(doc, "name");
    form.description = text(doc, "description");
    form.enabled = match doc.get("enabled") {
        Some(Value::Bool(flag)) => Some(*flag),
        _ => None,
    };
    form.run_once = run_once_choice(doc.get("runOnce")).to_string();
    form.conditions = conditions_from(doc);
    form.actions = actions_from(doc);
    form
}

fn conditions_from(doc: &Value) -> Vec<TriggerCondition> {
    let Some(list) = doc.get("conditions").and_then(Value::as_array) else {
        return vec![TriggerCondition::blank()];
    };
    if list.is_empty() {
        return vec![TriggerCondition::blank()];
    }
    list.iter().map(condition_from).collect()
}

fn condition_from(doc: &Value) -> TriggerCondition {
    let raw = text(doc, "name");
    let value = scalar_text(doc.get("value"));
    if raw == "time-on-site" {
        TriggerCondition {
            name: raw,
            page_url: String::new(),
            time_on_site: value,
        }
    } else if raw == "page-url" {
        TriggerCondition {
            name: raw,
            page_url: value,
            time_on_site: String::new(),
        }
    } else {
        // An unknown name leaves every `selected` unset, so the browser shows
        // the first option, and `valueFor` leaves the input empty.
        TriggerCondition::blank()
    }
}

fn actions_from(doc: &Value) -> Vec<TriggerAction> {
    let Some(list) = doc.get("actions").and_then(Value::as_array) else {
        return vec![TriggerAction::blank()];
    };
    if list.is_empty() {
        return vec![TriggerAction::blank()];
    }
    list.iter().map(action_from).collect()
}

fn action_from(doc: &Value) -> TriggerAction {
    let params = doc.get("params");
    TriggerAction {
        sender: params
            .map(|value| text(value, "sender"))
            .unwrap_or_default(),
        agent_name: params.map(|value| text(value, "name")).unwrap_or_default(),
        message: params
            .map(|value| scalar_text(value.get("msg")))
            .unwrap_or_default(),
    }
}

/// A part edit from the form. `kind` is `condition` or `action`.
pub fn apply_trigger_part(
    form: &mut TriggerForm,
    kind: &str,
    index: i32,
    field: &str,
    value: &str,
    queue_disabled: bool,
) {
    if index < 0 {
        return;
    }
    let index = index as usize;
    match kind {
        "condition" => write_condition(&mut form.conditions, index, field, value),
        "action" => write_action(&mut form.actions, index, field, value, queue_disabled),
        _ => {}
    }
}

fn write_condition(parts: &mut [TriggerCondition], index: usize, field: &str, value: &str) {
    let Some(part) = parts.get_mut(index) else {
        return;
    };
    match field {
        "name" if value == "page-url" || value == "time-on-site" => part.name = value.to_string(),
        "page-url" => part.page_url = value.to_string(),
        "time-on-site" => part.time_on_site = value.to_string(),
        _ => {}
    }
}

fn write_action(
    parts: &mut [TriggerAction],
    index: usize,
    field: &str,
    value: &str,
    queue_disabled: bool,
) {
    let Some(part) = parts.get_mut(index) else {
        return;
    };
    match field {
        "sender"
            if value.is_empty() || value == "custom" || (value == "queue" && !queue_disabled) =>
        {
            part.sender = value.to_string();
        }
        "agent" => part.agent_name = value.to_string(),
        "message" => part.message = value.to_string(),
        _ => {}
    }
}

/// Arguments of `livechat:saveTrigger`. Name and description are not trimmed.
/// A new trigger omits `_id` (`FlowRouter.getParam` is undefined). Enabled and
/// run-once are true only when that radio is `1`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TriggerSave {
    pub id: String,
    pub name: String,
    pub description: String,
    pub enabled: bool,
    pub run_once: bool,
    pub conditions: Vec<TriggerCondition>,
    pub actions: Vec<TriggerAction>,
}

pub fn trigger_params(save: &TriggerSave) -> Value {
    let conditions: Vec<Value> = save
        .conditions
        .iter()
        .map(|part| {
            json!({
                "name": part.name,
                "value": part.visible_value(),
            })
        })
        .collect();
    let actions: Vec<Value> = save
        .actions
        .iter()
        .map(|part| {
            let mut params = serde_json::Map::new();
            params.insert("sender".into(), json!(part.sender));
            params.insert("msg".into(), json!(part.message));
            if part.sender == "custom" {
                params.insert("name".into(), json!(part.agent_name));
            }
            json!({
                "name": "send-message",
                "params": Value::Object(params),
            })
        })
        .collect();
    let mut trigger = serde_json::Map::new();
    if !save.id.is_empty() {
        trigger.insert("_id".into(), json!(save.id));
    }
    trigger.insert("name".into(), json!(save.name));
    trigger.insert("description".into(), json!(save.description));
    trigger.insert("enabled".into(), json!(save.enabled));
    trigger.insert("runOnce".into(), json!(save.run_once));
    trigger.insert("conditions".into(), Value::Array(conditions));
    trigger.insert("actions".into(), Value::Array(actions));
    json!([Value::Object(trigger)])
}

/// One manager or agent row. `managers()` and `agents()` sort by `name`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LivechatPerson {
    pub id: String,
    pub name: String,
    pub username: String,
    pub email: String,
    pub status: String,
}

pub fn livechat_people(docs: &[Value]) -> Vec<LivechatPerson> {
    let mut rows: Vec<LivechatPerson> = docs
        .iter()
        .filter_map(|doc| {
            let id = text(doc, "_id");
            if id.is_empty() {
                return None;
            }
            Some(LivechatPerson {
                id,
                name: text(doc, "name"),
                username: text(doc, "username"),
                email: first_email(doc),
                status: text(doc, "status"),
            })
        })
        .collect();
    rows.sort_by(|left, right| {
        left.name
            .cmp(&right.name)
            .then(left.username.cmp(&right.username))
            .then(left.id.cmp(&right.id))
    });
    rows
}

fn first_email(doc: &Value) -> String {
    doc.get("emails")
        .and_then(Value::as_array)
        .filter(|list| !list.is_empty())
        .and_then(|list| list.first())
        .map(|entry| text(entry, "address"))
        .unwrap_or_default()
}

/// Usernames already in the role. The autocomplete rule lists them as exceptions.
pub fn role_exceptions(docs: &[Value]) -> Vec<String> {
    livechat_people(docs)
        .into_iter()
        .map(|person| person.username)
        .filter(|username| !username.is_empty())
        .collect()
}

/// `userSearch` rows. The publication sorts by username and keeps 10.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserSuggest {
    pub username: String,
    pub name: String,
    pub status: String,
}

pub fn user_suggests(docs: &[Value]) -> Vec<UserSuggest> {
    let mut rows: Vec<UserSuggest> = docs
        .iter()
        .filter_map(|doc| {
            let username = text(doc, "username");
            if username.is_empty() {
                return None;
            }
            Some(UserSuggest {
                username,
                name: text(doc, "name"),
                status: text(doc, "status"),
            })
        })
        .collect();
    rows.sort_by(|left, right| {
        left.username
            .cmp(&right.username)
            .then(left.name.cmp(&right.name))
    });
    rows.truncate(10);
    rows
}

/// Empty after trim is `Please_fill_a_username`. The call still sends `.value`.
pub fn username_error(username: &str) -> Option<&'static str> {
    if username.trim().is_empty() {
        Some("Please_fill_a_username")
    } else {
        None
    }
}

pub fn add_manager_params(username: &str) -> Value {
    json!([username])
}

pub fn add_agent_params(username: &str) -> Value {
    json!([username])
}

pub fn remove_manager_params(username: &str) -> Value {
    json!([username])
}

pub fn remove_agent_params(username: &str) -> Value {
    json!([username])
}

pub fn managers_params() -> Value {
    json!([])
}

/// `livechat:appearance` publishes these setting ids, in the order
/// `saveAppearance` checks and the form submits.
pub const APPEARANCE_IDS: [&str; 15] = [
    "Livechat_title",
    "Livechat_title_color",
    "Livechat_show_agent_email",
    "Livechat_display_offline_form",
    "Livechat_offline_form_unavailable",
    "Livechat_offline_message",
    "Livechat_offline_success_message",
    "Livechat_offline_title",
    "Livechat_offline_title_color",
    "Livechat_offline_email",
    "Livechat_conversation_finished_message",
    "Livechat_registration_form",
    "Livechat_name_field_registration_form",
    "Livechat_email_field_registration_form",
    "Livechat_registration_form_message",
];

const APPEARANCE_TRIMMED: [&str; 7] = [
    "Livechat_title",
    "Livechat_offline_form_unavailable",
    "Livechat_offline_message",
    "Livechat_offline_success_message",
    "Livechat_offline_title",
    "Livechat_conversation_finished_message",
    "Livechat_registration_form_message",
];

/// One appearance form. A missing boolean stays `None` (`setting && setting.value`
/// is null, and save sends that null until the control is touched). Strings
/// use `""` when the setting is missing: `s.trim` of null is `""`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AppearanceValues {
    pub title: String,
    pub color: String,
    pub show_agent_email: Option<bool>,
    pub display_offline_form: Option<bool>,
    pub offline_unavailable: String,
    pub offline_message: String,
    pub offline_success: String,
    pub offline_title: String,
    pub offline_color: String,
    pub email: String,
    pub finished: String,
    pub registration: Option<bool>,
    pub name_field: Option<bool>,
    pub email_field: Option<bool>,
    pub registration_message: String,
}

pub fn appearance_subscription_params() -> Value {
    json!([])
}

pub fn office_subscription_params() -> Value {
    json!([])
}

/// `""` leaves both the True radio unchecked in the helper sense and the False
/// radio checked (`!value`). `"true"` and `"false"` are the touched values.
pub fn bool_seed(value: Option<bool>) -> &'static str {
    match value {
        Some(true) => "true",
        Some(false) => "false",
        None => "",
    }
}

pub fn seed_bool(seed: &str) -> Option<bool> {
    match seed {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

fn setting_doc<'a>(docs: &'a [Value], id: &str) -> Option<&'a Value> {
    docs.iter()
        .find(|doc| text(doc, "_id") == id)
}

fn setting_string(docs: &[Value], id: &str) -> String {
    setting_doc(docs, id)
        .and_then(|doc| doc.get("value"))
        .and_then(|value| value.as_str())
        .unwrap_or("")
        .to_string()
}

fn setting_bool(docs: &[Value], id: &str) -> Option<bool> {
    let value = setting_doc(docs, id)?.get("value")?;
    match value {
        Value::Bool(flag) => Some(*flag),
        Value::Null => None,
        other => Some(truthy(Some(other))),
    }
}

pub fn appearance_from_docs(docs: &[Value]) -> AppearanceValues {
    AppearanceValues {
        title: setting_string(docs, "Livechat_title"),
        color: setting_string(docs, "Livechat_title_color"),
        show_agent_email: setting_bool(docs, "Livechat_show_agent_email"),
        display_offline_form: setting_bool(docs, "Livechat_display_offline_form"),
        offline_unavailable: setting_string(docs, "Livechat_offline_form_unavailable"),
        offline_message: setting_string(docs, "Livechat_offline_message"),
        offline_success: setting_string(docs, "Livechat_offline_success_message"),
        offline_title: setting_string(docs, "Livechat_offline_title"),
        offline_color: setting_string(docs, "Livechat_offline_title_color"),
        email: setting_string(docs, "Livechat_offline_email"),
        finished: setting_string(docs, "Livechat_conversation_finished_message"),
        registration: setting_bool(docs, "Livechat_registration_form"),
        name_field: setting_bool(docs, "Livechat_name_field_registration_form"),
        email_field: setting_bool(docs, "Livechat_email_field_registration_form"),
        registration_message: setting_string(docs, "Livechat_registration_form_message"),
    }
}

/// `s.trim` (`String.prototype.trim`). Null becomes `""` before this is called.
fn js_trim(value: &str) -> String {
    value.trim().to_string()
}

fn appearance_wire(values: &AppearanceValues, id: &str) -> Value {
    let text = match id {
        "Livechat_title" => values.title.as_str(),
        "Livechat_title_color" => values.color.as_str(),
        "Livechat_offline_form_unavailable" => values.offline_unavailable.as_str(),
        "Livechat_offline_message" => values.offline_message.as_str(),
        "Livechat_offline_success_message" => values.offline_success.as_str(),
        "Livechat_offline_title" => values.offline_title.as_str(),
        "Livechat_offline_title_color" => values.offline_color.as_str(),
        "Livechat_offline_email" => values.email.as_str(),
        "Livechat_conversation_finished_message" => values.finished.as_str(),
        "Livechat_registration_form_message" => values.registration_message.as_str(),
        _ => "",
    };
    let flag = match id {
        "Livechat_show_agent_email" => Some(values.show_agent_email),
        "Livechat_display_offline_form" => Some(values.display_offline_form),
        "Livechat_registration_form" => Some(values.registration),
        "Livechat_name_field_registration_form" => Some(values.name_field),
        "Livechat_email_field_registration_form" => Some(values.email_field),
        _ => None,
    };
    let value = if let Some(flag) = flag {
        match flag {
            Some(bit) => Value::Bool(bit),
            None => Value::Null,
        }
    } else if APPEARANCE_TRIMMED.contains(&id) {
        Value::String(js_trim(text))
    } else {
        Value::String(text.to_string())
    };
    json!({ "_id": id, "value": value })
}

/// Values after `s.trim` on the fields the submit handler trims. This is what
/// the publication writes back into the inputs.
pub fn appearance_committed(values: &AppearanceValues) -> AppearanceValues {
    AppearanceValues {
        title: js_trim(&values.title),
        color: values.color.clone(),
        show_agent_email: values.show_agent_email,
        display_offline_form: values.display_offline_form,
        offline_unavailable: js_trim(&values.offline_unavailable),
        offline_message: js_trim(&values.offline_message),
        offline_success: js_trim(&values.offline_success),
        offline_title: js_trim(&values.offline_title),
        offline_color: values.offline_color.clone(),
        email: values.email.clone(),
        finished: js_trim(&values.finished),
        registration: values.registration,
        name_field: values.name_field,
        email_field: values.email_field,
        registration_message: js_trim(&values.registration_message),
    }
}

/// `livechat:saveAppearance` argument. Trimmed fields use `s.trim`. Colors and
/// the offline email are not trimmed. An untouched missing boolean is null.
pub fn appearance_params(values: &AppearanceValues) -> Value {
    let settings: Vec<Value> = APPEARANCE_IDS
        .iter()
        .map(|id| appearance_wire(values, id))
        .collect();
    json!([settings])
}

/// Reset copies the saved publication back, except `offlineEmail`. The 0.74.3
/// handler never reads `Livechat_offline_email` in the reset click.
pub fn appearance_after_reset(saved: &AppearanceValues, email: &str) -> AppearanceValues {
    let mut next = saved.clone();
    next.email = email.to_string();
    next
}

/// The form posts one string. Backslash and newline are escaped the way the
/// Slint `replace-all` chain does (`\` first, then newline), then fields are
/// joined with a raw newline. Field 0 is `save` or `reset`.
pub fn parse_appearance_message(payload: &str) -> Option<(&'static str, AppearanceValues)> {
    let fields = unescape_fields(payload);
    if fields.len() < 16 {
        return None;
    }
    let action = match fields[0].as_str() {
        "save" => "save",
        "reset" => "reset",
        _ => return None,
    };
    Some((
        action,
        AppearanceValues {
            title: fields[1].clone(),
            color: fields[2].clone(),
            show_agent_email: seed_bool(&fields[3]),
            display_offline_form: seed_bool(&fields[4]),
            offline_unavailable: fields[5].clone(),
            offline_message: fields[6].clone(),
            offline_success: fields[7].clone(),
            offline_title: fields[8].clone(),
            offline_color: fields[9].clone(),
            email: fields[10].clone(),
            finished: fields[11].clone(),
            registration: seed_bool(&fields[12]),
            name_field: seed_bool(&fields[13]),
            email_field: seed_bool(&fields[14]),
            registration_message: fields[15].clone(),
        },
    ))
}

fn unescape_fields(payload: &str) -> Vec<String> {
    let mut fields = Vec::new();
    let mut current = String::new();
    let mut chars = payload.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('n') => current.push('\n'),
                Some('\\') => current.push('\\'),
                Some(other) => {
                    current.push('\\');
                    current.push(other);
                }
                None => current.push('\\'),
            }
        } else if ch == '\n' {
            fields.push(std::mem::take(&mut current));
        } else {
            current.push(ch);
        }
    }
    fields.push(current);
    fields
}

/// `#RGB` or `#RRGGBB`. Anything else is not a swatch color.
pub fn css_color(text: &str) -> Option<(u8, u8, u8)> {
    let hex = text.trim().strip_prefix('#')?;
    let expanded = match hex.len() {
        3 => {
            let chars: Vec<char> = hex.chars().collect();
            if !chars.iter().all(|ch| ch.is_ascii_hexdigit()) {
                return None;
            }
            format!("{0}{0}{1}{1}{2}{2}", chars[0], chars[1], chars[2])
        }
        6 if hex.chars().all(|ch| ch.is_ascii_hexdigit()) => hex.to_string(),
        _ => return None,
    };
    let red = u8::from_str_radix(&expanded[0..2], 16).ok()?;
    let green = u8::from_str_radix(&expanded[2..4], 16).ok()?;
    let blue = u8::from_str_radix(&expanded[4..6], 16).ok()?;
    Some((red, green, blue))
}

/// `s.rtrim(siteUrl, '/')`. A missing setting is `""`.
pub fn rtrim_slashes(value: &str) -> String {
    value.trim_end_matches('/').to_string()
}

/// `livechatInstallation` `script` helper. The cache buster is the literal
/// in the 0.74.3 template.
pub fn install_script(site_url: &str) -> String {
    let site = rtrim_slashes(site_url);
    format!(
        "<!-- Start of Rocket.Chat Livechat Script -->\n<script type=\"text/javascript\">\n(function(w, d, s, u) {{\n\tw.RocketChat = function(c) {{ w.RocketChat._.push(c) }}; w.RocketChat._ = []; w.RocketChat.url = u;\n\tvar h = d.getElementsByTagName(s)[0], j = d.createElement(s);\n\tj.async = true; j.src = '{site}/packages/rocketchat_livechat/assets/rocketchat-livechat.min.js?_=201702160944';\n\th.parentNode.insertBefore(j, h);\n}})(window, document, 'script', '{site}/livechat');\n</script>\n<!-- End of Rocket.Chat Livechat Script -->"
    )
}

/// The install paragraph is `{{{_ key}}}`: entities decode and `<strong>` is
/// the emphasized `</body>`. Returns the text before, inside, and after it.
pub fn install_notice(html: &str) -> (String, String, String) {
    let decoded = decode_entities(html);
    let Some((before, rest)) = decoded.split_once("<strong>") else {
        return (decoded, String::new(), String::new());
    };
    let Some((bold, after)) = rest.split_once("</strong>") else {
        return (decoded, String::new(), String::new());
    };
    (before.to_string(), bold.to_string(), after.to_string())
}

fn decode_entities(html: &str) -> String {
    html.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
}

/// Weekday order of the `dayVars` object. Save walks that object, not the
/// table, so Monday is the first `livechat:saveOfficeHours` call.
pub const OFFICE_SAVE_ORDER: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];

/// One office-hours row after UTC clocks are shown in local time.
/// `present` is false when the publication has no document for that day.
/// Those days stay off the table and still save the `onCreated` defaults.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OfficeDay {
    pub day: String,
    pub code: i64,
    pub open: bool,
    pub start: String,
    pub finish: String,
    pub present: bool,
}

fn default_office(day: &str) -> (i64, bool, &'static str, &'static str) {
    match day {
        "Monday" => (1, true, "08:00", "20:00"),
        "Tuesday" => (2, true, "00:00", "00:00"),
        "Wednesday" => (3, true, "00:00", "00:00"),
        "Thursday" => (4, true, "00:00", "00:00"),
        "Friday" => (5, true, "00:00", "00:00"),
        "Saturday" => (6, false, "00:00", "00:00"),
        "Sunday" => (0, false, "00:00", "00:00"),
        _ => (i64::MAX, false, "00:00", "00:00"),
    }
}

/// `moment.utc(start, 'HH:mm').local()` using `offset_minutes` east of UTC.
/// A value that is not a clock is returned unchanged.
pub fn shift_clock(hhmm: &str, add_minutes: i32) -> Option<String> {
    let minutes = parse_hhmm(hhmm)?;
    let shifted = (minutes + add_minutes).rem_euclid(24 * 60);
    Some(format!("{:02}:{:02}", shifted / 60, shifted % 60))
}

pub fn utc_to_local(hhmm: &str, offset_minutes: i32) -> String {
    shift_clock(hhmm, offset_minutes).unwrap_or_else(|| hhmm.to_string())
}

pub fn local_to_utc(hhmm: &str, offset_minutes: i32) -> String {
    shift_clock(hhmm, -offset_minutes).unwrap_or_else(|| hhmm.to_string())
}

fn parse_hhmm(text: &str) -> Option<i32> {
    let (hour_text, minute_text) = text.split_once(':')?;
    if hour_text.is_empty()
        || hour_text.len() > 2
        || minute_text.len() != 2
        || !hour_text.chars().all(|ch| ch.is_ascii_digit())
        || !minute_text.chars().all(|ch| ch.is_ascii_digit())
    {
        return None;
    }
    let hour: i32 = hour_text.parse().ok()?;
    let minute: i32 = minute_text.parse().ok()?;
    if (0..24).contains(&hour) && (0..60).contains(&minute) {
        Some(hour * 60 + minute)
    } else {
        None
    }
}

fn clock_shaped(text: &str) -> bool {
    let Some((hour_text, minute_text)) = text.split_once(':') else {
        return false;
    };
    !hour_text.is_empty()
        && hour_text.len() <= 2
        && minute_text.len() == 2
        && hour_text.chars().all(|ch| ch.is_ascii_digit())
        && minute_text.chars().all(|ch| ch.is_ascii_digit())
}

/// `1` stores the clock, `0` is still being typed, `-1` crosses the other end
/// or is a finished clock that is not a time (`24:00`). `isSameOrBefore` /
/// `isSameOrAfter` include equality.
pub fn judge_clock(start: &str, finish: &str, field: &str, value: &str) -> i32 {
    if !clock_shaped(value) {
        return 0;
    }
    let Some(minutes) = parse_hhmm(value) else {
        return -1;
    };
    let other = if field == "start" { finish } else { start };
    let Some(other_minutes) = parse_hhmm(other) else {
        return 1;
    };
    let ok = if field == "start" {
        minutes <= other_minutes
    } else if field == "finish" {
        minutes >= other_minutes
    } else {
        return 0;
    };
    if ok {
        1
    } else {
        -1
    }
}

fn doc_code(doc: &Value) -> i64 {
    match doc.get("code") {
        Some(Value::Number(number)) => number
            .as_i64()
            .or_else(|| number.as_f64().map(|value| value as i64))
            .unwrap_or(i64::MAX),
        _ => i64::MAX,
    }
}

/// Defaults from `onCreated`, then each publication row overwrites that day.
/// Stored `HH:mm` values are UTC and become local with `offset_minutes`.
pub fn office_from_docs(docs: &[Value], offset_minutes: i32) -> Vec<OfficeDay> {
    let mut days: Vec<OfficeDay> = OFFICE_SAVE_ORDER
        .iter()
        .map(|day| {
            let (code, open, start, finish) = default_office(day);
            OfficeDay {
                day: (*day).to_string(),
                code,
                open,
                start: start.to_string(),
                finish: finish.to_string(),
                present: false,
            }
        })
        .collect();
    let mut rows: Vec<&Value> = docs
        .iter()
        .filter(|doc| !text(doc, "day").is_empty())
        .collect();
    rows.sort_by_key(|doc| doc_code(doc));
    for doc in rows {
        let name = text(doc, "day");
        let Some(day) = days.iter_mut().find(|day| day.day == name) else {
            continue;
        };
        day.present = true;
        day.code = doc_code(doc);
        day.open = truthy(doc.get("open"));
        let start = text(doc, "start");
        let finish = text(doc, "finish");
        if !start.is_empty() {
            day.start = utc_to_local(&start, offset_minutes);
        }
        if !finish.is_empty() {
            day.finish = utc_to_local(&finish, offset_minutes);
        }
    }
    days
}

/// Table order is `sort: { code: 1 }`. Days with no document are not drawn.
pub fn office_rows(days: &[OfficeDay]) -> Vec<OfficeDay> {
    let mut rows: Vec<OfficeDay> = days.iter().filter(|day| day.present).cloned().collect();
    rows.sort_by(|left, right| left.code.cmp(&right.code).then(left.day.cmp(&right.day)));
    rows
}

pub fn save_office_hours_params(day: &str, start_utc: &str, finish_utc: &str, open: bool) -> Value {
    json!([day, start_utc, finish_utc, open])
}

/// `RocketChat.settings.set` is `Meteor.call('saveSetting', id, value)`.
/// The callback is not the `editor` argument.
pub fn save_setting_params(id: &str, value: Value) -> Value {
    json!([id, value])
}

pub fn office_enabled_value(seed: &str) -> Value {
    match seed_bool(seed) {
        Some(flag) => Value::Bool(flag),
        None => Value::Null,
    }
}

/// `settings.public` row `value`, including a boolean.
pub fn public_setting_value(body: &Value, id: &str) -> Option<Value> {
    body.get("settings")?
        .as_array()?
        .iter()
        .find(|row| row.get("_id").and_then(|value| value.as_str()) == Some(id))?
        .get("value")
        .cloned()
}

pub fn office_enabled_seed(value: Option<&Value>) -> &'static str {
    match value {
        Some(Value::Bool(true)) => "true",
        Some(Value::Bool(false)) => "false",
        Some(Value::Null) | None => "",
        Some(other) => {
            if truthy(Some(other)) {
                "true"
            } else {
                "false"
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        agent_label, apply_agent_status, can_see_buttons, change_status_params,
        close_comment_error, close_room_params, current_chats, custom_rows, edit_seed,
        enabled_departments, forward_agents, guest_pool, has_subscription, header_icon,
        manager_visible, moment_ms, navigation_pages, next_agent_status, next_chat_limit,
        options_menu, parse_user_agent, past_chats, past_title, queue_departments,
        queue_link_visible, queue_page_allowed, remove_room_params, return_inquiry_params,
        room_facebook, room_sms, room_tags, room_title, room_topic, room_visitor_id, rooms_params,
        rows, save_info_params, section_visible, sends_messages, show_options, sidebar_label,
        status_after_failure, status_key, status_of, toggle_hint_key, toggle_icon, transfer_params,
        visitor_face, visitor_history_params, visitor_status, AgentGate, RoomFilter, CHANGE_STATUS,
        QUEUE_ROW,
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
            manager: false,
            routing: String::new(),
            show_queue_link: false,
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
            manager: true,
            routing: "Least_Amount".into(),
            show_queue_link: true,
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
        assert_eq!(shown, ["Livechat", "zed", "Ada", "bob", "Favorites", "Ada"]);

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
                "visitor-info",
                "uploaded-files-list",
                "starred-messages",
                "external-search",
                "visitor-history",
                "push-notifications"
            ]
        );
        assert!(actions[..4].iter().all(|action| !action.in_more));
        assert!(actions[4].in_more);
        assert!(actions[5].in_more);
        assert_eq!(actions[3].title, "Knowledge_Base");
        assert_eq!(actions[3].icon, "lightbulb");
        assert_eq!(actions[4].title, "Past_Chats");
        assert_eq!(actions[4].icon, "chat");
        assert!(!ids.contains(&"members-list"));
        assert!(!ids.contains(&"mentions"));
    }

    #[test]
    fn options_menu_puts_livechat_before_administration() {
        assert!(!manager_visible(false, true));
        assert!(!manager_visible(true, false));
        assert!(manager_visible(true, true));
        assert!(!show_options(false, false));
        assert!(show_options(false, true));
        assert_eq!(
            options_menu(true, true)
                .into_iter()
                .map(|item| item.id)
                .collect::<Vec<_>>(),
            ["livechat", "administration"]
        );
        assert_eq!(options_menu(false, true)[0].icon, "livechat");
        assert!(options_menu(false, false).is_empty());
    }

    #[test]
    fn current_chats_filter_sort_and_the_trash_icon() {
        let filter = RoomFilter {
            name: "ada".into(),
            agent: String::new(),
            status: "opened".into(),
            from: Some(1_514_764_800_000),
            to: None,
        };
        assert_eq!(
            rooms_params(&filter, 0, 20),
            json!([
                {
                    "name": "ada",
                    "agent": "",
                    "status": "opened",
                    "from": {"$date": 1_514_764_800_000_i64}
                },
                0,
                20
            ])
        );
        assert_eq!(next_chat_limit(20), 40);

        let docs = vec![
            json!({"_id": "a", "t": "l", "fname": "Ada", "ts": {"$date": 2000}, "lm": {"$date": 3000}, "open": true, "servedBy": {"username": "agent"}}),
            json!({"_id": "b", "t": "l", "fname": "Bea", "open": false, "servedBy": {"username": "bea"}}),
            json!({"_id": "c", "t": "c", "fname": "general", "ts": {"$date": 9000}}),
            json!({"_id": "d", "t": "l", "fname": "Dee", "ts": {"$date": 1000}, "open": false}),
        ];
        let rows = current_chats(&docs, true);
        assert_eq!(
            rows.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(),
            ["a", "d", "b"]
        );
        assert!(rows[0].open);
        assert!(!rows[0].remove);
        assert_eq!(rows[0].agent, "agent");
        assert_eq!(status_key(true), "Opened");
        assert!(!rows[1].open);
        assert!(rows[1].remove);
        assert_eq!(status_key(false), "Closed");
        assert!(!current_chats(&docs, false)[1].remove);
        assert!(!sends_messages(Some(&json!(false))));
        assert!(sends_messages(Some(&json!(true))));
        assert!(!sends_messages(None));
        assert_eq!(moment_ms(None, 42), 42);
        assert_eq!(moment_ms(Some(&json!({"$date": 7})), 42), 7);
    }

    #[test]
    fn close_forward_and_save_match_the_visitor_buttons() {
        assert_eq!(
            close_comment_error(""),
            Some("Please_add_a_comment_to_close_the_room")
        );
        assert_eq!(
            close_comment_error("   "),
            Some("Please_add_a_comment_to_close_the_room")
        );
        assert_eq!(close_comment_error(" done "), None);
        assert_eq!(
            close_room_params("room", " done "),
            json!(["room", " done "])
        );
        assert_eq!(
            transfer_params("room", "agent", "dept"),
            json!([{"roomId": "room", "userId": "agent"}])
        );
        assert_eq!(
            transfer_params("room", "", "dept"),
            json!([{"roomId": "room", "departmentId": "dept"}])
        );
        assert_eq!(transfer_params("room", "", ""), json!([{"roomId": "room"}]));
        assert_eq!(remove_room_params("room"), json!(["room"]));
        assert_eq!(return_inquiry_params("room"), json!(["room"]));
        assert!(can_see_buttons(true, false));
        assert!(can_see_buttons(false, true));
        assert!(!can_see_buttons(false, false));
        assert!(guest_pool("Guest_Pool"));
        assert!(!guest_pool("Auto_Selection"));
        assert!(has_subscription(&json!({"_id": "sub"})));
        assert!(!has_subscription(&json!({"rid": "room", "name": "Ada"})));

        let visitor = json!({
            "_id": "v1",
            "name": "Ada",
            "username": "guest-1",
            "visitorEmails": [{"address": "ada@example.test", "verified": true}],
            "phone": [{"phoneNumber": "+1555"}],
        });
        let room = json!({"_id": "r1", "topic": "billing", "tags": ["vip", "new"]});
        let seed = edit_seed(&visitor, &room);
        assert_eq!(seed.email, "ada@example.test");
        assert_eq!(seed.phone, "+1555");
        assert_eq!(seed.tags, "vip,new");
        assert_eq!(
            save_info_params("v1", "r1", &seed)[1]["tags"],
            json!("vip,new")
        );
    }

    #[test]
    fn forward_lists_and_custom_fields_follow_the_helpers() {
        let agents = vec![
            json!({"_id": "me", "name": "Me", "username": "me", "status": "online", "statusLivechat": "available"}),
            json!({"_id": "off", "name": "Off", "username": "off", "status": "offline", "statusLivechat": "available"}),
            json!({"_id": "busy", "name": "Bea", "username": "bea", "status": "busy", "statusLivechat": "available"}),
            json!({"_id": "away", "name": "Ada", "username": "ada", "status": "away", "statusLivechat": "not-available"}),
            json!({"_id": "zed", "name": "Ada", "username": "zed", "status": "online", "statusLivechat": "available"}),
        ];
        let listed = forward_agents(&agents, "me");
        let ids: Vec<&str> = listed
            .iter()
            .map(|agent| agent["_id"].as_str().unwrap())
            .collect();
        assert_eq!(ids, ["zed", "busy"]);
        assert_eq!(agent_label(&listed[1]), "Bea");

        let departments = vec![
            json!({"_id": "d1", "name": "Sales", "enabled": true}),
            json!({"_id": "d2", "name": "Old", "enabled": false}),
            json!({"_id": "d3", "name": "Unset"}),
        ];
        assert_eq!(enabled_departments(&departments).len(), 1);

        let visitor = json!({"livechatData": {"a": "one", "b": "two"}});
        let room = json!({"livechatData": {"b": "room", "c": "three"}});
        let fields = vec![
            json!({"_id": "a", "label": "A", "visibility": "visible"}),
            json!({"_id": "b", "label": "B", "visibility": "hidden"}),
            json!({"_id": "c", "label": "C"}),
        ];
        let rows = custom_rows(&visitor, &room, &fields).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].label, "A");
        assert_eq!(rows[0].value, "one");
        assert_eq!(rows[1].label, "C");
        assert_eq!(rows[1].value, "three");
        assert!(custom_rows(&json!({}), &json!({}), &fields).is_none());
        let hidden =
            custom_rows(&json!({"livechatData": {"b": "x"}}), &json!({}), &fields).unwrap();
        assert!(hidden.is_empty());
    }

    #[test]
    fn visitor_card_reads_the_agent_and_the_room() {
        let chrome = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/70.0.3538.77 Safari/537.36";
        let parsed = parse_user_agent(chrome);
        assert_eq!(parsed.os, "Windows 10");
        assert_eq!(parsed.os_icon, "windows");
        assert_eq!(parsed.browser, "Chrome 70.0.3538.77");
        assert_eq!(parsed.browser_icon, "chrome");

        let safari = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_14_6) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/13.0.3 Safari/605.1.15";
        let parsed = parse_user_agent(safari);
        assert_eq!(parsed.os, "Mac OS 10.14.6");
        assert_eq!(parsed.os_icon, "apple");
        assert_eq!(parsed.browser, "Safari 13.0.3");

        let phone = "Mozilla/5.0 (iPhone; CPU iPhone OS 12_1 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/12.0 Mobile/15E148 Safari/604.1";
        let parsed = parse_user_agent(phone);
        assert_eq!(parsed.os, "iOS 12.1");
        assert_eq!(parsed.os_icon, "apple");
        assert_eq!(parsed.browser, "Mobile Safari 12.0");
        assert_eq!(parsed.browser_icon, "mobile safari");

        let visitor = json!({
            "name": "Ada",
            "username": "guest-1",
            "userAgent": chrome,
            "utc": 9,
            "ip": "203.0.113.4",
            "visitorEmails": [{"address": "ada@example.test", "verified": true}, {"address": "other@example.test"}],
            "phone": [{"phoneNumber": "+1555"}],
            "lastLogin": {"$date": 1_700_000_000_000_i64},
            "createdAt": {"$date": 1_600_000_000_000_i64},
        });
        let room = json!({
            "topic": "billing",
            "tags": ["vip", "new"],
            "v": {"status": "online"},
            "facebook": {"page": {"name": "Shop"}},
            "sms": true,
        });
        let face = visitor_face(&visitor, &room);
        assert_eq!(face.name, "Ada");
        assert_eq!(face.username, "guest-1");
        assert_eq!(face.status, "online");
        assert_eq!(face.utc, "9");
        assert_eq!(face.os_icon, "windows");
        assert!(face.show_login);
        assert_eq!(face.emails.len(), 2);
        assert!(face.emails[0].verified);
        assert_eq!(face.phones, ["+1555"]);
        assert_eq!(face.ip, "203.0.113.4");
        assert_eq!(room_facebook(&room), "Shop");
        assert!(room_sms(&room));
        assert_eq!(room_tags(&room), "vip, new");
        assert_eq!(room_topic(&room), "billing");

        let bare = visitor_face(&json!({"username": "guest-2"}), &json!({}));
        assert!(bare.status.is_empty());
        assert!(bare.os.is_empty());
        assert!(!bare.show_login);

        let pages = navigation_pages(
            &[
                json!({"rid": "r1", "ts": {"$date": 1}, "navigation": {"page": {"title": "", "location": {"href": "https://example.test/a"}}}}),
                json!({"rid": "r1", "ts": {"$date": 5}, "navigation": {"page": {"title": "Pricing", "location": {"href": "https://example.test/b"}}}}),
                json!({"rid": "other", "ts": {"$date": 9}, "navigation": {"page": {"title": "Nope"}}}),
            ],
            "r1",
        );
        assert_eq!(pages[0].title, "Pricing");
        assert_eq!(pages[1].title, "");
        assert_eq!(pages[1].href, "https://example.test/a");
    }

    #[test]
    fn queue_link_and_past_chats_follow_the_templates() {
        assert!(!queue_link_visible("Guest_Pool", true, "available", true));
        assert!(!queue_link_visible("External", true, "available", true));
        assert!(queue_link_visible(
            "Least_Amount",
            true,
            "not-available",
            false
        ));
        assert!(!queue_link_visible(
            "Least_Amount",
            false,
            "not-available",
            true
        ));
        assert!(queue_link_visible("Least_Amount", false, "available", true));
        assert!(!queue_link_visible(
            "Least_Amount",
            false,
            "available",
            false
        ));
        assert!(queue_page_allowed(true, "not-available", false));
        assert!(!queue_page_allowed(false, "not-available", true));

        let mut shown = gate("available");
        shown.manager = true;
        shown.routing = "Least_Amount".into();
        let rooms = vec![room("l1", "l", "visitor"), room("c1", "c", "general")];
        let entries = rows(&rooms, "", &SidebarOptions::default(), &shown);
        assert_eq!(
            labels(&entries),
            ["Livechat", "Queue", "visitor", "Channels", "general"]
        );
        assert_eq!(entries[1].kind, "queue");
        assert_eq!(entries[1].id, QUEUE_ROW);
        assert!(entries[1].unread == 0);

        let hidden = rows(&rooms, "", &SidebarOptions::default(), &gate("available"));
        assert!(!labels(&hidden).contains(&"Queue"));

        let departments = vec![
            json!({"_id": "d2", "name": "billing", "enabled": true}),
            json!({"_id": "d1", "name": "Sales", "enabled": true}),
            json!({"_id": "d3", "name": "off", "enabled": false}),
            json!({"_id": "d4", "name": "text", "enabled": "true"}),
        ];
        let queue_users = vec![
            json!({"_id": "q1", "departmentId": "d2", "agentId": "a1", "username": "bea", "count": 2, "order": 1}),
            json!({"_id": "q2", "departmentId": "d2", "agentId": "a2", "username": "ada", "count": 1, "order": 2}),
            json!({"_id": "q3", "departmentId": "d2", "agentId": "a3", "username": "cam", "count": 1, "order": 1}),
            json!({"_id": "q4", "departmentId": "d2", "agentId": "a4", "username": "dee", "count": 0, "order": 1}),
            json!({"_id": "q5", "departmentId": "d1", "agentId": "a9", "username": "zoe", "count": 4, "order": 1}),
        ];
        let meteor = vec![
            json!({"_id": "a1", "status": "online"}),
            json!({"_id": "a2", "status": "away"}),
            json!({"_id": "a3", "status": "offline"}),
            json!({"_id": "a4"}),
        ];
        let agents = vec![
            json!({"_id": "a1", "statusLivechat": "available"}),
            json!({"_id": "a2", "statusLivechat": "not-available"}),
            json!({"_id": "a3", "statusLivechat": "available"}),
            json!({"_id": "a4", "statusLivechat": "available"}),
        ];
        let tables = queue_departments(&departments, &queue_users, &meteor, &agents, &[]);
        assert_eq!(
            tables
                .iter()
                .map(|row| row.name.as_str())
                .collect::<Vec<_>>(),
            ["Sales", "billing"]
        );
        assert!(tables[0].agents.is_empty());
        let names: Vec<&str> = tables[1]
            .agents
            .iter()
            .map(|agent| agent.username.as_str())
            .collect();
        // cam is offline. ada is away but not available. dee has no status,
        // which still matches `$ne: 'offline'`, and is available. bea is both.
        assert_eq!(names, ["dee", "bea"]);
        assert_eq!(tables[1].agents[1].count, "2");
        assert_eq!(tables[1].agents[1].order, "1");

        let open = queue_departments(&departments, &queue_users, &meteor, &agents, &["d2".into()]);
        let names: Vec<&str> = open[1]
            .agents
            .iter()
            .map(|agent| agent.username.as_str())
            .collect();
        assert_eq!(names, ["dee", "cam", "ada", "bea"]);
        assert!(open[1].show_offline);

        let docs = vec![
            json!({"_id": "now", "ts": {"$date": 30}, "label": "billing", "v": {"_id": "vis"}}),
            json!({"_id": "old", "ts": {"$date": 10}, "v": {"_id": "vis"}}),
            json!({"_id": "other", "ts": {"$date": 99}, "v": {"_id": "nope"}}),
            json!({"_id": "blank", "v": {"_id": "vis"}}),
        ];
        let chats = past_chats(&docs, "now", "vis");
        assert_eq!(
            chats
                .iter()
                .map(|chat| chat.id.as_str())
                .collect::<Vec<_>>(),
            ["old", "blank"]
        );
        assert_eq!(
            past_title("01/02/2018 1:02:03 PM", "billing"),
            "01/02/2018 1:02:03 PM - billing"
        );
        assert_eq!(
            past_title("01/02/2018 1:02:03 PM", ""),
            "01/02/2018 1:02:03 PM"
        );
        assert!(past_chats(&docs, "now", "").is_empty());
        assert_eq!(visitor_history_params("ROOM"), json!([{"rid": "ROOM"}]));
        assert_eq!(room_visitor_id(&docs[0]), "vis");
    }
}

#[cfg(test)]
mod manager_tests {
    use super::{
        add_agent_params, add_manager_params, added_agent, agent_record,
        agents_subscription_params, apply_trigger_part, available_agents, blank_department,
        blank_trigger, choice_enabled, custom_field_error, custom_field_form, custom_field_name_ok,
        custom_field_params, custom_field_rows, custom_fields_list_params,
        custom_fields_one_params, dashboard_heading, department_agents_params, department_error,
        department_form, department_params, department_rows, departments_list_params,
        departments_one_params, livechat_people, manager_link_on, manager_links, managers_params,
        queue_sender_disabled, radio_choice, remove_agent_params, remove_custom_field_params,
        remove_department_params, remove_manager_params, remove_trigger_params, role_exceptions,
        run_once_choice, selected_agents, trigger_form, trigger_params, trigger_rows,
        triggers_list_params, triggers_one_params, user_suggests, username_error, with_agent,
        without_agent, write_agent_inputs, CustomFieldSave, DepartmentSave, TriggerSave,
    };
    use crate::ddp::method_call;
    use serde_json::json;

    #[test]
    fn manager_nav_lists_the_screens_this_client_opens() {
        let ids: Vec<&str> = manager_links().iter().map(|link| link.id).collect();
        assert_eq!(
            ids,
            [
                "current",
                "analytics",
                "monitor",
                "users",
                "departments",
                "triggers",
                "fields",
                "installation",
                "appearance",
                "webhooks",
                "facebook",
                "office",
            ]
        );
        assert!(manager_link_on("analytics", false, "analytics"));
        assert!(manager_link_on("monitor", false, "monitor"));
        assert!(manager_link_on("webhooks", false, "webhooks"));
        assert!(manager_link_on("facebook", false, "facebook"));
        assert!(!manager_link_on("analytics", false, "monitor"));
        assert!(manager_link_on("installation", false, "installation"));
        assert!(manager_link_on("appearance", false, "appearance"));
        assert!(manager_link_on("office", false, "office"));
        assert!(!manager_link_on("office", false, "appearance"));
        assert!(manager_link_on("current", true, ""));
        assert!(!manager_link_on("current", true, "departments"));
        assert!(manager_link_on("users", false, "users"));
        assert!(!manager_link_on("users", false, "triggers"));
        assert!(manager_link_on("departments", false, "department"));
        assert!(manager_link_on("triggers", false, "trigger"));
        assert!(!manager_link_on("triggers", false, "fields"));
        assert!(manager_link_on("fields", false, "field"));
        assert!(!manager_link_on("fields", false, "departments"));
    }

    #[test]
    fn dashboard_heading_follows_the_template() {
        assert_eq!(dashboard_heading(true), Some("Dashboard"));
        assert_eq!(dashboard_heading(false), None);
        assert!(manager_links().iter().all(|link| link.id != "dashboard"));
    }

    #[test]
    fn department_list_and_form_follow_the_template() {
        let rows = department_rows(&[
            json!({"_id": "b", "name": "billing", "description": "Bills", "numAgents": 2, "enabled": false, "showOnRegistration": true}),
            json!({"_id": "s", "name": "Sales", "numAgents": 0, "enabled": true}),
            json!({"name": "skip"}),
        ]);
        assert_eq!(rows[0].id, "s");
        assert_eq!(rows[0].agents, "0");
        assert_eq!(rows[0].enabled, "Yes");
        assert_eq!(rows[0].registration, "No");
        assert_eq!(rows[0].description, "");
        assert_eq!(rows[1].name, "billing");
        assert_eq!(rows[1].agents, "2");
        assert_eq!(rows[1].enabled, "No");
        assert_eq!(rows[1].registration, "Yes");

        let blank = blank_department();
        assert_eq!(blank.enabled, Some(true));
        assert_eq!(blank.show_on_registration, Some(true));
        assert_eq!(radio_choice(blank.enabled), "yes");
        assert_eq!(blank.id, "");

        let loaded = department_form(&json!({
            "_id": "s",
            "name": "Sales",
            "description": "Floor",
            "enabled": false,
            "showOnRegistration": null,
        }));
        assert_eq!(loaded.enabled, Some(false));
        assert_eq!(loaded.show_on_registration, None);
        assert_eq!(radio_choice(loaded.show_on_registration), "");
        assert_eq!(department_form(&json!({"enabled": "yes"})).enabled, None);

        assert_eq!(
            department_error(None, "Sales"),
            Some("Please_select_enabled_yes_or_no")
        );
        assert_eq!(
            department_error(Some(true), "  "),
            Some("Please_fill_a_name")
        );
        assert_eq!(department_error(Some(false), "Sales"), None);
        assert_eq!(choice_enabled("yes"), Some(true));
        assert_eq!(choice_enabled(""), None);

        let ada = json!({"_id": "a1", "username": "ada", "name": "Ada"});
        let bea = json!({"_id": "b1", "username": "bea"});
        assert_eq!(
            added_agent(&ada),
            json!({"agentId": "a1", "username": "ada", "name": "Ada", "count": "", "order": ""})
        );
        let record = agent_record(&json!({
            "_id": "link",
            "agentId": "b1",
            "username": "bea",
            "count": 2,
            "order": 1,
            "departmentId": "s",
        }));
        assert_eq!(record["count"], "2");
        assert_eq!(record["order"], "1");
        assert_eq!(record["_id"], "link");

        let selected = selected_agents(&[record.clone(), added_agent(&ada)]);
        assert_eq!(
            selected
                .iter()
                .map(|agent| agent["username"].as_str().unwrap())
                .collect::<Vec<_>>(),
            ["ada", "bea"]
        );
        let open = available_agents(&[ada.clone(), bea.clone(), json!({"_id": "c"})], &selected);
        assert_eq!(open.len(), 0);
        let open = available_agents(
            &[
                json!({"_id": "c1", "username": "cam"}),
                ada.clone(),
                json!({"_id": "d1", "username": "dee"}),
            ],
            &selected,
        );
        assert_eq!(
            open.iter()
                .map(|agent| agent.username.as_str())
                .collect::<Vec<_>>(),
            ["cam", "dee"]
        );

        let added = with_agent(&selected, &json!({"_id": "c1", "username": "cam"}));
        assert_eq!(added.len(), 3);
        assert_eq!(with_agent(&added, &ada).len(), 3);
        let removed = without_agent(&added, "a1");
        assert_eq!(removed.len(), 2);
        assert!(removed.iter().all(|agent| agent["agentId"] != "a1"));
        let mut editable = removed.clone();
        write_agent_inputs(&mut editable, "c1", "4", "0");
        assert_eq!(
            editable
                .iter()
                .find(|agent| agent["agentId"] == "c1")
                .unwrap()["count"],
            "4"
        );

        let save = DepartmentSave {
            id: String::new(),
            enabled: true,
            name: "  Sales  ".into(),
            description: "  Floor ".into(),
            show_on_registration: true,
            agents: editable,
        };
        assert_eq!(
            method_call("1", "livechat:saveDepartment", department_params(&save))["params"][1]
                ["name"],
            "Sales"
        );
        assert_eq!(department_params(&save)[1]["description"], "Floor");
        assert_eq!(department_params(&save)[0], "");
        assert_eq!(department_params(&save)[1]["showOnRegistration"], true);
        let sent = &department_params(&save)[2];
        let cam = sent
            .as_array()
            .unwrap()
            .iter()
            .find(|agent| agent["agentId"] == "c1")
            .unwrap();
        assert_eq!(cam["count"], "4");
        assert_eq!(cam["order"], "0");

        let edit = DepartmentSave {
            id: "s".into(),
            enabled: false,
            name: "Sales".into(),
            description: String::new(),
            show_on_registration: false,
            agents: Vec::new(),
        };
        assert_eq!(
            method_call("2", "livechat:saveDepartment", department_params(&edit))["method"],
            "livechat:saveDepartment"
        );
        assert_eq!(department_params(&edit)[0], "s");
        assert_eq!(
            method_call(
                "3",
                "livechat:removeDepartment",
                remove_department_params("s")
            )["params"],
            json!(["s"])
        );
        assert_eq!(departments_list_params(), json!([]));
        assert_eq!(departments_one_params(""), json!([null]));
        assert_eq!(departments_one_params("s"), json!(["s"]));
        assert_eq!(department_agents_params("s"), json!(["s"]));
        assert_eq!(agents_subscription_params(), json!([]));
    }

    #[test]
    fn custom_field_list_and_form_follow_the_template() {
        let rows = custom_field_rows(&[
            json!({"_id": "topic", "label": "Topic", "scope": "room", "visibility": "hidden"}),
            json!({"_id": "city", "label": "City", "scope": "visitor", "visibility": "visible"}),
            json!({"label": "skip"}),
        ]);
        assert_eq!(rows[0].id, "city");
        assert_eq!(rows[1].scope, "room");
        assert_eq!(rows[1].visibility, "hidden");

        let blank = custom_field_form(&json!({}));
        assert_eq!(blank.scope, "visitor");
        assert_eq!(blank.visibility, "visible");
        assert!(!blank.locked);
        assert_eq!(blank.field, "");
        let loaded = custom_field_form(&json!({
            "_id": "topic",
            "label": "Topic",
            "scope": "room",
            "visibility": "hidden",
        }));
        assert!(loaded.locked);
        assert_eq!(loaded.field, "topic");
        assert_eq!(loaded.scope, "room");
        assert_eq!(
            custom_field_form(&json!({"_id": "x", "scope": "other", "visibility": "nope"})).scope,
            "visitor"
        );

        assert!(custom_field_name_ok("a-b_1"));
        assert!(custom_field_name_ok("-"));
        assert!(!custom_field_name_ok(""));
        assert!(!custom_field_name_ok("a b"));
        assert!(!custom_field_name_ok("café"));
        assert!(!custom_field_name_ok("a.b"));
        assert_eq!(
            custom_field_error("a b", "Label"),
            Some("error-invalid-custom-field-name")
        );
        assert_eq!(
            custom_field_error("city", "  "),
            Some("Please_fill_a_label")
        );
        assert_eq!(custom_field_error("city", " City "), None);

        let save = CustomFieldSave {
            id: String::new(),
            field: "city".into(),
            label: " City ".into(),
            scope: " visitor ".into(),
            visibility: " visible ".into(),
        };
        let params = custom_field_params(&save);
        assert_eq!(params[0], "");
        assert_eq!(params[1]["field"], "city");
        assert_eq!(params[1]["label"], " City ");
        assert_eq!(params[1]["scope"], "visitor");
        assert_eq!(params[1]["visibility"], "visible");
        let edit = CustomFieldSave {
            id: "topic".into(),
            field: "topic".into(),
            label: "Topic".into(),
            scope: "room".into(),
            visibility: "hidden".into(),
        };
        assert_eq!(
            method_call("1", "livechat:saveCustomField", custom_field_params(&edit))["params"][0],
            "topic"
        );
        assert_eq!(
            method_call(
                "2",
                "livechat:removeCustomField",
                remove_custom_field_params("topic")
            )["params"],
            json!(["topic"])
        );
        assert_eq!(custom_fields_list_params(), json!([]));
        assert_eq!(custom_fields_one_params(""), json!([null]));
        assert_eq!(custom_fields_one_params("topic"), json!(["topic"]));
    }

    #[test]
    fn trigger_list_and_form_follow_the_template() {
        let rows = trigger_rows(&[
            json!({"_id": "b", "name": "billing", "description": "Bills", "enabled": 1}),
            json!({"_id": "s", "name": "Welcome", "enabled": false}),
            json!({"name": "skip"}),
        ]);
        assert_eq!(rows[0].id, "s");
        assert_eq!(rows[0].enabled, "No");
        assert_eq!(rows[0].description, "");
        assert_eq!(rows[1].name, "billing");
        assert_eq!(rows[1].enabled, "Yes");

        let blank = blank_trigger();
        assert_eq!(blank.enabled, None);
        assert_eq!(blank.run_once, "no");
        assert_eq!(blank.conditions.len(), 1);
        assert_eq!(blank.conditions[0].name, "page-url");
        assert_eq!(blank.actions[0].sender, "");
        assert!(queue_sender_disabled("Guest_Pool"));
        assert!(!queue_sender_disabled("Least_Amount"));
        assert_eq!(run_once_choice(None), "no");
        assert_eq!(run_once_choice(Some(&json!(true))), "yes");
        assert_eq!(run_once_choice(Some(&json!("once"))), "");

        let loaded = trigger_form(&json!({
            "_id": "s",
            "name": "Welcome",
            "description": "Hello",
            "enabled": true,
            "runOnce": false,
            "conditions": [
                {"name": "page-url", "value": "/pricing"},
                {"name": "time-on-site", "value": 30},
                {"name": "other", "value": "x"},
            ],
            "actions": [{
                "name": "send-message",
                "params": {"sender": "custom", "name": "Ada", "msg": "Hi"},
            }],
        }));
        assert_eq!(loaded.enabled, Some(true));
        assert_eq!(loaded.run_once, "no");
        assert_eq!(loaded.conditions[0].visible_value(), "/pricing");
        assert_eq!(loaded.conditions[1].name, "time-on-site");
        assert_eq!(loaded.conditions[1].visible_value(), "30");
        assert_eq!(loaded.conditions[2].name, "page-url");
        assert_eq!(loaded.conditions[2].visible_value(), "");
        assert_eq!(loaded.actions[0].agent_name, "Ada");
        assert_eq!(trigger_form(&json!({"enabled": "yes"})).enabled, None);
        assert_eq!(trigger_form(&json!({})).conditions.len(), 1);

        let mut form = loaded;
        apply_trigger_part(&mut form, "condition", 0, "name", "time-on-site", false);
        apply_trigger_part(&mut form, "condition", 0, "time-on-site", "12", false);
        apply_trigger_part(&mut form, "action", 0, "sender", "queue", true);
        assert_eq!(form.actions[0].sender, "custom");
        apply_trigger_part(&mut form, "action", 0, "sender", "queue", false);
        apply_trigger_part(&mut form, "action", 0, "message", "Hello", false);
        assert_eq!(form.conditions[0].name, "time-on-site");
        assert_eq!(form.conditions[0].visible_value(), "12");
        assert_eq!(form.conditions[0].page_url, "/pricing");
        assert_eq!(form.actions[0].sender, "queue");
        assert_eq!(form.actions[0].message, "Hello");

        let created = TriggerSave {
            id: String::new(),
            name: "  Welcome  ".into(),
            description: "Hello".into(),
            enabled: false,
            run_once: true,
            conditions: form.conditions.clone(),
            actions: form.actions.clone(),
        };
        let params = trigger_params(&created);
        assert!(params[0].get("_id").is_none());
        assert_eq!(params[0]["name"], "  Welcome  ");
        assert_eq!(params[0]["enabled"], false);
        assert_eq!(params[0]["runOnce"], true);
        assert_eq!(params[0]["conditions"][0]["name"], "time-on-site");
        assert_eq!(params[0]["conditions"][0]["value"], "12");
        assert_eq!(params[0]["actions"][0]["name"], "send-message");
        assert_eq!(params[0]["actions"][0]["params"]["sender"], "queue");
        assert!(params[0]["actions"][0]["params"].get("name").is_none());
        assert_eq!(params[0]["actions"][0]["params"]["msg"], "Hello");

        let mut custom = form.actions[0].clone();
        custom.sender = "custom".into();
        let edited = TriggerSave {
            id: "s".into(),
            name: "Welcome".into(),
            description: String::new(),
            enabled: true,
            run_once: false,
            conditions: vec![form.conditions[0].clone()],
            actions: vec![custom],
        };
        let params = trigger_params(&edited);
        assert_eq!(params[0]["_id"], "s");
        assert_eq!(params[0]["actions"][0]["params"]["name"], "Ada");
        assert_eq!(
            method_call("1", "livechat:saveTrigger", trigger_params(&edited))["method"],
            "livechat:saveTrigger"
        );
        assert_eq!(
            method_call("2", "livechat:removeTrigger", remove_trigger_params("s"))["params"],
            json!(["s"])
        );
        assert_eq!(triggers_list_params(), json!([]));
        assert_eq!(triggers_one_params(""), json!([null]));
        assert_eq!(triggers_one_params("s"), json!(["s"]));
    }

    #[test]
    fn user_lists_add_and_remove_follow_the_template() {
        let managers = livechat_people(&[
            json!({
                "_id": "b",
                "name": "Bea",
                "username": "bea",
                "status": "away",
                "emails": [{"address": "bea@example.test"}],
            }),
            json!({
                "_id": "a",
                "name": "Ada",
                "username": "ada",
                "status": "online",
                "emails": [],
            }),
            json!({"username": "skip"}),
        ]);
        assert_eq!(managers[0].username, "ada");
        assert_eq!(managers[0].email, "");
        assert_eq!(managers[0].status, "online");
        assert_eq!(managers[1].email, "bea@example.test");
        assert_eq!(
            role_exceptions(&json_people()),
            vec!["ada".to_string(), "bea".to_string()]
        );
        let suggests = user_suggests(&[
            json!({"username": "cam", "name": "Cam", "status": "online"}),
            json!({"username": "ada", "name": "Ada", "status": "offline"}),
            json!({"name": "skip"}),
        ]);
        assert_eq!(suggests[0].username, "ada");
        assert_eq!(suggests[1].name, "Cam");
        assert_eq!(username_error("  "), Some("Please_fill_a_username"));
        assert_eq!(username_error(" ada "), None);
        assert_eq!(add_manager_params(" ada "), json!([" ada "]));
        assert_eq!(add_agent_params("cam"), json!(["cam"]));
        assert_eq!(remove_manager_params("bea"), json!(["bea"]));
        assert_eq!(remove_agent_params("ada"), json!(["ada"]));
        assert_eq!(managers_params(), json!([]));
        assert_eq!(
            method_call("1", "livechat:addManager", add_manager_params("ada"))["method"],
            "livechat:addManager"
        );
        assert_eq!(
            method_call("2", "livechat:removeAgent", remove_agent_params("cam"))["params"],
            json!(["cam"])
        );
    }

    fn json_people() -> Vec<serde_json::Value> {
        vec![
            json!({"_id": "b", "name": "Bea", "username": "bea"}),
            json!({"_id": "a", "name": "Ada", "username": "ada"}),
        ]
    }
}

#[cfg(test)]
mod rest_screen_tests {
    use super::{
        appearance_after_reset, appearance_from_docs, appearance_params, css_color, install_notice,
        install_script, judge_clock, local_to_utc, office_enabled_seed, office_enabled_value,
        office_from_docs, office_rows, parse_appearance_message, public_setting_value,
        rtrim_slashes, save_office_hours_params, save_setting_params, shift_clock, utc_to_local,
        AppearanceValues, OFFICE_SAVE_ORDER,
    };
    use serde_json::json;

    fn escape_field(value: &str) -> String {
        value.replace('\\', "\\\\").replace('\n', "\\n")
    }

    fn appearance_message(action: &str, values: &AppearanceValues) -> String {
        let bools = |value: Option<bool>| match value {
            Some(true) => "true",
            Some(false) => "false",
            None => "",
        };
        [
            action,
            values.title.as_str(),
            values.color.as_str(),
            bools(values.show_agent_email),
            bools(values.display_offline_form),
            values.offline_unavailable.as_str(),
            values.offline_message.as_str(),
            values.offline_success.as_str(),
            values.offline_title.as_str(),
            values.offline_color.as_str(),
            values.email.as_str(),
            values.finished.as_str(),
            bools(values.registration),
            bools(values.name_field),
            bools(values.email_field),
            values.registration_message.as_str(),
        ]
        .into_iter()
        .map(escape_field)
        .collect::<Vec<_>>()
        .join("\n")
    }

    #[test]
    fn appearance_save_trims_the_template_fields_and_keeps_null_booleans() {
        let docs = vec![
            json!({"_id": "Livechat_title", "value": "  Desk \n"}),
            json!({"_id": "Livechat_title_color", "value": " #C1272D "}),
            json!({"_id": "Livechat_offline_email", "value": " desk@example.test "}),
            json!({"_id": "Livechat_offline_message", "value": "Leave\na note  "}),
            json!({"_id": "Livechat_show_agent_email", "value": true}),
            json!({"_id": "Livechat_registration_form", "value": false}),
        ];
        let loaded = appearance_from_docs(&docs);
        assert_eq!(loaded.title, "  Desk \n");
        assert_eq!(loaded.show_agent_email, Some(true));
        assert_eq!(loaded.display_offline_form, None);
        assert_eq!(loaded.registration, Some(false));
        assert_eq!(loaded.email, " desk@example.test ");

        let mut edited = loaded.clone();
        edited.registration_message = "  hello \u{3000}".to_string();
        let params = appearance_params(&edited);
        let settings = &params[0];
        let value = |id: &str| {
            settings
                .as_array()
                .unwrap()
                .iter()
                .find(|row| row["_id"] == id)
                .unwrap()["value"]
                .clone()
        };
        assert_eq!(value("Livechat_title"), json!("Desk"));
        assert_eq!(value("Livechat_offline_message"), json!("Leave\na note"));
        assert_eq!(value("Livechat_title_color"), json!(" #C1272D "));
        assert_eq!(value("Livechat_offline_email"), json!(" desk@example.test "));
        assert_eq!(value("Livechat_show_agent_email"), json!(true));
        assert_eq!(value("Livechat_display_offline_form"), json!(null));
        assert_eq!(value("Livechat_registration_form"), json!(false));
        assert_eq!(value("Livechat_registration_form_message"), json!("hello"));
        assert_eq!(params[0].as_array().unwrap().len(), 15);

        let message = appearance_message("save", &edited);
        let (action, parsed) = parse_appearance_message(&message).unwrap();
        assert_eq!(action, "save");
        assert_eq!(parsed.title, edited.title);
        assert_eq!(parsed.offline_message, "Leave\na note  ");
        assert_eq!(parsed.email, " desk@example.test ");
        assert_eq!(parsed.show_agent_email, Some(true));
        assert_eq!(parsed.display_offline_form, None);

        let reset = appearance_after_reset(&loaded, "typed@example.test");
        assert_eq!(reset.title, loaded.title);
        assert_eq!(reset.email, "typed@example.test");
        assert!(parse_appearance_message("nope").is_none());
    }

    #[test]
    fn installation_script_trims_the_site_and_decodes_the_paragraph() {
        assert_eq!(rtrim_slashes("https://example.test///"), "https://example.test");
        assert_eq!(rtrim_slashes(""), "");
        let script = install_script("https://example.test/");
        assert!(script.contains("j.src = 'https://example.test/packages/rocketchat_livechat/assets/rocketchat-livechat.min.js?_=201702160944';"));
        assert!(script.contains("'https://example.test/livechat'"));
        assert!(script.starts_with("<!-- Start of Rocket.Chat Livechat Script -->"));
        assert!(script.ends_with("<!-- End of Rocket.Chat Livechat Script -->"));
        assert!(!install_script("").contains("https://"));

        let html = "copy &amp; paste above the last <strong>&lt;/body&gt;</strong> tag.";
        assert_eq!(
            install_notice(html),
            (
                "copy & paste above the last ".into(),
                "</body>".into(),
                " tag.".into()
            )
        );
        assert_eq!(css_color(" #C1272D "), Some((0xc1, 0x27, 0x2d)));
        assert_eq!(css_color("#abc"), Some((0xaa, 0xbb, 0xcc)));
        assert_eq!(css_color("red"), None);
    }

    #[test]
    fn office_hours_convert_clocks_and_save_monday_first() {
        assert_eq!(shift_clock("08:00", 540).as_deref(), Some("17:00"));
        assert_eq!(utc_to_local("20:00", 540), "05:00");
        assert_eq!(local_to_utc("01:00", 540), "16:00");
        assert_eq!(utc_to_local("08:00", -300), "03:00");
        assert_eq!(local_to_utc("03:00", -300), "08:00");
        assert_eq!(utc_to_local("not-a-clock", 540), "not-a-clock");

        let docs = vec![
            json!({"day": "Monday", "start": "08:00", "finish": "20:00", "open": true, "code": 1}),
            json!({"day": "Sunday", "start": "00:00", "finish": "00:00", "open": false, "code": 0}),
            json!({"day": "Saturday", "start": "09:30", "finish": "12:00", "open": true, "code": 6}),
        ];
        let days = office_from_docs(&docs, 540);
        assert_eq!(
            days.iter().map(|day| day.day.as_str()).collect::<Vec<_>>(),
            OFFICE_SAVE_ORDER
        );
        let monday = days.iter().find(|day| day.day == "Monday").unwrap();
        assert_eq!(monday.start, "17:00");
        assert_eq!(monday.finish, "05:00");
        assert!(monday.open);
        let tuesday = days.iter().find(|day| day.day == "Tuesday").unwrap();
        assert!(!tuesday.present);
        assert_eq!(tuesday.start, "00:00");
        assert!(tuesday.open);
        let sunday = days.iter().find(|day| day.day == "Sunday").unwrap();
        assert_eq!(sunday.start, "09:00");
        assert!(!sunday.open);

        let rows = office_rows(&days);
        assert_eq!(
            rows.iter().map(|day| day.day.as_str()).collect::<Vec<_>>(),
            ["Sunday", "Monday", "Saturday"]
        );

        assert_eq!(judge_clock("09:00", "17:00", "start", "18:00"), -1);
        assert_eq!(judge_clock("09:00", "17:00", "finish", "09:00"), 1);
        assert_eq!(judge_clock("09:00", "17:00", "start", "09"), 0);
        assert_eq!(judge_clock("09:00", "17:00", "finish", "24:00"), -1);
        assert_eq!(judge_clock("09:00", "17:00", "start", "8:30"), 1);

        assert_eq!(
            save_office_hours_params("Monday", "08:00", "11:00", true),
            json!(["Monday", "08:00", "11:00", true])
        );
        assert_eq!(
            save_setting_params("Livechat_enable_office_hours", json!(true)),
            json!(["Livechat_enable_office_hours", true])
        );
        assert_eq!(office_enabled_value(""), json!(null));
        assert_eq!(office_enabled_value("false"), json!(false));

        let body = json!({"settings": [{"_id": "Livechat_enable_office_hours", "value": false}]});
        assert_eq!(
            office_enabled_seed(public_setting_value(&body, "Livechat_enable_office_hours").as_ref()),
            "false"
        );
        assert_eq!(office_enabled_seed(None), "");
    }
}
