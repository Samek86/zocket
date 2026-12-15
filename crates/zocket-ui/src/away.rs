//! Auto-away from `client/startup/startup.js` and `konecty:user-presence` 2.3.0.
//!
//! `enableAutoAway` (default on) sets `UserPresence.awayTime` to
//! `idleTimeLimit` seconds, or 300 when that value is missing or `0`.
//! Activity (`mousemove`, `mousedown`, `touchend`, `keydown`, `focus`) debounces
//! `UserPresence:online` by one second and restarts the away timer. The timer
//! then calls `UserPresence:away`. The server only changes the dot when
//! `statusDefault` is `online`; the caller passes that in.
//! `start()` runs once. Turning the preference off stops the timer. Turning it
//! back on waits for the next activity, which is what 2.3.0 does because a
//! second `start()` returns immediately.

use std::cell::RefCell;
use std::time::Instant;

use serde_json::json;
use zocket_protocol::Session;

use crate::{session, view, App, Shared};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AwayStep {
    None,
    Online,
    Away,
}

#[derive(Debug, Clone)]
pub struct AwayClock {
    reported: &'static str,
    armed_at: Option<u64>,
    armed_limit: u64,
    activity: Option<u64>,
    started: bool,
}

impl AwayClock {
    pub fn new() -> Self {
        Self {
            reported: "",
            armed_at: None,
            armed_limit: 0,
            activity: None,
            started: false,
        }
    }

    /// First `UserPresence.start` while the socket is up. A later call does
    /// not restart the timer.
    pub fn start(&mut self, now: u64, enabled: bool) {
        if self.started {
            return;
        }
        self.started = true;
        if enabled {
            self.activity = Some(now);
        }
    }

    pub fn activity(&mut self, now: u64) {
        if self.started {
            self.activity = Some(now);
        }
    }

    pub fn reset(&mut self) {
        *self = Self::new();
    }

    /// `limit_ms` is `None` when auto-away is off (`delete awayTime; stopTimer()`).
    pub fn tick(&mut self, now: u64, limit_ms: Option<u64>, default_online: bool) -> AwayStep {
        if !self.started {
            return AwayStep::None;
        }
        let Some(limit_ms) = limit_ms else {
            self.armed_at = None;
            // Auto-away off still returns an auto-away user to online on
            // activity; only the away timer stops.
            if let Some(at) = self.activity {
                if now.saturating_sub(at) >= 1_000 {
                    self.activity = None;
                    if self.reported != "online" {
                        self.reported = "online";
                        if default_online {
                            return AwayStep::Online;
                        }
                    }
                }
            }
            return AwayStep::None;
        };
        if let Some(at) = self.activity {
            if now.saturating_sub(at) >= 1_000 {
                self.activity = None;
                self.armed_at = Some(now);
                self.armed_limit = limit_ms;
                if self.reported != "online" {
                    self.reported = "online";
                    if default_online {
                        return AwayStep::Online;
                    }
                }
            }
        }
        if let Some(armed) = self.armed_at {
            if now.saturating_sub(armed) >= self.armed_limit && self.reported != "away" {
                self.reported = "away";
                self.armed_at = None;
                if default_online {
                    return AwayStep::Away;
                }
            }
        }
        AwayStep::None
    }
}

impl Default for AwayClock {
    fn default() -> Self {
        Self::new()
    }
}

thread_local! {
    static CLOCK: RefCell<AwayClock> = RefCell::new(AwayClock::new());
    static STARTED: RefCell<Option<Instant>> = const { RefCell::new(None) };
}

fn now_ms() -> u64 {
    STARTED.with(|slot| {
        let mut slot = slot.borrow_mut();
        let start = slot.get_or_insert_with(Instant::now);
        start.elapsed().as_millis() as u64
    })
}

pub fn reset() {
    CLOCK.with(|clock| clock.borrow_mut().reset());
}

pub fn note_activity() {
    let now = now_ms();
    CLOCK.with(|clock| clock.borrow_mut().activity(now));
}

fn default_online(me: &serde_json::Value) -> bool {
    // `statusDefault` is the manual choice. Its absence means online;
    // falling back to the live `status` would read the auto-away value
    // itself and never restore online after reopening the app.
    match me.get("statusDefault").and_then(|value| value.as_str()) {
        Some(status) => status == "online",
        None => true,
    }
}

/// One poll. No session means logged out: the next login starts the timer again.
pub fn tick(ui: &App, state: &Shared) {
    if session(state).is_none() {
        reset();
        return;
    }
    let (limit, online, user_id) = {
        let st = state.borrow();
        (
            crate::prefs::auto_away_ms(&st.prefs),
            default_online(&st.me),
            st.me
                .get("_id")
                .and_then(|value| value.as_str())
                .unwrap_or("")
                .to_string(),
        )
    };
    let now = now_ms();
    let step = CLOCK.with(|clock| {
        let mut clock = clock.borrow_mut();
        clock.start(now, limit.is_some());
        clock.tick(now, limit, online)
    });
    let (status, method) = match step {
        AwayStep::Online => ("online", "UserPresence:online"),
        AwayStep::Away => ("away", "UserPresence:away"),
        AwayStep::None => return,
    };
    {
        let mut st = state.borrow_mut();
        if let Some(obj) = st.me.as_object_mut() {
            obj.insert("status".into(), json!(status));
        }
        let name = st.my_username();
        if !name.is_empty() {
            st.presence.insert(name, status.to_string());
        }
    }
    view::me(ui, state);
    view::sidebar(ui, state);
    let Some(session) = session(state) else {
        return;
    };
    std::thread::spawn(move || {
        let params = if user_id.is_empty() {
            json!([])
        } else {
            json!([user_id])
        };
        let _ = session.call(method, params);
    });
}

#[cfg(test)]
mod tests {
    use super::{AwayClock, AwayStep};

    #[test]
    fn idle_goes_away_and_activity_comes_back() {
        let mut clock = AwayClock::new();
        clock.start(0, true);
        assert_eq!(clock.tick(999, Some(5_000), true), AwayStep::None);
        assert_eq!(clock.tick(1_000, Some(5_000), true), AwayStep::Online);
        assert_eq!(clock.tick(5_999, Some(5_000), true), AwayStep::None);
        assert_eq!(clock.tick(6_000, Some(5_000), true), AwayStep::Away);
        clock.activity(6_100);
        assert_eq!(clock.tick(7_099, Some(5_000), true), AwayStep::None);
        assert_eq!(clock.tick(7_100, Some(5_000), true), AwayStep::Online);
        assert_eq!(clock.tick(12_100, Some(5_000), true), AwayStep::Away);
    }

    #[test]
    fn turning_auto_away_off_stops_the_timer() {
        let mut clock = AwayClock::new();
        clock.start(0, true);
        assert_eq!(clock.tick(1_000, Some(5_000), true), AwayStep::Online);
        assert_eq!(clock.tick(2_000, None, true), AwayStep::None);
        assert_eq!(clock.tick(20_000, None, true), AwayStep::None);
        // A second start does not arm the timer. The next activity does.
        clock.start(21_000, true);
        assert_eq!(clock.tick(30_000, Some(5_000), true), AwayStep::None);
        clock.activity(30_000);
        // Still reported online, so the debounce only restarts the timer.
        assert_eq!(clock.tick(31_000, Some(5_000), true), AwayStep::None);
        assert_eq!(clock.tick(36_000, Some(5_000), true), AwayStep::Away);
    }

    #[test]
    fn away_status_without_a_manual_default_restores_online() {
        let me = serde_json::json!({"status": "away"});
        assert!(super::default_online(&me));
        let manual = serde_json::json!({"status": "away", "statusDefault": "away"});
        assert!(!super::default_online(&manual));
        // Even with auto-away off, activity restores online.
        let mut clock = AwayClock::new();
        clock.start(0, false);
        clock.activity(100);
        assert_eq!(clock.tick(1_100, None, true), AwayStep::Online);
    }

    #[test]
    fn a_busy_default_does_not_call_the_method() {
        let mut clock = AwayClock::new();
        clock.start(0, true);
        assert_eq!(clock.tick(1_000, Some(5_000), false), AwayStep::None);
        assert_eq!(clock.tick(6_000, Some(5_000), false), AwayStep::None);
    }

    #[test]
    fn moving_the_pointer_restarts_the_away_delay() {
        let mut clock = AwayClock::new();
        clock.start(0, true);
        assert_eq!(clock.tick(1_000, Some(5_000), true), AwayStep::Online);
        clock.activity(4_000);
        assert_eq!(clock.tick(4_999, Some(5_000), true), AwayStep::None);
        // Debounce fires at 5s and arms a fresh 5s timer, so 6s is not away.
        assert_eq!(clock.tick(5_000, Some(5_000), true), AwayStep::None);
        assert_eq!(clock.tick(9_999, Some(5_000), true), AwayStep::None);
        assert_eq!(clock.tick(10_000, Some(5_000), true), AwayStep::Away);
    }
}
