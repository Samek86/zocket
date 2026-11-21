//! Audio messages, as the 0.74.3 message box records them.
//!
//! `messageBox.js` shows the microphone when `FileUpload_Enabled` and
//! `Message_AudioRecorderEnabled` are on and the media whitelist allows
//! `audio/mp3` or `audio/*`. Confirming a take uploads
//! `{Audio record}.mp3` (`audio/mp3`) through `rooms.upload/:rid`, which
//! calls `sendFileMessage`. An audio file is an attachment with `audio_url`
//! and `audio_type`, drawn as an `<audio controls>` element.

use serde_json::Value;

/// `isAudioMessageAllowed` in `messageBox.js`. An empty whitelist allows it.
pub fn recording_allowed(upload_enabled: bool, recorder_enabled: bool, whitelist: &str) -> bool {
    if !upload_enabled || !recorder_enabled {
        return false;
    }
    if whitelist.is_empty() {
        return true;
    }
    let list = whitelist.to_ascii_lowercase();
    list.contains("audio/mp3") || list.contains("audio/*")
}

/// `TAPi18n.__('Audio record') + '.mp3'`. The key is absent, so the label is
/// the key itself, the same string the web client uses as the file name.
pub fn file_name(label: &str) -> String {
    format!("{label}.mp3")
}

pub const MIME: &str = "audio/mp3";

/// `00:00` clock the recording timer writes once a second.
pub fn format_elapsed(ms: u64) -> String {
    let total = ms / 1000;
    let minutes = total / 60;
    let seconds = total % 60;
    format!("{minutes:02}:{seconds:02}")
}

/// `audio_url` from the first attachment `sendFileMessage` built for audio.
pub fn attachment_url(message: &Value) -> Option<String> {
    message
        .get("attachments")
        .and_then(|v| v.as_array())
        .into_iter()
        .flatten()
        .find_map(|attachment| {
            attachment
                .get("audio_url")
                .and_then(|v| v.as_str())
                .filter(|url| !url.is_empty())
                .map(str::to_string)
        })
}

/// 16-bit little-endian PCM in a canonical WAV, so a recorder can hand the
/// bytes to ffmpeg (`libmp3lame`) before `rooms.upload`.
pub fn wav_s16le(samples: &[i16], rate: u32) -> Vec<u8> {
    let data_len = (samples.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + data_len as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for sample in samples {
        out.extend_from_slice(&sample.to_le_bytes());
    }
    out
}

/// Duration in milliseconds of a PCM WAV `wav_s16le` wrote, when the header
/// is intact.
pub fn wav_duration_ms(bytes: &[u8]) -> Option<u64> {
    if bytes.len() < 44 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return None;
    }
    let rate = u32::from_le_bytes(bytes[24..28].try_into().ok()?);
    let data_len = u32::from_le_bytes(bytes[40..44].try_into().ok()?);
    if rate == 0 {
        return None;
    }
    Some(u64::from(data_len) * 1000 / u64::from(rate) / 2)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_microphone_follows_the_0743_whitelist() {
        assert!(recording_allowed(true, true, ""));
        assert!(recording_allowed(true, true, "audio/mp3"));
        assert!(recording_allowed(true, true, "image/png, audio/*"));
        assert!(recording_allowed(true, true, "AUDIO/MP3"));
        assert!(!recording_allowed(true, true, "image/png,video/mp4"));
        assert!(!recording_allowed(false, true, "audio/mp3"));
        assert!(!recording_allowed(true, false, ""));
    }

    #[test]
    fn the_upload_uses_the_web_client_file_name() {
        assert_eq!(file_name("Audio record"), "Audio record.mp3");
        assert_eq!(MIME, "audio/mp3");
        assert_eq!(format_elapsed(0), "00:00");
        assert_eq!(format_elapsed(61_000), "01:01");
    }

    #[test]
    fn an_audio_attachment_is_the_player_source() {
        let message = json!({
            "attachments": [{
                "title": "Audio record.mp3",
                "title_link": "/file-upload/id/Audio%20record.mp3",
                "audio_url": "/file-upload/id/Audio%20record.mp3",
                "audio_type": "audio/mp3"
            }]
        });
        assert_eq!(
            attachment_url(&message).as_deref(),
            Some("/file-upload/id/Audio%20record.mp3")
        );
        assert!(attachment_url(&json!({"msg": "hi"})).is_none());
    }

    #[test]
    fn a_one_second_wav_reports_its_duration() {
        let wav = wav_s16le(&[0i16; 44100], 44100);
        assert_eq!(wav_duration_ms(&wav), Some(1000));
        assert!(wav_duration_ms(b"not a wav").is_none());
    }
}
