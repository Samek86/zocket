//! Notification sounds the 0.74.3 account form and room flex tab list.
//!
//! `CustomSounds` starts with beep, chelle, ding, droplet, highbell, and
//! seasons (`public/sounds/*.mp3`). After login, `listCustomSounds` adds the
//! server rows and a matching `_id` replaces the built-in. `getList` sorts by
//! name. `chime` and `door` are separate `<audio>` tags, not assets.
//!
//! The account rows are None, then Door or Chime (the default), then that
//! list. The room Sound menu is None, Default (`0`), then the same list.
//! Playback loads `sounds/{id}.mp3` or `CustomSounds.getURL`.

use serde_json::Value;

use crate::encode_uri_component;

/// One entry `CustomSounds.getList` returns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioAsset {
    pub id: String,
    pub name: String,
    pub extension: String,
    /// `sound.random` on a server file. Empty uses `0` in the URL.
    pub random: String,
    /// Built-ins use `sounds/{id}.mp3`. A server row uses `getURL`.
    pub builtin: bool,
}

/// A row in the account or room sound menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ListedSound {
    None,
    /// New room notification. The label is `Door (Default)`.
    Door,
    /// New message notification. The label is `Chime (Default)`.
    Chime,
    /// Room flex tab. The stored value is `0`. The menu label is `Default`.
    AccountDefault,
    Asset {
        id: String,
        name: String,
    },
}

/// `stream-notify-all` `updateCustomSound` / `deleteCustomSound`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SoundChange {
    Update(AudioAsset),
    Delete(String),
}

impl SoundChange {
    pub fn id(&self) -> &str {
        match self {
            Self::Update(asset) => &asset.id,
            Self::Delete(id) => id,
        }
    }
}

/// File `audio.play` loads for a saved id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SoundFile {
    pub path: String,
    pub extension: String,
}

/// `Notification.permission`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DesktopPermission {
    /// Not asked yet. The row shows Enable.
    Default,
    Granted,
    Denied,
}

/// What the Desktop Notifications row shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DesktopNotificationControl {
    pub status_key: &'static str,
    pub button_key: Option<&'static str>,
}

const BUILTIN: &[(&str, &str)] = &[
    ("beep", "Beep"),
    ("chelle", "Chelle"),
    ("ding", "Ding"),
    ("droplet", "Droplet"),
    ("highbell", "Highbell"),
    ("seasons", "Seasons"),
];

pub fn builtin_assets() -> Vec<AudioAsset> {
    let mut list: Vec<AudioAsset> = BUILTIN
        .iter()
        .map(|(id, name)| AudioAsset {
            id: (*id).into(),
            name: (*name).into(),
            extension: "mp3".into(),
            random: String::new(),
            builtin: true,
        })
        .collect();
    sort_assets(&mut list);
    list
}

/// Built-ins, then each `listCustomSounds` document via `CustomSounds.add`.
pub fn merge_audio_assets(custom: &[Value]) -> Vec<AudioAsset> {
    let mut list = builtin_assets();
    for doc in custom {
        let Some(asset) = asset_from_doc(doc) else {
            continue;
        };
        if let Some(slot) = list.iter_mut().find(|item| item.id == asset.id) {
            *slot = asset;
        } else {
            list.push(asset);
        }
    }
    sort_assets(&mut list);
    list
}

/// `CustomSounds.update` / `remove`. A delete does not put a built-in back.
pub fn apply_sound_change(list: &mut Vec<AudioAsset>, change: SoundChange) {
    match change {
        SoundChange::Delete(id) => {
            list.retain(|asset| asset.id != id);
        }
        SoundChange::Update(asset) => {
            if let Some(slot) = list.iter_mut().find(|item| item.id == asset.id) {
                *slot = asset;
            } else {
                list.push(asset);
            }
            sort_assets(list);
        }
    }
}

pub fn sound_change(event: &str, args: &[Value]) -> Option<SoundChange> {
    let data = args.first()?.get("soundData")?;
    match event {
        "deleteCustomSound" => {
            let id = text(data, "_id");
            if id.is_empty() {
                None
            } else {
                Some(SoundChange::Delete(id))
            }
        }
        "updateCustomSound" => Some(SoundChange::Update(asset_from_doc(data)?)),
        _ => None,
    }
}

/// Account `newRoomNotification` (`new_room`) or `newMessageNotification`.
pub fn account_sounds(new_room: bool, assets: &[AudioAsset]) -> Vec<ListedSound> {
    let mut out = vec![ListedSound::None];
    out.push(if new_room {
        ListedSound::Door
    } else {
        ListedSound::Chime
    });
    push_assets(&mut out, assets);
    out
}

/// Room flex tab Sound menu. `chime` and `door` are not in this list.
pub fn room_sounds(assets: &[AudioAsset]) -> Vec<ListedSound> {
    let mut out = vec![ListedSound::None, ListedSound::AccountDefault];
    push_assets(&mut out, assets);
    out
}

/// Path for `audio#{id}`. `none` and the room default `0` do not play a file.
pub fn notification_sound_path(id: &str, assets: &[AudioAsset]) -> Option<SoundFile> {
    if id.is_empty() || id == "none" || id == "0" {
        return None;
    }
    if id == "chime" || id == "door" {
        return Some(static_sound(id));
    }
    let asset = assets.iter().find(|asset| asset.id == id)?;
    if asset.builtin {
        return Some(static_sound(&asset.id));
    }
    let extension = if asset.extension.is_empty() {
        "mp3"
    } else {
        asset.extension.as_str()
    };
    let random = if asset.random.is_empty() {
        "0"
    } else {
        asset.random.as_str()
    };
    Some(SoundFile {
        path: format!(
            "/custom-sounds/{}.{}?_dc={}",
            encode_uri_component(&asset.id),
            encode_uri_component(extension),
            encode_uri_component(random)
        ),
        extension: extension.to_string(),
    })
}

pub fn desktop_permission(value: &str) -> DesktopPermission {
    match value {
        "granted" => DesktopPermission::Granted,
        "denied" => DesktopPermission::Denied,
        _ => DesktopPermission::Default,
    }
}

pub fn desktop_notification_control(permission: DesktopPermission) -> DesktopNotificationControl {
    match permission {
        DesktopPermission::Granted => DesktopNotificationControl {
            status_key: "Desktop_Notifications_Enabled",
            button_key: Some("Test_Desktop_Notifications"),
        },
        DesktopPermission::Denied => DesktopNotificationControl {
            status_key: "Desktop_Notifications_Disabled",
            button_key: None,
        },
        DesktopPermission::Default => DesktopNotificationControl {
            status_key: "Desktop_Notifications_Not_Enabled",
            button_key: Some("Enable_Desktop_Notifications"),
        },
    }
}

/// `KonchatNotification.notify` shows a toast only when permission is granted.
pub fn desktop_allowed(permission: &str) -> bool {
    desktop_permission(permission) == DesktopPermission::Granted
}

/// `getDesktopPermission` asks while permission is not granted. Sandstorm is
/// not this client, so the check is only the permission.
pub fn requests_desktop_permission(permission: DesktopPermission) -> bool {
    permission != DesktopPermission::Granted
}

fn push_assets(out: &mut Vec<ListedSound>, assets: &[AudioAsset]) {
    for asset in assets {
        out.push(ListedSound::Asset {
            id: asset.id.clone(),
            name: asset.name.clone(),
        });
    }
}

fn sort_assets(list: &mut [AudioAsset]) {
    list.sort_by(|left, right| {
        left.name
            .cmp(&right.name)
            .then_with(|| left.id.cmp(&right.id))
    });
}

fn asset_from_doc(doc: &Value) -> Option<AudioAsset> {
    let id = text(doc, "_id");
    if id.is_empty() {
        return None;
    }
    let name = text(doc, "name");
    let name = if name.is_empty() { id.clone() } else { name };
    Some(AudioAsset {
        id,
        name,
        extension: text(doc, "extension"),
        random: match doc.get("random") {
            Some(Value::String(text)) => text.clone(),
            Some(Value::Number(number)) => number.to_string(),
            _ => String::new(),
        },
        builtin: false,
    })
}

fn static_sound(id: &str) -> SoundFile {
    SoundFile {
        path: format!("/sounds/{}.mp3", encode_uri_component(id)),
        extension: "mp3".into(),
    }
}

fn text(doc: &Value, key: &str) -> String {
    doc.get(key)
        .and_then(|value| value.as_str())
        .unwrap_or("")
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::{
        account_sounds, apply_sound_change, builtin_assets, desktop_allowed,
        desktop_notification_control, desktop_permission, merge_audio_assets,
        notification_sound_path, requests_desktop_permission, room_sounds, sound_change,
        DesktopPermission, ListedSound, SoundChange,
    };
    use serde_json::json;

    #[test]
    fn lists_follow_custom_sounds_and_the_account_selects() {
        let builtin = builtin_assets();
        assert_eq!(builtin[0].id, "beep");
        assert_eq!(builtin[1].name, "Chelle");
        assert!(builtin.iter().all(|asset| asset.builtin));

        let merged = merge_audio_assets(&[
            json!({"_id": "morning", "name": "Morning", "extension": "mp3"}),
            json!({"_id": "beep", "name": "Custom Beep", "extension": "mp3", "random": 7}),
            json!({"name": "no-id"}),
        ]);
        assert!(merged
            .iter()
            .any(|asset| asset.id == "morning" && !asset.builtin));
        let beep = merged.iter().find(|asset| asset.id == "beep").unwrap();
        assert_eq!(beep.name, "Custom Beep");
        assert!(!beep.builtin);
        assert_eq!(beep.random, "7");
        let names: Vec<&str> = merged.iter().map(|asset| asset.name.as_str()).collect();
        let mut sorted = names.clone();
        sorted.sort();
        assert_eq!(names, sorted);

        let room = account_sounds(true, &merged);
        assert!(matches!(room[0], ListedSound::None));
        assert!(matches!(room[1], ListedSound::Door));
        assert!(room.iter().any(|slot| matches!(
            slot,
            ListedSound::Asset { id, name } if id == "morning" && name == "Morning"
        )));
        assert!(!room
            .iter()
            .any(|slot| matches!(slot, ListedSound::Chime | ListedSound::AccountDefault)));

        let message = account_sounds(false, &merged);
        assert!(matches!(message[1], ListedSound::Chime));

        let flex = room_sounds(&merged);
        assert!(matches!(flex[0], ListedSound::None));
        assert!(matches!(flex[1], ListedSound::AccountDefault));
        assert!(!flex
            .iter()
            .any(|slot| matches!(slot, ListedSound::Door | ListedSound::Chime)));
        assert_eq!(flex.len(), merged.len() + 2);
    }

    #[test]
    fn playback_paths_match_the_audio_elements() {
        let assets = merge_audio_assets(&[
            json!({"_id": "朝会", "name": "朝会", "extension": "mp3"}),
            json!({"_id": "beep", "name": "Custom Beep", "extension": "mp3", "random": 4}),
        ]);
        assert_eq!(notification_sound_path("none", &assets), None);
        assert_eq!(notification_sound_path("0", &assets), None);
        assert_eq!(notification_sound_path("", &assets), None);
        assert_eq!(
            notification_sound_path("chime", &assets).unwrap().path,
            "/sounds/chime.mp3"
        );
        assert_eq!(
            notification_sound_path("door", &assets).unwrap().path,
            "/sounds/door.mp3"
        );
        assert_eq!(
            notification_sound_path("ding", &assets).unwrap().path,
            "/sounds/ding.mp3"
        );
        assert_eq!(
            notification_sound_path("beep", &assets).unwrap().path,
            "/custom-sounds/beep.mp3?_dc=4"
        );
        assert_eq!(
            notification_sound_path("朝会", &assets).unwrap().path,
            "/custom-sounds/%E6%9C%9D%E4%BC%9A.mp3?_dc=0"
        );
        assert!(notification_sound_path("missing", &assets).is_none());
    }

    #[test]
    fn live_updates_replace_and_remove_without_restoring_builtins() {
        let mut list =
            merge_audio_assets(&[json!({"_id": "morning", "name": "Morning", "extension": "mp3"})]);
        let frame = json!({"soundData": {"_id": "morning", "name": "Evening", "extension": "mp3", "random": "9"}});
        let change = sound_change("updateCustomSound", std::slice::from_ref(&frame)).unwrap();
        assert_eq!(change.id(), "morning");
        apply_sound_change(&mut list, change);
        let evening = list.iter().find(|asset| asset.id == "morning").unwrap();
        assert_eq!(evening.name, "Evening");
        assert_eq!(evening.random, "9");

        apply_sound_change(&mut list, SoundChange::Delete("beep".into()));
        assert!(list.iter().all(|asset| asset.id != "beep"));
        apply_sound_change(&mut list, SoundChange::Delete("morning".into()));
        assert!(list.iter().all(|asset| asset.id != "morning"));
        assert!(sound_change("other", &[json!({})]).is_none());
    }

    #[test]
    fn desktop_permission_button_matches_get_desktop_permission() {
        assert_eq!(desktop_permission(""), DesktopPermission::Default);
        assert_eq!(desktop_permission("granted"), DesktopPermission::Granted);
        let prompt = desktop_notification_control(DesktopPermission::Default);
        assert_eq!(prompt.status_key, "Desktop_Notifications_Not_Enabled");
        assert_eq!(prompt.button_key, Some("Enable_Desktop_Notifications"));
        assert!(requests_desktop_permission(DesktopPermission::Default));

        let granted = desktop_notification_control(DesktopPermission::Granted);
        assert_eq!(granted.button_key, Some("Test_Desktop_Notifications"));
        assert!(!requests_desktop_permission(DesktopPermission::Granted));
        assert!(desktop_allowed("granted"));

        let denied = desktop_notification_control(DesktopPermission::Denied);
        assert_eq!(denied.status_key, "Desktop_Notifications_Disabled");
        assert_eq!(denied.button_key, None);
        assert!(!desktop_allowed("default"));
        assert!(!desktop_allowed("denied"));
    }
}
