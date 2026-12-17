//! Speech through the bridge, with a stand-in microphone and ear: no sound device, no network.

use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
use dove_contract::app::Permission;
use dove_contract::live::{ElementId, ElementSeen, WindowSeen};
use dove_contract::run::{Failure, Role, RunCommand, RunEvent, TranscriptStage};
use dove_contract::value::{App, AppId, Rect, RunId, ShortText, WindowId};
use dove_desktop_gpui::engine::{Bridge, Listen, Parts, Speech, Told, start};
use dove_eyes::desktop::{Changes, Desktop, ReadFailed, Running, Seen, WatchFailed};
use dove_eyes::frames::Frames;
use dove_runtime::ear::{
    Capture, Captured, Ear, Feed, Heard, Listening, Microphone, MicrophoneFault, Next, Order,
    Phrase, Sound, Tap, Vocabulary, Why, capture, lasting, session,
};
use dove_tools::registry::Tools;

use crate::{NoHands, Plan, SEEING, Scripted, StillCamera, WAIT, bridge, events_until_end};

/// Samples in 50 ms, the size of each piece the stand-in microphone gives.
const PIECE: usize = 800;
/// A square tone this loud is speech to any gate.
const LOUD: i16 = 10_362;
/// Long enough to know nothing more comes.
const QUIET: Duration = Duration::from_millis(400);

struct StandInMicrophone {
    taps: Sender<Tap>,
    refused: Option<MicrophoneFault>,
}

impl Microphone for StandInMicrophone {
    fn capture(&self) -> Capture {
        let (capture, tap) = capture();
        if let Some(fault) = self.refused {
            tap.tell(Captured::Failed(fault));
        }
        self.taps.send(tap).ok();
        capture
    }
}

struct StandInEar {
    sessions: Sender<(Feed, Vocabulary)>,
}

impl Ear for StandInEar {
    fn listen(&self, vocabulary: Vocabulary) -> Listening {
        let (listening, feed) = session();
        self.sessions.send((feed, vocabulary)).ok();
        listening
    }
}

/// One window with a title, and two labels in it, the focused one last in reading order.
struct ShownDesktop;

impl Desktop for ShownDesktop {
    fn read(&self, _by: Instant) -> Result<Seen, ReadFailed> {
        let shown = || -> Result<Seen> {
            let frame = Rect {
                x_pt: 0,
                y_pt: 0,
                width_pt: 80,
                height_pt: 24,
            };
            let label = |id, text: &str, focused| -> Result<ElementSeen> {
                Ok(ElementSeen {
                    id: ElementId::new(id),
                    role: Role::Button,
                    label: Some(ShortText::try_from(text.to_owned())?),
                    frame,
                    pressable: true,
                    focused,
                    selected: None,
                    secret: false,
                })
            };
            Ok(Seen {
                windows: vec![WindowSeen {
                    app: App {
                        id: AppId::try_from("example.app".to_owned())?,
                        name: ShortText::try_from("Editor".to_owned())?,
                    },
                    window: WindowId::new(1),
                    title: Some(ShortText::try_from("Quarterly plan".to_owned())?),
                    frame,
                    focused: true,
                }],
                elements: vec![label(1, "Send", false)?, label(2, "Search", true)?],
                whole: true,
            })
        };
        shown().map_err(|_| ReadFailed::NotAllowed)
    }

    fn watch(&self, _changes: Changes) -> Result<Running, WatchFailed> {
        Ok(Running::new(|| ()))
    }
}

struct Rig {
    bridge: Bridge,
    told: Receiver<Told>,
    taps: Receiver<Tap>,
    sessions: Receiver<(Feed, Vocabulary)>,
}

fn rig(always: bool, final_wait: Duration, refused: Option<MicrophoneFault>) -> Result<Rig> {
    let (taps, tapped) = mpsc::channel();
    let (sessions, listened) = mpsc::channel();
    let (told, heard) = mpsc::channel();
    let parts = Parts {
        desktop: ShownDesktop,
        mind: Scripted(Plan::Answer),
        executor: NoHands,
        tools: Arc::new(Tools::built_in()),
        camera: StillCamera(SEEING.filming),
        sink: Frames::default().sink,
        speech: Some(Speech {
            ear: Box::new(StandInEar { sessions }),
            microphone: Box::new(StandInMicrophone { taps, refused }),
            vocabulary_limit: 3,
            settings: Listen { always, final_wait },
        }),
    };
    let bridge = start(parts, move |event| {
        told.send(event).ok();
    })?;
    Ok(Rig {
        bridge,
        told: heard,
        taps: tapped,
        sessions: listened,
    })
}

/// Only the key ends an utterance here: the wait for final words never runs out in a test.
const NEVER: Duration = Duration::from_secs(60);

fn held() -> Result<Rig> {
    rig(false, NEVER, None)
}

/// The next run event, skipping what the engine cannot hear.
fn event(told: &Receiver<Told>) -> Result<RunEvent> {
    loop {
        match told.recv_timeout(WAIT)? {
            Told::Run(event) => return Ok(*event),
            Told::Deaf(_) => {}
            Told::Blind(blindness) => bail!("blind: {blindness:?}"),
            Told::Ended => bail!("the engine ended"),
        }
    }
}

/// The run shown for an utterance from its start, and that it listens.
fn shown(told: &Receiver<Told>) -> Result<RunId> {
    let RunEvent::Started { run } = event(told)? else {
        bail!("no start");
    };
    ensure!(event(told)? == RunEvent::Listening { run }, "not listening");
    Ok(run)
}

fn partial(told: &Receiver<Told>) -> Result<String> {
    let event = event(told)?;
    if let RunEvent::Transcript {
        text,
        stage: TranscriptStage::Partial,
        ..
    } = event
    {
        return Ok(text);
    }
    bail!("unexpected: {event:?}")
}

/// Nothing more shown for a while.
fn nothing_more(told: &Receiver<Told>) -> Result<()> {
    match told.recv_timeout(QUIET) {
        Err(_) => Ok(()),
        Ok(Told::Deaf(_)) => nothing_more(told),
        Ok(other) => bail!("more came: {other:?}"),
    }
}

fn say(feed: &Feed, heard: Heard) -> Result<()> {
    ensure!(feed.tell(heard), "nobody listens");
    Ok(())
}

fn words(text: &str) -> Heard {
    Heard::Final(Phrase::new(text, None))
}

/// Waits until the ear is asked to make its words final and end.
fn stop_asked(feed: &Feed) -> Result<()> {
    let by = Instant::now() + WAIT;
    while Instant::now() < by {
        match feed.next(Duration::from_millis(20)) {
            Next::Order(Order::Stop) => return Ok(()),
            Next::Order(_) | Next::Quiet => {}
            Next::Dropped => bail!("the session was dropped"),
        }
    }
    bail!("no stop")
}

/// Waits until the ear has heard `count` pieces of sound.
fn sounds_heard(feed: &Feed, count: usize) -> Result<()> {
    let by = Instant::now() + WAIT;
    let mut heard = 0;
    while heard < count && Instant::now() < by {
        match feed.next(Duration::from_millis(20)) {
            Next::Order(Order::Sound(_)) => heard += 1,
            Next::Order(_) | Next::Quiet => {}
            Next::Dropped => bail!("the session was dropped"),
        }
    }
    ensure!(heard == count, "heard {heard} of {count}");
    Ok(())
}

/// A tone that starts speech, then the quiet that ends it, in 50 ms pieces from `start`.
fn speak_then_pause(tap: &Tap, start: Instant) -> Result<usize> {
    let levels = [LOUD; 6].into_iter().chain([0; 14]);
    let mut count = 0;
    for (index, level) in levels.enumerate() {
        let bytes = (0..PIECE)
            .flat_map(|n| {
                let k = index * PIECE + n;
                let sample = if (k * 880 / 16_000).is_multiple_of(2) {
                    level
                } else {
                    -level
                };
                sample.to_le_bytes()
            })
            .collect();
        let sound = Sound::new(bytes, start + lasting(index * PIECE))?;
        ensure!(tap.tell(Captured::Sound(sound)), "nobody captures");
        count += 1;
    }
    Ok(count)
}

fn asked(events: &[RunEvent], run: RunId) -> Option<&str> {
    events.iter().find_map(|event| {
        if let RunEvent::Transcript {
            run: shown,
            text,
            stage: TranscriptStage::Final,
        } = event
            && *shown == run
        {
            return Some(text.as_str());
        }
        None
    })
}

#[test]
fn a_held_utterance_is_asked_with_its_words_once_the_key_is_let_go() -> Result<()> {
    let rig = held()?;
    rig.bridge.send(RunCommand::Speak {})?;
    let run = shown(&rig.told)?;
    let (feed, _) = rig.sessions.recv_timeout(WAIT)?;
    say(&feed, words("open the"))?;
    say(&feed, words("report"))?;
    assert_eq!(partial(&rig.told)?, "open the");
    assert_eq!(partial(&rig.told)?, "open the report");
    rig.bridge.send(RunCommand::EndSpeech { keep: true })?;
    stop_asked(&feed)?;
    say(&feed, Heard::Ended(Why::Stopped))?;
    let events = events_until_end(&rig.told)?;
    assert_eq!(asked(&events, run), Some("open the report"), "{events:?}");
    assert!(
        matches!(events.last(), Some(RunEvent::Finished { run: ended, .. }) if *ended == run),
        "{events:?}"
    );
    Ok(())
}

#[test]
fn a_dropped_utterance_is_never_asked() -> Result<()> {
    let rig = held()?;
    rig.bridge.send(RunCommand::Speak {})?;
    let run = shown(&rig.told)?;
    let (feed, _) = rig.sessions.recv_timeout(WAIT)?;
    say(&feed, words("open the report"))?;
    assert_eq!(partial(&rig.told)?, "open the report");
    rig.bridge.send(RunCommand::EndSpeech { keep: false })?;
    assert_eq!(
        event(&rig.told)?,
        RunEvent::Stopped {
            run,
            not_done: None
        }
    );
    nothing_more(&rig.told)?;
    assert!(matches!(feed.next(WAIT), Next::Dropped));
    Ok(())
}

#[test]
fn words_said_with_no_key_held_are_asked_once_speech_ends() -> Result<()> {
    let rig = rig(true, NEVER, None)?;
    let tap = rig.taps.recv_timeout(WAIT)?;
    let start = Instant::now();
    let count = speak_then_pause(&tap, start)?;
    let run = shown(&rig.told)?;
    let (feed, _) = rig.sessions.recv_timeout(WAIT)?;
    sounds_heard(&feed, count)?;
    say(
        &feed,
        Heard::Final(Phrase::new("open the report", Some(start))),
    )?;
    let events = events_until_end(&rig.told)?;
    assert_eq!(asked(&events, run), Some("open the report"), "{events:?}");
    Ok(())
}

#[test]
fn guesses_at_the_words_reach_the_page_in_order() -> Result<()> {
    let rig = held()?;
    rig.bridge.send(RunCommand::Speak {})?;
    shown(&rig.told)?;
    let (feed, _) = rig.sessions.recv_timeout(WAIT)?;
    let guesses = ["open", "open the", "open the report"];
    for guess in guesses {
        say(&feed, Heard::Interim(Phrase::new(guess, None)))?;
    }
    for guess in guesses {
        assert_eq!(partial(&rig.told)?, guess);
    }
    Ok(())
}

#[test]
fn with_no_ear_a_press_is_told_speech_is_unavailable() -> Result<()> {
    let (bridge, told) = bridge(Plan::Answer, SEEING)?;
    bridge.send(RunCommand::Speak {})?;
    let RunEvent::Started { run } = event(&told)? else {
        bail!("no start");
    };
    assert_eq!(
        event(&told)?,
        RunEvent::Failed {
            run,
            failure: Failure::SpeechUnavailable {}
        }
    );
    Ok(())
}

#[test]
fn a_refused_microphone_is_told_and_a_press_asks_for_its_permission() -> Result<()> {
    let rig = rig(false, NEVER, Some(MicrophoneFault::NotAllowed))?;
    assert!(matches!(
        rig.told.recv_timeout(WAIT)?,
        Told::Deaf(MicrophoneFault::NotAllowed)
    ));
    rig.bridge.send(RunCommand::Speak {})?;
    let run = shown(&rig.told)?;
    assert_eq!(
        event(&rig.told)?,
        RunEvent::Failed {
            run,
            failure: Failure::PermissionMissing {
                permission: Permission::Microphone
            }
        }
    );
    Ok(())
}

#[test]
fn speech_with_no_words_and_no_key_held_ends_quietly() -> Result<()> {
    let rig = rig(true, Duration::from_millis(100), None)?;
    let tap = rig.taps.recv_timeout(WAIT)?;
    speak_then_pause(&tap, Instant::now())?;
    let run = shown(&rig.told)?;
    assert_eq!(
        event(&rig.told)?,
        RunEvent::Stopped {
            run,
            not_done: None
        }
    );
    nothing_more(&rig.told)?;
    Ok(())
}

#[test]
fn a_held_utterance_with_no_words_says_nothing_was_heard() -> Result<()> {
    let rig = held()?;
    rig.bridge.send(RunCommand::Speak {})?;
    let run = shown(&rig.told)?;
    let (feed, _) = rig.sessions.recv_timeout(WAIT)?;
    rig.bridge.send(RunCommand::EndSpeech { keep: true })?;
    stop_asked(&feed)?;
    say(&feed, Heard::Ended(Why::Stopped))?;
    assert_eq!(
        event(&rig.told)?,
        RunEvent::Failed {
            run,
            failure: Failure::NothingHeard {
                heard_words_before: false
            }
        }
    );
    Ok(())
}

#[test]
fn a_stop_while_words_are_spoken_ends_the_utterance_unasked() -> Result<()> {
    let rig = held()?;
    rig.bridge.send(RunCommand::Speak {})?;
    let run = shown(&rig.told)?;
    let (feed, _) = rig.sessions.recv_timeout(WAIT)?;
    say(&feed, words("open the report"))?;
    assert_eq!(partial(&rig.told)?, "open the report");
    rig.bridge.send(RunCommand::Stop { run })?;
    assert_eq!(
        event(&rig.told)?,
        RunEvent::Stopped {
            run,
            not_done: None
        }
    );
    rig.bridge.send(RunCommand::EndSpeech { keep: true })?;
    nothing_more(&rig.told)?;
    Ok(())
}

#[test]
fn the_ear_is_given_the_names_on_the_screen_likeliest_first() -> Result<()> {
    let rig = held()?;
    let by = Instant::now() + WAIT;
    loop {
        rig.bridge.send(RunCommand::Speak {})?;
        let (_feed, vocabulary) = rig.sessions.recv_timeout(WAIT)?;
        rig.bridge.send(RunCommand::EndSpeech { keep: false })?;
        if !vocabulary.is_empty() {
            let terms: Vec<&str> = vocabulary.terms().collect();
            assert_eq!(terms, ["Editor", "Quarterly plan", "Search"]);
            return Ok(());
        }
        ensure!(Instant::now() < by, "the screen never reached the ear");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn the_microphone_opens_at_once_so_the_first_words_are_not_lost() -> Result<()> {
    let rig = held()?;
    let tap = rig.taps.recv_timeout(WAIT).context("no microphone")?;
    let start = Instant::now();
    speak_then_pause(&tap, start)?;
    std::thread::sleep(Duration::from_millis(100));
    rig.bridge.send(RunCommand::Speak {})?;
    let (feed, _) = rig.sessions.recv_timeout(WAIT)?;
    let Next::Order(Order::Sound(first)) = feed.next(WAIT) else {
        bail!("no sound kept from before the press");
    };
    assert_eq!(first.at(), start + lasting(14 * PIECE));
    Ok(())
}
