use std::collections::BTreeMap;
use std::collections::btree_map::Entry;

use crate::json::{Object, Value, encode};
use crate::tools::{Refusal, Tool, decode_tool, plain};
use crate::wire;

/// Each finding links to a section of the [MCP schema](https://modelcontextprotocol.io/specification/2025-11-25/schema).
const SCHEMA: &str = "https://modelcontextprotocol.io/specification/2025-11-25/schema";

/// The hints of [ToolAnnotations](https://modelcontextprotocol.io/specification/2025-11-25/schema#toolannotations).
const HINTS: [&str; 4] = [
    "readOnlyHint",
    "destructiveHint",
    "idempotentHint",
    "openWorldHint",
];

pub fn check(listed: Vec<wire::Tool>) -> Result<String, Refusal> {
    let tools: Vec<(String, Tool)> = listed
        .into_iter()
        .map(decode_tool)
        .collect::<Result<_, _>>()?;
    let mut found = Vec::new();
    let mut described = BTreeMap::new();
    for (name, tool) in &tools {
        let mut finding = |rule: &str, section: &str, missing: String| {
            let text = |text: &str| Value::String(text.into());
            found.push(Value::Object(Object::from([
                ("rule".into(), text(rule)),
                ("tool".into(), text(name)),
                (
                    "message".into(),
                    text(&plain(&format!("{name}: {missing}"))),
                ),
                ("spec".into(), text(&format!("{SCHEMA}#{section}"))),
            ])));
        };
        let description = tool.description.as_deref().map(str::trim);
        if let Some(description) = description.filter(|text| !text.is_empty()) {
            match described.entry(description) {
                Entry::Occupied(earlier) => finding(
                    "distinct-description",
                    "tool-description",
                    format!("has the same description as {}", earlier.get()),
                ),
                Entry::Vacant(first) => drop(first.insert(name)),
            }
        }
        for parameter in undescribed(&tool.input) {
            finding(
                "parameter-description",
                "tool-inputschema",
                format!("parameter {parameter} has no description"),
            );
        }
        if tool.output.is_none() {
            finding(
                "output-schema",
                "tool-outputschema",
                "has no outputSchema".into(),
            );
        }
        if !hinted(&tool.annotations) {
            let [read_only, destructive, idempotent, open_world] = HINTS;
            let missing =
                format!("declares no {read_only}, {destructive}, {idempotent} or {open_world}");
            finding("behavior-hints", "toolannotations", missing);
        }
    }
    Ok(encode(&Value::Array(found)))
}

/// A parameter is a member of the [input schema](https://modelcontextprotocol.io/specification/2025-11-25/schema#tool-inputschema)'s [properties](https://json-schema.org/draft/2020-12/json-schema-core#section-10.3.2.1), and its [description](https://json-schema.org/draft/2020-12/json-schema-validation#section-9.1) is the schema's own.
fn undescribed(input: &Value) -> Vec<&str> {
    let Value::Object(input) = input else {
        return Vec::new();
    };
    let Some(Value::Object(properties)) = input.get("properties") else {
        return Vec::new();
    };
    let described = |schema: &Value| match schema {
        Value::Object(schema) => {
            matches!(schema.get("description"), Some(Value::String(text)) if !text.trim().is_empty())
        }
        _ => false,
    };
    let undescribed = properties.iter().filter(|(_, schema)| !described(schema));
    undescribed.map(|(name, _)| name.as_str()).collect()
}

fn hinted(annotations: &Option<Value>) -> bool {
    let Some(Value::Object(annotations)) = annotations else {
        return false;
    };
    let hint = |hint: &&str| matches!(annotations.get(*hint), Some(Value::Bool(_)));
    HINTS.iter().any(hint)
}
