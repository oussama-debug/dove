//! Each listening session on a thread of its own, bridged to the runtime by the session's channels.
//! While words may come the thread reads in short waits and takes orders between them; otherwise it
//! waits on its orders, so speech goes out the moment it starts. Dropping the `Listening` ends the
//! thread within one read wait, and the connection closes with it.

use std::collections::VecDeque;
use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use dove_agent::ports::Dollars;
use dove_contract::value::ApiKey;
use dove_runtime::ear::{Ear, Feed, Listening, Next, Vocabulary, session};

use crate::gemini::ear::session::{Act, Options, Session};
use crate::gemini::ear::setup::SetupError;
use crate::gemini::fault::Ending;
use crate::gemini::link::{self, Dial, Link};

/// The longest one read waits, while words may come, before the thread looks for orders again.
pub const READ_WAIT: Duration = Duration::from_millis(5);
/// Otherwise, how long the thread waits on its orders before it looks at the time and the connection.
pub const IDLE_LOOK: Duration = Duration::from_millis(250);
/// A read between orders while no words are awaited, to answer pings and see the server close.
const GLANCE: Duration = Duration::from_millis(1);

pub struct GeminiEar {
    key: Arc<ApiKey>,
    dial: Arc<Dial>,
    options: Arc<Options>,
    spent: Arc<AtomicU64>,
}

impl GeminiEar {
    /// # Errors
    /// `SetupError` when the model name or a language code cannot be sent.
    pub fn new(key: ApiKey, options: Options) -> Result<Self, SetupError> {
        Self::with_dial(key, options, Box::new(link::dial))
    }

    /// For tests, which put their own connection in place of the network.
    ///
    /// # Errors
    /// `SetupError` when the model name or a language code cannot be sent.
    pub fn with_dial(key: ApiKey, options: Options, dial: Box<Dial>) -> Result<Self, SetupError> {
        options.setup(&Vocabulary::default())?;
        Ok(Self {
            key: Arc::new(key),
            dial: Arc::from(dial),
            options: Arc::new(options),
            spent: Arc::default(),
        })
    }

    /// What listening has cost so far, at the listed prices.
    pub fn spent(&self) -> Dollars {
        Dollars::from_micros(self.spent.load(Ordering::Relaxed))
    }
}

impl fmt::Debug for GeminiEar {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("GeminiEar")
            .field("model", &self.options.model)
            .field("spent", &self.spent())
            .finish_non_exhaustive()
    }
}

impl Ear for GeminiEar {
    fn listen(&self, vocabulary: Vocabulary) -> Listening {
        let (listening, feed) = session();
        let run = Run {
            key: Arc::clone(&self.key),
            dial: Arc::clone(&self.dial),
            spent: Arc::clone(&self.spent),
            feed,
            session: Session::new(Arc::clone(&self.options), vocabulary),
            link: None,
        };
        let spawned = thread::Builder::new()
            .name("dove-ear".to_owned())
            .spawn(move || run.serve());
        match spawned {
            // With no thread the feed is dropped, which the listener hears as an unexpected end.
            Ok(_) | Err(_) => {}
        }
        listening
    }
}

struct Run {
    key: Arc<ApiKey>,
    dial: Arc<Dial>,
    spent: Arc<AtomicU64>,
    feed: Feed,
    session: Session,
    link: Option<Box<dyn Link>>,
}

/// The session is over.
struct Over;

impl Run {
    fn serve(mut self) {
        while self.step().is_ok() {}
    }

    fn step(&mut self) -> Result<(), Over> {
        let acts = self.session.tick(Instant::now());
        self.perform(acts)?;
        let eager = self.link.is_some() && self.session.eager();
        match self
            .feed
            .next(if eager { Duration::ZERO } else { IDLE_LOOK })
        {
            Next::Order(order) => {
                let acts = self.session.order(order, Instant::now());
                self.perform(acts)?;
            }
            Next::Quiet => {}
            Next::Dropped => return Err(self.leave()),
        }
        self.read(if eager { READ_WAIT } else { GLANCE })
    }

    fn read(&mut self, wait: Duration) -> Result<(), Over> {
        let Some(link) = self.link.as_mut() else {
            return Ok(());
        };
        let acts = match link.receive(wait) {
            Ok(None) => return Ok(()),
            Ok(Some(text)) => self.session.heard(&text, Instant::now()),
            Err(ending) => {
                self.link = None;
                self.session.lost(&ending, Instant::now())
            }
        };
        self.perform(acts)
    }

    fn perform(&mut self, acts: Vec<Act>) -> Result<(), Over> {
        let mut queue = VecDeque::from(acts);
        while let Some(act) = queue.pop_front() {
            match act {
                Act::Dial => {
                    let more = match (self.dial)(&self.key) {
                        Ok(link) => {
                            self.link = Some(link);
                            self.session.dialed(Instant::now())
                        }
                        Err(ending) => self.session.lost(&ending, Instant::now()),
                    };
                    queue.extend(more);
                }
                Act::Send(text) => {
                    let sent = self
                        .link
                        .as_mut()
                        .map_or(Err(Ending::Lost), |link| link.send(&text));
                    if let Err(ending) = sent {
                        self.link = None;
                        queue.retain(|act| !matches!(act, Act::Send(_)));
                        queue.extend(self.session.lost(&ending, Instant::now()));
                    }
                }
                Act::Tell(heard) => {
                    if !self.feed.tell(heard) {
                        return Err(self.leave());
                    }
                }
                Act::HangUp => self.link = None,
                Act::Spent(cost) => self.spend(cost),
                Act::End => return Err(Over),
            }
        }
        Ok(())
    }

    fn leave(&mut self) -> Over {
        if let Some(cost) = self.session.dropped() {
            self.spend(cost);
        }
        self.link = None;
        Over
    }

    fn spend(&self, cost: Dollars) {
        self.spent.fetch_add(cost.micros(), Ordering::Relaxed);
    }
}
