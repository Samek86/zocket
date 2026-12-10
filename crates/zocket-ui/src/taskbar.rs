//! Windows taskbar overlay (`ITaskbarList3::SetOverlayIcon`).
//!
//! Rocket.Chat.Electron 2.17.11 badges the tray icon and, on Windows, flashes
//! the taskbar button (`src/scripts/dock.js`). The taskbar button itself stays
//! the plain window icon. The unread mark is only the overlay, which Windows
//! draws in the button's bottom-right at the small-icon size: 16px at 96 DPI,
//! scaled with `GetDpiForWindow`. A larger bitmap is clipped across the icon
//! and reads as a second badge. Other platforms have no equivalent, so
//! `apply` is a no-op there; the badge image itself is tested on every platform.

use zocket_protocol::TrayMark;

pub fn apply(hwnd: Option<isize>, mark: TrayMark, flash: bool) {
    #[cfg(windows)]
    {
        if let Some(hwnd) = hwnd {
            let side = windows::overlay_px(hwnd);
            let overlay = if side == crate::badge::OVERLAY_BASE_PX {
                crate::badge::overlay_icon(mark)
            } else {
                crate::badge::overlay_icon_px(mark, side)
            };
            windows::set_overlay(hwnd, overlay.as_ref(), mark.glyph());
            windows::flash(hwnd, flash);
        }
    }
    #[cfg(not(windows))]
    {
        // No taskbar overlay here. Building the 16px badge keeps that renderer
        // in the non-Windows binary; the image is what the tests check.
        let _ = crate::badge::overlay_icon(mark);
        let _ = (hwnd, flash);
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
    use crate::badge::RgbaIcon;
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
    use windows::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
    use windows::Win32::UI::Shell::{ITaskbarList3, TaskbarList};
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateIconIndirect, DestroyIcon, FlashWindowEx, FLASHWINFO, FLASHW_ALL, FLASHW_STOP,
        FLASHW_TIMERNOFG, HICON, ICONINFO, SM_CXSMICON,
    };

    /// Small-icon pixels for this window. `GetDpiForWindow` is 96 when the
    /// process is not DPI-aware, which is also the size Windows will scale.
    pub fn overlay_px(hwnd: isize) -> u32 {
        unsafe {
            let hwnd = HWND(hwnd as *mut c_void);
            let dpi = match GetDpiForWindow(hwnd) {
                0 => 96,
                dpi => dpi,
            };
            let metric = GetSystemMetricsForDpi(SM_CXSMICON, dpi);
            if metric > 0 {
                metric as u32
            } else {
                crate::badge::overlay_side(dpi)
            }
        }
    }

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
        let src_w = icon.width as usize;
        let side = size as usize;
        // AND mask: 1 = transparent, 0 = opaque. Rows are word-aligned.
        // CreateBitmap(..., None) leaves this uninitialized, so the clear
        // pixels around the disk come back as a second shape. Windows uses
        // the alpha channel of a 32-bit icon and falls back to this mask.
        let stride = (side + 15) / 16 * 2;
        let mut mask_bits = vec![0xffu8; stride * side];
        if !bits.is_null() {
            let dest = std::slice::from_raw_parts_mut(bits as *mut u8, side * side * 4);
            for y in 0..side {
                for x in 0..side {
                    let px = &icon.pixels[((y * src_w + x) * 4)..][..4];
                    let alpha = px[3] as u16;
                    let index = (y * side + x) * 4;
                    // Premultiplied BGRA. Opaque white and red stay as they are.
                    dest[index] = ((px[2] as u16 * alpha) / 255) as u8;
                    dest[index + 1] = ((px[1] as u16 * alpha) / 255) as u8;
                    dest[index + 2] = ((px[0] as u16 * alpha) / 255) as u8;
                    dest[index + 3] = px[3];
                    if alpha > 0 {
                        let byte = y * stride + x / 8;
                        mask_bits[byte] &= !(0x80 >> (x % 8));
                    }
                }
            }
        }
        let mask = CreateBitmap(size, size, 1, 1, Some(mask_bits.as_ptr() as *const c_void));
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
