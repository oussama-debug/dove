//! Only how a keychain answer is read; no test touches the keychain.

use dove_desktop_gpui::compose::keys::{KeyError, found};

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
