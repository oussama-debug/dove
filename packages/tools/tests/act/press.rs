use anyhow::Result;
use dove_contract::live::{ActKind, ElementId};
use dove_tools::act::Press;
use dove_tools::registry::Unplanned;

use crate::plan;
use crate::support::{HEADING, SEND};

#[test]
fn presses_what_offers_a_press() -> Result<()> {
    let planned = plan(&Press, &format!(r#"{{"element":{SEND}}}"#))?;
    assert_eq!(
        planned,
        Ok(ActKind::Press {
            element: ElementId::new(SEND)
        })
    );
    Ok(())
}

#[test]
fn never_presses_plain_text_or_what_is_gone() -> Result<()> {
    assert_eq!(
        plan(&Press, &format!(r#"{{"element":{HEADING}}}"#))?,
        Err(Unplanned::Invalid)
    );
    assert_eq!(plan(&Press, r#"{"element":404}"#)?, Err(Unplanned::Gone));
    assert_eq!(plan(&Press, r#"{"element":"1"}"#)?, Err(Unplanned::Invalid));
    assert_eq!(
        plan(&Press, r#"{"element":1,"x":3}"#)?,
        Err(Unplanned::Invalid)
    );
    Ok(())
}
