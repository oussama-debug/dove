use std::time::Instant;

use axuielement::{AXError, AXUIElement};
use dove_agent::ports::{ActError, ElementKind, ReadError};
use dove_contract::live::{NotSent, Outcome, Refusal};

use crate::elements::act_from_read;
use crate::elements::read::ask;
use crate::elements::rules::{call_timeout, press_error};
use crate::hands::check::failed;
use crate::hands::keys::{may_get_keys, post_text, select_all};
use crate::input::OnMain;
use crate::input::keys::type_in;

/// Puts `text` in the field in place of what it holds: through its value when the app lets it be
/// set, else by giving it the keyboard and typing. A field that hides what it holds is the
/// person's alone.
pub(crate) fn write(
    on_main: &OnMain,
    field: &AXUIElement,
    text: &str,
    by: Instant,
) -> Result<(), Outcome> {
    if hides(field, by)? {
        return Err(Outcome::Refused(Refusal::Secret));
    }
    match ask(field, by, |field| field.is_attribute_settable("AXValue")) {
        Ok(true) => {
            return send(field, by, |field| {
                field.set_string_attribute("AXValue", text)
            });
        }
        Ok(false) | Err(ReadError::Gone | ReadError::Refused) => {}
        Err(error) => return Err(failed(act_from_read(error))),
    }
    type_into(on_main, field, text, by)
}

fn hides(field: &AXUIElement, by: Instant) -> Result<bool, Outcome> {
    let subrole = ask(field, by, |field| field.string_attribute("AXSubrole"))
        .map_err(|error| failed(act_from_read(error)))?;
    Ok(subrole.as_deref() == Some("AXSecureTextField"))
}

/// One change sent to the app; no answer then means it may have happened.
fn send(
    field: &AXUIElement,
    by: Instant,
    change: impl FnOnce(&AXUIElement) -> Result<(), AXError>,
) -> Result<(), Outcome> {
    let seconds = call_timeout(by, Instant::now()).ok_or(Outcome::NotSent(NotSent::TimedOut))?;
    field
        .set_timeout(seconds)
        .map_err(|error| failed(press_error(&error)))?;
    change(field).map_err(|error| failed(press_error(&error)))
}

/// Gives the field the keyboard, selects what it holds, and types over it, checking before each
/// piece that the field still has the keyboard. Once a piece went in, a failure may have left
/// some of the text.
fn type_into(
    on_main: &OnMain,
    field: &AXUIElement,
    text: &str,
    by: Instant,
) -> Result<(), Outcome> {
    let pid = field.pid().map_err(|_| Outcome::NotSent(NotSent::Gone))?;
    may_get_keys(pid)?;
    send(field, by, |field| {
        field.set_bool_attribute("AXFocused", true)
    })?;
    has_keys(field, by).map_err(failed)?;
    select_all(on_main, pid)?;
    let mut sent = false;
    let typed = type_in(
        text,
        ElementKind::Plain,
        || has_keys(field, by),
        |piece| {
            post_text(pid, piece)?;
            sent = true;
            Ok(())
        },
    );
    match typed {
        Ok(()) => Ok(()),
        Err(_) if sent => Err(Outcome::Unanswered),
        Err(error) => Err(failed(error)),
    }
}

fn has_keys(field: &AXUIElement, by: Instant) -> Result<(), ActError> {
    match ask(field, by, |field| field.bool_attribute("AXFocused")) {
        Ok(Some(true)) => Ok(()),
        Ok(Some(false) | None) => Err(ActError::Changed),
        Err(error) => Err(act_from_read(error)),
    }
}
