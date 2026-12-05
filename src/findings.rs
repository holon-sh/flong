use std::collections::BTreeMap;
use std::collections::btree_map::Entry;

use crate::json::{Value, quoted};
use crate::tools::{Refusal, Tool, decode_tool};
use crate::wire;

pub struct Finding {
    tool: String,
    rule: Rule,
}

enum Rule {
    ParameterDescription { parameter: String },
    BehaviorHints,
    OutputSchema,
    DistinctDescription { earlier: String },
}

pub fn check(listed: Vec<wire::Tool>) -> Result<Vec<Finding>, Refusal> {
    let mut tools = Vec::with_capacity(listed.len());
    for tool in listed {
        tools.push(decode_tool(tool)?);
    }
    Ok(findings(&tools))
}

fn findings(tools: &[(String, Tool)]) -> Vec<Finding> {
    let mut found = Vec::new();
    let mut described: BTreeMap<&str, &String> = BTreeMap::new();
    for (name, tool) in tools {
        let mut finding = |rule| {
            found.push(Finding {
                tool: name.clone(),
                rule,
            })
        };
        for parameter in undescribed(&tool.input) {
            finding(Rule::ParameterDescription { parameter });
        }
        if !tool.hinted {
            finding(Rule::BehaviorHints);
        }
        if tool.output.is_none() {
            finding(Rule::OutputSchema);
        }
        let description = tool.description.as_deref().map(str::trim);
        if let Some(description) = description.filter(|text| !text.is_empty()) {
            match described.entry(description) {
                Entry::Occupied(earlier) => finding(Rule::DistinctDescription {
                    earlier: (*earlier.get()).clone(),
                }),
                Entry::Vacant(first) => {
                    first.insert(name);
                }
            }
        }
    }
    found
}

/// A parameter is a member of the [input schema](https://modelcontextprotocol.io/specification/2025-11-25/schema#tool-inputschema)'s [properties](https://json-schema.org/draft/2020-12/json-schema-core#section-10.3.2.1), and its [description](https://json-schema.org/draft/2020-12/json-schema-validation#section-9.1) is the schema's own.
fn undescribed(input: &Value) -> Vec<String> {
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
    undescribed.map(|(name, _)| name.clone()).collect()
}

pub fn encode(found: &[Finding]) -> String {
    let found: Vec<String> = found
        .iter()
        .map(|Finding { tool, rule }| {
            let (rule, detail, spec) = match rule {
                Rule::ParameterDescription { parameter } => (
                    "parameter-description",
                    format!(",\"parameter\":{}", quoted(parameter)),
                    "https://modelcontextprotocol.io/specification/2025-11-25/schema#tool-inputschema",
                ),
                Rule::BehaviorHints => (
                    "behavior-hints",
                    String::new(),
                    "https://modelcontextprotocol.io/specification/2025-11-25/schema#toolannotations",
                ),
                Rule::OutputSchema => (
                    "output-schema",
                    String::new(),
                    "https://modelcontextprotocol.io/specification/2025-11-25/schema#tool-outputschema",
                ),
                Rule::DistinctDescription { earlier } => (
                    "distinct-description",
                    format!(",\"earlier\":{}", quoted(earlier)),
                    "https://modelcontextprotocol.io/specification/2025-11-25/schema#tool-description",
                ),
            };
            let tool = quoted(tool);
            format!("{{\"rule\":\"{rule}\",\"tool\":{tool}{detail},\"spec\":\"{spec}\"}}")
        })
        .collect();
    format!("[{}]", found.join(","))
}
