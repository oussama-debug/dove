use dove_contract::live::{Arguments, ToolName};

#[test]
fn tool_names_are_lowercase_words() {
    assert!(ToolName::try_from("press_element").is_ok());
    assert!(ToolName::try_from("Press").is_err());
    assert!(ToolName::try_from("press-element").is_err());
    assert!(ToolName::try_from("").is_err());
    assert!(ToolName::try_from("a".repeat(65).as_str()).is_err());
}

#[test]
fn arguments_are_one_bounded_object() {
    assert!(Arguments::try_from(r#"{"element":12}"#).is_ok());
    assert!(Arguments::try_from(" {} ").is_ok());
    assert!(Arguments::try_from("[1]").is_err());
    assert!(Arguments::try_from("{").is_err());
    let huge = format!(r#"{{"text":"{}"}}"#, "a".repeat(Arguments::MOST_BYTES));
    assert!(Arguments::try_from(huge.as_str()).is_err());
}

#[test]
fn debug_shows_the_size_and_never_the_words() -> Result<(), dove_contract::ParseError> {
    let arguments = Arguments::try_from(r#"{"text":"my secret plan"}"#)?;
    let shown = format!("{arguments:?}");
    assert_eq!(shown, "Arguments(25 bytes)");
    assert!(!shown.contains("secret"));
    Ok(())
}
