//! Video message dialog, as `VRecDialog` and `VideoRecorder` do in 0.74.3.
//!
//! The menu item toggles the card above `.rc-message-box`. The camera preview
//! is mirrored (`vrecord.css` `scaleX(-1)`). Record writes a `video/webm`
//! file (VP8 and Opus, the `MediaRecorder` blob). Ok passes that file to
//! `fileUpload` as `Video record.webm`. Cancel, Escape, and the menu item
//! again close it without uploading. A missing camera leaves record disabled,
//! which is `getUserMedia` failing.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::SystemTime;

use slint::ComponentHandle;
use zocket_protocol::{
    is_webm, place_dialog, video_file_name, DialogFrame, RecordClick, Take, VIDEO_MIME,
};

use crate::i18n;
use crate::upload::Picked;
use crate::{background, App, Shared};

pub struct Live {
    take: Take,
    preview_child: Option<Child>,
    record_child: Option<Child>,
    dir: PathBuf,
    webm: PathBuf,
    preview_path: PathBuf,
    ready: Vec<u8>,
    seen: Option<SystemTime>,
    frame: DialogFrame,
    /// The record process was started with a microphone. A fast exit retries
    /// video only, once.
    with_audio: bool,
    retried: bool,
}

pub fn toggle(ui: &App, state: &Shared) {
    if state.borrow().vrec.is_some() {
        discard(ui, state);
        return;
    }
    let frame = message_frame(ui);
    let dir = std::env::temp_dir().join(format!("zocket-vrec-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let preview_path = dir.join("preview.jpg");
    let webm = dir.join("take.webm");
    let preview_child = spawn_preview(&preview_path);
    ui.set_vrec_has_frame(false);
    ui.set_vrec_image(slint::Image::default());
    let live = Live {
        take: Take::idle(),
        preview_child,
        record_child: None,
        dir,
        webm,
        preview_path,
        ready: Vec::new(),
        seen: None,
        frame,
        with_audio: false,
        retried: false,
    };
    paint(ui, &live);
    state.borrow_mut().vrec = Some(live);
    ui.set_vrec_open(true);
}

pub fn discard(ui: &App, state: &Shared) {
    release(state);
    close_card(ui);
}

pub fn release(state: &Shared) {
    if let Some(live) = state.borrow_mut().vrec.take() {
        drop_live(live);
    }
}

pub fn record(ui: &App, state: &Shared) {
    let click = {
        let mut st = state.borrow_mut();
        let Some(live) = st.vrec.as_mut() else {
            return;
        };
        live.take.record_click()
    };
    match click {
        None => {}
        Some(RecordClick::Start) => start_take(state),
        Some(RecordClick::Stop) => finish_take(state),
    }
    if let Some(live) = state.borrow().vrec.as_ref() {
        paint(ui, live);
    }
}

pub fn confirm(ui: &App, state: &Shared) {
    let enabled = state
        .borrow()
        .vrec
        .as_ref()
        .is_some_and(|live| live.take.chrome().ok_enabled);
    if !enabled {
        return;
    }
    let mut live = state.borrow_mut().vrec.take().expect("open");
    live.take.ok_click();
    silence(&mut live);
    let bytes = std::mem::take(&mut live.ready);
    let path = live.webm.clone();
    let dir = live.dir.clone();
    close_card(ui);
    if !is_webm(&bytes) {
        let _ = std::fs::remove_dir_all(dir);
        return;
    }
    let lang = state.borrow().lang.clone();
    let name = video_file_name(&i18n::t(&lang, "Video record"));
    background(
        move || {
            let poster = if bytes.len() <= 10 * 1_000_000 {
                crate::record::poster_png(&path).unwrap_or_default()
            } else {
                Vec::new()
            };
            let _ = std::fs::remove_dir_all(dir);
            Picked {
                name,
                mime: VIDEO_MIME.to_string(),
                bytes,
                poster,
            }
        },
        |ui, state, picked| {
            crate::upload::enqueue(ui, state, vec![picked]);
        },
    );
}

pub fn tick(ui: &App, state: &Shared) {
    if state.borrow().vrec.is_none() {
        return;
    }
    if ui.get_screen() != "main" || !ui.get_room_open() {
        discard(ui, state);
        return;
    }
    let frame = message_frame(ui);
    let mut note = None;
    {
        let mut st = state.borrow_mut();
        let Some(live) = st.vrec.as_mut() else {
            return;
        };
        if live.frame != frame {
            live.frame = frame;
        }
        if live.take.recording && live.record_child.is_none() {
            live.take.recording = false;
            note = Some("Could not record video".to_string());
            restart_preview(live);
        } else if live.take.recording {
            let status = live
                .record_child
                .as_mut()
                .and_then(|child| child.try_wait().ok().flatten());
            if let Some(status) = status {
                live.record_child = None;
                if !status.success() && live.with_audio && !live.retried {
                    live.retried = true;
                    live.with_audio = false;
                    live.record_child = spawn_record(&live.webm, &live.preview_path, false);
                    if live.record_child.is_none() {
                        live.take.recording = false;
                        note = Some("Could not record video".to_string());
                        restart_preview(live);
                    }
                } else {
                    live.take.recording = false;
                    if !remember_take(live) {
                        note = Some("Could not record video".to_string());
                    }
                    restart_preview(live);
                }
            }
        } else if let Some(status) = live
            .preview_child
            .as_mut()
            .and_then(|child| child.try_wait().ok().flatten())
        {
            live.preview_child = None;
            if !status.success() {
                live.take.camera(false);
            }
        }
        if let Some(image) = fresh_frame(live) {
            live.take.camera(true);
            ui.set_vrec_image(image);
            ui.set_vrec_has_frame(true);
        }
        paint(ui, live);
    }
    if let Some(text) = note {
        crate::notice(ui, text);
    }
}

fn start_take(state: &Shared) {
    let mut st = state.borrow_mut();
    let Some(live) = st.vrec.as_mut() else {
        return;
    };
    if let Some(child) = live.preview_child.take() {
        stop_child(child);
    }
    live.ready.clear();
    live.retried = false;
    live.with_audio = true;
    let _ = std::fs::remove_file(&live.webm);
    live.record_child = spawn_record(&live.webm, &live.preview_path, true);
}

fn finish_take(state: &Shared) {
    let mut st = state.borrow_mut();
    let Some(live) = st.vrec.as_mut() else {
        return;
    };
    if let Some(child) = live.record_child.take() {
        stop_child(child);
    }
    remember_take(live);
    restart_preview(live);
}

fn remember_take(live: &mut Live) -> bool {
    let bytes = std::fs::read(&live.webm).unwrap_or_default();
    if is_webm(&bytes) {
        live.ready = bytes;
        live.take.data_available();
        true
    } else {
        live.ready.clear();
        false
    }
}

fn restart_preview(live: &mut Live) {
    if live.preview_child.is_none() {
        live.preview_child = spawn_preview(&live.preview_path);
        live.seen = None;
    }
}

fn fresh_frame(live: &mut Live) -> Option<slint::Image> {
    jpeg_frame(&live.preview_path, &mut live.seen)
}

/// A new JPEG at `path`. `seen` skips a file that has not been rewritten.
pub(crate) fn jpeg_frame(path: &Path, seen: &mut Option<SystemTime>) -> Option<slint::Image> {
    let modified = std::fs::metadata(path).ok()?.modified().ok()?;
    if *seen == Some(modified) {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    if bytes.len() < 32 || bytes[0] != 0xFF || bytes[1] != 0xD8 {
        return None;
    }
    let image = image::load_from_memory(&bytes).ok()?.into_rgba8();
    let (w, h) = image.dimensions();
    if w == 0 || h == 0 || w > 2000 || h > 2000 {
        return None;
    }
    *seen = Some(modified);
    Some(slint::Image::from_rgba8(
        slint::SharedPixelBuffer::clone_from_slice(image.as_raw(), w, h),
    ))
}

fn message_frame(ui: &App) -> DialogFrame {
    let scale = ui.window().scale_factor();
    let window_w = ui.window().size().width as f32 / scale;
    place_dialog(
        window_w,
        ui.get_message_box_x(),
        ui.get_message_box_y(),
        ui.get_message_box_w(),
    )
}

fn paint(ui: &App, live: &Live) {
    let chrome = live.take.chrome();
    ui.set_vrec_x(live.frame.x);
    ui.set_vrec_y(live.frame.y);
    ui.set_vrec_width(live.frame.width);
    ui.set_vrec_video_width(live.frame.video_w);
    ui.set_vrec_record_enabled(chrome.record_enabled);
    ui.set_vrec_ok_enabled(chrome.ok_enabled);
    ui.set_vrec_recording(chrome.record_icon == "stop");
}

fn close_card(ui: &App) {
    ui.set_vrec_open(false);
    ui.set_vrec_has_frame(false);
    ui.set_vrec_image(slint::Image::default());
    ui.set_vrec_record_enabled(false);
    ui.set_vrec_ok_enabled(false);
    ui.set_vrec_recording(false);
}

fn silence(live: &mut Live) {
    if let Some(child) = live.preview_child.take() {
        stop_child(child);
    }
    if let Some(child) = live.record_child.take() {
        stop_child(child);
    }
}

fn drop_live(mut live: Live) {
    silence(&mut live);
    let _ = std::fs::remove_dir_all(live.dir);
}

fn stop_child(mut child: Child) {
    #[cfg(unix)]
    {
        let _ = Command::new("kill")
            .args(["-INT", &child.id().to_string()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    #[cfg(not(unix))]
    {
        let _ = child.kill();
    }
    let _ = child.wait();
}

fn spawn_preview(preview: &Path) -> Option<Child> {
    let mut cmd = Command::new("ffmpeg");
    cmd.args(["-y", "-loglevel", "error", "-nostdin"]);
    if !push_video_input(&mut cmd) {
        return None;
    }
    cmd.args([
        "-vf",
        "hflip,scale=320:240,fps=8",
        "-update",
        "1",
        "-q:v",
        "6",
    ])
    .arg(preview)
    .stdin(Stdio::null())
    .stdout(Stdio::null())
    .stderr(Stdio::null());
    cmd.spawn().ok()
}

fn spawn_record(webm: &Path, preview: &Path, audio: bool) -> Option<Child> {
    let mut cmd = Command::new("ffmpeg");
    cmd.args(["-y", "-loglevel", "error", "-nostdin"]);
    if !push_video_input(&mut cmd) {
        return None;
    }
    let audio = audio && push_audio_input(&mut cmd);
    cmd.args(record_output_args(
        audio,
        &webm.to_string_lossy(),
        &preview.to_string_lossy(),
    ));
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    cmd.spawn().ok()
}

pub(crate) fn push_video_input(cmd: &mut Command) -> bool {
    if cfg!(target_os = "linux") {
        let Some(device) = linux_video() else {
            return false;
        };
        cmd.args(["-f", "v4l2", "-framerate", "15", "-i"])
            .arg(device);
        true
    } else if cfg!(target_os = "windows") {
        let Some((video, _)) = dshow_devices() else {
            return false;
        };
        cmd.args(["-f", "dshow", "-i"])
            .arg(format!("video={video}"));
        true
    } else if cfg!(target_os = "macos") {
        cmd.args(["-f", "avfoundation", "-framerate", "15", "-i", "0:none"]);
        true
    } else {
        false
    }
}

pub(crate) fn push_audio_input(cmd: &mut Command) -> bool {
    if cfg!(target_os = "linux") {
        cmd.args(["-f", "pulse", "-i", "default"]);
        true
    } else if cfg!(target_os = "windows") {
        let Some((_, audio)) = dshow_devices() else {
            return false;
        };
        if audio.is_empty() {
            return false;
        }
        cmd.args(["-f", "dshow", "-i"])
            .arg(format!("audio={audio}"));
        true
    } else if cfg!(target_os = "macos") {
        cmd.args(["-f", "avfoundation", "-i", ":0"]);
        true
    } else {
        false
    }
}

/// Camera broadcast capture (`broadcastView`: `getUserMedia` then a webm
/// recorder). The same v4l2 / dshow / avfoundation inputs as a video message.
/// Both tracks are required. The preview is not mirrored: the broadcast
/// `<video>` has no `scaleX(-1)`. Webm goes to stdout so the caller can take
/// a chunk every 100ms.
pub(crate) struct BroadcastPump {
    child: Option<Child>,
    chunks: std::sync::mpsc::Receiver<Vec<u8>>,
    reader: Option<std::thread::JoinHandle<()>>,
}

impl BroadcastPump {
    pub(crate) fn chunks(&self) -> &std::sync::mpsc::Receiver<Vec<u8>> {
        &self.chunks
    }

    pub(crate) fn exited(&mut self) -> bool {
        let Some(child) = self.child.as_mut() else {
            return true;
        };
        matches!(child.try_wait(), Ok(Some(_)))
    }
}

impl Drop for BroadcastPump {
    fn drop(&mut self) {
        if let Some(child) = self.child.take() {
            stop_child(child);
        }
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
    }
}

pub(crate) fn spawn_broadcast(preview: &Path) -> Option<BroadcastPump> {
    let mut cmd = Command::new("ffmpeg");
    cmd.args([
        "-y",
        "-loglevel",
        "error",
        "-nostdin",
        "-fflags",
        "nobuffer",
    ]);
    if !push_video_input(&mut cmd) || !push_audio_input(&mut cmd) {
        return None;
    }
    cmd.args(broadcast_output_args(true, &preview.to_string_lossy()));
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = cmd.spawn().ok()?;
    let stdout = child.stdout.take()?;
    let (tx, rx) = std::sync::mpsc::channel();
    let reader = std::thread::spawn(move || {
        let mut stdout = stdout;
        let mut buf = [0u8; 8192];
        loop {
            match std::io::Read::read(&mut stdout, &mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if tx.send(buf[..n].to_vec()).is_err() {
                        break;
                    }
                }
            }
        }
    });
    Some(BroadcastPump {
        child: Some(child),
        chunks: rx,
        reader: Some(reader),
    })
}

pub(crate) fn stop_broadcast(mut pump: BroadcastPump) {
    if let Some(child) = pump.child.take() {
        stop_child(child);
    }
    if let Some(reader) = pump.reader.take() {
        let _ = reader.join();
    }
}

/// Webm on stdout (`pipe:1`) plus a JPEG preview. `-live 1` writes a stream
/// that can be read before ffmpeg exits. Clusters are about 100ms, the
/// `MediaRecorder` timeslice.
pub(crate) fn broadcast_output_args(audio: bool, preview: &str) -> Vec<String> {
    let mut args = vec![
        "-filter_complex".into(),
        "[0:v]split[rec][prev];[prev]scale=380:-2,fps=8[p]".into(),
        "-map".into(),
        "[rec]".into(),
    ];
    if audio {
        args.extend(["-map".into(), "1:a".into()]);
    }
    args.extend([
        "-c:v".into(),
        "libvpx".into(),
        "-b:v".into(),
        "800k".into(),
        "-deadline".into(),
        "realtime".into(),
        "-cpu-used".into(),
        "5".into(),
        "-pix_fmt".into(),
        "yuv420p".into(),
    ]);
    if audio {
        args.extend(["-c:a".into(), "libopus".into(), "-b:a".into(), "64k".into()]);
    } else {
        args.push("-an".into());
    }
    args.extend([
        "-f".into(),
        "webm".into(),
        "-live".into(),
        "1".into(),
        "-cluster_time_limit".into(),
        "100".into(),
        "pipe:1".into(),
        "-map".into(),
        "[p]".into(),
        "-update".into(),
        "1".into(),
        "-q:v".into(),
        "6".into(),
        preview.into(),
    ]);
    args
}

/// Output side of the recording ffmpeg. The recorded map is not mirrored.
/// The preview map is `hflip`, matching `scaleX(-1)` on the `<video>`.
pub(crate) fn record_output_args(audio: bool, webm: &str, preview: &str) -> Vec<String> {
    let mut args = vec![
        "-filter_complex".into(),
        "[0:v]split[rec][prev];[prev]hflip,scale=320:240,fps=8[p]".into(),
        "-map".into(),
        "[rec]".into(),
    ];
    if audio {
        args.extend(["-map".into(), "1:a".into()]);
    }
    args.extend([
        "-c:v".into(),
        "libvpx".into(),
        "-b:v".into(),
        "800k".into(),
        "-deadline".into(),
        "realtime".into(),
        "-cpu-used".into(),
        "5".into(),
        "-pix_fmt".into(),
        "yuv420p".into(),
    ]);
    if audio {
        args.extend(["-c:a".into(), "libopus".into(), "-b:a".into(), "64k".into()]);
    } else {
        args.push("-an".into());
    }
    args.extend([
        "-f".into(),
        "webm".into(),
        webm.into(),
        "-map".into(),
        "[p]".into(),
        "-update".into(),
        "1".into(),
        "-q:v".into(),
        "6".into(),
        preview.into(),
    ]);
    args
}

fn linux_video() -> Option<String> {
    let mut names = Vec::new();
    for entry in std::fs::read_dir("/dev").ok()?.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if let Some(rest) = name.strip_prefix("video") {
            if !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit()) {
                names.push(name.into_owned());
            }
        }
    }
    names.sort();
    names.first().map(|name| format!("/dev/{name}"))
}

fn dshow_devices() -> Option<(String, String)> {
    let output = Command::new("ffmpeg")
        .args([
            "-hide_banner",
            "-list_devices",
            "true",
            "-f",
            "dshow",
            "-i",
            "dummy",
        ])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&output.stderr);
    parse_dshow(&text)
}

/// ffmpeg writes DirectShow names to stderr. The first video device is the
/// camera; audio may be absent.
pub(crate) fn parse_dshow(text: &str) -> Option<(String, String)> {
    let mut video = None;
    let mut audio = None;
    let mut section = "";
    for line in text.lines() {
        if line.contains("video devices") {
            section = "v";
            continue;
        }
        if line.contains("audio devices") {
            section = "a";
            continue;
        }
        if line.contains("Alternative name") {
            continue;
        }
        let Some(start) = line.find('"') else {
            continue;
        };
        let rest = &line[start + 1..];
        let Some(end) = rest.find('"') else {
            continue;
        };
        let name = &rest[..end];
        if name.is_empty() {
            continue;
        }
        if section == "v" && video.is_none() {
            video = Some(name.to_string());
        } else if section == "a" && audio.is_none() {
            audio = Some(name.to_string());
        }
    }
    Some((video?, audio.unwrap_or_default()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_recorded_stream_is_not_mirrored() {
        let args = record_output_args(true, "take.webm", "preview.jpg");
        let joined = args.join(" ");
        assert!(joined.contains("[0:v]split[rec][prev];[prev]hflip,scale=320:240,fps=8[p]"));
        assert!(joined.contains("-map [rec]"));
        assert!(joined.contains("-map 1:a"));
        assert!(joined.contains("-c:v libvpx"));
        assert!(joined.contains("-c:a libopus"));
        assert!(joined.contains("-f webm take.webm"));
        assert!(joined.contains("-map [p]"));
        let silent = record_output_args(false, "take.webm", "preview.jpg").join(" ");
        assert!(silent.contains("-an"));
        assert!(!silent.contains("1:a"));
    }

    #[test]
    fn dshow_lists_the_camera_before_the_microphone() {
        let text = "\
[dshow] DirectShow video devices
[dshow]  \"Integrated Camera\"
[dshow]     Alternative name \"@device_pnp\"
[dshow] DirectShow audio devices
[dshow]  \"Microphone\"
";
        assert_eq!(
            parse_dshow(text),
            Some(("Integrated Camera".into(), "Microphone".into()))
        );
        assert_eq!(
            parse_dshow("[dshow] DirectShow video devices\n[dshow]  \"Cam\"\n"),
            Some(("Cam".into(), String::new()))
        );
        assert_eq!(parse_dshow("no devices"), None);
    }

    #[test]
    fn the_broadcast_stream_is_webm_on_stdout_and_a_preview() {
        let args = broadcast_output_args(true, "preview.jpg");
        let joined = args.join(" ");
        assert!(joined.contains("[0:v]split[rec][prev];[prev]scale=380:-2,fps=8[p]"));
        assert!(!joined.contains("hflip"));
        assert!(joined.contains("-map [rec]"));
        assert!(joined.contains("-map 1:a"));
        assert!(joined.contains("-c:v libvpx"));
        assert!(joined.contains("-c:a libopus"));
        assert!(joined.contains("-f webm -live 1 -cluster_time_limit 100 pipe:1"));
        assert!(joined.contains("preview.jpg"));
        let silent = broadcast_output_args(false, "preview.jpg").join(" ");
        assert!(silent.contains("-an"));
        assert!(!silent.contains("1:a"));

        let dir = std::env::temp_dir().join(format!("zocket-bcast-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let preview = dir.join("preview.jpg");
        let mut cmd = Command::new("ffmpeg");
        cmd.args([
            "-y",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-t",
            "0.4",
            "-i",
            "testsrc=size=160x120:rate=10",
            "-f",
            "lavfi",
            "-t",
            "0.4",
            "-i",
            "sine=frequency=440:sample_rate=48000",
        ]);
        cmd.args(broadcast_output_args(true, &preview.to_string_lossy()));
        let output = cmd
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .expect("ffmpeg");
        assert!(
            output.status.success(),
            "ffmpeg broadcast: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(zocket_protocol::is_webm(&output.stdout));
        assert!(output.stdout.len() > 32);
        let jpeg = std::fs::read(&preview).unwrap();
        assert!(jpeg.starts_with(&[0xFF, 0xD8]));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_stopped_take_is_a_webm_container() {
        let dir = std::env::temp_dir().join(format!("zocket-vrec-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let webm = dir.join("take.webm");
        let preview = dir.join("preview.jpg");
        let mut cmd = Command::new("ffmpeg");
        // `-t` is on each input. lavfi sources are endless, and an output
        // option would limit only the webm, leaving the preview output open.
        cmd.args([
            "-y",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-t",
            "0.3",
            "-i",
            "testsrc=size=160x120:rate=10",
            "-f",
            "lavfi",
            "-t",
            "0.3",
            "-i",
            "sine=frequency=440:sample_rate=48000",
        ]);
        cmd.args(record_output_args(
            true,
            &webm.to_string_lossy(),
            &preview.to_string_lossy(),
        ));
        let status = cmd
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .expect("ffmpeg");
        assert!(status.success(), "ffmpeg did not write the webm");
        let bytes = std::fs::read(&webm).unwrap();
        assert!(is_webm(&bytes));
        assert!(bytes.len() > 32);
        let jpeg = std::fs::read(&preview).unwrap();
        assert!(jpeg.starts_with(&[0xFF, 0xD8]));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
