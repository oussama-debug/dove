use std::time::{Duration, Instant};

use core_graphics::event::{CGEvent, CGEventFlags, EventField};
use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};
use dove_agent::ports::ActError;
use dove_contract::live::{NotSent, Outcome, Refusal};
use dove_contract::value::{Key, KeyKind, Modifiers};
use objc2_app_kit::NSWorkspace;

use crate::apps::bundle_of;
use crate::apps::rules::is_excluded;
use crate::hands::check::failed;
use crate::input::keys::{code, may_type};
use crate::input::{OnMain, layout, within};
use crate::pointer::OUR_MARK;
use crate::takeover::secure_holder;

/// How long reading the keyboard layout may wait for the main thread.
const MAIN_WAIT: Duration = Duration::from_secs(2);

const NO_MODIFIERS: Modifiers = Modifiers {
    command: false,
    option: false,
    control: false,
    shift: false,
};

/// A key, with its modifiers, to the app in front, which gives it to its window with the keyboard.
/// The person's own keyboard and the pointer are left alone.
pub(crate) fn key(
    on_main: &OnMain,
    key: Key,
    modifiers: Modifiers,
    by: Instant,
) -> Result<(), Outcome> {
    let pid = NSWorkspace::sharedWorkspace()
        .frontmostApplication()
        .map(|front| front.processIdentifier())
        .ok_or(Outcome::NotSent(NotSent::Gone))?;
    may_get_keys(pid)?;
    let code = code_of(on_main, key.kind())?;
    if Instant::now() >= by {
        return Err(Outcome::NotSent(NotSent::TimedOut));
    }
    post_key(pid, code, modifiers).map_err(failed)
}

/// Keys go to an app that may be touched, never ours, and never past secure typing another app holds.
pub(crate) fn may_get_keys(pid: i32) -> Result<(), Outcome> {
    let ours = u32::try_from(pid).is_ok_and(|pid| pid == std::process::id());
    if ours || bundle_of(pid).is_none_or(|bundle| is_excluded(&bundle)) {
        return Err(Outcome::Refused(Refusal::NeverTouched));
    }
    may_type(false, secure_holder(), pid).map_err(|_| Outcome::Refused(Refusal::Secret))
}

/// The key code of `kind`; a character is looked up in the keyboard layout, which only the main
/// thread reads. A character no single key types is an act that does not fit.
fn code_of(on_main: &OnMain, kind: KeyKind) -> Result<u16, Outcome> {
    let layout = match kind {
        KeyKind::Named(_) => Vec::new(),
        KeyKind::Character(_) => within(on_main, MAIN_WAIT, || Ok(layout())).map_err(failed)?,
    };
    code(kind, &layout).map_err(|_| Outcome::Invalid)
}

/// Selects all a field holds, so what is typed next replaces it.
pub(crate) fn select_all(on_main: &OnMain, pid: i32) -> Result<(), Outcome> {
    let all = code_of(on_main, KeyKind::Character('a'))?;
    let command = Modifiers {
        command: true,
        ..NO_MODIFIERS
    };
    post_key(pid, all, command).map_err(failed)
}

/// The flags a key event carries for `modifiers`, and no others: a modifier the person holds does
/// not ride on it.
pub(crate) fn flags(modifiers: Modifiers) -> CGEventFlags {
    [
        (modifiers.command, CGEventFlags::CGEventFlagCommand),
        (modifiers.option, CGEventFlags::CGEventFlagAlternate),
        (modifiers.control, CGEventFlags::CGEventFlagControl),
        (modifiers.shift, CGEventFlags::CGEventFlagShift),
    ]
    .into_iter()
    .filter(|(on, _)| *on)
    .fold(CGEventFlags::CGEventFlagNull, |all, (_, flag)| all | flag)
}

fn post_key(pid: i32, code: u16, modifiers: Modifiers) -> Result<(), ActError> {
    let [down, up] = events(|source, down| CGEvent::new_keyboard_event(source, code, down))?;
    for event in [&down, &up] {
        event.set_flags(flags(modifiers));
        event.set_integer_value_field(EventField::EVENT_SOURCE_USER_DATA, OUR_MARK);
        event.post_to_pid(pid);
    }
    Ok(())
}

/// Types `text` into the window with the keyboard in the app `pid`, as one key carrying it.
pub(crate) fn post_text(pid: i32, text: &str) -> Result<(), ActError> {
    let [down, up] = events(|source, down| CGEvent::new_keyboard_event(source, 0, down))?;
    for event in [&down, &up] {
        event.set_string(text);
        event.set_flags(CGEventFlags::CGEventFlagNull);
        event.set_integer_value_field(EventField::EVENT_SOURCE_USER_DATA, OUR_MARK);
        event.post_to_pid(pid);
    }
    Ok(())
}

/// A key's down and up from a private source, both made before either is sent, so a down never
/// goes without its up.
fn events(
    make: impl Fn(CGEventSource, bool) -> Result<CGEvent, ()>,
) -> Result<[CGEvent; 2], ActError> {
    let source =
        CGEventSource::new(CGEventSourceStateID::Private).map_err(|()| ActError::Refused)?;
    let down = make(source.clone(), true).map_err(|()| ActError::Refused)?;
    let up = make(source, false).map_err(|()| ActError::Refused)?;
    Ok([down, up])
}

#[cfg(test)]
mod tests {
    use core_graphics::event::CGEventFlags;
    use dove_contract::value::Modifiers;

    use crate::hands::keys::{NO_MODIFIERS, flags};

    #[test]
    fn a_key_carries_exactly_the_modifiers_asked() {
        assert_eq!(flags(NO_MODIFIERS), CGEventFlags::CGEventFlagNull);
        let shortcut = Modifiers {
            command: true,
            shift: true,
            ..NO_MODIFIERS
        };
        assert_eq!(
            flags(shortcut),
            CGEventFlags::CGEventFlagCommand | CGEventFlags::CGEventFlagShift
        );
        let option = Modifiers {
            option: true,
            control: true,
            ..NO_MODIFIERS
        };
        assert_eq!(
            flags(option),
            CGEventFlags::CGEventFlagAlternate | CGEventFlags::CGEventFlagControl
        );
    }
}
