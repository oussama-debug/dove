use dove_contract::live::{ActKind, Arguments, ElementId, Observation};
use dove_contract::run::Role;
use serde::Deserialize;
use serde_json::json;

use crate::registry::{Tool, Unplanned};
use crate::registry::{element, parse};

/// Longer text is refused rather than cut, so nothing is half written.
const MOST_CHARS: usize = 20_000;

#[derive(Debug)]
pub struct Write;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Args {
    element: u32,
    text: String,
}

impl Tool for Write {
    fn name(&self) -> &'static str {
        "write"
    }

    fn description(&self) -> &'static str {
        "Put text in a text field, in place of what it holds, by the field's element id."
    }

    fn schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "element": { "type": "integer", "minimum": 0 },
                "text": { "type": "string" }
            },
            "required": ["element", "text"],
            "additionalProperties": false
        })
    }

    fn plan(&self, arguments: &Arguments, screen: &Observation) -> Result<ActKind, Unplanned> {
        let args: Args = parse(arguments)?;
        if args.text.chars().count() > MOST_CHARS {
            return Err(Unplanned::Invalid);
        }
        let field = element(screen, args.element)?;
        if field.secret {
            return Err(Unplanned::Secret);
        }
        if field.role != Role::TextField {
            return Err(Unplanned::Invalid);
        }
        Ok(ActKind::Write {
            element: ElementId::new(args.element),
            text: args.text.into_boxed_str(),
        })
    }
}
