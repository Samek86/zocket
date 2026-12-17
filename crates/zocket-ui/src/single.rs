//! Single instance: a second launch must never open a second window. It
//! signals the running instance to show its window (tray-hidden or
//! minimized) and exits. Windows uses a named mutex and a named event.
//! Other Unix platforms take an exclusive non-blocking `flock` on
//! `zocket.lock` in the config directory and keep that file open for the
//! process lifetime. If the lock file cannot be created, or `flock` fails
//! for a reason other than another holder, startup continues (fail open)
//! so a permissions problem cannot brick the app. Non-unix, non-Windows
//! platforms also continue.

/// Returns false when another instance already runs and has been signaled;
/// the caller exits immediately. The guard lives for the process lifetime.
pub fn acquire() -> bool {
    #[cfg(windows)]
    {
        windows_impl::acquire()
    }
    #[cfg(unix)]
    {
        unix_lock::acquire()
    }
    #[cfg(not(any(unix, windows)))]
    {
        true
    }
}

/// Start listening for activation signals from later launches.
pub fn listen(ui: &crate::App) {
    #[cfg(windows)]
    windows_impl::listen(ui);
    #[cfg(not(windows))]
    let _ = ui;
}

#[cfg(unix)]
mod unix_lock {
    use std::fs::File;
    use std::os::unix::io::AsRawFd;
    use std::sync::{Mutex, OnceLock};

    // Dropping the file releases the lock, so it stays here for the process lifetime.
    static HELD: OnceLock<Mutex<Option<File>>> = OnceLock::new();

    // BSD/POSIX flock operation bits. No libc crate: the values are stable.
    const LOCK_EX: i32 = 2;
    const LOCK_NB: i32 = 4;

    extern "C" {
        fn flock(fd: i32, op: i32) -> i32;
    }

    pub fn acquire() -> bool {
        let dir = crate::hosts::config_dir();
        if std::fs::create_dir_all(&dir).is_err() {
            return true;
        }
        let path = dir.join("zocket.lock");
        let file = match std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .open(&path)
        {
            Ok(file) => file,
            Err(_) => return true,
        };
        let rc = unsafe { flock(file.as_raw_fd(), LOCK_EX | LOCK_NB) };
        if rc == 0 {
            hold(file);
            return true;
        }
        // Read errno before `file` is dropped: close() would replace it.
        let err = std::io::Error::last_os_error();
        drop(file);
        // EWOULDBLOCK / EAGAIN (11 on Linux, 35 on some BSDs): another instance holds the lock.
        if err.kind() == std::io::ErrorKind::WouldBlock
            || matches!(err.raw_os_error(), Some(11) | Some(35))
        {
            return false;
        }
        true
    }

    fn hold(file: File) {
        let slot = HELD.get_or_init(|| Mutex::new(None));
        match slot.lock() {
            Ok(mut guard) => *guard = Some(file),
            // Poisoned: still leak the descriptor so the lock is not released.
            Err(_) => std::mem::forget(file),
        }
    }
}

#[cfg(unix)]
#[cfg(test)]
mod tests {
    fn temp_config(label: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "zocket-lock-{label}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_second_acquire_sees_the_held_lock() {
        let dir = temp_config("held");
        let _guard = crate::hosts::override_config_dir(&dir);
        assert!(super::acquire());
        assert!(!super::acquire());
        assert!(dir.join("zocket.lock").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_lock_file_that_cannot_be_created_does_not_block_startup() {
        let blocker = std::env::temp_dir().join(format!(
            "zocket-lock-blocker-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let _ = std::fs::remove_file(&blocker);
        std::fs::write(&blocker, b"not-a-directory").unwrap();
        let _guard = crate::hosts::override_config_dir(&blocker);
        assert!(super::acquire());
        let _ = std::fs::remove_file(&blocker);
    }
}

#[cfg(windows)]
mod windows_impl {
    use std::sync::OnceLock;

    use slint::ComponentHandle;

    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, WAIT_OBJECT_0};
    use windows::Win32::System::Threading::{
        CreateEventW, CreateMutexW, OpenEventW, SetEvent, WaitForSingleObject, EVENT_MODIFY_STATE,
        INFINITE,
    };

    const MUTEX: &str = "Local\\zocket-single-instance";
    const EVENT: &str = "Local\\zocket-activate";

    static EVENT_HANDLE: OnceLock<usize> = OnceLock::new();

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub fn acquire() -> bool {
        // Dev verification alongside the user's running instance.
        if std::env::var_os("ZOCKET_ALLOW_MULTI").is_some() {
            return true;
        }
        unsafe {
            let mutex_name = wide(MUTEX);
            let mutex = CreateMutexW(None, false, PCWSTR(mutex_name.as_ptr()));
            match mutex {
                Ok(handle) => {
                    if GetLastError() == ERROR_ALREADY_EXISTS {
                        // Another instance owns the mutex: wake it and exit.
                        let event_name = wide(EVENT);
                        if let Ok(event) =
                            OpenEventW(EVENT_MODIFY_STATE, false, PCWSTR(event_name.as_ptr()))
                        {
                            let _ = SetEvent(event);
                            let _ = CloseHandle(event);
                        }
                        let _ = CloseHandle(handle);
                        return false;
                    }
                    // First instance: keep the mutex handle open forever.
                    std::mem::forget(handle);
                    let event_name = wide(EVENT);
                    if let Ok(event) =
                        CreateEventW(None, false, false, PCWSTR(event_name.as_ptr()))
                    {
                        let _ = EVENT_HANDLE.set(event.0 as usize);
                    }
                    true
                }
                Err(_) => true,
            }
        }
    }

    pub fn listen(ui: &crate::App) {
        let Some(&raw) = EVENT_HANDLE.get() else {
            return;
        };
        let weak = ui.as_weak();
        std::thread::spawn(move || loop {
            let waited = unsafe { WaitForSingleObject(HANDLE(raw as *mut _), INFINITE) };
            if waited != WAIT_OBJECT_0 {
                break;
            }
            let weak = weak.clone();
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(ui) = weak.upgrade() {
                    crate::present::show_main_window(&ui);
                }
            });
        });
    }
}
