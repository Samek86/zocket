//! Image paste pre-send editor modeled on the enquadre editor window
//! (floating dock + tool tray on a dark stage): select, pen, highlight,
//! arrow, rectangle, text, redact, crop, frame/background, spotlight,
//! numbered step and color picker, plus rotate/flip, zoom, copy/save,
//! paste-as-layer and Windows OCR. Editing only; no screenshot capture.
//! Original implementation written for zocket (see THIRD-PARTY-NOTICES.md).
//!
//! Objects live in document coordinates (base image pixels, possibly
//! negative where an image layer expanded the canvas). The preview and
//! the exported PNG come from the same render path.

use slint::ComponentHandle;
use std::sync::Arc;

use crate::{App, ImageEditorWindow, Shared};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Pen,
    Highlight,
    Arrow,
    Rect,
    Text,
    Redact,
    Spotlight,
    Step,
    Image,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RedactStyle {
    Pixels,
    Blur,
    Black,
}

impl RedactStyle {
    fn id(self) -> &'static str {
        match self {
            RedactStyle::Pixels => "pixels",
            RedactStyle::Blur => "blur",
            RedactStyle::Black => "black",
        }
    }
    fn from_id(id: &str) -> RedactStyle {
        match id {
            "blur" => RedactStyle::Blur,
            "black" => RedactStyle::Black,
            _ => RedactStyle::Pixels,
        }
    }
}

#[derive(Clone)]
pub struct Obj {
    pub kind: Kind,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    /// Pen polyline, or arrow [start, end].
    pub points: Vec<(f32, f32)>,
    pub text: String,
    pub color: String,
    pub size: f32,
    pub number: u32,
    pub redact_style: RedactStyle,
    pub redact_strength: f32,
    pub redact_outside: bool,
    pub layer: Option<Arc<image::RgbaImage>>,
}

impl Obj {
    fn new(kind: Kind, color: &str, size: f32) -> Obj {
        Obj {
            kind,
            x: 0.0,
            y: 0.0,
            w: 0.0,
            h: 0.0,
            points: Vec::new(),
            text: String::new(),
            color: color.to_string(),
            size,
            number: 0,
            redact_style: RedactStyle::Pixels,
            redact_strength: 0.6,
            redact_outside: false,
            layer: None,
        }
    }

    fn bbox(&self) -> (f32, f32, f32, f32) {
        match self.kind {
            Kind::Pen | Kind::Arrow if !self.points.is_empty() => {
                let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
                for (px, py) in &self.points {
                    x0 = x0.min(*px);
                    y0 = y0.min(*py);
                    x1 = x1.max(*px);
                    y1 = y1.max(*py);
                }
                let pad = self.size / 2.0 + 2.0;
                (x0 - pad, y0 - pad, (x1 - x0) + pad * 2.0, (y1 - y0) + pad * 2.0)
            }
            Kind::Text => (self.x, self.y, text_width(self), font_size(self)),
            Kind::Step => {
                let r = step_radius(self.size);
                (self.x - r, self.y - r, r * 2.0, r * 2.0)
            }
            _ => (self.x, self.y, self.w, self.h),
        }
    }

    fn translate(&mut self, dx: f32, dy: f32) {
        self.x += dx;
        self.y += dy;
        for point in &mut self.points {
            point.0 += dx;
            point.1 += dy;
        }
    }

    fn resize(&mut self, old: (f32, f32, f32, f32), new: (f32, f32, f32, f32)) {
        let sx = if old.2 > 0.0 { new.2 / old.2 } else { 1.0 };
        let sy = if old.3 > 0.0 { new.3 / old.3 } else { 1.0 };
        for point in &mut self.points {
            point.0 = new.0 + (point.0 - old.0) * sx;
            point.1 = new.1 + (point.1 - old.1) * sy;
        }
        self.x = new.0;
        self.y = new.1;
        self.w = new.2;
        self.h = new.3;
        if self.kind == Kind::Text || self.kind == Kind::Step {
            self.size = (self.size * sy).clamp(1.0, 48.0);
        }
    }

    fn hit(&self, px: f32, py: f32, tol: f32) -> bool {
        match self.kind {
            Kind::Pen => {
                self.points.len() == 1
                    && segment_distance(px, py, self.points[0], self.points[0]) <= tol + self.size / 2.0
                    || self
                        .points
                        .windows(2)
                        .any(|pair| segment_distance(px, py, pair[0], pair[1]) <= tol + self.size / 2.0)
            }
            Kind::Arrow => {
                self.points.len() == 2
                    && segment_distance(px, py, self.points[0], self.points[1]) <= tol + self.size / 2.0 + 6.0
            }
            Kind::Rect => {
                let reach = tol + self.size / 2.0;
                px >= self.x - reach
                    && px <= self.x + self.w + reach
                    && py >= self.y - reach
                    && py <= self.y + self.h + reach
                    && !(px > self.x + reach
                        && px < self.x + self.w - reach
                        && py > self.y + reach
                        && py < self.y + self.h - reach)
            }
            _ => {
                let (x, y, w, h) = self.bbox();
                px >= x - tol && px <= x + w + tol && py >= y - tol && py <= y + h + tol
            }
        }
    }
}

fn font_size(obj: &Obj) -> f32 {
    obj.size * 5.0
}

fn step_radius(size: f32) -> f32 {
    7.0 + size * 2.0
}

fn text_width(obj: &Obj) -> f32 {
    obj.text
        .lines()
        .map(|line| {
            line.chars()
                .map(|c| {
                    if (c as u32) >= 0x1100 {
                        font_size(obj)
                    } else {
                        font_size(obj) * 0.55
                    }
                })
                .sum::<f32>()
        })
        .fold(font_size(obj), f32::max)
}

fn segment_distance(px: f32, py: f32, a: (f32, f32), b: (f32, f32)) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len2 = dx * dx + dy * dy;
    let t = if len2 <= 0.0 {
        0.0
    } else {
        (((px - a.0) * dx + (py - a.1) * dy) / len2).clamp(0.0, 1.0)
    };
    let (cx, cy) = (a.0 + t * dx, a.1 + t * dy);
    ((px - cx).powi(2) + (py - cy).powi(2)).sqrt()
}

/// Frame background: -1 none (transparent), 0..9 preset, 10 custom.
#[derive(Clone, Debug, PartialEq)]
pub struct Frame {
    pub enabled: bool,
    pub bg: i32,
    pub padding: f32,
    pub radius: f32,
    pub shadow: bool,
    pub gradient: [String; 2],
    pub angle: f32,
}

impl Frame {
    fn for_size(width: u32, height: u32) -> Frame {
        let longest = width.max(height) as f32;
        Frame {
            enabled: false,
            bg: 0,
            padding: (longest * 0.06).clamp(24.0, 400.0).round(),
            radius: (longest * 0.015).clamp(8.0, 120.0).round(),
            shadow: true,
            gradient: ["#5c78ee".into(), "#f5a382".into()],
            angle: 135.0,
        }
    }
}

/// Ten frame background presets (base + two gradient stops), designed
/// for zocket in the spirit of the reference editor's presets.
pub const PRESETS: [(&str, &str, &str); 10] = [
    ("#212759", "#5c78ee", "#f5a382"),
    ("#1a4280", "#4da3f5", "#5cd2e8"),
    ("#0f3a44", "#2e82bc", "#2bc4b2"),
    ("#173c30", "#5ca678", "#dbe094"),
    ("#54213d", "#e07a95", "#f5a382"),
    ("#2a1a5e", "#af52de", "#0a84ff"),
    ("#5e2a1a", "#ff9500", "#ff3b30"),
    ("#123c2a", "#34c759", "#0a84ff"),
    ("#171719", "#3b3b40", "#202023"),
    ("#e8e8ec", "#fafafa", "#ababb4"),
];

#[derive(Clone)]
struct Snapshot {
    base: image::RgbaImage,
    objects: Vec<Obj>,
    crop: Option<(f32, f32, f32, f32)>,
    frame: Frame,
}

pub struct Editor {
    pub base: image::RgbaImage,
    pub room_id: String,
    pub objects: Vec<Obj>,
    pub crop: Option<(f32, f32, f32, f32)>,
    pub frame: Frame,
    pub selected: Option<usize>,
    pub tool: String,
    pub color: String,
    pub highlight_color: String,
    pub size: f32,
    pub redact_style: RedactStyle,
    pub redact_outside: bool,
    pub strength: f32,
    pub crop_aspect: i32,
    pub gradient_stop: usize,
    pub picked_hex: String,
    pub status: String,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    drag: Option<Drag>,
    pub text_edit: Option<TextEdit>,
    sample_return: Option<String>,
}

pub struct TextEdit {
    pub index: Option<usize>,
    pub x: f32,
    pub y: f32,
}

enum Drag {
    Draw { start: (f32, f32), index: usize },
    Move { index: usize, last: (f32, f32), moved: bool },
    Resize { index: usize, corner: usize, orig: Obj },
    CropNew { start: (f32, f32) },
    CropMove { last: (f32, f32) },
    CropResize { corner: usize, fixed: (f32, f32) },
}

fn load_prefs() -> (String, String, f32, RedactStyle, f32) {
    let fallback = || {
        (
            "pen".to_string(),
            "#ff3b30".to_string(),
            4.0,
            RedactStyle::Pixels,
            0.6,
        )
    };
    if cfg!(test) {
        return fallback();
    }
    let Ok(text) = std::fs::read_to_string(crate::hosts::config_dir().join("imgedit.json")) else {
        return fallback();
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else {
        return fallback();
    };
    let tool = value.get("tool").and_then(|v| v.as_str()).unwrap_or("pen").to_string();
    let tool = match tool.as_str() {
        "line" | "circle" => "pen".to_string(),
        "mosaic" => "redact".to_string(),
        other => other.to_string(),
    };
    let color = value
        .get("color")
        .and_then(|v| v.as_str())
        .unwrap_or("#ff3b30")
        .to_string();
    let size = value
        .get("size")
        .or_else(|| value.get("stroke"))
        .and_then(|v| v.as_f64())
        .unwrap_or(4.0) as f32;
    let style = RedactStyle::from_id(
        value.get("redactStyle").and_then(|v| v.as_str()).unwrap_or("pixels"),
    );
    let strength = value.get("strength").and_then(|v| v.as_f64()).unwrap_or(0.6) as f32;
    (tool, color, size.clamp(1.0, 24.0), style, strength.clamp(0.0, 1.0))
}

impl Editor {
    pub fn new(base: image::RgbaImage, room_id: String) -> Editor {
        let (tool, color, size, redact_style, strength) = load_prefs();
        let frame = Frame::for_size(base.width(), base.height());
        Editor {
            base,
            room_id,
            objects: Vec::new(),
            crop: None,
            frame,
            selected: None,
            tool,
            color,
            highlight_color: "#ffcc00".into(),
            size,
            redact_style,
            redact_outside: false,
            strength,
            crop_aspect: 0,
            gradient_stop: 0,
            picked_hex: "#ff3b30".into(),
            status: String::new(),
            undo: Vec::new(),
            redo: Vec::new(),
            drag: None,
            text_edit: None,
            sample_return: None,
        }
    }

    fn save_prefs(&self) {
        if cfg!(test) {
            return;
        }
        let dir = crate::hosts::config_dir();
        let _ = std::fs::create_dir_all(&dir);
        let body = serde_json::json!({
            "tool": self.tool,
            "color": self.color,
            "size": self.size,
            "redactStyle": self.redact_style.id(),
            "strength": self.strength,
        });
        let _ = std::fs::write(dir.join("imgedit.json"), body.to_string());
    }

    pub fn set_tool(&mut self, tool: &str) {
        self.tool = tool.to_string();
        if tool != "select" {
            self.selected = None;
        }
        self.save_prefs();
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot {
            base: self.base.clone(),
            objects: self.objects.clone(),
            crop: self.crop,
            frame: self.frame.clone(),
        }
    }

    fn push_undo(&mut self) {
        self.undo.push(self.snapshot());
        if self.undo.len() > 100 {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    fn restore(&mut self, snap: Snapshot) {
        self.base = snap.base;
        self.objects = snap.objects;
        self.crop = snap.crop;
        self.frame = snap.frame;
        self.selected = None;
        self.text_edit = None;
    }

    pub fn undo(&mut self) {
        if let Some(snap) = self.undo.pop() {
            self.redo.push(self.snapshot());
            self.restore(snap);
        }
    }

    pub fn redo(&mut self) {
        if let Some(snap) = self.redo.pop() {
            self.undo.push(self.snapshot());
            self.restore(snap);
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Visible document bounds: crop (or whole base) expanded by image
    /// layers, in document coordinates.
    pub fn bounds(&self, uncropped: bool) -> (f32, f32, f32, f32) {
        let (mut x0, mut y0, mut x1, mut y1) = if uncropped {
            (0.0, 0.0, self.base.width() as f32, self.base.height() as f32)
        } else {
            match self.crop {
                Some((x, y, w, h)) => (x, y, x + w, y + h),
                None => (0.0, 0.0, self.base.width() as f32, self.base.height() as f32),
            }
        };
        for obj in &self.objects {
            if obj.kind == Kind::Image {
                x0 = x0.min(obj.x);
                y0 = y0.min(obj.y);
                x1 = x1.max(obj.x + obj.w);
                y1 = y1.max(obj.y + obj.h);
            }
        }
        (x0, y0, (x1 - x0).max(1.0), (y1 - y0).max(1.0))
    }

    pub fn output_size(&self) -> (u32, u32) {
        let uncropped = self.tool == "crop";
        let (_, _, w, h) = self.bounds(uncropped);
        let pad = if !uncropped && self.frame.enabled {
            self.frame.padding.round()
        } else {
            0.0
        };
        (
            (w.round() + pad * 2.0).max(1.0) as u32,
            (h.round() + pad * 2.0).max(1.0) as u32,
        )
    }

    /// Output coordinates (what the UI shows) to document coordinates.
    fn to_doc(&self, x: f32, y: f32) -> (f32, f32) {
        let uncropped = self.tool == "crop";
        let (bx, by, _, _) = self.bounds(uncropped);
        let pad = if !uncropped && self.frame.enabled {
            self.frame.padding.round()
        } else {
            0.0
        };
        (x - pad + bx, y - pad + by)
    }

    fn to_output(&self, x: f32, y: f32) -> (f32, f32) {
        let uncropped = self.tool == "crop";
        let (bx, by, _, _) = self.bounds(uncropped);
        let pad = if !uncropped && self.frame.enabled {
            self.frame.padding.round()
        } else {
            0.0
        };
        (x - bx + pad, y - by + pad)
    }

    pub fn selection_output(&self) -> Option<(f32, f32, f32, f32)> {
        let index = self.selected?;
        let obj = self.objects.get(index)?;
        let (x, y, w, h) = obj.bbox();
        let (ox, oy) = self.to_output(x, y);
        Some((ox, oy, w, h))
    }

    pub fn crop_output(&self) -> (f32, f32, f32, f32) {
        let (x, y, w, h) = self
            .crop
            .unwrap_or((0.0, 0.0, self.base.width() as f32, self.base.height() as f32));
        let (ox, oy) = self.to_output(x, y);
        (ox, oy, w, h)
    }

    fn hit_index(&self, x: f32, y: f32) -> Option<usize> {
        self.objects.iter().rposition(|obj| obj.hit(x, y, 6.0))
    }

    fn corner_at(&self, px: f32, py: f32) -> Option<usize> {
        let index = self.selected?;
        let obj = self.objects.get(index)?;
        if obj.kind == Kind::Arrow && obj.points.len() == 2 {
            for (i, point) in obj.points.iter().enumerate() {
                if (px - point.0).abs() <= 8.0 && (py - point.1).abs() <= 8.0 {
                    return Some(i);
                }
            }
            return None;
        }
        let (x, y, w, h) = obj.bbox();
        let corners = [(x, y), (x + w, y), (x + w, y + h), (x, y + h)];
        corners
            .iter()
            .position(|(cx, cy)| (px - cx).abs() <= 8.0 && (py - cy).abs() <= 8.0)
    }

    fn next_step_number(&self) -> u32 {
        self.objects
            .iter()
            .filter(|obj| obj.kind == Kind::Step)
            .map(|obj| obj.number)
            .max()
            .unwrap_or(0)
            + 1
    }

    pub fn pointer(&mut self, phase: i32, out_x: f32, out_y: f32, shift: bool) {
        let (x, y) = self.to_doc(out_x, out_y);
        match phase {
            0 => self.down(x, y),
            1 => self.moved(x, y, shift),
            2 => self.up(),
            3 => self.double_click(x, y),
            _ => {}
        }
    }

    fn down(&mut self, x: f32, y: f32) {
        match self.tool.as_str() {
            "picker" => {
                if let Some(hex) = self.sample_color(x, y) {
                    self.picked_hex = hex.clone();
                    self.color = hex.clone();
                    copy_text(&hex);
                    self.status = format!("{hex} をコピーしました");
                    if let Some(back) = self.sample_return.take() {
                        self.tool = back;
                    }
                }
            }
            "select" => {
                if let Some(corner) = self.corner_at(x, y) {
                    let index = self.selected.unwrap();
                    self.push_undo();
                    self.drag = Some(Drag::Resize {
                        index,
                        corner,
                        orig: self.objects[index].clone(),
                    });
                    return;
                }
                match self.hit_index(x, y) {
                    Some(index) => {
                        self.selected = Some(index);
                        self.push_undo();
                        self.drag = Some(Drag::Move {
                            index,
                            last: (x, y),
                            moved: false,
                        });
                    }
                    None => self.selected = None,
                }
            }
            "crop" => {
                let (cx, cy, cw, ch) = self
                    .crop
                    .unwrap_or((0.0, 0.0, self.base.width() as f32, self.base.height() as f32));
                let corners = [(cx, cy), (cx + cw, cy), (cx + cw, cy + ch), (cx, cy + ch)];
                if let Some(corner) = corners
                    .iter()
                    .position(|(px, py)| (x - px).abs() <= 10.0 && (y - py).abs() <= 10.0)
                {
                    self.push_undo();
                    let fixed = corners[(corner + 2) % 4];
                    self.drag = Some(Drag::CropResize { corner, fixed });
                } else if x > cx && x < cx + cw && y > cy && y < cy + ch && self.crop.is_some() {
                    self.push_undo();
                    self.drag = Some(Drag::CropMove { last: (x, y) });
                } else {
                    self.push_undo();
                    self.crop = Some((x, y, 0.0, 0.0));
                    self.drag = Some(Drag::CropNew { start: (x, y) });
                }
            }
            "text" => {
                if let Some(index) = self.hit_index(x, y) {
                    if self.objects[index].kind == Kind::Text {
                        self.selected = Some(index);
                        let obj = &self.objects[index];
                        self.text_edit = Some(TextEdit {
                            index: Some(index),
                            x: obj.x,
                            y: obj.y,
                        });
                        return;
                    }
                }
                self.text_edit = Some(TextEdit {
                    index: None,
                    x,
                    y,
                });
            }
            "step" => {
                self.push_undo();
                let mut obj = Obj::new(Kind::Step, &self.color, self.size);
                obj.x = x;
                obj.y = y;
                obj.number = self.next_step_number();
                self.objects.push(obj);
                self.selected = Some(self.objects.len() - 1);
            }
            "frame" => {}
            tool => {
                let kind = match tool {
                    "pen" => Kind::Pen,
                    "highlight" => Kind::Highlight,
                    "arrow" => Kind::Arrow,
                    "rect" => Kind::Rect,
                    "redact" => Kind::Redact,
                    "spotlight" => Kind::Spotlight,
                    _ => return,
                };
                self.push_undo();
                let color = if kind == Kind::Highlight {
                    self.highlight_color.clone()
                } else {
                    self.color.clone()
                };
                let mut obj = Obj::new(kind, &color, self.size);
                obj.x = x;
                obj.y = y;
                obj.points = vec![(x, y), (x, y)];
                if kind == Kind::Redact {
                    obj.redact_style = self.redact_style;
                    obj.redact_outside = self.redact_outside;
                    obj.redact_strength = self.strength;
                }
                self.objects.push(obj);
                let index = self.objects.len() - 1;
                self.selected = Some(index);
                self.drag = Some(Drag::Draw {
                    start: (x, y),
                    index,
                });
            }
        }
    }

    fn aspect_ratio(&self) -> Option<f32> {
        match self.crop_aspect {
            1 => Some(1.0),
            2 => Some(4.0 / 3.0),
            3 => Some(16.0 / 9.0),
            4 => Some(9.0 / 16.0),
            _ => None,
        }
    }

    fn constrain_aspect(&self, start: (f32, f32), x: f32, y: f32) -> (f32, f32) {
        match self.aspect_ratio() {
            Some(ratio) => {
                let dx = x - start.0;
                let dy = y - start.1;
                if dx.abs() / ratio >= dy.abs() {
                    (x, start.1 + (dx.abs() / ratio).copysign(dy))
                } else {
                    (start.0 + (dy.abs() * ratio).copysign(dx), y)
                }
            }
            None => (x, y),
        }
    }

    fn moved(&mut self, x: f32, y: f32, shift: bool) {
        match &mut self.drag {
            Some(Drag::Draw { start, index }) => {
                let (start, index) = (*start, *index);
                let obj = &mut self.objects[index];
                match obj.kind {
                    Kind::Pen => {
                        if let Some(last) = obj.points.last() {
                            if (x - last.0).hypot(y - last.1) >= 1.5 {
                                obj.points.push((x, y));
                            }
                        }
                    }
                    Kind::Arrow => {
                        let (mut ex, mut ey) = (x, y);
                        if shift {
                            // Snap to 45-degree steps.
                            let dx = ex - start.0;
                            let dy = ey - start.1;
                            let angle = (dy.atan2(dx) / std::f32::consts::FRAC_PI_4).round()
                                * std::f32::consts::FRAC_PI_4;
                            let len = dx.hypot(dy);
                            ex = start.0 + len * angle.cos();
                            ey = start.1 + len * angle.sin();
                        }
                        obj.points = vec![start, (ex, ey)];
                    }
                    _ => {
                        let (mut ex, mut ey) = (x, y);
                        if shift {
                            let side = (ex - start.0).abs().max((ey - start.1).abs());
                            ex = start.0 + side.copysign(ex - start.0);
                            ey = start.1 + side.copysign(ey - start.1);
                        }
                        obj.x = start.0.min(ex);
                        obj.y = start.1.min(ey);
                        obj.w = (ex - start.0).abs();
                        obj.h = (ey - start.1).abs();
                    }
                }
            }
            Some(Drag::Move { index, last, moved }) => {
                let (dx, dy) = (x - last.0, y - last.1);
                if dx != 0.0 || dy != 0.0 {
                    *moved = true;
                    self.objects[*index].translate(dx, dy);
                    *last = (x, y);
                }
            }
            Some(Drag::Resize { index, corner, orig }) => {
                let (index, corner, orig) = (*index, *corner, orig.clone());
                let obj = &mut self.objects[index];
                if obj.kind == Kind::Arrow && obj.points.len() == 2 {
                    obj.points[corner.min(1)] = (x, y);
                } else {
                    let old = orig.bbox();
                    let corners = [
                        (old.0, old.1),
                        (old.0 + old.2, old.1),
                        (old.0 + old.2, old.1 + old.3),
                        (old.0, old.1 + old.3),
                    ];
                    let fixed = corners[(corner + 2) % 4];
                    let mut new = (
                        fixed.0.min(x),
                        fixed.1.min(y),
                        (x - fixed.0).abs().max(2.0),
                        (y - fixed.1).abs().max(2.0),
                    );
                    if orig.kind == Kind::Image {
                        // Keep the bitmap aspect ratio.
                        let ratio = if old.3 > 0.0 { old.2 / old.3 } else { 1.0 };
                        if new.2 / ratio >= new.3 {
                            new.3 = new.2 / ratio;
                        } else {
                            new.2 = new.3 * ratio;
                        }
                        new.0 = if x < fixed.0 { fixed.0 - new.2 } else { fixed.0 };
                        new.1 = if y < fixed.1 { fixed.1 - new.3 } else { fixed.1 };
                    }
                    let mut resized = orig.clone();
                    resized.resize(old, new);
                    *obj = resized;
                }
            }
            Some(Drag::CropNew { start }) => {
                let start = *start;
                let (ex, ey) = self.constrain_aspect(start, x, y);
                self.crop = Some((
                    start.0.min(ex),
                    start.1.min(ey),
                    (ex - start.0).abs(),
                    (ey - start.1).abs(),
                ));
            }
            Some(Drag::CropMove { last }) => {
                let (dx, dy) = (x - last.0, y - last.1);
                if let Some((cx, cy, cw, ch)) = self.crop {
                    self.crop = Some((cx + dx, cy + dy, cw, ch));
                }
                *last = (x, y);
            }
            Some(Drag::CropResize { fixed, .. }) => {
                let fixed = *fixed;
                let (ex, ey) = self.constrain_aspect(fixed, x, y);
                self.crop = Some((
                    fixed.0.min(ex),
                    fixed.1.min(ey),
                    (ex - fixed.0).abs().max(1.0),
                    (ey - fixed.1).abs().max(1.0),
                ));
            }
            None => {}
        }
    }

    fn up(&mut self) {
        match self.drag.take() {
            Some(Drag::Draw { index, .. }) => {
                let keep = {
                    let obj = &self.objects[index];
                    match obj.kind {
                        Kind::Pen => obj.points.len() >= 2,
                        Kind::Arrow => {
                            obj.points.len() == 2
                                && (obj.points[1].0 - obj.points[0].0)
                                    .hypot(obj.points[1].1 - obj.points[0].1)
                                    >= 2.0
                        }
                        _ => obj.w >= 2.0 && obj.h >= 2.0,
                    }
                };
                if !keep {
                    self.objects.remove(index);
                    self.selected = None;
                    self.undo.pop();
                }
            }
            Some(Drag::Move { moved, .. }) => {
                if !moved {
                    self.undo.pop();
                }
            }
            Some(Drag::CropNew { .. }) => {
                if let Some((_, _, w, h)) = self.crop {
                    if w < 2.0 || h < 2.0 {
                        self.crop = None;
                        self.undo.pop();
                    }
                }
            }
            _ => {}
        }
    }

    fn double_click(&mut self, x: f32, y: f32) {
        if let Some(index) = self.hit_index(x, y) {
            if self.objects[index].kind == Kind::Text {
                self.selected = Some(index);
                let obj = &self.objects[index];
                self.text_edit = Some(TextEdit {
                    index: Some(index),
                    x: obj.x,
                    y: obj.y,
                });
            }
        }
    }

    pub fn commit_text(&mut self, text: &str) {
        let Some(edit) = self.text_edit.take() else {
            return;
        };
        let text = text.trim().to_string();
        match edit.index {
            Some(index) => {
                if text.is_empty() {
                    self.push_undo();
                    self.objects.remove(index);
                    self.selected = None;
                } else if self.objects[index].text != text {
                    self.push_undo();
                    self.objects[index].text = text;
                }
            }
            None => {
                if !text.is_empty() {
                    self.push_undo();
                    let mut obj = Obj::new(Kind::Text, &self.color, self.size);
                    obj.x = edit.x;
                    obj.y = edit.y;
                    obj.text = text;
                    self.objects.push(obj);
                    self.selected = Some(self.objects.len() - 1);
                }
            }
        }
    }

    pub fn apply_color(&mut self, color: &str) {
        if self.tool == "frame" {
            self.push_undo();
            self.frame.enabled = true;
            self.frame.bg = 10;
            self.frame.gradient[self.gradient_stop] = color.to_string();
            return;
        }
        if self.tool == "highlight" {
            self.highlight_color = color.to_string();
        } else {
            self.color = color.to_string();
        }
        self.picked_hex = color.to_string();
        if let Some(index) = self.selected {
            if self.objects[index].color != color
                && !matches!(
                    self.objects[index].kind,
                    Kind::Redact | Kind::Spotlight | Kind::Image
                )
            {
                self.push_undo();
                self.objects[index].color = color.to_string();
            }
        }
        self.save_prefs();
    }

    pub fn apply_slider(&mut self, name: &str, value: f32) {
        match name {
            "size" => {
                self.size = 1.0 + value.clamp(0.0, 1.0) * 23.0;
                if let Some(index) = self.selected {
                    self.objects[index].size = self.size;
                }
                self.save_prefs();
            }
            "strength" => {
                self.strength = value.clamp(0.0, 1.0);
                if let Some(index) = self.selected {
                    if self.objects[index].kind == Kind::Redact {
                        self.objects[index].redact_strength = self.strength;
                    }
                }
                self.save_prefs();
            }
            "padding" => {
                self.frame.enabled = true;
                self.frame.padding = (value.clamp(0.0, 1.0) * 400.0).round();
            }
            "radius" => {
                self.frame.enabled = true;
                self.frame.radius = (value.clamp(0.0, 1.0) * 120.0).round();
            }
            "angle" => {
                self.frame.enabled = true;
                self.frame.bg = 10;
                self.frame.angle = value.clamp(0.0, 1.0) * 360.0;
            }
            "hsv-h" | "hsv-s" | "hsv-v" => {
                let current = if self.tool == "frame" {
                    self.frame.gradient[self.gradient_stop].clone()
                } else {
                    self.color.clone()
                };
                let (mut h, mut s, mut v) = hex_to_hsv(&current);
                match name {
                    "hsv-h" => h = value.clamp(0.0, 1.0),
                    "hsv-s" => s = value.clamp(0.0, 1.0),
                    _ => v = value.clamp(0.0, 1.0),
                }
                let hex = hsv_to_hex(h, s, v);
                if self.tool == "frame" {
                    self.frame.enabled = true;
                    self.frame.bg = 10;
                    self.frame.gradient[self.gradient_stop] = hex;
                } else if self.tool == "highlight" {
                    self.highlight_color = hex.clone();
                    self.picked_hex = hex;
                } else {
                    self.color = hex.clone();
                    self.picked_hex = hex;
                    if let Some(index) = self.selected {
                        self.objects[index].color = self.color.clone();
                    }
                }
            }
            _ => {}
        }
    }

    pub fn current_color(&self) -> String {
        if self.tool == "frame" {
            return self.frame.gradient[self.gradient_stop].clone();
        }
        if let Some(index) = self.selected {
            if self.tool == "select" {
                return self.objects[index].color.clone();
            }
        }
        if self.tool == "highlight" {
            self.highlight_color.clone()
        } else {
            self.color.clone()
        }
    }

    pub fn sample_color(&self, x: f32, y: f32) -> Option<String> {
        let rendered = self.render(false)?;
        let (bx, by, _, _) = self.bounds(false);
        let pad = if self.frame.enabled {
            self.frame.padding.round()
        } else {
            0.0
        };
        let px = (x - bx + pad).round() as i64;
        let py = (y - by + pad).round() as i64;
        if px < 0 || py < 0 || px >= rendered.width() as i64 || py >= rendered.height() as i64 {
            return None;
        }
        let pixel = rendered.get_pixel(px as u32, py as u32).0;
        Some(format!("#{:02x}{:02x}{:02x}", pixel[0], pixel[1], pixel[2]))
    }

    pub fn hover(&mut self, out_x: f32, out_y: f32) {
        if self.tool != "picker" {
            return;
        }
        let (x, y) = self.to_doc(out_x, out_y);
        // Sample the base image directly: hover must stay cheap.
        let px = x.round() as i64;
        let py = y.round() as i64;
        if px >= 0 && py >= 0 && px < self.base.width() as i64 && py < self.base.height() as i64 {
            let pixel = self.base.get_pixel(px as u32, py as u32).0;
            self.picked_hex = format!("#{:02x}{:02x}{:02x}", pixel[0], pixel[1], pixel[2]);
        }
    }

    pub fn act(&mut self, action: &str) {
        match action {
            "undo" => self.undo(),
            "redo" => self.redo(),
            "delete" => {
                if let Some(index) = self.selected.take() {
                    self.push_undo();
                    self.objects.remove(index);
                }
            }
            "duplicate" => {
                if let Some(index) = self.selected {
                    self.push_undo();
                    let mut copy = self.objects[index].clone();
                    copy.translate(16.0, 16.0);
                    if copy.kind == Kind::Step {
                        copy.number = self.next_step_number();
                    }
                    self.objects.push(copy);
                    self.selected = Some(self.objects.len() - 1);
                }
            }
            "forward" => self.reorder(1),
            "backward" => self.reorder(-1),
            "rotate" => self.rotate(),
            "flip" => self.flip(),
            "reset-orient" => {
                self.push_undo();
                self.crop = None;
                self.status = "切り抜きをリセットしました".into();
            }
            "redact-outside" => {
                self.redact_outside = !self.redact_outside;
                if let Some(index) = self.selected {
                    if self.objects[index].kind == Kind::Redact {
                        self.push_undo();
                        self.objects[index].redact_outside = self.redact_outside;
                    }
                }
            }
            "frame-on" => {
                self.push_undo();
                self.frame.enabled = !self.frame.enabled;
            }
            "frame-shadow" => {
                self.push_undo();
                self.frame.enabled = true;
                self.frame.shadow = !self.frame.shadow;
            }
            "sample-color" => {
                self.sample_return = Some(self.tool.clone());
                self.tool = "picker".into();
                self.status = "色を拾うピクセルをクリックしてください".into();
            }
            "copy-hex" => {
                copy_text(&self.picked_hex);
                self.status = format!("{} をコピーしました", self.picked_hex);
            }
            _ => {
                if let Some(style) = action.strip_prefix("redact-style:") {
                    self.redact_style = RedactStyle::from_id(style);
                    if let Some(index) = self.selected {
                        if self.objects[index].kind == Kind::Redact {
                            self.push_undo();
                            self.objects[index].redact_style = self.redact_style;
                        }
                    }
                    self.save_prefs();
                } else if let Some(aspect) = action.strip_prefix("crop-aspect:") {
                    self.crop_aspect = aspect.parse().unwrap_or(0);
                    if let (Some(ratio), Some((cx, cy, cw, ch))) =
                        (self.aspect_ratio(), self.crop)
                    {
                        self.push_undo();
                        let area = cw * ch;
                        let w = (area * ratio).sqrt();
                        let h = w / ratio;
                        self.crop = Some((cx + (cw - w) / 2.0, cy + (ch - h) / 2.0, w, h));
                    }
                } else if let Some(bg) = action.strip_prefix("frame-bg:") {
                    self.push_undo();
                    self.frame.enabled = true;
                    self.frame.bg = bg.parse().unwrap_or(0);
                } else if let Some(stop) = action.strip_prefix("gradient-stop:") {
                    self.gradient_stop = stop.parse::<usize>().unwrap_or(0).min(1);
                } else if let Some(nudge) = action.strip_prefix("nudge-") {
                    let (dx, dy) = match nudge {
                        "left" => (-1.0, 0.0),
                        "right" => (1.0, 0.0),
                        "up" => (0.0, -1.0),
                        "down" => (0.0, 1.0),
                        "left-10" => (-10.0, 0.0),
                        "right-10" => (10.0, 0.0),
                        "up-10" => (0.0, -10.0),
                        "down-10" => (0.0, 10.0),
                        _ => (0.0, 0.0),
                    };
                    if let Some(index) = self.selected {
                        self.objects[index].translate(dx, dy);
                    }
                }
            }
        }
    }

    fn reorder(&mut self, delta: i32) {
        let Some(index) = self.selected else { return };
        let target = index as i32 + delta;
        if target < 0 || target >= self.objects.len() as i32 {
            return;
        }
        self.push_undo();
        self.objects.swap(index, target as usize);
        self.selected = Some(target as usize);
    }

    fn rotate(&mut self) {
        self.push_undo();
        let height = self.base.height() as f32;
        self.base = image::imageops::rotate90(&self.base);
        for obj in &mut self.objects {
            let map = |(x, y): (f32, f32)| (height - y, x);
            let (x, y) = map((obj.x, obj.y));
            match obj.kind {
                Kind::Text | Kind::Step => {
                    obj.x = x;
                    obj.y = y;
                }
                Kind::Pen | Kind::Arrow => {
                    obj.points = obj.points.iter().map(|p| map(*p)).collect();
                }
                _ => {
                    let (old_x, old_y, old_w, old_h) = (obj.x, obj.y, obj.w, obj.h);
                    obj.x = height - (old_y + old_h);
                    obj.y = old_x;
                    obj.w = old_h;
                    obj.h = old_w;
                    let _ = (x, y);
                }
            }
        }
        if let Some((cx, cy, cw, ch)) = self.crop {
            self.crop = Some((height - (cy + ch), cx, ch, cw));
        }
        self.selected = None;
    }

    fn flip(&mut self) {
        self.push_undo();
        let width = self.base.width() as f32;
        self.base = image::imageops::flip_horizontal(&self.base);
        for obj in &mut self.objects {
            match obj.kind {
                Kind::Text | Kind::Step => obj.x = width - obj.x,
                Kind::Pen | Kind::Arrow => {
                    for point in &mut obj.points {
                        point.0 = width - point.0;
                    }
                }
                _ => obj.x = width - (obj.x + obj.w),
            }
        }
        if let Some((cx, cy, cw, ch)) = self.crop {
            self.crop = Some((width - (cx + cw), cy, cw, ch));
        }
        self.selected = None;
    }

    pub fn paste_layer(&mut self, pixels: image::RgbaImage) {
        self.push_undo();
        let (bw, bh) = (self.base.width() as f32, self.base.height() as f32);
        let (lw, lh) = (pixels.width() as f32, pixels.height() as f32);
        let scale = (2.0 * bw / lw).min(2.0 * bh / lh).min(1.0);
        let (w, h) = ((lw * scale).round().max(1.0), (lh * scale).round().max(1.0));
        let mut obj = Obj::new(Kind::Image, "#000000", 0.0);
        obj.x = ((bw - w) / 2.0).round();
        obj.y = ((bh - h) / 2.0).round();
        obj.w = w;
        obj.h = h;
        obj.layer = Some(Arc::new(pixels));
        self.objects.push(obj);
        self.selected = Some(self.objects.len() - 1);
        self.tool = "select".into();
        self.status = "画像レイヤーを貼り付けました".into();
    }

    /// Compose the document. `uncropped` renders the whole base without
    /// crop/frame (crop tool stage).
    pub fn render(&self, uncropped: bool) -> Option<image::RgbaImage> {
        let (bx, by, bw, bh) = self.bounds(uncropped);
        let (cw, ch) = (bw.round().max(1.0) as u32, bh.round().max(1.0) as u32);
        let mut canvas = image::RgbaImage::new(cw, ch);
        image::imageops::overlay(
            &mut canvas,
            &self.base,
            (-bx).round() as i64,
            (-by).round() as i64,
        );
        for obj in &self.objects {
            match obj.kind {
                Kind::Redact => redact(&mut canvas, obj, (bx, by)),
                Kind::Image => {
                    if let Some(layer) = &obj.layer {
                        let resized = image::imageops::resize(
                            layer.as_ref(),
                            obj.w.round().max(1.0) as u32,
                            obj.h.round().max(1.0) as u32,
                            image::imageops::FilterType::Triangle,
                        );
                        image::imageops::overlay(
                            &mut canvas,
                            &resized,
                            (obj.x - bx).round() as i64,
                            (obj.y - by).round() as i64,
                        );
                    }
                }
                _ => {
                    let svg = format!(
                        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{cw}\" height=\"{ch}\" viewBox=\"0 0 {cw} {ch}\">{}</svg>",
                        obj_svg(obj, (bx, by), (cw, ch))
                    );
                    let overlay = render_svg(&svg, cw, ch)?;
                    image::imageops::overlay(&mut canvas, &overlay, 0, 0);
                }
            }
        }
        if uncropped || !self.frame.enabled {
            return Some(canvas);
        }
        Some(apply_frame(canvas, &self.frame))
    }

    pub fn render_png(&self) -> Option<Vec<u8>> {
        let rendered = self.render(false)?;
        let mut bytes = Vec::new();
        image::DynamicImage::ImageRgba8(rendered)
            .write_to(&mut std::io::Cursor::new(&mut bytes), image::ImageFormat::Png)
            .ok()?;
        Some(bytes)
    }

    pub fn preview_image(&self) -> slint::Image {
        let uncropped = self.tool == "crop";
        let rendered = self
            .render(uncropped)
            .unwrap_or_else(|| image::RgbaImage::new(1, 1));
        let scale = (1600.0f32 / rendered.width().max(rendered.height()) as f32).min(1.0);
        let shown = if scale < 1.0 {
            image::imageops::resize(
                &rendered,
                ((rendered.width() as f32 * scale) as u32).max(1),
                ((rendered.height() as f32 * scale) as u32).max(1),
                image::imageops::FilterType::Triangle,
            )
        } else {
            rendered
        };
        slint::Image::from_rgba8(slint::SharedPixelBuffer::clone_from_slice(
            shown.as_raw(),
            shown.width(),
            shown.height(),
        ))
    }
}

fn apply_frame(content: image::RgbaImage, frame: &Frame) -> image::RgbaImage {
    let pad = frame.padding.round().max(0.0) as u32;
    let (ow, oh) = (content.width() + pad * 2, content.height() + pad * 2);
    let mut out = image::RgbaImage::new(ow, oh);
    if frame.bg >= 0 {
        let background = frame_background(frame, ow, oh);
        image::imageops::overlay(&mut out, &background, 0, 0);
    }
    if frame.shadow && pad > 0 {
        // Soft shadow: blurred dark rounded rect under the content.
        let mut shadow = image::RgbaImage::new(content.width(), content.height());
        for pixel in shadow.pixels_mut() {
            *pixel = image::Rgba([0, 0, 0, 110]);
        }
        let shadow = rounded_mask(shadow, frame.radius);
        let shadow = image::imageops::blur(&shadow, (pad as f32 * 0.18).clamp(2.0, 24.0));
        image::imageops::overlay(
            &mut out,
            &shadow,
            pad as i64,
            pad as i64 + (pad as f32 * 0.12) as i64,
        );
    }
    let content = rounded_mask(content, frame.radius);
    image::imageops::overlay(&mut out, &content, pad as i64, pad as i64);
    out
}

fn rounded_mask(mut image: image::RgbaImage, radius: f32) -> image::RgbaImage {
    let r = radius.min(image.width().min(image.height()) as f32 / 2.0);
    if r < 1.0 {
        return image;
    }
    let (w, h) = (image.width() as f32, image.height() as f32);
    for (x, y, pixel) in image.enumerate_pixels_mut() {
        let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
        let cx = px.clamp(r, w - r);
        let cy = py.clamp(r, h - r);
        let dist = (px - cx).hypot(py - cy);
        if dist > r {
            pixel.0[3] = 0;
        } else if dist > r - 1.0 {
            pixel.0[3] = (pixel.0[3] as f32 * (r - dist)).clamp(0.0, 255.0) as u8;
        }
    }
    image
}

fn parse_hex(hex: &str) -> [u8; 3] {
    let hex = hex.trim_start_matches('#');
    let value = u32::from_str_radix(hex, 16).unwrap_or(0);
    [
        ((value >> 16) & 0xff) as u8,
        ((value >> 8) & 0xff) as u8,
        (value & 0xff) as u8,
    ]
}

fn frame_background(frame: &Frame, width: u32, height: u32) -> image::RgbaImage {
    let (base, stop_a, stop_b, angle) = if frame.bg >= 10 {
        (
            frame.gradient[0].clone(),
            frame.gradient[0].clone(),
            frame.gradient[1].clone(),
            frame.angle,
        )
    } else {
        let preset = PRESETS[(frame.bg.max(0) as usize).min(9)];
        (preset.0.into(), preset.1.into(), preset.2.into(), 135.0)
    };
    let base = parse_hex(&base);
    let a = parse_hex(&stop_a);
    let b = parse_hex(&stop_b);
    let rad = angle.to_radians();
    let (dx, dy) = (rad.sin(), -rad.cos());
    image::RgbaImage::from_fn(width, height, |x, y| {
        let u = x as f32 / width.max(1) as f32 - 0.5;
        let v = y as f32 / height.max(1) as f32 - 0.5;
        let t = (u * dx + v * dy + 0.5).clamp(0.0, 1.0);
        // Two soft blobs over the base, like a mesh gradient.
        let blob = |cx: f32, cy: f32| {
            let d = ((u + 0.5 - cx) * 1.4).hypot((v + 0.5 - cy) * 1.4);
            (1.0 - d).clamp(0.0, 1.0).powf(1.6) * 0.85
        };
        let mut rgb = [base[0] as f32, base[1] as f32, base[2] as f32];
        for (stop, weight) in [(a, blob(0.08, 0.08)), (b, blob(0.94, 0.92))] {
            for i in 0..3 {
                rgb[i] = rgb[i] * (1.0 - weight) + stop[i] as f32 * weight;
            }
        }
        let _ = t;
        image::Rgba([rgb[0] as u8, rgb[1] as u8, rgb[2] as u8, 255])
    })
}

fn redact(canvas: &mut image::RgbaImage, obj: &Obj, origin: (f32, f32)) {
    let (cw, ch) = (canvas.width() as i64, canvas.height() as i64);
    let x0 = ((obj.x - origin.0).round() as i64).clamp(0, cw);
    let y0 = ((obj.y - origin.1).round() as i64).clamp(0, ch);
    let x1 = ((obj.x + obj.w - origin.0).round() as i64).clamp(0, cw);
    let y1 = ((obj.y + obj.h - origin.1).round() as i64).clamp(0, ch);
    let inside = |x: i64, y: i64| x >= x0 && x < x1 && y >= y0 && y < y1;
    let affected = |x: i64, y: i64| inside(x, y) != obj.redact_outside;
    match obj.redact_style {
        RedactStyle::Black => {
            for y in 0..ch {
                for x in 0..cw {
                    if affected(x, y) {
                        canvas.put_pixel(x as u32, y as u32, image::Rgba([0, 0, 0, 255]));
                    }
                }
            }
        }
        RedactStyle::Pixels => {
            let block = (4.0 + obj.redact_strength * 44.0).round() as i64;
            let source = canvas.clone();
            let mut by = 0;
            while by < ch {
                let mut bx = 0;
                while bx < cw {
                    let (mut r, mut g, mut b, mut a, mut n) = (0u64, 0u64, 0u64, 0u64, 0u64);
                    for yy in by..(by + block).min(ch) {
                        for xx in bx..(bx + block).min(cw) {
                            let px = source.get_pixel(xx as u32, yy as u32).0;
                            r += px[0] as u64;
                            g += px[1] as u64;
                            b += px[2] as u64;
                            a += px[3] as u64;
                            n += 1;
                        }
                    }
                    if n > 0 {
                        let avg =
                            image::Rgba([(r / n) as u8, (g / n) as u8, (b / n) as u8, (a / n) as u8]);
                        for yy in by..(by + block).min(ch) {
                            for xx in bx..(bx + block).min(cw) {
                                if affected(xx, yy) {
                                    canvas.put_pixel(xx as u32, yy as u32, avg);
                                }
                            }
                        }
                    }
                    bx += block;
                }
                by += block;
            }
        }
        RedactStyle::Blur => {
            let sigma = 1.0 + obj.redact_strength * 19.0;
            let blurred = image::imageops::blur(canvas, sigma);
            for y in 0..ch {
                for x in 0..cw {
                    if affected(x, y) {
                        canvas.put_pixel(
                            x as u32,
                            y as u32,
                            *blurred.get_pixel(x as u32, y as u32),
                        );
                    }
                }
            }
        }
    }
}

fn escape_xml(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn obj_svg(obj: &Obj, origin: (f32, f32), canvas: (u32, u32)) -> String {
    let (ox, oy) = origin;
    let color = &obj.color;
    let size = obj.size;
    match obj.kind {
        Kind::Redact | Kind::Image => String::new(),
        Kind::Pen => {
            let points: Vec<String> = obj
                .points
                .iter()
                .map(|(x, y)| format!("{:.1},{:.1}", x - ox, y - oy))
                .collect();
            if points.len() < 2 {
                return String::new();
            }
            format!(
                "<polyline points=\"{}\" fill=\"none\" stroke=\"{color}\" stroke-width=\"{size}\" stroke-linecap=\"round\" stroke-linejoin=\"round\"/>",
                points.join(" ")
            )
        }
        Kind::Highlight => format!(
            "<rect x=\"{:.1}\" y=\"{:.1}\" width=\"{:.1}\" height=\"{:.1}\" fill=\"{color}\" fill-opacity=\"0.35\"/>",
            obj.x - ox,
            obj.y - oy,
            obj.w,
            obj.h
        ),
        Kind::Rect => format!(
            "<rect x=\"{:.1}\" y=\"{:.1}\" width=\"{:.1}\" height=\"{:.1}\" fill=\"none\" stroke=\"{color}\" stroke-width=\"{size}\" rx=\"{:.1}\"/>",
            obj.x - ox,
            obj.y - oy,
            obj.w,
            obj.h,
            size
        ),
        Kind::Spotlight => format!(
            "<path d=\"M0 0 H{} V{} H0 Z M{:.1} {:.1} h{:.1} v{:.1} h{:.1} Z\" fill=\"#000000\" fill-opacity=\"0.55\" fill-rule=\"evenodd\"/>",
            canvas.0,
            canvas.1,
            obj.x - ox,
            obj.y - oy,
            obj.w,
            obj.h,
            -obj.w
        ),
        Kind::Arrow => {
            if obj.points.len() != 2 {
                return String::new();
            }
            let (x1, y1) = (obj.points[0].0 - ox, obj.points[0].1 - oy);
            let (x2, y2) = (obj.points[1].0 - ox, obj.points[1].1 - oy);
            let angle = (y2 - y1).atan2(x2 - x1);
            let head = (size * 4.5).max(14.0);
            let spread = 0.45f32;
            let (hx1, hy1) = (
                x2 - head * (angle - spread).cos(),
                y2 - head * (angle - spread).sin(),
            );
            let (hx2, hy2) = (
                x2 - head * (angle + spread).cos(),
                y2 - head * (angle + spread).sin(),
            );
            format!(
                "<line x1=\"{x1:.1}\" y1=\"{y1:.1}\" x2=\"{x2:.1}\" y2=\"{y2:.1}\" stroke=\"{color}\" stroke-width=\"{size}\" stroke-linecap=\"round\"/>\
                 <polygon points=\"{x2:.1},{y2:.1} {hx1:.1},{hy1:.1} {hx2:.1},{hy2:.1}\" fill=\"{color}\"/>"
            )
        }
        Kind::Step => {
            let (cx, cy) = (obj.x - ox, obj.y - oy);
            let r = step_radius(size);
            format!(
                "<circle cx=\"{cx:.1}\" cy=\"{cy:.1}\" r=\"{r:.1}\" fill=\"{color}\" stroke=\"#ffffff\" stroke-width=\"{:.1}\"/>\
                 <text x=\"{cx:.1}\" y=\"{:.1}\" font-family=\"Meiryo UI, Segoe UI, sans-serif\" font-size=\"{:.1}\" font-weight=\"700\" fill=\"#ffffff\" text-anchor=\"middle\">{}</text>",
                (size * 0.6).max(2.0),
                cy + r * 0.38,
                r * 1.05,
                obj.number
            )
        }
        Kind::Text => {
            let mut out = String::new();
            for (i, line) in obj.text.lines().enumerate() {
                out.push_str(&format!(
                    "<text x=\"{:.1}\" y=\"{:.1}\" font-family=\"Meiryo UI, Segoe UI, Noto Sans JP, sans-serif\" font-size=\"{:.1}\" font-weight=\"700\" fill=\"{color}\">{}</text>",
                    obj.x - ox,
                    obj.y - oy + font_size(obj) * (1.0 + i as f32 * 1.25),
                    font_size(obj),
                    escape_xml(line)
                ));
            }
            out
        }
    }
}

fn render_svg(svg: &str, width: u32, height: u32) -> Option<image::RgbaImage> {
    static FONTDB: std::sync::OnceLock<resvg::usvg::fontdb::Database> = std::sync::OnceLock::new();
    let fontdb = FONTDB.get_or_init(|| {
        let mut db = resvg::usvg::fontdb::Database::new();
        db.load_system_fonts();
        db
    });
    let mut options = resvg::usvg::Options::default();
    *options.fontdb_mut() = fontdb.clone();
    let tree = resvg::usvg::Tree::from_str(svg, &options).ok()?;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(width, height)?;
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::default(),
        &mut pixmap.as_mut(),
    );
    image::RgbaImage::from_raw(width, height, pixmap.take())
}

fn hex_to_hsv(hex: &str) -> (f32, f32, f32) {
    let [r, g, b] = parse_hex(hex).map(|c| c as f32 / 255.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let delta = max - min;
    let h = if delta == 0.0 {
        0.0
    } else if max == r {
        ((g - b) / delta).rem_euclid(6.0) / 6.0
    } else if max == g {
        ((b - r) / delta + 2.0) / 6.0
    } else {
        ((r - g) / delta + 4.0) / 6.0
    };
    let s = if max == 0.0 { 0.0 } else { delta / max };
    (h, s, max)
}

fn hsv_to_hex(h: f32, s: f32, v: f32) -> String {
    let c = v * s;
    let x = c * (1.0 - ((h * 6.0) % 2.0 - 1.0).abs());
    let m = v - c;
    let (r, g, b) = match (h * 6.0) as i32 % 6 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    format!(
        "#{:02x}{:02x}{:02x}",
        ((r + m) * 255.0).round() as u8,
        ((g + m) * 255.0).round() as u8,
        ((b + m) * 255.0).round() as u8
    )
}

fn parse_hex_input(text: &str) -> Option<String> {
    let hex = text.trim().trim_start_matches('#');
    let expanded = if hex.len() == 3 {
        hex.chars().flat_map(|c| [c, c]).collect::<String>()
    } else {
        hex.to_string()
    };
    if expanded.len() == 6 && expanded.chars().all(|c| c.is_ascii_hexdigit()) {
        Some(format!("#{}", expanded.to_lowercase()))
    } else {
        None
    }
}

fn copy_text(text: &str) {
    let _ = arboard::Clipboard::new().and_then(|mut clip| clip.set_text(text.to_string()));
}

thread_local! {
    static WINDOW: std::cell::RefCell<Option<ImageEditorWindow>> =
        const { std::cell::RefCell::new(None) };
    static EDITOR: std::cell::RefCell<Option<Editor>> =
        const { std::cell::RefCell::new(None) };
}

fn paint(window: &ImageEditorWindow) {
    EDITOR.with(|slot| {
        let slot = slot.borrow();
        let Some(editor) = slot.as_ref() else {
            return;
        };
        let (out_w, out_h) = editor.output_size();
        window.set_img_w(out_w as i32);
        window.set_img_h(out_h as i32);
        window.set_preview_image(editor.preview_image());
        window.set_tool(editor.tool.clone().into());
        window.set_ink(editor.current_color().into());
        window.set_size_value(editor.size);
        window.set_can_undo(editor.can_undo());
        window.set_can_redo(editor.can_redo());
        window.set_has_selection(editor.selected.is_some());
        let (sx, sy, sw, sh) = editor.selection_output().unwrap_or((0.0, 0.0, 0.0, 0.0));
        window.set_sel_x(sx);
        window.set_sel_y(sy);
        window.set_sel_w(sw);
        window.set_sel_h(sh);
        window.set_crop_mode(editor.tool == "crop");
        let (cx, cy, cw, ch) = editor.crop_output();
        window.set_crop_x(cx);
        window.set_crop_y(cy);
        window.set_crop_w(cw);
        window.set_crop_h(ch);
        window.set_crop_dims(format!("{} × {}", cw.round() as i32, ch.round() as i32).into());
        window.set_crop_aspect(editor.crop_aspect);
        window.set_redact_style(editor.redact_style.id().into());
        window.set_redact_outside(editor.redact_outside);
        window.set_strength(editor.strength);
        window.set_frame_on(editor.frame.enabled);
        window.set_frame_bg(editor.frame.bg);
        window.set_frame_padding(editor.frame.padding);
        window.set_frame_radius(editor.frame.radius);
        window.set_frame_shadow(editor.frame.shadow);
        window.set_frame_angle(editor.frame.angle);
        window.set_gradient_stop(editor.gradient_stop as i32);
        window.set_picker_hex(editor.picked_hex.clone().into());
        let [r, g, b] = parse_hex(&editor.picked_hex);
        window.set_picker_rgb(format!("rgb({r}, {g}, {b})").into());
        let (h, s, v) = hex_to_hsv(&editor.current_color());
        window.set_hsv_h(h);
        window.set_hsv_s(s);
        window.set_hsv_v(v);
        match &editor.text_edit {
            Some(edit) => {
                window.set_text_editing(true);
                let (tx, ty) = editor.to_output(edit.x, edit.y);
                window.set_text_x(tx);
                window.set_text_y(ty);
                let size = edit
                    .index
                    .and_then(|index| editor.objects.get(index))
                    .map(font_size)
                    .unwrap_or(editor.size * 5.0);
                window.set_text_size(size);
            }
            None => window.set_text_editing(false),
        }
        window.set_status(editor.status.clone().into());
    });
}

fn close_window() {
    WINDOW.with(|slot| {
        if let Some(window) = slot.borrow().as_ref() {
            let _ = window.hide();
        }
    });
    EDITOR.with(|slot| *slot.borrow_mut() = None);
}

fn set_status(text: impl Into<String>) {
    EDITOR.with(|slot| {
        if let Some(editor) = slot.borrow_mut().as_mut() {
            editor.status = text.into();
        }
    });
}

/// Center a window of preferred logical size in a logical work area,
/// clamping the size to the area (with a margin) but never below the
/// window minimum unless the area itself is smaller.
fn centered_rect(
    area: (f32, f32, f32, f32),
    preferred: (f32, f32),
    minimum: (f32, f32),
) -> (f32, f32, f32, f32) {
    let (ax, ay, aw, ah) = area;
    let margin = 24.0;
    let w = preferred.0.min((aw - margin).max(minimum.0.min(aw)));
    let h = preferred.1.min((ah - margin).max(minimum.1.min(ah)));
    (ax + (aw - w) / 2.0, ay + (ah - h) / 2.0, w, h)
}

/// Logical work area of the monitor containing the main window.
/// Windows: MonitorFromWindow + rcWork, scaled by the window DPI.
/// Elsewhere (or on failure): the main window rectangle itself.
fn main_work_area(ui: &App) -> (f32, f32, f32, f32) {
    #[cfg(windows)]
    {
        if let Some(hwnd) = crate::taskbar::hwnd(ui) {
            use std::ffi::c_void;
            use windows::Win32::Foundation::HWND;
            use windows::Win32::Graphics::Gdi::{
                GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
            };
            use windows::Win32::UI::HiDpi::GetDpiForWindow;
            unsafe {
                let hwnd = HWND(hwnd as *mut c_void);
                let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
                let mut info = MONITORINFO {
                    cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                    ..Default::default()
                };
                if GetMonitorInfoW(monitor, &mut info).as_bool() {
                    let dpi = match GetDpiForWindow(hwnd) {
                        0 => 96,
                        dpi => dpi,
                    } as f32;
                    let scale = 96.0 / dpi;
                    let work = info.rcWork;
                    return (
                        work.left as f32 * scale,
                        work.top as f32 * scale,
                        (work.right - work.left) as f32 * scale,
                        (work.bottom - work.top) as f32 * scale,
                    );
                }
            }
        }
    }
    let pos = ui.window().position();
    let size = ui.window().size();
    let scale = ui.window().scale_factor().max(0.1);
    (
        pos.x as f32 / scale,
        pos.y as f32 / scale,
        size.width as f32 / scale,
        size.height as f32 / scale,
    )
}

/// Place the editor centered on the main window's monitor work area
/// instead of the platform default (100, 100 on the main display).
fn place_editor(ui: &App, window: &ImageEditorWindow) {
    let area = main_work_area(ui);
    let (x, y, w, h) = centered_rect(area, (1080.0, 700.0), (880.0, 520.0));
    window.window().set_size(slint::LogicalSize::new(w, h));
    use slint::winit_030::WinitWindowAccessor;
    let _ = window.window().with_winit_window(|win| {
        win.set_outer_position(slint::winit_030::winit::dpi::LogicalPosition::new(
            x as f64, y as f64,
        ));
    });
    eprintln!(
        "zocket: editor window at {x:.0},{y:.0} size {w:.0}x{h:.0} work-area {:.0},{:.0} {:.0}x{:.0}",
        area.0, area.1, area.2, area.3
    );
}

/// Open the editor for a pasted image. Send uploads the rendered PNG
/// straight to the room that was open at paste time.
pub fn open(ui: &App, state: &Shared, png: Vec<u8>) {
    let Ok(decoded) = image::load_from_memory(&png) else {
        crate::notice(ui, "画像を読み込めませんでした");
        return;
    };
    let base = decoded.into_rgba8();
    let room_id = state.borrow().selected.clone();
    if room_id.is_empty() {
        return;
    }
    let window = match ImageEditorWindow::new() {
        Ok(window) => window,
        Err(err) => {
            crate::notice(ui, format!("編集ウィンドウを開けませんでした: {err}"));
            return;
        }
    };
    EDITOR.with(|slot| *slot.borrow_mut() = Some(Editor::new(base, room_id)));

    macro_rules! repaint {
        ($weak:expr) => {
            if let Some(window) = $weak.upgrade() {
                paint(&window);
            }
        };
    }

    let weak = window.as_weak();
    window.on_tool_picked(move |tool| {
        let draft = weak
            .upgrade()
            .map(|window| window.get_text_draft().to_string())
            .unwrap_or_default();
        EDITOR.with(|slot| {
            if let Some(editor) = slot.borrow_mut().as_mut() {
                editor.commit_text(&draft);
                editor.set_tool(tool.as_str());
            }
        });
        repaint!(weak);
    });
    let weak = window.as_weak();
    window.on_color_picked(move |color| {
        EDITOR.with(|slot| {
            if let Some(editor) = slot.borrow_mut().as_mut() {
                editor.apply_color(color.as_str());
            }
        });
        repaint!(weak);
    });
    let weak = window.as_weak();
    window.on_slider(move |name, value| {
        EDITOR.with(|slot| {
            if let Some(editor) = slot.borrow_mut().as_mut() {
                editor.apply_slider(name.as_str(), value);
            }
        });
        repaint!(weak);
    });
    let weak = window.as_weak();
    window.on_canvas_pointer(move |phase, x, y, shift| {
        let mut draft = None;
        EDITOR.with(|slot| {
            if let Some(editor) = slot.borrow_mut().as_mut() {
                editor.pointer(phase, x, y, shift);
                if let Some(edit) = &editor.text_edit {
                    draft = Some(
                        edit.index
                            .and_then(|index| editor.objects.get(index))
                            .map(|obj| obj.text.clone())
                            .unwrap_or_default(),
                    );
                }
            }
        });
        if let Some(window) = weak.upgrade() {
            if let Some(draft) = draft {
                window.set_text_draft(draft.into());
            }
            paint(&window);
        }
    });
    let weak = window.as_weak();
    window.on_canvas_hover(move |x, y| {
        let mut changed = false;
        EDITOR.with(|slot| {
            if let Some(editor) = slot.borrow_mut().as_mut() {
                let before = editor.picked_hex.clone();
                editor.hover(x, y);
                changed = editor.picked_hex != before;
            }
        });
        if changed {
            repaint!(weak);
        }
    });
    let weak = window.as_weak();
    window.on_text_commit(move || {
        if let Some(window) = weak.upgrade() {
            let text = window.get_text_draft().to_string();
            EDITOR.with(|slot| {
                if let Some(editor) = slot.borrow_mut().as_mut() {
                    editor.commit_text(&text);
                }
            });
            paint(&window);
        }
    });
    let weak = window.as_weak();
    window.on_text_cancel(move || {
        EDITOR.with(|slot| {
            if let Some(editor) = slot.borrow_mut().as_mut() {
                editor.text_edit = None;
            }
        });
        repaint!(weak);
    });
    let weak = window.as_weak();
    window.on_hex_commit(move |text| {
        if let Some(hex) = parse_hex_input(text.as_str()) {
            EDITOR.with(|slot| {
                if let Some(editor) = slot.borrow_mut().as_mut() {
                    editor.apply_color(&hex);
                }
            });
        }
        repaint!(weak);
    });
    let weak = window.as_weak();
    let app_weak = ui.as_weak();
    let shared = state.clone();
    window.on_act(move |act| {
        match act.as_str() {
            "cancel" => {
                close_window();
                return;
            }
            "send" => {
                let rendered = EDITOR.with(|slot| {
                    slot.borrow()
                        .as_ref()
                        .map(|editor| (editor.room_id.clone(), editor.render_png()))
                });
                if let Some((room_id, Some(bytes))) = rendered {
                    if let Some(app) = app_weak.upgrade() {
                        crate::upload::send_direct(
                            &app,
                            &shared,
                            room_id,
                            "pasted-image.png".into(),
                            "image/png".into(),
                            bytes,
                        );
                    }
                    close_window();
                }
                return;
            }
            "copy" => {
                let rendered = EDITOR.with(|slot| {
                    slot.borrow().as_ref().and_then(|editor| editor.render(false))
                });
                match rendered {
                    Some(image) => {
                        let (w, h) = image.dimensions();
                        let data = arboard::ImageData {
                            width: w as usize,
                            height: h as usize,
                            bytes: std::borrow::Cow::Owned(image.into_raw()),
                        };
                        match arboard::Clipboard::new().and_then(|mut clip| clip.set_image(data)) {
                            Ok(()) => set_status("Copied"),
                            Err(_) => set_status("コピーできませんでした"),
                        }
                    }
                    None => set_status("コピーできませんでした"),
                }
            }
            "paste-layer" => {
                let pasted = arboard::Clipboard::new()
                    .and_then(|mut clip| clip.get_image())
                    .ok()
                    .and_then(|data| {
                        image::RgbaImage::from_raw(
                            data.width as u32,
                            data.height as u32,
                            data.bytes.into_owned(),
                        )
                    });
                match pasted {
                    Some(pixels) => EDITOR.with(|slot| {
                        if let Some(editor) = slot.borrow_mut().as_mut() {
                            editor.paste_layer(pixels);
                        }
                    }),
                    None => set_status("クリップボードに画像がありません"),
                }
            }
            "ocr" => {
                let png = EDITOR.with(|slot| {
                    slot.borrow().as_ref().and_then(|editor| editor.render_png())
                });
                set_status("Reading text…");
                repaint!(weak);
                let weak2 = weak.clone();
                std::thread::spawn(move || {
                    let result = png.and_then(|bytes| ocr_png(&bytes));
                    let _ = slint::invoke_from_event_loop(move || {
                        match result {
                            Some(text) if !text.trim().is_empty() => {
                                copy_text(text.trim());
                                set_status("Copied text");
                            }
                            _ => set_status("テキストを読み取れませんでした"),
                        }
                        if let Some(window) = weak2.upgrade() {
                            paint(&window);
                        }
                    });
                });
                return;
            }
            other => EDITOR.with(|slot| {
                if let Some(editor) = slot.borrow_mut().as_mut() {
                    editor.act(other);
                }
            }),
        }
        repaint!(weak);
    });
    window.window().on_close_requested(|| {
        close_window();
        slint::CloseRequestResponse::HideWindow
    });
    paint(&window);
    place_editor(ui, &window);
    let _ = window.show();
    // The winit window may only exist after show(); place again so the
    // position sticks even when the pre-show call was a no-op.
    place_editor(ui, &window);
    WINDOW.with(|slot| *slot.borrow_mut() = Some(window));
}

/// Windows system OCR (offline). Returns recognized text.
#[cfg(windows)]
fn ocr_png(png: &[u8]) -> Option<String> {
    use windows::core::HSTRING;
    use windows::Graphics::Imaging::BitmapDecoder;
    use windows::Media::Ocr::OcrEngine;
    use windows::Storage::Streams::{DataWriter, InMemoryRandomAccessStream};

    let stream = InMemoryRandomAccessStream::new().ok()?;
    let writer = DataWriter::CreateDataWriter(&stream).ok()?;
    writer.WriteBytes(png).ok()?;
    writer.StoreAsync().ok()?.get().ok()?;
    writer.FlushAsync().ok()?.get().ok()?;
    stream.Seek(0).ok()?;
    let decoder = BitmapDecoder::CreateAsync(&stream).ok()?.get().ok()?;
    let bitmap = decoder.GetSoftwareBitmapAsync().ok()?.get().ok()?;
    let engine = OcrEngine::TryCreateFromUserProfileLanguages().ok()?;
    let result = engine.RecognizeAsync(&bitmap).ok()?.get().ok()?;
    let text: HSTRING = result.Text().ok()?;
    Some(text.to_string())
}

#[cfg(not(windows))]
fn ocr_png(_png: &[u8]) -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editor_window_centers_and_clamps_to_work_area() {
        // Second monitor to the right, 1920x1040 work area.
        let (x, y, w, h) = centered_rect((1920.0, 0.0, 1920.0, 1040.0), (1080.0, 700.0), (880.0, 520.0));
        assert_eq!((x, y, w, h), (2340.0, 170.0, 1080.0, 700.0));
        // Small work area: size clamps inside it.
        let (x, y, w, h) = centered_rect((0.0, 0.0, 900.0, 560.0), (1080.0, 700.0), (880.0, 520.0));
        assert!(x >= 0.0 && y >= 0.0 && x + w <= 900.0 && y + h <= 560.0);
        assert_eq!((w, h), (880.0, 536.0));
    }

    fn editor() -> Editor {
        Editor::new(
            image::RgbaImage::from_pixel(200, 100, image::Rgba([240, 240, 240, 255])),
            "room".into(),
        )
    }

    #[test]
    fn draw_move_resize_delete_and_undo_redo() {
        let mut editor = editor();
        editor.set_tool("rect");
        editor.pointer(0, 10.0, 10.0, false);
        editor.pointer(1, 60.0, 40.0, false);
        editor.pointer(2, 60.0, 40.0, false);
        assert_eq!(editor.objects.len(), 1);
        assert_eq!(editor.objects[0].bbox(), (10.0, 10.0, 50.0, 30.0));

        editor.set_tool("select");
        editor.pointer(0, 10.0, 25.0, false);
        editor.pointer(1, 20.0, 30.0, false);
        editor.pointer(2, 20.0, 30.0, false);
        assert_eq!(editor.objects[0].bbox(), (20.0, 15.0, 50.0, 30.0));

        editor.pointer(0, 70.0, 45.0, false);
        editor.pointer(1, 90.0, 65.0, false);
        editor.pointer(2, 90.0, 65.0, false);
        assert_eq!(editor.objects[0].bbox(), (20.0, 15.0, 70.0, 50.0));

        editor.undo();
        assert_eq!(editor.objects[0].bbox(), (20.0, 15.0, 50.0, 30.0));
        editor.redo();
        assert_eq!(editor.objects[0].bbox(), (20.0, 15.0, 70.0, 50.0));

        editor.selected = Some(0);
        editor.act("delete");
        assert!(editor.objects.is_empty());
        editor.undo();
        assert_eq!(editor.objects.len(), 1);
    }

    #[test]
    fn pen_arrow_highlight_text_step_and_crop_render() {
        let mut editor = editor();
        editor.set_tool("pen");
        editor.pointer(0, 5.0, 5.0, false);
        editor.pointer(1, 50.0, 20.0, false);
        editor.pointer(1, 90.0, 5.0, false);
        editor.pointer(2, 90.0, 5.0, false);
        editor.set_tool("arrow");
        editor.pointer(0, 10.0, 80.0, false);
        editor.pointer(1, 120.0, 60.0, false);
        editor.pointer(2, 120.0, 60.0, false);
        editor.set_tool("highlight");
        editor.pointer(0, 10.0, 30.0, false);
        editor.pointer(1, 90.0, 45.0, false);
        editor.pointer(2, 90.0, 45.0, false);
        assert_eq!(editor.objects[2].kind, Kind::Highlight);
        editor.set_tool("text");
        editor.pointer(0, 20.0, 30.0, false);
        assert!(editor.text_edit.is_some());
        editor.commit_text("確認 <here>");
        assert_eq!(editor.objects.len(), 4);
        assert_eq!(editor.objects[3].kind, Kind::Text);
        editor.set_tool("step");
        editor.pointer(0, 30.0, 30.0, false);
        editor.pointer(0, 70.0, 30.0, false);
        assert_eq!(editor.objects[4].number, 1);
        assert_eq!(editor.objects[5].number, 2);
        let png = editor.render_png().expect("render");
        assert!(!png.is_empty());

        editor.set_tool("crop");
        editor.pointer(0, 20.0, 20.0, false);
        editor.pointer(1, 120.0, 70.0, false);
        editor.pointer(2, 120.0, 70.0, false);
        let rendered = editor.render(false).expect("render");
        assert_eq!(rendered.dimensions(), (100, 50));
        editor.undo();
        assert!(editor.crop.is_none());
    }

    #[test]
    fn redact_styles_outside_and_spotlight() {
        let mut editor = Editor::new(
            image::RgbaImage::from_fn(64, 64, |x, y| {
                image::Rgba([(x * 4) as u8, (y * 4) as u8, 128, 255])
            }),
            "room".into(),
        );
        editor.set_tool("redact");
        editor.pointer(0, 0.0, 0.0, false);
        editor.pointer(1, 32.0, 64.0, false);
        editor.pointer(2, 32.0, 64.0, false);
        let rendered = editor.render(false).expect("render");
        // Pixelated: a whole block shares one color.
        assert_eq!(rendered.get_pixel(2, 2), rendered.get_pixel(10, 10));
        editor.act("redact-style:black");
        let rendered = editor.render(false).expect("render");
        assert_eq!(rendered.get_pixel(5, 5).0, [0, 0, 0, 255]);
        assert_ne!(rendered.get_pixel(60, 5).0, [0, 0, 0, 255]);
        editor.act("redact-outside");
        let rendered = editor.render(false).expect("render");
        assert_eq!(rendered.get_pixel(60, 5).0, [0, 0, 0, 255]);
        assert_ne!(rendered.get_pixel(5, 5).0, [0, 0, 0, 255]);
        editor.act("redact-style:blur");
        assert!(editor.render(false).is_some());

        editor.set_tool("spotlight");
        editor.pointer(0, 16.0, 16.0, false);
        editor.pointer(1, 48.0, 48.0, false);
        editor.pointer(2, 48.0, 48.0, false);
        assert_eq!(editor.objects.last().unwrap().kind, Kind::Spotlight);
        assert!(editor.render(false).is_some());
    }

    #[test]
    fn frame_rotate_flip_and_layer() {
        let mut editor = editor();
        editor.set_tool("frame");
        editor.act("frame-on");
        editor.frame.padding = 20.0;
        editor.frame.radius = 10.0;
        let rendered = editor.render(false).expect("render");
        assert_eq!(rendered.dimensions(), (240, 140));
        assert_eq!(editor.output_size(), (240, 140));
        editor.act("frame-bg:-1");
        let rendered = editor.render(false).expect("render");
        assert_eq!(rendered.get_pixel(0, 0).0[3], 0);
        editor.act("frame-bg:10");
        assert!(editor.render(false).is_some());

        editor.act("rotate");
        assert_eq!(editor.base.dimensions(), (100, 200));
        editor.act("flip");
        assert_eq!(editor.base.dimensions(), (100, 200));
        editor.undo();
        editor.undo();
        assert_eq!(editor.base.dimensions(), (200, 100));

        editor.paste_layer(image::RgbaImage::from_pixel(
            40,
            20,
            image::Rgba([255, 0, 0, 255]),
        ));
        assert_eq!(editor.objects.last().unwrap().kind, Kind::Image);
        let rendered = editor.render(false).expect("render");
        assert_eq!(*rendered.get_pixel(120, 70), image::Rgba([255, 0, 0, 255]));
    }

    #[test]
    fn color_picker_and_hsv() {
        let mut editor = Editor::new(
            image::RgbaImage::from_pixel(10, 10, image::Rgba([10, 20, 30, 255])),
            "room".into(),
        );
        assert_eq!(editor.sample_color(5.0, 5.0).as_deref(), Some("#0a141e"));
        assert_eq!(hsv_to_hex(0.0, 1.0, 1.0), "#ff0000");
        let (h, s, v) = hex_to_hsv("#0a84ff");
        assert_eq!(hsv_to_hex(h, s, v), "#0a84ff");
        assert_eq!(parse_hex_input("#f00").as_deref(), Some("#ff0000"));
        assert_eq!(parse_hex_input("nope"), None);
    }

    #[test]
    fn degenerate_click_adds_nothing() {
        let mut editor = editor();
        editor.set_tool("rect");
        editor.pointer(0, 10.0, 10.0, false);
        editor.pointer(2, 10.0, 10.0, false);
        assert!(editor.objects.is_empty());
        assert!(!editor.can_undo());
    }
}
