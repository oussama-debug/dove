//! A model whose answers the test writes in advance. Engine tests use it as the model.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use super::suite::{Answer, Bench, Received};
use crate::ports::{
    Abilities, CallId, Model, ModelError, Outcome, Pictures, Said, Screen, Session, SoundFormat,
    Turn,
};

/// Cloning shares the script: the test keeps one copy, the engine gets the other.
#[derive(Clone, Debug, Default)]
pub struct FakeModel {
    far: Arc<Mutex<Far>>,
}

#[derive(Debug, Default)]
struct Far {
    answers: VecDeque<Answer>,
    received: Vec<Received>,
}

impl FakeModel {
    fn far(&self) -> MutexGuard<'_, Far> {
        self.far.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Bench for FakeModel {
    fn model(&self) -> Box<dyn Model> {
        Box::new(self.clone())
    }

    fn will(&self, answer: Answer) {
        self.far().answers.push_back(answer);
    }

    fn received(&self) -> Vec<Received> {
        self.far().received.clone()
    }
}

impl Model for FakeModel {
    fn abilities(&self) -> Abilities {
        Abilities {
            sound: Some(SoundFormat { rate_hz: 16_000 }),
            pictures: Some(Pictures {
                jpeg: true,
                png: true,
                every: Duration::from_secs(1),
            }),
            corrected_mid_answer: true,
            keeps_history: true,
            connection_lasts: None,
            kept_for: None,
        }
    }

    fn open(&self, hear: Box<dyn Fn(Said) + Send + Sync>) -> Result<Box<dyn Session>, ModelError> {
        hear(Said::Ready);
        Ok(Box::new(FakeSession {
            model: self.clone(),
            hear,
            ended: None,
            plans: 0,
        }))
    }
}

struct FakeSession {
    model: FakeModel,
    hear: Box<dyn Fn(Said) + Send + Sync>,
    ended: Option<ModelError>,
    plans: u32,
}

impl FakeSession {
    fn open(&self) -> Result<(), ModelError> {
        self.ended.map_or(Ok(()), Err)
    }

    fn answer(&mut self) {
        loop {
            let next = self.model.far().answers.pop_front();
            match next {
                // A resumed session keeps the sentence, so the far end answers it once, after the resume.
                Some(Answer::DropThenResume) => {}
                Some(Answer::Plan { steps, cost }) => {
                    self.plans += 1;
                    (self.hear)(Said::Plan {
                        call: CallId::new(format!("plan-{}", self.plans)),
                        steps,
                    });
                    (self.hear)(Said::Used(cost));
                    return;
                }
                Some(Answer::Done { summary }) => {
                    (self.hear)(Said::Done { summary });
                    (self.hear)(Said::Ended);
                    return;
                }
                Some(Answer::Refuse) => {
                    (self.hear)(Said::Failed(ModelError::Refused));
                    return;
                }
                Some(Answer::DropForGood) => {
                    self.ended = Some(ModelError::Closed);
                    (self.hear)(Said::Failed(ModelError::Dropped));
                    return;
                }
                // Only arrives after a cancel, and a cancelled answer is dropped.
                Some(Answer::PlanAfterCancel { .. }) | None => return,
            }
        }
    }
}

impl Session for FakeSession {
    /// As a real model: only words or the end of speech complete a turn and get an answer; a screen
    /// alone waits for more.
    fn send(&mut self, turn: Turn) -> Result<(), ModelError> {
        self.open()?;
        match turn {
            Turn::Words { words, .. } => {
                self.model.far().received.push(Received::Words(words));
                self.answer();
            }
            Turn::Pause | Turn::SpeechEnds(_) => self.answer(),
            Turn::Screen { .. } | Turn::Picture(_) | Turn::SpeechStarts | Turn::Sound(_) => {}
        }
        Ok(())
    }

    /// A settlement completes a turn: the next answer follows it.
    fn settle(
        &mut self,
        call: CallId,
        outcome: Outcome,
        screen: Option<Screen>,
    ) -> Result<(), ModelError> {
        self.open()?;
        self.model
            .far()
            .received
            .push(Received::Settled(call, outcome, screen));
        self.answer();
        Ok(())
    }

    fn cancel(&mut self) {
        self.model.far().received.push(Received::Cancelled);
    }
}
