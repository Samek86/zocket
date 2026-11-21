//! Administration data for the 0.74.3 screens in `packages/rocketchat-ui-admin`.
//!
//! The web client reads Info from `getStatistics`, `instances/get` and the
//! bundled `RocketChat.Info` (`getServerInfo` returns that object). Users come
//! from the `fullUserData` publication. Rooms come from `adminRooms`. The
//! settings group list is the `type: "group"` documents returned by
//! `private-settings/get` (the `private-settings` cached collection).

use serde_json::Value;

/// One row of the Info page, in the order `adminInfo.html` prints them.
#[derive(Debug, Clone, PartialEq)]
pub struct InfoLine {
    /// Section heading key (`Rocket.Chat`, `Commit`, `Runtime_Environment`, …).
    pub section: &'static str,
    /// Label keys joined with ` > ` after translation (`Current_Status`, `Connected`).
    pub label: Vec<&'static str>,
    pub value: String,
    /// `value` is an i18n key (`Enabled`, `Disabled`).
    pub value_key: bool,
    /// `value` is a number of seconds (`Uptime`, `OS_Uptime`). The UI translates the units.
    pub duration: bool,
    /// `value` is an ISO-8601 timestamp the UI prints as moment `LLL`.
    pub date: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct InfoModel {
    pub lines: Vec<InfoLine>,
    /// `instanceCount > 1` and oplog is off. The warning in `adminInfo.html`.
    pub oplog_warning: bool,
}

/// A user row after the client filter in `adminUsers.js`.
#[derive(Debug, Clone, PartialEq)]
pub struct AdminUser {
    pub id: String,
    pub name: String,
    pub username: String,
    pub email: String,
    pub roles: String,
    pub status: String,
    pub active: bool,
}

/// A room row after the client filter in `adminRooms.js`.
#[derive(Debug, Clone, PartialEq)]
pub struct AdminRoom {
    pub id: String,
    pub name: String,
    /// i18n key from the room type (`Channels`, `Private_Groups`, `Direct_Messages`).
    pub type_key: String,
    pub users: i64,
    pub messages: i64,
    pub default: bool,
}

/// One settings group in the admin flex list.
#[derive(Debug, Clone, PartialEq)]
pub struct SettingGroup {
    pub id: String,
    pub label_key: String,
}

/// Group ids registered with `settings.addGroup` in 0.74.3. The id is the
/// i18n label unless that call passes another one. Naming them here keeps the
/// translations in the UI catalog.
pub const GROUP_LABELS: &[&str] = &[
    "Accounts",
    "Analytics",
    "AtlassianCrowd",
    "Blockstack",
    "Bots",
    "CustomSoundsFilesystem",
    "EmojiCustomFilesystem",
    "FileUpload",
    "General",
    "InternalHubot",
    "Layout",
    "LDAP",
    "Livechat",
    "Logs",
    "Message",
    "Meta",
    "OAuth",
    "OTR",
    "Push",
    "RetentionPolicy",
    "Smarsh",
    "Setup_Wizard",
    "SlackBridge",
    "SMS",
    "UserDataDownload",
    "WebRTC",
];

/// One setting inside a group, read the way `admin.html` orders them.
#[derive(Debug, Clone, PartialEq)]
pub struct SettingLine {
    /// Empty for the untitled first section.
    pub section: String,
    /// Sections containing `:` are custom OAuth titles and stay untranslated.
    pub section_literal: bool,
    pub label_key: String,
    pub value: String,
    pub value_key: bool,
    /// Password settings are masked. `value` is empty so the secret is not copied out.
    pub secret: bool,
    /// `#rrggbb` when the setting is a color, otherwise empty.
    pub swatch: String,
}

/// `underscore.string` `numberFormat(number, decimals)`: fixed decimals and
/// comma thousands separators.
pub fn number_format(number: f64, decimals: u32) -> String {
    if !number.is_finite() {
        return String::new();
    }
    let text = format!("{:.*}", decimals as usize, number);
    let (sign, rest) = match text.strip_prefix('-') {
        Some(rest) => ("-", rest),
        None => ("", text.as_str()),
    };
    let (int, frac) = rest.split_once('.').unwrap_or((rest, ""));
    let mut grouped = String::new();
    for (index, ch) in int.chars().rev().enumerate() {
        if index > 0 && index % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(ch);
    }
    let int: String = grouped.chars().rev().collect();
    if frac.is_empty() {
        format!("{sign}{int}")
    } else {
        format!("{sign}{int}.{frac}")
    }
}

/// `adminInfo` `inGB`: gibibytes past 1 GiB, otherwise mebibytes, both to 2 decimals.
pub fn format_bytes(size: f64) -> String {
    if !size.is_finite() {
        return String::new();
    }
    if size > 1_073_741_824.0 {
        format!("{} GB", number_format(size / 1024.0 / 1024.0 / 1024.0, 2))
    } else {
        format!("{} MB", number_format(size / 1024.0 / 1024.0, 2))
    }
}

/// `humanReadableTime` pieces. A trailing comma from the original template is
/// left off. Zero or a missing uptime yields no pieces.
pub fn duration_parts(seconds: f64) -> Vec<(u64, &'static str)> {
    if !seconds.is_finite() || seconds <= 0.0 {
        return Vec::new();
    }
    let time = seconds.floor() as u64;
    let mut parts = Vec::new();
    let days = time / 86_400;
    let hours = (time % 86_400) / 3_600;
    let minutes = (time % 3_600) / 60;
    let secs = time % 60;
    if days > 0 {
        parts.push((days, "days"));
    }
    if hours > 0 {
        parts.push((hours, "hours"));
    }
    if minutes > 0 {
        parts.push((minutes, "minutes"));
    }
    if secs > 0 {
        parts.push((secs, "seconds"));
    }
    parts
}

/// Info rows. Statistics sections are omitted when `can_statistics` is false,
/// matching the `view-statistics` checks in `adminInfo.html`. Pass `Null` for
/// statistics that have not arrived yet.
pub fn info_model(
    stats: &Value,
    info: &Value,
    instances: &[Value],
    can_statistics: bool,
) -> InfoModel {
    let mut lines = Vec::new();
    let ready = can_statistics && !stats.is_null();
    if ready {
        push_statistics(&mut lines, stats, info);
    }
    push_commit(&mut lines, info);
    if ready {
        push_runtime(&mut lines, stats);
        push_build(&mut lines, info);
        push_usage(&mut lines, stats);
        push_instances(&mut lines, instances);
    }
    let count = pointer_f64(stats, "/instanceCount").unwrap_or(0.0);
    let oplog = pointer_bool(stats, "/oplogEnabled");
    InfoModel {
        lines,
        oplog_warning: ready && count > 1.0 && !oplog,
    }
}

fn push_statistics(lines: &mut Vec<InfoLine>, stats: &Value, info: &Value) {
    let section = "Rocket.Chat";
    row(
        lines,
        section,
        &["Version"],
        text_at(stats, "/version"),
        false,
        false,
    );
    if let Some(version) = info.get("marketplaceApiVersion").and_then(json_text) {
        if !version.is_empty() {
            row(
                lines,
                section,
                &["Apps_Engine_Version"],
                version,
                false,
                false,
            );
        }
    }
    row(
        lines,
        section,
        &["DB_Migration"],
        text_at(stats, "/migration/version"),
        false,
        false,
    );
    let (locked, locked_date) = stamp(stats.pointer("/migration/lockedAt"));
    row(
        lines,
        section,
        &["DB_Migration_Date"],
        locked,
        false,
        locked_date,
    );
    let (installed, installed_date) = stamp(stats.pointer("/installedAt"));
    row(
        lines,
        section,
        &["Installed_at"],
        installed,
        false,
        installed_date,
    );
    lines.push(duration_row(
        section,
        "Uptime",
        pointer_f64(stats, "/process/uptime"),
    ));
    row(
        lines,
        section,
        &["Deployment_ID"],
        text_at(stats, "/uniqueId"),
        false,
        false,
    );
    row(
        lines,
        section,
        &["PID"],
        text_at(stats, "/process/pid"),
        false,
        false,
    );
    row(
        lines,
        section,
        &["Running_Instances"],
        text_at(stats, "/instanceCount"),
        false,
        false,
    );
    let enabled = pointer_bool(stats, "/oplogEnabled");
    row(
        lines,
        section,
        &["OpLog"],
        if enabled { "Enabled" } else { "Disabled" }.into(),
        true,
        false,
    );
}

fn push_commit(lines: &mut Vec<InfoLine>, info: &Value) {
    let section = "Commit";
    let commit = info.get("commit").unwrap_or(&Value::Null);
    row(
        lines,
        section,
        &["Hash"],
        text_at(commit, "/hash"),
        false,
        false,
    );
    let (date, is_date) = stamp(commit.get("date"));
    row(lines, section, &["Date"], date, false, is_date);
    row(
        lines,
        section,
        &["Branch"],
        text_at(commit, "/branch"),
        false,
        false,
    );
    row(
        lines,
        section,
        &["Tag"],
        text_at(commit, "/tag"),
        false,
        false,
    );
    row(
        lines,
        section,
        &["Author"],
        text_at(commit, "/author"),
        false,
        false,
    );
    row(
        lines,
        section,
        &["Subject"],
        text_at(commit, "/subject"),
        false,
        false,
    );
}

fn push_runtime(lines: &mut Vec<InfoLine>, stats: &Value) {
    let section = "Runtime_Environment";
    let os = stats.get("os").unwrap_or(&Value::Null);
    row(
        lines,
        section,
        &["OS_Type"],
        text_at(os, "/type"),
        false,
        false,
    );
    row(
        lines,
        section,
        &["OS_Platform"],
        text_at(os, "/platform"),
        false,
        false,
    );
    row(
        lines,
        section,
        &["OS_Arch"],
        text_at(os, "/arch"),
        false,
        false,
    );
    row(
        lines,
        section,
        &["OS_Release"],
        text_at(os, "/release"),
        false,
        false,
    );
    row(
        lines,
        section,
        &["Node_version"],
        text_at(stats, "/process/nodeVersion"),
        false,
        false,
    );
    lines.push(duration_row(
        section,
        "OS_Uptime",
        pointer_f64(os, "/uptime"),
    ));
    let load = os.get("loadavg").and_then(|v| v.as_array());
    let load_text = match load {
        Some(values) if values.len() >= 3 => format!(
            "{}, {}, {}",
            number_format(as_f64(&values[0]).unwrap_or(0.0), 2),
            number_format(as_f64(&values[1]).unwrap_or(0.0), 2),
            number_format(as_f64(&values[2]).unwrap_or(0.0), 2)
        ),
        _ => String::new(),
    };
    row(lines, section, &["OS_Loadavg"], load_text, false, false);
    row(
        lines,
        section,
        &["OS_Totalmem"],
        pointer_f64(os, "/totalmem")
            .map(format_bytes)
            .unwrap_or_default(),
        false,
        false,
    );
    row(
        lines,
        section,
        &["OS_Freemem"],
        pointer_f64(os, "/freemem")
            .map(format_bytes)
            .unwrap_or_default(),
        false,
        false,
    );
    let cpus = os
        .get("cpus")
        .and_then(|v| v.as_array())
        .map(|list| list.len().to_string())
        .unwrap_or_default();
    row(lines, section, &["OS_Cpus"], cpus, false, false);
}

fn push_build(lines: &mut Vec<InfoLine>, info: &Value) {
    let section = "Build_Environment";
    let build = info
        .get("compile")
        .filter(|value| !value.is_null())
        .or_else(|| info.get("build"))
        .unwrap_or(&Value::Null);
    row(
        lines,
        section,
        &["OS_Platform"],
        text_at(build, "/platform"),
        false,
        false,
    );
    row(
        lines,
        section,
        &["OS_Arch"],
        text_at(build, "/arch"),
        false,
        false,
    );
    row(
        lines,
        section,
        &["OS_Release"],
        text_at(build, "/osRelease"),
        false,
        false,
    );
    row(
        lines,
        section,
        &["Node_version"],
        text_at(build, "/nodeVersion"),
        false,
        false,
    );
    let (date, is_date) = stamp(build.get("date"));
    row(lines, section, &["Date"], date, false, is_date);
}

fn push_usage(lines: &mut Vec<InfoLine>, stats: &Value) {
    let section = "Usage";
    let count = |path| text_at(stats, path);
    row(
        lines,
        section,
        &["Stats_Total_Users"],
        count("/totalUsers"),
        false,
        false,
    );
    row(
        lines,
        section,
        &["Stats_Active_Users"],
        count("/activeUsers"),
        false,
        false,
    );
    row(
        lines,
        section,
        &["Stats_Non_Active_Users"],
        count("/nonActiveUsers"),
        false,
        false,
    );
    row(
        lines,
        section,
        &["Stats_Online_Users"],
        count("/onlineUsers"),
        false,
        false,
    );
    row(
        lines,
        section,
        &["Stats_Away_Users"],
        count("/awayUsers"),
        false,
        false,
    );
    row(
        lines,
        section,
        &["Stats_Offline_Users"],
        count("/offlineUsers"),
        false,
        false,
    );
    row(
        lines,
        section,
        &["Stats_Total_Rooms"],
        count("/totalRooms"),
        false,
        false,
    );
    row(
        lines,
        section,
        &["Stats_Total_Channels"],
        count("/totalChannels"),
        false,
        false,
    );
    row(
        lines,
        section,
        &["Stats_Total_Private_Groups"],
        count("/totalPrivateGroups"),
        false,
        false,
    );
    row(
        lines,
        section,
        &["Stats_Total_Direct_Messages"],
        count("/totalDirect"),
        false,
        false,
    );
    row(
        lines,
        section,
        &["Stats_Total_Livechat_Rooms"],
        count("/totalLivechat"),
        false,
        false,
    );
    row(
        lines,
        section,
        &["Stats_Total_Messages"],
        count("/totalMessages"),
        false,
        false,
    );
    row(
        lines,
        section,
        &["Stats_Total_Messages_Channel"],
        count("/totalChannelMessages"),
        false,
        false,
    );
    row(
        lines,
        section,
        &["Stats_Total_Messages_PrivateGroup"],
        count("/totalPrivateGroupMessages"),
        false,
        false,
    );
    row(
        lines,
        section,
        &["Stats_Total_Messages_Direct"],
        count("/totalDirectMessages"),
        false,
        false,
    );
    row(
        lines,
        section,
        &["Stats_Total_Messages_Livechat"],
        count("/totalLivechatMessages"),
        false,
        false,
    );
    row(
        lines,
        section,
        &["Stats_Total_Uploads"],
        count("/uploadsTotal"),
        false,
        false,
    );
    row(
        lines,
        section,
        &["Stats_Total_Uploads_Size"],
        pointer_f64(stats, "/uploadsTotalSize")
            .map(format_bytes)
            .unwrap_or_default(),
        false,
        false,
    );
}

fn push_instances(lines: &mut Vec<InfoLine>, instances: &[Value]) {
    let section = "Broadcast_Connected_Instances";
    for instance in instances {
        row(
            lines,
            section,
            &["Address"],
            text_at(instance, "/address"),
            false,
            false,
        );
        row(
            lines,
            section,
            &["Auth"],
            bool_text(instance.get("broadcastAuth")),
            false,
            false,
        );
        row(
            lines,
            section,
            &["Current_Status", "Connected"],
            bool_text(instance.pointer("/currentStatus/connected")),
            false,
            false,
        );
        row(
            lines,
            section,
            &["Current_Status", "Retry_Count"],
            text_at(instance, "/currentStatus/retryCount"),
            false,
            false,
        );
        row(
            lines,
            section,
            &["Current_Status", "Status"],
            text_at(instance, "/currentStatus/status"),
            false,
            false,
        );
        row(
            lines,
            section,
            &["Instance_Record", "ID"],
            text_at(instance, "/instanceRecord/_id"),
            false,
            false,
        );
        row(
            lines,
            section,
            &["Instance_Record", "PID"],
            text_at(instance, "/instanceRecord/pid"),
            false,
            false,
        );
        let (created, created_date) = stamp(instance.pointer("/instanceRecord/_createdAt"));
        row(
            lines,
            section,
            &["Instance_Record", "Created_at"],
            created,
            false,
            created_date,
        );
        let (updated, updated_date) = stamp(instance.pointer("/instanceRecord/_updatedAt"));
        row(
            lines,
            section,
            &["Instance_Record", "Updated_at"],
            updated,
            false,
            updated_date,
        );
    }
}

fn row(
    lines: &mut Vec<InfoLine>,
    section: &'static str,
    label: &[&'static str],
    value: String,
    value_key: bool,
    date: bool,
) {
    lines.push(InfoLine {
        section,
        label: label.to_vec(),
        value,
        value_key,
        duration: false,
        date,
    });
}

fn duration_row(section: &'static str, label: &'static str, seconds: Option<f64>) -> InfoLine {
    InfoLine {
        section,
        label: vec![label],
        value: seconds.map(|value| value.to_string()).unwrap_or_default(),
        value_key: false,
        duration: true,
        date: false,
    }
}

/// Types sent to `adminRooms`. An empty checkbox set means channels, DMs and groups.
pub fn room_subscription_types(checked: &[String]) -> Vec<String> {
    if checked.is_empty() {
        vec!["c".into(), "d".into(), "p".into()]
    } else {
        checked.to_vec()
    }
}

/// `adminUsers.js` `users()`: type user or bot, optional case-insensitive
/// username / name / email filter, sorted by username then name, capped at `limit`.
/// `has_more` is `limit == rows`, the same comparison the Load more button uses.
pub fn admin_users(docs: &[Value], filter: &str, limit: usize) -> (Vec<AdminUser>, bool) {
    let filter = filter.trim();
    let mut rows: Vec<AdminUser> = docs
        .iter()
        .filter(|doc| {
            matches!(
                doc.get("type").and_then(|v| v.as_str()),
                Some("user" | "bot")
            )
        })
        .filter(|doc| user_matches(doc, filter))
        .map(admin_user)
        .collect();
    rows.sort_by(|a, b| a.username.cmp(&b.username).then(a.name.cmp(&b.name)));
    let has_more = limit > 0 && rows.len() >= limit;
    if limit > 0 && rows.len() > limit {
        rows.truncate(limit);
    }
    (rows, has_more)
}

fn user_matches(doc: &Value, filter: &str) -> bool {
    if filter.is_empty() {
        return true;
    }
    contains_ci(&text(doc, "username"), filter)
        || contains_ci(&text(doc, "name"), filter)
        || doc
            .get("emails")
            .and_then(|v| v.as_array())
            .into_iter()
            .flatten()
            .any(|email| contains_ci(&text(email, "address"), filter))
}

fn admin_user(doc: &Value) -> AdminUser {
    let email = doc
        .get("emails")
        .and_then(|v| v.as_array())
        .map(|list| {
            list.iter()
                .map(|email| text(email, "address"))
                .filter(|address| !address.is_empty())
                .collect::<Vec<_>>()
                .join(", ")
        })
        .unwrap_or_default();
    let roles = doc
        .get("roles")
        .and_then(|v| v.as_array())
        .map(|list| {
            list.iter()
                .filter_map(|role| role.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        })
        .unwrap_or_default();
    AdminUser {
        id: text(doc, "_id"),
        name: text(doc, "name"),
        username: text(doc, "username"),
        email,
        roles,
        status: text(doc, "status"),
        active: doc.get("active").and_then(|v| v.as_bool()).unwrap_or(false),
    }
}

/// `adminRooms.js` `rooms()`: name filter (DMs also match a username), optional
/// type filter, default rooms first, then name. `has_more` follows the limit.
pub fn admin_rooms(
    docs: &[Value],
    filter: &str,
    types: &[String],
    limit: usize,
) -> (Vec<AdminRoom>, bool) {
    let filter = filter.trim();
    let mut picked: Vec<&Value> = docs
        .iter()
        .filter(|doc| room_matches(doc, filter, types))
        .collect();
    // `adminRooms` sorts `{ default: -1, name: 1 }` on the stored name.
    picked.sort_by(|a, b| {
        let left = a.get("default").and_then(|v| v.as_bool()).unwrap_or(false);
        let right = b.get("default").and_then(|v| v.as_bool()).unwrap_or(false);
        right.cmp(&left).then(text(a, "name").cmp(&text(b, "name")))
    });
    let mut rows: Vec<AdminRoom> = picked.into_iter().map(admin_room).collect();
    let has_more = limit > 0 && rows.len() >= limit;
    if limit > 0 && rows.len() > limit {
        rows.truncate(limit);
    }
    (rows, has_more)
}

fn room_matches(doc: &Value, filter: &str, types: &[String]) -> bool {
    if !types.is_empty() {
        let kind = text(doc, "t");
        if !types.iter().any(|kind_filter| kind_filter == &kind) {
            return false;
        }
    }
    if filter.is_empty() {
        return true;
    }
    if contains_ci(&text(doc, "name"), filter) {
        return true;
    }
    text(doc, "t") == "d"
        && doc
            .get("usernames")
            .and_then(|v| v.as_array())
            .into_iter()
            .flatten()
            .any(|name| contains_ci(name.as_str().unwrap_or(""), filter))
}

fn admin_room(doc: &Value) -> AdminRoom {
    let kind = text(doc, "t");
    let name = if kind == "d" {
        doc.get("usernames")
            .and_then(|v| v.as_array())
            .map(|names| {
                names
                    .iter()
                    .filter_map(|name| name.as_str())
                    .collect::<Vec<_>>()
                    .join(" x ")
            })
            .unwrap_or_default()
    } else {
        text(doc, "name")
    };
    let users = doc
        .get("usernames")
        .and_then(|v| v.as_array())
        .map(|list| list.len() as i64)
        .unwrap_or(0);
    AdminRoom {
        id: text(doc, "_id"),
        name,
        type_key: room_type_key(&kind).to_string(),
        users,
        messages: doc.get("msgs").and_then(|v| v.as_i64()).unwrap_or(0),
        default: doc
            .get("default")
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
    }
}

fn room_type_key(kind: &str) -> &'static str {
    match kind {
        "d" => "Direct_Messages",
        "p" => "Private_Groups",
        "l" => "Livechat",
        _ => "Channels",
    }
}

/// The settings group list from `adminFlex` `groups()`. `translate` is
/// `TAPi18n.__` so the filter and the sort use the label the user sees.
pub fn setting_groups(
    docs: &[Value],
    filter: &str,
    translate: impl Fn(&str) -> String,
) -> Vec<SettingGroup> {
    let filter = filter.trim();
    let mut allowed: Option<Vec<String>> = None;
    if !filter.is_empty() {
        let mut ids = Vec::new();
        for doc in docs {
            let key = label_key(doc);
            if contains_ci(&translate(&key), filter) {
                ids.push(group_ref(doc));
            }
        }
        ids.sort();
        ids.dedup();
        allowed = Some(ids);
    }
    let mut groups: Vec<SettingGroup> = docs
        .iter()
        .filter(|doc| text(doc, "type") == "group")
        .filter(|doc| match &allowed {
            Some(ids) => ids.iter().any(|id| id == &text(doc, "_id")),
            None => true,
        })
        .map(|doc| SettingGroup {
            id: text(doc, "_id"),
            label_key: label_key(doc),
        })
        .collect();
    groups.sort_by(|a, b| {
        translate(&a.label_key)
            .to_lowercase()
            .cmp(&translate(&b.label_key).to_lowercase())
            .then(a.id.cmp(&b.id))
    });
    groups
}

/// Settings of one group, ordered by section, sorter and label, as `admin.js` `group()`.
pub fn group_settings(docs: &[Value], group_id: &str, server: &str) -> Vec<SettingLine> {
    let mut docs: Vec<&Value> = docs
        .iter()
        .filter(|doc| text(doc, "type") != "group" && text(doc, "group") == group_id)
        .collect();
    docs.sort_by(|a, b| {
        section_of(a)
            .cmp(&section_of(b))
            .then(sorter(a).cmp(&sorter(b)))
            .then(label_key(a).cmp(&label_key(b)))
    });
    docs.into_iter()
        .map(|doc| setting_line(doc, server))
        .collect()
}

fn setting_line(doc: &Value, server: &str) -> SettingLine {
    let section = section_of(doc);
    let kind = text(doc, "type");
    let (value, value_key, secret, swatch) = setting_value(doc, &kind, server);
    SettingLine {
        section_literal: section.contains(':'),
        section,
        label_key: label_key(doc),
        value,
        value_key,
        secret,
        swatch,
    }
}

fn setting_value(doc: &Value, kind: &str, server: &str) -> (String, bool, bool, String) {
    let raw = doc.get("value").unwrap_or(&Value::Null);
    match kind {
        "password" => {
            let set = match raw {
                Value::String(text) => !text.is_empty(),
                Value::Null => false,
                _ => true,
            };
            // The secret itself stays out of the row. "set" only means a value is stored.
            (
                (if set { "set" } else { "" }).into(),
                false,
                true,
                String::new(),
            )
        }
        "boolean" => (
            if raw.as_bool().unwrap_or(false) {
                "True"
            } else {
                "False"
            }
            .into(),
            true,
            false,
            String::new(),
        ),
        "select" | "language" => {
            let current = json_text(raw).unwrap_or_default();
            let key = doc
                .get("values")
                .and_then(|v| v.as_array())
                .into_iter()
                .flatten()
                .find(|option| text(option, "key") == current)
                .map(|option| {
                    option
                        .get("i18nLabel")
                        .and_then(|v| v.as_str())
                        .filter(|label| !label.is_empty())
                        .unwrap_or(&current)
                        .to_string()
                });
            match key {
                Some(key) => (key, true, false, String::new()),
                None => (current, false, false, String::new()),
            }
        }
        "color" => {
            let text = json_text(raw).unwrap_or_default();
            let swatch = if text.starts_with('#') {
                text.clone()
            } else {
                String::new()
            };
            (text, false, false, swatch)
        }
        "relativeUrl" => {
            let path = json_text(raw).unwrap_or_default();
            (absolute_url(server, &path), false, false, String::new())
        }
        "asset" => {
            let uploaded = raw
                .get("url")
                .and_then(|v| v.as_str())
                .is_some_and(|url| !url.is_empty());
            if uploaded {
                ("File_uploaded".into(), true, false, String::new())
            } else {
                (String::new(), false, false, String::new())
            }
        }
        "roomPick" => {
            let names = raw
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
            (names, false, false, String::new())
        }
        "action" => {
            let label = text(doc, "actionText");
            if label.is_empty() {
                (text(doc, "value"), false, false, String::new())
            } else {
                (label, true, false, String::new())
            }
        }
        _ => {
            let text = match raw {
                Value::Null => String::new(),
                Value::String(text) => text.clone(),
                Value::Number(number) => number.to_string(),
                Value::Bool(on) => on.to_string(),
                other => other.to_string(),
            };
            (truncate(&text, 500), false, false, String::new())
        }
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

fn truncate(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let mut out: String = text.chars().take(max).collect();
    out.push('…');
    out
}

fn label_key(doc: &Value) -> String {
    let label = text(doc, "i18nLabel");
    if label.is_empty() {
        text(doc, "_id")
    } else {
        label
    }
}

fn group_ref(doc: &Value) -> String {
    let group = text(doc, "group");
    if group.is_empty() {
        text(doc, "_id")
    } else {
        group
    }
}

fn section_of(doc: &Value) -> String {
    text(doc, "section")
}

fn sorter(doc: &Value) -> i64 {
    doc.get("sorter").and_then(|v| v.as_i64()).unwrap_or(0)
}

fn contains_ci(hay: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return true;
    }
    hay.to_lowercase().contains(&needle.to_lowercase())
}

fn text(doc: &Value, key: &str) -> String {
    doc.get(key).and_then(json_text).unwrap_or_default()
}

fn text_at(doc: &Value, pointer: &str) -> String {
    doc.pointer(pointer).and_then(json_text).unwrap_or_default()
}

fn json_text(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        Value::Bool(on) => Some(on.to_string()),
        _ => None,
    }
}

fn pointer_f64(doc: &Value, pointer: &str) -> Option<f64> {
    doc.pointer(pointer).and_then(as_f64)
}

fn as_f64(value: &Value) -> Option<f64> {
    match value {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => text.parse().ok(),
        _ => None,
    }
}

fn pointer_bool(doc: &Value, pointer: &str) -> bool {
    doc.pointer(pointer)
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
}

fn bool_text(value: Option<&Value>) -> String {
    match value.and_then(|v| v.as_bool()) {
        Some(true) => "true".into(),
        Some(false) => "false".into(),
        None => String::new(),
    }
}

/// Meteor EJSON date or an ISO string. The bool is true when the UI should
/// print moment `LLL` instead of the raw text.
fn stamp(value: Option<&Value>) -> (String, bool) {
    let Some(value) = value else {
        return (String::new(), false);
    };
    match value {
        Value::String(text) => {
            let date = looks_like_iso(text);
            (text.clone(), date)
        }
        Value::Number(number) => (number.as_i64().map(millis_iso).unwrap_or_default(), true),
        Value::Object(obj) => match obj.get("$date") {
            Some(Value::Number(number)) => {
                (number.as_i64().map(millis_iso).unwrap_or_default(), true)
            }
            Some(Value::String(text)) => (text.clone(), looks_like_iso(text) || !text.is_empty()),
            _ => (String::new(), false),
        },
        _ => (String::new(), false),
    }
}

fn looks_like_iso(text: &str) -> bool {
    text.len() >= 20 && text.as_bytes().get(10) == Some(&b'T')
}

fn millis_iso(ms: i64) -> String {
    let secs = ms.div_euclid(1000);
    let millis = ms.rem_euclid(1000) as u32;
    let days = secs.div_euclid(86_400);
    let sod = secs.rem_euclid(86_400) as u32;
    let hour = sod / 3_600;
    let minute = (sod % 3_600) / 60;
    let second = sod % 60;
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{millis:03}Z")
}

/// Howard Hinnant `civil_from_days`. `days` is the Unix day number.
fn civil_from_days(days: i64) -> (i32, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let mut year = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    if month <= 2 {
        year += 1;
    }
    (year as i32, month as u32, day as u32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn group_labels_include_the_main_0743_groups() {
        assert!(super::GROUP_LABELS.contains(&"General"));
        assert!(super::GROUP_LABELS.contains(&"Accounts"));
        assert!(super::GROUP_LABELS.contains(&"FileUpload"));
    }

    #[test]
    fn number_format_matches_underscore_string() {
        assert_eq!(number_format(1234.5, 2), "1,234.50");
        assert_eq!(number_format(0.5, 2), "0.50");
        assert_eq!(number_format(1_073_741_824.0, 0), "1,073,741,824");
    }

    #[test]
    fn bytes_switch_at_one_gibibyte() {
        assert_eq!(format_bytes(1_073_741_824.0), "1,024.00 MB");
        assert!(format_bytes(1_073_741_825.0).ends_with(" GB"));
        assert_eq!(format_bytes(5_242_880.0), "5.00 MB");
    }

    #[test]
    fn duration_drops_empty_units() {
        assert!(duration_parts(0.0).is_empty());
        assert_eq!(duration_parts(45.9), vec![(45, "seconds")]);
        assert_eq!(
            duration_parts(86_400.0 + 3_600.0 + 60.0 + 1.0),
            vec![(1, "days"), (1, "hours"), (1, "minutes"), (1, "seconds")]
        );
    }

    #[test]
    fn ejson_dates_become_utc() {
        assert_eq!(millis_iso(0), "1970-01-01T00:00:00.000Z");
        assert_eq!(millis_iso(1_700_000_000_000), "2023-11-14T22:13:20.000Z");
        assert_eq!(millis_iso(1_732_147_200_123), "2024-11-21T00:00:00.123Z");
    }

    #[test]
    fn info_page_follows_the_template_order() {
        let stats = json!({
            "version": "0.74.3",
            "uniqueId": "deploy-1",
            "installedAt": {"$date": 1700000000000_i64},
            "instanceCount": 2,
            "oplogEnabled": false,
            "totalUsers": 4,
            "activeUsers": 3,
            "nonActiveUsers": 1,
            "onlineUsers": 1,
            "awayUsers": 1,
            "offlineUsers": 2,
            "totalRooms": 6,
            "totalChannels": 2,
            "totalPrivateGroups": 1,
            "totalDirect": 2,
            "totalLivechat": 1,
            "totalMessages": 20,
            "totalChannelMessages": 10,
            "totalPrivateGroupMessages": 4,
            "totalDirectMessages": 5,
            "totalLivechatMessages": 1,
            "uploadsTotal": 2,
            "uploadsTotalSize": 2048,
            "migration": {"version": 146, "lockedAt": "2020-01-02T03:04:05.000Z"},
            "process": {"uptime": 3661.2, "pid": 42, "nodeVersion": "v8.11.4"},
            "os": {
                "type": "Linux",
                "platform": "linux",
                "arch": "x64",
                "release": "6.1",
                "uptime": 90,
                "loadavg": [0.5, 0.25, 0.1],
                "totalmem": 1073741824_i64,
                "freemem": 524288,
                "cpus": [{}, {}]
            }
        });
        let info = json!({
            "version": "0.74.3",
            "marketplaceApiVersion": "1.2.0",
            "commit": {
                "hash": "abc",
                "date": "2020-05-01T00:00:00.000Z",
                "branch": "master",
                "tag": "0.74.3",
                "author": "dev",
                "subject": "release"
            },
            "build": {
                "platform": "linux",
                "arch": "x64",
                "osRelease": "6.1",
                "nodeVersion": "v8.17.0",
                "date": {"$date": 1700000000000_i64}
            }
        });
        let instances = vec![json!({
            "address": "10.0.0.2:3000",
            "broadcastAuth": true,
            "currentStatus": {"connected": true, "retryCount": 0, "status": "connected"},
            "instanceRecord": {
                "_id": "inst",
                "pid": 7,
                "_createdAt": {"$date": 0},
                "_updatedAt": "2024-11-21T00:00:00.000Z"
            }
        })];
        let model = info_model(&stats, &info, &instances, true);
        assert!(model.oplog_warning);
        let labels: Vec<_> = model.lines.iter().map(|line| line.label[0]).collect();
        assert_eq!(labels.first().copied(), Some("Version"));
        assert!(labels.contains(&"Apps_Engine_Version"));
        assert_eq!(
            model
                .lines
                .iter()
                .find(|line| line.label == ["Uptime"])
                .map(|line| line.value.as_str()),
            Some("3661.2")
        );
        assert!(model
            .lines
            .iter()
            .any(|line| line.section == "Commit" && line.label == ["Hash"] && line.value == "abc"));
        assert!(model
            .lines
            .iter()
            .any(|line| line.label == ["OS_Loadavg"] && line.value == "0.50, 0.25, 0.10"));
        assert!(model
            .lines
            .iter()
            .any(|line| line.label == ["OS_Totalmem"] && line.value == "1,024.00 MB"));
        assert!(model
            .lines
            .iter()
            .any(|line| line.label == ["Stats_Total_Uploads_Size"] && line.value == "0.00 MB"));
        assert!(model
            .lines
            .iter()
            .any(|line| line.label == ["Address"] && line.value == "10.0.0.2:3000"));
        let installed = model
            .lines
            .iter()
            .find(|line| line.label == ["Installed_at"])
            .unwrap();
        assert!(installed.date);
        assert_eq!(installed.value, "2023-11-14T22:13:20.000Z");

        let commit_only = info_model(&Value::Null, &info, &[], false);
        assert!(!commit_only.oplog_warning);
        assert!(commit_only
            .lines
            .iter()
            .all(|line| line.section == "Commit"));
    }

    #[test]
    fn users_filter_like_the_admin_query() {
        let docs = vec![
            json!({"_id": "1", "username": "admin", "name": "Local", "type": "user", "active": true, "status": "online", "emails": [{"address": "a@x"}], "roles": ["admin"]}),
            json!({"_id": "2", "username": "sato", "name": "佐藤", "type": "user", "active": false, "emails": [{"address": "sato@example"}], "roles": ["user", "bot-role"]}),
            json!({"_id": "3", "username": "guest", "type": "guest", "active": true}),
            json!({"_id": "4", "username": "helper", "name": "Helper", "type": "bot", "active": true, "status": "online"}),
        ];
        let (rows, more) = admin_users(&docs, "", 50);
        assert!(!more);
        assert_eq!(
            rows.iter()
                .map(|row| row.username.as_str())
                .collect::<Vec<_>>(),
            vec!["admin", "helper", "sato"]
        );
        assert_eq!(rows[0].roles, "admin");
        assert!(
            !rows
                .iter()
                .find(|row| row.username == "sato")
                .unwrap()
                .active
        );
        let (found, _) = admin_users(&docs, "佐藤", 50);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].email, "sato@example");
        let (page, more) = admin_users(&docs, "", 2);
        assert!(more);
        assert_eq!(page.len(), 2);
    }

    #[test]
    fn rooms_use_display_names_and_the_client_filter() {
        let docs = vec![
            json!({"_id": "c1", "t": "c", "name": "general", "usernames": ["a", "b"], "msgs": 3, "default": true}),
            json!({"_id": "d1", "t": "d", "name": "", "usernames": ["admin", "sato"], "msgs": 1, "default": false}),
            json!({"_id": "p1", "t": "p", "name": "leadership", "usernames": ["a"], "msgs": 8, "default": false}),
            json!({"_id": "l1", "t": "l", "name": "live", "msgs": 0}),
        ];
        let (rows, _) = admin_rooms(&docs, "", &[], 50);
        assert_eq!(rows[0].name, "general");
        assert!(rows[0].default);
        let dm = rows.iter().find(|row| row.id == "d1").unwrap();
        assert_eq!(dm.name, "admin x sato");
        assert_eq!(dm.type_key, "Direct_Messages");
        assert_eq!(dm.users, 2);
        let (channels, _) = admin_rooms(&docs, "", &["c".into()], 50);
        assert_eq!(channels.len(), 1);
        let (found, _) = admin_rooms(&docs, "SATO", &[], 50);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].id, "d1");
        assert_eq!(
            room_subscription_types(&[]),
            vec!["c".to_string(), "d".into(), "p".into()]
        );
        assert_eq!(
            room_subscription_types(&["p".into()]),
            vec!["p".to_string()]
        );
    }

    #[test]
    fn setting_groups_filter_and_sort_on_the_translated_label() {
        let docs = vec![
            json!({"_id": "General", "type": "group", "i18nLabel": "General"}),
            json!({"_id": "Accounts", "type": "group", "i18nLabel": "Accounts"}),
            json!({"_id": "Layout", "type": "group", "i18nLabel": "Layout"}),
            json!({"_id": "Site_Name", "type": "string", "group": "General", "i18nLabel": "Site_Name", "value": "zocket", "sorter": 1}),
            json!({"_id": "Accounts_AllowAnonymousRead", "type": "boolean", "group": "Accounts", "i18nLabel": "Accounts_AllowAnonymousRead", "section": "Registration", "value": false, "sorter": 2}),
            json!({"_id": "SMTP_Password", "type": "password", "group": "Email", "i18nLabel": "SMTP_Password", "value": "super-secret"}),
            json!({"_id": "Language", "type": "select", "group": "General", "i18nLabel": "Language", "value": "ja", "sorter": 3, "values": [{"key": "ja", "i18nLabel": "Japanese"}, {"key": "en", "i18nLabel": "English"}]}),
            json!({"_id": "theme-color-primary", "type": "color", "group": "Layout", "value": "#1d74f5", "sorter": 1}),
            json!({"_id": "CDN_PREFIX", "type": "relativeUrl", "group": "General", "value": "/cdn", "sorter": 4}),
        ];
        let groups = setting_groups(&docs, "", |key| match key {
            "General" => "全般".into(),
            "Accounts" => "アカウント".into(),
            "Layout" => "レイアウト".into(),
            other => other.into(),
        });
        assert_eq!(
            groups
                .iter()
                .map(|group| group.id.as_str())
                .collect::<Vec<_>>(),
            vec!["Accounts", "Layout", "General"]
        );
        let found = setting_groups(&docs, "anonymous", |key| {
            if key == "Accounts_AllowAnonymousRead" {
                "Allow Anonymous Read".into()
            } else {
                key.into()
            }
        });
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].id, "Accounts");

        let lines = group_settings(&docs, "General", "http://localhost:3000");
        assert_eq!(lines[0].label_key, "Site_Name");
        assert_eq!(lines[0].value, "zocket");
        assert_eq!(lines[1].label_key, "Language");
        assert!(lines[1].value_key);
        assert_eq!(lines[1].value, "Japanese");
        assert_eq!(lines[2].value, "http://localhost:3000/cdn");
        let secret = group_settings(&docs, "Email", "http://localhost:3000");
        assert!(secret[0].secret);
        assert_eq!(secret[0].value, "set");
        assert!(!secret[0].value.contains("super"));
        let color = group_settings(&docs, "Layout", "http://localhost:3000");
        assert_eq!(color[0].swatch, "#1d74f5");
        let accounts = group_settings(&docs, "Accounts", "http://localhost:3000");
        assert_eq!(accounts[0].section, "Registration");
        assert!(!accounts[0].section_literal);
        assert_eq!(accounts[0].value, "False");
        assert!(accounts[0].value_key);
    }
}
