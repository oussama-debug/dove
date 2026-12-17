use std::time::Instant;

use crate::decide::{About, Answer, Choices, Decider, Question, Questions, Undecided};

/// The words are taken as a whole request from this probability of yes.
pub const COMPLETE_AT: f64 = 0.8;
/// A reading of new speech is acted on from this confidence.
pub const SURE_AT: f64 = 0.6;

/// What new speech means while a request runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Meant {
    /// It changes the running request.
    Correction,
    /// It asks for something else, beside or after the running request.
    NewRequest,
    /// The running request should stop.
    Stop,
    /// It was not said to the assistant.
    Unrelated,
}

const MEANINGS: [(&str, Meant); 4] = [
    ("correction", Meant::Correction),
    ("new request", Meant::NewRequest),
    ("stop", Meant::Stop),
    ("unrelated", Meant::Unrelated),
];

/// Whether the words said so far are a whole request, so the planner may start before they are
/// final. An answer the decider declines reads as not whole.
///
/// # Errors
/// `Undecided` when no answer came by `by` or it did not fit.
pub async fn complete<D: Decider>(
    decider: &D,
    words: &str,
    by: Instant,
) -> Result<bool, Undecided> {
    let about = About::from(format!("Words said so far: {words}"));
    let question = Question::YesNo {
        ask: "Is this a whole request to a computer assistant, one it could carry out now without \
              waiting for more words?"
            .into(),
    };
    match only(decider, &about, question, by).await? {
        Answer::YesNo { yes } => Ok(yes.get() >= COMPLETE_AT),
        Answer::Declined => Ok(false),
        Answer::Choice { .. } | Answer::Score { .. } => Err(Undecided::Unreadable),
    }
}

/// What `said` means while the request asked with `running` goes on.
///
/// # Errors
/// `Undecided::Unsure` when the decider is not sure enough or declines; others when no answer came
/// by `by` or it did not fit.
pub async fn meant<D: Decider>(
    decider: &D,
    running: &str,
    said: &str,
    by: Instant,
) -> Result<Meant, Undecided> {
    let about = About::from(format!(
        "The assistant is carrying out this request: {running}\nThe person now says: {said}"
    ));
    let choices: Vec<Box<str>> = MEANINGS.iter().map(|&(name, _)| name.into()).collect();
    let question = Question::Choice {
        ask: "What do the person's new words mean for the request being carried out?".into(),
        choices: Choices::try_from(choices).map_err(|_| Undecided::Unreadable)?,
    };
    match only(decider, &about, question, by).await? {
        Answer::Choice { chosen, confidence } if confidence.get() >= SURE_AT => MEANINGS
            .get(chosen)
            .map(|&(_, meant)| meant)
            .ok_or(Undecided::Unreadable),
        Answer::Choice { .. } | Answer::Declined => Err(Undecided::Unsure),
        Answer::YesNo { .. } | Answer::Score { .. } => Err(Undecided::Unreadable),
    }
}

/// Asks one question, giving up at `by` whatever the decider does.
async fn only<D: Decider>(
    decider: &D,
    about: &About,
    question: Question,
    by: Instant,
) -> Result<Answer, Undecided> {
    let questions = Questions::try_from(vec![question]).map_err(|_| Undecided::Unreadable)?;
    let asked = decider.decide(about, &questions, by);
    let answers = tokio::time::timeout_at(tokio::time::Instant::from_std(by), asked)
        .await
        .map_err(|_| Undecided::Late)??;
    let mut answers = answers.into_iter();
    match (answers.next(), answers.next()) {
        (Some(answer), None) => Ok(answer),
        (Some(_), Some(_)) | (None, _) => Err(Undecided::Unreadable),
    }
}
