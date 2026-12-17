mod card;
mod engine;
mod fake;
mod find;
mod halt;
mod live;
mod look;
mod loudness;
mod picked;
mod prove;
mod think;
mod voice;

use anyhow::{Context, Result};
use dove_agent::ports::{ActError, Element, ElementKind, ReadError, Seen, SpeechError, Taken};
use dove_contract::app::Permission;
use dove_contract::run::{
    Act, Answer, PauseReason, Question, Role, RunCommand, RunEvent, UnknownAnswer,
};
use dove_contract::value::{App, ConsentText, RunId};

use crate::fake::{Rig, World, app, element, rules};

fn jotter() -> Result<App> {
    app("com.example.jotter", "Jotter")
}

fn atlas() -> Result<App> {
    app("com.example.atlas", "Atlas")
}

/// Jotter is installed, Atlas is in front, and acting changes what is watched.
fn world() -> Result<World> {
    Ok(World {
        installed: vec![jotter()?],
        front: Some(atlas()?),
        changes: true,
        ..World::default()
    })
}

/// Links, so the policy for a press goes by the label's words alone.
fn showing(labels: &[&str], whole: bool) -> Result<World> {
    let elements = labels
        .iter()
        .zip(1..)
        .map(|(label, id)| element(id, Role::Link, label))
        .collect();
    Ok(World {
        seen: Some(Seen {
            elements,
            whole,
            lists: Vec::new(),
        }),
        ..world()?
    })
}

fn typing(words: &str) -> Result<(Rig, String)> {
    let field = element(5, Role::TextField, "Body");
    let mut rig = Rig::new(
        World {
            focused: Some(field),
            ..world()?
        },
        rules()?,
    );
    rig.start(&format!("type {words}"))?;
    Ok((rig, words.to_owned()))
}

/// What reached an app: reads that it can notice, and every act.
fn acts(rig: &Rig) -> Vec<String> {
    const NOTICED: [&str; 9] = [
        "open", "press", "type ", "prepare", "shortcut", "scroll", "keys", "search", "watch",
    ];
    rig.log()
        .into_iter()
        .filter(|line| NOTICED.iter().any(|start| line.starts_with(start)))
        .collect()
}

fn count(rig: &Rig, start: &str) -> usize {
    rig.log()
        .iter()
        .filter(|line| line.starts_with(start))
        .count()
}

/// The last event, as text, to check how the run ended and with what words.
fn ending(rig: &Rig) -> String {
    rig.events()
        .last()
        .map(crate::fake::as_text)
        .unwrap_or_default()
}

/// How the run's last event says it ended: "Seen", "NotSeen", "NotDone", or the event's kind.
fn check(rig: &Rig) -> String {
    let last = ending(rig);
    last.split_once("check: ")
        .and_then(|(_, rest)| rest.split([' ', '{']).next())
        .map_or_else(
            || rig.kinds().last().cloned().unwrap_or_default(),
            str::to_owned,
        )
}

fn run_id(rig: &Rig) -> Result<RunId> {
    rig.events()
        .iter()
        .find_map(|event| {
            if let RunEvent::Started { run } = event {
                Some(*run)
            } else {
                None
            }
        })
        .context("no run started")
}

fn approval(rig: &Rig) -> Result<dove_contract::value::ApprovalId> {
    rig.events()
        .iter()
        .find_map(|event| {
            if let RunEvent::ApprovalNeeded { approval, .. } = event {
                Some(approval.id)
            } else {
                None
            }
        })
        .context("no approval asked")
}

fn question(rig: &Rig) -> Result<Question> {
    rig.events()
        .iter()
        .find_map(|event| {
            if let RunEvent::QuestionAsked { question, .. } = event {
                Some(question.clone())
            } else {
                None
            }
        })
        .context("no question asked")
}

#[test]
fn one_match_in_a_cut_list_is_pressed_only_once_the_person_picks_it() -> Result<()> {
    let mut rig = Rig::new(showing(&["Save", "Load"], false)?, rules()?);
    rig.typed("press Save")?;
    let asked = question(&rig)?;
    let choices = serde_json::to_string(&asked.choices)?;
    assert!(choices.contains("\"Save, near Name, Date\""), "{choices}");
    assert!(choices.ends_with("\"None of these\"]"), "{choices}");
    assert_eq!(
        choices.matches('"').count(),
        4,
        "the match, then none: {choices}"
    );
    assert_eq!(count(&rig, "press"), 0);
    let answer = Answer::Choice { index: 0 };
    rig.command(RunCommand::AnswerQuestion {
        run: run_id(&rig)?,
        question: asked.id,
        answer,
    });
    assert_eq!(count(&rig, "press Save"), 1);
    assert!(
        ending(&rig).contains("\"kind\":\"seen\",\"what\":\"Atlas changed right after\""),
        "{}",
        ending(&rig)
    );
    Ok(())
}

#[test]
fn none_of_these_ends_the_run_with_nothing_pressed() -> Result<()> {
    let mut rig = Rig::new(showing(&["Save"], false)?, rules()?);
    rig.typed("press Save")?;
    let asked = question(&rig)?;
    let answer = Answer::Choice { index: 1 };
    rig.command(RunCommand::AnswerQuestion {
        run: run_id(&rig)?,
        question: asked.id,
        answer,
    });
    assert_eq!(count(&rig, "press"), 0);
    assert!(ending(&rig).contains("none of these"), "{}", ending(&rig));
    assert_eq!(check(&rig), "NotDone");
    Ok(())
}

#[test]
fn several_matches_in_a_cut_list_ask_and_say_there_may_be_more() -> Result<()> {
    let mut rig = Rig::new(showing(&["Save", "Save"], false)?, rules()?);
    rig.typed("press Save")?;
    assert!(question(&rig)?.text.as_str().contains("may be more"));
    let mut whole = Rig::new(showing(&["Save", "Save"], true)?, rules()?);
    whole.typed("press Save")?;
    assert!(!question(&whole)?.text.as_str().contains("may be more"));
    assert_eq!(count(&rig, "press") + count(&whole, "press"), 0);
    Ok(())
}

#[test]
fn a_typed_request_acts_and_never_shows_a_transcript() -> Result<()> {
    let mut rig = Rig::new(world()?, rules()?);
    rig.typed("open Jotter")?;
    assert_eq!(acts(&rig), ["open com.example.jotter"]);
    assert!(ending(&rig).contains("check: Seen"), "{}", ending(&rig));
    assert!(!rig.kinds().contains(&"Transcript".to_owned()));
    assert_eq!(count(&rig, "look again"), 0, "the cached list had the app");
    Ok(())
}

#[test]
fn nothing_reaches_an_app_before_the_final_words() -> Result<()> {
    let mut rig = Rig::new(world()?, rules()?);
    rig.command(RunCommand::Speak {});
    rig.hear(dove_agent::ports::Heard::Partial("open Jotter".to_owned()));
    rig.command(RunCommand::EndSpeech { keep: true });
    assert!(acts(&rig).is_empty(), "{:?}", acts(&rig));
    assert_eq!(count(&rig, "guard"), 0);
    rig.hear(dove_agent::ports::Heard::Final("open Jotter".to_owned()));
    assert_eq!(acts(&rig), ["open com.example.jotter"]);
    assert!(rig.kinds().contains(&"Transcript".to_owned()));
    Ok(())
}

#[test]
fn silence_and_unknown_words_end_with_true_reasons_and_no_act() -> Result<()> {
    let mut silent = Rig::new(world()?, rules()?);
    silent.say("", "");
    assert!(
        ending(&silent).contains("NothingHeard"),
        "{}",
        ending(&silent)
    );
    let mut unknown = Rig::new(world()?, rules()?);
    unknown.typed("make the room warmer")?;
    assert!(
        ending(&unknown).contains("SpeechNotUnderstood"),
        "{}",
        ending(&unknown)
    );
    assert!(acts(&silent).is_empty() && acts(&unknown).is_empty());
    Ok(())
}

#[test]
fn an_app_only_a_fresh_look_finds_is_opened() -> Result<()> {
    let mut rig = Rig::new(
        World {
            found_later: vec![atlas()?],
            ..world()?
        },
        rules()?,
    );
    rig.typed("open Atlas")?;
    rig.wait(1);
    assert_eq!(count(&rig, "look again"), 1);
    assert_eq!(acts(&rig), ["open com.example.atlas"]);
    let mut missing = Rig::new(world()?, rules()?);
    missing.typed("open Nowhere")?;
    missing.wait(1);
    assert!(
        ending(&missing).contains("Nothing installed"),
        "{}",
        ending(&missing)
    );
    Ok(())
}

#[test]
fn a_stop_during_the_fresh_look_opens_nothing() -> Result<()> {
    let mut rig = Rig::new(
        World {
            found_later: vec![atlas()?],
            ..world()?
        },
        rules()?,
    );
    rig.start("open Atlas")?;
    rig.command(RunCommand::Stop { run: run_id(&rig)? });
    rig.wait(1_000);
    assert!(acts(&rig).is_empty(), "{:?}", acts(&rig));
    assert!(rig.kinds().contains(&"Stopped".to_owned()));
    Ok(())
}

#[test]
fn an_app_the_computer_never_touches_is_neither_read_nor_acted_on() -> Result<()> {
    let mut front = Rig::new(
        World {
            never: vec![atlas()?],
            ..showing(&["Save"], true)?
        },
        rules()?,
    );
    front.typed("press Save")?;
    assert!(acts(&front).is_empty(), "{:?}", acts(&front));
    assert_eq!(count(&front, "visible"), 0);
    let mut opened = Rig::new(
        World {
            never: vec![jotter()?],
            ..world()?
        },
        rules()?,
    );
    opened.typed("open Jotter")?;
    assert!(acts(&opened).is_empty(), "{:?}", acts(&opened));
    Ok(())
}

#[test]
fn one_match_is_pressed_and_seen_two_ask() -> Result<()> {
    let mut one = Rig::new(showing(&["Save", "Load"], true)?, rules()?);
    one.typed("press Save")?;
    assert_eq!(
        acts(&one),
        [
            "prepare com.example.atlas",
            "watch com.example.atlas",
            "press Save"
        ]
    );
    assert!(ending(&one).contains("check: Seen"), "{}", ending(&one));
    let mut two = Rig::new(showing(&["Save", "Save"], true)?, rules()?);
    two.typed("press Save")?;
    assert!(two.kinds().contains(&"QuestionAsked".to_owned()));
    assert_eq!(count(&two, "press"), 0);
    assert_eq!(
        two.log().last().map(String::as_str),
        Some("unguard"),
        "a card stops takeover listening"
    );
    Ok(())
}

#[test]
fn a_missing_label_is_read_once_more_then_named_truly() -> Result<()> {
    let cases = [
        (
            showing(&["Load"], false)?,
            "could not read all of this window",
        ),
        (showing(&["Load"], true)?, "Nothing called"),
        (showing(&[], true)?, "shows no buttons I can read"),
        (
            World {
                prepare_error: Some(ReadError::TimedOut),
                ..showing(&[], true)?
            },
            "has not shown me its buttons yet",
        ),
    ];
    for (world, why) in cases {
        let mut rig = Rig::new(world, rules()?);
        rig.typed("press Save")?;
        assert!(
            rig.kinds().last().is_some_and(|kind| kind != "Finished"),
            "waits for a change first"
        );
        rig.wait(3_000);
        assert_eq!(count(&rig, "visible"), 2, "{why}");
        assert!(ending(&rig).contains(why), "{why}: {}", ending(&rig));
    }
    Ok(())
}

#[test]
fn an_act_that_asks_waits_for_approval_with_takeover_listening_off() -> Result<()> {
    let mut rig = Rig::new(showing(&["Send"], true)?, rules()?);
    rig.typed("press Send")?;
    assert!(rig.kinds().contains(&"ApprovalNeeded".to_owned()));
    assert_eq!(rig.log().last().map(String::as_str), Some("unguard"));
    rig.take_over();
    assert!(
        !rig.kinds().contains(&"Paused".to_owned()),
        "the card is not a takeover"
    );
    rig.command(RunCommand::Approve {
        approval: approval(&rig)?,
    });
    assert_eq!(
        count(&rig, "guard"),
        2,
        "listening starts again before the act"
    );
    assert_eq!(count(&rig, "press Send"), 1);
    assert_eq!(check(&rig), "NotSeen", "a change is no proof of a send");
    assert!(
        ending(&rig).contains("Atlas changed, but dove can't tell whether it worked"),
        "{}",
        ending(&rig)
    );
    Ok(())
}

#[test]
fn when_takeover_listening_cannot_restart_nothing_is_pressed() -> Result<()> {
    let mut rig = Rig::new(
        World {
            guard_fails_at: Some(2),
            ..showing(&["Send"], true)?
        },
        rules()?,
    );
    rig.typed("press Send")?;
    rig.command(RunCommand::Approve {
        approval: approval(&rig)?,
    });
    assert_eq!(count(&rig, "press"), 0);
    assert!(
        ending(&rig).contains("PermissionMissing"),
        "{}",
        ending(&rig)
    );
    Ok(())
}

#[test]
fn typing_goes_in_pieces_and_is_proven() -> Result<()> {
    let (mut rig, words) = typing("the quick brown fox jumps over the lazy dog, twice")?;
    rig.wait(10);
    let pieces: Vec<String> = rig
        .log()
        .iter()
        .filter_map(|line| line.strip_prefix("type ").map(str::to_owned))
        .collect();
    assert_eq!(pieces.len(), 7);
    assert!(pieces.iter().all(|piece| piece.chars().count() <= 8));
    assert_eq!(pieces.concat(), words);
    assert!(ending(&rig).contains("check: Seen"), "{}", ending(&rig));
    Ok(())
}

#[test]
fn a_takeover_after_the_first_piece_sends_no_second_piece() -> Result<()> {
    let (mut rig, _) = typing("the quick brown fox jumps over the lazy dog")?;
    rig.tick();
    assert_eq!(count(&rig, "type "), 1);
    rig.take_over();
    rig.wait(10_000);
    assert_eq!(count(&rig, "type "), 1);
    assert!(rig.kinds().contains(&"Paused".to_owned()));
    assert!(rig.log().contains(&"release keys".to_owned()));
    Ok(())
}

#[test]
fn secure_typing_from_the_password_field_being_typed_into_is_no_takeover() -> Result<()> {
    let field = Element {
        kind: ElementKind::Password,
        ..element(5, Role::TextField, "Password")
    };
    let mut rig = Rig::new(
        World {
            focused: Some(field),
            ..world()?
        },
        rules()?,
    );
    rig.start("type a made-up passphrase for this test only")?;
    rig.tick();
    rig.taken(Taken::SecureTyping(Some(atlas()?.id)));
    rig.wait(5_000);
    assert!(
        !rig.kinds().contains(&"Paused".to_owned()),
        "{:?}",
        rig.kinds()
    );
    assert_eq!(check(&rig), "Seen", "{}", ending(&rig));
    Ok(())
}

#[test]
fn secure_typing_after_a_takeover_and_resume_pauses() -> Result<()> {
    let field = Element {
        kind: ElementKind::Password,
        ..element(5, Role::TextField, "Password")
    };
    let mut rig = Rig::new(
        World {
            focused: Some(field),
            changes: false,
            ..world()?
        },
        rules()?,
    );
    rig.typed("type a made-up passphrase for this test only and then scroll down")?;
    assert_eq!(count(&rig, "scroll Down"), 1, "{:?}", rig.log());
    rig.taken(Taken::PointerMoved);
    rig.command(RunCommand::Resume { run: run_id(&rig)? });
    rig.taken(Taken::SecureTyping(Some(atlas()?.id)));
    let paused = RunEvent::Paused {
        run: run_id(&rig)?,
        reason: PauseReason::SecureTyping {},
    };
    assert!(rig.events().contains(&paused), "{:?}", rig.kinds());
    Ok(())
}

#[test]
fn secure_typing_after_a_press_pauses() -> Result<()> {
    let field = Element {
        kind: ElementKind::Password,
        ..element(5, Role::TextField, "Password")
    };
    let mut rig = Rig::new(
        World {
            focused: Some(field),
            changes: false,
            ..showing(&["Next"], true)?
        },
        rules()?,
    );
    rig.typed("type a made-up passphrase and then press Next")?;
    assert_eq!(count(&rig, "press Next"), 1, "{:?}", rig.log());
    rig.taken(Taken::SecureTyping(Some(atlas()?.id)));
    let paused = RunEvent::Paused {
        run: run_id(&rig)?,
        reason: PauseReason::SecureTyping {},
    };
    assert!(rig.events().contains(&paused), "{:?}", rig.kinds());
    Ok(())
}

/// Types a made-up passphrase into Atlas's password field, then `then`; gives whether secure typing
/// Atlas then holds pauses the run.
fn secure_typing_after(then: &str, world: World) -> Result<bool> {
    let field = Element {
        kind: ElementKind::Password,
        ..element(5, Role::TextField, "Password")
    };
    let mut rig = Rig::new(
        World {
            focused: Some(field),
            changes: false,
            ..world
        },
        rules()?,
    );
    rig.typed(&format!("type a made-up passphrase and then {then}"))?;
    if let Ok(approval) = approval(&rig) {
        rig.command(RunCommand::Approve { approval });
    }
    rig.wait(300);
    rig.taken(Taken::SecureTyping(Some(atlas()?.id)));
    let paused = RunEvent::Paused {
        run: run_id(&rig)?,
        reason: PauseReason::SecureTyping {},
    };
    Ok(rig.events().contains(&paused))
}

#[test]
fn secure_typing_after_an_open_pauses() -> Result<()> {
    assert!(secure_typing_after(
        "open Jotter and then scroll down",
        world()?
    )?);
    Ok(())
}

#[test]
fn secure_typing_after_a_web_search_pauses() -> Result<()> {
    let then = "search the web for weather today and then scroll down";
    assert!(secure_typing_after(then, world()?)?);
    Ok(())
}

/// The model types a made-up passphrase into Atlas's password field, then `then`; gives whether secure typing Atlas then holds pauses the run.
fn secure_typing_after_planned(then: dove_agent::ports::Step) -> Result<bool> {
    use dove_agent::ports::{CallId, Entry, Said, Step, Text};
    let field = Element {
        kind: ElementKind::Password,
        ..element(5, Role::TextField, "Password")
    };
    let world = World {
        focused: Some(field),
        changes: false,
        ..world()?
    };
    let mut rig = Rig::thinking(world, rules()?);
    rig.typed("sign in")?;
    rig.said(Said::Ready);
    rig.said(Said::Plan {
        call: CallId::new("c1".to_owned()),
        steps: vec![
            Step::Type {
                target: Entry::Focused,
                words: Text::new("made-up passphrase".to_owned()),
            },
            then,
        ],
    });
    if let Ok(approval) = approval(&rig) {
        rig.command(RunCommand::Approve { approval });
    }
    rig.wait(300);
    rig.taken(Taken::SecureTyping(Some(atlas()?.id)));
    let paused = RunEvent::Paused {
        run: run_id(&rig)?,
        reason: PauseReason::SecureTyping {},
    };
    Ok(rig.events().contains(&paused))
}

#[test]
fn secure_typing_after_a_shortcut_pauses() -> Result<()> {
    let back = dove_agent::ports::Step::Shortcut(dove_agent::ports::Shortcut::Back);
    assert!(secure_typing_after_planned(back)?);
    Ok(())
}

#[test]
fn secure_typing_after_return_pauses() -> Result<()> {
    let back = dove_agent::ports::Step::Return {
        target: dove_agent::ports::Entry::Focused,
        effect: dove_agent::ports::Effect::Plain,
    };
    assert!(secure_typing_after_planned(back)?);
    Ok(())
}

#[test]
fn secure_typing_after_focusing_a_plain_field_pauses() -> Result<()> {
    let body = element(7, Role::TextField, "Body");
    let world = World {
        seen: Some(Seen {
            elements: vec![body],
            whole: true,
            lists: Vec::new(),
        }),
        ..world()?
    };
    assert!(secure_typing_after(
        "press Body and then scroll down",
        world
    )?);
    Ok(())
}

#[test]
fn secure_typing_from_the_password_field_after_resuming_typing_is_no_takeover() -> Result<()> {
    let mut rig = typing_a_password()?;
    rig.tick();
    rig.taken(Taken::PointerMoved);
    rig.world().secure_typing = Some(atlas()?.id);
    rig.command(RunCommand::Resume { run: run_id(&rig)? });
    rig.wait(5_000);
    let secured = RunEvent::Paused {
        run: run_id(&rig)?,
        reason: PauseReason::SecureTyping {},
    };
    assert!(!rig.events().contains(&secured), "{:?}", rig.kinds());
    assert!(ending(&rig).contains("check: Seen"), "{}", ending(&rig));
    Ok(())
}

fn typing_a_password() -> Result<Rig> {
    let field = Element {
        kind: ElementKind::Password,
        ..element(5, Role::TextField, "Password")
    };
    let mut rig = Rig::new(
        World {
            focused: Some(field),
            ..world()?
        },
        rules()?,
    );
    rig.start("type a made-up passphrase for this test only")?;
    Ok(rig)
}

#[test]
fn secure_typing_held_by_another_app_while_typing_a_password_pauses() -> Result<()> {
    let mut rig = typing_a_password()?;
    rig.tick();
    rig.taken(Taken::SecureTyping(Some(jotter()?.id)));
    let paused = RunEvent::Paused {
        run: run_id(&rig)?,
        reason: PauseReason::SecureTyping {},
    };
    assert!(rig.events().contains(&paused), "{:?}", rig.kinds());
    Ok(())
}

#[test]
fn typed_words_are_kept_only_as_a_hash_in_the_steps_tried() -> Result<()> {
    let rig = typing_a_password()?;
    let kept = rig.kept();
    assert!(kept.contains("Type("), "{kept}");
    assert!(!kept.contains("made-up"), "{kept}");
    Ok(())
}

#[test]
fn searched_words_are_kept_only_as_a_hash_in_the_steps_tried() -> Result<()> {
    let mut rig = Rig::new(world()?, rules()?);
    rig.start("search the web for made-up-query")?;
    let kept = rig.kept();
    assert!(kept.contains("SearchWeb("), "{kept}");
    assert!(!kept.contains("made-up"), "{kept}");
    Ok(())
}

#[test]
fn secure_typing_while_typing_into_a_plain_field_pauses() -> Result<()> {
    let (mut rig, _) = typing("the quick brown fox jumps over the lazy dog")?;
    rig.tick();
    rig.taken(Taken::SecureTyping(Some(atlas()?.id)));
    rig.wait(5_000);
    assert_eq!(count(&rig, "type "), 1);
    let paused = RunEvent::Paused {
        run: run_id(&rig)?,
        reason: PauseReason::SecureTyping {},
    };
    assert!(rig.events().contains(&paused), "{:?}", rig.kinds());
    Ok(())
}

#[test]
fn a_field_that_changed_after_judging_gets_nothing() -> Result<()> {
    let field = element(5, Role::TextField, "Body");
    let world = World {
        focused: Some(field),
        type_error: Some(ActError::Changed),
        ..world()?
    };
    let mut rig = Rig::new(world, rules()?);
    rig.typed("type hello")?;
    rig.wait(10);
    assert_eq!(count(&rig, "type "), 0);
    assert_eq!(check(&rig), "NotDone", "{}", ending(&rig));
    Ok(())
}

#[test]
fn stop_at_any_point_ends_the_run_and_lets_keys_go() -> Result<()> {
    let mut speaking = Rig::new(world()?, rules()?);
    speaking.command(RunCommand::Speak {});
    speaking.command(RunCommand::Stop {
        run: run_id(&speaking)?,
    });
    assert!(speaking.log().contains(&"cancel speech".to_owned()));
    let mut asking = Rig::new(showing(&["Send"], true)?, rules()?);
    asking.typed("press Send")?;
    asking.command(RunCommand::Stop {
        run: run_id(&asking)?,
    });
    let (mut typing, _) = typing("the quick brown fox jumps over the lazy dog")?;
    typing.tick();
    typing.command(RunCommand::Stop {
        run: run_id(&typing)?,
    });
    typing.wait(10_000);
    for rig in [&speaking, &asking, &typing] {
        assert_eq!(rig.kinds().last().map(String::as_str), Some("Stopped"));
        assert_eq!(count(rig, "press"), 0);
    }
    assert_eq!(count(&typing, "type "), 1);
    assert!(
        [&asking, &typing]
            .iter()
            .all(|rig| rig.log().contains(&"release keys".to_owned()))
    );
    Ok(())
}

#[test]
fn the_first_failed_part_ends_the_chain() -> Result<()> {
    let mut rig = Rig::new(showing(&["Load"], true)?, rules()?);
    rig.typed("press Save and then press Load")?;
    rig.wait(3_000);
    assert_eq!(count(&rig, "press"), 0);
    assert!(ending(&rig).contains("Nothing called"), "{}", ending(&rig));
    Ok(())
}

#[test]
fn no_effect_in_time_is_unknown_after_approval_and_never_pressed_twice() -> Result<()> {
    let mut approved = Rig::new(
        World {
            changes: false,
            ..showing(&["Send"], true)?
        },
        rules()?,
    );
    approved.typed("press Send")?;
    approved.command(RunCommand::Approve {
        approval: approval(&approved)?,
    });
    approved.wait(5_000);
    assert_eq!(
        approved.kinds().last().map(String::as_str),
        Some("ResultUnknown")
    );
    let mut plain = Rig::new(
        World {
            changes: false,
            ..showing(&["Save"], true)?
        },
        rules()?,
    );
    plain.typed("press Save")?;
    plain.wait(5_000);
    assert!(
        ending(&plain).contains("check: NotSeen"),
        "{}",
        ending(&plain)
    );
    assert_eq!(count(&approved, "press") + count(&plain, "press"), 2);
    Ok(())
}

#[test]
fn a_slow_prepare_still_leaves_the_read_and_the_proof_their_own_time() -> Result<()> {
    let mut rig = Rig::new(
        World {
            prepare_ms: 2_500,
            ..showing(&["Save"], true)?
        },
        rules()?,
    );
    rig.typed("press Save")?;
    assert_eq!(count(&rig, "press Save"), 1);
    assert!(ending(&rig).contains("check: Seen"), "{}", ending(&rig));
    Ok(())
}

#[test]
fn changes_from_before_the_press_are_not_its_proof() -> Result<()> {
    let mut rig = Rig::new(
        World {
            loading: true,
            changes: false,
            ..showing(&["Save"], true)?
        },
        rules()?,
    );
    rig.typed("press Save")?;
    rig.wait(5_000);
    assert_eq!(count(&rig, "press"), 1);
    assert!(ending(&rig).contains("check: NotSeen"), "{}", ending(&rig));
    Ok(())
}

#[test]
fn a_takeover_heard_before_the_card_does_not_pause_it() -> Result<()> {
    let mut rig = Rig::new(
        World {
            moved_while_reading: true,
            ..showing(&["Send"], true)?
        },
        rules()?,
    );
    rig.typed("press Send")?;
    assert!(rig.kinds().contains(&"ApprovalNeeded".to_owned()));
    assert!(!rig.kinds().contains(&"Paused".to_owned()));
    Ok(())
}

#[test]
fn words_from_a_cancelled_recording_never_reach_the_next_run() -> Result<()> {
    let mut rig = Rig::new(world()?, rules()?);
    rig.command(RunCommand::Speak {});
    rig.command(RunCommand::Stop { run: run_id(&rig)? });
    rig.command(RunCommand::Speak {});
    rig.hear_from(0, dove_agent::ports::Heard::Final("open Jotter".to_owned()));
    rig.wait(1_000);
    assert!(acts(&rig).is_empty(), "{:?}", acts(&rig));
    Ok(())
}

#[test]
fn another_app_in_front_after_a_card_or_a_pause_stops_the_step() -> Result<()> {
    let mut carded = Rig::new(showing(&["Send"], true)?, rules()?);
    carded.typed("press Send")?;
    carded.world().front = Some(jotter()?);
    carded.command(RunCommand::Approve {
        approval: approval(&carded)?,
    });
    assert_eq!(count(&carded, "press"), 0);
    let (mut paused, _) = typing("the quick brown fox jumps over the lazy dog")?;
    paused.tick();
    paused.take_over();
    paused.world().front = Some(jotter()?);
    paused.command(RunCommand::Resume {
        run: run_id(&paused)?,
    });
    paused.wait(1_000);
    assert_eq!(count(&paused, "type "), 1);
    for rig in [&carded, &paused] {
        assert!(
            ending(rig).contains("Another app is in front"),
            "{}",
            ending(rig)
        );
    }
    Ok(())
}

#[test]
fn typed_text_is_proven_by_one_more_folded_match_than_before() -> Result<()> {
    let field = element(5, Role::TextField, "Body");
    let held = World {
        focused: Some(field.clone()),
        typed: "buy milk".to_owned(),
        swallow: true,
        ..world()?
    };
    let mut swallowed = Rig::new(held, rules()?);
    swallowed.typed("type buy milk")?;
    swallowed.wait(3_000);
    assert!(
        ending(&swallowed).contains("check: NotSeen"),
        "{}",
        ending(&swallowed)
    );
    let mut capital = Rig::new(
        World {
            focused: Some(field),
            capitalize: true,
            ..world()?
        },
        rules()?,
    );
    capital.typed("type buy milk")?;
    capital.wait(3_000);
    assert!(
        ending(&capital).contains("check: Seen"),
        "{}",
        ending(&capital)
    );
    Ok(())
}

#[test]
fn a_takeover_while_an_app_opens_waits_and_then_sees_it() -> Result<()> {
    let mut rig = Rig::new(
        World {
            slow_open: 3,
            ..world()?
        },
        rules()?,
    );
    rig.typed("open Jotter")?;
    rig.take_over();
    assert!(rig.kinds().contains(&"Paused".to_owned()));
    rig.wait(1_000);
    rig.command(RunCommand::Resume { run: run_id(&rig)? });
    rig.wait(1_000);
    assert!(ending(&rig).contains("check: Seen"), "{}", ending(&rig));
    Ok(())
}

#[test]
fn an_ending_after_some_pieces_says_how_many_characters_went_in() -> Result<()> {
    let field = element(5, Role::TextField, "Body");
    let world = World {
        focused: Some(field),
        type_fails_after: Some(1),
        ..world()?
    };
    let mut failed = Rig::new(world, rules()?);
    failed.typed("type the quick brown fox jumps over the lazy dog")?;
    failed.wait(1_000);
    assert!(
        ending(&failed).contains("Typed 8 of 43 characters"),
        "{}",
        ending(&failed)
    );
    assert_eq!(check(&failed), "NotDone");
    let (mut stopped, _) = typing("the quick brown fox jumps over the lazy dog")?;
    stopped.tick();
    stopped.command(RunCommand::Stop {
        run: run_id(&stopped)?,
    });
    assert!(
        ending(&stopped).contains("Typed 8 of 43 characters"),
        "{}",
        ending(&stopped)
    );
    Ok(())
}

#[test]
fn approving_while_paused_carries_on_first() -> Result<()> {
    let mut rig = Rig::new(showing(&["Send"], true)?, rules()?);
    rig.typed("press Send")?;
    rig.command(RunCommand::Pause { run: run_id(&rig)? });
    rig.command(RunCommand::Approve {
        approval: approval(&rig)?,
    });
    assert!(rig.kinds().contains(&"Resumed".to_owned()));
    assert_eq!(count(&rig, "press Send"), 1);
    Ok(())
}

#[test]
fn nothing_is_pressed_while_paused_even_when_the_app_changes() -> Result<()> {
    let mut rig = Rig::new(showing(&["Load"], true)?, rules()?);
    rig.typed("press Save")?;
    rig.take_over();
    rig.world().seen = Some(Seen {
        elements: vec![element(1, Role::Link, "Save")],
        whole: true,
        lists: Vec::new(),
    });
    rig.change();
    rig.wait(5_000);
    assert_eq!(count(&rig, "press"), 0, "paused");
    rig.command(RunCommand::Resume { run: run_id(&rig)? });
    rig.wait(1_000);
    assert_eq!(count(&rig, "press Save"), 1);
    Ok(())
}

#[test]
fn a_stop_or_a_takeover_during_the_read_ends_with_no_press() -> Result<()> {
    let first_run = RunId::new(uuid::Uuid::from_u64_pair(7, 1));
    let stop = dove_agent::run::Event::Command(RunCommand::Stop { run: first_run });
    let mut stopped = Rig::new(
        World {
            during_read: Some(stop),
            ..showing(&["Save"], true)?
        },
        rules()?,
    );
    stopped.typed("press Save")?;
    assert_eq!(stopped.kinds().last().map(String::as_str), Some("Stopped"));
    let mut taken = Rig::new(
        World {
            moved_while_reading: true,
            ..showing(&["Save"], true)?
        },
        rules()?,
    );
    taken.typed("press Save")?;
    assert!(taken.kinds().contains(&"Paused".to_owned()));
    assert_eq!(count(&stopped, "press") + count(&taken, "press"), 0);
    Ok(())
}

#[test]
fn a_step_works_in_the_app_in_front_when_it_begins() -> Result<()> {
    let mut rig = Rig::new(showing(&["Save"], true)?, rules()?);
    rig.command(RunCommand::Speak {});
    rig.world().front = Some(jotter()?);
    rig.command(RunCommand::EndSpeech { keep: true });
    rig.hear(dove_agent::ports::Heard::Final("press Save".to_owned()));
    assert!(
        rig.log().contains(&"visible com.example.jotter".to_owned()),
        "{:?}",
        rig.log()
    );
    assert!(!rig.log().contains(&"visible com.example.atlas".to_owned()));
    Ok(())
}

#[test]
fn listening_is_said_only_once_the_microphone_is_open() -> Result<()> {
    let mut open = Rig::new(world()?, rules()?);
    open.command(RunCommand::Speak {});
    assert!(open.kinds().contains(&"Listening".to_owned()));
    let mut off = Rig::new(
        World {
            speech_error: Some(SpeechError::Unavailable),
            ..world()?
        },
        rules()?,
    );
    off.command(RunCommand::Speak {});
    assert!(
        !off.kinds().contains(&"Listening".to_owned()),
        "{:?}",
        off.kinds()
    );
    Ok(())
}

#[test]
fn typing_into_a_field_that_could_not_be_read_first_is_not_called_seen() -> Result<()> {
    let field = element(5, Role::TextField, "Body");
    let world = World {
        focused: Some(field),
        typed: "buy milk".to_owned(),
        swallow: true,
        unread_once: true,
        ..world()?
    };
    let mut rig = Rig::new(world, rules()?);
    rig.typed("type buy milk")?;
    rig.wait(3_000);
    assert!(ending(&rig).contains("not checked"), "{}", ending(&rig));
    Ok(())
}

#[test]
fn a_label_said_with_on_the_or_button_is_found_only_when_the_exact_words_are_not() -> Result<()> {
    let mut plain = Rig::new(showing(&["Save", "Load"], true)?, rules()?);
    plain.typed("click on the Save button")?;
    assert_eq!(count(&plain, "press"), 1);
    assert_eq!(count(&plain, "press Save"), 1);
    let mut exact = Rig::new(showing(&["Save", "On Save"], true)?, rules()?);
    exact.typed("click on Save")?;
    assert_eq!(count(&exact, "press On Save"), 1);
    assert_eq!(count(&exact, "press"), 1);
    let mut near = Rig::new(showing(&["Save"], true)?, rules()?);
    near.typed("click on the Sav button")?;
    near.wait(3_000);
    assert_eq!(count(&near, "press"), 0);
    Ok(())
}

#[test]
fn every_ending_where_nothing_was_done_says_not_done() -> Result<()> {
    let mut missing = Rig::new(showing(&["Save"], true)?, rules()?);
    missing.typed("press Load")?;
    missing.wait(3_000);
    let mut absent = Rig::new(world()?, rules()?);
    absent.typed("open Zebra")?;
    let mut nobody = Rig::new(
        World {
            front: None,
            ..showing(&["Save"], true)?
        },
        rules()?,
    );
    nobody.typed("press Save")?;
    let mut gone = Rig::new(world()?, rules()?);
    gone.typed("press Save")?;
    let mut excluded_rules = rules()?;
    excluded_rules.excluded_apps.push(atlas()?);
    let mut excluded = Rig::new(showing(&["Save"], true)?, excluded_rules);
    excluded.typed("press Save")?;
    for rig in [&missing, &absent, &nobody, &gone, &excluded] {
        assert_eq!(check(rig), "NotDone", "{}", ending(rig));
        assert_eq!(count(rig, "press") + count(rig, "open"), 0);
    }
    for rig in [&missing, &absent, &nobody, &gone] {
        assert!(ending(rig).contains("reason: Missed }"), "{}", ending(rig));
    }
    assert!(
        ending(&excluded).contains("reason: Refused }"),
        "{}",
        ending(&excluded)
    );
    Ok(())
}

#[test]
fn a_button_whose_words_do_not_say_it_is_harmless_asks_first() -> Result<()> {
    let buttons = vec![
        element(1, Role::Button, "Save"),
        element(2, Role::Button, "New Note"),
    ];
    let shown = World {
        seen: Some(Seen {
            elements: buttons,
            whole: true,
            lists: Vec::new(),
        }),
        ..world()?
    };
    let mut save = Rig::new(shown, rules()?);
    save.typed("press Save")?;
    assert_eq!(
        save.kinds().last().map(String::as_str),
        Some("ApprovalNeeded")
    );
    assert_eq!(count(&save, "press"), 0);
    let buttons = vec![element(2, Role::Button, "New Note")];
    let fresh = World {
        seen: Some(Seen {
            elements: buttons,
            whole: true,
            lists: Vec::new(),
        }),
        ..world()?
    };
    let mut new = Rig::new(fresh, rules()?);
    new.typed("press New Note")?;
    assert_eq!(count(&new, "press New Note"), 1);
    Ok(())
}

#[test]
fn a_field_that_gets_the_keyboard_after_the_app_changes_is_typed_into() -> Result<()> {
    let mut late = Rig::new(world()?, rules()?);
    late.typed("type hi")?;
    assert_eq!(count(&late, "type "), 0);
    late.world().focused = Some(element(5, Role::TextField, "Body"));
    late.change();
    assert_eq!(count(&late, "type "), 1, "{:?}", late.log());
    let mut never = Rig::new(world()?, rules()?);
    never.typed("type hi")?;
    never.wait(3_000);
    assert_eq!(count(&never, "focused"), 2);
    assert_eq!(check(&never), "NotDone", "{}", ending(&never));
    Ok(())
}

#[test]
fn words_that_need_the_unreadable_menus_say_which_permission_is_off() -> Result<()> {
    let denied = Some(ReadError::NotAllowed(Permission::Accessibility));
    let mut rig = Rig::new(
        World {
            menus_error: denied,
            ..world()?
        },
        rules()?,
    );
    rig.typed("new note")?;
    assert!(
        ending(&rig).contains("PermissionMissing { permission: Accessibility }"),
        "{}",
        ending(&rig)
    );
    let mut known = Rig::new(
        World {
            menus_error: denied,
            ..world()?
        },
        rules()?,
    );
    known.typed("open Jotter")?;
    assert_eq!(count(&known, "open com.example.jotter"), 1);
    Ok(())
}

#[test]
fn speech_that_cannot_start_and_an_element_that_cannot_be_pressed_say_why() -> Result<()> {
    let rules = rules()?;
    let endings = [
        SpeechError::NoModel,
        SpeechError::Unavailable,
        SpeechError::TurnedOff,
    ]
    .map(|error| {
        let world = World {
            speech_error: Some(error),
            ..World::default()
        };
        let mut rig = Rig::new(world, rules.clone());
        rig.command(RunCommand::Speak {});
        ending(&rig)
    });
    assert!(endings[0].contains("SpeechModelMissing"), "{}", endings[0]);
    assert!(endings[1].contains("SpeechUnavailable"), "{}", endings[1]);
    assert!(endings[2].contains("SpeechTurnedOff"), "{}", endings[2]);
    let world = World {
        press_error: Some(ActError::NotPressable),
        ..showing(&["Save"], true)?
    };
    let mut rig = Rig::new(world, rules);
    rig.typed("press Save")?;
    assert_eq!(check(&rig), "NotDone", "{}", ending(&rig));
    assert!(
        ending(&rig).contains("That cannot be pressed"),
        "{}",
        ending(&rig)
    );
    Ok(())
}

#[test]
fn saying_it_happened_while_paused_carries_on_once_listening_is_back() -> Result<()> {
    let world = World {
        changes: false,
        ..showing(&["Send", "Load"], true)?
    };
    let mut rig = Rig::new(world, rules()?);
    rig.typed("press Send and press Load")?;
    rig.command(RunCommand::Approve {
        approval: approval(&rig)?,
    });
    rig.wait(5_000);
    let step = rig
        .events()
        .iter()
        .find_map(|event| {
            if let RunEvent::ResultUnknown { step, .. } = event {
                Some(*step)
            } else {
                None
            }
        })
        .context("no unknown result")?;
    rig.take_over();
    let guards = count(&rig, "guard");
    rig.command(RunCommand::AnswerUnknown {
        run: run_id(&rig)?,
        step,
        answer: UnknownAnswer::Happened,
    });
    assert!(
        rig.kinds().contains(&"Resumed".to_owned()),
        "{:?}",
        rig.kinds()
    );
    assert_eq!(
        count(&rig, "guard"),
        guards + 1,
        "listening starts again first"
    );
    assert_eq!(count(&rig, "press Load"), 1);
    Ok(())
}

#[test]
fn a_pointer_move_after_approving_is_the_hand_leaving_not_a_takeover() -> Result<()> {
    let world = World {
        changes: false,
        ..showing(&["Send"], true)?
    };
    let mut moved = Rig::new(world, rules()?);
    moved.typed("press Send")?;
    moved.command(RunCommand::Approve {
        approval: approval(&moved)?,
    });
    moved.taken(Taken::PointerMoved);
    assert!(
        !moved.kinds().contains(&"Paused".to_owned()),
        "{:?}",
        moved.kinds()
    );
    moved.change();
    assert!(
        ending(&moved).contains("changed, but"),
        "{}",
        ending(&moved)
    );
    let world = World {
        changes: false,
        ..showing(&["Send"], true)?
    };
    let mut clicked = Rig::new(world, rules()?);
    clicked.typed("press Send")?;
    clicked.command(RunCommand::Approve {
        approval: approval(&clicked)?,
    });
    clicked.take_over();
    assert!(clicked.kinds().contains(&"Paused".to_owned()));
    let (mut typing, _) = typing("the quick brown fox jumps over the lazy dog")?;
    typing.tick();
    typing.taken(Taken::PointerMoved);
    assert!(
        typing.kinds().contains(&"Paused".to_owned()),
        "no card was settled"
    );
    Ok(())
}

#[test]
fn an_approval_shows_its_target_first_and_carries_the_words_it_sends() -> Result<()> {
    let world = World {
        focused: Some(element(5, Role::TextField, "Body")),
        ..showing(&["Send"], true)?
    };
    let mut rig = Rig::new(world, rules()?);
    rig.typed("type hello and press Send")?;
    let kinds = rig.kinds();
    let asked = kinds.iter().position(|kind| kind == "ApprovalNeeded");
    let shown = kinds.iter().position(|kind| kind == "Annotation");
    assert!(shown.is_some() && shown < asked, "{kinds:?}");
    let words = rig.events().iter().find_map(|event| {
        if let RunEvent::ApprovalNeeded { approval, .. } = event
            && let Act::Send { words, .. } = &approval.act
        {
            Some(words.clone())
        } else {
            None
        }
    });
    let hello = ConsentText::try_from("hello".to_owned()).ok();
    assert!(words == Some(hello), "the card names the words it sends");
    Ok(())
}

#[test]
fn a_pointer_move_in_the_step_after_a_settled_card_is_a_takeover_again() -> Result<()> {
    let world = World {
        changes: false,
        ..showing(&["Save", "Load"], false)?
    };
    let mut rig = Rig::new(world, rules()?);
    rig.typed("press Save and type hello")?;
    let asked = question(&rig)?;
    rig.command(RunCommand::AnswerQuestion {
        run: run_id(&rig)?,
        question: asked.id,
        answer: Answer::Choice { index: 0 },
    });
    assert_eq!(count(&rig, "press Save"), 1);
    rig.taken(Taken::PointerMoved);
    assert!(
        !rig.kinds().contains(&"Paused".to_owned()),
        "{:?}",
        rig.kinds()
    );
    rig.change();
    assert_eq!(
        count(&rig, "focused"),
        1,
        "the second step is under way: {:?}",
        rig.log()
    );
    rig.taken(Taken::PointerMoved);
    assert!(
        rig.kinds().contains(&"Paused".to_owned()),
        "{:?}",
        rig.kinds()
    );
    Ok(())
}

#[test]
fn the_keyboard_field_is_read_again_on_each_change_until_the_limit() -> Result<()> {
    let mut rig = Rig::new(world()?, rules()?);
    rig.typed("type hi")?;
    rig.change();
    assert_eq!(count(&rig, "type "), 0);
    rig.world().focused = Some(element(5, Role::TextField, "Body"));
    rig.change();
    assert_eq!(count(&rig, "type "), 1, "{:?}", rig.log());
    Ok(())
}

#[test]
fn saying_it_happened_while_paused_does_not_go_on_in_another_app() -> Result<()> {
    let world = World {
        changes: false,
        ..showing(&["Send", "Load"], true)?
    };
    let mut rig = Rig::new(world, rules()?);
    rig.typed("press Send and press Load")?;
    rig.command(RunCommand::Approve {
        approval: approval(&rig)?,
    });
    rig.wait(5_000);
    let step = rig
        .events()
        .iter()
        .find_map(|event| {
            if let RunEvent::ResultUnknown { step, .. } = event {
                Some(*step)
            } else {
                None
            }
        })
        .context("no unknown result")?;
    rig.take_over();
    rig.world().front = Some(jotter()?);
    rig.command(RunCommand::AnswerUnknown {
        run: run_id(&rig)?,
        step,
        answer: UnknownAnswer::Happened,
    });
    assert_eq!(count(&rig, "press Load"), 0);
    assert!(
        ending(&rig).contains("Another app is in front now"),
        "{}",
        ending(&rig)
    );
    Ok(())
}

#[test]
fn an_approved_act_that_changed_the_app_goes_no_further_and_claims_nothing() -> Result<()> {
    let mut rig = Rig::new(showing(&["Send", "Load"], true)?, rules()?);
    rig.typed("press Send and press Load")?;
    rig.command(RunCommand::Approve {
        approval: approval(&rig)?,
    });
    rig.wait(100);
    assert_eq!(count(&rig, "press Send"), 1, "{:?}", rig.log());
    assert_eq!(count(&rig, "press Load"), 0, "{:?}", rig.log());
    assert!(
        !rig.kinds().contains(&"ResultUnknown".to_owned()),
        "{:?}",
        rig.kinds()
    );
    assert_eq!(check(&rig), "NotSeen", "{}", ending(&rig));
    assert!(
        ending(&rig).contains("can't tell whether it worked"),
        "{}",
        ending(&rig)
    );
    Ok(())
}

#[test]
fn an_approved_act_that_shows_no_change_waits_as_long_as_an_opening_before_asking() -> Result<()> {
    let mut rig = Rig::new(
        World {
            changes: false,
            ..showing(&["Send"], true)?
        },
        rules()?,
    );
    rig.typed("press Send")?;
    rig.command(RunCommand::Approve {
        approval: approval(&rig)?,
    });
    rig.wait(4_000);
    assert!(
        !rig.kinds().contains(&"ResultUnknown".to_owned()),
        "{:?}",
        rig.kinds()
    );
    rig.wait(1_500);
    assert_eq!(
        rig.kinds().last().map(String::as_str),
        Some("ResultUnknown")
    );
    Ok(())
}

#[test]
fn an_element_that_offers_no_press_ends_before_any_card() -> Result<()> {
    let text = Element {
        pressable: false,
        ..element(1, Role::Other, "Send")
    };
    let world = World {
        seen: Some(Seen {
            elements: vec![text],
            whole: true,
            lists: Vec::new(),
        }),
        ..world()?
    };
    let mut rig = Rig::new(world, rules()?);
    rig.typed("press Send")?;
    assert!(
        !rig.kinds().contains(&"ApprovalNeeded".to_owned()),
        "{:?}",
        rig.kinds()
    );
    assert_eq!(count(&rig, "press Send"), 0);
    assert!(
        ending(&rig).contains("That cannot be pressed"),
        "{}",
        ending(&rig)
    );
    assert_eq!(check(&rig), "NotDone");
    Ok(())
}

fn field_world(elsewhere: bool) -> Result<World> {
    let body = Element {
        pressable: false,
        ..element(5, Role::TextField, "Body")
    };
    Ok(World {
        seen: Some(Seen {
            elements: vec![body],
            whole: true,
            lists: Vec::new(),
        }),
        focus_elsewhere: elsewhere,
        ..world()?
    })
}

#[test]
fn a_field_that_offers_no_press_is_focused_and_takes_the_words() -> Result<()> {
    let mut rig = Rig::new(field_world(false)?, rules()?);
    rig.typed("press Body and type hello")?;
    rig.wait(100);
    assert_eq!(count(&rig, "press"), 0, "{:?}", rig.log());
    assert_eq!(count(&rig, "focus Body"), 1, "{:?}", rig.log());
    assert_eq!(count(&rig, "type hello"), 1, "{:?}", rig.log());
    Ok(())
}

#[test]
fn a_focus_that_lands_elsewhere_types_nothing() -> Result<()> {
    let mut rig = Rig::new(field_world(true)?, rules()?);
    rig.typed("press Body and type hello")?;
    rig.wait(5_000);
    assert_eq!(count(&rig, "type "), 0, "{:?}", rig.log());
    assert_eq!(check(&rig), "NotDone", "{}", ending(&rig));
    Ok(())
}
