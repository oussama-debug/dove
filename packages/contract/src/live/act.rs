use crate::live::{ElementId, ScreenVersion};
use crate::value::{Key, Modifiers, Rect, ShortText, WindowId};

/// One native action, planned from a tool call against the screen it names. The hands check the
/// element is still the one read at `seen` before acting, and never act on another.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Act {
    pub seen: ScreenVersion,
    pub kind: ActKind,
}

#[derive(Clone, PartialEq, Eq)]
pub enum ActKind {
    Press {
        element: ElementId,
    },
    /// Puts `text` in the field in place of what it holds.
    Write {
        element: ElementId,
        text: Box<str>,
    },
    /// A key, with or without modifiers, to the window with the keyboard.
    Key {
        key: Key,
        modifiers: Modifiers,
    },
    Scroll {
        element: ElementId,
        toward: Toward,
        points: u32,
    },
    /// Brings the app with this name forward, opening it if it is not running.
    Open {
        app: ShortText,
    },
    /// Moves and sizes a window.
    Arrange {
        window: WindowId,
        frame: Rect,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Toward {
    Up,
    Down,
    Left,
    Right,
}

/// Written text may be anything the person said, so only its length is shown.
impl std::fmt::Debug for ActKind {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Press { element } => formatter
                .debug_struct("Press")
                .field("element", element)
                .finish(),
            Self::Write { element, text } => formatter
                .debug_struct("Write")
                .field("element", element)
                .field("chars", &text.chars().count())
                .finish(),
            Self::Key { key, modifiers } => formatter
                .debug_struct("Key")
                .field("key", key)
                .field("modifiers", modifiers)
                .finish(),
            Self::Scroll {
                element,
                toward,
                points,
            } => formatter
                .debug_struct("Scroll")
                .field("element", element)
                .field("toward", toward)
                .field("points", points)
                .finish(),
            Self::Open { app } => formatter.debug_struct("Open").field("app", app).finish(),
            Self::Arrange { window, frame } => formatter
                .debug_struct("Arrange")
                .field("window", window)
                .field("frame", frame)
                .finish(),
        }
    }
}
