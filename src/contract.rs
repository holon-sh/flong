use std::collections::BTreeMap;

use crate::json::{Object, Value, write_items, write_string, write_value};
use crate::quote::quote;
use crate::wire::{self, Shape};

#[derive(Debug)]
pub struct Refusal(pub String);

macro_rules! refuse {
    ($($argument:tt)*) => {
        return Err(crate::contract::Refusal(format!($($argument)*)))
    };
}
pub(crate) use refuse;

#[derive(Debug, PartialEq)]
pub struct Schema(Value);

impl Schema {
    fn new(value: Value) -> Option<Schema> {
        matches!(value, Value::Object(_)).then_some(Schema(value))
    }

    pub fn value(&self) -> &Value {
        &self.0
    }

    pub fn normalize(&mut self) {
        crate::compare::normalize(&mut self.0);
    }
}

#[derive(Debug, PartialEq)]
pub struct Tool {
    pub input: Schema,
    pub output: Option<Schema>,
}

#[derive(Debug, PartialEq)]
pub struct Event {
    pub input: Schema,
    pub payload: Schema,
}

pub trait Entry {
    fn input(&self) -> Option<&Schema>;
    fn output(&self) -> Option<&Schema>;
}

impl Entry for Tool {
    fn input(&self) -> Option<&Schema> {
        Some(&self.input)
    }

    fn output(&self) -> Option<&Schema> {
        self.output.as_ref()
    }
}

impl Entry for Schema {
    fn input(&self) -> Option<&Schema> {
        None
    }

    fn output(&self) -> Option<&Schema> {
        Some(self)
    }
}

impl Entry for Event {
    fn input(&self) -> Option<&Schema> {
        Some(&self.input)
    }

    fn output(&self) -> Option<&Schema> {
        Some(&self.payload)
    }
}

#[derive(Debug, Default, PartialEq)]
pub struct Contract {
    pub tools: BTreeMap<String, Tool>,
    pub resources: BTreeMap<String, Schema>,
    pub events: BTreeMap<String, Event>,
}

pub fn check_identity(identity: &wire::Identity) -> Result<(), Refusal> {
    if identity.name.is_empty() || identity.version.is_empty() {
        refuse!("identity name and version must be nonempty");
    }
    Ok(())
}

fn valid_mcp_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= 1024 && !name.contains(['\0', '\r', '\n'])
}

pub fn check_tool<T>(tool: wire::Tool<T>) -> Result<(String, T, Option<T>), Refusal> {
    let wire::Tool {
        name,
        input,
        output,
    } = tool;
    if !valid_mcp_name(&name) {
        refuse!("tool name {} is not a valid MCP name", quote(&name));
    }
    let Some(Shape::Object {
        typed,
        value: input,
    }) = input
    else {
        refuse!("{name}: inputSchema must be an object");
    };
    let output = match output {
        None => None,
        Some(Shape::Object { value, .. }) => Some(value),
        Some(Shape::Other) => refuse!("{name}: outputSchema must be an object"),
    };
    if !typed {
        refuse!("{name}: inputSchema must have type object");
    }
    Ok((name, input, output))
}

fn schema(member: &str, value: Option<Value>) -> Result<Schema, Refusal> {
    match value {
        None => refuse!("missing field `{member}`"),
        Some(value) => {
            Schema::new(value).ok_or_else(|| Refusal(format!("{member} must be an object")))
        }
    }
}

pub fn decode_contract(source: wire::Contract) -> Result<Contract, Refusal> {
    let mut contract = Contract::default();
    let object = |object: Object| Schema(Value::Object(object));
    for tool in source.tools {
        let (name, input, output) = check_tool(tool)?;
        if contract.tools.contains_key(&name) {
            refuse!("tool {name} is listed twice");
        }
        let tool = Tool {
            input: object(input),
            output: output.map(object),
        };
        contract.tools.insert(name, tool);
    }
    for resource in source.resources {
        let output = schema("outputSchema", resource.output)?;
        if resource.uri.is_empty() || contract.resources.contains_key(&resource.uri) {
            refuse!("resource URIs must be nonempty and unique");
        }
        contract.resources.insert(resource.uri, output);
    }
    for event in source.events {
        let input = schema("inputSchema", event.input)?;
        let payload = schema("payloadSchema", event.payload)?;
        if !matches!(&input.0, Value::Object(object) if object.get("type") == Some(&Value::String("object".into())))
        {
            refuse!("event {}: inputSchema must have type object", event.name);
        }
        if event.name.is_empty() || contract.events.contains_key(&event.name) {
            refuse!("event names must be nonempty and unique");
        }
        contract.events.insert(event.name, Event { input, payload });
    }
    Ok(contract)
}

fn sha256_digest(value: &str) -> bool {
    value.strip_prefix("sha256:").is_some_and(|hex| {
        hex.len() == 64 && hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    })
}

pub fn decode_metadata(document: wire::Metadata) -> Result<Option<Contract>, Refusal> {
    check_identity(&document.identity)?;
    for (alias, value) in &document.requires {
        if alias.is_empty() {
            refuse!("dependency aliases must be nonempty");
        }
        if !sha256_digest(value) {
            refuse!("dependency {alias} requires a SHA-256 digest");
        }
    }
    document.schema.map(decode_contract).transpose()
}

pub fn write_contract(out: &mut String, contract: &Contract) {
    out.push('{');
    if !contract.events.is_empty() {
        out.push_str("\"events\":");
        write_items(out, &contract.events, |out, (name, event)| {
            out.push_str("{\"inputSchema\":");
            write_value(out, event.input.value());
            out.push_str(",\"name\":");
            write_string(out, name);
            out.push_str(",\"payloadSchema\":");
            write_value(out, event.payload.value());
            out.push('}');
        });
        out.push(',');
    }
    if !contract.resources.is_empty() {
        out.push_str("\"resources\":");
        write_items(out, &contract.resources, |out, (uri, output)| {
            out.push_str("{\"outputSchema\":");
            write_value(out, output.value());
            out.push_str(",\"uri\":");
            write_string(out, uri);
            out.push('}');
        });
        out.push(',');
    }
    out.push_str("\"tools\":");
    write_items(out, &contract.tools, |out, (name, tool)| {
        out.push_str("{\"inputSchema\":");
        write_value(out, tool.input.value());
        out.push_str(",\"name\":");
        write_string(out, name);
        if let Some(output) = &tool.output {
            out.push_str(",\"outputSchema\":");
            write_value(out, output.value());
        }
        out.push('}');
    });
    out.push('}');
}
