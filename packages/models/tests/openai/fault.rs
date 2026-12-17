//! Errors in the envelope the reference documents, with the statuses, types and codes of the error,
//! rate-limit and WebSocket guides. The messages are made up.

use std::time::Duration;

use anyhow::{Result, bail};
use dove_models::openai::Kind::{
    Expired, KeyRefused, OutOfCredit, Overloaded, RateLimited, Rejected, TooLate, Unexpected,
    Unreachable,
};
use dove_models::openai::Retry::{Exhausted, Permanent, Temporary};
use dove_models::openai::{
    ApiError, Event, Fault, Kind, Operation, Retry, Trouble, classify, read,
};
use serde_json::{Value, json};

type Row = (
    Option<u16>,
    Option<&'static str>,
    Option<&'static str>,
    Kind,
    Retry,
);

const INVALID: Option<&str> = Some("invalid_request_error");
const QUOTA: Option<&str> = Some("insufficient_quota");
const BUSY: Option<&str> = Some("service_unavailable_error");

fn refused(status: Option<u16>, error: &Value) -> Result<ApiError> {
    let mut message = json!({ "type": "error", "error": error });
    if let Some(status) = status {
        message["status"] = json!(status);
    }
    let Event::Error(error) = read(&message.to_string())? else {
        bail!("not an error");
    };
    Ok(error)
}

fn check(operation: Operation, rows: &[Row]) -> Result<()> {
    for &(status, error_type, code, kind, retry) in rows {
        let body = json!({ "type": error_type, "code": code, "message": "made-up", "param": null });
        let fault = classify(Trouble::Refused(refused(status, &body)?), operation);
        assert_eq!(
            (fault.kind, fault.retry),
            (kind, retry),
            "{status:?} {body}"
        );
    }
    Ok(())
}

const WEBSOCKET: &[Row] = &[
    (
        Some(400),
        INVALID,
        Some("previous_response_not_found"),
        Expired,
        Temporary,
    ),
    (
        Some(400),
        INVALID,
        Some("websocket_connection_limit_reached"),
        Expired,
        Temporary,
    ),
    (
        Some(400),
        INVALID,
        Some("invalid_stream_id"),
        Rejected,
        Permanent,
    ),
    (
        Some(400),
        INVALID,
        Some("websocket_stream_limit_reached"),
        Rejected,
        Permanent,
    ),
    (Some(400), INVALID, None, Rejected, Permanent),
    (None, INVALID, Some("made_up_new_code"), Rejected, Permanent),
];

const ACCESS: &[Row] = &[
    (Some(401), INVALID, None, KeyRefused, Permanent),
    (Some(401), None, None, KeyRefused, Permanent),
    (Some(403), None, None, KeyRefused, Permanent),
    (
        Some(403),
        None,
        Some("misalignment_policy_violation"),
        Rejected,
        Permanent,
    ),
    (
        Some(404),
        INVALID,
        Some("model_not_found"),
        Rejected,
        Permanent,
    ),
];

const TOO_MANY: &[Row] = &[
    (
        Some(429),
        Some("rate_limit_error"),
        Some("slow_down"),
        RateLimited,
        Temporary,
    ),
    (
        Some(429),
        None,
        Some("rate_limit_exceeded"),
        RateLimited,
        Temporary,
    ),
    (
        Some(429),
        QUOTA,
        Some("credit_balance_exhausted"),
        OutOfCredit,
        Permanent,
    ),
    (
        Some(429),
        QUOTA,
        Some("project_spend_limit_exceeded"),
        OutOfCredit,
        Permanent,
    ),
    (
        Some(429),
        QUOTA,
        Some("organization_spend_limit_exceeded"),
        OutOfCredit,
        Permanent,
    ),
    (
        Some(429),
        QUOTA,
        Some("api_key_spend_limit_exceeded"),
        OutOfCredit,
        Permanent,
    ),
    (
        Some(429),
        None,
        Some("organization_usage_limit_exceeded"),
        OutOfCredit,
        Permanent,
    ),
    (
        Some(429),
        QUOTA,
        Some("made_up_new_code"),
        OutOfCredit,
        Permanent,
    ),
    (Some(429), None, None, RateLimited, Temporary),
];

const SERVER: &[Row] = &[
    (Some(500), None, None, Unexpected, Temporary),
    (Some(502), None, None, Unexpected, Temporary),
    (
        Some(503),
        BUSY,
        Some("server_is_overloaded"),
        Overloaded,
        Temporary,
    ),
    (Some(503), None, None, Overloaded, Temporary),
    (Some(422), None, None, Unexpected, Temporary),
    (Some(418), None, None, Unexpected, Permanent),
    (None, None, Some("made_up_new_code"), Unexpected, Permanent),
];

const STEERING: &[Row] = &[
    (
        None,
        INVALID,
        Some("response_already_completed"),
        TooLate,
        Permanent,
    ),
    (
        None,
        INVALID,
        Some("response_not_active"),
        TooLate,
        Permanent,
    ),
    (
        None,
        INVALID,
        Some("response_not_found"),
        TooLate,
        Permanent,
    ),
    (
        None,
        INVALID,
        Some("too_many_pending_steers"),
        RateLimited,
        Temporary,
    ),
    (
        None,
        INVALID,
        Some("steering_not_supported"),
        Rejected,
        Permanent,
    ),
    (None, INVALID, Some("invalid_input"), Rejected, Permanent),
    (
        None,
        INVALID,
        Some("successor_creation_failed"),
        Unexpected,
        Permanent,
    ),
];

#[test]
fn websocket_errors() -> Result<()> {
    check(Operation::Create, WEBSOCKET)
}

#[test]
fn key_and_access_errors() -> Result<()> {
    check(Operation::Connect, ACCESS)
}

#[test]
fn a_429_is_told_apart_by_its_type_and_code() -> Result<()> {
    check(Operation::Create, TOO_MANY)
}

#[test]
fn server_errors() -> Result<()> {
    check(Operation::Create, SERVER)
}

#[test]
fn steering_errors() -> Result<()> {
    check(Operation::Steer, STEERING)
}

#[test]
fn a_response_that_failed_once_started_is_never_retried() {
    let rows = [
        ("server_error", Unexpected),
        ("rate_limit_exceeded", RateLimited),
        ("invalid_base64_image", Rejected),
        ("image_content_policy_violation", Rejected),
        ("vector_store_timeout", Unexpected),
    ];
    for (code, kind) in rows {
        let trouble = Trouble::Failed {
            code: Some(code.into()),
        };
        let fault = classify(trouble, Operation::Create);
        assert_eq!((fault.kind, fault.retry), (kind, Permanent), "{code}");
        assert_eq!(fault.code.as_deref(), Some(code));
    }
}

#[test]
fn how_far_a_request_got_decides_whether_it_is_tried_again() {
    let rows = [
        (Trouble::NotConnected, Unreachable, Temporary),
        (Trouble::Lost, Unreachable, Permanent),
        (Trouble::Garbled, Unexpected, Permanent),
        (Trouble::Failed { code: None }, Unexpected, Permanent),
    ];
    for (trouble, kind, retry) in rows {
        let shown = format!("{trouble:?}");
        let fault = classify(trouble, Operation::Create);
        assert_eq!((fault.kind, fault.retry), (kind, retry), "{shown}");
    }
}

#[test]
fn the_raw_answer_is_kept_and_the_message_never_is() -> Result<()> {
    let error = json!({
        "type": "rate_limit_error", "code": "slow_down", "param": null,
        "message": "made-up: key sk-made-up-secret was refused",
        "headers": { "retry-after": "5" },
    });
    let fault = classify(
        Trouble::Refused(refused(Some(429), &error)?),
        Operation::Create,
    );
    let expected = Fault {
        kind: RateLimited,
        retry: Temporary,
        operation: Operation::Create,
        status: Some(429),
        error_type: Some("rate_limit_error".into()),
        code: Some("slow_down".into()),
        retry_after: Some(Duration::from_secs(5)),
    };
    assert_eq!(fault, expected);
    let shown = format!("{fault} {fault:?}");
    assert!(!shown.contains("sk-made-up"), "{shown}");
    Ok(())
}

#[test]
fn a_temporary_fault_is_exhausted_once_the_tries_ran_out() {
    let temporary = classify(Trouble::NotConnected, Operation::Connect);
    assert_eq!(temporary.exhausted().retry, Exhausted);
    let permanent = classify(Trouble::Lost, Operation::Create);
    assert_eq!(permanent.exhausted().retry, Permanent);
}
