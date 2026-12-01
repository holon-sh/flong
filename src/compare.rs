use crate::contract::{Contract, Refusal, decode_contract, decode_metadata, refuse};
use crate::json::{Value, encode};
use crate::wire::{self, Metadata};

#[inline(never)]
fn normalize(value: &mut Value) {
    let mut pending = vec![value];
    while let Some(value) = pending.pop() {
        match value {
            Value::Object(object) => {
                for key in ["description", "title", "$comment", "examples"] {
                    object.remove(key);
                }
                for (key, value) in object {
                    match (key.as_str(), value) {
                        ("required" | "enum" | "type", Value::Array(items)) => {
                            items.sort_by_cached_key(encode);
                        }
                        (
                            "properties" | "$defs" | "definitions" | "patternProperties"
                            | "dependentSchemas" | "dependencies",
                            Value::Object(schemas),
                        ) => pending.extend(schemas.values_mut()),
                        (
                            "additionalProperties"
                            | "unevaluatedProperties"
                            | "propertyNames"
                            | "contains"
                            | "items"
                            | "prefixItems"
                            | "additionalItems"
                            | "unevaluatedItems"
                            | "not"
                            | "if"
                            | "then"
                            | "else"
                            | "contentSchema"
                            | "allOf"
                            | "anyOf"
                            | "oneOf",
                            schema,
                        ) => pending.push(schema),
                        _ => {}
                    }
                }
            }
            Value::Array(items) => pending.extend(items),
            _ => {}
        }
    }
}

fn normalized(mut contract: Contract) -> Contract {
    for entries in &mut contract {
        for schemas in entries.values_mut() {
            schemas.iter_mut().flatten().for_each(normalize);
        }
    }
    contract
}

pub fn same_contract(a: wire::Contract, b: wire::Contract) -> Result<bool, Refusal> {
    let a = normalized(decode_contract(a)?);
    Ok(a == normalized(decode_contract(b)?))
}

pub fn changes(expected: Metadata, published: Option<Metadata>) -> Result<Value, Refusal> {
    let (wanted, Some(want)) = decode_metadata(expected)? else {
        refuse!("expected document has no schema");
    };
    let Some((found, Some(have))) = published.map(decode_metadata).transpose()? else {
        return Ok(Value::Array(vec![Value::String(
            "no published contract".into(),
        )]));
    };
    let mut lines = Vec::new();
    if (&wanted.name, &wanted.version) != (&found.name, &found.version) {
        let wanted = format!("{}@{} expected", wanted.name, wanted.version);
        lines.push(format!(
            "identity {wanted}, {}@{} published",
            found.name, found.version
        ));
    }
    let labels = [
        ["tool", "input", "output"],
        ["resource", "", "contents"],
        ["event", "arguments", "data"],
    ];
    let sections = labels
        .into_iter()
        .zip(normalized(want))
        .zip(normalized(have));
    for (([kind, input, output], want), have) in sections {
        for (name, want) in want {
            match have.get(&name) {
                None => lines.push(format!("{kind} {name} removed")),
                Some(have) if want[0] != have[0] => {
                    lines.push(format!("{kind} {name} {input} changed"));
                }
                Some(have) if want[1] != have[1] => {
                    lines.push(format!("{kind} {name} {output} changed"));
                }
                Some(_) => {}
            }
        }
    }
    Ok(Value::Array(lines.into_iter().map(Value::String).collect()))
}
