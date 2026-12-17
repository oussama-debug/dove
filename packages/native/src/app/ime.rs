use std::ffi::CStr;
use std::ptr;

use objc2::rc::Retained;
use objc2::runtime::AnyClass;
use objc2::{ClassType as _, msg_send};
use objc2_app_kit::NSApplication;

use crate::NativeError;
use crate::app::main_thread;

/// The application subclass the UI framework registers when its library loads.
const FRAMEWORK_APPLICATION: &CStr = c"GPUIApplication";

/// Creates the UI framework's shared application before the framework starts. The framework reads
/// the keyboard input sources while starting, and when no application exists yet, composition never
/// starts in a non-activating panel. Call it on the main thread, before the framework is created.
pub fn prepare_text_input() -> Result<(), NativeError> {
    create_shared(FRAMEWORK_APPLICATION)
}

fn create_shared(name: &'static CStr) -> Result<(), NativeError> {
    let class = AnyClass::get(name).ok_or(NativeError::ClassMissing(name))?;
    if !inherits(class, NSApplication::class()) {
        return Err(NativeError::NotAnApplication(name));
    }
    main_thread()?;
    // SAFETY: `class` inherits from NSApplication, whose `+sharedApplication` takes no arguments
    // and returns the shared instance, an NSApplication or a subclass of it. The marker above
    // proves this runs on the main thread, as AppKit requires.
    let shared: Option<Retained<NSApplication>> = unsafe { msg_send![class, sharedApplication] };
    shared.map(drop).ok_or(NativeError::NoApplication)
}

fn inherits(class: &AnyClass, ancestor: &AnyClass) -> bool {
    std::iter::successors(Some(class), |current| current.superclass())
        .any(|current| ptr::eq(current, ancestor))
}

#[cfg(test)]
mod tests {
    use objc2::{ClassType as _, MainThreadMarker};
    use objc2_app_kit::{NSApplication, NSPanel};
    use objc2_foundation::NSObject;

    use crate::NativeError;
    use crate::app::ime::{create_shared, inherits};

    #[test]
    fn a_missing_class_is_refused_before_any_message() {
        let refused = create_shared(c"DoveNoSuchApplication");
        assert!(matches!(refused, Err(NativeError::ClassMissing(_))));
    }

    #[test]
    fn a_class_that_is_not_an_application_is_refused() {
        let refused = create_shared(c"NSObject");
        assert!(matches!(refused, Err(NativeError::NotAnApplication(_))));
    }

    #[test]
    fn the_shared_application_is_only_made_on_the_main_thread() {
        let made = create_shared(c"NSApplication");
        if MainThreadMarker::new().is_some() {
            assert!(made.is_ok());
        } else {
            assert!(matches!(made, Err(NativeError::NotMainThread)));
        }
    }

    #[test]
    fn a_subclass_inherits_from_its_ancestors_only() {
        let application = NSApplication::class();
        let panel = NSPanel::class();
        assert!(inherits(application, application));
        assert!(inherits(application, NSObject::class()));
        assert!(!inherits(application, panel));
    }
}
