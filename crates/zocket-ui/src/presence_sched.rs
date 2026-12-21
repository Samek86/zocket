//! Presence status schedule (Zocket.Chat-only): pick the status to show
//! now and the status to switch to at an exact date/time, e.g. busy
//! until 18:00, then back to online. One plan at a time, persisted in
//! `presence-schedule.json` in the config directory, applied by the
//! 5-second schedule tick while the app runs.
//!
//! Overdue handling differs from scheduled sends on purpose: a status
//! is state, not a message, so a plan that came due while the app was
//! off (or logged out) is applied once at the next login/tick with a
//! notice, then cleared — never left dangling as "missed".

use serde_json::{json, Value};

pub const STATUSES: [&str; 4] = ["online", "away", "busy", "offline"];

pub fn valid(status: &str) -> bool {
    STATUSES.contains(&status)
}

pub fn label(status: &str) -> &'static str {
    match status {
        "online" => "オンライン",
        "away" => "離席中",
        "busy" => "取り込み中",
        "offline" => "オフライン（非表示）",
        _ => "オンライン",
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    /// Status applied immediately when the plan is registered.
    pub now_status: String,
    /// Status applied at `due`.
    pub target_status: String,
    /// Unix seconds, local wall time chosen by the user.
    pub due: i64,
}

pub fn parse(text: &str) -> Option<Plan> {
    let value: Value = serde_json::from_str(text).ok()?;
    let plan = Plan {
        now_status: value.get("nowStatus")?.as_str()?.to_string(),
        target_status: value.get("targetStatus")?.as_str()?.to_string(),
        due: value.get("due")?.as_i64()?,
    };
    (valid(&plan.now_status) && valid(&plan.target_status)).then_some(plan)
}

pub fn load() -> Option<Plan> {
    let path = crate::hosts::config_dir().join("presence-schedule.json");
    parse(&std::fs::read_to_string(path).ok()?)
}

pub fn save(plan: Option<&Plan>) {
    let dir = crate::hosts::config_dir();
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("presence-schedule.json");
    match plan {
        Some(plan) => {
            let body = json!({
                "nowStatus": plan.now_status,
                "targetStatus": plan.target_status,
                "due": plan.due,
            });
            let _ = std::fs::write(path, body.to_string());
        }
        None => {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// A plan is due at its exact minute; `overdue_by` distinguishes a plan
/// that fired on time while running from one caught up after the app
/// was off or logged out (more than one tick late).
pub fn due_state(plan: &Plan, now: i64) -> Option<i64> {
    (plan.due <= now).then_some(now - plan.due)
}

#[cfg(test)]
mod tests {
    use super::{due_state, label, parse, valid, Plan};

    #[test]
    fn plan_round_trip_and_validation() {
        let plan = parse(
            r#"{"nowStatus":"busy","targetStatus":"online","due":1893456000}"#,
        )
        .unwrap();
        assert_eq!(plan.now_status, "busy");
        assert_eq!(plan.target_status, "online");
        assert_eq!(plan.due, 1893456000);
        assert!(parse(r#"{"nowStatus":"nope","targetStatus":"online","due":1}"#).is_none());
        assert!(parse("not json").is_none());
        assert!(valid("away") && !valid(""));
        assert_eq!(label("busy"), "取り込み中");
    }

    #[test]
    fn due_state_reports_overdue_seconds() {
        let plan = Plan {
            now_status: "busy".into(),
            target_status: "online".into(),
            due: 1000,
        };
        assert_eq!(due_state(&plan, 999), None);
        assert_eq!(due_state(&plan, 1000), Some(0));
        assert_eq!(due_state(&plan, 4600), Some(3600));
    }
}
