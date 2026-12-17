use std::collections::{HashSet, VecDeque};
use std::sync::Arc;
use std::time::Instant;

use dove_contract::live::{CallId, LaneId, Observation, Outcome, RequestId, ToolCall};
use dove_contract::run::Instruction;

use crate::board::{Effect, Finish, Report, Thought, Turn};
use crate::clock::Mark;

/// A request ends after this many planner turns, so a planner that loops stops costing.
pub const MOST_TURNS: u16 = 40;

/// One place a request runs. Calls run one at a time, in the order the planner made them.
#[derive(Debug)]
pub(crate) struct Lane {
    id: LaneId,
    work: Option<Work>,
}

#[derive(Debug)]
struct Work {
    request: RequestId,
    thinking: bool,
    running: Option<CallId>,
    pending: VecDeque<Waiting>,
    outcomes: Vec<(CallId, Outcome)>,
    seen: HashSet<CallId>,
    turns: u16,
    /// False for a reflex's one call, which ends the request once answered.
    planner: bool,
}

/// A call made while another runs: one to run, or one to answer as invalid in its place in line.
#[derive(Debug)]
enum Waiting {
    Run(ToolCall),
    Invalid(CallId),
}

impl Lane {
    pub(crate) const fn new(id: LaneId) -> Self {
        Self { id, work: None }
    }

    pub(crate) const fn is_free(&self) -> bool {
        self.work.is_none()
    }

    pub(crate) fn request(&self) -> Option<RequestId> {
        self.work.as_ref().map(|work| work.request)
    }

    pub(crate) fn start(
        &mut self,
        request: RequestId,
        words: Arc<Instruction>,
        out: &mut Vec<Effect>,
    ) {
        self.work = Some(Work {
            request,
            thinking: true,
            running: None,
            pending: VecDeque::new(),
            outcomes: Vec::new(),
            seen: HashSet::new(),
            turns: 1,
            planner: true,
        });
        out.push(Effect::Report(Report::Started {
            request,
            lane: self.id,
        }));
        out.push(Effect::Think {
            lane: self.id,
            request,
            turn: Turn::Begin { words },
        });
    }

    /// Runs one call the reflex made, on the screen it read, with no planner.
    pub(crate) fn start_reflex(
        &mut self,
        request: RequestId,
        call: ToolCall,
        screen: Arc<Observation>,
        out: &mut Vec<Effect>,
    ) {
        let mut work = Work {
            request,
            thinking: false,
            running: None,
            pending: VecDeque::new(),
            outcomes: Vec::new(),
            seen: HashSet::new(),
            turns: 1,
            planner: false,
        };
        out.push(Effect::Report(Report::Started {
            request,
            lane: self.id,
        }));
        out.push(Effect::Seen {
            lane: self.id,
            screen,
        });
        work.pending.push_back(Waiting::Run(call));
        work.next(self.id, out);
        self.work = Some(work);
    }

    /// A call id seen before in the request is never run again; it is answered as invalid, as is
    /// a call the planner could not make readable.
    pub(crate) fn thought(
        &mut self,
        request: RequestId,
        thought: Thought,
        now: Instant,
        out: &mut Vec<Effect>,
    ) {
        let lane = self.id;
        let Some(work) = self.work_for(request) else {
            return;
        };
        let waiting = match thought {
            Thought::Said(words) => {
                out.push(Effect::Report(Report::Said { request, words }));
                return;
            }
            Thought::Refused(id) => Waiting::Invalid(id),
            Thought::Call(call) => {
                if work.seen.insert(call.id.clone()) {
                    if work.seen.len() == 1 {
                        out.push(mark(request, Mark::FirstCall, now));
                    }
                    Waiting::Run(call)
                } else {
                    Waiting::Invalid(call.id)
                }
            }
        };
        work.pending.push_back(waiting);
        work.next(lane, out);
    }

    pub(crate) fn turn_ended(&mut self, request: RequestId, failed: bool, out: &mut Vec<Effect>) {
        let Some(work) = self.work_for(request) else {
            return;
        };
        work.thinking = false;
        if failed {
            self.finish(Finish::Failed, out);
        } else {
            self.advance(out);
        }
    }

    /// `observed` is marked only for the call the lane is running, so nothing is marked after its
    /// request ended.
    pub(crate) fn acted(
        &mut self,
        request: RequestId,
        call: CallId,
        outcome: Outcome,
        observed: Option<Instant>,
        out: &mut Vec<Effect>,
    ) {
        let lane = self.id;
        let Some(work) = self.work_for(request) else {
            return;
        };
        let Some(running) = work.running.take_if(|running| *running == call) else {
            return;
        };
        if let Some(at) = observed {
            out.push(mark(request, Mark::Observed, at));
        }
        out.push(Effect::Report(Report::Acted {
            request,
            call: running,
            outcome,
        }));
        work.outcomes.push((call, outcome));
        work.next(lane, out);
        self.advance(out);
    }

    pub(crate) fn stop(&mut self, out: &mut Vec<Effect>) {
        if self.work.is_some() {
            self.finish(Finish::Stopped, out);
        }
    }

    fn work_for(&mut self, request: RequestId) -> Option<&mut Work> {
        self.work.as_mut().filter(|work| work.request == request)
    }

    /// Gives the planner every outcome once nothing of its last turn is still running.
    fn advance(&mut self, out: &mut Vec<Effect>) {
        let lane = self.id;
        let Some(work) = self.work.as_mut() else {
            return;
        };
        if work.thinking || work.running.is_some() || !work.pending.is_empty() {
            return;
        }
        if work.outcomes.is_empty() || !work.planner {
            self.finish(Finish::Done, out);
        } else if work.turns >= MOST_TURNS {
            self.finish(Finish::TooLong, out);
        } else {
            work.turns = work.turns.saturating_add(1);
            work.thinking = true;
            out.push(Effect::Think {
                lane,
                request: work.request,
                turn: Turn::Results {
                    outcomes: std::mem::take(&mut work.outcomes),
                },
            });
        }
    }

    /// The end is marked by the shell once it has cancelled what the lane had running.
    fn finish(&mut self, finish: Finish, out: &mut Vec<Effect>) {
        let Some(work) = self.work.take() else {
            return;
        };
        let request = work.request;
        out.push(Effect::Cancel { lane: self.id });
        let mark = if finish == Finish::Stopped {
            Mark::Stopped
        } else {
            Mark::Finished
        };
        out.push(Effect::Mark { request, mark });
        out.push(Effect::Report(Report::Finished { request, finish }));
    }
}

impl Work {
    /// Answers waiting invalid calls in order, until one is left to run and nothing runs.
    fn next(&mut self, lane: LaneId, out: &mut Vec<Effect>) {
        while self.running.is_none() {
            match self.pending.pop_front() {
                None => return,
                Some(Waiting::Invalid(id)) => self.outcomes.push((id, Outcome::Invalid)),
                Some(Waiting::Run(call)) => {
                    self.running = Some(call.id.clone());
                    out.push(Effect::Act {
                        lane,
                        request: self.request,
                        call,
                    });
                }
            }
        }
    }
}

pub(crate) const fn mark(request: RequestId, mark: Mark, at: Instant) -> Effect {
    Effect::Report(Report::Marked { request, mark, at })
}
