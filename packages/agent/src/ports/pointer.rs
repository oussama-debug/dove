use std::time::Instant;

use dove_contract::value::{App, Point};

use crate::ports::{ActError, Shot};

/// Presses at a place in a window, for apps that show no elements to press.
pub trait Pointer: Send {
    /// One press and release at `at`, inside the window `shot` was taken of. Just before, it checks
    /// that `app` is in front, that the window is still at `shot.frame`, and that what lies at `at`
    /// belongs to that window and nothing over it; otherwise nothing is sent. An app that is never
    /// touched is refused first. `TimedOut` means nothing was sent; `Unanswered` that it was.
    fn press(&self, app: &App, shot: &Shot, at: Point, by: Instant) -> Result<(), ActError>;
    /// Lets go of a button it holds; called when a run stops or the person takes over.
    fn release_all(&self);
}
