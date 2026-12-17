use dove_contract::run::RunCommand;
use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};

use crate::engine::{Bridge, Doing, Refused, Status, Told};

/// Why the engine is not running; the island says so instead of acting.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Off {
    #[error("a planner key is needed before dove can act")]
    NeedsKey,
    /// The log says why.
    #[error("the engine could not start")]
    CannotStart,
}

/// Where the island's commands go.
#[derive(Debug)]
pub enum Engine {
    Running(Bridge),
    Off(Off),
}

impl Engine {
    /// # Errors
    /// Why the engine did not take the command; `Off` while it is not running.
    pub fn send(&self, command: RunCommand) -> Result<(), Refused> {
        match self {
            Self::Running(bridge) => bridge.send(command),
            Self::Off(off) => Err(Refused::Off(*off)),
        }
    }
}

/// One thing the engine told, with what dove is doing once it is heard.
#[derive(Debug)]
pub struct Shown {
    pub told: Told,
    pub doing: Doing,
}

/// The island's one way to the engine: its commands go to `engine`, and everything the engine
/// tells comes on `shown`, in order.
#[derive(Debug)]
pub struct Seam {
    pub engine: Engine,
    pub shown: UnboundedReceiver<Shown>,
}

/// The engine's end of [`Seam::shown`].
#[derive(Debug)]
pub struct Teller {
    status: Status,
    shown: UnboundedSender<Shown>,
}

pub fn seam() -> (Teller, UnboundedReceiver<Shown>) {
    let (shown, heard) = unbounded();
    let teller = Teller {
        status: Status::default(),
        shown,
    };
    (teller, heard)
}

impl Teller {
    pub fn tell(&mut self, told: Told) {
        if let Told::Run(event) = &told {
            self.status.hear(event);
        }
        let doing = self.status.shown();
        // The island lives as long as the app, so it is only gone while quitting.
        self.shown.unbounded_send(Shown { told, doing }).ok();
    }
}
