use std::panic::resume_unwind;
use std::sync::Arc;
use std::time::Duration;

use dove_contract::live::Observation;
use tokio::sync::watch;

use crate::desktop::{Changes, Desktop, ReadFailed, Running, Seen, WatchFailed};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    /// How long a burst of changes is let settle before one read covers all of it.
    pub settle: Duration,
    /// Read again after this long with no change told, since a system may miss telling one.
    pub refresh: Duration,
    /// The longest one read may take.
    pub read_within: Duration,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            settle: Duration::from_millis(40),
            refresh: Duration::from_secs(2),
            read_within: Duration::from_millis(500),
        }
    }
}

/// Whether the eyes can read the desktop. Only a change of `blind` is told to whoever watches.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sight {
    /// A permission reading needs is off: set by the first read refused for it, cleared by the
    /// next read that works. Nothing new is published meanwhile.
    pub blind: bool,
    /// Reads that failed for another reason, each tried again at the next change or refresh.
    pub missed: u64,
}

impl Sight {
    /// Takes in how one read went; true when the eyes went blind or saw again.
    fn after(&mut self, failed: Option<ReadFailed>) -> bool {
        match failed {
            None => std::mem::replace(&mut self.blind, false),
            Some(ReadFailed::NotAllowed) => !std::mem::replace(&mut self.blind, true),
            Some(ReadFailed::TimedOut) => {
                self.missed = self.missed.saturating_add(1);
                false
            }
        }
    }
}

/// Keeps the observation current: reads after each burst of changes and on a slow refresh, and
/// publishes a new version only when what it read differs.
#[derive(Debug)]
pub struct Eyes<D> {
    desktop: Arc<D>,
    changes: Changes,
    published: watch::Sender<Arc<Observation>>,
    sight: watch::Sender<Sight>,
    settings: Settings,
}

/// Builds the eyes. Spawn `Eyes::run` on a Tokio runtime; it ends when every receiver is gone.
pub fn start<D: Desktop>(
    desktop: D,
    settings: Settings,
) -> (watch::Receiver<Arc<Observation>>, Eyes<D>) {
    let (published, seen) = watch::channel(Arc::new(Observation::empty()));
    let eyes = Eyes {
        desktop: Arc::new(desktop),
        changes: Changes::default(),
        published,
        sight: watch::Sender::new(Sight::default()),
        settings,
    };
    (seen, eyes)
}

impl<D: Desktop> Eyes<D> {
    /// Whether the eyes can read the desktop, for whoever tells the person why nothing changes.
    pub fn sight(&self) -> watch::Receiver<Sight> {
        self.sight.subscribe()
    }

    /// # Errors
    /// `WatchFailed` when the system refuses to tell of changes; nothing is published then.
    pub async fn run(self) -> Result<(), WatchFailed> {
        let _watching = self.watch().await?;
        while !self.published.is_closed() {
            let covered = self.changes.count();
            if let Some(seen) = self.read().await {
                self.publish(seen);
            }
            let told = self.changes.after(covered);
            if tokio::time::timeout(self.settings.refresh, told)
                .await
                .is_ok()
            {
                tokio::time::sleep(self.settings.settle).await;
            }
        }
        Ok(())
    }

    /// Starts telling of changes on a thread that may block, never on the async one.
    async fn watch(&self) -> Result<Watching, WatchFailed> {
        let desktop = Arc::clone(&self.desktop);
        let changes = self.changes.clone();
        match tokio::task::spawn_blocking(move || desktop.watch(changes)).await {
            Ok(running) => running.map(|running| Watching(Some(running))),
            Err(error) if error.is_panic() => resume_unwind(error.into_panic()),
            // The runtime is shutting down, so there is nothing left to watch for.
            Err(_) => Err(WatchFailed::Refused),
        }
    }

    /// The desktop now, or nothing when this read failed; the next change or refresh tries again.
    async fn read(&self) -> Option<Seen> {
        let desktop = Arc::clone(&self.desktop);
        let by = tokio::time::Instant::now().into_std() + self.settings.read_within;
        let reading = tokio::task::spawn_blocking(move || desktop.read(by));
        let read = match reading.await {
            Ok(read) => read,
            Err(error) if error.is_panic() => resume_unwind(error.into_panic()),
            // The runtime is shutting down, so the read no longer matters.
            Err(_) => return None,
        };
        let failed = read.as_ref().err().copied();
        self.sight.send_if_modified(|sight| sight.after(failed));
        read.ok()
    }

    fn publish(&self, seen: Seen) {
        self.published.send_if_modified(|current| {
            let same = current.windows == seen.windows
                && current.elements == seen.elements
                && current.whole == seen.whole;
            if same {
                return false;
            }
            let next = Arc::new(Observation {
                version: current.version.next(),
                windows: seen.windows,
                elements: seen.elements,
                whole: seen.whole,
            });
            self.desktop.shown(&next);
            *current = next;
            true
        });
    }
}

/// Stops the watch when dropped, on a thread that may block, never on the async one.
struct Watching(Option<Running>);

impl Drop for Watching {
    fn drop(&mut self) {
        let Some(running) = self.0.take() else {
            return;
        };
        match tokio::runtime::Handle::try_current() {
            // Nobody waits for the stop; a runtime shutting down drops it, which stops it there.
            Ok(runtime) => drop(runtime.spawn_blocking(move || drop(running))),
            Err(_) => drop(running),
        }
    }
}
