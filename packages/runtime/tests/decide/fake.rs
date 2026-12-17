use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use anyhow::Result;
use dove_runtime::decide::{About, Answer, Decider, Probability, Question, Questions, Undecided};

pub enum Reply {
    Answers(Vec<Answer>),
    Fails(Undecided),
    Never,
}

/// What one ask carried, as the decider saw it.
#[derive(Debug, PartialEq, Eq)]
pub struct Asked {
    pub about: String,
    pub kinds: Vec<&'static str>,
    pub choices: Vec<Vec<String>>,
}

/// Gives the same reply to every ask, and keeps what each ask carried.
pub struct Fake {
    pub reply: Reply,
    pub asked: Mutex<Vec<Asked>>,
}

impl Fake {
    pub const fn new(reply: Reply) -> Self {
        Self {
            reply,
            asked: Mutex::new(Vec::new()),
        }
    }

    pub fn asked(&self) -> MutexGuard<'_, Vec<Asked>> {
        self.asked.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Decider for Fake {
    async fn decide(
        &self,
        about: &About,
        questions: &Questions,
        _by: Instant,
    ) -> Result<Vec<Answer>, Undecided> {
        let asked = Asked {
            about: about.as_str().to_owned(),
            kinds: questions.iter().map(kind).collect(),
            choices: questions
                .iter()
                .map(|question| match question {
                    Question::Choice { choices, .. } => choices.iter().map(str::to_owned).collect(),
                    Question::YesNo { .. } | Question::Score { .. } => Vec::new(),
                })
                .collect(),
        };
        self.asked().push(asked);
        match &self.reply {
            Reply::Answers(answers) => Ok(answers.clone()),
            Reply::Fails(why) => Err(*why),
            Reply::Never => std::future::pending().await,
        }
    }
}

const fn kind(question: &Question) -> &'static str {
    match question {
        Question::YesNo { .. } => "yes or no",
        Question::Choice { .. } => "choice",
        Question::Score { .. } => "score",
    }
}

pub fn chance(value: f64) -> Result<Probability> {
    Ok(Probability::try_from(value)?)
}

pub fn yes(value: f64) -> Result<Reply> {
    Ok(Reply::Answers(vec![Answer::YesNo {
        yes: chance(value)?,
    }]))
}

pub fn chose(chosen: usize, confidence: f64) -> Result<Reply> {
    Ok(Reply::Answers(vec![Answer::Choice {
        chosen,
        confidence: chance(confidence)?,
    }]))
}

pub fn paused() -> Result<tokio::runtime::Runtime> {
    Ok(tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .start_paused(true)
        .build()?)
}
