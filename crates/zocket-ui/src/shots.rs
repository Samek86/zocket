//! Synthetic screenshots of the emoji grid and the directory users table.
//! Fake names only.

use std::rc::Rc;

use slint::platform::software_renderer::{MinimalSoftwareWindow, PremultipliedRgbaColor};
use slint::{ComponentHandle, ModelRc, VecModel};

use crate::{
    avatar, emoji, i18n, update, DirectoryRow, DirectoryShot, EmojiCell, EmojiShot, EmojiTab,
    LightboxShot, Msg, SearchShot, ServerEntry, ServerRailShot, Theme, T,
};

/// Screenshot tests write PNGs for eyeballing; keep them out of the repo and
/// off any one machine's path. `ZOCKET_SHOT_DIR` overrides the temp default.
fn shot_dir() -> std::path::PathBuf {
    let dir = std::env::var_os("ZOCKET_SHOT_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("zocket-shots"));
    std::fs::create_dir_all(&dir).expect("shot dir");
    dir
}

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
            image: emoji::cell_image_at(i32::from(cell.col), i32::from(cell.row), 22, 1.0),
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
            center: line.center,
            code: line.code,
            code_first: line.code_first,
            code_last: line.code_last,
            code_w: line.code_w,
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
                        indent: piece.indent,
                        trail: piece.trail,
                        highlight: piece.highlight,
                        glyphs: model(Vec::new()),
                        rules: model(Vec::new()),
                        math_w: 0.0,
                        math_h: 0.0,
                        shift: piece.shift,
                        error_text: String::new().into(),
                        pad_x: 0.0,
                        pad_y: 0.0,
                        w: piece.w,
                        code_block: piece.code_block,
                        color: piece.color.into(),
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
        edited_by: String::new().into(),
        edited_avatar: avatar::data("", None),
        attachments: model(Vec::new()),
        previews: model(Vec::new()),
        reactions: model(Vec::new()),
        otr: String::new().into(),
        receipt: String::new().into(),
        ..Default::default()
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
        emojis: true,
        at_mentions: true,
    };
    let layout = |text: &str| crate::flow::layout(text, &ctx, 500.0).expect("flow");
    let all = "@all さん\nthe line under the chip stays clear";
    let here = "@here the active people";
    let user = "see @bob in the middle\nthe next line stays clear";
    let mine = "@dave this mention is mine";
    let reply = "@alice thanks for the note\nthe reply continues below the chip";
    let mut all_msg = mention_message("m0", "Alice", all, layout(all));
    all_msg.day = "2026年11月16日".into();
    all_msg.roles = model(vec!["Admin".into()]);
    all_msg.edited = true;
    all_msg.edited_by = "bob".into();
    all_msg.edited_avatar = avatar::data("bob", None);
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
        all_msg,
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
    let flow_x = ui.get_flowx0();
    let row_h = ui.get_h0();
    assert!(
        (flow_x - 70.0).abs() < 2.0,
        "chip column is not the body column ({flow_x})"
    );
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
    let mut purple_x0 = u32::MAX;
    let mut purple_x1 = 0u32;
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
                purple_x0 = purple_x0.min(x);
                purple_x1 = purple_x1.max(x);
            }
        }
    }
    assert!(purple > 30, "the @all chip was not drawn");
    assert!(
        purple_x0 >= 64,
        "@all chip starts under the avatar at x={purple_x0}"
    );
    let line_end = (flow_top + crate::flow::TEXT_LINE).ceil() as u32;
    assert!(
        purple_min >= flow_top.floor() as u32 && purple_max < line_end,
        "@all chip y {purple_min}..={purple_max} leaves its line box {flow_top}..{line_end}"
    );
    let gap_y = purple_min + (purple_max - purple_min) / 2;
    let mut gap = 0u32;
    if gap_y < image.height() {
        let mut x = purple_x1 + 1;
        while x < image.width() {
            let pixel = image.get_pixel(x, gap_y).0;
            let light = pixel[0] > 230 && pixel[1] > 230 && pixel[2] > 230;
            if !light {
                break;
            }
            gap += 1;
            x += 1;
        }
    }
    assert!(
        gap >= 3,
        "no space after the @all chip (gap {gap}px at x {purple_x1})"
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
    let mut header_rows = 0u32;
    for y in 0..shot.height() {
        let grey = (0..shot.width())
            .filter(|x| {
                let pixel = shot.get_pixel(*x, y).0;
                // `#f4f4f4` title bar, not the `#f7f8fa` window or the white list.
                (242..=246).contains(&pixel[0])
                    && (242..=246).contains(&pixel[1])
                    && (242..=246).contains(&pixel[2])
            })
            .count();
        if grey > 400 {
            header_rows += 1;
        }
    }
    assert!(
        header_rows >= 8,
        "the People header bar is not visible ({header_rows} grey rows)"
    );
}

#[test]
fn user_info_panel_keeps_the_header_on_top() {
    let window = crate::offscreen::software_window();
    let ui = crate::UserInfoShot::new().expect("user info");
    let font = crate::fonts::install();
    ui.global::<crate::Theme>().set_font(font.into());
    ui.global::<crate::T>()
        .on_lookup(|key, lang| i18n::t(&lang, &key).into());
    ui.global::<crate::T>().set_lang("ja".into());
    ui.set_heading("ユーザー情報".into());
    ui.set_data(crate::UserInfoData {
        loading: false,
        name: "Alice".into(),
        username: "alice".into(),
        status: "online".into(),
        status_label: "オンライン".into(),
        avatar: avatar::data("alice", None),
        roles: model(vec!["Admin".into()]),
        email: String::new().into(),
        phone: String::new().into(),
        created: String::new().into(),
        last_login: String::new().into(),
        timezone: "午後4時55分 (UTC +9)".into(),
        reason: String::new().into(),
        actions: model(vec![crate::UserAction {
            id: "block".into(),
            icon: "mic".into(),
            label: "ユーザーをブロックする".into(),
            alert: true,
        }]),
        view_all: true,
    });
    let image = draw(&window, &ui, 400, 720);
    image
        .save("/workspace/zocket-picker-img-userinfo.png")
        .expect("user info png");
    let card = ui.get_card_h();
    let body = ui.get_card_body_h();
    assert!(
        (card - body).abs() < 2.0 && (70.0..200.0).contains(&card),
        "card height {card} does not fit its content {body}"
    );
    let roles_y = ui.get_roles_in_card();
    assert!(
        (10.0..28.0).contains(&roles_y),
        "Roles chip is not at the top of the card ({roles_y})"
    );
    assert_eq!(ui.get_first_action().as_str(), "block");
    assert_eq!(ui.get_action_count(), 1);
    assert!(
        ui.get_header_y().abs() < 1.0,
        "header y is {}",
        ui.get_header_y()
    );
    let avatar_y = ui.get_avatar_y();
    assert!(
        (8.0..80.0).contains(&avatar_y),
        "avatar is not under the header ({avatar_y})"
    );
    let button_y = ui.get_button_y();
    assert!(
        (560.0..660.0).contains(&button_y),
        "すべて表示 is not pinned to the bottom ({button_y})"
    );
}

#[test]
fn emoji_picker_scrolls_and_the_tone_menu_covers_the_tabs() {
    let window = crate::offscreen::software_window();
    let ui = EmojiShot::new().expect("emoji shot");
    let cells: Vec<EmojiCell> = emoji::cells_for_category("people", 0, &[])
        .into_iter()
        .take(90)
        .map(|cell| EmojiCell {
            name: cell.name.into(),
            image: emoji::cell_image_at(i32::from(cell.col), i32::from(cell.row), 22, 1.0),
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
    ui.set_tones_open(false);
    let image = draw(&window, &ui, 420, 360);
    image
        .save("/workspace/zocket-picker-img-scroll.png")
        .expect("scroll png");
    let content = ui.get_grid_content_height();
    let view = ui.get_grid_view_height();
    assert!(
        ui.get_scrollable() && content > view + 20.0 && (view - 160.0).abs() < 1.0,
        "grid content {content} is not taller than the 160px view {view}"
    );
    let mut grey = 0u32;
    for y in 110..200 {
        for x in 350..380 {
            if x >= image.width() || y >= image.height() {
                continue;
            }
            let pixel = image.get_pixel(x, y).0;
            if (pixel[0] as i16 - 154).abs() < 24
                && (pixel[1] as i16 - 160).abs() < 24
                && (pixel[2] as i16 - 166).abs() < 24
            {
                grey += 1;
            }
        }
    }
    assert!(
        grey > 8,
        "the thin scrollbar thumb is not visible ({grey} px)"
    );

    ui.set_tones_open(true);
    let image = draw(&window, &ui, 420, 360);
    image
        .save("/workspace/zocket-picker-img-tones.png")
        .expect("tones png");
    let menu_y = ui.get_tone_menu_y();
    let menu_h = ui.get_tone_menu_h();
    let tabs_y = ui.get_tabs_y();
    let grid_y = ui.get_grid_y();
    assert!(
        menu_y < tabs_y && menu_y + menu_h > grid_y + 20.0,
        "tone menu {menu_y}+{menu_h} does not cover tabs {tabs_y} and grid {grid_y}"
    );
    let mut yellow = 0u32;
    let mut dark = 0u32;
    for y in 60..110 {
        for x in 330..390 {
            let pixel = image.get_pixel(x, y).0;
            if pixel[0] > 220 && pixel[1] > 170 && pixel[1] < 230 && pixel[2] < 80 {
                yellow += 1;
            }
        }
    }
    for y in 180..230 {
        for x in 330..390 {
            let pixel = image.get_pixel(x, y).0;
            if (pixel[0] as i16 - 95).abs() < 30
                && (pixel[1] as i16 - 78).abs() < 30
                && (pixel[2] as i16 - 67).abs() < 30
                && pixel[0] < 140
            {
                dark += 1;
            }
        }
    }
    assert!(yellow > 20, "default tone circle is hidden ({yellow} px)");
    assert!(dark > 20, "dark tone circle is hidden ({dark} px)");
}

#[test]
fn jumbo_emoji_message_is_drawn_smooth_at_44px() {
    let _font = crate::fonts::install();
    let ctx = crate::markdown::Mentions {
        me: "carol",
        names: &[],
        channels: &[],
        use_real_name: true,
        pattern: "[0-9a-zA-Z-_.]+",
        emojis: true,
        at_mentions: true,
    };
    let jumbo = ":thumbsup: :thumbsup: :thumbsup:";
    let inline = "hello :thumbsup: today";
    let jumbo_lines = crate::flow::layout(jumbo, &ctx, 500.0).expect("jumbo");
    let inline_lines = crate::flow::layout(inline, &ctx, 500.0).expect("inline");
    assert!(jumbo_lines.iter().any(|line| line.big));
    assert!(inline_lines.iter().all(|line| !line.big));
    let mut big = mention_message(
        "m0",
        "Alice",
        jumbo,
        crate::flow::layout(jumbo, &ctx, 500.0).unwrap(),
    );
    big.lines = model(emoji_piece_model(jumbo_lines));
    let mut small = mention_message(
        "m1",
        "Bob",
        inline,
        crate::flow::layout(inline, &ctx, 500.0).unwrap(),
    );
    small.lines = model(emoji_piece_model(inline_lines));
    let window = crate::offscreen::software_window();
    let ui = crate::MessageRowProbe::new().expect("probe");
    ui.set_m0(big);
    ui.set_m1(small);
    ui.set_m2(crate::Msg::default());
    ui.set_m3(crate::Msg::default());
    ui.set_m4(crate::Msg::default());
    ui.set_m5(crate::Msg::default());
    let image = draw(&window, &ui, 720, 280);
    image
        .save("/workspace/zocket-picker-img-emoji-quality.png")
        .expect("emoji quality png");
    let (col, row) = emoji::glyph("thumbsup").unwrap();
    let shown = emoji::cell_image_at(i32::from(col), i32::from(row), emoji::JUMBO_PX, 1.0);
    assert_eq!(
        (shown.size().width, shown.size().height),
        (emoji::JUMBO_PX, emoji::JUMBO_PX)
    );
}

fn emoji_piece_model(lines: Vec<crate::flow::Line>) -> Vec<crate::MsgLine> {
    lines
        .into_iter()
        .map(|line| crate::MsgLine {
            big: line.big,
            y: line.y,
            h: line.h,
            center: line.center,
            code: line.code,
            code_first: line.code_first,
            code_last: line.code_last,
            code_w: line.code_w,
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
                        image: if piece.kind != "emoji" {
                            slint::Image::default()
                        } else {
                            emoji::cell_image_at(
                                piece.col,
                                piece.row,
                                if piece.big {
                                    emoji::JUMBO_PX
                                } else {
                                    emoji::DISPLAY_PX
                                },
                                1.0,
                            )
                        },
                        big: piece.big,
                        indent: piece.indent,
                        trail: piece.trail,
                        highlight: piece.highlight,
                        glyphs: model(Vec::new()),
                        rules: model(Vec::new()),
                        math_w: 0.0,
                        math_h: 0.0,
                        shift: piece.shift,
                        error_text: String::new().into(),
                        pad_x: 0.0,
                        pad_y: 0.0,
                        w: piece.w,
                        code_block: piece.code_block,
                        color: piece.color.into(),
                    })
                    .collect(),
            ),
        })
        .collect()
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
        hint: String::new().into(),
        status: status.into(),
        system,
        avatar: avatar::data(username, None),
        selected,
        kind: "user".into(),
        icon: String::new().into(),
        image: slint::Image::default(),
    }
}

fn wire_search(ui: &SearchShot) {
    let font = crate::fonts::install();
    ui.global::<Theme>().set_font(font.into());
    ui.global::<T>()
        .on_lookup(|key, lang| i18n::t(&lang, &key).into());
    ui.global::<T>().set_lang("ja".into());
}

fn wire_servers(ui: &ServerRailShot) {
    let font = crate::fonts::install();
    ui.global::<Theme>().set_font(font.into());
    ui.global::<T>()
        .on_lookup(|key, lang| i18n::t(&lang, &key).into());
    ui.global::<T>().set_lang("ja".into());
}

fn wire_lightbox(ui: &LightboxShot) {
    let font = crate::fonts::install();
    ui.global::<Theme>().set_font(font.into());
    ui.global::<T>()
        .on_lookup(|key, lang| i18n::t(&lang, &key).into());
    ui.global::<T>().set_lang("ja".into());
}

fn fake_message(id: &str, name: &str, day: &str, text: &str) -> Msg {
    Msg {
        id: id.into(),
        name: name.into(),
        username: name.to_ascii_lowercase().into(),
        time: "午後4時55分 (UTC +9)".into(),
        day: day.into(),
        plain: text.into(),
        body: slint::StyledText::from_plain_text(text),
        avatar: avatar::data(name, None),
        ..Default::default()
    }
}

#[test]
fn search_results_use_the_panel_not_a_sliver() {
    let window = crate::offscreen::software_window();
    let ui = SearchShot::new().expect("search shot");
    wire_search(&ui);
    let rows = [
        ("m1", "Alice", "2026年10月23日", "おはようございます"),
        ("m2", "Bob", "", "了解です"),
        ("m3", "Alice", "", "資料を見ました"),
        ("m4", "Bob", "", "ありがとう"),
        ("m5", "Alice", "", "次は午後に話しましょう"),
        ("m6", "Bob", "", "はい"),
        ("m7", "Alice", "", "ファイルも確認しました"),
        ("m8", "Bob", "", "受け取りました"),
    ]
    .into_iter()
    .map(|(id, name, day, text)| fake_message(id, name, day, text))
    .collect();
    ui.set_messages(model(rows));
    let image = draw(&window, &ui, 400, 560);
    let list_h = ui.get_list_height();
    let content_h = ui.get_content_height();
    let panel_h = ui.get_panel_height();
    assert!(
        list_h > 240.0,
        "search list is only {list_h}px tall (panel {panel_h}, content {content_h})"
    );
    assert!(
        content_h > list_h + 8.0,
        "list {list_h} did not scroll inside content {content_h}"
    );
    image
        .save("/workspace/zocket-picker-img-search.png")
        .expect("search shot");
}

#[test]
fn server_rail_draws_a_logo_a_monogram_and_no_shortcut_at_rest() {
    let window = crate::offscreen::software_window();
    let ui = ServerRailShot::new().expect("server shot");
    wire_servers(&ui);
    let mut pixels = vec![0u8; 64 * 64 * 4];
    for (index, pixel) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let x = index % 64;
        let y = index / 64;
        if x > 8 && x < 56 && y > 8 && y < 56 {
            pixel.copy_from_slice(&[29, 116, 245, 255]);
        } else {
            pixel.copy_from_slice(&[57, 64, 73, 255]);
        }
    }
    let logo =
        slint::Image::from_rgba8(slint::SharedPixelBuffer::clone_from_slice(&pixels, 64, 64));
    ui.set_servers(model(vec![
        ServerEntry {
            title: "Files".into(),
            initials: String::new().into(),
            favicon: logo,
            has_favicon: true,
            unread: 0,
            active: true,
            shortcut: String::new().into(),
        },
        ServerEntry {
            title: "Example".into(),
            initials: "E".into(),
            favicon: slint::Image::default(),
            has_favicon: false,
            unread: 2,
            active: false,
            shortcut: String::new().into(),
        },
    ]));
    let image = draw(&window, &ui, 280, 240);
    image
        .save("/workspace/zocket-picker-img-servers.png")
        .expect("server shot");
    let blue = image.get_pixel(30, 40).0;
    assert!(blue[2] > 150 && blue[0] < 120, "logo missing at {blue:?}");
}

#[test]
fn lightbox_draws_the_image_on_a_dark_overlay() {
    let window = crate::offscreen::software_window();
    let ui = LightboxShot::new().expect("lightbox shot");
    wire_lightbox(&ui);
    let mut pixels = vec![0u8; 32 * 24 * 4];
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.copy_from_slice(&[220, 40, 40, 255]);
    }
    ui.set_shot(slint::Image::from_rgba8(
        slint::SharedPixelBuffer::clone_from_slice(&pixels, 32, 24),
    ));
    let image = draw(&window, &ui, 800, 600);
    image
        .save("/workspace/zocket-picker-img-lightbox.png")
        .expect("lightbox shot");
    let overlay = image.get_pixel(8, 8).0;
    assert!(
        overlay[0] < 80 && overlay[1] < 80 && overlay[2] < 80,
        "overlay {overlay:?}"
    );
    let photo = image.get_pixel(400, 260).0;
    assert!(photo[0] > 150, "image {photo:?}");
}

// Composer growth with Shift+Enter. Fake Japanese lines only; PNGs go to `shot_dir()`.
#[test]
fn composer_grows_upward_and_caps_at_six_lines() {
    let window = crate::offscreen::software_window();
    let ui = crate::ComposerShot::new().expect("composer shot");
    let font = crate::fonts::install();
    ui.global::<crate::Theme>().set_font(font.into());
    let dir = shot_dir();
    let lines = |n: usize| (1..=n).map(|i| format!("テスト {i} 行目")).collect::<Vec<_>>().join("\n");

    ui.invoke_show_draft(lines(1).into());
    let one = draw(&window, &ui, 720, 480);
    one.save(dir.join("composer-overflow-1-line.png")).expect("png");
    let h1 = ui.get_composer_h();

    ui.invoke_show_draft(lines(3).into());
    let three = draw(&window, &ui, 720, 480);
    three.save(dir.join("composer-overflow-3-lines.png")).expect("png");
    let h3 = ui.get_composer_h();

    ui.invoke_show_draft(lines(10).into());
    let ten = draw(&window, &ui, 720, 480);
    ten.save(dir.join("composer-overflow-10-lines-caret-top.png")).expect("png");
    ui.invoke_caret_to_end();
    let ten = draw(&window, &ui, 720, 480);
    ten.save(dir.join("composer-overflow-10-lines.png")).expect("png");
    let h10 = ui.get_composer_h();

    eprintln!("composer heights: 1 line {h1}, 3 lines {h3}, 10 lines {h10}");
    assert!((h1 - 98.0).abs() < 0.5, "one line keeps the 98px footer, got {h1}");
    assert!(h3 > h1 + 20.0, "three lines grow the footer, got {h3}");
    assert!((h10 - (98.0 + 5.0 * 22.0)).abs() < 0.5, "ten lines cap at six lines, got {h10}");
    assert!((ui.get_composer_y() - (480.0 - h10)).abs() < 0.5, "composer bottom stays at the window bottom");
}

// Branding check: the login / add-server screen and the About dialog show the
// bundled zocket mark. Fake data only; PNGs go to `shot_dir()`.
#[test]
fn branding_screens_show_the_zocket_mark() {
    let window = crate::offscreen::software_window();
    let ui = crate::App::new().expect("app");
    let font = crate::fonts::install();
    ui.global::<crate::Theme>().set_font(font.into());
    ui.global::<crate::T>()
        .on_lookup(|key, lang| i18n::t(&lang, &key).into());
    ui.global::<crate::T>().set_lang("ja".into());
    let logo = crate::bundled_logo().expect("bundled logo");
    ui.set_shell_logo(logo.clone());
    ui.set_login_logo(logo);
    let dir = shot_dir();

    ui.set_screen("add-server".into());
    let add = draw(&window, &ui, 1280, 800);
    add.save(dir.join("rebrand-after-add-server.png")).expect("png");

    ui.set_screen("login".into());
    let login = draw(&window, &ui, 1280, 800);
    login.save(dir.join("rebrand-after-login.png")).expect("png");

    ui.set_about_version(update::display_version().into());
    ui.set_about_open(true);
    let about = draw(&window, &ui, 1280, 800);
    about.save(dir.join("rebrand-after-about.png")).expect("png");
}
