use std::fmt;
use std::sync::Arc;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use dove_contract::run::RunEvent;
use dove_contract::value::App;

use crate::Adapters;
use crate::ports::{
    ActError, AppError, Captured, Element, Heard, Listening, ReadError, Said, Taken, Toward, Watch,
};
use crate::run::engine::{Effect, Engine, Input, Now, Outcome, Talking, Trace};
use crate::run::talk::Talk;
use dove_contract::run::RunCommand;

/// How long one call to another app may take.
const CALL_LIMIT: Duration = Duration::from_secs(2);

/// Tells the time; asked before each step and each call, so a slow call leaves the next one its own time.
pub type Clock = Arc<dyn Fn() -> Now + Send + Sync>;

/// What reaches the agent's inbox. A callback carries the number of the recording, guard or watch
/// that sent it, so one from an earlier start is dropped.
pub enum Event {
    Command(RunCommand),
    Heard {
        recording: u64,
        heard: Heard,
    },
    Taken {
        guard: u64,
        taken: Taken,
    },
    Changed {
        watch: u64,
        at: Instant,
    },
    Said {
        session: u64,
        said: Said,
    },
    Captured {
        session: u64,
        captured: Captured,
    },
    /// Sent after the microphone stopped: every piece it held is before this.
    HeardAll {
        session: u64,
    },
    /// The engine's wake time has come.
    Tick,
}

impl fmt::Debug for Event {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Command(_) => "Command",
            Self::Heard { .. } => "Heard",
            Self::Taken { .. } => "Taken",
            Self::Changed { .. } => "Changed",
            Self::Said { .. } => "Said",
            Self::Captured { .. } => "Captured",
            Self::HeardAll { .. } => "HeardAll",
            Self::Tick => "Tick",
        })
    }
}

/// Performs the engine's effects on the ports. Port callbacks come back through `inbox`.
pub struct Driver {
    adapters: Adapters,
    hear: Box<dyn Fn(RunEvent) + Send>,
    inbox: Sender<Event>,
    clock: Clock,
    /// The number of the last start of each; `None` once it was stopped.
    started: u64,
    recording: Option<u64>,
    guarding: Option<u64>,
    watching: Option<u64>,
    talk: Talk,
    /// When the last act was sent: a change heard before it is not its proof.
    acted_at: Option<Instant>,
    guard: Option<Listening>,
    watch: Option<Watch>,
    front: Option<App>,
}

impl fmt::Debug for Driver {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Driver")
            .field("guarding", &self.guard.is_some())
            .field("watching", &self.watch.is_some())
            .finish_non_exhaustive()
    }
}

impl Driver {
    pub fn new(
        adapters: Adapters,
        hear: Box<dyn Fn(RunEvent) + Send>,
        inbox: Sender<Event>,
        clock: Clock,
    ) -> Self {
        let mut adapters = adapters;
        let talk = Talk::new(
            adapters.model.take(),
            adapters.microphone.take(),
            inbox.clone(),
        );
        Self {
            talk,
            adapters,
            hear,
            inbox,
            clock,
            started: 0,
            recording: None,
            guarding: None,
            watching: None,
            acted_at: None,
            guard: None,
            watch: None,
            front: None,
        }
    }

    /// Steps the engine with the event, then with each answer from a port, until nothing waits for one;
    /// the engine ends a run that asks without end.
    pub fn handle(&mut self, engine: &mut Engine, event: Event) {
        let mut next = self.current(event);
        while let Some(input) = next.take() {
            let effects = engine.step(input, (self.clock)());
            next = self.perform(effects).map(Input::Done);
        }
    }

    /// Drops a callback from an earlier recording, guard or watch, and a change from before the act.
    fn current(&mut self, event: Event) -> Option<Input> {
        match event {
            Event::Command(command) => Some(Input::Command(command)),
            Event::Tick => Some(Input::Tick),
            Event::Heard { recording, heard } => {
                (self.recording == Some(recording)).then_some(Input::Heard(heard))
            }
            Event::Taken { guard, taken } => {
                (self.guarding == Some(guard)).then_some(Input::Taken(taken))
            }
            event @ (Event::Said { .. } | Event::Captured { .. } | Event::HeardAll { .. }) => {
                self.talk.current(event)
            }
            Event::Changed { watch, at } => {
                let after_act = self.acted_at.is_none_or(|acted| at > acted);
                (self.watching == Some(watch) && after_act).then_some(Input::Changed)
            }
        }
    }

    fn next_number(&mut self) -> u64 {
        self.started = self.started.wrapping_add(1);
        self.started
    }

    fn perform(&mut self, effects: Vec<Effect>) -> Option<Outcome> {
        effects.into_iter().fold(None, |_, effect| {
            let at = (self.clock)().at;
            if matches!(
                effect,
                Effect::Press(_)
                    | Effect::Focus(_)
                    | Effect::TypeText(..)
                    | Effect::Shortcut(..)
                    | Effect::Keys(..)
                    | Effect::Scroll(..)
                    | Effect::Wheel(..)
            ) {
                self.acted_at = Some(at);
            }
            self.one(effect, at + CALL_LIMIT)
        })
    }

    /// An app that is never touched is refused here, before anything is read or pressed in it.
    fn touchable(&self, app: &App) -> bool {
        !self.adapters.apps.untouchable(app)
    }

    fn front_touchable(&self) -> bool {
        self.front
            .as_ref()
            .is_some_and(|front| self.touchable(front))
    }

    fn one(&mut self, effect: Effect, by: Instant) -> Option<Outcome> {
        let apps = &self.adapters.apps;
        let elements = &self.adapters.elements;
        Some(match effect {
            Effect::Emit(event) => return self.emit(event),
            Effect::ReadInstalled => Outcome::Installed(apps.installed()),
            Effect::LookAgain => Outcome::LookedAgain(apps.look_again(by)),
            Effect::ReadFront => {
                self.front = apps.front();
                Outcome::Front(self.front.clone())
            }
            Effect::Prepare(app) => {
                Outcome::Prepared(self.read(&app, |app| elements.prepare(app, by)))
            }
            Effect::ReadMenus(app) => {
                Outcome::Menus(self.read(&app, |app| elements.menus(app, by)))
            }
            Effect::ReadVisible(app) => {
                Outcome::Visible(self.read(&app, |app| elements.visible(app, by)))
            }
            Effect::ReadFocused => Outcome::Focused(match self.front.as_ref() {
                Some(front) if self.touchable(front) => elements.focused(front, by),
                Some(_) | None => Err(ReadError::Refused),
            }),
            Effect::ReadText(element) => Outcome::Text(elements.text(&element, by)),
            Effect::ReadSelected(element) => Outcome::Selected(elements.selected(&element, by)),
            Effect::ReadShown(app) => {
                Outcome::Shown(self.read(&app, |app| elements.shown(app, by)))
            }
            Effect::Watch(app) => Outcome::Watching(self.watch(&app, by)),
            Effect::Open(app) => Outcome::Opened(self.open(&app)),
            Effect::SearchWeb(words) => Outcome::Searched(apps.search_web(&words)),
            Effect::Listen(likely) => Outcome::Listening(self.listen(&likely)),
            Effect::Guard => Outcome::Guarding(self.start_guard()),
            Effect::Model(talking) => return self.model(talking),
            Effect::Trace(trace) => return self.trace(trace),
            effect @ (Effect::Press(_)
            | Effect::Focus(_)
            | Effect::TypeText(..)
            | Effect::Shortcut(..)
            | Effect::Keys(..)
            | Effect::Scroll(..)
            | Effect::Wheel(..)
            | Effect::Unwatch
            | Effect::Unguard
            | Effect::ReleaseKeys
            | Effect::FinishListening
            | Effect::CancelListening) => return self.act(effect, by),
        })
    }

    fn emit(&self, event: RunEvent) -> Option<Outcome> {
        (self.hear)(event);
        None
    }

    fn trace(&self, trace: Trace) -> Option<Outcome> {
        (self.adapters.trace)(trace);
        None
    }

    fn act(&mut self, effect: Effect, by: Instant) -> Option<Outcome> {
        let input = &self.adapters.input;
        let acted = match effect {
            Effect::Press(element) => self.on_front(|| self.adapters.elements.press(&element, by)),
            Effect::Focus(element) => self.on_front(|| self.adapters.elements.focus(&element, by)),
            Effect::TypeText(into, words) => self.on_front(|| input.type_text(&into, &words)),
            Effect::Shortcut(app, which) => self.on(&app, || input.shortcut(&app, which)),
            Effect::Keys(app, chord) => self.on(&app, || input.keys(&app, &chord)),
            Effect::Scroll(app, way) => self.on(&app, || input.scroll(&app, way)),
            Effect::Wheel(over, toward, points) => self.wheel(&over, toward, points, by),
            Effect::Unwatch => {
                (self.watch, self.watching) = (None, None);
                return None;
            }
            Effect::Unguard => {
                (self.guard, self.guarding) = (None, None);
                return None;
            }
            Effect::ReleaseKeys => {
                input.release_all();
                return None;
            }
            Effect::FinishListening => {
                self.adapters.speech.finish();
                return None;
            }
            Effect::CancelListening => {
                self.recording = None;
                self.adapters.speech.cancel();
                return None;
            }
            Effect::Emit(_)
            | Effect::ReadInstalled
            | Effect::LookAgain
            | Effect::Prepare(_)
            | Effect::ReadFront
            | Effect::ReadMenus(_)
            | Effect::ReadVisible(_)
            | Effect::ReadFocused
            | Effect::ReadText(_)
            | Effect::ReadSelected(_)
            | Effect::ReadShown(_)
            | Effect::Watch(_)
            | Effect::Listen(_)
            | Effect::Guard
            | Effect::Open(_)
            | Effect::SearchWeb(_)
            | Effect::Model(_)
            | Effect::Trace(_) => return None,
        };
        Some(Outcome::Acted(acted))
    }

    fn read<T>(
        &self,
        app: &App,
        read: impl FnOnce(&App) -> Result<T, ReadError>,
    ) -> Result<T, ReadError> {
        if self.touchable(app) {
            read(app)
        } else {
            Err(ReadError::Refused)
        }
    }

    fn on(&self, app: &App, act: impl FnOnce() -> Result<(), ActError>) -> Result<(), ActError> {
        if self.touchable(app) {
            act()
        } else {
            Err(ActError::Refused)
        }
    }

    fn open(&self, app: &App) -> Result<(), AppError> {
        if self.touchable(app) {
            self.adapters.apps.open(app)
        } else {
            Err(AppError::Refused)
        }
    }

    fn wheel(
        &self,
        over: &Element,
        toward: Toward,
        points: u32,
        by: Instant,
    ) -> Result<(), ActError> {
        self.on_front(|| self.adapters.elements.scroll(over, toward, points, by))
    }

    fn on_front(&self, act: impl FnOnce() -> Result<(), ActError>) -> Result<(), ActError> {
        if self.front_touchable() {
            act()
        } else {
            Err(ActError::Refused)
        }
    }

    fn listen(&mut self, likely: &[String]) -> Result<(), crate::ports::SpeechError> {
        let recording = self.next_number();
        let inbox = self.inbox.clone();
        let heard = Box::new(move |heard| drop(inbox.send(Event::Heard { recording, heard })));
        self.recording = Some(recording);
        self.adapters.speech.start(likely, heard)
    }

    fn start_guard(&mut self) -> Result<(), crate::ports::TakeoverError> {
        let guard = self.next_number();
        let inbox = self.inbox.clone();
        let taken = Box::new(move |taken| drop(inbox.send(Event::Taken { guard, taken })));
        let listening = self.adapters.takeover.start(taken)?;
        self.guard = Some(listening);
        self.guarding = Some(guard);
        Ok(())
    }

    fn model(&mut self, talking: Talking) -> Option<Outcome> {
        let talk = &mut self.talk;
        match talking {
            Talking::Open => return Some(talk.open()),
            Talking::Hear(format) => return Some(Outcome::Hearing(talk.hear(format))),
            Talking::Think(turn) => talk.send(turn),
            Talking::Settle(call, outcome, screen) => talk.settle(call, outcome, screen),
            Talking::EndHearing => talk.end_hearing(),
            Talking::CancelHearing => talk.cancel_hearing(),
            Talking::Close => talk.close(),
        }
        None
    }

    fn watch(&mut self, app: &App, by: Instant) -> Result<(), ReadError> {
        let watch = self.next_number();
        let inbox = self.inbox.clone();
        let clock = Arc::clone(&self.clock);
        let changed = Box::new(move || {
            drop(inbox.send(Event::Changed {
                watch,
                at: clock().at,
            }))
        });
        let handle = self.read(app, |app| self.adapters.elements.watch(app, changed, by))?;
        self.watch = Some(handle);
        self.watching = Some(watch);
        self.acted_at = None;
        Ok(())
    }
}
