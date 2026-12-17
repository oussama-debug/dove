use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::run::Consequence;
use crate::value::{ApiKey, App, KeyChord, ProviderId, RunId, ShortText};
use crate::{ParseError, trimmed_within};

#[derive(Debug, Deserialize, Type)]
#[serde(tag = "command", rename_all = "snake_case", deny_unknown_fields)]
pub enum AppCommand {
    Permissions {},
    RequestPermission {
        permission: Permission,
    },
    /// Opens the settings page where speech recognition is turned on.
    OpenSpeechSettings {},
    Providers {},
    Settings {},
    UpdateSettings {
        settings: Settings,
    },
    Rules {},
    UpdateRules {
        rules: Rules,
    },
    SetKey {
        provider: ProviderId,
        key: ApiKey,
    },
    CheckKey {
        provider: ProviderId,
    },
    RemoveKey {
        provider: ProviderId,
    },
    History {
        query: Option<HistoryQuery>,
        size: PageSize,
        page: u32,
    },
    ShowRun {
        run: RunId,
    },
    DeleteRun {
        run: RunId,
    },
    DeleteAllRuns {},
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum Permission {
    ScreenRecording,
    Accessibility,
    InputMonitoring,
    Microphone,
    SpeechRecognition,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    Fast,
    Balanced,
    Careful,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    pub provider: ProviderId,
    pub mode: Mode,
    pub halo: Option<Rgb>,
    pub open_at_login: bool,
    pub live_voice: bool,
    pub press_twice: bool,
    pub shortcut: KeyChord,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct Rgb {
    pub red: u8,
    pub green: u8,
    pub blue: u8,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct Rules {
    pub excluded_apps: Vec<App>,
    pub newline_apps: Vec<App>,
    /// Menu titles, at any depth, whose commands are never listed for a model: they hold the person's
    /// own pages and files.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub private_menus: Vec<ShortText>,
    /// Typing into these apps asks first. An entry here, and in `excluded_apps`, also covers every app
    /// whose id starts with it, such as its helpers.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ask_before_typing: Vec<App>,
    /// Words that make pressing a label ask first, by language. Every list counts, whatever language a
    /// label is in, so a list can only add a question.
    pub ask_words: AskWords,
    pub acts: Acts,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(try_from = "BTreeMap<ShortText, Vec<AskWord>>")]
#[specta(type = BTreeMap<ShortText, Vec<AskWord>>)]
pub struct AskWords(BTreeMap<ShortText, Vec<AskWord>>);

impl AskWords {
    pub fn lists(&self) -> &BTreeMap<ShortText, Vec<AskWord>> {
        &self.0
    }
}

impl TryFrom<BTreeMap<ShortText, Vec<AskWord>>> for AskWords {
    type Error = ParseError;

    fn try_from(lists: BTreeMap<ShortText, Vec<AskWord>>) -> Result<Self, Self::Error> {
        if !lists.is_empty() && lists.values().all(|words| !words.is_empty()) {
            Ok(Self(lists))
        } else {
            Err(ParseError::AskWords)
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct AskWord {
    /// Folded as a label is: lowercase, no accents, words joined by one space.
    pub words: ShortText,
    pub risk: Consequence,
}

/// Every kind of act goes unasked by default: the person may set a kind to ask first or never.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct Acts {
    /// Scrolling.
    pub read_and_scroll: FreeChoice,
    /// Pressing a link, menu item, tab, text field or row, or a button or element of unknown role whose
    /// first word says it is harmless, and pressing any checkbox, since it changes a setting.
    pub links_tabs_menus: FreeChoice,
    /// A shortcut the person said by name, such as "go back".
    pub safe_shortcuts: FreeChoice,
    /// Pressing a label with a send word or one the model says sends, Return outside a search field, a
    /// line break typed outside `newline_apps`, and anything typed or searched after a password in the
    /// same run.
    pub send: FreeChoice,
    /// Pressing a label with a delete word, or one the model says deletes.
    pub delete: FreeChoice,
    /// Pressing a label with a pay word, or one the model says pays.
    pub pay: FreeChoice,
    /// Pressing a label with an install word or one the model says installs, and typing into a terminal.
    pub install_or_terminal: FreeChoice,
    /// Pressing a label with a leave word: quitting, closing or signing out.
    pub other_shortcuts: FreeChoice,
    /// Pressing an element with no label, or a button or element of unknown role whose words do not say
    /// it is harmless.
    pub unreadable_button: FreeChoice,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum FreeChoice {
    Allow,
    Ask,
    Never,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(try_from = "u8", into = "u8")]
#[specta(type = u8)]
pub enum PageSize {
    Ten,
    Twenty,
    Fifty,
}

impl TryFrom<u8> for PageSize {
    type Error = ParseError;

    fn try_from(size: u8) -> Result<Self, Self::Error> {
        match size {
            10 => Ok(Self::Ten),
            20 => Ok(Self::Twenty),
            50 => Ok(Self::Fifty),
            _ => Err(ParseError::PageSize),
        }
    }
}

impl From<PageSize> for u8 {
    fn from(size: PageSize) -> Self {
        match size {
            PageSize::Ten => 10,
            PageSize::Twenty => 20,
            PageSize::Fifty => 50,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(try_from = "String")]
#[specta(type = String)]
pub struct HistoryQuery(String);

impl HistoryQuery {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for HistoryQuery {
    type Error = ParseError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        trimmed_within(&value, 200)
            .map(Self)
            .ok_or(ParseError::HistoryQuery)
    }
}
