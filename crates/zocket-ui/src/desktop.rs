//! An operating-system notification for a `notification` event.
//!
//! The 0.74.3 web client calls `new Notification(title, { body, silent })`.
//! The desktop shell replaces that constructor (`Rocket.Chat.Electron`
//! `src/preload/notifications.js`). zocket shows the same title and body
//! through the platform notification service. Clicking the in-app card is
//! what opens the room; a click on the system notification is best-effort.

pub fn show(title: &str, body: &str, seconds: i64) {
    let title = title.to_string();
    let body = body.to_string();
    std::thread::spawn(move || {
        let mut notification = notify_rust::Notification::new();
        notification.summary(&title).body(&body).appname("zocket");
        if seconds > 0 {
            notification.timeout(notify_rust::Timeout::Milliseconds(
                seconds.saturating_mul(1000) as u32,
            ));
        } else {
            notification.timeout(notify_rust::Timeout::Never);
        }
        let _ = notification.show();
    });
}
