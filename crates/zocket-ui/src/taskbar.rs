//! Windows taskbar overlay (`ITaskbarList3::SetOverlayIcon`).
//!
//! Rocket.Chat.Electron 2.17.11 badges the tray icon and, on Windows, flashes
//! the taskbar button (`src/scripts/dock.js`). zocket also sets the overlay
//! icon the taskbar button draws in its corner. Other platforms have no
//! equivalent, so `apply` is a no-op there; the badge image itself is tested
//! on every platform.

use crate::badge::RgbaIcon;

pub fn apply(hwnd: Option<isize>, overlay: Option<&RgbaIcon>, description: &str, flash: bool) {
    #[cfg(windows)]
    {
        if let Some(hwnd) = hwnd {
            windows::set_overlay(hwnd, overlay, description);
            windows::flash(hwnd, flash);
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (hwnd, overlay, description, flash);
    }
}

/// HWND of the Slint window, when this build can see a Win32 handle.
pub fn hwnd(ui: &crate::App) -> Option<isize> {
    #[cfg(windows)]
    {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        use slint::ComponentHandle;
        let handle = ui.window().window_handle();
        let raw = handle.window_handle().ok()?.as_raw();
        match raw {
            RawWindowHandle::Win32(win32) => Some(win32.hwnd.get() as isize),
            _ => None,
        }
    }
    #[cfg(not(windows))]
    {
        let _ = ui;
        None
    }
}

#[cfg(windows)]
mod windows {
    use super::RgbaIcon;
    use std::ffi::c_void;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{BOOL, HWND};
    use windows::Win32::Graphics::Gdi::{
        CreateBitmap, CreateDIBSection, DeleteObject, GetDC, ReleaseDC, BITMAPINFO,
        BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
    };
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
    };
    use windows::Win32::UI::Shell::{ITaskbarList3, TaskbarList};
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateIconIndirect, DestroyIcon, FlashWindowEx, FLASHWINFO, FLASHW_ALL, FLASHW_STOP,
        FLASHW_TIMERNOFG, HICON, ICONINFO,
    };

    pub fn set_overlay(hwnd: isize, overlay: Option<&RgbaIcon>, description: &str) {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let taskbar: ITaskbarList3 =
                match CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER) {
                    Ok(taskbar) => taskbar,
                    Err(_) => return,
                };
            if taskbar.HrInit().is_err() {
                return;
            }
            let icon = overlay
                .and_then(|icon| hicon(icon).ok())
                .unwrap_or_default();
            let wide: Vec<u16> = description.encode_utf16().chain(Some(0)).collect();
            let _ = taskbar.SetOverlayIcon(HWND(hwnd as *mut c_void), icon, PCWSTR(wide.as_ptr()));
            if !icon.is_invalid() {
                let _ = DestroyIcon(icon);
            }
        }
    }

    pub fn flash(hwnd: isize, on: bool) {
        unsafe {
            let info = FLASHWINFO {
                cbSize: std::mem::size_of::<FLASHWINFO>() as u32,
                hwnd: HWND(hwnd as *mut c_void),
                dwFlags: if on {
                    FLASHW_ALL | FLASHW_TIMERNOFG
                } else {
                    FLASHW_STOP
                },
                uCount: if on { 3 } else { 0 },
                dwTimeout: 0,
            };
            let _ = FlashWindowEx(&info);
        }
    }

    unsafe fn hicon(icon: &RgbaIcon) -> windows::core::Result<HICON> {
        let size = icon.width.min(icon.height) as i32;
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size,
                biHeight: -size,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut c_void = std::ptr::null_mut();
        let screen = GetDC(HWND::default());
        let color = CreateDIBSection(
            screen,
            &info as *const BITMAPINFO,
            DIB_RGB_COLORS,
            &mut bits,
            None,
            0,
        )?;
        let _ = ReleaseDC(HWND::default(), screen);
        if !bits.is_null() {
            let count = (size as usize) * (size as usize);
            let dest = std::slice::from_raw_parts_mut(bits as *mut u8, count * 4);
            for index in 0..count.min(icon.pixels.len() / 4) {
                let px = &icon.pixels[index * 4..index * 4 + 4];
                dest[index * 4] = px[2];
                dest[index * 4 + 1] = px[1];
                dest[index * 4 + 2] = px[0];
                dest[index * 4 + 3] = px[3];
            }
        }
        let mask = CreateBitmap(size, size, 1, 1, None);
        let icon_info = ICONINFO {
            fIcon: BOOL(1),
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mask,
            hbmColor: color,
        };
        let created = CreateIconIndirect(&icon_info as *const ICONINFO);
        let _ = DeleteObject(color);
        let _ = DeleteObject(mask);
        created
    }
}
