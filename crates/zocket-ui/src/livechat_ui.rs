//! Livechat manager sidebar, current chats, departments, custom fields,
//! triggers, users, office hours, appearance, installation, the dashboard,
//! and the visitor-info flex tab.
//!
//! The options item is `AccountBox` Livechat (`ui.js`). Current chats is
//! `livechatCurrentChats`. Departments, custom fields, triggers, users,
//! office hours, appearance, installation, and the dashboard are the manager
//! pages. The dashboard is not a sidebar row. Visitor info is
//! `tabbar/visitorInfo` with edit, close, forward, and navigation.

use chrono::{Datelike, TimeZone, Timelike};
use slint::ComponentHandle;
use serde_json::{json, Value};
use zocket_protocol::{
    add_agent_params, add_manager_params, agent_label, agents_subscription_params,
    appearance_after_reset, appearance_committed, appearance_from_docs, appearance_params,
    appearance_subscription_params, apply_trigger_part, available_agents, blank_department,
    blank_trigger, bool_seed, can_see_buttons, choice_enabled, close_comment_error,
    close_room_params, current_chats, custom_field_error, custom_field_form, custom_field_params,
    custom_field_rows, custom_fields_list_params, custom_fields_one_params, custom_rows,
    dashboard_heading,
    department_agents_params, department_error, department_form, department_params,
    department_rows, departments_list_params, departments_one_params, edit_seed,
    enabled_departments, forward_agents, guest_pool, has_subscription, install_notice,
    install_script, judge_clock, livechat_people, local_to_utc, manager_link_on, manager_links,
    manager_visible, managers_params, navigation_pages, next_chat_limit, office_enabled_seed,
    office_enabled_value, office_from_docs, office_rows, office_subscription_params,
    parse_appearance_message, past_chats, past_title, public_setting_path, public_setting_string,
    public_setting_value, queue_departments, queue_page_allowed, queue_sender_disabled,
    radio_choice, remove_agent_params, remove_custom_field_params, remove_department_params,
    remove_manager_params, remove_room_params, remove_trigger_params, return_inquiry_params,
    role_exceptions, room_facebook, room_sms, room_tags, room_topic, room_visitor_id, rooms_params,
    save_info_params, save_office_hours_params, save_setting_params, selected_agents,
    sends_messages, show_options, status_key, transfer_params, trigger_form, trigger_params,
    trigger_rows, triggers_list_params, triggers_one_params, user_suggests, username_error,
    visitor_face, visitor_history_params, visitor_params, with_agent, without_agent,
    write_agent_inputs, AppearanceValues, CustomFieldSave, DepartmentSave, EditSeed, OfficeDay,
    OptionsItem, Rc0743Session, Room, RoomFilter, Session, TriggerForm, TriggerSave,
    OFFICE_SAVE_ORDER, CHAT_PAGE,
};

use crate::i18n::{self, t};
use crate::{
    background, notice, open_room, session, show_modal, view, App, LivechatAction,
    LivechatAgentEdit, LivechatAppearanceSeed, LivechatChatRow, LivechatChoice, LivechatCondition,
    LivechatDay, LivechatDeptRow, LivechatFieldRow, LivechatMetric, LivechatNavItem,
    LivechatNotice, LivechatPageRow, LivechatPair, LivechatPersonRow, LivechatPoint,
    LivechatSuggestRow, LivechatTriggerRow, PastChatRow, QueueLine, Shared,
    VisitorData, VisitorLine, VisitorPage,
};

type DocPage = Result<(Vec<Value>, Vec<Value>), String>;
type QueueDocs = Result<(Vec<Value>, Vec<Value>, Vec<Value>), String>;
type DepartmentPage = QueueDocs;

struct PageLoad {
    gen: u64,
    page: DocPage,
}

#[derive(Clone)]
pub struct LivechatState {
    pub nav: bool,
    pub chats: bool,
    pub allowed: bool,
    pub can_remove: bool,
    pub limit: i64,
    pub filter: RoomFilter,
    pub rooms: Vec<Value>,
    pub agents: Vec<Value>,
    pub loading: bool,
    pub gen: u64,
    pub mode: String,
    pub visitor: Value,
    pub fields: Vec<Value>,
    pub pages: Vec<Value>,
    pub pages_ready: bool,
    pub departments: Vec<Value>,
    pub forward_agents: Vec<Value>,
    pub department_id: String,
    pub user_id: String,
    pub visitor_gen: u64,
    pub edit_gen: i32,
    pub seed: EditSeed,
    pub queue: bool,
    pub queue_allowed: bool,
    pub queue_gen: u64,
    pub queue_departments: Vec<Value>,
    pub queue_users: Vec<Value>,
    pub queue_agents: Vec<Value>,
    pub offline: Vec<String>,
    pub history: Vec<Value>,
    pub history_gen: u64,
    /// "" | "departments" | "department" | "fields" | "field" | "triggers" |
    /// "trigger" | "users" | "appearance" | "office" | "installation" | "dashboard"
    pub catalog: String,
    pub catalog_allowed: bool,
    pub catalog_loading: bool,
    pub catalog_saving: bool,
    pub catalog_gen: u64,
    /// Route id. Empty on the new form. The title uses this, not the loaded id.
    pub route_id: String,
    /// Loaded `_id`. Empty creates a record (`data-id` is blank).
    pub form_id: String,
    pub dept_enabled: String,
    pub dept_name: String,
    pub dept_description: String,
    pub dept_show: String,
    pub catalog_agents: Vec<Value>,
    pub catalog_users: Vec<Value>,
    pub agent_flip: bool,
    pub dept_docs: Vec<Value>,
    pub field_docs: Vec<Value>,
    pub field_name: String,
    pub field_label: String,
    pub field_scope: String,
    pub field_visibility: String,
    pub field_locked: bool,
    pub trigger_docs: Vec<Value>,
    pub trigger_form: TriggerForm,
    pub queue_sender_off: bool,
    pub role_managers: Vec<Value>,
    pub role_agents: Vec<Value>,
    pub suggests: Vec<Value>,
    pub suggest_kind: String,
    pub suggest_ready: bool,
    pub suggest_index: i32,
    pub suggest_gen: u64,
    pub manager_saving: bool,
    pub agent_saving: bool,
    pub mgr_flip: bool,
    pub agt_flip: bool,
    /// The next paint may copy the form seeds. Later paints leave the fields
    /// alone so a Japanese preedit is not replaced.
    pub seed_form: bool,
    /// Toggling this rebuilds the appearance and office forms from the seeds.
    pub form_flip: bool,
    /// Last publication values. Reset copies these, except the offline email.
    pub appearance_saved: AppearanceValues,
    /// All seven days, including ones the table does not draw.
    pub office_days: Vec<OfficeDay>,
    /// `""` | `"true"` | `"false"`. `""` is a missing setting (save sends null).
    pub office_enabled: String,
    /// Minutes east of UTC used to show and save the office clocks.
    pub office_offset: i32,
    pub script: String,
    pub notice_before: String,
    pub notice_bold: String,
    pub notice_after: String,
    pub preview_time: String,
    pub desk: DeskState,
}

impl Default for LivechatState {
    fn default() -> Self {
        Self {
            nav: false,
            chats: false,
            allowed: false,
            can_remove: false,
            limit: CHAT_PAGE,
            filter: RoomFilter::default(),
            rooms: Vec::new(),
            agents: Vec::new(),
            loading: false,
            gen: 0,
            mode: String::new(),
            visitor: Value::Null,
            fields: Vec::new(),
            pages: Vec::new(),
            pages_ready: false,
            departments: Vec::new(),
            forward_agents: Vec::new(),
            department_id: String::new(),
            user_id: String::new(),
            visitor_gen: 0,
            edit_gen: 0,
            seed: EditSeed {
                name: String::new(),
                email: String::new(),
                phone: String::new(),
                topic: String::new(),
                tags: String::new(),
            },
            queue: false,
            queue_allowed: false,
            queue_gen: 0,
            queue_departments: Vec::new(),
            queue_users: Vec::new(),
            queue_agents: Vec::new(),
            offline: Vec::new(),
            history: Vec::new(),
            history_gen: 0,
            catalog: String::new(),
            catalog_allowed: false,
            catalog_loading: false,
            catalog_saving: false,
            catalog_gen: 0,
            route_id: String::new(),
            form_id: String::new(),
            dept_enabled: String::new(),
            dept_name: String::new(),
            dept_description: String::new(),
            dept_show: String::new(),
            catalog_agents: Vec::new(),
            catalog_users: Vec::new(),
            agent_flip: false,
            dept_docs: Vec::new(),
            field_docs: Vec::new(),
            field_name: String::new(),
            field_label: String::new(),
            field_scope: String::new(),
            field_visibility: String::new(),
            field_locked: false,
            trigger_docs: Vec::new(),
            trigger_form: blank_trigger(),
            queue_sender_off: false,
            role_managers: Vec::new(),
            role_agents: Vec::new(),
            suggests: Vec::new(),
            suggest_kind: String::new(),
            suggest_ready: false,
            suggest_index: 0,
            suggest_gen: 0,
            manager_saving: false,
            agent_saving: false,
            mgr_flip: false,
            agt_flip: false,
            seed_form: false,
            form_flip: false,
            appearance_saved: AppearanceValues::default(),
            office_days: Vec::new(),
            office_enabled: String::new(),
            office_offset: 0,
            script: String::new(),
            notice_before: String::new(),
            notice_bold: String::new(),
            notice_after: String::new(),
            preview_time: String::new(),
            desk: DeskState::default(),
        }
    }
}

#[derive(Clone)]
pub struct DeskState {
    pub hook: zocket_protocol::WebhookForm,
    pub hook_edited: bool,
    pub hook_field: String,
    pub fb_on: bool,
    pub fb_token: bool,
    pub fb_busy: bool,
    pub fb_pages: Vec<zocket_protocol::FacebookPage>,
    pub range: zocket_protocol::DateRange,
    pub group: String,
    pub chart: String,
    pub metrics: Vec<zocket_protocol::Metric>,
    pub points: Vec<zocket_protocol::Point>,
    pub chart_title: String,
    pub heads: Vec<String>,
    pub table: Vec<(String, String)>,
    pub monitor: Option<zocket_protocol::MonitorSnap>,
    pub knowledge: Vec<zocket_protocol::ExternalNote>,
}

impl Default for DeskState {
    fn default() -> Self {
        Self {
            hook: zocket_protocol::WebhookForm {
                has_url: false,
                url: String::new(),
                token: String::new(),
                on_close: false,
                on_offline: false,
                on_visitor: false,
                on_agent: false,
            },
            hook_edited: false,
            hook_field: String::new(),
            fb_on: false,
            fb_token: false,
            fb_busy: false,
            fb_pages: Vec::new(),
            range: zocket_protocol::DateRange {
                value: "this-week".into(),
                from: (1970, 1, 1),
                to: (1970, 1, 1),
            },
            group: "conversations".into(),
            chart: "total-conversations".into(),
            metrics: Vec::new(),
            points: Vec::new(),
            chart_title: String::new(),
            heads: Vec::new(),
            table: Vec::new(),
            monitor: None,
            knowledge: Vec::new(),
        }
    }
}

pub fn is_manager(state: &crate::State) -> bool {
    manager_visible(
        state.setting_bool("Livechat_enabled", false),
        state.can("view-livechat-manager"),
    )
}

pub fn options_items(state: &crate::State) -> Vec<OptionsItem> {
    options_menu_for(state)
}

fn options_menu_for(state: &crate::State) -> Vec<OptionsItem> {
    zocket_protocol::options_menu(admin_visible(state), is_manager(state))
}

pub fn show_options_menu(state: &crate::State) -> bool {
    show_options(admin_visible(state), is_manager(state))
}

fn admin_visible(state: &crate::State) -> bool {
    [
        "manage-emoji",
        "manage-integrations",
        "manage-oauth-apps",
        "manage-own-integrations",
        "manage-sounds",
        "view-logs",
        "view-privileged-setting",
        "view-room-administration",
        "view-statistics",
        "view-user-administration",
    ]
    .iter()
    .any(|permission| state.can(permission))
}

pub fn has_role(state: &crate::State, role: &str) -> bool {
    state
        .me
        .get("roles")
        .and_then(|value| value.as_array())
        .is_some_and(|roles| roles.iter().any(|item| item.as_str() == Some(role)))
}

/// Moment `L` at local midnight. Empty and unparseable dates are omitted.
pub fn filter_midnight(lang: &str, text: &str) -> Option<i64> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    let parts: Vec<&str> = text
        .split(['/', '-', '.'])
        .filter(|part| !part.is_empty())
        .collect();
    if parts.len() != 3 {
        return None;
    }
    let (year, month, day) = if lang == "ja" {
        (parts[0], parts[1], parts[2])
    } else {
        (parts[2], parts[0], parts[1])
    };
    let year: i32 = year.parse().ok()?;
    let month: u32 = month.parse().ok()?;
    let day: u32 = day.parse().ok()?;
    let date = chrono::NaiveDate::from_ymd_opt(year, month, day)?;
    let naive = date.and_hms_opt(0, 0, 0)?;
    chrono::Local
        .from_local_datetime(&naive)
        .single()
        .map(|time| time.timestamp_millis())
}

pub fn open_nav(ui: &App, state: &Shared) {
    if ui.get_screen().as_str() != "main" {
        ui.set_screen("main".into());
    }
    state.borrow_mut().livechat.nav = true;
    paint_nav(ui, state);
}

pub fn close_nav(ui: &App, state: &Shared) {
    let chats = state.borrow().livechat.chats;
    {
        let mut st = state.borrow_mut();
        st.livechat.nav = false;
        st.livechat.chats = false;
        st.livechat.catalog.clear();
    }
    ui.set_livechat_nav(false);
    ui.set_livechat_chats(false);
    ui.set_livechat_manager("".into());
    if chats {
        state.borrow_mut().selected.clear();
        state.borrow_mut().flex.clear();
        ui.set_room_open(false);
        ui.set_flex_open(false);
    }
}

/// The room came forward. The manager list must not keep covering it.
pub fn hide_catalog(ui: &App, state: &Shared) {
    state.borrow_mut().livechat.catalog.clear();
    ui.set_livechat_manager("".into());
}

pub fn open_chats(ui: &App, state: &Shared) {
    {
        let mut st = state.borrow_mut();
        st.livechat.nav = true;
        st.livechat.chats = true;
        st.livechat.queue = false;
        st.livechat.catalog.clear();
        st.livechat.allowed = st.can("view-livechat-manager");
        st.livechat.can_remove = st.can("remove-closed-livechat-rooms");
        st.livechat.limit = CHAT_PAGE;
        st.livechat.filter = RoomFilter::default();
        st.livechat.rooms.clear();
        st.livechat.loading = true;
        st.livechat.gen = st.livechat.gen.wrapping_add(1);
        st.flex.clear();
    }
    ui.set_screen("main".into());
    ui.set_flex_open(false);
    ui.set_livechat_queue(false);
    ui.set_livechat_manager("".into());
    paint_nav(ui, state);
    paint_chats(ui, state);
    load_chats(ui, state);
}

/// `/livechat-queue`. The room sidebar stays; the manager nav does not.
pub fn open_queue(ui: &App, state: &Shared) {
    let allowed = {
        let st = state.borrow();
        queue_page_allowed(
            has_role(&st, "livechat-manager"),
            &zocket_protocol::livechat_status(&st.me),
            st.setting_bool("Livechat_show_queue_list_link", false),
        )
    };
    {
        let mut st = state.borrow_mut();
        st.livechat.nav = false;
        st.livechat.chats = false;
        st.livechat.queue = true;
        st.livechat.catalog.clear();
        st.livechat.queue_allowed = allowed;
        st.livechat.queue_gen = st.livechat.queue_gen.wrapping_add(1);
        st.flex.clear();
        st.selected.clear();
        st.messages.clear();
        st.typing.clear();
    }
    ui.set_screen("main".into());
    ui.set_livechat_nav(false);
    ui.set_livechat_chats(false);
    ui.set_livechat_manager("".into());
    ui.set_room_open(false);
    ui.set_flex_open(false);
    view::sidebar(ui, state);
    paint_queue(ui, state);
    if allowed {
        load_queue(state);
    }
}

pub fn toggle_offline(ui: &App, state: &Shared, id: &str) {
    if id.is_empty() {
        return;
    }
    {
        let mut st = state.borrow_mut();
        if let Some(index) = st.livechat.offline.iter().position(|item| item == id) {
            st.livechat.offline.remove(index);
        } else {
            st.livechat.offline.push(id.to_string());
        }
    }
    paint_queue(ui, state);
}

/// The page permission follows the agent switch. The link does too, via the sidebar.
pub fn sync_queue(ui: &App, state: &Shared) {
    if !state.borrow().livechat.queue {
        return;
    }
    let allowed = {
        let st = state.borrow();
        queue_page_allowed(
            has_role(&st, "livechat-manager"),
            &zocket_protocol::livechat_status(&st.me),
            st.setting_bool("Livechat_show_queue_list_link", false),
        )
    };
    let was = state.borrow().livechat.queue_allowed;
    state.borrow_mut().livechat.queue_allowed = allowed;
    paint_queue(ui, state);
    if allowed && !was {
        load_queue(state);
    }
}

pub fn paint_queue(ui: &App, state: &Shared) {
    let st = state.borrow();
    ui.set_livechat_queue(st.livechat.queue);
    ui.set_livechat_queue_allowed(st.livechat.queue_allowed);
    if !st.livechat.queue || !st.livechat.queue_allowed {
        ui.set_livechat_queue_lines(crate::model(Vec::<QueueLine>::new()));
        return;
    }
    let users = meteor_users(&st);
    let agents = agents_with_me(&st.livechat.queue_agents, &st.me);
    let tables = queue_departments(
        &st.livechat.queue_departments,
        &st.livechat.queue_users,
        &users,
        &agents,
        &st.livechat.offline,
    );
    let mut lines = Vec::new();
    for table in tables {
        lines.push(QueueLine {
            kind: "dept".into(),
            id: table.id.into(),
            name: table.name.into(),
            count: "".into(),
            order: "".into(),
            offline: table.show_offline,
        });
        lines.push(QueueLine {
            kind: "head".into(),
            id: "".into(),
            name: "".into(),
            count: "".into(),
            order: "".into(),
            offline: false,
        });
        if table.agents.is_empty() {
            lines.push(QueueLine {
                kind: "empty".into(),
                id: "".into(),
                name: "".into(),
                count: "".into(),
                order: "".into(),
                offline: false,
            });
        } else {
            for agent in table.agents {
                lines.push(QueueLine {
                    kind: "agent".into(),
                    id: "".into(),
                    name: agent.username.into(),
                    count: agent.count.into(),
                    order: agent.order.into(),
                    offline: false,
                });
            }
        }
    }
    ui.set_livechat_queue_lines(crate::model(lines));
}

fn meteor_users(st: &crate::State) -> Vec<Value> {
    let mut users = Vec::new();
    let my_id = text(&st.me, "_id");
    if !my_id.is_empty() {
        let mut status = text(&st.me, "status");
        if let Some(name) = st.me.get("username").and_then(|value| value.as_str()) {
            if let Some(live) = st.presence.get(name) {
                status = live.clone();
            }
        }
        users.push(json!({ "_id": my_id, "status": status }));
    }
    for (id, name) in &st.presence_ids {
        if users.iter().any(|user| text(user, "_id") == *id) {
            continue;
        }
        if let Some(status) = st.presence.get(name) {
            users.push(json!({ "_id": id, "status": status }));
        }
    }
    users
}

fn agents_with_me(agents: &[Value], me: &Value) -> Vec<Value> {
    let my_id = text(me, "_id");
    let status = text(me, "statusLivechat");
    agents
        .iter()
        .map(|agent| {
            if text(agent, "_id") == my_id && !my_id.is_empty() {
                let mut copy = agent.clone();
                if let Some(obj) = copy.as_object_mut() {
                    obj.insert("statusLivechat".into(), json!(status));
                }
                copy
            } else {
                agent.clone()
            }
        })
        .collect()
}

fn load_queue(state: &Shared) {
    let Some(session) = session(state) else {
        return;
    };
    let gen = state.borrow().livechat.queue_gen;
    background(
        move || QueueLoad {
            gen,
            page: fetch_queue(&session),
        },
        on_queue,
    );
}

struct QueueLoad {
    gen: u64,
    page: QueueDocs,
}

fn on_queue(ui: &App, state: &Shared, loaded: QueueLoad) {
    if state.borrow().livechat.queue_gen != loaded.gen {
        return;
    }
    match loaded.page {
        Ok((departments, users, agents)) => {
            let mut st = state.borrow_mut();
            st.livechat.queue_departments = departments;
            st.livechat.queue_users = users;
            st.livechat.queue_agents = agents;
        }
        Err(err) => notice(ui, t(&state.borrow().lang, &err)),
    }
    paint_queue(ui, state);
}

fn fetch_queue(session: &Rc0743Session) -> QueueDocs {
    let departments = session
        .subscribe("livechat:departments", json!([]))
        .map_err(|err| err.to_string())?;
    let users = session
        .subscribe("livechat:queue", json!([]))
        .map_err(|err| err.to_string())?;
    let agents = session
        .subscribe("livechat:agents", json!([]))
        .map_err(|err| err.to_string())?;
    Ok((departments, users, agents))
}

pub fn load_history(ui: &App, state: &Shared) {
    let (room_id, gen) = {
        let mut st = state.borrow_mut();
        let room_id = st.room().map(|room| room.id.clone()).unwrap_or_default();
        st.livechat.history_gen = st.livechat.history_gen.wrapping_add(1);
        st.livechat.history.clear();
        (room_id, st.livechat.history_gen)
    };
    paint_history(ui, state);
    if room_id.is_empty() {
        return;
    }
    let Some(session) = session(state) else {
        return;
    };
    background(
        move || HistoryLoad {
            gen,
            page: session
                .subscribe("livechat:visitorHistory", visitor_history_params(&room_id))
                .map_err(|err| err.to_string()),
        },
        on_history,
    );
}

struct HistoryLoad {
    gen: u64,
    page: Result<Vec<Value>, String>,
}

fn on_history(ui: &App, state: &Shared, loaded: HistoryLoad) {
    let stale = {
        let st = state.borrow();
        st.livechat.history_gen != loaded.gen || st.flex != "visitor-history"
    };
    if stale {
        return;
    }
    match loaded.page {
        Ok(docs) => state.borrow_mut().livechat.history = docs,
        Err(err) => notice(ui, t(&state.borrow().lang, &err)),
    }
    paint_history(ui, state);
}

pub fn paint_history(ui: &App, state: &Shared) {
    let st = state.borrow();
    let lang = st.lang.clone();
    let now = chrono::Local::now().timestamp_millis();
    let (room_id, visitor) = st
        .room()
        .map(|room| (room.id.clone(), room_visitor_id(&room.room)))
        .unwrap_or_default();
    let rows = past_chats(&st.livechat.history, &room_id, &visitor)
        .into_iter()
        .map(|chat| {
            let ms = chat.ts_ms.unwrap_or(now);
            PastChatRow {
                id: chat.id.into(),
                title: past_title(&stamp(&lang, ms), &chat.label).into(),
            }
        })
        .collect::<Vec<_>>();
    ui.set_past_chats(crate::model(rows));
}

pub fn open_past(ui: &App, state: &Shared, id: &str) {
    let doc = state
        .borrow()
        .livechat
        .history
        .iter()
        .find(|doc| doc.get("_id").and_then(|value| value.as_str()) == Some(id))
        .cloned();
    if let Some(doc) = doc {
        adopt_chat(state, &doc);
    }
    open_room(ui, state, id.to_string());
}

pub fn go(ui: &App, state: &Shared, id: &str) {
    match id {
        "current" => open_chats(ui, state),
        "users" => open_users(ui, state),
        "departments" => open_departments(ui, state),
        "triggers" => open_triggers(ui, state),
        "fields" => open_fields(ui, state),
        "installation" => open_installation(ui, state),
        "appearance" => open_appearance(ui, state),
        "office" => open_office(ui, state),
        "webhooks" => open_webhooks(ui, state),
        "facebook" => open_facebook(ui, state),
        "analytics" => open_analytics(ui, state),
        "monitor" => open_monitor(ui, state),
        "dashboard" => open_dashboard(ui, state),
        _ => {}
    }
}

/// `livechatDashboard`. No publication. The body is the heading when
/// `view-livechat-manager` is granted, and blank otherwise.
pub fn open_dashboard(ui: &App, state: &Shared) {
    begin_catalog(state, "dashboard");
    state.borrow_mut().livechat.catalog_loading = false;
    show_catalog(ui, state);
}

fn begin_catalog(state: &Shared, page: &str) -> bool {
    let mut st = state.borrow_mut();
    let allowed = st.can("view-livechat-manager");
    st.livechat.nav = true;
    st.livechat.chats = false;
    st.livechat.queue = false;
    st.livechat.catalog = page.to_string();
    st.livechat.catalog_allowed = allowed;
    st.livechat.catalog_loading = allowed;
    st.livechat.catalog_saving = false;
    st.livechat.catalog_gen = st.livechat.catalog_gen.wrapping_add(1);
    st.flex.clear();
    allowed
}

fn show_catalog(ui: &App, state: &Shared) {
    ui.set_screen("main".into());
    ui.set_flex_open(false);
    ui.set_livechat_chats(false);
    ui.set_livechat_queue(false);
    paint_nav(ui, state);
    paint_catalog(ui, state);
}

pub fn open_departments(ui: &App, state: &Shared) {
    let allowed = begin_catalog(state, "departments");
    show_catalog(ui, state);
    if allowed {
        load_departments(ui, state);
    }
}

pub fn open_fields(ui: &App, state: &Shared) {
    let allowed = begin_catalog(state, "fields");
    show_catalog(ui, state);
    if allowed {
        load_fields(ui, state);
    }
}

pub fn open_triggers(ui: &App, state: &Shared) {
    let allowed = begin_catalog(state, "triggers");
    show_catalog(ui, state);
    if allowed {
        load_triggers(ui, state);
    }
}

pub fn open_users(ui: &App, state: &Shared) {
    let allowed = begin_catalog(state, "users");
    {
        let mut st = state.borrow_mut();
        st.livechat.suggests.clear();
        st.livechat.suggest_kind.clear();
        st.livechat.suggest_ready = false;
        st.livechat.suggest_index = 0;
        st.livechat.suggest_gen = st.livechat.suggest_gen.wrapping_add(1);
    }
    reset_user_field(ui, state, "manager");
    reset_user_field(ui, state, "agent");
    show_catalog(ui, state);
    if allowed {
        load_users(ui, state);
    }
}

pub fn open_appearance(ui: &App, state: &Shared) {
    let allowed = begin_catalog(state, "appearance");
    {
        let mut st = state.borrow_mut();
        st.livechat.preview_time = preview_clock(&st.lang);
        st.livechat.seed_form = true;
    }
    show_catalog(ui, state);
    if !allowed {
        return;
    }
    let Some(session) = session(state) else {
        state.borrow_mut().livechat.catalog_loading = false;
        paint_catalog(ui, state);
        return;
    };
    let gen = state.borrow().livechat.catalog_gen;
    background(
        move || AppearanceLoad {
            gen,
            docs: session
                .subscribe("livechat:appearance", appearance_subscription_params())
                .map_err(|err| err.to_string()),
        },
        on_appearance,
    );
}

struct AppearanceLoad {
    gen: u64,
    docs: Result<Vec<Value>, String>,
}

fn on_appearance(ui: &App, state: &Shared, loaded: AppearanceLoad) {
    if state.borrow().livechat.catalog_gen != loaded.gen
        || state.borrow().livechat.catalog != "appearance"
    {
        return;
    }
    match loaded.docs {
        Ok(docs) => {
            let mut st = state.borrow_mut();
            st.livechat.appearance_saved = appearance_from_docs(&docs);
            st.livechat.catalog_loading = false;
            st.livechat.seed_form = true;
            st.livechat.form_flip = !st.livechat.form_flip;
        }
        Err(err) => {
            state.borrow_mut().livechat.catalog_loading = false;
            notice(ui, t(&state.borrow().lang, &err));
        }
    }
    paint_catalog(ui, state);
}

pub fn appearance_message(ui: &App, state: &Shared, payload: &str) {
    let Some((action, values)) = parse_appearance_message(payload) else {
        return;
    };
    if state.borrow().livechat.catalog != "appearance" {
        return;
    }
    if action == "reset" {
        {
            let mut st = state.borrow_mut();
            st.livechat.appearance_saved =
                appearance_after_reset(&st.livechat.appearance_saved, &values.email);
            st.livechat.form_flip = !st.livechat.form_flip;
            st.livechat.seed_form = true;
        }
        paint_catalog(ui, state);
        return;
    }
    if state.borrow().livechat.catalog_saving {
        return;
    }
    let Some(session) = session(state) else {
        return;
    };
    state.borrow_mut().livechat.catalog_saving = true;
    paint_catalog(ui, state);
    let stored = appearance_committed(&values);
    let params = appearance_params(&values);
    let gen = state.borrow().livechat.catalog_gen;
    background(
        move || AppearanceSave {
            gen,
            stored,
            result: session
                .call("livechat:saveAppearance", params)
                .map(|_| ())
                .map_err(|err| err.to_string()),
        },
        on_appearance_save,
    );
}

struct AppearanceSave {
    gen: u64,
    stored: AppearanceValues,
    result: Result<(), String>,
}

fn on_appearance_save(ui: &App, state: &Shared, saved: AppearanceSave) {
    if state.borrow().livechat.catalog_gen != saved.gen
        || state.borrow().livechat.catalog != "appearance"
    {
        return;
    }
    state.borrow_mut().livechat.catalog_saving = false;
    match saved.result {
        Ok(()) => {
            let lang = state.borrow().lang.clone();
            {
                let mut st = state.borrow_mut();
                st.livechat.appearance_saved = saved.stored;
                st.livechat.form_flip = !st.livechat.form_flip;
                st.livechat.seed_form = true;
            }
            notice(ui, t(&lang, "Settings_updated"));
        }
        Err(err) => notice(ui, t(&state.borrow().lang, &err)),
    }
    paint_catalog(ui, state);
}

pub fn open_office(ui: &App, state: &Shared) {
    let allowed = begin_catalog(state, "office");
    show_catalog(ui, state);
    if !allowed {
        return;
    }
    let Some(session) = session(state) else {
        state.borrow_mut().livechat.catalog_loading = false;
        paint_catalog(ui, state);
        return;
    };
    let gen = state.borrow().livechat.catalog_gen;
    background(
        move || OfficeLoad {
            gen,
            page: fetch_office(&session),
        },
        on_office,
    );
}

struct OfficeLoad {
    gen: u64,
    page: Result<(Vec<Value>, Option<Value>), String>,
}

fn fetch_office(session: &Rc0743Session) -> Result<(Vec<Value>, Option<Value>), String> {
    let docs = session
        .subscribe("livechat:officeHour", office_subscription_params())
        .map_err(|err| err.to_string())?;
    let enabled = session
        .get_json(&public_setting_path("Livechat_enable_office_hours"))
        .ok()
        .and_then(|body| public_setting_value(&body, "Livechat_enable_office_hours"));
    Ok((docs, enabled))
}

fn on_office(ui: &App, state: &Shared, loaded: OfficeLoad) {
    if state.borrow().livechat.catalog_gen != loaded.gen || state.borrow().livechat.catalog != "office"
    {
        return;
    }
    match loaded.page {
        Ok((docs, enabled)) => {
            let offset = offset_minutes();
            let mut st = state.borrow_mut();
            st.livechat.office_offset = offset;
            st.livechat.office_days = office_from_docs(&docs, offset);
            st.livechat.office_enabled = office_enabled_seed(enabled.as_ref()).to_string();
            st.livechat.catalog_loading = false;
            st.livechat.seed_form = true;
            st.livechat.form_flip = !st.livechat.form_flip;
        }
        Err(err) => {
            state.borrow_mut().livechat.catalog_loading = false;
            notice(ui, t(&state.borrow().lang, &err));
        }
    }
    paint_catalog(ui, state);
}

/// Office form edits and Save. Returns the clock verdict for a time field.
pub fn office_act(ui: &App, state: &Shared, action: &str, key: &str, value: &str) -> i32 {
    if state.borrow().livechat.catalog != "office" {
        return 0;
    }
    match action {
        "enabled" => {
            state.borrow_mut().livechat.office_enabled = value.to_string();
            0
        }
        "open" => {
            let mut st = state.borrow_mut();
            if let Some(day) = st.livechat.office_days.iter_mut().find(|day| day.day == key) {
                day.open = value == "true";
            }
            0
        }
        "start" | "finish" => {
            let mut st = state.borrow_mut();
            let Some(day) = st.livechat.office_days.iter_mut().find(|day| day.day == key) else {
                return 0;
            };
            let verdict = judge_clock(&day.start, &day.finish, action, value);
            if verdict > 0 {
                if action == "start" {
                    day.start = value.to_string();
                } else {
                    day.finish = value.to_string();
                }
            }
            verdict
        }
        "save" => {
            save_office(ui, state);
            0
        }
        _ => 0,
    }
}

fn save_office(ui: &App, state: &Shared) {
    if state.borrow().livechat.catalog_saving {
        return;
    }
    let Some(session) = session(state) else {
        return;
    };
    let (days, enabled, offset, gen) = {
        let mut st = state.borrow_mut();
        st.livechat.catalog_saving = true;
        (
            st.livechat.office_days.clone(),
            st.livechat.office_enabled.clone(),
            st.livechat.office_offset,
            st.livechat.catalog_gen,
        )
    };
    paint_catalog(ui, state);
    background(
        move || OfficeSave {
            gen,
            result: save_office_calls(&session, &days, &enabled, offset),
        },
        on_office_save,
    );
}

struct OfficeSave {
    gen: u64,
    result: (Option<String>, Result<(), String>),
}

fn save_office_calls(
    session: &Rc0743Session,
    days: &[OfficeDay],
    enabled: &str,
    offset: i32,
) -> (Option<String>, Result<(), String>) {
    let mut day_error = None;
    for name in OFFICE_SAVE_ORDER {
        let Some(day) = days.iter().find(|day| day.day == name) else {
            continue;
        };
        let start = local_to_utc(&day.start, offset);
        let finish = local_to_utc(&day.finish, offset);
        if let Err(err) = session.call(
            "livechat:saveOfficeHours",
            save_office_hours_params(&day.day, &start, &finish, day.open),
        ) {
            if day_error.is_none() {
                day_error = Some(err.to_string());
            }
        }
    }
    let setting = session
        .call(
            "saveSetting",
            save_setting_params(
                "Livechat_enable_office_hours",
                office_enabled_value(enabled),
            ),
        )
        .map(|_| ())
        .map_err(|err| err.to_string());
    (day_error, setting)
}

fn on_office_save(ui: &App, state: &Shared, saved: OfficeSave) {
    if state.borrow().livechat.catalog_gen != saved.gen || state.borrow().livechat.catalog != "office"
    {
        return;
    }
    state.borrow_mut().livechat.catalog_saving = false;
    let lang = state.borrow().lang.clone();
    let (day_error, setting) = saved.result;
    if let Some(err) = day_error {
        notice(ui, t(&lang, &err));
    }
    match setting {
        Ok(()) => notice(ui, t(&lang, "Office_hours_updated")),
        Err(err) => notice(ui, t(&lang, &err)),
    }
    paint_catalog(ui, state);
}

pub fn open_installation(ui: &App, state: &Shared) {
    let allowed = begin_catalog(state, "installation");
    {
        let mut st = state.borrow_mut();
        let (before, bold, after) = install_notice(&t(
            &st.lang,
            "To_install_RocketChat_Livechat_in_your_website_copy_paste_this_code_above_the_last_body_tag_on_your_site",
        ));
        st.livechat.notice_before = before;
        st.livechat.notice_bold = bold;
        st.livechat.notice_after = after;
        st.livechat.script.clear();
    }
    show_catalog(ui, state);
    if !allowed {
        return;
    }
    let Some(session) = session(state) else {
        finish_installation(ui, state, "");
        return;
    };
    let gen = state.borrow().livechat.catalog_gen;
    background(
        move || InstallationLoad {
            gen,
            url: session
                .get_json(&public_setting_path("Site_Url"))
                .ok()
                .and_then(|body| public_setting_string(&body, "Site_Url"))
                .unwrap_or_default(),
        },
        on_installation,
    );
}

struct InstallationLoad {
    gen: u64,
    url: String,
}

fn on_installation(ui: &App, state: &Shared, loaded: InstallationLoad) {
    if state.borrow().livechat.catalog_gen != loaded.gen
        || state.borrow().livechat.catalog != "installation"
    {
        return;
    }
    finish_installation(ui, state, &loaded.url);
}

fn finish_installation(ui: &App, state: &Shared, url: &str) {
    {
        let mut st = state.borrow_mut();
        st.livechat.script = install_script(url);
        st.livechat.catalog_loading = false;
    }
    paint_catalog(ui, state);
}

pub fn copy_install_script(ui: &App, state: &Shared, text: &str) {
    if state.borrow().livechat.catalog != "installation" {
        return;
    }
    let _ = arboard::Clipboard::new().and_then(|mut clip| clip.set_text(text.to_string()));
    notice(ui, t(&state.borrow().lang, "Copied"));
}

fn offset_minutes() -> i32 {
    chrono::Local::now().offset().local_minus_utc() / 60
}

fn preview_clock(lang: &str) -> String {
    i18n::time(lang, &chrono::Local::now().to_rfc3339())
}

pub fn open_department_form(ui: &App, state: &Shared, id: &str) {
    let allowed = begin_catalog(state, "department");
    {
        let blank = blank_department();
        let mut st = state.borrow_mut();
        st.livechat.route_id = id.to_string();
        st.livechat.form_id.clear();
        st.livechat.dept_enabled = radio_choice(blank.enabled).to_string();
        st.livechat.dept_name = blank.name;
        st.livechat.dept_description = blank.description;
        st.livechat.dept_show = radio_choice(blank.show_on_registration).to_string();
        st.livechat.catalog_agents.clear();
        st.livechat.catalog_users.clear();
        st.livechat.seed_form = true;
    }
    show_catalog(ui, state);
    if !allowed {
        return;
    }
    let Some(session) = session(state) else {
        state.borrow_mut().livechat.catalog_loading = false;
        paint_catalog(ui, state);
        return;
    };
    let id = id.to_string();
    let gen = state.borrow().livechat.catalog_gen;
    background(
        move || DepartmentLoad {
            gen,
            id: id.clone(),
            page: fetch_department(&session, &id),
        },
        on_department,
    );
}

pub fn open_field_form(ui: &App, state: &Shared, id: &str) {
    let allowed = begin_catalog(state, "field");
    {
        let form = custom_field_form(&json!({}));
        let mut st = state.borrow_mut();
        st.livechat.route_id = id.to_string();
        st.livechat.form_id = form.id;
        st.livechat.field_name = form.field;
        st.livechat.field_label = form.label;
        st.livechat.field_scope = form.scope;
        st.livechat.field_visibility = form.visibility;
        st.livechat.field_locked = form.locked;
        st.livechat.seed_form = true;
    }
    show_catalog(ui, state);
    if !allowed {
        return;
    }
    let Some(session) = session(state) else {
        state.borrow_mut().livechat.catalog_loading = false;
        paint_catalog(ui, state);
        return;
    };
    let id = id.to_string();
    let gen = state.borrow().livechat.catalog_gen;
    background(
        move || FieldLoad {
            gen,
            id: id.clone(),
            page: fetch_field(&session, &id),
        },
        on_field,
    );
}

struct DepartmentLoad {
    gen: u64,
    id: String,
    page: DepartmentPage,
}

fn fetch_department(session: &Rc0743Session, id: &str) -> DepartmentPage {
    let users = session
        .subscribe("livechat:agents", agents_subscription_params())
        .map_err(|err| err.to_string())?;
    let departments = session
        .subscribe("livechat:departments", departments_one_params(id))
        .map_err(|err| err.to_string())?;
    let agents = if id.is_empty() {
        Vec::new()
    } else {
        session
            .subscribe("livechat:departmentAgents", department_agents_params(id))
            .map_err(|err| err.to_string())?
    };
    Ok((departments, users, agents))
}

struct FieldLoad {
    gen: u64,
    id: String,
    page: Result<Vec<Value>, String>,
}

fn fetch_field(session: &Rc0743Session, id: &str) -> Result<Vec<Value>, String> {
    session
        .subscribe("livechat:customFields", custom_fields_one_params(id))
        .map_err(|err| err.to_string())
}

fn on_department(ui: &App, state: &Shared, loaded: DepartmentLoad) {
    if state.borrow().livechat.catalog_gen != loaded.gen
        || state.borrow().livechat.catalog != "department"
    {
        return;
    }
    match loaded.page {
        Ok((departments, users, agents)) => {
            let doc = departments.iter().find(|doc| text(doc, "_id") == loaded.id);
            let form = match doc {
                Some(doc) => department_form(doc),
                None => blank_department(),
            };
            let selected = if doc.is_some() {
                selected_agents(&agents)
            } else {
                Vec::new()
            };
            let mut st = state.borrow_mut();
            st.livechat.form_id = form.id;
            st.livechat.dept_enabled = radio_choice(form.enabled).to_string();
            st.livechat.dept_name = form.name;
            st.livechat.dept_description = form.description;
            st.livechat.dept_show = radio_choice(form.show_on_registration).to_string();
            st.livechat.catalog_agents = selected;
            st.livechat.catalog_users = users;
            st.livechat.agent_flip = !st.livechat.agent_flip;
            st.livechat.catalog_loading = false;
            st.livechat.seed_form = true;
        }
        Err(err) => {
            state.borrow_mut().livechat.catalog_loading = false;
            notice(ui, t(&state.borrow().lang, &err));
        }
    }
    paint_catalog(ui, state);
}

fn on_field(ui: &App, state: &Shared, loaded: FieldLoad) {
    if state.borrow().livechat.catalog_gen != loaded.gen
        || state.borrow().livechat.catalog != "field"
    {
        return;
    }
    match loaded.page {
        Ok(docs) => {
            let doc = docs.iter().find(|doc| text(doc, "_id") == loaded.id);
            let form = custom_field_form(doc.unwrap_or(&json!({})));
            let mut st = state.borrow_mut();
            st.livechat.form_id = form.id;
            st.livechat.field_name = form.field;
            st.livechat.field_label = form.label;
            st.livechat.field_scope = form.scope;
            st.livechat.field_visibility = form.visibility;
            st.livechat.field_locked = form.locked;
            st.livechat.catalog_loading = false;
            st.livechat.seed_form = true;
        }
        Err(err) => {
            state.borrow_mut().livechat.catalog_loading = false;
            notice(ui, t(&state.borrow().lang, &err));
        }
    }
    paint_catalog(ui, state);
}

fn load_departments(ui: &App, state: &Shared) {
    let Some(session) = session(state) else {
        state.borrow_mut().livechat.catalog_loading = false;
        paint_catalog(ui, state);
        return;
    };
    let gen = state.borrow().livechat.catalog_gen;
    background(
        move || CatalogLoad {
            gen,
            page: session
                .subscribe("livechat:departments", departments_list_params())
                .map_err(|err| err.to_string()),
        },
        on_departments,
    );
}

fn load_fields(ui: &App, state: &Shared) {
    let Some(session) = session(state) else {
        state.borrow_mut().livechat.catalog_loading = false;
        paint_catalog(ui, state);
        return;
    };
    let gen = state.borrow().livechat.catalog_gen;
    background(
        move || CatalogLoad {
            gen,
            page: session
                .subscribe("livechat:customFields", custom_fields_list_params())
                .map_err(|err| err.to_string()),
        },
        on_fields,
    );
}

struct CatalogLoad {
    gen: u64,
    page: Result<Vec<Value>, String>,
}

fn on_departments(ui: &App, state: &Shared, loaded: CatalogLoad) {
    if state.borrow().livechat.catalog_gen != loaded.gen
        || state.borrow().livechat.catalog != "departments"
    {
        return;
    }
    match loaded.page {
        Ok(docs) => {
            let mut st = state.borrow_mut();
            st.livechat.dept_docs = docs;
            st.livechat.catalog_loading = false;
        }
        Err(err) => {
            state.borrow_mut().livechat.catalog_loading = false;
            notice(ui, t(&state.borrow().lang, &err));
        }
    }
    paint_catalog(ui, state);
}

fn on_fields(ui: &App, state: &Shared, loaded: CatalogLoad) {
    if state.borrow().livechat.catalog_gen != loaded.gen
        || state.borrow().livechat.catalog != "fields"
    {
        return;
    }
    match loaded.page {
        Ok(docs) => {
            let mut st = state.borrow_mut();
            st.livechat.field_docs = docs;
            st.livechat.catalog_loading = false;
        }
        Err(err) => {
            state.borrow_mut().livechat.catalog_loading = false;
            notice(ui, t(&state.borrow().lang, &err));
        }
    }
    paint_catalog(ui, state);
}

pub fn catalog_open(ui: &App, state: &Shared, id: &str) {
    match state.borrow().livechat.catalog.as_str() {
        "departments" => open_department_form(ui, state, id),
        "fields" => open_field_form(ui, state, id),
        "triggers" => open_trigger_form(ui, state, id),
        _ => {}
    }
}

pub fn catalog_new(ui: &App, state: &Shared) {
    match state.borrow().livechat.catalog.as_str() {
        "departments" | "department" => open_department_form(ui, state, ""),
        "fields" | "field" => open_field_form(ui, state, ""),
        "triggers" | "trigger" => open_trigger_form(ui, state, ""),
        _ => {}
    }
}

pub fn catalog_back(ui: &App, state: &Shared) {
    match state.borrow().livechat.catalog.as_str() {
        "department" => open_departments(ui, state),
        "field" => open_fields(ui, state),
        "trigger" => open_triggers(ui, state),
        _ => {}
    }
}

pub fn catalog_ask_remove(ui: &App, state: &Shared, id: &str) {
    match state.borrow().livechat.catalog.as_str() {
        "departments" => ask_remove_department(ui, state, id),
        "fields" => ask_remove_field(ui, state, id),
        "triggers" => ask_remove_trigger(ui, state, id),
        "users" => ask_remove_user(ui, state, id),
        _ => {}
    }
}

pub fn ask_remove_department(ui: &App, state: &Shared, id: &str) {
    if id.is_empty() {
        return;
    }
    let lang = state.borrow().lang.clone();
    show_modal(
        ui,
        state,
        "livechat-remove-department",
        &t(&lang, "Are_you_sure"),
        "",
        &t(&lang, "Yes"),
        &t(&lang, "Cancel"),
        true,
        false,
        "",
    );
    state.borrow_mut().confirm = Some(("livechat-remove-department".into(), id.to_string()));
}

pub fn ask_remove_field(ui: &App, state: &Shared, id: &str) {
    if id.is_empty() {
        return;
    }
    let lang = state.borrow().lang.clone();
    show_modal(
        ui,
        state,
        "livechat-remove-field",
        &t(&lang, "Are_you_sure"),
        "",
        &t(&lang, "Yes"),
        &t(&lang, "Cancel"),
        true,
        false,
        "",
    );
    state.borrow_mut().confirm = Some(("livechat-remove-field".into(), id.to_string()));
}

pub fn remove_department(_ui: &App, state: &Shared, id: &str) {
    let Some(session) = session(state) else {
        return;
    };
    let id = id.to_string();
    background(
        move || {
            session
                .call("livechat:removeDepartment", remove_department_params(&id))
                .map(|_| id)
                .map_err(|err| err.to_string())
        },
        |ui, state, result| match result {
            Ok(id) => {
                state.borrow_mut().livechat.dept_docs.retain(|doc| {
                    doc.get("_id").and_then(|value| value.as_str()) != Some(id.as_str())
                });
                let lang = state.borrow().lang.clone();
                notice(
                    ui,
                    format!("{} {}", t(&lang, "Removed"), t(&lang, "Department_removed")),
                );
                if state.borrow().livechat.catalog == "departments" {
                    paint_catalog(ui, state);
                }
            }
            Err(err) => notice(ui, t(&state.borrow().lang, &err)),
        },
    );
}

pub fn remove_field(_ui: &App, state: &Shared, id: &str) {
    let Some(session) = session(state) else {
        return;
    };
    let id = id.to_string();
    background(
        move || {
            session
                .call(
                    "livechat:removeCustomField",
                    remove_custom_field_params(&id),
                )
                .map(|_| id)
                .map_err(|err| err.to_string())
        },
        |ui, state, result| match result {
            Ok(id) => {
                state.borrow_mut().livechat.field_docs.retain(|doc| {
                    doc.get("_id").and_then(|value| value.as_str()) != Some(id.as_str())
                });
                let lang = state.borrow().lang.clone();
                notice(
                    ui,
                    format!("{} {}", t(&lang, "Removed"), t(&lang, "Field_removed")),
                );
                if state.borrow().livechat.catalog == "fields" {
                    paint_catalog(ui, state);
                }
            }
            Err(err) => notice(ui, t(&state.borrow().lang, &err)),
        },
    );
}

pub fn add_catalog_agent(ui: &App, state: &Shared, id: &str) {
    let user = state
        .borrow()
        .livechat
        .catalog_users
        .iter()
        .find(|user| text(user, "_id") == id)
        .cloned();
    let Some(user) = user else {
        return;
    };
    {
        let mut st = state.borrow_mut();
        st.livechat.catalog_agents = with_agent(&st.livechat.catalog_agents, &user);
        st.livechat.agent_flip = !st.livechat.agent_flip;
    }
    paint_catalog(ui, state);
}

pub fn remove_catalog_agent(ui: &App, state: &Shared, id: &str) {
    {
        let mut st = state.borrow_mut();
        st.livechat.catalog_agents = without_agent(&st.livechat.catalog_agents, id);
        st.livechat.agent_flip = !st.livechat.agent_flip;
    }
    paint_catalog(ui, state);
}

pub fn edit_catalog_agent(state: &Shared, id: &str, count: &str, order: &str) {
    let mut st = state.borrow_mut();
    write_agent_inputs(&mut st.livechat.catalog_agents, id, count, order);
}

pub fn save_department(
    ui: &App,
    state: &Shared,
    enabled: &str,
    name: &str,
    description: &str,
    show: &str,
) {
    if state.borrow().livechat.catalog_saving {
        return;
    }
    let enabled_flag = choice_enabled(enabled);
    if let Some(key) = department_error(enabled_flag, name) {
        notice(ui, t(&state.borrow().lang, key));
        return;
    }
    let Some(enabled_flag) = enabled_flag else {
        return;
    };
    let Some(session) = session(state) else {
        return;
    };
    let save = {
        let st = state.borrow();
        DepartmentSave {
            id: st.livechat.form_id.clone(),
            enabled: enabled_flag,
            name: name.to_string(),
            description: description.to_string(),
            show_on_registration: show == "yes",
            agents: st.livechat.catalog_agents.clone(),
        }
    };
    state.borrow_mut().livechat.catalog_saving = true;
    paint_catalog(ui, state);
    background(
        move || {
            session
                .call("livechat:saveDepartment", department_params(&save))
                .map_err(|err| err.to_string())
        },
        |ui, state, result| {
            state.borrow_mut().livechat.catalog_saving = false;
            match result {
                Ok(_) => {
                    let lang = state.borrow().lang.clone();
                    notice(ui, t(&lang, "Saved"));
                    open_departments(ui, state);
                }
                Err(err) => {
                    notice(ui, t(&state.borrow().lang, &err));
                    paint_catalog(ui, state);
                }
            }
        },
    );
}

pub fn save_field(
    ui: &App,
    state: &Shared,
    field: &str,
    label: &str,
    scope: &str,
    visibility: &str,
) {
    if state.borrow().livechat.catalog_saving {
        return;
    }
    if let Some(key) = custom_field_error(field, label) {
        notice(ui, t(&state.borrow().lang, key));
        return;
    }
    let Some(session) = session(state) else {
        return;
    };
    let save = CustomFieldSave {
        id: state.borrow().livechat.form_id.clone(),
        field: field.to_string(),
        label: label.to_string(),
        scope: scope.to_string(),
        visibility: visibility.to_string(),
    };
    state.borrow_mut().livechat.catalog_saving = true;
    paint_catalog(ui, state);
    background(
        move || {
            session
                .call("livechat:saveCustomField", custom_field_params(&save))
                .map_err(|err| err.to_string())
        },
        |ui, state, result| {
            state.borrow_mut().livechat.catalog_saving = false;
            match result {
                Ok(_) => {
                    let lang = state.borrow().lang.clone();
                    notice(ui, t(&lang, "Saved"));
                    open_fields(ui, state);
                }
                Err(err) => {
                    notice(ui, t(&state.borrow().lang, &err));
                    paint_catalog(ui, state);
                }
            }
        },
    );
}

pub fn open_trigger_form(ui: &App, state: &Shared, id: &str) {
    let allowed = begin_catalog(state, "trigger");
    {
        let mut st = state.borrow_mut();
        st.livechat.route_id = id.to_string();
        st.livechat.form_id.clear();
        st.livechat.trigger_form = blank_trigger();
        st.livechat.queue_sender_off =
            queue_sender_disabled(&st.setting_str("Livechat_Routing_Method", ""));
        st.livechat.seed_form = true;
    }
    show_catalog(ui, state);
    if !allowed {
        return;
    }
    let Some(session) = session(state) else {
        state.borrow_mut().livechat.catalog_loading = false;
        paint_catalog(ui, state);
        return;
    };
    let id = id.to_string();
    let gen = state.borrow().livechat.catalog_gen;
    background(
        move || TriggerLoad {
            gen,
            id: id.clone(),
            page: session
                .subscribe("livechat:triggers", triggers_one_params(&id))
                .map_err(|err| err.to_string()),
        },
        on_trigger,
    );
}

struct TriggerLoad {
    gen: u64,
    id: String,
    page: Result<Vec<Value>, String>,
}

fn on_trigger(ui: &App, state: &Shared, loaded: TriggerLoad) {
    if state.borrow().livechat.catalog_gen != loaded.gen
        || state.borrow().livechat.catalog != "trigger"
    {
        return;
    }
    match loaded.page {
        Ok(docs) => {
            let doc = docs.iter().find(|doc| text(doc, "_id") == loaded.id);
            let mut form = doc.map(trigger_form).unwrap_or_else(blank_trigger);
            // Edit always sends the route id, even when the document is missing.
            form.id = loaded.id;
            let mut st = state.borrow_mut();
            st.livechat.form_id = form.id.clone();
            st.livechat.trigger_form = form;
            st.livechat.catalog_loading = false;
            st.livechat.seed_form = true;
        }
        Err(err) => {
            state.borrow_mut().livechat.catalog_loading = false;
            notice(ui, t(&state.borrow().lang, &err));
        }
    }
    paint_catalog(ui, state);
}

fn load_triggers(ui: &App, state: &Shared) {
    let Some(session) = session(state) else {
        state.borrow_mut().livechat.catalog_loading = false;
        paint_catalog(ui, state);
        return;
    };
    let gen = state.borrow().livechat.catalog_gen;
    background(
        move || CatalogLoad {
            gen,
            page: session
                .subscribe("livechat:triggers", triggers_list_params())
                .map_err(|err| err.to_string()),
        },
        on_triggers,
    );
}

fn on_triggers(ui: &App, state: &Shared, loaded: CatalogLoad) {
    if state.borrow().livechat.catalog_gen != loaded.gen
        || state.borrow().livechat.catalog != "triggers"
    {
        return;
    }
    match loaded.page {
        Ok(docs) => {
            let mut st = state.borrow_mut();
            st.livechat.trigger_docs = docs;
            st.livechat.catalog_loading = false;
        }
        Err(err) => {
            state.borrow_mut().livechat.catalog_loading = false;
            notice(ui, t(&state.borrow().lang, &err));
        }
    }
    paint_catalog(ui, state);
}

pub fn ask_remove_trigger(ui: &App, state: &Shared, id: &str) {
    if id.is_empty() {
        return;
    }
    let lang = state.borrow().lang.clone();
    show_modal(
        ui,
        state,
        "livechat-remove-trigger",
        &t(&lang, "Are_you_sure"),
        "",
        &t(&lang, "Yes"),
        &t(&lang, "Cancel"),
        true,
        false,
        "",
    );
    state.borrow_mut().confirm = Some(("livechat-remove-trigger".into(), id.to_string()));
}

pub fn remove_trigger(_ui: &App, state: &Shared, id: &str) {
    let Some(session) = session(state) else {
        return;
    };
    let id = id.to_string();
    background(
        move || {
            session
                .call("livechat:removeTrigger", remove_trigger_params(&id))
                .map(|_| id)
                .map_err(|err| err.to_string())
        },
        |ui, state, result| match result {
            Ok(id) => {
                state.borrow_mut().livechat.trigger_docs.retain(|doc| {
                    doc.get("_id").and_then(|value| value.as_str()) != Some(id.as_str())
                });
                let lang = state.borrow().lang.clone();
                notice(
                    ui,
                    format!("{} {}", t(&lang, "Removed"), t(&lang, "Trigger_removed")),
                );
                if state.borrow().livechat.catalog == "triggers" {
                    paint_catalog(ui, state);
                }
            }
            Err(err) => notice(ui, t(&state.borrow().lang, &err)),
        },
    );
}

pub fn edit_trigger_part(state: &Shared, kind: &str, index: i32, field: &str, value: &str) {
    let mut st = state.borrow_mut();
    if st.livechat.catalog != "trigger" {
        return;
    }
    let disabled = st.livechat.queue_sender_off;
    apply_trigger_part(
        &mut st.livechat.trigger_form,
        kind,
        index,
        field,
        value,
        disabled,
    );
}

pub fn save_trigger(
    ui: &App,
    state: &Shared,
    enabled: &str,
    run_once: &str,
    name: &str,
    description: &str,
) {
    if state.borrow().livechat.catalog_saving {
        return;
    }
    let Some(session) = session(state) else {
        return;
    };
    let save = {
        let st = state.borrow();
        TriggerSave {
            id: st.livechat.route_id.clone(),
            name: name.to_string(),
            description: description.to_string(),
            enabled: enabled == "yes",
            run_once: run_once == "yes",
            conditions: st.livechat.trigger_form.conditions.clone(),
            actions: st.livechat.trigger_form.actions.clone(),
        }
    };
    state.borrow_mut().livechat.catalog_saving = true;
    paint_catalog(ui, state);
    background(
        move || {
            session
                .call("livechat:saveTrigger", trigger_params(&save))
                .map_err(|err| err.to_string())
        },
        |ui, state, result| {
            state.borrow_mut().livechat.catalog_saving = false;
            match result {
                Ok(_) => {
                    let lang = state.borrow().lang.clone();
                    notice(ui, t(&lang, "Saved"));
                    open_triggers(ui, state);
                }
                Err(err) => {
                    notice(ui, t(&state.borrow().lang, &err));
                    paint_catalog(ui, state);
                }
            }
        },
    );
}

struct UserLoad {
    gen: u64,
    page: Result<(Vec<Value>, Vec<Value>), String>,
}

fn load_users(ui: &App, state: &Shared) {
    let Some(session) = session(state) else {
        state.borrow_mut().livechat.catalog_loading = false;
        paint_catalog(ui, state);
        return;
    };
    let gen = state.borrow().livechat.catalog_gen;
    background(
        move || UserLoad {
            gen,
            page: fetch_users(&session),
        },
        on_users,
    );
}

fn fetch_users(session: &Rc0743Session) -> Result<(Vec<Value>, Vec<Value>), String> {
    let managers = session
        .subscribe("livechat:managers", managers_params())
        .map_err(|err| err.to_string())?;
    let agents = session
        .subscribe("livechat:agents", agents_subscription_params())
        .map_err(|err| err.to_string())?;
    Ok((managers, agents))
}

fn on_users(ui: &App, state: &Shared, loaded: UserLoad) {
    if state.borrow().livechat.catalog_gen != loaded.gen
        || state.borrow().livechat.catalog != "users"
    {
        return;
    }
    match loaded.page {
        Ok((managers, agents)) => {
            let mut st = state.borrow_mut();
            st.livechat.role_managers = managers;
            st.livechat.role_agents = agents;
            st.livechat.catalog_loading = false;
        }
        Err(err) => {
            state.borrow_mut().livechat.catalog_loading = false;
            notice(ui, t(&state.borrow().lang, &err));
        }
    }
    paint_catalog(ui, state);
}

pub fn ask_remove_user(ui: &App, state: &Shared, id: &str) {
    if role_of(id).is_none() {
        return;
    }
    let lang = state.borrow().lang.clone();
    show_modal(
        ui,
        state,
        "livechat-remove-user",
        &t(&lang, "Are_you_sure"),
        "",
        &t(&lang, "Yes"),
        &t(&lang, "Cancel"),
        true,
        false,
        "",
    );
    state.borrow_mut().confirm = Some(("livechat-remove-user".into(), id.to_string()));
}

pub fn remove_user(_ui: &App, state: &Shared, id: &str) {
    let Some((role, username)) = role_of(id) else {
        return;
    };
    let Some(session) = session(state) else {
        return;
    };
    let role = role.to_string();
    let username = username.to_string();
    background(
        move || {
            let params = if role == "manager" {
                remove_manager_params(&username)
            } else {
                remove_agent_params(&username)
            };
            let method = if role == "manager" {
                "livechat:removeManager"
            } else {
                "livechat:removeAgent"
            };
            session
                .call(method, params)
                .map(|_| (role, username))
                .map_err(|err| err.to_string())
        },
        |ui, state, result| match result {
            Ok((role, username)) => {
                {
                    let mut st = state.borrow_mut();
                    let docs = if role == "manager" {
                        &mut st.livechat.role_managers
                    } else {
                        &mut st.livechat.role_agents
                    };
                    docs.retain(|doc| text(doc, "username") != username);
                }
                let lang = state.borrow().lang.clone();
                let removed = if role == "manager" {
                    "Manager_removed"
                } else {
                    "Agent_removed"
                };
                notice(ui, format!("{} {}", t(&lang, "Removed"), t(&lang, removed)));
                if state.borrow().livechat.catalog == "users" {
                    paint_catalog(ui, state);
                }
            }
            Err(err) => notice(ui, t(&state.borrow().lang, &err)),
        },
    );
}

fn role_of(id: &str) -> Option<(&str, &str)> {
    let (role, username) = id.split_once(':')?;
    if role == "manager" || role == "agent" {
        Some((role, username))
    } else {
        None
    }
}

pub fn add_user(ui: &App, state: &Shared, role: &str, username: &str) {
    if role != "manager" && role != "agent" {
        return;
    }
    let busy = {
        let st = state.borrow();
        if role == "manager" {
            st.livechat.manager_saving
        } else {
            st.livechat.agent_saving
        }
    };
    if busy {
        return;
    }
    if let Some(key) = username_error(username) {
        notice(ui, t(&state.borrow().lang, key));
        return;
    }
    let Some(session) = session(state) else {
        return;
    };
    if role == "manager" {
        state.borrow_mut().livechat.manager_saving = true;
    } else {
        state.borrow_mut().livechat.agent_saving = true;
    }
    paint_catalog(ui, state);
    let role = role.to_string();
    let username = username.to_string();
    background(
        move || {
            let params = if role == "manager" {
                add_manager_params(&username)
            } else {
                add_agent_params(&username)
            };
            let method = if role == "manager" {
                "livechat:addManager"
            } else {
                "livechat:addAgent"
            };
            match session.call(method, params) {
                Ok(_) => Ok(role),
                Err(err) => Err((role, err.to_string())),
            }
        },
        |ui, state, result| match result {
            Ok(role) => {
                finish_user_save(state, &role);
                let lang = state.borrow().lang.clone();
                let added = if role == "manager" {
                    "Manager_added"
                } else {
                    "Agent_added"
                };
                notice(ui, t(&lang, added));
                reset_user_field(ui, state, &role);
                clear_suggests(ui, state);
                if state.borrow().livechat.catalog == "users" {
                    load_users(ui, state);
                }
            }
            Err((role, err)) => {
                finish_user_save(state, &role);
                notice(ui, t(&state.borrow().lang, &err));
                paint_catalog(ui, state);
            }
        },
    );
}

fn finish_user_save(state: &Shared, role: &str) {
    if role == "manager" {
        state.borrow_mut().livechat.manager_saving = false;
    } else {
        state.borrow_mut().livechat.agent_saving = false;
    }
}

fn reset_user_field(ui: &App, state: &Shared, role: &str) {
    let mut st = state.borrow_mut();
    if role == "manager" {
        st.livechat.mgr_flip = !st.livechat.mgr_flip;
        ui.set_livechat_mgr_seed("".into());
        ui.set_livechat_mgr_flip(st.livechat.mgr_flip);
    } else if role == "agent" {
        st.livechat.agt_flip = !st.livechat.agt_flip;
        ui.set_livechat_agt_seed("".into());
        ui.set_livechat_agt_flip(st.livechat.agt_flip);
    }
}

pub fn query_user(ui: &App, state: &Shared, role: &str, term: &str) {
    if role != "manager" && role != "agent" {
        return;
    }
    let gen = {
        let mut st = state.borrow_mut();
        st.livechat.suggest_gen = st.livechat.suggest_gen.wrapping_add(1);
        st.livechat.suggests.clear();
        st.livechat.suggest_ready = false;
        st.livechat.suggest_index = 0;
        if term.is_empty() {
            st.livechat.suggest_kind.clear();
        } else {
            st.livechat.suggest_kind = role.to_string();
        }
        st.livechat.suggest_gen
    };
    if term.is_empty() {
        paint_catalog(ui, state);
        return;
    }
    let Some(session) = session(state) else {
        return;
    };
    let exceptions = {
        let st = state.borrow();
        let docs = if role == "manager" {
            &st.livechat.role_managers
        } else {
            &st.livechat.role_agents
        };
        role_exceptions(docs)
    };
    let role = role.to_string();
    let term = term.to_string();
    paint_catalog(ui, state);
    background(
        move || UserSuggestLoad {
            gen,
            role,
            users: session
                .user_autocomplete(&term, &exceptions)
                .map_err(|err| err.to_string()),
        },
        on_suggests,
    );
}

struct UserSuggestLoad {
    gen: u64,
    role: String,
    users: Result<Vec<Value>, String>,
}

fn on_suggests(ui: &App, state: &Shared, loaded: UserSuggestLoad) {
    if state.borrow().livechat.suggest_gen != loaded.gen
        || state.borrow().livechat.suggest_kind != loaded.role
    {
        return;
    }
    match loaded.users {
        Ok(users) => {
            let mut st = state.borrow_mut();
            st.livechat.suggests = users;
            st.livechat.suggest_ready = true;
            st.livechat.suggest_index = 0;
        }
        Err(err) => {
            let mut st = state.borrow_mut();
            st.livechat.suggests.clear();
            st.livechat.suggest_ready = false;
            notice(ui, t(&st.lang, &err));
        }
    }
    paint_catalog(ui, state);
}

pub fn pick_user(ui: &App, state: &Shared, username: &str) {
    let role = state.borrow().livechat.suggest_kind.clone();
    if username.is_empty() || (role != "manager" && role != "agent") {
        return;
    }
    {
        let mut st = state.borrow_mut();
        if role == "manager" {
            st.livechat.mgr_flip = !st.livechat.mgr_flip;
            ui.set_livechat_mgr_seed(username.into());
            ui.set_livechat_mgr_flip(st.livechat.mgr_flip);
        } else {
            st.livechat.agt_flip = !st.livechat.agt_flip;
            ui.set_livechat_agt_seed(username.into());
            ui.set_livechat_agt_flip(st.livechat.agt_flip);
        }
    }
    clear_suggests(ui, state);
}

pub fn move_suggest(ui: &App, state: &Shared, delta: i32) {
    let len = user_suggests(&state.borrow().livechat.suggests).len() as i32;
    if len == 0 {
        return;
    }
    let mut index = state.borrow().livechat.suggest_index + delta;
    if index < 0 {
        index = len - 1;
    } else if index >= len {
        index = 0;
    }
    state.borrow_mut().livechat.suggest_index = index;
    ui.set_livechat_suggest_index(index);
}

pub fn clear_suggests(ui: &App, state: &Shared) {
    {
        let mut st = state.borrow_mut();
        st.livechat.suggests.clear();
        st.livechat.suggest_kind.clear();
        st.livechat.suggest_ready = false;
        st.livechat.suggest_index = 0;
        st.livechat.suggest_gen = st.livechat.suggest_gen.wrapping_add(1);
    }
    if state.borrow().livechat.catalog == "users" {
        paint_catalog(ui, state);
    }
}

fn catalog_title(page: &str, route_id: &str) -> &'static str {
    match page {
        "departments" => "Departments",
        "department" if route_id.is_empty() => "New_Department",
        "department" => "Edit_Department",
        "fields" => "Custom_Fields",
        "field" if route_id.is_empty() => "New_Custom_Field",
        "field" => "Edit_Custom_Field",
        "triggers" => "Triggers",
        "trigger" if route_id.is_empty() => "New_Trigger",
        "trigger" => "Edit_Trigger",
        "users" => "Livechat_Users",
        "installation" => "Installation",
        "appearance" => "Appearance",
        "office" => "Office_Hours",
        "webhooks" => "Webhooks",
        "facebook" => "Facebook Messenger",
        "analytics" => "Analytics",
        "monitor" => "Real_Time_Monitoring",
        "dashboard" => "Livechat_Dashboard",
        _ => "",
    }
}

pub fn paint_catalog(ui: &App, state: &Shared) {
    let st = state.borrow();
    let lang = st.lang.clone();
    let page = st.livechat.catalog.clone();
    ui.set_livechat_manager(page.clone().into());
    ui.set_livechat_manager_allowed(st.livechat.catalog_allowed);
    ui.set_livechat_manager_loading(st.livechat.catalog_loading);
    ui.set_livechat_manager_saving(st.livechat.catalog_saving);
    ui.set_livechat_manager_title(t(&lang, catalog_title(&page, &st.livechat.route_id)).into());
    let heading = if page == "dashboard" {
        dashboard_heading(st.livechat.catalog_allowed).unwrap_or("")
    } else {
        ""
    };
    ui.set_livechat_dashboard_heading(heading.into());
    ui.set_livechat_agent_flip(st.livechat.agent_flip);
    let dept_rows = department_rows(&st.livechat.dept_docs)
        .into_iter()
        .map(|row| LivechatDeptRow {
            id: row.id.into(),
            name: row.name.into(),
            description: row.description.into(),
            agents: row.agents.into(),
            enabled: t(&lang, row.enabled).into(),
            registration: t(&lang, row.registration).into(),
        })
        .collect::<Vec<_>>();
    ui.set_livechat_dept_rows(crate::model(dept_rows));
    let field_rows = custom_field_rows(&st.livechat.field_docs)
        .into_iter()
        .map(|row| LivechatFieldRow {
            id: row.id.into(),
            label: row.label.into(),
            scope: row.scope.into(),
            visibility: row.visibility.into(),
        })
        .collect::<Vec<_>>();
    ui.set_livechat_field_rows(crate::model(field_rows));
    let agents = st
        .livechat
        .catalog_agents
        .iter()
        .map(|agent| LivechatAgentEdit {
            id: text(agent, "agentId").into(),
            username: text(agent, "username").into(),
            count: text(agent, "count").into(),
            order: text(agent, "order").into(),
        })
        .collect::<Vec<_>>();
    ui.set_livechat_selected_agents(crate::model(agents));
    let available = available_agents(&st.livechat.catalog_users, &st.livechat.catalog_agents)
        .into_iter()
        .map(|agent| LivechatChoice {
            id: agent.id.into(),
            label: agent.username.into(),
        })
        .collect::<Vec<_>>();
    ui.set_livechat_available_agents(crate::model(available));
    ui.set_livechat_field_locked(st.livechat.field_locked);
    let trigger_rows = trigger_rows(&st.livechat.trigger_docs)
        .into_iter()
        .map(|row| LivechatTriggerRow {
            id: row.id.into(),
            name: row.name.into(),
            description: row.description.into(),
            enabled: t(&lang, row.enabled).into(),
        })
        .collect::<Vec<_>>();
    ui.set_livechat_trigger_rows(crate::model(trigger_rows));
    let managers = people_rows(&st, &st.livechat.role_managers);
    let agents = people_rows(&st, &st.livechat.role_agents);
    ui.set_livechat_role_managers(crate::model(managers));
    ui.set_livechat_role_agents(crate::model(agents));
    let suggests = user_suggests(&st.livechat.suggests)
        .into_iter()
        .map(|row| LivechatSuggestRow {
            username: row.username.into(),
            name: row.name.into(),
            status: row.status.into(),
        })
        .collect::<Vec<_>>();
    ui.set_livechat_suggests(crate::model(suggests));
    ui.set_livechat_suggest_kind(st.livechat.suggest_kind.clone().into());
    ui.set_livechat_suggest_ready(st.livechat.suggest_ready);
    ui.set_livechat_suggest_index(st.livechat.suggest_index);
    ui.set_livechat_user_manager_saving(st.livechat.manager_saving);
    ui.set_livechat_agent_saving(st.livechat.agent_saving);
    ui.set_livechat_queue_disabled(st.livechat.queue_sender_off);
    if st.livechat.seed_form {
        ui.set_livechat_dept_enabled(st.livechat.dept_enabled.clone().into());
        ui.set_livechat_dept_name(st.livechat.dept_name.clone().into());
        ui.set_livechat_dept_description(st.livechat.dept_description.clone().into());
        ui.set_livechat_dept_show(st.livechat.dept_show.clone().into());
        ui.set_livechat_field_name(st.livechat.field_name.clone().into());
        ui.set_livechat_field_label(st.livechat.field_label.clone().into());
        ui.set_livechat_field_scope(st.livechat.field_scope.clone().into());
        ui.set_livechat_field_visibility(st.livechat.field_visibility.clone().into());
        ui.set_livechat_trigger_enabled(radio_choice(st.livechat.trigger_form.enabled).into());
        ui.set_livechat_trigger_run(st.livechat.trigger_form.run_once.clone().into());
        ui.set_livechat_trigger_name(st.livechat.trigger_form.name.clone().into());
        ui.set_livechat_trigger_description(st.livechat.trigger_form.description.clone().into());
        let conditions = st
            .livechat
            .trigger_form
            .conditions
            .iter()
            .map(|part| LivechatCondition {
                name: part.name.clone().into(),
                value: part.visible_value().into(),
            })
            .collect::<Vec<_>>();
        ui.set_livechat_conditions(crate::model(conditions));
        let actions = st
            .livechat
            .trigger_form
            .actions
            .iter()
            .map(|part| LivechatAction {
                sender: part.sender.clone().into(),
                agent_name: part.agent_name.clone().into(),
                message: part.message.clone().into(),
            })
            .collect::<Vec<_>>();
        ui.set_livechat_actions(crate::model(actions));
        let saved = &st.livechat.appearance_saved;
        ui.set_livechat_appearance_seed(LivechatAppearanceSeed {
            title: saved.title.clone().into(),
            color: saved.color.clone().into(),
            show_email: bool_seed(saved.show_agent_email).into(),
            offline_form: bool_seed(saved.display_offline_form).into(),
            unavailable: saved.offline_unavailable.clone().into(),
            offline_message: saved.offline_message.clone().into(),
            offline_success: saved.offline_success.clone().into(),
            offline_title: saved.offline_title.clone().into(),
            offline_color: saved.offline_color.clone().into(),
            email: saved.email.clone().into(),
            finished: saved.finished.clone().into(),
            registration: bool_seed(saved.registration).into(),
            name_field: bool_seed(saved.name_field).into(),
            email_field: bool_seed(saved.email_field).into(),
            registration_message: saved.registration_message.clone().into(),
        });
        let days = office_rows(&st.livechat.office_days)
            .into_iter()
            .map(|day| LivechatDay {
                key: day.day.clone().into(),
                name: t(&lang, &day.day).into(),
                open: day.open,
                start: day.start.into(),
                finish: day.finish.into(),
            })
            .collect::<Vec<_>>();
        ui.set_livechat_days(crate::model(days));
        ui.set_livechat_office_enabled(st.livechat.office_enabled.clone().into());
        ui.set_livechat_preview_time(st.livechat.preview_time.clone().into());
    }
    ui.set_livechat_form_flip(st.livechat.form_flip);
    paint_desk(ui, &st);
    ui.set_livechat_script(st.livechat.script.clone().into());
    ui.set_livechat_notice(LivechatNotice {
        before: st.livechat.notice_before.clone().into(),
        bold: st.livechat.notice_bold.clone().into(),
        after: st.livechat.notice_after.clone().into(),
    });
    let users_page = st.livechat.catalog == "users";
    drop(st);
    state.borrow_mut().livechat.seed_form = false;
    if users_page {
        view::fetch_avatars(state);
    }
}

fn people_rows(st: &crate::State, docs: &[Value]) -> Vec<LivechatPersonRow> {
    livechat_people(docs)
        .into_iter()
        .map(|person| LivechatPersonRow {
            id: person.id.into(),
            username: person.username.clone().into(),
            name: person.name.into(),
            email: person.email.into(),
            status: person.status.into(),
            avatar: crate::avatar::data(
                &person.username,
                st.avatars
                    .get(&person.username)
                    .and_then(|image| image.as_ref()),
            ),
        })
        .collect()
}

pub fn apply_filter(
    ui: &App,
    state: &Shared,
    name: &str,
    agent: &str,
    status: &str,
    from: &str,
    to: &str,
) {
    let lang = state.borrow().lang.clone();
    {
        let mut st = state.borrow_mut();
        st.livechat.filter = RoomFilter {
            name: name.to_string(),
            agent: agent.to_string(),
            status: status.to_string(),
            from: filter_midnight(&lang, from),
            to: filter_midnight(&lang, to),
        };
        st.livechat.limit = CHAT_PAGE;
        st.livechat.loading = true;
        st.livechat.gen = st.livechat.gen.wrapping_add(1);
    }
    paint_chats(ui, state);
    load_chats(ui, state);
}

pub fn load_more(ui: &App, state: &Shared) {
    {
        let mut st = state.borrow_mut();
        st.livechat.limit = next_chat_limit(st.livechat.limit);
        st.livechat.loading = true;
        st.livechat.gen = st.livechat.gen.wrapping_add(1);
    }
    load_chats(ui, state);
}

fn load_chats(ui: &App, state: &Shared) {
    let Some(session) = session(state) else {
        state.borrow_mut().livechat.loading = false;
        paint_chats(ui, state);
        return;
    };
    let st = state.borrow();
    if !st.livechat.allowed {
        return;
    }
    let filter = st.livechat.filter.clone();
    let limit = st.livechat.limit;
    let gen = st.livechat.gen;
    drop(st);
    background(
        move || PageLoad {
            gen,
            page: fetch_chats(&session, &filter, limit),
        },
        on_chats,
    );
}

fn on_chats(ui: &App, state: &Shared, loaded: PageLoad) {
    let PageLoad { gen, page: result } = loaded;
    if state.borrow().livechat.gen != gen {
        return;
    }
    match result {
        Ok((rooms, agents)) => {
            let mut st = state.borrow_mut();
            st.livechat.rooms = rooms;
            st.livechat.agents = agents;
            st.livechat.loading = false;
        }
        Err(err) => {
            state.borrow_mut().livechat.loading = false;
            notice(ui, t(&state.borrow().lang, &err));
        }
    }
    paint_chats(ui, state);
}

fn fetch_chats(session: &Rc0743Session, filter: &RoomFilter, limit: i64) -> DocPage {
    let rooms = session
        .subscribe("livechat:rooms", rooms_params(filter, 0, limit))
        .map_err(|err| err.to_string())?;
    let agents = session
        .subscribe("livechat:agents", json!([]))
        .map_err(|err| err.to_string())?;
    Ok((rooms, agents))
}

pub fn open_chat(ui: &App, state: &Shared, id: &str) {
    let doc = state
        .borrow()
        .livechat
        .rooms
        .iter()
        .find(|doc| doc.get("_id").and_then(|value| value.as_str()) == Some(id))
        .cloned();
    if let Some(doc) = doc {
        adopt_chat(state, &doc);
    }
    state.borrow_mut().livechat.chats = false;
    state.borrow_mut().livechat.catalog.clear();
    ui.set_livechat_chats(false);
    ui.set_livechat_manager("".into());
    open_room(ui, state, id.to_string());
}

fn adopt_chat(state: &Shared, doc: &Value) {
    let id = doc
        .get("_id")
        .and_then(|value| value.as_str())
        .unwrap_or("")
        .to_string();
    if id.is_empty() {
        return;
    }
    let mut st = state.borrow_mut();
    if st.rooms.iter().any(|room| room.id == id) {
        return;
    }
    let name = ["fname", "name", "label"]
        .iter()
        .find_map(|key| {
            doc.get(*key)
                .and_then(|value| value.as_str())
                .filter(|text| !text.is_empty())
                .map(str::to_string)
        })
        .unwrap_or_default();
    st.rooms.push(Room {
        id,
        kind: "l".into(),
        name: name.clone(),
        topic: room_topic(doc),
        unread: 0,
        alert: false,
        favorite: false,
        open: false,
        last_message: String::new(),
        users_count: 0,
        sub: json!({ "rid": doc.get("_id").cloned().unwrap_or(Value::Null), "name": name, "t": "l" }),
        room: doc.clone(),
    });
}

pub fn ask_remove(ui: &App, state: &Shared, id: &str) {
    let lang = state.borrow().lang.clone();
    show_modal(
        ui,
        state,
        "livechat-remove",
        &t(&lang, "Are_you_sure"),
        "",
        &t(&lang, "Yes"),
        &t(&lang, "Cancel"),
        true,
        false,
        "",
    );
    state.borrow_mut().confirm = Some(("livechat-remove".into(), id.to_string()));
}

pub fn remove_chat(_ui: &App, state: &Shared, id: &str) {
    let Some(session) = session(state) else {
        return;
    };
    let id = id.to_string();
    background(
        move || {
            session
                .call("livechat:removeRoom", remove_room_params(&id))
                .map(|_| id)
                .map_err(|err| err.to_string())
        },
        |ui, state, result| match result {
            Ok(id) => {
                state.borrow_mut().livechat.rooms.retain(|doc| {
                    doc.get("_id").and_then(|value| value.as_str()) != Some(id.as_str())
                });
                let lang = state.borrow().lang.clone();
                notice(
                    ui,
                    format!(
                        "{} {}",
                        t(&lang, "Deleted"),
                        t(&lang, "Room_has_been_deleted")
                    ),
                );
                paint_chats(ui, state);
            }
            Err(err) => notice(ui, t(&state.borrow().lang, &err)),
        },
    );
}

pub fn paint_nav(ui: &App, state: &Shared) {
    let st = state.borrow();
    let lang = st.lang.as_str();
    let chats = st.livechat.chats;
    let page = st.livechat.catalog.clone();
    ui.set_livechat_nav(st.livechat.nav);
    ui.set_livechat_manager(page.clone().into());
    let items = manager_links()
        .iter()
        .map(|link| LivechatNavItem {
            id: link.id.into(),
            label: t(lang, link.label).into(),
            on: manager_link_on(link.id, chats, &page),
        })
        .collect::<Vec<_>>();
    ui.set_livechat_nav_items(crate::model(items));
}

pub fn paint_chats(ui: &App, state: &Shared) {
    let st = state.borrow();
    let lang = st.lang.clone();
    let now = chrono::Local::now().timestamp_millis();
    let rows = current_chats(&st.livechat.rooms, st.livechat.can_remove)
        .into_iter()
        .map(|row| LivechatChatRow {
            id: row.id.into(),
            name: row.name.into(),
            agent: row.agent.into(),
            started: stamp(&lang, row.started_ms.unwrap_or(now)).into(),
            last: stamp(&lang, row.last_ms.unwrap_or(now)).into(),
            status: t(&lang, status_key(row.open)).into(),
            remove: row.remove,
        })
        .collect::<Vec<_>>();
    let mut agent_docs = st.livechat.agents.clone();
    agent_docs.sort_by(|left, right| {
        text(left, "name")
            .cmp(&text(right, "name"))
            .then(text(left, "username").cmp(&text(right, "username")))
            .then(text(left, "_id").cmp(&text(right, "_id")))
    });
    let agents = agent_docs
        .iter()
        .map(|agent| LivechatChoice {
            id: text(agent, "_id").into(),
            label: text(agent, "username").into(),
        })
        .collect::<Vec<_>>();
    ui.set_livechat_chats(st.livechat.chats);
    ui.set_livechat_allowed(st.livechat.allowed);
    ui.set_livechat_loading(st.livechat.loading);
    ui.set_livechat_rows(crate::model(rows));
    ui.set_livechat_agents(crate::model(agents));
}

fn stamp(lang: &str, ms: i64) -> String {
    let Some(time) = chrono::DateTime::from_timestamp_millis(ms) else {
        return String::new();
    };
    i18n::receipt_stamp(lang, &time.to_rfc3339())
}

pub fn paint_visitor(ui: &App, state: &Shared) {
    let st = state.borrow();
    let lang = st.lang.clone();
    let Some(room) = st.room().cloned() else {
        return;
    };
    let face = visitor_face(&st.livechat.visitor, &room.room);
    let heading = if !face.name.is_empty() {
        face.name.clone()
    } else {
        face.username.clone()
    };
    let secondary = if !face.name.is_empty() {
        face.username.clone()
    } else {
        String::new()
    };
    let mut lines = Vec::new();
    if !face.utc.is_empty() {
        lines.push(line("clock", format!(" (UTC {})", face.utc), "", false));
    }
    for mail in &face.emails {
        lines.push(line("mail", mail.address.clone(), "", mail.verified));
    }
    for phone in &face.phones {
        lines.push(line("phone", phone.clone(), "", false));
    }
    if face.show_login {
        let created = face
            .created_ms
            .map(|ms| stamp(&lang, ms))
            .unwrap_or_default();
        let last = face
            .last_login_ms
            .map(|ms| stamp(&lang, ms))
            .unwrap_or_default();
        lines.push(line(
            "calendar",
            format!("{}: {created}", t(&lang, "Created_at")),
            "",
            false,
        ));
        lines.push(line(
            "calendar",
            format!("{}: {last}", t(&lang, "Last_login")),
            "",
            false,
        ));
    }
    if !face.ip.is_empty() {
        lines.push(line("laptop", face.ip.clone(), "", false));
    }
    if !face.os.is_empty() {
        lines.push(line(&face.os_icon, face.os.clone(), "", false));
    }
    if !face.browser.is_empty() {
        lines.push(line(&face.browser_icon, face.browser.clone(), "", false));
    }
    let mut room_lines = Vec::new();
    let facebook = room_facebook(&room.room);
    if !facebook.is_empty() {
        room_lines.push(line(
            "facebook",
            format!("{}: {facebook}", t(&lang, "Facebook_Page")),
            "",
            false,
        ));
    }
    if room_sms(&room.room) {
        room_lines.push(line("mobile", t(&lang, "SMS_Enabled"), "", false));
    }
    let topic = room_topic(&room.room);
    if !topic.is_empty() {
        room_lines.push(line(
            "",
            format!("{}: {topic}", t(&lang, "Topic")),
            "",
            false,
        ));
    }
    let tags = room_tags(&room.room);
    if !tags.is_empty() {
        room_lines.push(line("", format!("Tags: {tags}"), "", false));
    }
    let custom = custom_rows(&st.livechat.visitor, &room.room, &st.livechat.fields);
    let custom_lines = custom
        .iter()
        .flatten()
        .map(|row| line("", format!("{}: {}", row.label, row.value), "", false))
        .collect::<Vec<_>>();
    let pages = navigation_pages(&st.livechat.pages, &room.id)
        .into_iter()
        .map(|page| VisitorPage {
            title: if page.title.is_empty() {
                t(&lang, "Empty_title").into()
            } else {
                page.title.into()
            },
            href: page.href.into(),
            when: page
                .ts_ms
                .map(|ms| stamp(&lang, ms))
                .unwrap_or_default()
                .into(),
        })
        .collect::<Vec<_>>();
    let departments = enabled_departments(&st.livechat.departments);
    let department_label = departments
        .iter()
        .find(|department| text(department, "_id") == st.livechat.department_id)
        .map(|department| text(department, "name"))
        .unwrap_or_default();
    let user_label = st
        .livechat
        .forward_agents
        .iter()
        .find(|agent| text(agent, "_id") == st.livechat.user_id)
        .map(agent_label)
        .unwrap_or_default();
    let data = VisitorData {
        mode: st.livechat.mode.clone().into(),
        heading: heading.into(),
        secondary: secondary.into(),
        status: face.status.into(),
        lines: crate::model(lines),
        room_lines: crate::model(room_lines),
        show_buttons: can_see_buttons(
            has_role(&st, "livechat-manager"),
            has_subscription(&room.sub),
        ),
        room_open: sends_messages(room.room.get("open")),
        guest_pool: guest_pool(&st.setting_str("Livechat_Routing_Method", "")),
        show_custom: custom.is_some(),
        custom: crate::model(custom_lines),
        nav_loading: !st.livechat.pages_ready,
        pages: crate::model(pages),
        has_departments: !departments.is_empty(),
        departments: crate::model(
            departments
                .iter()
                .map(|department| LivechatChoice {
                    id: text(department, "_id").into(),
                    label: text(department, "name").into(),
                })
                .collect(),
        ),
        agents: crate::model(
            st.livechat
                .forward_agents
                .iter()
                .map(|agent| LivechatChoice {
                    id: text(agent, "_id").into(),
                    label: agent_label(agent).into(),
                })
                .collect(),
        ),
        department_label: department_label.into(),
        user_label: user_label.into(),
        visitor_name: face.username.into(),
    };
    let seed = st.livechat.seed.clone();
    let edit_gen = st.livechat.edit_gen;
    drop(st);
    ui.set_visitor_data(data);
    ui.set_visitor_edit_gen(edit_gen);
    ui.set_visitor_seed_name(seed.name.into());
    ui.set_visitor_seed_email(seed.email.into());
    ui.set_visitor_seed_phone(seed.phone.into());
    ui.set_visitor_seed_topic(seed.topic.into());
    ui.set_visitor_seed_tags(seed.tags.into());
}

fn line(icon: &str, text: String, href: &str, verified: bool) -> VisitorLine {
    VisitorLine {
        glyph: glyph(icon).into(),
        text: text.into(),
        href: href.into(),
        verified,
    }
}

fn glyph(icon: &str) -> &'static str {
    match icon {
        "apple" => "\u{e91b}",
        "windows" => "\u{e942}",
        "linux" => "\u{e931}",
        "android" => "\u{e919}",
        "chrome" => ",",
        "firefox" => "r",
        "opera" => "-",
        "ie" => "/",
        "clock" => "\u{e842}",
        "mail" => "4",
        "phone" => "\u{e82f}",
        "calendar" => "\u{e838}",
        "laptop" => "\u{e891}",
        "facebook" => "\u{e924}",
        "mobile" => "\u{e893}",
        "ok" => "O",
        "edit" => "\u{e80e}",
        "download" => "\u{e85a}",
        "forward" => "\u{e804}",
        "ccw" => "\u{e876}",
        "trash" => "\u{e822}",
        _ => "",
    }
}

pub fn load_visitor(ui: &App, state: &Shared) {
    let Some(session) = session(state) else {
        return;
    };
    let Some(room_id) = state.borrow().room().map(|room| room.id.clone()) else {
        return;
    };
    let gen = {
        let mut st = state.borrow_mut();
        st.livechat.mode.clear();
        st.livechat.visitor = Value::Null;
        st.livechat.fields.clear();
        st.livechat.pages.clear();
        st.livechat.pages_ready = false;
        st.livechat.visitor_gen = st.livechat.visitor_gen.wrapping_add(1);
        st.livechat.visitor_gen
    };
    paint_visitor(ui, state);
    background(move || (gen, fetch_visitor(&session, &room_id)), on_visitor);
}

fn on_visitor(ui: &App, state: &Shared, (gen, result): (u64, Result<VisitorBundle, String>)) {
    if state.borrow().livechat.visitor_gen != gen || state.borrow().flex != "visitor-info" {
        return;
    }
    match result {
        Ok(bundle) => {
            let mut st = state.borrow_mut();
            st.livechat.visitor = bundle.visitor;
            st.livechat.fields = bundle.fields;
            st.livechat.pages = bundle.pages;
            st.livechat.pages_ready = true;
        }
        Err(err) => {
            state.borrow_mut().livechat.pages_ready = true;
            notice(ui, t(&state.borrow().lang, &err));
        }
    }
    paint_visitor(ui, state);
    view::flex(ui, state);
}

struct VisitorBundle {
    visitor: Value,
    fields: Vec<Value>,
    pages: Vec<Value>,
}

fn fetch_visitor(session: &Rc0743Session, room_id: &str) -> Result<VisitorBundle, String> {
    let visitors = session
        .subscribe("livechat:visitorInfo", visitor_params(room_id))
        .map_err(|err| err.to_string())?;
    let pages = session
        .subscribe("livechat:visitorPageVisited", visitor_params(room_id))
        .map_err(|err| err.to_string())?;
    let fields = session
        .call("livechat:getCustomFields", json!([]))
        .map_err(|err| err.to_string())?;
    let fields = fields.as_array().cloned().unwrap_or_default();
    Ok(VisitorBundle {
        visitor: visitors.into_iter().next().unwrap_or(Value::Null),
        fields,
        pages,
    })
}

pub fn visitor_action(ui: &App, state: &Shared, action: &str) {
    match action {
        "edit" => begin_edit(ui, state),
        "cancel" => {
            state.borrow_mut().livechat.mode.clear();
            paint_visitor(ui, state);
        }
        "close" => ask_close(ui, state),
        "forward" => begin_forward(ui, state),
        "forward-send" => send_forward(ui, state),
        "return" => ask_return(ui, state),
        _ => {}
    }
}

fn begin_edit(ui: &App, state: &Shared) {
    let (visitor, room) = {
        let st = state.borrow();
        let Some(room) = st.room().cloned() else {
            return;
        };
        (st.livechat.visitor.clone(), room.room.clone())
    };
    let mut st = state.borrow_mut();
    st.livechat.seed = edit_seed(&visitor, &room);
    st.livechat.edit_gen = st.livechat.edit_gen.wrapping_add(1);
    st.livechat.mode = "edit".into();
    drop(st);
    paint_visitor(ui, state);
}

pub fn save_edit(
    ui: &App,
    state: &Shared,
    name: &str,
    email: &str,
    phone: &str,
    topic: &str,
    tags: &str,
) {
    let (guest_id, room_id) = {
        let st = state.borrow();
        let guest_id = st
            .livechat
            .visitor
            .get("_id")
            .and_then(|value| value.as_str())
            .unwrap_or("")
            .to_string();
        let room_id = st.room().map(|room| room.id.clone()).unwrap_or_default();
        (guest_id, room_id)
    };
    state.borrow_mut().livechat.mode.clear();
    paint_visitor(ui, state);
    if guest_id.is_empty() || room_id.is_empty() {
        return;
    }
    let Some(session) = session(state) else {
        return;
    };
    let seed = EditSeed {
        name: name.to_string(),
        email: email.to_string(),
        phone: phone.to_string(),
        topic: topic.to_string(),
        tags: tags.to_string(),
    };
    background(
        move || {
            session
                .call(
                    "livechat:saveInfo",
                    save_info_params(&guest_id, &room_id, &seed),
                )
                .map_err(|err| err.to_string())
        },
        |ui, state, result| match result {
            Ok(_) => notice(ui, t(&state.borrow().lang, "Saved")),
            Err(err) => notice(ui, t(&state.borrow().lang, &err)),
        },
    );
}

fn ask_close(ui: &App, state: &Shared) {
    let (lang, id) = {
        let st = state.borrow();
        let id = st.room().map(|room| room.id.clone()).unwrap_or_default();
        (st.lang.clone(), id)
    };
    if id.is_empty() {
        return;
    }
    show_modal(
        ui,
        state,
        "livechat-close",
        &t(&lang, "Closing_chat"),
        "",
        &t(&lang, "Send"),
        &t(&lang, "Cancel"),
        false,
        true,
        "",
    );
    ui.set_modal_placeholder(t(&lang, "Please_add_a_comment").into());
    state.borrow_mut().confirm = Some(("livechat-close".into(), id));
}

pub fn submit_close(ui: &App, state: &Shared, room_id: &str, comment: &str) -> bool {
    let lang = state.borrow().lang.clone();
    if let Some(key) = close_comment_error(comment) {
        show_modal(
            ui,
            state,
            "livechat-close",
            &t(&lang, "Closing_chat"),
            &t(&lang, key),
            &t(&lang, "Send"),
            &t(&lang, "Cancel"),
            false,
            true,
            "",
        );
        ui.set_modal_placeholder(t(&lang, "Please_add_a_comment").into());
        ui.set_modal_input(comment.into());
        state.borrow_mut().confirm = Some(("livechat-close".into(), room_id.to_string()));
        return false;
    }
    let Some(session) = session(state) else {
        return true;
    };
    let room_id = room_id.to_string();
    let comment = comment.to_string();
    background(
        move || {
            session
                .call("livechat:closeRoom", close_room_params(&room_id, &comment))
                .map(|_| room_id)
                .map_err(|err| err.to_string())
        },
        |ui, state, result| match result {
            Ok(room_id) => {
                mark_closed(state, &room_id);
                notice(ui, t(&state.borrow().lang, "Chat_closed_successfully"));
                view::header(ui, state);
                if state.borrow().flex == "visitor-info" {
                    paint_visitor(ui, state);
                }
                if state.borrow().livechat.chats {
                    paint_chats(ui, state);
                }
            }
            Err(err) => notice(ui, t(&state.borrow().lang, &err)),
        },
    );
    true
}

fn mark_closed(state: &Shared, room_id: &str) {
    let mut st = state.borrow_mut();
    if let Some(room) = st.rooms.iter_mut().find(|room| room.id == room_id) {
        if let Some(obj) = room.room.as_object_mut() {
            obj.insert("open".into(), json!(false));
        }
    }
    for doc in &mut st.livechat.rooms {
        if doc.get("_id").and_then(|value| value.as_str()) == Some(room_id) {
            if let Some(obj) = doc.as_object_mut() {
                obj.insert("open".into(), json!(false));
            }
        }
    }
}

fn begin_forward(ui: &App, state: &Shared) {
    state.borrow_mut().livechat.mode = "forward".into();
    state.borrow_mut().livechat.department_id.clear();
    state.borrow_mut().livechat.user_id.clear();
    paint_visitor(ui, state);
    let Some(session) = session(state) else {
        return;
    };
    let my_id = state
        .borrow()
        .me
        .get("_id")
        .and_then(|value| value.as_str())
        .unwrap_or("")
        .to_string();
    let gen = state.borrow().livechat.visitor_gen;
    background(
        move || PageLoad {
            gen,
            page: fetch_forward(&session, &my_id),
        },
        on_forward,
    );
}

fn on_forward(ui: &App, state: &Shared, loaded: PageLoad) {
    let PageLoad { gen, page: result } = loaded;
    if state.borrow().livechat.visitor_gen != gen || state.borrow().livechat.mode != "forward" {
        return;
    }
    if let Ok((departments, agents)) = result {
        let mut st = state.borrow_mut();
        st.livechat.departments = departments;
        st.livechat.forward_agents = agents;
    }
    paint_visitor(ui, state);
}

fn fetch_forward(session: &Rc0743Session, my_id: &str) -> DocPage {
    let departments = session
        .subscribe("livechat:departments", json!([]))
        .map_err(|err| err.to_string())?;
    let agents = session
        .subscribe("livechat:agents", json!([]))
        .map_err(|err| err.to_string())?;
    Ok((departments, forward_agents(&agents, my_id)))
}

pub fn pick_forward(ui: &App, state: &Shared, kind: &str, id: &str) {
    let mut st = state.borrow_mut();
    if kind == "department" {
        st.livechat.department_id = id.to_string();
        if !id.is_empty() {
            st.livechat.user_id.clear();
        }
    } else if kind == "user" {
        st.livechat.user_id = id.to_string();
        if !id.is_empty() {
            st.livechat.department_id.clear();
        }
    }
    drop(st);
    paint_visitor(ui, state);
}

fn send_forward(_ui: &App, state: &Shared) {
    let (room_id, user_id, department_id) = {
        let st = state.borrow();
        let room_id = st.room().map(|room| room.id.clone()).unwrap_or_default();
        (
            room_id,
            st.livechat.user_id.clone(),
            st.livechat.department_id.clone(),
        )
    };
    if room_id.is_empty() {
        return;
    }
    let Some(session) = session(state) else {
        return;
    };
    background(
        move || {
            session
                .call(
                    "livechat:transfer",
                    transfer_params(&room_id, &user_id, &department_id),
                )
                .map_err(|err| err.to_string())
        },
        |ui, state, result| match result {
            Ok(value) if value.as_bool() != Some(false) && !value.is_null() => {
                notice(ui, t(&state.borrow().lang, "Transferred"));
                go_home(ui, state);
            }
            Ok(_) => notice(
                ui,
                t(&state.borrow().lang, "No_available_agents_to_transfer"),
            ),
            Err(err) => notice(ui, t(&state.borrow().lang, &err)),
        },
    );
}

fn ask_return(ui: &App, state: &Shared) {
    let (lang, id) = {
        let st = state.borrow();
        (
            st.lang.clone(),
            st.room().map(|room| room.id.clone()).unwrap_or_default(),
        )
    };
    show_modal(
        ui,
        state,
        "livechat-return",
        &t(&lang, "Would_you_like_to_return_the_inquiry"),
        "",
        &t(&lang, "Yes"),
        &t(&lang, "Cancel"),
        false,
        false,
        "",
    );
    state.borrow_mut().confirm = Some(("livechat-return".into(), id));
}

pub fn return_inquiry(_ui: &App, state: &Shared, room_id: &str) {
    let Some(session) = session(state) else {
        return;
    };
    let room_id = room_id.to_string();
    background(
        move || {
            session
                .call("livechat:returnAsInquiry", return_inquiry_params(&room_id))
                .map_err(|err| err.to_string())
        },
        |ui, state, result| match result {
            Ok(_) => go_home(ui, state),
            Err(err) => notice(ui, t(&state.borrow().lang, &err)),
        },
    );
}

fn go_home(ui: &App, state: &Shared) {
    {
        let mut st = state.borrow_mut();
        st.selected.clear();
        st.flex.clear();
        st.livechat.mode.clear();
        st.livechat.chats = false;
        st.livechat.queue = false;
        st.livechat.catalog.clear();
    }
    ui.set_room_open(false);
    ui.set_flex_open(false);
    ui.set_livechat_chats(false);
    ui.set_livechat_queue(false);
    ui.set_livechat_manager("".into());
    paint_nav(ui, state);
}

fn text(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(|item| item.as_str())
        .unwrap_or("")
        .to_string()
}

fn desk_now() -> zocket_protocol::Now {
    let local = chrono::Local::now();
    zocket_protocol::Now {
        year: local.year(),
        month: local.month(),
        day: local.day(),
        minute_of_day: local.hour() * 60 + local.minute(),
        offset_east: local.offset().local_minus_utc() / 60,
    }
}

fn paint_desk(ui: &App, st: &crate::State) {
    let lang = st.lang.as_str();
    let desk = &st.livechat.desk;
    ui.set_livechat_hook_url(desk.hook.url.clone().into());
    ui.set_livechat_hook_token(desk.hook.token.clone().into());
    ui.set_livechat_hook_close(desk.hook.on_close);
    ui.set_livechat_hook_offline(desk.hook.on_offline);
    ui.set_livechat_hook_visitor(desk.hook.on_visitor);
    ui.set_livechat_hook_agent(desk.hook.on_agent);
    ui.set_livechat_hook_test(desk_test_on(desk));
    ui.set_livechat_fb_on(desk.fb_on);
    ui.set_livechat_fb_token(desk.fb_token);
    ui.set_livechat_fb_busy(desk.fb_busy);
    let pages = desk
        .fb_pages
        .iter()
        .map(|page| LivechatPageRow {
            id: page.id.clone().into(),
            name: page.name.clone().into(),
            on: page.subscribed,
        })
        .collect::<Vec<_>>();
    ui.set_livechat_fb_pages(crate::model(pages));
    ui.set_livechat_an_group(desk.group.clone().into());
    ui.set_livechat_an_chart(desk.chart.clone().into());
    ui.set_livechat_an_chart_label(t(lang, &desk.chart_title).into());
    let group = zocket_protocol::group_by_value(&desk.group);
    let charts = group
        .charts
        .iter()
        .map(|chart| LivechatChoice {
            id: chart.value.into(),
            label: t(lang, chart.name).into(),
        })
        .collect::<Vec<_>>();
    ui.set_livechat_an_charts(crate::model(charts));
    ui.set_livechat_an_from(zocket_protocol::format_range_day(desk.range.from, lang).into());
    ui.set_livechat_an_to(zocket_protocol::format_range_day(desk.range.to, lang).into());
    ui.set_livechat_an_from_l(zocket_protocol::format_l(desk.range.from, lang).into());
    ui.set_livechat_an_to_l(zocket_protocol::format_l(desk.range.to, lang).into());
    ui.set_livechat_an_range(desk.range.value.clone().into());
    ui.set_livechat_an_prev(zocket_protocol::show_prev(&desk.range.value));
    ui.set_livechat_an_next(zocket_protocol::show_next(&desk.range.value));
    ui.set_livechat_metrics(crate::model(metric_rows(lang, &desk.metrics)));
    ui.set_livechat_points(crate::model(point_rows(&desk.points)));
    ui.set_livechat_head_left(desk.heads.first().map(|head| t(lang, head)).unwrap_or_default().into());
    ui.set_livechat_head_right(desk.heads.get(1).map(|head| t(lang, head)).unwrap_or_default().into());
    let table = desk
        .table
        .iter()
        .map(|(name, value)| LivechatPair {
            name: name.clone().into(),
            open: value.clone().into(),
            closed: String::new().into(),
        })
        .collect::<Vec<_>>();
    ui.set_livechat_table(crate::model(table));
    let monitor = desk.monitor.clone();
    let (cards, chats, statuses, agents, depts, departments, timings, reaction, duration) =
        match monitor {
            Some(snap) => {
                let mut cards = snap.conversations.clone();
                cards.push(snap.visitors.clone());
                (
                    metric_rows(lang, &cards),
                    raw_metrics(&snap.chats),
                    raw_metrics(&snap.statuses),
                    pairs(&snap.per_agent),
                    snap.show_departments,
                    pairs(&snap.per_department),
                    metric_rows(lang, &snap.timings),
                    point_rows(&snap.reaction),
                    point_rows(&snap.duration),
                )
            }
            None => (
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Vec::new(),
                false,
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Vec::new(),
            ),
        };
    ui.set_livechat_mon_cards(crate::model(cards));
    ui.set_livechat_mon_chats(crate::model(chats));
    ui.set_livechat_mon_status(crate::model(statuses));
    ui.set_livechat_mon_agents(crate::model(agents));
    ui.set_livechat_mon_depts(depts);
    ui.set_livechat_mon_departments(crate::model(departments));
    ui.set_livechat_mon_timings(crate::model(timings));
    ui.set_livechat_mon_reaction(crate::model(reaction));
    ui.set_livechat_mon_duration(crate::model(duration));
}

fn desk_test_on(desk: &DeskState) -> bool {
    let disabled = if desk.hook_edited {
        zocket_protocol::test_disabled_edited(desk.hook.has_url, &desk.hook.url, &desk.hook_field)
    } else {
        zocket_protocol::test_disabled_saved(desk.hook.has_url, &desk.hook.url)
    };
    !disabled
}

fn metric_rows(_lang: &str, metrics: &[zocket_protocol::Metric]) -> Vec<LivechatMetric> {
    raw_metrics(metrics)
}

fn raw_metrics(metrics: &[zocket_protocol::Metric]) -> Vec<LivechatMetric> {
    metrics
        .iter()
        .map(|metric| LivechatMetric {
            title: metric.title.clone().into(),
            value: metric.value.clone().into(),
        })
        .collect()
}

fn point_rows(points: &[zocket_protocol::Point]) -> Vec<LivechatPoint> {
    points
        .iter()
        .map(|point| LivechatPoint {
            label: point.label.clone().into(),
            value: point.value.clone().into(),
            share: point.share,
        })
        .collect()
}

fn pairs(rows: &[(String, String, String)]) -> Vec<LivechatPair> {
    rows.iter()
        .map(|(name, open, closed)| LivechatPair {
            name: name.clone().into(),
            open: open.clone().into(),
            closed: closed.clone().into(),
        })
        .collect()
}

pub fn open_webhooks(ui: &App, state: &Shared) {
    let allowed = begin_catalog(state, "webhooks");
    state.borrow_mut().livechat.seed_form = true;
    show_catalog(ui, state);
    if !allowed {
        return;
    }
    let Some(session) = session(state) else {
        state.borrow_mut().livechat.catalog_loading = false;
        paint_catalog(ui, state);
        return;
    };
    let gen = state.borrow().livechat.catalog_gen;
    background(
        move || HookLoad {
            gen,
            docs: session
                .subscribe("livechat:integration", json!([]))
                .map_err(|err| err.to_string()),
        },
        on_webhooks,
    );
}

struct HookLoad {
    gen: u64,
    docs: Result<Vec<Value>, String>,
}

fn on_webhooks(ui: &App, state: &Shared, loaded: HookLoad) {
    if state.borrow().livechat.catalog_gen != loaded.gen
        || state.borrow().livechat.catalog != "webhooks"
    {
        return;
    }
    match loaded.docs {
        Ok(docs) => {
            let mut st = state.borrow_mut();
            st.livechat.desk.hook = zocket_protocol::webhook_from_docs(&docs);
            st.livechat.desk.hook_field = st.livechat.desk.hook.url.clone();
            st.livechat.desk.hook_edited = false;
            st.livechat.catalog_loading = false;
            st.livechat.seed_form = true;
            st.livechat.form_flip = !st.livechat.form_flip;
        }
        Err(err) => {
            state.borrow_mut().livechat.catalog_loading = false;
            notice(ui, t(&state.borrow().lang, &err));
        }
    }
    paint_catalog(ui, state);
}

pub fn open_facebook(ui: &App, state: &Shared) {
    let allowed = begin_catalog(state, "facebook");
    {
        let mut st = state.borrow_mut();
        st.livechat.desk.fb_on = false;
        st.livechat.desk.fb_token = false;
        st.livechat.desk.fb_pages.clear();
        st.livechat.desk.fb_busy = false;
    }
    show_catalog(ui, state);
    if !allowed {
        return;
    }
    facebook_call(ui, state, "initial", "");
}

pub fn open_analytics(ui: &App, state: &Shared) {
    let manager = begin_catalog(state, "analytics");
    let see = state.borrow().can("view-livechat-analytics");
    {
        let mut st = state.borrow_mut();
        st.livechat.catalog_allowed = manager && see;
        st.livechat.catalog_loading = manager && see;
        st.livechat.desk.range = zocket_protocol::default_range(desk_now());
        st.livechat.desk.group = "conversations".into();
        st.livechat.desk.chart = "total-conversations".into();
        st.livechat.desk.chart_title = "Total_conversations".into();
        st.livechat.desk.metrics.clear();
        st.livechat.desk.points.clear();
        st.livechat.desk.heads.clear();
        st.livechat.desk.table.clear();
    }
    show_catalog(ui, state);
    if manager && see {
        load_analytics(ui, state);
    }
}

pub fn open_monitor(ui: &App, state: &Shared) {
    let manager = begin_catalog(state, "monitor");
    let see = state.borrow().can("view-livechat-analytics");
    {
        let mut st = state.borrow_mut();
        st.livechat.catalog_allowed = manager && see;
        st.livechat.catalog_loading = manager && see;
        st.livechat.desk.monitor = None;
    }
    show_catalog(ui, state);
    if manager && see {
        load_monitor(ui, state);
    }
}

pub fn desk(ui: &App, state: &Shared, action: &str, a: &str, b: &str, c: &str) {
    match action {
        "url" => {
            let mut st = state.borrow_mut();
            if st.livechat.catalog != "webhooks" {
                return;
            }
            st.livechat.desk.hook_edited = true;
            st.livechat.desk.hook_field = a.to_string();
            let saved = st.livechat.desk.hook.url.clone();
            let has = st.livechat.desk.hook.has_url;
            let disabled = zocket_protocol::test_disabled_edited(has, &saved, a);
            drop(st);
            ui.set_livechat_hook_test(!disabled);
        }
        "reset" => {
            let mut st = state.borrow_mut();
            if st.livechat.catalog != "webhooks" {
                return;
            }
            st.livechat.desk.hook_field = st.livechat.desk.hook.url.clone();
            st.livechat.desk.hook_edited = false;
            st.livechat.seed_form = true;
            st.livechat.form_flip = !st.livechat.form_flip;
            drop(st);
            paint_catalog(ui, state);
        }
        "save" => save_webhook(ui, state, a, b, c),
        "test" => test_webhook(ui, state),
        "docs" => {
            let _ = opener::open(zocket_protocol::WEBHOOK_DOCS);
        }
        "enable" => facebook_call(ui, state, "enable", ""),
        "disable" => ask_disable_facebook(ui, state),
        "reload" => facebook_call(ui, state, "reload", ""),
        "page" => facebook_page(ui, state, a, b == "1"),
        "group" => {
            let mut st = state.borrow_mut();
            if st.livechat.catalog != "analytics" {
                return;
            }
            st.livechat.desk.group = a.to_string();
            let group = zocket_protocol::group_by_value(a);
            st.livechat.desk.chart = group.charts[0].value.to_string();
            st.livechat.desk.chart_title = group.charts[0].name.to_string();
            st.livechat.catalog_loading = true;
            drop(st);
            show_catalog(ui, state);
            load_analytics(ui, state);
        }
        "chart" => {
            let mut st = state.borrow_mut();
            if st.livechat.catalog != "analytics" {
                return;
            }
            let group = zocket_protocol::group_by_value(&st.livechat.desk.group);
            let chart = zocket_protocol::chart_by_value(group, a);
            st.livechat.desk.chart = chart.value.to_string();
            st.livechat.desk.chart_title = chart.name.to_string();
            st.livechat.catalog_loading = true;
            drop(st);
            show_catalog(ui, state);
            load_analytics(ui, state);
        }
        "shift" => {
            let order: i32 = a.parse().unwrap_or(0);
            let now = desk_now();
            let mut fault = None;
            {
                let mut st = state.borrow_mut();
                if st.livechat.catalog != "analytics" {
                    return;
                }
                match zocket_protocol::shift_range(&st.livechat.desk.range, order, now) {
                    Ok(range) => {
                        st.livechat.desk.range = range;
                        st.livechat.catalog_loading = true;
                    }
                    Err(err) => fault = Some(err),
                }
            }
            if let Some(err) = fault {
                date_fault(ui, state, err);
                return;
            }
            show_catalog(ui, state);
            load_analytics(ui, state);
        }
        "preset" => {
            let now = desk_now();
            let mut fault = None;
            {
                let mut st = state.borrow_mut();
                if st.livechat.catalog != "analytics" {
                    return;
                }
                match zocket_protocol::preset_range(a, now) {
                    Ok(range) => {
                        st.livechat.desk.range = range;
                        st.livechat.catalog_loading = true;
                    }
                    Err(err) => fault = Some(err),
                }
            }
            if let Some(err) = fault {
                date_fault(ui, state, err);
                return;
            }
            show_catalog(ui, state);
            load_analytics(ui, state);
        }
        "custom" => {
            let now = desk_now();
            let lang = state.borrow().lang.clone();
            let mut fault = None;
            {
                let mut st = state.borrow_mut();
                if st.livechat.catalog != "analytics" {
                    return;
                }
                match zocket_protocol::custom_range(a, b, &lang, now) {
                    Ok(range) => {
                        st.livechat.desk.range = range;
                        st.livechat.catalog_loading = true;
                    }
                    Err(err) => fault = Some(err),
                }
            }
            if let Some(err) = fault {
                date_fault(ui, state, err);
                return;
            }
            show_catalog(ui, state);
            load_analytics(ui, state);
        }
        _ => {}
    }
}

fn date_fault(ui: &App, state: &Shared, fault: zocket_protocol::DateFault) {
    let lang = state.borrow().lang.clone();
    notice(
        ui,
        format!(
            "{}: {}",
            t(&lang, fault.title_key()),
            t(&lang, fault.message_key())
        ),
    );
}

fn save_webhook(ui: &App, state: &Shared, url: &str, token: &str, flags: &str) {
    if state.borrow().livechat.catalog != "webhooks" {
        return;
    }
    let chars: Vec<char> = flags.chars().collect();
    let on_close = chars.first().copied() == Some('1');
    let on_offline = chars.get(1).copied() == Some('1');
    let on_visitor = chars.get(2).copied() == Some('1');
    let on_agent = chars.get(3).copied() == Some('1');
    let params = zocket_protocol::webhook_save_params(url, token, on_close, on_offline, on_visitor, on_agent);
    state.borrow_mut().livechat.catalog_saving = true;
    paint_catalog(ui, state);
    let Some(session) = session(state) else {
        state.borrow_mut().livechat.catalog_saving = false;
        paint_catalog(ui, state);
        return;
    };
    let gen = state.borrow().livechat.catalog_gen;
    let url = url.trim().to_string();
    let token = token.trim().to_string();
    background(
        move || HookSave {
            gen,
            url,
            token,
            on_close,
            on_offline,
            on_visitor,
            on_agent,
            result: session
                .call("livechat:saveIntegration", params)
                .map_err(|err| err.to_string()),
        },
        on_webhook_save,
    );
}

struct HookSave {
    gen: u64,
    url: String,
    token: String,
    on_close: bool,
    on_offline: bool,
    on_visitor: bool,
    on_agent: bool,
    result: Result<Value, String>,
}

fn on_webhook_save(ui: &App, state: &Shared, saved: HookSave) {
    if state.borrow().livechat.catalog_gen != saved.gen
        || state.borrow().livechat.catalog != "webhooks"
    {
        return;
    }
    state.borrow_mut().livechat.catalog_saving = false;
    let lang = state.borrow().lang.clone();
    match saved.result {
        Ok(_) => {
            let mut st = state.borrow_mut();
            st.livechat.desk.hook.has_url = true;
            st.livechat.desk.hook_field = saved.url.clone();
            st.livechat.desk.hook.url = saved.url;
            st.livechat.desk.hook.token = saved.token;
            st.livechat.desk.hook.on_close = saved.on_close;
            st.livechat.desk.hook.on_offline = saved.on_offline;
            st.livechat.desk.hook.on_visitor = saved.on_visitor;
            st.livechat.desk.hook.on_agent = saved.on_agent;
            st.livechat.desk.hook_edited = false;
            st.livechat.seed_form = true;
            st.livechat.form_flip = !st.livechat.form_flip;
            drop(st);
            notice(ui, t(&lang, "Saved"));
        }
        Err(err) => notice(ui, t(&lang, &err)),
    }
    paint_catalog(ui, state);
}

fn test_webhook(_ui: &App, state: &Shared) {
    if state.borrow().livechat.catalog != "webhooks" || !desk_test_on(&state.borrow().livechat.desk)
    {
        return;
    }
    let Some(session) = session(state) else {
        return;
    };
    let gen = state.borrow().livechat.catalog_gen;
    background(
        move || HookTest {
            gen,
            result: session
                .call("livechat:webhookTest", json!([]))
                .map(|_| ())
                .map_err(|err| err.to_string()),
        },
        on_webhook_test,
    );
}

struct HookTest {
    gen: u64,
    result: Result<(), String>,
}

fn on_webhook_test(ui: &App, state: &Shared, tested: HookTest) {
    if state.borrow().livechat.catalog_gen != tested.gen
        || state.borrow().livechat.catalog != "webhooks"
    {
        return;
    }
    let lang = state.borrow().lang.clone();
    match tested.result {
        Ok(()) => notice(ui, t(&lang, "It_works")),
        Err(err) => notice(ui, t(&lang, &err)),
    }
}

fn ask_disable_facebook(ui: &App, state: &Shared) {
    if state.borrow().livechat.catalog != "facebook" {
        return;
    }
    let lang = state.borrow().lang.clone();
    show_modal(
        ui,
        state,
        "livechat-facebook-disable",
        &t(&lang, "Disable_Facebook_integration"),
        &t(&lang, "Are_you_sure_you_want_to_disable_Facebook_integration"),
        &t(&lang, "Yes"),
        &t(&lang, "Cancel"),
        true,
        false,
        "",
    );
    state
        .borrow_mut()
        .confirm = Some(("livechat-facebook-disable".into(), String::new()));
}

pub fn disable_facebook(ui: &App, state: &Shared) {
    facebook_call(ui, state, "disable", "");
}

fn facebook_page(ui: &App, state: &Shared, id: &str, on: bool) {
    if state.borrow().livechat.catalog != "facebook" || id.is_empty() {
        return;
    }
    {
        let mut st = state.borrow_mut();
        if let Some(page) = st.livechat.desk.fb_pages.iter_mut().find(|page| page.id == id) {
            page.subscribed = on;
        }
    }
    paint_catalog(ui, state);
    let Some(session) = session(state) else {
        return;
    };
    let gen = state.borrow().livechat.catalog_gen;
    let id = id.to_string();
    let action = if on { "subscribe" } else { "unsubscribe" };
    background(
        move || FacebookLoad {
            gen,
            kind: "page".into(),
            page: id.clone(),
            on,
            result: session
                .call(
                    "livechat:facebook",
                    zocket_protocol::facebook_params(action, &id),
                )
                .map_err(|err| err.to_string()),
        },
        on_facebook,
    );
}

fn facebook_call(ui: &App, state: &Shared, kind: &str, page: &str) {
    if state.borrow().livechat.catalog != "facebook" && kind != "initial" {
        // initial is only started from open_facebook, which already set the page.
    }
    if state.borrow().livechat.catalog != "facebook" {
        return;
    }
    if kind == "reload" || kind == "initial" {
        state.borrow_mut().livechat.desk.fb_busy = true;
        if kind == "initial" {
            state.borrow_mut().livechat.catalog_loading = true;
        }
        paint_catalog(ui, state);
    }
    let Some(session) = session(state) else {
        state.borrow_mut().livechat.catalog_loading = false;
        state.borrow_mut().livechat.desk.fb_busy = false;
        paint_catalog(ui, state);
        return;
    };
    let gen = state.borrow().livechat.catalog_gen;
    let action = match kind {
        "reload" => "list-pages",
        "initial" => "initialState",
        other => other,
    }
    .to_string();
    let kind = kind.to_string();
    let page = page.to_string();
    background(
        move || FacebookLoad {
            gen,
            kind,
            page,
            on: false,
            result: session
                .call("livechat:facebook", zocket_protocol::facebook_params(&action, ""))
                .map_err(|err| err.to_string()),
        },
        on_facebook,
    );
}

struct FacebookLoad {
    gen: u64,
    kind: String,
    page: String,
    on: bool,
    result: Result<Value, String>,
}

fn on_facebook(ui: &App, state: &Shared, loaded: FacebookLoad) {
    if state.borrow().livechat.catalog_gen != loaded.gen
        || state.borrow().livechat.catalog != "facebook"
    {
        return;
    }
    if loaded.kind == "disable" {
        state.borrow_mut().livechat.catalog_loading = false;
        state.borrow_mut().livechat.desk.fb_busy = false;
        let lang = state.borrow().lang.clone();
        match loaded.result {
            Ok(_) => {
                let mut st = state.borrow_mut();
                st.livechat.desk.fb_on = false;
                st.livechat.desk.fb_pages.clear();
                drop(st);
                notice(ui, t(&lang, "Integration_disabled"));
            }
            Err(err) => notice(ui, t(&lang, &err)),
        }
        paint_catalog(ui, state);
        return;
    }
    let step = match &loaded.result {
        Ok(value) => zocket_protocol::facebook_step(None, Some(value)),
        Err(err) => zocket_protocol::facebook_step(Some(err), None),
    };
    if matches!(step, zocket_protocol::FacebookStep::RetryEnable) && loaded.kind != "enable" {
        facebook_call(ui, state, "enable", "");
        return;
    }
    let mut load_pages = false;
    match step {
        zocket_protocol::FacebookStep::Oauth { url } => {
            if let Some(url) = url {
                let _ = opener::open(url);
            }
            apply_facebook_error_fn(state, &loaded.kind);
        }
        zocket_protocol::FacebookStep::Failed { reason } => {
            if loaded.kind == "page" {
                let mut st = state.borrow_mut();
                if let Some(page) = st
                    .livechat
                    .desk
                    .fb_pages
                    .iter_mut()
                    .find(|page| page.id == loaded.page)
                {
                    page.subscribed = !loaded.on;
                }
            } else {
                apply_facebook_error_fn(state, &loaded.kind);
                let lang = state.borrow().lang.clone();
                notice(
                    ui,
                    format!("{}: {}", t(&lang, "Error_loading_pages"), t(&lang, &reason)),
                );
            }
        }
        zocket_protocol::FacebookStep::RetryEnable => {
            apply_facebook_error_fn(state, &loaded.kind);
        }
        zocket_protocol::FacebookStep::Success => {
            if let Ok(value) = &loaded.result {
                apply_facebook_success(state, &loaded, value);
            }
            load_pages = matches!(loaded.kind.as_str(), "initial" | "enable")
                && state.borrow().livechat.desk.fb_on;
        }
    }
    paint_catalog(ui, state);
    if load_pages {
        facebook_call(ui, state, "reload", "");
    }
}

fn apply_facebook_error_fn(state: &Shared, kind: &str) {
    let mut st = state.borrow_mut();
    st.livechat.catalog_loading = false;
    st.livechat.desk.fb_busy = false;
    if kind == "enable" {
        st.livechat.desk.fb_on = true;
    }
    if kind == "page" {
        // A failed subscribe leaves the switch where the click put it only
        // when `success` is true. Anything else restores the previous side.
    }
}

fn apply_facebook_success(state: &Shared, loaded: &FacebookLoad, value: &Value) {
    let mut st = state.borrow_mut();
    st.livechat.catalog_loading = false;
    st.livechat.desk.fb_busy = false;
    match loaded.kind.as_str() {
        "initial" => {
            let (enabled, token) = zocket_protocol::facebook_state(value);
            st.livechat.desk.fb_on = enabled;
            st.livechat.desk.fb_token = token;
        }
        "enable" => {
            st.livechat.desk.fb_on = true;
            drop(st);
        }
        "disable" => {
            st.livechat.desk.fb_on = false;
            st.livechat.desk.fb_pages.clear();
        }
        "reload" => {
            st.livechat.desk.fb_pages = zocket_protocol::facebook_pages(value);
        }
        "page" if !zocket_protocol::subscribe_succeeded(value) => {
            if let Some(page) = st
                .livechat
                .desk
                .fb_pages
                .iter_mut()
                .find(|page| page.id == loaded.page)
            {
                page.subscribed = !loaded.on;
            }
        }
        _ => {}
    }
}

fn load_analytics(ui: &App, state: &Shared) {
    let Some(session) = session(state) else {
        state.borrow_mut().livechat.catalog_loading = false;
        paint_catalog(ui, state);
        return;
    };
    let gen = state.borrow().livechat.catalog_gen;
    let desk = state.borrow().livechat.desk.clone();
    let offset = desk_now().offset_east;
    let group = *zocket_protocol::group_by_value(&desk.group);
    let chart = zocket_protocol::chart_by_value(&group, &desk.chart);
    background(
        move || AnalyticsLoad {
            gen,
            overview: session
                .call(
                    "livechat:getAnalyticsOverviewData",
                    zocket_protocol::analytics_overview_params(&desk.range, offset, &group),
                )
                .map_err(|err| err.to_string()),
            chart: session
                .call(
                    "livechat:getAnalyticsChartData",
                    zocket_protocol::analytics_chart_params(&desk.range, offset, chart),
                )
                .map_err(|err| err.to_string()),
            agent: session
                .call(
                    "livechat:getAgentOverviewData",
                    zocket_protocol::analytics_agent_params(&desk.range, offset, chart),
                )
                .map_err(|err| err.to_string()),
        },
        on_analytics,
    );
}

struct AnalyticsLoad {
    gen: u64,
    overview: Result<Value, String>,
    chart: Result<Value, String>,
    agent: Result<Value, String>,
}

fn on_analytics(ui: &App, state: &Shared, loaded: AnalyticsLoad) {
    if state.borrow().livechat.catalog_gen != loaded.gen
        || state.borrow().livechat.catalog != "analytics"
    {
        return;
    }
    state.borrow_mut().livechat.catalog_loading = false;
    let lang = state.borrow().lang.clone();
    match loaded.overview {
        Ok(value) => state.borrow_mut().livechat.desk.metrics = zocket_protocol::overview_metrics(&value),
        Err(err) => {
            state.borrow_mut().livechat.desk.metrics.clear();
            notice(ui, t(&lang, &err));
        }
    }
    match loaded.chart {
        Ok(value) => {
            if let Some((title, points)) = zocket_protocol::chart_points(&value) {
                state.borrow_mut().livechat.desk.chart_title = title;
                state.borrow_mut().livechat.desk.points = points;
            } else {
                state.borrow_mut().livechat.desk.points.clear();
            }
        }
        Err(err) => {
            state.borrow_mut().livechat.desk.points.clear();
            notice(ui, t(&lang, &err));
        }
    }
    match loaded.agent {
        Ok(value) => {
            let (heads, rows) = zocket_protocol::agent_table(&value);
            let mut st = state.borrow_mut();
            st.livechat.desk.heads = heads;
            st.livechat.desk.table = rows;
        }
        Err(err) => {
            let mut st = state.borrow_mut();
            st.livechat.desk.heads.clear();
            st.livechat.desk.table.clear();
            drop(st);
            notice(ui, t(&lang, &err));
        }
    }
    paint_catalog(ui, state);
}

fn load_monitor(ui: &App, state: &Shared) {
    let Some(session) = session(state) else {
        state.borrow_mut().livechat.catalog_loading = false;
        paint_catalog(ui, state);
        return;
    };
    let gen = state.borrow().livechat.catalog_gen;
    let now = desk_now();
    let lang = state.borrow().lang.clone();
    background(
        move || {
            let params = zocket_protocol::monitor_params(now);
            MonitorLoad {
                gen,
                now,
                lang,
                chats: session
                    .subscribe("livechat:monitoring", params.clone())
                    .map_err(|err| err.to_string()),
                agents: session
                    .subscribe("livechat:agents", json!([]))
                    .map_err(|err| err.to_string()),
                departments: session
                    .subscribe("livechat:departments", json!([]))
                    .map_err(|err| err.to_string()),
                visitors: session
                    .subscribe("livechat:visitors", params)
                    .map_err(|err| err.to_string()),
            }
        },
        on_monitor,
    );
}

struct MonitorLoad {
    gen: u64,
    now: zocket_protocol::Now,
    lang: String,
    chats: Result<Vec<Value>, String>,
    agents: Result<Vec<Value>, String>,
    departments: Result<Vec<Value>, String>,
    visitors: Result<Vec<Value>, String>,
}

fn on_monitor(ui: &App, state: &Shared, loaded: MonitorLoad) {
    if state.borrow().livechat.catalog_gen != loaded.gen || state.borrow().livechat.catalog != "monitor"
    {
        return;
    }
    state.borrow_mut().livechat.catalog_loading = false;
    let lang = state.borrow().lang.clone();
    let mut failed = None;
    let chats = loaded.chats.unwrap_or_else(|err| {
        failed = Some(err);
        Vec::new()
    });
    let agents = loaded.agents.unwrap_or_else(|err| {
        failed.get_or_insert(err);
        Vec::new()
    });
    let departments = loaded.departments.unwrap_or_else(|err| {
        failed.get_or_insert(err);
        Vec::new()
    });
    let visitors = loaded.visitors.unwrap_or_else(|err| {
        failed.get_or_insert(err);
        Vec::new()
    });
    if let Some(err) = failed {
        notice(ui, t(&lang, &err));
    }
    state.borrow_mut().livechat.desk.monitor = Some(zocket_protocol::monitor_snapshot(
        &chats,
        &agents,
        &departments,
        visitors.len(),
        loaded.now,
        &loaded.lang,
    ));
    paint_catalog(ui, state);
}

pub fn load_knowledge(_ui: &App, state: &Shared) {
    let Some(session) = session(state) else {
        return;
    };
    let Some(room) = state.borrow().room().map(|room| room.id.clone()) else {
        return;
    };
    let gen = state.borrow().flex_gen;
    background(
        move || {
            let docs = session
                .subscribe(
                    "livechat:externalMessages",
                    zocket_protocol::external_params(&room),
                )
                .map_err(|err| err.to_string());
            KnowledgeLoad { gen, room, docs }
        },
        on_knowledge,
    );
}

struct KnowledgeLoad {
    gen: u64,
    room: String,
    docs: Result<Vec<Value>, String>,
}

fn on_knowledge(ui: &App, state: &Shared, loaded: KnowledgeLoad) {
    if state.borrow().flex_gen != loaded.gen || state.borrow().flex != "external-search" {
        return;
    }
    if state.borrow().selected != loaded.room {
        return;
    }
    match loaded.docs {
        Ok(docs) => {
            state.borrow_mut().livechat.desk.knowledge =
                zocket_protocol::external_notes(&docs, &loaded.room);
        }
        Err(err) => notice(ui, t(&state.borrow().lang, &err)),
    }
    paint_knowledge(ui, state);
}

pub fn paint_knowledge(ui: &App, state: &Shared) {
    let rows = state
        .borrow()
        .livechat
        .desk
        .knowledge
        .iter()
        .map(|note| PastChatRow {
            id: note.id.clone().into(),
            title: note.msg.clone().into(),
        })
        .collect::<Vec<_>>();
    ui.set_knowledge(crate::model(rows));
}

pub fn pick_knowledge(ui: &App, state: &Shared, id: &str) {
    if ui.get_read_only() || ui.global::<crate::InputFocus>().get_composing() {
        return;
    }
    let msg = state
        .borrow()
        .livechat
        .desk
        .knowledge
        .iter()
        .find(|note| note.id == id)
        .map(|note| note.msg.clone());
    let Some(msg) = msg else {
        return;
    };
    ui.invoke_set_composer(msg.clone().into());
    let room = state.borrow().selected.clone();
    zocket_protocol::store_messagebox(&mut state.borrow_mut().messagebox, &room, &msg);
}

#[cfg(test)]
mod tests {
    use super::filter_midnight;

    #[test]
    fn filter_dates_follow_moment_l() {
        let english = filter_midnight("en", "01/02/2018").unwrap();
        let japanese = filter_midnight("ja", "2018/01/02").unwrap();
        let february = filter_midnight("en", "02/01/2018").unwrap();
        assert_eq!(english, japanese);
        assert_ne!(english, february);
        assert!(filter_midnight("en", "").is_none());
        assert!(filter_midnight("en", "nope").is_none());
        assert!(filter_midnight("en", "13/40/2018").is_none());
        let local = chrono::DateTime::<chrono::Local>::from(
            chrono::DateTime::from_timestamp_millis(english).unwrap(),
        );
        assert_eq!(
            local.date_naive(),
            chrono::NaiveDate::from_ymd_opt(2018, 1, 2).unwrap()
        );
    }
}
