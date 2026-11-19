//! Tray icon and the Windows taskbar overlay.
//!
//! The mark is the bold Z from `icons/zet-app-256.png` (the same logo as the
//! window icon). The corner badge follows Electron 2.17.11: a count, `9+`, or
//! a dot. The overlay is only the badge, which is what
//! `ITaskbarList3::SetOverlayIcon` draws on the taskbar button.

use std::sync::OnceLock;

use image::RgbaImage;
use zocket_protocol::TrayMark;

const LOGO: &[u8] = include_bytes!("../icons/zet-app-256.png");
const RED: [u8; 4] = [0xe4, 0x33, 0x25, 0xff];
const WHITE: [u8; 4] = [0xff, 0xff, 0xff, 0xff];

pub struct RgbaIcon {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

impl RgbaIcon {
    pub fn image(&self) -> slint::Image {
        let buffer = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(
            &self.pixels,
            self.width,
            self.height,
        );
        slint::Image::from_rgba8(buffer)
    }
}

pub fn tray_icon(mark: TrayMark) -> RgbaIcon {
    let mut icon = logo(64);
    match mark {
        TrayMark::None => {}
        TrayMark::Dot => fill_circle(&mut icon, 50, 50, 8, RED),
        TrayMark::Count(_) => {
            fill_circle(&mut icon, 48, 48, 14, RED);
            draw_text(&mut icon, mark.glyph(), 48, 48);
        }
    }
    RgbaIcon {
        width: 64,
        height: 64,
        pixels: icon.into_raw(),
    }
}

/// Badge-only icon for the taskbar overlay. `None` clears the overlay.
pub fn overlay_icon(mark: TrayMark) -> Option<RgbaIcon> {
    if matches!(mark, TrayMark::None) {
        return None;
    }
    let mut icon = RgbaImage::new(32, 32);
    match mark {
        TrayMark::None => return None,
        TrayMark::Dot => fill_circle(&mut icon, 16, 16, 8, RED),
        TrayMark::Count(_) => {
            fill_circle(&mut icon, 16, 16, 14, RED);
            draw_text(&mut icon, mark.glyph(), 16, 16);
        }
    }
    Some(RgbaIcon {
        width: 32,
        height: 32,
        pixels: icon.into_raw(),
    })
}

fn logo(size: u32) -> RgbaImage {
    let source = LOGO_IMAGE.get_or_init(|| {
        image::load_from_memory(LOGO)
            .map(|image| image.to_rgba8())
            .unwrap_or_else(|_| fallback_logo())
    });
    let (width, height) = source.dimensions();
    let mut out = RgbaImage::new(size, size);
    for y in 0..size {
        for x in 0..size {
            let sx = x * width / size;
            let sy = y * height / size;
            out.put_pixel(x, y, *source.get_pixel(sx, sy));
        }
    }
    out
}

static LOGO_IMAGE: OnceLock<RgbaImage> = OnceLock::new();

/// A blue tile and a block Z, used only if the PNG cannot be decoded.
fn fallback_logo() -> RgbaImage {
    let mut icon = RgbaImage::from_pixel(256, 256, image::Rgba([0x1d, 0x74, 0xf5, 0xff]));
    for y in 48..88 {
        for x in 48..208 {
            icon.put_pixel(x, y, image::Rgba(WHITE));
        }
    }
    for y in 168..208 {
        for x in 48..208 {
            icon.put_pixel(x, y, image::Rgba(WHITE));
        }
    }
    for step in 0..120 {
        let y = 88 + step;
        let x = 168 - step;
        for dx in 0..40 {
            if x + dx < 256 {
                icon.put_pixel(x + dx, y, image::Rgba(WHITE));
            }
        }
    }
    icon
}

fn fill_circle(icon: &mut RgbaImage, cx: i32, cy: i32, radius: i32, color: [u8; 4]) {
    let (width, height) = icon.dimensions();
    for y in (cy - radius).max(0)..(cy + radius + 1).min(height as i32) {
        for x in (cx - radius).max(0)..(cx + radius + 1).min(width as i32) {
            let dx = x - cx;
            let dy = y - cy;
            if dx * dx + dy * dy <= radius * radius {
                icon.put_pixel(x as u32, y as u32, image::Rgba(color));
            }
        }
    }
}

/// 5×7 glyphs, centered on `(cx, cy)`.
fn draw_text(icon: &mut RgbaImage, text: &str, cx: i32, cy: i32) {
    let glyphs: Vec<[u8; 7]> = text.chars().map(glyph).collect();
    let width = glyphs.len() as i32 * 6 - 1;
    let mut x = cx - width / 2;
    for rows in glyphs {
        for (row, bits) in rows.iter().enumerate() {
            for col in 0..5 {
                if bits & (1 << (4 - col)) != 0 {
                    let px = x + col;
                    let py = cy - 3 + row as i32;
                    if px >= 0 && py >= 0 {
                        let (w, h) = icon.dimensions();
                        if (px as u32) < w && (py as u32) < h {
                            icon.put_pixel(px as u32, py as u32, image::Rgba(WHITE));
                        }
                    }
                }
            }
        }
        x += 6;
    }
}

fn glyph(ch: char) -> [u8; 7] {
    match ch {
        '1' => [
            0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110,
        ],
        '2' => [
            0b01110, 0b10001, 0b00001, 0b00010, 0b00100, 0b01000, 0b11111,
        ],
        '3' => [
            0b01110, 0b10001, 0b00001, 0b00110, 0b00001, 0b10001, 0b01110,
        ],
        '4' => [
            0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010,
        ],
        '5' => [
            0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110,
        ],
        '6' => [
            0b01110, 0b10000, 0b11110, 0b10001, 0b10001, 0b10001, 0b01110,
        ],
        '7' => [
            0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000,
        ],
        '8' => [
            0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110,
        ],
        '9' => [
            0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00001, 0b01110,
        ],
        '+' => [
            0b00000, 0b00100, 0b00100, 0b11111, 0b00100, 0b00100, 0b00000,
        ],
        '•' => [
            0b00000, 0b00000, 0b01110, 0b01110, 0b01110, 0b00000, 0b00000,
        ],
        _ => [
            0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110,
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::{overlay_icon, tray_icon};
    use zocket_protocol::TrayMark;

    fn red_pixels(pixels: &[u8]) -> usize {
        pixels
            .chunks(4)
            .filter(|px| px[0] > 180 && px[1] < 80 && px[2] < 80 && px[3] > 200)
            .count()
    }

    #[test]
    fn tray_icon_is_the_z_logo_and_the_badge_is_only_added_for_unread() {
        let plain = tray_icon(TrayMark::None);
        assert_eq!((plain.width, plain.height), (64, 64));
        assert_eq!(red_pixels(&plain.pixels), 0);
        // The tile is blue and the Z is white, so both show up near the middle.
        let center = &plain.pixels[(32 * 64 + 32) * 4..(32 * 64 + 32) * 4 + 4];
        assert!(center[2] > 150 || center[0] > 200, "center {center:?}");
        let white = plain
            .pixels
            .chunks(4)
            .filter(|px| px[0] > 240 && px[1] > 240 && px[2] > 240)
            .count();
        assert!(white > 40, "the Z should stay white, got {white}");

        let counted = tray_icon(TrayMark::Count(12));
        assert!(red_pixels(&counted.pixels) > 50);
        let dot = tray_icon(TrayMark::Dot);
        assert!(red_pixels(&dot.pixels) > 20);
        assert!(red_pixels(&dot.pixels) < red_pixels(&counted.pixels));
    }

    #[test]
    fn overlay_is_the_badge_alone() {
        assert!(overlay_icon(TrayMark::None).is_none());
        let overlay = overlay_icon(TrayMark::Count(3)).unwrap();
        assert_eq!((overlay.width, overlay.height), (32, 32));
        assert!(red_pixels(&overlay.pixels) > 40);
        let corner = &overlay.pixels[0..4];
        assert_eq!(corner[3], 0, "the overlay outside the badge stays clear");
    }
}
