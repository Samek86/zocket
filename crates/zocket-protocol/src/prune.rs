//! Prune (`cleanHistory`) and mail (`mailMessagesInstructions`) as 0.74.3
//! does them from the room header.
//!
//! Prune (`packages/rocketchat-ui-clean-history`) calls DDP `cleanRoomHistory`
//! in pages of 2000. "Newer than" is `oldest`, "Older than" is `latest`.
//! Empty dates are `0001-01-01T00:00:00Z` and `9999-12-31T23:59:59Z`. The
//! clock is local, with `Date.getTimezoneOffset` written into the ISO string.
//! Inclusive starts unchecked. There is no discussions filter in 0.74.3.
//!
//! Mail (`packages/rocketchat-channel-settings-mail-messages`) calls DDP
//! `mailMessages` with usernames, a comma-joined email string (`Array.toString`),
//! the subject, the language, and the selected message ids.

use std::sync::OnceLock;

use regex::Regex;
use serde_json::{json, Value};

use crate::ddp::{iso_millis, millis_iso};
use crate::{Error, Session};

/// `limit` in `cleanHistory.js` (`purgeWorker`).
pub const PRUNE_LIMIT: i64 = 2000;

/// `new Date('0001-01-01T00:00:00Z').getTime()`.
pub const OLDEST_MS: i64 = -62_135_596_800_000;

/// `new Date('9999-12-31T23:59:59Z').getTime()`.
pub const LATEST_MS: i64 = 253_402_300_799_000;

/// What the prune form is holding. Text is the field value, not rewritten.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PruneFields {
    pub newer_date: String,
    pub newer_time: String,
    pub older_date: String,
    pub older_time: String,
    pub users: Vec<String>,
    pub inclusive: bool,
    pub exclude_pinned: bool,
    pub files_only: bool,
}

/// One `cleanRoomHistory` argument object, already resolved to EJSON dates.
#[derive(Debug, Clone, PartialEq)]
pub struct CleanCall {
    pub oldest: Value,
    pub latest: Value,
    pub inclusive: bool,
    pub exclude_pinned: bool,
    pub files_only: bool,
    pub from_users: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PruneSpan {
    /// Neither date is filled in.
    All,
    /// Only "Newer than".
    After,
    /// Only "Older than".
    Before,
    /// Both dates are filled in.
    Between,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PruneError {
    InvalidDate,
    NewerExceedsOlder,
}

/// A date field: blank, unparsable, or an instant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Clock {
    Empty,
    Invalid,
    At(i64),
}

#[derive(Debug, Clone, PartialEq)]
pub struct PrunePlan {
    pub call: Option<CleanCall>,
    pub error: Option<PruneError>,
    pub span: PruneSpan,
    /// "Newer than", for the warning. Empty when that field is blank.
    pub newer: Clock,
    /// "Older than", for the warning.
    pub older: Clock,
}

/// `moment(date).format('L LT')` for `en` and `ja` at moment 2.22.
pub fn moment_llt(lang: &str, utc_ms: i64, js_offset_minutes: i32) -> String {
    let local_ms = utc_ms - i64::from(js_offset_minutes) * 60_000;
    let iso = millis_iso(local_ms);
    let year = &iso[0..4];
    let month = &iso[5..7];
    let day = &iso[8..10];
    let hour: u32 = iso[11..13].parse().unwrap_or(0);
    let minute = &iso[14..16];
    if lang == "ja" {
        format!("{year}/{month}/{day} {hour:02}:{minute}")
    } else {
        let pm = hour >= 12;
        let hour12 = match hour % 12 {
            0 => 12,
            hour => hour,
        };
        format!(
            "{month}/{day}/{year} {hour12}:{minute} {}",
            if pm { "PM" } else { "AM" }
        )
    }
}

/// `Date.getTimezoneOffset` written the way `getTimeZoneOffset` does.
/// Zero is `-00:00`.
pub fn js_offset_suffix(offset_minutes: i32) -> String {
    let sign = if offset_minutes < 0 { '+' } else { '-' };
    let abs = offset_minutes.unsigned_abs();
    format!("{sign}{:02}:{:02}", abs / 60, abs % 60)
}

/// `filterNames` in `cleanHistory.js` and `mailMessagesInstructions.js`.
///
/// Lowercase, drop spaces, keep characters that match `UTF8_Names_Validation`.
/// The field text is not rewritten, so an IME preedit stays in the widget.
pub fn filter_username(raw: &str, validation: &str) -> String {
    crate::channel_name(raw, false, validation).value
}

/// Resolve the form the way the `Tracker.autorun` and the confirm callback do.
/// `js_offset_minutes` is `Date.getTimezoneOffset()` (minutes west of UTC).
pub fn resolve_prune(fields: &PruneFields, js_offset_minutes: i32) -> PrunePlan {
    let newer = field_clock(&fields.newer_date, &fields.newer_time, js_offset_minutes);
    let older = field_clock(&fields.older_date, &fields.older_time, js_offset_minutes);
    let span = match (
        fields.newer_date.trim().is_empty(),
        fields.older_date.trim().is_empty(),
    ) {
        (true, true) => PruneSpan::All,
        (false, true) => PruneSpan::After,
        (true, false) => PruneSpan::Before,
        (false, false) => PruneSpan::Between,
    };
    let oldest_ms = match newer {
        Clock::Empty => Some(OLDEST_MS),
        Clock::At(ms) => Some(ms),
        Clock::Invalid => None,
    };
    let latest_ms = match older {
        Clock::Empty => Some(LATEST_MS),
        Clock::At(ms) => Some(ms),
        Clock::Invalid => None,
    };
    let error = if oldest_ms.is_none() || latest_ms.is_none() {
        Some(PruneError::InvalidDate)
    } else if oldest_ms.unwrap_or(0) > latest_ms.unwrap_or(0) {
        Some(PruneError::NewerExceedsOlder)
    } else {
        None
    };
    let call = match (error, oldest_ms, latest_ms) {
        (None, Some(oldest), Some(latest)) => Some(CleanCall {
            oldest: ejson_date(oldest),
            latest: ejson_date(latest),
            inclusive: fields.inclusive,
            exclude_pinned: fields.exclude_pinned,
            files_only: fields.files_only,
            from_users: fields.users.clone(),
        }),
        _ => None,
    };
    PrunePlan {
        call,
        error,
        span,
        newer,
        older,
    }
}

/// DDP params of one `cleanRoomHistory` call. Dates are EJSON `{$date}`.
pub fn clean_room_history_params(room_id: &str, call: &CleanCall) -> Value {
    json!([{
        "roomId": room_id,
        "latest": call.latest,
        "oldest": call.oldest,
        "inclusive": call.inclusive,
        "limit": PRUNE_LIMIT,
        "excludePinned": call.exclude_pinned,
        "filesOnly": call.files_only,
        "fromUsers": call.from_users,
    }])
}

/// Count returned by `cleanRoomHistory` (a number).
pub fn removed_count(value: &Value) -> i64 {
    if let Some(count) = value.as_i64() {
        return count;
    }
    if let Some(count) = value.as_u64() {
        return i64::try_from(count).unwrap_or(i64::MAX);
    }
    if let Some(count) = value.as_f64() {
        if count.is_finite() && count >= 0.0 {
            return count as i64;
        }
    }
    0
}

/// Run the `do/while (result === 2000)` loop. `invoke` receives one call's params.
pub fn drive_prune(
    room_id: &str,
    call: &CleanCall,
    mut invoke: impl FnMut(Value) -> Result<i64, Error>,
) -> Result<i64, Error> {
    let mut total = 0i64;
    loop {
        let removed = invoke(clean_room_history_params(room_id, call))?;
        total = total.saturating_add(removed);
        if removed != PRUNE_LIMIT {
            break;
        }
    }
    Ok(total)
}

/// DDP `cleanRoomHistory` until a page comes back shorter than 2000.
pub fn run_clean_room_history(
    session: &impl Session,
    room_id: &str,
    call: &CleanCall,
) -> Result<i64, Error> {
    drive_prune(room_id, call, |params| {
        let value = session.call("cleanRoomHistory", params)?;
        Ok(removed_count(&value))
    })
}

/// `isEmail` from `packages/rocketchat-utils/lib/isEmail.js` (valid.js).
pub fn is_email(value: &str) -> bool {
    email_regex().is_match(value)
}

/// `Meteor.user().username` then the selected usernames, the mail autocomplete filter.
pub fn mail_exceptions(me: &str, selected: &[String]) -> Vec<String> {
    let mut names = Vec::with_capacity(selected.len() + 1);
    if !me.is_empty() {
        names.push(me.to_string());
    }
    names.extend(selected.iter().cloned());
    names
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MailBlock {
    MissingTo,
    InvalidEmail(String),
    NoMessages,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MailDraft {
    pub room_id: String,
    pub to_users: Vec<String>,
    pub to_emails: String,
    pub subject: String,
    pub messages: Vec<String>,
    pub language: String,
}

/// What Send decided, including a pending address that was accepted first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MailPrep {
    pub emails: Vec<String>,
    /// The address field was a valid email and should be cleared.
    pub clear_pending: bool,
    pub outcome: Result<MailDraft, MailBlock>,
}

pub struct MailInput<'a> {
    pub room_id: &'a str,
    pub users: &'a [String],
    pub emails: &'a [String],
    pub pending: &'a str,
    pub messages: &'a [String],
    pub subject: &'a str,
    pub language: &'a str,
}

/// The Send click in `mailMessagesInstructions.js`, in the same order.
pub fn prepare_mail(input: &MailInput<'_>) -> MailPrep {
    let pending_blank = input.pending.trim().is_empty();
    if input.users.is_empty() && input.emails.is_empty() && pending_blank {
        return MailPrep {
            emails: input.emails.to_vec(),
            clear_pending: false,
            outcome: Err(MailBlock::MissingTo),
        };
    }
    let mut emails = input.emails.to_vec();
    let mut clear_pending = false;
    if !input.pending.is_empty() {
        if is_email(input.pending) {
            emails.push(input.pending.to_string());
            clear_pending = true;
        } else {
            return MailPrep {
                emails,
                clear_pending: false,
                outcome: Err(MailBlock::InvalidEmail(input.pending.to_string())),
            };
        }
    }
    if input.messages.is_empty() {
        return MailPrep {
            emails,
            clear_pending,
            outcome: Err(MailBlock::NoMessages),
        };
    }
    MailPrep {
        emails: emails.clone(),
        clear_pending,
        outcome: Ok(MailDraft {
            room_id: input.room_id.to_string(),
            to_users: input.users.to_vec(),
            to_emails: emails.join(","),
            subject: input.subject.to_string(),
            messages: input.messages.to_vec(),
            language: input.language.to_string(),
        }),
    }
}

/// DDP params of `mailMessages`: one object.
pub fn mail_messages_params(draft: &MailDraft) -> Value {
    json!([{
        "rid": draft.room_id,
        "to_users": draft.to_users,
        "to_emails": draft.to_emails,
        "subject": draft.subject,
        "messages": draft.messages,
        "language": draft.language,
    }])
}

/// DDP `mailMessages`.
pub fn send_mail(session: &impl Session, draft: &MailDraft) -> Result<Value, Error> {
    session.call("mailMessages", mail_messages_params(draft))
}

fn ejson_date(ms: i64) -> Value {
    json!({ "$date": ms })
}

fn field_clock(date: &str, time: &str, js_offset_minutes: i32) -> Clock {
    let date = date.trim();
    if date.is_empty() {
        return Clock::Empty;
    }
    match local_millis(date, time.trim(), js_offset_minutes) {
        Some(ms) => Clock::At(ms),
        None => Clock::Invalid,
    }
}

/// `new Date(`${date}T${time || '00:00'}:00${offset}`)`, including Feb 31 overflow.
fn local_millis(date: &str, time: &str, js_offset_minutes: i32) -> Option<i64> {
    if date.len() != 10
        || date.as_bytes().get(4) != Some(&b'-')
        || date.as_bytes().get(7) != Some(&b'-')
    {
        return None;
    }
    let year: i32 = date[0..4].parse().ok()?;
    let month: u32 = date[5..7].parse().ok()?;
    let day: u32 = date[8..10].parse().ok()?;
    let (hour, minute) = if time.is_empty() {
        (0u32, 0u32)
    } else {
        parse_hh_mm(time)?
    };
    if !(1..=12).contains(&month) || day == 0 || day > 31 {
        return None;
    }
    let suffix = js_offset_suffix(js_offset_minutes);
    let first = format!("{year:04}-{month:02}-01T{hour:02}:{minute:02}:00{suffix}");
    let base = iso_millis(&first)?;
    Some(base + i64::from(day - 1) * 86_400_000)
}

fn parse_hh_mm(time: &str) -> Option<(u32, u32)> {
    if time.len() != 5 || time.as_bytes().get(2) != Some(&b':') {
        return None;
    }
    let hour: u32 = time[0..2].parse().ok()?;
    let minute: u32 = time[3..5].parse().ok()?;
    (hour <= 23 && minute <= 59).then_some((hour, minute))
}

fn email_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        let qtext = r"[^\x0d\x22\x5c]";
        let dtext = r"[^\x0d\x5b-\x5d]";
        let atom = r"[^\x00-\x20\x22\x28\x29\x2c\x2e\x3a-\x3c\x3e\x40\x5b-\x5d]+";
        let quoted_pair = r"\x5c[\x00-\x7f]";
        let domain_literal = format!(r"\x5b(?:{dtext}|{quoted_pair})*\x5d");
        let quoted = format!(r"\x22(?:{qtext}|{quoted_pair})*\x22");
        let sub = format!(r"(?:{atom}|{domain_literal})");
        let word = format!(r"(?:{atom}|{quoted})");
        let domain = format!(r"{sub}(?:\x2e{sub})*");
        let local = format!(r"{word}(?:\x2e{word})*");
        let pattern = format!(r"^{local}\x40{domain}$");
        Regex::new(&pattern).expect("isEmail")
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ddp::method_call;

    fn blank() -> PruneFields {
        PruneFields {
            newer_date: String::new(),
            newer_time: String::new(),
            older_date: String::new(),
            older_time: String::new(),
            users: Vec::new(),
            inclusive: false,
            exclude_pinned: false,
            files_only: false,
        }
    }

    /// Japan. `getTimezoneOffset()` is -540.
    const JP: i32 = -540;

    #[test]
    fn sentinels_match_the_0743_date_parse() {
        assert_eq!(iso_millis("0001-01-01T00:00:00Z"), Some(OLDEST_MS));
        assert_eq!(iso_millis("9999-12-31T23:59:59Z"), Some(LATEST_MS));
        assert_eq!(js_offset_suffix(JP), "+09:00");
        assert_eq!(js_offset_suffix(300), "-05:00");
        assert_eq!(js_offset_suffix(0), "-00:00");
    }

    #[test]
    fn empty_prune_sends_the_full_range_and_unchecked_flags() {
        let plan = resolve_prune(&blank(), JP);
        assert_eq!(plan.error, None);
        assert_eq!(plan.span, PruneSpan::All);
        let call = plan.call.unwrap();
        assert!(!call.inclusive);
        assert!(!call.exclude_pinned);
        assert!(!call.files_only);
        assert!(call.from_users.is_empty());
        let frame = method_call(
            "1",
            "cleanRoomHistory",
            clean_room_history_params("ROOM", &call),
        );
        assert_eq!(
            serde_json::to_string(&frame).unwrap(),
            r#"{"id":"1","method":"cleanRoomHistory","msg":"method","params":[{"excludePinned":false,"filesOnly":false,"fromUsers":[],"inclusive":false,"latest":{"$date":253402300799000},"limit":2000,"oldest":{"$date":-62135596800000},"roomId":"ROOM"}]}"#
        );
        assert!(!serde_json::to_string(&frame).unwrap().contains("iscussion"));
    }

    #[test]
    fn local_range_users_and_flags_match_purge_worker() {
        let mut fields = blank();
        fields.newer_date = "2019-03-15".into();
        fields.newer_time = "14:30".into();
        fields.older_date = "2019-03-16".into();
        fields.older_time = String::new();
        fields.users = vec!["alice".into(), "bob".into()];
        fields.inclusive = true;
        fields.exclude_pinned = true;
        fields.files_only = true;
        let plan = resolve_prune(&fields, JP);
        assert_eq!(plan.span, PruneSpan::Between);
        assert_eq!(plan.error, None);
        assert_eq!(
            moment_llt("en", 1_552_627_800_000, JP),
            "03/15/2019 2:30 PM"
        );
        assert_eq!(moment_llt("ja", 1_552_627_800_000, JP), "2019/03/15 14:30");
        let call = plan.call.unwrap();
        assert_eq!(call.oldest["$date"], 1_552_627_800_000_i64);
        // 2019-03-16 00:00 +09:00.
        assert_eq!(call.latest["$date"], 1_552_662_000_000_i64);
        let frame = method_call(
            "2",
            "cleanRoomHistory",
            clean_room_history_params("ROOM", &call),
        );
        assert_eq!(
            serde_json::to_string(&frame).unwrap(),
            r#"{"id":"2","method":"cleanRoomHistory","msg":"method","params":[{"excludePinned":true,"filesOnly":true,"fromUsers":["alice","bob"],"inclusive":true,"latest":{"$date":1552662000000},"limit":2000,"oldest":{"$date":1552627800000},"roomId":"ROOM"}]}"#
        );
    }

    #[test]
    fn february_31_overflows_like_date_parse_and_a_backwards_range_is_rejected() {
        let mut fields = blank();
        fields.newer_date = "2019-02-31".into();
        let plan = resolve_prune(&fields, JP);
        assert_eq!(plan.newer, Clock::At(1_551_538_800_000));
        assert_eq!(
            moment_llt("en", 1_551_538_800_000, JP),
            "03/03/2019 12:00 AM"
        );
        assert_eq!(moment_llt("ja", 1_551_538_800_000, JP), "2019/03/03 00:00");

        fields.newer_date = "2019-04-02".into();
        fields.older_date = "2019-04-01".into();
        let plan = resolve_prune(&fields, JP);
        assert_eq!(plan.error, Some(PruneError::NewerExceedsOlder));
        assert!(plan.call.is_none());
        assert_eq!(plan.span, PruneSpan::Between);

        fields.older_date.clear();
        fields.newer_time = "99:99".into();
        let plan = resolve_prune(&fields, JP);
        assert_eq!(plan.error, Some(PruneError::InvalidDate));
        assert_eq!(plan.newer, Clock::Invalid);
        assert_eq!(plan.span, PruneSpan::After);
    }

    #[test]
    fn a_full_page_is_asked_again_with_the_same_payload() {
        let plan = resolve_prune(&blank(), JP);
        let call = plan.call.unwrap();
        let mut seen = Vec::new();
        let total = drive_prune("ROOM", &call, |params| {
            seen.push(params);
            Ok(if seen.len() < 3 { PRUNE_LIMIT } else { 5 })
        })
        .unwrap();
        assert_eq!(total, 4005);
        assert_eq!(seen.len(), 3);
        assert_eq!(seen[0], seen[1]);
        assert_eq!(seen[0], seen[2]);
        assert_eq!(removed_count(&json!(2000.0)), 2000);
    }

    #[test]
    fn username_filter_keeps_the_validation_class_and_leaves_ime_to_the_field() {
        let rule = "[0-9a-zA-Z-_.]+";
        assert_eq!(filter_username("Al Ice!", rule), "alice");
        assert_eq!(filter_username("bob.smith", rule), "bob.smith");
        assert_eq!(filter_username("アリス", rule), "");
    }

    #[test]
    fn mail_send_matches_the_0743_checks_and_payload() {
        assert!(is_email("a@b.co"));
        assert!(is_email("first.last@x.io"));
        assert!(is_email("a@b"));
        assert!(!is_email("not-an-email"));
        assert!(!is_email("a@b.co "));
        assert!(!is_email(""));

        let missing = prepare_mail(&MailInput {
            room_id: "ROOM",
            users: &[],
            emails: &[],
            pending: "  ",
            messages: &["m1".into()],
            subject: "Hi",
            language: "ja",
        });
        assert_eq!(missing.outcome, Err(MailBlock::MissingTo));

        let bad = prepare_mail(&MailInput {
            room_id: "ROOM",
            users: &[],
            emails: &[],
            pending: "nope",
            messages: &["m1".into()],
            subject: "Hi",
            language: "ja",
        });
        assert_eq!(bad.outcome, Err(MailBlock::InvalidEmail("nope".into())));
        assert!(!bad.clear_pending);

        let none = prepare_mail(&MailInput {
            room_id: "ROOM",
            users: &["alice".into()],
            emails: &[],
            pending: "c@d.co",
            messages: &[],
            subject: "Hi",
            language: "en",
        });
        assert_eq!(none.outcome, Err(MailBlock::NoMessages));
        assert!(none.clear_pending);
        assert_eq!(none.emails, vec!["c@d.co".to_string()]);

        let ready = prepare_mail(&MailInput {
            room_id: "ROOM",
            users: &["alice".into()],
            emails: &["a@b.co".into()],
            pending: "c@d.co",
            messages: &["m1".into(), "m2".into()],
            subject: "Hello",
            language: "ja",
        });
        let draft = ready.outcome.unwrap();
        assert_eq!(draft.to_emails, "a@b.co,c@d.co");
        let frame = method_call("4", "mailMessages", mail_messages_params(&draft));
        assert_eq!(
            serde_json::to_string(&frame).unwrap(),
            r#"{"id":"4","method":"mailMessages","msg":"method","params":[{"language":"ja","messages":["m1","m2"],"rid":"ROOM","subject":"Hello","to_emails":"a@b.co,c@d.co","to_users":["alice"]}]}"#
        );
        assert_eq!(
            mail_exceptions("me", &["alice".into()]),
            vec!["me".to_string(), "alice".to_string()]
        );
    }
}
