use std::fmt;
use std::io;

use dove_agent::{Adapters, Agent};
use dove_contract::run::RunCommand;

use crate::engine::{Bridge, Told};

/// Starts the new engine once the shell gives it where to tell what happens.
pub type Starter = Box<dyn FnOnce(Box<dyn FnMut(Told) + Send>) -> io::Result<Bridge> + Send>;

/// What the composition root built: the old engine's adapters, or the new engine ready to start.
pub enum Built {
    Old(Adapters),
    New(Starter),
}

impl fmt::Debug for Built {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Old(_) => "Old(..)",
            Self::New(_) => "New(..)",
        })
    }
}

/// The engine the pages' commands go to.
#[derive(Debug)]
pub enum Engine {
    Old(Agent),
    New(Bridge),
}

impl Engine {
    /// # Errors
    /// Why the engine did not take the command, in words for the page's log.
    pub fn send(&self, command: RunCommand) -> Result<(), String> {
        match self {
            Self::Old(agent) => agent.send(command).map_err(|e| e.to_string()),
            Self::New(bridge) => bridge.send(command).map_err(|e| e.to_string()),
        }
    }
}
