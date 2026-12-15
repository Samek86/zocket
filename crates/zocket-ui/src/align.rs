//! Screenshots of the directory table and the room header. Fake names only.

use std::rc::Rc;

use slint::platform::software_renderer::{MinimalSoftwareWindow, PremultipliedRgbaColor};
use slint::{ComponentHandle, ModelRc, VecModel};

use crate::{
    avatar, i18n, DirectoryAlignProbe, DirectoryRow, HeaderAction, Msg, RoomColumnShot,
    RoomHeaderData, Theme, T,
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

fn wire_directory(ui: &DirectoryAlignProbe) {
    let font = crate::fonts::install();
    ui.global::<Theme>().set_font(font.into());
    ui.global::<T>()
        .on_lookup(|key, lang| i18n::t(&lang, &key).into());
    ui.global::<T>().set_lang("ja".into());
}

fn wire_room(ui: &RoomColumnShot) {
    let font = crate::fonts::install();
    ui.global::<Theme>().set_font(font.into());
    ui.global::<T>()
        .on_lookup(|key, lang| i18n::t(&lang, &key).into());
    ui.global::<T>().set_lang("ja".into());
}

fn save(image: &image::RgbaImage, name: &str) {
    // `ZOCKET_SHOT_DIR` picks the folder; otherwise a temp folder, since
    // `/opt/cursor/artifacts` is not writable on every machine.
    let dir = std::env::var_os("ZOCKET_SHOT_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("zocket-shots"));
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let prefix = std::env::var("ZOCKET_SHOT_PREFIX").unwrap_or_else(|_| "after".into());
    let path = dir.join(format!("{name}-{prefix}.png"));
    let _ = image.save(&path);
}

fn channel_row(
    key: &str,
    users: &str,
    last: &str,
    created: &str,
    topic: &str,
) -> DirectoryRow {
    DirectoryRow {
        key: key.into(),
        title: key.into(),
        username: String::new().into(),
        users: users.into(),
        last: last.into(),
        created: created.into(),
        topic: topic.into(),
        icon: "hashtag".into(),
        avatar: avatar::data(&avatar::room_key(key), None),
        archived: false,
    }
}

fn user_row(name: &str, username: &str, created: &str) -> DirectoryRow {
    DirectoryRow {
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
    }
}

fn plain_message(id: &str, name: &str, time: &str, text: &str) -> Msg {
    Msg {
        id: id.into(),
        name: name.into(),
        username: name.to_ascii_lowercase().into(),
        time: time.into(),
        avatar: avatar::data(&name.to_ascii_lowercase(), None),
        roles: model(Vec::new()),
        body: slint::StyledText::from_plain_text(text),
        plain: text.into(),
        flow: false,
        lines: model(Vec::new()),
        flow_height: 0.0,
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

fn room_header() -> RoomHeaderData {
    RoomHeaderData {
        kind: "c".into(),
        name: "general".into(),
        username: String::new().into(),
        topic: "リリースの連絡".into(),
        status: String::new().into(),
        status_label: String::new().into(),
        favorite: true,
        avatar: avatar::data("general", None),
        announcement: String::new().into(),
        otr: false,
    }
}

fn room_actions() -> Vec<HeaderAction> {
    [
        ("channel-settings", "info-circled"),
        ("rocket-search", "magnifier"),
        ("members-list", "team"),
        ("addUsers", "user-plus"),
    ]
    .into_iter()
    .map(|(id, icon)| HeaderAction {
        id: id.into(),
        icon: icon.into(),
        title: id.into(),
        tone: String::new().into(),
    })
    .collect()
}

fn near(actual: f32, expected: f32) -> bool {
    (actual - expected).abs() < 1.0
}

fn same_x(header: f32, a: f32, b: f32, label: &str) {
    assert!(
        near(header, a) && near(a, b),
        "{label} header {header} row-a {a} row-b {b}"
    );
}

#[test]
fn directory_columns_and_room_header_share_alignment() {
    let window = crate::offscreen::software_window();
    let channels = vec![
        channel_row("general", "12", "2026年12月9日", "2024年1月3日", "日常の連絡"),
        channel_row("design-review", "3481", "昨日", "2020年11月5日", "短い"),
        channel_row(
            "a",
            "3",
            "9:41",
            "2018年7月10日",
            "とても長いトピックの文章がここにあって列を押し広げてはいけない",
        ),
    ];
    let directory = DirectoryAlignProbe::new().expect("directory");
    wire_directory(&directory);
    directory.set_kind("channels".into());
    directory.set_show_last(true);
    directory.set_a(channels[0].clone());
    directory.set_b(channels[2].clone());
    directory.set_rows(model(channels));
    let image = draw(&window, &directory, 1100, 560);
    save(&image, "directory-channels");
    same_x(
        directory.get_h_name(),
        directory.get_a_name(),
        directory.get_b_name(),
        "name",
    );
    same_x(
        directory.get_h_users(),
        directory.get_a_users(),
        directory.get_b_users(),
        "users",
    );
    same_x(
        directory.get_h_last(),
        directory.get_a_last(),
        directory.get_b_last(),
        "last",
    );
    same_x(
        directory.get_h_created(),
        directory.get_a_created(),
        directory.get_b_created(),
        "created",
    );
    same_x(
        directory.get_h_flex(),
        directory.get_a_flex(),
        directory.get_b_flex(),
        "topic",
    );
    assert!(
        directory.get_a_users() > directory.get_a_name() + 40.0,
        "users column {}",
        directory.get_a_users()
    );
    assert!(directory.get_a_last() > directory.get_a_users());
    assert!(directory.get_a_created() > directory.get_a_last());
    assert!(directory.get_a_flex() > directory.get_a_created());
    let row_h = directory.get_row_h();
    assert!(near(row_h, 48.0), "row height {row_h}");
    for (label, mid) in [
        ("avatar", directory.get_a_avatar()),
        ("icon", directory.get_a_icon()),
        ("title", directory.get_a_title()),
        ("avatar-b", directory.get_b_avatar()),
        ("icon-b", directory.get_b_icon()),
        ("title-b", directory.get_b_title()),
    ] {
        assert!(
            near(mid, row_h / 2.0),
            "{label} mid {mid} row {row_h}"
        );
    }

    let users = vec![
        user_row("Alice Example", "alice", "2018年7月10日"),
        user_row("Bob", "bob-with-a-longer-username", "2019年3月2日"),
        user_row("Carol Example", "carol", "2020年11月5日"),
    ];
    let people = DirectoryAlignProbe::new().expect("users");
    wire_directory(&people);
    people.set_kind("users".into());
    people.set_show_last(false);
    people.set_a(users[0].clone());
    people.set_b(users[1].clone());
    people.set_rows(model(users));
    let image = draw(&window, &people, 1100, 560);
    save(&image, "directory-users");
    same_x(
        people.get_h_name(),
        people.get_a_name(),
        people.get_b_name(),
        "user name",
    );
    same_x(
        people.get_h_flex(),
        people.get_a_flex(),
        people.get_b_flex(),
        "username",
    );
    same_x(
        people.get_h_created(),
        people.get_a_created(),
        people.get_b_created(),
        "user created",
    );
    assert!(people.get_a_flex() > people.get_a_name() + 40.0);
    assert!(people.get_a_created() > people.get_a_flex());
    let user_h = people.get_row_h();
    assert!(near(people.get_a_avatar(), user_h / 2.0));
    assert!(near(people.get_a_title(), user_h / 2.0));
    assert!(near(people.get_b_avatar(), people.get_b_title()));

    let first = plain_message("m0", "Alice", "09:00", "最初のメッセージです。");
    let room = RoomColumnShot::new().expect("room");
    wire_room(&room);
    room.set_data(room_header());
    room.set_actions(model(room_actions()));
    room.set_sample(first.clone());
    room.set_messages(model(vec![
        first,
        plain_message("m1", "Bob", "09:05", "ヘッダーの下に作者名が揃います。"),
    ]));
    let image = draw(&window, &room, 980, 420);
    save(&image, "room-header");
    let header_h = room.get_header_h();
    let list_y = room.get_list_y();
    assert!(near(header_h, 62.0), "header height {header_h}");
    assert!(
        near(list_y, header_h),
        "message list {list_y} does not start at the header bottom {header_h}"
    );
    // Title sits on the first of two lines (name over status), so only the
    // star, mark, and tools center on the full header height.
    let mids = [
        room.get_star_mid(),
        room.get_mark_mid(),
        room.get_tool_mid(),
    ];
    for mid in mids {
        assert!(
            near(mid, header_h / 2.0),
            "header item mid {mid}, header {header_h}, all {mids:?}"
        );
    }
    let author_y = room.get_author_y();
    let gap = author_y - header_h;
    assert!(
        (4.0..16.0).contains(&gap),
        "author line gap {gap} (y {author_y}, header {header_h})"
    );
}
