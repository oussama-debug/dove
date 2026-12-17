use serde::{Deserialize, Serialize};
use specta::Type;
use uuid::Uuid;

use crate::ParseError;
use crate::value::ShortText;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(try_from = "String")]
#[specta(type = String)]
pub struct RunId(Uuid);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(try_from = "String")]
#[specta(type = String)]
pub struct ApprovalId(Uuid);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(try_from = "String")]
#[specta(type = String)]
pub struct QuestionId(Uuid);

macro_rules! from_uuid {
    ($($id:ident),+) => {$(
        impl $id {
            pub const fn new(id: Uuid) -> Self {
                Self(id)
            }

            pub const fn get(self) -> Uuid {
                self.0
            }
        }
    )+};
}

from_uuid!(RunId, ApprovalId, QuestionId);

fn hyphenated(value: &str) -> Result<Uuid, ParseError> {
    let id = Uuid::try_parse(value).map_err(|_| ParseError::Id)?;
    let mut buffer = Uuid::encode_buffer();
    if *id.hyphenated().encode_lower(&mut buffer) == *value {
        Ok(id)
    } else {
        Err(ParseError::Id)
    }
}

impl TryFrom<String> for RunId {
    type Error = ParseError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        hyphenated(&value).map(Self)
    }
}

impl TryFrom<String> for ApprovalId {
    type Error = ParseError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        hyphenated(&value).map(Self)
    }
}

impl TryFrom<String> for QuestionId {
    type Error = ParseError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        hyphenated(&value).map(Self)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(transparent)]
pub struct StepId(u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(transparent)]
pub struct WindowId(u32);

macro_rules! number {
    ($($id:ident),+) => {$(
        impl $id {
            pub const fn new(raw: u32) -> Self {
                Self(raw)
            }

            pub const fn get(self) -> u32 {
                self.0
            }
        }
    )+};
}

number!(StepId, WindowId);

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(try_from = "String")]
#[specta(type = String)]
pub struct ProviderId(String);

impl TryFrom<String> for ProviderId {
    type Error = ParseError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        let word = |part: &str| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
        };
        if value.len() <= 32 && value.split('-').all(word) {
            Ok(Self(value))
        } else {
            Err(ParseError::ProviderId)
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(try_from = "String")]
#[specta(type = String)]
pub struct AppId(String);

impl AppId {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for AppId {
    type Error = ParseError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        let allowed = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'.' || byte == b'-';
        if (1..=255).contains(&value.len()) && value.bytes().all(allowed) {
            Ok(Self(value))
        } else {
            Err(ParseError::AppId)
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct App {
    pub id: AppId,
    pub name: ShortText,
}
