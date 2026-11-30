use std::collections::BTreeMap;

use crate::contract::{Contract, Refusal, Schema, decode_contract, decode_metadata, refuse};
use crate::json::{Value, encode};
use crate::wire;

const ANNOTATIONS: [&str; 4] = ["description", "title", "$comment", "examples"];
const UNORDERED: [&str; 3] = ["required", "enum", "type"];
const SCHEMA_MAPS: [&str; 6] = [
    "properties",
    "$defs",
    "definitions",
    "patternProperties",
    "dependentSchemas",
    "dependencies",
];
const SCHEMA_VALUES: [&str; 16] = [
    "additionalProperties",
    "unevaluatedProperties",
    "propertyNames",
    "contains",
    "items",
    "prefixItems",
    "additionalItems",
    "unevaluatedItems",
    "not",
    "if",
    "then",
    "else",
    "contentSchema",
    "allOf",
    "anyOf",
    "oneOf",
];

pub fn normalize(value: &mut Value) {
    let mut pending = vec![value];
    while let Some(value) = pending.pop() {
        match value {
            Value::Object(object) => {
                for key in ANNOTATIONS {
                    object.remove(key);
                }
                for (key, item) in object.iter_mut() {
                    let key = key.as_str();
                    if UNORDERED.contains(&key) {
                        if let Value::Array(items) = item {
                            items.sort_by_cached_key(encode);
                        }
                    } else if SCHEMA_MAPS.contains(&key) {
                        if let Value::Object(schemas) = item {
                            pending.extend(schemas.values_mut());
                        }
                    } else if SCHEMA_VALUES.contains(&key) {
                        pending.push(item);
                    }
                }
            }
            Value::Array(items) => pending.extend(items.iter_mut()),
            _ => {}
        }
    }
}

fn normalized(mut contract: Contract) -> Contract {
    for tool in contract.tools.values_mut() {
        tool.input.normalize();
        tool.output.iter_mut().for_each(Schema::normalize);
    }
    contract.resources.values_mut().for_each(Schema::normalize);
    for event in contract.events.values_mut() {
        event.input.normalize();
        event.payload.normalize();
    }
    contract
}

pub fn same_contract(a: wire::Contract, b: wire::Contract) -> Result<bool, Refusal> {
    let a = normalized(decode_contract(a)?);
    Ok(a == normalized(decode_contract(b)?))
}

fn changed<T>(
    lines: &mut Vec<String>,
    kind: &str,
    want: &BTreeMap<String, T>,
    have: &BTreeMap<String, T>,
    difference: fn(&T, &T) -> Option<&'static str>,
) {
    for (name, wanted) in want {
        match have.get(name) {
            None => lines.push(format!("{kind} {name} removed")),
            Some(got) => {
                if let Some(part) = difference(wanted, got) {
                    lines.push(format!("{kind} {name} {part} changed"));
                }
            }
        }
    }
}

pub fn changes(
    expected: wire::Metadata,
    published: Option<wire::Metadata>,
) -> Result<Vec<String>, Refusal> {
    let identity = expected.identity.clone();
    let Some(want) = decode_metadata(expected)? else {
        refuse!("expected document has no schema");
    };
    let published_identity = published.as_ref().map(|document| document.identity.clone());
    let (Some(have), Some(published_identity)) = (
        published.map(decode_metadata).transpose()?.flatten(),
        published_identity,
    ) else {
        return Ok(vec!["no published contract".into()]);
    };
    let mut lines = Vec::new();
    if identity != published_identity {
        lines.push(format!(
            "identity {}@{} expected, {}@{} published",
            identity.name, identity.version, published_identity.name, published_identity.version
        ));
    }
    let (want, have) = (normalized(want), normalized(have));
    changed(
        &mut lines,
        "tool",
        &want.tools,
        &have.tools,
        |want, have| {
            if want.input != have.input {
                Some("input")
            } else {
                (want.output != have.output).then_some("output")
            }
        },
    );
    changed(
        &mut lines,
        "resource",
        &want.resources,
        &have.resources,
        |want, have| (want != have).then_some("contents"),
    );
    changed(
        &mut lines,
        "event",
        &want.events,
        &have.events,
        |want, have| {
            if want.input != have.input {
                Some("arguments")
            } else {
                (want.payload != have.payload).then_some("data")
            }
        },
    );
    Ok(lines)
}
