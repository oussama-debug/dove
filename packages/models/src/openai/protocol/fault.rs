//! The one table from what the provider answered to what the adapter does next, as its error-code,
//! rate-limit and WebSocket guides list the statuses, types and codes. The kind says what the caller
//! does, the retry state whether trying again may help, and the rest is kept raw for the trace.

use std::time::Duration;

use Key::{Code, Status, Statuses, Type};
use Kind::{
    Expired, KeyRefused, OutOfCredit, Overloaded, RateLimited, Rejected, TooLate, Unexpected,
};
use Retry::{Permanent, Temporary};

use crate::openai::protocol::wire::ApiError;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// No connection could be made, or it was lost.
    Unreachable,
    /// Our request is wrong; sending it again changes nothing.
    Rejected,
    KeyRefused,
    OutOfCredit,
    Overloaded,
    RateLimited,
    /// The connection, or its memory of the conversation, is gone: connect again and send the whole
    /// context.
    Expired,
    /// The response the steered words were meant for is over: send them as a new request.
    TooLate,
    /// No answer by the time the caller gave.
    OutOfTime,
    Unexpected,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Retry {
    Permanent,
    /// Trying the same operation again, after a pause, may work.
    Temporary,
    /// It was temporary, and the tries ran out.
    Exhausted,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operation {
    Connect,
    Create,
    Steer,
    Decide,
}

/// What went wrong, and how far the request got.
#[derive(Debug, PartialEq, Eq)]
pub enum Trouble {
    /// No connection: nothing was sent.
    NotConnected,
    /// The connection dropped after the request was sent and before its end, so it may have been
    /// taken. It is never sent again on its own.
    Lost,
    /// The server refused before starting: an HTTP status on connecting, or an error event.
    Refused(ApiError),
    /// The response started, then failed with this code. Some of its output may already be used, so
    /// it is never sent again on its own.
    Failed { code: Option<Box<str>> },
    /// A message we could not read.
    Garbled,
    /// The time the caller gave ran out.
    OutOfTime,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{operation:?} failed: {kind:?} ({retry:?})")]
pub struct Fault {
    pub kind: Kind,
    pub retry: Retry,
    pub operation: Operation,
    pub status: Option<u16>,
    pub error_type: Option<Box<str>>,
    pub code: Option<Box<str>>,
    pub retry_after: Option<Duration>,
}

impl Fault {
    /// What the retry loop gives once its tries ran out.
    #[must_use]
    pub fn exhausted(self) -> Self {
        let retry = match self.retry {
            Retry::Temporary | Retry::Exhausted => Retry::Exhausted,
            Retry::Permanent => Retry::Permanent,
        };
        Self { retry, ..self }
    }
}

enum Key {
    Code(&'static str),
    Type(&'static str),
    Status(u16),
    Statuses(u16, u16),
}

/// The first row that matches wins, so the order is part of the table. A row not listed is
/// `Unexpected` and permanent.
const TABLE: &[(Key, Kind, Retry)] = &[
    (Code("previous_response_not_found"), Expired, Temporary),
    (
        Code("websocket_connection_limit_reached"),
        Expired,
        Temporary,
    ),
    (Code("invalid_stream_id"), Rejected, Permanent),
    (Code("websocket_stream_limit_reached"), Rejected, Permanent),
    (Code("credit_balance_exhausted"), OutOfCredit, Permanent),
    (Code("project_spend_limit_exceeded"), OutOfCredit, Permanent),
    (
        Code("organization_spend_limit_exceeded"),
        OutOfCredit,
        Permanent,
    ),
    (Code("api_key_spend_limit_exceeded"), OutOfCredit, Permanent),
    (
        Code("organization_usage_limit_exceeded"),
        OutOfCredit,
        Permanent,
    ),
    (Code("slow_down"), RateLimited, Temporary),
    (Code("rate_limit_exceeded"), RateLimited, Temporary),
    (Code("server_is_overloaded"), Overloaded, Temporary),
    (Code("server_error"), Unexpected, Temporary),
    (Code("model_not_found"), Rejected, Permanent),
    (Code("misalignment_policy_violation"), Rejected, Permanent),
    (Code("too_many_pending_steers"), RateLimited, Temporary),
    (Code("response_already_completed"), TooLate, Permanent),
    (Code("response_not_active"), TooLate, Permanent),
    (Code("response_not_found"), TooLate, Permanent),
    (Code("steering_not_supported"), Rejected, Permanent),
    (Code("invalid_input"), Rejected, Permanent),
    (Code("successor_creation_failed"), Unexpected, Permanent),
    (Code("invalid_prompt"), Rejected, Permanent),
    (Code("data_residency_mismatch"), Rejected, Permanent),
    (Code("bio_policy"), Rejected, Permanent),
    (Code("image_content_policy_violation"), Rejected, Permanent),
    (Code("invalid_image"), Rejected, Permanent),
    (Code("invalid_image_format"), Rejected, Permanent),
    (Code("invalid_base64_image"), Rejected, Permanent),
    (Code("invalid_image_url"), Rejected, Permanent),
    (Code("invalid_image_mode"), Rejected, Permanent),
    (Code("image_too_large"), Rejected, Permanent),
    (Code("image_too_small"), Rejected, Permanent),
    (Code("image_parse_error"), Rejected, Permanent),
    (Code("image_file_too_large"), Rejected, Permanent),
    (Code("unsupported_image_media_type"), Rejected, Permanent),
    (Code("empty_image_file"), Rejected, Permanent),
    (Code("failed_to_download_image"), Rejected, Permanent),
    (Code("image_file_not_found"), Rejected, Permanent),
    (Type("insufficient_quota"), OutOfCredit, Permanent),
    (Status(401), KeyRefused, Permanent),
    (Status(403), KeyRefused, Permanent),
    (Type("rate_limit_error"), RateLimited, Temporary),
    (Type("service_unavailable_error"), Overloaded, Temporary),
    (Type("invalid_request_error"), Rejected, Permanent),
    (Status(400), Rejected, Permanent),
    (Status(404), Rejected, Permanent),
    (Status(422), Unexpected, Temporary),
    (Status(429), RateLimited, Temporary),
    (Status(503), Overloaded, Temporary),
    (Statuses(500, 599), Unexpected, Temporary),
];

pub fn classify(trouble: Trouble, operation: Operation) -> Fault {
    let bare = |kind, retry| Fault {
        kind,
        retry,
        operation,
        status: None,
        error_type: None,
        code: None,
        retry_after: None,
    };
    match trouble {
        Trouble::NotConnected => bare(Kind::Unreachable, Temporary),
        Trouble::Lost => bare(Kind::Unreachable, Permanent),
        Trouble::Garbled => bare(Unexpected, Permanent),
        Trouble::OutOfTime => bare(Kind::OutOfTime, Permanent),
        Trouble::Failed { code } => {
            let (kind, _) = lookup(None, None, code.as_deref());
            Fault {
                code,
                ..bare(kind, Permanent)
            }
        }
        Trouble::Refused(error) => {
            let (kind, retry) = lookup(
                error.status,
                error.error_type.as_deref(),
                error.code.as_deref(),
            );
            Fault {
                status: error.status,
                error_type: error.error_type,
                code: error.code,
                retry_after: error.retry_after,
                ..bare(kind, retry)
            }
        }
    }
}

fn lookup(status: Option<u16>, error_type: Option<&str>, code: Option<&str>) -> (Kind, Retry) {
    TABLE
        .iter()
        .find(|(key, ..)| match *key {
            Key::Code(wanted) => code == Some(wanted),
            Key::Type(wanted) => error_type == Some(wanted),
            Key::Status(wanted) => status == Some(wanted),
            Key::Statuses(low, high) => status.is_some_and(|s| (low..=high).contains(&s)),
        })
        .map_or((Unexpected, Permanent), |&(_, kind, retry)| (kind, retry))
}
