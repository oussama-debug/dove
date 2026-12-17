use dove_contract::live::{ActKind, Arguments, Observation};
use dove_contract::value::ShortText;
use serde::Deserialize;
use serde_json::json;

use crate::registry::parse;
use crate::registry::{Tool, Unplanned};

#[derive(Debug)]
pub struct Open;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Args {
    app: String,
}

impl Tool for Open {
    fn name(&self) -> &'static str {
        "open"
    }

    fn description(&self) -> &'static str {
        "Bring an app forward by its name, opening it if it is not running."
    }

    fn schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": { "app": { "type": "string", "minLength": 1, "maxLength": 200 } },
            "required": ["app"],
            "additionalProperties": false
        })
    }

    fn plan(&self, arguments: &Arguments, _screen: &Observation) -> Result<ActKind, Unplanned> {
        let args: Args = parse(arguments)?;
        let app = ShortText::try_from(args.app).map_err(|_| Unplanned::Invalid)?;
        Ok(ActKind::Open { app })
    }
}
