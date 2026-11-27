//! Administration → Import from Rocket.Chat 0.74.3.
//!
//! The nav item is `adminFlex.html` when `run-import` is granted. The page
//! itself checks the `admin` role (`adminImport.js` `isAdmin`). The five
//! importers are the client `Importers.add` calls, in `.meteor/packages` order.
//! Prepare follows `adminImportPrepare.js` `loadSelection`. History follows
//! `adminImportHistory.js`. Progress follows `adminImportProgress.js`.

use serde_json::{json, Value};

use crate::admin_pages::js_parse_int;

/// One importer registered on the 0.74.3 client.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Importer {
    pub key: &'static str,
    pub name: &'static str,
    pub mime: &'static str,
    /// `(i18n key, href)` from the `ImporterInfo` warnings array.
    pub warnings: &'static [(&'static str, &'static str)],
}

const CSV_WARN: &[(&str, &str)] = &[(
    "Importer_CSV_Information",
    "https://rocket.chat/docs/administrator-guides/import/csv/",
)];
const HIPCHAT_ENT_WARN: &[(&str, &str)] = &[(
    "Importer_HipChatEnterprise_Information",
    "https://rocket.chat/docs/administrator-guides/import/hipchat/enterprise/",
)];
const SLACK_USERS_WARN: &[(&str, &str)] = &[(
    "Importer_Slack_Users_CSV_Information",
    "https://rocket.chat/docs/administrator-guides/import/slack/users",
)];

const IMPORTERS: &[Importer] = &[
    Importer {
        key: "csv",
        name: "CSV",
        mime: "application/zip",
        warnings: CSV_WARN,
    },
    Importer {
        key: "hipchat",
        name: "HipChat (zip)",
        mime: "application/zip",
        warnings: &[],
    },
    Importer {
        key: "hipchatenterprise",
        name: "HipChat (tar.gz)",
        mime: "application/gzip",
        warnings: HIPCHAT_ENT_WARN,
    },
    Importer {
        key: "slack",
        name: "Slack",
        mime: "application/zip",
        warnings: &[],
    },
    Importer {
        key: "slack-users",
        name: "Slack_Users",
        mime: "text/csv",
        warnings: SLACK_USERS_WARN,
    },
];

pub fn importers() -> &'static [Importer] {
    IMPORTERS
}

pub fn importer(key: &str) -> Option<&'static Importer> {
    let key = key.to_ascii_lowercase();
    IMPORTERS.iter().find(|item| item.key == key)
}

/// Where `loadSelection` sends a `getImportProgress` result.
/// `None` and JSON null are "no instance" (`progress === undefined`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrepareRoute {
    Setup,
    File,
    Selection,
    Progress,
    Restart,
    Invalid,
}

pub fn prepare_route(progress: Option<&Value>) -> PrepareRoute {
    let Some(progress) = progress.filter(|value| !value.is_null()) else {
        return PrepareRoute::Setup;
    };
    let Some(step) = progress.get("step").and_then(|value| value.as_str()) else {
        return PrepareRoute::Invalid;
    };
    match step {
        "importer_importing_started"
        | "importer_importing_users"
        | "importer_importing_channels"
        | "importer_importing_messages"
        | "importer_finishing" => PrepareRoute::Progress,
        "importer_user_selection" => PrepareRoute::Selection,
        "importer_new" => PrepareRoute::File,
        _ => PrepareRoute::Restart,
    }
}

/// What the progress page does with `getImportProgress`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProgressRoute {
    /// Unknown importer key: back to the list.
    List,
    /// No progress object: warning, then the prepare page.
    Missing,
    /// `importer_done`: success toast, then the list.
    Done,
    /// `importer_import_failed`: error toast, then prepare.
    Failed,
    /// Stay and listen to `stream-importers` `progress`.
    Stay,
}

pub fn progress_route(known: bool, progress: Option<&Value>) -> ProgressRoute {
    if !known {
        return ProgressRoute::List;
    }
    let Some(progress) = progress.filter(|value| !value.is_null()) else {
        return ProgressRoute::Missing;
    };
    match progress.get("step").and_then(|value| value.as_str()) {
        Some("importer_done") => ProgressRoute::Done,
        Some("importer_import_failed") => ProgressRoute::Failed,
        Some(_) => ProgressRoute::Stay,
        None => ProgressRoute::Missing,
    }
}

/// `t(step[0].toUpperCase() + step.slice(1))` on the progress page.
pub fn progress_label_key(step: &str) -> String {
    let mut chars = step.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

/// `statusMessage` in `adminImportHistory.js`. An unknown status is the raw key.
pub fn history_status_key(status: &str) -> &'static str {
    match status {
        "" | "importer_new" => "Not_started",
        "importer_uploading" => "Uploading_file",
        "downloading_file_url" => "Downloading_file_from_external_URL",
        "download_complete" => {
            "Successfully_downloaded_file_from_external_URL_should_start_preparing_soon"
        }
        "importer_preparing_started" => "Preparing_data_for_import_process",
        "importer_preparing_users" => "Preparing_list_of_users",
        "importer_preparing_channels" => "Preparing_list_of_channels",
        "importer_preparing_messages" => "Preparing_list_of_messages",
        "importer_user_selection" => "Selecting_users",
        "importer_importing_started" => "Started",
        "importer_importing_users" => "Importing_users",
        "importer_importing_channels" => "Importing_channels",
        "importer_importing_messages" => "Importing_messages",
        "importer_finishing" => "Almost_done",
        "importer_done" => "Completed",
        "importer_import_failed" => "Error",
        "importer_import_cancelled" => "Canceled",
        _ => "",
    }
}

/// File-size sentence under the prepare form.
/// Any positive `FileUpload_MaxFileSize` is megabytes (`sizeInMb > 0` is true
/// for every positive byte count). `0` and a missing setting are unlimited.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileSizeNote {
    pub unlimited: bool,
    /// `toFixed(2)` megabytes. Empty when unlimited.
    pub megabytes: String,
}

pub fn file_size_note(max_bytes: i64) -> FileSizeNote {
    if max_bytes > 0 {
        let megabytes = (max_bytes as f64) / 1024.0 / 1024.0;
        FileSizeNote {
            unlimited: false,
            megabytes: format!("{megabytes:.2}"),
        }
    } else {
        FileSizeNote {
            unlimited: true,
            megabytes: String::new(),
        }
    }
}

/// `FileReader.readAsBinaryString`: each byte is one Latin-1 character.
/// `new Buffer(binaryContent, 'binary')` reads it back on the server.
pub fn binary_string(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| char::from(*byte)).collect()
}

pub fn upload_import_body(bytes: &[u8], content_type: &str, file_name: &str, key: &str) -> Value {
    json!({
        "binaryContent": binary_string(bytes),
        "contentType": content_type,
        "fileName": file_name,
        "importerKey": key,
    })
}

pub fn download_import_body(file_url: &str, key: &str) -> Value {
    json!({
        "fileUrl": file_url,
        "importerKey": key,
    })
}

#[derive(Debug, Clone, PartialEq)]
pub enum FileData {
    Waiting,
    /// The payload has `step`. The toast is `Invalid_Export_File`.
    Invalid,
    Ready {
        users: Vec<Value>,
        channels: Vec<Value>,
        message_count: i64,
    },
}

pub fn read_file_data(value: &Value) -> FileData {
    if value.get("waiting").and_then(|item| item.as_bool()) == Some(true) {
        return FileData::Waiting;
    }
    if value.get("step").is_some() {
        return FileData::Invalid;
    }
    let users = value
        .get("users")
        .and_then(|item| item.as_array())
        .cloned()
        .unwrap_or_default();
    let channels = value
        .get("channels")
        .and_then(|item| item.as_array())
        .cloned()
        .unwrap_or_default();
    let message_count = value
        .get("message_count")
        .and_then(|item| item.as_i64())
        .or_else(|| {
            value
                .get("message_count")
                .and_then(|item| item.as_f64())
                .map(|n| n as i64)
        })
        .unwrap_or(0);
    FileData::Ready {
        users,
        channels,
        message_count,
    }
}

/// Bots are not drawn. Every drawn checkbox starts checked, including deleted
/// users and archived channels (`checked="checked"`).
pub fn shown_user(user: &Value) -> bool {
    user.get("is_bot").and_then(|value| value.as_bool()) != Some(true)
}

pub fn user_label(user: &Value) -> String {
    format!("{} - {}", text(user, "username"), text(user, "email"))
}

/// `startImport` reads every checkbox, including bots that were not drawn.
/// A missing box is unchecked, so a bot's `do_import` is false.
pub fn selection_input(
    users: &[Value],
    channels: &[Value],
    checked: &std::collections::HashSet<String>,
) -> Value {
    let users: Vec<Value> = users
        .iter()
        .map(|user| {
            let mut copy = user.clone();
            let id = text(user, "user_id");
            if let Some(obj) = copy.as_object_mut() {
                obj.insert("do_import".into(), json!(checked.contains(&id)));
            }
            copy
        })
        .collect();
    let channels: Vec<Value> = channels
        .iter()
        .map(|channel| {
            let mut copy = channel.clone();
            let id = text(channel, "channel_id");
            if let Some(obj) = copy.as_object_mut() {
                obj.insert("do_import".into(), json!(checked.contains(&id)));
            }
            copy
        })
        .collect();
    json!({ "users": users, "channels": channels })
}

pub fn start_import_params(key: &str, input: &Value) -> Value {
    json!([key, input])
}

pub fn setup_importer_params(key: &str) -> Value {
    json!([key])
}

pub fn import_progress_params(key: &str) -> Value {
    json!([key])
}

pub fn selection_data_params(key: &str) -> Value {
    json!([key])
}

pub fn restart_import_params(key: &str) -> Value {
    json!([key])
}

/// Ids whose checkbox the "uncheck deleted" or "uncheck archived" button clears.
pub fn uncheck_ids(rows: &[Value], id_field: &str, flag: &str) -> Vec<String> {
    rows.iter()
        .filter(|row| row.get(flag).and_then(|value| value.as_bool()) == Some(true))
        .map(|row| text(row, id_field))
        .filter(|id| !id.is_empty())
        .collect()
}

/// `hasErrors` on a history record.
pub fn history_has_errors(record: &Value) -> bool {
    if record
        .pointer("/fileData/users")
        .and_then(|value| value.as_array())
        .is_some_and(|users| {
            users.iter().any(|user| {
                user.get("is_email_taken").and_then(|value| value.as_bool()) == Some(true)
                    || user.get("error").is_some()
            })
        })
    {
        return true;
    }
    record
        .get("errors")
        .and_then(|value| value.as_array())
        .is_some_and(|errors| !errors.is_empty())
}

/// `formatedError`: a string, `error.message`, `error.error`, else JSON.
pub fn format_error(error: &Value) -> String {
    match error {
        Value::String(text) => text.clone(),
        Value::Object(obj) => {
            if let Some(message) = obj.get("message").and_then(|value| value.as_str()) {
                return message.to_string();
            }
            if let Some(code) = obj.get("error").and_then(|value| value.as_str()) {
                return code.to_string();
            }
            serde_json::to_string(error).unwrap_or_else(|_| "Error".into())
        }
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

pub fn history_count(record: &Value, field: &str) -> i64 {
    record
        .pointer(&format!("/count/{field}"))
        .and_then(number)
        .unwrap_or(0)
}

pub fn history_has_counters(record: &Value) -> bool {
    record.get("count").is_some()
}

/// Toast key. When `t(code)` is the code itself, the fallback key is used.
pub fn import_toast_key(code: &str, translated: &str, fallback: &str) -> String {
    if !code.is_empty() && translated != code {
        code.to_string()
    } else {
        fallback.to_string()
    }
}

/// REST `errorType`, then `error` (string or `{error}`), else the HTTP status.
pub fn rest_error_code(body: &Value, status: u16) -> String {
    if let Some(kind) = body.get("errorType").and_then(|value| value.as_str()) {
        if !kind.is_empty() {
            return kind.to_string();
        }
    }
    match body.get("error") {
        Some(Value::String(text)) if !text.is_empty() => text.clone(),
        Some(Value::Object(obj)) => obj
            .get("error")
            .and_then(|value| value.as_str())
            .filter(|text| !text.is_empty())
            .unwrap_or(&format!("HTTP {status}"))
            .to_string(),
        _ => body
            .get("message")
            .and_then(|value| value.as_str())
            .filter(|text| !text.is_empty())
            .unwrap_or(&format!("HTTP {status}"))
            .to_string(),
    }
}

fn text(doc: &Value, key: &str) -> String {
    doc.get(key)
        .and_then(|value| value.as_str())
        .unwrap_or("")
        .to_string()
}

fn number(value: &Value) -> Option<i64> {
    value
        .as_i64()
        .or_else(|| value.as_u64().and_then(|n| i64::try_from(n).ok()))
        .or_else(|| value.as_f64().map(|n| n as i64))
        .or_else(|| value.as_str().and_then(js_parse_int))
}

/// Keeps the object key order of a history `errors` entry's message fields.
pub fn message_error_bits(error: &Value) -> Vec<(&'static str, String)> {
    let mut out = Vec::new();
    if let Some(id) = error.pointer("/msg/id").and_then(|value| value.as_str()) {
        out.push(("Message_Id", id.to_string()));
    }
    if let Some(user) = error
        .pointer("/msg/userId")
        .and_then(|value| value.as_str())
    {
        out.push(("Message_UserId", user.to_string()));
    }
    if error.pointer("/msg/ts").is_some() {
        out.push((
            "Message_Time",
            crate::ddp::ts_string(error.pointer("/msg/ts")),
        ));
    }
    if let Some(code) = error
        .pointer("/error/error")
        .and_then(|value| value.as_str())
    {
        out.push(("Error", code.to_string()));
    }
    if let Some(message) = error
        .pointer("/error/message")
        .and_then(|value| value.as_str())
    {
        out.push(("Message", message.to_string()));
    }
    if let Some(method) = error
        .pointer("/error/details/method")
        .and_then(|value| value.as_str())
    {
        out.push(("Method", method.to_string()));
    }
    out
}

/// Progress counts. Missing `count` is 0, which is what the template draws
/// after a throw would have left the previous value; a fresh page starts at 0.
pub fn progress_counts(progress: &Value) -> (i64, i64) {
    (
        progress
            .pointer("/count/completed")
            .and_then(number)
            .unwrap_or(0),
        progress
            .pointer("/count/total")
            .and_then(number)
            .unwrap_or(0),
    )
}

/// The streamer event is ignored when `progress.key` is a different importer.
pub fn progress_for_key(progress: &Value, key: &str) -> bool {
    progress
        .get("key")
        .and_then(|value| value.as_str())
        .is_some_and(|found| found.eq_ignore_ascii_case(key))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn importers_follow_package_order_and_warnings() {
        let keys: Vec<_> = importers().iter().map(|item| item.key).collect();
        assert_eq!(
            keys,
            [
                "csv",
                "hipchat",
                "hipchatenterprise",
                "slack",
                "slack-users"
            ]
        );
        assert_eq!(importer("CSV").unwrap().name, "CSV");
        assert_eq!(importer("slack-users").unwrap().warnings.len(), 1);
        assert!(importer("hipchat").unwrap().warnings.is_empty());
        assert!(importer("nope").is_none());
    }

    #[test]
    fn prepare_routes_match_load_selection() {
        assert_eq!(prepare_route(None), PrepareRoute::Setup);
        assert_eq!(prepare_route(Some(&Value::Null)), PrepareRoute::Setup);
        assert_eq!(
            prepare_route(Some(&json!({"step": "importer_new"}))),
            PrepareRoute::File
        );
        assert_eq!(
            prepare_route(Some(&json!({"step": "importer_user_selection"}))),
            PrepareRoute::Selection
        );
        assert_eq!(
            prepare_route(Some(&json!({"step": "importer_importing_messages"}))),
            PrepareRoute::Progress
        );
        assert_eq!(
            prepare_route(Some(&json!({"step": "importer_finishing"}))),
            PrepareRoute::Progress
        );
        assert_eq!(
            prepare_route(Some(&json!({"step": "importer_uploading"}))),
            PrepareRoute::Restart
        );
        assert_eq!(
            prepare_route(Some(&json!({"count": 1}))),
            PrepareRoute::Invalid
        );
    }

    #[test]
    fn progress_page_routes_done_and_error() {
        assert_eq!(progress_route(false, None), ProgressRoute::List);
        assert_eq!(progress_route(true, None), ProgressRoute::Missing);
        assert_eq!(
            progress_route(true, Some(&json!({"step": "importer_done"}))),
            ProgressRoute::Done
        );
        assert_eq!(
            progress_route(true, Some(&json!({"step": "importer_import_failed"}))),
            ProgressRoute::Failed
        );
        assert_eq!(
            progress_route(true, Some(&json!({"step": "importer_importing_users"}))),
            ProgressRoute::Stay
        );
        assert_eq!(progress_label_key("importer_done"), "Importer_done");
        assert_eq!(
            progress_label_key("importer_import_failed"),
            "Importer_import_failed"
        );
    }

    #[test]
    fn history_status_uses_the_switch() {
        assert_eq!(history_status_key(""), "Not_started");
        assert_eq!(history_status_key("importer_new"), "Not_started");
        assert_eq!(history_status_key("importer_uploading"), "Uploading_file");
        assert_eq!(history_status_key("importer_done"), "Completed");
        assert_eq!(history_status_key("importer_import_cancelled"), "Canceled");
        assert_eq!(history_status_key("custom_step"), "");
    }

    #[test]
    fn file_size_is_megabytes_for_any_positive_limit() {
        assert!(file_size_note(0).unlimited);
        assert!(file_size_note(-1).unlimited);
        let note = file_size_note(1);
        assert!(!note.unlimited);
        assert_eq!(note.megabytes, "0.00");
        assert_eq!(file_size_note(1024 * 1024).megabytes, "1.00");
        assert_eq!(file_size_note(5 * 1024 * 1024).megabytes, "5.00");
    }

    #[test]
    fn upload_body_is_a_latin1_string() {
        let body = upload_import_body(&[0x41, 0xff, 0x0a], "application/zip", "a.zip", "slack");
        assert_eq!(body["binaryContent"], "Aÿ\n");
        assert_eq!(body["contentType"], "application/zip");
        assert_eq!(body["fileName"], "a.zip");
        assert_eq!(body["importerKey"], "slack");
        assert_eq!(
            download_import_body("https://files.example/a.zip", "csv")["fileUrl"],
            "https://files.example/a.zip"
        );
    }

    #[test]
    fn file_data_waits_or_rejects_a_step() {
        assert_eq!(read_file_data(&json!({"waiting": true})), FileData::Waiting);
        assert_eq!(
            read_file_data(&json!({"step": "importer_uploading"})),
            FileData::Invalid
        );
        match read_file_data(
            &json!({"users": [{"user_id": "u"}], "channels": [], "message_count": 3}),
        ) {
            FileData::Ready {
                users,
                message_count,
                ..
            } => {
                assert_eq!(users.len(), 1);
                assert_eq!(message_count, 3);
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn selection_checks_drawn_rows_and_leaves_bots_off() {
        let users = vec![
            json!({"user_id": "u1", "username": "ada", "email": "a@b.c", "is_deleted": true}),
            json!({"user_id": "bot", "username": "hubot", "is_bot": true}),
        ];
        let channels = vec![json!({"channel_id": "c1", "name": "general", "is_archived": true})];
        assert!(shown_user(&users[0]));
        assert!(!shown_user(&users[1]));
        assert_eq!(user_label(&users[0]), "ada - a@b.c");
        let mut checked = std::collections::HashSet::new();
        checked.insert("u1".into());
        checked.insert("c1".into());
        let input = selection_input(&users, &channels, &checked);
        assert_eq!(input["users"][0]["do_import"], true);
        assert_eq!(input["users"][1]["do_import"], false);
        assert_eq!(input["channels"][0]["do_import"], true);
        assert_eq!(
            uncheck_ids(&users, "user_id", "is_deleted"),
            vec!["u1".to_string()]
        );
        assert_eq!(
            uncheck_ids(&channels, "channel_id", "is_archived"),
            vec!["c1".to_string()]
        );
        assert_eq!(start_import_params("slack", &input)[0], "slack");
    }

    #[test]
    fn history_errors_and_counters() {
        let record = json!({
            "count": {"users": 2, "channels": 1, "messages": 9, "total": 12},
            "fileData": {"users": [{"email": "a@b.c", "is_email_taken": true, "error": {"message": "nope"}}]},
            "errors": [{"msg": {"id": "m1", "userId": "u", "ts": "2020-01-02T03:04:05.000Z"}, "error": {"error": "x", "message": "bad", "details": {"method": "send"}}}]
        });
        assert!(history_has_errors(&record));
        assert!(history_has_counters(&record));
        assert_eq!(history_count(&record, "messages"), 9);
        assert_eq!(format_error(&json!("plain")), "plain");
        assert_eq!(format_error(&json!({"message": "nope"})), "nope");
        assert_eq!(format_error(&json!({"error": "code"})), "code");
        let bits = message_error_bits(&record["errors"][0]);
        assert_eq!(bits[0], ("Message_Id", "m1".into()));
        assert!(bits.iter().any(|(key, _)| *key == "Method"));
        assert!(!history_has_errors(&json!({})));
    }

    #[test]
    fn toast_and_rest_error_prefer_a_translated_code() {
        assert_eq!(
            import_toast_key(
                "error-import-file-missing",
                "Missing file",
                "Failed_To_upload_Import_File"
            ),
            "error-import-file-missing"
        );
        assert_eq!(
            import_toast_key("not a key", "not a key", "Failed_To_Load_Import_Data"),
            "Failed_To_Load_Import_Data"
        );
        assert_eq!(
            rest_error_code(
                &json!({"errorType": "error-import-file-missing", "error": "nope"}),
                400
            ),
            "error-import-file-missing"
        );
        assert_eq!(rest_error_code(&json!({"error": "boom"}), 400), "boom");
    }

    #[test]
    fn progress_events_are_filtered_by_importer_key() {
        let progress = json!({"key": "Slack", "step": "importer_importing_users", "count": {"completed": 2, "total": 5}});
        assert!(progress_for_key(&progress, "slack"));
        assert!(!progress_for_key(&progress, "csv"));
        assert_eq!(progress_counts(&progress), (2, 5));
        assert_eq!(progress_counts(&json!({"step": "importer_new"})), (0, 0));
    }
}
