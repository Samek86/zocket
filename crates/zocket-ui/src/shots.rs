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

fn piece_model(lines: Vec<crate::flow::Line>) -> Vec<crate::MsgLine> {
    lines
        .into_iter()
        .map(|line| crate::MsgLine {
            big: line.big,
            y: line.y,
            h: line.h,
            pieces: model(
                line.pieces
                    .into_iter()
                    .map(|piece| crate::MsgPiece {
                        kind: piece.kind.into(),
                        text: piece.text.clone().into(),
                        body: if piece.kind == "text" {
                            slint::StyledText::from_markdown(&piece.text)
                                .unwrap_or_else(|_| slint::StyledText::from_plain_text(&piece.text))
                        } else {
                            slint::StyledText::from_plain_text("")
                        },
                        mention: piece.mention.into(),
                        image: slint::Image::default(),
                        big: piece.big,
                    })
                    .collect(),
            ),
        })
        .collect()
}

fn mention_message(id: &str, name: &str, text: &str, lines: Vec<crate::flow::Line>) -> crate::Msg {
    let plain: slint::SharedString = text.into();
    let flow_height = crate::flow::height(&lines);
    crate::Msg {
        id: id.into(),
        name: name.into(),
        username: name.to_ascii_lowercase().into(),
        time: "09:00".into(),
        avatar: avatar::data(&name.to_ascii_lowercase(), None),
        roles: model(Vec::new()),
        body: slint::StyledText::from_plain_text(text),
        plain,
        flow: true,
        lines: model(piece_model(lines)),
        flow_height,
        system: false,
        sequential: false,
        day: String::new().into(),
        first_unread: false,
        edited: false,
        attachments: model(Vec::new()),
        reactions: model(Vec::new()),
        otr: String::new().into(),
    }
}

#[test]
fn mention_chips_stay_inside_their_line_and_the_popup_renders() {
    let _font = crate::fonts::install();
    let names = [
        ("alice".to_string(), "Alice".to_string()),
        ("bob".to_string(), "Bob".to_string()),
        ("dave".to_string(), "Dave".to_string()),
    ];
    let ctx = crate::markdown::Mentions {
        me: "dave",
        names: &names,
        channels: &[],
        use_real_name: true,
        pattern: "[0-9a-zA-Z-_.]+",
    };
    let layout = |text: &str| crate::flow::layout(text, &ctx, 500.0).expect("flow");
    let all = "@all hello from Alice\nthe line under the chip stays clear";
    let here = "@here the active people";
    let user = "@bob please look\nthe next line stays clear";
    let mine = "@dave this mention is mine";
    let reply = "@alice thanks for the note\nthe reply continues below the chip";
    let mut reply_msg = mention_message("m4", "Eve", reply, layout(reply));
    let quote = "@alice the quoted line\nnext quoted line";
    let quoted = layout(quote);
    let quote_height = crate::flow::height(&quoted);
    reply_msg.attachments = model(vec![crate::Attachment {
        kind: "quote".into(),
        author: "Alice".into(),
        author_avatar: avatar::data("alice", None),
        time: "08:55".into(),
        text: quote.into(),
        flow: true,
        lines: model(piece_model(quoted)),
        flow_height: quote_height,
        ..Default::default()
    }]);
    let rows = vec![
        mention_message("m0", "Alice", all, layout(all)),
        mention_message("m1", "Bob", here, layout(here)),
        mention_message("m2", "Carol", user, layout(user)),
        mention_message("m3", "Dave", mine, layout(mine)),
        reply_msg,
    ];

    let window = crate::offscreen::software_window();
    let ui = crate::MessageRowProbe::new().expect("probe");
    ui.set_m0(rows[0].clone());
    ui.set_m1(rows[1].clone());
    ui.set_m2(rows[2].clone());
    ui.set_m3(rows[3].clone());
    ui.set_m4(rows[4].clone());
    ui.set_m5(crate::Msg::default());
    ui.set_messages(model(rows));
    let image = draw(&window, &ui, 1500, 1100);
    let flow_top = ui.get_flow0();
    let flow_h = ui.get_flow0h();
    let row_h = ui.get_h0();
    assert!(
        flow_top >= 28.0,
        "chip line is not below the sender name ({flow_top})"
    );
    assert!(
        flow_h >= crate::flow::TEXT_LINE * 2.0 - 0.5,
        "two body lines were not reserved ({flow_h})"
    );
    assert!(
        row_h + 0.5 >= flow_top + flow_h,
        "row height {row_h} does not cover the flow box {flow_top}+{flow_h}"
    );
    assert!(
        ui.get_y1() + 0.5 >= row_h,
        "next row overlaps the mention message"
    );

    let mut purple_min = u32::MAX;
    let mut purple_max = 0u32;
    let mut purple = 0u32;
    let limit_y = row_h.ceil() as u32;
    for y in 0..limit_y.min(image.height()) {
        for x in 0..680.min(image.width()) {
            let pixel = image.get_pixel(x, y).0;
            let (r, g, b) = (pixel[0] as i16, pixel[1] as i16, pixel[2] as i16);
            if pixel[3] > 200
                && (r - 156).abs() < 36
                && (g - 39).abs() < 36
                && (b - 176).abs() < 48
                && b > g + 40
            {
                purple += 1;
                purple_min = purple_min.min(y);
                purple_max = purple_max.max(y);
            }
        }
    }
    assert!(purple > 30, "the @all chip was not drawn");
    let line_end = (flow_top + crate::flow::TEXT_LINE).ceil() as u32;
    assert!(
        purple_min >= flow_top.floor() as u32 && purple_max < line_end,
        "@all chip y {purple_min}..={purple_max} leaves its line box {flow_top}..{line_end}"
    );

    let height = (ui.get_y4() + ui.get_h4()).ceil() as u32 + 8;
    let crop = image::imageops::crop_imm(
        &image,
        0,
        0,
        680.min(image.width()),
        height.min(image.height()),
    )
    .to_image();
    crop.save("/workspace/zocket-mentions-chips.png")
        .expect("chips png");

    let popup = crate::PopupShot::new().expect("popup");
    popup.global::<crate::Theme>().set_font(_font.into());
    let popup_rows = vec![
        popup_row("alice", "Alice", "online", false, true),
        popup_row("bob", "Bob", "away", false, false),
        popup_row("all", "このルームの全員に通知", "", true, false),
        popup_row(
            "here",
            "このルームのアクティブユーザーに通知する",
            "",
            true,
            false,
        ),
    ];
    popup.set_heading("人".into());
    popup.set_rows(model(popup_rows));
    popup.invoke_show_draft("@".into());
    let shot = draw(&window, &popup, 720, 420);
    shot.save("/workspace/zocket-mentions-popup.png")
        .expect("popup png");
    assert!(
        shot.pixels().any(|pixel| pixel.0[3] > 200),
        "popup shot is empty"
    );
}

fn popup_row(
    username: &str,
    name: &str,
    status: &str,
    system: bool,
    selected: bool,
) -> crate::PopupRow {
    crate::PopupRow {
        username: username.into(),
        name: name.into(),
        status: status.into(),
        system,
        avatar: avatar::data(username, None),
        selected,
    }
}
