use dove_contract::run::{PauseReason, RunEvent, Settlement, TranscriptStage};
use dove_contract::value::{ApprovalId, RunId};
use dove_desktop_gpui::engine::{Doing, Status};

#[test]
fn each_event_says_what_dove_is_doing() {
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
    .map(|event| Doing::after(&event));
    assert_eq!(
        said,
        [
            Doing::Listening,
            Doing::Listening,
            Doing::Working,
            Doing::Working,
            Doing::Waiting,
            Doing::Paused,
            Doing::Ready,
        ]
    );
}

#[test]
fn a_question_needs_the_person() -> Result<(), serde_json::Error> {
    assert_eq!(Doing::after(&question()?), Doing::Asking);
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
fn dove_still_asks_while_any_approval_or_question_is_open() -> Result<(), serde_json::Error> {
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
