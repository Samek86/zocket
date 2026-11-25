//! Room info edit and invite, as the 0.74.3 flex tab does them.
//!
//! `channelSettings.js` saves each changed field on its own. Text and switches
//! go to DDP `saveRoomSettings(rid, setting, value)` with the `RoomSettingsEnum`
//! names (`roomName`, `roomTopic`, `roomType`, `readOnly`, …). Archive calls
//! `archiveRoom` / `unarchiveRoom`, not `saveRoomSettings`. The invite tab
//! (`inviteUsers.js`) calls `addUsersToRoom({ rid, users })`.
//!
//! Which rows are on the form comes from `allowRoomSettingChange` in
//! `roomTypes/{public,private,direct}.js` plus the `canView` / `canEdit`
//! functions in `channelSettings.js`. Private groups fall through
//! `SYSTEM_MESSAGES` into the E2E case, so system messages there follow
//! `E2E_Enable`.

use serde_json::{json, Value};

use crate::ddp::method_call;
use crate::directory::channel_name;

/// `saveRoomSettings` arguments: `(rid, setting, value)`.
pub fn save_room_settings_params(rid: &str, setting: &str, value: Value) -> Value {
    json!([rid, setting, value])
}

/// `archiveRoom` / `unarchiveRoom` / `eraseRoom`: one room id.
pub fn room_id_params(rid: &str) -> Value {
    json!([rid])
}

/// `addUsersToRoom` arguments. `users` is usernames, the list `inviteUsers.js` sends.
pub fn add_users_to_room_params(rid: &str, users: &[String]) -> Value {
    json!([{ "rid": rid, "users": users }])
}

/// The DDP object `Meteor.call` writes. `id` is the client call id.
pub fn method_frame(id: &str, method: &str, params: Value) -> Value {
    method_call(id, method, params)
}

/// Arguments of the `userAutocomplete` publication: `[{ term, exceptions }]`.
pub fn user_autocomplete_params(term: &str, exceptions: &[String]) -> Value {
    json!([{ "term": term, "exceptions": exceptions }])
}

/// Publication `userAutocomplete` as `inviteUsers.js` and `createChannel.js` subscribe.
pub fn user_autocomplete_sub(id: &str, term: &str, exceptions: &[String]) -> Value {
    json!({
        "msg": "sub",
        "id": id,
        "name": "userAutocomplete",
        "params": user_autocomplete_params(term, exceptions)
    })
}

/// Room document fields the edit form reads. `kind` is `c`, `p`, or `d`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoomFacts {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub fname: String,
    pub topic: String,
    pub announcement: String,
    pub description: String,
    pub read_only: bool,
    pub react_when_read_only: bool,
    pub archived: bool,
    pub system_messages: bool,
    pub encrypted: bool,
    pub broadcast: bool,
    pub default_room: bool,
    pub join_code_required: bool,
    pub retention_enabled: Option<bool>,
    pub retention_override: bool,
    pub retention_max_age: Option<i64>,
    pub retention_exclude_pinned: bool,
    pub retention_files_only: bool,
}

/// Server settings the form consults. Days default to 30 when the setting is absent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoomPolicy {
    pub allow_special_chars: bool,
    pub name_validation: String,
    pub e2e_enabled: bool,
    pub retention_enabled: bool,
    pub applies_channels: bool,
    pub applies_groups: bool,
    pub applies_dms: bool,
    pub max_age_channels: i64,
    pub max_age_groups: i64,
    pub max_age_dms: i64,
}

impl Default for RoomPolicy {
    fn default() -> Self {
        Self {
            allow_special_chars: false,
            name_validation: "[0-9a-zA-Z-_.]+".into(),
            e2e_enabled: false,
            retention_enabled: false,
            applies_channels: false,
            applies_groups: false,
            applies_dms: false,
            max_age_channels: 30,
            max_age_groups: 30,
            max_age_dms: 30,
        }
    }
}

impl RoomPolicy {
    pub fn max_age(&self, kind: &str) -> i64 {
        match kind {
            "c" => self.max_age_channels,
            "p" => self.max_age_groups,
            "d" => self.max_age_dms,
            _ => 30,
        }
    }

    /// `retentionEnabled(type)` in `channelSettings.js`: the global applies-to flag.
    pub fn retention_applies(&self, kind: &str) -> bool {
        match kind {
            "c" => self.applies_channels,
            "p" => self.applies_groups,
            "d" => self.applies_dms,
            _ => false,
        }
    }
}

/// Permissions `channelSettings.js` and `addUsersToRoom` check. Unscoped, the
/// way this client stores `permissions.listAll`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RoomPerms {
    pub edit_room: bool,
    pub create_c: bool,
    pub create_p: bool,
    pub set_readonly: bool,
    pub set_react_when_readonly: bool,
    pub archive_room: bool,
    pub unarchive_room: bool,
    pub edit_retention: bool,
    pub edit_privileged: bool,
    pub admin: bool,
    pub add_joined: bool,
    pub add_any_c: bool,
    pub add_any_p: bool,
}

/// One row: shown, and writable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FieldGate {
    pub show: bool,
    pub edit: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditFields {
    pub name: FieldGate,
    pub topic: FieldGate,
    pub announcement: FieldGate,
    pub description: FieldGate,
    pub kind: FieldGate,
    pub read_only: FieldGate,
    pub react: FieldGate,
    pub archived: FieldGate,
    pub system_messages: FieldGate,
    pub encrypted: FieldGate,
    pub broadcast: FieldGate,
    pub join_code: FieldGate,
    pub retention: FieldGate,
    pub retention_override: FieldGate,
}

/// Values the form holds. `retention` is `default`, `enabled`, or `disabled`.
/// `join_code` is `*****` while a code is set and the real value has not been typed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoomDraft {
    pub name: String,
    pub topic: String,
    pub announcement: String,
    pub description: String,
    pub private: bool,
    pub read_only: bool,
    pub react_when_read_only: bool,
    pub archived: bool,
    pub system_messages: bool,
    pub encrypted: bool,
    pub join_code: String,
    pub retention: String,
    pub retention_override: bool,
    pub retention_max_age: String,
    pub retention_exclude_pinned: bool,
    pub retention_files_only: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RoomEditConfirm {
    None,
    Archive,
    Unarchive,
    /// Changing the type of a default room drops the default flag.
    DefaultType,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RoomEditCall {
    pub method: &'static str,
    pub params: Value,
    pub confirm: RoomEditConfirm,
    /// i18n key `channelSettings.js` toasts after this call succeeds.
    pub toast: &'static str,
    /// Draft field this call commits, so the form can drop the dirty mark.
    pub field: &'static str,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RoomEditPlan {
    pub calls: Vec<RoomEditCall>,
    /// The typed name, when `UTF8_Names_Validation` rejects it.
    pub name_error: Option<String>,
    /// Archive or unarchive was asked without that permission.
    pub denied: bool,
}

/// `addUsersToRoom` allows the call.
pub fn can_add_users(kind: &str, in_room: bool, perms: &RoomPerms) -> bool {
    if kind == "d" {
        return false;
    }
    if in_room && perms.add_joined {
        return true;
    }
    if kind == "c" && perms.add_any_c {
        return true;
    }
    if kind == "p" && perms.add_any_p {
        return true;
    }
    false
}

/// Build facts from a `rooms.get` document. `kind` and `fallback_name` fill gaps.
pub fn room_facts(kind: &str, fallback_name: &str, room: &Value) -> RoomFacts {
    let kind = room
        .get("t")
        .and_then(|v| v.as_str())
        .filter(|kind| !kind.is_empty())
        .unwrap_or(kind)
        .to_string();
    let name = text_field(room, "name");
    let name = if name.is_empty() {
        fallback_name.to_string()
    } else {
        name
    };
    let retention = room.get("retention");
    RoomFacts {
        id: text_field(room, "_id"),
        kind,
        name,
        fname: text_field(room, "fname"),
        topic: text_field(room, "topic"),
        announcement: text_field(room, "announcement"),
        description: text_field(room, "description"),
        read_only: flag(room, "ro"),
        react_when_read_only: flag(room, "reactWhenReadOnly"),
        archived: flag(room, "archived"),
        system_messages: room.get("sysMes").and_then(|v| v.as_bool()).unwrap_or(true),
        encrypted: flag(room, "encrypted"),
        broadcast: flag(room, "broadcast"),
        default_room: flag(room, "default"),
        join_code_required: flag(room, "joinCodeRequired"),
        retention_enabled: retention.and_then(|doc| match doc.get("enabled") {
            Some(Value::Bool(value)) => Some(*value),
            _ => None,
        }),
        retention_override: retention
            .and_then(|doc| doc.get("overrideGlobal"))
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
        retention_max_age: retention.and_then(|doc| doc.get("maxAge")).and_then(number),
        retention_exclude_pinned: retention
            .and_then(|doc| doc.get("excludePinned"))
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
        retention_files_only: retention
            .and_then(|doc| doc.get("filesOnly"))
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
    }
}

/// `getValue` for each setting when the edit form opens.
pub fn initial_draft(facts: &RoomFacts, policy: &RoomPolicy) -> RoomDraft {
    let name = if policy.allow_special_chars && !facts.fname.is_empty() {
        facts.fname.clone()
    } else {
        facts.name.clone()
    };
    let age = retention_age_days(facts, policy);
    RoomDraft {
        name,
        topic: facts.topic.clone(),
        announcement: facts.announcement.clone(),
        description: facts.description.clone(),
        private: facts.kind == "p",
        read_only: facts.read_only,
        react_when_read_only: facts.react_when_read_only,
        archived: facts.archived,
        system_messages: facts.system_messages,
        encrypted: facts.encrypted,
        join_code: if facts.join_code_required {
            "*****".into()
        } else {
            String::new()
        },
        retention: match facts.retention_enabled {
            Some(true) => "enabled".into(),
            Some(false) => "disabled".into(),
            None => "default".into(),
        },
        retention_override: facts.retention_override,
        retention_max_age: age.to_string(),
        retention_exclude_pinned: facts.retention_exclude_pinned,
        retention_files_only: facts.retention_files_only,
    }
}

/// Days shown in the max-age field: `Math.min(roomMaxAge, roomMaxAgeDefault)`.
pub fn retention_age_days(facts: &RoomFacts, policy: &RoomPolicy) -> i64 {
    let fallback = policy.max_age(&facts.kind);
    let age = if facts.retention_override {
        facts.retention_max_age.unwrap_or(fallback)
    } else {
        fallback
    };
    age.min(fallback)
}

pub fn edit_fields(facts: &RoomFacts, perms: &RoomPerms, policy: &RoomPolicy) -> EditFields {
    let edit = perms.edit_room;
    EditFields {
        name: gate(allow(facts, "roomName", policy), edit),
        topic: gate(allow(facts, "roomTopic", policy), edit),
        announcement: gate(allow(facts, "roomAnnouncement", policy), edit),
        description: gate(
            facts.kind != "d" && allow(facts, "roomDescription", policy),
            edit,
        ),
        kind: gate(type_visible(facts, perms), type_editable(facts, perms)),
        read_only: gate(
            allow(facts, "readOnly", policy),
            !facts.broadcast && perms.set_readonly,
        ),
        react: gate(
            allow(facts, "reactWhenReadOnly", policy),
            !facts.broadcast && perms.set_react_when_readonly,
        ),
        archived: gate(
            allow(facts, "archiveOrUnarchive", policy),
            perms.archive_room || perms.unarchive_room,
        ),
        system_messages: gate(allow(facts, "systemMessages", policy), edit),
        encrypted: gate(allow(facts, "encrypted", policy), edit),
        broadcast: gate(allow(facts, "broadcast", policy), false),
        join_code: gate(allow(facts, "joinCode", policy) && edit, edit),
        retention: gate(policy.retention_enabled && perms.edit_retention, edit),
        retention_override: gate(
            policy.retention_enabled && perms.edit_retention,
            perms.edit_privileged,
        ),
    }
}

/// Calls for fields whose value moved. `baseline` is the form's last committed draft.
pub fn diff_room_edit(
    facts: &RoomFacts,
    baseline: &RoomDraft,
    current: &RoomDraft,
    perms: &RoomPerms,
    policy: &RoomPolicy,
) -> RoomEditPlan {
    let fields = edit_fields(facts, perms, policy);
    let mut calls = Vec::new();
    let mut name_error = None;
    let mut denied = false;
    let rid = facts.id.as_str();

    if fields.name.edit && current.name != baseline.name {
        match saved_name(&current.name, &baseline.name, policy) {
            NameSave::Same => {}
            NameSave::Invalid(raw) => name_error = Some(raw),
            NameSave::Value(name) => calls.push(setting(
                rid,
                "roomName",
                json!(name),
                "Room_name_changed_successfully",
                "name",
            )),
        }
    }
    if fields.topic.edit && current.topic != baseline.topic {
        calls.push(setting(
            rid,
            "roomTopic",
            json!(current.topic),
            "Room_topic_changed_successfully",
            "topic",
        ));
    }
    if fields.announcement.edit && current.announcement != baseline.announcement {
        calls.push(setting(
            rid,
            "roomAnnouncement",
            json!(current.announcement),
            "Room_announcement_changed_successfully",
            "announcement",
        ));
    }
    if fields.description.edit && current.description != baseline.description {
        calls.push(setting(
            rid,
            "roomDescription",
            json!(current.description),
            "Room_description_changed_successfully",
            "description",
        ));
    }
    if fields.kind.edit && current.private != baseline.private {
        calls.push(RoomEditCall {
            method: "saveRoomSettings",
            params: save_room_settings_params(
                rid,
                "roomType",
                json!(if current.private { "p" } else { "c" }),
            ),
            confirm: if facts.default_room {
                RoomEditConfirm::DefaultType
            } else {
                RoomEditConfirm::None
            },
            toast: "Room_type_changed_successfully",
            field: "kind",
        });
    }
    if fields.read_only.edit && current.read_only != baseline.read_only {
        calls.push(setting(
            rid,
            "readOnly",
            json!(current.read_only),
            "Read_only_changed_successfully",
            "read_only",
        ));
    }
    if fields.react.edit && current.react_when_read_only != baseline.react_when_read_only {
        calls.push(setting(
            rid,
            "reactWhenReadOnly",
            json!(current.react_when_read_only),
            "React_when_read_only_changed_successfully",
            "react",
        ));
    }
    if fields.system_messages.edit && current.system_messages != baseline.system_messages {
        calls.push(setting(
            rid,
            "systemMessages",
            json!(current.system_messages),
            "System_messages_setting_changed_successfully",
            "system",
        ));
    }
    if fields.archived.edit && current.archived != baseline.archived {
        let allowed = if current.archived {
            perms.archive_room
        } else {
            perms.unarchive_room
        };
        if !allowed {
            denied = true;
        } else if current.archived {
            calls.push(RoomEditCall {
                method: "archiveRoom",
                params: room_id_params(rid),
                confirm: RoomEditConfirm::Archive,
                toast: "Room_has_been_archived",
                field: "archived",
            });
        } else {
            calls.push(RoomEditCall {
                method: "unarchiveRoom",
                params: room_id_params(rid),
                confirm: RoomEditConfirm::Unarchive,
                toast: "Room_has_been_unarchived",
                field: "archived",
            });
        }
    }
    if fields.join_code.edit && current.join_code != baseline.join_code {
        calls.push(setting(
            rid,
            "joinCode",
            json!(current.join_code),
            "Room_password_changed_successfully",
            "join",
        ));
    }
    if fields.retention.edit && current.retention != baseline.retention {
        let value = match current.retention.as_str() {
            "enabled" => json!(true),
            "disabled" => json!(false),
            _ => Value::Null,
        };
        calls.push(setting(
            rid,
            "retentionEnabled",
            value,
            "Retention_setting_changed_successfully",
            "retention",
        ));
    }
    if fields.retention_override.edit && current.retention_override != baseline.retention_override {
        calls.push(setting(
            rid,
            "retentionOverrideGlobal",
            json!(current.retention_override),
            "Retention_setting_changed_successfully",
            "override",
        ));
    }
    if fields.retention.edit && current.retention_max_age != baseline.retention_max_age {
        if let Ok(days) = current.retention_max_age.trim().parse::<i64>() {
            calls.push(setting(
                rid,
                "retentionMaxAge",
                json!(days),
                "Retention_setting_changed_successfully",
                "age",
            ));
        }
    }
    if fields.retention.edit
        && current.retention_exclude_pinned != baseline.retention_exclude_pinned
    {
        calls.push(setting(
            rid,
            "retentionExcludePinned",
            json!(current.retention_exclude_pinned),
            "Retention_setting_changed_successfully",
            "exclude",
        ));
    }
    if fields.retention.edit && current.retention_files_only != baseline.retention_files_only {
        calls.push(setting(
            rid,
            "retentionFilesOnly",
            json!(current.retention_files_only),
            "Retention_setting_changed_successfully",
            "files",
        ));
    }
    if fields.encrypted.edit && current.encrypted != baseline.encrypted {
        calls.push(setting(
            rid,
            "encrypted",
            json!(current.encrypted),
            "Encrypted_setting_changed_successfully",
            "encrypted",
        ));
    }

    RoomEditPlan {
        calls,
        name_error,
        denied,
    }
}

enum NameSave {
    Same,
    Invalid(String),
    Value(String),
}

fn saved_name(raw: &str, baseline: &str, policy: &RoomPolicy) -> NameSave {
    if policy.allow_special_chars {
        return if raw == baseline {
            NameSave::Same
        } else {
            NameSave::Value(raw.to_string())
        };
    }
    let parsed = channel_name(raw, false, &policy.name_validation);
    if parsed.value == baseline {
        return NameSave::Same;
    }
    // `channelSettings.js` tests the filtered string against `^UTF8_Names_Validation$`.
    // An empty result fails that test. The create form treats an empty field as
    // "not submittable" without this error; a rename of an existing room does not.
    if parsed.value.is_empty() || !parsed.valid {
        NameSave::Invalid(raw.to_string())
    } else {
        NameSave::Value(parsed.value)
    }
}

fn setting(
    rid: &str,
    key: &'static str,
    value: Value,
    toast: &'static str,
    field: &'static str,
) -> RoomEditCall {
    RoomEditCall {
        method: "saveRoomSettings",
        params: save_room_settings_params(rid, key, value),
        confirm: RoomEditConfirm::None,
        toast,
        field,
    }
}

fn gate(show: bool, edit: bool) -> FieldGate {
    FieldGate {
        show,
        edit: show && edit,
    }
}

/// `RoomType.allowRoomSettingChange`. Setting names are `RoomSettingsEnum`.
fn allow(facts: &RoomFacts, setting: &str, policy: &RoomPolicy) -> bool {
    match facts.kind.as_str() {
        "c" => match setting {
            "broadcast" => facts.broadcast,
            "readOnly" => !facts.broadcast,
            "reactWhenReadOnly" => !facts.broadcast && facts.read_only,
            _ => true,
        },
        "p" => match setting {
            "joinCode" => false,
            "broadcast" => facts.broadcast,
            "readOnly" => !facts.broadcast,
            "reactWhenReadOnly" => !facts.broadcast && facts.read_only,
            // `SYSTEM_MESSAGES` falls through to `E2E` in private.js.
            "systemMessages" | "encrypted" => policy.e2e_enabled,
            _ => true,
        },
        "d" => match setting {
            "roomName" | "systemMessages" | "roomDescription" | "readOnly"
            | "reactWhenReadOnly" | "archiveOrUnarchive" | "joinCode" => false,
            "encrypted" => policy.e2e_enabled,
            _ => true,
        },
        _ => false,
    }
}

fn type_visible(facts: &RoomFacts, perms: &RoomPerms) -> bool {
    match facts.kind.as_str() {
        "p" => perms.create_c,
        "c" => perms.create_p,
        _ => false,
    }
}

fn type_editable(facts: &RoomFacts, perms: &RoomPerms) -> bool {
    if !type_visible(facts, perms) {
        return false;
    }
    (perms.edit_room && !facts.default_room) || perms.admin
}

fn text_field(room: &Value, key: &str) -> String {
    room.get(key)
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string()
}

fn flag(room: &Value, key: &str) -> bool {
    room.get(key).and_then(|v| v.as_bool()).unwrap_or(false)
}

fn number(value: &Value) -> Option<i64> {
    value
        .as_i64()
        .or_else(|| value.as_u64().and_then(|n| i64::try_from(n).ok()))
        .or_else(|| value.as_f64().map(|n| n as i64))
        .or_else(|| value.as_str().and_then(|text| text.parse().ok()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn channel() -> RoomFacts {
        room_facts(
            "c",
            "general",
            &json!({
                "_id": "RID",
                "t": "c",
                "name": "general",
                "topic": "hello",
                "announcement": "",
                "description": "ops",
                "ro": false,
                "sysMes": true
            }),
        )
    }

    fn editor() -> RoomPerms {
        RoomPerms {
            edit_room: true,
            create_c: true,
            create_p: true,
            set_readonly: true,
            set_react_when_readonly: true,
            archive_room: true,
            unarchive_room: true,
            edit_retention: true,
            edit_privileged: true,
            admin: true,
            ..RoomPerms::default()
        }
    }

    fn plan(facts: &RoomFacts, current: RoomDraft) -> RoomEditPlan {
        let policy = RoomPolicy::default();
        let baseline = initial_draft(facts, &policy);
        diff_room_edit(facts, &baseline, &current, &editor(), &policy)
    }

    #[test]
    fn save_room_settings_frame_matches_channel_settings_js() {
        let topic = method_frame(
            "1",
            "saveRoomSettings",
            save_room_settings_params("RID", "roomTopic", json!("stand-up")),
        );
        assert_eq!(
            topic,
            json!({
                "msg": "method",
                "id": "1",
                "method": "saveRoomSettings",
                "params": ["RID", "roomTopic", "stand-up"]
            })
        );
        let read_only = save_room_settings_params("RID", "readOnly", json!(true));
        assert_eq!(read_only, json!(["RID", "readOnly", true]));
        let cleared = save_room_settings_params("RID", "retentionEnabled", Value::Null);
        assert_eq!(cleared, json!(["RID", "retentionEnabled", null]));
        let age = save_room_settings_params("RID", "retentionMaxAge", json!(14));
        assert_eq!(age[2], 14);
        assert!(age[2].is_number());
    }

    #[test]
    fn archive_and_add_users_frames_match_the_0743_calls() {
        let archive = method_frame("7", "archiveRoom", room_id_params("RID"));
        assert_eq!(
            archive,
            json!({"msg":"method","id":"7","method":"archiveRoom","params":["RID"]})
        );
        let unarchive = method_frame("8", "unarchiveRoom", room_id_params("RID"));
        assert_eq!(unarchive["method"], "unarchiveRoom");
        assert_eq!(unarchive["params"], json!(["RID"]));
        let add = method_frame(
            "9",
            "addUsersToRoom",
            add_users_to_room_params("RID", &["sato".into(), "yamada".into()]),
        );
        assert_eq!(
            add,
            json!({
                "msg": "method",
                "id": "9",
                "method": "addUsersToRoom",
                "params": [{ "rid": "RID", "users": ["sato", "yamada"] }]
            })
        );
        let sub = user_autocomplete_sub("ac-1", "sa", &["me".into(), "sato".into()]);
        assert_eq!(
            sub,
            json!({
                "msg": "sub",
                "id": "ac-1",
                "name": "userAutocomplete",
                "params": [{ "term": "sa", "exceptions": ["me", "sato"] }]
            })
        );
    }

    #[test]
    fn changed_fields_save_in_channel_settings_order() {
        let facts = channel();
        let mut current = initial_draft(&facts, &RoomPolicy::default());
        current.topic = "stand-up".into();
        current.read_only = true;
        current.encrypted = true;
        let plan = plan(&facts, current);
        let keys: Vec<&str> = plan
            .calls
            .iter()
            .map(|call| call.params[1].as_str().unwrap_or(""))
            .collect();
        assert_eq!(keys, vec!["roomTopic", "readOnly", "encrypted"]);
        assert!(plan.name_error.is_none());
        assert!(!plan.denied);
        assert_eq!(plan.calls[0].toast, "Room_topic_changed_successfully");
        assert_eq!(plan.calls[0].confirm, RoomEditConfirm::None);
    }

    #[test]
    fn an_unchanged_form_sends_nothing() {
        let facts = channel();
        let current = initial_draft(&facts, &RoomPolicy::default());
        assert!(plan(&facts, current).calls.is_empty());
    }

    #[test]
    fn archive_uses_archive_room_and_asks_first() {
        let facts = channel();
        let mut current = initial_draft(&facts, &RoomPolicy::default());
        current.archived = true;
        let plan = plan(&facts, current);
        assert_eq!(plan.calls.len(), 1);
        assert_eq!(plan.calls[0].method, "archiveRoom");
        assert_eq!(plan.calls[0].params, json!(["RID"]));
        assert_eq!(plan.calls[0].confirm, RoomEditConfirm::Archive);
        assert_ne!(plan.calls[0].method, "saveRoomSettings");
    }

    #[test]
    fn unarchive_without_permission_is_denied() {
        let mut facts = channel();
        facts.archived = true;
        let policy = RoomPolicy::default();
        let baseline = initial_draft(&facts, &policy);
        let mut current = baseline.clone();
        current.archived = false;
        let mut perms = editor();
        perms.unarchive_room = false;
        let plan = diff_room_edit(&facts, &baseline, &current, &perms, &policy);
        assert!(plan.calls.is_empty());
        assert!(plan.denied);
    }

    #[test]
    fn room_name_is_filtered_unless_special_characters_are_allowed() {
        let facts = channel();
        let policy = RoomPolicy::default();
        let baseline = initial_draft(&facts, &policy);
        let mut current = baseline.clone();
        current.name = "Zocket Room".into();
        let plan = diff_room_edit(&facts, &baseline, &current, &editor(), &policy);
        assert_eq!(plan.calls[0].params[2], "zocketroom");
        assert!(plan.name_error.is_none());

        current.name = "お知らせ".into();
        let rejected = diff_room_edit(&facts, &baseline, &current, &editor(), &policy);
        assert!(rejected.calls.is_empty());
        assert_eq!(rejected.name_error.as_deref(), Some("お知らせ"));

        let open = RoomPolicy {
            allow_special_chars: true,
            ..RoomPolicy::default()
        };
        let baseline = initial_draft(&facts, &open);
        current.name = "お知らせ".into();
        let plan = diff_room_edit(&facts, &baseline, &current, &editor(), &open);
        assert_eq!(plan.calls[0].params, json!(["RID", "roomName", "お知らせ"]));
    }

    #[test]
    fn direct_messages_hide_name_type_archive_and_join_code() {
        let facts = room_facts("d", "sato", &json!({"_id": "DM", "t": "d", "topic": "hi"}));
        let fields = edit_fields(&facts, &editor(), &RoomPolicy::default());
        assert!(!fields.name.show);
        assert!(!fields.description.show);
        assert!(!fields.kind.show);
        assert!(!fields.archived.show);
        assert!(!fields.join_code.show);
        assert!(!fields.read_only.show);
        assert!(fields.topic.show);
        assert!(fields.announcement.show);
        let mut current = initial_draft(&facts, &RoomPolicy::default());
        current.name = "renamed".into();
        current.topic = "later".into();
        let plan = plan(&facts, current);
        assert_eq!(plan.calls.len(), 1);
        assert_eq!(plan.calls[0].params[1], "roomTopic");
    }

    #[test]
    fn private_groups_hide_the_join_code_and_gate_encryption() {
        let facts = room_facts(
            "p",
            "ops",
            &json!({"_id": "G", "t": "p", "name": "ops", "joinCodeRequired": true}),
        );
        let off = edit_fields(&facts, &editor(), &RoomPolicy::default());
        assert!(!off.join_code.show);
        assert!(!off.encrypted.show);
        assert!(!off.system_messages.show);
        let policy = RoomPolicy {
            e2e_enabled: true,
            ..RoomPolicy::default()
        };
        let on = edit_fields(&facts, &editor(), &policy);
        assert!(on.encrypted.show && on.encrypted.edit);
        assert!(on.system_messages.show);
    }

    #[test]
    fn broadcast_hides_read_only_and_reacting() {
        let facts = room_facts(
            "c",
            "news",
            &json!({"_id": "B", "t": "c", "name": "news", "broadcast": true, "ro": true}),
        );
        let fields = edit_fields(&facts, &editor(), &RoomPolicy::default());
        assert!(!fields.read_only.show);
        assert!(!fields.react.show);
        assert!(fields.broadcast.show);
        assert!(!fields.broadcast.edit);
    }

    #[test]
    fn react_is_hidden_until_the_room_is_read_only() {
        let facts = channel();
        let fields = edit_fields(&facts, &editor(), &RoomPolicy::default());
        assert!(!fields.react.show);
        let mut read_only = facts.clone();
        read_only.read_only = true;
        let fields = edit_fields(&read_only, &editor(), &RoomPolicy::default());
        assert!(fields.react.show && fields.react.edit);
    }

    #[test]
    fn type_change_needs_the_other_create_permission_and_confirms_a_default() {
        let facts = channel();
        let mut perms = editor();
        perms.create_p = false;
        let hidden = edit_fields(&facts, &perms, &RoomPolicy::default());
        assert!(!hidden.kind.show);

        let mut current = initial_draft(&facts, &RoomPolicy::default());
        current.private = true;
        let plan = plan(&facts, current);
        assert_eq!(plan.calls[0].params, json!(["RID", "roomType", "p"]));
        assert_eq!(plan.calls[0].confirm, RoomEditConfirm::None);

        let mut default_room = facts.clone();
        default_room.default_room = true;
        let mut perms = editor();
        perms.admin = false;
        assert!(
            !edit_fields(&default_room, &perms, &RoomPolicy::default())
                .kind
                .edit
        );
        let perms = editor();
        assert!(
            edit_fields(&default_room, &perms, &RoomPolicy::default())
                .kind
                .edit
        );
        let baseline = initial_draft(&default_room, &RoomPolicy::default());
        let mut current = baseline.clone();
        current.private = true;
        let plan = diff_room_edit(
            &default_room,
            &baseline,
            &current,
            &perms,
            &RoomPolicy::default(),
        );
        assert_eq!(plan.calls[0].confirm, RoomEditConfirm::DefaultType);
    }

    #[test]
    fn read_only_without_set_readonly_is_not_editable() {
        let facts = channel();
        let mut perms = editor();
        perms.set_readonly = false;
        let fields = edit_fields(&facts, &perms, &RoomPolicy::default());
        assert!(fields.read_only.show);
        assert!(!fields.read_only.edit);
        let baseline = initial_draft(&facts, &RoomPolicy::default());
        let mut current = baseline.clone();
        current.read_only = true;
        let plan = diff_room_edit(&facts, &baseline, &current, &perms, &RoomPolicy::default());
        assert!(plan.calls.is_empty());
    }

    #[test]
    fn retention_sends_null_for_default_and_a_number_for_max_age() {
        let mut facts = channel();
        facts.retention_override = true;
        facts.retention_max_age = Some(10);
        let policy = RoomPolicy {
            retention_enabled: true,
            applies_channels: true,
            max_age_channels: 30,
            ..RoomPolicy::default()
        };
        let fields = edit_fields(&facts, &editor(), &policy);
        assert!(fields.retention.show);
        assert_eq!(retention_age_days(&facts, &policy), 10);
        facts.retention_override = false;
        let baseline = initial_draft(&facts, &policy);
        assert_eq!(baseline.retention, "default");
        assert_eq!(baseline.retention_max_age, "30");
        let mut current = baseline.clone();
        current.retention = "enabled".into();
        current.retention_override = true;
        current.retention_max_age = "14".into();
        current.retention_exclude_pinned = true;
        let plan = diff_room_edit(&facts, &baseline, &current, &editor(), &policy);
        let keys: Vec<&str> = plan
            .calls
            .iter()
            .map(|call| call.params[1].as_str().unwrap())
            .collect();
        assert_eq!(
            keys,
            vec![
                "retentionEnabled",
                "retentionOverrideGlobal",
                "retentionMaxAge",
                "retentionExcludePinned"
            ]
        );
        assert_eq!(plan.calls[0].params[2], json!(true));
        assert_eq!(plan.calls[2].params[2], json!(14));

        facts.retention_enabled = Some(true);
        let baseline = initial_draft(&facts, &policy);
        let mut current = baseline.clone();
        current.retention = "default".into();
        let plan = diff_room_edit(&facts, &baseline, &current, &editor(), &policy);
        assert_eq!(plan.calls[0].params[2], Value::Null);

        let mut perms = editor();
        perms.edit_retention = false;
        assert!(!edit_fields(&facts, &perms, &policy).retention.show);
    }

    #[test]
    fn join_code_placeholder_is_not_sent_until_it_changes() {
        let facts = room_facts(
            "c",
            "general",
            &json!({"_id": "RID", "t": "c", "name": "general", "joinCodeRequired": true}),
        );
        let policy = RoomPolicy::default();
        let baseline = initial_draft(&facts, &policy);
        assert_eq!(baseline.join_code, "*****");
        assert!(plan(&facts, baseline.clone()).calls.is_empty());
        let mut current = baseline.clone();
        current.join_code = "secret".into();
        let plan = diff_room_edit(&facts, &baseline, &current, &editor(), &policy);
        assert_eq!(plan.calls[0].params, json!(["RID", "joinCode", "secret"]));
        current.join_code = String::new();
        let plan = diff_room_edit(&facts, &baseline, &current, &editor(), &policy);
        assert_eq!(plan.calls[0].params[2], "");
    }

    #[test]
    fn add_users_follows_the_server_permission_matrix() {
        let joined = RoomPerms {
            add_joined: true,
            ..RoomPerms::default()
        };
        let any_c = RoomPerms {
            add_any_c: true,
            ..RoomPerms::default()
        };
        let any_p = RoomPerms {
            add_any_p: true,
            ..RoomPerms::default()
        };
        assert!(!can_add_users("d", true, &joined));
        assert!(can_add_users("c", true, &joined));
        assert!(can_add_users("p", true, &joined));
        assert!(can_add_users("c", false, &any_c));
        assert!(!can_add_users("p", false, &any_c));
        assert!(can_add_users("p", false, &any_p));
        assert!(!can_add_users("c", true, &RoomPerms::default()));
    }
}
