use std::fmt;
use std::sync::Arc;
use std::time::Instant;

use dove_contract::live::{CallId, LaneId, Observation, Outcome, RequestId, ToolCall};
use dove_contract::run::Instruction;

use crate::clock::Mark;

/// What the planner says to the person. They may repeat what is on the screen, so only their size
/// is shown when printed.
#[derive(Clone, PartialEq, Eq)]
pub struct Words(Box<str>);

impl Words {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<Box<str>> for Words {
    fn from(words: Box<str>) -> Self {
        Self(words)
    }
}

impl From<String> for Words {
    fn from(words: String) -> Self {
        Self(words.into_boxed_str())
    }
}

impl From<&str> for Words {
    fn from(words: &str) -> Self {
        Self(words.into())
    }
}

impl From<Words> for String {
    fn from(words: Words) -> Self {
        words.0.into_string()
    }
}

impl fmt::Debug for Words {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "Words({} bytes)", self.0.len())
    }
}

/// What a lane's planner is given to think about next.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Turn {
    /// The person's words, at the start of a request.
    Begin { words: Arc<Instruction> },
    /// What came of each call the last turn made, in the order they were made.
    Results { outcomes: Vec<(CallId, Outcome)> },
}

/// What a planner gives while it thinks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Thought {
    /// A tool call whose arguments are complete; it runs at once, while the planner goes on.
    Call(ToolCall),
    /// A call the planner made that could not be read; it is answered as `Outcome::Invalid`.
    Refused(CallId),
    /// Words for the person.
    Said(Words),
}

/// Everything the desk hears of: the person, and what its lanes' work gave.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Input {
    /// The person's final words. `at` is when the person asked, as the place they asked from saw it.
    Ask { words: Instruction, at: Instant },
    /// Words the person is still saying that have not changed since `stable`, and the screen then.
    Heard {
        words: Instruction,
        stable: Instant,
        screen: Arc<Observation>,
    },
    /// A time the desk asked to be woken at has come.
    Wake,
    /// Stops one request, running or waiting.
    Stop { request: RequestId, at: Instant },
    /// Stops every lane and empties the queue.
    StopAll { at: Instant },
    Thought {
        lane: LaneId,
        request: RequestId,
        thought: Thought,
    },
    /// The planner's turn is over; `failed` when it could not finish it.
    TurnEnded {
        lane: LaneId,
        request: RequestId,
        failed: bool,
    },
    Acted {
        lane: LaneId,
        request: RequestId,
        call: CallId,
        outcome: Outcome,
        /// When the screen first showed what the act did, if it did in time.
        observed: Option<Instant>,
    },
}

/// What the desk decided; the shell carries it out, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    Think {
        lane: LaneId,
        request: RequestId,
        turn: Turn,
    },
    Act {
        lane: LaneId,
        request: RequestId,
        call: ToolCall,
    },
    /// The lane's next calls are carried out on this screen, in place of what its planner saw.
    Seen {
        lane: LaneId,
        screen: Arc<Observation>,
    },
    /// Drops whatever the lane still has running.
    Cancel {
        lane: LaneId,
    },
    /// Give the desk `Input::Wake` once `at` has come.
    Wake {
        at: Instant,
    },
    /// A mark timed when the shell gets to it, after the effects before it were carried out.
    Mark {
        request: RequestId,
        mark: Mark,
    },
    Report(Report),
}

/// What the person's surfaces and the timings log are told.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Report {
    /// A request arrived with these words; every later report about it names only its number.
    Asked {
        request: RequestId,
        words: Arc<Instruction>,
    },
    /// No lane was free; `ahead` requests wait before it.
    Queued {
        request: RequestId,
        ahead: usize,
    },
    Started {
        request: RequestId,
        lane: LaneId,
    },
    Said {
        request: RequestId,
        words: Words,
    },
    Acted {
        request: RequestId,
        call: CallId,
        outcome: Outcome,
    },
    Finished {
        request: RequestId,
        finish: Finish,
    },
    Marked {
        request: RequestId,
        mark: Mark,
        at: Instant,
    },
    /// This many reports were lost because nobody read them in time.
    Dropped {
        count: u64,
    },
}

impl Report {
    /// Whether the report may be lost when nobody reads in time. A request's start and end never
    /// are, so every request seen beginning is seen ending.
    pub const fn may_drop(&self) -> bool {
        match self {
            Self::Said { .. } | Self::Acted { .. } | Self::Marked { .. } => true,
            Self::Asked { .. }
            | Self::Queued { .. }
            | Self::Started { .. }
            | Self::Finished { .. }
            | Self::Dropped { .. } => false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Finish {
    /// The planner ended a turn with nothing more to do.
    Done,
    /// The planner could not finish a turn.
    Failed,
    Stopped,
    /// It took more turns than any request may.
    TooLong,
    /// The queue was full, so it never started.
    QueueFull,
}
