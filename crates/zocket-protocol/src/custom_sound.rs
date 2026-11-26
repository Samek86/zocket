//! Custom sounds administration as the 0.74.3 client does it.
//!
//! `packages/rocketchat-custom-sounds/client/admin/adminSounds.js` subscribes
//! to `customSounds` with an empty filter and a limit, then filters that
//! window on name. Add and edit (`soundEdit.js`) call `insertOrUpdateSound`.
//! A chosen file is `FileReader.readAsBinaryString` and `uploadCustomSound`.
//! Delete (`soundInfo.js`) calls `deleteCustomSound`. The play icon loads
//! `CustomSounds.getURL`: `/custom-sounds/{id}.{extension}?_dc=0` when the
//! document has no `random`.

use serde_json::{json, Value};

use crate::encode_uri_component;

/// One admin row (`adminSounds.js` `customsounds()`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdminSound {
    pub id: String,
    pub name: String,
    pub extension: String,
}

/// `subscribe('customSounds', '', limit)`. The search box never goes in the
/// publication filter; `adminSounds.js` always passes `''`.
pub fn custom_sounds_params(limit: i64) -> Value {
    json!(["", limit])
}

/// `adminSounds.js` `customsounds()` plus `hasMore`.
///
/// Names sort ascending (`{ name: 1 }`). A trimmed filter is a case-insensitive
/// substring of the name (`escapeRegExp` + `i`, so `.` is literal). The list
/// is capped at `limit`. `more` is true when that cap is full, which is how
/// the template decides Load more (`limit === rows.length`).
pub fn admin_sound_list(docs: &[Value], filter: &str, limit: usize) -> (Vec<AdminSound>, bool) {
    let filter = filter.trim();
    let mut rows: Vec<AdminSound> = docs
        .iter()
        .filter(|doc| filter.is_empty() || sound_doc_matches(doc, filter))
        .filter_map(admin_sound)
        .collect();
    rows.sort_by(|left, right| left.name.cmp(&right.name).then(left.id.cmp(&right.id)));
    let more = limit > 0 && rows.len() >= limit;
    rows.truncate(limit);
    (rows, more)
}

fn admin_sound(doc: &Value) -> Option<AdminSound> {
    let id = doc
        .get("_id")
        .and_then(|value| value.as_str())
        .unwrap_or("");
    if id.is_empty() {
        return None;
    }
    Some(AdminSound {
        id: id.to_string(),
        name: doc
            .get("name")
            .and_then(|value| value.as_str())
            .unwrap_or("")
            .to_string(),
        extension: doc
            .get("extension")
            .and_then(|value| value.as_str())
            .unwrap_or("")
            .to_string(),
    })
}

fn sound_doc_matches(doc: &Value, filter: &str) -> bool {
    let name = doc
        .get("name")
        .and_then(|value| value.as_str())
        .unwrap_or("");
    contains_ci(name, filter)
}

fn contains_ci(hay: &str, needle: &str) -> bool {
    hay.to_lowercase().contains(&needle.to_lowercase())
}

/// Path `CustomSounds.getURL` requests when `random` is missing (`|| 0`).
pub fn custom_sound_asset_path(id: &str, extension: &str) -> String {
    format!(
        "/custom-sounds/{}.{}?_dc=0",
        encode_uri_component(id),
        encode_uri_component(extension)
    )
}

/// Fields `soundEdit.js` reads before `insertOrUpdateSound`.
#[derive(Debug, Clone, Copy)]
pub struct SoundDraft<'a> {
    /// Empty when the form is adding.
    pub id: &'a str,
    pub previous_name: &'a str,
    pub previous_extension: &'a str,
    pub name: &'a str,
    /// Empty when the file input has nothing. The extension is `name.split('.').pop()`.
    pub file_name: &'a str,
    /// `File.type`. The form accepts `audio/mp3`, `audio/mpeg`, or `audio/x-mpeg`.
    pub file_type: &'a str,
}

/// Why `soundEdit.validate` refuses to call the method.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SoundFormError {
    /// i18n keys passed to `error-the-field-is-required` (`Name`, then `Sound_File_mp3`).
    pub missing: Vec<&'static str>,
    pub bad_type: bool,
}

/// The object `insertOrUpdateSound` receives. Colons stay; the server strips them.
#[derive(Debug, Clone, PartialEq)]
pub struct SoundPrepared {
    pub data: Value,
    pub new_file: bool,
}

/// Client checks in `soundEdit.validate`, then the object `save` sends.
///
/// The name is trimmed only. A create with no file asks for Sound_File_mp3.
/// A file whose type does not contain `audio/mp3`, `audio/mpeg`, or
/// `audio/x-mpeg` is `error-invalid-file-type`. The checks are unanchored,
/// so `audio/mpeg3` and `audio/x-mpeg-3` pass. Both failures are reported.
pub fn prepare_sound(draft: &SoundDraft<'_>) -> Result<SoundPrepared, SoundFormError> {
    let name = draft.name.trim();
    let mut missing = Vec::new();
    if name.is_empty() {
        missing.push("Name");
    }
    let new_file = !draft.file_name.is_empty();
    if draft.id.is_empty() && !new_file {
        missing.push("Sound_File_mp3");
    }
    let bad_type = new_file && !sound_type_allowed(draft.file_type);
    if !missing.is_empty() || bad_type {
        return Err(SoundFormError { missing, bad_type });
    }
    let mut data = serde_json::Map::new();
    if !draft.id.is_empty() {
        data.insert("_id".into(), json!(draft.id));
        data.insert("previousName".into(), json!(draft.previous_name));
        data.insert("extension".into(), json!(draft.previous_extension));
        data.insert("previousExtension".into(), json!(draft.previous_extension));
    }
    data.insert("name".into(), json!(name));
    data.insert("newFile".into(), json!(new_file));
    if new_file {
        data.insert("extension".into(), json!(file_extension(draft.file_name)));
        data.insert("type".into(), json!(draft.file_type));
    }
    Ok(SoundPrepared {
        data: Value::Object(data),
        new_file,
    })
}

/// `soundEdit.js` `/audio\/mp3/`, `/audio\/mpeg/`, and `/audio\/x-mpeg/`.
fn sound_type_allowed(mime: &str) -> bool {
    mime.contains("audio/mp3") || mime.contains("audio/mpeg") || mime.contains("audio/x-mpeg")
}

/// `file.name.split('.').pop()` — the last segment, or the whole name.
fn file_extension(name: &str) -> String {
    match name.rsplit_once('.') {
        Some((_, ext)) => ext.to_string(),
        None => name.to_string(),
    }
}

/// `Math.round(Math.random() * 1000)`, the cache key `soundEdit` adds after
/// `insertOrUpdateSound` returns and before `uploadCustomSound`.
pub fn sound_random() -> i64 {
    use rand::Rng;
    rand::thread_rng().gen_range(0..=1000)
}

/// The sound object `uploadCustomSound` receives: the insert payload plus the
/// id the method returned and `random`.
pub fn sound_for_upload(data: &Value, id: &str, random: i64) -> Value {
    let mut data = data.clone();
    if let Some(obj) = data.as_object_mut() {
        obj.insert("_id".into(), json!(id));
        obj.insert("random".into(), json!(random));
    }
    data
}

/// `FileReader.readAsBinaryString`: each byte becomes a code point 0–255.
/// `uploadCustomSound` does `new Buffer(binaryContent, 'binary')`.
pub fn upload_custom_sound_params(bytes: &[u8], content_type: &str, sound: &Value) -> Value {
    let binary: String = bytes.iter().copied().map(char::from).collect();
    json!([binary, content_type, sound])
}

/// `deleteCustomSound(_id)`.
pub fn delete_custom_sound_params(id: &str) -> Value {
    json!([id])
}

#[cfg(test)]
mod tests {
    use super::{
        admin_sound_list, custom_sound_asset_path, custom_sounds_params,
        delete_custom_sound_params, prepare_sound, sound_for_upload, sound_random,
        upload_custom_sound_params, SoundDraft, SoundFormError,
    };
    use serde_json::json;

    fn sound_doc(id: &str, name: &str, extension: &str) -> serde_json::Value {
        json!({ "_id": id, "name": name, "extension": extension })
    }

    #[test]
    fn subscription_sends_an_empty_filter_and_the_limit() {
        assert_eq!(custom_sounds_params(50), json!(["", 50]));
    }

    #[test]
    fn admin_list_sorts_filters_and_pages_like_the_template() {
        let docs = vec![
            sound_doc("2", "にこ", "mp3"),
            sound_doc("3", "a", "mp3"),
            sound_doc("1", "A", "mp3"),
            json!({"name": "orphan", "extension": "mp3"}),
        ];
        let (rows, more) = admin_sound_list(&docs, "", 2);
        assert!(more);
        assert_eq!(rows[0].name, "A");
        assert_eq!(rows[1].name, "a");
        let (all, more) = admin_sound_list(&docs, "  ", 50);
        assert!(!more);
        assert_eq!(all.len(), 3);
        assert_eq!(all[2].name, "にこ");
        let (found, more) = admin_sound_list(&docs, "NIKO", 50);
        assert!(!more);
        assert!(found.is_empty());
        let (kana, _) = admin_sound_list(&docs, "にこ", 50);
        assert_eq!(kana.len(), 1);
        assert_eq!(kana[0].id, "2");
        let (dot, _) = admin_sound_list(&docs, "a.", 50);
        assert!(dot.is_empty());
        let (window, more) = admin_sound_list(&docs, "a", 1);
        assert!(more);
        assert_eq!(window.len(), 1);
        assert_eq!(window[0].name, "A");
    }

    #[test]
    fn asset_path_matches_get_url_without_a_random() {
        assert_eq!(
            custom_sound_asset_path("beep", "mp3"),
            "/custom-sounds/beep.mp3?_dc=0"
        );
        assert_eq!(
            custom_sound_asset_path("朝会", "mp3"),
            "/custom-sounds/%E6%9C%9D%E4%BC%9A.mp3?_dc=0"
        );
    }

    fn draft<'a>(
        id: &'a str,
        name: &'a str,
        file_name: &'a str,
        file_type: &'a str,
    ) -> SoundDraft<'a> {
        SoundDraft {
            id,
            previous_name: "beep",
            previous_extension: "mp3",
            name,
            file_name,
            file_type,
        }
    }

    #[test]
    fn create_requires_a_name_and_an_mp3() {
        let err = prepare_sound(&draft("", "  ", "", "")).unwrap_err();
        assert_eq!(
            err,
            SoundFormError {
                missing: vec!["Name", "Sound_File_mp3"],
                bad_type: false,
            }
        );
        let err = prepare_sound(&draft("", "chime", "notes.txt", "text/plain")).unwrap_err();
        assert_eq!(
            err,
            SoundFormError {
                missing: vec![],
                bad_type: true,
            }
        );
        let err = prepare_sound(&draft("", "", "x.mp3", "AUDIO/MPEG")).unwrap_err();
        assert!(err.missing.contains(&"Name"));
        assert!(err.bad_type);
        assert!(prepare_sound(&draft("", "chime", "a.mp3", "audio/wav")).is_err());
    }

    #[test]
    fn accepted_audio_types_match_the_unanchored_checks() {
        for mime in [
            "audio/mp3",
            "audio/mpeg",
            "audio/x-mpeg",
            "audio/mpeg3",
            "audio/x-mpeg-3",
            "audio/mpeg; charset=binary",
        ] {
            assert!(
                prepare_sound(&draft("", "chime", "a.mp3", mime)).is_ok(),
                "{mime}"
            );
        }
    }

    #[test]
    fn save_sends_the_trimmed_form_and_the_filename_extension() {
        let prepared = prepare_sound(&draft("", "  :朝会: ", "にこ.MP3", "audio/mpeg")).unwrap();
        assert!(prepared.new_file);
        assert_eq!(
            prepared.data,
            json!({
                "name": ":朝会:",
                "newFile": true,
                "extension": "MP3",
                "type": "audio/mpeg"
            })
        );
        let edited = prepare_sound(&draft("s1", "door", "", "")).unwrap();
        assert!(!edited.new_file);
        assert_eq!(
            edited.data,
            json!({
                "_id": "s1",
                "previousName": "beep",
                "previousExtension": "mp3",
                "extension": "mp3",
                "name": "door",
                "newFile": false
            })
        );
        let replaced = prepare_sound(&draft("s1", "door", "noext", "audio/mp3")).unwrap();
        assert_eq!(replaced.data["extension"], json!("noext"));
        assert_eq!(replaced.data["newFile"], json!(true));
        assert_eq!(replaced.data["previousExtension"], json!("mp3"));
        assert_eq!(replaced.data["type"], json!("audio/mp3"));
    }

    #[test]
    fn upload_uses_a_binary_string_and_the_returned_id() {
        let prepared = prepare_sound(&draft("", "chime", "a.mp3", "audio/mp3")).unwrap();
        let sound = sound_for_upload(&prepared.data, "new-id", 42);
        assert_eq!(sound["_id"], json!("new-id"));
        assert_eq!(sound["random"], json!(42));
        assert_eq!(sound["name"], json!("chime"));
        let params = upload_custom_sound_params(&[0, 255, b'A'], "audio/mpeg", &sound);
        assert_eq!(params[0], json!("\u{0000}\u{00ff}A"));
        assert_eq!(params[1], json!("audio/mpeg"));
        assert_eq!(params[2]["_id"], json!("new-id"));
        assert_eq!(delete_custom_sound_params("s1"), json!(["s1"]));
        assert!((0..=1000).contains(&sound_random()));
    }
}
