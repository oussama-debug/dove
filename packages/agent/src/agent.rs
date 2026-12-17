use std::fmt;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use dove_contract::app::Rules;
use dove_contract::run::{RunCommand, RunEvent};

use crate::ports::{Apps, Elements, Input, Microphone, Model, Speech, Takeover};
use crate::run::{Driver, Engine, Event, Now, Trace};

/// What the engine uses to hear, read and act on the computer. Each one is a port, so tests pass fakes.
pub struct Adapters {
    pub speech: Box<dyn Speech>,
    pub apps: Box<dyn Apps>,
    pub elements: Box<dyn Elements>,
    pub input: Box<dyn Input>,
    pub takeover: Box<dyn Takeover>,
    /// Reads a sentence that is not a known command; with none, such a sentence is not understood.
    pub model: Option<Box<dyn Model>>,
    /// With a model that takes sound, the person is heard through it and `speech` is not used.
    pub microphone: Option<Box<dyn Microphone>>,
    /// Takes the engine's timings lines.
    pub trace: Box<dyn Fn(Trace) + Send>,
}

/// The engine runs on its own thread with one inbox; `send` only queues.
pub struct Agent {
    inbox: Sender<Event>,
}

impl Agent {
    /// `hear` is called on the engine thread, in order, for every event of every run.
    pub fn start(
        adapters: Adapters,
        rules: Rules,
        hear: Box<dyn Fn(RunEvent) + Send>,
    ) -> Result<Self, StartError> {
        let (inbox, inputs) = mpsc::channel();
        let driver = Driver::new(adapters, hear, inbox.clone(), Arc::new(now));
        thread::Builder::new()
            .name("dove-agent".to_owned())
            .spawn(move || serve(driver, rules, &inputs))
            .map_err(StartError::Thread)?;
        Ok(Self { inbox })
    }

    /// Fails only when the engine thread has ended.
    pub fn send(&self, command: RunCommand) -> Result<(), Stopped> {
        self.inbox
            .send(Event::Command(command))
            .map_err(|_| Stopped)
    }
}

impl fmt::Debug for Adapters {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Adapters")
    }
}

impl fmt::Debug for Agent {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Agent")
    }
}

/// The engine loop: one input at a time, and a tick when the engine's wake time comes.
/// shortcut: the driver's callbacks hold the inbox open, so this thread lives as long as the process;
/// add an end signal if an `Agent` is ever made more than once.
fn serve(mut driver: Driver, rules: Rules, inputs: &Receiver<Event>) {
    let mut engine = Engine::new(rules, seed());
    loop {
        let input = match engine.next_wake() {
            Some(at) => match inputs.recv_timeout(at.saturating_duration_since(Instant::now())) {
                Ok(input) => input,
                Err(RecvTimeoutError::Timeout) => Event::Tick,
                Err(RecvTimeoutError::Disconnected) => return,
            },
            None => match inputs.recv() {
                Ok(input) => input,
                Err(_) => return,
            },
        };
        driver.handle(&mut engine, input);
    }
}

fn now() -> Now {
    let unix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    Now {
        at: Instant::now(),
        unix_s: u32::try_from(unix.as_secs()).unwrap_or(u32::MAX),
    }
}

/// Keeps ids apart between launches.
fn seed() -> u64 {
    let unix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    u64::try_from(unix.as_nanos()).unwrap_or(u64::MAX)
}

#[derive(Debug, thiserror::Error)]
pub enum StartError {
    #[error("the engine thread could not start")]
    Thread(#[source] std::io::Error),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("the engine has stopped")]
pub struct Stopped;
