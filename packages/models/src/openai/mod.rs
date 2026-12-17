//! The adapter for the provider's Responses API over a WebSocket: our tools as strict functions, each
//! turn one request chained to the response before it, and each call taken the moment it is whole.
//! Beside it, the decider: typed questions answered with probabilities over HTTP, also behind the
//! runtime's neutral decider port.
//!
//! `protocol` is pure: messages, turns, the error table and prices. `connection` is the socket on a
//! thread of its own and the TLS setup both use. `planner` is the runtime's `Mind`, with each lane's
//! state kept apart from the socket so it can be followed without one. `decider` is its own client,
//! with an HTTP reader that never touches a socket.

mod protocol {
    pub mod fault;
    pub mod price;
    pub mod stream;
    pub mod tool;
    pub mod turn;
    pub mod wire;
}

mod connection {
    pub mod line;
    pub mod link;
    pub mod tls;
}

mod decider {
    pub mod client;
    pub mod http;
    pub mod pipe;
    pub mod port;
    pub mod question;
}

mod planner {
    pub mod lane;
    pub mod mind;
}

pub use connection::line::{Heard, IDLE_LOOK, Line, READ_WAIT};
pub use connection::link::{ADDRESS, Dial, Link, dial, request as upgrade};
pub use decider::client::{DECIDER_MODEL, Decider};
pub use decider::http::{BadReply, MOST_BODY, MOST_HEAD, Reader, Reply};
pub use decider::pipe::{Connect, Pipe};
pub use decider::question::{
    Answer, Answers, Choice, Choices, Input, Level, Levels, MOST_PIECES, MOST_QUESTIONS,
    MOST_TEXT_CHARS, Malformed, Piece, Probability, Question, Questions, Value,
};
pub use planner::lane::{
    Act, FIRST_PAUSE, Lane, MOST_PAUSE, MOST_REFUSED, MOST_RETRIES, Phase, REOPEN_AFTER,
};
pub use planner::mind::{BRIEF, Frames, OpenAiMind, Options, Unfit};
pub use protocol::fault::{Fault, Kind, Operation, Retry, Trouble, classify};
pub use protocol::price::{cost, decision_cost};
pub use protocol::stream::{Ended, Fold, How, Step};
pub use protocol::tool::{FunctionTool, NotStrict};
pub use protocol::turn::{Asked, Flaw, MOST_IMAGE_CHARS, Previous, Unsendable, request};
pub use protocol::wire::{
    ApiError, BadResponseId, Create, Cut, Detail, Effort, Event, Failure, Garbled, Incomplete,
    InputDetails, Item, MOST_RETRY_AFTER, Output, Part, Response, ResponseId, Served, Settings,
    Speaker, Tier, Unwritable, Usage, Writes, read, refusal, steer,
};

/// The model name the composition root passes when its settings name none; `cost` holds its prices.
pub const MODEL: &str = "gpt-6.1-terra";
