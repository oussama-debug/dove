pub(crate) mod handles;
pub(crate) mod page;
pub(crate) mod press;
pub(crate) mod read;
pub(crate) mod rows;
pub(crate) mod rules;

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError, mpsc};
use std::time::{Duration, Instant};

use axuielement::{AXError, AXObserver, AXUIElement};
use core_foundation::runloop::CFRunLoop;
use dove_agent::ports::{
    ActError, Element, ElementId, ElementKind, Elements, Layout, Page, ReadError, Seen, Selection,
    Toward, Watch,
};
use dove_contract::app::Permission;
use dove_contract::run::Role;
use dove_contract::value::{App, Around, ShortText, WindowId};
use objc2_app_kit::NSRunningApplication;

use crate::apps::rules::is_excluded;
use crate::apps::{path_of, pid_of};
use crate::elements::handles::Handles;
use crate::elements::page::{
    Asked, Decision, SHOW_PAGE, SHOW_PAGE_OLDER, Shows, decide, taken, took, unknown_setting,
};
use crate::elements::read::{Node, ask};
use crate::elements::rules::{
    Fit, absent_is_none, act_error, comparable, kept_id, masked, press_error, renders_web,
    same_target, trace,
};
use crate::takeover::rules::holds;
use crate::takeover::{secure_holder, stopper};

/// Processes remembered as asked to show their page; past this, those that quit are forgotten.
const MOST_ASKED: usize = 32;
/// How deep in an app bundle's frameworks a web engine's page helper is looked for.
const HELPER_DEPTH: u8 = 5;

/// What changed in an app, for `watch`.
const CHANGES: [&str; 10] = [
    "AXValueChanged",
    "AXUIElementDestroyed",
    "AXCreated",
    "AXFocusedUIElementChanged",
    "AXFocusedWindowChanged",
    "AXWindowCreated",
    "AXTitleChanged",
    "AXSelectedChildrenChanged",
    "AXSelectedRowsChanged",
    "AXLayoutChanged",
];

/// Told how long each step took, by name, with nothing read in it:
/// `read_window` or `read_window_cut`, `check_again`, `press`, and each read-back of a pressed row
/// or tab as `selected_yes`, `_no`, `_silent`, `_changed`, `_gone` or `_unread`.
pub type Timing = Box<dyn Fn(&'static str, Duration) + Send + Sync>;
/// A line for the shell's own log.
pub type Note = Box<dyn Fn(&str) + Send + Sync>;

/// Reads and presses elements through macOS accessibility. It never moves the pointer.
pub struct MacElements {
    handles: Mutex<Handles>,
    web: Mutex<HashMap<String, bool>>,
    /// Apps built on a web engine that were asked to show their page, by process, with the app's id.
    asked: Mutex<HashMap<i32, (String, Asked)>>,
    next: AtomicU64,
    timing: Timing,
    note: Note,
    /// The element last given the keyboard, and its window, to know it again if it changes then.
    last_focus: Mutex<Option<(ElementId, WindowId)>>,
}

impl std::fmt::Debug for MacElements {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("MacElements")
    }
}

impl MacElements {
    pub fn new(timing: Timing, note: Note) -> Self {
        Self {
            handles: Mutex::default(),
            web: Mutex::default(),
            asked: Mutex::default(),
            next: AtomicU64::new(0),
            timing,
            note,
            last_focus: Mutex::default(),
        }
    }

    fn told(&self) -> press::Told<'_> {
        press::Told {
            timing: &*self.timing,
            note: &*self.note,
            pointer: &|| true,
        }
    }

    fn timed<T>(&self, step: &'static str, work: impl FnOnce() -> T) -> T {
        let start = Instant::now();
        let done = work();
        (self.timing)(step, start.elapsed());
        done
    }

    /// Keeps the handles of `nodes` as a new read of their windows.
    fn keep(&self, nodes: Vec<Node>, bundle: &str) -> Vec<Element> {
        let mut handles = self.handles.lock().unwrap_or_else(PoisonError::into_inner);
        let mut begun = Vec::new();
        for node in &nodes {
            if !begun.contains(&node.window) {
                handles.begin(node.window, bundle);
                begun.push(node.window);
            }
        }
        nodes
            .into_iter()
            .map(|node| self.element(&mut handles, node, bundle, None))
            .collect()
    }

    /// Keeps `node`'s handle in the newest read of its window, under `id` or a new one.
    fn element(
        &self,
        handles: &mut Handles,
        node: Node,
        bundle: &str,
        id: Option<ElementId>,
    ) -> Element {
        let id = id.unwrap_or_else(|| ElementId::new(self.next.fetch_add(1, Ordering::Relaxed)));
        handles.add(node.window, bundle, id, node.ax, node.target.clone());
        let labels: Vec<ShortText> = node
            .around
            .into_iter()
            .filter_map(|label| ShortText::try_from(label).ok())
            .collect();
        Element {
            id,
            target: node.target,
            around: Around::try_from(labels).unwrap_or_else(|_| Around::none()),
            window: node.window,
            kind: node.kind,
            secure: false,
            pressable: node.pressable,
            place: node.place,
            selected: node.selected,
        }
    }

    /// The element with the keyboard keeps the id it was listed with, or the id of the one last
    /// given the keyboard when that reads now as it does, so a focus is known to have taken even
    /// when the field grew or moved on getting it.
    fn focused_id(&self, node: &Node, by: Instant) -> Result<Option<ElementId>, ReadError> {
        let (listed, last) = {
            let handles = self.handles.lock().unwrap_or_else(PoisonError::into_inner);
            let listed = handles.find(node.window, &node.target);
            let last = self
                .last_focus
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .and_then(|(id, window)| {
                    handles
                        .get(window, id)
                        .map(|(_, ax)| (id, window, ax.clone()))
                });
            (listed, last)
        };
        let last = match (listed, last) {
            (None, Some((id, window, ax))) => Some((id, window, read::target_now(&ax, false, by)?)),
            (Some(_) | None, _) => None,
        };
        Ok(kept_id(
            listed,
            last.as_ref()
                .map(|(id, window, now)| (*id, *window, now.as_ref())),
            &node.target,
            node.window,
        ))
    }

    /// The kept handle of `element`, checked to be that element still.
    fn checked(&self, element: &Element, fit: Fit, by: Instant) -> Result<AXUIElement, ActError> {
        let ax = {
            let handles = self.handles.lock().unwrap_or_else(PoisonError::into_inner);
            let (bundle, ax) = handles
                .get(element.window, element.id)
                .ok_or(ActError::Gone)?;
            if is_excluded(bundle) {
                return Err(ActError::Refused);
            }
            ax.clone()
        };
        let now = self
            .timed("check_again", || {
                read::target_now(&ax, element.target.role == Role::Row, by)
            })
            .map_err(act_from_read)?;
        same_target(&element.target, now.as_ref(), fit)?;
        Ok(ax)
    }

    /// Decides on what `pid` shows now, from what was remembered of it, and remembers the outcome.
    fn remember(&self, app: &App, pid: i32, shows: Shows) -> Decision {
        let mut asked = self.asked.lock().unwrap_or_else(PoisonError::into_inner);
        let before = asked
            .get(&pid)
            .filter(|(id, _)| id == app.id.as_str())
            .map(|&(_, remembered)| remembered);
        let decision = decide(shows, before, Instant::now());
        match decision.remember {
            Some(remembered) => {
                if asked.len() >= MOST_ASKED && !asked.contains_key(&pid) {
                    asked.retain(|&known, _| {
                        NSRunningApplication::runningApplicationWithProcessIdentifier(known)
                            .is_some()
                    });
                    if asked.len() >= MOST_ASKED {
                        asked.clear();
                    }
                }
                asked.insert(pid, (app.id.as_str().to_owned(), remembered));
            }
            None => {
                asked.remove(&pid);
            }
        }
        decision
    }

    /// The app with `pid` took the ask just made.
    fn took_ask(&self, pid: i32) {
        let mut asked = self.asked.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, remembered)) = asked.get_mut(&pid) {
            *remembered = took(*remembered, Instant::now());
        }
    }

    /// Whether the app is built on a web engine, read once from its bundle.
    fn renders_web(&self, app: &App, pid: i32) -> bool {
        let mut web = self.web.lock().unwrap_or_else(PoisonError::into_inner);
        *web.entry(app.id.as_str().to_owned()).or_insert_with(|| {
            let mut names = Vec::new();
            if let Some(path) = path_of(pid) {
                helper_names(&path.join("Contents/Frameworks"), HELPER_DEPTH, &mut names);
            }
            renders_web(names.iter().map(String::as_str))
        })
    }

    fn seen(&self, read: read::Read, bundle: &str) -> Seen {
        Seen {
            whole: !read.cut,
            elements: self.keep(read.nodes, bundle),
            lists: read.lists,
        }
    }
}

/// Asks the app to show its page, with the older setting only when it does not know the newer, and
/// says whether the app took the ask. Only a missing permission is an error: an app too busy to take
/// it, as while it starts, is asked again at the next look.
fn show_page(ax: &AXUIElement, by: Instant) -> Result<bool, ReadError> {
    let Some(seconds) = rules::call_timeout(by, Instant::now()) else {
        return Ok(false);
    };
    if let Err(AXError::APIDisabled) = ax.set_timeout(seconds) {
        return Err(ReadError::NotAllowed(Permission::Accessibility));
    }
    let newer = ax.set_bool_attribute(SHOW_PAGE, true);
    let older = match &newer {
        Err(error) if unknown_setting(error) => Some(ax.set_bool_attribute(SHOW_PAGE_OLDER, true)),
        _ => None,
    };
    if matches!(
        (&newer, &older),
        (Err(AXError::APIDisabled), _) | (_, Some(Err(AXError::APIDisabled)))
    ) {
        return Err(ReadError::NotAllowed(Permission::Accessibility));
    }
    Ok(taken(&newer, older.as_ref()))
}

/// The names of app bundles in a frameworks folder, a few levels down, without entering them.
fn helper_names(folder: &Path, depth: u8, into: &mut Vec<String>) {
    let (Some(inner), Ok(entries)) = (depth.checked_sub(1), std::fs::read_dir(folder)) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let is_folder = entry.file_type().is_ok_and(|kind| kind.is_dir());
        if name.ends_with(".app") {
            into.push(name);
        } else if is_folder {
            helper_names(&entry.path(), inner, into);
        }
    }
}

fn trusted() -> Result<(), ReadError> {
    if axuielement::is_process_trusted() {
        Ok(())
    } else {
        Err(ReadError::NotAllowed(Permission::Accessibility))
    }
}

fn open_app(app: &App) -> Result<(AXUIElement, i32), ReadError> {
    trusted()?;
    if is_excluded(app.id.as_str()) {
        return Err(ReadError::Refused);
    }
    let pid = pid_of(app).ok_or(ReadError::Gone)?;
    Ok((AXUIElement::from_pid(pid).ok_or(ReadError::Gone)?, pid))
}

pub(crate) fn act_from_read(error: ReadError) -> ActError {
    match error {
        ReadError::NotAllowed(permission) => ActError::NotAllowed(permission),
        ReadError::Refused => ActError::Refused,
        ReadError::TimedOut => ActError::TimedOut,
        ReadError::Gone => ActError::Gone,
    }
}

/// A read through a kept handle fails as the check of that handle did; a changed element is gone.
fn read_from_act(error: ActError) -> ReadError {
    match error {
        ActError::NotAllowed(permission) => ReadError::NotAllowed(permission),
        ActError::Refused => ReadError::Refused,
        ActError::TimedOut | ActError::Unanswered => ReadError::TimedOut,
        ActError::Ambiguous | ActError::Gone | ActError::Changed | ActError::NotPressable => {
            ReadError::Gone
        }
    }
}

impl Elements for MacElements {
    /// Only an app built on a web engine is asked, since other apps always show their elements and the
    /// older setting disturbs native windows. Never waits: one look, and an ask when one is due.
    fn prepare(&self, app: &App, by: Instant) -> Result<Page, ReadError> {
        let (ax, pid) = open_app(app)?;
        if !self.renders_web(app, pid) {
            return Ok(Page::Nothing);
        }
        let shows = read::page(&ax, by)?;
        let decision = self.remember(app, pid, shows);
        if decision.ask && show_page(&ax, by)? {
            self.took_ask(pid);
        }
        Ok(decision.answer)
    }

    fn visible(&self, app: &App, by: Instant) -> Result<Seen, ReadError> {
        let (ax, pid) = open_app(app)?;
        let bundle = app.id.as_str();
        let start = Instant::now();
        let read = read::front_window(&ax, bundle, pid, by)?;
        (self.timing)(
            if read.cut {
                "read_window_cut"
            } else {
                "read_window"
            },
            start.elapsed(),
        );
        Ok(self.seen(read, bundle))
    }

    fn shown(&self, app: &App, by: Instant) -> Result<Layout, ReadError> {
        let (ax, pid) = open_app(app)?;
        let read = read::front_window(&ax, app.id.as_str(), pid, by)?;
        comparable(
            read.cut,
            read.nodes
                .into_iter()
                .map(|node| (node.window, node.target)),
        )
    }

    fn menus(&self, app: &App, by: Instant) -> Result<Seen, ReadError> {
        let (ax, pid) = open_app(app)?;
        let read = read::menu_items(&ax, pid, by)?;
        Ok(self.seen(read, app.id.as_str()))
    }

    fn focused(&self, app: &App, by: Instant) -> Result<Option<Element>, ReadError> {
        let (_, app_pid) = open_app(app)?;
        let Some((ax, pid)) = read::focused(app_pid, by)? else {
            return Ok(None);
        };
        if !rules::keyboard_in(app_pid, pid) {
            return Ok(None);
        }
        let bundle = app.id.as_str();
        let Some(node) = read::single(ax, bundle, pid, by)? else {
            return Ok(None);
        };
        let id = self.focused_id(&node, by)?;
        let mut handles = self.handles.lock().unwrap_or_else(PoisonError::into_inner);
        let field = self.element(&mut handles, node, bundle, id);
        Ok(Some(Element {
            secure: holds(secure_holder(), pid),
            ..field
        }))
    }

    fn press(&self, element: &Element, by: Instant) -> Result<(), ActError> {
        trusted().map_err(act_from_read)?;
        let ax = self.checked(element, Fit::Exact, by)?;
        let target = (element.target.role, element.target.bounds);
        press::press(&ax, target, by, &self.told())
    }

    /// The wheel goes where a hand on the element would put it, so the innermost list that holds
    /// it scrolls, in a native list and in a page alike.
    fn scroll(
        &self,
        over: &Element,
        toward: Toward,
        points: u32,
        by: Instant,
    ) -> Result<(), ActError> {
        trusted().map_err(act_from_read)?;
        let ax = self.checked(over, Fit::Exact, by)?;
        let up = i32::try_from(points).map_err(|_| ActError::Changed)?;
        let points = match toward {
            Toward::Up => up,
            Toward::Down => up.checked_neg().ok_or(ActError::Changed)?,
        };
        press::scroll_over(&ax, over.target.bounds, (points, 0), by, &self.told())
    }

    fn focus(&self, element: &Element, by: Instant) -> Result<(), ActError> {
        trusted().map_err(act_from_read)?;
        let ax = self.checked(element, Fit::Exact, by)?;
        let seconds = rules::call_timeout(by, Instant::now()).ok_or(ActError::TimedOut)?;
        ax.set_timeout(seconds).map_err(|error| act_error(&error))?;
        self.timed("focus", || ax.set_bool_attribute("AXFocused", true))
            .map_err(|error| press_error(&error))?;
        *self
            .last_focus
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some((element.id, element.window));
        Ok(())
    }

    fn text(&self, element: &Element, by: Instant) -> Result<Option<String>, ReadError> {
        trusted()?;
        let ax = self
            .checked(element, Fit::SameOrigin, by)
            .map_err(read_from_act)?;
        if element.kind == ElementKind::Password {
            // Only the length is read; the value itself never leaves the field.
            return ask(&ax, by, |ax| Ok(ax.i64_attribute("AXNumberOfCharacters")))
                .and_then(absent_is_none)
                .map(masked);
        }
        ask(&ax, by, |ax| ax.string_attribute("AXValue"))
    }

    fn selected(&self, element: &Element, by: Instant) -> Result<Selection, ReadError> {
        trusted()?;
        let start = Instant::now();
        let read = match self.checked(element, Fit::SameOrigin, by) {
            Ok(ax) => ask(&ax, by, |ax| Ok(ax.bool_attribute("AXSelected")))
                .and_then(absent_is_none)
                .map(|selected| match selected {
                    Some(true) => Selection::Selected,
                    Some(false) => Selection::NotSelected,
                    None => Selection::Silent,
                }),
            Err(ActError::Changed) => Ok(Selection::Changed),
            Err(ActError::Gone) => Ok(Selection::Gone),
            Err(
                error @ (ActError::NotAllowed(_)
                | ActError::Refused
                | ActError::TimedOut
                | ActError::Unanswered
                | ActError::Ambiguous
                | ActError::NotPressable),
            ) => Err(read_from_act(error)),
        };
        (self.timing)(trace(&read), start.elapsed());
        read
    }

    fn watch(
        &self,
        app: &App,
        changed: Box<dyn Fn() + Send + Sync>,
        by: Instant,
    ) -> Result<Watch, ReadError> {
        let (_, pid) = open_app(app)?;
        let (started, wait) = mpsc::channel();
        let thread = std::thread::spawn(move || {
            let Ok(mut observer) = AXObserver::new(pid, move |_| changed()) else {
                return drop(started.send(None));
            };
            let Some(app) = AXUIElement::from_pid(pid) else {
                return drop(started.send(None));
            };
            let added = CHANGES
                .iter()
                .filter(|change| observer.add_notification(&app, change).is_ok())
                .count();
            if added == 0 {
                return drop(started.send(None));
            }
            observer.schedule_on_current_run_loop();
            if started.send(Some(CFRunLoop::get_current())).is_ok() {
                CFRunLoop::run_current();
            }
            observer.unschedule_from_run_loop();
        });
        let left = by
            .checked_duration_since(Instant::now())
            .ok_or(ReadError::TimedOut)?;
        let run_loop = wait
            .recv_timeout(left)
            .map_err(|_| ReadError::TimedOut)?
            .ok_or(ReadError::Gone)?;
        Ok(Watch::new(stopper(run_loop, thread)))
    }
}
