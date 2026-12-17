use std::ffi::c_void;
use std::ptr;

use objc2_app_kit::{NSApplication, NSView, NSWindow};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

use crate::NativeError;
use crate::app::main_thread;
use crate::window::Panel;

impl Panel {
    /// The open window that holds the framework window's view, found by comparing pointers only.
    pub fn of(window: &impl HasWindowHandle) -> Result<Self, NativeError> {
        let handle = window.window_handle().map_err(NativeError::Handle)?;
        let view = view_of(handle.as_raw())?;
        let marker = main_thread()?;
        NSApplication::sharedApplication(marker)
            .windows()
            .iter()
            .find(|candidate| holds(candidate, view))
            .map(|window| Self { window })
            .ok_or(NativeError::WindowMissing)
    }
}

fn view_of(raw: RawWindowHandle) -> Result<*const c_void, NativeError> {
    let RawWindowHandle::AppKit(kit) = raw else {
        return Err(NativeError::NotDesktop);
    };
    Ok(kit.ns_view.as_ptr().cast_const())
}

fn holds(window: &NSWindow, view: *const c_void) -> bool {
    window.contentView().is_some_and(|content| {
        is(&content, view) || content.subviews().iter().any(|inner| is(&inner, view))
    })
}

fn is(candidate: &NSView, view: *const c_void) -> bool {
    ptr::eq(ptr::from_ref(candidate).cast::<c_void>(), view)
}

#[cfg(test)]
mod tests {
    use std::ffi::c_void;
    use std::ptr::{self, NonNull};

    use raw_window_handle::{AppKitWindowHandle, RawWindowHandle, WebWindowHandle};

    use crate::NativeError;
    use crate::window::find::view_of;

    #[test]
    fn only_a_desktop_handle_names_a_view() {
        let web = RawWindowHandle::Web(WebWindowHandle::new(1));
        assert!(matches!(view_of(web), Err(NativeError::NotDesktop)));

        let mut slot = 0_u8;
        let view = NonNull::from(&mut slot).cast::<c_void>();
        let kit = RawWindowHandle::AppKit(AppKitWindowHandle::new(view));
        assert!(matches!(view_of(kit), Ok(found) if ptr::eq(found, view.as_ptr())));
    }
}
