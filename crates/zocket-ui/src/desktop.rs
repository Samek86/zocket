//! Windows native toast (notify-rust / WinRT) for a `notification` event.
//! Clicking the toast reports back through the returned receiver so the
//! caller can open the room.

use std::sync::mpsc::{channel, Receiver};

pub const APP_ID: &str = "Samek86.ZocketChat";

#[cfg(windows)]
fn register_app_id() {
    use std::sync::Once;
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        // Toasts need a registered AppUserModelId with a display name,
        // otherwise Windows drops them for unpackaged apps.
        let _ = std::process::Command::new("reg")
            .args([
                "add",
                &format!(r"HKCU\Software\Classes\AppUserModelId\{APP_ID}"),
                "/v",
                "DisplayName",
                "/t",
                "REG_SZ",
                "/d",
                "Zocket.Chat",
                "/f",
            ])
            .output();
    });
}

pub fn show(title: &str, body: &str, seconds: i64) -> Receiver<()> {
    let (tx, rx) = channel();
    let title = title.to_string();
    let body = body.to_string();
    std::thread::spawn(move || {
        #[cfg(windows)]
        register_app_id();
        let mut notification = notify_rust::Notification::new();
        notification
            .summary(&title)
            .body(&body)
            .appname("Zocket.Chat")
            .app_id(APP_ID)
            .action("default", "Open");
        if seconds > 0 {
            notification.timeout(notify_rust::Timeout::Milliseconds(
                seconds.saturating_mul(1000) as u32,
            ));
        } else {
            notification.timeout(notify_rust::Timeout::Never);
        }
        match notification.show() {
            Ok(handle) => {
                let _ = handle.wait_for_response(|response: &notify_rust::NotificationResponse| {
                    use notify_rust::NotificationResponse::*;
                    if matches!(response, Default | Action(_)) {
                        let _ = tx.send(());
                    }
                });
            }
            Err(err) => eprintln!("toast failed: {err}"),
        }
    });
    rx
}
