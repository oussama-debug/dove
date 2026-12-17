use serde::{Deserialize, Serialize};
use specta::Type;

use crate::{ParseError, trimmed_within};

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, Type)]
#[serde(try_from = "String")]
#[specta(type = String)]
pub struct ShortText(String);

impl ShortText {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for ShortText {
    type Error = ParseError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        trimmed_within(&value, 200)
            .map(Self)
            .ok_or(ParseError::ShortText)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(try_from = "Vec<ShortText>")]
#[specta(type = Vec<ShortText>)]
pub struct Around(Vec<ShortText>);

impl Around {
    pub const fn none() -> Self {
        Self(Vec::new())
    }

    pub fn labels(&self) -> &[ShortText] {
        &self.0
    }
}

impl TryFrom<Vec<ShortText>> for Around {
    type Error = ParseError;

    fn try_from(labels: Vec<ShortText>) -> Result<Self, Self::Error> {
        if labels.len() <= 4 {
            Ok(Self(labels))
        } else {
            Err(ParseError::Around)
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(try_from = "Vec<ShortText>")]
#[specta(type = Vec<ShortText>)]
pub struct Choices(Vec<ShortText>);

impl TryFrom<Vec<ShortText>> for Choices {
    type Error = ParseError;

    fn try_from(choices: Vec<ShortText>) -> Result<Self, Self::Error> {
        if matches!(choices.len(), 0 | 2..=4) {
            Ok(Self(choices))
        } else {
            Err(ParseError::Choices)
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(try_from = "String")]
#[specta(type = String)]
pub struct HttpsAddress(String);

impl TryFrom<String> for HttpsAddress {
    type Error = ParseError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        let host_starts = value
            .strip_prefix("https://")
            .and_then(|rest| rest.bytes().next())
            .is_some_and(|byte| !b"/?#".contains(&byte));
        if host_starts && value.len() <= 2048 && value.bytes().all(|byte| byte.is_ascii_graphic()) {
            Ok(Self(value))
        } else {
            Err(ParseError::HttpsAddress)
        }
    }
}

/// Short text is read off the screen or said by the person, so only its size is shown.
impl std::fmt::Debug for ShortText {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "ShortText({} bytes)", self.0.len())
    }
}
