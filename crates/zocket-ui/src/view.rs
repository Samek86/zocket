//! Builds the Slint models from `State`, following the 0.74.3 templates.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use chrono::{DateTime, SecondsFormat, Utc};
use serde_json::{Map, Value};
use slint::{ComponentHandle, Model, SharedString};
use zocket_protocol::{
    admin_emoji_list, admin_room_delete_permission, admin_room_facts, admin_room_lines,
    admin_rooms, admin_sound_list, admin_user_actions, admin_users, attachment_collapsed,
    attachment_media, attachment_video_url, bbb_is_live, can_hide_preview, can_manage_call,
    composer_actions, edit_fields, embed_enabled, frame_box, grain_icon_box, header_actions,
    image_box, info_model, initial_draft, jitsi_call_open, livechat_room_title, livechat_rows,
    livechat_sidebar_label, livechat_status, livechat_visitor_status, local_spotlight, member_page,
    merge_spotlight, message_point, message_previews, pdf_canvas_link, poster_key, resolve_prune,
    room_facts, setting_groups, share_available, shared_place, show_members_list, show_save_action,
    user_role_options, video_box, AdminActionPerms, AgentGate, Clock, EditFields, EmbedPolicy,
    InfoLine, MediaKind, MemberQuery, PreviewKind, PruneError, PruneFields, PruneSpan,
    Rc0743Session, Room, RoomDraft, RoomEditCall, RoomFacts, RoomPerms, RoomPolicy, Session,
    SpotlightHit, SpotlightSub, UserProfile, DEFAULT_WHITELIST,
};

use crate::i18n::{self, sprintf, t, tf};
use crate::{
    avatar, background, emoji, flow, markdown, model, prefs, AdminAct, AdminChoice, AdminEmojiRow,
    AdminHistoryField, AdminHistoryRow, AdminIntegrationRow, AdminLine, AdminLogLine, AdminNavItem,
    AdminPermCell, AdminPermRole, AdminPermRow, AdminRoleOpt, AdminRoleUser, AdminRoomRow,
    AdminSettingRow, AdminSoundRow, AdminUserRow, App, Attachment, DirectoryRow, EmojiCell,
    EmojiTab, FileRow, FlexRow, HeaderAction, LinkPreview, MailForm, MailPick, MathGlyph, MathRule,
    MemberRow, Msg, MsgLine, MsgPiece, NotifyRow, PopItem, ProfileData, PruneForm, Reaction,
    ReceiptRow, RoomHeaderData, RoomInfoData, RoomRow, SelRect, ServerEntry, Shared, TokenChip,
    TokenRow, ToolButton, UserChip, UserInfoData, WebdavAccountRow, WebdavFileRow,
};

thread_local! {
    /// Built message rows by id, with the fingerprint they were built from.
    /// A repaint (typing, a reaction, one new message) reuses every row
    /// whose inputs are unchanged instead of re-laying-out the whole room,
    /// and only changed rows are written back into the list model, so row
    /// delegates (and a selection drag on them) survive.
    static MSG_CACHE: RefCell<HashMap<String, (u64, Msg, Option<flow::SelectableBody>)>> =
        RefCell::new(HashMap::new());
    /// (id, fingerprint) of the rows last applied to the message model.
    static MSG_APPLIED: RefCell<Vec<(String, u64)>> = const { RefCell::new(Vec::new()) };
    /// Flex (search/starred/pinned/mentions) rows, same fingerprint cache
    /// as the room list; flex used to re-layout every row every repaint.
    static FLEX_CACHE: RefCell<HashMap<String, (u64, Msg, Option<flow::SelectableBody>)>> =
        RefCell::new(HashMap::new());
    /// (id, fingerprint) of the rows last applied to the flex model.
    static FLEX_APPLIED: RefCell<Vec<(String, u64)>> = const { RefCell::new(Vec::new()) };
    static SETTINGS_STAMP: RefCell<String> = const { RefCell::new(String::new()) };
    /// Decoded once; `servers` repaints often.
    static RAIL_LOGO: RefCell<Option<Option<slint::Image>>> = const { RefCell::new(None) };
}

fn text(value: &Value, pointer: &str) -> String {
    value
        .pointer(pointer)
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string()
}

/// Rail badge total: unread across rooms, minus rooms that hide their
/// unread status (the sidebar badge hides those too).
fn rail_unread(rooms: impl Iterator<Item = (i32, bool)>) -> i32 {
    rooms
        .filter(|(_, hidden)| !hidden)
        .map(|(unread, _)| unread.max(0))
        .sum()
}

pub fn servers(ui: &App, state: &Shared) {
    let st = state.borrow();
    let ctrl = ui.get_ctrl_held();
    // Rocket.Chat.Electron 2.17.11 badges each server with that webview's
    // unread count. One signed-in session can only badge its own server.
    let unread: i32 = rail_unread(st.rooms.iter().map(|room| {
        (
            room.unread,
            room.sub
                .get("hideUnreadStatus")
                .and_then(|v| v.as_bool())
                .unwrap_or(false),
        )
    }));
    let mut records: Vec<(String, String)> = st
        .hosts
        .hosts
        .iter()
        .map(|host| (host.url.clone(), host.title.clone()))
        .collect();
    if records.is_empty() && !st.server.is_empty() {
        records.push((st.server.clone(), st.server.clone()));
    }
    let active = st.hosts.active.clone();
    let signed_in = st.server.clone();
    let loaded = st.loaded;
    drop(st);
    // The rail never shows the server's own favicon/logo (a stock
    // Rocket.Chat server would put the Rocket.Chat mark in zocket's rail).
    // A single server gets the bundled zocket mark; several servers are
    // told apart by monogram initials instead.
    let _ = state;
    let single = records.len() == 1;
    let logo = if single {
        RAIL_LOGO.with(|cell| {
            cell.borrow_mut()
                .get_or_insert_with(crate::bundled_logo)
                .clone()
        })
    } else {
        None
    };
    let entries: Vec<ServerEntry> = records
        .iter()
        .enumerate()
        .map(|(index, (url, title))| {
            let on = url == &active;
            let mine = loaded && url == &signed_in;
            let face = crate::brand::rail_face(title, url, logo.is_some(), index, ctrl);
            ServerEntry {
                title: title.clone().into(),
                initials: face.initials.into(),
                has_favicon: logo.is_some(),
                favicon: logo.clone().unwrap_or_default(),
                unread: if mine { unread } else { 0 },
                active: on,
                shortcut: face.shortcut.into(),
            }
        })
        .collect();
    let slot = |index: usize| {
        entries
            .get(index)
            .map(|entry| entry.title.clone())
            .unwrap_or_default()
    };
    let on = |index: usize| entries.get(index).is_some_and(|entry| entry.active);
    ui.set_slot0(slot(0));
    ui.set_slot0_on(on(0));
    ui.set_slot1(slot(1));
    ui.set_slot1_on(on(1));
    ui.set_slot2(slot(2));
    ui.set_slot2_on(on(2));
    ui.set_slot3(slot(3));
    ui.set_slot3_on(on(3));
    ui.set_slot4(slot(4));
    ui.set_slot4_on(on(4));
    ui.set_slot5(slot(5));
    ui.set_slot5_on(on(5));
    ui.set_slot6(slot(6));
    ui.set_slot6_on(on(6));
    ui.set_slot7(slot(7));
    ui.set_slot7_on(on(7));
    ui.set_servers(model(entries));
}

fn avatar_for(state: &crate::State, key: &str) -> crate::AvatarData {
    let image = state.avatars.get(key).and_then(|image| image.as_ref());
    avatar::data(key, image)
}

pub fn me(ui: &App, state: &Shared) {
    let st = state.borrow();
    ui.set_me(avatar_for(&st, &st.my_username()));
    let status = st
        .me
        .get("status")
        .and_then(|v| v.as_str())
        .unwrap_or("online");
    ui.set_my_status(status.into());
}

pub fn tools(ui: &App, state: &Shared) {
    let st = state.borrow();
    let mode = st.pref_str("sidebarViewMode", "medium");
    let view_icon = match mode.as_str() {
        "extended" => "th-list",
        "medium" => "list",
        _ => "list-alt",
    };
    let lang = st.lang.as_str();
    let mut tools = vec![
        ("search", "magnifier", "Search"),
        ("directory", "globe", "Directory"),
        ("view", view_icon, "View_mode"),
        ("sort", "sort", "Sort"),
    ];
    if st.can("create-c") || st.can("create-p") {
        tools.push(("create", "edit-rounded", "Create_A_New_Channel"));
    }
    if crate::livechat_ui::show_options_menu(&st) {
        tools.push(("options", "menu", "Options"));
    }
    ui.set_account_webdav(st.setting_bool("Webdav_Integration_Enabled", false));
    ui.set_tools(model(
        tools
            .into_iter()
            .map(|(id, icon, key)| ToolButton {
                id: id.into(),
                icon: icon.into(),
                tooltip: t(lang, key).into(),
            })
            .collect(),
    ));
    ui.set_view_mode(mode.into());
    ui.set_hide_avatar(st.pref_bool("sidebarHideAvatar", false));
}

fn real_names(state: &crate::State) -> bool {
    state.setting_bool("UI_Use_Real_Name", false)
}

pub(crate) fn room_label(state: &crate::State, room: &Room) -> String {
    if room.kind == "d" && !real_names(state) {
        return text(&room.sub, "/name");
    }
    room.name.clone()
}

fn avatar_key(room: &Room) -> String {
    let name = room
        .sub
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or(&room.name);
    if room.kind == "d" {
        name.to_string()
    } else {
        avatar::room_key(name)
    }
}

pub fn sidebar(ui: &App, state: &Shared) {
    tools(ui, state);
    crate::paint_catchup_badge(ui, state);
    let placeholder = {
        let lang = state.borrow().lang.clone();
        crate::shortcut::search_placeholder(&t(&lang, "Search"), cfg!(target_os = "macos"))
    };
    ui.set_search_placeholder(placeholder.into());
    if ui.get_searching() {
        paint_spotlight(ui, state);
    } else {
        paint_groups(ui, state);
        ui.set_search_empty("".into());
    }
    servers(ui, state);
    crate::present::refresh(ui, state);
}

fn paint_groups(ui: &App, state: &Shared) {
    let st = state.borrow();
    let options = st.sidebar_options();
    let gate = AgentGate {
        enabled: st.setting_bool("Livechat_enabled", false),
        can_view: st.can("view-l-room"),
        status: livechat_status(&st.me),
        manager: crate::livechat_ui::has_role(&st, "livechat-manager"),
        routing: st.setting_str("Livechat_Routing_Method", "Least_Amount"),
        show_queue_link: st.setting_bool("Livechat_show_queue_list_link", false),
    };
    let special_names = st.setting_bool("UI_Allow_room_names_with_special_chars", false);
    let entries = livechat_rows(&st.rooms, "", &options, &gate);
    let mut first = true;
    let rows: Vec<RoomRow> = entries
        .into_iter()
        .map(|entry| {
            if entry.section {
                let row = RoomRow {
                    section: true,
                    first,
                    label: t(&st.lang, &entry.label).into(),
                    counter: if entry.count > 0 {
                        entry.count.to_string().into()
                    } else {
                        "".into()
                    },
                    toggle: entry.toggle.clone().into(),
                    ..Default::default()
                };
                first = false;
                return row;
            }
            let room = st.rooms.iter().find(|room| room.id == entry.id);
            let (label, key, mentions, status, last) = match room {
                Some(room) => {
                    let name = text(&room.sub, "/name");
                    let status = if room.kind == "l" {
                        livechat_visitor_status(room)
                    } else {
                        st.presence
                            .get(&name)
                            .cloned()
                            .unwrap_or_else(|| "offline".into())
                    };
                    let label = if room.kind == "l" {
                        livechat_sidebar_label(room, special_names)
                    } else {
                        room_label(&st, room)
                    };
                    (
                        label,
                        avatar_key(room),
                        room.sub
                            .get("userMentions")
                            .and_then(|v| v.as_i64())
                            .unwrap_or(0) as i32,
                        status,
                        text(&room.room, "/lastMessage/msg"),
                    )
                }
                None => (
                    entry.label.clone(),
                    entry.label.clone(),
                    0,
                    String::new(),
                    String::new(),
                ),
            };
            let hidden = room
                .and_then(|room| room.sub.get("hideUnreadStatus"))
                .and_then(|value| value.as_bool())
                .unwrap_or(false);
            RoomRow {
                section: false,
                first: false,
                id: entry.id.clone().into(),
                label: label.into(),
                kind: entry.kind.clone().into(),
                unread: if hidden { 0 } else { entry.unread },
                mentions: if hidden { 0 } else { mentions },
                alert: entry.alert,
                selected: if entry.kind == "queue" {
                    st.livechat.queue
                } else {
                    entry.id == st.selected
                },
                status: status.into(),
                avatar: avatar_for(&st, &key),
                last_message: last.into(),
                counter: "".into(),
                toggle: "".into(),
            }
        })
        .collect();
    ui.set_rooms(model(rows));
}

/// Subscriptions the toolbar search matches. Hidden rooms stay in the list.
pub fn spotlight_subs(state: &crate::State) -> Vec<SpotlightSub> {
    state
        .rooms
        .iter()
        .map(|room| SpotlightSub {
            sub_id: text(&room.sub, "/_id"),
            rid: room.id.clone(),
            kind: room.kind.clone(),
            name: text(&room.sub, "/name"),
            fname: text(&room.sub, "/fname"),
            unread: room.unread,
            mentions: room
                .sub
                .get("userMentions")
                .and_then(|value| value.as_i64())
                .unwrap_or(0) as i32,
            alert: room.alert,
            ls: zocket_protocol::ts_string(room.sub.get("ls")),
            last_message: text(&room.room, "/lastMessage/msg"),
            open: room.open,
            hide_unread: room
                .sub
                .get("hideUnreadStatus")
                .and_then(|value| value.as_bool())
                .unwrap_or(false),
            unread_alert: text(&room.sub, "/unreadAlert"),
        })
        .collect()
}

fn paint_spotlight(ui: &App, state: &Shared) {
    let (hits, lang, real_names_on, special_names, store_last) = {
        let st = state.borrow();
        let opened = if ui.get_room_open() {
            st.selected.as_str()
        } else {
            ""
        };
        let local = local_spotlight(&spotlight_subs(&st), &st.filter, opened);
        let hits = if st.spotlight_query == st.filter && !st.spotlight_body.is_null() {
            merge_spotlight(&local, &st.spotlight_body)
        } else {
            local
        };
        (
            hits,
            st.lang.clone(),
            real_names(&st),
            st.setting_bool("UI_Allow_room_names_with_special_chars", false),
            st.setting_bool("Store_Last_Message", true),
        )
    };
    let index = {
        let key = state.borrow().spotlight_key.clone();
        hits.iter().position(|hit| hit.key() == key).unwrap_or(0)
    };
    let empty = if hits.is_empty() {
        let loading = state.borrow().spotlight_loading;
        t(
            &lang,
            if loading {
                "Loading..."
            } else {
                "No_results_found"
            },
        )
    } else {
        String::new()
    };
    let rows: Vec<RoomRow> = hits
        .iter()
        .enumerate()
        .map(|(at, hit)| {
            spotlight_row(
                state,
                hit,
                at == index,
                real_names_on,
                special_names,
                store_last,
                &lang,
            )
        })
        .collect();
    {
        let mut st = state.borrow_mut();
        st.spotlight_index = if hits.is_empty() { 0 } else { index };
        st.spotlight_key = hits
            .get(st.spotlight_index)
            .map(SpotlightHit::key)
            .unwrap_or_default();
        st.spotlight = hits;
    }
    ui.set_search_empty(empty.into());
    ui.set_rooms(model(rows));
}

fn spotlight_row(
    state: &Shared,
    hit: &SpotlightHit,
    selected: bool,
    real_names_on: bool,
    special_names: bool,
    store_last: bool,
    lang: &str,
) -> RoomRow {
    let use_fname = !hit.fname.is_empty()
        && ((hit.kind == "d" && real_names_on) || (hit.kind != "d" && special_names));
    let label = if use_fname {
        hit.fname.clone()
    } else if !hit.name.is_empty() {
        hit.name.clone()
    } else {
        hit.fname.clone()
    };
    let st = state.borrow();
    let status = if hit.kind == "d" {
        st.presence
            .get(&hit.name)
            .cloned()
            .unwrap_or_else(|| "offline".into())
    } else {
        String::new()
    };
    let key = if hit.kind == "d" {
        hit.name.clone()
    } else {
        avatar::room_key(&hit.name)
    };
    let hidden = hit.hide_unread;
    let last = if !hit.last_message.is_empty() {
        hit.last_message.clone()
    } else if store_last {
        t(lang, "No_messages_yet")
    } else {
        String::new()
    };
    RoomRow {
        section: false,
        first: false,
        id: hit.key().into(),
        label: label.into(),
        kind: hit.kind.clone().into(),
        unread: if hidden { 0 } else { hit.unread },
        mentions: if hidden { 0 } else { hit.mentions },
        alert: !hidden && hit.alert,
        selected,
        status: status.into(),
        avatar: avatar_for(&st, &key),
        last_message: last.into(),
        counter: "".into(),
        toggle: "".into(),
    }
}

/// `Layout_Home_Body` is admin HTML. Reduce it to the styled-text subset:
/// paragraphs become blank lines, links keep their target, bold stays bold.
fn home_body_styled(html: &str) -> String {
    let mut out = String::new();
    let mut rest = html;
    while let Some(start) = rest.find('<') {
        out.push_str(&crate::markdown::escape(&rest[..start]));
        let Some(end) = rest[start..].find('>') else {
            break;
        };
        let tag = &rest[start + 1..start + end];
        let lower = tag.to_ascii_lowercase();
        if lower.starts_with("/p") || lower.starts_with("br") || lower.starts_with("/div") {
            out.push_str("  \n  \n");
        } else if lower.starts_with("strong")
            || lower.starts_with("/strong")
            || lower.starts_with("b>")
            || lower.starts_with("/b")
        {
            out.push_str("**");
        } else if lower.starts_with("a ") {
            if let Some(href) = lower.split("href=").nth(1) {
                let url = href.trim_start_matches(['"', '\'']);
                let url = url.split(['"', '\'', ' ', '>']).next().unwrap_or("");
                if url.starts_with("http") {
                    // Rebuild as [label](url) once the label text arrives:
                    // keep a marker the closing tag resolves.
                    out.push_str(&format!("\u{E010}{url}\u{E011}"));
                }
            }
        } else if lower.starts_with("/a") {
            out.push_str("\u{E012}");
        }
        rest = &rest[start + end + 1..];
    }
    out.push_str(&crate::markdown::escape(rest));
    // Resolve link markers: \u{E010}url\u{E011}label\u{E012} -> [label](url)
    let mut resolved = String::new();
    let mut rest = out.as_str();
    while let Some(start) = rest.find('\u{E010}') {
        resolved.push_str(&rest[..start]);
        let after = &rest[start + '\u{E010}'.len_utf8()..];
        let Some(mid) = after.find('\u{E011}') else {
            break;
        };
        let url = &after[..mid];
        let after = &after[mid + '\u{E011}'.len_utf8()..];
        let Some(close) = after.find('\u{E012}') else {
            break;
        };
        resolved.push_str(&format!(
            "[{}]({})",
            &after[..close],
            markdown::encode_link_destination(url)
        ));
        rest = &after[close + '\u{E012}'.len_utf8()..];
    }
    resolved.push_str(rest);
    resolved
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .trim()
        .to_string()
}

pub fn header(ui: &App, state: &Shared) {
    crate::call::paint(ui, state);
    let st = state.borrow();
    let Some(room) = st.room() else {
        ui.set_room_open(false);
        let title = st
            .settings
            .get("Layout_Home_Title")
            .and_then(|v| v.as_str())
            .filter(|v| !v.is_empty())
            .unwrap_or("Home");
        ui.set_home_title(title.into());
        let body = st
            .settings
            .get("Layout_Home_Body")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        ui.set_home_body(
            slint::StyledText::from_markdown(&home_body_styled(body))
                .unwrap_or_else(|_| slint::StyledText::from_plain_text(body)),
        );
        return;
    };
    let lang = st.lang.as_str();
    let username = text(&room.sub, "/name");
    let status = st
        .presence
        .get(&username)
        .cloned()
        .unwrap_or_else(|| "offline".into());
    let data = RoomHeaderData {
        kind: room.kind.clone().into(),
        name: if room.kind == "l" {
            livechat_room_title(room).into()
        } else {
            room_label(&st, room).into()
        },
        username: if room.kind == "d" && real_names(&st) {
            username.clone().into()
        } else {
            "".into()
        },
        topic: room.topic.clone().into(),
        status: status.clone().into(),
        status_label: t(lang, &status).into(),
        favorite: room.favorite,
        avatar: avatar_for(&st, &avatar_key(room)),
        announcement: text(&room.room, "/announcement").into(),
        otr: st
            .otr
            .get(&room.id)
            .is_some_and(|session| session.established()),
    };
    ui.set_otr_live(data.otr);
    ui.set_audio_enabled(zocket_protocol::recording_allowed(
        st.setting_bool("FileUpload_Enabled", true),
        st.setting_bool("Message_AudioRecorderEnabled", true),
        &st.setting_str("FileUpload_MediaTypeWhiteList", DEFAULT_WHITELIST),
    ));
    ui.set_format_tips(st.setting_bool("Message_ShowFormattingTips", true));
    ui.set_format_parser(st.setting_str("Markdown_Parser", "original").into());
    ui.set_katex_label(
        crate::compose::katex_toolbar_label(
            st.setting_bool("Katex_Enabled", true),
            st.setting_bool("Katex_Dollar_Syntax", false),
            st.setting_bool("Katex_Parenthesis_Syntax", true),
        )
        .into(),
    );
    if st.flex == "otr" {
        ui.set_otr_phase(crate::otr::phase(&st).into());
    }
    let actions = room_header_actions(&st, room);
    let now = Utc::now().timestamp_millis();
    let attention = jitsi_call_open(room.room.get("jitsiTimeout"), now);
    let call_live = bbb_is_live(&room.room);
    let stream_live = zocket_protocol::livestream_is_live(&room.room);
    let bar: Vec<HeaderAction> = actions
        .iter()
        .filter(|action| !action.in_more)
        .map(|action| HeaderAction {
            id: action.id.into(),
            icon: action.icon.into(),
            title: t(lang, action.title).into(),
            tone: header_tone(action.id, attention, call_live, stream_live).into(),
        })
        .collect();
    ui.set_header_more(actions.iter().any(|action| action.in_more));
    ui.set_header_actions(model(bar));
    ui.set_header(data);
    let read_only = room
        .room
        .get("ro")
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
        && !st.can("post-readonly");
    let archived = room
        .room
        .get("archived")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    // `LivechatRoomType.canSendMessage` is `room.open === true`.
    let livechat_closed =
        room.kind == "l" && !zocket_protocol::sends_messages(room.room.get("open"));
    ui.set_read_only(read_only || archived || livechat_closed);
    ui.set_read_only_label(
        t(
            lang,
            zocket_protocol::composer_notice(room.kind.as_str(), room.room.get("open"), archived),
        )
        .into(),
    );
    ui.set_unread_bar(st.unread_bar.clone().into());
}

fn system_text(lang: &str, message: &zocket_protocol::ChatMessage) -> Option<String> {
    let raw = &message.raw;
    let msg = message.text.as_str();
    let by = message.username.as_str();
    let (key, args): (&str, Vec<(&str, String)>) = match message.kind.as_str() {
        "uj" => ("User_joined_channel", vec![]),
        "ul" => ("User_left", vec![]),
        "au" => (
            "User_added_by",
            vec![("user_added", msg.into()), ("user_by", by.into())],
        ),
        "ru" => (
            "User_removed_by",
            vec![("user_removed", msg.into()), ("user_by", by.into())],
        ),
        "r" => (
            "Room_name_changed",
            vec![("room_name", msg.into()), ("user_by", by.into())],
        ),
        "room_changed_topic" => (
            "room_changed_topic",
            vec![("room_topic", msg.into()), ("user_by", by.into())],
        ),
        "room_changed_announcement" => (
            "room_changed_announcement",
            vec![("room_announcement", msg.into()), ("user_by", by.into())],
        ),
        "room_changed_description" => (
            "room_changed_description",
            vec![("room_description", msg.into()), ("user_by", by.into())],
        ),
        "room_changed_privacy" => (
            "room_changed_privacy",
            vec![("room_type", msg.into()), ("user_by", by.into())],
        ),
        "message_pinned" => ("Pinned_a_message", vec![]),
        "rm" => ("Message_removed", vec![]),
        "user-muted" => (
            "User_muted_by",
            vec![("user_muted", msg.into()), ("user_by", by.into())],
        ),
        "user-unmuted" => (
            "User_unmuted_by",
            vec![("user_unmuted", msg.into()), ("user_by", by.into())],
        ),
        "subscription-role-added" => (
            "__username__was_set__role__by__user_by_",
            vec![
                ("username", msg.into()),
                ("role", text(raw, "/role")),
                ("user_by", by.into()),
            ],
        ),
        "subscription-role-removed" => (
            "__username__is_no_longer__role__defined_by__user_by_",
            vec![
                ("username", msg.into()),
                ("role", text(raw, "/role")),
                ("user_by", by.into()),
            ],
        ),
        "room-archived" => (
            "This_room_has_been_archived_by__username_",
            vec![("username", by.into())],
        ),
        "room-unarchived" => (
            "This_room_has_been_unarchived_by__username_",
            vec![("username", by.into())],
        ),
        "wm" => ("Welcome", vec![("user", by.into())]),
        _ => return None,
    };
    let borrowed: Vec<(&str, &str)> = args.iter().map(|(k, v)| (*k, v.as_str())).collect();
    Some(tf(lang, key, &borrowed))
}

/// Descriptions from the 0.74.3 `roles` collection. A role with no description
/// is not drawn (the message template filters `description` that exists).
fn role_label(role: &str) -> Option<&'static str> {
    match role {
        "admin" => Some("Admin"),
        // The official template only badges roles with a description;
        // plain `user` has none, so it never shows.
        "user" => None,
        "guest" => Some("Guest"),
        "anonymous" => Some("Anonymous"),
        "owner" => Some("Owner"),
        "moderator" => Some("Moderator"),
        "leader" => Some("Leader"),
        "bot" => Some("Bot"),
        _ => None,
    }
}

fn collect_roles(user: &[String], room: &[String], show: bool) -> Vec<&'static str> {
    if !show {
        return Vec::new();
    }
    let mut out = Vec::new();
    for role in user.iter().chain(room.iter()) {
        if let Some(label) = role_label(role) {
            if !out.contains(&label) {
                out.push(label);
            }
        }
    }
    out
}

fn roles_shown(st: &crate::State) -> bool {
    if st.pref_bool("hideRoles", false) {
        return false;
    }
    st.settings
        .get("UI_DisplayRoles")
        .and_then(|value| value.as_bool())
        .unwrap_or(true)
}

fn visible_roles(st: &crate::State, uid: &str) -> Vec<SharedString> {
    let user = st.user_roles.get(uid).cloned().unwrap_or_default();
    let room = st.room_roles.get(uid).cloned().unwrap_or_default();
    collect_roles(&user, &room, roles_shown(st))
        .into_iter()
        .map(SharedString::from)
        .collect()
}

/// `message.editedBy.username`, or "?" when the message was edited without one.
fn edited_username(raw: &Value) -> String {
    if raw.get("editedAt").is_none() {
        return String::new();
    }
    let name = text(raw, "/editedBy/username");
    if name.is_empty() {
        "?".into()
    } else {
        name
    }
}

fn editor_of(
    st: &crate::State,
    raw: &Value,
    system: bool,
) -> (bool, SharedString, crate::AvatarData) {
    if system {
        return (false, SharedString::default(), crate::AvatarData::default());
    }
    let name = edited_username(raw);
    if name.is_empty() {
        return (false, SharedString::default(), crate::AvatarData::default());
    }
    let face = avatar_for(st, &name);
    (true, name.into(), face)
}

fn minutes(ts: &str) -> i64 {
    i18n::local(ts).map(|time| time.timestamp()).unwrap_or(0)
}

fn apply_render_flags(ui: &App, st: &crate::State) -> prefs::RenderFlags {
    let flags = prefs::render_flags(&merged_prefs(st));
    ui.set_hide_usernames(flags.hide_usernames);
    ui.set_hide_message_avatars(flags.hide_avatars);
    ui.set_message_view_mode(flags.message_view_mode as i32);
    ui.set_emoji_enabled(flags.use_emojis);
    flags
}

fn clock_mode(flags: prefs::RenderFlags) -> i18n::ClockMode {
    i18n::clock_mode(Some(&serde_json::Value::from(flags.clock_mode)))
}

/// `renderMessage` runs KaTeX before markdown. Copy keeps `shown`, the source.
fn katex_syntax(st: &crate::State) -> crate::katex::Syntax {
    let base = crate::katex::defaults();
    crate::katex::Syntax {
        enabled: st.setting_bool("Katex_Enabled", base.enabled),
        dollar: st.setting_bool("Katex_Dollar_Syntax", base.dollar),
        parenthesis: st.setting_bool("Katex_Parenthesis_Syntax", base.parenthesis),
    }
}

/// Plain reading plus a flow when the body has a typeset math scene.
fn laid_body(
    st: &crate::State,
    text: &str,
    mentions: &markdown::Mentions,
    column: f32,
    highlights: &[String],
) -> (String, Option<Vec<flow::Line>>) {
    // Quote permalink prefix is not body text; its official trailing
    // space must not render as a leading indent before the reply.
    let text = zocket_protocol::strip_quote_prefix(text);
    let prepared = crate::katex::prepare(text, katex_syntax(st));
    if prepared.scenes.is_empty() {
        let lines = if highlights.is_empty() {
            flow::layout(&prepared.plain, mentions, column)
        } else {
            flow::layout_with(&prepared.plain, mentions, column, highlights)
        };
        (prepared.plain, lines)
    } else {
        let lines = flow::layout_math(
            &prepared.marked,
            &prepared.scenes,
            mentions,
            column,
            highlights,
        );
        (prepared.plain, Some(lines))
    }
}

fn with_ascii(flags: prefs::RenderFlags, text: &str) -> String {
    // `emojiParser` returns before any package runs when `useEmojis` is off,
    // so ASCII conversion does not happen either.
    if flags.use_emojis && flags.convert_ascii {
        emoji::convert_ascii(text)
    } else {
        text.to_string()
    }
}

/// System lines, including the snippet link and the video-call types that
/// carry action links. `(markdown, plain)`.
fn system_render(lang: &str, message: &zocket_protocol::ChatMessage) -> Option<(String, String)> {
    if message.kind == "message_snippeted" {
        let name = text(&message.raw, "/snippetName");
        let id = text(&message.raw, "/snippetId");
        return Some(zocket_protocol::snippet_system(
            &t(lang, "Snippeted_a_message"),
            &name,
            &id,
        ));
    }
    if message.kind == "jitsi_call_started" {
        let line = t(lang, "Started_a_video_call");
        return Some((markdown::system(&line), line));
    }
    if message.kind == "livechat_video_call" {
        let line = t(lang, "New_videocall_request");
        return Some((markdown::system(&line), line));
    }
    let template = system_text(lang, message)?;
    Some((markdown::system(&template), strip_em(&template)))
}

pub(crate) fn account_language(st: &crate::State) -> String {
    let from_user = text(&st.me, "/language");
    if !from_user.is_empty() {
        return from_user;
    }
    let from_pref = st.pref_str("language", "");
    if !from_pref.is_empty() {
        return from_pref;
    }
    st.lang.clone()
}

fn room_autotranslate<'a>(st: &'a crate::State, room_id: &str) -> (bool, &'a str) {
    let id = if room_id.is_empty() {
        st.selected.as_str()
    } else {
        room_id
    };
    let room = st.rooms.iter().find(|room| room.id == id);
    let on = room
        .and_then(|room| room.sub.get("autoTranslate"))
        .and_then(|value| value.as_bool())
        .unwrap_or(false);
    let language = room
        .and_then(|room| room.sub.get("autoTranslateLanguage"))
        .and_then(|value| value.as_str())
        .unwrap_or("");
    (on, language)
}

struct TranslateChrome {
    body: Option<String>,
    translated: bool,
    translating: bool,
    /// Attachment text swapped in. `None` keeps the stored document.
    raw: Option<serde_json::Value>,
}

fn translate_chrome(
    st: &crate::State,
    message: &zocket_protocol::ChatMessage,
    system: bool,
) -> TranslateChrome {
    let enabled = st.setting_bool("AutoTranslate_Enabled", false) && st.can("auto-translate");
    if !enabled {
        return TranslateChrome {
            body: None,
            translated: false,
            translating: false,
            raw: None,
        };
    }
    let uid = text(&st.me, "/_id");
    let me = st.my_username();
    let own = crate::editmsg::is_own(&text(&message.raw, "/u/_id"), &message.username, &uid, &me);
    let (room_on, preference) = room_autotranslate(st, &message.room_id);
    let language = zocket_protocol::target_language(
        preference,
        &account_language(st),
        &st.translate_languages,
    );
    let inverse = st.translate_inverse.contains(&message.id);
    let fetching = st.translate_fetching.contains(&message.id);
    let has = zocket_protocol::translation_text(&message.raw, &language).is_some();
    let translated =
        zocket_protocol::show_translated_mark(true, own, system, fetching, room_on, inverse, has);
    let body = zocket_protocol::translated_body(
        true,
        own,
        system,
        room_on,
        inverse,
        &message.raw,
        &language,
    );
    let rewrite = !system && (own || zocket_protocol::show_translation(room_on, inverse));
    let raw = rewrite.then(|| zocket_protocol::translate_attachments(&message.raw, &language, &me));
    TranslateChrome {
        body,
        translated,
        translating: fetching && translated,
        raw,
    }
}

fn action_icon(class: &str) -> String {
    let name = class.trim();
    if name.is_empty() {
        return String::new();
    }
    let name = name.strip_prefix("icon-").unwrap_or(name);
    let name = match name {
        "videocam" => "video",
        "cancel" => "cross",
        other => other,
    };
    if crate::icons::exists(name) {
        name.to_string()
    } else {
        String::new()
    }
}

fn link_rows(message: &zocket_protocol::ChatMessage, lang: &str) -> Vec<crate::MsgAction> {
    zocket_protocol::action_links(&message.raw)
        .into_iter()
        .map(|link| {
            let label = if link.label_key.is_empty() {
                link.label
            } else {
                t(lang, &link.label_key)
            };
            crate::MsgAction {
                id: link.id.into(),
                label: label.into(),
                icon: action_icon(&link.icon).into(),
            }
        })
        .collect()
}

fn snippet_caption(lang: &str, message: &zocket_protocol::ChatMessage, list: bool) -> SharedString {
    if !list {
        return SharedString::default();
    }
    let name = text(&message.raw, "/snippetName");
    if name.is_empty() {
        return SharedString::default();
    }
    format!("{}: {name}", t(lang, "Snippet_name")).into()
}

/// Pinned indicator on top of a pinned message. Empty when not pinned.
/// There was no indicator at all: pinning changed nothing on screen.
fn pinned_label(lang: &str, raw: &Value) -> SharedString {
    if raw.get("pinned").and_then(|value| value.as_bool()) != Some(true) {
        return SharedString::default();
    }
    let by = text(raw, "/pinnedBy/username");
    if lang.starts_with("ja") {
        if by.is_empty() {
            "ピン留め済み".into()
        } else {
            format!("{by}がピン留め").into()
        }
    } else if by.is_empty() {
        "Pinned".into()
    } else {
        format!("Pinned by {by}").into()
    }
}

/// Clear unpin label. The catalog's ピン留めを外す read as unclear, so the
/// menu says ピン留めを解除 in Japanese.
fn unpin_label(lang: &str) -> String {
    if lang.starts_with("ja") {
        "ピン留めを解除".to_string()
    } else {
        t(lang, "Unpin_Message")
    }
}

fn room_subscribed(st: &crate::State, room_id: &str) -> bool {
    let id = if room_id.is_empty() {
        st.selected.as_str()
    } else {
        room_id
    };
    st.rooms
        .iter()
        .any(|room| room.id == id && room.sub.is_object())
}

/// Same-author grouping inside `Message_GroupingPeriod` (seconds, server
/// setting; 300 by default, so a 4-minute gap still groups). A file or
/// attachment message keeps its header, like the official client: an
/// upload grouped under the previous row reads as part of that message.
fn is_sequential(
    new_day: bool,
    system: bool,
    prev: &zocket_protocol::ChatMessage,
    message: &zocket_protocol::ChatMessage,
    uid: &str,
    period: i64,
) -> bool {
    // Only an upload breaks grouping. Link previews and quotes also live
    // in `attachments`, and those group like plain text.
    fn has_file(message: &zocket_protocol::ChatMessage) -> bool {
        message.raw.get("file").is_some()
    }
    !new_day
        && !system
        && prev.kind.is_empty()
        && message.kind.is_empty()
        && !has_file(prev)
        && !has_file(message)
        && text(&prev.raw, "/u/_id") == uid
        && (minutes(&message.ts) - minutes(&prev.ts)).abs() < period
}

/// Hash the arrival state of just the pictures this message references:
/// its sender/editor/quote-author avatars, attachment and preview images
/// (plus video posters), and click-to-load (`forced_images`) state. Every
/// referenced URL or username appears as a string somewhere in the raw
/// message, so walking the strings covers attachments, quotes, previews
/// and PDFs without re-deriving each row builder's lookups. A batch of
/// avatars landing then rebuilds only the rows that show them.
fn hash_media_refs(
    st: &crate::State,
    value: &Value,
    h: &mut std::collections::hash_map::DefaultHasher,
) {
    use std::hash::Hash;
    match value {
        Value::String(text) => {
            if let Some(image) = st.images.get(text) {
                text.hash(h);
                image.is_some().hash(h);
            }
            let poster = poster_key(text);
            if let Some(image) = st.images.get(&poster) {
                poster.hash(h);
                image.is_some().hash(h);
            }
            if st.forced_images.contains(text) {
                text.hash(h);
                true.hash(h);
            }
            if let Some(image) = st.avatars.get(text) {
                text.hash(h);
                image.is_some().hash(h);
            }
        }
        Value::Array(items) => {
            for item in items {
                hash_media_refs(st, item, h);
            }
        }
        Value::Object(map) => {
            for item in map.values() {
                hash_media_refs(st, item, h);
            }
        }
        _ => {}
    }
}


/// Hash a JSON value without allocating its string form (the old
/// fingerprint stringified every loaded message on every repaint).
fn hash_value(value: &Value, h: &mut std::collections::hash_map::DefaultHasher) {
    use std::hash::Hash;
    match value {
        Value::Null => 0u8.hash(h),
        Value::Bool(b) => { 1u8.hash(h); b.hash(h); }
        Value::Number(n) => { 2u8.hash(h); n.to_string().hash(h); }
        Value::String(t) => { 3u8.hash(h); t.hash(h); }
        Value::Array(items) => {
            4u8.hash(h);
            items.len().hash(h);
            for item in items { hash_value(item, h); }
        }
        Value::Object(map) => {
            5u8.hash(h);
            map.len().hash(h);
            for (key, item) in map { key.hash(h); hash_value(item, h); }
        }
    }
}

pub fn messages(ui: &App, state: &Shared) {
    if defer_repaint(state) {
        return;
    }
    let jobs = crate::otr::reveal_all(state);
    crate::otr::dispatch_acks(state, jobs);
    let scale = ui_scale(ui);
    {
        // LINE-style announce banner: latest 📢 in the loaded history,
        // repainted with the list so realtime reaction changes land here.
        let st = state.borrow();
        let current = crate::announce::current(&st.messages, &st.selected, &st.announce_hidden);
        match current {
            Some(message) => {
                let author = if message.name.is_empty() {
                    message.username.clone()
                } else {
                    message.name.clone()
                };
                let snippet = message
                    .text
                    .lines()
                    .next()
                    .unwrap_or("")
                    .trim()
                    .to_string();
                ui.set_announce_id(message.id.clone().into());
                ui.set_announce_author(author.into());
                ui.set_announce_text(snippet.into());
            }
            None => {
                ui.set_announce_id("".into());
                ui.set_announce_author("".into());
                ui.set_announce_text("".into());
            }
        }
    }
    let st = state.borrow();
    let flags = apply_render_flags(ui, &st);
    let highlights = prefs::highlight_words(&merged_prefs(&st));
    let clock = clock_mode(flags);
    let lang = st.lang.as_str();
    let me = st.my_username();
    let real = real_names(&st);
    let period = st
        .settings
        .get("Message_GroupingPeriod")
        .and_then(|v| v.as_i64())
        .unwrap_or(300);
    let since = st.room().filter(|room| room.unread > 0).and_then(|room| {
        room.sub
            .get("ls")
            .map(|v| zocket_protocol::ts_string(Some(v)))
    });
    let mut out = Vec::new();
    let mut bodies = HashMap::new();
    if st.history_more {
        out.push(Msg {
            id: if st.history_loading {
                "__loading"
            } else {
                "__more"
            }
            .into(),
            ..Default::default()
        });
    } else if st.history_start {
        out.push(Msg {
            id: "__start".into(),
            ..Default::default()
        });
    }
    let room_broadcast = st.room().is_some_and(|room| is_broadcast(&room.room));
    let column = text_column(ui);
    // Everything that changes how every row is built. Pictures are NOT
    // in here: the old global avatar/image counts rebuilt all 50 rows on
    // every batch that arrived while a room was opening, which is what
    // made scrolling stutter for seconds. Each row hashes only the
    // pictures it actually references (see `hash_media_refs`).
    let context_fp = {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        st.selected.hash(&mut h);
        column.to_bits().hash(&mut h);
        scale.to_bits().hash(&mut h);
        lang.hash(&mut h);
        real.hash(&mut h);
        flags.clock_mode.hash(&mut h);
        period.hash(&mut h);
        room_broadcast.hash(&mut h);
        highlights.hash(&mut h);
        flags.hide_usernames.hash(&mut h);
        flags.hide_avatars.hash(&mut h);
        flags.convert_ascii.hash(&mut h);
        flags.auto_image_load.hash(&mut h);
        flags.collapse_media.hash(&mut h);
        flags.use_emojis.hash(&mut h);
        flags.message_view_mode.hash(&mut h);
        h.finish()
    };
    let mut fingerprints: Vec<u64> = Vec::new();
    if !out.is_empty() {
        fingerprints.push(if st.history_loading { 1 } else { 2 });
    }
    let mut previous: Option<&zocket_protocol::ChatMessage> = None;
    let mut previous_day = String::new();
    let mut unread_marked = false;
    for message in &st.messages {
        let day = i18n::day(lang, &message.ts);
        let new_day = day != previous_day;
        previous_day = day.clone();
        let uid = text(&message.raw, "/u/_id");
        let rendered = system_render(lang, message);
        let system = rendered.is_some();
        let (mut shown, otr_mark) = crate::otr::shown(&st, message);
        let chrome = translate_chrome(&st, message, system);
        if chrome.body.is_some() && otr_mark.is_empty() {
            shown = chrome.body.clone().unwrap_or_default();
        }
        if !system && flags.use_emojis && flags.convert_ascii {
            shown = emoji::convert_ascii(&shown);
        }
        // Broadcast rooms set `isSequential` false (`message.js`), so each row keeps
        // its avatar. That is where `js-reply-broadcast` sits.
        let sequential = !room_broadcast
            && match previous {
                Some(prev) => is_sequential(new_day, system, prev, message, &uid, period),
                None => false,
            };
        previous = Some(message);
        let first_unread = !unread_marked
            && since
                .as_deref()
                .map(|ls| message.ts.as_str() > ls)
                .unwrap_or(false)
            && message.username != me;
        if first_unread {
            unread_marked = true;
        }
        let roles = visible_roles(&st, &uid);
        let receipt = receipt_of(&st, &message.raw);
        let (edited, edited_by, edited_avatar) = editor_of(&st, &message.raw, system);
        let fingerprint = {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            context_fp.hash(&mut h);
            hash_value(&message.raw, &mut h);
            shown.hash(&mut h);
            sequential.hash(&mut h);
            if new_day {
                day.hash(&mut h);
            }
            first_unread.hash(&mut h);
            system.hash(&mut h);
            roles.hash(&mut h);
            receipt.hash(&mut h);
            edited_by.hash(&mut h);
            otr_mark.hash(&mut h);
            chrome.translated.hash(&mut h);
            chrome.translating.hash(&mut h);
            hash_media_refs(&st, &message.raw, &mut h);
            if shown.contains(':') || message.raw.get("reactions").is_some() {
                emoji::custom_gen().hash(&mut h);
            }
            h.finish()
        };
        fingerprints.push(fingerprint);
        let cached = MSG_CACHE.with(|cache| {
            cache
                .borrow()
                .get(&message.id)
                .filter(|(fp, _, _)| *fp == fingerprint)
                .map(|(_, row, body)| (row.clone(), body.clone()))
        });
        if let Some((mut row, body)) = cached {
            if let Some(body) = body {
                bodies.insert(message.id.clone(), body);
            }
            // Permissions/settings are not in the fingerprint.
            row.can_delete = can_delete_message(&st, message);
            out.push(row);
            continue;
        }
        let names: Vec<(String, String)> = message
            .raw
            .get("mentions")
            .and_then(|v| v.as_array())
            .into_iter()
            .flatten()
            .map(|m| (text(m, "/username"), text(m, "/name")))
            .collect();
        let channels: Vec<String> = message
            .raw
            .get("channels")
            .and_then(|v| v.as_array())
            .into_iter()
            .flatten()
            .map(|channel| text(channel, "/name"))
            .filter(|name| !name.is_empty())
            .collect();
        let pattern = st
            .settings
            .get("UTF8_Names_Validation")
            .and_then(|v| v.as_str())
            .unwrap_or("[0-9a-zA-Z-_.]+");
        let mention_ctx = markdown::Mentions {
            me: &me,
            names: &names,
            channels: &channels,
            use_real_name: real,
            pattern,
            emojis: flags.use_emojis,
            at_mentions: true,
        };
        let (body_text, flowed) = if system {
            (shown.clone(), None)
        } else {
            laid_body(&st, &shown, &mention_ctx, column, &highlights)
        };
        let flow_height = flowed
            .as_ref()
            .map(|lines| flow::height(lines))
            .unwrap_or(0.0);
        if let Some(lines) = &flowed {
            bodies.insert(message.id.clone(), flow::body_from_lines(lines, column));
        }
        let attachment_overlay = chrome.raw.as_ref().map(|raw| zocket_protocol::ChatMessage {
            raw: raw.clone(),
            ..message.clone()
        });
        let attachment_source = attachment_overlay.as_ref().unwrap_or(message);
        let attachment_rows =
            attachments(&st, attachment_source, &mention_ctx, column, scale, flags);
        let (body, plain) = match &rendered {
            Some((markdown, plain)) => (markdown.clone(), plain.clone()),
            None => (markdown::to_styled(&body_text, &mention_ctx), shown.clone()),
        };
        let display = if real && !message.name.is_empty() {
            message.name.clone()
        } else {
            message.username.clone()
        };
        let row = Msg {
            id: message.id.clone().into(),
            name: display.into(),
            username: if real {
                message.username.clone().into()
            } else {
                "".into()
            },
            time: i18n::message_time(lang, &message.ts, clock).into(),
            avatar: avatar_for(&st, &message.username),
            roles: model(roles),
            body: slint::StyledText::from_markdown(&body)
                .unwrap_or_else(|_| slint::StyledText::from_plain_text(&plain)),
            plain: plain.into(),
            flow: flowed.is_some(),
            lines: model(message_lines(flowed.unwrap_or_default(), scale)),
            flow_height,
            system,
            sequential,
            day: if new_day { day.into() } else { "".into() },
            first_unread,
            edited,
            edited_by,
            edited_avatar,
            attachments: model(attachment_rows),
            previews: model(link_previews(&st, message, flags, column)),
            reactions: model(reactions(message, &me, lang, scale)),
            otr: otr_mark.into(),
            receipt,
            links: model(link_rows(message, lang)),
            translated: chrome.translated,
            translating: chrome.translating,
            broadcast_reply: broadcast_reply_of(&st, message),
            snippet_label: SharedString::default(),
            pinned_label: pinned_label(lang, &message.raw),
            can_delete: can_delete_message(&st, message),
            ..location_fields(&st, &message.raw)
        };
        MSG_CACHE.with(|cache| {
            cache.borrow_mut().insert(
                message.id.clone(),
                (fingerprint, row.clone(), bodies.get(&message.id).cloned()),
            );
        });
        out.push(row);
    }
    if st.history_next {
        // `.wrapper.has-more-next` pads 24px so the jump bar does not cover the last line.
        out.push(Msg {
            id: "__pad".into(),
            ..Default::default()
        });
        fingerprints.push(3);
    }
    // Prune the cache to the room on screen.
    MSG_CACHE.with(|cache| {
        let ids: HashSet<&str> = out.iter().map(|row| row.id.as_str()).collect();
        cache.borrow_mut().retain(|id, _| ids.contains(id.as_str()));
    });
    apply_message_rows(ui, out, fingerprints);
    ui.set_history_loading(st.history_loading && st.messages.is_empty());
    ui.set_history_start(st.history_start);
    ui.set_history_unseen(st.history_unseen);
    ui.set_history_next(st.history_next);
    ui.set_highlight_id(st.highlight.clone().into());
    drop(st);
    store_room_bodies(state, bodies);
    paint_selection(ui, state);
    typing(ui, state);
    paint_reply(ui, state);
    paint_receipts(ui, state);
    refresh_tools(ui, state);
}

/// Write built rows into the list model touching only what changed: rows
/// whose fingerprint moved are replaced in place, appended rows are pushed,
/// and anything else (room switch, older history prepended) replaces the
/// model wholesale. In-place writes keep the row delegates alive, which is
/// what a selection drag or a scroll position hangs on to.
fn apply_message_rows(ui: &App, out: Vec<Msg>, fingerprints: Vec<u64>) {
    let applied: Vec<(String, u64)> = out
        .iter()
        .map(|row| row.id.to_string())
        .zip(fingerprints.iter().copied())
        .collect();
    let previous = MSG_APPLIED.with(|rows| rows.borrow().clone());
    let current = ui.get_messages();
    let same_prefix = previous.len() <= applied.len()
        && previous
            .iter()
            .zip(applied.iter())
            .all(|(old, new)| old.0 == new.0)
        && current.row_count() == previous.len();
    if same_prefix && !previous.is_empty() {
        for (index, ((_, old_fp), row)) in previous.iter().zip(out.iter()).enumerate() {
            if *old_fp != fingerprints[index] {
                current.set_row_data(index, row.clone());
            }
        }
        for row in out.iter().skip(previous.len()) {
            let _ = current.push_row(row.clone());
        }
    } else {
        ui.set_messages(model(out));
    }
    MSG_APPLIED.with(|rows| *rows.borrow_mut() = applied);
}

/// `.reply-preview`: author username and the message text, above the field.
pub fn paint_reply(ui: &App, state: &Shared) {
    let st = state.borrow();
    let reply = st
        .reply
        .as_ref()
        .filter(|reply| reply.room_id == st.selected);
    if let Some(reply) = reply {
        ui.set_reply_open(true);
        ui.set_reply_author(reply.author.clone().into());
        ui.set_reply_text(reply.text.clone().into());
    } else {
        ui.set_reply_open(false);
        ui.set_reply_author(SharedString::default());
        ui.set_reply_text(SharedString::default());
    }
}

/// `/snippet/:id/:name` replaces the room center.
pub fn paint_snippet(ui: &App, state: &Shared) {
    let st = state.borrow();
    let Some(open) = st.snippet.as_ref() else {
        ui.set_snippet_open(false);
        return;
    };
    let username = open.username.clone();
    ui.set_snippet_open(true);
    ui.set_snippet_user(username.clone().into());
    ui.set_snippet_file(open.name.clone().into());
    ui.set_snippet_added(open.when.clone().into());
    ui.set_snippet_body(open.body.clone().into());
    ui.set_snippet_avatar(avatar_for(&st, &username));
}

/// Message info (`readReceipts.html`).
pub fn paint_receipts(ui: &App, state: &Shared) {
    let st = state.borrow();
    let Some(open) = st.receipts.as_ref() else {
        ui.set_receipt_open(false);
        ui.set_receipt_loading(false);
        ui.set_receipt_rows(model(Vec::new()));
        return;
    };
    let real = st.setting_bool("UI_Use_Real_Name", false);
    let lang = st.lang.clone();
    let rows = open
        .rows
        .iter()
        .map(|row| {
            let name = zocket_protocol::receipt_display_name(real, &row.name, &row.username);
            ReceiptRow {
                name: name.into(),
                time: i18n::receipt_stamp(&lang, &row.ts).into(),
                avatar: avatar_for(&st, &row.username),
            }
        })
        .collect();
    let loading = open.loading;
    drop(st);
    ui.set_receipt_open(true);
    ui.set_receipt_loading(loading);
    ui.set_receipt_rows(model(rows));
}

fn receipt_of(st: &crate::State, raw: &Value) -> SharedString {
    zocket_protocol::receipt_mark(st.setting_bool("Message_Read_Receipt_Enabled", false), raw)
        .into()
}

fn strip_em(template: &str) -> String {
    template.replace("<em>", "").replace("</em>", "")
}

struct AttachmentPaint<'a> {
    st: &'a crate::State,
    mentions: &'a markdown::Mentions<'a>,
    column: f32,
    scale: f32,
    flags: prefs::RenderFlags,
}

fn attachments(
    st: &crate::State,
    message: &zocket_protocol::ChatMessage,
    mention_ctx: &markdown::Mentions,
    column: f32,
    scale: f32,
    flags: prefs::RenderFlags,
) -> Vec<Attachment> {
    let mut out = Vec::new();
    let Some(list) = message
        .raw
        .get("attachments")
        .and_then(|value| value.as_array())
    else {
        return out;
    };
    let ctx = AttachmentPaint {
        st,
        mentions: mention_ctx,
        column,
        scale,
        flags,
    };
    for (index, attachment) in list.iter().enumerate() {
        push_attachment(
            &ctx,
            &message.raw,
            attachment,
            index as i32,
            0,
            "",
            &mut out,
        );
    }
    out
}

/// One attachment row. Quotes (`message_link`, or any non-file block) walk
/// nested `attachments` the way `messageAttachment.html` includes itself.
/// `file_index` is the top-level JSON index (`-1` once nested). `nest` indents
/// a quoted message's own attachments.
fn push_attachment(
    ctx: &AttachmentPaint<'_>,
    message: &serde_json::Value,
    attachment: &serde_json::Value,
    file_index: i32,
    nest: i32,
    parent_link: &str,
    out: &mut Vec<Attachment>,
) {
    if nest > 8 {
        return;
    }
    let st = ctx.st;
    let mention_ctx = ctx.mentions;
    let column = ctx.column;
    let scale = ctx.scale;
    let flags = ctx.flags;
    let lang = st.lang.as_str();
    let clock = clock_mode(flags);
    if let Some(media) = attachment_media(attachment) {
        let title = format!("{}: {}", t(lang, "Attachment_File_Uploaded"), media.title);
        let chevron = attachment_collapsed(attachment);
        let collapsed = attachment.get("collapsed").and_then(|v| v.as_bool());
        let download = attachment
            .get("downloadImages")
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
            || st.forced_images.contains(&media.image_url);
        let paint = crate::gallery::image_paint(
            flags.auto_image_load,
            flags.collapse_media,
            collapsed,
            download,
        );
        let link = if nest > 0 {
            parent_link.to_string()
        } else {
            String::new()
        };
        let row = match media.kind {
            MediaKind::Audio if paint == crate::gallery::ImagePaint::Collapsed => Attachment {
                kind: "file".into(),
                title: title.into(),
                description: media.description.into(),
                file_index,
                nest,
                link: link.into(),
                collapsed: chevron,
                ..Default::default()
            },
            MediaKind::Audio => Attachment {
                kind: "audio".into(),
                title: title.into(),
                text: "0:00".into(),
                description: media.description.into(),
                file_index,
                nest,
                link: link.into(),
                collapsed: chevron,
                ..Default::default()
            },
            MediaKind::Image if paint == crate::gallery::ImagePaint::Collapsed => Attachment {
                kind: "file".into(),
                title: title.into(),
                // The caption sits inside the figure, which `unless mediaCollapsed` removes.
                description: String::new().into(),
                file_index,
                nest,
                link: link.into(),
                collapsed: chevron,
                ..Default::default()
            },
            MediaKind::Image if paint == crate::gallery::ImagePaint::ClickToLoad => Attachment {
                kind: "click".into(),
                title: title.into(),
                text: "click to load".into(),
                description: media.description.into(),
                file_index,
                nest,
                link: link.into(),
                collapsed: chevron,
                ..Default::default()
            },
            MediaKind::Image => {
                let image = st.images.get(&media.image_url).and_then(|i| i.clone());
                let (mut w, mut h) = (
                    (if media.width > 0.0 {
                        media.width
                    } else {
                        320.0
                    }) as f32,
                    (if media.height > 0.0 {
                        media.height
                    } else {
                        200.0
                    }) as f32,
                );
                if h > 200.0 {
                    w *= 200.0 / h;
                    h = 200.0;
                }
                if w > 480.0 {
                    h *= 480.0 / w;
                    w = 480.0;
                }
                Attachment {
                    kind: "image".into(),
                    title: title.into(),
                    description: media.description.into(),
                    image: image.unwrap_or_default(),
                    image_width: w,
                    image_height: h,
                    file_index,
                    nest,
                    link: link.into(),
                    collapsed: chevron,
                    ..Default::default()
                }
            }
            MediaKind::Video if paint == crate::gallery::ImagePaint::Collapsed => Attachment {
                kind: "file".into(),
                title: title.into(),
                description: media.description.into(),
                file_index,
                nest,
                link: link.into(),
                collapsed: chevron,
                ..Default::default()
            },
            MediaKind::Video => {
                let source = attachment_video_url(attachment);
                let poster = st
                    .images
                    .get(&poster_key(&source))
                    .and_then(|image| image.clone());
                let (pixel_w, pixel_h) = poster
                    .as_ref()
                    .map(|image| {
                        let size = image.size();
                        (size.width, size.height)
                    })
                    .unwrap_or((0, 0));
                let (width, height) =
                    video_box(pixel_w, pixel_h, column, flags.message_view_mode == 2);
                Attachment {
                    kind: "video".into(),
                    title: title.into(),
                    text: "0:00".into(),
                    description: media.description.into(),
                    image: poster.unwrap_or_default(),
                    image_width: width,
                    image_height: height,
                    file_index,
                    nest,
                    link: link.into(),
                    collapsed: chevron,
                    ..Default::default()
                }
            }
            MediaKind::File => pdf_page(ctx, message, attachment, file_index, nest, &link)
                .unwrap_or(Attachment {
                    kind: "file".into(),
                    title: title.into(),
                    description: media.description.into(),
                    file_index,
                    nest,
                    link: link.into(),
                    collapsed: chevron,
                    ..Default::default()
                }),
        };
        out.push(row);
        return;
    }
    let author = text(attachment, "/author_name");
    let quote_width = (column - 15.0 * (nest as f32 + 1.0)).max(40.0);
    let (quote, flowed) = laid_body(
        st,
        &with_ascii(flags, &text(attachment, "/text")),
        mention_ctx,
        quote_width,
        &[],
    );
    let link = text(attachment, "/message_link");
    let flow_height = flowed
        .as_ref()
        .map(|lines| flow::height(lines))
        .unwrap_or(0.0);
    let body = markdown::to_styled(&quote, mention_ctx);
    let rich = flowed.is_none() && !quote.is_empty();
    let empty = author.is_empty() && quote.is_empty() && link.is_empty();
    if !empty {
        out.push(Attachment {
            kind: "quote".into(),
            author: author.clone().into(),
            author_avatar: avatar_for(st, &author),
            time: attachment
                .get("ts")
                .map(|ts| i18n::attachment_time(lang, &zocket_protocol::ts_string(Some(ts)), clock))
                .unwrap_or_default()
                .into(),
            text: quote.clone().into(),
            link: link.clone().into(),
            flow: flowed.is_some(),
            lines: model(message_lines(flowed.unwrap_or_default(), scale)),
            flow_height,
            rich,
            body: slint::StyledText::from_markdown(&body)
                .unwrap_or_else(|_| slint::StyledText::from_plain_text(&quote)),
            file_index: -1,
            nest,
            ..Default::default()
        });
    }
    let child_link = if link.is_empty() {
        parent_link
    } else {
        link.as_str()
    };
    let child_nest = if empty { nest } else { nest + 1 };
    for child in attachment
        .get("attachments")
        .and_then(|value| value.as_array())
        .into_iter()
        .flatten()
    {
        push_attachment(ctx, message, child, -1, child_nest, child_link, out);
    }
}

/// Page 1 of a PDF attachment. `None` when the canvas is hidden or the file
/// could not be rendered (the caller keeps the title and download).
fn pdf_page(
    ctx: &AttachmentPaint<'_>,
    message: &Value,
    attachment: &Value,
    file_index: i32,
    nest: i32,
    link: &str,
) -> Option<Attachment> {
    let href = pdf_canvas_link(message, attachment)?;
    let slot = ctx.st.images.get(href);
    let failed =
        slot.is_some_and(|image| image.as_ref().is_some_and(|image| image.size().width == 0));
    if failed {
        return None;
    }
    let image = slot.and_then(|image| image.clone()).unwrap_or_default();
    let size = image.size();
    let (mut width, mut height) = (size.width as f32, size.height as f32);
    if width > 0.0 && height > 0.0 {
        let max_w = (ctx.column - 15.0 * (nest as f32 + 1.0)).max(40.0);
        if width > max_w {
            height *= max_w / width;
            width = max_w;
        }
    }
    let media = attachment_media(attachment)?;
    let title = format!(
        "{}: {}",
        t(ctx.st.lang.as_str(), "Attachment_File_Uploaded"),
        media.title
    );
    Some(Attachment {
        kind: "pdf".into(),
        title: title.into(),
        description: media.description.into(),
        image,
        image_width: width,
        image_height: height,
        file_index,
        nest,
        link: link.into(),
        collapsed: attachment_collapsed(attachment),
        ..Default::default()
    })
}

pub(crate) fn embed_policy(st: &crate::State, flags: prefs::RenderFlags) -> EmbedPolicy {
    EmbedPolicy {
        api_embed: embed_enabled(st.settings.get("API_Embed")),
        disabled_for: st.setting_str("API_EmbedDisabledFor", ""),
        collapse_media: flags.collapse_media,
        auto_image_load: flags.auto_image_load,
        // `Meteor.Device.isPhone()` is false in this desktop client.
        phone: false,
        save_mobile: flags.save_mobile,
    }
}

fn viewer_can_hide(st: &crate::State, message: &zocket_protocol::ChatMessage) -> bool {
    let my_id = st
        .me
        .get("_id")
        .and_then(|value| value.as_str())
        .unwrap_or("");
    let author_id = message
        .raw
        .pointer("/u/_id")
        .and_then(|value| value.as_str())
        .unwrap_or("");
    let own = crate::editmsg::is_own(author_id, &message.username, my_id, &st.my_username());
    can_hide_preview(
        own,
        st.setting_bool("Message_AllowEditing", true),
        st.can("edit-message"),
    )
}

fn link_previews(
    st: &crate::State,
    message: &zocket_protocol::ChatMessage,
    flags: prefs::RenderFlags,
    column: f32,
) -> Vec<LinkPreview> {
    let policy = embed_policy(st, flags);
    let can_hide = viewer_can_hide(st, message);
    let compact = flags.message_view_mode == 2;
    message_previews(&message.raw, &policy)
        .into_iter()
        .map(|preview| {
            let kind = zocket_protocol::row_kind(&preview);
            let play = match kind {
                "audio" => format!("u:{}:{}", message.id, preview.index),
                "video" => format!("v:{}:{}", message.id, preview.index),
                _ => String::new(),
            };
            let cached = st
                .images
                .get(&preview.image)
                .and_then(|image| image.clone());
            let poster = if preview.kind == PreviewKind::Video {
                st.images
                    .get(&poster_key(&preview.player))
                    .and_then(|image| image.clone())
            } else {
                None
            };
            let (image, width, height, frame_w, frame_h) = match preview.kind {
                PreviewKind::Video => {
                    let (pixel_w, pixel_h) = poster
                        .as_ref()
                        .map(|image| {
                            let size = image.size();
                            (size.width, size.height)
                        })
                        .unwrap_or((0, 0));
                    let (width, height) = video_box(pixel_w, pixel_h, column, compact);
                    (poster.unwrap_or_default(), width, height, 0.0, 0.0)
                }
                PreviewKind::Frame => {
                    let (width, height) = if preview.frame_src.is_empty() {
                        (0.0, 0.0)
                    } else {
                        frame_box(preview.frame_w, preview.frame_h, column, compact)
                    };
                    (slint::Image::default(), 0.0, 0.0, width, height)
                }
                PreviewKind::Sandstorm => {
                    let (pixel_w, pixel_h) = cached
                        .as_ref()
                        .map(|image| {
                            let size = image.size();
                            (size.width, size.height)
                        })
                        .unwrap_or((0, 0));
                    let (width, height) = if preview.image.is_empty() {
                        (0.0, 0.0)
                    } else {
                        grain_icon_box(pixel_w, pixel_h)
                    };
                    (cached.unwrap_or_default(), width, height, 0.0, 0.0)
                }
                _ => {
                    let show_slot = !preview.image.is_empty()
                        && !preview.collapsed
                        && !preview.click_to_load
                        && (cached.is_some() || preview.kind == PreviewKind::Image);
                    let (width, height) = if show_slot {
                        let (pixel_w, pixel_h) = cached
                            .as_ref()
                            .map(|image| {
                                let size = image.size();
                                (size.width, size.height)
                            })
                            .unwrap_or((0, 0));
                        image_box(pixel_w, pixel_h, preview.image_cap, column.max(1.0))
                    } else {
                        (0.0, 0.0)
                    };
                    (cached.unwrap_or_default(), width, height, 0.0, 0.0)
                }
            };
            LinkPreview {
                index: preview.index as i32,
                url: preview.url.into(),
                site: preview.site.into(),
                site_href: preview.site_href.into(),
                title: preview.title.into(),
                title_href: preview.title_href.into(),
                author: preview.author.into(),
                author_href: preview.author_href.into(),
                description: preview.description.into(),
                image,
                image_width: width,
                image_height: height,
                kind: kind.into(),
                collapsed: preview.collapsed,
                can_hide,
                play: play.into(),
                frame_width: frame_w,
                frame_height: frame_h,
            }
        })
        .collect()
}

fn ui_scale(ui: &App) -> f32 {
    let scale = ui.window().scale_factor();
    if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    }
}

fn reactions(
    message: &zocket_protocol::ChatMessage,
    me: &str,
    lang: &str,
    scale: f32,
) -> Vec<Reaction> {
    message
        .raw
        .get("reactions")
        .and_then(|v| v.as_object())
        .into_iter()
        .flatten()
        .map(|(name, value)| {
            let users: Vec<String> = crate::strings(value.get("usernames"));
            let short = name.trim_matches(':');
            let image = match emoji::shortcode(short) {
                Some(emoji::Shortcode::Custom { name }) => emoji::custom_image_at(&name, 16, scale),
                Some(emoji::Shortcode::Standard { col, row }) => {
                    emoji::cell_image_at(i32::from(col), i32::from(row), 16, scale)
                }
                None => emoji::cell_image_at(0, 0, 16, scale),
            };
            let emoji = format!(":{short}:");
            let refs: Vec<&str> = users.iter().map(String::as_str).collect();
            let tip = zocket_protocol::reaction_tip(
                &refs,
                me,
                &t(lang, "You"),
                &t(lang, "and"),
                &t(lang, "And_more"),
                &t(lang, "Reacted_with"),
                &emoji,
            );
            Reaction {
                name: emoji.into(),
                image,
                count: users.len() as i32,
                mine: users.iter().any(|user| user == me),
                people: tip.people.into(),
                tail: tip.tail.into(),
            }
        })
        .collect()
}

/// `message.js` `broadcast()` for this message's room.
fn broadcast_reply_of(st: &crate::State, message: &zocket_protocol::ChatMessage) -> bool {
    let room_id = if message.room_id.is_empty() {
        st.selected.as_str()
    } else {
        message.room_id.as_str()
    };
    let broadcast = st
        .rooms
        .iter()
        .find(|room| room.id == room_id)
        .is_some_and(|room| is_broadcast(&room.room));
    let private = message
        .raw
        .get("private")
        .and_then(|value| value.as_bool())
        .unwrap_or(false);
    let author = text(&message.raw, "/u/_id");
    let me = st
        .me
        .get("_id")
        .and_then(|value| value.as_str())
        .unwrap_or("");
    zocket_protocol::show_broadcast_reply(broadcast, private, &message.kind, &author, me)
}

pub(crate) fn message_lines(lines: Vec<flow::Line>, scale: f32) -> Vec<MsgLine> {
    lines
        .into_iter()
        .map(|line| MsgLine {
            big: line.big,
            y: line.y,
            h: line.h,
            center: line.center,
            code: line.code,
            code_first: line.code_first,
            code_last: line.code_last,
            code_w: line.code_w,
            pieces: model(
                line.pieces
                    .into_iter()
                    .map(|piece| {
                        let scene = piece.math.as_ref();
                        MsgPiece {
                            kind: piece.kind.into(),
                            text: piece.text.clone().into(),
                            body: if piece.kind == "text" {
                                slint::StyledText::from_markdown(&piece.text).unwrap_or_else(|_| {
                                    slint::StyledText::from_plain_text(&piece.text)
                                })
                            } else {
                                slint::StyledText::from_plain_text("")
                            },
                            mention: piece.mention.into(),
                            image: if piece.kind != "emoji" {
                                slint::Image::default()
                            } else if piece.custom.is_empty() {
                                emoji::cell_image_at(
                                    piece.col,
                                    piece.row,
                                    if piece.big {
                                        emoji::JUMBO_PX
                                    } else {
                                        emoji::DISPLAY_PX
                                    },
                                    scale,
                                )
                            } else {
                                emoji::custom_image_at(
                                    &piece.custom,
                                    if piece.big {
                                        emoji::JUMBO_PX
                                    } else {
                                        emoji::DISPLAY_PX
                                    },
                                    scale,
                                )
                            },
                            big: piece.big,
                            indent: piece.indent,
                            trail: piece.trail,
                            highlight: piece.highlight,
                            glyphs: model(math_glyphs(scene)),
                            rules: model(math_rules(scene)),
                            math_w: scene.map(|scene| scene.width).unwrap_or(0.0),
                            math_h: scene.map(|scene| scene.height).unwrap_or(0.0),
                            shift: piece.shift,
                            error_text: scene
                                .map(|scene| scene.error_text.as_str())
                                .unwrap_or("")
                                .into(),
                            pad_x: scene.map(|scene| scene.pad_x).unwrap_or(0.0),
                            pad_y: scene.map(|scene| scene.pad_y).unwrap_or(0.0),
                            w: piece.w,
                            code_block: piece.code_block,
                            color: piece.color.into(),
                        }
                    })
                    .collect(),
            ),
        })
        .collect()
}

fn math_glyphs(scene: Option<&crate::katex::Scene>) -> Vec<MathGlyph> {
    scene
        .map(|scene| {
            scene
                .glyphs
                .iter()
                .map(|glyph| MathGlyph {
                    text: glyph.text.as_str().into(),
                    x: glyph.x,
                    y: glyph.y,
                    size: glyph.size,
                    italic: glyph.italic,
                    bold: glyph.bold,
                    family: glyph.family.as_str().into(),
                    custom_color: glyph.color.is_some(),
                    color: glyph.color.map_or(slint::Color::default(), |rgb| {
                        slint::Color::from_rgb_u8(rgb.0, rgb.1, rgb.2)
                    }),
                    href: glyph.href.as_str().into(),
                })
                .collect()
        })
        .unwrap_or_default()
}

fn math_rules(scene: Option<&crate::katex::Scene>) -> Vec<MathRule> {
    scene
        .map(|scene| {
            scene
                .rules
                .iter()
                .filter(|rule| rule.kind == 0)
                .map(|rule| MathRule {
                    x: rule.x,
                    y: rule.y,
                    w: rule.w,
                    h: rule.h,
                    kind: i32::from(rule.kind),
                    custom_color: rule.color.is_some(),
                    color: rule.color.map_or(slint::Color::default(), |rgb| {
                        slint::Color::from_rgb_u8(rgb.0, rgb.1, rgb.2)
                    }),
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The message column inside `.message` (`x: 70px`, right padding 50px).
pub fn text_column(ui: &App) -> f32 {
    let width = ui.window().size().width as f32 / ui.window().scale_factor();
    let strip = if ui.get_show_servers() { 68.0 } else { 0.0 };
    let flex = if ui.get_flex_open() {
        ui.get_flex_panel_width() as f32
    } else {
        0.0
    };
    let inset = prefs::message_inset(i64::from(ui.get_message_view_mode()));
    (width - strip - 280.0 - flex - inset).max(80.0)
}

pub fn reflow(ui: &App, state: &Shared) {
    let width = text_column(ui);
    let mut st = state.borrow_mut();
    if (width - st.body_width).abs() < 1.0 || st.messages.is_empty() {
        st.body_width = width;
        return;
    }
    st.body_width = width;
    drop(st);
    messages(ui, state);
}

pub fn typing(ui: &App, state: &Shared) {
    let st = state.borrow();
    let label = match st.typing.len() {
        0 => String::new(),
        1 => format!("{} {}", st.typing[0], t(&st.lang, "is_typing")),
        _ => format!("{} {}", st.typing.join(", "), t(&st.lang, "are_typing")),
    };
    ui.set_typing(label.into());
}

fn flex_meta(id: &str) -> (&'static str, &'static str) {
    match id {
        "visitor-info" => ("Visitor_Info", "info-circled"),
        "visitor-history" => ("Past_Chats", "chat"),
        "external-search" => ("Knowledge_Base", "lightbulb"),
        "channel-settings" => ("Room_Info", "info-circled"),
        "rocket-search" => ("Search_Messages", "magnifier"),
        "members-list" => ("Members_List", "team"),
        "addUsers" => ("Add_users", "user-plus"),
        "user-info" => ("User_Info", "user"),
        "uploaded-files-list" => ("Room_uploaded_file_list", "clip"),
        "attachments-all" => ("添付ファイル", "clip"),
        "mentions" => ("Mentions", "at"),
        "starred-messages" => ("Starred_Messages", "star"),
        "pinned-messages" => ("Pinned_Messages", "pin"),
        "snippeted-messages" => ("snippet-message", "code"),
        "autotranslate" => ("Auto_Translate", "language"),
        "keyboard-shortcut-list" => ("Keyboard_Shortcuts_Title", "keyboard"),
        "push-notifications" => ("Notifications_Preferences", "bell"),
        "otr" => ("OTR", "key"),
        "mail-messages" => ("Mail_Messages", "mail"),
        "clean-history" => ("Prune_Messages", "trash"),
        "video" => ("Video Chat", "video"),
        "bbb_video" => ("BBB Video Chat", "video"),
        "livestream" => ("Livestream", "podcast"),
        _ => ("Room_Info", "info-circled"),
    }
}

/// What a flex tab shows. Message lists, members and files come from the
/// calls the 0.74.3 client makes; the note panels stay local.
#[derive(Clone)]
pub enum FlexPayload {
    None,
    Messages(Vec<zocket_protocol::ChatMessage>),
    /// Search tab: provider flags plus the message page.
    ///
    /// `limit` is the value sent as `payload.limit` (`PageSize` when the
    /// payload had none). `page_size` is the step the scroll handler adds.
    Search {
        global: bool,
        /// Load-more step: provider `PageSize` for a room search, 100
        /// for an all-rooms search.
        page_size: i64,
        limit: i64,
        messages: Vec<zocket_protocol::ChatMessage>,
        /// Rooms whose server search failed (results incomplete), and
        /// the error when every room failed.
        rooms_failed: usize,
        rooms_total: usize,
        error: Option<String>,
        cursors: Vec<zocket_protocol::SearchCursor>,
        scanned: usize,
        has_older: bool,
        append: bool,
    },
    Members {
        total: i64,
        records: Vec<Value>,
    },
    Files(Vec<Value>),
    User(Box<UserProfile>),
    Languages(Vec<zocket_protocol::SupportedLanguage>),
}

/// What `load_flex` reads. `search_all` is the global-search checkbox:
/// `None` until the person toggles it.
#[derive(Clone, Copy)]
pub struct FlexRequest<'a> {
    pub id: &'a str,
    pub query: &'a str,
    pub show_all: bool,
    pub username: &'a str,
    pub user_language: &'a str,
    pub search_all: Option<bool>,
    /// Publication limit, or the search `payload.limit`. `0` on search means
    /// the provider page size (`payload.limit || PageSize`). The message
    /// lists use 50 when this is 0.
    pub limit: i64,
    pub search_older: bool,
    pub search_cursors: &'a [zocket_protocol::SearchCursor],
}

/// Loads the open flex tab off the UI thread.
///
/// Starred, pinned, mentions and files are the DDP publications
/// `starredMessages`, `pinnedMessages`, `mentionedMessages` and
/// `roomFilesWithSearchText`. Members is the method `getUsersOfRoom`.
/// Search is `rocketchatSearch.getProvider` then `rocketchatSearch.search`.
thread_local! { pub static PARTIAL: std::cell::RefCell<Option<std::sync::Arc<dyn Fn(Vec<zocket_protocol::ChatMessage>)+Send+Sync>>> = const { std::cell::RefCell::new(None) }; }
thread_local! { pub static PROGRESS: std::cell::RefCell<Option<std::sync::Arc<dyn Fn(usize, usize)+Send+Sync>>> = const { std::cell::RefCell::new(None) }; }
/// Search results are newest first, in both modes, however they
/// arrived (streamed partials, a fresh page, older history appended).
pub(crate) fn sort_search_results(messages: &mut [zocket_protocol::ChatMessage]) {
    messages.sort_by(|a, b| b.ts.cmp(&a.ts).then_with(|| b.id.cmp(&a.id)));
}

/// Whether the server would let this user delete `message`: their own
/// message while deleting is allowed, or a delete/force-delete
/// permission. Drives the system-row trash button and the context
/// menu's delete entry; `ask_delete` re-checks before confirming.
pub(crate) fn can_delete_message(
    st: &crate::State,
    message: &zocket_protocol::ChatMessage,
) -> bool {
    let policy = crate::editmsg::Policy {
        allow_edit: st.setting_bool("Message_AllowEditing", true),
        allow_delete: st.setting_bool("Message_AllowDeleting", true),
        block_edit_minutes: st.setting_i64("Message_AllowEditing_BlockEditInMinutes", 0),
        block_delete_minutes: st.setting_i64("Message_AllowDeleting_BlockDeleteInMinutes", 0),
        can_edit: st.can("edit-message"),
        can_delete: st.can("delete-message"),
        can_force_delete: st.can("force-delete-message"),
        now_secs: chrono::Utc::now().timestamp(),
    };
    let subject = crate::editmsg::Subject {
        own: crate::editmsg::is_own(
            &text(&message.raw, "/u/_id"),
            &message.username,
            &text(&st.me, "/_id"),
            &st.my_username(),
        ),
        system: message.system(),
        ts: &message.ts,
    };
    crate::editmsg::show_delete(&policy, &subject)
}

pub fn load_flex(
    session: &Rc0743Session,
    room: &Room,
    known_rooms: &[String],
    search_cancel: Option<&std::sync::atomic::AtomicBool>,
    request: &FlexRequest<'_>,
) -> (String, String, FlexPayload) {
    let FlexRequest {
        id,
        query,
        show_all,
        username,
        user_language,
        search_all,
        limit,
        search_older,
        search_cursors,
    } = *request;
    let list_limit = if limit > 0 {
        limit
    } else {
        zocket_protocol::FLEX_LIST_LIMIT
    };
    let payload = match id {
        "members-list" => session
            .users_of_room(&room.id, show_all)
            .map(|(total, records)| FlexPayload::Members { total, records })
            .unwrap_or(FlexPayload::Members {
                total: 0,
                records: Vec::new(),
            }),
        "uploaded-files-list" => session
            .room_files(&room.id, query.trim())
            .map(FlexPayload::Files)
            .unwrap_or(FlexPayload::Files(Vec::new())),
        "mentions" => session
            .mentioned(&room.id, list_limit)
            .map(FlexPayload::Messages)
            .unwrap_or(FlexPayload::Messages(Vec::new())),
        "starred-messages" => session
            .starred(&room.id, list_limit)
            .map(FlexPayload::Messages)
            .unwrap_or(FlexPayload::Messages(Vec::new())),
        "pinned-messages" => session
            .pinned(&room.id, list_limit)
            .map(FlexPayload::Messages)
            .unwrap_or(FlexPayload::Messages(Vec::new())),
        "snippeted-messages" => session
            .snippeted(&room.id)
            .map(FlexPayload::Messages)
            .unwrap_or(FlexPayload::Messages(Vec::new())),
        "autotranslate" => session
            .call(
                "autoTranslate.getSupportedLanguages",
                zocket_protocol::supported_languages_params(user_language),
            )
            .map(|value| FlexPayload::Languages(zocket_protocol::parse_languages(&value)))
            .unwrap_or(FlexPayload::Languages(Vec::new())),
        "rocket-search" => {
            // Provider setup only tunes page size / global checkbox. Never
            // gate the search itself on it: if getProvider fails, search
            // the room history anyway (server-side chat.search).
            let setup = session
                .call("rocketchatSearch.getProvider", serde_json::json!([]))
                .map(|provider| zocket_protocol::search_setup(&provider))
                .unwrap_or(zocket_protocol::SearchSetup {
                    global: false,
                    page_size: 10,
                });
            let all = zocket_protocol::effective_search_all(setup, search_all);
            // All-rooms search starts at 100 merged results, not the
            // provider page size (10): with 10, a common query showed
            // only the newest 10 across every room and looked like it
            // searched just the displayed messages.
            let used = zocket_protocol::initial_search_limit(all, limit, setup.page_size);
            let (messages, rooms_failed, rooms_total, error, cursors, scanned, has_older) = if query.trim().is_empty() {
                (Vec::new(), 0, 0, None, Vec::new(), 0, false)
            } else if search_older {
                match session.search_older_streaming(
                    query.trim(),
                    search_cursors,
                    100,
                    search_cancel,
                    &mut |done, total| {
                        if let Some(cb) = PROGRESS.with(|c| c.borrow().clone()) { cb(done, total); }
                    },
                ) {
                    Ok(outcome) => (outcome.messages, outcome.rooms_failed, outcome.rooms_total, None, outcome.cursors, outcome.scanned, outcome.has_older),
                    Err(err) => (Vec::new(), 0, 0, Some(err.to_string()), search_cursors.to_vec(), 0, true),
                }
            } else {
                match session
                    .search_messages_streaming(
                        &room.id,
                        query.trim(),
                        all,
                        used,
                        known_rooms,
                        search_cancel,
                        &mut |partial| {
                            if let Some(cb) = PARTIAL.with(|c| c.borrow().clone()) { cb(partial); }
                        },
                        &mut |done, total| {
                            if let Some(cb) = PROGRESS.with(|c| c.borrow().clone()) { cb(done, total); }
                        },
                    ) {
                    Ok(outcome) => (
                        outcome.messages,
                        outcome.rooms_failed,
                        outcome.rooms_total,
                        None,
                        outcome.cursors,
                        outcome.scanned,
                        outcome.has_older,
                    ),
                    Err(err) => (Vec::new(), 0, 0, Some(err.to_string()), Vec::new(), 0, false),
                }
            };
            if std::env::var_os("ZOCKET_DEBUG_SELECT").is_some() {
                eprintln!(
                    "search query={query:?} all={all} limit={used} found={}",
                    messages.len()
                );
            }
            FlexPayload::Search {
                global: setup.global,
                page_size: zocket_protocol::search_step(all, setup.page_size),
                limit: used,
                messages,
                rooms_failed,
                rooms_total,
                error,
                cursors,
                scanned,
                has_older,
                append: search_older,
            }
        }
        "user-info" => {
            if username.is_empty() {
                FlexPayload::None
            } else {
                session
                    .user_info("", username)
                    .map(|profile| FlexPayload::User(Box::new(profile)))
                    .unwrap_or(FlexPayload::None)
            }
        }
        _ => FlexPayload::None,
    };
    (id.to_string(), username.to_string(), payload)
}

/// Applies a payload that arrived for `id`. A newer tab ignores it.
pub fn apply_flex(ui: &App, state: &Shared, id: &str, payload: FlexPayload) {
    if state.borrow().flex != id {
        return;
    }
    match payload {
        FlexPayload::Messages(messages) => {
            state.borrow_mut().flex_messages = messages;
            paint_flex_messages(ui, state);
        }
        FlexPayload::Search {
            global,
            page_size,
            limit,
            messages,
            rooms_failed,
            rooms_total,
            error,
            cursors,
            scanned,
            has_older,
            append,
        } => {
            let (chosen, mode) = {
                let mut st = state.borrow_mut();
                st.search_global = global;
                st.search_progress = (0, 0);
                st.search_page_size = page_size;
                st.search_limit = limit;
                let effective = if st.search_global_mode {
                    st.search_submitted.clone()
                } else {
                    st.flex_query.clone()
                };
                let queried = !effective.trim().is_empty();
                // Room search expands into older history the same way
                // global search does (cursor walk past the server's
                // 100-match cap), so cursors/has_older are kept in both
                // modes; flex_has_more drives the bottom load row.
                st.search_cursors = cursors;
                st.search_has_older = has_older && error.is_none();
                st.search_rooms_total = rooms_total;
                if append {
                    st.search_scanned = st.search_scanned.saturating_add(scanned);
                } else {
                    st.search_scanned = scanned;
                }
                st.flex_has_more = !st.search_global_mode
                    && queried
                    && st.search_has_older;
                // Server results only. Merging locally loaded messages
                // of the open room masked server failures and made
                // global search look like it searched just the
                // displayed subset.
                st.search_error = match &error {
                    Some(error) => format!("検索に失敗しました: {error}"),
                    None if rooms_failed > 0 => format!(
                        "{rooms_total} ルーム中 {rooms_failed} ルームの検索に失敗しました。結果が不完全な可能性があります。"
                    ),
                    None => String::new(),
                };
                if append {
                    for message in messages {
                        if !st.flex_messages.iter().any(|old| old.id == message.id) {
                            st.flex_messages.push(message);
                        }
                    }
                    sort_search_results(&mut st.flex_messages);
                } else {
                    st.flex_messages = messages;
                    sort_search_results(&mut st.flex_messages);
                    if st.search_global_mode {
                        st.search_selected = st
                            .flex_messages
                            .first()
                            .map(|message| message.id.clone())
                            .unwrap_or_default();
                    }
                }
                (st.search_all, st.search_global_mode)
            };
            let search_error = state.borrow().search_error.clone();
            if !search_error.is_empty() {
                crate::notice(ui, search_error);
            }
            // The teal global header follows the mode the panel was opened
            // in, not the provider flag: a server without
            // GlobalSearchEnabled still gets a distinct global panel, and
            // room search stays plain even when the provider allows global.
            ui.set_flex_global_search(mode);
            ui.set_flex_global_enabled(global);
            ui.set_flex_search_all(chosen.unwrap_or(global));
            paint_flex_messages(ui, state);
        }
        FlexPayload::Members { total, records } => {
            {
                let mut st = state.borrow_mut();
                st.flex_member_total = total;
                st.flex_members = records;
            }
            paint_members(ui, state);
        }
        FlexPayload::Files(files) => {
            state.borrow_mut().flex_files = files;
            paint_files(ui, state);
        }
        FlexPayload::User(profile) => {
            state.borrow_mut().flex_profile = Some(*profile);
            paint_user(ui, state);
        }
        FlexPayload::Languages(languages) => {
            state.borrow_mut().translate_languages = languages;
            flex(ui, state);
        }
        FlexPayload::None => {}
    }
}

fn flex_kind(id: &str) -> &'static str {
    match id {
        "channel-settings" => "room",
        "addUsers" => "invite",
        "members-list" => "members",
        "uploaded-files-list" => "files",
        "attachments-all" => "attachments",
        "rocket-search" => "search",
        "starred-messages" | "pinned-messages" | "mentions" | "snippeted-messages" => "messages",
        "autotranslate" => "translate",
        "push-notifications" => "notifications",
        "otr" => "otr",
        "user-info" => "user",
        "visitor-info" => "visitor",
        "visitor-history" => "history",
        "external-search" => "knowledge",
        "mail-messages" => "mail",
        "clean-history" => "prune",
        "video" | "bbb_video" => "conference",
        "livestream" => "livestream",
        _ => "note",
    }
}

pub fn flex(ui: &App, state: &Shared) {
    crate::call::paint(ui, state);
    let st = state.borrow();
    let id = st.flex.clone();
    if id.is_empty() {
        ui.set_flex_open(false);
        return;
    }
    let lang = st.lang.as_str();
    let (title, icon) = flex_meta(&id);
    ui.set_flex_id(id.clone().into());
    ui.set_flex_title(t(lang, title).into());
    ui.set_flex_icon(icon.into());
    ui.set_flex_kind(flex_kind(&id).into());
    ui.set_flex_query(st.flex_query.clone().into());
    let room = st.room().cloned();
    match id.as_str() {
        "channel-settings" => {
            if let Some(room) = &room {
                ui.set_flex_info(room_info(&st, room));
            }
        }
        "rocket-search" => {
            // The default provider's description, with the HTML sample stripped
            // to the pattern the 0.74.3 hint shows.
            let hint = t(lang, "You_can_search_using_RegExp_eg");
            let hint = hint
                .replace("<code class='code-colors inline'>", "")
                .replace("</code>", "");
            ui.set_flex_note(hint.into());
            let effective = if st.search_global_mode {
                &st.search_submitted
            } else {
                &st.flex_query
            };
            ui.set_flex_searched(!effective.trim().is_empty());
            ui.set_flex_global_search(st.search_global_mode);
            ui.set_flex_global_enabled(st.search_global);
            ui.set_flex_search_all(st.search_all.unwrap_or(st.search_global));
            ui.set_flex_search_running(st.flex_loading && st.search_global_mode);
            ui.set_flex_search_progress_done(st.search_progress.0 as i32);
            ui.set_flex_search_progress_total(st.search_progress.1 as i32);
            ui.set_flex_search_has_older(st.search_global_mode && st.search_has_older);
            ui.set_flex_search_selected_id(st.search_selected.clone().into());
        }
        "members-list" => {
            ui.set_flex_filter_label(
                t(
                    lang,
                    if st.flex_show_all {
                        "All_users"
                    } else {
                        "online"
                    },
                )
                .into(),
            );
            let can_invite = room.as_ref().is_some_and(|room| {
                let in_room = room
                    .sub
                    .get("rid")
                    .and_then(|value| value.as_str())
                    .is_some();
                zocket_protocol::can_add_users(&room.kind, in_room, &room_perms(&st))
            });
            ui.set_flex_can_invite(can_invite);
        }
        "keyboard-shortcut-list" => {
            let rows = [
                (
                    "Keyboard_Shortcuts_Open_Channel_Slash_User_Search",
                    "Ctrl + p / Ctrl + k",
                ),
                (
                    "Keyboard_Shortcuts_Mark_all_as_read",
                    "Shift + Esc / Ctrl + Esc",
                ),
                ("Keyboard_Shortcuts_Edit_Previous_Message", "↑"),
                (
                    "Keyboard_Shortcuts_Move_To_Beginning_Of_Message",
                    "Ctrl + ←",
                ),
                ("Keyboard_Shortcuts_Move_To_End_Of_Message", "Ctrl + →"),
                ("Keyboard_Shortcuts_New_Line_In_Message", "Shift + Enter"),
            ]
            .into_iter()
            .map(|(key, keys)| (t(lang, key), keys.to_string()))
            .collect();
            ui.set_flex_note("".into());
            drop(st);
            set_note_rows(ui, rows);
            ui.set_flex_open(true);
            return;
        }
        "push-notifications" => {
            let fresh = room.as_ref().map(room_alerts);
            drop(st);
            if let Some(fresh) = fresh {
                let mut state_mut = state.borrow_mut();
                let same = state_mut
                    .alerts
                    .as_ref()
                    .is_some_and(|alerts| alerts.room_id == fresh.room_id);
                if !same {
                    state_mut.alerts = Some(fresh.clone());
                    state_mut.alerts_saved = Some(fresh);
                }
            }
            paint_alerts(ui, state);
            ui.set_flex_open(true);
            return;
        }
        "otr" => ui.set_otr_phase(crate::otr::phase(&st).into()),
        "user-info" => {
            drop(st);
            paint_user(ui, state);
            ui.set_flex_open(true);
            return;
        }
        "addUsers" => {}
        "mail-messages" | "clean-history" => {
            drop(st);
            refresh_tools(ui, state);
            ui.set_flex_open(true);
            return;
        }
        "autotranslate" => paint_translate(ui, &st),
        _ => ui.set_flex_note("".into()),
    }
    drop(st);
    match id.as_str() {
        "members-list" => paint_members(ui, state),
        "video" | "bbb_video" => paint_conference(ui, state),
        "livestream" => crate::live::paint(ui, state),
        "addUsers" => paint_invite(ui, state),
        "uploaded-files-list" => paint_files(ui, state),
        "attachments-all" => crate::attachments::paint(ui, state),
        "starred-messages" | "pinned-messages" | "mentions" | "snippeted-messages"
        | "rocket-search" => {
            paint_flex_messages(ui, state);
        }
        "visitor-history" => crate::livechat_ui::paint_history(ui, state),
        "external-search" => crate::livechat_ui::paint_knowledge(ui, state),
        _ => {}
    }
    ui.set_flex_open(true);
}

fn paint_translate(ui: &App, st: &crate::State) {
    let (room_on, preference) = st
        .room()
        .map(|room| {
            let on = room
                .sub
                .get("autoTranslate")
                .and_then(|value| value.as_bool())
                .unwrap_or(false);
            let language = room
                .sub
                .get("autoTranslateLanguage")
                .and_then(|value| value.as_str())
                .unwrap_or("");
            (on, language.to_string())
        })
        .unwrap_or((false, String::new()));
    let selected = if preference.is_empty() {
        zocket_protocol::selected_language(&account_language(st), &st.translate_languages)
    } else {
        zocket_protocol::selected_language(&preference, &st.translate_languages)
    };
    let name = if selected.is_empty() {
        preference
    } else {
        let found = zocket_protocol::language_name(&selected, &st.translate_languages);
        if found.is_empty() {
            selected.clone()
        } else {
            found
        }
    };
    let draft = if st.translate_draft.is_empty() {
        selected
    } else {
        st.translate_draft.clone()
    };
    ui.set_translate_on(room_on);
    ui.set_translate_language(name.into());
    ui.set_translate_editing(st.translate_editing);
    let rows: Vec<crate::LangChoice> = st
        .translate_languages
        .iter()
        .map(|language| crate::LangChoice {
            code: language.code.clone().into(),
            name: language.name.clone().into(),
            on: language.code == draft,
        })
        .collect();
    ui.set_translate_languages(model(rows));
}

/// The editable room notification form (`pushNotificationsFlexTab`).
#[derive(Clone, PartialEq)]
pub struct RoomAlerts {
    pub room_id: String,
    pub enabled: bool,
    pub mute_group: bool,
    pub show_counter: bool,
    pub desktop: String,
    pub audio: String,
    pub mobile: String,
    pub email: String,
    pub sound: String,
    pub duration: i64,
}

pub fn room_alerts(room: &Room) -> RoomAlerts {
    RoomAlerts {
        room_id: room.id.clone(),
        enabled: !flag(&room.sub, "disableNotifications"),
        mute_group: flag(&room.sub, "muteGroupMentions"),
        show_counter: !flag(&room.sub, "hideUnreadStatus"),
        desktop: choice(&room.sub, "desktopNotifications"),
        audio: choice(&room.sub, "audioNotifications"),
        mobile: choice(&room.sub, "mobilePushNotifications"),
        email: choice(&room.sub, "emailNotifications"),
        sound: sound_value(&room.sub),
        duration: room
            .sub
            .get("desktopNotificationDuration")
            .and_then(|value| {
                value
                    .as_i64()
                    .or_else(|| value.as_str().and_then(|text| text.parse().ok()))
            })
            .unwrap_or(0),
    }
}

fn flag(sub: &Value, key: &str) -> bool {
    sub.get(key)
        .and_then(|value| value.as_bool())
        .unwrap_or(false)
}

fn choice(sub: &Value, key: &str) -> String {
    sub.get(key)
        .and_then(|value| value.as_str())
        .filter(|value| !value.is_empty())
        .unwrap_or("default")
        .to_string()
}

fn sound_value(sub: &Value) -> String {
    match sub.get("audioNotificationValue") {
        Some(Value::String(text)) if !text.is_empty() && text != "0" => text.clone(),
        Some(Value::Number(number)) if number.as_i64() != Some(0) => number.to_string(),
        _ => "0".into(),
    }
}

pub fn paint_alerts(ui: &App, state: &Shared) {
    let st = state.borrow();
    let Some(alerts) = st.alerts.clone() else {
        ui.set_notify_rows(model(Vec::new()));
        ui.set_notify_dirty(false);
        return;
    };
    let dirty = st
        .alerts_saved
        .as_ref()
        .is_some_and(|saved| saved != &alerts);
    let lang = st.lang.as_str();
    let mut rows = vec![
        switch(
            "enabled",
            t(lang, "Receive_alerts"),
            t(lang, "Mute_all_notifications"),
            alerts.enabled,
        ),
        switch(
            "muteGroupMentions",
            t(lang, "Mute_Group_Mentions"),
            t(lang, "Receive_Group_Mentions"),
            alerts.mute_group,
        ),
        switch(
            "showCounter",
            t(lang, "Show_counter"),
            t(lang, "Display_unread_counter"),
            alerts.show_counter,
        ),
    ];
    if alerts.enabled {
        rows.push(section(t(lang, "Desktop")));
        rows.push(choice_row(
            "desktopNotifications",
            t(lang, "Alerts"),
            level_label(lang, &alerts.desktop),
        ));
        rows.push(choice_row(
            "audioNotifications",
            t(lang, "Audio"),
            level_label(lang, &alerts.audio),
        ));
        rows.push(choice_row(
            "audioNotificationValue",
            t(lang, "Sound"),
            sound_label(lang, &alerts.sound, &st.audio_assets),
        ));
        rows.push(choice_row(
            "desktopNotificationDuration",
            t(lang, "Notifications_Duration"),
            duration_label(lang, alerts.duration),
        ));
        rows.push(section(t(lang, "Mobile")));
        rows.push(choice_row(
            "mobilePushNotifications",
            t(lang, "Alerts"),
            level_label(lang, &alerts.mobile),
        ));
        rows.push(section(t(lang, "Email")));
        rows.push(choice_row(
            "emailNotifications",
            t(lang, "Alerts"),
            level_label(lang, &alerts.email),
        ));
    }
    drop(st);
    ui.set_notify_rows(model(rows));
    ui.set_notify_dirty(dirty);
}

fn section(label: String) -> NotifyRow {
    NotifyRow {
        id: String::new().into(),
        kind: "section".into(),
        label: label.into(),
        detail: String::new().into(),
        value: String::new().into(),
        on: false,
    }
}

fn switch(id: &str, label: String, detail: String, on: bool) -> NotifyRow {
    NotifyRow {
        id: id.into(),
        kind: "switch".into(),
        label: label.into(),
        detail: detail.into(),
        value: String::new().into(),
        on,
    }
}

fn choice_row(id: &str, label: String, value: String) -> NotifyRow {
    NotifyRow {
        id: id.into(),
        kind: "choice".into(),
        label: label.into(),
        detail: String::new().into(),
        value: value.into(),
        on: false,
    }
}

fn level_label(lang: &str, value: &str) -> String {
    let key = match value {
        "all" => "All_messages",
        "mentions" => "Mentions",
        "nothing" => "Nothing",
        _ => "Default",
    };
    t(lang, key)
}

fn sound_label(lang: &str, value: &str, assets: &[zocket_protocol::AudioAsset]) -> String {
    match value {
        "none" => t(lang, "None"),
        "0" => t(lang, "Use_account_preference"),
        other => assets
            .iter()
            .find(|asset| asset.id == other)
            .map(|asset| asset.name.clone())
            .unwrap_or_else(|| other.to_string()),
    }
}

fn duration_label(lang: &str, seconds: i64) -> String {
    if seconds <= 0 {
        t(lang, "Use_User_Preferences_or_Global_Settings")
    } else {
        format!("{} {seconds} {}", t(lang, "Duration"), t(lang, "seconds"))
    }
}

pub fn toggle_alert(state: &Shared, id: &str) {
    let mut st = state.borrow_mut();
    let Some(alerts) = st.alerts.as_mut() else {
        return;
    };
    match id {
        "enabled" => alerts.enabled = !alerts.enabled,
        "muteGroupMentions" => alerts.mute_group = !alerts.mute_group,
        "showCounter" => alerts.show_counter = !alerts.show_counter,
        _ => {}
    }
}

pub fn set_alert_field(state: &Shared, field: &str, value: &str) {
    let mut st = state.borrow_mut();
    let Some(alerts) = st.alerts.as_mut() else {
        return;
    };
    match field {
        "desktopNotifications" => alerts.desktop = value.to_string(),
        "audioNotifications" => alerts.audio = value.to_string(),
        "mobilePushNotifications" => alerts.mobile = value.to_string(),
        "emailNotifications" => alerts.email = value.to_string(),
        "audioNotificationValue" => alerts.sound = value.to_string(),
        "desktopNotificationDuration" => alerts.duration = value.parse().unwrap_or(0),
        _ => {}
    }
}

pub fn alert_menu(lang: &str, field: &str, assets: &[zocket_protocol::AudioAsset]) -> Vec<PopItem> {
    match field {
        "audioNotificationValue" => zocket_protocol::room_sounds(assets)
            .into_iter()
            .filter_map(|slot| match slot {
                zocket_protocol::ListedSound::None => {
                    Some(item("item", "none", t(lang, "None"), "", false))
                }
                zocket_protocol::ListedSound::AccountDefault => {
                    Some(item("item", "0", t(lang, "Default"), "", false))
                }
                zocket_protocol::ListedSound::Asset { id, name } => {
                    Some(item("item", &id, name, "", false))
                }
                zocket_protocol::ListedSound::Door | zocket_protocol::ListedSound::Chime => None,
            })
            .collect(),
        "desktopNotificationDuration" => (0..=5)
            .map(|seconds| {
                let label = if seconds == 0 {
                    t(lang, "Default")
                } else {
                    format!("{seconds} {}", t(lang, "seconds"))
                };
                item("item", &seconds.to_string(), label, "", false)
            })
            .collect(),
        _ => ["default", "all", "mentions", "nothing"]
            .into_iter()
            .map(|value| item("item", value, level_label(lang, value), "", false))
            .collect(),
    }
}

fn set_note_rows(ui: &App, rows: Vec<(String, String)>) {
    ui.set_flex_rows(model(
        rows.into_iter()
            .map(|(title, detail)| FlexRow {
                title: title.into(),
                detail: detail.into(),
                has_avatar: false,
                avatar: avatar::data("", None),
            })
            .collect(),
    ));
}

/// channelSettingsInfo, from the room document the client already holds.
fn room_info(st: &crate::State, room: &Room) -> RoomInfoData {
    let direct = room.kind == "d";
    let archived = room
        .room
        .get("archived")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let icon = if room.kind == "p" { "lock" } else { "hashtag" };
    let can_leave = !direct
        && room
            .room
            .get("cl")
            .and_then(|v| v.as_bool())
            .unwrap_or(true);
    let announcement = text(&room.room, "/announcement");
    let topic = text(&room.room, "/topic");
    let broadcast = is_broadcast(&room.room);
    RoomInfoData {
        direct,
        archived,
        name: room_label(st, room).into(),
        icon: icon.into(),
        avatar: avatar_for(st, &avatar_key(room)),
        description: text(&room.room, "/description").into(),
        announcement: announcement.clone().into(),
        topic: topic.clone().into(),
        can_edit: st.can("edit-room"),
        can_leave,
        can_delete: st.can("delete-c") || st.can("delete-p"),
        broadcast,
        announcement_body: room_markdown(&announcement),
        topic_body: room_markdown(&topic),
        broadcast_line: broadcast_line(st.lang.as_str()),
        purge_warning: retention_warning(st, room).into(),
    }
}

/// `channelSettingsInfo` `{{#if hasPurge}}`. Empty hides the banner.
fn retention_warning(st: &crate::State, room: &Room) -> String {
    let facts = facts_for(room);
    let policy = room_policy(st);
    let Some(notice) = zocket_protocol::purge_notice(
        &facts,
        &policy,
        setting_flag(st, "RetentionPolicy_FilesOnly"),
        setting_flag(st, "RetentionPolicy_ExcludePinned"),
    ) else {
        return String::new();
    };
    let ja = st.lang.to_ascii_lowercase().starts_with("ja");
    let time = zocket_protocol::purge_timeout(notice.days, ja);
    crate::i18n::tf(st.lang.as_str(), notice.key, &[("time", &time)])
}

/// `channelSettingsInfo` runs `RocketChatMarkdown` on announcement and topic.
/// That helper is `Markdown.parse`, not the message renderer, so mentions and
/// emoji shortcodes stay text.
/// `channelSettingsInfo` `broadcast()`: the room document flag, missing means off.
pub(crate) fn is_broadcast(room: &Value) -> bool {
    room.get("broadcast")
        .and_then(|value| value.as_bool())
        .unwrap_or(false)
}

fn room_markdown(text: &str) -> slint::StyledText {
    let mentions = markdown::Mentions {
        me: "",
        names: &[],
        channels: &[],
        use_real_name: false,
        pattern: "",
        emojis: false,
        at_mentions: false,
    };
    let styled = markdown::to_styled(text, &mentions);
    slint::StyledText::from_markdown(&styled)
        .unwrap_or_else(|_| slint::StyledText::from_plain_text(text))
}

fn broadcast_line(lang: &str) -> slint::StyledText {
    let title = t(lang, "Broadcast_channel");
    let body = t(lang, "Broadcast_channel_Description");
    let styled = format!(
        "**{}:** {}",
        markdown::escape(&title),
        markdown::escape(&body)
    );
    slint::StyledText::from_markdown(&styled)
        .unwrap_or_else(|_| slint::StyledText::from_plain_text(&format!("{title}: {body}")))
}

/// Invite picker (`inviteUsers`) and the room-edit snapshot taken when Edit opens.
#[derive(Default)]
pub struct InviteView {
    pub members: Vec<Value>,
    pub suggestions: Vec<Value>,
    pub gen: u64,
    pub busy: bool,
}

/// Prune form tags. The date fields live on `PruneForm` so an IME preedit is kept.
#[derive(Default)]
pub struct PruneView {
    pub users: Vec<Value>,
    pub suggestions: Vec<Value>,
    pub gen: u64,
}

/// Mail form tags and the message ids chosen for `mailMessages`.
#[derive(Default)]
pub struct MailView {
    pub users: Vec<Value>,
    pub suggestions: Vec<Value>,
    pub emails: Vec<String>,
    pub messages: Vec<String>,
    pub error: String,
    pub gen: u64,
    pub busy: bool,
}

#[derive(Clone)]
pub struct RoomEditSession {
    pub facts: RoomFacts,
    pub perms: RoomPerms,
    pub policy: RoomPolicy,
    pub pending: Vec<RoomEditCall>,
}

/// Header buttons for the open room. Add users follows `addUsersToRoom`,
/// which is stricter than the single `HeaderContext` flag.
fn header_tone(id: &str, attention: bool, call_live: bool, stream_live: bool) -> &'static str {
    if id == "video" && attention {
        "attention"
    } else if (id == "bbb_video" && call_live) || (id == "livestream" && stream_live) {
        "live"
    } else {
        ""
    }
}

fn room_header_actions(st: &crate::State, room: &Room) -> Vec<zocket_protocol::HeaderAction> {
    let mut context = st.header_context();
    let in_room = room
        .sub
        .get("rid")
        .and_then(|value| value.as_str())
        .is_some();
    context.can_add_users = zocket_protocol::can_add_users(&room.kind, in_room, &room_perms(st));
    context.bbb_live = bbb_is_live(&room.room);
    context.livestream_live = zocket_protocol::livestream_is_live(&room.room);
    let broadcast = room
        .room
        .get("broadcast")
        .and_then(|value| value.as_bool())
        .unwrap_or(false);
    let uid = text(&st.me, "/_id");
    let roles = st.room_roles.get(&uid).cloned().unwrap_or_default();
    context.hide_members =
        !show_members_list(broadcast, st.can("view-broadcast-member-list"), &roles);
    header_actions(&room.kind, &context)
}

pub fn room_perms(st: &crate::State) -> RoomPerms {
    RoomPerms {
        edit_room: st.can("edit-room"),
        create_c: st.can("create-c"),
        create_p: st.can("create-p"),
        set_readonly: st.can("set-readonly"),
        set_react_when_readonly: st.can("set-react-when-readonly"),
        archive_room: st.can("archive-room"),
        unarchive_room: st.can("unarchive-room"),
        edit_retention: st.can("edit-room-retention-policy"),
        edit_privileged: st.can("edit-privileged-setting"),
        admin: st.is_admin(),
        add_joined: st.can("add-user-to-joined-room"),
        add_any_c: st.can("add-user-to-any-c-room"),
        add_any_p: st.can("add-user-to-any-p-room"),
    }
}

pub fn room_policy(st: &crate::State) -> RoomPolicy {
    RoomPolicy {
        allow_special_chars: st.setting_bool("UI_Allow_room_names_with_special_chars", false),
        name_validation: st.setting_str("UTF8_Names_Validation", "[0-9a-zA-Z-_.]+"),
        e2e_enabled: st.setting_bool("E2E_Enable", false),
        retention_enabled: setting_flag(st, "RetentionPolicy_Enabled"),
        applies_channels: setting_flag(st, "RetentionPolicy_AppliesToChannels"),
        applies_groups: setting_flag(st, "RetentionPolicy_AppliesToGroups"),
        applies_dms: setting_flag(st, "RetentionPolicy_AppliesToDMs"),
        max_age_channels: setting_days(st, "RetentionPolicy_MaxAge_Channels"),
        max_age_groups: setting_days(st, "RetentionPolicy_MaxAge_Groups"),
        max_age_dms: setting_days(st, "RetentionPolicy_MaxAge_DMs"),
    }
}

fn setting_flag(st: &crate::State, key: &str) -> bool {
    match st.settings.get(key) {
        Some(Value::Bool(value)) => *value,
        Some(Value::String(value)) => value == "true" || value == "1",
        Some(Value::Number(value)) => value.as_i64() == Some(1),
        _ => false,
    }
}

fn setting_days(st: &crate::State, key: &str) -> i64 {
    st.settings
        .get(key)
        .map(|value| crate::editmsg::minutes_setting(Some(value)))
        .unwrap_or(30)
}

/// The room the edit form was opened on. `rooms.get` supplies the document.
pub fn facts_for(room: &Room) -> RoomFacts {
    let mut facts = room_facts(&room.kind, &room.name, &room.room);
    facts.id = room.id.clone();
    facts
}

pub fn show_room_form(
    ui: &App,
    draft: &RoomDraft,
    fields: &EditFields,
    policy: &RoomPolicy,
    facts: &RoomFacts,
) {
    let form = ui.global::<crate::RoomForm>();
    form.set_busy(false);
    form.set_show_name(fields.name.show);
    form.set_name_on(fields.name.edit);
    form.set_name(draft.name.clone().into());
    form.set_name_was(draft.name.clone().into());
    form.set_name_hint("".into());
    form.set_name_error("".into());
    form.set_show_topic(fields.topic.show);
    form.set_topic_on(fields.topic.edit);
    form.set_topic(draft.topic.clone().into());
    form.set_topic_was(draft.topic.clone().into());
    form.set_show_announcement(fields.announcement.show);
    form.set_announcement_on(fields.announcement.edit);
    form.set_announcement(draft.announcement.clone().into());
    form.set_announcement_was(draft.announcement.clone().into());
    form.set_show_description(fields.description.show);
    form.set_description_on(fields.description.edit);
    form.set_description(draft.description.clone().into());
    form.set_description_was(draft.description.clone().into());
    form.set_show_type(fields.kind.show);
    form.set_type_on(fields.kind.edit);
    form.set_is_private(draft.private);
    form.set_private_was(draft.private);
    form.set_show_read_only(fields.read_only.show);
    form.set_read_only_on(fields.read_only.edit);
    form.set_read_only(draft.read_only);
    form.set_read_only_was(draft.read_only);
    form.set_show_react(fields.react.show);
    form.set_react_on(fields.react.edit);
    form.set_react(draft.react_when_read_only);
    form.set_react_was(draft.react_when_read_only);
    form.set_show_archived(fields.archived.show);
    form.set_archived_on(fields.archived.edit);
    form.set_archived(draft.archived);
    form.set_archived_was(draft.archived);
    form.set_show_system(fields.system_messages.show);
    form.set_system_on(fields.system_messages.edit);
    form.set_system(draft.system_messages);
    form.set_system_was(draft.system_messages);
    form.set_show_encrypted(fields.encrypted.show);
    form.set_encrypted_on(fields.encrypted.edit);
    form.set_encrypted(draft.encrypted);
    form.set_encrypted_was(draft.encrypted);
    form.set_show_broadcast(fields.broadcast.show);
    form.set_broadcast(facts.broadcast);
    form.set_show_join(fields.join_code.show);
    form.set_join_on(fields.join_code.edit);
    form.set_join_code(draft.join_code.clone().into());
    form.set_join_was(draft.join_code.clone().into());
    form.set_show_retention(fields.retention.show);
    form.set_retention_on(fields.retention.edit);
    form.set_retention(draft.retention.clone().into());
    form.set_retention_was(draft.retention.clone().into());
    form.set_retention_global(policy.retention_applies(&facts.kind));
    form.set_override_on(fields.retention_override.edit);
    form.set_retention_override(draft.retention_override);
    form.set_override_was(draft.retention_override);
    form.set_age(draft.retention_max_age.clone().into());
    form.set_age_was(draft.retention_max_age.clone().into());
    form.set_age_max(policy.max_age(&facts.kind).to_string().into());
    form.set_exclude(draft.retention_exclude_pinned);
    form.set_exclude_was(draft.retention_exclude_pinned);
    form.set_files_only(draft.retention_files_only);
    form.set_files_only_was(draft.retention_files_only);
    form.set_open(true);
}

pub fn current_draft(ui: &App) -> RoomDraft {
    let form = ui.global::<crate::RoomForm>();
    RoomDraft {
        name: form.get_name().into(),
        topic: form.get_topic().into(),
        announcement: form.get_announcement().into(),
        description: form.get_description().into(),
        private: form.get_is_private(),
        read_only: form.get_read_only(),
        react_when_read_only: form.get_react(),
        archived: form.get_archived(),
        system_messages: form.get_system(),
        encrypted: form.get_encrypted(),
        join_code: form.get_join_code().into(),
        retention: form.get_retention().into(),
        retention_override: form.get_retention_override(),
        retention_max_age: form.get_age().into(),
        retention_exclude_pinned: form.get_exclude(),
        retention_files_only: form.get_files_only(),
    }
}

pub fn baseline_draft(ui: &App) -> RoomDraft {
    let form = ui.global::<crate::RoomForm>();
    RoomDraft {
        name: form.get_name_was().into(),
        topic: form.get_topic_was().into(),
        announcement: form.get_announcement_was().into(),
        description: form.get_description_was().into(),
        private: form.get_private_was(),
        read_only: form.get_read_only_was(),
        react_when_read_only: form.get_react_was(),
        archived: form.get_archived_was(),
        system_messages: form.get_system_was(),
        encrypted: form.get_encrypted_was(),
        join_code: form.get_join_was().into(),
        retention: form.get_retention_was().into(),
        retention_override: form.get_override_was(),
        retention_max_age: form.get_age_was().into(),
        retention_exclude_pinned: form.get_exclude_was(),
        retention_files_only: form.get_files_only_was(),
    }
}

/// After a call succeeds, the field's committed value is what is on screen
/// (or the normalized name / age the server was given).
pub fn commit_room_field(ui: &App, call: &RoomEditCall) {
    let form = ui.global::<crate::RoomForm>();
    match call.field {
        "name" => {
            let saved = call
                .params
                .get(2)
                .and_then(|value| value.as_str())
                .unwrap_or("")
                .to_string();
            form.set_name(saved.clone().into());
            form.set_name_was(saved.into());
            form.set_name_hint("".into());
            form.set_name_error("".into());
        }
        "topic" => form.set_topic_was(form.get_topic()),
        "announcement" => form.set_announcement_was(form.get_announcement()),
        "description" => form.set_description_was(form.get_description()),
        "kind" => form.set_private_was(form.get_is_private()),
        "read_only" => form.set_read_only_was(form.get_read_only()),
        "react" => form.set_react_was(form.get_react()),
        "archived" => form.set_archived_was(form.get_archived()),
        "system" => form.set_system_was(form.get_system()),
        "encrypted" => form.set_encrypted_was(form.get_encrypted()),
        "join" => form.set_join_was(form.get_join_code()),
        "retention" => form.set_retention_was(form.get_retention()),
        "override" => form.set_override_was(form.get_retention_override()),
        "age" => {
            let saved = call
                .params
                .get(2)
                .and_then(|value| value.as_i64())
                .map(|days| days.to_string())
                .unwrap_or_else(|| form.get_age().to_string());
            form.set_age(saved.clone().into());
            form.set_age_was(saved.into());
        }
        "exclude" => form.set_exclude_was(form.get_exclude()),
        "files" => form.set_files_only_was(form.get_files_only()),
        _ => {}
    }
}

pub fn close_room_form(ui: &App) {
    let form = ui.global::<crate::RoomForm>();
    form.set_open(false);
    form.set_busy(false);
}

pub fn paint_invite(ui: &App, state: &Shared) {
    let st = state.borrow();
    let form = ui.global::<crate::InviteForm>();
    form.set_members(model(user_chips(&st, &st.invite.members)));
    form.set_suggestions(model(user_chips(&st, &st.invite.suggestions)));
    form.set_busy(st.invite.busy);
}

/// `Date.getTimezoneOffset`: minutes west of UTC.
pub fn js_offset_minutes() -> i32 {
    let east = chrono::Local::now().offset().local_minus_utc();
    -(east / 60)
}

pub fn begin_prune(ui: &App) {
    let form = ui.global::<PruneForm>();
    form.set_newer_date("".into());
    form.set_newer_time("".into());
    form.set_older_date("".into());
    form.set_older_time("".into());
    form.set_query("".into());
    form.set_inclusive(false);
    form.set_exclude_pinned(false);
    form.set_files_only(false);
    form.set_phase("form".into());
    form.set_count("0".into());
}

pub fn begin_mail(ui: &App, state: &Shared) {
    let subject = {
        let st = state.borrow();
        let room = st
            .room()
            .map(|room| room_label(&st, room))
            .unwrap_or_default();
        sprintf(&st.lang, "Mail_Messages_Subject", &[&room])
    };
    let form = ui.global::<MailForm>();
    form.set_query("".into());
    form.set_email("".into());
    form.set_subject(subject.into());
}

/// Warning and validation text from `cleanHistory.js`.
pub fn prune_banner(
    lang: &str,
    fields: &PruneFields,
    room: &str,
    offset_minutes: i32,
) -> (String, String) {
    let plan = resolve_prune(fields, offset_minutes);
    let kind = if fields.files_only {
        t(lang, "files")
    } else {
        t(lang, "messages")
    };
    let newer = clock_text(lang, &plan.newer, offset_minutes);
    let older = clock_text(lang, &plan.older, offset_minutes);
    let (key, args): (&str, Vec<&str>) = match plan.span {
        PruneSpan::All => ("Prune_Warning_all", vec![&kind, room]),
        PruneSpan::After => ("Prune_Warning_after", vec![&kind, room, &newer]),
        PruneSpan::Before => ("Prune_Warning_before", vec![&kind, room, &older]),
        PruneSpan::Between => ("Prune_Warning_between", vec![&kind, room, &newer, &older]),
    };
    let mut warning = sprintf(lang, key, &args);
    if fields.exclude_pinned {
        warning.push(' ');
        warning.push_str(&t(lang, "except_pinned"));
    }
    if !fields.users.is_empty() {
        let names = fields.users.join(", ");
        warning.push(' ');
        warning.push_str(&sprintf(lang, "if_they_are_from", &[&names]));
    }
    let error = match plan.error {
        Some(PruneError::NewerExceedsOlder) => t(lang, "Newer_than_may_not_exceed_Older_than"),
        Some(PruneError::InvalidDate) => t(lang, "error-invalid-date"),
        None => String::new(),
    };
    (warning, error)
}

fn clock_text(lang: &str, clock: &Clock, offset_minutes: i32) -> String {
    match clock {
        Clock::At(ms) => zocket_protocol::moment_llt(lang, *ms, offset_minutes),
        Clock::Invalid => "Invalid date".into(),
        Clock::Empty => String::new(),
    }
}

pub fn read_prune_fields(ui: &App, state: &Shared) -> PruneFields {
    let users = {
        let st = state.borrow();
        chip_names(&st.prune.users)
    };
    let form = ui.global::<PruneForm>();
    PruneFields {
        newer_date: form.get_newer_date().to_string(),
        newer_time: form.get_newer_time().to_string(),
        older_date: form.get_older_date().to_string(),
        older_time: form.get_older_time().to_string(),
        users,
        inclusive: form.get_inclusive(),
        exclude_pinned: form.get_exclude_pinned(),
        files_only: form.get_files_only(),
    }
}

fn chip_names(users: &[Value]) -> Vec<String> {
    users
        .iter()
        .filter_map(|user| {
            user.get("username")
                .and_then(|value| value.as_str())
                .map(str::to_string)
        })
        .collect()
}

pub fn paint_prune(ui: &App, state: &Shared) {
    let fields = read_prune_fields(ui, state);
    let (lang, users, suggestions, room) = {
        let st = state.borrow();
        let room = st
            .room()
            .map(|room| prune_room_label(&st, room))
            .unwrap_or_default();
        (
            st.lang.clone(),
            user_chips(&st, &st.prune.users),
            user_chips(&st, &st.prune.suggestions),
            room,
        )
    };
    let (warning, error) = prune_banner(&lang, &fields, &room, js_offset_minutes());
    let form = ui.global::<PruneForm>();
    form.set_warning(warning.into());
    form.set_error(error.into());
    form.set_users(model(users));
    form.set_suggestions(model(suggestions));
}

fn prune_room_label(st: &crate::State, room: &Room) -> String {
    let name = room
        .room
        .get("name")
        .and_then(|value| value.as_str())
        .unwrap_or("");
    if !name.is_empty() {
        format!("#{name}")
    } else {
        let who = room_label(st, room);
        tf(&st.lang, "conversation_with_s", &[("name", &who)])
    }
}

pub fn paint_mail(ui: &App, state: &Shared) {
    let (users, suggestions, emails, picks, selected, error) = {
        let st = state.borrow();
        let picks = st
            .messages
            .iter()
            .filter(|message| !message.id.is_empty())
            .map(|message| {
                let title = if message.name.is_empty() {
                    format!("@{}", message.username)
                } else if message.username.is_empty() {
                    message.name.clone()
                } else {
                    format!("{} (@{})", message.name, message.username)
                };
                MailPick {
                    id: message.id.clone().into(),
                    title: title.into(),
                    body: message.text.replace('\n', " ").into(),
                    on: st.mail.messages.iter().any(|id| id == &message.id),
                }
            })
            .collect::<Vec<_>>();
        let selected = st.mail.messages.len() as i32;
        (
            user_chips(&st, &st.mail.users),
            user_chips(&st, &st.mail.suggestions),
            st.mail.emails.clone(),
            picks,
            selected,
            st.mail.error.clone(),
        )
    };
    let form = ui.global::<MailForm>();
    form.set_users(model(users));
    form.set_suggestions(model(suggestions));
    form.set_emails(model(
        emails
            .into_iter()
            .map(slint::SharedString::from)
            .collect::<Vec<_>>(),
    ));
    form.set_picks(model(picks));
    form.set_selected(selected);
    form.set_selected_label(format!("{selected} Messages selected").into());
    form.set_error(error.into());
}

/// Keep the mail list in step with the messages loaded in the room.
pub fn refresh_tools(ui: &App, state: &Shared) {
    let flex = state.borrow().flex.clone();
    if flex == "mail-messages" {
        {
            let mut st = state.borrow_mut();
            let live: HashSet<String> = st
                .messages
                .iter()
                .map(|message| message.id.clone())
                .collect();
            st.mail.messages.retain(|id| live.contains(id));
        }
        paint_mail(ui, state);
    } else if flex == "clean-history" {
        paint_prune(ui, state);
    }
}

pub fn plain_html(text: &str) -> String {
    let mut out = String::new();
    let mut inside = false;
    for ch in text.chars() {
        match ch {
            '<' => inside = true,
            '>' if inside => inside = false,
            _ if !inside => out.push(ch),
            _ => {}
        }
    }
    out
}

pub fn begin_room_edit(ui: &App, state: &Shared) {
    let Some(room) = state.borrow().room().cloned() else {
        return;
    };
    let (perms, policy, lang) = {
        let st = state.borrow();
        (room_perms(&st), room_policy(&st), st.lang.clone())
    };
    let facts = facts_for(&room);
    let draft = initial_draft(&facts, &policy);
    let fields = edit_fields(&facts, &perms, &policy);
    {
        let mut st = state.borrow_mut();
        st.room_edit = Some(RoomEditSession {
            facts: facts.clone(),
            perms,
            policy: policy.clone(),
            pending: Vec::new(),
        });
    }
    show_room_form(ui, &draft, &fields, &policy, &facts);
    let form = ui.global::<crate::RoomForm>();
    form.set_docs(plain_html(&t(&lang, "RetentionPolicyRoom_ReadTheDocs")).into());
}

fn paint_members(ui: &App, state: &Shared) {
    let st = state.borrow();
    let lang = st.lang.as_str();
    let loading = st.flex_loading;
    ui.set_flex_loading(loading);
    if loading {
        ui.set_flex_counter("".into());
        ui.set_members_more(false);
        ui.set_flex_members(model(Vec::new()));
        return;
    }
    let ignored = st
        .room()
        .map(|room| crate::strings(room.sub.get("ignored")))
        .unwrap_or_default();
    let ignored: std::collections::HashSet<String> = ignored.into_iter().collect();
    let page = member_page(&MemberQuery {
        records: &st.flex_members,
        filter: &st.flex_query,
        real_names: real_names(&st),
        presence: &st.presence,
        offsets: &st.presence_offset,
        viewer_offset: viewer_offset(&st),
        ignored: &ignored,
        limit: st.member_limit,
    });
    ui.set_flex_counter(
        tf(
            lang,
            "Showing_online_users",
            &[
                ("total_showing", &page.showing.to_string()),
                ("online", &page.online.to_string()),
                ("total", &st.flex_member_total.to_string()),
            ],
        )
        .replace("<b>", "")
        .replace("</b>", "")
        .into(),
    );
    ui.set_members_more(page.has_more);
    let ignored_label = format!("({})", t(lang, "Ignored"));
    ui.set_flex_members(model(
        page.rows
            .into_iter()
            .map(|row| {
                let ignored = if row.ignored {
                    ignored_label.clone()
                } else {
                    String::new()
                };
                MemberRow {
                    name: row.display.into(),
                    username: row.username.clone().into(),
                    status: row.status.into(),
                    avatar: avatar_for(&st, &row.username),
                    ignored: ignored.into(),
                    offset: row.offset.into(),
                }
            })
            .collect(),
    ));
}

fn viewer_offset(st: &crate::State) -> Option<f64> {
    let value = st.me.get("utcOffset")?;
    value
        .as_f64()
        .or_else(|| value.as_i64().map(|hours| hours as f64))
}

fn paint_conference(ui: &App, state: &Shared) {
    let st = state.borrow();
    let lang = st.lang.as_str();
    if st.flex == "bbb_video" {
        let (primary, secondary, body) = bbb_chrome(&st, lang);
        ui.set_conference_heading("".into());
        ui.set_conference_body(body.into());
        ui.set_conference_primary(primary.into());
        ui.set_conference_secondary(secondary.into());
        return;
    }
    if st.flex == "video" && st.jitsi_started {
        let heading = t(lang, "Video_Conference");
        let body = if st.setting_bool("Jitsi_Open_New_Window", false) {
            t(lang, "Opened_in_a_new_window")
        } else {
            zocket_protocol::jitsi_url(
                st.setting_bool("Jitsi_SSL", true),
                &st.setting_str("Jitsi_Domain", "meet.jit.si"),
                &st.setting_str("Jitsi_URL_Room_Prefix", "RocketChat"),
                &st.setting_str("uniqueID", ""),
                &st.selected,
            )
        };
        ui.set_conference_heading(heading.into());
        ui.set_conference_body(body.into());
        ui.set_conference_primary("".into());
        ui.set_conference_secondary("".into());
        return;
    }
    ui.set_conference_heading("".into());
    ui.set_conference_body("".into());
    ui.set_conference_primary("".into());
    ui.set_conference_secondary("".into());
}

/// BBB flex tab: Start, Join, and End. Direct rooms can always start.
fn bbb_chrome(st: &crate::State, _lang: &str) -> (String, String, String) {
    let Some(room) = st.room() else {
        return (String::new(), String::new(), String::new());
    };
    let uid = text(&st.me, "/_id");
    let roles = st.room_roles.get(&uid).cloned().unwrap_or_default();
    let manage = can_manage_call(&room.kind, st.can("call-management"), &roles);
    let live = bbb_is_live(&room.room);
    if live {
        let end = if manage {
            "End Meeting".to_string()
        } else {
            String::new()
        };
        ("Join Meeting".into(), end, String::new())
    } else if manage {
        ("Start Meeting".into(), String::new(), String::new())
    } else {
        (
            String::new(),
            String::new(),
            "You have no permission to start a call".into(),
        )
    }
}

/// One control from 0.74.3 `userActions.js`, before the flex tab slices the
/// first two into the row and parks the rest behind the menu button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UserActionSpec {
    pub id: &'static str,
    pub icon: &'static str,
    pub label_key: &'static str,
    pub alert: bool,
}

/// The inputs `getActions` reads. Admin buttons are omitted because the flex
/// tab passes `hideAdminControls: userDetailShowAdmin()`. That method returns
/// true on `RoomTypeConfig`, and the channel, group, direct, and livechat
/// types do not override it, so the block is not on this card.
pub struct UserActionCtx<'a> {
    pub username: &'a str,
    pub me: &'a str,
    pub room_kind: &'a str,
    /// Open room's subscription `name`. In a DM that is the other username.
    pub room_name: &'a str,
    /// `userDetailShowAll`: false in a direct room, true for channels and groups.
    pub direct_actions: bool,
    pub blocker: bool,
    pub owner: bool,
    pub leader: bool,
    pub moderator: bool,
    pub ignored: bool,
    pub muted: bool,
    pub can_create_dm: bool,
    pub known_dm: bool,
    pub can_set_owner: bool,
    pub can_set_leader: bool,
    pub can_set_moderator: bool,
    pub can_mute: bool,
    pub can_remove: bool,
    /// `WebRTC.getInstanceByRoomId` for the open room.
    pub call_enabled: bool,
    /// `localUrl === null`. `undefined` is not null.
    pub call_local_null: bool,
    pub call_remotes: usize,
    pub call_in_progress: bool,
}

fn action(
    id: &'static str,
    icon: &'static str,
    label_key: &'static str,
    alert: bool,
) -> UserActionSpec {
    UserActionSpec {
        id,
        icon,
        label_key,
        alert,
    }
}

fn actions_for(st: &crate::State, username: &str, user_id: &str) -> Vec<UserActionSpec> {
    let me = st.my_username();
    let known_dm = st
        .rooms
        .iter()
        .any(|room| room.kind == "d" && text(&room.sub, "/name") == username);
    let room_roles = st.room_roles.get(user_id).cloned().unwrap_or_default();
    let (room_kind, room_name, blocker, muted, ignored) = st
        .room()
        .map(|room| {
            (
                room.kind.clone(),
                text(&room.sub, "/name"),
                room.sub
                    .get("blocker")
                    .and_then(|value| value.as_bool())
                    .unwrap_or(false),
                crate::strings(room.room.get("muted")),
                crate::strings(room.sub.get("ignored")),
            )
        })
        .unwrap_or_default();
    user_actions(&UserActionCtx {
        username,
        me: &me,
        room_kind: &room_kind,
        room_name: &room_name,
        direct_actions: !room_kind.is_empty() && room_kind != "d",
        blocker,
        owner: room_roles.iter().any(|role| role == "owner"),
        leader: room_roles.iter().any(|role| role == "leader"),
        moderator: room_roles.iter().any(|role| role == "moderator"),
        ignored: ignored.iter().any(|id| id == user_id),
        muted: muted.iter().any(|name| name == username),
        can_create_dm: st.can("create-d"),
        known_dm,
        can_set_owner: st.can("set-owner"),
        can_set_leader: st.can("set-leader"),
        can_set_moderator: st.can("set-moderator"),
        can_mute: st.can("mute-user"),
        can_remove: st.can("remove-user"),
        call_enabled: zocket_protocol::enabled_for(
            &room_kind,
            st.setting_bool("WebRTC_Enable_Direct", false),
            st.setting_bool("WebRTC_Enable_Private", false),
            st.setting_bool("WebRTC_Enable_Channel", false),
        ),
        call_local_null: st
            .calls
            .get(&st.selected)
            .is_some_and(|call| call.local_url().is_null()),
        call_remotes: st
            .calls
            .get(&st.selected)
            .map(|call| call.remote_len())
            .unwrap_or(0),
        call_in_progress: st
            .calls
            .get(&st.selected)
            .is_some_and(|call| call.in_progress(std::time::Instant::now())),
    })
}

/// The members-list kebab (`click .js-action`). The same `getActions` rows
/// as the user card, without leaving the list.
pub fn open_member_menu(ui: &App, state: &Shared, username: String, x: f32, y: f32) {
    let user_id = {
        let st = state.borrow();
        st.flex_members
            .iter()
            .find(|user| text(user, "/username") == username)
            .map(|user| text(user, "/_id"))
            .unwrap_or_default()
    };
    {
        let mut st = state.borrow_mut();
        st.flex_user = username.clone();
        st.menu_user_id = user_id.clone();
    }
    let specs = {
        let st = state.borrow();
        actions_for(&st, &username, &user_id)
    };
    if specs.is_empty() {
        return;
    }
    let lang = state.borrow().lang.clone();
    let items: Vec<PopItem> = specs
        .iter()
        .map(|spec| {
            let mut row = item("item", spec.id, t(&lang, spec.label_key), spec.icon, false);
            if spec.alert {
                row.tint = slint::Color::from_rgb_u8(0xf5, 0x45, 0x5c);
            }
            row
        })
        .collect();
    state.borrow_mut().popover = "member".into();
    ui.set_popover_items(model(items));
    ui.set_popover_x(x);
    ui.set_popover_y(y);
    ui.set_popover_right(false);
    ui.set_popover_open(true);
}

pub fn user_actions(ctx: &UserActionCtx<'_>) -> Vec<UserActionSpec> {
    let mut out = Vec::new();
    if ctx.username.is_empty() {
        return out;
    }
    let self_user = ctx.username == ctx.me;
    // canDirectMessage: create-d, or a DM with this person already exists,
    // and the open room is not that DM (a DM's subscription name is the peer).
    if (ctx.can_create_dm || ctx.known_dm) && ctx.room_name != ctx.username {
        out.push(action("dm", "message", "Conversation", false));
    }
    let local = if ctx.call_local_null {
        zocket_protocol::LocalUrl::Null
    } else {
        zocket_protocol::LocalUrl::Unset
    };
    for call in zocket_protocol::user_card_call_actions(
        self_user,
        ctx.direct_actions,
        ctx.call_enabled,
        &local,
        ctx.call_remotes,
        ctx.call_in_progress,
    ) {
        out.push(action(call.id, call.icon, call.label_key, false));
    }
    if ctx.room_kind == "d" && !self_user {
        if ctx.blocker {
            out.push(action("unblock", "mic", "Unblock_User", false));
        } else {
            out.push(action("block", "mic", "Block_User", true));
        }
    }
    if ctx.direct_actions && ctx.can_set_owner {
        if ctx.owner {
            out.push(action("unowner", "shield-check", "Remove_as_owner", false));
        } else {
            out.push(action("owner", "shield-check", "Set_as_owner", false));
        }
    }
    if ctx.direct_actions && ctx.can_set_leader {
        if ctx.leader {
            out.push(action("unleader", "shield-alt", "Remove_as_leader", false));
        } else {
            out.push(action("leader", "shield-alt", "Set_as_leader", false));
        }
    }
    if ctx.direct_actions && ctx.can_set_moderator {
        if ctx.moderator {
            out.push(action("unmod", "shield", "Remove_as_moderator", false));
        } else {
            out.push(action("mod", "shield", "Set_as_moderator", false));
        }
    }
    if ctx.direct_actions && !self_user {
        if ctx.ignored {
            out.push(action("unignore", "ban", "Unignore", false));
        } else {
            out.push(action("ignore", "ban", "Ignore", false));
        }
    }
    if ctx.direct_actions && ctx.can_mute {
        if ctx.muted {
            out.push(action("unmute", "mic", "Unmute_user", false));
        } else {
            out.push(action("mute", "mute", "Mute_user", false));
        }
    }
    if ctx.direct_actions && ctx.can_remove {
        out.push(action("remove", "sign-out", "Remove_from_room", true));
    }
    out
}

fn user_action_rows(lang: &str, specs: &[UserActionSpec]) -> Vec<crate::UserAction> {
    specs
        .iter()
        .map(|spec| crate::UserAction {
            id: spec.id.into(),
            icon: spec.icon.into(),
            label: t(lang, spec.label_key).into(),
            alert: spec.alert,
        })
        .collect()
}

fn timezone_line(hours: Option<f64>, lang: &str) -> String {
    let Some(hours) = hours else {
        return String::new();
    };
    i18n::offset_clock(lang, hours, Utc::now())
}

fn paint_user(ui: &App, state: &Shared) {
    let st = state.borrow();
    let lang = st.lang.as_str();
    let username = st.flex_user.clone();
    if !st.flex_loaded || st.flex_profile.is_none() {
        ui.set_user_info(UserInfoData {
            loading: !st.flex_loaded,
            name: username.into(),
            username: st.flex_user.clone().into(),
            status: zocket_protocol::presence_status(&st.presence, &st.flex_user).into(),
            status_label: String::new().into(),
            avatar: avatar_for(&st, &st.flex_user),
            roles: model(Vec::new()),
            email: String::new().into(),
            phone: String::new().into(),
            created: String::new().into(),
            last_login: String::new().into(),
            timezone: String::new().into(),
            reason: String::new().into(),
            actions: model(Vec::new()),
            view_all: false,
        });
        return;
    }
    let Some(profile) = st.flex_profile.clone() else {
        return;
    };
    let shown = if profile.username.is_empty() {
        username
    } else {
        profile.username.clone()
    };
    let status = if let Some(live) = st.presence.get(&shown) {
        live.clone()
    } else if !profile.status.is_empty() {
        profile.status.clone()
    } else {
        "offline".into()
    };
    let mut roles: Vec<&str> = Vec::new();
    for role in &profile.roles {
        if let Some(label) = role_label(role) {
            if !roles.contains(&label) {
                roles.push(label);
            }
        }
    }
    if let Some(room_roles) = st.room_roles.get(&profile.id) {
        for role in room_roles {
            if let Some(label) = role_label(role) {
                if !roles.contains(&label) {
                    roles.push(label);
                }
            }
        }
    }
    let actions = actions_for(&st, &shown, &profile.id);
    let direct_actions = st.room().is_some_and(|room| room.kind != "d");
    let name = if profile.name.is_empty() {
        shown.clone()
    } else {
        profile.name.clone()
    };
    // Email, phone, created, last login and the join reason sit inside
    // `view-full-other-user-info`. Roles and timezone do not.
    let full = st.can("view-full-other-user-info");
    let email = if !full || profile.email.is_empty() {
        String::new()
    } else if profile.email_verified {
        format!("{} ✓", profile.email)
    } else {
        profile.email.clone()
    };
    let reason = if full && !profile.active && !profile.reason.is_empty() {
        profile.reason.clone()
    } else {
        String::new()
    };
    let created = if !full || profile.created_at.is_empty() {
        String::new()
    } else {
        i18n::date_time(lang, &profile.created_at)
    };
    let last_login = if !full || profile.last_login.is_empty() {
        String::new()
    } else {
        i18n::date_time(lang, &profile.last_login)
    };
    let phone = if full {
        profile.phone.clone()
    } else {
        String::new()
    };
    ui.set_user_info(UserInfoData {
        loading: false,
        name: name.into(),
        username: shown.into(),
        status: status.clone().into(),
        status_label: status_label(lang, &status).into(),
        avatar: avatar_for(&st, &profile.username),
        roles: model(
            roles
                .into_iter()
                .map(SharedString::from)
                .collect::<Vec<_>>(),
        ),
        email: email.into(),
        phone: phone.into(),
        created: created.into(),
        last_login: last_login.into(),
        timezone: timezone_line(profile.utc_offset, lang).into(),
        reason: reason.into(),
        actions: model(user_action_rows(lang, &actions)),
        // Direct rooms set `userDetailShowAll` false. Every other room type
        // shows the View all footer, which returns to the member list.
        view_all: direct_actions,
    });
}

fn paint_files(ui: &App, state: &Shared) {
    let st = state.borrow();
    let lang = st.lang.as_str();
    let files = &st.flex_files;
    ui.set_flex_empty(if files.is_empty() && st.flex_loaded {
        t(lang, "Room_uploaded_file_list_empty").into()
    } else {
        "".into()
    });
    ui.set_flex_files(model(
        files
            .iter()
            .map(|file| {
                let name = text(file, "/name");
                let mime = text(file, "/type");
                let (kind, icon) = file_kind(&mime);
                let extension = name.rsplit('.').next().unwrap_or("").to_string();
                let uploaded = file
                    .get("uploadedAt")
                    .map(|v| zocket_protocol::ts_string(Some(v)))
                    .unwrap_or_default();
                let when = if uploaded.is_empty() {
                    String::new()
                } else {
                    format!(
                        "{} {}",
                        i18n::day(lang, &uploaded),
                        i18n::time(lang, &uploaded)
                    )
                };
                FileRow {
                    name: name.into(),
                    user: text(file, "/user/username").into(),
                    when: when.into(),
                    kind: kind.into(),
                    extension: if kind == "image" {
                        String::new().into()
                    } else {
                        extension.into()
                    },
                    icon: icon.into(),
                    thumb: slint::Image::default(),
                    has_thumb: false,
                }
            })
            .collect(),
    ));
}

/// uploadedFilesList `fileTypeIcon`: pdf, spreadsheet, presentation, or generic.
pub(crate) fn file_kind(mime: &str) -> (&'static str, &'static str) {
    if mime.starts_with("image/") {
        return ("image", "file-generic");
    }
    if mime == "application/pdf" {
        return ("pdf", "file-pdf");
    }
    if matches!(
        mime,
        "application/vnd.ms-excel"
            | "application/vnd.oasis.opendocument.spreadsheet"
            | "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"
    ) {
        return ("sheets", "file-sheets");
    }
    if matches!(
        mime,
        "application/vnd.ms-powerpoint" | "application/vnd.oasis.opendocument.presentation"
    ) {
        return ("ppt", "file-sheets");
    }
    ("generic", "file-generic")
}

pub fn refresh_open_lists(ui: &App, state: &Shared) {
    messages(ui, state);
    paint_flex_messages(ui, state);
    fetch_images(state);
}

pub(crate) fn paint_flex_messages(ui: &App, state: &Shared) {
    if defer_repaint(state) {
        return;
    }
    let jobs = crate::otr::reveal_all(state);
    crate::otr::dispatch_acks(state, jobs);
    let st = state.borrow();
    let _flags = apply_render_flags(ui, &st);
    let id = st.flex.clone();
    let lang = st.lang.as_str();
    let empty_key = match id.as_str() {
        "starred-messages" => "No_starred_messages",
        "pinned-messages" => "No_pinned_messages",
        "snippeted-messages" => "No_snippet_messages",
        "mentions" => "No_mentions_found",
        "rocket-search" => "No_results_found",
        _ => "",
    };
    let effective_query = if st.search_global_mode {
        st.search_submitted.clone()
    } else {
        st.flex_query.clone()
    };
    let show_empty = match id.as_str() {
        "rocket-search" => st.flex_loaded && !effective_query.trim().is_empty(),
        "starred-messages" | "pinned-messages" | "mentions" | "snippeted-messages" => {
            st.flex_loaded
        }
        _ => false,
    };
    ui.set_flex_empty(
        if id == "rocket-search" && !st.search_error.is_empty() && st.flex_messages.is_empty() {
            st.search_error.clone().into()
        } else if show_empty && st.flex_messages.is_empty() && !empty_key.is_empty() {
            t(lang, empty_key).into()
        } else {
            "".into()
        },
    );
    ui.set_flex_searched(!effective_query.trim().is_empty());
    ui.set_flex_search_running(id == "rocket-search" && st.flex_loading && !effective_query.trim().is_empty());
    ui.set_flex_search_progress_done(st.search_progress.0 as i32);
    ui.set_flex_search_progress_total(st.search_progress.1 as i32);
    // Search scope line (full-main global search and room search
    // alike). No preview pane: results are full width, newest first,
    // and each global result jumps from its own right-edge button.
    let status = if id == "rocket-search"
        && !effective_query.trim().is_empty()
        && (st.search_global_mode || st.flex_loaded)
    {
        let oldest = st
            .flex_messages
            .iter()
            .map(|message| message.ts.as_str())
            .min()
            .map(|ts| i18n::day(lang, ts))
            .unwrap_or_default();
        let mut status = if st.search_global_mode || st.search_rooms_total > 1 {
            format!(
                "全{}ルーム検索 · {}件",
                st.search_rooms_total,
                st.flex_messages.len()
            )
        } else {
            format!("このルームの全履歴検索 · {}件", st.flex_messages.len())
        };
        if !oldest.is_empty() {
            status.push_str(&format!(" · 最古 {oldest}"));
        }
        if st.search_scanned > 0 {
            status.push_str(&format!(" · 過去履歴 {}件確認", st.search_scanned));
        }
        status.push_str(if st.search_has_older {
            " · さらに過去を検索できます"
        } else if st.flex_loaded {
            " · 全履歴検索済み"
        } else {
            ""
        });
        status
    } else {
        String::new()
    };
    ui.set_flex_search_status(status.into());
    ui.set_flex_search_has_older(st.search_has_older);
    ui.set_flex_search_selected_id(st.search_selected.clone().into());
    let paging = zocket_protocol::flex_list_pages(&id);
    let has_more = st.flex_has_more;
    // Search draws `{{> loading}}` while `searching`, not while `hasMore`.
    let searching = id == "rocket-search" && st.flex_loading && !effective_query.trim().is_empty();
    let snippet_dots = zocket_protocol::snippet_shows_more(&id) && has_more;
    let (mut messages, mut fingerprints, bodies) = flex_message_models(&st, ui);
    drop(st);
    // `{{#if hasMore}}` draws `.load-more` > `{{> loading}}` under the rows.
    // The snippet tab does that too, and never raises the limit.
    if (paging && has_more) || snippet_dots || searching {
        messages.push(Msg {
            id: "__flexmore".into(),
            ..Default::default()
        });
        fingerprints.push(7);
    }
    apply_flex_rows(ui, messages, fingerprints);
    store_flex_bodies(state, bodies);
    paint_selection(ui, state);
}

/// How a repaint writes flex rows into the list model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FlexApply {
    /// Same rows (or older results appended below): write only the
    /// changed rows in place and push the appended ones, so row
    /// delegates and the scroll position survive the repaint.
    InPlace,
    /// Rows inserted/reordered/removed: replace the model wholesale
    /// (a new search, partial results streaming in).
    Wholesale,
}

fn flex_apply_mode(previous: &[(String, u64)], applied: &[(String, u64)], current_rows: usize) -> FlexApply {
    let same_prefix = !previous.is_empty()
        && previous.len() <= applied.len()
        && previous
            .iter()
            .zip(applied.iter())
            .all(|(old, new)| old.0 == new.0)
        && current_rows == previous.len();
    if same_prefix {
        FlexApply::InPlace
    } else {
        FlexApply::Wholesale
    }
}

/// Flex counterpart of `apply_message_rows`: replacing the whole
/// model made the ListView remeasure variable-height rows lazily,
/// so any repaint while scrolled into long search results (a new
/// room message refreshing the open lists, cancel, older results
/// appended below) jumped the scroll position.
fn apply_flex_rows(ui: &App, out: Vec<Msg>, fingerprints: Vec<u64>) {
    let applied: Vec<(String, u64)> = out
        .iter()
        .map(|row| row.id.to_string())
        .zip(fingerprints.iter().copied())
        .collect();
    let previous = FLEX_APPLIED.with(|rows| rows.borrow().clone());
    let current = ui.get_flex_messages();
    if flex_apply_mode(&previous, &applied, current.row_count()) == FlexApply::InPlace {
        for (index, ((_, old_fp), row)) in previous.iter().zip(out.iter()).enumerate() {
            if *old_fp != fingerprints[index] {
                current.set_row_data(index, row.clone());
            }
        }
        for row in out.iter().skip(previous.len()) {
            let _ = current.push_row(row.clone());
        }
    } else {
        ui.set_flex_messages(model(out));
    }
    FLEX_APPLIED.with(|rows| *rows.borrow_mut() = applied);
}

/// The same rows the room list draws, at the flex panel's actual width:
/// search sits inside the panel's 24px padding, message lists are flush.
fn flex_message_models(
    st: &crate::State,
    ui: &App,
) -> (Vec<Msg>, Vec<u64>, HashMap<String, flow::SelectableBody>) {
    let scale = ui_scale(ui);
    let flags = prefs::render_flags(&merged_prefs(st));
    let clock = clock_mode(flags);
    let lang = st.lang.as_str();
    let me = st.my_username();
    let real = real_names(st);
    // Message template inset: normal 120, cozy 90, compact 52.
    let inset = prefs::message_inset(i64::from(ui.get_message_view_mode()));
    let panel = if st.search_global_mode {
        // Full-main global search: sidebar 280 + panel padding 48.
        // Results are full width (no preview pane).
        let window = ui.window().size().width as f32 / scale.max(0.1);
        (window - 280.0).max(400.0)
    } else {
        (ui.get_flex_panel_width() as f32).max(400.0)
    };
    let padding = if st.flex == "rocket-search" { 48.0 } else { 0.0 };
    let column = (panel - padding - inset).max(80.0);
    let highlights = prefs::highlight_words(&merged_prefs(st));
    let mut out = Vec::new();
    let mut fingerprints = Vec::new();
    let mut bodies = HashMap::new();
    let mut previous_day = String::new();
    for message in &st.flex_messages {
        let day = i18n::day(lang, &message.ts);
        let new_day = day != previous_day;
        previous_day = day.clone();
        let names: Vec<(String, String)> = message
            .raw
            .get("mentions")
            .and_then(|v| v.as_array())
            .into_iter()
            .flatten()
            .map(|m| (text(m, "/username"), text(m, "/name")))
            .collect();
        let pattern = st
            .settings
            .get("UTF8_Names_Validation")
            .and_then(|v| v.as_str())
            .unwrap_or("[0-9a-zA-Z-_.]+");
        let mention_ctx = markdown::Mentions {
            me: &me,
            names: &names,
            channels: &[],
            use_real_name: real,
            pattern,
            emojis: flags.use_emojis,
            at_mentions: true,
        };
        let rendered = system_render(lang, message);
        let system = rendered.is_some();
        let (mut shown, otr_mark) = crate::otr::shown(st, message);
        let chrome = translate_chrome(st, message, system);
        if chrome.body.is_some() && otr_mark.is_empty() {
            shown = chrome.body.clone().unwrap_or_default();
        }
        if !system && flags.use_emojis && flags.convert_ascii {
            shown = emoji::convert_ascii(&shown);
        }
        let fingerprint = {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            st.flex.hash(&mut h);
            column.to_bits().hash(&mut h);
            scale.to_bits().hash(&mut h);
            lang.hash(&mut h);
            real.hash(&mut h);
            hash_value(&message.raw, &mut h);
            shown.hash(&mut h);
            if new_day { day.hash(&mut h); }
            hash_media_refs(st, &message.raw, &mut h);
            // Row fields not derived from `raw`: an in-place repaint
            // skips rows whose fingerprint held, so these must move it.
            can_delete_message(st, message).hash(&mut h);
            chrome.translated.hash(&mut h);
            chrome.translating.hash(&mut h);
            otr_mark.hash(&mut h);
            h.finish()
        };
        fingerprints.push(fingerprint);
        let cache_key = format!("{}:{}", st.flex, message.id);
        let cached = FLEX_CACHE.with(|cache| {
            cache.borrow().get(&cache_key)
                .filter(|(fp, _, _)| *fp == fingerprint)
                .map(|(_, row, body)| (row.clone(), body.clone()))
        });
        if let Some((mut row, body)) = cached {
            if let Some(body) = body { bodies.insert(message.id.clone(), body); }
            row.can_delete = can_delete_message(st, message);
            out.push(row);
            continue;
        }
        let (body_text, flowed) = if system {
            (shown.clone(), None)
        } else {
            laid_body(st, &shown, &mention_ctx, column, &highlights)
        };
        let flow_height = flowed
            .as_ref()
            .map(|lines| flow::height(lines))
            .unwrap_or(0.0);
        if let Some(lines) = &flowed {
            bodies.insert(message.id.clone(), flow::body_from_lines(lines, column));
        }
        let (body, plain) = match &rendered {
            Some((markdown, plain)) => (markdown.clone(), plain.clone()),
            None => (markdown::to_styled(&body_text, &mention_ctx), shown.clone()),
        };
        let display = if real && !message.name.is_empty() {
            message.name.clone()
        } else {
            message.username.clone()
        };
        let uid = text(&message.raw, "/u/_id");
        let (edited, edited_by, edited_avatar) = editor_of(st, &message.raw, system);
        let row = Msg {
            id: message.id.clone().into(),
            name: display.into(),
            username: if real {
                message.username.clone().into()
            } else {
                "".into()
            },
            time: i18n::message_time(lang, &message.ts, clock).into(),
            avatar: avatar_for(st, &message.username),
            roles: model(visible_roles(st, &uid)),
            body: slint::StyledText::from_markdown(&body)
                .unwrap_or_else(|_| slint::StyledText::from_plain_text(&plain)),
            plain: plain.into(),
            flow: flowed.is_some(),
            lines: model(message_lines(flowed.unwrap_or_default(), scale)),
            flow_height,
            system,
            sequential: false,
            day: if new_day { day.into() } else { "".into() },
            first_unread: false,
            edited,
            edited_by,
            edited_avatar,
            attachments: model(attachments(st, message, &mention_ctx, column, scale, flags)),
            previews: model(link_previews(st, message, flags, column)),
            reactions: model(reactions(message, &me, lang, scale)),
            broadcast_reply: broadcast_reply_of(st, message),
            otr: otr_mark.into(),
            receipt: receipt_of(st, &message.raw),
            links: model(link_rows(message, lang)),
            translated: chrome.translated,
            translating: chrome.translating,
            snippet_label: snippet_caption(lang, message, st.flex == "snippeted-messages"),
            pinned_label: pinned_label(lang, &message.raw),
            can_delete: can_delete_message(st, message),
            ..location_fields(st, &message.raw)
        };
        FLEX_CACHE.with(|cache| {
            let mut cache = cache.borrow_mut();
            if cache.len() > 512 { cache.clear(); }
            cache.insert(cache_key, (fingerprint, row.clone(), bodies.get(&message.id).cloned()));
        });
        out.push(row);
    }
    (out, fingerprints, bodies)
}

fn remember_bodies(state: &Shared, room: bool, bodies: HashMap<String, flow::SelectableBody>) {
    let mut st = state.borrow_mut();
    if room {
        st.select.room = bodies;
    } else {
        st.select.flex = bodies;
    }
    let id = st.select.id.clone();
    if !id.is_empty() && st.select.body(&id).is_none() {
        st.select.id.clear();
        st.select.dragging = false;
        st.select.moved = false;
    }
}

fn store_room_bodies(state: &Shared, bodies: HashMap<String, flow::SelectableBody>) {
    remember_bodies(state, true, bodies);
}

fn store_flex_bodies(state: &Shared, bodies: HashMap<String, flow::SelectableBody>) {
    remember_bodies(state, false, bodies);
}

/// True when a selection drag is in progress: the repaint is queued instead
/// of rebuilding the list under the pointer.
fn defer_repaint(state: &Shared) -> bool {
    let mut st = state.borrow_mut();
    if st.select.dragging {
        st.select.repaint_pending = true;
        true
    } else {
        false
    }
}

pub fn paint_selection(ui: &App, state: &Shared) {
    let st = state.borrow();
    let id = st.select.id.clone();
    let anchor = st.select.anchor;
    let focus = st.select.focus;
    let rects = st
        .select
        .body(&id)
        .map(|body| flow::selection_rects(body, anchor, focus))
        .unwrap_or_default();
    drop(st);
    if std::env::var_os("ZOCKET_DEBUG_SELECT").is_some() {
        eprintln!("paint_selection id={id} anchor={anchor} focus={focus} rects={rects:?}");
    }
    if id.is_empty() || anchor == focus || rects.is_empty() {
        ui.set_selection_id(SharedString::default());
        ui.set_selection_rects(model(Vec::<SelRect>::new()));
        return;
    }
    ui.set_selection_id(id.into());
    ui.set_selection_rects(model(
        rects
            .into_iter()
            .map(|rect| SelRect {
                x: rect.x,
                y: rect.y,
                w: rect.w,
                h: rect.h,
            })
            .collect::<Vec<_>>(),
    ));
}

#[cfg(test)]
mod info_tests {
    use super::{is_broadcast, is_sequential, rail_unread};

    fn chat(ts: &str, raw: serde_json::Value) -> zocket_protocol::ChatMessage {
        zocket_protocol::ChatMessage {
            id: "m".into(),
            room_id: "r".into(),
            text: String::new(),
            username: "me".into(),
            name: String::new(),
            ts: ts.into(),
            kind: String::new(),
            raw,
        }
    }

    #[test]
    fn grouping_uses_server_period_and_uploads_keep_a_header() {
        let prev = chat(
            "2026-12-16T10:00:00.000Z",
            serde_json::json!({"u": {"_id": "u1"}}),
        );
        let four_min = chat(
            "2026-12-16T10:04:00.000Z",
            serde_json::json!({"u": {"_id": "u1"}}),
        );
        // Default period 300s: 4 minutes still groups (official 0.74 rule).
        assert!(is_sequential(false, false, &prev, &four_min, "u1", 300));
        assert!(!is_sequential(false, false, &prev, &four_min, "u1", 60));
        let upload = chat(
            "2026-12-16T10:01:00.000Z",
            serde_json::json!({"u": {"_id": "u1"}, "file": {"_id": "f1"}}),
        );
        assert!(!is_sequential(false, false, &prev, &upload, "u1", 300));
        assert!(!is_sequential(false, false, &upload, &four_min, "u1", 300));
        let preview = chat(
            "2026-12-16T10:01:00.000Z",
            serde_json::json!({"u": {"_id": "u1"}, "attachments": [{"title": "x"}]}),
        );
        assert!(is_sequential(false, false, &prev, &preview, "u1", 300));
    }

    #[test]
    fn rail_badge_counts_unread_not_mentions() {
        assert_eq!(rail_unread([(2, false), (0, false)].into_iter()), 2);
        assert_eq!(rail_unread([(2, false), (5, true)].into_iter()), 2);
        assert_eq!(rail_unread([(0, false)].into_iter()), 0);
    }
    use serde_json::json;

    #[test]
    fn broadcast_label_follows_the_room_flag() {
        assert!(is_broadcast(&json!({"broadcast": true})));
        assert!(!is_broadcast(&json!({"broadcast": false})));
        assert!(!is_broadcast(&json!({})));
    }
}

#[cfg(test)]
mod jump_tests {
    use super::{
        flex_apply_mode, offers_jump, pinned_label, sort_search_results, unpin_label, FlexApply,
    };
    use serde_json::json;

    #[test]
    fn flex_repaint_keeps_rows_in_place_unless_they_move() {
        let rows = |ids: &[&str]| {
            ids.iter()
                .map(|id| (id.to_string(), 1u64))
                .collect::<Vec<_>>()
        };
        // Same results repainted (refresh/cancel): in place, so the
        // scroll position over long rows holds.
        assert_eq!(
            flex_apply_mode(&rows(&["a", "b"]), &rows(&["a", "b"]), 2),
            FlexApply::InPlace
        );
        // Older results appended below: in place + push.
        assert_eq!(
            flex_apply_mode(&rows(&["a", "b"]), &rows(&["a", "b", "c"]), 2),
            FlexApply::InPlace
        );
        // Partial results inserted above / a new search / first paint.
        assert_eq!(
            flex_apply_mode(&rows(&["b"]), &rows(&["a", "b"]), 1),
            FlexApply::Wholesale
        );
        assert_eq!(
            flex_apply_mode(&rows(&["a", "b"]), &rows(&["a"]), 2),
            FlexApply::Wholesale
        );
        assert_eq!(flex_apply_mode(&[], &rows(&["a"]), 0), FlexApply::Wholesale);
        // Model replaced behind our back: do not trust the prefix.
        assert_eq!(
            flex_apply_mode(&rows(&["a", "b"]), &rows(&["a", "b"]), 0),
            FlexApply::Wholesale
        );
    }

    #[test]
    fn pinned_indicator_label_and_clear_unpin_label() {
        assert_eq!(pinned_label("ja", &json!({})).as_str(), "");
        assert_eq!(
            pinned_label("ja", &json!({"pinned": false})).as_str(),
            ""
        );
        assert_eq!(
            pinned_label("ja", &json!({"pinned": true})).as_str(),
            "ピン留め済み"
        );
        assert_eq!(
            pinned_label(
                "ja",
                &json!({"pinned": true, "pinnedBy": {"username": "admin"}})
            )
            .as_str(),
            "adminがピン留め"
        );
        assert_eq!(unpin_label("ja"), "ピン留めを解除");
    }

    #[test]
    fn search_results_are_newest_first() {
        let message = |id: &str, ts: &str| zocket_protocol::ChatMessage {
            id: id.into(),
            room_id: "r".into(),
            text: String::new(),
            username: "u".into(),
            name: String::new(),
            ts: ts.into(),
            kind: String::new(),
            raw: json!({}),
        };
        let mut results = vec![
            message("old", "2026-12-20T10:00:00.000Z"),
            message("new", "2026-12-23T10:00:00.000Z"),
            message("mid", "2026-12-22T10:00:00.000Z"),
            message("new-b", "2026-12-23T10:00:00.000Z"),
        ];
        sort_search_results(&mut results);
        let ids: Vec<_> = results.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, ["new-b", "new", "mid", "old"]);
    }

    #[test]
    fn search_starred_pinned_and_mentions_offer_jump() {
        for id in [
            "rocket-search",
            "starred-messages",
            "pinned-messages",
            "mentions",
        ] {
            assert!(offers_jump(id), "{id}");
        }
        assert!(!offers_jump("uploaded-files-list"));
        assert!(!offers_jump("channel-settings"));
        assert!(!offers_jump("members-list"));
        assert!(!offers_jump(""));
    }
}

#[cfg(test)]
mod role_tests {
    use super::{collect_roles, edited_username, user_actions, UserActionCtx};
    use serde_json::json;

    fn ctx<'a>(username: &'a str, kind: &'a str, name: &'a str) -> UserActionCtx<'a> {
        UserActionCtx {
            username,
            me: "me",
            room_kind: kind,
            room_name: name,
            direct_actions: kind != "d",
            blocker: false,
            owner: false,
            leader: false,
            moderator: false,
            ignored: false,
            muted: false,
            can_create_dm: false,
            known_dm: false,
            can_set_owner: false,
            can_set_leader: false,
            can_set_moderator: false,
            can_mute: false,
            can_remove: false,
            call_enabled: false,
            call_local_null: false,
            call_remotes: 0,
            call_in_progress: false,
        }
    }

    #[test]
    fn dm_partner_shows_block_and_not_conversation() {
        let mut dm = ctx("alice", "d", "alice");
        dm.can_create_dm = true;
        let ids: Vec<_> = user_actions(&dm)
            .into_iter()
            .map(|action| action.id)
            .collect();
        assert_eq!(ids, ["block"]);
        dm.blocker = true;
        let ids: Vec<_> = user_actions(&dm)
            .into_iter()
            .map(|action| action.id)
            .collect();
        assert_eq!(ids, ["unblock"]);
        dm.blocker = false;
        dm.can_mute = true;
        dm.can_remove = true;
        let ids: Vec<_> = user_actions(&dm)
            .into_iter()
            .map(|action| action.id)
            .collect();
        assert_eq!(ids, ["block"], "a DM does not show channel actions");
    }

    #[test]
    fn member_card_omits_the_admin_block() {
        // `userDetailShowAdmin()` is true for every stock room type, so Edit,
        // Delete, Make admin, Activate, and Reset E2E are not built here.
        for kind in ["c", "p", "d", "l"] {
            let mut room = ctx("alice", kind, "general");
            room.direct_actions = kind != "d";
            let ids: Vec<_> = user_actions(&room)
                .into_iter()
                .map(|action| action.id)
                .collect();
            for hidden in [
                "edit",
                "delete",
                "admin",
                "unadmin",
                "activate",
                "deactivate",
                "reset-e2e",
            ] {
                assert!(!ids.contains(&hidden), "{kind} showed {hidden}");
            }
        }
    }

    #[test]
    fn room_member_actions_follow_permissions() {
        let mut room = ctx("alice", "c", "general");
        let ids: Vec<_> = user_actions(&room)
            .into_iter()
            .map(|action| action.id)
            .collect();
        assert_eq!(
            ids,
            ["ignore"],
            "no create-d and no moderation still ignores"
        );
        room.can_create_dm = true;
        room.can_mute = true;
        room.can_remove = true;
        let ids: Vec<_> = user_actions(&room)
            .into_iter()
            .map(|action| action.id)
            .collect();
        assert_eq!(ids, ["dm", "ignore", "mute", "remove"]);
        room.known_dm = true;
        room.can_create_dm = false;
        room.room_name = "alice";
        let ids: Vec<_> = user_actions(&room)
            .into_iter()
            .map(|action| action.id)
            .collect();
        assert!(
            !ids.contains(&"dm"),
            "the open DM does not offer Conversation"
        );
        room.room_name = "general";
        room.can_mute = false;
        room.can_remove = false;
        let ids: Vec<_> = user_actions(&room)
            .into_iter()
            .map(|action| action.id)
            .collect();
        assert_eq!(ids, ["dm", "ignore"]);
    }

    #[test]
    fn channel_call_buttons_follow_webrtc_and_the_null_check() {
        let mut room = ctx("alice", "c", "general");
        room.call_enabled = true;
        let ids: Vec<_> = user_actions(&room)
            .into_iter()
            .map(|action| action.id)
            .collect();
        assert_eq!(ids, ["start-video", "start-audio", "ignore"]);
        room.call_in_progress = true;
        let ids: Vec<_> = user_actions(&room)
            .into_iter()
            .map(|action| action.id)
            .collect();
        assert_eq!(ids, ["join-video", "join-audio", "ignore"]);
        room.call_in_progress = false;
        room.call_local_null = true;
        let ids: Vec<_> = user_actions(&room)
            .into_iter()
            .map(|action| action.id)
            .collect();
        assert_eq!(ids, ["ignore"]);
        room.call_remotes = 1;
        let ids: Vec<_> = user_actions(&room)
            .into_iter()
            .map(|action| action.id)
            .collect();
        assert_eq!(ids, ["start-video", "start-audio", "ignore"]);
        let mut dm = ctx("alice", "d", "alice");
        dm.call_enabled = true;
        let ids: Vec<_> = user_actions(&dm)
            .into_iter()
            .map(|action| action.id)
            .collect();
        assert_eq!(ids, ["block"]);
    }

    #[test]
    fn role_badges_use_room_and_user_roles() {
        let labels = collect_roles(
            &["admin".into(), "user".into()],
            &["owner".into(), "admin".into()],
            true,
        );
        assert_eq!(labels, vec!["Admin", "Owner"]);
    }

    #[test]
    fn hidden_roles_and_unknown_ids_are_not_badges() {
        assert!(collect_roles(&["admin".into()], &["owner".into()], false).is_empty());
        assert!(collect_roles(&["custom-role".into()], &[], true).is_empty());
    }

    #[test]
    fn edited_by_is_present_on_an_edited_message() {
        let raw = json!({
            "editedAt": "2026-11-16T05:51:00.000Z",
            "editedBy": {"_id": "bob-id", "username": "bob"}
        });
        assert_eq!(edited_username(&raw), "bob");
        let missing = json!({
            "editedAt": "2026-11-16T05:51:00.000Z"
        });
        assert_eq!(edited_username(&missing), "?");
        assert_eq!(edited_username(&json!({"msg": "hi"})), "");
    }
}

#[cfg(test)]
mod message_menu_tests {
    use super::{
        apply_home_after_unread, ignore_menu_id, message_items, settle_unread, show_mark_unread,
        suppress_auto_read, unread_navigation, UnreadNav,
    };
    use serde_json::json;
    use zocket_protocol::{ChatMessage, Room};

    fn message(id: &str, author_id: &str, username: &str) -> ChatMessage {
        ChatMessage {
            id: id.into(),
            room_id: "ROOM".into(),
            text: "hello".into(),
            username: username.into(),
            name: String::new(),
            ts: "2023-11-14T22:13:20.000Z".into(),
            kind: String::new(),
            raw: json!({
                "_id": id,
                "rid": "ROOM",
                "msg": "hello",
                "ts": "2023-11-14T22:13:20.000Z",
                "u": {"_id": author_id, "username": username}
            }),
        }
    }

    fn room(ignored: Option<Vec<&str>>) -> Room {
        let mut sub = json!({
            "rid": "ROOM",
            "t": "c",
            "name": "general",
            "unread": 3,
            "alert": false,
            "open": true
        });
        if let Some(ids) = ignored {
            sub["ignored"] = json!(ids);
        }
        Room {
            id: "ROOM".into(),
            kind: "c".into(),
            name: "general".into(),
            topic: String::new(),
            unread: 3,
            alert: false,
            favorite: false,
            open: true,
            last_message: String::new(),
            users_count: 2,
            sub,
            room: json!({}),
        }
    }

    fn state(own: bool, ignored: Option<Vec<&str>>, lang: &str) -> crate::State {
        let mut st = crate::State::new("local".into(), lang.into());
        st.me = json!({"_id": "me-id", "username": "me"});
        st.selected = "ROOM".into();
        st.target = "m1".into();
        let (author, name) = if own {
            ("me-id", "me")
        } else {
            ("other-id", "other")
        };
        st.messages.push(message("m1", author, name));
        st.rooms.push(room(ignored));
        st
    }

    fn ids(st: &crate::State) -> Vec<String> {
        message_items(st)
            .into_iter()
            .map(|item| item.id.to_string())
            .collect()
    }

    #[test]
    fn menu_shows_ignore_or_unignore_from_the_subscription() {
        assert_eq!(ignore_menu_id(false, "other-id", &[]), Some("ignore"));
        assert_eq!(
            ignore_menu_id(false, "other-id", &["other-id".into()]),
            Some("unignore")
        );
        assert_eq!(
            ignore_menu_id(true, "me-id", &["me-id".into()]),
            None,
            "an own message shows neither"
        );
        assert!(show_mark_unread(false));
        assert!(!show_mark_unread(true));

        let open = state(false, None, "en");
        let open_ids = ids(&open);
        assert!(open_ids.ends_with(&["msg:ignore".into(), "msg:unread".into()]));
        assert!(!open_ids.iter().any(|id| id == "msg:unignore"));
        let ignore = message_items(&open)
            .into_iter()
            .find(|item| item.id == "msg:ignore")
            .unwrap();
        assert_eq!(ignore.label.as_str(), "Ignore");
        let unread = message_items(&open)
            .into_iter()
            .find(|item| item.id == "msg:unread")
            .unwrap();
        assert_eq!(unread.label.as_str(), "Mark As Unread");

        let blocked = state(false, Some(vec!["other-id"]), "ja");
        let blocked_ids = ids(&blocked);
        assert!(blocked_ids.ends_with(&["msg:unignore".into(), "msg:unread".into()]));
        assert!(!blocked_ids.iter().any(|id| id == "msg:ignore"));
        let unignore = message_items(&blocked)
            .into_iter()
            .find(|item| item.id == "msg:unignore")
            .unwrap();
        assert_eq!(unignore.label.as_str(), "Unignore");
        let unread = message_items(&blocked)
            .into_iter()
            .find(|item| item.id == "msg:unread")
            .unwrap();
        assert_eq!(unread.label.as_str(), "未読としてマーク");

        let mine = state(true, Some(vec!["me-id"]), "en");
        let mine_ids = ids(&mine);
        assert!(!mine_ids
            .iter()
            .any(|id| { id == "msg:ignore" || id == "msg:unignore" || id == "msg:unread" }));
    }

    #[test]
    fn message_info_leads_the_menu_when_receipts_store_users() {
        let off = state(false, None, "en");
        assert!(!ids(&off).iter().any(|id| id == "msg:info"));
        let mut on = state(false, None, "en");
        on.settings
            .insert("Message_Read_Receipt_Store_Users".into(), json!(true));
        let labels = ids(&on);
        assert_eq!(labels.first().map(String::as_str), Some("msg:info"));
        assert_eq!(labels.get(1).map(String::as_str), Some("msg:reply"));
        let info = message_items(&on)
            .into_iter()
            .find(|item| item.id == "msg:info")
            .unwrap();
        assert_eq!(info.label.as_str(), "Message info");
        assert_eq!(info.icon.as_str(), "info-circled");
        let mut japanese = state(true, None, "ja");
        japanese
            .settings
            .insert("Message_Read_Receipt_Store_Users".into(), json!(true));
        let info = message_items(&japanese)
            .into_iter()
            .find(|item| item.id == "msg:info")
            .unwrap();
        assert_eq!(info.label.as_str(), "メッセージ情報");
    }

    #[test]
    fn snippet_and_translate_rows_follow_the_setting_and_permission() {
        let mut st = state(false, None, "en");
        assert!(!ids(&st)
            .iter()
            .any(|id| id == "msg:snippet" || id == "msg:translate"));
        st.settings
            .insert("Message_AllowSnippeting".into(), json!(true));
        st.permissions.insert("snippet-message".into());
        let labels = ids(&st);
        let quote = labels.iter().position(|id| id == "msg:quote").unwrap();
        let star = labels.iter().position(|id| id == "msg:star").unwrap();
        let snippet = labels.iter().position(|id| id == "msg:snippet").unwrap();
        assert!(quote < snippet && snippet < star);
        assert_eq!(
            message_items(&st)
                .into_iter()
                .find(|item| item.id == "msg:snippet")
                .unwrap()
                .label
                .as_str(),
            "Snippet"
        );

        let mut own = state(true, None, "ja");
        own.settings
            .insert("AutoTranslate_Enabled".into(), json!(true));
        own.permissions.insert("auto-translate".into());
        assert!(!ids(&own).iter().any(|id| id == "msg:translate"));
        let mut other = state(false, None, "ja");
        other
            .settings
            .insert("AutoTranslate_Enabled".into(), json!(true));
        other.permissions.insert("auto-translate".into());
        let labels = ids(&other);
        assert_eq!(labels.last().map(String::as_str), Some("msg:translate"));

        let mut saved = state(false, None, "en");
        saved
            .settings
            .insert("Webdav_Integration_Enabled".into(), json!(true));
        saved.webdav_accounts.push(zocket_protocol::WebdavAccount {
            id: "abc".into(),
            username: "ada".into(),
            server_url: "https://files.example".into(),
            name: "Notes".into(),
        });
        assert!(!ids(&saved).iter().any(|id| id == "msg:webdav"));
        saved.messages[0].raw["file"] = json!({"_id": "f1", "name": "notes.txt"});
        let with_file = ids(&saved);
        assert_eq!(with_file.last().map(String::as_str), Some("msg:webdav"));
        assert_eq!(
            message_items(&other)
                .into_iter()
                .find(|item| item.id == "msg:translate")
                .unwrap()
                .label
                .as_str(),
            "元に戻す/翻訳済み"
        );
    }

    #[test]
    fn unread_success_returns_home_and_a_failure_stays() {
        assert_eq!(unread_navigation(true, true), UnreadNav::Home);
        assert_eq!(unread_navigation(false, true), UnreadNav::Stay);
        assert_eq!(unread_navigation(true, false), UnreadNav::Stay);
        assert!(suppress_auto_read(Some("ROOM"), "ROOM"));
        assert!(!suppress_auto_read(Some("ROOM"), "OTHER"));
        assert!(!suppress_auto_read(None, "ROOM"));

        let mut st = state(false, None, "en");
        st.flex = "channel-settings".into();
        st.unread_hold = Some("ROOM".into());
        st.typing.push("other".into());
        let ts = json!("2023-11-14T22:13:20.000Z");
        assert_eq!(settle_unread(&mut st, true, "ROOM", &ts), UnreadNav::Home);
        assert!(st.selected.is_empty());
        assert!(st.messages.is_empty());
        assert!(st.flex.is_empty());
        assert!(st.typing.is_empty());
        assert!(st.unread_hold.is_none());
        assert!(st.target.is_empty());
        assert!(st.rooms[0].alert);
        assert!(st.rooms[0].open);
        assert_eq!(
            st.rooms[0].unread, 3,
            "the counter is left as the server left it"
        );
        assert_eq!(st.rooms[0].sub["alert"], true);
        assert_eq!(st.rooms[0].sub["open"], true);
        assert_eq!(st.rooms[0].sub["ls"]["$date"], 1_700_000_000_000_i64);

        let mut gone = state(false, None, "en");
        gone.rooms.clear();
        gone.unread_hold = Some("ROOM".into());
        assert_eq!(settle_unread(&mut gone, true, "ROOM", &ts), UnreadNav::Stay);
        assert_eq!(gone.selected, "ROOM");
        assert_eq!(gone.messages.len(), 1);
        assert!(gone.unread_hold.is_none());

        let mut failed = state(false, None, "en");
        failed.unread_hold = Some("ROOM".into());
        assert_eq!(
            settle_unread(&mut failed, false, "ROOM", &ts),
            UnreadNav::Stay
        );
        assert_eq!(failed.selected, "ROOM");
        assert!(!failed.rooms[0].alert);
        assert!(failed.unread_hold.is_none());
        apply_home_after_unread(&mut failed, "ROOM", &ts);
        assert!(failed.selected.is_empty());
    }
}

fn item(kind: &str, id: &str, label: String, icon: &str, bold: bool) -> PopItem {
    PopItem {
        kind: kind.into(),
        id: id.into(),
        label: label.into(),
        icon: icon.into(),
        tint: slint::Color::from_rgb_u8(0x2f, 0x34, 0x3d),
        bold,
    }
}

fn status_item(id: &str, label: String, color: (u8, u8, u8)) -> PopItem {
    PopItem {
        tint: slint::Color::from_rgb_u8(color.0, color.1, color.2),
        ..item("status", id, label, "circle", false)
    }
}

fn divider() -> PopItem {
    item("divider", "", String::new(), "", false)
}

fn title(label: String) -> PopItem {
    item("title", "", label, "", false)
}

/// `messageBox.actions.get()` for the `+` menu: video, Computer, My location.
fn composer_menu(st: &crate::State) -> Vec<PopItem> {
    let lang = st.lang.as_str();
    let upload = st.setting_bool("FileUpload_Enabled", true);
    // Video messages do not work in this client; the menu item is removed
    // at the user's request instead of offering a broken action.
    let video = false;
    let location = share_available(
        st.setting_bool("MapView_Enabled", false),
        &st.setting_str("MapView_GMapsAPIKey", ""),
        st.geo,
    );
    let mut rows: Vec<PopItem> = composer_actions(upload, video, location)
        .into_iter()
        .map(|entry| {
            if entry.kind == "title" {
                title(t(lang, entry.label))
            } else {
                item("item", entry.id, t(lang, entry.label), entry.icon, false)
            }
        })
        .collect();
    let webdav = st.setting_bool("Webdav_Integration_Enabled", false);
    for entry in zocket_protocol::plus_entries(webdav, &st.webdav_accounts) {
        if entry.kind == "title" {
            rows.push(title(t(lang, &entry.label)));
        } else {
            rows.push(item(
                "item",
                &entry.id,
                t(lang, &entry.label),
                entry.icon,
                false,
            ));
        }
    }
    rows
}

/// Account rows for Integrations and the Save to WebDAV list.
pub fn webdav_accounts(ui: &App, state: &Shared) {
    let st = state.borrow();
    let lang = st.lang.as_str();
    ui.set_webdav_accounts(model(
        st.webdav_accounts
            .iter()
            .map(|account| WebdavAccountRow {
                id: account.id.clone().into(),
                label: t(lang, &account.label()).into(),
            })
            .collect(),
    ));
    ui.set_webdav_selected(st.webdav_selected.clone().into());
}

/// `webdavFilePicker` rows. `back` is drawn by the dialog when the folder is not `/`.
pub fn webdav_picker(ui: &App, state: &Shared) {
    let st = state.borrow();
    let Some(picker) = &st.webdav_picker else {
        ui.set_webdav_picker_open(false);
        return;
    };
    let lang = st.lang.as_str();
    ui.set_webdav_picker_title(tf(lang, "Upload_From", &[("name", &picker.label)]).into());
    ui.set_webdav_picker_back(!zocket_protocol::folder_is_root(&picker.folder));
    ui.set_webdav_picker_loading(picker.loading);
    ui.set_webdav_picker_rows(model(
        picker
            .nodes
            .iter()
            .enumerate()
            .map(|(index, node)| {
                let thumb =
                    zocket_protocol::node_thumb(&node.basename, &node.node_type, &node.mime);
                WebdavFileRow {
                    id: index.to_string().into(),
                    icon: thumb.icon.into(),
                    extension: thumb.extension.into(),
                    name: node.basename.clone().into(),
                    detail: node.lastmod.clone().into(),
                }
            })
            .collect(),
    ));
    ui.set_webdav_picker_open(true);
}

/// `mapview.js`: a static map when the key is set, otherwise the Shared Location link.
fn location_fields(st: &crate::State, raw: &Value) -> Msg {
    let mut msg = Msg::default();
    let Some(point) = message_point(raw) else {
        return msg;
    };
    let place = shared_place(point, &st.setting_str("MapView_GMapsAPIKey", ""));
    msg.location_href = place.href.into();
    msg.location_width = 250.0;
    msg.location_height = 250.0;
    if place.image.is_empty() {
        msg.location_label = t(&st.lang, "Shared_Location").into();
    } else {
        msg.location_has_image = true;
        if let Some(Some(image)) = st.images.get(&place.image) {
            msg.location_image = image.clone();
        }
    }
    msg
}

/// Icon names this module passes to the sidebar toolbar and popovers.
#[cfg(test)]
pub const ICONS_USED: &[&str] = &[
    "magnifier",
    "globe",
    "th-list",
    "list",
    "list-alt",
    "sort",
    "edit-rounded",
    "menu",
    "user",
    "sign-out",
    "circle",
    "user-rounded",
    "clock",
    "sort-amount-down",
    "star",
    "eye-off",
    "customize",
    "livechat",
    "video",
    "map-pin",
    "computer",
    "plus",
    "cloud-plus",
    "upload",
    "info-circled",
    "team",
    "user-plus",
    "clip",
    "at",
    "keyboard",
    "mail",
    "pin",
    "key",
    "bell",
    "trash",
    "jump",
];

pub fn open_popover(ui: &App, state: &Shared, kind: &str, x: f32, y: f32, right: bool) {
    let st = state.borrow();
    let lang = st.lang.as_str();
    let items: Vec<PopItem> = match kind {
        "server" => vec![
            item(
                "item",
                "server-reload",
                i18n::shell(lang, "shell.reload-server").unwrap_or_default(),
                "reload",
                false,
            ),
            item(
                "item",
                "server-remove",
                i18n::shell(lang, "shell.remove-server").unwrap_or_default(),
                "trash",
                false,
            ),
            item(
                "item",
                "server-devtools",
                i18n::shell(lang, "shell.open-devtools").unwrap_or_default(),
                "code",
                false,
            ),
        ],
        "user" => {
            let mut items = vec![
                title(t(lang, "User")),
                status_item("status:online", t(lang, "online"), (0x2d, 0xe0, 0xa5)),
                status_item("status:away", t(lang, "away"), (0xff, 0xd2, 0x1f)),
                status_item("status:busy", t(lang, "busy"), (0xf5, 0x45, 0x5c)),
                status_item("status:offline", t(lang, "invisible"), (0xcb, 0xce, 0xd1)),
                divider(),
                item(
                    "item",
                    "presence-schedule",
                    "ステータス予約…".to_string(),
                    "clock",
                    false,
                ),
            ];
            if let Some(plan) = &st.presence_plan {
                items.push(item(
                    "item",
                    "presence-schedule",
                    format!(
                        "予約中: {} → {}",
                        crate::schedule::format_local(plan.due),
                        crate::presence_sched::label(&plan.target_status)
                    ),
                    "clock",
                    true,
                ));
            }
            items.push(divider());
            items.push(item("item", "account", t(lang, "My_Account"), "user", false));
            items.push(item("item", "logout", t(lang, "Logout"), "sign-out", false));
            items
        }
        "view" => {
            let mode = st.pref_str("sidebarViewMode", "medium");
            let mut items = Vec::new();
            if st.setting_bool("Store_Last_Message", true) {
                items.push(item(
                    "item",
                    "view-extended",
                    t(lang, "Extended"),
                    "th-list",
                    mode == "extended",
                ));
            }
            items.push(item(
                "item",
                "view-medium",
                t(lang, "Medium"),
                "list",
                mode == "medium",
            ));
            items.push(item(
                "item",
                "view-condensed",
                t(lang, "Condensed"),
                "list-alt",
                mode == "condensed",
            ));
            items.push(divider());
            let hidden = st.pref_bool("sidebarHideAvatar", false);
            items.push(item(
                "item",
                "hide-avatars",
                t(
                    lang,
                    if hidden {
                        "Show_Avatars"
                    } else {
                        "Hide_Avatars"
                    },
                ),
                "user-rounded",
                false,
            ));
            items
        }
        "sort" => {
            let activity = st.pref_str("sidebarSortby", "alphabetical") == "activity";
            vec![
                item(
                    "item",
                    "sort-alphabetical",
                    t(lang, "Alphabetical"),
                    "sort",
                    !activity,
                ),
                item(
                    "item",
                    "sort-activity",
                    t(lang, "Activity"),
                    "clock",
                    activity,
                ),
                divider(),
                item(
                    "item",
                    "group-type",
                    t(lang, "Group_by_Type"),
                    "sort-amount-down",
                    st.pref_bool("sidebarGroupByType", true),
                ),
                item(
                    "item",
                    "group-favorites",
                    t(lang, "Group_favorites"),
                    "star",
                    st.pref_bool("sidebarShowFavorites", true),
                ),
                item(
                    "item",
                    "unread-on-top",
                    t(lang, "Unread_on_top"),
                    "eye-off",
                    st.pref_bool("sidebarShowUnread", false),
                ),
            ]
        }
        "options" => crate::livechat_ui::options_items(&st)
            .into_iter()
            .map(|entry| item("item", entry.id, t(lang, entry.label), entry.icon, false))
            .collect(),
        "more" => st
            .room()
            .map(|room| {
                room_header_actions(&st, room)
                    .into_iter()
                    .filter(|action| action.in_more)
                    .map(|action| {
                        item(
                            "item",
                            &format!("flex:{}", action.id),
                            t(lang, action.title),
                            action.icon,
                            false,
                        )
                    })
                    .collect()
            })
            .unwrap_or_default(),
        "composer" => composer_menu(&st),
        "retention" => {
            let choice = ui.global::<crate::RoomForm>().get_retention().to_string();
            vec![
                item(
                    "item",
                    "retention:default",
                    t(lang, "Default"),
                    "",
                    choice == "default",
                ),
                item(
                    "item",
                    "retention:enabled",
                    t(lang, "Enabled"),
                    "",
                    choice == "enabled",
                ),
                item(
                    "item",
                    "retention:disabled",
                    t(lang, "Disabled"),
                    "",
                    choice == "disabled",
                ),
            ]
        }
        "message" => message_items(&st),
        "reminder" => {
            let mut items = vec![title("後で思い出す".to_string())];
            for preset in crate::reminders::PRESETS {
                items.push(item(
                    "item",
                    &format!("remind:{preset}"),
                    crate::reminders::preset_label(preset).to_string(),
                    "bell",
                    false,
                ));
            }
            items
        }
        // Pinned/starred/search list menu: jump, plus pin/unpin so a
        // pinned message can be unpinned from the pinned list itself
        // (it only offered Jump, so unpinning there was impossible).
        "flex-message" if offers_jump(&st.flex) => {
            let mut items = if st.search_global_mode {
                Vec::new()
            } else {
                vec![item(
                    "item",
                    "msg:jump",
                    t(lang, "Jump_to_message"),
                    "jump",
                    false,
                )]
            };
            let pinned = st
                .flex_messages
                .iter()
                .find(|m| m.id == st.target)
                .or_else(|| st.messages.iter().find(|m| m.id == st.target))
                .is_some_and(|m| {
                    m.raw.get("pinned").and_then(|value| value.as_bool()) == Some(true)
                });
            if st.setting_bool("Message_AllowPinning", true) && st.can("pin-message") {
                items.push(if pinned {
                    item("item", "msg:unpin", unpin_label(lang), "pin", false)
                } else {
                    item("item", "msg:pin", t(lang, "Pin_Message"), "pin", false)
                });
            }
            items
        }
        other => {
            if let Some(field) = other.strip_prefix("notify:") {
                alert_menu(lang, field, &st.audio_assets)
            } else {
                match other.strip_prefix("pref:") {
                    Some(key) => prefs::options(key, lang, &st.audio_assets)
                        .into_iter()
                        .map(|(value, label)| item("item", &value, label, "", false))
                        .collect(),
                    None => Vec::new(),
                }
            }
        }
    };
    drop(st);
    state.borrow_mut().popover = kind.to_string();
    ui.set_popover_items(model(items));
    ui.set_popover_x(x);
    ui.set_popover_y(y);
    ui.set_popover_right(right);
    ui.set_popover_open(true);
}

/// Room-row menu from `sidebarItem.js`. `x` and `y` are inside the content
/// area (the server strip is already subtracted).
pub fn open_room_menu(ui: &App, state: &Shared, id: String, x: f32, y: f32) {
    let items = {
        let st = state.borrow();
        let Some(room) = st.rooms.iter().find(|room| room.id == id) else {
            return;
        };
        let hidden = room
            .sub
            .get("hideUnreadStatus")
            .and_then(|value| value.as_bool())
            .unwrap_or(false);
        let kind = room
            .room
            .get("t")
            .and_then(|value| value.as_str())
            .filter(|kind| !kind.is_empty())
            .unwrap_or(room.kind.as_str());
        let can_leave = match room.room.get("cl") {
            Some(value) => value.as_bool(),
            None => None,
        };
        let spec = zocket_protocol::RoomMenuRoom {
            kind: kind.to_string(),
            alert: room.alert && !hidden,
            favorite: room.favorite,
            favorite_enabled: st.setting_bool("Favorite_Rooms", true),
            subscribed: room.sub.is_object(),
            has_room: room.room.is_object(),
            allow_leave_channel: st.can("leave-c"),
            allow_leave_group: st.can("leave-p"),
            can_leave,
        };
        let lang = st.lang.as_str();
        zocket_protocol::room_menu(&spec)
            .into_iter()
            .map(|entry| {
                let mut row = item(
                    "item",
                    entry.id,
                    t(lang, entry.label_key),
                    entry.icon,
                    false,
                );
                if entry.danger {
                    row.tint = slint::Color::from_rgb_u8(0xf5, 0x45, 0x5c);
                }
                row
            })
            .collect::<Vec<_>>()
    };
    state.borrow_mut().popover = format!("room:{id}");
    ui.set_popover_items(model(items));
    ui.set_popover_x(x);
    ui.set_popover_y(y);
    ui.set_popover_right(false);
    ui.set_popover_open(true);
}

/// Search, starred, pinned and mentions (`actionContext` on those templates).
/// The room message menu does not offer Jump to message.
pub(crate) fn offers_jump(flex_id: &str) -> bool {
    matches!(
        flex_id,
        "rocket-search" | "starred-messages" | "pinned-messages" | "mentions"
    )
}

/// 0.74.3 `MessageAction` buttons for the message the menu was opened on, in
/// their `order`, filtered by ownership, permissions and the Message_Allow* settings.
fn message_items(st: &crate::State) -> Vec<PopItem> {
    let lang = st.lang.as_str();
    // The pinned/starred/search flex lists hold their own copies; a target
    // that is not in the open room's loaded window is still menu-able.
    let Some(message) = st
        .messages
        .iter()
        .find(|m| m.id == st.target)
        .or_else(|| st.flex_messages.iter().find(|m| m.id == st.target))
    else {
        return Vec::new();
    };
    let me = st.my_username();
    let uid = text(&st.me, "/_id");
    let mine = crate::editmsg::is_own(&text(&message.raw, "/u/_id"), &message.username, &uid, &me);
    let policy = crate::editmsg::Policy {
        allow_edit: st.setting_bool("Message_AllowEditing", true),
        allow_delete: st.setting_bool("Message_AllowDeleting", true),
        block_edit_minutes: st.setting_i64("Message_AllowEditing_BlockEditInMinutes", 0),
        block_delete_minutes: st.setting_i64("Message_AllowDeleting_BlockDeleteInMinutes", 0),
        can_edit: st.can("edit-message"),
        can_delete: st.can("delete-message"),
        can_force_delete: st.can("force-delete-message"),
        now_secs: chrono::Utc::now().timestamp(),
    };
    let subject = crate::editmsg::Subject {
        own: mine,
        system: message.system(),
        ts: &message.ts,
    };
    let starred = message
        .raw
        .get("starred")
        .and_then(|v| v.as_array())
        .map(|list| list.iter().any(|s| text(s, "/_id") == uid))
        .unwrap_or(false);
    let pinned = message
        .raw
        .get("pinned")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let mut items = Vec::new();
    // `receipt-detail` is registered before Reply and shares `order` 1, so it
    // leads the menu when detailed receipts are stored.
    if st.setting_bool("Message_Read_Receipt_Store_Users", false) {
        items.push(item(
            "item",
            "msg:info",
            t(lang, "Message_info"),
            "info-circled",
            false,
        ));
    }
    items.push(item(
        "item",
        "msg:reply",
        t(lang, "Reply"),
        "message",
        false,
    ));
    // Order is `MessageAction`: reply, edit, delete, permalink, copy, quote.
    if crate::editmsg::show_edit(&policy, &subject) {
        items.push(item("item", "msg:edit", t(lang, "Edit"), "edit", false));
    }
    if crate::editmsg::show_delete(&policy, &subject) {
        let mut delete = item("item", "msg:delete", t(lang, "Delete"), "trash", false);
        delete.tint = slint::Color::from_rgb_u8(0xf5, 0x45, 0x5c);
        items.push(delete);
    }
    items.push(item(
        "item",
        "msg:permalink",
        t(lang, "Permalink"),
        "permalink",
        false,
    ));
    items.push(item("item", "msg:copy", t(lang, "Copy"), "copy", false));
    items.push(item("item", "msg:quote", t(lang, "Quote"), "quote", false));
    items.push(item(
        "item",
        "msg:announce",
        "アナウンスに登録".to_string(),
        "bell",
        false,
    ));
    items.push(item(
        "item",
        "msg:remind",
        "後で思い出す　›".to_string(),
        "bell",
        false,
    ));
    let snippeted = message
        .raw
        .get("snippeted")
        .and_then(|value| value.as_bool())
        .unwrap_or(false);
    if zocket_protocol::show_snippet_action(
        st.setting_bool("Message_AllowSnippeting", false),
        st.can("snippet-message"),
        room_subscribed(st, &message.room_id),
        snippeted,
    ) {
        // The button label is the literal `Snippet`. It is not an i18n key.
        items.push(item(
            "item",
            "msg:snippet",
            t(lang, "Snippet"),
            "code",
            false,
        ));
    }
    if st.setting_bool("Message_AllowStarring", true) {
        items.push(if starred {
            item(
                "item",
                "msg:unstar",
                t(lang, "Unstar_Message"),
                "star",
                false,
            )
        } else {
            item("item", "msg:star", t(lang, "Star_Message"), "star", false)
        });
    }
    if st.setting_bool("Message_AllowPinning", true) && st.can("pin-message") {
        items.push(if pinned {
            item("item", "msg:unpin", unpin_label(lang), "pin", false)
        } else {
            item("item", "msg:pin", t(lang, "Pin_Message"), "pin", false)
        });
    }
    let author_id = text(&message.raw, "/u/_id");
    let ignored = st
        .rooms
        .iter()
        .find(|room| room.id == message.room_id)
        .or_else(|| st.room())
        .map(|room| crate::strings(room.sub.get("ignored")))
        .unwrap_or_default();
    if let Some(id) = ignore_menu_id(mine, &author_id, &ignored) {
        let (action, key) = if id == "unignore" {
            ("msg:unignore", "Unignore")
        } else {
            ("msg:ignore", "Ignore")
        };
        items.push(item("item", action, t(lang, key), "ban", false));
    }
    if show_mark_unread(mine) {
        items.push(item(
            "item",
            "msg:unread",
            t(lang, "Mark_as_unread"),
            "flag",
            false,
        ));
    }
    if zocket_protocol::show_translate_action(
        st.setting_bool("AutoTranslate_Enabled", false),
        st.can("auto-translate"),
        mine,
    ) {
        items.push(item(
            "item",
            "msg:translate",
            t(lang, "Toggle_original_translated"),
            "language",
            false,
        ));
    }
    let has_file = zocket_protocol::message_has_file(&message.raw);
    if show_save_action(
        st.setting_bool("Webdav_Integration_Enabled", false),
        room_subscribed(st, &message.room_id),
        !st.webdav_accounts.is_empty(),
        has_file,
    ) {
        items.push(item(
            "item",
            "msg:webdav",
            t(lang, "Save_To_Webdav"),
            "upload",
            false,
        ));
    }
    items
}

/// `ignore-user` / `unignore-user` in `MessageAction.js`.
///
/// Own messages show neither. `subscription.ignored` is a list of user ids.
/// The two rows share `order` 20, and only one condition is true at a time.
pub fn ignore_menu_id(own: bool, author_id: &str, ignored: &[String]) -> Option<&'static str> {
    if own {
        return None;
    }
    if ignored.iter().any(|id| id == author_id) {
        Some("unignore")
    } else {
        Some("ignore")
    }
}

/// `mark-message-as-unread` shows for someone else's message (`order` 22).
pub fn show_mark_unread(own: bool) -> bool {
    !own
}

/// After `unreadMessages` returns, `actionButton.js` closes the room and
/// `FlowRouter.go('home')` when the subscription is still loaded. An error,
/// or a missing subscription, stays in the room.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnreadNav {
    Stay,
    Home,
}

pub fn unread_navigation(call_ok: bool, subscribed: bool) -> UnreadNav {
    if call_ok && subscribed {
        UnreadNav::Home
    } else {
        UnreadNav::Stay
    }
}

/// Apply the home route to local state: the subscription fields
/// `setAsUnreadByRoomIdAndUserId` writes, then no open room.
pub fn settle_unread(st: &mut crate::State, call_ok: bool, room_id: &str, ts: &Value) -> UnreadNav {
    let subscribed = st.rooms.iter().any(|room| room.id == room_id);
    match unread_navigation(call_ok, subscribed) {
        UnreadNav::Home => {
            apply_home_after_unread(st, room_id, ts);
            UnreadNav::Home
        }
        UnreadNav::Stay => {
            st.unread_hold = None;
            UnreadNav::Stay
        }
    }
}

pub fn apply_home_after_unread(st: &mut crate::State, room_id: &str, ts: &Value) {
    if let Some(room) = st.rooms.iter_mut().find(|room| room.id == room_id) {
        zocket_protocol::apply_marked_unread(room, ts);
    }
    st.flex.clear();
    st.selected.clear();
    st.messages.clear();
    st.typing.clear();
    st.history_unseen = false;
    st.target.clear();
    st.unread_hold = None;
}

/// `client/startup/unread.js` marks the open focused room read. Hold that
/// back for the room whose `unreadMessages` call has not returned yet.
pub fn suppress_auto_read(hold: Option<&str>, room_id: &str) -> bool {
    hold == Some(room_id)
}

fn merged_prefs(st: &crate::State) -> Map<String, Value> {
    let mut merged = st.prefs.clone();
    merged.insert("zocketNotifyMode".into(), Value::String(st.hosts.notify_mode.clone()));
    merged.insert("zocketToastContent".into(), Value::Bool(st.hosts.toast_show_content));
    for (key, value) in &st.pref_edits {
        merged.insert(key.clone(), value.clone());
    }
    merged
}

pub fn preferences(ui: &App, state: &Shared) {
    let st = state.borrow();
    let download = prefs::data_download_enabled(st.settings.get("UserData_EnableDownload"));
    ui.set_pref_rows(model(prefs::rows(
        &merged_prefs(&st),
        &st.lang,
        download,
        &st.dont_ask_selected,
        &st.desktop_permission,
        &st.audio_assets,
    )));
}

pub fn profile(ui: &App, state: &Shared) {
    let st = state.borrow();
    let username = st.my_username();
    ui.set_profile(ProfileData {
        name: text(&st.me, "/name").into(),
        username: username.clone().into(),
        email: text(&st.me, "/emails/0/address").into(),
        email_verified: st
            .me
            .pointer("/emails/0/verified")
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
        avatar: avatar_for(&st, &username),
        initial_avatar: avatar::data(&username, None),
    });
    ui.set_profile_name(text(&st.me, "/name").into());
    ui.set_profile_username(username.into());
    ui.set_profile_email(text(&st.me, "/emails/0/address").into());
    ui.set_profile_dirty(false);
}

/// Meteor EJSON dates (`{"$date": millis}` or an ISO string) as RFC3339.
fn ejson_time(value: Option<&Value>) -> String {
    let Some(value) = value else {
        return String::new();
    };
    match value {
        Value::String(text) => text.clone(),
        Value::Number(number) => millis_iso(number.as_i64()),
        Value::Object(obj) => match obj.get("$date") {
            Some(Value::String(text)) => text.clone(),
            Some(Value::Number(number)) => millis_iso(number.as_i64()),
            _ => String::new(),
        },
        _ => String::new(),
    }
}

fn millis_iso(millis: Option<i64>) -> String {
    millis
        .and_then(DateTime::from_timestamp_millis)
        .map(|time| time.to_rfc3339_opts(SecondsFormat::Millis, true))
        .unwrap_or_default()
}

pub fn directory(ui: &App, state: &Shared) {
    let st = state.borrow();
    let lang = st.lang.as_str();
    let channels = st.directory.kind != "users";
    let rows: Vec<DirectoryRow> = st
        .directory
        .rows
        .iter()
        .map(|row| {
            if channels {
                let name = text(row, "/name");
                DirectoryRow {
                    key: name.clone().into(),
                    title: name.clone().into(),
                    username: SharedString::default(),
                    users: row
                        .get("usersCount")
                        .and_then(|v| v.as_i64())
                        .unwrap_or(0)
                        .to_string()
                        .into(),
                    last: i18n::time_ago(lang, &ejson_time(row.pointer("/lastMessage/ts"))).into(),
                    created: i18n::time_ago(lang, &ejson_time(row.get("ts"))).into(),
                    topic: text(row, "/topic").into(),
                    icon: "hashtag".into(),
                    avatar: avatar_for(&st, &avatar::room_key(&name)),
                    archived: row
                        .get("archived")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false),
                }
            } else {
                let username = text(row, "/username");
                let name = text(row, "/name");
                DirectoryRow {
                    key: username.clone().into(),
                    title: if name.is_empty() {
                        username.clone()
                    } else {
                        name
                    }
                    .into(),
                    username: username.clone().into(),
                    users: SharedString::default(),
                    last: SharedString::default(),
                    created: i18n::time_ago(lang, &ejson_time(row.get("createdAt"))).into(),
                    topic: SharedString::default(),
                    icon: SharedString::default(),
                    avatar: avatar_for(&st, &username),
                    archived: false,
                }
            }
        })
        .collect();
    let empty = if !st.directory.loading && rows.is_empty() && !st.directory.query.is_empty() {
        format!("{} {}", t(lang, "No_results_found_for"), st.directory.query)
    } else {
        String::new()
    };
    let more = (st.directory.rows.len() as i64) < st.directory.total;
    ui.set_directory_kind(st.directory.kind.clone().into());
    ui.set_directory_rows(model(rows));
    ui.set_directory_sort(st.directory.sort.clone().into());
    ui.set_directory_direction(st.directory.direction.clone().into());
    ui.set_directory_last(st.setting_bool("Store_Last_Message", true));
    ui.set_directory_loading(st.directory.loading);
    ui.set_directory_more(more);
    ui.set_directory_empty(empty.into());
}

pub fn create_form(ui: &App, state: &Shared) {
    let st = state.borrow();
    ui.set_create_show_tokenpass(!st.setting_str("API_Tokenpass_URL", "").is_empty());
    ui.set_create_members(model(user_chips(&st, &st.create.members)));
    ui.set_create_suggestions(model(user_chips(&st, &st.create.suggestions)));
    ui.set_create_tokens(model(
        st.create
            .tokens
            .iter()
            .map(|need| TokenChip {
                token: need.token.clone().into(),
                balance: need.balance.clone().into(),
            })
            .collect::<Vec<_>>(),
    ));
}

fn user_chips(state: &crate::State, users: &[Value]) -> Vec<UserChip> {
    users
        .iter()
        .map(|user| {
            let username = text(user, "/username");
            UserChip {
                username: username.clone().into(),
                name: text(user, "/name").into(),
                avatar: avatar_for(state, &username),
            }
        })
        .collect()
}

pub fn tokens(ui: &App, state: &Shared) {
    let st = state.borrow();
    ui.set_tokens(model(
        st.tokens
            .iter()
            .map(|token| TokenRow {
                name: text(token, "/name").into(),
                created: i18n::day(
                    &st.lang,
                    &zocket_protocol::ts_string(token.get("createdAt")),
                )
                .into(),
                last_token: text(token, "/lastTokenPart").into(),
            })
            .collect(),
    ));
}

const OPLOG_DOCS: &str = "https://rocket.chat/docs/installation/manual-installation/multiple-instances-to-improve-performance/#running-multiple-instances-per-host-to-improve-performance";

pub fn oplog_docs_url() -> &'static str {
    OPLOG_DOCS
}

/// Paints the administration nav and the open page. Search text stays in the
/// Slint fields so a Japanese preedit is not rewritten.
pub fn admin(ui: &App, state: &Shared) {
    let st = state.borrow();
    let lang = st.lang.as_str();
    let page = st.admin.page.as_str();
    let show_settings = st.can("view-privileged-setting");
    let mut pages = Vec::new();
    pages.push(nav_page(
        "info",
        "info-circled",
        t(lang, "Info"),
        page == "info",
    ));
    if st.can("run-import") {
        pages.push(nav_page(
            "import",
            "import",
            t(lang, "Import"),
            page == "import" || page.starts_with("import-"),
        ));
    }
    if st.can("view-room-administration") {
        pages.push(nav_page(
            "rooms",
            "hashtag",
            t(lang, "Rooms"),
            page == "rooms",
        ));
    }
    if st.can("view-user-administration") {
        pages.push(nav_page("users", "team", t(lang, "Users"), page == "users"));
    }
    if st.can("manage-integrations") || st.can("manage-own-integrations") {
        pages.push(nav_page(
            "integrations",
            "code",
            t(lang, "Integrations"),
            page == "integrations" || page.starts_with("integration"),
        ));
    }
    if st.can("manage-cloud") {
        pages.push(nav_page(
            "cloud",
            "cloud-plus",
            t(lang, "Cloud"),
            page == "cloud" || page.starts_with("cloud-"),
        ));
    }
    if st.can("manage-sounds") {
        pages.push(nav_page(
            "sounds",
            "volume",
            t(lang, "Custom_Sounds"),
            page == "sounds",
        ));
    }
    if st.can("manage-emoji") {
        pages.push(nav_page(
            "emoji",
            "emoji",
            t(lang, "Custom_Emoji"),
            page == "emoji",
        ));
    }
    if st.can("manage-oauth-apps") {
        pages.push(nav_page(
            "oauth-apps",
            "discover",
            t(lang, "OAuth Apps"),
            page == "oauth-apps" || page == "oauth-app",
        ));
    }
    if st.can("access-mailer") {
        pages.push(nav_page(
            "mailer",
            "mail",
            t(lang, "Mailer"),
            page == "mailer",
        ));
    }
    if st.can("view-logs") {
        pages.push(nav_page(
            "logs",
            "post",
            t(lang, "View_Logs"),
            page == "logs",
        ));
    }
    if st.can("access-permissions") {
        pages.push(nav_page(
            "permissions",
            "lock",
            t(lang, "Permissions"),
            page == "permissions" || page == "role",
        ));
    }
    if st.can("manage-apps") {
        pages.push(nav_page(
            "apps",
            "cube",
            t(lang, "Apps"),
            page == "apps" || page == "app" || page == "app-install" || page == "app-logs",
        ));
    }
    let groups = if show_settings && st.admin.settings_ready {
        setting_groups(&st.admin.settings, &st.admin.settings_filter, |key| {
            t(lang, key)
        })
        .into_iter()
        .map(|group| AdminNavItem {
            id: group.id.clone().into(),
            kind: "group".into(),
            icon: SharedString::default(),
            label: t(lang, &group.label_key).into(),
            selected: page == "group" && st.admin.group == group.id,
        })
        .collect()
    } else {
        Vec::new()
    };
    ui.set_admin_nav(model(pages));
    ui.set_admin_groups(model(groups));
    ui.set_admin_show_settings(show_settings);
    ui.set_admin_page(page.into());
    ui.set_admin_room_channels(st.admin.room_types.iter().any(|kind| kind == "c"));
    ui.set_admin_room_direct(st.admin.room_types.iter().any(|kind| kind == "d"));
    ui.set_admin_room_groups(st.admin.room_types.iter().any(|kind| kind == "p"));

    let unauthorized = match page {
        "rooms" => !st.can("view-room-administration"),
        "users" => !st.can("view-user-administration"),
        "emoji" => !st.can("manage-emoji"),
        "sounds" => !st.can("manage-sounds"),
        "group" => !show_settings,
        "permissions" | "role" => !st.can("access-permissions"),
        "integrations"
        | "integration"
        | "integration-new"
        | "integration-history"
        | "integration-zapier" => {
            !st.can("manage-integrations") && !st.can("manage-own-integrations")
        }
        "mailer" => !st.can("access-mailer"),
        "logs" => !st.can("view-logs"),
        "oauth-apps" | "oauth-app" => !st.can("manage-oauth-apps"),
        "cloud" | "cloud-register" | "cloud-connect" | "cloud-linked" | "cloud-login" => {
            !st.can("manage-cloud")
        }
        "import" | "import-history" | "import-prepare" | "import-progress" => !st.is_admin(),
        "apps" | "app" | "app-install" | "app-logs" => !st.can("manage-apps"),
        _ => false,
    };
    ui.set_admin_unauthorized(unauthorized);
    let denied = match page {
        "oauth-apps" | "oauth-app" => "Not_authorized",
        "cloud" | "cloud-register" | "cloud-connect" | "cloud-linked" | "cloud-login" => {
            "Not_found_or_not_allowed"
        }
        _ => "You_are_not_authorized_to_view_this_page",
    };
    ui.set_admin_unauthorized_text(t(lang, denied).into());

    let (title, description) = match page {
        "rooms" => (t(lang, "Rooms"), String::new()),
        "users" => (t(lang, "Users"), String::new()),
        "emoji" => (t(lang, "Custom_Emoji"), String::new()),
        "sounds" => (t(lang, "Custom_Sounds"), String::new()),
        "group" => group_heading(lang, &st),
        "permissions" => (t(lang, "Permissions"), String::new()),
        "role" => (t(lang, "Role_Editing"), String::new()),
        "integrations" => (t(lang, "Integrations"), String::new()),
        "integration-new" => (t(lang, "Integration_New"), String::new()),
        "integration" => (
            t(
                lang,
                if st.admin.integration_incoming {
                    "Integration_Incoming_WebHook"
                } else {
                    "Integration_Outgoing_WebHook"
                },
            ),
            String::new(),
        ),
        "integration-history" => (
            t(lang, "Integration_Outgoing_WebHook_History"),
            String::new(),
        ),
        "integration-zapier" => (
            t(lang, "Zapier"),
            zocket_protocol::ZAPIER_EMBED_SCRIPT.to_string(),
        ),
        "mailer" => (t(lang, "Mailer"), String::new()),
        "logs" => (t(lang, "View_Logs"), String::new()),
        "oauth-apps" => (t(lang, "OAuth Apps"), String::new()),
        "oauth-app" => (
            t(
                lang,
                if st.admin.oauth_app_id.is_empty() {
                    "New_Application"
                } else {
                    "OAuth Apps"
                },
            ),
            String::new(),
        ),
        "cloud" | "cloud-register" | "cloud-connect" | "cloud-linked" | "cloud-login" => {
            (t(lang, "Cloud_connect"), String::new())
        }
        "import" => (t(lang, "Import"), String::new()),
        "import-history" => (t(lang, "Recent_Import_History"), String::new()),
        "import-prepare" => (
            zocket_protocol::importer(&st.admin.import_key)
                .map(|item| item.name.to_string())
                .unwrap_or_else(|| t(lang, "Import")),
            String::new(),
        ),
        "import-progress" => (t(lang, "Import"), String::new()),
        "apps" => (
            t(
                lang,
                if st.admin.apps_enabled == Some(false) {
                    "Apps_WhatIsIt"
                } else {
                    "Apps"
                },
            ),
            String::new(),
        ),
        "app-install" => (t(lang, "App_Installation"), String::new()),
        "app" => (t(lang, "App_Details"), String::new()),
        "app-logs" => (t(lang, "View_Logs"), String::new()),
        _ => (t(lang, "Info"), String::new()),
    };
    ui.set_admin_title(title.into());
    ui.set_admin_description(description.into());

    let can_stats = st.can("view-statistics");
    let stats = if st.admin.stats_ready {
        st.admin.stats.clone()
    } else {
        Value::Null
    };
    let server_info = if st.admin.info_ready {
        st.admin.server_info.clone()
    } else {
        Value::Null
    };
    let info = info_model(
        &stats,
        &server_info,
        &st.admin.instances,
        can_stats && st.admin.stats_ready,
    );
    ui.set_admin_warning(page == "info" && info.oplog_warning);
    ui.set_admin_warning_text(warning_text(lang).into());
    ui.set_admin_warning_link(t(lang, "Click_here_for_more_info").into());
    ui.set_admin_can_refresh(page == "info" && can_stats && st.admin.stats_ready);
    ui.set_admin_lines(model(
        if page == "info" && (st.admin.info_ready || st.admin.stats_ready) {
            info_lines(lang, &info.lines)
        } else {
            Vec::new()
        },
    ));

    let (users, users_more) = admin_users(
        &st.admin.users,
        &st.admin.user_filter,
        st.admin.user_limit as usize,
    );
    ui.set_admin_users(model(if page == "users" {
        users.iter().map(|user| user_row(&st, lang, user)).collect()
    } else {
        Vec::new()
    }));
    let (rooms, rooms_more) = admin_rooms(
        &st.admin.rooms,
        &st.admin.room_filter,
        &st.admin.room_types,
        st.admin.room_limit as usize,
    );
    ui.set_admin_rooms(model(if page == "rooms" {
        rooms.iter().map(|room| room_row(&st, lang, room)).collect()
    } else {
        Vec::new()
    }));
    let setting_models = if page == "group" {
        setting_rows(lang, &st)
    } else {
        Vec::new()
    };
    let settings_stamp = settings_stamp(&setting_models);
    let composing = ui.global::<crate::InputFocus>().get_composing();
    if !composing && SETTINGS_STAMP.with(|slot| *slot.borrow() != settings_stamp) {
        ui.set_admin_settings(model(setting_models));
        SETTINGS_STAMP.with(|slot| *slot.borrow_mut() = settings_stamp);
    }
    ui.set_admin_settings_dirty(zocket_protocol::settings_dirty(
        &st.admin.settings,
        &st.admin.group,
        &st.admin.setting_drafts,
    ));
    ui.set_admin_group_id(st.admin.group.clone().into());
    paint_admin_permissions(ui, &st, lang);
    paint_admin_integrations(ui, &st, lang);
    paint_admin_history(ui, &st, lang);
    paint_admin_logs(ui, &st);
    paint_admin_role(ui, &st, lang);
    let (emojis, emojis_more) = admin_emoji_list(
        &st.admin.emojis,
        &st.admin.emoji_filter,
        st.admin.emoji_limit as usize,
    );
    let emoji_selected = st.admin.selected_id.clone();
    ui.set_admin_emojis(model(if page == "emoji" {
        emojis
            .iter()
            .map(|emoji| emoji_row(ui, emoji, &emoji_selected))
            .collect()
    } else {
        Vec::new()
    }));
    let (sounds, sounds_more) = admin_sound_list(
        &st.admin.sounds,
        &st.admin.sound_filter,
        st.admin.sound_limit as usize,
    );
    let sound_selected = st.admin.selected_id.clone();
    ui.set_admin_sounds(model(if page == "sounds" {
        sounds
            .iter()
            .map(|sound| sound_row(sound, &sound_selected))
            .collect()
    } else {
        Vec::new()
    }));

    let (count, more, loading) = match page {
        "users" => (
            shown(lang, users.len()),
            users_more && st.admin.users_ready,
            !st.admin.users_ready,
        ),
        "rooms" => (
            shown(lang, rooms.len()),
            rooms_more && st.admin.rooms_ready,
            !st.admin.rooms_ready,
        ),
        "emoji" => (
            shown(lang, emojis.len()),
            emojis_more && st.admin.emojis_ready,
            !st.admin.emojis_ready,
        ),
        "sounds" => (
            shown(lang, sounds.len()),
            sounds_more && st.admin.sounds_ready,
            !st.admin.sounds_ready,
        ),
        "info" => (
            String::new(),
            false,
            st.admin.refreshing || (can_stats && !st.admin.stats_ready && !st.admin.stats_failed),
        ),
        "group" => (
            String::new(),
            false,
            show_settings && !st.admin.settings_ready,
        ),
        "permissions" => (
            String::new(),
            false,
            !st.admin.permissions_ready || !st.admin.roles_ready,
        ),
        "integrations" | "integration" | "integration-new" | "integration-history" => (
            String::new(),
            false,
            !st.admin.integrations_ready && page == "integrations",
        ),
        "logs" => (String::new(), false, !st.admin.logs_ready),
        "oauth-apps" => (String::new(), false, !st.admin.oauth_apps_ready),
        "cloud" | "cloud-register" | "cloud-connect" | "cloud-linked" | "cloud-login" => {
            (String::new(), false, !st.admin.cloud_ready)
        }
        "role" => {
            let room_scope = st.admin.role_docs.iter().any(|doc| {
                text(doc, "/_id") == st.admin.selected_id && text(doc, "/scope") == "Subscriptions"
            });
            (
                String::new(),
                false,
                st.admin.role_editing && !room_scope && !st.admin.role_users_ready,
            )
        }
        _ => (String::new(), false, false),
    };
    ui.set_admin_count(if loading { String::new() } else { count }.into());
    ui.set_admin_more(more && !unauthorized);
    ui.set_admin_loading(loading && !unauthorized);
    ui.set_admin_can_add(st.can("create-user"));
    ui.set_admin_can_invite(st.can("bulk-register-user"));
    ui.set_admin_can_emoji(st.can("manage-emoji"));
    ui.set_admin_can_sound(st.can("manage-sounds"));
    if st.admin.panel.starts_with("emoji-") {
        paint_admin_emoji(ui, &st);
    } else if st.admin.panel.starts_with("sound-") {
        paint_admin_sound(ui, &st);
    } else {
        paint_admin_user(ui, &st);
    }
    paint_admin_room(ui, &st);
    crate::admin_extra::paint(ui, &st);
}

fn sound_row(sound: &zocket_protocol::AdminSound, selected: &str) -> AdminSoundRow {
    AdminSoundRow {
        id: sound.id.clone().into(),
        name: sound.name.clone().into(),
        selected: sound.id == selected,
    }
}

fn emoji_row(ui: &App, emoji: &zocket_protocol::AdminEmoji, selected: &str) -> AdminEmojiRow {
    AdminEmojiRow {
        id: emoji.id.clone().into(),
        name: emoji.name.clone().into(),
        aliases: emoji.aliases.clone().into(),
        selected: emoji.id == selected,
        image: emoji::custom_image_at(&emoji.name, 28, ui_scale(ui)),
    }
}

/// Paints the custom-emoji flex tab. The name and alias inputs are not written
/// here: those fields keep an open Japanese preedit.
fn paint_admin_emoji(ui: &App, st: &crate::State) {
    let lang = st.lang.as_str();
    let panel = st.admin.panel.as_str();
    ui.set_admin_panel(panel.into());
    ui.set_admin_busy(st.admin.busy);
    let (title_key, icon) = if panel == "emoji-add" {
        ("Custom_Emoji_Add", "plus")
    } else {
        ("Custom_Emoji_Info", "customize")
    };
    ui.set_admin_panel_title(t(lang, title_key).into());
    ui.set_admin_panel_icon(icon.into());
    ui.set_admin_emoji_allowed(st.can("manage-emoji"));
    let name = text(&st.admin.selected, "/name");
    let aliases =
        zocket_protocol::admin_emoji_list(std::slice::from_ref(&st.admin.selected), "", 1)
            .0
            .into_iter()
            .next()
            .map(|row| row.aliases)
            .unwrap_or_default();
    ui.set_admin_emoji_shown_name(name.clone().into());
    ui.set_admin_emoji_shown_aliases(aliases.into());
    let heading = if panel == "emoji-add" {
        t(lang, "Custom_Emoji_Add")
    } else {
        name.clone()
    };
    ui.set_admin_emoji_heading(heading.into());
    ui.set_admin_emoji_has_preview(panel == "emoji-info" && !name.is_empty());
    ui.set_admin_emoji_preview(if name.is_empty() {
        slint::Image::default()
    } else {
        emoji::custom_image_at(&name, 120, ui_scale(ui))
    });
    let file = st
        .admin
        .emoji_file
        .as_ref()
        .map(|file| file.name.clone())
        .unwrap_or_default();
    ui.set_admin_emoji_file(file.into());
}

/// Paints the custom-sound flex tab. The name input is not written here:
/// that field keeps an open Japanese preedit.
fn paint_admin_sound(ui: &App, st: &crate::State) {
    let lang = st.lang.as_str();
    let panel = st.admin.panel.as_str();
    ui.set_admin_panel(panel.into());
    ui.set_admin_busy(st.admin.busy);
    let (title_key, icon) = if panel == "sound-add" {
        ("Custom_Sound_Add", "plus")
    } else {
        ("Custom_Sound_Info", "customize")
    };
    ui.set_admin_panel_title(t(lang, title_key).into());
    ui.set_admin_panel_icon(icon.into());
    ui.set_admin_sound_allowed(st.can("manage-sounds"));
    let name = text(&st.admin.selected, "/name");
    ui.set_admin_sound_shown_name(name.clone().into());
    let heading = if panel == "sound-add" {
        t(lang, "Custom_Sound_Add")
    } else {
        name
    };
    ui.set_admin_sound_heading(heading.into());
    let file = st
        .admin
        .sound_file
        .as_ref()
        .map(|file| file.name.clone())
        .unwrap_or_default();
    ui.set_admin_sound_file(file.into());
}

fn nav_page(id: &str, icon: &str, label: String, selected: bool) -> AdminNavItem {
    AdminNavItem {
        id: id.into(),
        kind: "page".into(),
        icon: icon.into(),
        label: label.into(),
        selected,
    }
}

fn shown(lang: &str, count: usize) -> String {
    i18n::plain(&tf(
        lang,
        "Showing_results",
        &[("count", &count.to_string())],
    ))
}

fn warning_text(lang: &str) -> String {
    let key = "Error_RocketChat_requires_oplog_tailing_when_running_in_multiple_instances";
    let value = t(lang, key);
    if value != key {
        return i18n::plain(&value);
    }
    if lang == "ja" {
        "複数のインスタンスで動かすには oplog tailing が必要です。".into()
    } else {
        "This server requires oplog tailing when it runs as more than one instance.".into()
    }
}

fn info_lines(lang: &str, lines: &[InfoLine]) -> Vec<AdminLine> {
    let mut out = Vec::new();
    let mut section = "";
    for line in lines {
        if line.section != section {
            section = line.section;
            out.push(AdminLine {
                kind: "head".into(),
                label: t(lang, line.section).into(),
                value: SharedString::default(),
            });
        }
        let label = line
            .label
            .iter()
            .map(|key| t(lang, key))
            .collect::<Vec<_>>()
            .join(" > ");
        let value = if line.duration {
            duration_text(lang, &line.value)
        } else if line.date {
            let formatted = i18n::date_time(lang, &line.value);
            if formatted.is_empty() {
                line.value.clone()
            } else {
                formatted
            }
        } else if line.value_key {
            t(lang, &line.value)
        } else {
            line.value.clone()
        };
        out.push(AdminLine {
            kind: "row".into(),
            label: label.into(),
            value: value.into(),
        });
    }
    out
}

fn duration_text(lang: &str, raw: &str) -> String {
    let Ok(seconds) = raw.parse::<f64>() else {
        return String::new();
    };
    zocket_protocol::duration_parts(seconds)
        .into_iter()
        .map(|(count, key)| format!("{count} {}", t(lang, key)))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Paints the users flex tab. Name, email and the invite box are not written
/// here: those `in-out` fields keep an open Japanese preedit.
fn paint_admin_user(ui: &App, st: &crate::State) {
    let lang = st.lang.as_str();
    let panel = st.admin.panel.as_str();
    ui.set_admin_panel(panel.into());
    ui.set_admin_busy(st.admin.busy);
    let (title_key, icon) = match panel {
        "invite" => ("Invite_Users", "send"),
        "add" => ("Add_User", "plus"),
        "edit" => ("Edit", "edit"),
        _ => ("User_Info", "user"),
    };
    ui.set_admin_panel_title(t(lang, title_key).into());
    ui.set_admin_panel_icon(icon.into());
    ui.set_admin_form_allowed(if panel == "add" {
        st.can("create-user")
    } else {
        st.can("edit-other-user-info")
    });
    ui.set_admin_can_password(st.can("edit-other-user-password"));
    ui.set_admin_invite_help(t(lang, "Send_invitation_email_info").into());
    ui.set_admin_invited_lead(t(lang, "Send_invitation_email_success").into());
    ui.set_admin_invited(model(
        st.admin
            .invited
            .iter()
            .map(|email| SharedString::from(email.as_str()))
            .collect::<Vec<_>>(),
    ));
    ui.set_admin_roles(model(
        st.admin
            .form_roles
            .iter()
            .map(|role| SharedString::from(role.as_str()))
            .collect::<Vec<_>>(),
    ));
    ui.set_admin_role_choices(model(
        user_role_options(&st.admin.role_docs, &st.admin.form_roles)
            .into_iter()
            .map(|choice| AdminRoleOpt {
                id: choice.id.into(),
                label: choice.label.into(),
            })
            .collect::<Vec<_>>(),
    ));

    let user = &st.admin.selected;
    let username = text(user, "/username");
    let raw_name = text(user, "/name");
    let status = if let Some(live) = st.presence.get(&username).filter(|_| !username.is_empty()) {
        live.clone()
    } else {
        let raw = text(user, "/status");
        if raw.is_empty() {
            "offline".into()
        } else {
            raw
        }
    };
    let full = st.can("view-full-other-user-info");
    let address = text(user, "/emails/0/address");
    let verified = user
        .pointer("/emails/0/verified")
        .and_then(|value| value.as_bool())
        .unwrap_or(false);
    let email = if !full || address.is_empty() {
        String::new()
    } else if verified {
        format!("{address} ✓")
    } else {
        address
    };
    let phone = if full {
        text(user, "/phone/0/phoneNumber")
    } else {
        String::new()
    };
    let created_raw = zocket_protocol::ts_string(user.get("createdAt"));
    let created = if full && !created_raw.is_empty() {
        i18n::date_time(lang, &created_raw)
    } else {
        String::new()
    };
    let login_raw = zocket_protocol::ts_string(user.get("lastLogin"));
    let login = if !created.is_empty() && !login_raw.is_empty() {
        i18n::date_time(lang, &login_raw)
    } else {
        String::new()
    };
    let reason = if full
        && st.setting_bool("Accounts_ManuallyApproveNewUsers", false)
        && user.get("active").and_then(|value| value.as_bool()) == Some(false)
    {
        text(user, "/reason")
    } else {
        String::new()
    };
    let zone = match user.get("utcOffset") {
        Some(value) if !value.is_null() => {
            let hours = value
                .as_f64()
                .or_else(|| value.as_i64().map(|number| number as f64));
            timezone_line(hours, lang)
        }
        _ => String::new(),
    };
    let role_ids = user
        .get("roles")
        .and_then(|value| value.as_array())
        .map(|roles| {
            roles
                .iter()
                .filter_map(|role| role.as_str().map(str::to_string))
                .filter(|role| !role.is_empty())
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let info_roles = role_ids
        .iter()
        .filter_map(|id| admin_role_description(st, id))
        .map(SharedString::from)
        .collect::<Vec<_>>();
    ui.set_admin_info_name(
        if raw_name.is_empty() {
            t(lang, "Unnamed")
        } else {
            raw_name
        }
        .into(),
    );
    ui.set_admin_info_username(username.clone().into());
    ui.set_admin_info_status(status.clone().into());
    ui.set_admin_info_status_label(status_label(lang, &status).into());
    ui.set_admin_info_email(email.into());
    ui.set_admin_info_phone(phone.into());
    ui.set_admin_info_created(created.into());
    ui.set_admin_info_login(login.into());
    ui.set_admin_info_zone(zone.into());
    ui.set_admin_info_reason(reason.into());
    ui.set_admin_info_roles(model(info_roles));
    ui.set_admin_info_avatar(avatar_for(st, &username));

    let active = user
        .get("active")
        .and_then(|value| value.as_bool())
        .unwrap_or(false);
    let is_admin = role_ids.iter().any(|role| role == "admin");
    let actions = if panel == "info" {
        admin_user_actions(
            active,
            is_admin,
            AdminActionPerms {
                edit: st.can("edit-other-user-info"),
                delete: st.can("delete-user"),
                assign_admin: st.can("assign-admin-role"),
                set_active: st.can("edit-other-user-active-status"),
            },
        )
    } else {
        Vec::new()
    };
    ui.set_admin_actions(model(
        actions
            .into_iter()
            .map(|action| AdminAct {
                id: action.id.into(),
                icon: action.icon.into(),
                label: t(lang, action.label_key).into(),
                alert: action.alert,
            })
            .collect::<Vec<_>>(),
    ));
}

fn admin_role_description(st: &crate::State, id: &str) -> Option<String> {
    if let Some(doc) = st
        .admin
        .role_docs
        .iter()
        .find(|doc| text(doc, "/_id") == id)
    {
        let description = text(doc, "/description");
        return (!description.is_empty()).then_some(description);
    }
    role_label(id).map(str::to_string)
}

fn user_row(state: &crate::State, lang: &str, user: &zocket_protocol::AdminUser) -> AdminUserRow {
    let status = if user.status.is_empty() {
        "offline"
    } else {
        user.status.as_str()
    };
    AdminUserRow {
        id: user.id.clone().into(),
        selected: state.admin.panel != "add"
            && state.admin.panel != "invite"
            && state.admin.selected_id == user.id,
        name: if user.name.is_empty() {
            user.username.clone()
        } else {
            user.name.clone()
        }
        .into(),
        username: user.username.clone().into(),
        email: user.email.clone().into(),
        roles: user.roles.clone().into(),
        status: status.into(),
        status_label: status_label(lang, status).into(),
        active: user.active,
        avatar: avatar_for(state, &user.username),
    }
}

fn status_label(lang: &str, status: &str) -> String {
    let key = match status {
        "online" | "away" | "busy" => status,
        "offline" => "Offline",
        other => other,
    };
    t(lang, key)
}

fn room_row(state: &crate::State, lang: &str, room: &zocket_protocol::AdminRoom) -> AdminRoomRow {
    AdminRoomRow {
        id: room.id.clone().into(),
        selected: state.admin.panel == "room" && state.admin.selected_id == room.id,
        name: room.name.clone().into(),
        kind: t(lang, &room.type_key).into(),
        users: room.users.to_string().into(),
        messages: room.messages.to_string().into(),
        default: t(lang, if room.default { "True" } else { "False" }).into(),
    }
}

/// Paints the admin room info tab. The name and topic drafts stay in Slint.
fn paint_admin_room(ui: &App, st: &crate::State) {
    let lang = st.lang.as_str();
    if st.admin.panel != "room" {
        clear_admin_room(ui);
        return;
    }
    let Some(facts) = admin_room_facts(&st.admin.selected) else {
        clear_admin_room(ui);
        return;
    };
    let lines = admin_room_lines(
        &facts,
        &st.admin.room_owner,
        st.can("edit-room"),
        st.can("view-room-administration"),
    );
    let editing = st.admin.room_field.as_str();
    let editing = if lines.iter().any(|line| line.id == editing && line.editable) {
        editing
    } else {
        ""
    };
    let line = |id: &str| lines.iter().find(|line| line.id == id);
    let text_of = |id: &str| match line(id) {
        Some(row) if row.value_key => t(lang, &row.value),
        Some(row) => row.value.clone(),
        None => String::new(),
    };
    let editable = |id: &str| line(id).is_some_and(|row| row.editable);
    ui.set_admin_room_show_name(line("roomName").is_some());
    ui.set_admin_room_name(text_of("roomName").into());
    ui.set_admin_room_name_edit(editable("roomName"));
    ui.set_admin_room_show_owner(line("owner").is_some());
    ui.set_admin_room_owner(text_of("owner").into());
    ui.set_admin_room_topic(text_of("roomTopic").into());
    ui.set_admin_room_topic_edit(editable("roomTopic"));
    ui.set_admin_room_show_type(line("roomType").is_some());
    ui.set_admin_room_type_label(text_of("roomType").into());
    ui.set_admin_room_type_edit(editable("roomType"));
    ui.set_admin_room_show_archive(line("archivationState").is_some());
    ui.set_admin_room_archive(text_of("archivationState").into());
    ui.set_admin_room_archive_edit(editable("archivationState"));
    ui.set_admin_room_show_readonly(line("readOnly").is_some());
    ui.set_admin_room_readonly(text_of("readOnly").into());
    ui.set_admin_room_readonly_edit(editable("readOnly"));
    ui.set_admin_room_show_default(line("default").is_some());
    ui.set_admin_room_default_label(text_of("default").into());
    ui.set_admin_room_default_edit(editable("default"));
    ui.set_admin_room_editing(editing.into());
    ui.set_admin_room_choice(st.admin.room_choice.clone().into());
    ui.set_admin_room_can_delete(
        admin_room_delete_permission(&facts.kind).is_some_and(|id| st.can(&id)),
    );
    ui.set_admin_panel_title(t(lang, "Room_Info").into());
    ui.set_admin_panel_icon("info-circled".into());
}

fn clear_admin_room(ui: &App) {
    ui.set_admin_room_show_name(false);
    ui.set_admin_room_name(SharedString::default());
    ui.set_admin_room_name_edit(false);
    ui.set_admin_room_show_owner(false);
    ui.set_admin_room_owner(SharedString::default());
    ui.set_admin_room_topic(SharedString::default());
    ui.set_admin_room_topic_edit(false);
    ui.set_admin_room_show_type(false);
    ui.set_admin_room_type_label(SharedString::default());
    ui.set_admin_room_type_edit(false);
    ui.set_admin_room_show_archive(false);
    ui.set_admin_room_archive(SharedString::default());
    ui.set_admin_room_archive_edit(false);
    ui.set_admin_room_show_readonly(false);
    ui.set_admin_room_readonly(SharedString::default());
    ui.set_admin_room_readonly_edit(false);
    ui.set_admin_room_show_default(false);
    ui.set_admin_room_default_label(SharedString::default());
    ui.set_admin_room_default_edit(false);
    ui.set_admin_room_editing(SharedString::default());
    ui.set_admin_room_choice(SharedString::default());
    ui.set_admin_room_can_delete(false);
}

fn group_heading(lang: &str, state: &crate::State) -> (String, String) {
    let doc = state
        .admin
        .settings
        .iter()
        .find(|doc| text(doc, "/_id") == state.admin.group && text(doc, "/type") == "group");
    let label_key = doc
        .map(|doc| {
            let label = text(doc, "/i18nLabel");
            if label.is_empty() {
                text(doc, "/_id")
            } else {
                label
            }
        })
        .unwrap_or_else(|| state.admin.group.clone());
    let description = doc
        .map(|doc| text(doc, "/i18nDescription"))
        .filter(|key| !key.is_empty())
        .map(|key| {
            let value = t(lang, &key);
            if value == key {
                String::new()
            } else {
                i18n::plain(&value)
            }
        })
        .unwrap_or_default();
    (t(lang, &label_key), description)
}

fn settings_stamp(rows: &[AdminSettingRow]) -> String {
    let mut stamp = String::new();
    for row in rows {
        stamp.push_str(&row.id);
        stamp.push('\u{1}');
        stamp.push_str(&row.value);
        stamp.push('\u{1}');
        stamp.push_str(&row.kind);
        stamp.push(if row.disabled { '1' } else { '0' });
        stamp.push(if row.section_open { '1' } else { '0' });
        stamp.push(if row.changed { '1' } else { '0' });
        stamp.push(if row.hold { '1' } else { '0' });
    }
    stamp
}

fn setting_rows(lang: &str, state: &crate::State) -> Vec<AdminSettingRow> {
    let editors = zocket_protocol::setting_editors(
        &state.admin.settings,
        &state.admin.group,
        &state.server,
        &state.admin.setting_drafts,
    );
    let changed: HashSet<String> = zocket_protocol::changed_settings(
        &state.admin.settings,
        &state.admin.group,
        &state.admin.setting_drafts,
    )
    .into_iter()
    .map(|change| change.id)
    .collect();
    let sections: Vec<String> = editors
        .iter()
        .map(|editor| editor.section.clone())
        .collect();
    let mut seen = String::new();
    let assets = state.admin.group == "Assets";
    editors
        .into_iter()
        .enumerate()
        .map(|(index, editor)| {
            let section_start = editor.section != seen;
            if section_start {
                seen.clone_from(&editor.section);
            }
            let section_end = !assets
                && sections
                    .get(index + 1)
                    .map(|next| next != &editor.section)
                    .unwrap_or(true);
            let heading = if section_start && !editor.section.is_empty() {
                if editor.section_literal {
                    editor.section.clone()
                } else {
                    t(lang, &editor.section)
                }
            } else {
                String::new()
            };
            let open =
                editor.section.is_empty() || state.admin.open_sections.contains(&editor.section);
            let value = if !editor.default_key.is_empty() {
                let translated = t(lang, &editor.default_key);
                if translated == editor.default_key {
                    editor.field.clone()
                } else {
                    translated
                }
            } else if editor.kind == "readonly" && editor.field == "File_uploaded" {
                t(lang, "File_uploaded")
            } else {
                editor.field.clone()
            };
            let (swatch, has_swatch) = hex_color(&editor.swatch);
            let current = editor
                .options
                .iter()
                .find(|(key, _)| key == &editor.field)
                .map(|(_, label)| t(lang, label))
                .unwrap_or_else(|| editor.field.clone());
            let hold = editor.kind == "action"
                && zocket_protocol::section_has_changes(
                    &state.admin.settings,
                    &state.admin.group,
                    &editor.section,
                    &state.admin.setting_drafts,
                );
            AdminSettingRow {
                id: editor.id.clone().into(),
                kind: editor.kind.into(),
                heading: heading.into(),
                label: t(lang, &editor.label_key).into(),
                value: value.into(),
                placeholder: editor.placeholder.into(),
                description: setting_copy(lang, &editor.description_key),
                alert: setting_copy(lang, &editor.alert_key),
                swatch,
                has_swatch,
                disabled: editor.disabled,
                read_only: editor.read_only,
                multiline: editor.multiline,
                secret: editor.secret,
                choices: model(
                    editor
                        .options
                        .iter()
                        .map(|(key, label)| AdminChoice {
                            key: key.clone().into(),
                            label: t(lang, label).into(),
                        })
                        .collect(),
                ),
                editor: editor.editor.clone().into(),
                editors: model(
                    editor
                        .editors
                        .iter()
                        .map(|name| AdminChoice {
                            key: name.clone().into(),
                            label: name.clone().into(),
                        })
                        .collect(),
                ),
                show_reset: editor.show_reset,
                section: editor.section.clone().into(),
                section_start: section_start && !editor.section.is_empty(),
                section_open: open,
                section_end,
                changed: changed.contains(&editor.id),
                action_label: if editor.action_key.is_empty() {
                    SharedString::default()
                } else {
                    t(lang, &editor.action_key).into()
                },
                hold,
                current: current.into(),
            }
        })
        .collect()
}

fn setting_copy(lang: &str, key: &str) -> SharedString {
    if key.is_empty() {
        return SharedString::default();
    }
    let value = t(lang, key);
    if value == key {
        SharedString::default()
    } else {
        i18n::plain(&value).into()
    }
}

fn paint_admin_permissions(ui: &App, st: &crate::State, lang: &str) {
    if st.admin.page != "permissions" && st.admin.page != "role" {
        ui.set_admin_perm_roles(model(Vec::new()));
        ui.set_admin_perm_rows(model(Vec::new()));
        return;
    }
    let (roles, rows) =
        zocket_protocol::permission_matrix(&st.admin.permissions, &st.admin.role_docs);
    ui.set_admin_perm_roles(model(
        roles
            .into_iter()
            .map(|role| AdminPermRole {
                id: role.id.into(),
                description: role.description.into(),
            })
            .collect(),
    ));
    ui.set_admin_perm_rows(model(
        rows.into_iter()
            .map(|row| AdminPermRow {
                name: t(lang, &row.id).into(),
                detail: format!("[{}]", row.id).into(),
                cells: model(
                    row.cells
                        .into_iter()
                        .map(|cell| AdminPermCell {
                            role: cell.role.into(),
                            granted: cell.granted,
                        })
                        .collect(),
                ),
                id: row.id.into(),
            })
            .collect(),
    ));
}

fn paint_admin_integrations(ui: &App, st: &crate::State, lang: &str) {
    let page = st.admin.page.as_str();
    if page == "oauth-apps" {
        let rows = zocket_protocol::oauth_app_rows(&st.admin.oauth_apps);
        ui.set_admin_integrations(model(
            rows.into_iter()
                .map(|row| {
                    let detail = i18n::plain(&tf(
                        lang,
                        "Created_at_s_by_s",
                        &[
                            ("0", &i18n::date_lt(lang, &row.created_at)),
                            ("1", &row.created_by),
                        ],
                    ));
                    AdminIntegrationRow {
                        id: row.id.into(),
                        title: row.name.into(),
                        detail: detail.into(),
                        meta: SharedString::default(),
                    }
                })
                .collect(),
        ));
        ui.set_admin_int_events(model(Vec::new()));
        return;
    }
    if page == "integration-zapier" || (page != "integrations" && !page.starts_with("integration"))
    {
        ui.set_admin_integrations(model(Vec::new()));
        ui.set_admin_int_events(model(Vec::new()));
        return;
    }
    let rows = zocket_protocol::integration_summaries(&st.admin.integrations);
    ui.set_admin_integrations(model(
        rows.into_iter()
            .map(|row| {
                let title = if row.incoming {
                    if row.name.is_empty() {
                        t(lang, "Incoming_WebHook")
                    } else {
                        format!("{} - {}", t(lang, "Incoming_WebHook"), row.name)
                    }
                } else if row.name.is_empty() {
                    t(lang, "Outgoing_WebHook")
                } else {
                    format!("{} - {}", t(lang, "Outgoing_WebHook"), row.name)
                };
                let detail = if row.incoming {
                    i18n::plain(&tf(
                        lang,
                        "Post_to_s_as_s",
                        &[("0", &row.channel), ("1", &row.username)],
                    ))
                } else {
                    let event = if row.event_label_key.is_empty() {
                        row.event.clone()
                    } else {
                        t(lang, &row.event_label_key)
                    };
                    i18n::plain(&tf(
                        lang,
                        "Created_at_s_by_s_triggered_by_s",
                        &[
                            ("0", &i18n::date_time(lang, &row.created_at)),
                            ("1", &row.created_by),
                            ("2", &event),
                        ],
                    ))
                };
                let meta = if row.incoming {
                    i18n::plain(&tf(
                        lang,
                        "Created_at_s_by_s",
                        &[
                            ("0", &i18n::date_time(lang, &row.created_at)),
                            ("1", &row.created_by),
                        ],
                    ))
                } else {
                    String::new()
                };
                AdminIntegrationRow {
                    id: row.id.into(),
                    title: title.into(),
                    detail: detail.into(),
                    meta: meta.into(),
                }
            })
            .collect(),
    ));
    ui.set_admin_int_events(model(
        zocket_protocol::OUTGOING_EVENTS
            .iter()
            .map(|event| AdminChoice {
                key: event.value.into(),
                label: t(lang, event.label_key).into(),
            })
            .collect(),
    ));
    let event = ui.global::<crate::AdminForm>().get_int_event().to_string();
    let spec = zocket_protocol::outgoing_event(&event);
    ui.set_admin_int_incoming(st.admin.integration_incoming);
    ui.set_admin_int_show_channel(spec.map(|item| item.channel).unwrap_or(false));
    ui.set_admin_int_show_words(spec.map(|item| item.trigger_words).unwrap_or(false));
    ui.set_admin_int_show_target(spec.map(|item| item.target_room).unwrap_or(false));
    ui.set_admin_int_can_save(st.admin.integration_incoming || !event.is_empty());
    ui.set_admin_int_can_delete(!st.admin.integration_id.is_empty());
    let doc = st
        .admin
        .integrations
        .iter()
        .find(|doc| text(doc, "/_id") == st.admin.integration_id);
    let token = doc.map(|doc| text(doc, "/token")).unwrap_or_default();
    let url = if st.admin.integration_incoming {
        zocket_protocol::incoming_webhook_url(&st.server, &st.admin.integration_id, &token)
    } else {
        String::new()
    };
    ui.set_admin_int_webhook(url.clone().into());
    ui.set_admin_int_token(
        if st.admin.integration_incoming && !st.admin.integration_id.is_empty() && !token.is_empty() {
            format!("{}/{}", st.admin.integration_id, token)
        } else {
            String::new()
        }
        .into(),
    );
    let alias = ui.global::<crate::AdminForm>().get_int_alias().to_string();
    let emoji = ui.global::<crate::AdminForm>().get_int_emoji().to_string();
    let avatar = ui.global::<crate::AdminForm>().get_int_avatar().to_string();
    ui.set_admin_int_curl(zocket_protocol::incoming_curl(&url, &alias, &emoji, &avatar).into());
}

fn paint_admin_history(ui: &App, st: &crate::State, lang: &str) {
    if st.admin.page != "integration-history" {
        ui.set_admin_history(model(Vec::new()));
        ui.set_admin_history_more(false);
        ui.set_admin_history_busy(false);
        return;
    }
    let rows = zocket_protocol::integration_history(&st.admin.history);
    let open = &st.admin.history_open;
    ui.set_admin_history(model(
        rows.into_iter()
            .map(|row| {
                let event = if row.event_label_key.is_empty() {
                    row.event.clone()
                } else {
                    t(lang, &row.event_label_key)
                };
                let mut fields = vec![
                    history_field(
                        lang,
                        "Status",
                        if row.failed { "Failure" } else { "Success" },
                    ),
                    history_field_text(
                        lang,
                        "Integration_Outgoing_WebHook_History_Time_Triggered",
                        &i18n::history_detail(lang, &row.created_at),
                    ),
                    history_field_text(
                        lang,
                        "Integration_Outgoing_WebHook_History_Time_Ended_Or_Error",
                        &i18n::history_detail(lang, &row.updated_at),
                    ),
                    history_field_text(lang, "Event_Trigger", &event),
                    history_field_text(
                        lang,
                        "Integration_Outgoing_WebHook_History_Trigger_Step",
                        &row.step,
                    ),
                    history_field_text(
                        lang,
                        "Integration_Outgoing_WebHook_History_Data_Passed_To_Trigger",
                        &row.data,
                    ),
                ];
                push_history_field(
                    &mut fields,
                    lang,
                    "Integration_Outgoing_WebHook_History_Messages_Sent_From_Prepare_Script",
                    row.prepare_sent.as_deref(),
                );
                push_history_field(
                    &mut fields,
                    lang,
                    "Integration_Outgoing_WebHook_History_Messages_Sent_From_Process_Script",
                    row.process_sent.as_deref(),
                );
                push_history_field(&mut fields, lang, "URL", row.url.as_deref());
                push_history_field(
                    &mut fields,
                    lang,
                    "Integration_Outgoing_WebHook_History_Data_Passed_To_URL",
                    row.http_call.as_deref(),
                );
                push_history_field(
                    &mut fields,
                    lang,
                    "Integration_Outgoing_WebHook_History_Http_Response_Error",
                    row.http_error.as_deref(),
                );
                push_history_field(
                    &mut fields,
                    lang,
                    "Integration_Outgoing_WebHook_History_Http_Response",
                    row.http_result.as_deref(),
                );
                push_history_field(
                    &mut fields,
                    lang,
                    "Integration_Outgoing_WebHook_History_Error_Stacktrace",
                    row.error_stack.as_deref(),
                );
                let icon = match row.tone {
                    "error" => "cross-circled",
                    "success" => "checkmark-circled",
                    _ => "info-circled",
                };
                AdminHistoryRow {
                    id: row.id.clone().into(),
                    icon: icon.into(),
                    tone: row.tone.into(),
                    when: i18n::receipt_stamp(lang, &row.created_at).into(),
                    open: open.contains(&row.id),
                    fields: model(fields),
                }
            })
            .collect(),
    ));
    ui.set_admin_history_busy(st.admin.history_loading);
    ui.set_admin_history_more(
        !st.admin.history_loading
            && st.admin.history_ready
            && zocket_protocol::integration_history_more(
                st.admin.history.len(),
                st.admin.history_limit,
            ),
    );
}

fn history_field(lang: &str, label: &str, value_key: &str) -> AdminHistoryField {
    history_field_text(lang, label, &t(lang, value_key))
}

fn history_field_text(lang: &str, label: &str, value: &str) -> AdminHistoryField {
    AdminHistoryField {
        label: t(lang, label).into(),
        value: value.into(),
    }
}

fn push_history_field(
    fields: &mut Vec<AdminHistoryField>,
    lang: &str,
    label: &str,
    value: Option<&str>,
) {
    if let Some(value) = value {
        fields.push(history_field_text(lang, label, value));
    }
}

fn paint_admin_logs(ui: &App, st: &crate::State) {
    if st.admin.page != "logs" {
        ui.set_admin_logs(model(Vec::new()));
        return;
    }
    ui.set_admin_logs(model(
        zocket_protocol::log_lines(&st.admin.logs)
            .into_iter()
            .map(|line| AdminLogLine {
                text: line.text.into(),
            })
            .collect(),
    ));
}

fn paint_admin_role(ui: &App, st: &crate::State, _lang: &str) {
    let editing = st.admin.page == "role" && st.admin.role_editing;
    ui.set_admin_role_editing(editing);
    let doc = st
        .admin
        .role_docs
        .iter()
        .find(|doc| text(doc, "/_id") == st.admin.selected_id);
    let protected = doc
        .and_then(|doc| doc.get("protected"))
        .and_then(|value| value.as_bool())
        .unwrap_or(false);
    let room_scope = doc
        .map(|doc| text(doc, "/scope") == "Subscriptions")
        .unwrap_or(false);
    ui.set_admin_role_protected(protected);
    ui.set_admin_role_room_scope(room_scope);
    ui.set_admin_role_more(
        editing && st.admin.role_users.len() as i64 >= st.admin.role_users_limit,
    );
    if st.admin.page != "role" {
        ui.set_admin_role_users(model(Vec::new()));
        return;
    }
    ui.set_admin_role_users(model(
        st.admin
            .role_users
            .iter()
            .map(|doc| AdminRoleUser {
                id: text(doc, "/_id").into(),
                name: text(doc, "/name").into(),
                username: text(doc, "/username").into(),
                email: doc
                    .pointer("/emails/0/address")
                    .and_then(|value| value.as_str())
                    .unwrap_or("")
                    .into(),
            })
            .collect(),
    ));
    let from = st
        .admin
        .settings
        .iter()
        .find(|doc| text(doc, "/_id") == "From_Email")
        .map(|doc| text(doc, "/value"))
        .filter(|value| !value.is_empty())
        .or_else(|| {
            st.settings
                .get("From_Email")
                .and_then(|value| value.as_str())
                .map(str::to_string)
        })
        .unwrap_or_default();
    ui.set_admin_mail_placeholder(from.into());
}

fn hex_color(text: &str) -> (slint::Color, bool) {
    let hex = text.trim_start_matches('#');
    if hex.len() != 6 {
        return (slint::Color::from_rgb_u8(0, 0, 0), false);
    }
    let Ok(value) = u32::from_str_radix(hex, 16) else {
        return (slint::Color::from_rgb_u8(0, 0, 0), false);
    };
    (
        slint::Color::from_rgb_u8((value >> 16) as u8, (value >> 8) as u8, value as u8),
        true,
    )
}

type Pixels = slint::SharedPixelBuffer<slint::Rgba8Pixel>;

/// Downloads avatars that are not cached yet; generated SVGs stay native squares.
pub fn fetch_avatars(state: &Shared) {
    let Some(session) = crate::session(state) else {
        return;
    };
    let mut keys: HashSet<String> = HashSet::new();
    {
        let st = state.borrow();
        keys.insert(st.my_username());
        for room in &st.rooms {
            keys.insert(avatar_key(room));
        }
        for message in &st.messages {
            keys.insert(message.username.clone());
        }
        if !st.flex_user.is_empty() {
            keys.insert(st.flex_user.clone());
        }
        for member in &st.flex_members {
            let username = text(member, "/username");
            if !username.is_empty() {
                keys.insert(username);
            }
        }
        if let Some(open) = &st.receipts {
            for row in &open.rows {
                if !row.username.is_empty() {
                    keys.insert(row.username.clone());
                }
            }
        }
        for row in &st.directory.rows {
            if st.directory.kind == "users" {
                let username = text(row, "/username");
                if !username.is_empty() {
                    keys.insert(username);
                }
            } else {
                let name = text(row, "/name");
                if !name.is_empty() {
                    keys.insert(avatar::room_key(&name));
                }
            }
        }
        for user in st.create.members.iter().chain(st.create.suggestions.iter()) {
            let username = text(user, "/username");
            if !username.is_empty() {
                keys.insert(username);
            }
        }
        for doc in st
            .livechat
            .role_managers
            .iter()
            .chain(st.livechat.role_agents.iter())
            .chain(st.livechat.suggests.iter())
        {
            let username = doc
                .get("username")
                .and_then(|value| value.as_str())
                .unwrap_or("");
            if !username.is_empty() {
                keys.insert(username.to_string());
            }
        }
        for hit in &st.spotlight {
            if hit.kind == "d" {
                if !hit.name.is_empty() {
                    keys.insert(hit.name.clone());
                }
            } else if !hit.name.is_empty() {
                keys.insert(avatar::room_key(&hit.name));
            }
        }
        for item in &st.catchup_items {
            if !item.username.is_empty() {
                keys.insert(item.username.clone());
            }
        }
        for row in &st.popup.rows {
            if row.kind == crate::popup::PopupKind::People
                && !row.system
                && !row.username.is_empty()
            {
                keys.insert(row.username.clone());
            }
        }
    }
    let wanted: Vec<String> = {
        let mut st = state.borrow_mut();
        // Bound the cache: a long session visiting many rooms would otherwise
        // keep every avatar it ever saw. Visible keys survive the trim.
        if st.avatars.len() > 512 {
            st.avatars.retain(|key, _| keys.contains(key));
        }
        let wanted: Vec<String> = keys
            .into_iter()
            .filter(|key| !key.is_empty() && !st.avatars.contains_key(key))
            .collect();
        for key in &wanted {
            st.avatars.insert(key.clone(), None);
        }
        wanted
    };
    if wanted.is_empty() {
        return;
    }
    background(
        move || {
            crate::jobs::parallel_map(wanted, 8, |key| {
                let path = format!("/avatar/{}", crate::url_encode(&key));
                let fetched = session.get_bytes(&path).ok()?;
                avatar::decode(&fetched.content_type, &fetched.bytes)
                    .map(|pixels| (key, pixels))
            })
            .into_iter()
            .flatten()
            .collect::<Vec<(String, Pixels)>>()
        },
        |ui, state, found| {
            if found.is_empty() {
                return;
            }
            {
                let mut st = state.borrow_mut();
                for (key, pixels) in found {
                    st.avatars
                        .insert(key, Some(slint::Image::from_rgba8(pixels)));
                }
            }
            sidebar(ui, state);
            messages(ui, state);
            crate::paint_catchup(ui, state);
            crate::popup::paint(ui, state);
            me(ui, state);
            header(ui, state);
            match ui.get_screen().as_str() {
                "directory" => directory(ui, state),
                "create" => create_form(ui, state),
                _ => {}
            }
            if state.borrow().livechat.catalog == "users" {
                crate::livechat_ui::paint_catalog(ui, state);
            }
        },
    );
}

fn image_should_load(st: &crate::State, attachment: &Value, flags: prefs::RenderFlags) -> bool {
    let Some(media) = attachment_media(attachment) else {
        return false;
    };
    if media.kind != MediaKind::Image || media.image_url.is_empty() {
        return false;
    }
    let collapsed = attachment.get("collapsed").and_then(|v| v.as_bool());
    let download = attachment
        .get("downloadImages")
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
        || st.forced_images.contains(&media.image_url);
    crate::gallery::image_paint(
        flags.auto_image_load,
        flags.collapse_media,
        collapsed,
        download,
    ) == crate::gallery::ImagePaint::Show
}

/// Decode with the same `ImageReader` limits `decode_preview` uses, at the
/// caller's width, height, and allocation caps.
fn decode_limited(
    bytes: &[u8],
    max_width: u32,
    max_height: u32,
    max_alloc: u64,
) -> Option<image::RgbaImage> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(max_width);
    limits.max_image_height = Some(max_height);
    limits.max_alloc = Some(max_alloc);
    reader.limits(limits);
    Some(reader.decode().ok()?.into_rgba8())
}

/// A static map is 250×250. Cap a larger bitmap at 500px on the long edge.
/// The bytes are already preview-capped; refuse a bitmap past the preview limits.
fn decode_map(bytes: &[u8]) -> Option<image::RgbaImage> {
    let image = decode_limited(bytes, 2048, 2048, 16 * 1024 * 1024)?;
    let (width, height) = image.dimensions();
    let long = width.max(height);
    if long > 500 {
        let scale = 500.0 / long as f32;
        return Some(emoji::scale_rgba(
            &image,
            ((width as f32) * scale).round().max(1.0) as u32,
            ((height as f32) * scale).round().max(1.0) as u32,
        ));
    }
    Some(image)
}

/// Scale a preview image down to 200px on the long edge. Larger bitmaps are refused.
fn decode_preview(bytes: &[u8]) -> Option<image::RgbaImage> {
    if bytes.is_empty() || bytes.len() > zocket_protocol::PREVIEW_IMAGE_CAP {
        return None;
    }
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(2048);
    limits.max_image_height = Some(2048);
    limits.max_alloc = Some(16 * 1024 * 1024);
    reader.limits(limits);
    let image = reader.decode().ok()?.into_rgba8();
    let (width, height) = image.dimensions();
    let long = width.max(height);
    if long > 200 {
        let scale = 200.0 / long as f32;
        Some(emoji::scale_rgba(
            &image,
            ((width as f32) * scale).round().max(1.0) as u32,
            ((height as f32) * scale).round().max(1.0) as u32,
        ))
    } else {
        Some(image)
    }
}

/// Downloads image attachments and expanded link-preview images for the open room.
pub fn fetch_images(state: &Shared) {
    let Some(session) = crate::session(state) else {
        return;
    };
    let (wanted, previews, maps, pdfs, videos) = {
        let mut st = state.borrow_mut();
        // Bound the cache: decoded attachment/preview bitmaps are the largest
        // per-item residents, and nothing evicted them. Past the cap the
        // visible ones simply re-download.
        if st.images.len() > 384 {
            st.images.clear();
        }
        let flags = prefs::render_flags(&merged_prefs(&st));
        let urls: Vec<String> = st
            .messages
            .iter()
            .flat_map(|m| {
                m.raw
                    .get("attachments")
                    .and_then(|v| v.as_array())
                    .cloned()
                    .unwrap_or_default()
            })
            .filter(|attachment| image_should_load(&st, attachment, flags))
            .map(|a| text(&a, "/image_url"))
            .filter(|url| !url.is_empty())
            .collect();
        let wanted: Vec<String> = urls
            .into_iter()
            .filter(|url| !st.images.contains_key(url))
            .collect();
        let key = st.setting_str("MapView_GMapsAPIKey", "");
        let mut maps = Vec::new();
        if !key.is_empty() {
            for message in st.messages.iter().chain(st.flex_messages.iter()) {
                let Some(point) = message_point(&message.raw) else {
                    continue;
                };
                let url = shared_place(point, &key).image;
                if url.is_empty()
                    || st.images.contains_key(&url)
                    || wanted.iter().any(|item| item == &url)
                    || maps.iter().any(|item: &String| item == &url)
                {
                    continue;
                }
                maps.push(url);
            }
        }
        let policy = embed_policy(&st, flags);
        let mut previews = Vec::new();
        let mut pdfs = Vec::new();
        let mut videos: Vec<String> = Vec::new();
        for message in st.messages.iter().chain(st.flex_messages.iter()) {
            if let Some(list) = message
                .raw
                .get("attachments")
                .and_then(|value| value.as_array())
            {
                for attachment in list {
                    let video = text(attachment, "/video_url");
                    if !video.is_empty() {
                        let key = poster_key(&video);
                        if !st.images.contains_key(&key) && !videos.iter().any(|url| url == &video) {
                            videos.push(video);
                        }
                    }
                    let Some(link) = pdf_canvas_link(&message.raw, attachment) else {
                        continue;
                    };
                    if st.images.contains_key(link)
                        || wanted.iter().any(|url| url == link)
                        || pdfs.iter().any(|url: &String| url == link)
                    {
                        continue;
                    }
                    pdfs.push(link.to_string());
                }
            }
            for preview in message_previews(&message.raw, &policy) {
                if preview.collapsed || preview.click_to_load || preview.image.is_empty() {
                    continue;
                }
                if st.images.contains_key(&preview.image)
                    || wanted.iter().any(|url| url == &preview.image)
                {
                    continue;
                }
                if !previews.iter().any(|url: &String| url == &preview.image) {
                    previews.push(preview.image);
                }
            }
        }
        for url in wanted
            .iter()
            .chain(previews.iter())
            .chain(maps.iter())
            .chain(pdfs.iter())
        {
            st.images.insert(url.clone(), None);
        }
        for url in &videos {
            st.images.insert(poster_key(url), None);
        }
        (wanted, previews, maps, pdfs, videos)
    };
    if wanted.is_empty() && previews.is_empty() && maps.is_empty() && pdfs.is_empty() && videos.is_empty() {
        return;
    }
    background(
        move || {
            let mut found: Vec<(String, Pixels)> = crate::jobs::parallel_map(wanted, 4, |url| {
                    // Attachment images are auto-loaded, so the download and
                    // the decoded bitmap both have a cap.
                    let fetched = session.get_bytes_capped(&url, 16 * 1024 * 1024).ok()?;
                    let image = decode_limited(&fetched.bytes, 4096, 4096, 64 * 1024 * 1024)?;
                    let (w, h) = image.dimensions();
                    let long = w.max(h);
                    let image = if long > 960 {
                        let scale = 960.0 / long as f32;
                        emoji::scale_rgba(
                            &image,
                            ((w as f32) * scale).round().max(1.0) as u32,
                            ((h as f32) * scale).round().max(1.0) as u32,
                        )
                    } else if long > 0 && long < 200 {
                        let scale = 200.0 / long as f32;
                        emoji::scale_rgba(
                            &image,
                            ((w as f32) * scale).round().max(1.0) as u32,
                            ((h as f32) * scale).round().max(1.0) as u32,
                        )
                    } else {
                        image
                    };
                    let (w, h) = image.dimensions();
                    Some((url, Pixels::clone_from_slice(image.as_raw(), w, h)))
            })
            .into_iter()
            .flatten()
            .collect();
            for url in previews {
                let Ok(bytes) = session.fetch_preview_image(&url) else {
                    continue;
                };
                let Some(image) = decode_preview(&bytes) else {
                    continue;
                };
                let (w, h) = image.dimensions();
                found.push((url, Pixels::clone_from_slice(image.as_raw(), w, h)));
            }
            for url in maps {
                let Ok(bytes) = session.fetch_preview_image(&url) else {
                    continue;
                };
                let Some(image) = decode_map(&bytes) else {
                    continue;
                };
                let (w, h) = image.dimensions();
                found.push((url, Pixels::clone_from_slice(image.as_raw(), w, h)));
            }
            let pdfs = pdfs
                .into_iter()
                .map(|url| {
                    let page = session
                        .get_bytes_capped(&url, 25 * 1024 * 1024)
                        .ok()
                        .and_then(|fetched| {
                            let png =
                                zocket_protocol::render_pdf_first_page(&fetched.bytes).ok()?;
                            let image = decode_limited(&png, 4096, 4096, 64 * 1024 * 1024)?;
                            let (w, h) = image.dimensions();
                            if w == 0 || h == 0 || w as u64 * h as u64 > 8_000_000 {
                                return None;
                            }
                            Some(Pixels::clone_from_slice(image.as_raw(), w, h))
                        });
                    (url, page)
                })
                .collect::<Vec<(String, Option<Pixels>)>>();
            // Video poster frames: download (capped) and extract the
            // first frame so the inline box is not a black rectangle.
            let posters = videos
                .into_iter()
                .map(|url| {
                    let page = session
                        .fetch_media(&url)
                        .ok()
                        .and_then(|bytes| {
                            let raw = url.split(['?', '#']).next().unwrap_or("");
                            let ext = raw
                                .rsplit('.')
                                .next()
                                .filter(|e| e.len() <= 5 && e.chars().all(|c| c.is_ascii_alphanumeric()))
                                .unwrap_or("mp4");
                            let stamp = std::time::SystemTime::now()
                                .duration_since(std::time::UNIX_EPOCH)
                                .map(|d| d.as_nanos())
                                .unwrap_or(0);
                            let path = std::env::temp_dir().join(format!(
                                "zocket-poster-src-{}-{stamp}.{ext}",
                                std::process::id()
                            ));
                            std::fs::write(&path, &bytes).ok()?;
                            let png = crate::record::poster_png(&path);
                            let _ = std::fs::remove_file(&path);
                            let png = png?;
                            let image = decode_limited(&png, 2000, 2000, 16 * 1024 * 1024)?;
                            let (w, h) = image.dimensions();
                            Some(Pixels::clone_from_slice(image.as_raw(), w, h))
                        });
                    (poster_key(&url), page)
                })
                .collect::<Vec<(String, Option<Pixels>)>>();
            (found, pdfs, posters)
        },
        |ui, state, (found, pdfs, posters)| {
            if found.is_empty() && pdfs.is_empty() && posters.is_empty() {
                return;
            }
            {
                let mut st = state.borrow_mut();
                for (url, pixels) in found {
                    st.images
                        .insert(url, Some(slint::Image::from_rgba8(pixels)));
                }
                for (url, page) in pdfs {
                    let image = page.map(slint::Image::from_rgba8).unwrap_or_default();
                    st.images.insert(url, Some(image));
                }
                for (url, page) in posters {
                    let image = page.map(slint::Image::from_rgba8).unwrap_or_default();
                    st.images.insert(url, Some(image));
                }
            }
            messages(ui, state);
            if ui.get_flex_open() {
                paint_flex_messages(ui, state);
            }
        },
    );
}

struct CustomFetch {
    gen: u64,
    list: Option<Vec<zocket_protocol::CustomEmoji>>,
    images: Vec<(String, Pixels)>,
}

/// `call('listEmojiCustom')` and the `/emoji-custom/` images those rows point at.
pub fn fetch_custom_emoji(state: &Shared) {
    let Some(session) = crate::session(state) else {
        return;
    };
    let gen = {
        let mut st = state.borrow_mut();
        st.emoji_gen = st.emoji_gen.wrapping_add(1);
        st.emoji_gen
    };
    let have = emoji::custom_slots();
    background(
        move || load_custom_emoji(session, gen, have),
        apply_custom_emoji,
    );
}

fn load_custom_emoji(
    session: Arc<Rc0743Session>,
    gen: u64,
    have: Vec<emoji::CustomSlot>,
) -> CustomFetch {
    let list = match zocket_protocol::list_emoji_custom(session.as_ref()) {
        Ok(list) => list,
        Err(_) => {
            return CustomFetch {
                gen,
                list: None,
                images: Vec::new(),
            };
        }
    };
    let mut images = Vec::new();
    for emoji in &list {
        let cached = have.iter().any(|slot| {
            slot.loaded && slot.name == emoji.name && slot.extension == emoji.extension
        });
        if cached {
            continue;
        }
        let path = zocket_protocol::emoji_asset_path(emoji);
        let Ok(fetched) = session.get_bytes(&path) else {
            continue;
        };
        if let Some(pixels) = emoji::decode_custom(&fetched.content_type, &fetched.bytes) {
            images.push((emoji.name.clone(), pixels));
        }
    }
    CustomFetch {
        gen,
        list: Some(list),
        images,
    }
}

fn apply_custom_emoji(ui: &App, state: &Shared, fetched: CustomFetch) {
    if state.borrow().emoji_gen != fetched.gen {
        return;
    }
    let was_ready = state.borrow().emoji_custom_ready;
    let mut changed = false;
    if let Some(list) = fetched.list {
        changed = emoji::set_custom(list);
        state.borrow_mut().emoji_custom_ready = true;
    }
    if !fetched.images.is_empty() {
        changed = true;
        for (name, pixels) in fetched.images {
            emoji::set_custom_pixels(&name, pixels);
        }
    }
    let became_ready = !was_ready && state.borrow().emoji_custom_ready;
    let on_admin_emoji = ui.get_screen() == "admin" && state.borrow().admin.page == "emoji";
    if ui.get_emoji_open() && (changed || became_ready) {
        refresh_emoji(ui, state);
    }
    if changed {
        messages(ui, state);
    }
    if on_admin_emoji && changed {
        admin(ui, state);
    }
}

pub fn open_emoji(ui: &App, state: &Shared, x: f32, y: f32, target: Option<String>) {
    // `messageBox.js` `click .emoji-picker-icon` returns when `useEmojis` is off.
    if !state.borrow().pref_bool("useEmojis", true) {
        return;
    }
    ui.set_popover_open(false);
    {
        let mut st = state.borrow_mut();
        if !st.emoji_loaded {
            let (tone, recent) = emoji::load_prefs();
            st.emoji_tone = tone;
            st.emoji_recent = recent;
            st.emoji_loaded = true;
        }
        st.emoji_for = target.unwrap_or_default();
        st.emoji_query.clear();
        st.emoji_category = if st.emoji_recent.is_empty() {
            emoji::category_index("people")
        } else {
            emoji::category_index("recent")
        };
    }
    ui.set_emoji_query("".into());
    ui.set_emoji_tones(false);
    refresh_emoji(ui, state);
    ui.set_emoji_x(x);
    ui.set_emoji_y(y);
    ui.set_emoji_open(true);
    fetch_custom_emoji(state);
    let weak = ui.as_weak();
    slint::Timer::single_shot(std::time::Duration::from_millis(30), move || {
        if let Some(ui) = weak.upgrade() {
            ui.invoke_focus_emoji();
        }
    });
}

pub fn refresh_emoji(ui: &App, state: &Shared) {
    let st = state.borrow();
    let lang = st.lang.clone();
    let tone = st.emoji_tone;
    let query = st.emoji_query.clone();
    let recent = st.emoji_recent.clone();
    let ready = st.emoji_custom_ready;
    let category = emoji::category_id(st.emoji_category);
    let selected = st.emoji_category;
    drop(st);
    let cells = if query.trim().is_empty() {
        emoji::cells_for_category(&category, tone, &recent)
    } else {
        emoji::cells_for_search(&query, tone)
    };
    let empty = if !query.trim().is_empty() && cells.is_empty() {
        t(&lang, "No_results_found")
    } else if ready && category == "rocket" && query.trim().is_empty() && cells.is_empty() {
        t(&lang, "No_custom_emoji")
    } else {
        String::new()
    };
    ui.set_emoji_empty(empty.into());
    ui.set_emoji_can_add_custom(state.borrow().can("manage-emoji"));
    ui.set_emoji_cells(model(
        cells
            .into_iter()
            .map(|cell| EmojiCell {
                name: cell.name.clone().into(),
                image: if cell.custom {
                    emoji::custom_image_at(&cell.name, emoji::DISPLAY_PX, ui_scale(ui))
                } else {
                    emoji::cell_image_at(
                        i32::from(cell.col),
                        i32::from(cell.row),
                        emoji::DISPLAY_PX,
                        ui_scale(ui),
                    )
                },
            })
            .collect(),
    ));
    ui.set_emoji_tabs(model(
        emoji::tabs()
            .into_iter()
            .enumerate()
            .map(|(index, tab)| EmojiTab {
                glyph: tab.glyph.to_string().into(),
                title: t(&lang, tab.i18n).into(),
                active: index == selected,
            })
            .collect(),
    ));
    ui.set_emoji_tone(i32::from(tone));
}

pub fn pick_emoji(ui: &App, state: &Shared, name: String) {
    let target = {
        let mut st = state.borrow_mut();
        emoji::remember(st.emoji_tone, &mut st.emoji_recent, &name);
        st.emoji_for.clone()
    };
    save_emoji_prefs(state);
    ui.set_emoji_open(false);
    ui.set_emoji_tones(false);
    let shortcode = format!(":{name}:");
    if target.is_empty() {
        let _hold = crate::hold_composer(state);
        ui.invoke_insert_composer(shortcode.into());
    } else {
        crate::react(state, target, shortcode);
    }
}

pub fn save_emoji_prefs(state: &Shared) {
    let st = state.borrow();
    // Never overwrite the stored recents before they were loaded.
    if st.emoji_loaded {
        emoji::save_prefs(st.emoji_tone, &st.emoji_recent);
    }
}

#[cfg(test)]
mod prune_banner_tests {
    use super::prune_banner;
    use zocket_protocol::PruneFields;

    fn blank() -> PruneFields {
        PruneFields {
            newer_date: String::new(),
            newer_time: String::new(),
            older_date: String::new(),
            older_time: String::new(),
            users: Vec::new(),
            inclusive: false,
            exclude_pinned: false,
            files_only: false,
        }
    }

    #[test]
    fn warnings_follow_clean_history_js() {
        let mut fields = blank();
        let (en, err) = prune_banner("en", &fields, "#general", -540);
        assert_eq!(err, "");
        assert_eq!(en, "This will delete all Messages in #general!");
        let (ja, _) = prune_banner("ja", &fields, "#general", -540);
        assert_eq!(ja, "#generalのすべてのメッセージが削除されます!");

        fields.files_only = true;
        let (en, _) = prune_banner("en", &fields, "#general", -540);
        assert_eq!(en, "This will delete all files in #general!");
        fields.files_only = false;

        fields.exclude_pinned = true;
        fields.users = vec!["alice".into()];
        let (en, _) = prune_banner("en", &fields, "#general", -540);
        assert_eq!(
            en,
            "This will delete all Messages in #general! (except those that are pinned) (if they are from alice)"
        );
        let (ja, _) = prune_banner("ja", &fields, "#general", -540);
        assert_eq!(
            ja,
            "#generalのすべてのメッセージが削除されます!  (ピン留めされているものを除く)  (aliceからのものである場合)"
        );

        fields.users.clear();
        fields.exclude_pinned = false;
        fields.newer_date = "2019-03-15".into();
        fields.newer_time = "14:30".into();
        let (en, _) = prune_banner("en", &fields, "#general", -540);
        assert_eq!(
            en,
            "This will delete all Messages in #general after 03/15/2019 2:30 PM."
        );
        let (ja, _) = prune_banner("ja", &fields, "#general", -540);
        assert_eq!(
            ja,
            "#generalの2019/03/15 14:30以降のメッセージが削除されます。"
        );

        fields.newer_time.clear();
        fields.older_date = "2019-03-01".into();
        let (_, err) = prune_banner("en", &fields, "#general", -540);
        assert_eq!(err, "\"Newer than\" may not exceed \"Older than\"");
        let (_, err) = prune_banner("ja", &fields, "#general", -540);
        assert_eq!(err, "「より新しい」は「より古い」を超えてはならない");
    }
}

#[cfg(test)]
mod flex_tests {
    use super::file_kind;

    #[test]
    fn file_icons_follow_the_0743_list() {
        assert_eq!(file_kind("application/pdf"), ("pdf", "file-pdf"));
        assert_eq!(
            file_kind("application/vnd.ms-excel"),
            ("sheets", "file-sheets")
        );
        assert_eq!(
            file_kind("application/vnd.ms-powerpoint"),
            ("ppt", "file-sheets")
        );
        assert_eq!(file_kind("image/png"), ("image", "file-generic"));
        assert_eq!(file_kind("text/plain"), ("generic", "file-generic"));
    }
}
