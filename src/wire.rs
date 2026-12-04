use crate::json::{Malformed, Object, Reader, Value};
use crate::tools::{Refusal, decode_tool};

type Read<T> = Result<T, Malformed>;

#[derive(Default)]
pub struct Tool {
    pub name: String,
    pub description: Option<String>,
    pub input: Option<Value>,
    pub output: Option<Value>,
}

pub struct Generate {
    pub target: String,
    pub name: String,
    pub tools: Vec<Tool>,
}

pub enum Request {
    Check(Result<(), Refusal>),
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
            "check" => Request::Check(check(reader)?),
            "generate" => Request::Generate(generate(reader)?),
            _ => return Err(reader.malformed()),
        });
        Ok(())
    })?;
    reader.end()?;
    Ok(request.ok_or(reader.malformed())?)
}

fn check(reader: &mut Reader) -> Read<Result<(), Refusal>> {
    let mut checked = Ok(());
    reader.array(|reader| {
        let tool = tool(reader, outline)?;
        if checked.is_ok() {
            checked = decode_tool(tool).map(drop);
        }
        Ok(())
    })?;
    Ok(checked)
}

fn tools(reader: &mut Reader) -> Read<Vec<Tool>> {
    let mut tools = Vec::new();
    reader.array(|reader| {
        tools.push(tool(reader, |reader| reader.value())?);
        Ok(())
    })?;
    Ok(tools)
}

fn tool(reader: &mut Reader, schema: fn(&mut Reader) -> Read<Value>) -> Read<Tool> {
    let mut tool = Tool::default();
    reader.object(|reader, key| {
        match key.as_str() {
            "name" => tool.name = reader.string()?,
            "description" if reader.at(b'"') => tool.description = Some(reader.string()?),
            "inputSchema" => tool.input = Some(schema(reader)?),
            "outputSchema" => tool.output = Some(schema(reader)?),
            _ => reader.skip()?,
        }
        Ok(())
    })?;
    Ok(tool)
}

fn outline(reader: &mut Reader) -> Read<Value> {
    if !reader.at(b'{') {
        reader.skip()?;
        return Ok(Value::Null);
    }
    let mut outline = Object::new();
    reader.object(|reader, key| {
        if key != "type" {
            return reader.skip();
        }
        let member = if reader.at(b'"') {
            reader.value()?
        } else {
            reader.skip()?;
            Value::Null
        };
        outline.insert(key, member);
        Ok(())
    })?;
    Ok(Value::Object(outline))
}

fn generate(reader: &mut Reader) -> Read<Generate> {
    let (mut target, mut name, mut listed) = (None, None, None);
    reader.object(|reader, key| {
        match key.as_str() {
            "target" => target = Some(reader.string()?),
            "name" => name = Some(reader.string()?),
            "tools" => listed = Some(tools(reader)?),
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
