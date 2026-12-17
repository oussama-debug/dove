use std::collections::{HashMap, VecDeque};
use std::time::{SystemTime, UNIX_EPOCH};

use dove_contract::live::RequestId;
use dove_contract::run::{Check, Failure, NotDoneReason, RunEvent, TranscriptStage};
use dove_contract::value::{RunId, ShortText};
use dove_runtime::board::{Finish, Report, Words};
use dove_runtime::clock::Mark;
use uuid::Uuid;

/// The run ids of one launch: each holds the launch, and its request's number or, for words still
/// being spoken, its utterance's number with the top bit set, which no request number reaches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Launch(u64);

const UTTERANCE: u64 = 1 << 63;

impl Launch {
    pub const fn new(seed: u64) -> Self {
        Self(seed)
    }

    /// A launch told from every other by the nanosecond it began.
    pub fn now() -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .ok()
            .and_then(|since| u64::try_from(since.as_nanos()).ok());
        Self(nanos.unwrap_or_default())
    }

    pub fn run(self, request: RequestId) -> RunId {
        RunId::new(Uuid::from_u64_pair(self.0, request.get()))
    }

    /// The run shown from the moment an utterance starts, before it is a request.
    pub fn utterance(self, number: u64) -> RunId {
        RunId::new(Uuid::from_u64_pair(self.0, UTTERANCE | number))
    }
}

/// Turns the runtime's reports into the events the pages already show: a run starts with the words
/// asked, and ends finished, stopped or failed. Steps are not shown yet.
#[derive(Debug)]
pub struct Translator {
    launch: Launch,
    runs: HashMap<RequestId, Run>,
    /// For each ask handed to the runtime and not reported yet, in order, the run already shown for
    /// it, if any. The runtime reports each ask once, in the order it was given.
    shown: VecDeque<Option<RunId>>,
}

#[derive(Debug)]
struct Run {
    id: RunId,
    said: Option<Words>,
    acted: bool,
    observed: bool,
}

impl Translator {
    pub fn new(launch: Launch) -> Self {
        Self {
            launch,
            runs: HashMap::new(),
            shown: VecDeque::new(),
        }
    }

    /// Called as each ask is handed to the runtime: `shown` is the run already showing its words.
    pub fn asking(&mut self, shown: Option<RunId>) {
        self.shown.push_back(shown);
    }

    /// The request a run shows, while it runs.
    pub fn request(&self, run: RunId) -> Option<RequestId> {
        self.runs
            .iter()
            .find_map(|(request, shown)| (shown.id == run).then_some(*request))
    }

    pub fn read(&mut self, report: Report) -> Vec<RunEvent> {
        match report {
            Report::Asked { request, words } => self.asked(request, words.as_str()),
            Report::Said { request, words } => {
                self.note(request, |run| run.said = Some(words));
                Vec::new()
            }
            Report::Acted {
                request, outcome, ..
            } => {
                self.note(request, |run| run.acted |= outcome.may_have_acted());
                Vec::new()
            }
            Report::Marked {
                request,
                mark: Mark::Observed,
                ..
            } => {
                self.note(request, |run| run.observed = true);
                Vec::new()
            }
            Report::Finished { request, finish } => self
                .runs
                .remove(&request)
                .map(|run| vec![ended(run, finish)])
                .unwrap_or_default(),
            Report::Queued { .. }
            | Report::Started { .. }
            | Report::Marked { .. }
            | Report::Dropped { .. } => Vec::new(),
        }
    }

    fn asked(&mut self, request: RequestId, words: &str) -> Vec<RunEvent> {
        let shown = self.shown.pop_front().flatten();
        let run = shown.unwrap_or_else(|| self.launch.run(request));
        self.runs.insert(
            request,
            Run {
                id: run,
                said: None,
                acted: false,
                observed: false,
            },
        );
        let transcript = RunEvent::Transcript {
            run,
            text: words.to_owned(),
            stage: TranscriptStage::Final,
        };
        match shown {
            Some(_) => vec![transcript],
            None => vec![RunEvent::Started { run }, transcript],
        }
    }

    fn note(&mut self, request: RequestId, change: impl FnOnce(&mut Run)) {
        if let Some(run) = self.runs.get_mut(&request) {
            change(run);
        }
    }
}

/// Why a request turned away for a full queue never started; it is not a fault.
const BUSY: &str = "Too much was already waiting, so it never started";

fn ended(run: Run, finish: Finish) -> RunEvent {
    let id = run.id;
    match finish {
        Finish::Done if run.observed => {
            finished(run, "The screen showed it", |what| Check::Seen { what })
        }
        Finish::Done if run.acted => finished(run, "Nothing on the screen showed it", |why| {
            Check::NotSeen { why }
        }),
        Finish::Done => finished(run, "Nothing was done", |why| Check::NotDone {
            why,
            reason: NotDoneReason::ModelSaid,
        }),
        Finish::Failed => finished(run, "The model could not finish", |why| Check::NotDone {
            why,
            reason: NotDoneReason::ModelFailed,
        }),
        Finish::TooLong => finished(run, "It took too many steps", |why| Check::NotDone {
            why,
            reason: NotDoneReason::ModelFailed,
        }),
        Finish::Stopped => RunEvent::Stopped {
            run: id,
            not_done: None,
        },
        Finish::QueueFull => turned_away(id),
    }
}

/// A run that never started because too much was already waiting.
pub fn turned_away(run: RunId) -> RunEvent {
    RunEvent::Stopped {
        run,
        not_done: ShortText::try_from(BUSY.to_owned()).ok(),
    }
}

fn finished(run: Run, words: &str, check: impl FnOnce(ShortText) -> Check) -> RunEvent {
    match ShortText::try_from(words.to_owned()) {
        Ok(text) => RunEvent::Finished {
            run: run.id,
            summary: run.said.map_or_else(|| "Done".to_owned(), String::from),
            check: check(text),
        },
        Err(_) => RunEvent::Failed {
            run: run.id,
            failure: Failure::Unexpected {},
        },
    }
}
