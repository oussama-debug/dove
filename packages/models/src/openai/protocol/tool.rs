//! Our tools as strict function tools, so the model's arguments always fit their schema. A schema
//! strict mode would refuse is refused here, before any request carries it.

use dove_contract::live::ToolName;
use serde::{Serialize, Serializer};
use serde_json::{Map, Value};

#[derive(Debug, Serialize)]
#[serde(tag = "type", rename = "function")]
pub struct FunctionTool {
    #[serde(serialize_with = "name")]
    name: ToolName,
    description: Box<str>,
    strict: bool,
    parameters: Value,
}

impl FunctionTool {
    /// # Errors
    /// `NotStrict` names the first part of the schema that strict mode does not take.
    pub fn new(name: ToolName, description: &str, parameters: Value) -> Result<Self, NotStrict> {
        if !parameters.as_object().is_some_and(is_object) {
            return Err(NotStrict::Root);
        }
        check(&parameters, "#")?;
        Ok(Self {
            name,
            description: description.into(),
            strict: true,
            parameters,
        })
    }
}

fn name<S: Serializer>(name: &ToolName, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(name.as_str())
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum NotStrict {
    #[error("the parameters must be one object schema")]
    Root,
    #[error("the object at {at} must set additionalProperties to false")]
    Open { at: String },
    #[error("the object at {at} must list {property} as required; make it nullable instead")]
    Optional { at: String, property: String },
    #[error("{keyword} at {at} is not supported in strict mode")]
    Unsupported { at: String, keyword: &'static str },
}

const UNSUPPORTED: [&str; 7] = [
    "allOf",
    "not",
    "dependentRequired",
    "dependentSchemas",
    "if",
    "then",
    "else",
];

fn check(schema: &Value, at: &str) -> Result<(), NotStrict> {
    let Some(fields) = schema.as_object() else {
        return Ok(());
    };
    if let Some(keyword) = UNSUPPORTED.into_iter().find(|k| fields.contains_key(*k)) {
        return Err(NotStrict::Unsupported {
            at: at.to_owned(),
            keyword,
        });
    }
    if is_object(fields) {
        closed(fields, at)?;
    }
    children(fields)
        .into_iter()
        .try_for_each(|(path, child)| check(child, &format!("{at}/{path}")))
}

fn is_object(fields: &Map<String, Value>) -> bool {
    let typed = match fields.get("type") {
        Some(Value::String(kind)) => kind == "object",
        Some(Value::Array(kinds)) => kinds.iter().any(|kind| kind == "object"),
        _ => false,
    };
    typed || fields.contains_key("properties")
}

fn closed(fields: &Map<String, Value>, at: &str) -> Result<(), NotStrict> {
    if fields.get("additionalProperties") != Some(&Value::Bool(false)) {
        return Err(NotStrict::Open { at: at.to_owned() });
    }
    let required: Vec<&str> = fields
        .get("required")
        .and_then(Value::as_array)
        .map(|names| names.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let properties = fields.get("properties").and_then(Value::as_object);
    match properties.and_then(|p| p.keys().find(|key| !required.contains(&key.as_str()))) {
        Some(property) => Err(NotStrict::Optional {
            at: at.to_owned(),
            property: property.to_owned(),
        }),
        None => Ok(()),
    }
}

fn children(fields: &Map<String, Value>) -> Vec<(String, &Value)> {
    let mut children = Vec::new();
    for group in ["properties", "$defs", "definitions"] {
        if let Some(members) = fields.get(group).and_then(Value::as_object) {
            children.extend(members.iter().map(|(key, v)| (format!("{group}/{key}"), v)));
        }
    }
    if let Some(items) = fields.get("items") {
        children.push(("items".to_owned(), items));
    }
    if let Some(options) = fields.get("anyOf").and_then(Value::as_array) {
        children.extend(
            options
                .iter()
                .enumerate()
                .map(|(i, v)| (format!("anyOf/{i}"), v)),
        );
    }
    children
}
