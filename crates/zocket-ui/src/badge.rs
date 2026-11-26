//! Tray icon, the Windows taskbar overlay, and the favicon unread badge.
//!
//! The mark is the bold Z from `icons/zet-app-256.png` (the same logo as the
//! window icon). The corner badge follows Electron 2.17.11: a count, `9+`, or
//! a dot. The overlay is only the badge, which is what
//! `ITaskbarList3::SetOverlayIcon` draws on the taskbar button.
//!
//! The window icon is what `client/startup/unread.js` does to the favicon.
//! `Favico` (`packages/rocketchat-favico`, position `up`, animation `none`,
//! type `circle`) paints the session text on the top of the icon.

use std::sync::OnceLock;

use image::RgbaImage;
use zocket_protocol::{SessionUnread, TrayMark};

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

/// Window icon with the `unread.js` favicon badge, or the plain logo when
/// `Session.unread` is `''`.
pub fn window_icon(unread: SessionUnread) -> RgbaIcon {
    let mut icon = source_logo();
    if let Some([red, green, blue]) = unread.badge_rgb() {
        let shrink = matches!(unread, SessionUnread::Count(count) if count > 99);
        paint_favico(&mut icon, &unread.text(), [red, green, blue, 0xff], shrink);
    }
    RgbaIcon {
        width: icon.width(),
        height: icon.height(),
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

fn source_logo() -> RgbaImage {
    LOGO_IMAGE
        .get_or_init(|| {
            image::load_from_memory(LOGO)
                .map(|image| image.to_rgba8())
                .unwrap_or_else(|_| fallback_logo())
        })
        .clone()
}

/// Favico's `animation.types.none` box after `position: 'up'` shifts `y`.
/// One character stays a circle. Two or more widen into the pill Favico draws
/// when `len >= 2`.
struct FavicoBox {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    circle: bool,
}

fn favico_box(width: u32, height: u32, text: &str) -> FavicoBox {
    let width = width as f32;
    let height = height as f32;
    let mut x = 0.4 * width;
    let y = 0.0;
    let mut badge_w = 0.6 * width;
    let badge_h = 0.6 * height;
    let len = text.chars().count();
    if len == 2 {
        x -= badge_w * 0.4;
        badge_w *= 1.4;
    } else if len >= 3 {
        x -= badge_w * 0.65;
        badge_w *= 1.65;
    }
    FavicoBox {
        x,
        y,
        w: badge_w,
        h: badge_h,
        circle: len <= 1,
    }
}

fn paint_favico(icon: &mut RgbaImage, text: &str, color: [u8; 4], shrink: bool) {
    if text.is_empty() {
        return;
    }
    let (width, height) = icon.dimensions();
    let badge = favico_box(width, height, text);
    for y in 0..height {
        for x in 0..width {
            if favico_covers(x, y, &badge) {
                icon.put_pixel(x, y, image::Rgba(color));
            }
        }
    }
    draw_label(icon, text, &badge, shrink);
}

fn favico_covers(x: u32, y: u32, badge: &FavicoBox) -> bool {
    let px = x as f32 + 0.5;
    let py = y as f32 + 0.5;
    if badge.circle {
        let cx = badge.x + badge.w / 2.0;
        let cy = badge.y + badge.h / 2.0;
        let radius = badge.h / 2.0;
        let dx = px - cx;
        let dy = py - cy;
        return dx * dx + dy * dy <= radius * radius;
    }
    let radius = badge.h / 2.0;
    if badge.w <= 0.0 || badge.h <= 0.0 {
        return false;
    }
    let left = badge.x + radius;
    let right = badge.x + badge.w - radius;
    let cy = badge.y + radius;
    if px >= left && px <= right {
        py >= badge.y && py <= badge.y + badge.h
    } else {
        let ax = if px < left { left } else { right };
        let dx = px - ax;
        let dy = py - cy;
        dx * dx + dy * dy <= radius * radius
    }
}

fn draw_label(icon: &mut RgbaImage, text: &str, badge: &FavicoBox, shrink: bool) {
    let glyphs: Vec<[u8; 7]> = text.chars().map(glyph).collect();
    if glyphs.is_empty() {
        return;
    }
    let cols = glyphs.len() as i32 * 6 - 1;
    let rows = 7i32;
    let height_ratio = if shrink { 0.42 } else { 0.50 };
    let by_height = ((badge.h * height_ratio) / rows as f32).floor() as i32;
    let by_width = ((badge.w * 0.9) / cols as f32).floor() as i32;
    let scale = by_height.min(by_width).max(1);
    let pixel_w = cols * scale;
    let pixel_h = rows * scale;
    let origin_x = (badge.x + (badge.w - pixel_w as f32) / 2.0).round() as i32;
    let origin_y = (badge.y + (badge.h - pixel_h as f32) / 2.0).round() as i32;
    let (width, height) = icon.dimensions();
    for (index, rows_bits) in glyphs.iter().enumerate() {
        let glyph_x = origin_x + index as i32 * 6 * scale;
        for (row, bits) in rows_bits.iter().enumerate() {
            for col in 0..5 {
                if bits & (1 << (4 - col)) == 0 {
                    continue;
                }
                let px0 = glyph_x + col * scale;
                let py0 = origin_y + row as i32 * scale;
                for dy in 0..scale {
                    for dx in 0..scale {
                        let px = px0 + dx;
                        let py = py0 + dy;
                        if px >= 0 && py >= 0 && (px as u32) < width && (py as u32) < height {
                            icon.put_pixel(px as u32, py as u32, image::Rgba(WHITE));
                        }
                    }
                }
            }
        }
    }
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
    use super::{overlay_icon, tray_icon, window_icon};
    use zocket_protocol::{SessionUnread, TrayMark};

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

    fn exact(pixels: &[u8], rgb: [u8; 3]) -> usize {
        pixels
            .chunks(4)
            .filter(|px| px[0] == rgb[0] && px[1] == rgb[1] && px[2] == rgb[2] && px[3] == 255)
            .count()
    }

    #[test]
    fn window_icon_follows_favico_color_and_sits_at_the_top() {
        let plain = window_icon(SessionUnread::Clear);
        let red = [0xac, 0x1b, 0x1b];
        let green = [0x3d, 0x8a, 0x3a];
        assert_eq!(exact(&plain.pixels, red), 0);
        assert_eq!(exact(&plain.pixels, green), 0);

        let counted = window_icon(SessionUnread::Count(4));
        assert_eq!((counted.width, counted.height), (plain.width, plain.height));
        assert!(
            exact(&counted.pixels, red) > 40,
            "a number is the red favicon badge"
        );
        assert_eq!(exact(&counted.pixels, green), 0);
        // Above the glyph, still inside the circle. position `up` puts that
        // circle in the top of the icon (center at 30% of the height).
        let x = (0.70 * plain.width as f32) as u32;
        let y = (0.08 * plain.height as f32) as u32;
        let pixel = &counted.pixels[((y * counted.width + x) * 4) as usize..][..4];
        assert_eq!(pixel, &[red[0], red[1], red[2], 255]);
        let bottom_at = ((counted.height - 1) * counted.width * 4) as usize;
        let bottom = &counted.pixels[bottom_at..bottom_at + 4];
        assert_ne!(&bottom[..3], &red);

        let dot = window_icon(SessionUnread::Dot);
        assert!(
            exact(&dot.pixels, green) > 40,
            "a dot is the green favicon badge"
        );
        assert_eq!(exact(&dot.pixels, red), 0);
        let dot_pixel = &dot.pixels[((y * dot.width + x) * 4) as usize..][..4];
        assert_eq!(dot_pixel, &[green[0], green[1], green[2], 255]);

        let overflow = window_icon(SessionUnread::Overflow);
        assert!(
            exact(&overflow.pixels, green) > exact(&dot.pixels, green),
            "999+ widens into Favico's pill"
        );
        assert_eq!(exact(&overflow.pixels, red), 0);
    }
}
