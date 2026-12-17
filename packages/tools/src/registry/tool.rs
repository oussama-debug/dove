use dove_contract::live::{
    ActKind, Arguments, ElementId, ElementSeen, NotSent, Observation, Outcome, Refusal,
};
use serde::de::DeserializeOwned;

/// One tool. Its arguments are parsed strictly; a tool never guesses what a planner meant.
pub trait Tool: Send + Sync {
    fn name(&self) -> &'static str;
    fn description(&self) -> &'static str;
    /// A strict JSON Schema: every property required, no other property allowed.
    fn schema(&self) -> serde_json::Value;
    /// # Errors
    /// `Unplanned` when the arguments do not fit, or the screen no longer shows what they name.
    fn plan(&self, arguments: &Arguments, screen: &Observation) -> Result<ActKind, Unplanned>;
}

/// Why a call became no action.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unplanned {
    /// The arguments do not fit the tool's schema, or ask for something the target cannot do.
    Invalid,
    /// What the arguments name is not on the screen the planner saw.
    Gone,
    /// It would write into a field that hides what it holds.
    Secret,
}

impl From<Unplanned> for Outcome {
    fn from(unplanned: Unplanned) -> Self {
        match unplanned {
            Unplanned::Invalid => Self::Invalid,
            Unplanned::Gone => Self::NotSent(NotSent::Gone),
            Unplanned::Secret => Self::Refused(Refusal::Secret),
        }
    }
}

pub(crate) fn parse<T: DeserializeOwned>(arguments: &Arguments) -> Result<T, Unplanned> {
    serde_json::from_str(arguments.as_str()).map_err(|_| Unplanned::Invalid)
}

pub(crate) fn element(screen: &Observation, raw: u32) -> Result<&ElementSeen, Unplanned> {
    screen.element(ElementId::new(raw)).ok_or(Unplanned::Gone)
}
