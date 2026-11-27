//! The members flex tab (`membersList.js` / `membersList.html`).
//!
//! `getUsersOfRoom` already applied the online filter. This module does the
//! rest of `roomUsers`: the case-insensitive regex, the ignored label, the
//! UTC offset from `RoomManager.onlineUsers`, the name sort, online users
//! first, and the 100-row window.

use std::collections::{HashMap, HashSet};

use regex::RegexBuilder;
use serde_json::Value;

use crate::presence::presence_status;

/// `usersLimit` starts at 100. Show more adds another 100.
pub const MEMBER_PAGE: usize = 100;

/// One row after the 0.74.3 sort and window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListedMember {
    pub id: String,
    pub username: String,
    /// Real name when `UI_Use_Real_Name` is on and the user has one.
    pub display: String,
    pub status: String,
    /// `subscription.ignored` contains this user's id.
    pub ignored: bool,
    /// `(UTC +9)` when the person is online and the offset differs. Empty otherwise.
    pub offset: String,
}

/// The counter and the window. `online` is counted before the limit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemberPage {
    pub rows: Vec<ListedMember>,
    pub showing: usize,
    pub online: usize,
    pub has_more: bool,
}

/// `members-list` `condition` in `defaultTabBars.js`. A broadcast room hides
/// the button unless `view-broadcast-member-list` is granted. The package
/// default roles are admin, owner, and moderator.
pub fn show_members_list(broadcast: bool, global: bool, room_roles: &[String]) -> bool {
    if !broadcast {
        return true;
    }
    global || granted_role(room_roles)
}

fn granted_role(room_roles: &[String]) -> bool {
    room_roles
        .iter()
        .any(|role| matches!(role.as_str(), "admin" | "owner" | "moderator"))
}

/// `click .rc-member-list__user` with `UI_Click_Direct_Message`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemberClick {
    /// The setting is on: `createDirectMessage`, then open that room.
    Direct,
    /// The setting is off: `openProfileTab`.
    Profile,
}

pub fn member_click(click_direct: bool) -> MemberClick {
    if click_direct {
        MemberClick::Direct
    } else {
        MemberClick::Profile
    }
}

/// A Meteor method error is client-safe, so the click falls back to the
/// profile. A dropped socket or a timed-out call is `handleError` instead.
pub fn direct_error_opens_profile(message: &str) -> bool {
    let lower = message.to_ascii_lowercase();
    !lower.contains("timed out") && !lower.contains("ddp closed") && !lower.contains("websocket")
}

/// Inputs for [`member_page`]. `records` are the `getUsersOfRoom` rows.
#[derive(Clone, Copy)]
pub struct MemberQuery<'a> {
    pub records: &'a [Value],
    pub filter: &'a str,
    pub real_names: bool,
    pub presence: &'a HashMap<String, String>,
    pub offsets: &'a HashMap<String, f64>,
    pub viewer_offset: Option<f64>,
    pub ignored: &'a HashSet<String>,
    pub limit: usize,
}

/// Build the visible window.
pub fn member_page(query: &MemberQuery<'_>) -> MemberPage {
    let filter = query.filter.trim();
    let pattern = if filter.is_empty() {
        None
    } else {
        RegexBuilder::new(filter)
            .case_insensitive(true)
            .build()
            .ok()
    };
    // An invalid pattern is ignored, the same as the `try` around `new RegExp`.
    let pattern = if filter.is_empty() || pattern.is_none() {
        None
    } else {
        pattern
    };
    page_of(query, pattern.as_ref())
}

fn page_of(query: &MemberQuery<'_>, pattern: Option<&regex::Regex>) -> MemberPage {
    let MemberQuery {
        records,
        real_names,
        presence,
        offsets,
        viewer_offset,
        ignored,
        limit,
        ..
    } = *query;
    let mut rows: Vec<ListedMember> = records
        .iter()
        .filter_map(|user| {
            let username = text(user, "username");
            let name = text(user, "name");
            if let Some(pattern) = pattern {
                if !pattern.is_match(&username) && !pattern.is_match(&name) {
                    return None;
                }
            }
            let id = text(user, "_id");
            let status = presence_status(presence, &username).to_string();
            let online = status != "offline";
            Some(ListedMember {
                display: if real_names && !name.is_empty() {
                    name
                } else {
                    username.clone()
                },
                offset: member_offset(offsets.get(&username).copied(), viewer_offset, online),
                ignored: !id.is_empty() && ignored.contains(&id),
                id,
                username,
                status,
            })
        })
        .collect();
    rows.sort_by(|left, right| {
        let key = |row: &ListedMember| {
            if real_names {
                record_name(records, &row.id)
            } else {
                row.username.clone()
            }
        };
        key(left).cmp(&key(right))
    });
    rows.sort_by_key(|row| row.status == "offline");
    let online = rows.iter().filter(|row| row.status != "offline").count();
    let has_more = limit > 0 && rows.len() > limit;
    if limit > 0 && rows.len() > limit {
        rows.truncate(limit);
    }
    let showing = rows.len();
    MemberPage {
        rows,
        showing,
        online,
        has_more,
    }
}

fn record_name(records: &[Value], id: &str) -> String {
    records
        .iter()
        .find(|user| text(user, "_id") == id)
        .map(|user| text(user, "name"))
        .unwrap_or_default()
}

/// `roomUsers` UTC suffix. Offline users and a matching viewer offset show nothing.
pub fn member_offset(hours: Option<f64>, viewer: Option<f64>, online: bool) -> String {
    if !online {
        return String::new();
    }
    let Some(hours) = hours else {
        return String::new();
    };
    if viewer.is_some_and(|theirs| (theirs - hours).abs() < 1e-6) {
        return String::new();
    }
    if hours > 0.0 {
        format!("(UTC +{})", format_hours(hours))
    } else {
        format!("(UTC {})", format_hours(hours))
    }
}

fn format_hours(hours: f64) -> String {
    if (hours - hours.round()).abs() < 1e-6 {
        format!("{}", hours.round() as i32)
    } else {
        let text = format!("{hours}");
        text.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

fn text(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(|item| item.as_str())
        .unwrap_or("")
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn user(id: &str, username: &str, name: &str) -> Value {
        json!({"_id": id, "username": username, "name": name})
    }

    fn presence(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(name, status)| ((*name).to_string(), (*status).to_string()))
            .collect()
    }

    #[allow(clippy::too_many_arguments)]
    fn query<'a>(
        records: &'a [Value],
        filter: &'a str,
        real_names: bool,
        presence: &'a HashMap<String, String>,
        offsets: &'a HashMap<String, f64>,
        viewer_offset: Option<f64>,
        ignored: &'a HashSet<String>,
        limit: usize,
    ) -> MemberQuery<'a> {
        MemberQuery {
            records,
            filter,
            real_names,
            presence,
            offsets,
            viewer_offset,
            ignored,
            limit,
        }
    }

    #[test]
    fn online_users_sort_first_and_the_window_is_100() {
        let records = vec![
            user("1", "amy", "Amy"),
            user("2", "bob", "Bob"),
            user("3", "zed", "Zed"),
        ];
        let live = presence(&[("zed", "online"), ("bob", "away")]);
        let empty = HashMap::new();
        let none = HashSet::new();
        let page = member_page(&query(&records, "", false, &live, &empty, None, &none, 2));
        let names: Vec<&str> = page.rows.iter().map(|row| row.username.as_str()).collect();
        assert_eq!(names, ["bob", "zed"]);
        assert!(page.has_more);
        assert_eq!(page.showing, 2);
        assert_eq!(page.online, 2);
        assert_eq!(page.rows[0].status, "away");
        assert_eq!(page.rows[1].status, "online");

        let full = member_page(&query(
            &records,
            "",
            false,
            &live,
            &empty,
            None,
            &none,
            MEMBER_PAGE,
        ));
        let names: Vec<&str> = full.rows.iter().map(|row| row.username.as_str()).collect();
        assert_eq!(names, ["bob", "zed", "amy"]);
        assert!(!full.has_more);
        assert_eq!(full.showing, 3);
        assert_eq!(full.online, 2);
        assert_eq!(full.rows[2].status, "offline");
    }

    #[test]
    fn real_names_sort_and_the_regex_is_case_insensitive() {
        let records = vec![user("1", "amy", "Zed"), user("2", "bob", "Amy")];
        let live = presence(&[("amy", "online"), ("bob", "online")]);
        let empty = HashMap::new();
        let none = HashSet::new();
        let page = member_page(&query(&records, "", true, &live, &empty, None, &none, 100));
        let shown: Vec<&str> = page.rows.iter().map(|row| row.display.as_str()).collect();
        assert_eq!(shown, ["Amy", "Zed"]);

        let found = member_page(&query(
            &records, "^bob$", false, &live, &empty, None, &none, 100,
        ));
        assert_eq!(found.rows.len(), 1);
        assert_eq!(found.rows[0].username, "bob");
        assert_eq!(found.online, 1);

        let broken = member_page(&query(
            &records,
            "(unclosed",
            false,
            &live,
            &empty,
            None,
            &none,
            100,
        ));
        assert_eq!(broken.rows.len(), 2);
    }

    #[test]
    fn offset_and_ignored_follow_the_online_map() {
        let records = vec![user("u1", "amy", "Amy"), user("u2", "bob", "Bob")];
        let live = presence(&[("amy", "online")]);
        let mut offsets = HashMap::new();
        offsets.insert("amy".into(), 9.0);
        offsets.insert("bob".into(), 9.0);
        let mut ignored = HashSet::new();
        ignored.insert("u1".into());
        let page = member_page(&query(
            &records,
            "",
            false,
            &live,
            &offsets,
            Some(0.0),
            &ignored,
            100,
        ));
        let amy = page.rows.iter().find(|row| row.username == "amy").unwrap();
        let bob = page.rows.iter().find(|row| row.username == "bob").unwrap();
        assert_eq!(amy.offset, "(UTC +9)");
        assert!(amy.ignored);
        assert!(bob.offset.is_empty());
        assert!(!bob.ignored);

        let same = member_offset(Some(9.0), Some(9.0), true);
        assert!(same.is_empty());
        assert!(member_offset(Some(-3.5), None, true) == "(UTC -3.5)");
        assert!(member_offset(Some(9.0), None, false).is_empty());
    }

    #[test]
    fn broadcast_hides_the_button_without_the_permission() {
        assert!(show_members_list(false, false, &[]));
        assert!(!show_members_list(true, false, &[]));
        assert!(show_members_list(true, true, &[]));
        assert!(show_members_list(true, false, &["owner".into()]));
        assert!(!show_members_list(true, false, &["user".into()]));
        assert_eq!(member_click(false), MemberClick::Profile);
        assert_eq!(member_click(true), MemberClick::Direct);
        assert!(direct_error_opens_profile("Not allowed"));
        assert!(!direct_error_opens_profile("createDirectMessage timed out"));
        assert!(!direct_error_opens_profile("ddp closed"));
    }
}
