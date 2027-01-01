//! Admin pages that write: the permissions grid (`permissions.js`),
//! `saveSettings` (`admin.js`), integrations, the mailer, and view logs.
//!
//! The functions here are the decisions the 0.74.3 templates make before a
//! DDP call. The UI paints the result and does not invent a second set of rules.

use std::collections::HashMap;

use serde_json::{json, Map, Value};

/// One column of the permissions table. Order is `Roles.find().fetch()`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PermissionRole {
    pub id: String,
    pub description: String,
    pub scope: String,
    pub protected: bool,
    pub mandatory_2fa: bool,
}

/// One permission row. `granted` follows `roles.indexOf(role) !== -1`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PermissionCell {
    pub role: String,
    pub granted: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PermissionRow {
    pub id: String,
    pub cells: Vec<PermissionCell>,
}

/// Permissions sorted by `_id`, roles in publication order.
pub fn permission_matrix(
    permissions: &[Value],
    roles: &[Value],
) -> (Vec<PermissionRole>, Vec<PermissionRow>) {
    let mut roles: Vec<PermissionRole> = roles.iter().filter_map(permission_role).collect();
    // Original column order (adminPermissions): the built-in roles first in
    // this sequence, custom roles after, alphabetical.
    const ORDER: [&str; 11] = [
        "admin", "moderator", "leader", "owner", "user", "bot", "guest", "anonymous",
        "livechat-agent", "livechat-manager", "livechat-guest",
    ];
    roles.sort_by(|a, b| {
        let rank = |id: &str| ORDER.iter().position(|known| *known == id).unwrap_or(ORDER.len());
        rank(&a.id).cmp(&rank(&b.id)).then_with(|| a.id.cmp(&b.id))
    });
    let mut perms: Vec<&Value> = permissions.iter().collect();
    perms.sort_by_key(|doc| doc_id(doc));
    let rows = perms
        .into_iter()
        .filter(|doc| !doc_id(doc).is_empty())
        .map(|doc| {
            let granted = string_list(doc.get("roles"));
            PermissionRow {
                id: doc_id(doc),
                cells: roles
                    .iter()
                    .map(|role| PermissionCell {
                        granted: granted.iter().any(|id| id == &role.id),
                        role: role.id.clone(),
                    })
                    .collect(),
            }
        })
        .collect();
    (roles, rows)
}

fn permission_role(doc: &Value) -> Option<PermissionRole> {
    let id = doc_id(doc);
    if id.is_empty() {
        return None;
    }
    let scope = text(doc, "scope");
    Some(PermissionRole {
        id,
        description: text(doc, "description"),
        scope: if scope.is_empty() {
            "Users".into()
        } else {
            scope
        },
        protected: flag(doc, "protected"),
        mandatory_2fa: flag(doc, "mandatory2fa"),
    })
}

/// The click handler checks the roles array from before the click.
/// A granted box calls `authorization:removeRoleFromPermission`.
pub fn permission_toggle_method(granted: bool) -> &'static str {
    if granted {
        "authorization:removeRoleFromPermission"
    } else {
        "authorization:addPermissionToRole"
    }
}

pub fn permission_toggle_params(permission: &str, role: &str) -> Value {
    json!([permission, role])
}

/// Flip `permission.roles` the way the method will, and report the new state.
pub fn apply_permission_toggle(doc: &mut Value, role: &str) -> bool {
    let roles = doc
        .as_object_mut()
        .map(|obj| obj.entry("roles").or_insert_with(|| json!([])))
        .and_then(|value| value.as_array_mut());
    let Some(roles) = roles else {
        return false;
    };
    if let Some(index) = roles.iter().position(|item| item.as_str() == Some(role)) {
        roles.remove(index);
        false
    } else {
        roles.push(json!(role));
        true
    }
}

/// Permission ids held by any of `roles`, as `permissions.listAll` is reduced
/// at login. Used after a grid toggle so the open session follows the change.
pub fn permissions_for_roles(permissions: &[Value], roles: &[&str]) -> Vec<String> {
    let mut ids: Vec<String> = permissions
        .iter()
        .filter(|doc| {
            string_list(doc.get("roles"))
                .iter()
                .any(|role| roles.contains(&role.as_str()))
        })
        .map(doc_id)
        .filter(|id| !id.is_empty())
        .collect();
    ids.sort();
    ids.dedup();
    ids
}

/// `authorization:saveRole` payload. Scope other than the two select values
/// becomes `Users`, matching the method.
pub fn save_role_params(name: &str, description: &str, scope: &str, mandatory_2fa: bool) -> Value {
    json!([{
        "name": name,
        "description": description,
        "scope": normalize_scope(scope),
        "mandatory2fa": mandatory_2fa,
    }])
}

pub fn normalize_scope(scope: &str) -> &'static str {
    if scope == "Subscriptions" {
        "Subscriptions"
    } else {
        "Users"
    }
}

pub fn delete_role_params(name: &str) -> Value {
    json!([name])
}

/// Protected roles toast `error-delete-protected-role` and do not call.
pub fn role_delete_error(protected: bool) -> Option<&'static str> {
    if protected {
        Some("error-delete-protected-role")
    } else {
        None
    }
}

/// Empty username toasts `Please_fill_a_username` and does not call.
/// `scope` is the selected room id, or null when the role is global.
pub fn add_user_to_role_params(
    role: &str,
    username: &str,
    room_id: Option<&str>,
) -> Result<Value, &'static str> {
    if username.trim().is_empty() {
        return Err("Please_fill_a_username");
    }
    let scope = room_scope(room_id);
    Ok(json!([role, username, scope]))
}

pub fn remove_user_from_role_params(role: &str, username: &str, room_id: Option<&str>) -> Value {
    json!([role, username, room_scope(room_id)])
}

/// `subscribe('usersInRole', role, scope, limit)`.
pub fn users_in_role_params(role: &str, room_id: Option<&str>, limit: i64) -> Value {
    json!([role, room_scope(room_id), limit])
}

fn room_scope(room_id: Option<&str>) -> Value {
    match room_id {
        Some(id) if !id.is_empty() => Value::String(id.to_string()),
        _ => Value::Null,
    }
}

/// A setting the editor can change. `field` is what the input shows.
/// `stored` is the private-settings value `saveSettings` compares against.
#[derive(Debug, Clone, PartialEq)]
pub struct SettingEditor {
    pub id: String,
    pub kind: String,
    pub section: String,
    pub section_literal: bool,
    pub label_key: String,
    pub description_key: String,
    pub alert_key: String,
    pub placeholder: String,
    pub field: String,
    pub package_field: String,
    pub stored: Value,
    pub disabled: bool,
    pub read_only: bool,
    pub multiline: bool,
    pub secret: bool,
    pub options: Vec<(String, String)>,
    pub editor: String,
    pub editors: Vec<String>,
    pub action_key: String,
    pub swatch: String,
    pub show_reset: bool,
    /// `{id}_Default` when `i18nDefaultQuery` matches and the user has not typed.
    pub default_key: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SettingDraft {
    pub text: String,
    pub editor: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SettingChange {
    pub id: String,
    pub value: Value,
    pub editor: Option<String>,
}

/// Settings of one group in `admin.js` order, with `enableQuery` applied to
/// the working values (stored, then any draft).
pub fn setting_editors(
    docs: &[Value],
    group_id: &str,
    server: &str,
    drafts: &HashMap<String, SettingDraft>,
) -> Vec<SettingEditor> {
    let mut rows: Vec<&Value> = docs
        .iter()
        .filter(|doc| text(doc, "type") != "group" && text(doc, "group") == group_id)
        .collect();
    rows.sort_by(|a, b| {
        text(a, "section")
            .cmp(&text(b, "section"))
            .then(sorter(a).cmp(&sorter(b)))
            .then(label_key(a).cmp(&label_key(b)))
    });
    rows.into_iter()
        .map(|doc| setting_editor(doc, server, docs, drafts))
        .collect()
}

fn setting_editor(
    doc: &Value,
    server: &str,
    docs: &[Value],
    drafts: &HashMap<String, SettingDraft>,
) -> SettingEditor {
    let id = doc_id(doc);
    let kind = text(doc, "type");
    let stored = doc.get("value").cloned().unwrap_or(Value::Null);
    let package = doc.get("packageValue").cloned().unwrap_or(Value::Null);
    let draft = drafts.get(&id);
    let disabled = flag(doc, "blocked") || !enable_query_ok(doc, docs, drafts);
    let default_key = if draft.is_none() && i18n_default_query_matches(doc, docs, drafts) {
        format!("{id}_Default")
    } else {
        String::new()
    };
    let (field, secret, swatch) = field_text(&kind, &stored, doc, server, docs, drafts);
    let package_field = match kind.as_str() {
        "boolean" => {
            if package.as_bool().unwrap_or(false) {
                "1"
            } else {
                "0"
            }
        }
        .into(),
        "password" => String::new(),
        _ => scalar_text(&package),
    };
    let editor = draft
        .and_then(|draft| draft.editor.clone())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| text(doc, "editor"));
    let show_reset = kind != "asset"
        && kind != "action"
        && kind != "roomPick"
        && !flag(doc, "blocked")
        && !same_json(&stored, &package);
    SettingEditor {
        id,
        kind: editor_kind(&kind),
        section: text(doc, "section"),
        section_literal: text(doc, "section").contains(':'),
        label_key: label_key(doc),
        description_key: text(doc, "i18nDescription"),
        alert_key: text(doc, "alert"),
        placeholder: text(doc, "placeholder"),
        field,
        package_field,
        stored,
        disabled,
        read_only: flag(doc, "readonly") || disabled,
        multiline: flag(doc, "multiline") || kind == "code",
        secret,
        options: setting_options(&kind, doc),
        editor: if editor.is_empty() && kind == "color" {
            "color".into()
        } else {
            editor
        },
        editors: color_editors(doc),
        action_key: if kind == "action" {
            let label = text(doc, "actionText");
            if label.is_empty() {
                text(doc, "value")
            } else {
                label
            }
        } else {
            String::new()
        },
        swatch,
        show_reset,
        default_key,
    }
}

fn editor_kind(kind: &str) -> String {
    match kind {
        "boolean" => "bool",
        "select" | "language" => "select",
        "int" => "int",
        "password" => "password",
        "code" => "text",
        "color" => "color",
        "action" => "action",
        "asset" => "asset",
        "roomPick" => "readonly",
        "string" | "relativeUrl" | "font" => "string",
        _ => "string",
    }
    .into()
}

fn field_text(
    kind: &str,
    stored: &Value,
    doc: &Value,
    server: &str,
    docs: &[Value],
    drafts: &HashMap<String, SettingDraft>,
) -> (String, bool, String) {
    if let Some(draft) = drafts.get(&doc_id(doc)) {
        let swatch = if kind == "color" && draft.text.starts_with('#') {
            draft.text.clone()
        } else {
            String::new()
        };
        return (draft.text.clone(), kind == "password", swatch);
    }
    if i18n_default_query_matches(doc, docs, drafts) {
        return (String::new(), false, String::new());
    }
    match kind {
        "password" => (String::new(), true, String::new()),
        "boolean" => (
            if stored.as_bool().unwrap_or(false) {
                "1".into()
            } else {
                "0".into()
            },
            false,
            String::new(),
        ),
        "color" => {
            let text = scalar_text(stored);
            let swatch = if text.starts_with('#') {
                text.clone()
            } else {
                String::new()
            };
            (text, false, swatch)
        }
        "relativeUrl" => (
            absolute_url(server, &scalar_text(stored)),
            false,
            String::new(),
        ),
        "asset" => {
            let uploaded = stored
                .get("url")
                .and_then(|value| value.as_str())
                .is_some_and(|url| !url.is_empty());
            (
                if uploaded {
                    "File_uploaded".into()
                } else {
                    String::new()
                },
                false,
                String::new(),
            )
        }
        "roomPick" => {
            let names = stored
                .as_array()
                .map(|rooms| {
                    rooms
                        .iter()
                        .map(|room| text(room, "name"))
                        .filter(|name| !name.is_empty())
                        .collect::<Vec<_>>()
                        .join(", ")
                })
                .unwrap_or_default();
            (names, false, String::new())
        }
        "action" => (String::new(), false, String::new()),
        _ => (scalar_text(stored), false, String::new()),
    }
}

fn setting_options(kind: &str, doc: &Value) -> Vec<(String, String)> {
    match kind {
        "select" => doc
            .get("values")
            .and_then(|value| value.as_array())
            .into_iter()
            .flatten()
            .map(|option| {
                let key = text(option, "key");
                let label = text(option, "i18nLabel");
                (key.clone(), if label.is_empty() { key } else { label })
            })
            .collect(),
        "language" => language_options(),
        "boolean" => vec![("1".into(), "True".into()), ("0".into(), "False".into())],
        _ => Vec::new(),
    }
}

fn color_editors(doc: &Value) -> Vec<String> {
    let listed: Vec<String> = doc
        .get("allowedTypes")
        .and_then(|value| value.as_array())
        .into_iter()
        .flatten()
        .filter_map(|value| value.as_str().map(str::to_string))
        .collect();
    if listed.is_empty() && text(doc, "type") == "color" {
        vec!["color".into(), "expression".into()]
    } else {
        listed
    }
}

/// Language keys from the 0.74.3 `packages/rocketchat-i18n/i18n` files.
/// The select shows the code. `Default` is the empty key the template unshifts.
fn language_options() -> Vec<(String, String)> {
    let mut rows = vec![("".into(), "Default".into())];
    for code in LANGUAGE_CODES {
        rows.push(((*code).to_string(), (*code).to_string()));
    }
    rows
}

const LANGUAGE_CODES: &[&str] = &[
    "af", "ar", "az", "be-by", "bg", "bs", "ca", "cs", "cy", "da", "de", "de-at", "de-in", "el",
    "en", "eo", "es", "et", "eu", "fa", "fi", "fr", "he", "hr", "hu", "id", "it", "ja", "km", "ko",
    "ku", "lo", "lt", "lv", "mn", "ms-my", "nl", "no", "pl", "pt", "pt-br", "ro", "ru", "sk-sk",
    "sl-si", "sq", "sr", "sv", "ta-in", "th-th", "tr", "ug", "uk", "vi-vn", "zh", "zh-hk", "zh-tw",
];

/// `input-monitor` trims, then `parseInt` for ints and `value === '1'` for booleans.
pub fn parse_setting_input(kind: &str, text: &str) -> Value {
    let trimmed = text.trim();
    match kind {
        "boolean" | "bool" => Value::Bool(trimmed == "1" || trimmed == "true"),
        "int" => match js_parse_int(trimmed) {
            Some(number) => json!(number),
            None => Value::Null,
        },
        _ => Value::String(trimmed.to_string()),
    }
}

/// JavaScript `parseInt`: optional sign, then leading digits. Empty is NaN.
pub fn js_parse_int(text: &str) -> Option<i64> {
    let text = text.trim();
    let (sign, rest) = if let Some(rest) = text.strip_prefix('-') {
        (-1, rest)
    } else if let Some(rest) = text.strip_prefix('+') {
        (1, rest)
    } else {
        (1, text)
    };
    let digits: String = rest.chars().take_while(|ch| ch.is_ascii_digit()).collect();
    if digits.is_empty() {
        return None;
    }
    digits.parse::<i64>().ok().map(|number| number * sign)
}

fn enable_query_ok(doc: &Value, docs: &[Value], drafts: &HashMap<String, SettingDraft>) -> bool {
    let Some(query) = query_clauses(doc.get("enableQuery")) else {
        return true;
    };
    query
        .iter()
        .all(|clause| clause_matches(clause, docs, drafts))
}

fn i18n_default_query_matches(
    doc: &Value,
    docs: &[Value],
    drafts: &HashMap<String, SettingDraft>,
) -> bool {
    let Some(query) = query_clauses(doc.get("i18nDefaultQuery")) else {
        return false;
    };
    !query.is_empty()
        && query
            .iter()
            .all(|clause| clause_matches(clause, docs, drafts))
}

fn query_clauses(value: Option<&Value>) -> Option<Vec<Value>> {
    let value = value?;
    if value.is_null() {
        return None;
    }
    let parsed = if let Some(text) = value.as_str() {
        serde_json::from_str::<Value>(text).unwrap_or(Value::Null)
    } else {
        value.clone()
    };
    match parsed {
        Value::Array(items) => Some(items),
        Value::Object(_) => Some(vec![parsed]),
        _ => None,
    }
}

fn clause_matches(clause: &Value, docs: &[Value], drafts: &HashMap<String, SettingDraft>) -> bool {
    let Some(want) = clause.as_object() else {
        return false;
    };
    docs.iter().any(|doc| {
        let id = doc_id(doc);
        let working = drafts
            .get(&id)
            .map(|draft| parse_setting_input(&text(doc, "type"), &draft.text))
            .unwrap_or_else(|| doc.get("value").cloned().unwrap_or(Value::Null));
        want.iter().all(|(key, expected)| match key.as_str() {
            "_id" => expected.as_str() == Some(id.as_str()),
            "value" => same_json(&working, expected),
            _ => doc.get(key).is_some_and(|have| same_json(have, expected)),
        })
    })
}

/// Drafts whose parsed value differs from the stored value.
/// Unparseable ints are not sent (`parseInt` is NaN, which JSON cannot carry).
/// Password with no draft is left alone, so the secret is not rewritten.
pub fn changed_settings(
    docs: &[Value],
    group_id: &str,
    drafts: &HashMap<String, SettingDraft>,
) -> Vec<SettingChange> {
    let mut changes = Vec::new();
    for doc in docs {
        if text(doc, "type") == "group" || text(doc, "group") != group_id {
            continue;
        }
        let id = doc_id(doc);
        let Some(draft) = drafts.get(&id) else {
            continue;
        };
        let kind = text(doc, "type");
        if matches!(kind.as_str(), "asset" | "roomPick" | "action" | "group") {
            continue;
        }
        if kind == "int" && js_parse_int(draft.text.trim()).is_none() {
            continue;
        }
        let next = parse_setting_input(&kind, &draft.text);
        let stored = doc.get("value").cloned().unwrap_or(Value::Null);
        let stored_editor = text(doc, "editor");
        let editor = if kind == "color" {
            Some(
                draft
                    .editor
                    .clone()
                    .filter(|value| !value.is_empty())
                    .unwrap_or_else(|| {
                        if stored_editor.is_empty() {
                            "color".into()
                        } else {
                            stored_editor.clone()
                        }
                    }),
            )
        } else {
            None
        };
        let editor_changed = editor.as_ref().is_some_and(|value| {
            value != &stored_editor && !(value == "color" && stored_editor.is_empty())
        });
        if same_json(&stored, &next) && !editor_changed {
            continue;
        }
        changes.push(SettingChange {
            id,
            value: next,
            editor,
        });
    }
    changes
}

pub fn save_server_settings_params(changes: &[SettingChange]) -> Value {
    let rows: Vec<Value> = changes
        .iter()
        .map(|change| {
            let mut row = Map::new();
            row.insert("_id".into(), json!(change.id));
            row.insert("value".into(), change.value.clone());
            if let Some(editor) = &change.editor {
                row.insert("editor".into(), json!(editor));
            }
            Value::Object(row)
        })
        .collect();
    json!([rows])
}

pub fn settings_dirty(
    docs: &[Value],
    group_id: &str,
    drafts: &HashMap<String, SettingDraft>,
) -> bool {
    !changed_settings(docs, group_id, drafts).is_empty()
}

/// Section ids for `reset-group`. Empty string is the untitled section
/// (`section` missing or "").
pub fn section_setting_ids(docs: &[Value], group_id: &str, section: &str) -> Vec<String> {
    docs.iter()
        .filter(|doc| text(doc, "type") != "group" && text(doc, "group") == group_id)
        .filter(|doc| text(doc, "section") == section)
        .map(doc_id)
        .filter(|id| !id.is_empty())
        .collect()
}

pub fn package_field(doc: &Value) -> String {
    let kind = text(doc, "type");
    let package = doc.get("packageValue").cloned().unwrap_or(Value::Null);
    match kind.as_str() {
        "boolean" => {
            if package.as_bool().unwrap_or(false) {
                "1".into()
            } else {
                "0".into()
            }
        }
        "password" => scalar_text(&package),
        _ => scalar_text(&package),
    }
}

pub fn setting_action_method(doc: &Value) -> Option<String> {
    if text(doc, "type") != "action" {
        return None;
    }
    let method = text(doc, "value");
    if method.is_empty() {
        None
    } else {
        Some(method)
    }
}

/// True when any draft in the section parses to a real change.
pub fn section_has_changes(
    docs: &[Value],
    group_id: &str,
    section: &str,
    drafts: &HashMap<String, SettingDraft>,
) -> bool {
    let ids = section_setting_ids(docs, group_id, section);
    changed_settings(docs, group_id, drafts)
        .iter()
        .any(|change| ids.iter().any(|id| id == &change.id))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutgoingEvent {
    pub value: &'static str,
    pub label_key: &'static str,
    pub channel: bool,
    pub trigger_words: bool,
    pub target_room: bool,
}

pub const OUTGOING_EVENTS: &[OutgoingEvent] = &[
    OutgoingEvent {
        value: "sendMessage",
        label_key: "Integrations_Outgoing_Type_SendMessage",
        channel: true,
        trigger_words: true,
        target_room: false,
    },
    OutgoingEvent {
        value: "fileUploaded",
        label_key: "Integrations_Outgoing_Type_FileUploaded",
        channel: true,
        trigger_words: false,
        target_room: false,
    },
    OutgoingEvent {
        value: "roomArchived",
        label_key: "Integrations_Outgoing_Type_RoomArchived",
        channel: false,
        trigger_words: false,
        target_room: false,
    },
    OutgoingEvent {
        value: "roomCreated",
        label_key: "Integrations_Outgoing_Type_RoomCreated",
        channel: false,
        trigger_words: false,
        target_room: false,
    },
    OutgoingEvent {
        value: "roomJoined",
        label_key: "Integrations_Outgoing_Type_RoomJoined",
        channel: true,
        trigger_words: false,
        target_room: false,
    },
    OutgoingEvent {
        value: "roomLeft",
        label_key: "Integrations_Outgoing_Type_RoomLeft",
        channel: true,
        trigger_words: false,
        target_room: false,
    },
    OutgoingEvent {
        value: "userCreated",
        label_key: "Integrations_Outgoing_Type_UserCreated",
        channel: false,
        trigger_words: false,
        target_room: true,
    },
];

pub fn outgoing_event(value: &str) -> Option<&'static OutgoingEvent> {
    OUTGOING_EVENTS.iter().find(|event| event.value == value)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IntegrationSummary {
    pub id: String,
    pub incoming: bool,
    pub name: String,
    pub channel: String,
    pub username: String,
    pub event: String,
    pub event_label_key: String,
    pub created_by: String,
    pub created_at: String,
}

/// `integrations.html` draws Zapier and New integration inside
/// `{{#if hasPermission}}`. `integrations.js` `hasPermission` is
/// `hasAtLeastOnePermission(['manage-integrations', 'manage-own-integrations'])`.
pub fn integrations_show_zapier(manage_integrations: bool, manage_own: bool) -> bool {
    manage_integrations || manage_own
}

/// `route.js` name `admin-integrations-additional-zapier`.
pub const ZAPIER_ROUTE: &str = "/admin/integrations/additional/zapier";

/// In-app page for that route. The header is `sectionName="Zapier"`.
pub const ZAPIER_PAGE: &str = "integration-zapier";

/// `additional/zapier.html` script `src`. Opening it shows the script
/// (`/partner/legacy-widget-upgrade.js`), not the widget. `widget.html` is 404.
pub const ZAPIER_EMBED_SCRIPT: &str =
    "https://zapier.com/apps/embed/widget.js?services=rocketchat&html_id=zapier-goes-here";

/// Template body the system browser can run: `#zapier-goes-here` and that script.
pub fn zapier_embed_html() -> String {
    let mut html = String::from(
        "<!DOCTYPE html>\n<html>\n<head><meta charset=\"utf-8\"><title>Zapier</title></head>\n<body>\n<div id=\"zapier-goes-here\"></div>\n<script src=\"",
    );
    html.push_str(ZAPIER_EMBED_SCRIPT);
    html.push_str("\"></script>\n</body>\n</html>\n");
    html
}

/// `file://` URL of the embed document written at `path`.
pub fn zapier_embed_file_url(path: &std::path::Path) -> String {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map(|dir| dir.join(path))
            .unwrap_or_else(|_| path.to_path_buf())
    };
    // Windows paths arrive with backslashes and a drive letter; a file URL
    // needs forward slashes and the drive behind a leading slash
    // (file:///C:/...), or the embed page never loads.
    let text = absolute.to_string_lossy().replace('\\', "/");
    let mut url = String::from("file://");
    if !text.starts_with('/') {
        url.push('/');
    }
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'/' | b'-' | b'_' | b'.' | b'~'
            | b':' => {
                url.push(char::from(byte));
            }
            _ => url.push_str(&format!("%{byte:02X}")),
        }
    }
    url
}

/// Incoming rows first, then outgoing, each in publication order.
/// The empty-state line is the template's `{{else}}` of the each, so it is
/// only when the collection itself is empty.
pub fn integration_summaries(docs: &[Value]) -> Vec<IntegrationSummary> {
    let mut incoming = Vec::new();
    let mut outgoing = Vec::new();
    for doc in docs {
        let kind = text(doc, "type");
        let summary = IntegrationSummary {
            id: doc_id(doc),
            incoming: kind == "webhook-incoming",
            name: text(doc, "name"),
            channel: text(doc, "channel"),
            username: text(doc, "username"),
            event: text(doc, "event"),
            event_label_key: outgoing_event(&text(doc, "event"))
                .map(|event| event.label_key.to_string())
                .unwrap_or_default(),
            created_by: pointer_text(doc, "/_createdBy/username"),
            created_at: crate::ts_string(doc.get("_createdAt")),
        };
        if summary.id.is_empty() {
            continue;
        }
        if kind == "webhook-incoming" {
            incoming.push(summary);
        } else if kind == "webhook-outgoing" {
            outgoing.push(summary);
        }
    }
    incoming.extend(outgoing);
    incoming
}

pub struct IncomingDraft<'a> {
    pub enabled: bool,
    pub name: &'a str,
    pub channel: &'a str,
    pub username: &'a str,
    pub alias: &'a str,
    pub emoji: &'a str,
    pub avatar: &'a str,
    pub script_enabled: bool,
    pub script: &'a str,
}

pub fn incoming_integration(draft: IncomingDraft<'_>) -> Result<Value, &'static str> {
    if draft.channel.trim().is_empty() {
        return Err("The_channel_name_is_required");
    }
    if draft.username.trim().is_empty() {
        return Err("The_username_is_required");
    }
    Ok(optional_object(&[
        ("enabled", Some(json!(draft.enabled))),
        ("channel", Some(json!(draft.channel.trim()))),
        ("username", Some(json!(draft.username.trim()))),
        ("name", non_empty(draft.name)),
        ("alias", non_empty(draft.alias)),
        ("emoji", non_empty(draft.emoji)),
        ("avatar", non_empty(draft.avatar)),
        ("script", non_empty(draft.script)),
        ("scriptEnabled", Some(json!(draft.script_enabled))),
    ]))
}

pub struct OutgoingDraft<'a> {
    pub event: &'a str,
    pub enabled: bool,
    pub name: &'a str,
    pub channel: &'a str,
    pub username: &'a str,
    pub alias: &'a str,
    pub emoji: &'a str,
    pub avatar: &'a str,
    pub urls: &'a str,
    pub token: &'a str,
    pub script_enabled: bool,
    pub script: &'a str,
    pub impersonate: bool,
    pub words: &'a str,
    pub word_anywhere: bool,
    pub run_on_edits: bool,
    pub target_room: &'a str,
    pub retry: bool,
    pub retry_count: &'a str,
    pub retry_delay: &'a str,
}

pub fn outgoing_integration(draft: OutgoingDraft<'_>) -> Result<Value, &'static str> {
    let event = outgoing_event(draft.event.trim()).ok_or("Event_Trigger")?;
    if draft.username.trim().is_empty() && !draft.impersonate {
        return Err("The_username_is_required");
    }
    let urls: Vec<&str> = draft
        .urls
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    if urls.is_empty() {
        return Err("You_should_inform_one_url_at_least");
    }
    if event.channel && draft.channel.trim().is_empty() {
        return Err("Channel");
    }
    if event.target_room && draft.target_room.trim().is_empty() {
        return Err("TargetRoom");
    }
    let words: Vec<&str> = draft
        .words
        .split(',')
        .map(str::trim)
        .filter(|word| !word.is_empty())
        .collect();
    let retry_count = js_parse_int(draft.retry_count)
        .filter(|count| *count != 0)
        .unwrap_or(6);
    let delay = if draft.retry_delay.trim().is_empty() {
        "powers-of-ten"
    } else {
        draft.retry_delay.trim()
    };
    Ok(optional_object(&[
        ("event", Some(json!(event.value))),
        ("enabled", Some(json!(draft.enabled))),
        ("username", Some(json!(draft.username.trim()))),
        (
            "channel",
            event.channel.then(|| non_empty(draft.channel)).flatten(),
        ),
        (
            "targetRoom",
            event
                .target_room
                .then(|| non_empty(draft.target_room))
                .flatten(),
        ),
        ("alias", non_empty(draft.alias)),
        ("emoji", non_empty(draft.emoji)),
        ("avatar", non_empty(draft.avatar)),
        ("name", non_empty(draft.name)),
        ("triggerWords", event.trigger_words.then(|| json!(words))),
        ("urls", Some(json!(urls))),
        ("token", non_empty(draft.token)),
        ("script", non_empty(draft.script)),
        ("scriptEnabled", Some(json!(draft.script_enabled))),
        ("impersonateUser", Some(json!(draft.impersonate))),
        ("retryFailedCalls", Some(json!(draft.retry))),
        ("retryCount", Some(json!(retry_count))),
        ("retryDelay", Some(json!(delay))),
        (
            "triggerWordAnywhere",
            Some(json!(event.trigger_words && draft.word_anywhere)),
        ),
        (
            "runOnEdits",
            Some(json!(event.trigger_words && draft.run_on_edits)),
        ),
    ]))
}

fn non_empty(text: &str) -> Option<Value> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(json!(trimmed))
    }
}

fn optional_object(pairs: &[(&str, Option<Value>)]) -> Value {
    let mut object = Map::new();
    for (key, value) in pairs {
        if let Some(value) = value {
            object.insert((*key).to_string(), value.clone());
        }
    }
    Value::Object(object)
}

pub fn incoming_webhook_url(server: &str, id: &str, token: &str) -> String {
    if id.is_empty() || token.is_empty() {
        return String::new();
    }
    absolute_url(server, &format!("hooks/{id}/{token}"))
}

pub fn incoming_curl(url: &str, alias: &str, emoji: &str, avatar: &str) -> String {
    if url.is_empty() {
        return String::new();
    }
    let mut data = Map::new();
    if let Some(value) = non_empty(alias) {
        data.insert("username".into(), value);
    }
    if let Some(value) = non_empty(emoji) {
        data.insert("icon_emoji".into(), value);
    }
    if let Some(value) = non_empty(avatar) {
        data.insert("icon_url".into(), value);
    }
    data.insert("text".into(), json!("Example message"));
    data.insert(
        "attachments".into(),
        json!([{
            "title": "Rocket.Chat",
            "title_link": "https://rocket.chat",
            "text": "Rocket.Chat, the best open source chat",
            "image_url": "/images/integration-attachment-example.png",
            "color": "#764FA5"
        }]),
    );
    format!(
        "curl -X POST -H 'Content-Type: application/json' --data '{}' {url}",
        Value::Object(data)
    )
}

/// `integrationsOutgoingHistory.js` starts at 25 and adds 25 when `.content`
/// is scrolled to the bottom.
pub const INTEGRATION_HISTORY_PAGE: i64 = 25;

/// One `integration_history` row, newest `_updatedAt` first. Optional fields
/// are `Some` when the key is present, including a null value (`hasProperty`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IntegrationHistory {
    pub id: String,
    pub created_at: String,
    pub updated_at: String,
    /// `iconClass`: `error`, then `success` when `finished`, otherwise still running.
    pub tone: &'static str,
    /// `statusI18n`: `typeof error !== 'undefined' && error`.
    pub failed: bool,
    pub event: String,
    pub event_label_key: String,
    pub step: String,
    /// `jsonStringify(history.data)`. Empty when the value is missing or falsy.
    pub data: String,
    pub prepare_sent: Option<String>,
    pub process_sent: Option<String>,
    pub url: Option<String>,
    pub http_call: Option<String>,
    pub http_error: Option<String>,
    pub http_result: Option<String>,
    pub error_stack: Option<String>,
}

/// The history page is the outgoing form's History button. `manage-integrations`
/// sees any outgoing row. `manage-own-integrations` sees only rows it created.
pub fn outgoing_history_allowed(doc: Option<&Value>, manage_all: bool, user_id: &str) -> bool {
    let Some(doc) = doc else {
        return false;
    };
    if text(doc, "type") != "webhook-outgoing" {
        return false;
    }
    if manage_all {
        return true;
    }
    !user_id.is_empty() && pointer_text(doc, "/_createdBy/_id") == user_id
}

/// Publication `integrationHistory(integrationId, limit)`.
pub fn integration_history_params(id: &str, limit: i64) -> Value {
    let limit = if limit > 0 {
        limit
    } else {
        INTEGRATION_HISTORY_PAGE
    };
    json!([id, limit])
}

/// DDP `replayOutgoingIntegration({ integrationId, historyId })`.
pub fn replay_outgoing_integration_params(integration_id: &str, history_id: &str) -> Value {
    json!([{ "integrationId": integration_id, "historyId": history_id }])
}

/// DDP `clearIntegrationHistory(integrationId)`.
pub fn clear_integration_history_params(id: &str) -> Value {
    json!([id])
}

/// A full window can have another page. The template's `count() > limit` never
/// holds: the publication passes that same `limit` to Mongo. Scrolling still
/// adds 25, which is the case `count == limit`.
pub fn integration_history_more(count: usize, limit: i64) -> bool {
    limit > 0 && count as i64 >= limit
}

/// `histories()` sorted by `_updatedAt` descending, then id so a tie is stable.
pub fn integration_history(docs: &[Value]) -> Vec<IntegrationHistory> {
    let mut rows: Vec<(i64, IntegrationHistory)> = docs
        .iter()
        .filter_map(|doc| {
            let id = doc_id(doc);
            if id.is_empty() {
                return None;
            }
            let event = text(doc, "event");
            let failed = doc.get("error").is_some_and(js_truthy);
            let finished = doc.get("finished").is_some_and(js_truthy);
            let tone = if failed {
                "error"
            } else if finished {
                "success"
            } else {
                "pending"
            };
            Some((
                ts_millis(doc.get("_updatedAt")),
                IntegrationHistory {
                    id,
                    created_at: crate::ts_string(doc.get("_createdAt")),
                    updated_at: crate::ts_string(doc.get("_updatedAt")),
                    tone,
                    failed,
                    event_label_key: outgoing_event(&event)
                        .map(|item| item.label_key.to_string())
                        .unwrap_or_default(),
                    event,
                    step: text(doc, "step"),
                    data: doc.get("data").map(history_json).unwrap_or_default(),
                    prepare_sent: optional_json(doc, "prepareSentMessage"),
                    process_sent: optional_json(doc, "processSentMessage"),
                    url: optional_plain(doc, "url"),
                    http_call: optional_json(doc, "httpCallData"),
                    http_error: optional_json(doc, "httpError"),
                    http_result: optional_json(doc, "httpResult"),
                    error_stack: optional_json(doc, "errorStack"),
                },
            ))
        })
        .collect();
    rows.sort_by(|left, right| right.0.cmp(&left.0).then(right.1.id.cmp(&left.1.id)));
    rows.into_iter().map(|(_, row)| row).collect()
}

/// `jsonStringify`: a falsy value is `""`, an object is pretty JSON, anything
/// else is its text. Highlight.js is not applied.
fn history_json(value: &Value) -> String {
    if !js_truthy(value) {
        return String::new();
    }
    if value.is_object() || value.is_array() {
        serde_json::to_string_pretty(value).unwrap_or_default()
    } else {
        scalar_string(value).unwrap_or_default()
    }
}

fn optional_json(doc: &Value, key: &str) -> Option<String> {
    doc.get(key).map(history_json)
}

/// `{{ history.url }}` prints a string. A null still shows the row.
fn optional_plain(doc: &Value, key: &str) -> Option<String> {
    doc.get(key).map(|value| match value {
        Value::String(text) => text.clone(),
        Value::Null => String::new(),
        other => scalar_string(other).unwrap_or_default(),
    })
}

fn js_truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(on) => *on,
        Value::Number(number) => number.as_f64().is_some_and(|number| number != 0.0),
        Value::String(text) => !text.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

/// `Mailer.sendMail`. Empty from and a body without `[unsubscribe]` are
/// rejected before the call, with the mailer's own error keys.
pub fn mailer_params(
    from: &str,
    subject: &str,
    body: &str,
    dry_run: bool,
    query: &str,
) -> Result<Value, &'static str> {
    if from.trim().is_empty() {
        return Err("error-invalid-from-address");
    }
    if !body.contains("[unsubscribe]") {
        return Err("error-missing-unsubscribe-link");
    }
    let dry = if dry_run { json!("1") } else { Value::Null };
    Ok(json!([from.trim(), subject, body, dry, query]))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogLine {
    pub id: String,
    pub text: String,
    pub ts: i64,
}

/// `stdout` documents, oldest first, ANSI color stripped. The web client
/// paints the same string through `ansispan`.
pub fn log_lines(docs: &[Value]) -> Vec<LogLine> {
    let mut lines: Vec<LogLine> = docs
        .iter()
        .map(|doc| LogLine {
            id: doc_id(doc),
            text: strip_ansi(&text(doc, "string")),
            ts: ts_millis(doc.get("ts")),
        })
        .collect();
    lines.sort_by(|a, b| a.ts.cmp(&b.ts).then(a.id.cmp(&b.id)));
    lines
}

pub fn strip_ansi(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\u{1b}' && chars.peek() == Some(&'[') {
            chars.next();
            for next in chars.by_ref() {
                if next.is_ascii_alphabetic() {
                    break;
                }
            }
            continue;
        }
        out.push(ch);
    }
    out
}

fn ts_millis(value: Option<&Value>) -> i64 {
    let Some(value) = value else {
        return 0;
    };
    if let Some(ms) = value.get("$date").and_then(date_number) {
        return ms;
    }
    if let Some(ms) = date_number(value) {
        return ms;
    }
    if let Some(text) = value.as_str() {
        if let Some(ms) = crate::iso_millis(text) {
            return ms;
        }
    }
    0
}

fn date_number(value: &Value) -> Option<i64> {
    value
        .as_i64()
        .or_else(|| value.as_u64().and_then(|number| i64::try_from(number).ok()))
        .or_else(|| value.as_f64().map(|number| number as i64))
}

fn doc_id(doc: &Value) -> String {
    text(doc, "_id")
}

fn text(doc: &Value, key: &str) -> String {
    doc.get(key).and_then(scalar_string).unwrap_or_default()
}

fn pointer_text(doc: &Value, pointer: &str) -> String {
    doc.pointer(pointer)
        .and_then(scalar_string)
        .unwrap_or_default()
}

fn scalar_string(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        Value::Bool(on) => Some(on.to_string()),
        _ => None,
    }
}

fn scalar_text(value: &Value) -> String {
    scalar_string(value).unwrap_or_default()
}

fn flag(doc: &Value, key: &str) -> bool {
    doc.get(key)
        .and_then(|value| value.as_bool())
        .unwrap_or(false)
}

fn sorter(doc: &Value) -> i64 {
    doc.get("sorter")
        .and_then(|value| value.as_i64())
        .unwrap_or(0)
}

fn label_key(doc: &Value) -> String {
    let label = text(doc, "i18nLabel");
    if label.is_empty() {
        doc_id(doc)
    } else {
        label
    }
}

fn string_list(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(|value| value.as_array())
        .map(|list| {
            list.iter()
                .filter_map(|item| item.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

fn same_json(left: &Value, right: &Value) -> bool {
    match (left, right) {
        (Value::Number(a), Value::Number(b)) => a.as_f64() == b.as_f64(),
        _ => left == right,
    }
}

fn absolute_url(server: &str, path: &str) -> String {
    if path.is_empty() {
        return String::new();
    }
    if path.starts_with("http://") || path.starts_with("https://") {
        return path.to_string();
    }
    format!(
        "{}/{}",
        server.trim_end_matches('/'),
        path.trim_start_matches('/')
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn perm(id: &str, roles: &[&str]) -> Value {
        json!({"_id": id, "roles": roles})
    }

    fn role(id: &str, scope: &str, protected: bool) -> Value {
        json!({
            "_id": id,
            "description": format!("{id} role"),
            "scope": scope,
            "protected": protected,
            "mandatory2fa": false
        })
    }

    #[test]
    fn permission_grid_sorts_rows_and_orders_roles_like_the_original() {
        let (roles, rows) = permission_matrix(
            &[
                perm("edit-message", &["admin"]),
                perm("access-permissions", &["admin", "owner"]),
            ],
            &[
                role("owner", "Subscriptions", false),
                role("admin", "Users", true),
            ],
        );
        assert_eq!(roles[0].id, "admin");
        assert!(roles[0].protected);
        assert_eq!(roles[1].id, "owner");
        assert_eq!(rows[0].id, "access-permissions");
        assert!(rows[0].cells[0].granted);
        assert!(rows[0].cells[1].granted);
        assert!(rows[1].cells[0].granted);
        assert!(!rows[1].cells[1].granted);
        assert_eq!(
            permission_toggle_method(true),
            "authorization:removeRoleFromPermission"
        );
        assert_eq!(
            permission_toggle_params("edit-message", "admin"),
            json!(["edit-message", "admin"])
        );
    }

    #[test]
    fn toggle_updates_the_local_roles_array() {
        let mut doc = perm("edit-message", &["admin"]);
        assert!(apply_permission_toggle(&mut doc, "owner"));
        assert!(!apply_permission_toggle(&mut doc, "admin"));
        assert_eq!(doc["roles"], json!(["owner"]));
        let held = permissions_for_roles(&[doc], &["owner"]);
        assert_eq!(held, vec!["edit-message".to_string()]);
    }

    #[test]
    fn role_form_matches_the_save_and_user_calls() {
        assert_eq!(
            save_role_params("helper", "Helps", "nope", true),
            json!([{"name": "helper", "description": "Helps", "scope": "Users", "mandatory2fa": true}])
        );
        assert_eq!(normalize_scope("Subscriptions"), "Subscriptions");
        assert_eq!(role_delete_error(true), Some("error-delete-protected-role"));
        assert_eq!(
            add_user_to_role_params("helper", "  ", None),
            Err("Please_fill_a_username")
        );
        assert_eq!(
            add_user_to_role_params("helper", "ada", None).unwrap(),
            json!(["helper", "ada", null])
        );
        assert_eq!(
            remove_user_from_role_params("moderator", "ada", Some("ROOM")),
            json!(["moderator", "ada", "ROOM"])
        );
        assert_eq!(
            users_in_role_params("admin", None, 50),
            json!(["admin", null, 50])
        );
    }

    fn setting(id: &str, kind: &str, value: Value, extra: Value) -> Value {
        let mut doc = json!({
            "_id": id,
            "type": kind,
            "group": "General",
            "section": "Layout",
            "sorter": 1,
            "i18nLabel": id,
            "value": value,
            "packageValue": value
        });
        if let (Some(obj), Some(more)) = (doc.as_object_mut(), extra.as_object()) {
            for (key, value) in more {
                obj.insert(key.clone(), value.clone());
            }
        }
        doc
    }

    #[test]
    fn save_settings_sends_only_real_edits_with_the_right_types() {
        let docs = vec![
            setting("Site_Name", "string", json!("Rocket.Chat"), json!({})),
            setting("Accounts_Login", "boolean", json!(false), json!({})),
            setting("API_User_Limit", "int", json!(10), json!({})),
            setting("SMTP_Password", "password", json!("secret"), json!({})),
        ];
        let mut drafts = HashMap::new();
        drafts.insert(
            "Site_Name".into(),
            SettingDraft {
                text: "  Zocket  ".into(),
                editor: None,
            },
        );
        drafts.insert(
            "Accounts_Login".into(),
            SettingDraft {
                text: "1".into(),
                editor: None,
            },
        );
        drafts.insert(
            "API_User_Limit".into(),
            SettingDraft {
                text: "12abc".into(),
                editor: None,
            },
        );
        drafts.insert(
            "SMTP_Password".into(),
            SettingDraft {
                text: "secret".into(),
                editor: None,
            },
        );
        let changes = changed_settings(&docs, "General", &drafts);
        assert_eq!(changes.len(), 3);
        assert_eq!(changes[0].value, json!("Zocket"));
        assert_eq!(changes[1].value, json!(true));
        assert_eq!(changes[2].value, json!(12));
        assert!(!settings_dirty(
            &docs,
            "General",
            &HashMap::from([(
                "API_User_Limit".into(),
                SettingDraft {
                    text: "10".into(),
                    editor: None
                }
            )])
        ));
        let params = save_server_settings_params(&changes);
        assert_eq!(params[0][0]["_id"], "Site_Name");
        assert!(params[0][0].get("editor").is_none());
    }

    #[test]
    fn enable_query_uses_unsaved_boolean_drafts() {
        let docs = vec![
            setting("AutoTranslate_Enabled", "boolean", json!(false), json!({})),
            setting(
                "AutoTranslate_GoogleAPIKey",
                "string",
                json!(""),
                json!({"enableQuery": {"_id": "AutoTranslate_Enabled", "value": true}}),
            ),
        ];
        let editors = setting_editors(&docs, "General", "http://localhost:3000", &HashMap::new());
        assert!(editors[1].disabled);
        let drafts = HashMap::from([(
            "AutoTranslate_Enabled".into(),
            SettingDraft {
                text: "1".into(),
                editor: None,
            },
        )]);
        let editors = setting_editors(&docs, "General", "http://localhost:3000", &drafts);
        assert!(
            !editors
                .iter()
                .find(|row| row.id == "AutoTranslate_GoogleAPIKey")
                .unwrap()
                .disabled
        );
    }

    #[test]
    fn parse_int_matches_javascript() {
        assert_eq!(js_parse_int("  -8 "), Some(-8));
        assert_eq!(js_parse_int("1.9"), Some(1));
        assert_eq!(js_parse_int(""), None);
        assert_eq!(js_parse_int("abc"), None);
    }

    #[test]
    fn integrations_split_and_validate_like_the_forms() {
        let docs = vec![
            json!({"_id": "out", "type": "webhook-outgoing", "name": "Hook", "event": "sendMessage", "username": "bot", "channel": "#general", "_createdBy": {"username": "ada"}, "_createdAt": "2020-01-02T03:04:05.000Z"}),
            json!({"_id": "in", "type": "webhook-incoming", "name": "", "channel": "#general", "username": "bot"}),
        ];
        let rows = integration_summaries(&docs);
        assert!(rows[0].incoming);
        assert_eq!(
            rows[1].event_label_key,
            "Integrations_Outgoing_Type_SendMessage"
        );
        assert_eq!(rows[1].created_by, "ada");
        assert_eq!(
            incoming_integration(IncomingDraft {
                enabled: true,
                name: "",
                channel: " ",
                username: "bot",
                alias: "",
                emoji: "",
                avatar: "",
                script_enabled: false,
                script: "",
            }),
            Err("The_channel_name_is_required")
        );
        let saved = incoming_integration(IncomingDraft {
            enabled: true,
            name: "",
            channel: "#general",
            username: "bot",
            alias: "",
            emoji: ":smile:",
            avatar: "",
            script_enabled: false,
            script: "",
        })
        .unwrap();
        assert!(saved.get("name").is_none());
        assert_eq!(saved["emoji"], ":smile:");
        assert_eq!(
            outgoing_integration(OutgoingDraft {
                event: "sendMessage",
                enabled: true,
                name: "",
                channel: "#general",
                username: "",
                alias: "",
                emoji: "",
                avatar: "",
                urls: "\n",
                token: "",
                script_enabled: false,
                script: "",
                impersonate: false,
                words: "",
                word_anywhere: false,
                run_on_edits: false,
                target_room: "",
                retry: false,
                retry_count: "",
                retry_delay: "",
            }),
            Err("The_username_is_required")
        );
        let outgoing = outgoing_integration(OutgoingDraft {
            event: "userCreated",
            enabled: false,
            name: "Welcome",
            channel: "",
            username: "bot",
            alias: "",
            emoji: "",
            avatar: "",
            urls: "https://example.test/a\n\nhttps://example.test/b",
            token: "",
            script_enabled: false,
            script: "",
            impersonate: false,
            words: "",
            word_anywhere: true,
            run_on_edits: true,
            target_room: "#town-square",
            retry: true,
            retry_count: "0",
            retry_delay: "",
        })
        .unwrap();
        assert_eq!(
            outgoing["urls"],
            json!(["https://example.test/a", "https://example.test/b"])
        );
        assert_eq!(outgoing["retryCount"], 6);
        assert_eq!(outgoing["retryDelay"], "powers-of-ten");
        assert_eq!(outgoing["triggerWordAnywhere"], false);
        assert_eq!(
            incoming_webhook_url("http://localhost:3000", "in", "tok"),
            "http://localhost:3000/hooks/in/tok"
        );
    }

    #[test]
    fn zapier_button_follows_has_permission_and_the_embed_opens_as_a_document() {
        assert!(integrations_show_zapier(true, false));
        assert!(integrations_show_zapier(false, true));
        assert!(integrations_show_zapier(true, true));
        assert!(!integrations_show_zapier(false, false));
        assert_eq!(ZAPIER_ROUTE, "/admin/integrations/additional/zapier");
        assert_eq!(ZAPIER_PAGE, "integration-zapier");
        let html = zapier_embed_html();
        assert!(html.contains("id=\"zapier-goes-here\""));
        assert!(html.contains(&format!("src=\"{ZAPIER_EMBED_SCRIPT}\"")));
        assert_eq!(
            ZAPIER_EMBED_SCRIPT,
            "https://zapier.com/apps/embed/widget.js?services=rocketchat&html_id=zapier-goes-here"
        );
        #[cfg(windows)]
        {
            assert_eq!(
                zapier_embed_file_url(std::path::Path::new(r"C:\tmp\zocket-zapier-embed.html")),
                "file:///C:/tmp/zocket-zapier-embed.html"
            );
            assert_eq!(
                zapier_embed_file_url(std::path::Path::new(r"C:\tmp\a b.html")),
                "file:///C:/tmp/a%20b.html"
            );
        }
        #[cfg(not(windows))]
        {
            assert_eq!(
                zapier_embed_file_url(std::path::Path::new("/tmp/zocket-zapier-embed.html")),
                "file:///tmp/zocket-zapier-embed.html"
            );
            assert_eq!(
                zapier_embed_file_url(std::path::Path::new("/tmp/a b.html")),
                "file:///tmp/a%20b.html"
            );
        }
        assert!(integration_summaries(&[]).is_empty());
        let rows = integration_summaries(&[
            json!({"_id": "out", "type": "webhook-outgoing", "name": "Hook"}),
            json!({"_id": "in", "type": "webhook-incoming", "name": "In"}),
        ]);
        assert_eq!(rows[0].id, "in");
        assert!(rows[0].incoming);
        assert_eq!(rows[1].id, "out");
        assert!(!rows[1].incoming);
    }

    #[test]
    fn mailer_rejects_a_blank_from_and_a_body_without_unsubscribe() {
        assert_eq!(
            mailer_params("", "Hi", "Hello [unsubscribe]", false, ""),
            Err("error-invalid-from-address")
        );
        assert_eq!(
            mailer_params("a@b.c", "Hi", "Hello", true, ""),
            Err("error-missing-unsubscribe-link")
        );
        assert_eq!(
            mailer_params(" a@b.c ", "Hi", "Bye [unsubscribe]", true, "").unwrap(),
            json!(["a@b.c", "Hi", "Bye [unsubscribe]", "1", ""])
        );
    }

    #[test]
    fn outgoing_history_sorts_newest_first_and_keeps_present_fields() {
        let docs = vec![
            json!({
                "_id": "old",
                "event": "sendMessage",
                "step": "start",
                "finished": true,
                "_createdAt": {"$date": 1_700_000_000_000_i64},
                "_updatedAt": {"$date": 1_700_000_000_000_i64},
                "data": {"room": "general"},
                "url": "https://example.test/hook"
            }),
            json!({
                "_id": "new",
                "event": "fileUploaded",
                "step": "after-http-call",
                "error": true,
                "finished": false,
                "_createdAt": {"$date": 1_700_000_100_000_i64},
                "_updatedAt": {"$date": 1_700_000_100_000_i64},
                "data": null,
                "httpResult": "{\n  \"ok\": 1\n}",
                "errorStack": "Error: no",
                "prepareSentMessage": {"msg": "hi"}
            }),
            json!({
                "_id": "run",
                "event": "nope",
                "step": "pre-http-call",
                "_updatedAt": {"$date": 1_700_000_050_000_i64},
                "httpError": null
            }),
        ];
        let rows = integration_history(&docs);
        assert_eq!(
            rows.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(),
            vec!["new", "run", "old"]
        );
        assert!(rows[0].failed);
        assert_eq!(rows[0].tone, "error");
        assert_eq!(rows[0].data, "");
        assert_eq!(rows[0].http_result.as_deref(), Some("{\n  \"ok\": 1\n}"));
        assert_eq!(rows[0].error_stack.as_deref(), Some("Error: no"));
        assert!(rows[0].prepare_sent.as_ref().unwrap().contains("\"msg\""));
        assert!(rows[0].url.is_none());
        assert_eq!(
            rows[0].event_label_key,
            "Integrations_Outgoing_Type_FileUploaded"
        );
        assert!(!rows[1].failed);
        assert_eq!(rows[1].tone, "pending");
        assert_eq!(rows[1].http_error.as_deref(), Some(""));
        assert_eq!(rows[1].event_label_key, "");
        assert_eq!(rows[1].event, "nope");
        assert!(!rows[2].failed);
        assert_eq!(rows[2].tone, "success");
        assert!(rows[2].data.contains("\"room\""));
        assert_eq!(rows[2].url.as_deref(), Some("https://example.test/hook"));
        assert!(rows[2].http_result.is_none());
        assert_eq!(
            rows[2].event_label_key,
            "Integrations_Outgoing_Type_SendMessage"
        );
        let quiet = integration_history(&[json!({
            "_id": "ok",
            "error": false,
            "finished": true,
            "data": 0
        })]);
        assert!(!quiet[0].failed);
        assert_eq!(quiet[0].data, "");
    }

    #[test]
    fn outgoing_history_calls_and_who_may_open_them() {
        assert_eq!(
            integration_history_params("out", 0),
            json!(["out", INTEGRATION_HISTORY_PAGE])
        );
        assert_eq!(integration_history_params("out", 50), json!(["out", 50]));
        assert_eq!(
            replay_outgoing_integration_params("out", "hist"),
            json!([{"integrationId": "out", "historyId": "hist"}])
        );
        assert_eq!(clear_integration_history_params("out"), json!(["out"]));
        assert!(!integration_history_more(24, 25));
        assert!(integration_history_more(25, 25));
        let outgoing = json!({
            "_id": "out",
            "type": "webhook-outgoing",
            "_createdBy": {"_id": "ada"}
        });
        let incoming =
            json!({"_id": "in", "type": "webhook-incoming", "_createdBy": {"_id": "ada"}});
        assert!(outgoing_history_allowed(Some(&outgoing), true, "other"));
        assert!(outgoing_history_allowed(Some(&outgoing), false, "ada"));
        assert!(!outgoing_history_allowed(Some(&outgoing), false, "other"));
        assert!(!outgoing_history_allowed(Some(&incoming), true, "ada"));
        assert!(!outgoing_history_allowed(None, true, "ada"));
    }

    #[test]
    fn logs_strip_ansi_and_sort_by_time() {
        let docs = vec![
            json!({"_id": "b", "string": "\u{1b}[31msecond\u{1b}[0m", "ts": {"$date": 20}}),
            json!({"_id": "a", "string": "first", "ts": {"$date": 10}}),
        ];
        let lines = log_lines(&docs);
        assert_eq!(lines[0].text, "first");
        assert_eq!(lines[1].text, "second");
    }
}
