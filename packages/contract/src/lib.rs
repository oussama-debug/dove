pub mod value {
    mod id;
    mod key;
    mod screen;
    mod secret;
    mod text;

    pub use id::{App, AppId, ApprovalId, ProviderId, QuestionId, RunId, StepId, WindowId};
    pub use key::{Key, KeyChord, KeyKind, Modifiers, NamedKey};
    pub use screen::{Point, Rect};
    pub use secret::{ApiKey, ConsentText, KeyEnding};
    pub use text::{Around, Choices, HttpsAddress, ShortText};
}

pub mod run {
    mod approval;
    mod command;
    mod event;

    pub use approval::{Act, Approval, Consequence, Place, Role, Settlement, Target, Warning};
    pub use command::{Answer, Instruction, RunCommand, UnknownAnswer};
    pub use event::{
        Action, Check, Failure, Mark, NotDoneReason, PauseReason, Question, RetryReason, RunEvent,
        TranscriptStage,
    };
}

pub mod live {
    mod act;
    mod call;
    mod frame;
    mod id;
    mod observation;
    mod outcome;

    pub use act::{Act, ActKind, Toward};
    pub use call::{Arguments, ToolCall, ToolName};
    pub use frame::{DisplayId, Frame};
    pub use id::{CallId, LANES, LaneId, RequestId, ScreenVersion};
    pub use observation::{ElementId, ElementSeen, Observation, WindowSeen};
    pub use outcome::{NotSent, Outcome, Refusal};
}

pub mod app {
    mod command;
    mod event;

    pub use command::{
        Acts, AppCommand, AskWord, AskWords, FreeChoice, HistoryQuery, Mode, PageSize, Permission,
        Rgb, Rules, Settings,
    };
    pub use event::{
        AppEvent, AppFailure, HistoryPage, KeyState, ModeOffer, Modes, PermissionStatus, Provider,
        Retention, RunDetail, RunOutcome, RunSummary, StepOutcome, StepRecord, UnreadableRun,
    };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ParseError {
    #[error("an id is a lowercase hyphenated UUID")]
    Id,
    #[error("an app id is 1 to 255 ASCII letters, digits, dots or hyphens")]
    AppId,
    #[error("an api key is 16 to 512 visible ASCII characters")]
    ApiKey,
    #[error("the text to consent to is 1 to 4000 characters and not blank")]
    ConsentText,
    #[error("a key is one character, or a key name such as space or arrow_left")]
    Key,
    #[error("an instruction is 1 to 2000 characters after trimming")]
    Instruction,
    #[error("a history query is 1 to 200 characters after trimming")]
    HistoryQuery,
    #[error("a provider id is 1 to 32 lowercase letters or digits, joined by single hyphens")]
    ProviderId,
    #[error("a provider offers at least one mode, none twice")]
    Modes,
    #[error("a shortcut holds command, option or control")]
    Modifiers,
    #[error("short text is 1 to 200 characters after trimming")]
    ShortText,
    #[error("a target has at most 4 labels around it")]
    Around,
    #[error("a question has no choices or 2 to 4")]
    Choices,
    #[error("an address is https, has a host, and is at most 2048 visible ASCII characters")]
    HttpsAddress,
    #[error("a key ending is exactly 4 visible ASCII characters")]
    KeyEnding,
    #[error("a page holds 10, 20 or 50 runs")]
    PageSize,
    #[error("ask words hold at least one language, and each language at least one word")]
    AskWords,
    #[error("a call id is 1 to 128 visible ASCII characters")]
    CallId,
    #[error("a tool name is 1 to 64 lowercase ASCII letters, digits or underscores")]
    ToolName,
    #[error("tool arguments are one JSON object of at most 64 KiB")]
    Arguments,
}

fn is_edge(character: char) -> bool {
    character.is_whitespace() || character == '\u{feff}'
}

fn is_blank(value: &str) -> bool {
    value.chars().all(is_edge)
}

fn trimmed_within(value: &str, most_chars: usize) -> Option<String> {
    let trimmed = value.trim_matches(is_edge);
    (1..=most_chars)
        .contains(&trimmed.chars().count())
        .then(|| trimmed.to_owned())
}
