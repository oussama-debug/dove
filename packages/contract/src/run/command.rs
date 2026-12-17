use serde::{Deserialize, Serialize};
use specta::Type;

use crate::value::{ApprovalId, QuestionId, RunId, StepId};
use crate::{ParseError, trimmed_within};

#[derive(Debug, Deserialize, Type)]
#[serde(tag = "command", rename_all = "snake_case", deny_unknown_fields)]
pub enum RunCommand {
    Start {
        instruction: Instruction,
    },
    /// Sent at the press of the shortcut, so no word is lost; during a run it listens for words to add and holds the next step.
    Speak {},
    /// Sent when the shortcut is let go; `keep: false` throws the words away.
    EndSpeech {
        keep: bool,
    },
    Approve {
        approval: ApprovalId,
    },
    Deny {
        approval: ApprovalId,
    },
    /// The pointer rests on the card, or left it: its time stands still while held. Never an answer.
    Hold {
        approval: ApprovalId,
        held: bool,
    },
    Pause {
        run: RunId,
    },
    Resume {
        run: RunId,
    },
    Stop {
        run: RunId,
    },
    /// Settles a step whose result is unknown; nothing is replayed because of the answer.
    AnswerUnknown {
        run: RunId,
        step: StepId,
        answer: UnknownAnswer,
    },
    AnswerQuestion {
        run: RunId,
        question: QuestionId,
        answer: Answer,
    },
    AddWords {
        run: RunId,
        words: Instruction,
    },
}

#[derive(Debug, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Answer {
    Choice { index: u8 },
    Words { words: Instruction },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum UnknownAnswer {
    Happened,
    DidNotHappen,
    StopRun,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(try_from = "String")]
#[specta(type = String)]
pub struct Instruction(String);

/// The person's words, so only their size is shown.
impl std::fmt::Debug for Instruction {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "Instruction({} bytes)", self.0.len())
    }
}

impl Instruction {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for Instruction {
    type Error = ParseError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        trimmed_within(&value, 2000)
            .map(Self)
            .ok_or(ParseError::Instruction)
    }
}
