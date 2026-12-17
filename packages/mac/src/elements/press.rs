use std::time::{Duration, Instant};

use axuielement::AXUIElement;
use dove_agent::ports::{ActError, ReadError};
use dove_contract::run::Role;
use dove_contract::value::{Point, Rect};
use objc2_app_kit::NSWorkspace;

use crate::elements::act_from_read;
use crate::elements::read::{self, ask};
use crate::elements::rows::{Inner, Way, may_click_row, middle, press_target, selection_took, way};
use crate::elements::rules::{self, Frame, act_error, offers_press, press_error};
use crate::pointer::rules::{Spot, spot};
use crate::pointer::{click, displays, wheel};

/// Where a press tells how long each step took, by name, and leaves a line for the log, and asks
/// whether the pointer may move now. When it may not, the press or scroll stops before moving it,
/// as `Changed`, and the caller knows why.
pub(crate) struct Told<'a> {
    pub(crate) timing: &'a (dyn Fn(&'static str, Duration) + Send + Sync),
    pub(crate) note: &'a (dyn Fn(&str) + Send + Sync),
    pub(crate) pointer: &'a (dyn Fn() -> bool + Send + Sync),
}

impl Told<'_> {
    fn timed<T>(&self, step: &'static str, work: impl FnOnce() -> T) -> T {
        let start = Instant::now();
        let done = work();
        (self.timing)(step, start.elapsed());
        done
    }
}

/// One press of an element already checked to be the one meant, with `role` and `bounds` as read:
/// a row its own ways, anything else on the part a person's click would land on.
pub(crate) fn press(
    ax: &AXUIElement,
    (role, bounds): (Role, Rect),
    by: Instant,
    told: &Told<'_>,
) -> Result<(), ActError> {
    if role == Role::Row {
        return press_row(ax, bounds, by, told);
    }
    let inner = inner_press(ax, role, bounds, by, told)?;
    send_press(ax, inner.as_ref(), by, told)
}

/// The part inside `ax` a person's click would land on, when it is not `ax` itself. A part gone
/// since the look means the element changed.
fn inner_press(
    ax: &AXUIElement,
    role: Role,
    bounds: Rect,
    by: Instant,
    told: &Told<'_>,
) -> Result<Option<AXUIElement>, ActError> {
    let parts =
        told.timed("inside", || read::press_parts(ax, by))
            .map_err(|error| match error {
                ReadError::Gone => ActError::Changed,
                error @ (ReadError::NotAllowed(_) | ReadError::Refused | ReadError::TimedOut) => {
                    act_from_read(error)
                }
            })?;
    let inside: Vec<Inner> = parts.iter().map(|&(_, inner)| inner).collect();
    Ok(press_target(role, bounds, &inside)
        .and_then(|at| parts.into_iter().nth(at))
        .map(|(part, _)| part))
}

/// One press, on `inner` when given, else on `ax`; never both, as the first may have happened.
fn send_press(
    ax: &AXUIElement,
    inner: Option<&AXUIElement>,
    by: Instant,
    told: &Told<'_>,
) -> Result<(), ActError> {
    let target = inner.unwrap_or(ax);
    let seconds = rules::call_timeout(by, Instant::now()).ok_or(ActError::TimedOut)?;
    target
        .set_timeout(seconds)
        .map_err(|error| act_error(&error))?;
    told.timed("press", || target.perform_action("AXPress"))
        .map_err(|error| {
            let error = press_error(&error);
            if error == ActError::Gone && inner.is_some() {
                ActError::Changed
            } else {
                error
            }
        })
}

/// A row by its own press action or that of the part a click would land on, else by selecting
/// it, else by such a part, else by a click at its middle.
fn press_row(ax: &AXUIElement, bounds: Rect, by: Instant, told: &Told<'_>) -> Result<(), ActError> {
    let offers = read::actions(ax, by)
        .map(|names| offers_press(&names))
        .map_err(act_from_read)?;
    let selectable = !offers
        && match ask(ax, by, |ax| ax.is_attribute_settable("AXSelected")) {
            Ok(settable) => settable,
            // An element without the attribute cannot be selected; the pointer is tried.
            Err(ReadError::Gone | ReadError::Refused) => false,
            Err(error) => return Err(act_from_read(error)),
        };
    let inner = if selectable {
        None
    } else {
        inner_press(ax, Role::Row, bounds, by, told)?
    };
    match way(Role::Row, offers, selectable, inner.is_some()) {
        Some(Way::Press) => send_press(ax, inner.as_ref(), by, told),
        Some(Way::Select) => {
            told.timed("select", || ax.set_bool_attribute("AXSelected", true))
                .map_err(|error| press_error(&error))?;
            if selection_took(ask(ax, by, |ax| ax.bool_attribute("AXSelected")))? {
                Ok(())
            } else {
                told.timed("click", || click_row(ax, bounds, by, told))
            }
        }
        Some(Way::Pointer) => told.timed("click", || click_row(ax, bounds, by, told)),
        None => Err(ActError::NotPressable),
    }
}

/// A click at the row's middle, only while its app is in front and what lies there is the row
/// itself or a plain part of it.
fn click_row(ax: &AXUIElement, bounds: Rect, by: Instant, told: &Told<'_>) -> Result<(), ActError> {
    let pid = ax.pid().map_err(|_| ActError::Gone)?;
    let front = NSWorkspace::sharedWorkspace()
        .frontmostApplication()
        .map(|front| front.processIdentifier());
    let at = middle(bounds).ok_or(ActError::Changed)?;
    if front != Some(pid) {
        return Err(ActError::Changed);
    }
    let (hit, path) = read::path_at(at, by)
        .map_err(act_from_read)?
        .ok_or(ActError::Refused)?;
    if hit != pid {
        return Err(ActError::Changed);
    }
    may_click_row(&path, bounds)?;
    if !(told.pointer)() {
        return Err(ActError::Changed);
    }
    click(at, by)?;
    place(ax, at, bounds, by, told);
    Ok(())
}

/// Notes a click whose point is on no display, or on another than the one holding its window;
/// the row stands in for a window that cannot be read.
fn place(ax: &AXUIElement, at: Point, row: Rect, by: Instant, told: &Told<'_>) {
    let window = ax
        .pid()
        .ok()
        .zip(
            ask(ax, by, |ax| ax.element_attribute("AXWindow"))
                .ok()
                .flatten(),
        )
        .and_then(|(pid, window)| read::window_of(&window, pid, by).ok())
        .and_then(|(_, frame)| frame.and_then(Frame::rect))
        .unwrap_or(row);
    let displays = displays();
    let kind = match spot(&displays, at, window) {
        Spot::Home => return,
        Spot::Away => "on_another_display",
        Spot::Nowhere => "on_no_display",
    };
    (told.note)(&format!(
        "click {kind} at=({},{}) window=({},{},{},{}) displays={}",
        at.x_pt,
        at.y_pt,
        window.x_pt,
        window.y_pt,
        window.width_pt,
        window.height_pt,
        displays.len()
    ));
}

/// The wheel goes where a hand on the element would put it, so the innermost list that holds it
/// scrolls, in a native list and in a page alike. `points` are up and left, positive.
pub(crate) fn scroll_over(
    ax: &AXUIElement,
    bounds: Rect,
    points: (i32, i32),
    by: Instant,
    told: &Told<'_>,
) -> Result<(), ActError> {
    let pid = ax.pid().map_err(|_| ActError::Gone)?;
    let window = ask(ax, by, |ax| ax.element_attribute("AXWindow"))
        .map_err(act_from_read)?
        .ok_or(ActError::Changed)?;
    let (_, frame) = read::window_of(&window, pid, by).map_err(act_from_read)?;
    let frame = frame.and_then(Frame::rect).ok_or(ActError::Changed)?;
    let at = middle(bounds).ok_or(ActError::Changed)?;
    if !(told.pointer)() {
        return Err(ActError::Changed);
    }
    told.timed("wheel", || wheel(pid, frame, at, points, by))
}
