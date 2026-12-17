//! Keeps what is on the desktop known at every moment, so nothing waits to read the screen.
//!
//! `desktop` keeps the windows of every app, read again only when something changed; `frames`
//! keeps the latest pictures of every display. A system adapter implements both ports.

pub mod desktop {
    mod port;
    mod runner;

    pub use port::{Changes, Desktop, ReadFailed, Running, Seen, WatchFailed};
    pub use runner::{Eyes, Settings, Sight, start};
}

pub mod frames {
    mod port;
    mod ring;

    pub use port::{Camera, CameraFailed, FrameSink, Frames};
    pub use ring::{FrameRing, RING};
}
