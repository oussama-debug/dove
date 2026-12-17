//! The engine's own limits, through its public steps.

use std::time::Instant;

use anyhow::Result;
use dove_agent::run::{Effect, Engine, Input, Now, Outcome};
use dove_contract::run::{Failure, Instruction, RunCommand, RunEvent};

use crate::fake::rules;

/// An engine that asks a port again for every answer, as a fault would, ends its run as broken.
#[test]
fn answers_without_end_end_the_run_as_broken() -> Result<()> {
    let mut engine = Engine::new(rules()?, 1);
    let now = Now {
        at: Instant::now(),
        unix_s: 0,
    };
    let instruction = Instruction::try_from("open Jotter".to_owned())?;
    let mut effects = engine.step(Input::Command(RunCommand::Start { instruction }), now);
    let opened = || Outcome::ModelOpen {
        open: None,
        sound: None,
    };
    for _ in 0..100 {
        effects.extend(engine.step(Input::Done(opened()), now));
    }
    assert!(matches!(
        endings(&effects).as_slice(),
        [Effect::Emit(RunEvent::Failed {
            failure: Failure::Unexpected {},
            ..
        })]
    ));
    assert!(engine.step(Input::Done(opened()), now).is_empty());
    Ok(())
}

/// An input from outside starts the count again, so a long run that keeps waking is never cut.
#[test]
fn a_wake_between_answers_starts_the_count_again() -> Result<()> {
    let mut engine = Engine::new(rules()?, 1);
    let now = Now {
        at: Instant::now(),
        unix_s: 0,
    };
    let instruction = Instruction::try_from("open Jotter".to_owned())?;
    let mut effects = engine.step(Input::Command(RunCommand::Start { instruction }), now);
    let opened = || Outcome::ModelOpen {
        open: None,
        sound: None,
    };
    for _ in 0..30 {
        effects.extend(engine.step(Input::Done(opened()), now));
    }
    effects.extend(engine.step(Input::Tick, now));
    for _ in 0..30 {
        effects.extend(engine.step(Input::Done(opened()), now));
    }
    assert!(endings(&effects).is_empty());
    Ok(())
}

fn endings(effects: &[Effect]) -> Vec<&Effect> {
    effects
        .iter()
        .filter(|effect| {
            matches!(
                effect,
                Effect::Emit(
                    RunEvent::Failed { .. } | RunEvent::Finished { .. } | RunEvent::Stopped { .. }
                )
            )
        })
        .collect()
}
