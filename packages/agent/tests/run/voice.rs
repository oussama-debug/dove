use anyhow::{Context, Result};
use dove_agent::ports::{
    CallId, Captured, Effect, MicrophoneError, ModelError, Said, Seen, Step, Target, Text,
};
use dove_agent::run::Event;
use dove_contract::run::{Role, RunCommand, RunEvent, TranscriptStage};

use crate::fake::{Rig, World, app, element, rules};

/// Jotter is in front showing a link "Save"; the model hears sound and a microphone is there.
pub fn desk() -> Result<World> {
    let jotter = app("com.example.jotter", "Jotter")?;
    Ok(World {
        installed: vec![jotter.clone()],
        front: Some(jotter),
        seen: Some(Seen {
            elements: vec![element(1, Role::Link, "Save")],
            whole: true,
            lists: Vec::new(),
        }),
        changes: true,
        hears: true,
        ..World::default()
    })
}

/// A still room: faint, as a real microphone never gives exact silence.
pub fn sound() -> Captured {
    Captured::Sound(20_i16.to_le_bytes().repeat(2))
}

/// Where the first log line that starts so stands.
pub fn at(rig: &Rig, start: &str) -> Result<usize> {
    rig.log()
        .iter()
        .position(|line| line.starts_with(start))
        .with_context(|| format!("no “{start}” in {:?}", rig.log()))
}

pub fn has(rig: &Rig, start: &str) -> bool {
    rig.log().iter().any(|line| line.starts_with(start))
}

pub fn in_order(rig: &Rig, starts: &[&str]) -> Result<()> {
    let places = starts
        .iter()
        .map(|start| at(rig, start))
        .collect::<Result<Vec<_>>>()?;
    anyhow::ensure!(
        places.is_sorted(),
        "{starts:?} out of order in {:?}",
        rig.log()
    );
    Ok(())
}

fn press_save() -> Said {
    press("c1")
}

fn press(call: &str) -> Said {
    Said::Plan {
        call: CallId::new(call.to_owned()),
        steps: vec![Step::Press {
            target: Target::Element(1),
            effect: Effect::Plain,
        }],
    }
}

fn ending(rig: &Rig) -> String {
    rig.events()
        .last()
        .map(crate::fake::as_text)
        .unwrap_or_default()
}

#[test]
fn key_down_opens_the_session_and_the_microphone_and_sends_the_screen_before_the_speech()
-> Result<()> {
    let mut rig = Rig::thinking(desk()?, rules()?);
    rig.command(RunCommand::Speak {});
    in_order(&rig, &["model open", "microphone start", "visible"])?;
    assert!(
        rig.world().hearers.is_empty(),
        "the computer's speech is not used"
    );
    assert!(
        !rig.kinds().contains(&"Listening".to_owned()),
        "{:?}",
        rig.kinds()
    );
    rig.captured(sound());
    assert!(
        rig.kinds().contains(&"Listening".to_owned()),
        "{:?}",
        rig.kinds()
    );
    assert!(
        !has(&rig, "model screen"),
        "a tap is still possible: {:?}",
        rig.log()
    );
    rig.wait(400);
    in_order(
        &rig,
        &["model screen of 1", "model speech starts", "model sound 4"],
    )?;
    Ok(())
}

#[test]
fn a_plan_before_key_up_is_taken_at_once_and_its_press_goes_at_key_up() -> Result<()> {
    let mut rig = Rig::thinking(desk()?, rules()?);
    rig.command(RunCommand::Speak {});
    rig.said(Said::Ready);
    rig.captured(sound());
    rig.wait(400);
    rig.said(Said::Heard(Text::new("press save".to_owned())));
    rig.said(press_save());
    assert!(has(&rig, "guard"), "{:?}", rig.log());
    assert!(!has(&rig, "settle c1"), "{:?}", rig.log());
    assert!(
        !has(&rig, "press"),
        "a press waits for key up: {:?}",
        rig.log()
    );
    rig.command(RunCommand::EndSpeech { keep: true });
    rig.wait(2_000);
    in_order(&rig, &["model speech ends", "press Save", "settle c1 Done"])?;
    rig.said(Said::Done {
        summary: Text::new("Saved".to_owned()),
    });
    let finals = rig.events().into_iter().any(|event| {
        matches!(event, RunEvent::Transcript { stage: TranscriptStage::Final, text, .. } if text == "press save")
    });
    assert!(finals, "{:?}", rig.kinds());
    Ok(())
}

#[test]
fn sound_that_comes_while_the_list_is_read_goes_out_after_the_screen() -> Result<()> {
    let world = World {
        during_read: Some(Event::Captured {
            session: 1,
            captured: Captured::Sound(vec![0; 3]),
        }),
        ..desk()?
    };
    let mut rig = Rig::thinking(world, rules()?);
    rig.command(RunCommand::Speak {});
    rig.wait(400);
    in_order(
        &rig,
        &["model screen of 1", "model speech starts", "model sound 3"],
    )?;
    Ok(())
}

#[test]
fn a_list_that_cannot_be_read_still_lets_the_person_speak() -> Result<()> {
    let world = World {
        seen: None,
        ..desk()?
    };
    let mut rig = Rig::thinking(world, rules()?);
    rig.command(RunCommand::Speak {});
    rig.wait(400);
    in_order(&rig, &["model screen of 0", "model speech starts"])?;
    Ok(())
}

#[test]
fn key_up_during_the_read_still_sends_the_screen_first() -> Result<()> {
    let world = World {
        during_read: Some(Event::Command(RunCommand::EndSpeech { keep: true })),
        ..desk()?
    };
    let mut rig = Rig::thinking(world, rules()?);
    rig.command(RunCommand::Speak {});
    in_order(
        &rig,
        &[
            "model screen of 1",
            "model speech starts",
            "microphone stop",
            "model speech ends",
        ],
    )?;
    Ok(())
}

#[test]
fn a_tap_during_the_read_sends_nothing_and_drops_the_answer() -> Result<()> {
    let world = World {
        during_read: Some(Event::Command(RunCommand::EndSpeech { keep: false })),
        ..desk()?
    };
    let mut rig = Rig::thinking(world, rules()?);
    rig.command(RunCommand::Speak {});
    rig.captured(sound());
    rig.said(press_save());
    for kept in ["model screen", "model speech", "model sound"] {
        assert!(!has(&rig, kept), "{kept} in {:?}", rig.log());
    }
    assert!(!has(&rig, "model sound"), "{:?}", rig.log());
    assert!(!has(&rig, "model speech ends"), "{:?}", rig.log());
    in_order(&rig, &["microphone stop", "model cancel", "model closed"])?;
    assert!(!has(&rig, "press"), "{:?}", rig.log());
    assert!(ending(&rig).starts_with("Stopped"), "{}", ending(&rig));
    Ok(())
}

#[test]
fn a_model_that_fails_while_the_person_speaks_says_so_at_once() -> Result<()> {
    let mut rig = Rig::thinking(desk()?, rules()?);
    rig.command(RunCommand::Speak {});
    rig.captured(sound());
    rig.said(Said::Failed(ModelError::Unreachable));
    assert!(has(&rig, "microphone stop"), "{:?}", rig.log());
    assert!(
        ending(&rig).contains("cannot be reached"),
        "{}",
        ending(&rig)
    );
    Ok(())
}

#[test]
fn a_microphone_that_is_not_allowed_says_which_permission() -> Result<()> {
    let world = World {
        microphone_error: Some(MicrophoneError::NotAllowed),
        ..desk()?
    };
    let mut rig = Rig::thinking(world, rules()?);
    rig.command(RunCommand::Speak {});
    assert!(ending(&rig).contains("Microphone"), "{}", ending(&rig));
    Ok(())
}

#[test]
fn a_tap_after_the_read_sends_nothing() -> Result<()> {
    let mut rig = Rig::thinking(desk()?, rules()?);
    rig.command(RunCommand::Speak {});
    rig.captured(sound());
    rig.wait(200);
    rig.command(RunCommand::EndSpeech { keep: false });
    rig.wait(1_000);
    for kept in ["model screen", "model speech", "model sound"] {
        assert!(!has(&rig, kept), "{kept} in {:?}", rig.log());
    }
    Ok(())
}

#[test]
fn key_up_before_a_tap_is_ruled_out_sends_everything_then_the_end() -> Result<()> {
    let mut rig = Rig::thinking(desk()?, rules()?);
    rig.command(RunCommand::Speak {});
    rig.captured(sound());
    rig.wait(350);
    assert!(!has(&rig, "model screen"), "{:?}", rig.log());
    rig.command(RunCommand::EndSpeech { keep: true });
    in_order(
        &rig,
        &[
            "model screen of 1",
            "model speech starts",
            "model sound 4",
            "microphone stop",
            "model speech ends",
        ],
    )?;
    Ok(())
}

#[test]
fn the_last_piece_the_microphone_held_reaches_the_model_before_the_end() -> Result<()> {
    let world = World {
        held_at_stop: Some(Captured::Sound(vec![0; 7])),
        ..desk()?
    };
    let mut rig = Rig::thinking(world, rules()?);
    rig.command(RunCommand::Speak {});
    rig.wait(400);
    rig.command(RunCommand::EndSpeech { keep: true });
    in_order(
        &rig,
        &["microphone stop", "model sound 7", "model speech ends"],
    )?;
    Ok(())
}

#[test]
fn a_silent_microphone_says_what_to_check_and_sends_no_end() -> Result<()> {
    let world = World {
        held_at_stop: Some(Captured::Failed(MicrophoneError::Silent)),
        ..desk()?
    };
    let mut rig = Rig::thinking(world, rules()?);
    rig.command(RunCommand::Speak {});
    rig.wait(400);
    rig.command(RunCommand::EndSpeech { keep: true });
    assert!(!has(&rig, "model speech ends"), "{:?}", rig.log());
    assert!(ending(&rig).contains("gives no sound"), "{}", ending(&rig));
    Ok(())
}

fn stopped_then_started(rig: &Rig) -> bool {
    let kinds = rig.kinds();
    let stopped = kinds.iter().position(|kind| kind == "Stopped");
    let started = kinds.iter().rposition(|kind| kind == "Started");
    matches!((stopped, started), (Some(stopped), Some(started)) if stopped < started)
}

/// A typed request that is pressing Save, waiting for the model, or settling, when the key goes down.
fn busy(changes: bool) -> Result<Rig> {
    let world = World { changes, ..desk()? };
    let mut rig = Rig::thinking(world, rules()?);
    rig.typed("keep this")?;
    rig.said(Said::Ready);
    Ok(rig)
}

fn speak_then_tap(rig: &mut Rig) {
    rig.command(RunCommand::Speak {});
    rig.wait(100);
    rig.command(RunCommand::EndSpeech { keep: false });
}

#[test]
fn speaking_while_a_plan_acts_stops_it_and_a_tap_stops_the_new_one() -> Result<()> {
    let mut rig = busy(false)?;
    rig.said(press_save());
    rig.wait(100);
    assert!(has(&rig, "press Save"), "{:?}", rig.log());
    rig.command(RunCommand::Speak {});
    assert!(stopped_then_started(&rig), "{:?}", rig.kinds());
    in_order(
        &rig,
        &["press Save", "settle c1 Stopped", "release keys", "unguard"],
    )?;
    rig.wait(100);
    rig.command(RunCommand::EndSpeech { keep: false });
    rig.wait(3_000);
    assert_eq!(
        rig.kinds().iter().filter(|kind| *kind == "Stopped").count(),
        2
    );
    let presses = rig
        .log()
        .iter()
        .filter(|line| line.starts_with("press"))
        .count();
    assert_eq!(
        presses,
        1,
        "an act already sent is never repeated: {:?}",
        rig.log()
    );
    Ok(())
}

#[test]
fn speaking_while_the_model_thinks_stops_it_and_the_old_session_is_never_heard() -> Result<()> {
    let mut rig = busy(true)?;
    let old = rig.world().said.clone().context("no session")?;
    rig.command(RunCommand::Speak {});
    assert!(stopped_then_started(&rig), "{:?}", rig.kinds());
    rig.said(Said::Ready);
    rig.captured(sound());
    rig.wait(400);
    rig.command(RunCommand::EndSpeech { keep: true });
    assert!(has(&rig, "model speech ends"), "{:?}", rig.log());
    old(press_save());
    rig.tick();
    rig.wait(2_000);
    assert!(!has(&rig, "press"), "{:?}", rig.log());
    let mut tapped = busy(true)?;
    speak_then_tap(&mut tapped);
    assert_eq!(
        tapped
            .kinds()
            .iter()
            .filter(|kind| *kind == "Stopped")
            .count(),
        2
    );
    Ok(())
}

#[test]
fn speaking_while_a_plan_settles_stops_it() -> Result<()> {
    let mut rig = busy(true)?;
    rig.said(press_save());
    rig.wait(100);
    assert!(has(&rig, "press Save"), "{:?}", rig.log());
    speak_then_tap(&mut rig);
    assert!(stopped_then_started(&rig), "{:?}", rig.kinds());
    assert!(has(&rig, "settle c1 Stopped"), "{:?}", rig.log());
    assert_eq!(
        rig.kinds().iter().filter(|kind| *kind == "Stopped").count(),
        2
    );
    Ok(())
}

#[test]
fn a_model_that_never_answers_is_asked_again_with_the_screen_by_the_engines_own_deadline()
-> Result<()> {
    let model = dove_agent::testing::model::FakeModel::default();
    let mut rig = Rig::answered_by(desk()?, rules()?, Box::new(model));
    rig.typed("keep this")?;
    rig.wait(14_000);
    let reads = rig
        .log()
        .iter()
        .filter(|line| line.starts_with("visible"))
        .count();
    rig.wait(2_000);
    let after = rig
        .log()
        .iter()
        .filter(|line| line.starts_with("visible"))
        .count();
    assert!(after > reads, "the screen is read again: {:?}", rig.log());
    assert!(!ending(&rig).contains("No answer came"), "{}", ending(&rig));
    assert!(!ending(&rig).contains("Finished"), "{}", ending(&rig));
    Ok(())
}

#[test]
fn a_spoken_request_with_nothing_to_do_asks_to_say_it_again() -> Result<()> {
    let mut rig = Rig::thinking(desk()?, rules()?);
    rig.command(RunCommand::Speak {});
    rig.said(Said::Ready);
    rig.captured(sound());
    rig.command(RunCommand::EndSpeech { keep: true });
    rig.said(Said::Ended);
    assert!(
        ending(&rig).contains("I didn't catch that. Hold the keys and say it again"),
        "{}",
        ending(&rig)
    );
    Ok(())
}

/// A piece of a voice speaking, as 16-bit samples.
fn voice() -> Captured {
    Captured::Sound(
        [3_000_i16, -3_000]
            .repeat(8)
            .iter()
            .flat_map(|s| s.to_le_bytes())
            .collect(),
    )
}

/// Key down and a sounding sentence, read and sent, the key still held.
fn speaking() -> Result<Rig> {
    let mut rig = Rig::thinking(desk()?, rules()?);
    rig.command(RunCommand::Speak {});
    rig.said(Said::Ready);
    rig.captured(voice());
    rig.wait(450);
    rig.captured(voice());
    Ok(rig)
}

#[test]
fn key_up_mid_word_keeps_hearing_until_the_sentence_is_quiet() -> Result<()> {
    let mut rig = speaking()?;
    rig.command(RunCommand::EndSpeech { keep: true });
    assert!(!has(&rig, "microphone stop"), "{:?}", rig.log());
    rig.wait(100);
    rig.captured(voice());
    rig.captured(sound());
    rig.wait(150);
    assert!(
        !has(&rig, "microphone stop"),
        "quiet only 150 ms: {:?}",
        rig.log()
    );
    rig.wait(100);
    in_order(
        &rig,
        &["model sound 32", "microphone stop", "model speech ends"],
    )?;
    Ok(())
}

#[test]
fn a_sentence_that_keeps_sounding_ends_at_the_limit() -> Result<()> {
    let mut rig = speaking()?;
    rig.command(RunCommand::EndSpeech { keep: true });
    for _ in 0..7 {
        rig.wait(100);
        rig.captured(voice());
    }
    assert!(!has(&rig, "microphone stop"), "{:?}", rig.log());
    rig.wait(150);
    assert!(has(&rig, "model speech ends"), "{:?}", rig.log());
    Ok(())
}

#[test]
fn a_sentence_already_quiet_at_key_up_ends_at_once() -> Result<()> {
    let mut rig = speaking()?;
    rig.captured(sound());
    rig.command(RunCommand::EndSpeech { keep: true });
    assert!(has(&rig, "model speech ends"), "{:?}", rig.log());
    Ok(())
}

#[test]
fn a_stop_while_the_sentence_trails_sends_no_end() -> Result<()> {
    let mut rig = speaking()?;
    rig.command(RunCommand::EndSpeech { keep: true });
    let run = rig.events().iter().find_map(|event| {
        if let RunEvent::Started { run } = event {
            Some(*run)
        } else {
            None
        }
    });
    rig.command(RunCommand::Stop {
        run: run.context("no run")?,
    });
    rig.wait(1_000);
    assert!(!has(&rig, "model speech ends"), "{:?}", rig.log());
    assert!(has(&rig, "microphone stop"), "{:?}", rig.log());
    Ok(())
}

#[test]
fn a_second_plan_before_key_up_while_the_first_is_at_work_is_settled_and_nothing_runs_twice()
-> Result<()> {
    let mut rig = speaking()?;
    rig.said(press_save());
    rig.said(press("c2"));
    assert!(
        has(&rig, "settle c2 Failed { at: 0, why: Busy("),
        "{:?}",
        rig.log()
    );
    rig.captured(sound());
    rig.command(RunCommand::EndSpeech { keep: true });
    rig.wait(2_000);
    let presses = rig
        .log()
        .iter()
        .filter(|line| line.starts_with("press"))
        .count();
    assert_eq!(presses, 1, "{:?}", rig.log());
    let settled = rig
        .log()
        .iter()
        .filter(|line| line.starts_with("settle"))
        .count();
    assert_eq!(settled, 2, "c1 once, when done: {:?}", rig.log());
    assert!(has(&rig, "settle c1 Done"), "{:?}", rig.log());
    Ok(())
}
