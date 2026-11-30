use std::collections::BTreeMap;

use crate::contract::{Contract, Entry, Refusal, Schema, decode_contract, decode_metadata, refuse};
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

struct Part {
    kind: &'static str,
    input: &'static str,
    output: &'static str,
    entries: fn(&Contract) -> &BTreeMap<String, Entry>,
}

const PARTS: [Part; 3] = [
    Part {
        kind: "tool",
        input: "input",
        output: "output",
        entries: |contract| &contract.tools,
    },
    Part {
        kind: "resource",
        input: "",
        output: "contents",
        entries: |contract| &contract.resources,
    },
    Part {
        kind: "event",
        input: "arguments",
        output: "data",
        entries: |contract| &contract.events,
    },
];

fn canonical(contract: &mut Contract) {
    for entries in [
        &mut contract.tools,
        &mut contract.resources,
        &mut contract.events,
    ] {
        for entry in entries.values_mut() {
            entry
                .input
                .iter_mut()
                .chain(entry.output.iter_mut())
                .for_each(Schema::normalize);
        }
    }
}

pub fn same_contract(a: wire::Contract, b: wire::Contract) -> Result<bool, Refusal> {
    let mut a = decode_contract(a)?;
    canonical(&mut a);
    let mut b = decode_contract(b)?;
    canonical(&mut b);
    Ok(a == b)
}

pub fn changes(
    expected: wire::Metadata,
    published: Option<wire::Metadata>,
) -> Result<Vec<String>, Refusal> {
    let identity = expected.identity.clone();
    let Some(mut want) = decode_metadata(expected)? else {
        refuse!("expected document has no schema");
    };
    let Some(published) = published else {
        return Ok(vec!["no published contract".into()]);
    };
    let published_identity = published.identity.clone();
    let Some(mut have) = decode_metadata(published)? else {
        return Ok(vec!["no published contract".into()]);
    };
    let mut lines = Vec::new();
    if identity != published_identity {
        lines.push(format!(
            "identity {}@{} expected, {}@{} published",
            identity.name, identity.version, published_identity.name, published_identity.version
        ));
    }
    canonical(&mut want);
    canonical(&mut have);
    for part in &PARTS {
        let actual = (part.entries)(&have);
        for (name, entry) in (part.entries)(&want) {
            match actual.get(name) {
                None => lines.push(format!("{} {name} removed", part.kind)),
                Some(got) if got.input != entry.input => {
                    lines.push(format!("{} {name} {} changed", part.kind, part.input))
                }
                Some(got) if got.output != entry.output => {
                    lines.push(format!("{} {name} {} changed", part.kind, part.output))
                }
                Some(_) => {}
            }
        }
    }
    Ok(lines)
}
