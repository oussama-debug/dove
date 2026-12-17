use dove_contract::app::Permission;
use objc2_app_kit::NSWorkspace;
use objc2_foundation::{NSString, NSURL};
use speech::{AuthorizationStatus, SpeechRecognizer};

/// Whether one permission is on, or `None` when it cannot be read without `unsafe`.
/// Fits the shell's reader: `Box::new(dove_mac::permission::is_on)`.
pub fn is_on(permission: Permission) -> Option<bool> {
    match permission {
        Permission::SpeechRecognition => speech_on(SpeechRecognizer::authorization_status()),
        Permission::Accessibility => Some(axuielement::is_process_trusted()),
        Permission::InputMonitoring => Some(objc2_core_graphics::CGPreflightListenEventAccess()),
        Permission::Microphone | Permission::ScreenRecording => None,
    }
}

/// Asks macOS for one permission and says whether it is on now; macOS shows its own prompt the first time.
/// Speech recognition waits for the answer, up to 30 s: never call this on the main thread.
/// The microphone is asked by starting speech, so here it gives `None`.
pub fn ask(permission: Permission) -> Option<bool> {
    match permission {
        Permission::SpeechRecognition => SpeechRecognizer::request_authorization()
            .ok()
            .and_then(speech_on),
        Permission::Accessibility => Some(axuielement::is_process_trusted_with_prompt()),
        Permission::InputMonitoring => Some(objc2_core_graphics::CGRequestListenEventAccess()),
        Permission::Microphone | Permission::ScreenRecording => None,
    }
}

/// Opens the permission's own page in System Settings. False when macOS refused to open it.
pub fn open_page(permission: Permission) -> bool {
    open(page(permission))
}

/// Opens the page where dictation, which speech recognition needs, is turned on; false when it did not open.
pub fn open_speech_page() -> bool {
    open("x-apple.systempreferences:com.apple.Keyboard-Settings.extension?Dictation")
}

fn open(address: &str) -> bool {
    NSURL::URLWithString(&NSString::from_str(address))
        .is_some_and(|page| NSWorkspace::sharedWorkspace().openURL(&page))
}

fn page(permission: Permission) -> &'static str {
    match permission {
        Permission::Microphone => {
            "x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone"
        }
        Permission::SpeechRecognition => {
            "x-apple.systempreferences:com.apple.preference.security?Privacy_SpeechRecognition"
        }
        Permission::Accessibility => {
            "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility"
        }
        Permission::InputMonitoring => {
            "x-apple.systempreferences:com.apple.preference.security?Privacy_ListenEvent"
        }
        Permission::ScreenRecording => {
            "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture"
        }
    }
}

fn speech_on(status: AuthorizationStatus) -> Option<bool> {
    match status {
        AuthorizationStatus::Authorized => Some(true),
        AuthorizationStatus::Denied
        | AuthorizationStatus::Restricted
        | AuthorizationStatus::NotDetermined => Some(false),
        AuthorizationStatus::Unknown | _ => None,
    }
}

#[cfg(test)]
mod tests {
    use dove_contract::app::Permission;
    use speech::AuthorizationStatus;

    use crate::permission::{page, speech_on};

    #[test]
    fn each_permission_opens_its_own_privacy_page() {
        assert!(page(Permission::Microphone).ends_with("?Privacy_Microphone"));
        assert!(page(Permission::SpeechRecognition).ends_with("?Privacy_SpeechRecognition"));
        assert!(page(Permission::Accessibility).ends_with("?Privacy_Accessibility"));
        assert!(page(Permission::InputMonitoring).ends_with("?Privacy_ListenEvent"));
    }

    #[test]
    fn speech_states_map_without_guessing() {
        assert_eq!(speech_on(AuthorizationStatus::Authorized), Some(true));
        assert_eq!(speech_on(AuthorizationStatus::Restricted), Some(false));
        assert_eq!(speech_on(AuthorizationStatus::NotDetermined), Some(false));
        assert_eq!(speech_on(AuthorizationStatus::Unknown), None);
    }
}
