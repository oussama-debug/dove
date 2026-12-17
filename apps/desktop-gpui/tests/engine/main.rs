mod doing;
mod seam;
mod speech;

use std::future;
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Barrier};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
use dove_contract::live::{Act, CallId, LaneId, Outcome, RequestId, ScreenVersion};
use dove_contract::run::{
    Check, Failure, Instruction, NotDoneReason, RunCommand, RunEvent, TranscriptStage,
};
use dove_contract::value::RunId;
use dove_desktop_gpui::engine::{
    Blindness, Bridge, Launch, Parts, Refused, Told, Translator, relay, start,
};
use dove_eyes::desktop::{Changes, Desktop, ReadFailed, Running, Seen, WatchFailed};
use dove_eyes::frames::{Camera, CameraFailed, FrameSink, Frames};
use dove_runtime::board::{Finish, Report, Thought, Turn};
use dove_runtime::clock::Mark;
use dove_runtime::shell::{Job, Mind, Thoughts, TurnFailed};
use dove_tools::hands::Executor;
use dove_tools::registry::Tools;

const WAIT: Duration = Duration::from_secs(5);

fn words(text: &str) -> Result<Instruction> {
    Instruction::try_from(text.to_owned()).context("words")
}

fn asked(translator: &mut Translator, request: RequestId) -> Result<RunId> {
    let events = translator.read(Report::Asked {
        request,
        words: Arc::new(words("open the report")?),
    });
    match events.first() {
        Some(RunEvent::Started { run }) => Ok(*run),
        _ => bail!("no start: {events:?}"),
    }
}

fn acted(request: RequestId, outcome: Outcome) -> Result<Report> {
    Ok(Report::Acted {
        request,
        call: CallId::try_from("call_1").context("call id")?,
        outcome,
    })
}

fn ending(translator: &mut Translator, request: RequestId, finish: Finish) -> Vec<RunEvent> {
    translator.read(Report::Finished { request, finish })
}

fn check(events: &[RunEvent]) -> Option<&Check> {
    match events {
        [RunEvent::Finished { check, .. }] => Some(check),
        _ => None,
    }
}

#[test]
fn a_request_starts_a_run_that_shows_the_words_asked() -> Result<()> {
    let mut translator = Translator::new(Launch::new(7));
    let events = translator.read(Report::Asked {
        request: RequestId::FIRST,
        words: Arc::new(words("open the report")?),
    });
    let [
        RunEvent::Started { run },
        RunEvent::Transcript {
            run: same,
            text,
            stage,
        },
    ] = events.as_slice()
    else {
        bail!("unexpected: {events:?}");
    };
    assert_eq!(run, same);
    assert_eq!(text, "open the report");
    assert_eq!(*stage, TranscriptStage::Final);
    Ok(())
}

#[test]
fn each_request_and_each_launch_gets_its_own_run() -> Result<()> {
    let first = asked(&mut Translator::new(Launch::new(1)), RequestId::FIRST)?;
    let next = asked(
        &mut Translator::new(Launch::new(1)),
        RequestId::FIRST.next(),
    )?;
    let relaunched = asked(&mut Translator::new(Launch::new(2)), RequestId::FIRST)?;
    assert_ne!(first, next);
    assert_ne!(first, relaunched);
    Ok(())
}

#[test]
fn words_only_end_as_not_done_with_what_the_model_said() -> Result<()> {
    let mut translator = Translator::new(Launch::new(1));
    let run = asked(&mut translator, RequestId::FIRST)?;
    translator.read(Report::Said {
        request: RequestId::FIRST,
        words: "It is already open".into(),
    });
    let events = ending(&mut translator, RequestId::FIRST, Finish::Done);
    let [
        RunEvent::Finished {
            run: ended,
            summary,
            check: Check::NotDone { reason, .. },
        },
    ] = events.as_slice()
    else {
        bail!("unexpected: {events:?}");
    };
    assert_eq!(*ended, run);
    assert_eq!(summary, "It is already open");
    assert_eq!(*reason, NotDoneReason::ModelSaid);
    Ok(())
}

#[test]
fn an_act_the_screen_showed_ends_seen() -> Result<()> {
    let mut translator = Translator::new(Launch::new(1));
    asked(&mut translator, RequestId::FIRST)?;
    let done = Outcome::Done {
        seen: ScreenVersion::NONE.next(),
    };
    translator.read(acted(RequestId::FIRST, done)?);
    translator.read(Report::Marked {
        request: RequestId::FIRST,
        mark: Mark::Observed,
        at: Instant::now(),
    });
    let events = ending(&mut translator, RequestId::FIRST, Finish::Done);
    assert!(
        matches!(check(&events), Some(Check::Seen { .. })),
        "{events:?}"
    );
    let [RunEvent::Finished { summary, .. }] = events.as_slice() else {
        bail!("unexpected: {events:?}");
    };
    assert_eq!(summary, "Done");
    Ok(())
}

#[test]
fn an_act_nothing_showed_ends_not_seen() -> Result<()> {
    let mut translator = Translator::new(Launch::new(1));
    asked(&mut translator, RequestId::FIRST)?;
    translator.read(acted(RequestId::FIRST, Outcome::Unanswered)?);
    let events = ending(&mut translator, RequestId::FIRST, Finish::Done);
    assert!(
        matches!(check(&events), Some(Check::NotSeen { .. })),
        "{events:?}"
    );
    Ok(())
}

#[test]
fn an_act_never_sent_counts_as_nothing_done() -> Result<()> {
    let mut translator = Translator::new(Launch::new(1));
    asked(&mut translator, RequestId::FIRST)?;
    translator.read(acted(
        RequestId::FIRST,
        Outcome::NotSent(dove_contract::live::NotSent::Gone),
    )?);
    let events = ending(&mut translator, RequestId::FIRST, Finish::Done);
    assert!(
        matches!(
            check(&events),
            Some(Check::NotDone {
                reason: NotDoneReason::ModelSaid,
                ..
            })
        ),
        "{events:?}"
    );
    Ok(())
}

#[test]
fn failing_and_running_too_long_end_as_model_failures() -> Result<()> {
    for finish in [Finish::Failed, Finish::TooLong] {
        let mut translator = Translator::new(Launch::new(1));
        asked(&mut translator, RequestId::FIRST)?;
        let events = ending(&mut translator, RequestId::FIRST, finish);
        assert!(
            matches!(
                check(&events),
                Some(Check::NotDone {
                    reason: NotDoneReason::ModelFailed,
                    ..
                })
            ),
            "{finish:?}: {events:?}"
        );
    }
    Ok(())
}

#[test]
fn a_stop_and_a_full_queue_both_end_as_stopped() -> Result<()> {
    let mut translator = Translator::new(Launch::new(1));
    let run = asked(&mut translator, RequestId::FIRST)?;
    assert_eq!(
        ending(&mut translator, RequestId::FIRST, Finish::Stopped),
        [RunEvent::Stopped {
            run,
            not_done: None
        }]
    );
    let full = asked(&mut translator, RequestId::FIRST.next())?;
    let events = ending(&mut translator, RequestId::FIRST.next(), Finish::QueueFull);
    let [RunEvent::Stopped { run, not_done }] = events.as_slice() else {
        bail!("unexpected: {events:?}");
    };
    assert_eq!(*run, full);
    assert!(not_done.is_some(), "a full queue says why it never started");
    Ok(())
}

#[test]
fn a_run_ends_once_and_unknown_requests_show_nothing() -> Result<()> {
    let mut translator = Translator::new(Launch::new(1));
    asked(&mut translator, RequestId::FIRST)?;
    assert_eq!(
        ending(&mut translator, RequestId::FIRST, Finish::Done).len(),
        1
    );
    assert!(ending(&mut translator, RequestId::FIRST, Finish::Done).is_empty());
    let unknown = RequestId::FIRST.next();
    assert!(
        translator
            .read(acted(unknown, Outcome::Unanswered)?)
            .is_empty()
    );
    assert!(ending(&mut translator, unknown, Finish::Stopped).is_empty());
    Ok(())
}

/// What the stand-in desktop and camera allow.
#[derive(Clone, Copy)]
struct Senses {
    watching: bool,
    reading: bool,
    filming: bool,
}

const SEEING: Senses = Senses {
    watching: true,
    reading: true,
    filming: true,
};

struct StillDesktop {
    senses: Senses,
    /// Holds the engine's thread in the watch until the test meets it there.
    gate: Option<Arc<Barrier>>,
}

impl Desktop for StillDesktop {
    fn read(&self, _by: Instant) -> Result<Seen, ReadFailed> {
        if self.senses.reading {
            Ok(Seen::default())
        } else {
            Err(ReadFailed::NotAllowed)
        }
    }

    fn watch(&self, _changes: Changes) -> Result<Running, WatchFailed> {
        if let Some(gate) = &self.gate {
            gate.wait();
        }
        if self.senses.watching {
            Ok(Running::new(|| ()))
        } else {
            Err(WatchFailed::NotAllowed)
        }
    }
}

enum Plan {
    Answer,
    Never,
}

struct Scripted(Plan);

impl Mind for Scripted {
    async fn think(&self, job: Job, thoughts: Thoughts) -> Result<(), TurnFailed> {
        match (&self.0, job.turn) {
            (Plan::Answer, Turn::Begin { .. }) => thoughts
                .send(Thought::Said("It is already open".into()))
                .await
                .map_err(|_| TurnFailed),
            (Plan::Answer, Turn::Results { .. }) => Ok(()),
            (Plan::Never, _) => future::pending().await,
        }
    }
}

struct StillCamera(bool);

impl Camera for StillCamera {
    fn film(&self, _sink: FrameSink) -> Result<Running, CameraFailed> {
        if self.0 {
            Ok(Running::new(|| ()))
        } else {
            Err(CameraFailed::NotAllowed)
        }
    }
}

struct NoHands;

impl Executor for NoHands {
    async fn run(&self, _lane: LaneId, _act: &Act) -> Outcome {
        Outcome::Unanswered
    }
}

fn bridge(plan: Plan, senses: Senses) -> Result<(Bridge, Receiver<Told>)> {
    gated(plan, senses, None)
}

fn gated(
    plan: Plan,
    senses: Senses,
    gate: Option<Arc<Barrier>>,
) -> Result<(Bridge, Receiver<Told>)> {
    let (told, heard) = mpsc::channel();
    let parts = Parts {
        desktop: StillDesktop { senses, gate },
        mind: Scripted(plan),
        executor: NoHands,
        tools: Arc::new(Tools::built_in()),
        camera: StillCamera(senses.filming),
        sink: Frames::default().sink,
        speech: None,
    };
    let bridge = start(parts, move |event| {
        told.send(event).ok();
    })?;
    Ok((bridge, heard))
}

fn events_until_end(heard: &Receiver<Told>) -> Result<Vec<RunEvent>> {
    let mut events = Vec::new();
    loop {
        match heard.recv_timeout(WAIT)? {
            Told::Run(event) => {
                let end = matches!(
                    *event,
                    RunEvent::Finished { .. } | RunEvent::Stopped { .. } | RunEvent::Failed { .. }
                );
                events.push(*event);
                if end {
                    return Ok(events);
                }
            }
            Told::Blind(blindness) => bail!("blind: {blindness:?}"),
            Told::Deaf(fault) => bail!("deaf: {fault:?}"),
            Told::Ended => bail!("the engine ended"),
        }
    }
}

#[test]
fn a_typed_request_runs_through_the_engine_to_its_end() -> Result<()> {
    let (bridge, heard) = bridge(Plan::Answer, SEEING)?;
    bridge.send(RunCommand::Start {
        instruction: words("open the report")?,
    })?;
    let events = events_until_end(&heard)?;
    assert!(
        matches!(events.first(), Some(RunEvent::Started { .. })),
        "{events:?}"
    );
    assert!(
        matches!(
            events.last(),
            Some(RunEvent::Finished { summary, .. }) if summary == "It is already open"
        ),
        "{events:?}"
    );
    Ok(())
}

#[test]
fn a_stop_ends_a_request_that_never_finishes() -> Result<()> {
    let (bridge, heard) = bridge(Plan::Never, SEEING)?;
    bridge.send(RunCommand::Start {
        instruction: words("open the report")?,
    })?;
    let Told::Run(started) = heard.recv_timeout(WAIT)? else {
        bail!("blind");
    };
    let RunEvent::Started { run } = *started else {
        bail!("unexpected: {started:?}");
    };
    bridge.send(RunCommand::Stop { run })?;
    let events = events_until_end(&heard)?;
    assert_eq!(
        events.last(),
        Some(&RunEvent::Stopped {
            run,
            not_done: None
        })
    );
    Ok(())
}

#[test]
fn what_the_engine_does_not_do_yet_is_refused() -> Result<()> {
    let (bridge, _heard) = bridge(Plan::Answer, SEEING)?;
    let run = Launch::new(1).run(RequestId::FIRST);
    assert!(matches!(
        bridge.send(RunCommand::Pause { run }),
        Err(Refused::NotYet)
    ));
    Ok(())
}

#[test]
fn a_desktop_that_cannot_be_watched_is_told() -> Result<()> {
    let watching = Senses {
        watching: false,
        ..SEEING
    };
    let (_bridge, heard) = bridge(Plan::Answer, watching)?;
    assert!(matches!(
        heard.recv_timeout(WAIT)?,
        Told::Blind(Blindness::Watch(WatchFailed::NotAllowed))
    ));
    Ok(())
}

#[test]
fn a_desktop_that_cannot_be_read_is_told() -> Result<()> {
    let reading = Senses {
        reading: false,
        ..SEEING
    };
    let (_bridge, heard) = bridge(Plan::Answer, reading)?;
    assert!(matches!(
        heard.recv_timeout(WAIT)?,
        Told::Blind(Blindness::Read)
    ));
    Ok(())
}

#[test]
fn a_screen_that_cannot_be_filmed_is_told_and_typed_requests_still_run() -> Result<()> {
    let filming = Senses {
        filming: false,
        ..SEEING
    };
    let (bridge, heard) = bridge(Plan::Answer, filming)?;
    assert!(matches!(
        heard.recv_timeout(WAIT)?,
        Told::Blind(Blindness::Film(CameraFailed::NotAllowed))
    ));
    bridge.send(RunCommand::Start {
        instruction: words("open the report")?,
    })?;
    let events = events_until_end(&heard)?;
    assert!(
        matches!(events.last(), Some(RunEvent::Finished { .. })),
        "{events:?}"
    );
    Ok(())
}

fn started(heard: &Receiver<Told>) -> Result<RunId> {
    loop {
        match heard.recv_timeout(WAIT)? {
            Told::Run(event) => {
                if let RunEvent::Started { run } = *event {
                    return Ok(run);
                }
            }
            Told::Blind(_) | Told::Deaf(_) | Told::Ended => bail!("no start"),
        }
    }
}

#[test]
fn stopping_one_run_leaves_the_other_running() -> Result<()> {
    let (bridge, heard) = bridge(Plan::Never, SEEING)?;
    for text in ["open the report", "play the next song"] {
        bridge.send(RunCommand::Start {
            instruction: words(text)?,
        })?;
    }
    let first = started(&heard)?;
    let second = started(&heard)?;
    bridge.send(RunCommand::Stop { run: first })?;
    let events = events_until_end(&heard)?;
    assert!(
        matches!(events.last(), Some(RunEvent::Stopped { run, .. }) if *run == first),
        "{events:?}"
    );
    assert!(
        heard.recv_timeout(Duration::from_millis(200)).is_err(),
        "the other run ended too"
    );
    bridge.send(RunCommand::Stop { run: second })?;
    let events = events_until_end(&heard)?;
    assert!(
        matches!(events.last(), Some(RunEvent::Stopped { run, .. }) if *run == second),
        "{events:?}"
    );
    Ok(())
}

#[test]
fn a_run_is_read_back_into_its_request_only_while_it_runs_in_this_launch() -> Result<()> {
    let mut translator = Translator::new(Launch::new(7));
    let run = asked(&mut translator, RequestId::FIRST.next())?;
    assert_eq!(translator.request(run), Some(RequestId::FIRST.next()));
    let other = Launch::new(8).run(RequestId::FIRST.next());
    assert_eq!(translator.request(other), None);
    ending(&mut translator, RequestId::FIRST.next(), Finish::Stopped);
    assert_eq!(translator.request(run), None);
    Ok(())
}

#[test]
fn an_ask_from_speech_keeps_the_run_shown_since_it_was_spoken() -> Result<()> {
    let launch = Launch::new(7);
    let mut translator = Translator::new(launch);
    let spoken = launch.utterance(1);
    translator.asking(None);
    translator.asking(Some(spoken));
    let typed = asked(&mut translator, RequestId::FIRST)?;
    let events = translator.read(Report::Asked {
        request: RequestId::FIRST.next(),
        words: Arc::new(words("play the next song")?),
    });
    let [RunEvent::Transcript { run, text, stage }] = events.as_slice() else {
        bail!("unexpected: {events:?}");
    };
    assert_eq!(*run, spoken);
    assert_ne!(typed, spoken);
    assert_eq!(text, "play the next song");
    assert_eq!(*stage, TranscriptStage::Final);
    assert_eq!(translator.request(spoken), Some(RequestId::FIRST.next()));
    Ok(())
}

#[test]
fn launches_a_moment_apart_have_their_own_runs() {
    let first = Launch::now();
    std::thread::sleep(Duration::from_millis(2));
    let next = Launch::now();
    assert_ne!(first.run(RequestId::FIRST), next.run(RequestId::FIRST));
}

#[test]
fn commands_past_what_the_engine_can_hold_are_refused_as_busy() -> Result<()> {
    let gate = Arc::new(Barrier::new(2));
    let (bridge, _heard) = gated(Plan::Answer, SEEING, Some(Arc::clone(&gate)))?;
    let mut busy = false;
    for _ in 0..100 {
        match bridge.send(RunCommand::Start {
            instruction: words("open the report")?,
        }) {
            Ok(()) => {}
            Err(Refused::Busy) => {
                busy = true;
                break;
            }
            Err(other) => bail!("refused: {other}"),
        }
    }
    gate.wait();
    assert!(busy, "nothing was refused");
    Ok(())
}

#[test]
fn a_bridge_that_is_gone_stops_its_runs_and_the_engine_ends() -> Result<()> {
    let (bridge, heard) = bridge(Plan::Never, SEEING)?;
    bridge.send(RunCommand::Start {
        instruction: words("open the report")?,
    })?;
    let run = started(&heard)?;
    drop(bridge);
    let events = events_until_end(&heard)?;
    assert!(
        matches!(events.last(), Some(RunEvent::Stopped { run: ended, .. }) if *ended == run),
        "{events:?}"
    );
    assert!(matches!(heard.recv_timeout(WAIT)?, Told::Ended));
    Ok(())
}

#[test]
fn an_engine_that_ends_mid_run_fails_the_run_then_tells_its_end() -> Result<()> {
    let launch = Launch::new(3);
    let run = launch.run(RequestId::FIRST);
    let (told, heard) = mpsc::channel();
    let mut shell = Vec::new();
    told.send(Told::Run(Box::new(RunEvent::Started { run })))
        .ok();
    drop(told);
    relay(&heard, |told| shell.push(told));
    let [Told::Run(started), Told::Run(failed), Told::Ended] = shell.as_slice() else {
        bail!("unexpected: {shell:?}");
    };
    assert_eq!(**started, RunEvent::Started { run });
    assert_eq!(
        **failed,
        RunEvent::Failed {
            run,
            failure: Failure::Unexpected {}
        }
    );
    Ok(())
}

#[test]
fn what_a_run_shows_is_never_printed() -> Result<()> {
    let run = Launch::new(1).run(RequestId::FIRST);
    let told = Told::Run(Box::new(RunEvent::Transcript {
        run,
        text: "open Lighthouse".to_owned(),
        stage: TranscriptStage::Final,
    }));
    let printed = format!("{told:?}");
    ensure!(!printed.contains("Lighthouse"), "{printed}");
    Ok(())
}
