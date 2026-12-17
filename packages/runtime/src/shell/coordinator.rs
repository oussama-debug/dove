use std::collections::VecDeque;
use std::future::{Future, poll_fn};
use std::pin::pin;
use std::sync::Arc;
use std::task::Poll;
use std::time::{Duration, Instant};

use dove_contract::live::{
    LANES, LaneId, Observation, Outcome, RequestId, ScreenVersion, ToolCall,
};
use dove_contract::run::Instruction;
use tokio::sync::mpsc::error::TrySendError;
use tokio::sync::{mpsc, watch};
use tokio::task::AbortHandle;
use tokio_util::sync::CancellationToken;

use crate::board::{Desk, Effect, Input, MOST_QUEUED, Reflex, Report, Turn};
use crate::clock::Mark;
use crate::shell::{Closed, Hands, Job, Mind, Thoughts};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    /// An act with no answer by then counts as sent and unanswered.
    pub act_ceiling: Duration,
    /// How long after an act the screen is watched for what it did.
    pub observe_within: Duration,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            act_ceiling: Duration::from_secs(10),
            observe_within: Duration::from_millis(500),
        }
    }
}

const INBOX: usize = 256;
const REPORTS: usize = 1024;
/// Reports that may not be lost and found the channel full, kept until the reader makes room. Past
/// this many the coordinator stops taking inputs until it does, so it never holds more.
const MOST_HELD: usize = 4 * (LANES + MOST_QUEUED + 1);

/// What the person's surfaces use to reach the runtime. The runtime ends once every handle is gone
/// and the work still running has come back; a request left then ends as stopped.
#[derive(Clone, Debug)]
pub struct Handle {
    inbox: mpsc::Sender<Input>,
    screen: watch::Receiver<Arc<Observation>>,
}

impl Handle {
    /// # Errors
    /// `Closed` once the runtime has stopped.
    pub async fn ask(&self, words: Instruction, at: Instant) -> Result<(), Closed> {
        self.send(Input::Ask { words, at }).await
    }

    /// Words the person is still saying, unchanged since `stable`. A command the reflex knows runs
    /// once they stay so for long enough; anything else waits for the final words.
    ///
    /// # Errors
    /// `Closed` once the runtime has stopped.
    pub async fn heard(&self, words: Instruction, stable: Instant) -> Result<(), Closed> {
        let screen = Arc::clone(&*self.screen.borrow());
        self.send(Input::Heard {
            words,
            stable,
            screen,
        })
        .await
    }

    /// Stops one request, running or waiting; one that already ended is left as it was.
    ///
    /// # Errors
    /// `Closed` once the runtime has stopped.
    pub async fn stop(&self, request: RequestId, at: Instant) -> Result<(), Closed> {
        self.send(Input::Stop { request, at }).await
    }

    /// # Errors
    /// `Closed` once the runtime has stopped.
    pub async fn stop_all(&self, at: Instant) -> Result<(), Closed> {
        self.send(Input::StopAll { at }).await
    }

    async fn send(&self, input: Input) -> Result<(), Closed> {
        self.inbox.send(input).await.map_err(|_| Closed)
    }
}

/// The one task that owns the desk. It never waits on a planner or the hands: their work runs in
/// tasks of its own and comes back through the inbox.
#[derive(Debug)]
pub struct Coordinator<M, H> {
    desk: Desk,
    inbox: mpsc::Receiver<Input>,
    back: mpsc::WeakSender<Input>,
    reports: mpsc::Sender<Report>,
    held: VecDeque<Report>,
    dropped: u64,
    cancels: Vec<CancellationToken>,
    /// The screen each lane's planner last thought about, which its calls are carried out on.
    planned_on: Vec<Arc<Observation>>,
    mind: Arc<M>,
    hands: Arc<H>,
    screen: watch::Receiver<Arc<Observation>>,
    settings: Settings,
}

/// Builds the runtime. Spawn `Coordinator::run` on a Tokio runtime, and read the reports.
pub fn start<M: Mind, H: Hands>(
    mind: M,
    hands: H,
    screen: watch::Receiver<Arc<Observation>>,
    settings: Settings,
) -> (Handle, mpsc::Receiver<Report>, Coordinator<M, H>) {
    let (inbox_sender, inbox) = mpsc::channel(INBOX);
    let (reports, read) = mpsc::channel(REPORTS);
    let back = inbox_sender.downgrade();
    let handle = Handle {
        inbox: inbox_sender,
        screen: screen.clone(),
    };
    let coordinator = Coordinator {
        desk: Desk::default(),
        inbox,
        back,
        reports,
        held: VecDeque::new(),
        dropped: 0,
        cancels: LaneId::all().map(|_| CancellationToken::new()).collect(),
        planned_on: LaneId::all()
            .map(|_| Arc::new(Observation::empty()))
            .collect(),
        mind: Arc::new(mind),
        hands: Arc::new(hands),
        screen,
        settings,
    };
    (handle, read, coordinator)
}

impl<M: Mind, H: Hands> Coordinator<M, H> {
    /// Acts on the commands the reflex knows before the person's words are final.
    #[must_use]
    pub fn with_reflex(mut self, reflex: Arc<dyn Reflex>) -> Self {
        self.desk = Desk::with_reflex(reflex);
        self
    }

    pub async fn run(mut self) {
        let mut effects = Vec::new();
        while let Some(input) = self.next().await {
            self.desk.step(input, now(), &mut effects);
            for effect in effects.drain(..) {
                self.apply(effect);
            }
        }
        self.desk.close(&mut effects);
        for effect in effects.drain(..) {
            self.apply(effect);
        }
        for token in &self.cancels {
            token.cancel();
        }
        let lost = (self.dropped > 0).then_some(Report::Dropped {
            count: self.dropped,
        });
        for report in self.held.drain(..).chain(lost) {
            if self.reports.send(report).await.is_err() {
                return;
            }
        }
    }

    /// The next input. While reports are held, each is sent as soon as the reader makes room.
    async fn next(&mut self) -> Option<Input> {
        loop {
            if self.held.is_empty() {
                return self.inbox.recv().await;
            }
            let open = self.held.len() < MOST_HELD;
            let inbox = &mut self.inbox;
            let mut room = pin!(self.reports.reserve());
            let woke = poll_fn(|context| {
                if let Poll::Ready(room) = room.as_mut().poll(context) {
                    return Poll::Ready(Woke::Room(room.ok()));
                }
                if open {
                    inbox.poll_recv(context).map(Woke::Input)
                } else {
                    Poll::Pending
                }
            })
            .await;
            match woke {
                Woke::Input(input) => return input,
                Woke::Room(Some(permit)) => {
                    if let Some(report) = self.held.pop_front() {
                        permit.send(report);
                    }
                }
                Woke::Room(None) => self.held.clear(),
            }
        }
    }

    fn apply(&mut self, effect: Effect) {
        match effect {
            Effect::Think {
                lane,
                request,
                turn,
            } => self.think(lane, request, turn),
            Effect::Act {
                lane,
                request,
                call,
            } => {
                self.report(Report::Marked {
                    request,
                    mark: Mark::ActSent,
                    at: now(),
                });
                self.act(lane, request, call);
            }
            Effect::Mark { request, mark } => self.report(Report::Marked {
                request,
                mark,
                at: now(),
            }),
            Effect::Seen { lane, screen } => {
                if let Some(planned_on) = self.planned_on.get_mut(lane.index()) {
                    *planned_on = screen;
                }
            }
            Effect::Wake { at } => self.wake(at),
            Effect::Cancel { lane } => {
                if let Some(token) = self.cancels.get_mut(lane.index()) {
                    std::mem::take(token).cancel();
                }
            }
            Effect::Report(report) => self.report(report),
        }
    }

    fn think(&mut self, lane: LaneId, request: RequestId, turn: Turn) {
        let (Some(inbox), Some(token)) = (self.back.upgrade(), self.token(lane)) else {
            return;
        };
        let screen = Arc::clone(&*self.screen.borrow());
        if let Some(planned_on) = self.planned_on.get_mut(lane.index()) {
            *planned_on = Arc::clone(&screen);
        }
        let mind = Arc::clone(&self.mind);
        let job = Job {
            lane,
            request,
            turn,
            screen,
        };
        let thoughts = Thoughts {
            lane,
            request,
            inbox: inbox.clone(),
        };
        tokio::spawn(async move {
            let thinking = guarded(async move { mind.think(job, thoughts).await });
            let Some(ended) = token.run_until_cancelled(thinking).await else {
                return;
            };
            let input = Input::TurnEnded {
                lane,
                request,
                failed: ended.is_none_or(|ended| ended.is_err()),
            };
            post(&inbox, input).await;
        });
    }

    fn act(&self, lane: LaneId, request: RequestId, call: ToolCall) {
        let (Some(inbox), Some(token)) = (self.back.upgrade(), self.token(lane)) else {
            return;
        };
        let Some(seen_before) = self.planned_on.get(lane.index()).map(Arc::clone) else {
            return;
        };
        let hands = Arc::clone(&self.hands);
        let mut screen = self.screen.clone();
        let settings = self.settings;
        let id = call.id.clone();
        tokio::spawn(async move {
            let acting = guarded(async move { hands.act(lane, &call, seen_before).await });
            let acting = tokio::time::timeout(settings.act_ceiling, acting);
            let Some(answer) = token.run_until_cancelled(acting).await else {
                return;
            };
            let outcome = answer.ok().flatten().unwrap_or(Outcome::Unanswered);
            let observed = match outcome {
                Outcome::Done { seen } => observe(&mut screen, seen, settings.observe_within).await,
                Outcome::Refused(_)
                | Outcome::NotSent(_)
                | Outcome::Unanswered
                | Outcome::Invalid
                | Outcome::Cancelled => None,
            };
            let input = Input::Acted {
                lane,
                request,
                call: id,
                outcome,
                observed,
            };
            post(&inbox, input).await;
        });
    }

    fn wake(&self, at: Instant) {
        let Some(inbox) = self.back.upgrade() else {
            return;
        };
        tokio::spawn(async move {
            tokio::time::sleep_until(tokio::time::Instant::from_std(at)).await;
            post(&inbox, Input::Wake).await;
        });
    }

    fn token(&self, lane: LaneId) -> Option<CancellationToken> {
        self.cancels.get(lane.index()).cloned()
    }

    /// Never waits. When the channel is full, a report that may be lost is counted and the loss
    /// told once there is room; any other is held and sent in order before anything newer.
    fn report(&mut self, report: Report) {
        while let Some(held) = self.held.pop_front() {
            if let Err(full) = self.reports.try_send(held) {
                self.held.push_front(full.into_inner());
                break;
            }
        }
        if self.held.is_empty() && self.dropped > 0 {
            let count = self.dropped;
            if self.reports.try_send(Report::Dropped { count }).is_ok() {
                self.dropped = 0;
            }
        }
        let report = if self.held.is_empty() {
            match self.reports.try_send(report) {
                Ok(()) | Err(TrySendError::Closed(_)) => return,
                Err(TrySendError::Full(report)) => report,
            }
        } else {
            report
        };
        if report.may_drop() {
            self.dropped = self.dropped.saturating_add(1);
        } else {
            self.held.push_back(report);
        }
    }
}

enum Woke<'a> {
    Input(Option<Input>),
    Room(Option<mpsc::Permit<'a, Report>>),
}

/// Runs `work` as a task of its own, so a panic in it comes back as `None` rather than ending the
/// task that waits; dropping the wait stops the work.
async fn guarded<T: Send + 'static>(work: impl Future<Output = T> + Send + 'static) -> Option<T> {
    let task = tokio::spawn(work);
    let _stop = AbortOnDrop(task.abort_handle());
    task.await.ok()
}

struct AbortOnDrop(AbortHandle);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// When the screen first reached `seen`, if it did within `within`.
async fn observe(
    screen: &mut watch::Receiver<Arc<Observation>>,
    seen: ScreenVersion,
    within: Duration,
) -> Option<Instant> {
    let reached = screen.wait_for(|observation| observation.version >= seen);
    match tokio::time::timeout(within, reached).await {
        Ok(Ok(_)) => Some(now()),
        Ok(Err(_)) | Err(_) => None,
    }
}

/// A send that fails only when the coordinator has ended, and then nobody waits for the answer.
async fn post(inbox: &mpsc::Sender<Input>, input: Input) {
    let _ = inbox.send(input).await;
}

fn now() -> Instant {
    tokio::time::Instant::now().into_std()
}
