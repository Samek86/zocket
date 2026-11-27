//! Jitsi confirm and BigBlueButton join / end.
//!
//! `videoFlexTab` asks `Start_video_call`, then calls `jitsi:updateTimeout`
//! every 10 seconds while the tab stays open. The meet page is
//! `JitsiMeetExternalAPI` or `window.open`. This client has no web view, so
//! both settings open the same URL in the system browser. BBB's iframe is
//! the `bbbJoin` URL, opened the same way.

use zocket_protocol::{
    advance_jitsi_timeout, bbb_call_params, bbb_join_url, jitsi_timeout_params, jitsi_url,
    read_jitsi_timeout, set_jitsi_timeout, set_streaming_call, Session,
};

use crate::i18n::t;
use crate::{background, close_flex_tab, notice, session, show_modal, view, App, Shared};

pub fn ask(ui: &App, state: &Shared) {
    let lang = state.borrow().lang.clone();
    show_modal(
        ui,
        state,
        "jitsi-start",
        &t(&lang, "Video_Conference"),
        &t(&lang, "Start_video_call"),
        &t(&lang, "Yes"),
        &t(&lang, "Cancel"),
        false,
        false,
        "",
    );
}

pub fn cancel(ui: &App, state: &Shared) {
    {
        let mut st = state.borrow_mut();
        st.jitsi_gen = st.jitsi_gen.wrapping_add(1);
        st.jitsi_started = false;
    }
    if state.borrow().flex == "video" {
        close_flex_tab(ui, state);
    }
}

pub fn accept(ui: &App, state: &Shared) {
    if !state.borrow().setting_bool("Jitsi_Enabled", false) {
        return;
    }
    let (url, rid) = {
        let st = state.borrow();
        let rid = st.selected.clone();
        let url = jitsi_url(
            st.setting_bool("Jitsi_SSL", true),
            &st.setting_str("Jitsi_Domain", "meet.jit.si"),
            &st.setting_str("Jitsi_URL_Room_Prefix", "RocketChat"),
            &st.setting_str("uniqueID", ""),
            &rid,
        );
        (url, rid)
    };
    let _ = opener::open(&url);
    let gen = {
        let mut st = state.borrow_mut();
        st.jitsi_started = true;
        st.jitsi_gen = st.jitsi_gen.wrapping_add(1);
        let now = chrono::Utc::now().timestamp_millis();
        if let Some(room) = st.rooms.iter_mut().find(|room| room.id == rid) {
            let existing = read_jitsi_timeout(&room.room);
            if let Some(next) = advance_jitsi_timeout(existing, now) {
                set_jitsi_timeout(&mut room.room, next);
            }
        }
        st.jitsi_gen
    };
    view::header(ui, state);
    view::flex(ui, state);
    let Some(session) = session(state) else {
        return;
    };
    let call_rid = rid;
    background(
        move || {
            let result = session
                .call("jitsi:updateTimeout", jitsi_timeout_params(&call_rid))
                .map(|_| ())
                .map_err(|err| err.to_string());
            (gen, result)
        },
        |ui, state, (gen, result)| {
            if state.borrow().jitsi_gen != gen {
                return;
            }
            if let Err(err) = result {
                notice(ui, err);
            }
            schedule(state);
        },
    );
}

fn schedule(state: &Shared) {
    let gen = state.borrow().jitsi_gen;
    let rid = state.borrow().selected.clone();
    let Some(session) = session(state) else {
        return;
    };
    background(
        move || {
            std::thread::sleep(std::time::Duration::from_secs(10));
            let _ = session.call("jitsi:updateTimeout", jitsi_timeout_params(&rid));
            gen
        },
        |ui, state, gen| {
            let stop = {
                let st = state.borrow();
                st.jitsi_gen != gen || st.flex != "video" || !st.jitsi_started
            };
            if stop {
                return;
            }
            let now = chrono::Utc::now().timestamp_millis();
            let rid = state.borrow().selected.clone();
            {
                let mut st = state.borrow_mut();
                if let Some(room) = st.rooms.iter_mut().find(|room| room.id == rid) {
                    let existing = read_jitsi_timeout(&room.room);
                    if let Some(next) = advance_jitsi_timeout(existing, now) {
                        set_jitsi_timeout(&mut room.room, next);
                    }
                }
            }
            view::header(ui, state);
            schedule(state);
        },
    );
}

pub fn bbb_act(_ui: &App, state: &Shared, which: &str) {
    let end = which == "secondary";
    let rid = state.borrow().selected.clone();
    let Some(session) = session(state) else {
        return;
    };
    background(
        move || {
            let method = if end { "bbbEnd" } else { "bbbJoin" };
            let body = session
                .call(method, bbb_call_params(&rid))
                .map_err(|err| err.to_string())?;
            let url = if end {
                String::new()
            } else {
                bbb_join_url(&body).unwrap_or_default()
            };
            Ok::<_, String>((rid, url))
        },
        |ui, state, result| match result {
            Ok((rid, url)) => {
                if !url.is_empty() {
                    let _ = opener::open(&url);
                    let mut st = state.borrow_mut();
                    if let Some(room) = st.rooms.iter_mut().find(|room| room.id == rid) {
                        set_streaming_call(&mut room.room, true);
                    }
                }
                view::header(ui, state);
                view::flex(ui, state);
            }
            Err(err) => notice(ui, err),
        },
    );
}
