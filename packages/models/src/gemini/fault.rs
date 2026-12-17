//! The one table from how a connection ended to what the session does next. Close codes as listed on
//! <https://aistudio.google.com/api-reference/live>. The provider gives a close reason as text with no
//! code of its own, so the words matched here are the only place its messages are read.

use dove_agent::ports::ModelError;

/// How a connection ended. The reason may hold the provider's words; it is never shown or logged.
#[derive(Clone, PartialEq, Eq)]
pub enum Ending {
    /// No close frame: the network, a timeout, or no setup answer in time.
    Lost,
    Closed {
        code: u16,
        reason: String,
    },
    /// The upgrade to a WebSocket was answered with this HTTP status.
    Answered {
        status: u16,
    },
    /// A message that is not one the reference describes.
    Garbled,
}

impl std::fmt::Debug for Ending {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Lost => formatter.write_str("Lost"),
            Self::Closed { code, .. } => write!(formatter, "Closed({code})"),
            Self::Answered { status } => write!(formatter, "Answered({status})"),
            Self::Garbled => formatter.write_str("Garbled"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// An ending the protocol plans for: connect again, with the handle when there is one.
    Resume,
    /// Temporary: connect again after a pause, a few times, then end with this error.
    Retry(ModelError),
    /// Say it, and connect again only when the next turn needs it.
    Tell(ModelError),
    End(ModelError),
}

pub fn classify(ending: &Ending) -> Fault {
    match ending {
        Ending::Lost => Fault::Resume,
        Ending::Garbled => Fault::End(ModelError::Unexpected),
        Ending::Answered { status } => answered(*status),
        Ending::Closed { code, reason } => closed(*code, &reason.to_lowercase()),
    }
}

const fn answered(status: u16) -> Fault {
    match status {
        401 | 403 => Fault::End(ModelError::KeyRefused),
        429 => Fault::Retry(ModelError::ProviderLimit),
        500..=599 => Fault::Retry(ModelError::Busy),
        _ => Fault::End(ModelError::Unexpected),
    }
}

fn closed(code: u16, reason: &str) -> Fault {
    let says = |words: &[&str]| words.iter().any(|w| reason.contains(w));
    match code {
        1000 | 1001 | 1006 => Fault::Resume,
        1008 if says(&["inactivity"]) => Fault::Resume,
        1008 if says(&["api key", "api_key", "permission_denied", "unauthenticated"]) => {
            Fault::End(ModelError::KeyRefused)
        }
        1008 if says(&["safety", "blocked"]) => Fault::Tell(ModelError::Refused),
        1008 if says(&["not_found", "handle"]) => Fault::End(ModelError::Dropped),
        1011 if says(&["resource_exhausted", "quota", "rate limit"]) => {
            Fault::Retry(ModelError::ProviderLimit)
        }
        1011 if says(&["unavailable", "overloaded", "internal"]) => Fault::Retry(ModelError::Busy),
        1011 if says(&["session duration", "deadline_exceeded"]) => Fault::Resume,
        _ => Fault::End(ModelError::Unexpected),
    }
}
