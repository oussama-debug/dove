use std::future::Future;

use dove_contract::live::{Act, LaneId, Outcome};

/// Carries out a planned action on the system. Before acting it checks that what the action names
/// is still what was read at `act.seen`; a changed screen gives `NotSent`, never a wrong action.
pub trait Executor: Send + Sync + 'static {
    fn run(&self, lane: LaneId, act: &Act) -> impl Future<Output = Outcome> + Send;
}
