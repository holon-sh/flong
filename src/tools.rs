use std::collections::BTreeMap;

use crate::json::{Object, Value, encode, quoted};
use crate::wire;

pub struct Refusal(pub String);

macro_rules! refuse {
    ($($argument:tt)*) => {
        return Err(crate::tools::Refusal(format!($($argument)*)))
    };
}
pub(crate) use refuse;

pub struct Tool {
    pub description: Option<String>,
    pub input: Value,
    pub output: Option<Value>,
}

pub type Tools = BTreeMap<String, Tool>;

fn valid_mcp_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= 1024 && !name.contains(['\0', '\r', '\n'])
}

pub fn decode_tool(mut listed: wire::Tool) -> Result<(String, Tool), Refusal> {
    let name = listed.name;
    if !valid_mcp_name(&name) {
        refuse!("tool name {} is not a valid MCP name", quoted(&name));
    }
    let Some(Value::Object(input)) = &mut listed.input else {
        refuse!("{name}: inputSchema must be an object");
    };
    let (None | Some(Value::Object(_))) = listed.output else {
        refuse!("{name}: outputSchema must be an object");
    };
    let typed = input
        .entry("type".into())
        .or_insert_with(|| Value::String("object".into()));
    if !matches!(typed, Value::String(typed) if typed == "object") {
        refuse!("{name}: inputSchema must have type object");
    }
    let input = Value::Object(std::mem::take(input));
    let (description, output) = (listed.description, listed.output);
    let tool = Tool {
        description,
        input,
        output,
    };
    Ok((name, tool))
}

pub fn decode_tools(listed: Vec<wire::Tool>) -> Result<Tools, Refusal> {
    let mut tools = Tools::new();
    for tool in listed {
        let (name, tool) = decode_tool(tool)?;
        if tools.contains_key(&name) {
            refuse!("tool {name} is listed twice");
        }
        tools.insert(name, tool);
    }
    Ok(tools)
}

pub fn encode_tools(tools: &Tools) -> String {
    let tools: Vec<String> = tools
        .iter()
        .map(|(name, Tool { input, output, .. })| {
            let output = output.iter().map(encode);
            let output = output.map(|output| format!(",\"outputSchema\":{output}"));
            format!(
                "{{\"inputSchema\":{},\"name\":{}{}}}",
                encode(input),
                quoted(name),
                output.collect::<String>()
            )
        })
        .collect();
    format!("[{}]", tools.join(","))
}

// Keywords a generated type already shows, or that hold schemas rather than facts.
const TYPED: [&str; 26] = [
    "$anchor",
    "$comment",
    "$defs",
    "$dynamicAnchor",
    "$dynamicRef",
    "$id",
    "$ref",
    "$schema",
    "$vocabulary",
    "additionalProperties",
    "allOf",
    "anyOf",
    "const",
    "definitions",
    "description",
    "enum",
    "items",
    "oneOf",
    "prefixItems",
    "properties",
    "propertyNames",
    "required",
    "title",
    "type",
    "unevaluatedItems",
    "unevaluatedProperties",
];

const DEPTH_LIMIT: usize = 128;

/// The tool's description, then a line for each argument and result property that has a
/// description or a constraint its type can't show, such as a maximum or a format.
pub fn doc(tool: &Tool) -> Vec<String> {
    let plain = |line: &str| line.replace(char::is_control, " ").trim_end().to_string();
    let mut lines: Vec<String> = tool
        .description
        .iter()
        .flat_map(|text| text.trim().lines())
        .map(plain)
        .collect();
    for (heading, schema) in [
        ("Arguments:", Some(&tool.input)),
        ("Returns:", tool.output.as_ref()),
    ] {
        let mut notes = Vec::new();
        if let Some(schema) = schema {
            walk(schema, schema, "", 0, &mut Vec::new(), &mut notes);
        }
        if !notes.is_empty() {
            if !lines.is_empty() {
                lines.push(String::new());
            }
            lines.push(heading.into());
            lines.extend(notes.iter().map(|note| plain(note)));
        }
    }
    lines
}

fn walk<'v>(
    root: &'v Value,
    schema: &'v Value,
    path: &str,
    depth: usize,
    followed: &mut Vec<&'v str>,
    notes: &mut Vec<String>,
) {
    let Value::Object(schema) = schema else {
        return;
    };
    if depth > DEPTH_LIMIT {
        return;
    }
    if !path.is_empty() {
        let note = note(schema);
        if !note.is_empty() {
            notes.push(format!("- {path}: {note}"));
        }
    }
    if let Some(Value::String(pointer)) = schema.get("$ref")
        && !followed.contains(&pointer.as_str())
        && let Some(target) = resolve(root, pointer)
    {
        followed.push(pointer);
        walk(root, target, path, depth + 1, followed, notes);
    }
    if let Some(Value::Object(properties)) = schema.get("properties") {
        for (name, value) in properties {
            let path = if path.is_empty() {
                name.clone()
            } else {
                format!("{path}.{name}")
            };
            walk(root, value, &path, depth + 1, followed, notes);
        }
    }
    if let Some(items) = schema.get("items") {
        walk(
            root,
            items,
            &format!("{path}[]"),
            depth + 1,
            followed,
            notes,
        );
    }
    for key in ["allOf", "anyOf", "oneOf"] {
        if let Some(Value::Array(branches)) = schema.get(key) {
            for branch in branches {
                walk(root, branch, path, depth + 1, followed, notes);
            }
        }
    }
}

fn note(schema: &Object) -> String {
    let mut note = match schema.get("description") {
        Some(Value::String(text)) => text.split_whitespace().collect::<Vec<_>>().join(" "),
        _ => String::new(),
    };
    let scalar = |value: &Value| !matches!(value, Value::Array(_) | Value::Object(_));
    let facts: Vec<String> = schema
        .iter()
        .filter(|(key, value)| {
            !TYPED.contains(&key.as_str())
                && match value {
                    Value::Array(items) => items.iter().all(scalar),
                    value => scalar(value),
                }
        })
        .map(|(key, value)| format!("{key} {}", encode(value)))
        .collect();
    if !facts.is_empty() {
        if !note.is_empty() {
            note.push(' ');
        }
        note.push_str(&format!("({})", facts.join(", ")));
    }
    note
}

fn resolve<'v>(root: &'v Value, pointer: &str) -> Option<&'v Value> {
    let mut value = root;
    for token in pointer.strip_prefix('#')?.split('/').skip(1) {
        let token = token.replace("~1", "/").replace("~0", "~");
        value = match value {
            Value::Object(object) => object.get(&token)?,
            Value::Array(items) => items.get(token.parse::<usize>().ok()?)?,
            _ => return None,
        };
    }
    Some(value)
}
