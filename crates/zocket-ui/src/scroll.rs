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
}
