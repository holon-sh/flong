use std::collections::BTreeMap;
use std::collections::btree_map::Entry;

use crate::hints;
use crate::json::{Object, Value, encode};
use crate::schema::unresolved;
use crate::tools::{Refusal, Tool, decode_tool, plain};
use crate::wire;

/// Each finding links to a section of the [MCP schema](https://modelcontextprotocol.io/specification/2025-11-25/schema),
const SCHEMA: &str = "https://modelcontextprotocol.io/specification/2025-11-25/schema";
/// or to the rule that [tool names](https://modelcontextprotocol.io/specification/2025-11-25/server/tools#tool-names) are unique within a server.
const TOOL_NAMES: &str =
    "https://modelcontextprotocol.io/specification/2025-11-25/server/tools#tool-names";

/// The rules of the findings `generate` reads past: it keeps the first tool
/// of a name, and types a reference to nothing as loosely as the keywords
/// beside it allow.
pub const DEGRADING: [&str; 2] = ["distinct-name", "resolved-reference"];

pub struct Finding {
    rule: &'static str,
    tool: String,
    pub message: String,
    spec: String,
}

impl Finding {
    fn new(rule: &'static str, tool: &str, missing: &str, spec: String) -> Finding {
        Finding {
            rule,
            tool: tool.into(),
            message: plain(&format!("{tool}: {missing}")),
            spec,
        }
    }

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

/// The findings, for each tool as listed, of what `generate` cannot type as
/// the server wrote it: a name listed before, and references to nothing.
pub fn degraded(tools: &[(String, Tool)]) -> Vec<Vec<Finding>> {
    let mut first: BTreeMap<&str, &Tool> = BTreeMap::new();
    let mut found = Vec::with_capacity(tools.len());
    for (name, tool) in tools {
        if let Some(&first) = first.get(name.as_str()) {
            let missing = match first == tool {
                true => "is listed more than once",
                false => "is listed more than once, with different definitions",
            };
            found.push(vec![Finding::new(
                "distinct-name",
                name,
                missing,
                TOOL_NAMES.into(),
            )]);
            continue;
        }
        first.insert(name, tool);
        let schemas = [
            ("inputSchema", Some(&tool.input)),
            ("outputSchema", tool.output.as_ref()),
        ];
        let mut unresolved_in = Vec::new();
        for (key, schema) in schemas {
            for reference in schema.map(unresolved).unwrap_or_default() {
                let missing = format!("{key} refers to {reference}, which it does not define");
                let spec = format!("{SCHEMA}#tool-{}", key.to_lowercase());
                unresolved_in.push(Finding::new("resolved-reference", name, &missing, spec));
            }
        }
        found.push(unresolved_in);
    }
    found
}

pub fn check(listed: Vec<wire::Tool>) -> Result<String, Refusal> {
    let tools: Vec<(String, Tool)> = listed
        .into_iter()
        .map(decode_tool)
        .collect::<Result<_, _>>()?;
    let mut found = Vec::new();
    let mut described = BTreeMap::new();
    for ((name, tool), degraded) in tools.iter().zip(degraded(&tools)) {
        found.extend(degraded.into_iter().map(Finding::value));
        let mut finding = |rule: &'static str, section: &str, missing: String| {
            let spec = format!("{SCHEMA}#{section}");
            found.push(Finding::new(rule, name, &missing, spec).value());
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
        if !tool.hints.any() {
            let [read_only, destructive, idempotent, open_world] = hints::names();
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
