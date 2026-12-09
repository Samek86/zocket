//! `RoomManager` keeps a few rooms open (`packages/rocketchat-ui-utils/client/lib/RoomManager.js`).
//!
//! `rc-maxRoomsOpen` is `parseInt(localStorage.getItem('rc-maxRoomsOpen')) || 5`.
//! Opening a room that is already ready closes the least recently seen rooms
//! past that cap. A room opened for the first time does not. Each open room
//! keeps `stream-room-messages`, `deleteMessage`, `deleteMessageBulk`, and
//! `webrtc` (`WebRTCClass` listens on `stream-notify-room` for `status`).
//! Typing stays on the room on screen (`msgTyping.js` follows `openedRoom`).

use std::collections::HashSet;

/// `parseInt(localStorage.getItem('rc-maxRoomsOpen')) || 5`.
///
/// Missing, blank, and `0` are 5. A leading number is kept (`"8abc"` is 8).
/// A negative number is kept: `closeOlderRooms` then uses `Array.slice`.
pub fn max_rooms_open(stored: Option<&str>) -> i64 {
    let Some(stored) = stored.map(str::trim).filter(|text| !text.is_empty()) else {
        return 5;
    };
    match crate::admin_pages::js_parse_int(stored) {
        Some(value) if value != 0 => value,
        _ => 5,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct OpenRoom {
    rid: String,
    /// Higher is more recently seen. `lastSeen = new Date` in the web client.
    last_seen: u64,
    ready: bool,
}

/// Rooms `RoomManager.openedRooms` is holding.
#[derive(Clone, Debug)]
pub struct RoomSlots {
    rooms: Vec<OpenRoom>,
    clock: u64,
    max: i64,
}

/// What `RoomManager.open` did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenOutcome {
    /// Rooms `close` dropped. Their history is cleared.
    pub closed: Vec<String>,
    /// The room was already ready, so its history and scroll stay.
    pub reuse: bool,
}

impl RoomSlots {
    pub fn new(max: i64) -> Self {
        Self {
            rooms: Vec::new(),
            clock: 0,
            max,
        }
    }

    pub fn set_max(&mut self, max: i64) {
        self.max = max;
    }

    pub fn is_open(&self, rid: &str) -> bool {
        self.rooms.iter().any(|room| room.rid == rid)
    }

    pub fn ids(&self) -> Vec<String> {
        self.rooms.iter().map(|room| room.rid.clone()).collect()
    }

    /// `RoomManager.open`. A new room starts not ready, so this call does not
    /// close anything. The computation then marks it ready. The next open of
    /// a ready room runs `closeOlderRooms`.
    pub fn open(&mut self, rid: &str) -> OpenOutcome {
        if rid.is_empty() {
            return OpenOutcome {
                closed: Vec::new(),
                reuse: false,
            };
        }
        self.clock = self.clock.saturating_add(1);
        let now = self.clock;
        let was_ready = if let Some(room) = self.rooms.iter_mut().find(|room| room.rid == rid) {
            let ready = room.ready;
            room.last_seen = now;
            ready
        } else {
            self.rooms.push(OpenRoom {
                rid: rid.to_string(),
                last_seen: now,
                ready: false,
            });
            false
        };
        let closed = if was_ready {
            self.close_older()
        } else {
            Vec::new()
        };
        let still = self.rooms.iter().any(|room| room.rid == rid);
        if let Some(room) = self.rooms.iter_mut().find(|room| room.rid == rid) {
            room.ready = true;
        }
        OpenOutcome {
            closed,
            reuse: was_ready && still,
        }
    }

    /// `_.sortBy(values, 'lastSeen').reverse().slice(maxRoomsOpen)`.
    fn close_older(&mut self) -> Vec<String> {
        if self.rooms.len() as i64 <= self.max {
            return Vec::new();
        }
        let mut ranked: Vec<(u64, usize)> = self
            .rooms
            .iter()
            .enumerate()
            .map(|(index, room)| (room.last_seen, index))
            .collect();
        ranked.sort_by(|left, right| left.0.cmp(&right.0).then(left.1.cmp(&right.1)));
        ranked.reverse();
        let start = slice_start(ranked.len(), self.max);
        let closing: Vec<String> = ranked
            .iter()
            .skip(start)
            .map(|(_, index)| self.rooms[*index].rid.clone())
            .collect();
        let drop: HashSet<&str> = closing.iter().map(String::as_str).collect();
        self.rooms.retain(|room| !drop.contains(room.rid.as_str()));
        closing
    }

    pub fn close_all(&mut self) -> Vec<String> {
        let ids = self.ids();
        self.rooms.clear();
        ids
    }
}

/// `Array.prototype.slice` start index. A negative max keeps the tail.
fn slice_start(len: usize, max: i64) -> usize {
    if max < 0 {
        let n = usize::try_from(max.checked_neg().unwrap_or(i64::MAX)).unwrap_or(usize::MAX);
        len.saturating_sub(n)
    } else {
        usize::try_from(max).unwrap_or(usize::MAX)
    }
}

/// One DDP subscription this client holds for an open room.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeldRoom {
    pub room_id: String,
    pub sub_ids: Vec<String>,
}

/// Message and delete streams for the open set, plus typing for the visible room.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct HeldStreams {
    pub rooms: Vec<HeldRoom>,
    pub typing_room: String,
    pub typing_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StreamChange {
    Unsub {
        id: String,
    },
    Sub {
        id: String,
        name: &'static str,
        event: String,
    },
}

/// Diff the subscriptions `RoomManager` and `MsgTyping` would hold.
///
/// Message and delete streams follow `open`. Typing follows `visible` only.
/// Ids continue from `next_id` as `room-{n}`.
pub fn plan_stream_sync(
    held: &HeldStreams,
    visible: &str,
    open: &[String],
    mut next_id: u32,
) -> (Vec<StreamChange>, HeldStreams, u32) {
    let mut changes = Vec::new();
    let want: HashSet<&str> = open
        .iter()
        .map(String::as_str)
        .filter(|id| !id.is_empty())
        .collect();
    let mut rooms = Vec::new();
    for room in &held.rooms {
        if want.contains(room.room_id.as_str()) {
            rooms.push(room.clone());
        } else {
            for id in &room.sub_ids {
                changes.push(StreamChange::Unsub { id: id.clone() });
            }
        }
    }
    for room_id in open {
        if room_id.is_empty() || rooms.iter().any(|room| room.room_id == *room_id) {
            continue;
        }
        let mut sub_ids = Vec::new();
        for (name, event) in [
            ("stream-room-messages", room_id.clone()),
            ("stream-notify-room", format!("{room_id}/deleteMessage")),
            ("stream-notify-room", format!("{room_id}/deleteMessageBulk")),
            ("stream-notify-room", format!("{room_id}/webrtc")),
        ] {
            next_id = next_id.saturating_add(1);
            let id = format!("room-{next_id}");
            changes.push(StreamChange::Sub {
                id: id.clone(),
                name,
                event,
            });
            sub_ids.push(id);
        }
        rooms.push(HeldRoom {
            room_id: room_id.clone(),
            sub_ids,
        });
    }
    let mut typing_room = held.typing_room.clone();
    let mut typing_id = held.typing_id.clone();
    if typing_room != visible {
        if !typing_id.is_empty() {
            changes.push(StreamChange::Unsub {
                id: typing_id.clone(),
            });
            typing_id.clear();
            typing_room.clear();
        }
        if !visible.is_empty() {
            next_id = next_id.saturating_add(1);
            let id = format!("room-{next_id}");
            changes.push(StreamChange::Sub {
                id: id.clone(),
                name: "stream-notify-room",
                event: format!("{visible}/typing"),
            });
            typing_id = id;
            typing_room = visible.to_string();
        }
    }
    (
        changes,
        HeldStreams {
            rooms,
            typing_room,
            typing_id,
        },
        next_id,
    )
}

/// `RoomManager` does not insert a `t: command` row, and it drops the stream
/// while `hasMoreNext` is set.
pub fn keep_live_message(has_more_next: bool, kind: &str) -> bool {
    kind != "command" && !has_more_next
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open_all(slots: &mut RoomSlots, ids: &[&str]) {
        for id in ids {
            let outcome = slots.open(id);
            assert!(
                outcome.closed.is_empty(),
                "{id} closed {:?}",
                outcome.closed
            );
            assert!(!outcome.reuse);
        }
    }

    #[test]
    fn max_rooms_open_matches_parse_int_or_five() {
        assert_eq!(max_rooms_open(None), 5);
        assert_eq!(max_rooms_open(Some("")), 5);
        assert_eq!(max_rooms_open(Some("0")), 5);
        assert_eq!(max_rooms_open(Some("nope")), 5);
        assert_eq!(max_rooms_open(Some("  3")), 3);
        assert_eq!(max_rooms_open(Some("8abc")), 8);
        assert_eq!(max_rooms_open(Some("-2")), -2);
    }

    #[test]
    fn a_new_room_does_not_close_older_ones() {
        let mut slots = RoomSlots::new(2);
        open_all(&mut slots, &["a", "b", "c"]);
        assert_eq!(slots.ids(), ["a", "b", "c"]);
    }

    #[test]
    fn revisiting_a_ready_room_closes_the_least_recently_seen() {
        let mut slots = RoomSlots::new(5);
        open_all(&mut slots, &["a", "b", "c", "d", "e", "f"]);
        let outcome = slots.open("a");
        assert!(outcome.reuse);
        assert_eq!(outcome.closed, ["b"]);
        assert_eq!(slots.ids(), ["a", "c", "d", "e", "f"]);
        assert!(slots.is_open("a"));
        assert!(!slots.is_open("b"));
    }

    #[test]
    fn five_ready_rooms_stay_when_the_newest_is_opened_again() {
        let mut slots = RoomSlots::new(5);
        open_all(&mut slots, &["a", "b", "c", "d", "e"]);
        let outcome = slots.open("e");
        assert!(outcome.reuse);
        assert!(outcome.closed.is_empty());
        assert_eq!(slots.ids().len(), 5);
    }

    #[test]
    fn a_negative_cap_uses_slice_from_the_end() {
        let mut slots = RoomSlots::new(-1);
        open_all(&mut slots, &["a", "b", "c"]);
        let outcome = slots.open("a");
        assert!(outcome.reuse);
        assert_eq!(outcome.closed, ["b"]);
        assert_eq!(slots.ids(), ["a", "c"]);
    }

    #[test]
    fn logout_closes_every_room() {
        let mut slots = RoomSlots::new(5);
        open_all(&mut slots, &["a", "b"]);
        let closed = slots.close_all();
        assert_eq!(closed, ["a", "b"]);
        assert!(slots.ids().is_empty());
    }

    #[test]
    fn streams_follow_the_open_set_and_typing_follows_the_visible_room() {
        let (changes, held, next) =
            plan_stream_sync(&HeldStreams::default(), "a", &["a".into()], 0);
        assert_eq!(next, 5);
        assert_eq!(held.typing_room, "a");
        assert_eq!(held.rooms.len(), 1);
        assert_eq!(
            held.rooms[0].sub_ids,
            ["room-1", "room-2", "room-3", "room-4"]
        );
        assert!(changes.iter().any(|change| matches!(
            change,
            StreamChange::Sub { name: "stream-room-messages", event, .. } if event == "a"
        )));
        assert!(changes.iter().any(|change| matches!(
            change,
            StreamChange::Sub { event, .. } if event == "a/typing"
        )));

        let (changes, held, next) = plan_stream_sync(&held, "b", &["a".into(), "b".into()], next);
        assert_eq!(next, 10);
        assert_eq!(held.rooms.len(), 2);
        assert_eq!(held.typing_room, "b");
        assert!(changes.iter().any(|change| matches!(
            change,
            StreamChange::Unsub { id } if id == "room-5"
        )));
        assert!(changes.iter().any(|change| matches!(
            change,
            StreamChange::Sub { event, .. } if event == "b/deleteMessage"
        )));
        assert!(!changes.iter().any(|change| matches!(
            change,
            StreamChange::Unsub { id } if id == "room-1"
        )));

        let (changes, held, _) = plan_stream_sync(&held, "", &["b".into()], next);
        assert_eq!(held.rooms.len(), 1);
        assert_eq!(held.rooms[0].room_id, "b");
        assert!(held.typing_id.is_empty());
        assert!(changes.iter().any(|change| matches!(
            change,
            StreamChange::Unsub { id } if id == "room-1" || id == "room-2" || id == "room-3"
        )));
    }

    #[test]
    fn the_same_open_set_does_not_resubscribe() {
        let (_, held, next) = plan_stream_sync(&HeldStreams::default(), "a", &["a".into()], 0);
        let (changes, again, next_again) = plan_stream_sync(&held, "a", &["a".into()], next);
        assert!(changes.is_empty());
        assert_eq!(again, held);
        assert_eq!(next_again, next);
    }

    #[test]
    fn command_rows_and_a_forward_window_are_not_inserted() {
        assert!(!keep_live_message(false, "command"));
        assert!(!keep_live_message(true, "uj"));
        assert!(keep_live_message(false, ""));
        assert!(keep_live_message(false, "uj"));
    }
}
