mod find;
pub mod style;

use objc2::rc::Retained;
use objc2_app_kit::{NSPanel, NSWindow, NSWindowSharingType, NSWindowStyleMask};

use style::Style;

/// A framework window, styled and ordered by the window server directly. Main thread only.
#[derive(Debug)]
pub struct Panel {
    window: Retained<NSWindow>,
}

impl Panel {
    /// Borderless and non-activating, hidden from screen sharing that honours it, at the role's
    /// level and spaces. The frame is kept: dropping the title bar would otherwise shrink it.
    pub fn apply(&self, style: Style) {
        let frame = self.window.frame();
        self.window
            .setStyleMask(NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel);
        self.window.setFrame_display(frame, false);
        self.window.setLevel(style.level);
        self.window.setCollectionBehavior(style.behavior);
        self.window.setIgnoresMouseEvents(style.click_through);
        self.window.setHasShadow(style.shadow);
        self.window.setSharingType(NSWindowSharingType::None);
        if let Some(panel) = self.window.downcast_ref::<NSPanel>() {
            panel.setBecomesKeyOnlyIfNeeded(style.key_only_if_needed);
        }
    }

    /// Brings the panel to the front without activating the app. With `key`, typing goes to it.
    pub fn show(&self, key: bool) {
        self.window.orderFrontRegardless();
        if key {
            self.window.makeKeyWindow();
        }
    }

    pub fn hide(&self) {
        self.window.orderOut(None);
    }

    #[must_use]
    pub fn is_visible(&self) -> bool {
        self.window.isVisible()
    }

    #[must_use]
    pub fn is_key(&self) -> bool {
        self.window.isKeyWindow()
    }
}
