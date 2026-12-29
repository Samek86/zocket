//! Rocket.Chat 0.74.3 client. The web UI talks DDP. This crate uses the REST
//! wrappers for login, the room list, and send, DDP `loadHistory` for the
//! open room, DDP `loadSurroundingMessages` when a search, star, pin, or
//! mention jumps to a message, DDP `loadNextMessages` when that window is
//! scrolled forward, DDP `loadMissedMessages` after the socket reconnects,
//! DDP `updateMessage` and `deleteMessage` for
//! editing, DDP `listEmojiCustom` for custom emoji, and a DDP websocket for
//! `stream-room-messages`, `stream-notify-user`, `stream-notify-logged`, and
//! `stream-notify-all` for custom notification sounds.

mod action_link;
mod admin;
mod admin_pages;
mod apps_admin;
mod audio;
mod audio_assets;
mod broadcast;
mod client;
mod cloud;
mod conference;
mod custom_sound;
mod ddp;
mod directory;
mod dropzone;
mod emoji;
mod external_login;
mod group;
mod highlight;
mod history;
mod host;
mod iframe_login;
mod import_admin;
mod livechat;
mod livechat_desk;
mod livestream;
mod location;
mod login_services;
mod logout;
mod members;
mod net;
mod notify;
mod oauth_app;
mod oembed;
mod otr;
mod presence;
mod prune;
mod quote;
mod reaction;
mod receipt;
mod reply;
mod room_edit;
mod rooms_open;
mod slash;
mod snippet;
mod spotlight;
mod totp;
mod translate;
mod typing;
mod upload;
mod video;
mod webdav;
mod webrtc;

pub use action_link::{
    action_link_params, action_links, client_action, jitsi_call_open, jitsi_timeout_ms, ActionLink,
    ClientAction,
};
pub use admin::{
    admin_room_choice, admin_room_delete_permission, admin_room_facts, admin_room_lines,
    admin_room_name_ok, admin_room_owner, admin_room_write, admin_rooms, admin_user_actions,
    admin_users, delete_user_params, duration_parts, format_bytes, group_settings, info_model,
    insert_or_update_user_params, invitation_emails, number_format, random_password,
    room_subscription_types, send_invitation_email_params, set_admin_status_params,
    set_user_active_status_params, setting_groups, user_role_options, AdminActionPerms, AdminRoom,
    AdminRoomFacts, AdminRoomLine, AdminRoomWrite, AdminUser, AdminUserAction, InfoLine, InfoModel,
    SettingGroup, SettingLine, UserDraft, UserRoleOption, GROUP_LABELS,
};
pub use admin_pages::{
    add_user_to_role_params, apply_permission_toggle, changed_settings,
    clear_integration_history_params, delete_role_params, incoming_curl, incoming_integration,
    incoming_webhook_url, integration_history, integration_history_more,
    integration_history_params, integration_summaries, integrations_show_zapier, js_parse_int,
    log_lines, mailer_params, outgoing_event, outgoing_history_allowed, outgoing_integration,
    package_field, permission_matrix, permission_toggle_method, permission_toggle_params,
    permissions_for_roles, remove_user_from_role_params, replay_outgoing_integration_params,
    role_delete_error, save_role_params, save_server_settings_params, section_has_changes,
    section_setting_ids, setting_action_method, setting_editors, settings_dirty, strip_ansi,
    users_in_role_params, zapier_embed_file_url, zapier_embed_html, IncomingDraft,
    IntegrationHistory, IntegrationSummary, LogLine, OutgoingDraft, OutgoingEvent, PermissionCell,
    PermissionRole, PermissionRow, SettingChange, SettingDraft, SettingEditor,
    INTEGRATION_HISTORY_PAGE, OUTGOING_EVENTS, ZAPIER_EMBED_SCRIPT, ZAPIER_PAGE, ZAPIER_ROUTE,
};
pub use apps_admin::{
    api_url, app_row, apply_saved, as_latest_list, changed_app_settings, compiler_note, curl_line,
    enabled_status, highest_version, install_api_path, install_body, installed_id, log_args,
    manage_app, marketplace_categories_url, marketplace_download_url, marketplace_list_url,
    marketplace_versions_url, methods_label, morph_settings, name_matches, semver_gt,
    set_setting_bool, set_setting_choice, set_setting_text, show_download, sort_apps, status_body,
    status_label_key, support_is_email, tag_installed, wrap_installed, zip_file, AppRow,
    MARKETPLACE_VERSION, PAGE_ERROR,
};
pub use conference::{
    advance_jitsi_timeout, bbb_call_params, bbb_is_live, bbb_join_url, can_manage_call,
    jitsi_timeout_params, jitsi_url, read_jitsi_timeout, set_jitsi_timeout, set_streaming_call,
    show_bbb, show_jitsi,
};
pub use import_admin::{
    binary_string, download_import_body, file_size_note, format_error, history_count,
    history_has_counters, history_has_errors, history_status_key, import_progress_params,
    import_toast_key, importer, importers, message_error_bits, prepare_route, progress_counts,
    progress_for_key, progress_label_key, progress_route, read_file_data, rest_error_code,
    restart_import_params, selection_data_params, selection_input, setup_importer_params,
    shown_user, start_import_params, uncheck_ids, upload_import_body, user_label, FileData,
    FileSizeNote, Importer, PrepareRoute, ProgressRoute,
};
pub use members::{
    direct_error_opens_profile, member_click, member_offset, member_page, show_members_list,
    ListedMember, MemberClick, MemberPage, MemberQuery, MEMBER_PAGE,
};

pub use audio::{
    attachment_url, file_name, format_elapsed, recording_allowed, wav_duration_ms, wav_s16le,
    MIME as AUDIO_MIME,
};
pub use audio_assets::{
    account_sounds, apply_sound_change, builtin_assets, desktop_allowed,
    desktop_notification_control, desktop_permission, merge_audio_assets, notification_sound_path,
    requests_desktop_permission, room_sounds, sound_change, AudioAsset, DesktopNotificationControl,
    DesktopPermission, ListedSound, SoundChange, SoundFile,
};

pub use broadcast::{
    broadcast_status_params, camera_clear_params, camera_streaming_options,
    camera_streaming_params, chunk_payload, livestream_get_params, livestream_settings_present,
    media_socket_url, oauth_popup_url, parse_camera_broadcast, record_press, recorder_mime,
    set_broadcast_status_params, set_livestream_status_params, show_camera_button,
    socket_url_accepted, status_label, status_matches, stream_status_params,
    user_data_has_livestream, CameraBroadcast, MediaFeed, RecordPress, CAPTURE_MIME, CHUNK_MS,
    POPUP_POLL, PREVIEW_WIDTH, STATUS_BROADCASTING, STATUS_FINISHED, STATUS_POLL, STATUS_PREPARING,
    STATUS_READY, STATUS_STARTING, STOP_CLOSE,
};
pub use client::{fetch_public_json, run_iframe_login, IframeRun, Rc0743Session, SearchCursor, SearchOutcome};
pub use cloud::{
    cloud_connect_params, cloud_connected, cloud_login_url, cloud_page, cloud_pane, cloud_status,
    cloud_update_email_params, CloudPane, CloudStatus,
};
pub use custom_sound::{
    admin_sound_list, custom_sound_asset_path, custom_sounds_params, delete_custom_sound_params,
    prepare_sound, sound_for_upload, sound_random, upload_custom_sound_params, AdminSound,
    SoundDraft, SoundFormError, SoundPrepared,
};
pub use ddp::{
    apply_local_edit, delete_message_params, iso_millis, message_from_value, parse_frame,
    parse_publication, remove_bulk, remove_message, set_reaction_params, ts_string,
    update_message_params, upsert_message, BulkDelete, LiveEvent, PubEvent,
};
pub use directory::{
    browse_channels_params, channel_name, create_room_params, directory_path, parse_browse_page,
    token_add_ready, tokenpass_blocks_create, tokenpass_rule, upsert_token, BrowsePage,
    BrowseQuery, ChannelName, RoomExtras, TokenNeed, TokenRule,
};
pub use dropzone::{
    drag_accepts, hides_flex_on_click, over_room, preview_order, show_overlay, user_can_drop,
    RoomColumn,
};
pub use emoji::{
    admin_emoji_list, apply_emoji_change, delete_emoji_custom_params, emoji_asset_path,
    emoji_image_bust, full_emoji_data_params, list_emoji_custom, list_emoji_custom_params,
    logged_event, parse_emoji_custom, prepare_emoji, upload_emoji_custom_params, AdminEmoji,
    CustomEmoji, EmojiChange, EmojiDraft, EmojiFormError, EmojiPrepared, LoggedNotice,
};
pub use external_login::{
    confirmation_email_params, email_is_valid, login_failure, login_field_error,
    login_flags_from_public, login_flags_path, login_kind, login_outcome, login_request,
    login_token_body, parse_login_link, parse_login_token_url, resume_login_body, saml_login_body,
    LoginError, LoginFlags, LoginKind, LoginLink, LoginOutcome, LoginTokenLink,
};
pub use group::{
    activity_stamp, header_actions, hide_room_params, is_last_owner_error, leave_room_params,
    mark_room_favorite, mark_room_hidden, mark_room_read, mark_room_unread, note_message,
    read_messages_params, refresh_activity, returns_home, room_menu, room_warning_key, sidebar,
    sole_room_owner, toggle_favorite_params, unread_messages_params, HeaderAction, HeaderContext,
    RoomMenuEntry, RoomMenuRoom, SideEntry, SidebarOptions,
};
pub use highlight::{highlight_html, highlight_parts};
pub use history::{
    accept_stream_message, effective_search_all, flex_list_pages, initial_search_limit,
    jump_action, merge_messages,
    missed_after_reconnect, missed_cursor, missed_params, next_cursor, next_flex_list_limit,
    next_params, next_search_limit, parse_missed, parse_next, parse_surrounding, prepend_unique,
    publication_has_more, search_method_params, search_setup, search_step, snippet_shows_more,
    surrounding_params, HistoryPage, HistoryWindow, Jump, NextPage, SearchSetup, SurroundingPage,
    FLEX_LIST_LIMIT, GLOBAL_SEARCH_PAGE_SIZE, HISTORY_LIMIT,
};
pub use host::{
    add_host, host_title, info_request, retry_url, server_initials, server_monogram,
    validate_server, AddedHost, HostFailure, InfoRequest,
};
pub use iframe_login::{
    api_endpoint, call_iframe_api, classify_api_body, electron_page_url, iframe_api_url_allowed,
    iframe_settings_from_public, iframe_settings_path, login_body, should_try_login,
    try_login_ready, IframeApiOutcome, IframeMoment, IframeSettings, IFRAME_PAGE_BLOCK,
};
pub use livechat::{
    add_agent_params, add_manager_params, added_agent, agent_record, agents_subscription_params,
    apply_trigger_part, available_agents, blank_department, blank_trigger, choice_enabled,
    custom_field_error, custom_field_form, custom_field_name_ok, custom_field_params,
    custom_field_rows, custom_fields_list_params, custom_fields_one_params, dashboard_heading,
    department_agents_params, department_error, department_form, department_params,
    department_rows, departments_list_params, departments_one_params, livechat_people,
    manager_link_on, manager_links, managers_params, queue_sender_disabled, radio_choice,
    remove_agent_params, remove_custom_field_params, remove_department_params,
    remove_manager_params, remove_trigger_params, role_exceptions, selected_agents, trigger_form,
    trigger_params, trigger_rows, triggers_list_params, triggers_one_params, user_suggests,
    username_error, with_agent, without_agent, write_agent_inputs, yes_no_key, AgentChoice,
    CustomFieldForm, CustomFieldRow, CustomFieldSave, DepartmentForm, DepartmentRow,
    DepartmentSave, LivechatPerson, ManagerLink, TriggerAction, TriggerCondition, TriggerForm,
    TriggerRow, TriggerSave, UserSuggest,
};
pub use livechat::{
    agent_label, apply_agent_status, can_see_buttons, change_status_params, close_comment_error,
    close_room_params, current_chats, custom_rows, edit_seed, enabled_departments, forward_agents,
    guest_pool, has_subscription, header_icon as livechat_header_icon, manager_visible, moment_ms,
    navigation_pages, next_agent_status, next_chat_limit, options_menu, parse_user_agent,
    past_chats, past_title, queue_departments, queue_link_visible, queue_page_allowed,
    remove_room_params, return_inquiry_params, room_facebook, room_sms, room_tags,
    room_title as livechat_room_title, room_topic, room_visitor_id, rooms_params,
    rows as livechat_rows, save_info_params, section_visible as livechat_section_visible,
    sends_messages, show_options, sidebar_label as livechat_sidebar_label,
    status_after_failure as livechat_status_after_failure, status_key,
    status_of as livechat_status, toggle_hint_key as livechat_toggle_hint,
    toggle_icon as livechat_toggle_icon, transfer_params, visitor_face, visitor_history_params,
    visitor_params, visitor_status as livechat_visitor_status, AgentGate, ChatRow, CustomRow,
    EditSeed, NavPage, OptionsItem, ParsedAgent, PastChat, QueueAgent, QueueDepartment, RoomFilter,
    VisitorFace, VisitorMail, CHANGE_STATUS as LIVECHAT_CHANGE_STATUS, CHAT_PAGE, QUEUE_ROW,
};
pub use livechat::{
    appearance_after_reset, appearance_committed, appearance_from_docs, appearance_params,
    appearance_subscription_params, bool_seed, css_color, install_notice, install_script,
    judge_clock, local_to_utc, office_enabled_seed, office_enabled_value, office_from_docs,
    office_rows, office_subscription_params, parse_appearance_message, public_setting_value,
    rtrim_slashes, save_office_hours_params, save_setting_params, seed_bool, utc_to_local,
    AppearanceValues, OfficeDay, APPEARANCE_IDS, OFFICE_SAVE_ORDER,
};
pub use livechat_desk::{
    agent_table, analytics_agent_params, analytics_chart_params, analytics_groups,
    analytics_overview_params, chart_by_value, chart_points, composer_notice, custom_range,
    day_window, default_range, external_notes, external_params, facebook_pages, facebook_params,
    facebook_state, facebook_step, format_l, format_range_day, group_by_value, hour_labels,
    monitor_params, monitor_snapshot, overview_metrics, preset_range, seconds_clock, shift_range,
    show_next, show_prev, subscribe_succeeded, test_disabled_edited, test_disabled_saved,
    timings_overview, webhook_from_docs, webhook_save_params, AnalyticsGroup, ChartChoice,
    DateFault, DateRange, ExternalNote, FacebookPage, FacebookStep, Metric, MonitorSnap, Now,
    Point, WebhookForm, CHART_COLORS, WEBHOOK_DOCS,
};
pub use livestream::{
    announcement_settings_params, announcement_update, broadcast_announcement,
    clear_streaming_options, livestream_is_live, options_from_url, play_url,
    save_streaming_options, should_clear_announcement, show_livestream, stream_options,
    streaming_settings_params, StreamOptions,
};
pub use location::{
    location_params, maps_link, message_point, preview_map, share_available, shared_place,
    GeoPoint, SharedPlace,
};
pub use login_services::{
    cas_login_body, cas_service_url, credential_not_ready, login_service_settings,
    login_service_settings_path, login_services, oauth_login_body, poll_event, poll_stop,
    random_id, random_secret, saml_authorize_url, saml_credential_token,
    service_configurations_path, start_external_login, ExternalStart, LoginService, PollEvent,
    PollStop, BLOCKSTACK_BLOCK, EXTERNAL_POLL_INTERVAL, EXTERNAL_POLL_TIMEOUT, OAUTH_BLOCK,
};
pub use logout::{
    drop_messagebox_drafts, is_messagebox_draft, load_messagebox, logout_calls, messagebox_key,
    meteor_user, public_setting_path, public_setting_string, store_messagebox,
};
pub use notify::{
    apply_marked_unread, apply_subscription, audio_notice, close_action, desktop_notice,
    desktop_plan, effective_duration, mark_all_read_rids, message_sound, notification_call,
    play_audio, session_unread, should_play_new_room, strip_tags, subscription_change, tray_menu,
    tray_summary, tray_tooltip, window_title, AudioNotice, CloseAction, DesktopNotice, DesktopPlan,
    NotificationCall, SessionUnread, SubscriptionChange, TrayMark, TraySummary, UnreadRoom,
};
pub use oauth_app::{
    add_oauth_app_params, blank_oauth_app, delete_oauth_app_params, oauth_app_form,
    oauth_app_payload, oauth_app_rows, oauth_endpoints, update_oauth_app_params, OAuthAppForm,
    OAuthAppRow,
};
pub use oembed::{
    apply_collapse, apply_download_images, can_hide_preview, collapse_update,
    download_images_update, embed_enabled, fetch_media, frame_box, grain_icon_box, image_box,
    keep_local_url_state, message_previews, poster_key, preview_uses_session_auth, row_kind,
    sandstorm_offer_params, video_box, video_player, EmbedPolicy, Preview, PreviewKind, MEDIA_CAP,
    PREVIEW_IMAGE_CAP,
};
pub use otr::{
    both_online, notify_params, parse_otr_args, peer_from_room, OtrEffect, OtrEvent, OtrRoom,
    OTR_TRUST_NOTE,
};
pub use presence::{
    apply_presence, parse_user_profile, parse_users_presence, presence_status, read_status,
    user_info_path, PresenceUpdate, UserProfile,
};
pub use prune::{
    clean_room_history_params, drive_prune, filter_username, is_email, mail_exceptions,
    mail_messages_params, moment_llt, prepare_mail, removed_count, resolve_prune,
    run_clean_room_history, send_mail, CleanCall, Clock, MailBlock, MailDraft, MailInput, MailPrep,
    PruneError, PruneFields, PrunePlan, PruneSpan, LATEST_MS, OLDEST_MS, PRUNE_LIMIT,
};
pub use quote::{parse_message_link, MessageLink};
pub use reaction::{reaction_tip, ReactionTip};
pub use receipt::{
    get_read_receipts_frame, get_read_receipts_params, message_unread, parse_read_receipts,
    receipt_display_name, receipt_mark, ReadReceipt,
};
pub use reply::{composer_has_text, reply_message, show_broadcast_reply, strip_quote_prefix, ReplyDraft};
pub use room_edit::{
    add_users_to_room_params, can_add_users, diff_room_edit, edit_fields, initial_draft,
    method_frame, purge_notice, purge_timeout, room_facts, room_id_params,
    save_room_settings_params, user_autocomplete_params, user_autocomplete_sub, EditFields,
    FieldGate, PurgeNotice, RoomDraft, RoomEditCall, RoomEditConfirm, RoomEditPlan, RoomFacts,
    RoomPerms, RoomPolicy,
};
pub use rooms_open::{
    keep_live_message, max_rooms_open, plan_stream_sync, HeldStreams, OpenOutcome, RoomSlots,
    StreamChange,
};
pub use slash::{
    client_slash_commands, commands_list_path, merge_commands, meteor_id, parse_commands_list,
    slash_command_call, slash_command_params, slash_invocation, SlashCommand, SlashMessage,
};
pub use snippet::{
    decode_uri_component, encode_uri_component, parse_snippet_link, show_snippet_action,
    snippet_body, snippet_created_text, snippet_download_path, snippet_message_params,
    snippet_name_error, snippet_system,
};
pub use spotlight::{
    local_spotlight, merge_spotlight, parse_spotlight_rooms, parse_spotlight_users,
    spotlight_direct_names, spotlight_room_params, spotlight_scope, spotlight_sidebar_params,
    spotlight_user_params, SpotlightAction, SpotlightHit, SpotlightRoom, SpotlightScope,
    SpotlightSelf, SpotlightSource, SpotlightSub, SpotlightUser,
};
pub use totp::{
    backup_codes, codes_remaining, format_backup_codes, is_totp_invalid, is_totp_required,
    login_payload, totp_rejected, totp_setup, TotpSetup,
};
pub use translate::{
    language_allowed, language_name, parse_languages, save_settings_params, selected_language,
    show_translate_action, show_translate_tab, show_translated_mark, show_translation,
    stream_translation, supported_languages_params, target_language, toggle_action,
    translate_attachments, translate_message_params, translated_body, translation_text,
    StreamTranslate, SupportedLanguage, Toggle,
};
pub use typing::{
    is_own_typing, shown_name, typing_method_message, typing_params, ComposerTyping, TypingNotice,
};
pub use upload::{
    apply_collapse_switch, attachment_collapsed, attachment_media, attachment_video_url,
    check_upload, content_disposition_filename, content_type_allowed, encode_uri, fetch_file,
    fetch_file_capped, file_upload_path, format_upload_bytes, keep_local_attachment_state,
    max_file_bytes, mime_from_name, pdf_canvas_link, percent, post_rooms_upload, progress_label,
    render_pdf_first_page, upload_mime, wait_child_timeout, FetchedFile, Media, MediaKind,
    Transfer, UploadBlock, UploadPolicy, UploadSpec, CANCELLED, DEFAULT_WHITELIST,
    FILE_DOWNLOAD_CAP, PDF_CANVAS_DPI, PDF_CANVAS_SCALE,
};
pub use video::{
    composer_actions, file_name as video_file_name, is_webm, place_dialog, video_message_visible,
    ComposerEntry, DialogFrame, RecordClick, Take, VideoChrome, MIME as VIDEO_MIME,
};
pub use webdav::{
    absolute_url, account_for_menu, account_gaps, account_label, add_account_params,
    decode_ejson_binary, ejson_binary, folder_is_root, get_file_params, list_params, listed_mime,
    message_has_file, node_thumb, parent_folder, plus_entries, read_add, read_file_bytes,
    read_list, read_upload, remove_account_params, same_server, save_target, show_save_action,
    strip_http_scheme, upload_file_params, upload_menu_id, webdav_account, AccountDraft,
    AccountGaps, NodeThumb, PlusEntry, SaveTarget, WebdavAccount, WebdavNode,
};
pub use webrtc::{
    answer_description_payload, candidate_payload, description_payload, enabled_for,
    fontello_glyph, ice_state_text, parse_ice_servers, parse_room_webrtc, parse_user_webrtc,
    status_outbound, status_payload, user_card_call_actions, user_outbound, AnswerRequest,
    CallAction, CallEffect, CallSession, ChromeButton, DescriptionParts, IceServer, IncomingPrompt,
    JoinInput, LocalUrl, MediaFlags, OfferRequest, Outbound, RemoteAnswer, RemoteCandidate,
    RemoteItem, WebRtcFrame, WebRtcScope, CALL_IN_PROGRESS, LOCAL_PREVIEW, NOTIFY_ROOM,
    NOTIFY_USER, SCREEN_SHARE_AVAILABLE, USERS_OF_ROOM, VIDEO_BUTTONS_RENDERED,
};

use std::fmt;

pub use serde_json::Value;

/// One open session. The UI depends on this trait, not on REST or DDP details.
pub trait Session: Send + Sync {
    fn auth(&self) -> &Auth;
    /// `GET` a REST path (for example `/api/v1/me`) with the session headers.
    fn get_json(&self, path: &str) -> Result<Value, Error>;
    /// `POST` JSON to a REST path with the session headers.
    fn post_json(&self, path: &str, body: Value) -> Result<Value, Error>;
    /// `GET` raw bytes (avatars, assets, file downloads).
    ///
    /// `content_type` is the Content-Type header, or empty when the server
    /// sent none. `filename` is parsed from Content-Disposition when present,
    /// so a Japanese or Korean upload name is not lost. The read stops at
    /// [`FILE_DOWNLOAD_CAP`].
    fn get_bytes(&self, path: &str) -> Result<FetchedFile, Error>;
    /// Auto-loaded content (attachment images, a PDF canvas) must pass a cap.
    /// An explicit user save may use [`Self::get_bytes`], which is still
    /// capped at [`FILE_DOWNLOAD_CAP`].
    fn get_bytes_capped(&self, path: &str, cap: usize) -> Result<FetchedFile, Error> {
        let fetched = self.get_bytes(path)?;
        if fetched.bytes.len() > cap {
            return Err(Error::Message("download is too large".into()));
        }
        Ok(fetched)
    }
    /// GET an oEmbed image. External hosts are fetched with no session headers.
    fn fetch_preview_image(&self, url: &str) -> Result<Vec<u8>, Error>;
    /// GET a video or audio file for the inline player. Same cookie rule as an image.
    fn fetch_media(&self, url: &str) -> Result<Vec<u8>, Error>;
    /// `POST /api/v1/rooms.upload/:rid` as multipart.
    fn upload(
        &self,
        room_id: &str,
        name: &str,
        mime: &str,
        data: Vec<u8>,
        msg: &str,
    ) -> Result<Value, Error>;
    /// A DDP method call that waits for its `result` frame.
    ///
    /// [`Error::Timeout`] means the wait ended. The command was cancelled if
    /// it had not been sent yet, but it may already have run if it was sent.
    /// The UI must not blindly resend.
    fn call(&self, method: &str, params: Value) -> Result<Value, Error>;
    /// Subscribe, collect every `added` document, unsubscribe on `ready`.
    /// The 0.74.3 flex tab loads starred, pinned, mentions and files this way.
    fn subscribe(&self, name: &str, params: Value) -> Result<Vec<Value>, Error>;
    fn rooms(&self) -> Result<Vec<Room>, Error>;
    fn history(&self, room: &Room) -> Result<Vec<ChatMessage>, Error>;
    fn send(&self, room_id: &str, text: &str) -> Result<ChatMessage, Error>;
    /// `GET commands.list`, including later pages, plus client-only `/open`.
    fn slash_commands(&self) -> Result<Vec<SlashCommand>, Error>;
    /// DDP `slashCommand` with `{ cmd, params, msg }`.
    fn slash_command(&self, cmd: &str, params: &str, msg: &SlashMessage) -> Result<Value, Error>;
    fn members(&self, room: &Room) -> Result<Vec<Member>, Error>;
    fn files(&self, room: &Room) -> Result<Vec<String>, Error>;
    fn mentions(&self, room: &Room) -> Result<Vec<ChatMessage>, Error>;
    /// Visible room (typing) and every room `RoomManager` still has open.
    fn watch(&self, visible: &str, open: &[String]);
    fn mark_read(&self, room_id: &str);
    fn toggle_favorite(&self, room_id: &str, favorite: bool);
    /// DDP `hideRoom`. Room info and the sidebar row menu both use this.
    fn hide_room(&self, room_id: &str) -> Result<(), Error>;
    /// DDP `leaveRoom`. The error text is `error-you-are-last-owner` for the last owner.
    fn leave_room(&self, room_id: &str) -> Result<(), Error>;
    /// DDP `unreadMessages(null, rid)`, the sidebar mark-unread call.
    fn mark_unread(&self, room_id: &str) -> Result<(), Error>;
    /// `Meteor.call('stream-notify-room', rid + '/typing', shownName, typing)`.
    /// `shown_name` is `user.name` when `UI_Use_Real_Name` is on, otherwise `username`.
    fn notify_typing(&self, room_id: &str, shown_name: &str, typing: bool);
    fn poll(&self) -> Vec<LiveEvent>;
    /// `Meteor.logout` then `logoutCleanUp(Meteor.user())`.
    ///
    /// `me` is the `GET /api/v1/me` body. The `logout` method runs first. The
    /// sidebar callback ignores that method's error and still calls
    /// `logoutCleanUp`. The socket closes after both calls.
    fn logout(&self, me: &Value) -> Result<(), Error>;
    /// Closes the DDP socket and ends its thread without logging out.
    fn shutdown(&self);
}

#[derive(Debug, Clone)]
pub struct Auth {
    pub server: String,
    pub user_id: String,
    pub token: String,
    pub username: String,
    pub name: String,
}

#[derive(Debug, Clone)]
pub struct Room {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub topic: String,
    pub unread: i32,
    pub alert: bool,
    pub favorite: bool,
    pub open: bool,
    pub last_message: String,
    pub users_count: i32,
    /// The subscription document from `subscriptions.get`.
    pub sub: Value,
    /// The room document from `rooms.get` (`Null` when the room was not returned).
    pub room: Value,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ChatMessage {
    pub id: String,
    pub room_id: String,
    pub text: String,
    pub username: String,
    pub name: String,
    pub ts: String,
    /// Meteor message type (`uj`, `ul`, …). Empty for a normal message.
    pub kind: String,
    /// The whole message document (attachments, reactions, editedAt, …).
    pub raw: Value,
}

impl ChatMessage {
    pub fn system(&self) -> bool {
        !self.kind.is_empty()
    }
}

#[derive(Debug, Clone)]
pub struct Member {
    pub username: String,
    pub name: String,
    pub status: String,
}

#[derive(Debug)]
pub enum Error {
    Message(String),
    /// The DDP call or subscription waited out its deadline.
    /// Display text matches [`Error::Message`].
    ///
    /// The command was cancelled if it had not been sent. If it was already
    /// sent, the server may still run it. Callers must not blindly resend.
    Timeout(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Message(text) | Error::Timeout(text) => f.write_str(text),
        }
    }
}

impl std::error::Error for Error {}

impl Error {
    pub fn is_timeout(&self) -> bool {
        matches!(self, Error::Timeout(_))
    }
}

pub fn connect(server: &str, username: &str, password: &str) -> Result<Rc0743Session, Error> {
    Rc0743Session::login(server, username, password)
}

/// Public REST call without a session (server info, settings, registration).
pub fn public_post(server: &str, path: &str, body: Value) -> Result<Value, Error> {
    client::public_post(server, path, body)
}

pub fn public_get(server: &str, path: &str) -> Result<(String, Vec<u8>), Error> {
    client::public_get(server, path)
}

pub fn public_json(server: &str, path: &str) -> Result<Value, Error> {
    client::public_json(server, path)
}

pub fn download_url(url: &str, cap: usize) -> Result<Vec<u8>, Error> {
    client::download_url(url, cap)
}

/// DDP method without a session. The login form's `sendConfirmationEmail`.
pub fn call_public_method(server: &str, method: &str, params: Value) -> Result<Value, Error> {
    client::call_public_method(server, method, params)
}

pub fn display_time(ts: &str) -> String {
    // "2026-11-19T03:21:05.123Z" -> "03:21"
    if ts.len() >= 16 && ts.as_bytes().get(10) == Some(&b'T') {
        ts[11..16].to_string()
    } else {
        ts.to_string()
    }
}

pub fn display_date(ts: &str) -> String {
    if ts.len() >= 10 {
        ts[..10].to_string()
    } else {
        ts.to_string()
    }
}
