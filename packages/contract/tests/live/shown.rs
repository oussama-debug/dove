use anyhow::Result;
use dove_contract::live::{ElementId, ElementSeen, Observation, ScreenVersion, WindowSeen};
use dove_contract::run::{Instruction, Role};
use dove_contract::value::{App, AppId, Rect, ShortText, WindowId};

const PLANTED: &str = "Lighthouse";

fn text() -> Result<ShortText> {
    Ok(ShortText::try_from(format!("{PLANTED} plans"))?)
}

#[test]
fn what_the_screen_shows_and_the_person_says_is_never_printed() -> Result<()> {
    let frame = Rect {
        x_pt: 0,
        y_pt: 0,
        width_pt: 10,
        height_pt: 10,
    };
    let window = WindowSeen {
        app: App {
            id: AppId::try_from("example.app".to_owned())?,
            name: ShortText::try_from("Editor".to_owned())?,
        },
        window: WindowId::new(1),
        title: Some(text()?),
        frame,
        focused: true,
    };
    let element = ElementSeen {
        id: ElementId::new(4),
        role: Role::Button,
        label: Some(text()?),
        frame,
        pressable: true,
        focused: false,
        selected: None,
        secret: false,
    };
    let observation = Observation {
        version: ScreenVersion::NONE.next(),
        windows: vec![window.clone()],
        elements: vec![element.clone()],
        whole: true,
    };
    let words = Instruction::try_from(format!("open {PLANTED}"))?;
    let printed = format!(
        "{observation:?} {window:?} {element:?} {:?} {words:?}",
        text()?
    );
    assert!(!printed.contains(PLANTED), "{printed}");
    assert!(printed.contains("Observation { version"), "{printed}");
    Ok(())
}
