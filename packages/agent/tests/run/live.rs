//! The person speaks and dove acts on what is already clear, one plan at a time, never past
//! what a typed request may do: whatever must ask, or be refused, does so before key up.

use anyhow::{Context, Result};
use dove_agent::ports::{
    CallId, Captured, Dollars, Effect, Element, ElementKind, Entry, ModelError, ReadError, Said,
    Scroll, Seen, Step, Taken, Target, Text,
};
use dove_contract::run::{
    Answer, Check, NotDoneReason, Role, RunCommand, RunEvent, Settlement, TranscriptStage,
};

use crate::fake::{Rig, World, app, element, rules};
use crate::voice::{at, desk, has, in_order, sound};

fn plan(call: &str, steps: Vec<Step>) -> Said {
    Said::Plan {
        call: CallId::new(call.to_owned()),
        steps,
    }
}

fn press(number: u32) -> Step {
    Step::Press {
        target: Target::Element(number),
        effect: Effect::Plain,
    }
}

fn type_in(words: &str) -> Step {
    Step::Type {
        target: Entry::Focused,
        words: Text::new(words.to_owned()),
    }
}

/// Jotter in front, showing a link "Save", with a field that has the keyboard.
fn note() -> Result<World> {
    Ok(World {
        focused: Some(element(9, Role::TextField, "Note")),
        ..desk()?
    })
}

/// Key down and sound heard, held past a tap: the model has the screen and the start of the speech.
fn held(world: World) -> Result<Rig> {
    let mut rig = Rig::thinking(world, rules()?);
    rig.command(RunCommand::Speak {});
    rig.said(Said::Ready);
    rig.captured(sound());
    rig.wait(400);
    Ok(rig)
}

/// The key still held after a plan typed "hello" and was settled with the screen it left.
fn typed() -> Result<Rig> {
    let mut rig = held(note()?)?;
    rig.said(plan("c1", vec![type_in("hello")]));
    rig.wait(1_000);
    Ok(rig)
}

/// Jotter in front, showing a link "Send".
fn sending() -> Result<World> {
    Ok(World {
        seen: Some(Seen {
            elements: vec![element(1, Role::Link, "Send")],
            whole: true,
            lists: Vec::new(),
        }),
        ..desk()?
    })
}

fn done() -> Said {
    Said::Done {
        summary: Text::new("Typed".to_owned()),
    }
}

fn asked(rig: &Rig) -> bool {
    rig.kinds().contains(&"ApprovalNeeded".to_owned())
}

/// When the first card says it runs out, and when its first new time says so.
fn expiries(rig: &Rig) -> (Option<u32>, Option<u32>) {
    let events = rig.events();
    let needed = events.iter().find_map(|event| {
        if let RunEvent::ApprovalNeeded { approval, .. } = event {
            approval.expires_at_unix_s
        } else {
            None
        }
    });
    let timed = events.iter().find_map(|event| {
        if let RunEvent::ApprovalTimed {
            expires_at_unix_s, ..
        } = event
        {
            Some(*expires_at_unix_s)
        } else {
            None
        }
    });
    (needed, timed)
}

/// A piece of sound at this level, as four samples: logged as `model sound 8`.
fn noise(level: i16) -> Captured {
    Captured::Sound(level.to_le_bytes().repeat(4))
}

const LOUD: i16 = 4_000;
/// Above the room's floor, yet more than eight times softer than `LOUD`.
const SOFT: i16 = 300;

/// The person says a few words, then is quiet a little over half a second, the key still held.
fn phrase(rig: &mut Rig) {
    rig.captured(noise(LOUD));
    rig.wait(300);
    rig.captured(sound());
    rig.wait(600);
    rig.captured(sound());
}

/// Every log line from the first that starts so.
fn after(rig: &Rig, start: &str) -> Result<Vec<String>> {
    Ok(rig.log().split_off(at(rig, start)?))
}

fn up(rig: &mut Rig) {
    rig.command(RunCommand::EndSpeech { keep: true });
}

fn count(rig: &Rig, start: &str) -> usize {
    rig.log()
        .iter()
        .filter(|line| line.starts_with(start))
        .count()
}

fn ended(rig: &Rig) -> bool {
    rig.kinds()
        .iter()
        .any(|kind| kind == "Finished" || kind == "Failed")
}

fn check(rig: &Rig) -> Option<Check> {
    rig.events().into_iter().find_map(|event| {
        if let RunEvent::Finished { check, .. } = event {
            Some(check)
        } else {
            None
        }
    })
}

fn timed(rig: &Rig) -> Vec<Option<u32>> {
    rig.events()
        .into_iter()
        .filter_map(|event| {
            if let RunEvent::ApprovalTimed { held_s, .. } = event {
                Some(held_s)
            } else {
                None
            }
        })
        .collect()
}

fn finals(rig: &Rig) -> usize {
    rig.events()
        .iter()
        .filter(|event| {
            matches!(
                event,
                RunEvent::Transcript {
                    stage: TranscriptStage::Final,
                    ..
                }
            )
        })
        .count()
}

#[test]
fn a_plan_while_the_key_is_held_runs_at_once() -> Result<()> {
    let mut rig = held(note()?)?;
    rig.said(plan("c1", vec![type_in("hello")]));
    assert!(has(&rig, "type hello"), "{:?}", rig.log());
    assert!(!has(&rig, "settle c1 Failed"), "{:?}", rig.log());
    assert!(!has(&rig, "model speech ends"), "{:?}", rig.log());
    Ok(())
}

#[test]
fn a_plan_that_finishes_while_the_key_is_held_is_settled_and_sound_keeps_going() -> Result<()> {
    let mut rig = typed()?;
    at(&rig, "settle c1 Done with screen of 1")?;
    assert!(!has(&rig, "model speech ends"), "{:?}", rig.log());
    rig.captured(sound());
    let last = rig.log().last().cloned().unwrap_or_default();
    assert_eq!(last, "model sound 4", "{:?}", rig.log());
    Ok(())
}

#[test]
fn no_answer_deadline_runs_while_the_key_is_held_and_it_starts_at_key_up() -> Result<()> {
    let mut rig = typed()?;
    rig.wait(20_000);
    assert!(!nudged(&rig), "{:?}", rig.log());
    up(&mut rig);
    rig.wait(14_000);
    assert!(!nudged(&rig), "{:?}", rig.log());
    rig.wait(2_000);
    assert!(nudged(&rig), "{:?}", rig.log());
    assert!(!ended(&rig), "{:?}", rig.kinds());
    Ok(())
}

#[test]
fn a_send_while_the_key_is_held_still_asks_and_its_time_stands_still_until_key_up() -> Result<()> {
    let mut rig = held(sending()?)?;
    rig.said(plan("c1", vec![press(1)]));
    assert!(asked(&rig), "{:?}", rig.kinds());
    assert_eq!(timed(&rig), [Some(60)], "built held: {:?}", rig.kinds());
    let (needed, timed_at) = expiries(&rig);
    assert_eq!(needed, timed_at, "one time on the card: {:?}", rig.events());
    rig.wait(90_000);
    assert!(
        !rig.kinds().contains(&"ApprovalSettled".to_owned()),
        "{:?}",
        rig.kinds()
    );
    up(&mut rig);
    assert_eq!(timed(&rig), [Some(60), None], "{:?}", rig.kinds());
    rig.wait(59_000);
    assert!(
        !rig.kinds().contains(&"ApprovalSettled".to_owned()),
        "{:?}",
        rig.kinds()
    );
    rig.wait(2_000);
    let expired = rig.events().into_iter().any(|event| {
        matches!(
            event,
            RunEvent::ApprovalSettled {
                settlement: Settlement::Expired,
                ..
            }
        )
    });
    assert!(expired, "{:?}", rig.kinds());
    assert!(!has(&rig, "press"), "{:?}", rig.log());
    Ok(())
}

#[test]
fn a_never_touched_app_is_refused_while_the_key_is_held() -> Result<()> {
    let vault = app("com.example.vault", "Vault")?;
    let mut rules = rules()?;
    rules.excluded_apps = vec![vault.clone()];
    let world = World {
        installed: vec![vault],
        ..desk()?
    };
    let mut rig = Rig::thinking(world, rules);
    rig.command(RunCommand::Speak {});
    rig.said(Said::Ready);
    rig.captured(sound());
    rig.wait(400);
    rig.said(plan(
        "c1",
        vec![Step::OpenApp {
            name: Text::new("vault".to_owned()),
        }],
    ));
    let refused = matches!(
        check(&rig),
        Some(Check::NotDone {
            reason: NotDoneReason::Refused,
            ..
        })
    );
    assert!(refused, "{:?}", rig.events());
    assert!(!has(&rig, "open"), "{:?}", rig.log());
    assert!(!has(&rig, "model speech ends"), "{:?}", rig.log());
    Ok(())
}

#[test]
fn a_plan_while_the_key_may_still_be_a_tap_is_settled_not_run() -> Result<()> {
    let mut rig = Rig::thinking(note()?, rules()?);
    rig.command(RunCommand::Speak {});
    rig.said(Said::Ready);
    rig.captured(sound());
    rig.said(plan("c1", vec![type_in("hello")]));
    at(&rig, "settle c1 Failed { at: 0, why: Busy(Starting) }")?;
    rig.command(RunCommand::EndSpeech { keep: false });
    assert!(!has(&rig, "type"), "{:?}", rig.log());
    assert!(!has(&rig, "guard"), "{:?}", rig.log());
    Ok(())
}

#[test]
fn a_plan_while_the_app_is_read_again_is_settled_not_run() -> Result<()> {
    let world = World {
        page_ms: 1_500,
        ..note()?
    };
    let mut rig = held(world)?;
    rig.said(plan("c1", vec![type_in("hello")]));
    at(&rig, "settle c1 Failed { at: 0, why: Busy(Reading) }")?;
    assert!(!has(&rig, "type"), "{:?}", rig.log());
    rig.wait(2_000);
    rig.said(plan("c2", vec![type_in("hello")]));
    at(&rig, "type hello")?;
    Ok(())
}

#[test]
fn a_plan_while_the_app_settles_after_another_is_settled_not_run() -> Result<()> {
    let mut rig = held(note()?)?;
    rig.said(plan("c1", vec![type_in("hello")]));
    assert!(!has(&rig, "settle c1"), "{:?}", rig.log());
    rig.said(plan("c2", vec![type_in("again")]));
    at(&rig, "settle c2 Failed { at: 0, why: Busy(Acting) }")?;
    rig.wait(1_000);
    at(&rig, "settle c1 Done")?;
    assert_eq!(count(&rig, "type "), 1, "{:?}", rig.log());
    Ok(())
}

#[test]
fn a_plan_while_paused_waits_for_resume_then_is_told_why_with_the_screen_and_nothing_acts()
-> Result<()> {
    let mut rig = typed()?;
    rig.take_over();
    assert!(rig.kinds().contains(&"Paused".to_owned()));
    let guards = count(&rig, "guard");
    rig.said(plan("c2", vec![type_in("again")]));
    assert!(
        !has(&rig, "settle c2"),
        "held, so the model waits: {:?}",
        rig.log()
    );
    assert_eq!(count(&rig, "guard"), guards, "{:?}", rig.log());
    let run = crate::run_id(&rig)?;
    rig.command(RunCommand::Resume { run });
    rig.wait(500);
    at(
        &rig,
        "settle c2 Failed { at: 0, why: Busy(Paused) } with screen of 1",
    )?;
    assert_eq!(count(&rig, "type "), 1, "{:?}", rig.log());
    assert!(!ended(&rig), "{:?}", rig.kinds());
    Ok(())
}

#[test]
fn a_plan_held_while_paused_is_told_stopped_when_the_person_stops() -> Result<()> {
    let mut rig = typed()?;
    rig.take_over();
    rig.said(plan("c2", vec![type_in("again")]));
    let run = crate::run_id(&rig)?;
    rig.command(RunCommand::Stop { run });
    at(&rig, "settle c2 Stopped")?;
    Ok(())
}

#[test]
fn a_plan_on_a_list_that_changed_is_answered_with_the_new_list_and_presses_nothing() -> Result<()> {
    let world = World {
        prepared_seen: Some(Seen {
            elements: vec![
                element(1, Role::Link, "Close"),
                element(2, Role::Link, "Open"),
            ],
            whole: true,
            lists: Vec::new(),
        }),
        ..desk()?
    };
    let mut rig = held(world)?;
    assert!(has(&rig, "prepare com.example.jotter"), "{:?}", rig.log());
    rig.said(plan("c1", vec![press(1)]));
    at(
        &rig,
        "settle c1 Failed { at: 0, why: Changed } with screen of 2",
    )?;
    assert!(!has(&rig, "guard"), "nothing acts: {:?}", rig.log());
    rig.said(plan("c2", vec![press(2)]));
    up(&mut rig);
    rig.wait(2_000);
    assert_eq!(count(&rig, "press"), 1, "{:?}", rig.log());
    at(&rig, "press Open")?;
    assert!(
        !has(&rig, "model screen of 2"),
        "a new list goes only inside a settlement: {:?}",
        rig.log()
    );
    Ok(())
}

#[test]
fn a_plan_on_the_same_numbers_of_an_app_that_could_not_be_prepared_runs() -> Result<()> {
    let world = World {
        prepare_error: Some(ReadError::TimedOut),
        ..note()?
    };
    let mut rig = held(world)?;
    rig.said(plan("c1", vec![press(1)]));
    assert!(!has(&rig, "settle c1 Failed"), "{:?}", rig.log());
    up(&mut rig);
    rig.wait(1_000);
    in_order(&rig, &["model screen of 1", "press Save", "settle c1 Done"])?;
    Ok(())
}

#[test]
fn a_press_waits_for_key_up_while_typing_goes_ahead() -> Result<()> {
    let mut rig = held(note()?)?;
    rig.said(plan("c1", vec![type_in("hello"), press(1)]));
    rig.wait(1_000);
    assert!(has(&rig, "type hello"), "{:?}", rig.log());
    assert!(!has(&rig, "press"), "{:?}", rig.log());
    up(&mut rig);
    in_order(&rig, &["type hello", "microphone stop", "press Save"])?;
    Ok(())
}

#[test]
fn a_model_failure_while_the_key_is_held_is_said_at_once() -> Result<()> {
    let mut rig = held(note()?)?;
    rig.said(Said::Failed(ModelError::Unreachable));
    let last = rig.events().last().map(crate::fake::as_text);
    assert!(
        last.as_deref()
            .is_some_and(|last| last.contains("cannot be reached")),
        "{last:?}"
    );
    assert!(!has(&rig, "model speech ends"), "{:?}", rig.log());
    Ok(())
}

#[test]
fn every_unreadable_answer_while_the_key_is_held_is_waited_past() -> Result<()> {
    let mut rig = held(note()?)?;
    rig.said(Said::Failed(ModelError::Malformed));
    rig.said(Said::Failed(ModelError::Malformed));
    rig.said(Said::Failed(ModelError::Malformed));
    assert!(!ended(&rig), "{:?}", rig.kinds());
    rig.said(plan("c1", vec![type_in("hello")]));
    assert!(has(&rig, "type hello"), "{:?}", rig.log());
    Ok(())
}

#[test]
fn a_question_while_the_key_is_held_is_shown() -> Result<()> {
    let mut rig = held(note()?)?;
    rig.said(Said::Ask {
        question: Text::new("Which note?".to_owned()),
        choices: vec![
            Text::new("First".to_owned()),
            Text::new("Second".to_owned()),
        ],
    });
    let asked = rig
        .events()
        .into_iter()
        .any(|event| matches!(event, RunEvent::QuestionAsked { .. }));
    assert!(asked, "{:?}", rig.kinds());
    assert!(!ended(&rig), "{:?}", rig.kinds());
    Ok(())
}

#[test]
fn the_words_are_final_only_after_key_up() -> Result<()> {
    let mut rig = held(note()?)?;
    rig.said(Said::Heard(Text::new("type hello".to_owned())));
    rig.said(plan("c1", vec![type_in("hello")]));
    rig.wait(1_000);
    assert!(has(&rig, "type hello"), "{:?}", rig.log());
    assert_eq!(finals(&rig), 0, "{:?}", rig.kinds());
    up(&mut rig);
    rig.said(Said::Done {
        summary: Text::new("Typed".to_owned()),
    });
    assert_eq!(finals(&rig), 1, "{:?}", rig.kinds());
    Ok(())
}

#[test]
fn nothing_to_do_at_key_up_while_a_plan_is_at_work_does_not_finish() -> Result<()> {
    let mut rig = held(desk()?)?;
    rig.said(plan("c1", vec![press(1)]));
    up(&mut rig);
    at(&rig, "press Save")?;
    assert!(!has(&rig, "settle c1"), "{:?}", rig.log());
    rig.said(Said::Ended);
    assert!(!ended(&rig), "{:?}", rig.kinds());
    rig.wait(1_000);
    at(&rig, "settle c1 Done with screen of 1")?;
    Ok(())
}

#[test]
fn nothing_to_do_after_steps_ran_sends_the_screen_back_and_goes_on() -> Result<()> {
    let mut rig = typed()?;
    up(&mut rig);
    rig.said(Said::Ended);
    rig.wait(100);
    assert!(!ended(&rig), "{:?}", rig.kinds());
    assert_eq!(
        count(&rig, "model words The request is not done yet"),
        1,
        "{:?}",
        rig.log()
    );
    Ok(())
}

#[test]
fn a_hold_with_no_new_words_after_steps_ran_ends_with_no_go_on() -> Result<()> {
    let mut rig = held(note()?)?;
    phrase(&mut rig);
    rig.said(plan("c1", vec![type_in("hello")]));
    rig.wait(1_000);
    at(&rig, "settle c1")?;
    rig.said(Said::Ended);
    up(&mut rig);
    rig.wait(100);
    assert_eq!(
        count(&rig, "model words The request is not done yet"),
        0,
        "{:?}",
        rig.log()
    );
    assert!(ended(&rig), "{:?}", rig.kinds());
    Ok(())
}

#[test]
fn taking_over_while_the_key_is_held_pauses() -> Result<()> {
    let mut rig = held(desk()?)?;
    rig.said(plan("c1", vec![press(1)]));
    rig.take_over();
    assert!(rig.kinds().contains(&"Paused".to_owned()));
    up(&mut rig);
    rig.wait(2_000);
    assert!(!has(&rig, "press"), "{:?}", rig.log());
    Ok(())
}

#[test]
fn done_while_the_key_is_held_is_not_taken_and_the_speech_end_goes_out_at_key_up() -> Result<()> {
    let mut rig = typed()?;
    rig.said(done());
    assert!(!ended(&rig), "{:?}", rig.kinds());
    up(&mut rig);
    at(&rig, "model speech ends")?;
    assert!(
        !ended(&rig),
        "only the next answer ends it: {:?}",
        rig.kinds()
    );
    rig.said(done());
    let seen = check(&rig).context("no ending")?;
    assert!(
        matches!(&seen, Check::Seen { what } if what.as_str() == "Typed 5 characters"),
        "{seen:?}"
    );
    Ok(())
}

#[test]
fn speech_that_goes_on_after_a_done_is_still_answered() -> Result<()> {
    let mut rig = typed()?;
    rig.said(done());
    rig.captured(sound());
    up(&mut rig);
    rig.said(plan("c2", vec![press(1)]));
    rig.wait(1_000);
    in_order(&rig, &["model speech ends", "press Save", "settle c2 Done"])?;
    assert!(!ended(&rig), "{:?}", rig.kinds());
    Ok(())
}

#[test]
fn a_plan_while_another_runs_after_key_up_is_settled_not_run() -> Result<()> {
    let mut rig = held(desk()?)?;
    rig.said(plan("c1", vec![press(1)]));
    up(&mut rig);
    at(&rig, "press Save")?;
    rig.said(plan("c2", vec![press(1)]));
    at(&rig, "settle c2 Failed { at: 0, why: Busy(")?;
    rig.wait(1_000);
    at(&rig, "settle c1 Done")?;
    assert_eq!(count(&rig, "press"), 1, "{:?}", rig.log());
    Ok(())
}

#[test]
fn a_return_that_waited_is_judged_again_on_the_field_that_has_the_keyboard_at_key_up() -> Result<()>
{
    let search = Element {
        kind: ElementKind::Search,
        ..element(9, Role::TextField, "Find")
    };
    let mut rig = held(World {
        focused: Some(search),
        ..desk()?
    })?;
    let send = Step::Return {
        target: Entry::Focused,
        effect: Effect::Plain,
    };
    rig.said(plan("c1", vec![type_in("rain"), send]));
    rig.wait(1_000);
    assert!(has(&rig, "type rain"), "{:?}", rig.log());
    assert!(!asked(&rig), "{:?}", rig.kinds());
    rig.world().focused = Some(element(10, Role::TextField, "Message"));
    up(&mut rig);
    rig.wait(1_000);
    assert!(asked(&rig), "{:?} {:?}", rig.kinds(), rig.log());
    assert!(!has(&rig, "keys"), "{:?}", rig.log());
    Ok(())
}

#[test]
fn a_return_that_waited_through_a_pause_is_judged_again_on_resume() -> Result<()> {
    let search = Element {
        kind: ElementKind::Search,
        ..element(9, Role::TextField, "Find")
    };
    let mut rig = held(World {
        focused: Some(search),
        ..desk()?
    })?;
    let send = Step::Return {
        target: Entry::Focused,
        effect: Effect::Plain,
    };
    rig.said(plan("c1", vec![type_in("rain"), send]));
    rig.wait(1_000);
    assert!(has(&rig, "type rain"), "{:?}", rig.log());
    rig.take_over();
    up(&mut rig);
    rig.world().focused = Some(element(10, Role::TextField, "Message"));
    let run = rig
        .events()
        .into_iter()
        .find_map(|event| {
            if let RunEvent::Started { run } = event {
                Some(run)
            } else {
                None
            }
        })
        .context("no run")?;
    rig.command(RunCommand::Resume { run });
    rig.wait(1_000);
    assert!(asked(&rig), "{:?} {:?}", rig.kinds(), rig.log());
    assert!(!has(&rig, "keys"), "{:?}", rig.log());
    Ok(())
}

#[test]
fn a_choice_made_while_the_key_is_held_goes_to_the_model_after_the_speech_ends() -> Result<()> {
    let mut rig = held(note()?)?;
    rig.said(Said::Ask {
        question: Text::new("Which note?".to_owned()),
        choices: vec![
            Text::new("First".to_owned()),
            Text::new("Second".to_owned()),
        ],
    });
    let (run, question) = rig
        .events()
        .into_iter()
        .find_map(|event| {
            if let RunEvent::QuestionAsked { run, question } = event {
                Some((run, question.id))
            } else {
                None
            }
        })
        .context("no question")?;
    rig.command(RunCommand::AnswerQuestion {
        run,
        question,
        answer: Answer::Choice { index: 0 },
    });
    rig.wait(1_000);
    assert!(!has(&rig, "model words"), "{:?}", rig.log());
    up(&mut rig);
    rig.wait(1_000);
    assert!(
        !has(&rig, "model words"),
        "one exchange at a time: {:?}",
        rig.log()
    );
    rig.said(Said::Ended);
    in_order(&rig, &["model speech ends", "model words First"])?;
    Ok(())
}

#[test]
fn a_menu_waits_for_key_up_while_typing_a_field_and_a_scroll_go_ahead() -> Result<()> {
    let world = World {
        menus: vec![element(20, Role::MenuItem, "New Tab")],
        seen: Some(Seen {
            elements: vec![element(9, Role::TextField, "Note")],
            whole: true,
            lists: Vec::new(),
        }),
        ..note()?
    };
    let mut rig = held(world)?;
    let steps = vec![
        type_in("hello"),
        press(1),
        Step::Scroll(Scroll::Down),
        press(2),
    ];
    rig.said(plan("c1", steps));
    rig.wait(2_000);
    in_order(&rig, &["type hello", "focus Note", "scroll Down"])?;
    assert!(!has(&rig, "press"), "{:?}", rig.log());
    up(&mut rig);
    rig.wait(1_000);
    in_order(&rig, &["scroll Down", "microphone stop", "press New Tab"])?;
    Ok(())
}

#[test]
fn a_spoken_yes_while_the_key_is_held_never_approves_a_card() -> Result<()> {
    let mut rig = held(sending()?)?;
    rig.said(plan("c1", vec![press(1)]));
    assert!(asked(&rig), "{:?}", rig.kinds());
    rig.said(Said::Heard(Text::new("yes".to_owned())));
    rig.captured(sound());
    rig.said(plan("c2", vec![press(1)]));
    rig.wait(1_000);
    at(&rig, "settle c2 Failed { at: 0, why: Busy(")?;
    assert!(
        !rig.kinds().contains(&"ApprovalSettled".to_owned()),
        "{:?}",
        rig.kinds()
    );
    assert!(!has(&rig, "press"), "{:?}", rig.log());
    assert!(!has(&rig, "model speech ends"), "{:?}", rig.log());
    Ok(())
}

#[test]
fn a_waiting_press_whose_element_moved_presses_nothing_and_the_model_is_told() -> Result<()> {
    let mut rig = held(desk()?)?;
    rig.said(plan("c1", vec![press(1)]));
    assert!(!has(&rig, "press"), "{:?}", rig.log());
    if let Some(seen) = rig.world().seen.as_mut() {
        for shown in &mut seen.elements {
            shown.target.bounds.y_pt += 40;
        }
    }
    up(&mut rig);
    rig.wait(1_000);
    at(&rig, "moved Save")?;
    at(&rig, "settle c1 Failed { at: 0, why: Changed }")?;
    assert_eq!(count(&rig, "press"), 0, "{:?}", rig.log());
    Ok(())
}

#[test]
fn a_password_typed_while_held_then_a_waiting_log_in_is_not_paused_by_its_own_field() -> Result<()>
{
    let world = World {
        focused: Some(Element {
            kind: ElementKind::Password,
            ..element(9, Role::TextField, "Password")
        }),
        seen: Some(Seen {
            elements: vec![element(1, Role::Link, "Log in")],
            whole: true,
            lists: Vec::new(),
        }),
        ..desk()?
    };
    let mut rig = held(world)?;
    rig.said(plan("c1", vec![type_in("a made-up passphrase"), press(1)]));
    rig.wait(2_000);
    assert!(!has(&rig, "press"), "{:?}", rig.log());
    let own = app("com.example.jotter", "Jotter")?.id;
    rig.taken(Taken::SecureTyping(Some(own)));
    assert!(
        !rig.kinds().contains(&"Paused".to_owned()),
        "{:?}",
        rig.kinds()
    );
    up(&mut rig);
    at(&rig, "press Log in")?;
    Ok(())
}

#[test]
fn a_step_that_waits_for_key_up_asks_for_no_tick_until_then() -> Result<()> {
    let mut rig = held(desk()?)?;
    rig.said(plan("c1", vec![press(1)]));
    assert!(!has(&rig, "press"), "{:?}", rig.log());
    assert!(rig.wakes_later(), "a waiting step must not wake every tick");
    Ok(())
}

#[test]
fn a_short_quiet_while_the_key_is_held_ends_a_phrase_and_the_next_sound_starts_another()
-> Result<()> {
    let mut rig = held(note()?)?;
    phrase(&mut rig);
    assert_eq!(count(&rig, "model pause"), 1, "{:?}", rig.log());
    rig.captured(sound());
    assert_eq!(
        rig.log().last().map(String::as_str),
        Some("model pause"),
        "quiet after a phrase is kept: {:?}",
        rig.log()
    );
    rig.captured(noise(LOUD));
    assert_eq!(
        after(&rig, "model pause")?,
        ["model pause", "model sound 4", "model sound 8"],
        "the kept quiet goes out before the next words"
    );
    assert!(!has(&rig, "microphone stop"), "{:?}", rig.log());
    Ok(())
}

/// A room whose own sound is above the floor of a silent one, yet far below the voice.
const ROOM: i16 = 200;
/// A fan: the bar for words, four times this, is above `SPOKEN`, and the bar to open, twice this, is
/// below it.
const FAN: i16 = 500;
const SPOKEN: i16 = 1_500;

/// Enough pieces of a room's own sound in a row for the engine to learn it.
fn room(rig: &mut Rig, level: i16) {
    for _ in 0..5 {
        rig.captured(noise(level));
    }
}

/// Words, then a quiet a little over half a second in a room at `level`.
fn spoken(rig: &mut Rig, words: i16, level: i16) {
    rig.captured(noise(words));
    rig.wait(300);
    rig.captured(noise(level));
    rig.wait(600);
    rig.captured(noise(level));
}

fn speaking() -> Result<Rig> {
    let mut rig = Rig::thinking(note()?, rules()?);
    rig.command(RunCommand::Speak {});
    rig.said(Said::Ready);
    Ok(rig)
}

/// Whether the model got any of the person's sound after the first phrase ended.
fn sound_after_a_pause(rig: &Rig) -> bool {
    rig.log()
        .iter()
        .skip_while(|line| !line.starts_with("model pause"))
        .any(|line| line.starts_with("model sound"))
}

#[test]
fn a_short_quiet_in_a_noisy_room_still_ends_a_phrase_and_the_room_alone_starts_none() -> Result<()>
{
    let mut rig = speaking()?;
    room(&mut rig, ROOM);
    rig.wait(400);
    spoken(&mut rig, LOUD, ROOM);
    assert_eq!(count(&rig, "model pause"), 1, "{:?}", rig.log());
    rig.captured(noise(ROOM));
    assert_eq!(
        rig.log().last().map(String::as_str),
        Some("model pause"),
        "the room's sound is kept, not a new phrase: {:?}",
        rig.log()
    );
    Ok(())
}

#[test]
fn one_near_silent_piece_does_not_teach_the_room_so_phrases_still_end() -> Result<()> {
    let mut rig = speaking()?;
    room(&mut rig, ROOM);
    rig.captured(noise(5));
    room(&mut rig, ROOM);
    rig.wait(400);
    spoken(&mut rig, LOUD, ROOM);
    assert_eq!(count(&rig, "model pause"), 1, "{:?}", rig.log());
    Ok(())
}

#[test]
fn a_soft_second_phrase_in_a_loud_room_reaches_the_model() -> Result<()> {
    let mut rig = speaking()?;
    room(&mut rig, FAN);
    rig.wait(400);
    spoken(&mut rig, 2_500, FAN);
    assert_eq!(count(&rig, "model pause"), 1, "{:?}", rig.log());
    rig.captured(noise(SPOKEN));
    up(&mut rig);
    rig.wait(1_000);
    assert!(sound_after_a_pause(&rig), "{:?}", rig.log());
    Ok(())
}

#[test]
fn kept_sound_louder_than_the_room_learned_since_goes_out_at_key_up() -> Result<()> {
    let mut rig = speaking()?;
    room(&mut rig, FAN);
    rig.wait(400);
    spoken(&mut rig, LOUD, FAN);
    assert_eq!(count(&rig, "model pause"), 1, "{:?}", rig.log());
    rig.captured(noise(800));
    room(&mut rig, ROOM);
    assert!(!sound_after_a_pause(&rig), "{:?}", rig.log());
    up(&mut rig);
    rig.wait(1_000);
    assert!(sound_after_a_pause(&rig), "{:?}", rig.log());
    Ok(())
}

#[test]
fn a_quiet_under_half_a_second_ends_no_phrase() -> Result<()> {
    let mut rig = held(note()?)?;
    rig.captured(noise(LOUD));
    rig.wait(300);
    rig.captured(sound());
    rig.wait(400);
    rig.captured(sound());
    assert!(!has(&rig, "model pause"), "{:?}", rig.log());
    Ok(())
}

#[test]
fn quiet_before_any_words_ends_no_phrase() -> Result<()> {
    let mut rig = held(note()?)?;
    rig.wait(600);
    rig.captured(sound());
    rig.wait(600);
    rig.captured(sound());
    assert!(!has(&rig, "model pause"), "{:?}", rig.log());
    Ok(())
}

#[test]
fn soft_words_after_a_loud_spike_still_reach_the_model_in_the_same_phrase() -> Result<()> {
    let mut rig = held(note()?)?;
    rig.captured(noise(LOUD));
    for _ in 0..3 {
        rig.wait(300);
        rig.captured(noise(SOFT));
    }
    assert!(!has(&rig, "model pause"), "{:?}", rig.log());
    assert_eq!(count(&rig, "model sound 8"), 4, "{:?}", rig.log());
    Ok(())
}

#[test]
fn soft_words_in_a_later_phrase_are_still_heard_after_key_up() -> Result<()> {
    let mut rig = held(note()?)?;
    phrase(&mut rig);
    rig.captured(noise(SOFT));
    rig.wait(100);
    rig.captured(noise(SOFT));
    up(&mut rig);
    assert!(
        !has(&rig, "microphone stop"),
        "the soft words still sound: {:?}",
        rig.log()
    );
    rig.wait(1_000);
    in_order(&rig, &["model pause", "microphone stop"])?;
    Ok(())
}

#[test]
fn quiet_kept_after_a_phrase_is_dropped_at_key_up_and_the_phrase_answers_the_request() -> Result<()>
{
    let mut rig = held(note()?)?;
    phrase(&mut rig);
    rig.captured(sound());
    up(&mut rig);
    rig.wait(1_000);
    assert_eq!(
        after(&rig, "model pause")?,
        ["model pause", "microphone stop"]
    );
    rig.said(Said::Ended);
    assert!(ended(&rig), "{:?}", rig.kinds());
    Ok(())
}

#[test]
fn a_loud_late_piece_after_a_phrase_goes_out_before_the_end() -> Result<()> {
    let mut rig = held(note()?)?;
    phrase(&mut rig);
    rig.captured(sound());
    rig.world().held_at_stop = Some(noise(LOUD));
    up(&mut rig);
    rig.wait(1_000);
    rig.said(Said::Ended);
    assert_eq!(
        after(&rig, "model pause")?,
        [
            "model pause",
            "microphone stop",
            "model sound 8",
            "model speech ends"
        ]
    );
    Ok(())
}

#[test]
fn quiet_kept_after_a_phrase_is_bounded_by_the_sound_rate_and_the_newest_stays() -> Result<()> {
    let mut rig = held(note()?)?;
    phrase(&mut rig);
    for size in [30_000, 30_002, 30_004] {
        rig.captured(Captured::Sound(vec![0; size]));
    }
    rig.captured(noise(LOUD));
    assert_eq!(
        after(&rig, "model pause")?,
        [
            "model pause",
            "model sound 30002",
            "model sound 30004",
            "model sound 8"
        ],
        "two seconds at 16 kHz is 64 000 bytes"
    );
    Ok(())
}

#[test]
fn a_phrase_owed_holds_the_next_pause_until_it_is_answered() -> Result<()> {
    let mut rig = held(note()?)?;
    phrase(&mut rig);
    phrase(&mut rig);
    assert_eq!(count(&rig, "model pause"), 1, "{:?}", rig.log());
    rig.said(Said::Ended);
    rig.captured(sound());
    assert_eq!(count(&rig, "model pause"), 2, "{:?}", rig.log());
    Ok(())
}

#[test]
fn no_pause_goes_out_while_a_plan_waits_for_key_up() -> Result<()> {
    let mut rig = held(desk()?)?;
    phrase(&mut rig);
    rig.said(plan("c1", vec![press(1)]));
    phrase(&mut rig);
    assert!(!has(&rig, "press"), "{:?}", rig.log());
    assert_eq!(count(&rig, "model pause"), 1, "{:?}", rig.log());
    Ok(())
}

#[test]
fn no_pause_goes_out_while_a_plan_runs_or_right_after_its_settlement() -> Result<()> {
    let mut rig = held(note()?)?;
    phrase(&mut rig);
    rig.said(plan("c1", vec![type_in("hello")]));
    phrase(&mut rig);
    assert_eq!(
        count(&rig, "model pause"),
        1,
        "a plan runs: {:?}",
        rig.log()
    );
    rig.wait(1_000);
    at(&rig, "settle c1 Done")?;
    rig.captured(sound());
    assert_eq!(
        count(&rig, "model pause"),
        1,
        "its settlement is unanswered: {:?}",
        rig.log()
    );
    rig.said(Said::Ended);
    rig.captured(sound());
    assert_eq!(count(&rig, "model pause"), 2, "{:?}", rig.log());
    Ok(())
}

#[test]
fn two_phrases_in_one_hold_make_two_plans_the_second_on_the_list_its_settlement_carried()
-> Result<()> {
    let mut rig = held(note()?)?;
    phrase(&mut rig);
    rig.said(plan("c1", vec![type_in("hello")]));
    rig.world().seen = Some(Seen {
        elements: vec![
            element(1, Role::Link, "Close"),
            element(2, Role::TextField, "Title"),
        ],
        whole: true,
        lists: Vec::new(),
    });
    rig.wait(1_000);
    rig.said(Said::Ended);
    rig.captured(Captured::Sound(LOUD.to_le_bytes().repeat(6)));
    phrase(&mut rig);
    let into = Step::Type {
        target: Entry::Target(Target::Element(1)),
        words: Text::new("world".to_owned()),
    };
    rig.said(plan("c2", vec![into]));
    rig.wait(1_000);
    assert!(!has(&rig, "microphone stop"), "{:?}", rig.log());
    in_order(
        &rig,
        &[
            "model pause",
            "type hello",
            "settle c1 Done with screen of 2",
            "model sound 12",
            "focus Title",
            "type world",
            "settle c2 Done with screen of 2",
        ],
    )?;
    assert_eq!(count(&rig, "model pause"), 2, "{:?}", rig.log());
    assert_eq!(
        count(&rig, "model screen of"),
        1,
        "only the first list goes out on its own: {:?}",
        rig.log()
    );
    Ok(())
}

#[test]
fn a_send_in_the_first_phrase_asks_before_key_up_and_speech_never_approves_it() -> Result<()> {
    let world = World {
        seen: Some(Seen {
            elements: vec![element(1, Role::Link, "Send")],
            whole: true,
            lists: Vec::new(),
        }),
        ..desk()?
    };
    let mut rig = held(world)?;
    phrase(&mut rig);
    let send = Step::Press {
        target: Target::Element(1),
        effect: Effect::Send,
    };
    rig.said(plan("c1", vec![send.clone()]));
    assert!(has(&rig, "model pause"), "{:?}", rig.log());
    assert!(rig.kinds().contains(&"ApprovalNeeded".to_owned()));
    assert!(!has(&rig, "microphone stop"), "{:?}", rig.log());
    rig.captured(noise(LOUD));
    rig.said(Said::Heard(Text::new("yes send it".to_owned())));
    phrase(&mut rig);
    rig.said(plan("c2", vec![send]));
    at(&rig, "settle c2 Failed")?;
    up(&mut rig);
    rig.wait(2_000);
    assert!(!has(&rig, "press"), "{:?}", rig.log());
    assert!(
        !rig.kinds().contains(&"ApprovalSettled".to_owned()),
        "{:?}",
        rig.kinds()
    );
    Ok(())
}

/// The app shows a longer list once it is prepared, two seconds in.
fn paged() -> Result<World> {
    Ok(World {
        page_ms: 2_000,
        prepared_seen: Some(Seen {
            elements: vec![
                element(1, Role::Link, "Close"),
                element(2, Role::Link, "Open"),
            ],
            whole: true,
            lists: Vec::new(),
        }),
        ..desk()?
    })
}

/// A phrase went out, the person says more and lets the key go.
fn spoke_on() -> Result<Rig> {
    let mut rig = held(note()?)?;
    phrase(&mut rig);
    rig.captured(noise(LOUD));
    up(&mut rig);
    rig.wait(1_000);
    Ok(rig)
}

#[test]
fn the_end_of_speech_goes_out_at_once_while_a_phrase_is_unanswered() -> Result<()> {
    let rig = spoke_on()?;
    in_order(
        &rig,
        &["model pause", "microphone stop", "model speech ends"],
    )?;
    assert!(!ended(&rig), "{:?}", rig.kinds());
    Ok(())
}

#[test]
fn one_turn_end_for_both_ends_closes_the_run_after_the_grace() -> Result<()> {
    let mut rig = spoke_on()?;
    rig.said(Said::Ended);
    assert!(
        !ended(&rig),
        "the request's own turn may follow: {:?}",
        rig.kinds()
    );
    rig.wait(6_000);
    assert!(ended(&rig), "{:?}", rig.kinds());
    Ok(())
}

#[test]
fn a_turn_end_for_each_end_closes_the_run_at_the_second() -> Result<()> {
    let mut rig = spoke_on()?;
    rig.said(Said::Ended);
    rig.wait(1_000);
    rig.said(Said::Answering);
    rig.said(Said::Ended);
    assert!(ended(&rig), "{:?}", rig.kinds());
    Ok(())
}

#[test]
fn a_phrases_done_after_the_request_end_went_out_waits_for_the_requests_own_turn() -> Result<()> {
    let mut rig = spoke_on()?;
    rig.said(Said::Done {
        summary: Text::new("Nothing yet".to_owned()),
    });
    rig.said(Said::Replied);
    assert!(!ended(&rig), "{:?}", rig.kinds());
    rig.said(Said::Ended);
    assert!(!ended(&rig), "{:?}", rig.kinds());
    rig.said(Said::Ended);
    assert!(ended(&rig), "{:?}", rig.kinds());
    Ok(())
}

#[test]
fn a_phrase_answered_before_key_up_leaves_the_run_to_the_answer_of_the_end() -> Result<()> {
    let mut rig = held(note()?)?;
    phrase(&mut rig);
    rig.said(Said::Ended);
    rig.captured(noise(LOUD));
    up(&mut rig);
    rig.wait(1_000);
    at(&rig, "model speech ends")?;
    assert!(!ended(&rig), "{:?}", rig.kinds());
    rig.said(Said::Ended);
    assert!(ended(&rig), "{:?}", rig.kinds());
    Ok(())
}

#[test]
fn two_quiets_while_a_phrase_is_open_send_one_end_after_its_answer() -> Result<()> {
    let mut rig = held(note()?)?;
    phrase(&mut rig);
    phrase(&mut rig);
    phrase(&mut rig);
    assert_eq!(count(&rig, "model pause"), 1, "{:?}", rig.log());
    rig.said(Said::Ended);
    assert_eq!(count(&rig, "model pause"), 2, "{:?}", rig.log());
    Ok(())
}

#[test]
fn a_queued_phrase_end_waits_for_the_next_quiet_when_the_person_speaks() -> Result<()> {
    let mut rig = held(note()?)?;
    phrase(&mut rig);
    phrase(&mut rig);
    rig.captured(noise(LOUD));
    rig.said(Said::Ended);
    assert_eq!(count(&rig, "model pause"), 1, "{:?}", rig.log());
    rig.wait(300);
    rig.captured(sound());
    rig.wait(600);
    rig.captured(sound());
    assert_eq!(count(&rig, "model pause"), 2, "{:?}", rig.log());
    Ok(())
}

#[test]
fn a_list_read_again_while_a_phrase_is_open_goes_out_just_before_the_next_end() -> Result<()> {
    let mut rig = held(paged()?)?;
    phrase(&mut rig);
    rig.wait(1_000);
    phrase(&mut rig);
    assert_eq!(count(&rig, "model screen of 2"), 0, "{:?}", rig.log());
    rig.said(Said::Ended);
    assert_eq!(
        after(&rig, "model screen of 2")?,
        ["model screen of 2", "model pause"]
    );
    Ok(())
}

#[test]
fn a_plan_on_the_list_a_phrase_was_sent_with_gets_the_one_read_again() -> Result<()> {
    let mut rig = held(paged()?)?;
    phrase(&mut rig);
    rig.wait(1_000);
    rig.said(plan("c1", vec![press(1)]));
    at(
        &rig,
        "settle c1 Failed { at: 0, why: Changed } with screen of 2",
    )?;
    assert!(!has(&rig, "guard"), "nothing acts: {:?}", rig.log());
    Ok(())
}

#[test]
fn a_step_on_a_card_after_key_up_waits_for_the_person_with_no_answer_limit() -> Result<()> {
    let mut rig = held(sending()?)?;
    phrase(&mut rig);
    rig.said(plan("c1", vec![press(1)]));
    up(&mut rig);
    rig.wait(59_000);
    assert!(asked(&rig), "{:?}", rig.kinds());
    assert!(!ended(&rig), "{:?}", rig.kinds());
    Ok(())
}

/// A phrase was answered, the person said more and let the key go: the end of speech is out.
fn speech_ended() -> Result<Rig> {
    let mut rig = held(note()?)?;
    phrase(&mut rig);
    rig.said(Said::Ended);
    rig.captured(noise(LOUD));
    up(&mut rig);
    rig.wait(1_000);
    at(&rig, "model speech ends")?;
    Ok(rig)
}

/// The request went out again with the screen as it is now, and the run goes on.
fn nudged(rig: &Rig) -> bool {
    has(rig, "model words No answer came yet") && !ended(rig)
}

#[test]
fn a_model_that_never_answers_the_end_of_speech_is_asked_again_with_the_screen_at_the_limit()
-> Result<()> {
    let mut rig = speech_ended()?;
    rig.wait(13_000);
    assert!(!nudged(&rig), "{:?}", rig.log());
    rig.wait(2_000);
    assert!(nudged(&rig), "{:?}", rig.log());
    rig.said(plan("c9", vec![press(1)]));
    rig.wait(1_000);
    at(&rig, "press Save")?;
    Ok(())
}

#[test]
fn a_turn_over_while_a_plan_runs_leaves_its_exchange_open() -> Result<()> {
    let mut rig = held(desk()?)?;
    phrase(&mut rig);
    rig.said(plan("c1", vec![press(1)]));
    rig.said(Said::Ended);
    rig.captured(noise(LOUD));
    up(&mut rig);
    rig.wait(2_000);
    in_order(&rig, &["settle c1 Done", "model speech ends"])?;
    rig.said(Said::Ended);
    assert!(
        !ended(&rig),
        "the request's own turn may follow: {:?}",
        rig.kinds()
    );
    Ok(())
}

#[test]
fn a_plan_answering_a_settlement_after_the_end_of_speech_went_out_still_runs() -> Result<()> {
    let mut rig = held(desk()?)?;
    phrase(&mut rig);
    rig.said(plan("c1", vec![press(1)]));
    rig.captured(noise(LOUD));
    up(&mut rig);
    rig.wait(2_000);
    rig.said(plan("c2", vec![Step::Scroll(Scroll::Down)]));
    rig.wait(2_000);
    in_order(
        &rig,
        &["settle c1 Done", "model speech ends", "settle c2 Done"],
    )?;
    assert!(!ended(&rig), "{:?}", rig.kinds());
    Ok(())
}

#[test]
fn the_end_of_speech_replaces_a_queued_phrase_end() -> Result<()> {
    let mut rig = held(note()?)?;
    phrase(&mut rig);
    phrase(&mut rig);
    rig.captured(noise(LOUD));
    up(&mut rig);
    rig.wait(1_000);
    rig.said(Said::Ended);
    assert_eq!(count(&rig, "model pause"), 1, "{:?}", rig.log());
    at(&rig, "model speech ends")?;
    Ok(())
}

#[test]
fn a_model_still_speaking_restarts_the_answer_limit() -> Result<()> {
    let mut rig = spoke_on()?;
    rig.said(Said::Ended);
    rig.said(Said::Answering);
    for _ in 0..3 {
        rig.wait(10_000);
        rig.said(Said::Say(Text::new("Still looking".to_owned())));
    }
    rig.wait(10_000);
    assert!(!ended(&rig), "{:?}", rig.kinds());
    Ok(())
}

#[test]
fn a_key_held_long_after_a_phrase_is_answered_has_no_answer_limit() -> Result<()> {
    let mut rig = held(note()?)?;
    phrase(&mut rig);
    rig.said(Said::Ended);
    rig.wait(30_000);
    assert!(!ended(&rig), "{:?}", rig.kinds());
    Ok(())
}

#[test]
fn key_up_with_nothing_said_since_an_answered_phrase_ends_the_run_at_once() -> Result<()> {
    let mut rig = held(note()?)?;
    phrase(&mut rig);
    rig.said(Said::Ended);
    up(&mut rig);
    rig.wait(1_000);
    assert!(ended(&rig), "{:?}", rig.kinds());
    assert!(!has(&rig, "model speech ends"), "{:?}", rig.log());
    Ok(())
}

#[test]
fn a_question_to_the_person_has_no_answer_limit() -> Result<()> {
    let mut rig = speech_ended()?;
    rig.said(Said::Ask {
        question: Text::new("Which note?".to_owned()),
        choices: vec![
            Text::new("First".to_owned()),
            Text::new("Second".to_owned()),
        ],
    });
    rig.wait(30_000);
    assert!(!ended(&rig), "{:?}", rig.kinds());
    Ok(())
}

#[test]
fn a_pause_stops_the_answer_limit_and_resuming_starts_it_again() -> Result<()> {
    let mut rig = speech_ended()?;
    let run = crate::run_id(&rig)?;
    rig.command(RunCommand::Pause { run });
    rig.wait(30_000);
    assert!(!ended(&rig), "{:?}", rig.kinds());
    rig.command(RunCommand::Resume { run });
    rig.wait(1_000);
    assert!(!ended(&rig), "{:?}", rig.kinds());
    rig.wait(15_000);
    assert!(nudged(&rig), "{:?}", rig.log());
    Ok(())
}

#[test]
fn a_turn_end_right_after_a_plan_refused_for_a_changed_list_leaves_the_phrase_open() -> Result<()> {
    let mut rig = held(paged()?)?;
    phrase(&mut rig);
    rig.wait(1_000);
    rig.said(plan("c1", vec![press(1)]));
    at(
        &rig,
        "settle c1 Failed { at: 0, why: Changed } with screen of 2",
    )?;
    rig.said(Said::Ended);
    phrase(&mut rig);
    assert_eq!(count(&rig, "model pause"), 1, "{:?}", rig.log());
    rig.said(plan("c2", vec![press(2)]));
    up(&mut rig);
    rig.wait(1_000);
    at(&rig, "press Open")?;
    Ok(())
}

#[test]
fn a_turn_end_right_after_a_phrase_claimed_done_leaves_the_phrase_open() -> Result<()> {
    let mut rig = held(note()?)?;
    phrase(&mut rig);
    rig.said(Said::Done {
        summary: Text::new("Nothing yet".to_owned()),
    });
    rig.said(Said::Replied);
    phrase(&mut rig);
    rig.said(Said::Ended);
    assert_eq!(count(&rig, "model pause"), 1, "{:?}", rig.log());
    rig.said(Said::Ended);
    assert_eq!(count(&rig, "model pause"), 2, "{:?}", rig.log());
    assert!(!ended(&rig), "{:?}", rig.kinds());
    Ok(())
}

#[test]
fn a_takeover_pause_after_a_phrase_plan_never_ends_the_run_on_resume() -> Result<()> {
    let mut rig = held(note()?)?;
    phrase(&mut rig);
    rig.said(plan("c1", vec![type_in("hello")]));
    rig.wait(2_000);
    at(&rig, "settle c1 Done")?;
    rig.said(Said::Done {
        summary: Text::new("Saved".to_owned()),
    });
    rig.said(Said::Replied);
    rig.said(Said::Ended);
    rig.said(Said::Ended);
    rig.taken(Taken::PointerMoved);
    let run = crate::run_id(&rig)?;
    rig.command(RunCommand::Resume { run });
    rig.wait(1_000);
    assert!(!ended(&rig), "{:?}", rig.kinds());
    Ok(())
}

#[test]
fn a_plan_on_the_new_list_takes_the_end_a_refused_one_owed_while_a_phrase_waits() -> Result<()> {
    let mut rig = held(paged()?)?;
    phrase(&mut rig);
    rig.wait(1_000);
    rig.said(plan("c1", vec![press(1)]));
    at(
        &rig,
        "settle c1 Failed { at: 0, why: Changed } with screen of 2",
    )?;
    phrase(&mut rig);
    rig.said(plan("c2", vec![press(2)]));
    up(&mut rig);
    rig.wait(2_000);
    at(&rig, "settle c2 Done")?;
    rig.said(Said::Ended);
    at(&rig, "model speech ends")?;
    Ok(())
}

#[test]
fn only_the_models_own_output_restarts_the_answer_limit() -> Result<()> {
    let mut rig = speech_ended()?;
    rig.wait(10_000);
    rig.said(Said::Heard(Text::new("more".to_owned())));
    rig.said(Said::Used(Dollars::from_micros(1)));
    rig.said(Said::Estimated(Dollars::from_micros(1)));
    rig.wait(6_000);
    assert!(nudged(&rig), "{:?}", rig.log());
    Ok(())
}

#[test]
fn a_phrase_claimed_done_with_nothing_said_after_it_ends_the_run_as_done() -> Result<()> {
    let mut rig = held(note()?)?;
    phrase(&mut rig);
    rig.said(plan("c1", vec![type_in("hello")]));
    rig.wait(2_000);
    at(&rig, "settle c1 Done")?;
    rig.said(Said::Done {
        summary: Text::new("Saved".to_owned()),
    });
    rig.said(Said::Replied);
    up(&mut rig);
    rig.wait(1_000);
    rig.said(Said::Ended);
    assert!(!ended(&rig), "{:?}", rig.kinds());
    assert!(!has(&rig, "model speech ends"), "{:?}", rig.log());
    rig.said(Said::Ended);
    let last = rig.events().last().map(crate::fake::as_text);
    assert!(
        last.as_deref()
            .is_some_and(|last| last.contains("check: Seen")),
        "{last:?}"
    );
    Ok(())
}

#[test]
fn a_turn_end_right_after_a_busy_plan_leaves_the_end_of_speech_open() -> Result<()> {
    let mut rig = held(note()?)?;
    rig.said(Said::Ask {
        question: Text::new("Which note?".to_owned()),
        choices: vec![
            Text::new("First".to_owned()),
            Text::new("Second".to_owned()),
        ],
    });
    let (run, question) = rig
        .events()
        .into_iter()
        .find_map(|event| {
            if let RunEvent::QuestionAsked { run, question } = event {
                Some((run, question.id))
            } else {
                None
            }
        })
        .context("no question")?;
    rig.command(RunCommand::AnswerQuestion {
        run,
        question,
        answer: Answer::Choice { index: 0 },
    });
    up(&mut rig);
    rig.wait(1_000);
    at(&rig, "model speech ends")?;
    rig.said(plan("c2", vec![type_in("hello")]));
    at(&rig, "settle c2 Failed { at: 0, why: Busy(")?;
    rig.said(Said::Ended);
    assert!(!has(&rig, "model words"), "{:?}", rig.log());
    rig.said(Said::Ended);
    at(&rig, "model words First")?;
    assert!(!ended(&rig), "{:?}", rig.kinds());
    Ok(())
}

#[test]
fn words_from_the_model_never_count_as_the_answer_to_a_call_answered_at_once() -> Result<()> {
    let mut rig = held(note()?)?;
    phrase(&mut rig);
    rig.said(Said::Done {
        summary: Text::new("Nothing yet".to_owned()),
    });
    rig.said(Said::Replied);
    phrase(&mut rig);
    rig.said(Said::Say(Text::new("Go on".to_owned())));
    rig.said(Said::Ended);
    assert_eq!(count(&rig, "model pause"), 1, "{:?}", rig.log());
    rig.wait(6_000);
    assert_eq!(
        count(&rig, "model pause"),
        2,
        "the grace is over: {:?}",
        rig.log()
    );
    Ok(())
}

#[test]
fn a_later_end_drops_a_phrases_claim_to_be_done() -> Result<()> {
    let mut rig = held(note()?)?;
    phrase(&mut rig);
    rig.said(Said::Done {
        summary: Text::new("Noted".to_owned()),
    });
    rig.said(Said::Replied);
    rig.said(Said::Ended);
    rig.said(Said::Ended);
    rig.captured(noise(LOUD));
    up(&mut rig);
    rig.wait(1_000);
    at(&rig, "model speech ends")?;
    rig.said(Said::Ended);
    let last = rig.events().last().map(crate::fake::as_text);
    assert!(
        last.as_deref()
            .is_some_and(|last| last.contains("didn't catch")),
        "{last:?}"
    );
    Ok(())
}

#[test]
fn a_plan_after_a_phrases_claim_to_be_done_drops_it() -> Result<()> {
    let mut rig = held(note()?)?;
    phrase(&mut rig);
    rig.said(Said::Done {
        summary: Text::new("Noted".to_owned()),
    });
    rig.said(Said::Replied);
    rig.said(Said::Ended);
    rig.said(Said::Ended);
    rig.said(plan("c1", vec![type_in("hello")]));
    rig.wait(2_000);
    at(&rig, "settle c1 Done")?;
    up(&mut rig);
    rig.wait(1_000);
    let last = rig.events().last().map(crate::fake::as_text);
    assert!(
        last.as_deref()
            .is_some_and(|last| !last.contains("check: Seen")),
        "{last:?}"
    );
    Ok(())
}

#[test]
fn a_phrases_claim_to_be_done_after_a_changed_list_waits_for_the_end_its_reply_owes() -> Result<()>
{
    let mut rig = held(paged()?)?;
    phrase(&mut rig);
    rig.wait(1_000);
    rig.said(plan("c1", vec![press(1)]));
    at(
        &rig,
        "settle c1 Failed { at: 0, why: Changed } with screen of 2",
    )?;
    rig.said(Said::Done {
        summary: Text::new("Nothing yet".to_owned()),
    });
    rig.said(Said::Replied);
    phrase(&mut rig);
    rig.said(Said::Ended);
    assert_eq!(count(&rig, "model pause"), 1, "{:?}", rig.log());
    rig.said(Said::Ended);
    assert_eq!(count(&rig, "model pause"), 2, "{:?}", rig.log());
    Ok(())
}

/// Run 3 as the trace showed it: a phrase ends, the model plans a press while the person still
/// speaks, the key comes up, and the model then answers again and again while a step is under way.
#[test]
fn run_three_presses_at_key_up_and_each_plan_not_run_is_told_why_and_the_run_goes_on() -> Result<()>
{
    let mut rig = held(desk()?)?;
    phrase(&mut rig);
    rig.wait(440);
    rig.said(plan("c1", vec![press(1)]));
    rig.captured(noise(LOUD));
    rig.wait(200);
    rig.captured(noise(LOUD));
    for call in ["c2", "c3", "c4", "c5", "c6", "c7"] {
        rig.said(plan(call, vec![press(1)]));
        at(
            &rig,
            &format!("settle {call} Failed {{ at: 0, why: Busy(Acting) }}"),
        )?;
    }
    assert!(!has(&rig, "press"), "{:?}", rig.log());
    up(&mut rig);
    at(&rig, "press Save")?;
    assert!(!ended(&rig), "{:?}", rig.kinds());
    Ok(())
}

#[test]
fn an_unreadable_answer_while_a_step_waits_is_waited_past_and_the_step_goes_on() -> Result<()> {
    let mut rig = held(desk()?)?;
    rig.said(plan("c1", vec![press(1)]));
    rig.said(Said::Failed(ModelError::Malformed));
    assert!(!ended(&rig), "{:?}", rig.kinds());
    up(&mut rig);
    at(&rig, "press Save")?;
    Ok(())
}

#[test]
fn a_number_with_its_label_from_the_list_runs_and_with_another_label_is_refused_with_why()
-> Result<()> {
    let checked = |label: &str| Step::Press {
        target: Target::Checked {
            number: 1,
            label: Text::new(label.to_owned()),
        },
        effect: Effect::Plain,
    };
    let mut rig = held(desk()?)?;
    rig.said(plan("c1", vec![checked("Close")]));
    at(&rig, "settle c1 Failed { at: 0, why: Mismatch }")?;
    rig.said(plan("c2", vec![checked("save")]));
    up(&mut rig);
    at(&rig, "press Save")?;
    Ok(())
}
