use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};

use crate::hints;
use crate::json::{Object, Value, encode};
use crate::schema::unresolved;
use crate::tools::{Refusal, Tool, decode_listed, plain};
use crate::wire;

/// Each finding links to a section of the [MCP schema](https://modelcontextprotocol.io/specification/2025-11-25/schema).
const SCHEMA: &str = "https://modelcontextprotocol.io/specification/2025-11-25/schema";
/// The rule that [tool names](https://modelcontextprotocol.io/specification/2025-11-25/server/tools#tool-names) are unique within a server.
const TOOL_NAMES: &str =
    "https://modelcontextprotocol.io/specification/2025-11-25/server/tools#tool-names";

/// The rules of the findings `generate` reads past: it keeps the first tool
/// of a name, and types a reference to nothing as loosely as the keywords
/// beside it allow.
pub const DEGRADING: [&str; 2] = ["distinct-name", "resolved-reference"];

pub struct Finding {
    pub rule: &'static str,
    tool: String,
    pub message: String,
    spec: String,
}

impl Finding {
    fn value(self) -> Value {
        let text = |text: String| Value::String(text);
        Value::Object(Object::from([
            ("rule".into(), text(self.rule.into())),
            ("tool".into(), text(self.tool)),
            ("message".into(), text(self.message)),
            ("spec".into(), text(self.spec)),
        ]))
    }
}

/// The findings of the tools as listed, tool by tool.
pub fn findings(tools: &[(String, Tool)]) -> Vec<Finding> {
    let [distinct_name, resolved_reference] = DEGRADING;
    let schema = |section: &str| format!("{SCHEMA}#{section}");
    let mut found = Vec::new();
    let (mut named, mut described) = (BTreeSet::new(), BTreeMap::new());
    for (name, tool) in tools {
        let mut finding = |rule: &'static str, spec: String, missing: &str| {
            found.push(Finding {
                rule,
                tool: name.clone(),
                message: plain(&format!("{name}: {missing}")),
                spec,
            });
        };
        if !named.insert(name) {
            finding(distinct_name, TOOL_NAMES.into(), "is listed more than once");
        }
        let schemas = [
            ("inputSchema", "tool-inputschema", Some(&tool.input)),
            ("outputSchema", "tool-outputschema", tool.output.as_ref()),
        ];
        for (key, section, value) in schemas {
            for reference in value.map(unresolved).unwrap_or_default() {
                let missing = format!("{key} refers to {reference}, which it does not define");
                finding(resolved_reference, schema(section), &missing);
            }
        }
        let description = tool.description.as_deref().map(str::trim);
        if let Some(description) = description.filter(|text| !text.is_empty()) {
            match described.entry(description) {
                Entry::Occupied(earlier) => finding(
                    "distinct-description",
                    schema("tool-description"),
                    &format!("has the same description as {}", earlier.get()),
                ),
                Entry::Vacant(first) => drop(first.insert(name)),
            }
        }
        for parameter in undescribed(&tool.input) {
            finding(
                "parameter-description",
                schema("tool-inputschema"),
                &format!("parameter {parameter} has no description"),
            );
        }
        if tool.output.is_none() {
            finding(
                "output-schema",
                schema("tool-outputschema"),
                "has no outputSchema",
            );
        }
        if !tool.hints.any() {
            let [read_only, destructive, idempotent, open_world] = hints::names();
            let missing =
                format!("declares no {read_only}, {destructive}, {idempotent} or {open_world}");
            finding("behavior-hints", schema("toolannotations"), &missing);
        }
    }
    found
}

pub fn check(listed: Vec<wire::Tool>) -> Result<String, Refusal> {
    let found = findings(&decode_listed(listed)?)
        .into_iter()
        .map(Finding::value);
    Ok(encode(&Value::Array(found.collect())))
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
