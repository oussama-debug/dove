//! One response's server events folded into what the runtime hears: each call the moment its item
//! is complete, the model's words once a message is whole, and how the response ended. Steering
//! events are not part of one response, so they pass by.

use std::mem;

use dove_contract::live::{Arguments, CallId, ToolCall, ToolName};
use dove_runtime::board::Thought;

use crate::openai::protocol::fault::{Fault, Operation, Trouble, classify};
use crate::openai::protocol::turn::{Asked, Flaw, Previous};
use crate::openai::protocol::wire::{Cut, Event, Output, Response, Served, Usage};

#[derive(Debug, Default)]
pub struct Fold {
    calls: Vec<Asked>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Step {
    Think(Thought),
    /// A call our parsers refused; the next request answers it as invalid.
    Refused(Flaw),
    Ended(Ended),
    Failed {
        fault: Fault,
        usage: Option<Usage>,
    },
}

#[derive(Debug, PartialEq, Eq)]
pub struct Ended {
    pub previous: Previous,
    pub how: How,
    pub usage: Option<Usage>,
    pub served: Option<Served>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum How {
    Completed,
    /// Cut short; the reason is `None` when the server gave none.
    Cut(Option<Cut>),
}

impl Fold {
    pub fn take(&mut self, event: Event) -> Option<Step> {
        match event {
            Event::ItemDone(output) => self.output(output),
            Event::Completed(response) => Some(self.end(response, How::Completed)),
            Event::Incomplete(mut response) => {
                let cut = response
                    .incomplete_details
                    .take()
                    .and_then(|details| details.reason);
                Some(self.end(response, How::Cut(cut)))
            }
            Event::Failed(response) => {
                let code = response.error.and_then(|error| error.code);
                Some(Step::Failed {
                    fault: classify(Trouble::Failed { code }, Operation::Create),
                    usage: response.usage,
                })
            }
            Event::Error(error) => Some(Step::Failed {
                fault: classify(Trouble::Refused(error), Operation::Create),
                usage: None,
            }),
            Event::Created(_)
            | Event::SteerAccepted
            | Event::SteerPending { .. }
            | Event::SteerFailed(_)
            | Event::Other(_) => None,
        }
    }

    fn output(&mut self, output: Output) -> Option<Step> {
        match output {
            Output::Call {
                call_id,
                name,
                arguments,
            } => {
                let parsed = parse(&call_id, &name, &arguments);
                self.calls.push(Asked {
                    call_id,
                    flaw: parsed.as_ref().err().copied(),
                });
                Some(parsed.map_or_else(Step::Refused, |call| Step::Think(Thought::Call(call))))
            }
            Output::Said(words) if !words.trim().is_empty() => {
                Some(Step::Think(Thought::Said(words.into())))
            }
            Output::Said(_) | Output::Other(_) => None,
        }
    }

    fn end(&mut self, response: Response, how: How) -> Step {
        Step::Ended(Ended {
            previous: Previous {
                response: response.id,
                calls: mem::take(&mut self.calls),
            },
            how,
            usage: response.usage,
            served: response.service_tier,
        })
    }
}

fn parse(call_id: &str, name: &str, arguments: &str) -> Result<ToolCall, Flaw> {
    Ok(ToolCall {
        id: CallId::try_from(call_id).map_err(|_| Flaw::CallId)?,
        tool: ToolName::try_from(name).map_err(|_| Flaw::ToolName)?,
        arguments: Arguments::try_from(arguments).map_err(|_| Flaw::Arguments)?,
    })
}
