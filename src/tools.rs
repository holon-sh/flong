use std::collections::{BTreeMap, BTreeSet};

use crate::hints::Hints;
use crate::json::{Object, Reader, Value, encode, quoted};
use crate::schema::{DEPTH_LIMIT, locate, rebased};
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
    /// Whether a subschema may have an `$id`.
    pub embeds: bool,
    pub hints: Hints,
    /// Whether the server requires a client to call the tool as an MCP task.
    pub task: bool,
}

pub type Tools = BTreeMap<String, Tool>;

/// Validates a tool's name and schemas, checking its input schema's [type](https://json-schema.org/draft/2020-12/json-schema-validation#section-6.1.1).
pub fn decode_tool(mut listed: wire::Tool) -> Result<(String, Tool), Refusal> {
    let name = listed.name;
    if name.is_empty() || name.len() > 1024 || name.contains(['\0', '\r', '\n']) {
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
    // Under [tool-level negotiation](https://modelcontextprotocol.io/specification/2025-11-25/basic/utilities/tasks#tool-level-negotiation) a client must call a "required" tool as a task, and may call the others plainly.
    let support = match &listed.execution {
        None => None,
        Some(Value::Object(execution)) => execution.get("taskSupport"),
        Some(_) => refuse!("{name}: execution must be an object"),
    };
    let task = match support {
        None => false,
        Some(Value::String(support)) if support == "required" => true,
        Some(Value::String(support)) if support == "forbidden" || support == "optional" => false,
        Some(_) => {
            refuse!("{name}: execution.taskSupport must be forbidden, optional or required")
        }
    };
    Ok((
        name,
        Tool {
            description: listed.description,
            input,
            output: listed.output,
            embeds: listed.embeds,
            hints: listed.hints,
            task,
        },
    ))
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
        .map(|(name, tool)| {
            let execution = if tool.task {
                "\"execution\":{\"taskSupport\":\"required\"},"
            } else {
                ""
            };
            let output = tool.output.iter().map(encode);
            let output = output.map(|output| format!(",\"outputSchema\":{output}"));
            format!(
                "{{{execution}\"inputSchema\":{},\"name\":{}{}}}",
                encode(&tool.input),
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
    pub path: String,
    description: String,
    facts: Vec<String>,
}

impl Note {
    pub fn text(&self) -> String {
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
    let notes = |schema| notes(schema, tool.embeds);
    Doc {
        description: description_lines(tool),
        arguments: notes(&tool.input),
        returns: tool.output.as_ref().map(notes).unwrap_or_default(),
    }
}

pub fn section<T>(lead: &[&str], items: &[T], item: impl Fn(&T) -> String) -> Vec<String> {
    if items.is_empty() {
        return Vec::new();
    }
    lead.iter()
        .map(|line| line.to_string())
        .chain(items.iter().map(item))
        .collect()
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

fn notes(schema: &Value, embeds: bool) -> Notes {
    let rebased = embeds.then(|| rebased(schema));
    let schema = rebased.as_ref().unwrap_or(schema);
    let mut notes = Notes::new();
    walk(schema, schema, "", 0, &mut BTreeSet::new(), &mut notes);
    notes
}

fn walk<'v>(
    root: &'v Value,
    schema: &'v Value,
    path: &str,
    depth: usize,
    followed: &mut BTreeSet<&'v str>,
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

/// The facts of a schema, without those of a reference to a schema that `carried` holds for.
pub fn tags(root: &Value, schema: &Value, carried: &dyn Fn(&Value) -> bool) -> Vec<String> {
    let mut tags = Vec::new();
    collect_tags(
        root,
        schema,
        carried,
        "",
        0,
        &mut BTreeSet::new(),
        &mut tags,
    );
    tags
}

fn collect_tags<'v>(
    root: &'v Value,
    schema: &'v Value,
    carried: &dyn Fn(&Value) -> bool,
    items: &str,
    depth: usize,
    followed: &mut BTreeSet<&'v str>,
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
    if let Some(target) = referenced(root, schema, followed)
        && !carried(target)
    {
        collect_tags(root, target, carried, items, depth + 1, followed, tags);
    }
    for branch in branches(schema) {
        collect_tags(root, branch, carried, items, depth + 1, followed, tags);
    }
    if let Some(value) = schema.get("items") {
        let items = format!("{items}items.");
        collect_tags(root, value, carried, &items, depth + 1, followed, tags);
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
    reader.value().and_then(|_| reader.end()).is_ok()
}

pub fn referenced<'v>(
    root: &'v Value,
    schema: &'v Object,
    followed: &mut BTreeSet<&'v str>,
) -> Option<&'v Value> {
    let Some(Value::String(pointer)) = schema.get("$ref") else {
        return None;
    };
    if followed.contains(&pointer.as_str()) {
        return None;
    }
    let (target, _) = pointer.strip_prefix('#').and_then(|at| locate(root, at))?;
    followed.insert(pointer);
    Some(target)
}

pub fn branches(schema: &Object) -> impl Iterator<Item = &Value> {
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
