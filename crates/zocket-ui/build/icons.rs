//! Turns the Rocket.Chat 0.74.3 icon sprite into Slint `Path` layers at build time.
//!
//! The web client draws `<svg class="rc-icon"><use xlink:href="#icon-NAME"/></svg>`
//! with `fill: currentColor`. Each symbol is parsed with usvg (which resolves
//! `<use>`, shapes, arcs and transforms) and every painted path becomes one layer.
//! Layers that paint `currentColor` take the `Icon.tint` at runtime; the few fixed
//! colors in the sprite are kept as they are.
//!
//! Icons are vector paths, not images: no SVG decoding, no textures and no
//! `colorize` render-to-texture pass at runtime.

use std::fmt::Write as _;

/// Sentinel for `currentColor`, so painted layers can be told apart from fixed colors.
const CURRENT: (u8, u8, u8) = (1, 2, 3);

pub struct Layer {
    pub d: String,
    /// Paints something other than white inside the viewBox.
    pub visible: bool,
    pub fill: Option<Paint>,
    pub evenodd: bool,
    pub stroke: Option<Paint>,
    pub stroke_width: f32,
    pub cap: u8,
    pub join: u8,
}

pub struct Paint {
    pub tint: bool,
    pub rgb: (u8, u8, u8),
    pub alpha: f32,
}

pub struct Symbol {
    pub name: String,
    pub view_box: [f32; 4],
    pub layers: Vec<Layer>,
    /// The standalone document the layers were parsed from.
    pub doc: String,
}

pub fn parse_sprite(sprite: &str) -> Vec<Symbol> {
    let defs = section(sprite, "<defs>", "</defs>").unwrap_or_default();
    let mut out: Vec<Symbol> = Vec::new();
    let mut rest = sprite;
    while let Some(start) = rest.find("<symbol") {
        let tail = &rest[start..];
        let open_end = tail.find('>').expect("symbol open tag");
        let close = tail.find("</symbol>").expect("symbol close tag");
        let attrs = &tail[7..open_end];
        let body = &tail[open_end + 1..close];
        rest = &tail[close + 9..];
        let id = attr(attrs, "id").expect("symbol id");
        let name = id.trim_start_matches("icon-").to_string();
        // The sprite defines `sort` and `team` twice; `<use>` resolves to the first.
        if out.iter().any(|symbol| symbol.name == name) {
            continue;
        }
        let view_box = attr(attrs, "viewBox").expect("symbol viewBox");
        let vb: Vec<f32> = view_box
            .split([' ', ','])
            .filter(|part| !part.is_empty())
            .map(|part| part.parse().expect("viewBox number"))
            .collect();
        let view_box = [vb[0], vb[1], vb[2], vb[3]];
        let group_attrs: String = ["fill", "fill-rule", "stroke", "stroke-width"]
            .iter()
            .filter_map(|key| attr(attrs, key).map(|value| format!(" {key}=\"{value}\"")))
            .collect();
        let doc = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" viewBox="{} {} {} {}" width="{}" height="{}" color="#{:02x}{:02x}{:02x}" fill="currentColor"><defs>{defs}</defs><g{group_attrs}>{body}</g></svg>"##,
            view_box[0],
            view_box[1],
            view_box[2],
            view_box[3],
            view_box[2],
            view_box[3],
            CURRENT.0,
            CURRENT.1,
            CURRENT.2,
        );
        let tree = usvg::Tree::from_str(&doc, &usvg::Options::default())
            .unwrap_or_else(|err| panic!("icon {name}: {err}"));
        // With a zero origin and width/height equal to the viewBox, usvg's root
        // transform is the identity, so path coordinates stay in symbol space.
        assert!(
            view_box[0] == 0.0 && view_box[1] == 0.0,
            "icon {name}: viewBox origin must be 0 0"
        );
        let mut layers = Vec::new();
        collect(tree.root(), 1.0, view_box, &mut layers);
        out.push(Symbol {
            name,
            view_box,
            layers,
            doc,
        });
    }
    out
}

fn collect(group: &usvg::Group, opacity: f32, view_box: [f32; 4], layers: &mut Vec<Layer>) {
    let opacity = opacity * group.opacity().get();
    for node in group.children() {
        match node {
            usvg::Node::Group(child) => collect(child, opacity, view_box, layers),
            usvg::Node::Path(path) => {
                if !path.is_visible() {
                    continue;
                }
                let ts = path.abs_transform();
                let Some(data) = path.data().clone().transform(ts) else {
                    continue;
                };
                let d = commands(&data);
                if d.is_empty() {
                    continue;
                }
                let bounds = data.bounds();
                let fill = path
                    .fill()
                    .and_then(|fill| paint(fill.paint(), fill.opacity().get() * opacity));
                let evenodd = path
                    .fill()
                    .map(|fill| fill.rule() == usvg::FillRule::EvenOdd)
                    .unwrap_or(false);
                let (stroke, width, cap, join) = match path.stroke() {
                    Some(stroke) => {
                        let scale = (ts.sx * ts.sy - ts.kx * ts.ky).abs().sqrt();
                        (
                            paint(stroke.paint(), stroke.opacity().get() * opacity),
                            stroke.width().get() * scale,
                            match stroke.linecap() {
                                usvg::LineCap::Butt => 0,
                                usvg::LineCap::Round => 1,
                                usvg::LineCap::Square => 2,
                            },
                            match stroke.linejoin() {
                                usvg::LineJoin::Round => 1,
                                usvg::LineJoin::Bevel => 2,
                                _ => 0,
                            },
                        )
                    }
                    None => (None, 0.0, 0, 0),
                };
                if fill.is_none() && stroke.is_none() {
                    continue;
                }
                let inked = |p: &Option<Paint>| {
                    p.as_ref()
                        .map(|p| p.tint || p.rgb != (255, 255, 255))
                        .unwrap_or(false)
                };
                let visible = (inked(&fill) || inked(&stroke))
                    && bounds.left() < view_box[2]
                    && bounds.top() < view_box[3]
                    && bounds.right() > 0.0
                    && bounds.bottom() > 0.0;
                layers.push(Layer {
                    d,
                    visible,
                    fill,
                    evenodd,
                    stroke,
                    stroke_width: width,
                    cap,
                    join,
                });
            }
            usvg::Node::Image(_) | usvg::Node::Text(_) => {}
        }
    }
}

fn paint(paint: &usvg::Paint, alpha: f32) -> Option<Paint> {
    match paint {
        usvg::Paint::Color(color) => {
            let rgb = (color.red, color.green, color.blue);
            Some(Paint {
                tint: rgb == CURRENT,
                rgb,
                alpha,
            })
        }
        _ => None,
    }
}

fn commands(path: &tiny_skia_path::Path) -> String {
    let mut d = String::new();
    for segment in path.segments() {
        match segment {
            tiny_skia_path::PathSegment::MoveTo(p) => {
                let _ = write!(d, "M{} {}", num(p.x), num(p.y));
            }
            tiny_skia_path::PathSegment::LineTo(p) => {
                let _ = write!(d, "L{} {}", num(p.x), num(p.y));
            }
            tiny_skia_path::PathSegment::QuadTo(a, p) => {
                let _ = write!(d, "Q{} {} {} {}", num(a.x), num(a.y), num(p.x), num(p.y));
            }
            tiny_skia_path::PathSegment::CubicTo(a, b, p) => {
                let _ = write!(
                    d,
                    "C{} {} {} {} {} {}",
                    num(a.x),
                    num(a.y),
                    num(b.x),
                    num(b.y),
                    num(p.x),
                    num(p.y)
                );
            }
            tiny_skia_path::PathSegment::Close => d.push('Z'),
        }
    }
    d
}

fn num(value: f32) -> String {
    let rounded = (value * 1000.0).round() / 1000.0;
    let text = format!("{rounded}");
    if text == "-0" {
        "0".into()
    } else {
        text
    }
}

fn attr(tag: &str, key: &str) -> Option<String> {
    let needle = format!(" {key}=\"");
    let start = tag.find(&needle)? + needle.len();
    let end = tag[start..].find('"')? + start;
    Some(tag[start..end].to_string())
}

fn section(text: &str, open: &str, close: &str) -> Option<String> {
    let start = text.find(open)? + open.len();
    let end = text[start..].find(close)? + start;
    Some(text[start..end].to_string())
}

fn color(paint: &Option<Paint>) -> String {
    match paint {
        Some(p) => format!(
            "#{:02x}{:02x}{:02x}{:02x}",
            p.rgb.0,
            p.rgb.1,
            p.rgb.2,
            (p.alpha.clamp(0.0, 1.0) * 255.0).round() as u8
        ),
        None => "#00000000".into(),
    }
}

fn escape(text: &str) -> String {
    text.replace('\\', "\\\\").replace('"', "\\\"")
}

pub fn slint_source(symbols: &[Symbol]) -> String {
    let mut s = String::new();
    s.push_str("// Generated by build.rs from icons/rocketchat-0.74.3-icons.svg. Do not edit.\n\n");
    s.push_str(
        "export struct IconLayer {\n    d: string,\n    fill: bool,\n    fill-tint: bool,\n    fill-color: color,\n    fill-alpha: float,\n    evenodd: bool,\n    stroke: bool,\n    stroke-tint: bool,\n    stroke-color: color,\n    stroke-alpha: float,\n    sw: float,\n    cap: int,\n    join: int,\n}\n\n",
    );
    s.push_str("export struct IconBox {\n    x: float,\n    y: float,\n    w: float,\n    h: float,\n}\n\n");
    s.push_str("export global IconSet {\n");
    s.push_str("    public pure function box(name: string) -> IconBox {\n");
    for symbol in symbols {
        let [x, y, w, h] = symbol.view_box;
        let _ = writeln!(
            s,
            "        if name == \"{}\" {{ return {{ x: {}, y: {}, w: {}, h: {} }}; }}",
            symbol.name, x, y, w, h
        );
    }
    s.push_str("        return { x: 0, y: 0, w: 1, h: 1 };\n    }\n");
    s.push_str("    public pure function layers(name: string) -> [IconLayer] {\n");
    for symbol in symbols {
        let _ = write!(s, "        if name == \"{}\" {{ return [", symbol.name);
        for (index, layer) in symbol.layers.iter().enumerate() {
            if index > 0 {
                s.push_str(", ");
            }
            let fill_tint = layer.fill.as_ref().map(|p| p.tint).unwrap_or(false);
            let stroke_tint = layer.stroke.as_ref().map(|p| p.tint).unwrap_or(false);
            let fill_alpha = layer.fill.as_ref().map(|p| p.alpha).unwrap_or(1.0);
            let stroke_alpha = layer.stroke.as_ref().map(|p| p.alpha).unwrap_or(1.0);
            let _ = write!(
                s,
                "{{ d: \"{}\", fill: {}, fill-tint: {}, fill-color: {}, fill-alpha: {}, evenodd: {}, stroke: {}, stroke-tint: {}, stroke-color: {}, stroke-alpha: {}, sw: {}, cap: {}, join: {} }}",
                escape(&layer.d),
                layer.fill.is_some(),
                fill_tint,
                color(&layer.fill),
                num(fill_alpha),
                layer.evenodd,
                layer.stroke.is_some(),
                stroke_tint,
                color(&layer.stroke),
                num(stroke_alpha),
                num(layer.stroke_width),
                layer.cap,
                layer.join,
            );
        }
        s.push_str("]; }\n");
    }
    s.push_str("        return [];\n    }\n}\n\n");
    s.push_str(ICON_COMPONENT);
    s
}

/// Standalone SVG per symbol, for comparing the Path layers with resvg in tests.
/// `currentColor` is `#010203`; the root size equals the viewBox size.
pub fn svg_source(symbols: &[Symbol]) -> String {
    let mut s = String::new();
    s.push_str("// Generated by build.rs from icons/rocketchat-0.74.3-icons.svg. Do not edit.\n");
    s.push_str("pub const ICON_SVGS: &[(&str, &str)] = &[\n");
    for symbol in symbols {
        let _ = writeln!(s, "    ({:?}, {:?}),", symbol.name, symbol.doc);
    }
    s.push_str("];\n");
    s
}

pub fn rust_source(symbols: &[Symbol]) -> String {
    let mut s = String::new();
    s.push_str("// Generated by build.rs from icons/rocketchat-0.74.3-icons.svg. Do not edit.\n");
    s.push_str(
        "/// Every symbol id in the 0.74.3 sprite (without the `icon-` prefix), its layer\n",
    );
    s.push_str("/// count, and whether it paints anything but white inside its viewBox.\n");
    s.push_str("pub const ICONS: &[(&str, usize, bool)] = &[\n");
    for symbol in symbols {
        let visible = symbol.layers.iter().any(|layer| layer.visible);
        let _ = writeln!(
            s,
            "    (\"{}\", {}, {}),",
            symbol.name,
            symbol.layers.len(),
            visible
        );
    }
    s.push_str("];\n");
    s
}

/// `.rc-icon` aspect-fits the symbol viewBox into its box (`preserveAspectRatio`
/// defaults to xMidYMid meet), so the paths are scaled by the smaller ratio and centered.
const ICON_COMPONENT: &str = r#"export component Icon inherits Rectangle {
    in property <string> name;
    in property <color> tint: #9ea2a8;
    property <IconBox> vb: IconSet.box(root.name);
    property <float> s: min(root.width / 1px / root.vb.w, root.height / 1px / root.vb.h);
    width: 20px;
    height: 20px;
    clip: true;
    // Slint fits the viewbox into the geometry minus the stroke width, so stroked
    // layers grow by that width to keep the browser's scale.
    for layer in IconSet.layers(root.name): Path {
        property <length> pad: layer.stroke ? layer.sw * root.s * 1px : 0px;
        x: (root.width - root.vb.w * root.s * 1px - self.pad) / 2;
        y: (root.height - root.vb.h * root.s * 1px - self.pad) / 2;
        width: root.vb.w * root.s * 1px + self.pad;
        height: root.vb.h * root.s * 1px + self.pad;
        viewbox-x: root.vb.x;
        viewbox-y: root.vb.y;
        viewbox-width: root.vb.w;
        viewbox-height: root.vb.h;
        commands: layer.d;
        fill: !layer.fill ? transparent : (layer.fill-tint ? root.tint.with-alpha(layer.fill-alpha) : layer.fill-color);
        fill-rule: layer.evenodd ? FillRule.evenodd : FillRule.nonzero;
        stroke: !layer.stroke ? transparent : (layer.stroke-tint ? root.tint.with-alpha(layer.stroke-alpha) : layer.stroke-color);
        stroke-width: self.pad;
        stroke-line-cap: layer.cap == 1 ? LineCap.round : (layer.cap == 2 ? LineCap.square : LineCap.butt);
        stroke-line-join: layer.join == 1 ? LineJoin.round : (layer.join == 2 ? LineJoin.bevel : LineJoin.miter);
    }
}
"#;
