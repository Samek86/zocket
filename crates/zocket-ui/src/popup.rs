//! `@` completion for the composer, matching the 0.74.3 message popup.
//!
//! `messagePopup.js` opens when the text before the caret matches
//! `(?:^| |\n)@\S*$`. People already seen in the room come first (at most
//! five). A non-empty filter that still has fewer than five asks `spotlight`
//! for other users. `all` and `here` follow, when the filter matches the
//! username. Enter, Tab, or a click replaces the partial token with
//! `@username ` and a trailing space. Keys are ignored while an IME preedit
//! is open, so confirming a candidate cannot insert a mention.

use slint::{ComponentHandle, ModelRc, VecModel};

use crate::i18n;
use crate::{AvatarData, PopupRow};

/// Slint `Key` values. `event.text` is the character, not the name.
pub const KEY_UP: &str = "\u{F700}";
pub const KEY_DOWN: &str = "\u{F701}";
pub const KEY_TAB: &str = "\t";
pub const KEY_ESCAPE: &str = "\u{001b}";

/// What one composer key should do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyEffect {
    /// The text field handles the key.
    Pass,
    /// Plain Enter with the popup closed: send the message.
    Send,
    /// Move the highlighted row. Negative is up. The list wraps.
    Move(i32),
    /// Insert the highlighted completion.
    Accept,
    /// Close the popup and leave the text alone.
    Close,
}

/// Whether the caret is inside an `@` token, and what to show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PopupDecision {
    Closed,
    Open { filter: String, start: usize },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Person {
    pub username: String,
    pub name: String,
    pub status: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Suggestion {
    pub username: String,
    pub name: String,
    pub status: String,
    pub system: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Popup {
    pub open: bool,
    pub text: String,
    pub caret: i32,
    pub filter: String,
    pub selected: usize,
    pub rows: Vec<Suggestion>,
    pub others: Vec<Person>,
    pub gen: u64,
    /// Filter already sent to `spotlight`, so a caret move does not ask again.
    pub queried: String,
}

struct Token {
    start: usize,
    filter: String,
}

/// `composing` is true while `preedit-text` is non-empty.
pub fn decide(composing: bool, text: &str, caret: i32) -> PopupDecision {
    if composing {
        return PopupDecision::Closed;
    }
    match token_before_caret(text, caret) {
        Some(token) => PopupDecision::Open {
            filter: token.filter,
            start: token.start,
        },
        None => PopupDecision::Closed,
    }
}

pub fn key_effect(key: &str, shift: bool, composing: bool, popup_open: bool) -> KeyEffect {
    if composing {
        return KeyEffect::Pass;
    }
    let enter = key == "\n" || key == "\r";
    if popup_open {
        return match key {
            KEY_UP => KeyEffect::Move(-1),
            KEY_DOWN => KeyEffect::Move(1),
            KEY_TAB => KeyEffect::Accept,
            KEY_ESCAPE => KeyEffect::Close,
            _ if enter => KeyEffect::Accept,
            _ => KeyEffect::Pass,
        };
    }
    if enter
        && crate::compose::composer_key(true, shift, false) == crate::compose::ComposerKey::Send
    {
        KeyEffect::Send
    } else {
        KeyEffect::Pass
    }
}

pub fn next_index(current: usize, len: usize, delta: i32) -> usize {
    if len == 0 {
        return 0;
    }
    let current = current.min(len - 1) as i32;
    (current + delta).rem_euclid(len as i32) as usize
}

/// Room posters first, then other users when the filter is non-empty and the
/// room list is shorter than five, then `all` and `here`.
pub fn suggestions(filter: &str, members: &[Person], others: &[Person]) -> Vec<Suggestion> {
    let filter = filter.trim();
    let mut users = matching(members, filter);
    users.truncate(5);
    if !filter.is_empty() && users.len() < 5 {
        for person in matching(others, filter) {
            if users
                .iter()
                .any(|have| same_user(&have.username, &person.username))
            {
                continue;
            }
            users.push(person);
            if users.len() == 5 {
                break;
            }
        }
    }
    let mut rows: Vec<Suggestion> = users
        .into_iter()
        .map(|person| Suggestion {
            username: person.username,
            name: person.name,
            status: person.status,
            system: false,
        })
        .collect();
    if username_matches("all", filter) {
        rows.push(system_row("all"));
    }
    if username_matches("here", filter) {
        rows.push(system_row("here"));
    }
    rows
}

pub fn insert_completion(text: &str, caret: i32, username: &str) -> Option<(String, i32)> {
    let caret_at = caret_boundary(text, caret);
    let token = token_before_caret(text, caret)?;
    let addition = format!("@{username} ");
    let mut out = String::with_capacity(text.len() + addition.len());
    out.push_str(&text[..token.start]);
    out.push_str(&addition);
    out.push_str(&text[caret_at..]);
    let next = i32::try_from(token.start + addition.len()).unwrap_or(i32::MAX);
    Some((out, next))
}

/// People who have spoken in the open room, newest first, skipping system
/// lines and the logged-in user. That is the 0.74.3 `usersFromRoomMessages`
/// collection the popup reads before it calls `spotlight`.
pub fn room_posters(
    messages: &[zocket_protocol::ChatMessage],
    me: &str,
    presence: &std::collections::HashMap<String, String>,
) -> Vec<Person> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for message in messages.iter().rev() {
        if !message.kind.is_empty() || message.username.is_empty() || message.username == me {
            continue;
        }
        if !seen.insert(message.username.clone()) {
            continue;
        }
        let status = presence
            .get(&message.username)
            .cloned()
            .filter(|status| !status.is_empty())
            .unwrap_or_else(|| "offline".into());
        out.push(Person {
            username: message.username.clone(),
            name: message.name.clone(),
            status,
        });
    }
    out
}

fn system_row(username: &str) -> Suggestion {
    Suggestion {
        username: username.to_string(),
        name: String::new(),
        status: String::new(),
        system: true,
    }
}

fn matching(people: &[Person], filter: &str) -> Vec<Person> {
    people
        .iter()
        .filter(|person| person_matches(person, filter))
        .cloned()
        .collect()
}

fn person_matches(person: &Person, filter: &str) -> bool {
    username_matches(&person.username, filter) || username_matches(&person.name, filter)
}

fn username_matches(value: &str, filter: &str) -> bool {
    if filter.is_empty() {
        return true;
    }
    value.to_lowercase().contains(&filter.to_lowercase())
}

fn same_user(left: &str, right: &str) -> bool {
    left.eq_ignore_ascii_case(right)
}

fn token_before_caret(text: &str, caret: i32) -> Option<Token> {
    let caret_at = caret_boundary(text, caret);
    let prefix = &text[..caret_at];
    let word_at = prefix
        .char_indices()
        .rev()
        .find(|(_, ch)| *ch == ' ' || *ch == '\n')
        .map(|(index, ch)| index + ch.len_utf8())
        .unwrap_or(0);
    if word_at > 0 {
        let before = prefix[..word_at].chars().next_back()?;
        if before != ' ' && before != '\n' {
            return None;
        }
    }
    let word = &prefix[word_at..];
    let filter = word.strip_prefix('@')?;
    if filter.chars().any(char::is_whitespace) {
        return None;
    }
    Some(Token {
        start: word_at,
        filter: filter.to_string(),
    })
}

fn caret_boundary(text: &str, caret: i32) -> usize {
    if caret <= 0 {
        return 0;
    }
    let caret = (caret as usize).min(text.len());
    if text.is_char_boundary(caret) {
        return caret;
    }
    let mut at = caret;
    while at > 0 && !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

pub fn edited(ui: &crate::App, state: &crate::Shared, text: String, caret: i32, composing: bool) {
    let decision = decide(composing, &text, caret);
    let (members, room_id) = {
        let st = state.borrow();
        (
            room_posters(&st.messages, &st.my_username(), &st.presence),
            st.selected.clone(),
        )
    };
    let mut launch: Option<(u64, String, Vec<String>, String)> = None;
    {
        let mut st = state.borrow_mut();
        st.popup.text = text;
        st.popup.caret = caret;
        match decision {
            PopupDecision::Closed => {
                st.popup.open = false;
                st.popup.filter.clear();
                st.popup.rows.clear();
                st.popup.queried.clear();
            }
            PopupDecision::Open { filter, .. } => {
                if st.popup.filter != filter {
                    st.popup.filter = filter.clone();
                    st.popup.selected = 0;
                    st.popup.others.clear();
                    st.popup.queried.clear();
                }
                let hits = suggestions(&filter, &members, &[])
                    .into_iter()
                    .filter(|row| !row.system)
                    .count();
                if !filter.is_empty() && hits < 5 && st.popup.queried != filter {
                    st.popup.gen = st.popup.gen.wrapping_add(1);
                    st.popup.queried = filter.clone();
                    let exclude: Vec<String> = members
                        .iter()
                        .filter(|person| person_matches(person, &filter))
                        .take(5)
                        .map(|person| person.username.clone())
                        .collect();
                    launch = Some((st.popup.gen, filter, exclude, room_id));
                }
                st.popup.rows = suggestions(&st.popup.filter, &members, &st.popup.others);
                st.popup.selected = st.popup.selected.min(st.popup.rows.len().saturating_sub(1));
                st.popup.open = !st.popup.rows.is_empty();
            }
        }
    }
    paint(ui, state);
    if let Some((gen, filter, exclude, room)) = launch {
        schedule_spotlight(ui, state, gen, filter, exclude, room);
    }
}

pub fn on_key(
    ui: &crate::App,
    state: &crate::Shared,
    key: &str,
    shift: bool,
    composing: bool,
) -> i32 {
    let open = state.borrow().popup.open;
    match key_effect(key, shift, composing, open) {
        KeyEffect::Pass => 0,
        KeyEffect::Send => 1,
        KeyEffect::Move(delta) => {
            move_selection(state, delta);
            paint(ui, state);
            2
        }
        KeyEffect::Accept => {
            accept(ui, state);
            2
        }
        KeyEffect::Close => {
            close(ui, state);
            2
        }
    }
}

pub fn hover(ui: &crate::App, state: &crate::Shared, index: i32) {
    if index < 0 {
        return;
    }
    let index = index as usize;
    let changed = {
        let mut st = state.borrow_mut();
        if index >= st.popup.rows.len() || st.popup.selected == index {
            false
        } else {
            st.popup.selected = index;
            true
        }
    };
    if changed {
        paint(ui, state);
    }
}

pub fn pick(ui: &crate::App, state: &crate::Shared, index: i32) {
    if index < 0 {
        return;
    }
    {
        let mut st = state.borrow_mut();
        if (index as usize) >= st.popup.rows.len() {
            return;
        }
        st.popup.selected = index as usize;
    }
    accept(ui, state);
}

pub fn close(ui: &crate::App, state: &crate::Shared) {
    {
        let mut st = state.borrow_mut();
        st.popup.open = false;
        st.popup.rows.clear();
        st.popup.filter.clear();
        st.popup.queried.clear();
    }
    paint(ui, state);
}

pub fn paint(ui: &crate::App, state: &crate::Shared) {
    let st = state.borrow();
    let lang = st.lang.as_str();
    let rows: Vec<PopupRow> = st
        .popup
        .rows
        .iter()
        .enumerate()
        .map(|(index, row)| PopupRow {
            username: row.username.clone().into(),
            name: description(lang, row).into(),
            status: row.status.clone().into(),
            system: row.system,
            avatar: avatar_for(&st, &row.username),
            selected: index == st.popup.selected,
        })
        .collect();
    let open = st.popup.open && !rows.is_empty();
    drop(st);
    ui.set_popup_open(open);
    ui.set_popup_title(i18n::t(&state.borrow().lang, "People").into());
    ui.set_popup_rows(ModelRc::new(VecModel::from(rows)));
    if open {
        crate::view::fetch_avatars(state);
    }
}

fn description(lang: &str, row: &Suggestion) -> String {
    if row.system && row.username == "all" {
        i18n::t(lang, "Notify_all_in_this_room")
    } else if row.system && row.username == "here" {
        i18n::t(lang, "Notify_active_in_this_room")
    } else {
        row.name.clone()
    }
}

fn avatar_for(st: &crate::State, username: &str) -> AvatarData {
    let image = st.avatars.get(username).and_then(|image| image.as_ref());
    crate::avatar::data(username, image)
}

fn move_selection(state: &crate::Shared, delta: i32) {
    let mut st = state.borrow_mut();
    let len = st.popup.rows.len();
    if len == 0 {
        return;
    }
    st.popup.selected = next_index(st.popup.selected, len, delta);
}

fn accept(ui: &crate::App, state: &crate::Shared) {
    let replacement = {
        let st = state.borrow();
        let row = st.popup.rows.get(st.popup.selected).cloned();
        row.and_then(|row| insert_completion(&st.popup.text, st.popup.caret, &row.username))
    };
    let Some((text, caret)) = replacement else {
        close(ui, state);
        return;
    };
    {
        let mut st = state.borrow_mut();
        st.popup.open = false;
        st.popup.rows.clear();
        st.popup.filter.clear();
        st.popup.queried.clear();
        st.popup.text = text.clone();
        st.popup.caret = caret;
    }
    paint(ui, state);
    ui.invoke_replace_composer(text.into(), caret);
}

fn schedule_spotlight(
    ui: &crate::App,
    state: &crate::Shared,
    gen: u64,
    filter: String,
    exclude: Vec<String>,
    room_id: String,
) {
    let Some(session) = crate::session(state) else {
        return;
    };
    let weak = ui.as_weak();
    let shared = state.clone();
    slint::Timer::single_shot(std::time::Duration::from_millis(400), move || {
        if weak.upgrade().is_none() || shared.borrow().popup.gen != gen {
            return;
        }
        let query = filter.clone();
        crate::background(
            move || Spot {
                gen,
                filter,
                users: session
                    .spotlight_users(&query, &exclude, &room_id)
                    .map_err(|err| err.to_string()),
            },
            finish_spotlight,
        );
    });
}

struct Spot {
    gen: u64,
    filter: String,
    users: Result<Vec<zocket_protocol::SpotlightUser>, String>,
}

fn finish_spotlight(ui: &crate::App, state: &crate::Shared, spot: Spot) {
    if state.borrow().popup.gen != spot.gen {
        return;
    }
    let users = match spot.users {
        Ok(users) => users,
        Err(_) => return,
    };
    let members = {
        let st = state.borrow();
        room_posters(&st.messages, &st.my_username(), &st.presence)
    };
    {
        let mut st = state.borrow_mut();
        if st.popup.gen != spot.gen || st.popup.filter != spot.filter {
            return;
        }
        st.popup.others = users
            .into_iter()
            .map(|user| Person {
                username: user.username,
                name: user.name,
                status: user.status,
            })
            .collect();
        st.popup.rows = suggestions(&st.popup.filter, &members, &st.popup.others);
        if st.popup.rows.is_empty() {
            st.popup.open = false;
        } else {
            st.popup.open = true;
            st.popup.selected = st.popup.selected.min(st.popup.rows.len() - 1);
        }
    }
    paint(ui, state);
}

#[cfg(test)]
mod tests {
    use super::{
        decide, insert_completion, key_effect, next_index, suggestions, KeyEffect, Person,
        PopupDecision, KEY_DOWN, KEY_ESCAPE, KEY_TAB, KEY_UP,
    };

    fn person(username: &str, name: &str) -> Person {
        Person {
            username: username.into(),
            name: name.into(),
            status: "online".into(),
        }
    }

    #[test]
    fn filter_al_keeps_matching_users_and_all() {
        let members = vec![person("alice", "Alice"), person("bob", "Bob")];
        let others = vec![person("alan", "Alan"), person("carol", "Carol")];
        let names: Vec<_> = suggestions("al", &members, &others)
            .into_iter()
            .map(|row| row.username)
            .collect();
        assert_eq!(names, vec!["alice", "alan", "all"]);
    }

    #[test]
    fn empty_query_lists_members_then_the_specials_not_outsiders() {
        let members = vec![person("alice", "Alice"), person("bob", "Bob")];
        let others = vec![person("carol", "Carol")];
        let names: Vec<_> = suggestions("", &members, &others)
            .into_iter()
            .map(|row| row.username)
            .collect();
        assert_eq!(names, vec!["alice", "bob", "all", "here"]);
    }

    #[test]
    fn members_stay_ahead_of_spotlight_users() {
        let members = vec![person("alice", "Alice")];
        let others = vec![person("amy", "Amy"), person("alice", "Duplicate")];
        let rows = suggestions("a", &members, &others);
        assert_eq!(rows[0].username, "alice");
        assert!(!rows[0].system);
        assert_eq!(rows[1].username, "amy");
        assert!(rows.iter().any(|row| row.username == "all" && row.system));
        assert!(rows.iter().all(|row| row.username != "here"));
        assert_eq!(rows.iter().filter(|row| row.username == "alice").count(), 1);
    }

    #[test]
    fn name_match_and_five_user_cap() {
        let members = vec![person("a1", "Alice")];
        let rows = suggestions("lic", &members, &[]);
        assert_eq!(rows[0].username, "a1");
        assert!(rows.iter().all(|row| row.username != "all"));
        let many: Vec<_> = (0..8).map(|i| person(&format!("al{i}"), "Al")).collect();
        let rows = suggestions("al", &many, &[person("extra", "Alan")]);
        let users = rows.iter().filter(|row| !row.system).count();
        assert_eq!(users, 5);
        assert_eq!(rows.last().unwrap().username, "all");
    }

    #[test]
    fn insert_replaces_the_partial_token_with_a_trailing_space() {
        let (text, caret) = insert_completion("ping @al", 8, "alice").unwrap();
        assert_eq!(text, "ping @alice ");
        assert_eq!(caret as usize, text.len());
        let (text, caret) = insert_completion("ping @al there", 8, "alice").unwrap();
        assert_eq!(text, "ping @alice  there");
        assert_eq!(caret as usize, "ping @alice ".len());
        assert!(insert_completion("no token", 8, "alice").is_none());
    }

    #[test]
    fn caret_and_word_boundary_open_and_close_the_token() {
        assert!(matches!(
            decide(false, "hi @al", 6),
            PopupDecision::Open { filter, .. } if filter == "al"
        ));
        assert!(matches!(
            decide(false, "@", 1),
            PopupDecision::Open { filter, .. } if filter.is_empty()
        ));
        assert_eq!(decide(false, "@alice ", 7), PopupDecision::Closed);
        assert_eq!(decide(false, "a@alice", 7), PopupDecision::Closed);
        // Caret after the space has left the token. Caret inside `@bo|b` stays open.
        assert_eq!(decide(false, "hi @bob go", 8), PopupDecision::Closed);
        assert!(matches!(
            decide(false, "hi @bob go", 6),
            PopupDecision::Open { filter, .. } if filter == "bo"
        ));
    }

    #[test]
    fn preedit_does_not_open_or_accept_a_completion() {
        assert_eq!(decide(true, "@al", 3), PopupDecision::Closed);
        assert_eq!(key_effect("\n", false, true, true), KeyEffect::Pass);
        assert_eq!(key_effect(KEY_UP, false, true, true), KeyEffect::Pass);
        assert_eq!(key_effect(KEY_DOWN, false, true, true), KeyEffect::Pass);
        assert_eq!(key_effect(KEY_TAB, false, true, true), KeyEffect::Pass);
        assert_eq!(key_effect(KEY_ESCAPE, false, true, true), KeyEffect::Pass);
        assert_eq!(key_effect("a", false, true, true), KeyEffect::Pass);
    }

    #[test]
    fn popup_keys_move_accept_and_close() {
        assert_eq!(key_effect(KEY_UP, false, false, true), KeyEffect::Move(-1));
        assert_eq!(key_effect(KEY_DOWN, false, false, true), KeyEffect::Move(1));
        assert_eq!(key_effect("\n", false, false, true), KeyEffect::Accept);
        assert_eq!(key_effect("\n", true, false, true), KeyEffect::Accept);
        assert_eq!(key_effect(KEY_TAB, false, false, true), KeyEffect::Accept);
        assert_eq!(key_effect(KEY_ESCAPE, false, false, true), KeyEffect::Close);
        assert_eq!(key_effect("a", false, false, true), KeyEffect::Pass);
        assert_eq!(next_index(0, 4, -1), 3);
        assert_eq!(next_index(3, 4, 1), 0);
    }

    #[test]
    fn japanese_popup_labels_match_0_74_3() {
        assert_eq!(crate::i18n::t("ja", "People"), "人");
        assert_eq!(
            crate::i18n::t("ja", "Notify_all_in_this_room"),
            "このルームの全員に通知"
        );
        assert_eq!(
            crate::i18n::t("ja", "Notify_active_in_this_room"),
            "このルームのアクティブユーザーに通知する"
        );
        assert_eq!(crate::i18n::t("en", "People"), "People");
    }

    #[test]
    fn idle_enter_still_sends_and_shift_enter_does_not() {
        assert_eq!(key_effect("\n", false, false, false), KeyEffect::Send);
        assert_eq!(key_effect("\n", true, false, false), KeyEffect::Pass);
        assert_eq!(key_effect(KEY_UP, false, false, false), KeyEffect::Pass);
        assert_eq!(key_effect(KEY_ESCAPE, false, false, false), KeyEffect::Pass);
    }
}
