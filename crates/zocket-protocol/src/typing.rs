//! Outbound typing, as `packages/rocketchat-ui/client/lib/msgTyping.js` at 0.74.3.
//!
//! `MsgTyping.start` writes `stream-notify-room` `{rid}/typing` with the user's
//! shown name and `true`. A second start inside 10s (`renewTimeout`) is ignored
//! and does not move the idle deadline. Each accepted start arms a 15s timer
//! (`timeout`) that calls `stop`. `chatMessages.startTyping` calls `stop` when
//! the trimmed composer is empty. `send` and `update` call `stop` as well.
//! `stop` sets `renew` back to true, so the next character publishes immediately.
//!
//! The name is `user.name` when `UI_Use_Real_Name` is on, otherwise `username`
//! (`shownName`). The server allows the write only when that same field matches
//! (`Notifications.js` `streamRoom.allowWrite`). Incoming events whose name
//! equals `shownName` are the user's own and are not drawn.
//!
//! `keyup` fires during IME composition in the Chromium shell 0.74.3 ships in,
//! and the textarea value includes the preedit, so an open preedit counts as
//! typing. Arrow keys and other ignored `keyup` codes do not. Closing the
//! window does not: 0.74.3 has no `beforeunload` handler, and `room.js`
//! `onDestroyed` does not call `stop`. A room change does publish `false` for
//! the room just left, because this client has one composer rather than one
//! input per room.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

/// `renewTimeout` in `msgTyping.js`.
pub const RENEW: Duration = Duration::from_secs(10);
/// `timeout` in `msgTyping.js`. Idle stop, and the receiver's hide delay.
pub const IDLE: Duration = Duration::from_secs(15);

/// DDP method `Notifications.notifyRoom` uses (`Meteor.Streamer('notify-room')`).
pub const METHOD: &str = "stream-notify-room";

/// `shownName`: `UI_Use_Real_Name` selects `user.name`, otherwise `username`.
pub fn shown_name(use_real_name: bool, username: &str, real_name: &str) -> String {
    if use_real_name {
        real_name.to_string()
    } else {
        username.to_string()
    }
}

/// True when an incoming `{rid}/typing` argument is this user (`username === shownName(user)`).
pub fn is_own_typing(shown_name: &str, event_user: &str) -> bool {
    !shown_name.is_empty() && shown_name == event_user
}

/// Params array: `[rid + '/typing', shownName, typing]`.
pub fn typing_params(room_id: &str, shown_name: &str, typing: bool) -> Value {
    json!([format!("{room_id}/typing"), shown_name, typing])
}

/// The DDP method frame `ddpConnection.call('stream-notify-room', ...)` sends.
pub fn typing_method_message(id: &str, room_id: &str, shown_name: &str, typing: bool) -> Value {
    crate::ddp::method_call(id, METHOD, typing_params(room_id, shown_name, typing))
}

/// One `typing` write. `typing` is the boolean argument, not "a typing event".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypingNotice {
    pub room_id: String,
    pub typing: bool,
}

#[derive(Debug, Default)]
struct Outbound {
    room: Option<String>,
    /// When `renew` becomes true again. `None` means a start may emit.
    renew_at: Option<Instant>,
    /// When the idle `stop` fires. `None` means this client is not typing.
    stop_at: Option<Instant>,
}

impl Outbound {
    fn keyup(&mut self, now: Instant, room_id: &str, blank: bool) -> Vec<TypingNotice> {
        if room_id.is_empty() {
            return Vec::new();
        }
        if blank {
            return self.stop(room_id);
        }
        self.start(now, room_id)
    }

    fn start(&mut self, now: Instant, room_id: &str) -> Vec<TypingNotice> {
        let mut notices = Vec::new();
        if self
            .room
            .as_deref()
            .is_some_and(|current| current != room_id)
        {
            let previous = self.room.clone().unwrap_or_default();
            notices.extend(self.stop(&previous));
        }
        if self.renew_at.is_some_and(|at| now < at) {
            return notices;
        }
        self.room = Some(room_id.to_string());
        self.renew_at = Some(now + RENEW);
        self.stop_at = Some(now + IDLE);
        notices.push(TypingNotice {
            room_id: room_id.to_string(),
            typing: true,
        });
        notices
    }

    /// `MsgTyping.stop`. Quiet when this room is not the one currently published.
    fn stop(&mut self, room_id: &str) -> Vec<TypingNotice> {
        if room_id.is_empty() || self.room.as_deref() != Some(room_id) || self.stop_at.is_none() {
            return Vec::new();
        }
        self.room = None;
        self.renew_at = None;
        self.stop_at = None;
        vec![TypingNotice {
            room_id: room_id.to_string(),
            typing: false,
        }]
    }

    fn tick(&mut self, now: Instant) -> Vec<TypingNotice> {
        let Some(deadline) = self.stop_at else {
            return Vec::new();
        };
        if now < deadline {
            return Vec::new();
        }
        let Some(room_id) = self.room.clone() else {
            self.renew_at = None;
            self.stop_at = None;
            return Vec::new();
        };
        self.stop(&room_id)
    }
}

/// Composer side of `chatMessages.keyup` / `startTyping` / `stopTyping`.
///
/// `quiet` is a programmatic rewrite (edit load, emoji insert, reply). Those
/// do not go through `keyup`, so they must not publish. An open preedit is
/// not quiet: composition keyups reach `startTyping` in 0.74.3.
#[derive(Debug, Default)]
pub struct ComposerTyping {
    out: Outbound,
    text: String,
    composing: bool,
}

impl ComposerTyping {
    /// `composer-edited`. Same text and no preedit is a cursor move (arrows are
    /// in the `keyup` ignore list). `composing` is true while the IME preedit
    /// is non-empty; that counts as non-blank even when the committed text is empty.
    pub fn edited(
        &mut self,
        now: Instant,
        room_id: &str,
        text: &str,
        composing: bool,
        quiet: bool,
    ) -> Vec<TypingNotice> {
        if room_id.is_empty() {
            self.text = text.to_string();
            self.composing = composing;
            return Vec::new();
        }
        if composing {
            self.text = text.to_string();
            self.composing = true;
            if quiet {
                return Vec::new();
            }
            return self.out.keyup(now, room_id, false);
        }
        let changed = self.composing || self.text != text;
        self.text = text.to_string();
        self.composing = false;
        if !changed || quiet {
            return Vec::new();
        }
        self.out.keyup(now, room_id, text.trim().is_empty())
    }

    /// `chatMessages.send`: the field is cleared and `stopTyping` runs.
    pub fn send(&mut self, room_id: &str) -> Vec<TypingNotice> {
        self.text.clear();
        self.composing = false;
        self.out.stop(room_id)
    }

    /// `chatMessages.update` calls `stopTyping` without clearing a restored draft.
    pub fn stop(&mut self, room_id: &str) -> Vec<TypingNotice> {
        self.out.stop(room_id)
    }

    /// The room that was open. Publishes `false` when this client was typing there.
    pub fn leave_room(&mut self, room_id: &str) -> Vec<TypingNotice> {
        self.out.stop(room_id)
    }

    /// Idle `Meteor.setTimeout(stop, 15000)`.
    pub fn tick(&mut self, now: Instant) -> Vec<TypingNotice> {
        self.out.tick(now)
    }
}

#[cfg(test)]
mod tests {
    use super::{
        is_own_typing, shown_name, typing_method_message, typing_params, ComposerTyping,
        TypingNotice, IDLE, RENEW,
    };
    use serde_json::json;
    use std::time::{Duration, Instant};

    fn at(base: Instant, secs: u64) -> Instant {
        base + Duration::from_secs(secs)
    }

    fn notice(room: &str, typing: bool) -> TypingNotice {
        TypingNotice {
            room_id: room.into(),
            typing,
        }
    }

    #[test]
    fn typing_frame_is_the_stream_notify_room_method() {
        let name = shown_name(false, "sato", "佐藤");
        assert_eq!(name, "sato");
        let frame = typing_method_message("fire-1", "GENERAL", &name, true);
        assert_eq!(
            frame,
            json!({
                "msg": "method",
                "id": "fire-1",
                "method": "stream-notify-room",
                "params": ["GENERAL/typing", "sato", true]
            })
        );
        assert_eq!(
            frame.to_string(),
            r#"{"id":"fire-1","method":"stream-notify-room","msg":"method","params":["GENERAL/typing","sato",true]}"#
        );
        assert_eq!(typing_params("GENERAL", "sato", true), frame["params"]);
    }

    #[test]
    fn real_name_setting_is_the_name_the_server_checks() {
        let name = shown_name(true, "sato", "佐藤");
        assert_eq!(name, "佐藤");
        let frame = typing_method_message("fire-2", "RID", &name, false);
        assert_eq!(frame["params"], json!(["RID/typing", "佐藤", false]));
        assert_eq!(frame["method"], "stream-notify-room");
        assert!(is_own_typing(&name, "佐藤"));
        assert!(!is_own_typing("sato", "佐藤"));
        assert!(!is_own_typing(&name, "sato"));
        assert!(!is_own_typing("", ""));
        assert!(!is_own_typing("sato", "other"));
    }

    #[test]
    fn intervals_match_msg_typing() {
        assert_eq!(RENEW, Duration::from_secs(10));
        assert_eq!(IDLE, Duration::from_secs(15));
    }

    #[test]
    fn first_keyup_emits_true_and_holds_renew_for_ten_seconds() {
        let mut typing = ComposerTyping::default();
        let t0 = Instant::now();
        assert_eq!(
            typing.edited(t0, "R", "a", false, false),
            vec![notice("R", true)]
        );
        assert!(typing.edited(at(t0, 9), "R", "ab", false, false).is_empty());
        assert_eq!(
            typing.edited(at(t0, 10), "R", "abc", false, false),
            vec![notice("R", true)]
        );
    }

    #[test]
    fn keyups_inside_the_renew_window_do_not_move_the_idle_stop() {
        let mut typing = ComposerTyping::default();
        let t0 = Instant::now();
        typing.edited(t0, "R", "a", false, false);
        typing.edited(at(t0, 9), "R", "ab", false, false);
        assert!(typing.tick(at(t0, 14)).is_empty());
        assert_eq!(typing.tick(at(t0, 15)), vec![notice("R", false)]);
        assert!(typing.tick(at(t0, 16)).is_empty());
    }

    #[test]
    fn a_renew_resets_the_fifteen_second_idle_deadline() {
        let mut typing = ComposerTyping::default();
        let t0 = Instant::now();
        typing.edited(t0, "R", "a", false, false);
        assert_eq!(
            typing.edited(at(t0, 10), "R", "ab", false, false),
            vec![notice("R", true)]
        );
        assert!(typing.tick(at(t0, 15)).is_empty());
        assert!(typing.tick(at(t0, 24)).is_empty());
        assert_eq!(typing.tick(at(t0, 25)), vec![notice("R", false)]);
    }

    #[test]
    fn a_blank_composer_stops_and_the_next_character_starts_immediately() {
        let mut typing = ComposerTyping::default();
        let t0 = Instant::now();
        typing.edited(t0, "R", "hi", false, false);
        assert_eq!(
            typing.edited(at(t0, 1), "R", "   ", false, false),
            vec![notice("R", false)]
        );
        assert!(typing
            .edited(at(t0, 2), "R", "   ", false, false)
            .is_empty());
        assert_eq!(
            typing.edited(at(t0, 2), "R", "x", false, false),
            vec![notice("R", true)]
        );
    }

    #[test]
    fn send_stops_once_and_a_second_stop_is_quiet() {
        let mut typing = ComposerTyping::default();
        let t0 = Instant::now();
        typing.edited(t0, "R", "hi", false, false);
        assert_eq!(typing.send("R"), vec![notice("R", false)]);
        assert!(typing.send("R").is_empty());
        assert!(typing.edited(at(t0, 1), "R", "", false, false).is_empty());
        assert_eq!(
            typing.edited(at(t0, 1), "R", "z", false, false),
            vec![notice("R", true)]
        );
    }

    #[test]
    fn leaving_a_room_stops_only_the_room_that_was_typing() {
        let mut typing = ComposerTyping::default();
        let t0 = Instant::now();
        typing.edited(t0, "A", "hi", false, false);
        assert_eq!(typing.leave_room("B"), Vec::new());
        assert_eq!(typing.leave_room("A"), vec![notice("A", false)]);
        assert!(typing.leave_room("A").is_empty());
        // The draft is still "hi". A cursor move in the new room is not a keyup.
        assert!(typing.edited(at(t0, 1), "B", "hi", false, false).is_empty());
        assert_eq!(
            typing.edited(at(t0, 1), "B", "hi!", false, false),
            vec![notice("B", true)]
        );
    }

    #[test]
    fn typing_in_another_room_stops_the_previous_one_first() {
        let mut typing = ComposerTyping::default();
        let t0 = Instant::now();
        typing.edited(t0, "A", "hi", false, false);
        assert_eq!(
            typing.edited(at(t0, 1), "B", "yo", false, false),
            vec![notice("A", false), notice("B", true)]
        );
    }

    #[test]
    fn an_open_preedit_starts_and_renews_like_a_composition_keyup() {
        let mut typing = ComposerTyping::default();
        let t0 = Instant::now();
        assert_eq!(
            typing.edited(t0, "R", "", true, false),
            vec![notice("R", true)]
        );
        assert!(typing.edited(at(t0, 5), "R", "", true, false).is_empty());
        assert_eq!(
            typing.edited(at(t0, 10), "R", "", true, false),
            vec![notice("R", true)]
        );
        // Committing the preedit inside the new renew window does not emit again.
        assert!(typing
            .edited(at(t0, 11), "R", "こんにちは", false, false)
            .is_empty());
        assert!(typing.tick(at(t0, 24)).is_empty());
        assert_eq!(typing.tick(at(t0, 25)), vec![notice("R", false)]);
    }

    #[test]
    fn cancelling_a_preedit_on_an_empty_field_stops() {
        let mut typing = ComposerTyping::default();
        let t0 = Instant::now();
        typing.edited(t0, "R", "", true, false);
        assert_eq!(
            typing.edited(at(t0, 1), "R", "", false, false),
            vec![notice("R", false)]
        );
    }

    #[test]
    fn a_cursor_move_does_not_renew_or_stop() {
        let mut typing = ComposerTyping::default();
        let t0 = Instant::now();
        typing.edited(t0, "R", "hi", false, false);
        assert!(typing
            .edited(at(t0, 10), "R", "hi", false, false)
            .is_empty());
        assert_eq!(typing.tick(at(t0, 15)), vec![notice("R", false)]);
    }

    #[test]
    fn a_quiet_rewrite_does_not_publish_or_reset_idle() {
        let mut typing = ComposerTyping::default();
        let t0 = Instant::now();
        typing.edited(t0, "R", "hi", false, false);
        assert!(typing
            .edited(at(t0, 1), "R", "loaded message", false, true)
            .is_empty());
        assert!(typing.tick(at(t0, 14)).is_empty());
        assert_eq!(typing.tick(at(t0, 15)), vec![notice("R", false)]);
    }

    #[test]
    fn update_stop_leaves_the_restored_draft_unpublished() {
        let mut typing = ComposerTyping::default();
        let t0 = Instant::now();
        typing.edited(t0, "R", "hi", false, false);
        typing.edited(at(t0, 1), "R", "draft", false, true);
        assert_eq!(typing.stop("R"), vec![notice("R", false)]);
        assert!(typing
            .edited(at(t0, 2), "R", "draft", false, false)
            .is_empty());
        assert_eq!(
            typing.edited(at(t0, 2), "R", "draft!", false, false),
            vec![notice("R", true)]
        );
    }
}
