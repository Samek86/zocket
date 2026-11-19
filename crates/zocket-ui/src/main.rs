#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod compose;
mod data;
mod memory;
mod scroll;

use std::cell::RefCell;
use std::rc::Rc;

use compose::enter_action;
use data::{
    history, mark_read, room_by_id, rooms, side_rows, unread_of, LineDraft, DEVELOP_ID, LONG_ID,
};
use slint::{ComponentHandle, ModelRc, VecModel};

slint::include_modules!();

struct Session {
    rooms: Vec<data::RoomDraft>,
    selected: u32,
    filter: String,
    lines: Vec<LineDraft>,
}

fn main() -> Result<(), slint::PlatformError> {
    let started = std::time::Instant::now();
    let args: Vec<String> = std::env::args().collect();
    let bench = args.iter().any(|arg| arg == "--bench");
    let check = args.iter().any(|arg| arg == "--check");
    let dark = args.iter().any(|arg| arg == "--dark");
    let size = args
        .windows(2)
        .find(|pair| pair[0] == "--size")
        .map(|pair| pair[1].as_str());

    let ui = App::new()?;
    if dark {
        ui.global::<Theme>().set_dark(true);
    }
    if let Some(size) = size.and_then(parse_size) {
        ui.window()
            .set_size(slint::LogicalSize::new(size.0, size.1));
    }

    let session = Rc::new(RefCell::new(Session {
        rooms: rooms(),
        selected: if bench { LONG_ID } else { DEVELOP_ID },
        filter: String::new(),
        lines: Vec::new(),
    }));
    publish(&ui, &session);

    let scroll_timer = Rc::new(slint::Timer::default());
    wire_actions(&ui, &session, &scroll_timer);

    if bench {
        arm_bench(&ui, started);
    }
    let check_failed = Rc::new(std::cell::Cell::new(false));
    if check {
        arm_check(&ui, &session, &check_failed);
    }

    ui.run()?;
    if check_failed.get() {
        std::process::exit(1);
    }
    Ok(())
}

fn parse_size(raw: &str) -> Option<(f32, f32)> {
    let (w, h) = raw.split_once('x')?;
    Some((w.parse().ok()?, h.parse().ok()?))
}

fn publish(ui: &App, session: &Rc<RefCell<Session>>) {
    let session = session.borrow();
    let room = room_by_id(&session.rooms, session.selected);
    ui.set_selected_id(session.selected as i32);
    ui.set_header_name(room.map(|room| room.name).unwrap_or("").into());
    ui.set_header_topic(room.map(|room| room.topic).unwrap_or("").into());
    ui.set_header_kind(room.map(|room| room.kind).unwrap_or("channel").into());
    ui.set_side_items(ModelRc::from(Rc::new(VecModel::from(map_side(
        &side_rows(&session.rooms, session.selected, &session.filter),
    )))));
    ui.set_lines(ModelRc::from(Rc::new(VecModel::from(map_lines(
        &session.lines,
    )))));
}

fn wire_actions(ui: &App, session: &Rc<RefCell<Session>>, scroll_timer: &Rc<slint::Timer>) {
    ui.on_enter_action(|shift, composing| match enter_action(shift, composing) {
        compose::EnterAction::ConfirmComposition => 0,
        compose::EnterAction::InsertNewline => 1,
        compose::EnterAction::Send => 2,
    });

    let session_open = session.clone();
    let ui_open = ui.as_weak();
    let timer_open = scroll_timer.clone();
    ui.on_open_room(move |id| {
        if id < 0 {
            return;
        }
        {
            let mut session = session_open.borrow_mut();
            session.selected = id as u32;
            let selected = session.selected;
            mark_read(&mut session.rooms, selected);
            session.lines = history(selected);
        }
        if let Some(ui) = ui_open.upgrade() {
            publish(&ui, &session_open);
            schedule_scroll(&timer_open, &ui_open);
        }
    });

    let session_filter = session.clone();
    let ui_filter = ui.as_weak();
    ui.on_filter_changed(move |text| {
        session_filter.borrow_mut().filter = text.to_string();
        if let Some(ui) = ui_filter.upgrade() {
            publish(&ui, &session_filter);
        }
    });

    let session_send = session.clone();
    let ui_send = ui.as_weak();
    let timer_send = scroll_timer.clone();
    ui.on_submit(move |text| {
        let body = text.trim();
        if body.is_empty() {
            return;
        }
        let follow = ui_send.upgrade().is_some_and(|ui| ui.invoke_is_at_bottom());
        {
            let mut session = session_send.borrow_mut();
            let previous = session.lines.last().map(|line| line.sender);
            let show_header = data::header_for_next(previous, "自分");
            session.lines.push(LineDraft {
                sender: "自分",
                initials: "自",
                body: body.to_string(),
                time: "now".into(),
                show_header,
                color: 5,
            });
        }
        if let Some(ui) = ui_send.upgrade() {
            publish(&ui, &session_send);
            if follow {
                schedule_scroll(&timer_send, &ui_send);
            }
        }
    });

    let session_copy = session.clone();
    ui.on_copy_message(move |sender, time, body| {
        set_clipboard(&data::copy_message(&sender, &time, &body));
    });
    ui.on_copy_all(move || {
        let text = data::copy_transcript(&session_copy.borrow().lines);
        set_clipboard(&text);
    });

    // Load the initial room once the callbacks exist.
    let initial = session.borrow().selected as i32;
    ui.invoke_open_room(initial);
}

fn schedule_scroll(timer: &Rc<slint::Timer>, ui: &slint::Weak<App>) {
    let ui = ui.clone();
    timer.start(
        slint::TimerMode::SingleShot,
        std::time::Duration::from_millis(40),
        move || {
            if let Some(ui) = ui.upgrade() {
                ui.invoke_scroll_to_end();
            }
        },
    );
}

fn set_clipboard(text: &str) {
    if let Ok(mut clipboard) = arboard::Clipboard::new() {
        let _ = clipboard.set_text(text.to_string());
    }
}

fn map_side(rows: &[data::SideRow]) -> Vec<SideItem> {
    rows.iter()
        .map(|row| SideItem {
            room_id: row.room_id,
            label: row.label.as_str().into(),
            kind: row.kind.into(),
            unread: row.unread,
            mentions: row.mentions,
            initials: row.initials.as_str().into(),
            color: row.color,
            selected: row.selected,
        })
        .collect()
}

fn map_lines(lines: &[LineDraft]) -> Vec<ChatLine> {
    lines
        .iter()
        .map(|line| ChatLine {
            sender: line.sender.into(),
            initials: line.initials.into(),
            body: line.body.as_str().into(),
            time: line.time.as_str().into(),
            show_header: line.show_header,
            color: line.color,
        })
        .collect()
}

fn report_bench(phase: &str, ui: &App, first_frame_ms: u128, note: &str) {
    let sample = memory::sample();
    eprintln!(
        "BENCH phase={phase} first_frame_ms={first_frame_ms} rss_kb={} private_kb={} content_height_px={:.0} content_y_px={:.0} at_bottom={} renderer={} note={note}",
        sample.rss_kb,
        sample.private_kb,
        ui.get_message_content_height(),
        ui.get_message_content_y(),
        ui.invoke_is_at_bottom(),
        std::env::var("SLINT_BACKEND").unwrap_or_else(|_| "default".into()),
    );
}

fn arm_bench(ui: &App, started: std::time::Instant) {
    let weak = ui.as_weak();
    let frames = Rc::new(std::cell::Cell::new(0u32));
    let frames_for_notifier = frames.clone();
    let first_frame_ms = Rc::new(std::cell::Cell::new(0u128));
    let first_frame_for_notifier = first_frame_ms.clone();
    let notifier = ui.window().set_rendering_notifier(move |state, _| {
        if !matches!(state, slint::RenderingState::AfterRendering) {
            return;
        }
        let frame = frames_for_notifier.get() + 1;
        frames_for_notifier.set(frame);
        let Some(ui) = weak.upgrade() else {
            return;
        };
        if frame == 1 {
            first_frame_for_notifier.set(started.elapsed().as_millis());
        } else if frame == 4 {
            // The open-room scroll timer can land after the first frames.
            ui.invoke_scroll_to_top();
        } else if frame == 8 {
            report_bench(
                "idle",
                &ui,
                first_frame_for_notifier.get(),
                "after-rendering",
            );
            ui.invoke_scroll_to_end();
        } else if frame == 14 {
            report_bench(
                "scrolled",
                &ui,
                first_frame_for_notifier.get(),
                "after-rendering",
            );
            let _ = slint::quit_event_loop();
        }
    });
    if notifier.is_err() {
        arm_bench_timer(ui, started);
    }
}

fn arm_bench_timer(ui: &App, started: std::time::Instant) {
    let weak = ui.as_weak();
    let step = Rc::new(std::cell::Cell::new(0u32));
    let timer = slint::Timer::default();
    timer.start(
        slint::TimerMode::Repeated,
        std::time::Duration::from_millis(50),
        move || {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            let current = step.get();
            step.set(current + 1);
            if current == 1 {
                ui.invoke_scroll_to_top();
            } else if current == 3 {
                report_bench("idle", &ui, started.elapsed().as_millis(), "timer");
                ui.invoke_scroll_to_end();
            } else if current == 8 {
                report_bench("scrolled", &ui, started.elapsed().as_millis(), "timer");
                let _ = slint::quit_event_loop();
            }
        },
    );
    std::mem::forget(timer);
}

fn arm_check(ui: &App, session: &Rc<RefCell<Session>>, failed: &Rc<std::cell::Cell<bool>>) {
    let weak = ui.as_weak();
    let session = session.clone();
    let failed = failed.clone();
    let step = Rc::new(std::cell::Cell::new(0u32));
    let parked_y = Rc::new(std::cell::Cell::new(0.0f32));
    let timer = slint::Timer::default();
    timer.start(
        slint::TimerMode::Repeated,
        std::time::Duration::from_millis(120),
        move || {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            let current = step.get();
            step.set(current + 1);
            let fail = |message: &str| {
                eprintln!("CHECK fail: {message}");
                failed.set(true);
            };
            match current {
                1 => {
                    let y = ui.get_message_content_y();
                    let visible = ui.get_message_visible_height();
                    let content = ui.get_message_content_height();
                    let rust_bottom = scroll::is_at_bottom(y, visible, content, 24.0);
                    if rust_bottom != ui.invoke_is_at_bottom() {
                        fail("slint is-at-bottom disagrees with the rust helper");
                    }
                    ui.invoke_open_room(LONG_ID as i32);
                }
                3 => {
                    if ui.get_header_name().as_str() != "雑談" {
                        fail("header did not switch to 雑談");
                    }
                    if unread_of(&session.borrow().rooms, LONG_ID) != 0 {
                        fail("雑談 unread badge was not cleared");
                    }
                    if !ui.invoke_is_at_bottom() {
                        fail("opening a room did not land on the latest message");
                    }
                    ui.invoke_submit("scroll-probe-bottom".into());
                }
                5 => {
                    if ui.get_last_body().as_str() != "scroll-probe-bottom" {
                        fail("sent message is not the last row");
                    }
                    if !ui.invoke_is_at_bottom() {
                        fail("sending while already at the bottom did not follow");
                    }
                    ui.invoke_scroll_to_top();
                }
                6 => {
                    parked_y.set(ui.get_message_content_y());
                    if ui.invoke_is_at_bottom() {
                        fail("scroll-to-top still reported the bottom");
                    }
                    ui.invoke_submit("scroll-probe-stay".into());
                }
                8 => {
                    let y = ui.get_message_content_y();
                    if (y - parked_y.get()).abs() > 48.0 {
                        fail(&format!(
                            "sending while scrolled up moved the list ({y} vs {})",
                            parked_y.get()
                        ));
                    }
                    if ui.get_last_body().as_str() != "scroll-probe-stay" {
                        fail("the second probe was not appended");
                    }
                    ui.invoke_open_room(3);
                }
                10 => {
                    if ui.get_header_name().as_str() != "お知らせ" {
                        fail("header did not switch to お知らせ");
                    }
                    if unread_of(&session.borrow().rooms, 3) != 0 {
                        fail("お知らせ unread badge was not cleared");
                    }
                    if ui.get_last_body().as_str().contains("scroll-probe") {
                        fail("the new room still shows the previous room");
                    }
                    let copied = data::copy_message("伊藤 さくら", "10:28", "一行目\n二行目");
                    if !copied.contains('\n') || !copied.contains("二行目") {
                        fail("copy message dropped a line");
                    }
                    if failed.get() {
                        eprintln!("CHECK failed");
                    } else {
                        eprintln!("CHECK ok");
                    }
                    let _ = slint::quit_event_loop();
                }
                _ => {}
            }
        },
    );
    std::mem::forget(timer);
}
