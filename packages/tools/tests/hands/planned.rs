use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use anyhow::{Result, ensure};
use dove_contract::live::{Act, LaneId, NotSent, Outcome, Refusal};
use dove_runtime::shell::Hands;
use dove_tools::hands::{Executor, PlannedHands};
use dove_tools::registry::Tools;

use crate::support::{PASSWORD, call, screen};

/// Keeps every action it is given and says it was done.
#[derive(Default)]
struct Kept {
    acts: Arc<Mutex<Vec<Act>>>,
    runs: Arc<AtomicUsize>,
}

impl Executor for Kept {
    async fn run(&self, _lane: LaneId, act: &Act) -> Outcome {
        self.runs.fetch_add(1, Ordering::SeqCst);
        self.acts
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(act.clone());
        Outcome::Done {
            seen: act.seen.next(),
        }
    }
}

fn block_on<F: std::future::Future>(future: F) -> Result<F::Output> {
    Ok(tokio::runtime::Builder::new_current_thread()
        .build()?
        .block_on(future))
}

#[test]
fn a_planned_call_reaches_the_executor() -> Result<()> {
    let executor = Kept::default();
    let acts = Arc::clone(&executor.acts);
    let hands = PlannedHands::new(Arc::new(Tools::built_in()), executor);
    let screen = Arc::new(screen()?);
    let outcome = block_on(hands.act(
        LaneId::FRONT,
        &call("press", r#"{"element":1}"#)?,
        Arc::clone(&screen),
    ))?;
    ensure!(
        outcome
            == Outcome::Done {
                seen: screen.version.next()
            }
    );
    ensure!(acts.lock().unwrap_or_else(PoisonError::into_inner).len() == 1);
    Ok(())
}

#[test]
fn a_call_that_cannot_be_planned_never_reaches_the_executor() -> Result<()> {
    let executor = Kept::default();
    let runs = Arc::clone(&executor.runs);
    let hands = PlannedHands::new(Arc::new(Tools::built_in()), executor);
    let screen = Arc::new(screen()?);
    let secret = format!(r#"{{"element":{PASSWORD},"text":"hunter2"}}"#);
    let cases = [
        (call("write", &secret)?, Outcome::Refused(Refusal::Secret)),
        (
            call("press", r#"{"element":404}"#)?,
            Outcome::NotSent(NotSent::Gone),
        ),
        (call("press", r#"{"button":1}"#)?, Outcome::Invalid),
    ];
    for (tool_call, expected) in cases {
        let outcome = block_on(hands.act(LaneId::FRONT, &tool_call, Arc::clone(&screen)))?;
        ensure!(outcome == expected, "{outcome:?}");
    }
    ensure!(runs.load(Ordering::SeqCst) == 0);
    Ok(())
}
