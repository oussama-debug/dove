//! The model is shown the front app only as one look gives it: the app is asked for its page once in
//! a run, the run waits for it on its own wakes, then its menus and window are read.

use anyhow::{Context, Result};
use dove_agent::ports::{CallId, Captured, Effect, ReadError, Said, Seen, Step, Target, Text};
use dove_contract::run::{Role, RunCommand, RunEvent};
use dove_contract::value::App;

use crate::fake::{Rig, World, app, element, rules};

fn quill() -> Result<App> {
    app("com.example.quill", "Quill")
}

fn larch() -> Result<App> {
    app("com.example.larch", "Larch")
}

/// Quill is in front showing a link "Save"; once its page shows, a link "Open" too.
fn desk() -> Result<World> {
    Ok(World {
        installed: vec![quill()?, larch()?],
        front: Some(quill()?),
        seen: Some(Seen {
            elements: vec![element(1, Role::Link, "Save")],
            whole: true,
            lists: Vec::new(),
        }),
        prepared_seen: Some(Seen {
            elements: vec![
                element(1, Role::Link, "Save"),
                element(2, Role::Link, "Open"),
            ],
            whole: true,
            lists: Vec::new(),
        }),
        changes: true,
        ..World::default()
    })
}

fn coming(ms: u64) -> Result<World> {
    Ok(World {
        page_ms: ms,
        ..desk()?
    })
}

fn at(rig: &Rig, start: &str) -> Result<usize> {
    rig.log()
        .iter()
        .position(|line| line.starts_with(start))
        .with_context(|| format!("no “{start}” in {:?}", rig.log()))
}

fn last(rig: &Rig, start: &str) -> Result<usize> {
    rig.log()
        .iter()
        .rposition(|line| line.starts_with(start))
        .with_context(|| format!("no “{start}” in {:?}", rig.log()))
}

fn has(rig: &Rig, start: &str) -> bool {
    rig.log().iter().any(|line| line.starts_with(start))
}

fn count(rig: &Rig, start: &str) -> usize {
    rig.log()
        .iter()
        .filter(|line| line.starts_with(start))
        .count()
}

fn plan(steps: Vec<Step>) -> Said {
    Said::Plan {
        call: CallId::new("c1".to_owned()),
        steps,
    }
}

fn asked(world: World) -> Result<Rig> {
    let mut rig = Rig::thinking(world, rules()?);
    rig.typed("do it")?;
    rig.said(Said::Ready);
    Ok(rig)
}

/// The key is held past a tap with some sound heard.
fn speaking(world: World) -> Result<Rig> {
    let mut rig = Rig::thinking(
        World {
            hears: true,
            ..world
        },
        rules()?,
    );
    rig.command(RunCommand::Speak {});
    rig.captured(Captured::Sound(vec![0; 4]));
    rig.wait(400);
    Ok(rig)
}

#[test]
fn a_typed_request_shows_the_model_the_prepared_app() -> Result<()> {
    let rig = asked(desk()?)?;
    assert!(at(&rig, "prepare com.example.quill")? < at(&rig, "visible")?);
    at(
        &rig,
        "model words do it in com.example.quill: 1 Save, 2 Open",
    )?;
    Ok(())
}

#[test]
fn a_typed_request_waits_for_a_page_still_coming() -> Result<()> {
    let mut rig = asked(coming(600)?)?;
    assert!(!has(&rig, "model words"), "{:?}", rig.log());
    rig.wait(1_000);
    at(
        &rig,
        "model words do it in com.example.quill: 1 Save, 2 Open",
    )?;
    assert!(count(&rig, "prepare") > 1, "{:?}", rig.log());
    Ok(())
}

#[test]
fn a_page_that_never_comes_is_given_up_and_the_list_is_a_part() -> Result<()> {
    let mut rig = asked(coming(60_000)?)?;
    rig.wait(4_000);
    at(
        &rig,
        "model words do it in com.example.quill: 1 Save [part]",
    )?;
    let asks = count(&rig, "prepare");
    assert!((30..=40).contains(&asks), "{asks}");
    Ok(())
}

#[test]
fn a_failed_prepare_sends_the_list_as_part_of_the_screen() -> Result<()> {
    let rig = asked(World {
        prepare_error: Some(ReadError::TimedOut),
        ..desk()?
    })?;
    at(
        &rig,
        "model words do it in com.example.quill: 1 Save [part]",
    )?;
    Ok(())
}

#[test]
fn an_app_that_shows_no_page_adds_no_wait() -> Result<()> {
    let rig = asked(World {
        no_page: true,
        page_ms: 60_000,
        ..desk()?
    })?;
    at(&rig, "model words do it in com.example.quill: 1 Save")?;
    assert_eq!(count(&rig, "prepare"), 1);
    Ok(())
}

#[test]
fn stop_while_a_page_is_coming_ends_the_run_and_asks_no_more() -> Result<()> {
    let mut rig = asked(coming(60_000)?)?;
    rig.wait(500);
    let run = rig
        .events()
        .iter()
        .find_map(|event| {
            if let RunEvent::Started { run } = event {
                Some(*run)
            } else {
                None
            }
        })
        .context("no run")?;
    rig.command(RunCommand::Stop { run });
    let asks = count(&rig, "prepare");
    rig.wait(2_000);
    assert!(
        rig.kinds().contains(&"Stopped".to_owned()),
        "{:?}",
        rig.kinds()
    );
    assert_eq!(count(&rig, "prepare"), asks);
    Ok(())
}

#[test]
fn another_app_brought_to_the_front_while_waiting_is_the_one_looked_at() -> Result<()> {
    let mut rig = asked(coming(60_000)?)?;
    rig.wait(300);
    rig.world().front = Some(larch()?);
    rig.world().page_ms = 0;
    rig.wait(300);
    at(&rig, "visible com.example.larch")?;
    at(&rig, "model words do it in com.example.larch")?;
    Ok(())
}

#[test]
fn a_spoken_request_gets_the_screen_at_once_and_the_prepared_one_at_key_up() -> Result<()> {
    let mut rig = speaking(desk()?)?;
    assert!(at(&rig, "visible")? < at(&rig, "prepare com.example.quill")?);
    assert!(
        !has(&rig, "model screen of 2"),
        "the numbers stay while the key is held: {:?}",
        rig.log()
    );
    rig.command(RunCommand::EndSpeech { keep: true });
    assert!(at(&rig, "model screen of 1")? < at(&rig, "model screen of 2")?);
    assert!(at(&rig, "model screen of 2")? < at(&rig, "model speech ends")?);
    Ok(())
}

#[test]
fn a_spoken_request_whose_app_cannot_be_prepared_gets_the_screen_again_as_a_part() -> Result<()> {
    let mut rig = speaking(World {
        prepare_error: Some(ReadError::TimedOut),
        ..desk()?
    })?;
    rig.command(RunCommand::EndSpeech { keep: true });
    assert_eq!(count(&rig, "model screen of 1"), 2, "{:?}", rig.log());
    Ok(())
}

#[test]
fn a_key_let_go_before_the_page_holds_the_end_of_the_speech_until_its_screen() -> Result<()> {
    let mut rig = speaking(coming(1_500)?)?;
    rig.command(RunCommand::EndSpeech { keep: true });
    assert!(has(&rig, "microphone stop"), "{:?}", rig.log());
    assert!(!has(&rig, "model speech ends"), "{:?}", rig.log());
    rig.wait(2_000);
    assert!(at(&rig, "model screen of 2")? < at(&rig, "model speech ends")?);
    rig.wait(14_000);
    let ended = rig
        .kinds()
        .into_iter()
        .any(|kind| kind == "Failed" || kind == "Finished");
    assert!(
        !ended,
        "the answer deadline starts at the end: {:?}",
        rig.kinds()
    );
    Ok(())
}

#[test]
fn a_key_let_go_after_the_page_ends_the_speech_at_once() -> Result<()> {
    let mut rig = speaking(coming(100)?)?;
    rig.command(RunCommand::EndSpeech { keep: true });
    assert!(at(&rig, "model screen of 2")? < at(&rig, "model speech ends")?);
    Ok(())
}

#[test]
fn an_app_is_prepared_once_in_a_run() -> Result<()> {
    let mut rig = asked(desk()?)?;
    rig.said(plan(vec![Step::Press {
        target: Target::Element(2),
        effect: Effect::Plain,
    }]));
    rig.wait(3_000);
    at(&rig, "settle c1 Done with screen")?;
    assert_eq!(count(&rig, "prepare"), 1, "{:?}", rig.log());
    Ok(())
}

#[test]
fn an_opened_app_is_watched_prepared_and_looked_at_until_its_window_shows() -> Result<()> {
    let mut rig = asked(World {
        window_ms: 600,
        ..desk()?
    })?;
    rig.said(plan(vec![Step::OpenApp {
        name: Text::new("larch".to_owned()),
    }]));
    rig.wait(3_000);
    at(&rig, "watch com.example.larch")?;
    assert!(at(&rig, "prepare com.example.larch")? < last(&rig, "visible com.example.larch")?);
    at(&rig, "settle c1 Done with screen of 2")?;
    Ok(())
}

#[test]
fn a_step_in_a_just_opened_app_waits_for_its_page() -> Result<()> {
    let mut rig = Rig::new(coming(600)?, rules()?);
    rig.typed("open Larch and press Open")?;
    rig.wait(3_000);
    assert!(
        count(&rig, "prepare com.example.larch") > 1,
        "{:?}",
        rig.log()
    );
    at(&rig, "press Open")?;
    Ok(())
}

/// Larch, not yet running, is opened by a plan; its page, with a link "Later" too, then takes
/// `page_ms` to come.
fn opened(world: World, page_ms: u64) -> Result<Rig> {
    let mut rig = asked(world)?;
    {
        let mut world = rig.world();
        world.page_ms = page_ms;
        world.page_asked = None;
        world.seen = Some(Seen {
            elements: vec![element(1, Role::Link, "Save")],
            whole: true,
            lists: Vec::new(),
        });
        world.prepared_seen = Some(Seen {
            elements: vec![
                element(1, Role::Link, "Save"),
                element(2, Role::Link, "Open"),
                element(3, Role::Link, "Later"),
            ],
            whole: true,
            lists: Vec::new(),
        });
    }
    rig.said(plan(vec![Step::OpenApp {
        name: Text::new("larch".to_owned()),
    }]));
    rig.wait(10_000);
    Ok(rig)
}

#[test]
fn a_just_opened_app_slow_to_show_a_window_is_waited_for_longer() -> Result<()> {
    let rig = opened(
        World {
            window_ms: 5_000,
            no_page: true,
            ..desk()?
        },
        0,
    )?;
    at(&rig, "settle c1 Done with screen of 1")?;
    Ok(())
}

#[test]
fn the_page_of_a_just_opened_app_is_given_its_time_once_its_window_shows() -> Result<()> {
    let rig = opened(
        World {
            window_ms: 3_000,
            ..desk()?
        },
        2_000,
    )?;
    at(&rig, "settle c1 Done with screen of 3")?;
    Ok(())
}

#[test]
fn a_step_after_open_in_the_same_plan_waits_for_the_window() -> Result<()> {
    let mut rig = Rig::new(
        World {
            window_ms: 5_000,
            ..desk()?
        },
        rules()?,
    );
    rig.typed("open Larch and press Open")?;
    rig.wait(10_000);
    at(&rig, "press Open")?;
    Ok(())
}

fn run_of(rig: &Rig) -> Result<dove_contract::value::RunId> {
    rig.events()
        .iter()
        .find_map(|event| {
            if let RunEvent::Started { run } = event {
                Some(*run)
            } else {
                None
            }
        })
        .context("no run")
}

#[test]
fn nothing_is_looked_at_while_paused_and_the_wait_keeps_its_time() -> Result<()> {
    let mut rig = asked(coming(60_000)?)?;
    rig.wait(300);
    let run = run_of(&rig)?;
    rig.command(RunCommand::Pause { run });
    rig.world().front = Some(larch()?);
    rig.world().page_ms = 0;
    rig.wait(5_000);
    assert!(!has(&rig, "visible com.example.larch"), "{:?}", rig.log());
    assert!(!has(&rig, "model words"), "{:?}", rig.log());
    rig.world().front = Some(quill()?);
    rig.world().page_ms = 60_000;
    rig.command(RunCommand::Resume { run });
    rig.wait(1_000);
    assert!(
        !has(&rig, "model words"),
        "the wait has time left: {:?}",
        rig.log()
    );
    rig.wait(3_000);
    at(
        &rig,
        "model words do it in com.example.quill: 1 Save [part]",
    )?;
    Ok(())
}

#[test]
fn a_new_press_while_the_end_of_the_speech_waits_starts_over_and_the_old_sends_nothing()
-> Result<()> {
    let mut rig = speaking(coming(1_500)?)?;
    rig.command(RunCommand::EndSpeech { keep: true });
    rig.command(RunCommand::Speak {});
    rig.wait(3_000);
    assert_eq!(count(&rig, "model open"), 2, "{:?}", rig.log());
    assert!(!has(&rig, "model speech ends"), "{:?}", rig.log());
    Ok(())
}
