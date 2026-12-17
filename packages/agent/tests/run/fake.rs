use std::collections::{BTreeMap, VecDeque};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use anyhow::Result;
use dove_agent::Adapters;
use dove_agent::ports::{
    Abilities, ActError, AppError, Apps, CallId, Captured, Element, ElementId, ElementKind,
    Elements, Heard, Input as Keys, Layout, ListShown, Listening, Microphone, MicrophoneError,
    Model, ModelError, Outcome, Page, ReadError, Said, Screen, Scroll, Seen, Selection, Session,
    Shortcut, Shown, SoundFormat, Speech, SpeechError, Taken, Takeover, TakeoverError, Toward,
    Turn, Watch,
};
use dove_agent::run::{Driver, Engine, Event, Now, Trace};
use dove_contract::app::{Acts, AskWord, AskWords, FreeChoice, Permission, Rules};
use dove_contract::run::{Consequence, Instruction, Role, RunCommand, RunEvent, Target};
use dove_contract::value::{App, AppId, Around, KeyChord, Rect, ShortText, WindowId};

type Callback<T> = Option<Arc<dyn Fn(T) + Send + Sync>>;

/// The computer the fakes show. Every call that reads or acts is written to `log`.
#[derive(Default)]
pub struct World {
    /// The clock the driver asks; fakes move it to take time.
    pub now: Clock,
    pub prepare_ms: u64,
    /// The watched window keeps changing on its own while it loads.
    pub loading: bool,
    /// The person moves the mouse while the window is read.
    pub moved_while_reading: bool,
    /// Typed text does not land in the field.
    pub swallow: bool,
    /// The field capitalizes the first letter typed into it.
    pub capitalize: bool,
    /// The field takes each piece typed into it twice.
    pub doubled: bool,
    /// The app holding secure typing: a guard that starts says so at once, as the watcher does.
    pub secure_typing: Option<AppId>,
    /// The front app is read this many times before an opened app comes to the front.
    pub slow_open: usize,
    /// Typing fails with `Changed` once this many pieces went in.
    pub type_fails_after: Option<usize>,
    /// This piece, counted from 0, goes in and gets no answer.
    pub unanswered_piece: Option<usize>,
    pub pieces: usize,
    pub log: Vec<String>,
    pub installed: Vec<App>,
    pub found_later: Vec<App>,
    pub never: Vec<App>,
    pub front: Option<App>,
    pub opening: Option<App>,
    pub seen: Option<Seen>,
    /// The front app's menu commands.
    pub menus: Vec<Element>,
    pub focused: Option<Element>,
    /// What the focused field holds.
    pub typed: String,
    /// Pressing, typing or scrolling changes the watched app.
    pub changes: bool,
    pub type_error: Option<ActError>,
    pub prepare_error: Option<ReadError>,
    pub open_error: Option<AppError>,
    /// Reading the visible elements fails this one time, counting reads from 1.
    pub read_fails_at: Option<(usize, ReadError)>,
    /// A press brings this app to the front, as a link that opens another app would.
    pub front_after_press: Option<App>,
    /// As on a real computer, a new read of a window voids the ids its earlier read gave.
    pub live: Vec<(WindowId, ElementId)>,
    pub issued: u64,
    /// A press selects the shown item with this label, as a list or a tab bar does.
    pub selects: Option<String>,
    /// A scroll moves every shown element down by this many points, up when negative, and sends no
    /// notice of it, as a web page does.
    pub scrolled_by: i32,
    /// What the window shows after each turn of the wheel over a list, in order; past the last, a
    /// turn moves nothing, as at a list's end.
    pub pages: VecDeque<Vec<Element>>,
    /// A page turned shows only this long after the turn, as a list that scrolls smoothly.
    pub turn_ms: u64,
    /// The page turned, and from when it shows.
    pub turned: Option<(Instant, Vec<Element>)>,
    /// What each read shows while a turned list glides to its page, one frame a read, before it.
    pub glide: VecDeque<Vec<Element>>,
    /// A scroll takes this many elements off the top of what is shown, then adds these.
    pub scroll_hides: usize,
    pub scroll_shows: Vec<Element>,
    /// Reading where the shown elements are fails from this read on, counting from 1.
    pub looks_fail_from: Option<(usize, ReadError)>,
    pub looks: usize,
    /// Each look finds every shown element moved down by this many more points, up when negative, as
    /// a page still moving does.
    pub drift: i32,
    /// Each look finds the element with this label 5 pt further down, as a ticker does.
    pub ticker: Option<String>,
    /// Reads of the front app, the keyboard, a field's text, a selection or where elements are.
    pub asked: usize,
    /// The person takes over during this look at where the shown elements are, counting from 1.
    pub taken_at_look: Option<usize>,
    /// Each look at where the shown elements are takes this long.
    pub look_ms: u64,
    /// The window closes once something in it is pressed.
    pub closes_after_press: bool,
    /// A press gives the pressed item this label, as an app that marks an opened row.
    pub relabels: Option<String>,
    /// A press takes the pressed item away, as an app that redraws its list.
    pub drops: bool,
    /// Once words went in, the field can no longer be read, as a field the app replaces.
    pub vanishes: bool,
    /// What the window shows once its page is shown, as a page that is read only then.
    pub prepared_seen: Option<Seen>,
    /// The page is coming until this long after the first ask, or after the window shows if later.
    pub page_ms: u64,
    pub page_asked: Option<Instant>,
    /// The app shows no page at all.
    pub no_page: bool,
    /// An opened app shows no window for this long.
    pub window_ms: u64,
    pub window_at: Option<Instant>,
    /// Reading the focused field fails so.
    pub focused_error: Option<ReadError>,
    pub reads: usize,
    pub menus_error: Option<ReadError>,
    /// Starting takeover listening fails from this start on, counting from 1.
    pub guard_fails_at: Option<usize>,
    pub guards: usize,
    pub watcher: Callback<()>,
    pub taker: Callback<Taken>,
    /// Every hearer given out, in order, so a test can call one from an earlier recording.
    pub hearers: Vec<Arc<dyn Fn(Heard) + Send + Sync>>,
    /// Reaches the inbox while the window is read, as a person's stop or click would.
    pub during_read: Option<Event>,
    /// Listening cannot start, for this reason.
    pub speech_error: Option<SpeechError>,
    pub press_error: Option<ActError>,
    /// Focusing a field leaves the keyboard where it was.
    pub focus_elsewhere: bool,
    /// The field cannot be read the first time it is asked.
    pub unread_once: bool,
    pub inbox: Option<Sender<Event>>,
    /// What the model's session hears through; a test calls it to answer.
    pub said: Callback<Said>,
    /// Opening the model's session fails at once, for this reason.
    pub model_error: Option<ModelError>,
    /// The model hears sound, and the microphone's pieces reach it through this.
    pub hears: bool,
    pub captured: Callback<Captured>,
    pub microphone_error: Option<MicrophoneError>,
    /// The microphone still holds this piece when it is stopped, and hands it over then.
    pub held_at_stop: Option<Captured>,
}

/// The stand-in clock, which starts at the moment the world is made.
#[derive(Clone, Copy)]
pub struct Clock(pub Instant);

impl Default for Clock {
    fn default() -> Self {
        Self(Instant::now())
    }
}

#[derive(Clone)]
struct Fake(Arc<Mutex<World>>);

fn lock(world: &Mutex<World>) -> MutexGuard<'_, World> {
    world.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The window the menus' items belong to.
const MENUS: u32 = 900;

impl Fake {
    /// New ids for a read, voiding those an earlier read of the same window gave, as a real one does.
    /// The menus are a window of their own.
    fn issue(&self, mut seen: Seen, menus: bool) -> Seen {
        let mut world = self.world();
        if menus {
            for element in &mut seen.elements {
                element.window = WindowId::new(MENUS);
            }
        }
        let windows: Vec<WindowId> = seen.elements.iter().map(|element| element.window).collect();
        world.live.retain(|(window, _)| !windows.contains(window));
        for element in &mut seen.elements {
            world.issued += 1;
            element.id = ElementId::new(world.issued);
            world.live.push((element.window, element.id));
        }
        seen
    }

    fn world(&self) -> MutexGuard<'_, World> {
        lock(&self.0)
    }

    fn note(&self, line: String) {
        self.world().log.push(line);
    }

    /// A call whose deadline has already passed answers `TimedOut`, as a real app would.
    fn late(&self, by: Instant) -> bool {
        by <= self.world().now.0
    }

    /// An act takes a moment; then the watched app may change.
    fn changed(&self) {
        self.world().now.0 += Duration::from_millis(1);
        let watcher = {
            let world = self.world();
            world.changes.then(|| world.watcher.clone()).flatten()
        };
        if let Some(watcher) = watcher {
            watcher(());
        }
    }
}

impl Apps for Fake {
    fn installed(&self) -> Vec<App> {
        self.world().installed.clone()
    }
    fn look_again(&self, _by: Instant) -> Vec<App> {
        self.note("look again".to_owned());
        let world = self.world();
        world
            .installed
            .iter()
            .chain(&world.found_later)
            .cloned()
            .collect()
    }
    fn front(&self) -> Option<App> {
        let mut world = self.world();
        world.asked += 1;
        if world.slow_open > 0 {
            world.slow_open -= 1;
        } else if let Some(opened) = world.opening.take() {
            world.front = Some(opened);
        }
        world.front.clone()
    }
    fn untouchable(&self, app: &App) -> bool {
        self.world().never.iter().any(|never| never.id == app.id)
    }
    fn open(&self, app: &App) -> Result<(), AppError> {
        self.note(format!("open {}", app.id.as_str()));
        if let Some(error) = self.world().open_error {
            return Err(error);
        }
        let mut world = self.world();
        world.opening = Some(app.clone());
        world.window_at = Some(world.now.0 + Duration::from_millis(world.window_ms));
        Ok(())
    }
    fn search_web(&self, words: &str) -> Result<App, AppError> {
        self.note(format!("search {words}"));
        self.world().front.clone().ok_or(AppError::Refused)
    }
}

impl Elements for Fake {
    fn prepare(&self, app: &App, _by: Instant) -> Result<Page, ReadError> {
        self.note(format!("prepare {}", app.id.as_str()));
        let mut world = self.world();
        let took = Duration::from_millis(world.prepare_ms);
        world.now.0 += took;
        if let Some(error) = world.prepare_error {
            return Err(error);
        }
        if world.no_page {
            return Ok(Page::Nothing);
        }
        let now = world.now.0;
        let asked = *world.page_asked.get_or_insert(now);
        let building = world.window_at.map_or(asked, |at| at.max(asked));
        if now < building + Duration::from_millis(world.page_ms) {
            return Ok(Page::Coming);
        }
        if let Some(seen) = world.prepared_seen.take() {
            world.seen = Some(seen);
        }
        Ok(Page::Shown)
    }
    fn visible(&self, app: &App, by: Instant) -> Result<Seen, ReadError> {
        self.note(format!("visible {}", app.id.as_str()));
        if self.late(by) {
            return Err(ReadError::TimedOut);
        }
        {
            let mut world = self.world();
            world.reads += 1;
            if let Some((at, error)) = world.read_fails_at
                && at == world.reads
            {
                return Err(error);
            }
        }
        let (seen, taker) = {
            let mut world = self.world();
            glide(&mut world);
            if world.window_at.is_some_and(|at| world.now.0 < at) {
                return Ok(Seen {
                    elements: Vec::new(),
                    whole: true,
                    lists: Vec::new(),
                });
            }
            if let (Some(event), Some(inbox)) = (world.during_read.take(), world.inbox.as_ref()) {
                drop(inbox.send(event));
            }
            (
                world.seen.clone(),
                world
                    .moved_while_reading
                    .then(|| world.taker.clone())
                    .flatten(),
            )
        };
        if let Some(taker) = taker {
            taker(Taken::Person);
        }
        seen.map(|seen| self.issue(seen, false))
            .ok_or(ReadError::Gone)
    }
    fn shown(&self, app: &App, by: Instant) -> Result<Layout, ReadError> {
        self.note(format!("shown {}", app.id.as_str()));
        if self.late(by) {
            return Err(ReadError::TimedOut);
        }
        let taker = {
            let mut world = self.world();
            world.looks += 1;
            world.asked += 1;
            let drift = world.drift;
            let ticker = world.ticker.clone();
            if let Some(seen) = world.seen.as_mut() {
                for shown in &mut seen.elements {
                    shown.target.bounds.y_pt += drift;
                    if shown.target.label.is_some() && shown.target.label == ticker {
                        shown.target.bounds.y_pt += 5;
                    }
                }
            }
            if let Some((from, error)) = world.looks_fail_from
                && world.looks >= from
            {
                return Err(error);
            }
            if let (Some(event), Some(inbox)) = (world.during_read.take(), world.inbox.as_ref()) {
                drop(inbox.send(event));
            }
            let took = Duration::from_millis(world.look_ms);
            world.now.0 += took;
            (world.taken_at_look == Some(world.looks))
                .then(|| world.taker.clone())
                .flatten()
        };
        if let Some(taker) = taker {
            taker(Taken::Person);
        }
        let world = self.world();
        let elements = world.seen.as_ref().map_or(&[][..], |seen| &seen.elements);
        let window = elements.first().ok_or(ReadError::Gone)?.window;
        Ok(Layout {
            window,
            targets: elements.iter().map(|shown| shown.target.clone()).collect(),
        })
    }
    fn menus(&self, _app: &App, _by: Instant) -> Result<Seen, ReadError> {
        let (menus, error) = {
            let world = self.world();
            (world.menus.clone(), world.menus_error)
        };
        error.map_or_else(
            || {
                Ok(self.issue(
                    Seen {
                        elements: menus,
                        whole: true,
                        lists: Vec::new(),
                    },
                    true,
                ))
            },
            Err,
        )
    }
    fn focused(&self, _app: &App, by: Instant) -> Result<Option<Element>, ReadError> {
        self.note("focused".to_owned());
        self.world().asked += 1;
        if self.late(by) {
            return Err(ReadError::TimedOut);
        }
        let mut world = self.world();
        if let Some(error) = world.focused_error {
            return Err(error);
        }
        let focused = world.focused.clone();
        if let Some(field) = &focused {
            world.live.push((field.window, field.id));
        }
        Ok(focused)
    }
    fn scroll(
        &self,
        over: &Element,
        toward: Toward,
        points: u32,
        _by: Instant,
    ) -> Result<(), ActError> {
        if !self.world().live.contains(&(over.window, over.id)) {
            return Err(ActError::Gone);
        }
        self.note(format!(
            "wheel {} {toward:?} {points}",
            over.target.label.as_deref().unwrap_or("?")
        ));
        {
            let mut world = self.world();
            let shows = world.now.0 + Duration::from_millis(world.turn_ms);
            world.turned = world.pages.pop_front().map(|elements| (shows, elements));
        }
        self.changed();
        Ok(())
    }
    fn focus(&self, element: &Element, _by: Instant) -> Result<(), ActError> {
        if !self.world().live.contains(&(element.window, element.id)) {
            return Err(ActError::Gone);
        }
        self.note(format!(
            "focus {}",
            element.target.label.as_deref().unwrap_or("?")
        ));
        let mut world = self.world();
        if !world.focus_elsewhere {
            world.focused = Some(element.clone());
        }
        Ok(())
    }
    fn press(&self, element: &Element, _by: Instant) -> Result<(), ActError> {
        if !self.world().live.contains(&(element.window, element.id)) {
            return Err(ActError::Gone);
        }
        let shifted = shifted(&self.world(), element);
        if let Some(how) = shifted {
            self.note(format!(
                "{how} {}",
                element.target.label.as_deref().unwrap_or("?")
            ));
            return Err(ActError::Changed);
        }
        self.note(format!(
            "press {}",
            element.target.label.as_deref().unwrap_or("?")
        ));
        if let Some(error) = self.world().press_error {
            return Err(error);
        }
        let moved = self.world().front_after_press.take();
        if let Some(app) = moved {
            self.world().front = Some(app);
        }
        {
            let mut world = self.world();
            let picked = world.selects.take();
            if let (Some(picked), Some(seen)) = (picked, world.seen.as_mut()) {
                for shown in &mut seen.elements {
                    if shown.target.label.as_ref() == Some(&picked) {
                        shown.selected = Some(true);
                    }
                }
            }
            if world.closes_after_press {
                world.seen = None;
                world.live.clear();
            }
            redraw(&mut world, element);
        }
        self.changed();
        Ok(())
    }
    fn selected(&self, element: &Element, _by: Instant) -> Result<Selection, ReadError> {
        self.world().asked += 1;
        self.note(format!(
            "selected {}",
            element.target.label.as_deref().unwrap_or("?")
        ));
        let world = self.world();
        if !world.live.contains(&(element.window, element.id)) {
            return Ok(Selection::Gone);
        }
        let shown = world.seen.as_ref().and_then(|seen| {
            seen.elements
                .iter()
                .find(|shown| shown.target.label == element.target.label)
        });
        Ok(match shown.map(|shown| shown.selected) {
            None => Selection::Changed,
            Some(Some(true)) => Selection::Selected,
            Some(Some(false)) => Selection::NotSelected,
            Some(None) => Selection::Silent,
        })
    }
    fn text(&self, element: &Element, _by: Instant) -> Result<Option<String>, ReadError> {
        let mut world = self.world();
        world.asked += 1;
        if world.unread_once {
            world.unread_once = false;
            return Ok(None);
        }
        if world.vanishes && world.pieces > 0 {
            return Err(ReadError::Gone);
        }
        if element.kind == ElementKind::Password {
            return Ok(Some("•".repeat(world.typed.chars().count())));
        }
        Ok(Some(world.typed.clone()))
    }
    fn watch(
        &self,
        app: &App,
        changed: Box<dyn Fn() + Send + Sync>,
        _by: Instant,
    ) -> Result<Watch, ReadError> {
        self.note(format!("watch {}", app.id.as_str()));
        let changed: Arc<dyn Fn() + Send + Sync> = Arc::from(changed);
        if self.world().loading {
            changed();
            changed();
        }
        self.world().watcher = Some(Arc::new(move |()| changed()));
        Ok(Watch::new(|| {}))
    }
}

impl Keys for Fake {
    fn type_text(&self, into: &Element, words: &str) -> Result<(), ActError> {
        let error = {
            let mut world = self.world();
            let failed = world
                .type_fails_after
                .is_some_and(|after| world.pieces >= after);
            world.pieces += 1;
            let moved = world.focused.as_ref().map(|focused| focused.id) != Some(into.id);
            world
                .type_error
                .or(failed.then_some(ActError::Changed))
                .or(moved.then_some(ActError::Changed))
        };
        if let Some(error) = error {
            return Err(error);
        }
        self.note(format!("type {words}"));
        let mut world = self.world();
        if !world.swallow {
            let first = world.capitalize && world.typed.is_empty();
            let landed: String = words
                .chars()
                .enumerate()
                .map(|(at, c)| {
                    if first && at == 0 {
                        c.to_ascii_uppercase()
                    } else {
                        c
                    }
                })
                .collect();
            world.typed.push_str(&landed);
            if world.doubled {
                world.typed.push_str(&landed);
            }
        }
        if world.unanswered_piece == Some(world.pieces - 1) {
            return Err(ActError::Unanswered);
        }
        Ok(())
    }
    fn keys(&self, _to: &App, chord: &KeyChord) -> Result<(), ActError> {
        self.note(format!("keys {:?}", chord.key));
        self.changed();
        Ok(())
    }
    fn shortcut(&self, _to: &App, which: Shortcut) -> Result<(), ActError> {
        self.note(format!("shortcut {which:?}"));
        self.changed();
        Ok(())
    }
    fn scroll(&self, _to: &App, way: Scroll) -> Result<(), ActError> {
        self.note(format!("scroll {way:?}"));
        {
            let mut world = self.world();
            let by = world.scrolled_by;
            let hides = world.scroll_hides;
            let shows = std::mem::take(&mut world.scroll_shows);
            if let Some(seen) = world.seen.as_mut() {
                for shown in &mut seen.elements {
                    shown.target.bounds.y_pt += by;
                }
                seen.elements.drain(..hides.min(seen.elements.len()));
                seen.elements.extend(shows);
            }
        }
        self.changed();
        Ok(())
    }
    fn release_all(&self) {
        self.note("release keys".to_owned());
    }
}

impl Speech for Fake {
    fn start(
        &mut self,
        _likely: &[String],
        hear: Box<dyn Fn(Heard) + Send + Sync>,
    ) -> Result<(), SpeechError> {
        let mut world = self.world();
        if let Some(error) = world.speech_error {
            return Err(error);
        }
        world.hearers.push(Arc::from(hear));
        Ok(())
    }
    fn finish(&mut self) {}
    fn cancel(&mut self) {
        self.note("cancel speech".to_owned());
    }
}

impl Takeover for Fake {
    fn start(
        &mut self,
        taken: Box<dyn Fn(Taken) + Send + Sync>,
    ) -> Result<Listening, TakeoverError> {
        let mut world = self.world();
        world.guards += 1;
        if world
            .guard_fails_at
            .is_some_and(|from| world.guards >= from)
        {
            return Err(TakeoverError::NotAllowed(Permission::Accessibility));
        }
        world.log.push("guard".to_owned());
        let taken: Arc<dyn Fn(Taken) + Send + Sync> = Arc::from(taken);
        world.taker = Some(Arc::clone(&taken));
        let holder = world.secure_typing.clone();
        drop(world);
        if let Some(holder) = holder {
            taken(Taken::SecureTyping(Some(holder)));
        }
        let fake = self.clone();
        Ok(Listening::new(move || {
            let mut world = fake.world();
            world.taker = None;
            world.log.push("unguard".to_owned());
        }))
    }
}

impl Model for Fake {
    fn abilities(&self) -> Abilities {
        Abilities {
            sound: lock(&self.0)
                .hears
                .then_some(SoundFormat { rate_hz: 16_000 }),
            pictures: None,
            corrected_mid_answer: false,
            keeps_history: true,
            connection_lasts: None,
            kept_for: None,
        }
    }

    fn open(&self, hear: Box<dyn Fn(Said) + Send + Sync>) -> Result<Box<dyn Session>, ModelError> {
        let mut world = lock(&self.0);
        world.log.push("model open".to_owned());
        if let Some(error) = world.model_error {
            return Err(error);
        }
        world.said = Some(Arc::from(hear));
        Ok(Box::new(Thought(self.clone())))
    }
}

impl Microphone for Fake {
    fn start(
        &mut self,
        _format: SoundFormat,
        hear: Box<dyn Fn(Captured) + Send + Sync>,
    ) -> Result<(), MicrophoneError> {
        let mut world = lock(&self.0);
        world.log.push("microphone start".to_owned());
        if let Some(error) = world.microphone_error {
            return Err(error);
        }
        world.captured = Some(Arc::from(hear));
        Ok(())
    }

    fn stop(&mut self) {
        let (held, hear) = {
            let mut world = lock(&self.0);
            world.log.push("microphone stop".to_owned());
            (world.held_at_stop.take(), world.captured.clone())
        };
        if let (Some(held), Some(hear)) = (held, hear) {
            hear(held);
        }
    }
}

/// The model's open session; its closing is written to the log.
struct Thought(Fake);

impl Thought {
    fn log(&self, line: String) {
        lock(&(self.0).0).log.push(line);
    }
}

impl Session for Thought {
    fn send(&mut self, turn: Turn) -> Result<(), ModelError> {
        let line = match turn {
            Turn::Words {
                words,
                front,
                elements,
                lists,
                whole,
                cut,
            } => {
                self.log(format!(
                    "model cut window {} menus {}",
                    cut.window, cut.menus
                ));
                let front = front.map_or_else(String::new, |app| app.id.as_str().to_owned());
                let part = if whole { "" } else { " [part]" };
                format!(
                    "model words {} in {front}: {}{part}",
                    words.as_str(),
                    shown(&elements, &lists)
                )
            }
            Turn::Screen { elements, .. } => format!("model screen of {}", elements.len()),
            Turn::SpeechStarts => "model speech starts".to_owned(),
            Turn::Sound(bytes) => format!("model sound {}", bytes.len()),
            Turn::Pause => "model pause".to_owned(),
            Turn::SpeechEnds(_) => "model speech ends".to_owned(),
            Turn::Picture(_) => "model picture".to_owned(),
        };
        self.log(line);
        Ok(())
    }

    fn settle(
        &mut self,
        call: CallId,
        outcome: Outcome,
        screen: Option<Screen>,
    ) -> Result<(), ModelError> {
        let screen = screen.map_or_else(String::new, |screen| {
            format!(" with screen of {}", screen.elements.len())
        });
        self.log(format!("settle {} {outcome:?}{screen}", call.as_str()));
        Ok(())
    }

    fn cancel(&mut self) {
        self.log("model cancel".to_owned());
    }
}

impl Drop for Thought {
    fn drop(&mut self) {
        self.log("model closed".to_owned());
    }
}

/// The numbered list as the model gets it, with its lists after it.
/// Each engine timings line goes to the log, as the shell writes it.
fn traced(world: Arc<Mutex<World>>) -> Box<dyn Fn(Trace) + Send> {
    Box::new(move |trace| {
        let line = match trace {
            Trace::Page(pages) => format!("trace find page={pages}"),
            Trace::Rest(rested) => {
                format!("trace find rested={}", if rested { "yes" } else { "no" })
            }
        };
        lock(&world).log.push(line);
    })
}

/// A turned list shows its next glide frame, or else its page once that is due.
fn glide(world: &mut World) {
    let frame = world
        .turned
        .is_some()
        .then(|| world.glide.pop_front())
        .flatten();
    if let (Some(elements), Some(seen)) = (frame, world.seen.as_mut()) {
        seen.elements = elements;
    } else if world
        .turned
        .as_ref()
        .is_some_and(|(at, _)| *at <= world.now.0)
        && let (Some((_, elements)), Some(seen)) = (world.turned.take(), world.seen.as_mut())
    {
        seen.elements = elements;
    }
}

/// A press lands elsewhere while its list still glides, or once its element shows only in
/// other places.
fn shifted(world: &World, element: &Element) -> Option<&'static str> {
    if world.turned.is_some() {
        return Some("gliding");
    }
    // shortcut: matched by label, not role; upgrade when a test shows one label in two roles.
    let moved = world.seen.as_ref().is_some_and(|seen| {
        let same: Vec<&Element> = seen
            .elements
            .iter()
            .filter(|shown| shown.target.label == element.target.label)
            .collect();
        !same.is_empty()
            && same
                .iter()
                .all(|shown| shown.target.bounds != element.target.bounds)
    });
    moved.then_some("moved")
}

fn shown(elements: &[Shown], lists: &[ListShown]) -> String {
    let listed: Vec<String> = elements
        .iter()
        .map(|shown| {
            let label = shown.label.as_ref().map_or("", |label| label.as_str());
            let place = shown.place.map_or_else(String::new, |place| {
                format!(" @{}.{}", place.list, place.item)
            });
            format!("{} {label}{place}", shown.number)
        })
        .collect();
    let lists: Vec<String> = lists
        .iter()
        .map(|list| {
            let name = list.name.as_ref().map_or("-", |name| name.as_str());
            format!("{} {name} {}", list.list, list.items)
        })
        .collect();
    let lists = if lists.is_empty() {
        String::new()
    } else {
        format!(" [lists {}]", lists.join(", "))
    };
    format!("{}{lists}", listed.join(", "))
}

/// What a press does to the pressed item itself: a new label, or the item taken away.
fn redraw(world: &mut World, pressed: &Element) {
    let relabel = world.relabels.take();
    if let (Some(label), Some(seen)) = (relabel, world.seen.as_mut()) {
        for shown in &mut seen.elements {
            if shown.target.label == pressed.target.label {
                shown.target.label = Some(label.clone());
            }
        }
    }
    if world.drops {
        world
            .live
            .retain(|&live| live != (pressed.window, pressed.id));
    }
}

/// An event as text for a test to search: its debug form, which keeps the screen's text out, then
/// its wire form, which carries that text.
pub fn as_text(event: &RunEvent) -> String {
    format!(
        "{event:?} {}",
        serde_json::to_string(event).unwrap_or_default()
    )
}

pub fn app(id: &str, name: &str) -> Result<App> {
    Ok(App {
        id: id.to_owned().try_into()?,
        name: name.to_owned().try_into()?,
    })
}

pub fn element(id: u64, role: Role, label: &str) -> Element {
    Element {
        id: ElementId::new(id),
        target: Target {
            role,
            label: Some(label.to_owned()),
            bounds: Rect {
                x_pt: 0,
                y_pt: 0,
                width_pt: 10,
                height_pt: 10,
            },
        },
        around: neighbours(&["Name", "Date"]),
        window: WindowId::new(1),
        kind: ElementKind::Plain,
        secure: false,
        pressable: true,
        place: None,
        selected: None,
    }
}

fn neighbours(labels: &[&str]) -> Around {
    let labels: Option<Vec<_>> = labels
        .iter()
        .map(|label| ShortText::try_from((*label).to_owned()).ok())
        .collect();
    labels
        .and_then(|labels| Around::try_from(labels).ok())
        .unwrap_or_else(Around::none)
}

/// The ask words the runs here press, as the settings list them.
fn asks(words: &[(&str, Consequence)]) -> Result<AskWords> {
    let words = words
        .iter()
        .map(|(words, risk)| {
            Ok(AskWord {
                words: ShortText::try_from((*words).to_owned())?,
                risk: *risk,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    let language = ShortText::try_from("en".to_owned())?;
    Ok(AskWords::try_from(BTreeMap::from([(language, words)]))?)
}

pub fn rules() -> Result<Rules> {
    Ok(Rules {
        excluded_apps: Vec::new(),
        newline_apps: Vec::new(),
        private_menus: Vec::new(),
        ask_before_typing: Vec::new(),
        ask_words: asks(&[
            ("send", Consequence::Send),
            ("reply", Consequence::Send),
            ("delete", Consequence::Delete),
            ("close", Consequence::Leave),
        ])?,
        acts: Acts {
            read_and_scroll: FreeChoice::Allow,
            links_tabs_menus: FreeChoice::Allow,
            safe_shortcuts: FreeChoice::Allow,
            send: FreeChoice::Ask,
            delete: FreeChoice::Ask,
            pay: FreeChoice::Ask,
            install_or_terminal: FreeChoice::Ask,
            other_shortcuts: FreeChoice::Ask,
            unreadable_button: FreeChoice::Ask,
        },
    })
}

/// The engine and driver with fakes, a clock the test moves, and every event heard.
pub struct Rig {
    engine: Engine,
    driver: Driver,
    inputs: Receiver<Event>,
    world: Arc<Mutex<World>>,
    events: Arc<Mutex<Vec<RunEvent>>>,
}

impl Rig {
    pub fn new(world: World, rules: Rules) -> Self {
        Self::built(world, rules, None)
    }

    /// With a model whose answers the test gives through `said`.
    pub fn thinking(world: World, rules: Rules) -> Self {
        Self::built(world, rules, Some(None))
    }

    /// With this model, which answers on its own.
    pub fn answered_by(world: World, rules: Rules, model: Box<dyn Model>) -> Self {
        Self::built(world, rules, Some(Some(model)))
    }

    fn built(world: World, rules: Rules, model: Option<Option<Box<dyn Model>>>) -> Self {
        let thinks = model.is_some();
        let world = Arc::new(Mutex::new(world));
        let fake = Fake(Arc::clone(&world));
        let model = model.map(|model| model.unwrap_or_else(|| Box::new(fake.clone())));
        let adapters = Adapters {
            speech: Box::new(fake.clone()),
            apps: Box::new(fake.clone()),
            elements: Box::new(fake.clone()),
            input: Box::new(fake.clone()),
            takeover: Box::new(fake.clone()),
            model,
            microphone: thinks.then(|| Box::new(fake) as Box<dyn Microphone>),
            trace: traced(Arc::clone(&world)),
        };
        let events = Arc::new(Mutex::new(Vec::new()));
        let heard = Arc::clone(&events);
        let hear = Box::new(move |event| {
            heard
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(event)
        });
        let (inbox, inputs) = mpsc::channel();
        lock(&world).inbox = Some(inbox.clone());
        let clocked = Arc::clone(&world);
        let clock = Arc::new(move || Now {
            at: lock(&clocked).now.0,
            unix_s: 1_800_000_000,
        });
        let driver = Driver::new(adapters, hear, inbox, clock);
        Self {
            engine: Engine::new(rules, 7),
            driver,
            inputs,
            world,
            events,
        }
    }

    pub fn world(&self) -> MutexGuard<'_, World> {
        lock(&self.world)
    }

    /// Handles one event, then as the agent's loop does: the inbox first, then a tick whenever one is due.
    pub fn feed(&mut self, event: Event) {
        self.driver.handle(&mut self.engine, event);
        self.settle();
    }

    fn settle(&mut self) {
        for _ in 0..10_000 {
            self.drain();
            match self.engine.next_wake() {
                Some(wake) if wake <= self.world().now.0 => {
                    self.driver.handle(&mut self.engine, Event::Tick)
                }
                Some(_) | None => break,
            }
        }
    }

    /// One tick, with no more after it.
    pub fn tick(&mut self) {
        self.driver.handle(&mut self.engine, Event::Tick);
        self.drain();
    }

    /// A typed request that stops before the first due tick, so a test can act in between.
    pub fn start(&mut self, words: &str) -> Result<()> {
        let instruction = Instruction::try_from(words.to_owned())?;
        self.driver.handle(
            &mut self.engine,
            Event::Command(RunCommand::Start { instruction }),
        );
        self.drain();
        Ok(())
    }

    fn drain(&mut self) {
        while let Ok(queued) = self.inputs.try_recv() {
            self.driver.handle(&mut self.engine, queued);
        }
    }

    pub fn command(&mut self, command: RunCommand) {
        self.feed(Event::Command(command));
    }

    pub fn typed(&mut self, words: &str) -> Result<()> {
        self.command(RunCommand::Start {
            instruction: Instruction::try_from(words.to_owned())?,
        });
        Ok(())
    }

    /// The key is held, `partial` is heard, the key is let go, then `words` come as final.
    pub fn say(&mut self, partial: &str, words: &str) {
        self.command(RunCommand::Speak {});
        self.hear(Heard::Partial(partial.to_owned()));
        self.command(RunCommand::EndSpeech { keep: true });
        self.hear(Heard::Final(words.to_owned()));
    }

    /// Words from the latest recording.
    pub fn hear(&mut self, heard: Heard) {
        let count = self.world().hearers.len();
        self.hear_from(count.saturating_sub(1), heard);
    }

    /// Words from the recording started `index`-th, counting from 0.
    pub fn hear_from(&mut self, index: usize, heard: Heard) {
        let hearer = self.world().hearers.get(index).cloned();
        if let Some(hearer) = hearer {
            hearer(heard);
        }
        self.settle();
    }

    /// The model says this, then the agent goes on as its loop would.
    pub fn said(&mut self, said: Said) {
        let hear = self.world().said.clone();
        if let Some(hear) = hear {
            hear(said);
        }
        self.settle();
    }

    /// A piece of sound, or a failure, from the microphone.
    pub fn captured(&mut self, captured: Captured) {
        let hear = self.world().captured.clone();
        if let Some(hear) = hear {
            hear(captured);
        }
        self.settle();
    }

    /// The watched app changes on its own.
    pub fn change(&mut self) {
        let watcher = self.world().watcher.clone();
        if let Some(watcher) = watcher {
            watcher(());
        }
        self.settle();
    }

    /// Whether the engine asks to be woken only later than now, or never.
    pub fn wakes_later(&self) -> bool {
        let now = self.world().now.0;
        self.engine.next_wake().is_none_or(|wake| wake > now)
    }

    pub fn take_over(&mut self) {
        self.taken(Taken::Person);
    }

    pub fn taken(&mut self, taken: Taken) {
        let taker = self.world().taker.clone();
        if let Some(taker) = taker {
            taker(taken);
        }
        self.settle();
    }

    /// Moves the clock on, ticking at each wake time on the way.
    pub fn wait(&mut self, ms: u64) {
        let end = self.world().now.0 + Duration::from_millis(ms);
        for _ in 0..10_000 {
            match self.engine.next_wake() {
                Some(wake) if wake <= end => {
                    {
                        let mut world = self.world();
                        world.now.0 = world.now.0.max(wake);
                    }
                    self.feed(Event::Tick);
                }
                Some(_) | None => break,
            }
        }
        let mut world = self.world();
        world.now.0 = world.now.0.max(end);
    }

    /// What the engine keeps of the steps it tried.
    pub fn kept(&self) -> String {
        dove_agent::testing::kept(&self.engine)
    }

    pub fn log(&self) -> Vec<String> {
        self.world().log.clone()
    }

    pub fn events(&self) -> Vec<RunEvent> {
        self.events
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Each event's name.
    pub fn kinds(&self) -> Vec<String> {
        self.events()
            .iter()
            .map(|event| {
                format!("{event:?}")
                    .split([' ', '{', '('])
                    .next()
                    .unwrap_or_default()
                    .to_owned()
            })
            .collect()
    }
}
