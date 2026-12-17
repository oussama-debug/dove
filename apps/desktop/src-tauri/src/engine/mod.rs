//! The new engine, reached through one bridge: the pages' commands and the person's speech in, the
//! runtime's reports out as the events the pages already show.

mod bridge;
mod choice;
mod report;
mod speech;

pub use bridge::{Blindness, Bridge, Parts, Refused, Told, relay, start};
pub use choice::{Built, Engine, Starter};
pub use report::{Launch, Translator};
pub use speech::{Listen, Speech};
