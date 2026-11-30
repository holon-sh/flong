use std::collections::BTreeMap;

use crate::json::{Malformed, Object, Reader, Value};

type Read<T> = Result<T, Malformed>;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Identity {
    pub name: String,
    pub version: String,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    Object { typed: bool },
    Other,
}

#[derive(Debug, Default)]
pub struct Listed {
    pub name: String,
    pub input: Option<Shape>,
    pub output: Option<Shape>,
}

#[derive(Debug, Default)]
pub struct Tool {
    pub listed: Listed,
    pub input: Option<Value>,
    pub output: Option<Value>,
}

#[derive(Debug, Default)]
pub struct Resource {
    pub uri: String,
    pub output: Option<Value>,
}

#[derive(Debug, Default)]
pub struct Event {
    pub name: String,
    pub input: Option<Value>,
    pub payload: Option<Value>,
}

#[derive(Debug, Default)]
pub struct Contract {
    pub tools: Vec<Tool>,
    pub resources: Vec<Resource>,
    pub events: Vec<Event>,
}

#[derive(Debug, Default)]
pub struct Metadata {
    pub identity: Identity,
    pub schema: Option<Contract>,
    pub requires: BTreeMap<String, String>,
}

#[derive(Debug, Default)]
pub struct Generate {
    pub target: String,
    pub identity: Identity,
    pub requires: BTreeMap<String, Identity>,
    pub contracts: BTreeMap<String, Option<Contract>>,
    pub own: String,
    pub own_tools: Option<Contract>,
    pub app: String,
    pub go_module: String,
    pub endpoint: String,
}

pub enum Request {
    ParseMetadata(Metadata),
    CheckTools(Vec<Listed>),
    SameContract(Contract, Contract),
    Changes(Metadata, Option<Metadata>),
    Generate(Generate),
}

pub fn request(bytes: &[u8]) -> Read<Request> {
    let mut reader = Reader::new(bytes);
    let mut request = None;
    reader.object(|reader, function| {
        request = Some(match function.as_str() {
            "parse_metadata" => Request::ParseMetadata(metadata(reader)?),
            "check_tools" => Request::CheckTools(list(reader, listed)?),
            "same_contract" => {
                let mut sides = list(reader, contract)?.into_iter();
                match (sides.next(), sides.next(), sides.next()) {
                    (Some(a), Some(b), None) => Request::SameContract(a, b),
                    _ => return Err(reader.malformed()),
                }
            }
            "changes" => {
                let (mut expected, mut published) = (None, None);
                reader.object(|reader, key| {
                    match key.as_str() {
                        "expected" => expected = Some(metadata(reader)?),
                        "published" => published = nullable(reader, metadata)?,
                        _ => return Err(reader.malformed()),
                    }
                    Ok(())
                })?;
                Request::Changes(expected.ok_or(reader.malformed())?, published)
            }
            "generate" => Request::Generate(generate(reader)?),
            _ => return Err(reader.malformed()),
        });
        Ok(())
    })?;
    reader.end()?;
    request.ok_or(Malformed(0))
}

fn list<T>(reader: &mut Reader, item: impl Fn(&mut Reader) -> Read<T>) -> Read<Vec<T>> {
    let mut items = Vec::new();
    if !reader.null() {
        reader.array(|reader| {
            items.push(item(reader)?);
            Ok(())
        })?;
    }
    Ok(items)
}

fn map<T>(reader: &mut Reader, item: impl Fn(&mut Reader) -> Read<T>) -> Read<BTreeMap<String, T>> {
    let mut entries = BTreeMap::new();
    if !reader.null() {
        reader.object(|reader, key| {
            entries.insert(key, item(reader)?);
            Ok(())
        })?;
    }
    Ok(entries)
}

fn nullable<T>(reader: &mut Reader, item: impl Fn(&mut Reader) -> Read<T>) -> Read<Option<T>> {
    if reader.null() {
        Ok(None)
    } else {
        item(reader).map(Some)
    }
}

fn string(reader: &mut Reader) -> Read<String> {
    reader.string()
}

fn identity(reader: &mut Reader) -> Read<Identity> {
    let mut identity = Identity::default();
    reader.object(|reader, key| {
        match key.as_str() {
            "name" => identity.name = reader.string()?,
            "version" => identity.version = reader.string()?,
            _ => return Err(reader.malformed()),
        }
        Ok(())
    })?;
    Ok(identity)
}

fn schema(reader: &mut Reader, keep: bool) -> Read<(Shape, Option<Value>)> {
    if !reader.at_object() {
        let value = if keep {
            Some(reader.value()?)
        } else {
            reader.skip().map(|()| None)?
        };
        return Ok((Shape::Other, value));
    }
    let mut object = Object::new();
    let mut typed = false;
    reader.object(|reader, key| {
        if key.eq_ignore_ascii_case("type") {
            let value = reader.value()?;
            typed = matches!(&value, Value::String(kind) if kind == "object");
            if keep {
                object.insert(key, value);
            }
        } else if keep {
            object.insert(key, reader.value()?);
        } else {
            reader.skip()?;
        }
        Ok(())
    })?;
    Ok((Shape::Object { typed }, keep.then(|| Value::Object(object))))
}

fn tool_with(reader: &mut Reader, keep: bool) -> Read<Tool> {
    let mut tool = Tool::default();
    reader.object(|reader, key| {
        match key.as_str() {
            "name" => tool.listed.name = reader.string()?,
            "inputSchema" => {
                (tool.listed.input, tool.input) =
                    schema(reader, keep).map(|(shape, value)| (Some(shape), value))?
            }
            "outputSchema" => {
                (tool.listed.output, tool.output) =
                    schema(reader, keep).map(|(shape, value)| (Some(shape), value))?
            }
            _ => return Err(reader.malformed()),
        }
        Ok(())
    })?;
    Ok(tool)
}

fn tool(reader: &mut Reader) -> Read<Tool> {
    tool_with(reader, true)
}

fn listed(reader: &mut Reader) -> Read<Listed> {
    tool_with(reader, false).map(|tool| tool.listed)
}

fn resource(reader: &mut Reader) -> Read<Resource> {
    let mut resource = Resource::default();
    reader.object(|reader, key| {
        match key.as_str() {
            "uri" => resource.uri = reader.string()?,
            "outputSchema" => resource.output = Some(reader.value()?),
            _ => return Err(reader.malformed()),
        }
        Ok(())
    })?;
    Ok(resource)
}

fn event(reader: &mut Reader) -> Read<Event> {
    let mut event = Event::default();
    reader.object(|reader, key| {
        match key.as_str() {
            "name" => event.name = reader.string()?,
            "inputSchema" => event.input = Some(reader.value()?),
            "payloadSchema" => event.payload = Some(reader.value()?),
            _ => return Err(reader.malformed()),
        }
        Ok(())
    })?;
    Ok(event)
}

fn contract(reader: &mut Reader) -> Read<Contract> {
    let mut contract = Contract::default();
    reader.object(|reader, key| {
        match key.as_str() {
            "tools" => contract.tools = list(reader, tool)?,
            "resources" => contract.resources = list(reader, resource)?,
            "events" => contract.events = list(reader, event)?,
            _ => return Err(reader.malformed()),
        }
        Ok(())
    })?;
    Ok(contract)
}

fn metadata(reader: &mut Reader) -> Read<Metadata> {
    let mut metadata = Metadata::default();
    reader.object(|reader, key| {
        match key.as_str() {
            "identity" => metadata.identity = identity(reader)?,
            "schema" => metadata.schema = nullable(reader, contract)?,
            "requires" => metadata.requires = map(reader, string)?,
            _ => return Err(reader.malformed()),
        }
        Ok(())
    })?;
    Ok(metadata)
}

fn generate(reader: &mut Reader) -> Read<Generate> {
    let mut request = Generate::default();
    reader.object(|reader, key| {
        match key.as_str() {
            "target" => request.target = reader.string()?,
            "identity" => request.identity = identity(reader)?,
            "requires" => request.requires = map(reader, identity)?,
            "contracts" => request.contracts = map(reader, |reader| nullable(reader, contract))?,
            "own" => request.own = reader.string()?,
            "own_tools" => request.own_tools = nullable(reader, contract)?,
            "app" => request.app = reader.string()?,
            "go_module" => request.go_module = reader.string()?,
            "endpoint" => request.endpoint = reader.string()?,
            _ => return Err(reader.malformed()),
        }
        Ok(())
    })?;
    Ok(request)
}
