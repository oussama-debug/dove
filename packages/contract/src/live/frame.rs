use std::time::Instant;

use crate::value::Rect;

/// A display, as the system numbers it while it stays connected.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DisplayId(u32);

impl DisplayId {
    pub const fn new(raw: u32) -> Self {
        Self(raw)
    }

    pub const fn get(self) -> u32 {
        self.0
    }
}

/// One picture of a display, taken because something on it changed.
#[derive(Clone, PartialEq, Eq)]
pub struct Frame {
    pub display: DisplayId,
    /// Counts frames from every display; a larger number was taken later.
    pub number: u64,
    pub taken: Instant,
    /// Where the display sits on the desktop, in points.
    pub area: Rect,
    pub width_px: u32,
    pub height_px: u32,
    pub jpeg: Box<[u8]>,
}

/// A frame shows what is on the screen, so only its size is shown.
impl std::fmt::Debug for Frame {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Frame")
            .field("display", &self.display)
            .field("number", &self.number)
            .field("width_px", &self.width_px)
            .field("height_px", &self.height_px)
            .field("jpeg_bytes", &self.jpeg.len())
            .finish_non_exhaustive()
    }
}
