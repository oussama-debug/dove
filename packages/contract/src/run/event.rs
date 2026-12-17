use serde::{Deserialize, Serialize};
use specta::Type;

use crate::app::Permission;
use crate::run::{Approval, Settlement, Target};
use crate::value::{
    App, ApprovalId, Around, Choices, KeyChord, NamedKey, Point, ProviderId, QuestionId, Rect,
    RunId, ShortText, StepId,
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "event", rename_all = "snake_case", deny_unknown_fields)]
pub enum RunEvent {
    Started {
        run: RunId,
    },
    Listening {
        run: RunId,
    },
    GettingReady {
        run: RunId,
        window: Rect,
    },
    Transcript {
        run: RunId,
        text: String,
        stage: TranscriptStage,
    },
    StepStarted {
        run: RunId,
        step: StepId,
        action: Action,
        around: Around,
    },
    StepFinished {
        run: RunId,
        step: StepId,
    },
    StepRetried {
        run: RunId,
        step: StepId,
        reason: RetryReason,
    },
    ResultUnknown {
        run: RunId,
        step: StepId,
        action: Action,
    },
    ApprovalNeeded {
        run: RunId,
        approval: Approval,
    },
    ApprovalSettled {
        run: RunId,
        approval: ApprovalId,
        settlement: Settlement,
    },
    /// The card's time after a hold: while `held_s` is set its time left stands there, until
    /// `expires_at_unix_s`, when it runs out all the same, comes nearer.
    ApprovalTimed {
        run: RunId,
        approval: ApprovalId,
        expires_at_unix_s: u32,
        held_s: Option<u32>,
    },
    CourseChanged {
        run: RunId,
        replaced: Option<ShortText>,
        now: ShortText,
    },
    WaitingForModel {
        run: RunId,
        usual_s: Option<u32>,
    },
    QuestionAsked {
        run: RunId,
        question: Question,
    },
    Annotation {
        run: RunId,
        mark: Mark,
    },
    Paused {
        run: RunId,
        reason: PauseReason,
    },
    Resumed {
        run: RunId,
    },
    Finished {
        run: RunId,
        summary: String,
        check: Check,
    },
    Stopped {
        run: RunId,
        not_done: Option<ShortText>,
    },
    Failed {
        run: RunId,
        failure: Failure,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum TranscriptStage {
    Partial,
    Final,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    Move { to: Point },
    Click { target: Target },
    Type { target: Target, characters: u32 },
    KeyPress { target: Target, key: NamedKey },
    Shortcut { keys: KeyChord },
    Drag { from: Point, to: Point },
    Scroll { target: Target },
    OpenAddress { target: Target, characters: u32 },
    OpenApp { app: App },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Mark {
    Point { at: Point },
    Highlight { bounds: Rect },
    Teach { bounds: Rect, note: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum PauseReason {
    PersonPaused {},
    PersonTookOver {},
    OwnWindowHasKeyboard {},
    SecureTyping {},
    ListenerOff {},
    OneTimeCode {},
    Offline {},
    ApprovalExpired {},
    PermissionOff { permission: Permission },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Failure {
    PermissionMissing {
        permission: Permission,
    },
    KeyNeeded {
        provider: ProviderId,
    },
    ProviderUnreachable {
        provider: ProviderId,
    },
    Offline {},
    /// Words were heard and matched no command.
    SpeechNotUnderstood {
        heard: Option<ShortText>,
    },
    /// No words came; speech recognition may not tell silence from a microphone that is off. Once words have been
    /// heard in this launch, the microphone is known to work.
    NothingHeard {
        heard_words_before: bool,
    },
    /// The computer's speech recognition has no model for the language yet.
    SpeechModelMissing {},
    /// The computer's speech recognition cannot be used now.
    SpeechUnavailable {},
    /// Speech recognition is turned off in the computer's settings.
    SpeechTurnedOff {},
    AppClosed {
        app: App,
    },
    DisplayGone {},
    HistoryUnreadable {},
    Unexpected {},
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum RetryReason {
    Moved,
    Gone,
    SeveralMatches,
    NoEffect,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct Question {
    pub id: QuestionId,
    pub text: ShortText,
    pub choices: Choices,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Check {
    Seen {
        what: ShortText,
    },
    /// The act went out and nothing showed that it worked.
    NotSeen {
        why: ShortText,
    },
    /// This step was not done; earlier steps may have been.
    NotDone {
        why: ShortText,
        reason: NotDoneReason,
    },
}

/// Why a step was not done, without words, so a log can tell the endings apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum NotDoneReason {
    /// The person said no, chose none of the choices, or said it did not happen.
    Person,
    /// dove never does this, or the settings turn it off.
    Refused,
    /// What the step needed was not there, or the app did not take it.
    Missed,
    /// Only part of the words went in.
    PartlyTyped,
    ModelFailed,
    /// The model answered in words only.
    ModelSaid,
    Microphone,
}
