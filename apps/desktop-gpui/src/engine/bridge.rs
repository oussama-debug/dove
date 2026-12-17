use std::collections::HashSet;
use std::fmt;
use std::future::{Future, poll_fn};
use std::io;
use std::pin::pin;
use std::sync::Arc;
use std::sync::mpsc as std_mpsc;
use std::task::Poll;
use std::thread;
use std::time::Instant;

use dove_contract::live::RequestId;
use dove_contract::run::{Failure, Instruction, RunCommand, RunEvent};
use dove_contract::value::RunId;
use dove_eyes::desktop::{self, Desktop, Running, Sight, WatchFailed};
use dove_eyes::frames::{Camera, CameraFailed, FrameSink};
use dove_runtime::board::Report;
use dove_runtime::ear::MicrophoneFault;
use dove_runtime::shell::{self, Handle, Mind};
use dove_tools::hands::{Executor, PlannedHands};
use dove_tools::registry::Tools;
use tokio::runtime::Builder;
use tokio::sync::mpsc::error::TrySendError;
use tokio::sync::{Notify, mpsc, watch};

use crate::engine::speech::{Hearing, Heeded, Woke};
use crate::engine::{Launch, Off, Speech, Translator, report};

/// Commands the engine has not taken yet; past this many, more are refused as busy.
const MOST_ASKS: usize = 64;

/// What the engine is built from; the composition root picks each part.
#[derive(Debug)]
pub struct Parts<D, M, E, C> {
    pub desktop: D,
    pub mind: M,
    pub executor: E,
    pub tools: Arc<Tools>,
    pub camera: C,
    /// Where the camera's frames go; the planner reads the newest from the other end.
    pub sink: FrameSink,
    /// With none, only typed requests are taken.
    pub speech: Option<Speech>,
}

/// What the engine tells the shell.
pub enum Told {
    Run(Box<RunEvent>),
    /// Part of what the engine sees is missing until a permission is given.
    Blind(Blindness),
    /// The microphone stopped; for a refusal, until its permission is given.
    Deaf(MicrophoneFault),
    /// The engine has ended and takes nothing more. Any run it showed that had not ended was told
    /// as failed just before.
    Ended,
}

/// A run's events hold the person's words and what the model said, so only which run is shown.
impl fmt::Debug for Told {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Run(_) => formatter.write_str("Run(..)"),
            Self::Blind(blindness) => formatter.debug_tuple("Blind").field(blindness).finish(),
            Self::Deaf(fault) => formatter.debug_tuple("Deaf").field(fault).finish(),
            Self::Ended => formatter.write_str("Ended"),
        }
    }
}

/// What the engine cannot see, and why.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blindness {
    /// Changes to the desktop cannot be watched.
    Watch(WatchFailed),
    /// The desktop can be watched but not read.
    Read,
    /// The screen cannot be filmed, so the planner gets no pictures.
    Film(CameraFailed),
}

#[derive(Debug, thiserror::Error)]
pub enum Refused {
    #[error("the engine cannot do this yet")]
    NotYet,
    #[error("the engine has too many commands waiting")]
    Busy,
    #[error("the engine has stopped")]
    Stopped,
    #[error(transparent)]
    Off(Off),
}

/// The island's way into the engine, which runs on a thread of its own.
#[derive(Debug)]
pub struct Bridge {
    asks: mpsc::Sender<Ask>,
}

#[derive(Debug)]
enum Ask {
    Words(Instruction, Instant),
    Stop(RunId, Instant),
    Speak(Instant),
    EndSpeech { keep: bool, at: Instant },
}

/// What goes on to the runtime, in the order it was decided.
#[derive(Debug)]
enum Carried {
    Words(Instruction, Instant),
    Stop(RequestId, Instant),
}

/// `tell` is called on a thread of its own, so a slow shell never holds up the engine.
///
/// # Errors
/// When the engine's threads or its runtime cannot be made.
pub fn start<D: Desktop, M: Mind, E: Executor, C: Camera>(
    parts: Parts<D, M, E, C>,
    tell: impl FnMut(Told) + Send + 'static,
) -> io::Result<Bridge> {
    let runtime = Builder::new_current_thread().enable_time().build()?;
    let (asks, waiting) = mpsc::channel(MOST_ASKS);
    let (told, heard) = std_mpsc::channel();
    let launch = Launch::now();
    thread::Builder::new()
        .name("dove-tell".to_owned())
        .spawn(move || relay(&heard, tell))?;
    thread::Builder::new()
        .name("dove-runtime".to_owned())
        .spawn(move || runtime.block_on(serve(parts, waiting, told, launch)))?;
    Ok(Bridge { asks })
}

impl Bridge {
    /// # Errors
    /// `NotYet` for what the engine does not do yet, `Busy` when too many commands wait, and
    /// `Stopped` once the engine has ended.
    pub fn send(&self, command: RunCommand) -> Result<(), Refused> {
        let at = Instant::now();
        let ask = match command {
            RunCommand::Start { instruction } => Ask::Words(instruction, at),
            RunCommand::Stop { run } => Ask::Stop(run, at),
            RunCommand::Speak {} => Ask::Speak(at),
            RunCommand::EndSpeech { keep } => Ask::EndSpeech { keep, at },
            RunCommand::Approve { .. }
            | RunCommand::Deny { .. }
            | RunCommand::Hold { .. }
            | RunCommand::Pause { .. }
            | RunCommand::Resume { .. }
            | RunCommand::AnswerUnknown { .. }
            | RunCommand::AnswerQuestion { .. }
            | RunCommand::AddWords { .. } => return Err(Refused::NotYet),
        };
        self.asks.try_send(ask).map_err(|refused| match refused {
            TrySendError::Full(_) => Refused::Busy,
            TrySendError::Closed(_) => Refused::Stopped,
        })
    }
}

/// Hands what the engine tells to the shell. Once the engine's thread has ended, however it ended,
/// each run it showed that had not ended is told as failed, and then the end.
pub fn relay(heard: &std_mpsc::Receiver<Told>, mut tell: impl FnMut(Told)) {
    let mut open = HashSet::new();
    for told in heard {
        if let Told::Run(event) = &told {
            follow(&mut open, event);
        }
        tell(told);
    }
    for run in open {
        let failure = Failure::Unexpected {};
        tell(Told::Run(Box::new(RunEvent::Failed { run, failure })));
    }
    tell(Told::Ended);
}

fn follow(open: &mut HashSet<RunId>, event: &RunEvent) {
    if let RunEvent::Started { run } = event {
        open.insert(*run);
    } else if let RunEvent::Finished { run, .. }
    | RunEvent::Stopped { run, .. }
    | RunEvent::Failed { run, .. } = event
    {
        open.remove(run);
    }
}

async fn serve<D: Desktop, M: Mind, E: Executor, C: Camera>(
    parts: Parts<D, M, E, C>,
    waiting: mpsc::Receiver<Ask>,
    told: std_mpsc::Sender<Told>,
    launch: Launch,
) {
    let filming = film(parts.camera, parts.sink, &told).await;
    let (screen, eyes) = desktop::start(parts.desktop, desktop::Settings::default());
    tokio::spawn(watch_sight(eyes.sight(), told.clone()));
    let hands = PlannedHands::new(parts.tools, parts.executor);
    let hearing = Hearing::new(launch, parts.speech, screen.clone());
    let (handle, reports, coordinator) =
        shell::start(parts.mind, hands, screen, shell::Settings::default());
    tokio::spawn(coordinator.run());
    let blind = told.clone();
    tokio::spawn(async move {
        if let Err(failed) = eyes.run().await {
            blind.send(Told::Blind(Blindness::Watch(failed))).ok();
        }
    });
    let (carrying, carried) = mpsc::channel(MOST_ASKS);
    let room = Arc::new(Notify::new());
    tokio::spawn(carry(carried, handle, Arc::clone(&room)));
    let front = Front {
        translator: Translator::new(launch),
        hearing: Some(hearing),
        carrying: Some(carrying),
        room,
        told,
    };
    front.run(waiting, reports).await;
    if let Some(running) = filming {
        tokio::task::spawn_blocking(move || drop(running))
            .await
            .ok();
    }
}

/// The one owner of what the island sees: its commands, the person's speech and the runtime's
/// reports meet here, so a run shown while words are spoken is the run their request shows.
struct Front {
    translator: Translator,
    /// Gone once the bridge is, so the microphone closes.
    hearing: Option<Hearing>,
    /// Gone once the bridge is, so whatever still runs is stopped. The island's commands are taken
    /// only while it has room, so the ones past it wait and are refused as busy.
    carrying: Option<mpsc::Sender<Carried>>,
    /// Told each time the runtime takes what was carried.
    room: Arc<Notify>,
    told: std_mpsc::Sender<Told>,
}

enum Next {
    Ask(Option<Ask>),
    Report(Option<Report>),
    Heard(Woke),
    Room,
}

impl Front {
    async fn run(mut self, mut waiting: mpsc::Receiver<Ask>, mut reports: mpsc::Receiver<Report>) {
        let mut heeded = Vec::new();
        loop {
            let next = self.next(&mut waiting, &mut reports).await;
            if !self.take(next, &mut heeded) || !self.heed(&mut heeded) {
                return;
            }
        }
    }

    /// Reports first, so the runtime is never held up; the island's commands only while there is room
    /// to carry them.
    async fn next(
        &mut self,
        waiting: &mut mpsc::Receiver<Ask>,
        reports: &mut mpsc::Receiver<Report>,
    ) -> Next {
        let open = self.carrying.as_ref().map(mpsc::Sender::capacity);
        let mut room = pin!(self.room.notified());
        let mut hearing = pin!(async {
            match self.hearing.as_mut() {
                Some(hearing) => hearing.next().await,
                None => std::future::pending().await,
            }
        });
        poll_fn(|context| {
            if let Poll::Ready(report) = reports.poll_recv(context) {
                return Poll::Ready(Next::Report(report));
            }
            match open {
                Some(0) => {
                    if room.as_mut().poll(context).is_ready() {
                        return Poll::Ready(Next::Room);
                    }
                }
                Some(_) => {
                    if let Poll::Ready(ask) = waiting.poll_recv(context) {
                        return Poll::Ready(Next::Ask(ask));
                    }
                }
                None => {}
            }
            hearing.as_mut().poll(context).map(Next::Heard)
        })
        .await
    }

    /// False once the runtime has ended or the shell is gone.
    fn take(&mut self, next: Next, heeded: &mut Vec<Heeded>) -> bool {
        match next {
            Next::Report(Some(report)) => {
                let events = self.translator.read(report);
                return self.show(events);
            }
            Next::Report(None) => return false,
            Next::Ask(Some(ask)) => self.ask(ask, heeded),
            Next::Ask(None) => {
                self.hearing = None;
                self.carrying = None;
            }
            Next::Heard(woke) => {
                if let Some(hearing) = self.hearing.as_mut() {
                    hearing.woke(woke, Instant::now(), heeded);
                }
            }
            Next::Room => {}
        }
        true
    }

    fn ask(&mut self, ask: Ask, heeded: &mut Vec<Heeded>) {
        match ask {
            Ask::Words(words, at) => {
                if self.carry(Carried::Words(words, at)) {
                    self.translator.asking(None);
                }
            }
            Ask::Stop(run, at) => {
                let stopped = self
                    .hearing
                    .as_mut()
                    .is_some_and(|hearing| hearing.stop(run, heeded));
                if !stopped && let Some(request) = self.translator.request(run) {
                    self.carry(Carried::Stop(request, at));
                }
            }
            Ask::Speak(at) => {
                if let Some(hearing) = self.hearing.as_mut() {
                    hearing.speak(at, heeded);
                }
            }
            Ask::EndSpeech { keep, at } => {
                if let Some(hearing) = self.hearing.as_mut() {
                    hearing.end_speech(keep, at, heeded);
                }
            }
        }
    }

    /// False once the shell is gone.
    fn heed(&mut self, heeded: &mut Vec<Heeded>) -> bool {
        for heeded in heeded.drain(..) {
            let told = match heeded {
                Heeded::Show(event) => Told::Run(Box::new(event)),
                Heeded::Ask { words, at, run } => {
                    if self.carry(Carried::Words(words, at)) {
                        self.translator.asking(Some(run));
                        continue;
                    }
                    Told::Run(Box::new(report::turned_away(run)))
                }
                Heeded::Deaf(fault) => Told::Deaf(fault),
            };
            if self.told.send(told).is_err() {
                return false;
            }
        }
        true
    }

    /// False once the shell is gone.
    fn show(&self, events: Vec<RunEvent>) -> bool {
        events
            .into_iter()
            .all(|event| self.told.send(Told::Run(Box::new(event))).is_ok())
    }

    /// False when there was no room, or the runtime has stopped.
    fn carry(&self, carried: Carried) -> bool {
        self.carrying
            .as_ref()
            .is_some_and(|carrying| carrying.try_send(carried).is_ok())
    }
}

/// Starts filming off the async thread. Without pictures the engine still runs on the desktop's
/// text, so a camera that cannot start is told, not fatal.
async fn film<C: Camera>(
    camera: C,
    sink: FrameSink,
    told: &std_mpsc::Sender<Told>,
) -> Option<Running> {
    let started = tokio::task::spawn_blocking(move || camera.film(sink)).await;
    match started {
        Ok(Ok(running)) => Some(running),
        Ok(Err(failed)) => {
            told.send(Told::Blind(Blindness::Film(failed))).ok();
            None
        }
        Err(_) => {
            told.send(Told::Blind(Blindness::Film(CameraFailed::NoDisplay)))
                .ok();
            None
        }
    }
}

/// Tells each time the eyes go blind for want of a permission.
async fn watch_sight(mut sight: watch::Receiver<Sight>, told: std_mpsc::Sender<Told>) {
    while sight.changed().await.is_ok() {
        let blind = sight.borrow_and_update().blind;
        if blind && told.send(Told::Blind(Blindness::Read)).is_err() {
            return;
        }
    }
}

/// Carries what was decided to the runtime, in order. Once nothing more comes, whatever still runs
/// is stopped, so the engine can end.
async fn carry(mut carried: mpsc::Receiver<Carried>, handle: Handle, room: Arc<Notify>) {
    while let Some(next) = carried.recv().await {
        room.notify_one();
        let sent = match next {
            Carried::Words(words, at) => handle.ask(words, at).await,
            Carried::Stop(request, at) => handle.stop(request, at).await,
        };
        if sent.is_err() {
            return;
        }
    }
    handle.stop_all(Instant::now()).await.ok();
}
