//! Custom emoji as the 0.74.3 client loads them.
//!
//! `packages/rocketchat-emoji-custom/client/lib/emojiCustom.js` calls
//! `listEmojiCustom` with no arguments once the user is logged in
//! (`call('listEmojiCustom')`). The server method
//! (`packages/rocketchat-emoji-custom/server/methods/listEmojiCustom.js`)
//! returns every `custom_emoji` document. REST `GET /api/v1/emoji-custom`
//! calls the same method and wraps the rows in `{ emojis }`.
//!
//! Each image is `GET /emoji-custom/{encodeURIComponent(name)}.{extension}`
//! (`getEmojiUrlFromName` in that client file).

use serde_json::{json, Value};

use crate::{Error, Session};

/// One row from `listEmojiCustom`: `name`, `aliases`, `extension`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomEmoji {
    pub name: String,
    pub aliases: Vec<String>,
    pub extension: String,
}

/// DDP params for `call('listEmojiCustom')`: the client sends no arguments.
pub fn list_emoji_custom_params() -> Value {
    json!([])
}

/// DDP `listEmojiCustom`. The result is the document array, or a REST body
/// `{ emojis }` if a caller passes that through [`parse_emoji_custom`].
pub fn list_emoji_custom(session: &impl Session) -> Result<Vec<CustomEmoji>, Error> {
    let value = session.call("listEmojiCustom", list_emoji_custom_params())?;
    Ok(parse_emoji_custom(&value))
}

/// Accepts the DDP result (a JSON array) and the REST `{ emojis }` body.
pub fn parse_emoji_custom(value: &Value) -> Vec<CustomEmoji> {
    let Some(list) = emoji_rows(value) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in list {
        let Some(emoji) = one_emoji(item) else {
            continue;
        };
        if out
            .iter()
            .any(|existing: &CustomEmoji| existing.name == emoji.name)
        {
            continue;
        }
        out.push(emoji);
    }
    out
}

/// Path the 0.74.3 client requests for one custom emoji image.
pub fn emoji_asset_path(emoji: &CustomEmoji) -> String {
    format!(
        "/emoji-custom/{}.{}",
        encode_uri_component(&emoji.name),
        emoji.extension
    )
}

fn emoji_rows(value: &Value) -> Option<&Vec<Value>> {
    value
        .as_array()
        .or_else(|| value.get("emojis").and_then(|v| v.as_array()))
}

fn one_emoji(item: &Value) -> Option<CustomEmoji> {
    let name = item.get("name").and_then(|v| v.as_str())?;
    let name = name.trim().trim_matches(':');
    if name.is_empty() || name.chars().any(|ch| ch.is_whitespace()) {
        return None;
    }
    let extension = item.get("extension").and_then(|v| v.as_str()).unwrap_or("");
    let extension = extension.trim().trim_start_matches('.');
    if extension.is_empty()
        || extension
            .chars()
            .any(|ch| ch.is_whitespace() || matches!(ch, '/' | '\\' | '?' | '#'))
    {
        return None;
    }
    Some(CustomEmoji {
        name: name.to_string(),
        aliases: aliases_from(item.get("aliases"), name),
        extension: extension.to_string(),
    })
}

fn aliases_from(value: Option<&Value>, name: &str) -> Vec<String> {
    let mut raw = Vec::new();
    match value {
        Some(Value::Array(items)) => {
            for item in items {
                if let Some(text) = item.as_str() {
                    raw.push(text.to_string());
                }
            }
        }
        Some(Value::String(text)) => {
            raw.extend(
                text.split(|ch: char| ch.is_whitespace() || ch == ',')
                    .map(str::to_string),
            );
        }
        _ => {}
    }
    let mut out = Vec::new();
    for alias in raw {
        let alias = alias.trim().trim_matches(':').to_string();
        if alias.is_empty() || alias == name || out.iter().any(|have| have == &alias) {
            continue;
        }
        out.push(alias);
    }
    out
}

/// `encodeURIComponent`: leave `A-Z a-z 0-9 - _ . ! ~ * ' ( )` as they are.
fn encode_uri_component(text: &str) -> String {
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

#[cfg(test)]
mod tests {
    use super::{emoji_asset_path, list_emoji_custom_params, parse_emoji_custom, CustomEmoji};
    use serde_json::json;

    fn parrot() -> CustomEmoji {
        CustomEmoji {
            name: "party_parrot".into(),
            aliases: vec!["parrot".into()],
            extension: "gif".into(),
        }
    }

    #[test]
    fn call_sends_no_arguments() {
        assert_eq!(list_emoji_custom_params(), json!([]));
    }

    #[test]
    fn ddp_result_is_the_document_array() {
        let value = json!([
            {
                "_id": "1",
                "name": "party_parrot",
                "aliases": ["parrot", "parrot", ":party_parrot:"],
                "extension": "gif"
            },
            { "name": "にこ", "aliases": "wave, にこ", "extension": ".png" }
        ]);
        let list = parse_emoji_custom(&value);
        assert_eq!(list[0], parrot());
        assert_eq!(list[1].name, "にこ");
        assert_eq!(list[1].aliases, vec!["wave".to_string()]);
        assert_eq!(list[1].extension, "png");
    }

    #[test]
    fn rest_body_uses_the_emojis_field() {
        let value = json!({
            "emojis": [{ "name": "party_parrot", "aliases": ["parrot"], "extension": "gif" }],
            "success": true
        });
        assert_eq!(parse_emoji_custom(&value), vec![parrot()]);
    }

    #[test]
    fn skips_rows_without_a_usable_name_or_extension() {
        let value = json!([
            { "aliases": ["x"], "extension": "png" },
            { "name": "spaced name", "extension": "png" },
            { "name": "noext" },
            { "name": "bad", "extension": "a/b" },
            { "name": "ok", "extension": "png" }
        ]);
        let list = parse_emoji_custom(&value);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].name, "ok");
    }

    #[test]
    fn asset_path_matches_the_client_url() {
        assert_eq!(
            emoji_asset_path(&parrot()),
            "/emoji-custom/party_parrot.gif"
        );
        let niko = CustomEmoji {
            name: "にこ".into(),
            aliases: vec![],
            extension: "png".into(),
        };
        assert_eq!(
            emoji_asset_path(&niko),
            "/emoji-custom/%E3%81%AB%E3%81%93.png"
        );
    }
}
