//! One test binary for the tools, a file for each tool.

mod support;

mod arrange;
mod key;
mod open;
mod press;
mod scroll;
mod write;

use anyhow::Result;
use dove_contract::live::ActKind;
use dove_tools::registry::{Tool, Unplanned};

/// Plans a call of `tool` with `arguments` on the shared screen.
fn plan(tool: &dyn Tool, arguments: &str) -> Result<Result<ActKind, Unplanned>> {
    let call = support::call(tool.name(), arguments)?;
    Ok(tool.plan(&call.arguments, &support::screen()?))
}
