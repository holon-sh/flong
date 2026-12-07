use std::collections::BTreeMap;
use std::iter;

use crate::hints::Hints;
use crate::json::{Object, Reader, Value, encode, quoted};
use crate::schema::{DEPTH_LIMIT, locate};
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
    pub hints: Hints,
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
    let tool = Tool {
        description: listed.description,
        input,
        output: listed.output,
        hints: listed.hints,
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

/// Treats each tool whose output schema is an object of a single string field as one without an output schema, so
/// its client resolves to the result's content blocks. Such a field only repeats the text the tool sends as content,
/// and agents read a result's content blocks before they read its declared type: a filesystem server's
/// `{content: string}` meets `result.content[0].text`, which fails on the structured value.
pub fn content_only(mut tools: Tools) -> Tools {
    for tool in tools.values_mut() {
        if tool.output.as_ref().is_some_and(wraps_text) {
            tool.output = None;
        }
    }
    tools
}

/// Whether a schema is an object of exactly one property, of type string.
fn wraps_text(schema: &Value) -> bool {
    let Value::Object(schema) = schema else {
        return false;
    };
    let Some(Value::Object(properties)) = schema.get("properties") else {
        return false;
    };
    let mut fields = properties.values();
    let (Some(Value::Object(field)), None) = (fields.next(), fields.next()) else {
        return false;
    };
    matches!(field.get("type"), Some(Value::String(kind)) if kind == "string")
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

const TYPED: [&str; 16] = [
    "additionalProperties",
    "allOf",
    "anyOf",
    "const",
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

pub struct Note {
    path: String,
    description: String,
    facts: Vec<String>,
}

impl Note {
    fn text(&self) -> String {
        if self.facts.is_empty() {
            return self.description.clone();
        }
        let text = format!("{} ({})", self.description, self.facts.join(", "));
        text.trim_start().into()
    }
}

pub type Notes = Vec<Note>;

pub struct Doc {
    pub description: Vec<String>,
    pub hints: Vec<&'static str>,
    pub arguments: Notes,
    pub returns: Notes,
}

pub fn description_lines(tool: &Tool) -> Vec<String> {
    let lines = tool.description.iter().flat_map(|text| text.trim().lines());
    lines.map(plain).collect()
}

// The description's first paragraph, cut after its first sentence.
pub fn summary(tool: &Tool) -> Option<String> {
    let lines = tool
        .description
        .as_deref()
        .unwrap_or_default()
        .trim()
        .lines();
    let paragraph: Vec<&str> = lines
        .map(str::trim)
        .take_while(|line| !line.is_empty())
        .collect();
    let paragraph = plain(&paragraph.join(" "));
    let sentence = paragraph.split_inclusive(". ").next()?;
    Some(sentence.trim_end().into())
}

pub fn doc(tool: &Tool) -> Doc {
    Doc {
        description: description_lines(tool),
        hints: tool.hints.held(),
        arguments: notes(&tool.input),
        returns: tool.output.as_ref().map(notes).unwrap_or_default(),
    }
}

pub fn section(lead: &[&str], notes: &Notes, item: impl Fn(&str, &str) -> String) -> Vec<String> {
    if notes.is_empty() {
        return Vec::new();
    }
    let items = notes.iter().map(|note| item(&note.path, &note.text()));
    lead.iter()
        .map(|line| line.to_string())
        .chain(items)
        .collect()
}

// The hints that hold, a section of their own for a target with no tags for
// them.
pub fn hint_section(hints: &[&str], item: impl Fn(&str) -> String) -> Vec<String> {
    if hints.is_empty() {
        return Vec::new();
    }
    let items = hints.iter().map(|hint| item(hint));
    iter::once("Hints:".to_string()).chain(items).collect()
}

pub fn paragraphs<const N: usize>(blocks: [Vec<String>; N]) -> Vec<String> {
    let blocks: Vec<_> = blocks
        .into_iter()
        .filter(|block| !block.is_empty())
        .collect();
    blocks.join(&String::new())
}

pub fn plain(line: &str) -> String {
    let unsafe_in_source =
        |rune: char| rune.is_control() || matches!(rune, '\u{2028}' | '\u{2029}' | '\u{feff}');
    line.replace(unsafe_in_source, " ").trim_end().into()
}

fn notes(schema: &Value) -> Notes {
    let mut notes = Notes::new();
    walk(schema, schema, "", 0, &mut Vec::new(), &mut notes);
    notes
}

fn walk<'v>(
    root: &'v Value,
    schema: &'v Value,
    path: &str,
    depth: usize,
    followed: &mut Vec<&'v str>,
    notes: &mut Notes,
) {
    let Value::Object(schema) = schema else {
        return;
    };
    if depth > DEPTH_LIMIT {
        return;
    }
    let (description, facts) = (description(schema), facts(schema));
    if !path.is_empty() && !(description.is_empty() && facts.is_empty()) {
        let path = plain(path);
        match notes.iter_mut().find(|note| note.path == path) {
            Some(note) => {
                if !note.description.contains(&description) {
                    note.description = format!("{} {description}", note.description).trim().into();
                }
                for fact in facts {
                    if !note.facts.contains(&fact) {
                        note.facts.push(fact);
                    }
                }
            }
            None => notes.push(Note {
                path,
                description,
                facts,
            }),
        }
    }
    if let Some(target) = referenced(root, schema, followed) {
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
        let path = format!("{path}[]");
        walk(root, items, &path, depth + 1, followed, notes);
    }
    for branch in branches(schema) {
        walk(root, branch, path, depth + 1, followed, notes);
    }
}

// Facts that say nothing to a caller: pydantic's default for an optional
// argument, and the safe-integer bounds zod gives every integer.
const IMPLIED: [&str; 3] = [
    "default null",
    "maximum 9007199254740991",
    "minimum -9007199254740991",
];

pub fn tags(root: &Value, schema: &Value) -> Vec<String> {
    let mut tags = Vec::new();
    collect_tags(root, schema, "", 0, &mut Vec::new(), &mut tags);
    tags
}

fn collect_tags<'v>(
    root: &'v Value,
    schema: &'v Value,
    items: &str,
    depth: usize,
    followed: &mut Vec<&'v str>,
    tags: &mut Vec<String>,
) {
    let Value::Object(schema) = schema else {
        return;
    };
    if depth > DEPTH_LIMIT {
        return;
    }
    for (key, value) in keywords(schema) {
        let tag = plain(&format!("{items}{key} {}", tag_value(value)));
        if !IMPLIED.contains(&tag.as_str()) && !tags.contains(&tag) {
            tags.push(tag);
        }
    }
    if let Some(target) = referenced(root, schema, followed) {
        collect_tags(root, target, items, depth + 1, followed, tags);
    }
    for branch in branches(schema) {
        collect_tags(root, branch, items, depth + 1, followed, tags);
    }
    if let Some(value) = schema.get("items") {
        let items = format!("{items}items.");
        collect_tags(root, value, &items, depth + 1, followed, tags);
    }
}

// Tools that read these tags parse a value as JSON and fall back to its text,
// so a string is written bare when that reads back as the same string.
fn tag_value(value: &Value) -> String {
    match value {
        Value::String(text) if !text.is_empty() && text.trim() == text && !json(text) => {
            text.clone()
        }
        value => encode(value),
    }
}

fn json(text: &str) -> bool {
    let mut reader = Reader::new(text.as_bytes());
    reader.skip().and_then(|()| reader.end()).is_ok()
}

fn referenced<'v>(
    root: &'v Value,
    schema: &'v Object,
    followed: &mut Vec<&'v str>,
) -> Option<&'v Value> {
    let Some(Value::String(pointer)) = schema.get("$ref") else {
        return None;
    };
    if followed.contains(&pointer.as_str()) {
        return None;
    }
    let (target, _) = pointer.strip_prefix('#').and_then(|at| locate(root, at))?;
    followed.push(pointer);
    Some(target)
}

fn branches(schema: &Object) -> impl Iterator<Item = &Value> {
    let branches = ["allOf", "anyOf", "oneOf"].map(|key| match schema.get(key) {
        Some(Value::Array(branches)) => branches.as_slice(),
        _ => &[],
    });
    branches.into_iter().flatten()
}

fn description(schema: &Object) -> String {
    match schema.get("description") {
        Some(Value::String(text)) => plain(&text.split_whitespace().collect::<Vec<_>>().join(" ")),
        _ => String::new(),
    }
}

fn keywords(schema: &Object) -> impl Iterator<Item = (&String, &Value)> {
    let scalar = |value: &Value| !matches!(value, Value::Array(_) | Value::Object(_));
    schema.iter().filter(move |(key, value)| {
        !key.starts_with('$')
            && !TYPED.contains(&key.as_str())
            && match value {
                Value::Array(items) => items.iter().all(scalar),
                value => scalar(value),
            }
    })
}

fn facts(schema: &Object) -> Vec<String> {
    let facts = keywords(schema).map(|(key, value)| format!("{key} {}", encode(value)));
    facts.map(|fact| plain(&fact)).collect()
}
