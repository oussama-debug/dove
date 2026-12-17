use crate::live::ScreenVersion;

/// How far one tool call got.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Sent, and the app answered; `seen` is the first screen version read after it.
    Done { seen: ScreenVersion },
    /// The gate refused it; nothing was sent.
    Refused(Refusal),
    /// Nothing was sent.
    NotSent(NotSent),
    /// Sent with no answer: it may have taken effect, so it is never sent again on its own.
    Unanswered,
    /// No tool has this name, or the arguments do not fit its schema; nothing was sent.
    Invalid,
    /// Its lane was stopped before it was sent.
    Cancelled,
}

impl Outcome {
    /// Whether the call may have changed something the person can see.
    pub const fn may_have_acted(self) -> bool {
        matches!(self, Self::Done { .. } | Self::Unanswered)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The person keeps this app or window out of reach.
    NeverTouched,
    /// It would type into a field that hides what it holds, which only the person does.
    Secret,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotSent {
    /// The element or window is no longer there.
    Gone,
    /// It is there, but not as it was read.
    Changed,
    /// The app did not answer the look-up in time.
    TimedOut,
    /// A permission the act needs is off.
    NotAllowed,
    /// The person was using the pointer or keyboard, which always wins.
    PersonActing,
}
