pub(crate) mod keys;

use std::cell::RefCell;
use std::sync::{Arc, Mutex, PoisonError, mpsc};
use std::time::{Duration, Instant};

use dove_agent::ports::{ActError, Element, ElementId, Input, Scroll, Shortcut};
use dove_contract::app::Permission;
use dove_contract::value::{App, Key, KeyChord, Modifiers};
use enigo::{Direction, Enigo, Key as Pressed, Keyboard as _, Settings};
use objc2_app_kit::{NSEvent, NSWorkspace};
use objc2_core_graphics::{CGEvent, CGEventSource, CGEventSourceStateID, CGEventType, CGKeyCode};

use crate::apps::bundle_of;
use crate::apps::rules::is_excluded;
use crate::elements::act_from_read;
use crate::elements::read::{Field, ScrollArea, ask, focused_field, scroll_area};
use crate::input::keys::{
    Place, ScrollBy, key_for, may_page, may_type, page_key, same_field, same_kind, same_place,
    scroll_by, shortcut_chord, type_in,
};
use crate::pointer::wheel;
use crate::speech::heard::Once;
use crate::takeover::secure_holder;

/// Runs a closure on the main thread. The shell passes it in, so this crate does not depend on the app framework.
pub type OnMain = Arc<dyn Fn(Box<dyn FnOnce() + Send>) + Send + Sync>;

/// How long a keyboard call may wait for the main thread.
const MAIN_WAIT: Duration = Duration::from_secs(2);
/// How long the focused field may take to answer, before each batch.
const FOCUS_WAIT: Duration = Duration::from_millis(250);
/// Every key code a Mac keyboard layout maps a character to.
const KEY_CODES: u16 = 128;

/// The Space key's code on every layout.
const SPACE: CGKeyCode = 49;

/// Whether Space is physically down now, from the keyboard's own state, which the system's hold on the
/// shortcut's keys does not hide. It asks for nothing; read as up when withheld.
#[must_use]
pub fn space_down() -> bool {
    down(SPACE)
}

/// Whether the key with this code is physically down now, read as [`space_down`] reads Space.
pub(crate) fn down(key: CGKeyCode) -> bool {
    CGEventSource::key_state(CGEventSourceStateID::HIDSystemState, key)
}

/// Every key code physically down now, read the same way as [`space_down`].
pub(crate) fn held_keys() -> Vec<u16> {
    (0..KEY_CODES).filter(|&key| down(key)).collect()
}

thread_local! {
    /// The one `Enigo`, on the main thread: it reads the keyboard layout through a call that stops the app elsewhere.
    static KEYBOARD: RefCell<Option<Enigo>> = const { RefCell::new(None) };
}

/// Keys and typing through `enigo`, which marks every event it posts; scrolling through the scroll bar's own value.
pub struct MacInput {
    on_main: OnMain,
    /// The element the last piece of text went into, and where it was then.
    typed: Mutex<Option<(ElementId, Place)>>,
}

impl std::fmt::Debug for MacInput {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("MacInput")
    }
}

impl MacInput {
    pub fn new(on_main: OnMain) -> Self {
        Self {
            on_main,
            typed: Mutex::new(None),
        }
    }

    /// Whether `into` still has the keys, and they would not go past another app's secure typing.
    fn has_keys(&self, into: &Element) -> Result<(), ActError> {
        let field = focus_now(front_pid()?)?.ok_or(ActError::Changed)?;
        same_kind(into.kind, field.password)?;
        let place = field.place();
        let mut typed = self.typed.lock().unwrap_or_else(PoisonError::into_inner);
        // Typing can retitle a window, so a later piece is held to where the earlier one went.
        match typed.as_ref() {
            Some((id, before)) if *id == into.id => same_place(before, &place),
            Some(_) | None => same_field(
                &into.target,
                into.window,
                field.role,
                field.at,
                field.window,
            ),
        }?;
        *typed = Some((into.id, place));
        drop(typed);
        may_get_keys(Some(&field), secure_holder())
    }

    fn on_main<T: Send + 'static>(
        &self,
        work: impl FnOnce(&mut Enigo) -> Result<T, ActError> + Send + 'static,
    ) -> Result<T, ActError> {
        within(&self.on_main, MAIN_WAIT, move || {
            KEYBOARD.with_borrow_mut(|slot| {
                if slot.is_none() {
                    let settings = Settings {
                        open_prompt_to_get_permissions: false,
                        ..Settings::default()
                    };
                    *slot = Enigo::new(&settings).ok();
                }
                slot.as_mut()
                    .map_or(Err(ActError::NotAllowed(Permission::Accessibility)), work)
            })
        })
    }
}

/// Runs `job` through `on_main` and waits for it at most `wait`.
pub(crate) fn within<T: Send + 'static>(
    on_main: &OnMain,
    wait: Duration,
    job: impl FnOnce() -> Result<T, ActError> + Send + 'static,
) -> Result<T, ActError> {
    let claim = Arc::new(Once::default());
    let started = Arc::clone(&claim);
    let (done, answer) = mpsc::channel();
    on_main(Box::new(move || {
        if started.take() {
            drop(done.send(job()));
        }
    }));
    match answer.recv_timeout(wait) {
        Ok(result) => result,
        // The caller claims the job first, so it never runs: nothing was done.
        Err(_) if claim.take() => Err(ActError::TimedOut),
        // The job claimed it first and is running: wait once more for its answer.
        Err(_) => answer
            .recv_timeout(wait)
            .unwrap_or(Err(ActError::Unanswered)),
    }
}

/// The process of the front app, refused when it is not `to` or is never to be touched.
fn front_is(to: &App) -> Result<i32, ActError> {
    let front = NSWorkspace::sharedWorkspace()
        .frontmostApplication()
        .ok_or(ActError::Gone)?;
    let id = front.bundleIdentifier().ok_or(ActError::Gone)?.to_string();
    if is_excluded(&id) {
        Err(ActError::Refused)
    } else if id == to.id.as_str() {
        Ok(front.processIdentifier())
    } else {
        Err(ActError::Changed)
    }
}

/// Where the keyboard is, asked of the app in front.
fn focus_now(front: i32) -> Result<Option<Field>, ActError> {
    focused_field(front, Instant::now() + FOCUS_WAIT).map_err(act_from_read)
}

fn front_pid() -> Result<i32, ActError> {
    NSWorkspace::sharedWorkspace()
        .frontmostApplication()
        .map(|front| front.processIdentifier())
        .ok_or(ActError::Gone)
}

/// Keys may go where the keyboard is now: never past secure typing another prompt holds, nor into a
/// password manager. `None` is the app's answer that nothing has the keyboard; no answer is an error
/// before this.
fn may_get_keys(field: Option<&Field>, secure: Option<u32>) -> Result<(), ActError> {
    match field {
        Some(field) => may_type(
            is_excluded(&bundle_of(field.pid).ok_or(ActError::Gone)?),
            secure,
            field.pid,
        ),
        None if secure.is_some() => Err(ActError::Refused),
        None => Ok(()),
    }
}

/// What each key code types without modifiers in the current layout. Main thread only. A modifier
/// key's event is not a key down, and AppKit raises, which aborts, when asked for its characters.
pub(crate) fn layout() -> Vec<(u16, String)> {
    (0..KEY_CODES)
        .filter_map(|code| {
            let event = CGEvent::new_keyboard_event(None, code, true)?;
            if CGEvent::r#type(Some(&event)) != CGEventType::KeyDown {
                return None;
            }
            let typed = NSEvent::eventWithCGEvent(&event)?.charactersIgnoringModifiers()?;
            Some((code, typed.to_string()))
        })
        .collect()
}

fn press_chord(keyboard: &mut Enigo, key: Key, held: Modifiers) -> Result<(), ActError> {
    let key = key_for(key.kind(), &layout())?;
    let modifiers: Vec<Pressed> = [
        (held.command, Pressed::Meta),
        (held.option, Pressed::Alt),
        (held.control, Pressed::Control),
        (held.shift, Pressed::Shift),
    ]
    .into_iter()
    .filter_map(|(on, key)| on.then_some(key))
    .collect();
    let mut result = Ok(());
    for modifier in &modifiers {
        result = result.and_then(|()| keyboard.key(*modifier, Direction::Press));
    }
    result = result.and_then(|()| keyboard.key(key, Direction::Click));
    for modifier in modifiers.iter().rev() {
        let released = keyboard.key(*modifier, Direction::Release);
        result = result.and(released);
    }
    result.map_err(|_| ActError::NotAllowed(Permission::Accessibility))
}

impl Input for MacInput {
    fn type_text(&self, into: &Element, words: &str) -> Result<(), ActError> {
        type_in(
            words,
            into.kind,
            || self.has_keys(into),
            |batch| {
                let batch = batch.to_owned();
                self.on_main(move |keyboard| {
                    keyboard
                        .text(&batch)
                        .map_err(|_| ActError::NotAllowed(Permission::Accessibility))
                })
            },
        )
    }

    fn keys(&self, to: &App, chord: &KeyChord) -> Result<(), ActError> {
        let front = front_is(to)?;
        may_get_keys(focus_now(front)?.as_ref(), secure_holder())?;
        let (key, held) = (chord.key, chord.modifiers);
        self.on_main(move |keyboard| press_chord(keyboard, key, held))
    }

    fn shortcut(&self, to: &App, which: Shortcut) -> Result<(), ActError> {
        self.keys(to, &shortcut_chord(which).ok_or(ActError::Refused)?)
    }

    fn scroll(&self, to: &App, way: Scroll) -> Result<(), ActError> {
        let front = front_is(to)?;
        let by = Instant::now() + FOCUS_WAIT * 4;
        let found = scroll_area(front, by).map_err(act_from_read)?;
        let seen = found
            .as_ref()
            .map(|found| (found.area, found.bar.as_ref().map(|&(_, bar)| bar)));
        match (scroll_by(seen, way).ok_or(ActError::Changed)?, found) {
            (
                ScrollBy::Bar(next),
                Some(ScrollArea {
                    bar: Some((bar, _)),
                    ..
                }),
            ) => {
                return ask(&bar, by, |bar| bar.set_f64_attribute("AXValue", next))
                    .map_err(act_from_read);
            }
            (
                ScrollBy::Wheel { at, points },
                Some(ScrollArea {
                    window: Some(window),
                    ..
                }),
            ) => {
                return wheel(front, window, at, (points, 0), by);
            }
            (ScrollBy::Keys, _) => {}
            (ScrollBy::Bar(_) | ScrollBy::Wheel { .. }, _) => return Err(ActError::Changed),
        }
        may_page(focus_now(front)?.map(|field| field.role))?;
        let chord = KeyChord {
            modifiers: Modifiers {
                command: false,
                option: false,
                control: false,
                shift: false,
            },
            key: Key::named(page_key(way)),
        };
        self.keys(to, &chord)
    }

    fn release_all(&self) {
        // Nothing more can be done when the main thread does not answer; each key is let go on its own.
        self.on_main(|keyboard| {
            for key in keyboard.held().0 {
                keyboard.key(key, Direction::Release).ok();
            }
            Ok(())
        })
        .ok();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex, PoisonError};
    use std::time::Duration;

    use dove_agent::ports::ActError;

    use crate::input::{OnMain, layout, may_get_keys, within};

    #[test]
    fn keys_go_to_an_app_that_answers_nothing_has_the_keyboard_unless_typing_is_secure() {
        assert_eq!(may_get_keys(None, None), Ok(()));
        assert_eq!(may_get_keys(None, Some(40)), Err(ActError::Refused));
    }

    /// Posts nothing: it only asks what each key code would type.
    #[test]
    fn the_layout_is_read_without_asking_a_modifier_key_for_characters() {
        let layout = layout();
        assert!(
            layout.iter().any(|(_, typed)| typed == "t"),
            "{}",
            layout.len()
        );
    }

    type Parked = Arc<Mutex<Vec<Box<dyn FnOnce() + Send>>>>;

    fn parking() -> (OnMain, Parked) {
        let parked: Parked = Arc::default();
        let into = Arc::clone(&parked);
        let on_main: OnMain = Arc::new(move |job| {
            into.lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(job);
        });
        (on_main, parked)
    }

    #[test]
    fn a_job_the_caller_gave_up_on_never_runs_later() {
        let (on_main, parked) = parking();
        let ran = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&ran);
        let answer = within(&on_main, Duration::from_millis(5), move || {
            flag.store(true, Ordering::SeqCst);
            Ok(())
        });
        assert_eq!(answer, Err(ActError::TimedOut));
        for job in parked
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .drain(..)
        {
            job();
        }
        assert!(!ran.load(Ordering::SeqCst));
    }

    #[test]
    fn a_job_that_runs_in_time_gives_its_answer() {
        let on_main: OnMain = Arc::new(|job| job());
        assert_eq!(within(&on_main, Duration::from_millis(5), || Ok(7)), Ok(7));
    }
}
