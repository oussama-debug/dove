use std::sync::Arc;
use std::time::Instant;

use anyhow::Result;
use dove_contract::live::{
    Arguments, CallId, LaneId, Observation, Outcome, RequestId, ScreenVersion, ToolCall, ToolName,
};
use dove_contract::run::Instruction;
use dove_runtime::board::{
    Care, Desk, Effect, Finish, Grasp, Grasped, Input, Reflex, Report, Thought, Turn,
};
use dove_runtime::clock::Mark;

pub fn words(text: &str) -> Result<Instruction> {
    Ok(Instruction::try_from(text.to_owned())?)
}

pub fn call(id: &str) -> Result<ToolCall> {
    Ok(ToolCall {
        id: CallId::try_from(id)?,
        tool: ToolName::try_from("press")?,
        arguments: Arguments::try_from("{}")?,
    })
}

/// Knows "quick" (harmless), "slow" (careful) and "halt" (stop), whatever the screen.
#[derive(Debug)]
pub struct Known;

impl Reflex for Known {
    fn grasp(&self, words: &str, _screen: &Observation) -> Option<Grasp> {
        let call = |arguments: &str, care| {
            Some(Grasp {
                what: Grasped::Call {
                    tool: ToolName::try_from("key").ok()?,
                    arguments: Arguments::try_from(arguments).ok()?,
                },
                care,
            })
        };
        match words {
            "quick" => call(r#"{"quick":true}"#, Care::Harmless),
            "slow" => call(r#"{"slow":true}"#, Care::Careful),
            "halt" => Some(Grasp {
                what: Grasped::Stop,
                care: Care::Harmless,
            }),
            _ => None,
        }
    }
}

/// The screen words are heard on.
pub const HEARD_ON: ScreenVersion = ScreenVersion::NONE.next().next().next();

pub fn heard_on() -> Arc<Observation> {
    let mut screen = Observation::empty();
    screen.version = HEARD_ON;
    Arc::new(screen)
}

/// A desk and the time, with each step's effects kept apart.
pub struct Bench {
    pub desk: Desk,
    pub now: Instant,
}

impl Bench {
    pub fn new() -> Self {
        Self {
            desk: Desk::default(),
            now: Instant::now(),
        }
    }

    pub fn with_reflex() -> Self {
        Self {
            desk: Desk::with_reflex(Arc::new(Known)),
            now: Instant::now(),
        }
    }

    /// Words unchanged since `stable`, heard now.
    pub fn heard(&mut self, text: &str, stable: Instant) -> Result<Vec<Effect>> {
        Ok(self.step(Input::Heard {
            words: words(text)?,
            stable,
            screen: heard_on(),
        }))
    }

    pub fn wake(&mut self) -> Vec<Effect> {
        self.step(Input::Wake)
    }

    pub fn step(&mut self, input: Input) -> Vec<Effect> {
        let mut out = Vec::new();
        self.desk.step(input, self.now, &mut out);
        out
    }

    pub fn ask(&mut self, text: &str) -> Result<Vec<Effect>> {
        let at = self.now;
        Ok(self.step(Input::Ask {
            words: words(text)?,
            at,
        }))
    }

    pub fn call(&mut self, lane: LaneId, request: RequestId, id: &str) -> Result<Vec<Effect>> {
        Ok(self.step(Input::Thought {
            lane,
            request,
            thought: Thought::Call(call(id)?),
        }))
    }

    pub fn end_turn(&mut self, lane: LaneId, request: RequestId) -> Vec<Effect> {
        self.step(Input::TurnEnded {
            lane,
            request,
            failed: false,
        })
    }

    pub fn acted(
        &mut self,
        lane: LaneId,
        request: RequestId,
        id: &str,
        outcome: Outcome,
    ) -> Result<Vec<Effect>> {
        Ok(self.step(Input::Acted {
            lane,
            request,
            call: CallId::try_from(id)?,
            outcome,
            observed: Some(self.now),
        }))
    }

    pub fn refuse(&mut self, lane: LaneId, request: RequestId, id: &str) -> Result<Vec<Effect>> {
        Ok(self.step(Input::Thought {
            lane,
            request,
            thought: Thought::Refused(CallId::try_from(id)?),
        }))
    }
}

/// The outcomes the planner is given next, if it is given a turn.
pub fn results(effects: &[Effect]) -> Option<Vec<(String, Outcome)>> {
    effects.iter().find_map(|effect| match effect {
        Effect::Think {
            turn: Turn::Results { outcomes },
            ..
        } => Some(
            outcomes
                .iter()
                .map(|(id, outcome)| (id.as_str().to_owned(), *outcome))
                .collect(),
        ),
        Effect::Think { .. }
        | Effect::Act { .. }
        | Effect::Cancel { .. }
        | Effect::Seen { .. }
        | Effect::Wake { .. }
        | Effect::Mark { .. }
        | Effect::Report(_) => None,
    })
}

pub fn acts(effects: &[Effect]) -> Vec<&str> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Act { call, .. } => Some(call.id.as_str()),
            Effect::Think { .. }
            | Effect::Cancel { .. }
            | Effect::Seen { .. }
            | Effect::Wake { .. }
            | Effect::Mark { .. }
            | Effect::Report(_) => None,
        })
        .collect()
}

pub fn thinks(effects: &[Effect]) -> usize {
    effects
        .iter()
        .filter(|effect| matches!(effect, Effect::Think { .. }))
        .count()
}

pub fn finish(effects: &[Effect]) -> Option<Finish> {
    effects.iter().find_map(|effect| match effect {
        Effect::Report(Report::Finished { finish, .. }) => Some(*finish),
        Effect::Report(_)
        | Effect::Think { .. }
        | Effect::Act { .. }
        | Effect::Cancel { .. }
        | Effect::Seen { .. }
        | Effect::Wake { .. }
        | Effect::Mark { .. } => None,
    })
}

pub fn marks(effects: &[Effect]) -> Vec<Mark> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Report(Report::Marked { mark, .. }) | Effect::Mark { mark, .. } => Some(*mark),
            Effect::Report(_)
            | Effect::Think { .. }
            | Effect::Act { .. }
            | Effect::Cancel { .. }
            | Effect::Seen { .. }
            | Effect::Wake { .. } => None,
        })
        .collect()
}

pub fn started(effects: &[Effect]) -> Vec<(RequestId, LaneId)> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Report(Report::Started { request, lane }) => Some((*request, *lane)),
            Effect::Report(_)
            | Effect::Think { .. }
            | Effect::Act { .. }
            | Effect::Cancel { .. }
            | Effect::Seen { .. }
            | Effect::Wake { .. }
            | Effect::Mark { .. } => None,
        })
        .collect()
}
