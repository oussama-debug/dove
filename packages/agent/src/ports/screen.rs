use std::time::{Duration, Instant};

use dove_contract::app::Permission;
use dove_contract::value::{App, Point, Rect};

use crate::ports::{Picture, Place, Thousandths};

/// Pictures of one app's front window, for apps that show no readable elements.
/// Every call stops at `by`.
pub trait Capture: Send {
    /// Only that window: never the whole screen, never one of ours. An app that is never touched is
    /// refused before anything is captured. The longer side of the picture is at most `largest_px`;
    /// `number` is the picture's number in the session, so a place named in it can be checked.
    fn window(
        &self,
        app: &App,
        number: u32,
        largest_px: u32,
        by: Instant,
    ) -> Result<Shot, ScreenError>;
    /// Where the window of a shot is now, so a place named in its picture can be checked before use.
    fn frame(&self, window: ShotWindow, by: Instant) -> Result<Rect, ScreenError>;
}

/// The window a picture was taken of, as the screen adapter can find it again.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ShotWindow(u64);

impl ShotWindow {
    pub const fn new(raw: u64) -> Self {
        Self(raw)
    }

    pub const fn get(self) -> u64 {
        self.0
    }
}

/// `Picture`'s `Debug` shows only its format and length, so a shot never prints what it shows.
#[derive(Debug)]
pub struct Shot {
    pub picture: Picture,
    pub width_px: u32,
    pub height_px: u32,
    pub window: ShotWindow,
    /// The window on the screen, in points, when the picture was taken.
    pub frame: Rect,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum PlaceError {
    #[error("the place is in another picture")]
    OtherPicture,
    /// The picture no longer shows where things are; take a new one.
    #[error("the window moved or changed size since the picture")]
    Moved,
    /// The window has no size, or the point would be off every possible screen.
    #[error("the place is on no screen")]
    Outside,
}

impl Shot {
    /// The point on the screen under `place`, if the window is still where it was: `now` is its frame
    /// read again just before use.
    pub fn point(&self, place: &Place, now: Rect) -> Result<Point, PlaceError> {
        if place.picture != self.picture.number {
            return Err(PlaceError::OtherPicture);
        }
        if now != self.frame {
            return Err(PlaceError::Moved);
        }
        Ok(Point {
            x_pt: along(now.x_pt, now.width_pt, place.x)?,
            y_pt: along(now.y_pt, now.height_pt, place.y)?,
        })
    }
}

/// The point `share` of the way along a side, kept inside it so 1000 is the last point, not the next.
fn along(start_pt: i32, length_pt: u32, share: Thousandths) -> Result<i32, PlaceError> {
    let last = i64::from(length_pt.checked_sub(1).ok_or(PlaceError::Outside)?);
    let offset = (i64::from(share.get()) * i64::from(length_pt) / 1000).min(last);
    i32::try_from(i64::from(start_pt) + offset).map_err(|_| PlaceError::Outside)
}

/// What decides whether a new picture is worth sending.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PictureNeed {
    /// The window's elements could be read, so the list already tells what is there.
    pub elements_readable: bool,
    /// The model or the run asked to see the window.
    pub asked: bool,
    /// Something in the window changed since the last picture.
    pub changed: bool,
}

/// Whether to take a picture now. `every` is the receiver's own limit, such as `Pictures::every`.
pub fn picture_due(
    need: PictureNeed,
    last: Option<Instant>,
    every: Duration,
    now: Instant,
) -> bool {
    if need.elements_readable && !need.asked {
        return false;
    }
    match last {
        None => true,
        Some(last) => {
            need.changed
                && now
                    .checked_duration_since(last)
                    .is_some_and(|gap| gap >= every)
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ScreenError {
    #[error("a permission the picture needs is off")]
    NotAllowed(Permission),
    /// An app that is never touched, or one of dove's own windows.
    #[error("this window is never captured")]
    Refused,
    #[error("the picture did not come in time")]
    TimedOut,
    #[error("the app has no window to capture")]
    Gone,
    #[error("the picture could not be taken")]
    Failed,
}
