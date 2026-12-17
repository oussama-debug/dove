//! Every port error, and what must follow it: in a run with a model, and in one without.

use anyhow::Result;
use dove_agent::ports::{
    ActError, AppError, CallId, Effect, Entry, ReadError, Said, Seen, Step, Target, Text,
};
use dove_contract::app::Permission;
use dove_contract::run::{Role, RunCommand, RunEvent};

use crate::fake::{Rig, World, app, element, rules};

/// What must follow: back to the model with this reason, sent and not seen, or the end in these words.
#[derive(Debug)]
enum Then {
    Back(&'static str, &'static str),
    Unseen,
    End(&'static str),
}

const NOT_ALLOWED: Then = Then::End("PermissionMissing");
const NEVER: Then = Then::End("never touches this app");

const fn after_act(error: ActError) -> Then {
    match error {
        ActError::NotAllowed(_) => NOT_ALLOWED,
        ActError::Refused => NEVER,
        ActError::Ambiguous => Then::Back("Unclear", "More than one thing matches"),
        ActError::Gone | ActError::Changed => Then::Back("Changed", "It changed before"),
        ActError::NotPressable => Then::Back("NotAllowed", "That cannot be pressed"),
        ActError::TimedOut => Then::Back("Changed", "did not answer in time"),
        ActError::Unanswered => Then::Unseen,
    }
}

const fn after_read(error: ReadError) -> Then {
    match error {
        ReadError::NotAllowed(_) => NOT_ALLOWED,
        ReadError::Refused => NEVER,
        ReadError::TimedOut => Then::Back("Changed", "did not answer in time"),
        ReadError::Gone => Then::Back("Changed", "The app or window is gone"),
    }
}

const fn after_open(error: AppError) -> Then {
    match error {
        AppError::Gone => Then::Back("NoSuchApp", "no longer installed"),
        AppError::Refused => Then::Back("NotAllowed", "could not be opened"),
    }
}

/// Atlas is installed; Jotter is in front showing a link "Save".
fn desk() -> Result<World> {
    let jotter = app("com.example.jotter", "Jotter")?;
    Ok(World {
        installed: vec![app("com.example.atlas", "Atlas")?, jotter.clone()],
        front: Some(jotter),
        seen: Some(Seen {
            elements: vec![element(1, Role::Link, "Save")],
            whole: true,
            lists: Vec::new(),
        }),
        changes: true,
        ..World::default()
    })
}

fn ending(rig: &Rig) -> String {
    rig.events()
        .last()
        .map(crate::fake::as_text)
        .unwrap_or_default()
}

fn with_model(world: World, step: Step) -> Result<Rig> {
    let mut rig = Rig::thinking(world, rules()?);
    rig.typed("do it")?;
    rig.said(Said::Ready);
    rig.said(Said::Plan {
        call: CallId::new("c1".to_owned()),
        steps: vec![step],
    });
    rig.wait(2_100);
    Ok(rig)
}

fn without_model(world: World, words: &str) -> Result<Rig> {
    let mut rig = Rig::new(world, rules()?);
    rig.command(RunCommand::Start {
        instruction: words.to_owned().try_into()?,
    });
    rig.wait(2_100);
    Ok(rig)
}

fn check(case: &str, then: &Then, model: &Rig, alone: &Rig) {
    let settled = |why: &str| {
        let line = format!("settle c1 Failed {{ at: 0, why: {why} }} with screen");
        model.log().iter().any(|logged| logged.starts_with(&line))
    };
    let (model_ok, words) = match then {
        Then::Back(why, words) => (
            settled(why) && !ending(model).starts_with("Finished"),
            words,
        ),
        Then::Unseen => (
            settled("Unanswered") && !ending(model).starts_with("Finished"),
            &"NotSeen",
        ),
        Then::End(words) => (ending(model).contains(words), words),
    };
    assert!(
        model_ok,
        "{case} with a model, {then:?}: {:?} {}",
        model.log(),
        ending(model)
    );
    assert!(
        ending(alone).contains(words),
        "{case} alone, {then:?}: {}",
        ending(alone)
    );
}

fn press_save() -> Step {
    Step::Press {
        target: Target::Element(1),
        effect: Effect::Plain,
    }
}

/// The same failing world, once with a model planning `step` and once typed as `words`.
fn both(world: impl Fn() -> Result<World>, step: Step, words: &str) -> Result<(Rig, Rig)> {
    Ok((with_model(world()?, step)?, without_model(world()?, words)?))
}

/// A read before acting: the focused field with a model, the window without one.
fn read_errors() -> Result<()> {
    let permission = Permission::Accessibility;
    for error in [
        ReadError::NotAllowed(permission),
        ReadError::Refused,
        ReadError::TimedOut,
        ReadError::Gone,
    ] {
        let model = with_model(
            World {
                focused_error: Some(error),
                ..desk()?
            },
            type_here(),
        )?;
        let alone = without_model(
            World {
                read_fails_at: Some((1, error)),
                ..desk()?
            },
            "press Save",
        )?;
        check(&format!("{error:?}"), &after_read(error), &model, &alone);
    }
    Ok(())
}

#[test]
fn every_port_error_goes_back_is_unseen_or_ends_as_decided() -> Result<()> {
    let permission = Permission::Accessibility;
    for error in [
        ActError::NotAllowed(permission),
        ActError::Refused,
        ActError::Ambiguous,
        ActError::Gone,
        ActError::Changed,
        ActError::NotPressable,
        ActError::TimedOut,
        ActError::Unanswered,
    ] {
        let world = || -> Result<World> {
            Ok(World {
                press_error: Some(error),
                ..desk()?
            })
        };
        let (model, alone) = both(world, press_save(), "press Save")?;
        check(&format!("{error:?}"), &after_act(error), &model, &alone);
    }
    read_errors()?;
    for error in [AppError::Gone, AppError::Refused] {
        let world = || -> Result<World> {
            Ok(World {
                open_error: Some(error),
                ..desk()?
            })
        };
        let open = Step::OpenApp {
            name: Text::new("atlas".to_owned()),
        };
        let (model, alone) = both(world, open, "open Atlas")?;
        check(&format!("{error:?}"), &after_open(error), &model, &alone);
    }
    Ok(())
}

/// Typing into the focused field reads it first; a picked press reads nothing before it.
fn type_here() -> Step {
    Step::Type {
        target: Entry::Focused,
        words: Text::new("hello".to_owned()),
    }
}

fn two_presses() -> Vec<Step> {
    vec![press_save(), press_save()]
}

fn plan_of(steps: Vec<Step>) -> Said {
    Said::Plan {
        call: CallId::new("c1".to_owned()),
        steps,
    }
}

fn thinking(world: World) -> Result<Rig> {
    let mut rig = Rig::thinking(world, rules()?);
    rig.typed("do it")?;
    rig.said(Said::Ready);
    Ok(rig)
}

fn went_back(rig: &Rig, at: usize, why: &str) -> bool {
    let line = format!("settle c1 Failed {{ at: {at}, why: {why} }} with screen");
    rig.log().iter().any(|logged| logged.starts_with(&line)) && !ending(rig).starts_with("Finished")
}

fn presses(rig: &Rig) -> usize {
    rig.log()
        .iter()
        .filter(|line| line.starts_with("press"))
        .count()
}

#[test]
fn a_window_that_closes_mid_plan_drops_the_rest_and_goes_back() -> Result<()> {
    let world = World {
        closes_after_press: true,
        ..desk()?
    };
    let mut rig = thinking(world)?;
    rig.said(plan_of(two_presses()));
    rig.wait(2_100);
    assert!(went_back(&rig, 1, "Changed"), "{:?}", rig.log());
    assert_eq!(presses(&rig), 1, "{:?}", rig.log());
    Ok(())
}

#[test]
fn a_front_app_that_changes_by_itself_is_never_acted_in_with_the_old_plan() -> Result<()> {
    let world = World {
        front_after_press: Some(app("com.example.atlas", "Atlas")?),
        ..desk()?
    };
    let mut rig = thinking(world)?;
    rig.said(plan_of(two_presses()));
    rig.wait(2_100);
    assert!(went_back(&rig, 1, "Changed"), "{:?}", rig.log());
    assert_eq!(presses(&rig), 1, "{:?}", rig.log());
    assert!(
        rig.log()
            .iter()
            .any(|line| line == "visible com.example.atlas"),
        "the new app is read for the model: {:?}",
        rig.log()
    );
    Ok(())
}

#[test]
fn an_app_too_slow_to_read_goes_back_to_the_model() -> Result<()> {
    let world = World {
        focused_error: Some(ReadError::TimedOut),
        ..desk()?
    };
    let mut rig = thinking(world)?;
    rig.said(plan_of(vec![type_here()]));
    rig.wait(2_100);
    assert!(went_back(&rig, 0, "Changed"), "{:?}", rig.log());
    assert!(
        rig.log().iter().all(|line| !line.starts_with("type")),
        "{:?}",
        rig.log()
    );
    Ok(())
}

const SENTENCE: &str = "the quick brown fox jumps over the lazy dog";

fn type_sentence() -> Step {
    Step::Type {
        target: Entry::Focused,
        words: Text::new(SENTENCE.to_owned()),
    }
}

fn pieces(rig: &Rig) -> usize {
    rig.log()
        .iter()
        .filter(|line| line.starts_with("type "))
        .count()
}

/// The field takes the first piece of 8 characters, then changes.
fn half_typed() -> Result<Rig> {
    let world = World {
        focused: Some(element(5, Role::TextField, "Body")),
        type_fails_after: Some(1),
        ..desk()?
    };
    let mut rig = thinking(world)?;
    rig.said(plan_of(vec![type_sentence()]));
    rig.wait(2_100);
    Ok(rig)
}

#[test]
fn typing_that_stops_part_way_tells_the_model_how_many_characters_went_in() -> Result<()> {
    let rig = half_typed()?;
    let told = "settle c1 Typed { at: 0, typed: 8, of: 43 } with screen";
    assert!(
        rig.log().iter().any(|line| line.starts_with(told)),
        "{:?}",
        rig.log()
    );
    Ok(())
}

#[test]
fn a_later_piece_with_no_answer_never_gives_the_model_a_count() -> Result<()> {
    let world = World {
        focused: Some(element(5, Role::TextField, "Body")),
        unanswered_piece: Some(1),
        ..desk()?
    };
    let mut rig = thinking(world)?;
    rig.said(plan_of(vec![type_sentence()]));
    rig.wait(3_000);
    assert!(
        rig.log().iter().all(|line| !line.contains("Typed {")),
        "{:?}",
        rig.log()
    );
    assert!(
        rig.log().iter().any(|line| line.starts_with("settle c1")),
        "{:?}",
        rig.log()
    );
    Ok(())
}

#[test]
fn the_same_words_typed_again_after_a_part_are_typed_again() -> Result<()> {
    let mut rig = half_typed()?;
    let before = pieces(&rig);
    rig.world().type_fails_after = None;
    rig.said(plan_of(vec![type_sentence()]));
    rig.wait(2_100);
    assert!(pieces(&rig) > before, "{:?}", rig.log());
    assert!(
        !rig.events()
            .iter()
            .any(|event| matches!(event, RunEvent::QuestionAsked { .. })),
        "{:?}",
        rig.events()
    );
    Ok(())
}
