use std::fmt;

use dove_contract::app::Permission;

/// Turns the person's voice into words, on the computer.
pub trait Speech: Send {
    /// `likely` holds names the person may say, such as app names, to help recognition.
    fn start(
        &mut self,
        likely: &[String],
        hear: Box<dyn Fn(Heard) + Send + Sync>,
    ) -> Result<(), SpeechError>;
    /// The microphone closes now; `Heard::Final` follows.
    fn finish(&mut self);
    /// The microphone closes now and no `Heard::Final` follows.
    fn cancel(&mut self);
}

pub enum Heard {
    Partial(String),
    Final(String),
    Failed(SpeechError),
}

impl fmt::Debug for Heard {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Partial(_) => formatter.write_str("Partial(..)"),
            Self::Final(_) => formatter.write_str("Final(..)"),
            Self::Failed(error) => formatter.debug_tuple("Failed").field(error).finish(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum SpeechError {
    #[error("a permission speech needs is off")]
    NotAllowed(Permission),
    #[error("the on-device English speech model is missing")]
    NoModel,
    #[error("speech recognition is not available now")]
    Unavailable,
    #[error("speech recognition is turned off in the settings")]
    TurnedOff,
    /// No words came. Speech recognition may give the same result for silence and for a microphone that is off.
    /// Sent instead of an empty `Heard::Final`.
    #[error("no words were heard")]
    NothingHeard,
    /// The final words never came.
    #[error("speech recognition stopped before the words were final")]
    Interrupted,
}
