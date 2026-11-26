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

/// One admin row (`adminEmoji.js` `customemoji()`). `aliases` is the Blaze
/// `{{aliases}}` text: an array's `toString()` joins with commas and no spaces.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdminEmoji {
    pub id: String,
    pub name: String,
    pub aliases: String,
    pub extension: String,
}

/// `subscribe('fullEmojiData', '', limit)`. The search box never goes in the
/// publication filter; `adminEmoji.js` always passes `''` and filters the
/// loaded window locally.
pub fn full_emoji_data_params(limit: i64) -> Value {
    json!(["", limit])
}

/// `adminEmoji.js` `customemoji()` plus `hasMore`.
///
/// Names sort ascending (`{ name: 1 }`). A trimmed filter is a case-insensitive
/// substring of the name or any alias (`escapeRegExp` + `i`, so `.` is literal).
/// The list is capped at `limit`. `more` is true when that cap is full, which
/// is how the template decides Load more (`limit === rows.length`).
pub fn admin_emoji_list(docs: &[Value], filter: &str, limit: usize) -> (Vec<AdminEmoji>, bool) {
    let filter = filter.trim();
    let mut rows: Vec<AdminEmoji> = docs
        .iter()
        .filter(|doc| filter.is_empty() || emoji_doc_matches(doc, filter))
        .filter_map(admin_emoji)
        .collect();
    rows.sort_by(|left, right| left.name.cmp(&right.name).then(left.id.cmp(&right.id)));
    let more = limit > 0 && rows.len() >= limit;
    rows.truncate(limit);
    (rows, more)
}

fn admin_emoji(doc: &Value) -> Option<AdminEmoji> {
    let id = doc
        .get("_id")
        .and_then(|value| value.as_str())
        .unwrap_or("");
    if id.is_empty() {
        return None;
    }
    let name = doc
        .get("name")
        .and_then(|value| value.as_str())
        .unwrap_or("");
    let extension = doc
        .get("extension")
        .and_then(|value| value.as_str())
        .unwrap_or("");
    Some(AdminEmoji {
        id: id.to_string(),
        name: name.to_string(),
        aliases: alias_label(doc.get("aliases")),
        extension: extension.to_string(),
    })
}

fn alias_label(value: Option<&Value>) -> String {
    match value {
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(|item| item.as_str())
            .collect::<Vec<_>>()
            .join(","),
        Some(Value::String(text)) => text.clone(),
        _ => String::new(),
    }
}

/// Mongo `{ name: regex }` or `{ aliases: regex }` matches the name or one
/// array element. The joined `a,b` text is not itself a search field.
fn emoji_doc_matches(doc: &Value, filter: &str) -> bool {
    let name = doc
        .get("name")
        .and_then(|value| value.as_str())
        .unwrap_or("");
    if contains_ci(name, filter) {
        return true;
    }
    match doc.get("aliases") {
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(|item| item.as_str())
            .any(|alias| contains_ci(alias, filter)),
        Some(Value::String(text)) => contains_ci(text, filter),
        _ => false,
    }
}

fn contains_ci(hay: &str, needle: &str) -> bool {
    hay.to_lowercase().contains(&needle.to_lowercase())
}

/// Fields `emojiEdit.js` reads before `insertOrUpdateEmoji`.
#[derive(Debug, Clone, Copy)]
pub struct EmojiDraft<'a> {
    /// Empty when the form is adding.
    pub id: &'a str,
    pub previous_name: &'a str,
    pub previous_extension: &'a str,
    pub name: &'a str,
    pub aliases: &'a str,
    /// Empty when the file input has nothing. The extension is `name.split('.').pop()`.
    pub file_name: &'a str,
    /// `File.type`. The form accepts `/image\/.+/` only.
    pub file_type: &'a str,
}

/// Why `emojiEdit.validate` refuses to call the method.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmojiFormError {
    /// i18n keys passed to `error-the-field-is-required` (`Name`, then `Image`).
    pub missing: Vec<&'static str>,
    pub bad_type: bool,
}

/// The object `insertOrUpdateEmoji` receives. Colons stay; the server strips them.
#[derive(Debug, Clone, PartialEq)]
pub struct EmojiPrepared {
    pub data: Value,
    pub new_file: bool,
}

/// Client checks in `emojiEdit.validate`, then the object `save` sends.
///
/// Name and aliases are trimmed only. A create with no file asks for Image.
/// A file whose type is not `image/` plus at least one more character is
/// `error-invalid-file-type`. Both failures are reported together.
pub fn prepare_emoji(draft: &EmojiDraft<'_>) -> Result<EmojiPrepared, EmojiFormError> {
    let name = draft.name.trim();
    let aliases = draft.aliases.trim();
    let mut missing = Vec::new();
    if name.is_empty() {
        missing.push("Name");
    }
    let new_file = !draft.file_name.is_empty();
    if draft.id.is_empty() && !new_file {
        missing.push("Image");
    }
    let bad_type = new_file && !is_image_type(draft.file_type);
    if !missing.is_empty() || bad_type {
        return Err(EmojiFormError { missing, bad_type });
    }
    let mut data = serde_json::Map::new();
    if !draft.id.is_empty() {
        data.insert("_id".into(), json!(draft.id));
        data.insert("previousName".into(), json!(draft.previous_name));
        data.insert("extension".into(), json!(draft.previous_extension));
        data.insert("previousExtension".into(), json!(draft.previous_extension));
    }
    data.insert("name".into(), json!(name));
    data.insert("aliases".into(), json!(aliases));
    data.insert("newFile".into(), json!(new_file));
    if new_file {
        data.insert("extension".into(), json!(file_extension(draft.file_name)));
    }
    Ok(EmojiPrepared {
        data: Value::Object(data),
        new_file,
    })
}

/// `FileReader.readAsBinaryString`: each byte becomes a code point 0–255.
/// `uploadEmojiCustom` does `new Buffer(binaryContent, 'binary')`.
pub fn upload_emoji_custom_params(bytes: &[u8], content_type: &str, emoji: &Value) -> Value {
    let binary: String = bytes.iter().copied().map(char::from).collect();
    json!([binary, content_type, emoji])
}

/// `deleteEmojiCustom(_id)`.
pub fn delete_emoji_custom_params(id: &str) -> Value {
    json!([id])
}

/// One `stream-notify-logged` event (`Notifications.onLogged`).
///
/// `updateEmojiCustom` and `deleteEmojiCustom` carry `{ emojiData }`.
/// `updateAvatar` carries `{ username }`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoggedNotice {
    UpdateEmoji(EmojiChange),
    DeleteEmoji(EmojiChange),
    UpdateAvatar(String),
}

/// `emojiData` on a logged emoji event. `previous_name` is empty on create and delete.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmojiChange {
    pub name: String,
    pub aliases: Vec<String>,
    pub extension: String,
    pub previous_name: String,
}

pub fn logged_event(event: &str, args: &[Value]) -> Option<LoggedNotice> {
    let body = args.first()?;
    match event {
        "updateEmojiCustom" => Some(LoggedNotice::UpdateEmoji(emoji_change(
            body.get("emojiData")?,
        )?)),
        "deleteEmojiCustom" => Some(LoggedNotice::DeleteEmoji(emoji_change(
            body.get("emojiData")?,
        )?)),
        "updateAvatar" => {
            let username = body.get("username")?.as_str()?.trim();
            if username.is_empty() {
                None
            } else {
                Some(LoggedNotice::UpdateAvatar(username.to_string()))
            }
        }
        _ => None,
    }
}

/// Names whose decoded image must be dropped. An update with the same name
/// and extension still busts the file, matching the `?_dc=` cache key.
pub fn emoji_image_bust(notice: &LoggedNotice) -> Vec<String> {
    match notice {
        LoggedNotice::UpdateEmoji(change) => {
            let mut names = vec![change.name.clone()];
            if !change.previous_name.is_empty() && change.previous_name != change.name {
                names.push(change.previous_name.clone());
            }
            names
        }
        LoggedNotice::DeleteEmoji(change) => vec![change.name.clone()],
        LoggedNotice::UpdateAvatar(_) => Vec::new(),
    }
}

/// `updateEmojiCustom` / `deleteEmojiCustom` against the in-memory list
/// `emojiCustom.js` keeps in `RocketChat.emoji.list`.
pub fn apply_emoji_change(list: &mut Vec<CustomEmoji>, notice: &LoggedNotice) {
    match notice {
        LoggedNotice::DeleteEmoji(change) => {
            list.retain(|emoji| emoji.name != change.name);
        }
        LoggedNotice::UpdateEmoji(change) => {
            if change.name.is_empty() || change.extension.is_empty() {
                return;
            }
            if !change.previous_name.is_empty() && change.previous_name != change.name {
                list.retain(|emoji| emoji.name != change.previous_name);
            }
            let emoji = CustomEmoji {
                name: change.name.clone(),
                aliases: change.aliases.clone(),
                extension: change.extension.clone(),
            };
            if let Some(slot) = list.iter_mut().find(|item| item.name == change.name) {
                *slot = emoji;
            } else {
                list.push(emoji);
            }
        }
        LoggedNotice::UpdateAvatar(_) => {}
    }
}

fn emoji_change(data: &Value) -> Option<EmojiChange> {
    let name = data.get("name")?.as_str()?.trim().trim_matches(':');
    if name.is_empty() || name.chars().any(|ch| ch.is_whitespace()) {
        return None;
    }
    let extension = data
        .get("extension")
        .and_then(|value| value.as_str())
        .unwrap_or("")
        .trim()
        .trim_start_matches('.');
    let extension = if extension
        .chars()
        .any(|ch| ch.is_whitespace() || matches!(ch, '/' | '\\' | '?' | '#'))
    {
        ""
    } else {
        extension
    };
    let previous_name = data
        .get("previousName")
        .and_then(|value| value.as_str())
        .unwrap_or("")
        .trim()
        .trim_matches(':')
        .to_string();
    Some(EmojiChange {
        name: name.to_string(),
        aliases: aliases_from(data.get("aliases"), name),
        extension: extension.to_string(),
        previous_name,
    })
}

fn is_image_type(mime: &str) -> bool {
    let Some(rest) = mime.strip_prefix("image/") else {
        return false;
    };
    !rest.is_empty()
}

/// `file.name.split('.').pop()` — the last segment, or the whole name.
fn file_extension(name: &str) -> String {
    match name.rsplit_once('.') {
        Some((_, ext)) => ext.to_string(),
        None => name.to_string(),
    }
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
    use super::{
        admin_emoji_list, delete_emoji_custom_params, emoji_asset_path, full_emoji_data_params,
        list_emoji_custom_params, parse_emoji_custom, prepare_emoji, upload_emoji_custom_params,
        CustomEmoji, EmojiDraft, EmojiFormError,
    };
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

    fn emoji_doc(
        id: &str,
        name: &str,
        aliases: serde_json::Value,
        extension: &str,
    ) -> serde_json::Value {
        json!({ "_id": id, "name": name, "aliases": aliases, "extension": extension })
    }

    #[test]
    fn admin_list_sorts_filters_and_pages_like_the_template() {
        assert_eq!(full_emoji_data_params(50), json!(["", 50]));
        let docs = vec![
            emoji_doc("2", "にこ", json!(["smile"]), "png"),
            emoji_doc("3", "a", json!(["wave"]), "png"),
            emoji_doc("1", "A", json!([]), "gif"),
        ];
        let (rows, more) = admin_emoji_list(&docs, "", 2);
        assert!(more);
        assert_eq!(rows[0].name, "A");
        assert_eq!(rows[1].name, "a");
        let (all, more) = admin_emoji_list(&docs, "  ", 50);
        assert!(!more);
        assert_eq!(all.len(), 3);
        assert_eq!(all[2].name, "にこ");
        assert_eq!(all[2].aliases, "smile");
        let (found, more) = admin_emoji_list(&docs, "SMILE", 50);
        assert!(!more);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].id, "2");
        let (dot, _) = admin_emoji_list(&docs, "a.", 50);
        assert!(dot.is_empty());
        let joined = vec![emoji_doc("9", "party", json!(["smile", "wave"]), "png")];
        let (gap, _) = admin_emoji_list(&joined, "e,w", 50);
        assert!(gap.is_empty());
        let (window, more) = admin_emoji_list(&docs, "a", 1);
        assert!(more);
        assert_eq!(window.len(), 1);
        assert_eq!(window[0].name, "A");
    }

    #[test]
    fn alias_string_is_shown_as_stored() {
        let docs = vec![emoji_doc("1", "wave", json!("hello, wave"), "png")];
        let (rows, _) = admin_emoji_list(&docs, "HELLO", 50);
        assert_eq!(rows[0].aliases, "hello, wave");
    }

    fn draft<'a>(
        id: &'a str,
        name: &'a str,
        aliases: &'a str,
        file_name: &'a str,
        file_type: &'a str,
    ) -> EmojiDraft<'a> {
        EmojiDraft {
            id,
            previous_name: "party",
            previous_extension: "gif",
            name,
            aliases,
            file_name,
            file_type,
        }
    }

    #[test]
    fn create_requires_a_name_and_an_image_file() {
        let err = prepare_emoji(&draft("", "  ", " ", "", "")).unwrap_err();
        assert_eq!(
            err,
            EmojiFormError {
                missing: vec!["Name", "Image"],
                bad_type: false,
            }
        );
        let err = prepare_emoji(&draft("", "party", "", "notes.txt", "text/plain")).unwrap_err();
        assert_eq!(
            err,
            EmojiFormError {
                missing: vec![],
                bad_type: true,
            }
        );
        let err = prepare_emoji(&draft("", "", "", "x.png", "IMAGE/PNG")).unwrap_err();
        assert!(err.missing.contains(&"Name"));
        assert!(err.bad_type);
    }

    #[test]
    fn save_sends_the_trimmed_form_and_the_filename_extension() {
        let prepared = prepare_emoji(&draft(
            "",
            "  :party parrot: ",
            " parrot, wave ",
            "にこ.PNG",
            "image/png",
        ))
        .unwrap();
        assert!(prepared.new_file);
        assert_eq!(
            prepared.data,
            json!({
                "name": ":party parrot:",
                "aliases": "parrot, wave",
                "newFile": true,
                "extension": "PNG"
            })
        );
        let edited = prepare_emoji(&draft("e1", "bird", "", "", "")).unwrap();
        assert!(!edited.new_file);
        assert_eq!(
            edited.data,
            json!({
                "_id": "e1",
                "previousName": "party",
                "previousExtension": "gif",
                "extension": "gif",
                "name": "bird",
                "aliases": "",
                "newFile": false
            })
        );
        let replaced = prepare_emoji(&draft("e1", "bird", "a", "noext", "image/gif")).unwrap();
        assert_eq!(replaced.data["extension"], json!("noext"));
        assert_eq!(replaced.data["newFile"], json!(true));
        assert_eq!(replaced.data["previousExtension"], json!("gif"));
    }

    #[test]
    fn upload_uses_a_binary_string_and_delete_sends_the_id() {
        let data =
            json!({"name": "party", "aliases": "parrot", "extension": "png", "newFile": true});
        let params = upload_emoji_custom_params(&[0, 255, b'A'], "image/png", &data);
        assert_eq!(params[0], json!("\u{0000}\u{00ff}A"));
        assert_eq!(params[1], json!("image/png"));
        assert_eq!(params[2]["aliases"], json!("parrot"));
        assert_eq!(delete_emoji_custom_params("e1"), json!(["e1"]));
    }

    #[test]
    fn logged_emoji_events_add_rename_and_delete() {
        let created = super::logged_event(
            "updateEmojiCustom",
            &[json!({"emojiData": {"name": "party_parrot", "aliases": ["parrot"], "extension": "gif"}})],
        )
        .unwrap();
        let mut list = Vec::new();
        super::apply_emoji_change(&mut list, &created);
        assert_eq!(list, vec![parrot()]);
        assert_eq!(super::emoji_image_bust(&created), vec!["party_parrot"]);

        let renamed = super::logged_event(
            "updateEmojiCustom",
            &[json!({
                "emojiData": {
                    "name": "bird",
                    "previousName": "party_parrot",
                    "aliases": "wave",
                    "extension": ".png"
                }
            })],
        )
        .unwrap();
        super::apply_emoji_change(&mut list, &renamed);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].name, "bird");
        assert_eq!(list[0].aliases, vec!["wave".to_string()]);
        assert_eq!(list[0].extension, "png");
        assert_eq!(
            super::emoji_image_bust(&renamed),
            vec!["bird".to_string(), "party_parrot".to_string()]
        );

        let removed = super::logged_event(
            "deleteEmojiCustom",
            &[json!({"emojiData": {"name": "bird", "aliases": ["wave"], "extension": "png"}})],
        )
        .unwrap();
        super::apply_emoji_change(&mut list, &removed);
        assert!(list.is_empty());

        let avatar = super::logged_event("updateAvatar", &[json!({"username": "sato"})]).unwrap();
        assert_eq!(avatar, super::LoggedNotice::UpdateAvatar("sato".into()));
        assert!(super::emoji_image_bust(&avatar).is_empty());
        assert!(super::logged_event("updateAvatar", &[json!({"username": "  "})]).is_none());
        assert!(super::logged_event("other", &[json!({})]).is_none());
    }
}
