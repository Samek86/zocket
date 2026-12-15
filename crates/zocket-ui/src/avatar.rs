//! Avatars as `/avatar/:name` draws them at 0.74.3 (server/startup/avatar.js):
//! without an uploaded picture, a square in `getAvatarColor(name)` with the first
//! ASCII letter or digit of the name. zocket draws that square natively and only
//! downloads pictures that are not the generated SVG.

const COLORS: [&str; 18] = [
    "#F44336", "#E91E63", "#9C27B0", "#673AB7", "#3F51B5", "#2196F3", "#03A9F4", "#00BCD4",
    "#009688", "#4CAF50", "#8BC34A", "#CDDC39", "#FFC107", "#FF9800", "#FF5722", "#795548",
    "#9E9E9E", "#607D8B",
];

/// `RocketChat.getAvatarColor`: indexed by the name's length in UTF-16 units.
pub fn color(name: &str) -> slint::Color {
    let index = name.encode_utf16().count() % COLORS.len();
    let hex = &COLORS[index][1..];
    let value = u32::from_str_radix(hex, 16).unwrap_or(0);
    slint::Color::from_rgb_u8((value >> 16) as u8, (value >> 8) as u8, value as u8)
}

/// `username.replace(/[^A-Za-z0-9]/g, '').substr(0, 1).toUpperCase()`.
pub fn letter(name: &str) -> String {
    name.chars()
        .find(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_uppercase().to_string())
        .unwrap_or_default()
}

/// Room avatars are requested as `/avatar/@<room name>`; the `@` counts for the color.
pub fn room_key(name: &str) -> String {
    format!("@{name}")
}

pub fn data(key: &str, image: Option<&slint::Image>) -> crate::AvatarData {
    crate::AvatarData {
        color: color(key),
        letter: letter(key.trim_start_matches('@')).into(),
        has_image: image.is_some(),
        image: image.cloned().unwrap_or_default(),
    }
}

/// Decodes a downloaded avatar off the UI thread. The generated SVG returns
/// `None`: the native square is the same picture.
///
/// `long_px` caps the long side. The picture is never scaled up: an earlier
/// version Lanczos-upscaled small avatars to 240px, and the renderer then
/// bilinear-downscaled that to the 36px message avatar, which aliased
/// visibly next to the web client's high-quality downscale. Keeping the
/// source size (capped at `long_px`, a Lanczos downscale) leaves the
/// renderer a short, smooth step. The cap is 72px, twice the 36px message
/// avatar: femtovg only bilinear-samples, so handing it a 160px bitmap to
/// draw at 27px in the sidebar aliased visibly next to the web client's
/// high-quality downscale. Pre-scaling with Lanczos to near display size
/// keeps edges smooth; the 120px user-info avatar upscales a little, which
/// reads as soft, not rough.
pub fn decode(
    content_type: &str,
    bytes: &[u8],
) -> Option<slint::SharedPixelBuffer<slint::Rgba8Pixel>> {
    decode_for(content_type, bytes, 72)
}

pub fn decode_for(
    content_type: &str,
    bytes: &[u8],
    long_px: u32,
) -> Option<slint::SharedPixelBuffer<slint::Rgba8Pixel>> {
    if content_type.contains("svg") || bytes.starts_with(b"<svg") {
        return None;
    }
    let image = image::load_from_memory(bytes).ok()?.into_rgba8();
    let (width, height) = image.dimensions();
    if width == 0 || height == 0 {
        return None;
    }
    let long = width.max(height);
    let target = long_px.clamp(1, 512);
    let image = if long > target {
        let scale = target as f32 / long as f32;
        let next_w = ((width as f32) * scale).round().max(1.0) as u32;
        let next_h = ((height as f32) * scale).round().max(1.0) as u32;
        crate::emoji::scale_rgba(&image, next_w, next_h)
    } else {
        image
    };
    let (width, height) = image.dimensions();
    Some(slint::SharedPixelBuffer::clone_from_slice(
        image.as_raw(),
        width,
        height,
    ))
}

#[cfg(test)]
mod tests {
    use super::{color, decode_for, letter, room_key};

    #[test]
    fn colors_and_letters_match_the_server() {
        // Checked against /avatar/sato, /avatar/yamada and /avatar/@zocket on the dev server.
        assert_eq!(color("sato"), slint::Color::from_rgb_u8(0x3f, 0x51, 0xb5));
        assert_eq!(color("yamada"), slint::Color::from_rgb_u8(0x03, 0xa9, 0xf4));
        assert_eq!(
            color(&room_key("zocket")),
            slint::Color::from_rgb_u8(0x00, 0xbc, 0xd4)
        );
        assert_eq!(letter("sato"), "S");
        assert_eq!(letter("開発チーム"), "");
        assert_eq!(letter("archive-2025"), "A");
    }

    #[test]
    fn avatars_keep_source_size_and_cap_the_long_side() {
        // Never upscale: the renderer downscaling an upscaled bitmap aliased.
        let decoded = decode_for("image/png", &png(16, 16), 160).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (16, 16));
        let native = decode_for("image/png", &png(200, 100), 72).unwrap();
        assert_eq!((native.width(), native.height()), (72, 36));
        let exact = decode_for("image/png", &png(64, 64), 72).unwrap();
        assert_eq!((exact.width(), exact.height()), (64, 64));
    }

    fn png(width: u32, height: u32) -> Vec<u8> {
        let pixels = vec![255u8; (width * height * 4) as usize];
        let mut bytes = Vec::new();
        image::ImageEncoder::write_image(
            image::codecs::png::PngEncoder::new(&mut bytes),
            &pixels,
            width,
            height,
            image::ExtendedColorType::Rgba8,
        )
        .unwrap();
        bytes
    }
}
