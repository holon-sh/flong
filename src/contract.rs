use std::collections::BTreeMap;

use crate::json::{Value, write_string, write_value};
use crate::quote::quote;
use crate::wire::{self, Schema};

#[derive(Debug)]
pub struct Refusal(pub String);

macro_rules! refuse {
    ($($argument:tt)*) => {
        return Err(crate::contract::Refusal(format!($($argument)*)))
    };
}
pub(crate) use refuse;

pub type Schemas = [Option<Value>; 2];
pub type Entries = BTreeMap<String, Schemas>;
pub type Contract = [Entries; 3];

pub const TOOLS: usize = 0;
pub const RESOURCES: usize = 1;
pub const EVENTS: usize = 2;

pub fn check_identity(identity: &wire::Identity) -> Result<(), Refusal> {
    if identity.name.is_empty() || identity.version.is_empty() {
        refuse!("identity name and version must be nonempty");
    }
    Ok(())
}

pub fn check_tool<const MODE: u8>(tool: &wire::Tool<MODE>) -> Result<(), Refusal> {
    let name = &tool.name;
    if name.is_empty() || name.len() > 1024 || name.contains(['\0', '\r', '\n']) {
        refuse!("tool name {} is not a valid MCP name", quote(name));
    }
    let Schema::Object(typed, _) = tool.input else {
        refuse!("{name}: inputSchema must be an object");
    };
    if let Schema::Other = tool.output {
        refuse!("{name}: outputSchema must be an object");
    }
    if !typed {
        refuse!("{name}: inputSchema must have type object");
    }
    Ok(())
}

fn schema<const MODE: u8>(key: &str, schema: Schema<MODE>) -> Result<(bool, Value), Refusal> {
    match schema {
        Schema::Missing => refuse!("missing field `{key}`"),
        Schema::Other => refuse!("{key} must be an object"),
        Schema::Object(typed, value) => Ok((typed, Value::Object(value))),
    }
}

pub fn decode_contract(source: wire::Contract) -> Result<Contract, Refusal> {
    let [mut tools, mut resources, mut events] = Contract::default();
    for tool in source.tools {
        check_tool(&tool)?;
        let wire::Tool {
            name,
            input,
            output,
        } = tool;
        if tools.contains_key(&name) {
            refuse!("tool {name} is listed twice");
        }
        let input = schema("inputSchema", input)?.1;
        let output = match output {
            Schema::Missing => None,
            output => Some(schema("outputSchema", output)?.1),
        };
        tools.insert(name, [Some(input), output]);
    }
    for wire::Resource { uri, output } in source.resources {
        let (_, output) = schema("outputSchema", output)?;
        if uri.is_empty() || resources.insert(uri, [None, Some(output)]).is_some() {
            refuse!("resource URIs must be nonempty and unique");
        }
    }
    for wire::Event {
        name,
        input,
        payload,
    } in source.events
    {
        let (typed, input) = schema("inputSchema", input)?;
        let (_, payload) = schema("payloadSchema", payload)?;
        if !typed {
            refuse!("event {name}: inputSchema must have type object");
        }
        if name.is_empty() || events.insert(name, [Some(input), Some(payload)]).is_some() {
            refuse!("event names must be nonempty and unique");
        }
    }
    Ok([tools, resources, events])
}

type Document = (wire::Identity, Option<Contract>);

pub fn decode_metadata(document: wire::Metadata) -> Result<Document, Refusal> {
    check_identity(&document.identity)?;
    for (alias, value) in &document.requires {
        if alias.is_empty() {
            refuse!("dependency aliases must be nonempty");
        }
        let digit = |b: u8| matches!(b, b'0'..=b'9' | b'a'..=b'f');
        let digest = value.strip_prefix("sha256:").unwrap_or_default();
        if digest.len() != 64 || !digest.bytes().all(digit) {
            refuse!("dependency {alias} requires a SHA-256 digest");
        }
    }
    let contract = document.schema.map(decode_contract).transpose()?;
    Ok((document.identity, contract))
}

pub fn write_contract(out: &mut String, [tools, resources, events]: Contract) {
    out.push('{');
    if !events.is_empty() {
        out.push_str("\"events\":[");
        write_entries(out, events, ",\"payloadSchema\":");
        out.push_str("],");
    }
    if !resources.is_empty() {
        out.push_str("\"resources\":[");
        for (i, (uri, [_, output])) in resources.into_iter().enumerate() {
            out.push_str(if i > 0 { ",{" } else { "{" });
            write_schema(out, "\"outputSchema\":", output);
            out.push_str(",\"uri\":");
            write_string(out, &uri);
            out.push('}');
        }
        out.push_str("],");
    }
    out.push_str("\"tools\":[");
    write_entries(out, tools, ",\"outputSchema\":");
    out.push_str("]}");
}

fn write_entries(out: &mut String, entries: Entries, output_key: &str) {
    for (i, (name, [input, output])) in entries.into_iter().enumerate() {
        out.push_str(if i > 0 { ",{" } else { "{" });
        write_schema(out, "\"inputSchema\":", input);
        out.push_str(",\"name\":");
        write_string(out, &name);
        write_schema(out, output_key, output);
        out.push('}');
    }
}

fn write_schema(out: &mut String, key: &str, schema: Option<Value>) {
    if let Some(schema) = schema {
        out.push_str(key);
        write_value(out, &schema);
    }
}
