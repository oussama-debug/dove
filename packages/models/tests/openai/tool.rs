//! Schemas checked by the strict-mode rules of the structured outputs guide.

use anyhow::Result;
use dove_contract::live::ToolName;
use dove_models::openai::{FunctionTool, NotStrict};
use serde_json::{Value, json};

fn tool(parameters: Value) -> Result<Result<FunctionTool, NotStrict>> {
    Ok(FunctionTool::new(
        ToolName::try_from("press")?,
        "Press.",
        parameters,
    ))
}

#[test]
fn a_strict_schema_with_nested_objects_and_nullable_fields_is_taken() -> Result<()> {
    let parameters = json!({
        "type": "object",
        "properties": {
            "note": { "type": ["string", "null"] },
            "steps": {
                "type": "array",
                "items": {
                    "type": "object",
                    "properties": { "x": { "type": "integer" } },
                    "required": ["x"],
                    "additionalProperties": false,
                },
            },
            "target": { "anyOf": [{ "type": "integer" }, { "$ref": "#/$defs/place" }] },
        },
        "required": ["note", "steps", "target"],
        "additionalProperties": false,
        "$defs": {
            "place": {
                "type": "object",
                "properties": { "x": { "type": "integer" }, "y": { "type": "integer" } },
                "required": ["x", "y"],
                "additionalProperties": false,
            },
        },
    });
    assert!(tool(parameters)?.is_ok());
    Ok(())
}

fn refused(cases: Vec<(Value, NotStrict)>) -> Result<()> {
    for (parameters, expected) in cases {
        let shown = parameters.to_string();
        assert_eq!(tool(parameters)?.err(), Some(expected), "{shown}");
    }
    Ok(())
}

#[test]
fn an_open_object_anywhere_is_refused_with_its_place() -> Result<()> {
    let open = |at: &str| NotStrict::Open { at: at.to_owned() };
    refused(vec![
        (json!({ "anyOf": [{ "type": "object" }] }), NotStrict::Root),
        (json!({ "type": "string" }), NotStrict::Root),
        (json!({ "type": "object", "properties": {} }), open("#")),
        (
            json!({
                "type": "object",
                "properties": { "steps": { "type": "array", "items": { "type": "object", "properties": {} } } },
                "required": ["steps"],
                "additionalProperties": false,
            }),
            open("#/properties/steps/items"),
        ),
        (
            json!({
                "type": "object",
                "properties": {},
                "additionalProperties": false,
                "$defs": { "place": { "type": "object", "additionalProperties": true } },
            }),
            open("#/$defs/place"),
        ),
    ])
}

#[test]
fn an_optional_field_or_an_unsupported_keyword_is_refused_with_its_place() -> Result<()> {
    refused(vec![
        (
            json!({
                "type": "object",
                "properties": { "x": { "type": "integer" }, "note": { "type": "string" } },
                "required": ["x"],
                "additionalProperties": false,
            }),
            NotStrict::Optional {
                at: "#".to_owned(),
                property: "note".to_owned(),
            },
        ),
        (
            json!({
                "type": "object",
                "properties": { "x": { "anyOf": [{ "allOf": [] }] } },
                "required": ["x"],
                "additionalProperties": false,
            }),
            NotStrict::Unsupported {
                at: "#/properties/x/anyOf/0".to_owned(),
                keyword: "allOf",
            },
        ),
    ])
}
