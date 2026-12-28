//! Composer completion for the 0.74.3 message popup.
//!
//! `messagePopup.js` opens when the text before the caret matches
//! `(?:^| |\n)(trigger)\S*$`. `@` lists people, `#` lists channels, and `:`
//! lists emoji. `/` is `triggerAnywhere: false`, so it opens only when the
//! text before the caret is `^/[^\s]*$`. The list is the server commands
//! (substring, case-sensitive, at most 11, commands the user may run).
//! Enter, Tab, or a click replaces the partial token. Keys are ignored while
//! an IME preedit is open, so confirming a candidate cannot insert a
//! completion, pick a command, or send the message.
//!
//! `@` puts people already seen in the room first (at most five). A non-empty
//! filter that still has fewer than five asks `spotlight` for other users.
//! `all` and `here` follow when the filter matches. `#` lists subscribed
//! channels and private groups (`t` of `c` or `p`), newest `ls` first, at
//! most five, then `spotlight` with `{ rooms: true }` when the user can
//! `view-outside-room`. `:` lists emoji shortcodes after two characters.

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
    /// Enter with the popup closed, when `sendOnEnter` says to send.
    Send,
    /// Enter should insert a newline and not send.
    Newline,
    /// Move the highlighted row. Negative is up. The list wraps.
    Move(i32),
    /// Insert the highlighted completion.
    Accept,
    /// Close the popup and leave the text alone.
    Close,
}

/// Which composer token is under the caret.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PopupKind {
    #[default]
    People,
    Channels,
    Emoji,
    Commands,
}

/// Whether the caret is inside a completion token, and what to show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PopupDecision {
    Closed,
    Open {
        kind: PopupKind,
        filter: String,
        start: usize,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Person {
    pub username: String,
    pub name: String,
    pub status: String,
}

/// A subscribed channel or a room returned by `spotlight`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Channel {
    pub id: String,
    pub name: String,
    /// `c` or `p`.
    pub kind: String,
    /// Subscription `ls`, newest first. Empty for a spotlight row.
    pub seen: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Suggestion {
    pub username: String,
    pub name: String,
    pub status: String,
    pub system: bool,
    pub kind: PopupKind,
    pub icon: String,
    pub emoji_name: String,
    pub emoji_col: u8,
    pub emoji_row: u8,
    pub custom: bool,
    /// Params hint for a slash command (`#channel`, an i18n key, or empty).
    pub hint: String,
}

#[derive(Clone, Debug, Default)]
pub struct Popup {
    pub open: bool,
    pub text: String,
    pub caret: i32,
    pub filter: String,
    pub selected: usize,
    pub kind: PopupKind,
    pub rows: Vec<Suggestion>,
    pub others: Vec<Person>,
    pub rooms: Vec<Channel>,
    pub gen: u64,
    /// Filter already sent to `spotlight`, so a caret move does not ask again.
    pub queried: String,
    /// True when the completion belongs to the scheduled-send message
    /// field instead of the room composer.
    pub target_schedule: bool,
}

struct Token {
    kind: PopupKind,
    start: usize,
    filter: String,
}

/// `composing` is true while `preedit-text` is non-empty.
pub fn decide(composing: bool, text: &str, caret: i32) -> PopupDecision {
    if composing {
        return PopupDecision::Closed;
    }
    match token_before_caret(text, caret) {
        Some(token) if token.kind == PopupKind::Emoji && token.filter.chars().count() < 2 => {
            PopupDecision::Closed
        }
        Some(token) => PopupDecision::Open {
            kind: token.kind,
            filter: token.filter,
            start: token.start,
        },
        None => PopupDecision::Closed,
    }
}

pub fn key_effect(
    key: &str,
    mods: crate::compose::Modifiers,
    composing: bool,
    popup_open: bool,
    mode: crate::compose::EnterMode,
) -> KeyEffect {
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
    if !enter {
        return KeyEffect::Pass;
    }
    match crate::compose::composer_key(true, mode, mods, false, true) {
        crate::compose::ComposerKey::Send => KeyEffect::Send,
        crate::compose::ComposerKey::InsertNewline => KeyEffect::Newline,
        crate::compose::ComposerKey::PassThrough => KeyEffect::Pass,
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
    let mut rows: Vec<Suggestion> = users.into_iter().map(person_row).collect();
    if username_matches("all", filter) {
        rows.push(system_row("all"));
    }
    if username_matches("here", filter) {
        rows.push(system_row("here"));
    }
    rows
}

/// Subscribed channels and private groups, in list order.
///
/// The popup matches the subscription `name` (the `#mention` token). A
/// display `fname` is not what 0.74.3 inserts.
pub fn subscribed_channels(rooms: &[zocket_protocol::Room]) -> Vec<Channel> {
    rooms
        .iter()
        .filter_map(|room| {
            if room.kind != "c" && room.kind != "p" {
                return None;
            }
            let name = room
                .sub
                .get("name")
                .and_then(|value| value.as_str())
                .filter(|name| !name.is_empty())
                .unwrap_or(room.name.as_str());
            if name.is_empty() {
                return None;
            }
            Some(Channel {
                id: room.id.clone(),
                name: name.to_string(),
                kind: room.kind.clone(),
                seen: zocket_protocol::ts_string(room.sub.get("ls")),
            })
        })
        .collect()
}

/// Local rows first (`ls` descending, at most five), then rooms `spotlight`
/// has not already listed. An empty filter does not add the spotlight rows:
/// `getFilter` only calls the server when the filter is non-empty.
pub fn channel_suggestions(filter: &str, local: &[Channel], extra: &[Channel]) -> Vec<Channel> {
    let mut rows: Vec<Channel> = local
        .iter()
        .filter(|room| room_kind(room) && name_has(&room.name, filter))
        .cloned()
        .collect();
    rows.sort_by(|left, right| {
        right
            .seen
            .cmp(&left.seen)
            .then_with(|| left.name.cmp(&right.name))
            .then_with(|| left.id.cmp(&right.id))
    });
    rows.truncate(5);
    if !filter.trim().is_empty() && rows.len() < 5 {
        for room in extra {
            if rows.len() == 5 {
                break;
            }
            if !room_kind(room) || room.name.is_empty() {
                continue;
            }
            let known = rows
                .iter()
                .any(|have| (!room.id.is_empty() && have.id == room.id) || have.name == room.name);
            if known {
                continue;
            }
            rows.push(room.clone());
        }
    }
    rows
}

fn room_kind(room: &Channel) -> bool {
    room.kind == "c" || room.kind == "p"
}

fn name_has(name: &str, filter: &str) -> bool {
    if filter.is_empty() {
        return true;
    }
    name.to_lowercase().contains(&filter.to_lowercase())
}

pub fn insert_completion(
    text: &str,
    caret: i32,
    kind: PopupKind,
    value: &str,
) -> Option<(String, i32)> {
    let caret_at = caret_boundary(text, caret);
    let token = token_before_caret(text, caret)?;
    let addition = match kind {
        PopupKind::People => format!("@{value} "),
        PopupKind::Channels => format!("#{value} "),
        // Emoji `getValue` already returns `:shortcode:`. The prefix is empty.
        PopupKind::Emoji => format!("{value} "),
        // Prefix is `/`, suffix is a space (`popupSlashCommandsConfig`).
        PopupKind::Commands => format!("/{value} "),
    };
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

fn person_row(person: Person) -> Suggestion {
    Suggestion {
        username: person.username,
        name: person.name,
        status: person.status,
        kind: PopupKind::People,
        ..Suggestion::default()
    }
}

fn system_row(username: &str) -> Suggestion {
    Suggestion {
        username: username.to_string(),
        system: true,
        kind: PopupKind::People,
        ..Suggestion::default()
    }
}

fn channel_row(room: &Channel) -> Suggestion {
    Suggestion {
        username: room.name.clone(),
        kind: PopupKind::Channels,
        icon: if room.kind == "p" { "lock" } else { "hashtag" }.to_string(),
        ..Suggestion::default()
    }
}

/// `popupSlashCommandsConfig.getFilter`: `command.indexOf(filter) > -1`,
/// permission check, sort by name, first 11.
pub fn command_suggestions(
    filter: &str,
    commands: &[zocket_protocol::SlashCommand],
    can: impl Fn(&str) -> bool,
) -> Vec<Suggestion> {
    let mut rows: Vec<&zocket_protocol::SlashCommand> = commands
        .iter()
        .filter(|command| command.command.contains(filter) && command_permitted(command, &can))
        .collect();
    rows.sort_by(|left, right| left.command.cmp(&right.command));
    rows.truncate(11);
    rows.into_iter().map(command_row).collect()
}

fn command_permitted(command: &zocket_protocol::SlashCommand, can: &impl Fn(&str) -> bool) -> bool {
    command.permissions.is_empty() || command.permissions.iter().any(|perm| can(perm))
}

fn command_row(command: &zocket_protocol::SlashCommand) -> Suggestion {
    Suggestion {
        username: command.command.clone(),
        name: command.description.clone(),
        hint: command.params.clone(),
        kind: PopupKind::Commands,
        ..Suggestion::default()
    }
}

/// What Enter does with the composer text. `chatMessages.processSlashCommand`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ComposerSend {
    /// Ordinary message. Also an unknown command when the setting allows it,
    /// and a leading `/` that is not a command (`/`, `/ cmd`).
    Message,
    /// DDP `slashCommand`.
    Method { cmd: String, params: String },
    /// `clientOnly` command. In 0.74.3 that is `/open`.
    Client { cmd: String, params: String },
    /// Local `No_such_command` notice. The text is not sent.
    Unknown { command: String },
}

pub fn route_composer(
    text: &str,
    commands: &[zocket_protocol::SlashCommand],
    allow_unknown: bool,
    can: impl Fn(&str) -> bool,
) -> ComposerSend {
    let Some((cmd, params)) = zocket_protocol::slash_invocation(text) else {
        return ComposerSend::Message;
    };
    match commands.iter().find(|command| command.command == cmd) {
        Some(command) if command_permitted(command, &can) => {
            if command.client_only {
                ComposerSend::Client { cmd, params }
            } else {
                ComposerSend::Method { cmd, params }
            }
        }
        _ if allow_unknown => ComposerSend::Message,
        _ => ComposerSend::Unknown { command: cmd },
    }
}

/// Where `/open` goes. `#` stays on a channel or group. `@` and a bare name
/// also call `createDirectMessage` (`slashcommands-open/client`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenPlan {
    pub room_id: Option<String>,
    pub direct: Option<String>,
}

pub fn open_plan(params: &str, rooms: &[zocket_protocol::Room]) -> OpenPlan {
    let trimmed = params.trim();
    if trimmed.is_empty() {
        return OpenPlan {
            room_id: None,
            direct: None,
        };
    }
    let kind_filter: Option<&[&str]> = match trimmed.chars().next() {
        Some('#') => Some(&["c", "p"]),
        Some('@') => Some(&["d"]),
        _ => None,
    };
    let name = strip_first_marker(trimmed);
    if name.is_empty() {
        return OpenPlan {
            room_id: None,
            direct: None,
        };
    }
    let room_id = rooms
        .iter()
        .find(|room| {
            let sub_name = room
                .sub
                .get("name")
                .and_then(|value| value.as_str())
                .unwrap_or("");
            sub_name == name
                && kind_filter
                    .map(|kinds| kinds.contains(&room.kind.as_str()))
                    .unwrap_or(true)
        })
        .map(|room| room.id.clone());
    let direct = match kind_filter {
        Some(kinds) if !kinds.contains(&"d") => None,
        _ => Some(name),
    };
    OpenPlan { room_id, direct }
}

/// `String.replace(/#|@/, '')` removes the first marker only.
fn strip_first_marker(text: &str) -> String {
    let mut removed = false;
    text.chars()
        .filter(|ch| {
            if !removed && (*ch == '#' || *ch == '@') {
                removed = true;
                false
            } else {
                true
            }
        })
        .collect()
}

fn emoji_row(hit: &crate::emoji::PopupEmoji) -> Suggestion {
    Suggestion {
        username: hit.id.clone(),
        kind: PopupKind::Emoji,
        emoji_name: hit.name.clone(),
        emoji_col: hit.col,
        emoji_row: hit.row,
        custom: hit.custom,
        ..Suggestion::default()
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
    let (kind, filter) = if let Some(filter) = word.strip_prefix('@') {
        (PopupKind::People, filter)
    } else if let Some(filter) = word.strip_prefix('#') {
        (PopupKind::Channels, filter)
    } else if word_at == 0 {
        if let Some(filter) = word.strip_prefix('/') {
            (PopupKind::Commands, filter)
        } else {
            let filter = word.strip_prefix(':')?;
            (PopupKind::Emoji, filter)
        }
    } else {
        let filter = word.strip_prefix(':')?;
        (PopupKind::Emoji, filter)
    };
    if filter.chars().any(char::is_whitespace) {
        return None;
    }
    Some(Token {
        kind,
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
    edited_inner(ui, state, text, caret, composing, false)
}

/// Same completion for the scheduled-send message field: people come
/// from the target room's member list (loaded when the room is picked),
/// and accepting writes back into that field, not the composer.
pub fn edited_schedule(
    ui: &crate::App,
    state: &crate::Shared,
    text: String,
    caret: i32,
    composing: bool,
) {
    edited_inner(ui, state, text, caret, composing, true)
}

fn edited_inner(
    ui: &crate::App,
    state: &crate::Shared,
    text: String,
    caret: i32,
    composing: bool,
    target_schedule: bool,
) {
    let decision = decide(composing, &text, caret);
    let (members, channels, room_id, outside, emoji_on, recent) = {
        let st = state.borrow();
        if target_schedule {
            (
                st.schedule_members.clone(),
                subscribed_channels(&st.rooms),
                st.rooms
                    .get(st.schedule_room)
                    .map(|room| room.id.clone())
                    .unwrap_or_default(),
                st.can("view-outside-room"),
                st.pref_bool("useEmojis", true),
                st.emoji_recent.clone(),
            )
        } else {
            (
                room_posters(&st.messages, &st.my_username(), &st.presence),
                subscribed_channels(&st.rooms),
                st.selected.clone(),
                st.can("view-outside-room"),
                st.pref_bool("useEmojis", true),
                st.emoji_recent.clone(),
            )
        }
    };
    let mut users: Option<(u64, String, Vec<String>, String)> = None;
    let mut rooms: Option<(u64, String, String)> = None;
    {
        let mut st = state.borrow_mut();
        st.popup.target_schedule = target_schedule;
        st.popup.text = text;
        st.popup.caret = caret;
        match decision {
            PopupDecision::Closed => {
                st.popup.open = false;
                st.popup.filter.clear();
                st.popup.rows.clear();
                st.popup.queried.clear();
            }
            PopupDecision::Open { kind, filter, .. } => {
                if st.popup.kind != kind || st.popup.filter != filter {
                    // Drop a spotlight reply that belonged to the previous token.
                    st.popup.gen = st.popup.gen.wrapping_add(1);
                    st.popup.kind = kind;
                    st.popup.filter = filter.clone();
                    st.popup.selected = 0;
                    st.popup.others.clear();
                    st.popup.rooms.clear();
                    st.popup.queried.clear();
                }
                match kind {
                    PopupKind::People => {
                        let hits = suggestions(&filter, &members, &[])
                            .into_iter()
                            .filter(|row| !row.system)
                            .count();
                        if !filter.is_empty() && hits < 5 && st.popup.queried != filter {
                            st.popup.queried = filter.clone();
                            let exclude: Vec<String> = members
                                .iter()
                                .filter(|person| person_matches(person, &filter))
                                .take(5)
                                .map(|person| person.username.clone())
                                .collect();
                            users = Some((st.popup.gen, filter, exclude, room_id));
                        }
                        st.popup.rows = suggestions(&st.popup.filter, &members, &st.popup.others);
                    }
                    PopupKind::Channels => {
                        let hits = channel_suggestions(&filter, &channels, &[]).len();
                        if !filter.trim().is_empty()
                            && hits < 5
                            && outside
                            && st.popup.queried != filter
                        {
                            st.popup.queried = filter.clone();
                            rooms = Some((st.popup.gen, filter, room_id));
                        }
                        st.popup.rows =
                            channel_suggestions(&st.popup.filter, &channels, &st.popup.rooms)
                                .iter()
                                .map(channel_row)
                                .collect();
                    }
                    PopupKind::Emoji => {
                        st.popup.rows = crate::emoji::popup_emoji(&filter, emoji_on, &recent)
                            .iter()
                            .map(emoji_row)
                            .collect();
                    }
                    PopupKind::Commands => {
                        let commands = st.commands.clone();
                        let permissions = st.permissions.clone();
                        st.popup.rows = command_suggestions(&filter, &commands, |perm| {
                            permissions.contains(perm)
                        });
                    }
                }
                st.popup.selected = st.popup.selected.min(st.popup.rows.len().saturating_sub(1));
                st.popup.open = !st.popup.rows.is_empty();
            }
        }
    }
    paint(ui, state);
    if let Some((gen, filter, exclude, room)) = users {
        schedule_spotlight(ui, state, gen, filter, exclude, room);
    }
    if let Some((gen, filter, room)) = rooms {
        schedule_rooms(ui, state, gen, filter, room);
    }
}

pub fn on_key(
    ui: &crate::App,
    state: &crate::Shared,
    key: &str,
    mods: crate::compose::Modifiers,
    composing: bool,
) -> i32 {
    let (open, mode) = {
        let st = state.borrow();
        let raw = st.pref_str("sendOnEnter", "normal");
        (st.popup.open, crate::compose::enter_mode(&raw))
    };
    match key_effect(key, mods, composing, open, mode) {
        KeyEffect::Pass => 0,
        KeyEffect::Send => 1,
        KeyEffect::Newline => 3,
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

/// Key handling for the scheduled-send field: popup navigation/accept
/// only; Enter inserts a newline (never sends). Returns the same codes
/// as `on_key` (0 pass, 2 consume, 3 newline).
pub fn on_key_schedule(
    ui: &crate::App,
    state: &crate::Shared,
    key: &str,
    composing: bool,
) -> i32 {
    if composing {
        return 0;
    }
    let open = state.borrow().popup.open && state.borrow().popup.target_schedule;
    if !open {
        // Enter (plain or Shift) inserts a newline; it never registers.
        // Windows delivers Return as "\r", which Slint's own TextInput
        // insertion ignores as a control character, so the field splices
        // the newline itself on code 3 (same as the room composer).
        // Tab inserts a tab character (code 4); with the popup open it
        // still accepts the completion below. Shift+Tab never reaches
        // here: the field lets it move focus normally.
        return match key {
            "\n" | "\r" => 3,
            KEY_TAB => 4,
            _ => 0,
        };
    }
    match key {
        KEY_UP => {
            move_selection(state, -1);
            paint(ui, state);
            2
        }
        KEY_DOWN => {
            move_selection(state, 1);
            paint(ui, state);
            2
        }
        KEY_TAB => {
            accept(ui, state);
            2
        }
        KEY_ESCAPE => {
            close(ui, state);
            2
        }
        "\n" | "\r" => {
            accept(ui, state);
            2
        }
        _ => 0,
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
        st.popup.gen = st.popup.gen.wrapping_add(1);
        st.popup.open = false;
        st.popup.rows.clear();
        st.popup.filter.clear();
        st.popup.rooms.clear();
        st.popup.queried.clear();
    }
    paint(ui, state);
}

pub fn paint(ui: &crate::App, state: &crate::Shared) {
    let st = state.borrow();
    let lang = st.lang.as_str();
    let title = match st.popup.kind {
        PopupKind::People => "People",
        PopupKind::Channels => "Channels",
        PopupKind::Emoji => "Emoji",
        PopupKind::Commands => "Commands",
    };
    let rows: Vec<PopupRow> = st
        .popup
        .rows
        .iter()
        .enumerate()
        .map(|(index, row)| PopupRow {
            username: row.username.clone().into(),
            name: description(lang, row).into(),
            hint: command_hint(lang, row).into(),
            status: row.status.clone().into(),
            system: row.system,
            avatar: if row.kind == PopupKind::People {
                avatar_for(&st, &row.username)
            } else {
                crate::avatar::data("", None)
            },
            selected: index == st.popup.selected,
            kind: kind_name(row.kind).into(),
            icon: row.icon.clone().into(),
            image: emoji_image(row),
        })
        .collect();
    let open = st.popup.open && !rows.is_empty();
    drop(st);
    ui.set_popup_open(open);
    ui.set_popup_title(i18n::t(&state.borrow().lang, title).into());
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
    } else if row.kind == PopupKind::Commands && !row.name.is_empty() {
        i18n::t(lang, &row.name)
    } else {
        row.name.clone()
    }
}

fn command_hint(lang: &str, row: &Suggestion) -> String {
    if row.kind != PopupKind::Commands || row.hint.is_empty() {
        String::new()
    } else {
        i18n::t(lang, &row.hint)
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

fn kind_name(kind: PopupKind) -> &'static str {
    match kind {
        PopupKind::People => "user",
        PopupKind::Channels => "channel",
        PopupKind::Emoji => "emoji",
        PopupKind::Commands => "command",
    }
}

fn emoji_image(row: &Suggestion) -> slint::Image {
    if row.kind != PopupKind::Emoji {
        return slint::Image::default();
    }
    if row.custom {
        crate::emoji::custom_image_at(&row.emoji_name, 22, 1.0)
    } else {
        crate::emoji::cell_image_at(i32::from(row.emoji_col), i32::from(row.emoji_row), 22, 1.0)
    }
}

fn accept(ui: &crate::App, state: &crate::Shared) {
    let picked = {
        let st = state.borrow();
        st.popup.rows.get(st.popup.selected).cloned()
    };
    let Some(row) = picked else {
        close(ui, state);
        return;
    };
    let replacement = {
        let st = state.borrow();
        insert_completion(&st.popup.text, st.popup.caret, row.kind, &row.username)
    };
    let Some((text, caret)) = replacement else {
        close(ui, state);
        return;
    };
    {
        let mut st = state.borrow_mut();
        if row.kind == PopupKind::Emoji {
            crate::emoji::remember(st.emoji_tone, &mut st.emoji_recent, &row.emoji_name);
        }
        st.popup.gen = st.popup.gen.wrapping_add(1);
        st.popup.open = false;
        st.popup.rows.clear();
        st.popup.filter.clear();
        st.popup.rooms.clear();
        st.popup.queried.clear();
        st.popup.text = text.clone();
        st.popup.caret = caret;
    }
    if row.kind == PopupKind::Emoji {
        crate::view::save_emoji_prefs(state);
    }
    paint(ui, state);
    if state.borrow().popup.target_schedule {
        ui.set_schedule_text(text.clone().into());
        ui.set_schedule_caret(caret);
        ui.set_schedule_caret_gen(ui.get_schedule_caret_gen() + 1);
        return;
    }
    let _hold = crate::hold_composer(state);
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

fn schedule_rooms(
    ui: &crate::App,
    state: &crate::Shared,
    gen: u64,
    filter: String,
    room_id: String,
) {
    let Some(session) = crate::session(state) else {
        return;
    };
    let weak = ui.as_weak();
    let shared = state.clone();
    // `fetchRoomsFromServerDelayed` throttles at 1000ms after the 500ms filter
    // debounce. The @ popup in this client waits 400ms; channels use the same
    // pause so the two lists feel alike.
    slint::Timer::single_shot(std::time::Duration::from_millis(400), move || {
        if weak.upgrade().is_none() || shared.borrow().popup.gen != gen {
            return;
        }
        let query = filter.clone();
        crate::background(
            move || RoomSpot {
                gen,
                filter,
                rooms: session
                    .spotlight_rooms(&query, &room_id)
                    .map_err(|err| err.to_string()),
            },
            finish_rooms,
        );
    });
}

struct RoomSpot {
    gen: u64,
    filter: String,
    rooms: Result<Vec<zocket_protocol::SpotlightRoom>, String>,
}

fn finish_rooms(ui: &crate::App, state: &crate::Shared, spot: RoomSpot) {
    if state.borrow().popup.gen != spot.gen {
        return;
    }
    let found = match spot.rooms {
        Ok(rooms) => rooms,
        Err(_) => return,
    };
    let channels = {
        let st = state.borrow();
        subscribed_channels(&st.rooms)
    };
    {
        let mut st = state.borrow_mut();
        if st.popup.gen != spot.gen
            || st.popup.kind != PopupKind::Channels
            || st.popup.filter != spot.filter
        {
            return;
        }
        st.popup.rooms = found
            .into_iter()
            .map(|room| Channel {
                id: room.id,
                name: room.name,
                kind: room.kind,
                seen: String::new(),
            })
            .collect();
        st.popup.rows = channel_suggestions(&st.popup.filter, &channels, &st.popup.rooms)
            .iter()
            .map(channel_row)
            .collect();
        if st.popup.rows.is_empty() {
            st.popup.open = false;
        } else {
            st.popup.open = true;
            st.popup.selected = st.popup.selected.min(st.popup.rows.len() - 1);
        }
    }
    paint(ui, state);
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
        if st.popup.gen != spot.gen
            || st.popup.kind != PopupKind::People
            || st.popup.filter != spot.filter
        {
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
        channel_suggestions, command_suggestions, decide, insert_completion, key_effect,
        next_index, open_plan, route_composer, subscribed_channels, suggestions, Channel,
        ComposerSend, KeyEffect, OpenPlan, Person, PopupDecision, PopupKind, KEY_DOWN, KEY_ESCAPE,
        KEY_TAB, KEY_UP,
    };

    fn effect(key: &str, shift: bool, composing: bool, open: bool) -> KeyEffect {
        key_effect(
            key,
            crate::compose::Modifiers {
                shift,
                ..Default::default()
            },
            composing,
            open,
            crate::compose::EnterMode::Normal,
        )
    }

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
        let (text, caret) = insert_completion("ping @al", 8, PopupKind::People, "alice").unwrap();
        assert_eq!(text, "ping @alice ");
        assert_eq!(caret as usize, text.len());
        let (text, caret) =
            insert_completion("ping @al there", 8, PopupKind::People, "alice").unwrap();
        assert_eq!(text, "ping @alice  there");
        assert_eq!(caret as usize, "ping @alice ".len());
        assert!(insert_completion("no token", 8, PopupKind::People, "alice").is_none());
    }

    fn channel(id: &str, name: &str, kind: &str, seen: &str) -> Channel {
        Channel {
            id: id.into(),
            name: name.into(),
            kind: kind.into(),
            seen: seen.into(),
        }
    }

    #[test]
    fn hash_keeps_channels_newest_first_and_caps_at_five() {
        let local = vec![
            channel("1", "general-test", "c", "2020-01-02T00:00:00.000Z"),
            channel("2", "old-test", "c", "2020-01-01T00:00:00.000Z"),
            channel("3", "alice", "d", "2020-01-09T00:00:00.000Z"),
            channel("4", "secrets", "p", "2020-01-04T00:00:00.000Z"),
        ];
        let extra = vec![
            channel("1", "general-test", "c", ""),
            channel("9", "general-archive", "c", ""),
        ];
        let names: Vec<_> = channel_suggestions("gen", &local, &extra)
            .into_iter()
            .map(|room| room.name)
            .collect();
        assert_eq!(names, vec!["general-test", "general-archive"]);
        let icons: Vec<_> = channel_suggestions("sec", &local, &[])
            .into_iter()
            .map(|room| (room.name, room.kind))
            .collect();
        assert_eq!(icons, vec![("secrets".into(), "p".into())]);
        let many: Vec<_> = (0..6)
            .map(|i| {
                channel(
                    &format!("{i}"),
                    &format!("gen-{i}"),
                    "c",
                    &format!("2020-01-{i:02}"),
                )
            })
            .collect();
        let rows = channel_suggestions("gen", &many, &[channel("x", "gen-extra", "c", "")]);
        assert_eq!(rows.len(), 5);
        assert_eq!(rows[0].name, "gen-5");
        assert!(rows.iter().all(|room| room.name != "gen-extra"));
    }

    #[test]
    fn empty_hash_lists_local_channels_only() {
        let local = vec![
            channel("1", "general-test", "c", "2020-02-01T00:00:00.000Z"),
            channel("2", "other", "p", "2020-01-01T00:00:00.000Z"),
        ];
        let names: Vec<_> = channel_suggestions("", &local, &[channel("9", "outside", "c", "")])
            .into_iter()
            .map(|room| room.name)
            .collect();
        assert_eq!(names, vec!["general-test", "other"]);
    }

    #[test]
    fn subscribed_channels_use_the_mention_name() {
        let rooms = vec![
            zocket_protocol::Room {
                id: "1".into(),
                kind: "c".into(),
                name: "Display".into(),
                topic: String::new(),
                unread: 0,
                alert: false,
                favorite: false,
                open: true,
                last_message: String::new(),
                users_count: 0,
                sub: serde_json::json!({
                    "name": "general-test",
                    "t": "c",
                    "ls": "2020-02-01T00:00:00.000Z"
                }),
                room: serde_json::Value::Null,
            },
            zocket_protocol::Room {
                id: "2".into(),
                kind: "d".into(),
                name: "Alice".into(),
                topic: String::new(),
                unread: 0,
                alert: false,
                favorite: false,
                open: true,
                last_message: String::new(),
                users_count: 0,
                sub: serde_json::json!({ "name": "alice", "t": "d" }),
                room: serde_json::Value::Null,
            },
        ];
        let list = subscribed_channels(&rooms);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].name, "general-test");
        assert_eq!(list[0].seen, "2020-02-01T00:00:00.000Z");
    }

    #[test]
    fn insert_channel_and_emoji_tokens() {
        let (text, caret) =
            insert_completion("see #gen", 8, PopupKind::Channels, "general-test").unwrap();
        assert_eq!(text, "see #general-test ");
        assert_eq!(caret as usize, text.len());
        let (text, caret) =
            insert_completion("see #gen there", 8, PopupKind::Channels, "general-test").unwrap();
        assert_eq!(text, "see #general-test  there");
        assert_eq!(caret as usize, "see #general-test ".len());
        let (text, caret) = insert_completion("hi :ta", 6, PopupKind::Emoji, ":tada:").unwrap();
        assert_eq!(text, "hi :tada: ");
        assert_eq!(caret as usize, text.len());
        let (text, caret) =
            insert_completion("hi :ta です", 6, PopupKind::Emoji, ":tada:").unwrap();
        assert_eq!(text, "hi :tada:  です");
        assert_eq!(caret as usize, "hi :tada: ".len());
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
        assert!(matches!(
            decide(false, "see #gen", 8),
            PopupDecision::Open { kind, filter, .. }
                if kind == PopupKind::Channels && filter == "gen"
        ));
        assert!(matches!(
            decide(false, "#", 1),
            PopupDecision::Open { kind, filter, .. }
                if kind == PopupKind::Channels && filter.is_empty()
        ));
        assert_eq!(decide(false, "a#general-test", 14), PopupDecision::Closed);
        assert!(matches!(
            decide(false, "hi :ta", 6),
            PopupDecision::Open { kind, filter, .. }
                if kind == PopupKind::Emoji && filter == "ta"
        ));
        assert_eq!(decide(false, ":t", 2), PopupDecision::Closed);
        assert_eq!(decide(false, ":", 1), PopupDecision::Closed);
        assert_eq!(decide(false, "+:ta", 4), PopupDecision::Closed);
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
        assert_eq!(decide(true, "#general-test", 13), PopupDecision::Closed);
        assert_eq!(decide(true, ":tada", 5), PopupDecision::Closed);
        assert_eq!(effect("\n", false, true, true), KeyEffect::Pass);
        assert_eq!(effect(KEY_UP, false, true, true), KeyEffect::Pass);
        assert_eq!(effect(KEY_DOWN, false, true, true), KeyEffect::Pass);
        assert_eq!(effect(KEY_TAB, false, true, true), KeyEffect::Pass);
        assert_eq!(effect(KEY_ESCAPE, false, true, true), KeyEffect::Pass);
        assert_eq!(effect("a", false, true, true), KeyEffect::Pass);
    }

    #[test]
    fn popup_keys_move_accept_and_close() {
        assert_eq!(effect(KEY_UP, false, false, true), KeyEffect::Move(-1));
        assert_eq!(effect(KEY_DOWN, false, false, true), KeyEffect::Move(1));
        assert_eq!(effect("\n", false, false, true), KeyEffect::Accept);
        assert_eq!(effect("\n", true, false, true), KeyEffect::Accept);
        assert_eq!(effect(KEY_TAB, false, false, true), KeyEffect::Accept);
        assert_eq!(effect(KEY_ESCAPE, false, false, true), KeyEffect::Close);
        assert_eq!(effect("a", false, false, true), KeyEffect::Pass);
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
        assert_eq!(crate::i18n::t("ja", "Channels"), "チャンネル");
        assert_eq!(crate::i18n::t("en", "Channels"), "Channels");
        assert_eq!(crate::i18n::t("ja", "Emoji"), "絵文字");
        assert_eq!(crate::i18n::t("en", "Emoji"), "Emoji");
    }

    #[test]
    fn idle_enter_still_sends_and_shift_enter_inserts_a_newline() {
        assert_eq!(effect("\n", false, false, false), KeyEffect::Send);
        assert_eq!(effect("\n", true, false, false), KeyEffect::Newline);
        assert_eq!(effect(KEY_UP, false, false, false), KeyEffect::Pass);
        assert_eq!(effect(KEY_ESCAPE, false, false, false), KeyEffect::Pass);
    }

    #[test]
    fn alternative_mode_swaps_enter_and_keeps_the_popup_and_the_ime() {
        let alt = crate::compose::EnterMode::Alternative;
        let plain = crate::compose::Modifiers::default();
        let shift = crate::compose::Modifiers {
            shift: true,
            ..Default::default()
        };
        assert_eq!(
            key_effect("\n", plain, false, false, alt),
            KeyEffect::Newline
        );
        assert_eq!(key_effect("\n", shift, false, false, alt), KeyEffect::Send);
        assert_eq!(key_effect("\n", plain, true, false, alt), KeyEffect::Pass);
        assert_eq!(key_effect("\n", shift, false, true, alt), KeyEffect::Accept);
    }

    fn command(
        name: &str,
        params: &str,
        description: &str,
        permissions: &[&str],
        client_only: bool,
    ) -> zocket_protocol::SlashCommand {
        zocket_protocol::SlashCommand {
            command: name.into(),
            params: params.into(),
            description: description.into(),
            permissions: permissions.iter().map(|item| (*item).to_string()).collect(),
            client_only,
        }
    }

    fn sample_commands() -> Vec<zocket_protocol::SlashCommand> {
        vec![
            command(
                "topic",
                "Slash_Topic_Params",
                "Slash_Topic_Description",
                &[],
                false,
            ),
            command("archive", "#channel", "Archive", &[], false),
            command(
                "kick",
                "@username",
                "Remove_someone_from_room",
                &["remove-user"],
                false,
            ),
            command("unarchive", "#channel", "Unarchive", &[], false),
            command(
                "open",
                "room_name",
                "Opens_a_channel_group_or_direct_message",
                &[],
                true,
            ),
        ]
    }

    #[test]
    fn slash_filter_is_a_case_sensitive_substring_sorted_and_capped() {
        let commands = sample_commands();
        let names: Vec<_> = command_suggestions("arc", &commands, |_| false)
            .into_iter()
            .map(|row| row.username)
            .collect();
        assert_eq!(names, vec!["archive", "unarchive"]);
        assert!(command_suggestions("Arc", &commands, |_| true).is_empty());
        let all: Vec<_> = command_suggestions("", &commands, |perm| perm == "remove-user")
            .into_iter()
            .map(|row| row.username)
            .collect();
        assert_eq!(all, vec!["archive", "kick", "open", "topic", "unarchive"]);
        let hidden: Vec<_> = command_suggestions("", &commands, |_| false)
            .into_iter()
            .map(|row| row.username)
            .collect();
        assert!(!hidden.contains(&"kick".to_string()));
        let many: Vec<_> = (0..12)
            .map(|index| command(&format!("c{index:02}"), "", "", &[], false))
            .collect();
        assert_eq!(command_suggestions("", &many, |_| true).len(), 11);
        assert_eq!(command_suggestions("c", &many, |_| true)[0].username, "c00");
    }

    #[test]
    fn slash_token_opens_only_at_the_start_and_ime_keeps_the_keys() {
        assert!(matches!(
            decide(false, "/", 1),
            PopupDecision::Open { kind: PopupKind::Commands, filter, .. } if filter.is_empty()
        ));
        assert!(matches!(
            decide(false, "/ar", 3),
            PopupDecision::Open { kind: PopupKind::Commands, filter, .. } if filter == "ar"
        ));
        assert!(matches!(
            decide(false, "/archive #gen", 8),
            PopupDecision::Open { kind: PopupKind::Commands, filter, .. } if filter == "archive"
        ));
        // A `#` after the command is the channel popup, not the command list.
        assert!(matches!(
            decide(false, "/archive #gen", 13),
            PopupDecision::Open { kind: PopupKind::Channels, filter, .. } if filter == "gen"
        ));
        assert_eq!(decide(false, "/archive hello", 14), PopupDecision::Closed);
        assert_eq!(decide(false, "say /ar", 7), PopupDecision::Closed);
        assert_eq!(decide(false, "hello\n/me", 9), PopupDecision::Closed);
        assert_eq!(decide(true, "/ar", 3), PopupDecision::Closed);
        assert_eq!(effect("\n", false, true, true), KeyEffect::Pass);
        assert_eq!(effect(KEY_UP, false, true, true), KeyEffect::Pass);
        assert_eq!(effect(KEY_DOWN, false, true, true), KeyEffect::Pass);
        assert_eq!(effect(KEY_TAB, false, true, true), KeyEffect::Pass);
        assert_eq!(effect(KEY_ESCAPE, false, true, true), KeyEffect::Pass);
        assert_eq!(effect(KEY_UP, false, false, true), KeyEffect::Move(-1));
        assert_eq!(effect(KEY_DOWN, false, false, true), KeyEffect::Move(1));
        assert_eq!(effect("\n", false, false, true), KeyEffect::Accept);
        assert_eq!(effect(KEY_TAB, false, false, true), KeyEffect::Accept);
        assert_eq!(effect(KEY_ESCAPE, false, false, true), KeyEffect::Close);
        let (text, caret) = insert_completion("/ar", 3, PopupKind::Commands, "archive").unwrap();
        assert_eq!(text, "/archive ");
        assert_eq!(caret as usize, text.len());
        let (text, caret) =
            insert_completion("/ar chive", 3, PopupKind::Commands, "archive").unwrap();
        assert_eq!(text, "/archive  chive");
        assert_eq!(caret as usize, "/archive ".len());
    }

    #[test]
    fn send_routing_matches_process_slash_command() {
        let commands = sample_commands();
        let allow = |perm: &str| perm == "remove-user";
        let deny = |_: &str| false;
        assert_eq!(
            route_composer("hello", &commands, false, deny),
            ComposerSend::Message
        );
        assert_eq!(
            route_composer("/", &commands, false, deny),
            ComposerSend::Message
        );
        assert_eq!(
            route_composer("/ archive", &commands, false, deny),
            ComposerSend::Message
        );
        assert_eq!(
            route_composer(" /archive", &commands, false, deny),
            ComposerSend::Message
        );
        assert_eq!(
            route_composer("/archive #general", &commands, false, deny),
            ComposerSend::Method {
                cmd: "archive".into(),
                params: "#general".into(),
            }
        );
        assert_eq!(
            route_composer("/open general", &commands, false, deny),
            ComposerSend::Client {
                cmd: "open".into(),
                params: "general".into(),
            }
        );
        assert_eq!(
            route_composer("/kick @ada", &commands, false, allow),
            ComposerSend::Method {
                cmd: "kick".into(),
                params: "@ada".into(),
            }
        );
        assert_eq!(
            route_composer("/kick @ada", &commands, false, deny),
            ComposerSend::Unknown {
                command: "kick".into(),
            }
        );
        assert_eq!(
            route_composer("/nope", &commands, false, deny),
            ComposerSend::Unknown {
                command: "nope".into(),
            }
        );
        assert_eq!(
            route_composer("/nope args", &commands, true, deny),
            ComposerSend::Message
        );
        assert_eq!(
            route_composer("/Archive", &commands, false, deny),
            ComposerSend::Unknown {
                command: "Archive".into(),
            }
        );
        assert_eq!(
            crate::i18n::tf("en", "No_such_command", &[("command", "nope")]),
            "No such command: `/nope`"
        );
        assert_eq!(crate::i18n::t("ja", "Commands"), "コマンド");
        assert_eq!(crate::i18n::t("en", "Commands"), "Commands");
        assert_eq!(crate::i18n::t("ja", "Archive"), "アーカイブ");
        assert_eq!(crate::i18n::t("ja", "#channel"), "チャンネル名");
    }

    fn named_room(id: &str, name: &str, kind: &str) -> zocket_protocol::Room {
        zocket_protocol::Room {
            id: id.into(),
            kind: kind.into(),
            name: name.into(),
            topic: String::new(),
            unread: 0,
            alert: false,
            favorite: false,
            open: true,
            last_message: String::new(),
            users_count: 0,
            sub: serde_json::json!({ "name": name, "t": kind }),
            room: serde_json::Value::Null,
        }
    }

    #[test]
    fn open_command_picks_a_room_or_a_direct_message() {
        let rooms = vec![
            named_room("c1", "general", "c"),
            named_room("p1", "secrets", "p"),
            named_room("d1", "ada", "d"),
        ];
        assert_eq!(
            open_plan("#general", &rooms),
            OpenPlan {
                room_id: Some("c1".into()),
                direct: None,
            }
        );
        assert_eq!(
            open_plan("#secrets", &rooms),
            OpenPlan {
                room_id: Some("p1".into()),
                direct: None,
            }
        );
        assert_eq!(
            open_plan("#missing", &rooms),
            OpenPlan {
                room_id: None,
                direct: None,
            }
        );
        assert_eq!(
            open_plan("@ada", &rooms),
            OpenPlan {
                room_id: Some("d1".into()),
                direct: Some("ada".into()),
            }
        );
        assert_eq!(
            open_plan("general", &rooms),
            OpenPlan {
                room_id: Some("c1".into()),
                direct: Some("general".into()),
            }
        );
        assert_eq!(
            open_plan("  ", &rooms),
            OpenPlan {
                room_id: None,
                direct: None,
            }
        );
    }
}
