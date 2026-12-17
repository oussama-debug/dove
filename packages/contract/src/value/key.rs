use serde::{Deserialize, Deserializer, Serialize, de::Error as _};
use specta::Type;

use crate::ParseError;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct Modifiers {
    pub command: bool,
    pub option: bool,
    pub control: bool,
    pub shift: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct KeyChord {
    #[serde(deserialize_with = "command_option_or_control")]
    #[specta(type = Modifiers)]
    pub modifiers: Modifiers,
    pub key: Key,
}

fn command_option_or_control<'de, D: Deserializer<'de>>(input: D) -> Result<Modifiers, D::Error> {
    let held = Modifiers::deserialize(input)?;
    if held.command || held.option || held.control {
        Ok(held)
    } else {
        Err(D::Error::custom(ParseError::Modifiers))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum NamedKey {
    Return,
    Tab,
    Escape,
    Space,
    Delete,
    ForwardDelete,
    ArrowUp,
    ArrowDown,
    ArrowLeft,
    ArrowRight,
    Home,
    End,
    PageUp,
    PageDown,
}

impl NamedKey {
    pub const ALL: [Self; 14] = [
        Self::Return,
        Self::Tab,
        Self::Escape,
        Self::Space,
        Self::Delete,
        Self::ForwardDelete,
        Self::ArrowUp,
        Self::ArrowDown,
        Self::ArrowLeft,
        Self::ArrowRight,
        Self::Home,
        Self::End,
        Self::PageUp,
        Self::PageDown,
    ];

    /// The snake_case name used on the wire.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Return => "return",
            Self::Tab => "tab",
            Self::Escape => "escape",
            Self::Space => "space",
            Self::Delete => "delete",
            Self::ForwardDelete => "forward_delete",
            Self::ArrowUp => "arrow_up",
            Self::ArrowDown => "arrow_down",
            Self::ArrowLeft => "arrow_left",
            Self::ArrowRight => "arrow_right",
            Self::Home => "home",
            Self::End => "end",
            Self::PageUp => "page_up",
            Self::PageDown => "page_down",
        }
    }
}

/// One key: a character, or a named key. On the wire it is the character or the snake_case name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(try_from = "String", into = "String")]
#[specta(type = String)]
pub struct Key(KeyKind);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum KeyKind {
    /// A letter is held in lower case: it means the key, without Shift.
    Character(char),
    Named(NamedKey),
}

impl Key {
    pub const fn named(key: NamedKey) -> Self {
        Self(KeyKind::Named(key))
    }

    /// Refuses whitespace and control characters; folds a letter to lower case.
    pub fn character(character: char) -> Result<Self, ParseError> {
        if character.is_whitespace() || character.is_control() {
            return Err(ParseError::Key);
        }
        let mut lower = character.to_lowercase();
        let folded = match (lower.next(), lower.next()) {
            (Some(one), None) => one,
            _ => character,
        };
        Ok(Self(KeyKind::Character(folded)))
    }

    pub const fn kind(self) -> KeyKind {
        self.0
    }
}

impl TryFrom<String> for Key {
    type Error = ParseError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        if let Some(named) = NamedKey::ALL.into_iter().find(|key| key.name() == value) {
            return Ok(Self::named(named));
        }
        let mut characters = value.chars();
        match (characters.next(), characters.next()) {
            (Some(one), None) => Self::character(one),
            _ => Err(ParseError::Key),
        }
    }
}

impl From<Key> for String {
    fn from(key: Key) -> Self {
        match key.0 {
            KeyKind::Character(character) => character.to_string(),
            KeyKind::Named(named) => named.name().to_owned(),
        }
    }
}
