use dove_contract::live::{ActKind, Arguments, ElementId, Observation, Toward};
use serde::Deserialize;
use serde_json::json;

use crate::registry::{Tool, Unplanned};
use crate::registry::{element, parse};

const MOST_POINTS: u32 = 5_000;

#[derive(Debug)]
pub struct Scroll;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Args {
    element: u32,
    toward: Way,
    points: u32,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Way {
    Up,
    Down,
    Left,
    Right,
}

impl Tool for Scroll {
    fn name(&self) -> &'static str {
        "scroll"
    }

    fn description(&self) -> &'static str {
        "Scroll what holds an element, by about this many points, as a hand on it would."
    }

    fn schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "element": { "type": "integer", "minimum": 0 },
                "toward": { "type": "string", "enum": ["up", "down", "left", "right"] },
                "points": { "type": "integer", "minimum": 1, "maximum": MOST_POINTS }
            },
            "required": ["element", "toward", "points"],
            "additionalProperties": false
        })
    }

    fn plan(&self, arguments: &Arguments, screen: &Observation) -> Result<ActKind, Unplanned> {
        let args: Args = parse(arguments)?;
        if !(1..=MOST_POINTS).contains(&args.points) {
            return Err(Unplanned::Invalid);
        }
        element(screen, args.element)?;
        let toward = match args.toward {
            Way::Up => Toward::Up,
            Way::Down => Toward::Down,
            Way::Left => Toward::Left,
            Way::Right => Toward::Right,
        };
        Ok(ActKind::Scroll {
            element: ElementId::new(args.element),
            toward,
            points: args.points,
        })
    }
}
