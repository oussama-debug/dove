use std::collections::HashSet;

use anyhow::{Result, ensure};
use dove_contract::live::{ActKind, ElementId, Outcome, ToolName};
use dove_tools::registry::Tools;
use serde_json::Value;

use crate::support::{SEND, call, screen};

#[test]
fn every_tool_has_a_unique_valid_name_and_a_description() {
    let tools = Tools::built_in();
    let names: Vec<&str> = tools.iter().map(|tool| tool.name()).collect();
    assert_eq!(names.iter().collect::<HashSet<_>>().len(), names.len());
    assert!(names.iter().all(|name| ToolName::try_from(*name).is_ok()));
    assert!(tools.iter().all(|tool| !tool.description().is_empty()));
}

/// Strict function schemas allow no optional property and no property beyond those listed.
#[test]
fn every_schema_is_strict() -> Result<()> {
    for tool in Tools::built_in().iter() {
        let schema = tool.schema();
        let name = tool.name();
        ensure!(schema["type"] == "object", "{name}");
        ensure!(
            schema["additionalProperties"] == Value::Bool(false),
            "{name}"
        );
        let properties: HashSet<&str> = schema["properties"]
            .as_object()
            .map(|map| map.keys().map(String::as_str).collect())
            .unwrap_or_default();
        let required: HashSet<&str> = schema["required"]
            .as_array()
            .map(|list| list.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        ensure!(!properties.is_empty() && properties == required, "{name}");
    }
    Ok(())
}

#[test]
fn a_planned_action_names_the_screen_it_was_planned_on() -> Result<()> {
    let screen = screen()?;
    let act = Tools::built_in().plan(&call("press", r#"{"element":1}"#)?, &screen);
    let act = act.map_err(|outcome| anyhow::anyhow!("{outcome:?}"))?;
    ensure!(act.seen == screen.version);
    ensure!(
        act.kind
            == ActKind::Press {
                element: ElementId::new(SEND)
            }
    );
    Ok(())
}

#[test]
fn an_unknown_tool_sends_nothing() -> Result<()> {
    let planned = Tools::built_in().plan(&call("teleport", "{}")?, &screen()?);
    ensure!(planned == Err(Outcome::Invalid));
    Ok(())
}
