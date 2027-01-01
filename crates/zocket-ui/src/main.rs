#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod admin_extra;
mod announce;
mod attachments;
mod avatar;
mod away;
mod badge;
mod bcast;
mod catchup;
mod brand;
mod call;
mod compose;
mod copy;
mod desktop;
mod dropfile;
mod editmsg;
mod emoji;
mod extapi;
mod flow;
mod fonts;
mod gallery;
mod hosts;
mod imgedit;
mod i18n;
mod i18n_catalog;
mod icons;
mod jobs;
mod import_official;
mod katex;
#[path = "katex_metrics.rs"]
mod katex_metrics;
#[path = "katex_symbols.rs"]
mod katex_symbols;
mod kept;
mod live;
mod livechat_ui;
mod location;
mod markdown;
mod mf;
mod meet;
mod memory;
mod offscreen;
mod otr;
mod paste;
mod perf;
mod notify;
mod popup;
mod presence_sched;
mod prefs;
mod present;
mod qr;
mod record;
mod reminders;
mod room_cache;
mod rtc;
mod schedule;
mod scroll;
mod secret;
mod shell;
mod shortcut;
mod single;
mod sound;
mod taskbar;
mod update;
mod upload;
mod view;
mod vrec;

#[cfg(test)]
mod align;
#[cfg(test)]
mod row_layout;
#[cfg(test)]
mod shots;

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet, VecDeque};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use serde_json::{json, Map, Value};
use slint::{ComponentHandle, Model, ModelRc, VecModel};
use zocket_protocol::{
    accept_stream_message, is_last_owner_error, is_own_typing, jump_action, keep_live_message,
    mark_room_favorite, mark_room_hidden, mark_room_read, mark_room_unread, max_rooms_open,
    merge_messages, missed_cursor, next_cursor, prepend_unique, returns_home, room_warning_key,
    shown_name, sole_room_owner, AddedHost, BrowsePage, BrowseQuery, ChatMessage, ComposerTyping,
    HeaderContext, HistoryPage, HistoryWindow, HostFailure, Jump, LiveEvent, Rc0743Session, Room,
    RoomExtras, Session, SidebarOptions, SlashCommand, SlashMessage, SpotlightAction, SpotlightHit,
    SpotlightSelf, SurroundingPage, TokenNeed, UnreadRoom, HISTORY_LIMIT,
};

slint::include_modules!();

/// Global-search state kept while the user jumps to a result (or closes
/// the panel), so reopening 全検索 shows exactly where they left off.
/// Only the clear button (or a new search / logout) discards it.
#[derive(Clone, Default)]
pub struct SavedGlobalSearch {
    pub query: String,
    pub submitted: String,
    pub messages: Vec<ChatMessage>,
    pub cursors: Vec<zocket_protocol::SearchCursor>,
    pub selected: String,
    pub scroll_y: f32,
    pub has_older: bool,
    pub scanned: usize,
    pub rooms_total: usize,
    pub error: String,
    pub loaded: bool,
    pub has_more: bool,
}

pub struct State {
    pub server: String,
    pub lang: String,
    /// `localStorage.userLanguage`. May be `en-US` while `lang` is `en` or `ja`.
    pub user_language: String,
    /// The login footer button, or the add-server toggle, chose this language.
    /// A later public `Language` setting does not overwrite it. Logout clears it,
    /// which is when `i18n.js` runs `setLanguage` again for a logged-out user.
    pub login_lang_picked: bool,
    /// Bumps on logout so a `settings.public` reply from the previous visit is ignored.
    pub login_lang_gen: u64,
    /// `meteor.loginServiceConfiguration` rows for the server field.
    pub services: Vec<zocket_protocol::LoginService>,
    pub service_settings: HashMap<String, String>,
    pub services_loaded_for: String,
    pub services_seen: String,
    pub services_seen_at: std::time::Instant,
    pub services_gen: u64,
    pub external_gen: u64,
    pub external_cancel: Option<Arc<AtomicBool>>,
    pub session: Option<Arc<Rc0743Session>>,
    pub me: Value,
    pub settings: HashMap<String, Value>,
    pub permissions: HashSet<String>,
    /// `commands.list` plus the client-only `/open` row.
    pub commands: Vec<SlashCommand>,
    pub rooms: Vec<Room>,
    /// Username → `online` / `away` / `busy` / `offline` from `activeUsers`.
    pub presence: HashMap<String, String>,
    /// `utcOffset` while that user is in `RoomManager.onlineUsers`.
    pub presence_offset: HashMap<String, f64>,
    /// Meteor user id → username, so a `changed` frame can find the name.
    pub presence_ids: HashMap<String, String>,
    pub prefs: Map<String, Value>,
    pub pref_edits: Map<String, Value>,
    /// `CustomSounds.getList`: built-ins plus `listCustomSounds`.
    pub audio_assets: Vec<zocket_protocol::AudioAsset>,
    /// Bytes already fetched for a notification sound path.
    pub sound_cache: HashMap<String, Vec<u8>>,
    /// `Notification.permission` for the open server.
    pub desktop_permission: String,
    /// Selected `action` in the don't-ask list. Remove uses it. Not saved.
    pub dont_ask_selected: String,
    pub selected: String,
    pub messages: Vec<ChatMessage>,
    /// Drag selection shared by the room list and the flex-tab lists.
    pub select: flow::SelectSession,
    /// Rooms `RoomManager` has not closed. History and scroll live here.
    pub kept: kept::KeptRooms,
    /// No older page (`RoomHistoryManager.hasMore` is false): show the start line.
    pub history_start: bool,
    /// An older page may exist. The load-more row stays at the top.
    pub history_more: bool,
    pub history_loading: bool,
    /// A new message arrived while the list was scrolled up.
    pub history_unseen: bool,
    /// `RoomHistoryManager.hasMoreNext`. The loaded window is not the tail.
    pub history_next: bool,
    /// Message id `getSurroundingMessages` should center and flash.
    pub highlight: String,
    pub highlight_gen: u64,
    pub history_gen: u64,
    /// Bumps when the user scrolls away from the bottom (and on every
    /// scheduled scroll), so a pending auto-scroll timer that would fight
    /// the user can tell it is stale and stand down.
    pub scroll_gen: u64,
    pub room_roles: HashMap<String, Vec<String>>,
    pub user_roles: HashMap<String, Vec<String>>,
    pub flex: String,
    /// Screen to restore when a flex panel opened over a full page
    /// (directory) closes. Empty = stay on main.
    pub panel_return: String,
    pub flex_query: String,
    /// Members list filter. False is the 0.74.3 default: online users only.
    pub flex_show_all: bool,
    /// Provider `GlobalSearchEnabled`. The checkbox is hidden when this is false.
    pub search_global: bool,
    /// Opened from the sidebar 全検索 button: all-rooms search that only
    /// runs on the search button / Enter, never while typing. Kept apart
    /// from the provider flag so a provider without GlobalSearchEnabled
    /// (or a room switch) cannot silently scope it back to one room.
    pub search_global_mode: bool,
    /// The query the open global search actually ran (button / Enter).
    /// `flex_query` is what is typed; they differ until submitted.
    pub search_submitted: String,
    /// Rooms searched / rooms to search in the running global search.
    pub search_progress: (usize, usize),
    pub search_cursors: Vec<zocket_protocol::SearchCursor>,
    pub search_selected: String,
    /// Bumped on every new search so the results list scrolls to the
    /// top (newest first) instead of staying where the last one left it.
    pub search_scroll_gen: i32,
    /// Results-list content-y of the open global search (<= 0).
    pub search_scroll_y: f32,
    /// Bumped when a saved global search is restored, so the results
    /// list returns to `search_scroll_y` instead of the top.
    pub search_restore_gen: i32,
    /// Identifies one restore attempt; delayed re-applies from an older
    /// attempt (panel closed / new search meanwhile) stand down.
    pub search_restore_token: u64,
    /// While a restore is settling, the recreated list reports clamped
    /// positions (often the top) through the scrolled callback. Those
    /// programmatic reports must not overwrite the saved position, or
    /// the delayed re-apply sees a changed `search_scroll_y` and the
    /// restore is lost.
    pub search_restore_until: Option<std::time::Instant>,
    /// Typing right after the search panel opens belongs to the search
    /// field even if focus has not landed there yet.
    pub search_focus_until: Option<std::time::Instant>,
    pub saved_global_search: Option<SavedGlobalSearch>,
    pub search_older_pending: bool,
    pub search_scanned: usize,
    pub search_has_older: bool,
    pub search_rooms_total: usize,
    /// Last search failure shown in the panel (all rooms failed, or a
    /// partial-failure warning). Empty when the search was complete.
    pub search_error: String,
    pub search_cancel: Option<Arc<AtomicBool>>,
    /// `None` until the global-search checkbox is toggled. The box starts checked
    /// when the provider allows it (`result.js`).
    pub search_all: Option<bool>,
    /// `payload.limit` for the open search. `0` means unset, so the call uses
    /// the provider page size.
    pub search_limit: i64,
    /// Provider `PageSize`. The scroll handler adds this to `search_limit`.
    pub search_page_size: i64,
    /// True once the open tab's publication or method has answered.
    pub flex_loaded: bool,
    /// `mentionedMessages` / `starredMessages` / `pinnedMessages` limit.
    /// The templates start at 50 and add 50 at the bottom of the list.
    pub flex_limit: i64,
    /// `hasMore` on those three lists. A short page sets it false.
    pub flex_has_more: bool,
    /// A flex-list page is already in flight.
    pub flex_loading: bool,
    /// Bumps when that limit changes, so a late page is ignored.
    pub flex_gen: u64,
    pub flex_messages: Vec<ChatMessage>,
    pub flex_members: Vec<Value>,
    pub flex_member_total: i64,
    /// `membersList` `usersLimit`. Starts at 100. Show more adds 100.
    pub member_limit: usize,
    /// User id for the members-list row menu, when the profile is not loaded.
    pub menu_user_id: String,
    /// Bumps when the Jitsi timeout loop should stop.
    pub jitsi_gen: u64,
    /// The confirm dialog was accepted and `jitsi:updateTimeout` is running.
    pub jitsi_started: bool,
    /// Livestream flex tab. Field text stays on `LiveForm`.
    pub live: live::LiveView,
    /// Open camera broadcast (`broadcastView`).
    pub camera: Option<bcast::Running>,
    pub flex_files: Vec<Value>,
    pub attach: attachments::AttachState,
    /// Username the user-info tab is showing.
    pub flex_user: String,
    pub flex_profile: Option<zocket_protocol::UserProfile>,
    pub popover: String,
    pub filter: String,
    /// Toolbar spotlight rows currently drawn. Empty when the field is closed.
    pub spotlight: Vec<SpotlightHit>,
    /// Last `spotlight` result merged into `spotlight`. Null until it returns.
    pub spotlight_body: Value,
    /// Query `spotlight_body` belongs to. A newer keystroke ignores the body.
    pub spotlight_query: String,
    pub spotlight_gen: u64,
    pub spotlight_index: usize,
    pub spotlight_key: String,
    /// True while a sidebar `spotlight` call is in flight and the local list is empty.
    pub spotlight_loading: bool,
    pub avatars: HashMap<String, Option<slint::Image>>,
    pub images: HashMap<String, Option<slint::Image>>,
    /// Image URLs the user asked to load after `autoImageLoad` was false.
    /// Same role as `attachments[].downloadImages` in 0.74.3, kept in this process.
    pub forced_images: HashSet<String>,
    pub typing: Vec<String>,
    /// Outbound `MsgTyping` for the open room's composer.
    pub typing_out: ComposerTyping,
    /// Programmatic composer writes in progress. Those are not keyups.
    pub composer_hold: u32,
    pub unread_bar: String,
    pub tokens: Vec<Value>,
    pub loaded: bool,
    pub screen_script: Option<(String, String)>,
    /// Message the hover menu or reaction picker was opened for.
    pub target: String,
    /// Room whose `unreadMessages` call has not returned. `unread.js` would
    /// mark that focused room read again before the callback routes home.
    pub unread_hold: Option<String>,
    /// Message id loaded into the composer (`chatMessages.editing.id`).
    pub editing: Option<String>,
    /// Composer text captured when edit mode started (`editing.saved`).
    pub edit_saved: String,
    /// Unsaved bodies while stepping through own messages (`records[id].draft`).
    pub edit_drafts: HashMap<String, String>,
    /// `localStorage` keys `messagebox_${rid}` (`chatMessages.saveTextMessageBox`).
    pub messagebox: HashMap<String, String>,
    /// Composer reply or quote (`input.data('reply')`). None when the preview is closed.
    pub reply: Option<zocket_protocol::ReplyDraft>,
    /// Broadcast Reply is opening a direct message, then this draft is shown there.
    pending_reply: Option<PendingReply>,
    /// `?msg=` from a quote time-link. `(room id, message id)`.
    pending_jump: Option<(String, String)>,
    /// Bumps when the reaction tooltip should stay hidden. A late hover timer checks it.
    tip_gen: u64,
    /// Bumps when Message info opens or closes, so a late `getReadReceipts` is ignored.
    pub receipt_gen: u64,
    pub receipts: Option<ReceiptsOpen>,
    /// Languages from `autoTranslate.getSupportedLanguages`.
    pub translate_languages: Vec<zocket_protocol::SupportedLanguage>,
    /// Message ids whose local `autoTranslateShowInverse` flag is set.
    pub translate_inverse: HashSet<String>,
    /// Message ids showing the fetching language icon.
    pub translate_fetching: HashSet<String>,
    /// Ids passed to `translateMessage` while the room switch is off.
    pub translate_wait: HashSet<String>,
    pub translate_editing: bool,
    /// Language code highlighted in the flex-tab list before Save.
    pub translate_draft: String,
    /// `/snippet/:id/:name`. `None` while the room is showing.
    pub snippet: Option<SnippetOpen>,
    pub snippet_gen: u64,
    pub confirm: Option<(String, String)>,
    pub pending_update: Option<update::UpdateInfo>,
    pub scheduled: Vec<schedule::Entry>,
    pub reminders: Vec<reminders::Entry>,
    /// LINE-style announces hidden on this PC: (room id, message id).
    pub announce_hidden: HashSet<(String, String)>,
    /// Month shown in the reminder calendar picker; `(0, 0)` follows due.
    pub reminder_cal: (i32, u32),
    /// What the reminder preset menu / picker acts on: `new` (the
    /// message in `target`), an entry id (resnooze), or empty.
    pub reminder_context: String,
    pub catchup_items: Vec<catchup::Item>,
    pub catchup_filter: String,
    pub catchup_selected: usize,
    pub catchup_processed: usize,
    pub catchup_loading: bool,
    pub catchup_gen: u64,
    pub catchup_queue: Vec<catchup::RoomSnap>,
    pub catchup_rooms_done: usize,
    pub catchup_rooms_total: usize,
    /// Rooms whose unread fetch failed in the current catch-up load;
    /// reported to the user instead of silently showing an empty list.
    pub catchup_failed: usize,
    /// Item key the inline catch-up reply targets; empty when closed.
    pub catchup_reply_key: String,
    pub schedule_room: usize,
    pub schedule_edit: String,
    /// Month shown in the schedule calendar picker; `(0, 0)` follows the
    /// chosen due date.
    pub schedule_cal: (i32, u32),
    /// Presence status schedule plan (one at a time, persisted).
    pub presence_plan: Option<presence_sched::Plan>,
    pub presence_cal: (i32, u32),
    /// Popup selections: status to apply now / at the chosen time.
    pub presence_now: String,
    pub presence_target: String,
    /// Font setting (persisted in font.json) + installed-family cache.
    pub font_choice: fonts::FontChoice,
    pub font_names: Vec<String>,
    /// Draft attachments for the scheduled-send form.
    pub schedule_files: Vec<schedule::FileRef>,
    /// Target-room members for mention completion in the schedule form.
    pub schedule_members: Vec<popup::Person>,
    /// Empty when the emoji picker inserts into the composer; otherwise the message id.
    pub emoji_for: String,
    pub emoji_category: usize,
    pub emoji_tone: u8,
    pub emoji_recent: Vec<String>,
    pub emoji_query: String,
    pub emoji_loaded: bool,
    /// Bumps when a `listEmojiCustom` call starts, so a slower reply is ignored.
    pub emoji_gen: u64,
    /// True after `listEmojiCustom` has returned, including an empty list.
    pub emoji_custom_ready: bool,
    pub body_width: f32,
    pub directory: DirectoryView,
    pub create: CreateView,
    pub invite: view::InviteView,
    /// Prune Messages tags. Dates stay on the Slint form.
    pub prune: view::PruneView,
    /// Mail Messages tags and the selected message ids.
    pub mail: view::MailView,
    /// Edit form opened from room info. `None` while the info view is showing.
    pub room_edit: Option<view::RoomEditSession>,
    pub alerts: Option<view::RoomAlerts>,
    pub alerts_saved: Option<view::RoomAlerts>,
    pub toast_room: String,
    /// Message the toast jumps to (reminders); empty opens the room.
    pub toast_message: String,
    pub toast_gen: u64,
    pub rung: HashSet<String>,
    /// Servers saved by the desktop shell (Electron `rocket.chat.hosts`).
    pub hosts: hosts::Book,
    /// False for `--user`, `--screen` and `--check`, so those runs do not write
    /// the server list into the user config directory.
    pub persist_hosts: bool,
    pub add_gen: u64,
    /// URL the server-strip context menu was opened for.
    pub menu_url: String,
    pub about_gen: u64,
    /// Electron `webContents.zoomLevel`. `0` is 100%. One window, not one webview per server.
    pub zoom_level: f32,
    /// OS scale captured before a zoom, so a later zoom does not compound.
    pub os_scale: f32,
    /// Rooms opened on the current server. Back and Forward walk this.
    pub trail: shell::RoomTrail,
    /// Back / Forward already moved `trail`, so opening that room must not push again.
    nav_silent: bool,
    /// A security method is already in flight (`2fa:enable` and the code checks).
    pub security_busy: bool,
    /// OTR sessions keyed by direct room id. Keys stay in this process.
    pub otr: HashMap<String, zocket_protocol::OtrRoom>,
    /// One `WebRTCClass` per room that has had a call control or a signal.
    pub calls: HashMap<String, zocket_protocol::CallSession>,
    /// The call the Yes/No dialog is asking about.
    pub call_prompt: Option<zocket_protocol::IncomingPrompt>,
    pub audio_child: Option<std::process::Child>,
    pub audio_path: String,
    pub audio_started: Option<std::time::Instant>,
    pub play_child: Option<std::process::Child>,
    pub play_path: String,
    pub play_started: Option<std::time::Instant>,
    pub play_secs: f32,
    /// In-app Media Foundation video player (Windows). `video_key` is the
    /// `playing-id` it owns; empty when no video session is active.
    pub video_player: Option<mf::Player>,
    pub video_key: String,
    pub video_volume: f32,
    pub video_paused: bool,
    pub video_ended: bool,
    pub video_duration: f64,
    pub admin: AdminView,
    pub popup: popup::Popup,
    pub gallery: gallery::Open,
    /// Bumps when a resume attempt starts so a late failure cannot log in again.
    pub resume_gen: u64,
    /// Bumps when iframe `tryLogin` starts, and when another login starts, so a
    /// late iframe result cannot replace that attempt.
    pub iframe_gen: u64,
    /// Bumps when a login or a confirmation-email call starts. A late
    /// `sendConfirmationEmail` callback must not cover a newer attempt.
    pub confirm_gen: u64,
    /// Files waiting for the upload preview, oldest first.
    pub upload_queue: VecDeque<upload::Picked>,
    /// The file the preview dialog is showing.
    pub upload_draft: Option<upload::Picked>,
    /// In-flight `rooms.upload` calls drawn as `.upload-progress` rows.
    pub uploads: Vec<upload::Live>,
    pub upload_seq: i32,
    /// Latest GeoClue fix. `None` until MapView can watch, matching
    /// `RocketChat.Geolocation` staying `false`.
    pub geo: Option<zocket_protocol::GeoPoint>,
    pub geo_watch: bool,
    /// The share-location dialog. `rid` is the room the menu was opened in.
    pub location: Option<location::LocationDraft>,
    /// `VRecDialog`. The camera processes live in here while the card is open.
    pub vrec: Option<vrec::Live>,
    pub livechat: livechat_ui::LivechatState,
    /// `webdavAccounts` for this user. Refreshed after login and after add or remove.
    pub webdav_accounts: Vec<zocket_protocol::WebdavAccount>,
    pub webdav_accounts_gen: u64,
    pub webdav_list_gen: u64,
    /// Selected id on the Integrations page. Remove sends this id.
    pub webdav_selected: String,
    pub webdav_picker: Option<WebdavPicker>,
    pub webdav_save: Option<WebdavSave>,
}

/// `webdavFilePicker` for one account. `gen` on `State` drops a late listing.
pub struct WebdavPicker {
    pub account_id: String,
    pub label: String,
    pub folder: String,
    pub nodes: Vec<zocket_protocol::WebdavNode>,
    pub loading: bool,
}

/// Save to WebDAV: the file URL and the name sent to `uploadFileToWebdav`.
pub struct WebdavSave {
    pub name: String,
    pub url: String,
}

/// Snippet page (`snippetPage`). `gen` drops a late publication.
#[derive(Clone)]
pub struct SnippetOpen {
    pub gen: u64,
    pub id: String,
    pub name: String,
    pub username: String,
    pub when: String,
    pub body: String,
}

struct PendingReply {
    username: String,
    draft: zocket_protocol::ReplyDraft,
}

/// Message info dialog (`readReceipts.js`). `gen` matches `State::receipt_gen`.
pub struct ReceiptsOpen {
    pub gen: u64,
    pub loading: bool,
    pub rows: Vec<zocket_protocol::ReadReceipt>,
}

/// A file chosen in the custom-emoji form (`input[type=file]`).
#[derive(Clone)]
pub struct EmojiFile {
    pub name: String,
    pub mime: String,
    pub bytes: Vec<u8>,
}

/// Image bytes waiting on `insertOrUpdateEmoji` before `uploadEmojiCustom`.
pub struct EmojiUpload {
    pub file: EmojiFile,
    pub data: Value,
}

/// A file chosen in the custom-sound form (`input[type=file]`).
#[derive(Clone)]
pub struct SoundFile {
    pub name: String,
    pub mime: String,
    pub bytes: Vec<u8>,
}

/// Mp3 bytes waiting on `insertOrUpdateSound` before `uploadCustomSound`.
pub struct SoundUpload {
    pub file: SoundFile,
    pub data: Value,
}

/// Administration (`adminFlex`, Info, Users, Rooms, settings groups, custom emoji).
pub struct AdminView {
    pub page: String,
    pub group: String,
    pub stats: Value,
    pub server_info: Value,
    pub instances: Vec<Value>,
    pub stats_ready: bool,
    pub stats_failed: bool,
    pub refreshing: bool,
    pub info_ready: bool,
    pub users: Vec<Value>,
    pub user_filter: String,
    pub user_limit: i64,
    pub users_ready: bool,
    pub users_gen: u64,
    pub rooms: Vec<Value>,
    pub room_filter: String,
    /// Checked room-type boxes. Empty means the subscription asks for c, d and p
    /// and the table does not filter further, as `adminRooms.js` does.
    pub room_types: Vec<String>,
    pub room_limit: i64,
    pub rooms_ready: bool,
    pub rooms_gen: u64,
    pub emojis: Vec<Value>,
    /// Local search. `fullEmojiData` is always subscribed with an empty filter.
    pub emoji_filter: String,
    pub emoji_limit: i64,
    pub emojis_ready: bool,
    pub emojis_gen: u64,
    pub emoji_file: Option<EmojiFile>,
    pub emoji_upload: Option<EmojiUpload>,
    /// Names whose `/emoji-custom/` preview was already requested this visit.
    pub emoji_images_tried: HashSet<String>,
    pub sounds: Vec<Value>,
    /// Local search. `customSounds` is always subscribed with an empty filter.
    pub sound_filter: String,
    pub sound_limit: i64,
    pub sounds_ready: bool,
    pub sounds_gen: u64,
    pub sound_file: Option<SoundFile>,
    pub sound_upload: Option<SoundUpload>,
    pub settings: Vec<Value>,
    pub settings_filter: String,
    pub settings_ready: bool,
    pub info_gen: u64,
    pub settings_gen: u64,
    /// Unsaved `admin.js` values. The text fields themselves stay in Slint.
    pub setting_drafts: HashMap<String, zocket_protocol::SettingDraft>,
    /// Section titles the person has expanded. Titled sections start collapsed.
    pub open_sections: HashSet<String>,
    pub permissions: Vec<Value>,
    pub permissions_ready: bool,
    pub permissions_gen: u64,
    pub integrations: Vec<Value>,
    pub integrations_ready: bool,
    pub integrations_gen: u64,
    pub integration_id: String,
    pub integration_incoming: bool,
    /// `integrationHistory` documents for the open outgoing webhook.
    pub history: Vec<Value>,
    /// Window passed to `integrationHistory`. Starts at 25.
    pub history_limit: i64,
    pub history_ready: bool,
    pub history_loading: bool,
    pub history_gen: u64,
    /// Expanded history ids. Rows start collapsed (`section-collapsed`).
    pub history_open: HashSet<String>,
    pub logs: Vec<Value>,
    pub logs_ready: bool,
    pub logs_gen: u64,
    pub role_users: Vec<Value>,
    pub role_users_limit: i64,
    pub role_users_ready: bool,
    pub role_users_gen: u64,
    /// Room id for a subscription-scoped role. Empty until a room is chosen.
    pub role_room_id: String,
    pub role_editing: bool,
    /// "", "invite", "add", "info", "edit", "room", "emoji-info", "emoji-add",
    /// "emoji-edit", "sound-info", "sound-add", or "sound-edit". The text
    /// fields stay in Slint.
    pub panel: String,
    pub selected_id: String,
    pub selected: Value,
    pub form_roles: Vec<String>,
    pub role_docs: Vec<Value>,
    pub roles_ready: bool,
    pub roles_gen: u64,
    pub invited: Vec<String>,
    pub pending_invites: Vec<String>,
    pub busy: bool,
    pub write_gen: u64,
    pub detail_gen: u64,
    /// Open field on the room info tab. Empty shows the pencils.
    /// Text drafts stay in the Slint field so a Japanese preedit is kept.
    pub room_field: String,
    /// Radio value while `room_field` is a choice.
    pub room_choice: String,
    pub room_owner: String,
    pub room_owner_gen: u64,
    /// `oauthApps` documents. The form text stays in `AdminForm`.
    pub oauth_apps: Vec<Value>,
    pub oauth_apps_ready: bool,
    pub oauth_apps_gen: u64,
    /// Empty on the new-application form.
    pub oauth_app_id: String,
    /// Last `cloud:checkRegisterStatus` result.
    pub cloud: Value,
    pub cloud_ready: bool,
    pub cloud_gen: u64,
    /// Import wizard (`adminImport*.js`). Checkboxes live in `import_checked`.
    pub import_key: String,
    pub import_users: Vec<Value>,
    pub import_channels: Vec<Value>,
    pub import_messages: i64,
    pub import_loaded: bool,
    pub import_preparing: bool,
    pub import_step: String,
    pub import_completed: i64,
    pub import_total: i64,
    pub import_history: Vec<Value>,
    pub import_file_name: String,
    pub import_checked: HashSet<String>,
    pub import_gen: u64,
    /// Apps. `None` until `apps/is-enabled` returns.
    pub apps_enabled: Option<bool>,
    pub apps_tab: String,
    pub apps_query: String,
    pub apps_sort: String,
    pub apps_desc: bool,
    pub apps_market: Vec<Value>,
    pub apps_installed: Vec<Value>,
    pub apps_ready: bool,
    pub apps_loading: bool,
    pub apps_error: String,
    pub apps_gen: u64,
    pub app_id: String,
    pub app: Value,
    pub app_settings: Vec<Value>,
    pub app_apis: Vec<Value>,
    pub app_logs: Vec<Value>,
    pub app_logs_open: HashSet<String>,
    pub app_installing: bool,
    pub app_file_name: String,
    pub app_file: Option<Vec<u8>>,
    pub app_note: String,
    pub app_update_id: String,
    pub app_ready: bool,
    pub app_error: String,
}

/// Directory page (`directory.js`): kind, sort and the latest `browseChannels` page.
pub struct DirectoryView {
    pub kind: String,
    pub query: String,
    pub sort: String,
    pub direction: String,
    pub page: i64,
    pub total: i64,
    pub rows: Vec<Value>,
    pub loading: bool,
    pub gen: u64,
}

/// Create-channel form. The text fields live on the Slint side so IME preedit
/// is not rewritten; this holds the invite list and the `roomNameExists` result.
pub struct CreateView {
    pub members: Vec<Value>,
    pub suggestions: Vec<Value>,
    /// Tokens added on the Tokenpass fieldset. Cleared when that fieldset closes.
    pub tokens: Vec<TokenNeed>,
    pub exists: Option<bool>,
    pub busy: bool,
    pub name_gen: u64,
    pub user_gen: u64,
}

impl AdminView {
    fn new() -> Self {
        Self {
            page: "info".into(),
            group: String::new(),
            stats: Value::Null,
            server_info: Value::Null,
            instances: Vec::new(),
            stats_ready: false,
            stats_failed: false,
            refreshing: false,
            info_ready: false,
            users: Vec::new(),
            user_filter: String::new(),
            user_limit: 50,
            users_ready: false,
            users_gen: 0,
            rooms: Vec::new(),
            room_filter: String::new(),
            room_types: Vec::new(),
            room_limit: 50,
            rooms_ready: false,
            rooms_gen: 0,
            emojis: Vec::new(),
            emoji_filter: String::new(),
            emoji_limit: 50,
            emojis_ready: false,
            emojis_gen: 0,
            emoji_file: None,
            emoji_upload: None,
            emoji_images_tried: HashSet::new(),
            sounds: Vec::new(),
            sound_filter: String::new(),
            sound_limit: 50,
            sounds_ready: false,
            sounds_gen: 0,
            sound_file: None,
            sound_upload: None,
            settings: Vec::new(),
            settings_filter: String::new(),
            settings_ready: false,
            info_gen: 0,
            settings_gen: 0,
            setting_drafts: HashMap::new(),
            open_sections: HashSet::new(),
            permissions: Vec::new(),
            permissions_ready: false,
            permissions_gen: 0,
            integrations: Vec::new(),
            integrations_ready: false,
            integrations_gen: 0,
            integration_id: String::new(),
            integration_incoming: true,
            history: Vec::new(),
            history_limit: zocket_protocol::INTEGRATION_HISTORY_PAGE,
            history_ready: false,
            history_loading: false,
            history_gen: 0,
            history_open: HashSet::new(),
            logs: Vec::new(),
            logs_ready: false,
            logs_gen: 0,
            role_users: Vec::new(),
            role_users_limit: 50,
            role_users_ready: false,
            role_users_gen: 0,
            role_room_id: String::new(),
            role_editing: false,
            panel: String::new(),
            selected_id: String::new(),
            selected: Value::Null,
            form_roles: Vec::new(),
            role_docs: Vec::new(),
            roles_ready: false,
            roles_gen: 0,
            invited: Vec::new(),
            pending_invites: Vec::new(),
            busy: false,
            write_gen: 0,
            detail_gen: 0,
            room_field: String::new(),
            room_choice: String::new(),
            room_owner: String::new(),
            room_owner_gen: 0,
            oauth_apps: Vec::new(),
            oauth_apps_ready: false,
            oauth_apps_gen: 0,
            oauth_app_id: String::new(),
            cloud: Value::Null,
            cloud_ready: false,
            cloud_gen: 0,
            import_key: String::new(),
            import_users: Vec::new(),
            import_channels: Vec::new(),
            import_messages: 0,
            import_loaded: false,
            import_preparing: false,
            import_step: String::new(),
            import_completed: 0,
            import_total: 0,
            import_history: Vec::new(),
            import_file_name: String::new(),
            import_checked: HashSet::new(),
            import_gen: 0,
            apps_enabled: None,
            apps_tab: "marketplace".into(),
            apps_query: String::new(),
            apps_sort: "name".into(),
            apps_desc: false,
            apps_market: Vec::new(),
            apps_installed: Vec::new(),
            apps_ready: false,
            apps_loading: false,
            apps_error: String::new(),
            apps_gen: 0,
            app_id: String::new(),
            app: Value::Null,
            app_settings: Vec::new(),
            app_apis: Vec::new(),
            app_logs: Vec::new(),
            app_logs_open: HashSet::new(),
            app_installing: false,
            app_file_name: String::new(),
            app_file: None,
            app_note: String::new(),
            app_update_id: String::new(),
            app_ready: false,
            app_error: String::new(),
        }
    }
}

impl State {
    fn new(server: String, lang: String) -> Self {
        Self {
            server,
            user_language: lang.clone(),
            login_lang_picked: false,
            login_lang_gen: 0,
            services: Vec::new(),
            service_settings: HashMap::new(),
            services_loaded_for: String::new(),
            services_seen: String::new(),
            services_seen_at: std::time::Instant::now(),
            services_gen: 0,
            external_gen: 0,
            external_cancel: None,
            lang,
            session: None,
            me: Value::Null,
            settings: HashMap::new(),
            permissions: HashSet::new(),
            commands: Vec::new(),
            rooms: Vec::new(),
            presence: HashMap::new(),
            presence_offset: HashMap::new(),
            presence_ids: HashMap::new(),
            prefs: Map::new(),
            pref_edits: Map::new(),
            audio_assets: zocket_protocol::builtin_assets(),
            sound_cache: HashMap::new(),
            desktop_permission: "granted".into(),
            dont_ask_selected: String::new(),
            selected: String::new(),
            messages: Vec::new(),
            select: flow::SelectSession::default(),
            kept: kept::KeptRooms::default(),
            history_start: true,
            history_more: false,
            history_loading: false,
            history_unseen: false,
            history_next: false,
            highlight: String::new(),
            highlight_gen: 0,
            history_gen: 0,
            scroll_gen: 0,
            room_roles: HashMap::new(),
            user_roles: HashMap::new(),
            flex: String::new(),
            panel_return: String::new(),
            flex_query: String::new(),
            flex_show_all: false,
            search_global: false,
            search_global_mode: false,
            search_submitted: String::new(),
            search_progress: (0, 0),
            search_cursors: Vec::new(),
            search_selected: String::new(),
            search_scroll_gen: 0,
            search_scroll_y: 0.0,
            search_restore_gen: 0,
            search_restore_token: 0,
            search_restore_until: None,
            search_focus_until: None,
            saved_global_search: None,
            search_older_pending: false,
            search_scanned: 0,
            search_has_older: false,
            search_rooms_total: 0,
            search_error: String::new(),
            search_cancel: None,
            search_all: None,
            search_limit: 0,
            search_page_size: 10,
            flex_loaded: false,
            flex_limit: zocket_protocol::FLEX_LIST_LIMIT,
            flex_has_more: false,
            flex_loading: false,
            flex_gen: 0,
            flex_messages: Vec::new(),
            flex_members: Vec::new(),
            flex_member_total: 0,
            member_limit: zocket_protocol::MEMBER_PAGE,
            menu_user_id: String::new(),
            jitsi_gen: 0,
            jitsi_started: false,
            live: live::LiveView::default(),
            camera: None,
            flex_files: Vec::new(),
            attach: attachments::AttachState::default(),
            flex_user: String::new(),
            flex_profile: None,
            popover: String::new(),
            filter: String::new(),
            spotlight: Vec::new(),
            spotlight_body: Value::Null,
            spotlight_query: String::new(),
            spotlight_gen: 0,
            spotlight_index: 0,
            spotlight_key: String::new(),
            spotlight_loading: false,
            avatars: HashMap::new(),
            images: HashMap::new(),
            forced_images: HashSet::new(),
            typing: Vec::new(),
            typing_out: ComposerTyping::default(),
            composer_hold: 0,
            unread_bar: String::new(),
            tokens: Vec::new(),
            loaded: false,
            screen_script: None,
            target: String::new(),
            unread_hold: None,
            editing: None,
            edit_saved: String::new(),
            edit_drafts: HashMap::new(),
            messagebox: HashMap::new(),
            reply: None,
            pending_reply: None,
            pending_jump: None,
            tip_gen: 0,
            receipt_gen: 0,
            receipts: None,
            translate_languages: Vec::new(),
            translate_inverse: HashSet::new(),
            translate_fetching: HashSet::new(),
            translate_wait: HashSet::new(),
            translate_editing: false,
            translate_draft: String::new(),
            snippet: None,
            snippet_gen: 0,
            confirm: None,
            pending_update: None,
            scheduled: Vec::new(),
            reminders: Vec::new(),
            announce_hidden: HashSet::new(),
            reminder_cal: (0, 0),
            reminder_context: String::new(),
            catchup_items: Vec::new(),
            catchup_filter: "all".into(),
            catchup_selected: 0,
            catchup_processed: 0,
            catchup_loading: false,
            catchup_gen: 0,
            catchup_queue: Vec::new(),
            catchup_rooms_done: 0,
            catchup_rooms_total: 0,
            catchup_failed: 0,
            catchup_reply_key: String::new(),
            schedule_room: 0,
            schedule_edit: String::new(),
            schedule_cal: (0, 0),
            presence_plan: None,
            presence_cal: (0, 0),
            presence_now: "online".into(),
            presence_target: "away".into(),
            font_choice: fonts::FontChoice::default(),
            font_names: Vec::new(),
            schedule_files: Vec::new(),
            schedule_members: Vec::new(),
            emoji_for: String::new(),
            emoji_category: 0,
            emoji_tone: 0,
            emoji_recent: Vec::new(),
            emoji_query: String::new(),
            emoji_loaded: false,
            emoji_gen: 0,
            emoji_custom_ready: false,
            body_width: 0.0,
            directory: DirectoryView {
                kind: "channels".into(),
                query: String::new(),
                sort: "usersCount".into(),
                direction: "desc".into(),
                page: 0,
                total: 0,
                rows: Vec::new(),
                loading: false,
                gen: 0,
            },
            create: CreateView {
                members: Vec::new(),
                suggestions: Vec::new(),
                tokens: Vec::new(),
                exists: None,
                busy: false,
                name_gen: 0,
                user_gen: 0,
            },
            invite: view::InviteView::default(),
            prune: view::PruneView::default(),
            mail: view::MailView::default(),
            room_edit: None,
            alerts: None,
            alerts_saved: None,
            toast_room: String::new(),
            toast_message: String::new(),
            toast_gen: 0,
            rung: HashSet::new(),
            hosts: hosts::Book::default(),
            persist_hosts: false,
            add_gen: 0,
            menu_url: String::new(),
            about_gen: 0,
            zoom_level: 0.0,
            os_scale: 0.0,
            trail: shell::RoomTrail::default(),
            nav_silent: false,
            security_busy: false,
            otr: HashMap::new(),
            calls: HashMap::new(),
            call_prompt: None,
            audio_child: None,
            audio_path: String::new(),
            audio_started: None,
            play_child: None,
            play_path: String::new(),
            play_started: None,
            play_secs: 0.0,
            video_player: None,
            video_key: String::new(),
            video_volume: 1.0,
            video_paused: false,
            video_ended: false,
            video_duration: 0.0,
            admin: AdminView::new(),
            popup: popup::Popup::default(),
            gallery: gallery::Open::default(),
            resume_gen: 0,
            iframe_gen: 0,
            confirm_gen: 0,
            upload_queue: VecDeque::new(),
            upload_draft: None,
            uploads: Vec::new(),
            upload_seq: 0,
            geo: None,
            geo_watch: false,
            location: None,
            vrec: None,
            livechat: livechat_ui::LivechatState::default(),
            webdav_accounts: Vec::new(),
            webdav_accounts_gen: 0,
            webdav_list_gen: 0,
            webdav_selected: String::new(),
            webdav_picker: None,
            webdav_save: None,
        }
    }

    pub fn setting_bool(&self, key: &str, default: bool) -> bool {
        self.settings
            .get(key)
            .and_then(|v| v.as_bool())
            .unwrap_or(default)
    }

    pub fn setting_i64(&self, key: &str, default: i64) -> i64 {
        self.settings
            .get(key)
            .map(|value| editmsg::minutes_setting(Some(value)))
            .unwrap_or(default)
    }

    pub fn setting_str(&self, key: &str, default: &str) -> String {
        self.settings
            .get(key)
            .and_then(|v| v.as_str())
            .unwrap_or(default)
            .to_string()
    }

    pub fn pref(&self, key: &str) -> Option<&Value> {
        self.pref_edits.get(key).or_else(|| self.prefs.get(key))
    }

    pub fn pref_bool(&self, key: &str, default: bool) -> bool {
        match self.pref(key) {
            Some(Value::Bool(flag)) => *flag,
            Some(Value::String(text)) => text == "true",
            _ => default,
        }
    }

    pub fn pref_str(&self, key: &str, default: &str) -> String {
        self.pref(key)
            .and_then(|v| v.as_str())
            .unwrap_or(default)
            .to_string()
    }

    pub fn my_username(&self) -> String {
        self.me
            .get("username")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string()
    }

    /// `user.name`. Empty when the account has none (`UI_Use_Real_Name` still sends it).
    pub fn my_real_name(&self) -> String {
        self.me
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string()
    }

    pub fn can(&self, permission: &str) -> bool {
        self.permissions.contains(permission)
    }

    pub fn is_admin(&self) -> bool {
        self.me
            .get("roles")
            .and_then(|value| value.as_array())
            .is_some_and(|roles| roles.iter().any(|role| role.as_str() == Some("admin")))
    }

    pub fn sidebar_options(&self) -> SidebarOptions {
        SidebarOptions {
            show_unread: self.pref_bool("sidebarShowUnread", false),
            show_favorites: self.pref_bool("sidebarShowFavorites", true),
            group_by_type: self.pref_bool("sidebarGroupByType", true),
            sort_by_activity: self.pref_str("sidebarSortby", "alphabetical") == "activity",
            room_counter: self.pref_bool("roomCounterSidebar", false),
        }
    }

    pub fn header_context(&self) -> HeaderContext {
        HeaderContext {
            otr_enabled: self.setting_bool("OTR_Enable", true),
            can_mail: self.can("mail-messages"),
            can_prune: self.can("clean-channel-history"),
            can_add_users: self.can("add-user-to-any-c-room")
                || self.can("add-user-to-joined-room"),
            allow_snippets: self.setting_bool("Message_AllowSnippeting", false),
            allow_autotranslate: self.setting_bool("AutoTranslate_Enabled", false)
                && self.can("auto-translate"),
            jitsi: self.setting_bool("Jitsi_Enabled", false),
            jitsi_channels: self.setting_bool("Jitsi_Enable_Channels", false),
            bbb: self.setting_bool("bigbluebutton_Enabled", false),
            bbb_direct: self.setting_bool("bigbluebutton_enable_d", true),
            bbb_private: self.setting_bool("bigbluebutton_enable_p", true),
            bbb_channel: self.setting_bool("bigbluebutton_enable_c", false),
            bbb_live: false,
            livestream: self.setting_bool("Livestream_enabled", false),
            livestream_live: false,
            hide_members: false,
        }
    }

    pub fn room(&self) -> Option<&Room> {
        self.rooms.iter().find(|room| room.id == self.selected)
    }

    /// Mentions, starred, and pinned start again at 50. The snippet tab also
    /// starts `hasMore` true and keeps the dots on a full page, without a
    /// scroll handler. Any other tab clears `hasMore`.
    fn begin_flex_list(&mut self, id: &str) {
        self.flex_limit = zocket_protocol::FLEX_LIST_LIMIT;
        self.flex_has_more =
            zocket_protocol::flex_list_pages(id) || zocket_protocol::snippet_shows_more(id);
        self.flex_loading = false;
        self.flex_gen = self.flex_gen.wrapping_add(1);
    }

    /// `afterLogoutCleanUp` drops `messagebox_*` drafts and open rooms, and the
    /// public settings collection stays (it is not tied to the login token).
    fn clear_user_caches(&mut self) {
        if let Some(flag) = &self.live.oauth_abandon {
            flag.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        self.camera.take();
        self.me = Value::Null;
        self.permissions.clear();
        self.commands.clear();
        self.rooms.clear();
        self.attach = attachments::AttachState::default();
        self.presence.clear();
        self.presence_offset.clear();
        self.presence_ids.clear();
        self.prefs.clear();
        self.pref_edits.clear();
        self.audio_assets = zocket_protocol::builtin_assets();
        self.sound_cache.clear();
        self.dont_ask_selected.clear();
        self.selected.clear();
        self.trail.clear();
        self.nav_silent = false;
        self.messages.clear();
        self.kept.close_all();
        self.history_start = true;
        self.history_more = false;
        self.history_loading = false;
        self.history_unseen = false;
        self.history_next = false;
        self.highlight.clear();
        self.highlight_gen = self.highlight_gen.wrapping_add(1);
        self.history_gen = self.history_gen.wrapping_add(1);
        self.room_roles.clear();
        self.user_roles.clear();
        self.flex.clear();
        self.flex_query.clear();
        self.flex_show_all = false;
        self.search_global = false;
        self.search_global_mode = false;
        self.search_submitted.clear();
        self.search_progress = (0, 0);
        self.search_cursors.clear();
        self.search_selected.clear();
        self.search_older_pending = false;
        self.search_scanned = 0;
        self.search_has_older = false;
        self.search_rooms_total = 0;
        self.search_error.clear();
        self.search_scroll_y = 0.0;
        self.search_restore_token = self.search_restore_token.wrapping_add(1);
        self.search_restore_until = None;
        self.search_focus_until = None;
        self.saved_global_search = None;
        if let Some(cancel) = self.search_cancel.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        self.search_all = None;
        self.search_limit = 0;
        self.search_page_size = 10;
        self.flex_loaded = false;
        self.flex_limit = zocket_protocol::FLEX_LIST_LIMIT;
        self.flex_has_more = false;
        self.flex_loading = false;
        self.flex_gen = self.flex_gen.wrapping_add(1);
        self.flex_messages.clear();
        self.flex_members.clear();
        self.flex_member_total = 0;
        self.member_limit = zocket_protocol::MEMBER_PAGE;
        self.menu_user_id.clear();
        self.jitsi_gen = self.jitsi_gen.wrapping_add(1);
        self.jitsi_started = false;
        self.live = live::LiveView::default();
        self.flex_files.clear();
        self.flex_user.clear();
        self.flex_profile = None;
        self.popover.clear();
        self.filter.clear();
        self.spotlight.clear();
        self.spotlight_body = Value::Null;
        self.spotlight_query.clear();
        self.spotlight_gen = self.spotlight_gen.wrapping_add(1);
        self.spotlight_index = 0;
        self.spotlight_key.clear();
        self.spotlight_loading = false;
        self.avatars.clear();
        self.images.clear();
        self.forced_images.clear();
        self.typing.clear();
        self.typing_out = ComposerTyping::default();
        self.composer_hold = 0;
        self.unread_bar.clear();
        self.tokens.clear();
        self.loaded = false;
        self.target.clear();
        self.unread_hold = None;
        self.editing = None;
        self.edit_saved.clear();
        self.edit_drafts.clear();
        zocket_protocol::drop_messagebox_drafts(&mut self.messagebox);
        if self.persist_hosts {
            hosts::save_drafts(&self.messagebox);
        }
        self.reply = None;
        self.pending_reply = None;
        self.pending_jump = None;
        self.tip_gen = self.tip_gen.wrapping_add(1);
        self.receipt_gen = self.receipt_gen.wrapping_add(1);
        self.receipts = None;
        self.translate_languages.clear();
        self.translate_inverse.clear();
        self.translate_fetching.clear();
        self.translate_wait.clear();
        self.translate_editing = false;
        self.translate_draft.clear();
        self.snippet = None;
        self.snippet_gen = self.snippet_gen.wrapping_add(1);
        self.webdav_accounts.clear();
        self.webdav_accounts_gen = self.webdav_accounts_gen.wrapping_add(1);
        self.webdav_list_gen = self.webdav_list_gen.wrapping_add(1);
        self.webdav_selected.clear();
        self.webdav_picker = None;
        self.webdav_save = None;
        self.confirm = None;
        self.emoji_for.clear();
        self.emoji_query.clear();
        self.emoji_loaded = false;
        self.emoji_gen = self.emoji_gen.wrapping_add(1);
        self.emoji_custom_ready = false;
        self.directory.rows.clear();
        self.directory.query.clear();
        self.directory.loading = false;
        self.directory.total = 0;
        self.directory.gen = self.directory.gen.wrapping_add(1);
        self.create.members.clear();
        self.create.suggestions.clear();
        self.create.exists = None;
        self.create.busy = false;
        self.create.name_gen = self.create.name_gen.wrapping_add(1);
        self.create.user_gen = self.create.user_gen.wrapping_add(1);
        self.invite = view::InviteView::default();
        self.prune = view::PruneView::default();
        self.mail = view::MailView::default();
        self.room_edit = None;
        self.alerts = None;
        self.alerts_saved = None;
        self.toast_room.clear();
        self.toast_message.clear();
        self.toast_gen = self.toast_gen.wrapping_add(1);
        self.rung.clear();
        self.security_busy = false;
        self.otr.clear();
        self.calls.clear();
        self.call_prompt = None;
        rtc::shutdown();
        self.livechat = livechat_ui::LivechatState::default();
        if let Some(mut child) = self.audio_child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        self.audio_path.clear();
        self.audio_started = None;
        if let Some(mut child) = self.play_child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        self.play_path.clear();
        self.play_started = None;
        self.play_secs = 0.0;
        if let Some(player) = self.video_player.take() {
            player.stop();
        }
        self.video_key.clear();
        self.video_paused = false;
        self.video_ended = false;
        self.video_duration = 0.0;
        self.admin = AdminView::new();
        self.popup = popup::Popup::default();
        self.gallery = gallery::Open::default();
        self.resume_gen = self.resume_gen.wrapping_add(1);
        self.upload_queue.clear();
        self.upload_draft = None;
        self.uploads.clear();
    }
}

pub type Shared = Rc<RefCell<State>>;

thread_local! {
    pub(crate) static CONTEXT: RefCell<Option<(slint::Weak<App>, Shared)>> = const { RefCell::new(None) };
    /// Last laid-out y and height of the highlighted row, so a late content height can recenter it.
    static ANCHOR: Cell<(f32, f32)> = const { Cell::new((0.0, 0.0)) };
    /// Control, Command, Shift, Alt. `KeyEvent` in this winit build has no modifiers.
    static KEY_MODS: std::cell::Cell<(bool, bool, bool, bool)> =
        const { std::cell::Cell::new((false, false, false, false)) };
    /// Room-switch draft restore. `restoreText` sets the value without a keyup,
    /// so the `@` / `:` / `/` popup must not open from that write.
    static RESTORING_DRAFT: Cell<bool> = const { Cell::new(false) };
}

fn key_mods() -> (bool, bool, bool, bool) {
    KEY_MODS.with(|mods| mods.get())
}

fn set_key_mods(ctrl: bool, meta: bool, shift: bool, alt: bool) {
    KEY_MODS.with(|mods| mods.set((ctrl, meta, shift, alt)));
}

/// Runs `work` on a worker thread and `done` on the UI thread with its result.
///
/// A panic in `work` is logged and `done` is skipped: there is no `R` to pass.
/// A panic in `done` is logged and shown as a notice. The `CONTEXT` borrow is
/// dropped before `done` runs, because `done` may call `background` again and
/// would otherwise re-enter the same `RefCell`.
pub fn background<R: Send + 'static>(
    work: impl FnOnce() -> R + Send + 'static,
    done: fn(&App, &Shared, R),
) {
    background_prio(jobs::Priority::Visible, work, done)
}

pub fn background_prio<R: Send + 'static>(
    priority: jobs::Priority,
    work: impl FnOnce() -> R + Send + 'static,
    done: fn(&App, &Shared, R),
) {
    jobs::submit(priority, move || {
        let value = match catch_unwind(AssertUnwindSafe(work)) {
            Ok(value) => value,
            Err(payload) => {
                eprintln!(
                    "zocket: background work panicked: {}",
                    panic_payload(payload.as_ref())
                );
                return;
            }
        };
        let _ = slint::invoke_from_event_loop(move || {
            let upgraded = CONTEXT.with(|context| {
                context
                    .borrow()
                    .as_ref()
                    .map(|(weak, state)| (weak.clone(), state.clone()))
            });
            let Some((weak, state)) = upgraded else {
                return;
            };
            let Some(ui) = weak.upgrade() else {
                return;
            };
            if let Err(payload) = catch_unwind(AssertUnwindSafe(|| done(&ui, &state, value))) {
                eprintln!(
                    "zocket: background completion panicked: {}",
                    panic_payload(payload.as_ref())
                );
                notice(&ui, INTERNAL_ERROR);
            }
        });
    });
}

pub fn post_ui(f: impl FnOnce(&App,&Shared)+Send+'static){ let _=slint::invoke_from_event_loop(move||{ let c=CONTEXT.with(|c|c.borrow().as_ref().map(|(w,s)|(w.clone(),s.clone()))); if let Some((w,st))=c { if let Some(ui)=w.upgrade(){ f(&ui,&st); } } }); }
pub fn session(state: &Shared) -> Option<Arc<Rc0743Session>> {
    state.borrow().session.clone()
}

/// Holds `composer_hold` across a programmatic composer write.
///
/// Edit load, emoji insert, reply, and the formatting buttons set the field
/// without a `keyup`. 0.74.3 only publishes typing from `keyup`.
#[must_use = "dropping the guard immediately releases composer_hold"]
pub struct ComposerHold<'a> {
    state: &'a Shared,
}

impl Drop for ComposerHold<'_> {
    fn drop(&mut self) {
        let mut st = self.state.borrow_mut();
        st.composer_hold = st.composer_hold.saturating_sub(1);
    }
}

pub fn hold_composer(state: &Shared) -> ComposerHold<'_> {
    state.borrow_mut().composer_hold += 1;
    ComposerHold { state }
}

/// `applyMd` writes the composer without a `keyup`, so typing stays quiet.
fn write_markdown(ui: &App, state: &Shared, pattern: &str, text: &str, anchor: i32, caret: i32) {
    let _hold = hold_composer(state);
    let edit = compose::apply_markdown(text, anchor, caret, pattern);
    ui.invoke_format_composer(edit.text.into(), edit.anchor, edit.focus);
}

fn typing_shown(state: &Shared) -> String {
    let st = state.borrow();
    shown_name(
        st.setting_bool("UI_Use_Real_Name", false),
        &st.my_username(),
        &st.my_real_name(),
    )
}

fn publish_typing(state: &Shared, notices: Vec<zocket_protocol::TypingNotice>) {
    if notices.is_empty() {
        return;
    }
    let Some(session) = session(state) else {
        return;
    };
    let shown = typing_shown(state);
    for notice in notices {
        session.notify_typing(&notice.room_id, &shown, notice.typing);
    }
}

fn note_composer(state: &Shared, text: &str, composing: bool) {
    let (room, quiet) = {
        let st = state.borrow();
        (st.selected.clone(), st.composer_hold > 0)
    };
    // `saveTextMessageBox` writes `messagebox_${rid}`. The committed text is
    // stored; a live IME preedit is not part of `text` and is not rewritten.
    // 0.74.3 debounces the localStorage write and keeps one textarea per open
    // room. This client has one field, so the map is the text that field last
    // held for the room.
    {
        let mut st = state.borrow_mut();
        let before = st.messagebox.clone();
        zocket_protocol::store_messagebox(&mut st.messagebox, &room, text);
        if st.persist_hosts && st.messagebox != before {
            hosts::save_drafts(&st.messagebox);
        }
    }
    let notices = state.borrow_mut().typing_out.edited(
        std::time::Instant::now(),
        &room,
        text,
        composing,
        quiet,
    );
    publish_typing(state, notices);
}

fn stop_typing_now(state: &Shared) {
    let room = state.borrow().selected.clone();
    let notices = state.borrow_mut().typing_out.stop(&room);
    publish_typing(state, notices);
}

fn leave_typing(state: &Shared, room_id: &str) {
    let notices = state.borrow_mut().typing_out.leave_room(room_id);
    publish_typing(state, notices);
}

fn main() -> Result<(), slint::PlatformError> {
    let started = std::time::Instant::now();
    let args: Vec<String> = std::env::args().collect();
    let flag = |name: &str| args.iter().any(|arg| arg == name);
    let value = |name: &str| {
        args.windows(2)
            .find(|pair| pair[0] == name)
            .map(|pair| pair[1].clone())
    };
    if flag("--mcp") { extapi::run_mcp(); return Ok(()); }
    if let Some(dir) = value("--render-icons") {
        return render_icons(&dir);
    }
    // One instance only: a second launch wakes the running window
    // (tray-hidden or minimized) and exits. Harness modes are exempt so
    // screen scripts can run beside a live instance.
    let harness = flag("--screen") || flag("--check") || flag("--bench");
    if !harness && !single::acquire() {
        return Ok(());
    }
    // Before the window exists, so Japanese fallbacks are in the collection
    // the first layout shapes with. The family string is applied once `ui` exists.
    let body_font = fonts::install();
    let server = value("--server").unwrap_or_else(|| "http://127.0.0.1:3000".into());
    let user = value("--user").unwrap_or_default();
    let pass = value("--pass").unwrap_or_default();

    let ui = App::new()?;
    let tray = ZocketTray::new()?;
    present::install(&ui, tray);
    single::listen(&ui);
    let close_ui = ui.as_weak();
    ui.window().on_close_requested(move || {
        let Some(ui) = close_ui.upgrade() else {
            return slint::CloseRequestResponse::HideWindow;
        };
        let caught = catch_unwind(AssertUnwindSafe(|| {
            // `mainWindow.js`: a visible tray hides on close. Without it, Windows
            // minimizes and Linux quits. File > Quit and the tray Quit item quit.
            match present::close_choice(ui.get_show_tray()) {
                zocket_protocol::CloseAction::Hide => {
                    present::mark_hidden();
                    present::refresh_words(&ui);
                    slint::CloseRequestResponse::HideWindow
                }
                zocket_protocol::CloseAction::Minimize => {
                    ui.window().set_minimized(true);
                    slint::CloseRequestResponse::KeepWindowShown
                }
                zocket_protocol::CloseAction::Quit => {
                    let _ = slint::quit_event_loop();
                    slint::CloseRequestResponse::HideWindow
                }
            }
        }));
        match caught {
            Ok(response) => response,
            Err(payload) => {
                eprintln!(
                    "zocket: on_close_requested panicked: {}",
                    panic_payload(payload.as_ref())
                );
                // Hide is the fallback already used when the window is gone.
                // KeepWindowShown would ignore the close after a panic.
                slint::CloseRequestResponse::HideWindow
            }
        }
    });
    let lang = i18n::DEFAULT_LANGUAGE.to_string();
    // Pure callbacks run during layout. A notice would touch the tree from
    // inside the lookup, so a panic only logs and returns a safe string.
    ui.global::<T>().on_lookup(|key, lang| {
        let caught = catch_unwind(AssertUnwindSafe(|| -> slint::SharedString {
            i18n::plain(
                &i18n::shell(&lang, &key).unwrap_or_else(|| i18n::t(&lang, &key)),
            )
            .into()
        }));
        match caught {
            Ok(text) => text,
            Err(payload) => {
                eprintln!(
                    "zocket: T.on_lookup panicked: {}",
                    panic_payload(payload.as_ref())
                );
                key
            }
        }
    });
    ui.global::<T>().on_fill(|lang, key, name, value| {
        let caught = catch_unwind(AssertUnwindSafe(|| -> slint::SharedString {
            i18n::plain(&i18n::tf(&lang, &key, &[(&name, &value)])).into()
        }));
        match caught {
            Ok(text) => text,
            Err(payload) => {
                eprintln!(
                    "zocket: T.on_fill panicked: {}",
                    panic_payload(payload.as_ref())
                );
                slint::SharedString::default()
            }
        }
    });
    ui.global::<T>().set_lang(lang.clone().into());
    present::refresh_words(&ui);
    ui.global::<Theme>().set_font(body_font.into());
    ui.global::<Theme>()
        .set_font_size(fonts::load_choice().size as f32);
    ui.set_server_url(server.clone().into());
    ui.set_server_menu_title(format!("zocket - {server}").into());
    if flag("--no-menu-bar") {
        ui.set_show_menu_bar(false);
    }
    if let Some(size) = value("--size") {
        if let Some((w, h)) = size.split_once('x') {
            if let (Ok(w), Ok(h)) = (w.parse::<f32>(), h.parse::<f32>()) {
                ui.window().set_size(slint::LogicalSize::new(w, h));
            }
        }
    }

    let state: Shared = Rc::new(RefCell::new(State::new(server.clone(), lang)));
    CONTEXT.with(|context| *context.borrow_mut() = Some((ui.as_weak(), state.clone())));
    if let (Some(screen), Some(path)) = (value("--screen"), value("--snapshot")) {
        state.borrow_mut().screen_script = Some((screen, path));
    }
    // Screen scripts and `--user` keep the CLI server. A normal launch uses the
    // saved list, or the add-server page when that list is empty.
    let manual = state.borrow().screen_script.is_none()
        && !flag("--check")
        && !flag("--bench")
        && user.is_empty();
    // First launch only: pull the server list (and any resumable
    // session) out of the official Rocket.Chat client. An existing
    // zocket config is never overwritten; see import_official.
    let mut imported = None;
    if manual || std::env::var_os("ZOCKET_CONFIG").is_some() {
        let mut st = state.borrow_mut();
        st.persist_hosts = true;
        st.hosts = hosts::Book::load();
        if value("--server").is_none() {
            imported = import_official::import_first_run(&mut st.hosts);
        }
        if value("--server").is_none() {
            if let Some(active) = preferred_host(&st.hosts) {
                st.server = active.clone();
                st.hosts.active = active;
            } else {
                st.server.clear();
            }
        } else if !st.server.is_empty() {
            st.hosts.active = st.server.clone();
        }
        if !st.hosts.user_language.is_empty() {
            // Kept for the future settings choice; the UI stays Japanese.
            st.user_language = i18n::filter_language(&st.hosts.user_language);
        }
        let server = st.server.clone();
        st.desktop_permission = stored_desktop_permission(&st.hosts, &server);
    }
    // `notice` clears itself after a few seconds, so the same text also goes
    // to stderr where it can still be found after the toast is gone.
    if manual {
        let load_error = state.borrow().hosts.load_error.clone();
        if !load_error.is_empty() {
            eprintln!("zocket: {load_error}");
            notice(&ui, load_error);
        }
    }
    ui.global::<T>()
        .set_lang(state.borrow().lang.clone().into());
    present::refresh_words(&ui);
    {
        let server_now = state.borrow().server.clone();
        ui.set_server_url(server_now.clone().into());
        ui.set_about_version(update::display_version().into());
        ui.set_about_auto(state.borrow().hosts.check_on_start);
        if !flag("--no-menu-bar") {
            ui.set_show_menu_bar(state.borrow().hosts.menu_bar_visible);
        }
        if manual {
            // Restore tray visibility, window geometry, zoom and drafts.
            ui.set_show_tray(state.borrow().hosts.tray_visible);
            ui.set_show_on_unread(state.borrow().hosts.show_on_unread);
            ui.set_flex_panel_width(state.borrow().hosts.flex_width.max(400.0));
            present::set_visible(state.borrow().hosts.tray_visible);
            {
                let mut st = state.borrow_mut();
                st.messagebox = hosts::load_drafts();
                st.zoom_level = st.hosts.zoom_level;
                st.video_volume = st.hosts.video_volume.clamp(0.0, 1.0);
                if !st.hosts.attach_kind.is_empty() {
                    st.attach.kind = st.hosts.attach_kind.clone();
                }
                st.attach.room = st.hosts.attach_room.clone();
            }
            if value("--size").is_none() {
                let (x, y, w, h, max) = {
                    let st = state.borrow();
                    (
                        st.hosts.window_x,
                        st.hosts.window_y,
                        st.hosts.window_w,
                        st.hosts.window_h,
                        st.hosts.window_maximized,
                    )
                };
                if w >= 640.0 && h >= 480.0 {
                    ui.window()
                        .set_size(slint::LogicalSize::new(w, h));
                    use slint::winit_030::WinitWindowAccessor;
                    let _ = ui.window().with_winit_window(|window| {
                        window.set_outer_position(slint::winit_030::winit::dpi::LogicalPosition::new(x as f64, y as f64));
                        if max {
                            window.set_maximized(true);
                        }
                    });
                }
            }
        }
        if let Some(logo) = bundled_logo() {
            ui.set_shell_logo(logo);
        }
        if manual && value("--server").is_none() && server_now.is_empty() {
            ui.set_screen("add-server".into());
        } else if manual {
            ui.set_ask_server(false);
            if let Some(host) = state
                .borrow()
                .hosts
                .hosts
                .iter()
                .find(|host| host.url == server_now)
                .cloned()
            {
                if !host.username.is_empty() {
                    ui.set_username_field(host.username.clone().into());
                }
                ui.set_password_field("".into());
            }
        }
    }
    view::servers(&ui, &state);
    load_branding(&ui, &state);
    wire(&ui, &state);
    if manual {
        // Phase 4: update check waits past first paint / login.
        let weak = ui.as_weak();
        let shared = state.clone();
        slint::Timer::single_shot(std::time::Duration::from_secs(5), move || {
            if let Some(ui) = weak.upgrade() {
                maybe_check_updates(&ui, &shared);
            }
        });
    }
    {
        let mut entries = schedule::load();
        let now = now_secs();
        if schedule::mark_missed(&mut entries, now) > 0 {
            schedule::save(&entries);
        }
        state.borrow_mut().scheduled = entries;
        state.borrow_mut().presence_plan = presence_sched::load();
        paint_schedule(&ui, &state);
        {
            let mut entries = reminders::load();
            let missed = reminders::mark_missed(&mut entries, now);
            if !missed.is_empty() {
                reminders::save(&entries);
            }
            state.borrow_mut().reminders = entries;
            state.borrow_mut().announce_hidden = announce::load_hidden();
            paint_reminders(&ui, &state);
            if !missed.is_empty() {
                // Missed while closed: announce once on startup. The
                // persisted `due` status keeps this from repeating.
                let weak = ui.as_weak();
                let shared = state.clone();
                slint::Timer::single_shot(std::time::Duration::from_secs(3), move || {
                    if let Some(ui) = weak.upgrade() {
                        let first = &missed[0];
                        let body = if missed.len() == 1 {
                            format!("{} ・ {}", first.room_label, first.text)
                        } else {
                            format!("{}件のリマインドが期限を過ぎています", missed.len())
                        };
                        present::show_reminder_entry(&ui, &shared, first, &body);
                    }
                });
            }
        }
        let weak = ui.as_weak();
        let shared = state.clone();
        let timer = slint::Timer::default();
        timer.start(
            slint::TimerMode::Repeated,
            std::time::Duration::from_secs(5),
            move || {
                if let Some(ui) = weak.upgrade() {
                    tick_schedule(&ui, &shared);
                    tick_presence(&ui, &shared);
                    tick_reminders(&ui, &shared);
                }
            },
        );
        Box::leak(Box::new(timer));
    }

    let script = state.borrow().screen_script.clone();
    let logged_out = script
        .as_ref()
        .map(|(screen, _)| matches!(screen.as_str(), "login" | "register" | "forgot-password"))
        .unwrap_or(false);
    if !user.is_empty() && !logged_out {
        ui.set_username_field(user.clone().into());
        ui.set_password_field(pass.clone().into());
        ui.set_ask_server(false);
        start_login(&ui, &state);
    } else if manual && script.is_none() {
        let (server, username, kind, blob) = {
            let st = state.borrow();
            let host = st.hosts.hosts.iter().find(|host| host.url == st.server);
            (
                st.server.clone(),
                host.map(|host| host.username.clone()).unwrap_or_default(),
                host.map(|host| host.token_kind.clone()).unwrap_or_default(),
                host.map(|host| host.token_blob.clone()).unwrap_or_default(),
            )
        };
        if let Some(token) = secret::open(&kind, &blob) {
            begin_resume(&ui, &state, server, username, token);
        } else if !server.is_empty() {
            begin_iframe_login(
                &state,
                zocket_protocol::IframeMoment::Startup {
                    stored_login_token: false,
                },
            );
        }
    }
    if let Some((screen, _)) = script {
        ui.set_ask_server(false);
        ui.set_login_mode(match screen.as_str() {
            "register" => "register".into(),
            "forgot-password" => "forgot".into(),
            _ => "login".into(),
        });
        screens::arm(&ui, &state);
    }
    prepare_login_language(&ui, &state);
    if let Some(imported) = imported {
        // Shown after the resume above starts, so it stays up over the
        // login card and the main screen alike.
        let lang = state.borrow().lang.clone();
        let key = if imported.sessions > 0 {
            "shell.imported-session"
        } else {
            "shell.imported-servers"
        };
        if let Some(text) = i18n::shell(&lang, key) {
            notice_for(&ui, text, 8);
        }
    }
    if flag("--check") {
        arm_check(&ui, &state);
    }
    if flag("--bench") {
        arm_bench(&ui, started);
    }
    install_window_keys(&ui, &state);
    if manual && state.borrow().zoom_level.abs() > 0.001 {
        apply_zoom(&ui, &state);
    }

    let weak = ui.as_weak();
    let poller = state.clone();
    let timer = slint::Timer::default();
    timer.start(
        slint::TimerMode::Repeated,
        std::time::Duration::from_millis(100),
        move || {
            if let Some(ui) = weak.upgrade() {
                guarded(&ui, "poll", || {
                    poll(&ui, &poller);
                    call::tick(&ui, &poller);
                    away::tick(&ui, &poller);
                    upload::tick(&ui, &poller);
                    dropfile::sync(&ui, &poller);
                    location::ensure_watch(&poller);
                    vrec::tick(&ui, &poller);
                    bcast::tick(&ui, &poller);
                    view::reflow(&ui, &poller);
                    if ui.get_lightbox_open() {
                        paint_lightbox(&ui, &poller);
                    }
                });
            }
        },
    );
    // Video frames advance faster than the 100ms poll; a dedicated
    // ~30fps tick pulls the newest Media Foundation frame (no-op when
    // no video session is active).
    let weak = ui.as_weak();
    let video_state = state.clone();
    let video_timer = slint::Timer::default();
    video_timer.start(
        slint::TimerMode::Repeated,
        std::time::Duration::from_millis(33),
        move || {
            if let Some(ui) = weak.upgrade() {
                guarded(&ui, "video", || record::video_tick(&ui, &video_state));
            }
        },
    );
    let result = ui.run();
    video_timer.stop();
    if let Some(player) = state.borrow_mut().video_player.take() {
        player.stop();
    }
    timer.stop();
    rtc::shutdown();
    vrec::release(&state);
    bcast::release(&state);
    // Images and the session must go while the window still exists; on Windows a
    // thread-local holding them aborts the process when it is torn down at exit.
    CONTEXT.with(|context| context.borrow_mut().take());
    if let Some(session) = state.borrow_mut().session.take() {
        session.shutdown();
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    state.borrow_mut().avatars.clear();
    state.borrow_mut().images.clear();
    result
}

/// The window just gained focus: whatever unread the open room collected
/// while it was unfocused has now been seen. Without this the badge and the
/// unread bar stayed until the next subscription change or room switch,
/// because the auto-read on subscription changes requires focus at arrival
/// time. A room the user explicitly marked unread (`unread_hold`) is left.
fn mark_open_room_read(ui: &App, state: &Shared) {
    let id = {
        let st = state.borrow();
        if st.selected.is_empty()
            || view::suppress_auto_read(st.unread_hold.as_deref(), &st.selected)
        {
            return;
        }
        let Some(room) = st.rooms.iter().find(|room| room.id == st.selected) else {
            return;
        };
        if room.unread == 0 && !room.alert && st.unread_bar.is_empty() {
            return;
        }
        st.selected.clone()
    };
    if let Some(session) = session(state) {
        session.mark_read(&id);
    }
    {
        let mut st = state.borrow_mut();
        if let Some(room) = st.rooms.iter_mut().find(|room| room.id == id) {
            mark_room_read(room);
        }
        st.unread_bar.clear();
    }
    ui.set_unread_bar("".into());
    view::sidebar(ui, state);
}

fn install_window_keys(ui: &App, state: &Shared) {
    use slint::winit_030::{winit, EventResult, WinitWindowAccessor};
    let weak = ui.as_weak();
    let shared = state.clone();
    let alt_alone = std::rc::Rc::new(std::cell::Cell::new(false));
    ui.window().on_winit_window_event(move |_window, event| {
        let Some(ui) = weak.upgrade() else {
            return EventResult::Propagate;
        };
        match event {
            winit::event::WindowEvent::ModifiersChanged(modifiers) => {
                let state = modifiers.state();
                let held = state.control_key();
                set_key_mods(held, state.super_key(), state.shift_key(), state.alt_key());
                if ui.get_ctrl_held() != held {
                    ui.set_ctrl_held(held);
                    view::servers(&ui, &shared);
                }
            }
            winit::event::WindowEvent::CursorMoved { position, .. } => {
                let scale = ui.window().scale_factor();
                away::note_activity();
                dropfile::move_cursor(
                    &ui,
                    &shared,
                    position.x as f32 / scale,
                    position.y as f32 / scale,
                );
            }
            winit::event::WindowEvent::MouseInput { state, button, .. } => {
                use winit::event::{ElementState, MouseButton};
                if *state == ElementState::Pressed && *button == MouseButton::Left {
                    away::note_activity();
                    maybe_hide_flex(&ui, &shared);
                }
            }
            winit::event::WindowEvent::Touch(_) => away::note_activity(),
            winit::event::WindowEvent::HoveredFile(_) => dropfile::hover(&ui, &shared),
            winit::event::WindowEvent::HoveredFileCancelled => dropfile::cancel(&ui),
            winit::event::WindowEvent::DroppedFile(path) => {
                dropfile::dropped(&ui, &shared, path.clone());
            }
            winit::event::WindowEvent::Resized(_) | winit::event::WindowEvent::Moved(_) => {
                save_window_geometry(&ui, &shared);
            }
            winit::event::WindowEvent::Focused(true) => {
                away::note_activity();
                mark_open_room_read(&ui, &shared);
            }
            winit::event::WindowEvent::Focused(false) => {
                set_key_mods(false, false, false, false);
                if ui.get_ctrl_held() {
                    ui.set_ctrl_held(false);
                    view::servers(&ui, &shared);
                }
            }
            winit::event::WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                let os = (*scale_factor as f32).max(0.0);
                if os > 0.0 {
                    shared.borrow_mut().os_scale = os;
                }
                if shared.borrow().zoom_level.abs() > 0.001 {
                    apply_zoom(&ui, &shared);
                    return EventResult::PreventDefault;
                }
            }
            winit::event::WindowEvent::Ime(ime) => {
                use winit::event::Ime;
                let composing = matches!(ime, Ime::Preedit(text, _) if !text.is_empty());
                ui.global::<InputFocus>().set_composing(composing);
            }
            winit::event::WindowEvent::KeyboardInput { event, .. } => {
                use winit::event::ElementState;
                use winit::keyboard::{Key, NamedKey};
                if event.state == ElementState::Pressed {
                    away::note_activity();
                }
                if event.state != ElementState::Pressed || event.repeat {
                    if event.state == ElementState::Released {
                        let (mut ctrl, mut meta, mut shift, mut alt) = key_mods();
                        match &event.logical_key {
                            Key::Named(NamedKey::Alt) if alt_alone.get() => {
                                alt_alone.set(false);
                                ui.set_show_menu_bar(!ui.get_show_menu_bar());
                                alt = false;
                            }
                            Key::Named(NamedKey::Control) => {
                                ctrl = false;
                                ui.set_ctrl_held(false);
                                view::servers(&ui, &shared);
                            }
                            Key::Named(NamedKey::Super) => meta = false,
                            Key::Named(NamedKey::Shift) => shift = false,
                            Key::Named(NamedKey::Alt) => alt = false,
                            _ => {}
                        }
                        set_key_mods(ctrl, meta, shift, alt);
                    }
                    return EventResult::Propagate;
                }
                if matches!(
                    event.logical_key,
                    Key::Named(NamedKey::Control)
                        | Key::Named(NamedKey::Super)
                        | Key::Named(NamedKey::Shift)
                        | Key::Named(NamedKey::Alt)
                ) {
                    let (mut ctrl, mut meta, mut shift, mut alt) = key_mods();
                    match &event.logical_key {
                        Key::Named(NamedKey::Control) => {
                            ctrl = true;
                            ui.set_ctrl_held(true);
                            view::servers(&ui, &shared);
                        }
                        Key::Named(NamedKey::Super) => meta = true,
                        Key::Named(NamedKey::Shift) => shift = true,
                        Key::Named(NamedKey::Alt) => {
                            alt = true;
                            let (ctrl, meta, shift, _) = key_mods();
                            alt_alone.set(!ctrl && !meta && !shift);
                        }
                        _ => {}
                    }
                    set_key_mods(ctrl, meta, shift, alt);
                    return EventResult::Propagate;
                }
                alt_alone.set(false);
                let (ctrl, meta, shift, alt) = key_mods();
                let composing = ui.global::<InputFocus>().get_composing();
                if ui.get_vrec_open()
                    && matches!(event.logical_key, Key::Named(NamedKey::Escape))
                    && !composing
                {
                    vrec::discard(&ui, &shared);
                    return EventResult::PreventDefault;
                }
                if webdav_dialog_open(&ui)
                    && matches!(event.logical_key, Key::Named(NamedKey::Escape))
                    && !composing
                {
                    close_webdav_dialogs(&ui, &shared);
                    return EventResult::PreventDefault;
                }
                if ui.get_lightbox_open() {
                    let plain_zoom = !ctrl && !meta && !ui.get_ctrl_held();
                    let handled = match &event.logical_key {
                        Key::Named(NamedKey::Escape) => {
                            close_lightbox(&ui, &shared);
                            true
                        }
                        Key::Named(NamedKey::ArrowLeft) if !alt => {
                            step_lightbox(&ui, &shared, -1);
                            true
                        }
                        Key::Named(NamedKey::ArrowRight) if !alt => {
                            step_lightbox(&ui, &shared, 1);
                            true
                        }
                        Key::Character(text) if plain_zoom && (text == "+" || text == "=") => {
                            let zoom = shared.borrow().gallery.geom.zoom;
                            lightbox_zoom(&ui, &shared, gallery::clamp_zoom(zoom) * 1.25, None);
                            true
                        }
                        Key::Character(text) if plain_zoom && (text == "-" || text == "_") => {
                            let zoom = shared.borrow().gallery.geom.zoom;
                            lightbox_zoom(&ui, &shared, gallery::clamp_zoom(zoom) / 1.25, None);
                            true
                        }
                        _ => false,
                    };
                    if handled {
                        return EventResult::PreventDefault;
                    }
                }
                let key = match &event.logical_key {
                    Key::Named(NamedKey::Escape) => "Escape",
                    Key::Named(NamedKey::ArrowLeft) => "ArrowLeft",
                    Key::Named(NamedKey::ArrowRight) => "ArrowRight",
                    Key::Character(text) => text.as_str(),
                    _ => "",
                };
                if let Some(command) = shell::shell_command(
                    key,
                    ctrl || ui.get_ctrl_held(),
                    alt,
                    meta,
                    shift,
                    composing,
                    cfg!(target_os = "macos"),
                ) {
                    run_shell_command(&ui, &shared, command);
                    return EventResult::PreventDefault;
                }
                if !ui.get_lightbox_open() {
                    if !key.is_empty()
                        && !matches!(ui.get_screen().as_str(), "login" | "add-server")
                        && !ui.get_modal_open()
                    {
                        let editing = shared.borrow().editing.is_some();
                        match shortcut::app_shortcut(
                            key,
                            ctrl || ui.get_ctrl_held(),
                            meta,
                            shift,
                            composing,
                            editing,
                        ) {
                            shortcut::AppShortcut::Spotlight => {
                                open_spotlight(&ui, &shared);
                                return EventResult::PreventDefault;
                            }
                            shortcut::AppShortcut::RoomSearch => {
                                // Already open: Ctrl+F must not toggle it shut.
                                if ui.get_room_open() {
                                    if shared.borrow().flex != "rocket-search" {
                                        open_flex(&ui, &shared, "rocket-search".into());
                                    }
                                } else {
                                    open_spotlight(&ui, &shared);
                                }
                                return EventResult::PreventDefault;
                            }
                            shortcut::AppShortcut::MarkAllRead => {
                                if ask_mark_all_read(&ui, &shared) {
                                    if ui.get_searching() {
                                        close_search(&ui, &shared, true);
                                    }
                                    return EventResult::PreventDefault;
                                }
                            }
                            shortcut::AppShortcut::Pass => {}
                        }
                    }
                    if search_typing(&ui, &shared, event, ctrl, meta, alt, composing) {
                        return EventResult::PreventDefault;
                    }
                    if let Some(action) = composer_focus_action(&ui, event) {
                        match action {
                            shortcut::TypeToFocus::FocusComposer => {
                                ui.set_popover_open(false);
                                ui.invoke_focus_composer();
                                return EventResult::PreventDefault;
                            }
                            shortcut::TypeToFocus::ClosePopover => {
                                ui.set_popover_open(false);
                            }
                            shortcut::TypeToFocus::Pass => {}
                        }
                    }
                }
                let ctrl = ui.get_ctrl_held();
                let is_c = matches!(&event.logical_key, Key::Character(text) if text.eq_ignore_ascii_case("c"));
                if ctrl
                    && is_c
                    && !composing
                    && !ui.get_lightbox_open()
                    && paste::copy_body_allowed(
                        current_focus(&ui),
                        ui.get_composer_selection_empty(),
                    )
                    && copy_body_selection(&shared)
                {
                    return EventResult::PreventDefault;
                }
                let is_v = matches!(&event.logical_key, Key::Character(text) if text.eq_ignore_ascii_case("v"));
                if ctrl && is_v && !ui.get_lightbox_open() {
                    let focus = current_focus(&ui);
                    match focus {
                        paste::FocusOwner::None => {
                            apply_paste(&ui, &shared, focus);
                            return EventResult::PreventDefault;
                        }
                        paste::FocusOwner::Composer => {
                            let clip = clipboard_contents();
                            if matches!(clip.kind(), paste::ClipKind::Image) {
                                apply_paste(&ui, &shared, focus);
                                return EventResult::PreventDefault;
                            }
                        }
                        paste::FocusOwner::Field => {}
                    }
                }
            }
            _ => {}
        }
        EventResult::Propagate
    });
}

fn render_icons(dir: &str) -> Result<(), slint::PlatformError> {
    let rendered = icons::render_all(Some(std::path::Path::new(dir)), 64)
        .map_err(slint::PlatformError::Other)?;
    let blank: Vec<&str> = rendered
        .iter()
        .filter(|icon| icon.visible && icon.inked == 0)
        .map(|icon| icon.name)
        .collect();
    for icon in &rendered {
        println!("{} {}", icon.name, icon.inked);
    }
    if blank.is_empty() {
        println!("ICONS ok {} written to {dir}", rendered.len());
        Ok(())
    } else {
        eprintln!("ICONS fail: blank {blank:?}");
        std::process::exit(1);
    }
}

/// The bundled zocket mark for the add-server, About, login, and sidebar logos.
pub(crate) fn bundled_logo() -> Option<slint::Image> {
    let image = image::load_from_memory(include_bytes!("../icons/zet-app-256.png"))
        .ok()?
        .into_rgba8();
    let buffer = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(
        image.as_raw(),
        image.width(),
        image.height(),
    );
    Some(slint::Image::from_rgba8(buffer))
}

/// The login card always shows the bundled zocket mark, never the
/// server's Rocket.Chat logo. The server rail uses monograms for the
/// same reason.
fn load_branding(ui: &App, _state: &Shared) {
    if let Some(logo) = bundled_logo() {
        ui.set_login_logo(logo);
    }
}

pub fn notice(ui: &App, text: impl Into<slint::SharedString>) {
    notice_for(ui, text, 4);
}

pub fn notice_for(ui: &App, text: impl Into<slint::SharedString>, secs: u64) {
    ui.set_app_notice(text.into());
    let weak = ui.as_weak();
    slint::Timer::single_shot(std::time::Duration::from_secs(secs), move || {
        if let Some(ui) = weak.upgrade() {
            ui.set_app_notice("".into());
        }
    });
}

/// Shown when a callback panics. One English sentence; the payload stays on stderr.
const INTERNAL_ERROR: &str = "An internal error occurred. Details were written to the log.";

/// Runs `f` and keeps a panic inside one callback from aborting the process.
///
/// Release builds stay on unwind so `catch_unwind` can see it. The closure is
/// not required to be `'static`: it may borrow the `App` for this call only.
pub(crate) fn guarded(ui: &App, what: &str, f: impl FnOnce()) {
    if let Err(payload) = catch_unwind(AssertUnwindSafe(|| perf::measure(what, f))) {
        eprintln!(
            "zocket: {what} panicked: {}",
            panic_payload(payload.as_ref())
        );
        notice(ui, INTERNAL_ERROR);
    }
}

fn panic_payload(payload: &(dyn std::any::Any + Send)) -> String {
    if let Some(message) = payload.downcast_ref::<&str>() {
        (*message).to_string()
    } else if let Some(message) = payload.downcast_ref::<String>() {
        message.clone()
    } else {
        "unknown panic".into()
    }
}

macro_rules! on {
    ($ui:expr, $state:expr, $setter:ident, |$app:ident, $st:ident $(, $arg:ident)*| $body:block) => {{
        let weak = $ui.as_weak();
        let shared = $state.clone();
        $ui.$setter(move |$($arg),*| {
            let Some($app) = weak.upgrade() else { return };
            let $st = &shared;
            // Not `move`: `$app` is borrowed here and inside `$body`. An
            // argument the body moves is still captured by move (Rust 2021).
            // `return` leaves this closure, which is the rest of the callback.
            crate::guarded(&$app, stringify!($setter), || $body);
        });
    }};
}

fn wire(ui: &App, state: &Shared) {
    {
        let weak = ui.as_weak();
        let shared = state.clone();
        ui.on_composer_key(
            move |key, shift, control, alt, meta, composing, caret, anchor| {
                let Some(app) = weak.upgrade() else {
                    return 0;
                };
                let caught = catch_unwind(AssertUnwindSafe(|| {
                    if !composing {
                        if let Some(command) = compose::format_shortcut(
                            key.as_str(),
                            control,
                            meta,
                            cfg!(target_os = "macos"),
                        ) {
                            let parser = shared.borrow().setting_str("Markdown_Parser", "original");
                            if let Some(pattern) = compose::pattern_for_command(&parser, command) {
                                let text = app.get_composer_text().to_string();
                                write_markdown(&app, &shared, pattern, &text, anchor, caret);
                                return 2;
                            }
                        }
                    }
                    let text_len = app.get_composer_text().len() as i32;
                    let selection_end = caret.max(anchor);
                    let (editing, popup_open) = {
                        let st = shared.borrow();
                        (st.editing.is_some(), st.popup.open)
                    };
                    match editmsg::arrow(
                        key.as_str(),
                        shift,
                        alt,
                        composing,
                        selection_end,
                        text_len,
                        editing,
                        popup_open,
                    ) {
                        editmsg::Arrow::Pass => popup::on_key(
                            &app,
                            &shared,
                            key.as_str(),
                            compose::Modifiers {
                                shift,
                                control,
                                alt,
                                meta,
                            },
                            composing,
                        ),
                        editmsg::Arrow::Swallow => 2,
                        editmsg::Arrow::Older => {
                            step_edit(&app, &shared, true);
                            2
                        }
                        editmsg::Arrow::Newer => {
                            step_edit(&app, &shared, false);
                            2
                        }
                        editmsg::Arrow::JumpStart => {
                            app.invoke_select_composer(0, 0);
                            2
                        }
                        editmsg::Arrow::JumpEnd => {
                            app.invoke_select_composer(text_len, text_len);
                            2
                        }
                        editmsg::Arrow::OlderThenStart => {
                            step_edit(&app, &shared, true);
                            app.invoke_select_composer(0, 0);
                            2
                        }
                        editmsg::Arrow::NewerThenEnd => {
                            step_edit(&app, &shared, false);
                            let len = app.get_composer_text().len() as i32;
                            app.invoke_select_composer(len, len);
                            2
                        }
                    }
                }));
                match caught {
                    Ok(code) => code,
                    Err(payload) => {
                        eprintln!(
                            "zocket: on_composer_key panicked: {}",
                            panic_payload(payload.as_ref())
                        );
                        notice(&app, INTERNAL_ERROR);
                        0
                    }
                }
            },
        );
    }
    on!(
        ui,
        state,
        on_composer_edited,
        |ui, state, text, caret, composing| {
            let restoring = RESTORING_DRAFT.with(|flag| flag.get());
            if !restoring {
                popup::edited(&ui, state, text.to_string(), caret, composing);
            }
            note_composer(state, text.as_str(), composing);
        }
    );
    on!(ui, state, on_popup_pick, |ui, state, index| {
        popup::pick(&ui, state, index);
    });
    on!(ui, state, on_popup_hover, |ui, state, index| {
        popup::hover(&ui, state, index);
    });
    ui.global::<TextEdit>()
        .on_insert_newline(|text, anchor, cursor| {
            let caught = catch_unwind(AssertUnwindSafe(|| {
                let (edited, caret) = compose::insert_newline(&text, anchor, cursor);
                NewlineEdit {
                    text: edited.into(),
                    caret,
                }
            }));
            match caught {
                Ok(edit) => edit,
                Err(payload) => {
                    eprintln!(
                        "zocket: insert-newline panicked: {}",
                        panic_payload(payload.as_ref())
                    );
                    NewlineEdit {
                        text,
                        caret: cursor,
                    }
                }
            }
        });
    ui.global::<TextEdit>()
        .on_insert_tab(|text, anchor, cursor| {
            let caught = catch_unwind(AssertUnwindSafe(|| {
                let (edited, caret) = compose::insert_tab(&text, anchor, cursor);
                NewlineEdit {
                    text: edited.into(),
                    caret,
                }
            }));
            match caught {
                Ok(edit) => edit,
                Err(payload) => {
                    eprintln!(
                        "zocket: insert-tab panicked: {}",
                        panic_payload(payload.as_ref())
                    );
                    NewlineEdit {
                        text,
                        caret: cursor,
                    }
                }
            }
        });
    ui.on_splice_composer(|text, cursor, chunk| {
        // Borrow `text` inside the guard so a panic can still return it.
        let caught = catch_unwind(AssertUnwindSafe(|| {
            let (edited, caret) = compose::insert_at_caret(&text, cursor, &chunk);
            CaretEdit {
                text: edited.into(),
                caret,
            }
        }));
        match caught {
            Ok(edit) => edit,
            Err(payload) => {
                eprintln!(
                    "zocket: on_splice_composer panicked: {}",
                    panic_payload(payload.as_ref())
                );
                CaretEdit {
                    text,
                    caret: cursor,
                }
            }
        }
    });
    on!(ui, state, on_submit_login, |ui, state| {
        match ui.get_login_mode().as_str() {
            "register" => register(&ui, state),
            "forgot" => forgot(&ui, state),
            "verify" => send_confirmation(&ui, state),
            _ => start_login(&ui, state),
        }
    });
    on!(ui, state, on_login_back, |ui, _state| {
        ui.set_login_mode("login".into());
        ui.set_login_error("".into());
        ui.set_login_notice("".into());
    });
    on!(ui, state, on_external_login, |ui, state, index| {
        start_external_login(&ui, state, index);
    });
    on!(ui, state, on_external_cancel, |ui, state| {
        cancel_external_login(&ui, state);
    });
    on!(ui, state, on_switch_language, |ui, state| {
        if ui.get_screen().as_str() == "login" {
            switch_login_language(&ui, state);
        } else {
            let next = if state.borrow().lang == "ja" {
                "en"
            } else {
                "ja"
            };
            set_ui_language(&ui, state, next, true);
        }
    });
    on!(ui, state, on_add_server, |ui, state| {
        open_add_server(&ui, state);
    });
    on!(ui, state, on_select_server, |ui, state, index| {
        select_server(&ui, state, index as usize);
    });
    on!(ui, state, on_server_menu, |ui, state, index| {
        open_server_menu(&ui, state, index as usize);
    });
    on!(ui, state, on_add_connect, |ui, state, url| {
        submit_server(&ui, state, url.to_string());
    });
    on!(ui, state, on_add_blur, |ui, state, url| {
        check_server(&ui, state, url.to_string());
    });
    on!(ui, state, on_about_check, |ui, state| {
        check_for_updates(&ui, state);
    });
    on!(ui, state, on_about_auto_changed, |_ui, state, on| {
        let mut st = state.borrow_mut();
        st.hosts.check_on_start = on;
        if st.persist_hosts {
            st.hosts.save();
        }
    });
    on!(ui, state, on_menu_bar_visibility, |_ui, state, on| {
        let mut st = state.borrow_mut();
        st.hosts.menu_bar_visible = on;
        if st.persist_hosts {
            st.hosts.save();
        }
    });
    on!(ui, state, on_show_on_unread_changed, |_ui, state, on| {
        let mut st = state.borrow_mut();
        if st.hosts.show_on_unread != on {
            st.hosts.show_on_unread = on;
            if st.persist_hosts {
                st.hosts.save();
            }
        }
    });
    on!(ui, state, on_flex_width_committed, |ui, state, width| {
        {
            let mut st = state.borrow_mut();
            let width = (width as f32).max(400.0);
            if (st.hosts.flex_width - width).abs() > 0.5 {
                st.hosts.flex_width = width;
                if st.persist_hosts {
                    st.hosts.save();
                }
            }
        }
        // Message rows are laid out in Rust at the panel width: repaint
        // them (and the room column, which shrinks by the same amount)
        // so content fills the resized panel instead of staying 400px.
        view::paint_flex_messages(&ui, state);
        view::reflow(&ui, state);
    });
    on!(ui, state, on_quit, |_ui, _state| {
        let _ = slint::quit_event_loop();
    });
    on!(ui, state, on_open_room, |ui, state, id| {
        let id = id.to_string();
        if id == zocket_protocol::QUEUE_ROW {
            livechat_ui::open_queue(&ui, state);
        } else if ui.get_searching() && state.borrow().spotlight.iter().any(|hit| hit.key() == id) {
            activate_spotlight(&ui, state, id);
        } else {
            open_room(&ui, state, id);
        }
    });
    on!(ui, state, on_livechat_status, |ui, state| {
        toggle_livechat_status(&ui, state);
    });
    on!(ui, state, on_room_menu, |ui, state, id, x, y| {
        view::open_room_menu(&ui, state, id.to_string(), x, y);
    });
    on!(ui, state, on_tool, |ui, state, id, x| {
        match id.as_str() {
            "search" => open_spotlight(&ui, state),
            "directory" => open_directory(&ui, state),
            "global-search" => open_global_search(&ui, state),
            "schedule-send" => open_schedule(&ui, state),
            "attachments" => attachments::open(&ui, state),
            "reminders" => open_reminders(&ui, state),
            "catchup" => open_catchup(&ui, state),
            "create" => open_create(&ui, state),
            other => view::open_popover(&ui, state, other, x, 56.0, false),
        }
    });
    on!(ui, state, on_schedule_cycle, |ui, state, delta| {
        cycle_schedule_room(&ui, state, delta);
    });
    on!(ui, state, on_schedule_search, |ui, state, query| {
        paint_schedule_rooms(&ui, state, query.as_str());
    });
    on!(ui, state, on_schedule_pick, |ui, state, id| {
        {
            let mut st = state.borrow_mut();
            if let Some(index) = st.rooms.iter().position(|room| room.id == id.as_str()) {
                st.schedule_room = index;
            }
        }
        ui.set_schedule_room_label(schedule_room_label(state).into());
        paint_schedule_rooms(&ui, state, ui.get_schedule_query().as_str());
        load_schedule_members(&ui, state);
    });
    on!(ui, state, on_schedule_step, |ui, state, field, delta| {
        let _ = state;
        let now = now_secs();
        let base = schedule::parse_local(ui.get_schedule_when().as_str()).unwrap_or(now + 3600);
        let next = match field.as_str() {
            "day" => base + delta as i64 * 86400,
            "hour" => base + delta as i64 * 3600,
            "min" => base + delta as i64 * 60,
            "now" => now,
            "hour1" => now + 3600,
            "tomorrow9" => {
                let date = schedule::format_local(now + 86400);
                schedule::parse_local(&format!("{} 09:00", &date[..10])).unwrap_or(now + 86400)
            }
            _ => base,
        };
        ui.set_schedule_when(schedule::format_local(next).into());
        state.borrow_mut().schedule_cal = (0, 0);
        paint_schedule_picker(&ui, state);
        ui.set_schedule_scroll_gen(ui.get_schedule_scroll_gen().wrapping_add(1));
    });
    on!(ui, state, on_schedule_cal_nav, |ui, state, delta| {
        let base = schedule::parse_local(ui.get_schedule_when().as_str())
            .unwrap_or_else(|| now_secs() + 3600);
        let shown = {
            let st = state.borrow();
            if st.schedule_cal.0 == 0 {
                schedule::parts(base).map(|(y, m, _, _, _)| (y, m)).unwrap_or((2026, 1))
            } else {
                st.schedule_cal
            }
        };
        state.borrow_mut().schedule_cal =
            schedule::shift_month(shown.0, shown.1, delta);
        paint_schedule_picker(&ui, state);
    });
    on!(ui, state, on_schedule_pick_day, |ui, state, day| {
        let base = schedule::parse_local(ui.get_schedule_when().as_str())
            .unwrap_or_else(|| now_secs() + 3600);
        let (year, month) = {
            let st = state.borrow();
            if st.schedule_cal.0 == 0 {
                schedule::parts(base).map(|(y, m, _, _, _)| (y, m)).unwrap_or((2026, 1))
            } else {
                st.schedule_cal
            }
        };
        if let Some(next) = schedule::with_date(base, year, month, day as u32) {
            ui.set_schedule_when(schedule::format_local(next).into());
        }
        paint_schedule_picker(&ui, state);
    });
    on!(ui, state, on_schedule_pick_time, |ui, state, field, value| {
        let base = schedule::parse_local(ui.get_schedule_when().as_str())
            .unwrap_or_else(|| now_secs() + 3600);
        let Some((_, _, _, hour, minute)) = schedule::parts(base) else {
            return;
        };
        let next = if field.as_str() == "hour" {
            schedule::with_time(base, value as u32, minute)
        } else {
            schedule::with_time(base, hour, value as u32)
        };
        if let Some(next) = next {
            ui.set_schedule_when(schedule::format_local(next).into());
        }
        paint_schedule_picker(&ui, state);
    });
    on!(ui, state, on_schedule_register, |ui, state| {
        register_schedule(&ui, state);
    });
    on!(ui, state, on_schedule_act, |ui, state, act, id| {
        schedule_act(&ui, state, act.as_str(), id.as_str());
    });
    on!(ui, state, on_schedule_close, |ui, state| {
        popup::close(&ui, state);
        ui.set_screen("main".into());
    });
    on!(ui, state, on_catchup_act, |ui, state, act, id| {
        catchup_act(&ui, state, act.as_str(), id.as_str());
    });
    on!(ui, state, on_catchup_chip, |ui, state, id| {
        {
            let mut st = state.borrow_mut();
            st.catchup_filter = id.to_string();
            st.catchup_selected = 0;
        }
        paint_catchup(&ui, state);
    });
    on!(ui, state, on_catchup_pick, |ui, state, index| {
        if index >= 0 {
            state.borrow_mut().catchup_selected = index as usize;
            paint_catchup(&ui, state);
        }
    });
    on!(ui, state, on_reminder_act, |ui, state, act, id| {
        reminder_act(&ui, state, act.as_str(), id.as_str());
    });
    on!(ui, state, on_reminder_cal_nav, |ui, state, delta| {
        let base = schedule::parse_local(ui.get_reminder_when().as_str())
            .unwrap_or_else(|| now_secs() + 3600);
        let shown = {
            let st = state.borrow();
            if st.reminder_cal.0 == 0 {
                schedule::parts(base).map(|(y, m, _, _, _)| (y, m)).unwrap_or((2026, 1))
            } else {
                st.reminder_cal
            }
        };
        state.borrow_mut().reminder_cal = schedule::shift_month(shown.0, shown.1, delta);
        paint_reminder_picker(&ui, state);
    });
    on!(ui, state, on_reminder_pick_day, |ui, state, day| {
        let base = schedule::parse_local(ui.get_reminder_when().as_str())
            .unwrap_or_else(|| now_secs() + 3600);
        let (year, month) = {
            let st = state.borrow();
            if st.reminder_cal.0 == 0 {
                schedule::parts(base).map(|(y, m, _, _, _)| (y, m)).unwrap_or((2026, 1))
            } else {
                st.reminder_cal
            }
        };
        if let Some(next) = schedule::with_date(base, year, month, day as u32) {
            ui.set_reminder_when(schedule::format_local(next).into());
        }
        paint_reminder_picker(&ui, state);
    });
    on!(ui, state, on_reminder_pick_time, |ui, state, field, value| {
        let base = schedule::parse_local(ui.get_reminder_when().as_str())
            .unwrap_or_else(|| now_secs() + 3600);
        let Some((_, _, _, hour, minute)) = schedule::parts(base) else {
            return;
        };
        let next = if field.as_str() == "hour" {
            schedule::with_time(base, value as u32, minute)
        } else {
            schedule::with_time(base, hour, value as u32)
        };
        if let Some(next) = next {
            ui.set_reminder_when(schedule::format_local(next).into());
        }
        paint_reminder_picker(&ui, state);
    });
    on!(ui, state, on_reminder_picker_act, |ui, state, act| {
        if let Some(preset) = act.as_str().strip_prefix("step-") {
            let now = now_secs();
            let next = match preset {
                "now" => now,
                "tomorrow9" => {
                    let date = schedule::format_local(now + 86400);
                    schedule::parse_local(&format!("{} 09:00", &date[..10]))
                        .unwrap_or(now + 86400)
                }
                _ => now + 3600,
            };
            ui.set_reminder_when(schedule::format_local(next).into());
            state.borrow_mut().reminder_cal = (0, 0);
            paint_reminder_picker(&ui, state);
            ui.set_reminder_scroll_gen(ui.get_reminder_scroll_gen().wrapping_add(1));
        } else if act.as_str() == "register" {
            let due = schedule::parse_local(ui.get_reminder_when().as_str());
            match due {
                Some(due) if due > now_secs() => {
                    ui.set_reminder_picker_open(false);
                    apply_reminder_due(&ui, state, due);
                }
                _ => notice(&ui, "未来の日時を指定してください"),
            }
        } else {
            ui.set_reminder_picker_open(false);
        }
    });
    on!(ui, state, on_schedule_add_file, |ui, state| {
        add_schedule_files(&ui, state);
    });
    on!(ui, state, on_schedule_remove_file, |ui, state, index| {
        if index >= 0 {
            let mut st = state.borrow_mut();
            if (index as usize) < st.schedule_files.len() {
                st.schedule_files.remove(index as usize);
            }
            drop(st);
            paint_schedule_files(&ui, state);
        }
    });
    on!(ui, state, on_schedule_text_edited, |ui, state, text, caret, composing| {
        popup::edited_schedule(&ui, state, text.to_string(), caret, composing);
    });
    ui.on_schedule_text_key({
        let weak = ui.as_weak();
        let shared = state.clone();
        move |key, composing| {
            let Some(ui) = weak.upgrade() else { return 0 };
            popup::on_key_schedule(&ui, &shared, key.as_str(), composing)
        }
    });
    on!(ui, state, on_presence_pick, |ui, state, kind, id| {
        if presence_sched::valid(id.as_str()) {
            let mut st = state.borrow_mut();
            if kind.as_str() == "now" {
                st.presence_now = id.to_string();
            } else {
                st.presence_target = id.to_string();
            }
            drop(st);
            paint_presence(&ui, state);
        }
    });
    on!(ui, state, on_presence_step, |ui, state, field| {
        let now = now_secs();
        let next = match field.as_str() {
            "now" => now,
            "tomorrow9" => {
                let date = schedule::format_local(now + 86400);
                schedule::parse_local(&format!("{} 09:00", &date[..10])).unwrap_or(now + 86400)
            }
            _ => now + 3600,
        };
        ui.set_presence_when(schedule::format_local(next).into());
        state.borrow_mut().presence_cal = (0, 0);
        paint_presence_picker(&ui, state);
        ui.set_presence_scroll_gen(ui.get_presence_scroll_gen().wrapping_add(1));
    });
    on!(ui, state, on_presence_cal_nav, |ui, state, delta| {
        let base = schedule::parse_local(ui.get_presence_when().as_str())
            .unwrap_or_else(|| now_secs() + 3600);
        let shown = {
            let st = state.borrow();
            if st.presence_cal.0 == 0 {
                schedule::parts(base).map(|(y, m, _, _, _)| (y, m)).unwrap_or((2026, 1))
            } else {
                st.presence_cal
            }
        };
        state.borrow_mut().presence_cal = schedule::shift_month(shown.0, shown.1, delta);
        paint_presence_picker(&ui, state);
    });
    on!(ui, state, on_presence_pick_day, |ui, state, day| {
        let base = schedule::parse_local(ui.get_presence_when().as_str())
            .unwrap_or_else(|| now_secs() + 3600);
        let (year, month) = {
            let st = state.borrow();
            if st.presence_cal.0 == 0 {
                schedule::parts(base).map(|(y, m, _, _, _)| (y, m)).unwrap_or((2026, 1))
            } else {
                st.presence_cal
            }
        };
        if let Some(next) = schedule::with_date(base, year, month, day as u32) {
            ui.set_presence_when(schedule::format_local(next).into());
        }
        paint_presence_picker(&ui, state);
    });
    on!(ui, state, on_presence_pick_time, |ui, state, field, value| {
        let base = schedule::parse_local(ui.get_presence_when().as_str())
            .unwrap_or_else(|| now_secs() + 3600);
        let Some((_, _, _, hour, minute)) = schedule::parts(base) else {
            return;
        };
        let next = if field.as_str() == "hour" {
            schedule::with_time(base, value as u32, minute)
        } else {
            schedule::with_time(base, hour, value as u32)
        };
        if let Some(next) = next {
            ui.set_presence_when(schedule::format_local(next).into());
        }
        paint_presence_picker(&ui, state);
    });
    on!(ui, state, on_font_search, |ui, state, query| {
        paint_font_popup(&ui, state, query.as_str());
    });
    on!(ui, state, on_font_pick, |ui, state, name| {
        apply_font_choice(&ui, state, Some(name.to_string()), None);
    });
    on!(ui, state, on_font_size_pick, |ui, state, size| {
        apply_font_choice(&ui, state, None, Some(size));
    });
    on!(ui, state, on_font_act, |ui, state, act| {
        if act.as_str() == "close" {
            ui.set_font_open(false);
        }
    });
    on!(ui, state, on_presence_act, |ui, state, act| {
        presence_act(&ui, state, act.as_str());
    });
    on!(ui, state, on_avatar_clicked, |ui, state| {
        view::open_popover(&ui, state, "user", 24.0, 57.0, false);
    });
    on!(ui, state, on_message_user, |ui, state, id| {
        open_message_user(&ui, state, id.to_string());
    });
    on!(ui, state, on_member_user, |ui, state, username| {
        open_person_click(&ui, state, username.to_string());
    });
    on!(ui, state, on_member_menu, |ui, state, username, x, y| {
        view::open_member_menu(&ui, state, username.to_string(), x, y);
    });
    on!(ui, state, on_show_more, |ui, state| {
        state.borrow_mut().member_limit += zocket_protocol::MEMBER_PAGE;
        view::flex(&ui, state);
    });
    on!(ui, state, on_conference_act, |ui, state, which| {
        meet::bbb_act(&ui, state, which.as_str());
    });
    on!(ui, state, on_announcement_clicked, |ui, state| {
        live::open_announcement(&ui, state);
    });
    on!(ui, state, on_announce_act, |ui, state, action| {
        announce_act(&ui, state, action.as_str());
    });
    {
        let weak = ui.as_weak();
        let shared = state.clone();
        ui.global::<LiveForm>().on_play(move || {
            let Some(ui) = weak.upgrade() else { return };
            guarded(&ui, "LiveForm.on_play", || live::play(&shared));
        });
    }
    {
        let weak = ui.as_weak();
        let shared = state.clone();
        ui.global::<LiveForm>().on_begin_edit(move || {
            let Some(ui) = weak.upgrade() else { return };
            guarded(&ui, "LiveForm.on_begin_edit", || {
                live::begin_edit(&ui, &shared);
            });
        });
    }
    {
        let weak = ui.as_weak();
        let shared = state.clone();
        ui.global::<LiveForm>().on_cancel(move || {
            let Some(ui) = weak.upgrade() else { return };
            guarded(&ui, "LiveForm.on_cancel", || live::cancel(&ui, &shared));
        });
    }
    {
        let weak = ui.as_weak();
        let shared = state.clone();
        ui.global::<LiveForm>().on_clear(move || {
            let Some(ui) = weak.upgrade() else { return };
            guarded(&ui, "LiveForm.on_clear", || live::clear(&shared));
        });
    }
    {
        let weak = ui.as_weak();
        let shared = state.clone();
        ui.global::<LiveForm>()
            .on_save(move |message, source, audio| {
                let Some(ui) = weak.upgrade() else { return };
                guarded(&ui, "LiveForm.on_save", || {
                    live::save(&shared, message.to_string(), source.to_string(), audio);
                });
            });
    }
    {
        let weak = ui.as_weak();
        let shared = state.clone();
        ui.global::<LiveForm>().on_broadcast(move || {
            let Some(ui) = weak.upgrade() else { return };
            guarded(&ui, "LiveForm.on_broadcast", || bcast::click(&ui, &shared));
        });
    }
    {
        // Weak is new so a panic can show the same notice as the other forms.
        // The callback only runs while the window is up, so the upgrade holds.
        let weak = ui.as_weak();
        let shared = state.clone();
        ui.global::<LiveForm>().on_oauth_cancel(move || {
            let Some(ui) = weak.upgrade() else { return };
            guarded(&ui, "LiveForm.on_oauth_cancel", || {
                bcast::cancel_oauth(&shared);
            });
        });
    }
    on!(ui, state, on_broadcast_record, |ui, state| {
        bcast::record(&ui, state);
    });
    on!(ui, state, on_broadcast_close, |ui, state| {
        bcast::close(&ui, state);
    });
    on!(ui, state, on_broadcast_minimize, |ui, state| {
        bcast::toggle_min(&ui, state);
    });
    on!(ui, state, on_broadcast_oauth_cancel, |ui, state| {
        bcast::cancel_oauth(state);
        bcast::sync_flags(&ui, state);
    });
    on!(ui, state, on_direct_message, |ui, state| {
        let username = state.borrow().flex_user.clone();
        state.borrow_mut().flex.clear();
        ui.set_flex_open(false);
        ui.set_screen("main".into());
        open_person(&ui, state, username);
    });
    on!(ui, state, on_call_act, |ui, state, id| {
        call::act(&ui, state, &id);
    });
    on!(ui, state, on_user_action, |ui, state, id| {
        user_info_action(&ui, state, id.to_string());
    });
    on!(ui, state, on_view_all, |ui, state| {
        open_flex(&ui, state, "members-list".into());
    });
    on!(ui, state, on_search_edited, |ui, state, text| {
        if !ui.get_searching() {
            return;
        }
        let text = text.to_string();
        {
            let mut st = state.borrow_mut();
            if st.filter == text {
                return;
            }
            st.filter = text;
            st.spotlight_body = Value::Null;
            st.spotlight_query.clear();
        }
        schedule_spotlight(&ui, state);
    });
    on!(ui, state, on_search_closed, |ui, state| {
        close_search(&ui, state, true);
    });
    on!(ui, state, on_search_activate, |ui, state| {
        let key = {
            let st = state.borrow();
            st.spotlight.get(st.spotlight_index).map(SpotlightHit::key)
        };
        if let Some(key) = key {
            activate_spotlight(&ui, state, key);
        }
    });
    on!(ui, state, on_search_move, |ui, state, delta| {
        move_spotlight(&ui, state, delta);
    });
    on!(ui, state, on_favorite, |ui, state| {
        let target = state
            .borrow()
            .room()
            .map(|room| (room.id.clone(), !room.favorite));
        let Some((id, next)) = target else { return };
        if let Some(session) = session(state) {
            session.toggle_favorite(&id, next);
        }
        if let Some(room) = state
            .borrow_mut()
            .rooms
            .iter_mut()
            .find(|room| room.id == id)
        {
            mark_room_favorite(room, next);
        }
        view::sidebar(&ui, state);
        view::header(&ui, state);
    });
    on!(ui, state, on_header_action, |ui, state, id, right| {
        if id == "more" {
            view::open_popover(&ui, state, "more", right, ROOM_HEADER_PX + 8.0, true);
        } else if id == "user-info" {
            let username = dm_peer(state);
            show_user_info(&ui, state, username);
        } else {
            open_flex(&ui, state, id.to_string());
        }
    });
    on!(ui, state, on_popover_picked, |ui, state, id| {
        ui.set_popover_open(false);
        popover_action(&ui, state, id.to_string());
    });
    on!(ui, state, on_submit_message, |ui, state, text| {
        send_message(&ui, state, text.to_string());
    });
    on!(ui, state, on_emoji, |ui, state, x, y| {
        view::open_emoji(&ui, state, x, y, None);
    });
    on!(ui, state, on_emoji_picked, |ui, state, name| {
        view::pick_emoji(&ui, state, name.to_string());
    });
    on!(ui, state, on_emoji_add_custom, |ui, state| {
        ui.set_emoji_open(false);
        ui.set_emoji_tones(false);
        if state.borrow().can("manage-emoji") {
            open_admin(&ui, state);
            admin_go(&ui, state, "page".into(), "emoji".into());
            open_admin_emoji_add(&ui, state);
        } else {
            notice(
                &ui,
                "カスタム絵文字の追加にはサーバーの manage-emoji 権限が必要です。管理者に権限付与を依頼してください。",
            );
        }
    });
    on!(ui, state, on_emoji_search, |ui, state, text| {
        state.borrow_mut().emoji_query = text.to_string();
        view::refresh_emoji(&ui, state);
    });
    on!(ui, state, on_emoji_category, |ui, state, index| {
        {
            let mut st = state.borrow_mut();
            st.emoji_category = index as usize;
            st.emoji_query.clear();
        }
        ui.set_emoji_query("".into());
        view::refresh_emoji(&ui, state);
    });
    on!(ui, state, on_emoji_toggle_tones, |ui, state| {
        let _ = state;
        ui.set_emoji_tones(!ui.get_emoji_tones());
    });
    on!(ui, state, on_emoji_tone_picked, |ui, state, tone| {
        state.borrow_mut().emoji_tone = tone.clamp(0, 5) as u8;
        ui.set_emoji_tones(false);
        view::refresh_emoji(&ui, state);
        view::save_emoji_prefs(state);
    });
    on!(ui, state, on_audio, |ui, state| {
        record::start(&ui, state);
    });
    on!(ui, state, on_audio_cancel, |ui, state| {
        record::cancel(&ui, state);
    });
    on!(ui, state, on_audio_confirm, |ui, state| {
        record::confirm(&ui, state);
    });
    on!(ui, state, on_play_audio, |ui, state, id, index| {
        record::toggle(&ui, state, id.to_string(), index);
    });
    on!(ui, state, on_video_seek, |ui, state, fraction| {
        record::video_seek(&ui, state, fraction);
    });
    on!(ui, state, on_video_volume, |ui, state, fraction| {
        record::video_volume(&ui, state, fraction);
        let mut st = state.borrow_mut();
        if (st.hosts.video_volume - st.video_volume).abs() > 0.001 {
            st.hosts.video_volume = st.video_volume;
            if st.persist_hosts {
                st.hosts.save();
            }
        }
    });
    on!(ui, state, on_upload_send, |ui, state| {
        upload::confirm(&ui, state);
    });
    on!(ui, state, on_upload_dismiss, |ui, state| {
        upload::dismiss(&ui, state);
    });
    on!(ui, state, on_location_result, |ui, state, ok| {
        if ok {
            location::confirm(&ui, state);
        } else {
            location::dismiss(&ui, state);
        }
    });
    on!(ui, state, on_vrec_record, |ui, state| {
        vrec::record(&ui, state);
    });
    on!(ui, state, on_vrec_ok, |ui, state| {
        vrec::confirm(&ui, state);
    });
    on!(ui, state, on_vrec_cancel, |ui, state| {
        vrec::discard(&ui, state);
    });
    on!(ui, state, on_webdav_add_submit, |ui, state| {
        submit_webdav_account(&ui, state);
    });
    on!(ui, state, on_webdav_add_close, |ui, state| {
        close_webdav_add(&ui, state);
    });
    on!(ui, state, on_webdav_picker_open_row, |ui, state, id| {
        open_webdav_row(&ui, state, id.to_string());
    });
    on!(ui, state, on_webdav_picker_close, |ui, state| {
        close_webdav_picker(&ui, state);
    });
    on!(ui, state, on_webdav_save_pick, |ui, state, id| {
        save_webdav_pick(&ui, state, id.to_string());
    });
    on!(ui, state, on_webdav_save_close, |ui, state| {
        close_webdav_save(&ui, state);
    });
    on!(ui, state, on_webdav_account_pick, |ui, state, id| {
        state.borrow_mut().webdav_selected = id.to_string();
        view::webdav_accounts(&ui, state);
    });
    on!(ui, state, on_webdav_account_remove, |ui, state| {
        remove_webdav_account(&ui, state);
    });
    on!(ui, state, on_upload_stop, |ui, state, id| {
        upload::stop(&ui, state, id);
    });
    on!(ui, state, on_composer_actions, |ui, state, x, y| {
        let strip = if ui.get_show_servers() { 68.0 } else { 0.0 };
        view::open_popover(
            &ui,
            state,
            "composer",
            x - strip,
            (y - 118.0).max(0.0),
            true,
        );
    });
    on!(ui, state, on_format, |ui,
                               state,
                               id,
                               text,
                               anchor,
                               caret| {
        if id.as_str() == "katex" {
            let url = compose::KATEX_DOCS.to_string();
            background(
                move || opener::open(&url).map_err(|err| err.to_string()),
                |ui, _state, result| {
                    if let Err(err) = result {
                        notice(ui, err);
                    }
                },
            );
            return;
        }
        let parser = state.borrow().setting_str("Markdown_Parser", "original");
        let Some(pattern) = compose::pattern_for_id(&parser, id.as_str()) else {
            return;
        };
        write_markdown(&ui, state, pattern, text.as_str(), anchor, caret);
    });
    on!(ui, state, on_body_pointer, |ui, state, id, phase, x, y| {
        body_pointer(&ui, state, id.as_str(), phase, x, y);
    });
    on!(ui, state, on_composer_focused, |ui, state| {
        {
            let mut st = state.borrow_mut();
            st.select.id.clear();
            st.select.dragging = false;
            st.select.moved = false;
            st.select.anchor = 0;
            st.select.focus = 0;
        }
        view::paint_selection(&ui, state);
    });
    {
        let weak = ui.as_weak();
        ui.on_copy_message(move |msg| {
            let Some(app) = weak.upgrade() else { return };
            let caught = catch_unwind(AssertUnwindSafe(|| {
                let text = copy::copy_message(&msg.name, &msg.time, &msg.plain);
                let _ = arboard::Clipboard::new().and_then(|mut clip| clip.set_text(text));
            }));
            if let Err(payload) = caught {
                eprintln!(
                    "zocket: on_copy_message panicked: {}",
                    panic_payload(payload.as_ref())
                );
                notice(&app, INTERNAL_ERROR);
            }
        });
    }
    on!(ui, state, on_copy_all, |ui, state| {
        let _ = state;
        let lines: Vec<(String, String, String)> = ui
            .get_messages()
            .iter()
            .filter(|m| !m.id.starts_with("__"))
            .map(|m| {
                let sender = if m.sequential {
                    String::new()
                } else {
                    m.name.to_string()
                };
                (sender, m.time.to_string(), m.plain.to_string())
            })
            .collect();
        let text = copy::copy_transcript(&lines);
        let _ = arboard::Clipboard::new().and_then(|mut clip| clip.set_text(text));
    });
    on!(ui, state, on_open_attachment, |ui, state, id, index| {
        open_attachment(&ui, state, id.to_string(), index as usize);
    });
    on!(ui, state, on_collapse_attachment, |ui, state, id, index| {
        collapse_attachment(&ui, state, id.to_string(), index as usize);
    });
    on!(ui, state, on_open_location, |ui, state, url| {
        let _ = state;
        open_external_link(&ui, url.to_string());
    });
    on!(ui, state, on_action_link, |ui, state, id, link| {
        run_action_link(&ui, state, id.to_string(), link.to_string());
    });
    on!(ui, state, on_open_link, |ui, state, url| {
        open_message_link(&ui, state, url.to_string());
    });
    on!(ui, state, on_snippet_close, |ui, state| {
        close_snippet(&ui, state);
    });
    on!(ui, state, on_snippet_download, |ui, state| {
        download_snippet(&ui, state);
    });
    on!(ui, state, on_translate_toggle, |ui, state| {
        save_translate(&ui, state, "autoTranslate", None);
    });
    on!(ui, state, on_translate_edit, |ui, state| {
        {
            let mut st = state.borrow_mut();
            st.translate_editing = true;
            st.translate_draft.clear();
        }
        view::flex(&ui, state);
    });
    on!(ui, state, on_translate_pick, |ui, state, code| {
        state.borrow_mut().translate_draft = code.to_string();
        view::flex(&ui, state);
    });
    on!(ui, state, on_translate_save, |ui, state| {
        let code = state.borrow().translate_draft.clone();
        if code.is_empty() {
            state.borrow_mut().translate_editing = false;
            view::flex(&ui, state);
            return;
        }
        save_translate(&ui, state, "autoTranslateLanguage", Some(code));
    });
    on!(ui, state, on_translate_cancel, |ui, state| {
        {
            let mut st = state.borrow_mut();
            st.translate_editing = false;
            st.translate_draft.clear();
        }
        view::flex(&ui, state);
    });
    on!(ui, state, on_preview, |ui, state, id, index, action| {
        preview_action(
            &ui,
            state,
            id.to_string(),
            index as usize,
            action.to_string(),
        );
    });
    on!(ui, state, on_save_attachment, |ui, state, id, index| {
        save_attachment(&ui, state, id.to_string(), index as usize);
    });
    on!(ui, state, on_react, |ui, state, id, emoji| {
        hide_reaction_tip(&ui, state);
        let shortname = if emoji.starts_with(':') {
            emoji.to_string()
        } else {
            format!(":{emoji}:")
        };
        if let Some(session) = session(state) {
            let id = id.to_string();
            std::thread::spawn(move || {
                let _ = session.post_json(
                    "/api/v1/chat.react",
                    json!({"messageId": id, "emoji": shortname}),
                );
            });
        }
    });
    on!(
        ui,
        state,
        on_reaction_tip,
        |ui, state, id, emoji, x, y, w, h| {
            show_reaction_tip(&ui, state, &id, &emoji, (x, y, w, h));
        }
    );
    on!(ui, state, on_broadcast_reply, |ui, state, id| {
        reply_broadcast(&ui, state, id.to_string());
    });
    on!(ui, state, on_message_action, |ui, state, kind, id, x, y| {
        state.borrow_mut().target = id.to_string();
        if kind == "delete" {
            // System-row trash button / context menu. Confirmation
            // and the permission re-check live in ask_delete.
            ask_delete(&ui, state, &id);
        } else if kind == "menu" {
            view::open_popover(&ui, state, "message", x, y, true);
        } else {
            view::open_emoji(&ui, state, x, y, Some(id.to_string()));
        }
    });
    on!(ui, state, on_update_act, |ui, state, action| {
        ui.set_update_open(false);
        let info = state.borrow_mut().pending_update.take();
        let Some(info) = info else { return };
        match action.as_str() {
            "now" => install_update(&ui, state, info),
            "skip" => {
                let mut st = state.borrow_mut();
                st.hosts.update_skip = info.tag.clone();
                if st.persist_hosts {
                    st.hosts.save();
                }
            }
            // 後で (and backdrop): ask again on the next check.
            _ => {}
        }
    });
    on!(ui, state, on_modal_result, |ui, state, ok| {
        ui.set_modal_open(false);
        let code = ui.get_modal_input().to_string();
        let remember = ok && ui.get_modal_dont_ask_checked();
        ui.set_modal_ask(false);
        ui.set_modal_dont_ask(false);
        ui.set_modal_dont_ask_checked(false);
        ui.set_modal_input("".into());
        ui.set_modal_codes("".into());
        let Some((kind, id)) = state.borrow_mut().confirm.take() else {
            return;
        };
        if remember && (kind == "side-hide" || kind == "room-hide") {
            remember_dont_ask(&ui, state);
        }
        if kind == "otr-accept" {
            if ok {
                otr::accept(&ui, state, &id);
            } else {
                otr::decline(&ui, state, &id);
            }
            return;
        }
        if kind == "jitsi-start" {
            if ok {
                meet::accept(&ui, state);
            } else {
                meet::cancel(&ui, state);
            }
            return;
        }
        if kind == "announcement" {
            return;
        }
        if kind == "otr-info" {
            return;
        }
        if kind == "room-archive" || kind == "room-unarchive" || kind == "room-default-type" {
            if ok {
                run_pending_room_edit(&ui, state);
            } else {
                skip_pending_room_edit(&ui, state);
            }
            return;
        }
        if kind == "schedule-clear-sent" {
            if ok {
                let mut st = state.borrow_mut();
                schedule::clear_sent(&mut st.scheduled);
                schedule::save(&st.scheduled);
                drop(st);
                paint_schedule(&ui, state);
            }
            return;
        }
        if kind == "admin-delete" {
            if ok {
                run_admin_delete(&ui, state, &id);
            }
            return;
        }
        if kind == "admin-room-delete" {
            if ok {
                run_admin_room_delete(&ui, state, &id);
            }
            return;
        }
        if kind == "emoji-delete" {
            if ok {
                run_admin_emoji_delete(&ui, state, &id);
            }
            return;
        }
        if kind == "sound-delete" {
            if ok {
                run_admin_sound_delete(&ui, state, &id);
            }
            return;
        }
        if kind == "desktop-permission" {
            // Allow grants. Block, the close cross, and the backdrop deny,
            // which is `Notification.requestPermission` returning `denied`.
            set_desktop_permission(&ui, state, if ok { "granted" } else { "denied" });
            return;
        }
        if kind == "role-delete" {
            if ok {
                admin_method(
                    &ui,
                    state,
                    "authorization:deleteRole",
                    zocket_protocol::delete_role_params(&id),
                    "role-delete",
                    &id,
                );
            }
            return;
        }
        if kind == "role-user-remove" {
            if ok {
                remove_role_user(&ui, state, &id);
            }
            return;
        }
        if kind == "livechat-close" {
            if ok {
                livechat_ui::submit_close(&ui, state, &id, &code);
            }
            return;
        }
        if kind == "livechat-remove" {
            if ok {
                livechat_ui::remove_chat(&ui, state, &id);
            }
            return;
        }
        if kind == "livechat-remove-department" {
            if ok {
                livechat_ui::remove_department(&ui, state, &id);
            }
            return;
        }
        if kind == "livechat-remove-field" {
            if ok {
                livechat_ui::remove_field(&ui, state, &id);
            }
            return;
        }
        if kind == "livechat-remove-trigger" {
            if ok {
                livechat_ui::remove_trigger(&ui, state, &id);
            }
            return;
        }
        if kind == "livechat-remove-user" {
            if ok {
                livechat_ui::remove_user(&ui, state, &id);
            }
            return;
        }
        if kind == "webrtc-accept" {
            call::answer(&ui, state, ok);
            return;
        }
        if kind == "webrtc-extension" {
            return;
        }
        if kind == "livechat-return" {
            if ok {
                livechat_ui::return_inquiry(&ui, state, &id);
            }
            return;
        }
        if kind == "livechat-facebook-disable" {
            if ok {
                livechat_ui::disable_facebook(&ui, state);
            }
            return;
        }
        if kind == "integration-delete" {
            if ok {
                let incoming = state.borrow().admin.integration_incoming;
                let method = if incoming {
                    "deleteIncomingIntegration"
                } else {
                    "deleteOutgoingIntegration"
                };
                admin_method(&ui, state, method, json!([id]), "integration-delete", &id);
            }
            return;
        }
        if kind == "oauth-app-delete" {
            if ok && !id.is_empty() {
                admin_method(
                    &ui,
                    state,
                    "deleteOAuthApp",
                    zocket_protocol::delete_oauth_app_params(&id),
                    "oauth-app-delete",
                    &id,
                );
            }
            return;
        }
        if kind == "oauth-add" {
            if ok {
                let name = code.trim().to_string();
                if name.is_empty() {
                    notice(&ui, i18n::t(&state.borrow().lang, "Name_cant_be_empty"));
                } else {
                    admin_method(&ui, state, "addOAuthService", json!([name]), "oauth", "");
                }
            }
            return;
        }
        if kind == "admin-room-type" {
            if ok {
                let rid = state.borrow().admin.selected_id.clone();
                if !rid.is_empty() {
                    admin_method(
                        &ui,
                        state,
                        "saveRoomSettings",
                        zocket_protocol::save_room_settings_params(&rid, "roomType", json!(id)),
                        "room",
                        "Room_type_changed_successfully",
                    );
                }
            }
            return;
        }
        if !ok {
            return;
        }
        if kind == "snippet" {
            submit_snippet(&ui, state, id, code);
            return;
        }
        if kind == "delete" {
            if state.borrow().editing.as_deref() == Some(id.as_str()) {
                let editing_id = state.borrow().editing.clone();
                if let Some(editing_id) = editing_id {
                    state.borrow_mut().edit_drafts.remove(&editing_id);
                }
                leave_edit(&ui, state);
            }
            message_call(state, "delete", id);
        } else if kind == "user-mute" {
            dispatch_user_action(state, "mute");
        } else if kind == "user-remove" {
            dispatch_user_action(state, "remove");
        } else if let Some(action) = kind.strip_prefix("room-") {
            room_action(&ui, state, action);
        } else if let Some(action) = kind.strip_prefix("side-") {
            match action {
                "hide" => start_hide(&ui, state, &id),
                "leave" => start_leave(&ui, state, &id),
                _ => {}
            }
        } else if kind == "2fa-disable" {
            submit_totp_code(&ui, state, "2fa:disable", code);
        } else if kind == "2fa-regenerate" {
            submit_totp_code(&ui, state, "2fa:regenerateCodes", code);
        } else if kind == "mark-all" {
            mark_all_read(&ui, state);
        } else if kind == "reset-app" {
            reset_app_data(&ui, state);
        } else if kind == "prune" {
            run_prune(&ui, state);
        } else if kind == "login-totp" {
            let code = code.trim().to_string();
            if code.is_empty() {
                ask_login_code(&ui, state);
            } else {
                start_session(&ui, state, Some(code));
            }
        }
    });
    on!(ui, state, on_cancel_edit, |ui, state| {
        escape_edit(&ui, state);
    });
    on!(ui, state, on_cancel_reply, |ui, state| {
        clear_reply(&ui, state, true);
    });
    on!(ui, state, on_receipt_close, |ui, state| {
        close_receipts(&ui, state);
    });
    on!(ui, state, on_close_flex, |ui, state| {
        close_flex_tab(&ui, state);
    });
    on!(ui, state, on_attach_query_edited, |ui, state, text| {
        attachments::set_query(&ui, state, text.as_str());
    });
    on!(ui, state, on_attach_kind, |ui, state, id| {
        attachments::set_kind(&ui, state, id.as_str());
    });
    on!(ui, state, on_attach_room, |ui, state, id| {
        attachments::set_room(&ui, state, id.as_str());
    });
    on!(ui, state, on_attach_pick, |ui, state, index| {
        attachments::pick(&ui, state, index);
    });
    on!(ui, state, on_attach_act, |ui, state, action| {
        if action.as_str() == "close-panel" {
            attachments::close(&ui, state);
        } else {
            attachments::act(&ui, state, action.as_str());
        }
    });
    on!(ui, state, on_flex_search_edited, |ui, state, text| {
        // Global search runs only on the search button / Enter: typing
        // just edits the query, previous results stay until submitted.
        if state.borrow().flex == "rocket-search" && state.borrow().search_global_mode {
            state.borrow_mut().flex_query = text.to_string();
            view::flex(&ui, state);
            return;
        }
        let id = {
            let mut st = state.borrow_mut();
            st.flex_query = text.to_string();
            if st.flex == "rocket-search" {
                st.search_limit = 0;
                st.flex_messages.clear();
                st.flex_loaded = false;
                st.flex_has_more = false;
                st.search_cursors.clear();
                st.search_has_older = false;
                st.search_scanned = 0;
                st.search_older_pending = false;
                st.flex_gen = st.flex_gen.wrapping_add(1);
            }
            st.flex.clone()
        };
        // The members list filters the rows it already loaded.
        if id == "members-list" {
            view::flex(&ui, state);
            return;
        }
        // Files and search hit the server again, the way the 0.74.3 tabs do.
        if id == "uploaded-files-list" || id == "rocket-search" {
            if id == "rocket-search" {
                bump_search_scroll(&ui, state);
            }
            view::flex(&ui, state);
            reload_flex(&ui, state);
        }
    });
    on!(ui, state, on_flex_global_toggled, |ui, state, on| {
        {
            let mut st = state.borrow_mut();
            st.search_all = Some(on);
            if st.flex == "rocket-search" {
                st.search_limit = 0;
                st.flex_messages.clear();
                st.flex_loaded = false;
                st.flex_has_more = false;
                st.search_cursors.clear();
                st.search_has_older = false;
                st.search_scanned = 0;
                st.search_older_pending = false;
                st.flex_gen = st.flex_gen.wrapping_add(1);
            }
        }
        if state.borrow().flex == "rocket-search" {
            bump_search_scroll(&ui, state);
            view::flex(&ui, state);
            reload_flex(&ui, state);
        }
    });
    on!(ui, state, on_flex_search_submit, |ui, state, text| {
        {
            let mut st = state.borrow_mut();
            st.flex_query = text.to_string();
            st.search_submitted = text.to_string();
            st.search_limit = 0;
            st.flex_messages.clear();
            st.flex_loaded = false;
            st.flex_has_more = false;
            st.flex_gen = st.flex_gen.wrapping_add(1);
            st.search_progress = (0, 0);
            st.search_cursors.clear();
            st.search_selected.clear();
            st.search_scroll_y = 0.0;
            st.search_restore_token = st.search_restore_token.wrapping_add(1);
            st.search_restore_until = None;
            st.saved_global_search = None;
            st.search_older_pending = false;
            st.search_scanned = 0;
            st.search_has_older = false;
            st.search_rooms_total = 0;
            if let Some(cancel) = st.search_cancel.take() {
                cancel.store(true, Ordering::Relaxed);
            }
            st.search_cancel = Some(Arc::new(AtomicBool::new(false)));
        }
        bump_search_scroll(&ui, state);
        view::flex(&ui, state);
        reload_flex(&ui, state);
    });
    on!(ui, state, on_flex_search_clear, |ui, state| {
        {
            let mut st = state.borrow_mut();
            st.flex_query.clear();
            st.search_submitted.clear();
            st.flex_messages.clear();
            st.flex_loaded = false;
            st.flex_has_more = false;
            st.flex_loading = false;
            st.flex_gen = st.flex_gen.wrapping_add(1);
            st.search_progress = (0, 0);
            st.search_cursors.clear();
            st.search_selected.clear();
            st.search_scroll_y = 0.0;
            st.search_restore_token = st.search_restore_token.wrapping_add(1);
            st.search_restore_until = None;
            st.saved_global_search = None;
            st.search_older_pending = false;
            st.search_scanned = 0;
            st.search_has_older = false;
            st.search_rooms_total = 0;
            st.search_error.clear();
            if let Some(cancel) = st.search_cancel.take() {
                cancel.store(true, Ordering::Relaxed);
            }
            st.search_cancel = Some(Arc::new(AtomicBool::new(false)));
        }
        bump_search_scroll(&ui, state);
        view::flex(&ui, state);
        view::paint_flex_messages(&ui, state);
    });
    on!(ui, state, on_flex_search_cancel, |ui, state| {
        {
            let mut st = state.borrow_mut();
            if let Some(cancel) = st.search_cancel.take() {
                cancel.store(true, Ordering::Relaxed);
            }
            // Late partial/final results carry the old generation and are
            // ignored; the fan-out itself stops at the next room chunk.
            st.flex_gen = st.flex_gen.wrapping_add(1);
            st.flex_loading = false;
            st.search_progress = (0, 0);
        }
        view::flex(&ui, state);
        view::paint_flex_messages(&ui, state);
    });
    on!(ui, state, on_flex_search_older, |ui, state| {
        {
            let mut st = state.borrow_mut();
            if st.flex != "rocket-search" || !st.search_has_older || st.flex_loading {
                return;
            }
            st.search_older_pending = true;
            st.flex_gen = st.flex_gen.wrapping_add(1);
            st.search_progress = (0, 0);
            if let Some(cancel) = st.search_cancel.take() {
                cancel.store(true, Ordering::Relaxed);
            }
            st.search_cancel = Some(Arc::new(AtomicBool::new(false)));
        }
        view::flex(&ui, state);
        reload_flex(&ui, state);
    });
    on!(ui, state, on_flex_filter, |ui, state| {
        {
            let mut st = state.borrow_mut();
            st.flex_show_all = !st.flex_show_all;
            if st.flex == "members-list" {
                st.flex_loading = true;
            }
        }
        view::flex(&ui, state);
        reload_flex(&ui, state);
    });
    on!(ui, state, on_flex_action, |ui, state, id| {
        flex_action(&ui, state, id.to_string());
    });
    {
        let weak = ui.as_weak();
        let shared = state.clone();
        ui.global::<RoomForm>().on_name_edited(move |text| {
            let Some(ui) = weak.upgrade() else { return };
            guarded(&ui, "RoomForm.on_name_edited", || {
                room_name_edited(&ui, &shared, text.to_string());
            });
        });
    }
    {
        let weak = ui.as_weak();
        let shared = state.clone();
        ui.global::<RoomForm>().on_save(move || {
            let Some(ui) = weak.upgrade() else { return };
            guarded(&ui, "RoomForm.on_save", || save_room_edit(&ui, &shared));
        });
    }
    {
        let weak = ui.as_weak();
        let shared = state.clone();
        ui.global::<RoomForm>().on_cancel(move || {
            let Some(ui) = weak.upgrade() else { return };
            guarded(&ui, "RoomForm.on_cancel", || close_room_forms(&ui, &shared));
        });
    }
    {
        let weak = ui.as_weak();
        let shared = state.clone();
        ui.global::<RoomForm>().on_retention_menu(move || {
            let Some(ui) = weak.upgrade() else { return };
            guarded(&ui, "RoomForm.on_retention_menu", || {
                let width = ui.window().size().width as f32 / ui.window().scale_factor();
                view::open_popover(&ui, &shared, "retention", width - 280.0, 220.0, true);
            });
        });
    }
    {
        let weak = ui.as_weak();
        let shared = state.clone();
        ui.global::<InviteForm>().on_edited(move |text| {
            let Some(ui) = weak.upgrade() else { return };
            guarded(&ui, "InviteForm.on_edited", || {
                invite_edited(&ui, &shared, text.to_string());
            });
        });
    }
    {
        let weak = ui.as_weak();
        let shared = state.clone();
        ui.global::<InviteForm>().on_pick(move |username| {
            let Some(ui) = weak.upgrade() else { return };
            guarded(&ui, "InviteForm.on_pick", || {
                invite_pick(&ui, &shared, username.to_string());
            });
        });
    }
    {
        let weak = ui.as_weak();
        let shared = state.clone();
        ui.global::<InviteForm>().on_remove(move |username| {
            let Some(ui) = weak.upgrade() else { return };
            guarded(&ui, "InviteForm.on_remove", || {
                invite_remove(&ui, &shared, username.to_string());
            });
        });
    }
    {
        let weak = ui.as_weak();
        let shared = state.clone();
        ui.global::<InviteForm>().on_backspace(move || {
            let Some(ui) = weak.upgrade() else { return };
            guarded(&ui, "InviteForm.on_backspace", || {
                invite_backspace(&ui, &shared);
            });
        });
    }
    {
        let weak = ui.as_weak();
        let shared = state.clone();
        ui.global::<InviteForm>().on_add(move || {
            let Some(ui) = weak.upgrade() else { return };
            guarded(&ui, "InviteForm.on_add", || invite_add(&ui, &shared));
        });
    }
    {
        let weak = ui.as_weak();
        let shared = state.clone();
        ui.global::<InviteForm>().on_cancel(move || {
            let Some(ui) = weak.upgrade() else { return };
            guarded(&ui, "InviteForm.on_cancel", || {
                close_room_forms(&ui, &shared);
                shared.borrow_mut().flex.clear();
                ui.set_flex_open(false);
            });
        });
    }
    wire_prune_mail(ui, state);
    on!(ui, state, on_jump_unread, |ui, state| {
        let _ = state;
        ui.invoke_scroll_to_top();
    });
    on!(ui, state, on_jump_recent, |ui, state| {
        if state.borrow().history_next {
            return_to_latest(&ui, state);
            return;
        }
        state.borrow_mut().history_unseen = false;
        ui.set_history_unseen(false);
        ui.invoke_scroll_to_end();
    });
    on!(ui, state, on_anchor_placed, |ui, _state, y, h| {
        ANCHOR.with(|anchor| anchor.set((y, h)));
        place_anchor(&ui, y, h);
    });
    on!(
        ui,
        state,
        on_flex_message_action,
        |ui, state, kind, id, x, y| {
            if kind == "select" {
                // Highlight only: the row background is bound to
                // flex-search-selected-id, so repainting the whole
                // flex model here made the ListView remeasure its
                // variable-height rows and the scroll position jump
                // (worst with many 50+ line results).
                state.borrow_mut().search_selected = id.to_string();
                ui.set_flex_search_selected_id(id.clone());
                return;
            }
            if kind == "reaction" {
                // Same as the room list's add-reaction button. This
                // branch was missing, so the hover toolbar's emoji
                // button in search/flex lists did nothing.
                state.borrow_mut().target = id.to_string();
                view::open_emoji(&ui, state, x, y, Some(id.to_string()));
                return;
            }
            if kind == "jump" {
                // Each global result jumps from its own right-edge
                // button; row click only selects. Select it too, so
                // the highlight agrees with where the jump came from.
                {
                    let mut st = state.borrow_mut();
                    st.search_selected = id.to_string();
                    st.target = id.to_string();
                }
                jump_to_message(&ui, state);
                return;
            }
            if kind == "delete" {
                state.borrow_mut().target = id.to_string();
                ask_delete(&ui, state, &id);
                return;
            }
            if kind != "menu" {
                return;
            }
            state.borrow_mut().target = id.to_string();
            view::open_popover(&ui, state, "flex-message", x, y, true);
        }
    );
    on!(ui, state, on_history_load_more, |ui, state| {
        load_older(&ui, state);
    });
    on!(
        ui,
        state,
        on_history_scrolled,
        |ui, state, previous, y, visible, content| {
            on_history_scrolled(&ui, state, previous, y, visible, content);
        }
    );
    on!(
        ui,
        state,
        on_flex_scrolled,
        |ui, state, previous, y, visible, content| {
            on_flex_scrolled(&ui, state, previous, y, visible, content);
        }
    );
    on!(ui, state, on_mark_read, |ui, state| {
        // Also mark read on the server, not just hide the bar.
        mark_open_room_read(&ui, state);
        state.borrow_mut().unread_bar.clear();
        ui.set_unread_bar("".into());
    });
    on!(ui, state, on_account_go, |ui, state, page| {
        open_account(&ui, state, page.to_string());
    });
    on!(ui, state, on_account_close, |ui, state| {
        let _ = state;
        ui.set_screen("main".into());
    });
    on!(ui, state, on_api_action, |ui, state, action| {
        api_action(&ui, state, action.as_str());
    });
    on!(ui, state, on_pref_changed, |ui, state, key, value| {
        if key.as_str() == "dontAskAgainList" {
            // Selecting a row is not a save. Remove reads this action.
            state.borrow_mut().dont_ask_selected = value.to_string();
            view::preferences(&ui, state);
            return;
        }
        state
            .borrow_mut()
            .pref_edits
            .insert(key.to_string(), prefs::typed(&key, &value));
        view::preferences(&ui, state);
    });
    on!(ui, state, on_pref_select, |ui, state, key, x, y| {
        view::open_popover(&ui, state, &format!("pref:{key}"), x, y, false);
    });
    on!(ui, state, on_pref_pressed, |ui, state, key| {
        if key.as_str() == "desktopNotificationsTest" {
            if zocket_protocol::desktop_allowed(&state.borrow().desktop_permission) {
                present::show_test(&ui, state);
            } else if zocket_protocol::requests_desktop_permission(
                zocket_protocol::desktop_permission(&state.borrow().desktop_permission),
            ) {
                ask_desktop_permission(&ui, state);
            }
            return;
        }
        if key.as_str() == "dontAskAgainList" {
            remove_dont_ask(&ui, state);
            return;
        }
        if key.as_str() == "zocketFont" {
            open_font_popup(&ui, state);
            return;
        }
        if key.as_str() == "downloadMyData" || key.as_str() == "exportMyData" {
            request_data_download(&ui, state, key.as_str() == "exportMyData");
            return;
        }
        let lang = state.borrow().lang.clone();
        notice(&ui, i18n::t(&lang, "Download_My_Data"));
    });
    on!(ui, state, on_tray_visibility, |_ui, state, shown| {
        present::set_visible(shown);
        let mut st = state.borrow_mut();
        if st.hosts.tray_visible != shown {
            st.hosts.tray_visible = shown;
            if st.persist_hosts {
                st.hosts.save();
            }
        }
    });
    on!(ui, state, on_toast_open_room, |ui, state| {
        present::open_toast(&ui, state);
    });
    on!(ui, state, on_toast_dismiss, |ui, _state| {
        ui.set_toast_open(false);
    });
    on!(ui, state, on_notify_toggle, |ui, state, id| {
        view::toggle_alert(state, &id);
        view::paint_alerts(&ui, state);
    });
    on!(ui, state, on_notify_pick, |ui, state, id| {
        let width = ui.window().size().width as f32 / ui.window().scale_factor();
        view::open_popover(
            &ui,
            state,
            &format!("notify:{id}"),
            width - 280.0,
            180.0,
            true,
        );
    });
    on!(ui, state, on_notify_save, |ui, state| {
        save_alerts(&ui, state);
    });
    on!(ui, state, on_notify_cancel, |ui, state| {
        state.borrow_mut().flex.clear();
        ui.set_flex_open(false);
    });
    on!(ui, state, on_save_preferences, |ui, state| {
        save_preferences(&ui, state);
    });
    on!(ui, state, on_save_profile, |ui, state| {
        save_profile(&ui, state);
    });
    on!(ui, state, on_profile_action, |ui, state, action| {
        profile_action(&ui, state, action.to_string());
    });
    on!(ui, state, on_security_action, |ui, state, action| {
        match action.as_str() {
            "enable" => enable_totp(&ui, state),
            "verify" => verify_totp(&ui, state, ui.get_security_code().to_string()),
            "disable" => ask_totp_code(&ui, state, "2fa-disable"),
            "regenerate" => ask_totp_code(&ui, state, "2fa-regenerate"),
            _ => {}
        }
    });
    on!(ui, state, on_token_action, |ui, state, action, name| {
        token_action(&ui, state, action.to_string(), name.to_string());
    });
    on!(ui, state, on_menu_reload, |ui, state| {
        reload(&ui, state);
    });
    on!(ui, state, on_menu_command, |ui, state, id| {
        if let Some(command) = shell::menu_command(&id) {
            run_shell_command(&ui, state, command);
        }
    });
    on!(ui, state, on_reorder_server, |ui, state, index, y| {
        reorder_server(&ui, state, index as usize, y);
    });
    on!(ui, state, on_menu_note, |ui, state, id| {
        if id.as_str() == "select-all" && menu_select_all(&ui) {
            return;
        }
        notice(&ui, i18n::notice(&id, &state.borrow().lang));
    });
    on!(ui, state, on_menu_copy, |ui, state| {
        route_menu_copy(&ui, state);
    });
    on!(ui, state, on_menu_paste, |ui, state| {
        apply_paste(&ui, state, current_focus(&ui));
    });
    {
        let weak = ui.as_weak();
        let shared = state.clone();
        ui.on_composer_paste(move || {
            let Some(app) = weak.upgrade() else {
                return 0;
            };
            let caught = catch_unwind(AssertUnwindSafe(|| {
                let clip = clipboard_contents();
                if paste::decide_paste(paste::FocusOwner::Composer, clip.kind())
                    == paste::PasteDecision::ComposerImage
                {
                    if let Clip::Image(bytes) = clip {
                        imgedit::open(&app, &shared, bytes);
                    }
                    1
                } else {
                    0
                }
            }));
            match caught {
                Ok(code) => code,
                Err(payload) => {
                    eprintln!(
                        "zocket: on_composer_paste panicked: {}",
                        panic_payload(payload.as_ref())
                    );
                    notice(&app, INTERNAL_ERROR);
                    // 0 lets the field keep the key. 1 would swallow a paste
                    // that never reached the queue.
                    0
                }
            }
        });
    }
    on!(ui, state, on_lightbox_close, |ui, state| {
        close_lightbox(&ui, state);
    });
    on!(ui, state, on_lightbox_prev, |ui, state| {
        step_lightbox(&ui, state, -1);
    });
    on!(ui, state, on_lightbox_next, |ui, state| {
        step_lightbox(&ui, state, 1);
    });
    on!(ui, state, on_lightbox_zoom_in, |ui, state| {
        let zoom = state.borrow().gallery.geom.zoom;
        lightbox_zoom(&ui, state, gallery::clamp_zoom(zoom) * 1.25, None);
    });
    on!(ui, state, on_lightbox_zoom_out, |ui, state| {
        let zoom = state.borrow().gallery.geom.zoom;
        lightbox_zoom(&ui, state, gallery::clamp_zoom(zoom) / 1.25, None);
    });
    on!(ui, state, on_lightbox_zoom_reset, |ui, state| {
        let zoom = state.borrow().gallery.geom.zoom;
        lightbox_zoom(&ui, state, gallery::toggled_zoom(zoom), None);
    });
    on!(ui, state, on_lightbox_download, |ui, state| {
        let (name, bytes) = {
            let st = state.borrow();
            (st.gallery.name.clone(), st.gallery.bytes.clone())
        };
        if !bytes.is_empty() {
            save_bytes(
                &ui,
                if name.is_empty() {
                    "image".into()
                } else {
                    name
                },
                bytes,
            );
        }
    });
    on!(ui, state, on_lightbox_wheel, |ui, state, delta, x, y| {
        let zoom = gallery::wheel_zoom(state.borrow().gallery.geom.zoom, delta);
        lightbox_zoom(&ui, state, zoom, Some((x, y)));
    });
    on!(ui, state, on_lightbox_drag, |ui, state, dx, dy| {
        let (img_w, img_h) = {
            let st = state.borrow();
            st.gallery
                .full
                .as_ref()
                .map(|image| (image.width() as f32, image.height() as f32))
                .unwrap_or((1.0, 1.0))
        };
        let (view_w, view_h, geom) = lightbox_view(&ui, state);
        let frame = gallery::Frame {
            img_w,
            img_h,
            view_w,
            view_h,
            margin: gallery::MARGIN,
        };
        let geom = gallery::drag_by(geom, dx, dy, &frame);
        state.borrow_mut().gallery.geom = geom;
        state.borrow_mut().gallery.view_w = 0.0;
        if state.borrow().gallery.full.is_some() {
            paint_lightbox(&ui, state);
        }
    });
    on!(ui, state, on_directory_tab, |ui, state, kind| {
        directory_tab(&ui, state, kind.to_string());
    });
    on!(ui, state, on_directory_sort_by, |ui, state, field| {
        directory_sort(&ui, state, field.to_string());
    });
    on!(ui, state, on_directory_open, |ui, state, key| {
        directory_open(&ui, state, key.to_string());
    });
    on!(ui, state, on_directory_load_more, |ui, state| {
        directory_more(&ui, state);
    });
    on!(ui, state, on_directory_query_edited, |ui, state, text| {
        directory_query(&ui, state, text.to_string());
    });
    on!(ui, state, on_admin_go, |ui, state, kind, id| {
        admin_go(&ui, state, kind.to_string(), id.to_string());
    });
    on!(ui, state, on_admin_extra_command, |ui, state, command| {
        admin_extra::command(&ui, state, command.to_string());
    });
    on!(ui, state, on_admin_extra_edited, |ui, state, id, value| {
        admin_extra::edited(&ui, state, id.to_string(), value.to_string());
    });
    on!(ui, state, on_admin_close, |ui, state| {
        let _ = state;
        ui.set_screen("main".into());
    });
    on!(ui, state, on_livechat_close, |ui, state| {
        livechat_ui::close_nav(&ui, state);
    });
    on!(ui, state, on_livechat_go, |ui, state, id| {
        livechat_ui::go(&ui, state, id.as_str());
    });
    on!(
        ui,
        state,
        on_livechat_filter,
        |ui, state, name, agent, status, from, to| {
            livechat_ui::apply_filter(
                &ui,
                state,
                name.as_str(),
                agent.as_str(),
                status.as_str(),
                from.as_str(),
                to.as_str(),
            );
        }
    );
    on!(ui, state, on_livechat_more, |ui, state| {
        livechat_ui::load_more(&ui, state);
    });
    on!(ui, state, on_livechat_open, |ui, state, id| {
        livechat_ui::open_chat(&ui, state, id.as_str());
    });
    on!(ui, state, on_livechat_remove, |ui, state, id| {
        livechat_ui::ask_remove(&ui, state, id.as_str());
    });
    on!(ui, state, on_livechat_queue_offline, |ui, state, id| {
        livechat_ui::toggle_offline(&ui, state, id.as_str());
    });
    on!(ui, state, on_livechat_manager_open, |ui, state, id| {
        livechat_ui::catalog_open(&ui, state, id.as_str());
    });
    on!(ui, state, on_livechat_manager_remove, |ui, state, id| {
        livechat_ui::catalog_ask_remove(&ui, state, id.as_str());
    });
    on!(ui, state, on_livechat_manager_new, |ui, state| {
        livechat_ui::catalog_new(&ui, state);
    });
    on!(ui, state, on_livechat_manager_back, |ui, state| {
        livechat_ui::catalog_back(&ui, state);
    });
    on!(
        ui,
        state,
        on_livechat_dept_save,
        |ui, state, enabled, name, description, show| {
            livechat_ui::save_department(
                &ui,
                state,
                enabled.as_str(),
                name.as_str(),
                description.as_str(),
                show.as_str(),
            );
        }
    );
    on!(
        ui,
        state,
        on_livechat_field_save,
        |ui, state, field, label, scope, visibility| {
            livechat_ui::save_field(
                &ui,
                state,
                field.as_str(),
                label.as_str(),
                scope.as_str(),
                visibility.as_str(),
            );
        }
    );
    on!(ui, state, on_livechat_agent_add, |ui, state, id| {
        livechat_ui::add_catalog_agent(&ui, state, id.as_str());
    });
    on!(ui, state, on_livechat_agent_remove, |ui, state, id| {
        livechat_ui::remove_catalog_agent(&ui, state, id.as_str());
    });
    on!(
        ui,
        state,
        on_livechat_agent_edit,
        |ui, state, id, count, order| {
            let _ = ui;
            livechat_ui::edit_catalog_agent(state, id.as_str(), count.as_str(), order.as_str());
        }
    );
    on!(
        ui,
        state,
        on_livechat_trigger_save,
        |ui, state, enabled, run_once, name, description| {
            livechat_ui::save_trigger(
                &ui,
                state,
                enabled.as_str(),
                run_once.as_str(),
                name.as_str(),
                description.as_str(),
            );
        }
    );
    on!(
        ui,
        state,
        on_livechat_trigger_part,
        |ui, state, kind, index, field, value| {
            let _ = ui;
            livechat_ui::edit_trigger_part(
                state,
                kind.as_str(),
                index,
                field.as_str(),
                value.as_str(),
            );
        }
    );
    on!(
        ui,
        state,
        on_livechat_user_add,
        |ui, state, role, username| {
            livechat_ui::add_user(&ui, state, role.as_str(), username.as_str());
        }
    );
    on!(
        ui,
        state,
        on_livechat_user_query,
        |ui, state, role, term| {
            livechat_ui::query_user(&ui, state, role.as_str(), term.as_str());
        }
    );
    on!(ui, state, on_livechat_user_pick, |ui, state, username| {
        livechat_ui::pick_user(&ui, state, username.as_str());
    });
    on!(ui, state, on_livechat_user_move, |ui, state, delta| {
        livechat_ui::move_suggest(&ui, state, delta);
    });
    on!(ui, state, on_livechat_user_dismiss, |ui, state| {
        livechat_ui::clear_suggests(&ui, state);
    });
    on!(ui, state, on_livechat_appearance, |ui, state, payload| {
        livechat_ui::appearance_message(&ui, state, payload.as_str());
    });
    on!(ui, state, on_livechat_copy, |ui, state, text| {
        livechat_ui::copy_install_script(&ui, state, text.as_str());
    });
    on!(ui, state, on_livechat_desk, |ui, state, action, a, b, c| {
        livechat_ui::desk(
            &ui,
            state,
            action.as_str(),
            a.as_str(),
            b.as_str(),
            c.as_str(),
        );
    });
    on!(ui, state, on_knowledge_pick, |ui, state, id| {
        livechat_ui::pick_knowledge(&ui, state, id.as_str());
    });
    {
        let weak = ui.as_weak();
        let shared = state.clone();
        ui.on_livechat_office(move |action, key, value| {
            let Some(app) = weak.upgrade() else {
                return 0;
            };
            let caught = catch_unwind(AssertUnwindSafe(|| {
                livechat_ui::office_act(
                    &app,
                    &shared,
                    action.as_str(),
                    key.as_str(),
                    value.as_str(),
                )
            }));
            match caught {
                Ok(code) => code,
                Err(payload) => {
                    eprintln!(
                        "zocket: on_livechat_office panicked: {}",
                        panic_payload(payload.as_ref())
                    );
                    notice(&app, INTERNAL_ERROR);
                    // 0 is the clock "reject" / no-op that `office_act` already uses.
                    0
                }
            }
        });
    }
    // Pure: used from color bindings. A notice during layout is unsafe,
    // so a panic returns the same transparent color as an unparsable value.
    ui.on_livechat_hex(|text| {
        let caught = catch_unwind(AssertUnwindSafe(|| {
            match zocket_protocol::css_color(text.as_str()) {
                Some((red, green, blue)) => slint::Color::from_rgb_u8(red, green, blue),
                None => slint::Color::from_argb_u8(0, 0, 0, 0),
            }
        }));
        match caught {
            Ok(color) => color,
            Err(payload) => {
                eprintln!(
                    "zocket: on_livechat_hex panicked: {}",
                    panic_payload(payload.as_ref())
                );
                slint::Color::from_argb_u8(0, 0, 0, 0)
            }
        }
    });
    on!(ui, state, on_past_open, |ui, state, id| {
        livechat_ui::open_past(&ui, state, id.as_str());
    });
    on!(ui, state, on_visitor_action, |ui, state, id| {
        livechat_ui::visitor_action(&ui, state, id.as_str());
    });
    on!(
        ui,
        state,
        on_visitor_save,
        |ui, state, name, email, phone, topic, tags| {
            livechat_ui::save_edit(
                &ui,
                state,
                name.as_str(),
                email.as_str(),
                phone.as_str(),
                topic.as_str(),
                tags.as_str(),
            );
        }
    );
    on!(ui, state, on_visitor_pick, |ui, state, kind, id| {
        livechat_ui::pick_forward(&ui, state, kind.as_str(), id.as_str());
    });
    on!(ui, state, on_visitor_link, |ui, state, url| {
        let _ = state;
        let url = url.to_string();
        if url.starts_with("https://") || url.starts_with("http://") {
            let _ = opener::open(url);
        }
        let _ = ui;
    });
    on!(ui, state, on_admin_refresh, |ui, state| {
        if state.borrow().admin.page == "logs" {
            {
                let mut st = state.borrow_mut();
                st.admin.logs_ready = false;
                st.admin.logs_gen += 1;
            }
            view::admin(&ui, state);
            load_admin_logs(state);
        } else {
            refresh_admin_stats(&ui, state);
        }
    });
    on!(
        ui,
        state,
        on_admin_setting_edited,
        |ui, state, id, value| {
            admin_setting_edited(&ui, state, id.to_string(), value.to_string());
        }
    );
    on!(ui, state, on_admin_setting_command, |ui, state, command| {
        admin_setting_command(&ui, state, command.to_string());
    });
    on!(
        ui,
        state,
        on_admin_permission_toggle,
        |ui, state, permission, role| {
            admin_permission_toggle(&ui, state, permission.to_string(), role.to_string());
        }
    );
    on!(ui, state, on_admin_pick_role, |ui, state, id| {
        open_admin_role(&ui, state, id.to_string());
    });
    on!(ui, state, on_admin_role_command, |ui, state, command| {
        admin_role_command(&ui, state, command.to_string());
    });
    on!(ui, state, on_admin_pick_integration, |ui, state, id| {
        if state.borrow().admin.page == "oauth-apps" {
            open_oauth_app(&ui, state, id.to_string());
        } else {
            open_admin_integration(&ui, state, id.to_string());
        }
    });
    on!(
        ui,
        state,
        on_admin_integration_command,
        |ui, state, command| {
            admin_integration_command(&ui, state, command.to_string());
        }
    );
    on!(ui, state, on_admin_mailer_send, |ui, state| {
        send_admin_mail(&ui, state);
    });
    on!(
        ui,
        state,
        on_admin_history_scrolled,
        |ui, state, previous, y, visible, content| {
            admin_history_scrolled(&ui, state, previous, y, visible, content);
        }
    );
    on!(ui, state, on_admin_copy_text, |_ui, _state, text| {
        let _ = arboard::Clipboard::new().and_then(|mut clip| clip.set_text(text.to_string()));
    });
    on!(ui, state, on_admin_query_edited, |ui, state, text| {
        admin_query(&ui, state, text.to_string());
    });
    on!(ui, state, on_admin_settings_edited, |ui, state, text| {
        state.borrow_mut().admin.settings_filter = text.to_string();
        view::admin(&ui, state);
    });
    on!(ui, state, on_admin_load_more, |ui, state| {
        admin_more(&ui, state);
    });
    on!(ui, state, on_admin_room_type, |ui, state, kind| {
        admin_room_type(&ui, state, kind.to_string());
    });
    on!(ui, state, on_admin_docs, |_ui, _state| {
        let _ = opener::open(view::oplog_docs_url());
    });
    on!(ui, state, on_admin_pick_user, |ui, state, id| {
        open_admin_user(&ui, state, id.to_string());
    });
    on!(ui, state, on_admin_pick_room, |ui, state, id| {
        open_admin_room(&ui, state, id.to_string());
    });
    on!(ui, state, on_admin_pick_emoji, |ui, state, id| {
        open_admin_emoji(&ui, state, id.to_string());
    });
    on!(ui, state, on_admin_pick_sound, |ui, state, id| {
        open_admin_sound(&ui, state, id.to_string());
    });
    on!(ui, state, on_admin_play_sound, |ui, state, id| {
        let _ = ui;
        play_admin_sound(state, id.to_string());
    });
    on!(ui, state, on_admin_room_command, |ui, state, command| {
        admin_room_command(&ui, state, command.to_string());
    });
    on!(ui, state, on_admin_user_command, |ui, state, command| {
        admin_user_command(&ui, state, command.to_string());
    });
    on!(ui, state, on_create_cancel, |ui, state| {
        let _ = state;
        ui.set_screen("main".into());
    });
    on!(ui, state, on_create_toggle_private, |ui, state, on| {
        if !on {
            ui.set_create_encrypted(false);
            // The fieldset unmounts. The token list does not survive that.
            state.borrow_mut().create.tokens.clear();
            view::create_form(&ui, state);
        }
        refresh_create_flags(&ui, state);
    });
    on!(ui, state, on_create_toggle_broadcast, |ui, state, on| {
        let _ = state;
        if on {
            ui.set_create_read_only(true);
            ui.set_create_encrypted(false);
        }
    });
    on!(ui, state, on_create_toggle_tokens, |ui, state, on| {
        if !on {
            state.borrow_mut().create.tokens.clear();
            view::create_form(&ui, state);
        }
        refresh_create_flags(&ui, state);
    });
    on!(
        ui,
        state,
        on_create_add_token,
        |ui, state, token, balance| {
            create_add_token(&ui, state, token.to_string(), balance.to_string());
        }
    );
    on!(ui, state, on_create_remove_token, |ui, state, token| {
        create_remove_token(&ui, state, token.to_string());
    });
    on!(ui, state, on_create_name_edited, |ui, state, text| {
        create_name_edited(&ui, state, text.to_string());
    });
    on!(ui, state, on_create_user_edited, |ui, state, text| {
        create_user_edited(&ui, state, text.to_string());
    });
    on!(ui, state, on_create_pick, |ui, state, username| {
        create_pick(&ui, state, username.to_string());
    });
    on!(ui, state, on_create_remove, |ui, state, username| {
        create_remove(&ui, state, username.to_string());
    });
    on!(ui, state, on_create_submit, |ui, state| {
        create_submit(&ui, state);
    });
}

struct Loaded {
    session: Rc0743Session,
    rooms: Vec<Room>,
    me: Value,
    prefs: Map<String, Value>,
    permissions: HashSet<String>,
    commands: Vec<SlashCommand>,
    settings: HashMap<String, Value>,
    presence: HashMap<String, String>,
}

/// `Theme.room-header`. The message list starts under this band.
const ROOM_HEADER_PX: f32 = 62.0;

const PUBLIC_SETTINGS: &[&str] = &[
    "Site_Name",
    "UI_Use_Real_Name",
    "OTR_Enable",
    "Store_Last_Message",
    "Message_GroupingPeriod",
    "Language",
    "Message_AllowEditing",
    "Message_AllowEditing_BlockEditInMinutes",
    "Message_AllowDeleting",
    "Message_AllowDeleting_BlockDeleteInMinutes",
    "Message_AllowPinning",
    "Message_AllowStarring",
    "UTF8_Names_Validation",
    "FileUpload_Enabled",
    "FileUpload_Enabled_Direct",
    "FileUpload_MaxFileSize",
    "FileUpload_MediaTypeWhiteList",
    "UI_Allow_room_names_with_special_chars",
    "Accounts_Directory_DefaultView",
    "E2E_Enable",
    "RetentionPolicy_Enabled",
    "RetentionPolicy_AppliesToChannels",
    "RetentionPolicy_AppliesToGroups",
    "RetentionPolicy_AppliesToDMs",
    "RetentionPolicy_MaxAge_Channels",
    "RetentionPolicy_MaxAge_Groups",
    "RetentionPolicy_MaxAge_DMs",
    "RetentionPolicy_ExcludePinned",
    "RetentionPolicy_FilesOnly",
    "Accounts_TwoFactorAuthentication_Enabled",
    "Message_AllowUnrecognizedSlashCommand",
    "InternalHubot_Username",
    "Message_Read_Receipt_Enabled",
    "Message_Read_Receipt_Store_Users",
    "API_Embed",
    "API_EmbedDisabledFor",
    "UserData_EnableDownload",
    "Message_ShowFormattingTips",
    "Markdown_Parser",
    "Katex_Enabled",
    "Katex_Dollar_Syntax",
    "Katex_Parenthesis_Syntax",
    "Webdav_Integration_Enabled",
    "UI_Click_Direct_Message",
    "Jitsi_Enabled",
    "Jitsi_Domain",
    "Jitsi_URL_Room_Prefix",
    "Jitsi_SSL",
    "Jitsi_Open_New_Window",
    "Jitsi_Enable_Channels",
    "uniqueID",
    "bigbluebutton_Enabled",
    "bigbluebutton_enable_d",
    "bigbluebutton_enable_p",
    "bigbluebutton_enable_c",
    "Livechat_enabled",
    "Livechat_Routing_Method",
    "Livechat_show_queue_list_link",
    "Livestream_enabled",
    "Broadcasting_enabled",
    "Broadcasting_media_server_url",
    "Site_Url",
    "Layout_Home_Title",
    "Layout_Home_Body",
];

pub fn strings(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(|v| v.as_array())
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

struct LoginMiss {
    message: String,
    /// Set for the password form (`loginWithPassword`, LDAP, Crowd). URL
    /// logins leave this empty so a failure is not rewritten as the form toast.
    kind: Option<zocket_protocol::LoginKind>,
}

fn load(server: &str, user: &str, pass: &str, code: Option<String>) -> Result<Loaded, LoginMiss> {
    match Rc0743Session::login_for_form(server, user, pass, code.as_deref()) {
        Ok(session) => loaded_from(session).map_err(|message| LoginMiss {
            message,
            kind: None,
        }),
        Err(err) => Err(LoginMiss {
            kind: Some(err.kind),
            message: err.message,
        }),
    }
}

fn load_token(server: &str, token: &str) -> Result<Loaded, LoginMiss> {
    match Rc0743Session::login_with_token(server, token) {
        Ok(session) => loaded_from(session).map_err(|message| LoginMiss {
            message,
            kind: None,
        }),
        Err(err) => Err(LoginMiss {
            message: err.to_string(),
            kind: None,
        }),
    }
}

fn load_saml(server: &str, token: &str) -> Result<Loaded, LoginMiss> {
    match Rc0743Session::login_with_saml(server, token) {
        Ok(session) => loaded_from(session).map_err(|message| LoginMiss {
            message,
            kind: None,
        }),
        Err(err) => Err(LoginMiss {
            message: err.to_string(),
            kind: None,
        }),
    }
}

fn load_link(link: zocket_protocol::LoginLink) -> Result<Loaded, LoginMiss> {
    let server = link.server().to_string();
    match link {
        zocket_protocol::LoginLink::ServiceToken { token, .. } => load_token(&server, &token),
        zocket_protocol::LoginLink::ResumeToken { token, .. } => load_resume(&server, &token)
            .map_err(|message| LoginMiss {
                message,
                kind: None,
            }),
        zocket_protocol::LoginLink::SamlCredential { token, .. } => load_saml(&server, &token),
    }
}

fn load_resume(server: &str, token: &str) -> Result<Loaded, String> {
    let session = Rc0743Session::resume(server, token).map_err(|err| err.to_string())?;
    loaded_from(session)
}

fn loaded_from(session: Rc0743Session) -> Result<Loaded, String> {
    let rooms = session.rooms().map_err(|err| err.to_string())?;
    let me = session.get_json("/api/v1/me").unwrap_or(Value::Null);
    let prefs = session
        .get_json("/api/v1/users.getPreferences")
        .ok()
        .and_then(|body| body.get("preferences").and_then(|v| v.as_object()).cloned())
        .unwrap_or_default();
    let my_roles = strings(me.get("roles"));
    let mut permissions = HashSet::new();
    if let Ok(body) = session.get_json("/api/v1/permissions.listAll") {
        for permission in body
            .get("update")
            .and_then(|v| v.as_array())
            .into_iter()
            .flatten()
        {
            let roles = strings(permission.get("roles"));
            if roles.iter().any(|role| my_roles.contains(role)) {
                if let Some(id) = permission.get("_id").and_then(|v| v.as_str()) {
                    permissions.insert(id.to_string());
                }
            }
        }
    }
    let mut settings = HashMap::new();
    let query = json!({"_id": {"$in": PUBLIC_SETTINGS}}).to_string();
    let path = format!(
        "/api/v1/settings.public?count=100&query={}",
        url_encode(&query)
    );
    if let Ok(body) = session.get_json(&path) {
        for setting in body
            .get("settings")
            .and_then(|v| v.as_array())
            .into_iter()
            .flatten()
        {
            if let (Some(id), Some(value)) = (
                setting.get("_id").and_then(|v| v.as_str()),
                setting.get("value"),
            ) {
                settings.insert(id.to_string(), value.clone());
            }
        }
    }
    let commands = session
        .slash_commands()
        .unwrap_or_else(|_| zocket_protocol::client_slash_commands());
    let mut presence = HashMap::new();
    if let Some(status) = zocket_protocol::read_status(&me) {
        if let Some(name) = me.get("username").and_then(|v| v.as_str()) {
            presence.insert(name.to_string(), status);
        }
    }
    Ok(Loaded {
        session,
        rooms,
        me,
        prefs,
        permissions,
        commands,
        settings,
        presence,
    })
}

/// `login/footer.js` suggestion from the current `userLanguage` and `Language`.
fn login_suggestion(st: &State) -> Option<String> {
    let current = if st.user_language.is_empty() {
        None
    } else {
        Some(st.user_language.as_str())
    };
    let server = st.settings.get("Language").and_then(|value| value.as_str());
    i18n::suggested_login_language(current, server)
}

fn paint_login_language(ui: &App, _state: &Shared) {
    // No language switch to offer while Japanese is fixed.
    ui.set_login_language_label("".into());
}

fn set_ui_language(ui: &App, state: &Shared, code: &str, picked: bool) {
    // Japanese is fixed for now (see `i18n::DEFAULT_LANGUAGE`); the requested
    // code is remembered for the future settings choice, not applied.
    let filtered = i18n::filter_language(code);
    let ui_lang = i18n::DEFAULT_LANGUAGE;
    {
        let mut st = state.borrow_mut();
        st.user_language = filtered.clone();
        st.lang = ui_lang.into();
        if picked {
            st.login_lang_picked = true;
        }
        if st.persist_hosts {
            st.hosts.user_language = filtered;
            st.hosts.save();
        }
    }
    ui.global::<T>().set_lang(ui_lang.into());
    present::refresh_words(ui);
    paint_login_language(ui, state);
}

/// `defaultUserLanguage`: the server `Language` setting, else the OS language.
fn apply_default_user_language(ui: &App, state: &Shared) {
    let code = {
        let st = state.borrow();
        match st.settings.get("Language").and_then(|value| value.as_str()) {
            Some(server) if !server.is_empty() => i18n::filter_language(server),
            _ => i18n::DEFAULT_LANGUAGE.to_string(),
        }
    };
    set_ui_language(ui, state, &code, false);
}

fn switch_login_language(ui: &App, state: &Shared) {
    let suggested = login_suggestion(&state.borrow());
    let Some(code) = suggested else {
        return;
    };
    set_ui_language(ui, state, &code, true);
}

/// Show `.js-switch-language`, and load public `Language` when it is not known yet.
fn prepare_login_language(ui: &App, state: &Shared) {
    if state.borrow().screen_script.is_some() {
        paint_login_language(ui, state);
        return;
    }
    let (have, picked, logged_out, server, gen) = {
        let st = state.borrow();
        (
            st.settings.contains_key("Language"),
            st.login_lang_picked,
            st.session.is_none(),
            st.server.clone(),
            st.login_lang_gen,
        )
    };
    if have {
        if logged_out && !picked {
            apply_default_user_language(ui, state);
        } else {
            paint_login_language(ui, state);
        }
        return;
    }
    paint_login_language(ui, state);
    if server.is_empty() || !logged_out {
        return;
    }
    background(
        move || {
            let language = zocket_protocol::public_json(
                &server,
                &zocket_protocol::public_setting_path("Language"),
            )
            .ok()
            .and_then(|body| zocket_protocol::public_setting_string(&body, "Language"));
            (gen, language)
        },
        |ui, state, (gen, language)| {
            if state.borrow().login_lang_gen != gen {
                return;
            }
            if let Some(language) = language {
                if state.borrow().session.is_none() {
                    state
                        .borrow_mut()
                        .settings
                        .insert("Language".into(), json!(language));
                }
            }
            let apply = {
                let st = state.borrow();
                st.session.is_none()
                    && !st.login_lang_picked
                    && st.settings.contains_key("Language")
            };
            if apply {
                apply_default_user_language(ui, state);
            } else {
                paint_login_language(ui, state);
            }
        },
    );
}

pub fn url_encode(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

fn preferred_host(book: &hosts::Book) -> Option<String> {
    if book.hosts.iter().any(|host| host.url == book.active) {
        return Some(book.active.clone());
    }
    book.hosts.first().map(|host| host.url.clone())
}

fn open_add_server(ui: &App, state: &Shared) {
    cancel_iframe_login(state);
    state.borrow_mut().hosts.active.clear();
    ui.set_add_phase("idle".into());
    ui.set_add_failure("".into());
    ui.set_add_url("".into());
    ui.set_screen("add-server".into());
    ui.set_popover_open(false);
    view::servers(ui, state);
}

fn host_at(state: &Shared, index: usize) -> Option<String> {
    let st = state.borrow();
    if st.hosts.hosts.is_empty() && !st.server.is_empty() && index == 0 {
        return Some(st.server.clone());
    }
    st.hosts.hosts.get(index).map(|host| host.url.clone())
}

fn select_server(ui: &App, state: &Shared, index: usize) {
    let Some(url) = host_at(state, index) else {
        return;
    };
    let loaded_here = {
        let st = state.borrow();
        st.loaded && st.server == url
    };
    {
        let mut st = state.borrow_mut();
        st.hosts.active = url.clone();
        if st.persist_hosts {
            st.hosts.save();
        }
    }
    if loaded_here {
        cancel_iframe_login(state);
        ui.set_screen("main".into());
        view::servers(ui, state);
        return;
    }
    switch_server(ui, state, url);
}

fn switch_server(ui: &App, state: &Shared, url: String) {
    let previous = state.borrow().server.clone();
    if previous != url {
        if let Some(session) = state.borrow_mut().session.take() {
            session.shutdown();
        }
        let mut st = state.borrow_mut();
        st.trail.clear();
        st.rooms.clear();
        st.messages.clear();
        st.kept.close_all();
        st.selected.clear();
        st.loaded = false;
        st.server = url.clone();
        st.desktop_permission = stored_desktop_permission(&st.hosts, &url);
        st.audio_assets = zocket_protocol::builtin_assets();
        st.sound_cache.clear();
        // Public `Language` belongs to the server we just left. The login
        // footer reads it again for the server we are opening.
        st.settings.remove("Language");
        st.login_lang_picked = false;
        st.login_lang_gen = st.login_lang_gen.wrapping_add(1);
    }
    ui.set_server_url(url.clone().into());
    ui.set_password_field("".into());
    ui.set_login_error("".into());
    ui.set_room_open(false);
    ui.set_flex_open(false);
    close_lightbox(ui, state);
    let (username, kind, blob) = {
        let st = state.borrow();
        let host = st.hosts.hosts.iter().find(|host| host.url == url);
        (
            host.map(|host| host.username.clone()).unwrap_or_default(),
            host.map(|host| host.token_kind.clone()).unwrap_or_default(),
            host.map(|host| host.token_blob.clone()).unwrap_or_default(),
        )
    };
    if !username.is_empty() {
        ui.set_username_field(username.clone().into());
    }
    view::servers(ui, state);
    load_branding(ui, state);
    if let Some(token) = secret::open(&kind, &blob) {
        begin_resume(ui, state, url, username, token);
    } else {
        ui.set_ask_server(false);
        ui.set_screen("login".into());
        begin_iframe_login(
            state,
            zocket_protocol::IframeMoment::Startup {
                stored_login_token: false,
            },
        );
    }
    prepare_login_language(ui, state);
}

fn open_server_menu(ui: &App, state: &Shared, index: usize) {
    let Some(url) = host_at(state, index) else {
        return;
    };
    state.borrow_mut().menu_url = url;
    let y = 14.0 + 58.0 * index as f32;
    view::open_popover(ui, state, "server", 4.0, y, false);
}

fn server_url_missing(ask_server: bool, url: &str) -> bool {
    ask_server && url.trim().is_empty()
}

fn submit_server(ui: &App, state: &Shared, raw: String) {
    let raw = raw.trim().to_string();
    // An empty field does not fall back to a default server: the user must
    // enter the server they want to connect to.
    if raw.is_empty() {
        ui.set_add_phase("invalid".into());
        ui.set_add_failure("invalid".into());
        return;
    }
    begin_check(ui, state, raw, true);
}

fn check_server(ui: &App, state: &Shared, raw: String) {
    let raw = raw.trim().to_string();
    if raw.is_empty() {
        ui.set_add_phase("idle".into());
        ui.set_add_failure("".into());
        return;
    }
    begin_check(ui, state, raw, false);
}

fn begin_check(ui: &App, state: &Shared, input: String, submit: bool) {
    ui.set_add_phase("validating".into());
    ui.set_add_failure("".into());
    let gen = {
        let mut st = state.borrow_mut();
        st.add_gen = st.add_gen.wrapping_add(1);
        st.add_gen
    };
    // A login URL is checked on its origin. The typed text stays in the field
    // until Connect, so a Japanese IME preedit is not rewritten.
    let link = zocket_protocol::parse_login_link(&input);
    let probe = link
        .as_ref()
        .map(|link| link.server().to_string())
        .unwrap_or(input);
    background(
        move || {
            let result =
                zocket_protocol::validate_server(&probe, std::time::Duration::from_millis(2000));
            (result, submit, gen, link)
        },
        apply_server_check,
    );
}

fn apply_server_check(
    ui: &App,
    state: &Shared,
    payload: (
        Result<AddedHost, HostFailure>,
        bool,
        u64,
        Option<zocket_protocol::LoginLink>,
    ),
) {
    let (result, submit, gen, link) = payload;
    if state.borrow().add_gen != gen {
        return;
    }
    match result {
        Ok(host) => {
            ui.set_add_phase("idle".into());
            ui.set_add_failure("".into());
            if link.is_some() && !submit {
                return;
            }
            if let Some(link) = link {
                ui.set_add_url("".into());
                accept_login_link(ui, state, host, link);
            } else if submit {
                ui.set_add_url("".into());
                remember_host(ui, state, host);
            } else {
                ui.set_add_url(host.url.into());
            }
        }
        Err(HostFailure::Empty) => {
            ui.set_add_phase("idle".into());
            ui.set_add_failure("".into());
        }
        Err(failure) => {
            ui.set_add_phase("invalid".into());
            ui.set_add_failure(failure_code(failure).into());
        }
    }
}

fn failure_code(failure: HostFailure) -> &'static str {
    match failure {
        HostFailure::Timeout => "timeout",
        HostFailure::BasicAuth => "auth",
        HostFailure::Offline => "offline",
        HostFailure::Empty => "",
        HostFailure::Invalid => "invalid",
    }
}

fn store_host(state: &Shared, host: &AddedHost) -> String {
    let url = host.url.clone();
    let mut st = state.borrow_mut();
    let title = st
        .hosts
        .hosts
        .iter()
        .find(|item| item.url == host.url)
        .map(|item| item.title.clone())
        .unwrap_or_else(|| host.title.clone());
    st.hosts.remember(url.clone(), title, host.username.clone());
    st.hosts.active = url.clone();
    if st.persist_hosts {
        st.hosts.save();
    }
    url
}

fn remember_host(ui: &App, state: &Shared, host: AddedHost) {
    let url = store_host(state, &host);
    if state.borrow().loaded && state.borrow().server == url {
        ui.set_screen("main".into());
        view::servers(ui, state);
        return;
    }
    switch_server(ui, state, url);
}

/// Connect on a login URL: `/login-token/:token`, `?resumeToken=`, or
/// `/home?saml_idp_credentialToken=`.
fn accept_login_link(ui: &App, state: &Shared, host: AddedHost, link: zocket_protocol::LoginLink) {
    cancel_iframe_login(state);
    let url = store_host(state, &host);
    let previous = state.borrow().server.clone();
    if previous != url {
        if let Some(session) = state.borrow_mut().session.take() {
            session.shutdown();
        }
        let mut st = state.borrow_mut();
        st.trail.clear();
        st.rooms.clear();
        st.messages.clear();
        st.kept.close_all();
        st.selected.clear();
        st.loaded = false;
        st.settings.remove("Language");
        st.login_lang_picked = false;
        st.login_lang_gen = st.login_lang_gen.wrapping_add(1);
    }
    state.borrow_mut().server = url.clone();
    ui.set_server_url(url.clone().into());
    ui.set_password_field("".into());
    ui.set_login_error("".into());
    ui.set_login_notice("".into());
    ui.set_ask_server(false);
    ui.set_login_busy(true);
    ui.set_room_open(false);
    ui.set_flex_open(false);
    close_lightbox(ui, state);
    ui.set_screen("login".into());
    view::servers(ui, state);
    prepare_login_language(ui, state);
    let _ = bump_confirm(state);
    background(move || load_link(link), finish_login);
}

fn remember_signed_in(state: &Shared) {
    let Some(session) = session(state) else {
        return;
    };
    let auth = session.auth().clone();
    if auth.server.is_empty() || !state.borrow().persist_hosts {
        return;
    }
    let sealed = secret::seal(&auth.token);
    let mut st = state.borrow_mut();
    let title = st
        .hosts
        .hosts
        .iter()
        .find(|host| host.url == auth.server)
        .map(|host| host.title.clone())
        .unwrap_or_else(|| auth.server.clone());
    let (kind, blob) = match sealed {
        Some(sealed) => (sealed.kind, sealed.blob),
        None => (String::new(), String::new()),
    };
    st.hosts.set_session(
        auth.server.clone(),
        title,
        auth.username,
        auth.user_id,
        kind,
        blob,
    );
    st.hosts.active = auth.server;
    st.hosts.save();
}

fn reload_menu_server(ui: &App, state: &Shared) {
    let url = state.borrow().menu_url.clone();
    let current = state.borrow().loaded && state.borrow().server == url;
    if current {
        reload(ui, state);
        return;
    }
    if let Some(index) = state
        .borrow()
        .hosts
        .hosts
        .iter()
        .position(|host| host.url == url)
    {
        select_server(ui, state, index);
    }
}

fn remove_menu_server(ui: &App, state: &Shared) {
    let url = state.borrow().menu_url.clone();
    if url.is_empty() {
        return;
    }
    let was_session = state.borrow().server == url;
    {
        let mut st = state.borrow_mut();
        st.hosts.remove(&url);
        if st.persist_hosts {
            st.hosts.save();
        }
    }
    if was_session {
        if let Some(session) = state.borrow_mut().session.take() {
            session.shutdown();
        }
        let mut st = state.borrow_mut();
        st.trail.clear();
        st.rooms.clear();
        st.messages.clear();
        st.kept.close_all();
        st.selected.clear();
        st.loaded = false;
        st.server.clear();
    }
    state.borrow_mut().hosts.active.clear();
    if state.borrow().persist_hosts {
        state.borrow().hosts.save();
    }
    ui.set_add_phase("idle".into());
    ui.set_add_failure("".into());
    ui.set_room_open(false);
    ui.set_flex_open(false);
    ui.set_screen("add-server".into());
    view::servers(ui, state);
}

/// The About dialog's check. 2.17.11 asks electron-updater; this app has no
/// update feed, so the result is the same string the dialog shows when the
/// feed has nothing to install.
fn check_for_updates(ui: &App, state: &Shared) {
    ui.set_about_status("checking".into());
    let skip = state.borrow().hosts.update_skip.clone();
    background(
        move || update::check(&skip),
        |ui, state, found| {
            match found {
                Some(info) => {
                    ui.set_about_status("".into());
                    prompt_update(ui, state, info);
                }
                None => ui.set_about_status("none".into()),
            }
        },
    );
}

/// Tray-menu manual check: ignores the skipped version too, shows the
/// window, and always reports the result.
pub fn check_updates_from_tray() {
    let context = CONTEXT.with(|context| {
        context
            .borrow()
            .as_ref()
            .map(|(weak, state)| (weak.clone(), state.clone()))
    });
    let Some((weak, state)) = context else {
        return;
    };
    let Some(ui) = weak.upgrade() else {
        return;
    };
    present::show_main_window(&ui);
    update::log_update("tray manual update check");
    notice(&ui, "アップデートを確認しています…");
    let _ = state;
    background(
        move || update::check_detailed(""),
        |ui, state, found| {
            update::log_update(&format!(
                "tray manual update check result: {}",
                match &found {
                    Ok(Some(info)) => format!("update {}", info.version),
                    Ok(None) => "up to date".to_string(),
                    Err(err) => format!("error {err}"),
                }
            ));
            match found {
            Ok(Some(info)) => prompt_update(ui, state, info),
            Ok(None) => show_modal(
                ui,
                state,
                "announcement",
                "アップデート",
                &format!(
                    "最新バージョンです（{}）。",
                    update::display_version()
                ),
                "OK",
                "",
                false,
                false,
                "",
            ),
            Err(err) => show_modal(
                ui,
                state,
                "announcement",
                "アップデート",
                &format!("アップデートを確認できませんでした: {err}"),
                "OK",
                "",
                false,
                false,
                "",
            ),
            }
        },
    );
}

/// Check on every startup (About checkbox gates it; a skipped version
/// stays skipped until a newer one appears).
fn maybe_check_updates(ui: &App, state: &Shared) {
    let (enabled, skip) = {
        let st = state.borrow();
        (
            st.hosts.check_on_start && st.persist_hosts,
            st.hosts.update_skip.clone(),
        )
    };
    if !enabled {
        return;
    }
    let _ = ui;
    background_prio(
        jobs::Priority::Background,
        move || update::check(&skip),
        |ui, state, found| {
            if let Some(info) = found {
                prompt_update(ui, state, info);
            }
        },
    );
}

fn prompt_update(ui: &App, state: &Shared, info: update::UpdateInfo) {
    // Friendly card (UpdateDialog), not the warning Modal: logo,
    // version pills, release-notes summary, 今すぐ更新 / 後で, and
    // skip as a small text button. 後で keeps the prompt for the
    // next check; only スキップ records the skipped tag.
    ui.set_update_current(format!("v{}", update::display_version()).into());
    ui.set_update_new(format!("v{}", info.version).into());
    ui.set_update_notes(
        update::notes_summary(&info.notes)
            .iter()
            .map(|line| format!("• {line}"))
            .collect::<Vec<_>>()
            .join("\n")
            .into(),
    );
    state.borrow_mut().pending_update = Some(info);
    ui.set_update_open(true);
}

fn install_update(ui: &App, state: &Shared, info: update::UpdateInfo) {
    notice(ui, "アップデートをダウンロードしています…");
    background(
        move || update::install(&info),
        |ui, state, result| match result {
            Ok(script) => {
                update::launch_script(&script);
                let _ = slint::quit_event_loop();
            }
            Err(err) => show_modal(
                ui,
                state,
                "announcement",
                "アップデート",
                &format!("アップデートに失敗しました: {err}"),
                "OK",
                "",
                false,
                false,
                "",
            ),
        },
    );
}

fn start_login(ui: &App, state: &Shared) {
    start_session(ui, state, None);
}

/// `loginServices` after the server field has sat still for a moment.
/// The username and password fields are not rewritten.
fn refresh_login_services(ui: &App, state: &Shared) {
    if ui.get_screen().as_str() != "login" {
        return;
    }
    let url = ui.get_server_url().to_string();
    let now = std::time::Instant::now();
    let gen = {
        let mut st = state.borrow_mut();
        if url != st.services_seen {
            st.services_seen = url.clone();
            st.services_seen_at = now;
            return;
        }
        let http = url.starts_with("http://") || url.starts_with("https://");
        if !http {
            if !st.services.is_empty() || !st.services_loaded_for.is_empty() {
                st.services.clear();
                st.service_settings.clear();
                st.services_loaded_for.clear();
                drop(st);
                show_login_services(ui, &[]);
            }
            return;
        }
        if url == st.services_loaded_for {
            return;
        }
        if now.duration_since(st.services_seen_at) < std::time::Duration::from_millis(400) {
            return;
        }
        st.services_gen = st.services_gen.wrapping_add(1);
        st.services_loaded_for = url.clone();
        st.services_gen
    };
    let settings_path = zocket_protocol::login_service_settings_path();
    background(
        move || {
            let configurations =
                zocket_protocol::public_json(&url, zocket_protocol::service_configurations_path())
                    .unwrap_or(serde_json::Value::Null);
            let settings_body = zocket_protocol::public_json(&url, &settings_path)
                .unwrap_or(serde_json::Value::Null);
            (
                gen,
                url,
                zocket_protocol::login_services(&configurations),
                zocket_protocol::login_service_settings(&settings_body),
            )
        },
        |ui, state, (gen, url, services, settings)| {
            if state.borrow().services_gen != gen {
                return;
            }
            if ui.get_server_url().as_str() != url {
                return;
            }
            show_login_services(ui, &services);
            let mut st = state.borrow_mut();
            st.services = services;
            st.service_settings = settings;
        },
    );
}

fn show_login_services(ui: &App, services: &[zocket_protocol::LoginService]) {
    let rows = services
        .iter()
        .map(|service| LoginServiceButton {
            label: service.caption().into(),
            background: css_color(
                service.background(),
                slint::Color::from_rgb_u8(0x1d, 0x74, 0xf5),
            ),
            foreground: css_color(
                service.foreground(),
                slint::Color::from_rgb_u8(0xff, 0xff, 0xff),
            ),
        })
        .collect();
    ui.set_login_services(model(rows));
}

fn css_color(text: &str, fallback: slint::Color) -> slint::Color {
    let hex = text.trim().trim_start_matches('#');
    let owned = if hex.len() == 3 {
        hex.chars().flat_map(|ch| [ch, ch]).collect::<String>()
    } else {
        hex.to_string()
    };
    if owned.len() != 6 {
        return fallback;
    }
    let Ok(value) = u32::from_str_radix(&owned, 16) else {
        return fallback;
    };
    slint::Color::from_rgb_u8((value >> 16) as u8, (value >> 8) as u8, value as u8)
}

enum ExternalOutcome {
    Ready(Box<Result<Loaded, LoginMiss>>),
    Cancelled,
    Failed(String),
}

fn start_external_login(ui: &App, state: &Shared, index: i32) {
    if ui.get_login_busy() {
        return;
    }
    let Some(index) = usize::try_from(index).ok() else {
        return;
    };
    let server = ui.get_server_url().to_string();
    let (service, settings) = {
        let st = state.borrow();
        let Some(service) = st.services.get(index).cloned() else {
            return;
        };
        (service, st.service_settings.clone())
    };
    let token = match service.login_method.as_str() {
        "loginWithSaml" => zocket_protocol::saml_credential_token(),
        "loginWithCas" => zocket_protocol::random_id(),
        _ => zocket_protocol::random_secret(),
    };
    match zocket_protocol::start_external_login(&server, &service, &settings, &token) {
        zocket_protocol::ExternalStart::Silent => {}
        zocket_protocol::ExternalStart::Blocked { message } => {
            ui.set_login_notice("".into());
            ui.set_login_error(message.into());
        }
        zocket_protocol::ExternalStart::Browser { url, body } => {
            if let Err(err) = opener::open(&url) {
                ui.set_login_error(err.to_string().into());
                return;
            }
            if let Some(flag) = state.borrow().external_cancel.clone() {
                flag.store(true, Ordering::Relaxed);
            }
            let cancel = Arc::new(AtomicBool::new(false));
            let gen = {
                let mut st = state.borrow_mut();
                st.external_gen = st.external_gen.wrapping_add(1);
                st.external_cancel = Some(cancel.clone());
                st.external_gen
            };
            ui.set_login_error("".into());
            ui.set_login_notice("".into());
            ui.set_login_busy(true);
            ui.set_external_wait(true);
            background(
                move || (gen, poll_external_login(server, body, cancel)),
                finish_external_login,
            );
        }
    }
}

fn cancel_external_login(ui: &App, state: &Shared) {
    if let Some(flag) = state.borrow().external_cancel.clone() {
        flag.store(true, Ordering::Relaxed);
    }
    ui.set_external_wait(false);
    ui.set_login_busy(false);
    ui.set_login_notice("".into());
}

fn poll_external_login(
    server: String,
    body: serde_json::Value,
    cancel: Arc<AtomicBool>,
) -> ExternalOutcome {
    let started = std::time::Instant::now();
    loop {
        if cancel.load(Ordering::Relaxed) {
            return ExternalOutcome::Cancelled;
        }
        let timed_out = started.elapsed() >= zocket_protocol::EXTERNAL_POLL_TIMEOUT;
        let attempt = Rc0743Session::login_with_body(&server, body.clone());
        let error_text = attempt.as_ref().err().map(ToString::to_string);
        let event = zocket_protocol::poll_event(
            cancel.load(Ordering::Relaxed),
            timed_out,
            match &error_text {
                None => Ok(()),
                Some(text) => Err(text.as_str()),
            },
        );
        match zocket_protocol::poll_stop(event) {
            zocket_protocol::PollStop::Wait => {
                std::thread::sleep(zocket_protocol::EXTERNAL_POLL_INTERVAL);
            }
            zocket_protocol::PollStop::Done => {
                return match attempt {
                    Ok(session) => match loaded_from(session) {
                        Ok(loaded) => ExternalOutcome::Ready(Box::new(Ok(loaded))),
                        Err(message) => ExternalOutcome::Ready(Box::new(Err(LoginMiss {
                            message,
                            kind: None,
                        }))),
                    },
                    Err(err) => ExternalOutcome::Failed(err.to_string()),
                };
            }
            zocket_protocol::PollStop::Stopped => {
                if event == zocket_protocol::PollEvent::Cancel {
                    return ExternalOutcome::Cancelled;
                }
                let message = error_text.unwrap_or_else(|| {
                    if event == zocket_protocol::PollEvent::Timeout {
                        "No matching login attempt found".to_string()
                    } else {
                        "login failed".to_string()
                    }
                });
                return ExternalOutcome::Failed(message);
            }
        }
    }
}

fn finish_external_login(ui: &App, state: &Shared, result: (u64, ExternalOutcome)) {
    let (gen, outcome) = result;
    if state.borrow().external_gen != gen {
        return;
    }
    ui.set_external_wait(false);
    match outcome {
        ExternalOutcome::Ready(loaded) => finish_login(ui, state, *loaded),
        ExternalOutcome::Cancelled => {
            ui.set_login_busy(false);
            ui.set_login_notice("".into());
        }
        ExternalOutcome::Failed(message) => {
            ui.set_login_busy(false);
            ui.set_login_error(message.into());
        }
    }
}

fn cancel_iframe_login(state: &Shared) {
    let mut st = state.borrow_mut();
    st.iframe_gen = st.iframe_gen.wrapping_add(1);
}

/// `IframeLogin.tryLogin`. `jar_cookie` stays empty: this process has no cookie jar.
fn begin_iframe_login(state: &Shared, moment: zocket_protocol::IframeMoment) {
    let server = state.borrow().server.clone();
    if server.is_empty() {
        return;
    }
    let gen = {
        let mut st = state.borrow_mut();
        st.iframe_gen = st.iframe_gen.wrapping_add(1);
        st.iframe_gen
    };
    background(
        move || {
            let run = zocket_protocol::run_iframe_login(&server, moment, None);
            let loaded = match run {
                zocket_protocol::IframeRun::LoggedIn(session) => {
                    Some(loaded_from(session).map_err(|message| LoginMiss {
                        message,
                        kind: None,
                    }))
                }
                // `EmbedOnly` is the full-window iframe. `postMessage` cannot
                // return from the system browser, so the password form stays.
                zocket_protocol::IframeRun::Skipped
                | zocket_protocol::IframeRun::EmbedOnly { .. } => None,
            };
            (gen, server, loaded)
        },
        finish_iframe_login,
    );
}

fn finish_iframe_login(
    ui: &App,
    state: &Shared,
    result: (u64, String, Option<Result<Loaded, LoginMiss>>),
) {
    let (gen, server, loaded) = result;
    let Some(loaded) = loaded else {
        return;
    };
    let stale = {
        let st = state.borrow();
        st.iframe_gen != gen || st.server != server || st.session.is_some()
    } || ui.get_screen().as_str() == "add-server";
    if stale {
        if let Ok(loaded) = loaded {
            loaded.session.shutdown();
        }
        return;
    }
    finish_login(ui, state, loaded);
}

/// One resume attempt. A rejected token returns to the login card with the
/// server and username filled in and the password empty. It does not try again.
/// The iframe autorun also skips this path: it already saw a stored token.
fn begin_resume(ui: &App, state: &Shared, server: String, username: String, token: String) {
    cancel_iframe_login(state);
    ui.set_login_error("".into());
    ui.set_login_notice("".into());
    ui.set_login_busy(true);
    ui.set_screen("login".into());
    ui.set_password_field("".into());
    let gen = {
        let mut st = state.borrow_mut();
        st.resume_gen = st.resume_gen.wrapping_add(1);
        st.resume_gen
    };
    background(
        move || {
            let result = load_resume(&server, &token);
            (gen, server, username, result)
        },
        |ui, state, (gen, server, username, result)| {
            if state.borrow().resume_gen != gen {
                return;
            }
            match result {
                Ok(loaded) => finish_login(ui, state, Ok(loaded)),
                Err(err) => {
                    let form = secret::login_after_rejected_token(&server, &username);
                    {
                        let mut st = state.borrow_mut();
                        st.hosts.clear_token(&server);
                        if st.persist_hosts {
                            st.hosts.save();
                        }
                    }
                    ui.set_login_busy(false);
                    ui.set_server_url(form.server.into());
                    ui.set_username_field(form.username.into());
                    ui.set_password_field(form.password.into());
                    ui.set_ask_server(true);
                    ui.set_screen(if form.retry { "main" } else { "login" }.into());
                    if ui.get_screen().as_str() == "login" {
                        prepare_login_language(ui, state);
                    }
                    if !err.is_empty() {
                        ui.set_login_error(err.into());
                    }
                }
            }
        },
    );
}

fn bump_confirm(state: &Shared) -> u64 {
    let mut st = state.borrow_mut();
    st.confirm_gen = st.confirm_gen.wrapping_add(1);
    st.confirm_gen
}

fn start_session(ui: &App, state: &Shared, code: Option<String>) {
    cancel_iframe_login(state);
    ui.set_login_error("".into());
    ui.set_login_notice("".into());
    let _ = bump_confirm(state);
    let server = ui.get_server_url().to_string();
    // With the server field shown, an empty value must not fall back to a
    // default server: ask the user to enter one.
    if server_url_missing(ui.get_ask_server(), &server) {
        ui.set_login_busy(false);
        let lang = state.borrow().lang.clone();
        ui.set_login_error(i18n::t(&lang, "shell.invalid-host").into());
        return;
    }
    let user = ui.get_username_field().to_string();
    let pass = ui.get_password_field().to_string();
    if code.is_none() {
        if let Some(link) = zocket_protocol::parse_login_link(&server) {
            ui.set_login_busy(true);
            let origin = link.server().to_string();
            state.borrow_mut().server = origin.clone();
            ui.set_server_url(origin.into());
            background(move || load_link(link), finish_login);
            return;
        }
        if let Some(key) = zocket_protocol::login_field_error(&user, &pass) {
            ui.set_login_busy(false);
            let lang = state.borrow().lang.clone();
            ui.set_login_error(i18n::t(&lang, key).into());
            return;
        }
    }
    ui.set_login_busy(true);
    state.borrow_mut().server = server.trim_end_matches('/').to_string();
    background(move || load(&server, &user, &pass, code), finish_login);
}

/// `no-valid-email` opens the email field. The callback ignores the method
/// result and always returns to login with `We_have_sent_registration_email`.
fn send_confirmation(ui: &App, state: &Shared) {
    let email = ui.get_email_field().to_string();
    let lang = state.borrow().lang.clone();
    if !zocket_protocol::email_is_valid(&email) {
        ui.set_login_notice("".into());
        ui.set_login_error(i18n::t(&lang, "Invalid_email").into());
        return;
    }
    let server = ui.get_server_url().to_string();
    ui.set_login_error("".into());
    ui.set_login_notice("".into());
    ui.set_login_busy(true);
    let gen = bump_confirm(state);
    background(
        move || {
            let params = zocket_protocol::confirmation_email_params(&email);
            let _ = zocket_protocol::call_public_method(&server, "sendConfirmationEmail", params);
            gen
        },
        finish_confirmation,
    );
}

fn finish_confirmation(ui: &App, state: &Shared, gen: u64) {
    if state.borrow().confirm_gen != gen {
        return;
    }
    ui.set_login_busy(false);
    if ui.get_screen().as_str() != "login" {
        return;
    }
    ui.set_login_mode("login".into());
    ui.set_login_error("".into());
    ui.set_login_notice(i18n::t(&state.borrow().lang, "We_have_sent_registration_email").into());
}

fn finish_login(ui: &App, state: &Shared, result: Result<Loaded, LoginMiss>) {
    ui.set_login_busy(false);
    let loaded = match result {
        Ok(loaded) => loaded,
        Err(err) => {
            let lang = state.borrow().lang.clone();
            let Some(kind) = err.kind else {
                ui.set_login_error(err.message.into());
                return;
            };
            match zocket_protocol::login_outcome(kind, &err.message) {
                zocket_protocol::LoginOutcome::AskCode => ask_login_code(ui, state),
                zocket_protocol::LoginOutcome::InvalidCode => {
                    let text = i18n::t(&lang, "Invalid_two_factor_code");
                    ui.set_login_error(text.clone().into());
                    notice(ui, text);
                }
                zocket_protocol::LoginOutcome::VerifyEmail => {
                    ui.set_login_error("".into());
                    ui.set_login_notice("".into());
                    ui.set_login_mode("verify".into());
                }
                zocket_protocol::LoginOutcome::NotActivated => {
                    ui.set_login_error(i18n::t(&lang, "Wait_activation_warning").into());
                }
                zocket_protocol::LoginOutcome::Rejected => {
                    ui.set_login_error(
                        i18n::t(&lang, "User_not_found_or_incorrect_password").into(),
                    );
                }
            }
            return;
        }
    };
    {
        let mut st = state.borrow_mut();
        // The account language is remembered, not applied: Japanese is fixed
        // for now, with a settings choice to come.
        if let Some(language) = loaded
            .prefs
            .get("language")
            .and_then(|v| v.as_str())
            .filter(|l| !l.is_empty())
        {
            st.user_language = i18n::filter_language(language);
        }
        st.lang = i18n::DEFAULT_LANGUAGE.into();
        st.login_lang_picked = true;
        st.session = Some(Arc::new(loaded.session));
        st.rooms = loaded.rooms;
        st.me = loaded.me;
        st.prefs = loaded.prefs;
        // Sidebar choices are local: 0.74.3 drops these keys server-side.
        if let Some(v)=st.hosts.sidebar_sort.clone() { st.prefs.insert("sidebarSortby".into(), json!(v)); }
        if let Some(v)=st.hosts.sidebar_group_by_type { st.prefs.insert("sidebarGroupByType".into(), json!(v)); }
        if let Some(v)=st.hosts.sidebar_show_favorites { st.prefs.insert("sidebarShowFavorites".into(), json!(v)); }
        if let Some(v)=st.hosts.sidebar_show_unread { st.prefs.insert("sidebarShowUnread".into(), json!(v)); }
        if let Some(v)=st.hosts.sidebar_view_mode.clone() { st.prefs.insert("sidebarViewMode".into(), json!(v)); }
        if let Some(v)=st.hosts.sidebar_hide_avatar { st.prefs.insert("sidebarHideAvatar".into(), json!(v)); }
        st.permissions = loaded.permissions;
        st.commands = loaded.commands;
        st.settings = loaded.settings;
        st.presence = loaded.presence;
        st.loaded = true;
    }
    ui.global::<T>()
        .set_lang(state.borrow().lang.clone().into());
    ui.set_ask_server(false);
    ui.set_screen("main".into());
    ui.set_password_field("".into());
    remember_signed_in(state);
    // Restore the manual presence chosen in this app. `/api/v1/me` may omit
    // `statusDefault`; then the auto-away activity tick would call
    // `UserPresence:online` shortly after startup and undo an invisible
    // (offline) choice. A server-reported default wins and is remembered.
    {
        let (server_default, saved) = {
            let st = state.borrow();
            (
                st.me.get("statusDefault").and_then(|v| v.as_str()).filter(|v| presence_sched::valid(v)).map(str::to_string),
                st.hosts.presence(&st.server),
            )
        };
        let restore = match &server_default {
            Some(value) => Some(value.clone()),
            None if presence_sched::valid(&saved) => Some(saved),
            None => None,
        };
        if let Some(value) = restore {
            {
                let mut st = state.borrow_mut();
                st.me["status"] = json!(value);
                st.me["statusDefault"] = json!(value);
                let name = st.my_username();
                if !name.is_empty() {
                    st.presence.insert(name, value.clone());
                }
                let server = st.server.clone();
                st.hosts.set_presence(&server, &value);
                if st.persist_hosts {
                    st.hosts.save();
                }
            }
            if server_default.is_none() {
                if let Some(session) = session(state) {
                    std::thread::spawn(move || {
                        let _ = session.call("UserPresence:setDefaultStatus", json!([value]));
                    });
                }
            }
        }
    }
    configure_api(state);
    // A presence plan that came due while off/logged out applies now.
    tick_presence(ui, state);
    view::servers(ui, state);
    view::me(ui, state);
    view::tools(ui, state);
    view::sidebar(ui, state);
    view::fetch_avatars(state);
    view::fetch_custom_emoji(state);
    load_audio_assets(state);
    refresh_webdav_accounts(state);
    {
        let server = state.borrow().server.clone();
        let permission = stored_desktop_permission(&state.borrow().hosts, &server);
        state.borrow_mut().desktop_permission = permission;
    }
    // First launch lands on the introduction (home) page once; after that,
    // reopen the room that was open at exit (home if it no longer exists).
    // Screen scripts drive their own room; only they focus the composer.
    if state.borrow().screen_script.is_none() {
        let (intro_shown, last_room) = {
            let st = state.borrow();
            (
                st.hosts.intro_shown,
                st.hosts.last_room(&st.server.clone()),
            )
        };
        if !intro_shown {
            {
                let mut st = state.borrow_mut();
                st.hosts.intro_shown = true;
                if st.persist_hosts {
                    st.hosts.save();
                }
                st.selected.clear();
            }
            ui.set_room_open(false);
            view::sidebar(ui, state);
            view::header(ui, state);
        } else if !last_room.is_empty()
            && state.borrow().rooms.iter().any(|room| room.id == last_room)
        {
            open_room(ui, state, last_room);
            // Establish keyboard/window focus in the restored room, as a
            // room-switch click would; without it the first wheel over
            // the startup room could be swallowed.
            ui.invoke_focus_composer();
        } else {
            state.borrow_mut().selected.clear();
            ui.set_room_open(false);
            view::sidebar(ui, state);
            view::header(ui, state);
        }
    } else {
        ui.invoke_focus_composer();
    }
}

fn register(ui: &App, state: &Shared) {
    if server_url_missing(ui.get_ask_server(), &ui.get_server_url()) {
        ui.set_login_error(i18n::t(&state.borrow().lang, "shell.invalid-host").into());
        return;
    }
    if ui.get_password_field() != ui.get_confirm_field() {
        ui.set_login_error(i18n::t(&state.borrow().lang, "Invalid_confirm_pass").into());
        return;
    }
    let server = ui.get_server_url().to_string();
    let email = ui.get_email_field().to_string();
    let body = json!({
        "name": ui.get_name_field().to_string(),
        "email": email,
        "pass": ui.get_password_field().to_string(),
        "username": email.split('@').next().unwrap_or("").to_string(),
    });
    background(
        move || {
            zocket_protocol::public_post(&server, "/api/v1/users.register", body)
                .map_err(|e| e.to_string())
        },
        |ui, state, result| match result {
            Ok(_) => {
                ui.set_login_mode("login".into());
                ui.set_login_notice(i18n::t(&state.borrow().lang, "Registration_Succeeded").into());
            }
            Err(err) => ui.set_login_error(err.into()),
        },
    );
}

fn forgot(ui: &App, state: &Shared) {
    if server_url_missing(ui.get_ask_server(), &ui.get_server_url()) {
        ui.set_login_error(i18n::t(&state.borrow().lang, "shell.invalid-host").into());
        return;
    }
    let server = ui.get_server_url().to_string();
    let email = ui.get_email_field().to_string();
    background(
        move || {
            zocket_protocol::public_post(
                &server,
                "/api/v1/users.forgotPassword",
                json!({"email": email}),
            )
            .map_err(|e| e.to_string())
        },
        |ui, state, result| match result {
            Ok(_) => ui.set_login_notice(
                i18n::t(&state.borrow().lang, "If_this_email_is_registered").into(),
            ),
            Err(err) => ui.set_login_error(err.into()),
        },
    );
}

struct Opened {
    id: String,
    gen: u64,
    /// Room kind (`c`/`p`/`d`), for the deferred roles fetch.
    kind: String,
    messages: Vec<ChatMessage>,
    has_more: bool,
    error: Option<String>,
}

/// Sender ids in `messages` whose global roles are not known yet.
fn unknown_senders(state: &Shared, messages: &[ChatMessage]) -> Vec<String> {
    let st = state.borrow();
    let mut seen = HashSet::new();
    messages
        .iter()
        .filter_map(|message| message.raw.pointer("/u/_id").and_then(|v| v.as_str()))
        .filter(|uid| !uid.is_empty() && !st.user_roles.contains_key(*uid))
        .filter(|uid| seen.insert(uid.to_string()))
        .map(str::to_string)
        .collect()
}

struct RolesLoad {
    room_id: String,
    /// `None` when this load did not ask for the room's own roles.
    room_roles: Option<HashMap<String, Vec<String>>>,
    user_roles: HashMap<String, Vec<String>>,
}

/// Fetch role badges after the messages are already on screen. Opening a
/// room used to wait for `channels.roles` plus one sequential `users.info`
/// per unknown sender (30 senders measured 804ms on the local dev server,
/// seconds on a real one) before delivering a single message, so the room
/// sat blank and unscrollable. Roles only decorate rows, so they land
/// whenever they land; the per-row fingerprint rebuilds just the rows
/// whose badges changed.
fn spawn_roles(state: &Shared, room_id: &str, kind: Option<&str>, messages: &[ChatMessage]) {
    let Some(session) = session(state) else {
        return;
    };
    let prefix = match kind {
        Some("p") => Some("groups"),
        Some("c") => Some("channels"),
        _ => None,
    };
    let uids = unknown_senders(state, messages);
    if prefix.is_none() && uids.is_empty() {
        return;
    }
    let room_id = room_id.to_string();
    background(
        move || {
            let room_roles = prefix.map(|prefix| {
                let mut roles = HashMap::new();
                if let Ok(body) =
                    session.get_json(&format!("/api/v1/{prefix}.roles?roomId={room_id}"))
                {
                    for entry in body
                        .get("roles")
                        .and_then(|v| v.as_array())
                        .into_iter()
                        .flatten()
                    {
                        let uid = entry
                            .pointer("/u/_id")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string();
                        roles.insert(uid, strings(entry.get("roles")));
                    }
                }
                roles
            });
            // Parallel (cap 8): sequential users.info was the test-31
            // 804ms room-open stall; badges now land in ~1 RTT.
            let user_roles: HashMap<String, Vec<String>> =
                jobs::parallel_map(uids, 8, |uid| {
                    let roles = session
                        .get_json(&format!("/api/v1/users.info?userId={uid}"))
                        .map(|body| strings(body.pointer("/user/roles")))
                        .unwrap_or_default();
                    (uid, roles)
                })
                .into_iter()
                .collect();
            RolesLoad {
                room_id,
                room_roles,
                user_roles,
            }
        },
        |ui, state, loaded| {
            let live = {
                let mut st = state.borrow_mut();
                st.user_roles.extend(loaded.user_roles);
                if st.selected == loaded.room_id {
                    if let Some(roles) = loaded.room_roles {
                        st.room_roles = roles;
                    }
                    true
                } else {
                    if let Some(roles) = loaded.room_roles {
                        if let Some(window) = st.kept.window_mut(&loaded.room_id) {
                            window.room_roles = roles;
                        }
                    }
                    false
                }
            };
            if live {
                view::messages(ui, state);
            }
        },
    );
}

/// History only. Role badges follow in [`spawn_roles`] once these messages
/// are on screen, instead of holding the whole room hostage.
fn fetch_room(session: &Rc0743Session, room: &Room, gen: u64) -> Opened {
    let loaded = session.load_history(&room.id, None, HISTORY_LIMIT, room.sub.get("ls"));
    session.mark_read(&room.id);
    if let Ok(page)=&loaded { crate::room_cache::save(&room.id,&page.messages); }
    let (messages, has_more, error) = match loaded {
        Ok(page) => (page.messages, page.has_more, None),
        Err(err) => (Vec::new(), true, Some(err.to_string())),
    };
    Opened {
        id: room.id.clone(),
        gen,
        kind: room.kind.clone(),
        messages,
        has_more,
        error,
    }
}

fn live_history(state: &Shared, room_id: &str, gen: u64) -> bool {
    let st = state.borrow();
    st.selected == room_id && st.history_gen == gen
}

fn parked_window<'a>(
    st: &'a mut State,
    room_id: &str,
    gen: u64,
) -> Option<&'a mut kept::RoomWindow> {
    if st.selected == room_id || st.kept.parked_gen(room_id) != Some(gen) {
        return None;
    }
    st.kept.window_mut(room_id)
}

fn store_opened_parked(state: &Shared, opened: &Opened) {
    let mut st = state.borrow_mut();
    let Some(window) = parked_window(&mut st, &opened.id, opened.gen) else {
        return;
    };
    window.history_loading = false;
    window.history_more = opened.has_more;
    window.history_start = !opened.has_more;
    window.history_next = false;
    window.history_unseen = false;
    window.messages = opened.messages.clone();
    window.scroll = kept::RoomScroll::Bottom;
}

/// Save the room `roomExit` detaches. `10e10` is the bottom.
fn park_room(ui: &App, state: &Shared, room_id: &str) {
    if room_id.is_empty() {
        return;
    }
    let at_bottom = ui.invoke_is_at_bottom();
    let y = ui.get_message_content_y();
    let mut st = state.borrow_mut();
    if !st.kept.is_open(room_id) {
        return;
    }
    let scroll = if at_bottom {
        kept::RoomScroll::Bottom
    } else {
        kept::RoomScroll::Offset(y)
    };
    let window = kept::RoomWindow {
        messages: st.messages.clone(),
        history_more: st.history_more,
        history_start: st.history_start,
        history_next: st.history_next,
        history_loading: st.history_loading,
        history_unseen: st.history_unseen,
        unread_bar: st.unread_bar.clone(),
        load_gen: st.history_gen,
        scroll,
        room_roles: st.room_roles.clone(),
    };
    st.kept.park(room_id, window);
}

fn publish_open_rooms(state: &Shared) {
    let Some(session) = session(state) else {
        return;
    };
    let (visible, open) = {
        let st = state.borrow();
        (st.selected.clone(), st.kept.ids())
    };
    session.watch(&visible, &open);
}

fn schedule_restore_scroll(ui: &App, state: &Shared, scroll: kept::RoomScroll) {
    let gen = {
        let mut st = state.borrow_mut();
        st.scroll_gen = st.scroll_gen.wrapping_add(1);
        st.scroll_gen
    };
    let weak = ui.as_weak();
    let state = state.clone();
    slint::Timer::single_shot(std::time::Duration::from_millis(60), move || {
        // The user scrolled first: their position wins over the restore.
        if state.borrow().scroll_gen != gen {
            return;
        }
        let Some(ui) = weak.upgrade() else {
            return;
        };
        match scroll {
            kept::RoomScroll::Bottom => ui.invoke_scroll_to_end(),
            kept::RoomScroll::Offset(y) => ui.invoke_set_history_y(y),
        }
    });
}

pub fn open_room(ui: &App, state: &Shared, id: String) {
    // Clicking a room leaves any full-page panel (global search,
    // attachments, catch-up, schedule) and shows that room. Global
    // search state is saved by close_flex_tab for reopening.
    if state.borrow().flex == "rocket-search" && state.borrow().search_global_mode {
        close_flex_tab(ui, state);
    }
    if matches!(ui.get_screen().as_str(), "attachments" | "catchup" | "schedule") {
        ui.set_screen("main".into());
    }
    ui.set_reminder_list_open(false);
    // A pending auto-scroll belongs to the room being left.
    {
        let mut st = state.borrow_mut();
        st.scroll_gen = st.scroll_gen.wrapping_add(1);
    }
    remember_room(state, &id);
    let keep_jump = state
        .borrow()
        .pending_jump
        .as_ref()
        .is_some_and(|(room, _)| room == &id);
    if !keep_jump {
        state.borrow_mut().pending_jump = None;
    }
    if ui.get_lightbox_open() {
        close_lightbox(ui, state);
    }
    let switched = state.borrow().selected != id;
    if switched {
        record::cancel(ui, state);
        close_room_forms(ui, state);
        let previous = state.borrow().selected.clone();
        leave_typing(state, &previous);
    }
    popup::close(ui, state);
    if state.borrow().editing.is_some() {
        leave_edit(ui, state);
    }
    if switched {
        let previous = state.borrow().selected.clone();
        let live = ui.get_composer_text().to_string();
        let mut st = state.borrow_mut();
        zocket_protocol::store_messagebox(&mut st.messagebox, &previous, &live);
        if st.persist_hosts {
            hosts::save_drafts(&st.messagebox);
        }
    }
    let previous = state.borrow().selected.clone();
    let force = state.borrow_mut().kept.take_force();
    let outcome = {
        let mut st = state.borrow_mut();
        let raw = st.hosts.max_rooms_open.clone();
        let stored = (!raw.is_empty()).then_some(raw);
        st.kept.set_max(max_rooms_open(stored.as_deref()));
        st.kept.open(&id)
    };
    {
        let mut st = state.borrow_mut();
        for rid in &outcome.closed {
            st.kept.drop_window(rid);
        }
    }
    if switched && previous != id {
        park_room(ui, state, &previous);
    }
    // The room on screen is already open. `RoomManager.open` reuses its DOM.
    if !switched && !force {
        publish_open_rooms(state);
        return;
    }
    let warm = !force && outcome.reuse && state.borrow().kept.has_window(&id);
    let mut restored: Option<(kept::RoomScroll, bool)> = None;
    {
        let mut st = state.borrow_mut();
        if switched {
            st.reply = None;
            st.receipt_gen = st.receipt_gen.wrapping_add(1);
            st.receipts = None;
            st.snippet_gen = st.snippet_gen.wrapping_add(1);
            st.snippet = None;
        }
        st.selected = id.clone();
        if warm {
            if let Some(window) = st.kept.take(&id) {
                let loading = window.history_loading;
                restored = Some((window.scroll.clone(), loading));
                st.messages = window.messages;
                st.history_more = window.history_more;
                st.history_start = window.history_start;
                st.history_next = window.history_next;
                st.history_loading = window.history_loading;
                st.history_unseen = window.history_unseen;
                st.unread_bar = window.unread_bar;
                st.history_gen = window.load_gen;
                st.room_roles = window.room_roles;
                st.typing.clear();
                clear_highlight(&mut st);
            }
        }
        if restored.is_none() {
            st.messages = crate::room_cache::load(&id);
            st.typing.clear();
            st.history_loading = false;
            st.history_more = false;
            st.history_start = false;
            st.history_unseen = false;
            st.history_next = false;
            clear_highlight(&mut st);
            let lang = st.lang.clone();
            let bar = st.rooms.iter().find(|room| room.id == id).and_then(|room| {
                let since = room
                    .sub
                    .get("ls")
                    .map(|v| zocket_protocol::ts_string(Some(v)))
                    .unwrap_or_default();
                (room.unread > 0 && !since.is_empty()).then(|| {
                    i18n::tf(
                        &lang,
                        "S_new_messages_since_s",
                        &[
                            ("count", &room.unread.to_string()),
                            ("since", &i18n::time(&lang, &since)),
                        ],
                    )
                })
            });
            st.unread_bar = bar.unwrap_or_default();
        }
    }
    if switched && state.borrow().flex == "video" {
        let mut st = state.borrow_mut();
        st.jitsi_gen = st.jitsi_gen.wrapping_add(1);
        st.jitsi_started = false;
        st.flex.clear();
    }
    if switched && state.borrow().flex == "mail-messages" {
        let gen = state.borrow().mail.gen.wrapping_add(1);
        state.borrow_mut().mail = view::MailView {
            gen,
            ..view::MailView::default()
        };
        view::begin_mail(ui, state);
    }
    if switched && state.borrow().flex == "clean-history" {
        let gen = state.borrow().prune.gen.wrapping_add(1);
        state.borrow_mut().prune = view::PruneView {
            gen,
            ..view::PruneView::default()
        };
        view::begin_prune(ui);
    }
    state.borrow_mut().panel_return.clear();
    ui.set_screen("main".into());
    ui.set_room_open(true);
    if switched {
        restore_composer_draft(ui, state);
    }
    view::sidebar(ui, state);
    view::header(ui, state);
    view::messages(ui, state);
    view::paint_snippet(ui, state);
    state.borrow_mut().livechat.chats = false;
    state.borrow_mut().livechat.queue = false;
    livechat_ui::hide_catalog(ui, state);
    ui.set_livechat_chats(false);
    ui.set_livechat_queue(false);
    if state.borrow().livechat.nav {
        livechat_ui::paint_nav(ui, state);
    }
    let reset_search = switched
        && state.borrow().flex == "rocket-search"
        && !state.borrow().search_global_mode;
    if reset_search {
        let mut st = state.borrow_mut();
        st.search_all = None;
        st.search_limit = 0;
        st.flex_gen = st.flex_gen.wrapping_add(1);
    }
    // The flex tab's `rid` changed, so mentions, starred, and pinned subscribe
    // again from the first page (`autorun` on `this.data.rid`).
    let reset_list = switched && zocket_protocol::flex_list_pages(&state.borrow().flex);
    let reset_visitor = switched
        && matches!(
            state.borrow().flex.as_str(),
            "visitor-info" | "visitor-history" | "external-search"
        );
    let reset_members = switched && state.borrow().flex == "members-list";
    if reset_members {
        let mut st = state.borrow_mut();
        st.member_limit = zocket_protocol::MEMBER_PAGE;
        st.flex_members.clear();
        st.flex_member_total = 0;
        st.flex_loaded = false;
        st.flex_loading = true;
    }
    if reset_list {
        let mut st = state.borrow_mut();
        let id = st.flex.clone();
        st.flex_messages.clear();
        st.flex_loaded = false;
        st.begin_flex_list(&id);
    }
    if state.borrow().flex.is_empty() {
        ui.set_flex_open(false);
    } else {
        view::flex(ui, state);
    }
    if reset_search || reset_list || reset_visitor || reset_members {
        reload_flex(ui, state);
    }
    present::clear_room_sound(state, &id);
    publish_open_rooms(state);
    if let Some((scroll, loading)) = restored {
        let had_unread = state
            .borrow()
            .rooms
            .iter()
            .any(|room| room.id == id && (room.unread > 0 || room.alert));
        if let Some(session) = session(state) {
            session.mark_read(&id);
        }
        {
            let mut st = state.borrow_mut();
            if let Some(room) = st.rooms.iter_mut().find(|room| room.id == id) {
                room.unread = 0;
                room.alert = false;
            }
        }
        view::sidebar(ui, state);
        let jump = state
            .borrow()
            .pending_jump
            .clone()
            .filter(|(room, _)| room == &id);
        if let Some((_, message_id)) = jump {
            state.borrow_mut().pending_jump = None;
            jump_loaded(ui, state, &id, &message_id);
            return;
        }
        if !loading {
            // New messages arrived while this room was parked: opening it
            // lands on the latest message, not the parked offset.
            let unseen = had_unread || state.borrow().history_unseen;
            if unseen {
                state.borrow_mut().history_unseen = false;
                ui.set_history_unseen(false);
                ui.invoke_scroll_to_end();
                schedule_scroll(ui, state);
            } else {
                schedule_restore_scroll(ui, state, scroll);
            }
        }
        return;
    }
    let Some(session) = session(state) else {
        return;
    };
    let Some(room) = state.borrow().room().cloned() else {
        return;
    };
    let gen = {
        let mut st = state.borrow_mut();
        st.history_gen += 1;
        st.history_loading = true;
        st.history_more = true;
        st.history_start = false;
        st.room_roles.clear();
        st.history_gen
    };
    view::messages(ui, state);
    ui.invoke_scroll_to_end();
    background(
        move || fetch_room(&session, &room, gen),
        |ui, state, opened| {
            // Messages first; badges follow without blocking the room.
            spawn_roles(state, &opened.id, Some(&opened.kind), &opened.messages);
            if !live_history(state, &opened.id, opened.gen) {
                store_opened_parked(state, &opened);
                return;
            }
            let jump = state
                .borrow()
                .pending_jump
                .clone()
                .filter(|(room, _)| room == &opened.id);
            if let Some((_, message_id)) = jump {
                state.borrow_mut().pending_jump = None;
                {
                    let mut st = state.borrow_mut();
                    let id = st.selected.clone();
                    if let Some(room) = st.rooms.iter_mut().find(|room| room.id == id) {
                        room.unread = 0;
                        room.alert = false;
                    }
                }
                view::sidebar(ui, state);
                jump_loaded(ui, state, &opened.id, &message_id);
                return;
            }
            let error = opened.error.clone();
            {
                let mut st = state.borrow_mut();
                st.history_loading = false;
                st.history_more = opened.has_more;
                st.history_start = !opened.has_more;
                st.messages = opened.messages;
                let id = st.selected.clone();
                if let Some(room) = st.rooms.iter_mut().find(|room| room.id == id) {
                    room.unread = 0;
                    room.alert = false;
                }
            }
            view::sidebar(ui, state);
            view::messages(ui, state);
            view::fetch_avatars(state);
            view::fetch_images(state);
            schedule_scroll(ui, state);
            if let Some(err) = error {
                notice(ui, err);
            }
        },
    );
}

struct OlderLoad {
    id: String,
    gen: u64,
    page: Result<HistoryPage, String>,
}

/// `RoomHistoryManager.getMore`: `loadHistory` with the oldest message `ts`.
fn load_older(ui: &App, state: &Shared) {
    let job = {
        let mut st = state.borrow_mut();
        if st.history_loading || !st.history_more || st.selected.is_empty() {
            return;
        }
        let Some(session) = st.session.clone() else {
            return;
        };
        let end = st
            .messages
            .first()
            .and_then(|message| message.raw.get("ts").cloned());
        if !st.messages.is_empty() && zocket_protocol::ts_string(end.as_ref()).is_empty() {
            st.history_more = false;
            st.history_start = true;
            None
        } else {
            let room_id = st.selected.clone();
            let ls = st
                .rooms
                .iter()
                .find(|room| room.id == room_id)
                .and_then(|room| room.sub.get("ls").cloned());
            st.history_gen += 1;
            st.history_loading = true;
            Some((session, room_id, end, ls, st.history_gen))
        }
    };
    view::messages(ui, state);
    let Some((session, room_id, end, ls, gen)) = job else {
        return;
    };
    background(
        move || {
            let page = session
                .load_history(&room_id, end.as_ref(), HISTORY_LIMIT, ls.as_ref())
                .map_err(|err| err.to_string());
            OlderLoad {
                id: room_id,
                gen,
                page,
            }
        },
        apply_older,
    );
}

fn apply_older(ui: &App, state: &Shared, older: OlderLoad) {
    if let Ok(page) = &older.page {
        spawn_roles(state, &older.id, None, &page.messages);
    }
    if !live_history(state, &older.id, older.gen) {
        let mut st = state.borrow_mut();
        let Some(window) = parked_window(&mut st, &older.id, older.gen) else {
            return;
        };
        match older.page {
            Ok(page) => {
                window.history_loading = false;
                window.history_more = page.has_more;
                window.history_start = !page.has_more;
                let existing = std::mem::take(&mut window.messages);
                window.messages = prepend_unique(page.messages, existing);
            }
            Err(_) => window.history_loading = false,
        }
        return;
    }
    match older.page {
        Ok(page) => {
            let had = !state.borrow().messages.is_empty();
            if had {
                ui.invoke_hold_history();
            }
            {
                let mut st = state.borrow_mut();
                st.history_loading = false;
                st.history_more = page.has_more;
                st.history_start = !page.has_more;
                let existing = std::mem::take(&mut st.messages);
                st.messages = prepend_unique(page.messages, existing);
            }
            view::messages(ui, state);
            view::fetch_avatars(state);
            view::fetch_images(state);
            if had {
                schedule_release(ui);
            } else {
                schedule_scroll(ui, state);
            }
        }
        Err(err) => {
            state.borrow_mut().history_loading = false;
            view::messages(ui, state);
            notice(ui, err);
        }
    }
}

fn clear_highlight(st: &mut State) {
    st.highlight.clear();
    st.highlight_gen = st.highlight_gen.wrapping_add(1);
}

fn arm_highlight(st: &mut State, id: &str) -> u64 {
    st.highlight = id.to_string();
    st.highlight_gen = st.highlight_gen.wrapping_add(1);
    st.highlight_gen
}

/// Drop the yellow flash 500ms after the row is on screen, matching
/// `setTimeout(() => msgElement.removeClass('highlight'), 500)`.
fn place_anchor(ui: &App, y: f32, h: f32) {
    let visible = ui.get_message_visible_height();
    let content = ui.get_message_content_height();
    if visible < 1.0 || h < 1.0 {
        return;
    }
    let offset = scroll::center_offset(y, h, visible, content);
    ui.invoke_set_history_y(offset);
}

fn schedule_clear_highlight(ui: &App, state: &Shared, gen: u64) {
    let weak = ui.as_weak();
    let state = state.clone();
    slint::Timer::single_shot(std::time::Duration::from_millis(500), move || {
        let Some(ui) = weak.upgrade() else {
            return;
        };
        let mut st = state.borrow_mut();
        if st.highlight_gen != gen {
            return;
        }
        st.highlight.clear();
        drop(st);
        ui.set_highlight_id("".into());
    });
}

fn schedule_reveal(ui: &App, state: &Shared) {
    let weak = ui.as_weak();
    let state = state.clone();
    slint::Timer::single_shot(std::time::Duration::from_millis(60), move || {
        let Some(ui) = weak.upgrade() else {
            return;
        };
        let st = state.borrow();
        let id = st.highlight.clone();
        if id.is_empty() {
            return;
        }
        let Some(index) = st.messages.iter().position(|message| message.id == id) else {
            return;
        };
        let row = scroll::focus_row(st.history_more || st.history_start, index);
        drop(st);
        ui.invoke_reveal_row(row);
        let (y, h) = ANCHOR.with(|anchor| anchor.get());
        place_anchor(&ui, y, h);
    });
}

struct SurroundLoad {
    id: String,
    gen: u64,
    focus: String,
    page: Result<SurroundingPage, String>,
}

/// Search, starred, pinned and mentions: `RoomHistoryManager.getSurroundingMessages`.
fn jump_to_message(ui: &App, state: &Shared) {
    let (message, open_room_id, loaded) = {
        let st = state.borrow();
        let id = st.target.clone();
        let message = st
            .flex_messages
            .iter()
            .find(|item| item.id == id)
            .cloned()
            .or_else(|| st.messages.iter().find(|item| item.id == id).cloned());
        let loaded: Vec<String> = st.messages.iter().map(|item| item.id.clone()).collect();
        (message, st.selected.clone(), loaded)
    };
    let Some(message) = message else {
        return;
    };
    if state.borrow().search_global_mode {
        state.borrow_mut().panel_return.clear();
        close_flex_tab(ui, state);
    }
    if !message.room_id.is_empty() && message.room_id != open_room_id {
        if state
            .borrow()
            .rooms
            .iter()
            .any(|room| room.id == message.room_id)
        {
            state.borrow_mut().pending_jump =
                Some((message.room_id.clone(), message.id.clone()));
            open_room(ui, state, message.room_id.clone());
            return;
        }
    }
    let loaded_refs: Vec<&str> = loaded.iter().map(String::as_str).collect();
    match jump_action(&message, &open_room_id, loaded_refs) {
        Jump::Skip => {}
        Jump::Scroll => {
            let gen = {
                let mut st = state.borrow_mut();
                arm_highlight(&mut st, &message.id)
            };
            view::messages(ui, state);
            schedule_reveal(ui, state);
            schedule_clear_highlight(ui, state, gen);
        }
        Jump::Load => load_surrounding(ui, state, message),
    }
}

fn load_surrounding(ui: &App, state: &Shared, message: ChatMessage) {
    let job = {
        let mut st = state.borrow_mut();
        let Some(session) = st.session.clone() else {
            return;
        };
        st.history_gen = st.history_gen.wrapping_add(1);
        st.history_loading = true;
        st.history_more = true;
        st.history_start = false;
        st.history_next = false;
        st.history_unseen = false;
        st.messages.clear();
        let _ = arm_highlight(&mut st, &message.id);
        let room_id = st.selected.clone();
        (session, room_id, message, st.history_gen)
    };
    view::messages(ui, state);
    let (session, room_id, message, history_gen) = job;
    background(
        move || {
            let page = session
                .load_surrounding(&message)
                .map_err(|err| err.to_string());
            SurroundLoad {
                id: room_id,
                gen: history_gen,
                focus: message.id,
                page,
            }
        },
        apply_surrounding,
    );
}

fn apply_surrounding(ui: &App, state: &Shared, loaded: SurroundLoad) {
    if let Ok(page) = &loaded.page {
        spawn_roles(state, &loaded.id, None, &page.messages);
    }
    if !live_history(state, &loaded.id, loaded.gen) {
        let mut st = state.borrow_mut();
        let Some(window) = parked_window(&mut st, &loaded.id, loaded.gen) else {
            return;
        };
        match loaded.page {
            Ok(page) => {
                let history = HistoryWindow::from_surrounding(&page);
                window.history_loading = false;
                window.history_more = history.has_more;
                window.history_start = !history.has_more;
                window.history_next = history.has_more_next;
                window.history_unseen = false;
                window.messages = page.messages;
                window.scroll = kept::RoomScroll::Bottom;
            }
            Err(_) => window.history_loading = false,
        }
        return;
    }
    match loaded.page {
        Ok(page) => {
            let window = HistoryWindow::from_surrounding(&page);
            let gen = {
                let mut st = state.borrow_mut();
                st.history_loading = false;
                st.history_more = window.has_more;
                st.history_start = !window.has_more;
                st.history_next = window.has_more_next;
                st.history_unseen = false;
                st.messages = page.messages;
                if st.messages.iter().any(|message| message.id == loaded.focus) {
                    arm_highlight(&mut st, &loaded.focus)
                } else {
                    clear_highlight(&mut st);
                    0
                }
            };
            view::messages(ui, state);
            view::fetch_avatars(state);
            view::fetch_images(state);
            if gen != 0 {
                schedule_reveal(ui, state);
                schedule_clear_highlight(ui, state, gen);
            }
        }
        Err(err) => {
            notice(ui, err);
            return_to_latest(ui, state);
        }
    }
}

struct LatestLoad {
    id: String,
    gen: u64,
    page: Result<HistoryPage, String>,
}

/// `.jump-recent` while `hasMoreNext`: `RoomHistoryManager.clear`, then the
/// latest `loadHistory` page (`getMore` with a null cursor).
fn return_to_latest(ui: &App, state: &Shared) {
    let job = {
        let mut st = state.borrow_mut();
        if st.selected.is_empty() {
            return;
        }
        let Some(session) = st.session.clone() else {
            return;
        };
        let room_id = st.selected.clone();
        let ls = st
            .rooms
            .iter()
            .find(|room| room.id == room_id)
            .and_then(|room| room.sub.get("ls").cloned());
        st.history_gen = st.history_gen.wrapping_add(1);
        st.history_loading = true;
        st.history_more = true;
        st.history_start = false;
        st.history_next = false;
        st.history_unseen = false;
        st.messages.clear();
        clear_highlight(&mut st);
        (session, room_id, ls, st.history_gen)
    };
    view::messages(ui, state);
    let (session, room_id, ls, gen) = job;
    background(
        move || {
            let page = session
                .load_history(&room_id, None, HISTORY_LIMIT, ls.as_ref())
                .map_err(|err| err.to_string());
            LatestLoad {
                id: room_id,
                gen,
                page,
            }
        },
        apply_latest,
    );
}

struct NextLoad {
    id: String,
    gen: u64,
    page: Result<zocket_protocol::NextPage, String>,
}

/// `RoomHistoryManager.getMoreNext`: `loadNextMessages` from the newest `ts`.
/// The view stays put (`atBottom = false`); a short page clears `hasMoreNext`.
fn load_next(ui: &App, state: &Shared) {
    let job = {
        let mut st = state.borrow_mut();
        if st.history_loading || !st.history_next || st.selected.is_empty() {
            return;
        }
        let Some(session) = st.session.clone() else {
            return;
        };
        let Some(end) = next_cursor(&st.messages) else {
            return;
        };
        let room_id = st.selected.clone();
        st.history_gen += 1;
        st.history_loading = true;
        (session, room_id, end, st.history_gen)
    };
    view::messages(ui, state);
    let (session, room_id, end, gen) = job;
    background(
        move || {
            let page = session
                .load_next(&room_id, &end)
                .map_err(|err| err.to_string());
            NextLoad {
                id: room_id,
                gen,
                page,
            }
        },
        apply_next,
    );
}

fn apply_next(ui: &App, state: &Shared, loaded: NextLoad) {
    if let Ok(page) = &loaded.page {
        spawn_roles(state, &loaded.id, None, &page.messages);
    }
    if !live_history(state, &loaded.id, loaded.gen) {
        let mut st = state.borrow_mut();
        let Some(window) = parked_window(&mut st, &loaded.id, loaded.gen) else {
            return;
        };
        match loaded.page {
            Ok(page) => {
                window.history_loading = false;
                window.history_next = page.has_more_next;
                merge_messages(&mut window.messages, page.messages);
            }
            Err(_) => window.history_loading = false,
        }
        return;
    }
    match loaded.page {
        Ok(page) => {
            {
                let mut st = state.borrow_mut();
                st.history_loading = false;
                st.history_next = page.has_more_next;
                merge_messages(&mut st.messages, page.messages);
            }
            view::messages(ui, state);
            view::fetch_avatars(state);
            view::fetch_images(state);
        }
        Err(err) => {
            state.borrow_mut().history_loading = false;
            view::messages(ui, state);
            notice(ui, err);
        }
    }
}

struct MissedLoad {
    id: String,
    messages: Result<Vec<ChatMessage>, String>,
}

/// `RoomManager.loadMissedMessages` for every room still open, not only the
/// one on screen.
fn load_missed(_ui: &App, state: &Shared) {
    let jobs = {
        let st = state.borrow();
        let Some(session) = st.session.clone() else {
            return;
        };
        let mut jobs = Vec::new();
        let mut seen = HashSet::new();
        if !st.selected.is_empty() {
            if let Some(start) = missed_cursor(&st.messages) {
                seen.insert(st.selected.clone());
                jobs.push((st.selected.clone(), start));
            }
        }
        for id in st.kept.ids() {
            if seen.contains(&id) {
                continue;
            }
            let Some(window) = st.kept.window(&id) else {
                continue;
            };
            if let Some(start) = missed_cursor(&window.messages) {
                jobs.push((id, start));
            }
        }
        (session, jobs)
    };
    let (session, jobs) = jobs;
    for (room_id, start) in jobs {
        let session = session.clone();
        background(
            move || {
                let messages = session
                    .load_missed(&room_id, &start)
                    .map_err(|err| err.to_string());
                MissedLoad {
                    id: room_id,
                    messages,
                }
            },
            apply_missed,
        );
    }
}

fn apply_missed(ui: &App, state: &Shared, loaded: MissedLoad) {
    let Ok(messages) = loaded.messages else {
        return;
    };
    spawn_roles(state, &loaded.id, None, &messages);
    if messages.is_empty() {
        return;
    }
    if state.borrow().selected != loaded.id {
        let mut st = state.borrow_mut();
        let Some(window) = st.kept.window_mut(&loaded.id) else {
            return;
        };
        let before = window.messages.len();
        merge_messages(&mut window.messages, messages);
        if window.messages.len() > before && !matches!(window.scroll, kept::RoomScroll::Bottom) {
            window.history_unseen = true;
        }
        return;
    }
    let follow = ui.invoke_is_at_bottom();
    {
        let mut st = state.borrow_mut();
        if st.selected != loaded.id {
            return;
        }
        merge_messages(&mut st.messages, messages);
    }
    view::messages(ui, state);
    view::fetch_avatars(state);
    view::fetch_images(state);
    if follow {
        ui.invoke_scroll_to_end();
        schedule_scroll(ui, state);
    }
}

fn apply_latest(ui: &App, state: &Shared, latest: LatestLoad) {
    if let Ok(page) = &latest.page {
        spawn_roles(state, &latest.id, None, &page.messages);
    }
    if !live_history(state, &latest.id, latest.gen) {
        let mut st = state.borrow_mut();
        let Some(window) = parked_window(&mut st, &latest.id, latest.gen) else {
            return;
        };
        match latest.page {
            Ok(page) => {
                let history = HistoryWindow::from_latest(&page);
                window.history_loading = false;
                window.history_more = history.has_more;
                window.history_start = !history.has_more;
                window.history_next = history.has_more_next;
                window.history_unseen = false;
                window.messages = page.messages;
                window.scroll = kept::RoomScroll::Bottom;
            }
            Err(_) => {
                window.history_loading = false;
                window.history_next = false;
                window.history_more = false;
                window.history_start = true;
            }
        }
        return;
    }
    match latest.page {
        Ok(page) => {
            let window = HistoryWindow::from_latest(&page);
            {
                let mut st = state.borrow_mut();
                st.history_loading = false;
                st.history_more = window.has_more;
                st.history_start = !window.has_more;
                st.history_next = window.has_more_next;
                st.history_unseen = false;
                st.messages = page.messages;
                clear_highlight(&mut st);
            }
            view::messages(ui, state);
            view::fetch_avatars(state);
            view::fetch_images(state);
            ui.invoke_scroll_to_end();
            schedule_scroll(ui, state);
        }
        Err(err) => {
            {
                let mut st = state.borrow_mut();
                st.history_loading = false;
                st.history_next = false;
                st.history_more = false;
                st.history_start = true;
                clear_highlight(&mut st);
            }
            view::messages(ui, state);
            notice(ui, err);
        }
    }
}

/// Mentions, starred, and pinned: scrolling `.js-list` to the bottom adds 50
/// to the publication limit while `hasMore` is true. Search adds `PageSize`
/// (`scroll .rocket-default-search-results`). The snippet tab draws the dots
/// and does not subscribe again.
fn on_flex_scrolled(ui: &App, state: &Shared, previous: f32, y: f32, visible: f32, content: f32) {
    hide_reaction_tip(ui, state);
    {
        let mut st = state.borrow_mut();
        if st.flex == "rocket-search" && st.search_global_mode {
            let restoring = st
                .search_restore_until
                .is_some_and(|until| std::time::Instant::now() < until);
            if !restoring {
                st.search_scroll_y = y.min(0.0);
            }
        }
    }
    if !scroll::reached_bottom(previous, y, visible, content) {
        return;
    }
    let next = {
        let st = state.borrow();
        if st.flex_loading {
            return;
        }
        if st.flex == "rocket-search" {
            // Bottom of the results expands into older history (the
            // server caps chat.search at the newest 100 matches and
            // ignores offset, so raising the limit found nothing older).
            // Global mode uses its explicit button instead.
            if st.search_global_mode || st.flex_query.trim().is_empty() || !st.search_has_older {
                return;
            }
            drop(st);
            let mut st = state.borrow_mut();
            st.search_older_pending = true;
            st.flex_gen = st.flex_gen.wrapping_add(1);
            st.search_progress = (0, 0);
            if let Some(cancel) = st.search_cancel.take() {
                cancel.store(true, std::sync::atomic::Ordering::Relaxed);
            }
            st.search_cancel = Some(std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)));
            drop(st);
            view::flex(ui, state);
            reload_flex(ui, state);
            return;
        } else if zocket_protocol::flex_list_pages(&st.flex) {
            zocket_protocol::next_flex_list_limit(st.flex_limit, st.flex_has_more)
        } else {
            return;
        }
    };
    let Some(next) = next else {
        return;
    };
    {
        let mut st = state.borrow_mut();
        if st.flex == "rocket-search" {
            st.search_limit = next;
        } else {
            st.flex_limit = next;
        }
        st.flex_gen = st.flex_gen.wrapping_add(1);
    }
    reload_flex(ui, state);
}

fn on_history_scrolled(
    ui: &App,
    state: &Shared,
    previous: f32,
    y: f32,
    visible: f32,
    content: f32,
) {
    hide_reaction_tip(ui, state);
    // Moving up away from the exact bottom is the user taking over
    // (wheel, scrollbar, PageUp): cancel any pending auto-scroll so it
    // does not fight them. Programmatic pinning lands exactly on the
    // bottom, so it never trips this.
    if scroll::user_scrolled_up(previous, y, visible, content) {
        let mut st = state.borrow_mut();
        st.scroll_gen = st.scroll_gen.wrapping_add(1);
    }
    if scroll::is_at_bottom(y, visible, content, 24.0) {
        if state.borrow().history_unseen {
            state.borrow_mut().history_unseen = false;
            ui.set_history_unseen(false);
        }
        // Read to the bottom of the latest page: the unread bar/badge
        // must clear by itself, not only via the Mark-as-read button.
        if !state.borrow().history_next {
            mark_open_room_read(ui, state);
        }
    }
    if scroll::reached_top(previous, y, visible, content) {
        load_older(ui, state);
    } else if scroll::reached_bottom(previous, y, visible, content) {
        // `scroll .wrapper`: at the bottom, `getMoreNext` (`loadNextMessages`).
        // The top edge wins when both could match, same as the `if / else if`.
        load_next(ui, state);
    }
}

fn edit_policy(st: &State) -> editmsg::Policy {
    editmsg::Policy {
        allow_edit: st.setting_bool("Message_AllowEditing", true),
        allow_delete: st.setting_bool("Message_AllowDeleting", true),
        block_edit_minutes: st.setting_i64("Message_AllowEditing_BlockEditInMinutes", 0),
        block_delete_minutes: st.setting_i64("Message_AllowDeleting_BlockDeleteInMinutes", 0),
        can_edit: st.can("edit-message"),
        can_delete: st.can("delete-message"),
        can_force_delete: st.can("force-delete-message"),
        now_secs: chrono::Utc::now().timestamp(),
    }
}

fn edit_subject<'a>(st: &'a State, message: &'a ChatMessage) -> editmsg::Subject<'a> {
    editmsg::Subject {
        own: editmsg::is_own(
            message
                .raw
                .pointer("/u/_id")
                .and_then(|value| value.as_str())
                .unwrap_or(""),
            &message.username,
            st.me
                .get("_id")
                .and_then(|value| value.as_str())
                .unwrap_or(""),
            &st.my_username(),
        ),
        system: message.system(),
        ts: &message.ts,
    }
}

fn own_message_ids(st: &State) -> Vec<String> {
    let my_id = st
        .me
        .get("_id")
        .and_then(|value| value.as_str())
        .unwrap_or("");
    let my_name = st.my_username();
    st.messages
        .iter()
        .filter(|message| {
            !message.system()
                && editmsg::is_own(
                    message
                        .raw
                        .pointer("/u/_id")
                        .and_then(|value| value.as_str())
                        .unwrap_or(""),
                    &message.username,
                    my_id,
                    &my_name,
                )
        })
        .map(|message| message.id.clone())
        .collect()
}

fn show_composer(ui: &App, text: &str, caret_at_end: bool) {
    let caret = if caret_at_end { text.len() as i32 } else { 0 };
    ui.invoke_replace_composer(text.into(), caret);
    ui.invoke_focus_composer();
}

/// Clears `RESTORING_DRAFT` when the room-switch write finishes.
struct DraftRestore;

impl Drop for DraftRestore {
    fn drop(&mut self) {
        RESTORING_DRAFT.with(|flag| flag.set(false));
    }
}

/// Put `messagebox_${rid}` back into the one composer field.
fn restore_composer_draft(ui: &App, state: &Shared) {
    let draft = {
        let st = state.borrow();
        zocket_protocol::load_messagebox(&st.messagebox, &st.selected)
    };
    RESTORING_DRAFT.with(|flag| flag.set(true));
    let _restore = DraftRestore;
    let _hold = hold_composer(state);
    let caret = i32::try_from(draft.len()).unwrap_or(i32::MAX);
    ui.invoke_load_composer_draft(draft.into(), caret);
}


/// Plain typing in the first moments after the search panel opens goes
/// to the search field, even if Slint focus has not landed there (the
/// opening click can hand focus back to the composer). Once the field
/// itself is focused, keys take the normal path.
fn search_typing(
    ui: &App,
    state: &Shared,
    event: &slint::winit_030::winit::event::KeyEvent,
    ctrl: bool,
    meta: bool,
    alt: bool,
    composing: bool,
) -> bool {
    use slint::winit_030::winit::keyboard::{Key, NamedKey};
    if ctrl || meta || alt || composing || ui.get_modal_open() {
        return false;
    }
    if matches!(current_focus(ui), paste::FocusOwner::Field) {
        return false;
    }
    let text = match &event.logical_key {
        Key::Character(text) if !text.chars().any(char::is_control) => text.to_string(),
        Key::Named(NamedKey::Backspace) => String::new(),
        _ => return false,
    };
    let backspace = matches!(event.logical_key, Key::Named(NamedKey::Backspace));
    let query = {
        let mut st = state.borrow_mut();
        if st.flex != "rocket-search" {
            return false;
        }
        match st.search_focus_until {
            Some(until) if std::time::Instant::now() < until => {}
            _ => return false,
        }
        if backspace {
            st.flex_query.pop();
        } else {
            st.flex_query.push_str(&text);
        }
        if !st.search_global_mode {
            st.search_limit = 0;
            st.flex_messages.clear();
            st.flex_loaded = false;
            st.flex_has_more = false;
            st.search_cursors.clear();
            st.search_has_older = false;
            st.search_scanned = 0;
            st.search_older_pending = false;
            st.flex_gen = st.flex_gen.wrapping_add(1);
        }
        st.flex_query.clone()
    };
    ui.set_flex_query(query.into());
    ui.set_flex_search_focus_gen(ui.get_flex_search_focus_gen() + 1);
    if state.borrow().search_global_mode {
        view::flex(ui, state);
    } else {
        bump_search_scroll(ui, state);
        view::flex(ui, state);
        reload_flex(ui, state);
    }
    true
}

/// `main.js` keydown: focus the message box when no field is focused.
fn composer_focus_action(
    ui: &App,
    event: &slint::winit_030::winit::event::KeyEvent,
) -> Option<shortcut::TypeToFocus> {
    use slint::winit_030::winit::keyboard::PhysicalKey;
    let PhysicalKey::Code(code) = event.physical_key else {
        return None;
    };
    let (ctrl, meta, _, _) = key_mods();
    let focus = current_focus(ui);
    let field_focused = !matches!(focus, paste::FocusOwner::None);
    // The schedule panel has its own inputs; typing there must never be
    // stolen for the composer behind it, even between field clicks.
    let composer_present = ui.get_screen().as_str() == "main"
        && ui.get_room_open()
        && !ui.get_read_only()
        && !ui.get_presence_open()
        && !ui.get_attach_preview_open()
        && !(ui.get_screen().as_str() == "attachments");
    Some(shortcut::type_to_focus(
        shortcut::dom_key_code(code),
        ctrl || ui.get_ctrl_held(),
        meta,
        field_focused,
        ui.get_lightbox_open(),
        composer_present,
        ui.global::<InputFocus>().get_composing(),
    ))
}

/// Leave edit mode and put back the composer text from before it started.
fn leave_edit(ui: &App, state: &Shared) {
    let current = ui.get_composer_text().to_string();
    let saved = {
        let mut st = state.borrow_mut();
        if let Some(id) = st.editing.clone() {
            let original = st
                .messages
                .iter()
                .find(|message| message.id == id)
                .map(|message| message.text.clone());
            if let Some(original) = original {
                editmsg::remember_draft(&mut st.edit_drafts, &id, &current, &original);
            }
        }
        st.editing = None;
        std::mem::take(&mut st.edit_saved)
    };
    ui.set_editing(false);
    let _hold = hold_composer(state);
    if saved.is_empty() {
        ui.invoke_clear_composer();
    } else {
        show_composer(ui, &saved, true);
    }
}

fn escape_edit(ui: &App, state: &Shared) {
    let current = ui.get_composer_text().to_string();
    let original = {
        let st = state.borrow();
        let Some(id) = st.editing.clone() else {
            return;
        };
        st.messages
            .iter()
            .find(|message| message.id == id)
            .map(|message| message.text.clone())
            .unwrap_or_default()
    };
    if editmsg::escape_restores(&current, &original) {
        let _hold = hold_composer(state);
        show_composer(ui, &original, true);
        return;
    }
    // Bind first: a temporary Ref in an if-let scrutinee lives through
    // the body, so borrow_mut inside panicked on the second Escape
    // (the "internal error" toast while cancelling an edit).
    let editing_id = state.borrow().editing.clone();
    if let Some(id) = editing_id {
        state.borrow_mut().edit_drafts.remove(&id);
    }
    leave_edit(ui, state);
}

fn begin_edit(ui: &App, state: &Shared, id: &str, caret_at_end: bool) {
    let current = ui.get_composer_text().to_string();
    let body = {
        let st = state.borrow();
        let Some(message) = st.messages.iter().find(|message| message.id == id) else {
            return;
        };
        if !editmsg::may_enter(&edit_policy(&st), &edit_subject(&st, message)) {
            return;
        }
        let draft = st.edit_drafts.get(id).map(String::as_str);
        let description = editmsg::attachment_description(&message.raw);
        editmsg::edit_body(&message.text, description, draft).to_string()
    };
    {
        let mut st = state.borrow_mut();
        if st.editing.is_none() {
            st.edit_saved = current;
        } else if st.editing.as_deref() != Some(id) {
            if let Some(prev) = st.editing.clone() {
                let original = st
                    .messages
                    .iter()
                    .find(|message| message.id == prev)
                    .map(|message| message.text.clone());
                if let Some(original) = original {
                    editmsg::remember_draft(&mut st.edit_drafts, &prev, &current, &original);
                }
            }
        }
        st.editing = Some(id.to_string());
    }
    ui.set_editing(true);
    let _hold = hold_composer(state);
    show_composer(ui, &body, caret_at_end);
}

fn step_edit(ui: &App, state: &Shared, older: bool) {
    let (ids, editing) = {
        let st = state.borrow();
        let editing = st.editing.clone();
        (own_message_ids(&st), editing)
    };
    let index = editing
        .as_ref()
        .and_then(|id| ids.iter().position(|have| have == id));
    match editmsg::step(older, editing.is_some(), index, ids.len()) {
        editmsg::Step::Edit {
            index,
            caret_at_end,
        } => begin_edit(ui, state, &ids[index], caret_at_end),
        editmsg::Step::Leave => leave_edit(ui, state),
        editmsg::Step::None => {}
    }
}

fn submit_edit(ui: &App, state: &Shared, text: String) {
    let prepared = {
        let st = state.borrow();
        let Some(id) = st.editing.clone() else {
            return;
        };
        let Some(message) = st.messages.iter().find(|message| message.id == id) else {
            return;
        };
        let description = editmsg::attachment_description(&message.raw).is_some();
        (
            id,
            st.selected.clone(),
            message.text.clone(),
            description,
            message.system(),
        )
    };
    let (id, room_id, previous, description, system) = prepared;
    if system {
        return;
    }
    if text.trim().is_empty() {
        if description {
            leave_edit(ui, state);
            stop_typing_now(state);
            update_message(ui, state, id, room_id, String::new(), previous, true);
        } else {
            let _hold = hold_composer(state);
            show_composer(ui, &previous, true);
            ask_delete(ui, state, &id);
        }
        return;
    }
    leave_edit(ui, state);
    // `chatMessages.update` calls `stopTyping` after the edit leaves the field.
    stop_typing_now(state);
    update_message(ui, state, id, room_id, text, previous, description);
}

fn update_message(
    ui: &App,
    state: &Shared,
    id: String,
    room_id: String,
    text: String,
    previous: String,
    description: bool,
) {
    let Some(session) = session(state) else {
        return;
    };
    let _ = ui;
    background(
        move || {
            session
                .call(
                    "updateMessage",
                    zocket_protocol::update_message_params(&id, &room_id, &text),
                )
                .map(|_| (id, text, previous, description))
                .map_err(|err| err.to_string())
        },
        |ui, state, result| match result {
            Ok((id, text, previous, description)) => {
                state.borrow_mut().edit_drafts.remove(&id);
                // A caption edit keeps `msg` and changes `attachments[0].description`.
                // The stream copy is the one that lands. A body edit can show immediately.
                if !description && text != previous {
                    stamp_edit(state, &id, &text, &previous);
                    view::messages(ui, state);
                    if !state.borrow().flex.is_empty() {
                        view::flex(ui, state);
                    }
                }
            }
            Err(err) => notice(ui, message_error(&state.borrow().lang, &err)),
        },
    );
}

fn stamp_edit(state: &Shared, id: &str, text: &str, previous: &str) {
    let (editor_id, editor_name) = {
        let st = state.borrow();
        (
            st.me
                .get("_id")
                .and_then(|value| value.as_str())
                .unwrap_or("")
                .to_string(),
            st.my_username(),
        )
    };
    let edited_at = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    let mut st = state.borrow_mut();
    if let Some(message) = st
        .messages
        .iter_mut()
        .find(|message| message.id == id && message.text == previous)
    {
        zocket_protocol::apply_local_edit(message, text, &editor_id, &editor_name, &edited_at);
    }
    if let Some(message) = st
        .flex_messages
        .iter_mut()
        .find(|message| message.id == id && message.text == previous)
    {
        zocket_protocol::apply_local_edit(message, text, &editor_id, &editor_name, &edited_at);
    }
}

fn message_error(lang: &str, err: &str) -> String {
    let key = match err {
        "Message editing is blocked" => "error-message-editing-blocked",
        "Message deleting is blocked" => "error-message-deleting-blocked",
        _ => "",
    };
    if key.is_empty() {
        err.to_string()
    } else {
        i18n::t(lang, key)
    }
}

fn ask_delete(ui: &App, state: &Shared, id: &str) {
    let blocked = {
        let st = state.borrow();
        // Room rows and flex copies (pinned/search lists) alike.
        // System messages (a pin announcement) delete like any other
        // when the server permits it: own message with deleting
        // allowed, or a delete/force-delete permission. The UI only
        // offers the button then; this re-check is the gate.
        let message = st
            .messages
            .iter()
            .find(|message| message.id == id)
            .or_else(|| st.flex_messages.iter().find(|message| message.id == id));
        match message {
            Some(message) => {
                if !editmsg::show_delete(&edit_policy(&st), &edit_subject(&st, message)) {
                    return;
                }
                editmsg::delete_is_blocked(&edit_policy(&st), &edit_subject(&st, message))
            }
            None => return,
        }
    };
    let lang = state.borrow().lang.clone();
    if blocked {
        notice(ui, i18n::t(&lang, "Message_deleting_blocked"));
        return;
    }
    show_modal(
        ui,
        state,
        "delete",
        &i18n::t(&lang, "Are_you_sure"),
        &i18n::t(&lang, "You_will_not_be_able_to_recover"),
        &i18n::t(&lang, "Yes_delete_it"),
        &i18n::t(&lang, "Cancel"),
        true,
        false,
        "",
    );
    state.borrow_mut().confirm = Some(("delete".into(), id.to_string()));
}

fn send_message(ui: &App, state: &Shared, text: String) {
    popup::close(ui, state);
    // `chatMessages.send` trims the field to decide whether to send, then
    // prepends the permalink. A blank field leaves the preview in place.
    let text = text.trim_end().to_string();
    let text = if zocket_protocol::composer_has_text(&text) {
        let text = prefixed_reply(state, &text);
        if state.borrow().reply.is_some() {
            clear_reply(ui, state, false);
        }
        text
    } else {
        text
    };
    if let Some(reaction) = compose::plus_reaction(&text) {
        let message_id = {
            let st = state.borrow();
            compose::newest_message_id(
                st.messages
                    .iter()
                    .map(|message| (message.id.as_str(), message.ts.as_str())),
            )
            .map(str::to_string)
        };
        // No loaded message: `lastMessage._id` throws and the field stays.
        let Some(message_id) = message_id else {
            return;
        };
        {
            let _hold = hold_composer(state);
            ui.invoke_clear_composer();
        }
        react_last(state, reaction.to_string(), message_id);
        return;
    }
    if state.borrow().editing.is_some() {
        submit_edit(ui, state, text);
        return;
    }
    if !text.trim().is_empty() {
        let room = state.borrow().selected.clone();
        let notices = state.borrow_mut().typing_out.send(&room);
        publish_typing(state, notices);
    }
    {
        let _hold = hold_composer(state);
        ui.invoke_clear_composer();
    }
    if text.trim().is_empty() {
        return;
    }
    let route = {
        let st = state.borrow();
        let allow = st.setting_bool("Message_AllowUnrecognizedSlashCommand", false);
        let permissions = st.permissions.clone();
        popup::route_composer(&text, &st.commands, allow, |perm| {
            permissions.contains(perm)
        })
    };
    match route {
        popup::ComposerSend::Message => send_text(ui, state, text),
        popup::ComposerSend::Method { cmd, params } => run_slash(ui, state, cmd, params, text),
        popup::ComposerSend::Client { cmd, params } => run_client_command(ui, state, &cmd, &params),
        popup::ComposerSend::Unknown { command } => show_unknown_command(ui, state, &command),
    }
}

/// Put a failed send back without wiping anything typed since the field was cleared.
///
/// The room that is on screen is updated in the composer. Any other room is
/// merged into `messagebox_${rid}` so switching back shows the text. The failed
/// text goes first. A reply permalink that `send_message` already prepended is
/// kept: that is the text that would have been sent.
fn restore_failed_draft(ui: &App, state: &Shared, room_id: &str, text: &str) {
    if text.is_empty() {
        return;
    }
    let selected = state.borrow().selected.clone();
    if selected == room_id {
        let current = ui.get_composer_text().to_string();
        let restored = if current.is_empty() {
            text.to_string()
        } else {
            format!("{text}\n{current}")
        };
        // Same guards as `restore_composer_draft`. This write is not a keyup,
        // so the mention popup must stay shut and typing must not start.
        RESTORING_DRAFT.with(|flag| flag.set(true));
        let _restore = DraftRestore;
        let _hold = hold_composer(state);
        show_composer(ui, &restored, true);
        return;
    }
    let mut st = state.borrow_mut();
    let existing = zocket_protocol::load_messagebox(&st.messagebox, room_id);
    let merged = if existing.is_empty() {
        text.to_string()
    } else {
        format!("{text}\n{existing}")
    };
    zocket_protocol::store_messagebox(&mut st.messagebox, room_id, &merged);
}

/// `background` skips `done` when `work` panics, which would skip draft restore.
/// Turn that panic into `Err` so `done` still runs.
fn map_panic<T>(what: &str, work: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    match catch_unwind(AssertUnwindSafe(work)) {
        Ok(result) => result,
        Err(payload) => {
            eprintln!(
                "zocket: {what} panicked: {}",
                panic_payload(payload.as_ref())
            );
            Err(INTERNAL_ERROR.to_string())
        }
    }
}

fn not_signed_in(lang: &str) -> &'static str {
    if lang == "ja" {
        "ログインしていないため、送信できませんでした。"
    } else {
        "Not signed in, so the message was not sent."
    }
}

fn send_text(ui: &App, state: &Shared, text: String) {
    let Some(session) = session(state) else {
        // The composer was already cleared. Put the draft back.
        let (room_id, lang) = {
            let st = state.borrow();
            (st.selected.clone(), st.lang.clone())
        };
        restore_failed_draft(ui, state, &room_id, &text);
        notice(ui, not_signed_in(&lang));
        return;
    };
    let room_id = state.borrow().selected.clone();
    match otr::seal(state, &room_id, &text) {
        Ok(Some((id, cipher))) => {
            background(
                move || {
                    let result = map_panic("send", || otr::send(&session, &room_id, &id, &cipher));
                    (room_id, text, result)
                },
                |ui, state, (room_id, text, result)| match result {
                    Ok(message) => push_sent(ui, state, message),
                    Err(err) => {
                        notice(ui, err);
                        restore_failed_draft(ui, state, &room_id, &text);
                    }
                },
            );
            return;
        }
        Ok(None) => {}
        Err(err) => {
            notice(ui, err);
            restore_failed_draft(ui, state, &room_id, &text);
            return;
        }
    }
    background(
        move || {
            let result = map_panic("send", || {
                session.send(&room_id, &text).map_err(|e| e.to_string())
            });
            (room_id, text, result)
        },
        |ui, state, (room_id, text, result)| match result {
            Ok(message) => push_sent(ui, state, message),
            Err(err) => {
                notice(ui, err);
                restore_failed_draft(ui, state, &room_id, &text);
            }
        },
    );
}

fn run_slash(ui: &App, state: &Shared, cmd: String, params: String, text: String) {
    let Some(session) = session(state) else {
        let (room_id, lang) = {
            let st = state.borrow();
            (st.selected.clone(), st.lang.clone())
        };
        restore_failed_draft(ui, state, &room_id, &text);
        notice(ui, not_signed_in(&lang));
        return;
    };
    let room_id = state.borrow().selected.clone();
    let msg = SlashMessage {
        id: zocket_protocol::meteor_id(),
        room_id: room_id.clone(),
        text: text.clone(),
    };
    background(
        move || {
            let result = map_panic("slash command", || {
                session
                    .slash_command(&cmd, &params, &msg)
                    .map(|_| ())
                    .map_err(|err| err.to_string())
            });
            (room_id, text, result)
        },
        |ui, state, (room_id, text, result)| {
            if let Err(err) = result {
                notice(ui, err);
                restore_failed_draft(ui, state, &room_id, &text);
            }
        },
    );
}

fn run_client_command(ui: &App, state: &Shared, cmd: &str, params: &str) {
    if cmd != "open" {
        return;
    }
    let rooms = state.borrow().rooms.clone();
    let plan = popup::open_plan(params, &rooms);
    if let Some(id) = plan.room_id {
        open_room(ui, state, id);
    }
    if let Some(username) = plan.direct {
        open_person(ui, state, username);
    }
}

fn show_unknown_command(ui: &App, state: &Shared, command: &str) {
    let (lang, room_id, username) = {
        let st = state.borrow();
        (
            st.lang.clone(),
            st.selected.clone(),
            st.setting_str("InternalHubot_Username", "rocket.cat"),
        )
    };
    if room_id.is_empty() {
        return;
    }
    let text = i18n::tf(&lang, "No_such_command", &[("command", command)]);
    let id = zocket_protocol::meteor_id();
    let ts = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    let message = zocket_protocol::message_from_value(&json!({
        "_id": id,
        "rid": room_id,
        "msg": text,
        "ts": ts,
        "private": true,
        "u": { "username": username }
    }));
    push_local(ui, state, message);
}

fn push_local(ui: &App, state: &Shared, message: ChatMessage) {
    let follow = ui.invoke_is_at_bottom();
    {
        let mut st = state.borrow_mut();
        if accept_stream_message(st.history_next)
            && message.room_id == st.selected
            && !st.messages.iter().any(|item| item.id == message.id)
        {
            st.messages.push(message);
            if !follow {
                st.history_unseen = true;
            }
        }
        if accept_stream_message(st.history_next) && follow {
            st.history_unseen = false;
        }
    }
    if !accept_stream_message(state.borrow().history_next) {
        return;
    }
    view::messages(ui, state);
    if follow {
        ui.invoke_scroll_to_end();
        schedule_scroll(ui, state);
    }
}

pub(crate) fn push_sent(ui: &App, state: &Shared, message: ChatMessage) {
    // Own send always lands on the new message, even a tall multi-line one.
    let follow = true;
    let shown = {
        let mut st = state.borrow_mut();
        if let Some(room) = st.rooms.iter_mut().find(|room| room.id == message.room_id) {
            zocket_protocol::note_message(room, &message.ts, &message.text);
        }
        let show = accept_stream_message(st.history_next);
        if show && message.room_id == st.selected && !st.messages.iter().any(|m| m.id == message.id)
        {
            st.messages.push(message);
            if !follow {
                st.history_unseen = true;
            }
        }
        if show && follow {
            st.history_unseen = false;
        }
        show
    };
    view::sidebar(ui, state);
    if !shown {
        return;
    }
    view::messages(ui, state);
    if follow {
        ui.invoke_scroll_to_end();
        schedule_scroll_force(ui, state);
    }
}

fn dm_peer(state: &Shared) -> String {
    let st = state.borrow();
    st.room()
        .filter(|room| room.kind == "d")
        .and_then(|room| room.sub.get("name").and_then(|v| v.as_str()))
        .unwrap_or("")
        .to_string()
}

fn user_info_action(ui: &App, state: &Shared, id: String) {
    if matches!(
        id.as_str(),
        "start-video" | "start-audio" | "join-video" | "join-audio"
    ) {
        call::user_action(ui, state, &id);
        return;
    }
    if id == "dm" {
        let username = state.borrow().flex_user.clone();
        state.borrow_mut().flex.clear();
        ui.set_flex_open(false);
        ui.set_screen("main".into());
        open_person(ui, state, username);
        return;
    }
    if id == "mute" || id == "remove" {
        let lang = state.borrow().lang.clone();
        let room_label = {
            let st = state.borrow();
            st.room()
                .map(|room| {
                    let fname = room.sub.get("fname").and_then(|v| v.as_str()).unwrap_or("");
                    if !fname.is_empty() {
                        fname.to_string()
                    } else if !room.name.is_empty() {
                        room.name.clone()
                    } else {
                        room.sub
                            .get("name")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string()
                    }
                })
                .unwrap_or_default()
        };
        let (kind, body_key, confirm_key) = if id == "mute" {
            (
                "user-mute",
                "The_user_wont_be_able_to_type_in_s",
                "Yes_mute_user",
            )
        } else {
            (
                "user-remove",
                "The_user_will_be_removed_from_s",
                "Yes_remove_user",
            )
        };
        let body = i18n::tf(&lang, body_key, &[("room", &room_label)]);
        show_modal(
            ui,
            state,
            kind,
            &i18n::t(&lang, "Are_you_sure"),
            &body,
            &i18n::t(&lang, confirm_key),
            &i18n::t(&lang, "Cancel"),
            true,
            false,
            "",
        );
        return;
    }
    dispatch_user_action(state, &id);
}

fn dispatch_user_action(state: &Shared, action: &str) {
    let Some(session) = session(state) else {
        return;
    };
    let (rid, username, user_id) = {
        let st = state.borrow();
        (
            st.selected.clone(),
            st.flex_user.clone(),
            if st.flex == "members-list" && !st.menu_user_id.is_empty() {
                st.menu_user_id.clone()
            } else {
                st.flex_profile
                    .as_ref()
                    .map(|profile| profile.id.clone())
                    .unwrap_or_default()
            },
        )
    };
    if rid.is_empty() || username.is_empty() {
        return;
    }
    let action = action.to_string();
    background(
        move || {
            let result = match action.as_str() {
                "block" => session.set_block(&rid, &user_id, true),
                "unblock" => session.set_block(&rid, &user_id, false),
                "mute" => session.set_mute(&rid, &username, true),
                "unmute" => session.set_mute(&rid, &username, false),
                "ignore" => session.set_ignore(&rid, &user_id, true),
                "unignore" => session.set_ignore(&rid, &user_id, false),
                "remove" => session.remove_user(&rid, &username),
                "owner" => session.set_room_role(&rid, &user_id, "owner", true),
                "unowner" => session.set_room_role(&rid, &user_id, "owner", false),
                "leader" => session.set_room_role(&rid, &user_id, "leader", true),
                "unleader" => session.set_room_role(&rid, &user_id, "leader", false),
                "mod" => session.set_room_role(&rid, &user_id, "moderator", true),
                "unmod" => session.set_room_role(&rid, &user_id, "moderator", false),
                _ => Ok(serde_json::Value::Null),
            };
            (
                action,
                username,
                user_id,
                rid,
                result.map(|_| ()).map_err(|err| err.to_string()),
            )
        },
        finish_user_action,
    );
}

fn finish_user_action(
    ui: &App,
    state: &Shared,
    (action, username, user_id, rid, result): (String, String, String, String, Result<(), String>),
) {
    if let Err(err) = result {
        notice(ui, err);
        return;
    }
    remember_user_action(state, &action, &username, &user_id, &rid);
    let lang = state.borrow().lang.clone();
    let note = match action.as_str() {
        "block" => i18n::t(&lang, "User_is_blocked"),
        "unblock" => i18n::t(&lang, "User_is_unblocked"),
        _ => String::new(),
    };
    if action == "remove" {
        open_flex(ui, state, "members-list".into());
    } else {
        view::flex(ui, state);
    }
    if !note.is_empty() {
        notice(ui, note);
    }
}

fn remember_user_action(state: &Shared, action: &str, username: &str, user_id: &str, rid: &str) {
    let mut st = state.borrow_mut();
    match action {
        "block" | "unblock" | "mute" | "unmute" | "ignore" | "unignore" => {
            let Some(room) = st.rooms.iter_mut().find(|room| room.id == rid) else {
                return;
            };
            match action {
                "block" | "unblock" => {
                    if let Some(obj) = room.sub.as_object_mut() {
                        obj.insert("blocker".into(), serde_json::json!(action == "block"));
                    }
                }
                "mute" | "unmute" => {
                    if !room.room.is_object() {
                        room.room = serde_json::json!({});
                    }
                    let mut names = crate::strings(room.room.get("muted"));
                    if action == "mute" {
                        if !names.iter().any(|name| name == username) {
                            names.push(username.to_string());
                        }
                    } else {
                        names.retain(|name| name != username);
                    }
                    if let Some(obj) = room.room.as_object_mut() {
                        obj.insert("muted".into(), serde_json::json!(names));
                    }
                }
                "ignore" | "unignore" => {
                    let mut ids = crate::strings(room.sub.get("ignored"));
                    if action == "ignore" {
                        if !user_id.is_empty() && !ids.iter().any(|id| id == user_id) {
                            ids.push(user_id.to_string());
                        }
                    } else {
                        ids.retain(|id| id != user_id);
                    }
                    if let Some(obj) = room.sub.as_object_mut() {
                        obj.insert("ignored".into(), serde_json::json!(ids));
                    }
                }
                _ => {}
            }
        }
        "owner" | "unowner" | "leader" | "unleader" | "mod" | "unmod" => {
            let role = match action {
                "owner" | "unowner" => "owner",
                "leader" | "unleader" => "leader",
                _ => "moderator",
            };
            let roles = st.room_roles.entry(user_id.to_string()).or_default();
            if action.starts_with("un") {
                roles.retain(|item| item != role);
            } else if !roles.iter().any(|item| item == role) {
                roles.push(role.to_string());
            }
        }
        _ => {}
    }
}

fn show_user_info(ui: &App, state: &Shared, username: String) {
    if username.is_empty() {
        return;
    }
    {
        let mut st = state.borrow_mut();
        if st.flex == "user-info" && st.flex_user == username {
            st.flex.clear();
            st.flex_user.clear();
            st.flex_profile = None;
            st.begin_flex_list("");
        } else {
            st.flex = "user-info".into();
            st.flex_user = username;
            st.flex_profile = None;
            st.flex_query.clear();
            st.flex_loaded = false;
            st.flex_messages.clear();
            st.flex_members.clear();
            st.flex_member_total = 0;
            st.flex_files.clear();
            st.begin_flex_list("user-info");
        }
    }
    if state.borrow().flex.is_empty() {
        ui.set_flex_open(false);
        return;
    }
    view::flex(ui, state);
    reload_flex(ui, state);
}

fn open_message_user(ui: &App, state: &Shared, id: String) {
    let username = {
        let st = state.borrow();
        st.messages
            .iter()
            .chain(st.flex_messages.iter())
            .find(|message| message.id == id && message.kind.is_empty())
            .map(|message| message.username.clone())
    };
    let Some(username) = username.filter(|name| !name.is_empty()) else {
        return;
    };
    open_person_click(ui, state, username);
}

/// `openProfileTabOrOpenDM`. The setting defaults off, so a click opens the
/// user card. On, it calls `createDirectMessage` and opens that room.
fn open_person_click(ui: &App, state: &Shared, username: String) {
    if username.is_empty() {
        return;
    }
    let direct = state
        .borrow()
        .setting_bool("UI_Click_Direct_Message", false);
    if zocket_protocol::member_click(direct) == zocket_protocol::MemberClick::Profile {
        show_user_info(ui, state, username);
        return;
    }
    let Some(session) = session(state) else {
        show_user_info(ui, state, username);
        return;
    };
    background(
        move || {
            let result = session
                .create_direct_message(&username)
                .map_err(|err| err.to_string());
            (username, result)
        },
        |ui, state, (username, result)| match result {
            Ok(rid) => open_room(ui, state, rid),
            Err(err) => {
                if zocket_protocol::direct_error_opens_profile(&err) {
                    show_user_info(ui, state, username);
                } else {
                    notice(ui, err);
                }
            }
        },
    );
}


fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// One-paragraph snippet for list cards (reminder / scheduled / catch-up).
/// Collapses every run of whitespace (newlines included) to a single space
/// and truncates with an ellipsis, so a long multiline message can never
/// paint past its fixed-height card. The Slint side additionally clips the
/// text to two lines.
fn card_snippet(text: &str, max_chars: usize) -> String {
    let flat: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= max_chars {
        flat
    } else {
        let cut: String = flat.chars().take(max_chars).collect();
        format!("{}…", cut.trim_end())
    }
}

fn paint_schedule(ui: &App, state: &Shared) {
    let st = state.borrow();
    ui.set_schedule_missed(schedule::missed_count(&st.scheduled));
    ui.set_schedule_unsent(schedule::unsent_count(&st.scheduled));
    ui.set_schedule_sent_count(schedule::sent_count(&st.scheduled));
    let rows: Vec<ScheduleRow> = st
        .scheduled
        .iter()
        .map(|entry| ScheduleRow {
            id: entry.id.clone().into(),
            when: schedule::format_local(entry.due).into(),
            room: entry.room_label.clone().into(),
            text: card_snippet(&entry.text, 100).into(),
            status: schedule::status_label(&entry.status).into(),
            missed: entry.status == "missed",
            files: if entry.files.is_empty() {
                String::new()
            } else {
                format!("添付{}件", entry.files.len())
            }
            .into(),
        })
        .collect();
    drop(st);
    ui.set_schedule_rows(model(rows));
}

/// Calendar + hour/minute models for a DateTimePicker, from the chosen
/// due time and the displayed month. Shared by scheduled send and the
/// presence status schedule.
fn picker_models(
    due: i64,
    shown: (i32, u32),
) -> (String, Vec<CalDay>, Vec<TimeCell>, Vec<TimeCell>) {
    let (due_year, due_month, due_day, due_hour, due_minute) =
        schedule::parts(due).unwrap_or((2026, 1, 1, 9, 0));
    let (year, month) = if shown.0 == 0 {
        (due_year, due_month)
    } else {
        shown
    };
    let today = schedule::parts(now_secs());
    let title = format!("{year}年{month}月");
    let days: Vec<CalDay> = schedule::calendar(year, month)
        .into_iter()
        .map(|day| CalDay {
            day: day.map(|d| d as i32).unwrap_or(0),
            label: day.map(|d| d.to_string()).unwrap_or_default().into(),
            selected: day == Some(due_day) && year == due_year && month == due_month,
            today: day.is_some()
                && today.is_some_and(|(ty, tm, td, _, _)| ty == year && tm == month && Some(td) == day),
        })
        .collect();
    let hours: Vec<TimeCell> = (0..24)
        .map(|hour| TimeCell {
            value: hour as i32,
            label: format!("{hour}").into(),
            selected: hour == due_hour,
        })
        .collect();
    let minutes: Vec<TimeCell> = (0..60)
        .map(|minute| TimeCell {
            value: minute as i32,
            label: format!("{minute:02}").into(),
            selected: minute == due_minute,
        })
        .collect();
    (title, days, hours, minutes)
}

fn paint_schedule_picker(ui: &App, state: &Shared) {
    let due = schedule::parse_local(ui.get_schedule_when().as_str())
        .unwrap_or_else(|| now_secs() + 3600);
    let shown = state.borrow().schedule_cal;
    let (title, days, hours, minutes) = picker_models(due, shown);
    ui.set_schedule_cal_title(title.into());
    ui.set_schedule_cal_days(model(days));
    ui.set_schedule_hours(model(hours));
    ui.set_schedule_minutes(model(minutes));
    if let Some((_, _, _, hour, minute)) = schedule::parts(due) {
        ui.set_schedule_selected_hour(hour as i32);
        ui.set_schedule_selected_minute(minute as i32);
    }
}

fn paint_presence_picker(ui: &App, state: &Shared) {
    let due = schedule::parse_local(ui.get_presence_when().as_str())
        .unwrap_or_else(|| now_secs() + 3600);
    let shown = state.borrow().presence_cal;
    let (title, days, hours, minutes) = picker_models(due, shown);
    ui.set_presence_cal_title(title.into());
    ui.set_presence_cal_days(model(days));
    ui.set_presence_hours(model(hours));
    ui.set_presence_minutes(model(minutes));
    if let Some((_, _, _, hour, minute)) = schedule::parts(due) {
        ui.set_presence_selected_hour(hour as i32);
        ui.set_presence_selected_minute(minute as i32);
    }
}

/// Apply a manual presence status (`UserPresence:setDefaultStatus`),
/// updating the local me document and sidebar dot at once.
fn apply_status(ui: &App, state: &Shared, value: &str) {
    if !presence_sched::valid(value) {
        return;
    }
    if let Some(session) = session(state) {
        let status = value.to_string();
        std::thread::spawn(move || {
            let _ = session.call("UserPresence:setDefaultStatus", json!([status]));
        });
    }
    {
        let mut st = state.borrow_mut();
        st.me["status"] = json!(value);
        st.me["statusDefault"] = json!(value);
        let name = st.my_username();
        if !name.is_empty() {
            st.presence.insert(name, value.to_string());
        }
        let server = st.server.clone();
        st.hosts.set_presence(&server, value);
        if st.persist_hosts {
            st.hosts.save();
        }
    }
    view::me(ui, state);
    view::sidebar(ui, state);
}

fn paint_presence(ui: &App, state: &Shared) {
    let st = state.borrow();
    ui.set_presence_now(st.presence_now.clone().into());
    ui.set_presence_target(st.presence_target.clone().into());
    ui.set_presence_plan_label(
        st.presence_plan
            .as_ref()
            .map(|plan| {
                format!(
                    "予約中: {} に {} へ変更（現在 {}）",
                    schedule::format_local(plan.due),
                    presence_sched::label(&plan.target_status),
                    presence_sched::label(&plan.now_status)
                )
            })
            .unwrap_or_default()
            .into(),
    );
}

fn open_presence_popup(ui: &App, state: &Shared) {
    let (now_status, target, due) = {
        let st = state.borrow();
        if let Some(plan) = &st.presence_plan {
            (plan.now_status.clone(), plan.target_status.clone(), plan.due)
        } else {
            let current = st
                .me
                .get("statusDefault")
                .or_else(|| st.me.get("status"))
                .and_then(|v| v.as_str())
                .filter(|status| presence_sched::valid(status))
                .unwrap_or("online")
                .to_string();
            let target = if current == "online" { "away" } else { "online" }.to_string();
            (current, target, now_secs())
        }
    };
    {
        let mut st = state.borrow_mut();
        st.presence_now = now_status;
        st.presence_target = target;
        st.presence_cal = (0, 0);
    }
    ui.set_presence_when(schedule::format_local(due).into());
    paint_presence(ui, state);
    paint_presence_picker(ui, state);
    ui.set_presence_scroll_gen(ui.get_presence_scroll_gen().wrapping_add(1));
    ui.set_presence_open(true);
}

fn open_font_popup(ui: &App, state: &Shared) {
    {
        let mut state = state.borrow_mut();
        state.font_choice = fonts::load_choice();
        if state.font_names.is_empty() {
            state.font_names = fonts::installed_families();
        }
    }
    ui.set_font_query("".into());
    paint_font_popup(ui, state, "");
    ui.set_font_open(true);
}

fn paint_font_popup(ui: &App, state: &Shared, query: &str) {
    let (names, current, size) = {
        let state = state.borrow();
        (
            fonts::filter_families(&state.font_names, query),
            state.font_choice.family.clone(),
            state.font_choice.size,
        )
    };
    // "" first row = default stack; only shown without a query.
    let mut rows: Vec<slint::SharedString> = Vec::new();
    if query.trim().is_empty() {
        rows.push("".into());
    }
    rows.extend(names.into_iter().map(Into::into));
    ui.set_font_names(model(rows));
    ui.set_font_current(current.into());
    ui.set_font_size_value(size);
}

/// Apply + persist a font family/size pick immediately, app-wide.
/// Empty family restores the default stack. Japanese fallbacks stay
/// registered in the collection either way.
fn apply_font_choice(ui: &App, state: &Shared, family: Option<String>, size: Option<i32>) {
    let choice = {
        let mut state = state.borrow_mut();
        if let Some(family) = family {
            state.font_choice.family = family;
        }
        if let Some(size) = size {
            state.font_choice.size = size.clamp(12, 16);
        }
        state.font_choice.clone()
    };
    fonts::save_choice(&choice);
    let effective = if choice.family.is_empty() {
        fonts::install()
    } else {
        choice.family.clone()
    };
    fonts::set_body_family(&effective);
    ui.global::<Theme>().set_font(effective.into());
    ui.global::<Theme>().set_font_size(choice.size as f32);
    let query = ui.get_font_query().to_string();
    paint_font_popup(ui, state, &query);
    view::preferences(ui, state);
}

fn presence_act(ui: &App, state: &Shared, act: &str) {
    match act {
        "close" => ui.set_presence_open(false),
        "cancel-plan" => {
            state.borrow_mut().presence_plan = None;
            presence_sched::save(None);
            paint_presence(ui, state);
            notice(ui, "ステータス予約を取り消しました");
        }
        "register" => {
            let Some(due) = schedule::parse_local(ui.get_presence_when().as_str()) else {
                notice(ui, "変更日時の形式が正しくありません");
                return;
            };
            if due <= now_secs() {
                notice(ui, "未来の日時を指定してください");
                return;
            }
            let plan = {
                let st = state.borrow();
                presence_sched::Plan {
                    now_status: st.presence_now.clone(),
                    target_status: st.presence_target.clone(),
                    due,
                }
            };
            presence_sched::save(Some(&plan));
            state.borrow_mut().presence_plan = Some(plan.clone());
            apply_status(ui, state, &plan.now_status);
            ui.set_presence_open(false);
            notice(
                ui,
                format!(
                    "{} に {} へ変更します",
                    schedule::format_local(plan.due),
                    presence_sched::label(&plan.target_status)
                ),
            );
        }
        _ => {}
    }
}

/// Fire a due presence plan. While logged out the plan stays pending
/// and applies at the next login (overdue catch-up, with a notice).
fn tick_presence(ui: &App, state: &Shared) {
    let Some(plan) = state.borrow().presence_plan.clone() else {
        return;
    };
    let Some(overdue) = presence_sched::due_state(&plan, now_secs()) else {
        return;
    };
    if session(state).is_none() {
        return;
    }
    state.borrow_mut().presence_plan = None;
    presence_sched::save(None);
    apply_status(ui, state, &plan.target_status);
    if ui.get_presence_open() {
        paint_presence(ui, state);
    }
    notice(
        ui,
        if overdue > 60 {
            format!(
                "期限を過ぎていたステータス予約を適用しました: {}",
                presence_sched::label(&plan.target_status)
            )
        } else {
            format!(
                "ステータスを {} に変更しました",
                presence_sched::label(&plan.target_status)
            )
        },
    );
}

fn schedule_room_label(state: &Shared) -> String {
    let st = state.borrow();
    st.rooms
        .get(st.schedule_room)
        .map(|room| {
            if room.name.is_empty() {
                room.id.clone()
            } else {
                room.name.clone()
            }
        })
        .unwrap_or_default()
}

fn paint_schedule_rooms(ui: &App, state: &Shared, query: &str) {
    let needle = query.to_lowercase();
    let rows: Vec<ScheduleRow> = state
        .borrow()
        .rooms
        .iter()
        .filter(|room| needle.is_empty() || room.name.to_lowercase().contains(&needle))
        .take(60)
        .map(|room| ScheduleRow {
            id: room.id.clone().into(),
            when: "".into(),
            room: if room.name.is_empty() { room.id.clone() } else { room.name.clone() }.into(),
            text: "".into(),
            status: "".into(),
            missed: false,
            files: "".into(),
        })
        .collect();
    ui.set_schedule_room_rows(model(rows));
}

fn open_schedule(ui: &App, state: &Shared) {
    if ui.get_screen().as_str() == "schedule" {
        ui.set_screen("main".into());
        return;
    }
    // Full main view like Directory: replaces any open flex panel.
    if !state.borrow().flex.is_empty() {
        close_flex_tab(ui, state);
    }
    ui.set_popover_open(false);
    {
        let mut st = state.borrow_mut();
        if let Some(index) = st.rooms.iter().position(|room| room.id == st.selected) {
            st.schedule_room = index;
        }
        st.schedule_edit.clear();
        st.schedule_files.clear();
    }
    ui.set_schedule_room_label(schedule_room_label(state).into());
    ui.set_schedule_when(schedule::format_local(now_secs()).into());
    state.borrow_mut().schedule_cal = (0, 0);
    paint_schedule(ui, state);
    paint_schedule_rooms(ui, state, "");
    paint_schedule_picker(ui, state);
    ui.set_schedule_scroll_gen(ui.get_schedule_scroll_gen().wrapping_add(1));
    paint_schedule_files(ui, state);
    ui.set_screen("schedule".into());
    // The page (and its time lists) is created after this returns;
    // centering in init is clamped before layout, so re-center once
    // the lists exist.
    {
        let weak = ui.as_weak();
        slint::Timer::single_shot(std::time::Duration::from_millis(600), move || {
            if let Some(ui) = weak.upgrade() {
                ui.set_schedule_scroll_gen(ui.get_schedule_scroll_gen().wrapping_add(1));
            }
        });
    }
    load_schedule_members(ui, state);
}

/// Target-room members for @ completion in the schedule form.
fn load_schedule_members(ui: &App, state: &Shared) {
    let Some(session) = session(state) else {
        return;
    };
    let Some(room_id) = state
        .borrow()
        .rooms
        .get(state.borrow().schedule_room)
        .map(|room| room.id.clone())
    else {
        return;
    };
    let _ = ui;
    background(
        move || {
            let members = session
                .users_of_room(&room_id, true)
                .map(|(_, records)| {
                    records
                        .iter()
                        .filter_map(|record| {
                            let username = record.get("username")?.as_str()?.to_string();
                            Some(popup::Person {
                                name: record
                                    .get("name")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("")
                                    .to_string(),
                                status: record
                                    .get("status")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("offline")
                                    .to_string(),
                                username,
                            })
                        })
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            (room_id, members)
        },
        |_ui, state, (room_id, members)| {
            let mut st = state.borrow_mut();
            let current = st
                .rooms
                .get(st.schedule_room)
                .map(|room| room.id.clone())
                .unwrap_or_default();
            if current == room_id {
                let me = st.my_username();
                st.schedule_members = members
                    .into_iter()
                    .filter(|person| person.username != me)
                    .collect();
            }
        },
    );
}

fn paint_schedule_files(ui: &App, state: &Shared) {
    let rows: Vec<ScheduleFileRow> = state
        .borrow()
        .schedule_files
        .iter()
        .map(|file| ScheduleFileRow {
            name: file.name.clone().into(),
            meta: attachments::format_size(file.size).into(),
            image: file.mime.starts_with("image/"),
        })
        .collect();
    ui.set_schedule_files(model(rows));
}

/// Pick files for the scheduled send. Paths are stored, bytes are read
/// at send time; each file is validated against the target room's
/// upload policy now so a refused type/size fails at pick time.
fn add_schedule_files(ui: &App, state: &Shared) {
    let Some(paths) = rfd::FileDialog::new().pick_files() else {
        return;
    };
    let direct = state
        .borrow()
        .rooms
        .get(state.borrow().schedule_room)
        .is_some_and(|room| room.kind == "d");
    let mut rejected = Vec::new();
    for path in paths {
        let Some(name) = path
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
            .filter(|name| !name.is_empty())
        else {
            continue;
        };
        let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        let mime = zocket_protocol::mime_from_name(&name)
            .unwrap_or("")
            .to_string();
        if let Err(err) = upload::check_for_room(&state.borrow(), direct, &name, &mime, size) {
            rejected.push(format!("{name}: {err}"));
            continue;
        }
        state.borrow_mut().schedule_files.push(schedule::FileRef {
            name,
            mime,
            path: path.to_string_lossy().to_string(),
            size: size as i64,
        });
    }
    paint_schedule_files(ui, state);
    if !rejected.is_empty() {
        notice(ui, rejected.join("\n"));
    }
}

fn cycle_schedule_room(ui: &App, state: &Shared, delta: i32) {
    {
        let mut st = state.borrow_mut();
        if st.rooms.is_empty() {
            return;
        }
        let len = st.rooms.len() as i32;
        st.schedule_room = ((st.schedule_room as i32 + delta).rem_euclid(len)) as usize;
    }
    ui.set_schedule_room_label(schedule_room_label(state).into());
}

fn register_schedule(ui: &App, state: &Shared) {
    let text = ui.get_schedule_text().to_string();
    let when = ui.get_schedule_when().to_string();
    let Some(due) = schedule::parse_local(&when) else {
        notice(ui, "送信日時の形式が正しくありません（YYYY-MM-DD HH:MM）");
        return;
    };
    if text.trim().is_empty() && state.borrow().schedule_files.is_empty() {
        notice(ui, "メッセージを入力してください");
        return;
    }
    {
        let mut st = state.borrow_mut();
        let Some(room) = st.rooms.get(st.schedule_room).cloned() else {
            return;
        };
        let label = if room.name.is_empty() { room.id.clone() } else { room.name.clone() };
        let files = std::mem::take(&mut st.schedule_files);
        if st.schedule_edit.is_empty() {
            let id = format!("{}-{}", now_secs(), st.scheduled.len());
            st.scheduled.push(schedule::Entry {
                id,
                room_id: room.id,
                room_label: label,
                text,
                due,
                status: "pending".into(),
                files,
            });
        } else {
            let edit = st.schedule_edit.clone();
            if let Some(entry) = st.scheduled.iter_mut().find(|entry| entry.id == edit) {
                entry.room_id = room.id;
                entry.room_label = label;
                entry.text = text;
                entry.due = due;
                entry.status = "pending".into();
                entry.files = files;
            }
            st.schedule_edit.clear();
        }
        schedule::save(&st.scheduled);
    }
    ui.set_schedule_text("".into());
    paint_schedule_files(ui, state);
    paint_schedule(ui, state);
    notice(ui, "予約送信を登録しました");
}

fn schedule_act(ui: &App, state: &Shared, act: &str, id: &str) {
    match act {
        "cancel" => {
            let mut st = state.borrow_mut();
            st.scheduled.retain(|entry| entry.id != id);
            schedule::save(&st.scheduled);
            drop(st);
            paint_schedule(ui, state);
        }
        "edit" => {
            let entry = state
                .borrow()
                .scheduled
                .iter()
                .find(|entry| entry.id == id)
                .cloned();
            if let Some(entry) = entry {
                {
                    let mut st = state.borrow_mut();
                    st.schedule_edit = entry.id.clone();
                    if let Some(index) =
                        st.rooms.iter().position(|room| room.id == entry.room_id)
                    {
                        st.schedule_room = index;
                    }
                }
                state.borrow_mut().schedule_files = entry.files.clone();
                ui.set_schedule_text(entry.text.into());
                ui.set_schedule_when(schedule::format_local(entry.due).into());
                state.borrow_mut().schedule_cal = (0, 0);
                paint_schedule_picker(ui, state);
                paint_schedule_files(ui, state);
                ui.set_schedule_room_label(schedule_room_label(state).into());
                load_schedule_members(ui, state);
            }
        }
        "send-now" => send_scheduled(ui, state, id),
        "clear-sent" => {
            let sent = schedule::sent_count(&state.borrow().scheduled);
            if sent > 0 {
                show_modal(
                    ui,
                    state,
                    "schedule-clear-sent",
                    "送信済みをクリア",
                    &format!("送信済みの予約 {sent} 件を一覧から削除します。よろしいですか？"),
                    "クリア",
                    "キャンセル",
                    true,
                    false,
                    "",
                );
            }
        }
        _ => {}
    }
}

fn send_scheduled(ui: &App, state: &Shared, id: &str) {
    let Some(session) = session(state) else {
        notice(ui, "ログインしていないため送信できません");
        return;
    };
    let entry = state
        .borrow()
        .scheduled
        .iter()
        .find(|entry| entry.id == id)
        .cloned();
    let Some(entry) = entry else {
        return;
    };
    let entry_id = entry.id.clone();
    background(
        move || {
            // Message first, then each attachment immediately after it.
            let mut ok = entry.text.trim().is_empty()
                || session.send(&entry.room_id, &entry.text).is_ok();
            for file in &entry.files {
                let uploaded = std::fs::read(&file.path).ok().is_some_and(|bytes| {
                    session
                        .upload_tracked(
                            zocket_protocol::UploadSpec {
                                room_id: entry.room_id.clone(),
                                name: file.name.clone(),
                                mime: if file.mime.is_empty() {
                                    "application/octet-stream".into()
                                } else {
                                    file.mime.clone()
                                },
                                bytes,
                                description: String::new(),
                                msg: String::new(),
                            },
                            None,
                        )
                        .is_ok()
                });
                ok = ok && uploaded;
            }
            (entry_id, ok)
        },
        |ui, state, (entry_id, ok)| {
            {
                let mut st = state.borrow_mut();
                if let Some(entry) =
                    st.scheduled.iter_mut().find(|entry| entry.id == entry_id)
                {
                    entry.status = if ok { "sent" } else { "failed" }.into();
                }
                schedule::save(&st.scheduled);
            }
            paint_schedule(ui, state);
            notice(
                ui,
                if ok {
                    "予約メッセージを送信しました"
                } else {
                    "予約メッセージの送信に失敗しました"
                },
            );
        },
    );
}

fn paint_reminders(ui: &App, state: &Shared) {
    let st = state.borrow();
    ui.set_reminder_count(st.reminders.len() as i32);
    ui.set_reminder_due(reminders::due_count(&st.reminders));
    let now = now_secs();
    let rows: Vec<ReminderRow> = st
        .reminders
        .iter()
        .map(|entry| ReminderRow {
            id: entry.id.clone().into(),
            when: reminders::due_label(entry.due, now).into(),
            room: entry.room_label.clone().into(),
            author: entry.author.clone().into(),
            text: card_snippet(&entry.text, 72).into(),
            due: entry.status == "due",
        })
        .collect();
    drop(st);
    ui.set_reminder_rows(model(rows));
}

fn open_reminders(ui: &App, state: &Shared) {
    if ui.get_reminder_list_open() {
        ui.set_reminder_list_open(false);
        return;
    }
    paint_reminders(ui, state);
    ui.set_reminder_list_open(true);
}

fn reminder_act(ui: &App, state: &Shared, act: &str, id: &str) {
    match act {
        "close" => ui.set_reminder_list_open(false),
        "delete" => {
            {
                let mut st = state.borrow_mut();
                st.reminders.retain(|entry| entry.id != id);
                reminders::save(&st.reminders);
            }
            paint_reminders(ui, state);
        }
        "open" => {
            let entry = {
                let mut st = state.borrow_mut();
                let found = st.reminders.iter().find(|entry| entry.id == id).cloned();
                if found.is_some() {
                    // Opening handles it: jump and drop the entry.
                    st.reminders.retain(|entry| entry.id != id);
                    reminders::save(&st.reminders);
                }
                found
            };
            paint_reminders(ui, state);
            if let Some(entry) = entry {
                ui.set_reminder_list_open(false);
                ui.set_screen("main".into());
                jump_to_message_id(ui, state, &entry.room_id, &entry.message_id);
            }
        }
        "snooze" => {
            state.borrow_mut().reminder_context = id.to_string();
            ui.set_reminder_list_open(false);
            view::open_popover(ui, state, "reminder", 300.0, 120.0, false);
        }
        _ => {}
    }
}

fn reminder_preset(ui: &App, state: &Shared, preset: &str) {
    if preset == "custom" {
        state.borrow_mut().reminder_cal = (0, 0);
        ui.set_reminder_when(schedule::format_local(now_secs() + 3600).into());
        paint_reminder_picker(ui, state);
        ui.set_reminder_picker_open(true);
        ui.set_reminder_scroll_gen(ui.get_reminder_scroll_gen().wrapping_add(1));
        return;
    }
    if let Some(due) = reminders::preset_due(preset, now_secs()) {
        apply_reminder_due(ui, state, due);
    }
}

fn paint_reminder_picker(ui: &App, state: &Shared) {
    let due = schedule::parse_local(ui.get_reminder_when().as_str())
        .unwrap_or_else(|| now_secs() + 3600);
    let shown = state.borrow().reminder_cal;
    let (title, days, hours, minutes) = picker_models(due, shown);
    ui.set_reminder_cal_title(title.into());
    ui.set_reminder_cal_days(model(days));
    ui.set_reminder_hours(model(hours));
    ui.set_reminder_minutes(model(minutes));
    if let Some((_, _, _, hour, minute)) = schedule::parts(due) {
        ui.set_reminder_selected_hour(hour as i32);
        ui.set_reminder_selected_minute(minute as i32);
    }
}

/// Create (context `new`, message in `target`) or resnooze (context is
/// an entry id) at `due`, persist, and confirm with a notice.
fn apply_reminder_due(ui: &App, state: &Shared, due: i64) {
    let context = state.borrow().reminder_context.clone();
    if context == "new" {
        let snapshot = {
            let st = state.borrow();
            let id = st.target.clone();
            let message = st
                .messages
                .iter()
                .find(|m| m.id == id)
                .or_else(|| st.flex_messages.iter().find(|m| m.id == id))
                .cloned();
            message.map(|message| {
                let room_label = st
                    .rooms
                    .iter()
                    .find(|room| room.id == message.room_id)
                    .map(|room| {
                        if room.kind == "d" {
                            message.name.clone()
                        } else if room.name.is_empty() {
                            room.id.clone()
                        } else {
                            format!("#{}", room.name)
                        }
                    })
                    .unwrap_or_default();
                (message, room_label)
            })
        };
        let Some((message, room_label)) = snapshot else {
            return;
        };
        let now = now_secs();
        let entry = reminders::Entry {
            id: format!("{}-{}-{}", now, message.id, state.borrow().reminders.len()),
            room_id: message.room_id.clone(),
            room_label,
            message_id: message.id.clone(),
            author: if message.name.is_empty() {
                message.username.clone()
            } else {
                message.name.clone()
            },
            username: message.username.clone(),
            text: message.text.chars().take(140).collect(),
            due,
            status: "pending".into(),
            created: now,
        };
        {
            let mut st = state.borrow_mut();
            st.reminders.push(entry);
            reminders::sort_oldest_first(&mut st.reminders);
            reminders::save(&st.reminders);
        }
    } else if let Some(key) = context.strip_prefix("catchup:") {
        let key = key.to_string();
        let item = {
            let mut st = state.borrow_mut();
            let item = st.catchup_items.iter().find(|item| item.key == key).cloned();
            if item.is_some() {
                st.catchup_items.retain(|item| item.key != key);
                st.catchup_processed += 1;
            }
            item
        };
        let Some(item) = item else {
            return;
        };
        if !item.reminder_id.is_empty() {
            // Snoozing an overdue reminder resnoozes that entry.
            let mut st = state.borrow_mut();
            if let Some(entry) = st
                .reminders
                .iter_mut()
                .find(|entry| entry.id == item.reminder_id)
            {
                entry.due = due;
                entry.status = "pending".into();
            }
            reminders::sort_oldest_first(&mut st.reminders);
            reminders::save(&st.reminders);
        } else {
            let now = now_secs();
            let entry = reminders::Entry {
                id: format!("{}-{}-{}", now, item.message_id, state.borrow().reminders.len()),
                room_id: item.room_id.clone(),
                room_label: item.room_label.clone(),
                message_id: item.message_id.clone(),
                author: item.author.clone(),
                username: item.username.clone(),
                text: item.text.clone(),
                due,
                status: "pending".into(),
                created: now,
            };
            let mut st = state.borrow_mut();
            st.reminders.push(entry);
            reminders::sort_oldest_first(&mut st.reminders);
            reminders::save(&st.reminders);
        }
        paint_catchup(ui, state);
    } else if !context.is_empty() {
        let mut st = state.borrow_mut();
        if let Some(entry) = st.reminders.iter_mut().find(|entry| entry.id == context) {
            entry.due = due;
            entry.status = "pending".into();
        }
        reminders::sort_oldest_first(&mut st.reminders);
        reminders::save(&st.reminders);
    } else {
        return;
    }
    state.borrow_mut().reminder_context.clear();
    paint_reminders(ui, state);
    notice(
        ui,
        format!("{} に思い出します", reminders::due_label(due, now_secs())),
    );
}

fn tick_reminders(ui: &App, state: &Shared) {
    let due = {
        let mut st = state.borrow_mut();
        let due = reminders::take_due(&mut st.reminders, now_secs());
        if !due.is_empty() {
            reminders::save(&st.reminders);
        }
        due
    };
    if due.is_empty() {
        return;
    }
    paint_reminders(ui, state);
    for entry in &due {
        present::show_reminder_entry(
            ui,
            state,
            entry,
            &format!("{}：{}", entry.author, entry.text),
        );
    }
}

fn catchup_room_snaps(state: &Shared) -> Vec<catchup::RoomSnap> {
    let st = state.borrow();
    st.rooms
        .iter()
        .map(|room| catchup::RoomSnap {
            id: room.id.clone(),
            label: if room.kind == "d" {
                room.name.clone()
            } else if room.name.is_empty() {
                room.id.clone()
            } else {
                format!("#{}", room.name)
            },
            kind: room.kind.clone(),
            unread: room.unread,
            user_mentions: room
                .sub
                .get("userMentions")
                .and_then(|v| v.as_i64())
                .unwrap_or(0) as i32,
            group_mentions: room
                .sub
                .get("groupMentions")
                .and_then(|v| v.as_i64())
                .unwrap_or(0) as i32,
            favorite: room.favorite,
            muted: catchup::muted(&room.sub),
            ls: zocket_protocol::ts_string(room.sub.get("ls")),
            attempts: 0,
        })
        .collect()
}

pub fn paint_catchup_badge(ui: &App, state: &Shared) {
    let snaps = catchup_room_snaps(state);
    let due = reminders::due_count(&state.borrow().reminders);
    ui.set_catchup_count(catchup::badge_count(&snaps, due));
}

pub fn open_catchup_pub(ui: &App, state: &Shared) {
    if ui.get_screen().as_str() != "catchup" {
        open_catchup(ui, state);
    }
}

pub fn now_secs_pub() -> i64 {
    now_secs()
}

fn open_catchup(ui: &App, state: &Shared) {
    if ui.get_screen().as_str() == "catchup" {
        ui.set_screen("main".into());
        return;
    }
    if !state.borrow().flex.is_empty() {
        close_flex_tab(ui, state);
    }
    ui.set_popover_open(false);
    let queue: Vec<catchup::RoomSnap> = catchup_room_snaps(state)
        .into_iter()
        .filter(|room| !room.muted && (room.unread > 0 || room.user_mentions > 0))
        .collect();
    let now = now_secs();
    let reminder_items: Vec<catchup::Item> = {
        let st = state.borrow();
        st.reminders
            .iter()
            .filter(|entry| entry.status == "due")
            .map(|entry| {
                let mut item = catchup::reminder_item(entry, now);
                if entry.username.is_empty() {
                    // Entries saved before v0.1.17 stored only the display
                    // name, which is not an avatar key. Resolve it against
                    // me, DM rooms and loaded messages.
                    if item.author == st.my_real_name() || item.author == st.my_username() {
                        item.username = st.my_username();
                    } else if let Some(message) = st
                        .messages
                        .iter()
                        .chain(st.flex_messages.iter())
                        .find(|m| m.name == item.author)
                    {
                        item.username = message.username.clone();
                    } else if let Some(room) = st.rooms.iter().find(|room| {
                        room.kind == "d"
                            && room
                                .sub
                                .get("fname")
                                .and_then(|v| v.as_str())
                                == Some(item.author.as_str())
                    }) {
                        if let Some(name) = room.sub.get("name").and_then(|v| v.as_str()) {
                            item.username = name.to_string();
                        }
                    }
                }
                item
            })
            .collect()
    };
    {
        let mut st = state.borrow_mut();
        st.catchup_gen = st.catchup_gen.wrapping_add(1);
        st.catchup_items = reminder_items;
        st.catchup_filter = "all".into();
        st.catchup_selected = 0;
        st.catchup_processed = 0;
        st.catchup_rooms_done = 0;
        st.catchup_failed = 0;
        st.catchup_rooms_total = queue.len();
        st.catchup_loading = !queue.is_empty();
        st.catchup_queue = queue;
    }
    ui.set_screen("catchup".into());
    paint_catchup(ui, state);
    view::fetch_avatars(state);
    ui.set_catchup_focus_gen(ui.get_catchup_focus_gen().wrapping_add(1));
    catchup_fetch_batch(ui, state);
}

/// Rate-limit-aware unread fetch: batches of four rooms, a short pace
/// between batches, and one retry after a longer wait when the server
/// answers too-many-requests (the global-search queue's discipline).
/// `loadHistory` only: opening catch-up never marks anything read.
fn catchup_fetch_batch(ui: &App, state: &Shared) {
    // Never paint while holding the borrow: paint_catchup borrows the
    // state again, so painting under borrow_mut panics with
    // BorrowMutError. That was the internal-error toast shown when
    // catch-up opened with no unread rooms (empty queue).
    let next = {
        let mut st = state.borrow_mut();
        if st.catchup_queue.is_empty() {
            st.catchup_loading = false;
            None
        } else {
            let take = st.catchup_queue.len().min(4);
            let batch: Vec<catchup::RoomSnap> = st.catchup_queue.drain(..take).collect();
            Some((st.catchup_gen, batch, st.my_username()))
        }
    };
    let Some((gen, batch, me)) = next else {
        paint_catchup(ui, state);
        return;
    };
    let Some(session) = session(state) else {
        state.borrow_mut().catchup_loading = false;
        paint_catchup(ui, state);
        notice(ui, "未読を取得できませんでした（サーバーに接続していません）");
        return;
    };
    background(
        move || {
            let results = jobs::parallel_map(batch, 4, |room| {
                let want = (room.unread as i64).clamp(1, 50);
                let ls = if room.ls.is_empty() {
                    None
                } else {
                    Some(json!(room.ls))
                };
                match session.load_history(&room.id, None, want, ls.as_ref()) {
                    Ok(page) => {
                        let items: Vec<catchup::Item> = page
                            .messages
                            .iter()
                            .filter(|message| room.ls.is_empty() || message.ts > room.ls)
                            .filter_map(|message| catchup::classify(&room, message, &me))
                            .collect();
                        (room, items, None)
                    }
                    Err(err) => (room, Vec::new(), Some(err.to_string())),
                }
            });
            (gen, results)
        },
        catchup_batch_done,
    );
}

fn catchup_batch_done(
    ui: &App,
    state: &Shared,
    loaded: (u64, Vec<(catchup::RoomSnap, Vec<catchup::Item>, Option<String>)>),
) {
    let (gen, results) = loaded;
    if state.borrow().catchup_gen != gen {
        return;
    }
    let mut rate_limited = false;
    {
        let mut st = state.borrow_mut();
        for (room, items, error) in results {
            match error {
                None => {
                    st.catchup_rooms_done += 1;
                    for item in items {
                        if !st.catchup_items.iter().any(|known| known.key == item.key) {
                            st.catchup_items.push(item);
                        }
                    }
                }
                Some(error) if catchup::is_rate_limited(&error) && room.attempts == 0 => {
                    rate_limited = true;
                    let mut retry = room;
                    retry.attempts += 1;
                    st.catchup_queue.push(retry);
                }
                Some(error) => {
                    // A failed room must not silently read as "no
                    // unread": count it and report after the load.
                    eprintln!(
                        "zocket: catchup fetch failed for {} ({}): {error}",
                        room.label, room.id
                    );
                    st.catchup_rooms_done += 1;
                    st.catchup_failed += 1;
                }
            }
        }
        catchup::sort_items(&mut st.catchup_items);
    }
    paint_catchup(ui, state);
    view::fetch_avatars(state);
    if state.borrow().catchup_queue.is_empty() {
        state.borrow_mut().catchup_loading = false;
        paint_catchup(ui, state);
    view::fetch_avatars(state);
        if let Some(text) = catchup::failure_notice(state.borrow().catchup_failed) {
            notice(ui, text);
        }
        return;
    }
    let weak = ui.as_weak();
    let shared = state.clone();
    slint::Timer::single_shot(
        std::time::Duration::from_millis(if rate_limited { 5000 } else { 250 }),
        move || {
            if let Some(ui) = weak.upgrade() {
                if shared.borrow().catchup_gen == gen {
                    catchup_fetch_batch(&ui, &shared);
                }
            }
        },
    );
}

fn paint_catchup(ui: &App, state: &Shared) {
    let st = state.borrow();
    let visible = catchup::filtered(&st.catchup_items, &st.catchup_filter);
    let selected = st.catchup_selected.min(visible.len().saturating_sub(1));
    let rows: Vec<CatchupRow> = visible
        .iter()
        .enumerate()
        .map(|(index, item)| CatchupRow {
            key: item.key.clone().into(),
            author: item.author.clone().into(),
            avatar: avatar::data(
                &item.username,
                st.avatars.get(&item.username).and_then(|i| i.as_ref()),
            ),
            room: item.room_label.clone().into(),
            tag: item.tag.clone().into(),
            category: item.category.clone().into(),
            text: card_snippet(&item.text, 96).into(),
            time: item.time_label.clone().into(),
            unread: item.unread,
            selected: index == selected,
        })
        .collect();
    let chips: Vec<AttachChip> = catchup::chip_counts(&st.catchup_items)
        .into_iter()
        .map(|(id, label, count)| AttachChip {
            id: id.into(),
            label: format!("{label} {count}").into(),
            selected: st.catchup_filter == id,
        })
        .collect();
    let total = st.catchup_processed + st.catchup_items.len();
    let progress = if total == 0 {
        0.0
    } else {
        st.catchup_processed as f32 / total as f32
    };
    let header = format!(
        "{}件 ・ {}/{} 処理済み{}",
        st.catchup_items.len(),
        st.catchup_processed,
        total,
        if st.catchup_loading {
            format!(
                " ・ 読み込み中 {}/{} 部屋",
                st.catchup_rooms_done, st.catchup_rooms_total
            )
        } else {
            String::new()
        }
    );
    let empty = if st.catchup_loading {
        "未読を読み込んでいます…"
    } else if total > 0 && st.catchup_items.is_empty() {
        "すべて処理しました"
    } else {
        "未読はありません"
    };
    drop(st);
    ui.set_catchup_rows(model(rows));
    ui.set_catchup_chips(model(chips));
    ui.set_catchup_header(header.into());
    ui.set_catchup_progress(progress);
    ui.set_catchup_empty(empty.into());
    ui.set_catchup_selected(selected as i32);
    paint_catchup_badge(ui, state);
}

fn catchup_selected_item(state: &Shared) -> Option<catchup::Item> {
    let st = state.borrow();
    let visible = catchup::filtered(&st.catchup_items, &st.catchup_filter);
    visible
        .get(st.catchup_selected.min(visible.len().saturating_sub(1)))
        .map(|item| (*item).clone())
}

fn catchup_remove_room(state: &Shared, room_id: &str) {
    let mut st = state.borrow_mut();
    let before = st.catchup_items.len();
    st.catchup_items.retain(|item| item.room_id != room_id);
    st.catchup_processed += before - st.catchup_items.len();
}

fn catchup_act(ui: &App, state: &Shared, act: &str, id: &str) {
    match act {
        "close" => {
            let mut st = state.borrow_mut();
            st.catchup_gen = st.catchup_gen.wrapping_add(1);
            drop(st);
            ui.set_screen("main".into());
        }
        "reminders" => open_reminders(ui, state),
        "up" | "down" => {
            let mut st = state.borrow_mut();
            let len = catchup::filtered(&st.catchup_items, &st.catchup_filter).len();
            if len > 0 {
                st.catchup_selected = if act == "down" {
                    (st.catchup_selected + 1).min(len - 1)
                } else {
                    st.catchup_selected.saturating_sub(1)
                };
            }
            drop(st);
            paint_catchup(ui, state);
        }
        "read-next" => {
            let Some(item) = catchup_selected_item(state) else {
                return;
            };
            if item.priority == 0 {
                // A reminder is handled by opening/snoozing/deleting;
                // read-next just drops the entry.
                reminder_act(ui, state, "delete", &item.reminder_id);
                let mut st = state.borrow_mut();
                st.catchup_items.retain(|known| known.key != item.key);
                st.catchup_processed += 1;
                drop(st);
                paint_catchup(ui, state);
                return;
            }
            if let Some(session) = session(state) {
                session.mark_read(&item.room_id);
            }
            {
                let mut st = state.borrow_mut();
                if let Some(room) = st.rooms.iter_mut().find(|room| room.id == item.room_id) {
                    mark_room_read(room);
                }
            }
            catchup_remove_room(state, &item.room_id);
            view::sidebar(ui, state);
            paint_catchup(ui, state);
        }
        "snooze" => {
            let Some(item) = catchup_selected_item(state) else {
                return;
            };
            state.borrow_mut().reminder_context = format!("catchup:{}", item.key);
            view::open_popover(ui, state, "reminder", 320.0, 140.0, false);
        }
        "open" => {
            let item = if id.is_empty() {
                catchup_selected_item(state)
            } else {
                state
                    .borrow()
                    .catchup_items
                    .iter()
                    .find(|item| item.key == id)
                    .cloned()
            };
            let Some(item) = item else {
                return;
            };
            if item.priority == 0 {
                reminder_act(ui, state, "delete", &item.reminder_id);
            }
            catchup_remove_room(state, &item.room_id);
            ui.set_screen("main".into());
            jump_to_message_id(ui, state, &item.room_id, &item.message_id);
        }
        "reply" => {
            // Inline reply: compose and send without leaving catch-up.
            let item = if id.is_empty() {
                catchup_selected_item(state)
            } else {
                state
                    .borrow()
                    .catchup_items
                    .iter()
                    .find(|item| item.key == id)
                    .cloned()
            };
            let Some(item) = item else {
                return;
            };
            state.borrow_mut().catchup_reply_key = item.key.clone();
            ui.set_catchup_reply_label(
                format!("{} ・ {} へ返信", item.author, item.room_label).into(),
            );
            ui.set_catchup_reply_text("".into());
            ui.set_catchup_reply_field_h(20.0);
            ui.set_catchup_reply_open(true);
            ui.set_catchup_reply_focus_gen(ui.get_catchup_reply_focus_gen().wrapping_add(1));
        }
        "reply-send" => catchup_reply_send(ui, state),
        "reply-cancel" => {
            state.borrow_mut().catchup_reply_key.clear();
            ui.set_catchup_reply_open(false);
            ui.set_catchup_focus_gen(ui.get_catchup_focus_gen().wrapping_add(1));
        }
        _ => {}
    }
}

fn catchup_reply_send(ui: &App, state: &Shared) {
    let text = ui.get_catchup_reply_text().to_string();
    if text.trim().is_empty() {
        return;
    }
    let key = state.borrow().catchup_reply_key.clone();
    let Some(item) = state
        .borrow()
        .catchup_items
        .iter()
        .find(|item| item.key == key)
        .cloned()
    else {
        ui.set_catchup_reply_open(false);
        return;
    };
    let Some(session) = session(state) else {
        notice(ui, not_signed_in(&state.borrow().lang));
        return;
    };
    let body = {
        let st = state.borrow();
        let kind = st
            .rooms
            .iter()
            .find(|room| room.id == item.room_id)
            .map(|room| room.kind.clone())
            .unwrap_or_else(|| "c".into());
        let draft = zocket_protocol::ReplyDraft {
            message_id: item.message_id.clone(),
            room_id: item.room_id.clone(),
            source_room_id: item.room_id.clone(),
            room_kind: kind,
            author: item.username.clone(),
            text: item.text.clone(),
            mention: true,
        };
        let link = reply_permalink(&st, &draft);
        let me = st.my_username();
        zocket_protocol::reply_message(text.trim(), Some(&draft), &link, &me)
    };
    let room_id = item.room_id.clone();
    background(
        move || {
            let result = session.send(&room_id, &body).map_err(|err| err.to_string());
            (key, result)
        },
        |ui, state, (key, result)| match result {
            Ok(_) => {
                let item = {
                    let mut st = state.borrow_mut();
                    let item = st.catchup_items.iter().find(|item| item.key == key).cloned();
                    st.catchup_items.retain(|item| item.key != key);
                    st.catchup_processed += 1;
                    st.catchup_reply_key.clear();
                    item
                };
                if let Some(item) = item {
                    if item.priority == 0 {
                        reminder_act(ui, state, "delete", &item.reminder_id);
                    }
                }
                ui.set_catchup_reply_open(false);
                ui.set_catchup_reply_text("".into());
                paint_catchup(ui, state);
                ui.set_catchup_focus_gen(ui.get_catchup_focus_gen().wrapping_add(1));
                notice(ui, "返信を送信しました");
            }
            Err(err) => notice(ui, err),
        },
    );
}

fn tick_schedule(ui: &App, state: &Shared) {
    let now = now_secs();
    let due: Vec<String> = state
        .borrow()
        .scheduled
        .iter()
        .filter(|entry| entry.status == "pending" && entry.due <= now)
        .map(|entry| entry.id.clone())
        .collect();
    for id in due {
        send_scheduled(ui, state, &id);
    }
}

/// A new search starts at the top: bump the generation the results
/// list watches, so it scrolls to the newest result instead of
/// staying at the previous search's position (or the bottom).
fn bump_search_scroll(ui: &App, state: &Shared) {
    let gen = {
        let mut st = state.borrow_mut();
        st.search_scroll_gen = st.search_scroll_gen.wrapping_add(1);
        st.search_scroll_gen
    };
    ui.set_flex_search_scroll_gen(gen);
}

/// Snapshot the open global search so jumping to a result (or closing
/// the panel) does not lose the query, results, or scroll position.
fn save_global_search(state: &Shared) {
    let mut st = state.borrow_mut();
    if st.flex != "rocket-search" || !st.search_global_mode {
        return;
    }
    if st.flex_query.trim().is_empty()
        && st.search_submitted.trim().is_empty()
        && st.flex_messages.is_empty()
    {
        return;
    }
    st.saved_global_search = Some(SavedGlobalSearch {
        query: st.flex_query.clone(),
        submitted: st.search_submitted.clone(),
        messages: st.flex_messages.clone(),
        cursors: st.search_cursors.clone(),
        selected: st.search_selected.clone(),
        scroll_y: st.search_scroll_y,
        has_older: st.search_has_older,
        scanned: st.search_scanned,
        rooms_total: st.search_rooms_total,
        error: st.search_error.clone(),
        loaded: st.flex_loaded,
        has_more: st.flex_has_more,
    });
}

fn open_global_search(ui: &App, state: &Shared) {
    // Panel manager: the flex panel only renders on the main screen, so
    // opening global search over a full page (directory) must switch to
    // main and remember where to return when the panel closes.
    let screen = ui.get_screen().to_string();
    if screen != "main" {
        state.borrow_mut().panel_return = screen;
        ui.set_screen("main".into());
    }
    // Already open: 全検索 toggles it closed. close_flex_tab saves
    // query/results/scroll, so reopening restores them.
    if state.borrow().flex == "rocket-search" && state.borrow().search_global_mode {
        close_flex_tab(ui, state);
        return;
    }
    // Restore the previous global search (jumped away / closed) instead
    // of starting blank. Only the clear button discards it.
    let saved = state.borrow().saved_global_search.clone();
    if let Some(saved) = saved {
        {
            let mut st = state.borrow_mut();
            st.flex = "rocket-search".into();
            st.flex_user.clear();
            st.flex_profile = None;
            st.menu_user_id.clear();
            st.flex_query = saved.query;
            st.search_submitted = saved.submitted;
            st.flex_messages = saved.messages;
            st.search_cursors = saved.cursors;
            st.search_selected = saved.selected;
            st.search_scroll_y = saved.scroll_y;
            st.search_has_older = saved.has_older;
            st.search_scanned = saved.scanned;
            st.search_rooms_total = saved.rooms_total;
            st.search_error = saved.error;
            st.flex_loaded = saved.loaded;
            st.flex_has_more = saved.has_more;
            st.flex_loading = false;
            st.search_all = Some(true);
            st.search_global_mode = true;
            st.search_progress = (0, 0);
            st.search_older_pending = false;
            if let Some(cancel) = st.search_cancel.take() {
                cancel.store(true, Ordering::Relaxed);
            }
            st.search_cancel = Some(Arc::new(AtomicBool::new(false)));
            st.flex_gen = st.flex_gen.wrapping_add(1);
        }
        ui.set_flex_global_search(true);
        ui.set_flex_search_all(true);
        ui.set_flex_search_restore_y(state.borrow().search_scroll_y);
        view::flex(ui, state);
        // Bump after the panel exists so its changed handler restores
        // the scroll position (pending until results are laid out).
        let gen = {
            let mut st = state.borrow_mut();
            st.search_restore_gen = st.search_restore_gen.wrapping_add(1);
            st.search_restore_gen
        };
        ui.set_flex_search_restore_gen(gen);
        // The panel is recreated on reopen; the immediate restore can
        // land before results are laid out and get clamped to the top,
        // and that clamped position is reported back through the
        // scrolled callback. Guard the saved position until layout
        // settles and re-apply it then; comparing `search_scroll_y`
        // here instead would see the clamped report and stand down.
        focus_search_soon(ui, state);
        let saved_y = state.borrow().search_scroll_y;
        if saved_y < 0.0 {
            let token = {
                let mut st = state.borrow_mut();
                st.search_restore_token = st.search_restore_token.wrapping_add(1);
                st.search_restore_until =
                    Some(std::time::Instant::now() + std::time::Duration::from_millis(750));
                st.search_restore_token
            };
            for delay in [250u64, 700] {
                let weak = ui.as_weak();
                let shared = state.clone();
                slint::Timer::single_shot(std::time::Duration::from_millis(delay), move || {
                    let Some(ui) = weak.upgrade() else { return };
                    let applies = {
                        let st = shared.borrow();
                        st.flex == "rocket-search"
                            && st.search_global_mode
                            && st.search_restore_token == token
                    };
                    if !applies {
                        return;
                    }
                    ui.set_flex_search_restore_y(saved_y);
                    let gen = {
                        let mut st = shared.borrow_mut();
                        st.search_scroll_y = saved_y;
                        st.search_restore_gen = st.search_restore_gen.wrapping_add(1);
                        st.search_restore_gen
                    };
                    ui.set_flex_search_restore_gen(gen);
                });
            }
        }
        return;
    }
    if state.borrow().flex != "rocket-search" {
        open_flex(ui, state, "rocket-search".into());
    }
    {
        let mut st = state.borrow_mut();
        st.search_all = Some(true);
        st.search_global_mode = true;
        // Nothing runs until the search button / Enter.
        st.search_submitted.clear();
        st.flex_messages.clear();
        st.flex_loaded = false;
        st.flex_has_more = false;
        st.search_progress = (0, 0);
        st.search_cursors.clear();
        st.search_selected.clear();
        st.search_scroll_y = 0.0;
        st.search_older_pending = false;
        st.search_scanned = 0;
        st.search_has_older = false;
        st.search_rooms_total = 0;
        st.search_error.clear();
        if let Some(cancel) = st.search_cancel.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        st.search_cancel = Some(Arc::new(AtomicBool::new(false)));
    }
    ui.set_flex_global_search(true);
    ui.set_flex_search_all(true);
    bump_search_scroll(ui, state);
    view::flex(ui, state);
    focus_search_soon(ui, state);
}


/// Focus the search field shortly after the panel opens: the opening
/// click otherwise hands focus back to the composer.
fn focus_search_soon(ui: &App, state: &Shared) {
    state.borrow_mut().search_focus_until =
        Some(std::time::Instant::now() + std::time::Duration::from_millis(3000));
    for delay in [60u64, 300, 700, 1500] {
        let weak = ui.as_weak();
        slint::Timer::single_shot(std::time::Duration::from_millis(delay), move || {
            if let Some(ui) = weak.upgrade() {
                ui.set_flex_search_focus_gen(ui.get_flex_search_focus_gen() + 1);
            }
        });
    }
}

pub fn open_flex(ui: &App, state: &Shared, id: String) {
    if id != "rocket-search" {
        save_global_search(state);
    }
    if id == "user-info" {
        show_user_info(ui, state, dm_peer(state));
        return;
    }
    {
        let mut st = state.borrow_mut();
        if st.flex == id {
            if id == "video" {
                st.jitsi_gen = st.jitsi_gen.wrapping_add(1);
                st.jitsi_started = false;
            }
            st.flex.clear();
            st.flex_user.clear();
            st.flex_profile = None;
            st.begin_flex_list("");
        } else {
            st.flex = id.clone();
            st.flex_user.clear();
            st.flex_profile = None;
            st.menu_user_id.clear();
            st.flex_query.clear();
            st.flex_show_all = false;
            if id == "video" {
                st.jitsi_started = false;
            }
            if id == "livestream" {
                st.live.editing = false;
                st.live.reseed = true;
            }
            if id == "rocket-search" {
                st.search_all = None;
                st.search_global = false;
                st.search_global_mode = false;
                st.search_submitted.clear();
                st.search_progress = (0, 0);
                if let Some(cancel) = st.search_cancel.take() {
                    cancel.store(true, Ordering::Relaxed);
                }
                st.search_limit = 0;
                st.search_page_size = 10;
            }
            st.flex_loaded = false;
            st.flex_messages.clear();
            st.flex_members.clear();
            st.flex_member_total = 0;
            st.flex_files.clear();
            st.begin_flex_list(&id);
            if id == "members-list" {
                st.member_limit = zocket_protocol::MEMBER_PAGE;
                st.flex_loading = true;
            }
        }
        if st.flex != "channel-settings" {
            st.room_edit = None;
        }
        if st.flex == "addUsers" {
            st.invite = view::InviteView::default();
        }
    }
    if state.borrow().flex != "channel-settings" {
        view::close_room_form(ui);
    }
    if state.borrow().flex == "addUsers" {
        ui.global::<InviteForm>().set_query("".into());
    }
    let flex_now = state.borrow().flex.clone();
    if flex_now == "clean-history" {
        let gen = state.borrow().prune.gen.wrapping_add(1);
        state.borrow_mut().prune = view::PruneView {
            gen,
            ..view::PruneView::default()
        };
        view::begin_prune(ui);
    }
    if flex_now == "mail-messages" {
        let gen = state.borrow().mail.gen.wrapping_add(1);
        state.borrow_mut().mail = view::MailView {
            gen,
            ..view::MailView::default()
        };
        view::begin_mail(ui, state);
    } else if !flex_now.is_empty() {
        let gen = state.borrow().mail.gen.wrapping_add(1);
        state.borrow_mut().mail = view::MailView {
            gen,
            ..view::MailView::default()
        };
    }
    if state.borrow().flex.is_empty() {
        ui.set_flex_open(false);
        return;
    }
    view::flex(ui, state);
    reload_flex(ui, state);
    if matches!(
        state.borrow().flex.as_str(),
        "rocket-search" | "members-list" | "uploaded-files-list"
    ) {
        focus_search_soon(ui, state);
    }
    if state.borrow().flex == "video" {
        meet::ask(ui, state);
    }
}

fn reload_flex(ui: &App, state: &Shared) {
    if ui.get_screen().as_str() == "attachments" {
        attachments::paint(ui, state);
        return;
    }
    if state.borrow().flex == "visitor-info" {
        livechat_ui::load_visitor(ui, state);
        return;
    }
    if state.borrow().flex == "visitor-history" {
        livechat_ui::load_history(ui, state);
        return;
    }
    if state.borrow().flex == "external-search" {
        livechat_ui::load_knowledge(ui, state);
        return;
    }
    let Some(session) = session(state) else {
        state.borrow_mut().flex_loading = false;
        return;
    };
    let Some(room) = state
        .borrow()
        .room()
        .cloned()
        .or_else(|| state.borrow().rooms.first().cloned())
    else {
        state.borrow_mut().flex_loading = false;
        return;
    };
    let st = state.borrow();
    let flex = st.flex.clone();
    let query = if st.search_global_mode {
        st.search_submitted.clone()
    } else {
        st.flex_query.clone()
    };
    let known_rooms: Vec<String> = st.rooms.iter().map(|room| room.id.clone()).collect();
    let search_cancel = st.search_cancel.clone();
    let show_all = st.flex_show_all;
    let user = st.flex_user.clone();
    let user_language = view::account_language(&st);
    let search_all = st.search_all;
    let search_older = st.search_older_pending;
    let search_cursors = st.search_cursors.clone();
    let limit = if flex == "rocket-search" {
        st.search_limit
    } else {
        st.flex_limit
    };
    let gen = st.flex_gen;
    let paging = zocket_protocol::flex_list_pages(&flex);
    let searching = flex == "rocket-search" && !query.trim().is_empty();
    let members = flex == "members-list";
    drop(st);
    if searching {
        state.borrow_mut().search_older_pending = false;
    }
    if paging || searching || members {
        state.borrow_mut().flex_loading = true;
    }
    if members {
        view::flex(ui, state);
    }
    if searching {
        state.borrow_mut().search_error.clear();
        view::paint_flex_messages(ui, state);
    }
    background(
        move || {
            if searching && !search_older {
                let gen2=gen;
                view::PARTIAL.with(|c| *c.borrow_mut()=Some(std::sync::Arc::new(move |partial| {
                    post_ui(move |ui,state| { if state.borrow().flex_gen==gen2 && state.borrow().flex=="rocket-search" { state.borrow_mut().flex_messages=partial; view::paint_flex_messages(ui,state); } });
                })));
                let gen3=gen;
                view::PROGRESS.with(|c| *c.borrow_mut()=Some(std::sync::Arc::new(move |done,total| {
                    // Progress numbers only: a full flex repaint per
                    // room chunk replaced the results model and made
                    // the scroll position jump while searching.
                    post_ui(move |ui,state| { if state.borrow().flex_gen==gen3 && state.borrow().flex=="rocket-search" { state.borrow_mut().search_progress=(done,total); ui.set_flex_search_progress_done(done as i32); ui.set_flex_search_progress_total(total as i32); } });
                })));
            }
            let (flex, user, payload) = view::load_flex(
                &session,
                &room,
                &known_rooms,
                search_cancel.as_deref(),
                &view::FlexRequest {
                    id: &flex,
                    query: &query,
                    show_all,
                    username: &user,
                    user_language: &user_language,
                    search_all,
                    limit,
                    search_older,
                    search_cursors: &search_cursors,
                },
            );
            (flex, user, payload, limit, gen)
        },
        |ui, state, (flex, user, payload, limit, gen)| {
            let current = state.borrow();
            let same = current.flex == flex
                && current.flex_gen == gen
                && (flex != "user-info" || current.flex_user == user);
            drop(current);
            if !same {
                return;
            }
            {
                let mut st = state.borrow_mut();
                st.flex_loaded = true;
                st.flex_loading = false;
                if let view::FlexPayload::Messages(messages) = &payload {
                    if zocket_protocol::flex_list_pages(&flex)
                        || zocket_protocol::snippet_shows_more(&flex)
                    {
                        st.flex_has_more = !st.search_global_mode
                            && zocket_protocol::publication_has_more(messages.len(), limit);
                    }
                }
            }
            view::apply_flex(ui, state, &flex, payload);
        },
    );
}

/// Confirmed room-info actions. `ChannelActions.js` calls `hideRoom`,
/// `leaveRoom` and `eraseRoom`, then leaves the room.
fn room_action(_ui: &App, state: &Shared, action: &str) {
    let Some(session) = session(state) else {
        return;
    };
    let Some(room_id) = state.borrow().room().map(|room| room.id.clone()) else {
        return;
    };
    let action = action.to_string();
    let rid = room_id.clone();
    background(
        move || {
            let result = match action.as_str() {
                "hide" => session.hide_room(&rid),
                "leave" => session.leave_room(&rid),
                "delete" => session.call("eraseRoom", json!([rid])).map(|_| ()),
                _ => return Err("unknown room action".into()),
            };
            result.map_err(|err| err.to_string())
        },
        on_room_action,
    );
}

/// Sidebar row menu (`popover.js` ids hide, read, unread, favorite, leave).
fn run_room_menu(ui: &App, state: &Shared, room_id: &str, action: &str) {
    match action {
        "read" => {
            if let Some(session) = session(state) {
                session.mark_read(room_id);
            }
            apply_menu_state(state, "read", room_id);
            refresh_after_menu(ui, state, "read", room_id);
        }
        "unread" => {
            let room_id = room_id.to_string();
            let Some(session) = session(state) else {
                apply_menu_state(state, "unread", &room_id);
                refresh_after_menu(ui, state, "unread", &room_id);
                return;
            };
            background(
                move || {
                    session
                        .mark_unread(&room_id)
                        .map(|_| room_id)
                        .map_err(|err| err.to_string())
                },
                on_menu_unread,
            );
        }
        "favorite" => {
            let next = state
                .borrow()
                .rooms
                .iter()
                .find(|room| room.id == room_id)
                .map(|room| !room.favorite);
            let Some(next) = next else { return };
            if let Some(session) = session(state) {
                session.toggle_favorite(room_id, next);
            }
            if let Some(room) = state
                .borrow_mut()
                .rooms
                .iter_mut()
                .find(|room| room.id == room_id)
            {
                mark_room_favorite(room, next);
            }
            refresh_after_menu(ui, state, "favorite", room_id);
        }
        "hide" => confirm_room_menu(ui, state, "hide", room_id),
        "leave" => confirm_room_menu(ui, state, "leave", room_id),
        _ => {}
    }
}

fn confirm_room_menu(ui: &App, state: &Shared, action: &str, room_id: &str) {
    if action == "hide" && hide_room_skipped(state) {
        start_hide(ui, state, room_id);
        return;
    }
    let (name, kind, lang) = {
        let st = state.borrow();
        let room = st.rooms.iter().find(|room| room.id == room_id);
        let name = room
            .map(|room| view::room_label(&st, room))
            .unwrap_or_default();
        let kind = room
            .map(|room| {
                room.room
                    .get("t")
                    .and_then(|value| value.as_str())
                    .filter(|kind| !kind.is_empty())
                    .unwrap_or(room.kind.as_str())
                    .to_string()
            })
            .unwrap_or_else(|| "c".into());
        (name, kind, st.lang.clone())
    };
    let leave = action == "leave";
    let body = i18n::tf(&lang, room_warning_key(&kind, leave), &[("room", &name)]);
    show_modal(
        ui,
        state,
        &format!("side-{action}"),
        &i18n::t(&lang, "Are_you_sure"),
        &body,
        &i18n::t(&lang, if leave { "Yes_leave_it" } else { "Yes_hide_it" }),
        &i18n::t(&lang, "Cancel"),
        true,
        false,
        "",
    );
    if action == "hide" {
        ui.set_modal_dont_ask(true);
    }
    state.borrow_mut().confirm = Some((format!("side-{action}"), room_id.to_string()));
}

/// `modal.js` skips the hide warning when `dontAskAgainList` already has `hideRoom`.
fn hide_room_skipped(state: &Shared) -> bool {
    let st = state.borrow();
    prefs::dont_ask_skipped(
        &prefs::dont_ask_list(st.pref("dontAskAgainList")),
        "hideRoom",
    )
}

/// `js-dont-ask-remove`: drop the selected option. Save persists the list.
fn remove_dont_ask(ui: &App, state: &Shared) {
    let (selected, current) = {
        let st = state.borrow();
        (
            st.dont_ask_selected.clone(),
            prefs::dont_ask_list(st.pref("dontAskAgainList")),
        )
    };
    let next = prefs::remove_dont_ask(&current, &selected);
    if next == current {
        return;
    }
    {
        let mut st = state.borrow_mut();
        st.pref_edits
            .insert("dontAskAgainList".into(), prefs::dont_ask_value(&next));
        if !selected.is_empty() {
            st.dont_ask_selected.clear();
        }
    }
    view::preferences(ui, state);
}

/// Checkbox on the hide warning. `modal.js` calls `saveUserPreferences` with
/// the list only, which merges. REST `users.setPreferences` replaces `settings`.
fn remember_dont_ask(ui: &App, state: &Shared) {
    let lang = state.borrow().lang.clone();
    let label = i18n::t(&lang, "Hide_room");
    let value = {
        let st = state.borrow();
        let list = prefs::push_dont_ask(
            &prefs::dont_ask_list(st.pref("dontAskAgainList")),
            "hideRoom",
            &label,
        );
        prefs::dont_ask_value(&list)
    };
    {
        let mut st = state.borrow_mut();
        st.prefs.insert("dontAskAgainList".into(), value.clone());
        st.pref_edits.remove("dontAskAgainList");
    }
    view::preferences(ui, state);
    let Some(session) = session(state) else {
        return;
    };
    background(
        move || {
            session
                .call(
                    "saveUserPreferences",
                    json!([{ "dontAskAgainList": value }]),
                )
                .map(|_| ())
                .map_err(|err| err.to_string())
        },
        |ui, _state, result| {
            if let Err(err) = result {
                notice(ui, err);
            }
        },
    );
}

fn start_hide(ui: &App, state: &Shared, room_id: &str) {
    apply_menu_state(state, "hide", room_id);
    refresh_after_menu(ui, state, "hide", room_id);
    let Some(session) = session(state) else {
        return;
    };
    let room_id = room_id.to_string();
    background(
        move || session.hide_room(&room_id).map_err(|err| err.to_string()),
        on_menu_hide,
    );
}

fn on_menu_hide(ui: &App, _state: &Shared, result: Result<(), String>) {
    if let Err(err) = result {
        notice(ui, err);
    }
}

fn start_leave(ui: &App, state: &Shared, room_id: &str) {
    if open_room_sole_owner(state, room_id) {
        let lang = state.borrow().lang.clone();
        show_error_modal(ui, state, &i18n::t(&lang, "error-you-are-last-owner"));
        return;
    }
    let room_id = room_id.to_string();
    let Some(session) = session(state) else {
        apply_menu_state(state, "leave", &room_id);
        refresh_after_menu(ui, state, "leave", &room_id);
        return;
    };
    background(
        move || {
            session
                .leave_room(&room_id)
                .map(|_| room_id)
                .map_err(|err| err.to_string())
        },
        on_menu_leave,
    );
}

fn on_menu_leave(ui: &App, state: &Shared, result: Result<String, String>) {
    match result {
        Ok(room_id) => {
            apply_menu_state(state, "leave", &room_id);
            refresh_after_menu(ui, state, "leave", &room_id);
        }
        Err(err) => {
            let lang = state.borrow().lang.clone();
            let text = if is_last_owner_error(&err) {
                i18n::t(&lang, "error-you-are-last-owner")
            } else {
                err
            };
            show_error_modal(ui, state, &text);
        }
    }
}

fn on_menu_unread(ui: &App, state: &Shared, result: Result<String, String>) {
    match result {
        Ok(room_id) => {
            apply_menu_state(state, "unread", &room_id);
            refresh_after_menu(ui, state, "unread", &room_id);
        }
        Err(err) => notice(ui, err),
    }
}

fn open_room_sole_owner(state: &Shared, room_id: &str) -> bool {
    let st = state.borrow();
    if st.selected != room_id {
        return false;
    }
    let user_id = st
        .me
        .get("_id")
        .and_then(|value| value.as_str())
        .filter(|id| !id.is_empty())
        .map(str::to_string)
        .or_else(|| {
            st.session
                .as_ref()
                .map(|session| session.auth().user_id.clone())
        })
        .unwrap_or_default();
    if user_id.is_empty() {
        return false;
    }
    let rows: Vec<(&str, &[String])> = st
        .room_roles
        .iter()
        .map(|(id, roles)| (id.as_str(), roles.as_slice()))
        .collect();
    sole_room_owner(&user_id, rows)
}

fn apply_menu_state(state: &Shared, action: &str, room_id: &str) {
    let mut st = state.borrow_mut();
    match action {
        "hide" => {
            if let Some(room) = st.rooms.iter_mut().find(|room| room.id == room_id) {
                mark_room_hidden(room);
            }
        }
        "read" => {
            if let Some(room) = st.rooms.iter_mut().find(|room| room.id == room_id) {
                mark_room_read(room);
            }
        }
        "unread" => {
            if let Some(room) = st.rooms.iter_mut().find(|room| room.id == room_id) {
                mark_room_unread(room);
            }
        }
        "leave" => st.rooms.retain(|room| room.id != room_id),
        _ => {}
    }
}

fn refresh_after_menu(ui: &App, state: &Shared, action: &str, room_id: &str) {
    let was_open = state.borrow().selected == room_id;
    if action == "read" && was_open {
        state.borrow_mut().unread_bar.clear();
        ui.set_unread_bar("".into());
    }
    if returns_home(action, was_open) {
        go_home(ui, state);
    } else {
        view::sidebar(ui, state);
        if was_open {
            view::header(ui, state);
        }
    }
}

/// `.livechat-status` calls `livechat:changeLivechatStatus`. The client stub
/// writes `statusLivechat` immediately; a method error puts that value back
/// unless a later click already changed it.
fn toggle_livechat_status(ui: &App, state: &Shared) {
    let previous = zocket_protocol::livechat_status(&state.borrow().me);
    let next = zocket_protocol::next_agent_status(&previous);
    {
        let mut st = state.borrow_mut();
        zocket_protocol::apply_agent_status(&mut st.me, next);
    }
    view::sidebar(ui, state);
    livechat_ui::sync_queue(ui, state);
    let Some(session) = session(state) else {
        return;
    };
    let attempted = next.to_string();
    background(
        move || {
            let error = session
                .call(
                    zocket_protocol::LIVECHAT_CHANGE_STATUS,
                    zocket_protocol::change_status_params(),
                )
                .err()
                .map(|err| err.to_string());
            (previous, attempted, error)
        },
        on_livechat_status,
    );
}

fn on_livechat_status(ui: &App, state: &Shared, result: (String, String, Option<String>)) {
    let (previous, attempted, error) = result;
    let Some(text) = error else {
        return;
    };
    let current = zocket_protocol::livechat_status(&state.borrow().me);
    let restored = zocket_protocol::livechat_status_after_failure(&current, &attempted, &previous);
    if restored != current {
        let mut st = state.borrow_mut();
        zocket_protocol::apply_agent_status(&mut st.me, &restored);
    }
    view::sidebar(ui, state);
    livechat_ui::sync_queue(ui, state);
    show_error_modal(ui, state, &text);
}

fn go_home(ui: &App, state: &Shared) {
    remember_room(state, "");
    let current = state.borrow().selected.clone();
    if !current.is_empty() {
        leave_typing(state, &current);
        park_room(ui, state, &current);
    }
    {
        let mut st = state.borrow_mut();
        st.flex.clear();
        st.selected.clear();
        st.messages.clear();
        st.typing.clear();
        st.unread_bar.clear();
        st.livechat.queue = false;
        st.livechat.catalog.clear();
    }
    ui.set_flex_open(false);
    ui.set_room_open(false);
    ui.set_livechat_queue(false);
    ui.set_livechat_manager("".into());
    ui.set_unread_bar("".into());
    view::sidebar(ui, state);
    view::header(ui, state);
}

fn show_error_modal(ui: &App, state: &Shared, text: &str) {
    let lang = state.borrow().lang.clone();
    show_modal(
        ui,
        state,
        "notice",
        &i18n::t(&lang, "Warning"),
        text,
        &i18n::t(&lang, "Ok"),
        "",
        false,
        false,
        "",
    );
    ui.set_modal_icon("modal-error".into());
}

fn on_room_action(ui: &App, state: &Shared, result: Result<(), String>) {
    if let Err(err) = result {
        notice(ui, err);
        return;
    }
    let room_id = state.borrow().selected.clone();
    leave_typing(state, &room_id);
    park_room(ui, state, &room_id);
    state.borrow_mut().flex.clear();
    ui.set_flex_open(false);
    state.borrow_mut().selected.clear();
    state.borrow_mut().messages.clear();
    ui.set_room_open(false);
    remember_room(state, "");
    reload(ui, state);
}

fn close_room_forms(ui: &App, state: &Shared) {
    state.borrow_mut().room_edit = None;
    view::close_room_form(ui);
}

fn room_name_edited(ui: &App, state: &Shared, text: String) {
    let (allow, rule) = channel_rule(state);
    let lang = state.borrow().lang.clone();
    let form = ui.global::<RoomForm>();
    let baseline = form.get_name_was().to_string();
    if allow || text == baseline {
        form.set_name_hint("".into());
        form.set_name_error("".into());
        return;
    }
    let parsed = zocket_protocol::channel_name(&text, false, &rule);
    if parsed.value == baseline {
        form.set_name_hint("".into());
        form.set_name_error("".into());
    } else if parsed.value.is_empty() || !parsed.valid {
        let message = i18n::plain(&i18n::tf(
            &lang,
            "error-invalid-room-name",
            &[("room_name", text.trim())],
        ));
        form.set_name_error(message.into());
        form.set_name_hint("".into());
    } else if parsed.value != text {
        form.set_name_hint(parsed.value.into());
        form.set_name_error("".into());
    } else {
        form.set_name_hint("".into());
        form.set_name_error("".into());
    }
}

struct RoomEditDone {
    results: Vec<(zocket_protocol::RoomEditCall, Result<(), String>)>,
    rooms: Option<Vec<Room>>,
}

fn save_room_edit(ui: &App, state: &Shared) {
    let session_edit = state.borrow().room_edit.clone();
    let Some(edit) = session_edit else {
        return;
    };
    if ui.global::<RoomForm>().get_busy() {
        return;
    }
    let plan = zocket_protocol::diff_room_edit(
        &edit.facts,
        &view::baseline_draft(ui),
        &view::current_draft(ui),
        &edit.perms,
        &edit.policy,
    );
    let lang = state.borrow().lang.clone();
    if let Some(name) = plan.name_error.as_deref() {
        notice(
            ui,
            i18n::plain(&i18n::tf(
                &lang,
                "error-invalid-room-name",
                &[("room_name", name)],
            )),
        );
    } else if plan.denied {
        notice(ui, i18n::t(&lang, "error-not-authorized"));
    }
    let mut now = Vec::new();
    let mut later = Vec::new();
    for call in plan.calls {
        if call.confirm == zocket_protocol::RoomEditConfirm::None {
            now.push(call);
        } else {
            later.push(call);
        }
    }
    if let Some(edit) = state.borrow_mut().room_edit.as_mut() {
        edit.pending = later;
    }
    if now.is_empty() {
        ask_room_edit(ui, state);
    } else {
        run_room_calls(ui, state, now);
    }
}

fn run_room_calls(ui: &App, state: &Shared, calls: Vec<zocket_protocol::RoomEditCall>) {
    let Some(session) = session(state) else {
        return;
    };
    ui.global::<RoomForm>().set_busy(true);
    background(
        move || {
            let mut results = Vec::new();
            for call in calls {
                let result = session
                    .call(call.method, call.params.clone())
                    .map(|_| ())
                    .map_err(|err| err.to_string());
                results.push((call, result));
            }
            RoomEditDone {
                results,
                rooms: session.rooms().ok(),
            }
        },
        finish_room_edit,
    );
}

fn finish_room_edit(ui: &App, state: &Shared, done: RoomEditDone) {
    let lang = state.borrow().lang.clone();
    let mut notes = Vec::new();
    let mut errors = Vec::new();
    for (call, result) in done.results {
        match result {
            Ok(()) => {
                view::commit_room_field(ui, &call);
                notes.push(i18n::t(&lang, call.toast));
            }
            Err(err) => errors.push(err),
        }
    }
    if let Some(rooms) = done.rooms {
        let rooms = adopt_rooms(state, rooms);
        state.borrow_mut().rooms = rooms;
        view::sidebar(ui, state);
        view::header(ui, state);
        if state.borrow().flex == "channel-settings" {
            view::flex(ui, state);
        }
    }
    if let Some(err) = errors.first() {
        notice(ui, err.clone());
    } else if notes.len() == 1 {
        notice(ui, notes[0].clone());
    } else if !notes.is_empty() {
        notice(ui, notes.join(" "));
    }
    ask_room_edit(ui, state);
}

fn ask_room_edit(ui: &App, state: &Shared) {
    let next = state
        .borrow()
        .room_edit
        .as_ref()
        .and_then(|edit| edit.pending.first().cloned());
    let Some(call) = next else {
        ui.global::<RoomForm>().set_busy(false);
        return;
    };
    ui.global::<RoomForm>().set_busy(true);
    let lang = state.borrow().lang.clone();
    let (kind, title, text, confirm) = match call.confirm {
        zocket_protocol::RoomEditConfirm::Archive => (
            "room-archive",
            i18n::t(&lang, "Are_you_sure"),
            String::new(),
            i18n::t(&lang, "Yes_archive_it"),
        ),
        zocket_protocol::RoomEditConfirm::Unarchive => (
            "room-unarchive",
            i18n::t(&lang, "Are_you_sure"),
            String::new(),
            i18n::t(&lang, "Yes_unarchive_it"),
        ),
        zocket_protocol::RoomEditConfirm::DefaultType => (
            "room-default-type",
            i18n::t(
                &lang,
                "Room_default_change_to_private_will_be_default_no_more",
            ),
            String::new(),
            i18n::t(&lang, "Yes"),
        ),
        zocket_protocol::RoomEditConfirm::None => {
            run_pending_room_edit(ui, state);
            return;
        }
    };
    show_modal(
        ui,
        state,
        kind,
        &title,
        &text,
        &confirm,
        &i18n::t(&lang, "Cancel"),
        true,
        false,
        "",
    );
}

fn run_pending_room_edit(ui: &App, state: &Shared) {
    let call = state.borrow_mut().room_edit.as_mut().and_then(|edit| {
        if edit.pending.is_empty() {
            None
        } else {
            Some(edit.pending.remove(0))
        }
    });
    if let Some(call) = call {
        run_room_calls(ui, state, vec![call]);
    } else {
        ui.global::<RoomForm>().set_busy(false);
    }
}

fn skip_pending_room_edit(ui: &App, state: &Shared) {
    if let Some(edit) = state.borrow_mut().room_edit.as_mut() {
        if !edit.pending.is_empty() {
            edit.pending.remove(0);
        }
    }
    ask_room_edit(ui, state);
}

struct InviteSuggest {
    gen: u64,
    users: Result<Vec<Value>, String>,
}

fn invite_term(state: &Shared, text: &str) -> String {
    let (allow, rule) = channel_rule(state);
    if allow {
        text.to_string()
    } else {
        zocket_protocol::channel_name(text, false, &rule).value
    }
}

fn invite_edited(ui: &App, state: &Shared, text: String) {
    let term = invite_term(state, &text);
    let gen = {
        let mut st = state.borrow_mut();
        st.invite.gen += 1;
        if term.trim().is_empty() {
            st.invite.suggestions.clear();
        }
        st.invite.gen
    };
    if term.trim().is_empty() {
        view::paint_invite(ui, state);
        return;
    }
    let weak = ui.as_weak();
    let shared = state.clone();
    slint::Timer::single_shot(std::time::Duration::from_millis(300), move || {
        if weak.upgrade().is_none() || shared.borrow().invite.gen != gen {
            return;
        }
        let Some(session) = session(&shared) else {
            return;
        };
        let exceptions = {
            let st = shared.borrow();
            let mut names = vec![st.my_username()];
            names.extend(st.invite.members.iter().filter_map(|user| {
                user.get("username")
                    .and_then(|value| value.as_str())
                    .map(str::to_string)
            }));
            names
        };
        background(
            move || InviteSuggest {
                gen,
                users: session
                    .user_autocomplete(&term, &exceptions)
                    .map_err(|err| err.to_string()),
            },
            finish_invite,
        );
    });
}

fn finish_invite(ui: &App, state: &Shared, suggest: InviteSuggest) {
    if state.borrow().invite.gen != suggest.gen {
        return;
    }
    match suggest.users {
        Ok(users) => state.borrow_mut().invite.suggestions = users,
        Err(err) => {
            state.borrow_mut().invite.suggestions.clear();
            notice(ui, err);
        }
    }
    view::paint_invite(ui, state);
    view::fetch_avatars(state);
}

fn invite_pick(ui: &App, state: &Shared, username: String) {
    let chosen = state
        .borrow()
        .invite
        .suggestions
        .iter()
        .find(|user| {
            user.get("username").and_then(|value| value.as_str()) == Some(username.as_str())
        })
        .cloned();
    let Some(user) = chosen else {
        return;
    };
    {
        let mut st = state.borrow_mut();
        let already = st.invite.members.iter().any(|member| {
            member.get("username").and_then(|value| value.as_str()) == Some(username.as_str())
        });
        if !already {
            st.invite.members.push(user);
        }
        st.invite.suggestions.clear();
        st.invite.gen += 1;
    }
    ui.global::<InviteForm>().set_query("".into());
    view::paint_invite(ui, state);
    view::fetch_avatars(state);
}

fn invite_remove(ui: &App, state: &Shared, username: String) {
    state.borrow_mut().invite.members.retain(|member| {
        member.get("username").and_then(|value| value.as_str()) != Some(username.as_str())
    });
    view::paint_invite(ui, state);
}

fn invite_backspace(ui: &App, state: &Shared) {
    {
        let mut st = state.borrow_mut();
        st.invite.members.pop();
        st.invite.gen += 1;
    }
    view::paint_invite(ui, state);
}

struct AddedUsers {
    result: Result<(), String>,
}

fn invite_add(ui: &App, state: &Shared) {
    if state.borrow().invite.busy {
        return;
    }
    let Some(room) = state.borrow().room().cloned() else {
        return;
    };
    let users: Vec<String> = state
        .borrow()
        .invite
        .members
        .iter()
        .filter_map(|member| {
            member
                .get("username")
                .and_then(|value| value.as_str())
                .map(str::to_string)
        })
        .collect();
    if users.is_empty() {
        return;
    }
    let perms = view::room_perms(&state.borrow());
    let in_room = room
        .sub
        .get("rid")
        .and_then(|value| value.as_str())
        .is_some();
    if !zocket_protocol::can_add_users(&room.kind, in_room, &perms) {
        notice(ui, i18n::t(&state.borrow().lang, "error-not-authorized"));
        return;
    }
    let Some(session) = session(state) else {
        return;
    };
    state.borrow_mut().invite.busy = true;
    view::paint_invite(ui, state);
    let room_id = room.id.clone();
    background(
        move || AddedUsers {
            result: session
                .add_users_to_room(&room_id, &users)
                .map(|_| ())
                .map_err(|err| err.to_string()),
        },
        finish_invite_add,
    );
}

fn finish_invite_add(ui: &App, state: &Shared, added: AddedUsers) {
    state.borrow_mut().invite.busy = false;
    match added.result {
        Ok(()) => {
            let mut st = state.borrow_mut();
            st.invite.members.clear();
            st.invite.suggestions.clear();
            st.invite.gen += 1;
            let lang = st.lang.clone();
            drop(st);
            ui.global::<InviteForm>().set_query("".into());
            notice(ui, i18n::t(&lang, "Users_added"));
        }
        Err(err) => notice(ui, err),
    }
    view::paint_invite(ui, state);
}

struct PeopleSuggest {
    gen: u64,
    users: Result<Vec<Value>, String>,
}

fn username_rule(state: &Shared) -> String {
    state
        .borrow()
        .setting_str("UTF8_Names_Validation", "[0-9a-zA-Z-_.]+")
}

fn wire_prune_mail(ui: &App, state: &Shared) {
    {
        let weak = ui.as_weak();
        let shared = state.clone();
        ui.global::<PruneForm>().on_changed(move || {
            let Some(ui) = weak.upgrade() else { return };
            guarded(&ui, "PruneForm.on_changed", || {
                view::paint_prune(&ui, &shared)
            });
        });
    }
    {
        let weak = ui.as_weak();
        let shared = state.clone();
        ui.global::<PruneForm>().on_user_edited(move |text| {
            let Some(ui) = weak.upgrade() else { return };
            guarded(&ui, "PruneForm.on_user_edited", || {
                prune_user_edited(&ui, &shared, text.to_string());
            });
        });
    }
    {
        let weak = ui.as_weak();
        let shared = state.clone();
        ui.global::<PruneForm>().on_pick(move |username| {
            let Some(ui) = weak.upgrade() else { return };
            guarded(&ui, "PruneForm.on_pick", || {
                prune_pick(&ui, &shared, username.to_string());
            });
        });
    }
    {
        let weak = ui.as_weak();
        let shared = state.clone();
        ui.global::<PruneForm>().on_remove(move |username| {
            let Some(ui) = weak.upgrade() else { return };
            guarded(&ui, "PruneForm.on_remove", || {
                prune_remove(&ui, &shared, username.to_string());
            });
        });
    }
    {
        let weak = ui.as_weak();
        let shared = state.clone();
        ui.global::<PruneForm>().on_backspace(move || {
            let Some(ui) = weak.upgrade() else { return };
            guarded(&ui, "PruneForm.on_backspace", || {
                prune_backspace(&ui, &shared);
            });
        });
    }
    {
        let weak = ui.as_weak();
        let shared = state.clone();
        ui.global::<PruneForm>().on_prune(move || {
            let Some(ui) = weak.upgrade() else { return };
            guarded(&ui, "PruneForm.on_prune", || ask_prune(&ui, &shared));
        });
    }
    {
        let weak = ui.as_weak();
        let shared = state.clone();
        ui.global::<MailForm>().on_user_edited(move |text| {
            let Some(ui) = weak.upgrade() else { return };
            guarded(&ui, "MailForm.on_user_edited", || {
                mail_user_edited(&ui, &shared, text.to_string());
            });
        });
    }
    {
        let weak = ui.as_weak();
        let shared = state.clone();
        ui.global::<MailForm>().on_pick(move |username| {
            let Some(ui) = weak.upgrade() else { return };
            guarded(&ui, "MailForm.on_pick", || {
                mail_pick(&ui, &shared, username.to_string());
            });
        });
    }
    {
        let weak = ui.as_weak();
        let shared = state.clone();
        ui.global::<MailForm>().on_remove(move |username| {
            let Some(ui) = weak.upgrade() else { return };
            guarded(&ui, "MailForm.on_remove", || {
                mail_remove(&ui, &shared, username.to_string());
            });
        });
    }
    {
        let weak = ui.as_weak();
        let shared = state.clone();
        ui.global::<MailForm>().on_backspace(move || {
            let Some(ui) = weak.upgrade() else { return };
            guarded(&ui, "MailForm.on_backspace", || {
                mail_backspace(&ui, &shared)
            });
        });
    }
    {
        let weak = ui.as_weak();
        let shared = state.clone();
        ui.global::<MailForm>().on_commit(move |text| {
            let Some(ui) = weak.upgrade() else {
                return false;
            };
            // False leaves the key in the field. True would drop a commit
            // that panicked before the address was stored.
            let caught = catch_unwind(AssertUnwindSafe(|| {
                mail_commit(&ui, &shared, text.to_string())
            }));
            match caught {
                Ok(accepted) => accepted,
                Err(payload) => {
                    eprintln!(
                        "zocket: MailForm.on_commit panicked: {}",
                        panic_payload(payload.as_ref())
                    );
                    notice(&ui, INTERNAL_ERROR);
                    false
                }
            }
        });
    }
    {
        let weak = ui.as_weak();
        let shared = state.clone();
        ui.global::<MailForm>().on_email_backspace(move || {
            let Some(ui) = weak.upgrade() else { return };
            guarded(&ui, "MailForm.on_email_backspace", || {
                mail_email_backspace(&ui, &shared);
            });
        });
    }
    {
        let weak = ui.as_weak();
        let shared = state.clone();
        ui.global::<MailForm>().on_email_remove(move |email| {
            let Some(ui) = weak.upgrade() else { return };
            guarded(&ui, "MailForm.on_email_remove", || {
                mail_email_remove(&ui, &shared, email.to_string());
            });
        });
    }
    {
        let weak = ui.as_weak();
        let shared = state.clone();
        ui.global::<MailForm>().on_toggle(move |id| {
            let Some(ui) = weak.upgrade() else { return };
            guarded(&ui, "MailForm.on_toggle", || {
                mail_toggle(&ui, &shared, id.to_string());
            });
        });
    }
    {
        let weak = ui.as_weak();
        let shared = state.clone();
        ui.global::<MailForm>().on_clear(move || {
            let Some(ui) = weak.upgrade() else { return };
            guarded(&ui, "MailForm.on_clear", || mail_reset_lists(&ui, &shared));
        });
    }
    {
        let weak = ui.as_weak();
        let shared = state.clone();
        ui.global::<MailForm>().on_cancel(move || {
            let Some(ui) = weak.upgrade() else { return };
            guarded(&ui, "MailForm.on_cancel", || mail_reset_lists(&ui, &shared));
        });
    }
    {
        let weak = ui.as_weak();
        let shared = state.clone();
        ui.global::<MailForm>().on_send(move || {
            let Some(ui) = weak.upgrade() else { return };
            guarded(&ui, "MailForm.on_send", || mail_send(&ui, &shared));
        });
    }
}

fn people_suggest(
    state: &Shared,
    term: String,
    exceptions: Vec<String>,
    gen: u64,
    flex: &'static str,
    finish: fn(&App, &Shared, PeopleSuggest),
) {
    if term.is_empty() {
        return;
    }
    let shared = state.clone();
    slint::Timer::single_shot(std::time::Duration::from_millis(300), move || {
        let current = shared.borrow();
        let live = current.flex == flex
            && if flex == "clean-history" {
                current.prune.gen == gen
            } else {
                current.mail.gen == gen
            };
        drop(current);
        if !live {
            return;
        }
        let Some(session) = session(&shared) else {
            return;
        };
        background(
            move || PeopleSuggest {
                gen,
                users: session
                    .user_autocomplete(&term, &exceptions)
                    .map_err(|err| err.to_string()),
            },
            finish,
        );
    });
}

fn has_username(users: &[Value], username: &str) -> bool {
    users
        .iter()
        .any(|user| user.get("username").and_then(|value| value.as_str()) == Some(username))
}

fn prune_user_edited(ui: &App, state: &Shared, text: String) {
    let term = zocket_protocol::filter_username(&text, &username_rule(state));
    let gen = {
        let mut st = state.borrow_mut();
        st.prune.gen = st.prune.gen.wrapping_add(1);
        if term.is_empty() {
            st.prune.suggestions.clear();
        }
        st.prune.gen
    };
    view::paint_prune(ui, state);
    people_suggest(
        state,
        term,
        Vec::new(),
        gen,
        "clean-history",
        finish_prune_suggest,
    );
}

fn finish_prune_suggest(ui: &App, state: &Shared, suggest: PeopleSuggest) {
    if state.borrow().prune.gen != suggest.gen || state.borrow().flex != "clean-history" {
        return;
    }
    match suggest.users {
        Ok(users) => state.borrow_mut().prune.suggestions = users,
        Err(_) => state.borrow_mut().prune.suggestions.clear(),
    }
    view::paint_prune(ui, state);
    view::fetch_avatars(state);
}

fn prune_pick(ui: &App, state: &Shared, username: String) {
    let chosen = state
        .borrow()
        .prune
        .suggestions
        .iter()
        .find(|user| {
            user.get("username").and_then(|value| value.as_str()) == Some(username.as_str())
        })
        .cloned();
    let Some(user) = chosen else {
        return;
    };
    {
        let mut st = state.borrow_mut();
        if !has_username(&st.prune.users, &username) {
            st.prune.users.push(user);
        }
        st.prune.suggestions.clear();
        st.prune.gen = st.prune.gen.wrapping_add(1);
    }
    ui.global::<PruneForm>().set_query("".into());
    view::paint_prune(ui, state);
    view::fetch_avatars(state);
}

fn prune_remove(ui: &App, state: &Shared, username: String) {
    state.borrow_mut().prune.users.retain(|user| {
        user.get("username").and_then(|value| value.as_str()) != Some(username.as_str())
    });
    view::paint_prune(ui, state);
}

fn prune_backspace(ui: &App, state: &Shared) {
    state.borrow_mut().prune.users.pop();
    view::paint_prune(ui, state);
}

fn ask_prune(ui: &App, state: &Shared) {
    if ui.global::<PruneForm>().get_phase() != "form" {
        return;
    }
    view::paint_prune(ui, state);
    if !ui.global::<PruneForm>().get_error().is_empty() {
        return;
    }
    let lang = state.borrow().lang.clone();
    show_modal(
        ui,
        state,
        "prune",
        &i18n::t(&lang, "Are_you_sure"),
        &i18n::t(&lang, "Prune_Modal"),
        &i18n::t(&lang, "Yes_prune_them"),
        &i18n::t(&lang, "Cancel"),
        true,
        false,
        "",
    );
}

fn run_prune(ui: &App, state: &Shared) {
    let fields = view::read_prune_fields(ui, state);
    let plan = zocket_protocol::resolve_prune(&fields, view::js_offset_minutes());
    let Some(call) = plan.call else {
        view::paint_prune(ui, state);
        return;
    };
    let Some(session) = session(state) else {
        return;
    };
    let Some(room_id) = state.borrow().room().map(|room| room.id.clone()) else {
        return;
    };
    let form = ui.global::<PruneForm>();
    form.set_phase("busy".into());
    form.set_count("0".into());
    background(
        move || {
            session
                .clean_room_history(&room_id, &call)
                .map_err(|err| err.to_string())
        },
        finish_prune,
    );
}

fn finish_prune(ui: &App, state: &Shared, result: Result<i64, String>) {
    if state.borrow().flex != "clean-history" {
        return;
    }
    match result {
        Ok(count) => {
            let form = ui.global::<PruneForm>();
            form.set_phase("done".into());
            form.set_count(count.to_string().into());
        }
        Err(err) => {
            ui.global::<PruneForm>().set_phase("form".into());
            notice(ui, err);
            view::paint_prune(ui, state);
        }
    }
}

fn mail_user_edited(ui: &App, state: &Shared, text: String) {
    let term = zocket_protocol::filter_username(&text, &username_rule(state));
    let (gen, exceptions) = {
        let mut st = state.borrow_mut();
        st.mail.gen = st.mail.gen.wrapping_add(1);
        if term.is_empty() {
            st.mail.suggestions.clear();
        }
        let selected = st
            .mail
            .users
            .iter()
            .filter_map(|user| {
                user.get("username")
                    .and_then(|value| value.as_str())
                    .map(str::to_string)
            })
            .collect::<Vec<_>>();
        let me = st.my_username();
        (
            st.mail.gen,
            zocket_protocol::mail_exceptions(&me, &selected),
        )
    };
    view::paint_mail(ui, state);
    people_suggest(
        state,
        term,
        exceptions,
        gen,
        "mail-messages",
        finish_mail_suggest,
    );
}

fn finish_mail_suggest(ui: &App, state: &Shared, suggest: PeopleSuggest) {
    if state.borrow().mail.gen != suggest.gen || state.borrow().flex != "mail-messages" {
        return;
    }
    match suggest.users {
        Ok(users) => state.borrow_mut().mail.suggestions = users,
        Err(_) => state.borrow_mut().mail.suggestions.clear(),
    }
    view::paint_mail(ui, state);
    view::fetch_avatars(state);
}

fn mail_pick(ui: &App, state: &Shared, username: String) {
    let chosen = state
        .borrow()
        .mail
        .suggestions
        .iter()
        .find(|user| {
            user.get("username").and_then(|value| value.as_str()) == Some(username.as_str())
        })
        .cloned();
    let Some(user) = chosen else {
        return;
    };
    {
        let mut st = state.borrow_mut();
        if !has_username(&st.mail.users, &username) {
            st.mail.users.push(user);
        }
        st.mail.suggestions.clear();
        st.mail.gen = st.mail.gen.wrapping_add(1);
    }
    ui.global::<MailForm>().set_query("".into());
    view::paint_mail(ui, state);
    view::fetch_avatars(state);
}

fn mail_remove(ui: &App, state: &Shared, username: String) {
    state.borrow_mut().mail.users.retain(|user| {
        user.get("username").and_then(|value| value.as_str()) != Some(username.as_str())
    });
    view::paint_mail(ui, state);
}

fn mail_backspace(ui: &App, state: &Shared) {
    state.borrow_mut().mail.users.pop();
    view::paint_mail(ui, state);
}

fn mail_commit(ui: &App, state: &Shared, text: String) -> bool {
    if !zocket_protocol::is_email(&text) {
        return false;
    }
    state.borrow_mut().mail.emails.push(text);
    ui.global::<MailForm>().set_email("".into());
    view::paint_mail(ui, state);
    true
}

fn mail_email_backspace(ui: &App, state: &Shared) {
    state.borrow_mut().mail.emails.pop();
    view::paint_mail(ui, state);
}

fn mail_email_remove(ui: &App, state: &Shared, email: String) {
    state.borrow_mut().mail.emails.retain(|item| item != &email);
    view::paint_mail(ui, state);
}

fn mail_toggle(ui: &App, state: &Shared, id: String) {
    {
        let mut st = state.borrow_mut();
        if let Some(index) = st.mail.messages.iter().position(|message| message == &id) {
            st.mail.messages.remove(index);
        } else if st.messages.iter().any(|message| message.id == id) {
            st.mail.messages.push(id);
        }
    }
    view::paint_mail(ui, state);
}

fn mail_reset_lists(ui: &App, state: &Shared) {
    {
        let mut st = state.borrow_mut();
        st.mail.users.clear();
        st.mail.suggestions.clear();
        st.mail.emails.clear();
        st.mail.messages.clear();
        st.mail.error.clear();
        st.mail.gen = st.mail.gen.wrapping_add(1);
    }
    view::paint_mail(ui, state);
}

fn mail_block_text(lang: &str, block: &zocket_protocol::MailBlock) -> String {
    match block {
        zocket_protocol::MailBlock::MissingTo => i18n::t(lang, "Mail_Message_Missing_to"),
        zocket_protocol::MailBlock::InvalidEmail(email) => {
            i18n::sprintf(lang, "Mail_Message_Invalid_emails", &[email])
        }
        zocket_protocol::MailBlock::NoMessages => {
            i18n::t(lang, "Mail_Message_No_messages_selected_select_all")
        }
    }
}

fn mail_send(ui: &App, state: &Shared) {
    if state.borrow().mail.busy {
        return;
    }
    let pending = ui.global::<MailForm>().get_email().to_string();
    let subject = ui.global::<MailForm>().get_subject().to_string();
    let (users, emails, messages, room_id, lang) = {
        let st = state.borrow();
        let Some(room) = st.room() else {
            return;
        };
        (
            st.mail
                .users
                .iter()
                .filter_map(|user| {
                    user.get("username")
                        .and_then(|value| value.as_str())
                        .map(str::to_string)
                })
                .collect::<Vec<_>>(),
            st.mail.emails.clone(),
            st.mail.messages.clone(),
            room.id.clone(),
            st.lang.clone(),
        )
    };
    let prep = zocket_protocol::prepare_mail(&zocket_protocol::MailInput {
        room_id: &room_id,
        users: &users,
        emails: &emails,
        pending: &pending,
        messages: &messages,
        subject: &subject,
        language: &lang,
    });
    {
        let mut st = state.borrow_mut();
        st.mail.emails = prep.emails.clone();
        st.mail.error = prep
            .outcome
            .as_ref()
            .err()
            .map(|block| mail_block_text(&lang, block))
            .unwrap_or_default();
    }
    if prep.clear_pending {
        ui.global::<MailForm>().set_email("".into());
    }
    view::paint_mail(ui, state);
    let Ok(draft) = prep.outcome else {
        return;
    };
    let Some(session) = session(state) else {
        return;
    };
    state.borrow_mut().mail.busy = true;
    background(
        move || session.mail_messages(&draft).map_err(|err| err.to_string()),
        finish_mail,
    );
}

fn finish_mail(ui: &App, state: &Shared, result: Result<Value, String>) {
    state.borrow_mut().mail.busy = false;
    match result {
        Ok(_) => {
            let lang = state.borrow().lang.clone();
            mail_reset_lists(ui, state);
            notice(ui, i18n::t(&lang, "Your_email_has_been_queued_for_sending"));
        }
        Err(err) => {
            notice(ui, err);
            view::paint_mail(ui, state);
        }
    }
}

/// Room info buttons. Hide, leave and delete confirm first, as the 0.74.3
/// flex tab does, then call `hideRoom`, `leaveRoom` or `eraseRoom`.
fn flex_action(ui: &App, state: &Shared, id: String) {
    match id.as_str() {
        "invite" => {
            open_flex(ui, state, "addUsers".into());
        }
        "otr-start" => otr::start(ui, state),
        "otr-refresh" => otr::refresh(ui, state),
        "otr-end" => otr::end(ui, state),
        "edit" => view::begin_room_edit(ui, state),
        "hide" | "leave" | "delete" => {
            if id == "hide" && hide_room_skipped(state) {
                room_action(ui, state, "hide");
                return;
            }
            let lang = state.borrow().lang.clone();
            let (title, text, confirm) = match id.as_str() {
                "hide" => ("Are_you_sure", "Are_you_sure", "Yes_hide_it"),
                "leave" => ("Are_you_sure", "Are_you_sure", "Yes_leave_it"),
                _ => ("Are_you_sure", "Delete_Room_Warning", "Yes_delete_it"),
            };
            show_modal(
                ui,
                state,
                &format!("room-{id}"),
                &i18n::t(&lang, title),
                &i18n::t(&lang, text),
                &i18n::t(&lang, confirm),
                &i18n::t(&lang, "Cancel"),
                id != "hide",
                false,
                "",
            );
            if id == "hide" {
                ui.set_modal_dont_ask(true);
            }
        }
        _ => {}
    }
}

fn stored_desktop_permission(book: &hosts::Book, url: &str) -> String {
    book.hosts
        .iter()
        .find(|host| host.url == url)
        .map(|host| host.notification_permission.as_str())
        .filter(|value| *value == "granted" || *value == "denied")
        // A native client needs no browser permission prompt; like the
        // Electron shell, desktop notifications start enabled.
        .unwrap_or("granted")
        .to_string()
}

fn set_desktop_permission(ui: &App, state: &Shared, permission: &str) {
    let server = state.borrow().server.clone();
    let stored = if permission == "granted" || permission == "denied" {
        permission.to_string()
    } else {
        "default".into()
    };
    {
        let mut st = state.borrow_mut();
        st.desktop_permission = stored.clone();
        st.hosts.set_notification_permission(&server, &stored);
        if st.persist_hosts {
            st.hosts.save();
        }
    }
    if ui.get_screen() == "account" && ui.get_account_page() == "preferences" {
        view::preferences(ui, state);
    }
}

/// `click .js-enable-notifications` → `KonchatNotification.getDesktopPermission`.
fn ask_desktop_permission(ui: &App, state: &Shared) {
    let lang = state.borrow().lang.clone();
    show_modal(
        ui,
        state,
        "desktop-permission",
        &i18n::t(&lang, "Enable_Desktop_Notifications"),
        &i18n::t(&lang, "Desktop_Notifications_Not_Enabled"),
        &i18n::t(&lang, "Allow"),
        &i18n::t(&lang, "Block"),
        false,
        false,
        "",
    );
}

fn sound_cache_matches(path: &str, id: &str) -> bool {
    let encoded = zocket_protocol::encode_uri_component(id);
    path.contains(&format!("/sounds/{encoded}."))
        || path.contains(&format!("/custom-sounds/{encoded}."))
}

fn refresh_sound_surfaces(ui: &App, state: &Shared) {
    if ui.get_screen() == "account" && ui.get_account_page() == "preferences" {
        view::preferences(ui, state);
    }
    if state.borrow().flex == "push-notifications" {
        view::paint_alerts(ui, state);
    }
}

/// `CustomSounds` calls `listCustomSounds` once the user is logged in.
fn load_audio_assets(state: &Shared) {
    let Some(session) = session(state) else {
        return;
    };
    background(
        move || session.call("listCustomSounds", json!([])).ok(),
        |ui, state, result| {
            let Some(docs) = result.as_ref().and_then(|value| value.as_array()) else {
                return;
            };
            state.borrow_mut().audio_assets = zocket_protocol::merge_audio_assets(docs);
            refresh_sound_surfaces(ui, state);
        },
    );
}

/// Play the `<audio id>` the saved preference names. `chime` and `door` fall
/// back to the bundled tone when the server file is missing.
pub fn play_named(state: &Shared, id: &str, volume: u8) {
    if volume == 0 || id.is_empty() || id == "none" {
        return;
    }
    let assets = state.borrow().audio_assets.clone();
    let Some(file) = zocket_protocol::notification_sound_path(id, &assets) else {
        if id == "chime" || id == "door" {
            sound::play(id, volume);
        }
        return;
    };
    if let Some(bytes) = state.borrow().sound_cache.get(&file.path).cloned() {
        sound::play_file_at(&bytes, &file.extension, volume);
        return;
    }
    let fallback = (id == "chime" || id == "door").then(|| id.to_string());
    let Some(session) = session(state) else {
        if let Some(id) = fallback {
            sound::play(&id, volume);
        }
        return;
    };
    let path = file.path.clone();
    let extension = file.extension.clone();
    background(
        move || {
            let bytes = session
                .get_bytes(&path)
                .ok()
                .map(|fetched| fetched.bytes)
                .filter(|bytes| !bytes.is_empty());
            (path, extension, volume, fallback, bytes)
        },
        |_ui, state, (path, extension, volume, fallback, bytes)| {
            if let Some(bytes) = bytes {
                state.borrow_mut().sound_cache.insert(path, bytes.clone());
                sound::play_file_at(&bytes, &extension, volume);
            } else if let Some(id) = fallback {
                sound::play(&id, volume);
            }
        },
    );
}

fn save_pref(state: &Shared, key: &str, value: Value) {
    {
        let mut st=state.borrow_mut();
        st.prefs.insert(key.to_string(), value.clone());
        let local=match key {
            "sidebarSortby" => { st.hosts.sidebar_sort=value.as_str().map(str::to_string); true }
            "sidebarGroupByType" => { st.hosts.sidebar_group_by_type=value.as_bool(); true }
            "sidebarShowFavorites" => { st.hosts.sidebar_show_favorites=value.as_bool(); true }
            "sidebarShowUnread" => { st.hosts.sidebar_show_unread=value.as_bool(); true }
            "sidebarViewMode" => { st.hosts.sidebar_view_mode=value.as_str().map(str::to_string); true }
            "sidebarHideAvatar" => { st.hosts.sidebar_hide_avatar=value.as_bool(); true }
            _=>false
        };
        if local && st.persist_hosts { st.hosts.save(); }
    }
    if let Some(session) = session(state) {
        // DDP `saveUserPreferences` merges these keys. REST
        // `users.setPreferences` REPLACES the whole preferences object, so a
        // single-key REST save wiped every other saved preference (verified
        // on 0.74.3: clockMode save erased hideRoles and vice versa).
        let key = key.to_string();
        std::thread::spawn(move || {
            let _ = session.call("saveUserPreferences", json!([{key: value}]));
        });
    }
}

fn popover_action(ui: &App, state: &Shared, id: String) {
    if let Some(value) = id.strip_prefix("retention:") {
        ui.global::<RoomForm>().set_retention(value.into());
        return;
    }
    let kind = state.borrow().popover.clone();
    if kind == "member" {
        user_info_action(ui, state, id);
        return;
    }
    if let Some(room_id) = kind.strip_prefix("room:") {
        let room_id = room_id.to_string();
        run_room_menu(ui, state, &room_id, &id);
        return;
    }
    if kind == "server" {
        match id.as_str() {
            "server-reload" => reload_menu_server(ui, state),
            "server-remove" => remove_menu_server(ui, state),
            "server-devtools" => notice(ui, i18n::notice("devtools", &state.borrow().lang)),
            _ => {}
        }
        return;
    }
    if let Some(key) = kind.strip_prefix("pref:") {
        let key = key.to_string();
        state
            .borrow_mut()
            .pref_edits
            .insert(key.clone(), prefs::typed(&key, &id));
        view::preferences(ui, state);
        if matches!(
            key.as_str(),
            "newMessageNotification" | "newRoomNotification"
        ) && id != "none"
        {
            let volume = state
                .borrow()
                .pref("notificationsSoundVolume")
                .and_then(|value| value.as_i64())
                .unwrap_or(100)
                .clamp(0, 100) as u8;
            play_named(state, &id, volume);
        }
        return;
    }
    if let Some(field) = kind.strip_prefix("notify:") {
        let field = field.to_string();
        view::set_alert_field(state, &field, &id);
        view::paint_alerts(ui, state);
        if field == "audioNotificationValue" && id != "none" {
            let (kind, volume) = {
                let st = state.borrow();
                let kind = if id == "0" {
                    st.pref_str("newMessageNotification", "chime")
                } else {
                    id.clone()
                };
                let volume = st
                    .pref("notificationsSoundVolume")
                    .and_then(|value| value.as_i64())
                    .unwrap_or(100)
                    .clamp(0, 100) as u8;
                (kind, volume)
            };
            if kind != "none" {
                play_named(state, &kind, volume);
            }
        }
        return;
    }
    if let Some(value) = id.strip_prefix("status:") {
        apply_status(ui, state, value);
        return;
    }
    if id == "presence-schedule" {
        open_presence_popup(ui, state);
        return;
    }
    if let Some(action) = id.strip_prefix("msg:") {
        message_menu(ui, state, action);
        return;
    }
    if let Some(preset) = id.strip_prefix("remind:") {
        reminder_preset(ui, state, preset);
        return;
    }
    if let Some(action) = id.strip_prefix("flex:") {
        open_flex(ui, state, action.to_string());
        return;
    }
    let toggle = |key: &str, default: bool| {
        let next = !state.borrow().pref_bool(key, default);
        save_pref(state, key, json!(next));
    };
    if id.starts_with("webdav-upload-") {
        open_webdav_picker(ui, state, &id);
        view::tools(ui, state);
        view::sidebar(ui, state);
        return;
    }
    match id.as_str() {
        "account" => open_account(ui, state, "preferences".into()),
        "logout" => {
            away::reset();
            let room = state.borrow().selected.clone();
            leave_typing(state, &room);
            record::cancel(ui, state);
            record::stop_playback(ui, state);
            vrec::discard(ui, state);
            bcast::close(ui, state);
            popup::close(ui, state);
            upload::reset(ui, state);
            let url = state.borrow().server.clone();
            let username = state
                .borrow()
                .hosts
                .hosts
                .iter()
                .find(|host| host.url == url)
                .map(|host| host.username.clone())
                .unwrap_or_default();
            let me = state.borrow().me.clone();
            if let Some(session) = state.borrow_mut().session.take() {
                std::thread::spawn(move || {
                    let _ = session.logout(&me);
                });
            }
            {
                let mut st = state.borrow_mut();
                st.hosts.clear_token(&url);
                if st.persist_hosts {
                    st.hosts.save();
                }
                st.login_lang_picked = false;
                st.login_lang_gen = st.login_lang_gen.wrapping_add(1);
                st.clear_user_caches();
            }
            configure_api(state);
            ui.set_presence_open(false);
            ui.invoke_clear_composer();
            ui.set_lightbox_open(false);
            ui.set_editing(false);
            ui.set_reply_open(false);
            ui.set_receipt_open(false);
            ui.set_snippet_open(false);
            close_webdav_dialogs(ui, state);
            ui.set_popover_open(false);
            ui.set_emoji_open(false);
            ui.set_modal_open(false);
            ui.set_searching(false);
            ui.set_password_field("".into());
            if !username.is_empty() {
                ui.set_username_field(username.into());
            }
            ui.set_screen("login".into());
            ui.set_room_open(false);
            ui.set_flex_open(false);
            ui.set_livechat_nav(false);
            ui.set_livechat_chats(false);
            ui.set_livechat_queue(false);
            ui.set_livechat_manager("".into());
            prepare_login_language(ui, state);
            // `_unstoreLoginToken` calls `tryLogin` again when iframe login is on.
            begin_iframe_login(state, zocket_protocol::IframeMoment::Logout);
        }
        "view-extended" | "view-medium" | "view-condensed" => {
            save_pref(
                state,
                "sidebarViewMode",
                json!(id.trim_start_matches("view-")),
            );
        }
        "hide-avatars" => toggle("sidebarHideAvatar", false),
        "sort-alphabetical" | "sort-activity" => {
            save_pref(
                state,
                "sidebarSortby",
                json!(id.trim_start_matches("sort-")),
            );
        }
        "group-type" => toggle("sidebarGroupByType", true),
        "group-favorites" => toggle("sidebarShowFavorites", true),
        "unread-on-top" => toggle("sidebarShowUnread", false),
        "computer" => upload::pick(ui, state),
        "video-message" => vrec::toggle(ui, state),
        "share-location" => location::open(ui, state),
        "add-webdav" => open_webdav_add(ui, state),
        "administration" => open_admin(ui, state),
        "livechat" => livechat_ui::open_nav(ui, state),
        _ => {}
    }
    view::tools(ui, state);
    view::sidebar(ui, state);
}

/// `chatMessages.send` `Meteor.call('setReaction', reaction, lastMessage._id)`.
fn react_last(state: &Shared, reaction: String, message_id: String) {
    let Some(session) = session(state) else {
        return;
    };
    std::thread::spawn(move || {
        let _ = session.call(
            "setReaction",
            zocket_protocol::set_reaction_params(&reaction, &message_id),
        );
    });
}

pub(crate) fn react(state: &Shared, id: String, shortname: String) {
    let Some(session) = session(state) else {
        return;
    };
    std::thread::spawn(move || {
        let _ = session.post_json(
            "/api/v1/chat.react",
            json!({"messageId": id, "emoji": shortname}),
        );
    });
}

/// `RocketChat.MessageAction.getPermaLink`: `<site>/<channel|group|direct>/<name>?msg=<id>`.
pub fn permalink(state: &State, id: &str) -> String {
    let Some(room) = state.room() else {
        return String::new();
    };
    permalink_room(&state.server, room, id)
}

fn permalink_room(server: &str, room: &Room, id: &str) -> String {
    let kind = match room.kind.as_str() {
        "p" => "group",
        "d" => "direct",
        _ => "channel",
    };
    let name = room
        .sub
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or(&room.name);
    format!("{server}/{kind}/{}?msg={id}", url_encode(name))
}

fn message_menu(ui: &App, state: &Shared, action: &str) {
    if action == "jump" {
        jump_to_message(ui, state);
        return;
    }
    let id = state.borrow().target.clone();
    // Pinned-list unpin targets a flex copy that may not be loaded in the
    // open room's window.
    let message = {
        let st = state.borrow();
        st.messages
            .iter()
            .find(|m| m.id == id)
            .or_else(|| st.flex_messages.iter().find(|m| m.id == id))
            .cloned()
    };
    let Some(message) = message else { return };
    let link = permalink(&state.borrow(), &id);
    match action {
        "reply" | "quote" => begin_reply(ui, state, &message, action == "reply"),
        "info" => open_receipts(ui, state, id),
        "permalink" | "copy" => {
            let text = if action == "copy" {
                message.text.clone()
            } else {
                link
            };
            let _ = arboard::Clipboard::new().and_then(|mut clip| clip.set_text(text));
            notice(ui, i18n::t(&state.borrow().lang, "Copied"));
        }
        "edit" => begin_edit(ui, state, &id, true),
        "delete" => ask_delete(ui, state, &id),
        "snippet" => ask_snippet(ui, state, &id),
        "translate" => toggle_translation(ui, state, &id),
        "webdav" => open_webdav_save(ui, state, &message),
        "announce" => {
            let me = state.borrow().my_username();
            let toggles = announce::register_toggles(&message, &me);
            apply_announce_toggles(ui, state, &id, &toggles);
            notice(ui, "アナウンスに登録しました".to_string());
        }
        "remind" => {
            state.borrow_mut().reminder_context = "new".into();
            view::open_popover(
                ui,
                state,
                "reminder",
                ui.get_popover_x(),
                ui.get_popover_y(),
                true,
            );
        }
        other => message_call(state, other, id),
    }
}

/// Send announce reaction toggles and mirror them locally at once; the
/// realtime reaction update then confirms the same state.
fn apply_announce_toggles(
    ui: &App,
    state: &Shared,
    message_id: &str,
    toggles: &[announce::Toggle],
) {
    if toggles.is_empty() {
        return;
    }
    let me = state.borrow().my_username();
    // Sequential, one thread: two concurrent chat.react calls on the
    // same message race on the server's reaction update and one is
    // lost (re-register dropped the 📢 add, kept the 🔕 removal).
    if let Some(session) = session(state) {
        let id = message_id.to_string();
        let emojis: Vec<&'static str> = toggles
            .iter()
            .map(|toggle| announce::toggle_emoji(*toggle))
            .collect();
        std::thread::spawn(move || {
            for emoji in emojis {
                let _ = session.post_json(
                    "/api/v1/chat.react",
                    json!({"messageId": id, "emoji": emoji}),
                );
            }
        });
    }
    for toggle in toggles {
        let emoji = announce::toggle_emoji(*toggle);
        let add = matches!(
            toggle,
            announce::Toggle::AddMega | announce::Toggle::AddNoBell
        );
        let mut st = state.borrow_mut();
        for message in st.messages.iter_mut().filter(|m| m.id == message_id) {
            let reactions = message
                .raw
                .as_object_mut()
                .map(|raw| {
                    raw.entry("reactions")
                        .or_insert_with(|| json!({}))
                        .as_object_mut()
                })
                .flatten();
            if let Some(reactions) = reactions {
                let entry = reactions
                    .entry(emoji.to_string())
                    .or_insert_with(|| json!({"usernames": []}));
                if let Some(users) = entry
                    .get_mut("usernames")
                    .and_then(|value| value.as_array_mut())
                {
                    if add {
                        if !users.iter().any(|user| user.as_str() == Some(me.as_str())) {
                            users.push(json!(me));
                        }
                    } else {
                        users.retain(|user| user.as_str() != Some(me.as_str()));
                    }
                }
            }
        }
    }
    view::messages(ui, state);
}

/// Banner buttons: jump to the message, hide it on this PC only, or end
/// the announce for everyone (own 📢 off, other's gets 🔕).
fn announce_act(ui: &App, state: &Shared, action: &str) {
    let (room_id, message) = {
        let st = state.borrow();
        let message = announce::current(&st.messages, &st.selected, &st.announce_hidden)
            .cloned();
        (st.selected.clone(), message)
    };
    let Some(message) = message else { return };
    match action {
        "jump" => jump_to_message_id(ui, state, &room_id, &message.id),
        "hide" => {
            {
                let mut st = state.borrow_mut();
                st.announce_hidden
                    .insert((room_id.clone(), message.id.clone()));
                announce::save_hidden(&st.announce_hidden);
            }
            view::messages(ui, state);
        }
        "end" => {
            let me = state.borrow().my_username();
            let toggles = announce::end_toggles(&message, &me);
            apply_announce_toggles(ui, state, &message.id, &toggles);
        }
        _ => {}
    }
}

fn webdav_dialog_open(ui: &App) -> bool {
    ui.get_webdav_add_open() || ui.get_webdav_picker_open() || ui.get_webdav_save_open()
}

fn close_webdav_dialogs(ui: &App, state: &Shared) {
    close_webdav_add(ui, state);
    close_webdav_picker(ui, state);
    close_webdav_save(ui, state);
}

fn close_webdav_add(ui: &App, _state: &Shared) {
    ui.set_webdav_add_open(false);
    ui.set_webdav_busy(false);
    ui.set_webdav_name("".into());
    ui.set_webdav_url("".into());
    ui.set_webdav_user("".into());
    ui.set_webdav_pass("".into());
    ui.set_webdav_url_error("".into());
    ui.set_webdav_user_error("".into());
    ui.set_webdav_pass_error("".into());
}

fn close_webdav_picker(ui: &App, state: &Shared) {
    {
        let mut st = state.borrow_mut();
        st.webdav_list_gen = st.webdav_list_gen.wrapping_add(1);
        st.webdav_picker = None;
    }
    ui.set_webdav_picker_open(false);
}

fn close_webdav_save(ui: &App, state: &Shared) {
    state.borrow_mut().webdav_save = None;
    ui.set_webdav_save_open(false);
}

fn refresh_webdav_accounts(state: &Shared) {
    let Some(session) = session(state) else {
        return;
    };
    let gen = {
        let mut st = state.borrow_mut();
        st.webdav_accounts_gen = st.webdav_accounts_gen.wrapping_add(1);
        st.webdav_accounts_gen
    };
    background(
        move || {
            let docs = session
                .subscribe("webdavAccounts", json!([]))
                .unwrap_or_default();
            (gen, docs)
        },
        finish_webdav_accounts,
    );
}

fn finish_webdav_accounts(ui: &App, state: &Shared, loaded: (u64, Vec<Value>)) {
    if state.borrow().webdav_accounts_gen != loaded.0 {
        return;
    }
    let accounts: Vec<_> = loaded
        .1
        .iter()
        .filter_map(zocket_protocol::webdav_account)
        .collect();
    {
        let mut st = state.borrow_mut();
        if !accounts
            .iter()
            .any(|account| account.id == st.webdav_selected)
        {
            st.webdav_selected.clear();
        }
        st.webdav_accounts = accounts;
    }
    view::webdav_accounts(ui, state);
    view::tools(ui, state);
}

fn open_webdav_add(ui: &App, _state: &Shared) {
    ui.set_webdav_name("".into());
    ui.set_webdav_url("".into());
    ui.set_webdav_user("".into());
    ui.set_webdav_pass("".into());
    ui.set_webdav_url_error("".into());
    ui.set_webdav_user_error("".into());
    ui.set_webdav_pass_error("".into());
    ui.set_webdav_busy(false);
    ui.set_webdav_add_open(true);
}

fn submit_webdav_account(ui: &App, state: &Shared) {
    if ui.get_webdav_busy() {
        return;
    }
    let draft = zocket_protocol::AccountDraft {
        name: ui.get_webdav_name().to_string(),
        server_url: ui.get_webdav_url().to_string(),
        username: ui.get_webdav_user().to_string(),
        pass: ui.get_webdav_pass().to_string(),
    };
    let gaps = zocket_protocol::account_gaps(&draft);
    let lang = state.borrow().lang.clone();
    let required = i18n::t(&lang, "Field_required");
    ui.set_webdav_url_error(
        if gaps.server_url {
            required.clone()
        } else {
            String::new()
        }
        .into(),
    );
    ui.set_webdav_user_error(
        if gaps.username {
            required.clone()
        } else {
            String::new()
        }
        .into(),
    );
    ui.set_webdav_pass_error(if gaps.pass { required } else { String::new() }.into());
    if gaps.any() {
        return;
    }
    let Some(session) = session(state) else {
        return;
    };
    ui.set_webdav_busy(true);
    background(
        move || {
            session
                .call(
                    "addWebdavAccount",
                    zocket_protocol::add_account_params(&draft),
                )
                .map_err(|err| err.to_string())
        },
        finish_webdav_add,
    );
}

fn finish_webdav_add(ui: &App, state: &Shared, result: Result<Value, String>) {
    ui.set_webdav_busy(false);
    let lang = state.borrow().lang.clone();
    match result {
        Ok(value) => match zocket_protocol::read_add(&value) {
            Ok(key) => {
                notice(ui, i18n::t(&lang, &key));
                close_webdav_add(ui, state);
                refresh_webdav_accounts(state);
            }
            Err(key) => notice(ui, i18n::t(&lang, &key)),
        },
        Err(err) => notice(ui, i18n::t(&lang, &err)),
    }
}

fn open_webdav_picker(ui: &App, state: &Shared, menu_id: &str) {
    let account = {
        let st = state.borrow();
        zocket_protocol::account_for_menu(&st.webdav_accounts, menu_id).cloned()
    };
    let Some(account) = account else {
        return;
    };
    state.borrow_mut().webdav_picker = Some(WebdavPicker {
        account_id: account.id.clone(),
        label: account.label(),
        folder: "/".into(),
        nodes: Vec::new(),
        loading: true,
    });
    load_webdav_folder(ui, state, account.id, "/".into(), true);
}

fn load_webdav_folder(
    ui: &App,
    state: &Shared,
    account_id: String,
    folder: String,
    close_on_error: bool,
) {
    let Some(session) = session(state) else {
        return;
    };
    let gen = {
        let mut st = state.borrow_mut();
        st.webdav_list_gen = st.webdav_list_gen.wrapping_add(1);
        if let Some(picker) = st.webdav_picker.as_mut() {
            picker.folder.clone_from(&folder);
            picker.nodes.clear();
            picker.loading = true;
        }
        st.webdav_list_gen
    };
    view::webdav_picker(ui, state);
    background(
        move || {
            let result = session
                .call(
                    "getWebdavFileList",
                    zocket_protocol::list_params(&account_id, &folder),
                )
                .map_err(|err| err.to_string());
            (gen, close_on_error, result)
        },
        finish_webdav_list,
    );
}

fn finish_webdav_list(ui: &App, state: &Shared, loaded: (u64, bool, Result<Value, String>)) {
    let (gen, close_on_error, result) = loaded;
    let current = {
        let st = state.borrow();
        (st.webdav_list_gen, st.webdav_picker.is_some())
    };
    if current.0 != gen || !current.1 {
        return;
    }
    let lang = state.borrow().lang.clone();
    match result {
        Ok(value) => match zocket_protocol::read_list(&value) {
            Ok(nodes) => {
                if let Some(picker) = state.borrow_mut().webdav_picker.as_mut() {
                    picker.nodes = nodes;
                    picker.loading = false;
                }
                view::webdav_picker(ui, state);
            }
            Err(message) => fail_webdav_list(ui, state, &lang, &message, close_on_error),
        },
        Err(err) => fail_webdav_list(ui, state, &lang, &err, close_on_error),
    }
}

fn fail_webdav_list(ui: &App, state: &Shared, lang: &str, message: &str, close_on_error: bool) {
    if close_on_error {
        close_webdav_picker(ui, state);
    } else {
        let open = {
            let mut st = state.borrow_mut();
            if let Some(picker) = st.webdav_picker.as_mut() {
                picker.loading = false;
                true
            } else {
                false
            }
        };
        if open {
            view::webdav_picker(ui, state);
        }
    }
    notice(ui, i18n::t(lang, message));
}

fn open_webdav_row(ui: &App, state: &Shared, id: String) {
    if id == "back" {
        let (account, folder) = {
            let st = state.borrow();
            let Some(picker) = &st.webdav_picker else {
                return;
            };
            (picker.account_id.clone(), picker.folder.clone())
        };
        load_webdav_folder(
            ui,
            state,
            account,
            zocket_protocol::parent_folder(&folder),
            false,
        );
        return;
    }
    let Ok(index) = id.parse::<usize>() else {
        return;
    };
    let (account_id, node) = {
        let st = state.borrow();
        let Some(picker) = &st.webdav_picker else {
            return;
        };
        let Some(node) = picker.nodes.get(index).cloned() else {
            return;
        };
        (picker.account_id.clone(), node)
    };
    if node.node_type == "directory" {
        let filename = if node.filename.is_empty() {
            node.basename
        } else {
            node.filename
        };
        load_webdav_folder(ui, state, account_id, filename, true);
        return;
    }
    let Some(session) = session(state) else {
        return;
    };
    let gen = {
        let mut st = state.borrow_mut();
        st.webdav_list_gen = st.webdav_list_gen.wrapping_add(1);
        if let Some(picker) = st.webdav_picker.as_mut() {
            picker.loading = true;
        }
        st.webdav_list_gen
    };
    view::webdav_picker(ui, state);
    let name = if node.basename.is_empty() {
        "file".to_string()
    } else {
        node.basename.clone()
    };
    let mime = zocket_protocol::listed_mime(&node.mime, &name);
    let raw = node.raw;
    background(
        move || {
            let result = session
                .call(
                    "getFileFromWebdav",
                    zocket_protocol::get_file_params(&account_id, &raw),
                )
                .map_err(|err| err.to_string());
            (gen, name, mime, result)
        },
        finish_webdav_file,
    );
}

fn finish_webdav_file(
    ui: &App,
    state: &Shared,
    loaded: (u64, String, String, Result<Value, String>),
) {
    let (gen, name, mime, result) = loaded;
    if state.borrow().webdav_list_gen != gen {
        return;
    }
    let lang = state.borrow().lang.clone();
    let bytes = result
        .ok()
        .and_then(|value| zocket_protocol::read_file_bytes(&value));
    let Some(bytes) = bytes else {
        close_webdav_picker(ui, state);
        notice(ui, i18n::t(&lang, "Failed_to_get_webdav_file"));
        return;
    };
    close_webdav_picker(ui, state);
    upload::enqueue(
        ui,
        state,
        vec![upload::Picked {
            name,
            mime,
            bytes,
            poster: Vec::new(),
        }],
    );
}

fn open_webdav_save(ui: &App, state: &Shared, message: &zocket_protocol::ChatMessage) {
    let lang = state.borrow().lang.clone();
    let Some(target) = zocket_protocol::save_target(&message.raw) else {
        notice(ui, i18n::t(&lang, "FileUpload_Error"));
        return;
    };
    let server = state.borrow().server.clone();
    let url = zocket_protocol::absolute_url(&server, &target.link);
    if !zocket_protocol::same_server(&server, &url) {
        notice(ui, i18n::t(&lang, "FileUpload_Error"));
        return;
    }
    state.borrow_mut().webdav_save = Some(WebdavSave {
        name: target.name,
        url,
    });
    view::webdav_accounts(ui, state);
    ui.set_webdav_save_open(true);
}

fn save_webdav_pick(ui: &App, state: &Shared, account_id: String) {
    let save = state.borrow_mut().webdav_save.take();
    ui.set_webdav_save_open(false);
    let Some(save) = save else {
        return;
    };
    let Some(session) = session(state) else {
        return;
    };
    background(
        move || {
            let server = session.auth().server.clone();
            if !zocket_protocol::same_server(&server, &save.url) {
                return Err("FileUpload_Error".into());
            }
            let bytes = session
                .get_bytes(&save.url)
                .map(|fetched| fetched.bytes)
                .map_err(|err| err.to_string())?;
            session
                .call(
                    "uploadFileToWebdav",
                    zocket_protocol::upload_file_params(&account_id, &bytes, &save.name),
                )
                .map_err(|err| err.to_string())
        },
        finish_webdav_save,
    );
}

fn finish_webdav_save(ui: &App, state: &Shared, result: Result<Value, String>) {
    let lang = state.borrow().lang.clone();
    match result {
        Ok(value) => match zocket_protocol::read_upload(&value) {
            Ok(()) => notice(ui, i18n::t(&lang, "File_uploaded")),
            Err(key) => notice(ui, i18n::t(&lang, &key)),
        },
        Err(err) => notice(ui, i18n::t(&lang, &err)),
    }
}

fn remove_webdav_account(_ui: &App, state: &Shared) {
    let id = state.borrow().webdav_selected.clone();
    if id.is_empty() {
        return;
    }
    let Some(session) = session(state) else {
        return;
    };
    background(
        move || {
            session
                .call(
                    "removeWebdavAccount",
                    zocket_protocol::remove_account_params(&id),
                )
                .map_err(|err| err.to_string())
        },
        finish_webdav_remove,
    );
}

fn finish_webdav_remove(ui: &App, state: &Shared, result: Result<Value, String>) {
    let lang = state.borrow().lang.clone();
    match result {
        Ok(_) => {
            notice(ui, i18n::t(&lang, "webdav-account-removed"));
            refresh_webdav_accounts(state);
        }
        Err(err) => notice(ui, i18n::t(&lang, &err)),
    }
}

fn ask_snippet(ui: &App, state: &Shared, id: &str) {
    show_modal(
        ui,
        state,
        "snippet",
        "Create a Snippet",
        "The name of your snippet (with file extension):",
        "OK",
        "Cancel",
        false,
        true,
        "",
    );
    ui.set_modal_placeholder("Snippet name".into());
    state.borrow_mut().confirm = Some(("snippet".into(), id.to_string()));
}

fn submit_snippet(ui: &App, state: &Shared, id: String, filename: String) {
    if let Some(error) = zocket_protocol::snippet_name_error(&filename) {
        show_modal(
            ui,
            state,
            "snippet",
            "Create a Snippet",
            error,
            "OK",
            "Cancel",
            false,
            true,
            "",
        );
        ui.set_modal_placeholder("Snippet name".into());
        state.borrow_mut().confirm = Some(("snippet".into(), id));
        return;
    }
    let Some(session) = session(state) else {
        return;
    };
    let message = {
        let st = state.borrow();
        st.messages.iter().find(|message| message.id == id).cloned()
    };
    let Some(message) = message else {
        return;
    };
    background(
        move || {
            session
                .call(
                    "snippetMessage",
                    zocket_protocol::snippet_message_params(&message.raw, &filename),
                )
                .map(|_| (message, filename))
                .map_err(|err| err.to_string())
        },
        |ui, state, result| match result {
            Ok((message, filename)) => {
                if let Some(stored) = state
                    .borrow_mut()
                    .messages
                    .iter_mut()
                    .find(|item| item.id == message.id)
                {
                    let current = stored
                        .raw
                        .get("msg")
                        .and_then(|value| value.as_str())
                        .unwrap_or("")
                        .to_string();
                    if let Some(obj) = stored.raw.as_object_mut() {
                        obj.insert("snippeted".into(), json!(true));
                        obj.insert("snippetName".into(), json!(filename.clone()));
                        if !current.starts_with("```") {
                            obj.insert("msg".into(), json!(format!("```{current}```")));
                        }
                    }
                    if let Some(text) = stored.raw.get("msg").and_then(|value| value.as_str()) {
                        stored.text = text.to_string();
                    }
                }
                view::messages(ui, state);
                notice(ui, zocket_protocol::snippet_created_text(&filename));
            }
            Err(err) => notice(ui, err),
        },
    );
}

fn toggle_translation(ui: &App, state: &Shared, id: &str) {
    let Some(session) = session(state) else {
        return;
    };
    let plan = {
        let st = state.borrow();
        let Some(message) = st.messages.iter().find(|message| message.id == id) else {
            return;
        };
        let (room_on, preference) = st
            .room()
            .map(|room| {
                (
                    room.sub
                        .get("autoTranslate")
                        .and_then(|value| value.as_bool())
                        .unwrap_or(false),
                    room.sub
                        .get("autoTranslateLanguage")
                        .and_then(|value| value.as_str())
                        .unwrap_or("")
                        .to_string(),
                )
            })
            .unwrap_or((false, String::new()));
        let _ = room_on;
        let language = zocket_protocol::target_language(
            &preference,
            &view::account_language(&st),
            &st.translate_languages,
        );
        let inverse = st.translate_inverse.contains(id);
        let has = zocket_protocol::translation_text(&message.raw, &language).is_some();
        let action = zocket_protocol::toggle_action(has, inverse, &language);
        let raw = message.raw.clone();
        (action, raw)
    };
    match plan.0 {
        zocket_protocol::Toggle::Fetch { language } => {
            state.borrow_mut().translate_fetching.insert(id.to_string());
            state.borrow_mut().translate_wait.insert(id.to_string());
            view::messages(ui, state);
            let raw = plan.1;
            let id = id.to_string();
            background(
                move || {
                    session
                        .call(
                            "autoTranslate.translateMessage",
                            zocket_protocol::translate_message_params(&raw, &language),
                        )
                        .map(|_| id)
                        .map_err(|err| err.to_string())
                },
                |ui, state, result| {
                    if let Err(err) = result {
                        notice(ui, err);
                    }
                    view::messages(ui, state);
                },
            );
        }
        zocket_protocol::Toggle::ClearInverse => {
            state.borrow_mut().translate_inverse.remove(id);
            view::messages(ui, state);
        }
        zocket_protocol::Toggle::SetInverse => {
            state.borrow_mut().translate_inverse.insert(id.to_string());
            view::messages(ui, state);
        }
    }
}

fn run_action_link(ui: &App, state: &Shared, id: String, link_id: String) {
    let Some(session) = session(state) else {
        return;
    };
    let (method_id, timeout) = {
        let st = state.borrow();
        let message = st
            .messages
            .iter()
            .chain(st.flex_messages.iter())
            .find(|message| message.id == id);
        let Some(message) = message else {
            return;
        };
        let method = zocket_protocol::action_links(&message.raw)
            .into_iter()
            .find(|link| link.id == link_id)
            .map(|link| link.method_id)
            .unwrap_or_default();
        let room_id = if message.room_id.is_empty() {
            st.selected.clone()
        } else {
            message.room_id.clone()
        };
        let timeout = st
            .rooms
            .iter()
            .find(|room| room.id == room_id)
            .and_then(|room| room.room.get("jitsiTimeout").cloned());
        (method, timeout)
    };
    let now = chrono::Utc::now().timestamp_millis();
    match zocket_protocol::client_action(&method_id, timeout.as_ref(), now) {
        zocket_protocol::ClientAction::CallEnded => notice(ui, "Call Already Ended"),
        zocket_protocol::ClientAction::OpenVideo => {
            if state.borrow().flex != "video" {
                open_flex(ui, state, "video".into());
            }
        }
        zocket_protocol::ClientAction::ServerOnly => {}
    }
    background(
        move || {
            session
                .call(
                    "actionLinkHandler",
                    zocket_protocol::action_link_params(&link_id, &id),
                )
                .map(|_| ())
                .map_err(|err| err.to_string())
        },
        |ui, _state, result| {
            if let Err(err) = result {
                notice(ui, err);
            }
        },
    );
}

/// Immediately show the hand (over a link) or I-beam cursor. Slint
/// derives the cursor from `link-hover-id` at the start of a mouse-move
/// dispatch, before the hover callback updates it, so without this the
/// shape lags one move and never appears if the pointer stops on entry.
#[cfg(windows)]
fn set_link_cursor(over_link: bool) {
    use windows::Win32::UI::WindowsAndMessaging::{
        LoadCursorW, SetCursor, IDC_HAND, IDC_IBEAM,
    };
    let id = if over_link { IDC_HAND } else { IDC_IBEAM };
    unsafe {
        if let Ok(cursor) = LoadCursorW(None, id) {
            SetCursor(cursor);
        }
    }
}

#[cfg(not(windows))]
fn set_link_cursor(_over_link: bool) {}

/// Where a message-body link opens. `unc:` file-server paths were only
/// handled by the location callback, so clicking a blue UNC path in a
/// message did nothing at all.
#[derive(Debug, PartialEq)]
enum LinkTarget {
    /// UNC path, opened in Explorer (containing folder for a file).
    Unc(String),
    /// http(s) URL, opened in the system browser.
    Browser(String),
}

fn link_target(url: &str) -> Option<LinkTarget> {
    if let Some(path) = url.strip_prefix("unc:") {
        if path.starts_with(r"\\") {
            return Some(LinkTarget::Unc(path.to_string()));
        }
        return None;
    }
    if url.starts_with("https://") || url.starts_with("http://") {
        return Some(LinkTarget::Browser(url.to_string()));
    }
    None
}

/// Explorer target for a UNC path: the folder itself, or a file's
/// containing folder. `is_dir` is the metadata answer when the server
/// responded; `None` (unreachable) falls back to the extension heuristic,
/// so a folder named `docs.v2` still opens itself when it exists.
fn unc_open_target(path: &str, is_dir: Option<bool>) -> String {
    // String-based, not Path: backslash is the separator here on every
    // platform the tests run on.
    let segment = path.rsplit('\\').next().unwrap_or(path);
    let is_file = match is_dir {
        Some(dir) => !dir,
        None => segment.rsplit_once('.').is_some_and(|(stem, ext)| {
            !stem.is_empty() && !ext.is_empty() && ext.chars().all(|ch| ch.is_ascii_alphanumeric())
        }),
    };
    if is_file {
        match path.rfind('\\') {
            Some(index) if index > 1 => path[..index].to_string(),
            _ => path.to_string(),
        }
    } else {
        path.to_string()
    }
}

fn open_external_link(ui: &App, url: String) {
    let Some(target) = link_target(&url) else {
        return;
    };
    background(
        move || {
            let open = match &target {
                LinkTarget::Unc(path) => {
                    // Metadata on a dead file server can block; this runs
                    // on the background thread for that reason.
                    let is_dir = std::fs::metadata(path).ok().map(|meta| meta.is_dir());
                    unc_open_target(path, is_dir)
                }
                LinkTarget::Browser(url) => url.clone(),
            };
            opener::open(&open).map_err(|err| err.to_string())
        },
        |ui, _state, result| {
            if let Err(err) = result {
                notice(ui, err);
            }
        },
    );
    let _ = ui;
}

fn open_message_link(ui: &App, state: &Shared, url: String) {
    if let Some((id, name)) = zocket_protocol::parse_snippet_link(&url) {
        open_snippet(ui, state, id, name);
        return;
    }
    if let Some(link) = zocket_protocol::parse_message_link(&url) {
        jump_permalink(ui, state, link);
        return;
    }
    // Markdown links and KaTeX `\href` share this callback. A permalink was
    // already handled. http(s) targets open in the system browser, the
    // same way a link preview does; `unc:` paths open in Explorer.
    open_external_link(ui, url);
}

/// Quote time-link. The open room scrolls or calls `loadSurroundingMessages`.
/// Another subscribed room is opened first, then the same jump runs.
fn jump_permalink(ui: &App, state: &Shared, link: zocket_protocol::MessageLink) {
    let room_id = {
        let st = state.borrow();
        st.rooms
            .iter()
            .find(|room| {
                room.kind == link.kind
                    && (room.sub.get("name").and_then(|value| value.as_str())
                        == Some(link.name.as_str())
                        || room.name == link.name)
            })
            .map(|room| room.id.clone())
    };
    let Some(room_id) = room_id else {
        return;
    };
    if state.borrow().selected == room_id {
        jump_loaded(ui, state, &room_id, &link.message_id);
        return;
    }
    state.borrow_mut().pending_jump = Some((room_id.clone(), link.message_id));
    open_room(ui, state, room_id);
}

/// Jump to one exact message, opening its room first when needed. The
/// pending-jump path highlights and scrolls to the row once the room
/// history lands (warm and cold rooms alike).
pub fn jump_to_message_id(ui: &App, state: &Shared, room_id: &str, message_id: &str) {
    if state.borrow().selected == room_id {
        jump_loaded(ui, state, room_id, message_id);
        return;
    }
    state.borrow_mut().pending_jump = Some((room_id.to_string(), message_id.to_string()));
    open_room(ui, state, room_id.to_string());
}

fn jump_loaded(ui: &App, state: &Shared, room_id: &str, message_id: &str) {
    let loaded: Vec<String> = state
        .borrow()
        .messages
        .iter()
        .map(|message| message.id.clone())
        .collect();
    let stub = zocket_protocol::message_from_value(&json!({ "_id": message_id, "rid": room_id }));
    let loaded_refs: Vec<&str> = loaded.iter().map(String::as_str).collect();
    match zocket_protocol::jump_action(&stub, room_id, loaded_refs) {
        zocket_protocol::Jump::Scroll => {
            let gen = {
                let mut st = state.borrow_mut();
                arm_highlight(&mut st, message_id)
            };
            view::messages(ui, state);
            schedule_reveal(ui, state);
            schedule_clear_highlight(ui, state, gen);
        }
        zocket_protocol::Jump::Load => load_surrounding(ui, state, stub),
        zocket_protocol::Jump::Skip => {}
    }
}

fn open_snippet(ui: &App, state: &Shared, id: String, name: String) {
    let Some(session) = session(state) else {
        return;
    };
    let gen = {
        let mut st = state.borrow_mut();
        st.snippet_gen = st.snippet_gen.wrapping_add(1);
        let gen = st.snippet_gen;
        st.snippet = Some(SnippetOpen {
            gen,
            id: id.clone(),
            name: name.clone(),
            username: String::new(),
            when: String::new(),
            body: String::new(),
        });
        gen
    };
    view::paint_snippet(ui, state);
    let lang = state.borrow().lang.clone();
    let format = state.borrow().setting_str("Message_DateFormat", "LL");
    background(
        move || {
            session
                .snippet_message(&id)
                .map(|doc| (gen, doc, lang, format, name))
                .map_err(|err| err.to_string())
        },
        finish_snippet,
    );
}

fn finish_snippet(
    ui: &App,
    state: &Shared,
    result: Result<(u64, Option<Value>, String, String, String), String>,
) {
    let (gen, doc, lang, format, fallback_name) = match result {
        Ok(value) => value,
        Err(err) => {
            notice(ui, err);
            return;
        }
    };
    let still = state
        .borrow()
        .snippet
        .as_ref()
        .is_some_and(|open| open.gen == gen);
    if !still {
        return;
    }
    let Some(doc) = doc else {
        notice(ui, "error-invalid-message");
        close_snippet(ui, state);
        return;
    };
    let message = zocket_protocol::message_from_value(&doc);
    let name = {
        let stored = doc
            .get("snippetName")
            .and_then(|value| value.as_str())
            .unwrap_or("");
        if stored.is_empty() {
            fallback_name
        } else {
            stored.to_string()
        }
    };
    let when = snippet_added(&lang, &message.ts, &format);
    if let Some(open) = state.borrow_mut().snippet.as_mut() {
        open.name = name;
        open.username = message.username;
        open.when = when;
        open.body = zocket_protocol::snippet_body(&message.text);
    }
    view::paint_snippet(ui, state);
    view::fetch_avatars(state);
}

fn snippet_added(lang: &str, ts: &str, format: &str) -> String {
    let date = match format {
        "LLL" => i18n::date_time(lang, ts),
        _ => i18n::day(lang, ts),
    };
    i18n::tf(lang, "Snippet_Added", &[("date", &date)])
}

fn close_snippet(ui: &App, state: &Shared) {
    {
        let mut st = state.borrow_mut();
        st.snippet_gen = st.snippet_gen.wrapping_add(1);
        st.snippet = None;
    }
    view::paint_snippet(ui, state);
}

fn download_snippet(_ui: &App, state: &Shared) {
    let Some(session) = session(state) else {
        return;
    };
    let Some(open) = state.borrow().snippet.clone() else {
        return;
    };
    background(
        move || {
            let path = zocket_protocol::snippet_download_path(&open.id, &open.name);
            let bytes = session
                .get_bytes(&path)
                .map_err(|err| err.to_string())?
                .bytes;
            Ok::<_, String>((open.name, bytes))
        },
        |ui, _state, result| match result {
            Ok((name, bytes)) => save_bytes(ui, name, bytes),
            Err(err) => notice(ui, err),
        },
    );
}

fn save_translate(ui: &App, state: &Shared, field: &str, value: Option<String>) {
    let Some(session) = session(state) else {
        return;
    };
    let (rid, value, default_language) = {
        let st = state.borrow();
        let Some(room) = st.room() else {
            return;
        };
        let rid = room.id.clone();
        let value = if field == "autoTranslate" {
            let on = room
                .sub
                .get("autoTranslate")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            if on {
                "0".into()
            } else {
                "1".into()
            }
        } else {
            value.unwrap_or_default()
        };
        if field == "autoTranslateLanguage"
            && !zocket_protocol::language_allowed(&value, &st.translate_languages)
        {
            notice(
                ui,
                i18n::tf(&st.lang, "Invalid_setting_s", &[("s", &value)]),
            );
            return;
        }
        (rid, value, view::account_language(&st))
    };
    let field = field.to_string();
    background(
        move || {
            session
                .call(
                    "autoTranslate.saveSettings",
                    zocket_protocol::save_settings_params(&rid, &field, &value, &default_language),
                )
                .map(|_| (rid, field, value))
                .map_err(|err| err.to_string())
        },
        |ui, state, result| match result {
            Ok((rid, field, value)) => {
                apply_translate_setting(state, &rid, &field, &value);
                view::messages(ui, state);
                view::flex(ui, state);
                view::header(ui, state);
            }
            Err(err) => notice(ui, err),
        },
    );
}

fn note_translation(st: &mut State, message: &ChatMessage) {
    if !(st.setting_bool("AutoTranslate_Enabled", false) && st.can("auto-translate")) {
        return;
    }
    let me_id = st
        .me
        .get("_id")
        .and_then(|value| value.as_str())
        .unwrap_or("");
    let author = message
        .raw
        .pointer("/u/_id")
        .and_then(|value| value.as_str())
        .unwrap_or("");
    let own = !author.is_empty() && author == me_id;
    let room_id = if message.room_id.is_empty() {
        st.selected.as_str()
    } else {
        message.room_id.as_str()
    };
    let room = st.rooms.iter().find(|room| room.id == room_id);
    let room_on = room
        .and_then(|room| room.sub.get("autoTranslate"))
        .and_then(|value| value.as_bool())
        .unwrap_or(false);
    let preference = room
        .and_then(|room| room.sub.get("autoTranslateLanguage"))
        .and_then(|value| value.as_str())
        .unwrap_or("");
    let language = zocket_protocol::target_language(
        preference,
        &view::account_language(st),
        &st.translate_languages,
    );
    let has = zocket_protocol::translation_text(&message.raw, &language).is_some();
    let waiting = st.translate_wait.contains(&message.id);
    let fetching = st.translate_fetching.contains(&message.id);
    match zocket_protocol::stream_translation(
        own,
        room_on,
        waiting,
        fetching,
        has,
        !message.text.is_empty(),
    ) {
        zocket_protocol::StreamTranslate::Ignore => {}
        zocket_protocol::StreamTranslate::MarkFetching => {
            st.translate_fetching.insert(message.id.clone());
        }
        zocket_protocol::StreamTranslate::ClearFetching { set_inverse } => {
            st.translate_fetching.remove(&message.id);
            if set_inverse {
                st.translate_inverse.insert(message.id.clone());
                st.translate_wait.remove(&message.id);
            }
        }
    }
}

fn apply_translate_setting(state: &Shared, rid: &str, field: &str, value: &str) {
    let mut st = state.borrow_mut();
    let default_language = view::account_language(&st);
    if let Some(room) = st.rooms.iter_mut().find(|room| room.id == rid) {
        if let Some(obj) = room.sub.as_object_mut() {
            match field {
                "autoTranslate" if value == "1" => {
                    obj.insert("autoTranslate".into(), json!(true));
                    if obj
                        .get("autoTranslateLanguage")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .is_empty()
                    {
                        obj.insert("autoTranslateLanguage".into(), json!(default_language));
                    }
                }
                "autoTranslate" => {
                    obj.remove("autoTranslate");
                }
                "autoTranslateLanguage" => {
                    obj.insert("autoTranslateLanguage".into(), json!(value));
                }
                _ => {}
            }
        }
    }
    if field == "autoTranslate" && value == "0" {
        st.translate_inverse.clear();
    }
    if field == "autoTranslateLanguage" {
        st.translate_editing = false;
        st.translate_draft.clear();
    }
}

fn hide_reaction_tip(ui: &App, state: &Shared) {
    {
        let mut st = state.borrow_mut();
        st.tip_gen = st.tip_gen.wrapping_add(1);
    }
    ui.set_tip_open(false);
}

/// `mouseenter .reactions > li` waits 300ms, then `tooltip.showElement(.people)`.
/// A leave, a scroll, or a click cancels it. A tooltip that is already open
/// ignores the next enter until it hides.
fn show_reaction_tip(ui: &App, state: &Shared, id: &str, emoji: &str, chip: (f32, f32, f32, f32)) {
    let (x, y, w, h) = chip;
    if id.is_empty() {
        hide_reaction_tip(ui, state);
        return;
    }
    if ui.get_tip_open() {
        return;
    }
    let (people, tail) = {
        let st = state.borrow();
        let message = st
            .messages
            .iter()
            .chain(st.flex_messages.iter())
            .find(|message| message.id == id);
        let Some(message) = message else {
            return;
        };
        let users = strings(
            message
                .raw
                .get("reactions")
                .and_then(|value| value.as_object())
                .and_then(|map| map.get(emoji))
                .and_then(|value| value.get("usernames")),
        );
        let refs: Vec<&str> = users.iter().map(String::as_str).collect();
        let lang = st.lang.as_str();
        let tip = zocket_protocol::reaction_tip(
            &refs,
            &st.my_username(),
            &i18n::t(lang, "You"),
            &i18n::t(lang, "and"),
            &i18n::t(lang, "And_more"),
            &i18n::t(lang, "Reacted_with"),
            emoji,
        );
        (tip.people, tip.tail)
    };
    let gen = {
        let mut st = state.borrow_mut();
        st.tip_gen = st.tip_gen.wrapping_add(1);
        st.tip_gen
    };
    let ui_weak = ui.as_weak();
    let state = state.clone();
    slint::Timer::single_shot(std::time::Duration::from_millis(300), move || {
        let Some(ui) = ui_weak.upgrade() else {
            return;
        };
        if state.borrow().tip_gen != gen {
            return;
        }
        ui.set_tip_people(people.into());
        ui.set_tip_tail(tail.into());
        ui.set_tip_x(x);
        ui.set_tip_y(y);
        ui.set_tip_w(w);
        ui.set_tip_h(h);
        ui.set_tip_open(true);
    });
}

/// `click .js-reply-broadcast`: open the author's direct message and quote
/// the message there (`mention-user` stays unset).
fn reply_broadcast(ui: &App, state: &Shared, id: String) {
    let message = {
        let st = state.borrow();
        st.messages
            .iter()
            .chain(st.flex_messages.iter())
            .find(|message| message.id == id)
            .cloned()
    };
    let Some(message) = message else {
        return;
    };
    if message.username.is_empty() {
        return;
    }
    let (source_id, kind) = {
        let st = state.borrow();
        let source_id = if message.room_id.is_empty() {
            st.selected.clone()
        } else {
            message.room_id.clone()
        };
        let kind = st
            .rooms
            .iter()
            .find(|room| room.id == source_id)
            .map(|room| room.kind.clone())
            .unwrap_or_else(|| "c".into());
        (source_id, kind)
    };
    state.borrow_mut().pending_reply = Some(PendingReply {
        username: message.username.clone(),
        draft: zocket_protocol::ReplyDraft {
            message_id: message.id.clone(),
            room_id: String::new(),
            source_room_id: source_id,
            room_kind: kind,
            author: message.username.clone(),
            text: message.text.clone(),
            mention: false,
        },
    });
    open_person(ui, state, message.username);
}

fn apply_pending_reply(ui: &App, state: &Shared) {
    let pending = state.borrow_mut().pending_reply.take();
    let Some(pending) = pending else {
        return;
    };
    let selected = state.borrow().selected.clone();
    let matches = state.borrow().room().is_some_and(|room| {
        room.kind == "d"
            && room.sub.get("name").and_then(|value| value.as_str())
                == Some(pending.username.as_str())
    });
    if !matches {
        return;
    }
    let mut draft = pending.draft;
    draft.room_id = selected;
    state.borrow_mut().reply = Some(draft);
    view::paint_reply(ui, state);
    ui.invoke_focus_composer();
}

/// `reply-message` / `quote-message`: store the message and show the preview.
/// The permalink is added in `send`, not written into the field.
fn begin_reply(ui: &App, state: &Shared, message: &ChatMessage, mention: bool) {
    let (kind, room_id) = {
        let st = state.borrow();
        let kind = st
            .room()
            .map(|room| room.kind.clone())
            .unwrap_or_else(|| "c".into());
        let room_id = if message.room_id.is_empty() {
            st.selected.clone()
        } else {
            message.room_id.clone()
        };
        (kind, room_id)
    };
    state.borrow_mut().reply = Some(zocket_protocol::ReplyDraft {
        message_id: message.id.clone(),
        room_id: room_id.clone(),
        source_room_id: room_id,
        room_kind: kind,
        author: message.username.clone(),
        text: message.text.clone(),
        mention,
    });
    view::paint_reply(ui, state);
    ui.invoke_focus_composer();
}

fn clear_reply(ui: &App, state: &Shared, focus: bool) {
    state.borrow_mut().reply = None;
    view::paint_reply(ui, state);
    if focus {
        ui.invoke_focus_composer();
    }
}

/// `chatMessages.send` prefix. The field text is unchanged when there is no reply.
fn prefixed_reply(state: &Shared, input: &str) -> String {
    let st = state.borrow();
    let Some(draft) = st.reply.as_ref() else {
        return input.to_string();
    };
    let link = reply_permalink(&st, draft);
    let me = st.my_username();
    zocket_protocol::reply_message(input, Some(draft), &link, &me)
}

/// Permalink of the message's room. Broadcast reply is composed in the direct
/// message, and `getPermaLink` still uses the broadcast room.
fn reply_permalink(state: &State, draft: &zocket_protocol::ReplyDraft) -> String {
    let source = if draft.source_room_id.is_empty() {
        draft.room_id.as_str()
    } else {
        draft.source_room_id.as_str()
    };
    if let Some(room) = state.rooms.iter().find(|room| room.id == source) {
        return permalink_room(&state.server, room, &draft.message_id);
    }
    permalink(state, &draft.message_id)
}

fn open_receipts(ui: &App, state: &Shared, id: String) {
    let Some(session) = session(state) else {
        return;
    };
    let gen = {
        let mut st = state.borrow_mut();
        st.receipt_gen = st.receipt_gen.wrapping_add(1);
        let gen = st.receipt_gen;
        st.receipts = Some(ReceiptsOpen {
            gen,
            loading: true,
            rows: Vec::new(),
        });
        gen
    };
    view::paint_receipts(ui, state);
    view::fetch_avatars(state);
    background(
        move || {
            (
                gen,
                session
                    .get_read_receipts(&id)
                    .map_err(|err| err.to_string()),
            )
        },
        finish_receipts,
    );
}

fn finish_receipts(ui: &App, state: &Shared, (gen, result): (u64, Result<Value, String>)) {
    let still = state
        .borrow()
        .receipts
        .as_ref()
        .is_some_and(|open| open.gen == gen);
    if !still {
        return;
    }
    let rows = result
        .as_ref()
        .map(zocket_protocol::parse_read_receipts)
        .unwrap_or_default();
    if let Some(open) = state.borrow_mut().receipts.as_mut() {
        open.loading = false;
        open.rows = rows;
    }
    view::paint_receipts(ui, state);
    view::fetch_avatars(state);
}

fn close_receipts(ui: &App, state: &Shared) {
    let mut st = state.borrow_mut();
    st.receipt_gen = st.receipt_gen.wrapping_add(1);
    st.receipts = None;
    drop(st);
    view::paint_receipts(ui, state);
}

/// The server half of the message menu, as 0.74.3 `MessageAction` calls it.
fn message_call(state: &Shared, action: &str, id: String) {
    let Some(session) = session(state) else {
        return;
    };
    let st = state.borrow();
    let Some(message) = st
        .messages
        .iter()
        .find(|m| m.id == id)
        .or_else(|| st.flex_messages.iter().find(|m| m.id == id))
        .cloned()
    else {
        return;
    };
    let rid = if message.room_id.is_empty() {
        st.selected.clone()
    } else {
        message.room_id.clone()
    };
    let uid = message
        .raw
        .pointer("/u/_id")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let ts = message
        .raw
        .get("ts")
        .cloned()
        .unwrap_or_else(|| Value::String(message.ts.clone()));
    drop(st);
    if action == "unread" {
        state.borrow_mut().unread_hold = Some(rid.clone());
    }
    let action = action.to_string();
    background(
        move || {
            let result = match action.as_str() {
                "delete" => session
                    .call("deleteMessage", zocket_protocol::delete_message_params(&id))
                    .map(|_| ()),
                "star" => session
                    .post_json("/api/v1/chat.starMessage", json!({"messageId": id}))
                    .map(|_| ()),
                "unstar" => session
                    .post_json("/api/v1/chat.unStarMessage", json!({"messageId": id}))
                    .map(|_| ()),
                "pin" => session
                    .post_json("/api/v1/chat.pinMessage", json!({"messageId": id}))
                    .map(|_| ()),
                "unpin" => session
                    .post_json("/api/v1/chat.unPinMessage", json!({"messageId": id}))
                    .map(|_| ()),
                "ignore" => session.set_ignore(&rid, &uid, true).map(|_| ()),
                "unignore" => session.set_ignore(&rid, &uid, false).map(|_| ()),
                "unread" => session.mark_message_unread(&message).map(|_| ()),
                _ => Ok(()),
            };
            // Ignore and mark-unread change the subscription, not the message.
            let refreshed = if matches!(action.as_str(), "ignore" | "unignore" | "unread") {
                None
            } else {
                session
                    .get_json(&format!("/api/v1/chat.getMessage?msgId={id}"))
                    .ok()
                    .and_then(|body| body.get("message").cloned())
            };
            (
                action,
                id,
                rid,
                uid,
                ts,
                result.map_err(|err| err.to_string()),
                refreshed,
            )
        },
        finish_message_call,
    );
}

fn finish_message_call(
    ui: &App,
    state: &Shared,
    (action, id, rid, uid, ts, result, refreshed): (
        String,
        String,
        String,
        String,
        Value,
        Result<(), String>,
        Option<Value>,
    ),
) {
    if let Err(err) = result {
        if action == "unread" {
            state.borrow_mut().unread_hold = None;
        }
        notice(ui, message_error(&state.borrow().lang, &err));
        return;
    }
    if action == "unread" {
        let go_home = {
            let st = state.borrow();
            let subscribed = st.rooms.iter().any(|room| room.id == rid);
            view::unread_navigation(true, subscribed) == view::UnreadNav::Home
        };
        if go_home {
            // `leave_edit` reads the message list. Clear it only after that.
            if ui.get_lightbox_open() {
                close_lightbox(ui, state);
            }
            record::cancel(ui, state);
            leave_typing(state, &rid);
            popup::close(ui, state);
            if state.borrow().editing.is_some() {
                leave_edit(ui, state);
            }
            ui.set_emoji_open(false);
        }
        let nav = {
            let mut st = state.borrow_mut();
            view::settle_unread(&mut st, true, &rid, &ts)
        };
        if nav == view::UnreadNav::Home {
            ui.set_flex_open(false);
            ui.set_room_open(false);
            view::sidebar(ui, state);
            view::header(ui, state);
            view::messages(ui, state);
        }
        return;
    }
    if let Some(raw) = refreshed {
        let mut st = state.borrow_mut();
        if let Some(existing) = st.messages.iter_mut().find(|m| m.id == id) {
            *existing = zocket_protocol::message_from_value(&raw);
        }
        if let Some(existing) = st.flex_messages.iter_mut().find(|m| m.id == id) {
            *existing = zocket_protocol::message_from_value(&raw);
        }
        // Unpinned from the pinned list: drop the row now instead of
        // leaving it until the tab is reopened.
        if action == "unpin" && st.flex == "pinned-messages" {
            st.flex_messages.retain(|m| m.id != id);
        }
    }
    if action == "ignore" || action == "unignore" {
        remember_user_action(state, &action, "", &uid, &rid);
        if state.borrow().flex == "user-info" {
            view::flex(ui, state);
        }
    } else {
        view::messages(ui, state);
        if !state.borrow().flex.is_empty() {
            view::flex(ui, state);
        }
    }
    let lang = state.borrow().lang.clone();
    match action.as_str() {
        "delete" => notice(
            ui,
            format!(
                "{} {}",
                i18n::t(&lang, "Deleted"),
                i18n::t(&lang, "Your_entry_has_been_deleted")
            ),
        ),
        "ignore" => notice(ui, i18n::t(&lang, "User_has_been_ignored")),
        "unignore" => notice(ui, i18n::t(&lang, "User_has_been_unignored")),
        "pin" => notice(
            ui,
            if lang.starts_with("ja") {
                "ピン留めしました".to_string()
            } else {
                "Pinned".to_string()
            },
        ),
        "unpin" => notice(
            ui,
            if lang.starts_with("ja") {
                "ピン留めを解除しました".to_string()
            } else {
                "Unpinned".to_string()
            },
        ),
        _ => {}
    }
}

fn attachment_fields(state: &Shared, id: &str, index: usize) -> Option<(String, String, String)> {
    let st = state.borrow();
    let attachment = st
        .messages
        .iter()
        .find(|message| message.id == id)?
        .raw
        .pointer(&format!("/attachments/{index}"))?;
    let image_url = attachment
        .get("image_url")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let title_link = attachment
        .get("title_link")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let title = attachment
        .get("title")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    Some((image_url, title_link, title))
}

fn preview_action(ui: &App, state: &Shared, id: String, index: usize, action: String) {
    if action == "play" {
        record::toggle_preview(ui, state, id, index as i32);
        return;
    }
    if action == "offer" {
        offer_grain(ui, state, &id, index);
        return;
    }
    if action == "open"
        || action == "site"
        || action == "title"
        || action == "author"
        || action == "frame"
    {
        if action == "open" && preview_opens_gallery(state, &id, index) {
            // `photoswipe.js` listens for `.gallery-item`, which the image widget uses.
            open_lightbox(ui, state, &id, gallery::ImageSource::Url, index);
            return;
        }
        let url = preview_target(state, &id, index, &action);
        if url.starts_with("https://") || url.starts_with("http://") {
            background(
                move || opener::open(&url).map_err(|err| err.to_string()),
                |ui, _state, result| {
                    if let Err(err) = result {
                        notice(ui, err);
                    }
                },
            );
        }
        return;
    }
    let allowed = {
        let st = state.borrow();
        st.messages
            .iter()
            .chain(st.flex_messages.iter())
            .find(|message| message.id == id)
            .is_some_and(|message| may_hide_preview(&st, message))
    };
    let policy = {
        let st = state.borrow();
        preview_policy(&st)
    };
    let changed = {
        let mut st = state.borrow_mut();
        let room = patch_preview(&mut st.messages, &id, index, &action, allowed, &policy);
        let flex = patch_preview(&mut st.flex_messages, &id, index, &action, allowed, &policy);
        room || flex
    };
    if !changed {
        return;
    }
    view::messages(ui, state);
    if ui.get_flex_open() {
        view::flex(ui, state);
    }
    if action != "hide" {
        view::fetch_images(state);
    }
}

fn patch_preview(
    list: &mut [ChatMessage],
    id: &str,
    index: usize,
    action: &str,
    allowed: bool,
    policy: &zocket_protocol::EmbedPolicy,
) -> bool {
    let mut changed = false;
    for message in list {
        if message.id != id {
            continue;
        }
        changed |= match action {
            // `data-collapsed` was false; the update stores true.
            "hide" if allowed => zocket_protocol::apply_collapse(&mut message.raw, index, false),
            // The collapsed row's switch stores false.
            "expand" => zocket_protocol::apply_collapse(&mut message.raw, index, true),
            // Video and frame chevrons. `data-collapsed` is the shown flag.
            "switch" => {
                let shown = zocket_protocol::message_previews(&message.raw, policy)
                    .into_iter()
                    .find(|preview| preview.index == index)
                    .is_some_and(|preview| preview.collapsed);
                zocket_protocol::apply_collapse(&mut message.raw, index, shown)
            }
            "load" => {
                let url = message
                    .raw
                    .pointer(&format!("/urls/{index}/url"))
                    .and_then(|value| value.as_str())
                    .unwrap_or("")
                    .to_string();
                zocket_protocol::apply_download_images(&mut message.raw, &url)
            }
            _ => false,
        };
    }
    changed
}

fn preview_opens_gallery(state: &Shared, id: &str, index: usize) -> bool {
    let st = state.borrow();
    let flags = prefs::render_flags(&{
        let mut merged = st.prefs.clone();
        for (key, value) in &st.pref_edits {
            merged.insert(key.clone(), value.clone());
        }
        merged
    });
    let policy = view::embed_policy(&st, flags);
    st.messages
        .iter()
        .chain(st.flex_messages.iter())
        .find(|message| message.id == id)
        .is_some_and(|message| {
            zocket_protocol::message_previews(&message.raw, &policy)
                .into_iter()
                .any(|preview| {
                    preview.index == index
                        && preview.kind == zocket_protocol::PreviewKind::Image
                        && !preview.collapsed
                        && !preview.click_to_load
                })
        })
}

fn preview_policy(st: &State) -> zocket_protocol::EmbedPolicy {
    let flags = prefs::render_flags(&{
        let mut merged = st.prefs.clone();
        for (key, value) in &st.pref_edits {
            merged.insert(key.clone(), value.clone());
        }
        merged
    });
    view::embed_policy(st, flags)
}

/// The URL a preview link opens. `"open"` is the page. The others are the
/// frame and video template hrefs.
fn preview_target(state: &Shared, id: &str, index: usize, action: &str) -> String {
    let st = state.borrow();
    let policy = preview_policy(&st);
    st.messages
        .iter()
        .chain(st.flex_messages.iter())
        .find(|message| message.id == id)
        .and_then(|message| {
            zocket_protocol::message_previews(&message.raw, &policy)
                .into_iter()
                .find(|preview| preview.index == index)
        })
        .map(|preview| match action {
            "site" => {
                if preview.site_href.is_empty() {
                    preview.url
                } else {
                    preview.site_href
                }
            }
            "title" => preview.title_href,
            "author" => preview.author_href,
            "frame" => preview.frame_src,
            _ => preview.url,
        })
        .unwrap_or_default()
}

/// `window.sandstormOembed`: `Meteor.call('sandstormOffer', token, descriptor)`.
fn offer_grain(_ui: &App, state: &Shared, id: &str, index: usize) {
    let Some(session) = session(state) else {
        return;
    };
    let found = {
        let st = state.borrow();
        let policy = preview_policy(&st);
        st.messages
            .iter()
            .chain(st.flex_messages.iter())
            .find(|message| message.id == id)
            .and_then(|message| {
                zocket_protocol::message_previews(&message.raw, &policy)
                    .into_iter()
                    .find(|preview| {
                        preview.index == index
                            && preview.kind == zocket_protocol::PreviewKind::Sandstorm
                    })
                    .map(|preview| (preview.offer_token, preview.offer_descriptor))
            })
    };
    let Some((token, descriptor)) = found else {
        return;
    };
    background(
        move || {
            session
                .call(
                    "sandstormOffer",
                    zocket_protocol::sandstorm_offer_params(&token, &descriptor),
                )
                .map(|_| ())
                .map_err(|err| err.to_string())
        },
        |ui, _state, result| {
            if let Err(err) = result {
                notice(ui, err);
            }
        },
    );
}

fn may_hide_preview(st: &State, message: &ChatMessage) -> bool {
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
    let own = editmsg::is_own(author_id, &message.username, my_id, &st.my_username());
    zocket_protocol::can_hide_preview(
        own,
        st.setting_bool("Message_AllowEditing", true),
        st.can("edit-message"),
    )
}

/// `room.js` `click .collapse-switch` for a top-level attachment.
/// `data-collapsed` is `messageAttachment.js` `collapsed()`.
fn collapse_attachment(ui: &App, state: &Shared, id: String, index: usize) {
    let changed = {
        let mut st = state.borrow_mut();
        let room = patch_attachment_collapse(&mut st.messages, &id, index);
        let flex = patch_attachment_collapse(&mut st.flex_messages, &id, index);
        room || flex
    };
    if !changed {
        return;
    }
    view::messages(ui, state);
    if ui.get_flex_open() {
        view::flex(ui, state);
    }
}

fn patch_attachment_collapse(
    list: &mut [zocket_protocol::ChatMessage],
    id: &str,
    index: usize,
) -> bool {
    let mut changed = false;
    for message in list.iter_mut() {
        if message.id != id {
            continue;
        }
        let shown = zocket_protocol::attachment_collapsed(
            message
                .raw
                .pointer(&format!("/attachments/{index}"))
                .unwrap_or(&Value::Null),
        );
        changed |= zocket_protocol::apply_collapse_switch(&mut message.raw, index, shown);
    }
    changed
}

fn open_attachment(ui: &App, state: &Shared, id: String, index: usize) {
    let Some((image_url, title_link, title)) = attachment_fields(state, &id, index) else {
        return;
    };
    let load_now = {
        let st = state.borrow();
        let flags = prefs::render_flags(&{
            let mut merged = st.prefs.clone();
            for (key, value) in &st.pref_edits {
                merged.insert(key.clone(), value.clone());
            }
            merged
        });
        let attachment = st
            .messages
            .iter()
            .find(|message| message.id == id)
            .and_then(|message| message.raw.pointer(&format!("/attachments/{index}")));
        match attachment {
            Some(attachment) => {
                let collapsed = attachment.get("collapsed").and_then(|v| v.as_bool());
                let download = attachment
                    .get("downloadImages")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false)
                    || st.forced_images.contains(&image_url);
                gallery::image_paint(
                    flags.auto_image_load,
                    flags.collapse_media,
                    collapsed,
                    download,
                ) == gallery::ImagePaint::ClickToLoad
                    && !image_url.is_empty()
            }
            None => false,
        }
    };
    if load_now {
        state.borrow_mut().forced_images.insert(image_url);
        view::fetch_images(state);
        view::messages(ui, state);
        return;
    }
    if gallery::activate(&image_url) == gallery::Activate::Lightbox {
        open_lightbox(ui, state, &id, gallery::ImageSource::Attachment, index);
        return;
    }
    if title_link.is_empty() {
        return;
    }
    open_external(ui, state, title_link, title);
}

fn save_attachment(ui: &App, state: &Shared, id: String, index: usize) {
    let Some((image_url, title_link, title)) = attachment_fields(state, &id, index) else {
        return;
    };
    let link = gallery::full_url(&title_link, &image_url).to_string();
    if link.is_empty() {
        return;
    }
    if ui.get_lightbox_open() {
        let bytes = state.borrow().gallery.bytes.clone();
        let name = state.borrow().gallery.name.clone();
        if !bytes.is_empty() {
            save_bytes(ui, name, bytes);
            return;
        }
    }
    let Some(session) = session(state) else {
        return;
    };
    background(
        move || {
            let fetched = session.get_bytes(&link).map_err(|e| e.to_string())?;
            let name = gallery::download_name(&title, fetched.filename.as_deref(), &link);
            Ok::<_, String>((name, fetched.bytes))
        },
        |ui, _state, result| match result {
            Ok((name, bytes)) => save_bytes(ui, name, bytes),
            Err(err) => notice(ui, err),
        },
    );
}

/// Write `bytes` through a save dialog. This does not open another program.
/// `name` is the sanitized download name, including CJK, and is the dialog default.
///
/// Called from UI-thread `background` done callbacks. The dialog itself has
/// to stay on that thread; only the write moves off it. Cancel does nothing.
pub(crate) fn save_bytes(ui: &App, name: String, bytes: Vec<u8>) {
    let _ = ui;
    let Some(path) = rfd::FileDialog::new().set_file_name(&name).save_file() else {
        return;
    };
    background(
        move || std::fs::write(path, bytes).map_err(|err| err.to_string()),
        |ui, _state, result| {
            if let Err(err) = result {
                notice(ui, err);
            }
        },
    );
}

enum ExternalOpen {
    Opened,
    /// Looks like a program. Do not hand it to the OS; ask where to save it.
    Save {
        name: String,
        bytes: Vec<u8>,
    },
}

fn program_save_warning(lang: &str) -> &'static str {
    if lang == "ja" {
        "このファイルはプログラムの可能性があるため、開かずに保存先を選んでください。"
    } else {
        "This file looks like a program, so it was not opened. Choose where to save it."
    }
}

/// A new directory under the temp dir. Pid, a counter, and the clock keep two
/// opens from sharing a path. `create_dir` fails if that directory already
/// exists, and the caller retries instead of writing into it.
fn fresh_open_dir() -> Result<std::path::PathBuf, String> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static TICK: AtomicU64 = AtomicU64::new(0);
    let base = std::env::temp_dir();
    for _ in 0..16 {
        let n = TICK.fetch_add(1, Ordering::Relaxed);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|elapsed| elapsed.as_nanos())
            .unwrap_or(0);
        let dir = base.join(format!("zocket-open-{}-{n}-{nanos}", std::process::id()));
        match std::fs::create_dir(&dir) {
            Ok(()) => return Ok(dir),
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(err.to_string()),
        }
    }
    Err("could not create a temporary folder".into())
}

fn open_external(ui: &App, state: &Shared, link: String, title: String) {
    let _ = ui;
    let Some(session) = session(state) else {
        return;
    };
    background(
        move || -> Result<ExternalOpen, String> {
            use std::io::Write;
            let fetched = session.get_bytes(&link).map_err(|e| e.to_string())?;
            let name = gallery::download_name(&title, fetched.filename.as_deref(), &link);
            let link_name = gallery::file_name(&link);
            // A title can hide the real extension (`report.pdf` on a `.exe` link).
            if gallery::is_executable_name(&name) || gallery::is_executable_name(&link_name) {
                return Ok(ExternalOpen::Save {
                    name,
                    bytes: fetched.bytes,
                });
            }
            let dir = fresh_open_dir()?;
            let path = dir.join(&name);
            // The directory is new. `create_new` still refuses to replace a file.
            let mut file = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
                .map_err(|err| err.to_string())?;
            file.write_all(&fetched.bytes)
                .map_err(|err| err.to_string())?;
            opener::open(&path).map_err(|err| err.to_string())?;
            Ok(ExternalOpen::Opened)
        },
        |ui, state, result| match result {
            Ok(ExternalOpen::Opened) => {}
            Ok(ExternalOpen::Save { name, bytes }) => {
                let lang = state.borrow().lang.clone();
                notice(ui, program_save_warning(&lang));
                save_bytes(ui, name, bytes);
            }
            Err(err) => notice(ui, err),
        },
    );
}

fn open_lightbox(ui: &App, state: &Shared, id: &str, source: gallery::ImageSource, index: usize) {
    let (items, current) = {
        let st = state.borrow();
        let flags = prefs::render_flags(&{
            let mut merged = st.prefs.clone();
            for (key, value) in &st.pref_edits {
                merged.insert(key.clone(), value.clone());
            }
            merged
        });
        let policy = view::embed_policy(&st, flags);
        let items = gallery::room_images(&st.messages, &policy);
        let current = items
            .iter()
            .position(|item| item.message_id == id && item.source == source && item.index == index)
            .unwrap_or(0);
        (items, current)
    };
    if items.is_empty() {
        return;
    }
    {
        let mut st = state.borrow_mut();
        st.gallery.gen = st.gallery.gen.wrapping_add(1);
        st.gallery.items = items;
        st.gallery.index = current;
        st.gallery.geom = gallery::ViewGeom::default();
        st.gallery.full = None;
        st.gallery.bytes.clear();
        st.gallery.name.clear();
        st.gallery.view_w = 0.0;
    }
    ui.set_lightbox_open(true);
    show_cached_lightbox(ui, state);
    ui.invoke_focus_lightbox();
    load_lightbox_full(ui, state);
}

fn close_lightbox(ui: &App, state: &Shared) {
    state.borrow_mut().gallery = gallery::Open::default();
    ui.set_lightbox_open(false);
}

fn show_cached_lightbox(ui: &App, state: &Shared) {
    let (url, nav, title) = {
        let st = state.borrow();
        let Some(item) = st.gallery.items.get(st.gallery.index) else {
            return;
        };
        (
            item.image_url.clone(),
            gallery::show_nav(st.gallery.items.len()),
            item.title.clone(),
        )
    };
    ui.set_lightbox_nav(nav);
    ui.set_lightbox_title(title.into());
    let cached = state
        .borrow()
        .images
        .get(&url)
        .and_then(|image| image.clone());
    if let Some(image) = cached {
        let size = image.size();
        place_lightbox_image(ui, state, size.width as f32, size.height as f32);
        ui.set_lightbox_image(image);
    }
}

fn place_lightbox_image(ui: &App, state: &Shared, img_w: f32, img_h: f32) {
    let (view_w, view_h, geom) = lightbox_view(ui, state);
    let zoom = gallery::clamp_zoom(geom.zoom);
    let frame = gallery::Frame {
        img_w,
        img_h,
        view_w,
        view_h,
        margin: gallery::MARGIN,
    };
    let (pan_x, pan_y) = gallery::clamp_pan(geom.pan_x, geom.pan_y, zoom, &frame);
    let fit = gallery::fit_scale(img_w, img_h, view_w, view_h, gallery::MARGIN);
    let draw_w = (img_w * fit * zoom).max(1.0);
    let draw_h = (img_h * fit * zoom).max(1.0);
    ui.set_lightbox_x((view_w - draw_w) / 2.0 + pan_x);
    ui.set_lightbox_y((view_h - draw_h) / 2.0 + pan_y);
    ui.set_lightbox_w(draw_w);
    ui.set_lightbox_h(draw_h);
}

fn lightbox_view(ui: &App, state: &Shared) -> (f32, f32, gallery::ViewGeom) {
    let scale = ui.window().scale_factor();
    let size = ui.window().size();
    let scale = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    let view_w = (size.width as f32 / scale).max(1.0);
    let view_h = (size.height as f32 / scale).max(1.0);
    let geom = state.borrow().gallery.geom;
    (view_w, view_h, geom)
}

fn paint_lightbox(ui: &App, state: &Shared) {
    if !ui.get_lightbox_open() {
        return;
    }
    let (view_w, view_h, geom) = lightbox_view(ui, state);
    let scale = {
        let scale = ui.window().scale_factor();
        if scale.is_finite() && scale > 0.0 {
            scale
        } else {
            1.0
        }
    };
    let painted = {
        let st = state.borrow();
        let Some(full) = st.gallery.full.as_ref() else {
            return;
        };
        if (st.gallery.view_w - view_w).abs() < 0.5
            && (st.gallery.view_h - view_h).abs() < 0.5
            && (st.gallery.dpi - scale).abs() < 0.01
            && st.gallery.geom == geom
        {
            return;
        }
        gallery::paint(full, view_w, view_h, gallery::MARGIN, &geom, scale)
    };
    {
        let mut st = state.borrow_mut();
        st.gallery.view_w = view_w;
        st.gallery.view_h = view_h;
        st.gallery.dpi = scale;
    }
    let buffer = slint::SharedPixelBuffer::clone_from_slice(
        painted.image.as_raw(),
        painted.image.width(),
        painted.image.height(),
    );
    ui.set_lightbox_image(slint::Image::from_rgba8(buffer));
    ui.set_lightbox_x(painted.x);
    ui.set_lightbox_y(painted.y);
    ui.set_lightbox_w(painted.w);
    ui.set_lightbox_h(painted.h);
    let (nav, title) = {
        let st = state.borrow();
        (
            gallery::show_nav(st.gallery.items.len()),
            st.gallery
                .items
                .get(st.gallery.index)
                .map(|item| item.title.clone())
                .unwrap_or_default(),
        )
    };
    ui.set_lightbox_nav(nav);
    ui.set_lightbox_title(title.into());
}

fn load_lightbox_full(ui: &App, state: &Shared) {
    let Some(session) = session(state) else {
        return;
    };
    let (gen, url, title) = {
        let st = state.borrow();
        let Some(item) = st.gallery.items.get(st.gallery.index) else {
            return;
        };
        (
            st.gallery.gen,
            gallery::full_url(&item.title_link, &item.image_url).to_string(),
            item.title.clone(),
        )
    };
    let _ = ui;
    background(
        move || {
            let fetched = session.get_bytes(&url).map_err(|err| err.to_string())?;
            let name = gallery::download_name(&title, fetched.filename.as_deref(), &url);
            let image = image::load_from_memory(&fetched.bytes)
                .map_err(|err| err.to_string())?
                .into_rgba8();
            Ok::<_, String>((gen, name, fetched.bytes, image))
        },
        |ui, state, result| {
            let Ok((gen, name, bytes, image)) = result else {
                return;
            };
            if state.borrow().gallery.gen != gen || !ui.get_lightbox_open() {
                return;
            }
            {
                let mut st = state.borrow_mut();
                st.gallery.full = Some(image);
                st.gallery.bytes = bytes;
                st.gallery.name = name;
                st.gallery.view_w = 0.0;
            }
            paint_lightbox(ui, state);
        },
    );
}

fn step_lightbox(ui: &App, state: &Shared, delta: i32) {
    let next = {
        let st = state.borrow();
        gallery::step(st.gallery.items.len(), st.gallery.index, delta)
    };
    let Some(next) = next else {
        return;
    };
    {
        let mut st = state.borrow_mut();
        st.gallery.index = next;
        st.gallery.geom = gallery::ViewGeom::default();
        st.gallery.full = None;
        st.gallery.bytes.clear();
        st.gallery.view_w = 0.0;
        st.gallery.gen = st.gallery.gen.wrapping_add(1);
    }
    show_cached_lightbox(ui, state);
    load_lightbox_full(ui, state);
}

fn lightbox_zoom(ui: &App, state: &Shared, next: f32, cursor: Option<(f32, f32)>) {
    let (img_w, img_h) = {
        let st = state.borrow();
        st.gallery
            .full
            .as_ref()
            .map(|image| (image.width() as f32, image.height() as f32))
            .unwrap_or((1.0, 1.0))
    };
    let (view_w, view_h, geom) = lightbox_view(ui, state);
    let frame = gallery::Frame {
        img_w,
        img_h,
        view_w,
        view_h,
        margin: gallery::MARGIN,
    };
    let geom = if let Some((x, y)) = cursor {
        gallery::zoom_about(geom, next, x, y, &frame)
    } else {
        let zoom = gallery::clamp_zoom(next);
        let (pan_x, pan_y) = if zoom <= 1.01 {
            (0.0, 0.0)
        } else {
            gallery::clamp_pan(geom.pan_x, geom.pan_y, zoom, &frame)
        };
        gallery::ViewGeom { zoom, pan_x, pan_y }
    };
    state.borrow_mut().gallery.geom = geom;
    state.borrow_mut().gallery.view_w = 0.0;
    if state.borrow().gallery.full.is_some() {
        paint_lightbox(ui, state);
    } else {
        show_cached_lightbox(ui, state);
    }
}

enum Clip {
    Empty,
    Text(String),
    Image(Vec<u8>),
}

impl Clip {
    fn kind(&self) -> paste::ClipKind {
        match self {
            Clip::Empty => paste::ClipKind::Empty,
            Clip::Text(_) => paste::ClipKind::Text,
            Clip::Image(_) => paste::ClipKind::Image,
        }
    }
}

fn clipboard_contents() -> Clip {
    let Ok(mut clip) = arboard::Clipboard::new() else {
        return Clip::Empty;
    };
    if let Ok(image) = clip.get_image() {
        if image.width > 0 && image.height > 0 && !image.bytes.is_empty() {
            if let Some(png) = encode_png(image.width, image.height, &image.bytes) {
                return Clip::Image(png);
            }
        }
    }
    match clip.get_text() {
        Ok(text) if !text.is_empty() => Clip::Text(text),
        _ => Clip::Empty,
    }
}

fn encode_png(width: usize, height: usize, rgba: &[u8]) -> Option<Vec<u8>> {
    let image = image::RgbaImage::from_raw(width as u32, height as u32, rgba.to_vec())?;
    let mut bytes = Vec::new();
    image::DynamicImage::ImageRgba8(image)
        .write_to(
            &mut std::io::Cursor::new(&mut bytes),
            image::ImageFormat::Png,
        )
        .ok()?;
    Some(bytes)
}

fn current_focus(ui: &App) -> paste::FocusOwner {
    let focus = ui.global::<InputFocus>();
    paste::focus_owner(focus.get_composer(), focus.get_text_fields())
}

fn apply_paste(ui: &App, state: &Shared, focus: paste::FocusOwner) {
    let clip = clipboard_contents();
    match paste::decide_paste(focus, clip.kind()) {
        paste::PasteDecision::IntoField | paste::PasteDecision::Ignore => {}
        paste::PasteDecision::IntoComposer => {
            if let Clip::Text(text) = clip {
                ui.invoke_insert_composer(text.into());
            }
        }
        paste::PasteDecision::ComposerImage => {
            if let Clip::Image(bytes) = clip {
                imgedit::open(ui, state, bytes);
            }
        }
    }
}

fn body_pointer(ui: &App, state: &Shared, id: &str, phase: i32, x: f32, y: f32) {
    if std::env::var_os("ZOCKET_DEBUG_SELECT").is_some() {
        eprintln!("body_pointer {id} phase={phase} x={x} y={y}");
    }
    let mut st = state.borrow_mut();
    let Some(body) = st.select.body(id).cloned() else {
        return;
    };
    match phase {
        0 => {
            // A second press report for the drag already in progress
            // (the inner flow TouchArea and the selection overlay both
            // report, and a recreated overlay re-reports `pressed`)
            // must not reset the anchor or the click-slop origin
            // mid-drag: the release then looked like a click on the
            // link and opened it instead of keeping the selection.
            if st.select.dragging && st.select.id == id {
                return;
            }
            let offset = flow::offset_at(&body, x, y);
            st.select.id = id.to_string();
            st.select.anchor = offset;
            st.select.focus = offset;
            st.select.dragging = true;
            st.select.moved = false;
            st.select.down_x = x;
            st.select.down_y = y;
            st.select.drag_dist = 0.0;
            drop(st);
            ui.invoke_blur_composer();
            view::paint_selection(ui, state);
        }
        1 => {
            if !st.select.dragging || st.select.id != id {
                return;
            }
            st.select.drag_dist = st
                .select
                .drag_dist
                .max((x - st.select.down_x).hypot(y - st.select.down_y));
            let offset = flow::offset_at(&body, x, y);
            if offset != st.select.focus {
                st.select.focus = offset;
                st.select.moved = true;
                drop(st);
                view::paint_selection(ui, state);
            }
        }
        2 => {
            if st.select.id != id {
                st.select.dragging = false;
                return;
            }
            let offset = flow::offset_at(&body, x, y);
            if offset != st.select.anchor {
                st.select.moved = true;
            }
            st.select.focus = offset;
            st.select.dragging = false;
            st.select.drag_dist = st
                .select
                .drag_dist
                .max((x - st.select.down_x).hypot(y - st.select.down_y));
            // Click slop: a real click jitters a few pixels and can cross
            // a character edge, which used to count as a drag and swallow
            // the link open. Only a press that never travelled past the
            // slop is a click on the link under the press point
            // (geometry, so a piece's tail counts too); a selection drag
            // that ends back near its start is still a selection.
            let slop = st.select.drag_dist <= flow::CLICK_SLOP;
            let href = if slop {
                let at_down = flow::href_at_point(&body, st.select.down_x, st.select.down_y);
                if at_down.is_empty() {
                    flow::href_at_point(&body, x, y).to_string()
                } else {
                    at_down.to_string()
                }
            } else {
                String::new()
            };
            if std::env::var_os("ZOCKET_DEBUG_SELECT").is_some() {
                eprintln!("body_pointer click slop={slop} href={href}");
            }
            drop(st);
            view::paint_selection(ui, state);
            if !href.is_empty() {
                open_message_link(ui, state, href);
            }
            flush_deferred_repaint(ui, state);
        }
        4 => {
            // Hover (not pressed): hand cursor over links, I-beam elsewhere.
            let over_link = !flow::href_at_point(&body, x, y).is_empty();
            if std::env::var_os("ZOCKET_DEBUG_SELECT").is_some() {
                eprintln!("body_pointer hover over_link={over_link}");
            }
            drop(st);
            // Only write on change: this fires on every mouse move, and
            // rewriting the property repainted the list under the cursor.
            let next: slint::SharedString = if over_link { id.into() } else { "".into() };
            if ui.get_link_hover_id() != next {
                ui.set_link_hover_id(next);
                // Slint reads the TouchArea cursor before this callback
                // runs, so the shape would lag one mouse move behind and
                // stay an I-beam if the pointer stops on the link. Set
                // the Win32 cursor now; the next move re-derives the same
                // shape from link-hover-id.
                set_link_cursor(over_link);
            }
        }
        5 => {
            drop(st);
            // Only clear our own row: moving straight into another row's
            // link can set that row first, and this row's leave must not
            // clear it again.
            if ui.get_link_hover_id() == id {
                ui.set_link_hover_id("".into());
            }
        }
        6 => {
            // Drag autoscroll: pointer near the window edge scrolls the
            // message list so a long selection can extend past the fold.
            let dragging = st.select.dragging;
            drop(st);
            if dragging {
                let height = ui.window().size().height as f32 / ui.window().scale_factor();
                if y > height - 140.0 {
                    ui.invoke_scroll_by(28.0);
                } else if y < 170.0 {
                    ui.invoke_scroll_by(-28.0);
                }
            }
        }
        _ => {
            st.select.dragging = false;
            drop(st);
            flush_deferred_repaint(ui, state);
        }
    }
}

/// Repaint the message lists once a selection drag ends, if a repaint was
/// deferred while it was in progress.
fn flush_deferred_repaint(ui: &App, state: &Shared) {
    let pending = {
        let mut st = state.borrow_mut();
        std::mem::take(&mut st.select.repaint_pending)
    };
    if pending {
        view::messages(ui, state);
        if ui.get_flex_open() {
            view::paint_flex_messages(ui, state);
        }
    }
}

fn copy_body_selection(state: &Shared) -> bool {
    let st = state.borrow();
    let text = st
        .select
        .body(&st.select.id)
        .map(|body| flow::selected_text(body, st.select.anchor, st.select.focus))
        .unwrap_or_default();
    drop(st);
    if text.is_empty() {
        return false;
    }
    arboard::Clipboard::new()
        .and_then(|mut clip| clip.set_text(text))
        .is_ok()
}

fn route_menu_copy(ui: &App, state: &Shared) {
    let focus = current_focus(ui);
    if matches!(
        focus,
        paste::FocusOwner::Field | paste::FocusOwner::Composer
    ) {
        return;
    }
    let target = state.borrow().target.clone();
    let text = if target.is_empty() {
        ui.get_composer_text().to_string()
    } else {
        ui.get_messages()
            .iter()
            .find(|message| message.id == target)
            .map(|message| copy::copy_message(&message.name, &message.time, &message.plain))
            .unwrap_or_else(|| ui.get_composer_text().to_string())
    };
    if !text.is_empty() {
        let _ = arboard::Clipboard::new().and_then(|mut clip| clip.set_text(text));
    }
}

#[allow(clippy::too_many_arguments)]
pub fn show_modal(
    ui: &App,
    state: &Shared,
    kind: &str,
    title: &str,
    text: &str,
    confirm: &str,
    cancel: &str,
    danger: bool,
    ask: bool,
    codes: &str,
) {
    state.borrow_mut().confirm = Some((kind.to_string(), String::new()));
    ui.set_modal_title(title.into());
    ui.set_modal_text(text.into());
    ui.set_modal_icon("modal-warning".into());
    ui.set_modal_confirm(confirm.into());
    ui.set_modal_cancel(cancel.into());
    ui.set_modal_danger(danger);
    ui.set_modal_ask(ask);
    ui.set_modal_dont_ask(false);
    ui.set_modal_dont_ask_checked(false);
    ui.set_modal_placeholder("".into());
    ui.set_modal_input("".into());
    ui.set_modal_codes(codes.into());
    ui.set_modal_open(true);
}

fn totp_error(lang: &str, err: &str) -> String {
    if zocket_protocol::is_totp_invalid(err) {
        i18n::t(lang, "Invalid_two_factor_code")
    } else {
        err.to_string()
    }
}

fn ask_totp_code(ui: &App, state: &Shared, kind: &str) {
    let lang = state.borrow().lang.clone();
    show_modal(
        ui,
        state,
        kind,
        &i18n::t(&lang, "Two-factor_authentication"),
        &i18n::t(&lang, "Open_your_authentication_app_and_enter_the_code"),
        &i18n::t(&lang, "Verify"),
        &i18n::t(&lang, "Cancel"),
        false,
        true,
        "",
    );
}

fn ask_login_code(ui: &App, state: &Shared) {
    ask_totp_code(ui, state, "login-totp");
}

fn show_backup_codes(ui: &App, state: &Shared, codes: &[String]) {
    let lang = state.borrow().lang.clone();
    let block = zocket_protocol::format_backup_codes(codes);
    let text = i18n::tf(
        &lang,
        "Make_sure_you_have_a_copy_of_your_codes",
        &[("codes", &block)],
    );
    show_modal(
        ui,
        state,
        "2fa-codes",
        &i18n::t(&lang, "Backup_codes"),
        &text,
        &i18n::t(&lang, "Close"),
        "",
        false,
        false,
        &block,
    );
}

fn set_codes_remaining(ui: &App, count: i64) {
    ui.set_security_remaining(if count > 0 {
        count.to_string().into()
    } else {
        "".into()
    });
}

/// `accountSecurity.js`: the section is hidden unless
/// `Accounts_TwoFactorAuthentication_Enabled` is on (default true). Enabled
/// state comes from `2fa:checkCodesRemaining`, which throws `invalid-totp`
/// until the user finishes registration.
fn load_security(ui: &App, state: &Shared) {
    ui.set_security_code("".into());
    ui.set_security_secret("".into());
    let allowed = state
        .borrow()
        .setting_bool("Accounts_TwoFactorAuthentication_Enabled", true);
    if !allowed {
        ui.set_security_phase("off".into());
        ui.set_security_remaining("".into());
        return;
    }
    ui.set_security_phase("disabled".into());
    ui.set_security_remaining("".into());
    let Some(session) = session(state) else {
        return;
    };
    background(
        move || {
            session
                .call("2fa:checkCodesRemaining", json!([]))
                .map_err(|err| err.to_string())
        },
        |ui, state, result| {
            if ui.get_account_page() != "security" || ui.get_security_phase() == "registering" {
                return;
            }
            let _ = state;
            if let Ok(value) = result {
                if let Some(count) = zocket_protocol::codes_remaining(&value) {
                    ui.set_security_phase("enabled".into());
                    set_codes_remaining(ui, count);
                }
            }
        },
    );
}

fn enable_totp(_ui: &App, state: &Shared) {
    if state.borrow().security_busy {
        return;
    }
    let Some(session) = session(state) else {
        return;
    };
    state.borrow_mut().security_busy = true;
    background(
        move || {
            session
                .call("2fa:enable", json!([]))
                .map_err(|err| err.to_string())
        },
        |ui, state, result| {
            state.borrow_mut().security_busy = false;
            let lang = state.borrow().lang.clone();
            match result {
                Ok(value) => match zocket_protocol::totp_setup(&value) {
                    Some(setup) => {
                        ui.set_security_qr(qr::qr_image(&setup.url));
                        ui.set_security_secret(setup.secret.into());
                        ui.set_security_code("".into());
                        ui.set_security_phase("registering".into());
                    }
                    None => notice(ui, value.to_string()),
                },
                Err(err) => notice(ui, totp_error(&lang, &err)),
            }
        },
    );
}

fn verify_totp(_ui: &App, state: &Shared, code: String) {
    if state.borrow().security_busy {
        return;
    }
    let Some(session) = session(state) else {
        return;
    };
    let code = code.trim().to_string();
    state.borrow_mut().security_busy = true;
    background(
        move || {
            session
                .call("2fa:validateTempToken", json!([code]))
                .map_err(|err| err.to_string())
        },
        |ui, state, result| {
            state.borrow_mut().security_busy = false;
            let lang = state.borrow().lang.clone();
            match result {
                Ok(value) => match zocket_protocol::backup_codes(&value) {
                    Some(codes) => {
                        ui.set_security_phase("enabled".into());
                        ui.set_security_code("".into());
                        ui.set_security_secret("".into());
                        set_codes_remaining(ui, codes.len() as i64);
                        notice(ui, i18n::t(&lang, "Two-factor_authentication_enabled"));
                        show_backup_codes(ui, state, &codes);
                    }
                    None => notice(ui, i18n::t(&lang, "Invalid_two_factor_code")),
                },
                Err(err) => notice(ui, totp_error(&lang, &err)),
            }
        },
    );
}

fn submit_totp_code(_ui: &App, state: &Shared, method: &'static str, code: String) {
    if state.borrow().security_busy {
        return;
    }
    let Some(session) = session(state) else {
        return;
    };
    let code = code.trim().to_string();
    state.borrow_mut().security_busy = true;
    background(
        move || {
            let result = session
                .call(method, json!([code]))
                .map_err(|err| err.to_string());
            (method, result)
        },
        |ui, state, (method, result)| {
            state.borrow_mut().security_busy = false;
            let lang = state.borrow().lang.clone();
            match result {
                Ok(value) => {
                    if method == "2fa:regenerateCodes" {
                        match zocket_protocol::backup_codes(&value) {
                            Some(codes) => {
                                set_codes_remaining(ui, codes.len() as i64);
                                show_backup_codes(ui, state, &codes);
                            }
                            None => notice(ui, i18n::t(&lang, "Invalid_two_factor_code")),
                        }
                    } else if zocket_protocol::totp_rejected(&value) {
                        notice(ui, i18n::t(&lang, "Invalid_two_factor_code"));
                    } else {
                        ui.set_security_phase("disabled".into());
                        ui.set_security_secret("".into());
                        ui.set_security_remaining("".into());
                        notice(ui, i18n::t(&lang, "Two-factor_authentication_disabled"));
                    }
                }
                Err(err) => notice(ui, totp_error(&lang, &err)),
            }
        },
    );
}


fn api_token(state: &Shared) -> String {
    let st = state.borrow();
    secret::open(&st.hosts.api_token_kind, &st.hosts.api_token_blob).unwrap_or_default()
}
fn configure_api(state: &Shared) {
    let (enabled, scopes) = { let st = state.borrow(); (st.hosts.api_enabled, extapi::Scopes { read: st.hosts.api_read, send: st.hosts.api_send, events: st.hosts.api_events }) };
    extapi::configure(session(state), enabled, api_token(state), scopes);
}
fn paint_api(ui: &App, state: &Shared) {
    let st = state.borrow();
    ui.set_api_enabled(st.hosts.api_enabled);
    ui.set_api_read(st.hosts.api_read);
    ui.set_api_send(st.hosts.api_send);
    ui.set_api_events(st.hosts.api_events);
    drop(st);
    ui.set_api_token(api_token(state).into());
    ui.set_api_audit(extapi::audit_recent().into());
}
fn api_action(ui: &App, state: &Shared, action: &str) {
    match action {
        "copy" => { let t = api_token(state); let _ = arboard::Clipboard::new().and_then(|mut c| c.set_text(t)); notice(ui, "トークンをコピーしました"); return; }
        "enable" | "rotate" => {
            if action == "rotate" || api_token(state).is_empty() {
                use rand::RngCore;
                let mut bytes = [0u8; 32]; rand::rngs::OsRng.fill_bytes(&mut bytes);
                let token = bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();
                if let Some(sealed) = secret::seal(&token) {
                    let mut st = state.borrow_mut(); st.hosts.api_token_kind = sealed.kind; st.hosts.api_token_blob = sealed.blob;
                }
            }
            if action == "enable" { state.borrow_mut().hosts.api_enabled = true; }
        }
        "disable" => state.borrow_mut().hosts.api_enabled = false,
        "revoke" => { let mut st = state.borrow_mut(); st.hosts.api_enabled = false; st.hosts.api_token_kind.clear(); st.hosts.api_token_blob.clear(); }
        "read" => { let mut st = state.borrow_mut(); st.hosts.api_read = !st.hosts.api_read; }
        "send" => { let mut st = state.borrow_mut(); st.hosts.api_send = !st.hosts.api_send; }
        "events" => { let mut st = state.borrow_mut(); st.hosts.api_events = !st.hosts.api_events; }
        _ => return,
    }
    if state.borrow().persist_hosts { state.borrow().hosts.save(); }
    configure_api(state);
    paint_api(ui, state);
}
fn open_account(ui: &App, state: &Shared, page: String) {
    ui.set_screen("account".into());
    ui.set_account_page(page.clone().into());
    ui.set_popover_open(false);
    match page.as_str() {
        "preferences" => view::preferences(ui, state),
        "external-api" => paint_api(ui, state),
        "profile" => view::profile(ui, state),
        "security" => load_security(ui, state),
        "integrations" => {
            if !state
                .borrow()
                .setting_bool("Webdav_Integration_Enabled", false)
            {
                ui.set_account_page("preferences".into());
                view::preferences(ui, state);
                return;
            }
            view::webdav_accounts(ui, state);
            refresh_webdav_accounts(state);
        }
        "tokens" => {
            let Some(session) = session(state) else {
                return;
            };
            background(
                move || {
                    session
                        .get_json("/api/v1/users.getPersonalAccessTokens")
                        .ok()
                },
                |ui, state, body| {
                    state.borrow_mut().tokens = body
                        .and_then(|b| b.get("tokens").and_then(|v| v.as_array()).cloned())
                        .unwrap_or_default();
                    view::tokens(ui, state);
                },
            );
        }
        _ => {}
    }
}

fn save_alerts(_ui: &App, state: &Shared) {
    let Some(session) = session(state) else {
        return;
    };
    let (room_id, current, saved) = {
        let st = state.borrow();
        match (&st.alerts, &st.alerts_saved) {
            (Some(current), Some(saved)) if current != saved => {
                (current.room_id.clone(), current.clone(), saved.clone())
            }
            _ => return,
        }
    };
    let mut calls: Vec<(&'static str, Value)> = Vec::new();
    let mut push = |field: &str, value: &str| {
        if let Some((method, call)) = zocket_protocol::notification_call(field, value) {
            let params = match call {
                zocket_protocol::NotificationCall::Settings(text) => {
                    json!([room_id.clone(), field, text])
                }
                zocket_protocol::NotificationCall::Duration(seconds) => {
                    json!([room_id.clone(), seconds])
                }
                zocket_protocol::NotificationCall::Audio(stored) => {
                    json!([room_id.clone(), stored])
                }
            };
            calls.push((method, params));
        }
    };
    if current.enabled != saved.enabled {
        push(
            "disableNotifications",
            if current.enabled { "0" } else { "1" },
        );
    }
    if current.mute_group != saved.mute_group {
        push(
            "muteGroupMentions",
            if current.mute_group { "1" } else { "0" },
        );
    }
    if current.show_counter != saved.show_counter {
        push(
            "hideUnreadStatus",
            if current.show_counter { "0" } else { "1" },
        );
    }
    if current.desktop != saved.desktop {
        push("desktopNotifications", &current.desktop);
    }
    if current.audio != saved.audio {
        push("audioNotifications", &current.audio);
    }
    if current.mobile != saved.mobile {
        push("mobilePushNotifications", &current.mobile);
    }
    if current.email != saved.email {
        push("emailNotifications", &current.email);
    }
    if current.duration != saved.duration {
        push("desktopNotificationDuration", &current.duration.to_string());
    }
    if current.sound != saved.sound {
        push("audioNotificationValue", &current.sound);
    }
    if calls.is_empty() {
        return;
    }
    background(
        move || {
            for (method, params) in calls {
                session
                    .call(method, params)
                    .map_err(|err| err.to_string())?;
            }
            Ok(())
        },
        |ui, state, result: Result<(), String>| {
            let lang = state.borrow().lang.clone();
            match result {
                Ok(()) => {
                    let alerts = state.borrow().alerts.clone();
                    if let Some(alerts) = alerts {
                        if let Some(room) = state
                            .borrow_mut()
                            .rooms
                            .iter_mut()
                            .find(|room| room.id == alerts.room_id)
                        {
                            if let Some(sub) = room.sub.as_object_mut() {
                                sub.insert("disableNotifications".into(), json!(!alerts.enabled));
                                sub.insert("muteGroupMentions".into(), json!(alerts.mute_group));
                                sub.insert("hideUnreadStatus".into(), json!(!alerts.show_counter));
                                sub.insert(
                                    "desktopNotifications".into(),
                                    json!(alerts.desktop.clone()),
                                );
                                sub.insert(
                                    "audioNotifications".into(),
                                    json!(alerts.audio.clone()),
                                );
                                sub.insert(
                                    "mobilePushNotifications".into(),
                                    json!(alerts.mobile.clone()),
                                );
                                sub.insert(
                                    "emailNotifications".into(),
                                    json!(alerts.email.clone()),
                                );
                                sub.insert(
                                    "desktopNotificationDuration".into(),
                                    json!(alerts.duration),
                                );
                                sub.insert(
                                    "audioNotificationValue".into(),
                                    if alerts.sound == "0" {
                                        json!(0)
                                    } else {
                                        json!(alerts.sound.clone())
                                    },
                                );
                            }
                        }
                        state.borrow_mut().alerts_saved = Some(alerts);
                    }
                    view::paint_alerts(ui, state);
                    view::sidebar(ui, state);
                    notice(ui, i18n::t(&lang, "Preferences_saved"));
                }
                Err(err) => notice(ui, err),
            }
        },
    );
}

pub(crate) fn close_flex_tab(ui: &App, state: &Shared) {
    save_global_search(state);
    close_room_forms(ui, state);
    let mut st = state.borrow_mut();
    st.attach.preview = false;
    if let Some(cancel) = st.search_cancel.take() {
        cancel.store(true, Ordering::Relaxed);
    }
    st.flex_loading = false;
    st.search_progress = (0, 0);
    st.search_restore_token = st.search_restore_token.wrapping_add(1);
    st.search_restore_until = None;
    st.flex.clear();
    let back = std::mem::take(&mut st.panel_return);
    st.mail = view::MailView {
        gen: st.mail.gen.wrapping_add(1),
        ..view::MailView::default()
    };
    drop(st);
    ui.set_flex_open(false);
    if back == "directory" {
        ui.set_screen("directory".into());
        view::directory(ui, state);
    }
}

/// `click .messages-container-main` while `hideFlexTab` is on.
fn maybe_hide_flex(ui: &App, state: &Shared) {
    if ui.get_screen() != "main"
        || !ui.get_room_open()
        || !ui.get_flex_open()
        || ui.get_modal_open()
        || ui.get_popover_open()
        || ui.get_upload_open()
        || ui.get_lightbox_open()
        || ui.get_location_open()
        || ui.get_vrec_open()
        || ui.get_receipt_open()
        || webdav_dialog_open(ui)
        || ui.get_about_open()
        || ui.get_drop_over()
    {
        return;
    }
    let hide = state.borrow().pref_bool("hideFlexTab", false);
    let Some((x, y)) = dropfile::cursor() else {
        return;
    };
    if zocket_protocol::hides_flex_on_click(
        hide,
        true,
        x,
        y,
        dropfile::room_column(ui),
        ROOM_HEADER_PX,
    ) {
        close_flex_tab(ui, state);
    }
}

fn request_data_download(_ui: &App, state: &Shared, full_export: bool) {
    let Some(session) = session(state) else {
        return;
    };
    background(
        move || {
            session
                .call(
                    "requestDataDownload",
                    json!([{ "fullExport": full_export }]),
                )
                .map_err(|err| err.to_string())
        },
        show_download_result,
    );
}

fn show_download_result(ui: &App, state: &Shared, result: Result<Value, String>) {
    let lang = state.borrow().lang.clone();
    match result {
        Ok(value) => {
            let Some((title, text)) = prefs::download_dialog(&value) else {
                return;
            };
            let body = if text.is_empty() {
                String::new()
            } else {
                i18n::t(&lang, text)
            };
            show_modal(
                ui,
                state,
                "data-download",
                &i18n::t(&lang, title),
                &body,
                &i18n::t(&lang, "Send"),
                "",
                false,
                false,
                "",
            );
            ui.set_modal_icon("modal-success".into());
        }
        Err(err) => notice(ui, err),
    }
}

fn save_preferences(ui: &App, state: &Shared) {
    let Some(session) = session(state) else {
        return;
    };
    let mut edits = std::mem::take(&mut state.borrow_mut().pref_edits);
    // Local-only toast settings never go to the server.
    let mut local = false;
    if let Some(v) = edits.remove("zocketNotifyMode") {
        state.borrow_mut().hosts.notify_mode =
            v.as_str().unwrap_or("app").to_string();
        local = true;
    }
    if let Some(v) = edits.remove("zocketToastContent") {
        state.borrow_mut().hosts.toast_show_content = v.as_bool().unwrap_or(true);
        local = true;
    }
    if local && state.borrow().persist_hosts {
        state.borrow().hosts.save();
    }
    if edits.is_empty() {
        if local {
            view::preferences(ui, state);
            notice(ui, i18n::t(&state.borrow().lang, "Preferences_saved"));
        }
        return;
    }
    // DDP `saveUserPreferences` merges keys (dontAskAgainList included).
    // REST `users.setPreferences` replaces the whole preferences object, so
    // saving only the edited keys there reset every other preference.
    let dont_ask = edits.get("dontAskAgainList").cloned();
    for (key, value) in &edits {
        state.borrow_mut().prefs.insert(key.clone(), value.clone());
    }
    if let Some(list) = &dont_ask {
        state
            .borrow_mut()
            .prefs
            .insert("dontAskAgainList".into(), list.clone());
    }
    if let Some(lang) = edits.get("language").and_then(|v| v.as_str()) {
        let lang = lang.to_string();
        set_ui_language(ui, state, &lang, true);
    }
    view::preferences(ui, state);
    view::sidebar(ui, state);
    view::refresh_open_lists(ui, state);
    background(
        move || {
            session
                .call("saveUserPreferences", json!([Value::Object(edits)]))
                .map_err(|e| e.to_string())?;
            Ok(())
        },
        |ui, state, result| {
            let text = match result {
                Ok(()) => i18n::t(&state.borrow().lang, "Preferences_saved"),
                Err(err) => err,
            };
            notice(ui, text);
        },
    );
}

fn save_profile(ui: &App, state: &Shared) {
    let Some(session) = session(state) else {
        return;
    };
    let me = state.borrow().me.clone();
    let field = |pointer: &str| {
        me.pointer(pointer)
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string()
    };
    let mut data = Map::new();
    for (key, current, pointer) in [
        ("name", ui.get_profile_name(), "/name"),
        ("username", ui.get_profile_username(), "/username"),
        ("email", ui.get_profile_email(), "/emails/0/address"),
    ] {
        if current.as_str() != field(pointer) {
            data.insert(key.into(), json!(current.to_string()));
        }
    }
    if !ui.get_profile_password().is_empty() {
        data.insert(
            "newPassword".into(),
            json!(ui.get_profile_password().to_string()),
        );
    }
    if data.is_empty() {
        return;
    }
    background(
        move || {
            session
                .post_json(
                    "/api/v1/users.updateOwnBasicInfo",
                    json!({"data": Value::Object(data)}),
                )
                .and_then(|_| session.get_json("/api/v1/me"))
                .map_err(|e| e.to_string())
        },
        |ui, state, result| match result {
            Ok(me) => {
                state.borrow_mut().me = me;
                ui.set_profile_dirty(false);
                ui.set_profile_password("".into());
                view::profile(ui, state);
                view::me(ui, state);
                notice(
                    ui,
                    i18n::t(&state.borrow().lang, "Profile_saved_successfully"),
                );
            }
            Err(err) => notice(ui, err),
        },
    );
}

fn profile_action(ui: &App, state: &Shared, action: String) {
    let Some(session) = session(state) else {
        return;
    };
    let url = ui.get_profile_avatar_url().to_string();
    // Dialog on the UI thread. Cancel stays a no-op, which is what the old
    // empty `Err` did in the done callback (no notice).
    let avatar_path = if action == "upload-avatar" {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("image", &["png", "jpg", "jpeg", "gif"])
            .pick_file()
        else {
            return;
        };
        Some(path)
    } else {
        None
    };
    background(
        move || {
            let result = match action.as_str() {
                "reset-avatar" => session.post_json("/api/v1/users.resetAvatar", json!({})),
                "avatar-url" if !url.is_empty() => {
                    session.post_json("/api/v1/users.setAvatar", json!({"avatarUrl": url}))
                }
                "upload-avatar" => {
                    let Some(path) = avatar_path else {
                        return (action, Err(String::new()));
                    };
                    match std::fs::read(&path) {
                        Ok(bytes) => {
                            let name = path
                                .file_name()
                                .map(|n| n.to_string_lossy().to_string())
                                .unwrap_or_default();
                            let data = format!(
                                "data:{};base64,{}",
                                zocket_protocol::upload_mime(&name),
                                base64(&bytes)
                            );
                            session.call("setAvatarFromService", json!([data, "", "upload"]))
                        }
                        Err(err) => Err(zocket_protocol::Error::Message(err.to_string())),
                    }
                }
                "resend-verification" => {
                    let email = session
                        .get_json("/api/v1/me")
                        .ok()
                        .and_then(|me| {
                            me.pointer("/emails/0/address")
                                .and_then(|v| v.as_str())
                                .map(str::to_string)
                        })
                        .unwrap_or_default();
                    session.call("sendConfirmationEmail", json!([email]))
                }
                "logout-others" => session.call("removeOtherTokens", json!([])),
                _ => Ok(Value::Null),
            };
            (action, result.map(|_| ()).map_err(|e| e.to_string()))
        },
        |ui, state, (action, result)| {
            let lang = state.borrow().lang.clone();
            let text = match (&result, action.as_str()) {
                (Err(err), _) if err.is_empty() => return,
                (Err(err), _) => err.clone(),
                (Ok(()), "logout-others") => {
                    i18n::t(&lang, "Logged_out_of_other_clients_successfully")
                }
                (Ok(()), "resend-verification") => i18n::t(&lang, "Verification_email_sent"),
                (Ok(()), _) => i18n::t(&lang, "Avatar_changed_successfully"),
            };
            notice(ui, text);
            if result.is_ok() && action.contains("avatar") {
                let me = state.borrow().my_username();
                state.borrow_mut().avatars.remove(&me);
                view::fetch_avatars(state);
            }
        },
    );
}

fn base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        out.push(TABLE[(n >> 18) as usize & 63] as char);
        out.push(TABLE[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 {
            TABLE[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

fn token_action(ui: &App, state: &Shared, action: String, name: String) {
    let _ = ui;
    let Some(session) = session(state) else {
        return;
    };
    background(
        move || {
            let path = match action.as_str() {
                "add" => "/api/v1/users.generatePersonalAccessToken",
                "regenerate" => "/api/v1/users.regeneratePersonalAccessToken",
                _ => "/api/v1/users.removePersonalAccessToken",
            };
            let result = session.post_json(path, json!({"tokenName": name}));
            let token = result
                .as_ref()
                .ok()
                .and_then(|b| b.get("token").and_then(|v| v.as_str()).map(str::to_string));
            let list = session
                .get_json("/api/v1/users.getPersonalAccessTokens")
                .ok();
            (result.map(|_| ()).map_err(|e| e.to_string()), token, list)
        },
        |ui, state, (result, token, list)| {
            state.borrow_mut().tokens = list
                .and_then(|b| b.get("tokens").and_then(|v| v.as_array()).cloned())
                .unwrap_or_default();
            ui.set_token_name("".into());
            view::tokens(ui, state);
            let lang = state.borrow().lang.clone();
            let text = match (result, token) {
                (Err(err), _) => err,
                (Ok(()), Some(token)) => format!(
                    "{}: {token}",
                    i18n::t(&lang, "API_Personal_Access_Token_Generated")
                ),
                (Ok(()), None) => i18n::t(&lang, "Removed"),
            };
            notice(ui, text);
        },
    );
}

/// A fresh `rooms.get` must not move a room backwards if a message we already
/// saw is newer than the document the server just returned.
fn adopt_rooms(state: &Shared, mut rooms: Vec<Room>) -> Vec<Room> {
    let previous: HashMap<String, String> = state
        .borrow()
        .rooms
        .iter()
        .map(|room| (room.id.clone(), room.last_message.clone()))
        .collect();
    for room in &mut rooms {
        if let Some(old) = previous.get(&room.id) {
            if old.as_str() > room.last_message.as_str() {
                room.last_message = old.clone();
            }
        }
    }
    rooms
}

fn remember_room(state: &Shared, id: &str) {
    let mut st = state.borrow_mut();
    if st.nav_silent {
        return;
    }
    if !id.is_empty() && !st.rooms.iter().any(|room| room.id == id) {
        return;
    }
    st.trail.visit(id);
    let server = st.server.clone();
    st.hosts.set_last_room(&server, id);
    if st.persist_hosts {
        st.hosts.save();
    }
}

fn run_shell_command(ui: &App, state: &Shared, command: shell::ShellCommand) {
    use shell::ShellCommand;
    match command {
        ShellCommand::AddServer => open_add_server(ui, state),
        ShellCommand::Quit => {
            let _ = slint::quit_event_loop();
        }
        ShellCommand::Reload => reload(ui, state),
        ShellCommand::ReloadIgnoringCache => reload_ignoring_cache(ui, state),
        ShellCommand::Certificates => {
            notice(ui, i18n::notice("certificates", &state.borrow().lang));
            reload_ignoring_cache(ui, state);
        }
        ShellCommand::DevTools => notice(ui, i18n::notice("devtools", &state.borrow().lang)),
        ShellCommand::Back => trail_step(ui, state, false),
        ShellCommand::Forward => trail_step(ui, state, true),
        ShellCommand::ZoomReset => set_zoom(ui, state, 0.0),
        ShellCommand::ZoomIn => set_zoom(ui, state, shell::zoom_in(state.borrow().zoom_level)),
        ShellCommand::ZoomOut => set_zoom(ui, state, shell::zoom_out(state.borrow().zoom_level)),
        ShellCommand::Server(index) => select_server(ui, state, index),
        ShellCommand::Minimize => ui.window().set_minimized(true),
        ShellCommand::Close => {
            ui.window()
                .dispatch_event(slint::platform::WindowEvent::CloseRequested);
        }
        ShellCommand::Docs | ShellCommand::Issue | ShellCommand::Learn => {
            if let Some(url) = shell::help_url(command) {
                let _ = opener::open(url);
            }
        }
        ShellCommand::ResetAppData => ask_reset_app_data(ui, state),
    }
}

/// Persist window geometry (logical px). Maximized keeps the last
/// normal size/position so un-maximizing after restart restores it.
fn save_window_geometry(ui: &App, state: &Shared) {
    use slint::winit_030::WinitWindowAccessor;
    if !state.borrow().persist_hosts {
        return;
    }
    let scale = ui.window().scale_factor();
    if scale <= 0.0 {
        return;
    }
    let info = ui.window().with_winit_window(|window| {
        (
            window.is_maximized(),
            window.is_minimized().unwrap_or(false),
            window.outer_position().ok(),
            window.inner_size(),
        )
    });
    let Some((maximized, minimized, position, size)) = info else {
        return;
    };
    if minimized || size.width == 0 || size.height == 0 {
        return;
    }
    let mut st = state.borrow_mut();
    let changed = if maximized {
        let changed = !st.hosts.window_maximized;
        st.hosts.window_maximized = true;
        changed
    } else {
        let w = size.width as f32 / scale;
        let h = size.height as f32 / scale;
        let (x, y) = position
            .map(|pos| (pos.x as f32 / scale, pos.y as f32 / scale))
            .unwrap_or((st.hosts.window_x, st.hosts.window_y));
        let changed = st.hosts.window_maximized
            || (st.hosts.window_w - w).abs() > 1.0
            || (st.hosts.window_h - h).abs() > 1.0
            || (st.hosts.window_x - x).abs() > 1.0
            || (st.hosts.window_y - y).abs() > 1.0;
        st.hosts.window_maximized = false;
        st.hosts.window_w = w;
        st.hosts.window_h = h;
        st.hosts.window_x = x;
        st.hosts.window_y = y;
        changed
    };
    if changed {
        st.hosts.save();
    }
}

fn set_zoom(ui: &App, state: &Shared, level: f32) {
    {
        let mut st = state.borrow_mut();
        st.zoom_level = level;
        if st.hosts.zoom_level != level {
            st.hosts.zoom_level = level;
            if st.persist_hosts {
                st.hosts.save();
            }
        }
    }
    apply_zoom(ui, state);
}

/// Electron zoom is `zoomFactor` on top of the monitor scale. Slint has one
/// scale factor, so the window uses `os_scale * 1.2^level`.
fn apply_zoom(ui: &App, state: &Shared) {
    use slint::winit_030::WinitWindowAccessor;
    if state.borrow().os_scale <= 0.0 {
        let current = ui.window().scale_factor();
        if current > 0.0 {
            state.borrow_mut().os_scale = current;
        }
    }
    let os = state.borrow().os_scale;
    if os <= 0.0 {
        return;
    }
    let scale = os * shell::zoom_factor(state.borrow().zoom_level);
    let _ =
        ui.window()
            .dispatch_event_with_result(slint::platform::WindowEvent::ScaleFactorChanged {
                scale_factor: scale,
            });
    let Some(physical) = ui.window().with_winit_window(|window| window.inner_size()) else {
        return;
    };
    if physical.width == 0 || physical.height == 0 {
        return;
    }
    let _ = ui
        .window()
        .dispatch_event_with_result(slint::platform::WindowEvent::Resized {
            size: slint::LogicalSize::new(
                physical.width as f32 / scale,
                physical.height as f32 / scale,
            ),
        });
}

fn trail_step(ui: &App, state: &Shared, forward: bool) {
    let target = {
        let mut st = state.borrow_mut();
        let mut found = None;
        loop {
            let step = if forward {
                st.trail.forward()
            } else {
                st.trail.back()
            };
            let Some(id) = step else {
                break;
            };
            if id.is_empty() || st.rooms.iter().any(|room| room.id == id) {
                found = Some(id);
                break;
            }
        }
        found
    };
    let Some(id) = target else {
        return;
    };
    state.borrow_mut().nav_silent = true;
    if id.is_empty() {
        go_home(ui, state);
        if state.borrow().loaded {
            ui.set_screen("main".into());
        }
    } else {
        open_room(ui, state, id);
    }
    state.borrow_mut().nav_silent = false;
}

fn reorder_server(ui: &App, state: &Shared, from: usize, y: f32) {
    let count = state.borrow().hosts.hosts.len();
    let to = shell::drop_index(y, count);
    if from >= count {
        return;
    }
    {
        let mut st = state.borrow_mut();
        st.hosts.reorder(from, to);
        if st.persist_hosts {
            st.hosts.save();
        }
    }
    view::servers(ui, state);
    select_server(ui, state, to);
}

fn reload_ignoring_cache(ui: &App, state: &Shared) {
    {
        let mut st = state.borrow_mut();
        st.avatars.clear();
        st.images.clear();
        st.forced_images.clear();
        st.sound_cache.clear();
    }
    reload(ui, state);
    view::fetch_avatars(state);
    view::servers(ui, state);
}

fn ask_reset_app_data(ui: &App, state: &Shared) {
    let lang = state.borrow().lang.clone();
    show_modal(
        ui,
        state,
        "reset-app",
        &i18n::shell(&lang, "shell.reset-title").unwrap_or_default(),
        &i18n::shell(&lang, "shell.reset-message").unwrap_or_default(),
        &i18n::shell(&lang, "shell.reset-yes").unwrap_or_default(),
        &i18n::shell(&lang, "shell.reset-cancel").unwrap_or_default(),
        true,
        false,
        "",
    );
}

fn reset_app_data(ui: &App, state: &Shared) {
    away::reset();
    record::cancel(ui, state);
    record::stop_playback(ui, state);
    bcast::close(ui, state);
    popup::close(ui, state);
    upload::reset(ui, state);
    if let Some(session) = state.borrow_mut().session.take() {
        session.shutdown();
    }
    hosts::reset_stored_app_data();
    {
        let mut st = state.borrow_mut();
        st.hosts = hosts::Book::default();
        st.server.clear();
        st.emoji_recent.clear();
        st.emoji_tone = 0;
        st.zoom_level = 0.0;
        st.clear_user_caches();
        let lang = i18n::DEFAULT_LANGUAGE.to_string();
        st.user_language = lang.clone();
        st.lang = lang;
        st.login_lang_picked = false;
    }
    state.borrow_mut().presence_plan = None;
    presence_sched::save(None);
    configure_api(state);
    ui.set_presence_open(false);
    apply_zoom(ui, state);
    let lang = state.borrow().lang.clone();
    ui.global::<T>().set_lang(lang.into());
    ui.invoke_clear_composer();
    ui.set_lightbox_open(false);
    ui.set_editing(false);
    ui.set_reply_open(false);
    ui.set_receipt_open(false);
    ui.set_snippet_open(false);
    ui.set_popover_open(false);
    ui.set_emoji_open(false);
    ui.set_modal_open(false);
    ui.set_searching(false);
    ui.set_password_field("".into());
    ui.set_username_field("".into());
    ui.set_room_open(false);
    ui.set_flex_open(false);
    ui.set_add_phase("idle".into());
    ui.set_add_failure("".into());
    ui.set_add_url("".into());
    ui.set_screen("add-server".into());
    view::servers(ui, state);
    present::refresh_words(ui);
}

/// Select all in the composer. A plain field keeps Ctrl+A, and a preedit is left alone.
fn menu_select_all(ui: &App) -> bool {
    if ui.global::<InputFocus>().get_composing() {
        return true;
    }
    if current_focus(ui) == paste::FocusOwner::Field {
        return false;
    }
    if ui.get_screen().as_str() == "main" && ui.get_room_open() {
        let len = ui.get_composer_text().len() as i32;
        ui.invoke_select_composer(0, len);
        ui.invoke_focus_composer();
        return true;
    }
    false
}

fn reload(ui: &App, state: &Shared) {
    let _ = ui;
    let Some(session) = session(state) else {
        return;
    };
    background(
        move || session.rooms().ok(),
        |ui, state, rooms| {
            if let Some(rooms) = rooms {
                let rooms = adopt_rooms(state, rooms);
                state.borrow_mut().rooms = rooms;
            }
            view::sidebar(ui, state);
            let id = state.borrow().selected.clone();
            if !id.is_empty() {
                state.borrow_mut().kept.force_reload();
                open_room(ui, state, id);
            }
        },
    );
}

fn poll(ui: &App, state: &Shared) {
    refresh_login_services(ui, state);
    let Some(session) = session(state) else {
        return;
    };
    // Idle `stop` fires with no keyup. 0.74.3 does not also emit on window close.
    let notices = state
        .borrow_mut()
        .typing_out
        .tick(std::time::Instant::now());
    publish_typing(state, notices);
    let events = session.poll();
    if events.is_empty() {
        return;
    }
    let mut refresh = false;
    let mut reconnected = false;
    let mut changed = false;
    let mut arrived = false;
    let mut typing = false;
    let mut sidebar_dirty = false;
    let mut presence_dirty = false;
    let mut me_dirty = false;
    let mut notices = Vec::new();
    let mut audios = Vec::new();
    let mut subs = Vec::new();
    let mut otr_events = Vec::new();
    let mut webrtc_frames = Vec::new();
    let mut flex_dirty = false;
    let mut drop_edit = false;
    let mut emoji_dirty = false;
    let mut sounds_dirty = false;
    let mut avatar_names: Vec<String> = Vec::new();
    let mut emoji_events = Vec::new();
    let mut disconnected = Vec::new();
    let mut login_failed: Option<String> = None;
    // `on_progress` / `on_app_stream` borrow `state` themselves. `st` below is
    // already `borrow_mut`, so calling them in the match panics. They run
    // after the loop, in the order the events arrived.
    enum AdminLive {
        Import(Value),
        App { event: String, payload: Value },
    }
    let mut admin_live: Vec<AdminLive> = Vec::new();
    for event in events {
        let mut st = state.borrow_mut();
        match event {
            LiveEvent::RoomsChanged => refresh = true,
            LiveEvent::Notification(notice) => notices.push(notice),
            LiveEvent::Audio(notice) => audios.push(notice),
            LiveEvent::Otr(event) => otr_events.push(event),
            LiveEvent::WebRtc(frame) => webrtc_frames.push(frame),
            LiveEvent::Subscription(change) => subs.push(change),
            LiveEvent::Disconnected(reason) => disconnected.push(reason),
            LiveEvent::LoginFailed(reason) => login_failed = Some(reason),
            LiveEvent::Reconnected => reconnected = true,
            LiveEvent::Presence(update) => {
                let mine = st.my_username();
                let mut ids = std::mem::take(&mut st.presence_ids);
                let mut presence = std::mem::take(&mut st.presence);
                let mut offsets = std::mem::take(&mut st.presence_offset);
                zocket_protocol::apply_presence(&mut ids, &mut presence, &mut offsets, &update);
                st.presence_ids = ids;
                st.presence = presence;
                st.presence_offset = offsets;
                let name = st.presence_ids.get(&update.id).cloned().unwrap_or_default();
                if !name.is_empty() && name == mine {
                    let status = st
                        .presence
                        .get(&name)
                        .cloned()
                        .unwrap_or_else(|| "offline".into());
                    if let Some(obj) = st.me.as_object_mut() {
                        obj.insert("status".into(), json!(status));
                    }
                    me_dirty = true;
                }
                presence_dirty = true;
            }
            LiveEvent::Message(mut message) => {
                note_translation(&mut st, &message);
                let command = message.kind == "command";
                if !command {
                    if let Some(room) = st.rooms.iter_mut().find(|room| room.id == message.room_id)
                    {
                        zocket_protocol::note_message(room, &message.ts, &message.text);
                        sidebar_dirty = true;
                    }
                }
                let id = message.id.clone();
                let room_id = message.room_id.clone();
                let in_room = room_id == st.selected;
                let previous = st
                    .messages
                    .iter()
                    .find(|item| item.id == message.id)
                    .map(|item| item.raw.clone())
                    .or_else(|| {
                        st.flex_messages
                            .iter()
                            .find(|item| item.id == message.id)
                            .map(|item| item.raw.clone())
                    })
                    .or_else(|| {
                        st.kept.window(&room_id).and_then(|window| {
                            window
                                .messages
                                .iter()
                                .find(|item| item.id == message.id)
                                .map(|item| item.raw.clone())
                        })
                    });
                {
                    // Edited only when editedAt actually changed;
                    // reaction updates reuse the same message event.
                    let edited = previous.as_ref().is_some_and(|old| {
                        old.get("editedAt") != message.raw.get("editedAt")
                            && message.raw.get("editedAt").is_some()
                    });
                    let room_name = st.rooms.iter().find(|r| r.id == message.room_id).map(|r| r.name.clone()).unwrap_or_default();
                    extapi::publish_message_event(&message, &room_name, edited);
                }
                if let Some(previous) = previous.as_ref() {
                    zocket_protocol::keep_local_url_state(previous, &mut message.raw);
                    zocket_protocol::keep_local_attachment_state(previous, &mut message.raw);
                }
                if in_room && keep_live_message(st.history_next, &message.kind) {
                    let inserted =
                        zocket_protocol::upsert_message(&mut st.messages, message.clone());
                    changed = true;
                    if inserted {
                        arrived = true;
                    }
                } else if !in_room {
                    if let Some(window) = st.kept.window_mut(&room_id) {
                        if keep_live_message(window.history_next, &message.kind) {
                            let inserted = zocket_protocol::upsert_message(
                                &mut window.messages,
                                message.clone(),
                            );
                            if inserted && !matches!(window.scroll, kept::RoomScroll::Bottom) {
                                window.history_unseen = true;
                            }
                        }
                    }
                    refresh = true;
                }
                if let Some(existing) = st.flex_messages.iter_mut().find(|item| item.id == id) {
                    *existing = message;
                    flex_dirty = true;
                }
            }
            LiveEvent::Deleted(room, id) => {
                extapi::publish_deleted(&room, &id);
                if room == st.selected {
                    if zocket_protocol::remove_message(&mut st.messages, &id) {
                        changed = true;
                        if st.editing.as_deref() == Some(id.as_str()) {
                            drop_edit = true;
                        }
                    }
                } else if let Some(window) = st.kept.window_mut(&room) {
                    zocket_protocol::remove_message(&mut window.messages, &id);
                }
                if zocket_protocol::remove_message(&mut st.flex_messages, &id) {
                    flex_dirty = true;
                }
            }
            LiveEvent::DeletedBulk(bulk) => {
                if bulk.room_id == st.selected {
                    let removed = zocket_protocol::remove_bulk(&mut st.messages, &bulk);
                    if !removed.is_empty() {
                        changed = true;
                        if st
                            .editing
                            .as_ref()
                            .is_some_and(|id| removed.iter().any(|gone| gone == id))
                        {
                            drop_edit = true;
                        }
                    }
                    let flex_removed = zocket_protocol::remove_bulk(&mut st.flex_messages, &bulk);
                    if !flex_removed.is_empty() {
                        flex_dirty = true;
                    }
                } else if let Some(window) = st.kept.window_mut(&bulk.room_id) {
                    zocket_protocol::remove_bulk(&mut window.messages, &bulk);
                }
            }
            LiveEvent::Logged(notice) => match notice {
                zocket_protocol::LoggedNotice::UpdateAvatar(username) => {
                    st.avatars.remove(&username);
                    avatar_names.push(username);
                }
                other => emoji_events.push(other),
            },
            LiveEvent::ImportProgress(progress) => {
                admin_live.push(AdminLive::Import(progress));
            }
            LiveEvent::AppStream { event, payload } => {
                admin_live.push(AdminLive::App { event, payload });
            }
            LiveEvent::CustomSound(change) => {
                let id = change.id().to_string();
                zocket_protocol::apply_sound_change(&mut st.audio_assets, change);
                st.sound_cache
                    .retain(|path, _| !sound_cache_matches(path, &id));
                sounds_dirty = true;
            }
            LiveEvent::Typing(room, user, on) => {
                let mine = shown_name(
                    st.setting_bool("UI_Use_Real_Name", false),
                    &st.my_username(),
                    &st.my_real_name(),
                );
                if room == st.selected && !is_own_typing(&mine, &user) {
                    st.typing.retain(|u| u != &user);
                    if on {
                        st.typing.push(user);
                    }
                    typing = true;
                }
            }
        }
    }
    for reason in disconnected {
        if !matches!(ui.get_screen().as_str(), "login" | "add-server") {
            notice(ui, format!("Disconnected: {reason}"));
        }
    }
    if let Some(reason) = login_failed {
        if ui.get_screen().as_str() != "login" {
            let server = state.borrow().server.clone();
            let ended = {
                let mut st = state.borrow_mut();
                st.hosts.clear_token(&server);
                if st.persist_hosts {
                    st.hosts.save();
                }
                st.session.take()
            };
            if let Some(ended) = ended {
                ended.shutdown();
            }
            ui.set_screen("login".into());
            notice(ui, reason);
            return;
        }
    }
    for event in admin_live {
        match event {
            AdminLive::Import(progress) => admin_extra::on_progress(ui, state, &progress),
            AdminLive::App { event, payload } => {
                admin_extra::on_app_stream(ui, state, &event, &payload);
            }
        }
    }
    for notice in emoji_events {
        for name in zocket_protocol::emoji_image_bust(&notice) {
            emoji::drop_custom_image(&name);
        }
        if state.borrow().emoji_custom_ready {
            emoji::apply_logged_emoji(&notice);
        }
        emoji_dirty = true;
    }
    if sounds_dirty {
        refresh_sound_surfaces(ui, state);
    }
    if emoji_dirty {
        if ui.get_emoji_open() {
            view::refresh_emoji(ui, state);
        }
        view::messages(ui, state);
        if !state.borrow().flex.is_empty() {
            view::flex(ui, state);
        }
        view::fetch_custom_emoji(state);
    }
    if !avatar_names.is_empty() {
        view::messages(ui, state);
        view::sidebar(ui, state);
        view::header(ui, state);
        view::me(ui, state);
        if !state.borrow().flex.is_empty() {
            view::flex(ui, state);
        }
        view::fetch_avatars(state);
    }
    if drop_edit {
        leave_edit(ui, state);
    }
    let mut read_open = false;
    for change in subs {
        if change.action == "removed" {
            if !change.room_id.is_empty() {
                state
                    .borrow_mut()
                    .rooms
                    .retain(|room| room.id != change.room_id);
                sidebar_dirty = true;
            }
            continue;
        }
        if change.room_id.is_empty() {
            refresh = true;
            continue;
        }
        let applied = {
            let mut st = state.borrow_mut();
            let selected = st.selected.clone();
            st.rooms
                .iter_mut()
                .find(|room| room.id == change.room_id)
                .map(|room| {
                    zocket_protocol::apply_subscription(room, &change.doc);
                    let name = room
                        .sub
                        .get("name")
                        .and_then(|value| value.as_str())
                        .unwrap_or("")
                        .to_string();
                    let has_ls = room
                        .sub
                        .get("ls")
                        .is_some_and(|value| !zocket_protocol::ts_string(Some(value)).is_empty());
                    (name, has_ls, room.alert, room.unread, room.id == selected)
                })
        };
        match applied {
            None => refresh = true,
            Some((name, has_ls, alert, unread, selected)) => {
                sidebar_dirty = true;
                if selected
                    && (change.doc.get("autoTranslate").is_some()
                        || change.doc.get("autoTranslateLanguage").is_some())
                {
                    changed = true;
                    if state.borrow().flex == "autotranslate" {
                        flex_dirty = true;
                    }
                }
                present::maybe_new_room(ui, state, &change.room_id, &name, has_ls, alert);
                let holding = view::suppress_auto_read(
                    state.borrow().unread_hold.as_deref(),
                    &change.room_id,
                );
                if selected && !holding && present::window_focused(ui) && (alert || unread > 0) {
                    read_open = true;
                }
            }
        }
    }
    if read_open {
        let id = state.borrow().selected.clone();
        session.mark_read(&id);
        if let Some(room) = state
            .borrow_mut()
            .rooms
            .iter_mut()
            .find(|room| room.id == id)
        {
            mark_room_read(room);
        }
        sidebar_dirty = true;
    }
    if me_dirty {
        view::me(ui, state);
    }
    if presence_dirty {
        sidebar_dirty = true;
        view::header(ui, state);
        if state.borrow().livechat.queue {
            livechat_ui::paint_queue(ui, state);
        }
        let flex = state.borrow().flex.clone();
        if flex == "members-list" || flex == "user-info" {
            view::flex(ui, state);
        }
    }
    if sidebar_dirty {
        view::sidebar(ui, state);
    }
    for notice in &notices {
        present::on_desktop(ui, state, notice);
    }
    for audio in &audios {
        present::on_audio(ui, state, &audio.room_id);
    }
    for event in otr_events {
        otr::on_event(ui, state, event);
    }
    for frame in webrtc_frames {
        call::on_frame(ui, state, frame);
    }
    otr::tick(ui, state);
    call::tick(ui, state);
    record::tick(ui, state);
    if refresh {
        background(
            move || session.rooms().ok(),
            |ui, state, rooms| {
                let Some(mut rooms) = rooms else { return };
                rooms = adopt_rooms(state, rooms);
                let selected = state.borrow().selected.clone();
                for room in rooms.iter_mut().filter(|room| room.id == selected) {
                    room.unread = 0;
                    room.alert = false;
                }
                state.borrow_mut().rooms = rooms;
                view::sidebar(ui, state);
            },
        );
    }
    if flex_dirty && !state.borrow().flex.is_empty() {
        view::flex(ui, state);
    }
    if changed {
        // Only follow while still pinned: at-bottom slack alone let a
        // startup stream event yank back a small first wheel-up and
        // re-pin, reading as the wheel being ignored.
        let follow = ui.invoke_is_pinned_bottom() && ui.invoke_is_at_bottom();
        {
            let mut st = state.borrow_mut();
            if follow {
                st.history_unseen = false;
            } else if arrived {
                st.history_unseen = true;
            }
        }
        view::messages(ui, state);
        view::fetch_avatars(state);
        view::fetch_images(state);
        if follow {
            ui.invoke_scroll_to_end();
            schedule_scroll(ui, state);
        }
    }
    if typing {
        view::typing(ui, state);
    }
    if reconnected {
        load_missed(ui, state);
    }
}

pub fn schedule_scroll(ui: &App, state: &Shared) {
    // Repeated: a tall row's height settles after the first layout pass,
    // and a single early scroll stops partway through a multi-line
    // message. The last pass covers a many-line-break final message
    // whose row is only measured once it is instantiated. Each pass
    // stands down once the user scrolls away from the bottom: the
    // timers used to yank the list back down for 700ms after opening a
    // room, which read as scrolling being broken.
    let gen = {
        let mut st = state.borrow_mut();
        st.scroll_gen = st.scroll_gen.wrapping_add(1);
        st.scroll_gen
    };
    for delay in [60, 300, 700] {
        let weak = ui.as_weak();
        let state = state.clone();
        slint::Timer::single_shot(std::time::Duration::from_millis(delay), move || {
            if state.borrow().scroll_gen != gen {
                return;
            }
            if let Some(ui) = weak.upgrade() {
                // Pinned alone is not enough: if the user already
                // wheeled up after jump-to-recent, the list is off
                // the bottom and this pass must not yank it back.
                if ui.invoke_is_pinned_bottom() && ui.invoke_is_at_bottom() {
                    ui.invoke_scroll_to_end();
                }
            }
        });
    }
}

/// Own-send variant: a tall message's row height settles late, and the
/// at-bottom guard in `schedule_scroll` then refuses every pass, leaving
/// the view partway through the new message. Force each pass unless the
/// user scrolls up (which bumps scroll_gen and cancels the rest).
pub fn schedule_scroll_force(ui: &App, state: &Shared) {
    let gen = {
        let mut st = state.borrow_mut();
        st.scroll_gen = st.scroll_gen.wrapping_add(1);
        st.scroll_gen
    };
    for delay in [60, 300, 700, 1200] {
        let weak = ui.as_weak();
        let state = state.clone();
        slint::Timer::single_shot(std::time::Duration::from_millis(delay), move || {
            if state.borrow().scroll_gen != gen {
                return;
            }
            if let Some(ui) = weak.upgrade() {
                ui.invoke_scroll_to_end();
            }
        });
    }
}

/// Re-apply the pre-prepend anchor after the list has finished laying out.
fn schedule_release(ui: &App) {
    let weak = ui.as_weak();
    slint::Timer::single_shot(std::time::Duration::from_millis(200), move || {
        if let Some(ui) = weak.upgrade() {
            ui.invoke_release_history_hold();
        }
    });
}

fn channel_rule(state: &Shared) -> (bool, String) {
    let st = state.borrow();
    (
        st.setting_bool("UI_Allow_room_names_with_special_chars", false),
        st.setting_str("UTF8_Names_Validation", "[0-9a-zA-Z-_.]+"),
    )
}

fn refresh_create_flags(ui: &App, state: &Shared) {
    let (allow, rule) = channel_rule(state);
    let raw = ui.get_create_name().to_string();
    let parsed = zocket_protocol::channel_name(&raw, allow, &rule);
    let (lang, exists, busy, tokenpass, token_count) = {
        let st = state.borrow();
        (
            st.lang.clone(),
            st.create.exists,
            st.create.busy,
            !st.setting_str("API_Tokenpass_URL", "").is_empty(),
            st.create.tokens.len(),
        )
    };
    let error = if !parsed.valid {
        i18n::plain(&i18n::tf(
            &lang,
            "Invalid_room_name",
            &[("name", raw.trim())],
        ))
    } else if exists == Some(true) {
        i18n::t(&lang, "Channel_already_exist_static")
    } else {
        String::new()
    };
    let hint = if !allow && parsed.valid && !parsed.value.is_empty() && parsed.value != raw {
        parsed.value.clone()
    } else {
        String::new()
    };
    let named = if allow {
        !raw.trim().is_empty()
    } else {
        !parsed.value.is_empty()
    };
    let blocked = zocket_protocol::tokenpass_blocks_create(
        tokenpass,
        ui.get_create_private(),
        ui.get_create_tokens_on(),
        token_count,
    );
    ui.set_create_error(error.into());
    ui.set_create_hint(hint.into());
    ui.set_create_busy(busy);
    ui.set_create_enabled(parsed.valid && named && exists == Some(false) && !busy && !blocked);
}

fn open_create(ui: &App, state: &Shared) {
    ui.set_popover_open(false);
    ui.set_emoji_open(false);
    let (can_private, can_public, encrypted) = {
        let st = state.borrow();
        (
            st.can("create-p"),
            st.can("create-c"),
            st.setting_bool("E2E_Enable", false),
        )
    };
    {
        let mut st = state.borrow_mut();
        st.create.members.clear();
        st.create.suggestions.clear();
        st.create.tokens.clear();
        st.create.exists = None;
        st.create.busy = false;
        st.create.name_gen += 1;
        st.create.user_gen += 1;
    }
    ui.set_create_private(can_private);
    ui.set_create_can_toggle(can_private && can_public);
    ui.set_create_read_only(false);
    ui.set_create_broadcast(false);
    ui.set_create_encrypted(false);
    ui.set_create_show_encrypted(encrypted);
    ui.set_create_tokens_on(false);
    ui.set_create_require_all(true);
    ui.set_create_token_draft("".into());
    ui.set_create_balance_draft("".into());
    ui.set_create_name("".into());
    ui.set_create_user_query("".into());
    ui.set_create_error("".into());
    ui.set_create_hint("".into());
    ui.set_create_enabled(false);
    ui.set_create_busy(false);
    ui.set_screen("create".into());
    view::create_form(ui, state);
}

struct NameStatus {
    gen: u64,
    exists: Result<bool, String>,
}

fn create_name_edited(ui: &App, state: &Shared, text: String) {
    let gen = {
        let mut st = state.borrow_mut();
        st.create.exists = None;
        st.create.name_gen += 1;
        st.create.name_gen
    };
    refresh_create_flags(ui, state);
    let (allow, rule) = channel_rule(state);
    let parsed = zocket_protocol::channel_name(&text, allow, &rule);
    let name = if allow {
        text.trim().to_string()
    } else {
        parsed.value
    };
    if !parsed.valid || name.is_empty() {
        return;
    }
    let Some(session) = session(state) else {
        return;
    };
    let weak = ui.as_weak();
    let shared = state.clone();
    slint::Timer::single_shot(std::time::Duration::from_millis(1000), move || {
        if weak.upgrade().is_none() || shared.borrow().create.name_gen != gen {
            return;
        }
        background(
            move || NameStatus {
                gen,
                exists: session
                    .room_name_exists(&name)
                    .map_err(|err| err.to_string()),
            },
            finish_name_check,
        );
    });
}

fn finish_name_check(ui: &App, state: &Shared, status: NameStatus) {
    if state.borrow().create.name_gen != status.gen {
        return;
    }
    match status.exists {
        Ok(exists) => state.borrow_mut().create.exists = Some(exists),
        Err(err) => {
            state.borrow_mut().create.exists = None;
            notice(ui, err);
        }
    }
    refresh_create_flags(ui, state);
}

struct UserSuggest {
    gen: u64,
    users: Result<Vec<Value>, String>,
}

fn create_user_edited(ui: &App, state: &Shared, text: String) {
    let gen = {
        let mut st = state.borrow_mut();
        st.create.user_gen += 1;
        if text.trim().is_empty() {
            st.create.suggestions.clear();
        }
        st.create.user_gen
    };
    if text.trim().is_empty() {
        view::create_form(ui, state);
        return;
    }
    let weak = ui.as_weak();
    let shared = state.clone();
    slint::Timer::single_shot(std::time::Duration::from_millis(300), move || {
        if weak.upgrade().is_none() || shared.borrow().create.user_gen != gen {
            return;
        }
        let Some(session) = session(&shared) else {
            return;
        };
        let exceptions = {
            let st = shared.borrow();
            let mut names = vec![st.my_username()];
            names.extend(st.create.members.iter().filter_map(|user| {
                user.get("username")
                    .and_then(|v| v.as_str())
                    .map(str::to_string)
            }));
            names
        };
        let term = text;
        background(
            move || UserSuggest {
                gen,
                users: session
                    .user_autocomplete(&term, &exceptions)
                    .map_err(|err| err.to_string()),
            },
            finish_suggest,
        );
    });
}

fn finish_suggest(ui: &App, state: &Shared, suggest: UserSuggest) {
    if state.borrow().create.user_gen != suggest.gen {
        return;
    }
    match suggest.users {
        Ok(users) => state.borrow_mut().create.suggestions = users,
        Err(err) => {
            state.borrow_mut().create.suggestions.clear();
            notice(ui, err);
        }
    }
    view::create_form(ui, state);
    view::fetch_avatars(state);
}

fn create_pick(ui: &App, state: &Shared, username: String) {
    let chosen = state
        .borrow()
        .create
        .suggestions
        .iter()
        .find(|user| user.get("username").and_then(|v| v.as_str()) == Some(username.as_str()))
        .cloned();
    let Some(user) = chosen else {
        return;
    };
    {
        let mut st = state.borrow_mut();
        let already = st.create.members.iter().any(|member| {
            member.get("username").and_then(|v| v.as_str()) == Some(username.as_str())
        });
        if !already {
            st.create.members.push(user);
        }
        st.create.suggestions.clear();
        st.create.user_gen += 1;
    }
    ui.set_create_user_query("".into());
    view::create_form(ui, state);
    view::fetch_avatars(state);
}

fn create_remove(ui: &App, state: &Shared, username: String) {
    state.borrow_mut().create.members.retain(|member| {
        member.get("username").and_then(|v| v.as_str()) != Some(username.as_str())
    });
    view::create_form(ui, state);
}

fn create_add_token(ui: &App, state: &Shared, token: String, balance: String) {
    if !zocket_protocol::token_add_ready(&token, &balance) {
        return;
    }
    zocket_protocol::upsert_token(&mut state.borrow_mut().create.tokens, &token, &balance);
    view::create_form(ui, state);
    refresh_create_flags(ui, state);
}

fn create_remove_token(ui: &App, state: &Shared, token: String) {
    state
        .borrow_mut()
        .create
        .tokens
        .retain(|need| need.token != token);
    view::create_form(ui, state);
    refresh_create_flags(ui, state);
}

struct CreatedRoom {
    result: Result<Value, String>,
    rooms: Option<Vec<Room>>,
}

fn create_submit(ui: &App, state: &Shared) {
    refresh_create_flags(ui, state);
    if !ui.get_create_enabled() || state.borrow().create.busy {
        return;
    }
    let (allow, rule) = channel_rule(state);
    let raw = ui.get_create_name().to_string();
    let parsed = zocket_protocol::channel_name(&raw, allow, &rule);
    let name = if allow {
        raw.trim().to_string()
    } else {
        parsed.value
    };
    if name.is_empty() || !parsed.valid {
        return;
    }
    let private = ui.get_create_private();
    let broadcast = ui.get_create_broadcast();
    let read_only = broadcast || ui.get_create_read_only();
    let encrypted = ui.get_create_encrypted() && private && !broadcast;
    let extra = {
        let st = state.borrow();
        RoomExtras {
            broadcast,
            encrypted,
            tokenpass: zocket_protocol::tokenpass_rule(
                !st.setting_str("API_Tokenpass_URL", "").is_empty(),
                private,
                ui.get_create_tokens_on(),
                ui.get_create_require_all(),
                &st.create.tokens,
            ),
        }
    };
    let members: Vec<String> = state
        .borrow()
        .create
        .members
        .iter()
        .filter_map(|member| {
            member
                .get("username")
                .and_then(|v| v.as_str())
                .map(str::to_string)
        })
        .collect();
    let Some(session) = session(state) else {
        return;
    };
    state.borrow_mut().create.busy = true;
    refresh_create_flags(ui, state);
    background(
        move || CreatedRoom {
            result: session
                .create_room(private, &name, &members, read_only, &extra)
                .map_err(|err| err.to_string()),
            rooms: session.rooms().ok(),
        },
        finish_create,
    );
}

fn finish_create(ui: &App, state: &Shared, created: CreatedRoom) {
    state.borrow_mut().create.busy = false;
    let value = match created.result {
        Ok(value) => value,
        Err(err) => {
            let lang = state.borrow().lang.clone();
            let lower = err.to_lowercase();
            let text = if lower.contains("exist") {
                state.borrow_mut().create.exists = Some(true);
                i18n::t(&lang, "Channel_already_exist_static")
            } else if lower.contains("valid") || lower.contains("invalid") {
                i18n::plain(&i18n::tf(
                    &lang,
                    "Invalid_room_name",
                    &[("name", &ui.get_create_name())],
                ))
            } else {
                err
            };
            ui.set_create_error(text.into());
            ui.set_create_enabled(false);
            ui.set_create_busy(false);
            return;
        }
    };
    if let Some(rooms) = created.rooms {
        let rooms = adopt_rooms(state, rooms);
        state.borrow_mut().rooms = rooms;
    }
    let rid = value
        .get("rid")
        .or_else(|| value.get("_id"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let name = value
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    view::sidebar(ui, state);
    let id = state
        .borrow()
        .rooms
        .iter()
        .find(|room| room.id == rid || (!name.is_empty() && room.name == name))
        .map(|room| room.id.clone());
    if let Some(id) = id {
        open_room(ui, state, id);
    } else {
        ui.set_screen("main".into());
        ui.set_create_busy(false);
    }
}

fn open_directory(ui: &App, state: &Shared) {
    // Panel manager: directory replaces any open flex panel.
    state.borrow_mut().panel_return.clear();
    if !state.borrow().flex.is_empty() {
        close_flex_tab(ui, state);
    }
    ui.set_popover_open(false);
    ui.set_emoji_open(false);
    let default = state
        .borrow()
        .setting_str("Accounts_Directory_DefaultView", "channels");
    let kind = if default == "users" {
        "users"
    } else {
        "channels"
    };
    {
        let mut st = state.borrow_mut();
        st.directory.kind = kind.into();
        st.directory.query.clear();
        st.directory.sort = if kind == "users" {
            "name".into()
        } else {
            "usersCount".into()
        };
        st.directory.direction = if kind == "users" {
            "asc".into()
        } else {
            "desc".into()
        };
        st.directory.page = 0;
        st.directory.total = 0;
        st.directory.rows.clear();
        st.directory.loading = true;
        st.directory.gen += 1;
    }
    ui.set_directory_query("".into());
    ui.set_screen("directory".into());
    view::directory(ui, state);
    load_directory(state, false);
}

fn directory_tab(ui: &App, state: &Shared, kind: String) {
    if kind != "channels" && kind != "users" {
        return;
    }
    {
        let mut st = state.borrow_mut();
        st.directory.kind = kind.clone();
        st.directory.query.clear();
        if kind == "users" {
            st.directory.sort = "name".into();
            st.directory.direction = "asc".into();
        } else {
            st.directory.sort = "usersCount".into();
            st.directory.direction = "desc".into();
        }
        st.directory.page = 0;
        st.directory.total = 0;
        st.directory.rows.clear();
        st.directory.loading = true;
        st.directory.gen += 1;
    }
    ui.set_directory_query("".into());
    view::directory(ui, state);
    load_directory(state, false);
}

fn directory_sort(ui: &App, state: &Shared, field: String) {
    {
        let mut st = state.borrow_mut();
        if st.directory.sort == field {
            st.directory.direction = if st.directory.direction == "asc" {
                "desc".into()
            } else {
                "asc".into()
            };
        } else {
            st.directory.sort = field;
            st.directory.direction = "asc".into();
        }
        st.directory.page = 0;
        st.directory.rows.clear();
        st.directory.loading = true;
        st.directory.gen += 1;
    }
    view::directory(ui, state);
    load_directory(state, false);
}

fn directory_query(ui: &App, state: &Shared, text: String) {
    let gen = {
        let mut st = state.borrow_mut();
        st.directory.query = text;
        st.directory.direction = "asc".into();
        st.directory.page = 0;
        st.directory.rows.clear();
        st.directory.total = 0;
        st.directory.loading = true;
        st.directory.gen += 1;
        st.directory.gen
    };
    view::directory(ui, state);
    let weak = ui.as_weak();
    let shared = state.clone();
    slint::Timer::single_shot(std::time::Duration::from_millis(300), move || {
        if weak.upgrade().is_none() || shared.borrow().directory.gen != gen {
            return;
        }
        load_directory(&shared, false);
    });
}

fn directory_more(ui: &App, state: &Shared) {
    {
        let mut st = state.borrow_mut();
        if st.directory.loading || st.directory.rows.len() as i64 >= st.directory.total {
            return;
        }
        st.directory.page += 1;
        st.directory.loading = true;
        st.directory.gen += 1;
    }
    view::directory(ui, state);
    load_directory(state, true);
}

struct DirectoryLoaded {
    gen: u64,
    append: bool,
    page: Result<BrowsePage, String>,
}

fn load_directory(state: &Shared, append: bool) {
    let (query, gen) = {
        let st = state.borrow();
        (
            BrowseQuery {
                text: st.directory.query.clone(),
                kind: st.directory.kind.clone(),
                sort_by: st.directory.sort.clone(),
                sort_direction: st.directory.direction.clone(),
                page: st.directory.page,
                limit: 50,
            },
            st.directory.gen,
        )
    };
    let Some(session) = session(state) else {
        return;
    };
    background(
        move || DirectoryLoaded {
            gen,
            append,
            page: session
                .browse_channels(&query)
                .map_err(|err| err.to_string()),
        },
        finish_directory,
    );
}

fn finish_directory(ui: &App, state: &Shared, loaded: DirectoryLoaded) {
    if state.borrow().directory.gen != loaded.gen {
        return;
    }
    let error = match loaded.page {
        Ok(page) => {
            let mut st = state.borrow_mut();
            st.directory.loading = false;
            st.directory.total = page.total;
            if loaded.append {
                st.directory.rows.extend(page.results);
            } else {
                st.directory.rows = page.results;
            }
            None
        }
        Err(err) => {
            state.borrow_mut().directory.loading = false;
            Some(err)
        }
    };
    view::directory(ui, state);
    view::fetch_avatars(state);
    if let Some(err) = error {
        notice(ui, err);
    }
}

fn directory_open(ui: &App, state: &Shared, key: String) {
    if state.borrow().directory.kind == "users" {
        open_person(ui, state, key);
    } else {
        open_listed_channel(ui, state, key);
    }
}

fn open_listed_channel(ui: &App, state: &Shared, name: String) {
    let existing = state.borrow().rooms.iter().find_map(|room| {
        let same = room.kind == "c"
            && (room.name == name
                || room.sub.get("name").and_then(|v| v.as_str()) == Some(name.as_str())
                || room.sub.get("fname").and_then(|v| v.as_str()) == Some(name.as_str()));
        same.then(|| room.id.clone())
    });
    if let Some(id) = existing {
        open_room(ui, state, id);
        return;
    }
    let Some(session) = session(state) else {
        return;
    };
    background(
        move || {
            let room = session
                .room_by_type_and_name("c", &name)
                .map_err(|err| err.to_string())?;
            let rid = room
                .get("_id")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            if rid.is_empty() {
                return Err("Invalid room".to_string());
            }
            session.join_room(&rid).map_err(|err| err.to_string())?;
            let rooms = session.rooms().map_err(|err| err.to_string())?;
            Ok((rid, rooms))
        },
        finish_open_room,
    );
}

fn open_spotlight(ui: &App, state: &Shared) {
    if matches!(ui.get_screen().as_str(), "login" | "add-server") {
        return;
    }
    if !ui.get_searching() {
        ui.set_search_text("".into());
        let mut st = state.borrow_mut();
        st.filter.clear();
        st.spotlight_body = Value::Null;
        st.spotlight_query.clear();
        st.spotlight_key.clear();
    }
    ui.set_searching(true);
    ui.set_search_focus(ui.get_search_focus() + 1);
    schedule_spotlight(ui, state);
}

fn close_search(ui: &App, state: &Shared, focus_composer: bool) {
    {
        let mut st = state.borrow_mut();
        st.filter.clear();
        st.spotlight.clear();
        st.spotlight_body = Value::Null;
        st.spotlight_query.clear();
        st.spotlight_gen = st.spotlight_gen.wrapping_add(1);
        st.spotlight_loading = false;
        st.spotlight_key.clear();
        st.spotlight_index = 0;
    }
    ui.set_searching(false);
    ui.set_search_text("".into());
    ui.set_search_empty("".into());
    view::sidebar(ui, state);
    if focus_composer && ui.get_room_open() {
        ui.invoke_focus_composer();
    }
}

fn move_spotlight(ui: &App, state: &Shared, delta: i32) {
    let len = state.borrow().spotlight.len();
    if len == 0 {
        return;
    }
    let next = (state.borrow().spotlight_index as i32 + delta).rem_euclid(len as i32) as usize;
    let key = state.borrow().spotlight[next].key();
    {
        let mut st = state.borrow_mut();
        st.spotlight_index = next;
        st.spotlight_key = key;
    }
    view::sidebar(ui, state);
}

fn schedule_spotlight(ui: &App, state: &Shared) {
    let gen = {
        let mut st = state.borrow_mut();
        let local = local_hits(&st, ui);
        st.spotlight_gen = st.spotlight_gen.wrapping_add(1);
        st.spotlight_loading = local.is_empty();
        st.spotlight_gen
    };
    view::sidebar(ui, state);
    let weak = ui.as_weak();
    let shared = state.clone();
    slint::Timer::single_shot(std::time::Duration::from_millis(500), move || {
        let Some(ui) = weak.upgrade() else {
            return;
        };
        if shared.borrow().spotlight_gen != gen || !ui.get_searching() {
            return;
        }
        let (local_len, scope, me, names, query) = {
            let st = shared.borrow();
            let local = local_hits(&st, &ui);
            let scope = zocket_protocol::spotlight_scope(&st.filter);
            let me = SpotlightSelf {
                id: st
                    .me
                    .get("_id")
                    .and_then(|value| value.as_str())
                    .unwrap_or("")
                    .to_string(),
                name: st.my_real_name(),
                username: st.my_username(),
            };
            let names = zocket_protocol::spotlight_direct_names(&local);
            (local.len(), scope, me, names, st.filter.clone())
        };
        if local_len >= 20 {
            {
                let mut st = shared.borrow_mut();
                st.spotlight_loading = false;
                st.spotlight_body = Value::Null;
                st.spotlight_query = query;
            }
            view::sidebar(&ui, &shared);
            return;
        }
        let Some(session) = session(&shared) else {
            shared.borrow_mut().spotlight_loading = false;
            view::sidebar(&ui, &shared);
            return;
        };
        background(
            move || SpotlightLoaded {
                gen,
                query,
                body: session
                    .spotlight_sidebar(&scope, &me, &names)
                    .map_err(|err| err.to_string()),
            },
            finish_spotlight,
        );
    });
}

struct SpotlightLoaded {
    gen: u64,
    query: String,
    body: Result<Value, String>,
}

fn finish_spotlight(ui: &App, state: &Shared, loaded: SpotlightLoaded) {
    if state.borrow().spotlight_gen != loaded.gen || state.borrow().filter != loaded.query {
        return;
    }
    {
        let mut st = state.borrow_mut();
        st.spotlight_loading = false;
        if let Ok(body) = loaded.body {
            st.spotlight_body = body;
            st.spotlight_query = loaded.query;
        }
    }
    view::sidebar(ui, state);
    view::fetch_avatars(state);
}

fn local_hits(state: &State, ui: &App) -> Vec<SpotlightHit> {
    let opened = if ui.get_room_open() {
        state.selected.as_str()
    } else {
        ""
    };
    zocket_protocol::local_spotlight(&view::spotlight_subs(state), &state.filter, opened)
}

fn activate_spotlight(ui: &App, state: &Shared, key: String) {
    let hit = state
        .borrow()
        .spotlight
        .iter()
        .find(|hit| hit.key() == key)
        .cloned();
    let Some(hit) = hit else {
        return;
    };
    close_search(ui, state, false);
    match hit.action() {
        SpotlightAction::Open { rid, reopen } => {
            if reopen {
                if let Some(session) = session(state) {
                    session.reopen_room(&rid);
                }
                if let Some(room) = state
                    .borrow_mut()
                    .rooms
                    .iter_mut()
                    .find(|room| room.id == rid)
                {
                    room.open = true;
                    if let Some(obj) = room.sub.as_object_mut() {
                        obj.insert("open".into(), Value::Bool(true));
                    }
                }
            }
            open_room(ui, state, rid);
        }
        SpotlightAction::Direct { username } => open_person(ui, state, username),
        SpotlightAction::Join { rid } => {
            if state.borrow().rooms.iter().any(|room| room.id == rid) {
                open_room(ui, state, rid);
                return;
            }
            let Some(session) = session(state) else {
                return;
            };
            background(
                move || {
                    session.join_room(&rid).map_err(|err| err.to_string())?;
                    let rooms = session.rooms().map_err(|err| err.to_string())?;
                    Ok((rid, rooms))
                },
                finish_open_room,
            );
        }
    }
}

fn ask_mark_all_read(ui: &App, state: &Shared) -> bool {
    let rooms = unread_rooms(state);
    let pref = state.borrow().pref_bool("unreadAlert", true);
    if zocket_protocol::mark_all_read_rids(&rooms, pref).is_empty() {
        return false;
    }
    let lang = state.borrow().lang.clone();
    show_modal(
        ui,
        state,
        "mark-all",
        &i18n::t(&lang, "Clear_all_unreads_question"),
        "",
        &i18n::t(&lang, "Yes_clear_all"),
        &i18n::t(&lang, "Cancel"),
        true,
        false,
        "",
    );
    true
}

fn mark_all_read(ui: &App, state: &Shared) {
    let rooms = unread_rooms(state);
    let pref = state.borrow().pref_bool("unreadAlert", true);
    let rids = zocket_protocol::mark_all_read_rids(&rooms, pref);
    if let Some(session) = session(state) {
        for rid in &rids {
            session.mark_read(rid);
        }
    }
    let selected = state.borrow().selected.clone();
    {
        let mut st = state.borrow_mut();
        for room in st.rooms.iter_mut() {
            if rids.iter().any(|rid| rid == &room.id) {
                room.unread = 0;
                room.alert = false;
                if let Some(obj) = room.sub.as_object_mut() {
                    obj.insert("unread".into(), Value::from(0));
                    obj.insert("alert".into(), Value::Bool(false));
                }
            }
        }
        if rids.iter().any(|rid| rid == &selected) {
            st.unread_bar.clear();
        }
    }
    if rids.iter().any(|rid| rid == &selected) {
        ui.set_unread_bar("".into());
    }
    view::sidebar(ui, state);
}

fn unread_rooms(state: &Shared) -> Vec<UnreadRoom> {
    state
        .borrow()
        .rooms
        .iter()
        .map(|room| UnreadRoom {
            rid: room.id.clone(),
            open: room.open,
            alert: room.alert,
            unread: room.unread,
            hide_unread: room
                .sub
                .get("hideUnreadStatus")
                .and_then(|value| value.as_bool())
                .unwrap_or(false),
            unread_alert: room
                .sub
                .get("unreadAlert")
                .and_then(|value| value.as_str())
                .unwrap_or("")
                .to_string(),
        })
        .collect()
}

fn open_person(ui: &App, state: &Shared, username: String) {
    let existing = state.borrow().rooms.iter().find_map(|room| {
        (room.kind == "d"
            && room.sub.get("name").and_then(|v| v.as_str()) == Some(username.as_str()))
        .then(|| room.id.clone())
    });
    if let Some(id) = existing {
        open_room(ui, state, id);
        apply_pending_reply(ui, state);
        return;
    }
    let Some(session) = session(state) else {
        return;
    };
    background(
        move || {
            let rid = session
                .create_direct_message(&username)
                .map_err(|err| err.to_string())?;
            let rooms = session.rooms().map_err(|err| err.to_string())?;
            Ok((rid, rooms))
        },
        finish_open_room,
    );
}

fn finish_open_room(ui: &App, state: &Shared, result: Result<(String, Vec<Room>), String>) {
    match result {
        Ok((rid, rooms)) => {
            let rooms = adopt_rooms(state, rooms);
            state.borrow_mut().rooms = rooms;
            view::sidebar(ui, state);
            if state.borrow().rooms.iter().any(|room| room.id == rid) {
                open_room(ui, state, rid);
            } else {
                notice(ui, i18n::t(&state.borrow().lang, "No_results_found"));
            }
            apply_pending_reply(ui, state);
        }
        Err(err) => {
            state.borrow_mut().pending_reply = None;
            notice(ui, err);
        }
    }
}

fn open_admin(ui: &App, state: &Shared) {
    ui.set_popover_open(false);
    ui.set_emoji_open(false);
    {
        let mut st = state.borrow_mut();
        st.admin.page = "info".into();
        st.admin.group.clear();
        st.admin.stats = Value::Null;
        st.admin.server_info = Value::Null;
        st.admin.instances.clear();
        st.admin.stats_ready = false;
        st.admin.stats_failed = false;
        st.admin.refreshing = false;
        st.admin.info_ready = false;
        st.admin.settings.clear();
        st.admin.settings_filter.clear();
        st.admin.settings_ready = false;
        st.admin.setting_drafts.clear();
        st.admin.open_sections.clear();
        st.admin.permissions.clear();
        st.admin.permissions_ready = false;
        st.admin.integrations.clear();
        st.admin.integrations_ready = false;
        st.admin.integration_id.clear();
        st.admin.oauth_apps.clear();
        st.admin.oauth_apps_ready = false;
        st.admin.oauth_app_id.clear();
        st.admin.cloud = Value::Null;
        st.admin.cloud_ready = false;
        st.admin.logs.clear();
        st.admin.logs_ready = false;
        st.admin.role_users.clear();
        st.admin.role_users_ready = false;
        st.admin.role_room_id.clear();
        st.admin.role_editing = false;
        st.admin.info_gen += 1;
        st.admin.settings_gen += 1;
        st.admin.panel.clear();
        st.admin.room_field.clear();
        st.admin.room_choice.clear();
        st.admin.room_owner.clear();
        st.admin.selected_id.clear();
        st.admin.selected = Value::Null;
        st.admin.emojis.clear();
        st.admin.emoji_filter.clear();
        st.admin.emoji_limit = 50;
        st.admin.emojis_ready = false;
        st.admin.emoji_file = None;
        st.admin.emoji_upload = None;
        st.admin.emoji_images_tried.clear();
        st.admin.sounds.clear();
        st.admin.sound_filter.clear();
        st.admin.sound_limit = 50;
        st.admin.sounds_ready = false;
        st.admin.sound_file = None;
        st.admin.sound_upload = None;
        st.admin.detail_gen += 1;
    }
    ui.set_admin_query(String::new().into());
    ui.set_admin_settings_query(String::new().into());
    ui.set_screen("admin".into());
    view::admin(ui, state);
    load_admin_info(state, false);
    load_admin_settings(state);
}

fn admin_go(ui: &App, state: &Shared, kind: String, id: String) {
    let reload = {
        let mut st = state.borrow_mut();
        let reload = match kind.as_str() {
            "group" => {
                st.admin.page = "group".into();
                st.admin.group = id;
                st.admin.panel.clear();
                st.admin.setting_drafts.clear();
                st.admin.open_sections.clear();
                None
            }
            "page" if id == "users" => {
                st.admin.page = "users".into();
                st.admin.user_filter.clear();
                st.admin.user_limit = 50;
                st.admin.users_ready = false;
                st.admin.users_gen += 1;
                st.admin.panel.clear();
                st.admin.selected_id.clear();
                st.admin.selected = Value::Null;
                st.admin.detail_gen += 1;
                Some("users")
            }
            "page" if id == "rooms" => {
                st.admin.page = "rooms".into();
                st.admin.room_filter.clear();
                st.admin.room_types.clear();
                st.admin.room_limit = 50;
                st.admin.rooms_ready = false;
                st.admin.rooms_gen += 1;
                st.admin.panel.clear();
                Some("rooms")
            }
            "page" if id == "emoji" => {
                st.admin.page = "emoji".into();
                st.admin.emoji_filter.clear();
                st.admin.emoji_limit = 50;
                st.admin.emojis_ready = false;
                st.admin.emojis_gen += 1;
                st.admin.panel.clear();
                st.admin.selected_id.clear();
                st.admin.selected = Value::Null;
                st.admin.emoji_file = None;
                st.admin.emoji_images_tried.clear();
                Some("emoji")
            }
            "page" if id == "sounds" => {
                st.admin.page = "sounds".into();
                st.admin.sound_filter.clear();
                st.admin.sound_limit = 50;
                st.admin.sounds_ready = false;
                st.admin.sounds_gen += 1;
                st.admin.panel.clear();
                st.admin.selected_id.clear();
                st.admin.selected = Value::Null;
                st.admin.sound_file = None;
                Some("sounds")
            }
            "page" if id == "permissions" => {
                st.admin.page = "permissions".into();
                st.admin.panel.clear();
                st.admin.permissions_ready = false;
                st.admin.permissions_gen += 1;
                st.admin.role_users.clear();
                st.admin.role_editing = false;
                Some("permissions")
            }
            "page" if id == "integrations" => {
                st.admin.page = "integrations".into();
                st.admin.panel.clear();
                st.admin.integrations_ready = false;
                st.admin.integrations_gen += 1;
                st.admin.integration_id.clear();
                Some("integrations")
            }
            "page" if id == "logs" => {
                st.admin.page = "logs".into();
                st.admin.panel.clear();
                st.admin.logs_ready = false;
                st.admin.logs_gen += 1;
                Some("logs")
            }
            "page" if id == "mailer" => {
                st.admin.page = "mailer".into();
                st.admin.panel.clear();
                Some("mailer")
            }
            "page" if id == "oauth-apps" => {
                st.admin.page = "oauth-apps".into();
                st.admin.panel.clear();
                st.admin.oauth_app_id.clear();
                st.admin.oauth_apps.clear();
                st.admin.oauth_apps_ready = false;
                Some("oauth-apps")
            }
            "page" if id == "cloud" => {
                st.admin.page = "cloud".into();
                st.admin.panel.clear();
                st.admin.cloud = Value::Null;
                st.admin.cloud_ready = false;
                Some("cloud")
            }
            "page" if id == "import" => {
                st.admin.page = "import".into();
                st.admin.panel.clear();
                st.admin.import_preparing = false;
                Some("import")
            }
            "page" if id == "apps" => {
                st.admin.page = "apps".into();
                st.admin.panel.clear();
                st.admin.apps_enabled = None;
                st.admin.apps_ready = false;
                st.admin.apps_error.clear();
                st.admin.apps_tab = "marketplace".into();
                Some("apps")
            }
            "page" => {
                let load = if id.starts_with("cloud-") {
                    Some("cloud")
                } else if id.starts_with("import-") || id == "app-install" {
                    Some("import")
                } else {
                    None
                };
                st.admin.page = id;
                st.admin.panel.clear();
                load
            }
            _ => None,
        };
        if st.admin.panel.is_empty() {
            st.admin.room_field.clear();
            st.admin.room_choice.clear();
            st.admin.room_owner.clear();
        }
        reload
    };
    if reload.is_some() {
        ui.set_admin_query(String::new().into());
    }
    view::admin(ui, state);
    match reload {
        Some("users") => {
            load_admin_users(state);
            load_admin_roles(state);
        }
        Some("rooms") => load_admin_rooms(state),
        Some("emoji") => load_admin_emoji(state),
        Some("sounds") => load_admin_sounds(state),
        Some("permissions") => {
            load_admin_roles(state);
            load_admin_permissions(state);
        }
        Some("integrations") => load_admin_integrations(state),
        Some("logs") => load_admin_logs(state),
        Some("oauth-apps") => load_admin_oauth_apps(state),
        Some("cloud") => load_admin_cloud(state, true),
        Some("import") | Some("apps") => admin_extra::opened(state),
        _ => {}
    }
}

fn admin_query(ui: &App, state: &Shared, text: String) {
    let page = state.borrow().admin.page.clone();
    if page == "emoji" {
        // The publication filter stays empty. Search filters the loaded window.
        state.borrow_mut().admin.emoji_filter = text;
        view::admin(ui, state);
        queue_emoji_images(state);
        return;
    }
    if page == "sounds" {
        // The publication filter stays empty. Search filters the loaded window.
        state.borrow_mut().admin.sound_filter = text;
        view::admin(ui, state);
        return;
    }
    let gen = {
        let mut st = state.borrow_mut();
        if page == "users" {
            st.admin.user_filter = text;
            st.admin.users_ready = false;
            st.admin.users_gen += 1;
            st.admin.users_gen
        } else if page == "rooms" {
            st.admin.room_filter = text;
            st.admin.rooms_ready = false;
            st.admin.rooms_gen += 1;
            st.admin.rooms_gen
        } else {
            return;
        }
    };
    view::admin(ui, state);
    let weak = ui.as_weak();
    let shared = state.clone();
    slint::Timer::single_shot(std::time::Duration::from_millis(300), move || {
        if weak.upgrade().is_none() {
            return;
        }
        let current = {
            let st = shared.borrow();
            if page == "users" {
                st.admin.users_gen
            } else {
                st.admin.rooms_gen
            }
        };
        if current != gen {
            return;
        }
        if page == "users" {
            load_admin_users(&shared);
        } else {
            load_admin_rooms(&shared);
        }
    });
}

fn admin_room_type(ui: &App, state: &Shared, kind: String) {
    if !matches!(kind.as_str(), "c" | "d" | "p") {
        return;
    }
    {
        let mut st = state.borrow_mut();
        if let Some(index) = st.admin.room_types.iter().position(|item| item == &kind) {
            st.admin.room_types.remove(index);
        } else {
            st.admin.room_types.push(kind);
        }
        st.admin.rooms_ready = false;
        st.admin.rooms_gen += 1;
    }
    view::admin(ui, state);
    load_admin_rooms(state);
}

fn admin_more(ui: &App, state: &Shared) {
    let page = state.borrow().admin.page.clone();
    {
        let mut st = state.borrow_mut();
        if page == "users" {
            if !st.admin.users_ready {
                return;
            }
            st.admin.user_limit += 50;
            st.admin.users_ready = false;
            st.admin.users_gen += 1;
        } else if page == "rooms" {
            if !st.admin.rooms_ready {
                return;
            }
            st.admin.room_limit += 50;
            st.admin.rooms_ready = false;
            st.admin.rooms_gen += 1;
        } else if page == "emoji" {
            if !st.admin.emojis_ready {
                return;
            }
            st.admin.emoji_limit += 50;
            st.admin.emojis_ready = false;
            st.admin.emojis_gen += 1;
        } else if page == "sounds" {
            if !st.admin.sounds_ready {
                return;
            }
            st.admin.sound_limit += 50;
            st.admin.sounds_ready = false;
            st.admin.sounds_gen += 1;
        } else {
            return;
        }
    }
    view::admin(ui, state);
    if page == "users" {
        load_admin_users(state);
    } else if page == "emoji" {
        load_admin_emoji(state);
    } else if page == "sounds" {
        load_admin_sounds(state);
    } else {
        load_admin_rooms(state);
    }
}

fn refresh_admin_stats(ui: &App, state: &Shared) {
    {
        let mut st = state.borrow_mut();
        if !st.can("view-statistics") {
            return;
        }
        st.admin.refreshing = true;
        st.admin.stats_failed = false;
        st.admin.info_gen += 1;
    }
    view::admin(ui, state);
    load_admin_info(state, true);
}

struct AdminInfoLoaded {
    gen: u64,
    refresh: bool,
    info: Result<Value, String>,
    stats: Result<Value, String>,
    instances: Result<Value, String>,
}

fn load_admin_info(state: &Shared, refresh: bool) {
    let (gen, can) = {
        let st = state.borrow();
        (st.admin.info_gen, st.can("view-statistics"))
    };
    let Some(session) = session(state) else {
        return;
    };
    background(
        move || {
            let info = if refresh {
                Ok(Value::Null)
            } else {
                session
                    .call("getServerInfo", json!([]))
                    .map_err(|err| err.to_string())
            };
            let stats = if can {
                let params = if refresh { json!([true]) } else { json!([]) };
                session
                    .call("getStatistics", params)
                    .map_err(|err| err.to_string())
            } else {
                Ok(Value::Null)
            };
            let instances = if can && !refresh {
                session
                    .call("instances/get", json!([]))
                    .map_err(|err| err.to_string())
            } else {
                Ok(Value::Null)
            };
            AdminInfoLoaded {
                gen,
                refresh,
                info,
                stats,
                instances,
            }
        },
        finish_admin_info,
    );
}

fn finish_admin_info(ui: &App, state: &Shared, loaded: AdminInfoLoaded) {
    if state.borrow().admin.info_gen != loaded.gen {
        return;
    }
    let mut error = None;
    {
        let mut st = state.borrow_mut();
        if !loaded.refresh {
            match loaded.info {
                Ok(value) => {
                    st.admin.server_info = value;
                    st.admin.info_ready = true;
                }
                Err(err) => error = Some(err),
            }
            match loaded.instances {
                Ok(Value::Array(list)) => st.admin.instances = list,
                Ok(_) => {}
                Err(err) => error = Some(err),
            }
        }
        match loaded.stats {
            Ok(value) => {
                if st.can("view-statistics") {
                    st.admin.stats = value;
                    st.admin.stats_ready = true;
                    st.admin.stats_failed = false;
                }
                st.admin.refreshing = false;
            }
            Err(err) => {
                st.admin.stats_failed = true;
                st.admin.refreshing = false;
                error = Some(err);
            }
        }
    }
    view::admin(ui, state);
    if let Some(err) = error {
        notice(ui, err);
    }
}

fn load_admin_settings(state: &Shared) {
    if !state.borrow().can("view-privileged-setting") {
        let mut st = state.borrow_mut();
        st.admin.settings.clear();
        st.admin.settings_ready = true;
        return;
    }
    let gen = state.borrow().admin.settings_gen;
    let Some(session) = session(state) else {
        return;
    };
    background(
        move || {
            (
                gen,
                session
                    .call("private-settings/get", json!([]))
                    .map_err(|err| err.to_string()),
            )
        },
        finish_admin_settings,
    );
}

fn admin_setting_edited(ui: &App, state: &Shared, id: String, value: String) {
    let rebuild = {
        let mut st = state.borrow_mut();
        let kind = st
            .admin
            .settings
            .iter()
            .find(|doc| json_str(doc, "_id") == id)
            .map(|doc| json_str(doc, "type"))
            .unwrap_or_default();
        let editor = st
            .admin
            .setting_drafts
            .get(&id)
            .and_then(|draft| draft.editor.clone());
        st.admin.setting_drafts.insert(
            id,
            zocket_protocol::SettingDraft {
                text: value,
                editor,
            },
        );
        matches!(kind.as_str(), "boolean" | "select" | "language")
    };
    if rebuild {
        view::admin(ui, state);
    } else {
        let dirty = {
            let st = state.borrow();
            zocket_protocol::settings_dirty(
                &st.admin.settings,
                &st.admin.group,
                &st.admin.setting_drafts,
            )
        };
        ui.set_admin_settings_dirty(dirty);
    }
}

fn admin_setting_command(ui: &App, state: &Shared, command: String) {
    if let Some(id) = command.strip_prefix("toggle\n") {
        let mut st = state.borrow_mut();
        if !st.admin.open_sections.remove(id) {
            st.admin.open_sections.insert(id.to_string());
        }
        drop(st);
        view::admin(ui, state);
        return;
    }
    if let Some(rest) = command.strip_prefix("editor\n") {
        let mut parts = rest.splitn(2, '\n');
        let Some(id) = parts.next() else { return };
        let Some(editor) = parts.next() else { return };
        let mut st = state.borrow_mut();
        let text = st
            .admin
            .setting_drafts
            .get(id)
            .map(|draft| draft.text.clone())
            .unwrap_or_else(|| setting_field_text(&st.admin.settings, id));
        st.admin.setting_drafts.insert(
            id.to_string(),
            zocket_protocol::SettingDraft {
                text,
                editor: Some(editor.to_string()),
            },
        );
        drop(st);
        view::admin(ui, state);
        return;
    }
    if let Some(id) = command.strip_prefix("reset\n") {
        let mut st = state.borrow_mut();
        let Some(doc) = st
            .admin
            .settings
            .iter()
            .find(|doc| json_str(doc, "_id") == id)
            .cloned()
        else {
            return;
        };
        st.admin.setting_drafts.insert(
            id.to_string(),
            zocket_protocol::SettingDraft {
                text: zocket_protocol::package_field(&doc),
                editor: None,
            },
        );
        drop(st);
        view::admin(ui, state);
        return;
    }
    if let Some(section) = command.strip_prefix("section\n") {
        let mut st = state.borrow_mut();
        let group = st.admin.group.clone();
        let ids = zocket_protocol::section_setting_ids(&st.admin.settings, &group, section);
        for id in ids {
            if let Some(doc) = st
                .admin
                .settings
                .iter()
                .find(|doc| json_str(doc, "_id") == id)
                .cloned()
            {
                let text = zocket_protocol::package_field(&doc);
                st.admin
                    .setting_drafts
                    .insert(id, zocket_protocol::SettingDraft { text, editor: None });
            }
        }
        drop(st);
        view::admin(ui, state);
        return;
    }
    if command == "cancel" {
        state.borrow_mut().admin.setting_drafts.clear();
        view::admin(ui, state);
        return;
    }
    if command == "save" {
        save_admin_settings(ui, state);
        return;
    }
    if let Some(id) = command.strip_prefix("action\n") {
        let method = state.borrow().admin.settings.iter().find_map(|doc| {
            (json_str(doc, "_id") == id)
                .then(|| zocket_protocol::setting_action_method(doc))
                .flatten()
        });
        if let Some(method) = method {
            admin_method(ui, state, &method, json!([]), "setting-action", id);
        }
        return;
    }
    if let Some(id) = command.strip_prefix("asset\n") {
        // Original Assets rows upload through DDP setAsset(binary,
        // contentType, asset) where asset is the id without the
        // Assets_ prefix (verified against the 0.74.3 dev server).
        let Some(path) = rfd::FileDialog::new().pick_file() else {
            return;
        };
        let Ok(bytes) = std::fs::read(&path) else {
            return;
        };
        use base64::Engine;
        let content_type = match path
            .extension()
            .and_then(|ext| ext.to_str())
            .unwrap_or("")
            .to_ascii_lowercase()
            .as_str()
        {
            "svg" => "image/svg+xml",
            "jpg" | "jpeg" => "image/jpeg",
            "ico" => "image/x-icon",
            _ => "image/png",
        };
        let asset = id.strip_prefix("Assets_").unwrap_or(id);
        admin_method(
            ui,
            state,
            "setAsset",
            json!([{"$binary": base64::engine::general_purpose::STANDARD.encode(bytes)}, content_type, asset]),
            "oauth",
            id,
        );
        return;
    }
    if command == "oauth-refresh" {
        admin_method(ui, state, "refreshOAuthService", json!([]), "oauth", "");
        return;
    }
    if command == "assets-refresh" {
        admin_method(ui, state, "refreshClients", json!([]), "oauth", "");
        return;
    }
    if command == "oauth-add" {
        let lang = state.borrow().lang.clone();
        show_modal(
            ui,
            state,
            "oauth-add",
            &i18n::t(&lang, "Add_custom_oauth"),
            &i18n::t(&lang, "Give_a_unique_name_for_the_custom_oauth"),
            &i18n::t(&lang, "Add"),
            &i18n::t(&lang, "Cancel"),
            false,
            true,
            "",
        );
    }
}

fn setting_field_text(docs: &[Value], id: &str) -> String {
    let Some(doc) = docs.iter().find(|doc| json_str(doc, "_id") == id) else {
        return String::new();
    };
    match json_str(doc, "type").as_str() {
        "boolean" => {
            if doc
                .get("value")
                .and_then(|value| value.as_bool())
                .unwrap_or(false)
            {
                "1".into()
            } else {
                "0".into()
            }
        }
        _ => doc
            .get("value")
            .and_then(|value| {
                value
                    .as_str()
                    .map(str::to_string)
                    .or_else(|| value.as_i64().map(|n| n.to_string()))
                    .or_else(|| value.as_f64().map(|n| n.to_string()))
            })
            .unwrap_or_default(),
    }
}

fn save_admin_settings(ui: &App, state: &Shared) {
    if state.borrow().admin.busy {
        return;
    }
    let (group, changes) = {
        let st = state.borrow();
        let changes = zocket_protocol::changed_settings(
            &st.admin.settings,
            &st.admin.group,
            &st.admin.setting_drafts,
        );
        (st.admin.group.clone(), changes)
    };
    if changes.is_empty() || group.is_empty() {
        return;
    }
    let params = zocket_protocol::save_server_settings_params(&changes);
    admin_method(ui, state, "saveSettings", params, "settings", &group);
}

fn load_admin_permissions(state: &Shared) {
    if !state.borrow().can("access-permissions") {
        return;
    }
    let gen = {
        let mut st = state.borrow_mut();
        st.admin.permissions_gen = st.admin.permissions_gen.wrapping_add(1);
        st.admin.permissions_gen
    };
    let Some(session) = session(state) else {
        return;
    };
    background(
        move || {
            (
                gen,
                session
                    .call("permissions/get", json!([]))
                    .map_err(|err| err.to_string()),
            )
        },
        finish_admin_permissions,
    );
}

fn finish_admin_permissions(ui: &App, state: &Shared, loaded: (u64, Result<Value, String>)) {
    if state.borrow().admin.permissions_gen != loaded.0 {
        return;
    }
    match loaded.1 {
        Ok(value) => {
            let mut st = state.borrow_mut();
            st.admin.permissions = value.as_array().cloned().unwrap_or_default();
            st.admin.permissions_ready = true;
            sync_permission_set_in(&mut st);
        }
        Err(err) => {
            state.borrow_mut().admin.permissions_ready = true;
            notice(ui, err);
        }
    }
    view::admin(ui, state);
}

fn sync_permission_set(state: &Shared) {
    let mut st = state.borrow_mut();
    sync_permission_set_in(&mut st);
}

fn sync_permission_set_in(st: &mut crate::State) {
    let roles = json_strings(&st.me, "roles");
    let roles: Vec<&str> = roles.iter().map(String::as_str).collect();
    let ids = zocket_protocol::permissions_for_roles(&st.admin.permissions, &roles);
    if !ids.is_empty() {
        st.permissions = ids.into_iter().collect();
    }
}

fn admin_permission_toggle(ui: &App, state: &Shared, permission: String, role: String) {
    if state.borrow().admin.busy || !state.borrow().can("access-permissions") {
        return;
    }
    let granted = state.borrow().admin.permissions.iter().any(|doc| {
        json_str(doc, "_id") == permission
            && json_strings(doc, "roles").iter().any(|item| item == &role)
    });
    {
        let mut st = state.borrow_mut();
        if let Some(doc) = st
            .admin
            .permissions
            .iter_mut()
            .find(|doc| json_str(doc, "_id") == permission)
        {
            zocket_protocol::apply_permission_toggle(doc, &role);
        }
        sync_permission_set_in(&mut st);
    }
    view::admin(ui, state);
    let method = zocket_protocol::permission_toggle_method(granted);
    admin_method(
        ui,
        state,
        method,
        zocket_protocol::permission_toggle_params(&permission, &role),
        "perm",
        &permission,
    );
}

fn open_admin_role(ui: &App, state: &Shared, id: String) {
    if !state.borrow().can("access-permissions") {
        return;
    }
    let doc = state
        .borrow()
        .admin
        .role_docs
        .iter()
        .find(|doc| json_str(doc, "_id") == id)
        .cloned();
    let Some(doc) = doc else { return };
    let form = ui.global::<crate::AdminForm>();
    form.set_role_name(json_str(&doc, "_id").into());
    form.set_role_description(json_str(&doc, "description").into());
    form.set_role_scope(json_str(&doc, "scope").into());
    form.set_role_mfa(
        doc.get("mandatory2fa")
            .and_then(|value| value.as_bool())
            .unwrap_or(false),
    );
    form.set_role_user(String::new().into());
    form.set_role_room(String::new().into());
    {
        let mut st = state.borrow_mut();
        st.admin.page = "role".into();
        st.admin.selected_id = id;
        st.admin.role_editing = true;
        st.admin.role_users.clear();
        st.admin.role_users_limit = 50;
        st.admin.role_users_ready = false;
        st.admin.role_room_id.clear();
        st.admin.panel.clear();
    }
    view::admin(ui, state);
    if json_str(&doc, "scope") != "Subscriptions" {
        load_role_users(state);
    }
}

fn admin_role_command(ui: &App, state: &Shared, command: String) {
    if state.borrow().admin.busy && !matches!(command.as_str(), "back" | "new" | "room" | "more") {
        return;
    }
    if command == "back" {
        state.borrow_mut().admin.page = "permissions".into();
        view::admin(ui, state);
        return;
    }
    if command == "new" {
        let form = ui.global::<crate::AdminForm>();
        form.set_role_name(String::new().into());
        form.set_role_description(String::new().into());
        form.set_role_scope("Users".into());
        form.set_role_mfa(false);
        form.set_role_user(String::new().into());
        form.set_role_room(String::new().into());
        {
            let mut st = state.borrow_mut();
            st.admin.page = "role".into();
            st.admin.selected_id.clear();
            st.admin.role_editing = false;
            st.admin.role_users.clear();
            st.admin.role_room_id.clear();
        }
        view::admin(ui, state);
        return;
    }
    if command == "save" {
        save_admin_role(ui, state);
        return;
    }
    if command == "delete" {
        confirm_role_delete(ui, state);
        return;
    }
    if command == "add-user" {
        add_role_user(ui, state);
        return;
    }
    if command == "room" {
        choose_role_room(ui, state);
        return;
    }
    if command == "more" {
        state.borrow_mut().admin.role_users_limit += 50;
        state.borrow_mut().admin.role_users_ready = false;
        load_role_users(state);
        return;
    }
    if let Some(username) = command.strip_prefix("remove\n") {
        let lang = state.borrow().lang.clone();
        state.borrow_mut().confirm = Some(("role-user-remove".into(), username.to_string()));
        show_modal(
            ui,
            state,
            "role-user-remove",
            &i18n::t(&lang, "Are_you_sure"),
            &i18n::t(&lang, "User_removed"),
            &i18n::t(&lang, "Yes"),
            &i18n::t(&lang, "Cancel"),
            true,
            false,
            "",
        );
        state.borrow_mut().confirm = Some(("role-user-remove".into(), username.to_string()));
    }
}

fn confirm_role_delete(ui: &App, state: &Shared) {
    let (id, protected) = {
        let st = state.borrow();
        let id = st.admin.selected_id.clone();
        let protected = st.admin.role_docs.iter().any(|doc| {
            json_str(doc, "_id") == id
                && doc
                    .get("protected")
                    .and_then(|value| value.as_bool())
                    .unwrap_or(false)
        });
        (id, protected)
    };
    let lang = state.borrow().lang.clone();
    if let Some(key) = zocket_protocol::role_delete_error(protected) {
        notice(ui, i18n::t(&lang, key));
        return;
    }
    if id.is_empty() {
        return;
    }
    show_modal(
        ui,
        state,
        "role-delete",
        &i18n::t(&lang, "Are_you_sure"),
        &i18n::t(&lang, "Delete"),
        &i18n::t(&lang, "Yes_delete_it"),
        &i18n::t(&lang, "Cancel"),
        true,
        false,
        "",
    );
    state.borrow_mut().confirm = Some(("role-delete".into(), id));
}

fn save_admin_role(ui: &App, state: &Shared) {
    let form = ui.global::<crate::AdminForm>();
    let name = if state.borrow().admin.role_editing {
        state.borrow().admin.selected_id.clone()
    } else {
        form.get_role_name().trim().to_string()
    };
    let lang = state.borrow().lang.clone();
    if name.is_empty() {
        notice(ui, i18n::t(&lang, "error-role-name-required"));
        return;
    }
    let params = zocket_protocol::save_role_params(
        &name,
        form.get_role_description().trim(),
        &form.get_role_scope(),
        form.get_role_mfa(),
    );
    admin_method(ui, state, "authorization:saveRole", params, "role", &name);
}

fn add_role_user(ui: &App, state: &Shared) {
    let username = ui.global::<crate::AdminForm>().get_role_user().to_string();
    let (role, room) = {
        let st = state.borrow();
        let room = st.admin.role_room_id.clone();
        (st.admin.selected_id.clone(), room)
    };
    let room_scope = state
        .borrow()
        .admin
        .role_docs
        .iter()
        .any(|doc| json_str(doc, "_id") == role && json_str(doc, "scope") == "Subscriptions");
    let scope = if room_scope {
        Some(room.as_str())
    } else {
        None
    };
    match zocket_protocol::add_user_to_role_params(
        &role,
        username.trim(),
        scope.filter(|id| !id.is_empty()),
    ) {
        Err(key) => notice(ui, i18n::t(&state.borrow().lang, key)),
        Ok(params) => {
            admin_method(
                ui,
                state,
                "authorization:addUserToRole",
                params,
                "role-user",
                "User_added",
            );
        }
    }
}

fn remove_role_user(ui: &App, state: &Shared, username: &str) {
    let (role, room, room_scope) = {
        let st = state.borrow();
        let role = st.admin.selected_id.clone();
        let room_scope =
            st.admin.role_docs.iter().any(|doc| {
                json_str(doc, "_id") == role && json_str(doc, "scope") == "Subscriptions"
            });
        (role, st.admin.role_room_id.clone(), room_scope)
    };
    let scope = if room_scope {
        Some(room.as_str())
    } else {
        None
    };
    let params = zocket_protocol::remove_user_from_role_params(&role, username, scope);
    admin_method(
        ui,
        state,
        "authorization:removeUserFromRole",
        params,
        "role-user",
        "User_removed",
    );
}

fn choose_role_room(ui: &App, state: &Shared) {
    let name = ui
        .global::<crate::AdminForm>()
        .get_role_room()
        .trim()
        .to_string();
    let name = name.trim_start_matches(['#', '@']).to_string();
    if name.is_empty() {
        return;
    }
    let Some(session) = session(state) else {
        return;
    };
    background(
        move || {
            session
                .call("getRoomIdByNameOrId", json!([name]))
                .map_err(|err| err.to_string())
        },
        |ui, state, result| match result {
            Ok(Value::String(id)) => {
                state.borrow_mut().admin.role_room_id = id;
                state.borrow_mut().admin.role_users_ready = false;
                state.borrow_mut().admin.role_users_limit = 50;
                load_role_users(state);
                view::admin(ui, state);
            }
            Ok(other) => {
                if let Some(id) = other.as_str() {
                    state.borrow_mut().admin.role_room_id = id.to_string();
                    load_role_users(state);
                }
            }
            Err(err) => notice(ui, err),
        },
    );
}

fn load_role_users(state: &Shared) {
    let (gen, role, room, limit, room_scope) = {
        let mut st = state.borrow_mut();
        st.admin.role_users_gen = st.admin.role_users_gen.wrapping_add(1);
        let role = st.admin.selected_id.clone();
        let room_scope =
            st.admin.role_docs.iter().any(|doc| {
                json_str(doc, "_id") == role && json_str(doc, "scope") == "Subscriptions"
            });
        (
            st.admin.role_users_gen,
            role,
            st.admin.role_room_id.clone(),
            st.admin.role_users_limit,
            room_scope,
        )
    };
    if role.is_empty() || (room_scope && room.is_empty()) {
        return;
    }
    let Some(session) = session(state) else {
        return;
    };
    let scope = if room_scope { Some(room) } else { None };
    background(
        move || {
            (
                gen,
                session
                    .subscribe(
                        "usersInRole",
                        zocket_protocol::users_in_role_params(&role, scope.as_deref(), limit),
                    )
                    .map_err(|err| err.to_string()),
            )
        },
        finish_role_users,
    );
}

fn finish_role_users(ui: &App, state: &Shared, loaded: (u64, Result<Vec<Value>, String>)) {
    if state.borrow().admin.role_users_gen != loaded.0 {
        return;
    }
    match loaded.1 {
        Ok(docs) => {
            let mut st = state.borrow_mut();
            st.admin.role_users = docs;
            st.admin.role_users_ready = true;
        }
        Err(err) => {
            state.borrow_mut().admin.role_users_ready = true;
            notice(ui, err);
        }
    }
    view::admin(ui, state);
}

fn load_admin_integrations(state: &Shared) {
    if !state.borrow().can("manage-integrations") && !state.borrow().can("manage-own-integrations")
    {
        return;
    }
    let gen = {
        let mut st = state.borrow_mut();
        st.admin.integrations_gen = st.admin.integrations_gen.wrapping_add(1);
        st.admin.integrations_gen
    };
    let Some(session) = session(state) else {
        return;
    };
    background(
        move || {
            (
                gen,
                session
                    .subscribe("integrations", json!([]))
                    .map_err(|err| err.to_string()),
            )
        },
        finish_admin_integrations,
    );
}

fn finish_admin_integrations(ui: &App, state: &Shared, loaded: (u64, Result<Vec<Value>, String>)) {
    if state.borrow().admin.integrations_gen != loaded.0 {
        return;
    }
    match loaded.1 {
        Ok(docs) => {
            let mut st = state.borrow_mut();
            st.admin.integrations = docs;
            st.admin.integrations_ready = true;
        }
        Err(err) => {
            state.borrow_mut().admin.integrations_ready = true;
            notice(ui, err);
        }
    }
    view::admin(ui, state);
    if state.borrow().admin.page == "integration" && !state.borrow().admin.integration_id.is_empty()
    {
        seed_integration_form(ui, state);
    }
}

fn load_admin_oauth_apps(state: &Shared) {
    if !state.borrow().can("manage-oauth-apps") {
        return;
    }
    let gen = {
        let mut st = state.borrow_mut();
        st.admin.oauth_apps_gen = st.admin.oauth_apps_gen.wrapping_add(1);
        st.admin.oauth_apps_gen
    };
    let Some(session) = session(state) else {
        return;
    };
    background(
        move || {
            (
                gen,
                session
                    .subscribe("oauthApps", json!([]))
                    .map_err(|err| err.to_string()),
            )
        },
        finish_admin_oauth_apps,
    );
}

fn finish_admin_oauth_apps(ui: &App, state: &Shared, loaded: (u64, Result<Vec<Value>, String>)) {
    if state.borrow().admin.oauth_apps_gen != loaded.0 {
        return;
    }
    match loaded.1 {
        Ok(docs) => {
            let mut st = state.borrow_mut();
            st.admin.oauth_apps = docs;
            st.admin.oauth_apps_ready = true;
        }
        Err(err) => {
            state.borrow_mut().admin.oauth_apps_ready = true;
            notice(ui, err);
        }
    }
    view::admin(ui, state);
}

fn load_admin_cloud(state: &Shared, initial: bool) {
    if !state.borrow().can("manage-cloud") {
        return;
    }
    let gen = {
        let mut st = state.borrow_mut();
        st.admin.cloud_gen = st.admin.cloud_gen.wrapping_add(1);
        if initial {
            st.admin.cloud_ready = false;
        }
        st.admin.cloud_gen
    };
    let Some(session) = session(state) else {
        return;
    };
    background(
        move || {
            (
                gen,
                session
                    .call("cloud:checkRegisterStatus", json!([]))
                    .map_err(|err| err.to_string()),
            )
        },
        finish_admin_cloud,
    );
}

fn finish_admin_cloud(ui: &App, state: &Shared, loaded: (u64, Result<Value, String>)) {
    if state.borrow().admin.cloud_gen != loaded.0 {
        return;
    }
    let email = match loaded.1 {
        Ok(value) => {
            let email = zocket_protocol::cloud_status(&value)
                .map(|status| status.email)
                .unwrap_or_default();
            let page = zocket_protocol::cloud_status(&value)
                .map(|status| zocket_protocol::cloud_pane(&status))
                .map(zocket_protocol::cloud_page);
            let mut st = state.borrow_mut();
            st.admin.cloud = value;
            st.admin.cloud_ready = true;
            if st.admin.page == "cloud" || st.admin.page.starts_with("cloud-") {
                if let Some(page) = page {
                    st.admin.page = page.into();
                }
            }
            email
        }
        Err(err) => {
            state.borrow_mut().admin.cloud_ready = true;
            notice(ui, err);
            view::admin(ui, state);
            return;
        }
    };
    // A late status must not replace text while an IME preedit is open.
    if state.borrow().admin.page.starts_with("cloud")
        && !ui.global::<crate::InputFocus>().get_composing()
    {
        seed_cloud_form(ui, &email);
    }
    view::admin(ui, state);
}

fn seed_cloud_form(ui: &App, email: &str) {
    let form = ui.global::<crate::AdminForm>();
    form.set_cloud_email(email.into());
    form.set_cloud_token(String::new().into());
}

fn open_new_oauth_app(ui: &App, state: &Shared) {
    {
        let mut st = state.borrow_mut();
        st.admin.page = "oauth-app".into();
        st.admin.oauth_app_id.clear();
    }
    seed_oauth_form(ui, state, &zocket_protocol::blank_oauth_app());
    view::admin(ui, state);
}

fn open_oauth_app(ui: &App, state: &Shared, id: String) {
    let doc = state
        .borrow()
        .admin
        .oauth_apps
        .iter()
        .find(|doc| json_str(doc, "_id") == id)
        .cloned();
    let Some(doc) = doc else {
        return;
    };
    let Some(form) = zocket_protocol::oauth_app_form(&doc) else {
        return;
    };
    {
        let mut st = state.borrow_mut();
        st.admin.page = "oauth-app".into();
        st.admin.oauth_app_id = id;
    }
    seed_oauth_form(ui, state, &form);
    view::admin(ui, state);
}

fn seed_oauth_form(ui: &App, state: &Shared, form: &zocket_protocol::OAuthAppForm) {
    let (auth, token) = zocket_protocol::oauth_endpoints(&state.borrow().server);
    let fields = ui.global::<crate::AdminForm>();
    fields.set_oauth_name(form.name.clone().into());
    fields.set_oauth_redirect(form.redirect_uri.clone().into());
    fields.set_oauth_active(form.active);
    fields.set_oauth_client_id(form.client_id.clone().into());
    fields.set_oauth_client_secret(form.client_secret.clone().into());
    fields.set_oauth_auth_url(auth.into());
    fields.set_oauth_token_url(token.into());
}

fn save_oauth_app(ui: &App, state: &Shared) {
    let fields = ui.global::<crate::AdminForm>();
    let name = fields.get_oauth_name().to_string();
    let redirect = fields.get_oauth_redirect().to_string();
    let active = fields.get_oauth_active();
    let payload = match zocket_protocol::oauth_app_payload(&name, &redirect, active) {
        Ok(payload) => payload,
        Err(key) => {
            notice(ui, i18n::t(&state.borrow().lang, key));
            return;
        }
    };
    let id = state.borrow().admin.oauth_app_id.clone();
    if id.is_empty() {
        admin_method(
            ui,
            state,
            "addOAuthApp",
            zocket_protocol::add_oauth_app_params(&payload),
            "oauth-app",
            "add",
        );
    } else {
        admin_method(
            ui,
            state,
            "updateOAuthApp",
            zocket_protocol::update_oauth_app_params(&id, &payload),
            "oauth-app",
            "update",
        );
    }
}

fn confirm_delete_oauth_app(ui: &App, state: &Shared) {
    let lang = state.borrow().lang.clone();
    let id = state.borrow().admin.oauth_app_id.clone();
    if id.is_empty() {
        return;
    }
    show_modal(
        ui,
        state,
        "oauth-app-delete",
        &i18n::t(&lang, "Are_you_sure"),
        &i18n::t(&lang, "You_will_not_be_able_to_recover"),
        &i18n::t(&lang, "Yes_delete_it"),
        &i18n::t(&lang, "Cancel"),
        true,
        false,
        "",
    );
    state.borrow_mut().confirm = Some(("oauth-app-delete".into(), id));
}

fn load_admin_logs(state: &Shared) {
    if !state.borrow().can("view-logs") {
        return;
    }
    let gen = state.borrow().admin.logs_gen;
    let Some(session) = session(state) else {
        return;
    };
    background(
        move || {
            (
                gen,
                session
                    .subscribe("stdout", json!([]))
                    .map_err(|err| err.to_string()),
            )
        },
        finish_admin_logs,
    );
}

fn finish_admin_logs(ui: &App, state: &Shared, loaded: (u64, Result<Vec<Value>, String>)) {
    if state.borrow().admin.logs_gen != loaded.0 {
        return;
    }
    match loaded.1 {
        Ok(docs) => {
            let mut st = state.borrow_mut();
            st.admin.logs = docs;
            st.admin.logs_ready = true;
        }
        Err(err) => {
            state.borrow_mut().admin.logs_ready = true;
            notice(ui, err);
        }
    }
    view::admin(ui, state);
}

fn can_open_zapier(state: &Shared) -> bool {
    let st = state.borrow();
    zocket_protocol::integrations_show_zapier(
        st.can("manage-integrations"),
        st.can("manage-own-integrations"),
    )
}

/// Writes `additional/zapier.html`'s body and opens it in the system browser.
/// The script URL is JavaScript, so the browser would not show the widget.
fn open_zapier_embed(ui: &App, state: &Shared) {
    if !can_open_zapier(state) {
        return;
    }
    let path = std::env::temp_dir().join("zocket-zapier-embed.html");
    if let Err(err) = std::fs::write(&path, zocket_protocol::zapier_embed_html()) {
        notice(ui, err.to_string());
        return;
    }
    let url = zocket_protocol::zapier_embed_file_url(&path);
    background(
        move || opener::open(&url).map_err(|err| err.to_string()),
        |ui, _state, result| {
            if let Err(err) = result {
                notice(ui, err);
            }
        },
    );
}

fn admin_integration_command(ui: &App, state: &Shared, command: String) {
    match command.as_str() {
        "oauth-new" => open_new_oauth_app(ui, state),
        "oauth-back" => {
            state.borrow_mut().admin.page = "oauth-apps".into();
            view::admin(ui, state);
        }
        "oauth-save" => save_oauth_app(ui, state),
        "oauth-delete" => confirm_delete_oauth_app(ui, state),
        "cloud-email" => {
            let email = ui
                .global::<crate::AdminForm>()
                .get_cloud_email()
                .to_string();
            admin_method(
                ui,
                state,
                "cloud:updateEmail",
                zocket_protocol::cloud_update_email_params(&email),
                "cloud-email",
                "",
            );
        }
        "cloud-connect" => {
            let token = ui
                .global::<crate::AdminForm>()
                .get_cloud_token()
                .to_string();
            admin_method(
                ui,
                state,
                "cloud:connectWorkspace",
                zocket_protocol::cloud_connect_params(&token),
                "cloud-connect",
                "",
            );
        }
        "cloud-login" => admin_method(
            ui,
            state,
            "cloud:getOAuthAuthorizationUrl",
            json!([]),
            "cloud-login",
            "",
        ),
        "cloud-wizard" => admin_go(ui, state, "group".into(), "Setup_Wizard".into()),
        "back" => {
            state.borrow_mut().admin.page = "integrations".into();
            view::admin(ui, state);
        }
        "new" => {
            state.borrow_mut().admin.page = "integration-new".into();
            view::admin(ui, state);
        }
        "zapier" => {
            if !can_open_zapier(state) {
                return;
            }
            state.borrow_mut().admin.page = zocket_protocol::ZAPIER_PAGE.into();
            view::admin(ui, state);
        }
        "zapier-open" => open_zapier_embed(ui, state),
        "incoming" => open_blank_integration(ui, state, true),
        "outgoing" => open_blank_integration(ui, state, false),
        "event" => view::admin(ui, state),
        "save" => save_admin_integration(ui, state),
        "history" => open_outgoing_history(ui, state),
        "back-detail" => {
            state.borrow_mut().admin.page = "integration".into();
            view::admin(ui, state);
            seed_integration_form(ui, state);
        }
        "clear-history" => clear_outgoing_history(ui, state),
        "history-more" => load_more_outgoing_history(ui, state),
        "delete" => {
            let lang = state.borrow().lang.clone();
            let id = state.borrow().admin.integration_id.clone();
            show_modal(
                ui,
                state,
                "integration-delete",
                &i18n::t(&lang, "Are_you_sure"),
                &i18n::t(&lang, "Yes_delete_it"),
                &i18n::t(&lang, "Yes_delete_it"),
                &i18n::t(&lang, "Cancel"),
                true,
                false,
                "",
            );
            state.borrow_mut().confirm = Some(("integration-delete".into(), id));
        }
        other if other.starts_with("replay:") => {
            replay_outgoing_history(ui, state, other["replay:".len()..].to_string());
        }
        other if other.starts_with("toggle:") => {
            let id = other["toggle:".len()..].to_string();
            if !id.is_empty() {
                let mut st = state.borrow_mut();
                if !st.admin.history_open.remove(&id) {
                    st.admin.history_open.insert(id);
                }
            }
            view::admin(ui, state);
        }
        _ => {}
    }
}

fn open_outgoing_history(ui: &App, state: &Shared) {
    let (id, allowed) = {
        let st = state.borrow();
        let id = st.admin.integration_id.clone();
        let doc = st
            .admin
            .integrations
            .iter()
            .find(|doc| json_str(doc, "_id") == id);
        let user_id = st
            .me
            .get("_id")
            .and_then(|value| value.as_str())
            .filter(|id| !id.is_empty())
            .map(str::to_string)
            .or_else(|| {
                st.session
                    .as_ref()
                    .map(|session| session.auth().user_id.clone())
            })
            .unwrap_or_default();
        (
            id,
            zocket_protocol::outgoing_history_allowed(doc, st.can("manage-integrations"), &user_id),
        )
    };
    if id.is_empty() || !allowed {
        notice(ui, i18n::t(&state.borrow().lang, "No_integration_found"));
        state.borrow_mut().admin.page = "integrations".into();
        view::admin(ui, state);
        return;
    }
    {
        let mut st = state.borrow_mut();
        st.admin.page = "integration-history".into();
        st.admin.history.clear();
        st.admin.history_open.clear();
        st.admin.history_limit = zocket_protocol::INTEGRATION_HISTORY_PAGE;
        st.admin.history_ready = false;
        st.admin.history_loading = true;
        st.admin.history_gen = st.admin.history_gen.wrapping_add(1);
    }
    view::admin(ui, state);
    load_admin_history(state);
}

fn load_more_outgoing_history(ui: &App, state: &Shared) {
    let more = {
        let st = state.borrow();
        st.admin.page == "integration-history"
            && !st.admin.history_loading
            && st.admin.history_ready
            && zocket_protocol::integration_history_more(
                st.admin.history.len(),
                st.admin.history_limit,
            )
    };
    if !more {
        return;
    }
    {
        let mut st = state.borrow_mut();
        st.admin.history_limit += zocket_protocol::INTEGRATION_HISTORY_PAGE;
        st.admin.history_loading = true;
        st.admin.history_gen = st.admin.history_gen.wrapping_add(1);
    }
    view::admin(ui, state);
    load_admin_history(state);
}

fn admin_history_scrolled(
    ui: &App,
    state: &Shared,
    previous: f32,
    y: f32,
    visible: f32,
    content: f32,
) {
    if state.borrow().admin.page != "integration-history" {
        return;
    }
    if !scroll::reached_bottom(previous, y, visible, content) {
        return;
    }
    load_more_outgoing_history(ui, state);
}

fn clear_outgoing_history(ui: &App, state: &Shared) {
    if state.borrow().admin.page != "integration-history" || state.borrow().admin.busy {
        return;
    }
    let id = state.borrow().admin.integration_id.clone();
    if id.is_empty() {
        return;
    }
    admin_method(
        ui,
        state,
        "clearIntegrationHistory",
        zocket_protocol::clear_integration_history_params(&id),
        "history-clear",
        &id,
    );
}

fn replay_outgoing_history(ui: &App, state: &Shared, history_id: String) {
    if state.borrow().admin.page != "integration-history"
        || state.borrow().admin.busy
        || history_id.is_empty()
    {
        return;
    }
    let id = state.borrow().admin.integration_id.clone();
    if id.is_empty() {
        return;
    }
    admin_method(
        ui,
        state,
        "replayOutgoingIntegration",
        zocket_protocol::replay_outgoing_integration_params(&id, &history_id),
        "history-replay",
        &history_id,
    );
}

fn load_admin_history(state: &Shared) {
    let (gen, id, limit) = {
        let st = state.borrow();
        (
            st.admin.history_gen,
            st.admin.integration_id.clone(),
            st.admin.history_limit,
        )
    };
    if id.is_empty() {
        return;
    }
    let Some(session) = session(state) else {
        return;
    };
    background(
        move || {
            (
                gen,
                session
                    .subscribe(
                        "integrationHistory",
                        zocket_protocol::integration_history_params(&id, limit),
                    )
                    .map_err(|err| err.to_string()),
            )
        },
        finish_admin_history,
    );
}

fn reload_outgoing_history(state: &Shared) {
    if state.borrow().admin.page != "integration-history" {
        return;
    }
    {
        let mut st = state.borrow_mut();
        st.admin.history_loading = true;
        st.admin.history_gen = st.admin.history_gen.wrapping_add(1);
    }
    load_admin_history(state);
}

fn finish_admin_history(ui: &App, state: &Shared, loaded: (u64, Result<Vec<Value>, String>)) {
    if state.borrow().admin.history_gen != loaded.0 {
        return;
    }
    match loaded.1 {
        Ok(docs) => {
            let mut st = state.borrow_mut();
            st.admin.history = docs;
            st.admin.history_ready = true;
            st.admin.history_loading = false;
        }
        Err(err) => {
            let mut st = state.borrow_mut();
            st.admin.history_ready = true;
            st.admin.history_loading = false;
            drop(st);
            notice(ui, err);
        }
    }
    view::admin(ui, state);
}

fn open_blank_integration(ui: &App, state: &Shared, incoming: bool) {
    let form = ui.global::<crate::AdminForm>();
    form.set_int_name(String::new().into());
    form.set_int_channel(String::new().into());
    form.set_int_username(String::new().into());
    form.set_int_alias(String::new().into());
    form.set_int_emoji(String::new().into());
    form.set_int_avatar(String::new().into());
    form.set_int_script(String::new().into());
    form.set_int_enabled(true);
    form.set_int_script_on(false);
    form.set_int_event(String::new().into());
    form.set_int_urls(String::new().into());
    form.set_int_token(String::new().into());
    form.set_int_words(String::new().into());
    form.set_int_target(String::new().into());
    form.set_int_impersonate(false);
    form.set_int_anywhere(false);
    form.set_int_edits(false);
    form.set_int_retry(false);
    form.set_int_retry_count("6".into());
    form.set_int_retry_delay("powers-of-ten".into());
    {
        let mut st = state.borrow_mut();
        st.admin.page = "integration".into();
        st.admin.integration_incoming = incoming;
        st.admin.integration_id.clear();
    }
    view::admin(ui, state);
}

fn open_admin_integration(ui: &App, state: &Shared, id: String) {
    let incoming = state
        .borrow()
        .admin
        .integrations
        .iter()
        .any(|doc| json_str(doc, "_id") == id && json_str(doc, "type") == "webhook-incoming");
    state.borrow_mut().admin.integration_id = id;
    state.borrow_mut().admin.integration_incoming = incoming;
    state.borrow_mut().admin.page = "integration".into();
    seed_integration_form(ui, state);
    view::admin(ui, state);
}

fn seed_integration_form(ui: &App, state: &Shared) {
    let doc = {
        let st = state.borrow();
        st.admin
            .integrations
            .iter()
            .find(|doc| json_str(doc, "_id") == st.admin.integration_id)
            .cloned()
    };
    let Some(doc) = doc else { return };
    let form = ui.global::<crate::AdminForm>();
    form.set_int_name(json_str(&doc, "name").into());
    form.set_int_channel(json_str(&doc, "channel").into());
    form.set_int_username(json_str(&doc, "username").into());
    form.set_int_alias(json_str(&doc, "alias").into());
    form.set_int_emoji(json_str(&doc, "emoji").into());
    form.set_int_avatar(json_str(&doc, "avatar").into());
    form.set_int_script(json_str(&doc, "script").into());
    form.set_int_enabled(
        doc.get("enabled")
            .and_then(|value| value.as_bool())
            .unwrap_or(false),
    );
    form.set_int_script_on(
        doc.get("scriptEnabled")
            .and_then(|value| value.as_bool())
            .unwrap_or(false),
    );
    form.set_int_event(json_str(&doc, "event").into());
    let urls = doc
        .get("urls")
        .and_then(|value| value.as_array())
        .map(|list| {
            list.iter()
                .filter_map(|item| item.as_str())
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_default();
    form.set_int_urls(urls.into());
    form.set_int_token(json_str(&doc, "token").into());
    let words = doc
        .get("triggerWords")
        .and_then(|value| value.as_array())
        .map(|list| {
            list.iter()
                .filter_map(|item| item.as_str())
                .collect::<Vec<_>>()
                .join(",")
        })
        .unwrap_or_default();
    form.set_int_words(words.into());
    form.set_int_target(json_str(&doc, "targetRoom").into());
    form.set_int_impersonate(
        doc.get("impersonateUser")
            .and_then(|value| value.as_bool())
            .unwrap_or(false),
    );
    form.set_int_anywhere(
        doc.get("triggerWordAnywhere")
            .and_then(|value| value.as_bool())
            .unwrap_or(false),
    );
    form.set_int_edits(
        doc.get("runOnEdits")
            .and_then(|value| value.as_bool())
            .unwrap_or(false),
    );
    form.set_int_retry(
        doc.get("retryFailedCalls")
            .and_then(|value| value.as_bool())
            .unwrap_or(false),
    );
    let count = doc
        .get("retryCount")
        .and_then(|value| value.as_i64())
        .map(|count| count.to_string())
        .unwrap_or_else(|| "6".into());
    form.set_int_retry_count(count.into());
    let delay = json_str(&doc, "retryDelay");
    form.set_int_retry_delay(
        (if delay.is_empty() {
            "powers-of-ten"
        } else {
            &delay
        })
        .into(),
    );
}

fn save_admin_integration(ui: &App, state: &Shared) {
    let form = ui.global::<crate::AdminForm>();
    let incoming = state.borrow().admin.integration_incoming;
    let id = state.borrow().admin.integration_id.clone();
    let lang = state.borrow().lang.clone();
    let result = if incoming {
        zocket_protocol::incoming_integration(zocket_protocol::IncomingDraft {
            enabled: form.get_int_enabled(),
            name: &form.get_int_name(),
            channel: &form.get_int_channel(),
            username: &form.get_int_username(),
            alias: &form.get_int_alias(),
            emoji: &form.get_int_emoji(),
            avatar: &form.get_int_avatar(),
            script_enabled: form.get_int_script_on(),
            script: &form.get_int_script(),
        })
    } else {
        zocket_protocol::outgoing_integration(zocket_protocol::OutgoingDraft {
            event: &form.get_int_event(),
            enabled: form.get_int_enabled(),
            name: &form.get_int_name(),
            channel: &form.get_int_channel(),
            username: &form.get_int_username(),
            alias: &form.get_int_alias(),
            emoji: &form.get_int_emoji(),
            avatar: &form.get_int_avatar(),
            urls: &form.get_int_urls(),
            token: &form.get_int_token(),
            script_enabled: form.get_int_script_on(),
            script: &form.get_int_script(),
            impersonate: form.get_int_impersonate(),
            words: &form.get_int_words(),
            word_anywhere: form.get_int_anywhere(),
            run_on_edits: form.get_int_edits(),
            target_room: &form.get_int_target(),
            retry: form.get_int_retry(),
            retry_count: &form.get_int_retry_count(),
            retry_delay: &form.get_int_retry_delay(),
        })
    };
    let body = match result {
        Ok(body) => body,
        Err(key) => {
            let message = if key == "Channel" || key == "TargetRoom" {
                i18n::tf(
                    &lang,
                    "error-the-field-is-required",
                    &[("field", &i18n::t(&lang, key))],
                )
            } else if key == "Event_Trigger" {
                i18n::t(&lang, "Event_Trigger_Description")
            } else {
                i18n::t(&lang, key)
            };
            notice(ui, message);
            return;
        }
    };
    if id.is_empty() {
        let method = if incoming {
            "addIncomingIntegration"
        } else {
            "addOutgoingIntegration"
        };
        admin_method(ui, state, method, json!([body]), "integration", "add");
    } else {
        let method = if incoming {
            "updateIncomingIntegration"
        } else {
            "updateOutgoingIntegration"
        };
        admin_method(ui, state, method, json!([id, body]), "integration", "edit");
    }
}

fn send_admin_mail(ui: &App, state: &Shared) {
    if !state.borrow().can("access-mailer") {
        return;
    }
    let form = ui.global::<crate::AdminForm>();
    let lang = state.borrow().lang.clone();
    match zocket_protocol::mailer_params(
        &form.get_mail_from(),
        &form.get_mail_subject(),
        &form.get_mail_body(),
        form.get_mail_dry(),
        &form.get_mail_query(),
    ) {
        Ok(params) => admin_method(ui, state, "Mailer.sendMail", params, "mailer", ""),
        Err(key) => notice(ui, i18n::t(&lang, key)),
    }
}

fn finish_admin_settings(ui: &App, state: &Shared, loaded: (u64, Result<Value, String>)) {
    if state.borrow().admin.settings_gen != loaded.0 {
        return;
    }
    let error = match loaded.1 {
        Ok(value) => {
            let mut st = state.borrow_mut();
            st.admin.settings = value.as_array().cloned().unwrap_or_default();
            st.admin.settings_ready = true;
            None
        }
        Err(err) => {
            state.borrow_mut().admin.settings_ready = true;
            Some(err)
        }
    };
    view::admin(ui, state);
    if let Some(err) = error {
        notice(ui, err);
    }
}

fn admin_emoji_command(ui: &App, state: &Shared, command: String) {
    if state.borrow().admin.busy && !matches!(command.as_str(), "close" | "cancel" | "file") {
        return;
    }
    match command.as_str() {
        "add" => open_admin_emoji_add(ui, state),
        "edit" => open_admin_emoji_edit(ui, state),
        "close" | "cancel" => close_admin_panel(ui, state),
        "save" => save_admin_emoji(ui, state),
        "delete" => confirm_admin_emoji_delete(ui, state),
        "file" => pick_admin_emoji_file(ui, state),
        _ => {}
    }
}

fn open_admin_emoji(ui: &App, state: &Shared, id: String) {
    if state.borrow().admin.busy || state.borrow().admin.page != "emoji" {
        return;
    }
    let doc = state
        .borrow()
        .admin
        .emojis
        .iter()
        .find(|doc| json_id(doc) == id)
        .cloned();
    let Some(doc) = doc else {
        return;
    };
    {
        let mut st = state.borrow_mut();
        st.admin.selected_id = id;
        st.admin.selected = doc;
        st.admin.panel = "emoji-info".into();
        st.admin.emoji_file = None;
    }
    view::admin(ui, state);
}

fn open_admin_emoji_add(ui: &App, state: &Shared) {
    if !state.borrow().can("manage-emoji") {
        return;
    }
    ui.set_admin_emoji_name(String::new().into());
    ui.set_admin_emoji_aliases(String::new().into());
    {
        let mut st = state.borrow_mut();
        st.admin.panel = "emoji-add".into();
        st.admin.selected_id.clear();
        st.admin.selected = Value::Null;
        st.admin.emoji_file = None;
    }
    view::admin(ui, state);
}

fn open_admin_emoji_edit(ui: &App, state: &Shared) {
    if !state.borrow().can("manage-emoji") || state.borrow().admin.panel != "emoji-info" {
        return;
    }
    let doc = state.borrow().admin.selected.clone();
    if json_id(&doc).is_empty() {
        return;
    }
    let aliases = zocket_protocol::admin_emoji_list(std::slice::from_ref(&doc), "", 1)
        .0
        .into_iter()
        .next()
        .map(|row| row.aliases)
        .unwrap_or_default();
    ui.set_admin_emoji_name(json_str(&doc, "name").into());
    ui.set_admin_emoji_aliases(aliases.into());
    {
        let mut st = state.borrow_mut();
        st.admin.panel = "emoji-edit".into();
        st.admin.emoji_file = None;
    }
    view::admin(ui, state);
}

fn pick_admin_emoji_file(_ui: &App, state: &Shared) {
    let panel = state.borrow().admin.panel.clone();
    if !matches!(panel.as_str(), "emoji-add" | "emoji-edit") {
        return;
    }
    // Dialog on the UI thread. Cancel leaves the form alone.
    let Some(path) = rfd::FileDialog::new().pick_file() else {
        return;
    };
    background(
        move || load_emoji_file(&path),
        |ui, state, picked| match picked {
            Ok(file) => {
                let panel = state.borrow().admin.panel.clone();
                if matches!(panel.as_str(), "emoji-add" | "emoji-edit") {
                    state.borrow_mut().admin.emoji_file = Some(file);
                    view::admin(ui, state);
                }
            }
            Err(err) => notice(ui, err),
        },
    );
}

fn load_emoji_file(path: &std::path::Path) -> Result<EmojiFile, String> {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .filter(|name| !name.is_empty())
        .ok_or_else(|| path.display().to_string())?;
    let bytes = std::fs::read(path).map_err(|err| err.to_string())?;
    let mime = zocket_protocol::mime_from_name(&name)
        .unwrap_or("")
        .to_string();
    Ok(EmojiFile { name, mime, bytes })
}

fn save_admin_emoji(ui: &App, state: &Shared) {
    if !state.borrow().can("manage-emoji") {
        return;
    }
    let panel = state.borrow().admin.panel.clone();
    if !matches!(panel.as_str(), "emoji-add" | "emoji-edit") {
        return;
    }
    let creating = panel == "emoji-add";
    let (id, previous_name, previous_extension, file) = {
        let st = state.borrow();
        let id = if creating {
            String::new()
        } else {
            st.admin.selected_id.clone()
        };
        let previous_name = json_str(&st.admin.selected, "name");
        let previous_extension = json_str(&st.admin.selected, "extension");
        let file = st.admin.emoji_file.clone();
        (id, previous_name, previous_extension, file)
    };
    let name = ui.get_admin_emoji_name().to_string();
    let aliases = ui.get_admin_emoji_aliases().to_string();
    let draft = zocket_protocol::EmojiDraft {
        id: &id,
        previous_name: &previous_name,
        previous_extension: &previous_extension,
        name: &name,
        aliases: &aliases,
        file_name: file.as_ref().map(|file| file.name.as_str()).unwrap_or(""),
        file_type: file.as_ref().map(|file| file.mime.as_str()).unwrap_or(""),
    };
    match zocket_protocol::prepare_emoji(&draft) {
        Err(err) => {
            let lang = state.borrow().lang.clone();
            notice(ui, emoji_form_message(&lang, &err));
        }
        Ok(prepared) => {
            state.borrow_mut().admin.emoji_upload =
                file.filter(|_| prepared.new_file).map(|file| EmojiUpload {
                    file,
                    data: prepared.data.clone(),
                });
            admin_method(
                ui,
                state,
                "insertOrUpdateEmoji",
                json!([prepared.data]),
                "emoji-save",
                if creating { "add" } else { "edit" },
            );
        }
    }
}

fn emoji_form_message(lang: &str, err: &zocket_protocol::EmojiFormError) -> String {
    let mut parts: Vec<String> = err
        .missing
        .iter()
        .map(|field| {
            i18n::plain(&i18n::tf(
                lang,
                "error-the-field-is-required",
                &[("field", &i18n::t(lang, field))],
            ))
        })
        .collect();
    if err.bad_type {
        parts.push(i18n::t(lang, "error-invalid-file-type"));
    }
    parts.join(" ")
}

fn confirm_admin_emoji_delete(ui: &App, state: &Shared) {
    if !state.borrow().can("manage-emoji") || state.borrow().admin.panel != "emoji-info" {
        return;
    }
    let id = state.borrow().admin.selected_id.clone();
    if id.is_empty() {
        return;
    }
    let lang = state.borrow().lang.clone();
    show_modal(
        ui,
        state,
        "emoji-delete",
        &i18n::t(&lang, "Are_you_sure"),
        &i18n::t(&lang, "Custom_Emoji_Delete_Warning"),
        &i18n::t(&lang, "Yes_delete_it"),
        &i18n::t(&lang, "Cancel"),
        true,
        false,
        "",
    );
    state.borrow_mut().confirm = Some(("emoji-delete".into(), id));
}

fn run_admin_emoji_delete(ui: &App, state: &Shared, id: &str) {
    if id.is_empty() || !state.borrow().can("manage-emoji") {
        return;
    }
    admin_method(
        ui,
        state,
        "deleteEmojiCustom",
        zocket_protocol::delete_emoji_custom_params(id),
        "emoji-delete",
        id,
    );
}

fn admin_sound_command(ui: &App, state: &Shared, command: String) {
    if state.borrow().admin.busy && !matches!(command.as_str(), "close" | "cancel" | "file") {
        return;
    }
    match command.as_str() {
        "add" => open_admin_sound_add(ui, state),
        "edit" => open_admin_sound_edit(ui, state),
        "close" | "cancel" => close_admin_panel(ui, state),
        "save" => save_admin_sound(ui, state),
        "delete" => confirm_admin_sound_delete(ui, state),
        "file" => pick_admin_sound_file(ui, state),
        _ => {}
    }
}

fn open_admin_sound(ui: &App, state: &Shared, id: String) {
    if state.borrow().admin.busy || state.borrow().admin.page != "sounds" {
        return;
    }
    let doc = state
        .borrow()
        .admin
        .sounds
        .iter()
        .find(|doc| json_id(doc) == id)
        .cloned();
    let Some(doc) = doc else {
        return;
    };
    {
        let mut st = state.borrow_mut();
        st.admin.selected_id = id;
        st.admin.selected = doc;
        st.admin.panel = "sound-info".into();
        st.admin.sound_file = None;
    }
    view::admin(ui, state);
}

fn open_admin_sound_add(ui: &App, state: &Shared) {
    if !state.borrow().can("manage-sounds") {
        return;
    }
    ui.set_admin_sound_name(String::new().into());
    {
        let mut st = state.borrow_mut();
        st.admin.panel = "sound-add".into();
        st.admin.selected_id.clear();
        st.admin.selected = Value::Null;
        st.admin.sound_file = None;
    }
    view::admin(ui, state);
}

fn open_admin_sound_edit(ui: &App, state: &Shared) {
    if !state.borrow().can("manage-sounds") || state.borrow().admin.panel != "sound-info" {
        return;
    }
    let doc = state.borrow().admin.selected.clone();
    if json_id(&doc).is_empty() {
        return;
    }
    ui.set_admin_sound_name(json_str(&doc, "name").into());
    {
        let mut st = state.borrow_mut();
        st.admin.panel = "sound-edit".into();
        st.admin.sound_file = None;
    }
    view::admin(ui, state);
}

fn pick_admin_sound_file(_ui: &App, state: &Shared) {
    let panel = state.borrow().admin.panel.clone();
    if !matches!(panel.as_str(), "sound-add" | "sound-edit") {
        return;
    }
    // Same as the emoji picker: the dialog belongs on the UI thread.
    let Some(path) = rfd::FileDialog::new()
        .add_filter("MP3", &["mp3"])
        .pick_file()
    else {
        return;
    };
    background(
        move || load_sound_file(&path),
        |ui, state, picked| match picked {
            Ok(file) => {
                let panel = state.borrow().admin.panel.clone();
                if matches!(panel.as_str(), "sound-add" | "sound-edit") {
                    state.borrow_mut().admin.sound_file = Some(file);
                    view::admin(ui, state);
                }
            }
            Err(err) => notice(ui, err),
        },
    );
}

fn load_sound_file(path: &std::path::Path) -> Result<SoundFile, String> {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .filter(|name| !name.is_empty())
        .ok_or_else(|| path.display().to_string())?;
    let bytes = std::fs::read(path).map_err(|err| err.to_string())?;
    let mime = zocket_protocol::mime_from_name(&name)
        .unwrap_or("")
        .to_string();
    Ok(SoundFile { name, mime, bytes })
}

fn save_admin_sound(ui: &App, state: &Shared) {
    if !state.borrow().can("manage-sounds") {
        return;
    }
    let panel = state.borrow().admin.panel.clone();
    if !matches!(panel.as_str(), "sound-add" | "sound-edit") {
        return;
    }
    let creating = panel == "sound-add";
    let (id, previous_name, previous_extension, file) = {
        let st = state.borrow();
        let id = if creating {
            String::new()
        } else {
            st.admin.selected_id.clone()
        };
        let previous_name = json_str(&st.admin.selected, "name");
        let previous_extension = json_str(&st.admin.selected, "extension");
        let file = st.admin.sound_file.clone();
        (id, previous_name, previous_extension, file)
    };
    let name = ui.get_admin_sound_name().to_string();
    let draft = zocket_protocol::SoundDraft {
        id: &id,
        previous_name: &previous_name,
        previous_extension: &previous_extension,
        name: &name,
        file_name: file.as_ref().map(|file| file.name.as_str()).unwrap_or(""),
        file_type: file.as_ref().map(|file| file.mime.as_str()).unwrap_or(""),
    };
    match zocket_protocol::prepare_sound(&draft) {
        Err(err) => {
            let lang = state.borrow().lang.clone();
            notice(ui, sound_form_message(&lang, &err));
        }
        Ok(prepared) => {
            state.borrow_mut().admin.sound_upload =
                file.filter(|_| prepared.new_file).map(|file| SoundUpload {
                    file,
                    data: prepared.data.clone(),
                });
            admin_method(
                ui,
                state,
                "insertOrUpdateSound",
                json!([prepared.data]),
                "sound-save",
                if creating { "add" } else { "edit" },
            );
        }
    }
}

fn sound_form_message(lang: &str, err: &zocket_protocol::SoundFormError) -> String {
    let mut parts: Vec<String> = err
        .missing
        .iter()
        .map(|field| {
            i18n::plain(&i18n::tf(
                lang,
                "error-the-field-is-required",
                &[("field", &i18n::t(lang, field))],
            ))
        })
        .collect();
    if err.bad_type {
        parts.push(i18n::t(lang, "error-invalid-file-type"));
    }
    parts.join(" ")
}

fn confirm_admin_sound_delete(ui: &App, state: &Shared) {
    if !state.borrow().can("manage-sounds") || state.borrow().admin.panel != "sound-info" {
        return;
    }
    let id = state.borrow().admin.selected_id.clone();
    if id.is_empty() {
        return;
    }
    let lang = state.borrow().lang.clone();
    show_modal(
        ui,
        state,
        "sound-delete",
        &i18n::t(&lang, "Are_you_sure"),
        &i18n::t(&lang, "Custom_Sound_Delete_Warning"),
        &i18n::t(&lang, "Yes_delete_it"),
        &i18n::t(&lang, "Cancel"),
        true,
        false,
        "",
    );
    state.borrow_mut().confirm = Some(("sound-delete".into(), id));
}

fn run_admin_sound_delete(ui: &App, state: &Shared, id: &str) {
    if id.is_empty() || !state.borrow().can("manage-sounds") {
        return;
    }
    admin_method(
        ui,
        state,
        "deleteCustomSound",
        zocket_protocol::delete_custom_sound_params(id),
        "sound-delete",
        id,
    );
}

fn play_admin_sound(state: &Shared, id: String) {
    if state.borrow().admin.page != "sounds" {
        return;
    }
    let doc = state
        .borrow()
        .admin
        .sounds
        .iter()
        .find(|doc| json_id(doc) == id)
        .cloned();
    let Some(doc) = doc else {
        return;
    };
    let extension = json_str(&doc, "extension");
    let path = zocket_protocol::custom_sound_asset_path(&id, &extension);
    let Some(session) = session(state) else {
        return;
    };
    background(
        move || {
            session
                .get_bytes(&path)
                .ok()
                .map(|fetched| (extension, fetched.bytes))
        },
        |_ui, _state, loaded| {
            if let Some((extension, bytes)) = loaded {
                sound::play_file(&bytes, &extension);
            }
        },
    );
}

fn admin_user_command(ui: &App, state: &Shared, command: String) {
    let (emoji, sound) = {
        let st = state.borrow();
        (
            st.admin.page == "emoji" || st.admin.panel.starts_with("emoji-"),
            st.admin.page == "sounds" || st.admin.panel.starts_with("sound-"),
        )
    };
    if emoji {
        admin_emoji_command(ui, state, command);
        return;
    }
    if sound {
        admin_sound_command(ui, state, command);
        return;
    }
    if state.borrow().admin.busy && !matches!(command.as_str(), "close" | "cancel") {
        return;
    }
    match command.as_str() {
        "add" => open_admin_add(ui, state),
        "invite" => open_admin_invite(ui, state),
        "close" => close_admin_panel(ui, state),
        "cancel" => cancel_admin_panel(ui, state),
        "edit" => open_admin_edit(ui, state),
        "save" => save_admin_user(ui, state),
        "send" => send_admin_invite(ui, state),
        "random" => ui.set_admin_password(zocket_protocol::random_password().into()),
        "delete" => confirm_admin_delete(ui, state),
        "admin" => set_admin_flag(ui, state, true),
        "unadmin" => set_admin_flag(ui, state, false),
        "activate" => set_admin_active(ui, state, true),
        "deactivate" => set_admin_active(ui, state, false),
        other => {
            if let Some(role) = other.strip_prefix("role+") {
                change_admin_role(ui, state, role, true);
            } else if let Some(role) = other.strip_prefix("role-") {
                change_admin_role(ui, state, role, false);
            }
        }
    }
}

fn open_admin_user(ui: &App, state: &Shared, id: String) {
    if state.borrow().admin.busy || state.borrow().admin.page != "users" {
        return;
    }
    let doc = state
        .borrow()
        .admin
        .users
        .iter()
        .find(|doc| json_id(doc) == id)
        .cloned();
    let Some(doc) = doc else {
        return;
    };
    let username = json_str(&doc, "username");
    {
        let mut st = state.borrow_mut();
        st.admin.selected_id = id;
        st.admin.selected = doc;
        st.admin.panel = "info".into();
        st.admin.detail_gen = st.admin.detail_gen.wrapping_add(1);
    }
    view::admin(ui, state);
    refresh_admin_user(state, &username);
    load_admin_roles(state);
}

fn open_admin_add(ui: &App, state: &Shared) {
    if !state.borrow().can("create-user") {
        return;
    }
    ui.set_admin_name(String::new().into());
    ui.set_admin_username(String::new().into());
    ui.set_admin_email(String::new().into());
    ui.set_admin_password(String::new().into());
    ui.set_admin_verified(false);
    ui.set_admin_require_change(true);
    ui.set_admin_join_default(true);
    ui.set_admin_welcome(true);
    {
        let mut st = state.borrow_mut();
        st.admin.form_roles.clear();
        st.admin.panel = "add".into();
        st.admin.selected_id.clear();
    }
    view::admin(ui, state);
    load_admin_roles(state);
}

fn open_admin_invite(ui: &App, state: &Shared) {
    if !state.borrow().can("bulk-register-user") {
        return;
    }
    ui.set_admin_invite(String::new().into());
    {
        let mut st = state.borrow_mut();
        st.admin.invited.clear();
        st.admin.panel = "invite".into();
    }
    view::admin(ui, state);
}

fn open_admin_edit(ui: &App, state: &Shared) {
    if !state.borrow().can("edit-other-user-info") {
        return;
    }
    let doc = state.borrow().admin.selected.clone();
    if json_id(&doc).is_empty() {
        return;
    }
    let (email, verified) = primary_email(&doc);
    ui.set_admin_name(json_str(&doc, "name").into());
    ui.set_admin_username(json_str(&doc, "username").into());
    ui.set_admin_email(email.into());
    ui.set_admin_password(String::new().into());
    ui.set_admin_verified(verified);
    ui.set_admin_require_change(
        doc.get("requirePasswordChange")
            .and_then(|value| value.as_bool())
            .unwrap_or(false),
    );
    ui.set_admin_join_default(false);
    ui.set_admin_welcome(false);
    {
        let mut st = state.borrow_mut();
        st.admin.form_roles = json_strings(&doc, "roles");
        st.admin.panel = "edit".into();
    }
    view::admin(ui, state);
    load_admin_roles(state);
}

fn close_admin_panel(ui: &App, state: &Shared) {
    {
        let mut st = state.borrow_mut();
        if st.admin.panel.starts_with("emoji-") {
            st.admin.selected_id.clear();
            st.admin.selected = Value::Null;
            st.admin.emoji_file = None;
        }
        if st.admin.panel.starts_with("sound-") {
            st.admin.selected_id.clear();
            st.admin.selected = Value::Null;
            st.admin.sound_file = None;
        }
        st.admin.panel.clear();
        st.admin.room_field.clear();
        st.admin.room_choice.clear();
        st.admin.room_owner.clear();
        st.admin.detail_gen = st.admin.detail_gen.wrapping_add(1);
    }
    view::admin(ui, state);
}

fn cancel_admin_panel(ui: &App, state: &Shared) {
    if state.borrow().admin.panel == "edit" {
        state.borrow_mut().admin.panel = "info".into();
        view::admin(ui, state);
    } else {
        close_admin_panel(ui, state);
    }
}

fn open_admin_room(ui: &App, state: &Shared, id: String) {
    if state.borrow().admin.busy || state.borrow().admin.page != "rooms" {
        return;
    }
    let doc = state
        .borrow()
        .admin
        .rooms
        .iter()
        .find(|doc| json_id(doc) == id)
        .cloned();
    let Some(doc) = doc else {
        return;
    };
    {
        let mut st = state.borrow_mut();
        st.admin.selected_id = id.clone();
        st.admin.selected = doc;
        st.admin.panel = "room".into();
        st.admin.room_field.clear();
        st.admin.room_choice.clear();
        st.admin.room_owner.clear();
        st.admin.room_owner_gen = st.admin.room_owner_gen.wrapping_add(1);
    }
    view::admin(ui, state);
    load_admin_room_owner(state, &id);
}

fn admin_room_command(ui: &App, state: &Shared, command: String) {
    if state.borrow().admin.panel != "room" {
        return;
    }
    if state.borrow().admin.busy && !matches!(command.as_str(), "close" | "cancel") {
        return;
    }
    if let Some(field) = command.strip_prefix("edit:") {
        begin_admin_room_edit(ui, state, field);
    } else if let Some(value) = command.strip_prefix("choice:") {
        state.borrow_mut().admin.room_choice = value.to_string();
        view::admin(ui, state);
    } else {
        match command.as_str() {
            "close" => close_admin_panel(ui, state),
            "cancel" => {
                state.borrow_mut().admin.room_field.clear();
                view::admin(ui, state);
            }
            "save" => save_admin_room(ui, state),
            "delete" => confirm_admin_room_delete(ui, state),
            _ => {}
        }
    }
}

fn begin_admin_room_edit(ui: &App, state: &Shared, field: &str) {
    if state.borrow().admin.room_field == field {
        return;
    }
    let (facts, owner, can_edit, can_view) = {
        let st = state.borrow();
        (
            zocket_protocol::admin_room_facts(&st.admin.selected),
            st.admin.room_owner.clone(),
            st.can("edit-room"),
            st.can("view-room-administration"),
        )
    };
    let Some(facts) = facts else {
        return;
    };
    let lines = zocket_protocol::admin_room_lines(&facts, &owner, can_edit, can_view);
    let Some(line) = lines.iter().find(|line| line.id == field && line.editable) else {
        return;
    };
    if line.kind == "text" {
        let draft = if field == "roomName" {
            facts.name.clone()
        } else {
            facts.topic.clone()
        };
        ui.set_admin_room_draft(draft.into());
    }
    {
        let mut st = state.borrow_mut();
        st.admin.room_field = field.to_string();
        st.admin.room_choice = zocket_protocol::admin_room_choice(&facts, field);
    }
    view::admin(ui, state);
}

fn save_admin_room(ui: &App, state: &Shared) {
    let (field, facts, choice, can_edit, validation) = {
        let st = state.borrow();
        (
            st.admin.room_field.clone(),
            zocket_protocol::admin_room_facts(&st.admin.selected),
            st.admin.room_choice.clone(),
            st.can("edit-room"),
            st.setting_str("UTF8_Names_Validation", "[0-9a-zA-Z-_.]+"),
        )
    };
    let Some(facts) = facts else {
        return;
    };
    if field.is_empty() {
        return;
    }
    let raw = if field == "roomName" || field == "roomTopic" {
        ui.get_admin_room_draft().to_string()
    } else {
        choice
    };
    let write = zocket_protocol::admin_room_write(&facts, &field, &raw, can_edit, &validation);
    apply_admin_room_write(ui, state, write);
}

fn apply_admin_room_write(ui: &App, state: &Shared, write: zocket_protocol::AdminRoomWrite) {
    let lang = state.borrow().lang.clone();
    match write {
        zocket_protocol::AdminRoomWrite::Call {
            method,
            params,
            toast,
        } => {
            state.borrow_mut().admin.room_field.clear();
            admin_method(ui, state, method, params, "room", toast);
        }
        zocket_protocol::AdminRoomWrite::ConfirmType { next } => {
            state.borrow_mut().admin.room_field.clear();
            show_modal(
                ui,
                state,
                "admin-room-type",
                &i18n::t(&lang, "Are_you_sure"),
                &i18n::t(
                    &lang,
                    "Room_default_change_to_private_will_be_default_no_more",
                ),
                &i18n::t(&lang, "Yes"),
                &i18n::t(&lang, "Cancel"),
                true,
                false,
                "",
            );
            state.borrow_mut().confirm = Some(("admin-room-type".into(), next));
            view::admin(ui, state);
        }
        zocket_protocol::AdminRoomWrite::InvalidName { name } => {
            state.borrow_mut().admin.room_field.clear();
            view::admin(ui, state);
            notice(
                ui,
                i18n::plain(&i18n::tf(
                    &lang,
                    "error-invalid-room-name",
                    &[("room_name", &name)],
                )),
            );
        }
        zocket_protocol::AdminRoomWrite::NotAllowed => {
            state.borrow_mut().admin.room_field.clear();
            view::admin(ui, state);
            notice(ui, i18n::t(&lang, "error-not-allowed"));
        }
        zocket_protocol::AdminRoomWrite::InvalidType { type_name } => {
            state.borrow_mut().admin.room_field.clear();
            view::admin(ui, state);
            notice(
                ui,
                i18n::plain(&i18n::tf(
                    &lang,
                    "error-invalid-room-type",
                    &[("type", &type_name)],
                )),
            );
        }
        zocket_protocol::AdminRoomWrite::Unchanged => {
            state.borrow_mut().admin.room_field.clear();
            view::admin(ui, state);
        }
    }
}

fn confirm_admin_room_delete(ui: &App, state: &Shared) {
    let (id, kind) = {
        let st = state.borrow();
        (
            st.admin.selected_id.clone(),
            json_str(&st.admin.selected, "t"),
        )
    };
    let Some(permission) = zocket_protocol::admin_room_delete_permission(&kind) else {
        return;
    };
    if id.is_empty() || !state.borrow().can(&permission) {
        return;
    }
    let lang = state.borrow().lang.clone();
    show_modal(
        ui,
        state,
        "admin-room-delete",
        &i18n::t(&lang, "Are_you_sure"),
        &i18n::t(&lang, "Delete_Room_Warning"),
        &i18n::t(&lang, "Yes_delete_it"),
        &i18n::t(&lang, "Cancel"),
        true,
        false,
        "",
    );
    state.borrow_mut().confirm = Some(("admin-room-delete".into(), id));
}

fn run_admin_room_delete(ui: &App, state: &Shared, id: &str) {
    if id.is_empty() {
        return;
    }
    let kind = json_str(&state.borrow().admin.selected, "t");
    let Some(permission) = zocket_protocol::admin_room_delete_permission(&kind) else {
        return;
    };
    if !state.borrow().can(&permission) || state.borrow().admin.selected_id != id {
        return;
    }
    admin_method(
        ui,
        state,
        "eraseRoom",
        zocket_protocol::room_id_params(id),
        "room-delete",
        id,
    );
}

fn load_admin_room_owner(state: &Shared, rid: &str) {
    let gen = state.borrow().admin.room_owner_gen;
    let Some(session) = session(state) else {
        return;
    };
    let rid = rid.to_string();
    background(
        move || {
            (
                gen,
                rid.clone(),
                session
                    .call("getRoomRoles", json!([rid]))
                    .map_err(|err| err.to_string()),
            )
        },
        finish_admin_room_owner,
    );
}

fn finish_admin_room_owner(ui: &App, state: &Shared, loaded: (u64, String, Result<Value, String>)) {
    if state.borrow().session.is_none() || state.borrow().admin.room_owner_gen != loaded.0 {
        return;
    }
    if state.borrow().admin.panel != "room" || state.borrow().admin.selected_id != loaded.1 {
        return;
    }
    match loaded.2 {
        Ok(value) => {
            state.borrow_mut().admin.room_owner = zocket_protocol::admin_room_owner(&value);
            view::admin(ui, state);
        }
        Err(err) => notice(ui, err),
    }
}

fn change_admin_role(ui: &App, state: &Shared, role: &str, add: bool) {
    if role.is_empty() {
        return;
    }
    {
        let mut st = state.borrow_mut();
        if add {
            if st.admin.form_roles.iter().any(|have| have == role) {
                return;
            }
            st.admin.form_roles.push(role.to_string());
        } else if let Some(index) = st.admin.form_roles.iter().position(|have| have == role) {
            st.admin.form_roles.remove(index);
        } else {
            return;
        }
    }
    view::admin(ui, state);
}

fn save_admin_user(ui: &App, state: &Shared) {
    let creating = state.borrow().admin.panel == "add";
    if creating && !state.borrow().can("create-user") {
        return;
    }
    if !creating && !state.borrow().can("edit-other-user-info") {
        return;
    }
    let can_password = state.borrow().can("edit-other-user-password");
    let name = ui.get_admin_name().to_string();
    let username = ui.get_admin_username().to_string();
    let email = ui.get_admin_email().to_string();
    let password = if can_password {
        ui.get_admin_password().to_string()
    } else {
        String::new()
    };
    let require_password_change = can_password && ui.get_admin_require_change();
    let (id, current, roles) = {
        let st = state.borrow();
        let id = if creating {
            String::new()
        } else {
            st.admin.selected_id.clone()
        };
        let current = if creating {
            Value::Null
        } else {
            st.admin.selected.clone()
        };
        (id, current, st.admin.form_roles.clone())
    };
    let draft = zocket_protocol::UserDraft {
        id: &id,
        name: &name,
        username: &username,
        email: &email,
        verified: ui.get_admin_verified(),
        password: &password,
        require_password_change,
        join_default_channels: ui.get_admin_join_default(),
        send_welcome_email: ui.get_admin_welcome(),
        roles: &roles,
    };
    match zocket_protocol::insert_or_update_user_params(&draft, &current) {
        Err(missing) => {
            let lang = state.borrow().lang.clone();
            let text = missing
                .iter()
                .map(|field| {
                    i18n::tf(
                        &lang,
                        "error-the-field-is-required",
                        &[("field", &i18n::t(&lang, field))],
                    )
                })
                .collect::<Vec<_>>()
                .join(" ");
            notice(ui, text);
        }
        Ok(params) => admin_method(
            ui,
            state,
            "insertOrUpdateUser",
            params,
            "save",
            if creating { "add" } else { "edit" },
        ),
    }
}

fn send_admin_invite(ui: &App, state: &Shared) {
    if !state.borrow().can("bulk-register-user") {
        return;
    }
    let emails = zocket_protocol::invitation_emails(&ui.get_admin_invite());
    if emails.is_empty() {
        notice(
            ui,
            i18n::t(&state.borrow().lang, "Send_invitation_email_error"),
        );
        return;
    }
    state.borrow_mut().admin.pending_invites = emails.clone();
    admin_method(
        ui,
        state,
        "sendInvitationEmail",
        zocket_protocol::send_invitation_email_params(&emails),
        "invite",
        "",
    );
}

fn confirm_admin_delete(ui: &App, state: &Shared) {
    if !state.borrow().can("delete-user") {
        return;
    }
    let id = state.borrow().admin.selected_id.clone();
    if id.is_empty() {
        return;
    }
    let lang = state.borrow().lang.clone();
    let erasure = state.borrow().setting_str("Message_ErasureType", "Delete");
    let key = format!("Delete_User_Warning_{erasure}");
    let warning = i18n::t(&lang, &key);
    let warning = if warning == key {
        i18n::t(&lang, "Delete_User_Warning_Delete")
    } else {
        warning
    };
    show_modal(
        ui,
        state,
        "admin-delete",
        &i18n::t(&lang, "Are_you_sure"),
        &warning,
        &i18n::t(&lang, "Yes_delete_it"),
        &i18n::t(&lang, "Cancel"),
        true,
        false,
        "",
    );
    state.borrow_mut().confirm = Some(("admin-delete".into(), id));
}

fn run_admin_delete(ui: &App, state: &Shared, id: &str) {
    if id.is_empty() || !state.borrow().can("delete-user") {
        return;
    }
    admin_method(
        ui,
        state,
        "deleteUser",
        zocket_protocol::delete_user_params(id),
        "delete",
        id,
    );
}

fn set_admin_active(ui: &App, state: &Shared, active: bool) {
    if !state.borrow().can("edit-other-user-active-status") {
        return;
    }
    let id = state.borrow().admin.selected_id.clone();
    if id.is_empty() {
        return;
    }
    admin_method(
        ui,
        state,
        "setUserActiveStatus",
        zocket_protocol::set_user_active_status_params(&id, active),
        "active",
        if active { "true" } else { "false" },
    );
}

fn set_admin_flag(ui: &App, state: &Shared, admin: bool) {
    if !state.borrow().can("assign-admin-role") {
        return;
    }
    let id = state.borrow().admin.selected_id.clone();
    if id.is_empty() {
        return;
    }
    admin_method(
        ui,
        state,
        "setAdminStatus",
        zocket_protocol::set_admin_status_params(&id, admin),
        "admin",
        if admin { "true" } else { "false" },
    );
}

struct AdminWrote {
    gen: u64,
    kind: String,
    detail: String,
    result: Result<Value, String>,
}

fn admin_method(ui: &App, state: &Shared, method: &str, params: Value, kind: &str, detail: &str) {
    let Some(session) = session(state) else {
        return;
    };
    let gen = {
        let mut st = state.borrow_mut();
        st.admin.busy = true;
        st.admin.write_gen = st.admin.write_gen.wrapping_add(1);
        st.admin.write_gen
    };
    view::admin(ui, state);
    let method = method.to_string();
    let kind = kind.to_string();
    let detail = detail.to_string();
    background(
        move || AdminWrote {
            gen,
            kind,
            detail,
            result: session.call(&method, params).map_err(|err| err.to_string()),
        },
        finish_admin_write,
    );
}

fn method_accepted(value: &Value) -> bool {
    !matches!(value, Value::Null | Value::Bool(false))
}

fn finish_admin_write(ui: &App, state: &Shared, wrote: AdminWrote) {
    if state.borrow().session.is_none() || state.borrow().admin.write_gen != wrote.gen {
        return;
    }
    state.borrow_mut().admin.busy = false;
    let lang = state.borrow().lang.clone();
    let mut reload_users = false;
    let mut reload_rooms = false;
    let mut reload_emoji = false;
    let mut refresh_emoji = false;
    let mut reload_sounds = false;
    let room_write = wrote.kind == "room" || wrote.kind == "room-delete";
    // `uploadEmojiCustom` returns undefined. A null result is still success.
    let null_ok = room_write
        || wrote.kind == "emoji-upload"
        || wrote.kind == "sound-upload"
        || matches!(
            wrote.kind.as_str(),
            "perm"
                | "role"
                | "role-delete"
                | "role-user"
                | "integration"
                | "integration-delete"
                | "oauth-app"
                | "oauth-app-delete"
                | "cloud-email"
                | "cloud-connect"
                | "cloud-login"
                | "mailer"
                | "setting-action"
                | "oauth"
                | "settings"
        );
    match &wrote.result {
        Err(err) => {
            if wrote.kind == "emoji-save" || wrote.kind == "emoji-upload" {
                state.borrow_mut().admin.emoji_upload = None;
            }
            if wrote.kind == "sound-save" || wrote.kind == "sound-upload" {
                state.borrow_mut().admin.sound_upload = None;
            }
            if wrote.kind == "emoji-upload" {
                refresh_emoji = true;
            }
            if wrote.kind == "perm" {
                state.borrow_mut().admin.permissions_ready = false;
                state.borrow_mut().admin.permissions_gen += 1;
                load_admin_permissions(state);
            }
            notice(ui, err.clone());
        }
        Ok(value) if !null_ok && !method_accepted(value) => {
            state.borrow_mut().admin.emoji_upload = None;
            state.borrow_mut().admin.sound_upload = None;
            let _ = value;
        }
        Ok(value) => match wrote.kind.as_str() {
            "save" => {
                let added = wrote.detail == "add";
                notice(
                    ui,
                    i18n::t(
                        &lang,
                        if added {
                            "User_added_successfully"
                        } else {
                            "User_updated_successfully"
                        },
                    ),
                );
                if added {
                    state.borrow_mut().admin.panel.clear();
                } else {
                    state.borrow_mut().admin.panel = "info".into();
                }
                reload_users = true;
            }
            "delete" => {
                notice(ui, i18n::t(&lang, "User_has_been_deleted"));
                let mut st = state.borrow_mut();
                st.admin.panel.clear();
                st.admin.selected_id.clear();
                st.admin.selected = Value::Null;
                reload_users = true;
            }
            "active" => {
                notice(
                    ui,
                    i18n::t(
                        &lang,
                        if wrote.detail == "true" {
                            "User_has_been_activated"
                        } else {
                            "User_has_been_deactivated"
                        },
                    ),
                );
                reload_users = true;
            }
            "admin" => {
                notice(
                    ui,
                    i18n::t(
                        &lang,
                        if wrote.detail == "true" {
                            "User_is_now_an_admin"
                        } else {
                            "User_is_no_longer_an_admin"
                        },
                    ),
                );
                reload_users = true;
            }
            "room" => {
                // `archiveRoom` returns undefined. A null result is still success.
                notice(ui, i18n::t(&lang, &wrote.detail));
                reload_rooms = true;
            }
            "emoji-save" => {
                let added = wrote.detail == "add";
                let upload = state.borrow_mut().admin.emoji_upload.take();
                {
                    let mut st = state.borrow_mut();
                    st.admin.panel.clear();
                    st.admin.emoji_file = None;
                    st.admin.selected_id.clear();
                    st.admin.selected = Value::Null;
                }
                reload_emoji = true;
                if let Some(upload) = upload {
                    start_emoji_upload(ui, state, upload, added);
                } else {
                    notice(
                        ui,
                        i18n::t(
                            &lang,
                            if added {
                                "Custom_Emoji_Added_Successfully"
                            } else {
                                "Custom_Emoji_Updated_Successfully"
                            },
                        ),
                    );
                    refresh_emoji = true;
                }
            }
            "emoji-upload" => {
                let mut parts = wrote.detail.splitn(2, '\n');
                let added = parts.next() == Some("add");
                if let Some(name) = parts.next().filter(|name| !name.is_empty()) {
                    emoji::drop_custom_image(name);
                    state.borrow_mut().admin.emoji_images_tried.remove(name);
                }
                notice(
                    ui,
                    i18n::t(
                        &lang,
                        if added {
                            "Custom_Emoji_Added_Successfully"
                        } else {
                            "Custom_Emoji_Updated_Successfully"
                        },
                    ),
                );
                refresh_emoji = true;
            }
            "emoji-delete" => {
                notice(ui, i18n::t(&lang, "Custom_Emoji_Has_Been_Deleted"));
                let mut st = state.borrow_mut();
                st.admin.panel.clear();
                st.admin.emoji_file = None;
                st.admin.selected_id.clear();
                st.admin.selected = Value::Null;
                reload_emoji = true;
                refresh_emoji = true;
            }
            "sound-save" => {
                // `if (result)` in soundEdit.js. An empty string is not saved.
                let saved = match value {
                    Value::String(text) => !text.is_empty(),
                    other => method_accepted(other),
                };
                if !saved {
                    state.borrow_mut().admin.sound_upload = None;
                } else {
                    let returned = value.as_str().unwrap_or("").to_string();
                    let upload = state.borrow_mut().admin.sound_upload.take();
                    {
                        let mut st = state.borrow_mut();
                        st.admin.panel.clear();
                        st.admin.sound_file = None;
                        st.admin.selected_id.clear();
                        st.admin.selected = Value::Null;
                    }
                    reload_sounds = true;
                    notice(ui, i18n::t(&lang, "Custom_Sound_Saved_Successfully"));
                    if let Some(upload) = upload {
                        let id = if !returned.is_empty() {
                            returned
                        } else {
                            upload
                                .data
                                .get("_id")
                                .and_then(|item| item.as_str())
                                .unwrap_or("")
                                .to_string()
                        };
                        notice(ui, i18n::t(&lang, "Uploading_file"));
                        start_sound_upload(ui, state, upload, &id);
                    }
                }
            }
            "sound-delete" => {
                notice(ui, i18n::t(&lang, "Custom_Sound_Has_Been_Deleted"));
                let mut st = state.borrow_mut();
                st.admin.panel.clear();
                st.admin.sound_file = None;
                st.admin.selected_id.clear();
                st.admin.selected = Value::Null;
                reload_sounds = true;
            }
            "room-delete" => {
                notice(ui, i18n::t(&lang, "Room_has_been_deleted"));
                let mut st = state.borrow_mut();
                st.admin.panel.clear();
                st.admin.room_field.clear();
                st.admin.room_choice.clear();
                st.admin.room_owner.clear();
                st.admin.selected_id.clear();
                st.admin.selected = Value::Null;
                reload_rooms = true;
            }
            "invite" => {
                let pending = state.borrow().admin.pending_invites.clone();
                state.borrow_mut().admin.invited = pending;
                ui.set_admin_invite(String::new().into());
            }
            "perm" => {
                notice(ui, i18n::t(&lang, "Saved"));
                sync_permission_set(state);
            }
            "settings" => {
                notice(ui, i18n::t(&lang, "Settings_updated"));
                state.borrow_mut().admin.setting_drafts.clear();
                state.borrow_mut().admin.settings_gen += 1;
                load_admin_settings(state);
            }
            "setting-action" | "oauth" => {
                notice(ui, i18n::t(&lang, "Done"));
            }
            "role" => {
                notice(ui, i18n::t(&lang, "Saved"));
                let name = wrote.detail.clone();
                {
                    let mut st = state.borrow_mut();
                    st.admin.page = "role".into();
                    st.admin.role_editing = true;
                    st.admin.selected_id = name;
                    st.admin.roles_ready = false;
                }
                load_admin_roles(state);
                load_role_users(state);
            }
            "role-delete" => {
                notice(ui, i18n::t(&lang, "Role_removed"));
                state.borrow_mut().admin.page = "permissions".into();
                state.borrow_mut().admin.roles_ready = false;
                load_admin_roles(state);
                load_admin_permissions(state);
            }
            "role-user" => {
                notice(ui, i18n::t(&lang, &wrote.detail));
                ui.global::<crate::AdminForm>()
                    .set_role_user(String::new().into());
                load_role_users(state);
            }
            "integration" => {
                let added = wrote.detail == "add";
                notice(
                    ui,
                    i18n::t(
                        &lang,
                        if added {
                            "Integration_added"
                        } else {
                            "Integration_updated"
                        },
                    ),
                );
                if let Some(id) = wrote.result.as_ref().ok().and_then(|value| {
                    value
                        .get("_id")
                        .and_then(|item| item.as_str())
                        .map(str::to_string)
                }) {
                    state.borrow_mut().admin.integration_id = id;
                }
                state.borrow_mut().admin.integrations_ready = false;
                state.borrow_mut().admin.integrations_gen += 1;
                load_admin_integrations(state);
            }
            "integration-delete" => {
                notice(ui, i18n::t(&lang, "Your_entry_has_been_deleted"));
                state.borrow_mut().admin.page = "integrations".into();
                state.borrow_mut().admin.integration_id.clear();
                state.borrow_mut().admin.integrations_ready = false;
                state.borrow_mut().admin.integrations_gen += 1;
                load_admin_integrations(state);
            }
            "oauth-app" => {
                let added = wrote.detail == "add";
                notice(
                    ui,
                    i18n::t(
                        &lang,
                        if added {
                            "Application_added"
                        } else {
                            "Application_updated"
                        },
                    ),
                );
                if added {
                    if let Some(parsed) = zocket_protocol::oauth_app_form(value) {
                        {
                            let mut st = state.borrow_mut();
                            st.admin.oauth_app_id = parsed.id.clone();
                            st.admin.page = "oauth-app".into();
                        }
                        seed_oauth_form(ui, state, &parsed);
                    }
                }
                load_admin_oauth_apps(state);
            }
            "oauth-app-delete" => {
                notice(ui, i18n::t(&lang, "Your_entry_has_been_deleted"));
                {
                    let mut st = state.borrow_mut();
                    st.admin.page = "oauth-apps".into();
                    st.admin.oauth_app_id.clear();
                }
                load_admin_oauth_apps(state);
            }
            "cloud-email" => {
                notice(ui, i18n::t(&lang, "Saved"));
                load_admin_cloud(state, false);
            }
            "cloud-connect" => {
                if zocket_protocol::cloud_connected(value) {
                    notice(ui, i18n::t(&lang, "Connected"));
                } else {
                    notice(ui, "Invalid token");
                }
                load_admin_cloud(state, false);
            }
            "cloud-login" => {
                if let Some(url) = zocket_protocol::cloud_login_url(value) {
                    let _ = opener::open(url);
                }
            }
            "history-clear" => {
                notice(ui, i18n::t(&lang, "Integration_History_Cleared"));
                {
                    let mut st = state.borrow_mut();
                    st.admin.history.clear();
                    st.admin.history_open.clear();
                }
                reload_outgoing_history(state);
            }
            "history-replay" => {
                reload_outgoing_history(state);
            }
            "mailer" => {
                notice(ui, i18n::t(&lang, "The_emails_are_being_sent"));
            }
            _ => {}
        },
    }
    view::admin(ui, state);
    if reload_users {
        reload_admin_users(state);
    }
    if reload_rooms {
        reload_admin_rooms(state);
    }
    if reload_emoji {
        reload_admin_emoji(state);
    }
    if reload_sounds {
        reload_admin_sounds(state);
    }
    if refresh_emoji {
        view::fetch_custom_emoji(state);
    }
}

fn reload_admin_users(state: &Shared) {
    {
        let mut st = state.borrow_mut();
        st.admin.users_gen = st.admin.users_gen.wrapping_add(1);
    }
    load_admin_users(state);
}

fn start_sound_upload(ui: &App, state: &Shared, upload: SoundUpload, id: &str) {
    // `reader.onloadend` toasts File_uploaded as it calls `uploadCustomSound`,
    // without waiting for that method.
    notice(ui, i18n::t(&state.borrow().lang, "File_uploaded"));
    let random = zocket_protocol::sound_random();
    let sound = zocket_protocol::sound_for_upload(&upload.data, id, random);
    let params =
        zocket_protocol::upload_custom_sound_params(&upload.file.bytes, &upload.file.mime, &sound);
    admin_method(ui, state, "uploadCustomSound", params, "sound-upload", id);
}

fn start_emoji_upload(ui: &App, state: &Shared, upload: EmojiUpload, added: bool) {
    let name = upload
        .data
        .get("name")
        .and_then(|value| value.as_str())
        .unwrap_or("");
    let detail = format!("{}\n{name}", if added { "add" } else { "edit" });
    let params = zocket_protocol::upload_emoji_custom_params(
        &upload.file.bytes,
        &upload.file.mime,
        &upload.data,
    );
    admin_method(
        ui,
        state,
        "uploadEmojiCustom",
        params,
        "emoji-upload",
        &detail,
    );
}

fn reload_admin_rooms(state: &Shared) {
    {
        let mut st = state.borrow_mut();
        st.admin.rooms_gen = st.admin.rooms_gen.wrapping_add(1);
    }
    load_admin_rooms(state);
}

fn refresh_admin_user(state: &Shared, username: &str) {
    if username.is_empty() {
        return;
    }
    let gen = state.borrow().admin.detail_gen;
    let Some(session) = session(state) else {
        return;
    };
    let username = username.to_string();
    background(
        move || {
            (
                gen,
                session
                    .subscribe("fullUserData", json!([username, 1]))
                    .map_err(|err| err.to_string()),
            )
        },
        finish_admin_user_detail,
    );
}

fn finish_admin_user_detail(ui: &App, state: &Shared, loaded: (u64, Result<Vec<Value>, String>)) {
    if state.borrow().session.is_none() || state.borrow().admin.detail_gen != loaded.0 {
        return;
    }
    if let Ok(docs) = loaded.1 {
        let id = state.borrow().admin.selected_id.clone();
        if let Some(doc) = docs.into_iter().find(|doc| json_id(doc) == id) {
            // Merge, never replace: DDP's mergebox sends only the fields
            // this connection has not already received for the user, so the
            // subscription document alone has no name/username/email and
            // the info panel rendered "Unnamed" with a blank avatar.
            let mut st = state.borrow_mut();
            match (st.admin.selected.as_object_mut(), doc.as_object()) {
                (Some(current), Some(patch)) => {
                    for (key, value) in patch {
                        // Mergebox can carry cleared/empty fields; never let
                        // them blank the name/username/email we already have.
                        let empty = value.is_null()
                            || value.as_str().is_some_and(|v| v.is_empty())
                            || value.as_array().is_some_and(|v| v.is_empty());
                        if empty && current.get(key).is_some_and(|v| !v.is_null()) {
                            continue;
                        }
                        current.insert(key.clone(), value.clone());
                    }
                }
                _ => st.admin.selected = doc,
            }
            drop(st);
            view::admin(ui, state);
        }
    }
}

fn load_admin_roles(state: &Shared) {
    if state.borrow().admin.roles_ready {
        return;
    }
    let gen = {
        let mut st = state.borrow_mut();
        st.admin.roles_gen = st.admin.roles_gen.wrapping_add(1);
        st.admin.roles_gen
    };
    let Some(session) = session(state) else {
        return;
    };
    background(
        move || {
            (
                gen,
                session
                    .subscribe("roles", json!([]))
                    .map_err(|err| err.to_string()),
            )
        },
        finish_admin_roles,
    );
}

fn finish_admin_roles(ui: &App, state: &Shared, loaded: (u64, Result<Vec<Value>, String>)) {
    if state.borrow().session.is_none() || state.borrow().admin.roles_gen != loaded.0 {
        return;
    }
    if let Ok(docs) = loaded.1 {
        let mut st = state.borrow_mut();
        st.admin.role_docs = docs;
        st.admin.roles_ready = true;
    }
    view::admin(ui, state);
}

fn json_id(doc: &Value) -> String {
    json_str(doc, "_id")
}

fn json_str(doc: &Value, key: &str) -> String {
    doc.get(key)
        .and_then(|value| value.as_str())
        .unwrap_or("")
        .to_string()
}

fn json_strings(doc: &Value, key: &str) -> Vec<String> {
    doc.get(key)
        .and_then(|value| value.as_array())
        .map(|list| {
            list.iter()
                .filter_map(|value| value.as_str().map(str::to_string))
                .filter(|value| !value.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

fn primary_email(doc: &Value) -> (String, bool) {
    let email = doc.pointer("/emails/0");
    let address = email
        .and_then(|value| value.get("address"))
        .and_then(|value| value.as_str())
        .unwrap_or("")
        .to_string();
    let verified = email
        .and_then(|value| value.get("verified"))
        .and_then(|value| value.as_bool())
        .unwrap_or(false);
    (address, verified)
}

fn load_admin_users(state: &Shared) {
    let (filter, limit, gen) = {
        let st = state.borrow();
        (
            st.admin.user_filter.clone(),
            st.admin.user_limit,
            st.admin.users_gen,
        )
    };
    let Some(session) = session(state) else {
        return;
    };
    background(
        move || {
            // Not the `fullUserData` subscription the web client uses: DDP's
            // mergebox only sends fields this connection has not already
            // received for a user document, and the session subscriptions
            // already delivered name/username/emails, so the admin rows came
            // back with roles and status only and rendered blank. The REST
            // list returns whole documents; the regex query keeps the same
            // substring search over username, name, and email.
            let docs = (|| -> Result<Vec<Value>, String> {
                let mut path = format!("/api/v1/users.list?count={limit}");
                let filter = filter.trim();
                if !filter.is_empty() {
                    let escaped: String = filter
                        .chars()
                        .flat_map(|c| {
                            if "\\.^$|?*+()[]{}".contains(c) {
                                vec!['\\', c]
                            } else {
                                vec![c]
                            }
                        })
                        .collect();
                    let query = json!({"$or": [
                        {"username": {"$regex": escaped, "$options": "i"}},
                        {"name": {"$regex": escaped, "$options": "i"}},
                        {"emails.address": {"$regex": escaped, "$options": "i"}},
                    ]})
                    .to_string();
                    let encoded: String = query
                        .bytes()
                        .flat_map(|b| {
                            if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
                                vec![b as char]
                            } else {
                                format!("%{b:02X}").chars().collect()
                            }
                        })
                        .collect();
                    path.push_str(&format!("&query={encoded}"));
                }
                let body = session.get_json(&path).map_err(|err| err.to_string())?;
                Ok(body
                    .get("users")
                    .and_then(|v| v.as_array())
                    .cloned()
                    .unwrap_or_default())
            })();
            (gen, docs)
        },
        finish_admin_users,
    );
}

fn finish_admin_users(ui: &App, state: &Shared, loaded: (u64, Result<Vec<Value>, String>)) {
    if state.borrow().admin.users_gen != loaded.0 {
        return;
    }
    let error = match loaded.1 {
        Ok(docs) => {
            let mut st = state.borrow_mut();
            if !st.admin.selected_id.is_empty() {
                if let Some(doc) = docs.iter().find(|doc| json_id(doc) == st.admin.selected_id) {
                    st.admin.selected = doc.clone();
                }
            }
            st.admin.users = docs;
            st.admin.users_ready = true;
            None
        }
        Err(err) => {
            state.borrow_mut().admin.users_ready = true;
            Some(err)
        }
    };
    view::admin(ui, state);
    if let Some(err) = error {
        notice(ui, err);
    }
}

fn load_admin_rooms(state: &Shared) {
    let (filter, types, limit, gen) = {
        let st = state.borrow();
        (
            st.admin.room_filter.clone(),
            zocket_protocol::room_subscription_types(&st.admin.room_types),
            st.admin.room_limit,
            st.admin.rooms_gen,
        )
    };
    let Some(session) = session(state) else {
        return;
    };
    background(
        move || {
            (
                gen,
                session
                    .subscribe("adminRooms", json!([filter, types, limit]))
                    .map_err(|err| err.to_string()),
            )
        },
        finish_admin_rooms,
    );
}

fn load_admin_emoji(state: &Shared) {
    let (limit, gen) = {
        let st = state.borrow();
        (st.admin.emoji_limit, st.admin.emojis_gen)
    };
    let Some(session) = session(state) else {
        return;
    };
    background(
        move || {
            (
                gen,
                session
                    .subscribe(
                        "fullEmojiData",
                        zocket_protocol::full_emoji_data_params(limit),
                    )
                    .map_err(|err| err.to_string()),
            )
        },
        finish_admin_emoji,
    );
}

fn finish_admin_emoji(ui: &App, state: &Shared, loaded: (u64, Result<Vec<Value>, String>)) {
    if state.borrow().admin.emojis_gen != loaded.0 {
        return;
    }
    let error = match loaded.1 {
        Ok(docs) => {
            let mut st = state.borrow_mut();
            if st.admin.panel == "emoji-info" || st.admin.panel == "emoji-edit" {
                if let Some(doc) = docs.iter().find(|doc| json_id(doc) == st.admin.selected_id) {
                    st.admin.selected = doc.clone();
                }
            }
            st.admin.emojis = docs;
            st.admin.emojis_ready = true;
            None
        }
        Err(err) => {
            state.borrow_mut().admin.emojis_ready = true;
            Some(err)
        }
    };
    view::admin(ui, state);
    queue_emoji_images(state);
    if let Some(err) = error {
        notice(ui, err);
    }
}

fn reload_admin_emoji(state: &Shared) {
    {
        let mut st = state.borrow_mut();
        st.admin.emojis_gen = st.admin.emojis_gen.wrapping_add(1);
    }
    load_admin_emoji(state);
}

fn load_admin_sounds(state: &Shared) {
    let (limit, gen) = {
        let st = state.borrow();
        (st.admin.sound_limit, st.admin.sounds_gen)
    };
    let Some(session) = session(state) else {
        return;
    };
    background(
        move || {
            (
                gen,
                session
                    .subscribe("customSounds", zocket_protocol::custom_sounds_params(limit))
                    .map_err(|err| err.to_string()),
            )
        },
        finish_admin_sounds,
    );
}

fn finish_admin_sounds(ui: &App, state: &Shared, loaded: (u64, Result<Vec<Value>, String>)) {
    if state.borrow().admin.sounds_gen != loaded.0 {
        return;
    }
    let error = match loaded.1 {
        Ok(docs) => {
            let mut st = state.borrow_mut();
            if st.admin.panel == "sound-info" || st.admin.panel == "sound-edit" {
                if let Some(doc) = docs.iter().find(|doc| json_id(doc) == st.admin.selected_id) {
                    st.admin.selected = doc.clone();
                }
            }
            st.admin.sounds = docs;
            st.admin.sounds_ready = true;
            None
        }
        Err(err) => {
            state.borrow_mut().admin.sounds_ready = true;
            Some(err)
        }
    };
    view::admin(ui, state);
    if let Some(err) = error {
        notice(ui, err);
    }
}

fn reload_admin_sounds(state: &Shared) {
    {
        let mut st = state.borrow_mut();
        st.admin.sounds_gen = st.admin.sounds_gen.wrapping_add(1);
    }
    load_admin_sounds(state);
}

fn queue_emoji_images(state: &Shared) {
    let needed = {
        let st = state.borrow();
        if st.admin.page != "emoji" {
            return;
        }
        let (rows, _) = zocket_protocol::admin_emoji_list(
            &st.admin.emojis,
            &st.admin.emoji_filter,
            st.admin.emoji_limit as usize,
        );
        rows.into_iter()
            .filter(|row| {
                !row.name.is_empty()
                    && !row.extension.is_empty()
                    && !emoji::custom_image_loaded(&row.name)
                    && !st.admin.emoji_images_tried.contains(&row.name)
            })
            .map(|row| zocket_protocol::CustomEmoji {
                name: row.name,
                aliases: Vec::new(),
                extension: row.extension,
            })
            .collect::<Vec<_>>()
    };
    if needed.is_empty() {
        return;
    }
    {
        let mut st = state.borrow_mut();
        for emoji in &needed {
            st.admin.emoji_images_tried.insert(emoji.name.clone());
        }
    }
    let Some(session) = session(state) else {
        return;
    };
    background(
        move || {
            let mut images = Vec::new();
            for emoji in &needed {
                let path = zocket_protocol::emoji_asset_path(emoji);
                let Ok(fetched) = session.get_bytes(&path) else {
                    continue;
                };
                if let Some(pixels) = emoji::decode_custom(&fetched.content_type, &fetched.bytes) {
                    images.push((emoji.name.clone(), pixels));
                }
            }
            images
        },
        |ui, state, images| {
            if images.is_empty() {
                return;
            }
            for (name, pixels) in images {
                emoji::set_custom_pixels(&name, pixels);
            }
            if state.borrow().admin.page == "emoji" {
                view::admin(ui, state);
            }
        },
    );
}

fn finish_admin_rooms(ui: &App, state: &Shared, loaded: (u64, Result<Vec<Value>, String>)) {
    if state.borrow().admin.rooms_gen != loaded.0 {
        return;
    }
    let error = match loaded.1 {
        Ok(docs) => {
            let mut st = state.borrow_mut();
            if st.admin.panel == "room" {
                if let Some(doc) = docs.iter().find(|doc| json_id(doc) == st.admin.selected_id) {
                    st.admin.selected = doc.clone();
                }
            }
            st.admin.rooms = docs;
            st.admin.rooms_ready = true;
            None
        }
        Err(err) => {
            state.borrow_mut().admin.rooms_ready = true;
            Some(err)
        }
    };
    view::admin(ui, state);
    if let Some(err) = error {
        notice(ui, err);
    }
}

#[cfg(test)]
mod logout_caches {
    use super::State;
    use serde_json::json;

    #[test]
    fn logout_drops_the_user_caches_and_keeps_public_settings() {
        let mut state = State::new("https://chat.example".into(), "ja".into());
        state.me = json!({"_id": "user-1", "username": "alice", "success": true});
        state.selected = "room-1".into();
        state.messages.push(zocket_protocol::ChatMessage {
            id: "m1".into(),
            room_id: "room-1".into(),
            text: "hello".into(),
            username: "alice".into(),
            name: "Alice".into(),
            ts: "2026-11-19T00:00:00.000Z".into(),
            kind: String::new(),
            raw: json!({}),
        });
        state.permissions.insert("edit-message".into());
        state.prefs.insert("language".into(), json!("ja"));
        state.loaded = true;
        state
            .messagebox
            .insert("messagebox_room-1".into(), "draft".into());
        state
            .messagebox
            .insert("Meteor.loginToken".into(), "keep".into());
        state.settings.insert("Language".into(), json!("ja"));
        state.otr.insert(
            "room-1".into(),
            zocket_protocol::OtrRoom::new("user-1", "room-1"),
        );
        let resume = state.resume_gen;
        state.clear_user_caches();
        assert!(state.me.is_null());
        assert!(state.selected.is_empty());
        assert!(state.messages.is_empty());
        assert!(state.permissions.is_empty());
        assert!(state.prefs.is_empty());
        assert!(!state.loaded);
        assert!(state.otr.is_empty());
        assert!(!state.messagebox.contains_key("messagebox_room-1"));
        assert_eq!(
            state
                .messagebox
                .get("Meteor.loginToken")
                .map(String::as_str),
            Some("keep")
        );
        assert_eq!(state.settings["Language"], json!("ja"));
        assert_eq!(state.server, "https://chat.example");
        assert_eq!(state.lang, "ja");
        assert!(state.resume_gen > resume);
    }
}

mod screens {
    //! `--screen NAME --snapshot PATH`: drive the window into one of the
    //! docs/screens states, write the rendered frame to PNG, and exit.
    use super::*;

    pub fn arm(ui: &App, state: &Shared) {
        let weak = ui.as_weak();
        let state = state.clone();
        let step = Rc::new(std::cell::Cell::new(0u32));
        let waited = Rc::new(std::cell::Cell::new(0u32));
        let timer = slint::Timer::default();
        timer.start(
            slint::TimerMode::Repeated,
            std::time::Duration::from_millis(250),
            move || {
                let Some(ui) = weak.upgrade() else { return };
                let Some((screen, path)) = state.borrow().screen_script.clone() else {
                    return;
                };
                let logged_out =
                    matches!(screen.as_str(), "login" | "register" | "forgot-password");
                if !logged_out && !state.borrow().loaded {
                    waited.set(waited.get() + 1);
                    if waited.get() > 160 {
                        eprintln!("SCREEN fail: not logged in");
                        std::process::exit(1);
                    }
                    return;
                }
                let current = step.get();
                step.set(current + 1);
                if current == 2 {
                    if let Err(err) = drive(&ui, &state, &screen) {
                        eprintln!("SCREEN fail: {err}");
                        std::process::exit(2);
                    }
                }
                if current == 14 {
                    follow_up(&ui, &state, &screen);
                }
                if current == 21 && screen.starts_with("act-") {
                    verify(&state, &screen);
                }
                if current == 21 && screen.starts_with("global-search-") {
                    global_search_phase(&ui, &state, &screen);
                }
                if current == 21 && screen.starts_with("admin-group-") {
                    // Settings load async and can land after step 21;
                    // hold here until they do, then expand every section
                    // so captures show editors, not only section heads.
                    if !state.borrow().admin.settings_ready {
                        waited.set(waited.get() + 1);
                        if waited.get() > 160 {
                            eprintln!("SCREEN fail: settings not loaded");
                            std::process::exit(1);
                        }
                        step.set(21);
                        return;
                    }
                    follow_up(&ui, &state, &screen);
                }
                if current == 22 {
                    match ui.window().take_snapshot() {
                        Ok(buffer) => {
                            if let Err(err) = write_png(&path, &buffer) {
                                eprintln!("SCREEN fail: {err}");
                                std::process::exit(3);
                            }
                            println!("SCREEN ok {screen} {path}");
                        }
                        Err(err) => {
                            eprintln!("SCREEN fail: snapshot {err}");
                            std::process::exit(4);
                        }
                    }
                    let _ = slint::quit_event_loop();
                }
            },
        );
        std::mem::forget(timer);
    }

    fn find(state: &Shared, name: &str) -> Result<String, String> {
        state
            .borrow()
            .rooms
            .iter()
            .find(|room| {
                room.name == name || room.sub.get("name").and_then(|v| v.as_str()) == Some(name)
            })
            .map(|room| room.id.clone())
            .ok_or_else(|| format!("no room {name}"))
    }

    fn drive(ui: &App, state: &Shared, screen: &str) -> Result<(), String> {
        let room = match screen {
            "room-direct" | "header-kebab-direct" | "flex-user-info" | "flex-otr" => "yamada",
            "room-group" => "開発チーム",
            "room-readonly" => "お知らせ",
            "room-archived" => "archive-2025",
            "login" | "register" | "forgot-password" | "home" => "",
            _ if screen.starts_with("account-") => "",
            _ if screen.starts_with("admin-") => "",
            _ => "zocket",
        };
        if !room.is_empty() {
            open_room(ui, state, find(state, room)?);
        }
        if let Some(page) = screen.strip_prefix("account-") {
            open_account(ui, state, page.to_string());
        }
        if let Some(page) = screen.strip_prefix("admin-") {
            open_admin(ui, state);
            // Any admin page id (`admin-info`, `admin-permissions`, …),
            // a settings group (`admin-group-General`), or a flex panel
            // opened from its list page (`admin-flex-user`, handled in
            // `follow_up` once the list has loaded).
            if let Some(group) = page.strip_prefix("group-") {
                admin_go(ui, state, "group".into(), group.to_string());
            } else if let Some(panel) = page.strip_prefix("flex-") {
                let list = match panel {
                    "user" => "users",
                    "room" => "rooms",
                    "emoji" => "emoji",
                    "sound" => "sounds",
                    _ => "info",
                };
                admin_go(ui, state, "page".into(), list.into());
            } else if let Some(form) = page.strip_prefix("add-") {
                let list = match form {
                    "user" | "invite" => "users",
                    "emoji" => "emoji",
                    "sound" => "sounds",
                    _ => "info",
                };
                admin_go(ui, state, "page".into(), list.into());
            } else if page == "role" {
                admin_go(ui, state, "page".into(), "permissions".into());
            } else if page == "integration" || page == "oauth-app" {
                let list = if page == "integration" {
                    "integrations"
                } else {
                    "oauth-apps"
                };
                admin_go(ui, state, "page".into(), list.into());
            } else if page == "app" || page == "app-logs" {
                admin_go(ui, state, "page".into(), "apps".into());
            } else if page != "info" {
                admin_go(ui, state, "page".into(), page.to_string());
            }
        }
        if screen == "home" {
            ui.set_room_open(false);
        }
        if screen == "act-delete" {
            send_message(ui, state, "zocket delete probe".into());
        }
        Ok(())
    }

    fn follow_up(ui: &App, state: &Shared, screen: &str) {
        let flex = |id: &str| open_flex(ui, state, id.to_string());
        let width = ui.window().size().width as f32 / ui.window().scale_factor();
        let content = width - if ui.get_show_servers() { 68.0 } else { 0.0 };
        let count = ui.get_tools().row_count().max(2) as f32;
        let gap = (189.0 - 23.0 * count) / (count - 1.0);
        let tool_x = |index: f32| 67.0 + (23.0 + gap) * index;
        let last = state
            .borrow()
            .messages
            .last()
            .map(|m| m.id.clone())
            .unwrap_or_default();
        let mine = {
            let st = state.borrow();
            let me = st.my_username();
            st.messages
                .iter()
                .rev()
                .find(|m| m.username == me && m.kind.is_empty())
                .map(|m| m.id.clone())
                .unwrap_or_default()
        };
        if let Some(action) = screen.strip_prefix("act-") {
            // Mark-unread on an own message creates no unread; target the
            // newest message from someone else.
            let other = {
                let st = state.borrow();
                let me = st.my_username();
                st.messages
                    .iter()
                    .rev()
                    .find(|m| m.username != me && m.kind.is_empty())
                    .map(|m| m.id.clone())
                    .unwrap_or_default()
            };
            let target = if matches!(action, "edit" | "delete") {
                mine
            } else if action == "unread" && !other.is_empty() {
                other
            } else {
                last
            };
            state.borrow_mut().target = target;
            match action {
                "edit" => {
                    message_menu(ui, state, "edit");
                    send_message(
                        ui,
                        state,
                        format!("zocket edit check {}", std::process::id()),
                    );
                }
                "delete" => {
                    message_menu(ui, state, "delete");
                    ui.invoke_modal_result(true);
                }
                "react" => {
                    let target = state.borrow().target.clone();
                    react(state, target, ":thumbsup:".into());
                }
                other => {
                    let target = state.borrow().target.clone();
                    message_call(state, other, target);
                }
            }
            return;
        }
        match screen {
            "message-hover" => ui.set_hover_id(last.into()),
            "message-menu" => {
                ui.set_hover_id(last.clone().into());
                state.borrow_mut().target = last;
                let width = ui.window().size().width as f32 / ui.window().scale_factor();
                view::open_popover(ui, state, "message", width - 26.0 - 68.0, 651.0, true);
            }
            "sidebar-user-menu" => ui.invoke_avatar_clicked(),
            "sidebar-view-mode" => view::open_popover(ui, state, "view", tool_x(2.0), 56.0, false),
            "sidebar-sort" => view::open_popover(ui, state, "sort", tool_x(3.0), 56.0, false),
            "sidebar-options" => view::open_popover(ui, state, "options", tool_x(5.0), 56.0, false),
            "sidebar-search" => open_spotlight(ui, state),
            "header-kebab-channel" | "header-kebab-direct" => view::open_popover(
                ui,
                state,
                "more",
                content - 31.0,
                ROOM_HEADER_PX + 8.0,
                true,
            ),
            "composer-actions" => ui.invoke_composer_actions(width - 26.0, 726.0),
            "emoji-picker" => {
                let height = ui.window().size().height as f32 / ui.window().scale_factor();
                // Composer emoji icon on a 1280 window with the server strip.
                view::open_emoji(ui, state, 385.0, height - 60.0, None);
            }
            "update-dialog" => {
                ui.set_update_current("v0.1.22".into());
                ui.set_update_new("v0.1.23".into());
                ui.set_update_notes(
                    "• 全体検索で長いメッセージを選んでもスクロールがずれないよう修正\n• ホバー ツールバーの高さと絵文字追加ボタンを修正"
                        .into(),
                );
                ui.set_update_open(true);
            }
            "flex-room-info" => flex("channel-settings"),
            "flex-search" => {
                flex("rocket-search");
                if let Ok(query) = std::env::var("ZOCKET_SEARCH_QUERY") {
                    state.borrow_mut().flex_query = query;
                    reload_flex(ui, state);
                }
            }
            "global-search" | "global-search-preserve" | "global-search-clear" => {
                open_global_search(ui, state);
                let query = std::env::var("ZOCKET_SEARCH_QUERY")
                    .unwrap_or_else(|_| "zocket".into());
                ui.invoke_flex_search_submit(query.into());
            }
            "flex-members" => flex("members-list"),
            "flex-add-users" => flex("addUsers"),
            "flex-files" => flex("uploaded-files-list"),
            "flex-mentions" => flex("mentions"),
            "flex-starred" => flex("starred-messages"),
            "flex-pinned" => flex("pinned-messages"),
            "flex-shortcuts" => flex("keyboard-shortcut-list"),
            "flex-notifications" => flex("push-notifications"),
            "flex-user-info" => flex("user-info"),
            "flex-otr" => flex("otr"),
            "directory" => open_directory(ui, state),
            "schedule" => open_schedule(ui, state),
            "schedule-list" => {
                open_schedule(ui, state);
                ui.set_schedule_list_open(true);
            }
            "attachments" => attachments::open(ui, state),
            "catchup" => open_catchup(ui, state),
            "reminders" => open_reminders(ui, state),
            "reminder-picker" | "reminder-picker-hour1" => {
                reminder_preset(ui, state, "custom");
                if screen == "reminder-picker-hour1" {
                    ui.invoke_reminder_picker_act("step-hour1".into());
                }
            }
            "schedule-hour1" => {
                open_schedule(ui, state);
                ui.invoke_schedule_step("hour1".into(), 1);
            }
            "presence" => open_presence_popup(ui, state),
            "long-send" => {
                let mut text = String::from("zocket long send check");
                for i in 1..=30 {
                    text.push_str(&format!("\nlong line {i}"));
                }
                send_message(ui, state, text);
                return;
            }
            "create-channel" => open_create(ui, state),
            _ => {
                // `admin-group-General` etc.: expand every settings
                // section so captures show the editors, not just heads.
                if screen.starts_with("admin-group-") {
                    let sections: Vec<String> = state
                        .borrow()
                        .admin
                        .settings
                        .iter()
                        .filter_map(|doc| {
                            doc.get("section")
                                .and_then(|value| value.as_str())
                                .filter(|section| !section.is_empty())
                                .map(str::to_string)
                        })
                        .collect();
                    state.borrow_mut().admin.open_sections.extend(sections);
                    view::admin(ui, state);
                }
                // `admin-add-user` etc.: open the add/invite form.
                if let Some(form) = screen.strip_prefix("admin-add-") {
                    match form {
                        "user" => admin_user_command(ui, state, "add".into()),
                        "invite" => admin_user_command(ui, state, "invite".into()),
                        "emoji" => open_admin_emoji_add(ui, state),
                        "sound" => open_admin_sound_add(ui, state),
                        _ => {}
                    }
                }
                if screen == "admin-role" {
                    let id = state
                        .borrow()
                        .admin
                        .role_docs
                        .first()
                        .and_then(|doc| doc.get("_id"))
                        .and_then(|id| id.as_str())
                        .unwrap_or_default()
                        .to_string();
                    if !id.is_empty() {
                        open_admin_role(ui, state, id);
                    }
                }
                if screen == "admin-integration" {
                    let id = state
                        .borrow()
                        .admin
                        .integrations
                        .first()
                        .and_then(|doc| doc.get("_id"))
                        .and_then(|id| id.as_str())
                        .unwrap_or_default()
                        .to_string();
                    if !id.is_empty() {
                        open_admin_integration(ui, state, id);
                    }
                }
                if screen == "admin-oauth-app" {
                    open_new_oauth_app(ui, state);
                }
                if screen == "admin-app" || screen == "admin-app-logs" {
                    let id = {
                        let st = state.borrow();
                        st.admin
                            .apps_market
                            .first()
                            .or_else(|| st.admin.apps_installed.first())
                            .and_then(|app| app.get("id").or_else(|| app.get("_id")))
                            .and_then(|id| id.as_str())
                            .unwrap_or_default()
                            .to_string()
                    };
                    if !id.is_empty() {
                        admin_extra::command(ui, state, format!("open\n{id}"));
                        if screen == "admin-app-logs" {
                            admin_extra::command(ui, state, "row\nlogs".into());
                        }
                    }
                }
                // `admin-flex-user` etc.: open the first list row's panel.
                if let Some(panel) = screen.strip_prefix("admin-flex-") {
                    let first = |rows: &[Value]| {
                        rows.first()
                            .and_then(|row| row.get("_id"))
                            .and_then(|id| id.as_str())
                            .unwrap_or_default()
                            .to_string()
                    };
                    let st = state.borrow();
                    let id = match panel {
                        "user" => first(&st.admin.users),
                        "room" => first(&st.admin.rooms),
                        "emoji" => first(&st.admin.emojis),
                        "sound" => first(&st.admin.sounds),
                        _ => String::new(),
                    };
                    drop(st);
                    if !id.is_empty() {
                        match panel {
                            "user" => open_admin_user(ui, state, id),
                            "room" => open_admin_room(ui, state, id),
                            "emoji" => open_admin_emoji(ui, state, id),
                            "sound" => open_admin_sound(ui, state, id),
                            _ => {}
                        }
                    }
                }
            }
        }
        ui.invoke_scroll_to_end();
    }

    /// Second phase for global-search checks: after results land,
    /// jump to the first result and reopen (preserve), or clear.
    fn global_search_phase(ui: &App, state: &Shared, screen: &str) {
        let count = state.borrow().flex_messages.len();
        println!("GLOBAL-SEARCH phase {screen} results={count}");
        if screen == "global-search-clear" {
            ui.invoke_flex_search_clear();
            return;
        }
        let Some(id) = state
            .borrow()
            .flex_messages
            .first()
            .map(|message| message.id.clone())
        else {
            return;
        };
        // Simulate a scrolled list so restore has a position to keep.
        state.borrow_mut().search_scroll_y = -120.0;
        ui.invoke_flex_message_action("jump".into(), id.into(), 0.0, 0.0);
        open_global_search(ui, state);
    }

    /// Re-reads the target message from the server and prints whether the action landed.
    fn verify(state: &Shared, screen: &str) {
        let Some(session) = session(state) else {
            return;
        };
        let (id, uid, me) = {
            let st = state.borrow();
            (
                st.target.clone(),
                st.me
                    .get("_id")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                st.my_username(),
            )
        };
        if screen == "act-unread" {
            // Mark-unread navigates Home and clears the target; check the
            // #zocket subscription itself.
            let ok = session
                .get_json("/api/v1/subscriptions.get")
                .ok()
                .and_then(|body| body.get("update").and_then(|v| v.as_array()).cloned())
                .map(|subs| {
                    subs.iter().any(|sub| {
                        sub.get("name").and_then(|v| v.as_str()) == Some("zocket")
                            && (sub.get("unread").and_then(|v| v.as_i64()).unwrap_or(0) > 0
                                || sub.get("alert").and_then(|v| v.as_bool()).unwrap_or(false))
                    })
                })
                .unwrap_or(false);
            println!("ACT {} {screen} {id}", if ok { "ok" } else { "fail" });
            return;
        }
        let message = session
            .get_json(&format!("/api/v1/chat.getMessage?msgId={id}"))
            .ok()
            .and_then(|body| body.get("message").cloned());
        let ok = match (screen, &message) {
            ("act-delete", None) => true,
            ("act-delete", Some(m)) => m.get("t").and_then(|v| v.as_str()) == Some("rm"),
            (_, None) => false,
            ("act-star", Some(m)) => m["starred"]
                .as_array()
                .map(|l| l.iter().any(|s| s["_id"] == uid))
                .unwrap_or(false),
            ("act-unstar", Some(m)) => !m["starred"]
                .as_array()
                .map(|l| l.iter().any(|s| s["_id"] == uid))
                .unwrap_or(false),
            ("act-pin", Some(m)) => m["pinned"].as_bool().unwrap_or(false),
            ("act-unpin", Some(m)) => !m["pinned"].as_bool().unwrap_or(false),
            ("act-edit", Some(m)) => {
                m["msg"]
                    .as_str()
                    .unwrap_or("")
                    .starts_with("zocket edit check")
                    && m.get("editedAt").is_some()
            }
            ("act-react", Some(m)) => m["reactions"][":thumbsup:"]["usernames"]
                .as_array()
                .map(|l| {
                    l.iter()
                        .any(|u| u == &serde_json::Value::String(me.clone()))
                })
                .unwrap_or(false),
            ("act-unread", Some(_)) => {
                let rid = state.borrow().selected.clone();
                session
                    .get_json(&format!("/api/v1/subscriptions.getOne?roomId={rid}"))
                    .ok()
                    .and_then(|body| body.get("subscription").cloned())
                    .map(|sub| {
                        sub.get("unread").and_then(|v| v.as_i64()).unwrap_or(0) > 0
                            || sub.get("alert").and_then(|v| v.as_bool()).unwrap_or(false)
                    })
                    .unwrap_or(false)
            }
            _ => false,
        };
        println!("ACT {} {screen} {id}", if ok { "ok" } else { "fail" });
    }

    fn write_png(
        path: &str,
        buffer: &slint::SharedPixelBuffer<slint::Rgba8Pixel>,
    ) -> Result<(), String> {
        let file = std::fs::File::create(path).map_err(|e| e.to_string())?;
        let mut encoder = png::Encoder::new(
            std::io::BufWriter::new(file),
            buffer.width(),
            buffer.height(),
        );
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
        writer
            .write_image_data(buffer.as_bytes())
            .map_err(|e| e.to_string())
    }
}

fn arm_check(ui: &App, state: &Shared) {
    fn fail(text: String) {
        eprintln!("CHECK fail: {text}");
        std::process::exit(1);
    }
    let weak = ui.as_weak();
    let state = state.clone();
    let step = Rc::new(std::cell::Cell::new(0u32));
    let marker = format!("zocket-check-{}", std::process::id());
    let timer = slint::Timer::default();
    timer.start(
        slint::TimerMode::Repeated,
        std::time::Duration::from_millis(250),
        move || {
            let Some(ui) = weak.upgrade() else { return };
            let current = step.get();
            step.set(current + 1);
            if current == 40 && !state.borrow().loaded {
                fail("still on the login screen".into());
            }
            if current == 48 {
                if ui.get_header().name != "general" {
                    fail(format!("header is {}", ui.get_header().name));
                }
                send_message(&ui, &state, marker.clone());
            }
            if current == 60 {
                if !ui.get_last_body().contains("zocket-check-") {
                    fail(format!("last body {}", ui.get_last_body()));
                }
                if !scroll::is_at_bottom(
                    ui.get_message_content_y(),
                    ui.get_message_visible_height(),
                    ui.get_message_content_height(),
                    24.0,
                ) {
                    fail("not at bottom after send".into());
                }
                let design = state
                    .borrow()
                    .rooms
                    .iter()
                    .find(|room| room.name == "design")
                    .map(|room| room.id.clone());
                if let Some(id) = design {
                    open_room(&ui, &state, id);
                }
            }
            if current == 72 {
                if ui.get_header().name != "design" {
                    fail(format!(
                        "did not switch to design ({})",
                        ui.get_header().name
                    ));
                }
                if ui.get_last_body().contains("zocket-check-") {
                    fail("design shows the general probe".into());
                }
                eprintln!("CHECK ok");
                let _ = slint::quit_event_loop();
            }
        },
    );
    std::mem::forget(timer);
}

fn arm_bench(ui: &App, started: std::time::Instant) {
    let weak = ui.as_weak();
    let first = Rc::new(std::cell::Cell::new(None::<u128>));
    let first_frame = first.clone();
    let _ = ui.window().set_rendering_notifier(move |rendering, _| {
        if matches!(rendering, slint::RenderingState::AfterRendering) && first_frame.get().is_none()
        {
            first_frame.set(Some(started.elapsed().as_millis()));
        }
    });
    let step = Rc::new(std::cell::Cell::new(0u32));
    let timer = slint::Timer::default();
    timer.start(
        slint::TimerMode::Repeated,
        std::time::Duration::from_millis(250),
        move || {
            let Some(ui) = weak.upgrade() else { return };
            let current = step.get();
            step.set(current + 1);
            if current == 40 {
                let sample = memory::sample();
                eprintln!(
                    "BENCH first_frame_ms={} elapsed_ms={} logged_in={} rss_kb={} private_kb={} messages={}",
                    first.get().unwrap_or(0),
                    started.elapsed().as_millis(),
                    ui.get_screen() != "login",
                    sample.rss_kb,
                    sample.private_kb,
                    ui.get_messages().row_count()
                );
                let _ = slint::quit_event_loop();
            }
        },
    );
    std::mem::forget(timer);
}

pub fn model<M: Clone + 'static>(items: Vec<M>) -> ModelRc<M> {
    ModelRc::new(VecModel::from(items))
}

#[cfg(test)]
mod link_target_tests {
    use super::{link_target, unc_open_target, LinkTarget};

    #[test]
    fn unc_message_link_routes_to_explorer() {
        // Regression: open_message_link handled http(s) only, so a blue
        // UNC path in a message body clicked to nothing.
        assert_eq!(
            link_target(r"unc:\\fileserver\share\docs\a.pdf"),
            Some(LinkTarget::Unc(
                r"\\fileserver\share\docs\a.pdf".to_string()
            ))
        );
        assert_eq!(
            link_target("https://contoso.sharepoint.com/sites/dept/a.pdf?CT=1"),
            Some(LinkTarget::Browser(
                "https://contoso.sharepoint.com/sites/dept/a.pdf?CT=1".to_string()
            ))
        );
        assert_eq!(link_target("unc:not-a-path"), None);
        assert_eq!(link_target("file:///etc/passwd"), None);
        assert_eq!(link_target("javascript:alert(1)"), None);
    }

    #[test]
    fn unc_target_is_folder_or_containing_folder() {
        assert_eq!(
            unc_open_target(r"\\fileserver\share\docs", Some(true)),
            r"\\fileserver\share\docs"
        );
        // A folder whose name looks like a file still opens itself.
        assert_eq!(
            unc_open_target(r"\\fileserver\share\docs.v2", Some(true)),
            r"\\fileserver\share\docs.v2"
        );
        assert_eq!(
            unc_open_target(r"\\fileserver\share\docs\a.pdf", Some(false)),
            r"\\fileserver\share\docs"
        );
        // Unreachable server: extension heuristic.
        assert_eq!(
            unc_open_target(r"\\fileserver\share\docs\a.pdf", None),
            r"\\fileserver\share\docs"
        );
        assert_eq!(
            unc_open_target(r"\\fileserver\share\docs", None),
            r"\\fileserver\share\docs"
        );
    }
}

#[cfg(test)]
mod server_url_tests {
    use super::server_url_missing;

    #[test]
    fn empty_server_url_is_rejected_only_when_the_field_is_shown() {
        assert!(server_url_missing(true, ""));
        assert!(server_url_missing(true, "   "));
        assert!(!server_url_missing(true, "https://chat.example"));
        // Server already known: the field is hidden and its text is not asked for.
        assert!(!server_url_missing(false, ""));
    }
}

#[cfg(test)]
mod card_snippet_tests {
    use super::card_snippet;

    #[test]
    fn multiline_snippet_is_flattened_and_clamped() {
        let long = "おはよう\nありがとうございます。\nごちそうさまでした\nお誕生日おめでとう\nははははは\nこれぐらい\n長い\n文章を書くと\nスクロールがおかしくなる";
        let out = card_snippet(long, 72);
        assert!(!out.contains('\n'), "{out}");
        assert!(out.chars().count() <= 73, "{out}");
        let huge = "あ".repeat(500);
        let out = card_snippet(&huge, 72);
        assert_eq!(out.chars().count(), 73);
        assert!(out.ends_with('…'));
        assert_eq!(card_snippet("  短い\n文  ", 72), "短い 文");
    }
}
