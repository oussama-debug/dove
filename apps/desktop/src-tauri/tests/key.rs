//! Only how a keychain answer is read; no test touches the keychain.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use dove_agent::ports::{
    Abilities, CallId, Model, ModelError, Outcome, Said, Screen, Session, SoundFormat, Turn,
};
use dove_desktop::key::{FirstStored, KeyError, KeyPlace, Provider, for_model, found, listed};

const NOT_FOUND: i32 = -25300;
const USER_CANCELED: i32 = -128;
const AUTH_FAILED: i32 = -25293;

#[test]
fn a_missing_item_means_no_key_yet() {
    assert!(matches!(found(Err(NOT_FOUND)), Ok(None)));
}

#[test]
fn a_stored_key_is_read() {
    let stored = b"made-up-key-0123456789".to_vec();
    let Ok(Some(key)) = found(Ok(stored)) else {
        panic!("not read")
    };
    assert_eq!(key.expose(), "made-up-key-0123456789");
}

#[test]
fn saying_no_to_the_keychain_is_its_own_answer() {
    assert_eq!(found(Err(USER_CANCELED)).err(), Some(KeyError::Declined));
    assert_eq!(found(Err(AUTH_FAILED)).err(), Some(KeyError::Declined));
}

#[test]
fn an_item_that_is_not_a_key_or_any_other_failure_is_an_error() {
    assert_eq!(found(Ok(b"short".to_vec())).err(), Some(KeyError::NotAKey));
    assert_eq!(found(Ok(vec![0xff; 20])).err(), Some(KeyError::NotAKey));
    assert_eq!(found(Err(-1)).err(), Some(KeyError::Unreadable(-1)));
}

#[test]
fn a_provider_is_set_up_when_its_key_is_listed() {
    assert_eq!(listed(Ok(1)), Ok(true));
    assert_eq!(listed(Ok(0)), Ok(false));
    assert_eq!(listed(Err(NOT_FOUND)), Ok(false));
    assert_eq!(listed(Err(USER_CANCELED)), Err(KeyError::Declined));
    assert_eq!(listed(Err(-1)), Err(KeyError::Unreadable(-1)));
}

#[test]
fn the_model_hears_no_key_not_allowed_or_unreadable() {
    assert_eq!(for_model(Ok(None)).err(), Some(ModelError::NoKey));
    assert_eq!(
        for_model(Err(KeyError::Declined)).err(),
        Some(ModelError::KeyNotAllowed)
    );
    assert_eq!(
        for_model(Err(KeyError::NotAKey)).err(),
        Some(ModelError::KeyUnreadable)
    );
    assert_eq!(
        for_model(Err(KeyError::Unreadable(-1))).err(),
        Some(ModelError::KeyUnreadable)
    );
    let Ok(Some(key)) = found(Ok(b"made-up-key-0123456789".to_vec())) else {
        panic!("not read")
    };
    assert!(for_model(Ok(Some(key))).is_ok());
}

/// Hears sound, and opens a session that does nothing.
struct Hears;

struct Quiet;

impl Session for Quiet {
    fn send(&mut self, _: Turn) -> Result<(), ModelError> {
        Ok(())
    }

    fn settle(&mut self, _: CallId, _: Outcome, _: Option<Screen>) -> Result<(), ModelError> {
        Ok(())
    }

    fn cancel(&mut self) {}
}

impl Model for Hears {
    fn abilities(&self) -> Abilities {
        Abilities {
            sound: Some(SoundFormat { rate_hz: 16_000 }),
            pictures: None,
            corrected_mid_answer: false,
            keeps_history: false,
            connection_lasts: None,
            kept_for: None,
        }
    }

    fn open(&self, _: Box<dyn Fn(Said) + Send + Sync>) -> Result<Box<dyn Session>, ModelError> {
        Ok(Box::new(Quiet))
    }
}

#[test]
fn a_key_stored_while_running_is_found_at_the_next_key_down_and_then_never_looked_for() {
    let (stored, looks) = (
        Arc::new(AtomicBool::new(false)),
        Arc::new(AtomicUsize::new(0)),
    );
    let (now, counted) = (Arc::clone(&stored), Arc::clone(&looks));
    let place = KeyPlace {
        service: "example.service".to_owned(),
        account: "example".to_owned(),
    };
    let model = FirstStored::new(
        vec![Provider {
            place,
            model: |_| Box::new(Hears),
        }],
        Box::new(move |_| {
            counted.fetch_add(1, Ordering::Relaxed);
            Ok(now.load(Ordering::Relaxed))
        }),
    );
    let ignore = || Box::new(|_: Said| {}) as Box<dyn Fn(Said) + Send + Sync>;
    assert_eq!(model.abilities().sound, None);
    assert_eq!(model.open(ignore()).err(), Some(ModelError::NoKey));
    stored.store(true, Ordering::Relaxed);
    assert!(
        model.abilities().sound.is_some(),
        "found at the next key down"
    );
    assert!(model.open(ignore()).is_ok());
    let after = looks.load(Ordering::Relaxed);
    assert!(model.abilities().sound.is_some());
    assert_eq!(
        looks.load(Ordering::Relaxed),
        after,
        "no more looks once found"
    );
}

#[test]
fn a_keychain_that_cannot_be_searched_counts_as_set_up_so_its_failure_is_said() {
    let place = KeyPlace {
        service: "example.service".to_owned(),
        account: "example".to_owned(),
    };
    let model = FirstStored::new(
        vec![Provider {
            place,
            model: |_| Box::new(Hears),
        }],
        Box::new(|_| Err(KeyError::Unreadable(-1))),
    );
    assert!(model.abilities().sound.is_some());
}
