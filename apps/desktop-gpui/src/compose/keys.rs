//! The providers' keys, read from the login keychain where the person stored them. No app is trusted
//! in advance, so macOS asks the person the first time this program reads one.

use dove_contract::value::ApiKey;
use security_framework::passwords::get_generic_password;

/// Where a key is kept. Settings data, so a second provider is a second place, not new code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyPlace {
    pub service: &'static str,
    pub account: &'static str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum KeyError {
    #[error("reading the key was not allowed")]
    Declined,
    #[error("the stored item is not a key")]
    NotAKey,
    #[error("the keychain could not be read (status {0})")]
    Unreadable(i32),
}

const NOT_FOUND: i32 = -25300;
const USER_CANCELED: i32 = -128;
const AUTH_FAILED: i32 = -25293;

/// `None` when no key is stored yet.
pub fn read(place: KeyPlace) -> Result<Option<ApiKey>, KeyError> {
    found(get_generic_password(place.service, place.account).map_err(|e| e.code()))
}

/// What a keychain answer means, from its bytes or its status code.
pub fn found(answer: Result<Vec<u8>, i32>) -> Result<Option<ApiKey>, KeyError> {
    match answer {
        Ok(bytes) => {
            let text = String::from_utf8(bytes).map_err(|_| KeyError::NotAKey)?;
            ApiKey::try_from(text)
                .map(Some)
                .map_err(|_| KeyError::NotAKey)
        }
        Err(NOT_FOUND) => Ok(None),
        Err(USER_CANCELED | AUTH_FAILED) => Err(KeyError::Declined),
        Err(code) => Err(KeyError::Unreadable(code)),
    }
}
