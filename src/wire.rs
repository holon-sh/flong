use crate::hints::Hints;
use crate::json::{Malformed, Reader, Value};
use crate::tools::Refusal;

type Read<T> = Result<T, Malformed>;

#[derive(Default)]
pub struct Tool {
    pub name: String,
    pub description: Option<String>,
    pub input: Option<Value>,
    pub output: Option<Value>,
    pub hints: Hints,
}

pub struct Generate {
    pub target: String,
    pub name: String,
    pub tools: Vec<Tool>,
    /// Refuse the tools rather than read past a finding of `DEGRADING`.
    pub strict: bool,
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
            "check" => Request::Check(tools(reader)?),
            "generate" => Request::Generate(generate(reader)?),
            _ => return Err(reader.malformed()),
        });
        Ok(())
    })?;
    reader.end()?;
    Ok(request.ok_or(reader.malformed())?)
}

fn tools(reader: &mut Reader) -> Read<Vec<Tool>> {
    let mut tools = Vec::new();
    reader.array(|reader| {
        tools.push(tool(reader)?);
        Ok(())
    })?;
    Ok(tools)
}

/// Reads a [Tool](https://modelcontextprotocol.io/specification/2025-11-25/schema#tool) as `tools/list` returns it.
fn tool(reader: &mut Reader) -> Read<Tool> {
    let mut tool = Tool::default();
    reader.object(|reader, key| {
        match key.as_str() {
            "name" => tool.name = reader.string()?,
            "description" if reader.at(b'"') => tool.description = Some(reader.string()?),
            "inputSchema" => tool.input = Some(reader.value()?),
            "outputSchema" => tool.output = Some(reader.value()?),
            "annotations" => tool.hints = hints(reader)?,
            _ => reader.skip()?,
        }
        Ok(())
    })?;
    Ok(tool)
}

/// Reads the hints of [ToolAnnotations](https://modelcontextprotocol.io/specification/2025-11-25/schema#toolannotations), each a boolean. A hint of another type is not given.
fn hints(reader: &mut Reader) -> Read<Hints> {
    let mut hints = Hints::default();
    if !reader.at(b'{') {
        reader.skip()?;
        return Ok(hints);
    }
    reader.object(|reader, key| {
        let given = if reader.at(b't') {
            Some(true)
        } else if reader.at(b'f') {
            Some(false)
        } else {
            None
        };
        reader.skip()?;
        hints.give(&key, given);
        Ok(())
    })?;
    Ok(hints)
}

fn boolean(reader: &mut Reader) -> Read<bool> {
    match reader.value()? {
        Value::Bool(value) => Ok(value),
        _ => Err(reader.malformed()),
    }
}

fn generate(reader: &mut Reader) -> Read<Generate> {
    let (mut target, mut name, mut listed, mut strict) = (None, None, None, false);
    reader.object(|reader, key| {
        match key.as_str() {
            "target" => target = Some(reader.string()?),
            "name" => name = Some(reader.string()?),
            "tools" => listed = Some(tools(reader)?),
            "strict" => strict = boolean(reader)?,
            _ => return Err(reader.malformed()),
        }
        Ok(())
    })?;
    match (target, name, listed) {
        (Some(target), Some(name), Some(tools)) => Ok(Generate {
            target,
            name,
            tools,
            strict,
        }),
        _ => Err(reader.malformed()),
    }
}
