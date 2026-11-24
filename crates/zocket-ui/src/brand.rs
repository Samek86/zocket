//! Server logos for the rail.
//!
//! Rocket.Chat serves the square mark from `/assets/favicon.svg` and the
//! generated `/assets/favicon_*` sizes, and also `/favicon.ico`, `/images/logo`
//! and `/assets/logo` as SVG, PNG or ICO. The first candidate that decodes wins.

use image::RgbaImage;

/// Tried in order. A square favicon comes before the wide wordmark.
pub const CANDIDATES: &[&str] = &[
    "/assets/favicon.svg",
    "/assets/favicon.png",
    "/assets/favicon_32.png",
    "/assets/favicon_48.png",
    "/assets/favicon_96.png",
    "/assets/favicon_128.png",
    "/assets/favicon_192.png",
    "/assets/favicon.ico",
    "/favicon.ico",
    "/images/logo.svg",
    "/images/logo.png",
    "/images/logo",
    "/assets/logo.svg",
    "/assets/logo.png",
    "/assets/logo",
];

/// Long edge of the bitmap handed to the 42px rail button. 42×4 covers a
/// high-DPI screen so the renderer is not left to nearest-sample a 16px icon.
const RAIL_EDGE: u32 = 168;

pub enum IconFile {
    Svg(Vec<u8>),
    Raster(RgbaImage),
}

pub fn decode_icon(content_type: &str, bytes: &[u8]) -> Option<IconFile> {
    if bytes.is_empty() {
        return None;
    }
    if is_svg(content_type, bytes) {
        return Some(IconFile::Svg(bytes.to_vec()));
    }
    let image = image::load_from_memory(bytes).ok()?.into_rgba8();
    if image.width() == 0 || image.height() == 0 {
        return None;
    }
    Some(IconFile::Raster(prepare_raster(image)))
}

pub fn prepare_raster(image: RgbaImage) -> RgbaImage {
    let long = image.width().max(image.height());
    if long == 0 || long == RAIL_EDGE {
        return image;
    }
    let scale = RAIL_EDGE as f32 / long as f32;
    crate::emoji::scale_rgba(
        &image,
        ((image.width() as f32) * scale).round().max(1.0) as u32,
        ((image.height() as f32) * scale).round().max(1.0) as u32,
    )
}

fn is_svg(content_type: &str, bytes: &[u8]) -> bool {
    if content_type.to_ascii_lowercase().contains("svg") {
        return true;
    }
    let head = bytes
        .iter()
        .position(|byte| !byte.is_ascii_whitespace())
        .unwrap_or(0);
    let sample = &bytes[head..bytes.len().min(head + 256)];
    let text = String::from_utf8_lossy(sample).to_ascii_lowercase();
    text.starts_with("<svg") || (text.starts_with("<?xml") && text.contains("<svg"))
}

/// What the rail draws for one server. A loaded logo replaces the monogram,
/// and the shortcut number exists only while Control is held.
pub struct RailFace {
    pub initials: String,
    pub has_favicon: bool,
    pub shortcut: String,
}

pub fn rail_face(
    title: &str,
    url: &str,
    has_favicon: bool,
    index: usize,
    ctrl_held: bool,
) -> RailFace {
    RailFace {
        initials: if has_favicon {
            String::new()
        } else {
            zocket_protocol::server_monogram(title, url)
        },
        has_favicon,
        shortcut: if ctrl_held && index < 8 {
            (index + 1).to_string()
        } else {
            String::new()
        },
    }
}

#[cfg(test)]
mod tests {
    use super::{decode_icon, rail_face, IconFile};

    #[test]
    fn first_decodable_candidate_wins_and_svg_is_kept() {
        let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 8 8"></svg>"#;
        match decode_icon("image/svg+xml", svg) {
            Some(IconFile::Svg(bytes)) => assert!(bytes.starts_with(b"<svg")),
            other => panic!("expected svg, got {}", other.is_some()),
        }
        let png = image::RgbaImage::from_pixel(4, 4, image::Rgba([10, 20, 30, 255]));
        let mut bytes = Vec::new();
        image::DynamicImage::ImageRgba8(png)
            .write_to(
                &mut std::io::Cursor::new(&mut bytes),
                image::ImageFormat::Png,
            )
            .unwrap();
        match decode_icon("image/png", &bytes) {
            Some(IconFile::Raster(image)) => {
                assert_eq!(image.width().max(image.height()), 168);
            }
            Some(IconFile::Svg(_)) => panic!("png decoded as svg"),
            None => panic!("png did not decode"),
        }
        assert!(decode_icon("application/octet-stream", b"not an image").is_none());
    }

    #[test]
    fn favicon_hides_initials_and_the_shortcut_waits_for_ctrl() {
        let marked = rail_face("Example", "https://chat.example.com", true, 0, false);
        assert!(marked.has_favicon);
        assert!(marked.initials.is_empty());
        assert!(marked.shortcut.is_empty());
        let plain = rail_face("Example", "https://chat.example.com", false, 1, false);
        assert!(!plain.has_favicon);
        assert_eq!(plain.initials, "E");
        assert!(plain.initials.chars().count() <= 2);
        assert!(plain.shortcut.is_empty());
        let held = rail_face("Example", "https://chat.example.com", false, 1, true);
        assert_eq!(held.shortcut, "2");
        let ninth = rail_face("Example", "https://chat.example.com", false, 8, true);
        assert!(ninth.shortcut.is_empty());
    }
}
