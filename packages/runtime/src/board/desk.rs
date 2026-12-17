use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Instant;

use dove_contract::live::{CallId, LaneId, Observation, RequestId, ToolCall};
use dove_contract::run::Instruction;

use crate::board::lane::{Lane, mark};
use crate::board::{Effect, Finish, Grasp, Grasped, Input, Reflex, Report};
use crate::clock::Mark;

/// Requests beyond this many waiting are turned away rather than kept without end.
pub const MOST_QUEUED: usize = 16;

/// Decides where each request runs and what each lane does next. It has no clock and no thread:
/// it is given each input with the time, and says what to do.
#[derive(Debug)]
pub struct Desk {
    next: RequestId,
    lanes: Vec<Lane>,
    queue: VecDeque<(RequestId, Arc<Instruction>)>,
    reflex: Option<Arc<dyn Reflex>>,
    /// What the person is saying now, until their final words come.
    saying: Option<Saying>,
}

/// The words heard last that have not changed, and what the reflex made of them.
#[derive(Debug)]
struct Saying {
    words: Arc<Instruction>,
    stable: Instant,
    screen: Arc<Observation>,
    grasp: Option<Grasp>,
    /// Set once the reflex acted, after which nothing more is done on these words.
    fired: bool,
}

impl Default for Desk {
    fn default() -> Self {
        Self {
            next: RequestId::FIRST,
            lanes: LaneId::all().map(Lane::new).collect(),
            queue: VecDeque::new(),
            reflex: None,
            saying: None,
        }
    }
}

impl Desk {
    /// A desk that acts on the commands the reflex knows before the person's words are final.
    pub fn with_reflex(reflex: Arc<dyn Reflex>) -> Self {
        Self {
            reflex: Some(reflex),
            ..Self::default()
        }
    }

    pub fn step(&mut self, input: Input, now: Instant, out: &mut Vec<Effect>) {
        match input {
            Input::Ask { words, at } => self.finally(words, at, out),
            Input::Heard {
                words,
                stable,
                screen,
            } => self.heard(words, stable, screen, now, out),
            Input::Wake => self.wake(now, out),
            Input::Stop { request, at } => self.stop(request, at, out),
            Input::StopAll { at } => self.stop_all(at, out),
            Input::Thought {
                lane,
                request,
                thought,
            } => {
                if let Some(lane) = self.lane(lane) {
                    lane.thought(request, thought, now, out);
                }
            }
            Input::TurnEnded {
                lane,
                request,
                failed,
            } => {
                if let Some(lane) = self.lane(lane) {
                    lane.turn_ended(request, failed, out);
                }
            }
            Input::Acted {
                lane,
                request,
                call,
                outcome,
                observed,
            } => {
                if let Some(lane) = self.lane(lane) {
                    lane.acted(request, call, outcome, observed, out);
                }
            }
        }
        self.fill(out);
    }

    /// Ends every request still running or waiting as stopped, for a runtime that is ending.
    pub fn close(&mut self, out: &mut Vec<Effect>) {
        for (request, _) in self.queue.drain(..) {
            out.push(Effect::Report(Report::Finished {
                request,
                finish: Finish::Stopped,
            }));
        }
        for lane in &mut self.lanes {
            lane.stop(out);
        }
    }

    /// Only words that changed are read again, so the time they must stay the same runs from when
    /// they last changed.
    fn heard(
        &mut self,
        words: Instruction,
        stable: Instant,
        screen: Arc<Observation>,
        now: Instant,
        out: &mut Vec<Effect>,
    ) {
        let Some(reflex) = &self.reflex else {
            return;
        };
        if let Some(saying) = &self.saying
            && (saying.fired || *saying.words == words)
        {
            return;
        }
        let grasp = reflex.grasp(words.as_str(), &screen);
        let due = grasp.as_ref().map(|grasp| stable + grasp.care.wait());
        self.saying = Some(Saying {
            words: Arc::new(words),
            stable,
            screen,
            grasp,
            fired: false,
        });
        match due {
            Some(due) if due <= now => self.fire(out),
            Some(at) => out.push(Effect::Wake { at }),
            None => {}
        }
    }

    fn wake(&mut self, now: Instant, out: &mut Vec<Effect>) {
        let due = self.saying.as_ref().and_then(|saying| {
            let grasp = saying.grasp.as_ref().filter(|_| !saying.fired)?;
            Some(saying.stable + grasp.care.wait())
        });
        if due.is_some_and(|due| due <= now) {
            self.fire(out);
        }
    }

    /// Final words the reflex already acted on, or would act on the same way, start no planner.
    fn finally(&mut self, words: Instruction, at: Instant, out: &mut Vec<Effect>) {
        let Some(saying) = self.saying.take() else {
            return self.ask(words, at, out);
        };
        let again = saying.grasp.as_ref().is_some_and(|grasp| {
            self.reflex
                .as_ref()
                .and_then(|reflex| reflex.grasp(words.as_str(), &saying.screen))
                .is_some_and(|last| last.what == grasp.what)
        });
        if !again {
            return self.ask(words, at, out);
        }
        self.saying = Some(saying);
        self.fire(out);
        if !self.saying.take().is_some_and(|saying| saying.fired) {
            self.ask(words, at, out);
        }
    }

    /// Acts on what the reflex made of the words heard, once. A command with no free lane is
    /// dropped, so the final words go to the planner and its queue.
    fn fire(&mut self, out: &mut Vec<Effect>) {
        let Some(saying) = self.saying.as_mut().filter(|saying| !saying.fired) else {
            return;
        };
        let Some(grasp) = saying.grasp.clone() else {
            return;
        };
        match grasp.what {
            Grasped::Stop => {
                saying.fired = true;
                let stable = saying.stable;
                if let Some(request) = self.current() {
                    self.stop(request, stable, out);
                }
            }
            Grasped::Call { tool, arguments } => {
                let request = self.next;
                let id = CallId::try_from(format!("reflex-{}", request.get()).as_str());
                let lane = self.lanes.iter_mut().find(|lane| lane.is_free());
                let (Some(lane), Ok(id)) = (lane, id) else {
                    saying.grasp = None;
                    return;
                };
                saying.fired = true;
                self.next = request.next();
                out.push(mark(request, Mark::Asked, saying.stable));
                out.push(Effect::Report(Report::Asked {
                    request,
                    words: Arc::clone(&saying.words),
                }));
                let call = ToolCall {
                    id,
                    tool,
                    arguments,
                };
                lane.start_reflex(request, call, Arc::clone(&saying.screen), out);
            }
        }
    }

    /// The person's newest request that has not ended.
    fn current(&self) -> Option<RequestId> {
        let running = self.lanes.iter().filter_map(Lane::request);
        let waiting = self.queue.iter().map(|&(request, _)| request);
        running.chain(waiting).max()
    }

    fn ask(&mut self, words: Instruction, at: Instant, out: &mut Vec<Effect>) {
        let request = self.next;
        self.next = request.next();
        let words = Arc::new(words);
        out.push(mark(request, Mark::Asked, at));
        out.push(Effect::Report(Report::Asked {
            request,
            words: Arc::clone(&words),
        }));
        if let Some(lane) = self.lanes.iter_mut().find(|lane| lane.is_free()) {
            lane.start(request, words, out);
        } else if self.queue.len() < MOST_QUEUED {
            let ahead = self.queue.len();
            self.queue.push_back((request, words));
            out.push(Effect::Report(Report::Queued { request, ahead }));
        } else {
            out.push(Effect::Report(Report::Finished {
                request,
                finish: Finish::QueueFull,
            }));
        }
    }

    /// Stops one request wherever it is; a request that already ended is left as it was.
    fn stop(&mut self, request: RequestId, at: Instant, out: &mut Vec<Effect>) {
        if let Some(place) = self.queue.iter().position(|(queued, _)| *queued == request) {
            self.queue.remove(place);
            unqueued(request, at, out);
        } else if let Some(lane) = self
            .lanes
            .iter_mut()
            .find(|lane| lane.request() == Some(request))
        {
            out.push(mark(request, Mark::StopAsked, at));
            lane.stop(out);
        }
    }

    fn stop_all(&mut self, at: Instant, out: &mut Vec<Effect>) {
        for (request, _) in self.queue.drain(..) {
            unqueued(request, at, out);
        }
        for lane in &mut self.lanes {
            if let Some(request) = lane.request() {
                out.push(mark(request, Mark::StopAsked, at));
            }
            lane.stop(out);
        }
    }

    /// Starts waiting requests in the lanes that came free, oldest first.
    fn fill(&mut self, out: &mut Vec<Effect>) {
        for lane in &mut self.lanes {
            if !lane.is_free() {
                continue;
            }
            let Some((request, words)) = self.queue.pop_front() else {
                return;
            };
            lane.start(request, words, out);
        }
    }

    fn lane(&mut self, lane: LaneId) -> Option<&mut Lane> {
        self.lanes.get_mut(lane.index())
    }
}

/// A waiting request that was stopped before it started.
fn unqueued(request: RequestId, at: Instant, out: &mut Vec<Effect>) {
    out.push(mark(request, Mark::StopAsked, at));
    out.push(Effect::Mark {
        request,
        mark: Mark::Stopped,
    });
    out.push(Effect::Report(Report::Finished {
        request,
        finish: Finish::Stopped,
    }));
}
