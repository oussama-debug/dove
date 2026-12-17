use anyhow::Result;
use dove_contract::live::ActKind;
use dove_contract::value::{Rect, WindowId};
use dove_tools::act::Arrange;
use dove_tools::registry::Unplanned;

use crate::plan;
use crate::support::WINDOW;

#[test]
fn moves_and_sizes_a_window_on_the_screen() -> Result<()> {
    let planned = plan(
        &Arrange,
        &format!(r#"{{"window":{WINDOW},"x":-1200,"y":40,"width":800,"height":600}}"#),
    )?;
    assert_eq!(
        planned,
        Ok(ActKind::Arrange {
            window: WindowId::new(WINDOW),
            frame: Rect {
                x_pt: -1200,
                y_pt: 40,
                width_pt: 800,
                height_pt: 600
            }
        })
    );
    Ok(())
}

#[test]
fn refuses_a_window_too_small_or_not_on_the_screen() -> Result<()> {
    assert_eq!(
        plan(
            &Arrange,
            &format!(r#"{{"window":{WINDOW},"x":0,"y":0,"width":20,"height":600}}"#)
        )?,
        Err(Unplanned::Invalid)
    );
    assert_eq!(
        plan(
            &Arrange,
            r#"{"window":404,"x":0,"y":0,"width":800,"height":600}"#
        )?,
        Err(Unplanned::Gone)
    );
    Ok(())
}
