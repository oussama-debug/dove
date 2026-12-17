use std::fmt;
use std::future::Future;
use std::time::Instant;

/// Answers typed questions about some text with probabilities, quicker than a planner turn.
pub trait Decider: Send + Sync + 'static {
    /// One answer per question, in the same order, if they come by `by`. Callers also bound the
    /// wait themselves, so a decider that overruns is given up on.
    fn decide(
        &self,
        about: &About,
        questions: &Questions,
        by: Instant,
    ) -> impl Future<Output = Result<Vec<Answer>, Undecided>> + Send;
}

/// What the questions are about. It holds the person's words, so only its size is shown.
#[derive(PartialEq, Eq)]
pub struct About(Box<str>);

impl About {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<String> for About {
    fn from(text: String) -> Self {
        Self(text.into_boxed_str())
    }
}

impl fmt::Debug for About {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "About({} bytes)", self.0.len())
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Question {
    /// Answered with the probability of yes.
    YesNo {
        ask: Box<str>,
    },
    Choice {
        ask: Box<str>,
        choices: Choices,
    },
    Score {
        ask: Box<str>,
        levels: Levels,
    },
}

/// 1 to 400 questions asked at once.
#[derive(Debug, PartialEq, Eq)]
pub struct Questions(Vec<Question>);

impl Questions {
    pub const MOST: usize = 400;

    pub fn iter(&self) -> impl ExactSizeIterator<Item = &Question> {
        self.0.iter()
    }
}

impl TryFrom<Vec<Question>> for Questions {
    type Error = Unaskable;

    fn try_from(questions: Vec<Question>) -> Result<Self, Unaskable> {
        if (1..=Self::MOST).contains(&questions.len()) {
            Ok(Self(questions))
        } else {
            Err(Unaskable::Questions)
        }
    }
}

/// 2 to 255 different choices.
#[derive(Debug, PartialEq, Eq)]
pub struct Choices(Vec<Box<str>>);

impl Choices {
    pub fn iter(&self) -> impl ExactSizeIterator<Item = &str> {
        self.0.iter().map(AsRef::as_ref)
    }

    pub fn position(&self, choice: &str) -> Option<usize> {
        self.0.iter().position(|offered| **offered == *choice)
    }
}

impl TryFrom<Vec<Box<str>>> for Choices {
    type Error = Unaskable;

    fn try_from(choices: Vec<Box<str>>) -> Result<Self, Unaskable> {
        if !(2..=255).contains(&choices.len()) {
            return Err(Unaskable::Choices);
        }
        let repeated = choices.iter().enumerate().any(|(at, choice)| {
            choices
                .iter()
                .skip(at.saturating_add(1))
                .any(|later| later == choice)
        });
        if repeated {
            return Err(Unaskable::Choices);
        }
        Ok(Self(choices))
    }
}

/// 2 to 10 levels, lowest first.
#[derive(Debug, PartialEq, Eq)]
pub struct Levels(Vec<Box<str>>);

impl Levels {
    pub fn iter(&self) -> impl ExactSizeIterator<Item = &str> {
        self.0.iter().map(AsRef::as_ref)
    }
}

impl TryFrom<Vec<Box<str>>> for Levels {
    type Error = Unaskable;

    fn try_from(levels: Vec<Box<str>>) -> Result<Self, Unaskable> {
        if (2..=10).contains(&levels.len()) {
            Ok(Self(levels))
        } else {
            Err(Unaskable::Levels)
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Unaskable {
    #[error("1 to 400 questions may be asked at once")]
    Questions,
    #[error("a question offers 2 to 255 different choices")]
    Choices,
    #[error("a score has 2 to 10 levels")]
    Levels,
}

/// From 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
pub struct Probability(f64);

impl Probability {
    pub const fn get(self) -> f64 {
        self.0
    }
}

impl TryFrom<f64> for Probability {
    type Error = Undecided;

    fn try_from(value: f64) -> Result<Self, Undecided> {
        if (0.0..=1.0).contains(&value) {
            Ok(Self(value))
        } else {
            Err(Undecided::Unreadable)
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Answer {
    YesNo {
        yes: Probability,
    },
    Choice {
        /// Where the chosen one is in the question's choices.
        chosen: usize,
        confidence: Probability,
    },
    Score {
        /// The probability-weighted mean of the level indices, from 0 for the lowest.
        score: f64,
        confidence: Probability,
    },
    /// The decider would not answer this one.
    Declined,
}

/// Why no answer came; the caller goes on without one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Undecided {
    #[error("no answer came in time")]
    Late,
    #[error("the decider could not be asked or did not answer")]
    Failed,
    #[error("the answer did not fit the question")]
    Unreadable,
    #[error("the decider was not sure enough")]
    Unsure,
}
