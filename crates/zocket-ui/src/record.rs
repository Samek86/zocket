//! Microphone takes and the audio player.
//!
//! 0.74.3 records with the browser, encodes MP3, and uploads through
//! `fileUploadHandler` then `sendFileMessage`. A native client sends the same
//! file to `POST /api/v1/rooms.upload/:rid`, which calls `sendFileMessage`.
//! Playback is the `<audio controls>` attachment: play, a track, and the time.

use std::io::Read;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use zocket_protocol::{file_name, format_elapsed, wav_duration_ms, Session, AUDIO_MIME};

use crate::i18n;
use crate::{background, mf, notice, session, App, Shared};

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
    let found = state
        .borrow()
        .messages
        .iter()
        .find(|m| m.id == id)
        .and_then(|m| {
            let attachment = m.raw.pointer(&format!("/attachments/{index}"))?;
            let audio = attachment
                .get("audio_url")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let video = attachment
                .get("video_url")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let title = attachment
                .get("title_link")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            if !audio.is_empty() {
                Some((audio.to_string(), false))
            } else if !video.is_empty() {
                Some((video.to_string(), true))
            } else if !title.is_empty() {
                Some((title.to_string(), false))
            } else {
                None
            }
        });
    let (link, video) = match found {
        Some((link, video)) => (Some(link), video),
        None => (None, false),
    };
    play_link(ui, state, key, link, video);
}

/// `oembedAudioWidget` `<audio controls src="{{url}}">` and
/// `oembedVideoWidget` `<video controls class="inline-video">`.
pub fn toggle_preview(ui: &App, state: &Shared, id: String, index: i32) {
    let found = {
        let st = state.borrow();
        st.messages
            .iter()
            .chain(st.flex_messages.iter())
            .find(|message| message.id == id)
            .and_then(|message| {
                let item = message.raw.pointer(&format!("/urls/{index}"))?;
                if let Some((player, _)) = zocket_protocol::video_player(item) {
                    Some((player, true))
                } else {
                    item.get("url")
                        .and_then(|value| value.as_str())
                        .map(|url| (url.to_string(), false))
                }
            })
    };
    let (link, video) = match found {
        Some((link, video)) => (Some(link), video),
        None => (None, false),
    };
    let key = if video {
        format!("v:{id}:{index}")
    } else {
        format!("u:{id}:{index}")
    };
    play_link(ui, state, key, link, video);
}

fn play_link(ui: &App, state: &Shared, key: String, link: Option<String>, video: bool) {
    if ui.get_playing_id() == key {
        // An in-app video session pauses/resumes in place; audio and the
        // external-player path keep the old stop-on-second-click.
        let mut st = state.borrow_mut();
        if st.video_player.is_some() && st.video_key == key {
            if st.video_ended {
                st.video_ended = false;
                st.video_paused = false;
                if let Some(player) = st.video_player.as_ref() {
                    player.seek(0.0);
                    player.play();
                }
            } else {
                st.video_paused = !st.video_paused;
                if let Some(player) = st.video_player.as_ref() {
                    if st.video_paused {
                        player.pause();
                    } else {
                        player.play();
                    }
                }
            }
            let paused = st.video_paused;
            drop(st);
            ui.set_play_paused(paused);
            return;
        }
        drop(st);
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
    let volume = state.borrow().video_volume as f64;
    if video {
        // Marks the pending session so a stale download finishing after
        // another click cannot hijack the player.
        state.borrow_mut().video_key = key.clone();
    }
    background(
        move || -> Result<StartedPlay, String> {
            let bytes = if video {
                session.fetch_media(&link).map_err(|err| err.to_string())?
            } else {
                session
                    .get_bytes(&link)
                    .map(|fetched| fetched.bytes)
                    .map_err(|err| err.to_string())?
            };
            let name = link.rsplit('/').next().unwrap_or("audio");
            let path =
                std::env::temp_dir().join(format!("zocket-play-{}", name.replace("%20", " ")));
            std::fs::write(&path, &bytes).map_err(|err| err.to_string())?;
            let secs = wav_duration_ms(&bytes)
                .map(|ms| ms as f32 / 1000.0)
                .unwrap_or(0.0);
            // Windows video plays in-app through Media Foundation; the
            // first live frame replaces the poster, so none is extracted.
            // A setup failure here, or a codec error later (video_tick),
            // falls back to the default external player.
            if video && mf::supported() {
                match mf::Player::open(path.clone(), volume) {
                    Ok(player) => {
                        return Ok(StartedPlay {
                            key,
                            path,
                            child: None,
                            player: Some(player),
                            secs,
                            poster: None,
                            link,
                        });
                    }
                    Err(err) => {
                        eprintln!("zocket: Media Foundation open failed: {err}");
                    }
                }
            }
            let poster = if video { poster_png(&path) } else { None };
            let child = spawn_player(&path)?;
            Ok(StartedPlay {
                key,
                path,
                child: Some(child),
                player: None,
                secs,
                poster,
                link,
            })
        },
        |ui, state, result| match result {
            Ok(started) => {
                if started.player.is_some() && state.borrow().video_key != started.key {
                    // A newer click superseded this download.
                    if let Some(player) = started.player {
                        player.stop();
                    }
                    let _ = std::fs::remove_file(&started.path);
                    return;
                }
                let in_app = started.player.is_some();
                let mut st = state.borrow_mut();
                st.play_child = started.child;
                st.play_path = started.path.display().to_string();
                st.play_started = if in_app { None } else { Some(Instant::now()) };
                st.play_secs = if in_app {
                    0.0
                } else {
                    probe_seconds(&started.path).unwrap_or(started.secs)
                };
                st.video_player = started.player;
                if in_app {
                    st.video_key = started.key.clone();
                    st.video_paused = false;
                    st.video_ended = false;
                    st.video_duration = 0.0;
                }
                let showed = started.poster.is_some();
                if let Some(png) = started.poster.as_deref().and_then(poster_image) {
                    st.images
                        .insert(zocket_protocol::poster_key(&started.link), Some(png));
                }
                drop(st);
                if showed {
                    crate::view::messages(ui, state);
                    if ui.get_flex_open() {
                        crate::view::flex(ui, state);
                    }
                }
                ui.set_playing_id(started.key.into());
                ui.set_play_progress(0.0);
                ui.set_play_paused(false);
                ui.set_play_time("".into());
                ui.set_video_frame(slint::Image::default());
                ui.set_play_volume(state.borrow().video_volume);
            }
            Err(err) => notice(ui, err),
        },
    );
}

struct StartedPlay {
    key: String,
    path: PathBuf,
    child: Option<Child>,
    player: Option<mf::Player>,
    secs: f32,
    poster: Option<Vec<u8>>,
    link: String,
}

pub(crate) fn stop_playback(ui: &App, state: &Shared) {
    let (child, path, player) = {
        let mut st = state.borrow_mut();
        st.play_started = None;
        st.play_secs = 0.0;
        st.video_key.clear();
        st.video_paused = false;
        st.video_ended = false;
        st.video_duration = 0.0;
        (
            st.play_child.take(),
            st.play_path.clone(),
            st.video_player.take(),
        )
    };
    if let Some(player) = player {
        player.stop();
    }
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
    ui.set_play_paused(false);
    ui.set_play_time("".into());
    ui.set_video_frame(slint::Image::default());
}

/// ~30fps pull of the newest Media Foundation frame into the inline box.
/// Runs on its own timer (main.rs); a no-op without a video session.
pub fn video_tick(ui: &App, state: &Shared) {
    let snapshot = {
        let st = state.borrow();
        let Some(player) = st.video_player.as_ref() else {
            return;
        };
        player.snapshot()
    };
    if let Some(err) = snapshot.error {
        fallback_external(ui, state, &err);
        return;
    }
    if let Some(frame) = snapshot.frame {
        let pixels =
            slint::SharedPixelBuffer::clone_from_slice(&frame.rgba, frame.width, frame.height);
        ui.set_video_frame(slint::Image::from_rgba8(pixels));
    }
    {
        let mut st = state.borrow_mut();
        if snapshot.duration > 0.0 {
            st.video_duration = snapshot.duration;
        }
        if snapshot.ended && !st.video_ended {
            st.video_ended = true;
            st.video_paused = true;
            ui.set_play_paused(true);
        }
    }
    if snapshot.duration > 0.0 {
        ui.set_play_progress((snapshot.position / snapshot.duration).clamp(0.0, 1.0) as f32);
        ui.set_play_time(
            format!(
                "{} / {}",
                format_clock(snapshot.position),
                format_clock(snapshot.duration)
            )
            .into(),
        );
    }
}

fn format_clock(seconds: f64) -> String {
    let total = seconds.max(0.0) as u64;
    format!("{}:{:02}", total / 60, total % 60)
}

/// Seek track: `fraction` is 0..=1 of the duration.
pub fn video_seek(ui: &App, state: &Shared, fraction: f32) {
    let mut st = state.borrow_mut();
    let duration = st.video_duration;
    if duration <= 0.0 {
        return;
    }
    if let Some(player) = st.video_player.as_ref() {
        player.seek(fraction.clamp(0.0, 1.0) as f64 * duration);
    }
    if st.video_ended && fraction < 1.0 {
        st.video_ended = false;
        st.video_paused = false;
        if let Some(player) = st.video_player.as_ref() {
            player.play();
        }
        ui.set_play_paused(false);
    }
    ui.set_play_progress(fraction.clamp(0.0, 1.0));
}

/// Volume track: `fraction` is 0..=1, remembered for the next video.
pub fn video_volume(ui: &App, state: &Shared, fraction: f32) {
    let volume = fraction.clamp(0.0, 1.0);
    let mut st = state.borrow_mut();
    st.video_volume = volume;
    if let Some(player) = st.video_player.as_ref() {
        player.set_volume(volume as f64);
    }
    ui.set_play_volume(volume);
}

/// Unsupported codec / decode failure: hand the downloaded file to the
/// default player. The temp file is kept (the external player may still
/// be opening it); the next play overwrites it.
fn fallback_external(ui: &App, state: &Shared, err: &str) {
    let (player, path) = {
        let mut st = state.borrow_mut();
        st.video_key.clear();
        st.video_paused = false;
        st.video_ended = false;
        st.video_duration = 0.0;
        st.play_started = None;
        st.play_secs = 0.0;
        (st.video_player.take(), st.play_path.clone())
    };
    if let Some(player) = player {
        player.stop();
    }
    ui.set_playing_id("".into());
    ui.set_play_progress(0.0);
    ui.set_play_paused(false);
    ui.set_play_time("".into());
    ui.set_video_frame(slint::Image::default());
    if !path.is_empty() && opener::open(&path).is_ok() {
        notice(ui, format!("{err} — opened in the default player instead"));
    } else {
        notice(ui, err.to_string());
    }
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
    let mut child = Command::new("ffmpeg")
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
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .spawn()
        .map_err(|err| err.to_string())?;
    // The user's own recording. 120s is long enough for a voice message
    // and still bounds a stuck ffmpeg.
    let status = match zocket_protocol::wait_child_timeout(&mut child, Duration::from_secs(120)) {
        Ok(status) => status,
        Err(err) => {
            let _ = std::fs::remove_file(&mp3);
            return Err(err.to_string());
        }
    };
    let Some(status) = status else {
        let _ = std::fs::remove_file(&mp3);
        return Err("ffmpeg timed out".into());
    };
    if !status.success() {
        let _ = std::fs::remove_file(&mp3);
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
    // Windows has no PulseAudio sink for ffmpeg; hand the file to the
    // default player instead (the inline box shows the poster frame).
    #[cfg(windows)]
    {
        opener::open(path).map_err(|err| err.to_string())?;
        return Command::new("cmd")
            .args(["/C", "exit", "0"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|err| err.to_string());
    }
    #[allow(unreachable_code)]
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

/// First frame of a video, scaled to the `.inline-video` max width.
/// Windows extracts it with Media Foundation (no ffmpeg dependency);
/// other platforms shell out to ffmpeg.
pub(crate) fn poster_png(path: &PathBuf) -> Option<Vec<u8>> {
    #[cfg(windows)]
    {
        let frame = mf::poster(path)?;
        let image = image::RgbaImage::from_raw(frame.width, frame.height, frame.rgba)?;
        let mut png = std::io::Cursor::new(Vec::new());
        image.write_to(&mut png, image::ImageFormat::Png).ok()?;
        let bytes = png.into_inner();
        return (bytes.len() >= 32).then_some(bytes);
    }
    #[allow(unreachable_code)]
    poster_png_ffmpeg(path)
}

#[cfg(not(windows))]
fn poster_png_ffmpeg(path: &PathBuf) -> Option<Vec<u8>> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQ: AtomicU64 = AtomicU64::new(1);
    let stamp = SEQ.fetch_add(1, Ordering::Relaxed);
    // A piped PNG larger than the pipe buffer deadlocks if it is read
    // only after `wait`. The frame is written to a file instead.
    let png_path =
        std::env::temp_dir().join(format!("zocket-poster-{}-{stamp}.png", std::process::id()));
    let mut child = Command::new("ffmpeg")
        .args(["-y", "-loglevel", "error", "-ss", "0", "-i"])
        .arg(path)
        .args(["-frames:v", "1", "-vf", "scale=480:-2", "-vcodec", "png"])
        .arg(&png_path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let status = zocket_protocol::wait_child_timeout(&mut child, Duration::from_secs(10)).ok();
    let bytes = if status.is_some_and(|status| status.is_some_and(|status| status.success())) {
        std::fs::read(&png_path).ok()
    } else {
        None
    };
    let _ = std::fs::remove_file(&png_path);
    let bytes = bytes?;
    if bytes.len() < 32 {
        return None;
    }
    Some(bytes)
}

pub(crate) fn poster_image(png: &[u8]) -> Option<slint::Image> {
    let image = image::load_from_memory(png).ok()?.into_rgba8();
    let (width, height) = image.dimensions();
    if width == 0 || height == 0 || width > 2000 || height > 2000 {
        return None;
    }
    let pixels = slint::SharedPixelBuffer::clone_from_slice(image.as_raw(), width, height);
    Some(slint::Image::from_rgba8(pixels))
}

fn probe_seconds(path: &PathBuf) -> Option<f32> {
    let mut child = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-show_entries",
            "format=duration",
            "-of",
            "default=nw=1:nk=1",
        ])
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    // The duration is a few bytes, under the pipe buffer, so reading it
    // after the wait cannot deadlock the way a PNG pipe can.
    let status = zocket_protocol::wait_child_timeout(&mut child, Duration::from_secs(5)).ok()?;
    if !status.is_some_and(|status| status.success()) {
        return None;
    }
    let mut stdout = child.stdout.take()?;
    let mut bytes = Vec::new();
    stdout.read_to_end(&mut bytes).ok()?;
    let text = String::from_utf8(bytes).ok()?;
    text.trim().parse().ok()
}
