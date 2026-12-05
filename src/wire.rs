use crate::json::{Malformed, Object, Reader, Value};
use crate::tools::Refusal;

type Read<T> = Result<T, Malformed>;

#[derive(Default)]
pub struct Tool {
    pub name: String,
    pub description: Option<String>,
    pub input: Option<Value>,
    pub output: Option<Value>,
    pub hinted: bool,
}

pub struct Generate {
    pub target: String,
    pub name: String,
    pub tools: Vec<Tool>,
}

pub enum Request {
    Check(Vec<Tool>),
    Generate(Generate),
}

impl From<Malformed> for Refusal {
    fn from(Malformed(at): Malformed) -> Self {
        Refusal(format!("malformed request at byte {at}"))
    }
}

pub fn request(bytes: &[u8]) -> Result<Request, Refusal> {
    let mut reader = Reader::new(bytes);
    let mut request = None;
    reader.object(|reader, function| {
        if request.is_some() {
            return Err(reader.malformed());
        }
        request = Some(match function.as_str() {
            "check" => Request::Check(tools(reader, outline)?),
            "generate" => Request::Generate(generate(reader)?),
            _ => return Err(reader.malformed()),
        });
        Ok(())
    })?;
    reader.end()?;
    Ok(request.ok_or(reader.malformed())?)
}

fn tools(reader: &mut Reader, schema: fn(&mut Reader) -> Read<Value>) -> Read<Vec<Tool>> {
    let mut tools = Vec::new();
    reader.array(|reader| {
        tools.push(tool(reader, schema)?);
        Ok(())
    })?;
    Ok(tools)
}

/// Reads a [Tool](https://modelcontextprotocol.io/specification/2025-11-25/schema#tool) as `tools/list` returns it.
fn tool(reader: &mut Reader, schema: fn(&mut Reader) -> Read<Value>) -> Read<Tool> {
    let mut tool = Tool::default();
    reader.object(|reader, key| {
        match key.as_str() {
            "name" => tool.name = reader.string()?,
            "description" if reader.at(b'"') => tool.description = Some(reader.string()?),
            "inputSchema" => tool.input = Some(schema(reader)?),
            "outputSchema" => tool.output = Some(schema(reader)?),
            "annotations" => tool.hinted = hinted(reader)?,
            _ => reader.skip()?,
        }
        Ok(())
    })?;
    Ok(tool)
}

/// The hints of [ToolAnnotations](https://modelcontextprotocol.io/specification/2025-11-25/schema#toolannotations).
const HINTS: [&str; 4] = [
    "readOnlyHint",
    "destructiveHint",
    "idempotentHint",
    "openWorldHint",
];

fn hinted(reader: &mut Reader) -> Read<bool> {
    if !reader.at(b'{') {
        reader.skip()?;
        return Ok(false);
    }
    let mut hinted = false;
    reader.object(|reader, key| {
        if !HINTS.contains(&key.as_str()) {
            return reader.skip();
        }
        hinted |= matches!(reader.value()?, Value::Bool(_));
        Ok(())
    })?;
    Ok(hinted)
}

/// Keeps a schema's [type](https://json-schema.org/draft/2020-12/json-schema-validation#section-6.1.1), and the [description](https://json-schema.org/draft/2020-12/json-schema-validation#section-9.1) of each of its [properties](https://json-schema.org/draft/2020-12/json-schema-core#section-10.3.2.1).
fn outline(reader: &mut Reader) -> Read<Value> {
    members(reader, |reader, key| match key {
        "type" => Ok(Some(string(reader)?)),
        "properties" => Ok(Some(members(reader, |reader, _| {
            Ok(Some(members(reader, |reader, key| match key {
                "description" => Ok(Some(string(reader)?)),
                _ => Ok(None),
            })?))
        })?)),
        _ => Ok(None),
    })
}

fn members(
    reader: &mut Reader,
    mut member: impl FnMut(&mut Reader, &str) -> Read<Option<Value>>,
) -> Read<Value> {
    if !reader.at(b'{') {
        reader.skip()?;
        return Ok(Value::Null);
    }
    let mut members = Object::new();
    reader.object(|reader, key| {
        match member(reader, &key)? {
            Some(value) => {
                members.insert(key, value);
            }
            None => reader.skip()?,
        }
        Ok(())
    })?;
    Ok(Value::Object(members))
}

fn string(reader: &mut Reader) -> Read<Value> {
    if reader.at(b'"') {
        return reader.value();
    }
    reader.skip()?;
    Ok(Value::Null)
}

fn generate(reader: &mut Reader) -> Read<Generate> {
    let (mut target, mut name, mut listed) = (None, None, None);
    reader.object(|reader, key| {
        match key.as_str() {
            "target" => target = Some(reader.string()?),
            "name" => name = Some(reader.string()?),
            "tools" => listed = Some(tools(reader, |reader| reader.value())?),
            _ => return Err(reader.malformed()),
        }
        Ok(())
    })?;
    match (target, name, listed) {
        (Some(target), Some(name), Some(tools)) => Ok(Generate {
            target,
            name,
            tools,
        }),
        _ => Err(reader.malformed()),
    }
}
