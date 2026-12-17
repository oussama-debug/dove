use std::future::Future;
use std::sync::Arc;

use dove_contract::live::{LaneId, Observation, Outcome, RequestId, ToolCall};
use tokio::sync::mpsc;

use crate::board::{Input, Thought, Turn};

/// Plans a request turn by turn. A provider adapter keeps the conversation of each lane and request.
pub trait Mind: Send + Sync + 'static {
    /// Thinks about one turn, sending each tool call the moment its arguments are complete.
    /// The future is dropped when the lane stops, so it must hold nothing that a drop leaves broken.
    fn think(
        &self,
        job: Job,
        thoughts: Thoughts,
    ) -> impl Future<Output = Result<(), TurnFailed>> + Send;
}

/// Carries out one tool call on the screen the planner saw.
pub trait Hands: Send + Sync + 'static {
    /// Says how far the call got. The future is dropped when the lane stops, and given up on after
    /// the ceiling in `Settings`, which counts as `Outcome::Unanswered`.
    fn act(
        &self,
        lane: LaneId,
        call: &ToolCall,
        screen: Arc<Observation>,
    ) -> impl Future<Output = Outcome> + Send;
}

#[derive(Debug)]
pub struct Job {
    pub lane: LaneId,
    pub request: RequestId,
    pub turn: Turn,
    pub screen: Arc<Observation>,
}

/// Where a planner sends its thoughts for one turn.
#[derive(Debug)]
pub struct Thoughts {
    pub(crate) lane: LaneId,
    pub(crate) request: RequestId,
    pub(crate) inbox: mpsc::Sender<Input>,
}

impl Thoughts {
    /// # Errors
    /// `Closed` once the runtime has stopped; the planner should stop too.
    pub async fn send(&self, thought: Thought) -> Result<(), Closed> {
        self.inbox
            .send(Input::Thought {
                lane: self.lane,
                request: self.request,
                thought,
            })
            .await
            .map_err(|_| Closed)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("the planner could not finish its turn")]
pub struct TurnFailed;

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("the runtime has stopped")]
pub struct Closed;
