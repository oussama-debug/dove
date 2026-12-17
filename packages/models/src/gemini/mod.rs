//! The adapter for the provider's Live model: one WebSocket per session, our steps as its functions.

pub mod ear;
mod fault;
mod link;
mod price;
mod session;
mod steps;
mod wire;

use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use dove_agent::ports::{Abilities, Model, ModelError, Pictures, Said, Session, SoundFormat};

pub use fault::{Ending, Fault, classify};
pub use link::{ADDRESS, Dial, FindKey, KEY_HEADER, Link, request};
pub use price::cost;
pub use session::{Act, Conversation, HELD_LIMIT, Trace, Wire};
pub use steps::{Answer, Refusal, declarations, parse};
pub use wire::{Call, Counted, Event, Usage, read};

/// The model name the composition root passes when its settings name none.
pub const MODEL: &str = "gemini-4-live";

pub struct Gemini {
    model: String,
    find_key: Arc<FindKey>,
    dial: Arc<Dial>,
    trace: Arc<Trace>,
}

impl Gemini {
    /// The key is looked for at each session's opening, so one stored later counts with no restart.
    pub fn new(model: String, find_key: Box<FindKey>, trace: Box<Trace>) -> Self {
        Self::with_dial(model, find_key, Box::new(link::dial), trace)
    }

    /// For tests, which put their own connection in place of the network.
    pub fn with_dial(
        model: String,
        find_key: Box<FindKey>,
        dial: Box<Dial>,
        trace: Box<Trace>,
    ) -> Self {
        Self {
            model,
            find_key: Arc::from(find_key),
            dial: Arc::from(dial),
            trace: Arc::from(trace),
        }
    }
}

impl fmt::Debug for Gemini {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Gemini")
            .field("model", &self.model)
            .finish_non_exhaustive()
    }
}

impl Model for Gemini {
    /// Sound and pictures are sent as the protocol reference describes, but no answer to them has been
    /// seen yet: until a live run shows one, choose them only to try them out.
    fn abilities(&self) -> Abilities {
        Abilities {
            sound: Some(SoundFormat { rate_hz: 16_000 }),
            pictures: Some(Pictures {
                jpeg: true,
                png: true,
                every: Duration::from_secs(1),
            }),
            corrected_mid_answer: true,
            keeps_history: true,
            connection_lasts: Some(Duration::from_secs(10 * 60)),
            kept_for: None,
        }
    }

    fn open(&self, hear: Box<dyn Fn(Said) + Send + Sync>) -> Result<Box<dyn Session>, ModelError> {
        let live = session::Live::start(
            Arc::clone(&self.find_key),
            Arc::clone(&self.dial),
            self.model.to_owned(),
            hear,
            Arc::clone(&self.trace),
        )?;
        Ok(Box::new(live))
    }
}
