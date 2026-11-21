//! QR for the otpauth URL returned by `2fa:enable`.
//!
//! `accountSecurity.js` draws it with yaqrcode at `{ size: 200 }`.

use qrcode::{Color, QrCode};
use slint::{Image, Rgba8Pixel, SharedPixelBuffer};

const TARGET: usize = 200;
const QUIET: usize = 4;

pub fn qr_image(data: &str) -> Image {
    let Some(grid) = render(data) else {
        return blank();
    };
    let px = (grid.modules + QUIET * 2) * grid.scale;
    let mut buffer = SharedPixelBuffer::<Rgba8Pixel>::new(px as u32, px as u32);
    let pixels = buffer.make_mut_slice();
    for y in 0..px {
        for x in 0..px {
            let module_x = x / grid.scale;
            let module_y = y / grid.scale;
            let dark = module_x >= QUIET
                && module_y >= QUIET
                && module_x < QUIET + grid.modules
                && module_y < QUIET + grid.modules
                && grid.dark[(module_y - QUIET) * grid.modules + (module_x - QUIET)];
            let channel = if dark { 0 } else { 255 };
            pixels[y * px + x] = Rgba8Pixel {
                r: channel,
                g: channel,
                b: channel,
                a: 255,
            };
        }
    }
    Image::from_rgba8(buffer)
}

struct Grid {
    modules: usize,
    scale: usize,
    dark: Vec<bool>,
}

fn render(data: &str) -> Option<Grid> {
    if data.is_empty() {
        return None;
    }
    let code = QrCode::new(data.as_bytes()).ok()?;
    let modules = code.width();
    if modules == 0 {
        return None;
    }
    let side = modules + QUIET * 2;
    let scale = (TARGET / side).max(1);
    let mut dark = vec![false; modules * modules];
    for y in 0..modules {
        for x in 0..modules {
            dark[y * modules + x] = code[(x, y)] == Color::Dark;
        }
    }
    Some(Grid {
        modules,
        scale,
        dark,
    })
}

fn blank() -> Image {
    let mut buffer = SharedPixelBuffer::<Rgba8Pixel>::new(1, 1);
    buffer.make_mut_slice()[0] = Rgba8Pixel {
        r: 255,
        g: 255,
        b: 255,
        a: 255,
    };
    Image::from_rgba8(buffer)
}

#[cfg(test)]
mod tests {
    use super::render;

    #[test]
    fn otpauth_url_fits_the_200px_code_the_page_draws() {
        let grid = render("otpauth://totp/Rocket.Chat:ada?secret=JBSWY3DPEHPK3PXP").unwrap();
        assert!(grid.modules >= 21);
        assert!((grid.modules + 8) * grid.scale <= 200);
        assert!(grid.dark.iter().any(|module| *module));
        assert!(grid.dark.iter().any(|module| !*module));
    }

    #[test]
    fn empty_url_is_not_a_code() {
        assert!(render("").is_none());
    }
}
