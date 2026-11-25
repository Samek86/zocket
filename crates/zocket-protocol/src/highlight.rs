//! `packages/rocketchat-highlight-words` at tag 0.74.3.
//!
//! `highlightWords` runs on `message.html` after markdown (`renderMessage`,
//! priority `MEDIUM + 1`). A word matches on an ASCII boundary or the
//! punctuation class in `helper.js`, case-insensitively. The same word inside
//! an `http(s)` URL is put back, which is what the package tests assert.

use regex::Regex;

const OPEN: &str = "<span class=\"highlight-text\">";
const CLOSE: &str = "</span>";

/// The string `highlightWords` returns.
pub fn highlight_html(msg: &str, words: &[impl AsRef<str>]) -> String {
    let mut msg = msg.to_string();
    for word in words {
        let word = word.as_ref();
        if word.trim().is_empty() {
            continue;
        }
        let urls = url_matches(&msg, word);
        msg = paint(&msg, word);
        if !urls.is_empty() {
            msg = restore_urls(&msg, word, &urls);
        }
    }
    msg
}

/// Plain-text slices of [`highlight_html`]. Highlighted slices are the words
/// the span wraps. A message with no match is one unhighlighted slice.
pub fn highlight_parts(text: &str, words: &[impl AsRef<str>]) -> Vec<(String, bool)> {
    split_spans(&highlight_html(text, words))
}

fn boundary() -> &'static str {
    r#"(^|(?-u:\b)|[\s.,،'"+!?:-])"#
}

fn boundary_end() -> &'static str {
    r#"($|(?-u:\b)|[\s.,،'"+!?:-])"#
}

fn word_regex(word: &str) -> Option<Regex> {
    // The `regex` crate has no lookahead. `helper.js` rejects a match when the
    // text after it is still inside a tag (`[^<]*>`) or runs into a closing
    // tag (`[^<>]*</`). That check is [`lookahead_rejects`].
    let pattern = format!(
        "(?im){}({}){}",
        boundary(),
        regex::escape(word),
        boundary_end()
    );
    Regex::new(&pattern).ok()
}

/// `helper.js` `(?![^<]*>|[^<>]*</)`.
fn lookahead_rejects(after: &str) -> bool {
    if let Some(end) = after.find('>') {
        if !after[..end].contains('<') {
            return true;
        }
    }
    if let Some(end) = after.find("</") {
        if !after[..end].contains('<') && !after[..end].contains('>') {
            return true;
        }
    }
    false
}

fn paint(msg: &str, word: &str) -> String {
    let Some(re) = word_regex(word) else {
        return msg.to_string();
    };
    let mut out = String::new();
    let mut last = 0;
    for caps in re.captures_iter(msg) {
        let Some(whole) = caps.get(0) else {
            continue;
        };
        if lookahead_rejects(&msg[whole.end()..]) {
            continue;
        }
        out.push_str(&msg[last..whole.start()]);
        out.push_str(caps.get(1).map(|m| m.as_str()).unwrap_or(""));
        out.push_str(OPEN);
        out.push_str(caps.get(2).map(|m| m.as_str()).unwrap_or(""));
        out.push_str(CLOSE);
        out.push_str(caps.get(3).map(|m| m.as_str()).unwrap_or(""));
        last = whole.end();
    }
    out.push_str(&msg[last..]);
    out
}

fn url_regex(word: &str) -> Option<Regex> {
    // `helper.js` `checkHighlightedWordsInUrls`.
    let pattern = format!(
        r"(?i)https?://(www\.)?[-a-zA-Z0-9@:%._+~#=]{{2,256}}\.[a-z]{{2,6}}(?-u:\b)[-a-zA-Z0-9@:%_+.~#?&/=]*{}(?-u:\b)[-a-zA-Z0-9@:%_+.~#?&/=]*",
        regex::escape(word)
    );
    Regex::new(&pattern).ok()
}

fn url_matches(msg: &str, word: &str) -> Vec<String> {
    let Some(re) = url_regex(word) else {
        return Vec::new();
    };
    re.find_iter(msg)
        .map(|hit| hit.as_str().to_string())
        .collect()
}

fn restore_urls(msg: &str, word: &str, urls: &[String]) -> String {
    let mut msg = msg.to_string();
    let Some(inside) = Regex::new(&format!("(?i){}", regex::escape(word))).ok() else {
        return msg;
    };
    let wrapped = format!("{OPEN}{word}{CLOSE}");
    for url in urls {
        let marked = inside.replace_all(url, wrapped.as_str()).into_owned();
        let Ok(finder) = Regex::new(&format!("(?i){}", regex::escape(&marked))) else {
            continue;
        };
        msg = finder.replace(&msg, url.as_str()).into_owned();
    }
    msg
}

fn split_spans(html: &str) -> Vec<(String, bool)> {
    let mut out = Vec::new();
    let mut rest = html;
    while let Some(start) = rest.find(OPEN) {
        if start > 0 {
            out.push((rest[..start].to_string(), false));
        }
        let after = &rest[start + OPEN.len()..];
        let end = after.find(CLOSE).unwrap_or(after.len());
        if end > 0 {
            out.push((after[..end].to_string(), true));
        }
        rest = after.get(end + CLOSE.len()..).unwrap_or("");
    }
    if !rest.is_empty() || out.is_empty() {
        out.push((rest.to_string(), false));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{highlight_html, highlight_parts};

    #[test]
    fn highlights_a_whole_word_and_keeps_its_case() {
        assert_eq!(
            highlight_html("here is some word", &["word"]),
            "here is some <span class=\"highlight-text\">word</span>"
        );
        assert_eq!(
            highlight_html("Hello WORD", &["word"]),
            "Hello <span class=\"highlight-text\">WORD</span>"
        );
        assert_eq!(
            highlight_html("end word.", &["word"]),
            "end <span class=\"highlight-text\">word</span>."
        );
        // "words" is not the word "word".
        assert_eq!(highlight_html("words", &["word"]), "words");
    }

    #[test]
    fn leaves_the_word_alone_inside_a_url() {
        let one = "here we go https://somedomain.com/here-some.word/pulls more words after";
        assert_eq!(highlight_html(one, &["word"]), one);

        let two = "here https://somedomain.com/here-some-foo/pulls more words after http://www.domain.com/some.foo/bar words after";
        assert_eq!(highlight_html(two, &["foo"]), two);

        assert_eq!(
            highlight_html(
                "here we go https://somedomain.com/here-some.foo/pulls more foo after",
                &["foo"]
            ),
            "here we go https://somedomain.com/here-some.foo/pulls more <span class=\"highlight-text\">foo</span> after"
        );
    }

    #[test]
    fn parts_mark_only_the_word_outside_the_url() {
        let parts = highlight_parts(
            "here we go https://somedomain.com/here-some.foo/pulls more foo after",
            &["foo"],
        );
        let marked: Vec<&str> = parts
            .iter()
            .filter(|(_, on)| *on)
            .map(|(text, _)| text.as_str())
            .collect();
        assert_eq!(marked, ["foo"]);
        assert_eq!(
            parts
                .iter()
                .map(|(text, _)| text.as_str())
                .collect::<String>(),
            "here we go https://somedomain.com/here-some.foo/pulls more foo after"
        );
    }

    #[test]
    fn a_blank_word_and_an_empty_list_do_nothing() {
        assert_eq!(highlight_html("word", &[""]), "word");
        assert_eq!(highlight_html("word", &["  "]), "word");
        let parts = highlight_parts("plain", &[] as &[&str]);
        assert_eq!(parts, vec![("plain".into(), false)]);
    }

    #[test]
    fn japanese_words_match_between_spaces() {
        assert_eq!(
            highlight_html("こんにちは 会議 です", &["会議"]),
            "こんにちは <span class=\"highlight-text\">会議</span> です"
        );
    }
}
