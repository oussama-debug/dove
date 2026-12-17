//! Where the island goes, from what the displays report, and who has the keyboard. Pure: no window, no macOS call.
//! Coordinates are the Mac's own: points, origin at the bottom left of the main display, y up.

use dove_contract::run::RunCommand;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// One display as macOS reports it. A display is known by its frame, so a moved or resized one counts as new.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Display {
    pub frame: Rect,
    /// The frame less the menu bar and the Dock.
    pub visible: Rect,
    /// Width of the camera housing, read from the display; `None` without one.
    pub notch: Option<f64>,
}

/// What the top of the chosen display looks like, so the page draws the island that fits it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(tag = "shape", rename_all = "snake_case")]
pub enum Shape {
    Notch {
        width: f64,
    },
    MenuBar,
    /// No notch and the menu bar is hidden: the folded island becomes a pill.
    FullScreen,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placed {
    pub display: Rect,
    pub shape: Shape,
    /// The bar window's frame: centred at the top edge of the display.
    pub bar: Rect,
    /// The display the run was on went away.
    pub gone: bool,
}

/// The island as the bar page draws it, in the page's own points from its top left.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Island {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// The bar window never changes size: the widest island (448) with room for its glow on each side, and the tallest card.
pub const BAR_WIDTH: f64 = 576.0;
pub const BAR_HEIGHT: f64 = 640.0;

/// The run's display while it is still there, else the one under the pointer, else the first (the main display).
pub fn place(displays: &[Display], pointer: Point, held: Option<Rect>) -> Option<Placed> {
    let kept = held.and_then(|frame| displays.iter().find(|d| d.frame == frame));
    let display = kept
        .or_else(|| displays.iter().find(|d| d.frame.contains(pointer)))
        .or_else(|| displays.first())?;
    let shape = match display.notch {
        Some(width) => Shape::Notch { width },
        None if display.visible.top() >= display.frame.top() => Shape::FullScreen,
        None => Shape::MenuBar,
    };
    let frame = display.frame;
    Some(Placed {
        display: frame,
        shape,
        bar: Rect {
            x: frame.x + (frame.width - BAR_WIDTH) / 2.0,
            y: frame.top() - BAR_HEIGHT,
            width: BAR_WIDTH,
            height: BAR_HEIGHT,
        },
        gone: held.is_some() && kept.is_none(),
    })
}

/// The overlay over `display`, a frame with its origin at the bottom left of the main display, among
/// overlays in points from the top left of the main display, `main_height` high. Within a point, since
/// the two are read at different scales.
pub fn overlay_over(overlays: &[Rect], display: Rect, main_height: f64) -> Option<usize> {
    let flipped = Rect {
        y: main_height - display.top(),
        ..display
    };
    let near = |a: f64, b: f64| (a - b).abs() < 1.0;
    overlays.iter().position(|o| {
        near(o.x, flipped.x)
            && near(o.y, flipped.y)
            && near(o.width, flipped.width)
            && near(o.height, flipped.height)
    })
}

/// Whether the pointer is over the island itself, not its glow.
pub fn hit(bar: Rect, island: Island, pointer: Point) -> bool {
    Rect {
        x: bar.x + island.x,
        y: bar.top() - island.y - island.height,
        width: island.width,
        height: island.height,
    }
    .contains(pointer)
}

impl Rect {
    fn top(self) -> f64 {
        self.y + self.height
    }

    fn contains(self, p: Point) -> bool {
        p.x >= self.x && p.x < self.x + self.width && p.y >= self.y && p.y < self.top()
    }
}

/// A display's frame in points, origin at the top left of the main display and y down, as the
/// window library reports it in pixels at that display's own scale.
pub fn in_points(position: (i32, i32), size: (u32, u32), scale: f64) -> Rect {
    Rect {
        x: f64::from(position.0) / scale,
        y: f64::from(position.1) / scale,
        width: f64::from(size.0) / scale,
        height: f64::from(size.1) / scale,
    }
}

/// Every command gives the keyboard back but a hold: the pointer resting on a card is no answer, so a
/// card that has the keyboard keeps it.
pub const fn gives_back(command: &RunCommand) -> bool {
    !matches!(command, RunCommand::Hold { .. })
}

/// What the bar does with the keyboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keys {
    Take,
    GiveBack,
    Leave,
}

/// The bar holds the keyboard only while its field is open. It takes it when the field opens or the
/// island is clicked, never after a click elsewhere, and gives it back the moment the field closes.
pub const fn keys(was_typing: bool, typing: bool, is_key: bool, clicked: bool) -> Keys {
    match (typing, is_key) {
        (false, true) => Keys::GiveBack,
        (true, false) if !was_typing || clicked => Keys::Take,
        _ => Keys::Leave,
    }
}
