//! Video message from `messageBoxActions.js` `video-message` and `VRecDialog`.
//!
//! 0.74.3 shows the item when a camera API and `MediaRecorder` exist,
//! `FileUpload_Enabled` and `Message_VideoRecorderEnabled` are on, and the
//! media whitelist is empty or matches `video/webm` or `video/*`. Choosing it
//! opens `VRecDialog` (`opened` toggles closed). The dialog records a
//! `video/webm` blob and hands it to `fileUpload` as `Video record.webm`.
//!
//! This client records with ffmpeg instead of `MediaRecorder`. The button
//! rules are the same: record stays disabled until the camera has started,
//! and Ok stays disabled until a stopped take has produced a blob.

/// The setting half of the `video-message` condition. An empty whitelist
/// allows it. `*` does not match `video/webm|video/*`, so that whitelist hides
/// the item even though uploads themselves accept every type.
pub fn video_message_visible(
    upload_enabled: bool,
    recorder_enabled: bool,
    whitelist: &str,
) -> bool {
    if !upload_enabled || !recorder_enabled {
        return false;
    }
    if whitelist.is_empty() {
        return true;
    }
    let list = whitelist.to_ascii_lowercase();
    list.contains("video/webm") || list.contains("video/*")
}

/// One `+` menu row. `kind` is `title` or `item`. Groups with no visible
/// action are omitted, matching `messageBox.actions.get`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComposerEntry {
    pub kind: &'static str,
    pub id: &'static str,
    pub label: &'static str,
    pub icon: &'static str,
}

pub fn composer_actions(upload: bool, video: bool, location: bool) -> Vec<ComposerEntry> {
    let mut rows = Vec::new();
    if video {
        rows.push(title("Create_new"));
        rows.push(item("video-message", "Video_message", "video"));
    }
    if upload {
        rows.push(title("Add_files_from"));
        rows.push(item("computer", "Computer", "computer"));
    }
    if location {
        rows.push(title("Share"));
        rows.push(item("share-location", "My_location", "map-pin"));
    }
    rows
}

fn title(label: &'static str) -> ComposerEntry {
    ComposerEntry {
        kind: "title",
        id: "",
        label,
        icon: "",
    }
}

fn item(id: &'static str, label: &'static str, icon: &'static str) -> ComposerEntry {
    ComposerEntry {
        kind: "item",
        id,
        label,
        icon,
    }
}

/// `new Blob(chunks, { type: 'video/webm' })`.
pub const MIME: &str = "video/webm";

/// `TAPi18n.__('Video record') + '.webm'`. The key is not in the 0.74.3
/// catalog, so the label is the key itself.
pub fn file_name(label: &str) -> String {
    format!("{label}.webm")
}

/// EBML header. A stopped take is this container, not an empty blob.
pub fn is_webm(bytes: &[u8]) -> bool {
    bytes.starts_with(&[0x1A, 0x45, 0xDF, 0xA3])
}

/// `VideoRecorder` plus the three `vrecord.js` button helpers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Take {
    pub camera_started: bool,
    pub recording: bool,
    /// `recordingAvailable`. Set from `ondataavailable` after a take stops.
    pub available: bool,
}

impl Take {
    pub fn idle() -> Self {
        Self {
            camera_started: false,
            recording: false,
            available: false,
        }
    }

    pub fn chrome(&self) -> VideoChrome {
        VideoChrome {
            record_icon: if self.camera_started && self.recording {
                "stop"
            } else {
                "circle"
            },
            record_enabled: self.camera_started,
            ok_enabled: self.camera_started && self.available,
        }
    }

    /// `startUserMedia` / a failed `getUserMedia`.
    pub fn camera(&mut self, started: bool) {
        self.camera_started = started;
        if !started {
            self.recording = false;
        }
    }

    /// `.record` click. `None` while the button is disabled.
    ///
    /// `record()` replaces `chunks` before `MediaRecorder.start()`.
    /// `start()` is called without a timeslice, so `ondataavailable` fires
    /// when that recorder stops. Ok waits for the new blob.
    pub fn record_click(&mut self) -> Option<RecordClick> {
        if !self.camera_started {
            return None;
        }
        if self.recording {
            self.recording = false;
            Some(RecordClick::Stop)
        } else {
            self.available = false;
            self.recording = true;
            Some(RecordClick::Start)
        }
    }

    /// `ondataavailable` once the stopped blob is non-empty.
    pub fn data_available(&mut self) {
        self.available = true;
    }

    /// `.ok` click. False while Ok is disabled. `VideoRecorder.stop(cb)` then
    /// `fileUpload`, and the dialog closes.
    pub fn ok_click(&mut self) -> bool {
        if !self.chrome().ok_enabled {
            return false;
        }
        *self = Self::idle();
        true
    }

    /// Cancel, Escape, or choosing the menu item again. `VideoRecorder.stop()`
    /// without a callback, then `VRecDialog.close()`.
    pub fn discard(&mut self) {
        *self = Self::idle();
    }
}

/// What `vrecord.js` paints on the record and Ok buttons.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VideoChrome {
    /// `icon-circle` or `icon-stop`.
    pub record_icon: &'static str,
    pub record_enabled: bool,
    pub ok_enabled: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordClick {
    Start,
    Stop,
}

/// Where `VRecDialog.setPosition` puts the card. `right` is the CSS `right`
/// inset; `x` is the window coordinate of the card's left edge.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DialogFrame {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub video_w: f32,
}

const DIALOG_HEIGHT: f32 = 290.0;
const VIDEO_W: f32 = 320.0;
const PAD: f32 = 5.0;

/// `setPosition` with the default `left` anchor, plus the `width <= 500`
/// rule in `vrecord.css`. `source_*` is `.rc-message-box`.
pub fn place_dialog(
    window_width: f32,
    source_left: f32,
    source_top: f32,
    source_width: f32,
) -> DialogFrame {
    let mut top = source_top - DIALOG_HEIGHT - PAD;
    if top < 0.0 {
        top = 10.0;
    }
    if window_width <= 500.0 {
        let width = (window_width - 20.0).max(0.0);
        return DialogFrame {
            x: 10.0,
            y: top,
            width,
            video_w: (width - PAD * 2.0).max(0.0),
        };
    }
    let mut right = window_width - (source_left + source_width - 25.0);
    if right < 0.0 {
        right = 10.0;
    }
    let width = VIDEO_W + PAD * 2.0;
    DialogFrame {
        x: window_width - right - width,
        y: top,
        width,
        video_w: VIDEO_W,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn video_follows_the_upload_and_whitelist_condition() {
        assert!(video_message_visible(true, true, ""));
        assert!(video_message_visible(true, true, "image/*,video/*"));
        assert!(video_message_visible(true, true, "VIDEO/WEBM"));
        assert!(!video_message_visible(false, true, "video/*"));
        assert!(!video_message_visible(true, false, "video/*"));
        assert!(!video_message_visible(true, true, "image/*,audio/*"));
        assert!(!video_message_visible(true, true, "*"));
    }

    #[test]
    fn the_plus_menu_omits_a_group_whose_action_is_hidden() {
        let rows = composer_actions(true, true, true);
        let ids: Vec<_> = rows.iter().map(|row| row.id).collect();
        assert_eq!(
            ids,
            vec!["", "video-message", "", "computer", "", "share-location"]
        );
        assert_eq!(rows[4].label, "Share");
        assert_eq!(rows[5].icon, "map-pin");

        let files_only = composer_actions(true, false, false);
        assert_eq!(
            files_only.iter().map(|row| row.id).collect::<Vec<_>>(),
            vec!["", "computer"]
        );
        assert!(composer_actions(false, false, false).is_empty());
    }

    #[test]
    fn the_upload_name_is_the_missing_i18n_key() {
        assert_eq!(file_name("Video record"), "Video record.webm");
        assert_eq!(MIME, "video/webm");
        assert!(is_webm(&[0x1A, 0x45, 0xDF, 0xA3, 0x01]));
        assert!(!is_webm(b""));
        assert!(!is_webm(b"RIFF"));
    }

    #[test]
    fn record_stays_disabled_until_the_camera_starts_and_ok_waits_for_a_blob() {
        let mut take = Take::idle();
        assert_eq!(
            take.chrome(),
            VideoChrome {
                record_icon: "circle",
                record_enabled: false,
                ok_enabled: false,
            }
        );
        assert_eq!(take.record_click(), None);
        assert!(!take.ok_click());

        take.camera(true);
        assert!(take.chrome().record_enabled);
        assert!(!take.chrome().ok_enabled);
        assert_eq!(take.record_click(), Some(RecordClick::Start));
        assert_eq!(take.chrome().record_icon, "stop");
        assert!(!take.chrome().ok_enabled);

        assert_eq!(take.record_click(), Some(RecordClick::Stop));
        assert_eq!(take.chrome().record_icon, "circle");
        assert!(!take.chrome().ok_enabled);
        take.data_available();
        assert!(take.chrome().ok_enabled);

        // A new take replaces `chunks`, so Ok waits for that blob.
        assert_eq!(take.record_click(), Some(RecordClick::Start));
        assert!(!take.chrome().ok_enabled);
        assert_eq!(take.record_click(), Some(RecordClick::Stop));
        take.data_available();
        assert!(take.ok_click());
        assert_eq!(take, Take::idle());
    }

    #[test]
    fn cancel_and_a_lost_camera_do_not_upload() {
        let mut take = Take::idle();
        take.camera(true);
        take.record_click();
        take.record_click();
        take.data_available();
        take.discard();
        assert_eq!(take, Take::idle());
        assert!(!take.ok_click());

        take.camera(true);
        take.record_click();
        take.camera(false);
        assert!(!take.chrome().record_enabled);
        assert!(!take.recording);
    }

    #[test]
    fn the_dialog_sits_above_the_message_box() {
        // Window 1200, message box from x=348 width 852 (right edge at the window).
        let frame = place_dialog(1200.0, 348.0, 702.0, 852.0);
        assert_eq!(frame.y, 702.0 - 290.0 - 5.0);
        assert_eq!(frame.width, 330.0);
        assert_eq!(frame.video_w, 320.0);
        // CSS `right` is 25, so the card's right edge is 25px inside the window.
        assert!((frame.x - (1200.0 - 25.0 - 330.0)).abs() < 0.1);

        let clamped = place_dialog(800.0, 10.0, 20.0, 400.0);
        assert_eq!(clamped.y, 10.0);

        let narrow = place_dialog(400.0, 0.0, 300.0, 400.0);
        assert_eq!(narrow.x, 10.0);
        assert_eq!(narrow.width, 380.0);
        assert_eq!(narrow.video_w, 370.0);

        let overflow = place_dialog(600.0, 0.0, 400.0, 700.0);
        assert!((overflow.x - (600.0 - 10.0 - 330.0)).abs() < 0.1);
    }
}
