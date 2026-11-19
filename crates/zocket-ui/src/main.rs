#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod compose;
mod copy;
mod i18n;
mod icons;
mod memory;
mod scroll;

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver};

use compose::{composer_key, enter_action, EnterAction};
use slint::{ComponentHandle, ModelRc, VecModel};
use zocket_protocol::{
    connect, display_date, display_time, header_actions, sidebar, ChatMessage, Error, LiveEvent,
    Rc0743Session, Room, Session,
};

slint::include_modules!();

struct State {
    session: Option<Rc0743Session>,
    rooms: Vec<Room>,
    lines: Vec<ChatMessage>,
    selected: String,
    filter: String,
    show_unread: bool,
    show_favorites: bool,
    flex: String,
    flex_query: String,
    pending_open: String,
    pending_flex: String,
    login_rx: Option<Receiver<Result<Rc0743Session, Error>>>,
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
    let server = value("--server").unwrap_or_else(|| "http://127.0.0.1:3000".into());
    let user = value("--user").unwrap_or_default();
    let pass = value("--pass").unwrap_or_default();
    let open_name = value("--open").unwrap_or_default();
    let flex = value("--flex").unwrap_or_default();
    if let Some(dir) = value("--render-icons") {
        return render_icons(&dir);
    }
    let check = flag("--check");
    let bench = flag("--bench");

    let ui = App::new()?;
    let ja = i18n::use_japanese();
    apply_locale(&ui, ja);
    ui.set_server_menu_title(format!("Rocket.Chat - {server}").into());
    ui.set_server_url(server.clone().into());
    if let Some(size) = value("--size") {
        if let Some((w, h)) = size.split_once('x') {
            if let (Ok(w), Ok(h)) = (w.parse::<f32>(), h.parse::<f32>()) {
                ui.window().set_size(slint::LogicalSize::new(w, h));
            }
        }
    }

    let state = Rc::new(RefCell::new(State {
        session: None,
        rooms: Vec::new(),
        lines: Vec::new(),
        selected: String::new(),
        filter: String::new(),
        show_unread: false,
        show_favorites: true,
        flex: String::new(),
        flex_query: String::new(),
        pending_open: open_name,
        pending_flex: flex,
        login_rx: None,
    }));

    wire(&ui, &state);
    if !user.is_empty() {
        ui.set_username_field(user.clone().into());
        ui.set_password_field(pass.clone().into());
        start_login(&ui, &state, server, user, pass);
    }
    if check {
        arm_check(&ui, &state);
    }
    if bench {
        arm_bench(&ui, started);
    }

    let weak = ui.as_weak();
    let state_timer = state.clone();
    let timer = slint::Timer::default();
    timer.start(
        slint::TimerMode::Repeated,
        std::time::Duration::from_millis(200),
        move || {
            let Some(ui) = weak.upgrade() else { return };
            take_login(&ui, &state_timer);
            poll(&ui, &state_timer);
        },
    );
    // The timer must outlive the callback.
    std::mem::forget(timer);

    ui.run()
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

fn wire(ui: &App, state: &Rc<RefCell<State>>) {
    let weak = ui.as_weak();
    ui.on_composer_key(|enter, shift, composing| {
        if composer_key(enter, shift, composing) == compose::ComposerKey::Send {
            1
        } else {
            0
        }
    });
    ui.on_enter_action(|shift, composing| match enter_action(shift, composing) {
        EnterAction::ConfirmComposition => 1,
        EnterAction::Send => 2,
        EnterAction::InsertNewline => 0,
    });

    let state_login = state.clone();
    ui.on_submit_login(move || {
        let Some(ui) = weak.upgrade() else { return };
        ui.set_login_error("".into());
        start_login(
            &ui,
            &state_login,
            ui.get_server_url().to_string(),
            ui.get_username_field().to_string(),
            ui.get_password_field().to_string(),
        );
    });

    let weak = ui.as_weak();
    let state_room = state.clone();
    ui.on_open_room(move |id| {
        let Some(ui) = weak.upgrade() else { return };
        open_room(&ui, &state_room, id.to_string());
    });

    let weak = ui.as_weak();
    let state_send = state.clone();
    ui.on_submit_message(move |text| {
        let Some(ui) = weak.upgrade() else { return };
        send_message(&ui, &state_send, text.to_string());
    });

    let weak = ui.as_weak();
    let state_flex = state.clone();
    ui.on_open_flex(move |id| {
        let Some(ui) = weak.upgrade() else { return };
        open_flex(&ui, &state_flex, id.to_string());
    });

    let weak = ui.as_weak();
    let state_close = state.clone();
    ui.on_close_flex(move || {
        let Some(ui) = weak.upgrade() else { return };
        state_close.borrow_mut().flex.clear();
        ui.set_flex_open(false);
    });

    let weak = ui.as_weak();
    let state_tool = state.clone();
    ui.on_sidebar_tool(move |id| {
        let Some(ui) = weak.upgrade() else { return };
        match id.as_str() {
            "search" => ui.set_search_open(true),
            "view" => {
                ui.set_view_medium(!ui.get_view_medium());
            }
            "sort" => {
                // Activity order is a local reorder of the same subscriptions.
                let mut state = state_tool.borrow_mut();
                state.rooms.reverse();
                drop(state);
                publish(&ui, &state_tool);
            }
            "directory" => shell(
                &ui,
                &state_tool,
                "directory",
                "Directory",
                "Directory is not wired in this gate.",
            ),
            "create" => shell(
                &ui,
                &state_tool,
                "create",
                "Create channel",
                "Create channel is not wired in this gate.",
            ),
            _ => {}
        }
    });

    let weak = ui.as_weak();
    let state_filter = state.clone();
    ui.on_filter_changed(move |text| {
        let Some(ui) = weak.upgrade() else { return };
        state_filter.borrow_mut().filter = text.to_string();
        publish(&ui, &state_filter);
    });

    let weak = ui.as_weak();
    let state_out = state.clone();
    ui.on_logout(move || {
        let Some(ui) = weak.upgrade() else { return };
        if let Some(session) = state_out.borrow_mut().session.take() {
            let _ = session.logout();
        }
        state_out.borrow_mut().rooms.clear();
        state_out.borrow_mut().lines.clear();
        state_out.borrow_mut().selected.clear();
        ui.set_logged_in(false);
        ui.set_flex_open(false);
    });

    let weak = ui.as_weak();
    ui.on_add_server(move || {
        let Some(ui) = weak.upgrade() else { return };
        ui.set_logged_in(false);
    });

    let weak = ui.as_weak();
    ui.on_link_button(move |id| {
        let Some(ui) = weak.upgrade() else { return };
        let text = match id.as_str() {
            "register" => "Register is not wired in this gate.",
            "forgot" => "Forgot password is not wired in this gate.",
            "upload" => "File upload is not wired in this gate.",
            _ => "Not wired in this gate.",
        };
        ui.set_login_error(text.into());
    });

    let weak = ui.as_weak();
    let state_fav = state.clone();
    ui.on_toggle_favorite(move || {
        let Some(ui) = weak.upgrade() else { return };
        let mut state = state_fav.borrow_mut();
        let Some(room) = state
            .rooms
            .iter()
            .find(|room| room.id == state.selected)
            .cloned()
        else {
            return;
        };
        let next = !room.favorite;
        if let Some(session) = state.session.as_ref() {
            session.toggle_favorite(&room.id, next);
        }
        let selected = state.selected.clone();
        if let Some(room) = state.rooms.iter_mut().find(|room| room.id == selected) {
            room.favorite = next;
        }
        drop(state);
        publish(&ui, &state_fav);
    });

    let weak = ui.as_weak();
    let state_find = state.clone();
    ui.on_run_flex_search(move |query| {
        let Some(ui) = weak.upgrade() else { return };
        state_find.borrow_mut().flex_query = query.to_string();
        publish_flex(&ui, &state_find);
    });

    let weak = ui.as_weak();
    let state_reload = state.clone();
    ui.on_menu_reload(move || {
        let Some(ui) = weak.upgrade() else { return };
        let id = state_reload.borrow().selected.clone();
        if state_reload.borrow().session.is_some() {
            if let Some(rooms) = state_reload
                .borrow()
                .session
                .as_ref()
                .and_then(|session| session.rooms().ok())
            {
                state_reload.borrow_mut().rooms = rooms;
            }
            if !id.is_empty() {
                open_room(&ui, &state_reload, id);
            } else {
                publish(&ui, &state_reload);
            }
        }
    });
    let weak = ui.as_weak();
    ui.on_menu_note(move |id| {
        let Some(ui) = weak.upgrade() else { return };
        ui.set_notice(i18n::notice(&id, ui.get_ja()).into());
    });
    ui.on_menu_copy(|text, start, end| {
        let copied = copy_range(&text, start, end);
        if !copied.is_empty() {
            let _ = arboard::Clipboard::new().and_then(|mut clip| clip.set_text(copied));
        }
    });
    ui.on_menu_paste(|| {
        arboard::Clipboard::new()
            .and_then(|mut clip| clip.get_text())
            .unwrap_or_default()
            .into()
    });

    ui.on_copy_message(|sender, time, body| {
        let text = copy::copy_message(&sender, &time, &body);
        let _ = arboard::Clipboard::new().and_then(|mut clip| clip.set_text(text));
    });
    let state_copy = state.clone();
    ui.on_copy_all(move || {
        let state = state_copy.borrow();
        let lines: Vec<(String, String, String)> = state
            .lines
            .iter()
            .map(|line| {
                (
                    display_sender(line),
                    display_time(&line.ts),
                    line.text.clone(),
                )
            })
            .collect();
        let text = copy::copy_transcript(&lines);
        let _ = arboard::Clipboard::new().and_then(|mut clip| clip.set_text(text));
    });
}

fn start_login(ui: &App, state: &Rc<RefCell<State>>, server: String, user: String, pass: String) {
    ui.set_login_error("".into());
    let (tx, rx) = mpsc::channel();
    state.borrow_mut().login_rx = Some(rx);
    std::thread::spawn(move || {
        let _ = tx.send(connect(&server, &user, &pass));
    });
}

fn take_login(ui: &App, state: &Rc<RefCell<State>>) {
    let ready = state
        .borrow_mut()
        .login_rx
        .as_ref()
        .and_then(|rx| rx.try_recv().ok());
    let Some(result) = ready else { return };
    state.borrow_mut().login_rx = None;
    match result {
        Ok(session) => match session.rooms() {
            Ok(rooms) => {
                {
                    let mut state = state.borrow_mut();
                    state.session = Some(session);
                    state.rooms = rooms;
                }
                ui.set_logged_in(true);
                ui.set_user_handle(ui.get_username_field());
                ui.set_user_name(initials(&ui.get_username_field()).into());
                let pending = state.borrow().pending_open.clone();
                let target = if pending.is_empty() {
                    state
                        .borrow()
                        .rooms
                        .iter()
                        .find(|room| room.name == "general")
                        .map(|room| room.id.clone())
                } else {
                    state
                        .borrow()
                        .rooms
                        .iter()
                        .find(|room| {
                            room.id == pending
                                || room.name.eq_ignore_ascii_case(&pending)
                                || room.name.to_lowercase().contains(&pending.to_lowercase())
                        })
                        .map(|room| room.id.clone())
                };
                if let Some(id) = target {
                    open_room(ui, state, id);
                } else {
                    publish(ui, state);
                }
                ui.invoke_focus_composer();
                let flex = state.borrow().pending_flex.clone();
                if !flex.is_empty() {
                    open_flex(ui, state, flex);
                }
            }
            Err(err) => ui.set_login_error(err.to_string().into()),
        },
        Err(err) => ui.set_login_error(err.to_string().into()),
    }
}

fn open_room(ui: &App, state: &Rc<RefCell<State>>, id: String) {
    let room = {
        let mut state = state.borrow_mut();
        state.selected = id.clone();
        let Some(room) = state.rooms.iter().find(|room| room.id == id).cloned() else {
            return;
        };
        if let Some(session) = state.session.as_ref() {
            session.watch(&room.id);
            session.mark_read(&room.id);
        }
        if let Some(found) = state.rooms.iter_mut().find(|room| room.id == id) {
            found.unread = 0;
            found.alert = false;
        }
        room
    };
    let history = state
        .borrow()
        .session
        .as_ref()
        .and_then(|session| session.history(&room).ok());
    if let Some(lines) = history {
        state.borrow_mut().lines = lines;
    }
    publish(ui, state);
    if !state.borrow().flex.is_empty() {
        let flex = state.borrow().flex.clone();
        open_flex(ui, state, flex);
    }
    schedule_scroll(ui);
}

fn send_message(ui: &App, state: &Rc<RefCell<State>>, text: String) {
    let text = text.trim().to_string();
    if text.is_empty() {
        return;
    }
    let follow = ui.invoke_is_at_bottom();
    let room_id = state.borrow().selected.clone();
    let sent = state
        .borrow()
        .session
        .as_ref()
        .and_then(|session| session.send(&room_id, &text).ok());
    if let Some(message) = sent {
        let mut state = state.borrow_mut();
        if !state.lines.iter().any(|line| line.id == message.id) {
            state.lines.push(message);
        }
    }
    publish(ui, state);
    if follow {
        schedule_scroll(ui);
    }
}

fn open_flex(ui: &App, state: &Rc<RefCell<State>>, id: String) {
    state.borrow_mut().flex = id;
    publish_flex(ui, state);
    ui.set_flex_open(true);
}

fn shell(ui: &App, state: &Rc<RefCell<State>>, id: &str, title: &str, note: &str) {
    state.borrow_mut().flex = id.into();
    ui.set_flex_title(title.into());
    ui.set_flex_note(note.into());
    ui.set_flex_search(false);
    ui.set_flex_rows(ModelRc::default());
    ui.set_flex_open(true);
}

fn publish(ui: &App, state: &Rc<RefCell<State>>) {
    let state_ref = state.borrow();
    let rows = sidebar(
        &state_ref.rooms,
        &state_ref.filter,
        state_ref.show_unread,
        state_ref.show_favorites,
    );
    let side: Vec<SideItem> = rows
        .into_iter()
        .map(|row| {
            let letters = initials(&row.label);
            let label = if row.section {
                i18n::section(&row.label, ui.get_ja()).to_string()
            } else {
                row.label.clone()
            };
            SideItem {
                section: row.section,
                id: row.id.clone().into(),
                label: label.into(),
                kind: row.kind.into(),
                unread: row.unread,
                alert: row.alert,
                selected: !row.section && row.id == state_ref.selected,
                initials: letters.into(),
            }
        })
        .collect();
    ui.set_side_items(ModelRc::new(VecModel::from(side)));

    let mut previous_user = String::new();
    let mut previous_day = String::new();
    let mut previous_stamp = String::new();
    let lines: Vec<Line> = state_ref
        .lines
        .iter()
        .map(|line| {
            let day = pretty_date(&line.ts);
            let date_label = if day != previous_day && !day.is_empty() {
                if previous_day.is_empty() {
                    format!("Start of conversation\n{day}")
                } else {
                    day.clone()
                }
            } else {
                String::new()
            };
            previous_day = day;
            let close_enough = (minute_stamp(&line.ts) - minute_stamp(&previous_stamp)).abs() <= 5;
            let show_header = line.system()
                || previous_user != line.username
                || !date_label.is_empty()
                || !close_enough;
            if !line.system() {
                previous_user = line.username.clone();
                previous_stamp = line.ts.clone();
            }
            let sender = display_sender(line);
            Line {
                sender: sender.clone().into(),
                body: message_body(line).into(),
                time: clock_12(&line.ts).into(),
                initials: initials(&sender).into(),
                show_header,
                system: line.system(),
                date_label: date_label.into(),
                unread_bar: false,
            }
        })
        .collect();
    ui.set_lines(ModelRc::new(VecModel::from(lines)));

    if let Some(room) = state_ref
        .rooms
        .iter()
        .find(|room| room.id == state_ref.selected)
    {
        ui.set_room_name(room.name.clone().into());
        ui.set_room_topic(room.topic.clone().into());
        ui.set_room_kind(room.kind.clone().into());
        ui.set_room_favorite(room.favorite);
        let actions = header_actions(&room.kind);
        let bar: Vec<Action> = actions
            .iter()
            .filter(|action| !action.in_more)
            .map(action_row)
            .collect();
        let more: Vec<Action> = actions
            .iter()
            .filter(|action| action.in_more)
            .map(action_row)
            .collect();
        ui.set_bar_actions(ModelRc::new(VecModel::from(bar)));
        ui.set_more_actions(ModelRc::new(VecModel::from(more)));
    }
    ui.set_user_handle(
        state_ref
            .session
            .as_ref()
            .map(|session| session.auth().username.clone())
            .unwrap_or_default()
            .into(),
    );
    let name = state_ref
        .session
        .as_ref()
        .map(|session| session.auth().name.clone())
        .unwrap_or_default();
    if !name.is_empty() {
        ui.set_user_name(initials(&name).into());
    }
}

fn publish_flex(ui: &App, state: &Rc<RefCell<State>>) {
    let flex = state.borrow().flex.clone();
    let room = {
        let state = state.borrow();
        state
            .rooms
            .iter()
            .find(|room| room.id == state.selected)
            .cloned()
    };
    let Some(room) = room else {
        ui.set_flex_open(false);
        return;
    };
    let (title, note, search, rows) = match flex.as_str() {
        "info" => {
            let counted = state.borrow().session.as_ref().and_then(|session| session.members(&room).ok()).map(|members| members.len());
            let count = if room.users_count > 0 { room.users_count as usize } else { counted.unwrap_or(0) };
            (
            "Room Info".to_string(),
            String::new(),
            false,
            vec![
                ("Name".into(), room.name.clone()),
                ("Type".into(), kind_label(&room.kind).into()),
                ("Topic".into(), if room.topic.is_empty() { "—".into() } else { room.topic.clone() }),
                ("Members".into(), count.to_string()),
            ],
        )
        }
        "members" | "user" => {
            let members = state.borrow().session.as_ref().and_then(|session| session.members(&room).ok()).unwrap_or_default();
            (
                if room.kind == "d" { "User Info" } else { "Members" }.into(),
                String::new(),
                false,
                members
                    .into_iter()
                    .map(|member| (member.name.clone(), format!("{} · {}", member.username, member.status)))
                    .collect(),
            )
        }
        "files" => {
            let files = state.borrow().session.as_ref().and_then(|session| session.files(&room).ok()).unwrap_or_default();
            ("Files".into(), String::new(), false, files.into_iter().map(|name| (name, String::new())).collect())
        }
        "mentions" => {
            let mentions = state.borrow().session.as_ref().and_then(|session| session.mentions(&room).ok()).unwrap_or_default();
            (
                "Mentions".into(),
                String::new(),
                false,
                mentions.into_iter().map(|message| (display_sender(&message), message.text)).collect(),
            )
        }
        "search" => {
            let query = state.borrow().flex_query.to_lowercase();
            let rows = state
                .borrow()
                .lines
                .iter()
                .filter(|line| query.is_empty() || line.text.to_lowercase().contains(&query))
                .map(|line| (display_sender(line), line.text.clone()))
                .collect();
            ("Search Messages".into(), "This filters the loaded history. Server search is not wired.".into(), true, rows)
        }
        "starred" => (
            "Starred".into(),
            "0.74.3 lists starred messages through the starredMessages publication, not REST. Not loaded.".into(),
            false,
            Vec::new(),
        ),
        "pinned" => (
            "Pinned".into(),
            "0.74.3 lists pinned messages through the pinnedMessages publication, not REST. Not loaded.".into(),
            false,
            Vec::new(),
        ),
        "add" => ("Add users".into(), "Add users is not wired in this gate.".into(), false, Vec::new()),
        "shortcuts" => ("Keyboard Shortcuts".into(), "Keyboard shortcuts are not wired in this gate.".into(), false, Vec::new()),
        "notifications" => ("Notifications".into(), "Notification preferences are not wired in this gate.".into(), false, Vec::new()),
        "directory" => ("Directory".into(), "Directory is not wired in this gate.".into(), false, Vec::new()),
        "create" => ("Create channel".into(), "Create channel is not wired in this gate.".into(), false, Vec::new()),
        _ => ("Info".into(), String::new(), false, Vec::new()),
    };
    ui.set_flex_title(title.into());
    ui.set_flex_note(note.into());
    ui.set_flex_search(search);
    let rows: Vec<FlexRow> = rows
        .into_iter()
        .map(|(title, detail)| FlexRow {
            title: title.into(),
            detail: detail.into(),
        })
        .collect();
    ui.set_flex_rows(ModelRc::new(VecModel::from(rows)));
}

fn poll(ui: &App, state: &Rc<RefCell<State>>) {
    let events = state
        .borrow()
        .session
        .as_ref()
        .map(|session| session.poll())
        .unwrap_or_default();
    if events.is_empty() {
        return;
    }
    let mut refresh = false;
    let mut appended = false;
    for event in events {
        match event {
            LiveEvent::RoomsChanged => refresh = true,
            LiveEvent::Disconnected(_) => {}
            LiveEvent::Message(message) => {
                let selected = state.borrow().selected.clone();
                if message.room_id == selected {
                    let mut state = state.borrow_mut();
                    if !state.lines.iter().any(|line| line.id == message.id) {
                        state.lines.push(message);
                        appended = true;
                    }
                } else {
                    refresh = true;
                }
            }
        }
    }
    if refresh {
        let rooms = state
            .borrow()
            .session
            .as_ref()
            .and_then(|session| session.rooms().ok());
        if let Some(rooms) = rooms {
            state.borrow_mut().rooms = rooms;
        }
    }
    if refresh || appended {
        let follow = ui.invoke_is_at_bottom();
        publish(ui, state);
        if appended && follow {
            schedule_scroll(ui);
        }
    }
}

fn schedule_scroll(ui: &App) {
    let weak = ui.as_weak();
    let timer = slint::Timer::default();
    timer.start(
        slint::TimerMode::SingleShot,
        std::time::Duration::from_millis(40),
        move || {
            if let Some(ui) = weak.upgrade() {
                ui.invoke_scroll_to_end();
            }
        },
    );
    // SingleShot still needs the timer to stay alive until it fires.
    Box::leak(Box::new(timer));
}

fn arm_check(ui: &App, state: &Rc<RefCell<State>>) {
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
            if current == 12 && !ui.get_logged_in() {
                eprintln!("CHECK fail: still on the login screen");
                let _ = slint::quit_event_loop();
                std::process::exit(1);
            }
            if current == 16 && ui.get_logged_in() {
                if ui.get_room_name() != "general" {
                    eprintln!("CHECK fail: header is {}", ui.get_room_name());
                    let _ = slint::quit_event_loop();
                    std::process::exit(1);
                }
                send_message(&ui, &state, marker.clone());
            }
            if current == 20 {
                if !ui.get_last_body().contains("zocket-check-") {
                    eprintln!("CHECK fail: last body {}", ui.get_last_body());
                    let _ = slint::quit_event_loop();
                    std::process::exit(1);
                }
                let at_bottom = scroll::is_at_bottom(
                    ui.get_message_content_y(),
                    ui.get_message_visible_height(),
                    ui.get_message_content_height(),
                    24.0,
                );
                if !at_bottom {
                    eprintln!("CHECK fail: not at bottom after send");
                    let _ = slint::quit_event_loop();
                    std::process::exit(1);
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
            if current == 24 {
                if ui.get_room_name() != "design" {
                    eprintln!(
                        "CHECK fail: did not switch to design ({})",
                        ui.get_room_name()
                    );
                    let _ = slint::quit_event_loop();
                    std::process::exit(1);
                }
                if ui.get_last_body().contains("zocket-check-") {
                    eprintln!("CHECK fail: design shows the general probe");
                    let _ = slint::quit_event_loop();
                    std::process::exit(1);
                }
                let copied = copy::copy_message("admin", "03:21", "one\ntwo");
                if copied != "admin 03:21\none\ntwo" {
                    eprintln!("CHECK fail: copy");
                    let _ = slint::quit_event_loop();
                    std::process::exit(1);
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
    let step = Rc::new(std::cell::Cell::new(0u32));
    let timer = slint::Timer::default();
    timer.start(slint::TimerMode::Repeated, std::time::Duration::from_millis(200), move || {
        let Some(ui) = weak.upgrade() else { return };
        let current = step.get();
        step.set(current + 1);
        if current == 8 && ui.get_logged_in() {
            let sample = memory::sample();
            eprintln!(
                "BENCH phase=idle first_frame_ms={} rss_kb={} private_kb={} content_height_px={:.0} content_y_px={:.0}",
                started.elapsed().as_millis(),
                sample.rss_kb,
                sample.private_kb,
                ui.get_message_content_height(),
                ui.get_message_content_y()
            );
            ui.invoke_scroll_to_end();
        }
        if current == 12 {
            let sample = memory::sample();
            eprintln!(
                "BENCH phase=scrolled first_frame_ms={} rss_kb={} private_kb={} content_height_px={:.0} content_y_px={:.0} at_bottom={}",
                started.elapsed().as_millis(),
                sample.rss_kb,
                sample.private_kb,
                ui.get_message_content_height(),
                ui.get_message_content_y(),
                ui.invoke_is_at_bottom()
            );
            let _ = slint::quit_event_loop();
        }
    });
    std::mem::forget(timer);
}

fn action_row(action: &zocket_protocol::HeaderAction) -> Action {
    Action {
        id: action.id.into(),
        title: action.title.into(),
        icon: action.icon.into(),
    }
}

fn apply_locale(ui: &App, ja: bool) {
    ui.set_ja(ja);
    let text = i18n::chrome(ja);
    ui.set_placeholder_label(text.placeholder.into());
    ui.set_login_label(text.login.into());
    ui.set_register_label(text.register.into());
    ui.set_forgot_label(text.forgot.into());
    ui.set_user_field_label(text.user_field.into());
    ui.set_password_field_label(text.password_field.into());
    ui.set_server_field_label(text.server_field.into());
}

fn copy_range(text: &str, start: i32, end: i32) -> String {
    let mut start = start.max(0) as usize;
    let mut end = end.max(0) as usize;
    if start > end {
        std::mem::swap(&mut start, &mut end);
    }
    start = start.min(text.len());
    end = end.min(text.len());
    while start > 0 && !text.is_char_boundary(start) {
        start -= 1;
    }
    while end < text.len() && !text.is_char_boundary(end) {
        end += 1;
    }
    if start == end {
        text.to_string()
    } else {
        text[start..end].to_string()
    }
}

fn message_body(message: &ChatMessage) -> String {
    let who = if message.text.is_empty() {
        message.username.clone()
    } else {
        message.text.clone()
    };
    match message.kind.as_str() {
        "uj" => format!("{who} joined the channel."),
        "ul" => format!("{who} left the channel."),
        "au" => format!("{who} was added."),
        "ru" => format!("{who} was removed."),
        "rm" => format!("{who} was removed."),
        _ => message.text.clone(),
    }
}

fn display_sender(message: &ChatMessage) -> String {
    if !message.username.is_empty() {
        message.username.clone()
    } else if !message.name.is_empty() {
        message.name.clone()
    } else {
        "system".into()
    }
}

fn pretty_date(ts: &str) -> String {
    if ts.len() < 10 {
        return ts.to_string();
    }
    let months = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    let month: usize = ts[5..7].parse().unwrap_or(0);
    let day: i32 = ts[8..10].parse().unwrap_or(0);
    let name = months.get(month.saturating_sub(1)).copied().unwrap_or("");
    if name.is_empty() {
        display_date(ts)
    } else {
        format!("{name} {day}, {}", &ts[..4])
    }
}

fn minute_stamp(ts: &str) -> i64 {
    if ts.len() < 16 {
        return 0;
    }
    let day: i64 = ts[8..10].parse().unwrap_or(0);
    let hour: i64 = ts[11..13].parse().unwrap_or(0);
    let minute: i64 = ts[14..16].parse().unwrap_or(0);
    day * 24 * 60 + hour * 60 + minute
}

fn clock_12(ts: &str) -> String {
    if ts.len() < 16 {
        return display_time(ts);
    }
    let hour: i32 = ts[11..13].parse().unwrap_or(0);
    let minute = &ts[14..16];
    let (hour, suffix) = match hour {
        0 => (12, "AM"),
        1..=11 => (hour, "AM"),
        12 => (12, "PM"),
        _ => (hour - 12, "PM"),
    };
    format!("{hour}:{minute} {suffix}")
}

fn initials(name: &str) -> String {
    name.chars()
        .next()
        .unwrap_or('?')
        .to_uppercase()
        .to_string()
}

fn kind_label(kind: &str) -> &'static str {
    match kind {
        "p" => "Private group",
        "d" => "Direct message",
        _ => "Channel",
    }
}
