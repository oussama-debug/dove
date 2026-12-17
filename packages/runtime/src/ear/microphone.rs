use tokio::sync::mpsc;

use crate::ear::Sound;

/// Pieces not taken yet; past this many, newer pieces are dropped rather than kept without end.
const WAITING: usize = 256;

/// Gives the person's sound, in pieces timed as captured, at `RATE_HZ` in one channel.
pub trait Microphone: Send + Sync + 'static {
    /// Starts at once, also while the system asks the person. Dropping the `Capture` stops it.
    fn capture(&self) -> Capture;
}

#[derive(Debug)]
pub enum Captured {
    Sound(Sound),
    /// Nothing is captured after this.
    Failed(MicrophoneFault),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum MicrophoneFault {
    #[error("the microphone is not allowed")]
    NotAllowed,
    /// Only exact zeros came, as while the microphone is not allowed or is muted.
    #[error("the microphone gives no sound")]
    Silent,
    #[error("there is no microphone")]
    NoDevice,
    #[error("the microphone cannot be used now")]
    Unavailable,
}

/// The two ends of one capture: `Capture` for whoever listens, `Tap` for the microphone.
pub fn capture() -> (Capture, Tap) {
    let (tell, pieces) = mpsc::channel(WAITING);
    (Capture { pieces }, Tap { tell })
}

#[derive(Debug)]
pub struct Capture {
    pieces: mpsc::Receiver<Captured>,
}

impl Capture {
    /// `None` once the microphone has let go with no word why, which counts as unavailable.
    pub async fn next(&mut self) -> Option<Captured> {
        self.pieces.recv().await
    }
}

#[derive(Debug)]
pub struct Tap {
    tell: mpsc::Sender<Captured>,
}

impl Tap {
    /// Never waits: a piece that finds the listener behind is dropped. False once nobody listens.
    pub fn tell(&self, captured: Captured) -> bool {
        match self.tell.try_send(captured) {
            Ok(()) | Err(mpsc::error::TrySendError::Full(_)) => true,
            Err(mpsc::error::TrySendError::Closed(_)) => false,
        }
    }

    /// Whether the `Capture` was dropped, so the microphone should stop.
    pub fn closed(&self) -> bool {
        self.tell.is_closed()
    }
}
