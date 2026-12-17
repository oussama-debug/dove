use std::fmt;

use crate::ports::SoundFormat;

/// Gives the person's live sound, and nothing else: what hears it is not its business.
pub trait Microphone: Send {
    /// Returns at once, also while the system asks the person for permission. Sound comes in `format`,
    /// in order, in pieces of about 50 ms.
    fn start(
        &mut self,
        format: SoundFormat,
        hear: Box<dyn Fn(Captured) + Send + Sync>,
    ) -> Result<(), MicrophoneError>;
    /// Hands over what it still holds, also a piece shorter than 50 ms, before it returns, and nothing after.
    fn stop(&mut self);
}

#[derive(Clone, PartialEq, Eq)]
pub enum Captured {
    Sound(Vec<u8>),
    Failed(MicrophoneError),
}

impl fmt::Debug for Captured {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Sound(bytes) => write!(formatter, "Sound({} bytes)", bytes.len()),
            Self::Failed(error) => write!(formatter, "Failed({error:?})"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum MicrophoneError {
    #[error("the microphone is not allowed")]
    NotAllowed,
    #[error("the microphone gives no sound")]
    Silent,
    #[error("there is no microphone")]
    NoDevice,
    #[error("the microphone cannot be used now")]
    Unavailable,
}
