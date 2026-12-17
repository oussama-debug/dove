use dove_contract::app::Permission;
use dove_contract::run::{Failure, PauseReason, RunEvent};
use dove_contract::value::RunId;
use dove_desktop_gpui::engine::{Blindness, Told};
use dove_desktop_gpui::permission::{Asked, Step, needed, page_after, step, to_ask};
use dove_eyes::desktop::WatchFailed;
use dove_eyes::frames::CameraFailed;
use dove_runtime::ear::MicrophoneFault;

#[test]
fn a_missing_permission_is_asked_for_when_a_run_needs_it_and_the_microphone_never() {
    let run = RunId::new(uuid::Uuid::nil());
    let failed = |permission| RunEvent::Failed {
        run,
        failure: Failure::PermissionMissing { permission },
    };
    assert_eq!(
        to_ask(&failed(Permission::Accessibility)),
        Some(Permission::Accessibility)
    );
    assert_eq!(
        to_ask(&RunEvent::Paused {
            run,
            reason: PauseReason::PermissionOff {
                permission: Permission::InputMonitoring
            },
        }),
        Some(Permission::InputMonitoring)
    );
    assert_eq!(to_ask(&failed(Permission::Microphone)), None);
    assert_eq!(to_ask(&RunEvent::Started { run }), None);
}

#[test]
fn macos_asks_first_and_its_page_opens_once_it_will_not_ask_again() {
    let mic = Permission::Microphone;
    let keys = Permission::Accessibility;
    assert_eq!(step(keys, Asked::ByRun, false), Step::Ask);
    assert_eq!(step(keys, Asked::ByRun, true), Step::Nothing);
    assert_eq!(step(keys, Asked::ByPerson, false), Step::Ask);
    assert_eq!(step(keys, Asked::ByPerson, true), Step::OpenPage);
    assert_eq!(step(mic, Asked::ByPerson, false), Step::OpenPage);
    assert_eq!(step(mic, Asked::ByRun, false), Step::Nothing);
    assert_eq!(
        step(Permission::ScreenRecording, Asked::ByPerson, false),
        Step::OpenPage
    );
    assert!(page_after(Permission::SpeechRecognition, Some(false)));
    assert!(!page_after(Permission::SpeechRecognition, Some(true)));
    assert!(!page_after(keys, Some(false)));
    assert!(!page_after(Permission::InputMonitoring, Some(false)));
}

#[test]
fn what_the_engine_cannot_see_or_hear_names_the_permission_that_would_let_it() {
    let run = RunId::new(uuid::Uuid::nil());
    let refused = Told::Run(Box::new(RunEvent::Failed {
        run,
        failure: Failure::PermissionMissing {
            permission: Permission::Accessibility,
        },
    }));
    assert_eq!(needed(&refused), Some(Permission::Accessibility));
    assert_eq!(
        needed(&Told::Deaf(MicrophoneFault::NotAllowed)),
        Some(Permission::Microphone)
    );
    assert_eq!(
        needed(&Told::Deaf(MicrophoneFault::Silent)),
        Some(Permission::Microphone)
    );
    assert_eq!(needed(&Told::Deaf(MicrophoneFault::NoDevice)), None);
    assert_eq!(
        needed(&Told::Blind(Blindness::Watch(WatchFailed::NotAllowed))),
        Some(Permission::Accessibility)
    );
    assert_eq!(
        needed(&Told::Blind(Blindness::Read)),
        Some(Permission::ScreenRecording)
    );
    assert_eq!(
        needed(&Told::Blind(Blindness::Film(CameraFailed::NotAllowed))),
        Some(Permission::ScreenRecording)
    );
    assert_eq!(needed(&Told::Ended), None);
}
