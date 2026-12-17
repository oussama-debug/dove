//! The decider behind the runtime's neutral port: its questions sent as the provider's, and the
//! provider's answers read back against them.

use std::future::Future;
use std::time::Instant;

use dove_runtime::decide::{self as neutral, About, Undecided};

use crate::openai::decider::client::Decider;
use crate::openai::decider::question::{
    Answer, Choice, Choices, Input, Level, Levels, Piece, Probability, Question, Questions, Value,
};
use crate::openai::protocol::fault::Kind;

impl neutral::Decider for Decider {
    fn decide(
        &self,
        about: &About,
        questions: &neutral::Questions,
        by: Instant,
    ) -> impl Future<Output = Result<Vec<neutral::Answer>, Undecided>> + Send {
        let asked = asked(about, questions);
        async move {
            let (input, asked) = asked?;
            let answers = self
                .ask(&input, &asked, by)
                .await
                .map_err(|fault| undecided(fault.kind))?;
            questions
                .iter()
                .zip(answers.answers)
                .map(|(question, answer)| read(question, answer))
                .collect()
        }
    }
}

fn asked(about: &About, questions: &neutral::Questions) -> Result<(Input, Questions), Undecided> {
    let input =
        Input::try_from(vec![Piece::Text(about.as_str().into())]).map_err(|_| Undecided::Failed)?;
    let asked = questions
        .iter()
        .map(question)
        .collect::<Result<Vec<_>, _>>()?;
    let asked = Questions::try_from(asked).map_err(|_| Undecided::Failed)?;
    Ok((input, asked))
}

fn question(question: &neutral::Question) -> Result<Question, Undecided> {
    Ok(match question {
        neutral::Question::YesNo { ask } => Question::Predicate {
            instructions: ask.as_ref().into(),
        },
        neutral::Question::Choice { ask, choices } => {
            let offered: Vec<Choice> = choices
                .iter()
                .map(|choice| Choice {
                    value: Value::Text(choice.into()),
                    description: None,
                })
                .collect();
            Question::Choice {
                instructions: ask.as_ref().into(),
                choices: Choices::try_from(offered).map_err(|_| Undecided::Failed)?,
            }
        }
        neutral::Question::Score { ask, levels } => {
            let levels: Vec<Level> = levels
                .iter()
                .map(|label| Level {
                    label: label.into(),
                    description: None,
                })
                .collect();
            Question::Score {
                instructions: ask.as_ref().into(),
                levels: Levels::try_from(levels).map_err(|_| Undecided::Failed)?,
            }
        }
    })
}

fn read(question: &neutral::Question, answer: Answer) -> Result<neutral::Answer, Undecided> {
    let chance = |probability: Probability| neutral::Probability::try_from(probability.get());
    match (question, answer) {
        (_, Answer::Refusal) => Ok(neutral::Answer::Declined),
        (neutral::Question::YesNo { .. }, Answer::Predicate { probability }) => {
            Ok(neutral::Answer::YesNo {
                yes: chance(probability)?,
            })
        }
        (
            neutral::Question::Choice { choices, .. },
            Answer::Choice {
                choice: Value::Text(choice),
                confidence,
                ..
            },
        ) => Ok(neutral::Answer::Choice {
            chosen: choices.position(&choice).ok_or(Undecided::Unreadable)?,
            confidence: chance(confidence)?,
        }),
        (
            neutral::Question::Score { .. },
            Answer::Score {
                score, confidence, ..
            },
        ) => Ok(neutral::Answer::Score {
            score,
            confidence: chance(confidence)?,
        }),
        (
            neutral::Question::YesNo { .. }
            | neutral::Question::Choice { .. }
            | neutral::Question::Score { .. },
            Answer::Predicate { .. } | Answer::Choice { .. } | Answer::Score { .. },
        ) => Err(Undecided::Unreadable),
    }
}

const fn undecided(kind: Kind) -> Undecided {
    match kind {
        Kind::OutOfTime => Undecided::Late,
        Kind::Unexpected => Undecided::Unreadable,
        Kind::Unreachable
        | Kind::Rejected
        | Kind::KeyRefused
        | Kind::OutOfCredit
        | Kind::Overloaded
        | Kind::RateLimited
        | Kind::Expired
        | Kind::TooLate => Undecided::Failed,
    }
}
