use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use dove_contract::live::Frame;
use tokio::sync::watch;

use crate::desktop::Running;
use crate::frames::FrameRing;

/// Films every display and gives a frame each time what one shows changed.
pub trait Camera: Send + Sync + 'static {
    /// Films until the returned value is dropped. Our own windows are never in a frame.
    ///
    /// # Errors
    /// `CameraFailed` when filming could not start.
    fn film(&self, sink: FrameSink) -> Result<Running, CameraFailed>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum CameraFailed {
    #[error("a permission filming needs is off")]
    NotAllowed,
    #[error("no display could be filmed")]
    NoDisplay,
}

/// Where a camera gives its frames. Giving never waits on a reader.
#[derive(Clone, Debug)]
pub struct FrameSink {
    ring: Arc<Mutex<FrameRing>>,
    latest: watch::Sender<Option<Arc<Frame>>>,
    counted: Arc<AtomicU64>,
}

impl FrameSink {
    /// Keeps the frame, numbered after every frame given before it.
    pub fn give(&self, mut frame: Frame) {
        frame.number = self
            .counted
            .fetch_add(1, Ordering::Relaxed)
            .saturating_add(1);
        let frame = Arc::new(frame);
        self.ring
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(Arc::clone(&frame));
        self.latest.send_replace(Some(frame));
    }
}

/// A sink for a camera, the ring it fills, and the newest frame from any display as it comes.
#[derive(Debug)]
pub struct Frames {
    pub sink: FrameSink,
    pub ring: Arc<Mutex<FrameRing>>,
    pub newest: watch::Receiver<Option<Arc<Frame>>>,
}

impl Default for Frames {
    fn default() -> Self {
        let ring = Arc::new(Mutex::new(FrameRing::default()));
        let (latest, newest) = watch::channel(None);
        let sink = FrameSink {
            ring: Arc::clone(&ring),
            latest,
            counted: Arc::new(AtomicU64::new(0)),
        };
        Self { sink, ring, newest }
    }
}
