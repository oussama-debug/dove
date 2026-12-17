use std::fmt;
use std::time::Duration;

use dove_contract::live::{Arguments, Observation, ToolName};

/// Knows the few commands that need no planner, from words that stopped changing and the screen.
pub trait Reflex: Send + Sync + fmt::Debug + 'static {
    /// `None` for words it does not know, or knows more than one way: the planner takes those.
    fn grasp(&self, words: &str, screen: &Observation) -> Option<Grasp>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Grasp {
    pub what: Grasped,
    pub care: Care,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Grasped {
    /// One call of a built-in tool, run through the same hands as the planner's.
    Call {
        tool: ToolName,
        arguments: Arguments,
    },
    /// The person wants their current request stopped.
    Stop,
}

/// How long the words must stay the same before the reflex acts on them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Care {
    /// Easy to take back, or changes nothing.
    Harmless,
    /// Sends, opens, removes or leaves something.
    Careful,
}

impl Care {
    pub const fn wait(self) -> Duration {
        match self {
            Self::Harmless => Duration::from_millis(120),
            Self::Careful => Duration::from_millis(450),
        }
    }
}
