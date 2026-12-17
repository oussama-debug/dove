use dove_contract::live::{ActKind, Arguments, ElementId, Observation};
use serde::Deserialize;
use serde_json::json;

use crate::registry::{Tool, Unplanned};
use crate::registry::{element, parse};

#[derive(Debug)]
pub struct Press;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Args {
    element: u32,
}

impl Tool for Press {
    fn name(&self) -> &'static str {
        "press"
    }

    fn description(&self) -> &'static str {
        "Press a button, link, tab, row, menu item or checkbox on the screen, by its element id."
    }

    fn schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": { "element": { "type": "integer", "minimum": 0 } },
            "required": ["element"],
            "additionalProperties": false
        })
    }

    fn plan(&self, arguments: &Arguments, screen: &Observation) -> Result<ActKind, Unplanned> {
        let args: Args = parse(arguments)?;
        let target = element(screen, args.element)?;
        if !target.pressable {
            return Err(Unplanned::Invalid);
        }
        Ok(ActKind::Press {
            element: ElementId::new(args.element),
        })
    }
}
