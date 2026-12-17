use anyhow::Result;
use dove_contract::live::{ActKind, ElementId, Toward};
use dove_tools::act::Scroll;
use dove_tools::registry::Unplanned;

use crate::plan;
use crate::support::BODY;

#[test]
fn scrolls_what_holds_an_element() -> Result<()> {
    let planned = plan(
        &Scroll,
        &format!(r#"{{"element":{BODY},"toward":"down","points":300}}"#),
    )?;
    assert_eq!(
        planned,
        Ok(ActKind::Scroll {
            element: ElementId::new(BODY),
            toward: Toward::Down,
            points: 300
        })
    );
    Ok(())
}

#[test]
fn refuses_no_distance_too_far_a_distance_or_a_lost_element() -> Result<()> {
    let at = |points: u32| format!(r#"{{"element":{BODY},"toward":"up","points":{points}}}"#);
    assert_eq!(plan(&Scroll, &at(0))?, Err(Unplanned::Invalid));
    assert_eq!(plan(&Scroll, &at(5_001))?, Err(Unplanned::Invalid));
    assert_eq!(
        plan(&Scroll, r#"{"element":404,"toward":"up","points":10}"#)?,
        Err(Unplanned::Gone)
    );
    assert_eq!(
        plan(
            &Scroll,
            &format!(r#"{{"element":{BODY},"toward":"sideways","points":10}}"#)
        )?,
        Err(Unplanned::Invalid)
    );
    Ok(())
}
