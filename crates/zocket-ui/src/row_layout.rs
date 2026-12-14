//! Message rows: an image avatar sits beside the header, the row is tall enough
//! for every line, and a long URL stays inside the column.

use slint::platform::software_renderer::PremultipliedRgbaColor;
use slint::{ComponentHandle, ModelRc, Rgba8Pixel, SharedPixelBuffer, VecModel};

use crate::markdown::{self, Mentions};
use crate::{AvatarData, MessageRowProbe, Msg, MsgLine};

const COL: f32 = 640.0;
const WIN_W: u32 = 1500;
const WIN_H: u32 = 1400;

fn model<T: Clone + 'static>(items: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(items))
}

fn solid(width: u32, height: u32, red: u8, green: u8, blue: u8) -> slint::Image {
    let mut buffer = SharedPixelBuffer::<Rgba8Pixel>::new(width, height);
    for pixel in buffer.make_mut_slice() {
        *pixel = Rgba8Pixel {
            r: red,
            g: green,
            b: blue,
            a: 255,
        };
    }
    slint::Image::from_rgba8(buffer)
}

fn avatar(name: &str, image: Option<&slint::Image>) -> AvatarData {
    crate::avatar::data(name, image)
}

fn body(text: &str) -> (slint::StyledText, slint::SharedString) {
    let mentions = Mentions {
        me: "",
        names: &[],
        channels: &[],
        use_real_name: false,
        pattern: "[0-9a-zA-Z-_.]+",
        emojis: true,
        at_mentions: true,
    };
    let styled = markdown::to_styled(text, &mentions);
    let parsed = slint::StyledText::from_markdown(&styled)
        .unwrap_or_else(|_| slint::StyledText::from_plain_text(text));
    (parsed, text.into())
}

fn message(
    id: &str,
    name: &str,
    time: &str,
    face: AvatarData,
    text: &str,
    day: &str,
    sequential: bool,
) -> Msg {
    let (styled, plain) = body(text);
    Msg {
        id: id.into(),
        name: name.into(),
        username: name.to_ascii_lowercase().into(),
        time: time.into(),
        avatar: face,
        roles: model(Vec::new()),
        body: styled,
        plain,
        flow: false,
        lines: model(Vec::<MsgLine>::new()),
        flow_height: 0.0,
        system: false,
        sequential,
        day: day.into(),
        first_unread: false,
        edited: false,
        edited_by: String::new().into(),
        edited_avatar: AvatarData::default(),
        attachments: model(Vec::new()),
        previews: model(Vec::new()),
        reactions: model(Vec::new()),
        otr: "".into(),
        receipt: "".into(),
        ..Default::default()
    }
}

fn near(actual: f32, expected: f32) -> bool {
    (actual - expected).abs() < 1.0
}

#[test]
fn message_rows_do_not_overlap() {
    let alice_face = solid(48, 32, 220, 40, 40);
    let carol_face = solid(64, 64, 40, 80, 220);
    let alice_text = "\
Line one of the note from Alice.\n\
Line two stays inside this row.\n\
Line three stays inside this row.\n\
Line four stays inside this row.\n\
Line five stays inside this row.\n\
Line six stays inside this row.\n\
Line seven stays inside this row.";
    let url = format!("https://example.com/{}", "segment/".repeat(30));
    let eve_text = "\
Eve line one is its own row.\n\
Eve line two is its own row.\n\
Eve line three is its own row.\n\
Eve line four is its own row.\n\
Eve line five is its own row.\n\
Eve line six is its own row.\n\
Eve line seven is its own row.";

    let rows = vec![
        message(
            "m0",
            "Alice",
            "09:00",
            avatar("alice", Some(&alice_face)),
            alice_text,
            "2026年1月2日",
            false,
        ),
        message(
            "m1",
            "Bob",
            "09:05",
            avatar("bob", None),
            "Hello from Bob.",
            "",
            false,
        ),
        message(
            "m2",
            "Bob",
            "09:06",
            avatar("bob", None),
            "Bob continues on the next line.",
            "",
            true,
        ),
        message(
            "m3",
            "Carol",
            "09:10",
            avatar("carol", Some(&carol_face)),
            &url,
            "",
            false,
        ),
        message(
            "m4",
            "Dave",
            "09:20",
            avatar("dave", None),
            "Dave checks the next day.",
            "2026年1月3日",
            false,
        ),
        message(
            "m5",
            "Eve",
            "09:30",
            avatar("eve", None),
            eve_text,
            "",
            false,
        ),
    ];

    let window = crate::offscreen::software_window();
    window.set_size(slint::PhysicalSize::new(WIN_W, WIN_H));
    let ui = MessageRowProbe::new().expect("probe");
    ui.set_m0(rows[0].clone());
    ui.set_m1(rows[1].clone());
    ui.set_m2(rows[2].clone());
    ui.set_m3(rows[3].clone());
    ui.set_m4(rows[4].clone());
    ui.set_m5(rows[5].clone());
    ui.set_messages(model(rows));
    ui.show().expect("show");
    window.set_size(slint::PhysicalSize::new(WIN_W, WIN_H));
    slint::platform::update_timers_and_animations();

    let mut buffer = vec![PremultipliedRgbaColor::default(); (WIN_W * WIN_H) as usize];
    for _ in 0..2 {
        window.request_redraw();
        ui.window().request_redraw();
        window.draw_if_needed(|renderer| {
            renderer.render(&mut buffer, WIN_W as usize);
        });
    }

    let h = [
        ui.get_h0(),
        ui.get_h1(),
        ui.get_h2(),
        ui.get_h3(),
        ui.get_h4(),
        ui.get_h5(),
    ];
    let y = [
        ui.get_y0(),
        ui.get_y1(),
        ui.get_y2(),
        ui.get_y3(),
        ui.get_y4(),
        ui.get_y5(),
    ];
    let avatars = [
        ui.get_avatar0(),
        ui.get_avatar1(),
        ui.get_avatar2(),
        ui.get_avatar3(),
        ui.get_avatar4(),
        ui.get_avatar5(),
    ];
    let headers = [
        ui.get_header0(),
        ui.get_header1(),
        ui.get_header2(),
        ui.get_header3(),
        ui.get_header4(),
        ui.get_header5(),
    ];
    let geometry = format!(
        "h={h:?} y={y:?} avatar={avatars:?} header={headers:?} col0={} col3={} body0={} body2={} body3={} body5={} list={}",
        ui.get_col0(),
        ui.get_col3(),
        ui.get_body0(),
        ui.get_body2(),
        ui.get_body3(),
        ui.get_body5(),
        ui.get_list_h()
    );

    let mut cursor = 0.0;
    for (index, height) in h.iter().enumerate() {
        assert!(
            near(y[index], cursor),
            "row {index} overlaps the previous row ({geometry})"
        );
        assert!(*height > 20.0, "row {index} has no height ({geometry})");
        cursor += height;
    }

    // Image avatars (Alice, Carol) and letter avatars (Bob, Dave, Eve) share the header line.
    for index in [0, 1, 3, 4, 5] {
        assert!(
            near(avatars[index], headers[index]),
            "row {index} avatar is not beside the header ({geometry})"
        );
        assert!(avatars[index] >= 0.0, "row {index} is missing an avatar");
    }
    assert!(
        avatars[2] < 0.0 && headers[2] < 0.0,
        "grouped row drew a header"
    );

    // Seven explicit lines need more than a one-line body. The URL wraps to more than one line.
    assert!(
        ui.get_body0() > 140.0,
        "multi-line body is too short ({geometry})"
    );
    assert!(
        ui.get_body5() > 140.0,
        "second multi-line body is too short ({geometry})"
    );
    // One line under the header is about 41px. Thirty path segments wrap to several lines.
    // 99px on Windows font metrics, more on Linux; either is several lines.
    assert!(ui.get_body3() > 80.0, "long URL did not wrap ({geometry})");
    assert!(
        ui.get_body2() > 16.0 && ui.get_body2() < 40.0,
        "grouped continuation height ({geometry})"
    );
    // Date band is 40px and is included once, for Alice and Dave only.
    assert!(
        h[0] > ui.get_body0() + 40.0,
        "date band missing ({geometry})"
    );
    assert!(h[4] > 70.0, "day row is too short ({geometry})");
    assert!(
        (ui.get_col0() - (COL - 120.0)).abs() < 1.0 && (ui.get_col3() - (COL - 120.0)).abs() < 1.0,
        "text column is not the message width ({geometry})"
    );

    let sum: f32 = h.iter().sum();
    assert!(
        (ui.get_list_h() - sum).abs() < 2.0,
        "list height {sum} vs rows ({geometry})"
    );

    let rgb = write_shot(&buffer, cursor);
    assert_avatar_beside_header(&rgb, 220, 40, 40, h[0]);
    assert_avatar_beside_header(&rgb, 40, 80, 220, y[3] + h[3]);
    assert_gap_is_clear(&rgb, &y, &h);
    assert_column_clips_the_url(&rgb, y[3], h[3]);
}

fn write_shot(buffer: &[PremultipliedRgbaColor], content_h: f32) -> Vec<u8> {
    let height = (content_h.ceil() as u32 + 8).min(WIN_H);
    let width = 720u32;
    let mut rgb = Vec::with_capacity((width * height * 3) as usize);
    for row in 0..height {
        for col in 0..width {
            let pixel = buffer[(row * WIN_W + col) as usize];
            rgb.extend_from_slice(&[pixel.red, pixel.green, pixel.blue]);
        }
    }
    let path = std::path::Path::new("/tmp/zocket-message-rows.png");
    let file = std::fs::File::create(path).expect("png");
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), width, height);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .write_header()
        .expect("png header")
        .write_image_data(&rgb)
        .expect("png data");
    rgb
}

fn pixel(rgb: &[u8], x: u32, y: u32) -> [u8; 3] {
    let index = ((y * 720 + x) * 3) as usize;
    [rgb[index], rgb[index + 1], rgb[index + 2]]
}

fn is_ink(pixel: [u8; 3], red: u8, green: u8, blue: u8) -> bool {
    let (r, g, b) = (pixel[0] as i16, pixel[1] as i16, pixel[2] as i16);
    (r - red as i16).abs() < 40 && (g - green as i16).abs() < 40 && (b - blue as i16).abs() < 40
}

fn is_dark(pixel: [u8; 3]) -> bool {
    pixel[0] < 100 && pixel[1] < 100 && pixel[2] < 100
}

/// The picture is the 36px slot, and the header is on that same band to its right.
fn assert_avatar_beside_header(rgb: &[u8], red: u8, green: u8, blue: u8, limit_y: f32) {
    let height = (rgb.len() / 3 / 720) as u32;
    let mut min_x = 720u32;
    let mut max_x = 0u32;
    let mut min_y = height;
    let mut max_y = 0u32;
    let mut count = 0u32;
    for y in 0..height.min(limit_y.ceil() as u32) {
        for x in 0..120 {
            if is_ink(pixel(rgb, x, y), red, green, blue) {
                count += 1;
                min_x = min_x.min(x);
                max_x = max_x.max(x);
                min_y = min_y.min(y);
                max_y = max_y.max(y);
            }
        }
    }
    assert!(count > 100, "avatar image was not drawn");
    let w = max_x - min_x + 1;
    let h = max_y - min_y + 1;
    assert!(
        (30..=42).contains(&w) && (30..=42).contains(&h),
        "avatar slot is {w}x{h}, expected about 36x36"
    );
    let mut beside = 0u32;
    let band_end = (min_y + 16).min(height - 1);
    for y in min_y..=band_end {
        for x in (max_x + 8)..220 {
            if is_dark(pixel(rgb, x, y)) {
                beside += 1;
            }
        }
    }
    assert!(
        beside > 10,
        "header is not beside the avatar (ink {beside} at y {min_y})"
    );
}

/// The first pixels of a row are the gap above its header, not the previous body.
fn assert_gap_is_clear(rgb: &[u8], y: &[f32], h: &[f32]) {
    let height = (rgb.len() / 3 / 720) as u32;
    for index in 1..y.len() {
        let start = y[index].ceil() as u32;
        let end = (start + 4).min(height);
        if h[index] < 8.0 {
            continue;
        }
        for row in start..end {
            for x in 70..560 {
                let pixel = pixel(rgb, x, row);
                assert!(
                    pixel[0] > 230 && pixel[1] > 230 && pixel[2] > 230,
                    "row {index} overlaps the previous body at {x},{row}"
                );
            }
        }
    }
}

fn assert_column_clips_the_url(rgb: &[u8], top: f32, height: f32) {
    let rows = (rgb.len() / 3 / 720) as u32;
    let start = top.ceil() as u32;
    let end = ((top + height).ceil() as u32).min(rows);
    let mut escaped = 0u32;
    for y in start..end {
        for x in 600..640 {
            let pixel = pixel(rgb, x, y);
            if pixel[0] < 245 || pixel[1] < 245 || pixel[2] < 245 {
                escaped += 1;
            }
        }
    }
    assert!(
        escaped == 0,
        "URL pixels ran past the message column ({escaped})"
    );
}
