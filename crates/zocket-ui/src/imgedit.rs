//! Image paste pre-send editor (PicPick-like vector objects) in a
//! separate window: pen, rectangle, arrow, circle, text, crop, with
//! click-to-select / move / corner-resize / delete and Ctrl+Z/Y.
//!
//! Objects live in image coordinates. The preview overlay and the
//! final PNG are both rendered from the same generated SVG (resvg),
//! composited over the base image, so what is shown is what is sent.

use slint::ComponentHandle;

use crate::{App, ImageEditorWindow, Shared};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Pen,
    Line,
    Highlight,
    Rect,
    Arrow,
    Circle,
    Text,
    Step,
    Mosaic,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Obj {
    pub kind: Kind,
    /// Bounding box in image pixels (pen/arrow derive it from points).
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    /// Pen polyline, or arrow [start, end].
    pub points: Vec<(f32, f32)>,
    pub text: String,
    pub color: String,
    pub stroke: f32,
    pub font_size: f32,
    pub fill: bool,
    pub number: u32,
}

impl Obj {
    fn bbox(&self) -> (f32, f32, f32, f32) {
        if self.points.is_empty() {
            (self.x, self.y, self.w, self.h)
        } else {
            let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
            for (px, py) in &self.points {
                x0 = x0.min(*px);
                y0 = y0.min(*py);
                x1 = x1.max(*px);
                y1 = y1.max(*py);
            }
            (x0, y0, (x1 - x0).max(1.0), (y1 - y0).max(1.0))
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

    /// Scale the object from its old bbox to a new bbox (corner resize).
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
        if self.kind == Kind::Text {
            self.font_size = (self.font_size * sy).clamp(10.0, 240.0);
        }
    }

    fn hit(&self, px: f32, py: f32, tol: f32) -> bool {
        match self.kind {
            Kind::Pen | Kind::Highlight => self
                .points
                .windows(2)
                .any(|pair| segment_distance(px, py, pair[0], pair[1]) <= tol + self.stroke / 2.0),
            Kind::Arrow | Kind::Line => {
                self.points.len() == 2
                    && segment_distance(px, py, self.points[0], self.points[1])
                        <= tol + self.stroke / 2.0
            }
            _ => {
                let (x, y, w, h) = self.bbox();
                px >= x - tol && px <= x + w + tol && py >= y - tol && py <= y + h + tol
            }
        }
    }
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

#[derive(Clone, Default)]
struct Snapshot {
    objects: Vec<Obj>,
    crop: Option<(f32, f32, f32, f32)>,
}

pub struct Editor {
    pub base: image::RgbaImage,
    pub room_id: String,
    pub objects: Vec<Obj>,
    pub crop: Option<(f32, f32, f32, f32)>,
    pub selected: Option<usize>,
    pub tool: String,
    pub color: String,
    pub stroke: f32,
    pub fill: bool,
    /// Per-tool color/stroke/fill memory (mark-shot/screenit style).
    tool_memory: std::collections::HashMap<String, (String, f32, bool)>,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    drag: Option<Drag>,
    pub text_edit: Option<TextEdit>,
}

pub struct TextEdit {
    pub index: Option<usize>,
    pub x: f32,
    pub y: f32,
}

enum Drag {
    Draw {
        start: (f32, f32),
    },
    Move {
        index: usize,
        last: (f32, f32),
        moved: bool,
    },
    Resize {
        index: usize,
        corner: usize,
        orig: Obj,
    },
    Crop {
        start: (f32, f32),
    },
}

/// Tool settings persisted in `imgedit.json` (last tool/color/stroke/fill
/// plus per-tool memory), restored on the next editor open.
fn load_prefs() -> (String, String, f32, bool, std::collections::HashMap<String, (String, f32, bool)>) {
    let fallback = || ("pen".to_string(), "#e01e2b".to_string(), 4.0, false, Default::default());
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
    let color = value.get("color").and_then(|v| v.as_str()).unwrap_or("#e01e2b").to_string();
    let stroke = value.get("stroke").and_then(|v| v.as_f64()).unwrap_or(4.0) as f32;
    let fill = value.get("fill").and_then(|v| v.as_bool()).unwrap_or(false);
    let mut memory = std::collections::HashMap::new();
    if let Some(map) = value.get("tools").and_then(|v| v.as_object()) {
        for (name, entry) in map {
            let c = entry.get("color").and_then(|v| v.as_str()).unwrap_or("#e01e2b").to_string();
            let st = entry.get("stroke").and_then(|v| v.as_f64()).unwrap_or(4.0) as f32;
            let f = entry.get("fill").and_then(|v| v.as_bool()).unwrap_or(false);
            memory.insert(name.clone(), (c, st, f));
        }
    }
    (tool, color, stroke.clamp(1.0, 40.0), fill, memory)
}

impl Editor {
    fn save_prefs(&self) {
        // Tests construct editors directly; do not write config from them.
        if cfg!(test) {
            return;
        }
        let dir = crate::hosts::config_dir();
        let _ = std::fs::create_dir_all(&dir);
        let mut tools = serde_json::Map::new();
        for (name, (color, stroke, fill)) in &self.tool_memory {
            tools.insert(name.clone(), serde_json::json!({"color":color,"stroke":stroke,"fill":fill}));
        }
        tools.insert(self.tool.clone(), serde_json::json!({"color":self.color,"stroke":self.stroke,"fill":self.fill}));
        let body = serde_json::json!({"tool":self.tool,"color":self.color,"stroke":self.stroke,"fill":self.fill,"tools":tools});
        let _ = std::fs::write(dir.join("imgedit.json"), body.to_string());
    }
}

impl Editor {
    pub fn new(base: image::RgbaImage, room_id: String) -> Self {
        let (tool, color, stroke, fill, tool_memory) = load_prefs();
        Self {
            base,
            room_id,
            objects: Vec::new(),
            crop: None,
            selected: None,
            tool,
            color,
            stroke,
            fill,
            tool_memory,
            undo: Vec::new(),
            redo: Vec::new(),
            drag: None,
            text_edit: None,
        }
    }

    pub fn set_tool(&mut self, tool: &str) {
        self.tool_memory.insert(
            self.tool.clone(),
            (self.color.clone(), self.stroke, self.fill),
        );
        self.tool = tool.to_string();
        if let Some((color, stroke, fill)) = self.tool_memory.get(tool).cloned() {
            self.color = color;
            self.stroke = stroke;
            self.fill = fill;
        }
        if self.tool != "select" {
            self.selected = None;
        }
        self.save_prefs();
    }

    pub fn toggle_fill(&mut self) {
        self.fill = !self.fill;
        self.save_prefs();
        if let Some(index) = self.selected {
            if matches!(self.objects[index].kind, Kind::Rect | Kind::Circle)
                && self.objects[index].fill != self.fill
            {
                self.push_undo();
                self.objects[index].fill = self.fill;
            }
        }
    }

    pub fn duplicate_selected(&mut self) {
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

    /// Move selected object one step in z-order (+1 front, -1 back).
    pub fn reorder_selected(&mut self, delta: i32) {
        if let Some(index) = self.selected {
            let target = index as i32 + delta;
            if target >= 0 && (target as usize) < self.objects.len() {
                self.push_undo();
                self.objects.swap(index, target as usize);
                self.selected = Some(target as usize);
            }
        }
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

    fn snapshot(&self) -> Snapshot {
        Snapshot {
            objects: self.objects.clone(),
            crop: self.crop,
        }
    }

    fn push_undo(&mut self) {
        self.undo.push(self.snapshot());
        if self.undo.len() > 100 {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    pub fn undo(&mut self) {
        if let Some(prev) = self.undo.pop() {
            self.redo.push(self.snapshot());
            self.objects = prev.objects;
            self.crop = prev.crop;
            self.selected = None;
        }
    }

    pub fn redo(&mut self) {
        if let Some(next) = self.redo.pop() {
            self.undo.push(self.snapshot());
            self.objects = next.objects;
            self.crop = next.crop;
            self.selected = None;
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    fn clamp_point(&self, x: f32, y: f32) -> (f32, f32) {
        (
            x.clamp(0.0, self.base.width() as f32),
            y.clamp(0.0, self.base.height() as f32),
        )
    }

    fn corner_at(&self, px: f32, py: f32) -> Option<usize> {
        let index = self.selected?;
        let (x, y, w, h) = self.objects.get(index)?.bbox();
        // Euclidean radius: a square tolerance steals plain interior
        // clicks near a corner and turns moves into resizes.
        let tol = 12.0;
        [(x, y), (x + w, y), (x, y + h), (x + w, y + h)]
            .iter()
            .position(|(cx, cy)| (px - cx).hypot(py - cy) <= tol)
    }

    /// Pointer phases: 0 down, 1 move, 2 up, 3 double-click.
    pub fn pointer(&mut self, phase: i32, x: f32, y: f32) {
        self.pointer_shift(phase, x, y, false);
    }

    pub fn pointer_shift(&mut self, phase: i32, x: f32, y: f32, shift: bool) {
        let (x, y) = self.clamp_point(x, y);
        match phase {
            0 => self.down(x, y),
            1 => self.moved(x, y, shift),
            2 => self.up(x, y),
            3 => {
                // Double-click a text object to edit it.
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
            _ => {}
        }
    }

    fn hit_index(&self, x: f32, y: f32) -> Option<usize> {
        self.objects.iter().rposition(|obj| obj.hit(x, y, 8.0))
    }

    fn down(&mut self, x: f32, y: f32) {
        if self.text_edit.is_some() {
            return;
        }
        let tool = self.tool.clone();
        match tool.as_str() {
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
                        self.drag = Some(Drag::Move {
                            index,
                            last: (x, y),
                            moved: false,
                        });
                    }
                    None => self.selected = None,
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
                self.text_edit = Some(TextEdit { index: None, x, y });
            }
            "crop" => {
                self.push_undo();
                self.crop = Some((x, y, 0.0, 0.0));
                self.drag = Some(Drag::Crop { start: (x, y) });
            }
            "pen" | "highlight" => {
                self.push_undo();
                self.objects.push(Obj {
                    kind: if self.tool == "highlight" {
                        Kind::Highlight
                    } else {
                        Kind::Pen
                    },
                    x,
                    y,
                    w: 1.0,
                    h: 1.0,
                    points: vec![(x, y)],
                    text: String::new(),
                    color: self.color.clone(),
                    stroke: self.stroke,
                    font_size: 28.0,
                    fill: self.fill,
                    number: 0,
                });
                self.selected = Some(self.objects.len() - 1);
                self.drag = Some(Drag::Draw { start: (x, y) });
            }
            "step" => {
                self.push_undo();
                let radius = (self.stroke * 4.0).clamp(14.0, 44.0);
                let number = self.next_step_number();
                self.objects.push(Obj {
                    kind: Kind::Step,
                    x: x - radius,
                    y: y - radius,
                    w: radius * 2.0,
                    h: radius * 2.0,
                    points: Vec::new(),
                    text: String::new(),
                    color: self.color.clone(),
                    stroke: self.stroke,
                    font_size: radius * 1.1,
                    fill: true,
                    number,
                });
                self.selected = Some(self.objects.len() - 1);
            }
            kind => {
                self.push_undo();
                let obj_kind = match kind {
                    "rect" => Kind::Rect,
                    "arrow" => Kind::Arrow,
                    "line" => Kind::Line,
                    "mosaic" => Kind::Mosaic,
                    _ => Kind::Circle,
                };
                self.objects.push(Obj {
                    kind: obj_kind,
                    x,
                    y,
                    w: 1.0,
                    h: 1.0,
                    points: if matches!(obj_kind, Kind::Arrow | Kind::Line) {
                        vec![(x, y), (x, y)]
                    } else {
                        Vec::new()
                    },
                    text: String::new(),
                    color: self.color.clone(),
                    stroke: self.stroke,
                    font_size: 28.0,
                    fill: self.fill,
                    number: 0,
                });
                self.selected = Some(self.objects.len() - 1);
                self.drag = Some(Drag::Draw { start: (x, y) });
            }
        }
    }

    fn moved(&mut self, x: f32, y: f32, shift: bool) {
        // Snapshot the pre-move state once, on first motion.
        let need_snapshot = matches!(
            &self.drag,
            Some(Drag::Move { last, moved: false, .. }) if x != last.0 || y != last.1
        );
        if need_snapshot {
            let snapshot = self.snapshot();
            self.undo.push(snapshot);
            self.redo.clear();
            if let Some(Drag::Move { moved, .. }) = &mut self.drag {
                *moved = true;
            }
        }
        match &mut self.drag {
            Some(Drag::Draw { start }) => {
                let start = *start;
                if let Some(obj) = self.objects.last_mut() {
                    match obj.kind {
                        Kind::Pen | Kind::Highlight => {
                            let last = obj.points.last().copied().unwrap_or((x, y));
                            if (x - last.0).hypot(y - last.1) >= 2.0 {
                                obj.points.push((x, y));
                            }
                        }
                        Kind::Arrow | Kind::Line => {
                            let (mut ex, mut ey) = (x, y);
                            if shift {
                                // Snap to 45-degree increments.
                                let angle = (ey - start.1).atan2(ex - start.0);
                                let snapped = (angle / std::f32::consts::FRAC_PI_4).round()
                                    * std::f32::consts::FRAC_PI_4;
                                let len = (ex - start.0).hypot(ey - start.1);
                                ex = start.0 + len * snapped.cos();
                                ey = start.1 + len * snapped.sin();
                            }
                            obj.points = vec![start, (ex, ey)];
                        }
                        _ => {
                            let (mut ex, mut ey) = (x, y);
                            if shift {
                                let side = (ex - start.0).abs().max((ey - start.1).abs());
                                ex = start.0 + if ex < start.0 { -side } else { side };
                                ey = start.1 + if ey < start.1 { -side } else { side };
                            }
                            obj.x = start.0.min(ex);
                            obj.y = start.1.min(ey);
                            obj.w = (ex - start.0).abs().max(1.0);
                            obj.h = (ey - start.1).abs().max(1.0);
                        }
                    }
                }
            }
            Some(Drag::Move { index, last, moved }) => {
                let (dx, dy) = (x - last.0, y - last.1);
                if dx != 0.0 || dy != 0.0 {
                    let _ = moved;
                    let index = *index;
                    self.objects[index].translate(dx, dy);
                    *last = (x, y);
                }
            }
            Some(Drag::Resize {
                index,
                corner,
                orig,
            }) => {
                let (index, corner, orig) = (*index, *corner, orig.clone());
                let (ox, oy, ow, oh) = orig.bbox();
                // Anchor is the opposite corner.
                let anchor = match corner {
                    0 => (ox + ow, oy + oh),
                    1 => (ox, oy + oh),
                    2 => (ox + ow, oy),
                    _ => (ox, oy),
                };
                let new = (
                    anchor.0.min(x),
                    anchor.1.min(y),
                    (x - anchor.0).abs().max(4.0),
                    (y - anchor.1).abs().max(4.0),
                );
                let mut obj = orig.clone();
                obj.resize((ox, oy, ow, oh), new);
                self.objects[index] = obj;
            }
            Some(Drag::Crop { start }) => {
                let start = *start;
                self.crop = Some((
                    start.0.min(x),
                    start.1.min(y),
                    (x - start.0).abs(),
                    (y - start.1).abs(),
                ));
            }
            None => {}
        }
    }

    fn up(&mut self, _x: f32, _y: f32) {
        match self.drag.take() {
            Some(Drag::Draw { .. }) => {
                // Drop degenerate shapes (a plain click with a shape tool).
                if let Some(obj) = self.objects.last() {
                    let (_, _, w, h) = obj.bbox();
                    let degenerate = match obj.kind {
                        Kind::Pen | Kind::Highlight => obj.points.len() < 2,
                        Kind::Arrow | Kind::Line => w.hypot(h) < 8.0,
                        _ => w < 4.0 || h < 4.0,
                    };
                    if degenerate {
                        self.objects.pop();
                        self.selected = None;
                        self.undo.pop();
                    }
                }
            }
            Some(Drag::Crop { .. }) => {
                if let Some((_, _, w, h)) = self.crop {
                    if w < 8.0 || h < 8.0 {
                        self.crop = None;
                        self.undo.pop();
                    }
                }
            }
            _ => {}
        }
    }

    pub fn delete_selected(&mut self) {
        if let Some(index) = self.selected.take() {
            if index < self.objects.len() {
                self.push_undo();
                self.objects.remove(index);
            }
        }
    }

    /// Reset to the original image: drop every object and the crop.
    /// Undoable (the pre-reset state goes on the undo stack).
    pub fn reset_to_original(&mut self) {
        if self.objects.is_empty() && self.crop.is_none() {
            return;
        }
        self.push_undo();
        self.objects.clear();
        self.crop = None;
        self.selected = None;
        self.text_edit = None;
        self.drag = None;
    }

    pub fn apply_color(&mut self, color: &str) {
        self.color = color.to_string();
        self.save_prefs();
        if let Some(index) = self.selected {
            if self.objects[index].color != color {
                self.push_undo();
                self.objects[index].color = color.to_string();
            }
        }
    }

    pub fn apply_stroke(&mut self, stroke: f32) {
        self.stroke = stroke;
        self.save_prefs();
        if let Some(index) = self.selected {
            if self.objects[index].kind == Kind::Text {
                self.push_undo();
                self.objects[index].font_size = (stroke * 7.0).clamp(14.0, 120.0);
            } else if self.objects[index].stroke != stroke {
                self.push_undo();
                self.objects[index].stroke = stroke;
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
                    self.objects[index].w = text_width(&self.objects[index]);
                    self.objects[index].h = self.objects[index].font_size * 1.3;
                }
            }
            None => {
                if !text.is_empty() {
                    self.push_undo();
                    let mut obj = Obj {
                        kind: Kind::Text,
                        x: edit.x,
                        y: edit.y,
                        w: 1.0,
                        h: 1.0,
                        points: Vec::new(),
                        text,
                        color: self.color.clone(),
                        stroke: self.stroke,
                        font_size: (self.stroke * 7.0).clamp(18.0, 64.0),
                        fill: false,
                        number: 0,
                    };
                    obj.w = text_width(&obj);
                    obj.h = obj.font_size * 1.3;
                    self.objects.push(obj);
                    self.selected = Some(self.objects.len() - 1);
                }
            }
        }
    }

    pub fn svg_overlay(&self, width: u32, height: u32, origin: (f32, f32)) -> String {
        let mut svg = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width}\" height=\"{height}\" viewBox=\"0 0 {width} {height}\">"
        );
        for obj in &self.objects {
            svg.push_str(&obj_svg(obj, origin));
        }
        svg.push_str("</svg>");
        svg
    }

    /// Render the edited image (crop applied) as PNG bytes.
    pub fn render_png(&self) -> Option<Vec<u8>> {
        let (cx, cy, cw, ch) = match self.crop {
            Some((x, y, w, h)) => (
                x.max(0.0) as u32,
                y.max(0.0) as u32,
                (w as u32).min(self.base.width().saturating_sub(x.max(0.0) as u32)),
                (h as u32).min(self.base.height().saturating_sub(y.max(0.0) as u32)),
            ),
            None => (0, 0, self.base.width(), self.base.height()),
        };
        if cw == 0 || ch == 0 {
            return None;
        }
        let mut canvas = image::imageops::crop_imm(&self.base, cx, cy, cw, ch).to_image();
        self.composite(&mut canvas, (cx as f32, cy as f32), 1.0)?;
        let mut bytes = Vec::new();
        image::DynamicImage::ImageRgba8(canvas)
            .write_to(
                &mut std::io::Cursor::new(&mut bytes),
                image::ImageFormat::Png,
            )
            .ok()?;
        Some(bytes)
    }

    /// Composite every object in layer order onto `canvas` (origin in
    /// base coordinates, canvas pixels = base pixels * scale). A mosaic
    /// object crops the region composited so far (base + earlier
    /// objects), pixelates it, and overlays it back at its own layer
    /// position, so it stays removable/editable like any other object:
    /// move/resize/delete/reorder/undo all just re-composite.
    fn composite(&self, canvas: &mut image::RgbaImage, origin: (f32, f32), scale: f32) -> Option<()> {
        let (cw, ch) = canvas.dimensions();
        for obj in &self.objects {
            if obj.kind == Kind::Mosaic {
                self.pixelate(canvas, obj, origin, scale);
            } else {
                let svg = format!(
                    "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{}\" height=\"{}\" viewBox=\"0 0 {} {}\">{}</svg>",
                    (cw as f32 / scale) as u32,
                    (ch as f32 / scale) as u32,
                    (cw as f32 / scale) as u32,
                    (ch as f32 / scale) as u32,
                    obj_svg(obj, origin)
                );
                let overlay = render_svg_scaled(&svg, cw, ch, scale)?;
                image::imageops::overlay(canvas, &overlay, 0, 0);
            }
        }
        Some(())
    }

    /// Pixelate one mosaic object's region of the current canvas.
    fn pixelate(&self, canvas: &mut image::RgbaImage, obj: &Obj, origin: (f32, f32), scale: f32) {
        let block = (((obj.stroke * 4.0) * scale) as u32).clamp(4, 64);
        let x0 = (((obj.x - origin.0) * scale).max(0.0)) as u32;
        let y0 = (((obj.y - origin.1) * scale).max(0.0)) as u32;
        let x1 = (((obj.x + obj.w - origin.0) * scale) as u32).min(canvas.width());
        let y1 = (((obj.y + obj.h - origin.1) * scale) as u32).min(canvas.height());
        // Crop the underlying region first, pixelate the crop, then
        // overlay it back: the base and other objects are untouched.
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        let mut region = image::imageops::crop_imm(canvas, x0, y0, x1 - x0, y1 - y0).to_image();
        let mut by = 0;
        while by < region.height() {
            let mut bx = 0;
            while bx < region.width() {
                let bw = block.min(region.width() - bx);
                let bh = block.min(region.height() - by);
                let (mut r, mut g, mut b, mut a, mut n) = (0u64, 0u64, 0u64, 0u64, 0u64);
                for yy in by..by + bh {
                    for xx in bx..bx + bw {
                        let px = region.get_pixel(xx, yy).0;
                        r += px[0] as u64;
                        g += px[1] as u64;
                        b += px[2] as u64;
                        a += px[3] as u64;
                        n += 1;
                    }
                }
                if n > 0 {
                    let avg = image::Rgba([(r / n) as u8, (g / n) as u8, (b / n) as u8, (a / n) as u8]);
                    for yy in by..by + bh {
                        for xx in bx..bx + bw {
                            region.put_pixel(xx, yy, avg);
                        }
                    }
                }
                bx += block;
            }
            by += block;
        }
        image::imageops::overlay(canvas, &region, x0 as i64, y0 as i64);
    }

    pub fn has_mosaic(&self) -> bool {
        self.objects.iter().any(|obj| obj.kind == Kind::Mosaic)
    }

    /// Fully composited preview (base + objects in layer order, mosaic
    /// included) at display scale, so the preview is exactly what will
    /// be sent. Long edge capped for drag responsiveness.
    pub fn preview_image(&self) -> slint::Image {
        let (w, h) = (self.base.width(), self.base.height());
        let scale = (1600.0f32 / w.max(h) as f32).min(1.0);
        let (ow, oh) = (
            ((w as f32 * scale) as u32).max(1),
            ((h as f32 * scale) as u32).max(1),
        );
        let mut canvas = if scale < 1.0 {
            image::imageops::resize(&self.base, ow, oh, image::imageops::FilterType::Triangle)
        } else {
            self.base.clone()
        };
        let _ = self.composite(&mut canvas, (0.0, 0.0), scale);
        slint::Image::from_rgba8(slint::SharedPixelBuffer::clone_from_slice(
            canvas.as_raw(),
            canvas.width(),
            canvas.height(),
        ))
    }

}

fn text_width(obj: &Obj) -> f32 {
    // Rough advance estimate; the SVG renderer lays out the real glyphs,
    // this only sizes the selection box.
    obj.text
        .chars()
        .map(|c| {
            if (c as u32) >= 0x1100 {
                obj.font_size
            } else {
                obj.font_size * 0.55
            }
        })
        .sum::<f32>()
        .max(obj.font_size)
}

fn escape_xml(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn obj_svg(obj: &Obj, origin: (f32, f32)) -> String {
    let (ox, oy) = origin;
    let color = &obj.color;
    let stroke = obj.stroke;
    match obj.kind {
        Kind::Mosaic => String::new(), // applied to pixels, not SVG
        Kind::Highlight => {
            let points: Vec<String> = obj
                .points
                .iter()
                .map(|(x, y)| format!("{:.1},{:.1}", x - ox, y - oy))
                .collect();
            format!(
                "<polyline points=\"{}\" fill=\"none\" stroke=\"{color}\" stroke-opacity=\"0.35\" stroke-width=\"{:.1}\" stroke-linecap=\"round\" stroke-linejoin=\"round\"/>",
                points.join(" "),
                stroke * 3.5
            )
        }
        Kind::Line => {
            if obj.points.len() != 2 {
                return String::new();
            }
            format!(
                "<line x1=\"{:.1}\" y1=\"{:.1}\" x2=\"{:.1}\" y2=\"{:.1}\" stroke=\"{color}\" stroke-width=\"{stroke}\" stroke-linecap=\"round\"/>",
                obj.points[0].0 - ox,
                obj.points[0].1 - oy,
                obj.points[1].0 - ox,
                obj.points[1].1 - oy
            )
        }
        Kind::Step => {
            let cx = obj.x - ox + obj.w / 2.0;
            let cy = obj.y - oy + obj.h / 2.0;
            format!(
                "<circle cx=\"{cx:.1}\" cy=\"{cy:.1}\" r=\"{:.1}\" fill=\"{color}\" stroke=\"#ffffff\" stroke-width=\"{:.1}\"/>\
                 <text x=\"{cx:.1}\" y=\"{:.1}\" font-family=\"Meiryo UI, Segoe UI, sans-serif\" font-size=\"{:.1}\" font-weight=\"700\" fill=\"#ffffff\" text-anchor=\"middle\">{}</text>",
                obj.w / 2.0,
                (stroke * 0.6).max(2.0),
                cy + obj.font_size * 0.36,
                obj.font_size,
                obj.number
            )
        }
        Kind::Pen => {
            let points: Vec<String> = obj
                .points
                .iter()
                .map(|(x, y)| format!("{:.1},{:.1}", x - ox, y - oy))
                .collect();
            format!(
                "<polyline points=\"{}\" fill=\"none\" stroke=\"{color}\" stroke-width=\"{stroke}\" stroke-linecap=\"round\" stroke-linejoin=\"round\"/>",
                points.join(" ")
            )
        }
        Kind::Rect => format!(
            "<rect x=\"{:.1}\" y=\"{:.1}\" width=\"{:.1}\" height=\"{:.1}\" fill=\"{}\" fill-opacity=\"0.30\" stroke=\"{color}\" stroke-width=\"{stroke}\"/>",
            obj.x - ox,
            obj.y - oy,
            obj.w,
            obj.h,
            if obj.fill { color.as_str() } else { "none" }
        ),
        Kind::Circle => format!(
            "<ellipse cx=\"{:.1}\" cy=\"{:.1}\" rx=\"{:.1}\" ry=\"{:.1}\" fill=\"{}\" fill-opacity=\"0.30\" stroke=\"{color}\" stroke-width=\"{stroke}\"/>",
            obj.x - ox + obj.w / 2.0,
            obj.y - oy + obj.h / 2.0,
            obj.w / 2.0,
            obj.h / 2.0,
            if obj.fill { color.as_str() } else { "none" }
        ),
        Kind::Arrow => {
            if obj.points.len() != 2 {
                return String::new();
            }
            let (x1, y1) = (obj.points[0].0 - ox, obj.points[0].1 - oy);
            let (x2, y2) = (obj.points[1].0 - ox, obj.points[1].1 - oy);
            let angle = (y2 - y1).atan2(x2 - x1);
            let head = (stroke * 4.5).max(14.0);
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
                "<line x1=\"{x1:.1}\" y1=\"{y1:.1}\" x2=\"{x2:.1}\" y2=\"{y2:.1}\" stroke=\"{color}\" stroke-width=\"{stroke}\" stroke-linecap=\"round\"/>\
                 <polygon points=\"{x2:.1},{y2:.1} {hx1:.1},{hy1:.1} {hx2:.1},{hy2:.1}\" fill=\"{color}\"/>"
            )
        }
        Kind::Text => format!(
            "<text x=\"{:.1}\" y=\"{:.1}\" font-family=\"Meiryo UI, Segoe UI, Noto Sans JP, sans-serif\" font-size=\"{:.1}\" font-weight=\"700\" fill=\"{color}\">{}</text>",
            obj.x - ox,
            obj.y - oy + obj.font_size,
            obj.font_size,
            escape_xml(&obj.text)
        ),
    }
}

fn render_svg(svg: &str, width: u32, height: u32) -> Option<image::RgbaImage> {
    render_svg_scaled(svg, width, height, 1.0)
}

fn render_svg_scaled(svg: &str, width: u32, height: u32, scale: f32) -> Option<image::RgbaImage> {
    // System font enumeration is expensive; cache the database once
    // instead of reloading it on every preview paint.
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
        resvg::tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    image::RgbaImage::from_raw(width, height, pixmap.take())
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
        window.set_base_image(editor.preview_image());
        window.set_overlay_image(slint::Image::default());
        window.set_tool(editor.tool.clone().into());
        window.set_ink(editor.color.clone().into());
        window.set_stroke(editor.stroke as i32);
        window.set_fill_on(editor.fill);
        window.set_can_undo(editor.can_undo());
        window.set_can_redo(editor.can_redo());
        window.set_has_selection(editor.selected.is_some());
        let (sx, sy, sw, sh) = editor
            .selected
            .and_then(|index| editor.objects.get(index))
            .map(|obj| obj.bbox())
            .unwrap_or((0.0, 0.0, 0.0, 0.0));
        window.set_sel_x(sx);
        window.set_sel_y(sy);
        window.set_sel_w(sw);
        window.set_sel_h(sh);
        let (cx, cy, cw, ch) = editor.crop.unwrap_or((0.0, 0.0, 0.0, 0.0));
        window.set_crop_x(cx);
        window.set_crop_y(cy);
        window.set_crop_w(cw);
        window.set_crop_h(ch);
        match &editor.text_edit {
            Some(edit) => {
                window.set_text_editing(true);
                window.set_text_x(edit.x);
                window.set_text_y(edit.y);
                let size = edit
                    .index
                    .and_then(|index| editor.objects.get(index))
                    .map(|obj| obj.font_size)
                    .unwrap_or((editor.stroke * 7.0).clamp(18.0, 64.0));
                window.set_text_size(size);
            }
            None => window.set_text_editing(false),
        }
        window.set_status(
            format!(
                "{}×{} · オブジェクト{}件{} · V選択 Pペン L直線 A矢印 R四角 E円 H蛍光 N番号 Bモザイク Tテキスト C切り抜き、Shiftで正方形/45°、Ctrl+Z/Y、Ctrl+D複製",
                editor.base.width(),
                editor.base.height(),
                editor.objects.len(),
                if editor.crop.is_some() {
                    " · 切り抜きあり"
                } else {
                    ""
                }
            )
            .into(),
        );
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
    window.set_img_w(base.width() as i32);
    window.set_img_h(base.height() as i32);
    window.set_base_image(slint::Image::from_rgba8(
        slint::SharedPixelBuffer::clone_from_slice(base.as_raw(), base.width(), base.height()),
    ));
    EDITOR.with(|slot| *slot.borrow_mut() = Some(Editor::new(base, room_id)));

    let weak = window.as_weak();
    window.on_tool_picked(move |tool| {
        EDITOR.with(|slot| {
            if let Some(editor) = slot.borrow_mut().as_mut() {
                editor.set_tool(tool.as_str());
            }
        });
        if let Some(window) = weak.upgrade() {
            paint(&window);
        }
    });
    let weak = window.as_weak();
    window.on_color_picked(move |color| {
        EDITOR.with(|slot| {
            if let Some(editor) = slot.borrow_mut().as_mut() {
                editor.apply_color(color.as_str());
            }
        });
        if let Some(window) = weak.upgrade() {
            paint(&window);
        }
    });
    let weak = window.as_weak();
    window.on_stroke_picked(move |stroke| {
        EDITOR.with(|slot| {
            if let Some(editor) = slot.borrow_mut().as_mut() {
                editor.apply_stroke(stroke as f32);
            }
        });
        if let Some(window) = weak.upgrade() {
            paint(&window);
        }
    });
    let weak = window.as_weak();
    window.on_canvas_pointer(move |phase, x, y, shift| {
        let mut draft = None;
        EDITOR.with(|slot| {
            if let Some(editor) = slot.borrow_mut().as_mut() {
                editor.pointer_shift(phase, x, y, shift);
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
        if let Some(window) = weak.upgrade() {
            paint(&window);
        }
    });
    let weak = window.as_weak();
    let app_weak = ui.as_weak();
    let shared = state.clone();
    window.on_act(move |act| {
        match act.as_str() {
            "undo" => EDITOR.with(|slot| {
                if let Some(editor) = slot.borrow_mut().as_mut() {
                    editor.undo();
                }
            }),
            "redo" => EDITOR.with(|slot| {
                if let Some(editor) = slot.borrow_mut().as_mut() {
                    editor.redo();
                }
            }),
            "fill" => EDITOR.with(|slot| {
                if let Some(editor) = slot.borrow_mut().as_mut() {
                    editor.toggle_fill();
                }
            }),
            "duplicate" => EDITOR.with(|slot| {
                if let Some(editor) = slot.borrow_mut().as_mut() {
                    editor.duplicate_selected();
                }
            }),
            "front" => EDITOR.with(|slot| {
                if let Some(editor) = slot.borrow_mut().as_mut() {
                    editor.reorder_selected(1);
                }
            }),
            "back" => EDITOR.with(|slot| {
                if let Some(editor) = slot.borrow_mut().as_mut() {
                    editor.reorder_selected(-1);
                }
            }),
            "delete" => EDITOR.with(|slot| {
                if let Some(editor) = slot.borrow_mut().as_mut() {
                    editor.delete_selected();
                }
            }),
            "reset" => EDITOR.with(|slot| {
                if let Some(editor) = slot.borrow_mut().as_mut() {
                    editor.reset_to_original();
                }
            }),
            "crop-reset" => EDITOR.with(|slot| {
                if let Some(editor) = slot.borrow_mut().as_mut() {
                    if editor.crop.is_some() {
                        editor.push_undo();
                        editor.crop = None;
                    }
                }
            }),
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
            _ => {}
        }
        if let Some(window) = weak.upgrade() {
            paint(&window);
        }
    });
    window.window().on_close_requested(|| {
        close_window();
        slint::CloseRequestResponse::HideWindow
    });
    paint(&window);
    let _ = window.show();
    WINDOW.with(|slot| *slot.borrow_mut() = Some(window));
}

#[cfg(test)]
mod tests {
    use super::{Editor, Kind};

    fn editor() -> Editor {
        Editor::new(image::RgbaImage::new(200, 100), "room".into())
    }

    #[test]
    fn draw_move_resize_delete_and_undo_redo() {
        let mut editor = editor();
        editor.tool = "rect".into();
        editor.pointer(0, 10.0, 10.0);
        editor.pointer(1, 60.0, 40.0);
        editor.pointer(2, 60.0, 40.0);
        assert_eq!(editor.objects.len(), 1);
        assert_eq!(editor.objects[0].bbox(), (10.0, 10.0, 50.0, 30.0));

        editor.tool = "select".into();
        editor.pointer(0, 20.0, 20.0);
        editor.pointer(1, 30.0, 25.0);
        editor.pointer(2, 30.0, 25.0);
        assert_eq!(editor.objects[0].bbox(), (20.0, 15.0, 50.0, 30.0));

        // Corner resize from bottom-right.
        editor.pointer(0, 70.0, 45.0);
        editor.pointer(1, 90.0, 65.0);
        editor.pointer(2, 90.0, 65.0);
        assert_eq!(editor.objects[0].bbox(), (20.0, 15.0, 70.0, 50.0));

        editor.undo();
        assert_eq!(editor.objects[0].bbox(), (20.0, 15.0, 50.0, 30.0));
        editor.redo();
        assert_eq!(editor.objects[0].bbox(), (20.0, 15.0, 70.0, 50.0));

        editor.selected = Some(0);
        editor.delete_selected();
        assert!(editor.objects.is_empty());
        editor.undo();
        assert_eq!(editor.objects.len(), 1);
    }

    #[test]
    fn pen_arrow_text_crop_and_render() {
        let mut editor = editor();
        editor.tool = "pen".into();
        editor.pointer(0, 5.0, 5.0);
        editor.pointer(1, 50.0, 20.0);
        editor.pointer(1, 90.0, 5.0);
        editor.pointer(2, 90.0, 5.0);
        editor.tool = "arrow".into();
        editor.pointer(0, 10.0, 80.0);
        editor.pointer(1, 120.0, 60.0);
        editor.pointer(2, 120.0, 60.0);
        editor.tool = "text".into();
        editor.pointer(0, 20.0, 30.0);
        assert!(editor.text_edit.is_some());
        editor.commit_text("確認 <here>");
        assert_eq!(editor.objects.len(), 3);
        assert_eq!(editor.objects[2].kind, Kind::Text);
        let svg = editor.svg_overlay(200, 100, (0.0, 0.0));
        assert!(svg.contains("確認 &lt;here&gt;"));
        assert!(svg.contains("<polygon"));

        editor.tool = "crop".into();
        editor.pointer(0, 10.0, 10.0);
        editor.pointer(1, 110.0, 60.0);
        editor.pointer(2, 110.0, 60.0);
        let png = editor.render_png().expect("render");
        let decoded = image::load_from_memory(&png).expect("png");
        assert_eq!((decoded.width(), decoded.height()), (100, 50));
        editor.undo();
        assert!(editor.crop.is_none());
    }

    #[test]
    fn line_highlight_step_mosaic_fill_and_memory() {
        let mut editor = Editor::new(
            image::RgbaImage::from_pixel(200, 100, image::Rgba([255, 0, 0, 255])),
            "room".into(),
        );
        // Straight line with Shift snap to horizontal.
        editor.set_tool("line");
        editor.pointer_shift(0, 10.0, 10.0, false);
        editor.pointer_shift(1, 90.0, 16.0, true);
        editor.pointer_shift(2, 90.0, 16.0, true);
        assert_eq!(editor.objects[0].kind, Kind::Line);
        assert!((editor.objects[0].points[1].1 - 10.0).abs() < 0.01);
        // Highlighter + per-tool memory: change color on highlight,
        // switch away and back, color is remembered per tool.
        editor.set_tool("highlight");
        editor.apply_color("#1d74f5");
        editor.pointer(0, 10.0, 50.0);
        editor.pointer(1, 80.0, 50.0);
        editor.pointer(2, 80.0, 50.0);
        assert_eq!(editor.objects[1].kind, Kind::Highlight);
        editor.set_tool("pen");
        assert_eq!(editor.color, "#e01e2b");
        editor.set_tool("highlight");
        assert_eq!(editor.color, "#1d74f5");
        // Numbered steps auto-increment, duplicate renumbers.
        editor.set_tool("step");
        editor.pointer(0, 30.0, 30.0);
        editor.pointer(0, 70.0, 30.0);
        assert_eq!(editor.objects[2].number, 1);
        assert_eq!(editor.objects[3].number, 2);
        editor.selected = Some(3);
        editor.duplicate_selected();
        assert_eq!(editor.objects[4].number, 3);
        // Filled rect renders fill in SVG.
        editor.set_tool("rect");
        editor.fill = true;
        editor.pointer(0, 120.0, 10.0);
        editor.pointer(1, 170.0, 40.0);
        editor.pointer(2, 170.0, 40.0);
        let svg = editor.svg_overlay(200, 100, (0.0, 0.0));
        assert!(svg.contains("fill-opacity"));
        assert!(svg.contains("stroke-opacity"));
        // Mosaic pixelates: checkerboard base becomes averaged blocks.
        let mut check = image::RgbaImage::new(64, 64);
        for (x, y, px) in check.enumerate_pixels_mut() {
            *px = if (x + y) % 2 == 0 {
                image::Rgba([0, 0, 0, 255])
            } else {
                image::Rgba([255, 255, 255, 255])
            };
        }
        let mut editor2 = Editor::new(check, "room".into());
        editor2.set_tool("mosaic");
        editor2.pointer(0, 0.0, 0.0);
        editor2.pointer(1, 64.0, 64.0);
        editor2.pointer(2, 64.0, 64.0);
        let png = editor2.render_png().expect("render");
        let decoded = image::load_from_memory(&png).expect("png").into_rgba8();
        let px = decoded.get_pixel(8, 8).0;
        assert!(px[0] > 100 && px[0] < 155, "averaged gray, got {px:?}");
        // Undo removes mosaic, original pixels return.
        editor2.undo();
        assert!(!editor2.has_mosaic());
    }

    #[test]
    fn mosaic_is_a_removable_layer_over_earlier_objects_and_reset_restores() {
        // White base, red filled rect, mosaic over half the rect: the
        // mosaic pixelates the composited rect, not just the base.
        let mut editor = Editor::new(
            image::RgbaImage::from_pixel(64, 64, image::Rgba([255, 255, 255, 255])),
            "room".into(),
        );
        editor.set_tool("rect");
        editor.fill = true;
        editor.apply_color("#ff0000");
        editor.pointer(0, 0.0, 0.0);
        editor.pointer(1, 64.0, 64.0);
        editor.pointer(2, 64.0, 64.0);
        editor.set_tool("mosaic");
        editor.pointer(0, 0.0, 0.0);
        editor.pointer(1, 32.0, 64.0);
        editor.pointer(2, 32.0, 64.0);
        assert!(editor.has_mosaic());
        let png = editor.render_png().expect("render");
        let decoded = image::load_from_memory(&png).expect("png").into_rgba8();
        // Inside mosaic: averaged red/white edge blocks stay reddish.
        assert!(decoded.get_pixel(8, 8).0[0] > 150);
        // Delete the mosaic object: original rect returns untouched.
        editor.selected = Some(1);
        editor.delete_selected();
        assert!(!editor.has_mosaic());
        let png = editor.render_png().expect("render");
        let decoded = image::load_from_memory(&png).expect("png").into_rgba8();
        // The filled rect (30% fill opacity over white) is back exactly.
        assert!(decoded.get_pixel(8, 8).0[0] > 200);
        assert_eq!(decoded.get_pixel(8, 8).0, decoded.get_pixel(56, 8).0);
        // Undo brings the mosaic back; redo deletes it again.
        editor.undo();
        assert!(editor.has_mosaic());
        editor.redo();
        assert!(!editor.has_mosaic());
        // Reset to original clears objects + crop, undo restores them.
        editor.crop = Some((0.0, 0.0, 32.0, 32.0));
        editor.reset_to_original();
        assert!(editor.objects.is_empty());
        assert!(editor.crop.is_none());
        editor.undo();
        assert_eq!(editor.objects.len(), 1);
        assert!(editor.crop.is_some());
    }

    #[test]
    fn degenerate_click_adds_nothing() {
        let mut editor = editor();
        editor.tool = "circle".into();
        editor.pointer(0, 50.0, 50.0);
        editor.pointer(2, 50.0, 50.0);
        assert!(editor.objects.is_empty());
        assert!(!editor.can_undo());
    }
}
