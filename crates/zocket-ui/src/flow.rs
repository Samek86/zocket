//! Message runs for the 0.74.3 mention chips and emojione images.
//!
//! Plain messages stay on `markdown::to_styled` so their line breaks do not
//! move. A message is laid out here only when it has a mention chip or an
//! emoji. Mention boundaries follow `packages/rocketchat-mentions` (`@user`
//! after the start of a line or whitespace, and only when the user is in
//! `message.mentions`; `@all` and `@here` always). Emoji shortcodes and
//! unicode sequences follow emojione, including the "emoji only" 44px size.

use crate::emoji;
use crate::markdown::{self, Mentions};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Text,
    Emoji,
    Mention,
    Break,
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
        }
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
        }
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
}

pub struct Line {
    pub pieces: Vec<Piece>,
    pub big: bool,
}

/// `None` when the message has no chip and no emoji, so the caller keeps the
/// single `StyledText` path.
pub fn layout(text: &str, mentions: &Mentions, width: f32) -> Option<Vec<Line>> {
    let mut spans = parse_message(text, mentions);
    if !spans
        .iter()
        .any(|span| span.kind != Kind::Text && span.kind != Kind::Break)
    {
        return None;
    }
    let emoji_only = spans.iter().all(|span| match span.kind {
        Kind::Emoji => true,
        Kind::Break => true,
        Kind::Text => span.text.trim().is_empty(),
        Kind::Mention => false,
    }) && spans.iter().any(|span| span.kind == Kind::Emoji);
    if emoji_only {
        for span in &mut spans {
            if span.kind == Kind::Emoji {
                span.big = true;
            }
        }
    }
    Some(wrap(&spans, width.max(40.0)))
}

fn parse_message(text: &str, mentions: &Mentions) -> Vec<Span> {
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
        out.extend(parse_line(line, mentions, &Mode::normal()));
    }
    out
}

fn parse_line(line: &str, mentions: &Mentions, mode: &Mode) -> Vec<Span> {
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
                    out.extend(parse_line(&inner, mentions, &inner_mode));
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
                        out.extend(parse_line(label, mentions, &inner_mode));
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
                if !name.is_empty()
                    && name
                        .chars()
                        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '+'))
                {
                    if let Some((col, row)) = emoji::glyph(&name) {
                        flush(&mut plain, &mut out);
                        out.push(Span::emoji(col, row));
                        i += end + 2;
                        continue;
                    }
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
    for span in spans {
        if span.kind == Kind::Text && span.text.is_empty() {
            continue;
        }
        pieces.push(Piece {
            kind: match span.kind {
                Kind::Emoji => "emoji",
                Kind::Mention => "mention",
                _ => "text",
            },
            text: match span.kind {
                Kind::Text => styled(span),
                _ => span.text.clone(),
            },
            mention: span.mention,
            col: i32::from(span.col),
            row: i32::from(span.row),
            big: span.big,
        });
    }
    Line { pieces, big }
}

fn styled(span: &Span) -> String {
    if span.code {
        return format!("`{}`", span.text.replace('`', "'"));
    }
    let mut body = markdown::escape(&span.text);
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
        Kind::Mention => text_width(&span.text, true, false) + 8.0,
        Kind::Text => text_width(&span.text, span.bold, span.code),
        Kind::Break => 0.0,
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

// Noto Sans 14px advances, in hundredths of a pixel. 0..31 are zero.
const REGULAR: [u16; 128] = [
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    364, 377, 571, 904, 801, 1163, 1025, 315, 420, 420, 771, 801, 375, 451, 375, 521, 801, 801,
    801, 801, 801, 801, 801, 801, 801, 801, 375, 375, 801, 801, 801, 608, 1259, 895, 910, 885,
    1022, 778, 727, 1019, 1037, 475, 382, 867, 734, 1270, 1064, 1093, 847, 1093, 871, 769, 778,
    1023, 840, 1302, 820, 792, 801, 461, 521, 461, 801, 622, 393, 785, 861, 672, 861, 790, 482,
    861, 865, 361, 361, 748, 361, 1309, 865, 847, 861, 861, 578, 671, 505, 865, 711, 1100, 741,
    714, 658, 532, 771, 532, 801, 0,
];

const BOLD: [u16; 128] = [
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    364, 395, 671, 904, 801, 1263, 1050, 372, 475, 475, 759, 801, 399, 448, 393, 581, 801, 801,
    801, 801, 801, 801, 801, 801, 801, 801, 393, 399, 801, 801, 801, 668, 1257, 969, 931, 899,
    1025, 784, 769, 1014, 1071, 545, 463, 930, 783, 1320, 1138, 1107, 869, 1107, 918, 771, 808,
    1058, 910, 1354, 938, 876, 811, 463, 581, 463, 801, 575, 511, 839, 885, 722, 885, 836, 542,
    885, 910, 419, 417, 868, 417, 1365, 910, 875, 885, 885, 626, 703, 608, 910, 799, 1198, 809,
    799, 690, 552, 771, 552, 801, 0,
];

#[cfg(test)]
mod tests {
    use super::layout;
    use crate::markdown::Mentions;

    fn mentions(names: &[(String, String)], real: bool) -> Mentions<'_> {
        Mentions {
            me: "admin",
            names,
            channels: &[],
            use_real_name: real,
            pattern: "[0-9a-zA-Z-_.]+",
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
}
