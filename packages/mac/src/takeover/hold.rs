//! Keeps the talk key away from other apps while it is held. A shortcut ends as soon as its modifiers
//! change, so the key's repeats and its key up would then reach the front app: typed spaces, or a
//! focused button pressed.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Mutex, PoisonError, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use core_foundation::runloop::CFRunLoop;
use core_graphics::event::{
    CGEvent, CGEventTap, CGEventTapLocation, CGEventTapOptions, CGEventTapPlacement, CGEventType,
    CallbackResult, EventField,
};

use crate::input::down;
use crate::takeover::rules::{Chord, Seen};
use crate::takeover::{OUR_MARK, seen};

/// The longest one press is kept from other apps when its key up is never seen; the shell lets the
/// microphone listen as long.
const LIMIT: Duration = Duration::from_secs(60);
/// How often a hold with no events looks whether it reached [`LIMIT`].
const LOOK: Duration = Duration::from_millis(100);

const KINDS: [CGEventType; 3] = [
    CGEventType::KeyDown,
    CGEventType::KeyUp,
    CGEventType::FlagsChanged,
];

/// Set while a hold runs: that hold takes a new press itself.
static HOLDING: AtomicBool = AtomicBool::new(false);

/// How a hold ended, how long it ran, and how many of the key's events it kept from other apps.
#[derive(Clone, Copy, Debug)]
pub struct Held {
    pub end: End,
    pub dropped: u32,
    pub took: Duration,
}

/// Why a hold ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    Up,
    /// The key went down again without the chord: the person's own key.
    Press,
    Limit,
    /// The hold failed with a panic.
    Panic,
    /// A permission is missing, the tap could not start, or macOS switched it off.
    Off,
}

/// The talk key from the chord's press until its own key up; `from` is when the last press began.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Hold {
    /// The modifiers are still the chord's, so the shortcut takes the key's events.
    Chord {
        from: Duration,
    },
    /// The modifiers changed with the key still down: its events would reach the front app.
    Loose {
        from: Duration,
    },
    Over(End),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Pass {
    Keep,
    Drop,
}

/// One event of the talk key itself.
enum Stroke {
    Press,
    Repeat,
    Up,
}

impl Hold {
    /// The hold `at` after the tap began: [`LIMIT`] after its last press it is over.
    pub(crate) fn at(self, at: Duration) -> Self {
        match self {
            Self::Chord { from } | Self::Loose { from } if at.saturating_sub(from) >= LIMIT => {
                Self::Over(End::Limit)
            }
            Self::Chord { .. } | Self::Loose { .. } | Self::Over(_) => self,
        }
    }

    /// What happens to one event seen `at` after the tap began; `ours` is true for our own input.
    pub(crate) fn next(self, chord: Chord, seen: Seen, ours: bool, at: Duration) -> (Self, Pass) {
        let now = self.at(at);
        let (owned, from) = match now {
            Self::Chord { from } => (true, from),
            Self::Loose { from } => (false, from),
            Self::Over(_) => return (now, Pass::Keep),
        };
        let (stroke, flags) = match seen {
            Seen::ListenerOff => return (Self::Over(End::Off), Pass::Keep),
            Seen::KeyDown { key, .. } | Seen::KeyUp { key, .. } if ours || key != chord.key() => {
                return (now, Pass::Keep);
            }
            Seen::KeyDown { flags, repeat, .. } if repeat => (Stroke::Repeat, flags),
            Seen::KeyDown { flags, .. } => (Stroke::Press, flags),
            Seen::KeyUp { flags, .. } => (Stroke::Up, flags),
            Seen::Modifiers(flags) if !chord.held(flags) => {
                return (Self::Loose { from }, Pass::Keep);
            }
            Seen::Modifiers(_)
            | Seen::ButtonDown
            | Seen::Scroll { .. }
            | Seen::Moved { .. }
            | Seen::Other => return (now, Pass::Keep),
        };
        let shortcut = owned && chord.held(flags);
        match stroke {
            Stroke::Press if chord.held(flags) => (Self::Chord { from: at }, Pass::Keep),
            Stroke::Press => (Self::Over(End::Press), Pass::Keep),
            Stroke::Repeat if shortcut => (now, Pass::Keep),
            Stroke::Repeat => (Self::Loose { from }, Pass::Drop),
            Stroke::Up if shortcut => (Self::Over(End::Up), Pass::Keep),
            Stroke::Up => (Self::Over(End::Up), Pass::Drop),
        }
    }
}

/// Called at each press of the talk shortcut `chord`: until its key is up, an event of that key that
/// would reach another app is dropped. `told` hears how the hold ended.
pub fn hold(chord: Chord, told: fn(Held)) {
    let Some(busy) = Busy::take(told) else {
        return;
    };
    thread::spawn(move || {
        // Asks for nothing: without both permissions the key's events pass as they always did.
        let allowed = objc2_core_graphics::CGPreflightListenEventAccess()
            && objc2_core_graphics::CGPreflightPostEventAccess();
        let held = if allowed {
            guard(chord)
        } else {
            Held {
                end: End::Off,
                dropped: 0,
                took: Duration::ZERO,
            }
        };
        drop(busy);
        told(held);
    });
}

/// The one running hold. Its drop lets the next press start a hold, even after a panic, which is told
/// so it shows in the log.
struct Busy {
    told: fn(Held),
}

impl Busy {
    fn take(told: fn(Held)) -> Option<Self> {
        (!HOLDING.swap(true, Ordering::AcqRel)).then_some(Self { told })
    }
}

impl Drop for Busy {
    fn drop(&mut self) {
        HOLDING.store(false, Ordering::Release);
        if thread::panicking() {
            (self.told)(Held {
                end: End::Panic,
                dropped: 0,
                took: Duration::ZERO,
            });
        }
    }
}

#[derive(Debug)]
struct Guard {
    hold: Hold,
    dropped: u32,
}

impl Guard {
    /// Judges one event on the tap's thread, and stops that thread's run loop once the hold is over.
    fn see(&mut self, chord: Chord, seen: Seen, ours: bool, at: Duration) -> CallbackResult {
        let (hold, pass) = self.hold.next(chord, seen, ours, at);
        self.hold = hold;
        if let Hold::Over(_) = hold {
            CFRunLoop::get_current().stop();
        }
        match pass {
            Pass::Keep => CallbackResult::Keep,
            Pass::Drop => {
                self.dropped = self.dropped.saturating_add(1);
                CallbackResult::Drop
            }
        }
    }
}

/// Runs a filtering tap on this thread until the hold is over.
fn guard(chord: Chord) -> Held {
    let start = Instant::now();
    let state = Mutex::new(Guard {
        hold: Hold::Chord {
            from: Duration::ZERO,
        },
        dropped: 0,
    });
    let on_event = |_proxy, kind, event: &CGEvent| {
        let ours = event.get_integer_value_field(EventField::EVENT_SOURCE_USER_DATA) == OUR_MARK;
        let mut now = state.lock().unwrap_or_else(PoisonError::into_inner);
        now.see(chord, seen(kind, event), ours, start.elapsed())
    };
    let ready = || {
        // A press shorter than starting the tap leaves no key up to wait for.
        if !down(chord.key()) {
            state.lock().unwrap_or_else(PoisonError::into_inner).hold = Hold::Over(End::Up);
            return;
        }
        let (state, run_loop) = (&state, &CFRunLoop::get_current());
        let (over, wait) = mpsc::channel();
        thread::scope(|scope| {
            scope.spawn(move || watch(state, run_loop, start, &wait));
            CFRunLoop::run_current();
            drop(over);
        });
    };
    let tapped = CGEventTap::with_enabled(
        CGEventTapLocation::HID,
        CGEventTapPlacement::HeadInsertEventTap,
        CGEventTapOptions::Default,
        KINDS.to_vec(),
        on_event,
        ready,
    )
    .is_ok();
    let Guard { hold, dropped } = state.into_inner().unwrap_or_else(PoisonError::into_inner);
    let end = match hold {
        Hold::Over(end) if tapped => end,
        Hold::Over(_) | Hold::Chord { .. } | Hold::Loose { .. } => End::Off,
    };
    Held {
        end,
        dropped,
        took: start.elapsed(),
    }
}

/// Ends a hold that reached [`LIMIT`] with no event to end it, and returns as soon as `wait` closes,
/// because the tap stays on until this returns and nothing reads its events by then.
fn watch(state: &Mutex<Guard>, run_loop: &CFRunLoop, start: Instant, wait: &Receiver<()>) {
    while let Err(RecvTimeoutError::Timeout) = wait.recv_timeout(LOOK) {
        let mut now = state.lock().unwrap_or_else(PoisonError::into_inner);
        now.hold = now.hold.at(start.elapsed());
        if let Hold::Over(_) = now.hold {
            run_loop.stop();
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::panic;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Mutex, mpsc};
    use std::thread;
    use std::time::{Duration, Instant};

    use core_foundation::runloop::CFRunLoop;
    use dove_contract::value::Modifiers;

    use crate::takeover::hold::{Busy, End, Guard, Held, Hold, LOOK, Pass, watch};
    use crate::takeover::rules::{Chord, Seen};

    const OPTION: u64 = 0x0008_0000;
    const SPACE: u16 = 49;
    const START: Hold = Hold::Chord {
        from: Duration::ZERO,
    };

    fn talk() -> Chord {
        let held = Modifiers {
            command: false,
            option: true,
            control: false,
            shift: false,
        };
        Chord::new(held, SPACE)
    }

    const fn down(flags: u64, repeat: bool) -> Seen {
        Seen::KeyDown {
            key: SPACE,
            flags,
            repeat,
        }
    }

    const fn up(flags: u64) -> Seen {
        Seen::KeyUp { key: SPACE, flags }
    }

    fn ms(at: u64) -> Duration {
        Duration::from_millis(at)
    }

    #[test]
    fn after_the_modifier_comes_up_the_repeats_and_the_key_up_are_dropped() {
        let (hold, pass) = START.next(talk(), down(OPTION, true), false, ms(300));
        assert_eq!((hold, pass), (START, Pass::Keep));
        let (hold, pass) = hold.next(talk(), Seen::Modifiers(0), false, ms(900));
        assert_eq!(pass, Pass::Keep);
        let (hold, pass) = hold.next(talk(), down(0, true), false, ms(940));
        assert_eq!(pass, Pass::Drop);
        let (hold, pass) = hold.next(talk(), down(0, true), false, ms(980));
        assert_eq!(pass, Pass::Drop);
        let (hold, pass) = hold.next(talk(), up(0), false, ms(1000));
        assert_eq!((hold, pass), (Hold::Over(End::Up), Pass::Drop));
        let (_, pass) = hold.next(talk(), down(0, false), false, ms(1200));
        assert_eq!(pass, Pass::Keep);
    }

    #[test]
    fn a_modifier_let_go_and_pressed_again_still_drops_the_key_up() {
        let (hold, pass) = START.next(talk(), Seen::Modifiers(0), false, ms(400));
        assert_eq!((hold, pass), (Hold::Loose { from: ms(0) }, Pass::Keep));
        let (hold, _) = hold.next(talk(), Seen::Modifiers(OPTION), false, ms(450));
        let (hold, pass) = hold.next(talk(), up(OPTION), false, ms(500));
        assert_eq!((hold, pass), (Hold::Over(End::Up), Pass::Drop));
    }

    #[test]
    fn a_repeat_without_the_modifier_is_dropped_even_before_its_change_is_seen() {
        let (hold, pass) = START.next(talk(), down(0, true), false, ms(500));
        assert_eq!((hold, pass), (Hold::Loose { from: ms(0) }, Pass::Drop));
    }

    #[test]
    fn a_key_up_with_the_chord_still_held_goes_to_the_shortcut_and_ends_the_hold() {
        let (hold, pass) = START.next(talk(), up(OPTION), false, ms(800));
        assert_eq!((hold, pass), (Hold::Over(End::Up), Pass::Keep));
        let (hold, pass) = hold.next(talk(), Seen::Modifiers(0), false, ms(850));
        assert_eq!((hold, pass), (Hold::Over(End::Up), Pass::Keep));
        let (_, pass) = hold.next(talk(), down(0, true), false, ms(900));
        assert_eq!(pass, Pass::Keep);
    }

    #[test]
    fn a_new_chord_press_during_the_wait_starts_the_hold_again() {
        let loose = Hold::Loose { from: ms(0) };
        let (hold, pass) = loose.next(talk(), down(OPTION, false), false, ms(5_000));
        assert_eq!((hold, pass), (Hold::Chord { from: ms(5_000) }, Pass::Keep));
        let (hold, pass) = hold.next(talk(), down(OPTION, true), false, ms(64_000));
        assert_eq!((hold, pass), (Hold::Chord { from: ms(5_000) }, Pass::Keep));
    }

    #[test]
    fn a_new_press_without_the_chord_is_the_persons_own_key() {
        let loose = Hold::Loose { from: ms(0) };
        let (hold, pass) = loose.next(talk(), down(0, false), false, ms(2_000));
        assert_eq!((hold, pass), (Hold::Over(End::Press), Pass::Keep));
    }

    #[test]
    fn a_lost_key_up_stops_dropping_at_the_limit() {
        let loose = Hold::Loose { from: ms(1_000) };
        let (hold, pass) = loose.next(talk(), down(0, true), false, ms(60_999));
        assert_eq!((hold, pass), (loose, Pass::Drop));
        let (hold, pass) = hold.next(talk(), down(0, true), false, ms(61_000));
        assert_eq!((hold, pass), (Hold::Over(End::Limit), Pass::Keep));
    }

    #[test]
    fn our_own_keys_and_other_keys_pass_and_change_nothing() {
        let loose = Hold::Loose { from: ms(0) };
        for (seen, ours) in [
            (down(0, true), true),
            (up(0), true),
            (
                Seen::KeyDown {
                    key: 0,
                    flags: 0,
                    repeat: false,
                },
                false,
            ),
            (Seen::KeyUp { key: 0, flags: 0 }, false),
        ] {
            assert_eq!(
                loose.next(talk(), seen, ours, ms(10)),
                (loose, Pass::Keep),
                "{seen:?}"
            );
        }
    }

    #[test]
    fn a_switched_off_tap_ends_the_hold() {
        let (hold, pass) = START.next(talk(), Seen::ListenerOff, false, ms(10));
        assert_eq!((hold, pass), (Hold::Over(End::Off), Pass::Keep));
    }

    #[test]
    fn the_watch_ends_at_once_when_the_hold_does() {
        let state = Mutex::new(Guard {
            hold: START,
            dropped: 0,
        });
        let (over, wait) = mpsc::channel::<()>();
        drop(over);
        let start = Instant::now();
        watch(&state, &CFRunLoop::get_current(), start, &wait);
        assert!(start.elapsed() < LOOK, "{:?}", start.elapsed());
    }

    static PANICKED: AtomicBool = AtomicBool::new(false);

    fn told(held: Held) {
        PANICKED.store(held.end == End::Panic, Ordering::Relaxed);
    }

    #[test]
    fn a_hold_that_panics_is_told_and_the_next_press_starts_one() {
        let busy = Busy::take(told);
        assert!(busy.is_some());
        assert!(Busy::take(told).is_none(), "one hold at a time");
        let ran = thread::spawn(move || {
            let _busy = busy;
            panic::resume_unwind(Box::new("the hold failed"));
        })
        .join();
        assert!(ran.is_err());
        assert!(PANICKED.load(Ordering::Relaxed));
        assert!(Busy::take(told).is_some());
    }
}
