//! Room file drop, as `room.js` wires `.dropzone` in 0.74.3.
//!
//! `dragenter .dropzone` adds `over` when every data-transfer type is a file
//! (or `text/uri-list`) and `roomTypes.readOnly(rid, user)` is false. The
//! overlay is `position: fixed` over the window. `dropped .dropzone-overlay`
//! clears `over` and calls `fileUpload`, which pops the list so the last file
//! is previewed first. `mime.lookup(file.name)` replaces the browser type.
//! A drop on the sidebar is cancelled and does not upload.

/// One drag type from `dataTransfer.types`. `indexOf` is case-sensitive.
pub fn drag_type_ok(kind: &str) -> bool {
    !kind.contains("text/") || kind.contains("text/uri-list")
}

/// `dragenter` accepts the drag when the type list is non-empty and every
/// entry passes [`drag_type_ok`].
pub fn drag_accepts(types: &[&str]) -> bool {
    !types.is_empty() && types.iter().copied().all(drag_type_ok)
}

/// `roomTypes.readOnly(roomId, user)` from
/// `packages/rocketchat-utils/client/lib/roomTypes.js` at tag 0.74.3.
///
/// With a user, the room blocks posting only when `ro === true`, `muted` is
/// an array that contains the username, and the user is not a room owner.
/// A missing room document is not read-only, so a drop is allowed.
pub fn user_can_drop(
    room_loaded: bool,
    read_only: bool,
    muted: Option<&[&str]>,
    username: &str,
    is_owner: bool,
) -> bool {
    if !room_loaded {
        return true;
    }
    let blocked = read_only && muted.is_some_and(|names| names.contains(&username)) && !is_owner;
    !blocked
}

/// The open room column, in logical pixels. The sidebar and the flex tab
/// sit outside it. That column is `.dropzone`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RoomColumn {
    pub left: f32,
    pub right: f32,
    pub top: f32,
    pub bottom: f32,
}

/// `room.js` `click .messages-container-main` when `hideFlexTab` is on.
///
/// The header (the tab buttons) is outside that element. A click in the open
/// room column below `header` closes the flex tab. The flex tab itself is
/// outside [`RoomColumn`].
pub fn hides_flex_on_click(
    hide_flex: bool,
    flex_open: bool,
    x: f32,
    y: f32,
    column: RoomColumn,
    header: f32,
) -> bool {
    hide_flex && flex_open && over_room(column, x, y) && y >= column.top + header
}

pub fn over_room(column: RoomColumn, x: f32, y: f32) -> bool {
    column.right > column.left
        && column.bottom > column.top
        && x >= column.left
        && x < column.right
        && y >= column.top
        && y < column.bottom
}

/// Show the overlay once the pointer is over the room with a file drag the
/// user is allowed to drop. The fixed overlay then stays up until the drag
/// leaves the window.
pub fn show_overlay(over_room: bool, can_drop: bool, file_drag: bool) -> bool {
    over_room && can_drop && file_drag
}

/// `fileUpload` does `files.pop()`, so the last dropped file is previewed first.
pub fn preview_order<T>(files: Vec<T>) -> Vec<T> {
    files.into_iter().rev().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_drag_is_accepted_and_plain_text_is_not() {
        assert!(drag_accepts(&["Files"]));
        assert!(drag_accepts(&["text/uri-list"]));
        assert!(drag_accepts(&["Files", "text/uri-list"]));
        assert!(!drag_accepts(&["text/plain"]));
        assert!(!drag_accepts(&["Files", "text/plain"]));
        assert!(!drag_accepts(&[]));
        // `indexOf('text/')` does not match a different case.
        assert!(drag_accepts(&["TEXT/PLAIN"]));
    }

    #[test]
    fn read_only_blocks_a_muted_non_owner_only() {
        assert!(user_can_drop(false, true, Some(&["ada"]), "ada", false));
        assert!(user_can_drop(true, false, Some(&["ada"]), "ada", false));
        assert!(user_can_drop(true, true, None, "ada", false));
        assert!(user_can_drop(true, true, Some(&["bob"]), "ada", false));
        assert!(
            user_can_drop(true, true, Some(&["ada"]), "ada", true),
            "an owner can still drop"
        );
        assert!(
            !user_can_drop(true, true, Some(&["ada"]), "ada", false),
            "a muted non-owner in a read-only room cannot drop"
        );
    }

    #[test]
    fn the_overlay_is_the_room_column_not_the_sidebar() {
        let column = RoomColumn {
            left: 348.0,
            right: 900.0,
            top: 0.0,
            bottom: 700.0,
        };
        assert!(!over_room(column, 100.0, 400.0));
        assert!(over_room(column, 400.0, 400.0));
        assert!(!over_room(column, 900.0, 400.0));
        assert!(show_overlay(true, true, true));
        assert!(!show_overlay(false, true, true));
        assert!(!show_overlay(true, false, true));
        assert!(!show_overlay(true, true, false));
    }

    #[test]
    fn the_last_dropped_file_is_previewed_first() {
        assert_eq!(
            preview_order(vec!["a.png", "b.png", "c.txt"]),
            vec!["c.txt", "b.png", "a.png"]
        );
    }

    #[test]
    fn hide_flex_tab_closes_on_a_click_below_the_header() {
        let column = RoomColumn {
            left: 280.0,
            right: 880.0,
            top: 0.0,
            bottom: 800.0,
        };
        assert!(hides_flex_on_click(true, true, 400.0, 200.0, column, 64.0));
        assert!(hides_flex_on_click(true, true, 400.0, 760.0, column, 64.0));
        assert!(!hides_flex_on_click(
            false, true, 400.0, 200.0, column, 64.0
        ));
        assert!(!hides_flex_on_click(
            true, false, 400.0, 200.0, column, 64.0
        ));
        // The header holds the tab buttons (`messages-container-main` starts under it).
        assert!(!hides_flex_on_click(true, true, 400.0, 20.0, column, 64.0));
        // Sidebar and the open flex tab are outside the room column.
        assert!(!hides_flex_on_click(true, true, 40.0, 200.0, column, 64.0));
        assert!(!hides_flex_on_click(true, true, 900.0, 200.0, column, 64.0));
    }
}
