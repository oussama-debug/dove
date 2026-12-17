mod elements;
pub(crate) mod shown;
mod watch;
mod windows;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use axuielement::AXUIElement;
use dove_agent::ports::{ReadError, ScreenError};
use dove_contract::live::{ElementId, ElementSeen, Observation};
use dove_contract::value::WindowId;
use dove_eyes::desktop::{Changes, Desktop, ReadFailed, Running, Seen, WatchFailed};
use objc2::rc::autoreleasepool;
use objc2_app_kit::NSWorkspace;

use crate::desktop::elements::{Ids, element, stopped};
use crate::desktop::shown::Shown;
use crate::desktop::windows::{Owner, arrange, focused_window, owner};
use crate::elements::read;
use crate::elements::rules::{Frame, Sizeless};
use crate::screen::listed_windows;

/// What the hands act through: the latest read's elements and windows.
pub(crate) type Handles = Arc<Mutex<Shown<AXUIElement>>>;

/// Every window on the desktop, from the system's window list, and what the focused one shows,
/// through accessibility. It only reads.
#[derive(Debug, Default)]
pub struct MacDesktop {
    ids: Mutex<Ids>,
    shown: Handles,
}

/// The elements of the focused window, the handle of each, and whether they were read to the end.
type Found = (Vec<ElementSeen>, HashMap<ElementId, AXUIElement>, bool);

impl MacDesktop {
    pub fn new() -> Self {
        Self::default()
    }

    fn store(&self) -> MutexGuard<'_, Shown<AXUIElement>> {
        self.shown.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A desktop whose reads the hands holding `shown` act through.
    pub(crate) fn sharing(shown: &Handles) -> Self {
        Self {
            ids: Mutex::default(),
            shown: Arc::clone(shown),
        }
    }

    fn seen(&self, by: Instant) -> Result<Seen, ReadFailed> {
        if !axuielement::is_process_trusted() {
            return Err(ReadFailed::NotAllowed);
        }
        let listed = listed_windows(by).map_err(|error| screen_failed(&error))?;
        let own = i32::try_from(std::process::id()).ok();
        let front = front_app(own);
        let reached = match &front {
            Some((pid, found)) if !found.kept_away => focused(*pid, by)?,
            Some(_) | None => Reached::Nothing,
        };
        let frame = match &reached {
            Reached::Window(focused) => focused.clip.rect(),
            Reached::Nothing | Reached::Cut => None,
        };
        let window = front.as_ref().and_then(|&(pid, _)| {
            focused_window(listed.iter().map(|(window, _)| window), pid, frame)
        });
        let bundle = front
            .as_ref()
            .map_or("", |(_, found)| found.app.id.as_str());
        let (elements, handles, whole) = self.elements(reached, window, bundle, by)?;
        let places = listed
            .iter()
            .map(|(window, _)| (WindowId::new(window.id), (window.pid, window.frame)))
            .collect();
        self.store().keep(handles, places);
        Ok(Seen {
            windows: arrange(listed, own, window, owner),
            elements,
            whole,
        })
    }

    /// The elements of the focused window, known as `window` when the window list has it, and
    /// whether they were read to the end.
    fn elements(
        &self,
        reached: Reached,
        window: Option<u32>,
        bundle: &str,
        by: Instant,
    ) -> Result<Found, ReadFailed> {
        let focused = match reached {
            Reached::Window(focused) => focused,
            Reached::Nothing => return Ok((Vec::new(), HashMap::new(), true)),
            Reached::Cut => return Ok((Vec::new(), HashMap::new(), false)),
        };
        let id = window.map_or(focused.id, WindowId::new);
        let read = match read::inside_window(
            &focused.ax,
            (id, focused.clip, Sizeless::EnteredInside),
            bundle,
            by,
        ) {
            Ok(read) => read,
            Err(error) => return Ok((Vec::new(), HashMap::new(), stopped(error)?)),
        };
        let ids = self
            .ids
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .of(id, read.nodes.iter().map(|node| node.path));
        let (handles, elements) = read
            .nodes
            .into_iter()
            .zip(ids)
            .map(|(node, id)| element(id, node))
            .unzip();
        Ok((elements, handles, !read.cut))
    }
}

/// The window with the keyboard in the front app, its accessibility id and its frame.
struct Focused {
    ax: AXUIElement,
    id: WindowId,
    clip: Frame,
}

/// How far the read of the front app's window got.
enum Reached {
    Window(Focused),
    Nothing,
    Cut,
}

impl Desktop for MacDesktop {
    fn read(&self, by: Instant) -> Result<Seen, ReadFailed> {
        autoreleasepool(|_| self.seen(by))
    }

    fn watch(&self, changes: Changes) -> Result<Running, WatchFailed> {
        watch::start(changes)
    }

    fn shown(&self, observation: &Arc<Observation>) {
        self.store().published(observation);
    }
}

/// The app in front, unless it is ours.
fn front_app(own: Option<i32>) -> Option<(i32, Owner)> {
    let pid = NSWorkspace::sharedWorkspace()
        .frontmostApplication()?
        .processIdentifier();
    if Some(pid) == own {
        return None;
    }
    Some((pid, owner(pid)?))
}

fn focused(pid: i32, by: Instant) -> Result<Reached, ReadFailed> {
    let Some(app) = AXUIElement::from_pid(pid) else {
        return Ok(Reached::Nothing);
    };
    let window = match read::window_in_front(&app, by) {
        Ok(Some(window)) => window,
        Ok(None) => return Ok(Reached::Nothing),
        Err(error) => return cut_at(error),
    };
    match read::window_of(&window, pid, by) {
        Ok((id, Some(clip))) => Ok(Reached::Window(Focused {
            ax: window,
            id,
            clip,
        })),
        Ok((_, None)) => Ok(Reached::Nothing),
        Err(error) => cut_at(error),
    }
}

fn cut_at(error: ReadError) -> Result<Reached, ReadFailed> {
    Ok(if stopped(error)? {
        Reached::Nothing
    } else {
        Reached::Cut
    })
}

const fn screen_failed(error: &ScreenError) -> ReadFailed {
    match error {
        ScreenError::NotAllowed(_) => ReadFailed::NotAllowed,
        ScreenError::TimedOut | ScreenError::Failed | ScreenError::Gone | ScreenError::Refused => {
            ReadFailed::TimedOut
        }
    }
}
