use dove_contract::live::{ActKind, Arguments, Observation};
use dove_contract::value::{Key, Modifiers, NamedKey};
use serde::Deserialize;
use serde_json::json;

use crate::registry::parse;
use crate::registry::{Tool, Unplanned};

#[derive(Debug)]
pub struct KeyPress;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Args {
    key: String,
    primary: bool,
    alternate: bool,
    control: bool,
    shift: bool,
}

impl Tool for KeyPress {
    fn name(&self) -> &'static str {
        "key"
    }

    fn description(&self) -> &'static str {
        "Press one key in the window with the keyboard: a single character or a named key, with or without modifiers."
    }

    fn schema(&self) -> serde_json::Value {
        let named: Vec<&str> = NamedKey::ALL.iter().map(|key| key.name()).collect();
        json!({
            "type": "object",
            "properties": {
                "key": {
                    "type": "string",
                    "description": format!("One character, or one of: {}", named.join(", "))
                },
                "primary": {
                    "type": "boolean",
                    "description": "The modifier most shortcuts use, as in copy and paste"
                },
                "alternate": {
                    "type": "boolean",
                    "description": "The modifier that types a key's alternate character"
                },
                "control": { "type": "boolean" },
                "shift": { "type": "boolean" }
            },
            "required": ["key", "primary", "alternate", "control", "shift"],
            "additionalProperties": false
        })
    }

    fn plan(&self, arguments: &Arguments, _screen: &Observation) -> Result<ActKind, Unplanned> {
        let args: Args = parse(arguments)?;
        let key = Key::try_from(args.key).map_err(|_| Unplanned::Invalid)?;
        Ok(ActKind::Key {
            key,
            modifiers: Modifiers {
                command: args.primary,
                option: args.alternate,
                control: args.control,
                shift: args.shift,
            },
        })
    }
}
