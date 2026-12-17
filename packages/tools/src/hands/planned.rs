use std::sync::Arc;

use dove_contract::live::{LaneId, Observation, Outcome, ToolCall};
use dove_runtime::shell::Hands;

use crate::hands::Executor;
use crate::registry::Tools;

/// Hands that plan each call through its tool, then give the action to the system's executor.
#[derive(Debug)]
pub struct PlannedHands<E> {
    tools: Arc<Tools>,
    executor: E,
}

impl<E: Executor> PlannedHands<E> {
    pub const fn new(tools: Arc<Tools>, executor: E) -> Self {
        Self { tools, executor }
    }
}

impl<E: Executor> Hands for PlannedHands<E> {
    async fn act(&self, lane: LaneId, call: &ToolCall, screen: Arc<Observation>) -> Outcome {
        match self.tools.plan(call, &screen) {
            Ok(act) => self.executor.run(lane, &act).await,
            Err(outcome) => outcome,
        }
    }
}
