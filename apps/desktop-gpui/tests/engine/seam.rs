use anyhow::{Context, Result, bail};
use dove_contract::run::{Failure, Instruction, RunCommand, RunEvent};
use dove_contract::value::RunId;
use dove_desktop_gpui::engine::{Doing, Engine, Off, Refused, Shown, Told, seam};

#[test]
fn with_no_planner_key_every_command_is_refused_as_needing_one() -> Result<()> {
    let engine = Engine::Off(Off::NeedsKey);
    let instruction = Instruction::try_from("open the report".to_owned()).context("words")?;
    let refused = engine.send(RunCommand::Start { instruction });
    let Err(refused) = refused else {
        bail!("taken with no key");
    };
    assert!(matches!(refused, Refused::Off(Off::NeedsKey)));
    assert_eq!(
        refused.to_string(),
        "a planner key is needed before dove can act"
    );
    Ok(())
}

#[test]
fn the_island_hears_each_thing_told_in_order_with_what_dove_is_doing() -> Result<()> {
    let run = RunId::new(uuid::Uuid::nil());
    let (mut teller, mut shown) = seam();
    teller.tell(Told::Run(Box::new(RunEvent::Started { run })));
    teller.tell(Told::Run(Box::new(RunEvent::Listening { run })));
    teller.tell(Told::Run(Box::new(RunEvent::Failed {
        run,
        failure: Failure::Unexpected {},
    })));
    teller.tell(Told::Ended);
    let mut heard = Vec::new();
    while let Ok(Shown { told, doing }) = shown.try_recv() {
        heard.push((told, doing));
    }
    let [
        (Told::Run(started), Doing::Working),
        (Told::Run(listening), Doing::Listening),
        (Told::Run(failed), Doing::Ready),
        (Told::Ended, Doing::Ready),
    ] = heard.as_slice()
    else {
        bail!("unexpected: {heard:?}");
    };
    assert_eq!(**started, RunEvent::Started { run });
    assert_eq!(**listening, RunEvent::Listening { run });
    assert!(matches!(**failed, RunEvent::Failed { .. }));
    Ok(())
}
