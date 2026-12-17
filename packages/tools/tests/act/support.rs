use anyhow::Result;
use dove_contract::live::{
    Arguments, CallId, ElementId, ElementSeen, Observation, ScreenVersion, ToolCall, ToolName,
    WindowSeen,
};
use dove_contract::run::Role;
use dove_contract::value::{App, AppId, Rect, ShortText, WindowId};

pub const SEND: u32 = 1;
pub const BODY: u32 = 2;
pub const PASSWORD: u32 = 3;
pub const HEADING: u32 = 4;
pub const WINDOW: u32 = 9;

fn element(id: u32, role: Role, label: &str, pressable: bool, secret: bool) -> Result<ElementSeen> {
    Ok(ElementSeen {
        id: ElementId::new(id),
        role,
        label: Some(ShortText::try_from(label.to_owned())?),
        frame: Rect {
            x_pt: 10,
            y_pt: 10,
            width_pt: 100,
            height_pt: 24,
        },
        pressable,
        focused: false,
        selected: None,
        secret,
    })
}

/// A message window with a send button, a body field, a password field and a plain heading.
pub fn screen() -> Result<Observation> {
    Ok(Observation {
        version: ScreenVersion::NONE.next().next(),
        windows: vec![WindowSeen {
            app: App {
                id: AppId::try_from("example.app".to_owned())?,
                name: ShortText::try_from("Editor".to_owned())?,
            },
            window: WindowId::new(WINDOW),
            title: Some(ShortText::try_from("New message".to_owned())?),
            frame: Rect {
                x_pt: 0,
                y_pt: 0,
                width_pt: 900,
                height_pt: 700,
            },
            focused: true,
        }],
        elements: vec![
            element(SEND, Role::Button, "Send", true, false)?,
            element(BODY, Role::TextField, "Message", true, false)?,
            element(PASSWORD, Role::TextField, "Password", true, true)?,
            element(HEADING, Role::Other, "New message", false, false)?,
        ],
        whole: true,
    })
}

pub fn call(tool: &str, arguments: &str) -> Result<ToolCall> {
    Ok(ToolCall {
        id: CallId::try_from("call_1")?,
        tool: ToolName::try_from(tool)?,
        arguments: Arguments::try_from(arguments)?,
    })
}
