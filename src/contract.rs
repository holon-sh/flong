use std::collections::BTreeMap;

use crate::json::{Value, object};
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

const KEYS: [[&str; 4]; 3] = [
    ["tools", "name", "inputSchema", "outputSchema"],
    ["resources", "uri", "", "outputSchema"],
    ["events", "name", "inputSchema", "payloadSchema"],
];

pub fn check_identity(identity: &wire::Identity) -> Result<(), Refusal> {
    if identity.name.is_empty() || identity.version.is_empty() {
        refuse!("identity name and version must be nonempty");
    }
    Ok(())
}

pub fn check_tool<const MODE: u8>(tool: wire::Tool<MODE>) -> Result<(String, Schemas), Refusal> {
    let name = tool.name;
    if name.is_empty() || name.len() > 1024 || name.contains(['\0', '\r', '\n']) {
        refuse!("tool name {} is not a valid MCP name", quote(&name));
    }
    let Schema::Object(typed, input) = tool.input else {
        refuse!("{name}: inputSchema must be an object");
    };
    let output = match tool.output {
        Schema::Missing => None,
        Schema::Object(_, value) => Some(Value::Object(value)),
        Schema::Other => refuse!("{name}: outputSchema must be an object"),
    };
    if !typed {
        refuse!("{name}: inputSchema must have type object");
    }
    Ok((name, [Some(Value::Object(input)), output]))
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
        let (name, schemas) = check_tool(tool)?;
        if tools.insert(name.clone(), schemas).is_some() {
            refuse!("tool {name} is listed twice");
        }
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

pub fn encodable(contract: Contract) -> Value {
    let mut sections = Vec::new();
    for ([section, name, input, output], entries) in KEYS.into_iter().zip(contract) {
        let mut listed = Vec::with_capacity(entries.len());
        for (key, [input_schema, output_schema]) in entries {
            let schemas = [(input, input_schema), (output, output_schema)];
            let schemas = schemas
                .into_iter()
                .filter_map(|(key, schema)| Some((key, schema?)));
            listed.push(object(schemas.chain([(name, Value::String(key))])));
        }
        if section == "tools" || !listed.is_empty() {
            sections.push((section, Value::Array(listed)));
        }
    }
    object(sections)
}
