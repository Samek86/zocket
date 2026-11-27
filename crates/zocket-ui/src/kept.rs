//! History and scroll for the rooms `RoomManager` has not closed yet.

use std::collections::HashMap;

use zocket_protocol::{ChatMessage, OpenOutcome, RoomSlots};

/// `roomExit` stores `10e10` when the message list is at the bottom.
/// Anything else is the list `content-y` to put back.
#[derive(Clone, Debug)]
pub enum RoomScroll {
    Bottom,
    Offset(f32),
}

/// One room's message window, kept while the room stays inside the cap.
#[derive(Clone, Debug)]
pub struct RoomWindow {
    pub messages: Vec<ChatMessage>,
    pub history_more: bool,
    pub history_start: bool,
    pub history_next: bool,
    pub history_loading: bool,
    pub history_unseen: bool,
    pub unread_bar: String,
    /// `history_gen` of the load that was in flight when the room was parked.
    pub load_gen: u64,
    pub scroll: RoomScroll,
    pub room_roles: HashMap<String, Vec<String>>,
}

#[derive(Debug)]
pub struct KeptRooms {
    slots: RoomSlots,
    windows: HashMap<String, RoomWindow>,
    force: bool,
}

impl Default for KeptRooms {
    fn default() -> Self {
        Self {
            slots: RoomSlots::new(5),
            windows: HashMap::new(),
            force: false,
        }
    }
}

impl KeptRooms {
    pub fn set_max(&mut self, max: i64) {
        self.slots.set_max(max);
    }

    pub fn open(&mut self, rid: &str) -> OpenOutcome {
        self.slots.open(rid)
    }

    pub fn is_open(&self, rid: &str) -> bool {
        self.slots.is_open(rid)
    }

    pub fn ids(&self) -> Vec<String> {
        self.slots.ids()
    }

    /// Shell Reload refetches the room on screen. A warm room would otherwise
    /// keep the history it already has.
    pub fn force_reload(&mut self) {
        self.force = true;
    }

    pub fn take_force(&mut self) -> bool {
        let force = self.force;
        self.force = false;
        force
    }

    pub fn close_all(&mut self) {
        self.slots.close_all();
        self.windows.clear();
        self.force = false;
    }

    pub fn drop_window(&mut self, rid: &str) {
        self.windows.remove(rid);
    }

    pub fn has_window(&self, rid: &str) -> bool {
        self.windows.contains_key(rid)
    }

    pub fn park(&mut self, rid: &str, window: RoomWindow) {
        if self.slots.is_open(rid) {
            self.windows.insert(rid.to_string(), window);
        }
    }

    pub fn take(&mut self, rid: &str) -> Option<RoomWindow> {
        self.windows.remove(rid)
    }

    pub fn parked_gen(&self, rid: &str) -> Option<u64> {
        self.windows.get(rid).map(|window| window.load_gen)
    }

    pub fn window(&self, rid: &str) -> Option<&RoomWindow> {
        self.windows.get(rid)
    }

    pub fn window_mut(&mut self, rid: &str) -> Option<&mut RoomWindow> {
        self.windows.get_mut(rid)
    }
}
