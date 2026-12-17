use std::collections::{BTreeSet, HashMap};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use axuielement::{AXObserver, AXObserverEvent, AXUIElement};
use core_foundation::base::TCFType;
use core_foundation::runloop::CFRunLoop;
use core_foundation::string::CFString;
use dove_eyes::desktop::{Changes, Running, WatchFailed};
use objc2::rc::autoreleasepool;
use objc2_app_kit::{NSApplicationActivationPolicy, NSWorkspace};

use crate::elements::read;
use crate::takeover::stopper;

/// Told on the application, which tells them for every window and element in it.
pub(crate) const APP_CHANGES: [&str; 25] = [
    "AXFocusedWindowChanged",
    "AXMainWindowChanged",
    "AXWindowCreated",
    "AXUIElementDestroyed",
    "AXWindowMoved",
    "AXWindowResized",
    "AXWindowMiniaturized",
    "AXWindowDeminiaturized",
    "AXTitleChanged",
    "AXApplicationActivated",
    "AXApplicationDeactivated",
    "AXApplicationHidden",
    "AXApplicationShown",
    "AXFocusedUIElementChanged",
    "AXValueChanged",
    "AXSelectedTextChanged",
    "AXLayoutChanged",
    "AXCreated",
    "AXRowCountChanged",
    "AXSelectedChildrenChanged",
    "AXSelectedRowsChanged",
    "AXMenuOpened",
    "AXMenuClosed",
    "AXSheetCreated",
    "AXElementBusyChanged",
];

/// Told reliably only on the window itself.
pub(crate) const WINDOW_CHANGES: [&str; 5] = [
    "AXUIElementDestroyed",
    "AXWindowMoved",
    "AXWindowResized",
    "AXMoved",
    "AXResized",
];

const NEW_WINDOW: &str = "AXWindowCreated";
/// How long the run loop waits before commands are looked at again.
const TURN: Duration = Duration::from_millis(250);
/// How often the running apps are listed, to watch those launched and forget those quit.
const POLL: Duration = Duration::from_secs(1);
/// Times an app that refuses to be watched, as one still starting, is tried before it is left.
const MOST_TRIES: u8 = 3;
/// Windows registered on one app before its watch starts over, since a closed window's
/// registration cannot always be taken back.
const MOST_WINDOWS: usize = 512;
const START_WAIT: Duration = Duration::from_secs(1);

/// What the watching thread is told between turns of its run loop. Apps launched and quit are
/// found by the thread itself.
enum Command {
    /// A window the app opened, to register on it.
    Window(i32, AXUIElement),
    Stop,
}

/// Starts the one thread that watches every app.
pub(crate) fn start(changes: Changes) -> Result<Running, WatchFailed> {
    if !axuielement::is_process_trusted() {
        return Err(WatchFailed::NotAllowed);
    }
    let (commands, received) = mpsc::channel();
    let (started, run_loop) = mpsc::sync_channel(1);
    let own = i32::try_from(std::process::id()).ok();
    let sender = commands.clone();
    let thread: JoinHandle<()> = std::thread::Builder::new()
        .name("dove-desktop-watch".to_owned())
        .spawn(move || {
            if started.send(CFRunLoop::get_current()).is_ok() {
                Watcher::new(changes, sender, own).run(&received);
            }
        })
        .map_err(|_| WatchFailed::Refused)?;
    let run_loop = run_loop.recv_timeout(START_WAIT).map_err(|_| {
        // A thread that never started has nothing to stop, and then nobody receives this.
        drop(commands.send(Command::Stop));
        WatchFailed::Refused
    })?;
    let stop = stopper(run_loop, thread);
    Ok(Running::new(move || {
        // The watcher only leaves on this; one already gone needs nothing more.
        drop(commands.send(Command::Stop));
        stop();
    }))
}

struct Watched {
    observer: AXObserver,
    windows: usize,
}

struct Watcher {
    changes: Changes,
    commands: Sender<Command>,
    own: Option<i32>,
    watched: HashMap<i32, Watched>,
    tries: HashMap<i32, u8>,
}

impl Watcher {
    fn new(changes: Changes, commands: Sender<Command>, own: Option<i32>) -> Self {
        Self {
            changes,
            commands,
            own,
            watched: HashMap::new(),
            tries: HashMap::new(),
        }
    }

    fn run(mut self, received: &Receiver<Command>) {
        let mode = CFString::from_static_string("kCFRunLoopDefaultMode");
        let mut polled: Option<Instant> = None;
        loop {
            if polled.is_none_or(|at| at.elapsed() >= POLL) {
                self.poll();
                polled = Some(Instant::now());
            }
            CFRunLoop::run_in_mode(mode.as_concrete_TypeRef(), TURN, true);
            while let Ok(command) = received.try_recv() {
                if !self.apply(command) {
                    return self.forget_all();
                }
            }
        }
    }

    /// False once told to stop.
    fn apply(&mut self, command: Command) -> bool {
        match command {
            Command::Window(pid, window) => {
                self.window(pid, &window);
                true
            }
            Command::Stop => false,
        }
    }

    fn poll(&mut self) {
        let watched: BTreeSet<i32> = self.watched.keys().copied().collect();
        let running = autoreleasepool(|_| running());
        let (watch, forget) = plan(&running, &watched, &self.tries, self.own);
        self.tries.retain(|pid, _| !forget.contains(pid));
        for pid in forget {
            self.forget(pid);
        }
        for pid in watch {
            self.watch(pid);
        }
    }

    fn watch(&mut self, pid: i32) {
        if self.watched.contains_key(&pid) {
            return;
        }
        match observe(pid, &self.changes, &self.commands) {
            Some(watched) => {
                self.tries.remove(&pid);
                self.watched.insert(pid, watched);
                self.changes.tell();
            }
            None => {
                let tried = self.tries.entry(pid).or_default();
                *tried = tried.saturating_add(1);
            }
        }
    }

    fn forget(&mut self, pid: i32) {
        if let Some(watched) = self.watched.remove(&pid) {
            watched.observer.unschedule_from_run_loop();
            self.changes.tell();
        }
    }

    fn forget_all(&mut self) {
        for (_, watched) in self.watched.drain() {
            watched.observer.unschedule_from_run_loop();
        }
    }

    fn window(&mut self, pid: i32, window: &AXUIElement) {
        let full = self
            .watched
            .get_mut(&pid)
            .is_some_and(|watched| watched.add_window(window) >= MOST_WINDOWS);
        if full {
            self.forget(pid);
            self.watch(pid);
        }
    }
}

impl Watched {
    /// Registers the window's own changes; gives how many windows are registered now.
    fn add_window(&mut self, window: &AXUIElement) -> usize {
        if window.set_timeout(TURN.as_secs_f32()).is_err() {
            return self.windows;
        }
        let added = WINDOW_CHANGES
            .iter()
            .filter(|change| self.observer.add_notification(window, change).is_ok())
            .count();
        if added > 0 {
            self.windows = self.windows.saturating_add(1);
        }
        self.windows
    }
}

/// An observer of every change in the app `pid`, on this thread's run loop, with each of its open
/// windows registered; `None` when the app takes none of them.
fn observe(pid: i32, changes: &Changes, commands: &Sender<Command>) -> Option<Watched> {
    let app = AXUIElement::from_pid(pid)?;
    app.set_timeout(TURN.as_secs_f32()).ok()?;
    let (changes, commands) = (changes.clone(), commands.clone());
    let mut observer = AXObserver::new(pid, move |event: &AXObserverEvent| {
        changes.tell();
        if event.notification == NEW_WINDOW {
            // The watcher is gone only while watching stops, when a new window no longer matters.
            drop(commands.send(Command::Window(pid, event.element.clone())));
        }
    })
    .ok()?;
    let added = APP_CHANGES
        .iter()
        .filter(|change| observer.add_notification(&app, change).is_ok())
        .count();
    if added == 0 {
        return None;
    }
    observer.schedule_on_current_run_loop();
    let mut watched = Watched {
        observer,
        windows: 0,
    };
    let by = Instant::now() + TURN;
    for window in read::elements(&app, "AXWindows", by).unwrap_or_default() {
        watched.add_window(&window);
    }
    Some(watched)
}

/// The processes of running apps that can show windows.
fn running() -> BTreeSet<i32> {
    NSWorkspace::sharedWorkspace()
        .runningApplications()
        .iter()
        .filter(|app| {
            !app.isTerminated()
                && app.activationPolicy() != NSApplicationActivationPolicy::Prohibited
        })
        .map(|app| app.processIdentifier())
        .filter(|pid| *pid > 0)
        .collect()
}

/// Which apps to start watching, those running and not watched, ours left out, until one has
/// refused too often; and which to forget, those watched that quit.
pub(crate) fn plan(
    running: &BTreeSet<i32>,
    watched: &BTreeSet<i32>,
    tries: &HashMap<i32, u8>,
    own: Option<i32>,
) -> (Vec<i32>, Vec<i32>) {
    let watch = running
        .difference(watched)
        .copied()
        .filter(|pid| Some(*pid) != own)
        .filter(|pid| tries.get(pid).is_none_or(|tried| *tried < MOST_TRIES))
        .collect();
    let gone = watched
        .difference(running)
        .chain(tries.keys().filter(|pid| !running.contains(pid)))
        .copied()
        .collect();
    (watch, gone)
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeSet, HashMap};

    use crate::desktop::watch::{APP_CHANGES, MOST_TRIES, WINDOW_CHANGES, plan};

    #[test]
    fn every_window_and_tree_change_is_asked_of_the_app() {
        for change in [
            "AXFocusedWindowChanged",
            "AXWindowCreated",
            "AXTitleChanged",
            "AXApplicationActivated",
            "AXFocusedUIElementChanged",
            "AXValueChanged",
            "AXLayoutChanged",
            "AXSelectedRowsChanged",
            "AXMenuOpened",
            "AXSheetCreated",
        ] {
            assert!(APP_CHANGES.contains(&change), "{change}");
        }
        let distinct: BTreeSet<&str> = APP_CHANGES.into_iter().collect();
        assert_eq!(distinct.len(), APP_CHANGES.len());
    }

    #[test]
    fn each_window_is_asked_when_it_closes_moves_or_resizes() {
        for change in ["AXUIElementDestroyed", "AXWindowMoved", "AXWindowResized"] {
            assert!(WINDOW_CHANGES.contains(&change), "{change}");
        }
    }

    #[test]
    fn launched_apps_are_watched_and_quit_ones_forgotten_never_ours() {
        let running = BTreeSet::from([1, 2, 3, 9]);
        let watched = BTreeSet::from([2, 4]);
        let (watch, forget) = plan(&running, &watched, &HashMap::new(), Some(9));
        assert_eq!(watch, [1, 3]);
        assert_eq!(forget, [4]);
    }

    #[test]
    fn an_app_that_keeps_refusing_is_left_until_it_quits() {
        let running = BTreeSet::from([1, 2]);
        let tries = HashMap::from([(1, MOST_TRIES), (2, 1), (5, MOST_TRIES)]);
        let (watch, forget) = plan(&running, &BTreeSet::new(), &tries, None);
        assert_eq!(watch, [2]);
        assert_eq!(forget, [5]);
    }
}
