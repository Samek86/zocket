//! Fallback tones for `chime` and `door` when `/sounds/{id}.mp3` cannot be
//! fetched. Custom and built-in assets play the file `CustomSounds` loads.
//! Volume is `notificationsSoundVolume` (0–100), as `KonchatNotification`
//! sets `audio.volume`. The account preview plays the same way.

const RATE: u32 = 22_050;

pub fn wav(kind: &str, volume_percent: u8) -> Vec<u8> {
    let samples = match kind {
        "door" => door(),
        _ => chime(),
    };
    encode(&samples, volume_percent)
}

pub fn play(kind: &str, volume_percent: u8) {
    if volume_percent == 0 || kind == "none" {
        return;
    }
    let kind = kind.to_string();
    let bytes = wav(&kind, volume_percent);
    std::thread::spawn(move || {
        let path = std::env::temp_dir().join(format!("zocket-{}-{}.wav", kind, std::process::id()));
        if std::fs::write(&path, &bytes).is_err() {
            return;
        }
        #[cfg(windows)]
        {
            // Spawn failure is ignored: there is no second player on Windows.
            if let Ok(mut child) = std::process::Command::new("powershell")
                .args([
                    "-NoProfile",
                    "-Command",
                    &format!(
                        "(New-Object System.Media.SoundPlayer '{}').PlaySync()",
                        path.display()
                    ),
                ])
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
            {
                let _ = zocket_protocol::wait_child_timeout(&mut child, SOUND_LIMIT);
            }
        }
        #[cfg(not(windows))]
        {
            for program in ["pw-play", "paplay", "aplay"] {
                match spawn_sound(program, &[], &path) {
                    // `.status().is_ok()` stopped the chain on any exit, including
                    // a non-zero one. A timeout is not an exit: the file is stuck,
                    // so the next program must not be started on it either.
                    // Spawn failure (`Err`) still tries the next program.
                    // `play_file_at` is stricter: only a successful exit stops
                    // the chain, and a timeout still refuses to fall through.
                    Ok(Some(_)) | Ok(None) => break,
                    Err(_) => continue,
                }
            }
        }
        let _ = std::fs::remove_file(&path);
    });
}

/// Plays bytes fetched for a custom sound (`audio#id`.play in `adminSounds.js`).
/// Volume stays at 100, which is how the admin play icon leaves `audio.volume`.
pub fn play_file(bytes: &[u8], extension: &str) {
    play_file_at(bytes, extension, 100);
}

/// Same file, with `audio.volume` from `notificationsSoundVolume`.
/// An empty buffer or a zero volume does nothing.
pub fn play_file_at(bytes: &[u8], extension: &str, volume_percent: u8) {
    if bytes.is_empty() || volume_percent == 0 {
        return;
    }
    let volume_percent = volume_percent.min(100);
    let extension: String = extension
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric())
        .take(8)
        .collect();
    let extension = if extension.is_empty() {
        "mp3".to_string()
    } else {
        extension
    };
    let bytes = bytes.to_vec();
    std::thread::spawn(move || {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|dur| dur.as_nanos())
            .unwrap_or(0);
        let path = std::env::temp_dir().join(format!(
            "zocket-custom-sound-{}-{stamp}.{extension}",
            std::process::id()
        ));
        if std::fs::write(&path, &bytes).is_err() {
            return;
        }
        let ff_volume = volume_percent.to_string();
        let mpv_volume = format!("--volume={volume_percent}");
        let gst_volume = format!("{:.2}", volume_percent as f32 / 100.0);
        let pa_volume = ((u32::from(volume_percent) * 65536) / 100).to_string();
        let attempts: &[(&str, &[&str])] = &[
            (
                "ffplay",
                &[
                    "-nodisp",
                    "-autoexit",
                    "-loglevel",
                    "quiet",
                    "-volume",
                    ff_volume.as_str(),
                ],
            ),
            (
                "mpv",
                &["--no-video", "--really-quiet", mpv_volume.as_str()],
            ),
            ("gst-play-1.0", &["--volume", gst_volume.as_str()]),
            ("paplay", &["--volume", pa_volume.as_str()]),
            ("pw-play", &[]),
        ];
        for (program, args) in attempts {
            match spawn_sound(program, args, &path) {
                Ok(Some(status)) if status.success() => break,
                // Timeout kills the player. Trying the next one would play
                // the same hostile file again. A non-zero exit still falls
                // through, which is what `status.success()` used to do.
                Ok(None) => break,
                _ => continue,
            }
        }
        let _ = std::fs::remove_file(&path);
    });
}

/// Longer than any notification. Past this the file is stuck or hostile.
const SOUND_LIMIT: std::time::Duration = std::time::Duration::from_secs(30);

/// Spawn `program` on `path` and wait at most [`SOUND_LIMIT`].
///
/// `Err` means it did not start (or the wait itself failed): the caller
/// tries the next program. `Ok(None)` means the limit elapsed and the
/// process was killed. Stdout and stderr are discarded so a chatty player
/// cannot fill a pipe and stall the wait.
fn spawn_sound(
    program: &str,
    args: &[&str],
    path: &std::path::Path,
) -> std::io::Result<Option<std::process::ExitStatus>> {
    let mut child = std::process::Command::new(program)
        .args(args)
        .arg(path)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()?;
    zocket_protocol::wait_child_timeout(&mut child, SOUND_LIMIT)
}

fn chime() -> Vec<f32> {
    let mut samples = tone(1318.5, 0.12, 0.45);
    samples.extend(tone(1568.0, 0.20, 0.35));
    samples
}

fn door() -> Vec<f32> {
    let mut samples = tone(196.0, 0.07, 0.7);
    samples.extend(std::iter::repeat_n(0.0, (RATE as f32 * 0.07) as usize));
    samples.extend(tone(146.8, 0.10, 0.6));
    samples
}

fn tone(hz: f32, seconds: f32, loud: f32) -> Vec<f32> {
    let count = (RATE as f32 * seconds) as usize;
    (0..count)
        .map(|index| {
            let t = index as f32 / RATE as f32;
            let env = (1.0 - t / seconds).powi(2);
            (t * hz * std::f32::consts::TAU).sin() * loud * env
        })
        .collect()
}

fn encode(samples: &[f32], volume_percent: u8) -> Vec<u8> {
    let scale = volume_percent as f32 / 100.0;
    let mut body = Vec::with_capacity(samples.len() * 2);
    for sample in samples {
        let value =
            (sample * scale * i16::MAX as f32).clamp(i16::MIN as f32, i16::MAX as f32) as i16;
        body.extend(value.to_le_bytes());
    }
    let mut wav = Vec::with_capacity(44 + body.len());
    wav.extend(b"RIFF");
    wav.extend(((36 + body.len()) as u32).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    wav.extend(16u32.to_le_bytes());
    wav.extend(1u16.to_le_bytes());
    wav.extend(1u16.to_le_bytes());
    wav.extend(RATE.to_le_bytes());
    wav.extend((RATE * 2).to_le_bytes());
    wav.extend(2u16.to_le_bytes());
    wav.extend(16u16.to_le_bytes());
    wav.extend(b"data");
    wav.extend((body.len() as u32).to_le_bytes());
    wav.extend(body);
    wav
}

#[cfg(test)]
mod tests {
    use super::wav;

    fn peak(bytes: &[u8]) -> i16 {
        bytes[44..]
            .chunks(2)
            .map(|pair| i16::from_le_bytes([pair[0], pair[1]]))
            .map(i16::abs)
            .max()
            .unwrap_or(0)
    }

    #[test]
    fn chime_and_door_are_audible_and_volume_scales_them() {
        let chime = wav("chime", 100);
        let door = wav("door", 100);
        let quiet = wav("chime", 40);
        assert_eq!(&chime[..4], b"RIFF");
        assert_eq!(&chime[8..12], b"WAVE");
        assert!(peak(&chime) > 8_000);
        assert!(peak(&quiet) < peak(&chime));
        assert_ne!(chime, door);
        assert_eq!(peak(&wav("chime", 0)), 0);
    }
}
