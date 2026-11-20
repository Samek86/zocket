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
    fn prepending_keeps_the_same_row_in_view() {
        let y = super::after_prepend(-100.0, 800.0, 1300.0);
        assert!((y - -600.0).abs() < 0.1);
        let shrunk = super::after_prepend(-100.0, 800.0, 700.0);
        assert!((shrunk - 0.0).abs() < 0.1);
    }
}
