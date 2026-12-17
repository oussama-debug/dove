use std::fmt;

use serde::{Deserialize, Serialize};
use specta::Type;
use zeroize::Zeroizing;

use crate::{ParseError, is_blank};

#[derive(Deserialize, Type)]
#[serde(try_from = "String")]
#[specta(type = String)]
pub struct ApiKey(Zeroizing<String>);

impl ApiKey {
    pub fn expose(&self) -> &str {
        &self.0
    }

    pub fn ending(&self) -> KeyEnding {
        KeyEnding(self.0[self.0.len().saturating_sub(4)..].to_owned())
    }
}

impl fmt::Debug for ApiKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("ApiKey(redacted)")
    }
}

impl TryFrom<String> for ApiKey {
    type Error = ParseError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        let value = Zeroizing::new(value);
        if (16..=512).contains(&value.len()) && value.bytes().all(|byte| byte.is_ascii_graphic()) {
            Ok(Self(value))
        } else {
            Err(ParseError::ApiKey)
        }
    }
}

/// Shown live so the person can consent to the exact text; never write it to history or logs.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(try_from = "String")]
#[specta(type = String)]
pub struct ConsentText(String);

impl fmt::Debug for ConsentText {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("ConsentText(redacted)")
    }
}

impl TryFrom<String> for ConsentText {
    type Error = ParseError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        if !is_blank(&value) && value.chars().count() <= 4000 {
            Ok(Self(value))
        } else {
            Err(ParseError::ConsentText)
        }
    }
}

/// The last four characters of a saved key, for display only.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(try_from = "String")]
#[specta(type = String)]
pub struct KeyEnding(String);

impl TryFrom<String> for KeyEnding {
    type Error = ParseError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        if value.len() == 4 && value.bytes().all(|byte| byte.is_ascii_graphic()) {
            Ok(Self(value))
        } else {
            Err(ParseError::KeyEnding)
        }
    }
}
