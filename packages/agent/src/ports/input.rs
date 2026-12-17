use dove_contract::value::{App, KeyChord};

use crate::ports::{ActError, Element};

/// Keys and scrolling, as if from the keyboard and trackpad. Each call goes only where it was judged:
/// it refuses with `Changed` when the keyboard or the front app is no longer the one named.
pub trait Input: Send {
    /// Types into `into` only. The engine sends one short piece at a time, so a stop or a takeover
    /// is seen between pieces.
    fn type_text(&self, into: &Element, words: &str) -> Result<(), ActError>;
    fn keys(&self, to: &App, chord: &KeyChord) -> Result<(), ActError>;
    /// A said shortcut; the adapter knows which keys mean it on its system.
    fn shortcut(&self, to: &App, which: Shortcut) -> Result<(), ActError>;
    fn scroll(&self, to: &App, way: Scroll) -> Result<(), ActError>;
    /// Lets go of every key it holds; called when a run stops or the person takes over.
    fn release_all(&self);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shortcut {
    Back,
    Forward,
    NewTab,
    NextTab,
    PreviousTab,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scroll {
    Up,
    Down,
    Top,
    Bottom,
}

/// One way along a list, when it is looked through a page at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Toward {
    Up,
    Down,
}
