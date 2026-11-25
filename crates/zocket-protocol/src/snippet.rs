//! Message snippets (`rocketchat-message-snippet` at 0.74.3).
//!
//! The menu row calls DDP `snippetMessage(message, filename)`. The server
//! wraps `msg` in a fence and writes a `message_snippeted` system message
//! whose link is `/snippet/:id/:name`. Download is
//! `GET /snippet/download/:id/:name`, and the body is `msg` with the outer
//! fence removed (`substr(3, length - 6)`).

use serde_json::{json, Value};

/// The row is hidden unless snippeting is on, the user may do it, they are
/// in the room, and this message is not already a snippet.
///
/// `Message_AllowSnippeting` defaults to false. `undefined`, `null`, and
/// `false` all hide the row. `snippet-message` defaults to owner, moderator,
/// and admin.
pub fn show_snippet_action(
    allow: bool,
    permitted: bool,
    subscribed: bool,
    snippeted: bool,
) -> bool {
    allow && permitted && subscribed && !snippeted
}

/// `filename === ''` keeps the dialog open with this exact string.
/// A name of only spaces is accepted. Cancel never reaches this check.
pub fn snippet_name_error(name: &str) -> Option<&'static str> {
    if name.is_empty() {
        Some("You need to write something!")
    } else {
        None
    }
}

/// SweetAlert success text. The title is `t('Nice')`, which is not a catalog
/// key, so the client shows `Nice`.
pub fn snippet_created_text(filename: &str) -> String {
    format!("Snippet '{filename}' created.")
}

/// `Meteor.call('snippetMessage', message, filename)`. The action sets
/// `snippeted` on the document before the call.
pub fn snippet_message_params(message: &Value, filename: &str) -> Value {
    let mut doc = message.clone();
    if let Some(obj) = doc.as_object_mut() {
        obj.insert("snippeted".into(), Value::Bool(true));
    }
    json!([doc, filename])
}

/// `GET /snippet/download/:id/:name`. The name is `encodeURIComponent`.
pub fn snippet_download_path(id: &str, name: &str) -> String {
    format!(
        "/snippet/download/{}/{}",
        encode_uri_component(id),
        encode_uri_component(name)
    )
}

/// The download handler strips three characters from each end of `msg`.
pub fn snippet_body(msg: &str) -> String {
    let chars: Vec<char> = msg.chars().collect();
    if chars.len() < 6 {
        return msg.to_string();
    }
    chars[3..chars.len() - 3].iter().collect()
}

/// `encodeURIComponent`: UTF-8 bytes, unescaped set from the ECMAScript spec.
pub fn encode_uri_component(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z'
            | b'a'..=b'z'
            | b'0'..=b'9'
            | b'-'
            | b'_'
            | b'.'
            | b'!'
            | b'~'
            | b'*'
            | b'\''
            | b'('
            | b')' => out.push(byte as char),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

pub fn decode_uri_component(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            if let Ok(byte) = u8::from_str_radix(
                std::str::from_utf8(&bytes[index + 1..index + 3]).unwrap_or(""),
                16,
            ) {
                out.push(byte);
                index += 3;
                continue;
            }
        }
        out.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// `message_snippeted` data: an anchor whose href is `/snippet/:id/:name`.
/// The visible sentence keeps `__snippetLink__` replaced by a markdown link
/// wrapped the way other system lines are italicized. `plain` is the copy text.
pub fn snippet_system(sentence: &str, name: &str, id: &str) -> (String, String) {
    let link = format!(
        "[{}](snippet:{}/{})",
        link_text(name),
        encode_uri_component(id),
        encode_uri_component(name)
    );
    let plain = sentence.replace("__snippetLink__", name);
    let markdown = format!("*{}*", sentence.replace("__snippetLink__", &link));
    (markdown, plain)
}

/// `snippet:id/name` from the system-message link. `None` for any other URL.
pub fn parse_snippet_link(url: &str) -> Option<(String, String)> {
    let rest = url.strip_prefix("snippet:")?;
    let (id, name) = rest.split_once('/').unwrap_or((rest, ""));
    if id.is_empty() {
        return None;
    }
    Some((decode_uri_component(id), decode_uri_component(name)))
}

fn link_text(name: &str) -> String {
    let mut out = String::new();
    for ch in name.chars() {
        if matches!(ch, '\\' | '[' | ']') {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ddp::method_call;

    #[test]
    fn menu_follows_the_setting_permission_and_snippeted_flag() {
        assert!(!show_snippet_action(false, true, true, false));
        assert!(!show_snippet_action(true, false, true, false));
        assert!(!show_snippet_action(true, true, false, false));
        assert!(!show_snippet_action(true, true, true, true));
        assert!(show_snippet_action(true, true, true, false));
        assert_eq!(snippet_name_error(""), Some("You need to write something!"));
        assert_eq!(snippet_name_error("  "), None);
        assert_eq!(snippet_name_error("notes.rs"), None);
        assert_eq!(
            snippet_created_text("notes.rs"),
            "Snippet 'notes.rs' created."
        );
    }

    #[test]
    fn call_download_and_system_link_match_0743() {
        let message = json!({"_id": "m1", "rid": "ROOM", "msg": "hello"});
        assert_eq!(
            method_call(
                "c1",
                "snippetMessage",
                snippet_message_params(&message, "notes.rs")
            ),
            json!({
                "msg": "method",
                "id": "c1",
                "method": "snippetMessage",
                "params": [{"_id": "m1", "rid": "ROOM", "msg": "hello", "snippeted": true}, "notes.rs"]
            })
        );
        assert_eq!(
            snippet_download_path("m1", "notes.rs"),
            "/snippet/download/m1/notes.rs"
        );
        assert_eq!(
            snippet_download_path("m1", "a b.rs"),
            "/snippet/download/m1/a%20b.rs"
        );
        assert_eq!(snippet_body("```hello```"), "hello");
        assert_eq!(snippet_body("```日本語```"), "日本語");
        assert_eq!(snippet_body("hi"), "hi");

        let (markdown, plain) = snippet_system("Created a snippet __snippetLink__", "a b.rs", "m1");
        assert_eq!(plain, "Created a snippet a b.rs");
        assert_eq!(
            markdown,
            "*Created a snippet [a b.rs](snippet:m1/a%20b.rs)*"
        );
        assert_eq!(
            parse_snippet_link("snippet:m1/a%20b.rs"),
            Some(("m1".into(), "a b.rs".into()))
        );
        assert_eq!(parse_snippet_link("https://example.com"), None);
    }
}
