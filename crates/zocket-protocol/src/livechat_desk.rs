//! Livechat manager screens that sit next to the pages already in `livechat`.
//!
//! Webhooks are `livechatIntegrationWebhook`. Facebook is
//! `livechatIntegrationFacebook`. Analytics and the real-time monitor are
//! `analytics/`. A closed livechat room replaces the composer with
//! `livechatNotSubscribed`. Knowledge base is the `external-search` flex tab.

use serde_json::{json, Value};

use crate::livechat::sends_messages;

/// Docs link on the webhook form. The template has no `target`.
pub const WEBHOOK_DOCS: &str =
    "https://rocket.chat/docs/administrator-guides/livechat/#integrations";

/// Chart.js series colors, in dataset order (`chartHandler.js`).
pub const CHART_COLORS: [&str; 4] = ["#2de0a5", "#ffd21f", "#f5455c", "#cbced1"];

/// One analytics group and the chart `<select>` under it (`analyticsAllOptions`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChartChoice {
    pub name: &'static str,
    pub value: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AnalyticsGroup {
    pub name: &'static str,
    pub value: &'static str,
    pub charts: &'static [ChartChoice],
}

const CONVERSATION_CHARTS: &[ChartChoice] = &[
    ChartChoice {
        name: "Total_conversations",
        value: "total-conversations",
    },
    ChartChoice {
        name: "Avg_chat_duration",
        value: "avg-chat-duration",
    },
    ChartChoice {
        name: "Total_messages",
        value: "total-messages",
    },
];

const PRODUCTIVITY_CHARTS: &[ChartChoice] = &[
    ChartChoice {
        name: "Avg_first_response_time",
        value: "avg-first-response-time",
    },
    ChartChoice {
        name: "Best_first_response_time",
        value: "best_first_response_time",
    },
    ChartChoice {
        name: "Avg_response_time",
        value: "avg-response-time",
    },
    ChartChoice {
        name: "Avg_reaction_time",
        value: "avg-reaction-time",
    },
];

pub fn analytics_groups() -> &'static [AnalyticsGroup] {
    &[
        AnalyticsGroup {
            name: "Conversations",
            value: "conversations",
            charts: CONVERSATION_CHARTS,
        },
        AnalyticsGroup {
            name: "Productivity",
            value: "productivity",
            charts: PRODUCTIVITY_CHARTS,
        },
    ]
}

pub fn group_by_value(value: &str) -> &'static AnalyticsGroup {
    analytics_groups()
        .iter()
        .find(|group| group.value == value)
        .unwrap_or(&analytics_groups()[0])
}

pub fn chart_by_value(group: &AnalyticsGroup, value: &str) -> ChartChoice {
    group
        .charts
        .iter()
        .copied()
        .find(|chart| chart.value == value)
        .unwrap_or(group.charts[0])
}

/// Local clock the date helpers compare against. `minute_of_day` is 0 at
/// local midnight. `offset_east` is minutes ahead of UTC.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Now {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    pub minute_of_day: u32,
    pub offset_east: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Day {
    year: i32,
    month: u32,
    day: u32,
}

/// What `setDateRange` returns. `from` and `to` are the calendar days in the
/// `MMM D YYYY` label. The instants sent to the server are those midnights.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DateRange {
    pub value: String,
    pub from: (i32, u32, u32),
    pub to: (i32, u32, u32),
}

/// `handleError` titles. `Start` is `Invalid_dates` / `Start_date_incorrect`.
/// `Custom` is `Invalid_dates` / `Error_in_custom_dates`. `Navigation` is
/// `Navigation_didnot_work` / `You_have_selected_custom_dates`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DateFault {
    Start,
    Custom,
    Navigation,
}

impl DateFault {
    pub fn title_key(self) -> &'static str {
        match self {
            DateFault::Start | DateFault::Custom => "Invalid_dates",
            DateFault::Navigation => "Navigation_didnot_work",
        }
    }

    pub fn message_key(self) -> &'static str {
        match self {
            DateFault::Start => "Start_date_incorrect",
            DateFault::Custom => "Error_in_custom_dates",
            DateFault::Navigation => "You_have_selected_custom_dates",
        }
    }
}

/// `setDateRange()` with no arguments: this week, Sunday through Saturday.
pub fn default_range(now: Now) -> DateRange {
    let today = Day::from_now(now);
    let from = start_of_week(today);
    let to = end_of_week(today);
    DateRange {
        value: "this-week".into(),
        from: from.tuple(),
        to: to.tuple(),
    }
}

/// A preset row in `livechatAnalyticsDaterange`.
pub fn preset_range(preset: &str, now: Now) -> Result<DateRange, DateFault> {
    let today = Day::from_now(now);
    let (value, from, to_day, to_end) = match preset {
        "today" => ("today", today, today, false),
        "yesterday" => {
            let day = add_days(today, -1);
            ("yesterday", day, day, false)
        }
        "this-week" => ("this-week", start_of_week(today), end_of_week(today), true),
        "prev-week" => {
            let prev = add_days(start_of_week(today), -7);
            ("prev-week", prev, end_of_week(prev), true)
        }
        "this-month" => (
            "this-month",
            start_of_month(today),
            end_of_month(today),
            true,
        ),
        "prev-month" => {
            let prev = add_months(start_of_month(today), -1);
            ("prev-month", prev, end_of_month(prev), true)
        }
        _ => return Err(DateFault::Custom),
    };
    finish(value, from, false, to_day, to_end, now)
}

/// `updateDateRange`. `order` is -1 or 1. Custom dates toast and do not move.
pub fn shift_range(current: &DateRange, order: i32, now: Now) -> Result<DateRange, DateFault> {
    let from = Day::from_tuple(current.from);
    let to = Day::from_tuple(current.to);
    match current.value.as_str() {
        "today" | "yesterday" | "day" => {
            let next_from = add_days(from, order);
            let next_to = add_days(to, order);
            finish("day", next_from, false, next_to, false, now)
        }
        "this-week" | "prev-week" | "week" => {
            let next_from = start_of_week(add_days(from, 7 * order));
            let next_to = end_of_week(add_days(to, 7 * order));
            finish("week", next_from, false, next_to, true, now)
        }
        "this-month" | "prev-month" | "month" => {
            let next_from = start_of_month(add_months(from, order));
            let shifted_to = add_months(to, order);
            let next_to = end_of_month(shifted_to);
            finish("month", next_from, false, next_to, true, now)
        }
        _ => Err(DateFault::Navigation),
    }
}

/// Custom Ok. `moment(text).isValid()` then `new Date(text)` at local midnight.
/// English `L` is `MM/DD/YYYY`. Japanese `L` is `YYYY/MM/DD`.
pub fn custom_range(from_text: &str, to_text: &str, lang: &str, now: Now) -> Result<DateRange, DateFault> {
    let Some(from) = parse_l(from_text, lang) else {
        return Err(DateFault::Custom);
    };
    let Some(to) = parse_l(to_text, lang) else {
        return Err(DateFault::Custom);
    };
    finish("custom", from, false, to, false, now)
}

pub fn show_prev(value: &str) -> bool {
    value != "custom"
}

pub fn show_next(value: &str) -> bool {
    !matches!(value, "custom" | "today" | "this-week" | "this-month")
}

/// `moment(day).format('MMM D YYYY')`. Japanese `MMM` is `1月` … `12月`.
pub fn format_range_day(date: (i32, u32, u32), lang: &str) -> String {
    let (year, month, day) = date;
    if lang == "ja" {
        format!("{month}月 {day} {year}")
    } else {
        const MONTHS: [&str; 12] = [
            "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
        ];
        let name = MONTHS.get(month.saturating_sub(1) as usize).copied().unwrap_or("");
        format!("{name} {day} {year}")
    }
}

/// moment `L` for the custom fields.
pub fn format_l(date: (i32, u32, u32), lang: &str) -> String {
    let (year, month, day) = date;
    if lang == "ja" {
        format!("{year:04}/{month:02}/{day:02}")
    } else {
        format!("{month:02}/{day:02}/{year:04}")
    }
}

/// `moment(label, 'MMM D YYYY').toISOString()`: local midnight as UTC `Z`.
pub fn range_iso(date: (i32, u32, u32), offset_east: i32) -> String {
    let day = Day::from_tuple(date);
    let utc = days_from_civil(day.year, day.month, day.day) * 86_400 - i64::from(offset_east) * 60;
    let (y, m, d, hour, minute, second) = civil_hms(utc);
    format!("{y:04}-{m:02}-{d:02}T{hour:02}:{minute:02}:{second:02}.000Z")
}

fn finish(
    value: &str,
    from: Day,
    _from_end: bool,
    to: Day,
    to_end: bool,
    now: Now,
) -> Result<DateRange, DateFault> {
    if instant_after_now(from, false, now) {
        return Err(DateFault::Start);
    }
    let value = check_preset(value, from, to, to_end, now);
    Ok(DateRange {
        value,
        from: from.tuple(),
        to: to.tuple(),
    })
}

fn check_preset(value: &str, from: Day, to: Day, to_end: bool, now: Now) -> String {
    let today = Day::from_now(now);
    let start = |day: Day| day;
    if same_instant(from, false, start(today), false) && same_instant(to, to_end, start(today), false)
    {
        return "today".into();
    }
    let yesterday = add_days(today, -1);
    if same_instant(from, false, yesterday, false) && same_instant(to, to_end, yesterday, false) {
        return "yesterday".into();
    }
    if same_instant(from, false, start_of_week(today), false)
        && same_instant(to, to_end, end_of_week(today), true)
    {
        return "this-week".into();
    }
    let prev_week = add_days(start_of_week(today), -7);
    if same_instant(from, false, prev_week, false)
        && same_instant(to, to_end, end_of_week(prev_week), true)
    {
        return "prev-week".into();
    }
    if same_instant(from, false, start_of_month(today), false)
        && same_instant(to, to_end, end_of_month(today), true)
    {
        return "this-month".into();
    }
    let prev_month = add_months(start_of_month(today), -1);
    if same_instant(from, false, prev_month, false)
        && same_instant(to, to_end, end_of_month(prev_month), true)
    {
        return "prev-month".into();
    }
    value.to_string()
}

fn same_instant(left: Day, left_end: bool, right: Day, right_end: bool) -> bool {
    left == right && left_end == right_end
}

fn instant_after_now(day: Day, end: bool, now: Now) -> bool {
    let today = Day::from_now(now);
    let day_ord = days_from_civil(day.year, day.month, day.day);
    let now_ord = days_from_civil(today.year, today.month, today.day);
    if day_ord > now_ord {
        return true;
    }
    if day_ord < now_ord {
        return false;
    }
    let minute = if end { 23 * 60 + 59 } else { 0 };
    minute > now.minute_of_day
}

fn chart_object(chart: ChartChoice) -> Value {
    json!({ "name": chart.name, "value": chart.value })
}

fn group_object(group: &AnalyticsGroup) -> Value {
    json!({
        "name": group.name,
        "value": group.value,
        "chartOptions": group.charts.iter().copied().map(chart_object).collect::<Vec<_>>(),
    })
}

fn daterange_object(range: &DateRange, offset_east: i32) -> Value {
    json!({
        "from": range_iso(range.from, offset_east),
        "to": range_iso(range.to, offset_east),
    })
}

pub fn analytics_chart_params(range: &DateRange, offset_east: i32, chart: ChartChoice) -> Value {
    json!([{
        "daterange": daterange_object(range, offset_east),
        "chartOptions": chart_object(chart),
    }])
}

pub fn analytics_overview_params(range: &DateRange, offset_east: i32, group: &AnalyticsGroup) -> Value {
    json!([{
        "daterange": daterange_object(range, offset_east),
        "analyticsOptions": group_object(group),
    }])
}

pub fn analytics_agent_params(range: &DateRange, offset_east: i32, chart: ChartChoice) -> Value {
    analytics_chart_params(range, offset_east, chart)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Metric {
    pub title: String,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Point {
    pub label: String,
    pub value: String,
    pub share: i32,
}

/// Overview cards. A missing result is an empty list (`!result` logs and the
/// reactive value would throw inside `chunkArray`; the cards stay blank).
pub fn overview_metrics(result: &Value) -> Vec<Metric> {
    let Some(rows) = result.as_array() else {
        return Vec::new();
    };
    rows.iter()
        .map(|row| Metric {
            title: text(row, "title"),
            value: scalar(row.get("value")),
        })
        .collect()
}

/// Line chart. Requires `chartLabel`, `dataLabels`, and `dataPoints`.
pub fn chart_points(result: &Value) -> Option<(String, Vec<Point>)> {
    let label = result.get("chartLabel")?.as_str()?.to_string();
    let labels = result.get("dataLabels")?.as_array()?;
    let points = result.get("dataPoints")?.as_array()?;
    let values: Vec<f64> = points.iter().map(as_f64).collect();
    let max = values.iter().copied().fold(0.0_f64, f64::max);
    let rows = labels
        .iter()
        .zip(values.iter())
        .map(|(name, value)| Point {
            label: scalar(Some(name)),
            value: num_text(*value),
            share: share(*value, max),
        })
        .collect();
    Some((label, rows))
}

/// Agent table. Head `name` is an i18n key. Body cells are raw `name` / `value`.
pub fn agent_table(result: &Value) -> (Vec<String>, Vec<(String, String)>) {
    let heads = result
        .get("head")
        .and_then(|value| value.as_array())
        .map(|rows| rows.iter().map(|row| text(row, "name")).collect())
        .unwrap_or_default();
    let data = result
        .get("data")
        .and_then(|value| value.as_array())
        .map(|rows| {
            rows.iter()
                .map(|row| (text(row, "name"), scalar(row.get("value"))))
                .collect()
        })
        .unwrap_or_default();
    (heads, data)
}

fn share(value: f64, max: f64) -> i32 {
    if max <= 0.0 || !value.is_finite() {
        0
    } else {
        ((value / max) * 100.0).round().clamp(0.0, 100.0) as i32
    }
}

fn as_f64(value: &Value) -> f64 {
    match value {
        Value::Number(number) => number.as_f64().unwrap_or(0.0),
        Value::String(text) => text.parse().unwrap_or(0.0),
        _ => 0.0,
    }
}

fn num_text(value: f64) -> String {
    if !value.is_finite() {
        return "NaN".into();
    }
    if value.fract() == 0.0 && value.abs() < 1e15 {
        format!("{}", value as i64)
    } else {
        let text = format!("{value}");
        text
    }
}

/// `secondsToHHMMSS`. A value under a minute is the parsed number.
pub fn seconds_clock(sec: f64) -> String {
    if !sec.is_finite() {
        return "NaN".into();
    }
    let hours = (sec / 3600.0).floor();
    let minutes = ((sec - hours * 3600.0) / 60.0).floor();
    let seconds = (sec - hours * 3600.0 - minutes * 60.0).round();
    let hours_i = hours as i64;
    let minutes_i = minutes as i64;
    let seconds_i = seconds as i64;
    if hours_i > 0 {
        format!("{hours_i:02}:{minutes_i:02}:{seconds_i:02}")
    } else if minutes_i > 0 {
        format!("{minutes_i:02}:{seconds_i:02}")
    } else if sec.fract() == 0.0 {
        format!("{}", sec as i64)
    } else {
        format!("{sec}")
    }
}

fn fixed2(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

/// Saved webhook fields from `livechat:integration`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebhookForm {
    pub has_url: bool,
    pub url: String,
    pub token: String,
    pub on_close: bool,
    pub on_offline: bool,
    pub on_visitor: bool,
    pub on_agent: bool,
}

pub fn webhook_from_docs(docs: &[Value]) -> WebhookForm {
    let url_doc = find_id(docs, "Livechat_webhookUrl");
    WebhookForm {
        has_url: url_doc.is_some(),
        url: setting_string(url_doc),
        token: setting_string(find_id(docs, "Livechat_secret_token")),
        on_close: setting_truthy(find_id(docs, "Livechat_webhook_on_close")),
        on_offline: setting_truthy(find_id(docs, "Livechat_webhook_on_offline_msg")),
        on_visitor: setting_truthy(find_id(docs, "Livechat_webhook_on_visitor_message")),
        on_agent: setting_truthy(find_id(docs, "Livechat_webhook_on_agent_message")),
    }
}

/// `_.isEmpty(webhook.value)` on load and reset. No document disables the test.
pub fn test_disabled_saved(has_url: bool, url: &str) -> bool {
    !has_url || url.is_empty()
}

/// `change` / `blur` on the URL field: disabled when the document is missing
/// or the field is not the saved value.
pub fn test_disabled_edited(has_url: bool, saved: &str, current: &str) -> bool {
    !has_url || current != saved
}

/// `s.trim` on the two strings. Checkboxes are the boolean `checked`.
pub fn webhook_save_params(
    url: &str,
    token: &str,
    on_close: bool,
    on_offline: bool,
    on_visitor: bool,
    on_agent: bool,
) -> Value {
    json!([{
        "Livechat_webhookUrl": url.trim(),
        "Livechat_secret_token": token.trim(),
        "Livechat_webhook_on_close": on_close,
        "Livechat_webhook_on_offline_msg": on_offline,
        "Livechat_webhook_on_visitor_message": on_visitor,
        "Livechat_webhook_on_agent_message": on_agent,
    }])
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FacebookPage {
    pub id: String,
    pub name: String,
    pub subscribed: bool,
}

pub fn facebook_params(action: &str, page: &str) -> Value {
    if page.is_empty() {
        json!([{ "action": action }])
    } else {
        json!([{ "action": action, "page": page }])
    }
}

pub fn facebook_state(result: &Value) -> (bool, bool) {
    (
        result.get("enabled").and_then(|value| value.as_bool()) == Some(true),
        result.get("hasToken").and_then(|value| value.as_bool()) == Some(true),
    )
}

pub fn facebook_pages(result: &Value) -> Vec<FacebookPage> {
    result
        .get("pages")
        .and_then(|value| value.as_array())
        .map(|pages| {
            pages
                .iter()
                .map(|page| FacebookPage {
                    id: text(page, "id"),
                    name: text(page, "name"),
                    subscribed: page.get("subscribed").and_then(|value| value.as_bool()) == Some(true),
                })
                .collect()
        })
        .unwrap_or_default()
}

/// What `result()` does with a method error reason or a result object.
/// The DDP client surfaces `error.reason`. Those three reasons are the
/// `error.error` codes the web client retries with `action: 'enable'`.
#[derive(Debug, Clone, PartialEq)]
pub enum FacebookStep {
    Success,
    /// `success === false` and (`type` is `OAuthException` or `url` is present).
    Oauth { url: Option<String> },
    RetryEnable,
    Failed { reason: String },
}

pub fn facebook_step(error_reason: Option<&str>, result: Option<&Value>) -> FacebookStep {
    if let Some(reason) = error_reason {
        if matches!(
            reason,
            "invalid-facebook-token" | "invalid-instance-url" | "integration-disabled"
        ) {
            return FacebookStep::RetryEnable;
        }
    }
    if let Some(result) = result {
        let failed = result.get("success").and_then(|value| value.as_bool()) == Some(false);
        let oauth = result.get("type").and_then(|value| value.as_str()) == Some("OAuthException");
        let has_url = result.get("url").is_some();
        if failed && (oauth || has_url) {
            let url = result
                .get("url")
                .and_then(|value| value.as_str())
                .filter(|url| !url.is_empty())
                .map(|url| url.to_string());
            return FacebookStep::Oauth { url };
        }
    }
    if let Some(reason) = error_reason {
        return FacebookStep::Failed {
            reason: reason.to_string(),
        };
    }
    FacebookStep::Success
}

pub fn subscribe_succeeded(result: &Value) -> bool {
    result.get("success").and_then(|value| value.as_bool()) == Some(true)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExternalNote {
    pub id: String,
    pub msg: String,
}

pub fn external_params(room_id: &str) -> Value {
    json!([room_id])
}

/// `findByRoomId(rid, { ts: 1 })`: that room, oldest `ts` first.
pub fn external_notes(docs: &[Value], room_id: &str) -> Vec<ExternalNote> {
    let mut rows: Vec<(i64, String, String)> = docs
        .iter()
        .filter(|doc| text(doc, "rid") == room_id)
        .map(|doc| {
            let id = text(doc, "_id");
            let ms = field_ms(doc.get("ts")).unwrap_or(0);
            (ms, id, text(doc, "msg"))
        })
        .collect();
    rows.sort_by(|left, right| left.0.cmp(&right.0).then(left.1.cmp(&right.1)));
    rows.into_iter()
        .map(|(_, id, msg)| ExternalNote { id, msg })
        .collect()
}

/// Composer banner. A closed livechat room (`open !== true`) is
/// `livechatNotSubscribed`, ahead of the read-only and archived lines.
pub fn composer_notice(kind: &str, open: Option<&Value>, archived: bool) -> &'static str {
    if kind == "l" && !sends_messages(open) {
        "This_conversation_is_already_closed"
    } else if archived {
        "Room_archived"
    } else {
        "room_is_read_only"
    }
}

/// `livechat:monitoring` / `livechat:visitors` date argument for today.
pub fn day_window(now: Now) -> Value {
    let today = Day::from_now(now);
    let next = add_days(today, 1);
    json!({
        "gte": range_iso(today.tuple(), now.offset_east),
        "lt": range_iso(next.tuple(), now.offset_east),
    })
}

pub fn monitor_params(now: Now) -> Value {
    json!([day_window(now)])
}

/// Hour buckets from local midnight until the current hour, exclusive.
pub fn hour_labels(now: Now, lang: &str) -> Vec<String> {
    let mut labels = Vec::new();
    for hour in 0..24 {
        if hour_diff(hour, now.minute_of_day) < 0 {
            labels.push(hour_span(hour, lang));
        }
    }
    labels
}

fn hour_diff(hour: u32, now_minute: u32) -> i32 {
    let delta = hour as i32 * 60 - now_minute as i32;
    if delta >= 0 {
        delta / 60
    } else {
        -((-delta) / 60)
    }
}

fn hour_span(hour: u32, lang: &str) -> String {
    format!(
        "{}-{}",
        hour_clock(hour, lang),
        hour_clock((hour + 1) % 24, lang)
    )
}

fn hour_clock(hour: u32, lang: &str) -> String {
    let h12 = match hour % 12 {
        0 => 12,
        other => other,
    };
    let pm = hour >= 12;
    if lang == "ja" {
        format!("{}{h12}", if pm { "午後" } else { "午前" })
    } else {
        format!("{h12}{}", if pm { "PM" } else { "AM" })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MonitorSnap {
    pub conversations: Vec<Metric>,
    pub visitors: Metric,
    pub chats: Vec<Metric>,
    pub statuses: Vec<Metric>,
    pub per_agent: Vec<(String, String, String)>,
    pub show_departments: bool,
    pub per_department: Vec<(String, String, String)>,
    pub timings: Vec<Metric>,
    pub reaction: Vec<Point>,
    pub duration: Vec<Point>,
}

/// The monitor charts after the publications are ready. Doughnut labels stay
/// the English words Chart.js is given (`Open`, `Queue`, …). Line series use
/// the i18n keys `drawLineChart` translates. Department rows appear once an
/// enabled department exists (`displayDepartmentChart`).
pub fn monitor_snapshot(
    chats: &[Value],
    agents: &[Value],
    departments: &[Value],
    visitors: usize,
    now: Now,
    lang: &str,
) -> MonitorSnap {
    let enabled: Vec<&Value> = departments
        .iter()
        .filter(|doc| doc.get("enabled").and_then(|value| value.as_bool()) == Some(true))
        .collect();
    let mut per_department = Vec::new();
    for dept in &enabled {
        let id = text(dept, "_id");
        let (open, closed) = open_closed(chats, |doc| text(doc, "departmentId") == id);
        per_department.push((text(dept, "name"), open.to_string(), closed.to_string()));
    }
    per_department.sort_by(|left, right| left.0.cmp(&right.0).then(left.1.cmp(&right.1)));

    let mut per_agent = Vec::new();
    for agent in agents {
        let username = text(agent, "username");
        if username.is_empty() {
            continue;
        }
        let (open, closed) = open_closed(chats, |doc| {
            doc.pointer("/servedBy/username")
                .and_then(|value| value.as_str())
                == Some(username.as_str())
        });
        per_agent.push((username, open.to_string(), closed.to_string()));
    }
    per_agent.sort_by(|left, right| left.0.cmp(&right.0));

    let labels = hour_labels(now, lang);
    let mut reaction = Vec::new();
    let mut duration = Vec::new();
    for (index, label) in labels.iter().enumerate() {
        let hour_docs: Vec<&Value> = chats
            .iter()
            .filter(|doc| hour_of(doc.get("ts"), now) == Some(index as u32))
            .collect();
        let timing = timings_chart(hour_docs.iter().copied());
        reaction.push(Point {
            label: label.clone(),
            value: format!(
                "{} · {} · {} · {}",
                num_text(timing.reaction_avg),
                num_text(timing.reaction_longest),
                num_text(timing.response_avg),
                num_text(timing.response_longest)
            ),
            share: 0,
        });
        duration.push(Point {
            label: label.clone(),
            value: format!(
                "{} · {}",
                num_text(timing.duration_avg),
                num_text(timing.duration_longest)
            ),
            share: 0,
        });
    }

    let counts = chat_counts(chats);
    let status = agent_status(agents);
    MonitorSnap {
        conversations: conversation_cards(chats),
        visitors: Metric {
            title: "Total_visitors".into(),
            value: visitors.to_string(),
        },
        chats: vec![
            Metric {
                title: "Open".into(),
                value: counts.0.to_string(),
            },
            Metric {
                title: "Queue".into(),
                value: counts.1.to_string(),
            },
            Metric {
                title: "Closed".into(),
                value: counts.2.to_string(),
            },
        ],
        statuses: vec![
            Metric {
                title: "Available".into(),
                value: status.available.to_string(),
            },
            Metric {
                title: "Away".into(),
                value: status.away.to_string(),
            },
            Metric {
                title: "Busy".into(),
                value: status.busy.to_string(),
            },
            Metric {
                title: "Offline".into(),
                value: status.offline.to_string(),
            },
        ],
        per_agent,
        show_departments: !enabled.is_empty(),
        per_department,
        timings: timings_overview(chats),
        reaction,
        duration,
    }
}

fn open_closed(docs: &[Value], pred: impl Fn(&Value) -> bool) -> (i64, i64) {
    let mut open = 0;
    let mut closed = 0;
    for doc in docs.iter().filter(|doc| pred(doc)) {
        if doc.get("open").and_then(|value| value.as_bool()) == Some(true) {
            open += 1;
        } else if doc.get("open").is_none() {
            closed += 1;
        }
    }
    (open, closed)
}

fn chat_counts(docs: &[Value]) -> (i64, i64, i64) {
    let mut open = 0;
    let mut queue = 0;
    let mut closed = 0;
    for doc in docs {
        let served = field_exists(doc.get("servedBy"));
        let duration = field_exists(doc.pointer("/metrics/chatDuration"));
        if !served {
            queue += 1;
        } else if duration {
            closed += 1;
        } else {
            open += 1;
        }
    }
    (open, queue, closed)
}

struct StatusCount {
    offline: i64,
    available: i64,
    away: i64,
    busy: i64,
}

fn agent_status(docs: &[Value]) -> StatusCount {
    let mut count = StatusCount {
        offline: 0,
        available: 0,
        away: 0,
        busy: 0,
    };
    for doc in docs {
        match text(doc, "status").as_str() {
            "offline" => count.offline += 1,
            "away" => count.away += 1,
            "busy" => count.busy += 1,
            "online" if text(doc, "statusLivechat") == "available" => count.available += 1,
            _ => count.offline += 1,
        }
    }
    count
}

fn conversation_cards(docs: &[Value]) -> Vec<Metric> {
    let mut messages = 0.0;
    for doc in docs {
        if let Some(value) = doc.get("msgs") {
            messages += as_f64(value);
        }
    }
    vec![
        Metric {
            title: "Total_conversations".into(),
            value: docs.len().to_string(),
        },
        Metric {
            title: "Total_messages".into(),
            value: num_text(messages),
        },
    ]
}

/// `getTimingsOverviewData`. The response title shows the reaction average
/// and the reaction title shows the response average.
pub fn timings_overview(docs: &[Value]) -> Vec<Metric> {
    let mut total = 0.0;
    let mut response = 0.0;
    let mut reaction = 0.0;
    for doc in docs {
        total += 1.0;
        if doc.pointer("/metrics/response").is_some() {
            response += doc
                .pointer("/metrics/response/avg")
                .map(as_f64)
                .unwrap_or(0.0);
            reaction += doc
                .pointer("/metrics/reaction/ft")
                .map(as_f64)
                .unwrap_or(0.0);
        }
    }
    if total == 0.0 {
        return vec![
            Metric {
                title: "Avg_response_time".into(),
                value: "-".into(),
            },
            Metric {
                title: "Avg_reaction_time".into(),
                value: "-".into(),
            },
        ];
    }
    vec![
        Metric {
            title: "Avg_response_time".into(),
            value: seconds_clock(fixed2(reaction / total)),
        },
        Metric {
            title: "Avg_reaction_time".into(),
            value: seconds_clock(fixed2(response / total)),
        },
    ]
}

struct TimingNums {
    reaction_avg: f64,
    reaction_longest: f64,
    response_avg: f64,
    response_longest: f64,
    duration_avg: f64,
    duration_longest: f64,
}

fn timings_chart<'a>(docs: impl Iterator<Item = &'a Value>) -> TimingNums {
    let docs: Vec<&Value> = docs.collect();
    let mut reaction_sum = 0.0_f64;
    let mut reaction_n = 0.0_f64;
    let mut reaction_long = 0.0_f64;
    let mut response_sum = 0.0_f64;
    let mut response_n = 0.0_f64;
    let mut response_long = 0.0_f64;
    let mut duration_sum = 0.0_f64;
    let mut duration_n = 0.0_f64;
    let mut duration_long = 0.0_f64;
    for doc in docs {
        if let Some(ft) = doc.pointer("/metrics/reaction/ft") {
            let value = as_f64(ft);
            reaction_sum += value;
            reaction_long = reaction_long.max(value);
            reaction_n += 1.0;
        }
        if doc.pointer("/metrics/response").is_some() {
            if let Some(avg) = doc.pointer("/metrics/response/avg") {
                response_sum += as_f64(avg);
                response_n += 1.0;
            }
            if let Some(ft) = doc.pointer("/metrics/response/ft") {
                response_long = response_long.max(as_f64(ft));
            }
        }
        if let Some(duration) = doc.pointer("/metrics/chatDuration") {
            let value = as_f64(duration);
            duration_sum += value;
            duration_long = duration_long.max(value);
            duration_n += 1.0;
        }
    }
    TimingNums {
        reaction_avg: if reaction_n == 0.0 {
            0.0
        } else {
            fixed2(reaction_sum / reaction_n)
        },
        reaction_longest: reaction_long,
        response_avg: if response_n == 0.0 {
            0.0
        } else {
            fixed2(response_sum / response_n)
        },
        response_longest: response_long,
        duration_avg: if duration_n == 0.0 {
            0.0
        } else {
            fixed2(duration_sum / duration_n)
        },
        duration_longest: duration_long,
    }
}

fn hour_of(ts: Option<&Value>, now: Now) -> Option<u32> {
    let ms = field_ms(ts)?;
    let utc_seconds = ms.div_euclid(1000);
    let local = utc_seconds + i64::from(now.offset_east) * 60;
    let day = local.div_euclid(86_400);
    let today = days_from_civil(now.year, now.month, now.day);
    if day != today {
        return None;
    }
    let minute = (local.rem_euclid(86_400) / 60) as u32;
    Some(minute / 60)
}

fn field_exists(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(_) => true,
    }
}

fn field_ms(value: Option<&Value>) -> Option<i64> {
    let iso = crate::ddp::ts_string(value);
    if iso.is_empty() {
        None
    } else {
        crate::ddp::iso_millis(&iso)
    }
}

fn find_id<'a>(docs: &'a [Value], id: &str) -> Option<&'a Value> {
    docs.iter()
        .find(|doc| doc.get("_id").and_then(|value| value.as_str()) == Some(id))
}

fn setting_string(doc: Option<&Value>) -> String {
    doc.and_then(|doc| doc.get("value"))
        .and_then(|value| value.as_str())
        .unwrap_or("")
        .to_string()
}

fn setting_truthy(doc: Option<&Value>) -> bool {
    match doc.and_then(|doc| doc.get("value")) {
        None | Some(Value::Null) => false,
        Some(Value::Bool(flag)) => *flag,
        Some(Value::Number(number)) => number.as_f64().is_some_and(|value| value != 0.0),
        Some(Value::String(text)) => !text.is_empty(),
        Some(Value::Array(_) | Value::Object(_)) => true,
    }
}

fn text(doc: &Value, key: &str) -> String {
    doc.get(key)
        .and_then(|value| value.as_str())
        .unwrap_or("")
        .to_string()
}

fn scalar(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Number(number)) => {
            if let Some(whole) = number.as_i64() {
                whole.to_string()
            } else if let Some(float) = number.as_f64() {
                num_text(float)
            } else {
                number.to_string()
            }
        }
        Some(Value::Bool(flag)) => flag.to_string(),
        _ => String::new(),
    }
}

impl Day {
    fn from_now(now: Now) -> Self {
        Self {
            year: now.year,
            month: now.month,
            day: now.day,
        }
    }

    fn from_tuple(date: (i32, u32, u32)) -> Self {
        Self {
            year: date.0,
            month: date.1,
            day: date.2,
        }
    }

    fn tuple(self) -> (i32, u32, u32) {
        (self.year, self.month, self.day)
    }
}

fn parse_l(text: &str, lang: &str) -> Option<Day> {
    let parts: Vec<&str> = text.trim().split('/').collect();
    if parts.len() != 3 {
        return None;
    }
    let nums: Vec<u32> = parts.iter().map(|part| part.parse().ok()).collect::<Option<_>>()?;
    let (year, month, day) = if lang == "ja" {
        (nums[0], nums[1], nums[2])
    } else {
        (nums[2], nums[0], nums[1])
    };
    if !(1..=12).contains(&month) {
        return None;
    }
    let year = i32::try_from(year).ok()?;
    if day == 0 || day > month_len(year, month) {
        return None;
    }
    Some(Day { year, month, day })
}

fn add_days(day: Day, delta: i32) -> Day {
    let next = days_from_civil(day.year, day.month, day.day) + i64::from(delta);
    civil_from_days(next)
}

fn add_months(day: Day, delta: i32) -> Day {
    let mut month = day.month as i32 + delta;
    let mut year = day.year;
    while month > 12 {
        month -= 12;
        year += 1;
    }
    while month < 1 {
        month += 12;
        year -= 1;
    }
    let month = month as u32;
    let len = month_len(year, month);
    Day {
        year,
        month,
        day: day.day.min(len),
    }
}

fn start_of_week(day: Day) -> Day {
    let wd = weekday_sun0(day);
    add_days(day, -(wd as i32))
}

fn end_of_week(day: Day) -> Day {
    add_days(start_of_week(day), 6)
}

fn start_of_month(day: Day) -> Day {
    Day {
        year: day.year,
        month: day.month,
        day: 1,
    }
}

fn end_of_month(day: Day) -> Day {
    Day {
        year: day.year,
        month: day.month,
        day: month_len(day.year, day.month),
    }
}

fn weekday_sun0(day: Day) -> u32 {
    let days = days_from_civil(day.year, day.month, day.day);
    (days + 4).rem_euclid(7) as u32
}

fn month_len(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap(year) => 29,
        2 => 28,
        _ => 30,
    }
}

fn leap(year: i32) -> bool {
    year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
}

fn days_from_civil(mut year: i32, month: u32, day: u32) -> i64 {
    if month <= 2 {
        year -= 1;
    }
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let yoe = (year - era * 400) as u64;
    let mp = if month > 2 { month - 3 } else { month + 9 };
    let doy = (153 * mp as u64 + 2) / 5 + u64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    i64::from(era) * 146_097 + doe as i64 - 719_468
}

fn civil_from_days(days: i64) -> Day {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i32 + era as i32 * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    Day {
        year,
        month: m as u32,
        day: d as u32,
    }
}

fn civil_hms(utc_seconds: i64) -> (i32, u32, u32, u32, u32, u32) {
    let day = utc_seconds.div_euclid(86_400);
    let sod = utc_seconds.rem_euclid(86_400) as u32;
    let date = civil_from_days(day);
    (
        date.year,
        date.month,
        date.day,
        sod / 3600,
        (sod % 3600) / 60,
        sod % 60,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn friday() -> Now {
        Now {
            year: 2026,
            month: 11,
            day: 27,
            minute_of_day: 15 * 60,
            offset_east: 0,
        }
    }

    #[test]
    fn this_week_is_sunday_through_saturday_and_the_server_gets_midnight() {
        assert_eq!(weekday_sun0(Day::from_now(friday())), 5);
        let range = default_range(friday());
        assert_eq!(range.value, "this-week");
        assert_eq!(range.from, (2026, 11, 22));
        assert_eq!(range.to, (2026, 11, 28));
        assert_eq!(format_range_day(range.from, "en"), "Nov 22 2026");
        assert_eq!(format_range_day(range.from, "ja"), "11月 22 2026");
        assert_eq!(
            range_iso(range.from, 0),
            "2026-11-22T00:00:00.000Z"
        );
        assert_eq!(
            range_iso(range.to, 9 * 60),
            "2026-11-27T15:00:00.000Z"
        );
        assert!(show_prev(&range.value));
        assert!(!show_next(&range.value));
        assert!(!show_next("today"));
        assert!(!show_next("this-month"));
        assert!(!show_prev("custom"));
        assert!(show_next("yesterday"));
        assert!(show_next("prev-week"));
    }

    #[test]
    fn presets_shift_and_a_future_start_is_rejected() {
        let now = friday();
        assert_eq!(preset_range("today", now).unwrap().value, "today");
        assert_eq!(preset_range("yesterday", now).unwrap().from, (2026, 11, 26));
        assert_eq!(preset_range("prev-week", now).unwrap().from, (2026, 11, 15));
        assert_eq!(preset_range("prev-week", now).unwrap().to, (2026, 11, 21));
        assert_eq!(preset_range("this-month", now).unwrap().from, (2026, 11, 1));
        assert_eq!(preset_range("this-month", now).unwrap().to, (2026, 11, 30));
        assert_eq!(preset_range("prev-month", now).unwrap().from, (2026, 10, 1));
        assert_eq!(preset_range("prev-month", now).unwrap().to, (2026, 10, 31));

        let yesterday = preset_range("yesterday", now).unwrap();
        let next = shift_range(&yesterday, 1, now).unwrap();
        assert_eq!(next.value, "today");
        assert_eq!(shift_range(&next, 1, now), Err(DateFault::Start));

        let week = default_range(now);
        assert_eq!(shift_range(&week, -1, now).unwrap().value, "prev-week");
        let month = preset_range("this-month", now).unwrap();
        let prev = shift_range(&month, -1, now).unwrap();
        assert_eq!(prev.value, "prev-month");
        assert_eq!(prev.to, (2026, 10, 31));
        let march = DateRange {
            value: "month".into(),
            from: (2026, 3, 1),
            to: (2026, 3, 31),
        };
        assert_eq!(shift_range(&march, -1, now).unwrap().to, (2026, 2, 28));

        let custom = DateRange {
            value: "custom".into(),
            from: (2026, 11, 1),
            to: (2026, 11, 20),
        };
        assert_eq!(shift_range(&custom, 1, now), Err(DateFault::Navigation));
        assert_eq!(DateFault::Navigation.title_key(), "Navigation_didnot_work");
        assert_eq!(
            DateFault::Start.message_key(),
            "Start_date_incorrect"
        );
    }

    #[test]
    fn custom_dates_use_locale_l_and_collapse_onto_a_preset() {
        let now = friday();
        let today = custom_range("11/27/2026", "11/27/2026", "en", now).unwrap();
        assert_eq!(today.value, "today");
        assert_eq!(format_l(today.from, "en"), "11/27/2026");
        assert_eq!(format_l(today.from, "ja"), "2026/11/27");
        let ja = custom_range("2026/11/26", "2026/11/26", "ja", now).unwrap();
        assert_eq!(ja.value, "yesterday");
        let span = custom_range("11/01/2026", "11/30/2026", "en", now).unwrap();
        assert_eq!(span.value, "custom");
        assert_eq!(
            custom_range("12/01/2026", "12/02/2026", "en", now),
            Err(DateFault::Start)
        );
        assert_eq!(
            custom_range("nope", "11/27/2026", "en", now),
            Err(DateFault::Custom)
        );
        assert_eq!(
            custom_range("02/31/2026", "03/01/2026", "en", now),
            Err(DateFault::Custom)
        );
    }

    #[test]
    fn analytics_calls_send_the_option_object_and_midnight_iso() {
        let range = default_range(friday());
        let group = group_by_value("conversations");
        let chart = chart_by_value(group, "avg-chat-duration");
        assert_eq!(chart.name, "Avg_chat_duration");
        let params = analytics_chart_params(&range, 0, chart);
        assert_eq!(params[0]["chartOptions"]["name"], "Avg_chat_duration");
        assert_eq!(params[0]["daterange"]["from"], "2026-11-22T00:00:00.000Z");
        assert_eq!(params[0]["daterange"]["to"], "2026-11-28T00:00:00.000Z");
        let overview = analytics_overview_params(&range, 0, group);
        assert_eq!(overview[0]["analyticsOptions"]["value"], "conversations");
        assert_eq!(overview[0]["analyticsOptions"]["chartOptions"][2]["value"], "total-messages");
        let productivity = group_by_value("productivity");
        assert_eq!(
            chart_by_value(productivity, "missing").value,
            "avg-first-response-time"
        );
        assert_eq!(analytics_agent_params(&range, 0, chart), params);
    }

    #[test]
    fn overview_chart_and_agent_tables_keep_the_server_shape() {
        let metrics = overview_metrics(&json!([
            {"title": "Total_conversations", "value": 4},
            {"title": "Total_messages", "value": 1.5}
        ]));
        assert_eq!(metrics[0].value, "4");
        assert_eq!(metrics[1].value, "1.5");
        assert!(overview_metrics(&Value::Null).is_empty());
        let (label, points) = chart_points(&json!({
            "chartLabel": "Total_conversations",
            "dataLabels": ["11/22", "11/23"],
            "dataPoints": [2, 4]
        }))
        .unwrap();
        assert_eq!(label, "Total_conversations");
        assert_eq!(points[0].share, 50);
        assert_eq!(points[1].share, 100);
        assert!(chart_points(&json!({"chartLabel": "x"})).is_none());
        let (heads, rows) = agent_table(&json!({
            "head": [{"name": "Agent"}, {"name": "Total_conversations"}],
            "data": [{"name": "ada", "value": 3}]
        }));
        assert_eq!(heads, ["Agent", "Total_conversations"]);
        assert_eq!(rows, [("ada".into(), "3".into())]);
    }

    #[test]
    fn clocks_pad_past_a_minute_and_keep_a_short_number() {
        assert_eq!(seconds_clock(5.0), "5");
        assert_eq!(seconds_clock(90.0), "01:30");
        assert_eq!(seconds_clock(3661.0), "01:01:01");
        assert_eq!(seconds_clock(90.4), "01:30");
        assert_eq!(seconds_clock(90.5), "01:31");
    }

    #[test]
    fn webhook_save_trims_and_the_test_button_follows_the_saved_url() {
        let docs = vec![
            json!({"_id": "Livechat_webhookUrl", "value": " https://example.test/hook "}),
            json!({"_id": "Livechat_secret_token", "value": "sekret"}),
            json!({"_id": "Livechat_webhook_on_close", "value": true}),
            json!({"_id": "Livechat_webhook_on_offline_msg", "value": false}),
            json!({"_id": "Livechat_webhook_on_visitor_message", "value": "1"}),
            json!({"_id": "Livechat_webhook_on_agent_message", "value": ""}),
        ];
        let form = webhook_from_docs(&docs);
        assert!(form.has_url);
        assert!(form.on_close);
        assert!(!form.on_offline);
        assert!(form.on_visitor);
        assert!(!form.on_agent);
        assert!(!test_disabled_saved(form.has_url, &form.url));
        assert!(test_disabled_saved(false, ""));
        assert!(test_disabled_saved(true, ""));
        assert!(test_disabled_edited(true, &form.url, "other"));
        assert!(!test_disabled_edited(true, &form.url, &form.url));
        assert!(!test_disabled_edited(true, "", ""));
        let params = webhook_save_params("  https://example.test/hook  ", " tok ", true, false, false, true);
        assert_eq!(params[0]["Livechat_webhookUrl"], "https://example.test/hook");
        assert_eq!(params[0]["Livechat_secret_token"], "tok");
        assert_eq!(params[0]["Livechat_webhook_on_agent_message"], true);
        assert_eq!(WEBHOOK_DOCS, "https://rocket.chat/docs/administrator-guides/livechat/#integrations");
    }

    #[test]
    fn facebook_oauth_retry_and_page_subscribe() {
        assert_eq!(facebook_state(&json!({"enabled": true, "hasToken": false})), (true, false));
        assert_eq!(facebook_state(&json!({})), (false, false));
        let pages = facebook_pages(&json!({"pages": [
            {"id": "p1", "name": "Shop", "subscribed": true},
            {"id": "p2", "name": "News"}
        ]}));
        assert!(pages[0].subscribed);
        assert!(!pages[1].subscribed);
        assert!(facebook_pages(&json!({})).is_empty());
        assert_eq!(facebook_params("list-pages", ""), json!([{"action": "list-pages"}]));
        assert_eq!(
            facebook_params("subscribe", "p1"),
            json!([{"action": "subscribe", "page": "p1"}])
        );
        assert_eq!(
            facebook_step(Some("invalid-facebook-token"), None),
            FacebookStep::RetryEnable
        );
        assert_eq!(
            facebook_step(Some("integration-disabled"), None),
            FacebookStep::RetryEnable
        );
        assert!(matches!(
            facebook_step(None, Some(&json!({"success": false, "url": "https://example.test/oauth"}))),
            FacebookStep::Oauth { url: Some(url) } if url == "https://example.test/oauth"
        ));
        assert!(matches!(
            facebook_step(None, Some(&json!({"success": false, "type": "OAuthException"}))),
            FacebookStep::Oauth { url: None }
        ));
        assert!(matches!(
            facebook_step(Some("nope"), None),
            FacebookStep::Failed { reason } if reason == "nope"
        ));
        assert_eq!(facebook_step(None, Some(&json!({"enabled": true}))), FacebookStep::Success);
        assert!(subscribe_succeeded(&json!({"success": true})));
        assert!(!subscribe_succeeded(&json!({"success": false})));
        assert!(!subscribe_succeeded(&Value::Null));
    }

    #[test]
    fn a_closed_livechat_room_uses_the_not_subscribed_line() {
        assert_eq!(
            composer_notice("l", Some(&json!(false)), false),
            "This_conversation_is_already_closed"
        );
        assert_eq!(
            composer_notice("l", None, true),
            "This_conversation_is_already_closed"
        );
        assert_eq!(
            composer_notice("l", Some(&json!(true)), false),
            "room_is_read_only"
        );
        assert_eq!(composer_notice("c", None, true), "Room_archived");
        assert_eq!(composer_notice("c", None, false), "room_is_read_only");
    }

    #[test]
    fn external_notes_are_oldest_first_for_that_room() {
        let docs = vec![
            json!({"_id": "b", "rid": "room", "msg": "second", "ts": "2026-11-27T15:00:00.000Z"}),
            json!({"_id": "a", "rid": "room", "msg": "first", "ts": {"$date": 1_700_000_000_000_i64}}),
            json!({"_id": "c", "rid": "other", "msg": "nope", "ts": "2026-11-27T12:00:00.000Z"}),
        ];
        let notes = external_notes(&docs, "room");
        assert_eq!(notes[0].id, "a");
        assert_eq!(notes[1].msg, "second");
        assert_eq!(external_params("room"), json!(["room"]));
    }

    #[test]
    fn the_monitor_counts_chats_agents_and_swaps_the_timing_titles() {
        let now = friday();
        assert_eq!(day_window(now)["gte"], "2026-11-27T00:00:00.000Z");
        assert_eq!(day_window(now)["lt"], "2026-11-28T00:00:00.000Z");
        assert_eq!(monitor_params(now)[0]["gte"], day_window(now)["gte"]);
        let labels = hour_labels(now, "en");
        assert_eq!(labels.first().map(String::as_str), Some("12AM-1AM"));
        assert_eq!(labels.last().map(String::as_str), Some("2PM-3PM"));
        assert_eq!(labels.len(), 15);
        assert_eq!(hour_labels(Now { minute_of_day: 30, ..now }, "en").len(), 0);
        assert_eq!(hour_span(0, "ja"), "午前12-午前1");

        let chats = vec![
            json!({
                "_id": "open",
                "msgs": 4,
                "open": true,
                "servedBy": {"username": "ada"},
                "departmentId": "sales",
                "ts": "2026-11-27T14:10:00.000Z",
                "metrics": {"reaction": {"ft": 90}, "response": {"avg": 30, "ft": 40}}
            }),
            json!({
                "_id": "closed",
                "servedBy": {"username": "ada"},
                "departmentId": "sales",
                "metrics": {"chatDuration": 120}
            }),
            json!({"_id": "queue"}),
        ];
        let agents = vec![
            json!({"username": "ada", "status": "online", "statusLivechat": "available"}),
            json!({"username": "bea", "status": "away"}),
            json!({"username": "", "status": "offline"}),
        ];
        let departments = vec![
            json!({"_id": "sales", "name": "Sales", "enabled": true}),
            json!({"_id": "old", "name": "Old", "enabled": false}),
        ];
        let snap = monitor_snapshot(&chats, &agents, &departments, 3, now, "en");
        assert_eq!(snap.conversations[0].value, "3");
        assert_eq!(snap.conversations[1].value, "4");
        assert_eq!(snap.visitors.value, "3");
        assert_eq!(snap.chats[0].value, "1");
        assert_eq!(snap.chats[1].title, "Queue");
        assert_eq!(snap.chats[1].value, "1");
        assert_eq!(snap.chats[2].value, "1");
        assert_eq!(snap.statuses[0].value, "1");
        assert_eq!(snap.statuses[1].value, "1");
        assert_eq!(snap.statuses[3].value, "1");
        assert_eq!(snap.per_agent.len(), 2);
        assert_eq!(snap.per_agent[0].0, "ada");
        assert_eq!(snap.per_agent[0].1, "1");
        assert_eq!(snap.per_agent[0].2, "1");
        assert!(snap.show_departments);
        assert_eq!(snap.per_department.len(), 1);
        assert_eq!(snap.per_department[0].0, "Sales");
        assert_eq!(snap.timings[0].title, "Avg_response_time");
        assert_eq!(snap.timings[0].value, "30");
        assert_eq!(snap.timings[1].title, "Avg_reaction_time");
        assert_eq!(snap.timings[1].value, "10");
        assert!(snap.reaction.iter().any(|point| point.label == "2PM-3PM" && point.value.starts_with("90")));
        assert!(timings_overview(&[]).iter().all(|metric| metric.value == "-"));
        let quiet = monitor_snapshot(&[], &[], &[], 0, now, "en");
        assert!(!quiet.show_departments);
    }
}
