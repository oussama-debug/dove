//! The connection thread with a fake connection whose reads wait as long as they are told to.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Result, bail};
use dove_contract::value::ApiKey;
use dove_models::openai::{Dial, Heard, IDLE_LOOK, Line, Link, Trouble};

#[derive(Default)]
struct Log {
    reads: u32,
    sent: Vec<Instant>,
    closed: Option<Instant>,
}

type Shared = Arc<Mutex<Log>>;

fn lock(log: &Shared) -> MutexGuard<'_, Log> {
    log.lock().unwrap_or_else(PoisonError::into_inner)
}

struct Quiet(Shared);

impl Link for Quiet {
    fn send(&mut self, _text: &str) -> Result<(), Trouble> {
        lock(&self.0).sent.push(Instant::now());
        Ok(())
    }

    fn receive(&mut self, wait: Duration) -> Result<Option<String>, Trouble> {
        lock(&self.0).reads += 1;
        thread::sleep(wait);
        Ok(None)
    }
}

impl Drop for Quiet {
    fn drop(&mut self) {
        lock(&self.0).closed = Some(Instant::now());
    }
}

fn opened(log: &Shared) -> Result<Line> {
    let log = Arc::clone(log);
    let dial: Arc<Dial> =
        Arc::new(move |_key: &ApiKey| Ok(Box::new(Quiet(Arc::clone(&log))) as Box<dyn Link>));
    let key = Arc::new(ApiKey::try_from("made-up-key-0123456789".to_owned())?);
    let mut line = Line::open(dial, key);
    let runtime = tokio::runtime::Builder::new_current_thread().build()?;
    match runtime.block_on(line.hear()) {
        Heard::Open => Ok(line),
        Heard::Text(_) | Heard::Broken(_) => bail!("the line did not open"),
    }
}

fn wait_for(log: &Shared, done: impl Fn(&Log) -> bool) -> Result<()> {
    for _ in 0..1_000 {
        if done(&lock(log)) {
            return Ok(());
        }
        thread::sleep(Duration::from_micros(100));
    }
    bail!("it never happened")
}

#[test]
fn a_send_goes_out_at_once_and_a_resting_line_hardly_reads() -> Result<()> {
    let log = Shared::default();
    let line = opened(&log)?;
    let mut delays = Vec::new();
    for round in 0..20_u64 {
        thread::sleep(Duration::from_millis(7) + Duration::from_micros(round * 300));
        let asked = Instant::now();
        if line.send(Arc::from("{}")).is_err() {
            bail!("the line ended");
        }
        wait_for(&log, |log| log.sent.len() > delays.len())?;
        let Some(&sent) = lock(&log).sent.last() else {
            bail!("nothing sent");
        };
        delays.push(sent.saturating_duration_since(asked));
        line.rest();
    }
    delays.sort();
    let median = delays
        .get(delays.len() / 2)
        .copied()
        .unwrap_or(Duration::MAX);
    assert!(median < Duration::from_millis(1), "{delays:?}");

    let before = lock(&log).reads;
    thread::sleep(IDLE_LOOK * 3);
    let idle_reads = lock(&log).reads - before;
    assert!(idle_reads <= 5, "{idle_reads} reads while resting");
    Ok(())
}

#[test]
fn dropping_the_line_closes_the_connection_within_one_read_wait() -> Result<()> {
    for awaiting in [false, true] {
        let log = Shared::default();
        let line = opened(&log)?;
        if awaiting {
            if line.send(Arc::from("{}")).is_err() {
                bail!("the line ended");
            }
            wait_for(&log, |log| !log.sent.is_empty())?;
        }
        thread::sleep(Duration::from_millis(20));
        let dropped = Instant::now();
        drop(line);
        wait_for(&log, |log| log.closed.is_some())?;
        let Some(closed) = lock(&log).closed else {
            bail!("never closed");
        };
        let took = closed.saturating_duration_since(dropped);
        assert!(
            took < Duration::from_millis(50),
            "awaiting {awaiting}: {took:?}"
        );
    }
    Ok(())
}
