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
/// so search is not on a livechat room. Knowledge base (`external-search`,
/// order 10) and video stay off. Past chats (`visitor-history`, order 11)
/// is the next button this client opens, so it sits in the kebab. The four
/// on the bar stay visitor info, files, starred, and notifications.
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
        (
            "push-notifications",
            "Notifications_Preferences",
            "bell",
            false,
        ),
        ("visitor-history", "Past_Chats", "chat", true),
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

/// `livechatFlex.html` order, limited to the screens this client paints.
pub fn manager_links() -> &'static [ManagerLink] {
    &[
        ManagerLink {
            id: "current",
            label: "Current_Chats",
        },
        ManagerLink {
            id: "departments",
            label: "Departments",
        },
        ManagerLink {
            id: "fields",
            label: "Custom_Fields",
        },
    ]
}

/// The sidebar item stays lit on the edit route as well as the list.
pub fn manager_link_on(id: &str, chats: bool, page: &str) -> bool {
    match id {
        "current" => page.is_empty() && chats,
        "departments" => page == "departments" || page == "department",
        "fields" => page == "fields" || page == "field",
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
                "push-notifications",
                "visitor-history"
            ]
        );
        assert!(actions[..4].iter().all(|action| !action.in_more));
        assert!(actions[4].in_more);
        assert_eq!(actions[4].title, "Past_Chats");
        assert_eq!(actions[4].icon, "chat");
        assert!(!ids.contains(&"members-list"));
        assert!(!ids.contains(&"mentions"));
        assert!(!ids.contains(&"external-search"));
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
        added_agent, agent_record, agents_subscription_params, available_agents, blank_department,
        choice_enabled, custom_field_error, custom_field_form, custom_field_name_ok,
        custom_field_params, custom_field_rows, custom_fields_list_params,
        custom_fields_one_params, department_agents_params, department_error, department_form,
        department_params, department_rows, departments_list_params, departments_one_params,
        manager_link_on, manager_links, radio_choice, remove_custom_field_params,
        remove_department_params, selected_agents, with_agent, without_agent, write_agent_inputs,
        CustomFieldSave, DepartmentSave,
    };
    use crate::ddp::method_call;
    use serde_json::json;

    #[test]
    fn manager_nav_lists_the_screens_this_client_opens() {
        let ids: Vec<&str> = manager_links().iter().map(|link| link.id).collect();
        assert_eq!(ids, ["current", "departments", "fields"]);
        assert!(manager_link_on("current", true, ""));
        assert!(!manager_link_on("current", true, "departments"));
        assert!(manager_link_on("departments", false, "department"));
        assert!(manager_link_on("fields", false, "field"));
        assert!(!manager_link_on("fields", false, "departments"));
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
}
