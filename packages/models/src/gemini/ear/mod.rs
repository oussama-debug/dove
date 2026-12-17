//! The ear: the provider's transcription model, the person's sound in and their words out as text.
//! It hears only; it is never asked to answer or act.
//!
//! `session` decides each listening session with no connection or clock; `live` runs it on a thread
//! with the connection; the other parts are its messages, its error table and its prices.

mod fault;
mod heard;
mod live;
mod price;
mod session;
mod setup;
mod sound;

pub use dove_runtime::ear::EarError;
pub use fault::{Fault, Kind, Retry, classify};
pub use heard::{Event, Heard, Transcript, read};
pub use live::{GeminiEar, IDLE_LOOK, READ_WAIT};
pub use price::{TOKENS_A_SECOND, cost, estimate};
pub use session::{
    Act, HELD_LIMIT, IDLE_HANG_UP, LEAD_IN, MOST_AGE, Options, PAUSES, SETUP_WAIT, STEADY,
    STOP_WAIT, Session,
};
pub use setup::{
    Detection, Mode, Setup, SetupBuilder, SetupError, VOCABULARY_AIM, VOCABULARY_LIMIT,
};
pub use sound::{PIECE_BYTES, RATE_HZ, SoundError, pieces, sound, speech_ends, speech_starts};

/// The model name the composition root passes when its settings name none.
pub const MODEL: &str = "gemini-transcribe-live-1";
