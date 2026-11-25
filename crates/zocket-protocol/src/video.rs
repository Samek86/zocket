//! Video message visibility from `messageBoxActions.js` `video-message`.
//!
//! 0.74.3 shows the item when a camera API and `MediaRecorder` exist,
//! `FileUpload_Enabled` and `Message_VideoRecorderEnabled` are on, and the
//! media whitelist is empty or matches `video/webm` or `video/*`. Choosing it
//! opens `VRecDialog`, records a `video/webm` blob, and hands that blob to
//! `fileUpload` as `Video record.webm`.
//!
//! This desktop client has no camera capture, so the item stays a notice.
//! The setting half of the condition is still the one the menu uses.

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
}
