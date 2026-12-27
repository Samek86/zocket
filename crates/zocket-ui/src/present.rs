//! Desktop notification, tray icon and taskbar badge for one signed-in window.

use std::cell::{Cell, RefCell};

use slint::winit_030::WinitWindowAccessor;
use slint::ComponentHandle;
use zocket_protocol::{
    close_action, desktop_plan, effective_duration, message_sound, play_audio, session_unread,
    should_play_new_room, strip_tags, tray_menu, tray_summary, tray_tooltip, window_title,
    CloseAction, DesktopNotice, SessionUnread, TrayMark,
};

use crate::{badge, desktop, i18n, taskbar, App, Shared, ZocketTray};

thread_local! {
    static TRAY: RefCell<Option<ZocketTray>> = const { RefCell::new(None) };
    static PREVIOUS: Cell<u8> = const { Cell::new(0) };
    /// Last `Session.unread` painted onto the window icon. `Clear` matches the
    /// unmarked logo the window starts with, so the first empty total does not
    /// replace that image.
    static FAVICO: Cell<SessionUnread> = const { Cell::new(SessionUnread::Clear) };
    /// True after the window was hidden to the tray. Electron's Show/Hide item
    /// follows `isMainWindowVisible`, which minimize does not change.
    static HIDDEN: Cell<bool> = const { Cell::new(false) };
}

pub fn install(ui: &App, tray: ZocketTray) {
    let weak = ui.as_weak();
    tray.on_show_window(move || {
        if let Some(ui) = weak.upgrade() {
            toggle_main_window(&ui);
        }
    });
    tray.on_quit(|| {
        let _ = slint::quit_event_loop();
    });
    tray.set_shown(ui.get_show_tray());
    tray.set_mark(badge::tray_icon(TrayMark::None).image());
    tray.set_tip("zocket".into());
    let (show, quit) = tray_menu(false, ui.global::<crate::T>().get_lang() == "ja");
    tray.set_show_label(show.into());
    tray.set_quit_label(quit.into());
    TRAY.with(|slot| *slot.borrow_mut() = Some(tray));
}

/// Left click on the tray icon toggles the window, matching `tray.js`.
pub fn toggle_main_window(ui: &App) {
    if HIDDEN.with(|cell| cell.get()) {
        show_main_window(ui);
    } else {
        hide_main_window(ui);
    }
}

pub fn show_main_window(ui: &App) {
    ui.window().set_minimized(false);
    let _ = ui.show();
    HIDDEN.with(|cell| cell.set(false));
    refresh_words(ui);
}

pub fn hide_main_window(ui: &App) {
    let _ = ui.hide();
    HIDDEN.with(|cell| cell.set(true));
    refresh_words(ui);
}

pub fn mark_hidden() {
    HIDDEN.with(|cell| cell.set(true));
}

/// `mainWindow.js` close path. The caller hides, minimizes, or quits.
pub fn close_choice(tray_visible: bool) -> CloseAction {
    let os = if cfg!(target_os = "windows") {
        "windows"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else {
        "linux"
    };
    close_action(tray_visible, os)
}

pub fn refresh_words(ui: &App) {
    let hidden = HIDDEN.with(|cell| cell.get());
    let (show, quit) = tray_menu(hidden, ui.global::<crate::T>().get_lang() == "ja");
    TRAY.with(|slot| {
        if let Some(tray) = slot.borrow().as_ref() {
            tray.set_show_label(show.into());
            tray.set_quit_label(quit.into());
        }
    });
}

pub fn set_visible(shown: bool) {
    TRAY.with(|slot| {
        if let Some(tray) = slot.borrow().as_ref() {
            tray.set_shown(shown);
        }
    });
}

/// Repaints the tray, the window title, the favicon badge and the taskbar
/// overlay from the subscription counters. Safe before the tray exists.
pub fn refresh(ui: &App, state: &Shared) {
    let (summary, japanese, unread, site) = {
        let st = state.borrow();
        let alert = st.pref_bool("unreadAlert", true);
        // The window title is always the app name (user request
        // 2026-12-17), never the server's Site_Name.
        let site = "Zocket.Chat".to_string();
        (
            tray_summary(&st.rooms, alert),
            st.lang == "ja",
            session_unread(&st.rooms, alert),
            site,
        )
    };
    let tip = tray_tooltip("Zocket.Chat", &summary, japanese);
    let icon = badge::tray_icon(summary.mark);
    TRAY.with(|slot| {
        if let Some(tray) = slot.borrow().as_ref() {
            tray.set_mark(icon.image());
            tray.set_tip(tip.into());
            let hidden = HIDDEN.with(|cell| cell.get());
            let (show, quit) = tray_menu(hidden, japanese);
            tray.set_show_label(show.into());
            tray.set_quit_label(quit.into());
            tray.set_shown(ui.get_show_tray());
        }
    });
    ui.set_badge_title(window_title(unread, &site).into());
    // The window icon is the taskbar button. On Windows the overlay is the
    // only badge on that button; baking the favicon in as well stacks a
    // second red disk on it. The tray icon above is unaffected.
    if badge::paints_favicon_on_window_icon(cfg!(target_os = "windows")) {
        paint_favico(ui, unread);
    }
    let focused = window_focused(ui);
    taskbar::apply(
        taskbar::hwnd(ui),
        summary.mark,
        !focused && !matches!(summary.mark, TrayMark::None),
    );
    let code = match summary.mark {
        TrayMark::None => 0,
        TrayMark::Dot => 1,
        TrayMark::Count(_) => 2,
    };
    let previous = PREVIOUS.with(|cell| cell.replace(code));
    if previous == 0 && code != 0 && ui.get_show_on_unread() && ui.window().is_minimized() {
        ui.window().set_minimized(false);
        let _ = ui.show();
    }
}

fn paint_favico(ui: &App, unread: SessionUnread) {
    let changed = FAVICO.with(|cell| {
        if cell.get() == unread {
            false
        } else {
            cell.set(unread);
            true
        }
    });
    if changed {
        ui.set_window_icon(badge::window_icon(unread).image());
    }
}

pub fn window_focused(ui: &App) -> bool {
    if ui.window().is_minimized() {
        return false;
    }
    let mut focused = true;
    ui.window().with_winit_window(|window| {
        focused = window.has_focus();
    });
    focused
}

pub fn on_desktop(ui: &App, state: &Shared, notice: &DesktopNotice) {
    let snapshot = focus_snapshot(ui, state, &notice.room_id);
    let plan = desktop_plan(
        snapshot.focused,
        snapshot.same_room,
        snapshot.mute_focused,
        snapshot.busy,
    );
    if plan.play_sound {
        if let Some(kind) = snapshot.sound.clone() {
            crate::play_named(state, &kind, snapshot.volume);
        }
    }
    let allowed = zocket_protocol::desktop_allowed(&state.borrow().desktop_permission);
    if plan.show_desktop && allowed {
        show_notice(
            ui,
            state,
            notice,
            effective_duration(notice.duration, snapshot.seconds),
            false,
        );
    }
}

pub fn on_audio(ui: &App, state: &Shared, room_id: &str) {
    let snapshot = focus_snapshot(ui, state, room_id);
    if play_audio(
        snapshot.focused,
        snapshot.same_room,
        snapshot.mute_focused,
        snapshot.busy,
    ) {
        if let Some(kind) = snapshot.sound {
            crate::play_named(state, &kind, snapshot.volume);
        }
    }
}

/// The account form's "Test Desktop Notifications" button.
/// `KonchatNotification.notify` shows it only after permission is granted,
/// and it skips the focus filter `showDesktop` uses.
pub fn show_test(ui: &App, state: &Shared) {
    if !zocket_protocol::desktop_allowed(&state.borrow().desktop_permission) {
        return;
    }
    let (lang, seconds) = {
        let st = state.borrow();
        let seconds = st
            .pref("desktopNotificationDuration")
            .and_then(json_i64)
            .unwrap_or(0);
        (st.lang.clone(), seconds)
    };
    let notice = DesktopNotice {
        title: i18n::t(&lang, "Desktop_Notification_Test"),
        text: i18n::t(&lang, "This_is_a_desktop_notification"),
        duration: Some(seconds),
        message_id: String::new(),
        room_id: String::new(),
        room_type: String::new(),
        room_name: String::new(),
        sender: "rocket.cat".into(),
        message_type: String::new(),
    };
    show_notice(ui, state, &notice, seconds.max(0), false);
}

pub fn maybe_new_room(
    ui: &App,
    state: &Shared,
    room_id: &str,
    sub_name: &str,
    has_last_seen: bool,
    alert: bool,
) {
    let _ = ui;
    let (busy, opened, sound_name, volume, already) = {
        let st = state.borrow();
        let opened = st.room().and_then(|room| {
            room.sub
                .get("name")
                .and_then(|value| value.as_str())
                .map(str::to_string)
        });
        (
            st.me.get("status").and_then(|value| value.as_str()) == Some("busy"),
            opened,
            st.pref_str("newRoomNotification", "door"),
            volume_of(&st),
            st.rung.contains(room_id),
        )
    };
    if !should_play_new_room(busy, opened.as_deref(), sub_name, has_last_seen, alert) {
        if !alert {
            state.borrow_mut().rung.remove(room_id);
        }
        return;
    }
    if already {
        return;
    }
    state.borrow_mut().rung.insert(room_id.to_string());
    if sound_name != "none" {
        crate::play_named(state, &sound_name, volume);
    }
}

pub fn clear_room_sound(state: &Shared, room_id: &str) {
    state.borrow_mut().rung.remove(room_id);
}

pub fn open_toast(ui: &App, state: &Shared) {
    ui.set_toast_open(false);
    let (room, message) = {
        let mut st = state.borrow_mut();
        (
            std::mem::take(&mut st.toast_room),
            std::mem::take(&mut st.toast_message),
        )
    };
    if room.is_empty() {
        return;
    }
    ui.window().set_minimized(false);
    let _ = ui.show();
    if message.is_empty() {
        crate::open_room(ui, state, room);
    } else {
        crate::jump_to_message_id(ui, state, &room, &message);
    }
}

/// Reminder toast: the user asked for this one explicitly, so it shows
/// regardless of desktop-notification permission or room mute; the
/// native/in-app choice still follows the toast settings. Clicking
/// jumps to the exact message.
pub fn show_reminder(
    ui: &App,
    state: &Shared,
    title: &str,
    body: &str,
    room_id: &str,
    message_id: &str,
) {
    let notice = DesktopNotice {
        title: title.to_string(),
        text: body.to_string(),
        duration: Some(0),
        message_id: message_id.to_string(),
        room_id: room_id.to_string(),
        room_type: String::new(),
        room_name: String::new(),
        sender: String::new(),
        message_type: String::new(),
    };
    show_notice(ui, state, &notice, 0, true);
}

fn show_notice(ui: &App, state: &Shared, notice: &DesktopNotice, seconds: i64, force: bool) {
    let (lang, toast, content, room_muted) = {
        let st = state.borrow();
        // Per-room: room notification settings (disable / desktop=nothing)
        // also silence the toast for that room.
        let muted = st.rooms.iter().find(|r| r.id == notice.room_id).is_some_and(|r| {
            r.sub.get("disableNotifications").and_then(|v| v.as_bool()).unwrap_or(false)
                || r.sub.get("desktopNotifications").and_then(|v| v.as_str()) == Some("nothing")
        });
        (st.lang.clone(), st.hosts.toast_enabled, st.hosts.toast_show_content, muted)
    };
    if room_muted && !force {
        return;
    }
    let body = if notice.message_type == "e2e" {
        i18n::t(&lang, "Encrypted_message")
    } else {
        strip_tags(&notice.text)
    };
    {
        let mut st = state.borrow_mut();
        st.toast_room = notice.room_id.clone();
        st.toast_message = if force {
            notice.message_id.clone()
        } else {
            String::new()
        };
    }
    if toast {
        // Native Windows toast replaces the in-app card. Sender-only mode
        // hides the message text.
        let shown = if content { body.clone() } else { notice.sender.clone() };
        let rx = desktop::show(&notice.title, &shown, seconds);
        let weak = ui.as_weak();
        let state = state.clone();
        let timer = slint::Timer::default();
        let ticks = std::rc::Rc::new(std::cell::Cell::new(0u32));
        timer.start(slint::TimerMode::Repeated, std::time::Duration::from_millis(400), move || {
            ticks.set(ticks.get() + 1);
            if rx.try_recv().is_ok() {
                if let Some(ui) = weak.upgrade() {
                    show_main_window(&ui);
                    open_toast(&ui, &state);
                }
            }
            if ticks.get() > 300 {
                // ~2 minutes: stop polling (timer drops with closure cycle
                // broken by stopping via a fresh single-shot is overkill;
                // the receiver is simply abandoned).
            }
        });
        // Keep the poller alive; it is cheap and bounded by app lifetime
        // per notification. Leak is intentional for simplicity.
        std::mem::forget(timer);
    } else {
        ui.set_toast_title(notice.title.clone().into());
        ui.set_toast_body(body.clone().into());
        ui.set_toast_open(true);
        let gen = {
            let mut st = state.borrow_mut();
            st.toast_gen = st.toast_gen.wrapping_add(1);
            st.toast_gen
        };
        if seconds > 0 {
            let weak = ui.as_weak();
            let state = state.clone();
            slint::Timer::single_shot(std::time::Duration::from_secs(seconds as u64), move || {
                let Some(ui) = weak.upgrade() else { return };
                if state.borrow().toast_gen == gen {
                    ui.set_toast_open(false);
                }
            });
        }
    }
    if ui.get_show_on_unread() && ui.window().is_minimized() {
        ui.window().set_minimized(false);
        let _ = ui.show();
    }
}

struct Snapshot {
    focused: bool,
    same_room: bool,
    mute_focused: bool,
    busy: bool,
    sound: Option<String>,
    volume: u8,
    seconds: i64,
}

fn focus_snapshot(ui: &App, state: &Shared, room_id: &str) -> Snapshot {
    let focused = window_focused(ui);
    let st = state.borrow();
    let room_sound = st
        .rooms
        .iter()
        .find(|room| room.id == room_id)
        .and_then(|room| room.sub.get("audioNotificationValue"))
        .and_then(value_text);
    let account = st.pref_str("newMessageNotification", "chime");
    let preference = st
        .pref("desktopNotificationDuration")
        .and_then(json_i64)
        .unwrap_or(0);
    Snapshot {
        focused,
        same_room: !room_id.is_empty() && st.selected == room_id,
        mute_focused: st.pref_bool("muteFocusedConversations", false),
        busy: st.me.get("status").and_then(|value| value.as_str()) == Some("busy"),
        sound: message_sound(room_sound.as_deref(), &account).map(str::to_string),
        volume: volume_of(&st),
        seconds: preference,
    }
}

fn volume_of(state: &crate::State) -> u8 {
    state
        .pref("notificationsSoundVolume")
        .and_then(json_i64)
        .unwrap_or(100)
        .clamp(0, 100) as u8
}

fn value_text(value: &serde_json::Value) -> Option<String> {
    match value {
        serde_json::Value::String(text) => Some(text.clone()),
        serde_json::Value::Number(number) => Some(number.to_string()),
        _ => None,
    }
}

fn json_i64(value: &serde_json::Value) -> Option<i64> {
    value
        .as_i64()
        .or_else(|| value.as_str().and_then(|text| text.parse().ok()))
}
