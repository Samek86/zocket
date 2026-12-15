//! Rocket.Chat 0.74.3 message markup (packages/rocketchat-markdown "original"
//! parser and rocketchat-mentions) rewritten as the CommonMark subset that
//! Slint's `StyledText` draws.
//!
//! 0.74.3 rules: `*bold*`, `_italic_`, `~strike~`, `` `code` ``, ```` ``` ```` blocks,
//! `[text](url)`, `<url|text>`, bare http(s) links, `@user` mentions and
//! `:shortname:` emoji. Everything else is literal text.

const MENTION: &str = "#13679a";
const MENTION_ME: &str = "#f5455c";

pub(crate) fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if matches!(
            c,
            '\\' | '`'
                | '*'
                | '_'
                | '{'
                | '}'
                | '['
                | ']'
                | '('
                | ')'
                | '#'
                | '+'
                | '-'
                | '.'
                | '!'
                | '<'
                | '>'
                | '|'
                | '~'
                | '&'
        ) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// Emoji shortnames (`:thumbsup:`) to the character the emoji font draws.
pub fn emoji(shortname: &str) -> Option<&'static str> {
    let name = shortname.trim_matches(':');
    emojis::get_by_shortcode(name)
        .or_else(|| emojis::get_by_shortcode(&name.replace('-', "_")))
        .map(|e| e.as_str())
}

pub struct Mentions<'a> {
    pub me: &'a str,
    /// `(username, display name)` from the message `mentions` field.
    pub names: &'a [(String, String)],
    /// Channel names from the message `channels` field, without `#`.
    pub channels: &'a [String],
    pub use_real_name: bool,
    /// `UTF8_Names_Validation`, the character class the 0.74.3 mention regex uses.
    pub pattern: &'a str,
    /// `useEmojis`. Off leaves `:shortcode:` as text (`emojiParser` returns early).
    pub emojis: bool,
    /// Message bodies highlight `@user`. Room info uses `RocketChatMarkdown`,
    /// which does not run the mentions pass, so this stays false there.
    pub at_mentions: bool,
}

/// Converts one message body. Newlines stay line breaks.
pub fn to_styled(text: &str, mentions: &Mentions) -> String {
    let mut out = String::new();
    let mut in_block = false;
    for (index, line) in text.split('\n').enumerate() {
        if line.trim_start().starts_with("```") {
            in_block = !in_block;
            let rest = line.trim_start().trim_start_matches("```");
            if !rest.trim().is_empty() {
                if index > 0 {
                    out.push_str("  \n");
                }
                out.push('`');
                out.push_str(&rest.replace('`', "'"));
                out.push('`');
            }
            continue;
        }
        if index > 0 && !out.is_empty() {
            out.push_str("  \n");
        }
        if in_block {
            if !line.is_empty() {
                out.push('`');
                out.push_str(&line.replace('`', "'"));
                out.push('`');
            }
        } else {
            out.push_str(&inline(line, mentions));
        }
    }
    out
}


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

fn link_label(label: &str) -> String {
    if label.starts_with("http://") || label.starts_with("https://") {
        percent_decode(label)
    } else {
        label.to_string()
    }
}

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

fn inline(line: &str, mentions: &Mentions) -> String {
    let chars: Vec<char> = line.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    let mut plain = String::new();
    let flush = |plain: &mut String, out: &mut String| {
        if !plain.is_empty() {
            out.push_str(&escape(plain));
            plain.clear();
        }
    };
    while i < chars.len() {
        let c = chars[i];
        let rest: String = chars[i..].iter().collect();
        let boundary = i == 0 || !chars[i - 1].is_alphanumeric();
        if c == '`' {
            if let Some(end) = chars[i + 1..].iter().position(|x| *x == '`') {
                flush(&mut plain, &mut out);
                let code: String = chars[i + 1..i + 1 + end].iter().collect();
                if !code.is_empty() {
                    out.push('`');
                    out.push_str(&code);
                    out.push('`');
                }
                i += end + 2;
                continue;
            }
        }
        if (c == '*' || c == '~') && boundary && chars.get(i + 1) == Some(&c) {
            let close = (i + 2..chars.len().saturating_sub(1))
                .find(|&j| chars[j] == c && chars[j + 1] == c);
            if let Some(j) = close {
                let inner: String = chars[i + 2..j].iter().collect();
                if !inner.trim().is_empty() && !inner.starts_with(' ') && !inner.ends_with(' ') {
                    flush(&mut plain, &mut out);
                    let marker = if c == '*' { "**" } else { "~~" };
                    out.push_str(marker);
                    out.push_str(&inline(&inner, mentions));
                    out.push_str(marker);
                    i = j + 2;
                    continue;
                }
            }
        }
        if (c == '*' || c == '_' || c == '~') && boundary {
            if let Some(end) = chars[i + 1..].iter().position(|x| *x == c) {
                let inner: String = chars[i + 1..i + 1 + end].iter().collect();
                let after_ok = chars
                    .get(i + 2 + end)
                    .map(|n| !n.is_alphanumeric())
                    .unwrap_or(true);
                if !inner.trim().is_empty()
                    && !inner.starts_with(' ')
                    && !inner.ends_with(' ')
                    && after_ok
                {
                    flush(&mut plain, &mut out);
                    let marker = match c {
                        '*' => "**",
                        '_' => "*",
                        _ => "~~",
                    };
                    out.push_str(marker);
                    out.push_str(&inline(&inner, mentions));
                    out.push_str(marker);
                    i += end + 2;
                    continue;
                }
            }
        }
        if c == '[' {
            if let Some(close) = rest.find("](") {
                if let Some(end) = link_target_end(&rest, close + 1) {
                    let label = &rest[1..close];
                    let url = &rest[close + 2..end];
                    if url.starts_with("http") {
                        flush(&mut plain, &mut out);
                        out.push_str(&format!(
                            "[{}]({})",
                            escape(&link_label(label)),
                            url.replace(')', "%29")
                        ));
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
                out.push_str(&format!("[{}]({})", escape(&link_label(label)), url.replace(')', "%29")));
                i += rest[..end + 1].chars().count();
                continue;
            }
        }
        if boundary && (rest.starts_with("http://") || rest.starts_with("https://")) {
            let url: String = rest.chars().take_while(|x| !x.is_whitespace()).collect();
            flush(&mut plain, &mut out);
            out.push_str(&format!("[{}]({})", escape(&percent_decode(&url)), url.replace(')', "%29")));
            i += url.chars().count();
            continue;
        }
        if c == '@' && boundary && mentions.at_mentions {
            let name: String = chars[i + 1..]
                .iter()
                .take_while(|x| x.is_alphanumeric() || matches!(x, '.' | '_' | '-'))
                .collect();
            let known = mentions.names.iter().find(|(user, _)| user == &name);
            if known.is_some() || name == "all" || name == "here" {
                flush(&mut plain, &mut out);
                let shown = match known {
                    Some((_, real)) if mentions.use_real_name && !real.is_empty() => real.clone(),
                    _ => name.clone(),
                };
                let color = if name == mentions.me || name == "all" || name == "here" {
                    MENTION_ME
                } else {
                    MENTION
                };
                out.push_str(&format!(
                    "<font color=\"{color}\">**{}**</font>",
                    escape(&shown)
                ));
                i += 1 + name.chars().count();
                continue;
            }
        }
        if c == ':' && mentions.emojis {
            if let Some(end) = chars[i + 1..].iter().position(|x| *x == ':') {
                let name: String = chars[i + 1..i + 1 + end].iter().collect();
                if !name.is_empty()
                    && name
                        .chars()
                        .all(|x| x.is_ascii_alphanumeric() || matches!(x, '_' | '-' | '+'))
                {
                    if let Some(glyph) = emoji(&name) {
                        plain.push_str(glyph);
                        i += end + 2;
                        continue;
                    }
                }
            }
        }
        plain.push(c);
        i += 1;
    }
    flush(&mut plain, &mut out);
    out
}

/// `<em>x</em>` in the i18n system-message templates becomes bold.
pub fn system(template: &str) -> String {
    let mut out = String::new();
    let mut rest = template;
    while let Some(start) = rest.find("<em>") {
        out.push_str(&escape(&rest[..start]));
        let after = &rest[start + 4..];
        let end = after.find("</em>").unwrap_or(after.len());
        out.push_str("**");
        out.push_str(&escape(&after[..end]));
        out.push_str("**");
        rest = after.get(end + 5..).unwrap_or("");
    }
    out.push_str(&escape(rest));
    format!("*{out}*")
}

#[cfg(test)]
mod tests {
    use super::{emoji, system, to_styled, Mentions};

    fn plain() -> Mentions<'static> {
        Mentions {
            me: "admin",
            names: &[],
            channels: &[],
            use_real_name: false,
            pattern: "[0-9a-zA-Z-_.]+",
            emojis: true,
            at_mentions: true,
        }
    }

    #[test]
    fn rocketchat_markup_becomes_commonmark() {
        assert_eq!(
            to_styled("*太字* と _斜体_ と `code`", &plain()),
            "**太字** と *斜体* と `code`"
        );
        assert_eq!(to_styled("~消す~", &plain()), "~~消す~~");
        assert_eq!(to_styled("**太字** と ~~消す~~", &plain()), "**太字** と ~~消す~~");
        assert_eq!(to_styled("2*3*4", &plain()), "2\\*3\\*4");
        assert_eq!(to_styled("a.b", &plain()), "a\\.b");
    }

    #[test]
    fn newlines_and_links() {
        assert_eq!(to_styled("one\ntwo", &plain()), "one  \ntwo");
        assert_eq!(
            to_styled("see https://example.com/x", &plain()),
            "see [https://example\\.com/x](https://example.com/x)"
        );
        assert_eq!(
            to_styled("<https://example.com|site>", &plain()),
            "[site](https://example.com)"
        );
    }

    #[test]
    fn mentions_use_real_names() {
        let names = [("admin".to_string(), "Local Admin".to_string())];
        let mentions = Mentions {
            me: "admin",
            names: &names,
            channels: &[],
            use_real_name: true,
            pattern: "[0-9a-zA-Z-_.]+",
            emojis: true,
            at_mentions: true,
        };
        assert_eq!(
            to_styled("@admin レビュー", &mentions),
            "<font color=\"#f5455c\">**Local Admin**</font> レビュー"
        );
    }

    #[test]
    fn emoji_shortnames() {
        assert_eq!(emoji(":thumbsup:"), Some("👍"));
        assert_eq!(to_styled(":tada: done", &plain()), "🎉 done");
        let mut off = plain();
        off.emojis = false;
        assert_eq!(to_styled(":tada: done", &off), ":tada: done");
    }

    #[test]
    fn room_info_markdown_leaves_mentions_and_emoji_as_text() {
        let mut info = plain();
        info.at_mentions = false;
        info.emojis = false;
        assert_eq!(
            to_styled("*topic* @all :tada:", &info),
            "**topic** @all :tada:"
        );
    }

    #[test]
    fn system_templates() {
        assert_eq!(
            system("<em>admin</em> がユーザー"),
            "***admin** がユーザー*"
        );
    }
}
