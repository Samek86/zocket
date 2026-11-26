//! Microphone takes and the audio player.
//!
//! 0.74.3 records with the browser, encodes MP3, and uploads through
//! `fileUploadHandler` then `sendFileMessage`. A native client sends the same
//! file to `POST /api/v1/rooms.upload/:rid`, which calls `sendFileMessage`.
//! Playback is the `<audio controls>` attachment: play, a track, and the time.

use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::Instant;

use zocket_protocol::{file_name, format_elapsed, wav_duration_ms, Session, AUDIO_MIME};

use crate::i18n;
use crate::{background, notice, session, App, Shared};

pub fn start(ui: &App, state: &Shared) {
    if ui.get_audio_phase() != "" {
        return;
    }
    if !ui.get_audio_enabled() {
        notice(
            ui,
            i18n::t(&state.borrow().lang, "Message_AudioRecorderEnabled"),
        );
        return;
    }
    let path = std::env::temp_dir().join(format!("zocket-audio-{}.wav", std::process::id()));
    match Command::new("parecord")
        .args([
            "--file-format=wav",
            "--channels=1",
            "--rate=44100",
            "--format=s16le",
        ])
        .arg(&path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(child) => {
            let mut st = state.borrow_mut();
            st.audio_child = Some(child);
            st.audio_path = path.display().to_string();
            st.audio_started = Some(Instant::now());
            drop(st);
            ui.set_audio_phase("recording".into());
            ui.set_audio_time("00:00".into());
        }
        Err(err) => notice(ui, err.to_string()),
    }
}

pub fn cancel(ui: &App, state: &Shared) {
    let (child, path) = {
        let mut st = state.borrow_mut();
        (st.audio_child.take(), st.audio_path.clone())
    };
    state.borrow_mut().audio_started = None;
    ui.set_audio_phase("".into());
    ui.set_audio_time("00:00".into());
    if let Some(mut child) = child {
        stop_child(&mut child);
    }
    if !path.is_empty() {
        let _ = std::fs::remove_file(path);
    }
}

pub fn confirm(ui: &App, state: &Shared) {
    let Some(session) = session(state) else {
        cancel(ui, state);
        return;
    };
    let (child, path, room) = {
        let mut st = state.borrow_mut();
        let room = st.selected.clone();
        (st.audio_child.take(), st.audio_path.clone(), room)
    };
    state.borrow_mut().audio_started = None;
    if child.is_none() || path.is_empty() || room.is_empty() {
        ui.set_audio_phase("".into());
        return;
    }
    ui.set_audio_phase("uploading".into());
    let label = i18n::t(&state.borrow().lang, "Audio record");
    background(
        move || {
            if let Some(mut child) = child {
                stop_child(&mut child);
            }
            let bytes = encode_mp3(PathBuf::from(&path))?;
            let _ = std::fs::remove_file(&path);
            session
                .upload(&room, &file_name(&label), AUDIO_MIME, bytes, "")
                .map(|_| ())
                .map_err(|err| err.to_string())
        },
        |ui, _state, result| {
            ui.set_audio_phase("".into());
            ui.set_audio_time("00:00".into());
            if let Err(err) = result {
                notice(ui, err);
            }
        },
    );
}

pub fn tick(ui: &App, state: &Shared) {
    if let Some(started) = state.borrow().audio_started {
        ui.set_audio_time(format_elapsed(started.elapsed().as_millis() as u64).into());
        let failed = state
            .borrow_mut()
            .audio_child
            .as_mut()
            .and_then(|child| child.try_wait().ok().flatten())
            .is_some_and(|status| !status.success());
        if failed {
            notice(ui, "Could not record audio");
            cancel(ui, state);
        }
    }
    let finished = state
        .borrow_mut()
        .play_child
        .as_mut()
        .and_then(|child| child.try_wait().ok().flatten())
        .is_some();
    if finished {
        stop_playback(ui, state);
        return;
    }
    let (started, secs) = {
        let st = state.borrow();
        (st.play_started, st.play_secs)
    };
    if let (Some(started), secs) = (started, secs) {
        if secs > 0.0 {
            let progress = (started.elapsed().as_secs_f32() / secs).min(1.0);
            ui.set_play_progress(progress);
            if progress >= 1.0 {
                stop_playback(ui, state);
            }
        }
    }
}

pub fn toggle(ui: &App, state: &Shared, id: String, index: i32) {
    let key = format!("{id}:{index}");
    let link = state
        .borrow()
        .messages
        .iter()
        .find(|m| m.id == id)
        .and_then(|m| {
            let attachment = m.raw.pointer(&format!("/attachments/{index}"))?;
            attachment
                .get("audio_url")
                .or_else(|| attachment.get("title_link"))
                .and_then(|v| v.as_str())
                .map(str::to_string)
        });
    play_link(ui, state, key, link);
}

/// `oembedAudioWidget` `<audio controls src="{{url}}">`.
pub fn toggle_preview(ui: &App, state: &Shared, id: String, index: i32) {
    let key = format!("u:{id}:{index}");
    let link = {
        let st = state.borrow();
        st.messages
            .iter()
            .chain(st.flex_messages.iter())
            .find(|message| message.id == id)
            .and_then(|message| {
                message
                    .raw
                    .pointer(&format!("/urls/{index}/url"))
                    .and_then(|value| value.as_str())
                    .map(str::to_string)
            })
    };
    play_link(ui, state, key, link);
}

fn play_link(ui: &App, state: &Shared, key: String, link: Option<String>) {
    if ui.get_playing_id() == key {
        stop_playback(ui, state);
        return;
    }
    stop_playback(ui, state);
    let Some(session) = session(state) else {
        return;
    };
    let Some(link) = link else {
        return;
    };
    background(
        move || -> Result<(String, PathBuf, Child, f32), String> {
            let (_kind, bytes) = session.get_bytes(&link).map_err(|err| err.to_string())?;
            let name = link.rsplit('/').next().unwrap_or("audio");
            let path =
                std::env::temp_dir().join(format!("zocket-play-{}", name.replace("%20", " ")));
            std::fs::write(&path, &bytes).map_err(|err| err.to_string())?;
            let secs = wav_duration_ms(&bytes)
                .map(|ms| ms as f32 / 1000.0)
                .unwrap_or(0.0);
            let child = spawn_player(&path)?;
            Ok((key, path, child, secs))
        },
        |ui, state, result| match result {
            Ok((key, path, child, secs)) => {
                let mut st = state.borrow_mut();
                st.play_child = Some(child);
                st.play_path = path.display().to_string();
                st.play_started = Some(Instant::now());
                st.play_secs = probe_seconds(&path).unwrap_or(secs);
                drop(st);
                ui.set_playing_id(key.into());
                ui.set_play_progress(0.0);
            }
            Err(err) => notice(ui, err),
        },
    );
}

pub(crate) fn stop_playback(ui: &App, state: &Shared) {
    let (child, path) = {
        let mut st = state.borrow_mut();
        st.play_started = None;
        st.play_secs = 0.0;
        (st.play_child.take(), st.play_path.clone())
    };
    if let Some(mut child) = child {
        let _ = child.kill();
        let _ = child.wait();
    }
    if !path.is_empty() {
        let _ = std::fs::remove_file(path);
        state.borrow_mut().play_path.clear();
    }
    ui.set_playing_id("".into());
    ui.set_play_progress(0.0);
}

fn stop_child(child: &mut Child) {
    #[cfg(unix)]
    {
        let _ = Command::new("kill")
            .args(["-INT", &child.id().to_string()])
            .status();
    }
    #[cfg(not(unix))]
    {
        let _ = child.kill();
    }
    let _ = child.wait();
}

fn encode_mp3(wav: PathBuf) -> Result<Vec<u8>, String> {
    let wav_len = std::fs::metadata(&wav).map(|meta| meta.len()).unwrap_or(0);
    if wav_len < 1000 {
        let _ = std::fs::remove_file(&wav);
        return Err("the recording was empty".into());
    }
    let mp3 = wav.with_extension("mp3");
    let status = Command::new("ffmpeg")
        .args(["-y", "-loglevel", "error", "-i"])
        .arg(&wav)
        .args([
            "-vn",
            "-ac",
            "1",
            "-ar",
            "44100",
            "-c:a",
            "libmp3lame",
            "-q:a",
            "5",
        ])
        .arg(&mp3)
        .status()
        .map_err(|err| err.to_string())?;
    if !status.success() {
        return Err("could not encode the recording".into());
    }
    let bytes = std::fs::read(&mp3).map_err(|err| err.to_string())?;
    let _ = std::fs::remove_file(&mp3);
    if bytes.len() < 128 {
        return Err("the recording was empty".into());
    }
    Ok(bytes)
}

fn spawn_player(path: &PathBuf) -> Result<Child, String> {
    Command::new("ffmpeg")
        .args(["-loglevel", "error", "-i"])
        .arg(path)
        .args(["-f", "pulse", "default"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|err| err.to_string())
}

fn probe_seconds(path: &PathBuf) -> Option<f32> {
    let output = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-show_entries",
            "format=duration",
            "-of",
            "default=nw=1:nk=1",
        ])
        .arg(path)
        .output()
        .ok()?;
    let text = String::from_utf8(output.stdout).ok()?;
    text.trim().parse().ok()
}
