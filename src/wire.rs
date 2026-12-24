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
    pub embeds: bool,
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
            "description" => {
                if let Value::String(text) = &mut reader.value()? {
                    tool.description = Some(std::mem::take(text));
                }
            }
            "inputSchema" => tool.input = Some(reader.value()?),
            "outputSchema" => tool.output = Some(reader.value()?),
            // Reads the hints of [ToolAnnotations](https://modelcontextprotocol.io/specification/2025-11-25/schema#toolannotations), each a boolean. A hint of another type is not given.
            "annotations" => {
                tool.hints = Hints::default();
                if let Value::Object(object) = &reader.value()? {
                    for (key, value) in object {
                        if let Value::Bool(value) = value {
                            tool.hints.give(key, *value);
                        }
                    }
                }
            }
            _ => {
                reader.value()?;
            }
        }
        Ok(())
    })?;
    tool.embeds = std::mem::take(&mut reader.embeds);
    Ok(tool)
}

fn generate(reader: &mut Reader) -> Read<Generate> {
    let (mut target, mut name, mut listed, mut strict) = (None, None, None, false);
    reader.object(|reader, key| {
        match key.as_str() {
            "target" => target = Some(reader.string()?),
            "name" => name = Some(reader.string()?),
            "tools" => listed = Some(tools(reader)?),
            "strict" => match reader.value()? {
                Value::Bool(value) => strict = value,
                _ => return Err(reader.malformed()),
            },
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
