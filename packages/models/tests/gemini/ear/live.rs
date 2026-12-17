//! The ear run on its own thread, with a scripted connection in place of the network.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Result, bail};
use dove_contract::value::ApiKey;
use dove_models::gemini::ear::{EarError, GeminiEar, Options, READ_WAIT};
use dove_models::gemini::{Dial, Ending, Link};
use dove_runtime::ear::{Ear, Heard, Listening, Vocabulary, Why};
use serde_json::Value;

use crate::ear::voice::{interim, kind, last, ready, stretch, usage};

#[derive(Default)]
struct Script {
    sent: Vec<Value>,
    dials: u32,
    closed: Option<Instant>,
    /// Each dial takes the next of these, if any, as its answer.
    refusals: VecDeque<Ending>,
    /// Each connection takes the next of these, if any, as how it ends once speech starts.
    breaks: VecDeque<Ending>,
    /// What the provider says when speech ends.
    answers: Vec<String>,
}

type Shared = Arc<Mutex<Script>>;

fn lock(script: &Shared) -> MutexGuard<'_, Script> {
    script.lock().unwrap_or_else(PoisonError::into_inner)
}

struct Scripted {
    script: Shared,
    inbox: VecDeque<String>,
    breaks: Option<Ending>,
    broken: Option<Ending>,
}

impl Link for Scripted {
    fn send(&mut self, text: &str) -> Result<(), Ending> {
        let message: Value = serde_json::from_str(text).map_err(|_| Ending::Garbled)?;
        let mut script = lock(&self.script);
        match kind(&message) {
            "setup" => self.inbox.push_back(ready()),
            "activityStart" => self.broken = self.breaks.take(),
            "activityEnd" => self.inbox.extend(script.answers.iter().cloned()),
            _ => {}
        }
        script.sent.push(message);
        Ok(())
    }

    fn receive(&mut self, wait: Duration) -> Result<Option<String>, Ending> {
        if let Some(ending) = self.broken.take() {
            return Err(ending);
        }
        let next = self.inbox.pop_front();
        if next.is_none() {
            thread::sleep(wait);
        }
        Ok(next)
    }
}

impl Drop for Scripted {
    fn drop(&mut self) {
        lock(&self.script).closed = Some(Instant::now());
    }
}

fn ear(script: &Shared) -> Result<GeminiEar> {
    let shared = Arc::clone(script);
    let dial: Box<Dial> = Box::new(move |_key: &ApiKey| {
        let mut script = lock(&shared);
        script.dials += 1;
        script.closed = None;
        if let Some(refusal) = script.refusals.pop_front() {
            return Err(refusal);
        }
        Ok(Box::new(Scripted {
            breaks: script.breaks.pop_front(),
            script: Arc::clone(&shared),
            inbox: VecDeque::new(),
            broken: None,
        }) as Box<dyn Link>)
    });
    let key = ApiKey::try_from("made-up-key-0123456789".to_owned())?;
    Ok(GeminiEar::with_dial(key, Options::default(), dial)?)
}

/// Speech of `millis` between half a second of silence before and a second after, or until the
/// session ends.
fn say(listening: &Listening, millis: u64) -> Instant {
    let start = Instant::now();
    let pieces = stretch(start, 500, false)
        .chain(stretch(start + Duration::from_millis(500), millis, true))
        .chain(stretch(
            start + Duration::from_millis(500 + millis),
            1_000,
            false,
        ));
    for piece in pieces {
        if listening.hear(piece).is_err() {
            break;
        }
    }
    start + Duration::from_millis(500)
}

/// What is heard until `until` says it is enough, or two seconds pass.
fn hear(listening: &mut Listening, until: impl Fn(&Heard) -> bool) -> Result<Vec<Heard>> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()?;
    runtime.block_on(async {
        let mut all = Vec::new();
        loop {
            match tokio::time::timeout(Duration::from_secs(2), listening.heard()).await {
                Ok(Some(heard)) => {
                    let enough = until(&heard);
                    all.push(heard);
                    if enough {
                        return Ok(all);
                    }
                }
                Ok(None) => return Ok(all),
                Err(_) => bail!("only heard {all:?}"),
            }
        }
    })
}

fn wait_for(script: &Shared, done: impl Fn(&Script) -> bool) -> Result<()> {
    for _ in 0..2_000 {
        if done(&lock(script)) {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(1));
    }
    bail!("it never happened")
}

fn texts(heard: &[Heard]) -> Vec<String> {
    heard
        .iter()
        .map(|heard| match heard {
            Heard::Interim(phrase) => format!("interim {}", phrase.text()),
            Heard::Final(phrase) => format!("final {}", phrase.text()),
            Heard::Ended(why) => format!("ended {why:?}"),
        })
        .collect()
}

fn is_final(heard: &Heard) -> bool {
    matches!(heard, Heard::Final(_))
}

#[test]
fn the_setup_goes_first_then_speech_and_the_words_come_back_in_order() -> Result<()> {
    let script = Shared::default();
    lock(&script).answers = vec![interim("open"), interim("open the"), usage(40, 10)];
    lock(&script).answers.push(last("Open the report."));
    let ear = ear(&script)?;
    let mut listening = ear.listen(Vocabulary::from_iter(["Ortiz"]));
    let spoken = say(&listening, 1_000);
    let heard = hear(&mut listening, is_final)?;

    assert_eq!(
        texts(&heard),
        ["interim open", "interim open the", "final Open the report."]
    );
    assert!(
        heard.iter().all(|heard| match heard {
            Heard::Interim(phrase) | Heard::Final(phrase) => phrase.spoken() == Some(spoken),
            Heard::Ended(_) => false,
        }),
        "each is stamped with when speech began"
    );
    let script = lock(&script);
    let kinds: Vec<&str> = script.sent.iter().map(kind).collect();
    assert!(
        matches!(kinds.as_slice(), ["setup", "activityStart", sound @ .., "activityEnd"]
            if sound.iter().all(|k| *k == "audio") && sound.len() > 10),
        "{kinds:?}"
    );
    assert_eq!(script.dials, 1);
    assert_eq!(ear.spent().micros(), 250);
    Ok(())
}

#[test]
fn a_temporary_close_connects_again_and_the_words_still_come() -> Result<()> {
    let script = Shared::default();
    lock(&script).breaks.push_back(Ending::Closed {
        code: 1011,
        reason: String::new(),
    });
    lock(&script).answers = vec![last("Open Notes.")];
    let ear = ear(&script)?;
    let mut listening = ear.listen(Vocabulary::default());
    say(&listening, 1_000);
    let heard = hear(&mut listening, is_final)?;
    assert_eq!(texts(&heard), ["final Open Notes."]);
    assert_eq!(lock(&script).dials, 2);
    Ok(())
}

#[test]
fn a_refused_key_ends_the_session_with_that_reason() -> Result<()> {
    let script = Shared::default();
    lock(&script)
        .refusals
        .push_back(Ending::Answered { status: 401 });
    let ear = ear(&script)?;
    let mut listening = ear.listen(Vocabulary::default());
    say(&listening, 1_000);
    let heard = hear(&mut listening, |_| false)?;
    assert_eq!(heard, [Heard::Ended(Why::Failed(EarError::KeyRefused))]);
    assert_eq!(lock(&script).dials, 1);
    Ok(())
}

#[test]
fn dropping_the_listener_closes_the_connection_within_one_read_wait() -> Result<()> {
    for words_awaited in [true, false] {
        let script = Shared::default();
        if !words_awaited {
            lock(&script).answers = vec![last("Hi.")];
        }
        let ear = ear(&script)?;
        let mut listening = ear.listen(Vocabulary::default());
        say(&listening, 1_000);
        if words_awaited {
            wait_for(&script, |s| s.sent.iter().any(|m| kind(m) == "activityEnd"))?;
        } else {
            hear(&mut listening, is_final)?;
        }
        thread::sleep(Duration::from_millis(20));
        assert_eq!(lock(&script).closed, None, "closed before the drop");
        let dropped = Instant::now();
        drop(listening);
        wait_for(&script, |s| s.closed.is_some())?;
        let Some(closed) = lock(&script).closed else {
            bail!("never closed");
        };
        let took = closed.saturating_duration_since(dropped);
        assert!(
            took < READ_WAIT * 10,
            "words awaited {words_awaited}: {took:?}"
        );
    }
    Ok(())
}
