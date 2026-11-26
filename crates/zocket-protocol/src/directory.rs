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

/// One token the create form's Add button stored.
///
/// `balance` stays the string from the number field. `createPrivateGroup`
/// checks `balance: String`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenNeed {
    pub token: String,
    pub balance: String,
}

/// `extraData.tokenpass` from `Template.tokenpass` `submits`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenRule {
    /// `tokenRequireAll` starts checked, which sends `require: "all"`.
    pub require_all: bool,
    pub tokens: Vec<TokenNeed>,
}

/// Broadcast, encrypted, and the optional Tokenpass block.
///
/// `createChannel.js` always sends `broadcast` and `encrypted`. `tokenpass`
/// is added only while the Tokenpass fieldset is on screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoomExtras {
    pub broadcast: bool,
    pub encrypted: bool,
    pub tokenpass: Option<TokenRule>,
}

/// Add is enabled when both fields have a length (`addIsDisabled`).
/// The values are not trimmed; a space counts, an empty string does not.
pub fn token_add_ready(token: &str, balance: &str) -> bool {
    !token.is_empty() && !balance.is_empty()
}

/// Add replaces a token of the same name and appends the new row.
pub fn upsert_token(tokens: &mut Vec<TokenNeed>, token: &str, balance: &str) {
    tokens.retain(|row| row.token != token);
    tokens.push(TokenNeed {
        token: token.to_string(),
        balance: balance.to_string(),
    });
}

/// `extensions_validations.tokenpass` fails, so Create stays disabled, when
/// `API_Tokenpass_URL` is set, the channel is private, Token Controlled Access
/// is checked, and no token has been added.
pub fn tokenpass_blocks_create(enabled: bool, private: bool, required: bool, count: usize) -> bool {
    enabled && private && required && count == 0
}

/// The `tokenpass` object to submit.
///
/// The fieldset exists only when the URL is set, the channel is private, and
/// the switch is on. Hiding it (public, or the switch off) drops the list,
/// the same as Blaze destroying `Template.tokenpass`. An empty list is not
/// sent; Create is disabled instead.
pub fn tokenpass_rule(
    enabled: bool,
    private: bool,
    required: bool,
    require_all: bool,
    tokens: &[TokenNeed],
) -> Option<TokenRule> {
    if !enabled || !private || !required || tokens.is_empty() {
        return None;
    }
    Some(TokenRule {
        require_all,
        tokens: tokens.to_vec(),
    })
}

/// `createChannel` / `createPrivateGroup` arguments:
/// `(name, members, readOnly, customFields, extraData)`.
/// `extraData` is `{ broadcast, encrypted }` plus `tokenpass` when the
/// create form's Tokenpass fieldset is submitted.
pub fn create_room_params(
    name: &str,
    members: &[String],
    read_only: bool,
    extra: &RoomExtras,
) -> Value {
    let mut body = serde_json::Map::new();
    body.insert("broadcast".into(), json!(extra.broadcast));
    body.insert("encrypted".into(), json!(extra.encrypted));
    if let Some(rule) = &extra.tokenpass {
        body.insert(
            "tokenpass".into(),
            json!({
                "require": if rule.require_all { "all" } else { "any" },
                "tokens": rule.tokens.iter().map(|need| json!({
                    "token": need.token,
                    "balance": need.balance,
                })).collect::<Vec<_>>(),
            }),
        );
    }
    json!([name, members, read_only, {}, Value::Object(body)])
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
        parse_browse_page, token_add_ready, tokenpass_blocks_create, tokenpass_rule, upsert_token,
        BrowseQuery, RoomExtras, TokenNeed,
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
        let extra = RoomExtras {
            broadcast: true,
            encrypted: false,
            tokenpass: None,
        };
        assert_eq!(
            create_room_params("ops", &["sato".into(), "yamada".into()], true, &extra),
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
    fn tokenpass_extra_matches_the_create_form() {
        assert!(!token_add_ready("", "1"));
        assert!(!token_add_ready("ABC", ""));
        assert!(token_add_ready("ABC", "0"));

        let mut tokens = Vec::new();
        upsert_token(&mut tokens, "ABC", "1");
        upsert_token(&mut tokens, "DEF", "2");
        upsert_token(&mut tokens, "ABC", "9");
        assert_eq!(
            tokens,
            vec![
                TokenNeed {
                    token: "DEF".into(),
                    balance: "2".into(),
                },
                TokenNeed {
                    token: "ABC".into(),
                    balance: "9".into(),
                },
            ]
        );

        assert!(tokenpass_blocks_create(true, true, true, 0));
        assert!(!tokenpass_blocks_create(true, true, true, 1));
        assert!(!tokenpass_blocks_create(true, false, true, 0));
        assert!(!tokenpass_blocks_create(true, true, false, 0));
        assert!(!tokenpass_blocks_create(false, true, true, 0));

        assert!(tokenpass_rule(true, false, true, true, &tokens).is_none());
        assert!(tokenpass_rule(true, true, false, true, &tokens).is_none());
        assert!(tokenpass_rule(false, true, true, true, &tokens).is_none());
        assert!(tokenpass_rule(true, true, true, true, &[]).is_none());

        let rule = tokenpass_rule(true, true, true, false, &tokens).expect("rule");
        assert!(!rule.require_all);
        let extra = RoomExtras {
            broadcast: false,
            encrypted: false,
            tokenpass: Some(rule),
        };
        assert_eq!(
            create_room_params("ops", &[], false, &extra),
            json!([
                "ops",
                [],
                false,
                {},
                {
                    "broadcast": false,
                    "encrypted": false,
                    "tokenpass": {
                        "require": "any",
                        "tokens": [
                            { "token": "DEF", "balance": "2" },
                            { "token": "ABC", "balance": "9" }
                        ]
                    }
                }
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
