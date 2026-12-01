use std::collections::BTreeMap;

use crate::contract::Refusal;
use crate::json::{Malformed, Object, Read, Reader, Value};

pub trait Wire: Sized {
    fn read(reader: &mut Reader) -> Read<Self>;
}

impl Wire for String {
    fn read(reader: &mut Reader) -> Read<String> {
        reader.string()
    }
}

impl<T: Wire> Wire for Option<T> {
    fn read(reader: &mut Reader) -> Read<Option<T>> {
        if reader.eat("null") {
            Ok(None)
        } else {
            T::read(reader).map(Some)
        }
    }
}

impl<T: Wire> Wire for Vec<T> {
    fn read(reader: &mut Reader) -> Read<Vec<T>> {
        let mut items = Vec::new();
        if !reader.eat("null") {
            reader.list(["[", "]"], |reader| {
                items.push(T::read(reader)?);
                Ok(())
            })?;
        }
        Ok(items)
    }
}

impl<T: Wire> Wire for BTreeMap<String, T> {
    fn read(reader: &mut Reader) -> Read<BTreeMap<String, T>> {
        let mut entries = BTreeMap::new();
        if !reader.eat("null") {
            reader.object(|reader, key| {
                entries.insert(key, T::read(reader)?);
                Ok(())
            })?;
        }
        Ok(entries)
    }
}

pub const KEPT: u8 = 0;
pub const CHECKED: u8 = 1;
pub const EXACT: u8 = 2;

#[derive(Default)]
pub enum Schema<const MODE: u8> {
    #[default]
    Missing,
    Other,
    Object(bool, Object),
}

impl<const MODE: u8> Wire for Schema<MODE> {
    fn read(reader: &mut Reader) -> Read<Self> {
        let skip = |reader: &mut Reader| match MODE {
            EXACT => reader.value().map(drop),
            _ => reader.skip(),
        };
        if reader.peek() != Some(b'{') {
            skip(reader)?;
            return Ok(Schema::Other);
        }
        let (mut typed, mut value) = (false, Object::new());
        reader.object(|reader, key| {
            let types = key == "type" || MODE != EXACT && key.eq_ignore_ascii_case("type");
            if MODE == CHECKED && !types {
                return skip(reader);
            }
            let member = reader.value()?;
            if types {
                typed = matches!(&member, Value::String(kind) if kind == "object");
            }
            if MODE != CHECKED {
                value.insert(key, member);
            }
            Ok(())
        })?;
        Ok(Schema::Object(typed, value))
    }
}

macro_rules! record {
    ($name:ident $(<const $mode:ident>)? { $($key:literal => $field:ident: $type:ty,)* }) => {
        #[derive(Default)]
        pub struct $name $(<const $mode: u8>)? {
            $(pub $field: $type,)*
        }

        impl $(<const $mode: u8>)? Wire for $name $(<$mode>)? {
            fn read(reader: &mut Reader) -> Read<Self> {
                let mut record = Self::default();
                reader.object(|reader, key| {
                    match key.as_str() {
                        $($key => record.$field = Wire::read(reader)?,)*
                        _ => return reader.malformed(),
                    }
                    Ok(())
                })?;
                Ok(record)
            }
        }
    };
}

record!(Identity {
    "name" => name: String,
    "version" => version: String,
});

record!(Tool<const MODE> {
    "name" => name: String,
    "inputSchema" => input: Schema<MODE>,
    "outputSchema" => output: Schema<MODE>,
});

record!(Resource {
    "uri" => uri: String,
    "outputSchema" => output: Schema<EXACT>,
});

record!(Event {
    "name" => name: String,
    "inputSchema" => input: Schema<EXACT>,
    "payloadSchema" => payload: Schema<EXACT>,
});

record!(Contract {
    "tools" => tools: Vec<Tool<KEPT>>,
    "resources" => resources: Vec<Resource>,
    "events" => events: Vec<Event>,
});

record!(Metadata {
    "identity" => identity: Identity,
    "schema" => schema: Option<Contract>,
    "requires" => requires: BTreeMap<String, String>,
});

record!(Generate {
    "target" => target: String,
    "identity" => identity: Identity,
    "requires" => requires: BTreeMap<String, Identity>,
    "contracts" => contracts: BTreeMap<String, Option<Contract>>,
    "own" => own: String,
    "own_tools" => own_tools: Option<Contract>,
    "app" => app: String,
    "endpoint" => endpoint: String,
});

impl From<Malformed> for Refusal {
    fn from(Malformed(at): Malformed) -> Self {
        Refusal(format!("malformed request at byte {at}"))
    }
}

pub enum Request {
    ParseMetadata(Metadata),
    CheckTools(Vec<Tool<CHECKED>>),
    SameContract(Contract, Contract),
    Changes(Metadata, Option<Metadata>),
    Generate(Generate),
}

impl Wire for Request {
    fn read(reader: &mut Reader) -> Read<Request> {
        let mut request = None;
        reader.object(|reader, function| {
            if request.is_some() {
                return reader.malformed();
            }
            request = Some(match function.as_str() {
                "parse_metadata" => Request::ParseMetadata(Wire::read(reader)?),
                "check_tools" => Request::CheckTools(Wire::read(reader)?),
                "same_contract" => match <[Contract; 2]>::try_from(Vec::read(reader)?) {
                    Ok([a, b]) => Request::SameContract(a, b),
                    Err(_) => return reader.malformed(),
                },
                "changes" => changes(reader)?,
                "generate" => Request::Generate(Wire::read(reader)?),
                _ => return reader.malformed(),
            });
            Ok(())
        })?;
        reader.end()?;
        request.map_or_else(|| reader.malformed(), Ok)
    }
}

fn changes(reader: &mut Reader) -> Read<Request> {
    let (mut expected, mut published) = (None, None);
    reader.object(|reader, key| {
        match key.as_str() {
            "expected" => expected = Some(Wire::read(reader)?),
            "published" => published = Wire::read(reader)?,
            _ => return reader.malformed(),
        }
        Ok(())
    })?;
    let expected = expected.map_or_else(|| reader.malformed(), Ok)?;
    Ok(Request::Changes(expected, published))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_names_exactly_one_known_function() {
        for (input, at) in [
            ("", 0),
            ("{}", 2),
            ("[]", 0),
            (r#"{"check": []}"#, 9),
            (r#"{"check_tools": [], "changes": {}}"#, 30),
            (r#"{"check_tools": []} {}"#, 20),
        ] {
            let found = Request::read(&mut Reader::new(input.as_bytes()));
            assert_eq!(found.err().map(|Malformed(at)| at), Some(at), "{input}");
        }
    }
}
