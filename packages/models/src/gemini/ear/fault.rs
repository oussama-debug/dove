//! The ear's one table from how a connection ended to what comes next, from the close codes on
//! <https://ai.google.dev/gemini-api/docs/api-errors>. Only the inactivity reason is quoted there, so
//! it is the only one read; any other policy close stays unexpected until real reasons are recorded.

use dove_runtime::ear::EarError;

use crate::gemini::fault::Ending;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Closed cleanly by either side.
    Finished,
    /// The provider closed a connection that sent nothing for a while.
    Idle,
    Failed(EarError),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Retry {
    /// Connect again only when there is speech to hear.
    OnDemand,
    /// Connect again after a growing pause, a few times.
    Temporary,
    Permanent,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fault {
    pub kind: Kind,
    pub retry: Retry,
}

const fn row(kind: Kind, retry: Retry) -> Fault {
    Fault { kind, retry }
}

const fn failed(error: EarError, retry: Retry) -> Fault {
    row(Kind::Failed(error), retry)
}

pub fn classify(ending: &Ending) -> Fault {
    match ending {
        Ending::Lost => failed(EarError::Lost, Retry::Temporary),
        Ending::Garbled => failed(EarError::Unexpected, Retry::Permanent),
        Ending::Answered { status } => answered(*status),
        Ending::Closed { code, reason } => closed(*code, idle(reason)),
    }
}

/// Whether a close reason is the documented one for a connection that sent nothing for a while.
/// The reason is read in place and nothing of it is kept.
fn idle(reason: &str) -> bool {
    const SAID: &[u8] = b"inactivity";
    reason
        .as_bytes()
        .windows(SAID.len())
        .any(|words| words.eq_ignore_ascii_case(SAID))
}

const fn answered(status: u16) -> Fault {
    match status {
        400 => failed(EarError::BadSetup, Retry::Permanent),
        401 | 403 => failed(EarError::KeyRefused, Retry::Permanent),
        402 => failed(EarError::OutOfCredit, Retry::Permanent),
        404 => failed(EarError::ModelUnavailable, Retry::Permanent),
        429 => failed(EarError::ProviderLimit, Retry::Temporary),
        500..=599 => failed(EarError::Busy, Retry::Temporary),
        _ => failed(EarError::Unexpected, Retry::Permanent),
    }
}

const fn closed(code: u16, idle: bool) -> Fault {
    match code {
        1000 => row(Kind::Finished, Retry::OnDemand),
        1001 | 1006 => failed(EarError::Lost, Retry::Temporary),
        1007 => failed(EarError::BadSetup, Retry::Permanent),
        1008 if idle => row(Kind::Idle, Retry::OnDemand),
        1011 => failed(EarError::Busy, Retry::Temporary),
        _ => failed(EarError::Unexpected, Retry::Permanent),
    }
}
