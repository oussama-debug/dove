use dove_contract::live::{Act, Observation, Outcome, ToolCall};

use crate::act::{Arrange, KeyPress, Open, Press, Scroll, Write};
use crate::registry::Tool;

/// The tools offered to a planner.
pub struct Tools {
    list: Vec<Box<dyn Tool>>,
}

impl Tools {
    pub fn built_in() -> Self {
        Self {
            list: vec![
                Box::new(Press),
                Box::new(Write),
                Box::new(KeyPress),
                Box::new(Scroll),
                Box::new(Open),
                Box::new(Arrange),
            ],
        }
    }

    pub fn iter(&self) -> impl Iterator<Item = &dyn Tool> {
        self.list.iter().map(Box::as_ref)
    }

    /// The action a call asks for on the screen the planner saw, or the outcome of asking.
    ///
    /// # Errors
    /// The `Outcome` the call ends with when no action can be planned; nothing was sent.
    pub fn plan(&self, call: &ToolCall, screen: &Observation) -> Result<Act, Outcome> {
        let tool = self
            .iter()
            .find(|tool| tool.name() == call.tool.as_str())
            .ok_or(Outcome::Invalid)?;
        let kind = tool.plan(&call.arguments, screen)?;
        Ok(Act {
            seen: screen.version,
            kind,
        })
    }
}

impl std::fmt::Debug for Tools {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_list()
            .entries(self.iter().map(|tool| tool.name()))
            .finish()
    }
}
