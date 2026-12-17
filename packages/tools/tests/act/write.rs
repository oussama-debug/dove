use anyhow::Result;
use dove_contract::live::{ActKind, ElementId};
use dove_tools::act::Write;
use dove_tools::registry::Unplanned;

use crate::plan;
use crate::support::{BODY, PASSWORD, SEND};

#[test]
fn writes_into_a_field() -> Result<()> {
    let planned = plan(
        &Write,
        &format!(r#"{{"element":{BODY},"text":"See you at 6"}}"#),
    )?;
    assert_eq!(
        planned,
        Ok(ActKind::Write {
            element: ElementId::new(BODY),
            text: "See you at 6".into()
        })
    );
    Ok(())
}

#[test]
fn never_writes_into_a_hidden_field() -> Result<()> {
    let planned = plan(
        &Write,
        &format!(r#"{{"element":{PASSWORD},"text":"hunter2"}}"#),
    )?;
    assert_eq!(planned, Err(Unplanned::Secret));
    Ok(())
}

#[test]
fn writes_only_into_a_text_field() -> Result<()> {
    let planned = plan(&Write, &format!(r#"{{"element":{SEND},"text":"Hi"}}"#))?;
    assert_eq!(planned, Err(Unplanned::Invalid));
    Ok(())
}

#[test]
fn refuses_text_too_long_to_write_whole() -> Result<()> {
    let text = "a".repeat(20_001);
    let planned = plan(&Write, &format!(r#"{{"element":{BODY},"text":"{text}"}}"#))?;
    assert_eq!(planned, Err(Unplanned::Invalid));
    Ok(())
}

#[test]
fn shows_the_length_of_written_text_never_the_words() {
    let act = ActKind::Write {
        element: ElementId::new(BODY),
        text: "my private note".into(),
    };
    let shown = format!("{act:?}");
    assert!(shown.contains("chars: 15"));
    assert!(!shown.contains("private"));
}
