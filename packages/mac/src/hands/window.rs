use std::time::Instant;

use axuielement::{AXPoint, AXSize, AXUIElement};
use dove_agent::ports::ReadError;
use dove_contract::live::{NotSent, Outcome, Refusal};
use dove_contract::value::Rect;

use crate::apps::bundle_of;
use crate::apps::rules::is_excluded;
use crate::elements::act_from_read;
use crate::elements::read::{self, ask};
use crate::elements::rules::{Frame, call_timeout, press_error};
use crate::hands::check::failed;

/// Moves and sizes the window of `pid` that is where the latest read showed it at `was`. Size,
/// then place, then size again, so a window crossing displays ends at the asked size.
pub(crate) fn arrange(pid: i32, was: Rect, frame: Rect, by: Instant) -> Result<(), Outcome> {
    if bundle_of(pid).is_none_or(|bundle| is_excluded(&bundle)) {
        return Err(Outcome::Refused(Refusal::NeverTouched));
    }
    let app = AXUIElement::from_pid(pid).ok_or(Outcome::NotSent(NotSent::Gone))?;
    let windows =
        read::elements(&app, "AXWindows", by).map_err(|error| failed(act_from_read(error)))?;
    let mut frames = Vec::with_capacity(windows.len());
    for window in &windows {
        frames.push(match read::window_of(window, pid, by) {
            Ok((_, frame)) => frame.and_then(Frame::rect),
            Err(ReadError::Gone) => None,
            Err(error) => return Err(failed(act_from_read(error))),
        });
    }
    let window = pick(&frames, was)
        .and_then(|at| windows.get(at).ok_or(NotSent::Gone))
        .map_err(Outcome::NotSent)?;
    match ask(window, by, |window| {
        window.is_attribute_settable("AXPosition")
    }) {
        Ok(true) => {}
        // A window that cannot be moved does not fit the act; nothing was sent.
        Ok(false) => return Err(Outcome::Invalid),
        Err(error) => return Err(failed(act_from_read(error))),
    }
    let size = AXSize {
        width: f64::from(frame.width_pt),
        height: f64::from(frame.height_pt),
    };
    let place = AXPoint {
        x: f64::from(frame.x_pt),
        y: f64::from(frame.y_pt),
    };
    let seconds = call_timeout(by, Instant::now()).ok_or(Outcome::NotSent(NotSent::TimedOut))?;
    window
        .set_timeout(seconds)
        .and_then(|()| window.set_size_attribute("AXSize", size))
        .and_then(|()| window.set_point_attribute("AXPosition", place))
        .and_then(|()| window.set_size_attribute("AXSize", size))
        .map_err(|error| failed(press_error(&error)))
}

/// The one window at `wanted`, among the app's windows as read now: none means the window is gone,
/// one elsewhere or more than one there means it is no longer known for sure.
pub(crate) fn pick(frames: &[Option<Rect>], wanted: Rect) -> Result<usize, NotSent> {
    if frames.is_empty() {
        return Err(NotSent::Gone);
    }
    let mut at = frames
        .iter()
        .enumerate()
        .filter(|(_, frame)| **frame == Some(wanted))
        .map(|(index, _)| index);
    match (at.next(), at.next()) {
        (Some(index), None) => Ok(index),
        (Some(_), Some(_)) | (None, _) => Err(NotSent::Changed),
    }
}

#[cfg(test)]
mod tests {
    use dove_contract::live::NotSent;
    use dove_contract::value::Rect;

    use crate::hands::window::pick;

    fn frame(x_pt: i32) -> Rect {
        Rect {
            x_pt,
            y_pt: 30,
            width_pt: 800,
            height_pt: 600,
        }
    }

    #[test]
    fn the_window_is_the_one_still_where_it_was_read() {
        assert_eq!(
            pick(&[Some(frame(0)), None, Some(frame(50))], frame(50)),
            Ok(2)
        );
    }

    #[test]
    fn a_moved_twin_or_missing_window_is_never_arranged() {
        assert_eq!(pick(&[Some(frame(0))], frame(50)), Err(NotSent::Changed));
        assert_eq!(
            pick(&[Some(frame(50)), Some(frame(50))], frame(50)),
            Err(NotSent::Changed)
        );
        assert_eq!(pick(&[], frame(50)), Err(NotSent::Gone));
    }
}
