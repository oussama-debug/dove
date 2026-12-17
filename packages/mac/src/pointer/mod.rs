pub(crate) mod rules;

use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use axuielement::AXUIElement;
use core_graphics::display::CGDisplay;
use core_graphics::event::{
    CGEvent, CGEventFlags, CGEventTapLocation, CGEventType, CGMouseButton, EventField,
    ScrollEventUnit,
};
use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};
use core_graphics::geometry::CGPoint;
use dove_agent::ports::{ActError, Pointer, ReadError, Shot};
use dove_contract::app::Permission;
use dove_contract::value::{App, Point, Rect};
use objc2_app_kit::NSWorkspace;

use crate::apps::pid_of;
use crate::apps::rules::is_excluded;
use crate::elements::act_from_read;
use crate::elements::read::{ask, window_of};
use crate::elements::rules::Frame;
use crate::pointer::rules::{Hit, back, hit_point, inside, may_press, person_acting};

/// The mark the takeover listener knows as ours; `enigo` puts the same one on every key it sends.
pub(crate) const OUR_MARK: i64 = enigo::EVENT_MARKER as i64;

/// True between our button down and its up; held while they are sent, so a stop waits for both.
/// One for the process, because a press on an element can click too.
static HELD: Mutex<bool> = Mutex::new(false);
/// When we last sent pointer events, which the system counts as input like the person's own.
static SENT: Mutex<Option<Instant>> = Mutex::new(None);
/// The system's event type that stands for any input.
const ANY_INPUT: objc2_core_graphics::CGEventType = objc2_core_graphics::CGEventType(u32::MAX);

/// Whether the person used the pointer or the keyboard a moment ago, so the pointer stays theirs.
/// When the system cannot say, it counts as yes.
pub(crate) fn person_active() -> bool {
    let seconds = objc2_core_graphics::CGEventSource::seconds_since_last_event_type(
        objc2_core_graphics::CGEventSourceStateID::HIDSystemState,
        ANY_INPUT,
    );
    let ours = SENT
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .map(|sent| sent.elapsed());
    Duration::try_from_secs_f64(seconds).map_or(true, |since| person_acting(since, ours))
}

fn sent() {
    *SENT.lock().unwrap_or_else(PoisonError::into_inner) = Some(Instant::now());
}

/// Presses with mouse events it builds and marks itself, at the exact point judged. `enigo`'s own
/// button call presses wherever the pointer reads as being, which may still be the old place.
#[derive(Debug, Default)]
pub struct MacPointer;

impl Pointer for MacPointer {
    fn press(&self, app: &App, shot: &Shot, at: Point, by: Instant) -> Result<(), ActError> {
        if is_excluded(app.id.as_str()) {
            return Err(ActError::Refused);
        }
        if Instant::now() >= by {
            return Err(ActError::TimedOut);
        }
        if !axuielement::is_process_trusted() {
            return Err(ActError::NotAllowed(Permission::Accessibility));
        }
        let pid = pid_of(app).ok_or(ActError::Gone)?;
        if u32::try_from(pid) == Ok(std::process::id()) {
            return Err(ActError::Refused);
        }
        let front = NSWorkspace::sharedWorkspace()
            .frontmostApplication()
            .map(|front| front.processIdentifier());
        if front != Some(pid) || !inside(shot.frame, at) {
            return Err(ActError::Changed);
        }
        may_press(hit(at, by).map_err(act_from_read)?, pid, shot.frame)?;
        click(at, by)
    }

    fn release_all(&self) {
        let mut held = HELD.lock().unwrap_or_else(PoisonError::into_inner);
        if !*held {
            return;
        }
        // Only reached when a press stopped between its down and up; nothing more can be done if
        // the event cannot be made.
        let up = CGEventSource::new(CGEventSourceStateID::CombinedSessionState)
            .ok()
            .and_then(|source| {
                let now = CGEvent::new(source.clone()).ok()?.location();
                marked(&source, CGEventType::LeftMouseUp, now)
            });
        if let Some(up) = up {
            up.post(CGEventTapLocation::HID);
            sent();
        }
        *held = false;
    }
}

/// One marked move, down and up at `at`, then the person's pointer back where it was. The caller has
/// checked what lies there. `TimedOut` means nothing was sent.
pub(crate) fn click(at: Point, by: Instant) -> Result<(), ActError> {
    let source = CGEventSource::new(CGEventSourceStateID::CombinedSessionState)
        .map_err(|()| ActError::Refused)?;
    let was = CGEvent::new(source.clone())
        .map_err(|()| ActError::Refused)?
        .location();
    let place = CGPoint::new(f64::from(at.x_pt), f64::from(at.y_pt));
    // Every event exists before the first is sent, so a down is never sent without its up.
    let events = [
        CGEventType::MouseMoved,
        CGEventType::LeftMouseDown,
        CGEventType::LeftMouseUp,
    ]
    .map(|kind| marked(&source, kind, place));
    let [Some(moved), Some(down), Some(up)] = events else {
        return Err(ActError::Refused);
    };
    if Instant::now() >= by {
        return Err(ActError::TimedOut);
    }
    {
        let mut held = HELD.lock().unwrap_or_else(PoisonError::into_inner);
        moved.post(CGEventTapLocation::HID);
        *held = true;
        down.post(CGEventTapLocation::HID);
        up.post(CGEventTapLocation::HID);
        *held = false;
    }
    put_back(&source, (was.x, was.y), (place.x, place.y));
    sent();
    Ok(())
}

/// A marked wheel turn by `points` at `at`, up and left positive, in the front app `pid`'s window `window`,
/// then the person's pointer back where it was. A wheel turn goes where the pointer is, so the
/// pointer goes there first, after the same hit test a click passes.
pub(crate) fn wheel(
    pid: i32,
    window: Rect,
    at: Point,
    points: (i32, i32),
    by: Instant,
) -> Result<(), ActError> {
    if u32::try_from(pid) == Ok(std::process::id()) {
        return Err(ActError::Refused);
    }
    may_press(hit(at, by).map_err(act_from_read)?, pid, window)?;
    let source = CGEventSource::new(CGEventSourceStateID::CombinedSessionState)
        .map_err(|()| ActError::Refused)?;
    let was = CGEvent::new(source.clone())
        .map_err(|()| ActError::Refused)?
        .location();
    let place = CGPoint::new(f64::from(at.x_pt), f64::from(at.y_pt));
    let moved = marked(&source, CGEventType::MouseMoved, place).ok_or(ActError::Refused)?;
    let turn = turn(&source, place, points).ok_or(ActError::Refused)?;
    if Instant::now() >= by {
        return Err(ActError::TimedOut);
    }
    moved.post(CGEventTapLocation::HID);
    turn.post(CGEventTapLocation::HID);
    put_back(&source, (was.x, was.y), (place.x, place.y));
    sent();
    Ok(())
}

/// Every active display's bounds, in the space of accessibility bounds; none when the system cannot say.
pub(crate) fn displays() -> Vec<Rect> {
    CGDisplay::active_displays()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|id| {
            let bounds = CGDisplay::new(id).bounds();
            Frame {
                x: bounds.origin.x,
                y: bounds.origin.y,
                width: bounds.size.width,
                height: bounds.size.height,
            }
            .rect()
        })
        .collect()
}

/// What lies at `at`, as the accessibility hit test sees it; the same test the system uses to say
/// what is under the pointer.
fn hit(at: Point, by: Instant) -> Result<Option<Hit>, ReadError> {
    let (x, y) = hit_point(at).ok_or(ReadError::Refused)?;
    let system = AXUIElement::system_wide().ok_or(ReadError::Gone)?;
    let Some(found) = ask(&system, by, |system| system.element_at_position(x, y))? else {
        return Ok(None);
    };
    let pid = found.pid().map_err(|_| ReadError::Gone)?;
    let role = ask(&found, by, |found| found.string_attribute("AXRole"))?;
    let window = if role.as_deref() == Some("AXWindow") {
        Some(found)
    } else {
        ask(&found, by, |found| found.element_attribute("AXWindow"))?
    };
    let window = match window {
        Some(window) => window_of(&window, pid, by)?.1.and_then(Frame::rect),
        None => None,
    };
    Ok(Some(Hit { pid, window }))
}

fn marked(source: &CGEventSource, kind: CGEventType, place: CGPoint) -> Option<CGEvent> {
    let event = CGEvent::new_mouse_event(source.clone(), kind, place, CGMouseButton::Left).ok()?;
    ours(&event);
    event.set_integer_value_field(EventField::MOUSE_EVENT_CLICK_STATE, 1);
    Some(event)
}

fn turn(source: &CGEventSource, place: CGPoint, (up, left): (i32, i32)) -> Option<CGEvent> {
    let event =
        CGEvent::new_scroll_event(source.clone(), ScrollEventUnit::PIXEL, 2, up, left, 0).ok()?;
    event.set_location(place);
    ours(&event);
    Some(event)
}

/// Marks an event we made as ours, with no modifier: one the person holds, such as the talk
/// shortcut's, would otherwise ride on it and turn a click into a modified click.
fn ours(event: &CGEvent) {
    event.set_integer_value_field(EventField::EVENT_SOURCE_USER_DATA, OUR_MARK);
    event.set_flags(CGEventFlags::CGEventFlagNull);
}

/// Back where the person left it, unless they have moved it since; the takeover listener measures
/// the person's moves from that place.
fn put_back(source: &CGEventSource, was: (f64, f64), pressed: (f64, f64)) {
    let Some(now) = CGEvent::new(source.clone())
        .ok()
        .map(|event| event.location())
    else {
        return;
    };
    if let Some((x, y)) = back(was, (now.x, now.y), pressed)
        && let Some(moved) = marked(source, CGEventType::MouseMoved, CGPoint::new(x, y))
    {
        moved.post(CGEventTapLocation::HID);
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use core_graphics::event::{
        CGEvent, CGEventFlags, CGEventType, CGMouseButton, EventField, ScrollEventUnit,
    };
    use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};
    use core_graphics::geometry::CGPoint;
    use dove_agent::ports::{ActError, Picture, PictureFormat, Pointer, Shot, ShotWindow};
    use dove_contract::value::{App, AppId, Point, Rect, ShortText};

    use crate::apps::keep_away;
    use crate::apps::rules::AppLists;
    use crate::pointer::{MacPointer, OUR_MARK, marked, ours, turn};

    /// The lists a test process runs with; the first given stay for every test.
    fn app(id: &str) -> Option<App> {
        keep_away(AppLists::new(
            vec!["org.example.vault".to_owned()],
            Vec::new(),
        ));
        Some(App {
            id: AppId::try_from(id.to_owned()).ok()?,
            name: ShortText::try_from(id.to_owned()).ok()?,
        })
    }

    fn shot() -> Shot {
        Shot {
            picture: Picture {
                number: 1,
                format: PictureFormat::Jpeg,
                bytes: Vec::new(),
            },
            width_px: 800,
            height_px: 600,
            window: ShotWindow::new(1),
            frame: Rect {
                x_pt: 0,
                y_pt: 0,
                width_pt: 800,
                height_pt: 600,
            },
        }
    }

    const AT: Point = Point { x_pt: 10, y_pt: 10 };

    #[test]
    fn a_password_manager_is_refused_before_anything_is_looked_at() {
        let manager = app("org.example.vault.Helper");
        let answer = manager.map(|manager| {
            MacPointer.press(
                &manager,
                &shot(),
                AT,
                Instant::now() + Duration::from_secs(1),
            )
        });
        assert_eq!(answer, Some(Err(ActError::Refused)));
    }

    #[test]
    fn a_passed_deadline_sends_nothing() {
        let plain = app("org.example.plain");
        let answer = plain.map(|plain| MacPointer.press(&plain, &shot(), AT, Instant::now()));
        assert_eq!(answer, Some(Err(ActError::TimedOut)));
    }

    /// Builds events without sending them; the Option flag stands in for the talk shortcut held.
    /// Builds events through the code that posts them, without sending them.
    #[test]
    fn every_click_and_scroll_we_make_is_ours() {
        let place = CGPoint::new(10.0, 10.0);
        let made = |source: CGEventSource| {
            [
                marked(&source, CGEventType::LeftMouseDown, place),
                turn(&source, place, (5, 0)),
            ]
        };
        let seen: Vec<_> = CGEventSource::new(CGEventSourceStateID::Private)
            .map(made)
            .into_iter()
            .flatten()
            .map(|event| {
                event.map(|event| {
                    (
                        event.get_flags(),
                        event.get_integer_value_field(EventField::EVENT_SOURCE_USER_DATA),
                    )
                })
            })
            .collect();
        assert_eq!(
            seen,
            vec![Some((CGEventFlags::CGEventFlagNull, OUR_MARK)); 2]
        );
    }

    #[test]
    fn our_clicks_and_scrolls_carry_no_modifier_the_person_holds() {
        let made = |source: CGEventSource| {
            let click = CGEvent::new_mouse_event(
                source.clone(),
                CGEventType::LeftMouseDown,
                CGPoint::new(10.0, 10.0),
                CGMouseButton::Left,
            );
            let scroll = CGEvent::new_scroll_event(source, ScrollEventUnit::PIXEL, 1, 5, 0, 0);
            [click, scroll]
        };
        let events = CGEventSource::new(CGEventSourceStateID::Private).map(made);
        let seen: Vec<_> = events
            .into_iter()
            .flatten()
            .map(|event| {
                event.map(|event| {
                    event.set_flags(CGEventFlags::CGEventFlagAlternate);
                    ours(&event);
                    (
                        event.get_flags(),
                        event.get_integer_value_field(EventField::EVENT_SOURCE_USER_DATA),
                    )
                })
            })
            .collect();
        assert_eq!(seen, vec![Ok((CGEventFlags::CGEventFlagNull, OUR_MARK)); 2]);
    }
}
