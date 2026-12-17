use crate::live::ScreenVersion;
use crate::run::Role;
use crate::value::{App, Rect, ShortText, WindowId};

/// What the eyes knew of the whole desktop at one version.
#[derive(Clone, PartialEq, Eq)]
pub struct Observation {
    pub version: ScreenVersion,
    /// Every window on every display, frontmost first.
    pub windows: Vec<WindowSeen>,
    /// What the focused window shows, in reading order.
    pub elements: Vec<ElementSeen>,
    /// False when the read of the elements stopped at its limit, so more may be shown.
    pub whole: bool,
}

impl Observation {
    pub const fn empty() -> Self {
        Self {
            version: ScreenVersion::NONE,
            windows: Vec::new(),
            elements: Vec::new(),
            whole: true,
        }
    }

    /// The window with the keyboard, if any.
    pub fn focused(&self) -> Option<&WindowSeen> {
        self.windows.iter().find(|window| window.focused)
    }

    pub fn element(&self, id: ElementId) -> Option<&ElementSeen> {
        self.elements.iter().find(|element| element.id == id)
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct WindowSeen {
    pub app: App,
    pub window: WindowId,
    pub title: Option<ShortText>,
    pub frame: Rect,
    pub focused: bool,
}

/// An element keeps its id from one version to the next for as long as it stays in its place.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ElementId(u32);

impl ElementId {
    pub const fn new(raw: u32) -> Self {
        Self(raw)
    }

    pub const fn get(self) -> u32 {
        self.0
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct ElementSeen {
    pub id: ElementId,
    pub role: Role,
    pub label: Option<ShortText>,
    pub frame: Rect,
    pub pressable: bool,
    pub focused: bool,
    /// Whether a row or tab reads as selected; `None` when it says nothing.
    pub selected: Option<bool>,
    /// A field that hides what it holds; what it holds is never read.
    pub secret: bool,
}

/// What the screen shows, so only how much of it there is.
impl std::fmt::Debug for Observation {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Observation")
            .field("version", &self.version)
            .field("windows", &self.windows.len())
            .field("elements", &self.elements.len())
            .field("whole", &self.whole)
            .finish()
    }
}

/// A window's title can name what the person works on, so only its size is shown.
impl std::fmt::Debug for WindowSeen {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("WindowSeen")
            .field("window", &self.window)
            .field(
                "title_bytes",
                &self.title.as_ref().map(|title| title.as_str().len()),
            )
            .field("focused", &self.focused)
            .finish_non_exhaustive()
    }
}

/// An element's label is screen text, so only its size is shown.
impl std::fmt::Debug for ElementSeen {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ElementSeen")
            .field("id", &self.id)
            .field("role", &self.role)
            .field(
                "label_bytes",
                &self.label.as_ref().map(|label| label.as_str().len()),
            )
            .field("secret", &self.secret)
            .finish_non_exhaustive()
    }
}
