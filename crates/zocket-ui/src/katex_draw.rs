//! Native layout for the KaTeX subset the message view draws.
//!
//! Positions are in pixels, y downward. While a box is being built, y is
//! relative to that box's baseline. [`Scene`] shifts the ink so y is the top.
//!
//! Widths, heights, and delimiter sizes come from the KaTeX 0.9.0 font
//! metrics (`katex_metrics`). A tall radical keeps a fixed hook and grows a
//! stem and vinculum. A delimiter uses the Size1–Size4 tables, then stacks
//! pieces with no overlap when those sizes are not tall enough.

use std::sync::OnceLock;

use slint::fontique_012::fontique::{self, FontInfo};

use crate::katex_metrics::{self, MathFont, Metric};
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
    /// Set by `\color` / `\textcolor`. Empty keeps the message color.
    pub color: Option<(u8, u8, u8)>,
    /// `\href` target. Empty is not a link.
    pub href: String,
}

#[derive(Clone, Debug)]
pub struct Rule {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    /// 0 is a fraction, accent, cancel, or brace bar. 1 is the red error border.
    pub kind: u8,
    /// Set when the bar is not the message color.
    pub color: Option<(u8, u8, u8)>,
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

    /// KaTeX `Style.size`: display 0, text 1, script 2, scriptscript 3.
    fn size_id(self) -> i32 {
        match self {
            Style::Display => 0,
            Style::Text => 1,
            Style::Script => 2,
            Style::ScriptScript => 3,
        }
    }

    /// Index into `sigmasAndXis` for the current TeX size.
    fn index(self) -> usize {
        match self {
            Style::Display | Style::Text => 0,
            Style::Script => 1,
            Style::ScriptScript => 2,
        }
    }

    /// CSS size multiplier against `\normalsize`.
    fn multiplier(self) -> f32 {
        match self {
            Style::Display | Style::Text => 1.0,
            Style::Script => 0.7,
            Style::ScriptScript => 0.5,
        }
    }
}

/// A length as KaTeX's `size` node stores it, converted at build time.
#[derive(Clone, Copy, Debug)]
struct Measure {
    number: f32,
    unit: Unit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Unit {
    Em,
    Ex,
    Mu,
    Pt,
    Mm,
    Cm,
    In,
    Bp,
    Pc,
    Dd,
    Cc,
    Nd,
    Nc,
    Sp,
    Px,
}

impl Measure {
    fn em(number: f32) -> Self {
        Self {
            number,
            unit: Unit::Em,
        }
    }

    fn mu(number: f32) -> Self {
        Self {
            number,
            unit: Unit::Mu,
        }
    }

    fn zero() -> Self {
        Self::em(0.0)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Alphabet {
    Math,
    Roman,
    Script,
    ScriptScr,
    Fraktur,
    Double,
    BoldItalic,
}

#[derive(Clone, Copy)]
struct Face {
    math_italic: bool,
    italic: bool,
    bold: bool,
    alphabet: Alphabet,
    /// `\mathit` uses Math-Italic for symbols that have it, including `\Gamma`.
    mathit: bool,
}

impl Face {
    fn math() -> Self {
        Self {
            math_italic: true,
            italic: false,
            bold: false,
            alphabet: Alphabet::Math,
            mathit: false,
        }
    }

    fn mathit() -> Self {
        Self {
            mathit: true,
            ..Self::math()
        }
    }

    fn roman(bold: bool) -> Self {
        Self {
            math_italic: false,
            italic: false,
            bold,
            alphabet: Alphabet::Roman,
            mathit: false,
        }
    }

    fn alphabet(alphabet: Alphabet) -> Self {
        Self {
            math_italic: false,
            italic: false,
            bold: false,
            alphabet,
            mathit: false,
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
    Ring,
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
        color: Option<(u8, u8, u8)>,
        href: String,
        alphabet: Alphabet,
    },
    Spaced {
        class: Class,
        body: Box<Node>,
        /// `\mathop` / `\operatorname` take limits when `\limits` follows.
        limits: bool,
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
        /// Stretchy arrowhead. `None` uses [`accent_mark`].
        tip: Option<String>,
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
    /// `\middle`, valid only inside `\left` ... `\right`.
    Middle(String),
    Glue(Measure),
    Raise {
        dy: Measure,
        body: Box<Node>,
    },
    RuleBox {
        width: Measure,
        height: Measure,
        shift: Measure,
    },
    Choice {
        display: Box<Node>,
        text: Box<Node>,
        script: Box<Node>,
        scriptscript: Box<Node>,
    },
    Verb {
        text: String,
        star: bool,
    },
    Not(Box<Node>),
    Infix(FracKind, usize, usize),
    Enclose {
        kind: EncloseKind,
        body: Box<Node>,
    },
    Phantom {
        kind: PhantomKind,
        body: Box<Node>,
    },
    Brace {
        over: bool,
        body: Box<Node>,
    },
    Styled {
        style: Style,
        body: Box<Node>,
    },
    Scale {
        factor: f32,
        body: Box<Node>,
    },
    BigDelim {
        /// 1 `\big` through 4 `\Bigg`. The glyph is already the delimiter symbol.
        size: u8,
        class: Class,
        glyph: String,
    },
    /// `\llap` / `\rlap` / `\clap`: the body keeps its ink and takes no width.
    Overlap {
        align: Lap,
        body: Box<Node>,
    },
}

#[derive(Clone, Copy)]
enum EncloseKind {
    Cancel,
    BCancel,
    XCancel,
    Sout,
    Fbox,
    ColorBox(Option<(u8, u8, u8)>),
    FColorBox(Option<(u8, u8, u8)>, Option<(u8, u8, u8)>),
}

#[derive(Clone, Copy)]
enum PhantomKind {
    Full,
    H,
    V,
}

#[derive(Clone, Copy)]
enum Lap {
    Left,
    Right,
    Center,
}

impl Node {
    fn class(&self) -> Class {
        match self {
            Node::Atom { class, .. } | Node::Spaced { class, .. } => *class,
            Node::BigDelim { class, .. } => *class,
            Node::Styled { body, .. }
            | Node::Scale { body, .. }
            | Node::Raise { body, .. } => body.class(),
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
    /// Italic correction, in pixels. Scripts sit this far past the width.
    italic: f32,
    /// A parsed command that draws nothing (`\relax`) is still a scene.
    explicit: bool,
}

pub fn typeset(latex: &str, display: bool) -> Outcome {
    let chars: Vec<char> = latex.chars().collect();
    let mut parser = Parser {
        c: &chars,
        i: 0,
        face: Face::math(),
        stop_bracket: false,
        color: None,
        href: String::new(),
        in_delim: false,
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
            if !built.explicit
                && built.glyphs.is_empty()
                && built.rules.is_empty()
                && plain.trim().is_empty()
            {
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
            color: None,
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
    /// `\color` for the rest of the group. `None` is the message color.
    color: Option<(u8, u8, u8)>,
    /// `\href` target for the body being parsed.
    href: String,
    /// True between `\left` and `\right`, so `\middle` is legal.
    in_delim: bool,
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
            if let Some(style) = self.peek_style_switch() {
                self.consume_cmd();
                let rest = self.atoms()?;
                out.push(Node::Styled {
                    style,
                    body: Box::new(self.resolve(rest)?),
                });
                break;
            }
            if let Some(factor) = self.peek_size_switch() {
                self.consume_cmd();
                let rest = self.atoms()?;
                out.push(Node::Scale {
                    factor,
                    body: Box::new(self.resolve(rest)?),
                });
                break;
            }
            if self.peek_cmd().as_deref() == Some("color") {
                self.consume_cmd();
                self.color = Some(self.color_arg("color")?);
                continue;
            }
            if let Some(face) = self.peek_font_switch() {
                self.consume_cmd();
                self.face = face;
                continue;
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
        let saved_face = self.face;
        let saved_color = self.color;
        let nodes = self.atoms()?;
        self.face = saved_face;
        self.color = saved_color;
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
        let brace = matches!(base, Node::Brace { .. });
        if force.is_some() && !is_op(Some(&base)) && !brace {
            return Err(self.fail("Limit controls must follow a math operator", 0, 0));
        }
        let default_limits = match &base {
            Node::Atom { limits, .. } => *limits,
            Node::Spaced { limits, .. } => *limits,
            Node::Brace { .. } => true,
            _ => false,
        };
        // KaTeX always places the label of a horizontal brace as a limit.
        let force = if brace { Some(true) } else { force };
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
            return Ok(Some(self.with_ink(node)));
        }
        if let Some(op) = named_op(&name) {
            return Ok(Some(self.with_ink(op_node(&name, op))));
        }
        if let Some(sym) = katex_symbols::symbol(&name) {
            return Ok(Some(self.with_ink(symbol_node(sym, self.face))));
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
            "mathit" => self.faced(Face::mathit(), name)?,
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
            "mathring" => self.accent(AccentKind::Ring)?,
            "overlinesegment" | "overgroup" => self.accent(AccentKind::Over)?,
            "cdots" | "dotsb" | "dotsm" | "dotsi" => {
                text_atom("\u{22EF}".into(), Class::Ord, false)
            }
            "dots" | "dotsc" | "dotso" | "dotsx" => {
                text_atom("\u{2026}".into(), Class::Ord, false)
            }
            "implies" => text_atom("\u{27F9}".into(), Class::Rel, false),
            "impliedby" => text_atom("\u{27F8}".into(), Class::Rel, false),
            "iff" => text_atom("\u{27FA}".into(), Class::Rel, false),
            "left" => self.left_right()?,
            "begin" => self.begin()?,
            "not" => self.not_overlay()?,
            "textcolor" => self.text_color()?,
            "blue" | "orange" | "pink" | "red" | "green" | "gray" | "purple" | "blueA"
            | "blueB" | "blueC" | "blueD" | "blueE" | "tealA" | "tealB" | "tealC" | "tealD"
            | "tealE" | "greenA" | "greenB" | "greenC" | "greenD" | "greenE" | "goldA"
            | "goldB" | "goldC" | "goldD" | "goldE" | "redA" | "redB" | "redC" | "redD"
            | "redE" | "maroonA" | "maroonB" | "maroonC" | "maroonD" | "maroonE" | "purpleA"
            | "purpleB" | "purpleC" | "purpleD" | "purpleE" | "mintA" | "mintB" | "mintC"
            | "grayA" | "grayB" | "grayC" | "grayD" | "grayE" | "grayF" | "grayG" | "grayH"
            | "grayI" | "kaBlue" | "kaGreen" => self.named_color(name)?,
            "cancel" => self.enclose(EncloseKind::Cancel, "cancel")?,
            "bcancel" => self.enclose(EncloseKind::BCancel, "bcancel")?,
            "xcancel" => self.enclose(EncloseKind::XCancel, "xcancel")?,
            "sout" => self.enclose(EncloseKind::Sout, "sout")?,
            "fbox" => self.enclose(EncloseKind::Fbox, "fbox")?,
            "colorbox" => self.color_box(false)?,
            "fcolorbox" => self.color_box(true)?,
            "mathcal" => self.faced(Face::alphabet(Alphabet::Script), "mathcal")?,
            "mathscr" => self.faced(Face::alphabet(Alphabet::ScriptScr), "mathscr")?,
            "mathfrak" | "frak" => self.faced(Face::alphabet(Alphabet::Fraktur), name)?,
            "mathbb" | "Bbb" => self.faced(Face::alphabet(Alphabet::Double), name)?,
            "boldsymbol" | "bm" => self.faced(Face::alphabet(Alphabet::BoldItalic), name)?,
            "href" => self.href_cmd()?,
            "phantom" => self.phantom(PhantomKind::Full)?,
            "hphantom" => self.phantom(PhantomKind::H)?,
            "vphantom" => self.phantom(PhantomKind::V)?,
            "overbrace" => self.horiz_brace(true)?,
            "underbrace" => self.horiz_brace(false)?,
            "mathord" => self.classed(Class::Ord, "mathord")?,
            "mathbin" => self.classed(Class::Bin, "mathbin")?,
            "mathrel" => self.classed(Class::Rel, "mathrel")?,
            "mathopen" => self.classed(Class::Open, "mathopen")?,
            "mathclose" => self.classed(Class::Close, "mathclose")?,
            "mathpunct" => self.classed(Class::Punct, "mathpunct")?,
            "mathinner" | "mathop" => self.classed(Class::Op, name)?,
            "stackrel" => self.stackrel()?,
            "overrightarrow" | "overleftarrow" | "overleftrightarrow" | "Overrightarrow"
            | "overleftharpoon" | "overrightharpoon" => self.stretch_accent(name, true)?,
            "underleftarrow" | "underrightarrow" | "underleftrightarrow" | "undergroup"
            | "underlinesegment" | "utilde" => self.stretch_accent(name, false)?,
            "xrightarrow" | "xleftarrow" | "xRightarrow" | "xLeftarrow" | "xleftrightarrow"
            | "xLeftrightarrow" | "xhookleftarrow" | "xhookrightarrow" | "xmapsto"
            | "xrightharpoondown" | "xrightharpoonup" | "xleftharpoondown" | "xleftharpoonup"
            | "xrightleftharpoons" | "xleftrightharpoons" | "xlongequal" | "xtwoheadrightarrow"
            | "xtwoheadleftarrow" | "xtofrom" | "xrightleftarrows" | "xrightequilibrium"
            | "xleftequilibrium" => self.x_arrow(name)?,
            "bmod" => self.mod_word(false, false)?,
            "pmod" => self.mod_word(true, true)?,
            "mod" => self.mod_word(true, false)?,
            "pod" => self.mod_word(false, true)?,
            "smash" => self.smash()?,
            "mathllap" | "llap" => self.lap(Lap::Left)?,
            "mathrlap" | "rlap" => self.lap(Lap::Right)?,
            "mathclap" | "clap" => self.lap(Lap::Center)?,
            "boxed" => self.enclose(EncloseKind::Fbox, "boxed")?,
            "bigl" => self.big_delim(1, Class::Open)?,
            "Bigl" => self.big_delim(2, Class::Open)?,
            "biggl" => self.big_delim(3, Class::Open)?,
            "Biggl" => self.big_delim(4, Class::Open)?,
            "bigr" => self.big_delim(1, Class::Close)?,
            "Bigr" => self.big_delim(2, Class::Close)?,
            "biggr" => self.big_delim(3, Class::Close)?,
            "Biggr" => self.big_delim(4, Class::Close)?,
            "bigm" => self.big_delim(1, Class::Rel)?,
            "Bigm" => self.big_delim(2, Class::Rel)?,
            "biggm" => self.big_delim(3, Class::Rel)?,
            "Biggm" => self.big_delim(4, Class::Rel)?,
            "big" => self.big_delim(1, Class::Ord)?,
            "Big" => self.big_delim(2, Class::Ord)?,
            "bigg" => self.big_delim(3, Class::Ord)?,
            "Bigg" => self.big_delim(4, Class::Ord)?,
            "kern" | "mkern" | "hskip" | "mskip" => self.kern_cmd(false)?,
            "hspace" => self.kern_cmd(true)?,
            "raisebox" => self.raisebox()?,
            "rule" => self.rule_cmd()?,
            "mathchoice" => self.math_choice()?,
            "middle" => self.middle(start, end)?,
            "verb" => self.verb()?,
            "relax" | "DOTSB" | "DOTSI" | "DOTSX" => Node::Glue(Measure::zero()),
            "AA" | "aa" => {
                return Err(self.fail(
                    "Can't use function '\\r' in math mode",
                    start,
                    end,
                ));
            }
            "r" => {
                return Err(self.fail(
                    "Can't use function '\\r' in math mode",
                    start,
                    end,
                ));
            }
            "bgroup" | "begingroup" => self.command_group()?,
            "overset" => self.over_under(true)?,
            "underset" => self.over_under(false)?,
            "TextOrMath" => {
                let _text = self.require_group("TextOrMath")?;
                self.require_group("TextOrMath")?
            }
            "quad" => Node::Glue(Measure::em(1.0)),
            "qquad" => Node::Glue(Measure::em(2.0)),
            "enspace" => Node::Glue(Measure::em(0.5)),
            "," | "thinspace" => Node::Glue(Measure::mu(3.0)),
            ":" | "medspace" => Node::Glue(Measure::mu(4.0)),
            ";" | "thickspace" => Node::Glue(Measure::mu(5.0)),
            "!" => Node::Glue(Measure::mu(-3.0)),
            " " => Node::Glue(Measure::em(1.0 / 3.0)),
            "{" | "}" | "%" | "$" | "&" | "#" | "_" => {
                text_atom(name.to_string(), Class::Ord, false)
            }
            "|" => text_atom("\u{2016}".into(), Class::Ord, false),
            _ => {
                if let Some(body) = macro_body(name) {
                    return self.expand(&body).map(Some);
                }
                return Ok(None);
            }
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
            let saved_face = self.face;
            let saved_color = self.color;
            self.stop_bracket = true;
            let inner = self.atoms()?;
            self.stop_bracket = saved;
            self.face = saved_face;
            self.color = saved_color;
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
            tip: None,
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
        let mut scale = 1.0_f32;
        let flush = |buf: &mut String, parts: &mut Vec<Node>, scale: f32| {
            if buf.is_empty() {
                return;
            }
            let run = text_run(std::mem::take(buf), bold, italic);
            if (scale - 1.0).abs() < 0.001 {
                parts.push(run);
            } else {
                parts.push(Node::Scale {
                    factor: scale,
                    body: Box::new(run),
                });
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
                flush(&mut buf, &mut parts, scale);
                let (cmd, cmd_start, cmd_end) = self.read_cmd();
                if let Some(factor) = size_factor(&cmd) {
                    scale = factor;
                } else if let Some((b, i)) = text_font(&cmd) {
                    parts.push(self.text_group(bold || b, italic || i)?);
                } else if let Some(node) =
                    self.text_builtin(&cmd, cmd_start, cmd_end, bold, italic)?
                {
                    parts.push(node);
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
        flush(&mut buf, &mut parts, scale);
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
            limits: false,
            body: Box::new(inner),
        })
    }

    fn left_right(&mut self) -> Result<Node, Fail> {
        let left = self.delimiter()?;
        let saved = self.in_delim;
        self.in_delim = true;
        let inner = self.atoms()?;
        self.in_delim = saved;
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
                '(' | ')' | '[' | ']' | '|' | '/' | '<' | '>' => Ok(ch.to_string()),
                _ => Err(self.fail(&format!("Illegal delimiter: '{ch}'"), tok.start, tok.end)),
            };
        }
        let (name, start, end) = self.read_cmd();
        if name == "{"
            || name == "}"
            || name == "|"
            || katex_symbols::symbol(&name).is_some()
        {
            return Ok(name);
        }
        Err(self.fail(
            &format!("Illegal delimiter: '\\{name}'"),
            start,
            end,
        ))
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
            color: self.color,
            href: self.href.clone(),
            alphabet: self.face.alphabet,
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
                    Some("end" | "right" | "cr" | "\\" | "egroup" | "endgroup")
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

    fn with_ink(&self, mut node: Node) -> Node {
        self.fill_ink(&mut node);
        node
    }

    fn fill_ink(&self, node: &mut Node) {
        match node {
            Node::Atom { color, href, .. } => {
                if color.is_none() {
                    *color = self.color;
                }
                if href.is_empty() {
                    *href = self.href.clone();
                }
            }
            Node::Row(nodes) => {
                for child in nodes {
                    self.fill_ink(child);
                }
            }
            Node::Spaced { body, .. }
            | Node::Accent { body, .. }
            | Node::Not(body)
            | Node::Enclose { body, .. }
            | Node::Phantom { body, .. }
            | Node::Brace { body, .. }
            | Node::Styled { body, .. }
            | Node::Scale { body, .. }
            | Node::Overlap { body, .. } => self.fill_ink(body),
            Node::Sqrt { index, body } => {
                if let Some(index) = index {
                    self.fill_ink(index);
                }
                self.fill_ink(body);
            }
            Node::Frac { num, den, .. } => {
                self.fill_ink(num);
                self.fill_ink(den);
            }
            Node::Script { base, sup, sub, .. } => {
                self.fill_ink(base);
                if let Some(sup) = sup {
                    self.fill_ink(sup);
                }
                if let Some(sub) = sub {
                    self.fill_ink(sub);
                }
            }
            Node::Grid { rows, .. } => {
                for row in rows {
                    for cell in row {
                        self.fill_ink(cell);
                    }
                }
            }
            Node::Delim { body, .. }
            | Node::Raise { body, .. } => self.fill_ink(body),
            Node::Choice {
                display,
                text,
                script,
                scriptscript,
            } => {
                self.fill_ink(display);
                self.fill_ink(text);
                self.fill_ink(script);
                self.fill_ink(scriptscript);
            }
            Node::Glue(_)
            | Node::Infix(_, _, _)
            | Node::BigDelim { .. }
            | Node::Middle(_)
            | Node::RuleBox { .. }
            | Node::Verb { .. } => {}
        }
    }

    fn peek_style_switch(&self) -> Option<Style> {
        Some(match self.peek_cmd().as_deref()? {
            "displaystyle" => Style::Display,
            "textstyle" => Style::Text,
            "scriptstyle" => Style::Script,
            "scriptscriptstyle" => Style::ScriptScript,
            _ => return None,
        })
    }

    fn peek_size_switch(&self) -> Option<f32> {
        // KaTeX size multipliers against `\normalsize` (10pt design, CSS em steps).
        Some(match self.peek_cmd().as_deref()? {
            "tiny" | "sixptsize" => 0.5,
            "scriptsize" => 0.7,
            "footnotesize" => 0.8,
            "small" => 0.9,
            "normalsize" => 1.0,
            "large" => 1.2,
            "Large" => 1.44,
            "LARGE" => 1.728,
            "huge" => 2.074,
            "Huge" => 2.488,
            _ => return None,
        })
    }

    fn peek_font_switch(&self) -> Option<Face> {
        Some(match self.peek_cmd().as_deref()? {
            "rm" => Face::roman(false),
            "bf" => Face::roman(true),
            "it" => Face {
                math_italic: true,
                italic: true,
                bold: false,
                alphabet: Alphabet::Math,
                mathit: false,
            },
            "sf" | "tt" => Face::roman(false),
            _ => return None,
        })
    }

    fn color_arg(&mut self, func: &str) -> Result<(u8, u8, u8), Fail> {
        let raw = self.braced_text(func)?;
        let tok_end = self.i;
        let start = tok_end.saturating_sub(raw.chars().count() + 2);
        match css_color(&raw) {
            Some(rgb) => Ok(rgb),
            None => Err(self.fail(&format!("Invalid color: '{raw}'"), start, tok_end)),
        }
    }

    fn braced_text(&mut self, func: &str) -> Result<String, Fail> {
        self.skip();
        let tok = self.peek_tok();
        if self.peek() != Some('{') {
            return Err(self.fail(
                &format!("Expected group after '\\{func}'"),
                tok.start,
                tok.end,
            ));
        }
        self.i += 1;
        let mut text = String::new();
        let mut depth = 1i32;
        while self.i < self.c.len() && depth > 0 {
            let ch = self.c[self.i];
            self.i += 1;
            if ch == '{' {
                depth += 1;
                if depth > 1 {
                    text.push(ch);
                }
                continue;
            }
            if ch == '}' {
                depth -= 1;
                if depth > 0 {
                    text.push(ch);
                }
                continue;
            }
            text.push(ch);
        }
        if depth != 0 {
            let tok = self.peek_tok();
            return Err(self.fail(
                &format!("Expected '}}', got '{}'", tok.text),
                tok.start,
                tok.end,
            ));
        }
        Ok(text)
    }

    fn text_color(&mut self) -> Result<Node, Fail> {
        let rgb = self.color_arg("textcolor")?;
        self.paint_group(Some(rgb), "textcolor")
    }

    fn named_color(&mut self, name: &str) -> Result<Node, Fail> {
        let rgb = katex_named_color(name).unwrap_or((0, 0, 0));
        self.paint_group(Some(rgb), name)
    }

    fn paint_group(&mut self, rgb: Option<(u8, u8, u8)>, func: &str) -> Result<Node, Fail> {
        let saved = self.color;
        self.color = rgb;
        let node = self.require_group(func);
        self.color = saved;
        node
    }

    fn enclose(&mut self, kind: EncloseKind, func: &str) -> Result<Node, Fail> {
        let body = self.require_group(func)?;
        Ok(Node::Enclose {
            kind,
            body: Box::new(body),
        })
    }

    fn color_box(&mut self, frame: bool) -> Result<Node, Fail> {
        let func = if frame { "fcolorbox" } else { "colorbox" };
        let border = if frame {
            Some(self.color_arg(func)?)
        } else {
            None
        };
        let fill = self.color_arg(func)?;
        let body = self.require_group(func)?;
        let kind = if frame {
            EncloseKind::FColorBox(Some(border.unwrap_or(fill)), Some(fill))
        } else {
            EncloseKind::ColorBox(Some(fill))
        };
        Ok(Node::Enclose {
            kind,
            body: Box::new(body),
        })
    }

    fn href_cmd(&mut self) -> Result<Node, Fail> {
        let raw = self.braced_text("href")?;
        let url = unescape_href(&raw);
        let saved = std::mem::take(&mut self.href);
        self.href = url;
        let node = self.require_group("href");
        self.href = saved;
        node
    }

    fn phantom(&mut self, kind: PhantomKind) -> Result<Node, Fail> {
        let func = match kind {
            PhantomKind::Full => "phantom",
            PhantomKind::H => "hphantom",
            PhantomKind::V => "vphantom",
        };
        let body = self.require_group(func)?;
        Ok(Node::Phantom {
            kind,
            body: Box::new(body),
        })
    }

    fn horiz_brace(&mut self, over: bool) -> Result<Node, Fail> {
        let func = if over { "overbrace" } else { "underbrace" };
        let body = self.require_group(func)?;
        Ok(Node::Brace {
            over,
            body: Box::new(body),
        })
    }

    fn classed(&mut self, class: Class, func: &str) -> Result<Node, Fail> {
        let body = self.require_group(func)?;
        Ok(Node::Spaced {
            class,
            limits: func == "mathop",
            body: Box::new(body),
        })
    }

    fn stackrel(&mut self) -> Result<Node, Fail> {
        let top = self.require_group("stackrel")?;
        let bottom = self.require_group("stackrel")?;
        Ok(Node::Spaced {
            class: Class::Rel,
            limits: false,
            body: Box::new(Node::Script {
                base: Box::new(bottom),
                sup: Some(Box::new(top)),
                sub: None,
                force: Some(true),
                default_limits: true,
            }),
        })
    }

    fn stretch_accent(&mut self, name: &str, over: bool) -> Result<Node, Fail> {
        let body = self.require_group(name)?;
        let kind = if over {
            AccentKind::Over
        } else {
            AccentKind::Under
        };
        Ok(Node::Accent {
            kind,
            body: Box::new(body),
            tip: Some(arrow_glyph(name)),
        })
    }

    fn x_arrow(&mut self, name: &str) -> Result<Node, Fail> {
        self.skip();
        let below = if self.peek() == Some('[') {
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
            Some(self.resolve(inner)?)
        } else {
            None
        };
        let above = self.require_group(name)?;
        let arrow = text_atom(arrow_glyph(name), Class::Rel, false);
        let labeled = Node::Script {
            base: Box::new(arrow),
            sup: Some(Box::new(above)),
            sub: below.map(Box::new),
            force: Some(true),
            default_limits: true,
        };
        Ok(Node::Spaced {
            class: Class::Rel,
            limits: false,
            body: Box::new(labeled),
        })
    }

    fn mod_word(&mut self, takes_arg: bool, paren: bool) -> Result<Node, Fail> {
        let mut nodes = Vec::new();
        if paren {
            nodes.push(text_atom("(".into(), Class::Open, false));
        }
        if takes_arg && paren {
            nodes.push(text_atom("mod".into(), Class::Ord, false));
            nodes.push(Node::Glue(Measure::em(1.0 / 3.0)));
            nodes.push(self.require_group("pmod")?);
            nodes.push(text_atom(")".into(), Class::Close, false));
        } else if takes_arg {
            nodes.push(Node::Glue(Measure::em(1.0)));
            nodes.push(text_atom("mod".into(), Class::Ord, false));
            nodes.push(Node::Glue(Measure::em(1.0 / 3.0)));
            nodes.push(self.require_group("mod")?);
        } else if paren {
            nodes.push(self.require_group("pod")?);
            nodes.push(text_atom(")".into(), Class::Close, false));
        } else {
            nodes.push(Node::Glue(Measure::em(0.2)));
            nodes.push(text_atom("mod".into(), Class::Bin, false));
            nodes.push(Node::Glue(Measure::em(0.2)));
        }
        Ok(Node::Row(nodes))
    }

    fn smash(&mut self) -> Result<Node, Fail> {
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
        self.phantom(PhantomKind::Full)
    }

    fn lap(&mut self, kind: Lap) -> Result<Node, Fail> {
        let func = match kind {
            Lap::Left => "llap",
            Lap::Right => "rlap",
            Lap::Center => "clap",
        };
        let body = self.require_group(func)?;
        Ok(Node::Overlap {
            align: kind,
            body: Box::new(body),
        })
    }

    fn big_delim(&mut self, size: u8, class: Class) -> Result<Node, Fail> {
        let glyph = self.delimiter()?;
        Ok(Node::BigDelim { size, class, glyph })
    }

    fn expand(&self, latex: &str) -> Result<Node, Fail> {
        let chars: Vec<char> = latex.chars().collect();
        let mut nested = Parser {
            c: &chars,
            i: 0,
            face: self.face,
            stop_bracket: false,
            color: self.color,
            href: self.href.clone(),
            in_delim: self.in_delim,
        };
        nested.parse_math()
    }

    fn command_group(&mut self) -> Result<Node, Fail> {
        let saved_face = self.face;
        let saved_color = self.color;
        let nodes = self.atoms()?;
        self.face = saved_face;
        self.color = saved_color;
        let tok = self.peek_tok();
        if !matches!(self.peek_cmd().as_deref(), Some("egroup" | "endgroup")) {
            return Err(self.fail(
                &format!("Expected '\\egroup', got '{}'", tok.text),
                tok.start,
                tok.end,
            ));
        }
        self.consume_cmd();
        self.resolve(nodes)
    }

    fn middle(&mut self, start: usize, end: usize) -> Result<Node, Fail> {
        if !self.in_delim {
            return Err(self.fail("\\middle without preceding \\left", start, end));
        }
        Ok(Node::Middle(self.delimiter()?))
    }

    fn over_under(&mut self, over: bool) -> Result<Node, Fail> {
        let func = if over { "overset" } else { "underset" };
        let note = self.require_group(func)?;
        let base = self.require_group(func)?;
        let (sup, sub) = if over {
            (Some(Box::new(note)), None)
        } else {
            (None, Some(Box::new(note)))
        };
        Ok(Node::Spaced {
            class: Class::Op,
            limits: true,
            body: Box::new(Node::Script {
                base: Box::new(base),
                sup,
                sub,
                force: Some(true),
                default_limits: true,
            }),
        })
    }

    fn math_choice(&mut self) -> Result<Node, Fail> {
        Ok(Node::Choice {
            display: Box::new(self.require_group("mathchoice")?),
            text: Box::new(self.require_group("mathchoice")?),
            script: Box::new(self.require_group("mathchoice")?),
            scriptscript: Box::new(self.require_group("mathchoice")?),
        })
    }

    fn kern_cmd(&mut self, allow_star: bool) -> Result<Node, Fail> {
        if allow_star {
            self.skip();
            if self.peek() == Some('*') {
                self.i += 1;
            }
        }
        Ok(Node::Glue(self.parse_measure()?))
    }

    fn raisebox(&mut self) -> Result<Node, Fail> {
        let dy = self.parse_measure()?;
        let body = self.text_piece(false, false)?;
        Ok(Node::Raise {
            dy,
            body: Box::new(body),
        })
    }

    fn rule_cmd(&mut self) -> Result<Node, Fail> {
        self.skip();
        let shift = if self.peek() == Some('[') {
            self.i += 1;
            let measure = self.parse_measure()?;
            self.skip();
            let tok = self.peek_tok();
            if self.peek() != Some(']') {
                return Err(self.fail(
                    &format!("Expected ']', got '{}'", tok.text),
                    tok.start,
                    tok.end,
                ));
            }
            self.i += 1;
            measure
        } else {
            Measure::zero()
        };
        let width = self.parse_measure()?;
        let height = self.parse_measure()?;
        Ok(Node::RuleBox {
            width,
            height,
            shift,
        })
    }

    fn verb(&mut self) -> Result<Node, Fail> {
        let start = self.i.saturating_sub(4);
        let star = self.peek() == Some('*');
        if star {
            self.i += 1;
        }
        let ended = "\\verb ended by end of line instead of matching delimiter";
        let Some(delim) = self.peek() else {
            return Err(self.fail(ended, start, self.i));
        };
        if delim == '\n' || (!star && (delim == '*' || delim.is_ascii_alphabetic())) {
            return Err(self.fail(ended, start, self.i));
        }
        self.i += 1;
        let mut text = String::new();
        loop {
            let Some(ch) = self.peek() else {
                return Err(self.fail(ended, start, self.i));
            };
            if ch == '\n' {
                return Err(self.fail(ended, start, self.i));
            }
            self.i += 1;
            if ch == delim {
                break;
            }
            text.push(ch);
        }
        Ok(Node::Verb { text, star })
    }

    fn text_piece(&mut self, bold: bool, italic: bool) -> Result<Node, Fail> {
        self.skip();
        let tok = self.peek_tok();
        if self.peek() == Some('{') {
            return self.text_group(bold, italic);
        }
        if self.peek() == Some('\\') {
            let (cmd, start, end) = self.read_cmd();
            if let Some((b, i)) = text_font(&cmd) {
                return self.text_group(bold || b, italic || i);
            }
            if let Some(node) = self.text_builtin(&cmd, start, end, bold, italic)? {
                return Ok(node);
            }
            return Err(self.fail(
                &format!("Can't use function '\\{cmd}' in text mode"),
                start,
                end,
            ));
        }
        let Some(ch) = self.peek() else {
            return Err(self.fail("Expected group after '\\text'", tok.start, tok.end));
        };
        self.i += 1;
        Ok(text_run(ch.to_string(), bold, italic))
    }

    fn text_builtin(
        &mut self,
        cmd: &str,
        start: usize,
        end: usize,
        bold: bool,
        italic: bool,
    ) -> Result<Option<Node>, Fail> {
        let node = match cmd {
            "kern" | "hskip" | "hspace" => self.kern_cmd(cmd == "hspace")?,
            "mkern" | "mskip" => {
                return Err(self.fail(
                    &format!("Can't use function '\\{cmd}' in text mode"),
                    start,
                    end,
                ));
            }
            "raisebox" => self.raisebox()?,
            "r" | "AA" | "aa" => {
                let body = if cmd == "r" {
                    self.text_piece(bold, italic)?
                } else if cmd == "AA" {
                    text_run("A".into(), bold, italic)
                } else {
                    text_run("a".into(), bold, italic)
                };
                Node::Accent {
                    kind: AccentKind::Ring,
                    body: Box::new(body),
                    tip: None,
                }
            }
            "lq" => text_run("`".into(), bold, italic),
            "rq" => text_run("'".into(), bold, italic),
            "relax" | "DOTSB" | "DOTSI" | "DOTSX" => Node::Glue(Measure::zero()),
            "verb" => self.verb()?,
            "TextOrMath" => {
                let text = self.text_piece(bold, italic)?;
                let _math = self.require_group("TextOrMath")?;
                text
            }
            "TeX" | "LaTeX" | "KaTeX" => {
                let Some(body) = macro_body(cmd) else {
                    return Ok(None);
                };
                return self.expand(&body).map(Some);
            }
            _ => return Ok(None),
        };
        Ok(Some(node))
    }

    fn parse_measure(&mut self) -> Result<Measure, Fail> {
        self.skip();
        let start = self.i;
        let braced = self.peek() == Some('{');
        if braced {
            self.i += 1;
            self.skip();
        }
        let sign = match self.peek() {
            Some('+') => {
                self.i += 1;
                1.0
            }
            Some('-') => {
                self.i += 1;
                -1.0
            }
            _ => 1.0,
        };
        self.skip();
        let num_start = self.i;
        let mut saw_digit = false;
        let mut saw_dot = false;
        if self.peek() == Some('.') {
            saw_dot = true;
            self.i += 1;
        }
        while self.peek().is_some_and(|ch| ch.is_ascii_digit()) {
            saw_digit = true;
            self.i += 1;
        }
        if !saw_dot && self.peek() == Some('.') {
            self.i += 1;
            while self.peek().is_some_and(|ch| ch.is_ascii_digit()) {
                saw_digit = true;
                self.i += 1;
            }
        }
        let number: f32 = if saw_digit {
            let mut raw: String = self.c[num_start..self.i].iter().collect();
            if raw.starts_with('.') {
                raw.insert(0, '0');
            }
            if raw.ends_with('.') {
                raw.push('0');
            }
            raw.parse().unwrap_or(0.0)
        } else {
            0.0
        };
        self.skip();
        let mut unit = String::new();
        while unit.len() < 2 && self.peek().is_some_and(|ch| ch.is_ascii_alphabetic()) {
            unit.push(self.c[self.i]);
            self.i += 1;
        }
        if braced {
            self.skip();
            if self.peek() == Some('}') {
                self.i += 1;
            } else {
                saw_digit = false;
            }
        }
        let shown: String = self.c[start..self.i].iter().collect();
        if !saw_digit {
            return Err(self.fail(&format!("Invalid size: '{shown}'"), start, self.i));
        }
        let Some(unit) = parse_unit(&unit) else {
            return Err(self.fail(&format!("Invalid unit: '{unit}'"), start, self.i));
        };
        Ok(Measure {
            number: sign * number,
            unit,
        })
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
        Node::Glue(_) | Node::Middle(_) | Node::RuleBox { .. } => true,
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
        color: None,
        href: String::new(),
        alphabet: Alphabet::Roman,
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
        color: None,
        href: String::new(),
        alphabet: Alphabet::Roman,
    }
}

fn symbol_node(sym: &katex_symbols::Sym, face: Face) -> Node {
    let ch = sym.glyph.chars().next().unwrap_or('\0');
    let lower_greek = is_greek(ch) && ch.is_lowercase();
    let math_italic = face.alphabet == Alphabet::Math
        && (face.mathit || lower_greek)
        && sym.glyph.chars().count() == 1;
    Node::Atom {
        text: sym.glyph.to_string(),
        plain: sym.glyph.to_string(),
        class: sym.class,
        source: '\0',
        math_italic,
        italic: false,
        bold: false,
        limits: false,
        symbol_op: sym.class == Class::Op,
        color: None,
        href: String::new(),
        alphabet: Alphabet::Math,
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
        color: None,
        href: String::new(),
        alphabet: Alphabet::Roman,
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
        AccentKind::Ring => "mathring",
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
            format!("{}{}{}", delim_draw(left), plain_of(body), delim_draw(right))
        }
        Node::Middle(delim) => delim_draw(delim),
        Node::Glue(measure) => {
            if measure_px(*measure, Style::Text) >= 0.5 * katex_metrics::TEXT_EM - 0.01 {
                " ".to_string()
            } else {
                String::new()
            }
        }
        Node::Raise { body, .. }
        | Node::Choice {
            text: body,
            ..
        } => plain_of(body),
        Node::RuleBox { .. } => String::new(),
        Node::Verb { text, star } => {
            if *star {
                text.replace(' ', "\u{2423}")
            } else {
                text.replace(' ', "")
            }
        }
        Node::Not(body) => format!("\u{0338}{}", plain_of(body)),
        Node::Infix(_, _, _) => String::new(),
        Node::Enclose { body, .. }
        | Node::Phantom { body, .. }
        | Node::Brace { body, .. }
        | Node::Styled { body, .. }
        | Node::Scale { body, .. }
        | Node::Overlap { body, .. } => plain_of(body),
        Node::BigDelim { glyph, .. } => glyph.clone(),
    }
}

fn plain_row(nodes: &[Node]) -> String {
    let mut out = String::new();
    let mut prev: Option<Class> = None;
    for node in nodes {
        if let Node::Glue(measure) = node {
            if measure_px(*measure, Style::Text) >= 0.5 * katex_metrics::TEXT_EM - 0.01
                && !out.ends_with(' ')
                && !out.is_empty()
            {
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
            color,
            href,
            alphabet,
            ..
        } => build_atom(
            text,
            *source,
            *math_italic,
            *italic,
            *bold,
            *symbol_op,
            *color,
            href,
            *alphabet,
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
        Node::Accent { kind, body, tip } => {
            build_accent(*kind, body, tip.as_deref(), style, tag, meta)
        }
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
        Node::Glue(measure) => {
            let mut built = empty_box();
            built.w = measure_px(*measure, style);
            built.explicit = true;
            built
        }
        Node::Raise { dy, body } => build_raise(*dy, body, style, tag, meta),
        Node::RuleBox {
            width,
            height,
            shift,
        } => build_rule(*width, *height, *shift, style),
        Node::Choice {
            display,
            text,
            script,
            scriptscript,
        } => {
            let chosen = match style {
                Style::Display => display,
                Style::Text => text,
                Style::Script => script,
                Style::ScriptScript => scriptscript,
            };
            build(chosen, style, tag, meta)
        }
        Node::Verb { text, star } => build_verb(text, *star),
        Node::Middle(_) => empty_box(),
        Node::Not(body) => build_not(body, style, tag, meta),
        Node::Infix(_, _, _) => empty_box(),
        Node::Enclose { kind, body } => build_enclose(*kind, body, style, tag, meta),
        Node::Phantom { kind, body } => build_phantom(*kind, body, style, tag, meta),
        Node::Brace { over, body } => build_brace(*over, body, style, tag, meta),
        Node::Styled { style: forced, body } => build(body, *forced, tag, meta),
        Node::Scale { factor, body } => scale_built(build(body, style, tag, meta), *factor),
        Node::BigDelim { size, glyph, .. } => build_big_delim(glyph, *size, style),
        Node::Overlap { align, body } => build_overlap(*align, body, style, tag, meta),
    }
}

fn empty_box() -> Built {
    Built {
        w: 0.0,
        ascent: 0.0,
        depth: 0.0,
        glyphs: Vec::new(),
        rules: Vec::new(),
        italic: 0.0,
        explicit: false,
    }
}

fn build_row(nodes: &[Node], style: Style, tag: u8, meta: &mut Meta) -> Built {
    let mut x = 0.0_f32;
    let mut prev: Option<Class> = None;
    let mut glyphs = Vec::new();
    let mut rules = Vec::new();
    let mut ascent = 0.0_f32;
    let mut depth = 0.0_f32;
    let mut italic = 0.0_f32;
    let mut explicit = false;
    for node in nodes {
        if let Node::Glue(measure) = node {
            x += measure_px(*measure, style);
            explicit = true;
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
        italic = child.italic;
        explicit = explicit || child.explicit;
        prev = Some(class);
    }
    if glyphs.is_empty() && rules.is_empty() && !explicit {
        ascent = ascent.max(0.75 * style.em());
        depth = depth.max(0.2 * style.em());
    }
    Built {
        w: x,
        ascent,
        depth,
        glyphs,
        rules,
        italic,
        explicit,
    }
}

fn math_space(left: Class, right: Class, style: Style) -> f32 {
    // KaTeX `spacingData.js`. A mu is `cssEmPerMu` of the current size.
    let thin = 3.0 * mu_px(style);
    let med = 4.0 * mu_px(style);
    let thick = 5.0 * mu_px(style);
    use Class::{Bin, Close, Op, Open, Ord, Punct, Rel};
    if style.tight() {
        return match (left, right) {
            (Ord, Op) | (Op, Ord) | (Op, Op) | (Close, Op) => thin,
            _ => 0.0,
        };
    }
    match (left, right) {
        (Ord, Op) | (Op, Ord) | (Op, Op) | (Close, Op) | (Punct, Ord) | (Punct, Op) => thin,
        (Ord, Bin) | (Bin, Ord) | (Bin, Open) | (Bin, Op) | (Close, Bin) => med,
        (Ord, Rel) | (Op, Rel) | (Rel, Ord) | (Rel, Op) | (Rel, Open) | (Close, Rel) => thick,
        (Punct, Rel) | (Punct, Open) | (Punct, Close) | (Punct, Punct) => thin,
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
    color: Option<(u8, u8, u8)>,
    href: &str,
    alphabet: Alphabet,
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
    let mut draw_bold = bold;
    let letter = source.is_ascii_alphabetic();
    let link = !href.is_empty();
    let mut ink = color;
    if link && ink.is_none() {
        // Same blue as `Theme.link` (`#13679a`).
        ink = Some((0x13, 0x67, 0x9a));
    }
    match alphabet {
        Alphabet::Script if letter => {
            shown = source.to_string();
            family = "KaTeX_Caligraphic".to_string();
            draw_italic = false;
            draw_bold = false;
        }
        Alphabet::ScriptScr if letter => {
            shown = source.to_string();
            family = "KaTeX_Script".to_string();
            draw_italic = false;
            draw_bold = false;
        }
        Alphabet::Fraktur if letter => {
            shown = source.to_string();
            family = "KaTeX_Fraktur".to_string();
            draw_italic = false;
        }
        Alphabet::Double if source.is_ascii_uppercase() || source == 'k' => {
            shown = source.to_string();
            family = "KaTeX_AMS".to_string();
            draw_italic = false;
            draw_bold = false;
        }
        Alphabet::BoldItalic if letter => {
            shown = source.to_string();
            family = "KaTeX_Main-BoldItalic".to_string();
            draw_italic = false;
            draw_bold = false;
        }
        _ if math_italic && letter => {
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
        _ => {}
    }
    let lookup: String = if letter && source != '\0' {
        source.to_string()
    } else {
        text.to_string()
    };
    let (width, ascent, depth, corr) = measure_chars(
        &lookup,
        size,
        draw_bold,
        alphabet,
        math_italic,
        italic,
        bold,
    );
    // The drawn em box stays one em tall. The math box uses the font metrics.
    let glyph = Glyph {
        text: shown,
        x: 0.0,
        y: -0.78 * size,
        size,
        italic: draw_italic,
        bold: draw_bold,
        family,
        source,
        tag,
        color: ink,
        href: href.to_string(),
    };
    let mut rules = Vec::new();
    if link {
        rules.push(Rule {
            x: 0.0,
            y: depth * 0.15,
            w: width.max(size * 0.2),
            h: 1.0,
            kind: 0,
            color: ink,
        });
    }
    Built {
        w: width,
        ascent,
        depth,
        glyphs: vec![glyph],
        rules,
        italic: corr,
        explicit: false,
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
            color: tone(&glyphs),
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
        italic: 0.0,
        explicit: false,
    };
    if matches!(kind, FracKind::Choose | FracKind::Dchoose) {
        wrap_delim("(", &built, ")", style)
    } else {
        built
    }
}

fn build_sqrt(index: Option<&Node>, body: &Node, style: Style, tag: u8, meta: &mut Meta) -> Built {
    let inner = build(body, style, tag, meta);
    let em = style.em();
    let content = inner.ascent + inner.depth;
    // A short surd is one glyph. A tall one keeps the hook near 1em and
    // grows a stem plus the vinculum, which is what KaTeX's sqrt SVG does.
    let hook = em * 0.95;
    let stretch = content > hook * 1.2;
    let size = if stretch {
        hook
    } else {
        content.max(em * 0.85)
    };
    let radical = "\u{221A}";
    let rw = advance('\u{221A}', size, false).max(size * 0.55);
    let ink = tone(&inner.glyphs);
    let glyph_y = if stretch {
        inner.depth - size
    } else {
        -inner.ascent
    };
    let mut glyphs = vec![Glyph {
        text: radical.to_string(),
        x: 0.0,
        y: glyph_y,
        size,
        italic: false,
        bold: false,
        family: String::new(),
        source: '\0',
        tag: TAG_BASE,
        color: ink,
        href: String::new(),
    }];
    let bar_y = -inner.ascent - 1.0;
    let mut rules = vec![Rule {
        x: rw * 0.7,
        y: bar_y,
        w: inner.w + size * 0.12,
        h: 1.0,
        kind: 0,
        color: ink,
    }];
    if stretch {
        let stem_x = rw * 0.62;
        let stem_top = bar_y;
        let stem_bot = glyph_y + size * 0.22;
        rules.push(Rule {
            x: stem_x,
            y: stem_top,
            w: 1.2,
            h: (stem_bot - stem_top).max(1.0),
            kind: 0,
            color: ink,
        });
    }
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
        italic: 0.0,
        explicit: false,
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
            italic: 0.0,
            explicit: false,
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
    // KaTeX shifts a side script by the base's italic correction.
    let x = base.w + base.italic;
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
        italic: 0.0,
        explicit: false,
    }
}

fn build_accent(
    kind: AccentKind,
    body: &Node,
    tip: Option<&str>,
    style: Style,
    tag: u8,
    meta: &mut Meta,
) -> Built {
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
    if let Some(tip) = tip {
        let over = matches!(kind, AccentKind::Over);
        let y = if over {
            -body.ascent - 0.28 * em
        } else {
            body.depth + 0.08 * em
        };
        let tip_w = text_width(tip, em * 0.7, false).max(em * 0.4);
        let leftish = tip.chars().next().is_some_and(|ch| matches!(ch, '←' | '⇐' | '↼'));
        let line_x = if leftish { tip_w * 0.6 } else { 0.0 };
        let line_w = (body.w - tip_w * 0.45).max(em * 0.4);
        rules.push(Rule {
            x: line_x,
            y,
            w: line_w,
            h: 1.0,
            kind: 0,
            color: tone(&glyphs),
        });
        let tip_x = if leftish { 0.0 } else { (body.w - tip_w).max(0.0) };
        let tip_size = em * 0.7;
        glyphs.push(Glyph {
            text: tip.to_string(),
            x: tip_x,
            y: y - tip_size * 0.72,
            size: tip_size,
            italic: false,
            bold: false,
            family: String::new(),
            source: '\0',
            tag: TAG_ACCENT,
            color: tone(&glyphs),
            href: String::new(),
        });
        if over {
            ascent = ascent.max(-y + tip_size * 0.2);
        } else {
            depth = depth.max(y + tip_size * 0.3);
        }
        return Built {
            w: body.w.max(tip_w),
            ascent,
            depth,
            glyphs,
            rules,
            italic: 0.0,
            explicit: false,
        };
    }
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
                color: tone(&glyphs),
                href: String::new(),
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
                color: tone(&glyphs),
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
                color: tone(&glyphs),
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
        italic: 0.0,
        explicit: false,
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
        AccentKind::Ring => "\u{02DA}",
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
        italic: 0.0,
        explicit: false,
    };
    if left.is_empty() && right.is_empty() {
        grid
    } else {
        wrap_delim(left, &grid, right, style)
    }
}

fn measure_px(measure: Measure, style: Style) -> f32 {
    let params = katex_metrics::params(style.index());
    let scale = match measure.unit {
        Unit::Mu => params.css_em_per_mu,
        Unit::Em | Unit::Ex => {
            let unit_style = if style.tight() { Style::Text } else { style };
            let unit_params = katex_metrics::params(unit_style.index());
            let mut scale = if measure.unit == Unit::Ex {
                unit_params.x_height
            } else {
                unit_params.quad
            };
            if style.tight() {
                scale *= unit_style.multiplier() / style.multiplier();
            }
            scale
        }
        other => pt_per_unit(other) / params.pt_per_em / style.multiplier(),
    };
    measure.number * scale * style.em()
}

fn mu_px(style: Style) -> f32 {
    katex_metrics::params(style.index()).css_em_per_mu * style.em()
}

fn pt_per_unit(unit: Unit) -> f32 {
    match unit {
        Unit::Pt => 1.0,
        Unit::Mm => 7227.0 / 2540.0,
        Unit::Cm => 7227.0 / 254.0,
        Unit::In => 72.27,
        Unit::Bp | Unit::Px => 803.0 / 800.0,
        Unit::Pc => 12.0,
        Unit::Dd => 1238.0 / 1157.0,
        Unit::Cc => 14856.0 / 1157.0,
        Unit::Nd => 685.0 / 642.0,
        Unit::Nc => 1370.0 / 107.0,
        Unit::Sp => 1.0 / 65536.0,
        Unit::Em | Unit::Ex | Unit::Mu => 0.0,
    }
}

fn parse_unit(unit: &str) -> Option<Unit> {
    Some(match unit {
        "em" => Unit::Em,
        "ex" => Unit::Ex,
        "mu" => Unit::Mu,
        "pt" => Unit::Pt,
        "mm" => Unit::Mm,
        "cm" => Unit::Cm,
        "in" => Unit::In,
        "bp" => Unit::Bp,
        "pc" => Unit::Pc,
        "dd" => Unit::Dd,
        "cc" => Unit::Cc,
        "nd" => Unit::Nd,
        "nc" => Unit::Nc,
        "sp" => Unit::Sp,
        "px" => Unit::Px,
        _ => return None,
    })
}

fn size_factor(name: &str) -> Option<f32> {
    Some(match name {
        "tiny" | "sixptsize" => 0.5,
        "scriptsize" => 0.7,
        "footnotesize" => 0.8,
        "small" => 0.9,
        "normalsize" => 1.0,
        "large" => 1.2,
        "Large" => 1.44,
        "LARGE" => 1.728,
        "huge" => 2.074,
        "Huge" => 2.488,
        _ => return None,
    })
}

fn latex_raise_em() -> String {
    let t = katex_metrics::glyph(MathFont::Main, 'T')
        .map(|metric| metric.height)
        .unwrap_or(0.68333);
    let a = katex_metrics::glyph(MathFont::Main, 'A')
        .map(|metric| metric.height)
        .unwrap_or(0.68333);
    format!("{:.6}", t - 0.7 * a)
}

fn macro_body(name: &str) -> Option<String> {
    let fixed = match name {
        "lq" => "`",
        "rq" => "'",
        "TeX" => r"\textrm{T\kern-.1667em\raisebox{-.5ex}{E}\kern-.125emX}",
        "ordinarycolon" => ":",
        "vcentcolon" | "ratio" => r"\mathrel{\mathop\ordinarycolon}",
        "dblcolon" | "coloncolon" => r"\vcentcolon\mathrel{\mkern-.9mu}\vcentcolon",
        "coloneqq" | "colonequals" => r"\vcentcolon\mathrel{\mkern-1.2mu}=",
        "Coloneqq" | "coloncolonequals" => r"\dblcolon\mathrel{\mkern-1.2mu}=",
        "coloneq" | "colonminus" => r"\vcentcolon\mathrel{\mkern-1.2mu}\mathrel{-}",
        "Coloneq" | "coloncolonminus" => r"\dblcolon\mathrel{\mkern-1.2mu}\mathrel{-}",
        "eqqcolon" | "equalscolon" => r"=\mathrel{\mkern-1.2mu}\vcentcolon",
        "Eqqcolon" | "equalscoloncolon" => r"=\mathrel{\mkern-1.2mu}\dblcolon",
        "eqcolon" | "minuscolon" => r"\mathrel{-}\mathrel{\mkern-1.2mu}\vcentcolon",
        "Eqcolon" | "minuscoloncolon" => r"\mathrel{-}\mathrel{\mkern-1.2mu}\dblcolon",
        "colonapprox" => r"\vcentcolon\mathrel{\mkern-1.2mu}\approx",
        "Colonapprox" | "coloncolonapprox" => r"\dblcolon\mathrel{\mkern-1.2mu}\approx",
        "colonsim" => r"\vcentcolon\mathrel{\mkern-1.2mu}\sim",
        "Colonsim" | "coloncolonsim" => r"\dblcolon\mathrel{\mkern-1.2mu}\sim",
        "simcolon" => r"\sim\mathrel{\mkern-1.2mu}\vcentcolon",
        "simcoloncolon" => r"\sim\mathrel{\mkern-1.2mu}\dblcolon",
        "approxcolon" => r"\approx\mathrel{\mkern-1.2mu}\vcentcolon",
        "approxcoloncolon" => r"\approx\mathrel{\mkern-1.2mu}\dblcolon",
        "notni" => r"\not\ni",
        "liminf" => r"\DOTSB\mathop{\operatorname{lim\,inf}}\limits",
        "limsup" => r"\DOTSB\mathop{\operatorname{lim\,sup}}\limits",
        "varGamma" => r"\mathit{\Gamma}",
        "varDelta" => r"\mathit{\Delta}",
        "varTheta" => r"\mathit{\Theta}",
        "varLambda" => r"\mathit{\Lambda}",
        "varXi" => r"\mathit{\Xi}",
        "varPi" => r"\mathit{\Pi}",
        "varSigma" => r"\mathit{\Sigma}",
        "varUpsilon" => r"\mathit{\Upsilon}",
        "varPhi" => r"\mathit{\Phi}",
        "varPsi" => r"\mathit{\Psi}",
        "varOmega" => r"\mathit{\Omega}",
        _ => "",
    };
    if !fixed.is_empty() {
        return Some(fixed.to_string());
    }
    if name == "LaTeX" || name == "KaTeX" {
        let raise = latex_raise_em();
        let (letter, kern) = if name == "LaTeX" {
            ("L", "-.36em")
        } else {
            ("K", "-.17em")
        };
        return Some(format!(
            "\\textrm{{{letter}\\kern{kern}\\raisebox{{{raise}em}}{{\\scriptsize A}}\\kern-.15em\\TeX}}"
        ));
    }
    None
}

fn pick_font(
    ch: char,
    alphabet: Alphabet,
    math_italic: bool,
    italic: bool,
    bold: bool,
) -> Option<MathFont> {
    let has = |font: MathFont| katex_metrics::glyph(font, ch).is_some();
    let font = match alphabet {
        Alphabet::Script => MathFont::Caligraphic,
        Alphabet::ScriptScr => MathFont::Script,
        Alphabet::Fraktur => MathFont::Fraktur,
        Alphabet::Double => MathFont::Ams,
        Alphabet::BoldItalic => {
            if has(MathFont::MathBoldItalic) {
                MathFont::MathBoldItalic
            } else {
                MathFont::MainBold
            }
        }
        Alphabet::Math | Alphabet::Roman => {
            if math_italic && has(MathFont::MathItalic) {
                MathFont::MathItalic
            } else if bold && has(MathFont::MainBold) {
                MathFont::MainBold
            } else if (italic || math_italic) && has(MathFont::MainItalic) {
                MathFont::MainItalic
            } else if has(MathFont::Main) {
                MathFont::Main
            } else if has(MathFont::MathItalic) {
                MathFont::MathItalic
            } else if has(MathFont::Ams) {
                MathFont::Ams
            } else {
                return None;
            }
        }
    };
    has(font).then_some(font)
}

fn measure_chars(
    text: &str,
    size: f32,
    draw_bold: bool,
    alphabet: Alphabet,
    math_italic: bool,
    italic: bool,
    bold: bool,
) -> (f32, f32, f32, f32) {
    let mut width = 0.0_f32;
    let mut height = 0.0_f32;
    let mut depth = 0.0_f32;
    let mut corr = 0.0_f32;
    let mut any = false;
    let mut missing = false;
    for ch in text.chars() {
        if let Some(font) = pick_font(ch, alphabet, math_italic, italic, bold) {
            let metric = katex_metrics::glyph(font, ch).expect("font was probed");
            let advance_em = if ch == ' ' && metric.width == 0.0 {
                0.333
            } else {
                metric.width
            };
            width += advance_em * size;
            height = height.max(metric.height * size);
            depth = depth.max(metric.depth * size);
            corr = metric.italic * size;
            any = true;
            continue;
        }
        missing = true;
        width += advance(ch, size, draw_bold);
    }
    if !any {
        return (width.max(size * 0.2), 0.78 * size, 0.22 * size, 0.0);
    }
    if missing {
        height = height.max(0.78 * size);
        depth = depth.max(0.22 * size);
    }
    (width, height, depth, corr)
}

fn build_raise(dy: Measure, body: &Node, style: Style, tag: u8, meta: &mut Meta) -> Built {
    let shift = measure_px(dy, style);
    let mut inner = build(body, style, tag, meta);
    for glyph in &mut inner.glyphs {
        glyph.y -= shift;
    }
    for rule in &mut inner.rules {
        rule.y -= shift;
    }
    inner.ascent = (inner.ascent + shift).max(0.0);
    inner.depth = (inner.depth - shift).max(0.0);
    inner
}

fn build_rule(width: Measure, height: Measure, shift: Measure, style: Style) -> Built {
    let w = measure_px(width, style);
    let h = measure_px(height, style);
    let shift = measure_px(shift, style);
    Built {
        w,
        ascent: (h + shift).max(0.0),
        depth: (-shift).max(0.0),
        glyphs: Vec::new(),
        rules: vec![Rule {
            x: 0.0,
            y: -(shift + h),
            w,
            h: h.max(0.0),
            kind: 0,
            color: None,
        }],
        italic: 0.0,
        explicit: true,
    }
}

fn build_verb(text: &str, star: bool) -> Built {
    let em = katex_metrics::TEXT_EM;
    let mut x = 0.0_f32;
    let mut ascent = 0.0_f32;
    let mut depth = 0.0_f32;
    let mut glyphs = Vec::new();
    for ch in text.chars() {
        let shown = if ch == ' ' && star { '\u{2423}' } else { ch };
        if ch == ' ' && !star {
            x += 0.525 * em;
            continue;
        }
        let metric = katex_metrics::glyph(MathFont::Typewriter, shown);
        let w = metric.map(|item| item.width).unwrap_or(0.525) * em;
        let h = metric.map(|item| item.height).unwrap_or(0.6) * em;
        let d = metric.map(|item| item.depth).unwrap_or(0.0) * em;
        ascent = ascent.max(h);
        depth = depth.max(d);
        glyphs.push(Glyph {
            text: shown.to_string(),
            x,
            y: -h,
            size: em,
            italic: false,
            bold: false,
            family: String::new(),
            source: ch,
            tag: TAG_BASE,
            color: None,
            href: String::new(),
        });
        x += w;
    }
    Built {
        w: x,
        ascent,
        depth,
        glyphs,
        rules: Vec::new(),
        italic: 0.0,
        explicit: true,
    }
}

fn delim_draw(key: &str) -> String {
    match key {
        "" => String::new(),
        "{" | "lbrace" => "{".to_string(),
        "}" | "rbrace" => "}".to_string(),
        "Vert" | "lVert" | "rVert" => "\u{2016}".to_string(),
        "vert" | "lvert" | "rvert" => "|".to_string(),
        "langle" | "lt" => "\u{27E8}".to_string(),
        "rangle" | "gt" => "\u{27E9}".to_string(),
        "lbrack" => "[".to_string(),
        "rbrack" => "]".to_string(),
        other if other.chars().count() == 1 => other.to_string(),
        other => katex_symbols::symbol(other)
            .map(|sym| sym.glyph.to_string())
            .unwrap_or_else(|| other.to_string()),
    }
}

fn metric_char(key: &str) -> char {
    delim_draw(key).chars().next().unwrap_or('(')
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum StackKind {
    Large,
    Always,
    Never,
}

fn stack_kind(key: &str) -> StackKind {
    match key {
        "(" | ")" | "[" | "]" | "lbrack" | "rbrack" | "{" | "}" | "lbrace" | "rbrace"
        | "lfloor" | "rfloor" | "lceil" | "rceil" => StackKind::Large,
        "langle" | "rangle" | "lt" | "gt" | "<" | ">" | "/" | "backslash" => StackKind::Never,
        _ => StackKind::Always,
    }
}

struct StackSpec {
    top: char,
    repeat: char,
    bottom: char,
    middle: Option<char>,
    font: MathFont,
}

fn symbol_char(name: &str) -> char {
    katex_symbols::symbol(name)
        .and_then(|sym| sym.glyph.chars().next())
        .unwrap_or('?')
}

fn stack_spec(key: &str) -> Option<StackSpec> {
    let spec = |top, repeat, bottom, middle, font| StackSpec {
        top,
        repeat,
        bottom,
        middle,
        font,
    };
    let size4 = MathFont::Size4;
    let size1 = MathFont::Size1;
    Some(match key {
        "(" => spec('\u{239B}', '\u{239C}', '\u{239D}', None, size4),
        ")" => spec('\u{239E}', '\u{239F}', '\u{23A0}', None, size4),
        "[" | "lbrack" => spec('\u{23A1}', '\u{23A2}', '\u{23A3}', None, size4),
        "]" | "rbrack" => spec('\u{23A4}', '\u{23A5}', '\u{23A6}', None, size4),
        "{" | "lbrace" => spec('\u{23A7}', '\u{23AA}', '\u{23A9}', Some('\u{23A8}'), size4),
        "}" | "rbrace" => spec('\u{23AB}', '\u{23AA}', '\u{23AD}', Some('\u{23AC}'), size4),
        "lfloor" => spec('\u{23A2}', '\u{23A2}', '\u{23A3}', None, size4),
        "lceil" => spec('\u{23A1}', '\u{23A2}', '\u{23A2}', None, size4),
        "rfloor" => spec('\u{23A5}', '\u{23A5}', '\u{23A6}', None, size4),
        "rceil" => spec('\u{23A4}', '\u{23A5}', '\u{23A5}', None, size4),
        "lgroup" => spec('\u{23A7}', '\u{23AA}', '\u{23A9}', None, size4),
        "rgroup" => spec('\u{23AB}', '\u{23AA}', '\u{23AD}', None, size4),
        "lmoustache" => spec('\u{23A7}', '\u{23AA}', '\u{23AD}', None, size4),
        "rmoustache" => spec('\u{23AB}', '\u{23AA}', '\u{23A9}', None, size4),
        "uparrow" => spec(symbol_char("uparrow"), '\u{23D0}', '\u{23D0}', None, size1),
        "downarrow" => spec('\u{23D0}', '\u{23D0}', symbol_char("downarrow"), None, size1),
        "updownarrow" => spec(
            symbol_char("uparrow"),
            '\u{23D0}',
            symbol_char("downarrow"),
            None,
            size1,
        ),
        "Uparrow" => spec(symbol_char("Uparrow"), '\u{2016}', '\u{2016}', None, size1),
        "Downarrow" => spec('\u{2016}', '\u{2016}', symbol_char("Downarrow"), None, size1),
        "Updownarrow" => spec(
            symbol_char("Uparrow"),
            '\u{2016}',
            symbol_char("Downarrow"),
            None,
            size1,
        ),
        "|" | "vert" | "lvert" | "rvert" => spec('\u{2223}', '\u{2223}', '\u{2223}', None, size1),
        "Vert" | "lVert" | "rVert" => spec('\u{2016}', '\u{2016}', '\u{2016}', None, size1),
        _ => return None,
    })
}

fn size_font(size: u8) -> MathFont {
    match size {
        1 => MathFont::Size1,
        2 => MathFont::Size2,
        3 => MathFont::Size3,
        _ => MathFont::Size4,
    }
}

enum DelimCand {
    Small(f32),
    Large(u8),
    Stack,
}

fn delim_sequence(kind: StackKind) -> &'static [DelimCand] {
    const SMALL_LARGE_STACK: &[DelimCand] = &[
        DelimCand::Small(0.5),
        DelimCand::Small(0.7),
        DelimCand::Small(1.0),
        DelimCand::Large(1),
        DelimCand::Large(2),
        DelimCand::Large(3),
        DelimCand::Large(4),
        DelimCand::Stack,
    ];
    const SMALL_LARGE: &[DelimCand] = &[
        DelimCand::Small(0.5),
        DelimCand::Small(0.7),
        DelimCand::Small(1.0),
        DelimCand::Large(1),
        DelimCand::Large(2),
        DelimCand::Large(3),
        DelimCand::Large(4),
    ];
    const SMALL_STACK: &[DelimCand] = &[
        DelimCand::Small(0.5),
        DelimCand::Small(0.7),
        DelimCand::Small(1.0),
        DelimCand::Stack,
    ];
    match kind {
        StackKind::Large => SMALL_LARGE_STACK,
        StackKind::Never => SMALL_LARGE,
        StackKind::Always => SMALL_STACK,
    }
}

/// TeX `make_left_right` total height, in absolute ems (1em = 14px).
fn left_right_total(ascent_px: f32, depth_px: f32, style: Style) -> f32 {
    let em = katex_metrics::TEXT_EM;
    let height = ascent_px / em;
    let depth = depth_px / em;
    let axis = katex_metrics::params(style.index()).axis_height * style.multiplier();
    let max_dist = (height - axis).max(depth + axis);
    let extend = 5.0 / 10.0;
    (max_dist / 500.0 * 901.0).max(2.0 * max_dist - extend)
}

fn draw_delim_glyph(text: &str, y: f32, size: f32, color: Option<(u8, u8, u8)>, family: &str) -> Glyph {
    Glyph {
        text: text.to_string(),
        x: 0.0,
        y,
        size,
        italic: false,
        bold: false,
        family: family.to_string(),
        source: '\0',
        tag: TAG_BASE,
        color,
        href: String::new(),
    }
}

fn draw_one(key: &str, metric: Metric, scale: f32, color: Option<(u8, u8, u8)>) -> Side {
    let em = katex_metrics::TEXT_EM * scale;
    let ascent = metric.height * em;
    let depth = metric.depth * em;
    Side {
        w: metric.width * em,
        ascent,
        depth,
        glyphs: vec![draw_delim_glyph(
            &delim_draw(key),
            -ascent,
            (ascent + depth).max(1.0),
            color,
            "",
        )],
        rules: Vec::new(),
    }
}

fn draw_stack(spec: &StackSpec, required_em: f32, color: Option<(u8, u8, u8)>) -> Option<Side> {
    let piece = |ch: char| katex_metrics::glyph(spec.font, ch);
    let top = piece(spec.top)?;
    let bottom = piece(spec.bottom)?;
    let repeat = piece(spec.repeat)?;
    let middle = match spec.middle {
        Some(ch) => Some((ch, piece(ch)?)),
        None => None,
    };
    let span = |metric: Metric| metric.height + metric.depth;
    let min_height = span(top) + span(bottom) + middle.map(|(_, metric)| span(metric)).unwrap_or(0.0);
    let repeat_span = span(repeat);
    let factor = if middle.is_some() { 2.0 } else { 1.0 };
    let repeat_count = if repeat_span > 0.0 {
        ((required_em - min_height) / (factor * repeat_span))
            .ceil()
            .max(0.0) as i32
    } else {
        0
    };
    let real = min_height + repeat_count as f32 * factor * repeat_span;
    let axis = katex_metrics::params(0).axis_height;
    let depth_em = real / 2.0 - axis;
    let em = katex_metrics::TEXT_EM;
    let mut chars = Vec::new();
    chars.push((spec.bottom, bottom));
    if let Some((ch, metric)) = middle {
        for _ in 0..repeat_count {
            chars.push((spec.repeat, repeat));
        }
        chars.push((ch, metric));
        for _ in 0..repeat_count {
            chars.push((spec.repeat, repeat));
        }
    } else {
        for _ in 0..repeat_count {
            chars.push((spec.repeat, repeat));
        }
    }
    chars.push((spec.top, top));
    let family = delim_family().unwrap_or("");
    let mut y_bottom = depth_em * em;
    let mut glyphs = Vec::new();
    let mut width = 0.0_f32;
    for (ch, metric) in chars {
        let piece_span = span(metric) * em;
        let top_y = y_bottom - piece_span;
        glyphs.push(draw_delim_glyph(
            &ch.to_string(),
            top_y,
            piece_span.max(1.0),
            color,
            family,
        ));
        width = width.max(metric.width * em);
        y_bottom = top_y;
    }
    Some(Side {
        w: width,
        ascent: (real - depth_em) * em,
        depth: depth_em * em,
        glyphs,
        rules: Vec::new(),
    })
}

struct Side {
    w: f32,
    ascent: f32,
    depth: f32,
    glyphs: Vec<Glyph>,
    rules: Vec<Rule>,
}

fn delim_side(
    key: &str,
    ascent: f32,
    depth: f32,
    style: Style,
    color: Option<(u8, u8, u8)>,
) -> Side {
    let required = left_right_total(ascent, depth, style);
    let ch = metric_char(key);
    let kind = stack_kind(key);
    let start = (3 - style.size_id()).clamp(0, 2) as usize;
    for cand in delim_sequence(kind).iter().skip(start) {
        match cand {
            DelimCand::Small(scale) => {
                let Some(metric) = katex_metrics::glyph(MathFont::Main, ch) else {
                    continue;
                };
                if (metric.height + metric.depth) * scale > required {
                    return draw_one(key, metric, *scale, color);
                }
            }
            DelimCand::Large(size) => {
                let Some(metric) = katex_metrics::glyph(size_font(*size), ch) else {
                    continue;
                };
                if metric.height + metric.depth > required {
                    return draw_one(key, metric, 1.0, color);
                }
            }
            DelimCand::Stack => break,
        }
    }
    if let Some(spec) = stack_spec(key) {
        if let Some(side) = draw_stack(&spec, required, color) {
            return side;
        }
    }
    if let Some(metric) = katex_metrics::glyph(MathFont::Size4, ch)
        .or_else(|| katex_metrics::glyph(MathFont::Main, ch))
    {
        return draw_one(key, metric, 1.0, color);
    }
    rule_fence((ascent + depth).max(style.em()), style.em(), (depth - ascent) / 2.0, color)
}

fn build_delim(
    left: &str,
    body: &Node,
    right: &str,
    style: Style,
    tag: u8,
    meta: &mut Meta,
) -> Built {
    let (parts, middles) = split_middles(body);
    if middles.is_empty() {
        let inner = build(body, style, tag, meta);
        return wrap_delim(left, &inner, right, style);
    }
    let built: Vec<Built> = parts
        .iter()
        .map(|nodes| build_row(nodes, style, tag, meta))
        .collect();
    let ascent = built.iter().map(|item| item.ascent).fold(0.0, f32::max);
    let depth = built.iter().map(|item| item.depth).fold(0.0, f32::max);
    let color = built.iter().find_map(|item| tone(&item.glyphs));
    assemble_delim(left, &built, &middles, right, ascent, depth, style, color)
}

fn split_middles(body: &Node) -> (Vec<&[Node]>, Vec<&str>) {
    let Node::Row(nodes) = body else {
        return (Vec::new(), Vec::new());
    };
    if !nodes.iter().any(|node| matches!(node, Node::Middle(_))) {
        return (Vec::new(), Vec::new());
    }
    let mut parts = Vec::new();
    let mut middles = Vec::new();
    let mut start = 0;
    for (index, node) in nodes.iter().enumerate() {
        if let Node::Middle(delim) = node {
            parts.push(&nodes[start..index]);
            middles.push(delim.as_str());
            start = index + 1;
        }
    }
    parts.push(&nodes[start..]);
    (parts, middles)
}

#[allow(clippy::too_many_arguments)]
fn assemble_delim(
    left: &str,
    parts: &[Built],
    middles: &[&str],
    right: &str,
    ascent: f32,
    depth: f32,
    style: Style,
    color: Option<(u8, u8, u8)>,
) -> Built {
    let mut glyphs = Vec::new();
    let mut rules = Vec::new();
    let mut x = 0.0_f32;
    let mut out_ascent = ascent;
    let mut out_depth = depth;
    let place = |side: Side,
                 x: &mut f32,
                 glyphs: &mut Vec<Glyph>,
                 rules: &mut Vec<Rule>,
                 out_ascent: &mut f32,
                 out_depth: &mut f32| {
        for glyph in side.glyphs {
            let mut glyph = glyph;
            glyph.x += *x;
            glyphs.push(glyph);
        }
        for rule in side.rules {
            rules.push(Rule {
                x: rule.x + *x,
                ..rule
            });
        }
        *out_ascent = out_ascent.max(side.ascent);
        *out_depth = out_depth.max(side.depth);
        *x += side.w;
    };
    if !left.is_empty() {
        place(
            delim_side(left, ascent, depth, style, color),
            &mut x,
            &mut glyphs,
            &mut rules,
            &mut out_ascent,
            &mut out_depth,
        );
    }
    for (index, part) in parts.iter().enumerate() {
        absorb(part, x, 0.0, &mut glyphs, &mut rules, &mut out_ascent, &mut out_depth);
        x += part.w;
        if let Some(middle) = middles.get(index) {
            place(
                delim_side(middle, ascent, depth, style, color),
                &mut x,
                &mut glyphs,
                &mut rules,
                &mut out_ascent,
                &mut out_depth,
            );
        }
    }
    if !right.is_empty() {
        place(
            delim_side(right, ascent, depth, style, color),
            &mut x,
            &mut glyphs,
            &mut rules,
            &mut out_ascent,
            &mut out_depth,
        );
    }
    Built {
        w: x,
        ascent: out_ascent,
        depth: out_depth,
        glyphs,
        rules,
        italic: 0.0,
        explicit: false,
    }
}

fn wrap_delim(left: &str, inner: &Built, right: &str, style: Style) -> Built {
    assemble_delim(
        left,
        std::slice::from_ref(inner),
        &[],
        right,
        inner.ascent,
        inner.depth,
        style,
        tone(&inner.glyphs),
    )
}

fn build_big_delim(key: &str, size: u8, style: Style) -> Built {
    let target = match size {
        1 => 1.2,
        2 => 1.8,
        3 => 2.4,
        _ => 3.0,
    };
    let _ = style;
    let side = if stack_kind(key) == StackKind::Always {
        stack_spec(key)
            .and_then(|spec| draw_stack(&spec, target, None))
            .unwrap_or_else(|| rule_fence(target * katex_metrics::TEXT_EM, katex_metrics::TEXT_EM, 0.0, None))
    } else if let Some(metric) = katex_metrics::glyph(size_font(size), metric_char(key)) {
        draw_one(key, metric, 1.0, None)
    } else if let Some(metric) = katex_metrics::glyph(MathFont::Main, metric_char(key)) {
        let scale = target / (metric.height + metric.depth).max(0.01);
        draw_one(key, metric, scale, None)
    } else {
        rule_fence(target * katex_metrics::TEXT_EM, katex_metrics::TEXT_EM, 0.0, None)
    };
    Built {
        w: side.w,
        ascent: side.ascent,
        depth: side.depth,
        glyphs: side.glyphs,
        rules: side.rules,
        italic: 0.0,
        explicit: false,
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
        color: tone(&inner.glyphs),
        href: String::new(),
    });
    inner.ascent = inner.ascent.max(size * 0.5 - mid);
    inner.depth = inner.depth.max(size * 0.5 + mid);
    inner
}

fn tone(glyphs: &[Glyph]) -> Option<(u8, u8, u8)> {
    glyphs.iter().find_map(|glyph| glyph.color)
}

fn scale_built(mut built: Built, factor: f32) -> Built {
    let factor = factor.max(0.2);
    built.w *= factor;
    built.ascent *= factor;
    built.depth *= factor;
    built.italic *= factor;
    for glyph in &mut built.glyphs {
        glyph.x *= factor;
        glyph.y *= factor;
        glyph.size *= factor;
    }
    for rule in &mut built.rules {
        rule.x *= factor;
        rule.y *= factor;
        rule.w *= factor;
        rule.h *= factor;
    }
    built
}

fn build_enclose(
    kind: EncloseKind,
    body: &Node,
    style: Style,
    tag: u8,
    meta: &mut Meta,
) -> Built {
    let mut inner = build(body, style, tag, meta);
    let ink = tone(&inner.glyphs);
    let pad = style.em() * 0.12;
    match kind {
        EncloseKind::Cancel => strike(&mut inner, false, true, ink),
        EncloseKind::BCancel => strike(&mut inner, true, false, ink),
        EncloseKind::XCancel => strike(&mut inner, true, true, ink),
        EncloseKind::Sout => {
            inner.rules.push(Rule {
                x: 0.0,
                y: (inner.depth - inner.ascent) * 0.15,
                w: inner.w,
                h: (style.em() * 0.06).max(1.0),
                kind: 0,
                color: ink,
            });
        }
        EncloseKind::Fbox => frame(&mut inner, pad, ink, None),
        EncloseKind::ColorBox(fill) => frame(&mut inner, pad, None, fill),
        EncloseKind::FColorBox(border, fill) => frame(&mut inner, pad, border, fill),
    }
    inner
}

fn strike(inner: &mut Built, down: bool, up: bool, color: Option<(u8, u8, u8)>) {
    let h = (inner.ascent + inner.depth).max(1.0);
    let n = (inner.w.max(h) as i32).clamp(4, 80);
    for i in 0..=n {
        let t = i as f32 / n as f32;
        let x = inner.w * t;
        if up {
            let y = inner.depth - h * t;
            inner.rules.push(Rule {
                x,
                y,
                w: 1.4,
                h: 1.4,
                kind: 0,
                color,
            });
        }
        if down {
            let y = -inner.ascent + h * t;
            inner.rules.push(Rule {
                x,
                y,
                w: 1.4,
                h: 1.4,
                kind: 0,
                color,
            });
        }
    }
}

fn frame(inner: &mut Built, pad: f32, border: Option<(u8, u8, u8)>, fill: Option<(u8, u8, u8)>) {
    for glyph in &mut inner.glyphs {
        glyph.x += pad;
    }
    for rule in &mut inner.rules {
        rule.x += pad;
    }
    let y = -inner.ascent - pad;
    let w = inner.w + pad * 2.0;
    let h = inner.ascent + inner.depth + pad * 2.0;
    if let Some(color) = fill {
        inner.rules.insert(
            0,
            Rule {
                x: 0.0,
                y,
                w,
                h,
                kind: 0,
                color: Some(color),
            },
        );
    }
    if border.is_some() || fill.is_none() {
        let color = border;
        let t = 1.0;
        for rule in [
            Rule {
                x: 0.0,
                y,
                w,
                h: t,
                kind: 0,
                color,
            },
            Rule {
                x: 0.0,
                y: y + h - t,
                w,
                h: t,
                kind: 0,
                color,
            },
            Rule {
                x: 0.0,
                y,
                w: t,
                h,
                kind: 0,
                color,
            },
            Rule {
                x: w - t,
                y,
                w: t,
                h,
                kind: 0,
                color,
            },
        ] {
            inner.rules.push(rule);
        }
    }
    inner.w = w;
    inner.ascent += pad;
    inner.depth += pad;
}

fn build_phantom(
    kind: PhantomKind,
    body: &Node,
    style: Style,
    tag: u8,
    meta: &mut Meta,
) -> Built {
    let mut inner = build(body, style, tag, meta);
    inner.glyphs.clear();
    inner.rules.clear();
    match kind {
        PhantomKind::Full => inner,
        PhantomKind::H => {
            inner.ascent = 0.0;
            inner.depth = 0.0;
            inner
        }
        PhantomKind::V => {
            inner.w = 0.0;
            inner
        }
    }
}

fn build_overlap(align: Lap, body: &Node, style: Style, tag: u8, meta: &mut Meta) -> Built {
    let mut inner = build(body, style, tag, meta);
    match align {
        Lap::Right => {}
        Lap::Left => {
            let w = inner.w;
            for glyph in &mut inner.glyphs {
                glyph.x -= w;
            }
            for rule in &mut inner.rules {
                rule.x -= w;
            }
        }
        Lap::Center => {
            let w = inner.w / 2.0;
            for glyph in &mut inner.glyphs {
                glyph.x -= w;
            }
            for rule in &mut inner.rules {
                rule.x -= w;
            }
        }
    }
    inner.w = 0.0;
    inner
}

fn build_brace(over: bool, body: &Node, style: Style, tag: u8, meta: &mut Meta) -> Built {
    let inner = build(body, style, tag, meta);
    let em = style.em();
    let ink = tone(&inner.glyphs);
    let height = em * 0.42;
    let gap = em * 0.08;
    let w = inner.w.max(em * 0.8);
    let mut glyphs = Vec::new();
    let mut rules = Vec::new();
    let mut ascent = 0.0_f32;
    let mut depth = 0.0_f32;
    absorb(
        &inner,
        (w - inner.w) / 2.0,
        0.0,
        &mut glyphs,
        &mut rules,
        &mut ascent,
        &mut depth,
    );
    // Horizontal brace: end hooks, a shaft, and a center point. The point
    // aims away from the body, matching `\overbrace` / `\underbrace`.
    let (shaft, hook_from, hook_to, point_from, point_to) = if over {
        let shaft = -inner.ascent - gap - height * 0.55;
        (shaft, shaft, shaft + height * 0.45, shaft, shaft - height * 0.45)
    } else {
        let shaft = inner.depth + gap + height * 0.45;
        (shaft, shaft, shaft - height * 0.45, shaft, shaft + height * 0.45)
    };
    let tick = 1.15;
    rules.push(Rule {
        x: 0.0,
        y: shaft,
        w,
        h: tick,
        kind: 0,
        color: ink,
    });
    for x in [0.0, w - tick] {
        let y = hook_from.min(hook_to);
        rules.push(Rule {
            x,
            y,
            w: tick,
            h: (hook_to - hook_from).abs().max(tick),
            kind: 0,
            color: ink,
        });
    }
    let mid = w / 2.0;
    let y = point_from.min(point_to);
    rules.push(Rule {
        x: mid - tick / 2.0,
        y,
        w: tick,
        h: (point_to - point_from).abs().max(tick),
        kind: 0,
        color: ink,
    });
    if over {
        ascent = ascent.max(-point_from.min(point_to));
        ascent = ascent.max(-hook_from.min(hook_to));
    } else {
        depth = depth.max(point_from.max(point_to) + tick);
        depth = depth.max(hook_from.max(hook_to));
    }
    Built {
        w,
        ascent,
        depth,
        glyphs,
        rules,
        italic: 0.0,
        explicit: false,
    }
}

fn rule_fence(height: f32, em: f32, mid: f32, color: Option<(u8, u8, u8)>) -> Side {
    let y = mid - height / 2.0;
    Side {
        w: em * 0.35,
        ascent: height / 2.0 - mid,
        depth: height / 2.0 + mid,
        glyphs: Vec::new(),
        rules: vec![Rule {
            x: em * 0.12,
            y,
            w: 1.4,
            h: height,
            kind: 0,
            color,
        }],
    }
}

fn delim_family() -> Option<&'static str> {
    static CACHE: OnceLock<String> = OnceLock::new();
    let name = CACHE.get_or_init(|| {
        let mut collection = fontique::Collection::new(fontique::CollectionOptions {
            shared: false,
            system_fonts: true,
        });
        for name in ["DejaVu Serif", "DejaVu Sans", "FreeSerif", "Noto Sans"] {
            let Some(family) = collection.family_by_name(name) else {
                continue;
            };
            let Some(font) = family.default_font() else {
                continue;
            };
            let Some(blob) = font.load(None) else {
                continue;
            };
            let Some(cmap) = font.charmap_index().charmap(blob.as_ref()) else {
                continue;
            };
            let has = |cp: u32| cmap.map(cp).is_some_and(|id| id != 0);
            if has(0x239B) && has(0x239C) && has(0x23A7) {
                return name.to_string();
            }
        }
        String::new()
    });
    if name.is_empty() {
        None
    } else {
        Some(name.as_str())
    }
}

fn arrow_glyph(name: &str) -> String {
    let ch = match name {
        "overleftarrow" | "underleftarrow" | "xleftarrow" | "xtwoheadleftarrow" => '\u{2190}',
        "overrightarrow" | "underrightarrow" | "xrightarrow" | "xtwoheadrightarrow" => '\u{2192}',
        "overleftrightarrow" | "underleftrightarrow" | "xleftrightarrow" => '\u{2194}',
        "Overrightarrow" | "xRightarrow" => '\u{21D2}',
        "xLeftarrow" => '\u{21D0}',
        "xLeftrightarrow" => '\u{21D4}',
        "overleftharpoon" | "xleftharpoonup" => '\u{21BC}',
        "overrightharpoon" | "xrightharpoonup" => '\u{21C0}',
        "xleftharpoondown" => '\u{21BD}',
        "xrightharpoondown" => '\u{21C1}',
        "xrightleftharpoons" | "xrightequilibrium" => '\u{21CC}',
        "xleftrightharpoons" | "xleftequilibrium" => '\u{21CB}',
        "xhookleftarrow" => '\u{21A9}',
        "xhookrightarrow" => '\u{21AA}',
        "xmapsto" => '\u{21A6}',
        "xtofrom" | "xrightleftarrows" => '\u{21C4}',
        "xlongequal" => '=',
        _ => '\u{2192}',
    };
    ch.to_string()
}

fn unescape_href(raw: &str) -> String {
    let chars: Vec<char> = raw.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '\\'
            && i + 1 < chars.len()
            && matches!(
                chars[i + 1],
                '#' | '$' | '%' | '&' | '~' | '_' | '^' | '{' | '}'
            )
        {
            out.push(chars[i + 1]);
            i += 2;
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

fn css_color(text: &str) -> Option<(u8, u8, u8)> {
    let text = text.trim();
    if let Some(hex) = text.strip_prefix('#') {
        return match hex.len() {
            3 => {
                let mut chars = hex.chars();
                let r = chars.next()?;
                let g = chars.next()?;
                let b = chars.next()?;
                Some((hex_nibble(r)? * 17, hex_nibble(g)? * 17, hex_nibble(b)? * 17))
            }
            6 => {
                let bytes = hex.as_bytes();
                let channel = |i: usize| {
                    Some(hex_nibble(bytes[i] as char)? * 16 + hex_nibble(bytes[i + 1] as char)?)
                };
                Some((channel(0)?, channel(2)?, channel(4)?))
            }
            _ => None,
        };
    }
    if !text.chars().all(|ch| ch.is_ascii_alphabetic()) {
        return None;
    }
    Some(match text.to_ascii_lowercase().as_str() {
        "red" => (0xff, 0x00, 0x00),
        "blue" => (0x00, 0x00, 0xff),
        "green" => (0x00, 0x80, 0x00),
        "black" => (0x00, 0x00, 0x00),
        "white" => (0xff, 0xff, 0xff),
        "gray" | "grey" => (0x80, 0x80, 0x80),
        "orange" => (0xff, 0xa5, 0x00),
        "pink" => (0xff, 0xc0, 0xcb),
        "purple" => (0x80, 0x00, 0x80),
        "yellow" => (0xff, 0xff, 0x00),
        "cyan" | "aqua" => (0x00, 0xff, 0xff),
        "magenta" | "fuchsia" => (0xff, 0x00, 0xff),
        "brown" => (0xa5, 0x2a, 0x2a),
        "lime" => (0x00, 0xff, 0x00),
        "navy" => (0x00, 0x00, 0x80),
        "teal" => (0x00, 0x80, 0x80),
        "silver" => (0xc0, 0xc0, 0xc0),
        "maroon" => (0x80, 0x00, 0x00),
        "olive" => (0x80, 0x80, 0x00),
        // KaTeX accepts any `[a-z]+` and lets the browser ignore an unknown name.
        _ => return Some((0, 0, 0)),
    })
}

fn hex_nibble(ch: char) -> Option<u8> {
    Some(match ch {
        '0'..='9' => ch as u8 - b'0',
        'a'..='f' => ch as u8 - b'a' + 10,
        'A'..='F' => ch as u8 - b'A' + 10,
        _ => return None,
    })
}

fn katex_named_color(name: &str) -> Option<(u8, u8, u8)> {
    Some(match name {
        "blue" => (0x64, 0x95, 0xed),
        "orange" => (0xff, 0xa5, 0x00),
        "pink" => (0xff, 0x00, 0xaf),
        "red" => (0xdf, 0x00, 0x30),
        "green" => (0x28, 0xae, 0x7b),
        "gray" => (0x80, 0x80, 0x80),
        "purple" => (0x9d, 0x38, 0xbd),
        "blueA" => (0xcc, 0xfa, 0xff),
        "blueB" => (0x80, 0xf6, 0xff),
        "blueC" => (0x63, 0xd9, 0xea),
        "blueD" => (0x11, 0xac, 0xcd),
        "blueE" => (0x0c, 0x7f, 0x99),
        "tealA" => (0x94, 0xff, 0xf5),
        "tealB" => (0x26, 0xed, 0xd5),
        "tealC" => (0x01, 0xd1, 0xc1),
        "tealD" => (0x01, 0xa9, 0x95),
        "tealE" => (0x20, 0x81, 0x70),
        "greenA" => (0xb6, 0xff, 0xb0),
        "greenB" => (0x8a, 0xf2, 0x81),
        "greenC" => (0x74, 0xcf, 0x70),
        "greenD" => (0x1f, 0xab, 0x54),
        "greenE" => (0x0d, 0x92, 0x3f),
        "goldA" => (0xff, 0xd0, 0xa9),
        "goldB" => (0xff, 0xbb, 0x71),
        "goldC" => (0xff, 0x9c, 0x39),
        "goldD" => (0xe0, 0x7d, 0x10),
        "goldE" => (0xa7, 0x5a, 0x05),
        "redA" => (0xfc, 0xa9, 0xa9),
        "redB" => (0xff, 0x84, 0x82),
        "redC" => (0xf9, 0x68, 0x5d),
        "redD" => (0xe8, 0x4d, 0x39),
        "redE" => (0xbc, 0x26, 0x12),
        "maroonA" => (0xff, 0xbd, 0xe0),
        "maroonB" => (0xff, 0x92, 0xc6),
        "maroonC" => (0xed, 0x5f, 0xa6),
        "maroonD" => (0xca, 0x33, 0x7c),
        "maroonE" => (0x9e, 0x03, 0x4e),
        "purpleA" => (0xdd, 0xd7, 0xff),
        "purpleB" => (0xc6, 0xb9, 0xfc),
        "purpleC" => (0xaa, 0x87, 0xff),
        "purpleD" => (0x78, 0x54, 0xab),
        "purpleE" => (0x54, 0x3b, 0x78),
        "mintA" => (0xf5, 0xf9, 0xe8),
        "mintB" => (0xed, 0xf2, 0xdf),
        "mintC" => (0xe0, 0xe5, 0xcc),
        "grayA" => (0xf6, 0xf7, 0xf7),
        "grayB" => (0xf0, 0xf1, 0xf2),
        "grayC" => (0xe3, 0xe5, 0xe6),
        "grayD" => (0xd6, 0xd8, 0xda),
        "grayE" => (0xba, 0xbe, 0xc2),
        "grayF" => (0x88, 0x8d, 0x93),
        "grayG" => (0x62, 0x65, 0x69),
        "grayH" => (0x3b, 0x3e, 0x40),
        "grayI" => (0x21, 0x24, 0x2c),
        "kaBlue" => (0x31, 0x44, 0x53),
        "kaGreen" => (0x71, 0xb3, 0x07),
        _ => return None,
    })
}
