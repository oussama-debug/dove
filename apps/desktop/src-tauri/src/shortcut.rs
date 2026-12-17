//! The talk shortcut. The shell only says when it went down and up; the bar page decides what that means.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use dove_contract::value::{self, Key, KeyChord, KeyKind, NamedKey};
use serde::Serialize;
use tauri::plugin::TauriPlugin;
use tauri::{AppHandle, Emitter as _, Wry};
use tauri_plugin_global_shortcut::{
    Builder, Code, GlobalShortcutExt as _, Modifiers, Shortcut, ShortcutState,
};

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
enum State {
    Pressed,
    Released,
    /// Another app holds the talk shortcut, or it cannot be registered, so it never reaches us.
    Taken,
}

/// Sent to the bar as `shortcut`: `{ "state": "pressed" | "released" | "taken", "at_ms": <ms since 1970> }`.
#[derive(Clone, Copy, Debug, Serialize)]
struct Said {
    state: State,
    at_ms: u64,
}

/// What to do with a release the shortcut reported, looked at again every [`LOOK`] while it waits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Release {
    /// The key is still down, so the release is not real yet.
    Wait,
    /// The key is up: tell the page.
    Up,
    /// A new press came while waiting; the page hears that press instead.
    Again,
    /// Down for [`LIMIT`]: tell the page anyway, so a key read as down for ever cannot keep it listening.
    Limit,
}

impl Release {
    const fn name(self) -> &'static str {
        match self {
            Self::Wait => "wait",
            Self::Up => "up",
            Self::Again => "again",
            Self::Limit => "limit",
        }
    }
}

/// How often a release is looked at again while the key is still down.
const LOOK: Duration = Duration::from_millis(20);

/// The longest a release waits for the key, which is also the longest one press can hold.
const LIMIT: Duration = Duration::from_secs(60);

/// Counts presses, so a wait for the key to come up knows a new press ended it.
static PRESSES: AtomicU64 = AtomicU64::new(0);

/// Set once the talk shortcut is registered: until then a press of it goes elsewhere.
static OURS: AtomicBool = AtomicBool::new(false);

fn release(down: bool, pressed_again: bool, waited: Duration) -> Release {
    if pressed_again {
        Release::Again
    } else if !down {
        Release::Up
    } else if waited >= LIMIT {
        Release::Limit
    } else {
        Release::Wait
    }
}

/// `main_key_down` says whether Space is physically down now: a release can come while it still is.
/// `pressed` keeps the key's events from other apps until it is up, whatever comes up first.
pub fn plugin(
    main_key_down: fn() -> bool,
    pressed: impl Fn() + Send + Sync + 'static,
) -> TauriPlugin<Wry> {
    Builder::new()
        .with_handler(move |app, _, event| match event.state() {
            ShortcutState::Pressed => {
                pressed();
                PRESSES.fetch_add(1, Ordering::Relaxed);
                crate::panel::pressed(app);
                crate::pressed(say(app, State::Pressed));
            }
            ShortcutState::Released => released(app, main_key_down),
        })
        .build()
}

/// Tells the page only once the key is up; a release while it is still down waits for it.
fn released(app: &AppHandle, main_key_down: fn() -> bool) {
    if release(main_key_down(), false, Duration::ZERO) == Release::Up {
        return let_go(app);
    }
    let (app, press, from) = (app.clone(), PRESSES.load(Ordering::Relaxed), Instant::now());
    thread::spawn(move || {
        loop {
            thread::sleep(LOOK);
            let pressed_again = PRESSES.load(Ordering::Relaxed) != press;
            let now = release(main_key_down(), pressed_again, from.elapsed());
            if now == Release::Wait {
                continue;
            }
            crate::append(
                "timings.log",
                &format!(
                    "step false_release ms={} end={}",
                    from.elapsed().as_millis(),
                    now.name()
                ),
            );
            if now != Release::Again {
                let_go(&app);
            }
            return;
        }
    });
}

fn let_go(app: &AppHandle) {
    say(app, State::Released);
    crate::released();
}

/// The shortcut `register` takes, as the island and the tooltip write it.
pub const KEYS: &str = "⌥Space";

/// The talk shortcut: `register` takes it, and the adapters that must know it.
pub const TALK: KeyChord = KeyChord {
    modifiers: value::Modifiers {
        command: false,
        option: true,
        control: false,
        shift: false,
    },
    key: Key::named(NamedKey::Space),
};

/// Whether the talk shortcut is registered to this app now.
pub fn ours() -> bool {
    OURS.load(Ordering::Acquire)
}

/// The talk shortcut as the global shortcut plugin takes it. A character key has no fixed key to
/// register, so it gets none.
fn shortcut(talk: &KeyChord) -> Option<Shortcut> {
    let held = talk.modifiers;
    let modifiers = [
        (held.shift, Modifiers::SHIFT),
        (held.control, Modifiers::CONTROL),
        (held.option, Modifiers::ALT),
        (held.command, Modifiers::SUPER),
    ]
    .into_iter()
    .filter_map(|(on, flag)| on.then_some(flag))
    .fold(Modifiers::empty(), |all, flag| all | flag);
    let code = match talk.key.kind() {
        KeyKind::Character(_) => return None,
        KeyKind::Named(NamedKey::Return) => Code::Enter,
        KeyKind::Named(NamedKey::Tab) => Code::Tab,
        KeyKind::Named(NamedKey::Escape) => Code::Escape,
        KeyKind::Named(NamedKey::Space) => Code::Space,
        KeyKind::Named(NamedKey::Delete) => Code::Backspace,
        KeyKind::Named(NamedKey::ForwardDelete) => Code::Delete,
        KeyKind::Named(NamedKey::ArrowUp) => Code::ArrowUp,
        KeyKind::Named(NamedKey::ArrowDown) => Code::ArrowDown,
        KeyKind::Named(NamedKey::ArrowLeft) => Code::ArrowLeft,
        KeyKind::Named(NamedKey::ArrowRight) => Code::ArrowRight,
        KeyKind::Named(NamedKey::Home) => Code::Home,
        KeyKind::Named(NamedKey::End) => Code::End,
        KeyKind::Named(NamedKey::PageUp) => Code::PageUp,
        KeyKind::Named(NamedKey::PageDown) => Code::PageDown,
    };
    Some(Shortcut::new(Some(modifiers), code))
}

/// Called once the bar page listens, so a taken shortcut is not said to nobody.
pub fn register(app: &AppHandle) {
    let Some(talk) = shortcut(&TALK) else {
        crate::log("the talk shortcut has no fixed key to register");
        say(app, State::Taken);
        return;
    };
    if app.global_shortcut().is_registered(talk) {
        return;
    }
    match app.global_shortcut().register(talk) {
        Ok(()) => OURS.store(true, Ordering::Release),
        Err(e) => {
            crate::log(&format!("the talk shortcut not registered: {e}"));
            say(app, State::Taken);
        }
    }
}

/// Returns the `at_ms` it sent.
fn say(app: &AppHandle, state: State) -> u64 {
    let at_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX));
    if let Err(e) = app.emit_to("bar", "shortcut", Said { state, at_ms }) {
        crate::log(&format!("shortcut not sent: {e}"));
    }
    match state {
        State::Pressed => crate::panel::key(app, true),
        State::Released => crate::panel::key(app, false),
        State::Taken => {}
    }
    at_ms
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use dove_contract::value::{Key, KeyChord, Modifiers as Held, NamedKey};
    use tauri_plugin_global_shortcut::{Code, Modifiers, Shortcut};

    use crate::shortcut::{Release, TALK, release, shortcut};

    const DOWN: bool = true;
    const PRESSED_AGAIN: bool = true;
    const SOON: Duration = Duration::from_millis(20);

    #[test]
    fn a_release_with_the_key_up_is_sent() {
        assert_eq!(release(!DOWN, !PRESSED_AGAIN, SOON), Release::Up);
    }

    #[test]
    fn a_release_with_the_key_still_down_waits() {
        assert_eq!(release(DOWN, !PRESSED_AGAIN, SOON), Release::Wait);
        assert_eq!(
            release(DOWN, !PRESSED_AGAIN, Duration::from_millis(59_999)),
            Release::Wait
        );
    }

    #[test]
    fn a_second_press_ends_the_wait_without_a_release() {
        assert_eq!(release(DOWN, PRESSED_AGAIN, SOON), Release::Again);
        assert_eq!(release(!DOWN, PRESSED_AGAIN, SOON), Release::Again);
    }

    #[test]
    fn after_a_minute_down_the_release_is_sent_anyway() {
        assert_eq!(
            release(DOWN, !PRESSED_AGAIN, Duration::from_secs(60)),
            Release::Limit
        );
    }

    #[test]
    fn the_talk_shortcut_is_registered_with_its_modifiers_and_key() {
        assert_eq!(
            shortcut(&TALK),
            Some(Shortcut::new(Some(Modifiers::ALT), Code::Space))
        );
        let held = Held {
            command: true,
            option: false,
            control: true,
            shift: true,
        };
        let named = KeyChord {
            modifiers: held,
            key: Key::named(NamedKey::Delete),
        };
        let all = Modifiers::SUPER | Modifiers::CONTROL | Modifiers::SHIFT;
        assert_eq!(
            shortcut(&named),
            Some(Shortcut::new(Some(all), Code::Backspace))
        );
    }

    #[test]
    fn a_character_talk_shortcut_is_not_registered() {
        let talk = KeyChord {
            modifiers: TALK.modifiers,
            key: Key::character('k').unwrap_or(TALK.key),
        };
        assert_eq!(shortcut(&talk), None);
    }
}
