use std::collections::BTreeMap;

use crate::json::{Value, write_string, write_value};
use crate::quote::quote;
use crate::wire;

#[derive(Debug)]
pub struct Refusal(pub String);

macro_rules! refuse {
    ($($argument:tt)*) => {
        return Err(crate::contract::Refusal(format!($($argument)*)))
    };
}
pub(crate) use refuse;

#[derive(Clone, Debug, PartialEq)]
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

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub input: Option<Schema>,
    pub output: Option<Schema>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Contract {
    pub tools: BTreeMap<String, Entry>,
    pub resources: BTreeMap<String, Entry>,
    pub events: BTreeMap<String, Entry>,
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

pub fn check_tool(tool: &wire::Tool) -> Result<(), Refusal> {
    let name = &tool.name;
    if !valid_mcp_name(name) {
        refuse!("tool name {} is not a valid MCP name", quote(name));
    }
    if !matches!(tool.input, Some(Value::Object(_))) {
        refuse!("{name}: inputSchema must be an object");
    }
    if tool
        .output
        .as_ref()
        .is_some_and(|output| !matches!(output, Value::Object(_)))
    {
        refuse!("{name}: outputSchema must be an object");
    }
    if !matches!(&tool.input_type, Some(Value::String(kind)) if kind == "object") {
        refuse!("{name}: inputSchema must have type object");
    }
    Ok(())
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
    for tool in source.tools {
        check_tool(&tool)?;
        if contract.tools.contains_key(&tool.name) {
            refuse!("tool {} is listed twice", tool.name);
        }
        let entry = Entry {
            input: tool.input.and_then(Schema::new),
            output: tool.output.and_then(Schema::new),
        };
        contract.tools.insert(tool.name, entry);
    }
    for resource in source.resources {
        let output = schema("outputSchema", resource.output)?;
        if resource.uri.is_empty() || contract.resources.contains_key(&resource.uri) {
            refuse!("resource URIs must be nonempty and unique");
        }
        contract.resources.insert(
            resource.uri,
            Entry {
                input: None,
                output: Some(output),
            },
        );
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
        contract.events.insert(
            event.name,
            Entry {
                input: Some(input),
                output: Some(payload),
            },
        );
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
    let schema = |out: &mut String, schema: &Option<Schema>| match schema {
        Some(schema) => write_value(out, schema.value()),
        None => out.push_str("null"),
    };
    out.push('{');
    if !contract.events.is_empty() {
        out.push_str("\"events\":[");
        for (i, (name, event)) in contract.events.iter().enumerate() {
            out.push_str(if i > 0 {
                ",{\"inputSchema\":"
            } else {
                "{\"inputSchema\":"
            });
            schema(out, &event.input);
            out.push_str(",\"name\":");
            write_string(out, name);
            out.push_str(",\"payloadSchema\":");
            schema(out, &event.output);
            out.push('}');
        }
        out.push_str("],");
    }
    if !contract.resources.is_empty() {
        out.push_str("\"resources\":[");
        for (i, (uri, resource)) in contract.resources.iter().enumerate() {
            out.push_str(if i > 0 {
                ",{\"outputSchema\":"
            } else {
                "{\"outputSchema\":"
            });
            schema(out, &resource.output);
            out.push_str(",\"uri\":");
            write_string(out, uri);
            out.push('}');
        }
        out.push_str("],");
    }
    out.push_str("\"tools\":[");
    for (i, (name, tool)) in contract.tools.iter().enumerate() {
        out.push_str(if i > 0 {
            ",{\"inputSchema\":"
        } else {
            "{\"inputSchema\":"
        });
        schema(out, &tool.input);
        out.push_str(",\"name\":");
        write_string(out, name);
        if tool.output.is_some() {
            out.push_str(",\"outputSchema\":");
            schema(out, &tool.output);
        }
        out.push('}');
    }
    out.push_str("]}");
}
