use serde::{Deserialize, Serialize};
use specta::Type;

use crate::value::{App, ApprovalId, Around, ConsentText, KeyChord, Rect, ShortText, WindowId};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct Approval {
    pub id: ApprovalId,
    pub asked_at_unix_s: u32,
    pub expires_at_unix_s: Option<u32>,
    pub act: Act,
    pub people: Option<u32>,
    pub can_undo: Option<bool>,
    pub warning: Option<Warning>,
}

/// Set by dove's own rules, never by the model.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum Warning {
    AddressNotNamed,
    CarriesFileText,
    RunsDownloadedCode,
}

/// What pressing a label with an ask word does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum Consequence {
    Send,
    Pay,
    Delete,
    Install,
    /// Quits, closes or signs out.
    Leave,
}

/// Names and amounts come from what dove's rules read on the screen, never from the model; missing means they could not be read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Act {
    Send {
        place: Place,
        to: Option<ShortText>,
        words: Option<ConsentText>,
    },
    Delete {
        place: Place,
        what: Option<ShortText>,
    },
    Pay {
        place: Place,
        amount: Option<ShortText>,
        to: Option<ShortText>,
    },
    Install {
        place: Place,
        command: ConsentText,
    },
    OpenAddress {
        place: Place,
        address: ConsentText,
    },
    Shortcut {
        place: Place,
        keys: KeyChord,
    },
    ProviderSafetyCheck {
        code: String,
        message: String,
    },
    Unknown {
        place: Place,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct Place {
    pub app: App,
    pub window: WindowId,
    pub target: Target,
    pub around: Around,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct Target {
    pub role: Role,
    pub label: Option<String>,
    pub bounds: Rect,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Button,
    Link,
    MenuItem,
    Tab,
    TextField,
    Checkbox,
    /// An item of a list, table or tree.
    Row,
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum Settlement {
    Allowed,
    Denied,
    Expired,
    Changed,
}
