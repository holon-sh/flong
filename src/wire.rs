use std::collections::BTreeMap;

use crate::json::{Malformed, Object, Reader, Value};

type Read<T> = Result<T, Malformed>;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Identity {
    pub name: String,
    pub version: String,
}

#[derive(Debug)]
pub enum Shape<T> {
    Object { typed: bool, value: T },
    Other,
}

#[derive(Debug)]
pub struct Tool<T> {
    pub name: String,
    pub input: Option<Shape<T>>,
    pub output: Option<Shape<T>>,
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
    pub tools: Vec<Tool<Object>>,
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
    CheckTools(Vec<Tool<()>>),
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
            "check_tools" => Request::CheckTools(list(reader, |reader| tool(reader, skipped))?),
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

fn object_type(value: &Value) -> bool {
    matches!(value, Value::String(kind) if kind == "object")
}

fn kept(reader: &mut Reader) -> Read<Shape<Object>> {
    if !reader.at_object() {
        reader.skip()?;
        return Ok(Shape::Other);
    }
    let mut value = Object::new();
    let mut typed = false;
    reader.object(|reader, key| {
        let member = reader.value()?;
        if key.eq_ignore_ascii_case("type") {
            typed = object_type(&member);
        }
        value.insert(key, member);
        Ok(())
    })?;
    Ok(Shape::Object { typed, value })
}

fn skipped(reader: &mut Reader) -> Read<Shape<()>> {
    if !reader.at_object() {
        reader.skip()?;
        return Ok(Shape::Other);
    }
    let mut typed = false;
    reader.object(|reader, key| {
        if key.eq_ignore_ascii_case("type") {
            typed = object_type(&reader.value()?);
        } else {
            reader.skip()?;
        }
        Ok(())
    })?;
    Ok(Shape::Object { typed, value: () })
}

fn tool<T>(reader: &mut Reader, schema: fn(&mut Reader) -> Read<Shape<T>>) -> Read<Tool<T>> {
    let (mut name, mut input, mut output) = (String::new(), None, None);
    reader.object(|reader, key| {
        match key.as_str() {
            "name" => name = reader.string()?,
            "inputSchema" => input = Some(schema(reader)?),
            "outputSchema" => output = Some(schema(reader)?),
            _ => return Err(reader.malformed()),
        }
        Ok(())
    })?;
    Ok(Tool {
        name,
        input,
        output,
    })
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
            "tools" => contract.tools = list(reader, |reader| tool(reader, kept))?,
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
