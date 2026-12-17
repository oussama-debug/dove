//! Endings as the provider's error page lists them. Apart from inactivity, the close reasons are made
//! up, none was recorded, and each must leave its close unexpected.

use dove_models::gemini::Ending;
use dove_models::gemini::ear::{EarError, Fault, Kind, Retry, classify};

fn closed(code: u16, reason: &str) -> Ending {
    Ending::Closed {
        code,
        reason: reason.to_owned(),
    }
}

const fn failed(error: EarError, retry: Retry) -> Fault {
    Fault {
        kind: Kind::Failed(error),
        retry,
    }
}

fn check(rows: Vec<(Ending, Fault)>) {
    for (ending, fault) in rows {
        assert_eq!(classify(&ending), fault, "{ending:?}");
    }
}

#[test]
fn connections_that_never_opened() {
    use EarError::{BadSetup, Busy, KeyRefused, ModelUnavailable, OutOfCredit, ProviderLimit};
    let answered = |status| Ending::Answered { status };
    check(vec![
        (Ending::Lost, failed(EarError::Lost, Retry::Temporary)),
        (
            Ending::Garbled,
            failed(EarError::Unexpected, Retry::Permanent),
        ),
        (answered(400), failed(BadSetup, Retry::Permanent)),
        (answered(401), failed(KeyRefused, Retry::Permanent)),
        (answered(403), failed(KeyRefused, Retry::Permanent)),
        (answered(402), failed(OutOfCredit, Retry::Permanent)),
        (answered(404), failed(ModelUnavailable, Retry::Permanent)),
        (answered(429), failed(ProviderLimit, Retry::Temporary)),
        (answered(503), failed(Busy, Retry::Temporary)),
        (
            answered(418),
            failed(EarError::Unexpected, Retry::Permanent),
        ),
    ]);
}

#[test]
fn closes_by_code() {
    check(vec![
        (
            closed(1000, ""),
            Fault {
                kind: Kind::Finished,
                retry: Retry::OnDemand,
            },
        ),
        (closed(1001, ""), failed(EarError::Lost, Retry::Temporary)),
        (closed(1006, ""), failed(EarError::Lost, Retry::Temporary)),
        (
            closed(1007, "made-up: wordTimestamp is not supported"),
            failed(EarError::BadSetup, Retry::Permanent),
        ),
        (
            closed(4000, "made-up"),
            failed(EarError::Unexpected, Retry::Permanent),
        ),
    ]);
}

#[test]
fn policy_closes_split_by_reason() {
    check(vec![
        (
            closed(1008, "Session closed due to client inactivity."),
            Fault {
                kind: Kind::Idle,
                retry: Retry::OnDemand,
            },
        ),
        (
            closed(1008, "SESSION CLOSED DUE TO CLIENT INACTIVITY"),
            Fault {
                kind: Kind::Idle,
                retry: Retry::OnDemand,
            },
        ),
    ]);
}

#[test]
fn a_policy_close_for_any_reason_not_documented_stays_unexpected() {
    let unexpected = failed(EarError::Unexpected, Retry::Permanent);
    check(
        [
            "made-up: 402 payment required",
            "made-up: API key not valid.",
            "made-up: PERMISSION_DENIED",
            "made-up: model not found for API version v1beta",
            "made-up: the token limit was exceeded",
            "made-up: ALREADY_EXISTS",
            "",
        ]
        .into_iter()
        .map(|reason| (closed(1008, reason), unexpected))
        .collect(),
    );
}

#[test]
fn internal_closes_are_always_temporary() {
    check(vec![
        (
            closed(1011, "made-up: RESOURCE_EXHAUSTED: quota exceeded"),
            failed(EarError::Busy, Retry::Temporary),
        ),
        (
            closed(1011, "made-up: the maximum session duration was reached"),
            failed(EarError::Busy, Retry::Temporary),
        ),
        (closed(1011, ""), failed(EarError::Busy, Retry::Temporary)),
    ]);
}
