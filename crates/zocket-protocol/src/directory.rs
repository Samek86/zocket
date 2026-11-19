//! Create-channel and directory calls from the 0.74.3 client.
//!
//! `packages/rocketchat-ui/client/views/app/directory.js` calls DDP
//! `browseChannels`. `GET /api/v1/directory` (`packages/rocketchat-api/server/v1/misc.js`)
//! forwards the same arguments to that method. `createChannel.js` calls
//! `roomNameExists`, then `createChannel` or `createPrivateGroup`.

use regex::Regex;
use serde_json::{json, Value};

/// Arguments `directory.js` passes to `browseChannels`, and the query
/// `GET /api/v1/directory` turns into those arguments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrowseQuery {
    pub text: String,
    pub kind: String,
    pub sort_by: String,
    pub sort_direction: String,
    pub page: i64,
    pub limit: i64,
}

/// `browseChannels` result, or the `result` / `total` pair from REST `directory`.
#[derive(Debug, Clone, PartialEq)]
pub struct BrowsePage {
    pub results: Vec<Value>,
    pub total: i64,
}

/// One argument object: `{ text, type, sortBy, sortDirection, page, limit }`.
pub fn browse_channels_params(query: &BrowseQuery) -> Value {
    json!([{
        "text": query.text,
        "type": query.kind,
        "sortBy": query.sort_by,
        "sortDirection": query.sort_direction,
        "page": query.page,
        "limit": query.limit,
    }])
}

/// `GET /api/v1/directory`. The route reads `query` (`text`, `type`), one `sort`
/// field (`1` asc, otherwise desc), `count` and `offset`, then calls `browseChannels`.
pub fn directory_path(query: &BrowseQuery) -> String {
    let limit = query.limit.max(1);
    let offset = query.page.max(0) * limit;
    let direction = if query.sort_direction == "asc" { 1 } else { -1 };
    let filter = json!({ "text": query.text, "type": query.kind }).to_string();
    let sort = json!({ query.sort_by.clone(): direction }).to_string();
    format!(
        "/api/v1/directory?count={limit}&offset={offset}&query={}&sort={}",
        encode(&filter),
        encode(&sort),
    )
}

/// Accepts the DDP `{ results, total }` body and the REST `{ result, total }` body.
/// A permission failure is a null result; that is an empty page.
pub fn parse_browse_page(body: &Value) -> BrowsePage {
    if body.is_null() {
        return BrowsePage {
            results: Vec::new(),
            total: 0,
        };
    }
    let results = body
        .get("results")
        .or_else(|| body.get("result"))
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let total = body
        .get("total")
        .and_then(|v| v.as_i64())
        .unwrap_or(results.len() as i64);
    BrowsePage { results, total }
}

/// `createChannel` / `createPrivateGroup` arguments:
/// `(name, members, readOnly, customFields, extraData)`.
/// `extraData` is `{ broadcast, encrypted }`, which is what `createChannel.js` submits.
pub fn create_room_params(
    name: &str,
    members: &[String],
    read_only: bool,
    broadcast: bool,
    encrypted: bool,
) -> Value {
    json!([
        name,
        members,
        read_only,
        {},
        { "broadcast": broadcast, "encrypted": encrypted }
    ])
}

/// The name the create form will submit.
///
/// With `UI_Allow_room_names_with_special_chars` the field is sent as typed
/// (`filterNames` returns it unchanged). Otherwise the 0.74.3 form lowercases,
/// drops spaces, and keeps characters that match `UTF8_Names_Validation`
/// (default `[0-9a-zA-Z-_.]+`). The field itself is not rewritten, so an IME
/// preedit is left alone; this is only the value passed to `roomNameExists`
/// and `createChannel`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChannelName {
    pub value: String,
    /// False when the typed text cannot become a room name.
    /// An empty field is valid and simply not submittable.
    pub valid: bool,
}

pub fn channel_name(raw: &str, allow_special: bool, validation: &str) -> ChannelName {
    if allow_special {
        return ChannelName {
            value: raw.to_string(),
            valid: true,
        };
    }
    let rule = name_rule(validation);
    let value: String = raw
        .replace(' ', "")
        .to_lowercase()
        .chars()
        .filter(|ch| rule.is_match(&ch.to_string()))
        .collect();
    let valid = raw.trim().is_empty() || (!value.is_empty() && rule.is_match(&value));
    ChannelName { value, valid }
}

fn name_rule(validation: &str) -> Regex {
    let raw = if validation.is_empty() {
        "[0-9a-zA-Z-_.]+"
    } else {
        validation
    };
    let pattern = if raw.starts_with('^') {
        raw.to_string()
    } else {
        format!("^{raw}$")
    };
    Regex::new(&pattern).unwrap_or_else(|_| Regex::new("^[0-9a-zA-Z-_.]+$").expect("fallback"))
}

fn encode(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{
        browse_channels_params, channel_name, create_room_params, directory_path,
        parse_browse_page, BrowseQuery,
    };
    use serde_json::json;

    fn query() -> BrowseQuery {
        BrowseQuery {
            text: "gen".into(),
            kind: "channels".into(),
            sort_by: "usersCount".into(),
            sort_direction: "desc".into(),
            page: 1,
            limit: 10,
        }
    }

    #[test]
    fn browse_channels_matches_directory_js() {
        let params = browse_channels_params(&query());
        assert_eq!(params[0]["text"], "gen");
        assert_eq!(params[0]["type"], "channels");
        assert_eq!(params[0]["sortBy"], "usersCount");
        assert_eq!(params[0]["sortDirection"], "desc");
        assert_eq!(params[0]["page"], 1);
        assert_eq!(params[0]["limit"], 10);
    }

    #[test]
    fn directory_path_is_the_rest_wrapper() {
        let path = directory_path(&query());
        assert!(path.starts_with("/api/v1/directory?"));
        assert!(path.contains("count=10"));
        assert!(path.contains("offset=10"));
        assert!(path.contains("gen"));
        assert!(path.contains("channels"));
        assert!(path.contains("usersCount"));
    }

    #[test]
    fn browse_page_reads_ddp_and_rest_bodies() {
        let ddp = parse_browse_page(&json!({
            "results": [{ "name": "general", "usersCount": 3 }],
            "total": 8
        }));
        assert_eq!(ddp.total, 8);
        assert_eq!(ddp.results[0]["name"], "general");
        let rest = parse_browse_page(&json!({
            "result": [{ "username": "sato" }],
            "count": 1,
            "offset": 0,
            "total": 4,
            "success": true
        }));
        assert_eq!(rest.total, 4);
        assert_eq!(rest.results[0]["username"], "sato");
        assert_eq!(parse_browse_page(&serde_json::Value::Null).total, 0);
    }

    #[test]
    fn create_room_params_match_create_channel_js() {
        assert_eq!(
            create_room_params("ops", &["sato".into(), "yamada".into()], true, true, false),
            json!([
                "ops",
                ["sato", "yamada"],
                true,
                {},
                { "broadcast": true, "encrypted": false }
            ])
        );
    }

    #[test]
    fn channel_names_follow_the_0743_filter() {
        let rule = "[0-9a-zA-Z-_.]+";
        let ascii = channel_name("Zocket Room", false, rule);
        assert_eq!(ascii.value, "zocketroom");
        assert!(ascii.valid);
        let japanese = channel_name("お知らせ", false, rule);
        assert_eq!(japanese.value, "");
        assert!(!japanese.valid);
        let open = channel_name("お知らせ", true, rule);
        assert_eq!(open.value, "お知らせ");
        assert!(open.valid);
        assert!(channel_name("", false, rule).valid);
        assert_eq!(channel_name("", false, rule).value, "");
    }
}
