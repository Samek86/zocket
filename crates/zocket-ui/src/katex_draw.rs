//! Native layout for the KaTeX subset the message view draws.
//!
//! Positions are in pixels, y downward. While a box is being built, y is
//! relative to that box's baseline. [`Scene`] shifts the ink so y is the top.

use std::sync::OnceLock;

use slint::fontique_012::fontique::{self, FontInfo};

use crate::katex_symbols::{self, Class};

pub const TAG_BASE: u8 = 0;
pub const TAG_SUP: u8 = 1;
pub const TAG_SUB: u8 = 2;
pub const TAG_NUM: u8 = 3;
pub const TAG_DEN: u8 = 4;
pub const TAG_ACCENT: u8 = 5;

#[derive(Clone, Debug)]
pub struct Glyph {
    pub text: String,
    pub x: f32,
    pub y: f32,
    pub size: f32,
    pub italic: bool,
    pub bold: bool,
    /// Empty keeps the body face. Set only for Mathematical Alphanumeric glyphs.
    pub family: String,
    /// Input character, or `'\0'` when this run is not one source character.
    #[allow(dead_code)]
    pub source: char,
    /// 0 base, 1 superscript, 2 subscript, 3 numerator, 4 denominator, 5 accent.
    #[allow(dead_code)]
    pub tag: u8,
}

#[derive(Clone, Debug)]
pub struct Rule {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    /// 0 is a fraction or accent bar. 1 is the red error border.
    pub kind: u8,
}

#[derive(Clone, Debug)]
pub struct Scene {
    pub width: f32,
    pub height: f32,
    pub ascent: f32,
    pub glyphs: Vec<Glyph>,
    pub rules: Vec<Rule>,
    pub display: bool,
    pub error_text: String,
    pub pad_x: f32,
    pub pad_y: f32,
    /// Inline error margin on each side (`katex-inline-error` is `0 5px`).
    pub margin_x: f32,
    /// Block errors stretch to the message column.
    pub fill_width: bool,
    pub plain: String,
    /// Layout counters below are what the parity tests assert.
    #[allow(dead_code)]
    pub error: bool,
    #[allow(dead_code)]
    pub bold: bool,
    #[allow(dead_code)]
    pub italic: bool,
    #[allow(dead_code)]
    pub center_text: bool,
    #[allow(dead_code)]
    pub frac_bars: u32,
    #[allow(dead_code)]
    pub scripts: u32,
    #[allow(dead_code)]
    pub sup_above: bool,
    #[allow(dead_code)]
    pub sub_below: bool,
    #[allow(dead_code)]
    pub grids: u32,
    #[allow(dead_code)]
    pub grid_rows: u32,
    #[allow(dead_code)]
    pub grid_cols: u32,
    #[allow(dead_code)]
    pub accents: u32,
    #[allow(dead_code)]
    pub italic_var: bool,
}

pub enum Outcome {
    Scene(Scene),
    /// KaTeX 0.9 would draw this, and this client does not.
    Source(String),
}

struct Meta {
    frac_bars: u32,
    scripts: u32,
    sup_above: bool,
    sub_below: bool,
    grids: u32,
    grid_rows: u32,
    grid_cols: u32,
    accents: u32,
    italic_var: bool,
}

#[derive(Clone, Copy)]
enum Style {
    Display,
    Text,
    Script,
    ScriptScript,
}

impl Style {
    fn em(self) -> f32 {
        match self {
            Style::Display | Style::Text => 14.0,
            Style::Script => 9.8,
            Style::ScriptScript => 7.0,
        }
    }

    fn smaller(self) -> Style {
        match self {
            Style::Display => Style::Text,
            Style::Text => Style::Script,
            Style::Script | Style::ScriptScript => Style::ScriptScript,
        }
    }

    fn tight(self) -> bool {
        matches!(self, Style::Script | Style::ScriptScript)
    }
}

#[derive(Clone, Copy)]
struct Face {
    math_italic: bool,
    italic: bool,
    bold: bool,
}

impl Face {
    fn math() -> Self {
        Self {
            math_italic: true,
            italic: false,
            bold: false,
        }
    }

    fn roman(bold: bool) -> Self {
        Self {
            math_italic: false,
            italic: false,
            bold,
        }
    }
}

#[derive(Clone, Copy)]
enum FracKind {
    Frac,
    Dfrac,
    Tfrac,
    Atop,
    Choose,
    Dchoose,
}

#[derive(Clone, Copy)]
enum AccentKind {
    Hat,
    Bar,
    Vec,
    Dot,
    Ddot,
    Tilde,
    WideHat,
    WideTilde,
    Over,
    Under,
    Acute,
    Grave,
    Breve,
    Check,
}

#[derive(Clone, Copy)]
enum Align {
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy)]
enum CellStyle {
    Text,
    Display,
}

enum Node {
    Row(Vec<Node>),
    Atom {
        text: String,
        plain: String,
        class: Class,
        source: char,
        math_italic: bool,
        italic: bool,
        bold: bool,
        limits: bool,
        symbol_op: bool,
    },
    Spaced {
        class: Class,
        body: Box<Node>,
    },
    Frac {
        num: Box<Node>,
        den: Box<Node>,
        kind: FracKind,
    },
    Sqrt {
        index: Option<Box<Node>>,
        body: Box<Node>,
    },
    Script {
        base: Box<Node>,
        sup: Option<Box<Node>>,
        sub: Option<Box<Node>>,
        force: Option<bool>,
        default_limits: bool,
    },
    Accent {
        kind: AccentKind,
        body: Box<Node>,
    },
    Grid {
        rows: Vec<Vec<Node>>,
        align: Vec<Align>,
        gap_before: Vec<f32>,
        left: String,
        right: String,
        cell: CellStyle,
        row_gap: f32,
    },
    Delim {
        left: String,
        body: Box<Node>,
        right: String,
    },
    Glue(f32),
    Not(Box<Node>),
    Infix(FracKind, usize, usize),
}

impl Node {
    fn class(&self) -> Class {
        match self {
            Node::Atom { class, .. } | Node::Spaced { class, .. } => *class,
            _ => Class::Ord,
        }
    }
}

struct Built {
    w: f32,
    ascent: f32,
    depth: f32,
    glyphs: Vec<Glyph>,
    rules: Vec<Rule>,
}

pub fn typeset(latex: &str, display: bool) -> Outcome {
    let chars: Vec<char> = latex.chars().collect();
    let mut parser = Parser {
        c: &chars,
        i: 0,
        face: Face::math(),
        stop_bracket: false,
    };
    match parser.parse_math() {
        Ok(node) => {
            let style = if display { Style::Display } else { Style::Text };
            let mut meta = Meta {
                frac_bars: 0,
                scripts: 0,
                sup_above: false,
                sub_below: false,
                grids: 0,
                grid_rows: 0,
                grid_cols: 0,
                accents: 0,
                italic_var: false,
            };
            let built = build(&node, style, TAG_BASE, &mut meta);
            let plain = plain_of(&node);
            if built.glyphs.is_empty() && built.rules.is_empty() && plain.trim().is_empty() {
                return Outcome::Source(show_source(latex));
            }
            Outcome::Scene(scene_of(built, display, plain, &meta))
        }
        Err(Fail::Skip) => Outcome::Source(show_source(latex)),
        Err(Fail::Msg(message)) => Outcome::Scene(error_scene(&message, display)),
    }
}

fn show_source(latex: &str) -> String {
    let mut out = String::new();
    for ch in latex.chars() {
        match ch {
            '_' => out.push('\u{FF3F}'),
            '*' => out.push('\u{FF0A}'),
            '~' => out.push('\u{FF5E}'),
            '`' => out.push('\u{FF40}'),
            '[' => out.push('\u{FF3B}'),
            ']' => out.push('\u{FF3D}'),
            _ => out.push(ch),
        }
    }
    out
}

fn error_scene(message: &str, display: bool) -> Scene {
    let pad_x = 8.0;
    let pad_y = 2.0;
    let text_w = text_width(message, 14.0, true);
    let inner = text_w.clamp(8.0, 440.0);
    let lines = (text_w / inner).ceil().max(1.0);
    let width = inner + pad_x * 2.0 + 2.0;
    let height = lines * 18.0 + pad_y * 2.0 + 2.0;
    Scene {
        width,
        height,
        ascent: height * 0.72,
        glyphs: Vec::new(),
        rules: vec![Rule {
            x: 0.0,
            y: 0.0,
            w: width,
            h: height,
            kind: 1,
        }],
        display,
        error: true,
        error_text: message.to_string(),
        bold: true,
        italic: true,
        center_text: true,
        pad_x,
        pad_y,
        margin_x: if display { 0.0 } else { 5.0 },
        fill_width: display,
        plain: message.to_string(),
        frac_bars: 0,
        scripts: 0,
        sup_above: false,
        sub_below: false,
        grids: 0,
        grid_rows: 0,
        grid_cols: 0,
        accents: 0,
        italic_var: false,
    }
}

fn scene_of(built: Built, display: bool, plain: String, meta: &Meta) -> Scene {
    let pad = 1.0;
    let mut top = 0.0_f32;
    let mut bot = 0.0_f32;
    for glyph in &built.glyphs {
        top = top.min(glyph.y);
        bot = bot.max(glyph.y + glyph.size);
    }
    for rule in &built.rules {
        top = top.min(rule.y);
        bot = bot.max(rule.y + rule.h);
    }
    let shift = -top + pad;
    let mut glyphs = built.glyphs;
    let mut rules = built.rules;
    for glyph in &mut glyphs {
        glyph.x += pad;
        glyph.y += shift;
    }
    for rule in &mut rules {
        rule.x += pad;
        rule.y += shift;
    }
    Scene {
        width: built.w + pad * 2.0,
        height: (bot - top) + pad * 2.0,
        ascent: built.ascent + pad,
        glyphs,
        rules,
        display,
        error: false,
        error_text: String::new(),
        bold: false,
        italic: false,
        center_text: false,
        pad_x: 0.0,
        pad_y: 0.0,
        margin_x: 0.0,
        fill_width: false,
        plain,
        frac_bars: meta.frac_bars,
        scripts: meta.scripts,
        sup_above: meta.sup_above,
        sub_below: meta.sub_below,
        grids: meta.grids,
        grid_rows: meta.grid_rows,
        grid_cols: meta.grid_cols,
        accents: meta.accents,
        italic_var: meta.italic_var,
    }
}

fn text_width(text: &str, size: f32, bold: bool) -> f32 {
    text.chars().map(|ch| advance(ch, size, bold)).sum()
}

fn advance(ch: char, size: f32, bold: bool) -> f32 {
    let em = size;
    let scale = if bold { 1.05 } else { 1.0 };
    let unit = match ch {
        ' ' | '\u{00a0}' => 0.33,
        'i' | 'l' | 'I' | 'j' | 'f' | 't' | '\'' | '′' | ',' | '.' | '|' => 0.30,
        'm' | 'w' | 'M' | 'W' => 0.86,
        '0'..='9' => 0.56,
        'a'..='z' | 'A'..='Z' => 0.53,
        '(' | ')' | '[' | ']' | '{' | '}' => 0.40,
        _ if (0x1100..=0x115F).contains(&(ch as u32))
            || (0x2E80..=0xA4CF).contains(&(ch as u32))
            || (0xAC00..=0xD7A3).contains(&(ch as u32)) =>
        {
            1.0
        }
        _ => 0.62,
    };
    unit * em * scale
}

fn math_letter(ch: char) -> char {
    match ch {
        'A'..='Z' => char::from_u32(0x1D434 + (ch as u32 - 'A' as u32)).unwrap_or(ch),
        'h' => '\u{210E}',
        'a'..='z' => char::from_u32(0x1D44E + (ch as u32 - 'a' as u32)).unwrap_or(ch),
        _ => ch,
    }
}

fn math_family() -> Option<&'static str> {
    static CACHE: OnceLock<String> = OnceLock::new();
    let name = CACHE.get_or_init(probe_math_family);
    if name.is_empty() {
        None
    } else {
        Some(name.as_str())
    }
}

fn probe_math_family() -> String {
    let mut collection = fontique::Collection::new(fontique::CollectionOptions {
        shared: false,
        system_fonts: true,
    });
    for name in [
        "DejaVu Serif",
        "FreeSerif",
        "STIX Two Math",
        "Latin Modern Math",
        "Noto Sans Math",
    ] {
        let Some(family) = collection.family_by_name(name) else {
            continue;
        };
        let Some(font) = family.default_font() else {
            continue;
        };
        if face_has_math_italic(font) {
            return name.to_string();
        }
    }
    String::new()
}

fn face_has_math_italic(font: &FontInfo) -> bool {
    let Some(blob) = font.load(None) else {
        return false;
    };
    let Some(cmap) = font.charmap_index().charmap(blob.as_ref()) else {
        return false;
    };
    let has = |cp: u32| cmap.map(cp).is_some_and(|id| id != 0);
    has(0x1D44E) && has(0x1D434) && has(0x210E)
}

fn is_greek(ch: char) -> bool {
    ('\u{0391}'..='\u{03D6}').contains(&ch)
}

enum Fail {
    Msg(String),
    Skip,
}

struct Tok {
    text: String,
    start: usize,
    end: usize,
}

struct Parser<'a> {
    c: &'a [char],
    i: usize,
    face: Face,
    /// `\sqrt[…]` treats `]` as the end of the index.
    stop_bracket: bool,
}

impl<'a> Parser<'a> {
    fn parse_math(&mut self) -> Result<Node, Fail> {
        let nodes = self.atoms()?;
        self.skip();
        if self.i < self.c.len() {
            let tok = self.peek_tok();
            return Err(self.fail(
                &format!("Expected 'EOF', got '{}'", tok.text),
                tok.start,
                tok.end,
            ));
        }
        self.resolve(nodes)
    }

    fn atoms(&mut self) -> Result<Vec<Node>, Fail> {
        let mut out = Vec::new();
        loop {
            self.skip();
            if self.i >= self.c.len() || self.at_stop() {
                break;
            }
            match self.atom()? {
                Some(node) => out.push(node),
                None => break,
            }
        }
        Ok(out)
    }

    fn atom(&mut self) -> Result<Option<Node>, Fail> {
        self.skip();
        if self.i >= self.c.len() || self.at_stop() {
            return Ok(None);
        }
        if self.peek_cmd().as_deref() == Some("limits")
            || self.peek_cmd().as_deref() == Some("nolimits")
        {
            return self.attach(None);
        }
        let starter = matches!(self.peek(), Some('^' | '_' | '\''));
        let base = if starter { None } else { self.nucleus()? };
        if base.is_none() && !starter {
            return Ok(None);
        }
        self.attach(base)
    }

    fn nucleus(&mut self) -> Result<Option<Node>, Fail> {
        self.skip();
        if self.i >= self.c.len() || self.at_stop() {
            return Ok(None);
        }
        if self.peek() == Some('{') {
            return Ok(Some(self.group()?));
        }
        if self.peek() == Some('\\') {
            return self.command();
        }
        if matches!(self.peek(), Some('^' | '_' | '\'')) {
            return Ok(None);
        }
        let ch = self.c[self.i];
        self.i += 1;
        Ok(Some(self.char_node(ch)))
    }

    fn group(&mut self) -> Result<Node, Fail> {
        self.i += 1;
        let nodes = self.atoms()?;
        let tok = self.peek_tok();
        if self.peek() != Some('}') {
            return Err(self.fail(
                &format!("Expected '}}', got '{}'", tok.text),
                tok.start,
                tok.end,
            ));
        }
        self.i += 1;
        self.resolve(nodes)
    }

    fn attach(&mut self, base: Option<Node>) -> Result<Option<Node>, Fail> {
        let mut sup = None;
        let mut sub = None;
        let mut force = None;
        loop {
            self.skip();
            let tok = self.peek_tok();
            if matches!(self.peek_cmd().as_deref(), Some("limits" | "nolimits")) {
                let on = self.peek_cmd().as_deref() == Some("limits");
                self.consume_cmd();
                if !is_op(base.as_ref()) {
                    return Err(self.fail(
                        "Limit controls must follow a math operator",
                        tok.start,
                        tok.end,
                    ));
                }
                force = Some(on);
                continue;
            }
            if self.peek() == Some('^') {
                if sup.is_some() {
                    return Err(self.fail("Double superscript", tok.start, tok.end));
                }
                self.i += 1;
                sup = Some(self.script_arg(&tok)?);
                continue;
            }
            if self.peek() == Some('_') {
                if sub.is_some() {
                    return Err(self.fail("Double subscript", tok.start, tok.end));
                }
                self.i += 1;
                sub = Some(self.script_arg(&tok)?);
                continue;
            }
            if self.peek() == Some('\'') {
                if sup.is_some() {
                    return Err(self.fail("Double superscript", tok.start, tok.end));
                }
                let mut marks = String::new();
                while self.peek() == Some('\'') {
                    marks.push('\u{2032}');
                    self.i += 1;
                }
                let mut node = text_atom(marks, Class::Ord, false);
                if self.peek() == Some('^') {
                    let caret = self.peek_tok();
                    self.i += 1;
                    let extra = self.script_arg(&caret)?;
                    node = Node::Row(vec![node, extra]);
                }
                sup = Some(node);
                continue;
            }
            break;
        }
        if sup.is_none() && sub.is_none() && force.is_none() {
            return Ok(base);
        }
        let base = base.unwrap_or_else(|| Node::Row(Vec::new()));
        if force.is_some() && !is_op(Some(&base)) {
            return Err(self.fail("Limit controls must follow a math operator", 0, 0));
        }
        let default_limits = match &base {
            Node::Atom { limits, .. } => *limits,
            _ => false,
        };
        Ok(Some(Node::Script {
            base: Box::new(base),
            sup: sup.map(Box::new),
            sub: sub.map(Box::new),
            force,
            default_limits,
        }))
    }

    fn script_arg(&mut self, caret: &Tok) -> Result<Node, Fail> {
        self.skip();
        match self.group_or_symbol()? {
            Some(node) => Ok(node),
            None => Err(self.fail(
                &format!("Expected group after '{}'", caret.text),
                caret.start,
                caret.end,
            )),
        }
    }

    fn group_or_symbol(&mut self) -> Result<Option<Node>, Fail> {
        self.skip();
        if self.peek() == Some('{') {
            return Ok(Some(self.group()?));
        }
        self.nucleus()
    }

    fn require_group(&mut self, func: &str) -> Result<Node, Fail> {
        self.skip();
        let tok = self.peek_tok();
        match self.group_or_symbol()? {
            Some(node) => Ok(node),
            None => Err(self.fail(
                &format!("Expected group after '\\{func}'"),
                tok.start,
                tok.end,
            )),
        }
    }

    fn command(&mut self) -> Result<Option<Node>, Fail> {
        let (name, start, end) = self.read_cmd();
        if matches!(name.as_str(), "end" | "right" | "cr" | "\\") {
            self.i = start;
            return Ok(None);
        }
        if let Some(node) = self.builtin(&name, start, end)? {
            return Ok(Some(node));
        }
        if let Some(op) = named_op(&name) {
            return Ok(Some(op_node(&name, op)));
        }
        if let Some(sym) = katex_symbols::symbol(&name) {
            return Ok(Some(symbol_node(sym)));
        }
        if katex_symbols::known(&name) {
            return Err(Fail::Skip);
        }
        self.i = start;
        Ok(None)
    }

    fn builtin(&mut self, name: &str, start: usize, end: usize) -> Result<Option<Node>, Fail> {
        let node = match name {
            "frac" => self.frac(FracKind::Frac)?,
            "dfrac" => self.frac(FracKind::Dfrac)?,
            "tfrac" => self.frac(FracKind::Tfrac)?,
            "binom" => self.frac(FracKind::Choose)?,
            "dbinom" => self.frac(FracKind::Dchoose)?,
            "tbinom" => self.frac(FracKind::Choose)?,
            "over" | "atop" | "choose" => {
                let kind = match name {
                    "atop" => FracKind::Atop,
                    "choose" => FracKind::Choose,
                    _ => FracKind::Frac,
                };
                return Ok(Some(Node::Infix(kind, start, end)));
            }
            "sqrt" => self.sqrt()?,
            "text" | "textrm" | "textnormal" | "textsf" | "texttt" => {
                self.text_group(false, false)?
            }
            "textbf" => self.text_group(true, false)?,
            "textit" => self.text_group(false, true)?,
            "mathrm" | "mathsf" | "mathtt" => self.faced(Face::roman(false), name)?,
            "mathbf" | "bold" => self.faced(Face::roman(true), name)?,
            "mathit" => self.faced(Face::math(), name)?,
            "operatorname" => self.operator_name()?,
            "hat" => self.accent(AccentKind::Hat)?,
            "bar" => self.accent(AccentKind::Bar)?,
            "vec" => self.accent(AccentKind::Vec)?,
            "dot" => self.accent(AccentKind::Dot)?,
            "ddot" => self.accent(AccentKind::Ddot)?,
            "tilde" => self.accent(AccentKind::Tilde)?,
            "widehat" => self.accent(AccentKind::WideHat)?,
            "widetilde" => self.accent(AccentKind::WideTilde)?,
            "overline" => self.accent(AccentKind::Over)?,
            "underline" => self.accent(AccentKind::Under)?,
            "acute" => self.accent(AccentKind::Acute)?,
            "grave" => self.accent(AccentKind::Grave)?,
            "breve" => self.accent(AccentKind::Breve)?,
            "check" => self.accent(AccentKind::Check)?,
            "left" => self.left_right()?,
            "begin" => self.begin()?,
            "not" => self.not_overlay()?,
            "quad" => Node::Glue(1.0),
            "qquad" => Node::Glue(2.0),
            "enspace" => Node::Glue(0.5),
            "," | "thinspace" => Node::Glue(0.166),
            ":" | "medspace" => Node::Glue(0.222),
            ";" | "thickspace" => Node::Glue(0.277),
            "!" => Node::Glue(-0.166),
            " " => Node::Glue(0.33),
            "{" | "}" | "%" | "$" | "&" | "#" | "_" => {
                text_atom(name.to_string(), Class::Ord, false)
            }
            "|" => text_atom("\u{2016}".into(), Class::Ord, false),
            _ => return Ok(None),
        };
        Ok(Some(node))
    }

    fn frac(&mut self, kind: FracKind) -> Result<Node, Fail> {
        let num = self.require_group(frac_name(kind))?;
        let den = self.require_group(frac_name(kind))?;
        Ok(Node::Frac {
            num: Box::new(num),
            den: Box::new(den),
            kind,
        })
    }

    fn sqrt(&mut self) -> Result<Node, Fail> {
        self.skip();
        let index = if self.peek() == Some('[') {
            self.i += 1;
            let saved = self.stop_bracket;
            self.stop_bracket = true;
            let inner = self.atoms()?;
            self.stop_bracket = saved;
            let tok = self.peek_tok();
            if self.peek() != Some(']') {
                return Err(self.fail(
                    &format!("Expected ']', got '{}'", tok.text),
                    tok.start,
                    tok.end,
                ));
            }
            self.i += 1;
            Some(Box::new(self.resolve(inner)?))
        } else {
            None
        };
        let body = self.require_group("sqrt")?;
        Ok(Node::Sqrt {
            index,
            body: Box::new(body),
        })
    }

    fn accent(&mut self, kind: AccentKind) -> Result<Node, Fail> {
        let body = self.require_group(accent_name(kind))?;
        Ok(Node::Accent {
            kind,
            body: Box::new(body),
        })
    }

    fn text_group(&mut self, bold: bool, italic: bool) -> Result<Node, Fail> {
        self.skip();
        let tok = self.peek_tok();
        if self.peek() != Some('{') {
            if let Some(ch) = self.peek() {
                if ch != '\\' {
                    self.i += 1;
                    return Ok(text_run(ch.to_string(), bold, italic));
                }
            }
            return Err(self.fail("Expected group after '\\text'", tok.start, tok.end));
        }
        self.i += 1;
        let mut parts = Vec::new();
        let mut buf = String::new();
        let flush = |buf: &mut String, parts: &mut Vec<Node>| {
            if !buf.is_empty() {
                parts.push(text_run(std::mem::take(buf), bold, italic));
            }
        };
        loop {
            if self.i >= self.c.len() {
                let tok = self.peek_tok();
                return Err(self.fail(
                    &format!("Expected '}}', got '{}'", tok.text),
                    tok.start,
                    tok.end,
                ));
            }
            let ch = self.c[self.i];
            if ch == '}' {
                self.i += 1;
                break;
            }
            if ch == '^' || ch == '_' {
                let tok = self.peek_tok();
                return Err(self.fail(
                    &format!("Expected '}}', got '{}'", tok.text),
                    tok.start,
                    tok.end,
                ));
            }
            if ch == '\\' {
                flush(&mut buf, &mut parts);
                let (cmd, cmd_start, cmd_end) = self.read_cmd();
                if let Some((b, i)) = text_font(&cmd) {
                    parts.push(self.text_group(bold || b, italic || i)?);
                } else if cmd.chars().count() == 1
                    && cmd
                        .chars()
                        .next()
                        .is_some_and(|ch| !ch.is_ascii_alphabetic())
                {
                    buf.push(cmd.chars().next().unwrap());
                } else if katex_symbols::symbol(&cmd).is_some() || !katex_symbols::known(&cmd) {
                    self.i = cmd_start;
                    let tok = self.peek_tok();
                    return Err(self.fail(
                        &format!("Expected '}}', got '{}'", tok.text),
                        tok.start,
                        tok.end,
                    ));
                } else {
                    return Err(self.fail(
                        &format!("Can't use function '\\{cmd}' in text mode"),
                        cmd_start,
                        cmd_end,
                    ));
                }
                continue;
            }
            buf.push(ch);
            self.i += 1;
        }
        flush(&mut buf, &mut parts);
        Ok(Node::Row(parts))
    }

    fn faced(&mut self, face: Face, func: &str) -> Result<Node, Fail> {
        let saved = self.face;
        self.face = face;
        let node = self.require_group(func);
        self.face = saved;
        node
    }

    fn operator_name(&mut self) -> Result<Node, Fail> {
        let saved = self.face;
        self.face = Face::roman(false);
        let inner = self.require_group("operatorname")?;
        self.face = saved;
        Ok(Node::Spaced {
            class: Class::Op,
            body: Box::new(inner),
        })
    }

    fn left_right(&mut self) -> Result<Node, Fail> {
        let left = self.delimiter()?;
        let inner = self.atoms()?;
        let tok = self.peek_tok();
        if self.peek_cmd().as_deref() != Some("right") {
            return Err(self.fail(
                &format!("Expected '\\right', got '{}'", tok.text),
                tok.start,
                tok.end,
            ));
        }
        self.consume_cmd();
        let right = self.delimiter()?;
        Ok(Node::Delim {
            left,
            body: Box::new(self.resolve(inner)?),
            right,
        })
    }

    fn delimiter(&mut self) -> Result<String, Fail> {
        self.skip();
        let tok = self.peek_tok();
        if self.i >= self.c.len() {
            return Err(self.fail(
                &format!("Illegal delimiter: '{}'", tok.text),
                tok.start,
                tok.end,
            ));
        }
        if self.peek() != Some('\\') {
            let ch = self.c[self.i];
            self.i += 1;
            return match ch {
                '.' => Ok(String::new()),
                '(' | ')' | '[' | ']' | '|' | '/' => Ok(ch.to_string()),
                _ => Err(self.fail(&format!("Illegal delimiter: '{ch}'"), tok.start, tok.end)),
            };
        }
        let (name, start, end) = self.read_cmd();
        let glyph = match name.as_str() {
            "{" | "lbrace" => "{".to_string(),
            "}" | "rbrace" => "}".to_string(),
            "|" | "Vert" => "\u{2016}".to_string(),
            "vert" | "lvert" | "rvert" => "|".to_string(),
            "langle" => "\u{27E8}".to_string(),
            "rangle" => "\u{27E9}".to_string(),
            other => {
                if let Some(sym) = katex_symbols::symbol(other) {
                    sym.glyph.to_string()
                } else {
                    return Err(self.fail(&format!("Illegal delimiter: '\\{other}'"), start, end));
                }
            }
        };
        Ok(glyph)
    }

    fn not_overlay(&mut self) -> Result<Node, Fail> {
        self.skip();
        if self.i >= self.c.len() || self.at_stop() {
            return Ok(text_atom("/".into(), Class::Rel, false));
        }
        match self.nucleus()? {
            Some(node) => Ok(Node::Not(Box::new(node))),
            None => Ok(text_atom("/".into(), Class::Rel, false)),
        }
    }

    fn begin(&mut self) -> Result<Node, Fail> {
        self.skip();
        let open = self.peek_tok();
        if self.peek() != Some('{') {
            return Err(self.fail("Expected group after '\\begin'", open.start, open.end));
        }
        let name_start = self.i;
        self.i += 1;
        let mut name = String::new();
        while self.peek().is_some_and(|ch| ch != '}' && ch != '\\') {
            name.push(self.c[self.i]);
            self.i += 1;
        }
        let tok = self.peek_tok();
        if self.peek() != Some('}') {
            return Err(self.fail(
                &format!("Expected '}}', got '{}'", tok.text),
                tok.start,
                tok.end,
            ));
        }
        self.i += 1;
        let name_end = self.i;
        let _ = (name_start, open);
        match name.as_str() {
            "matrix" => self.grid(
                &name,
                Vec::new(),
                "",
                "",
                CellStyle::Text,
                0.15,
                0.55,
                false,
            ),
            "pmatrix" => self.grid(
                &name,
                Vec::new(),
                "(",
                ")",
                CellStyle::Text,
                0.15,
                0.55,
                false,
            ),
            "bmatrix" => self.grid(
                &name,
                Vec::new(),
                "[",
                "]",
                CellStyle::Text,
                0.15,
                0.55,
                false,
            ),
            "Bmatrix" => self.grid(
                &name,
                Vec::new(),
                "{",
                "}",
                CellStyle::Text,
                0.15,
                0.55,
                false,
            ),
            "vmatrix" => self.grid(
                &name,
                Vec::new(),
                "|",
                "|",
                CellStyle::Text,
                0.15,
                0.55,
                false,
            ),
            "Vmatrix" => self.grid(
                &name,
                Vec::new(),
                "\u{2016}",
                "\u{2016}",
                CellStyle::Text,
                0.15,
                0.55,
                false,
            ),
            "cases" | "dcases" => {
                let cell = if name == "dcases" {
                    CellStyle::Display
                } else {
                    CellStyle::Text
                };
                self.grid(
                    &name,
                    vec![Align::Left, Align::Left],
                    "{",
                    "",
                    cell,
                    0.28,
                    1.0,
                    false,
                )
            }
            "array" | "darray" => {
                let (align, _bars) = self.column_spec()?;
                let cell = if name == "darray" {
                    CellStyle::Display
                } else {
                    CellStyle::Text
                };
                self.grid(&name, align, "", "", cell, 0.2, 0.7, false)
            }
            "aligned" => self.grid(
                &name,
                Vec::new(),
                "",
                "",
                CellStyle::Display,
                0.35,
                0.35,
                true,
            ),
            "gathered" => self.grid(
                &name,
                vec![Align::Center],
                "",
                "",
                CellStyle::Display,
                0.35,
                0.4,
                false,
            ),
            "alignedat" => {
                let _ = self.group_or_symbol()?;
                self.grid(
                    &name,
                    Vec::new(),
                    "",
                    "",
                    CellStyle::Display,
                    0.35,
                    0.35,
                    true,
                )
            }
            other => Err(self.fail(
                &format!("No such environment: {other}"),
                name_start,
                name_end,
            )),
        }
    }

    fn column_spec(&mut self) -> Result<(Vec<Align>, Vec<bool>), Fail> {
        self.skip();
        let tok = self.peek_tok();
        let (text, base) = if self.peek() == Some('{') {
            let start = self.i;
            self.i += 1;
            let mut s = String::new();
            while self.peek().is_some_and(|ch| ch != '}') {
                s.push(self.c[self.i]);
                self.i += 1;
            }
            if self.peek() != Some('}') {
                let tok = self.peek_tok();
                return Err(self.fail(
                    &format!("Expected '}}', got '{}'", tok.text),
                    tok.start,
                    tok.end,
                ));
            }
            self.i += 1;
            (s, start + 1)
        } else if self.i < self.c.len() {
            let ch = self.c[self.i];
            self.i += 1;
            (ch.to_string(), tok.start)
        } else {
            return Err(self.fail("Expected group after '\\begin{array}'", tok.start, tok.end));
        };
        let mut align = Vec::new();
        let chars: Vec<char> = text.chars().collect();
        for (index, ch) in chars.iter().copied().enumerate() {
            match ch {
                'l' => align.push(Align::Left),
                'c' => align.push(Align::Center),
                'r' => align.push(Align::Right),
                '|' => {}
                other => {
                    return Err(self.fail(
                        &format!("Unknown column alignment: {other}"),
                        base + index,
                        base + index + 1,
                    ));
                }
            }
        }
        if align.is_empty() {
            align.push(Align::Center);
        }
        Ok((align, Vec::new()))
    }

    #[allow(clippy::too_many_arguments)]
    fn grid(
        &mut self,
        expect: &str,
        mut align: Vec<Align>,
        left: &str,
        right: &str,
        cell: CellStyle,
        row_gap: f32,
        col_gap: f32,
        rl: bool,
    ) -> Result<Node, Fail> {
        let mut rows = Vec::new();
        let mut row = Vec::new();
        loop {
            let cell_nodes = self.atoms()?;
            row.push(self.resolve(cell_nodes)?);
            self.skip();
            if self.peek() == Some('&') {
                self.i += 1;
                continue;
            }
            if self.at_cr() {
                self.consume_cr();
                rows.push(std::mem::take(&mut row));
                continue;
            }
            if self.peek_cmd().as_deref() == Some("end") {
                let empty = row.len() == 1 && is_blank(&row[0]);
                if rows.is_empty() || !empty {
                    rows.push(row);
                }
                break;
            }
            let tok = self.peek_tok();
            return Err(self.fail("Expected & or \\\\ or \\end", tok.start, tok.end));
        }
        let cols = rows.iter().map(Vec::len).max().unwrap_or(0).max(1);
        if align.is_empty() {
            align = if rl {
                (0..cols)
                    .map(|index| {
                        if index % 2 == 0 {
                            Align::Right
                        } else {
                            Align::Left
                        }
                    })
                    .collect()
            } else {
                vec![Align::Center; cols]
            };
        }
        while align.len() < cols {
            align.push(Align::Center);
        }
        let mut gap_before = vec![col_gap; cols];
        if !gap_before.is_empty() {
            gap_before[0] = 0.15;
        }
        if rl {
            for (index, gap) in gap_before.iter_mut().enumerate() {
                if index >= 2 && index % 2 == 0 {
                    *gap = 1.0;
                }
            }
        }
        let end_tok = self.peek_tok();
        if self.peek_cmd().as_deref() != Some("end") {
            return Err(self.fail(
                &format!("Expected '\\end', got '{}'", end_tok.text),
                end_tok.start,
                end_tok.end,
            ));
        }
        self.consume_cmd();
        if self.peek() == Some('{') {
            self.i += 1;
        }
        let mut end_name = String::new();
        while self.peek().is_some_and(|ch| ch != '}') {
            end_name.push(self.c[self.i]);
            self.i += 1;
        }
        if self.peek() == Some('}') {
            self.i += 1;
        }
        if end_name != expect {
            return Err(self.fail(
                &format!("Mismatch: \\begin{{{expect}}} matched by \\end{{{end_name}}}"),
                end_tok.start,
                end_tok.end,
            ));
        }
        Ok(Node::Grid {
            rows,
            align,
            gap_before,
            left: left.to_string(),
            right: right.to_string(),
            cell,
            row_gap,
        })
    }

    fn resolve(&mut self, nodes: Vec<Node>) -> Result<Node, Fail> {
        let mut at = None;
        for (index, node) in nodes.iter().enumerate() {
            if let Node::Infix(_, start, end) = node {
                if at.is_some() {
                    return Err(self.fail("only one infix operator per group", *start, *end));
                }
                at = Some(index);
            }
        }
        if let Some(index) = at {
            let kind = match &nodes[index] {
                Node::Infix(kind, _, _) => *kind,
                _ => FracKind::Frac,
            };
            let mut nodes = nodes;
            let right_nodes = nodes.split_off(index + 1);
            nodes.pop();
            return Ok(Node::Frac {
                num: Box::new(Node::Row(nodes)),
                den: Box::new(Node::Row(right_nodes)),
                kind,
            });
        }
        if nodes.len() == 1 {
            let mut nodes = nodes;
            return Ok(nodes.pop().unwrap());
        }
        Ok(Node::Row(nodes))
    }

    fn char_node(&self, ch: char) -> Node {
        let (text, class, plain) = match ch {
            '+' => ("+".to_string(), Class::Bin, "+".to_string()),
            '-' => ("\u{2212}".to_string(), Class::Bin, "\u{2212}".to_string()),
            '*' => ("\u{2217}".to_string(), Class::Bin, "\u{2217}".to_string()),
            '=' => ("=".to_string(), Class::Rel, "=".to_string()),
            '<' => ("<".to_string(), Class::Rel, "<".to_string()),
            '>' => (">".to_string(), Class::Rel, ">".to_string()),
            ':' => (":".to_string(), Class::Rel, ":".to_string()),
            '(' => ("(".to_string(), Class::Open, "(".to_string()),
            ')' => (")".to_string(), Class::Close, ")".to_string()),
            '[' => ("[".to_string(), Class::Open, "[".to_string()),
            ']' => ("]".to_string(), Class::Close, "]".to_string()),
            ',' | ';' => (ch.to_string(), Class::Punct, ch.to_string()),
            _ => (ch.to_string(), Class::Ord, ch.to_string()),
        };
        let letter = ch.is_ascii_alphabetic();
        Node::Atom {
            text,
            plain,
            class,
            source: ch,
            math_italic: letter && self.face.math_italic && !self.face.bold,
            italic: self.face.italic || is_greek(ch),
            bold: self.face.bold,
            limits: false,
            symbol_op: false,
        }
    }

    fn skip(&mut self) {
        while self.peek().is_some_and(|ch| ch.is_whitespace()) {
            self.i += 1;
        }
    }

    fn peek(&self) -> Option<char> {
        self.c.get(self.i).copied()
    }

    fn peek_cmd(&self) -> Option<String> {
        if self.peek() != Some('\\') {
            return None;
        }
        let mut j = self.i + 1;
        let ch = self.c.get(j).copied()?;
        if ch.is_ascii_alphabetic() {
            let start = j;
            j += 1;
            while self.c.get(j).is_some_and(|ch| ch.is_ascii_alphabetic()) {
                j += 1;
            }
            Some(self.c[start..j].iter().collect())
        } else {
            Some(ch.to_string())
        }
    }

    fn peek_tok(&self) -> Tok {
        if self.i >= self.c.len() {
            return Tok {
                text: "EOF".to_string(),
                start: self.c.len(),
                end: self.c.len(),
            };
        }
        if self.peek() == Some('\\') {
            let name = self.peek_cmd().unwrap_or_default();
            let end = self.i + 1 + name.chars().count();
            return Tok {
                text: format!("\\{name}"),
                start: self.i,
                end,
            };
        }
        Tok {
            text: self.c[self.i].to_string(),
            start: self.i,
            end: self.i + 1,
        }
    }

    fn read_cmd(&mut self) -> (String, usize, usize) {
        let start = self.i;
        self.i += 1;
        let Some(ch) = self.peek() else {
            return (String::new(), start, self.i);
        };
        if ch.is_ascii_alphabetic() {
            let from = self.i;
            while self.peek().is_some_and(|ch| ch.is_ascii_alphabetic()) {
                self.i += 1;
            }
            let name = self.c[from..self.i].iter().collect();
            (name, start, self.i)
        } else {
            self.i += 1;
            (ch.to_string(), start, self.i)
        }
    }

    fn consume_cmd(&mut self) {
        if self.peek() == Some('\\') {
            self.read_cmd();
        }
    }

    fn at_stop(&self) -> bool {
        match self.peek() {
            Some('}' | '&') => true,
            Some(']') if self.stop_bracket => true,
            Some('\\') => {
                matches!(
                    self.peek_cmd().as_deref(),
                    Some("end" | "right" | "cr" | "\\")
                )
            }
            _ => false,
        }
    }

    fn at_cr(&self) -> bool {
        matches!(self.peek_cmd().as_deref(), Some("\\" | "cr"))
    }

    fn consume_cr(&mut self) {
        if self.peek_cmd().as_deref() == Some("\\") {
            self.i += 2;
            self.skip();
            if self.peek() == Some('[') {
                self.i += 1;
                while self.peek().is_some_and(|ch| ch != ']') {
                    self.i += 1;
                }
                if self.peek() == Some(']') {
                    self.i += 1;
                }
            }
        } else if self.peek_cmd().as_deref() == Some("cr") {
            self.i += 3;
        }
    }

    fn fail(&self, message: &str, start: usize, end: usize) -> Fail {
        Fail::Msg(katex_error(self.c, message, start, end))
    }
}

fn is_op(node: Option<&Node>) -> bool {
    matches!(
        node,
        Some(
            Node::Atom {
                class: Class::Op,
                ..
            } | Node::Spaced {
                class: Class::Op,
                ..
            }
        )
    )
}

fn is_blank(node: &Node) -> bool {
    match node {
        Node::Row(nodes) => nodes.is_empty() || nodes.iter().all(is_blank),
        Node::Glue(_) => true,
        _ => false,
    }
}

fn text_atom(text: String, class: Class, bold: bool) -> Node {
    Node::Atom {
        plain: text.clone(),
        text,
        class,
        source: '\0',
        math_italic: false,
        italic: false,
        bold,
        limits: false,
        symbol_op: false,
    }
}

fn text_run(text: String, bold: bool, italic: bool) -> Node {
    Node::Atom {
        plain: text.clone(),
        text,
        class: Class::Ord,
        source: '\0',
        math_italic: false,
        italic,
        bold,
        limits: false,
        symbol_op: false,
    }
}

fn symbol_node(sym: &katex_symbols::Sym) -> Node {
    let italic =
        sym.glyph.chars().count() == 1 && is_greek(sym.glyph.chars().next().unwrap_or('\0'));
    Node::Atom {
        text: sym.glyph.to_string(),
        plain: sym.glyph.to_string(),
        class: sym.class,
        source: '\0',
        math_italic: false,
        italic,
        bold: false,
        limits: false,
        symbol_op: sym.class == Class::Op,
    }
}

struct OpKind {
    limits: bool,
    symbol: bool,
}

fn named_op(name: &str) -> Option<OpKind> {
    let symbol_limits = matches!(
        name,
        "coprod"
            | "bigvee"
            | "bigwedge"
            | "biguplus"
            | "bigcap"
            | "bigcup"
            | "intop"
            | "prod"
            | "sum"
            | "bigotimes"
            | "bigoplus"
            | "bigodot"
            | "bigsqcup"
            | "smallint"
    );
    let symbol_side = matches!(name, "int" | "iint" | "iiint" | "oint");
    let text_limits = matches!(
        name,
        "det" | "gcd" | "inf" | "lim" | "max" | "min" | "Pr" | "sup"
    );
    let text_side = matches!(
        name,
        "arcsin"
            | "arccos"
            | "arctan"
            | "arctg"
            | "arcctg"
            | "arg"
            | "ch"
            | "cos"
            | "cosec"
            | "cosh"
            | "cot"
            | "cotg"
            | "coth"
            | "csc"
            | "ctg"
            | "cth"
            | "deg"
            | "dim"
            | "exp"
            | "hom"
            | "ker"
            | "lg"
            | "ln"
            | "log"
            | "sec"
            | "sin"
            | "sinh"
            | "sh"
            | "tan"
            | "tanh"
            | "tg"
            | "th"
    );
    if symbol_limits {
        Some(OpKind {
            limits: true,
            symbol: true,
        })
    } else if symbol_side {
        Some(OpKind {
            limits: false,
            symbol: true,
        })
    } else if text_limits {
        Some(OpKind {
            limits: true,
            symbol: false,
        })
    } else if text_side {
        Some(OpKind {
            limits: false,
            symbol: false,
        })
    } else {
        None
    }
}

fn op_node(name: &str, op: OpKind) -> Node {
    let glyph = if op.symbol {
        katex_symbols::symbol(name)
            .map(|sym| sym.glyph.to_string())
            .unwrap_or_else(|| name.to_string())
    } else {
        name.to_string()
    };
    Node::Atom {
        plain: if op.symbol {
            glyph.clone()
        } else {
            name.to_string()
        },
        text: glyph,
        class: Class::Op,
        source: '\0',
        math_italic: false,
        italic: false,
        bold: false,
        limits: op.limits,
        symbol_op: op.symbol,
    }
}

fn text_font(name: &str) -> Option<(bool, bool)> {
    match name {
        "text" | "textrm" | "textnormal" | "textsf" | "texttt" => Some((false, false)),
        "textbf" => Some((true, false)),
        "textit" => Some((false, true)),
        _ => None,
    }
}

fn frac_name(kind: FracKind) -> &'static str {
    match kind {
        FracKind::Frac => "frac",
        FracKind::Dfrac => "dfrac",
        FracKind::Tfrac => "tfrac",
        FracKind::Atop => "atop",
        FracKind::Choose => "binom",
        FracKind::Dchoose => "dbinom",
    }
}

fn accent_name(kind: AccentKind) -> &'static str {
    match kind {
        AccentKind::Hat => "hat",
        AccentKind::Bar => "bar",
        AccentKind::Vec => "vec",
        AccentKind::Dot => "dot",
        AccentKind::Ddot => "ddot",
        AccentKind::Tilde => "tilde",
        AccentKind::WideHat => "widehat",
        AccentKind::WideTilde => "widetilde",
        AccentKind::Over => "overline",
        AccentKind::Under => "underline",
        AccentKind::Acute => "acute",
        AccentKind::Grave => "grave",
        AccentKind::Breve => "breve",
        AccentKind::Check => "check",
    }
}

fn katex_error(chars: &[char], message: &str, start: usize, end: usize) -> String {
    let len = chars.len();
    let start = start.min(len);
    let end = end.min(len).max(start);
    let mut error = format!("KaTeX parse error: {message}");
    if start == len {
        error.push_str(" at end of input: ");
    } else {
        error.push_str(&format!(" at position {}: ", start + 1));
    }
    let left: String = if start > 15 {
        let mut text = String::from("\u{2026}");
        text.extend(chars[start - 15..start].iter());
        text
    } else {
        chars[..start].iter().collect()
    };
    let mut mid = String::new();
    for ch in &chars[start..end] {
        mid.push(*ch);
        mid.push('\u{0332}');
    }
    let right: String = if end + 15 < len {
        let mut text: String = chars[end..end + 15].iter().collect();
        text.push('\u{2026}');
        text
    } else {
        chars[end..].iter().collect()
    };
    error.push_str(&left);
    error.push_str(&mid);
    error.push_str(&right);
    error
}

fn plain_of(node: &Node) -> String {
    match node {
        Node::Row(nodes) => plain_row(nodes),
        Node::Atom { plain, .. } => plain.clone(),
        Node::Spaced { body, .. } => plain_of(body),
        Node::Frac { num, den, kind } => {
            let n = plain_of(num);
            let d = plain_of(den);
            match kind {
                FracKind::Choose | FracKind::Dchoose => format!("C({n}, {d})"),
                _ => frac_plain(&n, &d),
            }
        }
        Node::Sqrt { index, body } => {
            let body = plain_of(body);
            let wrapped = if body.chars().count() <= 1 {
                body
            } else {
                format!("({body})")
            };
            match index {
                Some(index) => format!("\u{221A}[{}]{wrapped}", plain_of(index)),
                None => format!("\u{221A}{wrapped}"),
            }
        }
        Node::Script { base, sup, sub, .. } => {
            let mut text = plain_of(base);
            if let Some(sub) = sub {
                text.push_str(&script_text(&plain_of(sub), false));
            }
            if let Some(sup) = sup {
                text.push_str(&script_text(&plain_of(sup), true));
            }
            text
        }
        Node::Accent { body, .. } => plain_of(body),
        Node::Grid { rows, .. } => rows
            .iter()
            .map(|row| {
                row.iter()
                    .map(plain_of)
                    .filter(|cell| !cell.is_empty())
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .filter(|row| !row.is_empty())
            .collect::<Vec<_>>()
            .join("; "),
        Node::Delim { left, body, right } => {
            format!("{left}{}{right}", plain_of(body))
        }
        Node::Glue(em) => {
            if *em >= 0.5 {
                " ".to_string()
            } else {
                String::new()
            }
        }
        Node::Not(body) => format!("\u{0338}{}", plain_of(body)),
        Node::Infix(_, _, _) => String::new(),
    }
}

fn plain_row(nodes: &[Node]) -> String {
    let mut out = String::new();
    let mut prev: Option<Class> = None;
    for node in nodes {
        if matches!(node, Node::Glue(_)) {
            if !out.ends_with(' ') && !out.is_empty() {
                out.push(' ');
            }
            continue;
        }
        let class = node.class();
        if let Some(prev) = prev {
            if gap_between(prev, class) && !out.ends_with(' ') && !out.is_empty() {
                out.push(' ');
            }
        }
        out.push_str(&plain_of(node));
        prev = Some(class);
    }
    out
}

fn gap_between(left: Class, right: Class) -> bool {
    use Class::{Bin, Close, Op, Open, Ord, Rel};
    matches!(
        (left, right),
        (Ord, Bin)
            | (Bin, Ord)
            | (Ord, Rel)
            | (Rel, Ord)
            | (Op, Ord)
            | (Close, Bin)
            | (Bin, Open)
            | (Rel, Open)
            | (Open, Rel)
    )
}

fn frac_plain(num: &str, den: &str) -> String {
    let simple = |part: &str| {
        !part.is_empty() && part.chars().count() == 1 && !part.contains('/') && !part.contains('(')
    };
    if simple(num) && simple(den) {
        format!("{num}/{den}")
    } else {
        format!("({num})/({den})")
    }
}

fn script_text(body: &str, sup: bool) -> String {
    if body.chars().all(|ch| ch == '\u{2032}') {
        return body.to_string();
    }
    if let Some(mapped) = map_script(body, sup) {
        return mapped;
    }
    if sup {
        format!("^({body})")
    } else {
        format!("_({body})")
    }
}

fn map_script(body: &str, sup: bool) -> Option<String> {
    let mut out = String::new();
    for ch in body.chars() {
        let mapped = if sup { sup_char(ch) } else { sub_char(ch) };
        out.push(mapped?);
    }
    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

fn sup_char(ch: char) -> Option<char> {
    Some(match ch {
        '0' => '⁰',
        '1' => '¹',
        '2' => '²',
        '3' => '³',
        '4' => '⁴',
        '5' => '⁵',
        '6' => '⁶',
        '7' => '⁷',
        '8' => '⁸',
        '9' => '⁹',
        '+' => '⁺',
        '-' | '\u{2212}' => '⁻',
        '=' => '⁼',
        '(' => '⁽',
        ')' => '⁾',
        'n' => 'ⁿ',
        'i' => 'ⁱ',
        _ => return None,
    })
}

fn sub_char(ch: char) -> Option<char> {
    Some(match ch {
        '0' => '₀',
        '1' => '₁',
        '2' => '₂',
        '3' => '₃',
        '4' => '₄',
        '5' => '₅',
        '6' => '₆',
        '7' => '₇',
        '8' => '₈',
        '9' => '₉',
        '+' => '₊',
        '-' | '\u{2212}' => '₋',
        '=' => '₌',
        '(' => '₍',
        ')' => '₎',
        'a' => 'ₐ',
        'e' => 'ₑ',
        'h' => 'ₕ',
        'i' => 'ᵢ',
        'j' => 'ⱼ',
        'k' => 'ₖ',
        'l' => 'ₗ',
        'm' => 'ₘ',
        'n' => 'ₙ',
        'o' => 'ₒ',
        'p' => 'ₚ',
        'r' => 'ᵣ',
        's' => 'ₛ',
        't' => 'ₜ',
        'u' => 'ᵤ',
        'v' => 'ᵥ',
        'x' => 'ₓ',
        _ => return None,
    })
}

fn build(node: &Node, style: Style, tag: u8, meta: &mut Meta) -> Built {
    match node {
        Node::Row(nodes) => build_row(nodes, style, tag, meta),
        Node::Atom {
            text,
            source,
            math_italic,
            italic,
            bold,
            symbol_op,
            ..
        } => build_atom(
            text,
            *source,
            *math_italic,
            *italic,
            *bold,
            *symbol_op,
            style,
            tag,
            meta,
        ),
        Node::Spaced { body, .. } => build(body, style, tag, meta),
        Node::Frac { num, den, kind } => build_frac(num, den, *kind, style, meta),
        Node::Sqrt { index, body } => build_sqrt(index.as_deref(), body, style, tag, meta),
        Node::Script {
            base,
            sup,
            sub,
            force,
            default_limits,
        } => build_script(
            base,
            sup.as_deref(),
            sub.as_deref(),
            *force,
            *default_limits,
            style,
            tag,
            meta,
        ),
        Node::Accent { kind, body } => build_accent(*kind, body, style, tag, meta),
        Node::Grid {
            rows,
            align,
            gap_before,
            left,
            right,
            cell,
            row_gap,
        } => build_grid(
            rows, align, gap_before, left, right, *cell, *row_gap, style, meta,
        ),
        Node::Delim { left, body, right } => build_delim(left, body, right, style, tag, meta),
        Node::Glue(em) => Built {
            w: em * style.em(),
            ascent: 0.0,
            depth: 0.0,
            glyphs: Vec::new(),
            rules: Vec::new(),
        },
        Node::Not(body) => build_not(body, style, tag, meta),
        Node::Infix(_, _, _) => empty_box(),
    }
}

fn empty_box() -> Built {
    Built {
        w: 0.0,
        ascent: 0.0,
        depth: 0.0,
        glyphs: Vec::new(),
        rules: Vec::new(),
    }
}

fn build_row(nodes: &[Node], style: Style, tag: u8, meta: &mut Meta) -> Built {
    let mut x = 0.0_f32;
    let mut prev: Option<Class> = None;
    let mut glyphs = Vec::new();
    let mut rules = Vec::new();
    let mut ascent = 0.0_f32;
    let mut depth = 0.0_f32;
    for node in nodes {
        if let Node::Glue(em) = node {
            x += em * style.em();
            continue;
        }
        let class = node.class();
        if let Some(prev) = prev {
            x += math_space(prev, class, style);
        }
        let child = build(node, style, tag, meta);
        absorb(
            &child,
            x,
            0.0,
            &mut glyphs,
            &mut rules,
            &mut ascent,
            &mut depth,
        );
        x += child.w;
        prev = Some(class);
    }
    if glyphs.is_empty() && rules.is_empty() {
        ascent = ascent.max(0.75 * style.em());
        depth = depth.max(0.2 * style.em());
    }
    Built {
        w: x,
        ascent,
        depth,
        glyphs,
        rules,
    }
}

fn math_space(left: Class, right: Class, style: Style) -> f32 {
    if style.tight() {
        return 0.0;
    }
    let mu = style.em() / 18.0;
    let thin = 3.0 * mu;
    let med = 4.0 * mu;
    let thick = 5.0 * mu;
    use Class::{Bin, Close, Op, Open, Ord, Punct, Rel};
    match (left, right) {
        (Ord, Bin)
        | (Bin, Ord)
        | (Bin, Open)
        | (Close, Bin)
        | (Op, Bin)
        | (Bin, Op)
        | (Rel, Bin)
        | (Bin, Rel) => med,
        (Ord, Rel) | (Rel, Ord) | (Rel, Open) | (Rel, Close) | (Open, Rel) | (Close, Rel) => thick,
        (Op, Ord) | (Op, Open) | (Close, Op) | (Ord, Op) | (Punct, Ord) => thin,
        _ => 0.0,
    }
}

fn absorb(
    child: &Built,
    x: f32,
    baseline: f32,
    glyphs: &mut Vec<Glyph>,
    rules: &mut Vec<Rule>,
    ascent: &mut f32,
    depth: &mut f32,
) {
    for glyph in &child.glyphs {
        let mut glyph = glyph.clone();
        glyph.x += x;
        glyph.y += baseline;
        glyphs.push(glyph);
    }
    for rule in &child.rules {
        rules.push(Rule {
            x: rule.x + x,
            y: rule.y + baseline,
            ..*rule
        });
    }
    let top = baseline - child.ascent;
    let bot = baseline + child.depth;
    *ascent = ascent.max(-top.min(0.0));
    *depth = depth.max(bot.max(0.0));
}

#[allow(clippy::too_many_arguments)]
fn build_atom(
    text: &str,
    source: char,
    math_italic: bool,
    italic: bool,
    bold: bool,
    symbol_op: bool,
    style: Style,
    tag: u8,
    meta: &mut Meta,
) -> Built {
    let mut size = style.em();
    if symbol_op && matches!(style, Style::Display) {
        size *= 1.35;
    }
    let mut shown = text.to_string();
    let mut family = String::new();
    let mut draw_italic = italic;
    let letter = source.is_ascii_alphabetic();
    if math_italic && letter {
        meta.italic_var = true;
        if let Some(face) = math_family() {
            shown = math_letter(source).to_string();
            family = face.to_string();
            draw_italic = false;
        } else {
            shown = source.to_string();
            draw_italic = true;
        }
    }
    let width = if letter {
        advance(source, size, bold)
    } else {
        text.chars().map(|ch| advance(ch, size, bold)).sum()
    };
    let ascent = 0.78 * size;
    let depth = 0.22 * size;
    let glyph = Glyph {
        text: shown,
        x: 0.0,
        y: -ascent,
        size,
        italic: draw_italic,
        bold,
        family,
        source,
        tag,
    };
    Built {
        w: width.max(size * 0.2),
        ascent,
        depth,
        glyphs: vec![glyph],
        rules: Vec::new(),
    }
}

fn build_frac(num: &Node, den: &Node, kind: FracKind, style: Style, meta: &mut Meta) -> Built {
    let inner = match kind {
        FracKind::Dfrac | FracKind::Dchoose => Style::Text,
        FracKind::Tfrac => Style::Script,
        _ => style.smaller(),
    };
    let display_gap = match kind {
        FracKind::Dfrac => true,
        FracKind::Tfrac | FracKind::Choose | FracKind::Dchoose => false,
        _ => matches!(style, Style::Display),
    };
    let bar = !matches!(kind, FracKind::Atop | FracKind::Choose | FracKind::Dchoose);
    let num = build(num, inner, TAG_NUM, meta);
    let den = build(den, inner, TAG_DEN, meta);
    let gap = if display_gap {
        0.22 * style.em()
    } else {
        0.08 * style.em()
    };
    let thick = if bar {
        (0.05 * style.em()).max(1.0)
    } else {
        0.0
    };
    let w = num.w.max(den.w);
    let num_b = -(thick / 2.0 + gap + num.depth);
    let den_b = thick / 2.0 + gap + den.ascent;
    let mut glyphs = Vec::new();
    let mut rules = Vec::new();
    let mut ascent = 0.0_f32;
    let mut depth = 0.0_f32;
    absorb(
        &num,
        (w - num.w) / 2.0,
        num_b,
        &mut glyphs,
        &mut rules,
        &mut ascent,
        &mut depth,
    );
    absorb(
        &den,
        (w - den.w) / 2.0,
        den_b,
        &mut glyphs,
        &mut rules,
        &mut ascent,
        &mut depth,
    );
    if bar {
        rules.push(Rule {
            x: 0.0,
            y: -thick / 2.0,
            w,
            h: thick,
            kind: 0,
        });
        ascent = ascent.max(thick / 2.0);
        depth = depth.max(thick / 2.0);
        meta.frac_bars += 1;
    }
    let built = Built {
        w,
        ascent,
        depth,
        glyphs,
        rules,
    };
    if matches!(kind, FracKind::Choose | FracKind::Dchoose) {
        wrap_delim("(", &built, ")", style)
    } else {
        built
    }
}

fn build_sqrt(index: Option<&Node>, body: &Node, style: Style, tag: u8, meta: &mut Meta) -> Built {
    let inner = build(body, style, tag, meta);
    let size = (inner.ascent + inner.depth).max(style.em() * 0.9);
    let radical = "\u{221A}";
    let rw = advance('\u{221A}', size, false).max(size * 0.55);
    let mut glyphs = vec![Glyph {
        text: radical.to_string(),
        x: 0.0,
        y: -inner.ascent,
        size,
        italic: false,
        bold: false,
        family: String::new(),
        source: '\0',
        tag: TAG_BASE,
    }];
    let mut rules = vec![Rule {
        x: rw * 0.7,
        y: -inner.ascent - 1.0,
        w: inner.w + size * 0.15,
        h: 1.0,
        kind: 0,
    }];
    let mut ascent = inner.ascent + 1.0;
    let mut depth = inner.depth;
    absorb(
        &inner,
        rw * 0.85,
        0.0,
        &mut glyphs,
        &mut rules,
        &mut ascent,
        &mut depth,
    );
    let mut width = rw * 0.85 + inner.w;
    if let Some(index) = index {
        let idx = build(index, Style::ScriptScript, TAG_SUP, meta);
        let baseline = -inner.ascent - idx.depth;
        absorb(
            &idx,
            0.0,
            baseline,
            &mut glyphs,
            &mut rules,
            &mut ascent,
            &mut depth,
        );
        width = width.max(idx.w);
    }
    Built {
        w: width,
        ascent,
        depth,
        glyphs,
        rules,
    }
}

#[allow(clippy::too_many_arguments)]
fn build_script(
    base: &Node,
    sup: Option<&Node>,
    sub: Option<&Node>,
    force: Option<bool>,
    default_limits: bool,
    style: Style,
    tag: u8,
    meta: &mut Meta,
) -> Built {
    let base = build(base, style, tag, meta);
    let sup = sup.map(|node| build(node, style.smaller(), TAG_SUP, meta));
    let sub = sub.map(|node| build(node, style.smaller(), TAG_SUB, meta));
    if sup.is_some() || sub.is_some() {
        meta.scripts += 1;
    }
    let limits = match force {
        Some(value) => value,
        None => default_limits && matches!(style, Style::Display),
    };
    let em = style.em();
    if limits {
        let gap = 0.1 * em;
        let sup_w = sup.as_ref().map(|box_| box_.w).unwrap_or(0.0);
        let sub_w = sub.as_ref().map(|box_| box_.w).unwrap_or(0.0);
        let w = base.w.max(sup_w).max(sub_w);
        let mut glyphs = Vec::new();
        let mut rules = Vec::new();
        let mut ascent = base.ascent;
        let mut depth = base.depth;
        absorb(
            &base,
            (w - base.w) / 2.0,
            0.0,
            &mut glyphs,
            &mut rules,
            &mut ascent,
            &mut depth,
        );
        if let Some(sup) = &sup {
            let baseline = -(base.ascent + gap + sup.depth);
            absorb(
                sup,
                (w - sup.w) / 2.0,
                baseline,
                &mut glyphs,
                &mut rules,
                &mut ascent,
                &mut depth,
            );
            meta.sup_above = true;
        }
        if let Some(sub) = &sub {
            let baseline = base.depth + gap + sub.ascent;
            absorb(
                sub,
                (w - sub.w) / 2.0,
                baseline,
                &mut glyphs,
                &mut rules,
                &mut ascent,
                &mut depth,
            );
            meta.sub_below = true;
        }
        return Built {
            w,
            ascent,
            depth,
            glyphs,
            rules,
        };
    }
    let mut glyphs = Vec::new();
    let mut rules = Vec::new();
    let mut ascent = base.ascent;
    let mut depth = base.depth;
    absorb(
        &base,
        0.0,
        0.0,
        &mut glyphs,
        &mut rules,
        &mut ascent,
        &mut depth,
    );
    let x = base.w + 0.04 * em;
    let mut script_w = 0.0_f32;
    let mut sup_b = -(0.42 * em).max(base.ascent * 0.45);
    let mut sub_b = (0.22 * em).max(base.depth);
    if sup.is_some() && sub.is_some() {
        sup_b -= 0.12 * em;
        sub_b += 0.1 * em;
    }
    if let Some(sup) = &sup {
        absorb(
            sup,
            x,
            sup_b,
            &mut glyphs,
            &mut rules,
            &mut ascent,
            &mut depth,
        );
        script_w = script_w.max(sup.w);
        meta.sup_above = true;
    }
    if let Some(sub) = &sub {
        absorb(
            sub,
            x,
            sub_b,
            &mut glyphs,
            &mut rules,
            &mut ascent,
            &mut depth,
        );
        script_w = script_w.max(sub.w);
        meta.sub_below = true;
    }
    Built {
        w: x + script_w,
        ascent,
        depth,
        glyphs,
        rules,
    }
}

fn build_accent(kind: AccentKind, body: &Node, style: Style, tag: u8, meta: &mut Meta) -> Built {
    let body = build(body, style, tag, meta);
    meta.accents += 1;
    let mut glyphs = Vec::new();
    let mut rules = Vec::new();
    let mut ascent = body.ascent;
    let mut depth = body.depth;
    absorb(
        &body,
        0.0,
        0.0,
        &mut glyphs,
        &mut rules,
        &mut ascent,
        &mut depth,
    );
    let em = style.em();
    match accent_mark(kind) {
        Some(mark) => {
            let size = em * 0.62;
            let width = text_width(mark, size, false);
            let x = (body.w - width) / 2.0;
            let baseline = -(body.ascent + 0.06 * em);
            let glyph = Glyph {
                text: mark.to_string(),
                x,
                y: baseline - 0.78 * size,
                size,
                italic: false,
                bold: false,
                family: String::new(),
                source: '\0',
                tag: TAG_ACCENT,
            };
            ascent = ascent.max(-glyph.y);
            glyphs.push(glyph);
        }
        None if matches!(kind, AccentKind::Over) => {
            let y = -body.ascent - 0.12 * em;
            rules.push(Rule {
                x: 0.0,
                y,
                w: body.w,
                h: 1.0,
                kind: 0,
            });
            ascent = ascent.max(-y);
        }
        None => {
            let y = body.depth + 0.08 * em;
            rules.push(Rule {
                x: 0.0,
                y,
                w: body.w,
                h: 1.0,
                kind: 0,
            });
            depth = depth.max(y + 1.0);
        }
    }
    Built {
        w: body.w,
        ascent,
        depth,
        glyphs,
        rules,
    }
}

fn accent_mark(kind: AccentKind) -> Option<&'static str> {
    Some(match kind {
        AccentKind::Hat | AccentKind::WideHat => "^",
        AccentKind::Bar => "\u{02C9}",
        AccentKind::Vec => "\u{2192}",
        AccentKind::Dot => "\u{02D9}",
        AccentKind::Ddot => "\u{00A8}",
        AccentKind::Tilde | AccentKind::WideTilde => "~",
        AccentKind::Acute => "\u{02CA}",
        AccentKind::Grave => "\u{02CB}",
        AccentKind::Breve => "\u{02D8}",
        AccentKind::Check => "\u{02C7}",
        AccentKind::Over | AccentKind::Under => return None,
    })
}

#[allow(clippy::too_many_arguments)]
fn build_grid(
    rows: &[Vec<Node>],
    align: &[Align],
    gap_before: &[f32],
    left: &str,
    right: &str,
    cell: CellStyle,
    row_gap: f32,
    style: Style,
    meta: &mut Meta,
) -> Built {
    let cell_style = match cell {
        CellStyle::Display => Style::Display,
        CellStyle::Text => Style::Text,
    };
    let cols = rows
        .iter()
        .map(Vec::len)
        .max()
        .unwrap_or(0)
        .max(align.len())
        .max(1);
    let mut built_rows: Vec<Vec<Built>> = Vec::new();
    let mut col_w = vec![0.0_f32; cols];
    let mut row_ascent = Vec::new();
    let mut row_depth = Vec::new();
    for row in rows {
        let mut built = Vec::new();
        let mut ascent = 0.6 * cell_style.em();
        let mut depth = 0.15 * cell_style.em();
        for (index, cell) in row.iter().enumerate() {
            let child = build(cell, cell_style, TAG_BASE, meta);
            if index < col_w.len() {
                col_w[index] = col_w[index].max(child.w);
            }
            ascent = ascent.max(child.ascent);
            depth = depth.max(child.depth);
            built.push(child);
        }
        row_ascent.push(ascent);
        row_depth.push(depth);
        built_rows.push(built);
    }
    if meta.grids == 0 {
        meta.grid_rows = rows.len() as u32;
        meta.grid_cols = cols as u32;
    }
    meta.grids += 1;
    let em = style.em();
    let gap_px = row_gap * em;
    let mut total_h = 0.0_f32;
    for index in 0..built_rows.len() {
        if index > 0 {
            total_h += gap_px;
        }
        total_h += row_ascent[index] + row_depth[index];
    }
    let mut cursor = -total_h / 2.0;
    let mut glyphs = Vec::new();
    let mut rules = Vec::new();
    let mut width = 0.0_f32;
    for (r, row) in built_rows.iter().enumerate() {
        if r > 0 {
            cursor += gap_px;
        }
        let baseline = cursor + row_ascent[r];
        let mut x = 0.0_f32;
        for c in 0..cols {
            let gap = gap_before.get(c).copied().unwrap_or(0.5) * em;
            x += gap;
            if let Some(cell) = row.get(c) {
                let align = align.get(c).copied().unwrap_or(Align::Center);
                let cell_x = match align {
                    Align::Left => x,
                    Align::Center => x + (col_w[c] - cell.w) / 2.0,
                    Align::Right => x + col_w[c] - cell.w,
                };
                for glyph in &cell.glyphs {
                    let mut glyph = glyph.clone();
                    glyph.x += cell_x;
                    glyph.y += baseline;
                    glyphs.push(glyph);
                }
                for rule in &cell.rules {
                    rules.push(Rule {
                        x: rule.x + cell_x,
                        y: rule.y + baseline,
                        ..*rule
                    });
                }
            }
            x += col_w.get(c).copied().unwrap_or(0.0);
        }
        width = width.max(x);
        cursor += row_ascent[r] + row_depth[r];
    }
    let grid = Built {
        w: width,
        ascent: total_h / 2.0,
        depth: total_h / 2.0,
        glyphs,
        rules,
    };
    if left.is_empty() && right.is_empty() {
        grid
    } else {
        wrap_delim(left, &grid, right, style)
    }
}

fn build_delim(
    left: &str,
    body: &Node,
    right: &str,
    style: Style,
    tag: u8,
    meta: &mut Meta,
) -> Built {
    let inner = build(body, style, tag, meta);
    wrap_delim(left, &inner, right, style)
}

fn wrap_delim(left: &str, inner: &Built, right: &str, style: Style) -> Built {
    let h = (inner.ascent + inner.depth).max(style.em());
    let size = h;
    let mut glyphs = Vec::new();
    let mut x = 0.0_f32;
    let mid = (inner.depth - inner.ascent) / 2.0;
    if !left.is_empty() {
        let w = text_width(left, size, false).max(size * 0.35);
        glyphs.push(delim_glyph(left, 0.0, mid - size * 0.5, size));
        x += w;
    }
    let mut rules = Vec::new();
    let mut ascent = inner.ascent;
    let mut depth = inner.depth;
    absorb(
        inner,
        x,
        0.0,
        &mut glyphs,
        &mut rules,
        &mut ascent,
        &mut depth,
    );
    x += inner.w;
    if !right.is_empty() {
        let w = text_width(right, size, false).max(size * 0.35);
        glyphs.push(delim_glyph(right, x, mid - size * 0.5, size));
        x += w;
    }
    // The tall delimiter may extend past the inner box.
    ascent = ascent.max(size * 0.5 - mid);
    depth = depth.max(size * 0.5 + mid);
    Built {
        w: x,
        ascent,
        depth,
        glyphs,
        rules,
    }
}

fn delim_glyph(text: &str, x: f32, y: f32, size: f32) -> Glyph {
    Glyph {
        text: text.to_string(),
        x,
        y,
        size,
        italic: false,
        bold: false,
        family: String::new(),
        source: '\0',
        tag: TAG_BASE,
    }
}

fn build_not(body: &Node, style: Style, tag: u8, meta: &mut Meta) -> Built {
    let mut inner = build(body, style, tag, meta);
    let size = (inner.ascent + inner.depth).max(style.em());
    let mid = (inner.depth - inner.ascent) / 2.0;
    inner.glyphs.push(Glyph {
        text: "/".to_string(),
        x: (inner.w - advance('/', size, false)) / 2.0,
        y: mid - size * 0.5,
        size,
        italic: false,
        bold: false,
        family: String::new(),
        source: '\0',
        tag: TAG_BASE,
    });
    inner.ascent = inner.ascent.max(size * 0.5 - mid);
    inner.depth = inner.depth.max(size * 0.5 + mid);
    inner
}
