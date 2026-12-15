//! Single instance: a second launch must never open a second window. It
//! signals the running instance to show its window (tray-hidden or
//! minimized) and exits. Windows named mutex + named event; other
//! platforms keep the previous behavior.

/// Returns false when another instance already runs and has been signaled;
/// the caller exits immediately. The guard lives for the process lifetime.
pub fn acquire() -> bool {
    #[cfg(windows)]
    {
        windows_impl::acquire()
    }
    #[cfg(not(windows))]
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

#[cfg(windows)]
mod windows_impl {
    use std::sync::OnceLock;

    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, WAIT_OBJECT_0};
    use windows::Win32::System::Threading::{
        CreateEventW, CreateMutexW, OpenEventW, SetEvent, WaitForSingleObject, INFINITE,
    };

    const MUTEX: &str = "Local\\zocket-single-instance";
    const EVENT: &str = "Local\\zocket-activate";

    static EVENT_HANDLE: OnceLock<usize> = OnceLock::new();

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub fn acquire() -> bool {
        unsafe {
            let mutex_name = wide(MUTEX);
            let mutex = CreateMutexW(None, false, PCWSTR(mutex_name.as_ptr()));
            match mutex {
                Ok(handle) => {
                    if GetLastError() == ERROR_ALREADY_EXISTS {
                        // Another instance owns the mutex: wake it and exit.
                        let event_name = wide(EVENT);
                        if let Ok(event) =
                            OpenEventW(EVENT_ALL_ACCESS, false, PCWSTR(event_name.as_ptr()))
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

    const EVENT_ALL_ACCESS: windows::Win32::System::Threading::EVENT_ACCESS_RIGHTS =
        windows::Win32::System::Threading::EVENT_ACCESS_RIGHTS(0x1F0003);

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
