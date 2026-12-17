//! What one lane's conversation does next, with no socket and no clock of its own: the planner turns
//! each turn into acts, and each thing heard into more.

use std::sync::Arc;
use std::time::{Duration, Instant};

use dove_agent::ports::Dollars;
use dove_contract::live::{Frame, NotSent, Observation, Outcome};
use dove_runtime::board::{Thought, Turn};
use dove_runtime::shell::Job;

use crate::openai::protocol::fault::{Fault, Kind, Operation, Retry, Trouble, classify};
use crate::openai::protocol::price::cost;
use crate::openai::protocol::stream::{Ended, Fold, Step};
use crate::openai::protocol::turn::{Previous, request};
use crate::openai::protocol::wire::{Event, Settings, read};

/// A new request opens a new connection past this age, before the provider's 60-minute limit.
pub const REOPEN_AFTER: Duration = Duration::from_secs(55 * 60);
/// Responses in a row that hold only calls our parsers refused, each answered at once as invalid.
pub const MOST_REFUSED: u8 = 3;
/// A request the server turned away before it started is sent again at most this many times.
pub const MOST_RETRIES: u8 = 2;
/// The pause before the first retry; each later one doubles it, and a `Retry-After` lengthens it.
pub const FIRST_PAUSE: Duration = Duration::from_millis(500);
/// A turn never waits longer than this to try again; a server that asks for more fails the turn.
pub const MOST_PAUSE: Duration = Duration::from_secs(10);

#[derive(Debug, PartialEq, Eq)]
pub enum Act {
    /// Drop the connection, if there is one, and open a new one.
    Reconnect,
    Send(Arc<str>),
    /// Pause before trying again; a dropped turn stops here.
    Wait(Duration),
    Think(Thought),
    Spent(Dollars),
    Done,
    /// The turn failed; `None` when no request could be built.
    Failed(Option<Fault>),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    /// No usable connection: the next turn opens one, with no previous response.
    #[default]
    Closed,
    Idle,
    /// A request was sent and its response is not over.
    Waiting,
}

#[derive(Debug, Default)]
pub struct Lane {
    phase: Phase,
    opened: Option<Instant>,
    previous: Option<Previous>,
    fold: Fold,
    refused: u8,
    screen: Option<Arc<Observation>>,
    /// The request under way, kept only when it does not go on from a response, so sending it again
    /// asks the same thing.
    resend: Option<Arc<str>>,
    /// The server began the response, so it is never sent again.
    started: bool,
    retries: u8,
}

impl Lane {
    pub const fn phase(&self) -> Phase {
        self.phase
    }

    pub const fn previous(&self) -> Option<&Previous> {
        self.previous.as_ref()
    }

    /// A picture goes with the words of a request, and with results only when one surprised.
    pub fn wants_picture(turn: &Turn) -> bool {
        match turn {
            Turn::Begin { .. } => true,
            Turn::Results { outcomes } => outcomes.iter().any(|(_, outcome)| {
                matches!(
                    outcome,
                    Outcome::NotSent(NotSent::Changed | NotSent::Gone) | Outcome::Unanswered
                )
            }),
        }
    }

    pub fn start(
        &mut self,
        settings: &Settings,
        job: &Job,
        picture: Option<&Frame>,
        now: Instant,
    ) -> Vec<Act> {
        let begins = matches!(job.turn, Turn::Begin { .. });
        if begins {
            self.previous = None;
        }
        self.refused = 0;
        self.retries = 0;
        self.fold = Fold::default();
        self.screen = Some(Arc::clone(&job.screen));
        let old = self
            .opened
            .is_some_and(|opened| now.saturating_duration_since(opened) >= REOPEN_AFTER);
        let reconnect = self.phase == Phase::Closed || (begins && old);
        if reconnect {
            self.close();
        }
        let ask = self.ask(settings, &job.turn, &job.screen, picture);
        if reconnect && matches!(ask, Act::Send(_)) {
            vec![Act::Reconnect, ask]
        } else {
            vec![ask]
        }
    }

    /// The connection a `Reconnect` asked for is open.
    pub fn connected(&mut self, now: Instant) {
        self.opened = Some(now);
        if self.phase == Phase::Closed {
            self.phase = Phase::Idle;
        }
    }

    pub fn heard(&mut self, settings: &Settings, text: &str) -> Vec<Act> {
        if self.phase != Phase::Waiting {
            return Vec::new();
        }
        let Ok(event) = read(text) else {
            return self.broken(Trouble::Garbled, Operation::Create);
        };
        self.started |= !matches!(event, Event::Error(_));
        match self.fold.take(event) {
            None | Some(Step::Refused(_)) => Vec::new(),
            Some(Step::Think(thought)) => vec![Act::Think(thought)],
            Some(Step::Ended(ended)) => self.ended(settings, ended),
            Some(Step::Failed { fault, usage }) => {
                let spent = usage.map(|usage| Act::Spent(cost(&usage, None)));
                spent.into_iter().chain(self.failed(fault)).collect()
            }
        }
    }

    /// The connection ended between turns.
    pub fn lost(&mut self) {
        self.close();
    }

    /// The connection is gone; what was under way on it is lost.
    pub fn broken(&mut self, trouble: Trouble, operation: Operation) -> Vec<Act> {
        self.close();
        self.retry_or_fail(classify(trouble, operation))
    }

    fn ended(&mut self, settings: &Settings, ended: Ended) -> Vec<Act> {
        let mut acts: Vec<Act> = ended
            .usage
            .map(|usage| Act::Spent(cost(&usage, ended.served.as_ref())))
            .into_iter()
            .collect();
        let calls = &ended.previous.calls;
        let only_refused = !calls.is_empty() && calls.iter().all(|asked| asked.flaw.is_some());
        self.previous = Some(ended.previous);
        if !only_refused {
            self.refused = 0;
            self.phase = Phase::Idle;
            acts.push(Act::Done);
        } else if self.refused >= MOST_REFUSED {
            self.previous = None;
            self.phase = Phase::Idle;
            acts.push(Act::Failed(None));
        } else {
            self.refused = self.refused.saturating_add(1);
            let screen = self
                .screen
                .as_ref()
                .map_or_else(|| Arc::new(Observation::empty()), Arc::clone);
            let answers = Turn::Results {
                outcomes: Vec::new(),
            };
            acts.push(self.ask(settings, &answers, &screen, None));
        }
        acts
    }

    /// A failed continuation drops the response it went on from, on the provider's side too.
    fn failed(&mut self, fault: Fault) -> Vec<Act> {
        self.previous = None;
        if fault.kind == Kind::Expired {
            self.close();
        } else {
            self.phase = Phase::Idle;
        }
        self.retry_or_fail(fault)
    }

    /// Sends the request again after a pause when the fault is temporary, the request asked afresh,
    /// and the server had not begun its response.
    fn retry_or_fail(&mut self, fault: Fault) -> Vec<Act> {
        let retryable = fault.retry == Retry::Temporary && !self.started;
        let Some(text) = self.resend.as_ref().filter(|_| retryable).map(Arc::clone) else {
            return vec![Act::Failed(Some(fault))];
        };
        if self.retries >= MOST_RETRIES {
            return vec![Act::Failed(Some(fault.exhausted()))];
        }
        let backoff = FIRST_PAUSE.saturating_mul(1_u32 << self.retries);
        let pause = fault
            .retry_after
            .map_or(backoff, |after| after.max(backoff));
        if pause > MOST_PAUSE {
            return vec![Act::Failed(Some(fault))];
        }
        self.retries = self.retries.saturating_add(1);
        let reconnect = self.phase == Phase::Closed;
        self.phase = Phase::Waiting;
        self.fold = Fold::default();
        let mut acts = vec![Act::Wait(pause)];
        if reconnect {
            acts.push(Act::Reconnect);
        }
        acts.push(Act::Send(text));
        acts
    }

    fn ask(
        &mut self,
        settings: &Settings,
        turn: &Turn,
        screen: &Observation,
        picture: Option<&Frame>,
    ) -> Act {
        self.resend = None;
        let text = request(settings, turn, screen, picture, self.previous.as_ref())
            .ok()
            .and_then(|create| create.to_text().ok());
        match text {
            Some(text) => {
                let text = Arc::<str>::from(text);
                self.resend = self.previous.is_none().then(|| Arc::clone(&text));
                self.started = false;
                self.phase = Phase::Waiting;
                self.fold = Fold::default();
                Act::Send(text)
            }
            None => Act::Failed(None),
        }
    }

    fn close(&mut self) {
        self.phase = Phase::Closed;
        self.opened = None;
        self.previous = None;
    }
}
