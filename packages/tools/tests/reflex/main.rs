//! One test binary for the reflex: the phrases it knows in each language, and what the screen
//! lets it do with them.

mod phrases;
mod screen;

use anyhow::{Result, bail};
use dove_contract::live::{ElementId, ElementSeen, Observation, ScreenVersion, WindowSeen};
use dove_contract::run::Role;
use dove_contract::value::{App, AppId, Rect, ShortText, WindowId};
use dove_runtime::board::{Care, Grasp, Grasped, Reflex};
use dove_tools::reflex::Grammar;
use serde_json::Value;

/// What one grasp asks for: a tool with its arguments, or a stop.
#[derive(Debug, PartialEq)]
enum Reading {
    Call(String, Value),
    Stop,
}

fn grasp(words: &str, screen: &Observation) -> Option<Grasp> {
    Grammar::default().grasp(words, screen)
}

fn reading(words: &str, screen: &Observation) -> Result<Option<(Reading, Care)>> {
    let Some(grasp) = grasp(words, screen) else {
        return Ok(None);
    };
    let reading = match grasp.what {
        Grasped::Stop => Reading::Stop,
        Grasped::Call { tool, arguments } => Reading::Call(
            tool.as_str().to_owned(),
            serde_json::from_str(arguments.as_str())?,
        ),
    };
    Ok(Some((reading, grasp.care)))
}

fn reads_as(words: &str, screen: &Observation, expected: (Reading, Care)) -> Result<()> {
    let Some(read) = reading(words, screen)? else {
        bail!("{words:?} was not grasped");
    };
    let (reading, care) = expected;
    if read.0 != reading || read.1 != care {
        bail!("{words:?} read as {read:?}, not {reading:?} with {care:?}");
    }
    Ok(())
}

fn rect(x_pt: i32, y_pt: i32, width_pt: u32, height_pt: u32) -> Rect {
    Rect {
        x_pt,
        y_pt,
        width_pt,
        height_pt,
    }
}

fn element(id: u32, label: &str, pressable: bool, secret: bool) -> Result<ElementSeen> {
    Ok(ElementSeen {
        id: ElementId::new(id),
        role: if pressable { Role::Button } else { Role::Other },
        label: Some(ShortText::try_from(label.to_owned())?),
        frame: rect(10, 10, 100, 24),
        pressable,
        focused: false,
        selected: None,
        secret,
    })
}

/// A window with nothing focused, holding these elements.
fn screen(elements: Vec<ElementSeen>) -> Result<Observation> {
    Ok(Observation {
        version: ScreenVersion::NONE.next(),
        windows: vec![WindowSeen {
            app: App {
                id: AppId::try_from("example.app".to_owned())?,
                name: ShortText::try_from("Editor".to_owned())?,
            },
            window: WindowId::new(9),
            title: None,
            frame: rect(0, 0, 900, 700),
            focused: true,
        }],
        elements,
        whole: true,
    })
}
