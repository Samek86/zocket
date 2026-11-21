//! The 0.74.3 icon set, generated at build time, and an offscreen check that
//! draws every icon with Slint's software renderer.

use std::path::Path;
use std::rc::Rc;

use slint::platform::software_renderer::{
    MinimalSoftwareWindow, PremultipliedRgbaColor, RepaintBufferType,
};
use slint::platform::{Platform, WindowAdapter};
use slint::ComponentHandle;

include!(concat!(env!("OUT_DIR"), "/icons.rs"));

#[cfg(test)]
pub fn exists(name: &str) -> bool {
    ICONS
        .iter()
        .any(|(icon, layers, _)| *icon == name && *layers > 0)
}

pub struct Rendered {
    pub name: &'static str,
    /// Pixels that differ from the white background.
    pub inked: usize,
    /// False for the few symbols that are white-only or drawn outside their
    /// viewBox in the 0.74.3 sprite; a browser shows nothing for those either.
    pub visible: bool,
    /// RGB, row-major, `size` x `size`.
    #[cfg_attr(not(test), allow(dead_code))]
    pub rgb: Vec<u8>,
}

struct Offscreen(Rc<MinimalSoftwareWindow>);

impl Platform for Offscreen {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        Ok(self.0.clone())
    }
}

/// Draws each icon at `size` x `size` physical pixels in `#2f343d` on white. Writes
/// `<dir>/<name>.png` when `dir` is given. Must run before any other window is
/// created in this process, because it installs the software platform.
pub fn render_all(dir: Option<&Path>, size: u32) -> Result<Vec<Rendered>, String> {
    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(Offscreen(window.clone())))
        .map_err(|err| format!("set_platform: {err}"))?;
    window.set_size(slint::PhysicalSize::new(size, size));
    let probe = crate::IconProbe::new().map_err(|err| err.to_string())?;
    probe.show().map_err(|err| err.to_string())?;
    if let Some(dir) = dir {
        std::fs::create_dir_all(dir).map_err(|err| err.to_string())?;
    }
    let mut out = Vec::new();
    for (name, _, visible) in ICONS {
        probe.set_name((*name).into());
        window.request_redraw();
        let pixels = (size * size) as usize;
        let mut buffer = vec![PremultipliedRgbaColor::default(); pixels];
        window.draw_if_needed(|renderer| {
            renderer.render(&mut buffer, size as usize);
        });
        let inked = buffer
            .iter()
            .filter(|p| p.red < 250 || p.green < 250 || p.blue < 250)
            .count();
        let rgb: Vec<u8> = buffer
            .iter()
            .flat_map(|p| [p.red, p.green, p.blue])
            .collect();
        if let Some(dir) = dir {
            write_png(&dir.join(format!("{name}.png")), size, &rgb)?;
        }
        out.push(Rendered {
            name,
            inked,
            visible: *visible,
            rgb,
        });
    }
    probe.hide().map_err(|err| err.to_string())?;
    Ok(out)
}

fn write_png(path: &Path, size: u32, rgb: &[u8]) -> Result<(), String> {
    let file = std::fs::File::create(path).map_err(|err| err.to_string())?;
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), size, size);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(|err| err.to_string())?;
    writer.write_image_data(rgb).map_err(|err| err.to_string())
}

/// Icon names written as literals in the UI and protocol sources: `name:` inside
/// an `Icon { … }` / `RcIcon { … }` element, and every `icon: "…"` field.
#[cfg(test)]
pub fn referenced(sources: &[&str]) -> Vec<String> {
    let mut names = Vec::new();
    for source in sources {
        for marker in ["Icon {", "icon: \"", "icon(\""] {
            let mut rest: &str = source;
            while let Some(at) = rest.find(marker) {
                let tail = &rest[at + marker.len()..];
                let literal = if marker == "Icon {" {
                    let end = tail.find('}').unwrap_or(tail.len());
                    let block = &tail[..end];
                    block
                        .find("name: \"")
                        .map(|start| &block[start + 7..])
                        .and_then(|value| value.find('"').map(|end| value[..end].to_string()))
                } else {
                    tail.find('"').map(|end| tail[..end].to_string())
                };
                if let Some(name) = literal {
                    if !name.is_empty() && !names.contains(&name) {
                        names.push(name);
                    }
                }
                rest = tail;
            }
        }
    }
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOURCES: &[&str] = &[
        include_str!("../ui/app.slint"),
        include_str!("../ui/account.slint"),
        include_str!("../ui/room.slint"),
        include_str!("../ui/sidebar.slint"),
        include_str!("../ui/widgets.slint"),
        include_str!("main.rs"),
        include_str!("view.rs"),
        include_str!("../../zocket-protocol/src/group.rs"),
    ];

    #[test]
    fn sprite_has_every_0743_symbol() {
        // 119 <symbol> elements, two ids (`sort`, `team`) defined twice.
        assert_eq!(ICONS.len(), 117);
        for (name, layers, _) in ICONS {
            assert!(*layers > 0, "icon {name} has no painted path");
        }
        let hidden: Vec<&str> = ICONS
            .iter()
            .filter(|icon| !icon.2)
            .map(|icon| icon.0)
            .collect();
        assert_eq!(
            hidden,
            [
                "checkmark-circled",
                "cross-circled",
                "file-document",
                "file-generic",
                "file-pdf",
                "file-sheets",
                "folder"
            ]
        );
    }

    #[test]
    fn toolbar_popover_and_header_icons_exist() {
        let mut names: Vec<&str> = crate::view::ICONS_USED.to_vec();
        for kind in ["c", "p", "d"] {
            let context = zocket_protocol::HeaderContext {
                otr_enabled: true,
                can_mail: true,
                can_prune: true,
                can_add_users: true,
            };
            names.extend(
                zocket_protocol::header_actions(kind, &context)
                    .iter()
                    .map(|a| a.icon),
            );
        }
        let missing: Vec<&&str> = names.iter().filter(|name| !exists(name)).collect();
        assert!(
            missing.is_empty(),
            "icons not in the 0.74.3 sprite: {missing:?}"
        );
    }

    #[test]
    fn every_referenced_icon_exists() {
        let names = referenced(SOURCES);
        assert!(names.len() >= 20, "found only {names:?}");
        let missing: Vec<&String> = names.iter().filter(|name| !exists(name)).collect();
        assert!(
            missing.is_empty(),
            "icons not in the 0.74.3 sprite: {missing:?}"
        );
    }

    include!(concat!(env!("OUT_DIR"), "/icon_svgs.rs"));

    /// The symbol drawn by resvg, aspect-fit and centered like `.rc-icon`.
    fn reference(doc: &str, size: u32) -> Vec<u8> {
        let doc = doc.replace("#010203", "#2f343d");
        let tree =
            resvg::usvg::Tree::from_str(&doc, &resvg::usvg::Options::default()).expect("parse");
        let view = tree.size();
        let scale = (size as f32 / view.width()).min(size as f32 / view.height());
        let dx = (size as f32 - view.width() * scale) / 2.0;
        let dy = (size as f32 - view.height() * scale) / 2.0;
        let mut pixmap = resvg::tiny_skia::Pixmap::new(size, size).expect("pixmap");
        pixmap.fill(resvg::tiny_skia::Color::WHITE);
        let transform = resvg::tiny_skia::Transform::from_row(scale, 0.0, 0.0, scale, dx, dy);
        resvg::render(&tree, transform, &mut pixmap.as_mut());
        pixmap
            .pixels()
            .iter()
            .flat_map(|p| {
                let c = p.demultiply();
                [c.red(), c.green(), c.blue()]
            })
            .collect()
    }

    /// Mean absolute channel difference, as a percentage of full scale.
    fn diff_percent(a: &[u8], b: &[u8]) -> f64 {
        let total: u64 = a
            .iter()
            .zip(b)
            .map(|(x, y)| (*x as i32 - *y as i32).unsigned_abs() as u64)
            .sum();
        total as f64 * 100.0 / (a.len() as f64 * 255.0)
    }

    /// One test, because the software platform can be installed once per process.
    #[test]
    fn every_icon_matches_the_sprite() {
        let size = 48;
        let rendered = render_all(None, size).expect("render");
        assert_eq!(rendered.len(), ICONS.len());
        let mut worst = Vec::new();
        for icon in &rendered {
            let doc = ICON_SVGS
                .iter()
                .find(|(name, _)| *name == icon.name)
                .expect("svg")
                .1;
            let expected = reference(doc, size);
            let ink = expected
                .chunks(3)
                .filter(|p| p.iter().any(|c| *c < 250))
                .count();
            assert_eq!(
                icon.visible,
                ink > 0,
                "icon {} visibility vs resvg ({ink} px)",
                icon.name
            );
            if ink > 0 {
                assert!(
                    icon.inked > 0,
                    "icon {} drew nothing, resvg drew {ink} px",
                    icon.name
                );
            }
            if let Ok(dir) = std::env::var("ZOCKET_ICON_DUMP") {
                let dir = std::path::Path::new(&dir);
                std::fs::create_dir_all(dir).expect("dump dir");
                write_png(
                    &dir.join(format!("{}.ours.png", icon.name)),
                    size,
                    &icon.rgb,
                )
                .expect("png");
                write_png(
                    &dir.join(format!("{}.resvg.png", icon.name)),
                    size,
                    &expected,
                )
                .expect("png");
            }
            let diff = diff_percent(&icon.rgb, &expected);
            worst.push((diff, icon.name));
        }
        worst.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap());
        eprintln!("worst icon diffs vs resvg: {:?}", &worst[..8]);
        assert!(
            worst[0].0 < 2.0,
            "icon differs from the sprite: {:?}",
            worst[0]
        );
    }
}
