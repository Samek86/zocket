//! Message runs for the 0.74.3 mention chips and emojione images.
//!
//! Every non-empty user message is laid out here, whether or not it has a
//! chip or an emoji. Channel, private group, direct, and thread rooms share
//! this path so a drag can cross text, emoji, mentions, and links. Mention
//! boundaries follow `packages/rocketchat-mentions` (`@user` after the start
//! of a line or whitespace, and only when the user is in `message.mentions`;
//! `@all` and `@here` always). Emoji shortcodes and unicode sequences follow
//! emojione, including the "emoji only" 44px size. Custom emoji from
//! `listEmojiCustom` use the same image size; an alias draws the canonical
//! image.

use std::collections::HashMap;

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
    code_block: bool,
    link: Option<String>,
    col: u8,
    row: u8,
    big: bool,
    /// Canonical custom emoji name. Empty for an atlas glyph.
    custom: String,
    /// `highlight-words`: this run is a highlight word.
    highlight: bool,
    color: &'static str,
    math: Option<crate::katex::Scene>,
    /// Clipboard text for this span. Text is the shown characters (no markdown
    /// markers). An emoji is the typed `:shortcode:` or the unicode sequence.
    /// A mention is `@user`, `@all`, `@here`, or `#channel`.
    copy: String,
}

impl Span {
    fn text(text: String, mode: Mode) -> Self {
        Self {
            kind: Kind::Text,
            text: text.clone(),
            mention: "",
            bold: mode.bold,
            italic: mode.italic,
            strike: mode.strike,
            code: mode.code,
            code_block: mode.code_block,
            link: mode.link.clone(),
            col: 0,
            row: 0,
            big: false,
            custom: String::new(),
            highlight: false,
            color: "",
            math: None,
            copy: text.clone(),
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
            code_block: false,
            link: None,
            col,
            row,
            big: false,
            custom: String::new(),
            highlight: false,
            color: "",
            math: None,
            copy: String::new(),
        }
    }

    fn mention(label: String, kind: &'static str, copy: String) -> Self {
        Self {
            kind: Kind::Mention,
            text: label,
            mention: kind,
            bold: true,
            italic: false,
            strike: false,
            code: false,
            code_block: false,
            link: None,
            col: 0,
            row: 0,
            big: false,
            custom: String::new(),
            highlight: false,
            color: "",
            math: None,
            copy,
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
            code_block: false,
            link: None,
            col: 0,
            row: 0,
            big: false,
            custom: String::new(),
            highlight: false,
            color: "",
            math: None,
            copy: String::new(),
        }
    }

    fn math(scene: crate::katex::Scene) -> Self {
        let mut span = Self::brk();
        span.kind = Kind::Math;
        span.copy = if !scene.error_text.is_empty() {
            scene.error_text.clone()
        } else if !scene.plain.is_empty() {
            scene.plain.clone()
        } else {
            scene
                .glyphs
                .iter()
                .map(|glyph| glyph.text.as_str())
                .collect()
        };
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
    code_block: bool,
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
            code_block: false,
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
    /// Characters a drag copies. Text has no markdown markers. An emoji is the
    /// typed `:shortcode:` or the unicode sequence.
    pub copy: String,
    /// Link target. Empty when the run is not a link.
    pub href: String,
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
    pub code_block: bool,
    /// Laid-out width shared by rendering and selection geometry.
    pub w: f32,
    pub color: &'static str,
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
    /// Fenced code block line: drawn on a panel with tight leading.
    pub code: bool,
    pub code_first: bool,
    pub code_last: bool,
    /// Panel width for code lines: widest line plus padding, capped at column.
    pub code_w: f32,
}

/// Body line box, exactly the 0.74.3 web client's: `body` is
/// `font-size: var(--text-small-size)` (0.875rem = 14px) and `.message` is
/// `line-height: 20px` (`base_old.css`; `.rc-text__small` is the same
/// 0.875rem/1.25rem pair in `typography.css`). Paragraphs add nothing:
/// the reset zeroes `p` margins, so a blank line is one more 20px line.
/// The 18px mention chip sits 1px from the top of the line (`room.slint`),
/// inside this box.
pub const TEXT_LINE: f32 = 20.0;
/// Fenced code leading: `.rc-old code` inherits the same 20px line-height.
pub const CODE_LINE: f32 = 20.0;
/// Inner panel padding, like the web client's `pre`.
pub const CODE_PAD_X: f32 = 12.0;
pub const CODE_PAD_Y: f32 = 8.0;
/// A line holding an inline 22px `.emoji` (`vertical-align: middle`) grows
/// past the 20px strut in the web client; measured 22.25px in Chromium
/// with the client's font stack (the exact excess is font-metric
/// dependent, the 20px text line is not).
pub const EMOJI_INLINE_LINE: f32 = 22.25;
/// Emoji-only line: the 44px `.emoji.big` image is the whole line box.
pub const EMOJI_LINE: f32 = 44.0;

pub fn height(lines: &[Line]) -> f32 {
    lines.last().map(|line| line.y + line.h).unwrap_or(0.0)
}

/// `None` when the message has nothing to draw. Every other message, including
/// plain text, is a run list so selection does not depend on room type.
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
/// Link runs are left alone: the helper puts a word inside an `http(s)` URL back.
pub fn layout_with(
    text: &str,
    mentions: &Mentions,
    width: f32,
    highlights: &[String],
) -> Option<Vec<Line>> {
    let mut spans = parse_message(text, mentions, &[]);
    mark_highlights(&mut spans, highlights);
    let has_content = spans.iter().any(|span| match span.kind {
        Kind::Break => false,
        Kind::Text => !span.text.is_empty(),
        Kind::Emoji | Kind::Mention | Kind::Math => true,
    });
    if !has_content {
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
            piece.copy = text.clone();
            piece.text = text;
            piece.highlight = on;
            out.push(piece);
        }
    }
    *spans = out;
}

fn place(mut lines: Vec<Line>) -> Vec<Line> {
    for i in 0..lines.len() {
        if lines[i].code {
            lines[i].code_first = i == 0 || !lines[i - 1].code;
            lines[i].code_last = i + 1 == lines.len() || !lines[i + 1].code;
        }
    }
    // Panel width fits the widest code line plus padding.
    let mut i = 0;
    while i < lines.len() {
        if lines[i].code {
            let start = i;
            let mut widest = 0.0f32;
            while i < lines.len() && lines[i].code {
                let w: f32 = lines[i].pieces.iter().map(|piece| piece.w).sum();
                widest = widest.max(w);
                i += 1;
            }
            for line in &mut lines[start..i] {
                line.code_w = widest;
            }
        } else {
            i += 1;
        }
    }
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
            // Baseline 15px from the line top, 5px below it: 20px total,
            // the `.message` line-height. Math aligns to that baseline.
            let text_ascent = 15.0_f32;
            let text_depth = TEXT_LINE - text_ascent;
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
            line.h = if line.code {
                CODE_LINE
                    + if line.code_first { CODE_PAD_Y } else { 0.0 }
                    + if line.code_last { CODE_PAD_Y } else { 0.0 }
            } else if math_only {
                (ascent + depth).max(1.0_f32)
            } else {
                (ascent + depth).max(TEXT_LINE)
            };
            for piece in &mut line.pieces {
                if line.code && line.code_first {
                    piece.shift = CODE_PAD_Y;
                    continue;
                }
                piece.shift = if let Some(scene) = &piece.math {
                    ascent - scene.ascent
                } else {
                    ascent - text_ascent
                };
            }
            // An inline emoji expands the line box like the web client's
            // `vertical-align: middle` image. `shift` grows the piece box
            // (`room.slint` centers the 22px image in `TEXT_LINE + shift`),
            // putting the image top 0.25px into the line, as measured.
            if !line.code
                && line
                    .pieces
                    .iter()
                    .any(|piece| piece.kind == "emoji" && !piece.big)
            {
                line.h = line.h.max(EMOJI_INLINE_LINE);
                for piece in &mut line.pieces {
                    if piece.kind == "emoji" && !piece.big {
                        piece.shift = piece.shift.max(2.5);
                    }
                }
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
    // The newline after an opening ``` is the fence, not a blank line of
    // the block. Emitting it makes a selection of the block start with `\n`.
    let mut skip_break = false;
    for (index, line) in text.split('\n').enumerate() {
        if index > 0 && !skip_break {
            out.push(Span::brk());
        }
        skip_break = false;
        if line.trim_start().starts_with("```") {
            let opening = !in_block;
            in_block = !in_block;
            let rest = line.trim_start().trim_start_matches("```").trim();
            if !rest.is_empty() {
                let mut mode = Mode::normal();
                mode.code = true;
                mode.code_block = true;
                mode.mentions = false;
                mode.emoji = false;
                out.push(Span::text(rest.to_string(), mode));
            } else if opening {
                skip_break = true;
            }
            continue;
        }
        if in_block {
            let mut mode = Mode::normal();
            mode.code = true;
            mode.code_block = true;
            mode.mentions = false;
            mode.emoji = false;
            out.extend(code_spans(line, &mode));
            continue;
        }
        let mut mode = Mode::normal();
        mode.emoji = mentions.emojis;
        out.extend(parse_line(line, mentions, &mode, maths));
    }
    out
}


/// Split a fenced-code line into syntax-colored spans (comment, string,
/// keyword, number), preserving every character including indentation.
fn code_spans(line: &str, mode: &Mode) -> Vec<Span> {
    const KEYWORDS: &[&str] = &[
        "if", "else", "for", "foreach", "while", "return", "var", "let", "const", "fn", "func",
        "function", "class", "struct", "enum", "impl", "trait", "pub", "private", "public",
        "static", "void", "int", "bool", "string", "new", "null", "true", "false", "try",
        "catch", "throw", "throws", "import", "from", "package", "namespace", "using", "async",
        "await", "match", "switch", "case", "break", "continue", "in", "of", "typeof", "sizeof",
        "this", "self", "super", "extends", "interface", "final", "abstract", "override",
    ];
    let chars: Vec<char> = line.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    let mut push = |out: &mut Vec<Span>, text: String, color: &'static str| {
        if !text.is_empty() {
            let mut span = Span::text(text, mode.clone());
            span.color = color;
            out.push(span);
        }
    };
    while i < chars.len() {
        let rest: String = chars[i..].iter().collect();
        if rest.starts_with("//") || rest.starts_with('#') && i == 0 {
            push(&mut out, rest, "#008000");
            break;
        }
        let c = chars[i];
        if c == '"' || c == '\'' {
            let mut j = i + 1;
            while j < chars.len() && chars[j] != c {
                if chars[j] == '\\' { j += 1; }
                j += 1;
            }
            let end = (j + 1).min(chars.len());
            push(&mut out, chars[i..end].iter().collect(), "#a31515");
            i = end;
            continue;
        }
        if c.is_alphanumeric() || c == '_' {
            let mut j = i;
            while j < chars.len() && (chars[j].is_alphanumeric() || chars[j] == '_') { j += 1; }
            let word: String = chars[i..j].iter().collect();
            let color = if KEYWORDS.contains(&word.as_str()) {
                "#0000ff"
            } else if word.chars().next().is_some_and(|ch| ch.is_ascii_digit()) {
                "#098658"
            } else if word.chars().next().is_some_and(|ch| ch.is_ascii_uppercase()) {
                "#267f99"
            } else {
                ""
            };
            push(&mut out, word, color);
            i = j;
            continue;
        }
        push(&mut out, c.to_string(), "");
        i += 1;
    }
    if out.is_empty() {
        out.push(Span::text(String::new(), mode.clone()));
    }
    out
}


/// Percent-decode a URL for display, like the web client: a SharePoint link
/// shows its Japanese path instead of %E3%82... escapes. Invalid sequences
/// stay literal; the href itself is never decoded.
fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = |b: u8| (b as char).to_digit(16);
            if let (Some(hi), Some(lo)) = (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                out.push((hi * 16 + lo) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Sentence punctuation after a bare URL is not part of it: a trailing
/// `。`/`.`/`!`, or a `)`/`]`/`}` that closes the sentence rather than a
/// bracket inside the URL (SharePoint names carry balanced parentheses).
/// `…\a.pdfです` / `…/a.pdfです`: a Japanese sentence suffix glued to a
/// file name is not part of the path. Cut after the extension's ASCII run
/// when non-ASCII text follows it. A folder path with no extension is
/// left alone (its last segment may legitimately end in kana).
fn cut_after_extension(path: &str) -> &str {
    let segment = path.rsplit(['\\', '/']).next().unwrap_or(path);
    let Some(dot) = segment.rfind('.') else {
        return path;
    };
    let ext = &segment[dot + 1..];
    let ascii_len = ext
        .char_indices()
        .take_while(|(_, ch)| ch.is_ascii_alphanumeric())
        .map(|(i, ch)| i + ch.len_utf8())
        .last()
        .unwrap_or(0);
    // Only a non-ASCII suffix is a sentence tail; `?query`, `(1)`, `-v2`
    // and friends stay part of the target.
    if ascii_len == 0
        || ascii_len == ext.len()
        || ext[ascii_len..].chars().next().is_some_and(|ch| ch.is_ascii())
    {
        return path;
    }
    &path[..path.len() - (ext.len() - ascii_len)]
}

fn trim_bare_url(raw: &str) -> &str {
    let mut url = cut_after_extension(raw);
    loop {
        let Some(last) = url.chars().last() else {
            return url;
        };
        let unbalanced = match last {
            ')' => url.matches(')').count() > url.matches('(').count(),
            ']' => url.matches(']').count() > url.matches('[').count(),
            '}' => url.matches('}').count() > url.matches('{').count(),
            _ => false,
        };
        if unbalanced
            || matches!(
                last,
                '.' | ',' | ';' | ':' | '!' | '?' | '。' | '、' | '！' | '？' | '）' | '」' | '』'
            )
        {
            url = &url[..url.len() - last.len_utf8()];
        } else {
            return url;
        }
    }
}

/// Display text for a link label: decode when the label is itself a URL.
fn link_label(label: &str) -> String {
    if label.starts_with("http://") || label.starts_with("https://") {
        percent_decode(label)
    } else {
        label.to_string()
    }
}

/// Byte index of the `)` closing a markdown link target, balancing nested
/// parentheses so URLs like `...(Win11...).pdf` stay whole.
fn link_target_end(rest: &str, open: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (i, ch) in rest.char_indices().skip_while(|(i, _)| *i < open) {
        match ch {
            '(' => depth += 1,
            ')' => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
    }
    None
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
        // `**bold**` / `~~strike~~` from other clients render like the
        // single-marker 0.74.3 forms.
        if (c == '*' || c == '~') && boundary && !mode.code && chars.get(i + 1) == Some(&c) {
            let close = (i + 2..chars.len().saturating_sub(1))
                .find(|&j| chars[j] == c && chars[j + 1] == c);
            if let Some(j) = close {
                let inner: String = chars[i + 2..j].iter().collect();
                if !inner.trim().is_empty() && !inner.starts_with(' ') && !inner.ends_with(' ') {
                    flush(&mut plain, &mut out);
                    let mut inner_mode = mode.clone();
                    inner_mode.mentions = false;
                    if c == '*' {
                        inner_mode.bold = true;
                    } else {
                        inner_mode.strike = true;
                    }
                    out.extend(parse_line(&inner, mentions, &inner_mode, maths));
                    i = j + 2;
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
                if let Some(end) = link_target_end(&rest, close + 1) {
                    let label = &rest[1..close];
                    let url = &rest[close + 2..end];
                    if url.starts_with("http") {
                        flush(&mut plain, &mut out);
                        let mut inner_mode = mode.clone();
                        inner_mode.mentions = false;
                        inner_mode.link = Some(url.to_string());
                        out.extend(parse_line(&link_label(label), mentions, &inner_mode, maths));
                        i += rest[..end + 1].chars().count();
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
                out.push(Span::text(link_label(label), linked));
                i += rest[..end + 1].chars().count();
                continue;
            }
        }
        // Link boundary is ASCII-only: Japanese kana/kanji are Unicode
        // alphanumeric, so `パスは\\server\share` and `こちらhttps://…`
        // (no space, the usual Japanese sentence shape) were not links.
        let link_boundary = i == 0 || !chars[i - 1].is_ascii_alphanumeric();
        if link_boundary && mode.link.is_none() && (rest.starts_with("http://") || rest.starts_with("https://")) {
            let raw: String = rest
                .chars()
                .take_while(|ch| {
                    !ch.is_whitespace()
                        && !matches!(ch, '。' | '、' | '！' | '？' | '）' | '」' | '』')
                })
                .collect();
            let url = trim_bare_url(&raw);
            flush(&mut plain, &mut out);
            let mut linked = mode.clone();
            linked.mentions = false;
            linked.emoji = false;
            linked.link = Some(url.to_string());
            out.push(Span::text(percent_decode(url), linked));
            i += url.chars().count();
            continue;
        }
        if link_boundary && mode.link.is_none() && rest.starts_with("\\\\") {
            // File-server UNC path: blue link, click opens the folder
            // (containing folder for a file) in Explorer.
            let path: String = rest
                .chars()
                .take_while(|ch| {
                    !ch.is_whitespace()
                        && !matches!(
                            ch,
                            '"' | '<' | '>' | '|' | '。' | '、' | '！' | '？' | '）' | '」' | '』'
                        )
                })
                .collect();
            let trimmed = cut_after_extension(path.trim_end_matches([
                '.', ',', ')', ']', '}', '。', '、', '！', '？', '）', '」', '』',
            ]));
            if trimmed.matches('\\').count() >= 3 && trimmed.len() > 4 {
                flush(&mut plain, &mut out);
                let mut linked = mode.clone();
                linked.mentions = false;
                linked.emoji = false;
                linked.link = Some(format!("unc:{trimmed}"));
                out.push(Span::text(trimmed.to_string(), linked));
                i += trimmed.chars().count();
                continue;
            }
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
                    let mut span = match found {
                        emoji::Shortcode::Standard { col, row } => Span::emoji(col, row),
                        emoji::Shortcode::Custom { name } => Span::custom(name),
                    };
                    span.copy = format!(":{name}:");
                    out.push(span);
                    i += end + 2;
                    continue;
                }
            }
        }
        if mode.emoji {
            if let Some((bytes, col, row)) = emoji::match_unicode(&rest) {
                if !rest[..bytes].is_ascii() {
                    flush(&mut plain, &mut out);
                    let mut span = Span::emoji(col, row);
                    span.copy = rest[..bytes].to_string();
                    out.push(span);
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
        let token = format!("@{name}");
        return Some((Span::mention(token.clone(), "all", token), len));
    }
    let known = mentions.names.iter().find(|(user, _)| user == &name)?;
    let token = format!("@{name}");
    let label = match known {
        (_, real) if mentions.use_real_name && !real.is_empty() => real.clone(),
        _ => token.clone(),
    };
    let kind = if name == mentions.me { "me" } else { "user" };
    Some((Span::mention(label, kind, token), len))
}

fn channel_at(chars: &[char], i: usize, mentions: &Mentions) -> Option<(Span, usize)> {
    let name = read_name(chars, i + 1, mentions);
    if name.is_empty() || !mentions.channels.iter().any(|channel| channel == &name) {
        return None;
    }
    let len = 1 + name.chars().count();
    let token = format!("#{name}");
    Some((Span::mention(token.clone(), "user", token), len))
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
    let width = if spans.iter().any(|span| span.code_block) {
        (width - CODE_PAD_X * 2.0).max(40.0)
    } else {
        width
    };
    let mut atoms = Vec::new();
    for span in spans {
        atoms.extend(split_atom(span, width));
    }
    let mut lines: Vec<Vec<Span>> = Vec::new();
    let mut line: Vec<Span> = Vec::new();
    let mut used = 0.0;
    // The first line of a chunk follows an explicit newline (or starts the
    // message): its leading spaces are the author's indent and stay. Only
    // soft-wrapped continuation lines drop leading whitespace.
    let mut first_line = true;
    let mut atoms: std::collections::VecDeque<Span> = atoms.into();
    while let Some(mut atom) = atoms.pop_front() {
        let mut size = measure(&atom);
        if line.is_empty() {
            if !first_line && atom.kind == Kind::Text && !atom.code_block {
                let trimmed = atom.text.trim_start().to_string();
                if trimmed.len() != atom.text.len() {
                    atom = with_text(&atom, trimmed);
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
            first_line = false;
            if atom.kind == Kind::Text && !atom.code_block {
                let trimmed = atom.text.trim_start().to_string();
                if trimmed.len() != atom.text.len() {
                    atom = with_text(&atom, trimmed);
                    size = measure(&atom);
                }
            }
            if atom.text.is_empty() && atom.kind == Kind::Text {
                continue;
            }
        }
        // A wide-char run wider than the remaining column splits at the
        // column edge instead of moving whole to the next line.
        if atom.kind == Kind::Text && used + size > width && size > 0.0 {
            let room = width - used;
            if room > 0.0 {
                let mut buf = String::new();
                for ch in atom.text.chars() {
                    let probe = with_text(&atom, format!("{buf}{ch}"));
                    if measure(&probe) > room && !buf.is_empty() { break; }
                    buf.push(ch);
                }
                if !buf.is_empty() && buf.len() < atom.text.len() {
                    let rest = atom.text[buf.len()..].to_string();
                    atoms.push_front(with_text(&atom, rest));
                    atom = with_text(&atom, buf);
                    size = measure(&atom);
                }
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

fn with_text(span: &Span, text: String) -> Span {
    let mut piece = span.clone();
    piece.copy = text.clone();
    piece.text = text;
    piece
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
        atoms.push(with_text(span, std::mem::take(word)));
    };
    // Wide characters stay in one run: one rendered piece per character
    // rounds each piece to whole physical pixels at fractional display
    // scales, so glyph positions drifted away from selection geometry
    // toward the line end. wrap_chunk splits a run at the column edge.
    for ch in span.text.chars() {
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
            let probe = with_text(&atom, buf.clone());
            if measure(&probe) > width && buf.chars().count() > 1 {
                buf.pop();
                out.push(with_text(&atom, std::mem::take(&mut buf)));
                buf.push(ch);
            }
        }
        if !buf.is_empty() {
            out.push(with_text(&atom, buf));
        }
    }
    out
}

fn finish_line(spans: &[Span]) -> Line {
    let mut pieces = Vec::new();
    let big = spans.iter().any(|span| span.big);
    // A space atom is its own span. Carry it onto the next run so the gap
    // sits on the word, not on an empty piece. The spaces stay in `copy`.
    let mut carry = 0.0;
    let mut carry_copy = String::new();
    for span in spans {
        let (shown, indent, trail) = edges(span);
        let indent = indent + carry;
        carry = 0.0;
        if span.kind == Kind::Text && shown.is_empty() {
            carry = indent + trail;
            carry_copy.push_str(&span.copy);
            continue;
        }
        let margin = span
            .math
            .as_ref()
            .map(|scene| scene.margin_x)
            .unwrap_or(0.0);
        let mut copy = std::mem::take(&mut carry_copy);
        copy.push_str(&span.copy);
        pieces.push(Piece {
            kind: match span.kind {
                Kind::Emoji => "emoji",
                Kind::Mention => "mention",
                Kind::Math => "math",
                _ => "text",
            },
            text: match span.kind {
                Kind::Text if span.code_block => shown.clone(),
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
            copy,
            href: span.link.clone().unwrap_or_default(),
            bold: span.bold,
            italic: span.italic,
            code: span.code,
            code_block: span.code_block,
            w: indent
                + trail
                + match span.kind {
                    Kind::Emoji => {
                        if span.big {
                            48.0
                        } else {
                            26.0
                        }
                    }
                    Kind::Mention => text_width(&span.text, true, false, false) + 8.0,
                    Kind::Math => span.math.as_ref().map(|scene| scene.width).unwrap_or(0.0),
                    // No floor above the glyph advance: Consolas is ~7.7px
                    // and an 8.4px floor opened a gap between tokens.
                    _ => text_width(&shown, span.bold, span.italic, span.code),
                },
            color: span.color,
        });
    }
    if carry > 0.0 {
        if let Some(last) = pieces.last_mut() {
            last.trail += carry;
            last.copy.push_str(&carry_copy);
        }
    }
    if spans.iter().any(|span| span.code_block) {
        if pieces.is_empty() {
            pieces.push(Piece {
                kind: "text",
                text: String::new(),
                mention: "",
                col: 0,
                row: 0,
                big: false,
                custom: String::new(),
                indent: CODE_PAD_X,
                trail: CODE_PAD_X,
                highlight: false,
                math: None,
                shift: 0.0,
                copy: String::new(),
                href: String::new(),
                bold: false,
                italic: false,
                code: true,
                code_block: true,
                w: CODE_PAD_X * 2.0,
                color: "",
            });
        } else {
            pieces[0].indent += CODE_PAD_X;
            pieces[0].w += CODE_PAD_X;
            let last = pieces.last_mut().unwrap();
            last.trail += CODE_PAD_X;
            last.w += CODE_PAD_X;
        }
    }
    Line {
        code: spans.iter().any(|span| span.code_block),
        code_first: false,
        code_last: false,
        code_w: 0.0,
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
    let blank = |ch: &char| matches!(ch, ' ' | '\u{3000}' | '\t');
    let lead = chars.iter().take_while(|ch| blank(ch)).count();
    let mut trail = chars.iter().rev().take_while(|ch| blank(ch)).count();
    if lead + trail >= chars.len() {
        trail = 0;
    }
    let end = chars.len() - trail;
    let shown: String = chars[lead..end].iter().collect();
    let lead_text: String = chars[..lead].iter().collect();
    let trail_text: String = chars[end..].iter().collect();
    (
        shown,
        text_width(&lead_text, span.bold, span.italic, span.code),
        text_width(&trail_text, span.bold, span.italic, span.code),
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
        if url.starts_with("unc:") {
            // Slint rejects non-http link destinations; color it directly.
            body = format!("<font color=\"#1d74f5\">{body}</font>");
        } else {
            // The href stored on the piece stays the original URL. Only the
            // markdown destination is encoded, or Slint draws this source.
            body = format!("[{body}]({})", markdown::encode_link_destination(url));
        }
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
        Kind::Mention => text_width(&span.text, true, false, false) + 12.0,
        Kind::Text => text_width(&span.text, span.bold, span.italic, span.code),
        Kind::Break => 0.0,
        Kind::Math => span
            .math
            .as_ref()
            .map(|scene| scene.width + scene.margin_x * 2.0)
            .unwrap_or(0.0),
    }
}

fn text_width(text: &str, bold: bool, italic: bool, code: bool) -> f32 {
    if text.contains('\u{3000}') {
        // A full-width space indents one em; shaped advances for it in
        // the fallback stack measure narrower than the glyphs around it.
        return text
            .split('\u{3000}')
            .map(|part| text_width(part, bold, italic, code))
            .sum::<f32>()
            + 14.0 * text.matches('\u{3000}').count() as f32;
    }
    if text.contains('\t') {
        // A tab indents by four spaces wherever it lands; shaped advances
        // for the control character itself are zero or undefined.
        let tab = face_width("    ", bold, italic, code);
        return text
            .split('\t')
            .map(|part| text_width(part, bold, italic, code))
            .sum::<f32>()
            + tab * text.matches('\t').count() as f32;
    }
    if code && text.chars().any(is_wide) {
        // Consolas has no fullwidth glyphs. The panel still draws those
        // from a CJK face at one em (14px); a mono fallback is not 14.
        let mut width = 0.0;
        let mut latin = String::new();
        for ch in text.chars() {
            if is_wide(ch) {
                width += face_width(&latin, bold, italic, true);
                latin.clear();
                width += 14.0;
            } else {
                latin.push(ch);
            }
        }
        width += face_width(&latin, bold, italic, true);
        return width;
    }
    face_width(text, bold, italic, code)
}

fn face_width(text: &str, bold: bool, italic: bool, code: bool) -> f32 {
    if text.is_empty() {
        return 0.0;
    }
    // Real shaped advances from the renderer's own font stack. Approximated
    // tables drifted a fraction of a pixel per glyph, so selection rects sat
    // visibly off the characters in Japanese text. The table below is only
    // the pre-install fallback for headless unit tests.
    if let Some(width) = crate::fonts::shaped_width(text, bold, italic, code) {
        return width;
    }
    text.chars()
        .map(|ch| {
            if is_wide(ch) {
                14.0
            } else if code {
                // Consolas cell at 14px. 8.4 is DejaVu and was wider than
                // the glyphs, so each token box grew a visible gap.
                7.7
            } else {
                ascii_width(ch, bold)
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

/// One drag target. The same value for every room kind.
#[derive(Clone, Debug, PartialEq)]
pub struct SelectableRun {
    pub copy: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub href: String,
    /// Byte offset of `copy` in [`SelectableBody::text`].
    pub start: usize,
    /// Emoji, mentions, and math snap to either edge.
    pub atomic: bool,
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
}

/// Highlight rectangle in message-body coordinates.
#[derive(Clone, Debug, PartialEq)]
pub struct SelectRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// The string a drag copies, plus the runs that map a pointer to it.
#[derive(Clone, Debug, PartialEq)]
pub struct SelectableBody {
    pub text: String,
    pub runs: Vec<SelectableRun>,
}

/// Bodies for the open room and the flex tab, and the drag in progress.
#[derive(Clone, Debug, Default)]
pub struct SelectSession {
    pub room: HashMap<String, SelectableBody>,
    pub flex: HashMap<String, SelectableBody>,
    pub id: String,
    pub anchor: usize,
    pub focus: usize,
    pub dragging: bool,
    pub moved: bool,
    /// Pointer position at phase 0, for click slop: a real click jitters a
    /// few pixels, which used to cross a character edge, count as a drag,
    /// and swallow the link open.
    pub down_x: f32,
    pub down_y: f32,
    /// Farthest the pointer travelled from the press point during this
    /// drag. Release position alone cannot tell a click from a selection
    /// drag that ends back near where it started: that used to open the
    /// link (Explorer for a UNC path), steal focus, and the partial
    /// selection the user just made could not be copied.
    pub drag_dist: f32,
    /// A message repaint arrived mid-drag and was deferred. Rebuilding the
    /// list model recreates the row under the pointer and cancels the drag,
    /// which is why selection kept dying in busy group rooms while quiet
    /// direct messages worked. Flushed when the pointer goes up.
    pub repaint_pending: bool,
}

/// A press that never travelled past this is a click, not a selection.
pub const CLICK_SLOP: f32 = 5.0;

impl SelectSession {
    pub fn body(&self, id: &str) -> Option<&SelectableBody> {
        self.room.get(id).or_else(|| self.flex.get(id))
    }
}

/// Channel, private group, direct, and thread messages share this body.
/// `room_kind` does not change the runs. Tests pass each kind and compare the
/// result. The window paints with [`body_from_lines`] on the lines it drew.
#[cfg_attr(not(test), allow(dead_code))]
pub fn selectable_message(
    room_kind: &str,
    text: &str,
    mentions: &Mentions,
    width: f32,
    highlights: &[String],
) -> SelectableBody {
    let _ = room_kind;
    let lines = layout_with(text, mentions, width, highlights).unwrap_or_default();
    body_from_lines(&lines, width)
}

pub fn body_from_lines(lines: &[Line], column: f32) -> SelectableBody {
    let mut text = String::new();
    let mut runs = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        if index > 0 {
            text.push('\n');
        }
        let widths: Vec<f32> = line.pieces.iter().map(piece_span).collect();
        let content: f32 = widths.iter().copied().sum();
        let mut x = if line.center {
            ((column - content) * 0.5).max(0.0)
        } else {
            0.0
        };
        for (index, (piece, w)) in line.pieces.iter().zip(widths).enumerate() {
            let start = text.len();
            text.push_str(&piece.copy);
            if piece.copy.is_empty() && w <= 0.0 {
                x += w;
                continue;
            }
            // Panel padding is in the piece box but not in `copy`. The first
            // piece's indent is CODE_PAD_X plus leading spaces, and those
            // spaces are the start of `copy`. Hit testing from the box edge
            // lands a pad-width early and skips glyphs.
            let pad_left = if line.code && index == 0 {
                CODE_PAD_X
            } else {
                0.0
            };
            let pad_right = if line.code && index + 1 == line.pieces.len() {
                CODE_PAD_X
            } else {
                0.0
            };
            runs.push(SelectableRun {
                copy: piece.copy.clone(),
                x: x + pad_left,
                y: line.y,
                w: (w - pad_left - pad_right).max(0.0),
                h: line.h,
                href: piece.href.clone(),
                start,
                atomic: piece.kind != "text",
                bold: piece.bold,
                italic: piece.italic,
                code: piece.code,
            });
            x += w;
        }
    }
    SelectableBody { text, runs }
}

fn piece_span(piece: &Piece) -> f32 {
    piece.w
}

/// Byte offset into [`SelectableBody::text`] under a pointer in body coordinates.
pub fn offset_at(body: &SelectableBody, x: f32, y: f32) -> usize {
    if body.runs.is_empty() {
        return 0;
    }
    let mut lines: Vec<f32> = Vec::new();
    for run in &body.runs {
        if lines
            .last()
            .map(|top| (*top - run.y).abs() > 0.5)
            .unwrap_or(true)
        {
            lines.push(run.y);
        }
    }
    let first = body.runs[0].y;
    let line_y = if y < first {
        first
    } else {
        let mut chosen = lines[0];
        for top in &lines {
            let height = body
                .runs
                .iter()
                .find(|run| (run.y - top).abs() < 0.5)
                .map(|run| run.h)
                .unwrap_or(TEXT_LINE);
            if y < *top + height {
                chosen = *top;
                break;
            }
            chosen = *top;
        }
        chosen
    };
    let line: Vec<&SelectableRun> = body
        .runs
        .iter()
        .filter(|run| (run.y - line_y).abs() < 0.5)
        .collect();
    if line.is_empty() {
        return body.text.len();
    }
    if x <= line[0].x {
        return line[0].start;
    }
    for run in &line {
        if x < run.x + run.w {
            return offset_in_run(run, x);
        }
    }
    let last = line[line.len() - 1];
    last.start + last.copy.len()
}

fn offset_in_run(run: &SelectableRun, x: f32) -> usize {
    if run.atomic || run.copy.is_empty() {
        let mid = run.x + run.w * 0.5;
        return if x < mid {
            run.start
        } else {
            run.start + run.copy.len()
        };
    }
    let local = (x - run.x).max(0.0);
    let mut acc = 0.0;
    let mut bytes = 0;
    for ch in run.copy.chars() {
        let width = text_width(&ch.to_string(), run.bold, run.italic, run.code);
        if acc + width * 0.5 > local {
            break;
        }
        acc += width;
        bytes += ch.len_utf8();
    }
    run.start + bytes
}

pub fn selected_text(body: &SelectableBody, anchor: usize, focus: usize) -> String {
    let (start, end) = ordered(body, anchor, focus);
    if start >= end {
        return String::new();
    }
    body.text[start..end].to_string()
}

pub fn selection_rects(body: &SelectableBody, anchor: usize, focus: usize) -> Vec<SelectRect> {
    let (start, end) = ordered(body, anchor, focus);
    if start >= end {
        return Vec::new();
    }
    let mut rects = Vec::new();
    for run in &body.runs {
        let run_end = run.start + run.copy.len();
        if run_end <= start || run.start >= end {
            continue;
        }
        let from = start.max(run.start) - run.start;
        let to = end.min(run_end) - run.start;
        let (x, w) = if run.atomic {
            (run.x, run.w)
        } else {
            let prefix = text_width(&run.copy[..from], run.bold, run.italic, run.code);
            let span = text_width(&run.copy[from..to], run.bold, run.italic, run.code);
            // Never paint past the run's laid-out width.
            let x = (run.x + prefix).min(run.x + run.w);
            (x, span.min(run.x + run.w - x).max(1.0))
        };
        if w > 0.0 {
            rects.push(SelectRect {
                x,
                y: run.y,
                w,
                h: run.h,
            });
        }
    }
    rects
}

/// Link under a pointer in body coordinates. Geometry, not the selection
/// offset: the offset snaps to the nearer character edge, so the right
/// half of a link's last character (and a wrapped piece's tail) mapped to
/// the offset just past the link and hover/click missed it.
pub fn href_at_point(body: &SelectableBody, x: f32, y: f32) -> &str {
    for run in &body.runs {
        if !run.href.is_empty()
            && x >= run.x
            && x < run.x + run.w
            && y >= run.y
            && y < run.y + run.h
        {
            return run.href.as_str();
        }
    }
    ""
}

/// Link under a click that did not drag. Empty when the offset is not a link.
pub fn href_at(body: &SelectableBody, offset: usize) -> &str {
    let offset = floor_char(&body.text, offset.min(body.text.len()));
    for run in &body.runs {
        let end = run.start + run.copy.len();
        if offset >= run.start && offset < end {
            return run.href.as_str();
        }
    }
    ""
}

fn ordered(body: &SelectableBody, anchor: usize, focus: usize) -> (usize, usize) {
    let anchor = floor_char(&body.text, anchor.min(body.text.len()));
    let focus = floor_char(&body.text, focus.min(body.text.len()));
    if anchor <= focus {
        (anchor, focus)
    } else {
        (focus, anchor)
    }
}

fn floor_char(text: &str, mut offset: usize) -> usize {
    if offset > text.len() {
        return text.len();
    }
    while offset > 0 && !text.is_char_boundary(offset) {
        offset -= 1;
    }
    offset
}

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
    use super::{
        body_from_lines, href_at, href_at_point, layout, layout_with, offset_at,
        selectable_message,
        selected_text, selection_rects,
    };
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
    fn drag_across_emoji_and_mention_copies_the_whole_message() {
        let names = [("admin".to_string(), "Local Admin".to_string())];
        let text = "probe :smile: :heart: text selection @admin end";
        let body = selectable_message("c", text, &mentions(&names, true), 800.0, &[]);
        let width = body.runs.iter().map(|run| run.x + run.w).fold(0.0f32, f32::max);
        let anchor = offset_at(&body, 0.0, 0.0);
        let focus = offset_at(&body, width, 0.0);
        assert_eq!(selected_text(&body, anchor, focus), text);
        // Pointer at the mention chip's right edge lands after the mention.
        let chip = body.runs.iter().find(|run| run.atomic && run.copy.contains("@admin")).unwrap();
        let at_chip_end = offset_at(&body, chip.x + chip.w - 1.0, 0.0);
        assert_eq!(&body.text[..at_chip_end], "probe :smile: :heart: text selection @admin");
    }

    #[test]
    fn double_star_bold_is_a_bold_piece() {
        let lines = layout("**bold** plain", &mentions(&[], false), 400.0).unwrap();
        assert!(lines[0].pieces[0].bold);
        assert_eq!(lines[0].pieces[0].copy, "bold");
    }

    #[test]
    fn plain_text_is_one_selectable_run() {
        let lines = layout("太字ではない", &mentions(&[], false), 400.0).unwrap();
        assert!(lines
            .iter()
            .all(|line| line.pieces.iter().all(|piece| piece.kind == "text")));
        let copy: String = lines
            .iter()
            .flat_map(|line| line.pieces.iter().map(|piece| piece.copy.as_str()))
            .collect();
        assert_eq!(copy, "太字ではない");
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
        let lines = layout("ping @nobody", &mentions(&[], false), 400.0).unwrap();
        assert!(lines
            .iter()
            .all(|line| line.pieces.iter().all(|piece| piece.kind == "text")));
        let copy: String = lines
            .iter()
            .flat_map(|line| line.pieces.iter().map(|piece| piece.copy.as_str()))
            .collect();
        assert_eq!(copy, "ping @nobody");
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
        let lines = layout("*@admin*", &mentions(&names, true), 400.0).unwrap();
        assert!(lines
            .iter()
            .all(|line| line.pieces.iter().all(|piece| piece.kind != "mention")));
        assert_eq!(lines[0].pieces[0].copy, "@admin");
        assert!(lines[0].pieces[0].text.contains("**"));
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
        let plain = layout(":not-a-custom:", &mentions(&[], false), 400.0).unwrap();
        assert!(plain[0].pieces.iter().all(|piece| piece.kind == "text"));
        assert_eq!(plain[0].pieces[0].copy, ":not-a-custom:");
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

    #[test]
    fn fenced_code_lines_are_panel_lines_with_tight_leading() {
        let lines = layout(
            "before\n```\ntry {\n  go();\n}\n```\nafter",
            &mentions(&[], false),
            800.0,
        )
        .unwrap();
        let code: Vec<_> = lines.iter().filter(|line| line.code).collect();
        assert_eq!(code.len(), 3);
        assert!((code[0].h - super::CODE_LINE - super::CODE_PAD_Y).abs() < 0.01);
        assert!((code[1].h - super::CODE_LINE).abs() < 0.01);
        assert!((code[2].h - super::CODE_LINE - super::CODE_PAD_Y).abs() < 0.01);
        // Every code line starts after the panel padding; closing brace too.
        assert!(code.iter().all(|line| line.pieces[0].indent >= super::CODE_PAD_X));
        assert!(code[1].pieces[0].indent > super::CODE_PAD_X);
        // Panel width fits content, not the whole 800px column.
        assert!(code.iter().all(|line| line.code_w > 0.0 && line.code_w < 400.0));
        assert!(!lines.first().unwrap().code);
        assert!(!lines.last().unwrap().code);
        assert!(code[0].code_first && !code[0].code_last);
        assert!(!code[1].code_first && !code[1].code_last);
        assert!(!code[2].code_first && code[2].code_last);
        // Indentation is reserved as indent width, not trimmed away.
        assert!(code[1].pieces[0].indent > 0.0);
    }

    #[test]
    fn leading_spaces_fullwidth_and_tab_indent_each_line() {
        let lines = layout(
            "hello\n  hello\n\u{3000}hello\n\thello",
            &mentions(&[], false),
            800.0,
        )
        .unwrap();
        assert_eq!(lines.len(), 4);
        let indents: Vec<f32> = lines.iter().map(|line| line.pieces[0].indent).collect();
        assert_eq!(indents[0], 0.0);
        assert!(indents[1] > 5.0, "{indents:?}");
        // One full-width space is one em at this size.
        assert!((indents[2] - 14.0).abs() < 0.6, "{indents:?}");
        // A tab is four spaces, wider than two.
        assert!(indents[3] > indents[1] * 1.5, "{indents:?}");
        // The spaces stay in the copied text.
        assert!(lines[1].pieces[0].copy.starts_with("  "));
        assert!(lines[3].pieces[0].copy.starts_with('\t'));
    }

    #[test]
    fn code_block_text_drag_selects_and_copies() {
        let lines = layout(
            "```\nvar field = GetField();\nif (field != null) go();\n```",
            &mentions(&[], false),
            800.0,
        )
        .unwrap();
        let body = body_from_lines(&lines, 800.0);
        let first = lines.iter().find(|line| line.code).unwrap();
        let anchor = offset_at(&body, super::CODE_PAD_X + 1.0, first.y + 2.0);
        let focus = offset_at(&body, 400.0, first.y + first.h + 4.0);
        let text = selected_text(&body, anchor, focus);
        assert!(text.contains("var field"), "{text:?}");
        assert!(text.contains("if (field"), "{text:?}");
        assert!(!selection_rects(&body, anchor, focus).is_empty());
    }

    #[test]
    fn code_block_colors_comments_strings_and_keywords() {
        let lines = layout(
            "```\n// note\nvar s = \"x\";\n```",
            &mentions(&[], false),
            800.0,
        )
        .unwrap();
        let colors: Vec<_> = lines
            .iter()
            .flat_map(|line| line.pieces.iter().map(|piece| piece.color))
            .collect();
        assert!(colors.contains(&"#008000"), "{colors:?}");
        assert!(colors.contains(&"#0000ff"), "{colors:?}");
        assert!(colors.contains(&"#a31515"), "{colors:?}");
    }

    #[test]
    fn japanese_run_is_one_piece_with_shared_width() {
        let lines = layout("画面の上端にしまっておける", &mentions(&[], false), 800.0).unwrap();
        assert_eq!(lines[0].pieces.len(), 1);
        let piece = &lines[0].pieces[0];
        assert!(piece.w > 100.0, "{}", piece.w);
        let body = super::body_from_lines(&lines, 800.0);
        assert_eq!(body.runs.len(), 1);
        assert!((body.runs[0].w - piece.w).abs() < 0.01);
    }

    fn stacked(lines: &[super::Line]) {
        let mut y = 0.0;
        for line in lines {
            assert!(
                (line.y - y).abs() < 0.01,
                "line box y {} overlaps the previous bottom {y}",
                line.y
            );
            assert!(line.h >= super::CODE_LINE - 0.01);
            y += line.h;
        }
        assert!((super::height(lines) - y).abs() < 0.01);
    }

    #[test]
    fn body_lines_are_the_official_20px_line_height() {
        // 0.74.3: 14px body (`--text-small-size` 0.875rem), `.message`
        // `line-height: 20px`. Three lines advance 20px each, a blank
        // (paragraph) line adds no extra spacing, and a mention chip does
        // not grow its line.
        let lines = layout(
            "一行目です。\n二行目です。\n三行目です。",
            &mentions(&[], false),
            800.0,
        )
        .unwrap();
        assert_eq!(lines.len(), 3);
        for (index, line) in lines.iter().enumerate() {
            assert!((line.h - 20.0).abs() < 0.01, "line {index} h {}", line.h);
            assert!(
                (line.y - index as f32 * 20.0).abs() < 0.01,
                "line {index} y {}",
                line.y
            );
        }
        assert!((super::height(&lines) - 60.0).abs() < 0.01);

        let paragraphs =
            layout("段落ひとつ目。\n\n段落ふたつ目。", &mentions(&[], false), 800.0).unwrap();
        assert_eq!(paragraphs.len(), 3);
        assert!(paragraphs.iter().all(|line| (line.h - 20.0).abs() < 0.01));
        assert!((super::height(&paragraphs) - 60.0).abs() < 0.01);

        let chip = layout("@all さん\n次の行です。", &mentions(&[], false), 800.0).unwrap();
        assert!((chip[0].h - 20.0).abs() < 0.01, "chip line h {}", chip[0].h);
        assert!((chip[1].y - 20.0).abs() < 0.01);
        stacked(&lines);
        stacked(&paragraphs);
        stacked(&chip);
    }

    #[test]
    fn inline_emoji_grows_its_line_and_big_emoji_is_44px() {
        // The 22px inline `.emoji` (`vertical-align: middle`) expands the
        // 20px line box to the measured 22.25px; the next line starts
        // below it. An emoji-only message is the 44px `.emoji.big` box.
        let lines = layout(
            "絵文字 :tada: を含む行です。\n次の行です。",
            &mentions(&[], false),
            800.0,
        )
        .unwrap();
        assert_eq!(lines.len(), 2);
        assert!(
            (lines[0].h - super::EMOJI_INLINE_LINE).abs() < 0.01,
            "emoji line h {}",
            lines[0].h
        );
        assert!((lines[1].y - super::EMOJI_INLINE_LINE).abs() < 0.01);
        assert!((lines[1].h - 20.0).abs() < 0.01);
        stacked(&lines);

        let big = layout(":tada:", &mentions(&[], false), 800.0).unwrap();
        assert_eq!(big.len(), 1);
        assert!(big[0].big);
        assert!((big[0].h - 44.0).abs() < 0.01, "big emoji h {}", big[0].h);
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
        let plain = layout("plain text", &mentions(&[], false), 400.0).unwrap();
        assert!(plain.iter().all(|line| {
            line.pieces
                .iter()
                .all(|piece| piece.kind == "text" && !piece.highlight)
        }));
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

    fn sample() -> &'static str {
        "hello :tada: 世界 @all **bold** [docs](https://example.com)"
    }

    #[test]
    fn channel_dm_group_and_thread_share_one_body() {
        let text = sample();
        let channel = selectable_message("c", text, &mentions(&[], false), 800.0, &[]);
        let direct = selectable_message("d", text, &mentions(&[], false), 800.0, &[]);
        let group = selectable_message("p", text, &mentions(&[], false), 800.0, &[]);
        let thread = selectable_message("thread", text, &mentions(&[], false), 800.0, &[]);
        assert_eq!(channel, direct);
        assert_eq!(channel, group);
        assert_eq!(channel, thread);
        assert!(channel.text.contains("hello"));
        assert!(channel.text.contains(":tada:"));
        assert!(channel.text.contains("世界"));
        assert!(channel.text.contains("@all"));
        assert!(channel.text.contains("bold"));
        assert!(!channel.text.contains("**"));
        assert!(channel.text.contains("docs"));
        assert!(!channel.text.contains("https://example.com"));
        assert!(channel
            .runs
            .iter()
            .any(|run| run.href == "https://example.com"));
        assert!(channel
            .runs
            .iter()
            .any(|run| run.atomic && run.copy == ":tada:"));
    }

    #[test]
    fn selection_across_emoji_copies_the_shortcode_or_the_character() {
        let body = selectable_message("d", "hi :tada: there", &mentions(&[], false), 800.0, &[]);
        let emoji = body
            .runs
            .iter()
            .find(|run| run.copy == ":tada:")
            .expect("shortcode");
        let through = selected_text(&body, 0, emoji.start + emoji.copy.len());
        assert!(through.starts_with("hi"));
        assert!(through.contains(":tada:"));
        assert!(!through.contains("there"));

        let unicode = selectable_message("c", "あ🎉い", &mentions(&[], false), 400.0, &[]);
        assert_eq!(
            unicode,
            selectable_message("d", "あ🎉い", &mentions(&[], false), 400.0, &[])
        );
        let mark = unicode
            .runs
            .iter()
            .find(|run| run.copy == "🎉")
            .expect("unicode emoji");
        assert!(mark.atomic);
        assert_eq!(
            selected_text(&unicode, mark.start, mark.start + mark.copy.len()),
            "🎉"
        );
        let across = selected_text(&unicode, 0, unicode.text.len());
        assert_eq!(across, "あ🎉い");
    }

    #[test]
    fn japanese_selection_stays_on_character_boundaries() {
        let body = selectable_message("d", "日本語", &mentions(&[], false), 400.0, &[]);
        assert_eq!(body.text, "日本語");
        // Japanese stays one run (per-character pieces drifted at fractional
        // display scales); offsets inside it land on character boundaries.
        let run = body.runs.iter().find(|run| run.copy == "日本語").expect("run");
        let offset = offset_at(&body, run.x + run.w / 3.0 * 1.25, run.y + 2.0);
        assert!(body.text.is_char_boundary(offset));
        assert_eq!(selected_text(&body, 0, offset), "日");
        assert_eq!(selected_text(&body, 0, body.text.len()), "日本語");
        assert!(!selection_rects(&body, 0, offset).is_empty());
    }

    #[test]
    fn a_click_on_a_link_keeps_the_target_and_the_label() {
        let lines = layout("[docs](https://example.com)", &mentions(&[], false), 400.0).unwrap();
        let body = body_from_lines(&lines, 400.0);
        assert_eq!(body.text, "docs");
        assert_eq!(href_at(&body, 0), "https://example.com");
        assert_eq!(href_at(&body, body.text.len()), "");
    }

    #[test]
    fn unc_path_is_a_link() {
        let lines = layout(r"see \\fileserver\share\docs\a.pdf end", &mentions(&[], false), 600.0).unwrap();
        let body = body_from_lines(&lines, 600.0);
        assert_eq!(href_at(&body, 4), r"unc:\\fileserver\share\docs\a.pdf");
    }

    #[test]
    fn partial_drag_inside_a_link_selects_exactly_that_text() {
        // Dragging across part of a UNC path or URL selects those
        // characters, not the whole link and not nothing: the run is
        // plain text for offset purposes, only the click is special.
        for text in [
            r"path here \\fileserver\share\docs\report-final.pdf end",
            "url here https://example.com/some/long/path/page.html end",
        ] {
            let lines = layout(text, &mentions(&[], false), 900.0).unwrap();
            let body = body_from_lines(&lines, 900.0);
            let run = body
                .runs
                .iter()
                .find(|run| !run.href.is_empty())
                .expect("link run");
            let anchor = offset_at(&body, run.x + run.w * 0.30, run.y + 2.0);
            let focus = offset_at(&body, run.x + run.w * 0.60, run.y + 2.0);
            let selected = selected_text(&body, anchor, focus);
            assert!(!selected.is_empty(), "{text}: empty selection");
            assert!(
                run.copy.contains(&selected) && selected.len() < run.copy.len(),
                "{text}: selected {selected:?} not a proper part of {:?}",
                run.copy
            );
            assert!(!selection_rects(&body, anchor, focus).is_empty());
            // Reverse drag copies the same text.
            assert_eq!(selected_text(&body, focus, anchor), selected);
        }
    }

    #[test]
    fn sharepoint_link_decodes_and_keeps_parentheses() {
        let url = "https://example.com/PC%E3%82%A2%E3%83%97%E3%83%AA(Win11).pdf?CT=1";
        let text = format!("[{url}]({url})");
        let lines = layout(&text, &mentions(&[], false), 200.0).unwrap();
        let body = body_from_lines(&lines, 200.0);
        assert!(body.text.contains("PCアプリ"), "{}", body.text);
        assert!(body.text.contains(".pdf"), "{}", body.text);
        assert!(!body.text.contains("%E3"), "{}", body.text);
        assert!(!body.text.contains("]("), "{}", body.text);
        assert_eq!(href_at(&body, 0), url);
        assert!(lines.len() > 1, "long link wraps");
    }

    fn assert_balanced_destination(styled: &str) {
        let mut rest = styled;
        let mut links = 0;
        while let Some(start) = rest.find("](") {
            let dest = &rest[start + 2..];
            let end = dest
                .find(')')
                .unwrap_or_else(|| panic!("unbalanced paren in {styled}"));
            let destination = &dest[..end];
            assert!(
                !destination
                    .chars()
                    .any(|c| matches!(c, '(' | ')' | '[' | ']' | '<' | '>' | '\\')),
                "destination {destination}"
            );
            links += 1;
            rest = &dest[end + 1..];
        }
        assert!(links > 0, "no link in {styled}");
        assert!(!rest.contains("]("), "literal ]( in {styled}");
    }

    #[test]
    fn parenthesized_urls_wrap_without_literal_markdown() {
        let bare = "https://example.com/a_(b)";
        let lines = layout(bare, &mentions(&[], false), 400.0).unwrap();
        assert_eq!(lines.len(), 1);
        let piece = &lines[0].pieces[0];
        assert_eq!(piece.href, bare);
        assert_eq!(
            piece.text,
            "[https://example\\.com/a\\_\\(b\\)](https://example.com/a_%28b%29)"
        );
        assert_balanced_destination(&piece.text);
        assert!(piece.w <= 400.0, "{}", piece.w);

        let url = "https://contoso.sharepoint.com/sites/dept/Shared%20Documents/PC%E3%82%A2%E3%83%97%E3%83%AA(Win11)%E6%97%A5%E6%9C%AC%E8%AA%9E/%E5%A0%B1%E5%91%8A%E6%9B%B8(final).pdf?CT=1234567890&web=1";
        let column = 180.0;
        let lines = layout(url, &mentions(&[], false), column).unwrap();
        assert!(lines.len() > 1, "long link wraps");
        let body = body_from_lines(&lines, column);
        assert!(body.text.contains("アプリ"), "{}", body.text);
        assert!(body.text.contains('('), "{}", body.text);
        assert!(!body.text.contains("]("), "{}", body.text);
        assert_eq!(href_at(&body, 0), url);
        for line in &lines {
            let width: f32 = line.pieces.iter().map(|piece| piece.w).sum();
            assert!(width <= column + 0.5, "line width {width}");
            for piece in &line.pieces {
                assert_eq!(piece.href, url);
                assert_balanced_destination(&piece.text);
            }
        }
    }

    #[test]
    fn wrapped_long_url_href_at_point_on_every_line() {
        // Exact SharePoint shape: percent-encoded Japanese, parentheses,
        // query. Hover/click must hit on every wrapped line, including the
        // tail of each piece (the offset there is past the piece).
        let url = "https://contoso.sharepoint.com/sites/dept/Shared%20Documents/PC%E3%82%A2%E3%83%97%E3%83%AA(Win11)%E6%97%A5%E6%9C%AC%E8%AA%9E/%E5%A0%B1%E5%91%8A%E6%9B%B8(final).pdf?CT=1234567890&web=1";
        let column = 220.0;
        let lines = layout(url, &mentions(&[], false), column).unwrap();
        assert!(lines.len() > 2, "long link wraps over several lines");
        let body = body_from_lines(&lines, column);
        let link_runs: Vec<_> = body.runs.iter().filter(|run| !run.href.is_empty()).collect();
        assert!(link_runs.len() > 2);
        for run in &link_runs {
            for frac in [0.02f32, 0.5, 0.98] {
                let x = run.x + run.w * frac;
                let y = run.y + run.h * 0.5;
                assert_eq!(href_at_point(&body, x, y), url, "run {run:?} frac {frac}");
            }
        }
        // Just past the last piece and above the first line: no link.
        let last = link_runs.last().unwrap();
        assert_eq!(href_at_point(&body, last.x + last.w + 4.0, last.y + 2.0), "");
        assert_eq!(href_at_point(&body, 4.0, -4.0), "");
    }

    #[test]
    fn unc_and_https_inside_a_japanese_sentence_are_links() {
        // No space before the path/URL: kana/kanji are Unicode alphanumeric,
        // which used to suppress link detection entirely.
        let lines = layout(
            r"資料は\\fileserver\share\docs\a.pdfです",
            &mentions(&[], false),
            600.0,
        )
        .unwrap();
        let body = body_from_lines(&lines, 600.0);
        let run = body
            .runs
            .iter()
            .find(|run| run.href.starts_with("unc:"))
            .expect("unc run");
        assert_eq!(run.href, r"unc:\\fileserver\share\docs\a.pdf");
        assert_eq!(
            href_at_point(&body, run.x + 2.0, run.y + 2.0),
            run.href.as_str()
        );

        let lines = layout(
            "こちらhttps://example.com/a_(b)。次へ",
            &mentions(&[], false),
            600.0,
        )
        .unwrap();
        let body = body_from_lines(&lines, 600.0);
        // Balanced paren kept, sentence 。 left outside the link.
        assert!(
            body.runs.iter().any(|run| run.href == "https://example.com/a_(b)"),
            "{:?}",
            body.runs.iter().map(|run| &run.href).collect::<Vec<_>>()
        );
        assert!(body.text.contains('。'), "{}", body.text);
    }

    #[test]
    fn italic_piece_uses_italic_advances() {
        let italic = layout("_MMMM_", &mentions(&[], false), 400.0).unwrap();
        let roman = layout("MMMM", &mentions(&[], false), 400.0).unwrap();
        let italic_w = italic[0].pieces[0].w;
        let roman_w = roman[0].pieces[0].w;
        let shaped = crate::fonts::shaped_width("MMMM", false, true, false).unwrap();
        let shaped_roman = crate::fonts::shaped_width("MMMM", false, false, false).unwrap();
        assert!(
            (italic_w - shaped).abs() < 0.05,
            "piece {italic_w} shaped {shaped}"
        );
        assert!(
            (roman_w - shaped_roman).abs() < 0.05,
            "roman piece {roman_w} shaped {shaped_roman}"
        );
        // Segoe UI italic is wider than roman. Noto Sans italic M is narrower.
        // The piece has to follow the italic face either way.
        if (shaped - shaped_roman).abs() >= 0.05 {
            assert!(
                (italic_w - shaped_roman).abs() >= 0.05,
                "italic piece {italic_w} used roman {shaped_roman}"
            );
        }
        let body = body_from_lines(&italic, 400.0);
        assert!(body.runs.iter().any(|run| run.italic && run.copy == "MMMM"));
        assert!(body_from_lines(&roman, 400.0)
            .runs
            .iter()
            .all(|run| !run.italic));
    }

    #[test]
    fn fenced_code_tokens_match_consolas_advances() {
        let line_text = "typeof(Foo).GetField(\"_bar\");";
        let lines = layout(
            &format!("```\n{line_text}\n```"),
            &mentions(&[], false),
            800.0,
        )
        .unwrap();
        let line = lines.iter().find(|line| line.code).expect("code line");
        let text: String = line
            .pieces
            .iter()
            .map(|piece| piece.text.as_str())
            .collect();
        assert_eq!(text, line_text);
        let mut content = 0.0;
        for piece in &line.pieces {
            if piece.text.is_empty() {
                continue;
            }
            let glyph = piece.w - piece.indent - piece.trail;
            let shaped =
                crate::fonts::shaped_width(&piece.text, piece.bold, piece.italic, true).unwrap();
            assert!(
                (glyph - shaped).abs() < 0.51,
                "{} glyph {glyph} shaped {shaped}",
                piece.text
            );
            content += glyph;
        }
        let chars = line_text.chars().count() as f32;
        let per = content / chars;
        // Consolas at 14px is ~7.7. A missing Consolas uses the monospace
        // substitute (DejaVu is ~8.4); either way there is no per-token floor.
        assert!(
            (per - 7.7).abs() < 0.85,
            "advance {per} content {content} chars {chars}"
        );
        let shaped = crate::fonts::shaped_width(line_text, false, false, true).unwrap();
        assert!(
            (content - shaped).abs() < 1.0,
            "content {content} shaped {shaped}"
        );
        let wide = layout("```\nあ漢\n```", &mentions(&[], false), 400.0).unwrap();
        let wide_line = wide.iter().find(|line| line.code).expect("wide");
        let wide_w: f32 = wide_line
            .pieces
            .iter()
            .map(|piece| piece.w - piece.indent - piece.trail)
            .sum();
        assert!((wide_w - 28.0).abs() < 0.6, "cjk code {wide_w}");
    }

    #[test]
    fn fenced_code_selection_hits_glyphs_and_keeps_the_source() {
        let block = "typeof(Foo).GetField(\"_bar\");\n  indented";
        let lines = layout(&format!("```\n{block}\n```"), &mentions(&[], false), 800.0).unwrap();
        let body = body_from_lines(&lines, 800.0);
        assert_eq!(body.text, block);
        let start = offset_at(&body, 0.0, body.runs[0].y + 1.0);
        let end = offset_at(&body, 100_000.0, body.runs.last().unwrap().y + 1.0);
        assert_eq!(selected_text(&body, start, end), block);

        let head = body
            .runs
            .iter()
            .find(|run| run.copy == "typeof")
            .expect("typeof");
        let at_type = offset_at(&body, head.x + head.w * 4.0 / 6.0, head.y + 1.0);
        assert_eq!(selected_text(&body, head.start, at_type), "type");

        let field = body
            .runs
            .iter()
            .find(|run| run.copy == "GetField")
            .expect("GetField");
        let at_get = offset_at(&body, field.x + field.w * 3.0 / 8.0, field.y + 1.0);
        assert_eq!(selected_text(&body, field.start, at_get), "Get");

        let line_end = offset_at(&body, 100_000.0, head.y + 1.0);
        let indented = body
            .runs
            .iter()
            .find(|run| run.copy.contains("indented"))
            .expect("indented");
        let at_word = offset_at(
            &body,
            indented.x + indented.w * 2.0 / indented.copy.chars().count() as f32,
            indented.y + 1.0,
        );
        assert_eq!(selected_text(&body, line_end, at_word), "\n  ");
        assert_eq!(
            selected_text(&body, at_word, indented.start + indented.copy.len()),
            "indented"
        );
        assert_eq!(
            selected_text(&body, indented.start, indented.start + indented.copy.len()),
            "  indented"
        );
    }

    #[test]
    fn a_real_name_chip_copies_the_source_token() {
        let names = [("alice".to_string(), "Alice".to_string())];
        let body = selectable_message("p", "hi @alice", &mentions(&names, true), 400.0, &[]);
        assert!(body.text.contains("@alice"));
        assert!(!body.text.contains("Alice"));
        let chip = body.runs.iter().find(|run| run.atomic).expect("chip");
        assert_eq!(chip.copy, "@alice");
    }
}
