use dove_contract::app::Permission;
use dove_contract::run::{Failure, PauseReason, RunEvent, Settlement, TranscriptStage};
use dove_contract::value::{ApprovalId, RunId};
use dove_desktop::KEYS;
use dove_desktop::tray::{Asked, Doing, Row, Seen, Status, Step, page_after, rows, step, to_ask};

fn seen_of(all: [Row; 4], permission: Permission) -> Option<Seen> {
    all.iter()
        .find(|r| r.permission == permission)
        .map(|r| r.seen)
}

#[test]
fn the_microphone_is_not_checked_until_speech_returned_words_even_if_a_reader_says_on() {
    let all_on = |_| Some(true);
    let before = rows(&all_on, false);
    assert_eq!(
        seen_of(before, Permission::Microphone),
        Some(Seen::NotCheckedYet)
    );
    assert_eq!(before[0].text(), "Microphone: Not checked yet");
    assert_eq!(
        seen_of(rows(&all_on, true), Permission::Microphone),
        Some(Seen::On)
    );
}

#[test]
fn the_other_three_show_what_was_read_and_nothing_read_is_not_checked_yet() {
    let read = |p| match p {
        Permission::SpeechRecognition => Some(true),
        Permission::Accessibility => Some(false),
        Permission::InputMonitoring | Permission::Microphone | Permission::ScreenRecording => None,
    };
    let all = rows(&read, true);
    assert_eq!(seen_of(all, Permission::SpeechRecognition), Some(Seen::On));
    assert_eq!(seen_of(all, Permission::Accessibility), Some(Seen::Off));
    assert_eq!(
        seen_of(all, Permission::InputMonitoring),
        Some(Seen::NotCheckedYet)
    );
    assert_eq!(
        all.map(Row::text),
        [
            "Microphone: On",
            "Speech Recognition: On",
            "Accessibility: Off",
            "Input Monitoring: Not checked yet",
        ]
    );
}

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
fn the_tooltip_says_what_dove_is_doing_and_teaches_the_shortcut() {
    let run = RunId::new(uuid::Uuid::nil());
    let heard = |stage| RunEvent::Transcript {
        run,
        text: "open".to_owned(),
        stage,
    };
    let said = [
        RunEvent::Listening { run },
        heard(TranscriptStage::Partial),
        heard(TranscriptStage::Final),
        RunEvent::Started { run },
        RunEvent::WaitingForModel { run, usual_s: None },
        RunEvent::Paused {
            run,
            reason: PauseReason::PersonPaused {},
        },
        RunEvent::Stopped {
            run,
            not_done: None,
        },
    ]
    .map(|event| Doing::after(&event).tooltip());
    assert_eq!(
        said,
        [
            "Listening. Let go to start".to_owned(),
            "Listening. Let go to start".to_owned(),
            format!("Working. Hold {KEYS} to talk"),
            format!("Working. Hold {KEYS} to talk"),
            format!("Waiting for an answer. Hold {KEYS} to talk"),
            format!("Paused. Hold {KEYS} to talk"),
            format!("Ready. Hold {KEYS} to talk"),
        ]
    );
    assert_eq!(
        Doing::Ready.tooltip(),
        format!("Ready. Hold {KEYS} to talk")
    );
}

#[test]
fn a_question_or_an_approval_teaches_the_shortcut_that_answers_it() -> Result<(), serde_json::Error>
{
    let asked = question()?;
    assert_eq!(
        Doing::after(&asked).tooltip(),
        format!("Needs you. Press {KEYS} to answer")
    );
    Ok(())
}

fn question() -> Result<RunEvent, serde_json::Error> {
    serde_json::from_str(
        r#"{"event":"question_asked","run":"00000000-0000-0000-0000-000000000000",
            "question":{"id":"00000000-0000-0000-0000-000000000001","text":"Which one?","choices":["A","B"]}}"#,
    )
}

fn needed(id: u128) -> Result<RunEvent, serde_json::Error> {
    serde_json::from_value(serde_json::json!({
        "event": "approval_needed",
        "run": uuid::Uuid::nil().to_string(),
        "approval": {
            "id": uuid::Uuid::from_u128(id).to_string(),
            "asked_at_unix_s": 1,
            "expires_at_unix_s": null,
            "act": {"kind": "delete", "place": {
                "app": {"id": "org.example.files", "name": "Files"},
                "window": 7,
                "target": {"role": "button", "label": "Delete",
                    "bounds": {"x_pt": 0, "y_pt": 0, "width_pt": 64, "height_pt": 28}},
                "around": []
            }, "what": "2 files"},
            "people": null,
            "can_undo": true,
            "warning": null
        }
    }))
}

#[test]
fn the_tooltip_still_asks_while_any_approval_or_question_is_open() -> Result<(), serde_json::Error>
{
    let run = RunId::new(uuid::Uuid::nil());
    let settled = |id| RunEvent::ApprovalSettled {
        run,
        approval: ApprovalId::new(uuid::Uuid::from_u128(id)),
        settlement: Settlement::Allowed,
    };
    let asked = question()?;
    let mut status = Status::default();
    let shown = [
        RunEvent::Started { run },
        needed(1)?,
        needed(2)?,
        settled(1),
        RunEvent::Resumed { run },
        settled(2),
        asked,
        RunEvent::Resumed { run },
        RunEvent::WaitingForModel { run, usual_s: None },
        RunEvent::Stopped {
            run,
            not_done: None,
        },
    ]
    .map(|event| status.hear(&event));
    assert_eq!(
        shown,
        [
            Some(Doing::Working),
            Some(Doing::Asking),
            None,
            None,
            None,
            Some(Doing::Working),
            Some(Doing::Asking),
            None,
            Some(Doing::Waiting),
            Some(Doing::Ready),
        ]
    );
    Ok(())
}

#[test]
fn a_step_that_starts_after_the_answer_stops_asking() -> Result<(), serde_json::Error> {
    let run = RunId::new(uuid::Uuid::nil());
    let started: RunEvent = serde_json::from_str(
        r#"{"event":"step_started","run":"00000000-0000-0000-0000-000000000000","step":2,
            "action":{"kind":"move","to":{"x_pt":4,"y_pt":8}},"around":[]}"#,
    )?;
    let mut status = Status::default();
    let shown = [RunEvent::Started { run }, question()?, started].map(|event| status.hear(&event));
    assert_eq!(
        shown,
        [
            Some(Doing::Working),
            Some(Doing::Asking),
            Some(Doing::Working)
        ]
    );
    Ok(())
}

#[test]
fn a_card_whose_time_is_held_or_let_run_still_asks() -> Result<(), serde_json::Error> {
    let run = RunId::new(uuid::Uuid::nil());
    let timed = RunEvent::ApprovalTimed {
        run,
        approval: ApprovalId::new(uuid::Uuid::from_u128(1)),
        expires_at_unix_s: 61,
        held_s: Some(40),
    };
    assert_eq!(Doing::after(&timed), Doing::Asking);
    let mut status = Status::default();
    let shown = [RunEvent::Started { run }, needed(1)?, timed].map(|event| status.hear(&event));
    assert_eq!(shown, [Some(Doing::Working), Some(Doing::Asking), None]);
    Ok(())
}
