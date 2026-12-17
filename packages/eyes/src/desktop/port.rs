use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use dove_contract::live::{ElementSeen, Observation, WindowSeen};
use tokio::sync::Notify;

/// The system's view of every window. Reads may block, so they are never made on an async thread.
pub trait Desktop: Send + Sync + 'static {
    /// Every window on every display, frontmost first, and what the focused window shows, read by
    /// `by` or given up.
    ///
    /// # Errors
    /// `ReadFailed` when nothing could be read in time or reading is not allowed.
    fn read(&self, by: Instant) -> Result<Seen, ReadFailed>;

    /// Tells `changes` whenever a window may have opened, closed, moved, changed its title or taken
    /// the keyboard, or what the focused window shows may have changed, until the returned value is
    /// dropped. It never reads while telling. Starting may block, and so may dropping what it
    /// returns, so the eyes do both on a thread for blocking work, never on an async one.
    ///
    /// # Errors
    /// `WatchFailed` when the system refuses to tell of changes.
    fn watch(&self, changes: Changes) -> Result<Running, WatchFailed>;

    /// Told of each version the eyes publish, before anyone can see it, so what acts on a version
    /// knows what it showed. It runs on the async thread, so it only keeps what it is given.
    fn shown(&self, _observation: &Arc<Observation>) {}
}

/// One read of the desktop.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Seen {
    pub windows: Vec<WindowSeen>,
    pub elements: Vec<ElementSeen>,
    /// False when the read of the elements stopped at its limit.
    pub whole: bool,
}

/// Counts the changes a desktop told of, and wakes whoever waits for the next one.
#[derive(Clone, Debug, Default)]
pub struct Changes {
    told: Arc<Told>,
}

#[derive(Debug, Default)]
struct Told {
    count: AtomicU64,
    wake: Notify,
}

impl Changes {
    /// Callable from any thread, as often as changes come.
    pub fn tell(&self) {
        self.told.count.fetch_add(1, Ordering::Release);
        self.told.wake.notify_one();
    }

    pub(crate) fn count(&self) -> u64 {
        self.told.count.load(Ordering::Acquire)
    }

    /// Returns once a change after `seen` was told; a wake left from earlier changes is ignored.
    pub(crate) async fn after(&self, seen: u64) {
        while self.count() == seen {
            self.told.wake.notified().await;
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ReadFailed {
    #[error("a permission reading needs is off")]
    NotAllowed,
    #[error("the system did not answer in time")]
    TimedOut,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum WatchFailed {
    #[error("a permission watching needs is off")]
    NotAllowed,
    #[error("the system refused to tell of changes")]
    Refused,
}

/// Something running for as long as this is kept; dropping it stops it.
pub struct Running {
    stop: Option<Box<dyn FnOnce() + Send>>,
}

impl Running {
    pub fn new(stop: impl FnOnce() + Send + 'static) -> Self {
        Self {
            stop: Some(Box::new(stop)),
        }
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        if let Some(stop) = self.stop.take() {
            stop();
        }
    }
}

impl std::fmt::Debug for Running {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("Running")
    }
}
