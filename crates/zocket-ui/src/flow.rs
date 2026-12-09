//! Message runs for the 0.74.3 mention chips and emojione images.
//!
//! Plain messages stay on `markdown::to_styled` so their line breaks do not
//! move. A message is laid out here only when it has a mention chip or an
//! emoji. Mention boundaries follow `packages/rocketchat-mentions` (`@user`
//! after the start of a line or whitespace, and only when the user is in
//! `message.mentions`; `@all` and `@here` always). Emoji shortcodes and
//! unicode sequences follow emojione, including the "emoji only" 44px size.
//! Custom emoji from `listEmojiCustom` use the same image size; an alias
//! draws the canonical image.

use crate::emoji;
use crate::markdown::{self, Mentions};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Text,
    Emoji,
    Mention,
    Break,
    Math,
}

#[derive(Clone)]
struct Span {
    kind: Kind,
    text: String,
    mention: &'static str,
    bold: bool,
    italic: bool,
    strike: bool,
    code: bool,
    link: Option<String>,
    col: u8,
    row: u8,
    big: bool,
    /// Canonical custom emoji name. Empty for an atlas glyph.
    custom: String,
    /// `highlight-words`: this run is a highlight word.
    highlight: bool,
    math: Option<crate::katex::Scene>,
}

impl Span {
    fn text(text: String, mode: Mode) -> Self {
        Self {
            kind: Kind::Text,
            text,
            mention: "",
            bold: mode.bold,
            italic: mode.italic,
            strike: mode.strike,
            code: mode.code,
            link: mode.link.clone(),
            col: 0,
            row: 0,
            big: false,
            custom: String::new(),
            highlight: false,
            math: None,
        }
    }

    fn custom(name: String) -> Self {
        let mut span = Self::emoji(0, 0);
        span.custom = name;
        span
    }

    fn emoji(col: u8, row: u8) -> Self {
        Self {
            kind: Kind::Emoji,
            text: String::new(),
            mention: "",
            bold: false,
            italic: false,
            strike: false,
            code: false,
            link: None,
            col,
            row,
            big: false,
            custom: String::new(),
            highlight: false,
            math: None,
        }
    }

    fn mention(label: String, kind: &'static str) -> Self {
        Self {
            kind: Kind::Mention,
            text: label,
            mention: kind,
            bold: true,
            italic: false,
            strike: false,
            code: false,
            link: None,
            col: 0,
            row: 0,
            big: false,
            custom: String::new(),
            highlight: false,
            math: None,
        }
    }

    fn brk() -> Self {
        Self {
            kind: Kind::Break,
            text: String::new(),
            mention: "",
            bold: false,
            italic: false,
            strike: false,
            code: false,
            link: None,
            col: 0,
            row: 0,
            big: false,
            custom: String::new(),
            highlight: false,
            math: None,
        }
    }

    fn math(scene: crate::katex::Scene) -> Self {
        let mut span = Self::brk();
        span.kind = Kind::Math;
        span.math = Some(scene);
        span
    }
}

#[derive(Clone)]
struct Mode {
    bold: bool,
    italic: bool,
    strike: bool,
    code: bool,
    mentions: bool,
    emoji: bool,
    link: Option<String>,
}

impl Mode {
    fn normal() -> Self {
        Self {
            bold: false,
            italic: false,
            strike: false,
            code: false,
            mentions: true,
            emoji: true,
            link: None,
        }
    }
}

pub struct Piece {
    pub kind: &'static str,
    pub text: String,
    pub mention: &'static str,
    pub col: i32,
    pub row: i32,
    pub big: bool,
    /// Canonical custom emoji name. Empty for an atlas glyph.
    pub custom: String,
    /// Width of leading spaces. Styled text trims them, so the gap is reserved here.
    pub indent: f32,
    /// Width of trailing spaces, reserved after the run for the same reason.
    pub trail: f32,
    /// `span.highlight-text` background.
    pub highlight: bool,
    pub math: Option<crate::katex::Scene>,
    /// Baseline alignment inside the line box.
    pub shift: f32,
}

pub struct Line {
    pub pieces: Vec<Piece>,
    pub big: bool,
    /// Top of this line inside the message body, in logical pixels.
    pub y: f32,
    /// Reserved line box. The next line starts at `y + h`.
    pub h: f32,
    /// Display math is centered in the column.
    pub center: bool,
}

/// Body line box. The chip is 18px tall and sits 3px from the top of the line
/// (`room.slint`), so the box is taller than the pill and the next line cannot
/// start on it. An emoji-only line keeps the 44px image plus padding.
pub const TEXT_LINE: f32 = 24.0;
pub const EMOJI_LINE: f32 = 48.0;

pub fn height(lines: &[Line]) -> f32 {
    lines.last().map(|line| line.y + line.h).unwrap_or(0.0)
}

/// `None` when the message has no chip and no emoji, so the caller keeps the
/// single `StyledText` path.
pub fn layout(text: &str, mentions: &Mentions, width: f32) -> Option<Vec<Line>> {
    layout_with(text, mentions, width, &[])
}

/// A message that contains a typeset math scene. Display math is centered.
/// Block errors stretch to `width`.
pub fn layout_math(
    marked: &str,
    scenes: &[crate::katex::Scene],
    mentions: &Mentions,
    width: f32,
    highlights: &[String],
) -> Vec<Line> {
    let width = width.max(40.0);
    let scenes: Vec<crate::katex::Scene> =
        scenes.iter().map(|scene| fit_error(scene, width)).collect();
    let mut spans = parse_message(marked, mentions, &scenes);
    mark_highlights(&mut spans, highlights);
    place(wrap(&spans, width))
}

fn fit_error(scene: &crate::katex::Scene, column: f32) -> crate::katex::Scene {
    let mut scene = scene.clone();
    if !scene.fill_width {
        return scene;
    }
    let inner = (column - scene.pad_x * 2.0 - 2.0).max(40.0);
    let text_w = scene
        .error_text
        .chars()
        .map(|ch| if (ch as u32) > 0xFF { 14.0 } else { 7.8 })
        .sum::<f32>();
    let lines = (text_w / inner).ceil().max(1.0);
    scene.width = column.max(inner + scene.pad_x * 2.0 + 2.0);
    scene.height = lines * 18.0 + scene.pad_y * 2.0 + 2.0;
    scene.ascent = scene.height * 0.72;
    if let Some(rule) = scene.rules.first_mut() {
        rule.w = scene.width;
        rule.h = scene.height;
    }
    scene
}

/// [`layout`], and highlight words from `rocketchat-highlight-words`.
/// A plain message is laid out here when a highlight matches, so the word can
/// take the selection background. Link runs are left alone: the helper puts a
/// word inside an `http(s)` URL back.
pub fn layout_with(
    text: &str,
    mentions: &Mentions,
    width: f32,
    highlights: &[String],
) -> Option<Vec<Line>> {
    let mut spans = parse_message(text, mentions, &[]);
    mark_highlights(&mut spans, highlights);
    let marked = spans.iter().any(|span| span.highlight);
    if !marked
        && !spans
            .iter()
            .any(|span| span.kind != Kind::Text && span.kind != Kind::Break)
    {
        return None;
    }
    let emoji_only = spans.iter().all(|span| match span.kind {
        Kind::Emoji => true,
        Kind::Break => true,
        Kind::Text => span.text.trim().is_empty(),
        Kind::Mention | Kind::Math => false,
    }) && spans.iter().any(|span| span.kind == Kind::Emoji);
    if emoji_only {
        for span in &mut spans {
            if span.kind == Kind::Emoji {
                span.big = true;
            }
        }
    }
    Some(place(wrap(&spans, width.max(40.0))))
}

fn mark_highlights(spans: &mut Vec<Span>, words: &[String]) {
    if words.is_empty() {
        return;
    }
    let mut out = Vec::with_capacity(spans.len());
    for span in spans.drain(..) {
        if span.kind != Kind::Text || span.link.is_some() {
            out.push(span);
            continue;
        }
        let parts = zocket_protocol::highlight_parts(&span.text, words);
        if parts.len() == 1 && !parts[0].1 {
            out.push(span);
            continue;
        }
        for (text, on) in parts {
            if text.is_empty() {
                continue;
            }
            let mut piece = span.clone();
            piece.text = text;
            piece.highlight = on;
            out.push(piece);
        }
    }
    *spans = out;
}

fn place(mut lines: Vec<Line>) -> Vec<Line> {
    let mut y = 0.0;
    for line in &mut lines {
        if line.big {
            line.h = EMOJI_LINE;
            for piece in &mut line.pieces {
                piece.shift = 0.0;
            }
        } else {
            let math_only =
                !line.pieces.is_empty() && line.pieces.iter().all(|piece| piece.math.is_some());
            let text_ascent = 15.0_f32;
            let text_depth = 9.0_f32;
            let mut ascent = if math_only { 0.0_f32 } else { text_ascent };
            let mut depth = if math_only { 0.0_f32 } else { text_depth };
            for piece in &line.pieces {
                if let Some(scene) = &piece.math {
                    ascent = ascent.max(scene.ascent);
                    depth = depth.max((scene.height - scene.ascent).max(0.0_f32));
                }
            }
            if math_only {
                ascent = ascent.max(1.0_f32);
            }
            line.h = if math_only {
                (ascent + depth).max(1.0_f32)
            } else {
                (ascent + depth).max(TEXT_LINE)
            };
            for piece in &mut line.pieces {
                piece.shift = if let Some(scene) = &piece.math {
                    ascent - scene.ascent
                } else {
                    ascent - text_ascent
                };
            }
        }
        line.y = y;
        y += line.h;
    }
    lines
}

fn parse_message(text: &str, mentions: &Mentions, maths: &[crate::katex::Scene]) -> Vec<Span> {
    let mut out = Vec::new();
    let mut in_block = false;
    for (index, line) in text.split('\n').enumerate() {
        if index > 0 {
            out.push(Span::brk());
        }
        if line.trim_start().starts_with("```") {
            in_block = !in_block;
            let rest = line.trim_start().trim_start_matches("```").trim();
            if !rest.is_empty() {
                let mut mode = Mode::normal();
                mode.code = true;
                mode.mentions = false;
                mode.emoji = false;
                out.push(Span::text(rest.to_string(), mode));
            }
            continue;
        }
        if in_block {
            if !line.is_empty() {
                let mut mode = Mode::normal();
                mode.code = true;
                mode.mentions = false;
                mode.emoji = false;
                out.push(Span::text(line.to_string(), mode));
            }
            continue;
        }
        let mut mode = Mode::normal();
        mode.emoji = mentions.emojis;
        out.extend(parse_line(line, mentions, &mode, maths));
    }
    out
}

fn parse_line(
    line: &str,
    mentions: &Mentions,
    mode: &Mode,
    maths: &[crate::katex::Scene],
) -> Vec<Span> {
    let chars: Vec<char> = line.chars().collect();
    let mut out = Vec::new();
    let mut plain = String::new();
    let mut i = 0;
    let flush = |plain: &mut String, out: &mut Vec<Span>| {
        if !plain.is_empty() {
            out.push(Span::text(std::mem::take(plain), mode.clone()));
        }
    };
    while i < chars.len() {
        let c = chars[i];
        if c == '\u{E000}' {
            if let Some(end) = chars[i + 1..].iter().position(|ch| *ch == '\u{E001}') {
                let digits: String = chars[i + 1..i + 1 + end].iter().collect();
                if let Ok(index) = digits.parse::<usize>() {
                    if let Some(scene) = maths.get(index) {
                        flush(&mut plain, &mut out);
                        out.push(Span::math(scene.clone()));
                        i += end + 2;
                        continue;
                    }
                }
            }
        }
        let rest: String = chars[i..].iter().collect();
        let boundary = i == 0 || !chars[i - 1].is_alphanumeric();
        if c == '`' && !mode.code {
            if let Some(end) = chars[i + 1..].iter().position(|ch| *ch == '`') {
                let code: String = chars[i + 1..i + 1 + end].iter().collect();
                if !code.is_empty() {
                    flush(&mut plain, &mut out);
                    let mut inner = mode.clone();
                    inner.code = true;
                    inner.mentions = false;
                    inner.emoji = false;
                    out.push(Span::text(code, inner));
                    i += end + 2;
                    continue;
                }
            }
        }
        if (c == '*' || c == '_' || c == '~') && boundary && !mode.code {
            if let Some(end) = chars[i + 1..].iter().position(|ch| *ch == c) {
                let inner: String = chars[i + 1..i + 1 + end].iter().collect();
                let after_ok = chars
                    .get(i + 2 + end)
                    .map(|next| !next.is_alphanumeric())
                    .unwrap_or(true);
                if !inner.trim().is_empty()
                    && !inner.starts_with(' ')
                    && !inner.ends_with(' ')
                    && after_ok
                {
                    flush(&mut plain, &mut out);
                    let mut inner_mode = mode.clone();
                    inner_mode.mentions = false;
                    match c {
                        '*' => inner_mode.bold = true,
                        '_' => inner_mode.italic = true,
                        _ => inner_mode.strike = true,
                    }
                    out.extend(parse_line(&inner, mentions, &inner_mode, maths));
                    i += end + 2;
                    continue;
                }
            }
        }
        if c == '[' && !mode.code {
            if let Some(close) = rest.find("](") {
                if let Some(end) = rest[close..].find(')') {
                    let label = &rest[1..close];
                    let url = &rest[close + 2..close + end];
                    if url.starts_with("http") {
                        flush(&mut plain, &mut out);
                        let mut inner_mode = mode.clone();
                        inner_mode.mentions = false;
                        inner_mode.link = Some(url.to_string());
                        out.extend(parse_line(label, mentions, &inner_mode, maths));
                        i += rest[..close + end + 1].chars().count();
                        continue;
                    }
                }
            }
        }
        if c == '<' && (rest.starts_with("<http://") || rest.starts_with("<https://")) {
            if let Some(end) = rest.find('>') {
                let inner = &rest[1..end];
                let (url, label) = inner.split_once('|').unwrap_or((inner, inner));
                flush(&mut plain, &mut out);
                let mut linked = mode.clone();
                linked.mentions = false;
                linked.emoji = false;
                linked.link = Some(url.to_string());
                out.push(Span::text(label.to_string(), linked));
                i += rest[..end + 1].chars().count();
                continue;
            }
        }
        if boundary && (rest.starts_with("http://") || rest.starts_with("https://")) {
            let url: String = rest.chars().take_while(|ch| !ch.is_whitespace()).collect();
            flush(&mut plain, &mut out);
            let mut linked = mode.clone();
            linked.mentions = false;
            linked.emoji = false;
            linked.link = Some(url.clone());
            out.push(Span::text(url.clone(), linked));
            i += url.chars().count();
            continue;
        }
        if c == '@' && mode.mentions && boundary {
            if let Some((span, len)) = mention_at(&chars, i, mentions) {
                flush(&mut plain, &mut out);
                out.push(span);
                i += len;
                continue;
            }
        }
        if c == '#' && mode.mentions && boundary {
            if let Some((span, len)) = channel_at(&chars, i, mentions) {
                flush(&mut plain, &mut out);
                out.push(span);
                i += len;
                continue;
            }
        }
        if c == ':' && mode.emoji {
            if let Some(end) = chars[i + 1..].iter().position(|ch| *ch == ':') {
                let name: String = chars[i + 1..i + 1 + end].iter().collect();
                // Custom names may be any language. `shortcode` only matches an
                // atlas glyph or a name returned by `listEmojiCustom`.
                if let Some(found) = emoji::shortcode(&name) {
                    flush(&mut plain, &mut out);
                    out.push(match found {
                        emoji::Shortcode::Standard { col, row } => Span::emoji(col, row),
                        emoji::Shortcode::Custom { name } => Span::custom(name),
                    });
                    i += end + 2;
                    continue;
                }
            }
        }
        if mode.emoji {
            if let Some((bytes, col, row)) = emoji::match_unicode(&rest) {
                if !rest[..bytes].is_ascii() {
                    flush(&mut plain, &mut out);
                    out.push(Span::emoji(col, row));
                    i += rest[..bytes].chars().count();
                    continue;
                }
            }
        }
        plain.push(c);
        i += 1;
    }
    flush(&mut plain, &mut out);
    out
}

fn mention_at(chars: &[char], i: usize, mentions: &Mentions) -> Option<(Span, usize)> {
    let name = read_name(chars, i + 1, mentions);
    if name.is_empty() {
        return None;
    }
    let len = 1 + name.chars().count();
    if name == "all" || name == "here" {
        return Some((Span::mention(format!("@{name}"), "all"), len));
    }
    let known = mentions.names.iter().find(|(user, _)| user == &name)?;
    let label = match known {
        (_, real) if mentions.use_real_name && !real.is_empty() => real.clone(),
        _ => format!("@{name}"),
    };
    let kind = if name == mentions.me { "me" } else { "user" };
    Some((Span::mention(label, kind), len))
}

fn channel_at(chars: &[char], i: usize, mentions: &Mentions) -> Option<(Span, usize)> {
    let name = read_name(chars, i + 1, mentions);
    if name.is_empty() || !mentions.channels.iter().any(|channel| channel == &name) {
        return None;
    }
    let len = 1 + name.chars().count();
    Some((Span::mention(format!("#{name}"), "user"), len))
}

fn read_name(chars: &[char], start: usize, mentions: &Mentions) -> String {
    let class = NameClass::parse(mentions.pattern);
    chars[start..]
        .iter()
        .take_while(|ch| class.allows(**ch))
        .collect()
}

struct NameClass {
    ascii: [bool; 128],
    ranges: Vec<(u32, u32)>,
}

impl NameClass {
    fn parse(pattern: &str) -> Self {
        let mut class = Self {
            ascii: [false; 128],
            ranges: Vec::new(),
        };
        let inner = pattern
            .trim()
            .trim_start_matches('[')
            .trim_end_matches('+')
            .trim_end_matches(']');
        let chars: Vec<char> = inner.chars().collect();
        let mut i = 0;
        let mut pending: Option<char> = None;
        while i < chars.len() {
            let ch = chars[i];
            if ch == '-' && pending.is_some() && i + 1 < chars.len() {
                let start = pending.take().unwrap();
                let end = chars[i + 1];
                class.add_range(start, end);
                i += 2;
                continue;
            }
            if let Some(prev) = pending.take() {
                class.add(prev);
            }
            pending = Some(ch);
            i += 1;
        }
        if let Some(prev) = pending {
            class.add(prev);
        }
        if !class.ascii.iter().any(|on| *on) && class.ranges.is_empty() {
            return Self::parse("[0-9a-zA-Z-_.]+");
        }
        class
    }

    fn add(&mut self, ch: char) {
        let code = ch as u32;
        if code < 128 {
            self.ascii[code as usize] = true;
        } else {
            self.ranges.push((code, code));
        }
    }

    fn add_range(&mut self, start: char, end: char) {
        let (a, b) = (start as u32, end as u32);
        let (a, b) = if a <= b { (a, b) } else { (b, a) };
        if b < 128 {
            for code in a..=b {
                self.ascii[code as usize] = true;
            }
        } else {
            self.ranges.push((a, b));
        }
    }

    fn allows(&self, ch: char) -> bool {
        let code = ch as u32;
        if code < 128 {
            return self.ascii[code as usize];
        }
        self.ranges.iter().any(|(a, b)| code >= *a && code <= *b)
    }
}

fn wrap(spans: &[Span], width: f32) -> Vec<Line> {
    let mut lines = Vec::new();
    let mut chunk = Vec::new();
    for span in spans {
        if span.kind == Kind::Break {
            lines.extend(wrap_chunk(&chunk, width));
            chunk.clear();
        } else {
            chunk.push(span.clone());
        }
    }
    if !chunk.is_empty() || lines.is_empty() {
        lines.extend(wrap_chunk(&chunk, width));
    }
    lines
}

fn wrap_chunk(spans: &[Span], width: f32) -> Vec<Line> {
    let mut atoms = Vec::new();
    for span in spans {
        atoms.extend(split_atom(span, width));
    }
    let mut lines: Vec<Vec<Span>> = Vec::new();
    let mut line: Vec<Span> = Vec::new();
    let mut used = 0.0;
    for mut atom in atoms {
        let mut size = measure(&atom);
        if line.is_empty() {
            if atom.kind == Kind::Text {
                let trimmed = atom.text.trim_start().to_string();
                if trimmed.len() != atom.text.len() {
                    atom.text = trimmed;
                    size = measure(&atom);
                }
            }
            if atom.text.is_empty() && atom.kind == Kind::Text {
                continue;
            }
        }
        if used > 0.0 && used + size > width {
            lines.push(std::mem::take(&mut line));
            used = 0.0;
            if atom.kind == Kind::Text {
                let trimmed = atom.text.trim_start().to_string();
                if trimmed.len() != atom.text.len() {
                    atom.text = trimmed;
                    size = measure(&atom);
                }
            }
            if atom.text.is_empty() && atom.kind == Kind::Text {
                continue;
            }
        }
        used += size;
        line.push(atom);
    }
    if !line.is_empty() {
        lines.push(line);
    }
    if lines.is_empty() {
        lines.push(Vec::new());
    }
    lines.into_iter().map(|spans| finish_line(&spans)).collect()
}

fn split_atom(span: &Span, width: f32) -> Vec<Span> {
    if span.kind != Kind::Text {
        return vec![span.clone()];
    }
    let mut atoms = Vec::new();
    let mut word = String::new();
    let flush_word = |word: &mut String, atoms: &mut Vec<Span>| {
        if word.is_empty() {
            return;
        }
        let mut piece = span.clone();
        piece.text = std::mem::take(word);
        atoms.push(piece);
    };
    for ch in span.text.chars() {
        if is_wide(ch) {
            flush_word(&mut word, &mut atoms);
            let mut piece = span.clone();
            piece.text = ch.to_string();
            atoms.push(piece);
            continue;
        }
        word.push(ch);
        if ch.is_whitespace() {
            flush_word(&mut word, &mut atoms);
        }
    }
    flush_word(&mut word, &mut atoms);
    let mut out = Vec::new();
    for atom in atoms {
        if measure(&atom) <= width || atom.text.chars().count() <= 1 {
            out.push(atom);
            continue;
        }
        let mut buf = String::new();
        for ch in atom.text.chars() {
            buf.push(ch);
            let mut probe = atom.clone();
            probe.text = buf.clone();
            if measure(&probe) > width && buf.chars().count() > 1 {
                buf.pop();
                let mut piece = atom.clone();
                piece.text = std::mem::take(&mut buf);
                out.push(piece);
                buf.push(ch);
            }
        }
        if !buf.is_empty() {
            let mut piece = atom.clone();
            piece.text = buf;
            out.push(piece);
        }
    }
    out
}

fn finish_line(spans: &[Span]) -> Line {
    let mut pieces = Vec::new();
    let big = spans.iter().any(|span| span.big);
    // A space atom is its own span. Carry it onto the next run so the gap
    // sits on the word, not on an empty piece.
    let mut carry = 0.0;
    for span in spans {
        let (shown, indent, trail) = edges(span);
        let indent = indent + carry;
        carry = 0.0;
        if span.kind == Kind::Text && shown.is_empty() {
            carry = indent + trail;
            continue;
        }
        let margin = span
            .math
            .as_ref()
            .map(|scene| scene.margin_x)
            .unwrap_or(0.0);
        pieces.push(Piece {
            kind: match span.kind {
                Kind::Emoji => "emoji",
                Kind::Mention => "mention",
                Kind::Math => "math",
                _ => "text",
            },
            text: match span.kind {
                Kind::Text => styled(&shown, span),
                _ => span.text.clone(),
            },
            mention: span.mention,
            col: i32::from(span.col),
            row: i32::from(span.row),
            big: span.big,
            custom: span.custom.clone(),
            indent: indent + margin,
            trail: trail + margin,
            highlight: span.highlight,
            math: span.math.clone(),
            shift: 0.0,
        });
    }
    if carry > 0.0 {
        if let Some(last) = pieces.last_mut() {
            last.trail += carry;
        }
    }
    Line {
        pieces,
        big,
        y: 0.0,
        h: 0.0,
        center: spans
            .iter()
            .any(|span| span.math.as_ref().is_some_and(|scene| scene.display)),
    }
}

/// Leading and trailing spaces stay in the wrap width, but markdown trims them
/// off a run. `indent` and `trail` are that trimmed width.
fn edges(span: &Span) -> (String, f32, f32) {
    if span.kind != Kind::Text {
        return (span.text.clone(), 0.0, 0.0);
    }
    let chars: Vec<char> = span.text.chars().collect();
    let lead = chars.iter().take_while(|ch| **ch == ' ').count();
    let mut trail = chars.iter().rev().take_while(|ch| **ch == ' ').count();
    if lead + trail >= chars.len() {
        trail = 0;
    }
    let end = chars.len() - trail;
    let shown: String = chars[lead..end].iter().collect();
    let lead_text: String = chars[..lead].iter().collect();
    let trail_text: String = chars[end..].iter().collect();
    (
        shown,
        text_width(&lead_text, span.bold, span.code),
        text_width(&trail_text, span.bold, span.code),
    )
}

fn styled(text: &str, span: &Span) -> String {
    if span.code {
        return format!("`{}`", text.replace('`', "'"));
    }
    let mut body = markdown::escape(text);
    if span.strike {
        body = format!("~~{body}~~");
    }
    if span.italic {
        body = format!("*{body}*");
    }
    if span.bold {
        body = format!("**{body}**");
    }
    if let Some(url) = &span.link {
        body = format!("[{body}]({})", url.replace(')', "%29"));
    }
    body
}

fn measure(span: &Span) -> f32 {
    match span.kind {
        Kind::Emoji if span.big => 48.2,
        Kind::Emoji => 26.2,
        // The chip is the bold label plus 8px of padding. The extra 4px is slack
        // so a face slightly wider than the Segoe table wraps the next word
        // before that word is drawn on top of the pill.
        Kind::Mention => text_width(&span.text, true, false) + 12.0,
        Kind::Text => text_width(&span.text, span.bold, span.code),
        Kind::Break => 0.0,
        Kind::Math => span
            .math
            .as_ref()
            .map(|scene| scene.width + scene.margin_x * 2.0)
            .unwrap_or(0.0),
    }
}

fn text_width(text: &str, bold: bool, code: bool) -> f32 {
    text.chars()
        .map(|ch| {
            if is_wide(ch) {
                14.0
            } else if code {
                8.4
            } else {
                ascii_width(ch, bold) + 0.25
            }
        })
        .sum()
}

fn is_wide(ch: char) -> bool {
    let code = ch as u32;
    (0x1100..=0x115F).contains(&code)
        || (0x2E80..=0xA4CF).contains(&code)
        || (0xAC00..=0xD7A3).contains(&code)
        || (0xF900..=0xFAFF).contains(&code)
        || (0xFE10..=0xFE6F).contains(&code)
        || (0xFF01..=0xFF60).contains(&code)
        || (0xFFE0..=0xFFE6).contains(&code)
}

fn ascii_width(ch: char, bold: bool) -> f32 {
    let code = ch as usize;
    if code >= 128 {
        return 8.0;
    }
    let table = if bold { BOLD } else { REGULAR };
    f32::from(table[code]) / 100.0
}

// Segoe UI 14px advances, in hundredths of a pixel (Selawik is metric-compatible
// and is what fontconfig serves for Segoe UI here). Wide characters stay one em
// (14px), which is the advance Meiryo UI and Noto Sans CJK JP use at this size.
// 0..31 and DEL are zero.
const REGULAR: [u16; 128] = [
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    383, 398, 549, 827, 755, 1146, 1120, 322, 422, 422, 584, 958, 304, 560, 304, 546, 755, 755,
    755, 755, 755, 755, 755, 755, 755, 755, 304, 304, 958, 958, 958, 628, 1337, 903, 803, 867, 982,
    708, 684, 960, 994, 373, 500, 812, 659, 1257, 1047, 1055, 784, 1055, 837, 744, 733, 962, 870,
    1308, 826, 774, 798, 422, 530, 422, 958, 581, 375, 712, 823, 647, 824, 732, 438, 824, 792, 339,
    339, 696, 339, 1206, 792, 820, 823, 824, 487, 594, 474, 792, 671, 1012, 643, 677, 633, 422,
    335, 422, 958, 0,
];

const BOLD: [u16; 128] = [
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    386, 458, 690, 829, 805, 1214, 1189, 410, 517, 517, 637, 990, 379, 566, 379, 621, 805, 805,
    805, 805, 805, 805, 805, 805, 805, 805, 379, 379, 990, 990, 990, 613, 1336, 984, 898, 874,
    1032, 745, 728, 995, 1073, 444, 623, 908, 716, 1340, 1106, 1062, 860, 1062, 914, 785, 820,
    1012, 934, 1407, 917, 850, 850, 517, 610, 517, 990, 581, 440, 753, 868, 672, 867, 757, 537,
    867, 843, 398, 398, 783, 398, 1282, 847, 856, 868, 867, 557, 616, 545, 847, 759, 1116, 773,
    753, 671, 517, 457, 517, 990, 0,
];

#[cfg(test)]
mod tests {
    use super::{layout, layout_with};
    use crate::markdown::Mentions;

    fn mentions(names: &[(String, String)], real: bool) -> Mentions<'_> {
        Mentions {
            me: "admin",
            names,
            channels: &[],
            use_real_name: real,
            pattern: "[0-9a-zA-Z-_.]+",
            emojis: true,
            at_mentions: true,
        }
    }

    #[test]
    fn plain_text_stays_on_the_styled_path() {
        assert!(layout("太字ではない", &mentions(&[], false), 400.0).is_none());
    }

    #[test]
    fn own_mention_is_a_chip_with_the_real_name() {
        let names = [("admin".to_string(), "Local Admin".to_string())];
        let lines = layout("@admin レビュー", &mentions(&names, true), 800.0).unwrap();
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].pieces[0].kind, "mention");
        assert_eq!(lines[0].pieces[0].mention, "me");
        assert_eq!(lines[0].pieces[0].text, "Local Admin");
        assert!(lines[0].pieces.iter().any(|piece| piece.kind == "text"));
    }

    #[test]
    fn all_and_here_use_the_group_color() {
        let lines = layout("hey @all and @here", &mentions(&[], false), 800.0).unwrap();
        let kinds: Vec<_> = lines[0]
            .pieces
            .iter()
            .filter(|piece| piece.kind == "mention")
            .map(|piece| (piece.text.as_str(), piece.mention))
            .collect();
        assert_eq!(kinds, vec![("@all", "all"), ("@here", "all")]);
    }

    #[test]
    fn unknown_mention_stays_text() {
        assert!(layout("ping @nobody", &mentions(&[], false), 400.0).is_none());
    }

    #[test]
    fn shortcode_and_emoji_only_size() {
        let mixed = layout(":tada: done", &mentions(&[], false), 400.0).unwrap();
        assert_eq!(mixed[0].pieces[0].kind, "emoji");
        assert!(!mixed[0].pieces[0].big);
        let only = layout(":tada:", &mentions(&[], false), 400.0).unwrap();
        assert!(only[0].pieces[0].big);
        assert!(only[0].big);
    }

    #[test]
    fn japanese_wraps_on_the_column() {
        let names = [("admin".to_string(), "Local Admin".to_string())];
        let text = format!("@admin {}", "あ".repeat(40));
        let lines = layout(&text, &mentions(&names, true), 140.0).unwrap();
        assert!(lines.len() > 1);
    }

    #[test]
    fn mention_inside_bold_is_not_a_chip() {
        let names = [("admin".to_string(), "Local Admin".to_string())];
        assert!(layout("*@admin*", &mentions(&names, true), 400.0).is_none());
    }

    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            let _ = crate::emoji::set_custom(Vec::new());
        }
    }

    #[test]
    fn custom_shortcode_and_alias_share_one_image() {
        let _reset = Reset;
        crate::emoji::set_custom(vec![zocket_protocol::CustomEmoji {
            name: "party_parrot".into(),
            aliases: vec!["parrot".into()],
            extension: "gif".into(),
        }]);
        let lines = layout(":party_parrot: :parrot: done", &mentions(&[], false), 800.0).unwrap();
        let shown: Vec<_> = lines[0]
            .pieces
            .iter()
            .filter(|piece| piece.kind == "emoji")
            .collect();
        assert_eq!(shown.len(), 2);
        assert_eq!(shown[0].custom, "party_parrot");
        assert!(!shown[0].big);
        assert_eq!(shown[1].custom, "party_parrot");
        let only = layout(":parrot:", &mentions(&[], false), 400.0).unwrap();
        assert!(only[0].big);
        assert!(layout(":not-a-custom:", &mentions(&[], false), 400.0).is_none());
    }

    #[test]
    fn japanese_custom_emoji_stays_inline() {
        let _reset = Reset;
        crate::emoji::set_custom(vec![zocket_protocol::CustomEmoji {
            name: "にこ".into(),
            aliases: vec![],
            extension: "png".into(),
        }]);
        let lines = layout("こんにちは :にこ: です", &mentions(&[], false), 800.0).unwrap();
        assert_eq!(lines.len(), 1);
        let emoji = lines[0]
            .pieces
            .iter()
            .find(|piece| piece.kind == "emoji")
            .expect("custom emoji");
        assert_eq!(emoji.custom, "にこ");
        assert!(lines[0].pieces.iter().any(|piece| piece.kind == "text"));
    }

    fn stacked(lines: &[super::Line]) {
        let mut y = 0.0;
        for line in lines {
            assert!(
                (line.y - y).abs() < 0.01,
                "line box y {} overlaps the previous bottom {y}",
                line.y
            );
            assert!(line.h >= super::TEXT_LINE - 0.01);
            y += line.h;
        }
        assert!((super::height(lines) - y).abs() < 0.01);
    }

    #[test]
    fn all_stays_inline_and_the_next_line_starts_below_the_chip() {
        let text = format!("@all {}", "word ".repeat(40));
        let lines = layout(&text, &mentions(&[], false), 180.0).unwrap();
        assert!(lines.len() > 1);
        assert_eq!(lines[0].pieces[0].kind, "mention");
        assert_eq!(lines[0].pieces[0].text, "@all");
        assert_eq!(lines[0].pieces[0].mention, "all");
        assert!(lines[0].pieces.len() > 1, "the chip shares the first line");
        stacked(&lines);
    }

    #[test]
    fn leading_user_chip_does_not_share_its_box_with_the_next_line() {
        let names = [("alice".to_string(), "Alice".to_string())];
        let text = format!("@alice {}", "next ".repeat(30));
        let lines = layout(&text, &mentions(&names, true), 160.0).unwrap();
        assert_eq!(lines[0].pieces[0].text, "Alice");
        assert_eq!(lines[0].pieces[0].mention, "user");
        assert!(lines.len() > 1);
        assert!((lines[1].y - (lines[0].y + lines[0].h)).abs() < 0.01);
        stacked(&lines);
    }

    #[test]
    fn narrow_column_wraps_the_chip_as_a_unit() {
        let names = [("alice".to_string(), "Alice".to_string())];
        let lines = layout("@alice hello", &mentions(&names, true), 60.0).unwrap();
        assert_eq!(lines[0].pieces[0].kind, "mention");
        assert!(lines[0]
            .pieces
            .iter()
            .all(|piece| !piece.text.contains("hello")));
        assert!(lines
            .iter()
            .skip(1)
            .any(|line| { line.pieces.iter().any(|piece| piece.text.contains("hello")) }));
        stacked(&lines);
    }

    #[test]
    fn text_after_a_chip_stays_on_the_same_line_with_a_gap() {
        let lines = layout("@all さん", &mentions(&[], false), 400.0).unwrap();
        assert_eq!(lines.len(), 1, "the word fits beside the chip");
        assert_eq!(lines[0].pieces[0].kind, "mention");
        assert_eq!(lines[0].pieces[0].text, "@all");
        let text = &lines[0].pieces[1];
        assert_eq!(text.kind, "text");
        assert!(
            text.indent >= 3.0,
            "the space after the chip was dropped ({})",
            text.indent
        );
        assert!(text.text.contains('さ'), "{}", text.text);
        stacked(&lines);
    }

    #[test]
    fn a_chip_in_the_middle_of_a_sentence_keeps_both_spaces() {
        let names = [("alice".to_string(), "Alice".to_string())];
        let lines = layout("hi @alice さん", &mentions(&names, true), 400.0).unwrap();
        assert_eq!(lines.len(), 1);
        let mention = lines[0]
            .pieces
            .iter()
            .find(|piece| piece.kind == "mention")
            .expect("chip");
        assert_eq!(mention.text, "Alice");
        let before = lines[0]
            .pieces
            .iter()
            .find(|piece| piece.kind == "text" && piece.text.contains("hi"))
            .expect("before");
        assert!(
            before.trail >= 3.0,
            "space before the chip {}",
            before.trail
        );
        let after = lines[0]
            .pieces
            .iter()
            .find(|piece| piece.kind == "text" && piece.text.contains('さ'))
            .expect("after");
        assert!(after.indent >= 3.0, "space after the chip {}", after.indent);
    }

    #[test]
    fn real_name_setting_chooses_the_chip_label() {
        let names = [("alice".to_string(), "Alice".to_string())];
        let shown = layout("@alice hi", &mentions(&names, false), 400.0).unwrap();
        assert_eq!(shown[0].pieces[0].text, "@alice");
        assert_eq!(shown[0].pieces[0].mention, "user");
        let real = layout("@alice hi", &mentions(&names, true), 400.0).unwrap();
        assert_eq!(real[0].pieces[0].text, "Alice");
    }

    #[test]
    fn a_highlight_word_is_its_own_run_and_a_url_is_not() {
        let words = vec!["foo".to_string()];
        let lines = layout_with(
            "here we go https://somedomain.com/here-some.foo/pulls more foo after",
            &mentions(&[], false),
            800.0,
            &words,
        )
        .expect("highlight");
        let marked: Vec<_> = lines
            .iter()
            .flat_map(|line| line.pieces.iter())
            .filter(|piece| piece.highlight)
            .map(|piece| piece.text.as_str())
            .collect();
        assert_eq!(marked, ["foo"]);
        assert!(layout("plain text", &mentions(&[], false), 400.0).is_none());
    }

    #[test]
    fn own_all_and_user_kinds_stay_distinct() {
        let names = [
            ("alice".to_string(), "Alice".to_string()),
            ("admin".to_string(), "Local Admin".to_string()),
        ];
        let lines = layout("@admin @alice @all @here", &mentions(&names, true), 800.0).unwrap();
        let kinds: Vec<_> = lines[0]
            .pieces
            .iter()
            .filter(|piece| piece.kind == "mention")
            .map(|piece| (piece.text.as_str(), piece.mention))
            .collect();
        assert_eq!(
            kinds,
            vec![
                ("Local Admin", "me"),
                ("Alice", "user"),
                ("@all", "all"),
                ("@here", "all"),
            ]
        );
        assert_eq!(lines.len(), 1);
        stacked(&lines);
    }
}
