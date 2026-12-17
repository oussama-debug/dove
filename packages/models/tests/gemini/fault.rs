//! Endings as the API reference lists them; the close reasons are made up, none was recorded.

use dove_agent::ports::ModelError;
use dove_models::gemini::{Ending, Fault, classify};

fn closed(code: u16, reason: &str) -> Ending {
    Ending::Closed {
        code,
        reason: reason.to_owned(),
    }
}

fn check(rows: Vec<(Ending, Fault)>) {
    for (ending, fault) in rows {
        assert_eq!(classify(&ending), fault, "{ending:?}");
    }
}

#[test]
fn connections_that_never_opened() {
    check(vec![
        (Ending::Lost, Fault::Resume),
        (Ending::Garbled, Fault::End(ModelError::Unexpected)),
        (
            Ending::Answered { status: 401 },
            Fault::End(ModelError::KeyRefused),
        ),
        (
            Ending::Answered { status: 403 },
            Fault::End(ModelError::KeyRefused),
        ),
        (
            Ending::Answered { status: 429 },
            Fault::Retry(ModelError::ProviderLimit),
        ),
        (
            Ending::Answered { status: 503 },
            Fault::Retry(ModelError::Busy),
        ),
        (
            Ending::Answered { status: 404 },
            Fault::End(ModelError::Unexpected),
        ),
    ]);
}

#[test]
fn closes_by_code() {
    check(vec![
        (closed(1000, ""), Fault::Resume),
        (closed(1006, ""), Fault::Resume),
        (
            closed(1007, "made-up: invalid setup"),
            Fault::End(ModelError::Unexpected),
        ),
        (closed(4000, "made-up"), Fault::End(ModelError::Unexpected)),
    ]);
}

#[test]
fn policy_closes_by_reason() {
    check(vec![
        (
            closed(1008, "made-up: Session closed due to client inactivity."),
            Fault::Resume,
        ),
        (
            closed(1008, "made-up: API key not valid."),
            Fault::End(ModelError::KeyRefused),
        ),
        (
            closed(1008, "made-up: PERMISSION_DENIED"),
            Fault::End(ModelError::KeyRefused),
        ),
        (
            closed(1008, "made-up: the request was blocked for safety"),
            Fault::Tell(ModelError::Refused),
        ),
        (
            closed(1008, "made-up: NOT_FOUND: no such session handle"),
            Fault::End(ModelError::Dropped),
        ),
        (
            closed(1008, "made-up: ALREADY_EXISTS"),
            Fault::End(ModelError::Unexpected),
        ),
    ]);
}

#[test]
fn internal_closes_by_reason() {
    check(vec![
        (
            closed(1011, "made-up: RESOURCE_EXHAUSTED: quota exceeded"),
            Fault::Retry(ModelError::ProviderLimit),
        ),
        (
            closed(1011, "made-up: UNAVAILABLE"),
            Fault::Retry(ModelError::Busy),
        ),
        (
            closed(1011, "made-up: the maximum session duration was reached"),
            Fault::Resume,
        ),
        (
            closed(1011, "made-up: something new"),
            Fault::End(ModelError::Unexpected),
        ),
    ]);
}

#[test]
fn a_close_reason_is_never_printed() {
    let shown = format!(
        "{:?}",
        closed(1008, "made-up: key AIza-made-up was refused")
    );
    assert_eq!(shown, "Closed(1008)");
}
