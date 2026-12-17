//! The model key, read from the login keychain where the person stored it. No app is trusted in
//! advance, so macOS asks the person the first time this program reads it.

use std::fmt;
use std::sync::{Mutex, MutexGuard, PoisonError};

use dove_agent::ports::{Abilities, Model, ModelError, Said, Session};
use dove_contract::value::ApiKey;
use security_framework::item::{ItemClass, ItemSearchOptions};
use security_framework::passwords::get_generic_password;

/// Where the key is kept. Settings data, so a second provider is a second place, not new code.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyPlace {
    pub service: String,
    pub account: String,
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

/// Whether a key is stored, from its attributes only: the key itself is not read, and no prompt shows.
pub fn stored(place: &KeyPlace) -> Result<bool, KeyError> {
    listed(
        ItemSearchOptions::new()
            .class(ItemClass::generic_password())
            .service(&place.service)
            .account(&place.account)
            .load_attributes(true)
            .skip_authenticated_items(true)
            .limit(1)
            .search()
            .map(|items| items.len())
            .map_err(|e| e.code()),
    )
}

/// What a search for the key's attributes means: how many items matched, or its status code.
pub fn listed(answer: Result<usize, i32>) -> Result<bool, KeyError> {
    match answer {
        Ok(count) => Ok(count > 0),
        Err(NOT_FOUND) => Ok(false),
        Err(USER_CANCELED | AUTH_FAILED) => Err(KeyError::Declined),
        Err(code) => Err(KeyError::Unreadable(code)),
    }
}

/// The key as the model asks for it: none, refused by the person, or unreadable for any other reason.
pub fn for_model(read: Result<Option<ApiKey>, KeyError>) -> Result<ApiKey, ModelError> {
    match read {
        Ok(Some(key)) => Ok(key),
        Ok(None) => Err(ModelError::NoKey),
        Err(KeyError::Declined) => Err(ModelError::KeyNotAllowed),
        Err(KeyError::NotAKey | KeyError::Unreadable(_)) => Err(ModelError::KeyUnreadable),
    }
}

/// `None` when no key is stored yet.
pub fn read(place: &KeyPlace) -> Result<Option<ApiKey>, KeyError> {
    found(get_generic_password(&place.service, &place.account).map_err(|e| e.code()))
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

/// A model provider, and where its key is kept.
#[derive(Debug)]
pub struct Provider {
    pub place: KeyPlace,
    pub model: fn(KeyPlace) -> Box<dyn Model>,
}

/// How the shell looks for a stored key: `stored`, or a stand-in in tests.
pub type Look = dyn Fn(&KeyPlace) -> Result<bool, KeyError> + Send + Sync;

/// The model of the first provider whose key is stored. Until one is found it is looked for again at
/// each key down, from the key's attributes only; once found, it is kept and never looked for again.
/// While none is found, the model takes no sound and opening gives `NoKey`, which the engine takes
/// as no model at all.
pub struct FirstStored {
    providers: Vec<Provider>,
    look: Box<Look>,
    found: Mutex<Option<Box<dyn Model>>>,
}

impl fmt::Debug for FirstStored {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("FirstStored")
    }
}

impl FirstStored {
    pub fn new(providers: Vec<Provider>, look: Box<Look>) -> Self {
        Self {
            providers,
            look,
            found: Mutex::new(None),
        }
    }

    /// The model found, looked for first while none is. A keychain that cannot be searched counts as
    /// set up, so the model's own failure says why.
    fn found(&self) -> MutexGuard<'_, Option<Box<dyn Model>>> {
        let mut found = self.found.lock().unwrap_or_else(PoisonError::into_inner);
        if found.is_none() {
            *found = self
                .providers
                .iter()
                .find(|provider| (self.look)(&provider.place) != Ok(false))
                .map(|provider| (provider.model)(provider.place.clone()));
        }
        found
    }
}

/// What a model with no key can do: nothing.
const NONE: Abilities = Abilities {
    sound: None,
    pictures: None,
    corrected_mid_answer: false,
    keeps_history: false,
    connection_lasts: None,
    kept_for: None,
};

impl Model for FirstStored {
    fn abilities(&self) -> Abilities {
        self.found()
            .as_ref()
            .map_or(NONE, |model| model.abilities())
    }

    fn open(&self, hear: Box<dyn Fn(Said) + Send + Sync>) -> Result<Box<dyn Session>, ModelError> {
        self.found()
            .as_ref()
            .map_or(Err(ModelError::NoKey), |model| model.open(hear))
    }
}
