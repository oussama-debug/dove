//! What a step that cannot go on means for the request, decided in one place. A new failure has to
//! choose one of these before it compiles.

use dove_contract::app::Permission;
use dove_contract::run::{Failure, NotDoneReason};

use crate::policy::Refusal;
use crate::ports::{ActError, AppError, Change, MicrophoneError, ModelError, ReadError, Why};

pub(crate) enum Halt {
    /// Nothing was done. In a model's sentence the model hears why, gets the new screen and goes on;
    /// without a model the run ends with these words.
    Back(Why, String),
    /// It was sent and not seen, so it may have happened.
    Unseen(String),
    /// It was sent and the screen changed, but what it was for was not seen; never done.
    Unconfirmed(Change, String),
    /// Only the first `typed` of `of` characters went in, of a password when `secret`.
    Typed {
        typed: usize,
        of: usize,
        secret: bool,
    },
    End(End),
}

/// The only reasons a request ends before it is done.
pub(crate) enum End {
    /// The person said no, chose none of the choices, or said it did not happen.
    Person(&'static str),
    Permission(Permission),
    Refused(Refusal),
    ModelFailed(ModelError),
    /// The model answered in words only: a question only the person can answer, or nothing to do.
    ModelSaid(String),
    Unheard(Unheard),
    /// A password went in and its field is gone, so where it went cannot be checked.
    Vanished,
    /// A broken invariant, never an expected failure.
    Broken,
}

pub(crate) enum Unheard {
    /// Only the speech failures: nothing heard, not understood, no recognizer.
    Speech(Failure),
    Microphone(MicrophoneError),
}

/// What the elements themselves can lack when a step looks for its target.
pub(crate) enum Miss {
    /// Nothing fits; the words say what was looked for.
    Nothing(String),
    Several,
    /// One match in a window not read whole, with no list to confine it.
    Unlisted,
    /// The list named is not the one the model was shown under that number.
    Shifted,
    TooMany,
    NotPressable,
    NoField,
    KeyboardElsewhere,
    NoFront,
    /// The front app changed, and not by the person; the plan was made for the old one.
    FrontMoved,
    NotInstalled(String),
}

impl From<Miss> for Halt {
    fn from(miss: Miss) -> Self {
        let (why, words) = match miss {
            Miss::Nothing(words) => (Why::NoSuchElement, words),
            Miss::Several => (Why::Unclear, "More than one thing matches".to_owned()),
            Miss::Unlisted => (
                Why::Unlisted,
                "The window was not read whole, so another may have this label".to_owned(),
            ),
            Miss::Shifted => (
                Why::Changed,
                "That list is not the one shown before".to_owned(),
            ),
            Miss::TooMany => (
                Why::Unclear,
                "Too many things match; say more of the name".to_owned(),
            ),
            Miss::NotPressable => (Why::NotAllowed, "That cannot be pressed".to_owned()),
            Miss::NoField => (
                Why::NoSuchElement,
                "No text field has the keyboard".to_owned(),
            ),
            Miss::KeyboardElsewhere => (
                Why::Changed,
                "The keyboard did not go to that field".to_owned(),
            ),
            Miss::NoFront => (Why::Changed, "No app is in front".to_owned()),
            Miss::FrontMoved => (
                Why::Changed,
                "Another app is in front now, so nothing more was done".to_owned(),
            ),
            Miss::NotInstalled(name) => (
                Why::NoSuchApp,
                format!("Nothing installed is called “{name}”"),
            ),
        };
        Self::Back(why, words)
    }
}

impl From<ReadError> for Halt {
    fn from(error: ReadError) -> Self {
        match error {
            ReadError::NotAllowed(permission) => Self::End(End::Permission(permission)),
            ReadError::Refused => Self::End(End::Refused(Refusal::NeverTouched)),
            ReadError::TimedOut => back(Why::Changed, "The app did not answer in time"),
            ReadError::Gone => back(Why::Changed, "The app or window is gone"),
        }
    }
}

impl From<ActError> for Halt {
    fn from(error: ActError) -> Self {
        match error {
            ActError::NotAllowed(permission) => Self::End(End::Permission(permission)),
            ActError::Refused => Self::End(End::Refused(Refusal::NeverTouched)),
            ActError::Ambiguous => back(
                Why::Unclear,
                "More than one thing matches; nothing was done",
            ),
            ActError::Gone | ActError::Changed => back(
                Why::Changed,
                "It changed before dove could act; nothing was done",
            ),
            ActError::NotPressable => back(Why::NotAllowed, "That cannot be pressed"),
            ActError::TimedOut => back(
                Why::Changed,
                "The app did not answer in time; nothing was done",
            ),
            ActError::Unanswered => Self::Unseen(
                "It was sent and the app did not answer; it may have happened".to_owned(),
            ),
        }
    }
}

impl From<AppError> for Halt {
    fn from(error: AppError) -> Self {
        match error {
            AppError::Gone => back(Why::NoSuchApp, "The app is no longer installed"),
            AppError::Refused => back(Why::NotAllowed, "The app could not be opened"),
        }
    }
}

impl From<ModelError> for End {
    fn from(error: ModelError) -> Self {
        match error {
            ModelError::NoKey
            | ModelError::KeyNotAllowed
            | ModelError::KeyUnreadable
            | ModelError::KeyRefused
            | ModelError::ProviderLimit
            | ModelError::Busy
            | ModelError::Unreachable
            | ModelError::Dropped
            | ModelError::Closed
            | ModelError::Refused
            | ModelError::NoAnswer
            | ModelError::Malformed
            | ModelError::Unexpected => Self::ModelFailed(error),
        }
    }
}

impl From<End> for Halt {
    fn from(end: End) -> Self {
        Self::End(end)
    }
}

fn back(why: Why, words: &str) -> Halt {
    Halt::Back(why, words.to_owned())
}

/// The words a run ends with and why, or the failure it reports.
pub(crate) enum Verdict {
    NotDone(String, NotDoneReason),
    Failed(Failure),
}

impl End {
    pub(crate) fn verdict(self) -> Verdict {
        let not_done = |words: &str, reason| Verdict::NotDone(words.to_owned(), reason);
        match self {
            Self::Person(words) => not_done(words, NotDoneReason::Person),
            Self::Permission(permission) => {
                Verdict::Failed(Failure::PermissionMissing { permission })
            }
            Self::Refused(refusal) => not_done(refusal_words(refusal), NotDoneReason::Refused),
            Self::ModelFailed(error) => not_done(model_words(error), NotDoneReason::ModelFailed),
            Self::ModelSaid(question) => Verdict::NotDone(question, NotDoneReason::ModelSaid),
            Self::Unheard(Unheard::Speech(failure)) => Verdict::Failed(failure),
            Self::Unheard(Unheard::Microphone(MicrophoneError::NotAllowed)) => {
                Verdict::Failed(Failure::PermissionMissing {
                    permission: Permission::Microphone,
                })
            }
            Self::Unheard(Unheard::Microphone(error)) => {
                not_done(microphone_words(error), NotDoneReason::Microphone)
            }
            Self::Vanished => not_done(
                "A password went into a field that is gone now. Check where it went before you go on",
                NotDoneReason::Missed,
            ),
            Self::Broken => Verdict::Failed(Failure::Unexpected {}),
        }
    }
}

pub(crate) const fn refusal_words(refusal: Refusal) -> &'static str {
    match refusal {
        Refusal::NeverTouched => "dove never touches this app",
        Refusal::Secret => {
            "A password is never typed outside the password fields of the app it first went into"
        }
        Refusal::TurnedOff => "Your settings turn this off",
        Refusal::Unshown => {
            "dove asks only with words the card can show; these are too long or blank"
        }
    }
}

pub(crate) const fn model_words(error: ModelError) -> &'static str {
    match error {
        ModelError::NoKey => "Add a key for the model in Settings",
        ModelError::KeyNotAllowed => "Allow dove to read the model's key",
        ModelError::KeyUnreadable => "The model's key could not be read; add it again in Settings",
        ModelError::KeyRefused => "The model refused the key; check it in Settings",
        ModelError::ProviderLimit | ModelError::Busy => "The model is busy; try again soon",
        ModelError::Unreachable => "The model cannot be reached; check the connection",
        ModelError::Dropped | ModelError::Closed => "The connection to the model ended",
        ModelError::Refused => "The model would not answer this",
        ModelError::NoAnswer => "No answer came; try again",
        ModelError::Malformed | ModelError::Unexpected => "The model's answer could not be used",
    }
}

const fn microphone_words(error: MicrophoneError) -> &'static str {
    match error {
        MicrophoneError::NotAllowed => "Allow dove to use the microphone",
        MicrophoneError::NoDevice => "Connect a microphone and try again",
        MicrophoneError::Unavailable => "The microphone cannot be used now",
        MicrophoneError::Silent => {
            "The microphone gives no sound. Check that it is on, and that dove may use it"
        }
    }
}
