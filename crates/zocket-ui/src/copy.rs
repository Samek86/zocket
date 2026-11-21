/// Clipboard text for one message. A multi-line body stays one block.
pub fn copy_message(sender: &str, time: &str, body: &str) -> String {
    format!("{sender} {time}\n{body}")
}

/// Clipboard text for the open room, one message after another.
pub fn copy_transcript(lines: &[(String, String, String)]) -> String {
    let mut out = String::new();
    for (sender, time, body) in lines {
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(sender);
        out.push(' ');
        out.push_str(time);
        out.push('\n');
        out.push_str(body);
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{copy_message, copy_transcript};

    #[test]
    fn one_message_keeps_every_line() {
        assert_eq!(
            copy_message("admin", "03:21", "one\ntwo"),
            "admin 03:21\none\ntwo"
        );
    }

    #[test]
    fn transcript_separates_messages() {
        let text = copy_transcript(&[
            ("admin".into(), "03:21".into(), "one\ntwo".into()),
            ("tester".into(), "03:22".into(), "next".into()),
        ]);
        assert!(text.contains("admin 03:21\none\ntwo\n"));
        assert!(text.contains("tester 03:22\nnext\n"));
    }
}
