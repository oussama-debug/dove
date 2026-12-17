use std::fmt;
use std::sync::mpsc::{self as std_mpsc, RecvTimeoutError, TryRecvError};
use std::time::{Duration, Instant};

use tokio::sync::mpsc;

use crate::ear::Sound;

/// Hears the person: their sound in, their words out as text.
pub trait Ear: Send + Sync + 'static {
    /// Starts one session at once. Dropping the `Listening` ends it.
    fn listen(&self, vocabulary: Vocabulary) -> Listening;
}

/// Names the person may say, likeliest first, such as the apps and labels on the screen.
#[derive(Default, PartialEq, Eq)]
pub struct Vocabulary(Vec<Box<str>>);

impl Vocabulary {
    pub fn terms(&self) -> impl Iterator<Item = &str> {
        self.0.iter().map(AsRef::as_ref)
    }

    pub const fn len(&self) -> usize {
        self.0.len()
    }

    pub const fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl<T: Into<Box<str>>> FromIterator<T> for Vocabulary {
    fn from_iter<I: IntoIterator<Item = T>>(terms: I) -> Self {
        Self(terms.into_iter().map(Into::into).collect())
    }
}

impl fmt::Debug for Vocabulary {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "Vocabulary({} terms)", self.0.len())
    }
}

/// Words heard, with when the sound they cover began, as captured, when the ear knows it.
#[derive(PartialEq, Eq)]
pub struct Phrase {
    text: Box<str>,
    spoken: Option<Instant>,
}

impl Phrase {
    pub fn new(text: impl Into<Box<str>>, spoken: Option<Instant>) -> Self {
        Self {
            text: text.into(),
            spoken,
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub const fn spoken(&self) -> Option<Instant> {
        self.spoken
    }
}

impl fmt::Debug for Phrase {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Phrase")
            .field("bytes", &self.text.len())
            .field("spoken", &self.spoken)
            .finish()
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Heard {
    /// A guess at the whole utterance so far; the next guess replaces it.
    Interim(Phrase),
    /// Words that will not change, following the final words before them.
    Final(Phrase),
    /// Nothing is heard after this.
    Ended(Why),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// Asked to stop, after the last words were final.
    Stopped,
    Failed(EarError),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum EarError {
    #[error("the connection to the provider was lost")]
    Lost,
    #[error("the provider is busy")]
    Busy,
    #[error("the provider's own limit is reached for now")]
    ProviderLimit,
    #[error("the provider refused the setup")]
    BadSetup,
    #[error("the key was refused")]
    KeyRefused,
    #[error("the transcription model is not available to this key")]
    ModelUnavailable,
    #[error("the provider account is out of credit")]
    OutOfCredit,
    #[error("the ear failed in a way not known")]
    Unexpected,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("the listening session has ended")]
pub struct Closed;

#[derive(Debug)]
pub enum Order {
    Sound(Sound),
    Vocabulary(Vocabulary),
    Stop,
}

/// The two ends of one session: `Listening` for whoever listens, `Feed` for the ear.
pub fn session() -> (Listening, Feed) {
    let (orders, inbox) = std_mpsc::channel();
    let (tell, heard) = mpsc::unbounded_channel();
    (
        Listening {
            orders,
            heard,
            over: false,
        },
        Feed {
            orders: inbox,
            tell,
        },
    )
}

#[derive(Debug)]
pub struct Listening {
    orders: std_mpsc::Sender<Order>,
    heard: mpsc::UnboundedReceiver<Heard>,
    over: bool,
}

impl Listening {
    /// Returns at once; pieces are heard in the order given.
    ///
    /// # Errors
    /// `Closed` once the session has ended.
    pub fn hear(&self, sound: Sound) -> Result<(), Closed> {
        self.order(Order::Sound(sound))
    }

    /// Used for the words heard from when the ear can next take it.
    ///
    /// # Errors
    /// `Closed` once the session has ended.
    pub fn vocabulary(&self, vocabulary: Vocabulary) -> Result<(), Closed> {
        self.order(Order::Vocabulary(vocabulary))
    }

    /// Words still being said are made final, then `Why::Stopped` ends the session.
    ///
    /// # Errors
    /// `Closed` once the session has ended.
    pub fn stop(&self) -> Result<(), Closed> {
        self.order(Order::Stop)
    }

    /// `None` after `Heard::Ended`.
    pub async fn heard(&mut self) -> Option<Heard> {
        if self.over {
            return None;
        }
        let heard = self
            .heard
            .recv()
            .await
            .unwrap_or(Heard::Ended(Why::Failed(EarError::Unexpected)));
        self.over = matches!(heard, Heard::Ended(_));
        Some(heard)
    }

    fn order(&self, order: Order) -> Result<(), Closed> {
        self.orders.send(order).map_err(|_| Closed)
    }
}

#[derive(Debug)]
pub struct Feed {
    orders: std_mpsc::Receiver<Order>,
    tell: mpsc::UnboundedSender<Heard>,
}

#[derive(Debug)]
pub enum Next {
    Order(Order),
    Quiet,
    /// The `Listening` was dropped.
    Dropped,
}

impl Feed {
    /// Waits at most `wait` for the next order.
    pub fn next(&self, wait: Duration) -> Next {
        if wait.is_zero() {
            return match self.orders.try_recv() {
                Ok(order) => Next::Order(order),
                Err(TryRecvError::Empty) => Next::Quiet,
                Err(TryRecvError::Disconnected) => Next::Dropped,
            };
        }
        match self.orders.recv_timeout(wait) {
            Ok(order) => Next::Order(order),
            Err(RecvTimeoutError::Timeout) => Next::Quiet,
            Err(RecvTimeoutError::Disconnected) => Next::Dropped,
        }
    }

    /// False when nobody listens any more.
    pub fn tell(&self, heard: Heard) -> bool {
        self.tell.send(heard).is_ok()
    }
}
