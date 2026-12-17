use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use anyhow::Result;
use dove_contract::live::{
    Arguments, CallId, LaneId, Observation, Outcome, ScreenVersion, ToolCall, ToolName,
};
use dove_runtime::board::{Care, Grasp, Grasped, Reflex, Report, Thought, Turn};
use dove_runtime::shell::{Hands, Job, Mind, Thoughts, TurnFailed};
use tokio::sync::{mpsc, watch};

pub fn call(id: &str) -> Result<ToolCall> {
    Ok(ToolCall {
        id: CallId::try_from(id)?,
        tool: ToolName::try_from("press")?,
        arguments: Arguments::try_from("{}")?,
    })
}

/// Knows only "quick", a harmless key press.
#[derive(Debug)]
pub struct Known;

impl Reflex for Known {
    fn grasp(&self, words: &str, _screen: &Observation) -> Option<Grasp> {
        (words == "quick").then_some(())?;
        Some(Grasp {
            what: Grasped::Call {
                tool: ToolName::try_from("key").ok()?,
                arguments: Arguments::try_from("{}").ok()?,
            },
            care: Care::Harmless,
        })
    }
}

/// Thinks for `think` each turn, makes `calls` in the first turn, and is done in the next.
pub struct Planner {
    pub think: Duration,
    pub calls: Vec<ToolCall>,
}

impl Mind for Planner {
    async fn think(&self, job: Job, thoughts: Thoughts) -> Result<(), TurnFailed> {
        tokio::time::sleep(self.think).await;
        if let Turn::Begin { .. } = job.turn {
            for call in &self.calls {
                thoughts
                    .send(Thought::Call(call.clone()))
                    .await
                    .map_err(|_| TurnFailed)?;
            }
        }
        Ok(())
    }
}

/// Takes `act` for each call, then moves the screen one version on. `dropped` tells whether an
/// act was dropped before it ended, and `given` the version of the screen the last act was given.
pub struct Hand {
    pub act: Duration,
    pub screen: Arc<watch::Sender<Arc<Observation>>>,
    pub dropped: Arc<AtomicBool>,
    pub given: Arc<AtomicU64>,
}

impl Hands for Hand {
    async fn act(&self, _lane: LaneId, _call: &ToolCall, screen: Arc<Observation>) -> Outcome {
        self.given.store(screen.version.get(), Ordering::SeqCst);
        let guard = DropFlag(Some(Arc::clone(&self.dropped)));
        tokio::time::sleep(self.act).await;
        let seen = advance(&self.screen);
        guard.disarm();
        Outcome::Done { seen }
    }
}

/// Moves the screen one version on, and gives the new version.
pub fn advance(screen: &watch::Sender<Arc<Observation>>) -> ScreenVersion {
    let mut seen = ScreenVersion::NONE;
    screen.send_modify(|observation| {
        let mut next = Observation::clone(observation);
        next.version = next.version.next();
        seen = next.version;
        *observation = Arc::new(next);
    });
    seen
}

struct DropFlag(Option<Arc<AtomicBool>>);

impl DropFlag {
    fn disarm(mut self) {
        self.0 = None;
    }
}

impl Drop for DropFlag {
    fn drop(&mut self) {
        if let Some(flag) = self.0.take() {
            flag.store(true, Ordering::SeqCst);
        }
    }
}

/// Reads reports until one matches, and gives every report read.
pub async fn until(
    reports: &mut mpsc::Receiver<Report>,
    found: impl Fn(&Report) -> bool,
) -> Vec<Report> {
    let mut read = Vec::new();
    while let Some(report) = reports.recv().await {
        let last = found(&report);
        read.push(report);
        if last {
            break;
        }
    }
    read
}

pub fn paused() -> Result<tokio::runtime::Runtime> {
    Ok(tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .start_paused(true)
        .build()?)
}
