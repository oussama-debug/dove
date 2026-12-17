use std::fmt;
use std::time::Instant;

use dove_contract::app::Permission;
use dove_contract::run::Target;
use dove_contract::value::{App, Around, WindowId};

use crate::ports::{Text, Toward};

/// What an app shows of its page once asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Shown,
    /// Asked, and not shown yet.
    Coming,
    /// No page will come: the app shows none, or this window is not one. It is ready, not a failure.
    Nothing,
}

/// Reads and presses what an app shows. Every call that asks another app stops at `by`.
pub trait Elements: Send {
    /// Asks the app once to show its page, and says how far it is. Never waits; call it again while
    /// `Coming`. It may be called while the person speaks, because it changes nothing they can see; it
    /// is never called for an app that must not be touched.
    fn prepare(&self, _app: &App, _by: Instant) -> Result<Page, ReadError> {
        Ok(Page::Nothing)
    }
    fn visible(&self, app: &App, by: Instant) -> Result<Seen, ReadError>;
    fn menus(&self, app: &App, by: Instant) -> Result<Seen, ReadError>;
    /// Where each element `visible` would give is now. Keeps nothing, so the ids an earlier read gave
    /// stay good. A read cut short or with nothing in it is an error: it has nothing to compare.
    fn shown(&self, app: &App, by: Instant) -> Result<Layout, ReadError>;
    /// The element that has the keyboard in `app`; `Ok(None)` when the keyboard is in no field of it,
    /// or in another app.
    fn focused(&self, app: &App, by: Instant) -> Result<Option<Element>, ReadError>;
    /// Presses the element that was read, by its own handle; a changed screen gives `Gone` or
    /// `Changed`, never a wrong press.
    fn press(&self, element: &Element, by: Instant) -> Result<(), ActError>;
    /// Turns the wheel over this very element by about `points`, as a hand on it would, so what
    /// holds it scrolls; a changed screen gives `Gone` or `Changed`, never a scroll elsewhere.
    fn scroll(
        &self,
        over: &Element,
        toward: Toward,
        points: u32,
        by: Instant,
    ) -> Result<(), ActError>;
    /// Puts the keyboard in this very field; a changed screen gives `Gone` or `Changed`.
    fn focus(&self, element: &Element, by: Instant) -> Result<(), ActError>;
    /// What the field holds. A password field gives one mark a character, never its characters.
    fn text(&self, element: &Element, by: Instant) -> Result<Option<String>, ReadError>;
    /// What this very row or tab reads as now, or that it is no longer that item.
    fn selected(&self, element: &Element, by: Instant) -> Result<Selection, ReadError>;
    /// Calls `changed` when anything in the app changes, until the `Watch` is dropped.
    fn watch(
        &self,
        app: &App,
        changed: Box<dyn Fn() + Send + Sync>,
        by: Instant,
    ) -> Result<Watch, ReadError>;
}

/// A pressed row or tab read again: its selection, or why it is no longer the item that was pressed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Selection {
    Selected,
    NotSelected,
    /// The item says nothing about selection.
    Silent,
    /// The item is there with another label, role or place.
    Changed,
    Gone,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ElementId(u64);

impl ElementId {
    pub const fn new(raw: u64) -> Self {
        Self(raw)
    }

    pub const fn get(self) -> u64 {
        self.0
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct Element {
    pub id: ElementId,
    pub target: Target,
    pub around: Around,
    pub window: WindowId,
    pub kind: ElementKind,
    /// The app holds secure typing while this field has the keyboard, as a password prompt or a
    /// terminal with secure entry does. Its secure typing is then expected; the words are a secret
    /// only in a password field, so a card still shows them here.
    pub secure: bool,
    /// The element offers a press; false for a plain text or a picture.
    pub pressable: bool,
    /// Its item in a list of the window; a control inside an item has that item's place.
    pub place: Option<InList>,
    /// Whether a row or tab reads as selected; `None` for any other element, or when it does not say.
    pub selected: Option<bool>,
}

/// A list's number in its window and the item's position among the items shown, both from 1, in
/// reading order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InList {
    pub list: u32,
    pub item: u32,
}

/// The name a list of the window shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListName {
    pub list: u32,
    pub name: Text,
}

impl fmt::Debug for Element {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Element")
            .field("id", &self.id)
            .field("role", &self.target.role)
            .field("window", &self.window)
            .field("kind", &self.kind)
            .field("pressable", &self.pressable)
            .field("place", &self.place)
            .field("selected", &self.selected)
            .finish_non_exhaustive()
    }
}

/// The front window and its shown elements, as `shown` read them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    pub window: WindowId,
    pub targets: Vec<Target>,
}

/// What one read found. `whole` is false when the read stopped at its limit, so an element with
/// the same label may exist outside `elements`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seen {
    pub elements: Vec<Element>,
    pub whole: bool,
    /// The lists of the window that show a name.
    pub lists: Vec<ListName>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ElementKind {
    Plain,
    Password,
    Terminal,
    /// A field where Return only searches; the adapter decides it.
    Search,
}

/// Dropping it stops the watch.
#[derive(Debug)]
pub struct Watch {
    _stop: OnDrop,
}

impl Watch {
    pub fn new(stop: impl FnOnce() + Send + 'static) -> Self {
        Self {
            _stop: OnDrop::new(stop),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ReadError {
    #[error("a permission reading needs is off")]
    NotAllowed(Permission),
    /// An app that is never touched.
    #[error("this is never read")]
    Refused,
    #[error("the app did not answer in time")]
    TimedOut,
    #[error("the app or window is gone")]
    Gone,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ActError {
    #[error("a permission acting needs is off")]
    NotAllowed(Permission),
    /// Secure typing another prompt holds, or an app that is never touched.
    #[error("this is never acted on")]
    Refused,
    /// Becomes a question or a clear failure, never a retry.
    #[error("more than one element matches")]
    Ambiguous,
    /// Looking the element up again took too long; nothing was pressed or typed.
    #[error("the app did not answer in time; nothing was done")]
    TimedOut,
    /// The act was sent and no answer came: it may have taken effect.
    #[error("the act was sent and no answer came")]
    Unanswered,
    #[error("the element is gone")]
    Gone,
    #[error("the element changed since it was read")]
    Changed,
    /// The element offers no press, as a plain text or a picture; nothing was done.
    #[error("the element cannot be pressed")]
    NotPressable,
}

/// Runs `stop` once, when dropped.
pub(crate) struct OnDrop(Option<Box<dyn FnOnce() + Send>>);

impl OnDrop {
    pub(crate) fn new(stop: impl FnOnce() + Send + 'static) -> Self {
        Self(Some(Box::new(stop)))
    }
}

impl Drop for OnDrop {
    fn drop(&mut self) {
        if let Some(stop) = self.0.take() {
            stop();
        }
    }
}

impl fmt::Debug for OnDrop {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("OnDrop")
    }
}
