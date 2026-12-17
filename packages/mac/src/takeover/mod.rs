mod hold;
pub(crate) mod rules;

pub use hold::{End, Held, hold};

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError, mpsc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use core_foundation::runloop::CFRunLoop;
use core_graphics::event::{
    CGEvent, CGEventTap, CGEventTapLocation, CGEventTapOptions, CGEventTapPlacement, CGEventType,
    CallbackResult, EventField,
};
use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};
use dove_agent::ports::{ActError, Listening, Taken, Takeover, TakeoverError};
use dove_contract::app::Permission;
use dove_contract::value::{AppId, KeyChord, KeyKind};

use crate::apps::bundle_of;
use crate::input::keys::code;
use crate::input::{held_keys, layout};
use crate::takeover::rules::{Chord, Judge, Seen, hands_over, secure_typing_pid};

/// Our own events carry this in `EVENT_SOURCE_USER_DATA`; `enigo` puts it on every event it posts.
const OUR_MARK: i64 = enigo::EVENT_MARKER as i64;
/// How long starting may wait for the listening thread, and stopping for it to end.
const THREAD_WAIT: Duration = Duration::from_secs(1);
/// How often secure typing is looked at; macOS sends no event for it.
const SECURE_EVERY: Duration = Duration::from_millis(100);

const KINDS: [CGEventType; 10] = [
    CGEventType::KeyDown,
    CGEventType::FlagsChanged,
    CGEventType::LeftMouseDown,
    CGEventType::RightMouseDown,
    CGEventType::OtherMouseDown,
    CGEventType::ScrollWheel,
    CGEventType::MouseMoved,
    CGEventType::LeftMouseDragged,
    CGEventType::RightMouseDragged,
    CGEventType::OtherMouseDragged,
];

/// A listen-only event tap on its own thread; it can see input but never change or stop it.
#[derive(Debug)]
pub struct MacTakeover {
    talk: Option<Chord>,
    /// Whether this app holds the talk shortcut now; held by another app, its press goes there.
    ours: fn() -> bool,
}

impl MacTakeover {
    /// While `ours` says the talk shortcut `talk` is this app's, pressing it is never a takeover.
    /// With no `talk`, every key counts.
    pub fn new(talk: Option<Chord>, ours: fn() -> bool) -> Self {
        Self { talk, ours }
    }

    fn exempt(&self) -> Option<Chord> {
        self.talk.filter(|_| (self.ours)())
    }
}

/// The talk shortcut as the tap sees it. A character key is found through the keyboard layout, so
/// main thread only then.
// shortcut: a character chord is resolved once against the layout, so after a layout switch the old
// key code stays exempt; upgrade by resolving it again at each start, on the main thread.
pub fn talk(chord: &KeyChord) -> Result<Chord, ActError> {
    let kind = chord.key.kind();
    let layout = match kind {
        KeyKind::Character(_) => layout(),
        KeyKind::Named(_) => Vec::new(),
    };
    Ok(Chord::new(chord.modifiers, code(kind, &layout)?))
}

/// Stops a run loop thread. Its loop may not run yet, so it is asked again until the thread ends.
pub(crate) fn stopper(
    run_loop: CFRunLoop,
    thread: JoinHandle<()>,
) -> impl FnOnce() + Send + 'static {
    move || {
        let until = Instant::now() + THREAD_WAIT;
        while !thread.is_finished() && Instant::now() < until {
            run_loop.stop();
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

fn seen(kind: CGEventType, event: &CGEvent) -> Seen {
    let kind = kind as u32;
    let is = |one: CGEventType| kind == one as u32;
    if is(CGEventType::TapDisabledByTimeout) || is(CGEventType::TapDisabledByUserInput) {
        Seen::ListenerOff
    } else if is(CGEventType::KeyDown) {
        let key = event.get_integer_value_field(EventField::KEYBOARD_EVENT_KEYCODE);
        Seen::KeyDown {
            key: u16::try_from(key).unwrap_or(u16::MAX),
            flags: event.get_flags().bits(),
            repeat: event.get_integer_value_field(EventField::KEYBOARD_EVENT_AUTOREPEAT) != 0,
        }
    } else if is(CGEventType::KeyUp) {
        let key = event.get_integer_value_field(EventField::KEYBOARD_EVENT_KEYCODE);
        Seen::KeyUp {
            key: u16::try_from(key).unwrap_or(u16::MAX),
            flags: event.get_flags().bits(),
        }
    } else if is(CGEventType::FlagsChanged) {
        Seen::Modifiers(event.get_flags().bits())
    } else if is(CGEventType::ScrollWheel) {
        let momentum = objc2_core_graphics::CGEventField::ScrollWheelEventMomentumPhase.0;
        Seen::Scroll {
            momentum: event.get_integer_value_field(momentum) != 0,
        }
    } else if [
        CGEventType::LeftMouseDown,
        CGEventType::RightMouseDown,
        CGEventType::OtherMouseDown,
    ]
    .into_iter()
    .any(is)
    {
        Seen::ButtonDown
    } else if KINDS[6..].iter().copied().any(is) {
        let place = event.location();
        Seen::Moved {
            x: place.x,
            y: place.y,
            dragging: !is(CGEventType::MouseMoved),
        }
    } else {
        Seen::Other
    }
}

fn listen(
    taken: Arc<dyn Fn(Taken) + Send + Sync>,
    judge: Judge,
) -> Result<(CFRunLoop, JoinHandle<()>), TakeoverError> {
    let (started, wait) = mpsc::channel();
    let thread = std::thread::spawn(move || {
        let judge = Mutex::new(judge);
        let on_event = |_proxy, kind, event: &CGEvent| {
            let ours =
                event.get_integer_value_field(EventField::EVENT_SOURCE_USER_DATA) == OUR_MARK;
            let verdict = judge
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .judge(seen(kind, event), ours);
            if let Some(verdict) = verdict {
                taken(verdict);
            }
            CallbackResult::Keep
        };
        let ready = || {
            if started.send(Some(CFRunLoop::get_current())).is_ok() {
                CFRunLoop::run_current();
            }
        };
        let tap = CGEventTap::with_enabled(
            CGEventTapLocation::HID,
            CGEventTapPlacement::HeadInsertEventTap,
            CGEventTapOptions::ListenOnly,
            KINDS.to_vec(),
            on_event,
            ready,
        );
        if tap.is_err() {
            drop(started.send(None));
        }
    });
    let not_allowed = TakeoverError::NotAllowed(Permission::InputMonitoring);
    let run_loop = wait
        .recv_timeout(THREAD_WAIT)
        .map_err(|_| not_allowed)?
        .ok_or(not_allowed)?;
    Ok((run_loop, thread))
}

/// The process that holds secure typing now, if any.
pub(crate) fn secure_holder() -> Option<u32> {
    objc2_core_graphics::CGSessionCopyCurrentDictionary()
        .map(|session| format!("{session:?}"))
        .as_deref()
        .and_then(secure_typing_pid)
}

/// The app of this process, by the generic id the engine knows apps by.
fn app_of(pid: u32) -> Option<AppId> {
    let id = bundle_of(i32::try_from(pid).ok()?)?;
    AppId::try_from(id).ok()
}

fn watch_secure_typing(taken: Arc<dyn Fn(Taken) + Send + Sync>, stop: Arc<AtomicBool>) {
    std::thread::spawn(move || {
        let mut was = None;
        while !stop.load(Ordering::Acquire) {
            let now = secure_holder();
            if hands_over(was, now) {
                taken(Taken::SecureTyping(now.and_then(app_of)));
            }
            was = now;
            std::thread::sleep(SECURE_EVERY);
        }
    });
}

impl Takeover for MacTakeover {
    fn start(
        &mut self,
        taken: Box<dyn Fn(Taken) + Send + Sync>,
    ) -> Result<Listening, TakeoverError> {
        if !objc2_core_graphics::CGPreflightListenEventAccess() {
            return Err(TakeoverError::NotAllowed(Permission::InputMonitoring));
        }
        let now = CGEventSource::new(CGEventSourceStateID::CombinedSessionState)
            .and_then(CGEvent::new)
            .map_err(|()| TakeoverError::NotAllowed(Permission::InputMonitoring))?;
        let place = now.location();
        let judge = Judge::new(
            (place.x, place.y),
            now.get_flags().bits(),
            &held_keys(),
            self.exempt(),
        );
        let taken: Arc<dyn Fn(Taken) + Send + Sync> = Arc::from(taken);
        let (run_loop, thread) = listen(Arc::clone(&taken), judge)?;
        let stop = Arc::new(AtomicBool::new(false));
        watch_secure_typing(taken, Arc::clone(&stop));
        let stop_tap = stopper(run_loop, thread);
        Ok(Listening::new(move || {
            stop.store(true, Ordering::Release);
            stop_tap();
        }))
    }
}

#[cfg(test)]
mod tests {
    use dove_agent::ports::Taken;
    use dove_contract::value::Modifiers;

    use crate::takeover::MacTakeover;
    use crate::takeover::rules::{Chord, Judge, Seen};

    #[test]
    fn the_talk_chord_held_by_another_app_counts() {
        let option = Modifiers {
            command: false,
            option: true,
            control: false,
            shift: false,
        };
        let talk = Some(Chord::new(option, 49));
        let press = Seen::KeyDown {
            key: 49,
            flags: 0x0008_0000,
            repeat: false,
        };
        let judged = |ours| {
            let takeover = MacTakeover::new(talk, ours);
            Judge::new((0.0, 0.0), 0, &[], takeover.exempt()).judge(press, false)
        };
        assert_eq!(judged(|| false), Some(Taken::Person));
        assert_eq!(judged(|| true), None);
    }
}
