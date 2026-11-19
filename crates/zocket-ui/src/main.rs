#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod compose;
mod data;
mod memory;

use std::rc::Rc;

use compose::enter_action;
use slint::{ComponentHandle, Model, ModelRc, VecModel};

slint::include_modules!();

fn main() -> Result<(), slint::PlatformError> {
    let started = std::time::Instant::now();
    let bench = std::env::args().any(|arg| arg == "--bench");

    let ui = App::new()?;
    let lines = Rc::new(VecModel::from(map_lines(&data::initial_lines())));
    ui.set_rooms(ModelRc::from(Rc::new(VecModel::from(map_rooms(
        &data::rooms(),
    )))));
    ui.set_lines(ModelRc::from(lines.clone()));

    ui.on_enter_action(|shift, composing| match enter_action(shift, composing) {
        compose::EnterAction::ConfirmComposition => 0,
        compose::EnterAction::InsertNewline => 1,
        compose::EnterAction::Send => 2,
    });

    let lines_for_send = lines.clone();
    let ui_for_scroll = ui.as_weak();
    ui.on_submit(move |text| {
        let body = text.trim();
        if body.is_empty() {
            return;
        }
        let previous = lines_for_send.row_data(lines_for_send.row_count().saturating_sub(1));
        let show_header =
            data::header_for_next(previous.as_ref().map(|line| line.sender.as_str()), "自分");
        lines_for_send.push(ChatLine {
            sender: "自分".into(),
            body: body.into(),
            time: "now".into(),
            show_header,
        });
        if let Some(ui) = ui_for_scroll.upgrade() {
            ui.invoke_scroll_to_end();
        }
    });

    if bench {
        arm_bench(&ui, started);
    }

    ui.run()
}

fn report_bench(phase: &str, ui: &App, first_frame_ms: u128, note: &str) {
    let sample = memory::sample();
    eprintln!(
        "BENCH phase={phase} first_frame_ms={first_frame_ms} rss_kb={} private_kb={} content_height_px={:.0} content_y_px={:.0} renderer={} note={note}",
        sample.rss_kb,
        sample.private_kb,
        ui.get_message_content_height(),
        ui.get_message_content_y(),
        std::env::var("SLINT_BACKEND").unwrap_or_else(|_| "default".into()),
    );
}

fn map_rooms(rooms: &[data::RoomDraft]) -> Vec<Room> {
    rooms
        .iter()
        .map(|room| Room {
            name: room.name.into(),
            kind: room.kind.into(),
            unread: room.unread,
            mentions: room.mentions,
        })
        .collect()
}

fn map_lines(lines: &[data::LineDraft]) -> Vec<ChatLine> {
    lines
        .iter()
        .map(|line| ChatLine {
            sender: line.sender.into(),
            body: line.body.as_str().into(),
            time: line.time.as_str().into(),
            show_header: line.show_header,
        })
        .collect()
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
        } else if frame == 3 {
            report_bench(
                "idle",
                &ui,
                first_frame_for_notifier.get(),
                "after-rendering",
            );
            ui.invoke_scroll_to_end();
        } else if frame == 8 {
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
        // The software renderer does not implement the rendering notifier.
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
            if current == 2 {
                report_bench("idle", &ui, started.elapsed().as_millis(), "timer");
                ui.invoke_scroll_to_end();
            } else if current == 6 {
                report_bench("scrolled", &ui, started.elapsed().as_millis(), "timer");
                let _ = slint::quit_event_loop();
            }
        },
    );
    // Dropping the timer would cancel it. The process exits from the callback.
    std::mem::forget(timer);
}
