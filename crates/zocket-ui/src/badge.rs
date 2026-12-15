//! Tray icon, the Windows taskbar overlay, and the favicon unread badge.
//!
//! The mark is the blue speech bubble from `icons/zet-app-256.png` (the same logo as the
//! window icon). The corner badge follows Electron 2.17.11: a count, `9+`, or
//! a dot.
//!
//! On Windows the taskbar button is the window icon, and
//! `ITaskbarList3::SetOverlayIcon` composites one extra image on its
//! bottom-right. That image is only the badge, at the small-icon size (16px
//! at 96 DPI, scaled with the window). The window icon stays the plain logo
//! there. Painting the favicon into it as well stacks a second badge on the
//! same button, and a bitmap larger than the small icon is clipped over the
//! first one. Other platforms have no overlay, so the window icon keeps the
//! `unread.js` favicon (`Favico`, position `up`, animation `none`).
//!
//! The tray icon is independent and still carries its own badge.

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

/// Small-icon edge at 96 DPI. `ITaskbarList3::SetOverlayIcon` places a bitmap
/// of this size (scaled by `dpi / 96`) in the taskbar button's bottom-right.
pub const OVERLAY_BASE_PX: u32 = 16;

/// `SM_CXSMICON` at `dpi`. `0` is treated as 96. The result is never below
/// [`OVERLAY_BASE_PX`], which is the bitmap the glyph was drawn for.
pub fn overlay_side(dpi: u32) -> u32 {
    let dpi = if dpi == 0 { 96 } else { dpi.min(960) };
    ((OVERLAY_BASE_PX * dpi) / 96).max(OVERLAY_BASE_PX)
}

/// Badge-only icon for the taskbar overlay at 96 DPI. `None` clears it.
pub fn overlay_icon(mark: TrayMark) -> Option<RgbaIcon> {
    overlay_icon_px(mark, overlay_side(96))
}

/// Same badge, drawn at `px` so a higher DPI stays sharp instead of scaling
/// a 16px bitmap up. `None` clears the overlay.
pub fn overlay_icon_px(mark: TrayMark, px: u32) -> Option<RgbaIcon> {
    let px = px.max(OVERLAY_BASE_PX);
    let mut icon = RgbaImage::new(px, px);
    let (cx, cy, radius) = badge_geometry(px);
    match mark {
        TrayMark::None => return None,
        TrayMark::Dot => fill_circle(&mut icon, cx, cy, dot_radius(radius), RED),
        TrayMark::Count(_) => {
            let text = mark.glyph();
            fill_circle(&mut icon, cx, cy, radius, RED);
            draw_text_scaled(&mut icon, text, cx, cy, text_scale(text, radius, px));
        }
    }
    Some(RgbaIcon {
        width: px,
        height: px,
        pixels: icon.into_raw(),
    })
}

/// Windows shows this window icon on the taskbar button and then composites
/// the overlay. The favicon badge stays off that icon. Other desktops have no
/// overlay, so they keep the favicon.
pub fn paints_favicon_on_window_icon(os_windows: bool) -> bool {
    !os_windows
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

/// One disk, inset so the overlay's outer pixel is clear. Windows clips the
/// edge of a taskbar overlay; a circle that touches the bitmap reads as cut off.
fn badge_geometry(px: u32) -> (i32, i32, i32) {
    let px_i = px as i32;
    let margin = (px_i / 16).max(1);
    let cx = px_i / 2;
    let radius = (cx - margin).min(px_i - 1 - margin - cx).max(1);
    (cx, cx, radius)
}

fn dot_radius(count_radius: i32) -> i32 {
    (count_radius * 2 / 3).max(2)
}

/// Integer scale of the 5×7 glyphs. Starts from the DPI bucket and shrinks
/// until `9+` still sits inside the disk.
fn text_scale(text: &str, radius: i32, px: u32) -> i32 {
    let cols = text.chars().count() as i32 * 6 - 1;
    if cols <= 0 || radius <= 0 {
        return 1;
    }
    let rows = 7i32;
    let mut scale = ((px as i32 + 8) / 16).max(1);
    let limit = radius * 2 - 2;
    while scale > 1 && (cols * scale > limit || rows * scale > limit) {
        scale -= 1;
    }
    scale
}

/// 5×7 glyphs, centered on `(cx, cy)`.
fn draw_text(icon: &mut RgbaImage, text: &str, cx: i32, cy: i32) {
    draw_text_scaled(icon, text, cx, cy, 1);
}

fn draw_text_scaled(icon: &mut RgbaImage, text: &str, cx: i32, cy: i32, scale: i32) {
    if scale <= 0 {
        return;
    }
    let glyphs: Vec<[u8; 7]> = text.chars().map(glyph).collect();
    if glyphs.is_empty() {
        return;
    }
    let cols = glyphs.len() as i32 * 6 - 1;
    let rows = 7i32;
    let origin_x = cx - cols * scale / 2;
    let origin_y = cy - rows * scale / 2;
    let (width, height) = icon.dimensions();
    for (index, bits_rows) in glyphs.iter().enumerate() {
        let glyph_x = origin_x + index as i32 * 6 * scale;
        for (row, bits) in bits_rows.iter().enumerate() {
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
    use super::{
        badge_geometry, dot_radius, glyph, overlay_icon, overlay_icon_px, overlay_side,
        paints_favicon_on_window_icon, text_scale, tray_icon, window_icon, OVERLAY_BASE_PX,
    };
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
        // One disk, in the corner the tray icon reserves. A second badge
        // (favicon at the top, or another circle) would light a pixel above it.
        let mut corner_red = 0usize;
        for y in 0..64u32 {
            for x in 0..64u32 {
                let i = ((y * 64 + x) * 4) as usize;
                let px = &counted.pixels[i..i + 4];
                if px[0] > 180 && px[1] < 80 && px[2] < 80 && px[3] > 200 {
                    assert!(
                        x >= 34 && y >= 34,
                        "tray badge should be the one corner disk, pixel at {x},{y}"
                    );
                    corner_red += 1;
                }
            }
        }
        assert!(corner_red > 50);
    }

    #[test]
    fn windows_taskbar_keeps_the_favicon_off_the_window_icon() {
        assert!(!paints_favicon_on_window_icon(true));
        assert!(paints_favicon_on_window_icon(false));
    }

    #[test]
    fn overlay_side_follows_the_small_icon_dpi_scale() {
        assert_eq!(OVERLAY_BASE_PX, 16);
        assert_eq!(overlay_side(0), 16);
        assert_eq!(overlay_side(96), 16);
        assert_eq!(overlay_side(120), 20);
        assert_eq!(overlay_side(144), 24);
        assert_eq!(overlay_side(192), 32);
    }

    fn is_red(px: &[u8]) -> bool {
        px[0] > 180 && px[1] < 80 && px[2] < 80 && px[3] > 200
    }

    fn is_white(px: &[u8]) -> bool {
        px[0] > 240 && px[1] > 240 && px[2] > 240 && px[3] > 200
    }

    fn glyph_bits(text: &str) -> usize {
        text.chars()
            .map(|ch| {
                glyph(ch)
                    .iter()
                    .map(|row| row.count_ones() as usize)
                    .sum::<usize>()
            })
            .sum()
    }

    /// Red pixels form one disk near the middle, not a second badge in a corner.
    fn assert_one_disk(icon: &super::RgbaIcon, radius: i32) {
        assert_eq!(icon.width, icon.height);
        let side = icon.width;
        let (cx, cy, _) = badge_geometry(side);
        let mut red = 0usize;
        let mut min_x = side;
        let mut min_y = side;
        let mut max_x = 0u32;
        let mut max_y = 0u32;
        let mut seen = vec![false; (side * side) as usize];
        for y in 0..side {
            for x in 0..side {
                let i = ((y * side + x) * 4) as usize;
                let px = &icon.pixels[i..i + 4];
                if is_red(px) || is_white(px) {
                    // The counter of a digit is red surrounded by white. That
                    // hole is part of the same badge, so the component is the
                    // disk and the glyphs together.
                    seen[(y * side + x) as usize] = true;
                }
                if is_red(px) {
                    red += 1;
                    min_x = min_x.min(x);
                    min_y = min_y.min(y);
                    max_x = max_x.max(x);
                    max_y = max_y.max(y);
                    let dx = x as i32 - cx;
                    let dy = y as i32 - cy;
                    assert!(
                        dx * dx + dy * dy <= radius * radius,
                        "red pixel outside the one disk at {x},{y}"
                    );
                } else if is_white(px) {
                    let dx = x as i32 - cx;
                    let dy = y as i32 - cy;
                    assert!(
                        dx * dx + dy * dy <= radius * radius,
                        "digit pixel outside the disk at {x},{y}"
                    );
                }
            }
        }
        assert!(red > 0, "the badge disk is missing");
        let corners = [
            &icon.pixels[0..4],
            &icon.pixels[((side - 1) * 4) as usize..][..4],
            &icon.pixels[(((side - 1) * side) * 4) as usize..][..4],
            &icon.pixels[(((side * side) - 1) * 4) as usize..][..4],
        ];
        for corner in corners {
            assert_eq!(corner[3], 0, "overlay corners stay clear, got {corner:?}");
        }
        let span_x = max_x - min_x;
        let span_y = max_y - min_y;
        assert!(
            (span_x as i32 - span_y as i32).abs() <= 1,
            "disk {span_x}x{span_y}"
        );
        let mid_x = (min_x + max_x) as i32 / 2;
        let mid_y = (min_y + max_y) as i32 / 2;
        assert!(
            (mid_x - cx).abs() <= 1 && (mid_y - cy).abs() <= 1,
            "disk center ({mid_x},{mid_y}) is not the icon center ({cx},{cy})"
        );
        // One 4-connected component. A second circle, even overlapping, adds
        // another component when it does not share an edge with the first.
        let mut components = 0usize;
        let mut stack = Vec::new();
        for index in 0..seen.len() {
            if !seen[index] {
                continue;
            }
            components += 1;
            seen[index] = false;
            stack.push(index);
            while let Some(current) = stack.pop() {
                let x = current as u32 % side;
                let y = current as u32 / side;
                for (nx, ny) in [
                    (x.wrapping_sub(1), y),
                    (x + 1, y),
                    (x, y.wrapping_sub(1)),
                    (x, y + 1),
                ] {
                    if nx >= side || ny >= side {
                        continue;
                    }
                    let next = (ny * side + nx) as usize;
                    if seen[next] {
                        seen[next] = false;
                        stack.push(next);
                    }
                }
            }
        }
        assert_eq!(components, 1, "the overlay should be a single badge");
    }

    fn assert_glyph_once(icon: &super::RgbaIcon, text: &str) {
        let scale = text_scale(text, badge_geometry(icon.width).2, icon.width);
        let white = icon.pixels.chunks(4).filter(|px| is_white(px)).count();
        let bits = glyph_bits(text);
        assert_eq!(
            white,
            bits * (scale as usize) * (scale as usize),
            "{text:?} should be drawn once at scale {scale}, not stacked"
        );
    }

    fn save_badge(name: &str, icon: &super::RgbaIcon) {
        let dir = std::path::Path::new("/opt/cursor/artifacts");
        if std::fs::create_dir_all(dir).is_err() {
            return;
        }
        let image = image::RgbaImage::from_raw(icon.width, icon.height, icon.pixels.clone())
            .expect("rgba buffer");
        let path = dir.join(name);
        image
            .save(&path)
            .unwrap_or_else(|err| panic!("save {}: {err}", path.display()));
        let factor = 8u32;
        let mut big = image::RgbaImage::new(icon.width * factor, icon.height * factor);
        for y in 0..icon.height {
            for x in 0..icon.width {
                let i = ((y * icon.width + x) * 4) as usize;
                let px = image::Rgba([
                    icon.pixels[i],
                    icon.pixels[i + 1],
                    icon.pixels[i + 2],
                    icon.pixels[i + 3],
                ]);
                for dy in 0..factor {
                    for dx in 0..factor {
                        big.put_pixel(x * factor + dx, y * factor + dy, px);
                    }
                }
            }
        }
        let preview = dir.join(name.replace(".png", "-8x.png"));
        big.save(&preview)
            .unwrap_or_else(|err| panic!("save {}: {err}", preview.display()));
    }

    #[test]
    fn overlay_is_one_16px_badge_for_the_digits_and_the_dot() {
        assert!(overlay_icon(TrayMark::None).is_none());
        let (cx, cy, radius) = badge_geometry(OVERLAY_BASE_PX);
        assert_eq!((cx, cy), (8, 8));
        assert_eq!(radius, 6);

        let one = overlay_icon(TrayMark::Count(1)).unwrap();
        let nine = overlay_icon(TrayMark::Count(9)).unwrap();
        // Above nine, Electron's tray glyph is `9+` (`notification-plus-9`).
        // `99+` does not fit a 16px overlay without clipping, so 99 is that
        // one capped badge.
        let ninety_nine = overlay_icon(TrayMark::Count(99)).unwrap();
        let dot = overlay_icon(TrayMark::Dot).unwrap();
        for icon in [&one, &nine, &ninety_nine, &dot] {
            assert_eq!((icon.width, icon.height), (16, 16));
            let blue = icon
                .pixels
                .chunks(4)
                .filter(|px| px[2] > 150 && px[0] < 100 && px[3] > 200)
                .count();
            assert_eq!(blue, 0, "the overlay is the badge, not the app icon");
        }
        assert_one_disk(&one, radius);
        assert_one_disk(&nine, radius);
        assert_one_disk(&ninety_nine, radius);
        assert_glyph_once(&one, "1");
        assert_glyph_once(&nine, "9");
        assert_glyph_once(&ninety_nine, "9+");
        assert_ne!(one.pixels, nine.pixels);
        assert_ne!(nine.pixels, ninety_nine.pixels);
        let nine_white = nine.pixels.chunks(4).filter(|px| is_white(px)).count();
        let plus_white = ninety_nine
            .pixels
            .chunks(4)
            .filter(|px| is_white(px))
            .count();
        assert!(plus_white > nine_white, "9+ adds the plus");

        assert_one_disk(&dot, dot_radius(radius));
        assert_eq!(
            dot.pixels.chunks(4).filter(|px| is_white(px)).count(),
            0,
            "a mention dot has no digits"
        );
        assert!(red_pixels(&dot.pixels) < red_pixels(&nine.pixels));
        // Inside the count disk, outside the dot: still clear. A second
        // circle behind the dot would paint this pixel red.
        let outside_dot =
            ((cy as u32) * dot.width + (cx as u32 + dot_radius(radius) as u32 + 1)) * 4;
        assert_eq!(dot.pixels[outside_dot as usize + 3], 0);

        let hidpi = overlay_icon_px(TrayMark::Count(9), overlay_side(192)).unwrap();
        assert_eq!((hidpi.width, hidpi.height), (32, 32));
        let (_, _, hidpi_radius) = badge_geometry(32);
        assert_one_disk(&hidpi, hidpi_radius);
        assert_glyph_once(&hidpi, "9");
        assert!(text_scale("9", hidpi_radius, 32) > 1);

        save_badge("badge-overlay-1.png", &one);
        save_badge("badge-overlay-9.png", &nine);
        save_badge("badge-overlay-99.png", &ninety_nine);
        save_badge("badge-overlay-dot.png", &dot);
        save_badge("badge-overlay-9-192dpi.png", &hidpi);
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
