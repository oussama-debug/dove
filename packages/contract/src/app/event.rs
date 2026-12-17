use serde::{Deserialize, Serialize};
use specta::Type;

use crate::ParseError;
use crate::app::{HistoryQuery, Mode, PageSize, Permission, Rules, Settings};
use crate::run::{Action, Failure, Instruction, Settlement};
use crate::value::{App, HttpsAddress, KeyEnding, ProviderId, RunId, ShortText, StepId};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "event", rename_all = "snake_case", deny_unknown_fields)]
pub enum AppEvent {
    PermissionChanged {
        permission: Permission,
        status: PermissionStatus,
    },
    ProvidersListed {
        providers: Vec<Provider>,
    },
    SettingsChanged {
        settings: Settings,
    },
    RulesChanged {
        rules: Rules,
    },
    HistoryListed {
        page: HistoryPage,
    },
    RunShown {
        detail: RunDetail,
    },
    RunDeleted {
        run: RunId,
    },
    AllRunsDeleted {},
    CommandFailed {
        failure: AppFailure,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum PermissionStatus {
    NotAsked,
    Waiting,
    Granted,
    Denied,
    RestartNeeded,
    OnButRefused,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct Provider {
    pub id: ProviderId,
    pub name: ShortText,
    pub key: KeyState,
    pub modes: Modes,
    pub retention: Retention,
    pub live_voice: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct ModeOffer {
    pub mode: Mode,
    pub model: ShortText,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct Retention {
    pub text: ShortText,
    pub address: HttpsAddress,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum KeyState {
    NotNeeded {},
    Missing {},
    Saved { ends_in: KeyEnding },
    Works { ends_in: KeyEnding },
    NotChecked { ends_in: KeyEnding },
    Refused { ends_in: KeyEnding, at_unix_s: u32 },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(try_from = "Vec<ModeOffer>")]
#[specta(type = Vec<ModeOffer>)]
pub struct Modes(Vec<ModeOffer>);

impl TryFrom<Vec<ModeOffer>> for Modes {
    type Error = ParseError;

    fn try_from(modes: Vec<ModeOffer>) -> Result<Self, Self::Error> {
        let repeated = |(at, offer): (usize, &ModeOffer)| {
            modes
                .iter()
                .take(at)
                .any(|earlier| earlier.mode == offer.mode)
        };
        if modes.is_empty() || modes.iter().enumerate().any(repeated) {
            Err(ParseError::Modes)
        } else {
            Ok(Self(modes))
        }
    }
}

/// Each run file is read on its own; one that fails is listed in `unreadable` and the rest still load.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct HistoryPage {
    pub query: Option<HistoryQuery>,
    pub size: PageSize,
    pub page: u32,
    pub total: u32,
    pub runs: Vec<RunSummary>,
    pub unreadable: Vec<UnreadableRun>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct UnreadableRun {
    pub run: RunId,
    pub started_at_unix_s: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct RunSummary {
    pub run: RunId,
    pub instruction: Instruction,
    pub started_at_unix_s: u32,
    pub outcome: RunOutcome,
    pub provider: ProviderId,
    pub mode: Mode,
    pub app: Option<App>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum RunOutcome {
    Completed { checked: bool },
    Stopped {},
    Failed { failure: Failure },
    ResultUnknown {},
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct RunDetail {
    pub summary: RunSummary,
    pub steps: Vec<StepRecord>,
}

/// Kept in history, so it holds no typed text and no labels around a target.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct StepRecord {
    pub step: StepId,
    pub action: Action,
    pub outcome: StepOutcome,
    pub worked_s: u32,
    pub waited_s: u32,
    pub asked: Option<Settlement>,
    pub added_words: Option<Instruction>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum StepOutcome {
    Done,
    NotDone,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum AppFailure {
    KeyNotSaved { provider: ProviderId },
    UnknownProvider { provider: ProviderId },
    SettingsNotSaved {},
    RunNotDeleted { run: RunId },
    RunUnreadable { run: RunId },
    RunsNotDeleted {},
    HistoryNotLoaded {},
    HistoryUnreadable {},
    ShortcutTaken { by: Option<ShortText> },
    NoLiveVoice { provider: ProviderId },
}
