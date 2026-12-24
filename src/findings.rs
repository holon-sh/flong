use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};

use crate::json::{Object, Value, encode};
use crate::schema::unresolved;
use crate::tools::{Refusal, Tool, decode_listed, plain};
use crate::wire;

/// Each finding links to a section of the specification, in most cases of the [MCP schema](https://modelcontextprotocol.io/specification/2025-11-25/schema).
const SPEC: &str = "https://modelcontextprotocol.io/specification/2025-11-25";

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
        Value::Object(Object::from([
            ("rule".into(), Value::String(self.rule.into())),
            ("tool".into(), Value::String(self.tool)),
            ("message".into(), Value::String(self.message)),
            ("spec".into(), Value::String(self.spec)),
        ]))
    }
}

pub fn check(listed: Vec<wire::Tool>) -> Result<String, Refusal> {
    let found = findings(&decode_listed(listed)?);
    let found = found.into_iter().map(Finding::value).collect();
    Ok(encode(&Value::Array(found)))
}

pub fn findings(tools: &[(String, Tool)]) -> Vec<Finding> {
    let [distinct_name, resolved_reference] = DEGRADING;
    let mut found = Vec::new();
    let (mut named, mut described) = (BTreeSet::new(), BTreeMap::new());
    for (name, tool) in tools {
        let mut finding = |rule: &'static str, section: &str, missing: String| {
            found.push(Finding {
                rule,
                tool: name.clone(),
                message: plain(&format!("{name}: {missing}")),
                spec: format!("{SPEC}/{section}"),
            });
        };
        // [Tool names](https://modelcontextprotocol.io/specification/2025-11-25/server/tools#tool-names) are unique within a server.
        if !named.insert(name) {
            finding(
                distinct_name,
                "server/tools#tool-names",
                "is listed more than once".into(),
            );
        }
        for (key, section, schema) in [
            ("inputSchema", "schema#tool-inputschema", Some(&tool.input)),
            (
                "outputSchema",
                "schema#tool-outputschema",
                tool.output.as_ref(),
            ),
        ] {
            let missing = schema.map(|schema| unresolved(schema, tool.embeds));
            for reference in missing.unwrap_or_default() {
                let problem = if reference.starts_with("#/") {
                    "it does not define"
                } else {
                    "flong cannot resolve"
                };
                finding(
                    resolved_reference,
                    section,
                    format!("{key} refers to {reference}, which {problem}"),
                );
            }
        }
        let description = tool.description.as_deref().map(str::trim);
        if let Some(description) = description.filter(|text| !text.is_empty()) {
            match described.entry(description) {
                Entry::Occupied(earlier) => finding(
                    "distinct-description",
                    "schema#tool-description",
                    format!("has the same description as {}", earlier.get()),
                ),
                Entry::Vacant(first) => drop(first.insert(name)),
            }
        }
        for parameter in undescribed(&tool.input) {
            finding(
                "parameter-description",
                "schema#tool-inputschema",
                format!("parameter {parameter} has no description"),
            );
        }
        if tool.output.is_none() {
            finding(
                "output-schema",
                "schema#tool-outputschema",
                "has no outputSchema".into(),
            );
        }
        for issue in tool.hints.findings() {
            finding("behavior-hints", "schema#toolannotations", issue);
        }
    }
    found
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
