//! When a new message should pull the list down, and where "the bottom" is.
//!
//! `content_y` is 0 at the top and negative once the user scrolls down.
//! The bottom is `visible - content` (also negative when the list overflows).

/// True when the viewport is already sitting on the latest message.
pub fn is_at_bottom(content_y: f32, visible: f32, content: f32, slack: f32) -> bool {
    if content <= visible + 1.0 {
        return true;
    }
    content_y <= bottom_offset(visible, content) + slack
}

/// `content_y` that shows the last row. Never positive.
pub fn bottom_offset(visible: f32, content: f32) -> f32 {
    (visible - content).min(0.0)
}

/// The user moved toward the top and landed on it, and the list can scroll.
/// `RoomHistoryManager.getMore` runs from the scroll handler when `scrollTop`
/// is 0, not from the first layout.
pub fn reached_top(previous_y: f32, content_y: f32, visible: f32, content: f32) -> bool {
    let toward_top = content_y > previous_y + 0.5;
    let at_top = content_y >= -8.0;
    let overflows = content > visible + 8.0;
    toward_top && at_top && overflows
}

/// Mentions, starred, and pinned (`scroll .js-list`, throttled): the list was
/// moved downward and landed on the bottom
/// (`scrollTop >= scrollHeight - clientHeight`). A short list does not
/// overflow, so the first layout does not ask for the next page.
pub fn reached_bottom(previous_y: f32, content_y: f32, visible: f32, content: f32) -> bool {
    let toward_bottom = content_y < previous_y - 0.5;
    let overflows = content > visible + 1.0;
    toward_bottom && overflows && is_at_bottom(content_y, visible, content, 1.0)
}

/// The user took over scrolling: moved toward the top and landed off the
/// exact bottom. Programmatic pinning lands exactly on the bottom offset,
/// and a content shrink clamps onto it too, so neither trips this; a wheel
/// notch up right after opening a room does, even within the 24px
/// at-bottom slack. Pending auto-scrolls cancel on this.
pub fn user_scrolled_up(previous_y: f32, content_y: f32, visible: f32, content: f32) -> bool {
    content_y > previous_y + 0.5 && content_y > bottom_offset(visible, content) + 2.0
}

/// `content_y` after the visible height changes (the composer grows with
/// Shift+Enter, shrinking the list). A list sitting on the bottom follows
/// it by the height delta, so the latest message is not left hidden under
/// the composer; a list scrolled up keeps its position.
pub fn after_visible_resize(
    content_y: f32,
    old_visible: f32,
    new_visible: f32,
    content: f32,
    pinned: bool,
) -> f32 {
    if pinned || is_at_bottom(content_y, old_visible, content, 24.0) {
        bottom_offset(new_visible, content)
    } else {
        content_y.clamp(bottom_offset(new_visible, content), 0.0)
    }
}

/// Row index in the message list. A start or load-more banner occupies row 0.
pub fn focus_row(has_banner: bool, index: usize) -> i32 {
    (usize::from(has_banner) + index) as i32
}

/// `content_y` that puts the row's center on the viewport center.
///
/// `getSurroundingMessages` scrolls so the message sits in the middle of the
/// wrapper. `content_y` is 0 at the top and negative below that. The result is
/// clamped to the list.
pub fn center_offset(row_y: f32, row_h: f32, visible: f32, content: f32) -> f32 {
    let target = (visible * 0.5) - (row_y + row_h * 0.5);
    let bottom = (visible - content).min(0.0);
    target.clamp(bottom, 0.0)
}

/// `content_y` after the list above the viewport changes height.
/// `content_y` is 0 at the top and negative below that, so a taller list moves
/// it by the same amount `wrapper.scrollTop += heightDiff` does in
/// `RoomHistoryManager.getMore`. The list clamps the result to the bottom.
#[cfg(test)]
fn after_prepend(content_y: f32, old_height: f32, new_height: f32) -> f32 {
    content_y - (new_height - old_height)
}

#[cfg(test)]
mod tests {
    use super::{bottom_offset, is_at_bottom};

    #[test]
    fn short_list_is_always_at_the_bottom() {
        assert!(is_at_bottom(0.0, 400.0, 200.0, 24.0));
    }

    #[test]
    fn top_of_a_long_list_is_not_the_bottom() {
        assert!(!is_at_bottom(0.0, 400.0, 2000.0, 24.0));
    }

    #[test]
    fn exact_bottom_follows() {
        let bottom = bottom_offset(400.0, 2000.0);
        assert!((bottom - -1600.0).abs() < 0.1);
        assert!(is_at_bottom(bottom, 400.0, 2000.0, 24.0));
    }

    #[test]
    fn bottom_accounts_for_a_tall_last_message() {
        // 30 line breaks at 24px plus the rows above: the offset must
        // move by the full extra height when the row is measured late,
        // or the last lines stay under the composer.
        let before = bottom_offset(600.0, 1200.0);
        let after = bottom_offset(600.0, 1200.0 + 30.0 * 24.0);
        assert!((before - after - 720.0).abs() < 0.1);
        assert!(is_at_bottom(after, 600.0, 1920.0, 1.0));
        assert!(!is_at_bottom(before, 600.0, 1920.0, 1.0));
    }

    #[test]
    fn slack_still_counts_as_the_bottom() {
        let bottom = bottom_offset(400.0, 2000.0);
        assert!(is_at_bottom(bottom + 20.0, 400.0, 2000.0, 24.0));
        assert!(!is_at_bottom(bottom + 80.0, 400.0, 2000.0, 24.0));
    }

    #[test]
    fn scrolling_up_to_the_top_loads_older_messages() {
        assert!(super::reached_top(-40.0, -2.0, 400.0, 2000.0));
        assert!(!super::reached_top(-2.0, -40.0, 400.0, 2000.0));
        assert!(!super::reached_top(0.0, 0.0, 400.0, 2000.0));
        assert!(!super::reached_top(-5.0, 0.0, 400.0, 200.0));
        assert!(!super::reached_top(-200.0, -80.0, 400.0, 2000.0));
    }

    #[test]
    fn scrolling_down_to_the_bottom_loads_the_next_flex_page() {
        let bottom = bottom_offset(400.0, 2000.0);
        assert!(super::reached_bottom(-200.0, bottom, 400.0, 2000.0));
        assert!(super::reached_bottom(-400.0, bottom + 0.5, 400.0, 2000.0));
        assert!(!super::reached_bottom(bottom, -200.0, 400.0, 2000.0));
        assert!(!super::reached_bottom(-100.0, -400.0, 400.0, 2000.0));
        assert!(!super::reached_bottom(bottom, bottom, 400.0, 2000.0));
        assert!(!super::reached_bottom(-20.0, -40.0, 400.0, 200.0));
    }

    #[test]
    fn a_small_wheel_up_after_opening_cancels_auto_scroll() {
        let bottom = bottom_offset(400.0, 2000.0);
        // One notch up, still inside the 24px at-bottom slack.
        assert!(super::user_scrolled_up(bottom, bottom + 12.0, 400.0, 2000.0));
        // Pinning to the exact bottom and shrinking onto it do not.
        assert!(!super::user_scrolled_up(bottom + 12.0, bottom, 400.0, 2000.0));
        assert!(!super::user_scrolled_up(bottom, bottom, 400.0, 2000.0));
        assert!(!super::user_scrolled_up(-100.0, -101.0, 400.0, 2000.0));
    }

    #[test]
    fn composer_growth_keeps_the_bottom_anchored() {
        // At the bottom of a 600px list, the composer grows by 110px:
        // the offset moves by the same delta.
        let bottom = bottom_offset(600.0, 2000.0);
        let after = super::after_visible_resize(bottom, 600.0, 490.0, 2000.0, false);
        assert!((after - (bottom - 110.0)).abs() < 0.1);
        assert!(is_at_bottom(after, 490.0, 2000.0, 1.0));
        // Shrinking back restores the exact bottom too.
        let back = super::after_visible_resize(after, 490.0, 600.0, 2000.0, false);
        assert!((back - bottom).abs() < 0.1);
        // Pinned counts even outside the at-bottom slack.
        let pinned = super::after_visible_resize(bottom + 80.0, 600.0, 490.0, 2000.0, true);
        assert!((pinned - bottom_offset(490.0, 2000.0)).abs() < 0.1);
    }

    #[test]
    fn composer_growth_preserves_a_scrolled_up_position() {
        let y = super::after_visible_resize(-400.0, 600.0, 490.0, 2000.0, false);
        assert!((y - -400.0).abs() < 0.1);
        // Growing the viewport past the content clamps to the bottom.
        let clamped = super::after_visible_resize(-1300.0, 600.0, 900.0, 2000.0, false);
        assert!((clamped - bottom_offset(900.0, 2000.0)).abs() < 0.1);
    }

    #[test]
    fn prepending_keeps_the_same_row_in_view() {
        let y = super::after_prepend(-100.0, 800.0, 1300.0);
        assert!((y - -600.0).abs() < 0.1);
        let shrunk = super::after_prepend(-100.0, 800.0, 700.0);
        assert!((shrunk - 0.0).abs() < 0.1);
    }

    #[test]
    fn a_jumped_message_is_centered_and_the_banner_shifts_its_row() {
        assert_eq!(super::focus_row(false, 4), 4);
        assert_eq!(super::focus_row(true, 4), 5);
        let centered = super::center_offset(800.0, 40.0, 400.0, 2000.0);
        assert!((centered - -620.0).abs() < 0.1);
        let top = super::center_offset(10.0, 20.0, 400.0, 2000.0);
        assert!((top - 0.0).abs() < 0.1);
        let tail = super::center_offset(1900.0, 40.0, 400.0, 2000.0);
        assert!((tail - -1600.0).abs() < 0.1);
        let short = super::center_offset(10.0, 20.0, 400.0, 200.0);
        assert!((short - 0.0).abs() < 0.1);
    }
}
