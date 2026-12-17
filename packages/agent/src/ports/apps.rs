use std::time::Instant;

use dove_contract::value::App;

pub trait Apps: Send {
    /// Read from a cache, so it does not block. One `App` for each name a person may say,
    /// the shown name first; entries with one `AppId` are one app.
    fn installed(&self) -> Vec<App>;
    /// A live lookup of every app on the computer, slower than `installed`. Asked only when a name
    /// is missing from `installed`, so the cache is never the limit; stops at `by`.
    fn look_again(&self, by: Instant) -> Vec<App>;
    fn front(&self) -> Option<App>;
    /// An app dove never reads or acts on, such as a password manager. Answered from a cache,
    /// so it does not block. The person's own excluded apps come from the rules, not from here.
    fn untouchable(&self, app: &App) -> bool;
    /// Returns once asked; the engine waits for `front` to prove it.
    fn open(&self, app: &App) -> Result<(), AppError>;
    /// Opens the default browser on a search for exactly these words, and returns that browser,
    /// so the engine can prove it came to the front.
    fn search_web(&self, words: &str) -> Result<App, AppError>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum AppError {
    #[error("the app is no longer installed")]
    Gone,
    /// The system would not open it, or it is never touched.
    #[error("the app could not be opened")]
    Refused,
}
