//! One software-renderer window per thread.
//!
//! Slint allows a single platform on a thread. Icon checks and the message-row
//! probe both draw with it; whichever runs first installs it, and the other
//! reuses the same window.

use std::rc::Rc;

use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Platform, WindowAdapter};

struct Offscreen(Rc<MinimalSoftwareWindow>);

impl Platform for Offscreen {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        Ok(self.0.clone())
    }
}

thread_local! {
    static WINDOW: Rc<MinimalSoftwareWindow> = {
        let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        // Already installed when another test on this thread drew first.
        let _ = slint::platform::set_platform(Box::new(Offscreen(window.clone())));
        window
    };
}

pub fn software_window() -> Rc<MinimalSoftwareWindow> {
    WINDOW.with(Rc::clone)
}
