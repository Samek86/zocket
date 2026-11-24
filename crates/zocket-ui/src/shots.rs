//! Synthetic screenshots of the emoji grid and the directory users table.
//! Fake names only.

use std::rc::Rc;

use slint::platform::software_renderer::{MinimalSoftwareWindow, PremultipliedRgbaColor};
use slint::{ComponentHandle, ModelRc, VecModel};

use crate::{
    avatar, emoji, i18n, DirectoryRow, DirectoryShot, EmojiCell, EmojiShot, EmojiTab, Theme, T,
};

fn model<T: Clone + 'static>(items: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(items))
}

fn draw(
    window: &Rc<MinimalSoftwareWindow>,
    ui: &impl ComponentHandle,
    w: u32,
    h: u32,
) -> image::RgbaImage {
    window.set_size(slint::PhysicalSize::new(w, h));
    ui.show().expect("show");
    window.set_size(slint::PhysicalSize::new(w, h));
    slint::platform::update_timers_and_animations();
    let mut buffer = vec![PremultipliedRgbaColor::default(); (w * h) as usize];
    for _ in 0..3 {
        window.request_redraw();
        ui.window().request_redraw();
        window.draw_if_needed(|renderer| {
            renderer.render(&mut buffer, w as usize);
        });
    }
    let mut image = image::RgbaImage::new(w, h);
    for (index, pixel) in buffer.iter().enumerate() {
        let x = (index as u32) % w;
        let y = (index as u32) / w;
        image.put_pixel(x, y, straight(*pixel));
    }
    image
}

fn straight(pixel: PremultipliedRgbaColor) -> image::Rgba<u8> {
    if pixel.alpha == 0 {
        return image::Rgba([0, 0, 0, 0]);
    }
    let alpha = pixel.alpha as u16;
    image::Rgba([
        ((pixel.red as u16 * 255) / alpha) as u8,
        ((pixel.green as u16 * 255) / alpha) as u8,
        ((pixel.blue as u16 * 255) / alpha) as u8,
        pixel.alpha,
    ])
}

fn wire_directory(ui: &DirectoryShot) {
    let font = crate::fonts::install();
    ui.global::<Theme>().set_font(font.into());
    ui.global::<T>()
        .on_lookup(|key, lang| i18n::t(&lang, &key).into());
    ui.global::<T>().set_lang("ja".into());
}

#[test]
fn emoji_grid_uses_nine_columns() {
    let window = crate::offscreen::software_window();
    let ui = EmojiShot::new().expect("emoji shot");
    assert!(
        (ui.get_x0() - 0.0).abs() < 0.1,
        "index 0 column {}",
        ui.get_x0()
    );
    assert!(
        (ui.get_x1() - 34.0).abs() < 0.1,
        "index 1 must leave column 0, x={}",
        ui.get_x1()
    );
    assert!(
        (ui.get_x8() - 8.0 * 34.0).abs() < 0.1,
        "index 8 x={}",
        ui.get_x8()
    );
    assert!((ui.get_y0() - 0.0).abs() < 0.1);
    assert!(
        (ui.get_y8() - 0.0).abs() < 0.1,
        "index 8 stays on the first row, y={}",
        ui.get_y8()
    );
    assert!(
        (ui.get_x9() - 0.0).abs() < 0.1 && (ui.get_y9() - 32.0).abs() < 0.1,
        "index 9 should wrap, x={} y={}",
        ui.get_x9(),
        ui.get_y9()
    );
    for index in 1..9 {
        let x = match index {
            1 => ui.get_x1(),
            8 => ui.get_x8(),
            _ => continue,
        };
        assert!(x > 1.0, "index {index} stacked at x=0");
    }

    let cells = emoji::cells_for_category("people", 0, &[])
        .into_iter()
        .take(18)
        .map(|cell| EmojiCell {
            name: cell.name.into(),
            image: emoji::cell_image(i32::from(cell.col), i32::from(cell.row)),
        })
        .collect();
    let tabs = emoji::tabs()
        .into_iter()
        .enumerate()
        .map(|(index, tab)| EmojiTab {
            glyph: tab.glyph.to_string().into(),
            title: tab.i18n.into(),
            active: index == emoji::category_index("people"),
        })
        .collect();
    ui.set_cells(model(cells));
    ui.set_tabs(model(tabs));
    let image = draw(&window, &ui, 420, 360);
    image
        .save("/workspace/zocket-bugs3-emoji-picker.png")
        .expect("emoji png");

    let rows = [
        ("Alice Example", "alice", "2018年7月10日"),
        ("Bob Example", "bob", "2019年3月2日"),
        ("Carol Example", "carol", "2020年11月5日"),
    ]
    .into_iter()
    .map(|(name, username, created)| DirectoryRow {
        key: username.into(),
        title: name.into(),
        username: username.into(),
        users: String::new().into(),
        last: String::new().into(),
        created: created.into(),
        topic: String::new().into(),
        icon: String::new().into(),
        avatar: avatar::data(username, None),
        archived: false,
    })
    .collect();
    let directory = DirectoryShot::new().expect("directory shot");
    directory.set_rows(model(rows));
    wire_directory(&directory);
    let image = draw(&window, &directory, 980, 560);
    image
        .save("/workspace/zocket-bugs3-directory-users.png")
        .expect("directory png");
}
