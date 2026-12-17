use dove_contract::live::{ActKind, Arguments, Observation};
use dove_contract::value::{Rect, WindowId};
use serde::Deserialize;
use serde_json::json;

use crate::registry::parse;
use crate::registry::{Tool, Unplanned};

/// A window smaller than this is refused: it could not be read or used.
const LEAST_SIDE: u32 = 100;

#[derive(Debug)]
pub struct Arrange;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Args {
    window: u32,
    x: i32,
    y: i32,
    width: u32,
    height: u32,
}

impl Tool for Arrange {
    fn name(&self) -> &'static str {
        "arrange"
    }

    fn description(&self) -> &'static str {
        "Move and size a window, by its window id, in desktop points from the top left."
    }

    fn schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "window": { "type": "integer", "minimum": 0 },
                "x": { "type": "integer" },
                "y": { "type": "integer" },
                "width": { "type": "integer", "minimum": LEAST_SIDE },
                "height": { "type": "integer", "minimum": LEAST_SIDE }
            },
            "required": ["window", "x", "y", "width", "height"],
            "additionalProperties": false
        })
    }

    fn plan(&self, arguments: &Arguments, screen: &Observation) -> Result<ActKind, Unplanned> {
        let args: Args = parse(arguments)?;
        if args.width < LEAST_SIDE || args.height < LEAST_SIDE {
            return Err(Unplanned::Invalid);
        }
        let window = WindowId::new(args.window);
        if !screen.windows.iter().any(|seen| seen.window == window) {
            return Err(Unplanned::Gone);
        }
        Ok(ActKind::Arrange {
            window,
            frame: Rect {
                x_pt: args.x,
                y_pt: args.y,
                width_pt: args.width,
                height_pt: args.height,
            },
        })
    }
}
