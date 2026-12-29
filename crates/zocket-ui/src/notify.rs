//! Zocket.Chat own desktop notification stack: a frameless always-on-top
//! window at the bottom-right of the main window's monitor work area.
//! Cards stack (max 3 visible, the rest collapse into a pill), hover
//! pauses the auto-close timer, and buttons act without stealing focus
//! until the user chooses to open something.

use std::cell::RefCell;
use std::time::{Duration, Instant};

use std::rc::Rc;

use slint::{ComponentHandle, Model, VecModel};
use zocket_protocol::Session;

use crate::{avatar, reminders, App, NotifyCard, NotifyWindow, Shared};

#[derive(Clone)]
pub struct Notice {
    pub kind: &'static str, // "message" | "reminder"
    pub title: String,
    pub body: String,
    pub meta: String,
    pub room_id: String,
    pub message_id: String,
    pub sender: String,
    /// Reminder entry id (kind == "reminder").
    pub reminder_id: String,
    pub seconds: u64,
}

struct Card {
    id: i32,
    notice: Notice,
    deadline: Instant,
    total: Duration,
    paused_left: Option<Duration>,
}

thread_local! {
    static WINDOW: RefCell<Option<NotifyWindow>> = const { RefCell::new(None) };
    static CARDS: RefCell<Vec<Card>> = const { RefCell::new(Vec::new()) };
    static NEXT_ID: RefCell<i32> = const { RefCell::new(1) };
    static HOVER: RefCell<bool> = const { RefCell::new(false) };
    static TIMER: RefCell<Option<slint::Timer>> = const { RefCell::new(None) };
    static SHOWN_HEIGHT: RefCell<f32> = const { RefCell::new(0.0) };
    /// Persistent card model: replacing the whole model every 100ms
    /// tick recreated every TouchArea, so hover flickered and a click
    /// press/release landed on different elements (buttons dead).
    static MODEL: RefCell<Option<Rc<VecModel<NotifyCard>>>> = const { RefCell::new(None) };
    static MODEL_IDS: RefCell<Vec<i32>> = const { RefCell::new(Vec::new()) };
    /// Hover-off is debounced: moving from the card body onto a button
    /// leaves the body TouchArea, which must not unpause/flicker.
    static RESUME_AT: RefCell<Option<Instant>> = const { RefCell::new(None) };
}

const MAX_VISIBLE: usize = 3;
const WIDTH: f32 = 376.0;

fn card_height(kind: &str) -> f32 {
    // Mockup v3: padding 16 + header (title 16 + gap 4 + body 40,
    // reminder adds gap 4 + meta 16) + gap 12 + buttons 32; message
    // Both add gap 12 + progress 4; bottom padding 16.
    if kind == "reminder" { 172.0 } else { 152.0 }
}

pub fn stack_height(kinds: &[&str], extra: usize) -> f32 {
    let visible = kinds.len().min(MAX_VISIBLE);
    let mut h = 16.0; // top+bottom padding
    for kind in &kinds[..visible] {
        h += card_height(kind);
    }
    if visible > 1 {
        h += 12.0 * (visible - 1) as f32;
    }
    if extra > 0 {
        h += 12.0 + 32.0;
    }
    h
}

/// Bottom-right of the work area with a 16px margin.
pub fn stack_origin(area: (f32, f32, f32, f32), height: f32) -> (f32, f32) {
    let (ax, ay, aw, ah) = area;
    (ax + aw - WIDTH - 16.0, ay + ah - height - 16.0)
}

pub fn push(ui: &App, state: &Shared, notice: Notice) {
    let seconds = if notice.seconds == 0 { 8 } else { notice.seconds };
    let id = NEXT_ID.with(|n| {
        let mut n = n.borrow_mut();
        *n += 1;
        *n
    });
    CARDS.with(|cards| {
        let mut cards = cards.borrow_mut();
        // Same room+message replaces the older card instead of stacking.
        cards.retain(|c| {
            !(c.notice.room_id == notice.room_id
                && c.notice.message_id == notice.message_id
                && c.notice.kind == notice.kind)
        });
        cards.push(Card {
            id,
            total: Duration::from_secs(seconds),
            deadline: Instant::now() + Duration::from_secs(seconds),
            paused_left: None,
            notice,
        });
    });
    ensure_window(ui, state);
    repaint(ui, state);
    ensure_timer(ui, state);
}

fn ensure_window(ui: &App, state: &Shared) {
    let exists = WINDOW.with(|w| w.borrow().is_some());
    if exists {
        return;
    }
    let Ok(window) = NotifyWindow::new() else {
        return;
    };
    let model = Rc::new(VecModel::default());
    window.set_cards(model.clone().into());
    MODEL.with(|m| *m.borrow_mut() = Some(model));
    let weak_ui = ui.as_weak();
    let st = state.clone();
    window.on_act(move |id, action| {
        if let Some(ui) = weak_ui.upgrade() {
            act(&ui, &st, id, action.as_str());
        }
    });
    window.on_hover_changed(|hover| {
        HOVER.with(|h| *h.borrow_mut() = hover);
        if hover {
            RESUME_AT.with(|r| *r.borrow_mut() = None);
            let now = Instant::now();
            CARDS.with(|cards| {
                for card in cards.borrow_mut().iter_mut() {
                    if card.paused_left.is_none() {
                        card.paused_left =
                            Some(card.deadline.saturating_duration_since(now));
                    }
                }
            });
        } else {
            // Debounce: body -> button transitions report hover-off.
            RESUME_AT.with(|r| {
                *r.borrow_mut() = Some(Instant::now() + Duration::from_millis(400));
            });
        }
    });
    let weak_ui = ui.as_weak();
    let st = state.clone();
    window.on_extra_clicked(move || {
        if let Some(ui) = weak_ui.upgrade() {
            CARDS.with(|c| c.borrow_mut().clear());
            repaint(&ui, &st);
            crate::present::show_main_window(&ui);
            crate::open_catchup_pub(&ui, &st);
        }
    });
    WINDOW.with(|w| *w.borrow_mut() = Some(window));
}

fn ensure_timer(ui: &App, state: &Shared) {
    let running = TIMER.with(|t| t.borrow().is_some());
    if running {
        return;
    }
    let weak_ui = ui.as_weak();
    let st = state.clone();
    let timer = slint::Timer::default();
    timer.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(100),
        move || {
            let Some(ui) = weak_ui.upgrade() else { return };
            let now = Instant::now();
            let resume = RESUME_AT.with(|r| {
                let mut r = r.borrow_mut();
                if r.is_some_and(|at| at <= now) && !HOVER.with(|h| *h.borrow()) {
                    *r = None;
                    true
                } else {
                    false
                }
            });
            if resume {
                CARDS.with(|cards| {
                    for card in cards.borrow_mut().iter_mut() {
                        if let Some(left) = card.paused_left.take() {
                            card.deadline = now + left;
                        }
                    }
                });
            }
            let changed = CARDS.with(|cards| {
                let mut cards = cards.borrow_mut();
                let before = cards.len();
                cards.retain(|c| c.paused_left.is_some() || c.deadline > now);
                cards.len() != before
            });
            let empty = CARDS.with(|c| c.borrow().is_empty());
            if empty {
                WINDOW.with(|w| {
                    if let Some(window) = w.borrow().as_ref() {
                        let _ = window.hide();
                    }
                });
                SHOWN_HEIGHT.with(|h| *h.borrow_mut() = 0.0);
                TIMER.with(|t| *t.borrow_mut() = None);
                return;
            }
            let _ = changed;
            repaint(&ui, &st);
        },
    );
    TIMER.with(|t| *t.borrow_mut() = Some(timer));
}

fn repaint(ui: &App, state: &Shared) {
    let now = Instant::now();
    let (rows, kinds, extra) = CARDS.with(|cards| {
        let cards = cards.borrow();
        let st = state.borrow();
        let visible = cards.len().min(MAX_VISIBLE);
        // Newest at the bottom, closest to the corner.
        let start = cards.len() - visible;
        let rows: Vec<NotifyCard> = cards[start..]
            .iter()
            .map(|card| {
                let left = card
                    .paused_left
                    .unwrap_or_else(|| card.deadline.saturating_duration_since(now));
                let progress = if card.total.is_zero() {
                    0.0
                } else {
                    (left.as_secs_f32() / card.total.as_secs_f32()).clamp(0.0, 1.0)
                };
                let image = st
                    .avatars
                    .get(&card.notice.sender)
                    .and_then(|image| image.as_ref());
                NotifyCard {
                    id: card.id,
                    kind: card.notice.kind.into(),
                    title: card.notice.title.clone().into(),
                    body: card.notice.body.clone().into(),
                    meta: card.notice.meta.clone().into(),
                    avatar: image.cloned().unwrap_or_default(),
                    has_avatar: image.is_some(),
                    initial: avatar::letter(&card.notice.sender).into(),
                    progress,
                }
            })
            .collect();
        let kinds: Vec<&str> = cards[start..].iter().map(|c| c.notice.kind).collect();
        (rows, kinds, cards.len() - visible)
    });
    if rows.is_empty() {
        WINDOW.with(|w| {
            if let Some(window) = w.borrow().as_ref() {
                let _ = window.hide();
            }
        });
        SHOWN_HEIGHT.with(|h| *h.borrow_mut() = 0.0);
        return;
    }
    let height = stack_height(&kinds, extra);
    WINDOW.with(|w| {
        let slot = w.borrow();
        let Some(window) = slot.as_ref() else { return };
        window.set_extra_count(extra as i32);
        // The 100ms timer repaints the progress bar; only touch the
        // native window when the stack height changes or it is hidden,
        // so we never re-activate it while the user types elsewhere.
        // In-place model update: only rebuild rows when the visible
        // card set changes; otherwise update progress in place so
        // TouchAreas (hover/click state) survive the 100ms tick.
        let ids: Vec<i32> = rows.iter().map(|r| r.id).collect();
        MODEL.with(|m| {
            if let Some(model) = m.borrow().as_ref() {
                let same = MODEL_IDS.with(|old| *old.borrow() == ids);
                if same && model.row_count() == rows.len() {
                    for (i, row) in rows.into_iter().enumerate() {
                        if let Some(mut cur) = model.row_data(i) {
                            if (cur.progress - row.progress).abs() > 0.001 {
                                cur.progress = row.progress;
                                model.set_row_data(i, cur);
                            }
                        }
                    }
                } else {
                    model.set_vec(rows);
                    MODEL_IDS.with(|old| *old.borrow_mut() = ids);
                }
            }
        });
        let needs_place = SHOWN_HEIGHT.with(|h| {
            let mut h = h.borrow_mut();
            let changed = (*h - height).abs() > 0.5;
            *h = height;
            changed
        });
        if needs_place {
            let _ = window.show();
            window.window().set_size(slint::LogicalSize::new(WIDTH, height));
        }
        // Place natively on every repaint tick: positioning right after
        // show() landed at the platform default (top-left) on the real
        // desktop because the native window is not ready yet, and a
        // SetWindowPos with SWP_NOACTIVATE is cheap and focus-safe.
        // This also follows the main window across monitors.
        let area = crate::imgedit::main_work_area(ui);
        let (x, y) = stack_origin(area, height);
        place_native(window, x, y, WIDTH, height);
    });
}

fn take_card(id: i32) -> Option<Notice> {
    CARDS.with(|cards| {
        let mut cards = cards.borrow_mut();
        let pos = cards.iter().position(|c| c.id == id)?;
        Some(cards.remove(pos).notice)
    })
}

fn act(ui: &App, state: &Shared, id: i32, action: &str) {
    let Some(notice) = take_card(id) else {
        repaint(ui, state);
        return;
    };
    match action {
        "close" => {}
        "open" | "reply" => {
            crate::present::show_main_window(ui);
            if notice.kind == "reminder" {
                finish_reminder(state, &notice.reminder_id);
            }
            if notice.message_id.is_empty() {
                crate::open_room(ui, state, notice.room_id.clone());
            } else {
                crate::jump_to_message_id(ui, state, &notice.room_id, &notice.message_id);
            }
            if action == "reply" {
                ui.invoke_focus_composer();
            }
        }
        "read" => {
            if let Some(session) = crate::session(state) {
                session.mark_read(&notice.room_id);
            }
        }
        "later" => {
            // Remind in 1 hour, same entry shape as the message menu.
            let now = crate::now_secs_pub();
            let entry = reminders::Entry {
                id: format!("{}-{}-notify", now, notice.message_id),
                room_id: notice.room_id.clone(),
                room_label: notice.title.clone(),
                message_id: notice.message_id.clone(),
                author: notice.sender.clone(),
                username: notice.sender.clone(),
                text: notice.body.chars().take(140).collect(),
                due: now + 3600,
                status: "pending".into(),
                created: now,
            };
            let mut st = state.borrow_mut();
            st.reminders
                .retain(|e| e.message_id != entry.message_id || e.room_id != entry.room_id);
            st.reminders.push(entry);
            reminders::sort_oldest_first(&mut st.reminders);
            reminders::save(&st.reminders);
        }
        "snooze10" => resnooze(state, &notice.reminder_id, 600),
        "snooze60" => resnooze(state, &notice.reminder_id, 3600),
        "done" => finish_reminder(state, &notice.reminder_id),
        _ => {}
    }
    repaint(ui, state);
}

fn resnooze(state: &Shared, reminder_id: &str, after: i64) {
    let mut st = state.borrow_mut();
    if let Some(entry) = st.reminders.iter_mut().find(|e| e.id == reminder_id) {
        entry.due = crate::now_secs_pub() + after;
        entry.status = "pending".into();
    }
    reminders::sort_oldest_first(&mut st.reminders);
    reminders::save(&st.reminders);
}

fn finish_reminder(state: &Shared, reminder_id: &str) {
    if reminder_id.is_empty() {
        return;
    }
    let mut st = state.borrow_mut();
    st.reminders.retain(|e| e.id != reminder_id);
    reminders::save(&st.reminders);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stack_height_and_origin() {
        assert_eq!(stack_height(&["message"], 0), 168.0);
        assert_eq!(stack_height(&["message", "reminder"], 0), 16.0 + 152.0 + 12.0 + 172.0);
        assert_eq!(stack_height(&["message"; 5], 2), 16.0 + 3.0 * 152.0 + 24.0 + 44.0);
        let (x, y) = stack_origin((0.0, 0.0, 1920.0, 1040.0), 300.0);
        assert_eq!((x, y), (1920.0 - 376.0 - 16.0, 1040.0 - 300.0 - 16.0));
    }
}

/// Physical placement + WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW: clicking a
/// card button must not take keyboard focus away from the app the user
/// is typing in, and the stack stays out of the taskbar / Alt-Tab.
fn place_native(window: &NotifyWindow, x: f32, y: f32, w: f32, h: f32) {
    #[cfg(windows)]
    {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        use std::ffi::c_void;
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::{
            GetWindowLongPtrW, GetWindowRect, SetWindowLongPtrW, SetWindowPos, GWL_EXSTYLE,
            HWND_TOPMOST,
            SWP_NOACTIVATE, SWP_SHOWWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
        };
        let scale = window.window().scale_factor().max(0.1);
        let handle = window.window().window_handle();
        if let Ok(raw) = handle.window_handle() {
            if let RawWindowHandle::Win32(win32) = raw.as_raw() {
                unsafe {
                    let hwnd = HWND(win32.hwnd.get() as *mut c_void);
                    // Skip when already placed: repositioning every
                    // 100ms tick eats button clicks.
                    let mut rect = windows::Win32::Foundation::RECT::default();
                    // Tolerance: at fractional DPI the exact rect
                    // rarely equals x*scale truncated, so an exact
                    // check repositioned every 100ms tick, resetting
                    // hover and eating clicks on the company PC.
                    if GetWindowRect(hwnd, &mut rect).is_ok()
                        && (rect.left - (x * scale) as i32).abs() <= 2
                        && (rect.top - (y * scale) as i32).abs() <= 2
                        && ((rect.right - rect.left) - (w * scale) as i32).abs() <= 2
                        && ((rect.bottom - rect.top) - (h * scale) as i32).abs() <= 2
                    {
                        return;
                    }
                    let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
                    SetWindowLongPtrW(
                        hwnd,
                        GWL_EXSTYLE,
                        style | WS_EX_NOACTIVATE.0 as isize | WS_EX_TOOLWINDOW.0 as isize,
                    );
                    let _ = SetWindowPos(
                        hwnd,
                        HWND_TOPMOST,
                        (x * scale) as i32,
                        (y * scale) as i32,
                        (w * scale) as i32,
                        (h * scale) as i32,
                        SWP_NOACTIVATE | SWP_SHOWWINDOW,
                    );
                }
            }
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (window, x, y, w, h);
    }
}
