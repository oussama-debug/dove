use anyhow::Result;
use dove_contract::live::ActKind;
use dove_contract::value::ShortText;
use dove_tools::act::Open;
use dove_tools::registry::Unplanned;

use crate::plan;

#[test]
fn opens_an_app_by_the_name_given() -> Result<()> {
    assert_eq!(
        plan(&Open, r#"{"app":" Editor "}"#)?,
        Ok(ActKind::Open {
            app: ShortText::try_from("Editor".to_owned())?
        })
    );
    Ok(())
}

#[test]
fn refuses_a_blank_name() -> Result<()> {
    assert_eq!(plan(&Open, r#"{"app":"   "}"#)?, Err(Unplanned::Invalid));
    Ok(())
}
