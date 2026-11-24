//! Slash commands as the Rocket.Chat 0.74.3 composer runs them.
//!
//! On login, `packages/rocketchat-lib/client/lib/startup/commands.js` calls
//! `GET commands.list` once (no `count` or `offset`) and stores each row on
//! `slashCommands.commands`. The composer popup reads that map. Sending is
//! `chatMessages.processSlashCommand`: a message that starts with `/` and
//! matches `/^\/([^\s]+)(?:\s+(.*))?$/m` is a command. A known command that
//! the user may run calls DDP `slashCommand` with one argument,
//! `{ cmd, params, msg }`, where `msg` is `{ _id, rid, msg }` (`msg` is the
//! whole composer text). `clientOnly` commands run on the client instead.
//! In 0.74.3 the only `clientOnly: true` command is `/open`.
//!
//! `Message_AllowUnrecognizedSlashCommand` defaults to false. An unknown
//! command, or a known command the user is not allowed to run, is then a
//! local message and is not sent. When the setting is true, that text is a
//! normal message. A leading `/` that does not match the pattern (`/`,
//! `/ cmd`) is always sent as text.

use std::sync::OnceLock;

use rand::Rng;
use regex::Regex;
use serde_json::{json, Value};

use crate::{Error, Session};

/// One command from `commands.list`, or the client-only `/open` row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlashCommand {
    pub command: String,
    pub params: String,
    pub description: String,
    /// Empty when the command has no `permission`. Any one match is enough
    /// (`hasAtLeastOnePermission`). A string or an array on the wire.
    pub permissions: Vec<String>,
    pub client_only: bool,
}

/// `msg` inside `Meteor.call('slashCommand', { cmd, params, msg })`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlashMessage {
    pub id: String,
    pub room_id: String,
    pub text: String,
}

/// `/open` is registered only in `slashcommands-open/client`. `commands.list`
/// does not return it, so the logged-in client still has the local row.
pub fn client_slash_commands() -> Vec<SlashCommand> {
    vec![SlashCommand {
        command: "open".into(),
        params: "room_name".into(),
        description: "Opens_a_channel_group_or_direct_message".into(),
        permissions: Vec::new(),
        client_only: true,
    }]
}

/// Server rows win when the same name was also registered on the client.
/// `/open` stays when the server did not send it.
pub fn merge_commands(server: Vec<SlashCommand>) -> Vec<SlashCommand> {
    let mut commands = Vec::new();
    for command in server {
        if commands
            .iter()
            .any(|have: &SlashCommand| have.command == command.command)
        {
            continue;
        }
        commands.push(command);
    }
    if !commands.iter().any(|command| command.command == "open") {
        commands.extend(client_slash_commands());
    }
    commands
}

/// Path for one `commands.list` page. Offset 0 is the call the 0.74.3 client
/// makes: no query string. Later pages pass `count` and `offset` because the
/// route defaults to `API_Default_Count` (50) and would otherwise drop the rest.
pub fn commands_list_path(offset: i64, count: i64) -> String {
    if offset <= 0 {
        return "/api/v1/commands.list".into();
    }
    let count = if count <= 0 { 50 } else { count };
    format!("/api/v1/commands.list?count={count}&offset={offset}")
}

/// Rows under `commands`. Blank names are skipped. `permission` may be a
/// string or an array. Functions on the server object are not in the JSON.
pub fn parse_commands_list(body: &Value) -> Vec<SlashCommand> {
    body.get("commands")
        .and_then(|value| value.as_array())
        .into_iter()
        .flatten()
        .filter_map(parse_command)
        .collect()
}

fn parse_command(value: &Value) -> Option<SlashCommand> {
    let command = value.get("command")?.as_str().unwrap_or("").trim();
    if command.is_empty() {
        return None;
    }
    Some(SlashCommand {
        command: command.to_string(),
        params: text_field(value, "params"),
        description: text_field(value, "description"),
        permissions: permissions_of(value.get("permission")),
        client_only: value
            .get("clientOnly")
            .and_then(|item| item.as_bool())
            .unwrap_or(false),
    })
}

fn text_field(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(|item| item.as_str())
        .unwrap_or("")
        .to_string()
}

fn permissions_of(value: Option<&Value>) -> Vec<String> {
    match value {
        Some(Value::String(text)) if !text.is_empty() => vec![text.clone()],
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(|item| item.as_str())
            .filter(|text| !text.is_empty())
            .map(str::to_string)
            .collect(),
        _ => Vec::new(),
    }
}

/// `chatMessages.processSlashCommand` match, after the `msg[0] === '/'` check.
/// `None` means the text is not a command and is sent as a normal message.
pub fn slash_invocation(text: &str) -> Option<(String, String)> {
    if !text.starts_with('/') {
        return None;
    }
    let caps = slash_pattern().captures(text)?;
    let cmd = caps.get(1)?.as_str().to_string();
    let params = caps
        .get(2)
        .map(|item| item.as_str())
        .unwrap_or("")
        .to_string();
    Some((cmd, params))
}

fn slash_pattern() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| Regex::new(r"(?m)^/([^\s]+)(?:\s+(.*))?$").expect("slash pattern"))
}

/// DDP `slashCommand` arguments: one object, `{ cmd, params, msg }`.
pub fn slash_command_params(cmd: &str, params: &str, msg: &SlashMessage) -> Value {
    json!([{
        "cmd": cmd,
        "params": params,
        "msg": {
            "_id": msg.id,
            "rid": msg.room_id,
            "msg": msg.text,
        }
    }])
}

/// Method name and params together, so the call site cannot drift from the test.
pub fn slash_command_call(cmd: &str, params: &str, msg: &SlashMessage) -> (&'static str, Value) {
    ("slashCommand", slash_command_params(cmd, params, msg))
}

/// Meteor `Random.id()`: 17 characters, no `0`, `1`, `I`, `O`, or `l`.
pub fn meteor_id() -> String {
    const ALPHABET: &[u8] = b"23456789ABCDEFGHJKLMNPQRSTWXYZabcdefghijkmnopqrstuvwxyz";
    let mut rng = rand::thread_rng();
    (0..17)
        .map(|_| ALPHABET[rng.gen_range(0..ALPHABET.len())] as char)
        .collect()
}

/// Every page of `commands.list`, then the client-only rows the server omits.
pub fn list_commands(session: &impl Session) -> Result<Vec<SlashCommand>, Error> {
    let mut offset = 0i64;
    let mut page_count = 50i64;
    let mut all = Vec::new();
    for _ in 0..20 {
        let body = session.get_json(&commands_list_path(offset, page_count))?;
        let page = parse_commands_list(&body);
        if let Some(count) = body.get("count").and_then(|value| value.as_i64()) {
            if count > 0 {
                page_count = count;
            }
        }
        let total = body.get("total").and_then(|value| value.as_i64());
        let n = page.len() as i64;
        all.extend(page);
        let reached = total.map(|total| all.len() as i64 >= total).unwrap_or(true);
        if n == 0 || reached {
            break;
        }
        offset += n;
    }
    Ok(merge_commands(all))
}

#[cfg(test)]
mod tests {
    use super::{
        commands_list_path, merge_commands, meteor_id, parse_commands_list, slash_command_call,
        slash_invocation, SlashMessage,
    };
    use serde_json::json;

    #[test]
    fn list_path_is_the_startup_call_then_pages() {
        assert_eq!(commands_list_path(0, 50), "/api/v1/commands.list");
        assert_eq!(
            commands_list_path(50, 50),
            "/api/v1/commands.list?count=50&offset=50"
        );
        assert_eq!(
            commands_list_path(100, 0),
            "/api/v1/commands.list?count=50&offset=100"
        );
    }

    #[test]
    fn parses_commands_and_permission_shapes() {
        let body = json!({
            "commands": [
                {
                    "command": "archive",
                    "params": "#channel",
                    "description": "Archive",
                    "clientOnly": false
                },
                {
                    "command": "kick",
                    "params": "@username",
                    "description": "Remove_someone_from_room",
                    "permission": "remove-user"
                },
                {
                    "command": "create",
                    "description": "Create_A_New_Channel",
                    "permission": ["create-c", "", "create-p"],
                    "clientOnly": true
                },
                { "command": "  " },
                { "params": "no-name" },
                { "command": "help", "description": "Help", "params": null }
            ],
            "offset": 0,
            "count": 4,
            "total": 4,
            "success": true
        });
        let commands = parse_commands_list(&body);
        assert_eq!(commands.len(), 4);
        assert_eq!(commands[0].command, "archive");
        assert_eq!(commands[0].params, "#channel");
        assert_eq!(commands[0].description, "Archive");
        assert!(commands[0].permissions.is_empty());
        assert!(!commands[0].client_only);
        assert_eq!(commands[1].permissions, vec!["remove-user"]);
        assert_eq!(commands[2].permissions, vec!["create-c", "create-p"]);
        assert!(commands[2].client_only);
        assert_eq!(commands[3].command, "help");
        assert!(commands[3].params.is_empty());
        assert!(parse_commands_list(&json!({})).is_empty());
    }

    #[test]
    fn merge_keeps_client_open_unless_the_server_sent_it() {
        let merged = merge_commands(parse_commands_list(&json!({
            "commands": [{ "command": "me", "description": "Displays_action_text", "params": "your_message" }]
        })));
        assert_eq!(merged.len(), 2);
        assert_eq!(merged[1].command, "open");
        assert!(merged[1].client_only);
        let replaced = merge_commands(parse_commands_list(&json!({
            "commands": [{ "command": "open", "description": "Server", "clientOnly": false }]
        })));
        assert_eq!(replaced.len(), 1);
        assert!(!replaced[0].client_only);
        assert_eq!(replaced[0].description, "Server");
    }

    #[test]
    fn slash_command_payload_matches_chat_messages() {
        let msg = SlashMessage {
            id: "abc123".into(),
            room_id: "room-1".into(),
            text: "/archive #general".into(),
        };
        let (method, params) = slash_command_call("archive", "#general", &msg);
        assert_eq!(method, "slashCommand");
        assert_eq!(
            params,
            json!([{
                "cmd": "archive",
                "params": "#general",
                "msg": {
                    "_id": "abc123",
                    "rid": "room-1",
                    "msg": "/archive #general"
                }
            }])
        );
    }

    #[test]
    fn invocation_matches_the_0_74_3_pattern() {
        assert_eq!(
            slash_invocation("/archive"),
            Some(("archive".into(), "".into()))
        );
        assert_eq!(
            slash_invocation("/archive #general"),
            Some(("archive".into(), "#general".into()))
        );
        assert_eq!(
            slash_invocation("/me hello world"),
            Some(("me".into(), "hello world".into()))
        );
        assert_eq!(
            slash_invocation("/archive  foo"),
            Some(("archive".into(), "foo".into()))
        );
        // `(.*)` does not cross a newline. The command still matches.
        assert_eq!(
            slash_invocation("/archive #general\nmore"),
            Some(("archive".into(), "#general".into()))
        );
        assert_eq!(slash_invocation("/ME"), Some(("ME".into(), "".into())));
        assert_eq!(slash_invocation("hello"), None);
        assert_eq!(slash_invocation(" /archive"), None);
        assert_eq!(slash_invocation("/"), None);
        assert_eq!(slash_invocation("/ archive"), None);
        assert_eq!(slash_invocation("hello\n/archive"), None);
    }

    #[test]
    fn meteor_id_uses_the_unambiguous_alphabet() {
        let id = meteor_id();
        assert_eq!(id.len(), 17);
        assert!(id
            .chars()
            .all(|ch| "23456789ABCDEFGHJKLMNPQRSTWXYZabcdefghijkmnopqrstuvwxyz".contains(ch)));
    }
}
