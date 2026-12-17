//! What the engine cannot see or hear asks for the permission that would let it: macOS asks once,
//! and after that the menu bar opens the permission's page of System Settings.

mod ask;

pub use ask::{Asker, Permissions};

use dove_contract::app::Permission;
use dove_contract::run::{Failure, PauseReason, RunEvent};
use dove_runtime::ear::MicrophoneFault;

use crate::engine::{Blindness, Told};

/// The permissions the engine needs, in the order the menu bar shows them.
pub const SHOWN: [Permission; 3] = [
    Permission::Microphone,
    Permission::ScreenRecording,
    Permission::Accessibility,
];

/// The permission that would have let the engine do what it just told it could not.
pub fn needed(told: &Told) -> Option<Permission> {
    match told {
        Told::Run(event) => to_ask(event),
        Told::Deaf(MicrophoneFault::NotAllowed | MicrophoneFault::Silent) => {
            Some(Permission::Microphone)
        }
        Told::Deaf(MicrophoneFault::NoDevice | MicrophoneFault::Unavailable) | Told::Ended => None,
        Told::Blind(Blindness::Watch(_)) => Some(Permission::Accessibility),
        Told::Blind(Blindness::Read | Blindness::Film(_)) => Some(Permission::ScreenRecording),
    }
}

/// The permission to ask for after this event, the moment it was needed. The microphone is asked by
/// starting speech, which has already happened, so it is never asked here.
pub fn to_ask(event: &RunEvent) -> Option<Permission> {
    let permission = if let RunEvent::Failed {
        failure: Failure::PermissionMissing { permission },
        ..
    } = event
    {
        *permission
    } else if let RunEvent::Paused {
        reason: PauseReason::PermissionOff { permission },
        ..
    } = event
    {
        *permission
    } else {
        return None;
    };
    (permission != Permission::Microphone).then_some(permission)
}

/// Who wants a permission turned on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Asked {
    /// The engine could not do something without it.
    ByRun,
    /// The person chose it in the menu bar.
    ByPerson,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// macOS shows its own question.
    Ask,
    /// macOS will not ask again, or cannot be asked: its page of System Settings opens.
    OpenPage,
    Nothing,
}

/// macOS asks once; after that only its page turns a permission on. The engine asks at most once a
/// launch, so a failing run never opens pages by itself.
pub fn step(permission: Permission, asked: Asked, asked_before: bool) -> Step {
    let can_ask = match permission {
        Permission::SpeechRecognition | Permission::Accessibility | Permission::InputMonitoring => {
            !asked_before
        }
        Permission::Microphone | Permission::ScreenRecording => false,
    };
    match (asked, can_ask) {
        (Asked::ByRun | Asked::ByPerson, true) => Step::Ask,
        (Asked::ByPerson, false) => Step::OpenPage,
        (Asked::ByRun, false) => Step::Nothing,
    }
}

/// After asking: speech recognition waits for the person's answer, so an answer of off is final and
/// its page opens. The others answer at once, while their own question is still on screen.
pub fn page_after(permission: Permission, answer: Option<bool>) -> bool {
    permission == Permission::SpeechRecognition && answer == Some(false)
}

pub const fn name(permission: Permission) -> &'static str {
    match permission {
        Permission::Microphone => "Microphone",
        Permission::SpeechRecognition => "Speech Recognition",
        Permission::Accessibility => "Accessibility",
        Permission::InputMonitoring => "Input Monitoring",
        Permission::ScreenRecording => "Screen Recording",
    }
}
