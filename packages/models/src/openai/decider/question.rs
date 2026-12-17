//! What the decider is asked and what it answers, checked against the limits the reference lists:
//! 1 to 400 questions, 2 to 255 distinct choices, 2 to 10 levels from low to high. Answers come in
//! question order, and each is read against its question.

use std::sync::Arc;

use data_encoding::BASE64;
use dove_agent::ports::Dollars;
use dove_contract::live::Frame;
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

use crate::openai::protocol::wire::{Detail, Usage};

pub const MOST_QUESTIONS: usize = 400;
pub const MOST_PIECES: usize = 16_384;
pub const MOST_TEXT_CHARS: usize = 10_485_760;

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum Malformed {
    #[error("{count} questions; 1 to {MOST_QUESTIONS} may be asked at once")]
    Questions { count: usize },
    #[error("{count} choices; a question offers 2 to 255")]
    Choices { count: usize },
    #[error("two choices have the same value")]
    SameChoice,
    #[error("{count} levels; a score has 2 to 10")]
    Levels { count: usize },
    #[error("{count} input pieces; 1 to {MOST_PIECES} may be sent")]
    Pieces { count: usize },
    #[error("a text piece is over {MOST_TEXT_CHARS} characters")]
    LongText,
}

/// What the questions are about, as one message from the person.
#[derive(Debug)]
pub struct Input(Vec<Piece>);

#[derive(Debug)]
pub enum Piece {
    Text(Box<str>),
    Picture { frame: Arc<Frame>, detail: Detail },
    Json(Json),
}

impl TryFrom<Vec<Piece>> for Input {
    type Error = Malformed;

    fn try_from(pieces: Vec<Piece>) -> Result<Self, Malformed> {
        if !(1..=MOST_PIECES).contains(&pieces.len()) {
            return Err(Malformed::Pieces {
                count: pieces.len(),
            });
        }
        let long = |piece: &Piece| matches!(piece, Piece::Text(text) if text.chars().count() > MOST_TEXT_CHARS);
        if pieces.iter().any(long) {
            return Err(Malformed::LongText);
        }
        Ok(Self(pieces))
    }
}

#[derive(Debug)]
pub struct Questions(Vec<Question>);

#[derive(Debug, Serialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Question {
    /// Answered with the probability that it is true.
    Predicate { instructions: Box<str> },
    Choice {
        instructions: Box<str>,
        choices: Choices,
    },
    Score {
        instructions: Box<str>,
        levels: Levels,
    },
}

impl TryFrom<Vec<Question>> for Questions {
    type Error = Malformed;

    fn try_from(questions: Vec<Question>) -> Result<Self, Malformed> {
        if (1..=MOST_QUESTIONS).contains(&questions.len()) {
            Ok(Self(questions))
        } else {
            Err(Malformed::Questions {
                count: questions.len(),
            })
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Value {
    Text(Box<str>),
    Flag(bool),
}

#[derive(Debug, Serialize)]
pub struct Choice {
    pub value: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<Box<str>>,
}

#[derive(Debug, Serialize)]
#[serde(transparent)]
pub struct Choices(Vec<Choice>);

impl TryFrom<Vec<Choice>> for Choices {
    type Error = Malformed;

    fn try_from(choices: Vec<Choice>) -> Result<Self, Malformed> {
        if !(2..=255).contains(&choices.len()) {
            return Err(Malformed::Choices {
                count: choices.len(),
            });
        }
        let repeated = choices.iter().enumerate().any(|(at, choice)| {
            choices
                .iter()
                .skip(at.saturating_add(1))
                .any(|later| later.value == choice.value)
        });
        if repeated {
            return Err(Malformed::SameChoice);
        }
        Ok(Self(choices))
    }
}

#[derive(Debug, Serialize)]
pub struct Level {
    pub label: Box<str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<Box<str>>,
}

/// From lowest to highest.
#[derive(Debug, Serialize)]
#[serde(transparent)]
pub struct Levels(Vec<Level>);

impl TryFrom<Vec<Level>> for Levels {
    type Error = Malformed;

    fn try_from(levels: Vec<Level>) -> Result<Self, Malformed> {
        if (2..=10).contains(&levels.len()) {
            Ok(Self(levels))
        } else {
            Err(Malformed::Levels {
                count: levels.len(),
            })
        }
    }
}

/// From 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq, PartialOrd, Deserialize)]
#[serde(try_from = "f64")]
pub struct Probability(f64);

impl Probability {
    pub const fn get(self) -> f64 {
        self.0
    }
}

impl TryFrom<f64> for Probability {
    type Error = &'static str;

    fn try_from(value: f64) -> Result<Self, Self::Error> {
        if (0.0..=1.0).contains(&value) {
            Ok(Self(value))
        } else {
            Err("a probability is from 0 to 1")
        }
    }
}

#[derive(Debug, PartialEq)]
pub struct Answers {
    /// One for each question, in the same order.
    pub answers: Vec<Answer>,
    pub cost: Dollars,
}

#[derive(Debug, PartialEq)]
pub enum Answer {
    Predicate {
        probability: Probability,
    },
    Choice {
        choice: Value,
        confidence: Probability,
        probabilities: Vec<(Value, Probability)>,
    },
    Score {
        /// The probability-weighted mean of the level indices, from 0 for the lowest.
        score: f64,
        confidence: Probability,
        /// By level index.
        probabilities: Vec<(u8, Probability)>,
    },
    /// The decider would not answer this one.
    Refusal,
}

#[derive(Serialize)]
pub struct Ask<'a> {
    model: &'a str,
    input: [Message<'a>; 1],
    questions: &'a [Question],
}

#[derive(Serialize)]
struct Message<'a> {
    role: &'static str,
    content: Vec<Content<'a>>,
}

#[derive(Serialize)]
#[serde(tag = "type")]
enum Content<'a> {
    #[serde(rename = "input_text")]
    Text { text: &'a str },
    #[serde(rename = "input_image")]
    Image { image_url: String, detail: Detail },
    #[serde(rename = "input_json")]
    Json { data: &'a Json },
}

impl<'a> Ask<'a> {
    pub fn new(model: &'a str, input: &'a Input, questions: &'a Questions) -> Self {
        let content = input.0.iter().map(Content::from).collect();
        Self {
            model,
            input: [Message {
                role: "user",
                content,
            }],
            questions: &questions.0,
        }
    }
}

impl<'a> From<&'a Piece> for Content<'a> {
    fn from(piece: &'a Piece) -> Self {
        match piece {
            Piece::Text(text) => Content::Text { text },
            Piece::Picture { frame, detail } => {
                let mut image_url = String::from("data:image/jpeg;base64,");
                BASE64.encode_append(&frame.jpeg, &mut image_url);
                Content::Image {
                    image_url,
                    detail: *detail,
                }
            }
            Piece::Json(data) => Content::Json { data },
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct Decided {
    answers: Vec<Said>,
    #[serde(default)]
    pub usage: Option<Usage>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum Said {
    Predicate {
        probability: Probability,
    },
    Choice {
        choice: Value,
        confidence: Probability,
        #[serde(default)]
        probabilities: Vec<ChoiceOdds>,
    },
    Score {
        score: f64,
        confidence: Probability,
        #[serde(default)]
        probabilities: Vec<LevelOdds>,
    },
    Refusal {},
}

#[derive(Debug, Deserialize)]
struct ChoiceOdds {
    value: Value,
    probability: Probability,
}

#[derive(Debug, Deserialize)]
struct LevelOdds {
    value: u8,
    probability: Probability,
}

impl Questions {
    /// The answers, when there is one for each question, of its kind and within its choices or
    /// levels.
    pub fn read(&self, decided: Decided) -> Option<Vec<Answer>> {
        if decided.answers.len() != self.0.len() {
            return None;
        }
        self.0
            .iter()
            .zip(decided.answers)
            .map(|(question, said)| question.read(said))
            .collect()
    }
}

impl Question {
    fn read(&self, said: Said) -> Option<Answer> {
        match (self, said) {
            (_, Said::Refusal {}) => Some(Answer::Refusal),
            (Self::Predicate { .. }, Said::Predicate { probability }) => {
                Some(Answer::Predicate { probability })
            }
            (
                Self::Choice { choices, .. },
                Said::Choice {
                    choice,
                    confidence,
                    probabilities,
                },
            ) => choices.read(choice, confidence, probabilities),
            (
                Self::Score { levels, .. },
                Said::Score {
                    score,
                    confidence,
                    probabilities,
                },
            ) => levels.read(score, confidence, probabilities),
            (
                Self::Predicate { .. } | Self::Choice { .. } | Self::Score { .. },
                Said::Predicate { .. } | Said::Choice { .. } | Said::Score { .. },
            ) => None,
        }
    }
}

impl Choices {
    fn read(
        &self,
        choice: Value,
        confidence: Probability,
        odds: Vec<ChoiceOdds>,
    ) -> Option<Answer> {
        let offered = |value: &Value| self.0.iter().any(|choice| choice.value == *value);
        let probabilities: Vec<_> = odds
            .into_iter()
            .map(|odds| (odds.value, odds.probability))
            .collect();
        let known = offered(&choice) && probabilities.iter().all(|(value, _)| offered(value));
        known.then_some(Answer::Choice {
            choice,
            confidence,
            probabilities,
        })
    }
}

impl Levels {
    fn read(&self, score: f64, confidence: Probability, odds: Vec<LevelOdds>) -> Option<Answer> {
        let top = u8::try_from(self.0.len().saturating_sub(1)).ok()?;
        let known = odds.iter().all(|odds| odds.value <= top);
        (known && (0.0..=f64::from(top)).contains(&score)).then(|| Answer::Score {
            score,
            confidence,
            probabilities: odds
                .into_iter()
                .map(|odds| (odds.value, odds.probability))
                .collect(),
        })
    }
}
