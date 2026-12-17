use anyhow::Result;
use dove_contract::live::ActKind;
use dove_contract::value::{Key, Modifiers, NamedKey};
use dove_tools::act::KeyPress;
use dove_tools::registry::{Tool, Unplanned};

use crate::plan;

const NONE: &str = r#""primary":false,"alternate":false,"control":false,"shift":false"#;

#[test]
fn presses_a_named_key_or_a_character_with_modifiers() -> Result<()> {
    assert_eq!(
        plan(&KeyPress, &format!(r#"{{"key":"return",{NONE}}}"#))?,
        Ok(ActKind::Key {
            key: Key::named(NamedKey::Return),
            modifiers: Modifiers {
                command: false,
                option: false,
                control: false,
                shift: false
            }
        })
    );
    let save = plan(
        &KeyPress,
        r#"{"key":"S","primary":true,"alternate":false,"control":false,"shift":false}"#,
    )?;
    let Ok(ActKind::Key { key, modifiers }) = save else {
        anyhow::bail!("{save:?}");
    };
    assert_eq!(key, Key::character('s')?);
    assert!(modifiers.command);
    Ok(())
}

#[test]
fn refuses_a_word_or_a_missing_modifier() -> Result<()> {
    assert_eq!(
        plan(&KeyPress, &format!(r#"{{"key":"enter key",{NONE}}}"#))?,
        Err(Unplanned::Invalid)
    );
    assert_eq!(plan(&KeyPress, r#"{"key":"a"}"#)?, Err(Unplanned::Invalid));
    Ok(())
}

#[test]
fn the_schema_names_modifiers_by_what_they_do_on_any_computer() {
    let schema = KeyPress.schema().to_string();
    assert!(schema.contains("\"primary\"") && schema.contains("\"alternate\""));
    assert!(!schema.contains("command") && !schema.contains("option"));
}

#[test]
fn the_alternate_modifier_is_the_one_that_types_another_character() -> Result<()> {
    let planned = plan(
        &KeyPress,
        r#"{"key":"e","primary":false,"alternate":true,"control":false,"shift":false}"#,
    )?;
    let Ok(ActKind::Key { modifiers, .. }) = planned else {
        anyhow::bail!("{planned:?}");
    };
    assert!(modifiers.option && !modifiers.command);
    Ok(())
}
